//! Outputs: terminal, plain text, JSON, CSV.

use crate::api::{Forecast, Hour, Place};
use crate::art::{self, Ink};
use crate::json::quote;
use crate::rain;

pub struct Style {
    pub color: bool,
    pub art: bool,
}

impl Style {
    fn paint(&self, code: &str, s: &str) -> String {
        if self.color && !s.trim().is_empty() {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.into()
        }
    }
}

fn ink(i: Ink) -> &'static str {
    match i {
        Ink::Sun => "1;38;5;220",
        Ink::Moon => "38;5;229",
        Ink::Cloud => "38;5;250",
        Ink::Rain => "38;5;75",
        Ink::Snow => "1;38;5;195",
        Ink::Bolt => "1;38;5;177",
        Ink::Fog => "38;5;246",
    }
}

fn temp_color(t: f64) -> &'static str {
    match t {
        t if t < 0.0 => "38;5;33",
        t if t < 8.0 => "38;5;45",
        t if t < 16.0 => "38;5;78",
        t if t < 24.0 => "38;5;220",
        t if t < 30.0 => "38;5;208",
        _ => "38;5;196",
    }
}

/// Rounded number, without "-0".
fn round(n: f64, dec: usize) -> String {
    let s = format!("{n:.dec$}");
    let s =
        if s.trim_start_matches('-').chars().all(|c| c == '0' || c == '.') { s.trim_start_matches('-') } else { &s };
    s.to_string()
}

fn clock(t: i64, offset: i64) -> String {
    let s = (t + offset).rem_euclid(86400);
    format!("{:02}:{:02}", s / 3600, s % 3600 / 60)
}

fn weekday(t: i64, offset: i64) -> &'static str {
    // 1 January 1970 was a Thursday.
    ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"]
        [(t + offset).div_euclid(86400).rem_euclid(7) as usize]
}

fn compass(d: f64) -> &'static str {
    ["N", "NE", "E", "SE", "S", "SW", "W", "NW"][((d / 45.0).round() as i64).rem_euclid(8) as usize]
}

/// Bar height from the hourly total (fixed scale, comparable from day to day).
fn bar(p: Option<f64>) -> &'static str {
    match p {
        None => " ?",
        Some(p) if p < rain::WET => "··",
        Some(p) if p < 0.5 => "▂▂",
        Some(p) if p < 1.0 => "▃▃",
        Some(p) if p < 2.0 => "▄▄",
        Some(p) if p < 4.0 => "▅▅",
        Some(p) if p < 8.0 => "▇▇",
        Some(_) => "██",
    }
}

pub fn screen(p: &Place, f: &Forecast, hours: &[Hour], st: &Style) -> String {
    let n = &f.now;
    let na = || "n/a".to_string();
    let temp = n.temp.map_or_else(na, |t| st.paint(temp_color(t), &format!("{} °C", round(t, 0))));
    let feels = n.feels.map_or(String::new(), |t| format!(" (feels like {} °C)", round(t, 0)));
    let wind = match (n.wind, n.wind_dir) {
        (Some(w), Some(d)) => format!("Wind {} {} km/h", compass(d), round(w, 0)),
        (Some(w), None) => format!("Wind {} km/h", round(w, 0)),
        _ => "Wind n/a".into(),
    };
    let fall = match (n.precip, n.interval_min) {
        (Some(p), Some(m)) if p > 0.0 => format!("{} mm in the last {m} min", round(p, 1)),
        _ => String::new(),
    };
    let info = [
        format!("{} · {} {}", st.paint("1", &p.label()), weekday(n.time, f.offset), clock(n.time, f.offset)),
        art::label(n.code),
        format!("{temp}{feels}"),
        wind,
        fall,
    ];

    let mut out = String::from("\n");
    if st.art {
        for (line, info) in art::art(n.code, n.day, n.wind, n.wind_dir).iter().zip(&info) {
            let drawn: String = line.iter().map(|(i, s)| st.paint(ink(*i), s)).collect();
            out.push_str(format!("{drawn}  {info}").trim_end());
            out.push('\n');
        }
    } else {
        for i in info.iter().filter(|i| !i.is_empty()) {
            out.push_str(&format!("  {i}\n"));
        }
    }

    for chunk in hours.chunks(12) {
        let row = |name: &str, cell: &dyn Fn(&Hour) -> String| {
            let cells: Vec<String> = chunk.iter().map(cell).collect();
            format!("  {name:<9}{}\n", cells.join(" ")).trim_end().to_string() + "\n"
        };
        out.push('\n');
        out.push_str(&row("hour", &|h| st.paint("2", &format!(" {:02}", rain::hour_of(h.time, f.offset)))));
        out.push_str(&row("temp. °C", &|h| match h.temp {
            Some(t) => st.paint(temp_color(t), &format!("{:>3}", round(t, 0))),
            None => "  ?".into(),
        }));
        out.push_str(&row("rain", &|h| {
            let snow = h.snow.is_some_and(|s| s > 0.0);
            format!(" {}", st.paint(ink(if snow { Ink::Snow } else { Ink::Rain }), bar(h.precip)))
        }));
        if chunk.iter().any(|h| h.prob.is_some()) {
            out.push_str(&row("chance %", &|h| h.prob.map_or("  ?".into(), |p| format!("{:>3}", round(p, 0)))));
        }
    }
    out.push_str(&format!("\n  → {}\n\n", st.paint("1", &rain::sentence(hours, f.offset))));
    out.push_str(&format!("  {}\n", st.paint("2", "Data: Open-Meteo.com (CC BY 4.0)")));
    out
}

fn num(n: Option<f64>) -> String {
    n.map_or("null".into(), |n| n.to_string())
}

/// ISO 8601 date with UTC offset.
fn iso(t: i64, offset: i64) -> String {
    let l = t + offset;
    // Civil days since 1970 (Howard Hinnant's algorithm).
    let z = l.div_euclid(86400) + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let sign = if offset < 0 { '-' } else { '+' };
    let o = offset.abs();
    format!(
        "{y:04}-{m:02}-{d:02}T{}:{:02}{sign}{:02}:{:02}",
        clock(t, offset),
        l.rem_euclid(60),
        o / 3600,
        o % 3600 / 60
    )
}

pub fn json(p: &Place, f: &Forecast, hours: &[Hour], demo: bool) -> String {
    let n = &f.now;
    let hs: Vec<String> = hours
        .iter()
        .map(|h| {
            format!(
                "    {{\"start\": {}, \"temperature_c\": {}, \"precipitation_mm\": {}, \"probability_pct\": {}, \"snowfall_cm\": {}}}",
                quote(&iso(h.time, f.offset)),
                num(h.temp),
                num(h.precip),
                num(h.prob),
                num(h.snow)
            )
        })
        .collect();
    format!(
        "{{\n  \"demo\": {demo},\n  \"place\": {{\"name\": {}, \"region\": {}, \"country\": {}, \"latitude\": {}, \"longitude\": {}}},\n  \
         \"stale_cache_min\": {},\n  \"current\": {{\"time\": {}, \"wmo_code\": {}, \"conditions\": {}, \"temperature_c\": {}, \"feels_like_c\": {}, \
         \"precipitation_mm\": {}, \"precipitation_window_min\": {}, \"wind_kmh\": {}, \"wind_direction_deg\": {}}},\n  \
         \"hours\": [\n{}\n  ],\n  \"summary\": {},\n  \"source\": \"Open-Meteo.com (CC BY 4.0)\"\n}}\n",
        quote(&p.name),
        quote(&p.region),
        quote(&p.country),
        p.lat,
        p.lon,
        f.stale_min.map_or("null".into(), |m| m.to_string()),
        quote(&iso(n.time, f.offset)),
        n.code.map_or("null".into(), |c| c.to_string()),
        quote(&art::label(n.code)),
        num(n.temp),
        num(n.feels),
        num(n.precip),
        n.interval_min.map_or("null".into(), |m| m.to_string()),
        num(n.wind),
        num(n.wind_dir),
        hs.join(",\n"),
        quote(&rain::sentence(hours, f.offset)),
    )
}

pub fn csv(f: &Forecast, hours: &[Hour]) -> String {
    let v = |n: Option<f64>| n.map_or(String::new(), |n| n.to_string());
    let mut out = String::from("start,temperature_c,precipitation_mm,probability_pct,snowfall_cm\n");
    for h in hours {
        out.push_str(&format!("{},{},{},{},{}\n", iso(h.time, f.offset), v(h.temp), v(h.precip), v(h.prob), v(h.snow)));
    }
    out
}

/// Fallback for limited terminals: ASCII only.
pub fn to_ascii(s: &str) -> String {
    // The label loses one character: compensate to keep columns aligned.
    s.replace("temp. °C", "temp. C ")
        .chars()
        .map(|c| match c {
            c if c.is_ascii() => c.to_string(),
            'à' | 'â' | 'ä' | 'á' => "a".into(),
            'é' | 'è' | 'ê' | 'ë' => "e".into(),
            'î' | 'ï' | 'í' => "i".into(),
            'ô' | 'ö' | 'ó' => "o".into(),
            'ù' | 'û' | 'ü' | 'ú' => "u".into(),
            'ç' => "c".into(),
            'É' | 'È' | 'Ê' => "E".into(),
            'À' | 'Â' | 'Ä' => "A".into(),
            'Î' => "I".into(),
            'Ô' | 'Ö' => "O".into(),
            'Ü' | 'Û' => "U".into(),
            'ß' => "ss".into(),
            '°' => String::new(),
            '·' => ".".into(),
            '→' => ">".into(),
            '«' | '»' => "\"".into(),
            '▂' => "_".into(),
            '▃' => "-".into(),
            '▄' => "=".into(),
            '▅' => "+".into(),
            '▇' => "*".into(),
            '█' => "#".into(),
            _ => "?".into(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_keeps_columns() {
        assert_eq!(to_ascii("temp. °C   6 → é"), "temp. C    6 > e");
    }
    #[test]
    fn formats() {
        assert_eq!(iso(1766505600, 3600), "2025-12-23T17:00:00+01:00");
        assert_eq!(iso(951782400, -12600), "2000-02-28T20:30:00-03:30");
        assert_eq!(weekday(1766505600, 3600), "Tuesday");
        assert_eq!((round(-0.3, 0), round(-1.25, 1), round(20.0, 0)), ("0".into(), "-1.2".into(), "20".into()));
        assert_eq!((compass(0.0), compass(359.0), compass(270.0), compass(23.0)), ("N", "N", "W", "NE"));
    }
}
