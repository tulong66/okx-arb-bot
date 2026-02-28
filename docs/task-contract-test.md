# 任务：双 Matcher 契约测试

## 背景

Rust `matcher::match_btc_1h` 和 Python `okx_vol_arb._is_btc_1h_question` 实现了相同的 BTC 1h 题面匹配逻辑。
这是 defense-in-depth 的设计决策，但存在两端不同步的风险。

需要一个共享测试夹具，确保两端对同一组输入产生一致的判断结果。

## 交付物

### 1. 共享测试夹具

文件：`tests/fixtures/btc_1h_matcher_cases.json`

放在 `okx-arb-bot` 仓库中（Rust 端），Python 端通过相对路径引用。

格式：

```json
[
  {
    "question": "Bitcoin Up or Down - May 23 (4 PM ET Candle)",
    "expect_is_btc_1h": true,
    "expect_tenor_minutes": 60,
    "note": "标准蜡烛格式"
  },
  {
    "question": "Bitcoin Up or Down - February 28, 3:00AM-4:00AM ET",
    "expect_is_btc_1h": true,
    "expect_tenor_minutes": 60,
    "note": "标准范围格式，恰好 60 分钟"
  },
  {
    "question": "Bitcoin Up or Down - February 28, 3:45AM-4:00AM ET",
    "expect_is_btc_1h": false,
    "expect_tenor_minutes": 15,
    "note": "15 分钟市场，应拒绝"
  },
  {
    "question": "ETH Up or Down - May 23 (4 PM ET Candle)",
    "expect_is_btc_1h": false,
    "expect_tenor_minutes": null,
    "note": "非 BTC，应拒绝"
  },
  {
    "question": "Bitcoin price prediction for tomorrow",
    "expect_is_btc_1h": false,
    "expect_tenor_minutes": null,
    "note": "无 up or down，应拒绝"
  },
  {
    "question": "$BTC Up or Down - March 1, 11:00PM-12:00AM ET",
    "expect_is_btc_1h": true,
    "expect_tenor_minutes": 60,
    "note": "跨午夜，$BTC 变体"
  }
]
```

至少包含 10 个用例，覆盖：
- 蜡烛格式（通过/拒绝）
- 范围格式（60min 通过 / 15min 拒绝 / 30min 拒绝）
- BTC 关键词变体（bitcoin / $btc / btc）
- 非 BTC 币种（ETH 等）
- 缺少 "up or down"
- 跨午夜时间范围
- 边界情况（空字符串、纯数字等）

### 2. Rust 端契约测试

文件：`tests/contract_matcher.rs`（集成测试）

```rust
// 读取 tests/fixtures/btc_1h_matcher_cases.json
// 对每个 case 调用 matcher::match_btc_1h(question)
// 断言 result.is_btc_1h == expect_is_btc_1h
// 断言 result.tenor_minutes == expect_tenor_minutes
```

### 3. Python 端契约测试

文件：`polymarket-trading-prod/tests/test_contract_matcher.py`

```python
# 读取 ../okx-arb-bot/tests/fixtures/btc_1h_matcher_cases.json
# 对每个 case 调用 _is_btc_1h_question(question)
# 断言结果 == expect_is_btc_1h
```

注意：Python 端的 `_is_btc_1h_question` 只返回 bool，不返回 tenor_minutes，
所以 Python 端只断言 `expect_is_btc_1h`。

### 4. 夹具路径约定

两个仓库是同级目录：
```
projects/opensource/
  ├── okx-arb-bot/           # Rust 端
  │   └── tests/fixtures/btc_1h_matcher_cases.json  ← 夹具在这里
  └── polymarket-trading-prod/  # Python 端
      └── tests/test_contract_matcher.py  ← 通过 ../../okx-arb-bot/... 引用
```

Python 端如果找不到夹具文件，测试应 `pytest.skip("fixture not found")`，不要硬失败。

## 验收标准

1. `cargo test` 通过（含新的契约测试）
2. `pytest tests/test_contract_matcher.py` 通过
3. 夹具至少 10 个用例
4. 两端对所有用例的判断结果一致
