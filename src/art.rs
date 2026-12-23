//! Codes météo WMO, libellés et dessins (ASCII pur, 5 lignes de 15 colonnes).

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
    /// Intensité de 1 à 3.
    Rain(u8),
    Snow(u8),
    Storm,
    Unknown,
}

pub fn label(code: Option<u8>) -> String {
    match code {
        Some(0) => "Ciel dégagé",
        Some(1) => "Plutôt dégagé",
        Some(2) => "Partiellement nuageux",
        Some(3) => "Couvert",
        Some(45) => "Brouillard",
        Some(48) => "Brouillard givrant",
        Some(51) => "Bruine légère",
        Some(53) => "Bruine",
        Some(55) => "Bruine dense",
        Some(56 | 57) => "Bruine verglaçante",
        Some(61) => "Pluie légère",
        Some(63) => "Pluie modérée",
        Some(65) => "Pluie forte",
        Some(66 | 67) => "Pluie verglaçante",
        Some(71) => "Neige légère",
        Some(73) => "Neige modérée",
        Some(75) => "Neige forte",
        Some(77) => "Neige en grains",
        Some(80) => "Averses légères",
        Some(81) => "Averses",
        Some(82) => "Averses violentes",
        Some(85) => "Averses de neige légères",
        Some(86) => "Averses de neige fortes",
        Some(95) => "Orage",
        Some(96) => "Orage avec grêle légère",
        Some(97) => "Orage fort",
        Some(99) => "Orage avec forte grêle",
        Some(n) => return format!("Conditions inconnues (code {n})"),
        None => "Conditions non communiquées",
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

/// Goutte droite par vent faible, sinon penchée dans le sens du vent.
/// `dir` est la direction d'où vient le vent, en degrés.
fn drop_char(wind: Option<f64>, dir: Option<f64>) -> char {
    match (wind, dir) {
        (Some(w), Some(d)) if w >= 25.0 => {
            let east = -d.to_radians().sin(); // composante vers l'est, donc vers la droite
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
    fn tous_les_dessins_sont_ascii_et_alignes() {
        for c in (0..=99).map(Some).chain([None]) {
            for day in [true, false] {
                for dir in [0.0, 90.0, 270.0] {
                    let a = art(c, day, Some(40.0), Some(dir));
                    assert_eq!(a.len(), 5);
                    for l in a {
                        let s: String = l.into_iter().map(|x| x.1).collect();
                        assert!(s.is_ascii());
                        assert_eq!(s.len(), WIDTH, "code {c:?} : {s:?}");
                    }
                }
            }
        }
    }
    #[test]
    fn les_gouttes_suivent_le_vent() {
        assert_eq!(drop_char(Some(40.0), Some(270.0)), '\\'); // vent d'ouest : vers la droite
        assert_eq!(drop_char(Some(40.0), Some(90.0)), '/');
        assert_eq!(drop_char(Some(40.0), Some(180.0)), '\'');
        assert_eq!(drop_char(Some(5.0), Some(270.0)), '\'');
    }
}
