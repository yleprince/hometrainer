//! GPX route processing, done once at upload: the track is resampled every 10 m, its
//! elevation smoothed and the grade computed and clamped. The ride screen then only needs
//! to look up a point by distance.

use std::fmt;

/// Spacing of the resampled points, in metres.
pub const STEP_M: f64 = 10.0;
/// Elevation is averaged over this many metres, centred on each point.
pub const SMOOTHING_WINDOW_M: f64 = 100.0;
/// Grades beyond ±this (in %) are GPS noise more often than real road.
pub const MAX_GRADE_PERCENT: f64 = 20.0;
/// Routes shorter than this are rejected.
pub const MIN_LENGTH_M: f64 = 100.0;
/// Routes longer than this are rejected (500,000 points).
pub const MAX_LENGTH_M: f64 = 5_000_000.0;

/// Mean Earth radius (IUGG), in metres.
const EARTH_RADIUS_M: f64 = 6_371_008.8;

/// A processed route: points every [`STEP_M`] metres, the last one at the very end.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    /// The name inside the GPX file (metadata, then track, then route name), if any.
    pub name: Option<String>,
    pub points: Vec<RoutePoint>,
    pub total_m: f64,
    /// Sum of the climbs on the smoothed elevation.
    pub elevation_gain_m: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoutePoint {
    pub lat: f64,
    pub lon: f64,
    /// Smoothed elevation, in metres.
    pub ele: f64,
    /// Distance from the start, in metres.
    pub cum_m: f64,
    /// Grade in percent, clamped to ±[`MAX_GRADE_PERCENT`].
    pub grade: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GpxError {
    /// Not UTF-8, not XML, or not a GPX document.
    Invalid(String),
    /// No track or route points.
    NoPoints,
    /// No point carries an `<ele>` value.
    MissingElevation,
    TooShort,
    TooLong,
}

impl fmt::Display for GpxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(why) => write!(f, "This is not a valid GPX file ({why})."),
            Self::NoPoints => f.write_str("This GPX file has no track or route points."),
            Self::MissingElevation => f.write_str(
                "This GPX file has no elevation data. Export it again with elevation \
                 (most route planners have an option for it).",
            ),
            Self::TooShort => write!(f, "This route is shorter than {MIN_LENGTH_M} m."),
            Self::TooLong => write!(f, "This route is longer than {} km.", MAX_LENGTH_M / 1000.0),
        }
    }
}

impl std::error::Error for GpxError {}

/// A point as read from the file.
#[derive(Debug, Clone, Copy)]
struct RawPoint {
    lat: f64,
    lon: f64,
    ele: Option<f64>,
}

/// Parses a GPX file and processes its track (or, without a track, its route).
pub fn process_gpx(bytes: &[u8]) -> Result<Route, GpxError> {
    let (name, raw) = parse_gpx(bytes)?;
    process_points(name, &raw)
}

fn parse_gpx(bytes: &[u8]) -> Result<(Option<String>, Vec<RawPoint>), GpxError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| GpxError::Invalid("not UTF-8 text".into()))?
        .trim_start_matches('\u{feff}');
    // DTDs are refused by default, so entity expansion attacks don't apply.
    let doc = roxmltree::Document::parse(text).map_err(|e| GpxError::Invalid(e.to_string()))?;
    let root = doc.root_element();
    if root.tag_name().name() != "gpx" {
        return Err(GpxError::Invalid("no <gpx> root element".into()));
    }

    let name = text_of(child(root, "metadata").and_then(|m| child(m, "name")))
        .or_else(|| text_of(child(root, "trk").and_then(|t| child(t, "name"))))
        .or_else(|| text_of(child(root, "rte").and_then(|r| child(r, "name"))));

    let points_named = |tag: &str| -> Result<Vec<RawPoint>, GpxError> {
        root.descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == tag)
            .map(|n| {
                let coord = |attr: &str, limit: f64| {
                    n.attribute(attr)
                        .and_then(|v| v.trim().parse::<f64>().ok())
                        .filter(|v| v.is_finite() && v.abs() <= limit)
                        .ok_or_else(|| GpxError::Invalid(format!("a <{tag}> has a bad {attr}")))
                };
                let ele = text_of(child(n, "ele"))
                    .and_then(|e| e.parse::<f64>().ok())
                    .filter(|e| e.is_finite());
                Ok(RawPoint {
                    lat: coord("lat", 90.0)?,
                    lon: coord("lon", 180.0)?,
                    ele,
                })
            })
            .collect()
    };
    let mut points = points_named("trkpt")?;
    if points.is_empty() {
        points = points_named("rtept")?;
    }
    Ok((name, points))
}

/// The first child element named `name` (any namespace).
fn child<'a, 'i>(node: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    node.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

/// The trimmed, non-empty text of an element.
fn text_of(node: Option<roxmltree::Node<'_, '_>>) -> Option<String> {
    node.and_then(|n| n.text())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

/// Great-circle distance between two points, in metres.
pub fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dp = p2 - p1;
    let dl = (lon2 - lon1).to_radians();
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_M * a.sqrt().asin()
}

fn process_points(name: Option<String>, raw: &[RawPoint]) -> Result<Route, GpxError> {
    if raw.is_empty() {
        return Err(GpxError::NoPoints);
    }
    if raw.iter().all(|p| p.ele.is_none()) {
        return Err(GpxError::MissingElevation);
    }

    // Distance along the track; repeated positions are dropped.
    let mut track: Vec<RawPoint> = Vec::with_capacity(raw.len());
    let mut cum: Vec<f64> = Vec::with_capacity(raw.len());
    for p in raw {
        match track.last() {
            None => cum.push(0.0),
            Some(last) => {
                let d = haversine_m(last.lat, last.lon, p.lat, p.lon);
                if d < 0.01 {
                    continue;
                }
                cum.push(cum[cum.len() - 1] + d);
            }
        }
        track.push(*p);
    }
    let total_m = cum[cum.len() - 1];
    if total_m < MIN_LENGTH_M {
        return Err(GpxError::TooShort);
    }
    if total_m > MAX_LENGTH_M {
        return Err(GpxError::TooLong);
    }
    let ele = fill_missing_elevation(&track, &cum);

    // Resample every STEP_M, plus the end point.
    let steps = (total_m / STEP_M).floor() as usize;
    let mut distances: Vec<f64> = (0..=steps).map(|k| k as f64 * STEP_M).collect();
    if total_m - distances[steps] > 0.01 {
        distances.push(total_m);
    }
    let mut seg = 0;
    let mut samples: Vec<(f64, f64, f64)> = Vec::with_capacity(distances.len());
    for &d in &distances {
        while seg + 2 < cum.len() && cum[seg + 1] < d {
            seg += 1;
        }
        let t = ((d - cum[seg]) / (cum[seg + 1] - cum[seg])).clamp(0.0, 1.0);
        let lerp = |a: f64, b: f64| a + (b - a) * t;
        samples.push((
            lerp(track[seg].lat, track[seg + 1].lat),
            lerp(track[seg].lon, track[seg + 1].lon),
            lerp(ele[seg], ele[seg + 1]),
        ));
    }

    let smoothed = smooth(
        &samples.iter().map(|s| s.2).collect::<Vec<_>>(),
        &distances,
        SMOOTHING_WINDOW_M / 2.0,
    );
    let grades = grades(&smoothed, &distances);
    let elevation_gain_m = smoothed.windows(2).map(|w| (w[1] - w[0]).max(0.0)).sum();

    let points = samples
        .iter()
        .zip(&smoothed)
        .zip(&grades)
        .zip(&distances)
        .map(|((((lat, lon, _), &ele), &grade), &cum_m)| RoutePoint {
            lat: *lat,
            lon: *lon,
            ele,
            cum_m,
            grade,
        })
        .collect();

    Ok(Route {
        name,
        points,
        total_m,
        elevation_gain_m,
    })
}

/// Elevation for every point: gaps are interpolated by distance, missing ends copy the
/// nearest known value. At least one point must have an elevation.
fn fill_missing_elevation(track: &[RawPoint], cum: &[f64]) -> Vec<f64> {
    let known: Vec<usize> = (0..track.len())
        .filter(|&i| track[i].ele.is_some())
        .collect();
    let value = |i: usize| track[i].ele.expect("known elevation");
    let mut next = 0; // index into `known` of the first known point at or after i
    (0..track.len())
        .map(|i| {
            if let Some(e) = track[i].ele {
                return e;
            }
            while next < known.len() && known[next] < i {
                next += 1;
            }
            match (next.checked_sub(1).map(|k| known[k]), known.get(next)) {
                (Some(a), Some(&b)) => {
                    let t = (cum[i] - cum[a]) / (cum[b] - cum[a]);
                    value(a) + (value(b) - value(a)) * t
                }
                (Some(a), None) => value(a),
                (None, Some(&b)) => value(b),
                (None, None) => unreachable!("at least one elevation is known"),
            }
        })
        .collect()
}

/// Smoothed `values`: a straight line fitted (least squares) to the points within
/// `half_window` metres of each point, taken at that point. In the middle of the route this
/// is the moving average; near the ends, where the window is cut off, the line keeps a
/// steady grade steady without leaning on the one or two noisy points at the very end.
fn smooth(values: &[f64], distances: &[f64], half_window: f64) -> Vec<f64> {
    (0..values.len())
        .map(|i| {
            let d = distances[i];
            let lo = distances.partition_point(|&x| x < d - half_window - 1e-9);
            let hi = distances.partition_point(|&x| x <= d + half_window + 1e-9);
            let n = (hi - lo) as f64;
            let (mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0);
            for j in lo..hi {
                let (x, y) = (distances[j] - d, values[j]);
                sx += x;
                sy += y;
                sxx += x * x;
                sxy += x * y;
            }
            let (mean_x, mean_y) = (sx / n, sy / n);
            let var_x = sxx - sx * mean_x;
            if var_x <= 1e-9 {
                return mean_y;
            }
            let slope = (sxy - sx * mean_y) / var_x;
            mean_y - slope * mean_x
        })
        .collect()
}

/// Grade (%) at each point, from its neighbours (one-sided at the ends), clamped. A short
/// last segment is widened so it doesn't amplify small elevation differences.
fn grades(ele: &[f64], distances: &[f64]) -> Vec<f64> {
    let last = ele.len() - 1;
    (0..ele.len())
        .map(|i| {
            let mut a = i.saturating_sub(1);
            let b = (i + 1).min(last);
            while a > 0 && distances[b] - distances[a] < STEP_M {
                a -= 1;
            }
            let run = distances[b] - distances[a];
            let grade = if run > 0.0 {
                (ele[b] - ele[a]) / run * 100.0
            } else {
                0.0
            };
            grade.clamp(-MAX_GRADE_PERCENT, MAX_GRADE_PERCENT)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1 km due north (0.0009° of latitude ≈ 100 m), climbing 5 m per 100 m.
    const CLIMB: &[u8] = include_bytes!("../tests/fixtures/climb.gpx");

    /// A GPX document with one track point per `(lat, lon, ele)`.
    fn gpx(points: &[(f64, f64, Option<f64>)]) -> Vec<u8> {
        let trkpts: String = points
            .iter()
            .map(|(lat, lon, ele)| match ele {
                Some(e) => format!(r#"<trkpt lat="{lat}" lon="{lon}"><ele>{e}</ele></trkpt>"#),
                None => format!(r#"<trkpt lat="{lat}" lon="{lon}"/>"#),
            })
            .collect();
        format!(
            r#"<?xml version="1.0"?><gpx version="1.1" xmlns="http://www.topografix.com/GPX/1/1"><trk><trkseg>{trkpts}</trkseg></trk></gpx>"#
        )
        .into_bytes()
    }

    /// `n + 1` points every 100 m due north from the equator, elevations from `ele(i)`.
    fn line(n: usize, ele: impl Fn(usize) -> Option<f64>) -> Vec<u8> {
        let deg_per_100m = 100.0 / (EARTH_RADIUS_M * std::f64::consts::PI / 180.0);
        gpx(&(0..=n)
            .map(|i| (i as f64 * deg_per_100m, 0.0, ele(i)))
            .collect::<Vec<_>>())
    }

    fn close(a: f64, b: f64, tolerance: f64) -> bool {
        (a - b).abs() <= tolerance
    }

    #[test]
    fn haversine_matches_known_distances() {
        // One degree of latitude ≈ 111.19 km on the mean sphere.
        assert!(close(haversine_m(0.0, 0.0, 1.0, 0.0), 111_195.0, 1.0));
        // Paris → Brest, as the crow flies ≈ 505 km.
        let d = haversine_m(48.8566, 2.3522, 48.3904, -4.4861);
        assert!(close(d, 505_000.0, 5_000.0), "{d}");
    }

    #[test]
    fn processes_the_sample_climb() {
        let route = process_gpx(CLIMB).unwrap();
        assert_eq!(route.name.as_deref(), Some("Sample climb"));
        assert!(close(route.total_m, 1000.8, 1.0), "{}", route.total_m);
        // 0, 10, ..., 1000 m, then the end point.
        assert_eq!(route.points.len(), 102);
        for (i, p) in route.points.iter().take(101).enumerate() {
            assert!(close(p.cum_m, i as f64 * STEP_M, 1e-9));
        }
        assert_eq!(route.points.last().unwrap().cum_m, route.total_m);

        let first = route.points[0];
        assert!(close(first.lat, 48.0, 1e-9) && close(first.lon, -3.0, 1e-9));
        let last = route.points.last().unwrap();
        assert!(close(last.lat, 48.009, 1e-9));

        // A steady 5 % climb, away from the smoothing edges.
        for p in &route.points[10..90] {
            assert!(close(p.grade, 5.0, 0.05), "{} m: {} %", p.cum_m, p.grade);
        }
        // The smoothing window shrinks at the ends: some of the 50 m of climb is lost.
        assert!(
            close(route.elevation_gain_m, 47.0, 3.0),
            "{}",
            route.elevation_gain_m
        );
    }

    #[test]
    fn falls_back_to_route_points_and_names() {
        let xml = br#"<gpx><rte><name>Ride</name>
            <rtept lat="0" lon="0"><ele>10</ele></rtept>
            <rtept lat="0.01" lon="0"><ele>10</ele></rtept></rte></gpx>"#;
        let route = process_gpx(xml).unwrap();
        assert_eq!(route.name.as_deref(), Some("Ride"));
        assert!(close(route.total_m, 1112.0, 1.0));
        assert!(route.points.iter().all(|p| p.grade == 0.0 && p.ele == 10.0));
    }

    #[test]
    fn rejects_files_without_elevation() {
        assert_eq!(
            process_gpx(&line(10, |_| None)),
            Err(GpxError::MissingElevation)
        );
    }

    #[test]
    fn interpolates_a_few_missing_elevations() {
        // 0 m … 100 m over 1 km, with every other elevation (and the last one) missing.
        let route = process_gpx(&line(10, |i| {
            (i % 2 == 0 && i < 10).then_some(i as f64 * 10.0)
        }))
        .unwrap();
        for p in &route.points[10..70] {
            assert!(close(p.grade, 10.0, 0.05), "{} m: {} %", p.cum_m, p.grade);
        }
    }

    #[test]
    fn smooths_noise_and_clamps_grades() {
        // Flat road with a 30 m spike at 500 m: smoothed, but still far too steep.
        let route = process_gpx(&line(10, |i| Some(if i == 5 { 30.0 } else { 0.0 }))).unwrap();
        let max = route.points.iter().map(|p| p.ele).fold(f64::MIN, f64::max);
        assert!(max < 25.0, "spike smoothed: {max}");
        assert!(
            route
                .points
                .iter()
                .all(|p| p.grade.abs() <= MAX_GRADE_PERCENT)
        );

        // A 25 % wall is clamped to 20 %.
        let wall = process_gpx(&line(10, |i| Some(i as f64 * 25.0))).unwrap();
        assert_eq!(wall.points[50].grade, MAX_GRADE_PERCENT);
    }

    #[test]
    fn rejects_bad_files() {
        assert!(matches!(process_gpx(b"not xml"), Err(GpxError::Invalid(_))));
        assert!(matches!(process_gpx(b"<kml/>"), Err(GpxError::Invalid(_))));
        assert!(matches!(
            process_gpx(&[0xff, 0xfe, 0x00]),
            Err(GpxError::Invalid(_))
        ));
        assert!(matches!(
            process_gpx(br#"<gpx><trk><trkseg><trkpt lat="95" lon="0"/></trkseg></trk></gpx>"#),
            Err(GpxError::Invalid(_))
        ));
        assert_eq!(process_gpx(b"<gpx/>"), Err(GpxError::NoPoints));
        assert_eq!(
            process_gpx(&gpx(&[(0.0, 0.0, Some(1.0)), (0.0005, 0.0, Some(1.0))])),
            Err(GpxError::TooShort)
        );
        // Entity definitions are refused.
        let dtd = br#"<?xml version="1.0"?><!DOCTYPE gpx [<!ENTITY a "aaaa">]><gpx>&a;</gpx>"#;
        assert!(matches!(process_gpx(dtd), Err(GpxError::Invalid(_))));
    }

    #[test]
    fn noise_at_the_ends_does_not_make_steep_grades() {
        // A flat 1 km road, a point every 10 m with ±1 m of elevation noise (GPS-like),
        // the ends included.
        let deg_per_10m = 10.0 / (EARTH_RADIUS_M * std::f64::consts::PI / 180.0);
        let noise = [0.6, -1.0, 0.2, 1.0, -0.4, -0.8, 0.9, -0.1, 0.5, -0.9, 0.3];
        let points: Vec<_> = (0..=100)
            .map(|i| (i as f64 * deg_per_10m, 0.0, Some(noise[i % noise.len()])))
            .collect();
        let route = process_gpx(&gpx(&points)).unwrap();
        // The one-sided fits at the ends are a little noisier than the middle (a window
        // that just shrank there gave -6.7 % at the start of this road).
        for p in &route.points {
            assert!(p.grade.abs() < 3.0, "{} m: {} %", p.cum_m, p.grade);
        }
        for p in &route.points[5..96] {
            assert!(p.grade.abs() < 1.5, "{} m: {} %", p.cum_m, p.grade);
        }
    }

    #[test]
    fn repeated_points_and_a_bom_are_fine() {
        let mut bytes = "\u{feff}".as_bytes().to_vec();
        bytes.extend(gpx(&[
            (0.0, 0.0, Some(0.0)),
            (0.0, 0.0, Some(0.0)),
            (0.001, 0.0, Some(1.0)),
            (0.001, 0.0, Some(1.0)),
        ]));
        let route = process_gpx(&bytes).unwrap();
        assert!(close(route.total_m, 111.2, 0.1));
        assert_eq!(route.points.len(), 13);
    }
}
