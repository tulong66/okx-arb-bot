# Spike A2: Polymarket CLOB 交易可行性

- 生成时间(UTC): 2026-02-28T07:36:53.665828+00:00
- 选定市场: Will bitcoin hit $1m before GTA VI?
- 市场分类: BTC other
- 流动性: None
- 成交量: None

## 连接/认证/下单链路

- create+post 结果: `{'errorMsg': '', 'orderID': '0x553e7e03956c121e68e8c1630302abe3bc7d7a33dc32257231937e4e8f4f5c0b', 'takingAmount': '', 'makingAmount': '', 'status': 'live', 'success': True}`
- cancel 结果: `{'not_canceled': {}, 'canceled': ['0x553e7e03956c121e68e8c1630302abe3bc7d7a33dc32257231937e4e8f4f5c0b']}`

## Orderbook 与滑点估算（买 YES）

- best_bid: 0.485
- best_ask: 0.486
- spread_bps: 20.576131687242817
- bid_levels: 51
- ask_levels: 32

| target_usdc | filled | vwap | best_ask | slippage_bps |
|---:|---:|---:|---:|---:|
| 1.0 | 1.0 | 0.486 | 0.486 | 0.0 |
| 5.0 | 1.0 | 0.48668594794056047 | 0.486 | 14.114155155565493 |
| 20.0 | 1.0 | 0.48767082219501834 | 0.486 | 34.37905751066566 |
| 100.0 | 1.0 | 0.4886644829659955 | 0.486 | 54.82475238673929 |


## taker fee 实测（近 30 笔可见样本）

- 观察到 fee_rate_bps 集合: ['0']
- 注：fee_rate_bps 为费率参数，实际成本需结合价格与市场类型计算。

## 建议

- 推荐最小单笔（本市场下）: 约 1.0 USDC（基于 <=20bps 估算阈值）
- 生产建议：继续使用 `edge_net` 成本前置，不直接依赖 `edge_raw`。

## 结论

- 结论: **PASS**
- 备注:
  - CLOB 认证与下单链路可用。
  - 当前时点未发现可交易 BTC 1h 市场，A2 使用了 BTC 其他周期市场做链路验证。
