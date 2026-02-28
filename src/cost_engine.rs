use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostInput {
    pub p_fair: Decimal,
    pub p_mkt: Decimal,
    pub fee_rate_bps: i64,
    pub slippage_bps: i64,
    pub latency_penalty_bps: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostBreakdown {
    pub edge_raw: Decimal,
    pub fee_eff: Decimal,
    pub slippage_est: Decimal,
    pub latency_penalty: Decimal,
    pub edge_net: Decimal,
}

pub fn compute_edge_net(input: &CostInput) -> CostBreakdown {
    let fee_eff = Decimal::new(input.fee_rate_bps, 4);
    let slippage_est = Decimal::new(input.slippage_bps, 4);
    let latency_penalty = Decimal::new(input.latency_penalty_bps, 4);
    let edge_raw = input.p_fair - input.p_mkt;
    let edge_net = edge_raw - fee_eff - slippage_est - latency_penalty;

    CostBreakdown {
        edge_raw,
        fee_eff,
        slippage_est,
        latency_penalty,
        edge_net,
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;

    use super::*;

    #[test]
    fn computes_cost_breakdown() {
        let input = CostInput {
            p_fair: Decimal::new(55, 2),
            p_mkt: Decimal::new(50, 2),
            fee_rate_bps: 10,
            slippage_bps: 5,
            latency_penalty_bps: 2,
        };
        let out = compute_edge_net(&input);
        assert_eq!(out.edge_raw, Decimal::new(5, 2));
        assert_eq!(out.fee_eff, Decimal::new(10, 4));
        assert_eq!(out.slippage_est, Decimal::new(5, 4));
        assert_eq!(out.latency_penalty, Decimal::new(2, 4));
        assert_eq!(out.edge_net, Decimal::new(483, 4));
    }
}
