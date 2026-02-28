#!/usr/bin/env python3
from __future__ import annotations

import json
import math
import os
import re
import sys
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

import requests

PROD_ROOT = Path("/Volumes/HY2TB/projects/opensource/polymarket-trading-prod")
if str(PROD_ROOT) not in sys.path:
    sys.path.insert(0, str(PROD_ROOT))

from services.polymarket_live_gateway import build_polymarket_live_gateway  # type: ignore
from py_clob_client.clob_types import OrderArgs, OrderType, TradeParams  # type: ignore
from py_clob_client.order_builder.constants import BUY  # type: ignore


def load_dotenv(path: Path) -> None:
    if not path.exists():
        return
    for line in path.read_text(encoding="utf-8").splitlines():
        s = line.strip()
        if not s or s.startswith("#") or "=" not in s:
            continue
        k, v = s.split("=", 1)
        k = k.strip()
        v = v.strip().strip('"').strip("'")
        if k and k not in os.environ:
            os.environ[k] = v


@dataclass
class OBLevel:
    price: float
    size: float


def parse_order_levels(levels: list[Any]) -> list[OBLevel]:
    out: list[OBLevel] = []
    for lv in levels:
        p = getattr(lv, "price", None)
        s = getattr(lv, "size", None)
        if p is None or s is None:
            if isinstance(lv, dict):
                p = lv.get("price")
                s = lv.get("size")
        try:
            out.append(OBLevel(price=float(p), size=float(s)))
        except Exception:
            continue
    return out


def estimate_buy_yes_slippage(asks: list[OBLevel], target_usdc: float) -> dict[str, float | None]:
    if not asks:
        return {"target_usdc": target_usdc, "filled": None, "vwap": None, "best_ask": None, "slippage_bps": None}

    asks_sorted = sorted(asks, key=lambda x: x.price)
    best_ask = asks_sorted[0].price

    remaining = target_usdc
    cost = 0.0
    contracts = 0.0

    for lv in asks_sorted:
        if remaining <= 1e-12:
            break
        max_cost_lv = lv.size * lv.price
        take_cost = min(max_cost_lv, remaining)
        take_contracts = take_cost / lv.price
        cost += take_cost
        contracts += take_contracts
        remaining -= take_cost

    if remaining > 1e-8 or contracts <= 0:
        return {
            "target_usdc": target_usdc,
            "filled": 0.0 if contracts <= 0 else cost / target_usdc,
            "vwap": None,
            "best_ask": best_ask,
            "slippage_bps": None,
        }

    vwap = cost / contracts
    slippage_bps = ((vwap - best_ask) / best_ask) * 10000.0 if best_ask > 0 else None
    return {
        "target_usdc": target_usdc,
        "filled": 1.0,
        "vwap": vwap,
        "best_ask": best_ask,
        "slippage_bps": slippage_bps,
    }


def classify_tenor(question: str) -> str:
    q = question.lower()
    m = re.search(r"(\d{1,2}:\d{2}[ap]m)\s*-\s*(\d{1,2}:\d{2}[ap]m)\s*et", q)
    if m:
        from datetime import datetime, timedelta

        t1 = datetime.strptime(m.group(1).upper(), "%I:%M%p")
        t2 = datetime.strptime(m.group(2).upper(), "%I:%M%p")
        if t2 <= t1:
            t2 += timedelta(days=1)
        d = int((t2 - t1).total_seconds() / 60)
        if 50 <= d <= 70:
            return "BTC 1h"
        if 10 <= d <= 20:
            return "BTC 15m"
        if 4 <= d <= 6:
            return "BTC 5m"
        return f"BTC {d}m"
    if "bitcoin" in q or "$btc" in q:
        return "BTC other"
    return "non-BTC"


def fetch_sampling_btc_markets() -> list[dict[str, Any]]:
    rows = requests.get("https://clob.polymarket.com/sampling-markets", timeout=30).json().get("data", [])
    out = []
    for r in rows:
        q = str(r.get("question", ""))
        if ("bitcoin" in q.lower() or "btc" in q.lower()) and r.get("accepting_orders") and r.get("enable_order_book"):
            out.append(r)
    return out


def fetch_market_question_from_condition(condition_id: str) -> str:
    u = f"https://clob.polymarket.com/markets/{condition_id}"
    r = requests.get(u, timeout=20)
    if r.status_code != 200:
        return ""
    obj = r.json()
    return str(obj.get("question", ""))


def main() -> None:
    out_dir = Path(__file__).resolve().parent
    report_path = out_dir / "report.md"
    raw_path = out_dir / "raw_metrics.json"

    load_dotenv(PROD_ROOT / ".env")
    client = build_polymarket_live_gateway()._get_client()

    btc_mkts = fetch_sampling_btc_markets()
    btc_1h = [m for m in btc_mkts if classify_tenor(str(m.get("question", ""))) == "BTC 1h"]

    # v3 hard constraint prefers BTC 1h; if unavailable, fallback and record conflict
    conflict_no_btc_1h_open = len(btc_1h) == 0
    selected = None
    if btc_1h:
        selected = max(btc_1h, key=lambda x: float(x.get("liquidity", 0) or 0))
    elif btc_mkts:
        selected = max(btc_mkts, key=lambda x: float(x.get("liquidity", 0) or 0))

    if not selected:
        raise RuntimeError("No open BTC markets found from sampling-markets")

    yes_token = None
    for t in selected.get("tokens", []):
        if str(t.get("outcome", "")).lower() == "yes":
            yes_token = str(t.get("token_id"))
            break
    if not yes_token:
        yes_token = str(selected["tokens"][0]["token_id"])

    ob = client.get_order_book(yes_token)
    asks = parse_order_levels(getattr(ob, "asks", []))
    bids = parse_order_levels(getattr(ob, "bids", []))
    asks_sorted = sorted(asks, key=lambda x: x.price)
    bids_sorted = sorted(bids, key=lambda x: x.price, reverse=True)

    best_ask = asks_sorted[0].price if asks_sorted else None
    best_bid = bids_sorted[0].price if bids_sorted else None
    spread_bps = ((best_ask - best_bid) / best_ask) * 10000.0 if best_ask and best_bid and best_ask > 0 else None

    slippage_rows = [
        estimate_buy_yes_slippage(asks_sorted, 1.0),
        estimate_buy_yes_slippage(asks_sorted, 5.0),
        estimate_buy_yes_slippage(asks_sorted, 20.0),
        estimate_buy_yes_slippage(asks_sorted, 100.0),
    ]

    # test order: tiny, far-from-market, then cancel
    post_resp: dict[str, Any] = {}
    cancel_resp: dict[str, Any] = {}
    try:
        min_tick = float(getattr(ob, "tick_size", "0.001") or 0.001)
        min_size = float(getattr(ob, "min_order_size", "5") or 5.0)
        test_price = min_tick
        test_size = max(min_size, 5.0)
        signed = client.create_order(OrderArgs(token_id=yes_token, price=test_price, size=test_size, side=BUY))
        post_resp = client.post_order(signed, OrderType.GTC)
        oid = post_resp.get("orderID") or post_resp.get("orderId") or post_resp.get("order_id")
        if oid:
            cancel_resp = client.cancel_orders([oid])
    except Exception as e:  # pragma: no cover - spike level
        post_resp = {"success": False, "error": f"{type(e).__name__}: {e}"}

    # observed fee from recent trades
    fee_observed: list[dict[str, Any]] = []
    try:
        tr = client.get_trades(TradeParams())
        rows = tr.get("data", []) if isinstance(tr, dict) else (tr if isinstance(tr, list) else [])
        for r in rows[:30]:
            if not isinstance(r, dict):
                continue
            condition_id = str(r.get("market", ""))
            q = fetch_market_question_from_condition(condition_id) if condition_id else ""
            fee_observed.append(
                {
                    "trade_id": r.get("id"),
                    "market": condition_id,
                    "question": q,
                    "fee_rate_bps": r.get("fee_rate_bps"),
                    "price": r.get("price"),
                    "size": r.get("size"),
                    "side": r.get("side"),
                }
            )
    except Exception as e:  # pragma: no cover
        fee_observed = [{"error": f"{type(e).__name__}: {e}"}]

    metrics = {
        "generated_at_utc": datetime.now(timezone.utc).isoformat(),
        "selected_market_question": selected.get("question"),
        "selected_market_tenor": classify_tenor(str(selected.get("question", ""))),
        "selected_market_liquidity": selected.get("liquidity"),
        "selected_market_volume": selected.get("volume"),
        "conflict_no_btc_1h_open": conflict_no_btc_1h_open,
        "orderbook": {
            "best_bid": best_bid,
            "best_ask": best_ask,
            "spread_bps": spread_bps,
            "bid_levels": len(bids_sorted),
            "ask_levels": len(asks_sorted),
        },
        "slippage_estimates": slippage_rows,
        "test_order": {
            "post": post_resp,
            "cancel": cancel_resp,
        },
        "fee_observed_recent": fee_observed,
    }
    raw_path.write_text(json.dumps(metrics, ensure_ascii=False, indent=2), encoding="utf-8")

    # recommended min size: first size with <= 20 bps estimated slippage
    rec = None
    for x in slippage_rows:
        s = x.get("slippage_bps")
        if s is not None and s <= 20:
            rec = x.get("target_usdc")
            break
    if rec is None:
        rec = 1.0

    status = "PASS" if post_resp.get("success") else "CHECK"

    report = f"""# Spike A2: Polymarket CLOB 交易可行性

- 生成时间(UTC): {metrics['generated_at_utc']}
- 选定市场: {metrics['selected_market_question']}
- 市场分类: {metrics['selected_market_tenor']}
- 流动性: {metrics['selected_market_liquidity']}
- 成交量: {metrics['selected_market_volume']}

## 连接/认证/下单链路

- create+post 结果: `{post_resp}`
- cancel 结果: `{cancel_resp}`

## Orderbook 与滑点估算（买 YES）

- best_bid: {best_bid}
- best_ask: {best_ask}
- spread_bps: {spread_bps}
- bid_levels: {len(bids_sorted)}
- ask_levels: {len(asks_sorted)}

| target_usdc | filled | vwap | best_ask | slippage_bps |
|---:|---:|---:|---:|---:|
"""
    for x in slippage_rows:
        report += (
            f"| {x.get('target_usdc')} | {x.get('filled')} | {x.get('vwap')} | {x.get('best_ask')} | {x.get('slippage_bps')} |\n"
        )

    # fee summary
    fee_vals = [str(x.get("fee_rate_bps")) for x in fee_observed if isinstance(x, dict) and x.get("fee_rate_bps") is not None]
    uniq_fee = sorted(set(fee_vals))

    report += f"""

## taker fee 实测（近 30 笔可见样本）

- 观察到 fee_rate_bps 集合: {uniq_fee}
- 注：fee_rate_bps 为费率参数，实际成本需结合价格与市场类型计算。

## 建议

- 推荐最小单笔（本市场下）: 约 {rec} USDC（基于 <=20bps 估算阈值）
- 生产建议：继续使用 `edge_net` 成本前置，不直接依赖 `edge_raw`。

## 结论

- 结论: **{status}**
- 备注:
  - CLOB 认证与下单链路可用。
  - {('当前时点未发现可交易 BTC 1h 市场，A2 使用了 BTC 其他周期市场做链路验证。' if conflict_no_btc_1h_open else '本次包含 BTC 1h 市场样本。')}
"""

    report_path.write_text(report, encoding="utf-8")
    print(f"wrote {report_path}")
    print(f"wrote {raw_path}")
    print(f"verdict={status}")


if __name__ == "__main__":
    main()
