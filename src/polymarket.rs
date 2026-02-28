use chrono::{DateTime, Utc};
use reqwest::Client;
use rust_decimal::Decimal;
use serde_json::Value;

use crate::{error::AppError, matcher};

#[derive(Debug, Clone)]
pub struct DiscoveredMarket {
    pub condition_id: String,
    pub question: String,
    pub end_utc: DateTime<Utc>,
    pub yes_token_id: String,
    pub yes_price: Decimal,
    pub confidence: f64,
}

#[derive(Debug, Clone)]
pub struct DiscoverConfig {
    pub gamma_base_url: String,
    pub clob_base_url: String,
    pub bitcoin_tag_id: String,
    pub max_pages: usize,
    pub page_limit: usize,
}

impl Default for DiscoverConfig {
    fn default() -> Self {
        Self {
            gamma_base_url: "https://gamma-api.polymarket.com".to_string(),
            clob_base_url: "https://clob.polymarket.com".to_string(),
            bitcoin_tag_id: "235".to_string(),
            max_pages: 4,
            page_limit: 200,
        }
    }
}

pub async fn discover_current_btc_1h_market(
    client: &Client,
    cfg: &DiscoverConfig,
    now_utc: DateTime<Utc>,
) -> Result<Option<DiscoveredMarket>, AppError> {
    let candidates = collect_gamma_candidates(client, cfg, now_utc).await?;
    for candidate in candidates {
        let condition_id = candidate.0;
        let confidence = candidate.1;
        let clob = fetch_clob_market(client, cfg, &condition_id).await?;
        let Some(question) = clob.get("question").and_then(Value::as_str) else {
            continue;
        };
        let matched = matcher::match_btc_1h(question);
        if !matched.is_btc_1h || matched.confidence < 0.8 {
            continue;
        }
        let end_utc = extract_end_utc(&clob)?;
        if !matcher::is_current_window(end_utc, now_utc) {
            continue;
        }

        let accepting_orders =
            read_bool(&clob, &["accepting_orders", "acceptingOrders"]).unwrap_or(false);
        let enable_order_book =
            read_bool(&clob, &["enable_order_book", "enableOrderBook"]).unwrap_or(false);
        let closed = read_bool(&clob, &["closed"]).unwrap_or(true);
        if !(accepting_orders && enable_order_book && !closed) {
            continue;
        }

        let (yes_token_id, yes_price) = extract_yes_token_price(&clob)?;

        return Ok(Some(DiscoveredMarket {
            condition_id,
            question: question.to_string(),
            end_utc,
            yes_token_id,
            yes_price,
            confidence,
        }));
    }

    Ok(None)
}

async fn collect_gamma_candidates(
    client: &Client,
    cfg: &DiscoverConfig,
    now_utc: DateTime<Utc>,
) -> Result<Vec<(String, f64)>, AppError> {
    let mut out: Vec<(String, f64, DateTime<Utc>)> = Vec::new();

    for page in 0..cfg.max_pages {
        let offset = page * cfg.page_limit;
        let url = format!("{}/events", cfg.gamma_base_url);
        let text = client
            .get(url)
            .query(&[
                ("tag_id", cfg.bitcoin_tag_id.as_str()),
                ("closed", "false"),
                ("limit", &cfg.page_limit.to_string()),
                ("offset", &offset.to_string()),
            ])
            .send()
            .await?
            .text()
            .await?;
        let rows: Vec<Value> = serde_json::from_str(&text)?;
        if rows.is_empty() {
            break;
        }

        for event in rows {
            let Some(markets) = event.get("markets").and_then(Value::as_array) else {
                continue;
            };
            for market in markets {
                let Some(question) = market.get("question").and_then(Value::as_str) else {
                    continue;
                };
                let matched = matcher::match_btc_1h(question);
                if !matched.is_btc_1h || matched.confidence < 0.8 {
                    continue;
                }
                let Some(condition_id) = market
                    .get("conditionId")
                    .and_then(Value::as_str)
                    .or_else(|| market.get("condition_id").and_then(Value::as_str))
                else {
                    continue;
                };
                let Some(end_date) = market.get("endDate").and_then(Value::as_str) else {
                    continue;
                };
                let Ok(end_utc) = parse_utc(end_date) else {
                    continue;
                };
                if !matcher::is_current_window(end_utc, now_utc) {
                    continue;
                }

                out.push((condition_id.to_string(), matched.confidence, end_utc));
            }
        }
    }

    out.sort_by_key(|x| x.2);
    Ok(out.into_iter().map(|(a, b, _)| (a, b)).collect())
}

async fn fetch_clob_market(
    client: &Client,
    cfg: &DiscoverConfig,
    condition_id: &str,
) -> Result<Value, AppError> {
    let url = format!("{}/markets/{}", cfg.clob_base_url, condition_id);
    let text = client.get(url).send().await?.text().await?;
    Ok(serde_json::from_str::<Value>(&text)?)
}

fn extract_yes_token_price(clob: &Value) -> Result<(String, Decimal), AppError> {
    let Some(tokens) = clob.get("tokens").and_then(Value::as_array) else {
        return Err(AppError::InvalidPayload("clob tokens missing".to_string()));
    };
    for t in tokens {
        let outcome = t.get("outcome").and_then(Value::as_str).unwrap_or_default();
        if !outcome.eq_ignore_ascii_case("yes") {
            continue;
        }
        let Some(token_id) = t.get("token_id").and_then(Value::as_str) else {
            continue;
        };
        let Some(price_val) = t.get("price") else {
            continue;
        };
        let price = parse_decimal_value(price_val)?;
        return Ok((token_id.to_string(), price));
    }
    Err(AppError::InvalidPayload("yes token not found".to_string()))
}

fn parse_decimal_value(v: &Value) -> Result<Decimal, AppError> {
    if let Some(s) = v.as_str() {
        return s
            .parse::<Decimal>()
            .map_err(|_| AppError::InvalidPayload(format!("invalid decimal string: {s}")));
    }
    if let Some(f) = v.as_f64() {
        return Decimal::try_from(f)
            .map_err(|_| AppError::InvalidPayload(format!("invalid decimal number: {f}")));
    }
    Err(AppError::InvalidPayload(
        "invalid decimal value".to_string(),
    ))
}

fn extract_end_utc(clob: &Value) -> Result<DateTime<Utc>, AppError> {
    let end_str = clob
        .get("end_date_iso")
        .and_then(Value::as_str)
        .or_else(|| clob.get("endDate").and_then(Value::as_str))
        .ok_or_else(|| AppError::InvalidPayload("missing endDate/end_date_iso".to_string()))?;
    parse_utc(end_str)
}

fn parse_utc(s: &str) -> Result<DateTime<Utc>, AppError> {
    let dt = DateTime::parse_from_rfc3339(s)
        .map_err(|_| AppError::InvalidPayload(format!("invalid rfc3339: {s}")))?;
    Ok(dt.with_timezone(&Utc))
}

fn read_bool(v: &Value, keys: &[&str]) -> Option<bool> {
    for key in keys {
        if let Some(b) = v.get(*key).and_then(Value::as_bool) {
            return Some(b);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_yes_token_price_handles_number() {
        let v: Value = serde_json::from_str(
            r#"{"tokens":[{"token_id":"1","outcome":"Yes","price":0.49},{"token_id":"2","outcome":"No","price":0.51}]}"#,
        )
        .expect("json");
        let (token_id, price) = extract_yes_token_price(&v).expect("yes token");
        assert_eq!(token_id, "1");
        assert_eq!(price.round_dp(2).to_string(), "0.49");
    }
}
