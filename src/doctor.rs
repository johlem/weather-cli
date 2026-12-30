//! `weather doctor`: what works, what does not, and how to fix it.

use crate::json::quote;
use crate::{api, ui};

pub struct Check {
    name: &'static str,
    /// `None`: not checked, which is never the same as fine.
    ok: Option<bool>,
    detail: String,
    fix: Option<String>,
}

impl Check {
    fn new(name: &'static str, r: Result<String, String>) -> Check {
        match r {
            Ok(detail) => Check { name, ok: Some(true), detail, fix: None },
            Err(e) => {
                let (detail, fix) = match e.split_once("\n  Fix: ") {
                    Some((d, f)) => (d.to_string(), Some(f.to_string())),
                    None => (e, None),
                };
                Check { name, ok: Some(false), detail, fix }
            }
        }
    }
    fn state(&self) -> (&'static str, &'static str) {
        let rich = std::env::var("COLORTERM").is_ok_and(|c| c == "truecolor" || c == "24bit");
        match self.ok {
            Some(true) => ("ok", if rich { "38;2;163;196;163" } else { "32" }),
            Some(false) => ("failed", if rich { "38;2;224;160;160" } else { "31" }),
            None => ("unchecked", if rich { "38;2;168;168;165" } else { "90" }),
        }
    }
}

fn curl_version() -> Result<String, String> {
    let out = std::process::Command::new("curl").args(["--disable", "--version"]).output();
    match out {
        Ok(o) if o.status.success() => {
            Ok(api::clean(String::from_utf8_lossy(&o.stdout).split(" (").next().unwrap_or("curl")))
        }
        _ => Err("curl not found or not working\n  Fix: install curl".into()),
    }
}

pub fn run() -> Vec<Check> {
    let mut v = vec![Check::new("curl", curl_version())];
    v.push(Check::new(
        "default place",
        api::default_place().map(|p| p.unwrap_or_else(|| "none saved (optional)".into())),
    ));
    v.push(Check::new("cache", api::check_cache().map(|d| d.display().to_string())));
    let curl = v[0].ok == Some(true);
    for (i, (name, geo)) in [("geocoding service", true), ("forecast service", false)].into_iter().enumerate() {
        v.push(if curl {
            Check::new(name, ui::step(i + 1, 2, name, || api::probe(geo)).map(|_| "answers".into()))
        } else {
            Check { name, ok: None, detail: "needs curl".into(), fix: None }
        });
    }
    v
}

pub fn healthy(v: &[Check]) -> bool {
    v.iter().all(|c| c.ok == Some(true))
}

pub fn text(v: &[Check], color: bool) -> String {
    let mut out = String::new();
    for c in v {
        let (state, code) = c.state();
        let word = if state == "unchecked" { "not checked" } else { state };
        let mark = format!("{} {:<18} {word:<12}", ui::symbol(state), c.name);
        let mark = if color { format!("\x1b[{code}m{mark}\x1b[0m") } else { mark };
        out.push_str(&format!("  {mark} {}\n", c.detail));
        if let Some(f) = &c.fix {
            out.push_str(&format!("      Fix: {f}\n"));
        }
    }
    let n = |s: Option<bool>| v.iter().filter(|c| c.ok == s).count();
    out + &format!("\n{} checks: {} ok, {} failed, {} not checked\n", v.len(), n(Some(true)), n(Some(false)), n(None))
}

pub fn json(v: &[Check], context: &str) -> String {
    let list: Vec<String> = v
        .iter()
        .map(|c| {
            format!(
                "    {{\"name\": {}, \"state\": {}, \"detail\": {}, \"fix\": {}}}",
                quote(c.name),
                quote(c.state().0),
                quote(&c.detail),
                c.fix.as_deref().map_or("null".into(), quote)
            )
        })
        .collect();
    format!(
        "{{\n  \"export\": {context},\n  \"healthy\": {},\n  \"checks\": [\n{}\n  ]\n}}\n",
        healthy(v),
        list.join(",\n")
    )
}
