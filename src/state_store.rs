use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketSnapshot {
    pub key: String,
    pub best_bid: Option<Decimal>,
    pub best_ask: Option<Decimal>,
    pub depth_notional: Option<Decimal>,
    pub updated_at: DateTime<Utc>,
    pub source: String,
}

#[derive(Debug, Default)]
pub struct StateStore {
    snapshots: HashMap<String, MarketSnapshot>,
}

impl StateStore {
    pub fn upsert(&mut self, snapshot: MarketSnapshot) {
        self.snapshots.insert(snapshot.key.clone(), snapshot);
    }

    pub fn get(&self, key: &str) -> Option<&MarketSnapshot> {
        self.snapshots.get(key)
    }

    pub fn len(&self) -> usize {
        self.snapshots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.snapshots.is_empty()
    }

    pub fn is_stale(&self, key: &str, ttl_secs: u64, now: DateTime<Utc>) -> bool {
        let Some(s) = self.snapshots.get(key) else {
            return true;
        };
        now.signed_duration_since(s.updated_at) > Duration::seconds(ttl_secs as i64)
    }
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, Utc};
    use rust_decimal::Decimal;

    use super::*;

    #[test]
    fn stale_detection_works() {
        let now = Utc::now();
        let mut store = StateStore::default();
        store.upsert(MarketSnapshot {
            key: "swap:BTC-USDT-SWAP".to_string(),
            best_bid: Some(Decimal::new(64000, 0)),
            best_ask: Some(Decimal::new(64010, 0)),
            depth_notional: None,
            updated_at: now - Duration::seconds(20),
            source: "rest".to_string(),
        });

        assert!(store.is_stale("swap:BTC-USDT-SWAP", 15, now));
        assert!(!store.is_stale("swap:BTC-USDT-SWAP", 30, now));
    }
}
