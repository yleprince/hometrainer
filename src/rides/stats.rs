//! Ride summaries, computed once at upload from the 1 Hz samples.

/// Below this virtual speed the rider is stopped (the ride screen uses the same 0.5 m/s).
pub const MOVING_KMH: f64 = 1.8;
/// Normalized power averages power over this many seconds first.
pub const NP_WINDOW_S: usize = 30;

/// One second of riding.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// Seconds since the start.
    pub t: i64,
    pub power: Option<i64>,
    pub cadence: Option<f64>,
    pub speed_kmh: f64,
    /// Metres covered since the start.
    pub dist_m: f64,
    /// Real route grade, %.
    pub grade: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub duration_s: i64,
    pub moving_s: i64,
    pub distance_m: f64,
    /// Average over the samples that have power (zeros included).
    pub avg_power: Option<f64>,
    pub np: Option<f64>,
    /// Average while pedalling (cadence above 0).
    pub avg_cadence: Option<f64>,
    pub max_power: Option<i64>,
}

/// Summarizes samples sorted by time.
pub fn summarize(samples: &[Sample]) -> Summary {
    let mean = |values: &[f64]| {
        (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
    };
    let powers: Vec<f64> = samples
        .iter()
        .filter_map(|s| s.power)
        .map(|p| p as f64)
        .collect();
    let cadences: Vec<f64> = samples
        .iter()
        .filter_map(|s| s.cadence)
        .filter(|c| *c > 0.0)
        .collect();
    // Missing power counts as 0 W for NP, so the 30 s windows stay 30 s long.
    let np_input: Vec<f64> = samples
        .iter()
        .map(|s| s.power.unwrap_or(0) as f64)
        .collect();
    Summary {
        duration_s: samples.last().map_or(0, |s| s.t),
        moving_s: samples.iter().filter(|s| s.speed_kmh > MOVING_KMH).count() as i64,
        distance_m: samples.iter().map(|s| s.dist_m).fold(0.0, f64::max),
        avg_power: mean(&powers),
        np: if powers.is_empty() {
            None
        } else {
            normalized_power(&np_input)
        },
        avg_cadence: mean(&cadences),
        max_power: samples.iter().filter_map(|s| s.power).max(),
    }
}

/// Normalized power of 1 Hz power values: the 30 s rolling average, raised to the 4th
/// power, averaged, then the 4th root. `None` for less than 30 s.
pub fn normalized_power(watts: &[f64]) -> Option<f64> {
    if watts.len() < NP_WINDOW_S {
        return None;
    }
    let mut window: f64 = watts[..NP_WINDOW_S].iter().sum();
    let mut sum4 = (window / NP_WINDOW_S as f64).powi(4);
    for i in NP_WINDOW_S..watts.len() {
        window += watts[i] - watts[i - NP_WINDOW_S];
        sum4 += (window / NP_WINDOW_S as f64).powi(4);
    }
    let count = (watts.len() - NP_WINDOW_S + 1) as f64;
    Some((sum4 / count).powf(0.25))
}

/// Training stress score: an hour at FTP is 100.
pub fn tss(duration_s: i64, np: f64, ftp_w: f64) -> f64 {
    if ftp_w <= 0.0 {
        return 0.0;
    }
    let intensity = np / ftp_w;
    duration_s as f64 * np * intensity / (ftp_w * 3600.0) * 100.0
}

/// Climbing between `from_m` and `to_m` on a route profile: `(cum_m, elevation)` points
/// sorted by distance, covering both ends (they are interpolated).
pub fn climb_m(profile: &[(f64, f64)], from_m: f64, to_m: f64) -> f64 {
    if profile.is_empty() || to_m <= from_m {
        return 0.0;
    }
    let ele_at = |d: f64| -> f64 {
        let i = profile.partition_point(|(cum, _)| *cum <= d);
        match i {
            0 => profile[0].1,
            i if i == profile.len() => profile[i - 1].1,
            i => {
                let (d0, e0) = profile[i - 1];
                let (d1, e1) = profile[i];
                if d1 > d0 {
                    e0 + (e1 - e0) * (d - d0) / (d1 - d0)
                } else {
                    e0
                }
            }
        }
    };
    let inner = profile
        .iter()
        .filter(|(cum, _)| *cum > from_m && *cum < to_m)
        .map(|(_, ele)| *ele);
    let elevations: Vec<f64> = std::iter::once(ele_at(from_m))
        .chain(inner)
        .chain(std::iter::once(ele_at(to_m)))
        .collect();
    elevations.windows(2).map(|w| (w[1] - w[0]).max(0.0)).sum()
}

/// Climbing from the samples alone (a ride without a journey): each metre covered rises
/// by the grade.
pub fn climb_from_grades(samples: &[Sample]) -> f64 {
    let mut previous = 0.0;
    let mut climb = 0.0;
    for s in samples {
        let covered = (s.dist_m - previous).max(0.0);
        previous = previous.max(s.dist_m);
        climb += covered * s.grade.unwrap_or(0.0).max(0.0) / 100.0;
    }
    climb
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(t: i64, power: Option<i64>, speed_kmh: f64, dist_m: f64) -> Sample {
        Sample {
            t,
            power,
            cadence: power.map(|p| if p > 0 { 90.0 } else { 0.0 }),
            speed_kmh,
            dist_m,
            grade: Some(2.0),
        }
    }

    #[test]
    fn steady_power_normalizes_to_itself() {
        let np = normalized_power(&[200.0; 600]).unwrap();
        assert!((np - 200.0).abs() < 1e-9);
        assert_eq!(normalized_power(&[200.0; 29]), None);
    }

    #[test]
    fn surges_raise_normalized_power_above_the_average() {
        // 1 min at 400 W, 1 min at 100 W, ten times: 250 W average.
        let watts: Vec<f64> = (0..1200)
            .map(|t| if (t / 60) % 2 == 0 { 400.0 } else { 100.0 })
            .collect();
        let np = normalized_power(&watts).unwrap();
        assert!(np > 290.0 && np < 320.0, "{np}");
    }

    #[test]
    fn an_hour_at_ftp_is_100_tss() {
        assert!((tss(3600, 250.0, 250.0) - 100.0).abs() < 1e-9);
        assert!((tss(1800, 200.0, 250.0) - 32.0).abs() < 1e-9);
        assert_eq!(tss(3600, 250.0, 0.0), 0.0);
    }

    #[test]
    fn summary_of_a_short_ride() {
        let mut samples: Vec<Sample> = (1..=60)
            .map(|t| sample(t, Some(200), 30.0, t as f64 * 8.0))
            .collect();
        // Ten seconds stopped without data, then a sprint.
        for t in 61..=70 {
            samples.push(sample(t, None, 0.0, 480.0));
        }
        samples.push(sample(71, Some(600), 20.0, 486.0));
        let s = summarize(&samples);
        assert_eq!(s.duration_s, 71);
        assert_eq!(s.moving_s, 61);
        assert_eq!(s.distance_m, 486.0);
        assert!((s.avg_power.unwrap() - (60.0 * 200.0 + 600.0) / 61.0).abs() < 1e-9);
        assert_eq!(s.max_power, Some(600));
        assert_eq!(s.avg_cadence, Some(90.0));
        assert!(s.np.is_some());
    }

    #[test]
    fn a_ride_without_power_has_no_power_stats() {
        let samples: Vec<Sample> = (1..=60).map(|t| sample(t, None, 25.0, t as f64)).collect();
        let s = summarize(&samples);
        assert_eq!(
            (s.avg_power, s.np, s.max_power, s.avg_cadence),
            (None, None, None, None)
        );
        assert_eq!(summarize(&[]).duration_s, 0);
    }

    #[test]
    fn climb_between_two_points_of_the_profile() {
        // Up 10 m every 10 m to 30 m, then down.
        let profile = [
            (0.0, 100.0),
            (10.0, 110.0),
            (20.0, 120.0),
            (30.0, 130.0),
            (40.0, 100.0),
        ];
        assert!((climb_m(&profile, 0.0, 40.0) - 30.0).abs() < 1e-9);
        assert!(
            (climb_m(&profile, 5.0, 25.0) - 20.0).abs() < 1e-9,
            "ends interpolated"
        );
        assert!((climb_m(&profile, 30.0, 40.0)).abs() < 1e-9, "descent");
        assert_eq!(climb_m(&profile, 20.0, 20.0), 0.0);
        assert_eq!(climb_m(&[], 0.0, 10.0), 0.0);
    }

    #[test]
    fn climb_from_grades_follows_the_distance() {
        let samples: Vec<Sample> = (1..=10)
            .map(|t| sample(t, Some(200), 20.0, t as f64 * 10.0))
            .collect();
        // 100 m at 2 %.
        assert!((climb_from_grades(&samples) - 2.0).abs() < 1e-9);
    }
}
