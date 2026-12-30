mod api;
mod args;
mod art;
mod demo;
mod doctor;
mod export;
mod json;
mod rain;
mod render;
mod ui;

use api::{Hour, Place};
use args::{Cmd, Color, Format, Opts};
use json::quote;
use std::io::{IsTerminal, Write};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

/// Hours overlapping the period [now, now + minutes].
fn window(hours: &[Hour], now: i64, minutes: i64) -> &[Hour] {
    let a = hours.iter().position(|h| h.time + 3600 > now).unwrap_or(hours.len());
    let b = hours.iter().position(|h| h.time >= now + minutes * 60).unwrap_or(hours.len());
    &hours[a..b.max(a)]
}

fn print(s: &str, ascii: bool) -> Result<(), String> {
    let s = if ascii { render::to_ascii(s) } else { s.to_string() };
    let mut out = std::io::stdout().lock();
    match out.write_all(s.as_bytes()).and_then(|_| out.flush()) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => {
            Err(format!("cannot write output: {e}\n  Fix: check the free space"))
        }
        _ => Ok(()),
    }
}

/// Sends a result to the screen or to the file asked for.
fn deliver(o: &Opts, text: &str, meta: &str, count: &str) -> Result<(), String> {
    // Exports always keep their accents: --ascii only affects the display.
    let ascii = o.ascii && o.format == Format::Text;
    let Some(path) = &o.output else {
        let asked = o.format != Format::Text;
        return if ui::quiet() && !asked { Ok(()) } else { print(text, ascii) };
    };
    let text = if ascii { render::to_ascii(text) } else { text.to_string() };
    for (i, f) in export::save(path, o.format, &text, meta)?.iter().enumerate() {
        let what = if i == 0 { format!("{}, {count}", o.format.name()) } else { "place, date, source".into() };
        ui::note(&format!("{} written: {} ({what})", ui::symbol("ok"), f.display()));
    }
    Ok(())
}

fn colors(o: &Opts) -> bool {
    match o.color {
        // A file never receives colors.
        _ if o.output.is_some() => false,
        Color::Always => true,
        Color::Never => false,
        Color::Auto => {
            std::io::stdout().is_terminal()
                && !std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty())
                && !std::env::var_os("TERM").is_some_and(|t| t == "dumb")
        }
    }
}

fn edit_place(o: &Opts) -> Result<u8, String> {
    let q = api::clean(o.target.as_deref().unwrap_or_default());
    let old = api::default_place()?;
    let places = ui::step(1, 1, "Looking up the place", || api::search(&q))?;
    let before = old.filter(|p| *p != q).map_or(String::new(), |p| format!(" (was: {p})"));
    if o.dry_run {
        deliver(o, &format!("Would save as default place: {}{before}\nNothing changed\n", places[0].label()), "", "")?;
        return Ok(0);
    }
    let path = api::set_default_place(&q)?;
    deliver(o, &format!("Default place: {}{before}\nSaved in {}\n", places[0].label(), path.display()), "", "")?;
    if places.len() > 1 {
        ui::note(&format!("Not the right one? Try: weather list place \"{q}\""));
    }
    Ok(0)
}

fn remove_place(o: &Opts) -> Result<u8, String> {
    let Some(old) = api::default_place()? else {
        deliver(o, "No default place saved: nothing to remove\n", "", "")?;
        return Ok(0);
    };
    if o.dry_run {
        deliver(o, &format!("Would forget the default place: {old}\nNothing changed\n"), "", "")?;
        return Ok(0);
    }
    if !o.yes {
        if !(std::io::stdin().is_terminal() && std::io::stderr().is_terminal()) {
            return Err("cannot ask for confirmation without a terminal\n  Fix: weather remove place --yes".into());
        }
        eprint!("Forget the default place \"{old}\"? [y/N] ");
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer).map_err(|e| format!("cannot read the answer: {e}"))?;
        if !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
            return Err("cancelled: nothing changed".into());
        }
    }
    api::remove_default_place()?;
    deliver(o, &format!("Default place forgotten: {old}\n"), "", "")?;
    if let Some(d) = api::cache_dir().filter(|d| d.is_dir()) {
        ui::note(&format!("Past searches are still in the cache: {}", d.display()));
    }
    Ok(0)
}

fn show_config(o: &Opts, now: i64) -> Result<u8, String> {
    let shown = |p: Option<std::path::PathBuf>| p.map_or("n/a (HOME is not set)".into(), |p| p.display().to_string());
    let place = api::default_place()?;
    let place_from = if place.is_some() { shown(api::place_file()) } else { "not set".into() };
    let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
    let (color, color_from) = match o.color {
        Color::Always => ("always", "option"),
        Color::Never => ("never", "option"),
        Color::Auto if no_color => ("never", "NO_COLOR variable"),
        Color::Auto => ("auto", "built-in default"),
    };
    let dir_from = |var: &str| match std::env::var_os(var) {
        Some(v) if std::path::Path::new(&v).is_absolute() => format!("{var} variable"),
        _ => "built-in default".to_string(),
    };
    let rows = [
        ("place", place.unwrap_or_else(|| "none".into()), place_from),
        ("timeout_s", o.timeout.to_string(), if o.timeout_set { "option" } else { "built-in default" }.to_string()),
        ("color", color.to_string(), color_from.to_string()),
        ("place_file", shown(api::place_file()), dir_from("XDG_CONFIG_HOME")),
        ("cache_dir", shown(api::cache_dir()), dir_from("XDG_CACHE_HOME")),
    ];
    let text = if o.format == Format::Json {
        let list: Vec<String> = rows
            .iter()
            .map(|(k, v, from)| format!("    {}: {{\"value\": {}, \"from\": {}}}", quote(k), quote(v), quote(from)))
            .collect();
        let context = export::context("show config", now, "", true);
        format!("{{\n  \"export\": {context},\n  \"settings\": {{\n{}\n  }}\n}}\n", list.join(",\n"))
    } else {
        rows.iter().map(|(k, v, from)| format!("{k:<11} {v}  [{from}]\n")).collect()
    };
    deliver(o, &text, "", &format!("{} settings", rows.len()))?;
    Ok(0)
}

fn list_place(o: &Opts, now: i64) -> Result<u8, String> {
    let q = api::clean(o.target.as_deref().unwrap_or_default());
    let places = ui::step(1, 1, "Looking up the place", || api::search(&q))?;
    let context = export::context("list place", now, "", true);
    let text = match o.format {
        Format::Text => render::places_text(&places),
        Format::Json => render::places_json(&places, &q, &context),
        Format::Csv => render::places_csv(&places),
        Format::Md => render::places_markdown(&places, &q, now),
    };
    let meta = format!(
        "{{\n  \"export\": {context},\n  \"query\": {},\n  \"source\": \"{}\"\n}}\n",
        quote(&q),
        render::SOURCE
    );
    deliver(o, &text, &meta, &format!("{} places", places.len()))?;
    Ok(0)
}

fn weather(o: &Opts, now: i64) -> Result<u8, String> {
    let demo = o.demo.is_some();
    let (place, f): (Place, api::Forecast) = match &o.demo {
        Some(d) => demo::forecast(d, now).ok_or("unknown demo")?,
        None => {
            let saved = if o.target.is_none() { api::default_place()? } else { None };
            let q = o.target.clone().or(saved).ok_or(
                "no place given\n  Fix: weather luxembourg\n       save yours: weather edit place luxembourg\n       offline:    weather --demo rain",
            )?;
            let p = ui::step(1, 2, "Looking up the place", || api::search(&q))?.remove(0);
            let f = ui::step(2, 2, "Fetching the forecast", || api::forecast(&p))?;
            (p, f)
        }
    };
    if let Some(m) = f.stale_min {
        ui::note(&format!("! warning: service unreachable, using a forecast saved {m} min ago"));
    }

    if o.cmd == Cmd::Rain {
        let hours = window(&f.hours, now, o.next_min);
        let answer = rain::answer(hours);
        let word = match answer {
            rain::Answer::Wet => "wet",
            rain::Answer::Dry => "dry",
            rain::Answer::Unknown => "unknown",
        };
        let complete = render::complete(hours, 1);
        let context = export::context("show rain", now, &format!("\"next_min\": {}", o.next_min), complete);
        let text = match o.format {
            Format::Text => format!("{}: {}\n", place.label(), rain::sentence(hours, f.offset)),
            Format::Json => render::rain_json(&place, &f, hours, demo, &context, word, o.next_min),
            Format::Csv => render::csv(&f, hours),
            Format::Md => render::markdown(&place, &f, hours, demo, now, false),
        };
        deliver(o, &text, &render::meta_json(&place, &f, demo, &context), &format!("{} hours", hours.len()))?;
        return Ok(match answer {
            rain::Answer::Wet => 0,
            rain::Answer::Dry => 1,
            rain::Answer::Unknown => 2,
        });
    }

    let from = window(&f.hours, now, 48 * 60);
    let hours = &from[..o.hours.min(from.len())];
    if hours.is_empty() {
        return Err("the forecast does not cover the current time\n  Fix: check the system clock".into());
    }
    let context =
        export::context("show forecast", now, &format!("\"hours\": {}", o.hours), render::complete(hours, o.hours));
    let text = match o.format {
        Format::Json => render::json(&place, &f, hours, demo, &context),
        Format::Csv => render::csv(&f, hours),
        Format::Md => render::markdown(&place, &f, hours, demo, now, true),
        Format::Text => {
            let screen = std::io::stdout().is_terminal() && o.output.is_none();
            render::screen(&place, &f, hours, &render::Style { color: colors(o), art: screen || o.art })
        }
    };
    deliver(o, &text, &render::meta_json(&place, &f, demo, &context), &format!("{} hours", hours.len()))?;
    Ok(0)
}

fn run(o: &Opts) -> Result<u8, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "the system clock is wrong\n  Fix: set the date")?
        .as_secs() as i64;
    if let Some(p) = &o.output {
        export::check(p, o.format, o.force)?;
    }
    match o.cmd {
        Cmd::Forecast | Cmd::Rain => weather(o, now),
        Cmd::ListPlace => list_place(o, now),
        Cmd::EditPlace => edit_place(o),
        Cmd::RemovePlace => remove_place(o),
        Cmd::Config => show_config(o, now),
        Cmd::Doctor => {
            let checks = doctor::run();
            let text = match o.format {
                Format::Json => doctor::json(&checks, &export::context("doctor", now, "", true)),
                _ => doctor::text(&checks, colors(o)),
            };
            deliver(o, &text, "", &format!("{} checks", checks.len()))?;
            Ok(u8::from(!doctor::healthy(&checks)))
        }
        Cmd::Completion => {
            print(&args::completion(o.target.as_deref().unwrap_or_default()), false)?;
            Ok(0)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let flags = args.iter().take_while(|a| *a != "--");
    for a in flags {
        let text = match a.as_str() {
            "-h" | "--help" => args::HELP,
            "-V" | "--version" => concat!("weather ", env!("CARGO_PKG_VERSION"), "\n"),
            _ => continue,
        };
        return if print(text, false).is_ok() { ExitCode::SUCCESS } else { ExitCode::from(2) };
    }
    let result = args::parse(args.into_iter()).and_then(|o| {
        ui::init(ui::Ui { quiet: o.quiet, verbose: o.verbose, ascii: o.ascii });
        api::set_timeout(o.timeout);
        run(&o).map_err(|e| vec![e])
    });
    match result {
        Ok(c) => ExitCode::from(c),
        Err(errors) => {
            for e in errors {
                eprintln!("error: {e}");
            }
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
