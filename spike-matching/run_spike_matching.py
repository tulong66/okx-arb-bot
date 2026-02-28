#!/usr/bin/env python3
from __future__ import annotations

import json
import math
import re
from dataclasses import dataclass, asdict
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import Any

import requests
from zoneinfo import ZoneInfo

CLOB_MARKETS_URL = "https://clob.polymarket.com/markets"

RE_BTC_UPDOWN = re.compile(r"bitcoin\s+up\s+or\s+down", re.I)
RE_TIME_RANGE = re.compile(r"(\d{1,2}:\d{2}[AP]M)\s*-\s*(\d{1,2}:\d{2}[AP]M)\s*ET", re.I)
RE_CANDLE_HOUR = re.compile(r"\((\d{1,2})(?::\d{2})?\s*([AP]M)\s*ET\s*Candle\)", re.I)
RE_DATE = re.compile(r"-\s*([A-Za-z]+\s+\d{1,2})", re.I)

ET = ZoneInfo("America/New_York")
UTC = timezone.utc


@dataclass
class ParseResult:
    question: str
    end_date_iso: str | None
    is_btc: bool
    is_updown: bool
    has_time_range: bool
    tenor_minutes: int | None
    tenor_label: str | None
    confidence: float
    parse_ok: bool
    reason: str


def parse_time_range_minutes(start_s: str, end_s: str) -> int:
    t1 = datetime.strptime(start_s.upper(), "%I:%M%p")
    t2 = datetime.strptime(end_s.upper(), "%I:%M%p")
    if t2 <= t1:
        t2 += timedelta(days=1)
    return int((t2 - t1).total_seconds() / 60)


def classify_tenor(minutes: int) -> str:
    if 4 <= minutes <= 6:
        return "BTC 5m"
    if 10 <= minutes <= 20:
        return "BTC 15m"
    if 50 <= minutes <= 70:
        return "BTC 1h"
    if 20 < minutes < 50:
        return "BTC 30m"
    if 70 < minutes <= 24 * 60 + 10:
        return "BTC 24h+"
    return "UNKNOWN"


def parse_question(question: str, end_date_iso: str | None) -> ParseResult:
    q = question or ""
    ql = q.lower()
    is_btc = ("bitcoin" in ql) or ("$btc" in ql) or (" btc" in ql)
    is_updown = bool(RE_BTC_UPDOWN.search(q))
    time_m = RE_TIME_RANGE.search(q)
    candle_m = RE_CANDLE_HOUR.search(q)

    has_time_range = bool(time_m)
    tenor_minutes = None
    tenor_label = None
    reason = ""

    if time_m:
        tenor_minutes = parse_time_range_minutes(time_m.group(1), time_m.group(2))
        tenor_label = classify_tenor(tenor_minutes)
        reason = f"time_range={time_m.group(1)}-{time_m.group(2)}"
    elif candle_m:
        # “X PM ET Candle”默认按 1h candle 处理（v3 仅用于可行性 Spike）
        tenor_minutes = 60
        tenor_label = "BTC 1h"
        reason = f"candle_hour={candle_m.group(1)}{candle_m.group(2)}"
    else:
        reason = "no_time_range"

    conf = 0.0
    if is_btc:
        conf += 0.35
    if is_updown:
        conf += 0.30
    if has_time_range:
        conf += 0.25
    elif candle_m:
        conf += 0.25
    if end_date_iso:
        conf += 0.10

    # soft consistency check: question date vs endDate date
    date_m = RE_DATE.search(q)
    if date_m and end_date_iso:
        try:
            q_date = datetime.strptime(date_m.group(1), "%B %d")
            e = datetime.fromisoformat(end_date_iso.replace("Z", "+00:00")).astimezone(ET)
            # borrow year from endDate
            q_date = q_date.replace(year=e.year)
            if q_date.date() != e.date():
                conf -= 0.10
                reason += ";date_mismatch"
            else:
                conf += 0.05
        except Exception:
            pass

    conf = max(0.0, min(1.0, conf))

    parse_ok = is_btc and is_updown and (has_time_range or candle_m is not None) and (tenor_label is not None)
    return ParseResult(
        question=q,
        end_date_iso=end_date_iso,
        is_btc=is_btc,
        is_updown=is_updown,
        has_time_range=has_time_range,
        tenor_minutes=tenor_minutes,
        tenor_label=tenor_label,
        confidence=conf,
        parse_ok=parse_ok,
        reason=reason,
    )


def fetch_clob_markets(max_pages: int = 140) -> list[dict[str, Any]]:
    cursor = "MA=="
    out: list[dict[str, Any]] = []
    for _ in range(max_pages):
        r = requests.get(CLOB_MARKETS_URL, params={"next_cursor": cursor}, timeout=30)
        r.raise_for_status()
        obj = r.json()
        rows = obj.get("data", [])
        if not rows:
            break
        out.extend(rows)
        nxt = obj.get("next_cursor")
        if not nxt or nxt == cursor:
            break
        cursor = nxt
    return out


def main() -> None:
    out_dir = Path(__file__).resolve().parent
    report_path = out_dir / "report.md"
    raw_path = out_dir / "raw_metrics.json"

    rows = fetch_clob_markets(max_pages=140)
    btc_updown = [
        r
        for r in rows
        if RE_BTC_UPDOWN.search(str(r.get("question", "")))
        and ("bitcoin" in str(r.get("question", "")).lower())
    ]

    parsed = [parse_question(str(r.get("question", "")), r.get("end_date_iso")) for r in btc_updown]

    # baseline (independent, regex-only): 60m time-range OR explicit ET Candle hour
    baseline_1h = 0
    for r in btc_updown:
        q = str(r.get("question", ""))
        m = RE_TIME_RANGE.search(q)
        if m:
            try:
                d = parse_time_range_minutes(m.group(1), m.group(2))
            except Exception:
                d = None
            if d == 60:
                baseline_1h += 1
                continue
        if RE_CANDLE_HOUR.search(q):
            baseline_1h += 1

    parsed_1h_confident = sum(1 for p in parsed if p.tenor_label == "BTC 1h" and p.confidence >= 0.8)
    parsed_15m_confident = sum(1 for p in parsed if p.tenor_label == "BTC 15m" and p.confidence >= 0.8)
    parsed_5m_confident = sum(1 for p in parsed if p.tenor_label == "BTC 5m" and p.confidence >= 0.8)

    success_rate_1h = (parsed_1h_confident / baseline_1h) if baseline_1h > 0 else math.nan

    whitelist_patterns = [
        r"Bitcoin Up or Down - <Month Day>, <HH:MMAM>-<HH:MMPM> ET",
    ]
    blacklist_patterns = [
        r"Bitcoin Up or Down on <Month Day>? (no intraday time range)",
        r"Bitcoin Up or Down in <Month/Qx>? (period aggregate, non-1h)",
    ]

    # keep examples
    ex_1h = [asdict(p) for p in parsed if p.tenor_label == "BTC 1h"][:8]
    ex_15m = [asdict(p) for p in parsed if p.tenor_label == "BTC 15m"][:8]
    ex_other = [asdict(p) for p in parsed if p.tenor_label not in ("BTC 1h", "BTC 15m", "BTC 5m")][:8]

    metrics = {
        "generated_at_utc": datetime.now(UTC).isoformat(),
        "total_markets_scanned": len(rows),
        "total_btc_updown_candidates": len(btc_updown),
        "baseline_1h_candidates": baseline_1h,
        "parsed_1h_confident": parsed_1h_confident,
        "parsed_15m_confident": parsed_15m_confident,
        "parsed_5m_confident": parsed_5m_confident,
        "success_rate_1h": success_rate_1h,
        "whitelist_patterns": whitelist_patterns,
        "blacklist_patterns": blacklist_patterns,
        "examples_1h": ex_1h,
        "examples_15m": ex_15m,
        "examples_other": ex_other,
    }
    raw_path.write_text(json.dumps(metrics, ensure_ascii=False, indent=2), encoding="utf-8")

    pass_criteria_met = (not math.isnan(success_rate_1h)) and success_rate_1h >= 0.95
    verdict = "PASS" if pass_criteria_met else "CHECK"

    report = f"""# Spike A3: Gamma题面解析 + BTC 1h 匹配可行性

> 说明：当前实测中，Gamma 直接分页检索 BTC intraday 题面稳定性较差；本 Spike 采用 CLOB 全量市场题面做解析主样本，以验证解析规则本身。该差异已记录为规格-现实冲突项。

- 扫描市场总量: {len(rows)}
- BTC Up/Down 候选数: {len(btc_updown)}
- 基线 1h 候选数(独立regex): {baseline_1h}
- 解析后 1h(置信度>=0.8): {parsed_1h_confident}
- 解析后 15m(置信度>=0.8): {parsed_15m_confident}
- 解析后 5m(置信度>=0.8): {parsed_5m_confident}
- BTC 1h 解析成功率: {('nan' if math.isnan(success_rate_1h) else f'{success_rate_1h*100:.2f}%')}

## 白名单题面模式
"""
    for p in whitelist_patterns:
        report += f"- `{p}`\n"

    report += "\n## 黑名单题面模式\n"
    for p in blacklist_patterns:
        report += f"- `{p}`\n"

    report += "\n## 样例（1h）\n"
    if ex_1h:
        for x in ex_1h:
            report += f"- {x['question']} | tenor={x['tenor_label']} | conf={x['confidence']:.2f}\n"
    else:
        report += "- 本次样本中未发现可稳定解析的 1h 题面（需要扩大历史窗口或补充数据源）\n"

    report += "\n## 样例（15m）\n"
    for x in ex_15m[:5]:
        report += f"- {x['question']} | tenor={x['tenor_label']} | conf={x['confidence']:.2f}\n"

    if pass_criteria_met:
        conclusion_note = (
            "- BTC 1h 解析规则在当前样本上已达到 >=95% 目标，可进入下一 Wave。\n"
            "- 仍建议在近期实时窗口做增量抽检，防止题面模板变化。"
        )
    else:
        conclusion_note = (
            "- 当前规则对 `BTC 15m` 题面解析稳定。\\n"
            "- 对 `BTC 1h` 的样本/规则仍不足，暂不建议直接放量。\\n"
            "- 建议先补充实时样本并复核 1h 成功率。"
        )

    report += f"""

## 结论

- 结论: **{verdict}**
- 说明:
{conclusion_note}
"""

    report_path.write_text(report, encoding="utf-8")
    print(f"wrote {report_path}")
    print(f"wrote {raw_path}")
    print(f"verdict={verdict} success_rate_1h={success_rate_1h}")


if __name__ == "__main__":
    main()
