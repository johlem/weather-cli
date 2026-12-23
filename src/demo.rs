//! Made-up forecasts, to try the tool without a network.

use crate::api::{Forecast, Hour, Now, Place};

pub const NAMES: &str = "sun, night, clouds, rain, gale, snow, thunder, fog";

pub fn forecast(name: &str, now: i64) -> Option<(Place, Forecast)> {
    // WMO code, day, temperature, wind, direction, rain per hour
    let (code, day, temp, wind, dir, rain): (u8, bool, f64, f64, f64, [f64; 8]) = match name {
        "sun" => (0, true, 24.0, 8.0, 90.0, [0.0; 8]),
        "night" => (0, false, 11.0, 5.0, 45.0, [0.0; 8]),
        "clouds" => (2, true, 15.0, 14.0, 225.0, [0.0, 0.0, 0.0, 0.0, 0.4, 0.8, 0.0, 0.0]),
        "rain" => (63, true, 6.0, 18.0, 270.0, [1.2, 2.4, 5.1, 1.8, 0.3, 0.0, 0.0, 0.0]),
        "gale" => (65, true, 9.0, 62.0, 270.0, [8.5, 9.2, 6.0, 4.1, 2.2, 1.0, 0.6, 0.2]),
        "snow" => (73, true, -2.0, 10.0, 0.0, [0.6, 0.9, 1.1, 0.7, 0.4, 0.0, 0.0, 0.0]),
        "thunder" => (95, true, 21.0, 35.0, 200.0, [6.3, 2.0, 0.0, 0.0, 3.5, 0.0, 0.0, 0.0]),
        "fog" => (45, true, 3.0, 2.0, 0.0, [0.0; 8]),
        _ => return None,
    };
    let start = now - now.rem_euclid(3600);
    let hours = (0..48)
        .map(|i| {
            let p = rain.get(i as usize).copied().unwrap_or(0.0);
            Hour {
                time: start + i * 3600,
                temp: Some(temp - (i.min(12) as f64) * 0.4),
                precip: Some(p),
                prob: Some(if p > 0.0 { 85.0 } else { 5.0 }),
                snow: Some(if name == "snow" { p * 0.7 } else { 0.0 }),
            }
        })
        .collect();
    Some((
        Place {
            name: format!("DEMO {name} (made-up values)"),
            region: String::new(),
            country: String::new(),
            lat: 0.0,
            lon: 0.0,
        },
        Forecast {
            offset: 0,
            now: Now {
                time: now - now.rem_euclid(900),
                interval_min: Some(15),
                temp: Some(temp),
                feels: Some(temp - wind / 10.0),
                precip: Some((rain[0] * 2.5).round() / 10.0),
                code: Some(code),
                wind: Some(wind),
                wind_dir: Some(dir),
                day,
            },
            hours,
            stale_min: None,
        },
    ))
}
