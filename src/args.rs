//! Command line: commands, options, help, suggestions, shell completion.

use crate::api::clean;
use std::path::PathBuf;

pub const HELP: &str = "\
weather - the weather in your terminal

EXAMPLES
  weather --demo thunder                   try it offline, made-up data
  weather edit place \"luxembourg, LU\"      save your place, then just: weather
  weather show rain --next 3h && echo \"Take an umbrella\"
  weather paris --format csv --output paris.csv

COMMANDS
  weather [PLACE]               now + next 12 hours (short for show forecast)
  weather list place NAME       places with that name        (short: search)
  weather show rain [PLACE]     will it rain, or snow?       (short: rain)
  weather show forecast [PLACE]
  weather show config           settings and where they come from
  weather edit place PLACE      save your default place      (short: default)
  weather remove place          forget your default place
  weather doctor                check the installation and the service
  weather completion SHELL      completion script: bash, zsh or fish

PLACE
  A city (luxembourg), a city and its country (\"luxembourg, LU\"),
  or coordinates (49.61,6.13). Put \"--\" before a place that starts with \"-\"
  or looks like a command: weather -- rain

FORECAST OPTIONS
      --next DURATION   period checked by \"show rain\": 90min, 2h... (default 2h, max 24h)
      --hours N         hours displayed, 1 to 24 (default 12)
      --art             keep the drawing even outside a terminal
      --demo NAME       made-up data, no network:
                        sun, night, clouds, rain, gale, snow, thunder, fog

OUTPUT OPTIONS
      --format FORMAT   text (default), json, csv, md
      --json, --csv     short for --format json, --format csv
  -o, --output FILE     write to FILE; its extension (.json .csv .md .txt) sets the format
      --force           replace FILE if it exists
      --color WHEN      auto (default), always, never; NO_COLOR works too
      --no-color        short for --color never
      --ascii           ASCII characters only
  -q, --quiet           errors only; files and exports asked for are still written
  -v, --verbose         show requests, cache use and timing on stderr

OTHER OPTIONS
      --timeout SECONDS limit for each request, 1 to 120 (default 15)
  -n, --dry-run         with edit or remove: show what would change, change nothing
  -y, --yes             with remove: do not ask for confirmation
  -h, --help            this help
  -V, --version         version

EXIT CODES
  show rain: 0 = rain expected, 1 = dry, 2 = error or missing data
  doctor:    0 = all good, 1 = problem found, 2 = error
  others:    0 = success, 2 = error
  130 = interrupted with Ctrl+C

Data: Open-Meteo.com (CC BY 4.0), free API for non-commercial use.
An independent project by johlem.net (https://johlem.net)
";

/// Verbs and the objects they accept. Help is checked against it by a test.
const VERBS: [(&str, &[&str]); 4] =
    [("show", &["forecast", "rain", "config"]), ("list", &["place"]), ("edit", &["place"]), ("remove", &["place"])];
const SINGLE: [&str; 5] = ["doctor", "completion", "rain", "search", "default"];
const SHELLS: [&str; 3] = ["bash", "zsh", "fish"];
const FLAGS: [&str; 17] = [
    "--json",
    "--csv",
    "--art",
    "--ascii",
    "--force",
    "--no-color",
    "--quiet",
    "-q",
    "--verbose",
    "-v",
    "--dry-run",
    "-n",
    "--yes",
    "-y",
    "--help",
    "--version",
    "-h",
];
const VALUED: [&str; 8] = ["--next", "--hours", "--demo", "--format", "--output", "-o", "--color", "--timeout"];

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Cmd {
    Forecast,
    Rain,
    ListPlace,
    EditPlace,
    RemovePlace,
    Config,
    Doctor,
    Completion,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Format {
    Text,
    Json,
    Csv,
    Md,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Text => "text",
            Format::Json => "json",
            Format::Csv => "csv",
            Format::Md => "md",
        }
    }
    fn parse(s: &str) -> Option<Format> {
        Some(match s {
            "text" | "txt" => Format::Text,
            "json" => Format::Json,
            "csv" => Format::Csv,
            "md" | "markdown" => Format::Md,
            _ => return None,
        })
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Color {
    Auto,
    Always,
    Never,
}

#[derive(Debug)]
pub struct Opts {
    pub cmd: Cmd,
    /// Place, or shell name for `completion`.
    pub target: Option<String>,
    pub next_min: i64,
    pub hours: usize,
    pub format: Format,
    pub output: Option<PathBuf>,
    pub force: bool,
    pub art: bool,
    pub ascii: bool,
    pub color: Color,
    pub demo: Option<String>,
    pub quiet: bool,
    pub verbose: bool,
    pub timeout: u64,
    pub timeout_set: bool,
    pub dry_run: bool,
    pub yes: bool,
}

/// Every mistake found, each with its fix.
type Errors = Vec<String>;

fn fix(problem: impl std::fmt::Display, fix: impl std::fmt::Display) -> String {
    format!("{problem}\n  Fix: {fix}")
}

pub fn duration(s: &str) -> Option<i64> {
    let s = s.trim().to_lowercase();
    let min = if let Some(m) = s.strip_suffix("min").or_else(|| s.strip_suffix('m')) {
        m.trim().parse::<i64>().ok()?
    } else {
        s.strip_suffix('h').unwrap_or(&s).trim().parse::<i64>().ok()?.checked_mul(60)?
    };
    (1..=24 * 60).contains(&min).then_some(min)
}

/// Number of typing mistakes between two words; swapping two neighbors counts as one.
fn typos(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut m = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                m = m.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = m;
        }
    }
    d[a.len()][b.len()]
}

fn closest<'a>(word: &str, choices: impl IntoIterator<Item = &'a str>, max: usize) -> Option<&'a str> {
    choices.into_iter().map(|c| (typos(word, c), c)).filter(|(n, _)| *n <= max).min_by_key(|(n, _)| *n).map(|(_, c)| c)
}

/// Finds the command, and how many words it takes. Anything else is a place:
/// a word is only refused when it is very close to a command, because sending
/// a typo to the geocoding service would leak it and return nonsense.
fn command(words: &[String], more: bool) -> Result<(Cmd, usize), String> {
    let Some(first) = words.first().map(String::as_str) else {
        return Ok((Cmd::Forecast, 0));
    };
    let second = words.get(1).map(String::as_str);
    let rest = |n: usize| words[n..].iter().map(|w| format!(" {}", clean(w))).collect::<String>();
    let as_place = || format!("for a place with that name: weather -- {}", rest(0).trim_start());
    let wrong = |right: String| {
        Err(fix(format!("unknown command \"{}\"", clean(first)), format!("weather {right}\n       {}", as_place())))
    };
    match first {
        "rain" => return Ok((Cmd::Rain, 1)),
        "search" => return Ok((Cmd::ListPlace, 1)),
        "default" => return Ok((Cmd::EditPlace, 1)),
        "doctor" => return Ok((Cmd::Doctor, 1)),
        "completion" => return Ok((Cmd::Completion, 1)),
        _ => {}
    }
    if let Some((verb, objects)) = VERBS.iter().find(|(v, _)| *v == first) {
        let known = |o: &str| match (*verb, o) {
            ("show", "forecast") => Some(Cmd::Forecast),
            ("show", "rain") => Some(Cmd::Rain),
            ("show", "config") => Some(Cmd::Config),
            ("list", "place") => Some(Cmd::ListPlace),
            ("edit", "place") => Some(Cmd::EditPlace),
            ("remove", "place") => Some(Cmd::RemovePlace),
            _ => None,
        };
        return match second {
            Some(o) if known(o).is_some() => Ok((known(o).unwrap_or(Cmd::Forecast), 2)),
            None if !more => Err(fix(
                format!("\"{verb}\" needs an object: {}", objects.join(", ")),
                format!("weather {verb} {}\n       {}", objects[0], as_place()),
            )),
            Some(o) => match closest(o, objects.iter().copied(), 1) {
                Some(right) => Err(fix(
                    format!("cannot {verb} \"{}\"", clean(o)),
                    format!("weather {verb} {right}{}\n       {}", rest(2), as_place()),
                )),
                None if VERBS.iter().any(|(_, all)| all.contains(&o)) => Err(fix(
                    format!("cannot {verb} \"{o}\"; possible: {}", objects.join(", ")),
                    format!("weather {verb} {}", objects[0]),
                )),
                // "Show Low" is a town in Arizona, "List" one in Germany.
                None => Ok((Cmd::Forecast, 0)),
            },
            None => Ok((Cmd::Forecast, 0)),
        };
    }
    let low = first.to_lowercase();
    // Long commands: one mistake is enough to recognize them.
    if let Some(right) = closest(&low, ["search", "default", "doctor", "completion"], 1).filter(|r| *r != low) {
        return wrong(format!("{right}{}", rest(1)));
    }
    // Short ones look like real towns (Bain, Lint, Stow): ask for more evidence.
    if let Some((verb, objects)) = VERBS.iter().find(|(v, _)| typos(&low, v) == 1) {
        if let Some(right) = second.and_then(|s| closest(s, objects.iter().copied(), 1)) {
            return wrong(format!("{verb} {right}{}", rest(2)));
        }
    }
    if second.is_some() && ["arin", "rian", "rani"].contains(&low.as_str()) {
        return wrong(format!("rain{}", rest(1)));
    }
    Ok((Cmd::Forecast, 0))
}

pub fn parse(args: impl Iterator<Item = String>) -> Result<Opts, Errors> {
    let mut o = Opts {
        cmd: Cmd::Forecast,
        target: None,
        next_min: 120,
        hours: 12,
        format: Format::Text,
        output: None,
        force: false,
        art: false,
        ascii: false,
        color: Color::Auto,
        demo: None,
        quiet: false,
        verbose: false,
        timeout: 15,
        timeout_set: false,
        dry_run: false,
        yes: false,
    };
    let mut errors: Errors = Vec::new();
    let (mut words, mut raw_words) = (Vec::<String>::new(), Vec::<String>::new());
    let (mut raw, mut next_used, mut hours_used) = (false, false, false);
    let mut format: Option<Format> = None;
    let mut it = args.peekable();
    while let Some(a) = it.next() {
        if raw {
            raw_words.push(a);
            continue;
        }
        if a == "--" {
            raw = true;
            continue;
        }
        if !a.starts_with('-') {
            words.push(a);
            continue;
        }
        let (key, inline) = match a.split_once('=') {
            Some((k, v)) if VALUED.contains(&k) => (k.to_string(), Some(v.to_string())),
            _ => (a.clone(), None),
        };
        let mut set_format = |f: Format, errors: &mut Errors| {
            if format.is_some_and(|old| old != f) {
                errors.push(fix("two different formats requested", "keep only one of --format, --json, --csv"));
            }
            format = Some(f);
        };
        if VALUED.contains(&key.as_str()) {
            let Some(v) = inline.or_else(|| it.next_if(|v| !v.starts_with("--"))) else {
                errors.push(fix(format!("{key} needs a value"), "see weather --help"));
                continue;
            };
            match key.as_str() {
                "--next" => {
                    next_used = true;
                    match duration(&v) {
                        Some(d) => o.next_min = d,
                        None => errors
                            .push(fix("--next needs a duration between 1min and 24h", "--next 90min, or --next 2h")),
                    }
                }
                "--hours" => {
                    hours_used = true;
                    match v.parse().ok().filter(|n| (1..=24).contains(n)) {
                        Some(n) => o.hours = n,
                        None => errors.push(fix("--hours needs a number from 1 to 24", "--hours 12")),
                    }
                }
                "--timeout" => match v.parse().ok().filter(|n| (1..=120).contains(n)) {
                    Some(n) => (o.timeout, o.timeout_set) = (n, true),
                    None => errors.push(fix("--timeout needs a number of seconds from 1 to 120", "--timeout 30")),
                },
                "--format" => match Format::parse(&v) {
                    Some(f) => set_format(f, &mut errors),
                    None => {
                        errors.push(fix(format!("unknown format \"{}\"", clean(&v)), "--format text, json, csv or md"))
                    }
                },
                "--color" => match v.as_str() {
                    "auto" => o.color = Color::Auto,
                    "always" => o.color = Color::Always,
                    "never" => o.color = Color::Never,
                    _ => errors.push(fix("--color needs auto, always or never", "--color never")),
                },
                "--demo" => match crate::demo::forecast(&v, 0) {
                    Some(_) => o.demo = Some(v),
                    None => errors.push(fix(
                        format!("unknown demo \"{}\"", clean(&v)),
                        format!("--demo with one of: {}", crate::demo::NAMES),
                    )),
                },
                _ if v.is_empty() => errors.push(fix("--output needs a file name", "--output weather.csv")),
                _ => o.output = (v != "-").then(|| PathBuf::from(v)),
            }
            continue;
        }
        match a.as_str() {
            "--json" => set_format(Format::Json, &mut errors),
            "--csv" => set_format(Format::Csv, &mut errors),
            "--art" => o.art = true,
            "--ascii" => o.ascii = true,
            "--force" => o.force = true,
            "--no-color" => o.color = Color::Never,
            "--quiet" | "-q" => o.quiet = true,
            "--verbose" | "-v" => o.verbose = true,
            "--dry-run" | "-n" => o.dry_run = true,
            "--yes" | "-y" => o.yes = true,
            _ => {
                let name = a.split('=').next().unwrap_or(&a);
                let near = closest(name, FLAGS.into_iter().chain(VALUED).filter(|f| f.starts_with("--")), 2);
                let hint = match near {
                    Some(n) if name.starts_with("--") => format!("did you mean {n}?"),
                    _ if a[1..].starts_with(|c: char| c.is_ascii_digit()) => {
                        format!("for coordinates: weather -- {}", clean(&a))
                    }
                    _ => "see weather --help".into(),
                };
                errors.push(fix(format!("unknown option {}", clean(&a)), hint));
            }
        }
    }
    match command(&words, !raw_words.is_empty()) {
        Ok((cmd, used)) => {
            o.cmd = cmd;
            words.drain(..used);
        }
        Err(e) => {
            errors.push(e);
            return Err(errors);
        }
    }
    words.extend(raw_words);
    let target = words.join(" ").trim().to_string();
    o.target = (!target.is_empty()).then_some(target);

    // ---------- consistency ----------
    if let (None, Some(p)) = (format, &o.output) {
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        format = Format::parse(&ext);
        if format.is_none() {
            errors.push(fix(
                format!("cannot tell the format of {}", clean(&p.to_string_lossy())),
                "use .json, .csv, .md or .txt, or add --format",
            ));
        }
    }
    o.format = format.unwrap_or(Format::Text);
    use Cmd::*;
    let only = |ok: bool, given: bool, option: &str, with: &str, errors: &mut Errors| {
        if given && !ok {
            errors.push(fix(format!("{option} only works with {with}"), format!("remove {option}")));
        }
    };
    let weather = matches!(o.cmd, Forecast | Rain);
    only(o.cmd == Rain, next_used, "--next", "\"weather show rain\"", &mut errors);
    only(o.cmd == Forecast, hours_used, "--hours", "the forecast", &mut errors);
    only(o.cmd == Forecast, o.art, "--art", "the forecast", &mut errors);
    only(weather, o.demo.is_some(), "--demo", "the forecast and \"show rain\"", &mut errors);
    only(matches!(o.cmd, EditPlace | RemovePlace), o.dry_run, "--dry-run", "edit and remove", &mut errors);
    only(o.cmd == RemovePlace, o.yes, "--yes", "remove", &mut errors);
    only(o.output.is_some(), o.force, "--force", "--output", &mut errors);
    if o.quiet && o.verbose {
        errors.push(fix("--quiet and --verbose contradict each other", "keep one"));
    }
    let formats: &[Format] = match o.cmd {
        Forecast | Rain | ListPlace => &[Format::Text, Format::Json, Format::Csv, Format::Md],
        Config | Doctor => &[Format::Text, Format::Json],
        EditPlace | RemovePlace | Completion => &[Format::Text],
    };
    if !formats.contains(&o.format) {
        let names: Vec<_> = formats.iter().map(|f| f.name()).collect();
        errors.push(fix(
            format!("this command has no {} output", o.format.name()),
            format!("possible: {}", names.join(", ")),
        ));
    }
    if matches!(o.cmd, EditPlace | RemovePlace | Completion) && o.output.is_some() {
        errors.push(fix("this command has no result to export", "remove --output"));
    }
    match (o.cmd, &o.target) {
        (ListPlace, None) => errors.push(fix("no place given", "weather list place luxembourg")),
        (EditPlace, None) => errors.push(fix("no place given", "weather edit place luxembourg")),
        (RemovePlace, Some(_)) => {
            errors.push(fix("\"remove place\" forgets the saved place and takes no name", "weather remove place"))
        }
        (Config, Some(_)) => errors.push(fix("\"show config\" takes no argument", "weather show config")),
        (Doctor, Some(_)) => errors.push(fix("\"doctor\" takes no argument", "weather doctor")),
        (Completion, t) if !t.as_deref().is_some_and(|t| SHELLS.contains(&t)) => {
            errors.push(fix("completion needs a shell: bash, zsh or fish", "weather completion bash"))
        }
        _ => {}
    }
    if errors.is_empty() {
        Ok(o)
    } else {
        Err(errors)
    }
}

// ---------- completion ----------

/// Completion never runs `weather`, so it never touches the network.
pub fn completion(shell: &str) -> String {
    let verbs = VERBS.iter().map(|(v, _)| *v).chain(SINGLE).collect::<Vec<_>>().join(" ");
    let options = FLAGS.into_iter().chain(VALUED).filter(|f| f.starts_with("--")).collect::<Vec<_>>().join(" ");
    let demos = crate::demo::NAMES.replace(',', "");
    let shells = SHELLS.join(" ");
    let bash_like = || {
        let cases: String = VERBS.iter().map(|(v, o)| format!("      {v}) words=\"{}\" ;;\n", o.join(" "))).collect();
        format!(
            r#"_weather() {{
  local cur="${{COMP_WORDS[COMP_CWORD]}}" prev="${{COMP_WORDS[COMP_CWORD-1]}}" words=""
  COMPREPLY=()
  case "$prev" in
    --format) words="text json csv md" ;;
    --color) words="auto always never" ;;
    --demo) words="{demos}" ;;
    -o|--output) COMPREPLY=($(compgen -f -- "$cur")); return ;;
    --next|--hours|--timeout) return ;;
    *) if [[ "$cur" == -* ]]; then words="{options}"
    elif [[ $COMP_CWORD -eq 1 ]]; then words="{verbs}"
    elif [[ $COMP_CWORD -eq 2 ]]; then case "$prev" in
{cases}      completion) words="{shells}" ;;
    esac; fi ;;
  esac
  COMPREPLY=($(compgen -W "$words" -- "$cur"))
}}
complete -F _weather weather
"#
        )
    };
    match shell {
        "zsh" => {
            format!("autoload -U +X compinit && compinit\nautoload -U +X bashcompinit && bashcompinit\n{}", bash_like())
        }
        "fish" => {
            let mut s = format!(
                "complete -c weather -f\ncomplete -c weather -n __fish_use_subcommand -a '{verbs}'\n\
                 complete -c weather -n '__fish_seen_subcommand_from completion' -a '{shells}'\n"
            );
            for (v, o) in VERBS {
                s.push_str(&format!(
                    "complete -c weather -n 'test (count (commandline -opc)) -eq 2; and __fish_seen_subcommand_from {v}' -a '{}'\n",
                    o.join(" ")
                ));
            }
            for f in FLAGS.iter().filter(|f| f.starts_with("--")) {
                s.push_str(&format!("complete -c weather -l {}\n", &f[2..]));
            }
            for (f, values) in [
                ("format", "text json csv md"),
                ("color", "auto always never"),
                ("demo", &*demos),
                ("next", ""),
                ("hours", ""),
                ("timeout", ""),
            ] {
                s.push_str(&format!("complete -c weather -x -l {f} -a '{values}'\n"));
            }
            s + "complete -c weather -r -F -s o -l output\n"
        }
        _ => bash_like(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &[&str]) -> Result<Opts, Errors> {
        parse(s.iter().map(|x| x.to_string()))
    }
    fn cmd(s: &[&str]) -> (Cmd, Option<String>) {
        let o = p(s).unwrap_or_else(|e| panic!("{s:?}: {e:?}"));
        (o.cmd, o.target)
    }
    fn err(s: &[&str]) -> String {
        p(s).expect_err(&format!("{s:?}")).join("\n")
    }

    #[test]
    fn long_and_short_commands_are_the_same() {
        for (long, short) in [
            (&["show", "rain", "new", "york"][..], &["rain", "new", "york"][..]),
            (&["list", "place", "paris"], &["search", "paris"]),
            (&["edit", "place", "paris"], &["default", "paris"]),
            (&["show", "forecast", "paris"], &["paris"]),
            (&["show", "forecast"], &[]),
        ] {
            assert_eq!(cmd(long), cmd(short));
        }
        assert_eq!(p(&["rain", "new", "york", "--next=90min"]).unwrap().next_min, 90);
    }
    #[test]
    fn towns_named_like_commands() {
        let place = |s: &str| (Cmd::Forecast, Some(s.to_string()));
        assert_eq!(cmd(&["--", "rain"]), place("rain"));
        assert_eq!(cmd(&["--", "-33.87,151.21"]), place("-33.87,151.21"));
        for town in ["Show Low", "Bain de Bretagne", "Lint, BE", "Stow, Ohio", "Iran", "Rian", "Edin", "Seaside"] {
            let words: Vec<&str> = town.split(' ').collect();
            assert_eq!(cmd(&words), place(town));
        }
    }
    #[test]
    fn typos_are_not_sent_as_places() {
        assert!(err(&["serach", "luxembourg"]).contains("weather search luxembourg"));
        assert!(err(&["defualt", "paris"]).contains("weather default paris"));
        assert!(err(&["shwo", "rain"]).contains("weather show rain"));
        assert!(err(&["show", "rian", "paris"]).contains("weather show rain paris"));
        assert!(err(&["rian", "paris"]).contains("weather rain paris"));
        assert!(err(&["remove"]).contains("needs an object"));
        assert!(err(&["list", "rain"]).contains("cannot list"));
        assert_eq!((typos("serach", "search"), typos("", "ab"), typos("rain", "iran")), (1, 2, 2));
    }
    #[test]
    fn every_mistake_is_reported() {
        let e = p(&["--nope", "--hours", "99", "--fromat", "json"]).unwrap_err();
        assert_eq!(e.len(), 3, "{e:?}");
        assert!(e.iter().all(|e| e.contains("\n  Fix: ")) && e[2].contains("--format"), "{e:?}");
        for bad in [
            &["--hours", "0"][..],
            &["--next", "2h"],
            &["rain", "--next", "25h"],
            &["--json", "--csv"],
            &["--json", "--format", "md"],
            &["default"],
            &["--next"],
            &["--output", "--json"],
            &["--output", "x.pdf"],
            &["--force"],
            &["--timeout", "0"],
            &["-q", "-v"],
            &["doctor", "--csv"],
            &["remove", "place", "paris"],
            &["completion", "tcsh"],
            &["search", "paris", "--demo", "rain"],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }
    #[test]
    fn output_sets_the_format() {
        let f = |s: &[&str]| p(s).unwrap().format;
        assert_eq!(f(&["-o", "a.csv"]), Format::Csv);
        assert_eq!(f(&["-o", "a.MD"]), Format::Md);
        assert_eq!(f(&["-o", "a.dat", "--json"]), Format::Json);
        assert_eq!(f(&["-o", "-"]), Format::Text);
        assert_eq!(f(&["rain", "--json"]), Format::Json);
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
    fn help_and_completion_cover_everything() {
        for f in FLAGS.into_iter().chain(VALUED) {
            assert!(HELP.contains(f), "{f} missing from help");
        }
        for (v, objects) in VERBS {
            for o in objects {
                assert!(HELP.contains(&format!("weather {v} {o}")), "{v} {o}");
            }
        }
        for s in SHELLS {
            let c = completion(s);
            assert!(c.contains("doctor") && c.contains("timeout") && c.contains("config"), "{s}");
        }
        assert!(HELP.lines().all(|l| l.chars().count() <= 90));
    }
}
