//! Open-Meteo access: geocoding, forecasts, local cache.
//! HTTPS transport is delegated to the system `curl`.

use crate::json::Json;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

/// Past this age, fetch a new forecast.
const FRESH: Duration = Duration::from_secs(10 * 60);
/// When offline, accept a forecast up to this age, with a warning.
const STALE: Duration = Duration::from_secs(6 * 3600);
const GEO_FRESH: Duration = Duration::from_secs(30 * 86400);
/// Hours requested: 24 displayed, 6 spare for offline use, 1 for the precipitation shift.
const HOURS: usize = 32;

static TIMEOUT: OnceLock<u64> = OnceLock::new();

/// Limit for each request, in seconds.
pub fn set_timeout(seconds: u64) {
    let _ = TIMEOUT.set(seconds);
}

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub name: String,
    pub region: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
}

impl Place {
    pub fn label(&self) -> String {
        [&self.name, &self.region, &self.country]
            .into_iter()
            .filter(|s| !s.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Debug, Clone)]
pub struct Now {
    pub time: i64,
    pub interval_min: Option<i64>,
    pub temp: Option<f64>,
    pub feels: Option<f64>,
    pub precip: Option<f64>,
    pub code: Option<u8>,
    pub wind: Option<f64>,
    pub wind_dir: Option<f64>,
    pub day: bool,
}

/// Forecast for the hour STARTING at `time`.
#[derive(Debug, Clone)]
pub struct Hour {
    pub time: i64,
    pub temp: Option<f64>,
    /// Total between `time` and `time` + 1 h. `None` = missing data, never zero.
    pub precip: Option<f64>,
    pub prob: Option<f64>,
    pub snow: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Forecast {
    pub offset: i64,
    pub now: Now,
    pub hours: Vec<Hour>,
    /// Age in minutes if the data comes from a stale cache (offline).
    pub stale_min: Option<u64>,
}

/// Strips control characters: received text must not be able to drive the terminal.
pub fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(120)
        .collect()
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn fetch(url: &str) -> Result<String, String> {
    let limit = TIMEOUT.get().copied().unwrap_or(15);
    crate::ui::detail(&format!("GET {url}"));
    // `--disable` ignores ~/.curlrc. The URL goes through standard input,
    // so the location does not show up in the process list.
    let mut child = Command::new("curl")
        .args(["--disable", "--silent", "--show-error", "--proto", "=https"])
        .args(["--connect-timeout", &limit.min(5).to_string(), "--max-time", &limit.to_string()])
        .args(["--max-filesize", "1000000", "--write-out", "\n%{http_code}"])
        .args(["--user-agent", concat!("weather-cli/", env!("CARGO_PKG_VERSION")), "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "curl not found\n  Fix: install curl, then run: weather doctor".to_string(),
            _ => format!("could not run curl: {e}"),
        })?;
    if let Some(mut i) = child.stdin.take() {
        // A failure here will show up in curl's exit code.
        let _ = writeln!(i, "url = \"{url}\"");
    }
    let out = child.wait_with_output().map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(match out.status.code() {
            Some(5..=7) => {
                "cannot reach the weather service\n  Fix: check your connection, then run: weather doctor".into()
            }
            Some(28) => format!(
                "the weather service did not answer in time\n  Fix: try again, or wait longer: --timeout {}",
                (limit * 2).min(120)
            ),
            _ => format!(
                "{}\n  Fix: check your network, proxy and system clock, then run: weather doctor",
                clean(String::from_utf8_lossy(&out.stderr).trim())
            ),
        });
    }
    let text = String::from_utf8(out.stdout).map_err(|_| "unreadable response")?;
    let (body, status) = text.rsplit_once('\n').ok_or("empty response")?;
    match status {
        "200" => Ok(body.to_string()),
        "429" => Err("too many requests to Open-Meteo\n  Fix: wait a few minutes, then try again".into()),
        s => {
            let reason = Json::parse(body).ok().and_then(|j| j.get("reason").and_then(Json::str).map(clean));
            Err(format!(
                "Open-Meteo answered {s}: {}\n  Fix: try again later; to check the service: weather doctor",
                reason.unwrap_or_else(|| "no explanation".into())
            ))
        }
    }
}

// ---------- local files ----------

fn dir(xdg: &str, fallback: &str) -> Option<PathBuf> {
    let base = std::env::var_os(xdg)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(fallback)))?;
    Some(base.join("weather-cli"))
}

/// Atomic write, readable by the user only (a location is private data).
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let parent = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    let mut d = std::fs::DirBuilder::new();
    d.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        d.mode(0o700);
        o.mode(0o600);
    }
    d.create(parent)?;
    o.open(&tmp)?.write_all(text.as_bytes())?;
    std::fs::rename(&tmp, path)
}

fn cache_path(kind: &str, key: &str) -> Option<PathBuf> {
    // FNV-1a: only used to name a file, not for security.
    let h = key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    Some(dir("XDG_CACHE_HOME", ".cache")?.join(format!("{kind}-{h:016x}.json")))
}

/// Content and age. The file starts with its key, to rule out collisions.
fn cache_read(path: &Path, key: &str) -> Option<(String, Duration)> {
    let age = SystemTime::now().duration_since(path.metadata().ok()?.modified().ok()?).ok()?;
    let text = std::fs::read_to_string(path).ok()?;
    let (k, body) = text.split_once('\n')?;
    (k == key).then(|| (body.to_string(), age))
}

/// Returns the value and, if it comes from a stale cache, its age.
fn cached<T>(
    kind: &str,
    url: &str,
    fresh: Duration,
    stale: Duration,
    parse: impl Fn(&str) -> Result<T, String>,
) -> Result<(T, Option<Duration>), String> {
    let path = cache_path(kind, url);
    let old = path.as_deref().and_then(|p| cache_read(p, url)).and_then(|(b, age)| parse(&b).ok().map(|v| (v, age)));
    let old = match old {
        Some((v, age)) if age < fresh => {
            crate::ui::detail(&format!("{kind} read from cache, {} min old", age.as_secs() / 60));
            return Ok((v, None));
        }
        o => o,
    };
    match fetch(url).and_then(|b| parse(&b).map(|v| (v, b))) {
        Ok((v, body)) => {
            if let Some(p) = &path {
                // The cache is a convenience: its failure must not block the forecast.
                let _ = write_private(p, &format!("{url}\n{body}"));
            }
            Ok((v, None))
        }
        Err(e) => match old {
            Some((v, age)) if age < stale => Ok((v, Some(age))),
            _ => Err(e),
        },
    }
}

pub fn place_file() -> Option<PathBuf> {
    Some(dir("XDG_CONFIG_HOME", ".config")?.join("place"))
}

pub fn cache_dir() -> Option<PathBuf> {
    dir("XDG_CACHE_HOME", ".cache")
}

/// The saved place, or `None` if there is none. A file that cannot be read is an error.
pub fn default_place() -> Result<Option<String>, String> {
    let Some(p) = place_file() else { return Ok(None) };
    match std::fs::read_to_string(&p) {
        Ok(s) => Ok(Some(clean(s.trim())).filter(|s| !s.is_empty())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {0}: {e}\n  Fix: chmod u+rw \"{0}\"", p.display())),
    }
}

/// Returns false if there was nothing to forget.
pub fn remove_default_place() -> Result<bool, String> {
    let Some(p) = place_file() else { return Ok(false) };
    match std::fs::remove_file(&p) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("cannot delete {}: {e}\n  Fix: check the rights on its folder", p.display())),
    }
}

/// Creates a file in the cache, then deletes it.
pub fn check_cache() -> Result<PathBuf, String> {
    let d = cache_dir().ok_or("HOME is not set\n  Fix: export HOME")?;
    let p = d.join("doctor");
    write_private(&p, "")
        .and_then(|_| std::fs::remove_file(&p))
        .map_err(|e| format!("cannot write in {0}: {e}\n  Fix: check the rights on {0}", d.display()))?;
    Ok(d)
}

/// The two services, asked about places that say nothing about the user.
pub fn probe(geocoding: bool) -> Result<(), String> {
    let url = if geocoding {
        "https://geocoding-api.open-meteo.com/v1/search?name=Berlin&count=1&format=json"
    } else {
        "https://api.open-meteo.com/v1/forecast?latitude=0&longitude=0&current=temperature_2m"
    };
    Json::parse(&fetch(url)?).map(|_| ())
}

pub fn set_default_place(name: &str) -> Result<PathBuf, String> {
    let p = place_file().ok_or("HOME is not set\n  Fix: export HOME")?;
    write_private(&p, &format!("{name}\n"))
        .map_err(|e| format!("cannot write {}: {e}\n  Fix: check the rights on its folder", p.display()))?;
    Ok(p)
}

// ---------- Open-Meteo ----------

/// "49.61,6.13": direct coordinates, no geocoding.
fn coords(s: &str) -> Option<Place> {
    let (a, b) = s.split_once(',')?;
    let (lat, lon) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then(|| Place {
        name: format!("{lat:.2}, {lon:.2}"),
        region: String::new(),
        country: String::new(),
        lat,
        lon,
    })
}

pub fn search(query: &str) -> Result<Vec<Place>, String> {
    if let Some(p) = coords(query) {
        return Ok(vec![p]);
    }
    for url in search_urls(query) {
        let (places, _) = cached("place", &url, GEO_FRESH, GEO_FRESH * 12, parse_places)?;
        if !places.is_empty() {
            return Ok(places);
        }
    }
    Err(format!(
        "no place found for \"{}\"\n  Fix: check the spelling, try the English name, or use coordinates: 49.61,6.13",
        clean(query)
    ))
}

/// "Berlin, DE": two letters mean a country first. Otherwise Open-Meteo gives
/// priority to regions and reads "Delaware". If the country yields nothing,
/// let the service interpret it ("Portland, OR").
fn search_urls(query: &str) -> Vec<String> {
    let q = query.trim().to_lowercase();
    let url = |name: &str, extra: &str| {
        format!(
            "https://geocoding-api.open-meteo.com/v1/search?name={}&count=10&language=en&format=json{extra}",
            encode(name)
        )
    };
    let mut urls = Vec::new();
    if let Some((name, cc)) = q.split_once(',') {
        let cc = cc.trim();
        if cc.len() == 2 && cc.bytes().all(|b| b.is_ascii_lowercase()) {
            urls.push(url(name.trim(), &format!("&countryCode={}", cc.to_uppercase())));
        }
    }
    urls.push(url(&q, ""));
    urls
}

fn parse_places(body: &str) -> Result<Vec<Place>, String> {
    let j = Json::parse(body)?;
    let Some(results) = j.get("results").and_then(Json::arr) else {
        return Ok(Vec::new());
    };
    let text = |r: &Json, k: &str| r.get(k).and_then(Json::str).map(clean).unwrap_or_default();
    Ok(results
        .iter()
        .filter_map(|r| {
            Some(Place {
                name: text(r, "name"),
                region: text(r, "admin1"),
                country: text(r, "country"),
                lat: r.get("latitude")?.num()?,
                lon: r.get("longitude")?.num()?,
            })
        })
        .collect())
}

pub fn forecast(p: &Place) -> Result<Forecast, String> {
    // Two decimals, about 1 km: enough for weather, without revealing an address.
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.2}&longitude={:.2}\
         &current=temperature_2m,apparent_temperature,precipitation,weather_code,wind_speed_10m,wind_direction_10m,is_day\
         &hourly=temperature_2m,precipitation,precipitation_probability,snowfall\
         &forecast_hours={HOURS}&timezone=auto&timeformat=unixtime",
        p.lat, p.lon
    );
    let (mut f, age) = cached("forecast", &url, FRESH, STALE, parse_forecast)?;
    f.stale_min = age.map(|a| a.as_secs() / 60);
    Ok(f)
}

pub fn parse_forecast(body: &str) -> Result<Forecast, String> {
    let j = Json::parse(body)?;
    let missing = |k: &str| format!("incomplete response from Open-Meteo: \"{k}\" is missing");
    let cur = j.get("current").ok_or_else(|| missing("current"))?;
    let hourly = j.get("hourly").ok_or_else(|| missing("hourly"))?;
    let c = |k: &str| cur.get(k).and_then(Json::num);
    let times = hourly.get("time").and_then(Json::arr).ok_or_else(|| missing("hourly.time"))?;
    let at = |k: &str, i: usize| hourly.get(k).and_then(Json::arr).and_then(|a| a.get(i)).and_then(Json::num);
    let mut hours = Vec::new();
    for i in 0..times.len().saturating_sub(1) {
        let t = times[i].num().ok_or_else(|| missing("hourly.time"))? as i64;
        let next = times[i + 1].num().ok_or_else(|| missing("hourly.time"))? as i64;
        if next != t + 3600 {
            return Err("unexpected response from Open-Meteo: hours are not consecutive".into());
        }
        // Open-Meteo gives the total for the PRECEDING hour: rain falling
        // between 17:00 and 18:00 is found in the 18:00 entry.
        hours.push(Hour {
            time: t,
            temp: at("temperature_2m", i),
            precip: at("precipitation", i + 1),
            prob: at("precipitation_probability", i + 1),
            snow: at("snowfall", i + 1),
        });
    }
    if hours.is_empty() {
        return Err(missing("hourly"));
    }
    Ok(Forecast {
        offset: j.get("utc_offset_seconds").and_then(Json::num).ok_or_else(|| missing("utc_offset_seconds"))? as i64,
        now: Now {
            time: c("time").ok_or_else(|| missing("current.time"))? as i64,
            interval_min: c("interval").map(|s| s as i64 / 60),
            temp: c("temperature_2m"),
            feels: c("apparent_temperature"),
            precip: c("precipitation"),
            code: c("weather_code").filter(|n| (0.0..=99.0).contains(n)).map(|n| n as u8),
            wind: c("wind_speed_10m"),
            wind_dir: c("wind_direction_10m"),
            day: c("is_day") != Some(0.0),
        },
        hours,
        stale_min: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = r#"{"latitude":49.61,"longitude":6.13,"utc_offset_seconds":3600,"timezone":"Europe/Luxembourg",
      "current":{"time":1766505600,"interval":900,"temperature_2m":6.1,"apparent_temperature":3.0,"precipitation":0.3,"weather_code":61,"wind_speed_10m":18.2,"wind_direction_10m":270,"is_day":0},
      "hourly":{"time":[1766505600,1766509200,1766512800,1766516400],"temperature_2m":[6.1,5.9,5.0,4.2],
      "precipitation":[9.9,1.2,null,0.0],"precipitation_probability":[99,80,40,5],"snowfall":[0,0,0,0]}}"#;

    #[test]
    fn shifts_totals_by_one_hour() {
        let f = parse_forecast(BODY).unwrap();
        assert_eq!(f.hours.len(), 3);
        assert_eq!((f.hours[0].temp, f.hours[0].precip), (Some(6.1), Some(1.2)));
        assert_eq!(f.hours[1].precip, None, "missing data is not zero");
        assert_eq!(f.hours[2].precip, Some(0.0));
        assert!(!f.now.day);
        assert_eq!(f.now.interval_min, Some(15));
    }
    #[test]
    fn incomplete_response() {
        assert!(parse_forecast("{}").is_err());
        assert!(parse_forecast(&BODY.replace("1766512800", "1766512801")).is_err());
    }
    #[test]
    fn places() {
        let p = parse_places("{\"results\":[{\"name\":\"Lux\\u001b[31membourg\",\"latitude\":49.6,\"longitude\":6.1,\"country\":\"Luxembourg\"}]}").unwrap();
        assert_eq!(p[0].label(), "Lux[31membourg, Luxembourg");
        assert!(parse_places(r#"{"generationtime_ms":0.5}"#).unwrap().is_empty());
    }
    #[test]
    fn two_letters_mean_a_country() {
        let u = search_urls("Lëtzebuerg, LU");
        assert!(u.len() == 2 && u[0].contains("name=l%C3%ABtzebuerg&") && u[0].ends_with("&countryCode=LU"));
        assert_eq!(search_urls("Luxembourg").len(), 1);
        assert_eq!(search_urls("Luxembourg, Luxembourg").len(), 1);
    }
    #[test]
    fn url_and_coordinates() {
        assert_eq!(encode("Lëtzebuerg, LU\"\n"), "L%C3%ABtzebuerg%2C%20LU%22%0A");
        assert!(coords("49.61, 6.13").is_some());
        assert!(coords("91,0").is_none() && coords("Luxembourg, LU").is_none() && coords("NaN,1").is_none());
    }
}
