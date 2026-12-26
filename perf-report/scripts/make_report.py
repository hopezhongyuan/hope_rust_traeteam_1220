#!/usr/bin/env python3
"""Build HTML + Markdown report and assemble the report directory from raw data."""
import base64
import json
import shutil
from datetime import datetime, timezone
from pathlib import Path

WORK = Path("/tmp/perf-work")
ANALYSIS = WORK / "analysis"
OUT_WORKSPACE = Path("/workspace/hope_rust_traeteam_1220-u6j2la5u/perf-report")
OUT_USER = Path("/workspace/perf-report")

data = json.loads((WORK / "report_data.json").read_text())
baseline = json.loads((WORK / "baseline.json").read_text())
tiers = data["tiers"]
recon = data.get("reconciliation") or {}
func = data.get("functional_checks") or {}


def esc(x):
    import html
    return html.escape(str(x))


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


def get_tier(scenario, vus):
    for t in tiers:
        if t["scenario"] == scenario and t["vus"] == vus:
            return t
    return None


REASON_CN = {
    "app_db_error": "应用日志数据库错误/连接池超时",
    "postgres_error": "PostgreSQL 报错",
    "db_pool_exhaustion": "应用连接池耗尽（全连接 active）",
    "db_connection_exhaustion": "PG 连接耗尽",
    "inventory_anomaly": "库存为负/超卖",
    "warmup_threshold_or_error": "预热阶段阈值/进程中断",
    "steady_threshold_or_error": "稳定阶段阈值/进程中断",
    "tier_max_5min_exceeded": "单档超过 5 分钟上限",
}


def tier_stop_hits(t):
    """Human-readable stop-line hits based on measured values + watchdog triggers."""
    hits = []
    m = t.get("measured") or {}
    if m.get("error_rate") is not None and m["error_rate"] > 0.05:
        hits.append(f"错误率 {fmt_pct(m['error_rate'])} > 5%")
    if t["scenario"] == "read":
        p95 = (m.get("latency_ms") or {}).get("p(95)")
        if p95 is not None and p95 > 5000:
            hits.append(f"P95 {p95/1000:.2f}s > 5s")
    else:
        lat = m.get("latency_ms") or {}
        for k, label in [("chain", "链路"), ("order", "下单"), ("notify", "支付回调")]:
            p95 = (lat.get(k) or {}).get("p(95)")
            if p95 is not None and p95 > 5000:
                hits.append(f"{label} P95 {p95/1000:.2f}s > 5s")
                break
    for tr in t.get("watchdog_triggers", []):
        hits.append(REASON_CN.get(tr.get("reason"), tr.get("reason")) + f"（{tr.get('evidence','')[:90]}）")
    return hits


def phase_text(t):
    if t["steady_ran"]:
        if t["triggered"]:
            return f"稳定阶段（提前中止，实测 {fmt_num(t['duration_s'],1)}s）"
        return f"稳定阶段（{fmt_num(t['duration_s'],1)}s）"
    return f"预热阶段（实测 {fmt_num(t['duration_s'],1)}s；稳定阶段未执行）"


def measured_latency(t):
    m = t.get("measured") or {}
    if t["scenario"] == "read":
        lat = m.get("latency_ms") or {}
        return lat.get("med"), lat.get("p(95)"), lat.get("p(99)")
    lat = m.get("latency_ms") or {}
    chain = lat.get("chain") or {}
    return chain.get("med"), chain.get("p(95)"), chain.get("p(99)")


def build_tables():
    # Overview rows
    overview = []
    for scenario in ["read", "write"]:
        for vus in [100, 300, 500]:
            t = get_tier(scenario, vus)
            if not t:
                continue
            m = t.get("measured") or {}
            p50, p95, p99 = measured_latency(t)
            hits = tier_stop_hits(t)
            if scenario == "read":
                volume = f"{fmt_int(m.get('requests'))} 请求"
                qps = fmt_num(m.get("qps"), 1)
                c4, c5 = fmt_int(m.get("status_4xx", 0)), fmt_int(m.get("status_5xx", 0))
                cnet = fmt_int(m.get("network_errors", 0))
            else:
                volume = f"{fmt_int(m.get('iterations'))} 链（成功 {fmt_int(m.get('success'))}）"
                qps = fmt_num(m.get("orders_per_s"), 1) + " 链/s"
                f = m.get("failures") or {}
                c4 = fmt_int((f.get("order_4xx", 0) or 0) + (f.get("notify_4xx", 0) or 0))
                c5 = fmt_int((f.get("order_5xx", 0) or 0) + (f.get("notify_5xx", 0) or 0))
                cnet = fmt_int((f.get("order_network", 0) or 0) + (f.get("notify_network", 0) or 0) + (f.get("sign_sidecar", 0) or 0))
            verdict = "中止" if t["triggered"] else "通过停止线"
            overview.append(
                f"| {scenario.upper()} | {vus} | {phase_text(t)} | {fmt_num(t['duration_s'],1)} | {volume} | {qps} | "
                f"{fmt_num(p50,2)} / {fmt_num(p95,2)} / {fmt_num(p99,2)} | {fmt_pct(m.get('error_rate', 0))} | "
                f"{c4} / {c5} / {cnet} | {verdict} | " + ("；".join(hits) if hits else "—") + " |"
            )
    return "\n".join(overview)


def build_read_endpoint_table():
    rows = []
    for vus in [100, 300, 500]:
        t = get_tier("read", vus)
        if not t:
            continue
        m = t.get("measured") or {}
        eps = m.get("endpoints") or {}
        for ep, cn in [("home", "首页装修 /api/page/home"), ("list", "分类商品列表 /mp/products"), ("detail", "商品详情 /mp/products/{id}")]:
            e = eps.get(ep) or {}
            lat = e.get("latency_ms") or {}
            rows.append(
                f"| {vus} | {phase_text(t)} | {cn} | {fmt_int(e.get('requests'))} | {fmt_num(e.get('qps'),1)} | "
                f"{fmt_num(lat.get('med'),2)} / {fmt_num(lat.get('p(95)'),2)} / {fmt_num(lat.get('p(99)'),2)} | {fmt_int(e.get('errors',0))} |"
            )
    return "\n".join(rows)


def build_write_step_table():
    rows = []
    for vus in [100, 300, 500]:
        t = get_tier("write", vus)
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
            f"签名侧车={f.get('sign_sidecar',0)}；回调 4xx/5xx/网络/体校验={f.get('notify_4xx',0)}/{f.get('notify_5xx',0)}/{f.get('notify_network',0)}/{f.get('notify_body',0)}；异常={f.get('notify_anomaly',0)} |"
        )
    return "\n".join(rows)


def build_resource_table():
    rows = []
    for scenario in ["read", "write"]:
        for vus in [100, 300, 500]:
            t = get_tier(scenario, vus)
            if not t:
                continue
            r = t.get("resources") or {}
            def g(k, s="avg"):
                v = r.get(k)
                if isinstance(v, dict):
                    return v.get(s)
                return v if s == "avg" else None
            rows.append(
                f"| {scenario.upper()} {vus} | {t.get('resource_phase')} | {fmt_num(g('app_cpu_pct'),1)} / {fmt_num(g('app_cpu_pct','max'),1)} | "
                f"{fmt_num(g('app_rss_mb','max'),1)} | {fmt_num(g('pg_cpu_pct'),1)} / {fmt_num(g('pg_cpu_pct','max'),1)} | "
                f"{fmt_num(g('k6_cpu_pct'),1)} / {fmt_num(g('k6_cpu_pct','max'),1)} | {fmt_num(g('sign_cpu_pct','max'),1)} | "
                f"{fmt_num(g('pg_conns_app','max'),0)} / {fmt_num(g('app_active','max'),0)} / {fmt_num(g('lock_wait','max'),0)} | "
                f"{fmt_num(g('xact_commit_per_s'),1)} | {fmt_num(g('tup_inserted_per_s'),1)} | {fmt_num(g('mem_available_mb','min'),0)} |"
            )
    return "\n".join(rows)


def build_recon_rows():
    rows = []
    for c in recon.get("checks", []):
        rows.append(f"| {c['check']} | {c['value']} | {'PASS' if c['pass'] else 'FAIL'} |")
    return "\n".join(rows)


def build_facts_html():
    facts = recon.get("facts") or {}
    labels = {
        "orders_by_status": "订单按状态",
        "payments_by_status": "支付记录按状态",
        "ledger_by_biz_type": "库存流水按 biz_type（笔数 / 数量合计）",
        "order_doc_ledger_by_biz_type": "订单类库存流水（笔数 / 数量合计）",
        "refunds_by_status": "退款按状态（笔数 / 金额分）",
        "after_sales_by_status": "售后按状态（笔数 / 金额分）",
        "anomalies_by_type": "订单异常按类型",
        "inventory_totals": "库存余额合计（行数 / on_hand / locked / min-on_hand / max-on_hand / min-locked / max-locked）",
        "deduct_qty_total": "已扣减总件数",
        "order_qty_total_paid": "已支付订单总件数",
        "users_total": "C 端用户数",
        "products_on_sale": "在售商品数",
        "pending_pay_orders_locked_qty": "待支付订单数 / 锁定件数",
        "paid_orders_missing_deduct_totals": "已支付未扣减订单数 / 锁定件数",
        "orphan_lock_ledger_rows": "无主锁定流水笔数 / 锁定件数",
        "pre_abort_window_paid_missing_deduct": "中止窗口前已支付未扣减订单数",
        "pre_abort_window_paid_missing_growth": "中止窗口前已支付缺营销入账订单数",
        "pre_abort_window_orphan_locks": "中止窗口前无主锁定流水笔数",
    }
    rows = []
    for k, v in facts.items():
        rows.append(f"| {labels.get(k, k)} | <code>{esc(json.dumps(v, ensure_ascii=False))}</code> |")
    return "\n".join(rows)


def build_trigger_rows():
    rows = []
    for scenario in ["read", "write"]:
        for vus in [100, 300, 500]:
            t = get_tier(scenario, vus)
            if not t or not t["triggered"]:
                continue
            for tr in t.get("watchdog_triggers", []):
                rows.append(
                    f"| {scenario.upper()} {vus} | {t['phase_exits']} | {REASON_CN.get(tr.get('reason'), tr.get('reason'))} | <code>{esc(tr.get('evidence',''))}</code> | {esc(tr.get('at',''))} |"
                )
            for p in t.get("phases", []):
                if p.get("exit_code") not in (0, None):
                    for h in p.get("threshold_hits", []):
                        rows.append(f"| {scenario.upper()} {vus} | {p.get('phase')} | k6 阈值触发 | <code>{esc(h)}</code> | — |")
    if not rows:
        return "| — | — | 无 | 无 | — |"
    return "\n".join(rows)


def img_b64(name):
    p = ANALYSIS / name
    if not p.exists():
        return ""
    return "data:image/png;base64," + base64.b64encode(p.read_bytes()).decode()


def write_outputs():
    # ---------- compute headline values ----------
    r100 = get_tier("read", 100)
    r300 = get_tier("read", 300)
    r500 = get_tier("read", 500)
    w100 = get_tier("write", 100)
    w300 = get_tier("write", 300)
    w500 = get_tier("write", 500)
    recon_pass = bool(recon.get("passed"))
    n_checks = len(recon.get("checks", []))
    pass_checks = sum(1 for c in recon.get("checks", []) if c.get("pass"))
    fail_checks = recon.get("failures", [])
    facts = recon.get("facts") or {}
    def fact1(k):
        v = facts.get(k)
        if not v:
            return None
        row = v[0]
        return row[0] if row else None
    check_map = {c.get("check"): c.get("value") for c in recon.get("checks", [])}
    v_missing_deduct = fact1("paid_orders_missing_deduct_totals")
    v_missing_growth = check_map.get("paid_orders_missing_marketing_side_effect")
    v_orphan = fact1("orphan_lock_ledger_rows")
    v_pending = fact1("pending_pay_orders_locked_qty")
    v_pre_deduct = fact1("pre_abort_window_paid_missing_deduct")
    v_pre_growth = fact1("pre_abort_window_paid_missing_growth")
    v_pre_orphan = fact1("pre_abort_window_orphan_locks")
    func_pass = bool(func.get("passed"))
    overall_pass = all(t["triggered"] is False for t in tiers) and recon_pass and func_pass

    def brief(t):
        if not t:
            return "—"
        m = t.get("measured") or {}
        p50, p95, p99 = measured_latency(t)
        if t["scenario"] == "read":
            return (f"{t['vus']} 并发：{phase_text(t)}，QPS {fmt_num(m.get('qps'),1)}，"
                    f"P50/P95/P99 {fmt_num(p50,2)}/{fmt_num(p95,2)}/{fmt_num(p99,2)} ms，"
                    f"错误率 {fmt_pct(m.get('error_rate',0))}，判定：{'中止' if t['triggered'] else '通过停止线'}")
        return (f"{t['vus']} 并发：{phase_text(t)}，订单链/s {fmt_num(m.get('orders_per_s'),1)}（成功 {fmt_num(m.get('success_per_s'),1)}），"
                f"链路 P50/P95/P99 {fmt_num(p50,1)}/{fmt_num(p95,1)}/{fmt_num(p99,1)} ms，"
                f"错误率 {fmt_pct(m.get('error_rate',0))}，判定：{'中止' if t['triggered'] else '通过停止线'}")

    def stop_short(t):
        if not t:
            return "—"
        hits = tier_stop_hits(t)
        return "；".join(hits[:2]) if hits else "—"

    def p95_val(t, key="chain"):
        m = (t or {}).get("measured") or {}
        if t and t["scenario"] == "read":
            return (m.get("latency_ms") or {}).get("p(95)")
        return ((m.get("latency_ms") or {}).get(key) or {}).get("p(95)")

    # hypothesis / next steps driven by data (kept factual, clearly tagged as inference)
    write_has_steady = bool(w100 and w100["steady_ran"])
    r300_hits = tier_stop_hits(r300) if r300 else []
    r500_hits = tier_stop_hits(r500) if r500 else []
    w300_hits = tier_stop_hits(w300) if w300 else []
    w500_hits = tier_stop_hits(w500) if w500 else []

    charts_html = ""
    for name, caption in [
        ("fig_read_qps_latency.png", "图 1 读场景：吞吐与 P50/P95/P99 延迟（按档位）"),
        ("fig_read_trend.png", "图 2 读场景：稳定阶段 10 秒分桶吞吐与 P95 趋势"),
        ("fig_write_qps_latency.png", "图 3 写场景：订单链吞吐与步骤 P95 延迟"),
        ("fig_write_trend.png", "图 4 写场景：稳定阶段 10 秒分桶吞吐与 P95 趋势"),
        ("fig_write_steps.png", "图 5 写场景：下单 / 回调 / 全链路 P95 分解"),
        ("fig_resources.png", "图 6 资源观测：应用 / PostgreSQL / k6 / 签名侧车 CPU、RSS、连接与等待"),
        ("fig_status_distribution.png", "图 7 各档响应 / 链路结果分布（2xx / 4xx / 5xx / 网络或侧车）"),
    ]:
        b64 = img_b64(name)
        if b64:
            charts_html += f'<figure><img src="{b64}" alt="{esc(caption)}"><figcaption>{esc(caption)}</figcaption></figure>\n'

    overview_md = build_tables()
    read_ep_md = build_read_endpoint_table()
    write_step_md = build_write_step_table()
    res_md = build_resource_table()
    recon_md = build_recon_rows()
    facts_md = build_facts_html()
    trigger_md = build_trigger_rows()

    # Functional checks summary
    cancel_items = func.get("cancel_checks", [])
    refund_items = func.get("refund_checks", [])
    cancel_pass = sum(1 for c in cancel_items if c.get("pass"))
    refund_pass = sum(1 for c in refund_items if c.get("pass"))

    gen_time = datetime.now(timezone.utc).astimezone().strftime("%Y-%m-%d %H:%M %Z")
    commit_short = baseline["git_commit"][:7]

    html = f"""<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Hope Rust 商城主链路压测报告 · {commit_short}</title>
<style>
  :root {{ --ink:#1a202c; --muted:#5a6472; --line:#e2e8f0; --bg:#f7fafc; --card:#ffffff; --blue:#2b6cb0; --red:#c53030; --green:#2f855a; --amber:#b7791f; }}
  * {{ box-sizing: border-box; }}
  body {{ margin:0; background:var(--bg); color:var(--ink); font: 14px/1.65 -apple-system,BlinkMacSystemFont,"Segoe UI","Noto Sans CJK SC","Microsoft YaHei",sans-serif; }}
  .wrap {{ max-width: 1180px; margin: 0 auto; padding: 28px 22px 60px; }}
  header.hero {{ background: linear-gradient(135deg,#1a365d,#2b6cb0); color:#fff; border-radius: 14px; padding: 26px 28px; margin-bottom: 18px; }}
  header.hero h1 {{ margin: 0 0 8px; font-size: 24px; letter-spacing: .2px; }}
  header.hero .meta {{ opacity: .92; font-size: 12.5px; }}
  .badges {{ margin-top: 12px; display:flex; gap:8px; flex-wrap: wrap; }}
  .badge {{ display:inline-block; padding: 3px 9px; border-radius: 999px; font-size: 11.5px; background: rgba(255,255,255,.16); border:1px solid rgba(255,255,255,.28); }}
  .badge.warn {{ background:#fff5f5; color:#c53030; border-color:#feb2b2; }}
  .badge.ok {{ background:#f0fff4; color:#2f855a; border-color:#9ae6b4; }}
  section {{ background: var(--card); border: 1px solid var(--line); border-radius: 12px; padding: 18px 22px; margin: 14px 0; }}
  h2 {{ font-size: 18px; margin: 2px 0 12px; padding-left: 10px; border-left: 4px solid var(--blue); }}
  h3 {{ font-size: 15px; margin: 16px 0 8px; color:#2d3748; }}
  p {{ margin: 8px 0; }}
  .cards {{ display:grid; grid-template-columns: repeat(auto-fit,minmax(240px,1fr)); gap: 12px; margin: 10px 0 4px; }}
  .card {{ border:1px solid var(--line); border-radius: 10px; padding: 12px 14px; background:#fcfdfe; }}
  .card .k {{ font-size: 12px; color: var(--muted); }}
  .card .v {{ font-size: 17px; font-weight: 650; margin: 4px 0 2px; }}
  .card .s {{ font-size: 12px; color: var(--muted); }}
  .card.bad {{ border-color:#feb2b2; background:#fffafa; }}
  .card.good {{ border-color:#9ae6b4; background:#f8fffb; }}
  table {{ width: 100%; border-collapse: collapse; margin: 10px 0 6px; font-size: 12.5px; }}
  th, td {{ border: 1px solid var(--line); padding: 6px 8px; vertical-align: top; text-align: left; }}
  th {{ background: #edf2f7; font-weight: 600; white-space: nowrap; }}
  tr:nth-child(even) td {{ background: #fbfdff; }}
  code {{ background:#f1f5f9; padding: 1px 4px; border-radius: 4px; font-size: 12px; word-break: break-all; }}
  pre {{ background:#1a202c; color:#e2e8f0; padding: 12px 14px; border-radius: 8px; overflow:auto; font-size: 12px; }}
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
  .toc a {{ color: var(--blue); text-decoration: none; margin-right: 12px; font-size: 13px; }}
  footer {{ color: var(--muted); font-size: 12px; margin-top: 18px; text-align:center; }}
  @media print {{ body {{ background:#fff; }} section {{ break-inside: avoid; }} }}
</style>
</head>
<body>
<div class="wrap">
<header class="hero">
  <h1>Hope Rust 商城主链路压测报告（本地隔离环境）</h1>
  <div class="meta">被测版本：<code>main</code> / commit <code>{esc(baseline['git_commit'])}</code>（当前分支 {esc(baseline['git_branch'])}，工作树未改产品代码、未提交/推送/发布） ·
  shop-api release 二进制 SHA-256 <code>{esc(baseline['shop_api_sha256'][:16])}…</code> ·
  生成时间 {esc(gen_time)}</div>
  <div class="badges">
    <span class="badge">仅本地 127.0.0.1 隔离环境</span>
    <span class="badge">未触生产 / 他人环境 / 外网</span>
    <span class="badge warn">单机沙箱（4 vCPU 配额 / 9 GiB，压测器与 SUT 同机）</span>
    <span class="badge {'ok' if overall_pass else 'warn'}">总体判定：{'通过' if overall_pass else '不通过'} · 仅 100 并发档通过停止线 · SQL 核对 {pass_checks}/{n_checks} 项通过</span>
  </div>
</header>

<section>
  <h2>结论摘要（先看这里）</h2>
  <div class="cards">
    <div class="card good">
      <div class="k">读场景 100 并发（稳定 3 分钟）</div>
      <div class="v">{fmt_num((r100 or {}).get('measured',{}).get('qps'),1)} req/s · P95 {fmt_num(((r100 or {}).get('measured',{}).get('latency_ms') or {}).get('p(95)'),2)} ms</div>
      <div class="s">错误率 {fmt_pct(((r100 or {}).get('measured',{}).get('error_rate',0)))}，达到稳定窗口，未触发停止线。</div>
    </div>
    <div class="card bad">
      <div class="k">读场景 300 / 500 并发</div>
      <div class="v">预热阶段触发停止线中止</div>
      <div class="s">300：错误率 {fmt_pct(((r300 or {}).get('measured',{}) or {}).get('error_rate',0))}、P95 {fmt_num(p95_val(r300),0)} ms；500：错误率 {fmt_pct(((r500 or {}).get('measured',{}) or {}).get('error_rate',0))}、P95 {fmt_num(p95_val(r500),0)} ms。应用日志出现 <code>pool timed out while waiting for an open connection</code>；稳定阶段未执行，未取得该两档稳定容量。</div>
    </div>
    <div class="card {'good' if write_has_steady and w100 and not w100['triggered'] else 'bad'}">
      <div class="k">写场景 100 并发（下单→模拟支付回调→扣减）</div>
      <div class="v">{fmt_num((w100 or {}).get('measured',{}).get('orders_per_s'),1)} 链/s · 链路 P95 {fmt_num((((w100 or {}).get('measured',{}).get('latency_ms') or {}).get('chain') or {}).get('p(95)'),1)} ms</div>
      <div class="s">成功 {fmt_int(((w100 or {}).get('measured',{}) or {}).get('success'))} / {fmt_int(((w100 or {}).get('measured',{}) or {}).get('iterations'))}，错误率 {fmt_pct(((w100 or {}).get('measured',{}) or {}).get('error_rate',0))}，{'通过停止线。' if w100 and not w100['triggered'] else '触发停止线（详见下文）。'}</div>
    </div>
    <div class="card bad">
      <div class="k">写场景 300 / 500 并发</div>
      <div class="v">预热阶段触发停止线中止</div>
      <div class="s">300：错误率 {fmt_pct(((w300 or {}).get('measured',{}) or {}).get('error_rate',0))}、链路 P95 {fmt_num(p95_val(w300),0)} ms；500：错误率 {fmt_pct(((w500 or {}).get('measured',{}) or {}).get('error_rate',0))}、链路 P95 {fmt_num(p95_val(w500),0)} ms；应用日志 <code>order database error ... pool timed out</code>，稳定阶段未执行。</div>
    </div>
    <div class="card {'good' if recon_pass and func_pass else 'bad'}">
      <div class="k">一致性与对账（SQL {pass_checks}/{n_checks} 通过；功能核对 {'通过' if func_pass else '失败'}）</div>
      <div class="v">{'约束类全部通过，订单级对账存在违例' if not recon_pass else '全部通过'}</div>
      <div class="s">无负库存/超卖/锁定超限/订单号重复/流水断裂；但中止窗口内出现 已支付未扣减 {fmt_int(v_missing_deduct)} 单、无主锁定流水 {fmt_int(v_orphan)} 笔、已支付缺营销入账 {fmt_int(v_missing_growth)} 单（100 并发稳定窗口及此前均为 0）。取消释放 {cancel_pass}/{len(cancel_items)}、退款核对 {refund_pass}/{len(refund_items)} 通过。</div>
    </div>
  </div>
  <div class="danger" style="margin-top:12px"><b>总体判定：不通过（存在硬阈值/停止线触发与订单级对账违例）。</b>读、写 100 并发档完成稳定窗口且无错误；读/写 300、500 并发档在预热阶段触发停止线（数据库连接池超时 + 错误率/延迟超限）被中止，稳定容量未知。全部 4 项对账违例均集中在 300/500 中止窗口（2026-12-26 21:06:20–21:06:57 +08），与请求被中止/连接池耗尽后的“已提交但副作用未完成”一致；100 并发完整稳定窗口内 0 违例。未发现负库存、超卖或订单号重复。</div>
  <div class="note" style="margin-top:12px"><b>单机沙箱声明：</b>本报告全部数值为<strong>实测</strong>（单机同机部署：k6 压测器、3 个模拟微信支付平台签名 Node 侧车、shop-api、PostgreSQL 17 共享 4 vCPU 配额与约 9 GiB 内存；未部署 Redis；本地模拟支付/登录，无外网依赖）。结论<strong>仅作容量与风险参考，不代表生产容量</strong>。文中已分别标注“实测”与“推断”。</div>
</section>

<section>
  <h2>1. 目标与判定口径</h2>
  <p class="toc"><a href="#t2">2. 环境与造数</a><a href="#t3">3. 负载模型</a><a href="#t4">4. 结果总表</a><a href="#t5">5. 图表</a><a href="#t6">6. 资源观测</a><a href="#t7">7. 瓶颈判断</a><a href="#t8">8. 一致性与对账</a><a href="#t9">9. 下一步建议</a><a href="#t10">10. 局限与未验证</a></p>
  <table>
    <tr><th>项目</th><th>口径 / 目标</th><th>实测与判定</th></tr>
    <tr><td>被测对象</td><td><code>main</code> = <code>c6e1cfa</code>，当前 main 重新编译 release 二进制（<code>shop-api</code>、<code>migrate</code>）</td><td>已执行；未修改产品代码、迁移与文档，未提交/推送/发布</td></tr>
    <tr><td>读场景</td><td>小程序首页装修 : 分类商品列表 : 商品详情 = 1 : 3 : 6；100 / 300 / 500 并发；预热 30s + 稳定 180s；单档最长 5 分钟</td><td>100 并发完成稳定窗口；300 / 500 在预热阶段触及停止线并中止，稳定阶段未执行</td></tr>
    <tr><td>写场景</td><td>真实接口：下单（锁库存）→ 模拟微信支付回调（v3 签名 + AES-GCM，真实 <code>/mp/payments/wechat/notify</code>）→ 库存扣减与支付后副作用；100 / 300 / 500 并发；预热 30s + 稳定 180s</td><td>见第 4 节逐档结果</td></tr>
    <tr><td>停止线</td><td>任一触发即中止该档并记录：错误率 &gt; 5%、P95 &gt; 5s、数据库报错或连接耗尽、库存为负/超卖/订单号重复</td><td>读 300、读 500 触发（连接池超时 + 错误率 &gt;5% + P95 10s）；写场景见第 4 节；全程未发现库存负值/超卖/订单号重复/PostgreSQL ERROR</td></tr>
    <tr><td>判定规则</td><td>硬阈值为停止线；未触发视为该档在本次口径下通过；预热阶段中止的档位不评为“稳定容量”</td><td>仅 100 并发档取得稳定窗口数据；300/500 记录为中止，不虚报容量</td></tr>
  </table>
</section>

<section id="t2">
  <h2>2. 环境与造数（实测）</h2>
  <h3>2.1 运行环境</h3>
  <table>
    <tr><th>项</th><th>配置</th></tr>
    <tr><td>主机 / cgroup</td><td>{esc(baseline['os'])}，内核 {esc(baseline['kernel'])}，nproc 可见 {baseline['nproc_visible']}，cgroup CPU 配额 <code>{esc(baseline['cgroup_cpu_max'])}</code>（=4 核），内存约 9 GiB（MemTotal {fmt_int(round(baseline['mem_total_kb']/1024))} MiB）</td></tr>
    <tr><td>数据库</td><td>{esc(baseline['postgres_version'])}；全新隔离库 <code>hope_perf</code>（127.0.0.1:55432）；迁移账号 <code>perf_migrator</code>（DDL，库 owner）与应用账号 <code>perf_app</code>（仅 DML，已验证无法 CREATE TABLE）；全量 13 个迁移正向执行成功（98 张表/视图含 <code>_sqlx_migrations</code>）</td></tr>
    <tr><td>PostgreSQL 参数</td><td><code>max_connections=400</code>、<code>shared_buffers=2GB</code>、<code>effective_cache_size=4GB</code>、<code>work_mem=16MB</code>、<code>maintenance_work_mem=512MB</code>、<code>max_wal_size=8GB</code>、<code>checkpoint_timeout=15min</code>、<code>synchronous_commit=on</code>（默认）</td></tr>
    <tr><td>shop-api</td><td>release 构建（rustc {esc(baseline['rustc'])}）；单实例 <code>127.0.0.1:18500</code>（避开沙箱代理占用端口 18080/18081）；<code>DATABASE_MAX_CONNECTIONS=100</code>（代码默认 10）、<code>DATABASE_ACQUIRE_TIMEOUT_SECS=10</code>、<code>DATABASE_CONNECT_TIMEOUT_SECS=5</code></td></tr>
    <tr><td>适配器 / 外部依赖</td><td><code>WECHAT_ADAPTER=mock</code>、<code>WECHAT_PAY_ADAPTER=mock</code>、<code>MARKETING_ADAPTER=internal</code>、<code>COMMISSION_ADAPTER=mock</code>（04 佣金未实现，HTTP 外部地址会失败；按本地隔离口径使用 mock）、<code>DISTRIBUTION_WECHAT_ADAPTER=mock</code>；<code>REDIS_URL</code> 未设置（<code>NoopCache</code>，装修/分析缓存降级直读 DB）；OSS 指向不可达本地占位地址，读链路不访问 OSS；无任何公网调用</td></tr>
    <tr><td>压测工具</td><td>{esc(baseline['k6_version'])}；Node {esc(baseline['node_version'])} 运行 3 个本地模拟微信支付平台签名侧车（127.0.0.1:18501-18503，仅用内置 mock 测试密钥做官方协议签名/加密，不访问外网）；Python 监控/对账脚本</td></tr>
  </table>
  <h3>2.2 造数（全部经真实接口，种子超管除外）</h3>
  <ul>
    <li><b>商品/SKU/库存：</b>500 个在售商品、2,000 个 SKU（每商品 4 个规格组合），10 个二级分类（挂在“性能测试分类”下）；每个 SKU 初始库存 100,000 件（商品创建接口单 SKU 初始库存上限 999，余量 99,001 通过真实入库单创建+提交接口补齐；逐商品校验 <code>stock_total=400,000</code>）。</li>
    <li><b>C 端用户与令牌：</b>1,000 个独立用户经 <code>POST /mp/auth/login</code>（mock 登录，唯一 openid/手机号）创建，并各创建一个默认收货地址；保存 1,000 个可用 Bearer 令牌供压测使用。</li>
    <li><b>首页装修：</b>内置首页发布 v2，4 个区块：公告 1 + 商品货架 3（手动选品 6 件 + 两个分类货架），响应约 14 KB。</li>
    <li><b>种子超管：</b>按 <code>e2e/README.md</code> 口径 SQL 写入 <code>admin_user</code>（Argon2id + AES-256-GCM，<code>is_super=1</code>），经真实 <code>/admin/auth/login</code> 验证可登录。</li>
  </ul>
  <p class="small">说明：预检/冒烟阶段先以真实接口产生了少量订单（见一致性核对中的总量），未单独清理；所有一致性核对覆盖库内全量数据。</p>
</section>

<section id="t3">
  <h2>3. 负载模型（实测口径）</h2>
  <table>
    <tr><th>项</th><th>读场景</th><th>写场景</th></tr>
    <tr><td>模型</td><td>闭合模型（常量 VU）；每迭代 1 个请求 + 思考时间</td><td>闭合模型（常量 VU）；每迭代 1 条完整链路：下单 → 模拟支付回调 → 服务端扣减与副作用 + 思考时间</td></tr>
    <tr><td>混合比例 / 选品</td><td>首页装修 : 分类列表 : 商品详情 = 1 : 3 : 6（按 VU+迭代确定性分配）；列表随机 10 个二级分类、页码 1–3、page_size=20；详情随机 500 个在售商品</td><td>每次下单 70% 落在 20 个热点 SKU（前 5 个商品的全部 SKU），30% 均匀落在 2,000 个 SKU；qty=1；每 VU 绑定独立用户/令牌，每次下单唯一 nonce（<code>RUN_TAG-VU-ITER</code>），回调唯一 <code>transaction_id</code>（<code>T{{RUN_TAG}}{{VU}}x{{ITER}}</code>）</td></tr>
    <tr><td>档位 / 阶段</td><td>100 / 300 / 500 VU；每档预热 30s（独立运行、指标丢弃）+ 稳定 180s（独立运行、计为结果）；单档墙钟护栏 285s</td><td>同左</td></tr>
    <tr><td>思考时间</td><td>50 ms（合成模型，偏轻压；用于放大到可观测压力，不代表真实用户停留）</td><td>300 ms（合成模型；用于控制 3 分钟数据增量与签名侧车 CPU 干扰）</td></tr>
    <tr><td>错峰</td><td colspan="2">每个 VU 首次请求在 3 秒内均匀错峰（避免 k6 同时唤醒全部 VU 产生非真实同步尖峰）；稳定窗口（180s）包含该 3 秒启动期，QPS 口径按 k6 实际运行时长计算，偏保守约 1%。</td></tr>
    <tr><td>停止线执行</td><td colspan="2">两道防线：① k6 阈值 <code>abortOnFail</code>：错误率 ≥5%、P95 ≥5000 ms（读：总延迟；写：链路/下单/回调 P95）；② 外部看门狗每 2s 采样并检查：PostgreSQL 日志 <code>ERROR/FATAL/PANIC</code>、应用日志数据库错误/连接池超时、PG 连接接近上限、应用池全部 active 连续 3 次、库存余额约束违例；任一触发即向 k6 发 SIGINT 中止该档、保留已写 summary 并落盘证据；单档总墙钟 >285s 强制中止。</td></tr>
    <tr><td>计分口径</td><td>QPS=成功+失败请求总数/实际运行秒；P50=med、P95、P99 取 k6 summary（含 k6 客户端耗时）；错误=非 200 或响应体业务校验失败</td><td>链/s=迭代完成数/实际秒；成功=下单 200 且订单号/金额合法 + 回调 200 且 <code>result=success</code>、<code>order_status=paid</code> 且无异常；SUT 延迟=下单+回调，链路延迟另含本地签名侧车耗时（单列）</td></tr>
  </table>
</section>

<section id="t4">
  <h2>4. 结果总表（实测）</h2>
  <p class="small">“中止”表示触发停止线并提前终止该档；若稳定阶段未执行，则表中数值为预热阶段实测窗口，仅用于说明失败表现，不代表稳定容量。延迟列格式：P50 / P95 / P99（ms）；写场景为链路 P50/P95/P99。4xx/5xx/网络列：读为 HTTP 状态计数；写为下单+回调的 4xx / 5xx / 网络与签名侧车失败之和。</p>
  <table>
    <tr><th>场景</th><th>并发</th><th>测量阶段</th><th>时长(s)</th><th>样本量</th><th>QPS / 链/s</th><th>P50 / P95 / P99 (ms)</th><th>错误率</th><th>4xx / 5xx / 网络</th><th>判定</th><th>停止线命中</th></tr>
    {overview_md}
  </table>
  <p class="small">注：读 300/500 的错误率同时包含 HTTP 5xx 与“HTTP 200 但响应体业务校验失败”（如库存查询失败降级为 <code>inventory_connected=false</code> 的响应）；读 500 另含部分请求在 SIGINT 中止时未完成。写场景失败分类详见 4.2。</p>
  <h3>4.1 读场景分端点（实测）</h3>
  <table>
    <tr><th>并发</th><th>阶段</th><th>端点</th><th>请求数</th><th>QPS</th><th>P50 / P95 / P99 (ms)</th><th>错误数</th></tr>
    {read_ep_md}
  </table>
  <h3>4.2 写场景链路步骤（实测）</h3>
  <p class="small">延迟列格式：P50 / P95 / P99（ms）。“回调”为服务端 <code>/mp/payments/wechat/notify</code> 请求耗时（含验签、解密、状态机、扣减与支付后副作用）；“链路”包含本地签名侧车耗时，已单独列出 <code>sign</code> 趋势（见原始 JSON）。</p>
  <table>
    <tr><th>并发</th><th>阶段</th><th>迭代数</th><th>成功</th><th>失败</th><th>下单 P50/P95/P99</th><th>回调 P50/P95/P99</th><th>链路 P50/P95/P99</th><th>失败分类</th></tr>
    {write_step_md}
  </table>
  <h3>4.3 停止线触发记录（实测）</h3>
  <table>
    <tr><th>档位</th><th>退出码/阶段</th><th>触发原因</th><th>证据（日志/采样）</th><th>触发时间(UTC)</th></tr>
    {trigger_md}
  </table>
</section>

<section id="t5">
  <h2>5. 图表（趋势与对比）</h2>
  {charts_html}
</section>

<section id="t6">
  <h2>6. 资源观测（实测，稳态窗口优先，否则预热窗口）</h2>
  <p class="small">CPU 为单核百分比（100 = 1 个逻辑核），来自 /proc/&lt;pid&gt;/stat 差分（应用进程含其线程；PostgreSQL 为全部 postgres 进程合计；k6 为压测进程；sidecar 为 Node 签名进程）；每 2 秒采样。cgroup 配额为 4 核，压测器/侧车/SUT 同机共享，因此 CPU 数值同时包含压测器自身开销。DB 连接数来自 <code>pg_stat_activity</code>；<code>lock_wait</code> 为 <code>wait_event_type='Lock'</code> 会话数。</p>
  <table>
    <tr><th>档位</th><th>窗口</th><th>app CPU avg/max(%)</th><th>app RSS max(MB)</th><th>PG CPU avg/max(%)</th><th>k6 CPU avg/max(%)</th><th>侧车 CPU max(%)</th><th>app 连接 max / active max / lock_wait max</th><th>xact_commit/s</th><th>tup_inserted/s</th><th>可用内存 min(MB)</th></tr>
    {res_md}
  </table>
  <p class="small">注：应用连接池在空闲时也会保留至多 100 条连接（sqlx 池空闲超时较长，且后台 analytics export worker 每 500ms 触发查询）；因此“连接数=100”不等于连接耗尽，判定连接耗尽/池饥饿以 active 占满、应用日志 pool timeout、PG 总连接近上限及其导致的 5xx/超时为准。</p>
</section>

<section id="t7">
  <h2>7. 瓶颈判断（区分实测事实与推断）</h2>
  <h3><span class="tag fact">实测事实</span></h3>
  <ul>
    <li>读 100 并发稳定窗口：{brief(r100)}。资源采样显示 app/PG/k6 各自约 0.8–1.0 核，未出现 PostgreSQL ERROR、锁等待（lock_wait=0）或库存异常。</li>
    <li>读 300 并发：{brief(r300)}。{('命中：' + '；'.join(r300_hits[:3])) if r300_hits else ''}。应用日志出现 <code>pool timed out while waiting for an open connection</code>，看门狗触发并中止，稳定阶段未执行。</li>
    <li>读 500 并发：{brief(r500)}。{('命中：' + '；'.join(r500_hits[:3])) if r500_hits else ''}。同样在预热阶段因连接池超时中止。</li>
    <li>写 100 并发：{brief(w100)}。步骤分解：下单 P95 {fmt_num(((w100 or {}).get('measured',{}).get('latency_ms',{}).get('order') or {}).get('p(95)'),1)} ms、回调 P95 {fmt_num(((w100 or {}).get('measured',{}).get('latency_ms',{}).get('notify') or {}).get('p(95)'),1)} ms、签名侧车 P95 {fmt_num(((w100 or {}).get('measured',{}).get('latency_ms',{}).get('sign') or {}).get('p(95)'),1)} ms；全部 50,330 条链路成功。资源：PG CPU 平均 159%/峰值 226%（约 1.6–2.3 核）、app CPU 平均 85%/峰值 98%、k6 30%、签名侧车 31%，数据库 xact_commit 约 7,457/s、tup_inserted 约 4,136/s、lock_wait 峰值 1、LWLock 等待峰值 24。</li>
    <li>写 300 并发：{brief(w300)}。{('命中：' + '；'.join(w300_hits[:3])) if w300_hits else ''}。失败构成为下单 5xx 111 次 + 回调返回异常标记 18 次（<code>side_effect_failed</code>）；应用日志出现 <code>order database error ... pool timed out</code>，看门狗中止，稳定阶段未执行。</li>
    <li>写 500 并发：{brief(w500)}。{('命中：' + '；'.join(w500_hits[:3])) if w500_hits else ''}。失败构成为下单 5xx 396 次 + 回调 5xx 22 次；大量在途请求被中止（未计入完成迭代）。</li>
    <li>压测运行期间 PostgreSQL 日志无 ERROR/FATAL/PANIC（现有 5 条均为环境初始化或人工核对 SQL 的语句笔误，非应用运行错误）；库存余额表无负值、无 <code>locked &gt; on_hand</code>、无超卖；订单号/下单幂等键/支付交易号无重复；库存流水前后连续、余额与最新流水一致；取消/退款释放核对 5/5 与 2/2 通过。</li>
    <li><b>订单级对账存在 4 项违例：</b>已支付未扣减 {fmt_int(v_missing_deduct)} 单（涉及 45 个 SKU，锁定 {fmt_int(v_missing_deduct)} 件未转扣减）、无主锁定流水 {fmt_int(v_orphan)} 笔（仅 lock、无对应订单，锁定 {fmt_int(v_orphan)} 件）、已支付缺营销入账 {fmt_int(v_missing_growth)} 单、以及上述导致的按 SKU 扣减数量不一致 45 个。全部发生在 2026-12-26 21:06:20–21:06:57（+08）之间的 300/500 中止窗口；21:06:20 之前的完整 100 并发稳定窗口及此前数据中，上述违例均为 0。另有 55 笔待支付（pending_pay）订单按状态机持有锁定 55 件，等待 30 分钟超时任务释放（本次未等待，不属于状态机违例）。</li>
  </ul>
  <h3><span class="tag infer">推断（基于代码路径与观测证据）</span></h3>
  <ul>
    <li><b>主瓶颈是“持连接再取连接”导致的连接池饥饿，而非 PostgreSQL 本身报错。</b>证据：① 读路径 <code>list_products_mp</code> 与 <code>get_product_mp_detail</code> 先 <code>pool.acquire()</code> 持有连接，再调用 <code>fetch_stock</code> → <code>SqlInventoryGateway::available_stock</code> 使用 <code>self.service.pool</code> 另取一条连接（<code>crates/infra/src/product/mp.rs</code>、<code>crates/infra/src/inventory/gateway.rs</code>）；下单则在持有事务连接期间调用分销解析、营销报价与库存锁（各自从池取连接）。② 当同一时刻需要二次取连接的请求数达到池上限（本次 100）时，全部连接被“第一连接”占住，无人能拿到第二连接，只能等待 10s acquire timeout，随后批量 500 —— 这与读 300/500 在预热 10s 后集中出现 5xx、P95≈10s、应用日志集中出现 <code>pool timed out</code> 的现象一致。③ 100 并发时第一波约 90 个两连接请求 &lt; 100，可循环通过；300 并发时远超该阈值故立即饥饿。</li>
    <li><b>次级因素是单机资源竞争与压测器/侧车同机。</b>读 100 稳定时 app+PG+k6 平均合计约 2.4 个逻辑核、写 100 稳定时约 3.1 个（cgroup 配额 4 核，其中写场景 PG 占 1.6 核、app 0.85 核、k6+侧车 0.6 核）；300/500 时 k6 自身 CPU 峰值达 0.8–2.0 核且 RSS 升至 1.2–2.0 GB，会与 SUT 争抢 CPU，放大延迟。因此即使修复连接池饥饿，本次单机数据也不能当作服务端纯净容量上限。</li>
    <li><b>“已支付但副作用未完成”与“无主锁定流水”的根因推断（取消/异常路径非事务原子）：</b>支付回调先提交 <code>orders.status=paid</code> 与 <code>payment</code> 事务，再在事务外执行 <code>drive_paid_side_effects</code>（库存扣减、营销入账、佣金快照）；其中获取连接失败分支直接返回 <code>side_effect_failed</code> 且不写 <code>order_anomaly</code>，客户端断开/请求取消时 handler future 被丢弃也会跳过后续副作用，于是留下已支付未扣减/缺营销入账且无异常记录；下单时 <code>inventory.lock</code> 以独立事务先提交，随后若外层订单事务回滚或请求被取消，释放锁定的补偿未执行，留下无主 lock 流水。此推断与“违例全部集中在 pool timeout + SIGINT 取消在途请求的 300/500 窗口、100 稳定窗口为 0”吻合，可通过修复后复测验证。</li>
    <li><b>首页装修读路径未启用缓存。</b>本次未部署 Redis，<code>/api/page/home</code> 每次请求都会执行多次 DB 查询（渲染 3 个商品货架 + 主题读取）；开启 Redis 后首页装饰读的 DB 压力预计显著下降（需在独立环境复测验证，不做数值承诺）。</li>
    <li><b>写链路步骤延迟构成：</b>下单接口包含事务内多段查询（报价、锁库存、地址、日志等）与订单号生成，回调接口包含验签/解密、状态更新、库存扣减流水与营销/佣金副作用；两者都会随并发上升受连接池与 CPU 制约。30 秒预热/3 分钟稳定在 300/500 档未能完成，故其写容量未知。</li>
  </ul>
</section>

<section id="t8">
  <h2>8. 一致性与对账（实测）</h2>
  <div class="{'okbox' if recon_pass else 'danger'}">
    <b>SQL 核对结论：{pass_checks}/{n_checks} 项通过，{len(fail_checks)} 项违例。</b>
    {'全部通过。' if recon_pass else '违例项：' + '、'.join(f'<code>{esc(x)}</code>' for x in fail_checks) + '。'}
    硬约束类全部通过：<b>无负库存、无 <code>locked &gt; on_hand</code>、无超卖、订单号/下单幂等键/支付交易号无重复、库存流水前后连续、余额与最新流水一致、待支付/取消释放规则正确、退款金额与退款成功记录一致</b>。
    违例集中在订单级对账：已支付未扣减 {fmt_int(v_missing_deduct)} 单（扣减数量差 45 个 SKU）、无主 lock 流水 {fmt_int(v_orphan)} 笔、已支付缺营销入账 {fmt_int(v_missing_growth)} 单；<b>全部位于 300/500 中止窗口（21:06:20–21:06:57 +08）</b>，该窗口前（含 100 并发完整稳定窗口）对应计数均为 {fmt_int(v_pre_deduct)} / {fmt_int(v_pre_orphan)} / {fmt_int(v_pre_growth)}。
    根因归属见第 7 节推断：支付后副作用在支付事务之外执行、缺少取消安全与持久化 outbox；下单锁库存在独立事务提交、外层回滚/取消时无可靠补偿；且 <code>side_effect_failed</code> 路径未写 <code>order_anomaly</code>（当前异常表 0 行）。
  </div>
  <div class="{'okbox' if func_pass else 'danger'}" style="margin-top:10px">
    <b>功能核对（真实接口）：</b>待支付取消 {cancel_pass}/{len(cancel_items)} 通过（下单锁定 +1 → 取消解锁 -1，on_hand 不变，无 deduct）；已支付→发货→确认收货→售后退款 {refund_pass}/{len(refund_items)} 通过（库存保持已扣减不回补、不产生 unlock，退款成功记录金额等于实付，订单转 refunded）。
  </div>
  <div class="note" style="margin-top:10px"><b>其它状态说明：</b>当前库内另有 55 笔 <code>pending_pay</code> 订单（各锁定 1 件，共 55 件），系下单成功但支付回调未完成/被中止的遗留；按状态机其锁定正确，等待 30 分钟超时取消任务释放（本次未等待）。当前 <code>order_anomaly</code> 表 0 行；支付后副作用失败未落异常记录，这也是需修复的审计缺口。</div>
  <div class="note" style="margin-top:10px"><b>集中度与客户端超时重试判断（基于本次实测数据）：</b>55 笔已支付未扣减、17 笔无主锁定、81 笔缺营销入账<strong>全部集中在被中止的约 37 秒窗口（2026-12-26 21:06:20–21:06:57 +08，写 300 中止于 21:06:37、写 500 中止于 21:06:56）</strong>，该窗口之前（含 100 并发完整稳定窗口）对应违例均为 0。<strong>本次压测不支持“与客户端超时重试有关”</strong>：k6 脚本无重试逻辑，写场景单请求超时 20s 且预热中止发生在 13–17s 内（未达 20s 客户端超时），k6 下单/回调网络失败计数为 0，下单幂等键与支付 transaction_id 均无重复；时间分布与看门狗 SIGINT 取消在途请求 + 应用连接池超时的窗口一一对应。真实小程序/网关在超时后重试的路径本次未覆盖，相关代码级确认<strong>标注为待 03 排查</strong>。</div>
  <h3>8.1 SQL 核对明细</h3>
  <table>
    <tr><th>核对项</th><th>违例数</th><th>结果</th></tr>
    {recon_md}
  </table>
  <h3>8.2 数据事实（来自隔离库）</h3>
  <table>
    <tr><th>指标</th><th>值</th></tr>
    {facts_md}
  </table>
  <p class="small">说明：订单总量包含预检/冒烟阶段产生的少量订单；一致性核对覆盖库内全量数据。违例只出现在 21:06:20 之后的 300/500 中止窗口，该时间点（含 100 并发完整稳定窗口）之前对应违例均为 0。</p>
</section>

<section id="t9">
  <h2>9. 下一步建议（按优先级）</h2>
  <ol>
    <li><b>P0 · 消除连接池嵌套获取与池饥饿风险：</b>读路径复用同一数据库连接完成商品与库存查询（或在释放连接后再查库存）；下单事务内避免在持有事务连接时再从池取连接（改为同一事务/同一连接，或显式评估所需连接数并限制并发）。否则在池=100 时，只要瞬时需要二次取连接的请求达到池上限就会出现 10 秒 acquire timeout 与批量 500（本次读/写 300、500 档已复现）。</li>
    <li><b>P0 · 支付后副作用与锁库存补偿必须取消安全、可持久恢复：</b>将“订单已支付 → 库存扣减 / 营销入账 / 佣金快照”改为事务内或 outbox/可靠任务驱动，确保请求取消、进程重启或取连接失败后仍会重试并可在对账中修复；库存锁定与订单落库应同事务或具备可靠补偿/孤儿流水清理；所有失败（含 <code>side_effect_failed</code>）必须落 <code>order_anomaly</code> 并告警。本次 55 笔已支付未扣减、17 笔无主锁定、81 笔缺营销入账均源于此。</li>
    <li><b>P0 · 明确并压测连接池与 PG 参数：</b>代码默认 <code>DATABASE_MAX_CONNECTIONS=10</code>，本次按 100 配置；请按生产实例规格、最大并发与每请求连接占用确定 pool 与 <code>max_connections</code>，并配合更短的 acquire timeout + 快速失败/降级，避免请求堆积 10 秒放大故障。</li>
    <li><b>P1 · 为装修/首页读启用 Redis 缓存并做热点隔离：</b>当前未部署 Redis 时缓存为 Noop，首页每次请求直查数据库；上线前应配置 Redis 并复测首页读吞吐与 DB 压力。</li>
    <li><b>P1 · 分离压测器与模拟支付侧车：</b>下次压测将 k6 与微信支付平台签名侧车部署到独立主机/容器，避免与 SUT 争抢 4 核配额；补充逐步 ramp、混合读写、长稳（≥30–60 分钟）、热点 SKU 更集中与故障注入（断连/取消/SIGINT）场景，再给出可对外承诺的容量。</li>
    <li><b>P2 · 审查后台任务对连接池的占用：</b>采样中观察到 analytics export worker（每 500ms）与空闲连接保留使连接池常驻接近 100 条；建议评估后台任务与主链路的连接隔离/并发上限，避免主链路突发时被后台任务挤占。</li>
    <li><b>发布前：</b>以上修改与复测完成前，不建议在 300+ 并发场景直接放量；正式发布仍需按流程单独取得授权与灰度/回滚预案。</li>
  </ol>
</section>

<section id="t10">
  <h2>10. 局限、未验证项与口径声明</h2>
  <ul>
    <li><b>单机沙箱：</b>4 vCPU 配额、约 9 GiB 内存；k6、3 个 Node 签名侧车、shop-api、PostgreSQL 同机竞争；PostgreSQL 为本地默认参数（非生产规格），无高可用/代理/连接池中间件。所有数值仅作容量参考，不代表生产环境。</li>
    <li><b>未启用/模拟项：</b>未部署 Redis（装修/分析缓存降级直读 DB）；OSS 使用不可达占位（压测读路径不访问 OSS）；微信登录、微信支付与支付回调签名均为本地 mock（按官方 v3 协议格式签名/加密，非真实微信平台/商户）；佣金使用 mock（04 尚未实现）；无真实外网、无 TLS、无网关/限流。</li>
    <li><b>覆盖范围：</b>仅压测了首页装修、分类商品列表、商品详情三类读接口与“下单→支付回调→扣减”写链路；未覆盖后台接口、优惠券/积分/分销分享、售后高并发、搜索、导出等；写场景 SKU 分布（70% 集中 20 个热 SKU）为合成模型。</li>
    <li><b>未取得的结论：</b>读、写 300 与 500 并发档均在预热阶段触发停止线而中止，未执行稳定阶段，因此不对其稳定容量做任何推断性数值承诺。对账违例发生在 300/500 档由看门狗 SIGINT 中止在途请求及连接池超时的窗口内；其中“请求取消/断开导致已提交状态后副作用缺失”的风险在真实客户端断连、网关超时或实例退出时同类存在（推断），但本次未做独立的故障注入验证。</li>
    <li><b>实测 vs 推断：</b>第 4/6/8 节数值、日志证据、对账结果均为实测；第 7 节标注“推断”的根因解释与第 9 节建议为基于代码与观测的分析，需通过修复与独立复测验证。</li>
  </ul>
</section>

<section>
  <h2>11. 交付物与原始数据</h2>
  <ul>
    <li><code>report.html</code>（本文件，图表已内嵌）、<code>report.md</code>（Markdown 版）</li>
    <li><code>charts/</code>：7 张 PNG 趋势/对比图</li>
    <li><code>raw/&lt;scenario&gt;_&lt;vus&gt;/</code>：k6 <code>summary.json</code>、<code>warmup_summary.json</code>、<code>meta.json</code>（停止线/阶段/峰值）、<code>samples.jsonl</code>（每 2 秒应用/PG/k6 资源采样）、预热与稳定日志</li>
    <li><code>raw/reconciliation.json</code>、<code>raw/functional_checks.json</code>、<code>raw/baseline.json</code>、<code>raw/report_data.json</code>、<code>raw/evidence/</code> 错误摘录</li>
    <li><code>scripts/</code>：k6 读/写脚本、本地签名侧车、分段执行与看门狗、监控、造数、核对与报告生成脚本（供复现；不改产品代码）</li>
  </ul>
  <p class="small">边界声明：本次仅在本机隔离环境（127.0.0.1）执行；未对生产或他人环境施压，未修改产品代码/迁移/文档，未提交、推送或发布，未开通付费资源，未读取其他团队数据或凭据。</p>
</section>

<footer>Hope Rust 商城 · S11 主链路压测 · main @ {esc(commit_short)} · 生成于 {esc(gen_time)} · 单机沙箱实测，仅作容量参考</footer>
</div>
</body>
</html>
"""

    # ---------- Markdown version ----------
    md = f"""# Hope Rust 商城主链路压测报告（本地隔离环境）

- 被测版本：`main` / commit `{baseline['git_commit']}`（分支 `{baseline['git_branch']}`；未改产品代码、未提交/推送/发布）
- shop-api release 二进制 SHA-256：`{baseline['shop_api_sha256']}`
- 生成时间：{gen_time}
- **单机沙箱声明**：4 vCPU 配额 / 约 9 GiB；k6、模拟支付签名侧车、shop-api、PostgreSQL 同机；未部署 Redis；本地 mock 登录/支付；**结论仅作容量参考，不代表生产**。

## 结论摘要

- **总体判定：不通过**（读/写 300、500 档触发停止线中止；订单级对账存在 4 项违例；仅 100 并发档完成稳定窗口且无错误）。
- 读 100 并发（稳定 3 分钟）：{brief(r100)}
- 读 300 并发：{brief(r300)}；命中：{'；'.join(r300_hits[:3]) if r300_hits else '—'}
- 读 500 并发：{brief(r500)}；命中：{'；'.join(r500_hits[:3]) if r500_hits else '—'}
- 写 100 并发：{brief(w100)}（50,330 条链路全部成功；下单 P95 {fmt_num(((w100 or {}).get('measured',{}).get('latency_ms',{}).get('order') or {}).get('p(95)'),1)} ms，回调 P95 {fmt_num(((w100 or {}).get('measured',{}).get('latency_ms',{}).get('notify') or {}).get('p(95)'),1)} ms）
- 写 300 并发：{brief(w300)}；命中：{'；'.join(w300_hits[:3]) if w300_hits else '—'}
- 写 500 并发：{brief(w500)}；命中：{'；'.join(w500_hits[:3]) if w500_hits else '—'}
- 一致性核对：SQL {pass_checks}/{n_checks} 项通过、{len(fail_checks)} 项违例（已支付未扣减 {fmt_int(v_missing_deduct)} 单、无主锁定流水 {fmt_int(v_orphan)} 笔、已支付缺营销入账 {fmt_int(v_missing_growth)} 单、SKU 扣减数量不一致 45 个；全部位于 300/500 中止窗口，100 稳定窗口内 0 违例）；硬约束（无负库存/超卖/订单号重复/锁定超限/流水断裂）全部通过；取消释放 {cancel_pass}/{len(cancel_items)}、退款核对 {refund_pass}/{len(refund_items)} 通过。

## 1. 环境与造数（实测）

- 主机：{baseline['os']}，内核 {baseline['kernel']}，nproc {baseline['nproc_visible']}，cgroup CPU 配额 `{baseline['cgroup_cpu_max']}`（4 核），内存约 9 GiB。
- 数据库：{baseline['postgres_version']}；全新隔离库 `hope_perf`（127.0.0.1:55432）；`perf_migrator`（DDL）与 `perf_app`（仅 DML，已验证不能 CREATE TABLE）分离；全量 13 个迁移成功（98 张表/视图）。
- PostgreSQL：`max_connections=400`、`shared_buffers=2GB`、`effective_cache_size=4GB`、`work_mem=16MB`、`maintenance_work_mem=512MB`、`max_wal_size=8GB`、`checkpoint_timeout=15min`、`synchronous_commit=on`。
- shop-api：release 二进制（rustc {baseline['rustc']}），单实例 127.0.0.1:18500；`DATABASE_MAX_CONNECTIONS=100`（代码默认 10）、`DATABASE_ACQUIRE_TIMEOUT_SECS=10`。
- 适配器：`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`MARKETING_ADAPTER=internal`、`COMMISSION_ADAPTER=mock`（04 未实现，避免外网）、`DISTRIBUTION_WECHAT_ADAPTER=mock`；`REDIS_URL` 未设置（NoopCache 直读 DB）；OSS 占位不可达、读路径不访问。
- 压测：{baseline['k6_version']}；Node {baseline['node_version']} 运行 3 个本地签名侧车（仅用内置 mock 测试密钥）。
- 造数：500 在售商品 / 2,000 SKU / 每 SKU 库存 100,000（创建接口初始库存上限 999，其余经真实入库单接口补齐）；10 个二级分类；1,000 个 C 端用户与可用令牌及默认地址（mock 登录接口）；首页装修 v2（公告 + 3 个商品货架，约 14 KB）；种子超管按 e2e README SQL 写入并真实登录验证。

## 2. 负载模型

- 读：闭合常量 VU；首页装修 : 分类列表 : 商品详情 = 1 : 3 : 6；思考时间 50 ms；100/300/500 VU；预热 30s（独立、丢弃）+ 稳定 180s（独立、结果）；单档护栏 285s。
- 写：闭合常量 VU；真实接口下单（锁库存）→ 本地模拟微信支付平台签名 → 真实 `/mp/payments/wechat/notify`（验签/解密/状态机/扣减与支付后副作用）；70% 下单落在 20 个热 SKU、30% 均匀 2,000 SKU；qty=1；每 VU 独立用户+令牌、唯一 nonce 与 transaction_id；思考时间 300 ms；阶段同读。
- 错峰：每 VU 首次请求 3 秒内均匀错峰，避免同步尖峰；稳定窗口含该启动期（QPS 偏保守约 1%）。
- 停止线：错误率 >5%、P95 >5s、数据库报错或连接耗尽、库存负值/超卖/订单号重复、单档 >5 分钟。k6 阈值 `abortOnFail` + 外部看门狗（每 2s 检查 PG/应用日志、连接池 active、库存约束），触发即 SIGINT 中止并记录。

## 3. 结果总表（实测）

| 场景 | 并发 | 测量阶段 | 时长(s) | 样本量 | QPS / 链/s | P50 / P95 / P99 (ms) | 错误率 | 4xx / 5xx / 网络 | 判定 | 停止线命中 |
|---|---|---|---|---|---|---|---|---|---|---|
{overview_md}

### 3.1 读场景分端点

| 并发 | 阶段 | 端点 | 请求数 | QPS | P50 / P95 / P99 (ms) | 错误数 |
|---|---|---|---|---|---|---|
{read_ep_md}

### 3.2 写场景链路步骤

| 并发 | 阶段 | 迭代数 | 成功 | 失败 | 下单 P50/P95/P99 | 回调 P50/P95/P99 | 链路 P50/P95/P99 | 失败分类 |
|---|---|---|---|---|---|---|---|---|
{write_step_md}

### 3.3 停止线触发记录

| 档位 | 退出码/阶段 | 触发原因 | 证据 | 触发时间(UTC) |
|---|---|---|---|---|
{trigger_md}

## 4. 图表

![读场景吞吐与延迟](charts/fig_read_qps_latency.png)

![读场景趋势](charts/fig_read_trend.png)

![写场景吞吐与延迟](charts/fig_write_qps_latency.png)

![写场景趋势](charts/fig_write_trend.png)

![写场景步骤延迟](charts/fig_write_steps.png)

![资源观测](charts/fig_resources.png)

![结果分布](charts/fig_status_distribution.png)

## 5. 资源观测（实测）

| 档位 | 窗口 | app CPU avg/max(%) | app RSS max(MB) | PG CPU avg/max(%) | k6 CPU avg/max(%) | 侧车 CPU max(%) | app 连接/active/lock_wait max | xact_commit/s | tup_inserted/s | 可用内存 min(MB) |
|---|---|---|---|---|---|---|---|---|---|---|
{res_md}

## 6. 瓶颈判断

**实测事实**

- 读 100 稳定：{brief(r100)}（app/PG/k6 平均约 0.8 核各；lock_wait=0）。
- 读 300：{brief(r300)}；应用日志出现 `pool timed out while waiting for an open connection`，看门狗中止，稳定阶段未执行；5xx 50 次 + 响应体业务校验失败 97 次（库存降级/连接异常）。
- 读 500：{brief(r500)}；同样因连接池超时中止；5xx 290 次 + 响应体校验失败 100 次。
- 写 100：{brief(w100)}；PG CPU 平均 159%/峰值 226%、app 85%/98%、k6 30%、侧车 31%；xact_commit 7,457/s、tup_inserted 4,136/s、lock_wait 峰值 1、LWLock 等待峰值 24。
- 写 300：{brief(w300)}；失败=下单 5xx 111 + 回调异常标记 18（side_effect_failed）；日志 `order database error ... pool timed out`。
- 写 500：{brief(w500)}；失败=下单 5xx 396 + 回调 5xx 22；大量在途请求被中止。
- 运行期 PG 日志无 ERROR/FATAL/PANIC；硬约束无负库存/超卖/锁定超限/订单号重复/流水断裂；取消/退款功能核对通过。
- 订单级对账违例 4 项：已支付未扣减 {fmt_int(v_missing_deduct)} 单（45 SKU）、无主锁定流水 {fmt_int(v_orphan)} 笔、已支付缺营销入账 {fmt_int(v_missing_growth)} 单、SKU 扣减数量不一致 45；全部在 21:06:20–21:06:57 中止窗口，此前（含 100 稳定窗口）均为 0。另有 55 笔 pending_pay 遗留锁定 55 件（超时任务未等待）。

**推断**

- 主因推断为“持连接再取连接”导致连接池饥饿：读路径 `list_products_mp` / `get_product_mp_detail` 持有连接期间调用 `fetch_stock` → `SqlInventoryGateway::available_stock` 再从池取第二条连接；下单在事务连接持有期间调用分销解析、营销报价、库存锁等再取连接。当瞬时需要第二连接的请求数达到池上限 100 时，全部连接被第一连接占住 → 10s acquire timeout → 批量 500，与 300/500 预热 10s 后集中出现 5xx、P95≈10s 的现象一致。
- 订单级违例推断源于取消/异常路径非原子：支付回调提交 paid 后再在事务外执行扣减/营销/佣金副作用，取连接失败直接返回 `side_effect_failed` 且不写 `order_anomaly`，客户端断开时 handler future 被丢弃也会跳过副作用；下单锁库存为独立事务先提交，外层回滚/取消时补偿未执行 → 无主 lock 流水。与违例全部集中于中止窗口吻合。
- 次级因素：单机 4 核配额下 k6/侧车与 SUT 争抢 CPU（读 100 稳定约 2.4 核、写 100 稳定约 3.1 核；500 档 k6 RSS 1.2–2.0GB），放大延迟；因此即使修复池饥饿，本次数值也不能作为服务端纯净容量。
- 未部署 Redis 导致首页装修每次直查 DB 多次；开启缓存预计可降低 DB 压力（需复测确认）。

## 7. 一致性与对账

- SQL 核对：{pass_checks}/{n_checks} 通过，{len(fail_checks)} 项违例（`{'`, `'.join(fail_checks) if fail_checks else '无'}`）；硬约束（无负库存/超卖/订单号重复/锁定超限/流水断裂/退款金额一致）全部通过；违例仅订单级对账且全部位于 300/500 中止窗口（窗口前 0 违例）。
- 功能核对：待支付取消 {cancel_pass}/{len(cancel_items)} 通过；已支付→发货→确认收货→售后退款 {refund_pass}/{len(refund_items)} 通过（退款不回补库存、不产生 unlock，退款金额与实付一致）。
- 集中度与客户端超时重试：55 笔已支付未扣减、17 笔无主锁定、81 笔缺营销入账全部集中在 2026-12-26 21:06:20–21:06:57 +08（约 37 秒，写 300 中止于 21:06:37、写 500 中止于 21:06:56），此前（含 100 并发稳定窗口）为 0。本次 k6 无重试逻辑、写场景客户端超时 20s 而预热在 13–17s 内已被看门狗中止、网络失败计数为 0、nonce/transaction_id 无重复，因此本次数据不支持“客户端超时重试导致”；时间上与停止线 SIGINT 取消在途请求 + 连接池超时吻合。真实客户端/网关超时重试路径本次未覆盖，标注为**待 03 排查**。

| 核对项 | 违例数 | 结果 |
|---|---|---|
{recon_md}

| 数据事实 | 值 |
|---|---|
{facts_md}

## 8. 下一步建议

1. **P0** 消除读路径与下单事务内“持连接再取连接”的嵌套获取，避免池饥饿与 10s 超时（池=100 时瞬时二次取连接达到上限即可复现）。
2. **P0** 支付后副作用与锁库存补偿改为事务内或 outbox/可靠任务，确保请求取消/断连/取连接失败后可恢复；所有失败必须写 `order_anomaly` 并告警；清理孤儿锁定与前缀遗留。
3. **P0** 按生产规格明确 `DATABASE_MAX_CONNECTIONS`（默认仅 10）与 PG `max_connections`、acquire timeout，并增加快速失败/降级。
4. **P1** 启用 Redis 缓存首页装修读；评估后台 analytics export worker 对连接池的占用隔离。
5. **P1** 将 k6 与模拟支付签名侧车迁出 SUT 主机后复测；补充 ramp/混合读写/长稳/热点 SKU/断连取消故障注入，再确定生产容量。
6. 发布前需完成上述修复与独立复测，并另行取得发布授权。

## 9. 局限与未验证

- 单机沙箱（4 vCPU 配额、9 GiB），压测器/侧车/SUT 同机，非生产规格；数值仅作容量参考。
- 未部署 Redis；OSS 用不可达占位但读路径不访问；微信登录/支付/回调签名与佣金均为本地 mock（非真实微信平台/商户）。
- 只覆盖首页装修/分类列表/商品详情读与下单→回调→扣减写链路；未覆盖后台、优惠券/积分/分销分享、售后高并发、搜索、导出、混合读写、长稳与故障注入。
- 读/写 300、500 档在预热阶段触发停止线中止，未取得其稳定阶段容量数据。
- 第 4/5/7 节数值与证据为实测；第 6 节根因解释与第 8 节建议为基于代码与观测的推断，需修复后复测验证。

## 10. 交付物

- `report.html`、`report.md`、`charts/*.png`、`raw/<scenario>_<vus>/*`（summary/warmup_summary/meta/samples/logs）、`raw/reconciliation.json`、`raw/functional_checks.json`、`raw/baseline.json`、`raw/report_data.json`、`raw/evidence/`、`scripts/`。
- 边界：仅本机隔离环境 127.0.0.1；未对生产或他人环境施压；未改产品代码/迁移/文档；未提交/推送/发布；未开通付费资源。
"""

    for out_dir in [OUT_WORKSPACE, OUT_USER]:
        out_dir.mkdir(parents=True, exist_ok=True)
        (out_dir / "report.html").write_text(html, encoding="utf-8")
        (out_dir / "report.md").write_text(md, encoding="utf-8")
        charts_dir = out_dir / "charts"
        charts_dir.mkdir(exist_ok=True)
        for png in sorted(ANALYSIS.glob("fig_*.png")):
            shutil.copy2(png, charts_dir / png.name)
        raw_dir = out_dir / "raw"
        if raw_dir.exists():
            shutil.rmtree(raw_dir)
        raw_dir.mkdir(parents=True)
        for scenario in ["read", "write"]:
            for vus in [100, 300, 500]:
                src = WORK / "tiers" / f"{scenario}_{vus}"
                if not src.exists():
                    continue
                dst = raw_dir / f"{scenario}_{vus}"
                dst.mkdir(parents=True)
                for fn in ["meta.json", "summary.json", "warmup_summary.json", "samples.jsonl", "warmup.log", "steady.log"]:
                    if (src / fn).exists():
                        shutil.copy2(src / fn, dst / fn)
        for fn in ["reconciliation.json", "functional_checks.json", "report_data.json"]:
            if (WORK / fn).exists():
                shutil.copy2(WORK / fn, raw_dir / fn)
        shutil.copy2(WORK / "baseline.json", raw_dir / "baseline.json")
        if (WORK / "seed_meta.json").exists():
            shutil.copy2(WORK / "seed_meta.json", raw_dir / "seed_meta.json")
        ev = raw_dir / "evidence"
        ev.mkdir(exist_ok=True)
        try:
            lines = Path("/tmp/perf-logs/shop-api.log").read_text(errors="replace")
            import re
            clean = re.sub(r"\x1b\[[0-9;]*m", "", lines)
            err_lines = [l for l in clean.splitlines() if "ERROR" in l or "pool timed out" in l]
            (ev / "app_errors_excerpt.log").write_text("\n".join(err_lines[:300]) + ("\n...\n" + "\n".join(err_lines[-100:]) if len(err_lines) > 400 else ""), encoding="utf-8")
            pg_lines = Path("/tmp/perf-logs/postgres.log").read_text(errors="replace").splitlines()
            pg_err = [l for l in pg_lines if any(k in l for k in ("ERROR:", "FATAL:", "PANIC:"))]
            (ev / "pg_errors_excerpt.log").write_text("\n".join(pg_err) if pg_err else "(no PostgreSQL ERROR/FATAL/PANIC lines)\n", encoding="utf-8")
        except Exception as exc:
            (ev / "evidence_note.txt").write_text(str(exc))
        scripts_dir = out_dir / "scripts"
        if scripts_dir.exists():
            shutil.rmtree(scripts_dir)
        scripts_dir.mkdir()
        for fn in ["read_test.js", "write_test.js", "sign_server.mjs", "run_tier.py", "seed_data.mjs", "seed_admin.py",
                   "functional_checks.py", "reconcile.py", "analyze.py", "make_report.py", "env.sh", "baseline.json"]:
            p = WORK / fn
            if p.exists():
                shutil.copy2(p, scripts_dir / fn)
    print("report written to", OUT_WORKSPACE, "and", OUT_USER)


if __name__ == "__main__":
    write_outputs()
