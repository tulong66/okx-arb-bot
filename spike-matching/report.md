# Spike A3: Gamma题面解析 + BTC 1h 匹配可行性

> 说明：当前实测中，Gamma 直接分页检索 BTC intraday 题面稳定性较差；本 Spike 采用 CLOB 全量市场题面做解析主样本，以验证解析规则本身。该差异已记录为规格-现实冲突项。

- 扫描市场总量: 140000
- BTC Up/Down 候选数: 6677
- 基线 1h 候选数(独立regex): 99
- 解析后 1h(置信度>=0.8): 99
- 解析后 15m(置信度>=0.8): 2952
- 解析后 5m(置信度>=0.8): 0
- BTC 1h 解析成功率: 100.00%

## 白名单题面模式
- `Bitcoin Up or Down - <Month Day>, <HH:MMAM>-<HH:MMPM> ET`

## 黑名单题面模式
- `Bitcoin Up or Down on <Month Day>? (no intraday time range)`
- `Bitcoin Up or Down in <Month/Qx>? (period aggregate, non-1h)`

## 样例（1h）
- Bitcoin Up or Down - May 23 (4 PM ET Candle) | tenor=BTC 1h | conf=0.90
- Bitcoin Up or Down – May 28 (11 AM ET Candle) | tenor=BTC 1h | conf=1.00
- Bitcoin Up or Down – May 28 (4 AM ET Candle) | tenor=BTC 1h | conf=1.00
- Bitcoin Up or Down – May 28 (9 AM ET Candle) | tenor=BTC 1h | conf=1.00
- Bitcoin Up or Down – May 28 (8 PM ET Candle) | tenor=BTC 1h | conf=1.00
- Bitcoin Up or Down – May 28 (2 AM ET Candle) | tenor=BTC 1h | conf=1.00
- Bitcoin Up or Down – May 28 (12 PM ET Candle) | tenor=BTC 1h | conf=1.00
- Bitcoin Up or Down – May 28 (6 AM ET Candle) | tenor=BTC 1h | conf=1.00

## 样例（15m）
- Bitcoin Up or Down - September 12, 9:15PM-9:30PM ET | tenor=BTC 15m | conf=1.00
- Bitcoin Up or Down - September 12, 9:00PM-9:15PM ET | tenor=BTC 15m | conf=1.00
- Bitcoin Up or Down - September 12, 8:45PM-9:00PM ET | tenor=BTC 15m | conf=1.00
- Bitcoin Up or Down - September 13, 7:15AM-7:30AM ET | tenor=BTC 15m | conf=0.90
- Bitcoin Up or Down - September 13, 5:30AM-5:45AM ET | tenor=BTC 15m | conf=0.90


## 结论

- 结论: **PASS**
- 说明:
- BTC 1h 解析规则在当前样本上已达到 >=95% 目标，可进入下一 Wave。
- 仍建议在近期实时窗口做增量抽检，防止题面模板变化。
