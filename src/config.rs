use std::path::Path;

use figment::{
    Figment,
    providers::{Env, Format, Serialized, Toml},
};
use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub app: AppConfig,
    pub okx: OkxConfig,
    pub stream: StreamConfig,
    pub data: DataConfig,
    pub strategy: StrategyConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub name: String,
    pub log_level: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OkxConfig {
    pub rest_base_url: String,
    pub ws_public_url: String,
    pub inst_type: String,
    pub uly: String,
    pub swap_inst_id: String,
    pub timeout_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamConfig {
    pub reconnect_backoff_secs: u64,
    pub reconnect_backoff_max_secs: u64,
    pub state_stale_ttl_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataConfig {
    pub data_dir: String,
    pub enable_csv: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyConfig {
    pub market_tenor_allowlist: Vec<String>,
    pub min_net_edge_bps: i64,
    pub stake_usdc: i64,
    pub default_fee_rate_bps: i64,
    pub default_slippage_bps: i64,
    pub default_latency_penalty_bps: i64,
    pub signal_output_path: String,
    pub gamma_base_url: String,
    pub clob_base_url: String,
    pub bitcoin_tag_id: String,
    pub gamma_max_pages: usize,
    pub gamma_page_limit: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            app: AppConfig {
                name: "okx-arb-bot".to_string(),
                log_level: "info".to_string(),
            },
            okx: OkxConfig {
                rest_base_url: "https://www.okx.com".to_string(),
                ws_public_url: "wss://ws.okx.com:8443/ws/v5/public".to_string(),
                inst_type: "OPTION".to_string(),
                uly: "BTC-USD".to_string(),
                swap_inst_id: "BTC-USDT-SWAP".to_string(),
                timeout_secs: 10,
            },
            stream: StreamConfig {
                reconnect_backoff_secs: 1,
                reconnect_backoff_max_secs: 30,
                state_stale_ttl_secs: 15,
            },
            data: DataConfig {
                data_dir: "data".to_string(),
                enable_csv: true,
            },
            strategy: StrategyConfig {
                market_tenor_allowlist: vec!["BTC 1h".to_string()],
                min_net_edge_bps: 0,
                stake_usdc: 5,
                default_fee_rate_bps: 0,
                default_slippage_bps: 10,
                default_latency_penalty_bps: 3,
                signal_output_path: "signals/okx_vol_arb.jsonl".to_string(),
                gamma_base_url: "https://gamma-api.polymarket.com".to_string(),
                clob_base_url: "https://clob.polymarket.com".to_string(),
                bitcoin_tag_id: "235".to_string(),
                gamma_max_pages: 4,
                gamma_page_limit: 200,
            },
        }
    }
}

pub fn load_config(path: Option<&Path>) -> Result<Config, AppError> {
    let mut figment = Figment::from(Serialized::defaults(Config::default()));
    if let Some(config_path) = path {
        figment = figment.merge(Toml::file(config_path));
    }

    figment = figment.merge(Env::prefixed("OKX_ARB_").split("__"));

    Ok(figment.extract::<Config>()?)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::NamedTempFile;

    use super::*;

    #[test]
    fn default_config_contains_btc_1h_allowlist() {
        let cfg = load_config(None).expect("load default config");
        assert_eq!(cfg.strategy.market_tenor_allowlist, vec!["BTC 1h"]);
    }

    #[test]
    fn file_overrides_defaults() {
        let mut file = NamedTempFile::new().expect("tmp toml");
        file.write_all(
            br#"
[okx]
swap_inst_id = "BTC-USDT"

[data]
enable_csv = false
"#,
        )
        .expect("write toml");

        let cfg = load_config(Some(file.path())).expect("load file config");
        assert_eq!(cfg.okx.swap_inst_id, "BTC-USDT");
        assert!(!cfg.data.enable_csv);
    }

    #[test]
    fn env_overrides_file() {
        let mut file = NamedTempFile::new().expect("tmp toml");
        file.write_all(
            br#"
[okx]
timeout_secs = 9
"#,
        )
        .expect("write toml");

        unsafe {
            std::env::set_var("OKX_ARB_OKX__TIMEOUT_SECS", "3");
        }
        let cfg = load_config(Some(file.path())).expect("load config");
        assert_eq!(cfg.okx.timeout_secs, 3);
        unsafe {
            std::env::remove_var("OKX_ARB_OKX__TIMEOUT_SECS");
        }
    }
}
