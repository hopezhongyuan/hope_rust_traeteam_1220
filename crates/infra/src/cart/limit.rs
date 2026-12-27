//! 商品级限购共享口径：购物车加购/改量/合并与 03 下单强校验共用占用计算与并发锁。

use std::collections::HashMap;

use shop_domain::product::AppError;
use sqlx::PgConnection;

pub(crate) fn db_error(err: sqlx::Error) -> AppError {
    tracing::error!(error = %err, "purchase limit database error");
    AppError::internal("数据库操作失败")
}

/// 同一用户同一商品的限购并发锁；下单与购物车写操作均按此键串行化。
pub fn purchase_limit_lock_key(user_id: i64, product_id: i64) -> String {
    format!("purchase_limit:{user_id}:{product_id}")
}

/// 按 product_id 升序获取多个商品的限购事务锁，避免多明细并发下单互相死锁。
pub(crate) async fn lock_purchase_limit_products(
    conn: &mut PgConnection,
    user_id: i64,
    product_ids: &[i64],
) -> Result<(), AppError> {
    let mut sorted = product_ids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    for product_id in sorted {
        lock_purchase_limit_product(conn, user_id, product_id).await?;
    }
    Ok(())
}

pub(crate) async fn lock_purchase_limit_product(
    conn: &mut PgConnection,
    user_id: i64,
    product_id: i64,
) -> Result<(), AppError> {
    let key = purchase_limit_lock_key(user_id, product_id);
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1)::bigint)")
        .bind(key)
        .execute(&mut *conn)
        .await
        .map_err(db_error)?;
    Ok(())
}

/// 占用件数口径：
/// - 待支付订单在支付窗口内预占额度（并发下单防超额，取消/超时释放）；
/// - 已支付计待发货(paid) / 已发货(shipped) / 已完成(completed)；
/// - 扣除已退款件数（order_item.refunded_qty），退款成功后自动释放；
/// - 已取消 / 全额退款(refunded) 订单不计入。
pub(crate) async fn occupied_purchase_qty(
    conn: &mut PgConnection,
    user_id: i64,
    product_id: i64,
) -> Result<i32, AppError> {
    let qty: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(GREATEST(oi.qty - oi.refunded_qty, 0)), 0)::bigint \
         FROM order_item oi JOIN orders o ON o.id = oi.order_id \
         WHERE o.user_id = $1 AND oi.spu_id = $2 \
           AND o.status IN ('pending_pay', 'paid', 'shipped', 'completed')",
    )
    .bind(user_id)
    .bind(product_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(db_error)?;
    Ok(qty.clamp(0, i32::MAX as i64) as i32)
}

/// 批量读取用户在各商品上的占用件数（按商品聚合）。
pub(crate) async fn occupied_purchase_qty_map(
    conn: &mut PgConnection,
    user_id: i64,
) -> Result<HashMap<i64, i32>, AppError> {
    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT oi.spu_id, COALESCE(SUM(GREATEST(oi.qty - oi.refunded_qty, 0)), 0)::bigint \
         FROM order_item oi JOIN orders o ON o.id = oi.order_id \
         WHERE o.user_id = $1 \
           AND o.status IN ('pending_pay', 'paid', 'shipped', 'completed') \
         GROUP BY oi.spu_id",
    )
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(db_error)?;
    Ok(rows
        .into_iter()
        .map(|(product_id, qty)| (product_id, qty.clamp(0, i32::MAX as i64) as i32))
        .collect())
}
