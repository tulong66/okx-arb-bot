use std::path::PathBuf;

use chrono::Utc;
use clap::Parser;
use reqwest::Client;
use rust_decimal::{Decimal, prelude::FromPrimitive};
use tracing::{info, warn};
use tracing_subscriber::{EnvFilter, fmt};

use okx_arb_bot::{
    collector::CsvCollector,
    config::load_config,
    cost_engine::{CostInput, compute_edge_net},
    error::AppError,
    matcher,
    okx_rest::OkxRestClient,
    polymarket::{DiscoverConfig, discover_current_btc_1h_market},
    pricing::{estimate_sigma, p_up_nd2, year_fraction},
    signal::{SignalRecord, write_jsonl_atomic},
    state_store::{MarketSnapshot, StateStore},
};

#[derive(Debug, Parser)]
#[command(name = "okx-pricer")]
#[command(about = "OKX-driven Polymarket pricing and signal engine (Wave B scaffold)")]
struct Cli {
    #[arg(long)]
    config: Option<PathBuf>,

    #[arg(long, default_value_t = false)]
    dry_run: bool,
}

#[tokio::main]
async fn main() -> Result<(), AppError> {
    let cli = Cli::parse();
    let config = load_config(cli.config.as_deref())?;

    fmt()
        .with_env_filter(EnvFilter::new(config.app.log_level.clone()))
        .with_target(false)
        .compact()
        .init();

    if config.strategy.market_tenor_allowlist != vec!["BTC 1h".to_string()] {
        warn!(
            ?config.strategy.market_tenor_allowlist,
            "market tenor allowlist differs from strict BTC 1h profile"
        );
    }

    info!(bot = %config.app.name, dry_run = cli.dry_run, "starting cold-start fetch");

    let rest_client = OkxRestClient::new(config.okx.clone())?;
    let option_rows = rest_client.fetch_option_summary().await?;
    let swap_ticker = rest_client.fetch_swap_ticker().await?;

    let mut store = StateStore::default();
    store.upsert(MarketSnapshot {
        key: format!("swap:{}", swap_ticker.inst_id),
        best_bid: Some(swap_ticker.bid_px),
        best_ask: Some(swap_ticker.ask_px),
        depth_notional: None,
        updated_at: Utc::now(),
        source: "okx_rest_cold_start".to_string(),
    });

    if config.data.enable_csv {
        let collector = CsvCollector::new(config.data.data_dir.clone());
        let ts = Utc::now();
        let options_path = collector.record_option_snapshot(ts, &option_rows)?;
        let ticker_path = collector.record_swap_ticker(ts, &swap_ticker)?;
        info!(
            options_path = %options_path.display(),
            ticker_path = %ticker_path.display(),
            options_count = option_rows.len(),
            "cold-start snapshots written"
        );
    }

    let now_utc = Utc::now();
    let http = Client::builder()
        .timeout(std::time::Duration::from_secs(config.okx.timeout_secs))
        .build()?;
    let discover_cfg = DiscoverConfig {
        gamma_base_url: config.strategy.gamma_base_url.clone(),
        clob_base_url: config.strategy.clob_base_url.clone(),
        bitcoin_tag_id: config.strategy.bitcoin_tag_id.clone(),
        max_pages: config.strategy.gamma_max_pages,
        page_limit: config.strategy.gamma_page_limit,
    };
    let maybe_market = discover_current_btc_1h_market(&http, &discover_cfg, now_utc).await?;
    let Some(market) = maybe_market else {
        info!("no tradable BTC 1h market found in current window");
        info!(state_size = store.len(), "wave-c ended without signal");
        return Ok(());
    };

    let matched = matcher::match_btc_1h(&market.question);
    if !matched.is_btc_1h {
        info!(question = %market.question, "discovered market is not BTC 1h after matcher check");
        return Ok(());
    }
    if !matcher::is_current_window(market.end_utc, now_utc) {
        info!(end_utc = %market.end_utc, "market is not in current 1h window");
        return Ok(());
    }

    let strike = swap_ticker.last;
    let Some(sigma) = estimate_sigma(&option_rows, market.end_utc, strike) else {
        info!("cannot estimate sigma from option summary");
        return Ok(());
    };
    let t_years = year_fraction(now_utc, market.end_utc);
    let p_fair = p_up_nd2(swap_ticker.last, strike, sigma, t_years)?;
    let p_mkt = market.yes_price;

    let costs = compute_edge_net(&CostInput {
        p_fair,
        p_mkt,
        fee_rate_bps: config.strategy.default_fee_rate_bps,
        slippage_bps: config.strategy.default_slippage_bps,
        latency_penalty_bps: config.strategy.default_latency_penalty_bps,
    });

    let threshold = Decimal::new(config.strategy.min_net_edge_bps, 4);
    if costs.edge_net <= threshold {
        info!(
            ?costs.edge_net,
            ?threshold,
            market_id = %market.condition_id,
            "edge_net not positive enough, skipping signal"
        );
        return Ok(());
    }

    let confidence = Decimal::from_f64(market.confidence)
        .ok_or_else(|| AppError::InvalidPayload("confidence conversion failed".to_string()))?;
    let signal = SignalRecord {
        market_id: market.condition_id.clone(),
        token_id: market.yes_token_id.clone(),
        side: "buy_yes".to_string(),
        price: p_mkt,
        size_usdc: Decimal::new(config.strategy.stake_usdc, 0),
        source: "okx_vol_arb".to_string(),
        question: market.question.clone(),
        market_end_time_utc: market.end_utc,
        match_confidence: confidence,
        p_fair,
        p_mkt,
        edge_raw: costs.edge_raw,
        fee_eff: costs.fee_eff,
        slippage_est: costs.slippage_est,
        latency_penalty: costs.latency_penalty,
        edge_net: costs.edge_net,
    };

    let signal_path = PathBuf::from(&config.strategy.signal_output_path);
    let out = write_jsonl_atomic(&signal_path, &[signal])?;
    info!(signal_path = %out.display(), "wave-c signal generated");
    info!(state_size = store.len(), "wave-c finished");
    Ok(())
}
