//! La question utile : va-t-il pleuvoir, et quand ?

use crate::api::Hour;

/// En dessous, Open-Meteo et les pluviomètres parlent de temps sec.
pub const WET: f64 = 0.1;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Answer {
    Wet,
    Dry,
    /// Des données manquent et rien d'humide n'est visible : on ne tranche pas.
    Unknown,
}

fn wet(h: &Hour) -> bool {
    h.precip.is_some_and(|p| p >= WET)
}

pub fn answer(hours: &[Hour]) -> Answer {
    if hours.iter().any(wet) {
        Answer::Wet
    } else if hours.is_empty() || hours.iter().any(|h| h.precip.is_none()) {
        Answer::Unknown
    } else {
        Answer::Dry
    }
}

pub fn hour_of(t: i64, offset: i64) -> i64 {
    (t + offset).rem_euclid(86400) / 3600
}

/// Phrase de synthèse sur la période couverte par `hours`.
pub fn sentence(hours: &[Hour], offset: i64) -> String {
    let h = |t: i64| format!("{} h", hour_of(t, offset));
    let Some(last) = hours.last() else {
        return "Prévision de pluie indisponible.".into();
    };
    let horizon = last.time + 3600;
    let Some(start) = hours.iter().position(wet) else {
        return match answer(hours) {
            Answer::Dry => format!("Pas de pluie prévue d'ici {}.", h(horizon)),
            _ => format!("Impossible de conclure d'ici {} : des données manquent.", h(horizon)),
        };
    };
    let len = hours[start..].iter().take_while(|x| wet(x)).count();
    let seg = &hours[start..start + len];
    let snowy = seg.iter().filter(|x| x.snow.is_some_and(|s| s > 0.0)).count();
    let kind = match snowy {
        0 => "Pluie",
        n if n == len => "Neige",
        _ => "Pluie et neige",
    };
    let end = seg[len - 1].time + 3600;
    let mut s = if start == 0 {
        format!("{kind} jusqu'à {}", h(end))
    } else {
        format!("{kind} de {} à {}", h(seg[0].time), h(end))
    };
    if end == horizon {
        s.push_str(" au moins");
    }
    let sum: f64 = seg.iter().filter_map(|x| x.precip).sum();
    let peak = seg.iter().max_by(|a, b| a.precip.partial_cmp(&b.precip).unwrap_or(std::cmp::Ordering::Equal));
    if let Some(p) = peak {
        if len >= 3 && p.precip.unwrap_or(0.0) > 1.5 * sum / len as f64 {
            s.push_str(&format!(", plus forte vers {}", h(p.time)));
        }
    }
    // La quantité et la probabilité viennent de calculs différents : montrer les deux.
    if let Some(p) = seg.iter().filter_map(|x| x.prob).reduce(f64::max) {
        s.push_str(&format!(" (risque {p:.0} %)"));
    }
    let rest = &hours[start + len..];
    if let Some(again) = rest.iter().find(|x| wet(x)) {
        s.push_str(&format!(", puis reprise vers {}", h(again.time)));
    } else if rest.iter().any(|x| x.precip.is_none()) {
        s.push_str(" ; données manquantes ensuite");
    }
    s.push('.');
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hs(p: &[Option<f64>]) -> Vec<Hour> {
        p.iter()
            .enumerate()
            .map(|(i, p)| Hour { time: (16 + i as i64) * 3600, temp: None, precip: *p, prob: None, snow: Some(0.0) })
            .collect()
    }
    fn s(p: &[f64]) -> String {
        sentence(&hs(&p.iter().map(|x| Some(*x)).collect::<Vec<_>>()), 3600)
    }

    #[test]
    fn phrases() {
        assert_eq!(s(&[0.0, 0.0]), "Pas de pluie prévue d'ici 19 h.");
        assert_eq!(s(&[1.0, 1.0, 4.0, 0.5, 0.0]), "Pluie jusqu'à 21 h, plus forte vers 19 h.");
        assert_eq!(s(&[0.0, 1.0, 0.0, 0.0, 0.3]), "Pluie de 18 h à 19 h, puis reprise vers 21 h.");
        assert_eq!(s(&[0.0, 1.0]), "Pluie de 18 h à 19 h au moins.");
        assert_eq!(s(&[0.0; 9]), "Pas de pluie prévue d'ici 2 h.");
    }
    #[test]
    fn le_risque_accompagne_la_quantite() {
        let mut v = hs(&[Some(0.0), Some(0.2), Some(0.0)]);
        v[1].prob = Some(10.0);
        assert_eq!(sentence(&v, 0), "Pluie de 17 h à 18 h (risque 10 %).");
    }
    #[test]
    fn neige() {
        let mut v = hs(&[Some(1.0), Some(1.0), Some(0.0)]);
        v[0].snow = Some(0.7);
        assert!(sentence(&v, 0).starts_with("Pluie et neige"));
        v[1].snow = Some(0.7);
        assert!(sentence(&v, 0).starts_with("Neige"));
    }
    #[test]
    fn donnee_absente_n_est_pas_du_sec() {
        assert_eq!(answer(&hs(&[Some(0.0), None])), Answer::Unknown);
        assert_eq!(answer(&hs(&[Some(0.2), None])), Answer::Wet);
        assert_eq!(answer(&hs(&[Some(0.05)])), Answer::Dry);
        assert_eq!(answer(&[]), Answer::Unknown);
        assert!(sentence(&hs(&[Some(0.0), None]), 0).contains("Impossible"));
    }
}
