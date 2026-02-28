# OKX-Polymarket 套利系统 — Web Dashboard 需求规格

版本：v1 draft
日期：2026-02-28

---

## 1. 目标

为当前 CLI-only 的套利系统增加 Web Dashboard，实现：

1. **实时监控**：当前 BTC 1h 市场状态、定价参数、edge 水位
2. **信号追踪**：历史信号时间线，含完整 16 字段决策上下文
3. **执行审计**：paper/live 模式下的交易执行状态、P&L 追踪
4. **系统健康**：Rust 引擎运行状态、API 可达性、数据新鲜度

非目标（v1 不做）：
- 手动下单/撤单操作界面
- 策略参数在线调整
- 多用户权限管理

---

## 2. 技术栈

| 层 | 技术 | 说明 |
|----|------|------|
| Frontend | Angular 19+ | SPA |
| UI 组件库 | NG-ZORRO (Ant Design) | 数据密集型展示 |
| 图表 | ECharts (ngx-echarts) | 金融图表、瀑布图 |
| Backend | FastAPI (Python) | REST + WebSocket |
| 数据源 | 文件系统 | Rust JSONL + Python artifacts |

### 为什么不在 Rust 端加 API？

Rust 端当前是单次执行模式（冷启动→计算→写文件→退出），没有常驻进程。
Dashboard 后端放在 Python 端，因为：
- Python 端已有常驻执行逻辑（live_exec）
- 审计日志、执行状态都在 Python 端
- FastAPI 生态成熟，WebSocket 支持好
- 避免 Rust 端引入 HTTP server 依赖

---

## 3. 数据源

### 3.1 Rust 端产出（只读）

| 文件 | 格式 | 内容 | 更新频率 |
|------|------|------|----------|
| `signals/okx_vol_arb.jsonl` | JSONL | 交易信号（16 字段） | 每次 Rust 运行时覆写 |
| `data/{date}/options.csv` | CSV | OKX 期权链快照 | 每次运行（如启用） |
| `data/{date}/swap_ticker.csv` | CSV | BTC 永续合约行情 | 每次运行（如启用） |

信号 JSONL 字段（完整）：
```
market_id, token_id, side, price, size_usdc, source,
question, market_end_time_utc, match_confidence,
p_fair, p_mkt, edge_raw, fee_eff, slippage_est,
latency_penalty, edge_net
```

### 3.2 Python 端产出

| 文件 | 格式 | 内容 |
|------|------|------|
| `artifacts/{mode}/prod/{date}/signals.from_spike.jsonl` | JSONL | 已处理信号 |
| `artifacts/{mode}/prod/{date}/audit.jsonl` | JSONL | 执行审计事件 |
| `artifacts/{mode}/prod/{date}/summary.json` | JSON | 日汇总 |
| `artifacts/{mode}/prod/{date}/pipeline_report.json` | JSON | 管道报告 |
| `artifacts/{mode}/prod/{date}/reconciliation.json` | JSON | 对账数据 |

审计事件类型：
- `signal_received` — 信号接收
- `trade_executed` — 交易执行（含 filled_price, realized_pnl_usdc）

---

## 4. 页面设计

### 4.1 Overview（总览页）— 默认首页

一屏展示系统核心状态，NG-ZORRO Grid 布局。

**卡片区（顶部 4 列）：**

| 卡片 | 数据 | 来源 |
|------|------|------|
| 当前市场 | question + 到期倒计时 | signals JSONL |
| Edge 水位 | edge_net 数值 + 正/负色标 | signals JSONL |
| 今日 P&L | 累计 realized_pnl_usdc | audit.jsonl |
| 系统状态 | Rust 最后运行时间 + 模式(paper/live) | 文件 mtime + config |

**图表区（中部）：**
- Edge 时间线折线图（ECharts）：横轴时间，纵轴 edge_net，标注交易执行点
- 成本瀑布图（ECharts waterfall）：edge_raw → -fee → -slippage → -latency → edge_net

**表格区（底部）：**
- 最近 10 条信号，NG-ZORRO Table，可展开查看全部 16 字段

### 4.2 Pricing（定价页）

展示 Rust 定价引擎的输入输出。

**指标卡片：**
- BTC 现价（swap ticker last）
- 选用 σ（mark_vol）
- P(Up) = N(d2)
- Forward price

**图表：**
- 期权链 IV 散点图：横轴 strike，纵轴 mark_vol，标注选用合约
- P(Up) 历史趋势（如有多次运行数据）

**数据来源：** `data/{date}/options.csv` + `swap_ticker.csv` + signals JSONL 中的 p_fair

### 4.3 Signals（信号页）

信号历史的完整视图。

**筛选栏：**
- 日期范围选择器
- side 筛选（buy_yes / buy_no）
- edge_net 最小值滑块

**主表格（NG-ZORRO Table）：**
- 列：时间、question、side、price、edge_net、match_confidence、状态
- 可排序、可展开（展开显示全部 16 字段）
- 行颜色：edge_net > 0 绿色，≤ 0 灰色

**数据来源：** 扫描 `signals/` 目录下所有 JSONL + `artifacts/` 下历史信号

### 4.4 Execution（执行页）

交易执行状态与 P&L 追踪。

**状态面板：**
- 运行模式：paper / live（醒目标签）
- 今日已执行交易数 / 上限
- 今日累计 P&L / 日亏损限额
- 市场冷却状态

**交易表格：**
- 列：时间、market_id、side、下单价、成交价、滑点、P&L、状态
- 数据来源：audit.jsonl（event=trade_executed）

**P&L 图表：**
- 累计 P&L 折线图（按日）
- 单笔 P&L 柱状图

**数据来源：** `artifacts/{mode}/prod/{date}/audit.jsonl` + `summary.json`

### 4.5 System（系统健康页）

**健康检查卡片：**

| 检查项 | 方法 | 正常/异常判断 |
|--------|------|--------------|
| Rust 引擎 | signals JSONL 文件 mtime | < 5min 正常 |
| OKX API | 最新 CSV 快照 mtime | < 10min 正常 |
| Polymarket CLOB | 尝试 GET /markets | HTTP 200 |
| Python 执行器 | audit.jsonl mtime | < 当日 |
| 磁盘空间 | df 检查 data/ 和 artifacts/ | > 1GB |

**日志查看器：**
- 最近 100 行 Rust stdout/stderr（如有日志文件）
- 最近 100 条审计事件

---

## 5. API 设计

### 5.1 REST Endpoints

```
GET  /api/overview          — 总览数据（聚合）
GET  /api/pricing/latest    — 最新定价数据
GET  /api/pricing/options   — 期权链数据（指定日期）
GET  /api/signals           — 信号列表（分页 + 筛选）
GET  /api/signals/{id}      — 单条信号详情
GET  /api/execution/today   — 今日执行汇总
GET  /api/execution/trades  — 交易列表（分页）
GET  /api/execution/pnl     — P&L 时间序列
GET  /api/system/health     — 系统健康检查
GET  /api/system/config     — 当前配置（脱敏）
```

### 5.2 WebSocket

```
WS /ws/live
  → 推送事件：
    - signal_update    — 新信号产生
    - trade_update     — 交易状态变更
    - health_update    — 健康状态变更（每 30s）
    - pricing_update   — 定价数据刷新
```

**实现方式：** FastAPI 后端用 `watchfiles` 监听 JSONL/CSV 文件变更，变更时解析增量并通过 WebSocket 推送。

### 5.3 数据刷新策略

| 数据类型 | 刷新方式 | 频率 |
|----------|----------|------|
| 信号 | 文件监听 + WS 推送 | 实时（文件变更触发） |
| 审计事件 | 文件监听 + WS 推送 | 实时 |
| 定价数据 | 文件监听 + WS 推送 | 每次 Rust 运行 |
| 健康检查 | 定时轮询 | 30s |
| 历史数据 | REST 按需拉取 | 用户操作触发 |

---

## 6. 项目结构

```
okx-arb-bot/
  dashboard/
    backend/                 # FastAPI
      app/
        main.py              # FastAPI 入口
        routers/
          overview.py
          pricing.py
          signals.py
          execution.py
          system.py
        services/
          file_watcher.py    # watchfiles 文件监听
          signal_parser.py   # JSONL/CSV 解析
          health_checker.py  # 健康检查
        ws/
          manager.py         # WebSocket 连接管理
        models/
          schemas.py         # Pydantic 模型
        config.py            # Dashboard 配置
      requirements.txt
    frontend/                # Angular
      src/
        app/
          pages/
            overview/
            pricing/
            signals/
            execution/
            system/
          shared/
            components/      # 复用组件
            services/        # API + WS 服务
          app.routes.ts
      angular.json
      package.json
```

Dashboard 代码放在 `okx-arb-bot/dashboard/` 下，作为子项目。
不放在 `polymarket-trading-prod` 中，因为 Dashboard 主要服务于 Rust 定价引擎的可视化。

---

## 7. 实现分期

### Phase 1：骨架 + Overview（MVP）
- FastAPI 骨架 + 信号 JSONL 解析
- Angular 项目初始化 + NG-ZORRO 集成
- Overview 页面（4 卡片 + 信号表格）
- 单个 REST endpoint: `/api/overview`

### Phase 2：Signals + Pricing
- 信号列表页（分页、筛选、展开）
- 定价页（期权链散点图、P(Up) 指标）
- ECharts 集成（edge 折线图、成本瀑布图）

### Phase 3：Execution + WebSocket
- 执行页（交易表格、P&L 图表）
- WebSocket 实时推送
- 文件监听服务

### Phase 4：System Health + 打磨
- 系统健康页
- 日志查看器
- 响应式布局优化
- 错误处理完善

---

## 8. 验收标准

1. `npm start` 启动前端，`uvicorn` 启动后端，浏览器可访问
2. Overview 页正确展示最新信号数据和 edge 水位
3. Signals 页可浏览历史信号，支持分页和筛选
4. Pricing 页展示期权链 IV 散点图
5. Execution 页展示交易记录和累计 P&L
6. WebSocket 推送在信号文件变更时 < 2s 延迟
7. System 页健康检查全部绿灯（正常运行时）

---

## 9. 开放问题

1. **认证**：v1 是否需要登录？（建议：不需要，仅本地/内网访问）
2. **数据库**：是否引入 SQLite 做历史聚合？（建议：v1 纯文件读取，Phase 4 再评估）
3. **部署**：Docker Compose 还是裸跑？（建议：开发阶段裸跑，稳定后 Docker 化）
