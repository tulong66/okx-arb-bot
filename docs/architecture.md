# OKX 驱动 Polymarket 概率套利机器人 — 架构设计

更新时间：2026-02-28
版本：v2（基于 V3 规格 + Wave A Spike 结论 + 代码实现对齐）

---

## 1. 设计目标

本系统是一个 Rust + Python 混合架构的量化交易系统，核心逻辑：

> 从 OKX 期权市场提取隐含波动率 → 构建波动率曲面 → 计算 BTC 在特定时间窗内上涨的理论概率 P(Up) → 与 Polymarket 上 BTC 1h 二元期权的市场价格比较 → 发现正 edge 时生成交易信号 → 由 Python 端执行。

架构目标：

1. **清晰分层**：Rust 负责定价与信号生成；Python 负责执行、风控、审计。数据源层明确区分真源（SoT）与索引。
2. **成本前置**：所有交易决策基于 `edge_net`（扣除 fee、slippage、latency penalty 后的净 edge），而非 `edge_raw`。
3. **可审计**：关键决策的全部输入（价格、IV、费用、滑点）写入 JSONL，支持事后回放和验证。
4. **可扩展**：当前只做 BTC 1h，但架构支持后续扩展到 BTC 15m 或多币种，无需重写。

---

## 2. 数据源与真源选择

### 2.1 Polymarket 双接口：CLOB vs Gamma

Polymarket 提供两类接口，职责不同：

| 接口 | 用途 | 提供的关键字段 | 作为 SoT？ |
|------|------|---------------|-----------|
| **CLOB** (`clob.polymarket.com`) | 下单/撤单/盘口查询 | `question`, `accepting_orders`, `enable_order_book`, `closed`, orderbook, `tokens[].price` | **是** — 题面、交易状态、价格的唯一真源 |
| **Gamma** (`gamma-api.polymarket.com`) | 市场搜索/元数据索引 | `title`, `tags`, `endDate`, `conditionId` | **否** — 仅作为候选索引，状态字段不稳定 |

**架构决策**：Gamma 找候选 → CLOB 确认状态和题面 → CLOB 执行交易。Gamma 返回的任何状态字段不得直接用于"可交易性"判断。

### 2.2 OKX 数据源

- **REST**（冷启动）：拉取 BTC 期权 opt-summary（含 IV）和永续 swap ticker（含 BTC 现价）
- **WebSocket**（目标态）：订阅增量行情，触发式重算。当前实现为 REST-only，WS 模块已搭建但未接入主循环
- OKX 数据只在 Rust 层使用，不参与交易执行

---

## 3. 分层架构

### 3.1 总览

```text
┌─────────────────────────────────────────────────────────┐
│                    数据源层                               │
│  OKX (REST/WS)    Polymarket CLOB    Polymarket Gamma   │
└────────┬──────────────────┬──────────────────┬──────────┘
         │                  │                  │
┌────────▼──────────────────▼──────────────────▼──────────┐
│              定价与信号层 (Rust: okx-arb-bot)             │
│                                                          │
│  okx_rest / okx_ws ──→ state_store ──→ pricing          │
│                                          (estimate_σ     │
│                                           + P(Up)=N(d2))│
│  polymarket ──→ matcher ──→ cost_engine ──→ signal      │
│  (discover)    (BTC 1h)    (edge_net)      (JSONL)      │
│                                                          │
│  collector (CSV 快照，用于离线分析和审计)                   │
└────────────────────────┬────────────────────────────────┘
                         │ 信号 JSONL 文件
┌────────────────────────▼────────────────────────────────┐
│           执行与风控层 (Python: polymarket-trading-prod)   │
│                                                          │
│  okx_vol_arb signal source → run_pipeline.py            │
│                              → live_exec.py             │
│                              → artifacts/audit.jsonl    │
└─────────────────────────────────────────────────────────┘
```

### 3.2 架构图（Mermaid）

```mermaid
flowchart TD
    subgraph DataSources["数据源层"]
        OKX["OKX\nREST 冷启动 + WS 增量(目标态)"]
        CLOB["Polymarket CLOB\norderbook + 状态 + 题面(SoT)"]
        Gamma["Polymarket Gamma\n候选索引(非SoT)"]
    end

    subgraph RustLayer["定价与信号层 (Rust: okx-arb-bot)"]
        REST["okx_rest\n冷启动拉取"]
        WS["okx_ws\nWebSocket 增量(WIP)"]
        SS["state_store\n内存行情快照"]
        COL["collector\nCSV 快照存档"]
        PR["pricing\nestimate_σ → P(Up)=N(d2)"]
        PM["polymarket\nGamma 搜索 + CLOB 确认"]
        MA["matcher\nBTC 1h 题面解析"]
        CE["cost_engine\nedge_raw → edge_net"]
        SW["signal\nJSONL 原子写入"]
    end

    subgraph PythonLayer["执行与风控层 (Python)"]
        SIG["okx_vol_arb\n信号源"]
        PIPE["run_pipeline.py"]
        EXEC["live_exec.py\n执行 + 风控"]
        ART["artifacts/\naudit.jsonl"]
    end

    OKX -->|"opt-summary + swap ticker"| REST
    OKX -.->|"增量行情(目标态)"| WS
    REST --> SS
    WS -.-> SS
    SS --> COL
    SS --> PR

    Gamma -->|"tag=bitcoin 候选"| PM
    PM -->|"conditionId"| CLOB
    CLOB -->|"question + 状态 + tokens"| PM
    PM --> MA

    PR -->|"p_fair"| CE
    MA -->|"BTC 1h 可交易市场"| CE
    CE -->|"edge_net > threshold"| SW

    SW -->|"信号 JSONL"| SIG
    SIG --> PIPE
    PIPE --> EXEC
    EXEC -->|"下单/撤单"| CLOB
    EXEC --> ART

    style WS stroke-dasharray: 5 5
```

> 虚线表示目标态（尚未接入主循环）。

### 3.3 Rust 模块详解

#### okx_rest — OKX REST 客户端

- 冷启动拉取 BTC 期权 opt-summary（含每个合约的 `mark_vol`, `fwd_px`, `strike`, `expiry`）
- 拉取 BTC 永续 swap ticker（`last`, `bid_px`, `ask_px`）
- 错误处理：OKX API 返回 `code != "0"` 时映射为 `AppError::OkxApi`
- 所有价格字段使用 `rust_decimal::Decimal`，不使用 f64

#### okx_ws — OKX WebSocket 客户端（WIP）

- 基于 `tokio-tungstenite`，已实现连接、心跳、重连逻辑
- 目标：订阅 opt-summary 和 swap ticker 的增量更新，推送到 state_store
- 当前状态：模块存在但未接入 `main.rs` 主循环，等待 Wave C 集成

#### state_store — 内存行情快照

- `HashMap<String, MarketSnapshot>` 结构，key 格式如 `swap:BTC-USDT-SWAP`
- 每条快照包含：`best_bid`, `best_ask`, `depth_notional`, `updated_at`, `source`
- 职责单一：只存状态，不含业务逻辑

#### collector — CSV 数据采集

- 按日期分目录存储快照：`data/YYYY-MM-DD/options.csv`, `swap_ticker.csv`
- 用于离线分析、回测数据积累、审计追溯
- 通过 `config.data.enable_csv` 控制开关

#### pricing — 定价引擎

- `estimate_sigma(options, end_utc, strike)`：从期权链中选取最近合约（按到期距离 + 行权价距离联合排序），返回其 `mark_vol` 作为 σ 估计
- `p_up_nd2(fwd, strike, sigma, t_years)`：Black-Scholes d2 公式计算 P(Up) = N(d2)，其中 `d2 = (ln(F/K) - 0.5σ²T) / (σ√T)`
- `year_fraction(now, end)`：秒级精度的年化时间分数
- 注意：当前使用最近合约 IV 而非完整 SVI 曲面拟合（SVI 已在 Spike A1 验证通过，留待 Wave C 集成）
- 所有中间计算在 f64 空间完成，最终结果转回 `Decimal`

#### polymarket — 市场发现

- `discover_current_btc_1h_market(client, cfg, now_utc)`：完整的 Gamma→CLOB 发现流水线
- 流程：Gamma 分页搜索（`tag_id=235`, bitcoin）→ matcher 初筛 → CLOB 逐个确认
- CLOB 确认三要素：`accepting_orders=true` + `enable_order_book=true` + `closed=false`
- 返回 `DiscoveredMarket`：condition_id, question, end_utc, yes_token_id, yes_price, confidence
- 候选按 `end_utc` 升序排列，优先选择最近到期的市场

#### matcher — 题面解析

- `match_btc_1h(question)`：基于正则的 Polymarket 题面解析，提取市场特征
- 检测三要素：BTC 关键词（bitcoin/$btc/btc）+ 方向短语（"up or down"）+ 时间模式
- 时间模式支持两种格式：范围式（`3:45AM-4:45AM ET`）和蜡烛式（`4 PM ET Candle`）
- 置信度评分：0.35（BTC）+ 0.30（方向）+ 0.35（时间）= 最高 1.0
- `is_btc_1h` 标志要求三要素全部命中且 tenor 恰好 60 分钟
- `is_current_window(end_utc, now)`：市场到期时间在 1~3600 秒内才视为可交易

#### cost_engine — 成本模型

- `compute_edge_net(input)`：将 edge_raw 扣除全部摩擦成本，输出 edge_net
- 公式：`edge_net = (p_fair - p_mkt) - fee_eff - slippage_est - latency_penalty`
- 输入参数均以 bps 表示（`fee_rate_bps`, `slippage_bps`, `latency_penalty_bps`），内部转为 Decimal（scale=4）
- 输出 `CostBreakdown`：包含 edge_raw、各项成本分解、edge_net，全部字段可审计
- 设计原则：**成本前置** — 只有 `edge_net > min_net_edge_bps` 时才生成信号

#### signal — 信号输出

- `SignalRecord`：16 字段结构体，包含完整决策上下文（market_id, token_id, side, price, size_usdc, source, question, market_end_time_utc, match_confidence, p_fair, p_mkt, edge_raw, fee_eff, slippage_est, latency_penalty, edge_net）
- `write_jsonl_atomic(path, rows)`：原子写入 — 先写 `.jsonl.tmp` 再 `rename`，防止 Python 端读到半写文件
- 自动创建父目录（`create_dir_all`）
- 输出路径由 `config.strategy.signal_output_path` 控制，默认 `signals/okx_vol_arb.jsonl`

### 3.4 Python 执行层（polymarket-trading-prod）

Python 端负责信号消费、下单执行、风控和审计，与 Rust 端通过 JSONL 文件解耦：

- **okx_vol_arb signal source**：监听 `signals/okx_vol_arb.jsonl`，解析 `SignalRecord`
- **run_pipeline.py**：信号验证 → 风控检查 → 执行决策
- **live_exec.py**：通过 Polymarket CLOB API 执行下单/撤单
- **artifacts/audit.jsonl**：执行结果审计日志，记录订单状态、成交价、实际滑点

---

## 4. 配置管理

基于 `figment` 的三层配置加载，优先级从低到高：

```text
代码默认值 (Config::default()) → TOML 文件 (--config) → 环境变量 (OKX_ARB_ 前缀)
```

### 配置结构

| 分组 | 关键字段 | 说明 |
|------|---------|------|
| `app` | `name`, `log_level` | 应用标识、日志级别 |
| `okx` | `rest_base_url`, `ws_public_url`, `uly`, `swap_inst_id`, `timeout_secs` | OKX 连接参数 |
| `stream` | `reconnect_backoff_secs`, `state_stale_ttl_secs` | WebSocket 重连策略（WIP） |
| `data` | `data_dir`, `enable_csv` | CSV 采集开关和存储路径 |
| `strategy` | `min_net_edge_bps`, `stake_usdc`, `default_fee_rate_bps`, `default_slippage_bps`, `default_latency_penalty_bps`, `signal_output_path` | 策略核心参数 |

### 环境变量覆盖

使用 `OKX_ARB_` 前缀 + `__` 分隔嵌套层级：

```bash
OKX_ARB_OKX__TIMEOUT_SECS=3        # 覆盖 okx.timeout_secs
OKX_ARB_STRATEGY__STAKE_USDC=10    # 覆盖 strategy.stake_usdc
```

---

## 5. 错误处理

统一使用 `AppError` 枚举（基于 `thiserror`），所有模块的错误通过 `From` trait 自动转换：

| 变体 | 来源 | 触发场景 |
|------|------|---------|
| `Config` | `figment::Error` | TOML 解析失败、字段缺失 |
| `Http` | `reqwest::Error` | REST 请求超时、网络错误 |
| `Io` | `std::io::Error` | 文件读写、目录创建失败 |
| `Csv` | `csv::Error` | CSV 序列化异常 |
| `Json` | `serde_json::Error` | JSON 解析/序列化失败 |
| `Ws` | `tungstenite::Error` | WebSocket 连接/协议错误 |
| `OkxApi` | OKX REST 响应 | API 返回 `code != "0"` |
| `InvalidPayload` | 业务逻辑 | 数据校验失败（如缺少 yes token、无效定价输入） |
| `DecimalParse` | 数值转换 | 字符串→Decimal 转换失败 |

设计原则：`main.rs` 中使用 `?` 链式传播，遇到不可恢复错误直接退出并打印上下文。

---

## 6. 信号 JSONL Schema

每行一个 JSON 对象，Python 端按行解析。示例：

```json
{
  "market_id": "0x3a7b...",
  "token_id": "12345...",
  "side": "buy_yes",
  "price": "0.49",
  "size_usdc": "5",
  "source": "okx_vol_arb",
  "question": "Bitcoin Up or Down - Feb 28 (4 PM ET Candle)",
  "market_end_time_utc": "2026-02-28T21:00:00Z",
  "match_confidence": "1.00",
  "p_fair": "0.5200",
  "p_mkt": "0.4900",
  "edge_raw": "0.0300",
  "fee_eff": "0.0010",
  "slippage_est": "0.0005",
  "latency_penalty": "0.0002",
  "edge_net": "0.0283"
}
```

字段说明：

| 字段 | 类型 | 说明 |
|------|------|------|
| `market_id` | string | Polymarket conditionId |
| `token_id` | string | Yes token ID，用于下单 |
| `side` | string | 固定 `buy_yes`（当前只做多） |
| `price` | Decimal | 下单价格（= p_mkt） |
| `size_usdc` | Decimal | 下注金额 |
| `source` | string | 信号来源标识 |
| `p_fair` / `p_mkt` | Decimal | 理论概率 / 市场价格 |
| `edge_raw` / `edge_net` | Decimal | 原始 edge / 扣费后净 edge |
| `fee_eff` / `slippage_est` / `latency_penalty` | Decimal | 各项成本分解 |

---

## 7. Spike 验证结果

在正式实现前，通过三个 Spike 验证了关键技术假设：

| Spike | 目标 | 结论 | 关键指标 |
|-------|------|------|---------|
| **A1: SVI 定价链** | OKX IV → SVI 拟合 → P(Up) 计算 | PASS | IV RMSE 0.0055%，P(Up) 误差 0.00000000（5 个行权价全部精确匹配） |
| **A2: CLOB 集成** | Polymarket CLOB 认证 + 下单 + 撤单 | PASS | 完整订单生命周期验证通过，1-100 USDC 滑点 0-55bps |
| **A3: 题面匹配** | BTC 1h 市场自动识别 | PASS | 扫描 140K+ 市场，99/99 BTC 1h 正确解析（100% 准确率） |

详细报告见 `spike-svi/report.md`、`spike-clob/report.md`、`spike-matching/report.md`。

---

## 8. 实现状态

| 阶段 | 范围 | 状态 |
|------|------|------|
| **Wave A** | Spike 验证（SVI、CLOB、Matching） | ✅ 完成 |
| **Wave B** | Rust 定价引擎 + 信号生成（REST 冷启动） | ✅ 完成 |
| **Wave C** | WebSocket 增量行情 + 主循环集成 | 🔲 待实现 |
| **Wave D** | Python 执行层集成 + 端到端测试 | 🔲 待实现 |

### Wave B 已实现清单

- [x] OKX REST 冷启动（opt-summary + swap ticker）
- [x] 内存行情快照（state_store）
- [x] CSV 数据采集（collector）
- [x] Polymarket 市场发现（Gamma→CLOB 流水线）
- [x] BTC 1h 题面解析（matcher，正则 + 置信度评分）
- [x] 定价引擎（estimate_sigma + P(Up)=N(d2)）
- [x] 成本模型（edge_net = edge_raw - fee - slippage - latency）
- [x] 信号 JSONL 原子写入
- [x] 三层配置加载（defaults → TOML → env）
- [x] 统一错误处理（AppError + thiserror）
- [x] CLI 入口（clap，支持 --config 和 --dry_run）

---

## 9. 运行方式

```bash
# 使用默认配置
cargo run

# 指定配置文件
cargo run -- --config config.toml

# Dry run 模式（不实际下单，仅生成信号）
cargo run -- --config config.toml --dry_run

# 运行测试
cargo test
```

### 主流程（单次冷启动）

```text
1. 加载配置（defaults → TOML → env）
2. OKX REST 冷启动：拉取期权链 + swap ticker
3. 写入 state_store + CSV 快照（如启用）
4. Polymarket 市场发现：Gamma 搜索 → CLOB 确认
5. matcher 验证：BTC 1h + 当前窗口
6. 定价：estimate_sigma → P(Up) = N(d2)
7. 成本计算：edge_net = edge_raw - fee - slippage - latency
8. 阈值判断：edge_net > min_net_edge_bps → 写入信号 JSONL
```

> 当前为单次执行模式。Wave C 将引入 WebSocket 驱动的持续循环。
