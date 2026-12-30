//! Exports: context, CSV and Markdown cells, files.

use crate::args::Format;
use crate::json::quote;
use crate::render::iso;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

/// What a reader needs to know later: which tool, when, with which options.
pub fn context(command: &str, now: i64, options: &str, complete: bool) -> String {
    format!(
        "{{\"tool\": \"weather-cli\", \"version\": {}, \"generated\": {}, \"command\": {}, \"options\": {{{options}}}, \"complete\": {complete}}}",
        quote(env!("CARGO_PKG_VERSION")),
        quote(&iso(now, 0)),
        quote(command)
    )
}

/// Text cell for CSV. A spreadsheet runs cells that start with these characters.
pub fn csv_cell(s: &str) -> String {
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

/// Text received from outside must not become Markdown or HTML.
pub fn md(s: &str) -> String {
    s.chars().fold(String::new(), |mut out, c| {
        if "\\`*_[]<>|#!&".contains(c) {
            out.push('\\');
        }
        out.push(c);
        out
    })
}

fn sidecar(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".meta.json");
    p.into()
}

fn targets(path: &Path, format: Format) -> Vec<PathBuf> {
    let mut v = vec![path.to_path_buf()];
    if format == Format::Csv {
        v.push(sidecar(path));
    }
    v
}

/// Checked before any request, so that nothing is fetched for nothing.
pub fn check(path: &Path, format: Format, force: bool) -> Result<(), String> {
    for p in targets(path, format) {
        match p.symlink_metadata() {
            Ok(m) if m.is_dir() => {
                return Err(format!("{} is a folder\n  Fix: give a file name inside it", p.display()))
            }
            Ok(_) if !force => {
                return Err(format!("{} already exists\n  Fix: choose another name, or add --force", p.display()))
            }
            _ => {}
        }
    }
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if !parent.is_dir() {
        return Err(format!("the folder {0} does not exist\n  Fix: mkdir -p \"{0}\"", parent.display()));
    }
    Ok(())
}

/// Complete file or nothing: written aside, then renamed.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    // Follow links, and never replace a device such as /dev/stdout.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if path.metadata().is_ok_and(|m| !m.is_file()) {
        return std::fs::OpenOptions::new().write(true).open(&path)?.write_all(text.as_bytes());
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".tmp{}", std::process::id()));
    let tmp = PathBuf::from(tmp);
    let r = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .and_then(|_| std::fs::rename(&tmp, &path));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// Writes the result, and next to a CSV the context it has no room for.
pub fn save(path: &Path, format: Format, text: &str, meta: &str) -> Result<Vec<PathBuf>, String> {
    let files = targets(path, format);
    for (p, body) in files.iter().zip([text, meta]) {
        write(p, body).map_err(|e| {
            let hint = match e.kind() {
                ErrorKind::PermissionDenied => "choose a folder you can write to",
                _ => "check the free space and the file name",
            };
            format!("cannot write {}: {e}\n  Fix: {hint}", p.display())
        })?;
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells() {
        assert_eq!(csv_cell("=1+1"), "'=1+1");
        assert_eq!(csv_cell("@x,\"y\""), "\"'@x,\"\"y\"\"\"");
        assert_eq!(csv_cell("Paris"), "Paris");
        assert_eq!(md("<b>|x"), "\\<b\\>\\|x");
    }
    #[test]
    fn files_are_not_overwritten() {
        let dir = std::env::temp_dir().join(format!("weather-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.csv");
        assert!(check(&p, Format::Csv, false).is_ok());
        assert_eq!(save(&p, Format::Csv, "x", "{}").unwrap().len(), 2);
        assert!(check(&p, Format::Csv, false).unwrap_err().contains("--force"));
        assert!(check(&p, Format::Csv, true).is_ok());
        save(&p, Format::Csv, "y", "{}").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "y");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "no temporary file left");
        assert!(check(&dir, Format::Json, true).is_err());
        assert!(check(&dir.join("no/a.json"), Format::Json, false).unwrap_err().contains("mkdir"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
