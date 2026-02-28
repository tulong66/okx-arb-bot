use chrono::{DateTime, Timelike, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchResult {
    pub is_btc_1h: bool,
    pub confidence: f64,
    pub tenor_minutes: Option<i64>,
    pub reason: String,
}

pub fn match_btc_1h(question: &str) -> MatchResult {
    let q = question.to_lowercase();
    let is_btc = q.contains("bitcoin") || q.contains("$btc") || q.contains(" btc");
    let is_up_down = q.contains("up or down");

    let range_re =
        Regex::new(r"(?i)(\d{1,2}:\d{2}[ap]m)\s*-\s*(\d{1,2}:\d{2}[ap]m)\s*et").expect("regex");
    let candle_re =
        Regex::new(r"(?i)\((\d{1,2})(?::\d{2})?\s*[ap]m\s*et\s*candle\)").expect("regex");

    let mut tenor_minutes = None;
    let mut reason = "no_time_pattern".to_string();
    if let Some(caps) = range_re.captures(question) {
        let a = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
        let b = caps.get(2).map(|m| m.as_str()).unwrap_or_default();
        tenor_minutes = parse_time_range_minutes(a, b);
        reason = format!("time_range={a}-{b}");
    } else if candle_re.captures(question).is_some() {
        tenor_minutes = Some(60);
        reason = "candle_hour".to_string();
    }

    let mut confidence: f64 = 0.0;
    if is_btc {
        confidence += 0.35;
    }
    if is_up_down {
        confidence += 0.30;
    }
    if tenor_minutes.is_some() {
        confidence += 0.35;
    }

    let is_btc_1h = is_btc && is_up_down && matches!(tenor_minutes, Some(60));
    MatchResult {
        is_btc_1h,
        confidence: confidence.clamp(0.0, 1.0),
        tenor_minutes,
        reason,
    }
}

pub fn is_current_window(end_utc: DateTime<Utc>, now_utc: DateTime<Utc>) -> bool {
    let sec = (end_utc - now_utc).num_seconds();
    (1..=3600).contains(&sec)
}

fn parse_time_range_minutes(start_s: &str, end_s: &str) -> Option<i64> {
    let start = chrono::NaiveTime::parse_from_str(&start_s.to_uppercase(), "%I:%M%p").ok()?;
    let end = chrono::NaiveTime::parse_from_str(&end_s.to_uppercase(), "%I:%M%p").ok()?;
    let start_min = i64::from(start.num_seconds_from_midnight() / 60);
    let mut end_min = i64::from(end.num_seconds_from_midnight() / 60);
    if end_min <= start_min {
        end_min += 24 * 60;
    }
    Some(end_min - start_min)
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, Utc};

    use super::*;

    #[test]
    fn parses_15m() {
        let m = match_btc_1h("Bitcoin Up or Down - February 28, 3:45AM-4:00AM ET");
        assert_eq!(m.tenor_minutes, Some(15));
        assert!(!m.is_btc_1h);
    }

    #[test]
    fn parses_1h_candle() {
        let m = match_btc_1h("Bitcoin Up or Down - May 23 (4 PM ET Candle)");
        assert_eq!(m.tenor_minutes, Some(60));
        assert!(m.is_btc_1h);
    }

    #[test]
    fn current_window_filter() {
        let now = Utc::now();
        assert!(is_current_window(now + Duration::minutes(30), now));
        assert!(!is_current_window(now - Duration::seconds(1), now));
        assert!(!is_current_window(now + Duration::hours(2), now));
    }
}
