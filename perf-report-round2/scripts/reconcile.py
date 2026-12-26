#!/usr/bin/env python3
"""Post-load consistency & reconciliation checks (read-only SQL against isolated perf DB)."""
import json
import os
from datetime import datetime, timezone
from pathlib import Path

import psycopg

PG_URL = os.environ.get("PG_ADMIN_URL", "postgres://postgres:perf2_pg_super@127.0.0.1:55433/hope_perf2")
OUT = "/tmp/perf-work2/reconciliation.json"

PAID_STATUSES = "('paid','shipped','completed','refunded')"

CHECKS = [
    ("inventory_on_hand_negative", "SELECT count(*) FROM inventory_balance WHERE on_hand < 0"),
    ("inventory_locked_negative", "SELECT count(*) FROM inventory_balance WHERE locked < 0"),
    ("inventory_locked_gt_on_hand", "SELECT count(*) FROM inventory_balance WHERE locked > on_hand"),
    (
        "ledger_continuity_breaks",
        """
        SELECT count(*) FROM (
          SELECT sku_id, on_hand_before, locked_before,
                 lag(on_hand_after) OVER (PARTITION BY sku_id ORDER BY id) AS prev_oh,
                 lag(locked_after) OVER (PARTITION BY sku_id ORDER BY id) AS prev_lk
          FROM inventory_ledger
        ) t WHERE prev_oh IS NOT NULL AND (on_hand_before <> prev_oh OR locked_before <> prev_lk)
        """,
    ),
    (
        "balance_vs_latest_ledger_mismatch",
        """
        WITH latest AS (
          SELECT DISTINCT ON (sku_id) sku_id, on_hand_after, locked_after
          FROM inventory_ledger ORDER BY sku_id, id DESC
        )
        SELECT count(*) FROM inventory_balance b FULL JOIN latest l USING (sku_id)
        WHERE b.sku_id IS NULL OR l.sku_id IS NULL
           OR b.on_hand <> l.on_hand_after OR b.locked <> l.locked_after
        """,
    ),
    (
        "on_hand_vs_seed_and_deduct_mismatch",
        """
        WITH d AS (
          SELECT sku_id, COALESCE(SUM(-change_qty), 0) AS deducted
          FROM inventory_ledger WHERE biz_type = 'deduct' GROUP BY sku_id
        )
        SELECT count(*) FROM inventory_balance b LEFT JOIN d USING (sku_id)
        WHERE b.on_hand <> 100000 - COALESCE(d.deducted, 0)
        """,
    ),
    (
        "locked_vs_order_ledger_mismatch",
        """
        WITH l AS (
          SELECT sku_id, COALESCE(SUM(change_qty), 0) AS locked_calc
          FROM inventory_ledger WHERE biz_type IN ('lock','unlock','deduct') GROUP BY sku_id
        )
        SELECT count(*) FROM inventory_balance b LEFT JOIN l USING (sku_id)
        WHERE b.locked <> COALESCE(l.locked_calc, 0)
        """,
    ),
    (
        "order_no_duplicates",
        "SELECT count(*) FROM (SELECT order_no FROM orders GROUP BY order_no HAVING count(*) > 1) t",
    ),
    (
        "create_idem_duplicates",
        "SELECT count(*) FROM (SELECT create_idempotency_key FROM orders GROUP BY 1 HAVING count(*) > 1) t",
    ),
    (
        "payment_txn_duplicates",
        "SELECT count(*) FROM (SELECT transaction_id FROM payment GROUP BY 1 HAVING count(*) > 1) t",
    ),
    (
        "orders_non_conforming_order_no",
        "SELECT count(*) FROM orders WHERE order_no !~ '^HP[0-9]{16}$'",
    ),
    (
        "paid_orders_without_success_payment",
        f"""
        SELECT count(*) FROM orders o WHERE o.status IN {PAID_STATUSES}
        AND NOT EXISTS (SELECT 1 FROM payment p WHERE p.order_id = o.id AND p.status = 'success')
        """,
    ),
    (
        "payment_amount_mismatch",
        """
        SELECT count(*) FROM payment p JOIN orders o ON o.id = p.order_id
        WHERE p.status = 'success' AND p.pay_amount <> o.pay_amount
        """,
    ),
    (
        "payment_without_order",
        "SELECT count(*) FROM payment p LEFT JOIN orders o ON o.id = p.order_id WHERE o.id IS NULL",
    ),
    (
        "paid_orders_missing_lock",
        f"""
        SELECT count(*) FROM orders o WHERE o.status IN {PAID_STATUSES}
        AND EXISTS (
          SELECT 1 FROM order_item i WHERE i.order_id = o.id AND NOT EXISTS (
            SELECT 1 FROM inventory_ledger l
            WHERE l.doc_type = 'order' AND l.doc_no = o.order_no AND l.biz_type = 'lock'
              AND l.sku_id = i.sku_id AND l.change_qty = i.qty
          )
        )
        """,
    ),
    (
        "paid_orders_missing_deduct",
        f"""
        SELECT count(*) FROM orders o WHERE o.status IN {PAID_STATUSES}
        AND EXISTS (
          SELECT 1 FROM order_item i WHERE i.order_id = o.id AND NOT EXISTS (
            SELECT 1 FROM inventory_ledger l
            WHERE l.doc_type = 'order' AND l.doc_no = o.order_no AND l.biz_type = 'deduct'
              AND l.sku_id = i.sku_id AND l.change_qty = -i.qty
          )
        )
        """,
    ),
    (
        "paid_orders_missing_marketing_side_effect",
        """
        SELECT count(*) FROM orders o WHERE o.status IN ('paid','shipped','completed','refunded')
        AND NOT EXISTS (SELECT 1 FROM growth_ledger g WHERE g.order_no = o.order_no)
        """,
    ),
    (
        "paid_orders_with_unlock",
        f"""
        SELECT count(DISTINCT l.doc_no) FROM inventory_ledger l
        JOIN orders o ON o.order_no = l.doc_no
        WHERE l.doc_type = 'order' AND l.biz_type = 'unlock' AND o.status IN {PAID_STATUSES}
        """,
    ),
    (
        "pending_orders_lock_deduct_anomaly",
        """
        SELECT count(*) FROM orders o WHERE o.status = 'pending_pay' AND (
          EXISTS (SELECT 1 FROM inventory_ledger l WHERE l.doc_type='order' AND l.doc_no=o.order_no AND l.biz_type='deduct')
          OR EXISTS (
            SELECT 1 FROM order_item i WHERE i.order_id = o.id AND NOT EXISTS (
              SELECT 1 FROM inventory_ledger l WHERE l.doc_type='order' AND l.doc_no=o.order_no
                AND l.biz_type='lock' AND l.sku_id=i.sku_id AND l.change_qty=i.qty
            )
          )
        )
        """,
    ),
    (
        "cancelled_orders_release_anomaly",
        """
        SELECT count(*) FROM orders o WHERE o.status = 'cancelled' AND (
          EXISTS (SELECT 1 FROM inventory_ledger l WHERE l.doc_type='order' AND l.doc_no=o.order_no AND l.biz_type='deduct')
          OR EXISTS (
            SELECT 1 FROM order_item i WHERE i.order_id = o.id AND NOT EXISTS (
              SELECT 1 FROM inventory_ledger l WHERE l.doc_type='order' AND l.doc_no=o.order_no
                AND l.biz_type='lock' AND l.sku_id=i.sku_id AND l.change_qty=i.qty
            )
          )
          OR EXISTS (
            SELECT 1 FROM order_item i WHERE i.order_id = o.id AND NOT EXISTS (
              SELECT 1 FROM inventory_ledger l WHERE l.doc_type='order' AND l.doc_no=o.order_no
                AND l.biz_type='unlock' AND l.sku_id=i.sku_id AND l.change_qty=-i.qty
            )
          )
        )
        """,
    ),
    (
        "order_ledger_docs_without_order",
        """
        SELECT count(DISTINCT l.doc_no) FROM inventory_ledger l
        LEFT JOIN orders o ON o.order_no = l.doc_no
        WHERE l.doc_type = 'order' AND o.id IS NULL
        """,
    ),
    (
        "deduct_ledger_without_success_payment",
        """
        SELECT count(*) FROM inventory_ledger l
        LEFT JOIN orders o ON o.order_no = l.doc_no
        LEFT JOIN payment p ON p.order_id = o.id AND p.status = 'success'
        WHERE l.doc_type = 'order' AND l.biz_type = 'deduct' AND p.id IS NULL
        """,
    ),
    (
        "paid_qty_vs_deduct_qty_mismatch_per_sku",
        f"""
        WITH p AS (
          SELECT i.sku_id, SUM(i.qty) AS paid_qty
          FROM order_item i JOIN orders o ON o.id = i.order_id
          WHERE o.status IN {PAID_STATUSES} GROUP BY i.sku_id
        ), d AS (
          SELECT sku_id, SUM(-change_qty) AS ded_qty
          FROM inventory_ledger WHERE biz_type = 'deduct' GROUP BY sku_id
        )
        SELECT count(*) FROM p FULL JOIN d USING (sku_id)
        WHERE COALESCE(p.paid_qty, 0) <> COALESCE(d.ded_qty, 0)
        """,
    ),
    (
        "refunded_amount_vs_success_refund_sum_mismatch",
        """
        SELECT count(*) FROM orders o
        WHERE o.refunded_amount <> COALESCE(
          (SELECT SUM(r.amount) FROM refund r WHERE r.order_id = o.id AND r.status = 'success'), 0
        )
        """,
    ),
    (
        "refunded_orders_not_fully_refunded",
        """
        SELECT count(*) FROM orders o
        WHERE o.status = 'refunded' AND o.refunded_amount <> o.pay_amount
        """,
    ),
    (
        "refund_without_order_or_after_sale_bad",
        """
        SELECT count(*) FROM refund r LEFT JOIN orders o ON o.id = r.order_id WHERE o.id IS NULL
        """,
    ),
    (
        "inventory_release_failed_anomalies",
        "SELECT count(*) FROM order_anomaly WHERE type IN ('inventory_release_failed','inventory_deduct_failed')",
    ),
    (
        "open_anomalies_total",
        "SELECT count(*) FROM order_anomaly WHERE status = 'open'",
    ),
    (
        "side_effect_task_pending",
        "SELECT count(*) FROM order_side_effect_task WHERE status = 'pending'",
    ),
    (
        "paid_orders_missing_side_effect_tasks",
        f"""
        SELECT count(*) FROM orders o WHERE o.status IN {PAID_STATUSES}
        AND (
          NOT EXISTS (SELECT 1 FROM order_side_effect_task t WHERE t.order_no = o.order_no AND t.task_type = 'marketing_paid')
          OR NOT EXISTS (SELECT 1 FROM order_side_effect_task t WHERE t.order_no = o.order_no AND t.task_type = 'commission_snapshot')
        )
        """,
    ),
]

FACTS = [
    ("orders_by_status", "SELECT status, count(*) FROM orders GROUP BY 1 ORDER BY 1"),
    ("payments_by_status", "SELECT status, count(*) FROM payment GROUP BY 1 ORDER BY 1"),
    ("ledger_by_biz_type", "SELECT biz_type, count(*), SUM(change_qty) FROM inventory_ledger GROUP BY 1 ORDER BY 1"),
    ("order_doc_ledger_by_biz_type", "SELECT biz_type, count(*), SUM(change_qty) FROM inventory_ledger WHERE doc_type='order' GROUP BY 1 ORDER BY 1"),
    ("refunds_by_status", "SELECT status, count(*), SUM(amount) FROM refund GROUP BY 1 ORDER BY 1"),
    ("after_sales_by_status", "SELECT status, count(*), SUM(amount) FROM after_sale GROUP BY 1 ORDER BY 1"),
    ("anomalies_by_type", "SELECT type, count(*) FROM order_anomaly GROUP BY 1 ORDER BY 1"),
    ("inventory_totals", "SELECT count(*), SUM(on_hand), SUM(locked), MIN(on_hand), MAX(on_hand), MIN(locked), MAX(locked) FROM inventory_balance"),
    ("pending_pay_orders_locked_qty", "SELECT count(*), COALESCE(SUM(i.qty),0) FROM orders o JOIN order_item i ON i.order_id=o.id WHERE o.status='pending_pay'"),
    ("paid_orders_missing_deduct_totals", "SELECT count(*), COALESCE(SUM(i.qty),0) FROM orders o JOIN order_item i ON i.order_id=o.id WHERE o.status IN ('paid','shipped','completed','refunded') AND NOT EXISTS (SELECT 1 FROM inventory_ledger l WHERE l.doc_type='order' AND l.doc_no=o.order_no AND l.biz_type='deduct' AND l.sku_id=i.sku_id AND l.change_qty=-i.qty)"),
    ("orphan_lock_ledger_rows", "SELECT count(*), COALESCE(SUM(l.change_qty),0) FROM inventory_ledger l LEFT JOIN orders o ON o.order_no=l.doc_no WHERE l.doc_type='order' AND o.id IS NULL"),
    ("pre_abort_window_paid_missing_deduct", f"SELECT count(*) FROM orders o WHERE o.status IN {PAID_STATUSES} AND o.created_at < '2026-12-26 21:06:20+08' AND EXISTS (SELECT 1 FROM order_item i WHERE i.order_id=o.id AND NOT EXISTS (SELECT 1 FROM inventory_ledger l WHERE l.doc_type='order' AND l.doc_no=o.order_no AND l.biz_type='deduct' AND l.sku_id=i.sku_id AND l.change_qty=-i.qty))"),
    ("pre_abort_window_paid_missing_growth", "SELECT count(*) FROM orders o WHERE o.status IN ('paid','shipped','completed','refunded') AND o.created_at < '2026-12-26 21:06:20+08' AND NOT EXISTS (SELECT 1 FROM growth_ledger g WHERE g.order_no=o.order_no)"),
    ("pre_abort_window_orphan_locks", "SELECT count(*) FROM inventory_ledger l LEFT JOIN orders o ON o.order_no=l.doc_no WHERE l.doc_type='order' AND o.id IS NULL AND l.created_at < '2026-12-26 21:06:20+08'"),
    ("deduct_qty_total", "SELECT COALESCE(SUM(-change_qty),0) FROM inventory_ledger WHERE biz_type='deduct'"),
    ("order_qty_total_paid", f"SELECT COALESCE(SUM(i.qty),0) FROM order_item i JOIN orders o ON o.id=i.order_id WHERE o.status IN {PAID_STATUSES}"),
    ("users_total", 'SELECT count(*) FROM "user"'),
    ("products_on_sale", "SELECT count(*) FROM product WHERE status='on_sale' AND deleted_at IS NULL"),
    ("side_effect_tasks_by_type_status", "SELECT task_type, status, count(*), COALESCE(SUM(attempts),0), count(*) FILTER (WHERE last_error IS NOT NULL) FROM order_side_effect_task GROUP BY 1,2 ORDER BY 1,2"),
    ("side_effect_tasks_attempts_hist", "SELECT attempts, count(*) FROM order_side_effect_task GROUP BY 1 ORDER BY 1"),
    ("anomalies_by_type_status", "SELECT type, status, count(*) FROM order_anomaly GROUP BY 1,2 ORDER BY 1,2"),
    ("marketing_order_count", "SELECT count(*) FROM marketing_order"),
    ("growth_ledger_count", "SELECT count(*) FROM growth_ledger"),
]


def main():
    conn = psycopg.connect(PG_URL, autocommit=True)
    checks = []
    failures = []
    for name, sql in CHECKS:
        val = conn.execute(sql).fetchone()[0]
        val = int(val)
        ok = val == 0
        checks.append({"check": name, "value": val, "pass": ok})
        if not ok:
            failures.append(name)
    facts = {}
    for name, sql in FACTS:
        rows = conn.execute(sql).fetchall()
        facts[name] = [
            [int(x) if isinstance(x, (int,)) else (str(x) if x is not None else None) for x in row]
            for row in rows
        ]
    conn.close()
    # pool timeout occurrences from app log + per-tier meta
    pool = {"app_log_total": 0, "per_tier_sum": 0, "per_tier": {}}
    try:
        log_path = Path("/tmp/perf2-logs/shop-api.log")
        if log_path.exists():
            for line in log_path.read_text(errors="replace").splitlines():
                if "pool timed out" in line.lower():
                    pool["app_log_total"] += 1
    except Exception as exc:
        pool["log_error"] = str(exc)
    for scenario in ["read", "write"]:
        for vus in [100, 300, 500]:
            mp = Path(f"/tmp/perf-work2/tiers/{scenario}_{vus}/meta.json")
            if mp.exists():
                m = json.loads(mp.read_text())
                n = int(m.get("pool_timeouts_total", 0) or 0)
                pool["per_tier"][f"{scenario}_{vus}"] = n
                pool["per_tier_sum"] += n
    out = {
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "passed": len(failures) == 0,
        "failures": failures,
        "checks": checks,
        "facts": facts,
        "pool_timed_out": pool,
    }
    Path(OUT).write_text(json.dumps(out, ensure_ascii=False, indent=2))
    print(json.dumps({"passed": out["passed"], "failures": failures, "checks": len(checks), "pool_timed_out": pool}, ensure_ascii=False))
    for c in checks:
        print(f"{'PASS' if c['pass'] else 'FAIL'} {c['check']} = {c['value']}")


if __name__ == "__main__":
    main()
