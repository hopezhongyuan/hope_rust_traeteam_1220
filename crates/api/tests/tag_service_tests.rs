mod common;

use std::sync::atomic::{AtomicI64, Ordering};

use axum::http::{Method, StatusCode};
use chrono::Duration;
use common::*;
use serde_json::{json, Value};
use shop_domain::tag::TagCouponReference;

static SEQ: AtomicI64 = AtomicI64::new(1);

fn next_seq() -> i64 {
    SEQ.fetch_add(1, Ordering::Relaxed)
}

async fn seed_user(env: &TestEnv) -> i64 {
    let seq = next_seq();
    sqlx::query_scalar(
        "INSERT INTO \"user\" (user_no, nickname, avatar_url, phone_cipher, phone_hash, phone_masked, level_value, level_name, status, registered_at) \
         VALUES ($1, $2, '/assets/default-avatar.png', 'cipher', $3, '138****1234', 1, '普通会员', 1, $4) RETURNING id",
    )
    .bind(format!("U{:06}", 100_000 + (seq % 800_000)))
    .bind(format!("服务测试{}", seq % 10_000))
    .bind(format!("{:064x}", seq))
    .bind(fixed_now() - Duration::days(40))
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

async fn seed_paid_order(env: &TestEnv, user_id: i64, cents: i32) -> i64 {
    let seq = next_seq();
    sqlx::query_scalar(
        "INSERT INTO orders (order_no, user_id, status, item_amount, pay_amount, refunded_amount, create_idempotency_key, paid_at, created_at) \
         VALUES ($1, $2, 'paid', $3, $3, 0, $4, $5, $5) RETURNING id",
    )
    .bind(format!("HP{:016}", 900_000_000_000_000 + seq))
    .bind(user_id)
    .bind(cents)
    .bind(format!("tag-svc-idem-{seq}"))
    .bind(fixed_now())
    .fetch_one(&env.pool)
    .await
    .unwrap()
}

async fn create_manual(env: &TestEnv, name: &str) -> i64 {
    let (st, b) = request(
        env,
        Method::POST,
        "/admin/tags",
        Some((9301, "tag:manage")),
        Some(json!({"name": name, "layer": "manual"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    b["id"].as_i64().unwrap()
}

async fn create_auto(env: &TestEnv, name: &str, layer: &str, cond: Value) -> i64 {
    let (st, b) = request(
        env,
        Method::POST,
        "/admin/tags",
        Some((9301, "tag:manage")),
        Some(json!({
            "name": name,
            "layer": layer,
            "rule": {"match": "all", "conditions": [cond]}
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    b["id"].as_i64().unwrap()
}

#[tokio::test]
async fn tag_coupon_reference_gateway_blocks_delete_and_merge() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let src = create_manual(&env, "券引用源标签").await;
    let dst = create_manual(&env, "券引用目标").await;
    let u = seed_user(&env).await;

    request(
        &env,
        Method::POST,
        &format!("/admin/users/{u}/tags"),
        Some((9302, "tag:assign")),
        Some(json!({"tag_ids": [src], "reason": "准备引用成员"})),
    )
    .await;

    // 未引用时接口网关返回空 -> 可正常删除；先测试引用拦截
    env.tag_coupon_refs.set(
        src,
        vec![TagCouponReference {
            template_id: 501,
            template_name: "双十二新客券".to_string(),
        }],
    );

    let (st_del, b_del) = request(
        &env,
        Method::DELETE,
        &format!("/admin/tags/{src}"),
        Some((9301, "tag:manage")),
        None,
    )
    .await;
    assert_eq!(st_del, StatusCode::CONFLICT, "{b_del}");
    assert_eq!(b_del["code"], "TAG_IN_USE");
    assert!(
        b_del.to_string().contains("双十二新客券"),
        "应展示引用方: {b_del}"
    );

    let (st_mg, b_mg) = request(
        &env,
        Method::POST,
        &format!("/admin/tags/{src}/merge"),
        Some((9301, "tag:manage")),
        Some(json!({"target_tag_id": dst, "confirm": true})),
    )
    .await;
    assert_eq!(st_mg, StatusCode::CONFLICT, "{b_mg}");
    assert_eq!(b_mg["code"], "TAG_IN_USE");
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT status FROM user_tag WHERE id = $1")
            .bind(src)
            .fetch_one(&env.pool)
            .await
            .unwrap(),
        "enabled"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
            .bind(src)
            .fetch_one(&env.pool)
            .await
            .unwrap(),
        1
    );

    // 解除引用（网关返回空）后删除成功
    env.tag_coupon_refs.set(src, vec![]);
    let (st_del_ok, b_ok) = request(
        &env,
        Method::DELETE,
        &format!("/admin/tags/{src}"),
        Some((9301, "tag:manage")),
        None,
    )
    .await;
    assert_eq!(st_del_ok, StatusCode::OK, "{b_ok}");

    // 自动标签软删同时停用规则，成员与日志保留但不再生效
    for i in 0..3 {
        let uu = seed_user(&env).await;
        seed_paid_order(&env, uu, 50_000).await;
        let _ = i;
    }
    let auto_t = create_auto(
        &env,
        "软删自动标签",
        "trade",
        json!({"field": "total_paid_amount", "op": "gte", "value": 100}),
    )
    .await;
    let m_before =
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
            .bind(auto_t)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(m_before, 3);
    let (st_ad, b_ad) = request(
        &env,
        Method::DELETE,
        &format!("/admin/tags/{auto_t}"),
        Some((9301, "tag:manage")),
        None,
    )
    .await;
    assert_eq!(st_ad, StatusCode::OK, "{b_ad}");
    let (a_status, deleted): (String, bool) =
        sqlx::query_as("SELECT status, deleted_at IS NOT NULL FROM user_tag WHERE id = $1")
            .bind(auto_t)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(a_status, "disabled", "软删自动标签同时停用规则");
    assert!(deleted);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
            .bind(auto_t)
            .fetch_one(&env.pool)
            .await
            .unwrap(),
        m_before,
        "成员关系保留"
    );

    env.cleanup().await;
}

#[tokio::test]
async fn tag_concurrent_rule_recalc_and_daily_job_idempotent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let mut users = Vec::new();
    for _ in 0..20 {
        let u = seed_user(&env).await;
        seed_paid_order(&env, u, 30_000).await;
        users.push(u);
    }
    // 一个停用标签验证每日任务只重算启用标签
    let disabled_tag = create_auto(
        &env,
        "停用自动标签",
        "trade",
        json!({"field": "total_paid_amount", "op": "gte", "value": 100}),
    )
    .await;
    request(
        &env,
        Method::PATCH,
        &format!("/admin/tags/{disabled_tag}"),
        Some((9301, "tag:manage")),
        Some(json!({"status": "disabled"})),
    )
    .await;
    sqlx::query("DELETE FROM user_tag_member WHERE tag_id = $1")
        .bind(disabled_tag)
        .execute(&env.pool)
        .await
        .unwrap();

    let tag_id = create_auto(
        &env,
        "并发实付满百",
        "trade",
        json!({"field": "total_paid_amount", "op": "gte", "value": 100}),
    )
    .await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
            .bind(tag_id)
            .fetch_one(&env.pool)
            .await
            .unwrap(),
        20
    );

    // 清空成员表（只追加日志不可删，记录基线增量），再并发跑规则保存重算 + 每日全量 + 手动重算
    sqlx::query("DELETE FROM user_tag_member WHERE tag_id = $1")
        .bind(tag_id)
        .execute(&env.pool)
        .await
        .unwrap();
    let add_logs_before: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_tag_member_log WHERE tag_id = $1 AND action = 'add'",
    )
    .bind(tag_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();

    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(9));
    let mut handles = Vec::new();
    for i in 0..8 {
        let svc = env.tags.clone();
        let b = barrier.clone();
        handles.push(tokio::spawn(async move {
            b.wait().await;
            if i % 2 == 0 {
                let out = svc.recalculate_tag(tag_id, "rule_save").await.unwrap();
                assert_eq!(out.status, "success");
            } else {
                let report = svc.run_daily_recalc().await.unwrap();
                assert_eq!(report.failed, 0);
            }
        }));
    }
    barrier.wait().await;
    for h in handles {
        h.await.unwrap();
    }

    let member_rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
            .bind(tag_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(member_rows, 20, "并发重算不重复打标、不只打一半");
    let stored_cnt: i64 =
        sqlx::query_scalar("SELECT member_count::bigint FROM user_tag WHERE id = $1")
            .bind(tag_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(stored_cnt, 20);
    let add_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_tag_member_log WHERE tag_id = $1 AND action = 'add'",
    )
    .bind(tag_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        add_logs - add_logs_before,
        20,
        "同一成员只写一次 add 日志（并发幂等）"
    );

    // 停用标签不被每日任务重算（仍 0 成员）
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
            .bind(disabled_tag)
            .fetch_one(&env.pool)
            .await
            .unwrap(),
        0
    );

    // 10 个用户退款后不再命中：并发跑移除也只写 10 条 remove 日志
    for u in &users[..10] {
        sqlx::query("UPDATE orders SET refunded_amount = pay_amount, status = 'refunded' WHERE user_id = $1")
            .bind(u)
            .execute(&env.pool)
            .await
            .unwrap();
    }
    let mut rm_handles = Vec::new();
    for i in 0..6 {
        let svc = env.tags.clone();
        rm_handles.push(tokio::spawn(async move {
            if i % 2 == 0 {
                let out = svc.recalculate_tag(tag_id, "schedule").await.unwrap();
                assert_eq!(out.status, "success");
            } else {
                svc.run_daily_recalc().await.unwrap();
            }
        }));
    }
    for h in rm_handles {
        h.await.unwrap();
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
            .bind(tag_id)
            .fetch_one(&env.pool)
            .await
            .unwrap(),
        10
    );
    let rm_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_tag_member_log WHERE tag_id = $1 AND action = 'remove'",
    )
    .bind(tag_id)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(rm_logs, 10);

    env.cleanup().await;
}

#[tokio::test]
async fn tag_recalc_failure_rolls_back_keeps_members_and_recovers() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let u1 = seed_user(&env).await;
    let u2 = seed_user(&env).await;
    seed_paid_order(&env, u1, 20_000).await;
    seed_paid_order(&env, u2, 20_000).await;
    sqlx::query("UPDATE \"user\" SET id = id WHERE id = $1")
        .bind(u2)
        .execute(&env.pool)
        .await
        .unwrap();

    // 只命中 u1（用 nickname 不可作条件，改用 orders 金额：给 u2 改成 50 元）
    sqlx::query("UPDATE orders SET item_amount = 5000, pay_amount = 5000 WHERE user_id = $1")
        .bind(u2)
        .execute(&env.pool)
        .await
        .unwrap();

    let tag_id = create_auto(
        &env,
        "原子回滚标签",
        "trade",
        json!({"field": "total_paid_amount", "op": "gte", "value": 100}),
    )
    .await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
            .bind(tag_id)
            .fetch_one(&env.pool)
            .await
            .unwrap(),
        1
    );

    // 更新规则为 >= 50 元（u1、u2 都命中，先清掉不命中差异：先造需要 remove u1 的规则更直接）
    // 改规则为会员等级 in [99]（无人能命中）-> 若不失败会 remove u1
    let (st_up, _) = request(
        &env,
        Method::PATCH,
        &format!("/admin/tags/{tag_id}"),
        Some((9301, "tag:manage")),
        Some(json!({"rule": {"match": "all", "conditions": [{"field": "member_level_id", "op": "in", "value": [99]}]}})),
    )
    .await;
    assert_eq!(st_up, StatusCode::OK);
    // 恢复成员状态为 u1 在成员表（直接重置并关掉日志差值干扰）
    sqlx::query("INSERT INTO user_tag_member (user_id, tag_id, source, matched_at) VALUES ($1, $2, 'auto', now()) ON CONFLICT DO NOTHING")
        .bind(u1)
        .bind(tag_id)
        .execute(&env.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE user_tag SET member_count = 1, last_run_status = 'success' WHERE id = $1")
        .bind(tag_id)
        .execute(&env.pool)
        .await
        .unwrap();
    // 改成只命中 u2 的规则（paid_order_count eq 0 对两人都不成立 -> 用 total_paid_amount lt 100 会命中 u2 不命中 u1！）
    sqlx::query("UPDATE user_tag SET rule_json = $2 WHERE id = $1")
        .bind(tag_id)
        .bind(json!({"match": "all", "conditions": [{"field": "total_paid_amount", "op": "lt", "value": 100}]}))
        .execute(&env.pool)
        .await
        .unwrap();

    // 注入失败：向 user_tag_member_log 插入失败触发器（删除成员语句已执行、写日志阶段失败 -> 必须整事务回滚！）
    sqlx::raw_sql(
        "CREATE FUNCTION tag_test_fail_log() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN RAISE EXCEPTION 'injected tag log failure'; END $$; \
         CREATE TRIGGER trg_tag_test_fail_log BEFORE INSERT ON user_tag_member_log \
         FOR EACH ROW EXECUTE FUNCTION tag_test_fail_log();",
    )
    .execute(&env.pool)
    .await
    .unwrap();

    let log_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_tag_member_log")
        .fetch_one(&env.pool)
        .await
        .unwrap();

    let out = env.tags.recalculate_tag(tag_id, "manual").await.unwrap();
    assert_eq!(out.status, "failed", "{out:?}");

    // 成员保持上次结果（u1 仍在，u2 未进，没打一半），member_count 仍为 1
    let still_member: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1 AND user_id = $2",
    )
    .bind(tag_id)
    .bind(u1)
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(still_member, 1, "失败事务必须回滚删除");
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1 AND user_id = $2"
        )
        .bind(tag_id)
        .bind(u2)
        .fetch_one(&env.pool)
        .await
        .unwrap(),
        0
    );
    let mc: i64 = sqlx::query_scalar("SELECT member_count::bigint FROM user_tag WHERE id = $1")
        .bind(tag_id)
        .fetch_one(&env.pool)
        .await
        .unwrap();
    assert_eq!(mc, 1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM user_tag_member_log")
            .fetch_one(&env.pool)
            .await
            .unwrap(),
        log_before,
        "失败不留部分成员日志"
    );

    // 状态置 failed，user_tag_rule_run 记录失败原因与重试（3 次尝试 -> 3 条 failed 记录）
    let lrs: Option<String> =
        sqlx::query_scalar("SELECT last_run_status FROM user_tag WHERE id = $1")
            .bind(tag_id)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(lrs.as_deref(), Some("failed"));
    let failed_runs: Vec<(i64, String, Option<String>)> = sqlx::query_as(
        "SELECT tag_id, status, error FROM user_tag_rule_run WHERE tag_id = $1 AND status = 'failed'",
    )
    .bind(tag_id)
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(
        failed_runs.len(),
        3,
        "失败自动重试 3 次（共 3 次尝试失败记录）: {failed_runs:?}"
    );
    assert!(failed_runs.iter().all(|r| r
        .2
        .as_deref()
        .unwrap_or("")
        .contains("injected tag log failure")));

    // 页面详情返回最近失败原因
    let (_, b_detail) = request(
        &env,
        Method::GET,
        &format!("/admin/tags/{tag_id}"),
        Some((9303, "tag:read")),
        None,
    )
    .await;
    assert_eq!(b_detail["last_run_status"], "failed");
    assert!(b_detail["last_run_error"]
        .as_str()
        .unwrap_or("")
        .contains("injected tag log failure"));

    // 撤掉故障触发器后手动重新重算 -> 成功并正确切换成员 {u2}
    sqlx::raw_sql("DROP TRIGGER IF EXISTS trg_tag_test_fail_log ON user_tag_member_log; DROP FUNCTION IF EXISTS tag_test_fail_log();")
        .execute(&env.pool)
        .await
        .unwrap();
    let out_ok = env.tags.recalculate_tag(tag_id, "manual").await.unwrap();
    assert_eq!(out_ok.status, "success");
    assert_eq!(out_ok.member_count, 1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1 AND user_id = $2"
        )
        .bind(tag_id)
        .bind(u2)
        .fetch_one(&env.pool)
        .await
        .unwrap(),
        1
    );

    env.cleanup().await;
}

#[tokio::test]
async fn tag_recalculate_user_tags_event_idempotent_and_manual_preserved() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let u1 = seed_user(&env).await;
    let u2 = seed_user(&env).await;
    seed_paid_order(&env, u1, 15_000).await;

    // 直接落一个未运行过的自动标签，验证单用户重算幂等（重复投递只打一次、只写一条日志 TAG-E-13）
    let t1: i64 = sqlx::query_scalar(
        "INSERT INTO user_tag (name, layer, rule_json, rule_version, status, created_at, updated_at) \
         VALUES ('事件交易满百', 'trade', $1, 1, 'enabled', now(), now()) RETURNING id",
    )
    .bind(json!({"match": "all", "conditions": [{"field": "total_paid_amount", "op": "gte", "value": 100}]}))
    .fetch_one(&env.pool)
    .await
    .unwrap();

    for _ in 0..3 {
        env.tags.recalculate_user_tags(u1, "event").await.unwrap();
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1")
            .bind(t1)
            .fetch_one(&env.pool)
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM user_tag_member_log WHERE tag_id = $1 AND action = 'add'"
        )
        .bind(t1)
        .fetch_one(&env.pool)
        .await
        .unwrap(),
        1
    );

    // 手工标签不受自动重算影响（手动优先 TAG-N-06）
    let m1 = create_manual(&env, "手动优先手工标签").await;
    request(
        &env,
        Method::POST,
        &format!("/admin/users/{u2}/tags"),
        Some((9302, "tag:assign")),
        Some(json!({"tag_ids": [m1], "reason": "手动保留"})),
    )
    .await;
    env.tags.recalculate_user_tags(u2, "event").await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM user_tag_member WHERE tag_id = $1 AND user_id = $2"
        )
        .bind(m1)
        .bind(u2)
        .fetch_one(&env.pool)
        .await
        .unwrap(),
        1
    );

    env.cleanup().await;
}

#[tokio::test]
async fn tag_concurrent_manual_assign_never_exceeds_20_and_counts_consistent() {
    if !require_env() {
        return;
    }
    let env = TestEnv::new().await.unwrap();
    let uid = seed_user(&env).await;

    // 预置 10 个已有手工标签
    for i in 0..10 {
        let t = create_manual(&env, &format!("已有标签{i}")).await;
        sqlx::query("INSERT INTO user_tag_member (user_id, tag_id, source, matched_at) VALUES ($1, $2, 'manual', now())")
            .bind(uid)
            .bind(t)
            .execute(&env.pool)
            .await
            .unwrap();
        sqlx::query("UPDATE user_tag SET member_count = 1 WHERE id = $1")
            .bind(t)
            .execute(&env.pool)
            .await
            .unwrap();
    }

    let mut candidate_tags = Vec::new();
    for i in 0..20 {
        candidate_tags.push(create_manual(&env, &format!("并发候选{i}")).await);
    }

    let actor = shop_domain::tag::TagActor {
        operator_id: 9305,
        operator_name: "并发打标员".to_string(),
        role_name: "客服".to_string(),
        is_super: false,
        permissions: ["tag:assign".to_string()].into_iter().collect(),
    };
    let meta = shop_domain::settings::RequestMeta {
        request_id: "tag-concurrency-test".to_string(),
        ip: None,
        user_agent: None,
    };

    let mut handles = Vec::new();
    for tid in candidate_tags {
        let svc = env.tags.clone();
        let a = actor.clone();
        let m = meta.clone();
        handles.push(tokio::spawn(async move {
            svc.admin_assign_user_tags(
                &a,
                uid,
                shop_domain::tag::UserTagAssignRequest {
                    tag_ids: vec![tid],
                    tag_id: None,
                    reason: Some("并发边界".to_string()),
                },
                &m,
            )
            .await
        }));
    }

    let mut ok_count = 0;
    let mut limit_err_count = 0;
    for h in handles {
        match h.await.unwrap() {
            Ok(_) => ok_count += 1,
            Err(e) => {
                assert_eq!(e.code, "USER_TAG_LIMIT_EXCEEDED", "{e:?}");
                limit_err_count += 1;
            }
        }
    }
    assert_eq!(ok_count, 10, "10+10=20 恰好成功 10 个");
    assert_eq!(limit_err_count, 10, "其余 10 个必须明确拒绝 409");

    let user_tags =
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM user_tag_member WHERE user_id = $1")
            .bind(uid)
            .fetch_one(&env.pool)
            .await
            .unwrap();
    assert_eq!(user_tags, 20);

    // member_count 缓存列与真实成员行数完全一致
    let mismatch: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM user_tag t WHERE t.deleted_at IS NULL AND t.member_count <> (SELECT COUNT(*) FROM user_tag_member m WHERE m.tag_id = t.id)",
    )
    .fetch_one(&env.pool)
    .await
    .unwrap();
    assert_eq!(mismatch, 0, "member_count 不允许漂移");

    env.cleanup().await;
}
