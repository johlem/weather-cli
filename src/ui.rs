//! Messages on stderr: steps, timing, notes. Results never go through here.

use std::io::IsTerminal;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

#[derive(Default, Clone, Copy)]
pub struct Ui {
    pub quiet: bool,
    pub verbose: bool,
    pub ascii: bool,
}

static UI: OnceLock<Ui> = OnceLock::new();

pub fn init(ui: Ui) {
    let _ = UI.set(ui);
}

fn ui() -> Ui {
    UI.get().copied().unwrap_or_default()
}

pub fn quiet() -> bool {
    ui().quiet
}

/// Symbol of a state; always followed by a word.
pub fn symbol(state: &str) -> &'static str {
    match (state, ui().ascii) {
        ("ok", false) => "✓",
        ("failed", false) => "✗",
        ("running", false) => "▶",
        ("unchecked", false) => "·",
        ("ok", true) => "[ok]",
        ("failed", true) => "[x]",
        ("running", true) => "[>]",
        ("unchecked", true) => "[-]",
        _ => "!",
    }
}

/// Printed unless --quiet.
pub fn note(s: &str) {
    if !ui().quiet {
        eprintln!("{s}");
    }
}

/// Printed only with --verbose.
pub fn detail(s: &str) {
    if ui().verbose {
        eprintln!("  {s}");
    }
}

/// Runs one step of a job. A line with the elapsed time appears if it takes
/// time, in a terminal only. Past one second, or with --verbose, a line stays.
pub fn step<T>(n: usize, total: usize, name: &str, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let start = Instant::now();
    let live = std::io::stderr().is_terminal() && !ui().quiet;
    let (tx, rx) = channel::<()>();
    let ticker = live.then(|| {
        let line = format!("{} {n}/{total} {name}", symbol("running"));
        std::thread::spawn(move || {
            let mut shown = false;
            while rx.recv_timeout(Duration::from_millis(250)) == Err(RecvTimeoutError::Timeout) {
                eprint!("\r\x1b[K{line}  {} s", start.elapsed().as_secs());
                shown = true;
            }
            if shown {
                eprint!("\r\x1b[K");
            }
        })
    });
    let r = f();
    drop(tx);
    if let Some(t) = ticker {
        let _ = t.join();
    }
    let took = start.elapsed();
    if ui().verbose || took >= Duration::from_secs(1) {
        let state = if r.is_ok() { "ok" } else { "failed" };
        note(&format!("{} {n}/{total} {name}  {:.1} s", symbol(state), took.as_secs_f64()));
    }
    r
}
