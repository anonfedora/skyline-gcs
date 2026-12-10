//! Unit conversions between MAVLink wire units and SI. Keep all app logic in SI.

pub const FT_PER_M: f64 = 3.280_839_895;

#[inline]
pub fn mm_to_m(v: i32) -> f64 {
    v as f64 / 1000.0
}
#[inline]
pub fn cm_to_m(v: i32) -> f64 {
    v as f64 / 100.0
}
#[inline]
pub fn cms_to_ms(v: i16) -> f64 {
    v as f64 / 100.0
}
#[inline]
pub fn cdeg_to_deg(v: u16) -> f64 {
    v as f64 / 100.0
}
#[inline]
pub fn mv_to_v(v: u16) -> f64 {
    v as f64 / 1000.0
}
#[inline]
pub fn ca_to_a(v: i16) -> f64 {
    v as f64 / 100.0
}
#[inline]
pub fn m_to_ft(m: f64) -> f64 {
    m * FT_PER_M
}
#[inline]
pub fn ft_to_m(ft: f64) -> f64 {
    ft / FT_PER_M
}
#[inline]
pub fn m_to_mm_i32(m: f64) -> i32 {
    (m * 1000.0).round() as i32
}
#[inline]
pub fn ms_to_cms_i16(v: f64) -> i16 {
    (v * 100.0).round().clamp(i16::MIN as f64, i16::MAX as f64) as i16
}

/// Normalised stick [-1, 1] -> MANUAL_CONTROL x/y/r range [-1000, 1000].
#[inline]
pub fn stick_to_manual(v: f32) -> i16 {
    (v.clamp(-1.0, 1.0) * 1000.0).round() as i16
}

/// Normalised throttle [0, 1] -> MANUAL_CONTROL z [0, 1000] (ArduPilot convention).
#[inline]
pub fn throttle_to_manual(v: f32) -> i16 {
    (v.clamp(0.0, 1.0) * 1000.0).round() as i16
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conversions() {
        assert_eq!(stick_to_manual(2.0), 1000);
        assert_eq!(throttle_to_manual(0.5), 500);
        assert!((m_to_ft(121.92) - 400.0).abs() < 1e-3);
        assert_eq!(ms_to_cms_i16(1.234), 123);
    }
}
