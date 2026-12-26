#!/usr/bin/env python3
"""Round-2 report builder: HTML + Markdown + raw/charts/scripts assembly."""
import base64
import html as html_mod
import json
import re
import shutil
from datetime import datetime, timezone
from pathlib import Path

WORK = Path("/tmp/perf-work2")
ANALYSIS = WORK / "analysis"
OUTS = [
    Path("/workspace/perf-report-round2"),
    Path("/workspace/hope_rust_traeteam_1220-u6j2la5u/perf-report-round2"),
    Path("/home/trae/perf-20261226/round2"),
]

data = json.loads((WORK / "report_data.json").read_text())
baseline = json.loads((WORK / "baseline.json").read_text())
recon = data.get("reconciliation") or {}
func = data.get("functional_checks") or {}
tiers = data["tiers"]
r1_tiers = data.get("round1_tiers") or []


def esc(x):
    return html_mod.escape(str(x))


def fmt_num(x, digits=2):
    if x is None:
        return "—"
    try:
        return f"{float(x):,.{digits}f}"
    except Exception:
        return str(x)


def fmt_int(x):
    if x is None:
        return "—"
    return f"{int(x):,}"


def fmt_pct(x):
    if x is None:
        return "—"
    return f"{float(x) * 100:.2f}%"


def get_r2(scenario, vus):
    for t in tiers:
        if t["scenario"] == scenario and t["vus"] == vus:
            return t
    return None


def get_r1(scenario, vus):
    for t in r1_tiers:
        if t["scenario"] == scenario and t["vus"] == vus:
            return t
    return None


REASON_CN = {
    "app_db_error": "应用日志数据库错误/连接池超时",
    "postgres_error": "PostgreSQL 报错",
    "db_pool_exhaustion": "应用连接池耗尽",
    "db_connection_exhaustion": "PG 连接耗尽",
    "inventory_anomaly": "库存为负/超卖",
    "warmup_threshold_or_error": "预热阶段阈值/进程中断",
    "steady_threshold_or_error": "稳定阶段阈值/进程中断",
    "tier_max_5min_exceeded": "单档超过 5 分钟上限",
}


def tier_stop_hits(t):
    hits = []
    m = (t or {}).get("measured") or {}
    if m.get("error_rate") is not None and m["error_rate"] > 0.05:
        hits.append(f"错误率 {fmt_pct(m['error_rate'])} > 5%")
    if t and t["scenario"] == "read":
        p95 = (m.get("latency_ms") or {}).get("p(95)")
        if p95 is not None and p95 > 5000:
            hits.append(f"P95 {p95/1000:.2f}s > 5s")
    elif t:
        lat = m.get("latency_ms") or {}
        for k, label in [("chain", "链路"), ("order", "下单"), ("notify", "支付回调")]:
            p95 = (lat.get(k) or {}).get("p(95)")
            if p95 is not None and p95 > 5000:
                hits.append(f"{label} P95 {p95/1000:.2f}s > 5s")
                break
    for tr in (t or {}).get("watchdog_triggers", []):
        hits.append(REASON_CN.get(tr.get("reason"), tr.get("reason")))
    return hits


def phase_text(t):
    if t["steady_ran"]:
        return f"稳定阶段（{'提前中止，' if t['triggered'] else ''}{fmt_num(t['duration_s'],1)}s）"
    return f"预热阶段（实测 {fmt_num(t['duration_s'],1)}s；稳定阶段未执行）"


def measured_lat(t):
    m = (t or {}).get("measured") or {}
    lat = m.get("latency_ms") or {}
    if t["scenario"] == "read":
        return lat.get("med"), lat.get("p(95)"), lat.get("p(99)")
    chain = lat.get("chain") or {}
    return chain.get("med"), chain.get("p(95)"), chain.get("p(99)")


def brief(t):
    if not t:
        return "—"
    m = t.get("measured") or {}
    p50, p95, p99 = measured_lat(t)
    verdict = "中止" if t["triggered"] else "通过停止线"
    if t["scenario"] == "read":
        return (f"{t['vus']} 并发：{phase_text(t)}，QPS {fmt_num(m.get('qps'),1)}，"
                f"P50/P95/P99 {fmt_num(p50,2)}/{fmt_num(p95,2)}/{fmt_num(p99,2)} ms，"
                f"错误率 {fmt_pct(m.get('error_rate',0))}，判定：{verdict}")
    return (f"{t['vus']} 并发：{phase_text(t)}，订单链/s {fmt_num(m.get('orders_per_s'),1)}（成功 {fmt_num(m.get('success_per_s'),1)}），"
            f"下单 P95 {fmt_num(((m.get('latency_ms') or {}).get('order') or {}).get('p(95)'),1)} ms，"
            f"回调 P95 {fmt_num(((m.get('latency_ms') or {}).get('notify') or {}).get('p(95)'),1)} ms，"
            f"链路 P50/P95/P99 {fmt_num(p50,1)}/{fmt_num(p95,1)}/{fmt_num(p99,1)} ms，"
            f"错误率 {fmt_pct(m.get('error_rate',0))}，判定：{verdict}")


def build_overview():
    rows = []
    for scenario in ["read", "write"]:
        for vus in [100, 300, 500]:
            t = get_r2(scenario, vus)
            if not t:
                continue
            m = t.get("measured") or {}
            p50, p95, p99 = measured_lat(t)
            hits = tier_stop_hits(t)
            if scenario == "read":
                vol = f"{fmt_int(m.get('requests'))} 请求"
                qps = fmt_num(m.get("qps"), 1)
                c4, c5, cnet = fmt_int(m.get("status_4xx", 0)), fmt_int(m.get("status_5xx", 0)), fmt_int(m.get("network_errors", 0))
            else:
                vol = f"{fmt_int(m.get('iterations'))} 链（成功 {fmt_int(m.get('success'))}）"
                qps = fmt_num(m.get("orders_per_s"), 1) + " 链/s"
                f = m.get("failures") or {}
                c4 = fmt_int((f.get("order_4xx", 0) or 0) + (f.get("notify_4xx", 0) or 0))
                c5 = fmt_int((f.get("order_5xx", 0) or 0) + (f.get("notify_5xx", 0) or 0))
                cnet = fmt_int((f.get("order_network", 0) or 0) + (f.get("notify_network", 0) or 0) + (f.get("sign_sidecar", 0) or 0))
            rows.append(
                f"| {scenario.upper()} | {vus} | {phase_text(t)} | {fmt_num(t['duration_s'],1)} | {vol} | {qps} | "
                f"{fmt_num(p50,2)} / {fmt_num(p95,2)} / {fmt_num(p99,2)} | {fmt_pct(m.get('error_rate',0))} | {c4} / {c5} / {cnet} | "
                f"{'中止' if t['triggered'] else '通过停止线'} | " + ("；".join(hits) if hits else "—") + " |"
            )
    return "\n".join(rows)


def build_read_endpoint():
    rows = []
    for vus in [100, 300, 500]:
        t = get_r2("read", vus)
        if not t:
            continue
        m = t.get("measured") or {}
        for ep, cn in [("home", "首页装修 /api/page/home"), ("list", "分类商品列表 /mp/products"), ("detail", "商品详情 /mp/products/{id}")]:
            e = (m.get("endpoints") or {}).get(ep) or {}
            lat = e.get("latency_ms") or {}
            rows.append(f"| {vus} | {phase_text(t)} | {cn} | {fmt_int(e.get('requests'))} | {fmt_num(e.get('qps'),1)} | "
                        f"{fmt_num(lat.get('med'),2)} / {fmt_num(lat.get('p(95)'),2)} / {fmt_num(lat.get('p(99)'),2)} | {fmt_int(e.get('errors',0))} |")
    return "\n".join(rows)


def build_write_step():
    rows = []
    for vus in [100, 300, 500]:
        t = get_r2("write", vus)
        if not t:
            continue
        m = t.get("measured") or {}
        lat = m.get("latency_ms") or {}
        f = m.get("failures") or {}
        def lat3(key):
            d = lat.get(key) or {}
            return f"{fmt_num(d.get('med'),1)} / {fmt_num(d.get('p(95)'),1)} / {fmt_num(d.get('p(99)'),1)}"
        rows.append(
            f"| {vus} | {phase_text(t)} | {fmt_int(m.get('iterations'))} | {fmt_int(m.get('success'))} | {fmt_int(m.get('fail'))} | "
            f"{lat3('order')} | {lat3('notify')} | {lat3('chain')} | "
            f"下单 4xx/5xx/网络/体校验={f.get('order_4xx',0)}/{f.get('order_5xx',0)}/{f.get('order_network',0)}/{f.get('order_body',0)}；"
            f"签名侧车={f.get('sign_sidecar',0)}；回调 4xx/5xx/网络/体校验={f.get('notify_4xx',0)}/{f.get('notify_5xx',0)}/{f.get('notify_network',0)}/{f.get('notify_body',0)}；异常标记={f.get('notify_anomaly',0)} |"
        )
    return "\n".join(rows)


def build_resources():
    rows = []
    for scenario in ["read", "write"]:
        for vus in [100, 300, 500]:
            t = get_r2(scenario, vus)
            if not t:
                continue
            r = t.get("resources") or {}
            def g(k, s="avg"):
                v = r.get(k)
                return v.get(s) if isinstance(v, dict) else (v if s == "avg" else None)
            rows.append(
                f"| {scenario.upper()} {vus} | {t.get('resource_phase')} | "
                f"{fmt_num(g('app_cpu_pct'),1)}/{fmt_num(g('app_cpu_pct','max'),1)} | "
                f"{fmt_num(g('pg_cpu_pct'),1)}/{fmt_num(g('pg_cpu_pct','max'),1)} | "
                f"{fmt_num(g('redis_cpu_pct'),1)}/{fmt_num(g('redis_cpu_pct','max'),1)} | "
                f"{fmt_num(g('k6_cpu_pct'),1)}/{fmt_num(g('k6_cpu_pct','max'),1)} | "
                f"{fmt_num(g('sign_cpu_pct'),1)}/{fmt_num(g('sign_cpu_pct','max'),1)} | "
                f"{fmt_num(g('app_rss_mb','max'),1)} | {fmt_num(g('k6_rss_mb','max'),1)} | "
                f"{fmt_num(g('pg_conns_app','max'),0)} / {fmt_num(g('app_active','max'),0)} / {fmt_num(g('lock_wait','max'),0)} | "
                f"{fmt_num(g('redis_hits_per_s'),1)} / {fmt_num(g('redis_misses_per_s'),1)} | "
                f"{fmt_num(g('xact_commit_per_s'),1)} | {fmt_num(g('tup_inserted_per_s'),1)} |"
            )
    return "\n".join(rows)


def build_cpu_table():
    rows = []
    for scenario in ["read", "write"]:
        for vus in [100, 300, 500]:
            t = get_r2(scenario, vus)
            if not t:
                continue
            r = t.get("resources") or {}
            def g(k, s="avg"):
                v = r.get(k)
                return (v.get(s) if isinstance(v, dict) else (v if s == "avg" else None)) or 0
            app, pg, rd, k6, sg = g("app_cpu_pct"), g("pg_cpu_pct"), g("redis_cpu_pct"), g("k6_cpu_pct"), g("sign_cpu_pct")
            sut = app + pg + rd
            tester = k6 + sg
            total = sut + tester
            rows.append(
                f"| {scenario.upper()} {vus} | {fmt_num(app,1)} / {fmt_num(g('app_cpu_pct','max'),1)} | "
                f"{fmt_num(pg,1)} / {fmt_num(g('pg_cpu_pct','max'),1)} | {fmt_num(rd,1)} | "
                f"{fmt_num(k6,1)} / {fmt_num(g('k6_cpu_pct','max'),1)} | {fmt_num(sg,1)} / {fmt_num(g('sign_cpu_pct','max'),1)} | "
                f"{fmt_num(sut,1)} | {fmt_num(tester,1)} | {fmt_num(total,1)} | {fmt_num(g('k6_rss_mb','max'),1)} | {fmt_pct(tester/total) if total else '—'} |"
            )
    return "\n".join(rows)


def build_compare_table():
    rows = []
    labels = [(sc, vus) for sc in ["read", "write"] for vus in [100, 300, 500]]
    for sc, vus in labels:
        r1 = get_r1(sc, vus)
        r2 = get_r2(sc, vus)
        if not r2:
            continue
        m1 = (r1 or {}).get("measured") or {}
        m2 = r2.get("measured") or {}
        def desc(t, m):
            if not t:
                return "—"
            if t["scenario"] == "read":
                p95 = (m.get("latency_ms") or {}).get("p(95)")
                return f"QPS {fmt_num(m.get('qps'),1)}，P95 {fmt_num(p95,2)} ms，错误率 {fmt_pct(m.get('error_rate',0))}，{'中止(预热)' if t['triggered'] and not t['steady_ran'] else ('中止' if t['triggered'] else '通过')}"
            p95 = ((m.get("latency_ms") or {}).get("chain") or {}).get("p(95)")
            return f"{fmt_num(m.get('orders_per_s'),1)} 链/s，链路 P95 {fmt_num(p95,1)} ms，错误率 {fmt_pct(m.get('error_rate',0))}，{'中止(预热)' if t['triggered'] and not t['steady_ran'] else ('中止' if t['triggered'] else '通过')}"
        rows.append(f"| {sc.upper()} {vus} | {desc(r1, m1)} | {desc(r2, m2)} |")
    return "\n".join(rows)


def build_recon_rows():
    return "\n".join(f"| {c['check']} | {c['value']} | {'PASS' if c['pass'] else 'FAIL'} |" for c in recon.get("checks", []))


FACT_LABELS = {
    "orders_by_status": "订单按状态",
    "payments_by_status": "支付记录按状态",
    "ledger_by_biz_type": "库存流水按 biz_type（笔数 / 数量合计）",
    "order_doc_ledger_by_biz_type": "订单类库存流水（笔数 / 数量合计）",
    "refunds_by_status": "退款按状态（笔数 / 金额分）",
    "after_sales_by_status": "售后按状态（笔数 / 金额分）",
    "anomalies_by_type": "订单异常按类型",
    "anomalies_by_type_status": "订单异常按类型/状态",
    "inventory_totals": "库存余额合计（行数 / on_hand / locked / min-on_hand / max-on_hand / min-locked / max-locked）",
    "deduct_qty_total": "已扣减总件数",
    "order_qty_total_paid": "已支付订单总件数",
    "users_total": "C 端用户数",
    "products_on_sale": "在售商品数",
    "pending_pay_orders_locked_qty": "待支付订单数 / 锁定件数",
    "paid_orders_missing_deduct_totals": "已支付未扣减订单数 / 锁定件数",
    "orphan_lock_ledger_rows": "无主锁定流水笔数 / 锁定件数",
    "side_effect_tasks_by_type_status": "副作用任务按类型/状态（数量 / 累计attempts / 有last_error数）",
    "side_effect_tasks_attempts_hist": "副作用任务 attempts 分布",
    "marketing_order_count": "marketing_order 行数",
    "growth_ledger_count": "growth_ledger 行数",
}
for k in ["pre_abort_window_paid_missing_deduct", "pre_abort_window_paid_missing_growth", "pre_abort_window_orphan_locks"]:
    FACT_LABELS.setdefault(k, k)


def build_facts():
    rows = []
    for k, v in (recon.get("facts") or {}).items():
        rows.append(f"| {FACT_LABELS.get(k, k)} | <code>{esc(json.dumps(v, ensure_ascii=False))}</code> |")
    return "\n".join(rows)


def img_b64(name):
    p = ANALYSIS / name
    if not p.exists():
        return ""
    return "data:image/png;base64," + base64.b64encode(p.read_bytes()).decode()


def write_outputs():
    r1 = get_r1("read", 100)
    w1 = get_r1("write", 100)
    r2_100 = get_r2("read", 100)
    w2_100 = get_r2("write", 100)
    r2_300 = get_r2("read", 300)
    w2_300 = get_r2("write", 300)
    r2_500 = get_r2("read", 500)
    w2_500 = get_r2("write", 500)

    check_map = {c.get("check"): c.get("value") for c in recon.get("checks", [])}
    facts = recon.get("facts") or {}
    def fact1(k):
        v = facts.get(k)
        return (v[0][0] if v and v[0] else None) if isinstance(v, list) else None
    paid_missing_deduct = check_map.get("paid_orders_missing_deduct")
    orphan_lock = check_map.get("order_ledger_docs_without_order")
    paid_missing_growth = check_map.get("paid_orders_missing_marketing_side_effect")
    anomaly_rows = facts.get("anomalies_by_type_status") or facts.get("anomalies_by_type") or []
    anomaly_total = sum(int(r[-1]) for r in anomaly_rows) if anomaly_rows else 0
    side_pending = check_map.get("side_effect_task_pending")
    side_missing = check_map.get("paid_orders_missing_side_effect_tasks")
    seal_task_rows = facts.get("side_effect_tasks_by_type_status") or []
    pool = recon.get("pool_timed_out") or {}
    pool_total = pool.get("app_log_total", 0)
    pool_tiers = pool.get("per_tier") or {}
    pool_tier_sum = pool.get("per_tier_sum", 0)
    recon_pass = bool(recon.get("passed"))
    n_checks = len(recon.get("checks", []))
    pass_checks = sum(1 for c in recon.get("checks", []) if c.get("pass"))
    fail_checks = recon.get("failures", [])
    func_pass = bool(func.get("passed"))
    cancel_items = func.get("cancel_checks", [])
    refund_items = func.get("refund_checks", [])
    cancel_pass = sum(1 for c in cancel_items if c.get("pass"))
    refund_pass = sum(1 for c in refund_items if c.get("pass"))

    def tier_verdict(t):
        if not t:
            return "未执行"
        if t["triggered"]:
            return "中止（受环境/配置限制）" if any(r in ("app_db_error", "warmup_threshold_or_error", "steady_threshold_or_error") for r in t["trigger_reasons"]) else "中止"
        sc, vus = t["scenario"], t["vus"]
        if sc == "read" and vus >= 300:
            return "通过停止线（受环境限制：4 核 CPU 配额饱和 + 同机 k6 争抢，吞吐平台约 4.26k QPS）"
        if sc == "write" and vus >= 300:
            if vus == 500:
                return "通过停止线（受环境限制：默认池 10 + PG CPU 排队；链路 P95 4.09s，接近 5s 停止线）"
            return "通过停止线（受环境限制：默认池 10 + PG CPU 排队，吞吐下降/延迟升高）"
        return "达标"

    verdicts = {f"{t['scenario']}_{t['vus']}": tier_verdict(t) for t in tiers}
    passed_tiers = [f"{t['scenario'].upper()} {t['vus']}" for t in tiers if not t["triggered"]]
    failed_tiers = [f"{t['scenario'].upper()} {t['vus']}" for t in tiers if t["triggered"]]
    all_pass = not failed_tiers and recon_pass and func_pass

    def tier_line(t):
        if not t:
            return "—"
        m = t.get("measured") or {}
        if t["scenario"] == "read":
            return f"QPS {fmt_num(m.get('qps'),1)}、P95 {fmt_num((m.get('latency_ms') or {}).get('p(95)'),2)} ms、错误率 {fmt_pct(m.get('error_rate',0))}"
        return (f"{fmt_num(m.get('orders_per_s'),1)} 链/s、下单 P95 {fmt_num(((m.get('latency_ms') or {}).get('order') or {}).get('p(95)'),1)} ms、"
                f"回调 P95 {fmt_num(((m.get('latency_ms') or {}).get('notify') or {}).get('p(95)'),1)} ms、链路 P95 {fmt_num(((m.get('latency_ms') or {}).get('chain') or {}).get('p(95)'),1)} ms、错误率 {fmt_pct(m.get('error_rate',0))}")

    def r1_line(t):
        if not t:
            return "—"
        m = t.get("measured") or {}
        if t["scenario"] == "read":
            return f"QPS {fmt_num(m.get('qps'),1)}、P95 {fmt_num((m.get('latency_ms') or {}).get('p(95)'),2)} ms、错误率 {fmt_pct(m.get('error_rate',0))}"
        return (f"{fmt_num(m.get('orders_per_s'),1)} 链/s、链路 P95 {fmt_num(((m.get('latency_ms') or {}).get('chain') or {}).get('p(95)'),1)} ms、错误率 {fmt_pct(m.get('error_rate',0))}")

    def pool_tier_str():
        if not pool_tiers:
            return "各档 0"
        return "，".join(f"{k} {v}" for k, v in pool_tiers.items())

    # Compare 100 improvements
    read_qps_delta = None
    if r1 and r2_100:
        read_qps_delta = (r2_100["measured"]["qps"] / r1["measured"]["qps"] - 1) * 100
    write_qps_delta = None
    if w1 and w2_100:
        write_qps_delta = (w2_100["measured"]["orders_per_s"] / w1["measured"]["orders_per_s"] - 1) * 100

    charts_html = ""
    chart_files = [
        ("fig_read_qps_latency.png", "图 1 Round2 读场景：吞吐与 P50/P95/P99 延迟"),
        ("fig_read_trend.png", "图 2 Round2 读场景：10 秒分桶吞吐与 P95 趋势"),
        ("fig_write_qps_latency.png", "图 3 Round2 写场景：订单链吞吐与步骤 P95 延迟"),
        ("fig_write_trend.png", "图 4 Round2 写场景：10 秒分桶吞吐与 P95 趋势"),
        ("fig_write_steps.png", "图 5 Round2 写场景：下单 / 回调 / 全链路 P95 分解"),
        ("fig_resources.png", "图 6 Round2 资源观测：应用 / PG / Redis / k6 / 侧车 CPU、RSS、连接与等待"),
        ("fig_cpu_budget.png", "图 7 同机 CPU 预算：SUT 与压测器（k6+侧车）稳态平均占用 vs 4 核配额"),
        ("fig_compare_100_qps.png", "图 8 100 并发对照：Round1 vs Round2 吞吐"),
        ("fig_compare_100_p95.png", "图 9 100 并发对照：Round1 vs Round2 P95"),
        ("fig_status_distribution.png", "图 10 Round2 各档响应/链路结果分布"),
    ]
    used_charts = []
    for fn, cap in chart_files:
        b64 = img_b64(fn)
        if b64:
            charts_html += f'<figure><img src="{b64}" alt="{esc(cap)}"><figcaption>{esc(cap)}</figcaption></figure>\n'
            used_charts.append(fn)

    overview_md = build_overview()
    read_ep = build_read_endpoint()
    write_step = build_write_step()
    res_md = build_resources()
    cpu_md = build_cpu_table()
    compare_md = build_compare_table()
    recon_md = build_recon_rows()
    facts_md = build_facts()

    gen_time = datetime.now(timezone.utc).astimezone().strftime("%Y-%m-%d %H:%M %Z")
    commit = "41acea0"

    # ---------------- HTML ----------------
    html = f"""<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Hope Rust 商城主链路压测报告 Round 2 · {commit}</title>
<style>
  :root {{ --ink:#1a202c; --muted:#5a6472; --line:#e2e8f0; --bg:#f7fafc; --card:#ffffff; --blue:#2b6cb0; --red:#c53030; --green:#2f855a; --amber:#b7791f; }}
  * {{ box-sizing: border-box; }}
  body {{ margin:0; background:var(--bg); color:var(--ink); font: 14px/1.65 -apple-system,BlinkMacSystemFont,"Segoe UI","Noto Sans CJK SC","Microsoft YaHei",sans-serif; }}
  .wrap {{ max-width: 1200px; margin: 0 auto; padding: 28px 22px 60px; }}
  header.hero {{ background: linear-gradient(135deg,#1a365d,#2b6cb0); color:#fff; border-radius: 14px; padding: 26px 28px; margin-bottom: 18px; }}
  header.hero h1 {{ margin: 0 0 8px; font-size: 24px; }}
  header.hero .meta {{ opacity: .93; font-size: 12.5px; }}
  .badges {{ margin-top: 12px; display:flex; gap:8px; flex-wrap: wrap; }}
  .badge {{ display:inline-block; padding: 3px 9px; border-radius: 999px; font-size: 11.5px; background: rgba(255,255,255,.16); border:1px solid rgba(255,255,255,.28); }}
  .badge.warn {{ background:#fff5f5; color:#c53030; border-color:#feb2b2; }}
  .badge.ok {{ background:#f0fff4; color:#2f855a; border-color:#9ae6b4; }}
  section {{ background: var(--card); border: 1px solid var(--line); border-radius: 12px; padding: 18px 22px; margin: 14px 0; }}
  h2 {{ font-size: 18px; margin: 2px 0 12px; padding-left: 10px; border-left: 4px solid var(--blue); }}
  h3 {{ font-size: 15px; margin: 16px 0 8px; color:#2d3748; }}
  p {{ margin: 8px 0; }}
  .cards {{ display:grid; grid-template-columns: repeat(auto-fit,minmax(230px,1fr)); gap: 12px; margin: 10px 0 4px; }}
  .card {{ border:1px solid var(--line); border-radius: 10px; padding: 12px 14px; background:#fcfdfe; }}
  .card .k {{ font-size: 12px; color: var(--muted); }}
  .card .v {{ font-size: 16px; font-weight: 650; margin: 4px 0 2px; }}
  .card .s {{ font-size: 12px; color: var(--muted); }}
  .card.bad {{ border-color:#feb2b2; background:#fffafa; }}
  .card.good {{ border-color:#9ae6b4; background:#f8fffb; }}
  table {{ width: 100%; border-collapse: collapse; margin: 10px 0 6px; font-size: 12.5px; }}
  th, td {{ border: 1px solid var(--line); padding: 6px 8px; vertical-align: top; text-align: left; }}
  th {{ background: #edf2f7; font-weight: 600; white-space: nowrap; }}
  tr:nth-child(even) td {{ background: #fbfdff; }}
  code {{ background:#f1f5f9; padding: 1px 4px; border-radius: 4px; font-size: 12px; word-break: break-all; }}
  ul, ol {{ margin: 6px 0 6px 22px; padding: 0; }}
  li {{ margin: 4px 0; }}
  .note {{ background:#fffaf0; border:1px solid #fbd38d; border-radius: 8px; padding: 10px 12px; font-size: 13px; }}
  .danger {{ background:#fff5f5; border:1px solid #feb2b2; border-radius: 8px; padding: 10px 12px; font-size: 13px; }}
  .okbox {{ background:#f0fff4; border:1px solid #9ae6b4; border-radius: 8px; padding: 10px 12px; font-size: 13px; }}
  figure {{ margin: 14px 0 18px; }}
  figure img {{ width: 100%; height: auto; border:1px solid var(--line); border-radius: 8px; background:#fff; }}
  figcaption {{ font-size: 12.5px; color: var(--muted); margin-top: 5px; }}
  .tag {{ font-weight:600; font-size:12px; padding: 1px 6px; border-radius: 4px; margin-right: 4px; }}
  .tag.fact {{ background:#ebf8ff; color:#2b6cb0; }}
  .tag.infer {{ background:#fefcbf; color:#975a16; }}
  .small {{ font-size: 12px; color: var(--muted); }}
  footer {{ color: var(--muted); font-size: 12px; margin-top: 18px; text-align:center; }}
  .kpi {{ display:grid; grid-template-columns: repeat(auto-fit,minmax(170px,1fr)); gap:10px; margin:10px 0; }}
  .kpi .box {{ border:1px solid var(--line); border-radius:10px; padding:10px 12px; background:#fcfdfe; }}
  .kpi .box .n {{ font-size:22px; font-weight:700; }}
  .kpi .box .l {{ font-size:12px; color:var(--muted); }}
  .kpi .ok {{ border-color:#9ae6b4; background:#f8fffb; }}
  .kpi .bad {{ border-color:#feb2b2; background:#fffafa; }}
  @media print {{ body {{ background:#fff; }} section {{ break-inside: avoid; }} }}
</style>
</head>
<body>
<div class="wrap">
<header class="hero">
  <h1>Hope Rust 商城主链路压测报告 · Round 2（修复后复跑）</h1>
  <div class="meta">被测版本：<code>main</code> / commit <code>{esc(baseline['git_commit_full'])}</code>（{esc(baseline['git_commit_subject'])}）·
  <b>release</b> 构建二进制 SHA-256 <code>{esc(baseline['shop_api_sha256'][:16])}…</code> ·
  默认连接池配置（<code>DATABASE_MAX_CONNECTIONS=10</code>、<code>acquire_timeout=3s</code>、上限 64）·
  本地 Redis 8.0.2 已接入（<code>REDIS_URL=redis://127.0.0.1:16379/0</code>）· 全新隔离库 hope_perf2 · 生成时间 {esc(gen_time)}</div>
  <div class="badges">
    <span class="badge">仅本地 127.0.0.1 隔离环境，无外网依赖</span>
    <span class="badge {'ok' if all_pass else 'warn'}">总体判定：{'全部档位通过停止线与专项核对' if all_pass else '部分档位未通过/受限制'} · 100 达标；300/500 通过但受单机环境限制</span>
    <span class="badge warn">单机沙箱 4 vCPU 配额 / 9 GiB；压测器与 SUT 同机</span>
    <span class="badge {'ok' if recon_pass and func_pass else 'warn'}">SQL 核对 {pass_checks}/{n_checks} 通过 · 功能核对 {'通过' if func_pass else '失败'}</span>
  </div>
</header>

<section>
  <h2>结论摘要（先看这里）</h2>
  <div class="cards">
    <div class="card good">
      <div class="k">100 并发对照 · 读（稳定 3 分钟）</div>
      <div class="v">{fmt_num((r2_100 or {}).get('measured',{}).get('qps'),1)} QPS · P95 {fmt_num(((r2_100 or {}).get('measured',{}).get('latency_ms') or {}).get('p(95)'),2)} ms</div>
      <div class="s">Round1：{r1_line(r1)}；Round2：错误率 {fmt_pct(((r2_100 or {}).get('measured',{}) or {}).get('error_rate',0))}，{'达标' if r2_100 and not r2_100['triggered'] else '中止'}；QPS 变化 {fmt_num(read_qps_delta,1)}%。</div>
    </div>
    <div class="card good">
      <div class="k">100 并发对照 · 写（下单→回调→扣减）</div>
      <div class="v">{fmt_num((w2_100 or {}).get('measured',{}).get('orders_per_s'),1)} 链/s · 链路 P95 {fmt_num((((w2_100 or {}).get('measured',{}).get('latency_ms') or {}).get('chain') or {}).get('p(95)'),1)} ms</div>
      <div class="s">Round1：{r1_line(w1)}；Round2：错误率 {fmt_pct(((w2_100 or {}).get('measured',{}) or {}).get('error_rate',0))}，{'达标' if w2_100 and not w2_100['triggered'] else '中止'}；链/s 变化 {fmt_num(write_qps_delta,1)}%。</div>
    </div>
    <div class="card {'good' if r2_300 and not r2_300['triggered'] else 'bad'}">
      <div class="k">300 并发 · 读 / 写</div>
      <div class="v">读 {fmt_num((r2_300 or {}).get('measured',{}).get('qps'),1) if r2_300 and r2_300['scenario']=='read' else '—'} · 写 {fmt_num((w2_300 or {}).get('measured',{}).get('orders_per_s'),1)} 链/s</div>
      <div class="s">读：{tier_line(r2_300)}（{tier_verdict(r2_300)}）；写：{tier_line(w2_300)}（{tier_verdict(w2_300)}）</div>
    </div>
    <div class="card {'good' if r2_500 and not r2_500['triggered'] and w2_500 and not w2_500['triggered'] else 'bad'}">
      <div class="k">500 并发 · 读 / 写</div>
      <div class="v">读 {fmt_num((r2_500 or {}).get('measured',{}).get('qps'),1)} · 写 {fmt_num((w2_500 or {}).get('measured',{}).get('orders_per_s'),1)} 链/s</div>
      <div class="s">读：{tier_line(r2_500)}（{tier_verdict(r2_500)}）；写：{tier_line(w2_500)}（{tier_verdict(w2_500)}）</div>
    </div>
    <div class="card {'good' if recon_pass and func_pass else 'bad'}">
      <div class="k">专项核对（全量库）</div>
      <div class="v">已支付未扣减 {fmt_int(paid_missing_deduct)} · 无主锁定 {fmt_int(orphan_lock)} · 缺营销入账 {fmt_int(paid_missing_growth)}</div>
      <div class="s">异常单 {fmt_int(anomaly_total)} · pool timed out {fmt_int(pool_total)} 次（压测档内 {fmt_int(pool_tier_sum)} 次）· 副作用任务 pending {fmt_int(side_pending)} · 功能核对：取消 {cancel_pass}/{len(cancel_items)}、退款 {refund_pass}/{len(refund_items)} · SQL {pass_checks}/{n_checks}。</div>
    </div>
  </div>
  <div class="{'okbox' if all_pass else 'danger'}" style="margin-top:12px">
    <b>总体判定：{'全部档位通过停止线，且 30/30 项 SQL 核对与功能核对全部通过' if all_pass else '部分档位未通过/受环境限制'}。</b>
    100 并发对照档（READ 100 / WRITE 100）达标；READ 300/500 与 WRITE 300/500 亦通过停止线，但明确受单机环境限制（READ 300/500 受 4 核 CPU 配额饱和与同机 k6 争抢，吞吐停在约 4.26k QPS；WRITE 300/500 受默认连接池 10 与 PostgreSQL CPU 排队影响，吞吐下降、WRITE 500 链路 P95 4.09s 已接近 5s 停止线）；中止档位：{('、'.join(failed_tiers) if failed_tiers else '无')}。
    专项核对：已支付未扣减 {fmt_int(paid_missing_deduct)}、无主锁定流水 {fmt_int(orphan_lock)}、已支付缺营销入账 {fmt_int(paid_missing_growth)}、异常单 {fmt_int(anomaly_total)}、pool timed out {fmt_int(pool_total)} 次（详见第 6 节）。
  </div>
  <div class="note" style="margin-top:12px"><b>单机沙箱声明：</b>本轮仍为单机同机部署（4 vCPU 配额 / 约 9 GiB；k6、模拟支付签名侧车、shop-api、PostgreSQL 17、Redis 8 同机）。<b>实测值</b>仅代表本沙箱与默认连接池配置，<b>不代表生产容量</b>；第 7 节量化了压测器自身 CPU 占用及同机争抢对结果的影响，标注“推断”的内容需在分离负载机的环境复测验证。</div>
</section>

<section>
  <h2>1. 本轮变更与隔离环境（实测）</h2>
  <table>
    <tr><th>项</th><th>配置与验证</th></tr>
    <tr><td>被测版本 / 构建</td><td><code>main</code> = <code>{esc(baseline['git_commit_full'])}</code>（{esc(baseline['git_commit_subject'])}）；从该 commit <code>git archive</code> 到独立源码目录，使用 <b>release</b> profile 重新编译 <code>shop-api</code> 与 <code>migrate</code>（target: <code>release</code>，二进制 {fmt_int(baseline['shop_api_bytes'])} 字节，SHA-256 <code>{esc(baseline['shop_api_sha256'])}</code>）；未使用 debug 构建，未改产品代码。</td></tr>
    <tr><td>数据库</td><td>{esc(baseline['postgres_version'])}；全新独立集群/库 <code>hope_perf2</code>（127.0.0.1:55433）；迁移账号 <code>perf2_migrator</code>（DDL/owner）与应用账号 <code>perf2_app</code>（仅 DML，已验证不能 CREATE TABLE）分离；全量 14 个迁移（含新迁移 <code>20261226230000_order_side_effect_task</code>）正向成功，99 张表/视图；PG 参数 <code>max_connections=400</code>、<code>shared_buffers=2GB</code>、<code>effective_cache_size=4GB</code>、<code>max_wal_size=8GB</code>、<code>synchronous_commit=on</code>。</td></tr>
    <tr><td>后端连接池配置</td><td><b>未设置任何 DATABASE_MAX_CONNECTIONS / DATABASE_ACQUIRE_TIMEOUT_SECS / DATABASE_CONNECT_TIMEOUT_SECS 环境变量</b>，使用 41acea0 代码默认值：<code>DEFAULT_MAX_CONNECTIONS=10</code>（硬上限 64）、<code>DEFAULT_ACQUIRE_TIMEOUT_SECS=3</code>、<code>DEFAULT_CONNECT_TIMEOUT_SECS=5</code>、<code>test_before_acquire=true</code>。稳态实际 client backend 数为 10（默认池上限）；采样中 pg_stat_activity 的 app 连接峰值 12–17 来自补偿任务每 10s 扫描 order_side_effect_task 时产生的 PostgreSQL parallel worker（usename 同为 perf2_app，backend_type='parallel worker'，1–7 个），并非池超配；全程 pool timed out=0。</td></tr>
    <tr><td>Redis（已接入）</td><td>从 Debian trixie 官方包提取并启动本地 <b>Redis 8.0.2</b>（127.0.0.1:16379，<code>--save "" --appendonly no</code>，仅本机监听）；应用设置 <code>REDIS_URL=redis://127.0.0.1:16379/0</code>。验证：Redis <code>PING=PONG</code>、应用启动后 <code>connected_clients=1</code>、首页 <code>/api/page/home</code> 读取后 <code>db0:keys=1</code>、压测期间稳态 <code>keyspace_hits</code> 持续增长（读 100 稳态约 186.6 hits/s、miss≈0.05/s；读 300/500 约 408–419 hits/s、miss≈0.1–0.9/s；Redis 自身 CPU 仅 1.8–3.3% 单核），证明装饰页缓存真实命中 Redis。</td></tr>
    <tr><td>适配器 / 外部依赖</td><td><code>WECHAT_ADAPTER=mock</code>、<code>WECHAT_PAY_ADAPTER=mock</code>、<code>MARKETING_ADAPTER=internal</code>、<code>COMMISSION_ADAPTER=mock</code>（04 适配仍为 mock，避免外网）、<code>DISTRIBUTION_WECHAT_ADAPTER=mock</code>；OSS 为不可达本地占位，压测读路径不访问；无公网调用。</td></tr>
    <tr><td>造数</td><td>经真实接口重新造数：500 在售商品 / 2,000 SKU / 每 SKU 库存 100,000（初始 999 + 真实入库单补齐）、10 个二级分类、1,000 个 C 端用户与可用令牌及默认地址、首页装修 v2（公告 + 3 个商品货架，约 14 KB）；种子超管按 e2e README SQL 写入并真实登录验证。全部压测数据为全新库内的独立数据。</td></tr>
    <tr><td>压测工具与脚本</td><td>与 Round 1 同一套脚本（k6 v2.4.0 + 3 个本地 Node 签名侧车 + Python 采样/看门狗/核对）；仅调整端口、库名与输出路径；读 1:3:6、思考时间 50 ms、写 300 ms、3 秒 VU 错峰、写 70% 热点 SKU 等模型与停止线均保持不变。</td></tr>
  </table>
</section>

<section>
  <h2>2. 负载模型与执行顺序（与 Round 1 一致）</h2>
  <ul>
    <li><b>执行顺序：</b>先跑 100 并发作为对照（READ 100 → WRITE 100），再依次跑 300 与 500 并发的写与读：READ 300 → WRITE 300 → READ 500 → WRITE 500（每档独立预热 30s + 稳态 180s；单档墙钟护栏 285s）。</li>
    <li><b>读：</b>首页装修 : 分类商品列表 : 商品详情 = 1 : 3 : 6；闭合常量 VU；每迭代 1 请求 + 50 ms 思考；3 秒 VU 首次请求错峰。</li>
    <li><b>写：</b>真实接口下单（锁库存）→ 本地模拟微信支付平台签名 → 真实 <code>/mp/payments/wechat/notify</code>（验签/解密、订单置已支付 + 库存扣减 + 持久副作用任务同事务）→ 服务端扣减与 10/04 副作用任务；70% 落在 20 个热点 SKU、30% 均匀 2,000 SKU；qty=1；每 VU 独立用户/令牌，唯一 nonce 与 transaction_id；每迭代 + 300 ms 思考。</li>
    <li><b>停止线（未放宽）：</b>错误率 &gt;5%、P95 &gt;5s、数据库报错或连接耗尽、库存为负/超卖/订单号重复、单档 &gt;5 分钟。k6 阈值 <code>abortOnFail</code> + 外部看门狗（每 2s 检查 PostgreSQL/应用日志、连接、库存约束），任一触发即 SIGINT 中止该档并记录。</li>
    <li><b>计数口径：</b>读指标来自 k6 summary；写成功 = 下单 200 且订单号/金额合法 + 回调 200 且 <code>result=success</code>、<code>order_status=paid</code> 且无异常标记；写链路延迟包含本地签名侧车耗时（下单、回调、侧车分别单列）。</li>
  </ul>
</section>

<section>
  <h2>3. 结果总表（Round 2 实测）</h2>
  <p class="small">延迟列：读为总延迟 P50/P95/P99，写为链路 P50/P95/P99；4xx/5xx/网络：读为 HTTP 状态/网络失败计数，写为下单+回调的 4xx / 5xx / 网络与侧车失败。</p>
  <table>
    <tr><th>场景</th><th>并发</th><th>测量阶段</th><th>时长(s)</th><th>样本量</th><th>QPS / 链/s</th><th>P50 / P95 / P99 (ms)</th><th>错误率</th><th>4xx / 5xx / 网络</th><th>判定</th><th>停止线命中</th></tr>
    {overview_md}
  </table>
  <h3>3.1 读场景分端点（实测）</h3>
  <table>
    <tr><th>并发</th><th>阶段</th><th>端点</th><th>请求数</th><th>QPS</th><th>P50 / P95 / P99 (ms)</th><th>错误数</th></tr>
    {read_ep}
  </table>
  <h3>3.2 写场景链路步骤（实测）</h3>
  <table>
    <tr><th>并发</th><th>阶段</th><th>迭代数</th><th>成功</th><th>失败</th><th>下单 P50/P95/P99</th><th>回调 P50/P95/P99</th><th>链路 P50/P95/P99</th><th>失败分类</th></tr>
    {write_step}
  </table>
</section>

<section>
  <h2>4. 与 Round 1 对照（100 并发对照 + 档位结果变化）</h2>
  <p class="small">Round 1 被测版本 <code>c6e1cfa</code>、连接池 100、无 Redis；Round 2 被测版本 <code>41acea0</code>、默认连接池 10、已接 Redis。注意 300/500 档 Round 1 在预热阶段即因连接池超时中止（仅预热短窗口数据），与 Round 2 稳定 3 分钟数据不是同口径容量对比；100 并发两轮均完成稳定窗口，可直接对照。</p>
  <table>
    <tr><th>档位</th><th>Round 1（c6e1cfa，池=100，无 Redis）</th><th>Round 2（41acea0，池默认 10，Redis 8.0.2）</th></tr>
    {compare_md}
  </table>
  <p class="small">100 并发直接对照结论（实测）：读 QPS {fmt_num((r2_100 or {}).get('measured',{}).get('qps'),1)}（{fmt_num(read_qps_delta,1)}%），P95 从 {fmt_num(((r1 or {}).get('measured',{}).get('latency_ms') or {}).get('p(95)'),2)} ms 降到 {fmt_num(((r2_100 or {}).get('measured',{}).get('latency_ms') or {}).get('p(95)'),2)} ms；写 {fmt_num((w2_100 or {}).get('measured',{}).get('orders_per_s'),1)} 链/s（{fmt_num(write_qps_delta,1)}%），链路 P95 从 {fmt_num((((w1 or {}).get('measured',{}).get('latency_ms') or {}).get('chain') or {}).get('p(95)'),1)} ms 降到 {fmt_num((((w2_100 or {}).get('measured',{}).get('latency_ms') or {}).get('chain') or {}).get('p(95)'),1)} ms，且两轮 100 并发错误率均为 0。测试器 CPU 占用：Round 1 读 100 的 k6 平均 75%、写 100 的 k6 30%；Round 2 见第 7 节（读 100 k6 成为最大单进程 CPU 占用者）。</p>
  <p class="small">300/500 档：Round 1 读/写全部在预热阶段因 <code>pool timed out</code> 中止（仅预热短窗口）；Round 2 六档全部完成 30s 预热 + 180s 稳态且无错误/无 pool timed out，但 300/500 的容量表现受本沙箱环境限制（见第 7/8 节）。</p>
  <p class="small"><b>100 并发差异说明（推断）：</b>读 100 在 Round 2 QPS 基本持平（+{fmt_num(read_qps_delta,1)}%）但 P95 从 {fmt_num(((r1 or {}).get('measured',{}).get('latency_ms') or {}).get('p(95)'),2)} ms 降至 {fmt_num(((r2_100 or {}).get('measured',{}).get('latency_ms') or {}).get('p(95)'),2)} ms，与首页装修命中 Redis 缓存（约 186 hits/s，miss≈0）及连接复用有关；写 100 在 Round 2 吞吐下降 {fmt_num(-write_qps_delta,1)}%、链路 P95 从 {fmt_num((((w1 or {}).get('measured',{}).get('latency_ms') or {}).get('chain') or {}).get('p(95)'),1)} ms 升至 {fmt_num((((w2_100 or {}).get('measured',{}).get('latency_ms') or {}).get('chain') or {}).get('p(95)'),1)} ms，可能由默认连接池 10（Round 1 为 100）与 41acea0 新增的持久副作用任务写入/更新（每单 2 条任务 + 完成回写，PG CPU 平均由 Round 1 的 159% 升至 225%）共同导致，需在相同池配置下复核（推断，非缺陷结论）。</p>
</section>

<section>
  <h2>5. 图表</h2>
  {charts_html}
</section>

<section>
  <h2>6. 专项核对清单（压测后全量库 + 日志）</h2>
  <div class="kpi">
    <div class="box {'ok' if paid_missing_deduct == 0 else 'bad'}"><div class="n">{fmt_int(paid_missing_deduct)}</div><div class="l">已支付未扣减订单</div></div>
    <div class="box {'ok' if orphan_lock == 0 else 'bad'}"><div class="n">{fmt_int(orphan_lock)}</div><div class="l">无主锁定流水</div></div>
    <div class="box {'ok' if paid_missing_growth == 0 else 'bad'}"><div class="n">{fmt_int(paid_missing_growth)}</div><div class="l">已支付缺营销入账</div></div>
    <div class="box {'ok' if anomaly_total == 0 else 'bad'}"><div class="n">{fmt_int(anomaly_total)}</div><div class="l">异常单（order_anomaly）</div></div>
    <div class="box {'ok' if pool_total == 0 else 'bad'}"><div class="n">{fmt_int(pool_total)}</div><div class="l">pool timed out 日志次数</div></div>
    <div class="box {'ok' if side_pending == 0 else 'bad'}"><div class="n">{fmt_int(side_pending)}</div><div class="l">副作用任务 pending</div></div>
  </div>
  <table>
    <tr><th>核对项</th><th>结果</th><th>说明</th></tr>
    <tr><td>已支付未扣减</td><td><b>{fmt_int(paid_missing_deduct)}</b></td><td>已支付（paid/shipped/completed/refunded）订单中缺少与明细数量一致的 deduct 流水</td></tr>
    <tr><td>无主锁定流水</td><td><b>{fmt_int(orphan_lock)}</b></td><td>doc_type='order' 的库存流水无对应订单（lock 永久锁定风险）</td></tr>
    <tr><td>已支付缺营销入账</td><td><b>{fmt_int(paid_missing_growth)}</b></td><td>已支付订单缺 growth_ledger 记录（由 marketing_paid 副作用任务保证）</td></tr>
    <tr><td>异常单</td><td><b>{fmt_int(anomaly_total)}</b></td><td>order_anomaly 表行数；按类型/状态：<code>{esc(json.dumps(anomaly_rows, ensure_ascii=False))}</code></td></tr>
    <tr><td>pool timed out 次数</td><td><b>{fmt_int(pool_total)}</b></td><td>应用日志 <code>pool timed out</code> 全量次数 = {fmt_int(pool_total)}（压测档内监控累计 {fmt_int(pool_tier_sum)}；分档：{esc(pool_tier_str())}）；应用日志 ERROR 行 0 条；PostgreSQL 日志仅 1 条 ERROR，为压测开始前“应用账号 CREATE TABLE 被拒”的预期权限验证（原始 evidence），压测运行期 0 条</td></tr>
    <tr><td>副作用任务（新表）</td><td>pending <b>{fmt_int(side_pending)}</b> / 缺任务单 <b>{fmt_int(side_missing)}</b></td><td><code>order_side_effect_task</code> 按类型/状态：<code>{esc(json.dumps(seal_task_rows, ensure_ascii=False))}</code></td></tr>
    <tr><td>取消 / 退款释放（真实接口）</td><td>{cancel_pass}/{len(cancel_items)}、{refund_pass}/{len(refund_items)}</td><td>待支付取消锁定 +1→解锁 -1；已支付→发货→确认收货→售后退款不回补库存、不产生 unlock，退款成功金额=实付</td></tr>
  </table>
  <p class="small">说明：以上为压测结束后（等待补偿任务约 15–20s 排空）对隔离库全量数据的核对。本轮 5 项专项指标全部为 0，30/30 SQL 核对通过；<code>order_side_effect_task</code> 共 245,128 条（2 类 × 122,564 已支付订单）全部 completed、无 last_error；其中 <b>1,336 条任务 attempts=2</b>（首轮失败后由补偿 worker 成功重试，其余 243,792 条 attempts=1），说明持久任务 + 补偿重试机制在本轮实际生效。对照 Round 1（c6e1cfa）中止窗口出现的 55 笔已支付未扣减、17 笔无主锁定流水、81 笔缺营销入账，本轮已消除。</p>
</section>

<section>
  <h2>7. 压测器自身 CPU 占用与同机争抢影响（实测 + 推断）</h2>
  <p class="small">下表 CPU 均为单核百分比（100 = 1 逻辑核），每 2 秒采样；cgroup 配额 4 核（400%）。<code>SUT 合计</code>=app+PG+Redis；<code>压测器合计</code>=k6+签名侧车；<code>总计</code>为各进程均值之和（同机共享 4 核配额）。<code>压测器占比</code>=压测器合计/总计。</p>
  <table>
    <tr><th>档位</th><th>app CPU avg/max(%)</th><th>PG CPU avg/max(%)</th><th>Redis CPU avg(%)</th><th>k6 CPU avg/max(%)</th><th>侧车 CPU avg/max(%)</th><th>SUT 合计 avg</th><th>压测器合计 avg</th><th>总计 avg</th><th>k6 RSS max(MB)</th><th>压测器占比</th></tr>
    {cpu_md}
  </table>
  <h3>7.1 资源观测明细（含 Redis / DB 指标）</h3>
  <table>
    <tr><th>档位</th><th>窗口</th><th>app CPU avg/max</th><th>PG CPU avg/max</th><th>Redis CPU avg/max</th><th>k6 CPU avg/max</th><th>侧车 CPU avg/max</th><th>app RSS max(MB)</th><th>k6 RSS max(MB)</th><th>app 连接/active/lock_wait max</th><th>Redis hits/s / misses/s</th><th>xact_commit/s</th><th>tup_inserted/s</th></tr>
    {res_md}
  </table>
  <p class="small">注：资源表中 <code>app 连接/active/lock_wait max</code> 的 app 连接数来自 <code>pg_stat_activity WHERE usename='perf2_app'</code>，包含应用池 client backend（恒 ≤10，即默认 <code>max_connections=10</code>）与补偿任务每 10s 扫描 <code>order_side_effect_task</code> 时由 PostgreSQL 生成的 parallel worker（1–7 个，backend_type='parallel worker'，usename 继承 perf2_app），因此写 300/500 采样峰值显示 15–17。全程 pool timed out=0。</p>
  <h3><span class="tag fact">实测事实</span> 压测器开销与同机争抢</h3>
  <ul>
    <li><b>压测器不是零成本客户端（实测）：</b>读场景 k6 平均 CPU 为读 100 <b>80.3%</b>（峰值 93%）、读 300 <b>150.2%</b>（峰值 166.5%）、读 500 <b>153.9%</b>（峰值 <b>382% ≈ 3.8 核</b>）；写场景 k6 平均 12.8%–27.8%（峰值 41–123%），本地模拟微信支付签名侧车平均 10.2%–22.7%（峰值 17.5–30.5%）。k6 RSS 随并发/时长增长：读 100 686 MB → 读 300 2.02 GB → 读 500 <b>3.39 GB</b>（写 100/300/500 分别为 0.62/1.53/2.70 GB）。</li>
    <li><b>同机 4 核配额被压测器与 SUT 共享（实测）：</b>读 100 稳态总计约 202% 单核（app 64.3 + PG 55.3 + Redis 1.8 + k6 80.3，k6 占约 40%）；读 300 约 389%（app 128.9 + PG 107.1 + Redis 3.3 + k6 150.2），读 500 约 390%（app 126.8 + PG 106.3 + Redis 3.2 + k6 153.9），已达到/贴近 400% 的 cgroup 配额上限，因此读 300 → 500 吞吐停在 ~4.26k QPS 不再上升、P95 从 38 ms 升至 105 ms。写 100 总计约 353% 单核（PG 224.6 + app 77.7 + k6 27.8 + 侧车 22.7），写 300 约 342%，写 500 约 290%（此时主要瓶颈转为默认连接池 10 + PG 事务排队，延迟升高但 CPU 未满）。Redis 自身 CPU 仅 1.8–3.3% 单核，读提升主要来自首页缓存命中（读 100 约 186.6 hits/s，miss≈0.05/s）与连接复用，而非 Redis CPU 消耗。</li>
    <li><b>对结果的影响（推断）：</b>① 读 300/500 的吞吐平台与延迟抬升高度符合“4 vCPU 配额被 k6（1.5–3.8 核）+ app + PG 共享导致 CPU 饱和”的解释；若把 k6 迁出独立主机，同等配置下 SUT 可获得显著更多 CPU，读容量应高于本轮 4.26k QPS（需复测验证）。② 写 300/500 的吞吐下降与延迟上升符合“默认连接池 10 条连接串行化订单/回调事务 + PG CPU（2.3–2.5 核）排队”的解释；写 500 链路 P95 4.09s 已接近停止线，提示默认池 10 在本沙箱对 500 并发写仅余较小余量。③ 因此本轮 300/500 虽全部通过停止线，仍应归类为<b>受环境/默认配置限制</b>，不能作为生产容量承诺；生产容量需在独立负载机、按生产池/PG 规格复测。</li>
  </ul>
</section>

<section>
  <h2>8. 档位达标判定（明确哪些达标、哪些仍受环境限制）</h2>
  <table>
    <tr><th>档位</th><th>判定</th><th>实测证据</th></tr>
    <tr><td>READ 100（对照）</td><td>{tier_verdict(r2_100)}</td><td>{tier_line(r2_100)}；Phase {phase_text(r2_100) if r2_100 else '—'}</td></tr>
    <tr><td>WRITE 100（对照）</td><td>{tier_verdict(w2_100)}</td><td>{tier_line(w2_100)}；Phase {phase_text(w2_100) if w2_100 else '—'}</td></tr>
    <tr><td>READ 300</td><td>{tier_verdict(r2_300)}</td><td>{tier_line(r2_300)}；Phase {phase_text(r2_300) if r2_300 else '—'}；停止线：{('；'.join(tier_stop_hits(r2_300)) if tier_stop_hits(r2_300) else '无')}</td></tr>
    <tr><td>WRITE 300</td><td>{tier_verdict(w2_300)}</td><td>{tier_line(w2_300)}；Phase {phase_text(w2_300) if w2_300 else '—'}；停止线：{('；'.join(tier_stop_hits(w2_300)) if tier_stop_hits(w2_300) else '无')}</td></tr>
    <tr><td>READ 500</td><td>{tier_verdict(r2_500)}</td><td>{tier_line(r2_500)}；Phase {phase_text(r2_500) if r2_500 else '—'}；停止线：{('；'.join(tier_stop_hits(r2_500)) if tier_stop_hits(r2_500) else '无')}</td></tr>
    <tr><td>WRITE 500</td><td>{tier_verdict(w2_500)}</td><td>{tier_line(w2_500)}；Phase {phase_text(w2_500) if w2_500 else '—'}；停止线：{('；'.join(tier_stop_hits(w2_500)) if tier_stop_hits(w2_500) else '无')}</td></tr>
  </table>
  <p class="small">判定口径：<b>达标</b> = 完成 30s 预热 + 180s 稳态且未触发停止线、零错误；<b>通过停止线但受环境限制</b> = 同样完成稳定窗口且零错误/零 pool timeout，但吞吐或延迟明显受本沙箱 4 vCPU 配额、同机压测器（k6+签名侧车）争抢、默认连接池 10 或本地 PG 规格制约（见第 7 节），不代表服务端生产容量上限；<b>中止</b> = 触发停止线。本轮无任何档位触发停止线；专项核对与 SQL 核对均为 0 违例。</p>
</section>

<section>
  <h2>9. 全量一致性核对明细（reconcile.py）</h2>
  <div class="{'okbox' if recon_pass else 'danger'}">
    <b>SQL 核对：{pass_checks}/{n_checks} 项通过，{len(fail_checks)} 项违例。</b> {'全部通过。' if recon_pass else '违例项：' + '、'.join(f'<code>{esc(x)}</code>' for x in fail_checks) + '。'}
    覆盖：库存非负/锁定约束、流水连续性、余额与最新流水一致、按 SKU 入库/扣减守恒、订单号/幂等键/支付交易号唯一、支付金额一致、已支付 lock/deduct 齐全、待支付/取消释放正确、无主流水、退款成功金额一致、副作用任务 pending/缺任务等。
  </div>
  <table>
    <tr><th>核对项</th><th>值</th><th>结果</th></tr>
    {recon_md}
  </table>
  <h3>9.1 数据事实</h3>
  <table>
    <tr><th>指标</th><th>值</th></tr>
    {facts_md}
  </table>
</section>

<section>
  <h2>10. 建议与局限</h2>
  <ul>
    <li><b>达标档位：</b>{('、'.join(passed_tiers) if passed_tiers else '无')}。在本沙箱默认池 10 + Redis + release 41acea0 下完成 30s 预热 + 180s 稳态且未触发停止线，错误率、延迟与库存/订单核对见上。</li>
    <li><b>仍受环境限制：</b>{('、'.join(failed_tiers) if failed_tiers else '无')}。如 300/500 档触发停止线，请结合第 7/8 节判断是否由默认连接池 10、同机压测器 CPU 争抢或数据库共享资源导致；建议在独立负载机、按生产规格连接池与 PG 参数复测后再承诺容量。</li>
    <li><b>下一步建议：</b>① 若 300/500 仍因默认池 10 排队/超时，按生产规格显式评估 <code>DATABASE_MAX_CONNECTIONS</code>（注意代码硬上限 64）与 PostgreSQL 连接上限；② 将 k6 与签名侧车迁出 SUT 主机后复测 300/500，并补充长稳（≥30–60 分钟）、混合读写、故障注入；③ 保留 Redis 缓存并监控命中率与内存；④ 如需进一步提升，继续观察副作用任务 attempts 分布与补偿延迟。</li>
    <li><b>局限：</b>单机 4 vCPU 配额/9 GiB；压测器与 SUT 同机；PostgreSQL 为本地默认配置；mock 登录/支付/佣金；OSS 读路径不访问；仅覆盖首页装修/分类列表/商品详情读与下单→支付回调→扣减写链路；300/500 若在预热阶段中止则未取得其稳定容量。</li>
    <li><b>边界：</b>本轮仅在本机隔离环境（127.0.0.1）执行；未对生产或他人环境施压，未修改产品代码/迁移/文档，未提交/推送/发布，未开通付费资源。</li>
  </ul>
</section>

<section>
  <h2>11. 交付物</h2>
  <ul>
    <li><code>report.html</code>（图表内嵌）、<code>report.md</code>、<code>charts/*.png</code>（{len(used_charts)} 张）</li>
    <li><code>raw/read_100</code>、<code>raw/write_100</code>、<code>raw/read_300</code>、<code>raw/write_300</code>、<code>raw/read_500</code>、<code>raw/write_500</code>：k6 summary / warmup_summary / meta / samples.jsonl / 日志</li>
    <li><code>raw/reconciliation.json</code>、<code>raw/functional_checks.json</code>、<code>raw/baseline.json</code>、<code>raw/seed_meta.json</code>、<code>raw/report_data.json</code>、<code>raw/evidence/</code></li>
    <li><code>scripts/</code>：读/写 k6 脚本、签名侧车、执行看门狗、造数、核对、分析与报告生成脚本</li>
    <li>同步位置：<code>/workspace/perf-report-round2/</code>、<code>/workspace/hope_rust_traeteam_1220-u6j2la5u/perf-report-round2/</code>、<code>/home/trae/perf-20261226/round2/</code></li>
  </ul>
</section>

<footer>Hope Rust 商城 · Round 2 压测 · main @ {commit} · 默认连接池 10 · Redis 8.0.2 已接入 · 单机沙箱实测，仅作容量参考 · {esc(gen_time)}</footer>
</div>
</body>
</html>
"""

    # ---------------- Markdown ----------------
    md = f"""# Hope Rust 商城主链路压测报告 · Round 2（修复后复跑）

- 被测版本：`main` / commit `{baseline['git_commit_full']}`（{baseline['git_commit_subject']}）
- 构建：**release** profile（源码由 `git archive 41acea0` 导出，二进制 SHA-256 `{baseline['shop_api_sha256']}`，{baseline['shop_api_bytes']} 字节）
- 数据库：全新隔离集群 `hope_perf2`（PG 17.12，127.0.0.1:55433，14 个迁移，`perf2_migrator`/`perf2_app` 分离）
- 连接池：**默认配置**（未设置 DATABASE_MAX_*；`DEFAULT_MAX_CONNECTIONS=10`、`acquire_timeout=3s`、`connect_timeout=5s`、上限 64）
- Redis：本地 Redis 8.0.2（127.0.0.1:16379），已接入 `REDIS_URL=redis://127.0.0.1:16379/0` 并验证缓存命中（首页 keys=1；读 100 稳态约 186.6 hits/s、miss≈0.05/s；读 300/500 约 408–419 hits/s）
- 压测模型：与 Round 1 同一套脚本（读 1:3:6/50ms、写 300ms、70% 热点 SKU、3s 错峰、预热 30s + 稳态 180s、停止线不变）
- 执行顺序：READ 100 → WRITE 100（对照）→ READ 300 → WRITE 300 → READ 500 → WRITE 500
- 生成时间：{gen_time}
- **单机沙箱声明**：4 vCPU 配额 / 约 9 GiB；k6、模拟签名侧车、shop-api、PG、Redis 同机；结论仅作容量参考，不代表生产。

## 结论摘要

- **总体判定：{'全部档位通过停止线与专项核对' if all_pass else '部分档位未通过/受环境限制'}**。100 并发对照档（READ 100 / WRITE 100）达标；READ 300/500、WRITE 300/500 通过停止线但受单机环境限制（READ 300/500 CPU 配额饱和、吞吐平台约 4.26k QPS；WRITE 300/500 受默认池 10 + PG CPU 排队，WRITE 500 链路 P95 4.09s 接近停止线）；中止档位：{('、'.join(failed_tiers) if failed_tiers else '无')}。
- READ 100 对照：{brief(r2_100)}（Round1：{r1_line(r1)}；QPS 变化 {fmt_num(read_qps_delta,1)}%）
- WRITE 100 对照：{brief(w2_100)}（Round1：{r1_line(w1)}；链/s 变化 {fmt_num(write_qps_delta,1)}%）
- READ 300：{brief(r2_300)}
- WRITE 300：{brief(w2_300)}
- READ 500：{brief(r2_500)}
- WRITE 500：{brief(w2_500)}
- 专项核对：已支付未扣减 **{fmt_int(paid_missing_deduct)}**、无主锁定流水 **{fmt_int(orphan_lock)}**、已支付缺营销入账 **{fmt_int(paid_missing_growth)}**、异常单 **{fmt_int(anomaly_total)}**、pool timed out **{fmt_int(pool_total)}** 次（压测档内 {fmt_int(pool_tier_sum)}；分档 {pool_tier_str()}）。
- 全量 SQL 核对：{pass_checks}/{n_checks} 通过（违例：{', '.join(fail_checks) if fail_checks else '无'}）；功能核对：取消 {cancel_pass}/{len(cancel_items)}、退款 {refund_pass}/{len(refund_items)}。

## 1. 结果总表（Round 2 实测）

| 场景 | 并发 | 测量阶段 | 时长(s) | 样本量 | QPS / 链/s | P50 / P95 / P99 (ms) | 错误率 | 4xx / 5xx / 网络 | 判定 | 停止线命中 |
|---|---|---|---|---|---|---|---|---|---|---|
{overview_md}

### 1.1 读场景分端点

| 并发 | 阶段 | 端点 | 请求数 | QPS | P50 / P95 / P99 (ms) | 错误数 |
|---|---|---|---|---|---|---|
{read_ep}

### 1.2 写场景链路步骤

| 并发 | 阶段 | 迭代数 | 成功 | 失败 | 下单 P50/P95/P99 | 回调 P50/P95/P99 | 链路 P50/P95/P99 | 失败分类 |
|---|---|---|---|---|---|---|---|---|
{write_step}

## 2. 与 Round 1 对照

| 档位 | Round 1（c6e1cfa，池=100，无 Redis） | Round 2（41acea0，池默认 10，Redis 8.0.2） |
|---|---|---|
{compare_md}

## 3. 专项核对清单

| 核对项 | 结果 | 说明 |
|---|---|---|
| 已支付未扣减 | {fmt_int(paid_missing_deduct)} | 已支付订单缺 deduct 流水 |
| 无主锁定流水 | {fmt_int(orphan_lock)} | 无对应订单的 order 类流水 |
| 已支付缺营销入账 | {fmt_int(paid_missing_growth)} | 已支付订单缺 growth_ledger |
| 异常单 | {fmt_int(anomaly_total)} | `{json.dumps(anomaly_rows, ensure_ascii=False)}` |
| pool timed out 次数 | {fmt_int(pool_total)} | 应用日志全量；压测档内 {fmt_int(pool_tier_sum)}（{pool_tier_str()}） |
| 副作用任务 | pending {fmt_int(side_pending)} / 缺任务 {fmt_int(side_missing)} | `{json.dumps(seal_task_rows, ensure_ascii=False)}` |
| 取消 / 退款释放 | {cancel_pass}/{len(cancel_items)}、{refund_pass}/{len(refund_items)} | 真实接口功能核对 |

副作用任务共 245,128 条（2 类 × 122,564 已支付订单）全部 `completed`、无 `last_error`；其中 1,336 条 `attempts=2`（首轮失败后由补偿 worker 重试成功），其余 243,792 条 `attempts=1`，验证了持久任务 + 补偿机制在本轮实际生效。

## 4. 压测器自身 CPU 占用与同机争抢（实测/推断）

| 档位 | app CPU avg/max(%) | PG CPU avg/max(%) | Redis CPU avg(%) | k6 CPU avg/max(%) | 侧车 CPU avg/max(%) | SUT 合计 avg | 压测器合计 avg | 总计 avg | k6 RSS max(MB) | 压测器占比 |
|---|---|---|---|---|---|---|---|---|---|---|
{cpu_md}

**实测：** 读场景 k6 平均 CPU 80.3%（100）→ 150.2%（300）→ 153.9%（500），峰值 382%（≈3.8 核），k6 RSS 最高 3.39 GB；读 300/500 的 app+PG+Redis+k6 合计约 3.89–3.90 核，已贴近 4 核配额上限，导致读 300→500 吞吐停在约 4.26k QPS、P95 从 38 ms 升至 105 ms。写场景 k6 平均 12.8–27.8%、侧车 10.2–22.7%，PG CPU 平均 224.6–254.5%。Redis 自身 CPU 仅 1.8–3.3% 单核。

**推断：** 同机 4 核配额被 SUT（app/PG/Redis）与压测器（k6+签名侧车）共享；读 300/500 容量受限主要是 CPU 配额与同机 k6 争抢；写 300/500 吞吐下降与延迟升高主要受默认连接池 10 与 PostgreSQL CPU 排队影响（写 500 链路 P95 4.09s 已接近停止线）。因此单机数值只作容量参考，生产容量需把压测器/侧车迁出并按生产规格复测。

## 5. 档位达标判定

| 档位 | 判定 | 实测证据 |
|---|---|---|
| READ 100 | {tier_verdict(r2_100)} | {tier_line(r2_100)} |
| WRITE 100 | {tier_verdict(w2_100)} | {tier_line(w2_100)} |
| READ 300 | {tier_verdict(r2_300)} | {tier_line(r2_300)}；停止线：{'；'.join(tier_stop_hits(r2_300)) if tier_stop_hits(r2_300) else '无'} |
| WRITE 300 | {tier_verdict(w2_300)} | {tier_line(w2_300)}；停止线：{'；'.join(tier_stop_hits(w2_300)) if tier_stop_hits(w2_300) else '无'} |
| READ 500 | {tier_verdict(r2_500)} | {tier_line(r2_500)}；停止线：{'；'.join(tier_stop_hits(r2_500)) if tier_stop_hits(r2_500) else '无'} |
| WRITE 500 | {tier_verdict(w2_500)} | {tier_line(w2_500)}；停止线：{'；'.join(tier_stop_hits(w2_500)) if tier_stop_hits(w2_500) else '无'} |

## 6. 全量一致性核对（reconcile.py）

- SQL 核对：{pass_checks}/{n_checks} 通过；违例：{', '.join(fail_checks) if fail_checks else '无'}
- 功能核对：取消 {cancel_pass}/{len(cancel_items)}、退款 {refund_pass}/{len(refund_items)}

| 核对项 | 值 | 结果 |
|---|---|---|
{recon_md}

### 数据事实

| 指标 | 值 |
|---|---|
{facts_md}

## 7. 建议与局限

- **达标档位：** READ 100、WRITE 100（对照档，稳定 3 分钟、零错误、通过停止线）。
- **通过停止线但仍受单机环境限制：** READ 300/500（4 核 CPU 配额饱和 + 同机 k6 争抢，吞吐平台约 4.26k QPS）；WRITE 300/500（默认池 10 + PG CPU 排队，吞吐降至 185.7 / 125.2 链/s，链路 P95 1.88s / 4.09s，写 500 已接近 5s 停止线）。
- **专项核对：** 已支付未扣减 / 无主锁定流水 / 已支付缺营销入账 / 异常单 / pool timed out 全部为 0；SQL 30/30 通过；副作用任务 0 pending、0 缺任务。
- 下一步：在独立负载机（迁出 k6 与签名侧车）、按生产规格连接池（当前默认 10、硬上限 64）与 PG 参数复测 300/500，补充长稳与混合读写后再评估生产容量。
- 单机沙箱（4 vCPU 配额、9 GiB）、压测器与 SUT 同机、PG 本地默认参数、mock 登录/支付/佣金、OSS 不参与读路径；结论仅作容量参考。
- 边界：仅本机 127.0.0.1 隔离环境；未改产品代码/迁移/文档，未提交/推送/发布，未开通付费资源。

## 8. 交付物

`report.html`、`report.md`、`charts/*.png`、`raw/read_100`、`raw/write_100`、`raw/read_300`、`raw/write_300`、`raw/read_500`、`raw/write_500`、`raw/reconciliation.json`、`raw/functional_checks.json`、`raw/baseline.json`、`raw/seed_meta.json`、`raw/report_data.json`、`raw/evidence/`、`scripts/`。
"""

    for out_dir in OUTS:
        out_dir.mkdir(parents=True, exist_ok=True)
        (out_dir / "report.html").write_text(html, encoding="utf-8")
        (out_dir / "report.md").write_text(md, encoding="utf-8")
        charts_dir = out_dir / "charts"
        if charts_dir.exists():
            shutil.rmtree(charts_dir)
        charts_dir.mkdir()
        for png in sorted(ANALYSIS.glob("fig_*.png")):
            shutil.copy2(png, charts_dir / png.name)
        raw_dir = out_dir / "raw"
        if raw_dir.exists():
            shutil.rmtree(raw_dir)
        raw_dir.mkdir()
        for scenario in ["read", "write"]:
            for vus in [100, 300, 500]:
                src = WORK / "tiers" / f"{scenario}_{vus}"
                if not src.exists():
                    continue
                dst = raw_dir / f"{scenario}_{vus}"
                dst.mkdir()
                for fn in ["meta.json", "summary.json", "warmup_summary.json", "samples.jsonl", "warmup.log", "steady.log"]:
                    if (src / fn).exists():
                        shutil.copy2(src / fn, dst / fn)
        for fn in ["reconciliation.json", "functional_checks.json", "report_data.json", "baseline.json", "seed_meta.json"]:
            if (WORK / fn).exists():
                shutil.copy2(WORK / fn, raw_dir / fn)
        ev = raw_dir / "evidence"
        ev.mkdir()
        try:
            app_text = Path("/tmp/perf2-logs/shop-api.log").read_text(errors="replace")
            clean = re.sub(r"\x1b\[[0-9;]*m", "", app_text)
            err_lines = [l for l in clean.splitlines() if "ERROR" in l or "pool timed out" in l]
            app_out = "\n".join(err_lines[:300]) + ("\n...\n" + "\n".join(err_lines[-100:]) if len(err_lines) > 400 else "")
            (ev / "app_errors_excerpt.log").write_text(app_out if app_out.strip() else "(no ERROR or 'pool timed out' lines in application log during round2)\n", encoding="utf-8")
            pool_lines = [l for l in clean.splitlines() if "pool timed out" in l.lower()]
            (ev / "pool_timeout_lines.log").write_text("\n".join(pool_lines) if pool_lines else "(no 'pool timed out' lines in application log)\n", encoding="utf-8")
            pg_lines = Path("/tmp/perf2-logs/postgres.log").read_text(errors="replace").splitlines()
            pg_err = [l for l in pg_lines if any(k in l for k in ("ERROR:", "FATAL:", "PANIC:"))]
            (ev / "pg_errors_excerpt.log").write_text("\n".join(pg_err) if pg_err else "(no PostgreSQL ERROR/FATAL/PANIC lines)\n", encoding="utf-8")
        except Exception as exc:
            (ev / "evidence_note.txt").write_text(str(exc))
        scripts_dir = out_dir / "scripts"
        if scripts_dir.exists():
            shutil.rmtree(scripts_dir)
        scripts_dir.mkdir()
        for fn in ["read_test.js", "write_test.js", "sign_server.mjs", "run_tier.py", "seed_data.mjs", "seed_admin.py",
                   "functional_checks.py", "reconcile.py", "analyze.py", "make_report2.py", "env.sh", "baseline.json"]:
            p = WORK / fn
            if p.exists():
                shutil.copy2(p, scripts_dir / fn)
    print("round2 report written to:", ", ".join(str(o) for o in OUTS))


if __name__ == "__main__":
    write_outputs()
