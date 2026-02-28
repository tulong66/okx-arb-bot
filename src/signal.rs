use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignalRecord {
    pub market_id: String,
    pub token_id: String,
    pub side: String,
    pub price: Decimal,
    pub size_usdc: Decimal,
    pub source: String,
    pub question: String,
    pub market_end_time_utc: DateTime<Utc>,
    pub match_confidence: Decimal,
    pub p_fair: Decimal,
    pub p_mkt: Decimal,
    pub edge_raw: Decimal,
    pub fee_eff: Decimal,
    pub slippage_est: Decimal,
    pub latency_penalty: Decimal,
    pub edge_net: Decimal,
}

pub fn write_jsonl_atomic(path: &Path, rows: &[SignalRecord]) -> Result<PathBuf, AppError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let tmp_path = path.with_extension("jsonl.tmp");
    let mut out = String::new();
    for row in rows {
        out.push_str(&serde_json::to_string(row)?);
        out.push('\n');
    }
    std::fs::write(&tmp_path, out)?;
    std::fs::rename(&tmp_path, path)?;
    Ok(path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};
    use rust_decimal::Decimal;
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn atomic_writer_outputs_jsonl() {
        let dir = tempdir().expect("tmp");
        let path = dir.path().join("signals").join("okx_vol_arb.jsonl");
        let rows = vec![SignalRecord {
            market_id: "m1".to_string(),
            token_id: "t1".to_string(),
            side: "buy_yes".to_string(),
            price: Decimal::new(49, 2),
            size_usdc: Decimal::new(5, 0),
            source: "okx_vol_arb".to_string(),
            question: "Bitcoin Up or Down - Example".to_string(),
            market_end_time_utc: Utc.with_ymd_and_hms(2026, 2, 28, 10, 0, 0).unwrap(),
            match_confidence: Decimal::new(95, 2),
            p_fair: Decimal::new(52, 2),
            p_mkt: Decimal::new(49, 2),
            edge_raw: Decimal::new(3, 2),
            fee_eff: Decimal::new(2, 4),
            slippage_est: Decimal::new(3, 4),
            latency_penalty: Decimal::new(1, 4),
            edge_net: Decimal::new(294, 4),
        }];
        let out = write_jsonl_atomic(&path, &rows).expect("write");
        assert!(out.exists());
        let text = std::fs::read_to_string(out).expect("read");
        assert!(text.contains("\"market_id\":\"m1\""));
    }
}
