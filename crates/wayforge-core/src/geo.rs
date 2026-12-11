use crate::types::Coord;

/// Mean Earth radius in meters (WGS84 / IUGG mean radius).
pub const EARTH_RADIUS_M: f64 = 6_371_008.8;

/// Computes the great-circle Haversine distance between two WGS84 coordinates in meters.
///
/// Because great-circle distance is a lower bound on any physical road trajectory
/// between `a` and `b`, this function forms an admissible and consistent geometric
/// lower bound for A* routing heuristics.
#[inline]
pub fn haversine_meters(a: Coord, b: Coord) -> f64 {
    let lat1 = a.lat.to_radians();
    let lat2 = b.lat.to_radians();
    let dlat = lat2 - lat1;
    let dlon = (b.lon - a.lon).to_radians();

    let sin_dlat = (dlat * 0.5).sin();
    let sin_dlon = (dlon * 0.5).sin();
    let h = sin_dlat * sin_dlat + lat1.cos() * lat2.cos() * sin_dlon * sin_dlon;
    let c = 2.0 * h.clamp(0.0, 1.0).sqrt().asin();
    EARTH_RADIUS_M * c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haversine_symmetry_and_zero() {
        let a = Coord::new(6.2442, -75.5812);
        let b = Coord::new(6.2518, -75.5636);
        assert_eq!(haversine_meters(a, a), 0.0);
        let d_ab = haversine_meters(a, b);
        let d_ba = haversine_meters(b, a);
        assert!((d_ab - d_ba).abs() < 1e-9);
        assert!(d_ab > 2_000.0 && d_ab < 2_500.0);
    }
}
