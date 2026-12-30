//! 07 分析维度查询：商品、分类、分销、用户，以及角色数据范围配置。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde_json::{json, Value};

use shop_domain::analytics::*;
use shop_domain::product::AppError;
use shop_domain::settings::RequestMeta;

use super::model::*;
use super::singleflight::coalesce;
use super::{merge_key_for, parse_page, AnalyticsService};

fn scope_code(scope: &ScopeFilter) -> i32 {
    match scope.kind {
        DataScopeKind::All => 0,
        DataScopeKind::Category => 1,
        DataScopeKind::SelfOnly => 2,
    }
}

fn cats(scope: &ScopeFilter) -> Vec<i64> {
    scope.category_ids.clone()
}

fn scope_op(scope: &ScopeFilter) -> i64 {
    scope.operator_id.unwrap_or(0)
}

fn includes_today(start: NaiveDate, end: NaiveDate, today: NaiveDate) -> bool {
    start <= today && end >= today
}

fn default_sort(value: Option<&str>, allowed: &[&str], default: &str) -> Result<String, AppError> {
    let sort = value.unwrap_or(default).trim();
    if allowed.contains(&sort) {
        Ok(sort.to_string())
    } else {
        Err(AppError::validation(
            "sort",
            format!("排序字段仅支持 {}", allowed.join(" / ")),
        ))
    }
}

fn validate_order(value: Option<&str>) -> Result<String, AppError> {
    match value.unwrap_or("desc").trim().to_ascii_lowercase().as_str() {
        "asc" => Ok("asc".to_string()),
        "desc" => Ok("desc".to_string()),
        _ => Err(AppError::validation("order", "排序方向仅支持 asc / desc")),
    }
}

pub(crate) fn build_children(nodes: &[CategoryNodeRow]) -> HashMap<i64, Vec<i64>> {
    let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
    for node in nodes {
        if let Some(parent) = node.parent_id {
            children.entry(parent).or_default().push(node.id);
        }
    }
    children
}

pub(crate) fn subtree_ids(root: i64, children: &HashMap<i64, Vec<i64>>) -> HashSet<i64> {
    let mut result = HashSet::new();
    let mut stack = vec![root];
    while let Some(current) = stack.pop() {
        if result.insert(current) {
            if let Some(next) = children.get(&current) {
                stack.extend(next.iter().copied());
            }
        }
    }
    result
}

pub(crate) fn expand_categories(ids: &[i64], children: &HashMap<i64, Vec<i64>>) -> HashSet<i64> {
    let mut result = HashSet::new();
    for id in ids {
        result.extend(subtree_ids(*id, children));
    }
    result
}

fn root_ancestor(id: i64, parent_of: &HashMap<i64, Option<i64>>) -> i64 {
    let mut current = id;
    let mut guard = 0;
    while guard < 16 {
        match parent_of.get(&current).copied().flatten() {
            Some(parent) => {
                current = parent;
                guard += 1;
            }
            None => break,
        }
    }
    current
}

#[derive(Debug, Clone, Default)]
struct GoodsAgg {
    goods_id: i64,
    name: String,
    spu_code: Option<String>,
    category_id: Option<i64>,
    category_name: Option<String>,
    sales_qty: i64,
    sales_amount: i64,
    refund_amount: i64,
    refund_qty: i64,
    order_users: i64,
    paid_orders: i64,
    archived: bool,
    cal_versions: BTreeSet<String>,
}

impl GoodsAgg {
    fn merge_day(&mut self, row: &DayGoodsRow, cal_version: &str, archived: bool) {
        if self.name.is_empty() {
            self.name = row.name.clone();
        }
        if self.spu_code.is_none() {
            self.spu_code = row.spu_code.clone();
        }
        if self.category_id.is_none() {
            self.category_id = row.category_id;
            self.category_name = row.category_name.clone();
        }
        self.sales_qty += row.sales_qty;
        self.sales_amount += row.sales_amount;
        self.refund_amount += row.refund_amount;
        self.refund_qty += row.refund_qty;
        self.order_users += row.order_users;
        self.paid_orders += row.paid_orders;
        self.archived |= archived;
        self.cal_versions.insert(cal_version.to_string());
    }

    fn item(&self) -> GoodsItem {
        let has_data = self.sales_qty > 0
            || self.sales_amount > 0
            || self.refund_amount > 0
            || self.refund_qty > 0
            || self.order_users > 0
            || self.paid_orders > 0;
        GoodsItem {
            goods_id: self.goods_id,
            name: if self.name.is_empty() {
                format!("#{}", self.goods_id)
            } else {
                self.name.clone()
            },
            spu_code: self.spu_code.clone(),
            category_id: self.category_id,
            category_name: self.category_name.clone(),
            sales_qty: self.sales_qty,
            sales_amount: self.sales_amount,
            refund_amount: self.refund_amount,
            refund_qty: self.refund_qty,
            refund_rate_bps: ratio_bps(self.refund_amount, self.sales_amount),
            order_users: self.order_users,
            paid_orders: self.paid_orders,
            conversion_rate_bps: ratio_bps(self.paid_orders, self.order_users),
            has_data,
            archived: self.archived,
            cal_versions: self.cal_versions.iter().cloned().collect(),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct CatAgg {
    sales_qty: i64,
    sales_amount: i64,
    refund_amount: i64,
    refund_qty: i64,
    order_users: i64,
    paid_orders: i64,
    archived: bool,
    cal_versions: BTreeSet<String>,
}

impl CatAgg {
    fn add_row(&mut self, row: &DayCategoryRow, cal_version: &str, archived: bool) {
        self.sales_qty += row.sales_qty;
        self.sales_amount += row.sales_amount;
        self.refund_amount += row.refund_amount;
        self.refund_qty += row.refund_qty;
        self.order_users += row.order_users;
        self.paid_orders += row.paid_orders;
        self.archived |= archived;
        self.cal_versions.insert(cal_version.to_string());
    }
}

#[derive(Debug, Clone, Default)]
struct DistAgg {
    distributor_id: i64,
    levels: BTreeSet<i32>,
    commission: i64,
    orders: i64,
    settled_amount: i64,
    pending_amount: i64,
    pending_offset: i64,
    reversal_amount: i64,
    gmv: i64,
    archived: bool,
    cal_versions: BTreeSet<String>,
}

impl DistAgg {
    fn add_row(&mut self, row: &DayDistributorRow, cal_version: &str, archived: bool) {
        self.distributor_id = row.distributor_id;
        self.levels.insert(row.level);
        self.commission += row.commission;
        self.orders += row.orders;
        self.settled_amount += row.settled_amount;
        self.pending_amount += row.pending_amount;
        self.pending_offset += row.pending_offset;
        self.reversal_amount += row.reversal_amount;
        self.gmv += row.gmv;
        self.archived |= archived;
        self.cal_versions.insert(cal_version.to_string());
    }

    fn has_data(&self) -> bool {
        self.commission > 0
            || self.orders > 0
            || self.settled_amount > 0
            || self.pending_amount > 0
            || self.pending_offset > 0
            || self.reversal_amount > 0
    }
}

#[derive(Debug, Clone, Default)]
struct DistTrendAgg {
    commission_l1: i64,
    commission_l2: i64,
    settled_amount: i64,
    pending_amount: i64,
    reversal_amount: i64,
    has_data: bool,
}

impl AnalyticsService {
    pub(crate) async fn product_infos(
        &self,
        ids: &[i64],
    ) -> Result<HashMap<i64, ProductInfoRow>, AppError> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<ProductInfoRow> = sqlx::query_as(
            "SELECT p.id, p.name, p.spu_code, p.category_id, c.name AS category_name \
             FROM product p LEFT JOIN category c ON c.id = p.category_id WHERE p.id = ANY($1)",
        )
        .bind(ids)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(rows.into_iter().map(|row| (row.id, row)).collect())
    }

    pub(crate) async fn load_category_nodes(&self) -> Result<Vec<CategoryNodeRow>, AppError> {
        sqlx::query_as(
            "SELECT id, parent_id, level::int, name, (deleted_at IS NOT NULL) AS deleted \
             FROM category ORDER BY level, sort_no, id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)
    }

    pub(crate) async fn stock_children_map(
        &self,
    ) -> Result<
        (
            Vec<CategoryNodeRow>,
            HashMap<i64, Vec<i64>>,
            HashMap<i64, Option<i64>>,
        ),
        AppError,
    > {
        let nodes = self.load_category_nodes().await?;
        let children = build_children(&nodes);
        let parent_of: HashMap<i64, Option<i64>> =
            nodes.iter().map(|node| (node.id, node.parent_id)).collect();
        Ok((nodes, children, parent_of))
    }

    // ---------------- 商品分析 ----------------

    pub async fn admin_goods(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        query: GoodsQuery,
    ) -> Result<GoodsListResponse, AppError> {
        self.require_read(actor, meta, "analytics.goods").await?;
        let scope = self
            .authorize_scope(actor, query.scope.as_deref(), meta, "analytics.goods")
            .await?;
        let now = self.now();
        let today = shanghai_today(now);
        let start = parse_date_param(query.start.as_deref(), "start", today)?;
        let end = parse_date_param(query.end.as_deref(), "end", today)?;
        validate_range(start, end)?;
        let sort = default_sort(
            query.sort.as_deref(),
            &["sales_amount", "sales_qty", "refund_rate"],
            "sales_amount",
        )?;
        let order = validate_order(query.order.as_deref())?;
        let (page, page_size) = parse_page(query.page, query.page_size);
        let keyword = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| value.to_lowercase());

        // 分类范围/下钻校验在开始即做，越权时返回 403 且不返回部分数据。
        let (nodes, children, _) = self.stock_children_map().await?;
        let allowed_expanded = if matches!(scope.kind, DataScopeKind::Category) {
            Some(expand_categories(&scope.category_ids, &children))
        } else {
            None
        };
        let mut category_filter: Option<HashSet<i64>> = allowed_expanded.clone();
        if let Some(category_id) = query.category_id {
            if let Some(allowed) = &allowed_expanded {
                if !allowed.contains(&category_id) {
                    self.write_denied_log(
                        actor,
                        "analytics.goods",
                        "FORBIDDEN",
                        meta,
                        Some(json!({ "reason": "category_scope_denied", "category_id": category_id })),
                    )
                    .await;
                    return Err(AppError::new(
                        shop_domain::product::ErrorKind::Forbidden,
                        "FORBIDDEN",
                        "分类筛选超出当前角色授权数据范围",
                    )
                    .with_details(json!({ "category_id": category_id })));
                }
            }
            let exists = nodes.iter().any(|node| node.id == category_id);
            let subtree = if exists {
                subtree_ids(category_id, &children)
            } else {
                HashSet::new()
            };
            category_filter = Some(match category_filter {
                Some(allowed) => subtree.intersection(&allowed).copied().collect(),
                None => subtree,
            });
        }

        let includes_now = includes_today(start, end, today);
        let cache_key = if includes_now {
            Some(format!(
                "anl:goods:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
                self.cal_version,
                start,
                end,
                scope.kind.as_str(),
                scope
                    .category_ids
                    .iter()
                    .map(i64::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
                scope.operator_id.unwrap_or(0),
                query.category_id.unwrap_or(0),
                keyword.as_deref().unwrap_or(""),
                sort,
                order,
                page,
                page_size
            ))
        } else {
            None
        };
        if let Some(key) = cache_key.as_ref() {
            if let Some(mut cached) = self.cache_get::<GoodsListResponse>(key).await {
                cached.freshness.cache.hit = true;
                return Ok(cached);
            }
        }
        // 2-4：同键在途请求合并。合并键含 actor；cache key / TTL / 降级口径保持不变。
        let origin = || async {
            let sort_for_compute = sort.clone();
            let order_for_compute = order.clone();
            let compute = self.compute_goods_inner(
                start,
                end,
                &scope,
                &allowed_expanded,
                category_filter.as_ref(),
                keyword.as_deref(),
                &sort_for_compute,
                &order_for_compute,
                page,
                page_size,
                now,
                today,
            );
            let result = if self.query_timeout_ms == 0 {
                Err(())
            } else {
                tokio::time::timeout(StdDuration::from_millis(self.query_timeout_ms), compute)
                    .await
                    .map_err(|_| ())
                    .and_then(|res| res.map_err(|_| ()))
            };
            match result {
                Ok(response) => {
                    if let Some(key) = cache_key.as_ref() {
                        self.cache_set(key, &response).await;
                    }
                    Ok(response)
                }
                Err(()) => {
                    let freshness = self
                        .build_freshness(start, end, &scope, now, false, None)
                        .await?;
                    let (scope_kind, scope_label, scope_locked, scope_categories) =
                        Self::scope_response_fields(&scope);
                    Ok(GoodsListResponse {
                        scope: scope_kind,
                        scope_label,
                        scope_locked,
                        scope_category_ids: scope_categories,
                        range: RangeView {
                            start,
                            end,
                            days: (end - start).num_days() + 1,
                        },
                        items: Vec::new(),
                        total: 0,
                        page,
                        page_size,
                        has_more: false,
                        sort: sort.clone(),
                        order: order.clone(),
                        empty: true,
                        freshness,
                        degraded: true,
                        degradation_tip: Some(format!(
                            "查询耗时超过 {} 秒，已降级为简化结果，请收窄时间范围后重试",
                            self.query_timeout_ms as f64 / 1000.0
                        )),
                        definitions: metric_definitions(),
                        note: "商品退款率 = 商品退款额 ÷ 商品销售额（与整体退款率口径不同）；指标可与 03 订单明细对账".to_string(),
                    })
                }
            }
        };
        let outcome: Result<GoodsListResponse, AppError> =
            match merge_key_for(cache_key.as_deref(), actor) {
                Some(merge_key) => {
                    coalesce(&self.flights, &merge_key, self.wait_timeout(), origin).await
                }
                None => origin().await,
            };
        outcome
    }

    #[allow(clippy::too_many_arguments)]
    async fn compute_goods_inner(
        &self,
        start: NaiveDate,
        end: NaiveDate,
        scope: &ScopeFilter,
        allowed_expanded: &Option<HashSet<i64>>,
        category_filter: Option<&HashSet<i64>>,
        keyword: Option<&str>,
        sort: &str,
        order: &str,
        page: u32,
        page_size: u32,
        now: DateTime<Utc>,
        today: NaiveDate,
    ) -> Result<GoodsListResponse, AppError> {
        self.probe_compute();
        let freshness = self
            .build_freshness(start, end, scope, now, false, Some(now))
            .await?;
        let (scope_kind, scope_label, scope_locked, scope_categories) =
            Self::scope_response_fields(scope);
        let mut agg: HashMap<i64, GoodsAgg> = HashMap::new();
        if matches!(scope.kind, DataScopeKind::All) {
            let past_end = if end < today {
                end
            } else {
                today - Duration::days(1)
            };
            if start <= past_end {
                let rows: Vec<StatGoodsRow> = sqlx::query_as(
                    "SELECT stat_date, goods_id, sales_qty, sales_amount, refund_amount, refund_qty, \
                            order_users, paid_orders, cal_version, archived_at \
                     FROM stat_goods_daily WHERE stat_date >= $1 AND stat_date <= $2",
                )
                .bind(start)
                .bind(past_end)
                .fetch_all(&self.pool)
                .await
                .map_err(Self::db_error)?;
                let ids: Vec<i64> = rows
                    .iter()
                    .map(|row| row.goods_id)
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                let infos = self.product_infos(&ids).await?;
                for row in rows {
                    let entry = agg.entry(row.goods_id).or_default();
                    entry.goods_id = row.goods_id;
                    if let Some(info) = infos.get(&row.goods_id) {
                        if entry.name.is_empty() {
                            entry.name = info.name.clone();
                            entry.spu_code = info.spu_code.clone();
                            entry.category_id = info.category_id;
                            entry.category_name = info.category_name.clone();
                        }
                    }
                    entry.sales_qty += row.sales_qty;
                    entry.sales_amount += row.sales_amount;
                    entry.refund_amount += row.refund_amount;
                    entry.refund_qty += row.refund_qty;
                    entry.order_users += row.order_users;
                    entry.paid_orders += row.paid_orders;
                    entry.archived |= row.archived_at.is_some();
                    entry.cal_versions.insert(row.cal_version);
                }
            }
            if includes_today(start, end, today) {
                let live = self.compute_day_live(today, scope).await?;
                for row in &live.goods {
                    let entry = agg.entry(row.goods_id).or_default();
                    entry.goods_id = row.goods_id;
                    entry.merge_day(row, &self.cal_version, false);
                }
            }
        } else {
            let live_end = if end < today { end } else { today };
            let mut cursor = start;
            while cursor <= live_end {
                let live = self.compute_day_live(cursor, scope).await?;
                for row in &live.goods {
                    let entry = agg.entry(row.goods_id).or_default();
                    entry.goods_id = row.goods_id;
                    entry.merge_day(row, &self.cal_version, false);
                }
                cursor += Duration::days(1);
            }
        }
        let _ = allowed_expanded;
        let mut items: Vec<GoodsItem> = agg
            .into_values()
            .filter(|entry| {
                if let Some(filter) = category_filter {
                    if let Some(category_id) = entry.category_id {
                        return filter.contains(&category_id);
                    }
                    return false;
                }
                true
            })
            .filter(|entry| {
                let Some(keyword) = keyword else {
                    return true;
                };
                entry.name.to_lowercase().contains(keyword)
                    || entry
                        .spu_code
                        .as_deref()
                        .map(|code| code.to_lowercase().contains(keyword))
                        .unwrap_or(false)
                    || entry
                        .category_name
                        .as_deref()
                        .map(|name| name.to_lowercase().contains(keyword))
                        .unwrap_or(false)
            })
            .map(|entry| entry.item())
            .collect();
        sort_goods_items(&mut items, sort, order);
        let total = items.len() as i64;
        let start_index = ((page - 1) as usize) * (page_size as usize);
        let paged: Vec<GoodsItem> = items
            .into_iter()
            .skip(start_index)
            .take(page_size as usize)
            .collect();
        let empty = total == 0;
        let has_more = (start_index + paged.len()) < total as usize;
        Ok(GoodsListResponse {
            scope: scope_kind,
            scope_label,
            scope_locked,
            scope_category_ids: scope_categories,
            range: RangeView {
                start,
                end,
                days: (end - start).num_days() + 1,
            },
            items: paged,
            total,
            page,
            page_size,
            has_more,
            sort: sort.to_string(),
            order: order.to_string(),
            empty,
            freshness,
            degraded: false,
            degradation_tip: None,
            definitions: metric_definitions(),
            note: "商品退款率 = 商品退款额 ÷ 商品销售额（与整体退款率口径不同）；指标可与 03 订单明细对账，销量按支付成功件数、退款单列".to_string(),
        })
    }

    // ---------------- 分类分析 ----------------

    pub async fn admin_category(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        query: CategoryQuery,
    ) -> Result<CategoryListResponse, AppError> {
        self.require_read(actor, meta, "analytics.category").await?;
        let scope = self
            .authorize_scope(actor, query.scope.as_deref(), meta, "analytics.category")
            .await?;
        let now = self.now();
        let today = shanghai_today(now);
        let start = parse_date_param(query.start.as_deref(), "start", today)?;
        let end = parse_date_param(query.end.as_deref(), "end", today)?;
        validate_range(start, end)?;
        let level = query
            .level
            .unwrap_or(if query.parent_id.is_some() { 2 } else { 1 });
        if level != 1 && level != 2 {
            return Err(AppError::validation("level", "分类层级仅支持 1 或 2"));
        }
        let sort = default_sort(
            query.sort.as_deref(),
            &["sales_amount", "sales_qty", "refund_rate"],
            "sales_amount",
        )?;
        let order = validate_order(query.order.as_deref())?;
        let (page, page_size) = parse_page(query.page, query.page_size);
        let keyword = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| value.to_lowercase());
        let (nodes, children, parent_of) = self.stock_children_map().await?;
        let allowed_expanded = if matches!(scope.kind, DataScopeKind::Category) {
            Some(expand_categories(&scope.category_ids, &children))
        } else {
            None
        };
        if let Some(parent_id) = query.parent_id {
            if let Some(allowed) = &allowed_expanded {
                // 允许查询授权分类及其祖先（如授权二级分类时返回一级根用于面包屑），
                // 输出仍只包含授权范围内分类。
                let mut allowed_parents: HashSet<i64> = allowed.iter().copied().collect();
                for allowed_id in allowed {
                    let mut cursor = parent_of.get(allowed_id).copied().flatten();
                    while let Some(pid) = cursor {
                        if !allowed_parents.insert(pid) {
                            break;
                        }
                        cursor = parent_of.get(&pid).copied().flatten();
                    }
                }
                if !allowed_parents.contains(&parent_id) {
                    self.write_denied_log(
                        actor,
                        "analytics.category",
                        "FORBIDDEN",
                        meta,
                        Some(json!({ "reason": "category_scope_denied", "parent_id": parent_id })),
                    )
                    .await;
                    return Err(AppError::new(
                        shop_domain::product::ErrorKind::Forbidden,
                        "FORBIDDEN",
                        "分类筛选超出当前角色授权数据范围",
                    )
                    .with_details(json!({ "parent_id": parent_id })));
                }
            }
        }
        let includes_now = includes_today(start, end, today);
        let cache_key = if includes_now {
            Some(format!(
                "anl:category:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
                self.cal_version,
                start,
                end,
                scope.kind.as_str(),
                scope
                    .category_ids
                    .iter()
                    .map(i64::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
                scope.operator_id.unwrap_or(0),
                level,
                query.parent_id.unwrap_or(0),
                keyword.as_deref().unwrap_or(""),
                sort,
                order,
                page,
                page_size
            ))
        } else {
            None
        };
        if let Some(key) = cache_key.as_ref() {
            if let Some(mut cached) = self.cache_get::<CategoryListResponse>(key).await {
                cached.freshness.cache.hit = true;
                return Ok(cached);
            }
        }
        // 2-4：同键在途请求合并。合并键含 actor；cache key / TTL / 降级口径保持不变。
        let origin = || async {
            let sort_for_compute = sort.clone();
            let order_for_compute = order.clone();
            let compute = self.compute_category_inner(
                start,
                end,
                &scope,
                &nodes,
                &children,
                &parent_of,
                allowed_expanded.as_ref(),
                level,
                query.parent_id,
                keyword.as_deref(),
                &sort_for_compute,
                &order_for_compute,
                page,
                page_size,
                now,
                today,
            );
            let result = if self.query_timeout_ms == 0 {
                Err(())
            } else {
                tokio::time::timeout(StdDuration::from_millis(self.query_timeout_ms), compute)
                    .await
                    .map_err(|_| ())
                    .and_then(|res| res.map_err(|_| ()))
            };
            match result {
                Ok(response) => {
                    if let Some(key) = cache_key.as_ref() {
                        self.cache_set(key, &response).await;
                    }
                    Ok(response)
                }
                Err(()) => {
                    let freshness = self
                        .build_freshness(start, end, &scope, now, false, None)
                        .await?;
                    let (scope_kind, scope_label, scope_locked, scope_categories) =
                        Self::scope_response_fields(&scope);
                    Ok(CategoryListResponse {
                        scope: scope_kind,
                        scope_label,
                        scope_locked,
                        scope_category_ids: scope_categories,
                        range: RangeView {
                            start,
                            end,
                            days: (end - start).num_days() + 1,
                        },
                        level,
                        parent_id: query.parent_id,
                        items: Vec::new(),
                        total: 0,
                        page,
                        page_size,
                        has_more: false,
                        sort: sort.clone(),
                        order: order.clone(),
                        empty: true,
                        freshness,
                        degraded: true,
                        degradation_tip: Some(format!(
                            "查询耗时超过 {} 秒，已降级为简化结果，请收窄时间范围后重试",
                            self.query_timeout_ms as f64 / 1000.0
                        )),
                        definitions: metric_definitions(),
                        note:
                            "分类销售额含子分类合计且不重复计算；分类退款率 = 分类退款额 ÷ 分类销售额"
                                .to_string(),
                    })
                }
            }
        };
        let outcome: Result<CategoryListResponse, AppError> =
            match merge_key_for(cache_key.as_deref(), actor) {
                Some(merge_key) => {
                    coalesce(&self.flights, &merge_key, self.wait_timeout(), origin).await
                }
                None => origin().await,
            };
        outcome
    }

    #[allow(clippy::too_many_arguments)]
    async fn compute_category_inner(
        &self,
        start: NaiveDate,
        end: NaiveDate,
        scope: &ScopeFilter,
        nodes: &[CategoryNodeRow],
        children: &HashMap<i64, Vec<i64>>,
        parent_of: &HashMap<i64, Option<i64>>,
        allowed_expanded: Option<&HashSet<i64>>,
        level: i32,
        parent_id: Option<i64>,
        keyword: Option<&str>,
        sort: &str,
        order: &str,
        page: u32,
        page_size: u32,
        now: DateTime<Utc>,
        today: NaiveDate,
    ) -> Result<CategoryListResponse, AppError> {
        self.probe_compute();
        let freshness = self
            .build_freshness(start, end, scope, now, false, Some(now))
            .await?;
        let (scope_kind, scope_label, scope_locked, scope_categories) =
            Self::scope_response_fields(scope);

        let node_map: HashMap<i64, &CategoryNodeRow> =
            nodes.iter().map(|node| (node.id, node)).collect();
        let product_counts: HashMap<i64, i64> = sqlx::query_as(
            "SELECT category_id, COUNT(*)::bigint FROM product \
             WHERE deleted_at IS NULL AND category_id IS NOT NULL GROUP BY category_id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?
        .into_iter()
        .collect();
        let sub_counts: HashMap<i64, i64> = nodes
            .iter()
            .filter(|node| !node.deleted)
            .filter_map(|node| node.parent_id.map(|parent| (parent, 1i64)))
            .fold(HashMap::new(), |mut acc, (parent, one)| {
                *acc.entry(parent).or_insert(0) += one;
                acc
            });

        // 分类日汇总：全量范围读 stat_category_daily + 今日实时；授权范围逐日实时聚合。
        let mut agg: HashMap<i64, CatAgg> = HashMap::new();
        if matches!(scope.kind, DataScopeKind::All) {
            let past_end = if end < today {
                end
            } else {
                today - Duration::days(1)
            };
            if start <= past_end {
                let rows: Vec<StatCategoryRow> = sqlx::query_as(
                    "SELECT stat_date, category_id, sales_qty, sales_amount, refund_amount, refund_qty, \
                            order_users, paid_orders, cal_version, archived_at \
                     FROM stat_category_daily WHERE stat_date >= $1 AND stat_date <= $2",
                )
                .bind(start)
                .bind(past_end)
                .fetch_all(&self.pool)
                .await
                .map_err(Self::db_error)?;
                for row in rows {
                    agg.entry(row.category_id).or_default().add_row(
                        &DayCategoryRow {
                            category_id: row.category_id,
                            sales_qty: row.sales_qty,
                            sales_amount: row.sales_amount,
                            refund_amount: row.refund_amount,
                            refund_qty: row.refund_qty,
                            order_users: row.order_users,
                            paid_orders: row.paid_orders,
                        },
                        &row.cal_version,
                        row.archived_at.is_some(),
                    );
                }
            }
            if includes_today(start, end, today) {
                let live = self.compute_day_live(today, scope).await?;
                for row in &live.categories {
                    agg.entry(row.category_id)
                        .or_default()
                        .add_row(row, &self.cal_version, false);
                }
            }
        } else {
            let live_end = if end < today { end } else { today };
            let mut cursor = start;
            while cursor <= live_end {
                let live = self.compute_day_live(cursor, scope).await?;
                for row in &live.categories {
                    agg.entry(row.category_id)
                        .or_default()
                        .add_row(row, &self.cal_version, false);
                }
                cursor += Duration::days(1);
            }
        }

        // 输出分类（一级默认；支持 parent_id / level=2）
        let mut output_ids: Vec<i64> = Vec::new();
        match level {
            1 => {
                for node in nodes.iter().filter(|node| node.level == 1 && !node.deleted) {
                    let mut include = true;
                    if let Some(allowed) = allowed_expanded {
                        let ancestor_of_allowed = allowed
                            .iter()
                            .any(|allowed_id| root_ancestor(*allowed_id, parent_of) == node.id);
                        include = allowed.contains(&node.id) || ancestor_of_allowed;
                    }
                    if include {
                        output_ids.push(node.id);
                    }
                }
            }
            2 => {
                for node in nodes.iter().filter(|node| node.level == 2 && !node.deleted) {
                    if let Some(pid) = parent_id {
                        if node.parent_id != Some(pid) {
                            continue;
                        }
                    }
                    if let Some(allowed) = allowed_expanded {
                        if !allowed.contains(&node.id) {
                            continue;
                        }
                    }
                    output_ids.push(node.id);
                }
            }
            _ => {}
        }

        let mut items = Vec::with_capacity(output_ids.len());
        for category_id in output_ids {
            let Some(node) = node_map.get(&category_id) else {
                continue;
            };
            if let Some(keyword) = keyword {
                if !node.name.to_lowercase().contains(keyword) {
                    continue;
                }
            }
            let full_subtree = subtree_ids(category_id, children);
            let effective_set: HashSet<i64> = match allowed_expanded {
                Some(allowed) => full_subtree.intersection(allowed).copied().collect(),
                None => full_subtree.clone(),
            };
            let scope_limited =
                allowed_expanded.is_some() && effective_set.len() < full_subtree.len();
            let mut total = CatAgg::default();
            let mut cal_versions: BTreeSet<String> = BTreeSet::new();
            let mut archived = false;
            for (cat_id, row) in &agg {
                if effective_set.contains(cat_id) {
                    total.sales_qty += row.sales_qty;
                    total.sales_amount += row.sales_amount;
                    total.refund_amount += row.refund_amount;
                    total.refund_qty += row.refund_qty;
                    total.order_users += row.order_users;
                    total.paid_orders += row.paid_orders;
                    archived |= row.archived;
                    cal_versions.extend(row.cal_versions.iter().cloned());
                }
            }
            if archived {
                total.archived = true;
            }
            if cal_versions.is_empty() {
                cal_versions.insert(self.cal_version.clone());
            }
            let goods_count: i64 = product_counts
                .iter()
                .filter(|(cat_id, _)| effective_set.contains(cat_id))
                .map(|(_, count)| *count)
                .sum();
            let has_data = total.sales_qty > 0
                || total.sales_amount > 0
                || total.refund_amount > 0
                || total.order_users > 0
                || total.paid_orders > 0;
            items.push(CategoryItem {
                category_id,
                name: node.name.clone(),
                level: node.level,
                parent_id: node.parent_id,
                sub_category_count: if node.level == 1 {
                    sub_counts.get(&category_id).copied().unwrap_or(0)
                } else {
                    0
                },
                goods_count,
                sales_qty: total.sales_qty,
                sales_amount: total.sales_amount,
                refund_amount: total.refund_amount,
                refund_qty: total.refund_qty,
                refund_rate_bps: ratio_bps(total.refund_amount, total.sales_amount),
                order_users: total.order_users,
                paid_orders: total.paid_orders,
                conversion_rate_bps: ratio_bps(total.paid_orders, total.order_users),
                has_data,
                archived,
                cal_versions: cal_versions.into_iter().collect(),
                scope_limited,
            });
        }
        sort_category_items(&mut items, sort, order);
        let total = items.len() as i64;
        let start_index = ((page - 1) as usize) * (page_size as usize);
        let paged: Vec<CategoryItem> = items
            .into_iter()
            .skip(start_index)
            .take(page_size as usize)
            .collect();
        let empty = total == 0;
        let has_more = (start_index + paged.len()) < total as usize;
        Ok(CategoryListResponse {
            scope: scope_kind,
            scope_label,
            scope_locked,
            scope_category_ids: scope_categories,
            range: RangeView {
                start,
                end,
                days: (end - start).num_days() + 1,
            },
            level,
            parent_id,
            items: paged,
            total,
            page,
            page_size,
            has_more,
            sort: sort.to_string(),
            order: order.to_string(),
            empty,
            freshness,
            degraded: false,
            degradation_tip: None,
            definitions: metric_definitions(),
            note: "分类销售额含子分类合计且不重复计算；分类退款率 = 分类退款额 ÷ 分类销售额；下钻商品列表使用 category_id 筛选".to_string(),
        })
    }

    // ---------------- 分销分析 ----------------

    pub async fn admin_distributors(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        query: DistributorQuery,
    ) -> Result<DistributorListResponse, AppError> {
        self.require_read(actor, meta, "analytics.distributors")
            .await?;
        let scope = self
            .authorize_scope(
                actor,
                query.scope.as_deref(),
                meta,
                "analytics.distributors",
            )
            .await?;
        let now = self.now();
        let today = shanghai_today(now);
        let start = parse_date_param(query.start.as_deref(), "start", today)?;
        let end = parse_date_param(query.end.as_deref(), "end", today)?;
        validate_range(start, end)?;
        let (page, page_size) = parse_page(query.page, query.page_size);
        let top_limit = query.top_limit.unwrap_or(5).clamp(1, 20) as usize;
        let keyword = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| value.to_lowercase());
        let includes_now = includes_today(start, end, today);
        let cache_key = if includes_now {
            Some(format!(
                "anl:distributors:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
                self.cal_version,
                start,
                end,
                scope.kind.as_str(),
                scope
                    .category_ids
                    .iter()
                    .map(i64::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
                scope.operator_id.unwrap_or(0),
                keyword.as_deref().unwrap_or(""),
                top_limit,
                page,
                page_size
            ))
        } else {
            None
        };
        if let Some(key) = cache_key.as_ref() {
            if let Some(mut cached) = self.cache_get::<DistributorListResponse>(key).await {
                cached.freshness.cache.hit = true;
                return Ok(cached);
            }
        }
        // 2-4：同键在途请求合并。合并键含 actor；cache key / TTL / 降级口径保持不变。
        let origin = || async {
            let compute = self.compute_distributors_inner(
                start,
                end,
                &scope,
                keyword.as_deref(),
                top_limit,
                page,
                page_size,
                now,
                today,
            );
            let result = if self.query_timeout_ms == 0 {
                Err(())
            } else {
                tokio::time::timeout(StdDuration::from_millis(self.query_timeout_ms), compute)
                    .await
                    .map_err(|_| ())
                    .and_then(|res| res.map_err(|_| ()))
            };
            match result {
                Ok(response) => {
                    if let Some(key) = cache_key.as_ref() {
                        self.cache_set(key, &response).await;
                    }
                    Ok(response)
                }
                Err(()) => {
                    let freshness = self
                        .build_freshness(start, end, &scope, now, false, None)
                        .await?;
                    let (scope_kind, scope_label, scope_locked, scope_categories) =
                        Self::scope_response_fields(&scope);
                    Ok(DistributorListResponse {
                        scope: scope_kind,
                        scope_label,
                        scope_locked,
                        scope_category_ids: scope_categories,
                        range: RangeView {
                            start,
                            end,
                            days: (end - start).num_days() + 1,
                        },
                        summary: DistributorSummary {
                            distributor_total: 0,
                            distributor_new: 0,
                            commission_l1: 0,
                            commission_l2: 0,
                            commission_total: 0,
                            settled_amount: 0,
                            pending_amount: 0,
                            pending_offset: 0,
                            reversal_amount: 0,
                            orders: 0,
                        },
                        top: Vec::new(),
                        items: Vec::new(),
                        trend: Vec::new(),
                        total: 0,
                        page,
                        page_size,
                        has_more: false,
                        empty: true,
                        freshness,
                        degraded: true,
                        degradation_tip: Some(format!(
                            "查询耗时超过 {} 秒，已降级为简化结果，请收窄时间范围后重试",
                            self.query_timeout_ms as f64 / 1000.0
                        )),
                        definitions: metric_definitions(),
                        note: "佣金支出 = 已入账 + 待结算；退款回冲单列；待抵扣不重复计入；与 04 余额口径一致".to_string(),
                    })
                }
            }
        };
        let outcome: Result<DistributorListResponse, AppError> =
            match merge_key_for(cache_key.as_deref(), actor) {
                Some(merge_key) => {
                    coalesce(&self.flights, &merge_key, self.wait_timeout(), origin).await
                }
                None => origin().await,
            };
        outcome
    }

    #[allow(clippy::too_many_arguments)]
    async fn compute_distributors_inner(
        &self,
        start: NaiveDate,
        end: NaiveDate,
        scope: &ScopeFilter,
        keyword: Option<&str>,
        top_limit: usize,
        page: u32,
        page_size: u32,
        now: DateTime<Utc>,
        today: NaiveDate,
    ) -> Result<DistributorListResponse, AppError> {
        self.probe_compute();
        let freshness = self
            .build_freshness(start, end, scope, now, false, Some(now))
            .await?;
        let (scope_kind, scope_label, scope_locked, scope_categories) =
            Self::scope_response_fields(scope);
        let mut agg: HashMap<i64, DistAgg> = HashMap::new();
        let mut trend_map: BTreeMap<NaiveDate, DistTrendAgg> = BTreeMap::new();
        if matches!(scope.kind, DataScopeKind::All) {
            let past_end = if end < today {
                end
            } else {
                today - Duration::days(1)
            };
            if start <= past_end {
                let rows: Vec<StatDistributorRow> = sqlx::query_as(
                    "SELECT stat_date, distributor_id, level::int, commission, orders, settled_amount, \
                            pending_offset, pending_amount, reversal_amount, gmv, cal_version, archived_at \
                     FROM stat_distributor_daily WHERE stat_date >= $1 AND stat_date <= $2",
                )
                .bind(start)
                .bind(past_end)
                .fetch_all(&self.pool)
                .await
                .map_err(Self::db_error)?;
                for row in rows {
                    let entry = agg.entry(row.distributor_id).or_default();
                    entry.add_row(
                        &DayDistributorRow {
                            distributor_id: row.distributor_id,
                            level: row.level,
                            commission: row.commission,
                            orders: row.orders,
                            settled_amount: row.settled_amount,
                            pending_offset: row.pending_offset,
                            pending_amount: row.pending_amount,
                            reversal_amount: row.reversal_amount,
                            gmv: row.gmv,
                        },
                        &row.cal_version,
                        row.archived_at.is_some(),
                    );
                    let trend = trend_map.entry(row.stat_date).or_default();
                    if row.level == 1 {
                        trend.commission_l1 += row.commission;
                    } else {
                        trend.commission_l2 += row.commission;
                    }
                    trend.settled_amount += row.settled_amount;
                    trend.pending_amount += row.pending_amount;
                    trend.reversal_amount += row.reversal_amount;
                    trend.has_data = true;
                }
            }
            if includes_today(start, end, today) {
                let live = self.compute_day_live(today, scope).await?;
                add_distributor_live(&mut agg, &mut trend_map, today, &live, &self.cal_version);
            }
        } else {
            let live_end = if end < today { end } else { today };
            let mut cursor = start;
            while cursor <= live_end {
                let live = self.compute_day_live(cursor, scope).await?;
                add_distributor_live(&mut agg, &mut trend_map, cursor, &live, &self.cal_version);
                cursor += Duration::days(1);
            }
        }

        let ids: Vec<i64> = agg.keys().copied().collect();
        let infos = self.distributor_infos(&ids).await?;

        // 分销员总数/新增
        let (distributor_total, distributor_new) = if matches!(scope.kind, DataScopeKind::All) {
            let (_, end_ts) = day_bounds_utc(end);
            let (start_ts, _) = day_bounds_utc(start);
            let total: i64 = sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM distributor WHERE created_at < $1",
            )
            .bind(end_ts)
            .fetch_one(&self.pool)
            .await
            .map_err(Self::db_error)?;
            let new: i64 = sqlx::query_scalar(
                "SELECT COUNT(*)::bigint FROM distributor WHERE created_at >= $1 AND created_at < $2",
            )
            .bind(start_ts)
            .bind(end_ts)
            .fetch_one(&self.pool)
            .await
            .map_err(Self::db_error)?;
            (total, new)
        } else {
            let total = agg.keys().filter(|id| infos.contains_key(id)).count() as i64;
            let (start_ts, _) = day_bounds_utc(start);
            let (_, end_ts) = day_bounds_utc(end);
            let new = infos
                .values()
                .filter(|info| {
                    info.created_at
                        .map(|ts| ts >= start_ts && ts < end_ts)
                        .unwrap_or(false)
                })
                .count() as i64;
            (total, new)
        };

        let mut summary = DistributorSummary {
            distributor_total,
            distributor_new,
            commission_l1: 0,
            commission_l2: 0,
            commission_total: 0,
            settled_amount: 0,
            pending_amount: 0,
            pending_offset: 0,
            reversal_amount: 0,
            orders: 0,
        };
        let mut aggs: Vec<DistAgg> = agg.values().cloned().collect();
        for entry in &aggs {
            summary.settled_amount += entry.settled_amount;
            summary.pending_amount += entry.pending_amount;
            summary.pending_offset += entry.pending_offset;
            summary.reversal_amount += entry.reversal_amount;
            summary.orders += entry.orders;
        }
        for trend in trend_map.values() {
            summary.commission_l1 += trend.commission_l1;
            summary.commission_l2 += trend.commission_l2;
        }
        summary.commission_total = summary.settled_amount + summary.pending_amount;

        aggs.sort_by(|a, b| {
            b.commission
                .cmp(&a.commission)
                .then(a.distributor_id.cmp(&b.distributor_id))
        });
        let top: Vec<DistributorTopItem> = aggs
            .iter()
            .take(top_limit)
            .enumerate()
            .map(|(index, entry)| {
                let info = infos.get(&entry.distributor_id);
                DistributorTopItem {
                    rank: index + 1,
                    distributor_id: entry.distributor_id,
                    name: info
                        .map(|value| value.name.clone())
                        .unwrap_or_else(|| format!("分销员#{}", entry.distributor_id)),
                    phone_masked: info.and_then(|value| value.phone_masked.clone()),
                    dist_code: info.and_then(|value| value.dist_code.clone()),
                    commission: entry.commission,
                    orders: entry.orders,
                    avg_order_amount: avg_cents(entry.gmv, entry.orders),
                    settled_amount: entry.settled_amount,
                    pending_amount: entry.pending_amount,
                    reversal_amount: entry.reversal_amount,
                }
            })
            .collect();

        let mut filtered: Vec<DistributorItem> = aggs
            .iter()
            .filter(|entry| {
                let Some(keyword) = keyword else {
                    return true;
                };
                let info = infos.get(&entry.distributor_id);
                let name = info
                    .map(|value| value.name.to_lowercase())
                    .unwrap_or_default();
                let code = info
                    .and_then(|value| value.dist_code.clone())
                    .unwrap_or_default()
                    .to_lowercase();
                let phone = info
                    .and_then(|value| value.phone_masked.clone())
                    .unwrap_or_default()
                    .to_lowercase();
                name.contains(keyword) || code.contains(keyword) || phone.contains(keyword)
            })
            .map(|entry| {
                let info = infos.get(&entry.distributor_id);
                DistributorItem {
                    distributor_id: entry.distributor_id,
                    name: info
                        .map(|value| value.name.clone())
                        .unwrap_or_else(|| format!("分销员#{}", entry.distributor_id)),
                    phone_masked: info.and_then(|value| value.phone_masked.clone()),
                    dist_code: info.and_then(|value| value.dist_code.clone()),
                    levels: entry.levels.iter().copied().collect(),
                    commission: entry.commission,
                    settled_amount: entry.settled_amount,
                    pending_amount: entry.pending_amount,
                    pending_offset: entry.pending_offset,
                    reversal_amount: entry.reversal_amount,
                    orders: entry.orders,
                    gmv: entry.gmv,
                    avg_order_amount: avg_cents(entry.gmv, entry.orders),
                    has_data: entry.has_data(),
                    archived: entry.archived,
                    cal_versions: entry.cal_versions.iter().cloned().collect(),
                }
            })
            .collect();
        let total = filtered.len() as i64;
        let start_index = ((page - 1) as usize) * (page_size as usize);
        let paged: Vec<DistributorItem> = filtered
            .drain(..)
            .skip(start_index)
            .take(page_size as usize)
            .collect();
        let has_more = (start_index + paged.len()) < total as usize;

        let mut trend = Vec::new();
        let mut cursor = start;
        let limit_end = if end > today { today } else { end };
        while cursor <= limit_end {
            let entry = trend_map.get(&cursor).cloned().unwrap_or_default();
            trend.push(DistributorTrendPoint {
                date: cursor,
                commission_l1: entry.commission_l1,
                commission_l2: entry.commission_l2,
                commission_total: entry.commission_l1 + entry.commission_l2,
                settled_amount: entry.settled_amount,
                pending_amount: entry.pending_amount,
                reversal_amount: entry.reversal_amount,
                has_data: entry.has_data,
            });
            cursor += Duration::days(1);
        }

        let empty = summary.commission_total == 0
            && summary.reversal_amount == 0
            && summary.orders == 0
            && total == 0;
        Ok(DistributorListResponse {
            scope: scope_kind,
            scope_label,
            scope_locked,
            scope_category_ids: scope_categories,
            range: RangeView {
                start,
                end,
                days: (end - start).num_days() + 1,
            },
            summary,
            top,
            items: paged,
            trend,
            total,
            page,
            page_size,
            has_more,
            empty,
            freshness,
            degraded: false,
            degradation_tip: None,
            definitions: metric_definitions(),
            note: "佣金支出 = 已入账净额 + 待结算净额，退款回冲单列，待抵扣不重复计入，与 04 余额口径一致；订单数按分销员去重".to_string(),
        })
    }

    pub(crate) async fn distributor_infos(
        &self,
        ids: &[i64],
    ) -> Result<HashMap<i64, DistributorInfoRow>, AppError> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<DistributorInfoRow> = sqlx::query_as(
            "SELECT d.id, COALESCE(u.nickname, CONCAT('分销员#', d.id)) AS name, \
                    u.phone_masked, d.dist_code, d.status, d.created_at \
             FROM distributor d LEFT JOIN \"user\" u ON u.id = d.user_id WHERE d.id = ANY($1)",
        )
        .bind(ids)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        Ok(rows.into_iter().map(|row| (row.id, row)).collect())
    }

    // ---------------- 用户分析 ----------------

    pub async fn admin_users(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        query: RangeQuery,
    ) -> Result<UserAnalyticsResponse, AppError> {
        self.require_read(actor, meta, "analytics.users").await?;
        let scope = self
            .authorize_scope(actor, query.scope.as_deref(), meta, "analytics.users")
            .await?;
        let now = self.now();
        let today = shanghai_today(now);
        let start = parse_date_param(query.start.as_deref(), "start", today)?;
        let end = parse_date_param(query.end.as_deref(), "end", today)?;
        validate_range(start, end)?;
        let includes_now = includes_today(start, end, today);
        let cache_key = if includes_now {
            Some(format!(
                "anl:users:{}:{}:{}:{}:{}:{}",
                self.cal_version,
                start,
                end,
                scope.kind.as_str(),
                scope
                    .category_ids
                    .iter()
                    .map(i64::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
                scope.operator_id.unwrap_or(0)
            ))
        } else {
            None
        };
        if let Some(key) = cache_key.as_ref() {
            if let Some(mut cached) = self.cache_get::<UserAnalyticsResponse>(key).await {
                cached.freshness.cache.hit = true;
                return Ok(cached);
            }
        }
        // 2-4：同键在途请求合并。合并键含 actor；cache key / TTL / 降级口径保持不变。
        let origin = || async {
            let compute = self.compute_users_inner(start, end, &scope, now, today);
            let result = if self.query_timeout_ms == 0 {
                Err(())
            } else {
                tokio::time::timeout(StdDuration::from_millis(self.query_timeout_ms), compute)
                    .await
                    .map_err(|_| ())
                    .and_then(|res| res.map_err(|_| ()))
            };
            match result {
                Ok(response) => {
                    if let Some(key) = cache_key.as_ref() {
                        self.cache_set(key, &response).await;
                    }
                    Ok(response)
                }
                Err(()) => {
                    let freshness = self
                        .build_freshness(start, end, &scope, now, false, None)
                        .await?;
                    let (scope_kind, scope_label, scope_locked, scope_categories) =
                        Self::scope_response_fields(&scope);
                    Ok(UserAnalyticsResponse {
                        scope: scope_kind,
                        scope_label,
                        scope_locked,
                        scope_category_ids: scope_categories,
                        range: RangeView {
                            start,
                            end,
                            days: (end - start).num_days() + 1,
                        },
                        summary: UserSummary {
                            new_users: 0,
                            paying_users: 0,
                            new_customers: 0,
                            old_customers: 0,
                            repeat_users: 0,
                            repeat_rate_bps: None,
                            paid_orders: 0,
                            gmv: 0,
                            avg_order_amount: None,
                            new_orders: 0,
                            old_orders: 0,
                            new_gmv: 0,
                            old_gmv: 0,
                            new_avg_order_amount: None,
                            old_avg_order_amount: None,
                            new_gmv_ratio_bps: None,
                            old_gmv_ratio_bps: None,
                        },
                        composition: UserComposition {
                            by: "gmv".to_string(),
                            new_gmv: 0,
                            old_gmv: 0,
                            new_ratio_bps: None,
                            old_ratio_bps: None,
                        },
                        segments: Vec::new(),
                        new_users_trend: Vec::new(),
                        freshness,
                        reconciliation_with_user_table: false,
                        degraded: true,
                        degradation_tip: Some(format!(
                            "查询耗时超过 {} 秒，已降级为简化结果，请收窄时间范围后重试",
                            self.query_timeout_ms as f64 / 1000.0
                        )),
                        definitions: metric_definitions(),
                        note:
                            "新客=期内首次支付成功；复购=期内支付满2次；注册未支付不计入新客与转化"
                                .to_string(),
                    })
                }
            }
        };
        let outcome: Result<UserAnalyticsResponse, AppError> =
            match merge_key_for(cache_key.as_deref(), actor) {
                Some(merge_key) => {
                    coalesce(&self.flights, &merge_key, self.wait_timeout(), origin).await
                }
                None => origin().await,
            };
        outcome
    }

    async fn compute_users_inner(
        &self,
        start: NaiveDate,
        end: NaiveDate,
        scope: &ScopeFilter,
        now: DateTime<Utc>,
        today: NaiveDate,
    ) -> Result<UserAnalyticsResponse, AppError> {
        self.probe_compute();
        let freshness = self
            .build_freshness(start, end, scope, now, false, Some(now))
            .await?;
        let (scope_kind, scope_label, scope_locked, scope_categories) =
            Self::scope_response_fields(scope);
        let (range_start_ts, _) = day_bounds_utc(start);
        let (_, range_end_ts) = day_bounds_utc(end);

        // 新增用户：全部范围直接按 02 user.registered_at 实时对账；授权范围按逐日实时口径。
        let mut new_users_trend: Vec<UserNewTrendPoint> = Vec::new();
        let mut new_users_total = 0i64;
        let stat_user_rows: Vec<StatUserRow> = sqlx::query_as(
            "SELECT stat_date, new_users, active_users, repeat_users, new_gmv, old_gmv, \
                    cal_version, archived_at FROM stat_user_daily \
             WHERE stat_date >= $1 AND stat_date <= $2 ORDER BY stat_date",
        )
        .bind(start)
        .bind(end)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let stat_user_map: HashMap<NaiveDate, StatUserRow> = stat_user_rows
            .iter()
            .map(|row| (row.stat_date, row.clone()))
            .collect();
        if matches!(scope.kind, DataScopeKind::All) {
            let rows: Vec<(NaiveDate, i64)> = sqlx::query_as(
                "SELECT (registered_at AT TIME ZONE 'Asia/Shanghai')::date AS day, COUNT(*)::bigint \
                 FROM \"user\" WHERE registered_at >= $1 AND registered_at < $2 GROUP BY 1 ORDER BY 1",
            )
            .bind(range_start_ts)
            .bind(range_end_ts)
            .fetch_all(&self.pool)
            .await
            .map_err(Self::db_error)?;
            let map: HashMap<NaiveDate, i64> = rows.into_iter().collect();
            let mut cursor = start;
            while cursor <= end {
                let count = map.get(&cursor).copied().unwrap_or(0);
                new_users_total += count;
                let archived = stat_user_map
                    .get(&cursor)
                    .map(|row| row.archived_at.is_some())
                    .unwrap_or(false);
                new_users_trend.push(UserNewTrendPoint {
                    date: cursor,
                    new_users: count,
                    has_data: count > 0,
                    archived,
                });
                cursor += Duration::days(1);
            }
        } else {
            let live_end = if end < today { end } else { today };
            let mut cursor = start;
            while cursor <= live_end {
                let live = self.compute_day_live(cursor, scope).await?;
                new_users_total += live.new_users;
                new_users_trend.push(UserNewTrendPoint {
                    date: cursor,
                    new_users: live.new_users,
                    has_data: live.new_users > 0,
                    archived: false,
                });
                cursor += Duration::days(1);
            }
            while cursor <= end {
                new_users_trend.push(UserNewTrendPoint {
                    date: cursor,
                    new_users: 0,
                    has_data: false,
                    archived: false,
                });
                cursor += Duration::days(1);
            }
        }

        // 用户分层：期内支付用户按首次支付日期划分新客/老客，并计算复购。
        let kind = scope_code(scope);
        let category_ids = cats(scope);
        let operator = scope_op(scope);
        let cond = order_scope_cond(4, 5, 6);
        let segment_rows: Vec<(String, i64, i64, i64, i64)> = sqlx::query_as(&format!(
            "WITH period_orders AS ( \
                 SELECT o.id, o.user_id, o.pay_amount \
                 FROM orders o \
                 WHERE o.paid_at IS NOT NULL AND o.paid_at >= $1 AND o.paid_at < $2 AND {cond} \
             ), \
             period_users AS (SELECT DISTINCT user_id FROM period_orders), \
             first_paid AS ( \
                 SELECT o.user_id, MIN((o.paid_at AT TIME ZONE 'Asia/Shanghai')::date) AS first_day \
                 FROM orders o \
                 WHERE o.paid_at IS NOT NULL AND o.paid_at < $2 \
                   AND o.user_id IN (SELECT user_id FROM period_users) AND {cond} \
                 GROUP BY o.user_id \
             ), \
             per_user AS ( \
                 SELECT p.user_id, COUNT(*)::bigint AS orders, SUM(p.pay_amount)::bigint AS gmv, f.first_day \
                 FROM period_orders p JOIN first_paid f ON f.user_id = p.user_id \
                 GROUP BY p.user_id, f.first_day \
             ) \
             SELECT CASE WHEN first_day >= $3::date THEN 'new' ELSE 'old' END AS segment, \
                    COUNT(*)::bigint AS paying_users, \
                    COALESCE(SUM(orders), 0)::bigint AS paid_orders, \
                    COALESCE(SUM(CASE WHEN orders >= 2 THEN 1 ELSE 0 END), 0)::bigint AS repeat_users, \
                    COALESCE(SUM(gmv), 0)::bigint AS gmv \
             FROM per_user GROUP BY 1"
        ))
        .bind(range_start_ts)
        .bind(range_end_ts)
        .bind(start)
        .bind(kind)
        .bind(&category_ids)
        .bind(operator)
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;

        let mut new_seg = (0i64, 0i64, 0i64, 0i64);
        let mut old_seg = (0i64, 0i64, 0i64, 0i64);
        for (segment, paying_users, paid_orders, repeat_users, gmv) in &segment_rows {
            if segment == "new" {
                new_seg = (*paying_users, *paid_orders, *repeat_users, *gmv);
            } else if segment == "old" {
                old_seg = (*paying_users, *paid_orders, *repeat_users, *gmv);
            }
        }
        let live_paying = new_seg.0 + old_seg.0;
        let live_orders = new_seg.1 + old_seg.1;
        let live_repeat = new_seg.2 + old_seg.2;
        let live_gmv = new_seg.3 + old_seg.3;

        let stat_sum = StatUserSum::from_rows(stat_user_rows.iter());
        let stat_paid_orders: i64 = {
            let rows: Vec<StatDailyRow> = sqlx::query_as(
                "SELECT stat_date, gmv, paid_orders, refund_amount, refund_orders, new_users, \
                        order_users, commission_l1, commission_l2, commission_settled, \
                        commission_pending, commission_reversal, stock_out_qty, stock_avg, \
                        stock_begin, stock_end, batch_no, cal_version, archived_at, updated_at \
                 FROM stat_daily WHERE stat_date >= $1 AND stat_date <= $2",
            )
            .bind(start)
            .bind(end)
            .fetch_all(&self.pool)
            .await
            .map_err(Self::db_error)?;
            rows.iter().map(|row| row.paid_orders).sum()
        };
        let mut new_customers = new_seg.0;
        let mut old_customers = old_seg.0;
        let mut repeat_users = live_repeat;
        let mut paying_users = live_paying;
        let mut paid_orders = live_orders;
        let mut gmv = live_gmv;
        let mut new_orders = new_seg.1;
        let mut old_orders = old_seg.1;
        let mut new_gmv = new_seg.3;
        let mut old_gmv = old_seg.3;
        // 业务表无支付订单（如归档场景）时回退 stat_user_daily / stat_daily 汇总。
        if live_paying == 0 && stat_sum.has_any() {
            paying_users = stat_sum.active_users;
            repeat_users = stat_sum.repeat_users;
            new_gmv = stat_sum.new_gmv;
            old_gmv = stat_sum.old_gmv;
            gmv = if stat_sum.new_gmv + stat_sum.old_gmv > 0 {
                stat_sum.new_gmv + stat_sum.old_gmv
            } else {
                stat_sum.gmv
            };
            paid_orders = stat_paid_orders;
            new_customers = 0;
            old_customers = 0;
            new_orders = 0;
            old_orders = 0;
        }
        let repeat_rate_bps = ratio_bps(repeat_users, paying_users);
        let avg_order_amount = avg_cents(gmv, paid_orders);
        let new_avg_order_amount = avg_cents(new_gmv, new_orders);
        let old_avg_order_amount = avg_cents(old_gmv, old_orders);
        let new_gmv_ratio_bps = ratio_bps(new_gmv, gmv);
        let old_gmv_ratio_bps = ratio_bps(old_gmv, gmv);

        let new_repeat_rate = ratio_bps(new_seg.2, new_seg.0);
        let old_repeat_rate = ratio_bps(old_seg.2, old_seg.0);
        let segments = vec![
            UserSegment {
                segment: "new".to_string(),
                label: "新客".to_string(),
                definition: "本期首次支付成功的用户（注册未支付不算新客）".to_string(),
                paying_users: new_customers,
                paid_orders: new_seg.1,
                repeat_users: new_seg.2,
                repeat_rate_bps: new_repeat_rate,
                gmv: new_seg.3,
                avg_order_amount: avg_cents(new_seg.3, new_seg.1),
            },
            UserSegment {
                segment: "old".to_string(),
                label: "老客".to_string(),
                definition: "本期之前已有支付成功订单且本期有支付的用户".to_string(),
                paying_users: old_customers,
                paid_orders: old_seg.1,
                repeat_users: old_seg.2,
                repeat_rate_bps: old_repeat_rate,
                gmv: old_seg.3,
                avg_order_amount: avg_cents(old_seg.3, old_seg.1),
            },
            UserSegment {
                segment: "total".to_string(),
                label: "合计".to_string(),
                definition: "期内支付用户合计（新客 + 老客，互斥不重复）".to_string(),
                paying_users,
                paid_orders,
                repeat_users,
                repeat_rate_bps,
                gmv,
                avg_order_amount,
            },
        ];
        let _empty = paying_users == 0 && gmv == 0 && new_users_total == 0;
        Ok(UserAnalyticsResponse {
            scope: scope_kind,
            scope_label,
            scope_locked,
            scope_category_ids: scope_categories,
            range: RangeView {
                start,
                end,
                days: (end - start).num_days() + 1,
            },
            summary: UserSummary {
                new_users: new_users_total,
                paying_users,
                new_customers,
                old_customers,
                repeat_users,
                repeat_rate_bps,
                paid_orders,
                gmv,
                avg_order_amount,
                new_orders,
                old_orders,
                new_gmv,
                old_gmv,
                new_avg_order_amount,
                old_avg_order_amount,
                new_gmv_ratio_bps,
                old_gmv_ratio_bps,
            },
            composition: UserComposition {
                by: "gmv".to_string(),
                new_gmv,
                old_gmv,
                new_ratio_bps: new_gmv_ratio_bps,
                old_ratio_bps: old_gmv_ratio_bps,
            },
            segments,
            new_users_trend,
            freshness,
            reconciliation_with_user_table: true,
            degraded: false,
            degradation_tip: None,
            definitions: metric_definitions(),
            note: "新客=期内首次支付成功；老客=本期前已支付且本期有支付；复购率=期内支付满2次用户÷期内支付用户；注册未支付不计入新客与转化；新增用户数与 02 用户表注册时间实时对账".to_string(),
        })
    }

    // ---------------- 角色数据范围配置 ----------------

    pub async fn list_role_scopes(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
    ) -> Result<RoleScopeListResponse, AppError> {
        if !(actor.has_read() || actor.has_role_write()) {
            self.write_denied_log(actor, "analytics.role_scopes", "FORBIDDEN", meta, None)
                .await;
            return Err(AppError::forbidden());
        }
        let rows: Vec<RoleScopeRow> = sqlx::query_as(
            "SELECT r.id AS role_id, r.code AS role_code, r.name AS role_name, \
                    s.data_scope, s.category_ids, s.updated_by, s.updated_at \
             FROM role r LEFT JOIN analytics_role_scope s ON s.role_id = r.id ORDER BY r.id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let items = rows
            .into_iter()
            .map(|row| {
                let is_super = row.role_code == "super_admin";
                let (data_scope, category_ids, configured) = if is_super {
                    ("all".to_string(), Vec::new(), false)
                } else {
                    match row.data_scope.as_deref() {
                        Some(scope) => {
                            let ids = row
                                .category_ids
                                .as_ref()
                                .and_then(|value| {
                                    serde_json::from_value::<Vec<i64>>(value.clone()).ok()
                                })
                                .unwrap_or_default();
                            (scope.to_string(), ids, true)
                        }
                        None => ("all".to_string(), Vec::new(), false),
                    }
                };
                let kind = DataScopeKind::parse(&data_scope).unwrap_or(DataScopeKind::All);
                RoleScopeView {
                    role_id: row.role_id,
                    role_code: row.role_code,
                    role_name: row.role_name,
                    data_scope: data_scope.clone(),
                    data_scope_label: kind.label().to_string(),
                    category_ids,
                    locked: kind != DataScopeKind::All,
                    configured,
                    updated_by: if is_super { None } else { row.updated_by },
                    updated_at: if is_super { None } else { row.updated_at },
                }
            })
            .collect();
        Ok(RoleScopeListResponse {
            items,
            notes: vec![
                "数据范围按角色固定：全部 / 指定分类 / 仅本人，服务端强制过滤，不支持行级自定义".to_string(),
                "仅本人范围按当前操作人发货或操作日志归属的订单统计；分类范围需配置分类并自动包含子分类".to_string(),
                "超管固定为全部范围；范围变更写入操作日志".to_string(),
            ],
        })
    }

    pub async fn update_role_scope(
        &self,
        actor: &AdminAnalyticsActor,
        meta: &RequestMeta,
        role_id: i64,
        body: &Value,
    ) -> Result<RoleScopeUpdateResponse, AppError> {
        if !actor.has_role_write() {
            self.write_denied_log(actor, "analytics.scope_change", "FORBIDDEN", meta, None)
                .await;
            return Err(AppError::forbidden());
        }
        let Some(object) = body.as_object() else {
            return Err(AppError::validation("body", "请求体需为 JSON 对象"));
        };
        for key in object.keys() {
            if !matches!(key.as_str(), "data_scope" | "category_ids" | "reason") {
                return Err(AppError::new(
                    shop_domain::product::ErrorKind::BadRequest,
                    "ROW_LEVEL_SCOPE_NOT_SUPPORTED",
                    "不支持行级自定义数据范围，数据范围仅按角色固定配置",
                )
                .with_details(json!({ "unsupported_field": key })));
            }
        }
        let scope_raw = object
            .get("data_scope")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| AppError::validation("data_scope", "缺少 data_scope"))?;
        if matches!(scope_raw, "row" | "custom" | "users" | "orders") || scope_raw.contains("row") {
            return Err(AppError::new(
                shop_domain::product::ErrorKind::BadRequest,
                "ROW_LEVEL_SCOPE_NOT_SUPPORTED",
                "不支持行级自定义数据范围，数据范围仅按角色固定配置",
            ));
        }
        let kind = DataScopeKind::parse(scope_raw).ok_or_else(|| {
            AppError::new(
                shop_domain::product::ErrorKind::BadRequest,
                "SCOPE_INVALID",
                "数据范围取值仅支持 all / category / self",
            )
        })?;
        let mut category_ids: Vec<i64> = Vec::new();
        if kind == DataScopeKind::Category {
            let Some(array) = object.get("category_ids").and_then(Value::as_array) else {
                return Err(AppError::validation(
                    "category_ids",
                    "指定分类范围必须提供非空 category_ids",
                ));
            };
            for value in array {
                let Some(id) = value.as_i64() else {
                    return Err(AppError::validation(
                        "category_ids",
                        "category_ids 需为正整数数组",
                    ));
                };
                if id <= 0 {
                    return Err(AppError::validation(
                        "category_ids",
                        "category_ids 需为正整数数组",
                    ));
                }
                category_ids.push(id);
            }
            if category_ids.is_empty() {
                return Err(AppError::validation(
                    "category_ids",
                    "指定分类范围必须提供非空 category_ids",
                ));
            }
            category_ids.sort_unstable();
            category_ids.dedup();
            let existing: Vec<i64> =
                sqlx::query_scalar("SELECT id FROM category WHERE id = ANY($1::bigint[])")
                    .bind(&category_ids)
                    .fetch_all(&self.pool)
                    .await
                    .map_err(Self::db_error)?;
            let existing_set: HashSet<i64> = existing.into_iter().collect();
            if category_ids.iter().any(|id| !existing_set.contains(id)) {
                return Err(AppError::validation("category_ids", "包含不存在的分类"));
            }
        } else if let Some(array) = object.get("category_ids").and_then(Value::as_array) {
            if !array.is_empty() {
                return Err(AppError::validation(
                    "category_ids",
                    "仅指定分类范围允许设置 category_ids",
                ));
            }
        }
        let role: Option<(String, String)> =
            sqlx::query_as("SELECT code, name FROM role WHERE id = $1")
                .bind(role_id)
                .fetch_optional(&self.pool)
                .await
                .map_err(Self::db_error)?;
        let Some((role_code, role_name)) = role else {
            return Err(AppError::not_found("ROLE_NOT_FOUND", "角色不存在"));
        };
        if role_code == "super_admin" {
            return Err(AppError::validation("role_id", "超管固定为全部数据范围"));
        }
        let before: Option<(String, Value)> = sqlx::query_as(
            "SELECT data_scope, category_ids FROM analytics_role_scope WHERE role_id = $1",
        )
        .bind(role_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let (before_scope, before_category_ids) = before
            .map(|(scope, ids)| {
                let parsed = serde_json::from_value::<Vec<i64>>(ids).unwrap_or_default();
                (scope, parsed)
            })
            .unwrap_or_else(|| ("all".to_string(), Vec::new()));
        let category_json = serde_json::to_value(&category_ids).unwrap_or_else(|_| json!([]));
        let now = self.now();
        sqlx::query(
            "INSERT INTO analytics_role_scope (role_id, data_scope, category_ids, updated_by, updated_at) \
             VALUES ($1, $2, $3::jsonb, $4, $5) \
             ON CONFLICT (role_id) DO UPDATE SET data_scope = EXCLUDED.data_scope, \
               category_ids = EXCLUDED.category_ids, updated_by = EXCLUDED.updated_by, updated_at = EXCLUDED.updated_at",
        )
        .bind(role_id)
        .bind(kind.as_str())
        .bind(&category_json)
        .bind(actor.operator_id)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(Self::db_error)?;
        let changed = before_scope != kind.as_str() || before_category_ids != category_ids;
        if changed {
            self.write_success_log(
                actor,
                "analytics.scope_change",
                "role_scope",
                role_id,
                Some(role_code.clone()),
                Some(json!({ "data_scope": before_scope, "category_ids": before_category_ids })),
                Some(json!({
                    "data_scope": kind.as_str(),
                    "category_ids": category_ids,
                    "reason": object.get("reason").and_then(Value::as_str),
                })),
            )
            .await;
        }
        Ok(RoleScopeUpdateResponse {
            role: RoleScopeView {
                role_id,
                role_code,
                role_name,
                data_scope: kind.as_str().to_string(),
                data_scope_label: kind.label().to_string(),
                category_ids,
                locked: kind != DataScopeKind::All,
                configured: true,
                updated_by: Some(actor.operator_id),
                updated_at: Some(now),
            },
            changed,
            before_scope,
            before_category_ids,
        })
    }
}

fn add_distributor_live(
    agg: &mut HashMap<i64, DistAgg>,
    trend_map: &mut BTreeMap<NaiveDate, DistTrendAgg>,
    date: NaiveDate,
    live: &DayLive,
    cal_version: &str,
) {
    for row in &live.distributors {
        let entry = agg.entry(row.distributor_id).or_default();
        entry.add_row(row, cal_version, false);
        let trend = trend_map.entry(date).or_default();
        if row.level == 1 {
            trend.commission_l1 += row.commission;
        } else {
            trend.commission_l2 += row.commission;
        }
        trend.settled_amount += row.settled_amount;
        trend.pending_amount += row.pending_amount;
        trend.reversal_amount += row.reversal_amount;
        trend.has_data = true;
    }
}

#[derive(Debug, Clone, Default)]
struct StatUserSum {
    active_users: i64,
    repeat_users: i64,
    new_gmv: i64,
    old_gmv: i64,
    gmv: i64,
}

impl StatUserSum {
    fn from_rows<'a>(rows: impl Iterator<Item = &'a StatUserRow>) -> Self {
        let mut sum = Self::default();
        for row in rows {
            sum.active_users += row.active_users;
            sum.repeat_users += row.repeat_users;
            sum.new_gmv += row.new_gmv;
            sum.old_gmv += row.old_gmv;
            sum.gmv += row.new_gmv + row.old_gmv;
        }
        sum
    }

    fn has_any(&self) -> bool {
        self.active_users > 0 || self.repeat_users > 0 || self.new_gmv > 0 || self.old_gmv > 0
    }
}

fn sort_goods_items(items: &mut [GoodsItem], sort: &str, order: &str) {
    let asc = order == "asc";
    items.sort_by(|a, b| {
        let primary = match sort {
            "sales_qty" => a.sales_qty.cmp(&b.sales_qty),
            "refund_rate" => a
                .refund_rate_bps
                .unwrap_or(-1)
                .cmp(&b.refund_rate_bps.unwrap_or(-1)),
            _ => a.sales_amount.cmp(&b.sales_amount),
        };
        let primary = if asc { primary } else { primary.reverse() };
        primary.then(a.goods_id.cmp(&b.goods_id))
    });
}

fn sort_category_items(items: &mut [CategoryItem], sort: &str, order: &str) {
    let asc = order == "asc";
    items.sort_by(|a, b| {
        let primary = match sort {
            "sales_qty" => a.sales_qty.cmp(&b.sales_qty),
            "refund_rate" => a
                .refund_rate_bps
                .unwrap_or(-1)
                .cmp(&b.refund_rate_bps.unwrap_or(-1)),
            _ => a.sales_amount.cmp(&b.sales_amount),
        };
        let primary = if asc { primary } else { primary.reverse() };
        primary.then(a.category_id.cmp(&b.category_id))
    });
}
