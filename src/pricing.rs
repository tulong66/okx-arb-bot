use chrono::{DateTime, Utc};
use rust_decimal::{
    Decimal,
    prelude::{FromPrimitive, ToPrimitive},
};
use statrs::distribution::{ContinuousCDF, Normal};

use crate::{error::AppError, types::OptionSummary};

pub fn year_fraction(now_utc: DateTime<Utc>, end_utc: DateTime<Utc>) -> f64 {
    let secs = (end_utc - now_utc).num_seconds().max(0) as f64;
    secs / (365.0 * 24.0 * 3600.0)
}

pub fn estimate_sigma(
    options: &[OptionSummary],
    end_utc: DateTime<Utc>,
    strike: Decimal,
) -> Option<Decimal> {
    options
        .iter()
        .min_by_key(|opt| {
            let dt = (opt.expiry_utc - end_utc).num_seconds().abs();
            let dk = ((opt.strike - strike).abs() * Decimal::new(100, 0))
                .trunc()
                .to_i64()
                .unwrap_or(i64::MAX / 4);
            dt.saturating_add(dk)
        })
        .map(|x| x.mark_vol)
}

pub fn p_up_nd2(
    fwd: Decimal,
    strike: Decimal,
    sigma: Decimal,
    t_years: f64,
) -> Result<Decimal, AppError> {
    let f = fwd
        .to_f64()
        .ok_or_else(|| AppError::InvalidPayload("fwd to_f64 failed".to_string()))?;
    let k = strike
        .to_f64()
        .ok_or_else(|| AppError::InvalidPayload("strike to_f64 failed".to_string()))?;
    let s = sigma
        .to_f64()
        .ok_or_else(|| AppError::InvalidPayload("sigma to_f64 failed".to_string()))?;

    if f <= 0.0 || k <= 0.0 || s <= 0.0 || t_years <= 0.0 {
        return Err(AppError::InvalidPayload(
            "invalid pricing inputs for nd2".to_string(),
        ));
    }

    let d2 = ((f / k).ln() - 0.5 * s * s * t_years) / (s * t_years.sqrt());
    let normal = Normal::new(0.0, 1.0).map_err(|e| AppError::InvalidPayload(e.to_string()))?;
    let p = normal.cdf(d2).clamp(0.0, 1.0);
    Decimal::from_f64(p)
        .ok_or_else(|| AppError::InvalidPayload("probability to Decimal failed".to_string()))
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};
    use rust_decimal::Decimal;

    use super::*;

    #[test]
    fn p_up_around_half_when_atm() {
        let p = p_up_nd2(
            Decimal::new(64000, 0),
            Decimal::new(64000, 0),
            Decimal::new(50, 2),
            0.01,
        )
        .expect("pricing");
        assert!(p > Decimal::new(45, 2));
        assert!(p < Decimal::new(55, 2));
    }

    #[test]
    fn sigma_selects_nearest_contract() {
        let options = vec![
            OptionSummary {
                inst_id: "a".to_string(),
                uly: "BTC-USD".to_string(),
                strike: Decimal::new(63000, 0),
                expiry_utc: Utc.with_ymd_and_hms(2026, 3, 1, 0, 0, 0).unwrap(),
                mark_vol: Decimal::new(45, 2),
                fwd_px: Decimal::new(64000, 0),
                ts_ms: 0,
            },
            OptionSummary {
                inst_id: "b".to_string(),
                uly: "BTC-USD".to_string(),
                strike: Decimal::new(64000, 0),
                expiry_utc: Utc.with_ymd_and_hms(2026, 3, 1, 0, 0, 0).unwrap(),
                mark_vol: Decimal::new(50, 2),
                fwd_px: Decimal::new(64000, 0),
                ts_ms: 0,
            },
        ];

        let sigma = estimate_sigma(
            &options,
            Utc.with_ymd_and_hms(2026, 3, 1, 0, 0, 0).unwrap(),
            Decimal::new(64000, 0),
        )
        .expect("sigma");
        assert_eq!(sigma, Decimal::new(50, 2));
    }
}
