#!/usr/bin/env python3
"""Functional stock-release checks after load: pending cancel releases locked stock;
paid -> refund_only after-sale refunds without wrongly releasing/unlocking stock."""
import json
import os
import time
from datetime import datetime, timezone
from pathlib import Path

import psycopg
import urllib.request
import urllib.error

API = os.environ.get("API_BASE", "http://127.0.0.1:18510")
PG_URL = os.environ.get("PG_ADMIN_URL", "postgres://postgres:perf2_pg_super@127.0.0.1:55433/hope_perf2")
SIGN_PORT = 18511
OUT = "/tmp/perf-work2/functional_checks.json"


def http_json(method, url, body=None, token=None, timeout=20):
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(url, data=data, method=method)
    req.add_header("content-type", "application/json")
    if token:
        req.add_header("authorization", f"Bearer {token}")
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw = resp.read().decode()
            return resp.status, (json.loads(raw) if raw else {})
    except urllib.error.HTTPError as e:
        raw = e.read().decode()
        try:
            parsed = json.loads(raw) if raw else {}
        except Exception:
            parsed = {"raw": raw}
        return e.code, parsed


def api(method, path, body=None, token=None):
    return http_json(method, f"{API}{path}", body, token)


def balance(conn, sku_id):
    row = conn.execute("SELECT on_hand, locked FROM inventory_balance WHERE sku_id=%s", (sku_id,)).fetchone()
    return {"on_hand": int(row[0]), "locked": int(row[1])}


def ledger_rows(conn, doc_no):
    rows = conn.execute(
        "SELECT biz_type, sku_id, change_qty, on_hand_before, on_hand_after, locked_before, locked_after "
        "FROM inventory_ledger WHERE doc_type='order' AND doc_no=%s ORDER BY id",
        (doc_no,),
    ).fetchall()
    return [
        {
            "biz_type": r[0], "sku_id": int(r[1]), "change_qty": int(r[2]),
            "on_hand_before": int(r[3]), "on_hand_after": int(r[4]),
            "locked_before": int(r[5]), "locked_after": int(r[6]),
        }
        for r in rows
    ]


def main():
    tokens = json.loads(Path("/tmp/perf-work2/tokens.json").read_text())
    catalog = json.loads(Path("/tmp/perf-work2/catalog.json").read_text())
    admin_login = api("POST", "/admin/auth/login", {"phone": "13800000001", "password": "AdminPass1"})
    assert admin_login[0] == 200 and admin_login[1].get("token"), f"admin login failed: {admin_login}"
    admin_token = admin_login[1]["token"]

    ts = str(int(time.time() * 1000))
    conn = psycopg.connect(PG_URL, autocommit=True)
    results = {"started_at": datetime.now(timezone.utc).isoformat(), "cancel_checks": [], "refund_checks": []}
    failures = []

    # ---------- pending cancel: lock must be released ----------
    cancel_sku = catalog["all_sku_ids"][-10]
    for i in range(5):
        user = tokens[(i * 37 + 11) % len(tokens)]
        b0 = balance(conn, cancel_sku)
        nonce = f"fnc-c{ts}-{i}"
        st, order = api("POST", "/mp/orders", {
            "sku_id": cancel_sku, "qty": 1, "address_id": user["address_id"], "nonce": nonce,
        }, user["token"])
        entry = {"i": i, "order_create_status": st, "sku_id": cancel_sku, "before": b0}
        if st != 200:
            entry["error"] = order
            results["cancel_checks"].append(entry)
            failures.append(f"cancel[{i}] create failed {st}")
            continue
        order_id = order["id"]
        order_no = order["order_no"]
        b1 = balance(conn, cancel_sku)
        entry["after_lock"] = b1
        entry["order_no"] = order_no
        cst, cancelled = api("POST", f"/mp/orders/{order_id}/cancel", {}, user["token"])
        b2 = balance(conn, cancel_sku)
        entry["cancel_status"] = cst
        entry["after_cancel"] = b2
        entry["order_status_after"] = cancelled.get("status")
        entry["ledger"] = ledger_rows(conn, order_no)
        ok = (
            st == 200
            and b1["locked"] == b0["locked"] + 1 and b1["on_hand"] == b0["on_hand"]
            and cst == 200 and cancelled.get("status") == "cancelled"
            and b2["locked"] == b0["locked"] and b2["on_hand"] == b0["on_hand"]
            and sorted([r["biz_type"] for r in entry["ledger"]]) == ["lock", "unlock"]
            and sum(r["change_qty"] for r in entry["ledger"]) == 0
        )
        entry["pass"] = ok
        results["cancel_checks"].append(entry)
        if not ok:
            failures.append(f"cancel[{i}] check failed")

    # ---------- refund only after paid -> completed ----------
    refund_sku = catalog["all_sku_ids"][-30]
    for i in range(2):
        user = tokens[(i * 53 + 17) % len(tokens)]
        b0 = balance(conn, refund_sku)
        nonce = f"fnc-r{ts}-{i}"
        st, order = api("POST", "/mp/orders", {
            "sku_id": refund_sku, "qty": 1, "address_id": user["address_id"], "nonce": nonce,
        }, user["token"])
        entry = {"i": i, "sku_id": refund_sku, "before": b0, "order_create_status": st}
        if st != 200:
            entry["error"] = order
            results["refund_checks"].append(entry)
            failures.append(f"refund[{i}] create failed {st}")
            continue
        order_id = order["id"]
        order_no = order["order_no"]
        pay_amount = order["pay_amount"]
        # sign + notify mock payment
        txn = f"TFNC{ts}{i}"
        sst, signed = http_json("POST", f"http://127.0.0.1:{SIGN_PORT}/sign", {
            "outTradeNo": order_no, "transactionId": txn, "amountCents": pay_amount,
        })
        entry["sign_status"] = sst
        if sst != 200:
            entry["error"] = signed
            results["refund_checks"].append(entry)
            failures.append(f"refund[{i}] sign failed {sst}")
            continue
        req = urllib.request.Request(f"{API}/mp/payments/wechat/notify", data=signed["rawBody"].encode(), method="POST")
        req.add_header("content-type", "application/json")
        for k, v in signed["headers"].items():
            req.add_header(k, v)
        try:
            with urllib.request.urlopen(req, timeout=20) as resp:
                nst = resp.status
                notify = json.loads(resp.read().decode())
        except urllib.error.HTTPError as e:
            nst = e.code
            notify = {"raw": e.read().decode()}
        entry["notify_status"] = nst
        entry["notify_body"] = notify
        b1 = balance(conn, refund_sku)
        entry["after_pay"] = b1
        pay_ok = (
            nst == 200 and notify.get("result") == "success" and notify.get("order_status") == "paid"
            and b1["on_hand"] == b0["on_hand"] - 1 and b1["locked"] == b0["locked"]
        )
        # ship
        ship_st, ship_body = api("POST", f"/admin/orders/{order_id}/ship", {
            "company": "顺丰速运", "tracking_no": f"SF{ts}{i}",
        }, admin_token)
        entry["ship_status"] = ship_st
        # confirm receipt
        cr_st, cr_body = api("POST", f"/mp/orders/{order_id}/confirm-receipt", {}, user["token"])
        entry["confirm_status"] = cr_st
        entry["confirm_order_status"] = cr_body.get("status")
        # after-sale apply
        items = cr_body.get("items") or []
        order_item_id = items[0]["id"] if items else None
        as_st, as_body = api("POST", f"/mp/orders/{order_id}/after-sales", {
            "type": "refund_only", "reason": "压测后退款核对", "items": [{"order_item_id": order_item_id, "qty": 1}],
        }, user["token"])
        entry["after_sale_status"] = as_st
        entry["after_sale"] = {k: as_body.get(k) for k in ("id", "after_sale_no", "status", "amount", "type")} if isinstance(as_body, dict) else as_body
        ap_st, ap_body = (0, {})
        if as_st == 200 and as_body.get("id"):
            ap_st, ap_body = api("POST", f"/admin/after-sales/{as_body['id']}/approve", {}, admin_token)
            entry["approve_status"] = ap_st
            entry["approve_body"] = {k: ap_body.get(k) for k in ("id", "status", "amount")} if isinstance(ap_body, dict) else ap_body
        d_st, detail = api("GET", f"/mp/orders/{order_id}", None, user["token"])
        entry["final_order"] = {
            k: detail.get(k) for k in ("status", "pay_amount", "refunded_amount")
        } if isinstance(detail, dict) else detail
        refunds = detail.get("refunds") if isinstance(detail, dict) else None
        entry["refunds"] = refunds
        b2 = balance(conn, refund_sku)
        entry["after_refund"] = b2
        entry["ledger"] = ledger_rows(conn, order_no)
        # after refund: stock stays deducted (no release/unlock); refund success full amount
        refund_ok = False
        if isinstance(refunds, list) and len(refunds) >= 1:
            refund_ok = any(str(r.get("status")) == "success" for r in refunds)
        ok = (
            pay_ok
            and ship_st == 200
            and cr_st == 200 and cr_body.get("status") == "completed"
            and as_st == 200
            and ap_st == 200
            and detail.get("status") == "refunded"
            and detail.get("refunded_amount") == pay_amount
            and refund_ok
            and b2 == b1
            and sorted([r["biz_type"] for r in entry["ledger"]]) == ["deduct", "lock"]
        )
        entry["pass"] = ok
        results["refund_checks"].append(entry)
        if not ok:
            failures.append(f"refund[{i}] check failed")

    conn.close()
    results["passed"] = len(failures) == 0
    results["failures"] = failures
    results["finished_at"] = datetime.now(timezone.utc).isoformat()
    Path(OUT).write_text(json.dumps(results, ensure_ascii=False, indent=2))
    print(json.dumps({"passed": results["passed"], "failures": failures,
                      "cancel": [(c.get("pass"), c.get("order_no")) for c in results["cancel_checks"]],
                      "refund": [(c.get("pass"), c.get("order_no"), c.get("final_order")) for c in results["refund_checks"]]},
                     ensure_ascii=False))


if __name__ == "__main__":
    main()
