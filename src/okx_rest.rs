use std::time::Duration;

use reqwest::Client;

use crate::{
    config::OkxConfig,
    error::AppError,
    types::{
        OptionSummary, OptionSummaryRaw, SwapTicker, SwapTickerRaw, parse_decimal_field,
        parse_i64_field, parse_okx_option_inst_id,
    },
};

#[derive(Debug, serde::Deserialize)]
struct OptionSummaryResponse {
    code: String,
    #[serde(default)]
    msg: String,
    #[serde(default)]
    data: Vec<OptionSummaryRaw>,
}

#[derive(Debug, serde::Deserialize)]
struct SwapTickerResponse {
    code: String,
    #[serde(default)]
    msg: String,
    #[serde(default)]
    data: Vec<SwapTickerRaw>,
}

pub struct OkxRestClient {
    base_url: String,
    okx: OkxConfig,
    client: Client,
}

impl OkxRestClient {
    pub fn new(okx: OkxConfig) -> Result<Self, AppError> {
        let client = Client::builder()
            .timeout(Duration::from_secs(okx.timeout_secs))
            .build()?;
        Ok(Self {
            base_url: okx.rest_base_url.clone(),
            okx,
            client,
        })
    }

    pub async fn fetch_option_summary(&self) -> Result<Vec<OptionSummary>, AppError> {
        let url = format!("{}/api/v5/public/opt-summary", self.base_url);
        let body = self
            .client
            .get(url)
            .query(&[
                ("instType", self.okx.inst_type.as_str()),
                ("uly", self.okx.uly.as_str()),
            ])
            .send()
            .await?
            .text()
            .await?;
        parse_option_summary_payload(&body)
    }

    pub async fn fetch_swap_ticker(&self) -> Result<SwapTicker, AppError> {
        let url = format!("{}/api/v5/market/ticker", self.base_url);
        let body = self
            .client
            .get(url)
            .query(&[("instId", self.okx.swap_inst_id.as_str())])
            .send()
            .await?
            .text()
            .await?;
        parse_swap_ticker_payload(&body)
    }
}

pub fn parse_option_summary_payload(body: &str) -> Result<Vec<OptionSummary>, AppError> {
    let envelope: OptionSummaryResponse = serde_json::from_str(body)?;
    if envelope.code != "0" {
        return Err(AppError::OkxApi {
            code: envelope.code,
            msg: envelope.msg,
        });
    }

    let mut out = Vec::with_capacity(envelope.data.len());
    for row in envelope.data {
        let (expiry_utc, strike) = parse_okx_option_inst_id(&row.inst_id).ok_or_else(|| {
            AppError::InvalidPayload(format!("invalid option inst_id: {}", row.inst_id))
        })?;

        out.push(OptionSummary {
            inst_id: row.inst_id,
            uly: row.uly,
            strike,
            expiry_utc,
            mark_vol: parse_decimal_field(&row.mark_vol, "markVol")?,
            fwd_px: parse_decimal_field(&row.fwd_px, "fwdPx")?,
            ts_ms: parse_i64_field(&row.ts, "ts")?,
        });
    }

    Ok(out)
}

pub fn parse_swap_ticker_payload(body: &str) -> Result<SwapTicker, AppError> {
    let envelope: SwapTickerResponse = serde_json::from_str(body)?;
    if envelope.code != "0" {
        return Err(AppError::OkxApi {
            code: envelope.code,
            msg: envelope.msg,
        });
    }

    let row = envelope
        .data
        .first()
        .ok_or_else(|| AppError::InvalidPayload("empty ticker data".to_string()))?;

    Ok(SwapTicker {
        inst_id: row.inst_id.clone(),
        last: parse_decimal_field(&row.last, "last")?,
        bid_px: parse_decimal_field(&row.bid_px, "bidPx")?,
        ask_px: parse_decimal_field(&row.ask_px, "askPx")?,
        ts_ms: parse_i64_field(&row.ts, "ts")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_option_summary_ok() {
        let body = r#"{"code":"0","msg":"","data":[{"instId":"BTC-USD-260327-58000-P","uly":"BTC-USD","markVol":"0.5958519270968753","fwdPx":"63664.05305749831972","ts":"1772260000000"}]}"#;
        let rows = parse_option_summary_payload(body).expect("parse option summary");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].inst_id, "BTC-USD-260327-58000-P");
    }

    #[test]
    fn parse_ticker_ok() {
        let body = r#"{"code":"0","msg":"","data":[{"instId":"BTC-USDT-SWAP","last":"63582.1","bidPx":"63582","askPx":"63582.1","ts":"1772260000000"}]}"#;
        let ticker = parse_swap_ticker_payload(body).expect("parse ticker");
        assert_eq!(ticker.inst_id, "BTC-USDT-SWAP");
    }

    #[test]
    fn parse_non_zero_code_rejected() {
        let body = r#"{"code":"51000","msg":"error","data":[]}"#;
        let err = parse_swap_ticker_payload(body).expect_err("must reject");
        match err {
            AppError::OkxApi { code, .. } => assert_eq!(code, "51000"),
            _ => panic!("unexpected error variant"),
        }
    }
}
