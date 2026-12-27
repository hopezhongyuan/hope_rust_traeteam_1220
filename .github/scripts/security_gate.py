#!/usr/bin/env python3
"""CI 依赖漏洞门禁与 SBOM 校验。

退出码约定：
  0 = 通过（扫描已执行，无未豁免的高危/严重漏洞；中低危仅报告）
  2 = 阻断（扫描已执行，存在未豁免的高危/严重漏洞；Rust 漏洞缺少 CVSS 时保守按 unknown 阻断）
  3 = 扫描未执行或结果不可判定（漏洞库/registry 不可达、输出缺失或损坏、基线配置无效）
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from collections import Counter
from datetime import datetime, timezone
from pathlib import Path

BLOCKING = {"critical", "high", "unknown"}
SEVERITY_RANK = {
    "critical": 5,
    "high": 4,
    "unknown": 4,
    "moderate": 3,
    "medium": 3,
    "low": 2,
    "none": 1,
    "info": 0,
}


def now_iso() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def write_report(path: str, report: dict) -> None:
    if not path:
        return
    p = Path(path)
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def stderr_tail(path: str) -> str:
    if not path:
        return ""
    p = Path(path)
    if not p.is_file():
        return ""
    return p.read_text(encoding="utf-8", errors="replace")[-2000:]


def fail_gate(kind: str, status: str, reason: str, report: dict, report_path: str, stderr_path: str = "") -> int:
    tail = stderr_tail(stderr_path)
    report.update({
        "status": status,
        "result": "FAIL",
        "reason": reason,
        "stderr_tail": tail,
    })
    print(f"=== {kind} ===")
    if status == "NOT_EXECUTED":
        print("SCAN_STATUS: NOT_EXECUTED")
    else:
        print(f"GATE_STATUS: {status}")
    print(f"REASON: {reason}")
    if tail.strip():
        print("STDERR_TAIL:")
        print(tail.strip())
    print("RESULT: FAIL (不能视为通过)")
    write_report(report_path, report)
    return 3


def normalize_cvss_severity(value: object) -> str:
    sev = str(value or "").strip().lower()
    return sev or "unknown"


def cmd_rust(args: argparse.Namespace) -> int:
    kind = "Rust dependency audit (cargo-audit)"
    report = {"kind": "rust", "tool": "cargo-audit", "generated_at": now_iso()}
    input_path = Path(args.input)

    if not input_path.is_file() or input_path.stat().st_size == 0:
        return fail_gate(
            kind,
            "NOT_EXECUTED",
            "cargo-audit 未产生输出（RustSec 漏洞库不可达或 cargo-audit 执行失败）",
            report,
            args.report,
            args.stderr,
        )

    try:
        data = json.loads(input_path.read_text(encoding="utf-8"))
    except Exception as exc:
        return fail_gate(
            kind,
            "NOT_EXECUTED",
            f"cargo-audit 输出无法解析为 JSON: {exc}",
            report,
            args.report,
            args.stderr,
        )

    db = data.get("database") if isinstance(data, dict) else None
    lock = data.get("lockfile") if isinstance(data, dict) else None
    vulns = data.get("vulnerabilities") if isinstance(data, dict) else None
    if (
        not isinstance(db, dict)
        or not db.get("advisory-count")
        or not isinstance(lock, dict)
        or not lock.get("dependency-count")
        or not isinstance(vulns, dict)
        or not isinstance(vulns.get("list"), list)
    ):
        return fail_gate(
            kind,
            "NOT_EXECUTED",
            "cargo-audit JSON 缺少 database/lockfile/vulnerabilities 字段（漏洞库未成功加载或输出不完整）",
            report,
            args.report,
            args.stderr,
        )

    items = []
    counts: Counter[str] = Counter()
    for entry in vulns["list"]:
        adv = entry.get("advisory") or {}
        vector = adv.get("cvss")
        score = None
        note = ""
        if vector:
            try:
                from cvss import CVSS2, CVSS3, CVSS4
            except ImportError:
                return fail_gate(
                    kind,
                    "NOT_EXECUTED",
                    "缺少 Python cvss 评分库（cvss==3.6），无法判定 Rust 漏洞等级",
                    report,
                    args.report,
                    args.stderr,
                )
            try:
                if vector.startswith("CVSS:4.0"):
                    scorer = CVSS4(vector)
                elif vector.startswith("CVSS:3"):
                    scorer = CVSS3(vector)
                elif vector.startswith("CVSS:2"):
                    scorer = CVSS2(vector)
                else:
                    raise ValueError(f"unsupported vector: {vector}")
                score = float(scorer.scores()[0])
                severity = normalize_cvss_severity(scorer.severities()[0])
            except Exception as exc:
                severity = "unknown"
                note = f"CVSS 解析失败: {exc}"
        else:
            severity = "unknown"
            note = "advisory 未提供 CVSS 向量，按 unknown 保守阻断"

        counts[severity] += 1
        items.append({
            "id": adv.get("id", "?"),
            "package": adv.get("package", "?"),
            "title": adv.get("title", ""),
            "severity": severity,
            "cvss_score": score,
            "cvss_vector": vector,
            "patched": (entry.get("versions") or {}).get("patched", []),
            "aliases": adv.get("aliases", []),
            "url": adv.get("url"),
            "note": note,
        })

    warnings = []
    raw_warnings = data.get("warnings") or {}
    if isinstance(raw_warnings, dict):
        for warn_kind, entries in raw_warnings.items():
            if not isinstance(entries, list):
                continue
            for warn in entries:
                pkg = warn.get("package") or {}
                adv = warn.get("advisory") or {}
                warnings.append({
                    "kind": warn_kind,
                    "id": adv.get("id", "?"),
                    "package": pkg.get("name", "?"),
                    "version": pkg.get("version", ""),
                    "title": adv.get("title", ""),
                })

    blocking = [i for i in items if i["severity"] in BLOCKING]
    total = sum(counts.values())
    counts_out = {k: counts.get(k, 0) for k in ("critical", "high", "medium", "low", "none", "unknown")}
    counts_out["total"] = total

    report.update({
        "status": "EXECUTED",
        "result": "BLOCK" if blocking else "PASS",
        "database": db,
        "lockfile": lock,
        "counts": counts_out,
        "vulnerabilities": items,
        "warnings": warnings,
        "blocking": [i["id"] for i in blocking],
    })

    print("=== Rust dependency audit (cargo-audit) ===")
    print("SCAN_STATUS: EXECUTED")
    print(
        f"DATABASE: advisory_count={db.get('advisory-count')} "
        f"last_commit={db.get('last-commit')} last_updated={db.get('last-updated')}"
    )
    print(f"LOCKFILE: dependency_count={lock.get('dependency-count')}")
    print("COUNTS: " + " ".join(f"{k}={counts_out[k]}" for k in ("critical", "high", "medium", "low", "none", "unknown")) + f" total={total}")
    print("VULNERABILITIES:")
    if not items:
        print("  (none)")
    for i in sorted(items, key=lambda x: (-SEVERITY_RANK.get(x["severity"], 0), x["id"])):
        tag = "BLOCKING" if i["severity"] in BLOCKING else "REPORT-ONLY"
        score = f"{i['cvss_score']:.1f}" if i["cvss_score"] is not None else "n/a"
        patched = ", ".join(i["patched"]) if i["patched"] else "none"
        print(
            f"  - [{i['severity']}][{tag}] {i['id']} {i['package']} "
            f"cvss={score} patched={patched} | {i['title']}"
        )
        if i["note"]:
            print(f"      note: {i['note']}")
    print("WARNINGS (informational, non-blocking):")
    if not warnings:
        print("  (none)")
    for w in warnings:
        print(f"  - [{w['kind']}] {w['id']} {w['package']} {w['version']} | {w['title']}")
    if blocking:
        print(f"RESULT: BLOCK ({len(blocking)} high/critical/unknown vulnerabilities)")
    else:
        print("RESULT: PASS (no high/critical/unknown vulnerabilities; medium/low report-only)")

    write_report(args.report, report)
    return 2 if blocking else 0


def npm_advisory_key(via: dict) -> str:
    url = str(via.get("url") or "")
    if "GHSA-" in url:
        return url.rstrip("/").split("/")[-1]
    if via.get("source") is not None:
        return f"source:{via.get('source')}"
    return f"{via.get('name')}|{via.get('range')}|{via.get('title')}"


def collect_npm_advisories(vulns: dict) -> dict:
    advisories: dict[str, dict] = {}

    def visit(pkg: str, seen: set[str]) -> None:
        if pkg in seen or pkg not in vulns:
            return
        seen.add(pkg)
        entry = vulns.get(pkg)
        if not isinstance(entry, dict):
            return
        for via in entry.get("via") or []:
            if isinstance(via, dict):
                key = npm_advisory_key(via)
                if key not in advisories:
                    advisories[key] = {
                        "id": key,
                        "package": via.get("name") or pkg,
                        "severity": str(via.get("severity", "unknown")).lower(),
                        "title": via.get("title", ""),
                        "url": via.get("url", ""),
                        "range": via.get("range", ""),
                    }
            elif isinstance(via, str):
                visit(via, seen)

    for pkg in vulns:
        visit(pkg, set())
    return advisories


def load_baseline(path: str) -> tuple[set[str], dict]:
    if not path:
        return set(), {}
    p = Path(path)
    if not p.is_file():
        print(f"BASELINE_WARNING: 豁免清单不存在: {path}（按无豁免处理）")
        return set(), {}
    data = json.loads(p.read_text(encoding="utf-8"))
    entries = data.get("advisories")
    if not isinstance(entries, list):
        raise ValueError("advisories 字段不是数组")
    ids = {e["id"] for e in entries if isinstance(e, dict) and e.get("id")}
    return ids, data


def cmd_npm(args: argparse.Namespace) -> int:
    kind = "npm dependency audit"
    report = {
        "kind": "npm",
        "tool": "npm audit",
        "generated_at": now_iso(),
        "registry": args.registry,
    }
    input_path = Path(args.input)

    if not input_path.is_file() or input_path.stat().st_size == 0:
        return fail_gate(
            kind,
            "NOT_EXECUTED",
            "npm audit 未产生输出（npm registry 审计接口不可达或命令执行失败）",
            report,
            args.report,
            args.stderr,
        )

    try:
        data = json.loads(input_path.read_text(encoding="utf-8"))
    except Exception as exc:
        return fail_gate(
            kind,
            "NOT_EXECUTED",
            f"npm audit 输出无法解析为 JSON: {exc}",
            report,
            args.report,
            args.stderr,
        )

    metadata = data.get("metadata") if isinstance(data, dict) else None
    meta_vulns = metadata.get("vulnerabilities") if isinstance(metadata, dict) else None
    vulns = data.get("vulnerabilities") if isinstance(data, dict) else None
    if not isinstance(meta_vulns, dict) or "total" not in meta_vulns or not isinstance(vulns, dict):
        detail = ""
        if isinstance(data, dict):
            detail = str(data.get("message") or "")
            err = data.get("error")
            if not detail and isinstance(err, dict):
                detail = str(err.get("summary") or err.get("detail") or err.get("code") or "")
            if not detail:
                detail = json.dumps(data, ensure_ascii=False)[:300]
        return fail_gate(
            kind,
            "NOT_EXECUTED",
            f"npm audit 未返回有效 metadata（registry 审计接口不可达或返回错误）: {detail}",
            report,
            args.report,
            args.stderr,
        )

    try:
        baseline_ids, baseline_data = load_baseline(args.baseline)
    except Exception as exc:
        return fail_gate(
            kind,
            "CONFIG_ERROR",
            f"npm 高危豁免清单无法解析: {exc}",
            report,
            args.report,
            args.stderr,
        )

    advisories = collect_npm_advisories(vulns)
    high_critical = [a for a in advisories.values() if a["severity"] in ("critical", "high")]
    for a in high_critical:
        a["baselined"] = a["id"] in baseline_ids
    new_blocking = [a for a in high_critical if not a["baselined"]]
    stale_baseline = sorted(baseline_ids - {a["id"] for a in advisories.values()})

    pkg_counts = {k: int(meta_vulns.get(k, 0) or 0) for k in ("info", "low", "moderate", "high", "critical", "total")}
    adv_counts = Counter(a["severity"] for a in advisories.values())

    review_by = baseline_data.get("review_by") if isinstance(baseline_data, dict) else None
    if review_by:
        try:
            if datetime.now(timezone.utc).date() > datetime.strptime(str(review_by), "%Y-%m-%d").date():
                print(f"BASELINE_WARNING: 豁免清单已过复核日期 {review_by}，请复核存量高危/严重漏洞")
        except ValueError:
            print(f"BASELINE_WARNING: review_by 格式无效: {review_by}")

    report.update({
        "status": "EXECUTED",
        "result": "BLOCK" if new_blocking else "PASS",
        "package_counts": pkg_counts,
        "advisory_counts": dict(adv_counts),
        "baseline": {
            "file": args.baseline,
            "review_by": review_by,
            "entries": len(baseline_ids),
            "matched": len(high_critical) - len(new_blocking),
            "stale": stale_baseline,
        },
        "advisories": sorted(advisories.values(), key=lambda x: (-SEVERITY_RANK.get(x["severity"], 0), x["id"])),
        "new_blocking": sorted(a["id"] for a in new_blocking),
    })

    print("=== npm dependency audit ===")
    print("SCAN_STATUS: EXECUTED")
    if args.registry:
        print(f"REGISTRY: {args.registry}")
    print(
        "VULNERABLE_PACKAGES (npm metadata): "
        + " ".join(f"{k}={pkg_counts[k]}" for k in ("critical", "high", "moderate", "low", "info"))
        + f" total={pkg_counts['total']}"
    )
    print(
        "UNIQUE_ADVISORIES: "
        + " ".join(f"{k}={adv_counts.get(k, 0)}" for k in ("critical", "high", "moderate", "low", "info", "unknown"))
        + f" total={len(advisories)}"
    )
    print(
        f"BASELINE: file={args.baseline or '(none)'} entries={len(baseline_ids)} "
        f"matched={len(high_critical) - len(new_blocking)} new_blocking={len(new_blocking)} "
        f"stale={len(stale_baseline)} review_by={review_by or 'n/a'}"
    )
    if stale_baseline:
        print(f"BASELINE_STALE (可从清单删除): {', '.join(stale_baseline)}")
    print("ADVISORY LIST:")
    if not advisories:
        print("  (none)")
    for a in sorted(advisories.values(), key=lambda x: (-SEVERITY_RANK.get(x["severity"], 0), x["id"])):
        if a["severity"] in ("critical", "high"):
            tag = "BASELINED" if a["id"] in baseline_ids else "BLOCKING"
        else:
            tag = "REPORT-ONLY"
        print(
            f"  - [{a['severity']}][{tag}] {a['id']} {a['package']} "
            f"range={a['range'] or 'n/a'} | {a['title']}"
        )
    if new_blocking:
        print(f"NEW_HIGH_CRITICAL: {', '.join(sorted(a['id'] for a in new_blocking))}")
        print(f"RESULT: BLOCK ({len(new_blocking)} new high/critical advisories not in baseline)")
    else:
        print("NEW_HIGH_CRITICAL: none")
        print("RESULT: PASS (all high/critical advisories are baselined; medium/low report-only)")

    write_report(args.report, report)
    return 2 if new_blocking else 0


def cmd_sbom(args: argparse.Namespace) -> int:
    root = Path(args.dir)
    files = sorted(root.rglob("*.cdx.json")) if root.is_dir() else []
    report = {"kind": "sbom", "generated_at": now_iso(), "dir": str(root), "files": []}
    ok = bool(files)

    for f in files:
        entry = {"path": str(f), "bytes": f.stat().st_size}
        try:
            raw = f.read_bytes()
            data = json.loads(raw.decode("utf-8"))
            components = data.get("components")
            entry.update({
                "bomFormat": data.get("bomFormat"),
                "specVersion": data.get("specVersion"),
                "components": len(components) if isinstance(components, list) else 0,
                "sha256": hashlib.sha256(raw).hexdigest(),
            })
            valid = (
                data.get("bomFormat") == "CycloneDX"
                and bool(data.get("specVersion"))
                and isinstance(components, list)
                and len(components) > 0
            )
            entry["valid"] = valid
            ok = ok and valid
        except Exception as exc:
            entry["valid"] = False
            entry["error"] = str(exc)
            ok = False
        report["files"].append(entry)

    report["status"] = "GENERATED" if ok else "FAILED"
    print("=== SBOM (CycloneDX) ===")
    print(f"SBOM_STATUS: {report['status']}")
    if not files:
        print(f"REASON: {root} 下未找到 *.cdx.json")
    for e in report["files"]:
        print(
            f"  - {e['path']}: valid={e.get('valid')} format={e.get('bomFormat')} "
            f"spec={e.get('specVersion')} components={e.get('components')} "
            f"bytes={e['bytes']} sha256={e.get('sha256', '-')}"
        )
    print("RESULT: " + ("PASS (SBOM 已生成且结构有效)" if ok else "FAIL (SBOM 缺失或结构无效)"))

    write_report(args.report, report)
    return 0 if ok else 1


def main() -> None:
    parser = argparse.ArgumentParser(description="CI 依赖漏洞门禁与 SBOM 校验")
    sub = parser.add_subparsers(dest="command", required=True)

    p_rust = sub.add_parser("rust", help="解析 cargo-audit JSON 并按高危阻断、中低危报告")
    p_rust.add_argument("--input", required=True)
    p_rust.add_argument("--stderr", default="")
    p_rust.add_argument("--report", default="")
    p_rust.set_defaults(func=cmd_rust)

    p_npm = sub.add_parser("npm", help="解析 npm audit JSON 并按高危阻断、中低危报告")
    p_npm.add_argument("--input", required=True)
    p_npm.add_argument("--stderr", default="")
    p_npm.add_argument("--baseline", default="")
    p_npm.add_argument("--registry", default="")
    p_npm.add_argument("--report", default="")
    p_npm.set_defaults(func=cmd_npm)

    p_sbom = sub.add_parser("sbom", help="校验 CycloneDX SBOM 文件结构")
    p_sbom.add_argument("--dir", required=True)
    p_sbom.add_argument("--report", default="")
    p_sbom.set_defaults(func=cmd_sbom)

    args = parser.parse_args()
    sys.exit(args.func(args))


if __name__ == "__main__":
    main()
