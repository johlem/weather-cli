//! Accès à Open-Meteo : géocodage, prévisions, cache local.
//! Le transport HTTPS est confié au `curl` du système.

use crate::json::Json;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

/// Au-delà, on redemande une prévision.
const FRESH: Duration = Duration::from_secs(10 * 60);
/// Hors ligne, on accepte une prévision jusqu'à cet âge, en le signalant.
const STALE: Duration = Duration::from_secs(6 * 3600);
const GEO_FRESH: Duration = Duration::from_secs(30 * 86400);
/// Heures demandées : 24 affichées, 6 de marge hors ligne, 1 pour le décalage des cumuls.
const HOURS: usize = 32;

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

/// Prévision pour l'heure qui COMMENCE à `time`.
#[derive(Debug, Clone)]
pub struct Hour {
    pub time: i64,
    pub temp: Option<f64>,
    /// Cumul entre `time` et `time` + 1 h. `None` = donnée absente, jamais zéro.
    pub precip: Option<f64>,
    pub prob: Option<f64>,
    pub snow: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Forecast {
    pub offset: i64,
    pub now: Now,
    pub hours: Vec<Hour>,
    /// Âge en minutes si la donnée vient d'un cache périmé (hors ligne).
    pub stale_min: Option<u64>,
}

/// Retire les caractères de contrôle : un texte reçu ne doit pas piloter le terminal.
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
    // `--disable` ignore ~/.curlrc. L'URL passe par l'entrée standard :
    // la position n'apparaît donc pas dans la liste des processus.
    let mut child = Command::new("curl")
        .args(["--disable", "--silent", "--show-error", "--proto", "=https", "--connect-timeout", "5"])
        .args(["--max-time", "15", "--max-filesize", "1000000", "--write-out", "\n%{http_code}"])
        .args(["--user-agent", concat!("weather-cli/", env!("CARGO_PKG_VERSION")), "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "curl est introuvable : installe-le pour utiliser meteo".to_string(),
            _ => format!("impossible de lancer curl : {e}"),
        })?;
    if let Some(mut i) = child.stdin.take() {
        // Une erreur ici se retrouvera dans le code de retour de curl.
        let _ = writeln!(i, "url = \"{url}\"");
    }
    let out = child.wait_with_output().map_err(|e| format!("curl : {e}"))?;
    if !out.status.success() {
        return Err(match out.status.code() {
            Some(5..=7) => "pas de connexion au service météo".into(),
            Some(28) => "le service météo ne répond pas (délai dépassé)".into(),
            _ => clean(String::from_utf8_lossy(&out.stderr).trim()),
        });
    }
    let text = String::from_utf8(out.stdout).map_err(|_| "réponse illisible")?;
    let (body, status) = text.rsplit_once('\n').ok_or("réponse vide")?;
    match status {
        "200" => Ok(body.to_string()),
        "429" => Err("trop de requêtes vers Open-Meteo, réessaie plus tard".into()),
        s => {
            let reason = Json::parse(body).ok().and_then(|j| j.get("reason").and_then(Json::str).map(clean));
            Err(format!("Open-Meteo a répondu {s} : {}", reason.unwrap_or_else(|| "sans explication".into())))
        }
    }
}

// ---------- fichiers locaux ----------

fn dir(xdg: &str, fallback: &str) -> Option<PathBuf> {
    let base = std::env::var_os(xdg)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(fallback)))?;
    Some(base.join("meteo"))
}

/// Écriture atomique, lisible par l'utilisateur seul (une position est une donnée privée).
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
    // FNV-1a : il s'agit seulement de nommer un fichier, pas de sécurité.
    let h = key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    Some(dir("XDG_CACHE_HOME", ".cache")?.join(format!("{kind}-{h:016x}.json")))
}

/// Contenu et âge. Le fichier commence par sa clé, pour écarter toute collision.
fn cache_read(path: &Path, key: &str) -> Option<(String, Duration)> {
    let age = SystemTime::now().duration_since(path.metadata().ok()?.modified().ok()?).ok()?;
    let text = std::fs::read_to_string(path).ok()?;
    let (k, body) = text.split_once('\n')?;
    (k == key).then(|| (body.to_string(), age))
}

/// Renvoie la valeur et, si elle vient d'un cache périmé, son âge.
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
        Some((v, age)) if age < fresh => return Ok((v, None)),
        o => o,
    };
    match fetch(url).and_then(|b| parse(&b).map(|v| (v, b))) {
        Ok((v, body)) => {
            if let Some(p) = &path {
                // Le cache est un confort : son échec ne doit pas bloquer la météo.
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

pub fn default_place() -> Option<String> {
    let s = std::fs::read_to_string(dir("XDG_CONFIG_HOME", ".config")?.join("lieu")).ok()?;
    let s = clean(s.trim());
    (!s.is_empty()).then_some(s)
}

pub fn set_default_place(name: &str) -> Result<PathBuf, String> {
    let p = dir("XDG_CONFIG_HOME", ".config").ok_or("HOME n'est pas défini")?.join("lieu");
    write_private(&p, &format!("{name}\n")).map_err(|e| format!("écriture de {} : {e}", p.display()))?;
    Ok(p)
}

// ---------- Open-Meteo ----------

/// « 49.61,6.13 » : coordonnées directes, sans géocodage.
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
        let (places, _) = cached("lieu", &url, GEO_FRESH, GEO_FRESH * 12, parse_places)?;
        if !places.is_empty() {
            return Ok(places);
        }
    }
    Err(format!("aucun lieu trouvé pour « {} »", clean(query)))
}

/// « Berlin, DE » : deux lettres désignent d'abord un pays. Sans cela, Open-Meteo
/// donne priorité aux régions et comprend « Delaware ». Si le pays ne donne rien,
/// on laisse le service interpréter (« Portland, OR »).
fn search_urls(query: &str) -> Vec<String> {
    let q = query.trim().to_lowercase();
    let url = |name: &str, extra: &str| {
        format!(
            "https://geocoding-api.open-meteo.com/v1/search?name={}&count=10&language=fr&format=json{extra}",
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
    // Deux décimales, soit environ 1 km : assez pour la météo, sans révéler une adresse.
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.2}&longitude={:.2}\
         &current=temperature_2m,apparent_temperature,precipitation,weather_code,wind_speed_10m,wind_direction_10m,is_day\
         &hourly=temperature_2m,precipitation,precipitation_probability,snowfall\
         &forecast_hours={HOURS}&timezone=auto&timeformat=unixtime",
        p.lat, p.lon
    );
    let (mut f, age) = cached("prev", &url, FRESH, STALE, parse_forecast)?;
    f.stale_min = age.map(|a| a.as_secs() / 60);
    Ok(f)
}

pub fn parse_forecast(body: &str) -> Result<Forecast, String> {
    let j = Json::parse(body)?;
    let missing = |k: &str| format!("réponse incomplète d'Open-Meteo : « {k} » manque");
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
            return Err("réponse inattendue d'Open-Meteo : les heures ne se suivent pas".into());
        }
        // Open-Meteo donne le cumul de l'heure PRÉCÉDENTE : la pluie tombée
        // entre 17 h et 18 h se lit donc sur la ligne de 18 h.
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
    fn decale_les_cumuls_d_une_heure() {
        let f = parse_forecast(BODY).unwrap();
        assert_eq!(f.hours.len(), 3);
        assert_eq!((f.hours[0].temp, f.hours[0].precip), (Some(6.1), Some(1.2)));
        assert_eq!(f.hours[1].precip, None, "une donnée absente n'est pas zéro");
        assert_eq!(f.hours[2].precip, Some(0.0));
        assert!(!f.now.day);
        assert_eq!(f.now.interval_min, Some(15));
    }
    #[test]
    fn reponse_incomplete() {
        assert!(parse_forecast("{}").is_err());
        assert!(parse_forecast(&BODY.replace("1766512800", "1766512801")).is_err());
    }
    #[test]
    fn lieux() {
        let p = parse_places("{\"results\":[{\"name\":\"Lux\\u001b[31membourg\",\"latitude\":49.6,\"longitude\":6.1,\"country\":\"Luxembourg\"}]}").unwrap();
        assert_eq!(p[0].label(), "Lux[31membourg, Luxembourg");
        assert!(parse_places(r#"{"generationtime_ms":0.5}"#).unwrap().is_empty());
    }
    #[test]
    fn deux_lettres_designent_un_pays() {
        let u = search_urls("Lëtzebuerg, LU");
        assert!(u.len() == 2 && u[0].contains("name=l%C3%ABtzebuerg&") && u[0].ends_with("&countryCode=LU"));
        assert_eq!(search_urls("Luxembourg").len(), 1);
        assert_eq!(search_urls("Luxembourg, Luxembourg").len(), 1);
    }
    #[test]
    fn url_et_coordonnees() {
        assert_eq!(encode("Lëtzebuerg, LU\"\n"), "L%C3%ABtzebuerg%2C%20LU%22%0A");
        assert!(coords("49.61, 6.13").is_some());
        assert!(coords("91,0").is_none() && coords("Luxembourg, LU").is_none() && coords("NaN,1").is_none());
    }
}
