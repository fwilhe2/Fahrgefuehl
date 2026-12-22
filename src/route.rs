//! Where the autobahn goes, and how far along it a place is.
//!
//! The course is a formula of `t`, the way made due south (the world's −z).
//! The road winds, so it is longer than that: [`along`] measures it, and
//! every distance anybody gets to see, on a sign or in the corner of the
//! screen, is that measure.

use std::sync::OnceLock;

use bevy::math::DVec3;

/// Bends and hills: how wide each wave swings and how long it is (over 2π), m,
/// and where it starts. Added up they never quite repeat.
const BENDS: [(f64, f64, f64); 3] = [(230.0, 910.0, 0.3), (85.0, 430.0, 1.1), (600.0, 5300.0, 2.0)];
pub const HILLS: [(f64, f64, f64); 3] = [(15.0, 720.0, 0.4), (6.0, 310.0, 2.2), (26.0, 4100.0, 5.0)];

fn waves(waves: &[(f64, f64, f64)], t: f64) -> f64 {
    waves.iter().map(|(high, long, phase)| high * (t / long + phase).sin()).sum()
}

/// How far aside the road is `t` metres along (the world's −z).
pub fn aside(t: f64) -> f64 {
    waves(&BENDS, t)
}

pub fn slant(t: f64) -> f64 {
    BENDS.iter().map(|(high, long, phase)| high / long * (t / long + phase).cos()).sum()
}

pub fn height(t: f64) -> f64 {
    waves(&HILLS, t)
}

/// Along the road, level.
pub fn forward(t: f64) -> DVec3 {
    DVec3::new(slant(t), 0.0, -1.0).normalize()
}

/// The table of lengths: from where to where, and how far apart, m.
const TABLE: (f64, f64, f64) = (-60_000.0, 280_000.0, 32.0);

/// The road's length from `t` = 0 to every row of the table.
fn table() -> &'static Vec<f64> {
    static LENGTHS: OnceLock<Vec<f64>> = OnceLock::new();
    LENGTHS.get_or_init(|| {
        let (from, to, step) = TABLE;
        let long = |t: f64| (1.0 + slant(t).powi(2)).sqrt();
        let mut lengths = vec![0.0f64];
        for i in 0..((to - from) / step) as usize {
            let t = from + i as f64 * step;
            // Simpson's rule: the road is smooth, this is good to a millimetre.
            lengths.push(lengths[i] + step / 6.0 * (long(t) + 4.0 * long(t + step / 2.0) + long(t + step)));
        }
        let zero = lengths[(-from / step) as usize];
        lengths.iter_mut().for_each(|s| *s -= zero);
        lengths
    })
}

/// How long the road is up to `t`, m. Straight on beyond the table.
pub fn along(t: f64) -> f64 {
    let lengths = table();
    let row = ((t - TABLE.0) / TABLE.2).clamp(0.0, (lengths.len() - 1) as f64);
    let i = (row as usize).min(lengths.len() - 2);
    lengths[i] + (lengths[i + 1] - lengths[i]) * (row - i as f64) + (t - TABLE.0 - row * TABLE.2)
}

/// The `t` that is `s` metres along the road.
pub fn at(s: f64) -> f64 {
    let lengths = table();
    let last = lengths.len() - 1;
    if s <= lengths[0] {
        return TABLE.0 + s - lengths[0];
    }
    if s >= lengths[last] {
        return TABLE.0 + last as f64 * TABLE.2 + s - lengths[last];
    }
    let i = lengths.partition_point(|l| *l <= s) - 1;
    TABLE.0 + TABLE.2 * (i as f64 + (s - lengths[i]) / (lengths[i + 1] - lengths[i]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Walks the road in small steps and compares with the measure.
    #[test]
    fn the_measure_is_the_length_of_the_road() {
        let place = |t: f64| DVec3::new(aside(t), 0.0, -t);
        for from in [0.0, 47_000.0, 150_000.0] {
            let walked: f64 = (0..20_000).map(|i| place(from + i as f64).distance(place(from + i as f64 + 1.0))).sum();
            let measured = along(from + 20_000.0) - along(from);
            assert!((walked - measured).abs() < 0.5, "{walked} m walked, {measured} m measured");
        }
        for s in [-70_000.0, 0.0, 1.0, 123_456.0, 400_000.0] {
            assert!((along(at(s)) - s).abs() < 0.001, "{s}");
        }
    }
}
