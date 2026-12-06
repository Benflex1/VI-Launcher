use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameStats {
    pub low_one: Option<f64>,
    pub low_tenth: Option<f64>,
    pub hitches: Option<usize>,
    pub samples: usize,
}

pub fn frame_stats(frames: impl Iterator<Item = u64>) -> FrameStats {
    let mut frames: Vec<_> = frames.collect();
    if frames.is_empty() {
        return FrameStats::default();
    }
    frames.sort_unstable_by(|a, b| b.cmp(a));
    let low = |divisor: usize| {
        if frames.len() < divisor {
            return None;
        }
        let count = frames.len().div_ceil(divisor);
        let slow_us: u64 = frames.iter().take(count).sum();
        (slow_us != 0).then_some(1_000_000.0 * count as f64 / slow_us as f64)
    };
    FrameStats {
        low_one: low(100),
        low_tenth: low(1000),
        hitches: Some(frames.iter().take_while(|&&value| value >= 50_000).count()),
        samples: frames.len(),
    }
}

pub fn available_memory(text: &str) -> Option<u64> {
    let value = text
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))?;
    let mut fields = value.split_whitespace();
    let kb = fields.next()?.parse::<u64>().ok()?;
    (fields.next()? == "kB")
        .then(|| kb.checked_mul(1024))
        .flatten()
}

pub fn psi_average(text: &str, level: &str) -> Option<f64> {
    let entry = text.lines().find_map(|line| {
        let (tag, fields) = line.split_once(' ')?;
        (tag == level).then_some(fields)
    })?;
    let avg = entry
        .split_whitespace()
        .find_map(|field| field.strip_prefix("avg10="))?;
    avg.parse::<f64>()
        .ok()
        .filter(|value| (0.0..=100.0).contains(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_tail_and_hitches_require_real_frame_samples() {
        let short = vec![16_000; 99];
        assert_eq!(frame_stats(short.into_iter()).low_one, None);
        let mut frames = vec![16_000; 999];
        frames.push(80_000);
        let result = frame_stats(frames.into_iter());
        assert_eq!(result.hitches, Some(1));
        assert_eq!(result.low_tenth, Some(12.5));
        assert!(result.low_one.unwrap() < 62.5);
    }

    #[test]
    fn linux_memory_units_and_pressure_are_parsed_explicitly() {
        assert_eq!(
            available_memory("MemTotal: 92 kB\nMemAvailable: 45 kB\n"),
            Some(46_080)
        );
        assert_eq!(available_memory("MemAvailable: 9 bytes\n"), None);
        assert_eq!(
            psi_average(
                "some avg10=9.10 avg60=2.01\nfull avg10=1.25 avg60=0.11",
                "full"
            ),
            Some(1.25)
        );
    }
}
