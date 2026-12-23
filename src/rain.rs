//! The useful question: will it rain, and when?

use crate::api::Hour;

/// Below this hourly total, in mm, the weather counts as dry.
pub const WET: f64 = 0.1;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Answer {
    Wet,
    Dry,
    /// Data is missing and nothing wet is visible: do not decide.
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

/// One-line summary of the period covered by `hours`.
pub fn sentence(hours: &[Hour], offset: i64) -> String {
    let h = |t: i64| format!("{:02}:00", hour_of(t, offset));
    let Some(last) = hours.last() else {
        return "Rain forecast unavailable.".into();
    };
    let horizon = last.time + 3600;
    let Some(start) = hours.iter().position(wet) else {
        return match answer(hours) {
            Answer::Dry => format!("No rain expected before {}.", h(horizon)),
            _ => format!("Cannot tell until {}: data is missing.", h(horizon)),
        };
    };
    let len = hours[start..].iter().take_while(|x| wet(x)).count();
    let seg = &hours[start..start + len];
    let snowy = seg.iter().filter(|x| x.snow.is_some_and(|s| s > 0.0)).count();
    let kind = match snowy {
        0 => "Rain",
        n if n == len => "Snow",
        _ => "Rain and snow",
    };
    let end = seg[len - 1].time + 3600;
    let mut s = if start == 0 {
        format!("{kind} until {}", h(end))
    } else {
        format!("{kind} from {} to {}", h(seg[0].time), h(end))
    };
    if end == horizon {
        s.push_str(" or later");
    }
    let sum: f64 = seg.iter().filter_map(|x| x.precip).sum();
    let peak = seg.iter().max_by(|a, b| a.precip.partial_cmp(&b.precip).unwrap_or(std::cmp::Ordering::Equal));
    if let Some(p) = peak {
        if len >= 3 && p.precip.unwrap_or(0.0) > 1.5 * sum / len as f64 {
            s.push_str(&format!(", heaviest around {}", h(p.time)));
        }
    }
    // Amount and probability come from different computations: show both.
    if let Some(p) = seg.iter().filter_map(|x| x.prob).reduce(f64::max) {
        s.push_str(&format!(" ({p:.0}% chance)"));
    }
    let rest = &hours[start + len..];
    if let Some(again) = rest.iter().find(|x| wet(x)) {
        s.push_str(&format!(", then again around {}", h(again.time)));
    } else if rest.iter().any(|x| x.precip.is_none()) {
        s.push_str("; data is missing after that");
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
    fn sentences() {
        assert_eq!(s(&[0.0, 0.0]), "No rain expected before 19:00.");
        assert_eq!(s(&[1.0, 1.0, 4.0, 0.5, 0.0]), "Rain until 21:00, heaviest around 19:00.");
        assert_eq!(s(&[0.0, 1.0, 0.0, 0.0, 0.3]), "Rain from 18:00 to 19:00, then again around 21:00.");
        assert_eq!(s(&[0.0, 1.0]), "Rain from 18:00 to 19:00 or later.");
        assert_eq!(s(&[0.0; 9]), "No rain expected before 02:00.");
    }
    #[test]
    fn chance_goes_with_amount() {
        let mut v = hs(&[Some(0.0), Some(0.2), Some(0.0)]);
        v[1].prob = Some(10.0);
        assert_eq!(sentence(&v, 0), "Rain from 17:00 to 18:00 (10% chance).");
    }
    #[test]
    fn snow() {
        let mut v = hs(&[Some(1.0), Some(1.0), Some(0.0)]);
        v[0].snow = Some(0.7);
        assert!(sentence(&v, 0).starts_with("Rain and snow"));
        v[1].snow = Some(0.7);
        assert!(sentence(&v, 0).starts_with("Snow"));
    }
    #[test]
    fn missing_data_is_not_dry() {
        assert_eq!(answer(&hs(&[Some(0.0), None])), Answer::Unknown);
        assert_eq!(answer(&hs(&[Some(0.2), None])), Answer::Wet);
        assert_eq!(answer(&hs(&[Some(0.05)])), Answer::Dry);
        assert_eq!(answer(&[]), Answer::Unknown);
        assert!(sentence(&hs(&[Some(0.0), None]), 0).contains("Cannot tell"));
    }
}
