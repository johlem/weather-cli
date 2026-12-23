//! WMO weather codes, labels and drawings (pure ASCII, 5 lines of 15 columns).

pub const WIDTH: usize = 15;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ink {
    Sun,
    Moon,
    Cloud,
    Rain,
    Snow,
    Bolt,
    Fog,
}

pub type Art = Vec<Vec<(Ink, String)>>;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sky {
    Clear,
    Partly,
    Overcast,
    Fog,
    /// Intensity from 1 to 3.
    Rain(u8),
    Snow(u8),
    Storm,
    Unknown,
}

pub fn label(code: Option<u8>) -> String {
    match code {
        Some(0) => "Clear sky",
        Some(1) => "Mainly clear",
        Some(2) => "Partly cloudy",
        Some(3) => "Overcast",
        Some(45) => "Fog",
        Some(48) => "Freezing fog",
        Some(51) => "Light drizzle",
        Some(53) => "Drizzle",
        Some(55) => "Dense drizzle",
        Some(56 | 57) => "Freezing drizzle",
        Some(61) => "Light rain",
        Some(63) => "Moderate rain",
        Some(65) => "Heavy rain",
        Some(66 | 67) => "Freezing rain",
        Some(71) => "Light snow",
        Some(73) => "Moderate snow",
        Some(75) => "Heavy snow",
        Some(77) => "Snow grains",
        Some(80) => "Light showers",
        Some(81) => "Showers",
        Some(82) => "Violent showers",
        Some(85) => "Light snow showers",
        Some(86) => "Heavy snow showers",
        Some(95) => "Thunderstorm",
        Some(96) => "Thunderstorm with light hail",
        Some(97) => "Heavy thunderstorm",
        Some(99) => "Thunderstorm with heavy hail",
        Some(n) => return format!("Unknown conditions (code {n})"),
        None => "Conditions not reported",
    }
    .into()
}

fn sky(code: Option<u8>) -> Sky {
    match code {
        Some(0 | 1) => Sky::Clear,
        Some(2) => Sky::Partly,
        Some(3) => Sky::Overcast,
        Some(45 | 48) => Sky::Fog,
        Some(51 | 53 | 56 | 61 | 80) => Sky::Rain(1),
        Some(55 | 57 | 63 | 66 | 81) => Sky::Rain(2),
        Some(65 | 67 | 82) => Sky::Rain(3),
        Some(71 | 77 | 85) => Sky::Snow(1),
        Some(73) => Sky::Snow(2),
        Some(75 | 86) => Sky::Snow(3),
        Some(95 | 96 | 97 | 99) => Sky::Storm,
        _ => Sky::Unknown,
    }
}

/// Straight drop in light wind, otherwise slanted along the wind.
/// `dir` is where the wind comes from, in degrees.
fn drop_char(wind: Option<f64>, dir: Option<f64>) -> char {
    match (wind, dir) {
        (Some(w), Some(d)) if w >= 25.0 => {
            let east = -d.to_radians().sin(); // eastward component, i.e. to the right
            if east > 0.3 {
                '\\'
            } else if east < -0.3 {
                '/'
            } else {
                '\''
            }
        }
        _ => '\'',
    }
}

pub fn art(code: Option<u8>, day: bool, wind: Option<f64>, dir: Option<f64>) -> Art {
    use Ink::*;
    let one = |ink: Ink, lines: [&str; 5]| -> Art { lines.iter().map(|l| vec![(ink, l.to_string())]).collect() };
    let cloud = |a: (Ink, &str), b: (Ink, &str)| -> Art {
        let mut v = one(Cloud, ["      .--.", "   .-(    ).", "  (___.__)__)", "", ""]);
        v[3] = vec![(a.0, a.1.to_string())];
        v[4] = vec![(b.0, b.1.to_string())];
        v
    };
    let mut out = match sky(code) {
        Sky::Clear if day => one(Sun, ["    \\   /", "     .-.", "  - (   ) -", "     `-'", "    /   \\"]),
        Sky::Clear => one(Moon, ["  *    _.._", "     .' .-'  .", "    /  /", "    \\  \\  *", "     '._'-._"]),
        Sky::Partly => {
            let ink = if day { Sun } else { Moon };
            let sun = if day { ["   \\  /", " _ /\"\"", "   \\_", "   /"] } else { ["  *", "  _.\"", " (  ", "  '-"] };
            vec![
                vec![(ink, sun[0].into())],
                vec![(ink, format!("{:<6}", sun[1])), (Cloud, ".-.".into())],
                vec![(ink, format!("{:<5}", sun[2])), (Cloud, "(   ).".into())],
                vec![(ink, format!("{:<4}", sun[3])), (Cloud, "(___(__)".into())],
                vec![],
            ]
        }
        Sky::Overcast => cloud((Cloud, ""), (Cloud, "")),
        Sky::Fog => one(Fog, ["", "  _ - _ - _ -", "   _ - _ - _", "  _ - _ - _ -", ""]),
        Sky::Rain(n) => {
            let (a, b) = match n {
                1 => ("    '   '   '", "      '   '"),
                2 => ("   ' ' ' ' '", "  ' ' ' ' '"),
                _ => ("  '''''''''''", "  '''''''''''"),
            };
            let d = drop_char(wind, dir).to_string();
            cloud((Rain, &a.replace('\'', &d)), (Rain, &b.replace('\'', &d)))
        }
        Sky::Snow(n) => match n {
            1 => cloud((Snow, "    *     *"), (Snow, "       *")),
            2 => cloud((Snow, "    *  *  *"), (Snow, "   *  *  *")),
            _ => cloud((Snow, "   * * * * *"), (Snow, "  * * * * *")),
        },
        Sky::Storm => cloud((Bolt, "    /_  /_"), (Bolt, "     /   /")),
        Sky::Unknown => one(Cloud, ["", "     .--.", "       _)", "      |", "      o"]),
    };
    for line in &mut out {
        let n: usize = line.iter().map(|(_, s)| s.chars().count()).sum();
        line.push((Cloud, " ".repeat(WIDTH.saturating_sub(n))));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_drawings_are_ascii_and_aligned() {
        for c in (0..=99).map(Some).chain([None]) {
            for day in [true, false] {
                for dir in [0.0, 90.0, 270.0] {
                    let a = art(c, day, Some(40.0), Some(dir));
                    assert_eq!(a.len(), 5);
                    for l in a {
                        let s: String = l.into_iter().map(|x| x.1).collect();
                        assert!(s.is_ascii());
                        assert_eq!(s.len(), WIDTH, "code {c:?}: {s:?}");
                    }
                }
            }
        }
    }
    #[test]
    fn drops_follow_the_wind() {
        assert_eq!(drop_char(Some(40.0), Some(270.0)), '\\'); // west wind: to the right
        assert_eq!(drop_char(Some(40.0), Some(90.0)), '/');
        assert_eq!(drop_char(Some(40.0), Some(180.0)), '\'');
        assert_eq!(drop_char(Some(5.0), Some(270.0)), '\'');
    }
}
