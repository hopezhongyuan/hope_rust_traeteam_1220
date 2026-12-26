#!/usr/bin/env python3
"""Run one load-test tier: 30s warmup + 180s steady k6 run while sampling app/DB metrics
and enforcing stop conditions. All targets are local isolated processes only."""
import argparse
import json
import os
import re
import signal
import subprocess
import sys
import threading
import time
from datetime import datetime, timezone
from pathlib import Path

import psycopg

APP_LOG = "/tmp/perf2-logs/shop-api.log"
PG_LOG = "/tmp/perf2-logs/postgres.log"
ANSI_RE = re.compile(r"\x1b\[[0-9;]*m")
PG_ERR_RE = re.compile(r"(ERROR|FATAL|PANIC):\s")
APP_ERR_RE = re.compile(
    r"(database error|pool timed out|too many clients|error returned from database|"
    r"connection refused|deadlock detected|panicked at|query timed out)",
    re.I,
)
PG_MAX_CONN = 400
REDIS_CLI = "/tmp/redis-root/usr/bin/redis-cli"
REDIS_PORT = int(os.environ.get("REDIS_PORT", "16379"))
REDIS_LIB = "/tmp/redis-root/usr/lib/x86_64-linux-gnu"


def now_iso():
    return datetime.now(timezone.utc).isoformat()


def read_file_from(path, offset):
    try:
        size = os.path.getsize(path)
        if size < offset:
            offset = 0
        with open(path, "rb") as f:
            f.seek(offset)
            data = f.read()
        return offset + len(data), data.decode("utf-8", "replace")
    except FileNotFoundError:
        return offset, ""


def proc_ticks(pid):
    try:
        with open(f"/proc/{pid}/stat", "r") as f:
            raw = f.read()
        idx = raw.rfind(")")
        rest = raw[idx + 2 :].split()
        # rest[0] is state (field 3); utime field 14 => rest[11], stime field 15 => rest[12]
        return int(rest[11]) + int(rest[12])
    except Exception:
        return None


def proc_rss_mb(pid):
    try:
        with open(f"/proc/{pid}/status", "r") as f:
            for line in f:
                if line.startswith("VmRSS:"):
                    return round(int(line.split()[1]) / 1024.0, 1)
    except Exception:
        pass
    return 0.0


def proc_comm(pid):
    try:
        with open(f"/proc/{pid}/comm", "r") as f:
            return f.read().strip()
    except Exception:
        return None


def pids_by_comm(names):
    out = []
    for entry in os.listdir("/proc"):
        if not entry.isdigit():
            continue
        pid = int(entry)
        if proc_comm(pid) in names:
            out.append(pid)
    return out


def sys_cpu_ticks():
    try:
        with open("/proc/stat", "r") as f:
            parts = f.readline().split()
        vals = [int(x) for x in parts[1:9]]  # user..steal
        idle = vals[3] + vals[4]
        total = sum(vals)
        return total, idle
    except Exception:
        return 0, 0


class Monitor(threading.Thread):
    def __init__(self, out_path, app_pid, k6_holder, pg_url, interval=2.0):
        super().__init__(daemon=True)
        self.out_path = out_path
        self.app_pid = app_pid
        self.k6_holder = k6_holder
        self.pg_url = pg_url
        self.interval = interval
        self.stop_event = threading.Event()
        self.phase = "init"
        self.lock = threading.Lock()
        self.samples = []
        self.prev = {}
        self.pg_conn = None
        self.log_offsets = None
        self.pg_hits = []
        self.app_hits = []
        self.triggers = []
        self.app_conn_full_streak = 0
        self.pool_timeouts = 0
        self.app_error_lines = 0
        self.redis_last = {}
        self.sample_count = 0
        self.fh = open(out_path, "w")

    def set_phase(self, phase):
        with self.lock:
            self.phase = phase

    def add_trigger(self, reason, evidence):
        with self.lock:
            if not any(t["reason"] == reason for t in self.triggers):
                self.triggers.append({"reason": reason, "evidence": evidence, "at": now_iso()})

    def get_triggers(self):
        with self.lock:
            return list(self.triggers)

    def ensure_pg(self):
        try:
            if self.pg_conn is None or self.pg_conn.closed:
                self.pg_conn = psycopg.connect(self.pg_url, connect_timeout=3, autocommit=True)
                self.pg_conn.execute("SET statement_timeout = '2000ms'")
            return self.pg_conn
        except Exception:
            self.pg_conn = None
            return None

    def run(self):
        self.log_offsets = {
            "app": os.path.getsize(APP_LOG) if os.path.exists(APP_LOG) else 0,
            "pg": os.path.getsize(PG_LOG) if os.path.exists(PG_LOG) else 0,
        }
        prev_sys = sys_cpu_ticks()
        prev_ts = time.monotonic()
        while not self.stop_event.is_set():
            t0 = time.monotonic()
            self.sample_count += 1
            rec = {"ts": now_iso(), "phase": self.phase, "n": self.sample_count}
            try:
                # process CPU deltas
                pids = {"app": [self.app_pid], "pg": pids_by_comm({"postgres"}), "redis": pids_by_comm({"redis-server"})}
                k6_pid = self.k6_holder.get("pid")
                if k6_pid:
                    pids["k6"] = [k6_pid]
                    pids["sign"] = pids_by_comm({"node"})
                cur_ticks = {}
                for name, plist in pids.items():
                    total = 0
                    for p in plist:
                        t = proc_ticks(p)
                        if t is not None:
                            total += t
                    cur_ticks[name] = total
                dt = max(0.05, t0 - prev_ts)
                hz = os.sysconf("SC_CLK_TCK")
                for name, total in cur_ticks.items():
                    prev = self.prev.get(name)
                    cpu = round(((total - prev) / hz / dt) * 100.0, 1) if prev is not None and total >= prev else 0.0
                    rec[f"{name}_cpu_pct"] = cpu
                self.prev = cur_ticks
                rec["app_rss_mb"] = proc_rss_mb(self.app_pid)
                rec["redis_rss_mb"] = round(sum(proc_rss_mb(p) for p in pids.get("redis", [])), 1)
                if k6_pid:
                    rec["k6_rss_mb"] = proc_rss_mb(k6_pid)
                    sign_rss = sum(proc_rss_mb(p) for p in pids.get("sign", []))
                    rec["sign_rss_mb"] = round(sign_rss, 1)
                # system cpu
                tot, idle = sys_cpu_ticks()
                dtot = tot - prev_sys[0]
                didle = idle - prev_sys[1]
                rec["sys_cpu_pct"] = round((1 - didle / dtot) * 100.0, 1) if dtot > 0 else 0.0
                prev_sys = (tot, idle)
                with open("/proc/loadavg", "r") as f:
                    rec["load1"] = float(f.read().split()[0])
                with open("/proc/meminfo", "r") as f:
                    mi = f.read()
                m = re.search(r"MemAvailable:\s+(\d+)", mi)
                rec["mem_available_mb"] = round(int(m.group(1)) / 1024.0, 1) if m else None

                # pg stats
                conn = self.ensure_pg()
                if conn is not None:
                    row = conn.execute(
                        """
                        SELECT count(*) AS total,
                          count(*) FILTER (WHERE usename='perf2_app') AS app_conns,
                          count(*) FILTER (WHERE usename='perf2_app' AND state='active') AS app_active,
                          count(*) FILTER (WHERE usename='perf2_app' AND state='idle') AS app_idle,
                          count(*) FILTER (WHERE usename='perf2_app' AND state='idle in transaction') AS app_idle_tx,
                          count(*) FILTER (WHERE wait_event_type='Lock') AS lock_wait,
                          count(*) FILTER (WHERE wait_event_type='LWLock') AS lwlock_wait,
                          count(*) FILTER (WHERE wait_event_type='IO') AS io_wait,
                          count(*) FILTER (WHERE state='active' AND wait_event_type IS NOT NULL) AS active_wait,
                          count(*) FILTER (WHERE usename='perf2_app' AND state='active' AND now()-query_start > interval '1 second') AS slow_active
                        FROM pg_stat_activity
                        WHERE datname='hope_perf2' AND pid <> pg_backend_pid()
                        """
                    ).fetchone()
                    keys = [
                        "pg_conns_total", "pg_conns_app", "app_active", "app_idle", "app_idle_tx",
                        "lock_wait", "lwlock_wait", "io_wait", "active_wait", "slow_active",
                    ]
                    for k, v in zip(keys, row):
                        rec[k] = int(v)
                    dbrow = conn.execute(
                        """
                        SELECT xact_commit, xact_rollback, deadlocks, blks_hit, blks_read,
                               tup_inserted, tup_updated, tup_deleted, temp_bytes, conflicts
                        FROM pg_stat_database WHERE datname='hope_perf2'
                        """
                    ).fetchone()
                    dbkeys = [
                        "xact_commit", "xact_rollback", "deadlocks", "blks_hit", "blks_read",
                        "tup_inserted", "tup_updated", "tup_deleted", "temp_bytes", "conflicts",
                    ]
                    for k, v in zip(dbkeys, dbrow):
                        rec[k] = int(v or 0)
                    # stop condition: inventory constraints violated
                    if self.sample_count % 2 == 0:
                        bad = conn.execute(
                            "SELECT count(*) FROM inventory_balance WHERE on_hand < 0 OR locked < 0 OR locked > on_hand"
                        ).fetchone()[0]
                        rec["inventory_bad_rows"] = int(bad)
                        if bad > 0:
                            self.add_trigger("inventory_anomaly", f"inventory_balance bad rows={bad}")
                    # connection exhaustion
                    if rec["pg_conns_total"] >= PG_MAX_CONN - 5:
                        self.add_trigger("db_connection_exhaustion", f"pg total conns={rec['pg_conns_total']} near max {PG_MAX_CONN}")
                else:
                    rec["pg_conn_error"] = True
                    self.pg_conn = None

                # log tails
                self.log_offsets["app"], new_app = read_file_from(APP_LOG, self.log_offsets["app"])
                self.log_offsets["pg"], new_pg = read_file_from(PG_LOG, self.log_offsets["pg"])
                clean_app = ANSI_RE.sub("", new_app)
                rec["app_log_errors_delta"] = 0
                rec["pool_timeout_delta"] = 0
                rec["pg_log_errors_delta"] = 0
                if clean_app:
                    for line in clean_app.splitlines():
                        if "pool timed out" in line.lower():
                            rec["pool_timeout_delta"] += 1
                            self.pool_timeouts += 1
                        if APP_ERR_RE.search(line):
                            rec["app_log_errors_delta"] += 1
                            self.app_error_lines += 1
                            if len(self.app_hits) < 20:
                                self.app_hits.append(line[:400])
                            self.add_trigger("app_db_error", line[:400])
                if self.sample_count % 5 == 1 or not self.redis_last:
                    try:
                        out = subprocess.run(
                            [REDIS_CLI, "-h", "127.0.0.1", "-p", str(REDIS_PORT), "INFO"],
                            capture_output=True, text=True, timeout=1,
                            env={**os.environ, "LD_LIBRARY_PATH": REDIS_LIB},
                        ).stdout
                        info = {}
                        for ln in out.splitlines():
                            if ":" in ln:
                                k, v = ln.split(":", 1)
                                info[k.strip()] = v.strip()
                        keys = 0
                        for k, v in info.items():
                            if k.startswith("db") and "keys=" in v:
                                try:
                                    keys += int(v.split("keys=")[1].split(",")[0])
                                except Exception:
                                    pass
                        self.redis_last = {
                            "redis_clients": int(info.get("connected_clients", 0) or 0),
                            "redis_keys": keys,
                            "redis_hits": int(info.get("keyspace_hits", 0) or 0),
                            "redis_misses": int(info.get("keyspace_misses", 0) or 0),
                            "redis_ops_per_sec": int(info.get("instantaneous_ops_per_sec", 0) or 0),
                            "redis_mem_mb": round(int(info.get("used_memory", 0) or 0) / 1048576.0, 2),
                            "redis_commands_total": int(info.get("total_commands_processed", 0) or 0),
                        }
                    except Exception as exc:
                        rec["redis_error"] = str(exc)
                if self.redis_last:
                    rec.update(self.redis_last)
                if new_pg:
                    for line in new_pg.splitlines():
                        if PG_ERR_RE.search(line):
                            rec["pg_log_errors_delta"] += 1
                            if len(self.pg_hits) < 20:
                                self.pg_hits.append(line[:400])
                            self.add_trigger("postgres_error", line[:400])
            except Exception as exc:
                rec["monitor_error"] = str(exc)

            self.samples.append(rec)
            self.fh.write(json.dumps(rec, ensure_ascii=False) + "\n")
            self.fh.flush()
            prev_ts = t0
            self.stop_event.wait(max(0.0, self.interval - (time.monotonic() - t0)))

    def close(self):
        self.stop_event.set()
        try:
            self.fh.close()
        except Exception:
            pass
        if self.pg_conn is not None:
            try:
                self.pg_conn.close()
            except Exception:
                pass


def parse_k6_threshold_hits(log_text):
    hits = []
    for line in ANSI_RE.sub("", log_text).splitlines():
        if "threshold" in line.lower() and ("crossed" in line.lower() or "failed" in line.lower() or "aborted" in line.lower()):
            hits.append(line.strip()[:300])
    return hits[:10]


def run_phase(script, env, phase, duration, summary_out, log_path, monitor, k6_holder, deadline):
    env2 = dict(os.environ)
    env2.update(env)
    env2["PHASE"] = phase
    env2["DURATION"] = duration
    env2["SUMMARY_OUT"] = summary_out
    cmd = [env2.get("K6_BIN", "/tmp/perf-tools/k6"), "run", "--no-color", script]
    t_start = time.time()
    with open(log_path, "w") as lf:
        proc = subprocess.Popen(cmd, env=env2, stdout=lf, stderr=subprocess.STDOUT, cwd="/tmp/perf-work2")
        k6_holder["pid"] = proc.pid
        monitor.set_phase(phase)
        aborted_by = None
        while proc.poll() is None:
            time.sleep(0.5)
            trig = monitor.get_triggers()
            if trig:
                aborted_by = trig[0]["reason"]
                try:
                    proc.send_signal(signal.SIGINT)
                except Exception:
                    pass
                try:
                    proc.wait(timeout=15)
                except Exception:
                    proc.kill()
                break
            if time.time() > deadline:
                aborted_by = "tier_max_5min_exceeded"
                monitor.add_trigger(aborted_by, "tier wall clock exceeded 280s guard")
                try:
                    proc.send_signal(signal.SIGINT)
                except Exception:
                    pass
                try:
                    proc.wait(timeout=15)
                except Exception:
                    proc.kill()
                break
        rc = proc.wait()
        k6_holder["pid"] = None
    t_end = time.time()
    log_text = Path(log_path).read_text(errors="replace") if os.path.exists(log_path) else ""
    threshold_hits = parse_k6_threshold_hits(log_text)
    return {
        "phase": phase,
        "duration_target_s": duration,
        "wall_s": round(t_end - t_start, 2),
        "exit_code": rc,
        "aborted_by_watchdog": aborted_by,
        "threshold_hits": threshold_hits,
        "summary_path": summary_out,
        "log_path": log_path,
        "log_tail": ANSI_RE.sub("", log_text)[-1500:],
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--scenario", required=True, choices=["read", "write"])
    ap.add_argument("--vus", type=int, required=True)
    ap.add_argument("--tag", required=True)
    ap.add_argument("--outdir", required=True)
    ap.add_argument("--warmup-s", type=int, default=30)
    ap.add_argument("--steady-s", type=int, default=180)
    ap.add_argument("--max-s", type=int, default=285)
    args = ap.parse_args()

    outdir = Path(args.outdir)
    outdir.mkdir(parents=True, exist_ok=True)
    app_pid = int(Path("/tmp/perf-work2/shop-api.pid").read_text().strip())
    pg_url = os.environ.get("PG_ADMIN_URL", "postgres://postgres:perf2_pg_super@127.0.0.1:55433/hope_perf2")
    script = "/tmp/perf-work2/read_test.js" if args.scenario == "read" else "/tmp/perf-work2/write_test.js"
    think_ms = os.environ.get("READ_THINK_MS" if args.scenario == "read" else "WRITE_THINK_MS", "100" if args.scenario == "read" else "200")
    k6_holder = {"pid": None}
    monitor = Monitor(str(outdir / "samples.jsonl"), app_pid, k6_holder, pg_url, interval=2.0)
    monitor.start()

    tier_start = time.time()
    deadline = tier_start + args.max_s
    ts = int(time.time())
    warm_tag = f"{args.tag}w{ts}"
    steady_tag = f"{args.tag}s{ts}"
    base_env = {
        "API_BASE": os.environ.get("API_BASE", "http://127.0.0.1:18510"),
        "VUS": str(args.vus),
        "ABORT": "1",
        "THINK_MS": think_ms,
        "K6_BIN": os.environ.get("K6_BIN", "/tmp/perf-tools/k6"),
    }
    meta = {
        "scenario": args.scenario,
        "tier": args.tag,
        "vus": args.vus,
        "think_ms": int(think_ms),
        "warmup_s": args.warmup_s,
        "steady_s": args.steady_s,
        "max_s": args.max_s,
        "started_at": now_iso(),
        "app_pid": app_pid,
        "phases": [],
    }
    warm = run_phase(
        script, {**base_env, "RUN_TAG": warm_tag}, "warmup", f"{args.warmup_s}s",
        str(outdir / "warmup_summary.json"), str(outdir / "warmup.log"), monitor, k6_holder, deadline,
    )
    meta["phases"].append(warm)

    warm_ok = warm["exit_code"] == 0 and not warm["aborted_by_watchdog"]
    if warm_ok:
        steady = run_phase(
            script, {**base_env, "RUN_TAG": steady_tag}, "steady", f"{args.steady_s}s",
            str(outdir / "summary.json"), str(outdir / "steady.log"), monitor, k6_holder, deadline,
        )
        meta["phases"].append(steady)
    else:
        meta["steady_skipped"] = True

    monitor.set_phase("done")
    time.sleep(0.1)
    triggers = monitor.get_triggers()
    monitor.close()
    monitor.join(timeout=3)

    meta["ended_at"] = now_iso()
    meta["wall_s"] = round(time.time() - tier_start, 2)
    meta["watchdog_triggers"] = triggers
    meta["pg_error_samples"] = monitor.pg_hits[:10]
    meta["app_error_samples"] = monitor.app_hits[:10]
    meta["pool_timeouts_total"] = monitor.pool_timeouts
    meta["app_error_lines_total"] = monitor.app_error_lines
    # summarize peak values from samples
    peaks = {}
    for s in monitor.samples:
        for k in (
            "app_cpu_pct", "app_rss_mb", "pg_cpu_pct", "pg_conns_total", "pg_conns_app",
            "app_active", "lock_wait", "lwlock_wait", "active_wait", "slow_active",
            "k6_cpu_pct", "k6_rss_mb", "sign_cpu_pct", "redis_cpu_pct", "redis_rss_mb",
            "redis_keys", "redis_clients", "redis_ops_per_sec", "sys_cpu_pct", "load1",
            "inventory_bad_rows", "app_log_errors_delta", "pool_timeout_delta", "pg_log_errors_delta",
        ):
            if k in s and isinstance(s[k], (int, float)):
                peaks[k] = max(peaks.get(k, 0), s[k])
        if "mem_available_mb" in s and s["mem_available_mb"] is not None:
            peaks["mem_available_min_mb"] = min(peaks.get("mem_available_min_mb", 1e9), s["mem_available_mb"])
    meta["peaks"] = peaks
    meta["samples"] = len(monitor.samples)

    warm_triggered = warm["exit_code"] != 0 or bool(warm["aborted_by_watchdog"])
    steady_phase = meta["phases"][1] if len(meta["phases"]) > 1 else None
    steady_triggered = bool(steady_phase) and (steady_phase["exit_code"] != 0 or bool(steady_phase["aborted_by_watchdog"]))
    meta["triggered"] = bool(triggers) or warm_triggered or steady_triggered
    reasons = []
    if triggers:
        reasons.extend([t["reason"] for t in triggers])
    if warm_triggered:
        reasons.append("warmup_threshold_or_error")
    if steady_triggered:
        reasons.append("steady_threshold_or_error")
    meta["trigger_reasons"] = sorted(set(reasons))
    with open(outdir / "meta.json", "w") as f:
        json.dump(meta, f, ensure_ascii=False, indent=2)
    print(json.dumps({
        "tier": args.tag,
        "scenario": args.scenario,
        "vus": args.vus,
        "triggered": meta["triggered"],
        "reasons": meta["trigger_reasons"],
        "phase_exits": [p["exit_code"] for p in meta["phases"]],
        "watchdog_triggers": triggers[:3],
        "peaks": peaks,
        "wall_s": meta["wall_s"],
    }, ensure_ascii=False))


if __name__ == "__main__":
    main()
