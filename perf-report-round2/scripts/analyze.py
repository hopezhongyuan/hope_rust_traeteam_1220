#!/usr/bin/env python3
"""Collect tier summaries, samples and reconciliation into report_data.json + PNG charts."""
import json
import os
from datetime import datetime, timezone
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np

WORK = Path("/tmp/perf-work2")
TIERS = WORK / "tiers"
OUT_DIR = Path("/tmp/perf-work2/analysis")
OUT_DIR.mkdir(parents=True, exist_ok=True)

plt.rcParams.update({
    "figure.dpi": 130,
    "font.size": 9,
    "axes.grid": True,
    "grid.alpha": 0.3,
    "axes.spines.top": False,
    "axes.spines.right": False,
})

LABELS = {
    ("read", 100): "Read 100", ("read", 300): "Read 300", ("read", 500): "Read 500",
    ("write", 100): "Write 100", ("write", 300): "Write 300", ("write", 500): "Write 500",
}


def metric_values(summary, name):
    if not summary:
        return {}
    m = summary.get("metrics", {}).get(name)
    if not m:
        return {}
    return m.get("values", {}) or {}


def val(summary, name, stat, default=None):
    v = metric_values(summary, name).get(stat)
    return default if v is None else v


def load_json(path):
    return json.loads(Path(path).read_text()) if Path(path).exists() else None


def parse_tier(scenario, vus):
    d = TIERS / f"{scenario}_{vus}"
    meta = load_json(d / "meta.json") or {}
    steady = load_json(d / "summary.json")
    warm = load_json(d / "warmup_summary.json")
    rows = [json.loads(l) for l in (d / "samples.jsonl").read_text().splitlines() if l.strip()] if (d / "samples.jsonl").exists() else []

    triggered = bool(meta.get("triggered"))
    steady_ran = steady is not None
    active_summary = steady if steady_ran else warm
    phase_label = "steady" if steady_ran else "warmup"
    duration_ms = active_summary.get("state", {}).get("testRunDurationMs", 0) if active_summary else 0
    duration_s = duration_ms / 1000.0 if duration_ms else 0.0

    out = {
        "scenario": scenario,
        "vus": vus,
        "label": LABELS[(scenario, vus)],
        "triggered": triggered,
        "trigger_reasons": meta.get("trigger_reasons", []),
        "watchdog_triggers": meta.get("watchdog_triggers", []),
        "steady_ran": steady_ran,
        "steady_skipped": bool(meta.get("steady_skipped")),
        "measured_phase": phase_label,
        "duration_s": round(duration_s, 2),
        "phase_exits": [p.get("exit_code") for p in meta.get("phases", [])],
        "phases": [
            {
                "phase": p.get("phase"),
                "wall_s": p.get("wall_s"),
                "exit_code": p.get("exit_code"),
                "aborted_by_watchdog": p.get("aborted_by_watchdog"),
                "threshold_hits": p.get("threshold_hits", []),
            }
            for p in meta.get("phases", [])
        ],
        "warmup": None,
        "steady": None,
    }

    def summarize(summary):
        if not summary:
            return None
        dur = summary.get("state", {}).get("testRunDurationMs", 0) / 1000.0
        if scenario == "read":
            total = val(summary, "req_total", "count", 0) or 0
            err_rate = val(summary, "read_error_rate", "rate", 0.0) or 0.0
            res = {
                "requests": int(total),
                "duration_s": round(dur, 2),
                "qps": round((val(summary, "req_total", "rate", 0.0) or 0.0), 2),
                "error_rate": round(err_rate, 6),
                "errors": int(val(summary, "err_total", "count", 0) or 0),
                "status_2xx": int(val(summary, "status_2xx", "count", 0) or 0),
                "status_4xx": int(val(summary, "status_4xx", "count", 0) or 0),
                "status_5xx": int(val(summary, "status_5xx", "count", 0) or 0),
                "network_errors": int(val(summary, "err_network", "count", 0) or 0),
                "body_invalid": int(val(summary, "err_body_invalid", "count", 0) or 0),
                "latency_ms": {
                    stat: round(float(val(summary, "dur_all", stat, 0.0) or 0.0), 3)
                    for stat in ["avg", "med", "p(90)", "p(95)", "p(99)", "max"]
                },
                "endpoints": {},
            }
            for ep in ["home", "list", "detail"]:
                res["endpoints"][ep] = {
                    "requests": int(val(summary, f"req_{ep}", "count", 0) or 0),
                    "qps": round(float(val(summary, f"req_{ep}", "rate", 0.0) or 0.0), 2),
                    "errors": int(val(summary, f"err_{ep}", "count", 0) or 0),
                    "latency_ms": {
                        stat: round(float(val(summary, f"dur_{ep}", stat, 0.0) or 0.0), 3)
                        for stat in ["avg", "med", "p(90)", "p(95)", "p(99)"]
                    },
                }
            return res
        else:
            iters = int(val(summary, "write_iterations", "count", 0) or 0)
            ok = int(val(summary, "write_success", "count", 0) or 0)
            fail = int(val(summary, "write_fail", "count", 0) or 0)
            res = {
                "iterations": iters,
                "success": ok,
                "fail": fail,
                "duration_s": round(dur, 2),
                "orders_per_s": round(float(val(summary, "write_iterations", "rate", 0.0) or 0.0), 2),
                "success_per_s": round(float(val(summary, "write_success", "rate", 0.0) or 0.0), 2),
                "error_rate": round(float(val(summary, "write_error_rate", "rate", 0.0) or 0.0), 6),
                "failures": {
                    "order_4xx": int(val(summary, "fail_order_4xx", "count", 0) or 0),
                    "order_5xx": int(val(summary, "fail_order_5xx", "count", 0) or 0),
                    "order_network": int(val(summary, "fail_order_network", "count", 0) or 0),
                    "order_body": int(val(summary, "fail_order_body", "count", 0) or 0),
                    "sign_sidecar": int(val(summary, "fail_sign_sidecar", "count", 0) or 0),
                    "notify_4xx": int(val(summary, "fail_notify_4xx", "count", 0) or 0),
                    "notify_5xx": int(val(summary, "fail_notify_5xx", "count", 0) or 0),
                    "notify_network": int(val(summary, "fail_notify_network", "count", 0) or 0),
                    "notify_body": int(val(summary, "fail_notify_body", "count", 0) or 0),
                    "notify_anomaly": int(val(summary, "notify_anomaly", "count", 0) or 0),
                },
                "latency_ms": {},
            }
            for name in ["write_order_ms", "write_notify_ms", "write_sign_ms", "write_chain_ms", "write_sut_ms"]:
                res["latency_ms"][name.replace("write_", "").replace("_ms", "")] = {
                    stat: round(float(val(summary, name, stat, 0.0) or 0.0), 3)
                    for stat in ["avg", "med", "p(90)", "p(95)", "p(99)", "max"]
                }
            return res

    out["warmup"] = summarize(warm)
    out["steady"] = summarize(steady)
    out["measured"] = out["steady"] if steady_ran else out["warmup"]

    # buckets (10s windows). Read: b_XX_*, Write: w_XX_*.
    prefix = "b_" if scenario == "read" else "w_"
    buckets = []
    if active_summary:
        for i in range(20):
            total = int(val(active_summary, f"{prefix}{i:02d}_total", "count", 0) or 0)
            errors = int(val(active_summary, f"{prefix}{i:02d}_error", "count", 0) or 0)
            ms = metric_values(active_summary, f"{prefix}{i:02d}_ms")
            if total == 0 and i * 10 >= duration_s:
                continue
            buckets.append({
                "index": i,
                "start_s": i * 10,
                "count": total,
                "errors": errors,
                "per_s": round(total / 10.0, 2),
                "error_rate": round(errors / total, 6) if total else 0.0,
                "p95": round(float(ms.get("p(95)", 0.0)), 3) if ms else 0.0,
                "p99": round(float(ms.get("p(99)", 0.0)), 3) if ms else 0.0,
                "avg": round(float(ms.get("avg", 0.0)), 3) if ms else 0.0,
            })
    out["buckets"] = buckets

    # resource samples (use steady samples if present else warmup)
    phase_wanted = "steady" if steady_ran else "warmup"
    ps = [r for r in rows if r.get("phase") == phase_wanted]
    if not ps:
        ps = rows
    def series(key):
        return [r[key] for r in ps if isinstance(r.get(key), (int, float))]

    res = {}
    for key in [
        "app_cpu_pct", "pg_cpu_pct", "k6_cpu_pct", "sign_cpu_pct", "sys_cpu_pct",
        "app_rss_mb", "k6_rss_mb", "pg_conns_total", "pg_conns_app", "app_active",
        "app_idle", "app_idle_tx", "lock_wait", "lwlock_wait", "io_wait", "active_wait",
        "slow_active", "mem_available_mb", "load1", "redis_cpu_pct", "redis_rss_mb",
        "redis_keys", "redis_clients", "redis_ops_per_sec",
    ]:
        vals = series(key)
        if vals:
            res[key] = {
                "avg": round(float(np.mean(vals)), 2),
                "max": round(float(np.max(vals)), 2),
                "min": round(float(np.min(vals)), 2),
            }
    # DB counter deltas per second
    for key in ["xact_commit", "xact_rollback", "tup_inserted", "tup_updated", "tup_deleted",
                "blks_hit", "blks_read", "temp_bytes", "deadlocks", "conflicts",
                "redis_hits", "redis_misses", "redis_commands_total"]:
        pts = [(r.get("ts"), r.get(key)) for r in ps if isinstance(r.get(key), (int, float))]
        if len(pts) >= 2:
            t0 = datetime.fromisoformat(pts[0][0]).timestamp()
            t1 = datetime.fromisoformat(pts[-1][0]).timestamp()
            dt = max(0.001, t1 - t0)
            res[f"{key}_per_s"] = round((pts[-1][1] - pts[0][1]) / dt, 2)
            res[f"{key}_delta"] = int(pts[-1][1] - pts[0][1])
    out["resources"] = res
    out["resource_phase"] = phase_wanted
    return out


def chart_read(tiers):
    r = [t for t in tiers if t["scenario"] == "read"]
    labels = [t["label"].replace("Read ", "") + " VU" + ("*" if t["triggered"] else "") for t in r]
    x = np.arange(len(r))
    fig, axes = plt.subplots(1, 2, figsize=(10, 3.8))
    qps = [(t["measured"] or {}).get("qps", 0) for t in r]
    axes[0].bar(x, qps, color=["#2b6cb0" if not t["triggered"] else "#c53030" for t in r])
    axes[0].set_xticks(x); axes[0].set_xticklabels(labels)
    axes[0].set_title("Read scenario: throughput (req/s)")
    axes[0].set_ylabel("req/s")
    for i, q in enumerate(qps):
        axes[0].text(i, q, f"{q:.0f}", ha="center", va="bottom", fontsize=8)
    for stat, style, color in [("med", "-o", "#2f855a"), ("p(95)", "-s", "#dd6b20"), ("p(99)", "-^", "#c53030")]:
        ys = [((t["measured"] or {}).get("latency_ms", {}).get(stat, 0) or 0) for t in r]
        axes[1].plot(x, ys, style, color=color, label=stat if stat != "med" else "P50", linewidth=1.8)
    axes[1].set_yscale("log")
    axes[1].set_xticks(x); axes[1].set_xticklabels(labels)
    axes[1].set_title("Read scenario: latency (ms, log scale)")
    axes[1].set_ylabel("ms")
    axes[1].legend(fontsize=8)
    fig.text(0.01, 0.01, "* tier aborted by stop condition (partial/warmup window shown)", fontsize=7, color="#666")
    fig.tight_layout(rect=[0, 0.03, 1, 1])
    fig.savefig(OUT_DIR / "fig_read_qps_latency.png")
    plt.close(fig)


def chart_write(tiers):
    w = [t for t in tiers if t["scenario"] == "write"]
    labels = [t["label"].replace("Write ", "") + " VU" + ("*" if t["triggered"] else "") for t in w]
    x = np.arange(len(w))
    fig, axes = plt.subplots(1, 2, figsize=(10, 3.8))
    qps = [(t["measured"] or {}).get("orders_per_s", 0) for t in w]
    okq = [(t["measured"] or {}).get("success_per_s", 0) for t in w]
    axes[0].bar(x - 0.18, qps, width=0.36, color="#2b6cb0", label="attempted order chains/s")
    axes[0].bar(x + 0.18, okq, width=0.36, color="#38a169", label="successful chains/s")
    axes[0].set_xticks(x); axes[0].set_xticklabels(labels)
    axes[0].set_title("Write scenario: throughput (order chains/s)")
    axes[0].legend(fontsize=8)
    for i, q in enumerate(okq):
        axes[0].text(i, max(qps[i], q), f"{q:.0f}", ha="center", va="bottom", fontsize=8)
    for name, color in [("order", "#2b6cb0"), ("notify", "#805ad5"), ("chain", "#dd6b20")]:
        ys = [((t["measured"] or {}).get("latency_ms", {}).get(name, {}) or {}).get("p(95)", 0) or 0 for t in w]
        axes[1].plot(x, ys, "-o", color=color, label=f"{name} P95", linewidth=1.8)
    axes[1].set_yscale("log")
    axes[1].set_xticks(x); axes[1].set_xticklabels(labels)
    axes[1].set_title("Write scenario: P95 latency (ms, log scale)")
    axes[1].legend(fontsize=8)
    fig.text(0.01, 0.01, "* tier aborted by stop condition (partial/warmup window shown)", fontsize=7, color="#666")
    fig.tight_layout(rect=[0, 0.03, 1, 1])
    fig.savefig(OUT_DIR / "fig_write_qps_latency.png")
    plt.close(fig)


def chart_trend(tiers, scenario, out_name):
    subset = [t for t in tiers if t["scenario"] == scenario]
    fig, axes = plt.subplots(1, 2, figsize=(10, 3.8))
    colors = {100: "#2b6cb0", 300: "#dd6b20", 500: "#c53030"}
    for t in subset:
        b = [x for x in t["buckets"] if x["count"] > 0]
        if not b:
            continue
        xs = [x["start_s"] + 5 for x in b]
        qps = [x["per_s"] for x in b]
        p95 = [x["p95"] for x in b]
        lbl = f"{t['vus']} VU" + (" (aborted)" if t["triggered"] else "")
        axes[0].plot(xs, qps, "-o", markersize=3, color=colors.get(t["vus"], "#666"), label=lbl)
        axes[1].plot(xs, p95, "-o", markersize=3, color=colors.get(t["vus"], "#666"), label=lbl)
    axes[0].set_title(f"{scenario.title()} scenario: throughput by 10s bucket")
    axes[0].set_xlabel("seconds from run start"); axes[0].set_ylabel("req/s" if scenario == "read" else "chains/s")
    axes[0].legend(fontsize=8)
    axes[1].set_title(f"{scenario.title()} scenario: P95 latency by 10s bucket")
    axes[1].set_xlabel("seconds from run start"); axes[1].set_ylabel("ms (log scale)")
    axes[1].set_yscale("log")
    axes[1].legend(fontsize=8)
    fig.text(0.01, 0.01, "Steady run buckets (0-180s); warmup is a separate 30s run and not shown.", fontsize=7, color="#666")
    fig.tight_layout(rect=[0, 0.03, 1, 1])
    fig.savefig(OUT_DIR / out_name)
    plt.close(fig)


def chart_resources(tiers):
    labels = [t["label"] + ("*" if t["triggered"] else "") for t in tiers]
    x = np.arange(len(tiers))
    fig, axes = plt.subplots(2, 2, figsize=(11, 6.4))
    series_defs = [
        (axes[0][0], [("app_cpu_pct", "#2b6cb0", "app CPU"), ("pg_cpu_pct", "#805ad5", "PG CPU"), ("k6_cpu_pct", "#dd6b20", "k6 CPU"), ("sign_cpu_pct", "#38a169", "sign sidecar CPU"), ("redis_cpu_pct", "#d53f8c", "Redis CPU")], "avg", "CPU avg (% of one core)"),
        (axes[0][1], [("app_cpu_pct", "#2b6cb0", "app CPU"), ("pg_cpu_pct", "#805ad5", "PG CPU"), ("k6_cpu_pct", "#dd6b20", "k6 CPU"), ("sign_cpu_pct", "#38a169", "sign sidecar CPU"), ("redis_cpu_pct", "#d53f8c", "Redis CPU")], "max", "CPU peak (% of one core)"),
        (axes[1][0], [("app_rss_mb", "#2b6cb0", "app RSS MB"), ("k6_rss_mb", "#dd6b20", "k6 RSS MB"), ("redis_rss_mb", "#d53f8c", "Redis RSS MB")], "max", "RSS peak (MB)"),
        (axes[1][1], [("pg_conns_app", "#805ad5", "app DB conns"), ("app_active", "#c53030", "active queries"), ("lock_wait", "#38a169", "lock waits")], "max", "PG connections / waits peak"),
    ]
    for ax, defs, stat, title in series_defs:
        w = 0.8 / len(defs)
        for j, (key, color, label) in enumerate(defs):
            ys = [((t.get("resources", {}).get(key) or {}).get(stat, 0) or 0) for t in tiers]
            ax.bar(x + (j - (len(defs) - 1) / 2) * w, ys, width=w, color=color, label=label)
        ax.set_xticks(x); ax.set_xticklabels(labels, rotation=20, ha="right")
        ax.set_title(title)
        ax.legend(fontsize=7)
    fig.text(0.01, 0.01, "* tier aborted by stop condition; resources cover its measured window (steady, else warmup).", fontsize=7, color="#666")
    fig.tight_layout(rect=[0, 0.03, 1, 1])
    fig.savefig(OUT_DIR / "fig_resources.png")
    plt.close(fig)


def chart_write_steps(tiers):
    w = [t for t in tiers if t["scenario"] == "write"]
    labels = [t["label"].replace("Write ", "") + " VU" + ("*" if t["triggered"] else "") for t in w]
    x = np.arange(len(w))
    fig, ax = plt.subplots(figsize=(8.2, 3.8))
    groups = [("order", "#2b6cb0"), ("notify", "#805ad5"), ("chain", "#dd6b20")]
    width = 0.25
    for j, (g, color) in enumerate(groups):
        ys = [((t["measured"] or {}).get("latency_ms", {}).get(g, {}) or {}).get("p(95)", 0) or 0 for t in w]
        ax.bar(x + (j - 1) * width, ys, width=width, color=color, label=f"{g} P95")
        for i, y in enumerate(ys):
            ax.text(x[i] + (j - 1) * width, y, f"{y:.0f}", ha="center", va="bottom", fontsize=7)
    ax.set_yscale("log")
    ax.set_xticks(x); ax.set_xticklabels(labels)
    ax.set_title("Write scenario: P95 latency by step (ms, log scale)")
    ax.set_ylabel("ms")
    ax.legend(fontsize=8)
    fig.text(0.01, 0.01, "* tier aborted by stop condition; partial/warmup window shown.", fontsize=7, color="#666")
    fig.tight_layout(rect=[0, 0.03, 1, 1])
    fig.savefig(OUT_DIR / "fig_write_steps.png")
    plt.close(fig)


def chart_status(tiers):
    labels = [t["label"] + ("*" if t["triggered"] else "") for t in tiers]
    x = np.arange(len(tiers))
    fig, ax = plt.subplots(figsize=(9.5, 3.8))
    for scenario in ["read", "write"]:
        pass
    # stacked counts: success vs 4xx vs 5xx vs network
    succ = []
    s4 = []
    s5 = []
    net = []
    for t in tiers:
        m = t["measured"] or {}
        if t["scenario"] == "read":
            succ.append(m.get("status_2xx", 0))
            s4.append(m.get("status_4xx", 0))
            s5.append(m.get("status_5xx", 0))
            net.append(m.get("network_errors", 0))
        else:
            succ.append(m.get("success", 0))
            s4.append((m.get("failures") or {}).get("order_4xx", 0) + (m.get("failures") or {}).get("notify_4xx", 0))
            s5.append((m.get("failures") or {}).get("order_5xx", 0) + (m.get("failures") or {}).get("notify_5xx", 0))
            net.append((m.get("failures") or {}).get("order_network", 0) + (m.get("failures") or {}).get("notify_network", 0) + (m.get("failures") or {}).get("sign_sidecar", 0))
    b1 = ax.bar(x, succ, color="#38a169", label="2xx/success")
    b2 = ax.bar(x, s4, bottom=succ, color="#dd6b20", label="4xx")
    bottom2 = [a + b for a, b in zip(succ, s4)]
    b3 = ax.bar(x, s5, bottom=bottom2, color="#c53030", label="5xx")
    bottom3 = [a + b for a, b in zip(bottom2, s5)]
    b4 = ax.bar(x, net, bottom=bottom3, color="#4a5568", label="network/sidecar")
    ax.set_xticks(x); ax.set_xticklabels(labels, rotation=15)
    ax.set_title("Response / chain outcome distribution by tier")
    ax.set_ylabel("count")
    if any(v > 0 for v in s4 + s5 + net):
        ax.set_yscale("symlog", linthresh=10)
    ax.legend(fontsize=8)
    fig.tight_layout()
    fig.savefig(OUT_DIR / "fig_status_distribution.png")
    plt.close(fig)



def chart_cpu_budget(tiers):
    labels = [t["label"] + ("*" if t["triggered"] else "") for t in tiers]
    x = np.arange(len(tiers))
    comps = [("app_cpu_pct", "#2b6cb0", "app"), ("pg_cpu_pct", "#805ad5", "PostgreSQL"),
             ("redis_cpu_pct", "#d53f8c", "Redis"), ("k6_cpu_pct", "#dd6b20", "k6 (tester)"),
             ("sign_cpu_pct", "#38a169", "sign sidecar (tester)")]
    fig, ax = plt.subplots(figsize=(10.5, 4.2))
    bottom = np.zeros(len(tiers))
    for key, color, label in comps:
        ys = np.array([((t.get("resources", {}).get(key) or {}).get("avg", 0) or 0) for t in tiers], dtype=float)
        ax.bar(x, ys, bottom=bottom, color=color, label=label, width=0.62)
        bottom += ys
    for i, total in enumerate(bottom):
        ax.text(i, total + 8, f"{total:.0f}%", ha="center", va="bottom", fontsize=8)
    ax.axhline(400, color="#c53030", linestyle="--", linewidth=1.4, label="cgroup CPU quota (4 cores = 400%)")
    ax.set_xticks(x); ax.set_xticklabels(labels, rotation=15)
    ax.set_ylabel("% of one logical core (100 = 1 core)")
    ax.set_title("Same-host CPU budget: SUT + tester processes (steady avg, % of one core)")
    ax.legend(fontsize=7, loc="upper left")
    fig.text(0.01, 0.01, "All processes share the 4-core cgroup quota; k6 and sign sidecars are load-generator overhead, not SUT cost.", fontsize=7, color="#666")
    fig.tight_layout(rect=[0, 0.03, 1, 1])
    fig.savefig(OUT_DIR / "fig_cpu_budget.png")
    plt.close(fig)


def chart_compare_100(tiers, r1_tiers):
    r2 = {(t["scenario"], t["vus"]): t for t in tiers}
    r1 = {(t["scenario"], t["vus"]): t for t in (r1_tiers or [])}
    cats = [("read", 100, "Read 100 QPS", "qps", "req/s"), ("write", 100, "Write 100 chains/s", "orders_per_s", "chains/s")]
    fig, axes = plt.subplots(1, 2, figsize=(10.5, 3.8))
    for ax, (sc, vus, title, key, unit) in zip(axes, cats):
        a = 0
        for label, src, color in [("Round1 (c6e1cfa)", r1, "#a0aec0"), ("Round2 (41acea0)", r2, "#2b6cb0")]:
            t = src.get((sc, vus))
            val = ((t or {}).get("measured") or {}).get(key, 0) or 0
            ax.bar(a, val, color=color, label=label)
            ax.text(a, val, f"{val:.1f}", ha="center", va="bottom", fontsize=8)
            a += 1
        ax.set_xticks([0, 1]); ax.set_xticklabels(["Round1", "Round2"])
        ax.set_title(title); ax.set_ylabel(unit); ax.legend(fontsize=7)
    fig.suptitle("100-VU control: throughput comparison (steady 180s)", fontsize=11)
    fig.tight_layout()
    fig.savefig(OUT_DIR / "fig_compare_100_qps.png")
    plt.close(fig)

    fig, axes = plt.subplots(1, 2, figsize=(10.5, 3.8))
    lat_defs = [("read", 100, "Read 100 latency P95 (ms)", "dur_all", "ms"), ("write", 100, "Write 100 chain P95 (ms)", "write_chain_ms", "ms")]
    for ax, (sc, vus, title, mname, unit) in zip(axes, lat_defs):
        a = 0
        for label, src, color in [("Round1 (c6e1cfa)", r1, "#a0aec0"), ("Round2 (41acea0)", r2, "#2b6cb0")]:
            t = src.get((sc, vus))
            vals = ((t or {}).get("measured") or {}).get("latency_ms", {})
            val = ((vals.get("p(95)") if sc == "read" else (vals.get("chain") or {}).get("p(95)")) or 0)
            ax.bar(a, val, color=color, label=label)
            ax.text(a, val, f"{val:.1f}", ha="center", va="bottom", fontsize=8)
            a += 1
        ax.set_xticks([0, 1]); ax.set_xticklabels(["Round1", "Round2"])
        ax.set_title(title); ax.set_ylabel(unit); ax.legend(fontsize=7)
    fig.suptitle("100-VU control: P95 latency comparison (steady 180s)", fontsize=11)
    fig.tight_layout()
    fig.savefig(OUT_DIR / "fig_compare_100_p95.png")
    plt.close(fig)


def main():
    tiers = []
    for scenario in ["read", "write"]:
        for vus in [100, 300, 500]:
            if (TIERS / f"{scenario}_{vus}" / "meta.json").exists():
                tiers.append(parse_tier(scenario, vus))
    seed_meta = load_json(WORK / "seed_meta.json")
    reconciliation = load_json(WORK / "reconciliation.json")
    functional = load_json(WORK / "functional_checks.json")
    r1_data = load_json("/home/trae/perf-20261226/raw/report_data.json")
    r1_tiers = (r1_data or {}).get("tiers", [])
    data = {
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "tiers": tiers,
        "seed": seed_meta,
        "reconciliation": reconciliation,
        "functional_checks": functional,
        "round1_tiers": r1_tiers,
    }
    (WORK / "report_data.json").write_text(json.dumps(data, ensure_ascii=False, indent=2))
    chart_read(tiers)
    chart_write(tiers)
    chart_trend(tiers, "read", "fig_read_trend.png")
    chart_trend(tiers, "write", "fig_write_trend.png")
    chart_resources(tiers)
    chart_write_steps(tiers)
    chart_status(tiers)
    chart_cpu_budget(tiers)
    if r1_tiers:
        chart_compare_100(tiers, r1_tiers)
    print("analysis written:", WORK / "report_data.json")
    for t in tiers:
        m = t["measured"] or {}
        print(t["label"], "| phase", t["measured_phase"], "| dur", m.get("duration_s"),
              "| qps", m.get("qps", m.get("orders_per_s")), "| err", m.get("error_rate"),
              "| triggered", t["triggered"], t["trigger_reasons"])


if __name__ == "__main__":
    main()
