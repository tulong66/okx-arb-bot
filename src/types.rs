use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionSummary {
    pub inst_id: String,
    pub uly: String,
    pub strike: Decimal,
    pub expiry_utc: DateTime<Utc>,
    pub mark_vol: Decimal,
    pub fwd_px: Decimal,
    pub ts_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwapTicker {
    pub inst_id: String,
    pub last: Decimal,
    pub bid_px: Decimal,
    pub ask_px: Decimal,
    pub ts_ms: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OptionSummaryRaw {
    #[serde(rename = "instId")]
    pub inst_id: String,
    pub uly: String,
    #[serde(rename = "markVol")]
    pub mark_vol: String,
    #[serde(rename = "fwdPx")]
    pub fwd_px: String,
    pub ts: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SwapTickerRaw {
    #[serde(rename = "instId")]
    pub inst_id: String,
    pub last: String,
    #[serde(rename = "bidPx")]
    pub bid_px: String,
    #[serde(rename = "askPx")]
    pub ask_px: String,
    pub ts: String,
}

pub fn parse_decimal_field(value: &str, field: &str) -> Result<Decimal, AppError> {
    value
        .parse::<Decimal>()
        .map_err(|_| AppError::DecimalParse {
            field: field.to_string(),
            value: value.to_string(),
        })
}

pub fn parse_i64_field(value: &str, field: &str) -> Result<i64, AppError> {
    value
        .parse::<i64>()
        .map_err(|_| AppError::InvalidPayload(format!("invalid i64 for {field}: {value}")))
}

pub fn parse_okx_option_inst_id(inst_id: &str) -> Option<(DateTime<Utc>, Decimal)> {
    let mut parts = inst_id.split('-');
    let _base = parts.next()?;
    let _quote = parts.next()?;
    let yymmdd = parts.next()?;
    let strike_str = parts.next()?;
    let _cp = parts.next()?;

    if yymmdd.len() != 6 {
        return None;
    }

    let date = NaiveDate::parse_from_str(yymmdd, "%y%m%d").ok()?;
    let naive_dt = date.and_hms_opt(0, 0, 0)?;
    let expiry_utc = DateTime::<Utc>::from_naive_utc_and_offset(naive_dt, Utc);
    let strike = strike_str.parse::<Decimal>().ok()?;
    Some((expiry_utc, strike))
}
