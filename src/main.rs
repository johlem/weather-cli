mod api;
mod art;
mod demo;
mod json;
mod rain;
mod render;

use api::{Hour, Place};
use std::io::{IsTerminal, Write};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

const HELP: &str = "\
weather - the weather in your terminal

USAGE
  weather [PLACE]                   now + next 12 hours
  weather rain [PLACE] [--next 2h]  will it rain (or snow)?
  weather search PLACE              list places with that name
  weather default PLACE             save your default place

PLACE
  A city (luxembourg), a city and its country (\"luxembourg, LU\"),
  or coordinates (49.61,6.13; put \"--\" first if the latitude is negative).

OPTIONS
  --next DURATION  period checked by \"rain\": 90min, 2h... (default 2h, max 24h)
  --hours N        hours displayed, 1 to 24 (default 12)
  --json, --csv    export for scripts
  --art            keep the drawing even outside a terminal
  --ascii          ASCII characters only
  --no-color       no color (the NO_COLOR variable works too)
  --demo NAME      made-up data, no network:
                   sun, night, clouds, rain, gale, snow, thunder, fog
  -h, --help       this help
  -V, --version    version

EXIT CODES
  weather rain: 0 = rain expected, 1 = dry, 2 = error or missing data
  others:       0 = success, 2 = error

EXAMPLES
  weather --demo thunder
  weather default \"luxembourg, LU\"
  weather rain --next 3h && echo \"Take an umbrella\"
  weather paris --json > weather.json

Data: Open-Meteo.com (CC BY 4.0), free API for non-commercial use.
An independent project by johlem.net (https://johlem.net)
";

#[derive(Debug, PartialEq, Clone, Copy)]
enum Cmd {
    Show,
    Rain,
    Search,
    SetDefault,
}

#[derive(Debug)]
struct Opts {
    cmd: Cmd,
    place: Option<String>,
    next_min: i64,
    hours: usize,
    json: bool,
    csv: bool,
    art: bool,
    ascii: bool,
    no_color: bool,
    demo: Option<String>,
}

fn duration(s: &str) -> Option<i64> {
    let s = s.trim().to_lowercase();
    let min = if let Some(m) = s.strip_suffix("min").or_else(|| s.strip_suffix('m')) {
        m.trim().parse::<i64>().ok()?
    } else {
        s.strip_suffix('h').unwrap_or(&s).trim().parse::<i64>().ok()?.checked_mul(60)?
    };
    (1..=24 * 60).contains(&min).then_some(min)
}

fn parse_args(args: impl Iterator<Item = String>) -> Result<Opts, String> {
    let mut o = Opts {
        cmd: Cmd::Show,
        place: None,
        next_min: 120,
        hours: 12,
        json: false,
        csv: false,
        art: false,
        ascii: false,
        no_color: false,
        demo: None,
    };
    let mut words: Vec<String> = Vec::new();
    let (mut raw, mut next_used, mut first) = (false, false, true);
    let mut it = args;
    while let Some(a) = it.next() {
        if raw || !a.starts_with('-') {
            let cmd = match a.as_str() {
                "rain" => Some(Cmd::Rain),
                "search" => Some(Cmd::Search),
                "default" => Some(Cmd::SetDefault),
                _ => None,
            };
            match cmd {
                Some(c) if first && !raw => o.cmd = c,
                _ => words.push(a),
            }
            first = false;
            continue;
        }
        let (key, inline) = match a.split_once('=') {
            Some((k, v)) => (k.to_string(), Some(v.to_string())),
            None => (a.clone(), None),
        };
        if matches!(key.as_str(), "--next" | "--hours" | "--demo") {
            let v = inline.or_else(|| it.next()).ok_or_else(|| format!("{key} needs a value"))?;
            match key.as_str() {
                "--next" => {
                    next_used = true;
                    o.next_min =
                        duration(&v).ok_or("--next needs a duration between 1min and 24h, e.g. 90min or 2h")?;
                }
                "--hours" => {
                    o.hours =
                        v.parse().ok().filter(|n| (1..=24).contains(n)).ok_or("--hours needs a number from 1 to 24")?;
                }
                _ => o.demo = Some(v),
            }
            continue;
        }
        match a.as_str() {
            "--" => raw = true,
            "--json" => o.json = true,
            "--csv" => o.csv = true,
            "--art" => o.art = true,
            "--ascii" => o.ascii = true,
            "--no-color" => o.no_color = true,
            _ => return Err(format!("unknown option: {}", api::clean(&a))),
        }
    }
    let place = words.join(" ").trim().to_string();
    o.place = (!place.is_empty()).then_some(place);
    if next_used && o.cmd != Cmd::Rain {
        return Err("--next only works with \"weather rain\"".into());
    }
    if o.json && o.csv {
        return Err("choose --json or --csv, not both".into());
    }
    if (o.json || o.csv) && o.cmd != Cmd::Show {
        return Err("--json and --csv only work with \"weather [PLACE]\"".into());
    }
    if o.place.is_none() && matches!(o.cmd, Cmd::Search | Cmd::SetDefault) {
        return Err("give a place, for example: weather default luxembourg".into());
    }
    Ok(o)
}

/// Hours overlapping the period [now, now + minutes].
fn window(hours: &[Hour], now: i64, minutes: i64) -> &[Hour] {
    let a = hours.iter().position(|h| h.time + 3600 > now).unwrap_or(hours.len());
    let b = hours.iter().position(|h| h.time >= now + minutes * 60).unwrap_or(hours.len());
    &hours[a..b.max(a)]
}

/// Waiting message, shown only in a terminal.
fn waiting<T>(msg: &str, f: impl FnOnce() -> T) -> T {
    let tty = std::io::stderr().is_terminal();
    if tty {
        eprint!("{msg}");
    }
    let r = f();
    if tty {
        eprint!("\r\x1b[K");
    }
    r
}

fn print(s: &str, ascii: bool) -> Result<(), String> {
    let s = if ascii { render::to_ascii(s) } else { s.to_string() };
    let mut out = std::io::stdout().lock();
    match out.write_all(s.as_bytes()).and_then(|_| out.flush()) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => Err(format!("cannot write output: {e}")),
        _ => Ok(()),
    }
}

fn run(o: Opts) -> Result<u8, String> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| "the system clock is wrong")?.as_secs() as i64;
    let find = |q: &str| waiting("Looking up the place…", || api::search(q));
    if o.cmd == Cmd::Search {
        let list: String = find(o.place.as_deref().unwrap_or_default())?
            .iter()
            .map(|p| format!("{}  ({:.2},{:.2})\n", p.label(), p.lat, p.lon))
            .collect();
        print(&list, o.ascii)?;
        return Ok(0);
    }
    if o.cmd == Cmd::SetDefault {
        let q = api::clean(o.place.as_deref().unwrap_or_default());
        let places = find(&q)?;
        let path = api::set_default_place(&q)?;
        print(&format!("Default place: {}\nSaved in {}\n", places[0].label(), path.display()), o.ascii)?;
        if places.len() > 1 {
            eprintln!("Not the right one? Try: weather search \"{q}\"");
        }
        return Ok(0);
    }

    let (place, f): (Place, api::Forecast) = match &o.demo {
        Some(d) => demo::forecast(d, now).ok_or_else(|| format!("unknown demo; choices: {}", demo::NAMES))?,
        None => {
            let q = o.place.clone().or_else(api::default_place).ok_or(
                "no place given.\n  Try:              weather luxembourg\n  Or save yours:    weather default luxembourg\n  Or offline:       weather --demo rain",
            )?;
            let p = find(&q)?.remove(0);
            let f = waiting("Fetching the forecast…", || api::forecast(&p))?;
            (p, f)
        }
    };
    if let Some(m) = f.stale_min {
        eprintln!("warning: service unreachable, using a forecast saved {m} min ago");
    }

    if o.cmd == Cmd::Rain {
        let w = window(&f.hours, now, o.next_min);
        print(&format!("{}: {}\n", place.label(), rain::sentence(w, f.offset)), o.ascii)?;
        return Ok(match rain::answer(w) {
            rain::Answer::Wet => 0,
            rain::Answer::Dry => 1,
            rain::Answer::Unknown => 2,
        });
    }

    let from = window(&f.hours, now, 48 * 60);
    let hours = &from[..o.hours.min(from.len())];
    if hours.is_empty() {
        return Err("the forecast does not cover the current time; check the system clock".into());
    }
    let text = if o.json {
        render::json(&place, &f, hours, o.demo.is_some())
    } else if o.csv {
        render::csv(&f, hours)
    } else {
        let tty = std::io::stdout().is_terminal();
        let no_color = o.no_color || std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
        let dumb = std::env::var_os("TERM").is_some_and(|t| t == "dumb");
        render::screen(&place, &f, hours, &render::Style { color: tty && !no_color && !dumb, art: tty || o.art })
    };
    // Exports always keep their accents: --ascii only affects the display.
    print(&text, o.ascii && !o.json && !o.csv)?;
    Ok(0)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let flags = args.iter().take_while(|a| *a != "--");
    for a in flags {
        let text = match a.as_str() {
            "-h" | "--help" => HELP,
            "-V" | "--version" => concat!("weather ", env!("CARGO_PKG_VERSION"), "\n"),
            _ => continue,
        };
        return if print(text, false).is_ok() { ExitCode::SUCCESS } else { ExitCode::from(2) };
    }
    match parse_args(args.into_iter()).and_then(run) {
        Ok(c) => ExitCode::from(c),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &[&str]) -> Result<Opts, String> {
        parse_args(s.iter().map(|x| x.to_string()))
    }

    #[test]
    fn arguments_are_parsed() {
        let o = p(&["rain", "new", "york", "--next=90min"]).unwrap();
        assert_eq!((o.cmd, o.place.as_deref(), o.next_min), (Cmd::Rain, Some("new york"), 90));
        // Rain is also a town in Bavaria.
        let o = p(&["--", "rain"]).unwrap();
        assert_eq!((o.cmd, o.place.as_deref()), (Cmd::Show, Some("rain")));
        assert_eq!(p(&["--", "-33.87,151.21"]).unwrap().place.as_deref(), Some("-33.87,151.21"));
        for bad in [
            &["--hours", "0"][..],
            &["--next", "2h"],
            &["rain", "--next", "25h"],
            &["--json", "--csv"],
            &["--nope"],
            &["default"],
            &["--next"],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }
    #[test]
    fn durations() {
        assert_eq!((duration("2h"), duration("45m"), duration("3")), (Some(120), Some(45), Some(180)));
        assert_eq!(
            (duration("0h"), duration("-1h"), duration("é"), duration("9999999999999999999h")),
            (None, None, None, None)
        );
    }
    #[test]
    fn time_window() {
        let (_, f) = demo::forecast("rain", 36_000).unwrap();
        // At 10:20, "2h" runs until 12:20: the 10, 11 and 12 o'clock slots.
        assert_eq!(window(&f.hours, 37_200, 120).len(), 3);
        // At 10:00 sharp, 2 h cover exactly two slots.
        assert_eq!(window(&f.hours, 36_000, 120).len(), 2);
        // Old cache: past hours disappear.
        assert_eq!(window(&f.hours, 36_000 + 7200, 60)[0].time, 43_200);
        assert!(window(&f.hours, 36_000 + 90 * 3600, 60).is_empty());
    }
}
