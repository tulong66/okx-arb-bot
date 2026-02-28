use std::{
    fs::OpenOptions,
    path::{Path, PathBuf},
};

use chrono::{DateTime, Utc};
use csv::WriterBuilder;

use crate::{
    error::AppError,
    types::{OptionSummary, SwapTicker},
};

pub struct CsvCollector {
    root: PathBuf,
}

impl CsvCollector {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn record_option_snapshot(
        &self,
        ts: DateTime<Utc>,
        rows: &[OptionSummary],
    ) -> Result<PathBuf, AppError> {
        let path = self.daily_path(ts, "options.csv");
        for row in rows {
            self.append_record(
                &path,
                [
                    "timestamp_utc",
                    "inst_id",
                    "uly",
                    "strike",
                    "expiry_utc",
                    "mark_vol",
                    "fwd_px",
                    "ts_ms",
                ],
                [
                    ts.to_rfc3339(),
                    row.inst_id.clone(),
                    row.uly.clone(),
                    row.strike.to_string(),
                    row.expiry_utc.to_rfc3339(),
                    row.mark_vol.to_string(),
                    row.fwd_px.to_string(),
                    row.ts_ms.to_string(),
                ],
            )?;
        }
        Ok(path)
    }

    pub fn record_swap_ticker(
        &self,
        ts: DateTime<Utc>,
        row: &SwapTicker,
    ) -> Result<PathBuf, AppError> {
        let path = self.daily_path(ts, "swap_ticker.csv");
        self.append_record(
            &path,
            [
                "timestamp_utc",
                "inst_id",
                "last",
                "bid_px",
                "ask_px",
                "ts_ms",
            ],
            [
                ts.to_rfc3339(),
                row.inst_id.clone(),
                row.last.to_string(),
                row.bid_px.to_string(),
                row.ask_px.to_string(),
                row.ts_ms.to_string(),
            ],
        )?;
        Ok(path)
    }

    fn daily_path(&self, ts: DateTime<Utc>, file_name: &str) -> PathBuf {
        let day = ts.format("%Y-%m-%d").to_string();
        self.root.join(day).join(file_name)
    }

    fn append_record<const H: usize, const R: usize>(
        &self,
        path: &Path,
        headers: [&str; H],
        record: [String; R],
    ) -> Result<(), AppError> {
        if H != R {
            return Err(AppError::InvalidPayload(
                "headers length mismatch with record length".to_string(),
            ));
        }

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file_exists = path.exists();
        let file = OpenOptions::new().create(true).append(true).open(path)?;

        let mut wtr = WriterBuilder::new()
            .has_headers(!file_exists)
            .from_writer(file);
        if !file_exists {
            wtr.write_record(headers)?;
        }
        wtr.write_record(record)?;
        wtr.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};
    use rust_decimal::Decimal;
    use tempfile::tempdir;

    use crate::types::{OptionSummary, SwapTicker};

    use super::*;

    #[test]
    fn writes_csv_files() {
        let dir = tempdir().expect("tmp dir");
        let collector = CsvCollector::new(dir.path());

        let ts = Utc.with_ymd_and_hms(2026, 2, 28, 0, 0, 0).unwrap();
        let option = OptionSummary {
            inst_id: "BTC-USD-260327-58000-P".to_string(),
            uly: "BTC-USD".to_string(),
            strike: Decimal::new(58000, 0),
            expiry_utc: Utc.with_ymd_and_hms(2026, 3, 27, 0, 0, 0).unwrap(),
            mark_vol: Decimal::new(50, 2),
            fwd_px: Decimal::new(64000, 0),
            ts_ms: 1772260000000,
        };
        let ticker = SwapTicker {
            inst_id: "BTC-USDT-SWAP".to_string(),
            last: Decimal::new(64000, 0),
            bid_px: Decimal::new(63999, 0),
            ask_px: Decimal::new(64001, 0),
            ts_ms: 1772260000000,
        };

        let options_path = collector
            .record_option_snapshot(ts, &[option])
            .expect("write options");
        let ticker_path = collector
            .record_swap_ticker(ts, &ticker)
            .expect("write ticker");

        assert!(options_path.exists());
        assert!(ticker_path.exists());
    }
}
