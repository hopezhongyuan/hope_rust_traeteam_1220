# 性能优化实施方案与决策清单

> **调研性质与边界声明**
> - 本次为**纯只读代码调研**。调研期间未修改/新建任何源文件、迁移文件、配置文件，未执行 `git commit` / `git apply` / shell 写重定向，未运行任何构建、测试或依赖数据库的命令，未连接 `8.152.204.21`、`test3.aition.xin` 或任何远端 PostgreSQL / Redis / 服务器，未自行压测。
> - 本文档（`PERF_OPTIMIZATION_PLAN.md`）是按要求放在 workspace 根目录的唯一新增交付文件，属于未跟踪文档，不改动仓库既有文件；所有迁移草稿仅写在正文，未写入 `migrations/`。
> - **调研基线**：本地 `HEAD`、`main`、`origin/main` 均指向 `7bff9887b421905d4ad24b2b89e64008a5e19ca2`（工作分支包含该提交，调研开始时 `git status` 干净）。行号均按该提交重新定位。
> - **结构与约束权威来源**：`migrations/*.sql`（不以代码注释或记忆猜测字段、索引名与约束名）。SQLx 行为以本地缓存的 `sqlx-core-0.8.6` / `sqlx-postgres-0.8.6` 源码核实。
> - **线上基线数据**采用题目给出的实测结果作为优化依据，不复测。下文涉及的容量与吞吐预估均为基于代码和响应字节模型的推算或理论上限，**不是线上实测承诺**；所有上线与压测对比均须在负责人批准的环境与窗口内执行。

---

## 一、核实结论修正表

以下“一句话一项”给出线索与代码的一致/偏差结论，行号为 `7bff9887` 提交上的真实行号。

1. **订单列表 N+1 位置一致但后台函数名不同**：前台 `OrderService::mp_list_orders` 在 `crates/infra/src/order/service.rs:988`，`build_order_list_item` 在 `service.rs:1042`；后台入口是 `crates/infra/src/order/admin.rs:35` 的 `OrderService::admin_list_orders`（循环在 `admin.rs:117-120` 调 `build_order_list_item(..., true)`），两个列表都只 acquire 一个 `conn` 顺序执行查询。
2. **一页 20 条的 SQL 数**：前台 service 内为 `2 + 20×4 = 82` 条 SQL（含 `MpUser` 鉴权 2 条则整请求 84 条），后台 service 内为 `2 + 20×5 = 102` 条（含 `Principal` 鉴权 2~3 条则整请求 104~105 条）；改成批量后 service 内前台降为 **6 条**（空页早退为 **2 条**）、后台降为 **7 条**（空页为 **2 条**）。
3. **地址与物流单的唯一性成立，但售后不唯一**：`order_address.order_id` 是 `PRIMARY KEY`（`migrations/20261225150000_create_order_module.up.sql:137`），`shipment` 有 `CONSTRAINT uk_shipment_order UNIQUE (order_id)`（`migration:256`），二者对同一 `order_id` 确实至多一行；`after_sale` 只有**进行中部分唯一索引** `uk_after_sale_active (order_id) WHERE status IN ('pending','approved','returning')`（`migration:205-208`），历史已完成/已拒绝售后可有多行，因此批量 `has_after_sale` 必须取 `DISTINCT order_id` 集合，不能按单取一行。
4. **`has_after_sale` 口径与细节**：`build_order_list_item` 用的是 `SELECT EXISTS(SELECT 1 FROM after_sale WHERE order_id = $1)`（`service.rs:1070`），**不看售后状态**（任何售后记录都算 `true`），与 `aftersale.rs:215` 判断“进行中售后”的 SQL 不同；空 `items` 时 `item_count = 0`、`total_qty = 0`（`service.rs:1048-1049,1096-1097`）。
5. **`orders` 现有索引与默认排序盲区**：`orders` 已有 `idx_orders_user_status(user_id, status, id DESC)`（`migration:102`）和 `idx_orders_created(created_at DESC, id DESC)`（`migration:103`），**没有 `(user_id, id DESC)`**；C 端不传 `status` 时，`($2 IS NULL OR status = $2)` 让 `(user_id, status, id DESC)` 无法在 `user_id` 内直接按 `id DESC` 有序输出（会 Sort 或退化为 PK 倒扫过滤 `user_id`），因此 QueryBuilder 按需拼 `status` + 补 `(user_id, id DESC)` 是必要的，而 `status` 非空时原 `(user_id, status, id DESC)` 已完全匹配、应保留。
6. **后台订单列表固定多做了 `LEFT JOIN order_address`**：`admin.rs:75` 的 `condition` 无论是否传地址相关筛选都带 `LEFT JOIN order_address addr ON addr.order_id = o.id`；由于 `addr.order_id` 是 PK（1:1 不改变行数），在 `keyword/phone/receiver` 均为 None 时省略该 JOIN 对 `COUNT` 与分页查询均 100% 等价。
7. **订单列表响应的键与体积来源**：`OrderListItem` 有 26 个字段（`service.rs:1082-1115`），其中 **21 个键恒定输出**（`paid_at`、`shipped_at`、`completed_at`、`cancelled_at`、`close_reason` 为 None 时仍输出 `null`），只有 `user`、`address`、`expires_at`、`after_sale_deadline`、`shipment` 5 个字段有 `skip_serializing_if`；`OrderItemBrief` 是 6 字段（`domain/src/order/model.rs:171-178`），C 端 `address.phone` 是明文、后台 `admin=true` 时 `address.phone` 与 `phone_masked` 都是掩码（`order/model.rs:150-155`）；按实测 `11.36 Mbps / 94.5 QPS / 8` 反推平均每响应约 **15.0 KB**，大头来自 20 条订单的 `items` 快照字符串与嵌套地址。
8. **`list_logs` 参数比线索多一个 `$8 result`，且 `$4` 与 `$5` 在 Rust 层互斥**：`list_logs`（`settings/service.rs:2268`）过滤参数为 `$1 effective_from`、`$2 effective_to`、`$3 cutoff`、`$4 actor_id`、`$5 actor_like`、`$6 module`、`$7 action`、`$8 result`（`:2317-2323`）；由于 `actor_id = query.actor_id.or_else(parse actor_text)` 且 `actor_like` 只在 `actor_id.is_none()` 时才为 Some（`:2281-2305`），当前代码里 `$4` 与 `$5` 不会同时非 NULL，但原 SQL 中二者确实是 `AND` 关系，QueryBuilder 用两个独立 `if let` 并在 OR 条件外包括号对任意组合严格等价。
9. **`list_logs` 列表 SQL 多 SELECT 了 4 个随后被丢弃的字段**：列表查询 SELECT 了 `before_json, after_json, request_id, user_agent`（`settings/service.rs:2337-2342`），但映射 `OperationLogItem`（`:2362-2376`）时**这 4 个字段全部被丢弃**（详情 `get_log` 在 `:2392-2395` 另行查询使用它们）；从列表 SELECT 去掉这 4 列是纯赚且**零接口契约变化**。
10. **`operation_log` 索引与保留期机制**：现有索引只有 PK（`operation_log_pkey(id)`）、`idx_log_created(created_at DESC)`、`idx_log_actor(actor_id, created_at DESC)`、`idx_log_module(module, created_at DESC)`（`migrations/20261224180000_create_settings_module.up.sql:105-107`），**没有 `action` 索引，也没有 `(created_at DESC, id DESC)`**；且表上有触发器拒绝 UPDATE/DELETE/TRUNCATE（同文件 `:109-111`），`LOG_RETENTION_DAYS = 365`（`domain/src/settings.rs:14`）只是查询 cutoff、并不删数据，表会持续增长，索引效率会随时间更重要。
11. **`list_logs` 没有 `has_more` 字段**：`OperationLogListResponse` 只有 `items, total, page, page_size, retention_notice`（`settings/service.rs:2378-2385`）；因此 COUNT 加 10 秒缓存时直接滞后的是 **`total`**（前端分页器据 `total/page/page_size` 计算的页数/末页可达性间接随之滞后最多 10 秒），而库存流水 `list_ledger` 才有 `has_more = offset + items.len() < total`（`inventory/balance.rs:257`）会同步滞后。
12. **SQLx `CONCURRENTLY` 迁移的两个硬限制（已在本地 sqlx 0.8.6 源码核实）**：`-- no-transaction` 必须从文件**第 1 个字节**开始匹配（`sqlx-core/src/migrate/source.rs:127`），SQLx 此时不发 `BEGIN`（`sqlx-postgres/src/migrate.rs:214-225`）；但 `&str` 通过 simple query 一次性发送整个文件内容（`sqlx-postgres/src/connection/executor.rs:280-283`），PostgreSQL 会把**同一 Query 消息里的多条语句放进同一个隐式事务块**，导致 `CREATE INDEX CONCURRENTLY` 仍然报 `cannot run inside a transaction block` → **CONCURRENTLY 迁移必须“`-- no-transaction` 首行 + 每个 `.sql` 文件仅一条 DDL 语句”**，建索引、删旧索引拆成不同迁移对；此外 `no_tx` 模式下迁移执行与 `_sqlx_migrations` 记账**非原子**，失败可能留下部分已提交索引（含 `indisvalid=false` 的无效索引）。
13. **`migrations/README.md` 清单滞后**：目录实际有 **19 个 `.up.sql` 文件**（最大版本 `20261229100000_growth_level_recalc`），README 表格只登记了 12 个，漏了 `20261225190000`、`20261225220000`、`20261226230000`、`20261227200000`、`20261227210000`、`20261228120000`、`20261228180000` 共 7 个版本；新增迁移时间戳必须严格大于 `20261229100000` 且全局唯一，并在实施时补登 README（含补登历史遗漏项需另与负责人确认口径）。
14. **库存流水代码与索引细节**：`list_ledger` 已使用动态 `QueryBuilder` + `push_ledger_filters`（`inventory/balance.rs:200-233, 268-302`），不是静态 `$n IS NULL OR`；`LEDGER_RETENTION_DAYS = 730`（`domain/src/inventory.rs:12`），`retention_notice` 固定为 `Some("仅保留近 2 年")`，判断条件是 `from < cutoff || to < cutoff`（`balance.rs:179-183`，含 `to < cutoff`）；`idx_ledger_sku_created` 真实定义是 **`(sku_id, id DESC)`**（第二列是 `id DESC` 不是 `created_at`，`20261224120000_create_inventory_module.up.sql:36`），另有 `idx_ledger_doc(doc_no)`（`:37`，前导 `%` 模糊查用不上）、`idx_ledger_created(created_at DESC)`（`:38`）和 analytics 加的 `idx_inventory_ledger_biz_time(biz_type, created_at)`（`20261225220000:177`）。
15. **`list_balances` 的 3 条 SQL 与 `summary` 特征**：`list_balances`（`balance.rs:72-140`）在同一连接上执行过滤 `COUNT(*)`（`:79-85`）、分页 `SELECT`（`:88-105`）和**不带任何分页/筛选条件的全局 `load_summary`**（`:131` 调用，定义在 `:143-171`），共 **3 条 SQL**；`low_stock_threshold()` 固定返回常量 `LOW_STOCK_THRESHOLD = 10`（`inventory/service.rs:291-293`、`domain/src/inventory.rs:8`），并不读环境变量，行内 `stock_status` 由 `stock_status_for(available)` 计算（`balance.rs:123`），与过滤用的阈值常量 10 是一致的。
16. **会话过期与 `last_seen_at` 读取面**：后台 `authenticate_session`（`settings/service.rs:445-503`）确实 SELECT 了 `s.last_seen_at`（`:457`），用 `last_seen_at + 30min` 判 `idle_deadline`（`:470-483`，`SESSION_IDLE_MINUTES = 30`），并在 `:484-488` 每请求 `UPDATE ... SET last_seen_at = $2 WHERE id = $1`；前台 `authenticate_session`（`user/service.rs:425-460`）SELECT **没有** `last_seen_at`，过期判断**只看固定 `expires_at`（`SESSION_TTL_DAYS = 7` 天）与 `revoked_at` / `status`**（`:446`），随后 `:449` 每请求 UPDATE；全仓检索 `last_seen` 证实**没有任何 API 返回 `last_seen_at`，也没有会话列表接口读它**，所以“最近活跃时间”展示影响为 **0**。
17. **后台鉴权 SQL 数区分超管**：非超管是 3 条 SQL（SELECT 三表 JOIN + UPDATE `last_seen_at` + `load_role_permissions`），超管因 `load_role_permissions` 走内存 `PERMISSION_CATALOG`（`settings/service.rs:428-444`）只做 **2 条 SQL**（SELECT + UPDATE），前台每请求 2 条 SQL；这三处查询分别用 `&self.pool` 调用，各自独立获取/归还池连接。
18. **登录常量、`verify_password` 与限流现状**：常量真实值为 `SESSION_IDLE_MINUTES = 30`、`MAX_LOGIN_FAILURES: i16 = 5`、`LOCK_MINUTES = 15`、`SESSION_TTL_HOURS = 8`（小时，不是分钟）、`LOG_RETENTION_DAYS = 365`（`domain/src/settings.rs:10-14`）；`verify_password` 返回 `bool`（`crypto.rs:145-149`，PHC hash 解析失败内部按 `false` 处理），在 `:631` **事务内 + `FOR UPDATE` 行锁内**同步执行（锁 551-555，事务提交 645/686/743）；`/admin/auth/login` **没有任何登录限流代码**（`api/src/settings.rs:52-59` 直接调用，全仓只有支付查询限流和购物车写限流）。
19. **登录分支与日志事务边界**：用户不存在（`:557-569`）、停用（`:570-580`）在跑 Argon2 前返回，不跑 `verify_password`；锁定未到期（`:582-598`）也不跑 Argon2；锁定已到期在事务内先自动解锁并写事务内 `auth.unlock` 日志（`:600-628`）；密码错误的非锁定分支 commit 后 `log_best_effort` 写 `auth.login_fail`（`:688-702`），锁定分支 commit 后**先写 `auth.login_fail`（code `ACCOUNT_LOCKED`）再写 `auth.lock`**（`:647-676`），这两条 best-effort 日志不在原事务内；`auth.unlock` 和 `auth.login_success` 则用 `write_log` 在事务内写（`:624, 737`）——改事务边界时必须保持这些差异，响应为 `LoginResponse { token, expires_at, must_change_password, user: profile, permissions }`（`:762-768`）。
20. **下单 `limit == 0` 的真实行为**：下单 `mp_create_order`（`order/service.rs:640`）在 `:728` 对**全部商品**（含 `limit == 0`）调 `lock_purchase_limit_products` 加 `pg_advisory_xact_lock`，但 `occupied_purchase_qty` 已经被 `if limit > 0` 包住（`:735-750`），**不限购商品在下单流程里并没有执行 `occupied_purchase_qty`**；购物车加购/改量/合并确实对 `limit == 0` 也执行 `occupied_purchase_qty`（`cart/service.rs:507, 652, 962`），但**加购与改量把 `purchased_qty` 直接放进响应字段 `CartItemMutationResponse.purchased_qty`（`:562, :600`）**，不能为了省查询在 `limit == 0` 时把它改写成 0（合并 `:962` 的 `occupied` 只在 `purchase_limit > 0` 分支 `:966-968` 使用，跳过查询才是等价的）。
21. **限购锁的作用域与热点 SKU 瓶颈**：`purchase_limit` 锁 key 是 `purchase_limit:{user_id}:{product_id}`（`cart/limit.rs:14-16`），**按用户隔离**——去掉 `limit == 0` 空锁只减少本请求的 SQL 往返与后台无效锁获取，**不能直接缓解跨用户热点单 SKU 73~75 单/s 的瓶颈**；热点瓶颈是 `inventory_balance` 行锁（`lock_stock_on` 在 `inventory/internal.rs:125-136` 只执行 `UPDATE ... SET locked = locked + $2` 预占锁定量，不扣 `on_hand`）以及行锁一直持有到订单主事务 `COMMIT`（`:980`）期间的大量后续 SQL。
22. **`occupied_purchase_qty_map` 缺商品过滤**：`occupied_purchase_qty`（`cart/limit.rs:52-69`）与 `_map`（`:72-91`）的状态集合、`SUM(GREATEST(oi.qty - oi.refunded_qty, 0))`、`COALESCE(...,0)` 与 `.clamp(0, i32::MAX as i64) as i32` 完全一致，但 `_map` 的 WHERE **少了商品范围过滤**（把用户所有历史买过商品都聚合出来），且当前仓库内唯一非定义调用方是 `cart/service.rs:227`（购物车展示，取值在 `:315-319` 用 `.get(&temp.product_id).copied().unwrap_or(0).max(0)`，且 `purchased_qty` 同样会输出到 `CartItemView`）；另外注释写“支付窗口内预占”，实际 SQL 只按 `status IN ('pending_pay','paid','shipped','completed')` 过滤，**没有按支付截止时间过滤 `pending_pay`**（两版一致，属既有业务口径，本期不应擅自改变）。
23. **下单 SQL 总量与 `MARKETING_ADAPTER` 两种路径**：`mp_create_order` 在 `:647` 先调分销解析（生产注入 `SqlDistributorResolver`，`api/src/state.rs:148`，查 `distributor_relation` 1 SQL），`:650` 只 `pool.acquire()` 一次、`:652` 在 `BEGIN`（`:653`）之前用 `&mut conn` 做条款门禁（当前条款非空时 2 SQL），**事务外没有幂等预查**；`fetch_order_by_create_key`（`:660`）与 `sku_rows`（`:667`）都在事务内。一笔 `K=1, P=1, L=0`（1 个不限购 SKU）、无券、会员等级启用、非重放、库存充足的新建订单请求在 `internal` 营销模式下精确执行 **37 条 SQL 语句**（鉴权 2 + 分销 1 + 条款 2 + 事务内 **23** + 提交后库存流水日志 K=1 条 INSERT 和详情 8 条 SELECT），通用公式为 **`29 + P + L + 7K`** 条 SQL（另含 `BEGIN`/`COMMIT` 2 次协议往返），139 单/s 约 **5,143 SQL/s** 压向 PG；进程内报价条件是 `MARKETING_ADAPTER` 缺省/`internal`（`order/gateways.rs:455-475` 缺省 `"internal"`，`state.rs:136-152` 注入 `Some`），此时 quote 走 `quote_contract_on` 复用 `&mut tx`（正常无券 4 SQL）；若线上显式配 `MARKETING_ADAPTER=http`，则走 `self.marketing.quote`（`:803`）的 **HTTP 调用**（本地 0 SQL），且在已开启订单事务、持有 `create_key` 咨询锁和池连接期间发出（旧工厂 `marketing_gateway_from_env` 缺省 `"http"` 与前者不一致，需负责人核对线上环境变量）。
24. **库存锁单 SKU 成功路径是 5 条 SQL**：`lock_stock_on`（`inventory/internal.rs:102-193`）依次执行 `pg_advisory_xact_lock`（键 `lock:{order_no}:{sku_id}`，`:40-46,59-66`）、预查重放流水 `replay_internal_ledger`（`:68-76`）、`ensure_active_sku`（`inventory/service.rs:130-138`）、条件 `UPDATE inventory_balance ... WHERE on_hand - locked >= $2`（`:125-136`）、`insert_ledger`（`:152-171`）；库存不足失败时还会多做一次 `replay_internal_ledger` 和一次 `load_balance`（`:138-148`）后才报错回滚。
25. **素材选择器 `limit`、`size` 与字段结构**：`limit` 确实是“最多可选张数”而非分页大小（默认 `PICKER_DEFAULT_LIMIT = 9`，`domain/src/asset.rs:17`；范围 1..=50，`mode=single` 强制 1，`asset/service.rs:1307-1315`）；分页 `size` 优先级为 **`size` > `page_size` > 默认 24**（`size.or(page_size).unwrap_or(24)`，`asset/service.rs:162` 调用同文件 `normalize_pagination:1841-1856`；`page` 默认 1 且 `page=0` 报 400 校验错，`size` 不在 `1..=100` 也直接报 400 校验错而非静默截断）；`ASSET_VIEW_COLUMNS` 有 18 个 DB 列（`asset/model.rs:143`），`AssetItem` 共 20 个字段（`domain/src/asset.rs:673-699`），`thumbnail_url` 带 `skip_serializing_if = "Option::is_none"` → 默认 **19 个 JSON 键**，`PickerItem` 用 `#[serde(flatten)]` 再加 `selected, selectable, unselectable_reason` 3 个键（`domain/src/asset.rs:752-758`）→ **22 键（无 thumbnail）/ 23 键（有 thumbnail）**；`selected` 是独立的 `PickerSelected`（6 键，`thumbnail_url` 非空时 7 键，`:761-770`），仅在传入非空 `selected_ids` 时非空，并非两个完整大对象数组互相重复。
26. **素材选择器 `thumbnail_url` 的真实触发条件与大小**：`picker` 服务端把 `thumbnail_url` 初始化为 `None`（`asset/service.rs:1395` 经 `to_item`、`selected` 在 `:1411` 显式 `None`），随后 handler `api/src/asset/admin.rs:355-369` 调 `map_json(..., ImageUrlPolicy::map_picker)`（`api/src/image_urls.rs:60-73` → `image_url.rs:844-869`）填充；`thumbnail_active()` 定义为 `cfg.thumbnail_enabled && !direct_prefix.is_empty() && !direct_is_proxy`（`:464-466`，为 true 时 `is_noop()` 必为 false）；`thumbnail_url_checked`（`:512-565`）还要求 `url` 以 `direct_prefix` 开头、去掉前缀后非空且不以 `/` 开头、query 中无 `x-oss-process` 参数、字节 ≤ `OSS_PROCESS_MAX_SOURCE_BYTES = 20MiB`（仅 `items` 传 `Some(bytes)` 检查，`selected` 传 `None` 不查字节）、尺寸不超过像素上限（webp 开：单边 ≤16,383；webp 关：单边 ≤30,000；总像素均 ≤2.5 亿）且生成值与 `url` 不同，才设 `Some(t)`；其值为 **`item.url` + `?x-oss-process=` + process 串**（webp 开时为 `LIST_PROCESS_WEBP = "image/auto-orient,1/resize,m_lfit,w_480,h_480,limit_1/format,webp/quality,Q_80"`，`:39-40`，后缀总长 15+78=93 字符；webp 关时换 `LIST_PROCESS_FALLBACK`），因此开启且命中条件时**每条 `items` 和每条 `selected` 都会各完整复制一遍 URL 并追加后缀**，单条紧凑 JSON 实测净增 **214 字节**（`items` 10 条从 6,221B 增到 8,361B 恰为 +2,140B）；不满足条件或开关关闭时增量为 **0 B**。
27. **素材选择器带宽事实**：前端 `AssetPickerDialog.vue` 加载列表时**已经固定传 `size: 10`**（另有 `const pageSize = 10`），确认时还会再调一次 `picker`（`size: 1`，`AssetPickerDialog.vue:305-314`）；默认 `size=24` 只影响未显式传 `size/page_size` 的裸调用方；实测 `347.6 QPS` 与 `28.72 Mbps` 折算单响应为 `28.72e6 / (347.6 × 8) ≈ 10,330 B`，与未压缩 JSON 字节高度一致，提示需优先确认压测客户端是否发送了 `Accept-Encoding: gzip`（Caddy 已开压缩）以及统计的是线上压缩前还是压缩后字节。
28. **价格排序函数名、库存来源与真实排序键**：前台函数名是 `list_products_mp`（`product/mp.rs:76`，不是 `list_products`）；`use_sellable_price_sort` 还要求 `self.inventory.is_connected()`（`:104-105`，生产 `SqlInventoryGateway::is_connected()` 恒为 `true`）；生产 `AppState` 注入了 `.with_realtime_inventory(inventory_service)`（`shop-api.rs:69-72`），`fetch_stock_on` 调 `available_stock_on` **查同库 PG `inventory_balance`**（`internal.rs:79-99`，不是跨服务调用），每 SKU 可用量取 `(on_hand - locked).max(0)`（无 balance 行视为 0）；排序主键是 `sellable_min.or(product.price_min_cents)`（有 `available > 0` 的 SKU 的最低非 NULL `price_cents`，否则回退 `price_min_cents`），二级键是 **`published_at DESC NULLS LAST`**（`right.published_at.cmp(&left.published_at)`，`None < Some` 在 Rust 比较下等价 `DESC NULLS LAST`），三级键是 `id DESC`，且**主键无论 `price_asc` 还是 `price_desc` 都是 `NULLS LAST`**（`mp.rs:167-183`），与 PG 默认 `ORDER BY price DESC` 的 `NULLS FIRST` 不同。
29. **`price_asc` 慢的主因是全表拉宽列到 Rust 排序**：`price_asc/desc` 分支先执行了 `COUNT`，然后 `SELECT {PRODUCT_COLUMNS}` 把**全部匹配上架商品（含 `detail_html` 富文本、`image_urls`/`image_asset_ids` JSON 列共 28 个字段）全部拉进 Rust 内存**（`mp.rs:108-112`、`product/model.rs:24-53`），再拉全部 SKU 价格和全部 SKU 库存做内存排序（`:121-165`），切出本页后还要再查一次本页 SKU id（`:210-225`）；这比单纯“缺一个 `price_min_cents` 索引”严重得多，必须做 SQL 内排序与延迟回表，而不是只加索引。
30. **权限缓存与 `is_super` 事实**：`SettingsService` 字段只有 `{ pool, phone_key }`（`settings/service.rs:373-376`），**没有 Redis client、没有 Clock、也没有 `#[derive(Clone)]`**（由 `AppState` 中的 `Arc<SettingsService>` 共享，`api/src/state.rs:31`）；`is_super` 存储为 `u.is_super SMALLINT` 且部分唯一索引 `uk_admin_super` 保证全库至多 1 个 `is_super=1`（`20261224180000` 迁移 `:44, 55`），代码中没有 `UPDATE admin_user SET is_super` 的路径（创建后不变）；`role.is_system = 1` 的角色禁止改权限（`settings/service.rs:2208-2219`），修改在途角色权限内容的入口是 `save_role_permissions`（`:2184-2252`，事务内 DELETE 后**逐条 INSERT** `role_permission`），`create_role`（`:1918`）与 `delete_role`（`:2128`）也写 `role_permission`（新 role_id 或不再被引用的 role_id）；改账号 `role_id`（`update_account` `:1378`）与禁用账号（`status`）不在缓存 key 内的 `role_id` 映射中，因为每次请求仍先实时 SELECT `u.role_id` 和 `u.status`。
31. **后台角色权限查询本身开销很轻**：`load_role_permissions`（`settings/service.rs:422-442`）的非超管 SQL 是 `SELECT p.code FROM role_permission rp JOIN permission p ON p.id = rp.permission_id WHERE rp.role_id = $1 AND (p.type <> 'menu' OR p.code = 'platform:read') ORDER BY p.code`，`role_permission` 有主键 `(role_id, permission_id)`（`20261224180000` 迁移 `:35`），只命中几十行、排序量极小，没有实测慢证据——本期**建议不做**权限缓存（详细备查方案见方向 8）。
32. **数据分析缓存范围、`includes_today` 方向与 TTL**：真实 `CACHE_TTL_SECONDS = 300`（`domain/src/analytics.rs:14`），key 是**冒号分隔字符串**而非 JSON 字符串：overview 为 `"anl:overview:{cal_version}:{start}:{end}:{scope.kind}:{cats_csv}:{operator_id}:{compare_enabled}"`（`queries.rs:988-1006`，含 `cal_version` 共 7 个插值），goods / category / distributors / users 分别以 `anl:goods:` / `anl:category:` / `anl:distributors:` / `anl:users:` 为前缀拼接 `cal_version`、有效 `scope` 与分页/筛选参数（`dimensions.rs:365-388, 692-715, 1080-1101, 1495-1514`）；而**代码只在含今天（overview 变量名 `includes_today = start <= today && end >= today`，`queries.rs:987`；维度接口 `includes_today(start, end, today)` 存为 `includes_now`，`dimensions.rs:364` 等）时才生成 `Some(cache_key)` 读写 Redis，纯历史区间 `cache_key = None` 完全不读也不写 Redis**（`queries.rs:988, 1004-1006`、`dimensions.rs:365, 386-387` 等；`meta` 中该 TTL 字段名也叫 `today_cache_seconds`，`dimensions.rs:1447`）；四个接口 `overview` / `goods` / `category` / `distributors`（外加 `users`）**全部都有 Redis 缓存逻辑**。
33. **数据分析防越权顺序与 Redis 客户端行为**：`require_read`（`analytics/mod.rs:223-236`，无 `has_read` 写 denied 日志并返回 403）在最前；随后 `authorize_scope`（`mod.rs:282` 起，内部调 `effective_scope` `:255-279`：超管直接返回 `ScopeFilter::all()` 0 SQL；非超管查 `SELECT data_scope, category_ids FROM analytics_role_scope WHERE role_id = $1`（`:261-267`），**查不到该角色行时也返回 `ScopeFilter::all()`**（`:268-270`），`category_ids` 为 JSON 列按 `Vec<i64>` 解析；`authorize_scope` 再校验请求显式 `scope` 的 `kind` 必须等于 `effective.kind`，否则写 `scope_denied` 日志并 403，`:289-307`）在 `cache_get` **之前**（`queries.rs:973-976` 对比 `:1007-1012`；`dimensions.rs` goods/category/distributors 的 `cache_get` 分别在 `:389, :692` 之后的块、`:1102-1107`）；goods/category 还在 `cache_get` **之前**做 `stock_children_map()` 查询与分类子树/越权范围计算（`dimensions.rs:326-361, 653-689`）；缓存 key 包含 `scope.kind`、`scope.category_ids` CSV、`scope.operator_id.unwrap_or(0)` 等有效范围字段，不同数据范围之间不会串缓存，命中后只把 `cached.freshness.cache.hit = true` 就返回。另发现 `cache.rs` 的 `RedisCache` **每次 GET/SET 都 `TcpStream::connect` 新建一条 TCP 连接**，再视配置发 `AUTH`/`SELECT`/命令（每条命令单独 write/read，`REDIS_TIMEOUT = 400ms`），用完直接 drop TCP（`cache.rs:121` 起 `command_inner`），每次缓存 GET 实际伴随 1~3 次额外 Redis 往返与频繁 TCP 建连/关闭（进程 fd 在 close 后即释放、不占进程 fd 上限，但会在内核留下大量 TIME_WAIT socket 占用临时端口与内存）。
34. **数据分析冷查询慢的真实结构**：代码注释中的服务端与 PG 在同一部署机/容器网络（内网），`480–711ms` 中提到的 `~150ms` 公网 RTT 更可能是**压测客户端到公网域名的单次 HTTP 链路开销**，而非每条 SQL 都有公网 RTT；服务端慢的结构原因是 `compute_day_live`（`queries.rs:49-248`）一次要串行执行约 **17~18 条 SQL**（`fill_day_breakdown` 还额外算 overview 不用的 `distributors` 分销汇总 SQL，且这些查询都用 `&self.pool` 各自取还池连接），非 `All` 数据范围时还在 `queries.rs:951-961`（overview）和 `dimensions.rs:538-549, 888-899, 1253-1260`（goods/category/distributors）按天 `while` 循环串行调用 `compute_day_live`，每天两次 `stock_total_at`（`queries.rs:543-570`）又对 `inventory_ledger` 做 `DISTINCT ON (sku_id) ... ORDER BY sku_id, id DESC` 过滤 `created_at < $1`，且无并发回源合并——一旦 TTL 到期或纯历史区间请求并发上来，N 个请求各自回源相互争抢 2 核 PG。
35. **`first_paid` 索引列序与等价优化空间**：`orders` 已有 `idx_orders_paid_at(paid_at) WHERE paid_at IS NOT NULL` 与 `idx_orders_paid_user(paid_at, user_id) WHERE paid_at IS NOT NULL`（`20261225220000` 迁移 `:171-172`，且被 `api/tests/analytics_tests.rs:5393-5394` 断言存在，**不能删**），但 `(paid_at, user_id)` 的 `user_id` 在第二列，不利于按用户查各自首购时间；`queries.rs:182-198` 同一条 SQL 里 `day_users` 和 `day_orders` 对同一时间段扫了两遍 `orders`，`first_paid` 还对每个用户全部历史订单（`paid_at < $2` 无下界）算 `(paid_at AT TIME ZONE 'Asia/Shanghai')::date` 再 `GROUP BY`，可等价改为一次物化 `day_orders` + `LATERAL ... ORDER BY o.paid_at ASC LIMIT 1` 并新增 `(user_id, paid_at)` 部分索引（详见方向 8）。

---

## 二、逐项方案详情

> **通用迁移规范说明（适用于下文所有迁移草稿）**
> 1. 按 `migrations/README.md:6-13` 规则：文件名为 `<UTC 时间戳 YYYYMMDDHHMMSS>_<snake_case>.up.sql` / `.down.sql`，成对提交，时间戳唯一且递增（必须 > 现有最大版本 `20261229100000`），每个迁移只做一件事，已合入 main 的迁移不改，由独立迁移账号通过 `MIGRATION_DATABASE_URL` + `cargo run --bin migrate` 执行。
> 2. 下文草稿中的时间戳（从 `20261229120000` 起）为**拟定占位**，正式落地时按当时 UTC 递增时间重命名，并同步补充 `migrations/README.md` 清单（以及是否补登漏掉的 7 个历史迁移见负责人确认）。
> 3. 所有 `CREATE INDEX CONCURRENTLY` / `DROP INDEX CONCURRENTLY` 草稿都遵循：**第 1 字节起为 `-- no-transaction`，每个文件只有 1 条 DDL 语句**（空行与注释不增加语句数，但保持整洁只保留单条语句）。因此一个索引的一对 up/down 文件**单独占用一个时间戳版本**，不合并到同一个文件。
> 4. `no_tx` 非原子回退纪律：执行前备份 `_sqlx_migrations` 状态认知；若迁移失败，先用只读 SQL 查 `pg_index.indisvalid` / `pg_indexes`，对残留的无效索引执行 `DROP INDEX CONCURRENTLY IF EXISTS <index_name>`（**不能用 `IF NOT EXISTS` 直接重试跳过无效索引**），清理后再用迁移工具重跑；`.down.sql` 在非事务模式下同样只能回滚已存在的对象，回滚脚本统一使用 `IF EXISTS` / `IF NOT EXISTS` 防二次执行报错。
> 5. **分批“先加不删”降低回滚成本**：新索引迁移 up 只建新索引、down 只 `DROP INDEX CONCURRENTLY IF EXISTS` 新索引，**不动旧索引**（既有查询和回滚到旧代码都不受影响）；确认新索引在线上稳定接管计划且旧索引确属冗余后，再单独立项/单批审批“删除冗余旧索引”的独立 CONCURRENTLY 迁移对。

### 方向 1 订单列表去 N+1（P0，前台 + 后台）

#### 【代码现状事实】
- 前台：`OrderService::mp_list_orders`（`crates/infra/src/order/service.rs:988-1028`）。
  - `normalize_page(query.page, query.page_size, 20)`（定义在 `service.rs:1417-1425`）：`page` 为 `Option<u32>` 默认 1 且 `.max(1)`，`page_size` 为 `Option<u32>` 默认 20 且 `.clamp(1, 100)`，返回 `(u32, u32)`。
  - 先 `COUNT(*)`（`:996-1003`），再 `SELECT {ORDER_COLUMNS} FROM orders WHERE user_id = $1 AND ($2::text IS NULL OR status = $2) ORDER BY id DESC LIMIT $3 OFFSET $4`（`:1004-1015`），共用一个 `conn`。
  - `normalize_order_status_filter`（`domain/src/order/validation.rs:466`）：空串或 `"all"`（忽略大小写）→ `None`。
  - 循环 `rows` 调 `build_order_list_item(&mut *conn, row, false).await?`（`:1017-1019`）；`has_more = (page as i64 * page_size as i64) < total`（`:1020`），返回的 `page` / `page_size` 保持 `u32` 原值（`service.rs:1021-1027`）。
- 后台：`OrderService::admin_list_orders`（`crates/infra/src/order/admin.rs:35-127`）。
  - 参数预处理在 `:38-73`：`order_no`（trim，`to_string`）、`keyword`（trim + `escape_like`，SQL 里拼 `'%' || $2 || '%' ESCAPE '\'`）、`phone`（trim）、`receiver`（trim + `escape_like`）、`status`（trim 非空且非 `"all"`）、`from/to`（`parse_time_bound`）。
  - `condition`（`admin.rs:75-84`）固定含 `LEFT JOIN order_address addr ON addr.order_id = o.id`，全部过滤写成 `($n::type IS NULL OR ...)`。
  - `SELECT COUNT(*) {condition}`（`:85-95`）+ `SELECT o.id, ...（28列） {condition} ORDER BY o.id DESC LIMIT $8 OFFSET $9`（`:96-115`），循环在 `:117-120` 调 `build_order_list_item(..., true)`。
- `build_order_list_item`（`service.rs:1042-1116`）每单执行：
  1. `load_order_items`（`service.rs:369-382`）：`SELECT id, order_id, spu_id, sku_id, product_name, sku_code, sku_spec, image_url, unit_price, qty, item_amount, paid_amount, refunded_qty, refunded_amount, created_at FROM order_item WHERE order_id = $1 ORDER BY id ASC` → `into_brief()` + `total_qty = sum(qty)`，`item_count = items.len() as i32`。
  2. `order_address WHERE order_id = $1` `fetch_optional`（`:1050-1058`）→ `into_view(admin)`。
  3. `shipment WHERE order_id = $1` `fetch_optional`（`:1059-1068`）→ `into_view`。
  4. `SELECT EXISTS(SELECT 1 FROM after_sale WHERE order_id = $1)`（`:1070-1074`）→ `has_after_sale`。
  5. `admin == true` 时 `load_user_brief`（`service.rs:384-395`，`SELECT id, user_no, nickname, phone_masked FROM "user" WHERE id = $1` `fetch_optional`）→ `user: Option<UserBriefView>`。
- 唯一约束与索引（权威 `migrations/20261225150000_create_order_module.up.sql`）：
  - `order_address.order_id` 为 `PRIMARY KEY`（`:137`），`shipment` 有 `uk_shipment_order UNIQUE (order_id)`（`:256`）→ 每个 `order_id` 在两张表中**至多一行**。
  - `after_sale` 允许多条历史记录（只有进行中部分唯一 `uk_after_sale_active`），有 `idx_after_sale_order(order_id, id DESC)`（`:209`）。
  - `order_item` 有 `idx_order_item_order(order_id)`（`:134`）和 `uk_order_item_order_sku(order_id, sku_id)`（`:123`）。
  - `orders` 现有索引：PK `orders_pkey(id)`、唯一约束 `uk_orders_no(order_no)` / `uk_orders_create_idem(create_idempotency_key)`、`idx_orders_user_status(user_id, status, id DESC)`（`:102`）、`idx_orders_created(created_at DESC, id DESC)`（`:103`）、两个状态部分索引（`:104-105`）。

#### 【具体修改方案】
改动全部集中在 `crates/infra/src/order/service.rs`、`crates/infra/src/order/admin.rs`（不改 handler 与响应类型）：

1. **抽出无 DB 的纯函数组装列表项**：新增 `fn assemble_order_list_item(order: OrderRow, item_rows: Vec<OrderItemRow>, address: Option<OrderAddressRow>, shipment: Option<ShipmentRow>, has_after_sale: bool, user: Option<UserBriefRow>, admin: bool) -> OrderListItem`，字段构造逻辑（`item_count`、`total_qty`、`into_brief`、时间字段 `pay_expires_at` / `after_sale_deadline` 的条件）逐行搬运原 `service.rs:1082-1115`，保持 `admin` 决定是否调用 `address.into_view(admin)`（对批量已查出的 `OrderAddressRow` 在组装时调用 `.map(|r| r.into_view(admin))`，与逐单行为一致）。保留 `build_order_list_item` 仅委托该纯函数，或直接由批量逻辑替代列表循环（详情页不调它，`build_order_list_item` 全仓仅 `mp_list_orders` 和 `admin_list_orders` 两处调用，可直接重构掉循环内的单条查询）。
2. **在 `mp_list_orders` 中批量预取并分组（复用同一个 `conn`）**：
   - 保留 `COUNT` 和分页 `SELECT`（分页 `SELECT` 的 status 条件改为 QueryBuilder 动态拼接，见下）。
   - 取 `let order_ids: Vec<i64> = rows.iter().map(|r| r.id).collect();`。若 `rows.is_empty()`，直接按原类型返回 `OrderListResponse { items: vec![], total, page, page_size, has_more: (page as i64 * page_size as i64) < total }`（`page` / `page_size` 为 `u32`），跳过后续全部子查询。
   - 非空时顺序执行 **4 条批量 SQL**（都在同一个 `conn` 上，不占额外线程/池连接）：
     - items：`WHERE order_id = ANY($1)`，按 `order_id` 分进 `HashMap<i64, Vec<OrderItemRow>>`，组内按 `r.id` 升序排序（或 SQL `ORDER BY order_id ASC, id ASC`）。
     - address：`WHERE order_id = ANY($1)`，收进 `HashMap<i64, OrderAddressRow>`（PK 保证唯一，不会互相覆盖）。由于这里用 `fetch_all` 取所有匹配行再组 map，若极端假设未来有人去掉 PK 约束出现多行，也不会串到别的订单；当前有 PK 严格 1:1。
     - shipment：同理 `WHERE order_id = ANY($1)` 收 `HashMap<i64, ShipmentRow>`（`uk_shipment_order` 保证唯一）。
     - after_sale：`SELECT DISTINCT order_id FROM after_sale WHERE order_id = ANY($1)` → 收集 `HashSet<i64>`，`has_after_sale = set.contains(&order.id)`（与原 `EXISTS` 100% 等价，且只传 order_id 列回 Rust）。
   - 按**原 `rows` 向量顺序**遍历组装 `OrderListItem`（保持 `ORDER BY id DESC` 的分页输出顺序与 `has_more` 公式完全不变）。
3. **在 `admin_list_orders` 中做同样的 4 条批量预取 + 1 条批量用户查询**：
   - `order_address`、`shipment`、items、`after_sale` 与前台共用抽取出的私有批量辅助函数（如 `load_order_list_children_batch(conn, &order_ids) -> Result<OrderListChildrenBatch, AppError>`，返回 4 个分组容器，两个入口复用，避免复制两份 SQL 导致日后漂移）。
   - 用户批量查询：`admin` 时对 `rows` 的 `user_id` 用 `HashSet` 去重得到 `user_ids: Vec<i64>`，执行 `SELECT id, user_no, nickname, phone_masked FROM "user" WHERE id = ANY($1)` → `HashMap<i64, UserBriefRow>`；同一页同一买家下了 5 单也只查 1 次、查 1 个用户行。原 `load_user_brief` 查不到时返回 `None` 导致 `user` 键不输出，批量用 `user_map.get(&order.user_id).cloned()` 同样得到 `None`，完全一致。
4. **`$2::text IS NULL OR status = $2` 改 QueryBuilder 按需拼接（C 端与后台都做）**：
   - C 端：
     ```rust
     let mut qb = sqlx::QueryBuilder::<sqlx::Postgres>::new("SELECT ");
     qb.push(ORDER_COLUMNS).push(" FROM orders WHERE user_id = ");
     qb.push_bind(user_id);
     if let Some(status) = &status {
         qb.push(" AND status = ").push_bind(status.clone());
     }
     qb.push(" ORDER BY id DESC LIMIT ").push_bind(page_size as i64)
         .push(" OFFSET ").push_bind(offset);
     let rows = qb.build_query_as::<OrderRow>().fetch_all(&mut *conn).await.map_err(Self::db_error)?;
     ```
     COUNT 使用同一个闭包/辅助函数构造 `WHERE` 部分（不拼 `ORDER BY / LIMIT / OFFSET`），避免 COUNT 与 SELECT 条件漂移。
   - 后台：用 `QueryBuilder<Postgres>` 构造 `from_where`（`"FROM orders o "` 起始）与查询：
     - 只有当 `keyword.is_some() || phone.is_some() || receiver.is_some()` 时才拼接 `LEFT JOIN order_address addr ON addr.order_id = o.id`（这三个为 None 时，`order_no/from/to/status` 条件均不引用 `addr`）。
     - 各非空参数分别 `if let Some(...)` 拼 `AND o.order_no = <bind>`、`AND (o.order_no ILIKE '%' || <bind> || '%' ESCAPE '\' OR addr.phone ILIKE '%' || <bind> || '%' ESCAPE '\' OR addr.receiver ILIKE '%' || <bind> || '%' ESCAPE '\')`（外层 OR 括号必须有）、`AND addr.phone = <bind>`、`AND addr.receiver ILIKE '%' || <bind> || '%' ESCAPE '\'`、`AND o.status = <bind>`、`AND o.created_at >= <bind>`、`AND o.created_at <= <bind>`。注意绑定字符串类型保持 `String`（`push_bind(val.clone())` 或 `push_bind(val.as_str())` 对 Postgres text 都是 TEXT，`addr.phone = $n` 列是 varchar/text 均兼容）。
     - 后台默认 `ORDER BY o.id DESC` 在无任何过滤时直接走 `orders_pkey` 倒扫 + Limit 20，很快；`status` 单条件过滤若线上数据量大，可经第五节的 `EXPLAIN (COSTS OFF)` 确认是否值得后续补 `(status, id DESC)`，**本方向不默认强加**以减少下单写放大的索引数（把是否加 `(status, id DESC)` 放进第五节验证项，非必选）。

#### 【SQL 与索引设计（含拟定迁移 up/down 草稿，只写在正文，不写入仓库）】

批量查询 SQL（在 Rust 中用 `sqlx::query_as` + `.bind(&order_ids)`，`Vec<i64>` 对应 Postgres `bigint[]`）：

```sql
-- 1. 批量订单明细（每个订单内 id ASC）
SELECT id, order_id, spu_id, sku_id, product_name, sku_code, sku_spec, image_url,
       unit_price, qty, item_amount, paid_amount, refunded_qty, refunded_amount, created_at
FROM order_item
WHERE order_id = ANY($1)
ORDER BY order_id ASC, id ASC;

-- 2. 批量地址快照（PK order_id 保证唯一）
SELECT order_id, receiver, phone, province, city, district, detail, created_at
FROM order_address
WHERE order_id = ANY($1);

-- 3. 批量物流（uk_shipment_order 保证唯一）
SELECT id, order_id, company, tracking_no, original_tracking_no, tracking_change_count,
       shipped_by, shipped_at, updated_at
FROM shipment
WHERE order_id = ANY($1);

-- 4. 批量售后存在性集合
SELECT DISTINCT order_id
FROM after_sale
WHERE order_id = ANY($1);

-- 5. 仅后台：批量买家摘要（先对 user_ids 去重）
SELECT id, user_no, nickname, phone_masked
FROM "user"
WHERE id = ANY($1);
```

**需要新增的索引**：`orders (user_id, id DESC)`（B-tree 默认支持反向/正向扫描，写 `id DESC` 明确排序意图）。
- 为什么补 `(user_id, id DESC)` 而不改 `(user_id, status, id DESC)`：C 端默认不带 `status` 时需要 `(user_id)` 等值后按 `id DESC` 有序扫描 `LIMIT 20`，`(user_id, id DESC)` 直接满足；带 `status` 时原 `idx_orders_user_status(user_id, status, id DESC)` 更优（`status` 等值后仍按 `id DESC` 有序且可做 COUNT），所以两个索引并存，不互相替代。
- 索引写入成本：只在 `orders` 上新插入行时多写一条约 16~24 字节的索引项（窄两列 bigint），对 139 单/s 量级写放大小于一次 UPDATE；该部分已在下单写放大预算内权衡。

拟定迁移文件名（每个文件只含 1 条 DDL，共 1 对文件）：

`migrations/20261229120000_perf_orders_user_id_index.up.sql`
```sql
-- no-transaction
CREATE INDEX CONCURRENTLY idx_orders_user_id_desc ON orders (user_id, id DESC);
```

`migrations/20261229120000_perf_orders_user_id_index.down.sql`
```sql
-- no-transaction
DROP INDEX CONCURRENTLY IF EXISTS idx_orders_user_id_desc;
```

> 不删除 `idx_orders_user_status`、`idx_orders_created` 或任何旧索引。若后续要加后台 `orders(status, id DESC)`，也应另起一个独立时间戳的 CONCURRENTLY 单语句迁移对，依据第五节的计划检查决定是否做。

#### 【等价性与风险论证】
- **页顺序与分页元数据**：分页主查询仍按 `ORDER BY o.id DESC` 决定顺序和 `LIMIT/OFFSET`，批量结果只按 `order_id` 归集后再按原 `rows` 顺序组装，**主列表顺序、页边界、offset、`total`、`has_more` 完全不变**（消除了逐单串行查询之间其他事务并发改单导致子查询看到不同时间点的轻微不一致，方向上是更一致，不改变单次快照语义——两者都不是可重复读事务）。
- **`order_item` 排序等价**：原查询 `WHERE order_id = $1 ORDER BY id ASC` 对每个订单只返回该订单明细且按 `id` 升序；批量查询 `ORDER BY order_id ASC, id ASC` 使每个 `order_id` 分组的明细自然按 `id ASC` 排列（再对组内做一次 `sort_by_key(|r| r.id)` 双保险亦幂等无害），`into_brief()`、`item_count`、`total_qty` 完全对应。
- **`order_address` / `shipment` 不串行不丢序**：二者分别受 PK 与 UNIQUE 约束保证每个 `order_id` 至多一行；按 `order_id` 作为 HashMap key 分发回各自的 `order.id` 绝不会把 A 订单的地址挂到 B 订单上。原 `fetch_optional` 在“至多一行”约束下等价于“存在则取该行，不存在则 None”。若防御性考虑未来约束被误删，批量 SQL 也可保持按 `order_id` 分组取第一条，但有 PK 前提即严格等价。
- **`has_after_sale` 与 `user` 语义**：`DISTINCT order_id` 集合与 `EXISTS` 一一对应，保留“任意状态售后都算 true”的原语义；`user_map.get(&uid).cloned()` 与原 `fetch_optional` 一样：存在给 `Some(into_view)`、不存在（例如历史孤立 `user_id`）给 `None`（不输出 `user` 键），同一页相同 `user_id` 结果一致（原逐单查在同一无事务连接下并发改昵称也可能看到不同值，批量后单页内同一用户昵称一致，属更合理行为，需知悉但非负面偏差）。
- **QueryBuilder 条件真值表等价**：对 `status` 条件，原式 `($2 IS NULL OR status = $2)` 在 `status_param = None` 时恒 true（即不限制 status），在 `Some(s)` 时等价于 `status = s`；QueryBuilder 恰好在 `None` 时不拼条件、`Some(s)` 时拼 `AND status = <bind>`，所有分支等价。后台 `$1~$7` 同理；后台 `$2` 的 3 个 OR 保持外层括号 `( ... OR ... OR ... )` 包裹，且省略 `LEFT JOIN order_address` 的前提严格是 `keyword/phone/receiver` 三个引用 `addr` 的条件全为 None。
- **单测友好拆分**：把“分组 + 组装”做成不依赖 `PgPool` 的纯函数（输入 `Vec<OrderRow>`、子表行 vec 列表等），单测无需起数据库即可覆盖所有排列与边界。

#### 【接口契约与可观察行为变化：无 / 有（具体说明）】
**无**（默认方案不改任何响应字段名、字段类型、省略规则、错误码、HTTP 状态码或分页默认值）。唯一可观察的外因变化是：
- 响应延迟显著下降、吞吐提高；极端并发下同一页同一买家多笔订单的 `user.nickname` 取自同一时刻批量查询（比逐条查询更一致）。
- 若另行提出“精简地址/快照字段”只能作为**需负责人单独拍板的可选契约变化**，本方案**不实施**，此处仅列作备选信息：例如 C 端地址已有 `phone_masked` 时是否仍需要同时返回 `phone`、或列表页是否需要完整 `receiver/detail`（需前端确认列表展示字段后才可动，本方案不依赖它获得收益）。

#### 【风险等级】
**低**。无 DB schema 破坏性变更（只新增 CONCURRENTLY 窄索引），不改写接口 SQL 主过滤业务含义，纯读路径批量化，回滚代码即可（索引保留无害）。

#### 【本地单元测试方案】
不依赖数据库（不启动 PG），全部放在 `crates/infra/src/order/service.rs` 与 `crates/infra/src/order/admin.rs` 的 `#[cfg(test)]` 模块（或既有 `order` 内单测模块）：
1. **纯组装函数与旧逻辑基准对拍**：构造测试用 `OrderRow`（覆盖 `pending_pay` / `paid` / `shipped` / `completed` / `refunded` / `cancelled` / `closed` 各状态，`completed_at` 有/无，`pay_expires_at` 计算），分别构造 0/1/多 `OrderItemRow`（含乱序输入 id）、有/无 `OrderAddressRow`、有/无 `ShipmentRow`、`has_after_sale` true/false、`UserBriefRow` Some/None 及 `admin` true/false 的全组合（用枚举笛卡尔积循环），断言：
   - `items` 顺序为 `id ASC`、`item_count == items.len()`、`total_qty` 正确（含 0 项时 `item_count=0, total_qty=0`）；
   - `admin=true` 时 `address.phone` 与 `phone_masked` 相等（掩码），`admin=false` 时 `address.phone` 为明文；
   - `user` 为 None 时序列化 JSON 不含 `"user"` 键，`address` / `shipment` / `expires_at` / `after_sale_deadline` 为 None 时不含对应键，而 `paid_at` 等 5 个非 skip 字段输出 `null`（用 `serde_json::Value` 断言键存在性与值）。
2. **批量分组映射测试**：构造 20 个订单 id（含乱序主查询结果，模拟 `ORDER BY id DESC` 非连续 id）、部分订单无地址/无物流/无明细/有 2 条售后记录、2 个订单属于同一 `user_id` 且一个订单的 `user_id` 不在 user_map 中，调用抽取的分组组装函数，断言：输出长度和顺序与输入主列表顺序完全一致、无串单、`user` 重复引用正确、缺失 user 为 `None`。
3. **QueryBuilder SQL 与绑定参数断言（不连库）**：用 `qb.sql()` 和 `qb.sqlx_query()` 检查生成的 SQL 字符串：
   - `status=None` 时 SQL 不包含 `"status ="`，参数个数正确；
   - `status=Some("paid")` 时包含 `"AND status = "`；
   - 后台 `keyword/phone/receiver` 全 None 时 SQL 不包含 `"LEFT JOIN order_address"`，任一 Some 时包含该 JOIN，且 `$` 占位符连续无跳号，OR 条件有外层括号（用括号计数验证括号配对）。

#### 【预计改动文件列表】
- `crates/infra/src/order/service.rs`（批量子查询辅助、`assemble_order_list_item`、`mp_list_orders` 批量化与 QueryBuilder）
- `crates/infra/src/order/admin.rs`（`admin_list_orders` 批量化、按需 `LEFT JOIN` 与 QueryBuilder）
- 新增迁移（正文草稿，实施时创建）：
  - `migrations/20261229120000_perf_orders_user_id_index.up.sql`
  - `migrations/20261229120000_perf_orders_user_id_index.down.sql`
- `migrations/README.md`（实施时按规范补登新增迁移）

---

### 方向 2A 操作日志慢 SQL（P0）

#### 【代码现状事实】
- `SettingsService::list_logs`：`crates/infra/src/settings/service.rs:2268-2386`。
  - `cutoff = now - Duration::days(LOG_RETENTION_DAYS)`（365 天，`domain/src/settings.rs:14`）；`requested_from = query.from`；`requested_to = query.to`；`effective_from = requested_from.unwrap_or(now - Duration::days(7)).max(cutoff)`；`effective_to = requested_to.unwrap_or(now)`（`:2273-2285`）。
  - `retention_notice = requested_from.is_some_and(|v| v < cutoff) || requested_to.is_some_and(|v| v < cutoff)`（`:2279-2280`）。
  - `actor_id = query.actor_id.or_else(|| actor_text.parse::<i64>().ok())`（`:2281`）；`actor_like` 仅在 `actor_id.is_none()` 且 `actor_text` 非空时为 `Some(format!("%{}%", escape_like(text)))`（`:2301-2305`）；`result_filter` 把 `"true"`/`"1"`/`"success"`/`"成功"` 等映射为 `Some(1)`，失败类映射为 `Some(0)`，其他非空字符串为 `Some(1)` 或 None（精确逻辑见 `:2307-2315`，实施时原样保留该 Rust 表达式）。
  - 静态 WHERE（`:2317-2323`）：`created_at >= $1 AND created_at <= $2 AND created_at >= $3 AND ($4::bigint IS NULL OR actor_id = $4) AND ($5::text IS NULL OR actor_name ILIKE $5 ESCAPE '\' OR actor_role ILIKE $5 ESCAPE '\') AND ($6::text IS NULL OR module = $6) AND ($7::text IS NULL OR action = $7) AND ($8::smallint IS NULL OR result = $8)`，括号拼接后再在 Rust 里对 `where_clause` 加了外层括号（`:2324`），分别用 `&self.pool` 执行 COUNT 与分页 SELECT（不是同一事务快照）。
  - 分页 SELECT 列表包含 `before_json, after_json, request_id, user_agent`（`:2337-2342`），映射成 13 键的 `OperationLogItem`（`:2362-2376`）时这 4 个字段全丢弃；响应 `OperationLogListResponse` 只有 `{ items, total, page, page_size, retention_notice }`（**没有 `has_more`**），`page` 默认 1、`page_size` 默认 20、上限 100（`normalize_pagination`）。
- 表结构与索引（`migrations/20261224180000_create_settings_module.up.sql:90-111`）：
  - 列：`id BIGSERIAL PRIMARY KEY`（索引 `operation_log_pkey`）、`actor_id BIGINT`、`actor_name VARCHAR(64)`、`actor_role VARCHAR(64)`、`module VARCHAR(32)`、`action VARCHAR(64)`、`object_type VARCHAR(32)`、`object_id VARCHAR(64)`、`object_label VARCHAR(128)`、`result SMALLINT NOT NULL`、`error_code VARCHAR(64)`、`before_json JSONB`、`after_json JSONB`、`ip INET`、`request_id VARCHAR(64)`、`user_agent VARCHAR(255)`、`created_at TIMESTAMPTZ NOT NULL DEFAULT now()`。
  - 索引：仅 `operation_log_pkey(id)`、`idx_log_created(created_at DESC)`、`idx_log_actor(actor_id, created_at DESC)`、`idx_log_module(module, created_at DESC)`。
  - 触发器拒绝 UPDATE / DELETE / TRUNCATE → **表只追加、永不清理**，`1 年` 只是查询窗口。
  - 源码中查询 `operation_log` 的只有 `list_logs` 和 `get_log(WHERE id = $1)`（`service.rs:2394`），其余全仓 `FROM operation_log` 均出现在测试断言里（测试主要按 `module` / `action` / `actor_id` 过滤，因此 `idx_log_module`、`idx_log_actor` 建议保留）。

#### 【具体修改方案】
1. **列表 SELECT 去掉 4 个被丢弃的字段（第一批必做，零契约收益）**：
   - 新建轻量 `LogListRow`（定义于 `settings/service.rs:176-194` 的 `LogRow` 去掉 `before_json, after_json, request_id, user_agent` 四字段后的其余 13 个字段，类型与可空性完全沿用原字段：`id: i64, actor_id: Option<i64>, actor_name: String, actor_role: String, module: String, action: String, object_type: String, object_id: Option<String>, object_label: Option<String>, result: i16, error_code: Option<String>, ip: Option<String>, created_at: DateTime<Utc>`），保留 `LogRow` 给 `get_log` 使用。
   - 列表 SELECT 列改为：`id, actor_id, actor_name, actor_role, module, action, object_type, object_id, object_label, result, error_code, host(ip) AS ip, created_at`（与原 SELECT 里用到的表达式完全一致，只删 `before_json, after_json, request_id, user_agent`）。这样 `ORDER BY`、索引扫描不再携带 before/after 的大 JSONB 宽值与 UA 字符串，PG→API 传输字节与 Rust 堆分配大降，TOAST 宽列无需随行解压/拷贝。
2. **QueryBuilder 按需拼接全部非 NULL 条件（去掉重复 `cutoff` 与所有 `$n IS NULL OR`）**：
   - 时间条件只写 `created_at >= effective_from AND created_at <= effective_to`（去掉原来的 `created_at >= cutoff`）：
     - 因为 `effective_from = requested_from.unwrap_or(now - 7d).max(cutoff)` **恒 ≥ cutoff**，所以 `created_at >= effective_from` 已蕴含 `created_at >= cutoff`；即使 `requested_to < cutoff`（此时 `effective_from ≥ cutoff > effective_to` 区间为空），原 SQL 与改后 SQL 一样返回 0 行和 `total = 0`。`retention_notice` 原逻辑不动。
   - 构造一个私有辅助 `fn build_log_filter<'a>(qb: &mut sqlx::QueryBuilder<'a, sqlx::Postgres>, f: &LogFilterParams<'a>)`（或闭包/函数生成 `QueryBuilder`），被 COUNT 和 SELECT 共用：
     ```rust
     // 伪代码（Rust 源码中反斜杠转义与 service.rs:2319 写法一致）
     qb.push(" WHERE created_at >= ").push_bind(effective_from)
         .push(" AND created_at <= ").push_bind(effective_to);
     if let Some(actor_id) = actor_id {
         qb.push(" AND actor_id = ").push_bind(actor_id);
     }
     if let Some(like) = actor_like {
         // 括号包裹 OR，防止与外层 AND 结合错误
         qb.push(" AND (actor_name ILIKE ").push_bind(like.clone())
             .push(" ESCAPE '\\' OR actor_role ILIKE ").push_bind(like.clone())
             .push(" ESCAPE '\\')");
     }
     if let Some(module) = module {
         qb.push(" AND module = ").push_bind(module.clone());
     }
     if let Some(action) = action {
         qb.push(" AND action = ").push_bind(action.clone());
     }
     if let Some(result) = result_filter {
         qb.push(" AND result = ").push_bind(result); // i16 -> smallint
     }
     ```
     对照“写出改造前后所有参数组合完全等价的 QueryBuilder 条件”要求，给出逻辑真值表（任意组合，不管代码当前是否会让 `actor_id` 与 `actor_like` 同时存在）：
     - 原 SQL 的 AND 连接关系 = `P_time AND P_actor_id AND P_actor_like AND P_module AND P_action AND P_result`。
     - 改造后 `P_time' = (created_at >= effective_from) AND (created_at <= effective_to)`，由于 `effective_from ≥ cutoff`，`P_time ⟺ P_time'`。
     - 其余各 `P_*` 各自独立拼接：当参数为 None 时该项在 AND 中相当于 true（省略），非 None 时为括号内谓词。因此 `P_actor_id AND P_actor_like` 在两个都非 NULL 时也是严格的 `(actor_id = $a) AND ((actor_name ILIKE $b ESCAPE '\') OR (actor_role ILIKE $b ESCAPE '\'))` —— **AND 与 OR 优先级及括号位置与原 SQL 完全等价**。
   - 分页 SELECT 末尾：`qb.push(" ORDER BY created_at DESC, id DESC LIMIT ").push_bind(page_size).push(" OFFSET ").push_bind(offset)`。
   - 执行时 COUNT 和 SELECT 仍各用一次 `&self.pool`（与原来一致，不引入事务/长连接占用；如需减少一次池获取也可 acquire 一个 `conn` 顺序跑两条查询，二选一即可，建议 acquire 一个 `conn` 顺序执行 COUNT + page，与 `list_ledger` 一致，减少池竞争）。
3. **COUNT 两个选项（给推荐）**：
   - **选项 A（推荐第一批默认落地）**：保持实时 `SELECT COUNT(*) {where}`，仅依靠动态 SQL（消除 NULL OR 参数使优化器能用上具体过滤索引）+ 新索引 + 列表瘦身 + 去掉宽列读取。优点：`total` 实时准确、无内存状态、无跨请求一致性问题；108k 行/51MB 量级下 `ORDER BY` 与宽列才是 P95 1.6~4.2s 的主因，`COUNT` 走窄索引扫描在去掉 Sort/宽列后通常能降到几十毫秒级以内（**需线上 `EXPLAIN` 与压测验证**）。若纯默认无过滤 1 年 cutoff 下 `COUNT(*)` 本身仍实测占大头（例如 `operation_log` 随时间涨到几百万/上千万行），再启用选项 B。
   - **选项 B（备选，需负责人拍板 D2）**：相同过滤条件的 `COUNT(*)` 加 **10 秒进程内缓存**：
     - **存储与容量上限**：不引入新 crate（`Cargo.toml` 无 `moka`，`redis` 也非 workspace 直接依赖），在 `SettingsService` 增加 `log_count_cache: Arc<std::sync::Mutex<HashMap<LogCountKey, (std::time::Instant, i64)>>>` 字段（在 `new` 与 `new_with_phone_key` 两个构造函数中初始化为 `Arc::new(Mutex::new(HashMap::new()))`；`AppState` 共享同一个 `Arc<SettingsService>`，所有请求共享该 map；锁内只做同步查找/插入/清理，**绝不跨 `.await` 持 `std::sync::Mutex`**）。
     - **内存上限硬约束**：`const LOG_COUNT_CACHE_MAX_ENTRIES: usize = 512;`；写入新 key 前若 `map.len() >= 512`，先删除所有 `elapsed() >= 10s` 的过期项；若清理后仍 `>= 512`，直接**不缓存本条结果**（直接返回刚查到的实时 total，不驱逐他人、也不用随机淘汰复杂逻辑），保证内存严格有界（512 条 × 每条 key+value 约 200B ≈ **< 200KB 上限**）。
     - **key 设计（关键坑）**：`effective_from` 和 `effective_to` 在请求未传 `from/to` 时是由 `now` 算出来的——如果把每次微秒都不同的 `effective_from/effective_to` 或 `cutoff` 直接塞进 key，**10 秒内两个请求 key 也不同，命中率是 0%**！因此 key 必须基于**原始查询输入**（且不含 page/page_size，因为 COUNT 与分页无关）：
       `LogCountKey = (query.actor_id, actor_text规范化后的原始字符串（不是加了%%的也可直接用未加时间的actor_like原文）, query.module.clone(), query.action.clone(), query.result.clone(), query.from, query.to, 当前分钟桶或秒桶? —— 不要用时间桶！直接用原始输入元组即可：同参数请求即使 now 变了也命中同一缓存条目！)`。
       正确 key = `(query.actor_id, trimmed_actor_text, module_trimmed, action_trimmed, result_str_normalized, requested_from, requested_to)`（均来自请求解析后的规范化字段，不带 `now` 派生值），其中 `requested_from` / `requested_to` 为 `Option<DateTime<Utc>>` 本身（用户显式传了就固定不变；用户没传就是 `None`），同一个 key 在 10 秒内始终映射同一组参数，**查询时仍用当前 `now` 重新计算 `effective_from`/`effective_to` 去查 SQL 或只查一次存 10s**：注意为了口径一致，缓存条目里应同时存 `(total, 写入时用的 effective_from, effective_to)` 吗？不需要存时间——因为 `requested_from` 固定、`cutoff` 365 天只随 `now` 极慢移动（10 秒内移动 10 秒，只影响恰在 cutoff 边界的几行日志，`to = None` 时 `effective_to = now` 意味着新插入的日志落在 `(cached_to, now]` 内不计入旧 `total`，这正是“total 最多滞后 10 秒”的自然语义！）。当用户显式传了固定 `from/to` 时，SQL 时间边界 10 秒内也不变，一致性更强。统一按“缓存条目 TTL 10 秒内返回缓存的 `total`（用 `Instant` 计时，不受系统时钟跳变影响）”实现即可。
     - **无缓存时的回源并发**：后台日志接口并发通常不高（压测 20~60 VU），可选加一个非常轻量的“同 key 合并”或直接允许过期瞬间并发各查一次（512 key 有界 map 不做跨 await 锁）。若要避免 20 VU 同时 miss 打 DB，可简单在 map value 里放状态枚举 `Loading / Ready(Instant, i64)` + `tokio::sync::Notify`（需启用 tokio `sync`，见方向 8 说明），但为最小改动**不推荐复杂化**：日志 COUNT 加缓存本身只是兜底选项，直接简单查库即可。
     - **影响说明**：`total` 最多滞后 **10 秒**；由于本接口**没有 `has_more` 字段**，外部响应没有 `has_more` 字段变化，影响仅体现在前端分页器根据旧 `total` 算出的总页数/是否显示“下一页”最多滞后 10 秒。新产生的审计日志在列表 `items` 中是实时出现的（SELECT 不缓存），但 `total` 可能 10 秒内不变 → 会出现“当前页看到新日志但总数还没涨”的现象（反过来翻最后一页可能因 total 偏大翻出一页空 items 的情况最多持续 10 秒）。这正是需要负责人拍板的地方。

#### 【SQL 与索引设计（含拟定迁移 up/down 草稿，只写在正文，不写入仓库）】

改造后核心 SQL 形态（由 QueryBuilder 按非 None 条件拼接）：

```sql
-- COUNT（无 actor/module/action/result 过滤时的默认形态）
SELECT COUNT(*) FROM operation_log
WHERE created_at >= $1 AND created_at <= $2;

-- 分页列表（去掉 before_json / after_json / request_id / user_agent，单时间下界）
SELECT id, actor_id, actor_name, actor_role, module, action,
       object_type, object_id, object_label, result, error_code,
       host(ip) AS ip, created_at
FROM operation_log
WHERE created_at >= $1 AND created_at <= $2
  AND actor_id = $3            -- 仅 actor_id 为 Some 时拼接
  -- AND (actor_name ILIKE $n ESCAPE '\' OR actor_role ILIKE $n ESCAPE '\')  -- 仅 actor_like 为 Some 时拼接（外层括号）
  -- AND module = $m / AND action = $a / AND result = $r                  -- 各自非 None 时拼接
ORDER BY created_at DESC, id DESC
LIMIT $9 OFFSET $10;
```

**索引选择与列顺序论证**：
- 为什么现有索引没能避免 `ORDER BY created_at DESC, id DESC` 的排序/扫描：
  1. `idx_log_created(created_at DESC)` 只有一列 `created_at` 参与排序键，遇到同一微秒内 `created_at` 相同的多行（批量操作或同一事务多条日志的 `now()` 相同非常常见）索引不保证 `id DESC` 顺序 → 优化器必须对命中集做 Sort 或 Incremental Sort；若命中集大，Top-N heapsort 内存压力与比较次数大。
  2. `idx_log_actor(actor_id, created_at DESC)` 与 `idx_log_module(module, created_at DESC)` 同样缺少 `id DESC` 二级排序列；且原静态 SQL 用 `($4::bigint IS NULL OR actor_id = $4)` 包住索引列，一旦连接走 generic plan（默认第 5 次执行后可能选 generic plan）或者参数为 NULL，`actor_id = $4` 无法作为索引等值条件，只能退化为全范围扫描 + Filter + Sort。
  3. 默认不带 actor/module/action/result 过滤时（最常见的 7 天列表），只有 `created_at >= cutoff AND created_at <= to` 范围条件能利用索引，因此最直接的匹配索引就是 **`(created_at DESC, id DESC)`**：第一列 `created_at DESC` 承接范围过滤和主排序，第二列 `id DESC` 消除同微秒 tie 的 Sort 并使扫描严格按输出顺序进行，`LIMIT 20` 在读够 20 行后即可停止（`Index Scan` / `Limit`，无 Sort 节点）。
- 复合索引与旧索引重叠分析：
  - 新索引 `idx_log_created_id(created_at DESC, id DESC)` 的最左前缀是 `created_at DESC`，在功能上**完全覆盖 `idx_log_created(created_at DESC)`**（任何按 `created_at` 范围查询都能使用它，且额外多出 `id DESC` 排序能力）。
  - 它**不替代** `idx_log_actor(actor_id, created_at DESC)` 或 `idx_log_module(module, created_at DESC)` 的前缀等值定位能力（前导列分别是 `actor_id`、`module`），所以这两个旧索引保留。
  - 为避免在写多查少的审计表上无节制加索引，也可讨论“是否真的需要 `module` / `actor_id` 复合索引同时加 `id DESC`”：由于 `module` / `actor_id` 过滤在 365 天窗口内选择性高低不一，且现状行数 10.8 万仍小，**本方案首批只加 `(created_at DESC, id DESC)` 一个索引**，`actor_id` 与 `module` 过滤先靠 QueryBuilder 让 `idx_log_actor`/`idx_log_module` 在 custom plan 下正常用于等值过滤（配合 Limit 早停），不为所有组合堆叠复合索引。
- **是否保留旧 `idx_log_created`**：首批**保留**（up/down 完全对称、回滚只 drop 新索引零风险）；`idx_log_created` 已被新索引前缀覆盖属于冗余写放大，建议稳定运行验证后另起清理批次用 `CONCURRENTLY` 删除。若负责人希望一步到位删除，下面同时给出“可选的旧索引清理迁移草稿”，默认不启用。

主迁移（默认启用，只建不删）——拟定文件名 `migrations/20261229120100_perf_log_created_id_index.{up,down}.sql`：

`migrations/20261229120100_perf_log_created_id_index.up.sql`
```sql
-- no-transaction
CREATE INDEX CONCURRENTLY idx_log_created_id ON operation_log (created_at DESC, id DESC);
```

`migrations/20261229120100_perf_log_created_id_index.down.sql`
```sql
-- no-transaction
DROP INDEX CONCURRENTLY IF EXISTS idx_log_created_id;
```

可选后续清理（**默认不在第一批执行**，仅在确认 `pg_stat_user_indexes.idx_scan` 显示 `idx_log_created` 已不被使用或与新索引完全冗余后另行批准）——拟定文件名 `migrations/20261230120000_perf_drop_redundant_idx_log_created.{up,down}.sql`：

`migrations/20261230120000_perf_drop_redundant_idx_log_created.up.sql`
```sql
-- no-transaction
DROP INDEX CONCURRENTLY IF EXISTS idx_log_created;
```

`migrations/20261230120000_perf_drop_redundant_idx_log_created.down.sql`（回滚旧索引必须 `CONCURRENTLY`，同样单语句）
```sql
-- no-transaction
CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_log_created ON operation_log (created_at DESC);
```

**关于 `CONCURRENTLY` 与 sqlx migrate 默认事务行为的取舍说明**：
- `sqlx::migrate!` / `Migrator` 默认会把每个迁移包进显式事务（`BEGIN ... COMMIT`）中执行，保证 DDL 失败可整体回滚并原子写入 `_sqlx_migrations`；而 PostgreSQL 规定 `CREATE/DROP INDEX CONCURRENTLY` **不能在事务块内执行**。
- SQLx 0.8.6 支持以 `-- no-transaction` 开头的迁移文件关闭 SQLx 的显式事务（`Migrator` 外层仍会持有 session 级 `pg_advisory_lock` 防止多实例并发迁移）。取舍点有三个，必须让负责人知情：
  1. **锁与业务写入**：普通（非并发）`CREATE INDEX` 在事务内执行只需一个文件也能写多语句，但在构建期间持有表的 `SHARE` 锁，**阻塞 `operation_log` 上的 INSERT 写入**（日志写入很多是 `log_best_effort` 或在登录/保存权限事务内 `write_log`，阻塞 `write_log` 会把登录/角色保存事务一起拖慢或失败）；而 `CONCURRENTLY` 不长时间阻塞读写，代价是构建时间更长，且若中途失败会留下 `indisvalid = false` 的无效索引（对普通查询不可见但占空间，且 `IF NOT EXISTS` 重跑会误以为成功跳过）。
  2. **单语句硬约束**：如上所述，即使加了 `-- no-transaction`，把 `CREATE INDEX CONCURRENTLY A; CREATE INDEX CONCURRENTLY B;` 写在同一个文件里，simple query 协议仍会为其开启一个隐式事务而失败。所以坚持**单文件单 DDL**（与 README“每个迁移只做一件事”一致），绝不在一个迁移文件里混写 `CREATE INDEX CONCURRENTLY` + `DROP INDEX` 或普通 `INSERT/UPDATE` 语句。
  3. **失败恢复**：`no_tx` 下若 `CONCURRENTLY` 建索引失败，SQLx 不会写入 `_sqlx_migrations` 记录，但无效索引实体留在库里 → 运维手册必须先执行只读 `SELECT ... FROM pg_index WHERE NOT indisvalid`，确认残留索引名后用 `DROP INDEX CONCURRENTLY IF EXISTS ...` 单独清掉再重跑迁移；`.down.sql` 回滚 `CONCURRENTLY` 同样失败不自动回滚，需检查对象是否存在。

#### 【等价性与风险论证】
- 去掉 `AND created_at >= cutoff`：`effective_from` 由 `max(..., cutoff)` 生成，恒有 `effective_from >= cutoff`，故 `created_at >= effective_from` 严格蕴含 `created_at >= cutoff`，两种写法返回完全相同的行集与 COUNT。`retention_notice` 仍基于原 `cutoff` 和原 `requested_from / requested_to` 计算，不受 SQL 去掉重复条件影响。
- `actor_like` 转义与括号：沿用原 `format!("%{}%", escape_like(text))` 结果直接 bind，SQL 中写 `ILIKE <bind> ESCAPE '\'`（不重复包裹 `%`），并加 `AND (actor_name ILIKE ... OR actor_role ILIKE ...)` 外层括号，避免 `AND` 优先级高于 `OR` 导致 `actor_role` 条件越界匹配其他条件。动态拼接后与原本 `$5 IS NULL OR (...)` 在所有参数组合下逻辑真值表一致。
- 去掉列表 4 个未使用列：`LogListRow` 只承载 `OperationLogItem` 需要的 13 个字段，`ip` 仍用 `host(ip)` 转换，序列化 JSON 的 13 个键、顺序（`serde` struct 字段顺序不变）、`skip_serializing_if`（若 `OperationLogItem` 某些字段带 `skip_serializing_if`，保持 `OperationLogItem` 不动则序列化规则自然不变）完全不变；`get_log` 详情接口完全不改，仍可正常查看 `before_json/after_json/user_agent/request_id`（详情里用到什么保持原样）。
- 10 秒 COUNT 缓存（若选 B）只作用于 `total`：业务审计写入（`INSERT`）完全不缓存不失效，因此新日志页 `items` 实时查询仍能看到最新数据，只是分页器总数滞后，影响边界清晰可控（仅限 `/admin/settings/logs` 的 `total` 字段）。
- `operation_log` 的 append-only 特性意味着大表扫描代价会随月份增长，因此本次建立 `(created_at DESC, id DESC)` 并保留后续可清理 `idx_log_created` 的路径，收益持久。

#### 【接口契约与可观察行为变化：无 / 有（具体说明）】
- **选项 A（实时 COUNT + 动态 SQL + 去掉列表 4 个丢弃列 + 新索引）：无**。请求参数、响应 JSON 字段、分页语义、保留期提示文案均不变。
- **选项 B（COUNT 加 10 秒缓存）：有（仅可观察数值时效）**。`total` 字段最多滞后最新库内计数 10 秒；本接口不存在 `has_more` 字段（若前端自算“是否有下一页”，该自算结果最多滞后 10 秒），可能出现“第一页 items 已出现刚写入日志、但 total 暂未增加”的短暂现象。选项 B 需经 D2 拍板同意后才开启。

#### 【风险等级】
- 选项 A：**低**（SQL 等价重写 + 去掉丢弃列 + CONCURRENTLY 新索引；主要运维风险在于 `CONCURRENTLY` 非事务迁移失败恢复，已给出单语句文件和无效索引清理流程）。
- 选项 B：**中低**（内存 map 需正确做容量上限与过期清理、key 不含 `now` 派生值，以及负责人接受 `total` 10 秒滞后）。

#### 【本地单元测试方案】
不连接数据库（使用纯 Rust 断言生成的 SQL 文本、绑定参数数量与 `serde_json` 输出）：
1. **参数组合真值表 / 条件断言**：抽取一个返回 `QueryBuilder<'static, Postgres>`（或返回 `(String, usize)` 供 `qb.sql()` 检查）的过滤构造器，遍历参数矩阵：
   - `actor_id`（None / Some(42)）× `actor_like`（None / Some("%张%")）× `module`（None / Some("order")）× `action`（None / Some("order.ship")）× `result`（None / Some(1)）× `from/to`（组合共 64+ 组）；
   - 对每个组合用**一个纯 Rust 内存行列表模型**分别实现“原 SQL WHERE 表达式的 Rust 布尔复刻（含 `($4 IS NULL OR ...)` 与重复 `created_at >= cutoff`）”和“调用与生成 SQL 共享同一参数规则的 Rust 谓词”，断言每组参数下对全部样本行筛选结果**逐一相等**，并断言生成的 SQL 不含 `IS NULL OR`、不含重复 `created_at >=` cutoff 条件（数 `created_at >=` 出现次数 == 1，若 from 逻辑有单独条件则只统计原 `$3` cutoff 绑定值未重复 bind）；
   - 断言所有 `actor_like` 组合生成的 SQL 片段都严格包含 `(actor_name ILIKE` 且整个 OR 段外层有 `(` ... `)`，用括号配对栈验证 SQL 括号平衡，验证 `$1..$k` 占位符连续递增无空洞、参数绑定数量与最大占位符编号一致。
2. **列表响应 JSON 等价快照**：构造 `LogListRow` 映射为 `OperationLogItem`（同一组装函数），断言其序列化 `serde_json::Value` 与旧 `LogRow`（填入任意 `before_json/after_json/user_agent/request_id` 脏大值）经旧组装函数得到的 `OperationLogItem` **完全相同**——证明即便这 4 列在库里内容五花八门，列表输出也不含它们；并验证 `OperationLogListResponse` 序列化键集合仍恰好是 `{items, total, page, page_size, retention_notice}`（无 `has_more`）。
3. **COUNT 10 秒缓存单测（仅当选 B）**：
   - 用可注入时间或传入 `now: Instant` 的纯缓存结构 `LogCountCache`（接收 `now: Instant` 参数使单测无需 sleep），测试：0~9.99s 命中同一 key 返回旧 `total`；10.01s 过期重查；不同过滤参数 key 互不串扰；同一过滤参数不同 `page/page_size` 命中同一缓存项（证明 key 不含分页参数）。
   - **无 `now` 派生值 key 回归测试**：模拟连续生成 100 个微秒递增的“请求当前时间”，构造缓存 key 并断言**未传 from/to 的同参数请求产生完全相同的 key**（直接防止开发者把 `effective_from = now - 7d` 放进 key 导致缓存永不命中）。
   - **容量上限测试**：插入 600 个不同 key 的条目，断言 `map.len() <= 512`；插入大量过期项后再插入新 key，断言过期项被清理且内存不超过上限；超容量未过期时不驱逐他人或直接不缓存，行为按实现断言确定。
4. 时间参数边界测试：`requested_from` 早于 `cutoff` 或 `requested_to` 早于 `cutoff` 时 `retention_notice` 仍为 true、`from/to` 反转时返回 `total=0` 逻辑不变（纯函数测试 `compute_log_window` 提取的时间窗口计算）。

#### 【预计改动文件列表】
- `crates/infra/src/settings/service.rs`（`list_logs` 查询重写、`LogListRow`、可选 `LogCountCache` 及构造函数初始化；`SettingsService` 若加缓存字段同步更新 `new` 与 `new_with_phone_key` 两处初始化，以及 `service.rs` 内如有直接 `Self { pool, phone_key }` 字面量构造的测试一并更新）
- 新增迁移（第一批必做项）：
  - `migrations/20261229120100_perf_log_created_id_index.up.sql`
  - `migrations/20261229120100_perf_log_created_id_index.down.sql`
- 可选后续旧索引清理迁移（默认不做，负责人批准后另批）：
  - `migrations/20261230120000_perf_drop_redundant_idx_log_created.up.sql` / `.down.sql`
- `migrations/README.md`（实施时按规范补登）

---

### 方向 2B 库存流水（P0，含 `list_balances` 顺带分析）

#### 【代码现状事实】
- `list_ledger`：`crates/infra/src/inventory/balance.rs:173-266`。
  - 白名单校验 `biz_type`（`BIZ_TYPES`），`cutoff = self.now() - Duration::days(LEDGER_RETENTION_DAYS)`（730 天，`domain/src/inventory.rs:12`）。
  - `retention_notice` 原样为 `from < cutoff || to < cutoff` 时 `Some("仅保留近 2 年")`（`:179-183`），**必须保留**。
  - 强制过滤 `l.created_at >= cutoff`（QueryBuilder `:200-201`），`push_ledger_filters`（`:268-302`）动态拼接：`sku_id`（`l.sku_id =`）、`biz_type`（白名单后 `l.biz_type =`）、`doc_no`（`l.doc_no ILIKE` 绑定 `format!("%{}%", escape_like(doc_no))` + `ESCAPE '!'`）、`from`（`l.created_at >=`）、`to`（`l.created_at <=`）。
  - 在同一个 `conn`（`:198` acquire）上执行 **2 条 SQL**：
    1. `SELECT COUNT(*) FROM inventory_ledger l WHERE l.created_at >= cutoff ...`（`:202-209`）。
    2. 分页 `SELECT l.id, l.sku_id, s.code AS sku_code, p.name AS product_name, s.spec_text, l.biz_type, l.change_qty, l.on_hand_before, l.on_hand_after, l.locked_before, l.locked_after, l.doc_type, l.doc_no, l.idempotency_key, l.operator_id, l.operator_name, l.created_at FROM inventory_ledger l LEFT JOIN sku s ON s.id = l.sku_id LEFT JOIN product p ON p.id = s.product_id WHERE l.created_at >= $cutoff ... ORDER BY l.id DESC LIMIT ... OFFSET ...`（`:212-228`）。
  - `has_more = offset + (items.len() as i64) < total`（`:257`）；`page_size` 默认 20、上限 100。
- `list_balances`：`inventory/balance.rs:72-140`（`has_more = offset + items.len() as i64 < total` 在 `:132`）。
  - `push_balance_filters`（`balance.rs:10-70`）**已经是 QueryBuilder 动态拼接**（不是静态 `$n IS NULL`），但它把 FROM 和 WHERE 写在一个函数里：先固定拼 `FROM sku s JOIN product p ON p.id = s.product_id LEFT JOIN category c ON c.id = p.category_id LEFT JOIN inventory_balance b ON b.sku_id = s.id WHERE s.deleted_at IS NULL`（`:14-19`），再按需拼条件：
    - `keyword`：`AND (p.name ILIKE $ ESCAPE '!' OR p.spu_code ILIKE $ ESCAPE '!' OR s.code ILIKE $ ESCAPE '!')`（绑定 `format!("%{}%", Self::escape_like(keyword))` 三次，`:20-34`）；
    - `category_id`：`AND (p.category_id = $ OR c.parent_id = $)`（绑定两次 `category_id`，`:35-41`）；
    - `stock_status`：合法值为 `all`（不拼条件）/ `in_stock`（可传 `"in_stock"` 或 `"有货"`，条件 `COALESCE(b.on_hand,0)-COALESCE(b.locked,0) > 0`）/ `zero_stock`（`"zero_stock"|"zero"|"零库存"`，条件 `<= 0`）/ `low_stock`（`"low_stock"|"low"|"低库存"`，条件 `> 0 AND <= Self::low_stock_threshold()`），非法值返回 `AppError::validation`（`:42-68`）。
  - 分页 SELECT 投影列见 `balance.rs:89-93`（`s.code AS sku_code, s.spec_text, p.spu_code, c.name AS category_name` 等），因此分页 SELECT 必须保留 `product p` 与 `category c` JOIN，而 COUNT 不需要。
  - 每请求 3 条 SQL（共用 `conn`）：过滤 `COUNT(*)` + 分页 `SELECT`（含 `ORDER BY s.id ASC LIMIT/OFFSET`）+ `load_summary`（`FROM sku s LEFT JOIN inventory_balance b ON b.sku_id = s.id WHERE s.deleted_at IS NULL` 无条件全量聚合出 `sku_count, on_hand, locked, available, low_stock_count, zero_stock_count` 6 个值）。
- `inventory_ledger` 索引（权威迁移）：`inventory_ledger_pkey(id)`（`id BIGSERIAL PRIMARY KEY`）、唯一约束 `uk_inventory_ledger_idem(idempotency_key)`（`migration:31`）、`idx_ledger_sku_created(sku_id, id DESC)`（`:36`）、`idx_ledger_doc(doc_no)`（`:37`）、`idx_ledger_created(created_at DESC)`（`:38`）、`idx_inventory_ledger_biz_time(biz_type, created_at)`（`20261225220000:177`）。`inventory_balance` 主键约束名是 `pk_inventory_balance (sku_id)`（`migration:11`）。

#### 【具体修改方案】

**A. `list_ledger` 排序与索引（两个互斥方案对比后推荐方案 A，需负责人拍板 D1）**

先解释为什么默认 `WHERE l.created_at >= cutoff` + `ORDER BY l.id DESC` 会打满 2 核 PG（203.5%）：
1. **`COUNT(*)` 与 `ORDER BY` 走两条完全不同的索引路径**：730 天 cutoff 几乎覆盖全部历史保留数据（不是强选择性过滤）。`COUNT(*)` 不能用 `LIMIT` 早停，只要带 cutoff 范围就得扫完窗口内全部匹配行做聚合（Seq Scan 或 Bitmap Heap Scan，叠加近期库存变动导致可见性映射非全可见，Index Only Scan 命中率低，大量堆页回读）；同时分页 `SELECT` 若为了对齐 `ORDER BY l.id DESC` 选 `inventory_ledger_pkey(id)` 倒扫，遇到 `sku_id`/`biz_type`/`doc_no` 过滤不满足条件时要大量跳行过滤，或者选 `idx_inventory_ledger_biz_time` / `idx_ledger_created` 扫描后再对全部命中行 `Sort (l.id DESC)` 再 Limit/Offset。每请求都要付“一次大范围 COUNT 聚合 + 一次范围排序/扫描”两份 CPU。
2. `doc_no` 过滤是 `ILIKE '%...%'`（前导通配），`idx_ledger_doc(doc_no)` btree 在数学上无法定位前缀（除非后缀有专有部分），等于摆设索引，只能 Filter。
3. 每次请求还叠加后台 `authenticate_session` 的 `UPDATE admin_session` 写放大（方向 3 治理），在 2 核 PG 上共同放大 CPU。

**方案 A（推荐，排序改 `l.created_at DESC, l.id DESC` + 复合索引）**：
- 分页 `SELECT` 的 `ORDER BY l.id DESC` 改为 **`ORDER BY l.created_at DESC, l.id DESC`**（仅改 ORDER BY 文本，WHERE 过滤与 SELECT 字段原样不动）。
- 新增复合索引 **`inventory_ledger (created_at DESC, id DESC)`**：
  - `created_at >= cutoff` 直接作为该索引第一列的连续扫描范围，扫描方向按 `(created_at DESC, id DESC)` 天然有序输出 → **不再需要 Sort 节点，Index Scan 顺序读到第 20 行即停止**。
  - 同时保留 `COUNT(*)`（COUNT 是否加 10 秒缓存见下方与 D3）；对于 `sku_id` 过滤占比较高的运营查账场景，可**在第二批按 EXPLAIN 结果决定是否再补 `(sku_id, created_at DESC, id DESC)`**，首批先只加默认时间流索引，控制 `inventory_ledger` 写放大（库存锁/扣减流水是下单链路的高频 INSERT 表，每多一个索引都会增加每次库存变动的写成本，绝不能一次加三四个索引！）。
- **同微秒与跨时间排序影响论证**：
  - `inventory_ledger.created_at` 是 `TIMESTAMPTZ`（PG 微秒精度），写入值来自 `NewLedger.created_at`（`inventory/internal.rs:167` 传的是 `self.now()` 应用时钟，`now` 在同一笔内部调用内一致）。
  - **同一微秒内**：并列行由第二排序键 `id DESC` 打破平局 → 与旧 `ORDER BY l.id DESC` 在同一微秒内的相对顺序**完全一致**，且 `id` 唯一保证全序严格确定（相同过滤快照下翻页稳定，不会在同值间乱跳）。
  - **跨微秒**：只有 `id` 顺序与 `created_at` 顺序不一致的行对之间才交换先后。什么时候会不一致？两个并发事务中，事务 A 先调用 `self.now()` 得到较早 `created_at`、随后拿到较大 `id`（或事务 A 先取时间再生成 `order_no` 等），或事务 B 后取时间但先执行 INSERT 拿到较小 `id` —— 即应用取时间顺序与数据库 `nextval` 顺序不一致或跨事务提交交错时，`created_at` 更早但 `id` 更大的记录在新排序里会排在前面，而旧 `id DESC` 把后拿 id 的排前面。
  - 影响范围：**只改变个别跨微秒先后错位流水的展示次序，不改变任何一行的字段内容、过滤结果集和 `total`**；所有被过滤的行仍然在集合里。因此这属于**可见的列表默认排序细微变化**，必须经负责人拍板（D1）接受后落地。
- 与 analytics `stock_total_at` 的跨模块索引联动（重要）：`analytics/queries.rs:546` 的 `stock_total_at` 使用 `ORDER BY sku_id, id DESC` 并依赖 `(sku_id, id)` 顺序。若本方案选 A 并顺手删除 `idx_ledger_sku_created(sku_id, id DESC)`，`stock_total_at` 会丢掉匹配索引。因此**保留现有 `idx_ledger_sku_created`（或在方向 8 若优化 `stock_total_at` 时单独评估其覆盖版索引）**，首批不删它。

**方案 B（保持 `ORDER BY l.id DESC`，不改排序展示）**：
- 默认无过滤分页其实**已经可以**用 `inventory_ledger_pkey(id)` 倒扫 + 过滤 `created_at >= cutoff` 在读取约 20 行后停止（PG 优化器通常就这么选，前提统计信息未严重失真）。因此**保持 `ORDER BY l.id DESC` 本身没有排序索引可再优化**（任何前导 `created_at` 的索引都无法直接满足 `ORDER BY id DESC`，反过来前导 `id` 的 PK 无法按 `created_at` 范围跳读，这是关系数据库索引的基本定理）。
- 方案 B 的收益只能来自：
  1. 治 `COUNT(*)`：COUNT 加 10s 进程内缓存（或者明确只做 COUNT 缓存 + 默认分页靠 PK 倒扫，立即把默认查询 CPU 砍掉一半左右）；
  2. 治高成本过滤索引：`biz_type` 过滤常见时加 `inventory_ledger (biz_type, id DESC)`（匹配 `biz_type = $ AND ORDER BY l.id DESC`；**不能删 `idx_inventory_ledger_biz_time(biz_type, created_at)`**，因为 analytics 统计依赖它，且后者同时服务 biz_type+created_at 范围查询）；`doc_no` 前导 `%` 模糊若要索引化需 `pg_trgm` 扩展 + GIN（引入扩展权限与 GIN 写放大成本，且不解决 COUNT 扫描，**不推荐**为本期硬上）。
  3. **不推荐“用主键范围改写替代 created_at 条件”**：由于 `id`（数据库序列分配）与 `created_at`（应用取时）**不是严格单调同步关系**，直接拿 cutoff 估算一个 `id >= $min_id` 下界来缩小扫描范围如果省掉 `created_at >= cutoff` 原条件会漏行（错误）；如果保留原 `created_at >= cutoff` 条件再额外加估算 `id >= X` 且 X 估高了同样会漏行！只有取 `id >= (SELECT MIN(id) FROM inventory_ledger WHERE created_at >= cutoff)` 才是安全超集（把满足 created_at 的最小 id 当必要条件），但为了算这个 MIN(id) 本身又得扫一遍 cutoff 内所有索引项（或大范围扫描），代价比直接 Index Scan `(created_at DESC, id DESC)` 大得多，且仍解决不了 `id DESC` 顺序与 created_at 排序冲突。故**方案 B 不做任何主键范围改写**。
- **推荐结论**：**推荐方案 A（`ORDER BY l.created_at DESC, l.id DESC` + `(created_at DESC, id DESC)` 索引）**，前提是负责人通过 D1 接受排序的上述微小展示变化（流水列表业务上通常按“发生时间倒序”理解，反而比按插入序号 `id` 更符合直觉）；若业务契约严格咬死 `id` 倒序，则退选方案 B（保持排序 + COUNT 缓存 + 按 EXPLAIN 决定是否补 `(biz_type, id DESC)`）。

**B. `list_ledger` COUNT 的 10 秒缓存（备选，决策 D3）**
- 与 2A 同一模式：字段 `ledger_count_cache: Arc<std::sync::Mutex<HashMap<LedgerCountKey, (Instant, i64)>>>`，容量硬上限 **512** 条，过期 10 秒（`Instant` 判断），满 512 时先清过期，仍满则不缓存本次结果，内存占用 < 200KB，锁不跨 `.await`。
- key 用**规范化后的原始查询参数**（不含 `now` 算出来的 `cutoff`）：`(query.sku_id, biz_type_enum_or_str, trimmed_doc_no, query.from, query.to)`（不含 `page/page_size`）。
- 影响：`total` 与 `has_more` **都最多滞后 10 秒**（因为 `has_more` 由 `total` 推导）；刚发生的库存变动已出现在第 1 页 `items` 中但 `total`/`has_more` 可能滞后 10 秒。需拍板是否接受。

**C. `list_balances` 为何 VU60 也要 614ms / 110 QPS，以及低风险改进**
原因（与代码一一对应）：
1. **每请求 3 条 SQL 且包含一次与请求无关的全库聚合**：`load_summary` 汇总的是全局库存大盘（不受 `keyword/status/category_id` 或分页影响），但每次请求都对 `sku s LEFT JOIN inventory_balance b` 做一遍全表扫描 + 聚合 6 个指标；与此同时 `COUNT(*)` 又对同一个 `sku × category × product × balance` 连接集做一遍过滤聚合（Hash Aggregate 吃内存/CPU），两次全表级扫描 × 110 QPS = 每秒 220 次全表级聚合在 2 核 PG 上跑，CPU 157–184% 完全吻合。
2. `COUNT(*)` 无条件带着 `JOIN product p LEFT JOIN category c LEFT JOIN inventory_balance b`（即使没有任何过滤用到这些表的列）：默认无过滤时 `b.sku_id` 是 PK（一对一 `LEFT JOIN` 不增不减行），`p` 是 `INNER JOIN` 且 `sku.product_id` 有 `NOT NULL REFERENCES product(id)` 外键（`20261224093000` 迁移 `:106`）也一对一不增不减行，`c` 是 `LEFT JOIN` 也不增不减行 → 默认 COUNT 中这些 JOIN 全部可省，直接 `SELECT COUNT(*) FROM sku s WHERE s.deleted_at IS NULL`。同时原 `push_balance_filters` 中 `keyword` 对同一 `pattern` `.push_bind` 三次、`category_id` `.push_bind` 两次，拆分 FROM 与 WHERE 后由同一个 WHERE 函数自行 push_bind 才能天然保证占位符编号与参数个数严格匹配。
3. `stock_status` / `low` 过滤使用 `(b.on_hand - b.locked)` 算术表达式，无对应表达式索引；`keyword` 用 `ILIKE '%...%'` 前导通配（对商品名、SPU 编码等）只能扫描过滤。分页 `ORDER BY s.id ASC` 在第 1 页走 `sku` PK 很快，深分页 OFFSET 线性丢弃代价增加（压测若包含深翻页，其 OFFSET 贡献可由负责人在第五节 SQL 中代入对应页码 EXPLAIN 验证区分）。

低风险改进（不改接口字段，低风险）：
1. **全局 `summary` 单槽（容量 = 1）进程内缓存，TTL 10 秒**（推荐，需 D3 拍板确认可接受 10s 汇总延迟）：
   - `summary` 不随 `query` 参数变化，阈值 `low_stock_threshold()` 恒为常量 10，所以缓存 key 是**固定唯一的**！只需在 `InventoryService` 加一个 `balance_summary_cache: Arc<tokio::sync::Mutex<Option<(std::time::Instant, InventorySummary)>>>`（`InventoryService` 是 `Clone` 且被多处共享，用 `Arc` 保证所有克隆共享同一缓存）。
   - 用法：先检查锁内缓存是否未过期（同步检查后立即放锁，不在持锁时 `await`）；若过期，用一个专用刷新锁 `Arc<tokio::sync::Mutex<()>>` 或直接在刷新锁内 double-check 后执行原 `load_summary(conn)` 查询并回填——这样**10 秒到期瞬间也只有 1 个请求真正去跑全局聚合（天然 single-flight），其余并发请求等这一次锁后读到新鲜缓存直接返回**，避免 110 并发同时回源 `load_summary`！（此处需要用 `tokio::sync::Mutex`，实施时确保 `tokio` `sync` feature 显式声明，见方向 8。）
   - 收益：把全局 `summary` 聚合从 ~110 次/秒降到最多 0.1 次/秒（**降低约 1000 倍**），同时消除 `summary` 那次聚合与分页/COUNT 争抢 buffer/CPU。`total` 仍保持实时准确。
2. **COUNT(*) 按需 JOIN（不改任何语义，纯 SQL 优化，无缓存滞后，强烈推荐直接进第一批）**：
   - **把 `push_balance_filters` 拆成两个职责单一的函数：`push_balance_from(qb, query, for_count)`（只管 FROM/JOIN）与 `push_balance_where(qb, query)`（管 `WHERE s.deleted_at IS NULL` 及全部过滤条件和 `.push_bind`）**。这样 COUNT 和分页 SELECT **共享同一个 `push_balance_where` 函数**（谓词和 bind 参数永远不会因为改一处漏一处，也避免“省了 JOIN 却多 bind 了参数”或“bind 次数不一致”的 SQLx 运行时报错）：
     - `push_balance_where` 开头统一 `qb.push(" WHERE s.deleted_at IS NULL")`（WHERE 条件里引用的 `p`、`b`、`c` 列恰好对应下方按需拼入的 JOIN，保证任何参数组合下引用的表别名都已在 FROM 中 JOIN）；
     - 分页 SELECT（`for_count = false`）的 FROM 保持原样：`FROM sku s JOIN product p ON p.id = s.product_id LEFT JOIN category c ON c.id = p.category_id LEFT JOIN inventory_balance b ON b.sku_id = s.id`；
     - COUNT（`for_count = true`）的 FROM 按需拼：
       - 基础 `FROM sku s`；
       - `category_id` 为 Some 时：拼 `JOIN product p ON p.id = s.product_id LEFT JOIN category c ON c.id = p.category_id`（因为 `WHERE` 会引用 `p.category_id` 和 `c.parent_id`）；
       - `category_id` 为 None 但 `keyword`（trim 后非空）为 Some 时：拼 `JOIN product p ON p.id = s.product_id`（因为 WHERE 会引用 `p.name/p.spu_code`；`sku.product_id NOT NULL FK` 保证 INNER JOIN 1:1 不改行数），不拼 `c`；
       - `stock_status` trim 后非空且不为 `"all"` 时：拼 `LEFT JOIN inventory_balance b ON b.sku_id = s.id`（若前面 `category_id`/`keyword` 还没拼过 FROM 中的 p 则不受影响，因为 `b` 只按 `s.id` 关联，独立拼在 `s` 后面即可——注意 SQL JOIN 书写顺序要保证 `LEFT JOIN category c ON c.id = p.category_id` 出现在 `p` JOIN 之后！实现顺序固定为 `s` → 需要时 `p` → 需要时 `c` → 需要时 `b`，就不会出现 `ON` 子句引用尚未出现的表别名而报 SQL 语法错误）；
       - `stock_status` 的 `"all"` 值在 WHERE 中也不拼条件（保持原 `:49 "all" => {}` 语义）。
     - 分页 SELECT 本身保持原 4 表 JOIN 和 `ORDER BY s.id ASC LIMIT/OFFSET` 不动（`category_name` 需要 `c.name`，`product_name` 需要 `p.name` 等，首页走 PK 顺序取 20 行很便宜）。
   - 收益：默认查询的 `COUNT(*)` 从“4 表 JOIN 后聚合”变成“单表 `sku` 过滤 `deleted_at IS NULL` 计数”；叠加 `summary` 单槽缓存后，`list_balances` 稳态只剩 **2 条轻 SQL**（单表 COUNT + 首页 PK 分页 JOIN）且 `summary` 不查库。叠加方向 3 鉴权 `last_seen_at` 节流，整条链路 DB 压力大幅下降。

#### 【SQL 与索引设计（含拟定迁移 up/down 草稿，只写在正文，不写入仓库）】

方案 A 流水 SQL 形态：
```sql
SELECT COUNT(*) FROM inventory_ledger l WHERE l.created_at >= $1 [AND ...动态过滤];
SELECT ...原 SELECT/JOIN 不变...
FROM inventory_ledger l ... WHERE l.created_at >= $1 [AND ...动态过滤]
ORDER BY l.created_at DESC, l.id DESC
LIMIT $n OFFSET $m;
```
（若 `query.from` 非 None 时原代码已有 `AND l.created_at >= from`，可保留也可合并成 `l.created_at >= greatest($1_cutoff, $from)`——两者数学等价，PG 对两个同列 `>=` 本就取交集，保持最小改动可原样保留 `push_ledger_filters` 不动。）

方案 B（不改排序）流水 SQL 形态：`ORDER BY l.id DESC` 保持不动，WHERE 保持原样（只可选加 COUNT 缓存和 `(biz_type, id DESC)` 索引）。

拟定迁移草稿（**单文件单 DDL，独立时间戳**）：

主推荐（方案 A 的默认时间流索引）——`migrations/20261229120200_perf_inventory_ledger_created_id.{up,down}.sql`：

`migrations/20261229120200_perf_inventory_ledger_created_id.up.sql`
```sql
-- no-transaction
CREATE INDEX CONCURRENTLY idx_inventory_ledger_created_id ON inventory_ledger (created_at DESC, id DESC);
```

`migrations/20261229120200_perf_inventory_ledger_created_id.down.sql`
```sql
-- no-transaction
DROP INDEX CONCURRENTLY IF EXISTS idx_inventory_ledger_created_id;
```

备选补索引草稿（**非默认执行**，按负责人选择与线上 `EXPLAIN` 结果二选一）：

1) 方案 A 下若 `sku_id` 等值过滤占比高、验证后需要补 `sku_id` 前缀索引：
文件名 `migrations/20261229120300_perf_inventory_ledger_sku_created_id.{up,down}.sql`：

`20261229120300_perf_inventory_ledger_sku_created_id.up.sql`：
```sql
-- no-transaction
CREATE INDEX CONCURRENTLY idx_ledger_sku_created_id ON inventory_ledger (sku_id, created_at DESC, id DESC);
```
`20261229120300_perf_inventory_ledger_sku_created_id.down.sql`：
```sql
-- no-transaction
DROP INDEX CONCURRENTLY IF EXISTS idx_ledger_sku_created_id;
```
（注意：此索引不能替代 `idx_ledger_sku_created(sku_id, id DESC)` 在 `stock_total_at` 和 `id DESC` 排序中的作用，**不要删 `idx_ledger_sku_created`**。）

2) 方案 B（保留 `ORDER BY l.id DESC`）下若 `biz_type` 过滤验证需要：
文件名 `migrations/20261229120400_perf_inventory_ledger_biz_id.{up,down}.sql`：

`20261229120400_perf_inventory_ledger_biz_id.up.sql`：
```sql
-- no-transaction
CREATE INDEX CONCURRENTLY idx_ledger_biz_id ON inventory_ledger (biz_type, id DESC);
```
`20261229120400_perf_inventory_ledger_biz_id.down.sql`：
```sql
-- no-transaction
DROP INDEX CONCURRENTLY IF EXISTS idx_ledger_biz_id;
```
（保留 `idx_inventory_ledger_biz_time(biz_type, created_at)` 不删。）

`list_balances` 本身不改表结构、**无需新增迁移**（COUNT 按需 JOIN 为纯 SQL 改动；若后续深分页或低库存过滤成瓶颈，再依据只读 EXPLAIN 单独论证表达式索引，本期不上表达式索引避免无谓写放大）。

#### 【等价性与风险论证】
- 流水过滤与保留提示：`retention_notice`（固定文案“仅保留近 2 年”及 `from < cutoff || to < cutoff` 条件）、`biz_type` 白名单、`doc_no` 的 `escape_like` + `ESCAPE '!'`、`has_more` 原公式全部保留不动。方案 A 唯一变的是 `ORDER BY` 元组，属于 D1 明示的可观察变化；方案 B 过滤与排序 100% 不变。
- 复合索引对深分页 OFFSET 的作用：Index Scan 消除 Sort 后深 OFFSET 仍需跳过 `OFFSET` 个索引行（无堆排序），比 Sort 全量命中集后再 Offset 快得多；若后续要根治深翻页，可另做 keyset 分页（`WHERE (created_at, id) < ($c, $id)`），但那会改分页请求参数契约，**本方案不做**（仍走 OFFSET，保持契约不变）。
- COUNT 缓存风险：与 2A 一样，`total`/`has_more` 滞后最多 10 秒；流水表比日志表增长快得多（下单一次预占有 K 条 `lock` 流水，支付扣减 K 条，取消再 K 条），因此如果负责人不希望后台翻流水时看到页码跳动，就不开 COUNT 缓存（选 D3 的“COUNT 实时 + summary 缓存”组合）。
- `list_balances` COUNT 按需 JOIN 等价性证明：COUNT 的 `WHERE` 谓词文本与分页 SELECT 完全相同，差别只在未引用的 `LEFT JOIN` 或确定 1:1 的 `INNER JOIN` 被省略：
  - `inventory_balance.sku_id` 是 PK → `LEFT JOIN inventory_balance` 每行 `s` 至多匹配 1 行、至少保留自身 1 行，LEFT JOIN 本身永不改变左表行数（只在 WHERE 引用 `b` 过滤时才影响行数，此时我们的规则会保留 `b` JOIN）；
  - `sku.product_id` 为 `NOT NULL` 且 FK 引用 `product(id)`、`product.id` 是 PK → `JOIN product p ON p.id = s.product_id` 对每个 `s` 恰好匹配 1 行，省略它（在 `WHERE` 不引用 `p` 时）结果集行数完全相同；
  - `LEFT JOIN category c` 左表是 `p`，即使 `category_id` 为 None 不引用 `c` 也是 1:1 保留，省略无影响。
  因此 COUNT 与分页 SELECT 的 `total` 在所有参数组合下严格相等。
- `summary` 单槽缓存风险：`summary` 反映的是全局库存总览（首页顶部卡片指标），TTL 10s 意味着库存扣减后顶部汇总最多延迟 10s 刷新，而表格中的行库存（`on_hand/locked/available`）保持实时（分页 SELECT 不缓存）。若业务要求顶部汇总也强一致，关闭 summary 缓存（保留 COUNT 按需 JOIN 已能省掉一半扫描量）。

#### 【接口契约与可观察行为变化：无 / 有（具体说明）】
- **流水方案 A（排序改 `created_at DESC, id DESC`）：有（排序字段顺序）**。响应 JSON 字段结构、分页大小、过滤条件全部不变，但无显式过滤时列表顺序从“按自增 id 倒序”变为“按 `created_at` 倒序，同微秒按 `id` 倒序”。跨微秒且时间戳与 id 顺序错位的相邻流水先后可能互换，同微秒内顺序不变。
- **流水方案 B（排序不改）**：**无**排序契约变化；若同时开 COUNT 缓存则 `total` 与 `has_more` 最多滞后 10 秒。
- **`list_balances` COUNT 按需 JOIN**：**无**可观察行为变化。
- **`list_balances` summary 单槽 10s 缓存**：**有（数值时效）**。`summary` 内 6 个汇总数值最多滞后 10 秒，分页 `items` 与 `total` 保持实时；若不做 summary 缓存则**无**变化。

#### 【风险等级】
- 流水方案 A（含新索引）：**中**（代码改动小，但改变用户可见排序，且有 `inventory_ledger` 高写入表的索引维护成本，需负责人拍板 D1）。
- 流水方案 B（不改排序，仅按需补 `(biz_type, id DESC)` 或 COUNT 缓存）：**低~中低**。
- `list_balances` COUNT 按需 JOIN：**低**（纯 SQL JOIN 裁剪，可用真值表测试验证）。
- `list_balances` summary 单槽缓存：**低~中低**（只缓存单个全局对象，使用互斥锁防并发回源，风险主要是 10s 汇总延迟是否被业务接受）。

#### 【本地单元测试方案】
不连数据库：
1. **`push_ledger_filters` / 流水过滤构造回归测试**：构造多组 `LedgerQuery`（`sku_id`、`biz_type` 合法/非法、`doc_no` 含 `%`、`_`、`!` 特殊字符验证 `escape_like` 与 `ESCAPE '!'`、`from/to` 早于/晚于 `cutoff`），断言生成的 SQL 含 `WHERE l.created_at >=` 且只含预期条件、`retention_notice` 计算与旧逻辑一致、序列化 `InventoryLedgerListResponse` 的 `has_more` 公式在 `total` 固定下不变。
2. **排序语义纯函数测试**：用 Rust 模拟 `Vec<(DateTime<Utc>, i64)>` 数据行，断言 Rust 的 `(row.created_at, Reverse(row.id))` 降序排列结果与“`ORDER BY created_at DESC, id DESC` 的 Python/SQL 语义模型”一致，并专门测试：同一微秒内 3 个不同 id 严格按 id DESC 排列、跨微秒乱序 id 按时间排、所有行在结果集合中无丢失无重复。
3. **COUNT 缓存单测（若启用）**：同 2A 的 `Instant` 注入式测试（10 秒边界、key 不含分页与 `now`、容量 ≤512、过期清理）；`has_more` 计算函数在缓存 `total` 下逻辑与实时 `total` 用同一公式（只验计算函数纯逻辑，不 mock DB）。
4. **`list_balances` COUNT 按需 JOIN 谓词等价单测**：抽取 `fn build_balance_count_sql(query) -> QueryBuilder` 与分页 SQL 的 WHERE 构建器，遍历 `keyword`（None / 非空含特殊字符）× `category_id`（None / Some）× `stock_status`（None / `all` / `in_stock` / `zero_stock` / `low_stock` / 非法值）的组合（另覆盖中文别名 `"有货"/"零库存"/"低库存"`），断言：
   - `WHERE` 条件片段在 COUNT 与分页 SELECT 中完全一致；
   - 只有引用了 `c.` 时才出现 `JOIN category`、只有引用 `b.` 时才出现 `inventory_balance`、只有引用 `p.` 或 `c` JOIN 时才出现 `product` JOIN（防呆，确保不会生成引用未 JOIN 别名的非法 SQL）；
   - 占位符 `$1..$k` 编号连续且与 bind 数量一致。
5. **summary 单槽缓存并发/过期单测**：把“读取/刷新缓存”封装成接收一个异步闭包 `loader` 的方法（单测传入不依赖 PG 的模拟 `async { Ok(summary_value) }` 闭包并计数调用次数）：注入时钟或控制 sleep 极短测试 TTL 内第二次调用**不触发 loader**（调用计数 == 1）；用 `tokio::spawn` 启动 50 个并发任务同时调用过期缓存，断言 loader 只被调用 **1 次**（验证刷新锁 single-flight 生效），且所有任务拿到相同值；loader 返回 `Err` 时不写入缓存、下次调用会重试。

#### 【预计改动文件列表】
- `crates/infra/src/inventory/balance.rs`（`list_ledger` 排序按 D1 修改、可选流水 COUNT 缓存接入；`list_balances` 与 `push_balance_filters` 支持 COUNT 按需 JOIN、`load_summary` 接入单槽缓存）
- `crates/infra/src/inventory/service.rs`（`InventoryService` 增加 `Arc` 共享的 summary 缓存字段并在所有构造函数/克隆路径初始化——实施前确认 `InventoryService` 的构造点）
- 根 `Cargo.toml`（若代码新用 `tokio::sync::Mutex` 且需显式声明，实施时在 `[workspace.dependencies] tokio` features 中加 `"sync"`，见方向 8 说明；本次只读未改）
- 新增迁移（按最终选定方案选一组，正文草稿，不本次写入）：
  - 方案 A：`migrations/20261229120200_perf_inventory_ledger_created_id.{up,down}.sql`（可选 SKU 版 `20261229120300`）
  - 方案 B 可选：`migrations/20261229120400_perf_inventory_ledger_biz_id.{up,down}.sql`
- `migrations/README.md`（实施时补登）

---

### 方向 3 会话 `last_seen_at` 写放大（P1）

#### 【代码现状事实】
- 后台：`SettingsService::authenticate_session`（`crates/infra/src/settings/service.rs:445-503`）。
  - `token_hash = hash_token(token.trim())`（`:453`）；SQL1（`:454-466`）`SELECT s.id AS session_id, s.expires_at, s.last_seen_at, s.revoked_at, u.id AS user_id, u.name AS user_name, u.role_id, r.name AS role_name, r.code AS role_code, u.is_super, u.status, u.must_change_password FROM admin_session s JOIN admin_user u ON u.id = s.admin_user_id JOIN role r ON r.id = u.role_id WHERE s.token_hash = $1`（走唯一索引 `uk_admin_session_token(token_hash)`，`migrations/20261224180000` `:80`）。
  - `now = Utc::now()`（`:470`）；检查 `row.revoked_at.is_some() || now >= row.expires_at || now >= idle_deadline`（`:471-474`，`idle_deadline = row.last_seen_at + Duration::minutes(30)`）、`row.status != 1`（`:475`）、`must_change_password` 路径限制（`:478-484`）。
  - **`:485-490` 每次请求无条件执行 `UPDATE admin_session SET last_seen_at = $2 WHERE id = $1`（用 `&self.pool` 独立执行）**。
  - 随后 `is_super = row.is_super == 1`（`:491`），非超管再查 `load_role_permissions`（1 条 SQL），超管走内存 `PERMISSION_CATALOG`（0 SQL）。
- 前台：`UserService::authenticate_session`（`crates/infra/src/user/service.rs:425-460`）。
  - SQL1（`:432-439`）`SELECT s.id AS session_id, s.user_id, u.user_no, u.status, s.expires_at, s.revoked_at FROM user_session s JOIN "user" u ON u.id = s.user_id WHERE s.token_hash = $1`（走唯一索引 `uk_user_session_token(token_hash)`，`20261225120000` `:157`），**未查 `last_seen_at`**，`UserSessionRow` 结构体也没有该字段。
  - 过期只看 `row.status != USER_STATUS_NORMAL`、`row.revoked_at.is_some() || now >= row.expires_at`（`:443-448`），`expires_at` 在登录/刷新时按固定 `now + Duration::days(SESSION_TTL_DAYS)`（`SESSION_TTL_DAYS = 7`）写入，**空闲多少天不滑动过期**。
  - `:449-454` 每次请求无条件 `UPDATE user_session SET last_seen_at = $2 WHERE id = $1`（`&self.pool`）。
  - 其他写 `last_seen_at` 的地方：`:491` `mp_refresh` 撤销旧会话（`SET revoked_at = ..., last_seen_at = ...`）以及登录新建 session 的 INSERT —— **均不在本方向节流范围内**。
- 索引与 HOT 更新：`admin_session` 的索引为 `uk_admin_session_token(token_hash)`（`:80`）和 `idx_admin_session_user(admin_user_id, revoked_at)`（`:83`）；`user_session` 的索引为 `uk_user_session_token(token_hash)`（`:157`）和 `idx_user_session_user(user_id, revoked_at)`（`:160`）。两表的 `last_seen_at` **都没有被任何索引引用**，因此单行 UPDATE 理论上可走 HOT 更新（无需改索引叶子），但每次仍写一条新 heap tuple 版本与 WAL、产生表膨胀与 vacuum 负担、持有目标行排他锁直至语句提交，并在连接池上多一次 checkout + 网络往返。

#### 【具体修改方案】
采用**“Rust 内存预检跳过整次 UPDATE + SQL 条件 UPDATE 兜底”双层节流**，只改 `authenticate_session` 里的这一次会话活跃时间更新：

1. **节流常量**：在 `domain/src/settings.rs` 与 `infra/src/user/service.rs`（或统一放在 domain 导出给两处用，避免两处不一致）定义 `pub const SESSION_TOUCH_INTERVAL_SECS: i64 = 30;`（默认推荐 30 秒，60 秒见 D4）。
2. **后台 `authenticate_session`（`settings/service.rs`）**：
   - SELECT 与前面各项会话有效性校验（`revoked_at`、`expires_at`、`idle_deadline`、`status`、`must_change_password`）**原封不动放在 UPDATE 之前**，校验顺序不变（未授权/过期会话依旧不写 `last_seen_at`）。
   - 把 `:485` 的无条件 UPDATE 改为：
     ```rust
     if now - row.last_seen_at >= Duration::seconds(SESSION_TOUCH_INTERVAL_SECS) {
         sqlx::query(
             "UPDATE admin_session SET last_seen_at = $2 \
              WHERE id = $1 AND last_seen_at <= $2 - interval '30 seconds'",
         )
         .bind(row.session_id)
         .bind(now)
         .execute(&self.pool)
         .await
         .map_err(db_error)?;
     }
     ```
     （`interval '30 seconds'` 中数字由常量经编译期 `concat!` 生成，或直接把 SQL 字面量写成 `'30 seconds'` 与常量注释同步并在单测断言一致；不要用运行时字符串拼接 SQL，编译期常量拼接安全无注入。）
3. **前台 `authenticate_session`（`user/service.rs`）**：
   - 给 `UserSessionRow` 增加 `last_seen_at: DateTime<Utc>` 字段，并在 `:433` 的 SELECT 列表中补上 `s.last_seen_at`（多带一个 8 字节时间戳列，**0 额外 SQL**）。
   - 过期校验（`status`、`revoked_at`、`expires_at`）保持原样不动；仅把 `:449` 的 UPDATE 包进相同的时间间隔判断：
     ```rust
     if now - row.last_seen_at >= Duration::seconds(SESSION_TOUCH_INTERVAL_SECS) {
         sqlx::query(
             "UPDATE user_session SET last_seen_at = $2 \
              WHERE id = $1 AND last_seen_at <= $2 - interval '30 seconds'",
         )
         .bind(row.session_id)
         .bind(now)
         .execute(&self.pool)
         .await
         .map_err(db_error)?;
     }
     ```
   - **不改** `mp_refresh`（`user/service.rs:491`）里撤销旧 session 时的 `last_seen_at` 更新，也不改登出时的 `revoked_at` 更新（那两条本身就不是 `authenticate_session` 的热路径更新）。
4. **为什么 SQL 条件 `WHERE last_seen_at <= $2 - interval ...` 仍要保留**（即使 Rust 已经预检）：
   - 同一用户在两个并发请求（或未来多实例）同时判定需要 touch 时，SQL 条件防止**时间更早的迟到 UPDATE 覆盖掉已经写入的更新 `last_seen_at`**（尽管这里写的时间戳 `$2 = now` 单调递增概率高，加上 SQL 谓词仍是标准的条件写保护，且万一节流窗口边界两请求相差 1ms 也能避免一次冗余 UPDATE）。
   - 若 SQL 条件拦下导致更新 0 行，PostgreSQL 不产生 tuple 新版本、不写 heap WAL，本次鉴权结果不受影响（`execute` 返回 `Ok(PgQueryResult rows_affected=0)` 不报错）。
5. **鉴权进程内缓存评估结论：明确不推荐做**（理由见等价性与风险论证末尾）。

#### 【SQL 与索引设计（含拟定迁移 up/down 草稿，只写在正文，不写入仓库）】

改造后仅 `authenticate_session` 内的 UPDATE 语句变化（无 DDL、无新索引）：

```sql
-- 后台（仅当内存判定 now - row.last_seen_at >= 30s 时执行）
UPDATE admin_session
SET last_seen_at = $2
WHERE id = $1
  AND last_seen_at <= $2 - interval '30 seconds';

-- 前台（仅当内存判定 now - row.last_seen_at >= 30s 时执行；前置 SELECT 增加 s.last_seen_at）
UPDATE user_session
SET last_seen_at = $2
WHERE id = $1
  AND last_seen_at <= $2 - interval '30 seconds';

-- 前台前置 SELECT（相比原 SQL 仅多 s.last_seen_at 一列，索引 WHERE s.token_hash = $1 不变）
SELECT s.id AS session_id, s.user_id, u.user_no, u.status, s.expires_at, s.revoked_at, s.last_seen_at
FROM user_session s
JOIN "user" u ON u.id = s.user_id
WHERE s.token_hash = $1;
```

- **不需要新增索引**：UPDATE 的 `WHERE id = $1` 使用各自主键（`admin_session_pkey(id)` / `user_session_pkey(id)`），前置 SELECT 用 `uk_admin_session_token(token_hash)` / `uk_user_session_token(token_hash)`，现有索引已是最优；给 `last_seen_at` 加索引反而会让每次 touch 无法走 HOT 更新，属于反优化，明确不加。
- **拟定迁移草稿**：本方向**无迁移文件**（`migrations/` 不需要任何新增文件）。

#### 【等价性与风险论证】
- **WAL、行锁、池占用与写放大机制**：节流前每个请求都对同一 `user_session`/`admin_session` 行执行一次 autocommit UPDATE：同一用户在小程序页面并行发 5 个请求时，5 个请求会在这同一行上依次排队抢 `FOR UPDATE` 行锁，而后台并行请求会排在 `admin_session` 行锁上，导致池连接（上限固定 32）在等锁期间被白白占用。节流后在 30 秒窗口内这些请求在 Rust 层直接跳过 UPDATE（连 SQL 往返和 `&self.pool` 获取都省掉），不再有同行行锁串行。
- **期望 UPDATE 频率量化**：每个活跃 session 的 `last_seen_at` 写入速率从 `R_session` 降为 `min(R_session, 1/X)`，全库 session UPDATE 速率上限从 `R_total` 降为 `min(R_total, N_active_sessions / X)`。例如 X=30s、50 个并发活跃后台会话时，`admin_session` 的 UPDATE QPS 上限约 `50/30 ≈ 1.7/s`（相比数百 QPS 降约 **99%**）；X=60s 时约 `≤0.83/s`。跨会话并行的 WAL/脏页/膨胀和锁等待同时下降。
- **前台会话过期安全性与误差窗口**：前台鉴权**从不读取 `last_seen_at`**（只看固定 `expires_at` 与 `revoked_at`/`status`），因此**过期语义 100% 不变、误差窗口为 0 秒**。
- **后台 `idle_deadline`（30 分钟空闲超时）安全性与误差窗口**：判定公式 `now >= row.last_seen_at + 30min` 保持不变，但 DB 中 `row.last_seen_at` 最多比真实最近一次请求时间**落后 X 秒**（因为一旦出现 `now - last_seen_at ≥ X` 的请求就会触发写库）。由此推出：
  - **绝不会延长会话寿命**：DB 记录的活跃时间只会偏旧（或等于）真实最近活跃时间，因此系统算出的空闲时长只会**高估** 0~X 秒，绝不会让已经空闲满 30 分钟的会话继续存活（安全方向保守）。
  - **误差窗口（提前过期方向）**：最坏情形下，用户最后一次请求距上次落库 `last_seen_at` 接近 X 秒、此后完全无请求，则到第 30 分钟整检查时发现 DB 里的 `last_seen_at` 已满 30 分钟，从而**比真实 30 分钟空闲提前最多 X 秒**踢出会话——即名义 30 分钟窗口实际可能落在 **29 分 30 秒 ~ 30 分钟**（X=30）或 **29 分 00 秒 ~ 30 分钟**（X=60）之间。
  - **活跃用户不会被误伤到超出容忍**：只要用户持续有请求，最迟每 X 秒就会触发一次落库，`last_seen_at` 每 ≤X 秒前进一次；由于 `X`（30/60s）远小于 `SESSION_IDLE_MINUTES`（30 分钟 = 1800s），活跃用户的 `now - row.last_seen_at` 永远远小于 1800s（最大不超过 X 秒左右），绝不会在活跃使用中被当成 30 分钟空闲踢掉。
  - 如果业务要求“一分钟都不能提前”（严格只晚不早），可以把前台内存预检条件与 SQL 条件不变、把 idle 检查改为 `now >= row.last_seen_at + Duration::minutes(30) + Duration::seconds(X)`（把误差方向反转成“最多晚 X 秒过期”）——但这同样改变了原有契约（变晚到期），且安全性上不如“宁早勿晚”保守。**本方案默认保持原检查公式、接受最多提前 X 秒**，交给 D4 拍板。
- **会话列表“最近活跃时间”展示影响**：**0**。全仓无任何 API 返回 `last_seen_at`，也不存在读取它的会话列表接口（`admin_session` 的 SELECT 只有 `authenticate_session` 这一处，登录只 INSERT；`TECH.md:92` 提到 `last_seen_at` 但未暴露为接口字段）。未来若新增展示，只需说明精度最多滞后 X 秒。
- **为什么不推荐会话鉴权进程内缓存（token → SessionInfo）**：
  1. **即时撤销契约风险**：会话失效由多处独立 SQL 写入触发——`logout`、停用账号（`:874` 附近）、修改密码撤销其他会话（`:1072`、`:1596` 附近）、角色或超管状态变化（`load_role_permissions` 实时读取）。若缓存 token 对应的会话信息，必须在所有这些点做精确的本地缓存失效；一旦遗漏任一处、或运维直接改库、或未来横向扩为多实例部署，就会出现**已登出/已改密/已停用的 token 在缓存 TTL 内继续放行**的严重安全事故，违背团队基线“会话撤销即时生效”的约定。
  2. **收益与风险不匹配**：节流 `last_seen_at` 后，鉴权本身只剩 1 条走 `token_hash` 唯一索引的单行 SELECT（非超管多 1 条小权限查询），已是非常廉价的读取，根本不值得为它承担身份认证绕过风险。

#### 【接口契约与可观察行为变化：无 / 有（具体说明）】
- **接口字段与 JSON 契约**：**无**（没有任何响应包含 `last_seen_at`，鉴权返回值 `AuthenticatedAdmin` / `MpSessionUser` 字段完全不变）。
- **可观察行为边界变化（需知悉，由 D4 确认）**：后台会话在“持续间隔请求 + 随后静置”的特定节奏下，30 分钟空闲超时可能**比原实现最多提前 30 秒（或选 60s 时提前 60 秒）**触发；前台会话 7 天过期时间、登出/改密/停用立即失效完全不变；并发同一会话请求不再因 UPDATE 同一行而明显互相阻塞（表现为延迟分布改善，属于正向变化）。

#### 【风险等级】
**低**（无 schema 变更、无鉴权结果缓存、只减少非安全判定的写频次；回滚代码即恢复每次 UPDATE）。

#### 【本地单元测试方案】
把“是否需要 touch”和“touch 后用于 idle 判定的状态转移”抽成纯函数（例如 `fn should_touch_session(now: DateTime<Utc>, last_seen_at: DateTime<Utc>, interval_secs: i64) -> bool`），单测无需连数据库：
1. **内存预检边界测试**：`now - last_seen_at` 分别为 `29.999s`、`30s`（恰好等于，用 `>=` 应为 true）、`30.001s`、`59.999s`、`60s`，验证阈值行为与设计字面一致（注意 `chrono::Duration` 比较精度为纳秒）。
2. **SQL 与参数绑定测试（不执行 SQL）**：检查代码中 SQL 常量包含 `WHERE id = $1` 和 `last_seen_at <= $2 - interval '30 seconds'`，并断言 SQL 中 interval 秒数与 `SESSION_TOUCH_INTERVAL_SECS` 字符串值一致（防止改常量忘了改 SQL 字面量）；断言 `mp_refresh` / logout 的 UPDATE 语句没有被包上时间节流条件（通过纯文本不包含或函数隔离测试保证）。
3. **前台过期与节流无关测试**：构造 `last_seen_at` 为 30 分钟前 / 5 天前、但 `expires_at` 在未来的 `UserSessionRow`，断言现有过期判断函数（提取纯函数 `check_user_session(row, now)`）依然通过且不会因 `last_seen_at` 过旧拒绝；`revoked_at` 非空或 `now >= expires_at` 时依然拒绝且**不触发 touch 分支**（用顺序标记证明 touch 只在全部校验通过后执行）。
4. **后台 `idle_deadline` 最坏误差数学性质测试**：用模拟时钟遍历 X=30 和 X=60 下各种请求时间序列（在 30 分钟内按 0.1s~X 秒间隔发请求），模拟本方案的“内存预检 + 条件 UPDATE”状态机，断言：① 任何持续间隔 `< 30min - X` 的活跃序列**永远不会**触发 `idle_deadline` 过期；② 真实最后活跃时间之后超过 `30min` 的请求**必然**触发过期（不会延长）；③ 提前触发量始终 `∈ [0, X]` 秒（验证误差窗口数学上界）。

#### 【预计改动文件列表】
- `crates/infra/src/settings/service.rs`（`authenticate_session` 条件 touch）
- `crates/infra/src/user/service.rs`（`UserSessionRow` 增加 `last_seen_at`、SELECT 补列、`authenticate_session` 条件 touch）
- `crates/domain/src/settings.rs`（导出共享常量 `SESSION_TOUCH_INTERVAL_SECS`，或两处各自定义同值常量并单测锁定）
- 无迁移文件。

---

### 方向 4 后台密码登录 Argon2id 移出事务与行锁（P1）

#### 【代码现状事实】
- `SettingsService::login`：`crates/infra/src/settings/service.rs:527-769`。
  - 入口：`phone = normalize_phone(&req.phone)`、`phone_hash = hash_phone(&phone)`、`now = Utc::now()`（`:532-534`）→ `self.pool.begin()` 开事务（`:535`）→ `SELECT u.id, u.name, u.phone_masked, u.password_hash, u.role_id, u.is_super, u.status, u.must_change_password, u.failed_count, u.locked_until, r.name AS role_name FROM admin_user u JOIN role r ON r.id = u.role_id WHERE u.phone_hash = $1 FOR UPDATE OF u`（`:536-546`）。**事务、`admin_user` 行 `FOR UPDATE` 锁和池连接从这里一直持有到分支末尾**。
  - 全部分支（已逐行核实）：
    1. **用户不存在**（`:547-559`）：`tx.rollback()` → `log_best_effort` 写 `auth.login_fail`（`NewLog::new(None, "", "", ...)`、`object_id = "unknown"`、`result=0`、`error_code="BAD_CREDENTIALS"`）→ 返回 401 `BAD_CREDENTIALS`“手机号或密码错误”（**不跑 Argon2**）。
    2. **停用** `user.status != 1`（`:560-579`）：`tx.rollback()` → `log_best_effort` `auth.login_fail`（`error_code="ACCOUNT_DISABLED"`）→ 返回 403 `ACCOUNT_DISABLED`“账号已停用，请联系超级管理员”（**不跑 Argon2**）。
    3. **锁定未到期** `locked_until > now`（`:581-598`）：`tx.rollback()` → `remaining = (locked_until - now).num_seconds().max(1)` → `log_best_effort` `auth.login_fail`（`error_code="ACCOUNT_LOCKED"`）→ `return Err(locked_error(locked_until, remaining))`（`locked_error` 在 `:2431-2438` 构造 `AppError::locked("ACCOUNT_LOCKED", "账号已锁定，请稍后再试")` 并附 details `{ locked_until, remaining_seconds }`；不跑 Argon2、不增计数）。
    4. **锁定已到期自动解锁**（`:599-630`）：`base_failed = 0`；事务内 `UPDATE admin_user SET failed_count = 0, locked_until = NULL, updated_at = $2 WHERE id = $1` → 事务内 `write_log` 写 `auth.unlock`（before 为 `user.failed_count` 与 `locked_until`，after 为 `{failed_count:0, locked_until:null, reason:"锁定到期自动解锁"}`）——**随后续事务提交生效**（注意 `write_log` 若失败 `map_err(db_error)?` 会让整个 login 提前返回并 drop 事务回滚，自动解锁也回滚）。
    5. **Argon2 校验**（`:631`）：`if !verify_password(&req.password, &user.password_hash)` —— **在事务、`FOR UPDATE` 行锁、池连接全部持有期间同步执行**！
    6. **密码错误**（`:631-704`）：`next_count = base_failed.saturating_add(1)`；
       - 若 `next_count >= MAX_LOGIN_FAILURES`（5）：事务内 `UPDATE admin_user SET failed_count = $2(MAX_LOGIN_FAILURES), locked_until = $3(now + 15min), updated_at = $4(now) WHERE id = $1` → `tx.commit()` → **先** `log_best_effort` `auth.login_fail`（`ACCOUNT_LOCKED`）**再** `log_best_effort` `auth.lock`（before `failed_count: next_count - 1, locked_until: null`；after `failed_count: 5, locked_until`）→ 返回 `locked_error(locked_until, LOCK_MINUTES * 60)`（注意这里第二参数固定传 `900`）。
       - 未达阈值：事务内 `UPDATE admin_user SET failed_count = $2(next_count), updated_at = $3(now) WHERE id = $1` → `tx.commit()` → `log_best_effort` `auth.login_fail`（`BAD_CREDENTIALS`）→ 返回 401 `BAD_CREDENTIALS`。
    7. **密码正确**（`:706-769`）：`generate_token()` → `hash_token` → `expires_at = now + Duration::hours(SESSION_TTL_HOURS)`（8 小时）→ 校验 `meta.ip` 为合法 IP（非法置 None）与 `meta.user_agent` `truncate_chars(..., 255)` → 事务内：
       - `UPDATE admin_user SET failed_count = 0, locked_until = NULL, last_login_at = $2, last_login_ip = $3::inet, updated_at = $2 WHERE id = $1`（`:718-726`）；
       - `INSERT INTO admin_session (admin_user_id, token_hash, issued_at, expires_at, last_seen_at, ip, user_agent) VALUES ($1, $2, $3, $4, $3, $5::inet, $6)`（`:727-740`，注意 `issued_at` 与 `last_seen_at` 都用 `$3 = now`）；
       - `write_log` 写 `auth.login_success`（after `{last_login_at: now, last_login_ip: ip, must_change_password: user.must_change_password == 1}`）→ `tx.commit()`（`:756-757`）。
       - 提交后依次 `self.load_role_permissions(user.role_id, user.is_super == 1).await?`（非超管 1 SQL，超管 0 SQL）、`self.build_profile(user.id).await?`（1 SQL）→ `LoginResponse { token, expires_at, must_change_password: user.must_change_password == 1, user: profile, permissions }`（`:762-769`）。
- `verify_password`（`crates/infra/src/settings/crypto.rs:145-149`）：`Argon2::default().verify_password(password.as_bytes(), &hash).is_ok()`（参数如 m=19456 KiB、t=2、p=1 从存储的 PHC `password_hash` 字符串内读取，返回 `bool`）。
- **登录限流代码现状**：**完全没有**。`crates/api/src/settings.rs:52-59` 的 `login` handler 直接 `state.settings.login(req, meta).await`，没有 IP 限流、没有账号维度滑动窗口限流，也没有 Redis 限流调用；账号侧只有密码错 5 次锁 15 分钟的计数器（且原代码在锁定分支不会继续累加失败数，对“锁定状态下的 Argon2 计算”没有 CPU 保护——反而因为已锁定不跑 Argon2，锁本身能挡住已锁定账号刷 Argon2，但未锁定账号仍可无限制跑 Argon2）。
- `SettingsService` 结构（`service.rs:373-388`）：仅 `{ pool, phone_key }`，在 `AppState` 中以 `Arc<SettingsService>` 共享（`api/src/state.rs:31`）；`SettingsService` 本身没有 `#[derive(Clone)]`，测试或其它内部若直接构造 `Self { pool, phone_key }` 需同步更新。

#### 【具体修改方案】
按题目要求的**三阶段流程**设计，同时补齐防内存/CPU DoS 的并发闸门与所有竞态兜底：

**新增字段与常量**（`SettingsService` 加字段并在 `new`（`:380`）和 `new_with_phone_key`（`:387`）两处初始化）：
- `argon2_permits: Arc<tokio::sync::Semaphore>`，初始 permit 数推荐 **`ARGON2_MAX_CONCURRENCY = 4`**（理由：宿主机 4 核，PG 容器限 2 核，后台 API 压测时主要负载在其他端点，4 个 permit 已够支撑 ~40~50 次/s 的 Argon2 吞吐（假设单次 ~80ms），足以覆盖实测峰值 25.3 次/s 并留余量，同时最坏同时占用内存 `4 × 19MiB ≈ 76MiB`，绝不可能撑爆宿主机内存）。字段用 `Arc` 包裹，即使将来给 `SettingsService` 派生 `Clone` 也共享同一个信号量。
- 排队等待上限常量 `ARGON2_ACQUIRE_TIMEOUT = Duration::from_millis(300)`（给 4 permit 时约 3.75 倍单哈希时间的排队余量，避免无限排队堆积协程/FD，也避免重试雪崩）。

**阶段 ①：事务外普通 SELECT（不占事务、不留行锁、取完即释放池连接）**
- 直接 `sqlx::query_as::<_, LoginRow>(...)` 复用原来的 SELECT 列与 `JOIN role r`（**去掉 `FOR UPDATE OF u`**），用 `.fetch_optional(&self.pool).await` 执行（在语句 `await` 完成后池连接立即归还，不要先 `pool.acquire()` 再把 `conn` 活到后面）。
- 不在这里取 `now` 做最终判定，但可用一个临时 `now1 = Utc::now()` 做**跑 Argon2 之前的快速预检（完全沿用原前三分支的业务行为）**，以避免对已停用/已锁定账号浪费 Argon2 CPU（与原行为一致，因为原代码本来也不为这三类跑 Argon2）：
  - `None`：直接走与原 `:549-558` 相同的 `log_best_effort`（`NewLog::new(None, "", "", ...).with_object("unknown", None).with_result(0, Some("BAD_CREDENTIALS")).with_meta(meta)`）并返回原 401 `BAD_CREDENTIALS`（无事务可 rollback）。
  - `user.status != 1`：走与原 `:562-578` 相同的 `log_best_effort`（`ACCOUNT_DISABLED`）并返回原 403 `ACCOUNT_DISABLED`。
  - `locked_until` 为 Some 且 `> now1`：计算 `remaining = (locked_until - now1).num_seconds().max(1)`，写相同的 `ACCOUNT_LOCKED` `log_best_effort`，返回 `locked_error(locked_until, remaining)`。
  - **注意**：若 `locked_until` 已到期（`<= now1`），阶段 ① **不写任何自动解锁 UPDATE、不写 `auth.unlock`**，直接带着 `password_hash` 进入阶段 ②，解锁动作留到阶段 ③ 行锁内原子完成（避免多事务并发重复写解锁日志，也避免白白多开一次写事务）。

**阶段 ②：在受控信号量下 `spawn_blocking` 跑 Argon2（不持连接、不阻塞 async worker、有界内存）**
```rust
let permit = tokio::time::timeout(
    ARGON2_ACQUIRE_TIMEOUT,
    self.argon2_permits.clone().acquire_owned(),
)
.await
.map_err(|_| AppError::too_many_requests("LOGIN_BUSY", "登录验证繁忙，请稍后重试"))?
.map_err(|_| AppError::internal("登录限流信号量不可用"))?; // Semaphore 被 close 时，fail-closed

let password = req.password.clone();
let password_hash = user.password_hash.clone();
let verify_result = tokio::task::spawn_blocking(move || {
    // permit 移入闭包，确保整个 Argon2 计算完成才释放名额
    let _permit = permit;
    verify_password(&password, &password_hash)
})
.await;

let password_ok = match verify_result {
    Ok(ok) => ok,
    Err(join_err) => {
        // JoinError（panic / runtime 关闭）fail-closed：
        // 不发 token、不更新 failed_count、不自动解锁，拒绝登录。
        tracing::error!(error = %join_err, "argon2 verify task failed");
        return Err(AppError::internal("登录验证失败，请稍后重试"));
    }
};
```
- 关于 `Semaphore` 需要 `tokio/sync` feature：当前 workspace 根 `Cargo.toml` 的 `tokio` features 没有显式写 `"sync"`（`tokio/sync` 目前靠依赖 feature 统一在构建时开启），实施时在 `[workspace.dependencies] tokio` 的 `features` 中显式加上 `"sync"`（不改 tokio 版本、不新增 crate，只是显式声明本 crate 直接用到的 feature）。详见方向 8 的同样说明。
- 对 `AppError::too_many_requests("LOGIN_BUSY", ...)`：该构造函数在 `domain/src/product/error.rs:76-78` 已存在（`ErrorKind::TooManyRequests`），在 `asset/service.rs:619` 已有使用先例。**这会新增一种仅在极端登录洪峰超过闸门排队能力时出现的可重试错误**（HTTP 429，若 API 层对 429 统一要求 `Retry-After` 响应头则在 handler 映射处补 `Retry-After: 1`），正常 60 个不同账号 VU2~20 的压测（峰值 25.3 次/s）在 4 permit 下不会触发；是否需要此 429 行为由 **D5** 拍板（备选见 D5 的 503 方案）。
- **保留阶段 ① 的廉价预检对防 DoS 的意义**：如果没有阶段 ① 的 `locked_until`/`status` 预检，攻击者只要知道某个已锁定账号的手机号，就能持续向它发送错误密码请求，每次都强制服务器分配 19MiB 并跑 Argon2，把账号锁变成“锁了还在烧 CPU”的 DoS 放大器；阶段 ① 先挡下锁定中和停用的请求，再用 Semaphore 给正常未锁定请求的 Argon2 限流，双层防护。

**阶段 ③：短事务重新 `SELECT ... FOR UPDATE` 复核最新状态并原子落库**
1. `let mut tx = self.pool.begin().await.map_err(db_error)?;`
2. 执行**与阶段 ① 相同列和 JOIN 的 `SELECT ... WHERE u.id = $1 FOR UPDATE OF u`**（按阶段 ① 拿到的主键 `user.id` 锁定，避免手机号被并发换绑导致的查找歧义；`u.id` 是 PK），拿到锁定的最新 `user` 行。
3. **在拿到 `FOR UPDATE` 行锁之后重新取时间 `let now2 = Utc::now();`**：后续所有锁定比较、自动解锁时间、`locked_until` 新锁截止时间、`expires_at`、`issued_at`、`last_seen_at`、`last_login_at`、`updated_at`、成功日志的 `last_login_at` 全部统一用 `now2`（保证会话有效期和锁定期从哈希+排队之后完整计算，不被哈希和锁等待时间吞掉）。
4. 按以下严格顺序做兜底复核（每一步与原分支的输出格式一致）：
   - **用户已被并发删除**（`None`）：`tx.rollback().await.ok()` → 按原用户不存在分支写 `log_best_effort` 并返回原 401 `BAD_CREDENTIALS`。
   - **停用兜底** `user.status != 1`（哈希期间被管理员禁用）：`tx.rollback().await.ok()` → 写 `ACCOUNT_DISABLED` `log_best_effort` → 返回原 403 `ACCOUNT_DISABLED`（**即使阶段 ② 密码正确也绝不放行**）。
   - **哈希期间被他人锁定** `locked_until` 为 Some 且 `> now2`：`tx.rollback().await.ok()` → `remaining = (locked_until - now2).num_seconds().max(1)` → 写 `ACCOUNT_LOCKED` `log_best_effort` → 返回 `locked_error(locked_until, remaining)`（**不再次累加 `failed_count`**，与原“锁定未到期”分支一致）。
   - **锁到期自动解锁**（若此时 `locked_until` 为 Some 且 `<= now2`）：在③事务内执行原 `:601-629` 的 `UPDATE admin_user SET failed_count = 0, locked_until = NULL, updated_at = $2` 和 `write_log` `auth.unlock`（before 用③最新 `user.failed_count` 和最新 `locked_until`，after 同原格式），`base_failed = 0`；否则 `base_failed = user.failed_count`。
     - **防重复 unlock 日志**：由于 `SELECT FOR UPDATE` 串行化，第一个进入③的事务解锁后已把 `locked_until` 写为 NULL 并提交；排在它后面的并发请求在 `SELECT FOR UPDATE` 处等它提交后才读到最新行，`locked_until` 已是 NULL（或已被该请求的新失败重新设为未来的新锁时间 `> now2`），因此**不会再次进入自动解锁分支、不会重复写 `auth.unlock` 日志**！
   - **改密兜底（哈希期间密码已改/被重置）**：比较③刚读到的 `user.password_hash` 与阶段 ② 用的 `password_hash`：
     - 若**不相等**（PHC hash 每次生成带随机盐，任何重新 hash 字符串都变；字符串相等即证明未改密）：说明阶段 ② 校验的是旧密码哈希的结果，不能代表对新哈希的结果。
       - 处理（fail-closed 且不冤枉计数）：`tx.rollback().await.ok()`（如果本次③刚做了自动解锁，一并回滚也无副作用——下次请求阶段①/③会重新执行解锁；避免留下未验证的新状态），**不修改 `failed_count`**（既不误伤用户刚改完密码后的尝试次数，也不给攻击者借“改密窗口”绕过计数的机会——改密本身需要已通过鉴权的改密权限），写一条 `log_best_effort` `auth.login_fail`（外部 `error_code` 仍用 `"BAD_CREDENTIALS"`，保证外部日志枚举不变；日志 `object_id` 等与原一致）→ 返回原 401 `BAD_CREDENTIALS`。用户拿新密码重试即可。
   - **哈希一致时按 `password_ok` 执行原分支**：
     - `!password_ok`：`next_count = base_failed.saturating_add(1)`，按原 `:633-678` 或 `:679-704` 执行 UPDATE（`now` 换成 `now2`）、`tx.commit()`、`log_best_effort`（顺序与原完全一致：先 login_fail 后 lock；未锁阈值则只写 login_fail）、返回相同错误（`locked_error(locked_until, LOCK_MINUTES * 60)` 或 401 `BAD_CREDENTIALS`）。
     - `password_ok`：在③事务内按原 `:706-757` 执行 `generate_token` / `hash_token`、`UPDATE admin_user`、`INSERT admin_session`（`expires_at = now2 + Duration::hours(SESSION_TTL_HOURS)`）、`write_log` `auth.login_success`、`tx.commit()`。提交后用**③最新读到的** `user.role_id`、`user.is_super == 1`（**不用阶段 ① 的旧值**）调 `load_role_permissions` 和 `build_profile(user.id)`（避免哈希期间角色/超管标记被改后下发过期权限快照），返回 `LoginResponse`（`must_change_password` 也用③最新 `user.must_change_password == 1`）。
   - **并发同账号输错密码会不会丢计数？**
     - 不会。虽然两个并发请求在阶段 ① 都读到了 `failed_count = 2`，也都跑了 Argon2，但在阶段 ③ 它们必须**竞争同一行的 `SELECT ... FOR UPDATE`**：
       - 请求 A 先拿锁，在③内部重新读到 `failed_count = 2` → 写 3 → 提交释放锁；
       - 请求 B 在 `SELECT FOR UPDATE` 阻塞等待 A 提交，**PostgreSQL 在 READ COMMITTED 下 `SELECT FOR UPDATE` 在锁等待结束后会对最新已提交版本重新评估条件并返回最新行**（PG 的 EvalPlanQual 机制保证读到的是提交后的新版本 `failed_count = 3`）→ B 算出的 `base_failed = 3`，写 `3 + 1 = 4` → 提交。
     - 因此失败计数严格串行递增 `2→3→4`，**绝不丢计数、不放宽 `MAX_LOGIN_FAILURES = 5`**。即使第 5 次失败是由 B 触发，`next_count >= 5` 分支会基于最新行把账号锁在 `now2 + 15min`，与串行执行结果一致（如果 A 已经把账号锁住导致 `locked_until > B 的 now2`，B 会落入上面的“已锁定兜底”分支直接返回 `ACCOUNT_LOCKED` 并写 `auth.login_fail(ACCOUNT_LOCKED)`——这也是原串行代码在“第 5 次失败后第 6 次请求到达”时的真实行为！所以并发 6 次请求在③串行化后与**串行执行 6 次登录的最终 `failed_count`/`locked_until`/锁状态完全一致**，这是最强的等价性证明！）。

**现有登录限流代码现状补充结论**：
- 代码内没有任何 `/admin/auth/login` 的请求频率限流；本次方案通过 `Semaphore(4)` + 300ms 有界排队限制的是**同时在跑的 Argon2 计算数**（保护内存与 CPU 不被打爆、同时限制已锁定账号在①被拦下），它**不是** IP 或账号频率封禁。是否另加 IP/设备级 Redis 登录限流属于安全加固新需求，建议另行单独立项决策，不在本次性能修复中混入。

#### 【SQL 与索引设计（含拟定迁移 up/down 草稿，只写在正文，不写入仓库）】

阶段 ① SQL（`&self.pool` 执行，无 `FOR UPDATE`、无事务）：
```sql
SELECT u.id, u.name, u.phone_masked, u.password_hash, u.role_id,
       u.is_super, u.status, u.must_change_password, u.failed_count, u.locked_until,
       r.name AS role_name
FROM admin_user u
JOIN role r ON r.id = u.role_id
WHERE u.phone_hash = $1;
```

阶段 ③ SQL（短事务 `tx` 内，按 `u.id` 主键锁定，拿到行锁后取 `now2`）：
```sql
SELECT u.id, u.name, u.phone_masked, u.password_hash, u.role_id,
       u.is_super, u.status, u.must_change_password, u.failed_count, u.locked_until,
       r.name AS role_name
FROM admin_user u
JOIN role r ON r.id = u.role_id
WHERE u.id = $1
FOR UPDATE OF u;
```

阶段 ③ 内的 UPDATE / INSERT 语句**逐字复用原 SQL 文本**（自动解锁 UPDATE、`failed_count` 更新 UPDATE、锁定 UPDATE、成功 UPDATE、`INSERT INTO admin_session`），只是绑定的时间参数从原 `now` 改为哈希后重新取得的 `now2`，并在 `password_hash` 比对不一致分支不执行任何 UPDATE 直接 rollback。

**索引与迁移**：
- 阶段 ① 的 `WHERE u.phone_hash = $1` 依赖现有 `admin_user` 唯一索引 **`uk_admin_phone_hash ON admin_user (phone_hash)`**（权威定义 `migrations/20261224180000_create_settings_module.up.sql:65`），点查定位极快；阶段 ③ 复核用主键 `WHERE u.id = $1 ... FOR UPDATE OF u`（`admin_user_pkey`），本方向不新增任何数据库索引。
- 本方向**无任何 DDL 迁移文件**。网络/DB 开销对比：单次登录尝试在原方案是 1 条 `SELECT FOR UPDATE`（事务内），新方案是 2 条 SELECT（①无锁 + ③ FOR UPDATE）→ **多 1 次轻量索引点查**（亚毫秒级内网 RTT），换来的是哈希全程 **0 池连接占用、0 行锁占用、0 worker 线程阻塞**。

#### 【等价性与风险论证】
- **哈希耗时期间外部状态变化的兜底汇总**（全部在③行锁内重新检查）：
  - 他人已锁定该账号 → `locked_until > now2` 分支拒绝（`ACCOUNT_LOCKED`），不重复累加、不重复发 `auth.lock`。
  - 他人已停用该账号 → `status != 1` 分支拒绝（`ACCOUNT_DISABLED` 403），不放行。
  - 他人已删除该账号 → `None` 分支拒绝（`BAD_CREDENTIALS` 401）。
  - 他人已改密/重置密码 → `password_hash` 字符串不一致 → fail-closed 拒绝（`BAD_CREDENTIALS` 401），不计失败数、不基于旧哈希放行。
  - 账号角色/`is_super` 在哈希期间被改 → 阶段③及提交后构造响应时使用③最新读到的 `role_id`/`is_super`/`must_change_password` 生成 `permissions`/`profile`/`must_change_password`，不返回过期角色快照。
  - 锁定期恰在哈希期间到期 → ③以 `now2` 重新比较：若哈希开始时锁定未到期（①放行后时间跨过到期点）且③ `locked_until > now2` 才拒，若已 `<= now2` 则按“锁定到期自动解锁”正常处理（与原逻辑在 `now` 时刻比较 `locked_until` 的规则一致，只是比较时间点推迟到真正做判定的事务时刻，更合理）。
- **失败计数与锁阈值并发等价（最重要）**：同一账号的并发请求最终都通过 `FOR UPDATE` 在③串行执行判定。因为哈希结果与哈希值字符串绑定（`password_hash` 未变时 `password_ok` 对该次尝试的密码确定性成立），一组并发尝试在③的最终状态与按某种串行顺序依次执行原登录逻辑的状态**收敛一致**（锁已触发后的后续请求落入“已锁定”分支与串行行为一致），不会丢失败计数，也不会放宽 5 次锁定阈值。
- **时间一致性**：`now2` 在③拿到 `FOR UPDATE` 行锁后立即采集，用于 `expires_at`（完整 8 小时 TTL）、`issued_at` 与 `last_seen_at`（与 `expires_at` 起点一致）、`last_login_at`、锁 `locked_until`、自动解锁 `updated_at`、日志时间，保证内部自洽且不被哈希耗时侵蚀。
- **事务边界与日志可观察性差异（刻意保留原样）**：
  - 原 `auth.unlock` 和 `auth.login_success` 在事务内通过 `write_log` 写入（失败会导致整个事务回滚），本方案保持它们在③事务内 `write_log` 并随 commit 提交。
  - 原失败类日志（`auth.login_fail`、`auth.lock`）在事务 commit/rollback 之后通过 `log_best_effort` 写（失败只记内部错误不影响登录返回），本方案也保持 commit/rollback 之后写，且保持“锁定分支先 login_fail 后 lock”的顺序。
  - 用户不存在时的日志字段（`actor_id=None, actor_name="", actor_role="", object_id="unknown"` 等）原样保留。
  - **唯一新增可观察行为**：极端并发超过 Argon2 Semaphore 排队能力（4 permit 等待超 300ms）时，可能返回 `LOGIN_BUSY`（429）而不是排队后返回 `BAD_CREDENTIALS`（或由 D5 选 503/继续有限等待方案）。这是防止 OOM/CPU 打满必须有意的背压保护，默认参数下正常 60 账号压测不触发。
- **预期收益与诚实边界**：
  - **确定性收益**：哈希期间不占用 32 连接池中的连接、不持有 `admin_user` 行锁（管理员在哈希期间改密码/禁用账号不再需要等 Argon2 跑完）、不再用同步 Argon2 阻塞 Tokio async worker 线程（对混合负载下其他接口的 P95/P99 帮助最大）；背压上限把最坏 Argon2 并发内存锁死在 `permits × ~19MiB`（4 permits 约 76MiB），即使遭遇登录暴力破解洪水也不会把宿主机 5GB 可用内存打穿或耗尽进程 FD（每个等待请求只是纯内存 Future，不持有 DB 连接，不额外开文件句柄）。
  - **吞吐预期**：60 个不同账号分散请求本来就没有跨账号 `admin_user` 行锁竞争，吞吐瓶颈主要是同步 Argon2 占住 async worker 和 CPU/内存带宽。移入 `spawn_blocking` 后不阻塞 I/O worker，实测 API CPU 可从 2.2 核更高地利用可用核心；但 Argon2 每次计算的 CPU/内存带宽成本**并未减少**，纯登录吞吐提升幅度取决于宿主机可用 CPU 与 permit 数（4 permits 理论哈希吞吐上限约 50/s，如果单次哈希 ~80ms），**不要对“登录单独压测吞吐翻倍”做硬承诺**；混合负载下其他接口不再被登录哈希卡住是更确定的收益。
  - 顺带保留原安全特性说明：原代码对“手机号不存在”不跑 Argon2 直接返回（存在响应时间侧信道，可区分已注册手机号），本方案保留原分支行为以不改变外部错误码/契约；若安全岗后续要求消除时间枚举侧信道，可对不存在用户用固定 dummy hash 跑一次 Argon2（属安全行为调整，需另提决策，不在本次混入）。

#### 【接口契约与可观察行为变化：无 / 有（具体说明）】
- **常规路径（包括错误密码、锁定、解锁、停用、成功登录的返回结构/错误码/文案/`LoginResponse` 字段）**：**无**变化；`expires_at` 仍等于服务端判定时刻 + 8 小时（只是判定时刻因哈希移出事务而自然后移了 Argon2 耗时本身，原本成功后 `now` 是事务开始前取的，反而原实现会话 TTL 被 Argon2 耗时吃掉了几十毫秒，新实现更精确完整）。
- **极端过载下新增的可能响应（需 D5 拍板）**：并发 Argon2 超过 Semaphore 容量且排队超 300ms 时，返回 HTTP 429（或 D5 选定的状态码）`LOGIN_BUSY`“登录验证繁忙，请稍后重试”（带 `AppError` 标准 JSON 错误结构，不改其他成功/失败结构）。
- 内部审计细节：`auth.unlock` 日志在③提交前与③其它写同一事务，发生概率与触发条件与原一致；自动解锁时刻使用哈希后的时间，非常微小的审计时间戳偏移（几十毫秒级）属正常业务时间戳精度变化。

#### 【风险等级】
**中**（涉及登录状态机、锁与计数并发语义、事务内外日志原子性差异；无 schema 迁移，代码可整体回滚。要求上线前必须通过本地单元测试 + 隔离库并发集成测试验证不丢计数、不重复解锁、锁定后绝不发 token）。

#### 【本地单元测试方案】
两层：**纯状态机/流程编排单测（完全不依赖数据库，本地 `cargo test` 必跑）** + 列出后续在获准隔离库执行的集成验证项（本次不执行）。

为便于无 DB 单测，建议把“给定阶段①快照、`password_ok`、阶段③锁内最新行，计算阶段③应采取的动作”抽成一个**纯决策函数**：
```rust
enum Stage3Action {
    UserMissing,
    Disabled,
    StillLocked { locked_until: DateTime<Utc>, remaining: i64 },
    VerifyByHashMismatch { auto_unlock: Option<UnlockTransition> }, // 不采用，见下：hash 不等直接整体回滚
    PasswordMismatch { auto_unlock: Option<UnlockTransition>, next_count: i16, lock_until: Option<DateTime<Utc>> },
    PasswordOk { auto_unlock: Option<UnlockTransition> },
}
```
（更清晰的做法：`fn decide_stage3(initial_hash: &str, password_ok: bool, latest: Option<&LoginRow>, now2: DateTime<Utc>) -> Stage3Decision`，返回枚举 `Reject{kind: RejectKind, unlock_to_commit: bool, failed_count_update: ...}` / `FailPassword{...}` / `Succeed{...}`，login 函数只负责按该决策执行事务和日志，单测直接对决策函数做全组合断言，再在编排层做轻量 mock 测试验证 Semaphore/spawn_blocking 行为。）

1. **决策函数全分支单测（纯内存）**：
   - 覆盖 `latest = None`、`status=0`、`locked_until = now2 + 10s`（含 `remaining` 向下取整 `.num_seconds().max(1)` 边界，如差 0.5s 时 remaining = 1）、`locked_until = now2`（恰好到期边界：`locked_until > now2` 为 false，应进入自动解锁分支！与原 `:582` 一致）。
   - 覆盖自动解锁前 `failed_count` 是 5、3 等值时 `base_failed` 重置为 0，再失败 1 次 `next_count` 应为 **1** 而不是 6。
   - 覆盖 `next_count` 为 4 → 5（达到 `MAX_LOGIN_FAILURES=5` 应触发 `lock_until = now2 + 15min`、`failed_count` 写 5）；5 在仍锁定时不会进入失败累加（被 StillLocked 拦截）。
   - 覆盖 `password_ok = true` 但 `latest.password_hash != initial_hash` → 决策为拒绝（`BAD_CREDENTIALS`）且**不更新 failed_count、不放行**。
   - 覆盖 `password_ok = true` 但 `latest.status = 0` / `locked_until > now2` → 对应拒绝分支，绝不生成 `Succeed`。
2. **并发不丢计数的纯内存串行化模拟测试**：用同一个 `Arc<std::sync::Mutex<i16>>` 模拟数据库行锁保护的 `failed_count` 存储，启动 N 个任务模拟“读阶段①旧快照（都读到 2）→ 各自异步 delay 不同时间模拟 Argon2 → 进入模拟③（lock mutex，用锁内最新值调用同一个 `decide_stage3` 计算 `next_count` 并写回）”，断言最终 `failed_count` 精确等于触发锁定阈值后的值且**任何一次写回都不是基于过期快照算出的覆盖值**（跟踪每次提交前值序列，断言非锁定序列单调递增无回退）。
3. **Semaphore + spawn_blocking 真实执行测试（不连 DB）**：
   - 在 tokio runtime 测试中构造 `SettingsService` 的哈希执行辅助函数（抽成独立私有 `async fn verify_argon2_bounded(&self, password: String, hash: String) -> Result<bool, AppError>`），用 `hash_password` 生成测试哈希（测试可用低成本 Argon2 参数或默认参数跑少量次数控制耗时）。
   - 测试正确密码返回 `Ok(true)`、错误密码返回 `Ok(false)`。
   - 把信号量容量设为 **1**，用一个长时间占住 permit 的任务先占住 permit，再并发发起多个 `verify_argon2_bounded`，断言：① 同时处于执行中的闭包计数峰值**不超过 1**（闭包内用 `AtomicUsize` 自增/自减记录最大并发数）；② 超过 300ms 排队上限的请求在合理时间内返回 `Err`（`LOGIN_BUSY`）而不是无限挂起；③ 一旦前一个哈希完成释放 permit，后续请求能够正常获取并返回 `Ok`（不会因超时残留 permit 泄漏——验证 `acquire_owned()` 超时分支不会占住名额）。
   - **panic fail-closed 测试**：抽取一个可传入闭包的泛型 helper `run_bounded_blocking<F, T>(&self, f: F)`（内部跑 `spawn_blocking`），单测传入 `|| panic!("boom")` 闭包，断言返回 `Err`（映射为内部错误而非 panic 传播、不崩溃测试进程），验证 `JoinError` 分支 fail-closed 不 panic、不放行。

以下属于需要数据库的集成测试（**本次未执行**，仅作为实施后在获准隔离库跑的验收建议）：
- 隔离 PG 上同时启动 20 个同账号错误密码登录，断言最终 `failed_count` 恰好累加（或按 5 锁定后的实际串行语义达到精确预期）且 `auth.unlock` 在到期解锁场景只写一次；并发“登录哈希中禁用账号/改密”断言不签发有效 token。

#### 【预计改动文件列表】
- `crates/infra/src/settings/service.rs`（`SettingsService` 增加 `argon2_permits` 字段并在两处构造函数初始化；`login` 改为三阶段 + 纯决策函数 + `verify_argon2_bounded`）
- `crates/domain/src/settings.rs`（或 `settings/service.rs` 内私有常量：`ARGON2_MAX_CONCURRENCY`、`ARGON2_ACQUIRE_TIMEOUT` 等）
- `Cargo.toml`（workspace `tokio` features 显式补 `"sync"`；若 API 层需给 `LOGIN_BUSY` 429 加 `Retry-After` 响应头，涉及 `crates/api/src/settings.rs` 的 `login` handler 错误映射处小改）
- 无迁移文件。

---

### 方向 5 下单限购锁与 SQL 往返（P1，高风险区）

#### 【代码现状事实】
- 主流程 `OrderService::mp_create_order`：`crates/infra/src/order/service.rs:640-984`，连接与事务边界（已逐行核准）：
  - `:647` 在拿连接之前先调 `self.distributor.resolve_distributor(user_id).await?`；生产 `api/src/state.rs:148` 注入 `SqlDistributorResolver`（`distribution/gateway.rs:328-337`），执行 1 条 `SELECT parent_id FROM distributor_relation WHERE user_id = $1`（`NoDistributorResolver` 为 0 SQL）。
  - `:650` **只 `self.pool.acquire()` 一次**得到 `conn`（全程单连接，不二次取池连接跑主事务）；`:652` 在 `BEGIN` **之前**调 `ensure_terms_accepted_on(&mut conn, user_id)`（`decoration/terms.rs:201-207` → `pending_terms_for_user_on:165-193`：先 1 SQL `SELECT ... FROM terms_version WHERE status='current'`，若当前条款非空再 1 SQL `SELECT version_id FROM terms_consent WHERE user_id=$1 AND version_id=ANY($2)`，正常 2 SQL，失败直接返回不开事务）。
  - `:653` `conn.begin()` 开启主事务 `tx`；`:654-659` 执行 `create_key` 咨询锁 `SELECT pg_advisory_xact_lock(hashtext($1)::bigint)`（key 为 `"order:create:{create_key}"`）；`:660` **事务内**执行 `Self::fetch_order_by_create_key(&mut tx, &create_key)`（命中则 commit、释放 `conn` 并返回 `build_order_detail`；**事务外没有幂等预查**）。
  - `:666-678` `sku_rows` 查询 `WHERE s.id = ANY($1)` 在 **`tx` 内**执行；`:682-707` 用 `sku_by_id.remove(&input.sku_id)` 逐条消费 SKU → **同一请求内重复传同一个 `sku_id` 会在第二条报 `SKU_NOT_FOUND`**，因此 `lines` 中 `sku_id` 互不相同，记 `K = lines.len()`（= distinct SKU 数）。
  - `:719-727` 构造 `BTreeMap<i64, (i64, i64)> product_requested`（key 为 `product_id`，升序；value 为 `(请求总件数 i64, 首个 sku_id)`），`P = product_requested.len()`（distinct 商品数），`:728` 对**全部 `P` 个 `product_ids`** 调 `lock_purchase_limit_products`（含 `purchase_limit == 0` 的商品），`:729-751` 对每个 `limit > 0` 的商品调 `occupied_purchase_qty`（设这样的商品有 `L` 个，`0 ≤ L ≤ P ≤ K`）。
  - 后续事务内固定步骤：查地址 `:753-763`（1 SQL）→ 查昵称 `:765-770`（1 SQL）→ `next_doc_no(&mut tx, "HP", 8, now)` 生成 `order_no` `:772`（`service.rs:135-158` 执行 `SELECT nextval('order_no_seq')`，1 SQL）→ 报价 `:801-804`（`self.marketing_internal` 为 `Some` 时 `quote_contract_on(&mut tx, ...)`，为 `None` 时 `self.marketing.quote` HTTP）→ 按 `sku_id` 升序循环 `lock_stock_on` `:819-842` → `INSERT INTO orders` `:844-865` → 循环逐条 `INSERT INTO order_item` `:880-905` → `INSERT INTO order_address` `:907-925` → `clear_ordered_items_on` `:929-940` → `insert_order_log` `:954-978` → `:980` `tx.commit()` → `:981` `drop(conn)` 归还连接。
- 限购锁与占用查询函数（`crates/infra/src/cart/limit.rs`，行号已核准）：
  - `purchase_limit_lock_key`（`:14-16`）：`format!("purchase_limit:{user_id}:{product_id}")`；`lock_purchase_limit_product`（`:33-45`）执行 1 条 `SELECT pg_advisory_xact_lock(hashtext($1)::bigint)`。
  - `lock_purchase_limit_products`（`:19-31`）：复制 slice 排序 + dedup 后**循环逐个调用** `lock_purchase_limit_product`（N 个 distinct 商品 N 次 SQL），内部不查 `product.purchase_limit`，不区分限购/不限购。
  - `occupied_purchase_qty`（`:52-69`）：`SELECT COALESCE(SUM(GREATEST(oi.qty - oi.refunded_qty, 0)), 0)::bigint FROM order_item oi JOIN orders o ON o.id = oi.order_id WHERE o.user_id = $1 AND oi.spu_id = $2 AND o.status IN ('pending_pay', 'paid', 'shipped', 'completed')`，读出 `i64` 后 `.clamp(0, i32::MAX as i64) as i32`。
  - `occupied_purchase_qty_map`（`:72-91`）：同样 SELECT 与状态过滤，但 WHERE **没有 `oi.spu_id` 过滤**，`GROUP BY oi.spu_id` 聚合该用户全部历史购买商品，逐行 `.clamp(0, i32::MAX as i64) as i32` 插入 `HashMap<i64, i32>`；某商品无匹配行时 map 中无该 key（不是值为 0 的 key）。
- 全部调用方检索结果：
  - `lock_purchase_limit_products` 调用方 2 处：`order/service.rs:728`（下单）与 `cart/service.rs:907`（购物车合并）；`lock_purchase_limit_product` 调用方 2 处（除 `_products` 内部）：`cart/service.rs:466`（加购）和 `cart/service.rs:638`（改量）。
  - `occupied_purchase_qty` 非定义调用方 4 处：`order/service.rs:736`（已在 `if limit > 0` 内）、`cart/service.rs:507`（加购，`:506` 已读 `purchase_limit = sku.purchase_limit`，但结果 `purchased_qty` 会写入响应 `:562, :600`）、`cart/service.rs:652`（改量，`:651` 已读 `purchase_limit`，同样写入响应）、`cart/service.rs:962`（合并，`occupied` 只在 `:966-968` 的 `if purchase_limit > 0` 分支内使用）。
  - `occupied_purchase_qty_map` 非定义调用方**只有 1 处**：`cart/service.rs:227`（`resolve_cart_on` 购物车组装），在 `:315-319` 以 `occupied_map.get(&temp.product_id).copied().unwrap_or(0).max(0)` 取值并写入 `CartItemView.purchased_qty`（`:356`）；`rows` 在 `:231` 被 move 消费，`row.product_id` 类型为 `Option<i64>`（`:233` `unwrap_or(0)` 得 `temp.product_id`）。
- 库存锁与下单后处理：
  - `mp_create_order` 在 `:822-842` 按 `sku_id` 升序循环调 `self.inventory_service.lock_stock_on(&mut tx, None, Self::inventory_request(&order_no, line.sku.sku_id, line.qty))`（`inventory_request` 在 `service.rs:101-108` 传 `idempotency_key: None`）。
  - `lock_stock_on`（`inventory/internal.rs:102-193`）成功路径每 SKU **5 SQL**：① `lock_idempotency_key`（咨询锁，键 `lock:{order_no}:{sku_id}`，`:59-66`）→ ② `replay_internal_ledger`（按 `idempotency_key` 查 `inventory_ledger`）→ ③ `ensure_active_sku`（`SELECT id FROM sku WHERE id = $1 AND deleted_at IS NULL`，`inventory/service.rs:134-139`）→ ④ 原子条件 `UPDATE inventory_balance SET locked = locked + $2, version = version + 1, updated_at = $3 WHERE sku_id = $1 AND on_hand - locked >= $2 RETURNING on_hand, locked`（**只加 `locked`、不扣 `on_hand`**）→ ⑤ `insert_ledger`（`INSERT INTO inventory_ledger ... RETURNING ...`，`inventory/service.rs:198-221`）。库存不足（④ 返回 None）时再做第二次 `replay_internal_ledger` 和一次 `load_balance`（`SELECT ... FROM inventory_balance WHERE sku_id = $1`）才返回 `internal_insufficient`（`:137-149`）。
  - 主事务提交后（`:980` commit、`:981` drop `conn`）：`:982` `record_inventory_logs`（`service.rs:110-114` 循环调 `inventory_service.record_operation_log` → `operation_log.record` 网关；下单传 `operator_id=None` → `OperationLogEntry.operator_id = 0`（`internal.rs:174`）→ `SqlOperationLogGateway::record`（`settings/gateway.rs:22-37`）跳过 `admin_user` 查询，每条日志在池上独立 autocommit 执行 **1 条 INSERT `operation_log`**，失败仅 warn，K 个 SKU 共 **K 次独立 INSERT/WAL commit**）；`:983` `build_order_detail(order.id, false)`（`service.rs:1118-1210` 重新 `self.pool.acquire()` 取连接，顺序执行 **8 条 SELECT**：订单主表、明细、地址、支付、退款、物流、订单日志、售后；`admin=false` 不执行 `:1205` 的 `load_user_brief`）。

#### 【具体修改方案】

**推荐收益最确定、风险最低的 2 个核心改动（外加 2 个顺手零风险小项）**：

**改动 1：只为 `limit > 0` 的商品加限购锁，并用带商品过滤的批量 `occupied` map 替代逐条查询（下单 + 购物车统一口径）**
- 下单 `mp_create_order`（`order/service.rs:718-751`）：
  - `product_requested` 是 `BTreeMap<i64, (i64, i64)>`，keys 按 `product_id` 天然升序。注意：`purchase_limit` 在 `sku_rows`（`SkuSnapshotRow`）里，`lines` 构造时 `sku_by_id.remove` 已把 `SkuSnapshotRow` move 进 `lines[*].sku`；可从 `lines` 构建一次 `BTreeMap<i64, i64> product_limit`（`product_id -> purchase_limit`，同一 `product_id` 只出现一次，因为重复 `sku_id` 已被拦截且同一 SPU 下 SKU 共享 `p.product_id` 对应的 `p.purchase_limit`）或直接遍历时用 `lines.iter().find(|l| l.sku.product_id == *product_id).map(|l| l.sku.purchase_limit).unwrap_or(0)`（与原 `:730-734` 完全同一逻辑，零新增查询）。
  - 构造 `limited_product_ids: Vec<i64>` = `product_requested.keys()` 中对应 `purchase_limit > 0` 的 `product_id`（已升序）。调 `lock_purchase_limit_products(&mut tx, user_id, &limited_product_ids)`（内部仍 sort + dedup 保底）；`limited_product_ids` 为空时循环 0 次 → **0 条锁 SQL**。
  - `occupied` 查询：当 `limited_product_ids` 非空时调用一次改造后的 `occupied_purchase_qty_map(&mut tx, user_id, &limited_product_ids)` 得到 `HashMap<i64, i32>`，后续循环用 `occupied_map.get(product_id).copied().unwrap_or(0)`（外层保留原 `if limit > 0` 判断与原 `purchase_limit_exceeded` 报错参数 `limit, occupied, requested, ...` 一字不变）；`limited_product_ids` 为空时不查库（0 条 occupied SQL）。
- `occupied_purchase_qty_map` 签名改造（`cart/limit.rs:72-91`）：
  - 改为 `pub(crate) async fn occupied_purchase_qty_map(conn: &mut PgConnection, user_id: i64, product_ids: &[i64]) -> Result<HashMap<i64, i32>, AppError>`（原函数可见性为 `pub(crate)`，保持原可见性；非定义调用方全仓只有 `cart/service.rs:227` 一处）。
  - **开头空集合短路**：`if product_ids.is_empty() { return Ok(HashMap::new()); }`（0 SQL）。
  - SQL 在原 WHERE 中**加上 `AND oi.spu_id = ANY($2)`**（`$1` 绑 `user_id`，`$2` 绑 `&ids: &[i64]`），保留原状态列表、`SUM(GREATEST(oi.qty - oi.refunded_qty, 0))`、`COALESCE(...,0)::bigint`、`GROUP BY oi.spu_id` 与 `.clamp(0, i32::MAX as i64) as i32`。
  - 更新唯一现有调用方 `cart/service.rs:227`（`resolve_cart_on`）：在 `:227` 之前、`:231` `for row in rows` move 消费之前，先从 `rows` 收集 `let cart_product_ids: Vec<i64> = rows.iter().filter_map(|r| r.product_id).collect::<std::collections::BTreeSet<_>>().into_iter().collect();`（**包含购物车内所有商品，不能只传 `limit > 0` 商品**，因为 `:315-319` 对 `purchase_limit == 0` 的行也会把 `occupied_map` 查出的 `purchased_qty` 写进 `CartItemView.purchased_qty`！）。传全部购物车非 NULL `product_id` 后，每个 `temp.product_id` 若来自非 NULL `row.product_id` 就必在 `cart_product_ids` 内；若 `row.product_id` 为 NULL，则 `temp.product_id = 0`（`:233`），而 `oi.spu_id` 外键不可能为 0，新旧两版 `occupied_map.get(&0).unwrap_or(0)` 都为 0 → **对购物车每一行返回值严格相等**。
- 购物车写路径的取舍（已核实源码，明确区分“可省锁”与“不可省查询”）：
  - **加购（`:466, :507`）与改量（`:638, :652`）**：`sku` 在加锁前已加载（`:457` / `:632`），`sku.purchase_limit` 在锁前已知；但 `occupied_purchase_qty` 的结果 `purchased_qty` 会作为字段 `CartItemMutationResponse.purchased_qty` 原样返回给前端（`:562, :600`），**因此这两处绝不能跳过 `occupied_purchase_qty` 查询（否则 `limit==0` 时响应里的 `purchased_qty` 会从真实占用数变成 0，破坏契约）**。锁 `lock_purchase_limit_product` 本身在这两处也可以保留不动（保守推荐：本批购物车加购/改量完全不改，避免影响 `purchased_qty` 或任何并发语义）。
  - **合并（`cart/service.rs:907, :962`）**：可选把 `:902` 收集 `product_ids` 改为只在 `sku.purchase_limit > 0` 时 push（`sku_details` 仍保留全部明细），并把 `:962` 改为 `let occupied = if purchase_limit > 0 { occupied_purchase_qty(&mut tx, user_id, sku.product_id).await? } else { 0 };`——已核实 `occupied` 变量全函数仅在 `:968` 的 `if purchase_limit > 0` 分支使用（Grep 确认无其他引用），故此改动对合并响应与 DB 写入 100% 等价；**列为可选项，不放进核心 2 改动**。

- **改动 1 的锁顺序与死锁安全性论证（为什么删掉部分锁不会引入死锁）**：
  - 原加锁顺序是 `product_id` 全局升序（`_products` 内部 sort + dedup）；过滤掉 `limit == 0` 元素得到的是**同一个升序序列的子序列**，剩余锁之间依然两两按 `product_id` 升序获取。等待图的边只会减少（删掉部分顶点和其相关边），在数学上**不可能从原本无环的有向等待关系中新增环**，因此不会引入新的死锁；同时加购/改量若未同步跳过 `limit == 0` 锁，它们持有的是“更大集合的子集锁序”，也不会与下单的更小集合形成环。
  - 限购锁 key 只按 `(user_id, product_id)` 区分用户与商品。下单时创建 `orders` 行的入口就是 `mp_create_order`（`INSERT INTO orders` 在 `order/service.rs:844`），“让 `occupied_purchase_qty` 增加”的事务之间对 `limit > 0` 商品的互斥由这些下单事务自己持有的 `purchase_limit:{user}:{product}` 锁保证；购物车路径只写 `cart_item` 表，不改变 `occupied_purchase_qty` 聚合的 `order_item`/`orders`，对 `limit > 0` 商品它们依然持有原有锁。对 `limit == 0` 商品，下单本来就不做限购拒绝判断，跳过空锁只是减少无效临界区进入。
  - `product.purchase_limit` 本身没有被这些锁保护（原代码在下单 `:667` 读 `sku_rows`、加锁 `:728` 之前就拿到了 `purchase_limit` 快照），因此并发管理员改限购值时，跳过 `limit == 0` 锁的并发边界行为与原代码一致。
- **改动 1 收益如实核算**：设原锁+查询合计 `P + L` 条 SQL，改后为 `L` 条锁 +（`L > 0` 时 1 条批量 map，否则 0 条）= `L + (L>0 ? 1 : 0)` 条 → **节省 `P - 1` 条（当 `L ≥ 1`）或 `P` 条（当 `L = 0`）**。即：全是限购商品且只买 1 个商品（`P = L = 1`）时改动 1 本身**不减少条数**（把 1 条精确 SUM 换成 1 条带 `ANY` 的 GROUP BY，但锁集合未缩小）；收益主要来自**多商品且含不限购商品**的订单（如 `P=10, L=2` 省 `9` 条锁 SQL），以及购物车展示 `resolve_cart_on` 从聚合全部历史商品缩小为只聚合当前购物车商品。

**改动 2：为“本事务新生成的 `order_no`”提供库存预占快速路径，去掉无用的预查重锁和 replay SELECT（`lock_fresh_order_stock_on`）**
- 为什么下单里每条 `lock_stock_on` 的前两条 SQL 对全新 `order_no` 是确定性空操作：
  - `order_no` 在 `service.rs:772` 由 `next_doc_no(&mut tx, "HP", 8, now)` 生成（`service.rs:135-158`），执行 `SELECT nextval('order_no_seq')`，格式 `HP` + 上海日期 `YYYYMMDD` + `(seq % 100_000_000)` 的 8 位补零数字。
  - `orders.order_no` 有数据库唯一约束 `uk_orders_no`（`20261225150000` 迁移），且 `inventory_ledger.idempotency_key` 有数据库唯一约束 `uk_inventory_ledger_idem`（`20261224120000:31`）。
  - 对该**刚刚生成、尚未提交**的 `order_no` 而言，`lock:{order_no}:{sku_id}` 这个幂等键不可能已被任何其他已提交订单使用（除非同一自然日内序列取模 1 亿次回绕，而 139 单/s 满载 24 小时约 1,201 万单 < 1 亿；即使发生回绕也只会撞 `uk_orders_no` 唯一约束导致 `INSERT orders` 失败回滚）。在本事务内按 `sku_id` 升序循环锁库，`lines` 的 `sku_id` 互不相同（重复 `sku_id` 在 `:683` 已报错），本 SKU 的 key 在本事务前面也从未写过 → **锁无竞争、预查重放 SELECT 查不到任何记录**。
- 具体实现（**不改公开 `lock_stock_on` 签名与其他调用方行为**）：
  - 在 `crates/infra/src/inventory/internal.rs` 把 `lock_stock_on` 的主体抽成私有内部函数 `async fn lock_stock_on_inner(&self, conn: &mut PgConnection, operator_id: Option<i64>, req: InternalStockRequest, assume_fresh_key: bool) -> Result<StockInternalOutcome, AppError>`；原 `pub async fn lock_stock_on` 调用它并传 `assume_fresh_key = false`（行为逐行不变）。
  - 新增 `pub(crate) async fn lock_fresh_order_stock_on(&self, conn: &mut PgConnection, operator_id: Option<i64>, req: InternalStockRequest) -> Result<StockInternalOutcome, AppError>` 调 `lock_stock_on_inner(..., true)`，供 `mp_create_order`（`order/service.rs:826`）调用。
  - 当 `assume_fresh_key = true` 时：
    - 仍执行 `resolve_internal_key` 得到完全相同的 `key = "lock:{order_no}:{sku_id}"`（保证 `insert_ledger` 的 `idempotency_key` 与原来**一字不差**，后续支付扣减/取消解锁的幂等关系完全不变！）；
    - **跳过** `lock_idempotency_key` 与**首次** `replay_internal_ledger`；
    - **保留** `ensure_active_sku`（拦截并发软删 SKU，错误语义与原一致）；
    - **保留**原样带 `WHERE sku_id = $1 AND on_hand - locked >= $2` 的原子条件 `UPDATE inventory_balance ... RETURNING on_hand, locked`（**防超卖原子性核心一行不动**）；
    - 若 UPDATE 返回 None（库存不足）：fresh 路径无需再做一次无意义的 `replay_internal_ledger`，直接执行原 `load_balance` 计算 `available` 并返回 `internal_insufficient`（与原本查不到重放记录后执行的代码完全一致，错误详情 `available` 数值不变，且库存不足失败路径又省 1 条 SQL）；
    - 正常时执行 `insert_ledger`（键仍是 `uk_inventory_ledger_idem` 保护），构造 `response` 和 `OperationLogEntry` 的代码与原来完全一致（`on_hand_before = on_hand_after`、`locked_before/locked_after` 字段全不变）。
  - **兜底安全论证**：万一出现理论之外的重复 `order_no` 或重复幂等键，数据库层有两道硬防线：
    1. `uk_orders_no` 或 `uk_inventory_ledger_idem` 触发唯一约束冲突（SQLSTATE `23505`）→ 整个下单事务回滚（原子回滚库存预占，不会重复加锁）→ 返回 500/冲突错误，**绝不会超卖或重复锁库存**。
    2. 并发另一事务若对同一 SKU 先锁，条件 UPDATE 的 `WHERE on_hand - locked >= $2` 由 PostgreSQL 行锁保证基于最新版本重新评估，库存不够仍然返回 None 回滚，与 advisory lock 无关（advisory lock 保护的是“同 biz_no 重放不重复扣”，不是“库存不超卖”——后者本来就由条件 UPDATE 和 CHECK 约束保证）。
  - **效果与临界区精确关系**：每个 SKU 库存预占 SQL 从 **5 条降为 3 条**（成功路径每 SKU 省 `2` 条、共省 `2K` 条 SQL；库存不足失败路径从 6 条降为 3 条，少 3 条 SQL 后整体回滚）。这 2 条被省的 SQL（advisory lock + 首次 replay SELECT）位于**本 SKU `UPDATE inventory_balance` 之前**：因此它**缩短的是整个订单事务的总时长**，并在多 SKU 订单中缩短**前面已经执行过 UPDATE、正持有 `inventory_balance` 行锁等待后续 SKU 完成的 SKU 行锁**的持有时间；对于排在最后的 SKU 自身 UPDATE 之后的行锁持有区间，则不靠这 2 条、而是靠下面的 `order_item` 合并与 `removed==0` 跳过 UPDATE 来缩短。对跨用户热点单 SKU（`K=1`，73~75 单/s 瓶颈在 `inventory_balance` 行锁串行），事务总时长减少 2 次 RTT（叠加拿掉事务尾部的无效 RTT 后更多）会直接降低临界区时长与 PG 解析/执行开销，但幅度受“行锁之后仍需 INSERT ledger/orders/items/address/cart/log 并 COMMIT”的固定尾部限制，**不会单独靠这一项就把 75 单/s 翻倍**，如实说明。

**附带的 2 个低风险顺手小项（可选与改动 1/2 同批上）**
- **`order_item` 批量 INSERT（`QueryBuilder::push_values`）**：原 `service.rs:880-905` 循环对每条明细 `.execute(&mut *tx)`（不使用 `RETURNING`），改为一次多行 `INSERT INTO order_item (...) VALUES (...), (...), ...`（用 `QueryBuilder` 逐行 `.push_values` 绑定列值，严格 12 列与原 SQL 同序），K 个 SKU 从 **K 条 INSERT 降为 1 条 INSERT**，减少 `K-1` 次 RTT（直接缩短最后一个 SKU UPDATE 后到 COMMIT 的行锁临界区）。约束（如 `uk_order_item_order_sku`）任一违反都会使整个语句失败并走原有 rollback + `db_error` 分支，最终事务结果与原一致（原先是第几条 INSERT 失败都在同事务回滚，外部都返回 500 `db_error`）。下单前已校验非空，仍写 `if !lines.is_empty()` 保护。
- **`clear_ordered_items_on` 在 `removed == 0` 时跳过末尾无效 UPDATE**（`cart/service.rs:1115-1120`）：原代码 `:1094-1096` 插入 `cart_clear_log` 时已显式写入 `removed_count = 0`，随后删除 `cart_item` 得到 `removed`（`u64` 转 `i64` 再转 `i32` 存入），再 UPDATE 设成 `removed`；当 `removed == 0` 时把已经是 `0` 的列又更新为 `0`（纯制造一次 dead tuple/WAL）。改为 `if removed > 0 { UPDATE ... }` 后**数据库最终行内容 100% 相同**，立即购买或购物车无对应商品场景每单省 1 次 UPDATE。
- **不在本批做的高风险改动（明确列出排除）**：不大幅重排事务内加锁顺序（跨模块锁序论证复杂、风险高）；不改 `occupied_purchase_qty` 对 `pending_pay` 的状态/时间过滤口径；不动 `create_key` 幂等咨询锁与事务内 `fetch_order_by_create_key`；不改 `marketing_quote` 内部幂等查询；不在核心批合并提交后 `record_inventory_logs`（属独立 best-effort 网关接口，合批需改网关 trait，列后续可选）。

#### 【SQL 与索引设计（含拟定迁移 up/down 草稿，只写在正文，不写入仓库）】

1. 限购锁与占用查询改造 SQL：

```sql
-- 原 lock_purchase_limit_product（保留函数，下单只传 limit>0 商品）：
SELECT pg_advisory_xact_lock(hashtext($1)::bigint);
-- $1 = 'purchase_limit:{user_id}:{product_id}'

-- 改造后的 occupied_purchase_qty_map（两个参数：$1 user_id、$2 商品 id 数组）：
SELECT oi.spu_id,
       COALESCE(SUM(GREATEST(oi.qty - oi.refunded_qty, 0)), 0)::bigint
FROM order_item oi
JOIN orders o ON o.id = oi.order_id
WHERE o.user_id = $1
  AND oi.spu_id = ANY($2)
  AND o.status IN ('pending_pay', 'paid', 'shipped', 'completed')
GROUP BY oi.spu_id;
```
Rust 绑定：`sqlx::query_as::<_, (i64, i64)>(&sql).bind(user_id).bind(ids)`（`ids: &Vec<i64>` 或 `&[i64]`），读出后逐行 `qty.clamp(0, i32::MAX as i64) as i32` 插入 `HashMap<i64, i32>`（与原 `_map` 的 `(i64, i64)` 元组读取方式一致）。

2. `lock_stock_on_inner`（`assume_fresh_key = true`）保留的核心 SQL（每 SKU 3 条，文本与原完全一致）：

```sql
-- a. ensure_active_sku（保留）
SELECT id FROM sku WHERE id = $1 AND deleted_at IS NULL;

-- b. 原子条件预占 locked（防超卖核心，一字不改）
UPDATE inventory_balance
SET locked = locked + $2, version = version + 1, updated_at = $3
WHERE sku_id = $1 AND on_hand - locked >= $2
RETURNING on_hand, locked;

-- c. insert_ledger（沿用 Self::insert_ledger 原 SQL：12 个业务列 + RETURNING，不改文本，
--    idempotency_key 仍传 resolve_internal_key 生成的 'lock:{order_no}:{sku_id}'）
```

`order_item` 批量插入用 `QueryBuilder::push_values` 生成（列清单与顺序严格复制 `order/service.rs:882-885`，共 **12 列**，无 `refunded_qty`/`refunded_amount`，走数据库 DEFAULT）：

```sql
INSERT INTO order_item
(order_id, spu_id, sku_id, product_name, sku_code, sku_spec, image_url, unit_price, qty, item_amount, paid_amount, created_at)
VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12), (...), ...;
```

3. **下单 SQL 往返全景表（按 `service.rs:640-984` 真实执行顺序）**

> 前提说明：默认 `MARKETING_ADAPTER=internal`（进程内报价走 `quote_contract_on(&mut tx, ...)`，`marketing_internal` 为 `Some`）；若线上配 `MARKETING_ADAPTER=http`，则 `marketing_internal` 为 `None`，表中 TX10 的 4~6 条本地 SQL 变成 **1 次持有订单事务期间的 HTTP 报价调用**（本地 0 SQL，外部 HTTP 服务端另查库），请负责人核对线上环境变量。下表记号：
> - `K` = 订单 distinct SKU 明细数（`sku_by_id.remove` 保证 `lines` 内 `sku_id` 不重复），`P` = distinct `product_id` 商品数，`L` = 其中 `purchase_limit > 0` 的限购商品数（`0 ≤ L ≤ P ≤ K`）；
> - `Q` = `quote_contract_on` 正常成功路径 SQL 条数：无券且会员等级启用为 **4**，有券为 **6**（多券实例 1 + 券模板 1 两条 SELECT），等级停用触发 fallback 再 +1，并发 `INSERT marketing_quote` 冲突再 +1；下文基线取 `Q = 4`；
> - 基线条件：当前条款版本非空（条款 2 SQL）、`SqlDistributorResolver`（分销 1 SQL）、无优惠券、非幂等重放、库存充足、清购物车 `claimed = 1`（新订单号必为 1）。

| 顺序 | 代码位置 | SQL / 操作内容 | 当前 SQL 条数（公式） | 基线(K=1,P=1,L=0) | 可合并 / 必要性与方案 |
|---|---|---|---|---|---|
| 外1 | `MpUser` 提取器（`authenticate_session`） | 会话 SELECT + `UPDATE user_session.last_seen_at` | 2（方向 3 节流后多数 1） | 2 | 方向 3 节流 UPDATE |
| 外2 | `service.rs:647`（acquire 前） | `resolve_distributor`：`SELECT parent_id FROM distributor_relation WHERE user_id=$1` | 1（`SqlDistributorResolver`） | 1 | 必要只读小索引查询，保留 |
| 外3 | `service.rs:650,652`（`&mut conn`、`BEGIN` 前） | `ensure_terms_accepted_on`：`terms_version` 1 + `terms_consent` 1 | 2（无当前条款时 1） | 2 | 只读小查询，跨模块合并非本批目标 |
| TX0 | `service.rs:653` | `BEGIN`（协议命令，非业务 SQL） | 0 条 SQL（1 次 RTT） | 0（1 RTT） | 必要事务起点 |
| TX1 | `:655-659` | `pg_advisory_xact_lock`（键 `order:create:{create_key}`） | 1 | 1 | **必须保留不动**（题目约束） |
| TX2 | `:660` | `fetch_order_by_create_key`（事务内唯一一次幂等查询） | 1 | 1 | **必须保留**（命中走重放提前 commit 返回） |
| TX3 | `:667-678` | `sku_rows`：`sku JOIN product WHERE s.id = ANY($1)` | 1 | 1 | 已批量，必要 |
| TX4 | `:728` | `lock_purchase_limit_products`：每 distinct 商品 1 次咨询锁 | **P**（含 limit==0） | 1 | **改动 1：只对 `limit>0` 加锁 → 降为 `L`（L=0 时 0）** |
| TX5 | `:736-738` | `occupied_purchase_qty` 循环（`limit>0` 商品各 1 条 SUM） | **L** | 0 | **改动 1：带 `oi.spu_id = ANY($2)` 的批量 map → `L>0` 时 1 条、`L=0` 时 0 条** |
| TX6 | `:753-763` | 地址 `SELECT ... FROM user_address WHERE id=$1 AND user_id=$2` | 1 | 1 | 必要（逐对象归属校验） |
| TX7 | `:765-770` | 昵称 `SELECT nickname FROM "user" WHERE id=$1` | 1 | 1 | 可与地址合并子查询，非本批核心项，不动 |
| TX8 | `:772`（`next_doc_no`） | `SELECT nextval('order_no_seq')` | 1 | 1 | 必要（序列唯一性基础，不动） |
| TX9 | `:801-804`（`internal_quote_on`） | ① `load_quote_on` 1 + ② `user_exists` 1 + ③ `member_discount_rate_on` 1 + ④ `INSERT marketing_quote` 1（有券另加 2 条券 SELECT） | **Q**（无券 4 / 有券 6） | 4 | 营销内部幂等与券校验逻辑，**本批不动**（若 `http` 模式为 0 本地 SQL + 1 次持事务 HTTP） |
| TX10 | `:822-842`（`lock_stock_on`） | 每 SKU：advisory lock 1 + 首次 replay 1 + `ensure_active_sku` 1 + 条件 UPDATE balance 1 + INSERT ledger 1 | **5K**（成功路径） | 5 | **改动 2（fresh 快速路径）→ `3K`**（库存不足失败 SKU 原 6 条 → fresh 3 条，随后整体回滚） |
| TX11 | `:844-865` | `INSERT INTO orders ... RETURNING` | 1 | 1 | 必要（`uk_orders_create_idem` 冲突 409 逻辑保留） |
| TX12 | `:880-905` | `INSERT INTO order_item` 循环 | **K** | 1 | 附带可选项：`push_values` 合并 → **1** |
| TX13 | `:907-925` | `INSERT INTO order_address` | 1 | 1 | 必要 |
| TX14 | `:929`（`clear_ordered_items_on`） | INSERT `cart_clear_log`(removed=0) + DELETE `cart_item` + UPDATE `cart_clear_log` | 3 | 3 | 附带可选项：`removed==0` 时跳过末尾 UPDATE → **2**（终态一致） |
| TX15 | `:954-978` | `insert_order_log` | 1 | 1 | 必要（同事务审计轨迹） |
| TX16 | `:980` | `COMMIT`（协议命令 + WAL flush） | 0 条 SQL（1 次 RTT） | 0（1 RTT） | 必要提交；`:981` `drop(conn)` 归还池连接 |
| 后1 | `:982`（`record_inventory_logs`） | 每条调 `operation_log.record`：`operator_id=0` 跳过 admin_user 查询，仅 1 条 INSERT `operation_log` | **K** | 1 | 独立 autocommit best-effort，本批不动 |
| 后2 | `:983`（`build_order_detail(..., false)`） | 新 acquire 连接上查：order、items、address、payment、refund、shipment、order_log、after_sale | **8** | 8 | `admin=false` 共 8 条（不查 `user`）；复用原组装函数，本批不动 |

**SQL 条数与网络 RTT 精确核算（无券、`Q=4`、正常库存充足、非重放）**：
- 事务内 SQL 语句数（不含 `BEGIN`/`COMMIT`）：`1(TX1) + 1(TX2) + 1(TX3) + P + L + 1(TX6) + 1(TX7) + 1(TX8) + Q(TX9) + 5K(TX10) + 1(TX11) + K(TX12) + 1(TX13) + 3(TX14) + 1(TX15)` = **`16 + Q + P + L + 6K` 的展开项核算**：常量部分 `1+1+1+1+1+1+4+1+1+3+1 = 16`（其中 `Q=4` 已计入），故事务内 SQL = **`16 + P + L + 6K`**（含 `Q=4`；若保留 `Q` 符号则为 `12 + Q + P + L + 6K`）。对 `K=1, P=1, L=0` 得 `16 + 1 + 0 + 6 =` **23 条事务内 SQL**（另有 `BEGIN`+`COMMIT` 2 次 RTT，事务内合计 **25 次客户端↔PG 往返**）。
- 整请求 SQL 语句总数（含提取器鉴权与提交后日志/详情）：`2(外1) + 1(外2) + 2(外3) + (16 + P + L + 6K) + (K + 8)` = **`29 + P + L + 7K`** 条 SQL。基线 `K=1,P=1,L=0` 代入 = `29 + 1 + 0 + 7` = **37 条 SQL/单**（与修正表第 23 条一致；139 单/s 对应约 **5,143 SQL/s**，尚未计支付/取消请求）。若把 `BEGIN`/`COMMIT` 也计入网络请求往返次数，则为 `31 + P + L + 7K` 次 PG 往返（基线 **39 次 RTT/单**，不含 `pool.acquire()` 池内直接取连接与外部 HTTP/Redis）。
- 优化后同口径 SQL 总数（仅核心改动 1+2）：
  - 令 `δ = 1`（当 `L > 0`）或 `δ = 0`（当 `L = 0`）。改动 1 把原限购锁与占用查询合计 `P + L` 条变为 `L + δ` 条，净减少 **`P - δ`** 条（`L = 0` 时省 `P` 条；`L ≥ 1` 时省 `P - 1` 条）；改动 2 把 `5K` 条库存预占 SQL 降为 `3K` 条，净减少 **`2K`** 条。
  - 原事务内 SQL 公式 `16 + P + L + 6K` 中的常量 `16` 与 `P/L/K` 无关，替换后事务内 SQL = `16 + L + δ + 4K`（`4K = 3K` 库存预占 + `K` 明细 INSERT）；整请求总 SQL = `2(鉴权) + 1(分销) + 2(条款) + (16 + L + δ + 4K) + (K + 8)` = **`29 + L + δ + 5K`** 条 SQL。
  - 核验：① 基线 `K=1,P=1,L=0`（`δ=0`）：`29 + 0 + 5 + 0 =` **34 条 SQL/单**（事务内 `16+0+0+4 =` **20 条**），比原 37 条省 **3 条**（1 条 `limit=0` 空锁 + 2 条库存预查锁/重放）；② `K=3, P=3, L=0`（3 个全不限购 SKU）：原 `29+3+21 = 53` → 新 `29+0+15+0 =` **44 条**，省 `3 + 6 = 9` 条（事务内 RTT 同步减少 9 次）；③ 若再叠加 2 个附带小项（`order_item` 合并省 `K-1`，`removed=0` 时省 1），基线 `K=1,P=1,L=0` 总 SQL 进一步降到 **`34 - 0 - 1 = 33` 条**（事务内 **19 条**），多 SKU `K=3,L=0,removed=0` 降到 `44 - 2 - 1 =` **41 条**。

**索引评估**：
- 改造后的 `occupied_purchase_qty_map` SQL 是 `WHERE o.user_id = $1 AND oi.spu_id = ANY($2) AND o.status IN (...)`：
  - 现有 `orders` 有 `idx_orders_user_status(user_id, status, id DESC)` 和 `order_item` 有 `idx_order_item_order(order_id)`，PG 可走 `orders (user_id, status IN 4值)` 索引扫描 → 对命中的 `order_id` 嵌套循环查 `order_item(order_id)` 并过滤 `spu_id = ANY($2)`。对单用户订单量不大的常规情况索引已够用，**本方向默认不新增索引**（下单写多读少，能不往 `orders`/`order_item` 加索引就不加）。
  - 若第五节只读 `EXPLAIN (COSTS OFF)` 显示某重度用户因历史订单太多导致按 `orders` 驱动扫描过慢，可另行评估 `order_item (spu_id, order_id)` 索引（覆盖 `spu_id` 点查 `order_id`），但先由只读计划验证，**不预加**。
- 库存 `lock_stock_on_inner` 和 `order_item` 批量 INSERT 都沿用原表主键与唯一约束，**不需要任何新索引或 DDL**。
- 拟定迁移草稿：**方向 5 无迁移文件**。

#### 【等价性与风险论证】
- **`occupied_purchase_qty_map` 与单条版的逐项核对**：
  - 表连接：`FROM order_item oi JOIN orders o ON o.id = oi.order_id` 完全相同（`order_item.order_id` FK 唯一对应 `orders.id`，`oi.spu_id = ANY` 与单条 `oi.spu_id = $2` 在单元素时等价）；
  - 过滤：`o.user_id = $1`、`o.status IN ('pending_pay','paid','shipped','completed')` 逐字相同；
  - 聚合：`SUM(GREATEST(oi.qty - oi.refunded_qty, 0))` 与 `COALESCE(..., 0)::bigint` 逐字相同。由于 `SUM` 是对满足条件的行求和，`GROUP BY oi.spu_id` 按商品分组后的每个组的和，与 `WHERE oi.spu_id = 该商品` 后对全组的 `SUM` 数学上恒等；某商品没有任何匹配行时，单条版 `COALESCE(SUM(NULL), 0)` 返回 `0`，map 版没有该 `spu_id` 键，调用方 `.get(&pid).copied().unwrap_or(0)` 同样得到 `0`；
  - 截断：两版都做 `.clamp(0, i32::MAX as i64) as i32`，完全相同的 i32 上下限保护（且被求和项带 `GREATEST(oi.qty - oi.refunded_qty, 0)`，每项均非负）；
  - 并发快照：单条循环里 L 次 SELECT 在 READ COMMITTED 下可能看到不同语句时刻的订单状态，而合并成 1 条 map SELECT 只用一个语句快照 → 批量版在同一事务内看到的 `occupied` **更自洽**（同一语句快照时刻），消除了多条 SELECT 间的读取撕裂。
- **去掉 `limit == 0` 空锁对其他路径的影响**：
  - 下单路径：与所有限购下单共用同一 key 格式，凡 `limit > 0` 的商品锁照常获取且升序，限购互斥边界完全不变；购物车展示 `occupied_purchase_qty_map` 原本就不加锁（纯只读聚合），传购物车全部非 NULL 商品 id 过滤只是少聚合购物车内无关的 `spu_id` 行，所有被查询 key 的返回值不变。
  - 购物车写路径：核心方案**不改购物车加购/改量/合并的锁与查询**（仅 `cart/service.rs:227` 展示侧传商品 id 列表）；可选的购物车合并跳过 `limit == 0` 锁与 `occupied` 查询已在【具体修改方案】单独证明等价，默认不随核心 2 改动捆绑上线。
  - `occupied_purchase_qty_map` 旧签名只有 `cart/service.rs:227` 一个调用方，改签名需同步改这一处并传购物车自身的商品 id 集合，测试也要覆盖购物车无商品（空列表早退）与购物车商品只查对应商品占用。
- **fresh 库存锁快速路径的风险与边界**：
  - **前提**：`mp_create_order` 只对**本次事务刚由 `nextval('order_no_seq')` 生成、尚未插入 `orders` 的新 `order_no`** 调 `lock_fresh_order_stock_on`；幂等重放分支（`fetch_order_by_create_key` 查到已有订单）在锁库之前就已经 `tx.commit()` 并提前返回 `build_order_detail`，**不会进入锁库循环**。所以只有“真实新建且非重放”的订单才会走 fresh 路径。
  - `create_key` 的 `pg_advisory_xact_lock`（`order:create:{create_key}`）**完全保留**在事务开头，处理“同一用户同一 `create_key` 并发重复提交只建一单”的语义 100% 不变。
  - 库存超卖防护：`WHERE sku_id = $1 AND on_hand - locked >= $2` 的条件 UPDATE + 非负 CHECK 约束 + `orders`/`inventory_ledger` 唯一约束三重保护，不依赖咨询锁防超卖。
  - 失败回滚：`lock_stock_on_inner` 依然在调用方 `&mut tx` 上执行，任何一步失败 `mp_create_order` 照旧 `tx.rollback()`（`service.rs:835`），所有已锁 SKU 与 `marketing_quote` 等同事务回滚，库存守恒不变。
- **预期收益与上线风险提醒**：
  - 下单写路径属于交易系统核心，139 单/s 分散 SKU 与 73~75 单/s 热点 SKU 的收益要分开看：
    - 分散 SKU / 多 SKU 单：SQL 往返与事务时长下降（每 SKU 省 2 RTT 在库存临界区内），PG 每秒要 parse/plan/execute 的语句数减少，吞吐上限应提升、P95/P99 下降。
    - 热点单 SKU（73~75 单/s）：行锁串行上限 ≈ `1 / 单行临界区持锁时长`。把临界区内本 SKU 的 SQL 从 5 条减到 3 条（以及可选的 `order_item` 批量和 `removed==0` 跳 UPDATE 进一步缩短尾部事务），直接缩短持有 `inventory_balance` 行锁的临界区时长，**对热点单 SKU 吞吐有方向确定、幅度可观的帮助**，但仍受整条事务长度限制（要彻底突破需把锁库挪到事务末尾或拆分预占/落库两阶段，后者属于大改架构，本期不做）。
  - FD 说明：本方案所有改动都在既有连接/事务上减少语句或合并语句，**不会额外打开 socket/文件句柄**；Semaphore 场景见方向 4，同样不依赖无限 FD。

#### 【接口契约与可观察行为变化：无 / 有（具体说明）】
- 对下单接口和购物车接口的外部调用方：**无**。请求/响应 JSON 字段、`create_key` 幂等返回同一订单的行为、购物车 `purchased_qty` 与 `remaining_purchasable` 计算规则、库存不足报错码与可用量详情、并发同 `create_key` 冲突 409 行为全部不变。
- 极端异常路径差异（仅理论序列回绕场景）：若真发生同日 1 亿序列回绕导致新订单 `order_no` 撞上当日更早的 `order_no`：原代码在 `lock_stock_on` 预查重放时若同 SKU 已存在同 key 流水，会返回旧 ledger 构造的 `StockInternalOutcome`（不再重复加 `locked`）继续往下走，最终在 `INSERT orders` 撞 `uk_orders_no`（SQLSTATE `23505`，非 `uk_orders_create_idem`）走 `Self::db_error` 回滚返回 **500 internal**；新 fresh 路径跳过预查重放，直接在 `insert_ledger` 撞 `uk_inventory_ledger_idem`（或 `INSERT orders` 撞 `uk_orders_no`）回滚并经 `Self::db_error` 返回 **500 internal** —— **外部结果都是整个事务回滚、不建单、不残留库存预占、返回 500**，无超卖或资金/库存差异。

#### 【风险等级】
- 改动 1（仅下单侧只锁 limit>0 + 批量 occupied map，同步改 `cart/service.rs:227` 传商品 ids）：**中低**（SQL 等价性清晰，影响下单限购正确性与购物车 `purchased_qty` 取值来源，需重点回归限购不超发与购物车展示字段不变）。
- 改动 2（fresh 库存锁快速路径）：**中**（绕过了库存层通用的幂等咨询锁与预查重放，只靠“新 `order_no` 不复用 + DB 唯一约束”保证，虽然推理严密，但必须严格保证只有新 `order_no` 路径调用，且需要强并发热库测试支撑）。
- 附带小项（`order_item` `push_values` 合并、`removed==0` 跳过 UPDATE；可选的购物车合并跳过 `limit==0` 空锁与未用 `occupied`）：**低**。

#### 【本地单元测试方案】
不依赖数据库的部分全部用纯函数与模拟连接抽象验证（把库存 SQL 执行逻辑抽成可测试的纯 SQL 生成/分支决策，或对 `lock_stock_on_inner` 的执行步骤规划拆出纯枚举 `plan_lock_steps(assume_fresh_key: bool, update_result: UpdateOutcome)` 单测）：

1. **`occupied_purchase_qty_map` SQL 与取值等价测试**：
   - 断言生成的 SQL 同时包含 `o.user_id =`、商品过滤条件（`oi.spu_id = ANY` 或等效绑定）和完整状态列表 `'pending_pay', 'paid', 'shipped', 'completed'`，以及 `SUM(GREATEST(oi.qty - oi.refunded_qty, 0))` 与 `COALESCE`。
   - 空 `product_ids` 输入直接返回空 `HashMap`（用纯包装函数或提前返回逻辑验证，不查库）。
   - 纯 Rust 聚合模型测试：构造一组 `order_item × orders` 模拟行（覆盖不同 `user_id`、4 种计入状态 + `cancelled`/`refunded`/`closed` 等不计入状态、`qty` 与 `refunded_qty` 部分退款/全额退款组合、超大数量触发 i32::MAX clamp），分别用“对每个请求商品独立过滤求和 + clamp”和“批量 SQL 语义模型（同 WHERE 加 `spu_id = ANY(ids)` 后 GROUP BY）再 `.get().unwrap_or(0)`”计算，遍历请求商品集合的所有子集，断言两个结果 HashMap 在请求商品集合上**完全相等**（验证没传请求外商品的数据也不影响请求内结果）。
2. **限购过滤与升序锁序纯函数测试**：给定包含 limit=0、limit>0 以及重复商品 id 的列表，调用抽出的 `limited_sorted_product_ids` 辅助函数，断言返回结果严格升序、无重复、且**不包含任何 `limit == 0` 商品**、是原排序序列的子序列（锁序子序列无新死锁性质的直接回归验证）。
3. **fresh 库存锁执行步骤规划测试**：把“执行哪些步骤”抽成纯函数或状态机步进器（返回 `[EnsureActiveSku, UpdateBalance, InsertLedger]` vs 普通路径的 `[AdvisoryLock, ReplaySelect, EnsureActiveSku, UpdateBalance, ...]`），断言：
   - `assume_fresh_key = true` 时步骤计划**不含** `AdvisoryLock` 和首次 `ReplaySelect`，但**保留** `EnsureActiveSku` 和 `UpdateBalance`（防超卖 UPDATE 条件串 `WHERE sku_id = $1 AND on_hand - locked >= $2` 与 `SET locked = locked + $2` 逐字包含于 SQL 常量）；
   - 模拟 `UpdateBalance` 返回 None（库存不足）时，fresh 路径步骤序列为 `[EnsureActiveSku, UpdateBalance, LoadBalance]`（3 步），返回 `internal_insufficient` 错误（带原 `available` 详情），**不插入 ledger、不做第二次 ReplaySelect**；
   - 普通路径（`assume_fresh_key = false`）成功步骤序列仍为 `[AdvisoryLock, ReplaySelect, EnsureActiveSku, UpdateBalance, InsertLedger]`（5 步），库存不足路径为 `[AdvisoryLock, ReplaySelect, EnsureActiveSku, UpdateBalance, ReplaySelect, LoadBalance]`（6 步）后返回 `internal_insufficient`（防止重构影响取消/后台出入库等其他调用 `lock_stock_on` 的路径）；
   - 生成的 `idempotency_key` 在 fresh 路径下仍是 `"lock:{biz_no}:{sku_id}"`（与 `resolve_internal_key` 一致），保证后续 `deduct_stock_on` / `unlock_stock_on` 的幂等关联不受影响（断言 key 字符串格式精确匹配 `lock:HP2026122912345678:12345`）。
4. **`order_item` 批量 `QueryBuilder` SQL 生成测试（不执行）**：构造 1 条、3 条明细行调用批量插入构造器，用 `qb.sql()` 断言生成的 SQL 以单行 `INSERT INTO order_item (...)` 开头且只含 **1 个 `INSERT INTO`**、`VALUES` 元组数量等于行数、占位符总数 == `行数 × 列数`（每行列数完全一致，无多列漏列）；空切片时不生成非法 `VALUES ()` 而提前返回/不执行。
5. **`clear_ordered_items_on` 跳过零更新逻辑测试**：抽出纯函数 `should_update_removed_count(removed: u64) -> bool`（或直接在单测中模拟 `cart_clear_log` 初始 `removed_count=0` 的状态转移），断言 `removed=0` 时不执行 UPDATE 且最终 `removed_count` 仍为 0（与执行 UPDATE 的终态相等），`removed>0` 时更新为 `removed`。

以下并发场景单测仅可在获准隔离 PG 环境执行（本次未运行）：多用户/同用户并发对同一 `limit=1` 商品下单验证成功数 ≤1；同商品库存为 1 并发 100 单只有 1 单成功（热点不超卖）。

#### 【预计改动文件列表】
- `crates/infra/src/order/service.rs`（`mp_create_order` 的 `limited_product_ids` 过滤与批量 map 调用、改调 `lock_fresh_order_stock_on`、可选 `order_item` 批量 `push_values`）
- `crates/infra/src/cart/limit.rs`（`occupied_purchase_qty_map` 增加 `product_ids` 参数与 `spu_id = ANY` 条件及空集短路；统一 clamp）
- `crates/infra/src/cart/service.rs`（更新 `:227` `occupied_purchase_qty_map` 调用，在 `:231` move `rows` 前收集全部非 NULL `row.product_id` 去重列表传入；可选：`removed == 0` 时跳过 `clear_ordered_items_on` 末尾 UPDATE；可选：合并 `:902, :907, :962` 跳过 `limit==0` 锁与未用 `occupied`）
- `crates/infra/src/inventory/internal.rs`（拆 `lock_stock_on_inner` 增加 `assume_fresh_key` 内部参数，保留 `pub async fn lock_stock_on` 委托 false，新增 `pub(crate) async fn lock_fresh_order_stock_on`）
- 无迁移文件、无 Cargo.toml 依赖变更（若只用 `QueryBuilder` 属 sqlx 已有功能）。

### 方向 6 素材选择器 JSON 瘦身（P1）

#### 【代码现状事实】
- 入口与映射链：`crates/api/src/asset/admin.rs:355-369` `picker` handler 先 `principal.require(PERM_ASSET_READ)?`（`asset:read`），再 `gray_subject(&headers, Some(principal.operator_id), None)`，最后 `Ok(map_json(&state.image_urls, subject.as_deref(), state.assets.picker(query).await?, ImageUrlPolicy::map_picker))`。`map_json`（`crates/api/src/image_urls.rs:60-73`）返回 `Json<T>`，内部在 `!policy.is_noop()` 时调用 `apply(policy, &mut value, subject)`。
- `limit` 与分页 `size`（已核准）：
  - `limit` 是**选择上限张数**，不是分页大小：`mode=single` 时强制 `limit = 1`；`mode=multiple`（默认，非法 mode 报 400 校验错）时 `limit = query.limit.unwrap_or(PICKER_DEFAULT_LIMIT)`，`PICKER_DEFAULT_LIMIT = 9`（`crates/domain/src/asset.rs:17`），`limit == 0 || limit > 50` 报 400（`crates/infra/src/asset/service.rs:1293-1315`）。
  - `selected_ids` 解析后若数量 > `limit` 报 400 `SELECTION_LIMIT`（`:1316-1320`）；`selected_ids` 中的每个 id 都会在 DB 里查到（`WHERE a.id = ANY($1)`），**不存在返回 404 `ASSET_NOT_FOUND`**（`:1351-1353`），若任一素材 `status == "deleted"` 则返回 **409 `ASSET_DELETED`**（`:1354-1358`）——这是前端确认时已依赖的服务端兜底语义。
  - 分页 `size`：`picker` 构造 `AssetListQuery { status: Some("active"), page: query.page, size: query.size, page_size: query.page_size, ... }`（`:1321-1333`）后调 `parse_filters` → `normalize_pagination(query.page, query.size, query.page_size, 24)`（`asset/service.rs:162, 1841-1856`）：`page` 默认 1、`size` 取值优先级 **`size` > `page_size` > 默认 24**；`page == 0` 或 `size` 不在 `1..=100` 都**直接返回 400 校验错，不会 clamp**。默认返回 `size` 会随请求原样回写到响应字段 `size`。
- 查询与 SQL 开销：`picker` 最多 3 条 SQL（同一 `conn`）：`selected_ids` 非空时 1 条 `SELECT {ASSET_VIEW_COLUMNS} FROM asset a LEFT JOIN asset_group g ON g.id = a.group_id WHERE a.id = ANY($1)`（`:1338-1361`）、1 条 `SELECT COUNT(*) FROM asset a WHERE 1 = 1 ...`（`:1367-1374`）、1 条分页 `SELECT {ASSET_VIEW_COLUMNS} ... ORDER BY a.created_at DESC, a.id DESC LIMIT $.. OFFSET $..`（`:1375-1388`）。DB 侧本身已被实测证明很快（接口 P95 145ms、VU60 347.6 QPS），瓶颈是**公网 30 Mbps 带宽被打满**，因此本方向**不改 `picker` 的 SQL**（保留 `LEFT JOIN asset_group` 以提供默认 `group_name`）。
- 字段与 JSON 键数（`crates/domain/src/asset.rs` 已核准）：
  - `ASSET_VIEW_COLUMNS`（`crates/infra/src/asset/model.rs:143`）是 18 个 DB 列（含 `g.name AS group_name`）；`to_item()`（`asset/model.rs:74-97`）产出 `AssetItem`（`domain/src/asset.rs:673-699`，共 20 个字段：`id, name, group_id, group_name, object_key, url, thumbnail_url, mime, ext, bytes, width, height, ref_count, uploaded_by, status, size_warning, created_at, updated_at, deleted_at, deleted_by`），其中**只有 `thumbnail_url` 带 `skip_serializing_if = "Option::is_none"`**，`group_id/group_name/size_warning/deleted_at` 为 `None` 也照样输出 `null` → 默认 `AssetItem` 是 **19 个键**。
  - `PickerItem`（`:752-758`）`#[serde(flatten)] asset: AssetItem` + `selected: bool, selectable: bool, unselectable_reason: Option<String>`（`unselectable_reason` **无 skip**，可选时输出 `"unselectable_reason":null`）→ 每条 `items` 元素为 **22 键（无 `thumbnail_url`）/ 23 键（有 `thumbnail_url`）**。
  - `PickerSelected`（`:761-770`）只有 6 个字段 `asset_id, url, thumbnail_url(skip), name, ext, width, height` → **6 键 / 7 键**，每条比 `items` 小得多；它**只在调用方显式传非空 `selected_ids` 时才非空**（`items` 内也已通过 `selected: true` 标记同页选中项，但 `selected` 包含跨页选中项，二者内容维度不同）。
  - `PickerResponse`（`:772-784`）顶层固定 **10 个键**：`mode, limit, selected_count, limit_reached, items, selected, total, page, size, has_more`（`has_more = i64::from(page) * i64::from(size) < total`，`asset/service.rs:1428`）。
  - `size_warning`（`domain/src/asset.rs:441-447`）：当 `min(width, height) < 600` 时输出字符串 `"最短边建议 ≥600px"`，否则 `null`；后端 `picker` 不根据 `size_warning` 过滤（只是提示文案）。
- `thumbnail_url` 生成逻辑（`crates/infra/src/image_url.rs`）：
  - `thumbnail_active()`（`:464-466`）= `cfg.thumbnail_enabled && !direct_prefix.is_empty() && !direct_is_proxy`；为 true 时 `is_noop()`（`:468-470`）必为 false，故 `map_picker`（`:844-869`）的 early return 不会触发。
  - `map_picker` 同时遍历 `resp.items`（调 `map_asset_item_inner` 传 `Some(bytes), Some(width), Some(height)`）和 `resp.selected`（传 `bytes = None`）。`thumbnail_url_checked`（`:512-565`）要求：`thumbnail_active()`、`url.starts_with(&direct_prefix)`、去掉前缀后非空且不以 `/` 开头、URL query 无 `x-oss-process` 参数、`bytes`（若有传）≤ `OSS_PROCESS_MAX_SOURCE_BYTES = 20 * 1024 * 1024`（20MiB，`:37`，素材上传上限本就 5MiB 所以几乎恒过）、单边尺寸与总像素（≤2.5 亿）在限制内，生成值 `t != item.url` 才写 `Some(t)`。
  - 生成值 = 规范化后的完整 `item.url` + `?x-oss-process=` + process 串：webp 开启（`thumbnail_webp_enabled`）用 `LIST_PROCESS_WEBP = "image/auto-orient,1/resize,m_lfit,w_480,h_480,limit_1/format,webp/quality,Q_80"`（`:39-40`）；webp 关闭用 `LIST_PROCESS_FALLBACK`（去掉 `/format,webp/quality,Q_80`，少 22 字节）。
- 前端真实调用（已核对 `admin-web/src/components/assets/AssetPickerDialog.vue` 与 `admin-web/src/utils/asset.ts`）：
  - 列表加载已固定传 `size: pageSize` 且 `const pageSize = 10`（所以**后台页面打开选择器时默认请求就是 `size=10`，不是 24**）；翻页/筛选改变 `page`/`size` 参数。
  - 每次点击确认 `confirmSelection`（`:303-329`）会再调一次 `assetApi.picker`，传 `size: 1` 并携带 `selected_ids`，取返回的 `res.selected` 抛给父组件（这里利用 `size:1` 最小化分页 `items`，但响应里仍会带 `selected_ids` 对应的全部 `selected` 以及 **1 条 `items`**，并且借此触发服务端 404/409 `ASSET_DELETED` 校验——不能贸然删这次请求或删 `selected`）。
  - 模板中每个 `item` 实际消费的字段只有 **12 个**：`id, selected, selectable, unselectable_reason, name, width, height, bytes, ext, status, url, thumbnail_url`（`assetThumbSrc` = `item.thumbnail_url || item.url`）。`object_key, group_id, group_name, mime, ref_count, uploaded_by, size_warning, created_at, updated_at, deleted_at, deleted_by` **这 10 个字段在 `AssetPickerDialog` 内完全没被读取**。

**为什么线上单响应约 10 KB（精确字节测算，已用本地 Python 按固定 fixture 实算复核）**
- 计算口径：紧凑序列化 `json.dumps(obj, ensure_ascii=False, separators=(',', ':'))`（与 `serde_json` 紧凑输出的 UTF-8 字节数一致；中文字符按 UTF-8 3 字节计）。固定 fixture：
  - `url` = `https://shop-assets.oss-cn-hangzhou.aliyuncs.com/assets/2026/12/{i:08d}-product-banner-main-image.png`（**URL 字符串长度 `L = 102` 字节**）；`object_key` 为去掉域名前缀后的部分；`name` = `"夏季新品连衣裙主图详情海报设计.png"`；`group_id/group_name/size_warning/deleted_at/deleted_by` 为 `null`；`mime="image/png"`, `ext="png"`, `bytes=286400`, `width=750`, `height=1000`, `ref_count=3`, `uploaded_by=12`, `status="active"`；`id = 100000 + i`；`created_at/updated_at = "2026-12-29 10:00:00"`。
  - `thumbnail_url`（仅在 `thumb ON` 时输出）= 该条完整 `url` + `"?x-oss-process=image/auto-orient,1/resize,m_lfit,w_480,h_480,limit_1/format,webp/quality,Q_80"`（即 `url` 长 102 B + 后缀 93 B = 195 B 的 URL 值）。
  - `unselectable_reason` 统一按可选行 `null` 计算（`selectable: true`）；`selected` 数组元素同样使用上面这条素材数据。
- 单条元素字节（不含数组元素之间的逗号）：
  - `full`（现状 `PickerItem`，22 键 / 23 键）：**OFF = 595 B/条**，**ON = 809 B/条**；差值 **+214 B/条**。
  - `compact`（方案 C 精简 `items`：11 个固定键 `id, name, url, ext, bytes, width, height, status, selected, selectable, unselectable_reason` + 可选 `thumbnail_url`，即 OFF **11 键** / ON **12 键**）：**OFF = 316 B/条**，**ON = 530 B/条**；差值同为 **+214 B/条**。
  - `selected` 元素（`PickerSelected`，6 键 / 7 键）：**OFF = 227 B/条**，**ON = 441 B/条**；差值同为 **+214 B/条**。
- **通用精确增量公式（可直接复算任何响应）**：开启缩略图且该条命中直链条件时，每条记录（无论出现在 `items` 还是 `selected`）新增的 JSON 片段是 `,"thumbnail_url":"` + `url` + `?x-oss-process=` + `process` + `"`。固定开销为前导片段 **18 B** + 后缀 `?x-oss-process=` **15 B** + process 串 `P` 字节 + 收尾引号 **1 B** = `34 + P` B；webp 开启时 `P = len(LIST_PROCESS_WEBP) = 78`，故单条增量 = **`34 + 78 + len(url) = len(url) + 112` 字节**。代入 `len(url) = 102` 即 **214 B/条**，整个响应的精确净增量为：
  **`Δbytes = Σ_{每条 items 且命中} (len(item.url) + 112) + Σ_{每条 selected 且命中} (len(selected.url) + 112)`**。
  在 `url` 等长模型下即 **`214 × (items 条数 + selected 条数)`**（例如 `size=10, sel=5` 时 `15 × 214 = 3,210 B`，下表 `7,235 → 10,445` 差值精确等于 3,210 B，已逐项核对）。若 `thumbnail_webp_enabled = false` 用 `LIST_PROCESS_FALLBACK`（`P = 56`，比 webp 少 22 B），单条增量变为 `len(url) + 90`（本模型 **192 B/条**）。若缩略图开关关闭、策略非直链、`url` 已有 `x-oss-process`、超像素上限、或素材 `bytes > 20MiB`（仅 `items` 查此项），该条 `thumbnail_url` 不输出，**该条增量为 0 B**（注意 `selected` 因 `map_picker:860` 传 `bytes=None` 不检查字节上限，与 `items` 在同一素材极端超 20MiB 时会有差异——现有 5MiB 上传上限下不会触发）。
- 整响应字节与 `28.72 Mbps` 带宽下的理论吞吐上限（`QPS_max = 28.72×10^6 / (8 × bytes)`，纯裸 JSON 字节口径，不含 HTTP/TLS/TCP 头开销也不含压缩收益）：

| 模式 | size | sel | thumb OFF：字节 (KiB) / 带宽上限 QPS | thumb ON：字节 (KiB) / 带宽上限 QPS | ON 比 OFF 净增字节 |
|---|---:|---:|---:|---:|---:|
| full（现状） | 24 | 0 | 14,445 B (14.11 KiB) / 249 | 19,581 B (19.12 KiB) / 183 | +5,136 B |
| full（现状） | 24 | 9 | 16,486 B (16.10 KiB) / 218 | 23,548 B (23.00 KiB) / 152 | +7,062 B |
| full（现状） | 12 | 0 | 7,293 B (7.12 KiB) / 492 | 9,861 B (9.63 KiB) / 364 | +2,568 B |
| full（现状） | 10 | 0 | 6,101 B (5.96 KiB) / 588 | 8,241 B (8.05 KiB) / 436 | +2,140 B |
| full（现状） | 10 | 5 | 7,235 B (7.07 KiB) / 496 | **10,445 B (10.20 KiB) / 344** | +3,210 B |
| full（现状） | 10 | 9 | 8,142 B (7.95 KiB) / 441 | 12,208 B (11.92 KiB) / 294 | +4,066 B |
| full（现状，确认请求） | 1 | 9 | 2,785 B (2.72 KiB) / 1,289 | 4,925 B (4.81 KiB) / 729 | +2,140 B |
| compact（方案 C） | 24 | 0 | 7,749 B (7.57 KiB) / 463 | 12,885 B (12.58 KiB) / 279 | +5,136 B |
| compact（方案 C） | 24 | 9 | 9,790 B (9.56 KiB) / 367 | 16,852 B (16.46 KiB) / 213 | +7,062 B |
| compact（方案 C） | 12 | 0 | 3,945 B (3.85 KiB) / 910 | 6,513 B (6.36 KiB) / 551 | +2,568 B |
| compact（方案 C） | 10 | 0 | **3,311 B (3.23 KiB) / 1,084** | **5,451 B (5.32 KiB) / 659** | +2,140 B |
| compact（方案 C） | 10 | 5 | 4,445 B (4.34 KiB) / 808 | 7,655 B (7.48 KiB) / 469 | +3,210 B |
| compact（方案 C） | 10 | 9 | 5,352 B (5.23 KiB) / 671 | 9,418 B (9.20 KiB) / 381 | +4,066 B |
| compact（方案 C，确认请求） | 1 | 9 | 2,506 B (2.45 KiB) / 1,433 | 4,646 B (4.54 KiB) / 773 | +2,140 B |

- 矩阵直接读出三个关键事实：
  1. **`compact` 精简字段本身的效果非常显著且不受 `thumbnail_url` 开关影响**：`size=10, sel=0` 下 OFF 从 6,101 B 降到 **3,311 B（-45.7%）**，ON 从 8,241 B 降到 **5,451 B（-33.9%）**；每减少 1 个 `items` 元素固定省约 `595 - 316 =` **279 B**（无论 thumb 开关状态都省这 279 B，因为两边同样加减 `thumbnail_url`）。
  2. **`thumbnail_url` 开启会“吃掉”一部分精简收益**：在 `compact` 下，`thumbnail_url` 把 `items` 单条从 316 B 抬高到 **530 B（+67.7%）**，因为完整 `url` 被复制了第二遍再加 93 B 后缀。例如 `size=10, sel=0` 下，`compact + thumb OFF`（3,311 B）比 `compact + thumb ON`（5,451 B）还小 **2,140 B**；同理 `full` 默认 `size=24, thumb ON` 响应高达 **19.1~23.0 KiB**，30 Mbps 纯 JSON 吞吐上限只剩 **152~183 QPS**。
  3. **线上“约 10 KB / 347.6 QPS / 28.72 Mbps”最吻合的来源**：`28.72e6 / (347.6 × 8) = 10,330 B/响应` 与未压缩 JSON 字节高度接近，表中 **`full, size=12, sel=0, thumb ON`（9,861 B，上限 364 QPS）** 和 **`full, size=10, sel=5, thumb ON`（10,445 B，上限 344 QPS）** 都在实测值 ±5% 以内 → 线上该次压测大概率处于 **thumbnail 开启** 且每响应约 10 条完整 `PickerItem`（另有少量 `selected` 或条数差异）的状态，且**客户端很可能未带 `Accept-Encoding`（或统计的是解压后字节）**。同时不能忽视：若裸调用未传 `size` 而走默认 `size=24`，`thumb ON` 时单响应会膨胀到 **19.6~23.5 KB**，带宽上限跌到 **152~183 QPS**（后台页面因前端传了 `size=10` 不受默认 24 影响，但裸调脚本会受影响）。

#### 【具体修改方案】

**命名与前提对齐**：下面给出方案 A（不改 JSON 契约）、方案 B（直接改默认字段或默认 `size`，破坏契约）与**方案 C（推荐：新增可选参数 `compact=true` 精简输出，默认不开启、不输出精简结构）**三种路线。题目要求“**必须计入方案 C 新增的可选 `thumbnail_url` 字段：默认关闭不输出，开启后每条约增加一个直链 URL，测算两种情况**”——经核实，当前代码里 `thumbnail_url` **本身就是 `skip_serializing_if` 默认不输出、由 `thumbnail_enabled` + 直链策略开启后才下发的字段**，因此本方案把它作为同一契约维度完整测算了 `thumb OFF / ON` 两种情况（见上表与精确公式），**不需要也不应该再新增一个重复的缩略图 URL 字段**。如果团队讨论的“方案 C 新增可选 `thumbnail_url`”指的是**在本 `compact` 方案上再叠加 `thumbnail_url` 默认关闭/开启的开关**，则等价于上表 `compact` 行的 `thumb OFF` 与 `thumb ON` 两列，结论原样成立。

**方案 A：不改 JSON 契约、不改后端默认值（零代码风险，先做）**
1. 后端 picker JSON 与默认值**一行不改**。严格保持现有字段与默认值时，后端代码侧没有能大幅压缩未压缩字节的手段。
2. 压测脚本与裸调用方显式传 `size=10`（与前端 `AssetPickerDialog.vue` 的 `pageSize = 10` 对齐），需要默认上限场景再单独测 `size=24`；确认请求按前端真实姿势传 `size=1&selected_ids=...`。
3. 压测客户端带上 `Accept-Encoding: gzip`（或 `zstd`），分别记录**公网网卡 / Caddy 出口压缩后字节**与**API 未压缩 JSON 字节**两个指标。本地 Python `zlib.compress(raw, 6)` 参考（仅作压缩空间量级参考，本模型各行前缀/键名高度重复，压缩率偏乐观，线上真实素材名更分散时压缩率会低于该值）：`full size=24 thumb OFF` 14,445 B → gzip 约 **756 B**，`full size=10 sel=5 thumb ON` 10,445 B → 约 **759 B**，`compact size=10 thumb ON` 5,451 B → 约 **532 B**。即使线上真实压缩率只有模型的几分之一，JSON 压缩后的公网占用都会比未压缩低一个数量级 → **只要 Caddy 压缩真实生效，30 Mbps 就不再是 picker 的瓶颈**（Caddy 是否对 `application/json` 生效、最小压缩字节阈值等属运维侧核对，不在代码里绕过）。
4. 确认图片展示加载走 OSS 直链而不是回源本站代理（直链时图片二进制流量走 OSS 公网域名，不占 API 服务器 30 Mbps 出口；若 `url` 是本站 `/oss-file` 代理前缀，则缩略图也不会生成 `thumbnail_url`，且图片流量本身会打满 API 公网带宽——这属于部署/存储策略问题，单列为负责人确认项）。

**方案 B：直接改默认字段集或默认 `size`（破坏未传参调用方契约，不推荐默认做）**
- 直接把 `PickerItem` 输出砍成 11/12 键（需改 `domain/src/asset.rs` 的 `PickerItem` 序列化结构，或在 `picker` 单独返回精简类型）或把 `parse_filters`/`picker` 默认 `size` 从 24 改成 10。未压缩字节立刻对齐上表 `compact` 或 `size=10` 行，但所有未显式传参的调用方会突然少 11 个字段或多翻页（`size`、`items.length`、`has_more` 都变）。同时 `AssetItem`/`to_item()` 被 `list_assets` 和 `AssetDetail` 共用，**绝不能**为 picker 去改 `AssetItem` 字段。仅在确认 `/admin/assets/picker` 全仓库与外部只有选择器一个调用方且同步升级所有调用方时才考虑，本期不推荐。

**方案 C（推荐）：新增可选 `compact` 参数，默认路径逐字节不变；复用现有查询与 `map_picker` 后投影**
1. `crates/domain/src/asset.rs`：
   - 在 `PickerQuery`（`:614-637`，已 `#[derive(Debug, Clone, Default, Deserialize)]`，全仓无 `PickerQuery { ... }` 结构体字面量构造点、只有 axum `Query` 反序列化）末尾新增：
     ```rust
     #[serde(default)]
     pub compact: Option<bool>,
     ```
   - 新增精简元素与响应类型（均 `#[derive(Debug, Clone, Serialize)]`）：
     - `CompactPickerItem`（11 个固定字段 + `thumbnail_url` 带 `#[serde(default, skip_serializing_if = "Option::is_none")]`）：`id: i64, name: String, url: String, thumbnail_url: Option<String>, ext: String, bytes: i64, width: i32, height: i32, status: String, selected: bool, selectable: bool, unselectable_reason: Option<String>`（注意 `unselectable_reason` **不加 skip**，与 `PickerItem` 一致输出 `null` 或 `"已达上限"`）；实现 `impl From<PickerItem> for CompactPickerItem` 从已映射好的 `PickerItem` 取值。
     - `CompactPickerResponse`（与 `PickerResponse` 完全同名 10 个顶层字段）：`mode: String, limit: u32, selected_count: u32, limit_reached: bool, items: Vec<CompactPickerItem>, selected: Vec<PickerSelected>, total: i64, page: u32, size: u32, has_more: bool`；实现 `impl From<PickerResponse> for CompactPickerResponse`（`selected` 直接 move 原 `Vec<PickerSelected>`，一字节不改）。
2. `crates/api/src/asset/admin.rs`：
   - 顶部加 `use serde::Serialize;`，定义公开 untagged 包装枚举（避免 handler 返回 `impl Serialize` 或私有类型告警，保证顶层 JSON 没有额外包裹键）：
     ```rust
     #[derive(Debug, Serialize)]
     #[serde(untagged)]
     pub enum PickerPayload {
         Full(PickerResponse),
         Compact(CompactPickerResponse),
     }
     ```
   - `picker` handler（`:355-369`）改为：
     ```rust
     pub async fn picker(
         State(state): State<AppState>,
         principal: Principal,
         headers: HeaderMap,
         Query(query): Query<PickerQuery>,
     ) -> Result<Json<PickerPayload>, ApiError> {
         principal.require(PERM_ASSET_READ)?;
         let compact = query.compact.unwrap_or(false);
         let subject = gray_subject(&headers, Some(principal.operator_id), None);
         let mut full = state.assets.picker(query).await?;
         // 与 map_json(..., ImageUrlPolicy::map_picker) 完全等价（map_picker 内部自身判断 is_noop）
         state.image_urls.map_picker(&mut full, subject.as_deref());
         Ok(Json(if compact {
             PickerPayload::Compact(CompactPickerResponse::from(full))
         } else {
             PickerPayload::Full(full)
         }))
     }
     ```
   - 这样写的好处：权限、参数校验、404/409 `selected_ids` 回显校验、SQL、URL 规范化、`thumbnail_url` 生成**全部只走一套原代码**，没有任何分叉 SQL 或重复 URL 逻辑；`compact=true` 只是在序列化前把已生成的 `items` 每个元素多投影掉 11 个字段（每条省约 279 B，25 条最多省约 7 KB 未压缩字节）。
3. 前端配合（单独列改动项，需前端负责人确认；已核实全仓 `assetApi.picker` **仅 `AssetPickerDialog.vue:104` 和 `:308` 两处调用**）：
   - `admin-web/src/api/types.ts`（`AssetPickerQuery` 在 `:825`）：给 `AssetPickerQuery` 加 `compact?: boolean`；新增 `CompactPickerItem`（`Pick<AssetItem, 'id' | 'name' | 'url' | 'thumbnail_url' | 'ext' | 'bytes' | 'width' | 'height' | 'status'> & { selected: boolean; selectable: boolean; unselectable_reason: string | null }`，注意 TS 的 `thumbnail_url` 在 `AssetItem` 里本来就是可选字段）与 `CompactPickerResponse`（把 `PickerResponse` 的 `items` 换成 `CompactPickerItem[]`、`selected` 仍为 `PickerSelected[]`，其余 8 个顶层字段用 `Pick<PickerResponse, ...>` 保持同名同类型）。
   - `admin-web/src/api/assets.ts:58`：给 `picker` 加带默认值的泛型 `<T extends PickerResponse | CompactPickerResponse = PickerResponse>(query: AssetPickerQuery) => apiRequest<T>('/admin/assets/picker', { query: { ...query }, ...noRedirect })`（默认类型参数为 `PickerResponse`，保持现有签名兼容）。
   - `admin-web/src/components/assets/AssetPickerDialog.vue`：`:104` 与 `:308` 两处调用传 `compact: true` 并显式指定泛型 `assetApi.picker<CompactPickerResponse>(...)`；dialog 内列表 ref 的元素类型同步改为 `CompactPickerItem`（模板消费的 12 个字段——11 个固定字段加可选 `thumbnail_url`——一个不少）；`confirmSelection` 里 `res.selected` 类型仍是 `PickerSelected[]`，因此 emit 给父组件的数据类型与字段**完全不变**。
4. 关于是否还能省掉 `selected` 里的 `thumbnail_url`：不推荐（前端 `assetThumbSrc` 对 `selected` 也可能用 `thumbnail_url || url`），保持 `selected` 与现状一致最稳妥。

#### 【SQL 与索引设计（含拟定迁移 up/down 草稿，只写在正文，不写入仓库）】
- **方向 6 无新增索引、无迁移文件（up/down 均无）**，不修改 `migrations/` 下任何文件，也不修改 `picker` 现有 SQL：
  - 分页 `SELECT` 继续用 `SELECT {ASSET_VIEW_COLUMNS} FROM asset a LEFT JOIN asset_group g ON g.id = a.group_id WHERE 1 = 1` + `push_filters` + `ORDER BY a.created_at DESC, a.id DESC LIMIT $ OFFSET $`（默认全字段模式必须保留 `LEFT JOIN asset_group g` 才能提供 `group_name`，不能删）。
  - `selected` 查询虽然 `PickerSelected` 不读 `group_name`，但它复用 `AssetViewRow` 反序列化（`FromRow` 要求 `group_name` 列存在），为了省一个 `asset_group` PK LEFT JOIN 去改 Row 类型不值得（素材接口本身 P95 145ms / 347.6 QPS，DB 远未饱和），**明确不做**。
- 接口自带 `ORDER BY a.created_at DESC, a.id DESC` 与现有 asset 索引是否匹配不是本次瓶颈，如负责人顺手想看计划可跑第五节给出的 1 条只读 `EXPLAIN (COSTS OFF)`（可选）。

#### 【等价性与风险论证】
- **方案 A**：代码零改动；只调整压测/调用参数与压缩头，线上业务行为不变。唯一风险是若压测脚本把 `size` 改成 10 却拿去和线上默认 `size=24` 的旧压测结果直接比 QPS，会产生“虚高”——**压测对比报告必须注明请求参数 `size` 与 `selected_ids` 完全一致**。
- **方案 C 默认路径（`compact` 未传或 `false`）100% 等价证明**：
  - `state.assets.picker(query).await?` 内部只读取 `query.mode/limit/ext/group_id/keyword/width/height/selected_ids/page/size/page_size`（`asset/service.rs:1294-1333`），新增的 `query.compact` 字段根本不被 `picker` 读取，参数校验、分页、过滤、错误码、错误详情完全一致。
  - `state.image_urls.map_picker(&mut full, subject.as_deref())` 与 `map_json` 内部逻辑等价：`map_json` 先判 `if !policy.is_noop() { apply(policy, &mut value, subject); }`，而 `map_picker` 第一行就是 `if self.is_noop() { return; }`（`image_url.rs:845-847`）→ 两处的执行条件（`!is_noop()`）与传入参数逐字相同。
  - `compact == false` 分支直接 `PickerPayload::Full(full)`，`#[serde(untagged)]` 对单变体 `Full(PickerResponse)` 序列化结果就是 `full` 自身的 JSON 对象（没有 `"Full":` 外层标签键），10 个顶层键与 22/23 键 `items`、6/7 键 `selected` 与现状完全一致。唯一序列化细节：`PickerItem` 里 `AssetItem` 用了 `#[serde(flatten)]`，serde flatten 会经由 map 序列化，原代码本来就是这个结构，完全没动，因此字节序与键序都与现状一致。
- **方案 C `compact=true` 路径**：除 `items` 元素省略那 11 个已核实前端不读的字段外，其余字段与值（包括 `id/url/name/ext/bytes/width/height/status/selected/selectable/unselectable_reason/thumbnail_url` 的值和 `null` 规则、`total/has_more` 公式、`selected` 的内容和顺序）与原响应逐字段相等。若未来前端选择器新增对 `mime` 或 `size_warning` 的展示，需要在 TS 类型和 `CompactPickerItem` 中同步加回（列为维护注意点）。
- **方案 B**：直接破坏未传参调用方的字段完整性或分页预期，风险高，不推荐。
- **预期收益（对应实测与模型）**：
  - 若线上瓶颈确认为未压缩 JSON 打满 30 Mbps：方案 A（确认压缩生效）收益最大，压缩后 QPS 上限可提升数倍（以 Caddy 出口实测为准）；方案 C 在不压缩口径下把 `size=10` 响应从 `6.1~8.2 KB`（`sel=0`）压到 `3.3~5.5 KB`（省 34%~46% 字节），理论 30Mbps 纯响应体上限从 `436~588 QPS` 提升到 `659~1,084 QPS`（同样 `size=10, sel=0` 口径）；裸调默认 `size=24` 的调用若显式改传 `size=10`（方案 A 参数约束）或叠加 `compact=true`，收益更大。
  - 若压测客户端本就带压缩且压测统计的是**解压后应用层字节**，则公网带宽瓶颈其实是压缩后字节的 1/5~1/10（30 Mbps 压缩后远未打满），此时 picker 的 QPS 上限由 Caddy/网络往返/JSON 编解码 CPU 决定，方案 C 还能降低 JSON 序列化与客户端解析 CPU（字段减少一半）。因此**必须用网卡出口字节验证瓶颈到底在哪里**，不能只看应用侧 body 大小下结论。

#### 【接口契约与可观察行为变化：无 / 有（具体说明）】
- **方案 A**：后端接口契约**无**变化（压测脚本与前端确认压缩请求头属于客户端行为调整）。
- **方案 C**：
  - 默认（不传 `compact` 或 `compact=false`）：**无**变化（字段、键数、类型、默认值、`size` 默认值 24、错误码全部不变）。
  - 显式传 `compact=true`：**有**（由调用方主动选择的可选行为变化）——`items` 元素不再包含 `group_id, group_name, object_key, mime, ref_count, uploaded_by, size_warning, created_at, updated_at, deleted_at, deleted_by` 11 个字段；顶层字段、`selected` 元素、`thumbnail_url` 默认不输出/开启时输出的规则完全不变。对未升级的调用方零影响。
- **方案 B**：**有**——所有调用方默认看到的字段减少或默认 `size` 从 24 变小（前端已传 `size=10` 时 `size` 不变但 `items` 仍少字段）。

#### 【风险等级】
- 方案 A（后端零改动）：**低**（仅需负责人/运维在环境侧确认 Caddy 压缩与压测客户端请求头生效，不涉代码逻辑风险）。
- 方案 C（后端可选 `compact` 参数 + 前端启用）：**低**（默认路径逐字节不变；前端仅改选择器弹窗一处请求参数与类型）。
- 方案 B（直接改默认输出）：**中高**（破坏隐式契约，不推荐）。

#### 【本地单元测试方案】
全部不连数据库、不启服务即可运行：
1. **默认序列化完全等价快照测试**（纯 Rust `serde_json`）：
   - 构造有代表性的 `PickerResponse`（覆盖 `selected_ids` 为空/非空、`thumbnail_url` 为 `None`/`Some`、部分行 `selectable=false` 且 `unselectable_reason=Some("已达上限")`、`group_name` 为 `Some`/`None`）。
   - 一份直接 `serde_json::to_vec(&original)`；另一份经 handler 同款 `PickerPayload::Full(original.clone())` 序列化，断言两者 `Vec<u8>` **逐字节相等**。
2. **`CompactPickerResponse::from` 字段保持测试**：
   - 对同一输入 `PickerResponse`，比较转换前后 `CompactPickerResponse` 序列化出的 `serde_json::Value`：
     - 顶层键集合精确等于原 10 键，`mode/limit/selected_count/limit_reached/selected/total/page/size/has_more` 十个键的 `Value` 逐项与原 `Value` 相等（含 `selected` 内 `thumbnail_url` 的 None/Some 两种情形）。
     - `items[i]` 的键集合在无 `thumbnail_url` 时精确等于 11 个固定键、有时精确等于 12 个键；保留的每个字段值与 `original.items[i]` 对应字段值相等；`compact=true` 与 `compact=false` 的 `total/has_more/items.len()` 完全相等。
3. **模拟 HTTP 反序列化兼容测试**（放在 `crates/api` 测试中，直接用已有的 `axum` 依赖，无需新增 crate）：用 `axum::extract::Query::<PickerQuery>::try_from_uri(&uri)` 解析 `"http://localhost/admin/assets/picker?size=10&compact=true"`、`"...&compact=false"`、`"...?size=10"`，断言 `compact` 分别为 `Some(true) / Some(false) / None` 且 `size` 为 `Some(10)`（确认 axum `Query` 对 bool 参数的解析行为与线上 handler 完全一致）。
4. **字节回归基准（非数据库）**：用本报告 fixture 固定写断言（例如 `size=10, sel=0` 时 `full` OFF=6,101 B / ON=8,241 B，`compact` OFF=3,311 B / ON=5,451 B，且 ON-OFF 精确等于 `214 × (items.len() + selected.len())`），既防未来 `AssetItem` 增加字段撑爆响应无人察觉，也作为方案 C 收益的确定性本地证据。

#### 【预计改动文件列表】
- 后端（方案 A 不需要改任何文件；方案 C 需要）：
  - `crates/domain/src/asset.rs`（`PickerQuery` 加 `compact: Option<bool>`，新增 `CompactPickerItem`、`CompactPickerResponse` 及 `From` 转换，可加对应单元测试）
  - `crates/api/src/asset/admin.rs`（新增 `pub enum PickerPayload`，改 `picker` handler 返回类型与分支）
  - 无迁移文件、无 `Cargo.toml` 依赖变更（`serde` 与 `serde_json` 均为现有依赖）。
- 前端（启用方案 C 时需要，单独与前端确认后同批提交；已核准精确路径）：
  - `admin-web/src/api/types.ts`（`AssetPickerQuery` 加 `compact?: boolean`，新增 `CompactPickerItem` / `CompactPickerResponse`）
  - `admin-web/src/api/assets.ts`（`:58` `picker` 增加默认泛型参数支持返回 `CompactPickerResponse`）
  - `admin-web/src/components/assets/AssetPickerDialog.vue`（`:104` 与 `:308` 两处请求传 `compact: true` 并指定泛型，列表项本地类型改为 `CompactPickerItem`）

---

### 方向 7 价格排序 `price_asc` / `price_desc`（P2）

#### 【代码现状事实】
- 真实入口函数：`ProductService::list_products_mp`（`crates/infra/src/product/mp.rs:76-270`，注意函数名不是 `list_products`）。默认分页 `normalize_pagination(query.page, query.page_size, 20)`（`:92`，默认 20、上限 100，见 `product/service.rs:444-458`）。排序白名单为 `comprehensive / price_asc / price_desc / sales`（`:86-91`）。
- 分支条件（`:104-105`）：`use_sellable_price_sort = matches!(sort, "price_asc" | "price_desc") && self.inventory.is_connected()`。生产注入的 `self.inventory` 是 `SqlInventoryGateway`（`order/gateways.rs`），`is_connected()` 恒为 `true`，所以线上 `price_asc` 和 `price_desc` **都走 `use_sellable_price_sort = true` 分支**（非连接分支 `:178-207` 里其实也写了 `ORDER BY p.price_min_cents ASC/DESC NULLS LAST, p.published_at DESC NULLS LAST, p.id DESC`，但生产不走它）。
- 库存数据来源（已核准，是本库 PG 不是跨服务调用）：
  - 生产 `shop-api.rs:69-72` 给商品服务注入了 `.with_realtime_inventory(inventory_service.clone())` → `self.realtime_inventory` 为 `Some(...)`。
  - `fetch_stock_on`（`product/service.rs:354-381`）返回 `StockSnapshot { connected: bool, map: HashMap<i64, i64> }`：当 `realtime_inventory` 为 `Some` 时，若 `sku_ids` 非空调 `service.available_stock_on(conn, sku_ids)`（复用当前 `&mut conn`）；该方法（`inventory/internal.rs:79-99`）执行 `SELECT sku_id, on_hand, locked FROM inventory_balance WHERE sku_id = ANY($1)`（本库 PG 表，主键 `pk_inventory_balance(sku_id)`），可用量计算为 `(on_hand - locked).max(0)`，**没有 balance 行的 SKU 在 map 中按 0 处理**。查询成功返回 `connected: true`，失败仅 `tracing::warn!` 并返回 `connected: false, map: empty`（**不报错，降级继续**）。当 `sku_ids` 为空且 `realtime_inventory` 为 `Some` 时直接返回 `connected: true, map: empty`。
  - 若 `realtime_inventory` 为 `None`（例如某些测试/mock 场景），`fetch_stock_on` 调 `self.fetch_stock(sku_ids)`（网关库存查询）。`all_stock.connected` 在 Rust 中决定是否计算可售最低价（见下）。
- `price_asc/desc` 全量拉取与真实排序键（`mp.rs:107-176`）：
  1. 前面先跑了 `SELECT COUNT(*) FROM product p` + `push_mp_filters`（`:95-101`）。`push_mp_filters`（`mp.rs:54-74`）条件为固定 `WHERE p.deleted_at IS NULL AND p.status = 'on_sale'`，可选 `p.category_id = bind`（`query.category_id`）与可选 `p.name ILIKE bind ESCAPE '!'`（`query.keyword` trim 非空时，pattern = `%` + `escape_like(keyword)` + `%`），全部用别名 `p`。
  2. 然后 `SELECT {PRODUCT_COLUMNS} FROM product p` + 同一组 filters **不带 LIMIT/OFFSET** 拉取全部匹配商品（`:107-114`）——`PRODUCT_COLUMNS`（`product/model.rs:98`）共 28 列，包含 **`detail_html`（富文本大字段）、`image_urls`/`image_asset_ids`（JSON）**，而 `ProductRow`（`product/model.rs:24-53`）这 3 个字段类型为非空 `String`/`Value`，后面构造 `MpProductCard`（`mp.rs:239-257`）时**根本不用 `detail_html`、`image_urls`、`image_asset_ids`**（卡片只用 `id, name, category_id, main_image_url, price_min_cents, price_max_cents, sku_count, published_at` 等）！
  3. 拉全部商品的所有未删 SKU：1 条 `SELECT id, product_id, price_cents FROM sku WHERE product_id = ANY($1) AND deleted_at IS NULL`（`:119-126`，`all_ids` 为空时不查），再 `fetch_stock_on` 拉全部 SKU 库存（1 SQL），在 Rust 中构建 `sellable_min: HashMap<i64, i32>`（`:130-145`）：**仅当 `all_stock.connected` 为 true** 时，遍历非 NULL `price_cents` 且 `all_stock.map.get(&sku_id).unwrap_or(0) > 0`（可用库存 > 0）的 SKU，按 `product_id` 取最低 `price_cents`。
  4. Rust 比较器（`:147-168`）的**精确排序键（三级，全部明确无并列歧义）**：
     - 第一级 `sort_price` = `sellable_min.get(&id).copied().or(product.price_min_cents)`（即可售 SKU 最低非空价 `Some`，无则回退 `product.price_min_cents`，再为 NULL 则 `None`）。`price_asc` 时 `a.cmp(&b)`，`price_desc` 时 `b.cmp(&a)`；但 **`(Some, None) => Less`、`(None, Some) => Greater`、`(None, None) => Equal`** —— 即 **`price_asc` 与 `price_desc` 都是 `sort_price NULLS LAST`**！（注意 `price_desc` 把 `Some` 降序、但 `None` 仍排最后，与 PG 默认 `ORDER BY price DESC` 的 `NULLS FIRST` 不同。）
     - 第二级 `right.published_at.cmp(&left.published_at)`：Rust 中 `Option<T>` 是 `None < Some(x)`，`right` 与 `left` 对调后 `None` 会被放在后面 → 等价 **`p.published_at DESC NULLS LAST`**。
     - 第三级 `right.id.cmp(&left.id)` → 等价 **`p.id DESC`**（`id` 为主键非空唯一，全序确定，任何两条商品排序结果严格确定）。
     - 例：有 2 个 SKU（100 分无货、200 分有货）的商品，`price_min_cents` 可能是 100（由全部 SKU 算的展示最低价字段），但本排序键 `sort_price` 是 **200**；无货 SKU 多便宜都不参与排序，这正是**为什么不能直接 `ORDER BY p.price_min_cents`** 的根本原因。
  5. 切页与重复查询：`all_products[start..end].to_vec()`（深拷贝 `ProductRow` 含 `detail_html`），然后**无论哪个分支**又在 `:210-225` 对切出的 `product_ids` 再查一次本页 SKU id（`SELECT id, product_id FROM sku WHERE product_id = ANY($1) AND deleted_at IS NULL`），sellable 分支用预加载的 `preloaded_stock = Some(all_stock)` 算 `sku_stock_summary`（`:226-238`），最终 `has_more = offset + items.len() as i64 < total`，并返回 `MpProductListResponse { items, page, page_size, total, has_more, sales_pending: true, inventory_connected: stock.connected }`（`:260-269`）。
- 现状 SQL 往返（每次请求同一 `conn` 上串行执行）：COUNT 1 + 全量 `product` 宽表 1 + 全量 `sku` 1 + 全量 `inventory_balance` 1（`all_sku_ids` 非空时）+ 本页 `sku` 1 + 本页 `inventory_balance` 0（复用 `all_stock`）= **4~5 条 SQL**，但第 2 条把**所有匹配上架商品的 `detail_html` 富文本**通过 PG→Rust 搬运并反序列化进 `String` 再深拷贝切页，是全链路最大浪费。现有相关索引：`idx_product_published(published_at DESC) WHERE status='on_sale' AND deleted_at IS NULL`（`20261224093000:67-69`）、`idx_sku_product(product_id, deleted_at)`（`:121`），`inventory_balance` PK `pk_inventory_balance(sku_id)`。

#### 【具体修改方案】

**方案 A（推荐）：同库 SQL 计算等价可售最低价排序键 + 窄列 CTE 分页取本页 id + 仅对本页商品回表查卡片数据**

1. 触发条件收窄：`use_sellable_price_sort` 仅在 `matches!(sort, "price_asc" | "price_desc") && self.realtime_inventory.is_some() && self.inventory.is_connected()` 时走新 SQL 分支（多出的 `self.realtime_inventory.is_some()` 用于保护 `realtime_inventory == None` 走外部库存网关的 mock/自定义网关测试场景——那些场景库存不在本库 PG，不能写进 SQL；生产 `realtime_inventory` 恒为 `Some` 不受影响）。若 `realtime_inventory` 为 `None` 则保留原 Rust 分支不变。

2. **两步 SQL（推荐，完全避开 `PRODUCT_COLUMNS` 无表前缀导致的列名歧义，且改动最小）**：
   - 第 1 步：**窄列候选 CTE + 可售最低价聚合 + 同序分页只返回本页 `product_id`**（仍用 `QueryBuilder<Postgres>` 以便原样复用 `Self::push_mp_filters` 自动编号 bind）：
     ```sql
     WITH candidate AS (
         SELECT p.id, p.price_min_cents, p.published_at
         FROM product p
         -- 这里拼 Self::push_mp_filters(&mut qb, &query)?（原文输出 WHERE p.deleted_at IS NULL AND p.status='on_sale' ...）
     ),
     sellable AS (
         SELECT s.product_id, MIN(s.price_cents) AS min_price
         FROM sku s
         JOIN candidate c ON c.id = s.product_id
         JOIN inventory_balance b ON b.sku_id = s.id AND (b.on_hand - b.locked) > 0
         WHERE s.deleted_at IS NULL AND s.price_cents IS NOT NULL
         GROUP BY s.product_id
     )
     SELECT c.id
     FROM candidate c
     LEFT JOIN sellable sm ON sm.product_id = c.id
     ORDER BY COALESCE(sm.min_price, c.price_min_cents) ASC NULLS LAST,  -- price_desc 时改为 DESC NULLS LAST
              c.published_at DESC NULLS LAST, c.id DESC
     LIMIT ... OFFSET ...   -- 用 qb.push_bind(i64::from(page_size)) / qb.push_bind(offset)，与现有一致
     ```
     - `candidate` 只物化 `id, price_min_cents, published_at` 三个窄列（几十字节/行），**完全不读 `detail_html`/`image_urls`/`image_asset_ids`**；且 `push_mp_filters` 生成的 `WHERE p.deleted_at IS NULL AND p.status = 'on_sale' AND ...` 内部别名恰好就是 `product p`，**逐字复用不用改一个字符**，bind 顺序与 COUNT 完全一致。
     - `sellable` 只聚合 `candidate` 中商品的 SKU（`JOIN candidate c ON c.id = s.product_id`），通过 `pk_inventory_balance(sku_id)` 关联可用库存 `b.on_hand - b.locked > 0`；只聚合这些候选商品而不全表扫无关 `sku`。
     - 排序、`LIMIT`、`OFFSET` 都在 PG 内完成，PG 只对 `(id, sort_price, published_at)` 窄元组做 Top-N 堆排序，返回本页 ≤`page_size`（默认 20）行的 `Vec<i64> page_ids`（用 `fetch_all` 按顺序取 `Vec<i64>` 即可保持行序）。
   - 第 2 步：**只查本页 `page_ids` 的完整 `ProductRow` 并按 `page_ids` 顺序重排**，库存只查本页 SKU：
     - 若 `page_ids` 非空：`SELECT {PRODUCT_COLUMNS} FROM product WHERE id = ANY($1)`（无 JOIN、列名无歧义，直接 `sqlx::query_as::<_, ProductRow>(&format!(...)).bind(&page_ids)`），在 Rust 里用 `let pos: std::collections::HashMap<i64, usize> = page_ids.iter().enumerate().map(|(i, id)| (*id, i)).collect(); rows.sort_by_key(|r| pos[&r.id]);` 精确恢复第 1 步的排序顺序（不需要再在 SQL 里拼 CASE WHEN，也不会因 id 数组顺序被 PG 重排）。
     - 然后复用原有 `:210-229` 的“本页 SKU id 查询 + `fetch_stock_on`”代码（即把 `preloaded_stock` 改为 `None` 走原 `None => self.fetch_stock_on(&mut conn, &all_sku_ids).await` 分支）来计算本页卡片的 `stock_total / sold_out / inventory_connected`。卡片库存结果与原版等价的原因：`sku_stock_summary(&sku_ids, &stock)`（`mp.rs:238`）只用当前卡片自己的 `sku_ids` 去 `stock.map` 里查值求和，第 1 版虽然 `stock.map` 装了全部 SKU 库存，但对每张卡片只取本卡片 SKU 的子集 → 数值完全相同；`stock.connected` 在正常 DB 下两版都是 `true`。
     - 顺带小优化（零契约）：第 2 步回表查 `ProductRow` 其实也不用 `detail_html`，但保留 `PRODUCT_COLUMNS` 仅查 ≤20 行代价极小且不用新建 Row struct，为最小 diff **保留 `PRODUCT_COLUMNS` 不动**；非 sellable 分支本期也不动，避免扩大变更面。

3. **如何证明 SQL 排序键与 Rust 代码严格等价（可写成逐条对照证明）**：
   - **可售最低价定义**：
     - Rust：`price_rows` 来自 `sku WHERE product_id = ANY(all_ids) AND deleted_at IS NULL` → 只含未删 SKU；过滤 `let Some(price) = price else { continue }`（`price_cents IS NOT NULL`）；过滤 `all_stock.map.get(sku_id).unwrap_or(0) > 0`（`available_stock_on` 中 map 值 = `(on_hand - locked).max(0)`，无 balance 行时 `unwrap_or(0)` = 0）；对这些行按 `product_id` 取最小 `price`（空集则该商品不在 `sellable_min` map 中）。
     - SQL：`sku s` 条件 `s.deleted_at IS NULL AND s.price_cents IS NOT NULL`（逐字对应前两个过滤）；`JOIN inventory_balance b ON b.sku_id = s.id AND (b.on_hand - b.locked) > 0`（`inventory_balance.sku_id` 是主键所以每个 `sku` 至多 JOIN 到 1 行 balance，绝不放大行数；无 balance 行 INNER JOIN 直接不命中 ↔ Rust map 默认 0 不 >0；`(on_hand - locked) > 0` ↔ `(on_hand - locked).max(0) > 0`，因为 `x.max(0) > 0` 当且仅当 `x > 0` 对整数恒成立）；`MIN(s.price_cents)` 对非 NULL 整数求最小，某商品没有任何满足条件的 SKU 行时 `GROUP BY s.product_id` 不产生该组 ↔ Rust map 无此 key。两者集合与值逐一对应。
   - **回退 `price_min_cents`**：Rust `sellable_min.get(&id).copied().or(price_min_cents)` 当 `Some(v)` 取 `v`、`None` 取 `price_min_cents`（后者可为 `Option<i32>`）↔ SQL `COALESCE(sm.min_price, c.price_min_cents)` 当 `sm.min_price` 非 NULL 取它、否则取 `c.price_min_cents`（`LEFT JOIN` 保证无 sellable 组时 `sm.min_price` 为 NULL）——数学上恒等。
   - **NULL 位置**：Rust 比较器显式 `(Some(_), None) => Less`、`(None, Some(_)) => Greater` 无论 asc/desc 都把 `None` 放后面 ↔ SQL `ASC NULLS LAST` 和 `DESC NULLS LAST` 都把 NULL 放最后（显式写出 `NULLS LAST` 不依赖 PG 默认设置）。
   - **二三级键**：Rust `right.published_at.cmp(&left.published_at)`（`right` 在前、`Option<DateTime<Utc>>` 的 `None < Some` → `Some` 按时间从新到旧，且 `None` 被当作最小值排到末尾）↔ SQL `c.published_at DESC NULLS LAST`；Rust `right.id.cmp(&left.id)` ↔ SQL `c.id DESC`。
   - **分页切片一致性**：Rust `start = offset as usize; end = min((offset + page_size) as usize, all_products.len()); if start >= len { [] } else { all_products[start..end] }` ↔ SQL `LIMIT page_size OFFSET offset`（对有限全序集合的第 `offset` 起最多 `page_size` 个元素，语义完全相等；且第三级 `id DESC` 唯一保证非确定并列不存在）。
   - **降级边界差异（必须如实列出的一点）**：原 Rust 代码在 `available_stock_on` 查询失败（DB 错误）时会捕获 Err 返回 `connected=false` → `sellable_min` 为空 → **退化为按 `price_min_cents` 排序并返回 HTTP 200 降级结果**；SQL 一体化后，库存子查询若报错会导致第 1 步整条 SQL 报错 → 走 `map_err(Self::db_error)` 返回 **500**。正常路径完全等价，差异仅在 DB 库存查询报错时的故障降级行为（届时同一 `conn` 上后续本页 SKU 查询大概率也会失败）。若负责人不能接受该极端边界差异，可用备选方案：第 1 步只按 `COALESCE` 不算库存（不对，会改变排序键）——所以更稳妥的备选是**接受这条明确的故障边界说明并在发布说明中写明**（DB 已故障时不返回按错误价格排序的误导性页面反而更合理），列入 D8 说明。

**方案 B：维护商品级“可售最低价”冗余字段（如 `product.sellable_price_min_cents`）**
- 思路：在 `product` 加冗余列（并可加部分索引 `WHERE status='on_sale' AND deleted_at IS NULL`），商品列表直接 `ORDER BY p.sellable_price_min_cents ASC NULLS LAST, p.published_at DESC NULLS LAST, p.id DESC LIMIT/OFFSET`（再索引条件下可免排序直出本页）。
- 为什么工作量与风险大（明确不建议）：
  - “可售”取决于 `inventory_balance.on_hand - locked > 0` 的**实时集合成员关系**，不只是商品改价/上下架：任何一笔订单锁库存（`locked` 增加使某 SKU 从有货变无货）、支付扣减、取消解锁、后台出入库、盘点调整，都可能改变某个商品的“最低有货 SKU 价格”，甚至让两个同价 SKU 互换时不变、缺货时跳到次低价。
  - 触发点遍布订单、库存、商品、后台调价等多个服务；库存每次变动若同步回写 `product` 行，会在**热点 SKU** 的 `inventory_balance` 行锁旁再引入对 `product` 行的 UPDATE 锁竞争与跨表写顺序（加重新增死锁风险），若不放在同事务更新又会产生库存已变而排序价未变的脏读窗口；每次 `on_hand/locked` 变动重算该商品所有 SKU 的最小可用价也是额外聚合查询写放大。
  - 价格筛选/改价本身还有审核/定时上下架逻辑。综合写放大与一致性风险远大于收益，**不推荐**。

**本期值不值得做的明确建议**：**建议做方案 A，不做方案 B。** 虽然清单把方向 7 标为 P2，但方案 A 是不改任何排序口径、只改 `list_products_mp` 单函数内部查询结构的低风险纯读优化，能同时消除①全量 28 列含 `detail_html` 搬运、②全量 SKU 价格+全量库存拉进 Rust 再 `to_vec()` 深拷贝、③Rust 全量比较排序三处开销；商品量级上万后，`price_asc` 25 QPS / P95 2.5s 的劣化会随在售商品数近似线性放大，早做收益确定。若本期研发排期极紧，它可排第二批（与第一批 P0 不冲突），但**代码改动量本身很小**。

#### 【SQL 与索引设计（含拟定迁移 up/down 草稿，只写在正文，不写入仓库）】

1. 方案 A 新增索引（支撑 `sellable` 中按 `s.product_id` 找该商品未删且有定价 SKU、按 `price_cents` 聚合；`inventory_balance` 侧用现有 `pk_inventory_balance(sku_id)` 无需新索引）：
   - 拟用文件名（时间戳大于现有最大版本 `20261229100000` 且与本文其他拟定迁移互不冲突）：
     `migrations/20261229120500_perf_sku_active_price_index.up.sql`
     `migrations/20261229120500_perf_sku_active_price_index.down.sql`
- **`.up.sql` 全文（`-- no-transaction` 必须位于文件第 1 字节、全文仅此 1 条 DDL）**：

```sql
-- no-transaction
CREATE INDEX CONCURRENTLY idx_sku_active_product_price ON sku (product_id, price_cents) WHERE deleted_at IS NULL AND price_cents IS NOT NULL;
```

- **`.down.sql` 全文（单条 DDL，`CONCURRENTLY` 在 PG 中同样不能放进显式事务块，故 down 也加 `-- no-transaction`）**：

```sql
-- no-transaction
DROP INDEX CONCURRENTLY IF EXISTS idx_sku_active_product_price;
```
   - 与现有 `idx_sku_product(product_id, deleted_at)`（`20261224093000:121`）的关系：现有索引第二列是 `deleted_at` 且无部分条件，适合 `WHERE product_id = $1 AND deleted_at IS NULL` 但不含 `price_cents` 顺序；新索引是部分索引（只收未删且 `price_cents` 非 NULL 的 SKU）并按 `(product_id, price_cents)` 有序，体积更小、可直接支撑分组内 MIN 聚合。两索引首列相同但用途不同，**首批保留 `idx_sku_product` 不删除**（稳定后可另案评估清理，且 sqlx 迁移 pair 一次只做一件事）。
   - 注意：`sku.price_cents` 列类型是 `INT` 可空（`20261224093000:106` 附近），`product.price_min_cents` 也是 `Option<i32>`，与 Rust `HashMap<i64, i32>` 类型精确对应，无溢出或精度问题。
2. 方案 B（不推荐，仅说明不给出执行 DDL）：需要 `ALTER TABLE product ADD COLUMN ...` 加冗余列 + 历史数据回填 + 触发器/应用双写改造与多模块回填脚本，远超单个索引迁移范畴；若未来立项必须单独评审迁移锁表与回滚方案，本文不展开。

#### 【等价性与风险论证】
- **正常路径（DB 正常）等价性**：三级排序键（`COALESCE(MIN(有可用库存SKU的非NULL价), price_min_cents)` 升降序且 `NULLS LAST`、`published_at DESC NULLS LAST`、`id DESC`）已与 `mp.rs:147-168` Rust 比较器逐项证明恒等；`LIMIT/OFFSET` 切片与 Rust `start..end` 切片等价；第 2 步 `WHERE id = ANY($1)` 按 `page_ids` 下标重排保证返回商品顺序与第 1 步分页顺序严格一致；卡片 `stock_total`、`sold_out`、`price_min_cents`、`price_max_cents`、`price_display`、`sku_count` 等字段仍由原映射代码基于同一页商品生成。
- **COUNT 与 `total`/`has_more`**：保持原有 `count_qb` 不变，`has_more = offset + items.len() < total` 公式不变。
- **多语句快照说明**：原代码在同一 `&mut conn` 上**未开事务**，本来就是多条独立 autocommit SELECT（COUNT、全量 product、全量 sku、库存）之间可能穿插并发改价/上下架；新代码同样是同一 `conn` 上的 2~4 条顺序 autocommit SELECT（COUNT、CTE 分页 id、本页商品、本页 SKU/库存），并发写期间“第 1 步看到的排序”和“第 2 步回表看到的商品字段”在极端并发改价下仍遵循 READ COMMITTED 各语句快照语义——原代码全量 `ProductRow` 一次读出反而自带价格字段快照，新代码第 2 步可能读到刚改的最新 `price_min_cents` 而排序用的是第 1 步瞬间的旧 `sort_price`（**仅在毫秒级并发改价与翻页同时发生的瞬间可能出现相邻页轻微错位或卡片显示价与排序瞬间价不一致**）。原代码本身在两次请求翻页之间也会因改价/库存变化出现跨页错位，单页内一致性更好。若要求单页内严格同一快照，可对这两条 SELECT 包一层只读事务或合并为单条 SQL（`WITH page AS (...) SELECT {p.前缀列} FROM product p JOIN page ON ... ORDER BY page.rn` 配显式 `p.` 列清单常量），作为实施时的可选加强项列出（默认两步 autocommit 已足够低风险）。
- **风险点汇总**：① `QueryBuilder` 拼 CTE 时 `push_mp_filters` 必须在 `candidate` 的 `FROM product p` 之后、闭合 `)` 之前调用，不能把 `LIMIT` 放到括号外导致括号不匹配——用纯单测断言 `qb.sql()` 字符串结构与占位符连续性；② `realtime_inventory` 非 `Some` 的 mock 测试必须保留原 Rust 分支；③ 库存查询失败时从“降级 200 按 `price_min_cents` 排”变为“500”，已在上文和 D8 明确告知。
- **性能预期（基于代码与机制推断，非远端实测）**：PG→API 传输从“全部匹配商品 × 28 宽列（含富文本）+ 全部 SKU + 全部库存”降为“本页 20 个 id + 本页 20 条商品行 + 本页 SKU 及库存”，网络字节和 Rust 内存分配/深拷贝通常下降 **1~2 个数量级**（取决于在售商品数和 `detail_html` 平均大小）；PG 排序从外部可能溢写磁盘的宽行排序变为内存中几十字节窄元组的 Top-N 堆排序，索引上线后 `sellable` 只查候选商品 SKU 并走 `pk_inventory_balance`，`price_asc/desc` P95 与 PG CPU 应有数量级改善（以隔离环境压测和线上灰度实测为准，不虚报具体 QPS）。

#### 【接口契约与可观察行为变化：无 / 有（具体说明）】
- **正常业务条件下：无**。请求参数（`sort=price_asc/price_desc`、`page`、`page_size`、`category_id`、`keyword`）、响应字段结构、默认分页、`has_more` 公式、排序顺序（包括 `NULLS LAST`、二级发布时间、三级 id）均与现状一致。
- 有两处边界/瞬时可观察差异需如实声明：
  1. 库存子查询发生 DB 错误时，原代码降级为按 `price_min_cents` 排序返回 200 且 `inventory_connected=false`（同时卡片库存变 0），新方案第 1 步 SQL 失败返回 500（正常库存无货不是错误，不受影响，照常走回退价排序）。
  2. 并发改价恰好发生在第 1 步与第 2 步两条 autocommit SELECT 之间（亚秒级窗口）时，排序顺序用第 1 步快照、卡片显示字段可能含第 2 步刚提交的改价；若采用合并单条 SQL 或只读事务则消除该瞬时差异（可把合并单条 SQL 作为实现首选进一步消除它，见下方单测）。

#### 【风险等级】
- 方案 A（SQL 等价排序 + 窄 CTE 分页 + 本页回表）：**中低**（纯读路径、无数据迁移写风险、有精确等价证明；主要风险在 QueryBuilder 括号/绑定拼接细节与故障降级差异，单测与 EXPLAIN 可直接覆盖）。
- 方案 B（冗余可售最低价字段 + 库存变动联动重算）：**高**（跨模块写放大、热点行锁竞争、脏读窗口与回填一致性风险）。

#### 【本地单元测试方案】
1. **排序键等价属性测试（纯 Rust，不连库）**：
   - 实现测试内参考函数（直接照抄 `mp.rs:147-168` 原 Rust 比较器逻辑）和模拟 SQL `ORDER BY COALESCE(..., ...) ... NULLS LAST` 语义的键映射函数（把 `Option<i32>` 映射为 `(is_none_rank, value_or_0)`，ASC 时 `None` 排后，`DESC` 时 `Some` 按降序排但 `None` 仍排后；发布时间 `Option` 按 `DESC NULLS LAST`；`id` 按 `DESC`）。
   - 用确定性种子随机生成 1,000 组商品集合（覆盖 `price_cents = None`、负数/0 价、`price_min_cents = None`、部分 SKU 有 `on_hand - locked > 0`、部分 `on_hand = locked`（可用 0）、部分 SKU 无 `inventory_balance` 行、`on_hand < locked` 超锁异常值（验证 `(on_hand-locked).max(0) > 0` ↔ `on_hand - locked > 0` 对负数恒等！）、`published_at` 为 `None`、多商品排序键完全相同的并列组）。
   - 对 `price_asc` 与 `price_desc`、各 `page`/`page_size` 切片，断言两种实现的 `Vec<i64>` id 序列**完全相等**（特别覆盖 `on_hand - locked < 0` 的边界：`(on_hand-locked).max(0)` 为 0 不 >0，`on_hand - locked` 为负也不 >0 → 恒等成立）。
2. **SQL 生成与参数绑定测试（`QueryBuilder` 不执行）**：构造带 `category_id` 与含特殊字符 `!%_` 的 `keyword` 的 `MpProductQuery`，生成排序 `QueryBuilder` 后调用 `qb.sql()` 断言：
   - 包含 `WITH candidate AS (`、`FROM product p`、`WHERE p.deleted_at IS NULL AND p.status = 'on_sale'`、`p.category_id =`、`p.name ILIKE`、`ESCAPE '!'`、`JOIN inventory_balance b ON b.sku_id = s.id AND (b.on_hand - b.locked) > 0`、`COALESCE(sm.min_price, c.price_min_cents)`、方向对应的 `ASC NULLS LAST` 或 `DESC NULLS LAST`、`c.published_at DESC NULLS LAST, c.id DESC`；
   - `price_desc` 绝不把尾部写成 `DESC NULLS FIRST`；
   - 占位符从 `$1` 开始连续无跳号（用正则统计 `$n` 最大值与 distinct 数相等），圆括号配对平衡；第 2 步 SQL 不包含 JOIN 故 `PRODUCT_COLUMNS` 无歧义。
3. **本页回表保序重排纯函数测试**：给定 `page_ids = [30, 10, 20]`，模拟 DB `WHERE id = ANY` 乱序返回 `[10, 20, 30]`，调用抽出的 `reorder_by_ids(rows, &page_ids)` 辅助函数后断言顺序精确为 `[30, 10, 20]`；`page_ids` 为空时不发起 `ANY($1)` 查询直接返回空列表（与 Rust `start >= len` 一致）；`total` 与 `has_more` 沿用原公式测试。
4. **隔离环境集成测试（本次未运行，实施时由负责人批准环境执行）**：造若干商品含不同库存/NULL 价/相同价格不同发布时间，分别对旧 Rust 分支（临时保留参考）和新 SQL 分支在相同数据集下逐页对比 `items` 的 `id` 列表与全部响应字段 100% 相等（把原 Rust 排序函数保留为测试参考即可在本地隔离库对拍）。

#### 【预计改动文件列表】
- `crates/infra/src/product/mp.rs`（`list_products_mp` 的 `use_sellable_price_sort` 条件加 `self.realtime_inventory.is_some()`，分支改为窄 CTE 分页取 `page_ids` + 本页回表保序重排 + 本页 SKU/库存查询；非 sellable 分支不动；可附模块内单测）
- 迁移文件（实施时新建，不在本次调研写入仓库）：
  - `migrations/20261229120500_perf_sku_active_price_index.up.sql`
  - `migrations/20261229120500_perf_sku_active_price_index.down.sql`
  - 同步按 `migrations/README.md` 规范补登 README 表格（以及确认是否补登之前漏登的 7 个版本，见 D11）
- `crates/api` 下商品 MP 集成测试文件（若负责人批准在隔离库补对拍集成测试，实施时定位现有 `product` 测试文件；不新增文档文件）。
- 方案 B 若未来单独立项才会涉及 `product` 表迁移与 `inventory`/`order`/`product` 多模块写路径，本方案不推荐也不列入本期文件清单。

### 方向 8 后台角色权限缓存与数据分析防击穿（P2）

#### 【代码现状事实】

**（一）后台角色权限加载与变更点（已逐处核准）**
- `SettingsService` 定义在 `crates/infra/src/settings/service.rs:373-376`，字段只有 `pool: PgPool, phone_key: ...`（无 Redis client、无 `Clock`、无 `#[derive(Clone)]`，由 `AppState` 以 `Arc<SettingsService>` 共享）。会话鉴权入口 `authenticate_session`（`:445-503`）每次请求在池上独立执行：
  1. `SELECT ... FROM admin_session s JOIN admin_user u ... JOIN role r ...`（查 `s.expires_at, s.last_seen_at, s.revoked_at, u.role_id, u.status, u.is_super` 等）；
  2. 方向 3 节流前的 `UPDATE admin_session SET last_seen_at = $2 WHERE id = $1`（节流后多数请求省掉）；
  3. `load_role_permissions`（`:422-443`）：先判 `row.is_super == 1`（`:491` 传入或直接判断）——**超管直接遍历内存常量 `PERMISSION_CATALOG` 生成权限集合，0 SQL**；非超管执行：
     ```sql
     SELECT p.code FROM role_permission rp
     JOIN permission p ON p.id = rp.permission_id
     WHERE rp.role_id = $1 AND (p.type <> 'menu' OR p.code = 'platform:read')
     ORDER BY p.code
     ```
     `role_permission` 主键是 **`(role_id, permission_id)`**（`migrations/20261224180000_create_settings_module.up.sql:35`），`permission.id` 也是主键；`rp.role_id = $1` 走主键前缀定位该角色几十行权限，再按 PK `p.id` 查 `permission` 并做内存排序，数据量小、无慢查询实测证据（基线里后台普通读没把它列为慢项；权限表本身也不是 PG CPU 热点）。
- **所有会改变“账号→权限”映射的操作**（全仓检索核对）：
  - `save_role_permissions`（`settings/service.rs:2184-2252`）：事务内先 `DELETE FROM role_permission WHERE role_id = $1`（`:2229` 附近），再**逐条循环 INSERT** 新权限（`:2241-2248`），最后 commit；前置校验 `is_system == 1` 的系统角色禁止改权限（`:2208-2219`）。**改的是已存在 `role_id` 的权限集合内容**（影响所有挂该角色的账号）。
  - `create_role`（`:1918` 起）与 `delete_role`（`:2128` 起）：创建新 `role_id` 或删除不再使用的角色（写 `role_permission`），不影响存量其他 `role_id` 的权限内容。
  - `update_account`（`:1378` 起）修改账号 `role_id`、禁用/启用账号 `status`、重置密码等：**每次请求 `authenticate_session` 的第一步 JOIN SELECT 都会实时重新读到最新 `u.role_id`、`u.status`、`s.revoked_at`、`s.expires_at`**，因此改角色、禁用账号、登出吊销 session、改密踢下线的生效都不依赖权限集合缓存，仍然是实时的。
  - `is_super`：存于 `admin_user.is_super SMALLINT`，部分唯一索引 `uk_admin_super` 保证全库至多 1 个 `is_super = 1`（迁移 `:44, :55`）；代码中**没有 `UPDATE admin_user SET is_super` 的路径**（创建后不变），且超管权限走内存常量不经 `role_permission`。

**（二）数据分析缓存、鉴权顺序与冷查询（已逐处核准）**
- 常量与缓存接口：`CACHE_TTL_SECONDS = 300`（`crates/domain/src/analytics.rs:14`）；`AnalyticsService`（`crates/infra/src/analytics/mod.rs:100-109`）字段为 `pool, operation_log, clock, cache, alert, cal_version, query_timeout_ms, export_signing_secret`（无 `Clone` 派生，`AnalyticsService::new` 在 `:112-123` 初始化，`AppState` 中以 `Arc` 共享）。`cache_get`（`mod.rs:141-150`）在 Redis 错误或反序列化失败时仅 `warn` 并返回 `None`（降级回源 DB）；`cache_set`（`mod.rs:152-158`）调 `self.cache.set(key, &raw, CACHE_TTL_SECONDS)`，失败只 `warn`。
- key 组成（**冒号分隔字符串，不是 JSON**，修正表第 32 条已核准）：
  - `overview`：`"anl:overview:{cal_version}:{start}:{end}:{kind}:{cats_csv}:{op_id}:{compare_enabled}"`（`analytics/queries.rs:988-1006`）。
  - `goods` / `category` / `distributors` / `users`：`anl:goods:...`（13 段，`dimensions.rs:367-385`）、`anl:category:...`（14 段，`:694` 起）、`anl:distributors:...`（11 段，`:1082-1098`）、`anl:users:...`（`:1497` 起），都包含 `cal_version`、日期范围、`scope.kind`、`scope.category_ids` CSV、`scope.operator_id.unwrap_or(0)` 以及各自的筛选/排序/分页参数（goods 还含 `category_id, keyword, sort, order, page, page_size`；distributors 含 `keyword, top_limit, page, page_size`）。
  - **只有含今天才缓存**：overview `includes_today = start <= today && end >= today`（`queries.rs:987-988`），goods/category/distributors/users 用 `includes_today(start, end, today)` 得 `includes_now`（`dimensions.rs:364-365, 692, 1080, 1495`）；**纯历史区间 `cache_key = None`，既不读也不写 Redis**。因此纯历史区间的任何并发请求都会直接回源 DB（是否刻意为之：从 `today_cache_seconds` 字段命名看是有意只缓存当日实时数据，纯历史可能期望看到最新重算/补单修正结果）。
- 鉴权与防越权顺序（无越权读缓存问题）：
  1. `require_read`（`mod.rs:223-236`）最先执行，无权限写 denied 日志并 403；
  2. `authorize_scope`（`mod.rs:282` 起 → `effective_scope` `:255-279`）在 `cache_get` **之前**执行：超管直接 `ScopeFilter::all()`；非超管查 `SELECT data_scope, category_ids FROM analytics_role_scope WHERE role_id = $1`（`role_id` 为 PK，1 次小点查；查不到配置行时回退 `ScopeFilter::all()`），并校验请求 `scope` 参数与角色固定范围一致（不一致写日志并 403）；
  3. goods/category 在 `cache_get` **之前**还做了分类树查询 `stock_children_map()`（1 SQL）以及 `category_id/parent_id` 越权与有效分类交集计算（`dimensions.rs:326-361, 653-689`）；
  4. 然后才进 `cache_get`（overview `queries.rs:1007-1012`、goods `dimensions.rs:389-394`、distributors `:1102-1107`），命中时只把 `cached.freshness.cache.hit = true` 返回。因为 key 中嵌入的是**经过 `authorize_scope` 收敛后的有效 `scope`**（不是用户随便传的原始参数），不同角色/数据范围不会串缓存。
- Redis 客户端自身开销（额外发现）：`crates/infra/src/cache.rs` 的 `RedisCache` 自实现 RESP 协议，`command_inner`（`:121` 起）**每次执行 Redis 命令都 `TcpStream::connect` 新建一条 TCP 连接**，若配置了密码先发 `AUTH`、配置了非默认 DB 先发 `SELECT`（每条命令独立 write/read），再发目标 `GET`/`SET`，结束直接 drop 连接（`REDIS_TIMEOUT = 400ms`）。后果：① 每次缓存命中也要付出 TCP 三次握手 + AUTH/SELECT + GET 共 **1~4 次内网往返**；② 高并发命中时（实测命中 108~114 QPS）每秒新建并关闭上百条 TCP 连接，内核侧堆积大量 `TIME_WAIT` socket（进程 fd 在 close 后已释放，不直接推高进程 FD 到 `LimitNOFILESoft=1024`，但占用临时端口与内存，极端时可能遇到临时端口耗尽 `EADDRNOTAVAIL`）。
- 冷查询慢的内部结构：
  - `compute_day_live`（`queries.rs:49-248`）一次要执行十几条 SQL（订单汇总、商品行汇总、`fill_day_breakdown` 各维度等），且内部多条查询用 `&self.pool` 各自取还池连接（如 `first_paid` 那条在 `:211` 就是 `.fetch_one(&self.pool)`），在连接池 32/32 占满的环境下既加剧池排队又拉长总耗时。
  - 非 `All` 数据范围（`scope.kind != All`）时，overview 在 `queries.rs:951-961`、goods/category/distributors 在 `dimensions.rs:538-549, 888-899, 1253-1260` 用 `while` 循环**按天串行调用 `compute_day_live`**（范围 N 天就是 N 倍 `compute_day_live` SQL 数）。
  - `fill_day_breakdown` 里的 `distributor_rows` 查询（`queries.rs:432-482`）**无条件执行**，其结果被赋值给 `DayLive.distributors`（`queries.rs:464`）。已核实 `DayLive.distributors` 的下游消费者：`admin_distributors` 聚合（`dimensions.rs:2114` 遍历 `live.distributors`）**确实需要它**；同时 `compute_day_live` 也被**导出任务**（`export.rs:1634, 1647` 调 `compute_day_live` 后读 `live.distributors`，另 `:202, :216` 读其长度）和**预聚合 ETL**（`etl.rs:212` 遍历 `live.distributors` 写 `stat_distributor_daily`）直接调用。只有 `overview/goods/category` 的卡片计算不读它（`DayLive::has_data()` 在 `queries.rs:1588-1597` 只检查 `gmv, paid_orders, refund_amount, refund_orders, new_users, order_users, commission_*` 等标量字段，不读向量）。
  - `stock_total_at`（`queries.rs:541-574`）每次执行：
    ```sql
    SELECT DISTINCT ON (sku_id) on_hand_after FROM inventory_ledger
    WHERE created_at < $1 ORDER BY sku_id, id DESC
    ```
    Category 范围还要 `JOIN sku s / product p` 过滤 `p.category_id = ANY($2)`。`inventory_ledger` 现有 `idx_ledger_sku_created` 实际是 **`(sku_id, id DESC)`**（第二列不是 `created_at`，修正表第 14 条），不含 `on_hand_after` 覆盖列 → 每个 SKU 都要回 heap 取 `on_hand_after` 并过滤 `created_at < $1`；而且按天循环里第 D 天的 `end_ts` 就是第 D+1 天的 `start_ts`，**同一个时间点在一轮循环里被查了两遍**（既多一倍扫描开销，又在非事务 `&self.pool` 下可能读到两次不同快照导致当天期末库存 ≠ 次日期初库存）。
  - `user_active / user_repeat / new_gmv / old_gmv` SQL（`queries.rs:182-203`，完整原文见下）：
    - 同一时间段 `[ $1, $2 )` 的 `orders` 被 `day_users`（`SELECT DISTINCT o.user_id`）和 `day_orders`（`GROUP BY o.user_id`）**扫了两遍**；
    - `first_paid` CTE 对命中用户扫描其全部历史订单（`o.paid_at < $2` 无下界）后执行 `MIN((o.paid_at AT TIME ZONE 'Asia/Shanghai')::date)` + `GROUP BY o.user_id`；现有 `idx_orders_paid_at(paid_at) WHERE paid_at IS NOT NULL` 和 `idx_orders_paid_user(paid_at, user_id) WHERE paid_at IS NOT NULL`（`20261225220000:171-172`，**被 `api/tests/analytics_tests.rs:5393-5394` 断言存在，绝不能删**）都是 `paid_at` 在前、`user_id` 在后，不利于 `o.user_id IN (...) AND o.paid_at < $2` 按用户定位各用户最早一笔订单。

#### 【具体修改方案】

**（一）后台角色权限缓存：本期明确不做（推荐），同时给出若拍板要做的安全备查方案**

- **不推荐本期做的理由**：
  1. 收益小：`load_role_permissions` 非超管只是主键前缀 `rp.role_id` 几十行的小查询，超管本来 0 SQL；基线压测中后台读慢的主因已明确是订单 N+1、日志宽表/排序、库存流水，而非角色权限查询。
  2. `SettingsService` 目前无 Redis、无统一 Clock（鉴权里直接用 `Utc::now()`），加缓存要新引入进程内 TTL 状态与并发回填保护；虽然它目前单实例部署，但团队规范要求考虑多实例演进，引入缓存必然带来“权限撤销后最长 TTL 窗口内仍生效”的一致性折损（`save_role_permissions` 里 `is_system = 1` 角色本身不改，运营角色改权限时管理员预期保存即生效）。
  3. 会话禁用、登出、改密、`role_id` 变更本来就由每请求第一步 `admin_session JOIN admin_user` 保证即时生效，缓存权限带来的边际收益不足以抵消安全语义评审成本。
- **备查方案（若 D9 拍板做）**：
  - 缓存 key 显式包含 `(role_id, is_super)`（`is_super` 按要求体现在 key 里；实际上 `is_super = true` 分支 0 SQL 可直接返回内存 `PERMISSION_CATALOG` 不进缓存，只有 `(role_id, false)` 项真正存数据）。
  - 存储：容量硬上限 **256 条**的 `Arc<std::sync::Mutex<HashMap<(i64, bool), PermCacheEntry>>>`（`PermCacheEntry { epoch: u64, loaded_at: Instant, perms: Arc<HashSet<String>> 或 Vec<String> }`，权限列表转成 handler 所需的集合类型时 clone 或存 `Arc` 共享只读集合，视 `Principal` 字段类型最小改动接入），单条几十~百余个权限字符串，总内存上限 **< 1 MB**，超出容量时清空或按最旧 `loaded_at` 淘汰（实现最简单：超过 256 条时全清重建，避免引入复杂 LRU crate）。
  - TTL **10~15 秒** + `save_role_permissions`（以及其他修改 `role_permission` 的写操作）在**事务 commit 成功后**做主动失效：
    - 失效方式用**全局单调递增 epoch（`Arc<AtomicU64>`）**：读路径先 `let e = epoch.load(Ordering::Acquire)`，查库完成准备插入缓存时加锁检查 `epoch.load(Ordering::Acquire) == e` 才插入；`save_role_permissions` commit 成功后先 `epoch.fetch_add(1, Ordering::Release)` 再清空 map。这样并发在途的慢 SELECT 即使读的是 commit 前的旧权限，也无法在 commit 后把旧值回填进缓存（消除经典 check-then-act 回填竞态）。
    - `std::sync::Mutex` 只在查缓存、插缓存的纯同步代码段持有，**绝不跨 `.await` 持有**（查库前先释放锁，查完再获取锁写入）。
  - 一致性边界如实说明：单实例下 commit 后主动失效使改权限几乎立即生效；未来若多实例部署，其他实例只能等 ≤10~15s TTL 过期（或另接 Redis pub/sub 失效广播，工作量另算）。登出、禁用账号、改密、`role_id` 调整因不缓存 session 鉴权 SELECT 而**完全即时生效**。

**（二）数据分析防击穿（推荐做）**

1. **进程内 single-flight（合并同 key 并发回源）——推荐用 `tokio::sync::watch` + RAII Guard，不用常驻 `OnceCell` 结果缓存**
   - **为什么不用常驻 `OnceCell` 缓存结果**：`OnceCell` 一旦初始化成功就永久保存值，会绕过 Redis 的 300s TTL 和 `today_cache_seconds` 设计，导致当天数据一直不刷新；若用 `OnceCell<Result<T, E>>` 存错误还会让该 key 永久中毒。因此进程内只做**“在途请求合并表（in-flight map）”**，结果仍只缓存到原有 Redis（300s TTL），内存里查完即删、不驻留数据。
   - 数据结构（加在 `AnalyticsService` `mod.rs:100-109` 和 `AnalyticsService::new` `:112-123`）：
     ```rust
     // mod.rs 顶部或私有模块中
     struct InflightSlot<T> {
         tx: tokio::sync::watch::Sender<Option<T>>,
     }
     struct InflightGuard<T> {
         key: String,
         map: Arc<std::sync::Mutex<HashMap<String, Arc<InflightSlot<T>>>>>,
         slot: Arc<InflightSlot<T>>,
     }
     impl<T> Drop for InflightGuard<T> {
         fn drop(&mut self) {
             if let Ok(mut map) = self.map.lock() {
                 // 仅当表里仍是本 leader 的 slot 才删除（防 ABA 误删新 leader）
                 if map.get(&self.key).map(|cur| Arc::ptr_eq(cur, &self.slot)).unwrap_or(false) {
                     map.remove(&self.key);
                 }
             }
         }
     }
     // AnalyticsService 新增字段（4 张类型明确的在途表，无 downcast；若含 users 同模式再加第 5 张）：
     overview_inflight: Arc<std::sync::Mutex<HashMap<String, Arc<InflightSlot<OverviewResponse>>>>>,
     goods_inflight: Arc<std::sync::Mutex<HashMap<String, Arc<InflightSlot<GoodsListResponse>>>>>,
     category_inflight: Arc<std::sync::Mutex<HashMap<String, Arc<InflightSlot<CategoryListResponse>>>>>,
     distributors_inflight: Arc<std::sync::Mutex<HashMap<String, Arc<InflightSlot<DistributorListResponse>>>>>,
     ```
     - **类型落地最简方式**：四个端点的 `T` 不同（`OverviewResponse / GoodsListResponse / CategoryListResponse / DistributorListResponse`，均已核实派生 `Clone`，见 `domain/src/analytics.rs:711, 756, 800, 885`），为免去动态类型 downcast，推荐在 `AnalyticsService` 放 4 个泛型字段或一个泛型 helper 接收 `&self` 对应的 map 引用，例如 `overview_inflight: Arc<std::sync::Mutex<HashMap<String, Arc<InflightSlot<OverviewResponse>>>>>`（其余类推，或只给四个主端点加，users 可顺带复用同一模式）。每个 map 容量由在途 key 数自然限制（不同时间范围/分页组合数量有限；极端伪造参数刷不同 key 时，由于每个 key 过期或完成后立即从 map 删除，map 大小 ≤ 当前正在执行的请求数，**不会无限增长**，且可用 Semaphore 限制同时回源数作为可选保护）。
   - 通用单飞执行 helper（伪代码精确到控制流）：
     1. 调用位置：严格放在现有 `require_read`、`authorize_scope`、参数/分类越权校验以及**第一次 `cache_get` miss 之后**，包住现有的 `timeout(query_timeout_ms, compute_*_inner)` + `cache_set` + `degraded_*` 整段回源逻辑。**鉴权绝不移进 leader 里共享**（leader 和每个 follower 各自都先完成自己的 `require_read`/`authorize_scope`，只是回源计算合并；由于缓存 key 本身含有效 scope，合并的也是同一有效 scope 的查询）。
     2. 仅当 `cache_key` 为 `Some(key)`（含今天区间）时默认启用；`cache_key == None`（纯历史区间）默认也**建议启用进程内 single-flight**——注意：纯历史 single-flight 不缓存结果到内存、也不写 Redis，只是把同一毫秒窗口内完全同参数（含 `scope` 与筛选/分页参数）的并发重复回源合并成 1 次 DB 查询，其余先后到达的独立请求照常实时查库，**不改变纯历史区间的时效语义**（若负责人担心，可在 D10 单独选择“纯历史也合并”或“只合并含今天”）。
     3. leader 竞争：锁内查 map：若无 entry，创建 `watch::channel(None)`（初始值 `None` 表示尚无结果），构造 `Arc<InflightSlot<T>>` 放入 map，构造 `InflightGuard`（guarded scope 保证函数无论正常 return、`?` 提前返回、超时转 `degraded`、还是 panic/future 被外层取消 drop，guard 的 `Drop` 都会把 key 从 map 移除，且 guard drop 时 `tx` 随 slot 引用计数归零而 drop → 所有等待者 `rx.changed().await` 立刻收到 `Err(Closed)`，**绝不永久挂起**）。注意 `std::sync::Mutex` 锁只在同步块里短暂持有，离开块才 `.await`。
     4. leader 执行原回源闭包得到 `res: Result<T, AppError>`：
        - 若 `Ok(ref v)`：先 `let _ = slot.tx.send(Some(v.clone()));`（唤醒 followers），再返回 `res`（`Ok` 分支里原有的 `cache_set` 照常执行——顺序上建议**先 `cache_set` 成功后再 `send(Some(v))`**，这样 follower 收到唤醒后若因超时重试读 Redis 也能直接命中！即使 `send` 比 `cache_set` 早一点，follower 拿到的也是刚算出的新值，同样新鲜且准确）。
        - 若 `Err(e)`（仅可能来自 `degraded_*` 自身失败，因为原回源超时/计算错误已被转成 `degraded_*`）：不发送 `Some`，guard drop 关闭 channel，followers 收到关闭后走有限重试。
     5. follower 分支（锁内发现已有 entry）：clone `slot` 的 `watch::Receiver` 后立即释放锁，执行带超时的等待：
        ```rust
        let wait_fut = async {
            let mut rx = rx;
            loop {
                let current = { rx.borrow().clone() }; // 显式块结束 Ref，绝不跨 await 持锁/借用
                if let Some(v) = current { return Some(v); }
                if rx.changed().await.is_err() { return None; }
            }
        };
        let shared = tokio::time::timeout(wait_budget, wait_fut).await.ok().flatten();
        ```
        - `shared == Some(v)`：直接返回 `Ok(v)`（clone 自 leader 的刚计算结果；该结果的 `freshness.cache.hit` 保持 `false`——因为本次确实没直接命中 Redis，符合字段语义）。
        - `shared == None`（leader 被取消/panic/异常关闭或等待超时）：**有限重试最多 1 次**——先再调一次 `self.cache_get::<T>(key).await`（若 leader 在 drop 前已完成 `cache_set`，这里直接命中，连 DB 都不用碰）；仍未命中则**回到步骤 3 重新竞争 leader**（通过 `for attempt in 0..=1` 循环包裹整个“竞争→leader/follower”结构，最多 2 轮，第 2 轮强制自己当 leader 执行本地回源），彻底避免无限循环或雪崩重试。
   - 为什么对**超时降级**尤其有效：现在冷查询超时（`query_timeout_ms`）会走 `degraded_*` 返回 200 降级响应且**不写 Redis**（`queries.rs:1037-1044`）。没有 single-flight 时，TTL 到期瞬间并发 50 个请求会同时打 50 份重 SQL 到 2 核 PG，互相拖到全部超时全部降级，下一波继续冲击，形成**降级风暴**。有了 single-flight，N 个并发同 key 请求只有 1 个 leader 真正打 DB，followers 共享这 1 份结果（包括超时降级结果，`Ok(v)` 共享），DB 回源压力从 N 倍直接降为 **1 倍**。
   - 顺带建议的配套小项（可选，见 D14）：
     - 给 `cache.rs` 的 `RedisCache` 加**有上限的连接复用**（例如 4 条长连接 `Vec<Arc<tokio::sync::Mutex<Option<TcpStream>>>>` + `AtomicUsize` 轮询选连接，每条连接固定复用；遇到连接断开/读写错误时该 slot 重建连接并重试 1 次；`GET`/`SET` 都是幂等缓存操作，重试安全）。内存和 FD 上限固定（仅 4 条 TCP fd，对 `LimitNOFILESoft=1024` 毫无压力），消除每请求 TCP 握手与 AUTH/SELECT 额外 RTT 和 TIME_WAIT 累积。与 single-flight 相互独立，可分开上线。

2. **冷查询 `first_paid` 等价 SQL 优化（不改统计口径，强烈推荐同批做）**
   - 用下面 SQL **原样替换** `queries.rs:182-203` 的字符串内容（`.bind(start_ts).bind(end_ts).bind(stat_date).bind(kind).bind(&cats).bind(op)` **6 个 bind 及其顺序一字不改**，外层 4 个聚合表达式也一字不改）：

     ```sql
     WITH day_orders AS MATERIALIZED (
         SELECT o.user_id, COUNT(*)::bigint AS orders, SUM(o.pay_amount)::bigint AS gmv
         FROM orders o
         WHERE o.paid_at IS NOT NULL AND o.paid_at >= $1 AND o.paid_at < $2 AND {cond}
         GROUP BY o.user_id
     )
     SELECT COALESCE(COUNT(*), 0)::bigint,
            COALESCE(COUNT(*) FILTER (WHERE d.orders >= 2), 0)::bigint,
            COALESCE(SUM(CASE WHEN f.first_day = $3::date THEN d.gmv ELSE 0 END), 0)::bigint,
            COALESCE(SUM(CASE WHEN f.first_day < $3::date THEN d.gmv ELSE 0 END), 0)::bigint
     FROM day_orders d
     CROSS JOIN LATERAL (
         SELECT (o.paid_at AT TIME ZONE 'Asia/Shanghai')::date AS first_day
         FROM orders o
         WHERE o.paid_at IS NOT NULL AND o.paid_at < $2 AND {cond}
           AND o.user_id = d.user_id
         ORDER BY o.paid_at ASC LIMIT 1
     ) f
     ```
     （注：`{cond}` 为代码里已有的 `let cond = order_scope_cond(4, 5, 6);` 变量插值两次，引用的参数仍是 `$4/$5/$6` 与固定别名 `o`——内层 LATERAL 子查询表别名保持叫 `o`，`order_scope_cond` 字符串（`domain`/`analytics/model.rs` 的 `order_scope_cond`）里引用的就是 `o.id`，直接兼容无需改动。）

3. **请求内 `stock_total_at(ts)` 去重（不改口径的附加小优化）**
   - 在非 `All` 范围按天循环（overview `queries.rs:951-961` 及 goods/category/distributors `dimensions.rs:538-549, 888-899, 1253-1260`）外创建一个请求局部的 `let mut stock_memo: std::collections::HashMap<DateTime<Utc>, i64> = HashMap::new();`（容量随天数 `N+1`，单请求结束即释放，O(N) 内存，无跨请求一致性问题）。
   - **不破坏现有调用方签名的薄包装实现**：已核实 `compute_day_live` 的精确签名为 `pub(crate) async fn compute_day_live(&self, stat_date: NaiveDate, scope: &ScopeFilter) -> Result<DayLive, AppError>`（`queries.rs:49-53`），被 `export.rs:1634, 1647` 和 ETL 直接调用。因此**保留该公开(crate)包装方法原签名不变**，方法体改为直接调用新增私有方法 `compute_day_live_inner(&self, stat_date: NaiveDate, scope: &ScopeFilter, stock_memo: Option<&mut HashMap<DateTime<Utc>, i64>>) -> Result<DayLive, AppError>` 并传 `None`（`scope` 是引用 `&ScopeFilter`，memo 只在方法内同步使用、不跨 `.await` 借用冲突即可通过把 memo 参数放在内部非跨迭代持有的位置处理——循环内每轮调用完 `inner` 后再继续下一轮）；同时把原 `stock_total_at` 拆成保留原签名的 `stock_total_at`（内部委托传 `None`）与 `stock_total_at_memo(&self, ts, memo: Option<&mut HashMap<...>>)`（`memo=None` 时执行原 SQL 原逻辑，`Some` 时先查 map、miss 再查库并回填）。然后只在上面 4 个非 `All` 范围按天循环里改调 `compute_day_live_inner(stat_date, scope, Some(&mut stock_memo))`。
   - 效果：相邻两天共享的边界 `day[D].end_ts == day[D+1].start_ts` 只查一次库，按天循环的 `stock_total_at` 实际 SQL 执行次数从 **`2N` 降为 `N + 1`**（N 天范围省近一半的全量 SKU 库存快照扫描）；请求局部复用还保证了同一请求内**当天期末库存与次日期初库存严格相等**（消除原代码两次独立非事务查询之间插入新流水导致的衔接错位）。`export.rs` 与 `etl.rs` 因为仍调原公开包装方法（`memo=None`），**完全不需要改动**。
   - 明确**不在本批做**的冷查询大改：非 `All` 按天 `while` 循环的并发化（涉及多池连接并发、事务/快照一致性、连接池 32 上限下的排队放大，风险高于收益，先靠缓存+single-flight+`first_paid`+`stock` 去重止血）；**不裁剪 `fill_day_breakdown` 的 `distributor_rows`**——虽然 `DayLive::has_data()`（`queries.rs:1588-1597`）只读标量字段，但 `compute_day_live` 返回值同时供 `export.rs`（`:1635, :1648` 逐行读 `live.distributors`）和 `etl.rs`（`:212` 写 `stat_distributor_daily`）消费，盲目省略会破坏导出和预聚合表。若日后要单独优化 overview/goods/category 的这一条 SQL，也必须用显式 `include_distributors: bool` 参数隔离调用方并单独评审，不混入本批。

#### 【SQL 与索引设计（含拟定迁移 up/down 草稿，只写在正文，不写入仓库）】

1. **`first_paid` 配套新索引**：新增 `(user_id, paid_at) WHERE paid_at IS NOT NULL` 部分索引，使 LATERAL 内 `WHERE o.user_id = d.user_id AND o.paid_at IS NOT NULL AND o.paid_at < $2 AND {cond} ORDER BY o.paid_at ASC LIMIT 1` 能按 `user_id` 定位后沿 `paid_at` 升序扫到第 1 条即停（若 `{cond}` 含分类/操作人 EXISTS 条件，只是对少量最早订单行做过滤直到凑够 1 条）。
   - 拟定文件名：
     `migrations/20261229120600_perf_orders_user_paid_index.up.sql`
     `migrations/20261229120600_perf_orders_user_paid_index.down.sql`
- **`.up.sql` 全文（第 1 字节 `-- no-transaction` + 仅 1 条 DDL）**：

```sql
-- no-transaction
CREATE INDEX CONCURRENTLY idx_orders_user_paid ON orders (user_id, paid_at) WHERE paid_at IS NOT NULL;
```

- **`.down.sql` 全文（单条 DDL，同样加 `-- no-transaction`）**：

```sql
-- no-transaction
DROP INDEX CONCURRENTLY IF EXISTS idx_orders_user_paid;
```
   - **保留旧索引不删**：`idx_orders_paid_at` 与 `idx_orders_paid_user` 保留（后者有测试断言 `api/tests/analytics_tests.rs:5393-5394`）。部分索引 `WHERE paid_at IS NOT NULL` 不收录未支付 `pending_pay` 订单，降低下单写入时的额外索引维护开销。与方向 1 拟建的 `idx_orders_user_id_desc(user_id, id DESC)` 列第二列不同（一个 `(user_id, id DESC)` 面向订单列表按 id 倒序，一个 `(user_id, paid_at)` 面向支付时间首购查询），**不互相替代，两个都建**。
2. 权限缓存、single-flight、连接池复用、`stock_total_at` memo 均为代码改动，无迁移。

#### 【等价性与风险论证】
- **权限缓存（若按备查做，或本期不做）**：本期不做 → 权限行为 0 变化。备查方案的 key 含 `(role_id, is_super)`、`epoch` 防在途旧值回填、commit 后主动失效 + TTL 兜底，单实例无多节点漂移；非超管 `role_permission` 查询本身已走 PK，缓存收益有限，故推荐不做。
- **single-flight 等价性论证**：
  - **数据口径**：leader 执行的闭包与原代码逐字相同（相同的 `now`、`today`、`scope`、`compare_enabled`、超时时间、降级函数和 `cache_set` 逻辑）。followers 得到的 `Ok(v)` 与 leader 本次计算结果一致。若不并发合并，followers 原本会各自并发执行同参数 `compute_*_inner`（彼此查询时间差在毫秒~秒级，且都用请求开始时捕获的同一个 `now` 或各自 `Utc::now()`——注意这里有一个细节：原代码 `let now = self.now();` 在请求开头捕获，并发请求各自的 `now` 本就差几毫秒，合并后 followers 共享 leader 的 `now` 对应的结果，反而减少了同批响应间的时间基准漂移，属正面改进）。
  - **权限隔离**：每个请求进入 single-flight 前已经独立完成 `require_read`、`authorize_scope` 与分类参数越权校验；single-flight 的 map key 直接使用 Redis 的 `cache_key`（包含 `cal_version`、有效 `scope.kind/cats/operator_id`、日期、筛选与分页参数），不同权限范围或不同操作人的 `self` 范围 key 天然不同，绝不跨权限合并。即使攻击者传同样的 URL，非超管的 `scope` 已被 `authorize_scope` 收敛或拒绝，key 不一致不会合并。
  - **不死锁、不永久挂死、无内存泄漏**：
    - `std::sync::Mutex` 只保护 map 的 get/insert/remove，临界区内只做 Arc clone 与 channel 创建，无 `.await`。
    - `Drop for InflightGuard` 保证 leader future 无论正常结束、提前 `return`、panic unwind 还是被 Tokio task/timeout 外部取消 drop，都会移除 map entry 并释放 `Arc<InflightSlot>` → `watch::Sender` drop → follower 的 `rx.changed().await` 返回 `Err`，加外层 `tokio::time::timeout(wait_budget)` 双保险。
    - `wait_budget` 建议取 **`query_timeout_ms` 对应时长 + 500ms 余量**（若 `query_timeout_ms == 0` 则原代码直接跳过计算走 `degraded`，无需 single-flight 直接走原分支；对 follower 给足 leader 跑完 `query_timeout_ms` + 降级查询的时间余量，或用 `query_timeout_ms * 2 + 1000ms` 封顶，避免 follower 早于 leader 完成就放弃）。写进实现注释并抽成纯函数单测。
  - **结果字段细节**：followers 返回的 `v` 是 leader 的响应克隆，`v.freshness.cache.hit` 保持 leader 的值（正常回源 `false`），符合“本次请求未直接从 Redis 读到”的诚实语义。
- **`first_paid` SQL 等价性严格证明（4 步）**：
  1. **用户集合相同**：原 `day_users` 是 `SELECT DISTINCT o.user_id FROM orders o WHERE o.paid_at IS NOT NULL AND o.paid_at >= $1 AND o.paid_at < $2 AND {cond}`；新 `day_orders` 是**同一 WHERE 条件**的 `GROUP BY o.user_id`（并额外带同组 `COUNT(*)` 和 `SUM(pay_amount)`，原 `day_orders` 也是同 WHERE 的 `GROUP BY o.user_id`）→ `day_orders` 的每一行恰好对应原 `day_users` 中的一个 distinct `user_id`，且订单数 `d.orders`、金额 `d.gmv` 与原 `day_orders` 逐字相同。`day_orders` 加 `MATERIALIZED` 强制只物化扫描一次，避免被嵌套循环重复执行。
  2. **LATERAL 不丢行、不放大行数**：对 `day_orders` 中任意一行 `d`，`d.user_id` 至少有一笔满足 `paid_at >= $1 AND paid_at < $2 AND {cond}` 的订单；而 `u`（LATERAL 子查询）的条件只比当天条件**少了 `paid_at >= $1` 下界**（`paid_at IS NOT NULL AND paid_at < $2 AND {cond} AND o.user_id = d.user_id`）→ 那笔当天订单必然也满足子查询条件，故子查询**非空**。`CROSS JOIN LATERAL (... LIMIT 1) f` 对非空子查询严格产出 **1 行**，每个 `d.user_id` 恰好对应 1 行 `f` → 与原 `FROM day_orders d JOIN first_paid f ON f.user_id = d.user_id`（`f.user_id` 来自 `GROUP BY` 唯一）的行数和连接基数**完全相等**，`COUNT(*)`、`COUNT(*) FILTER`、`SUM(...)` 不会翻倍也不会丢行。`{cond}` 只引用当前内层 `orders o` 别名和常量参数 `$4/$5/$6`，不引用外层 `d`，作用域安全。
  3. **首购日期等价**：原 `f.first_day = MIN((o.paid_at AT TIME ZONE 'Asia/Shanghai')::date)`；新 `f.first_day = ( (MIN paid_at) AT TIME ZONE 'Asia/Shanghai' )::date`。因为函数 `g(t) = (t AT TIME ZONE 'Asia/Shanghai')::date` 把 UTC 时间戳先转固定东八区本地时间再取日期，是**单调不减函数**（东八区无夏令时，`Asia/Shanghai` 自 1991 年后无夏令时，且对固定偏移单调函数恒成立），所以 `min(g(t_i)) = g(min(t_i))`；`ORDER BY o.paid_at ASC LIMIT 1` 取出的正是 `min(o.paid_at)`。即使多个订单 `paid_at` 微秒完全相同，其日期也必然相同，结果唯一确定。`first_paid` 里 `o.paid_at >= $1` 下界原本也不加在首购子查询里（原代码首购 WHERE 是 `paid_at < $2` 无 `>= $1`，新 SQL 也严格只有 `< $2`）→ **首购定义（历史上首次支付日是否等于当天/早于当天）100% 不变**。
  4. **类型与参数**：返回 4 列均为 `COALESCE(..., 0)::bigint`，与原完全一致；`$1..$6` 类型推导位置不变（`$1/$2` 与 `o.paid_at` 比较，`$3::date` 显式转换，`$4/$5/$6` 出现在同一个 `{cond}` 表达式里），`.bind` 顺序不变。
- **`stock_total_at` 请求内 memo 等价性**：同一请求内对固定 `ts` 的库存时点值做缓存，消除了同一边界时间点两次查询间的撕裂；若业务在请求执行的几十毫秒内对**过去时间**补录了 `inventory_ledger`（含修改过去时点 `on_hand_after`），memo 会让本轮复用第一次读到的值（原代码同轮循环内 D+1 会读到补录后的值而 D 的 end 是补录前的值，本来就自相矛盾），memo 使结果更自洽。风险极低。

#### 【接口契约与可观察行为变化：无 / 有（具体说明）】
- **权限缓存本期不做**：无变化。若选备查方案：单实例下主动失效后几乎无感；仅在未来多实例且未加跨实例广播时，角色权限调整后其他实例最多滞后 TTL（10~15s）生效，登出/禁用/改密仍即时。
- **single-flight**：
  - 响应 JSON 字段、`meta`/`freshness` 结构不变；对共享 leader 结果的 follower 请求，`freshness.cache.hit` 为 `false`（与各自回源时一致），内容同 leader 本次结果（极端降级场景下，原本部分 follower 可能各自拿到不同降级字段或先后差异，现在共享同一份本次结果，时效与一致性更好）。
  - 不改变 Redis 300s TTL、不改变纯历史区间默认不缓存进 Redis 的规则（除非 D10 另选把纯历史也放入 Redis——不推荐默认改）。
- **Redis 连接复用（可选）**：纯内部连接管理变化，接口契约**无**变化。
- **`first_paid` 与 `stock_total_at` memo**：统计口径**不变**；返回数值在正常无并发补录数据下 100% 相同。无新增对外字段。

#### 【风险等级】
- 角色权限缓存：本期不做为**零风险**；备查方案（`epoch` 失效）为**中低**（需严格处理 epoch 竞态与多实例说明）。
- 分析 single-flight：**中低**（并发控制代码需仔细实现 `Drop` 清理与有限重试循环，但有充分纯本地异步单测可覆盖所有分支；不改变缓存 TTL 与权限校验顺序）。
- `first_paid` SQL 改写 + 新索引：**低**（纯只读 SELECT 改写，可本地隔离库对拍数千组数据验证逐值相等，并有第五节的 `EXPLAIN (COSTS OFF)` 验证计划）。
- `stock_total_at` 请求内 memo：**低**。
- Redis 连接复用（可选）：**中低**（需处理断线重连与并发串行化锁，建议独立小步上线观察 Redis 错误日志与延迟）。

#### 【本地单元测试方案】
不依赖远端 DB/Redis（权限与 SQL 用纯函数/字符串断言；single-flight 用 `tokio::test` 与内存闭包测试，不连真实 DB）：
1. **权限缓存备查方案测试（若实施）**：
   - 断言 key 类型/构造函数对 `(role_id=5, is_super=false)` 与 `(5, true)` 区分不同 key；超管分支直接读内存目录不触缓存。
   - epoch 竞态测试：模拟读线程读到 `e=0` 后挂起（用 `tokio::sync::Barrier` 同步），主线程模拟 `save_role_permissions` commit 后 `epoch.fetch_add(1)` 并清缓存，再唤醒读线程携带旧值写入 → 断言写不入（缓存中不出现旧权限）。
   - 容量上限测试：插入 300 个不同 key，断言 map 长度 ≤ 256。
2. **single-flight 异步单元测试（核心，全部用内存模拟回源计数器 `Arc<AtomicUsize>` 实现，无需 DB）**：
   - **并发合并测试**：用 `tokio::sync::Barrier` 让 50 个并发任务同时进入同一个 key 的 single-flight helper，回源闭包先 `fetch_add(1)` 再 sleep 50ms 返回 `Ok("payload")` → 断言回源计数器 == **1**，50 个调用全部拿到 `Ok("payload")` 且 `freshness.cache.hit`（在测试结构里对应模拟标志）保持 `false`。
   - **不同 key 不合并测试**：同时请求 20 个不同 key（模拟不同 `scope` 或不同分页参数），每个 key 回源计数 1 次 → 总回源次数 == 20，互不串结果。
   - **结果不驻留测试**：第 1 波合并完成后等待 map 为空，再次发起请求且模拟 Redis 仍 miss → 会再次触发回源（断言回源计数从 1 变为 2，证明没有绕过 Redis TTL 的永久内存缓存）。
   - **leader panic / 被取消 / 提前 drop 不死锁测试**：leader 闭包内 `panic!`（用 `tokio::spawn` + `JoinHandle` 捕获 `JoinError` 或直接构造 `Drop` guard 提前 drop）或模拟 leader future 被 `tokio::time::timeout` 外层取消 → 断言：① 所有 follower 在有限超时内返回（不永久挂起）；② single-flight map 长度回落到 0；③ 紧接着一个新请求能正常成为新 leader 成功执行（测试 ABA `Arc::ptr_eq` 保护不误删新 leader）。
   - **leader 返回 Err / `Ok(degraded)` 共享行为测试**：leader 闭包返回降级 `Ok(degraded_val)` → 所有 follower 收到同一降级值且只回源 1 次；leader 模拟失败导致 channel 关闭 → follower 触发有限重试（测试闭包里预设第 1 次失败第 2 次成功，断言 follower 第 2 轮拿到成功结果且总轮次 ≤ 2，绝不死循环）。
   - **`Drop` 守卫单元测试**：手动构造 map 中放入更新的 slot，再 drop 旧 guard，断言不会把新 slot 从 map 中移除。
   - **依赖 feature 检查**：根 `Cargo.toml` 的 `tokio` features 当前未显式列 `"sync"`（`tokio::sync` 目前靠其他依赖 feature 统一传递开启，`api/tests/tag_service_tests.rs:274` 已在用 `tokio::sync::Barrier`），实施时在根 `Cargo.toml` 的 `tokio` features 里显式补上 `"sync"`（不改版本、不新增 crate），保证 src 代码使用 `watch`/`Mutex` 时依赖声明自洽。
3. **`first_paid` SQL 本地对拍测试（仅可在负责人批准的隔离 PG 环境执行；纯字符串检查可本地跑）**：
   - 本地纯单测断言 SQL 字符串不含多余的 `$7` 占位（最大占位符编号 == 6）、`$1..$6` 各参数语义位置未变、包含 `WITH day_orders AS MATERIALIZED`、`CROSS JOIN LATERAL`、子查询表别名为 `o` 以匹配 `{cond}`、外层 4 个 `COALESCE` 聚合表达式与原 SQL 逐字相等。
   - 隔离 PG 对拍（本次未运行）：构造多用户订单（覆盖首日当天首购、历史更早首购、跨午夜 `23:59:59.999999` UTC 与上海日界 `16:00:00 UTC` 边界、`paid_at` 完全并列、部分退款/不同状态订单、`cond` 分别取 All / Category（带部分分类匹配）/ SelfOnly 三种 `kind`），在同一事务快照或静态数据集下分别执行旧 SQL 与新 SQL，断言返回 `(i64, i64, i64, i64)` **逐值相等**。
4. **`stock_total_at` memo 逻辑测试**：抽出接受 `lookup` 闭包的纯泛型辅助函数 `cached_stock_at(memo: &mut HashMap<DateTime<Utc>, i64>, ts, lookup)`，用计数闭包模拟连续 N 天调用 `end_ts[D]` 与 `start_ts[D+1]`，断言固定 N 天总查询次数恰为 `N + 1` 而非 `2N`，且 `end_stock[D] == start_stock[D+1]` 对每个 D 成立。

#### 【预计改动文件列表】
- 方向 8 推荐组合（权限缓存不做 + single-flight + `first_paid` + `stock` memo）：
  - `crates/infra/src/analytics/mod.rs`（`AnalyticsService` 增加 single-flight map 字段并在 `AnalyticsService::new` 初始化；新增 `InflightSlot`/`InflightGuard` 及泛型 single-flight 辅助函数与单元测试）
  - `crates/infra/src/analytics/queries.rs`（`admin_overview` 缓存 miss 回源段接入 single-flight；`compute_day_live` 内 `user_active/...` SQL 替换为 `day_orders MATERIALIZED` + LATERAL；拆出私有 `compute_day_live_inner` 保留公开 `compute_day_live` 原签名委托传 `None`，使 `export.rs`/`etl.rs` 零改动；拆出 `stock_total_at_memo` 支持请求内 memo；非 All 循环改调 `compute_day_live_inner` 传入请求局部 memo map）
  - `crates/infra/src/analytics/dimensions.rs`（`admin_goods` / `admin_category` / `admin_distributors`（可选含 `admin_users`）缓存 miss 回源段接入各自类型的 single-flight；非 All 循环改调 `compute_day_live_inner` 接入 `stock_total_at` memo）
  - 根 `Cargo.toml`（仅给现有 `tokio` 的 `features` 数组显式补 `"sync"`，不改版本、不增依赖）
  - 迁移文件（实施时新建，本次不写入仓库）：
    - `migrations/20261229120600_perf_orders_user_paid_index.up.sql`
    - `migrations/20261229120600_perf_orders_user_paid_index.down.sql`
    - 同步按规范更新 `migrations/README.md` 迁移登记表（历史漏登项是否一并补登见 D11）
- 可选 Redis 连接复用项若做：另改 `crates/infra/src/cache.rs`（`RedisCache` 连接池复用与重连逻辑）。
- 权限缓存若选备查方案：另改 `crates/infra/src/settings/service.rs`（`SettingsService` 字段、构造函数 `new_with_phone_key` 内部字面量 `Self { pool, phone_key }` 同步初始化缓存字段、`load_role_permissions`/`authenticate_session` 调用处传入 `is_super`、`save_role_permissions` commit 后递增 epoch 并清空缓存）。

---

### 额外问题 1：只做投入产出比最高的前 4 个，推荐哪 4 个、为什么

**结论：只做前 4 个的话，明确推荐「方向 1（订单列表去 N+1） + 方向 2A（操作日志治理，COUNT 选项 A） + 方向 2B（库存流水/余额治理） + 方向 3（会话 `last_seen_at` 写放大节流）」。**

**判断依据直接来自给出的 305 QPS 混合 soak 基线特征**：
- 305 QPS 基线是 **70% 前台读 + 30% 后台读的只读混合负载**。实测瓶颈画像是：**PG 连接池 32/32 占满、PG 容器 CPU 125–166%、整机 CPU 84–86%，而 API 进程 CPU 只有约 53%**（无内存/FD 泄漏，RSS 恒定）。也就是说瓶颈在 **PG 服务端 CPU 和慢查询占着连接不放（连接占用时长 × 每秒请求数）**，不在应用 CPU、不在登录哈希、不在公网带宽。
- 连接池占用有个基本关系：**稳态下某类查询占用的平均连接数 ≈ QPS × 单次查询持有连接的秒数**。要缓解 32 池打满，最直接的办法就是把“每次请求执行几十条串行 SQL 或单条大慢 SQL 从而长时间霸占连接”的读接口砍掉。上述 4 个方向正好同时覆盖这 4 类占用来源：

| 推荐顺位 | 方向 | 直接命中的实测痛点 | 对连接池占用与 PG CPU 的机制性收益 |
|---|---|---|---|
| 1 | **方向 1：订单列表去 N+1 + `(user_id, id DESC)` 索引** | `GET /mp/orders` VU60 仅 94.5 QPS / P95 746ms / PG 1.76 核；后台订单列表 VU40 约 78 QPS | 前台 service 内每页 **82 → 6 条 SQL**、后台 **102 → 7 条**；原先一页 20 单要串行打 80~100 次 DB 往返，期间一直占着 1 条池连接，批量后只发 6~7 条索引查询，**单次请求连接持有时长预计下降一个数量级**，同时查询 parse/plan 次数和排序开销同步减少。它是 70% 前台读里最典型的连接时间黑洞。 |
| 2 | **方向 2A：日志去 4 个丢弃宽列 + QueryBuilder 去无效条件 + `(created_at DESC, id DESC)` 索引（COUNT 先实时）** | `/admin/settings/logs` VU20 21.6 QPS / P95 1622ms，VU60 16.9 QPS / P95 4232ms，PG 活跃连接 ~33，API CPU 仅 5% 全在等 DB | 这是 30% 后台读里最典型的**长查询独占连接**来源：单查询排队+执行长达数秒，十几~几十个并发就能把池耗尽。去掉白读的 `before_json/after_json/user_agent/request_id`、按需拼接索引条件并补齐 `(created_at DESC, id DESC)` 免排序索引后，单查询返回行集与扫描代价大降、直接沿索引顺序输出消除 Sort，持连接时间从秒级压到毫秒级。 |
| 3 | **方向 2B：库存流水 COUNT/索引与排序治理（按 D1）+ `list_balances` COUNT 按需 JOIN（和按 D3 的 summary 缓存）** | `/admin/inventory/ledger` VU20 就把 PG CPU 打到 **203.5%（2 核打满）**、VU60 62.4 QPS / P95 1168ms；`balances` VU60 110 QPS / PG 157–184% CPU | 这是把 2 核 PG 直接打满的最强 CPU 大户之一。流水 COUNT 与排序消除无效全区间扫描/sort、`list_balances` 去掉 COUNT 多余 3 表 JOIN 并按拍板缓存 `load_summary` 全表聚合，直接砍掉 PG CPU 峰值与慢查询排队时间，释放 CPU 给混合负载里的其它请求。 |
| 4 | **方向 3：会话 `last_seen_at` 内存预检 + 条件 UPDATE（30s 节流）** | 后台每个请求 1 次 `UPDATE admin_session`、前台每个请求 1 次 `UPDATE user_session`，且各自独立取还池连接 | 混合 soak 的**每一个前台和后台读请求**都会触发这 1 次写。改成内存先比对 `last_seen_at`（距上次活跃 < X 秒时**连这条 SQL 都不发**）后，活跃压测场景下约 **X 秒窗口内的后续请求 100% 省掉这次池 checkout + SQL 往返 + 行写锁 + WAL/脏页**（30s 节流、用户请求间隔秒级时可减少约 95%–99% 的会话写）。它覆盖面最广，把池连接从纯读接口的高频写污染中解放出来，同时减少 PG WAL fsync 与 buffer 脏页写回 CPU。 |

**为什么第 4 个不选方向 4（登录 Argon2）或方向 5（下单），而选方向 3 / 方向 2B**：
- **方向 4 登录优化**：实测 `POST /admin/auth/login` 时 **PG CPU 仅 0.15 核**，瓶颈是 API CPU（升到 2.2 核）和 Argon2 持行锁/长事务（会导致同账号/同 worker 下的排队和占连接），对**后台只读慢查询与 305 QPS 纯只读混合 soak 的 PG CPU 瓶颈**帮助很小（而且 305 QPS 只读混合里基本不含登录请求）。方向 4 很重要，但它的价值在“登录延迟与登录并发安全”，应放第二批优先做，而不是这 4 个只读瓶颈名额之一。
- **方向 5 下单优化**：针对的是下单（139 单/s / 热点 SKU 75 单/s）写事务，与 305 QPS **只读**混合 soak 不重合。
- **方向 6 素材 picker**：瓶颈在 30 Mbps 公网 JSON 带宽而非 DB 连接或 PG CPU（它本身 347.6 QPS / P95 145ms，DB 很快），对缓解 PG 池打满无帮助。
- **方向 2A vs 2B 谁排前**：两者都属于 30% 后台读中的重查询大头，若混合 30% 后台读里流水占比高，方向 2B 提升的 PG CPU 余量最明显（能把 PG 打到 203.5% 说明它本身就能吃光 2 核 CPU 上限）；方向 2A 则更直接解决单查询 4.2s 长尾和连接占用。两者与方向 1、方向 3 组合后，分别覆盖了“高频前台 N+1、后台秒级慢查询、后台 CPU 打满型查询、每请求固定会话写”四个互补维度，因此整体 ROI 最高。

### 方向 9（额外可选方向）：阅读代码时新发现的明显性能硬伤

以下 4 项均为本次只读核查代码时找到的**有明确文件、函数、行号与逻辑证据**的性能硬伤（非泛泛而谈），均不在原八个方向内。按投入产出比排序为 **9A（后台用户列表全表拉取+全表解密+内存分页） > 9C（后台商品列表白拉 `detail_html` 等 3 大字段；顺带发现一处分类名查询绑错参数的正确性 bug） > 9B（标签列表每次重算全表去重覆盖人数统计） > 9D（分销员列表全候选行计算两层团队标量子查询与多余 JOIN）**。均标记为可选，是否纳入本期待负责人授权。

#### 9A `UserService::admin_list_users` 全表拉取、全量标签集合与全表解密手机号后内存分页

##### 【代码现状事实】
- 位置：`crates/infra/src/user/service.rs:1252-1371`，入口权限 `actor.can_read`（不满足直接 403，不写 denied 日志）。
- 分页参数：`page = query.page.unwrap_or(1).max(1)`，`page_size = query.page_size.unwrap_or(20).clamp(1, 100)`（`:1260-1261`）。
- 执行的 SQL（均在 `self.pool` 上独立取还连接）：
  1. 主查询（`:1262-1280`）**没有 `LIMIT/OFFSET`**：`SELECT u.id, u.user_no, u.nickname, u.avatar_url, u.phone_cipher, ... COALESCE(pa.balance,0), COALESCE(ba.balance_cents,0), EXISTS(... user_identity ...), ... FROM "user" u LEFT JOIN point_account pa ON pa.user_id = u.id LEFT JOIN balance_account ba ON ba.user_id = u.id WHERE ($1::smallint IS NULL OR u.status = $1) AND ($2::smallint IS NULL OR u.level_value = $2) ORDER BY u.registered_at DESC, u.id DESC`。默认（无 status/level 过滤）时**把整张 `"user"` 表（含 `phone_cipher` 密文）连同 2 个账户 LEFT JOIN 和 1 个 EXISTS 全部拉进 Rust 内存**，`ORDER BY` 又使 PG 在 `LIMIT` 之前对全表结果排序。
  2. 若传了 `tag_ids`（先过滤 `id > 0` 再去重升序，`:1281-1289`）：再执行 1 条全量匹配用户查询（`:1294-1316`），`tag_match == "all"` 用 `GROUP BY m.user_id HAVING COUNT(DISTINCT m.tag_id) = $2`，否则 `SELECT DISTINCT m.user_id`（过滤条件都是 `m.tag_id = ANY($1) AND t.status = 'enabled' AND t.deleted_at IS NULL`）→ 返回**所有匹配用户的 id 列表**在 Rust 里收集为 `HashSet<user_id>`（`:1317`）。用户标签筛选高频时，这一步会把几十万级 `user_id` 搬到 Rust 内存。
- Rust 内存循环（`:1325-1348`）：
  - 先用 `tag_filter_users` HashSet 过滤 `row.id`；
  - `keyword`（trim 后）非空时计算 `phone_search = !keyword.is_empty() && keyword.bytes().all(is_ascii_digit) && keyword.chars().count() >= 3`（`:1320-1322`）；
  - **致命细节**：`matched` 的 OR 表达式虽然写的是 `row.user_no.eq_ignore_ascii_case(keyword) || row.nickname.to_lowercase().contains(&keyword_lower) || phone_match`（`:1341-1343`），但 `phone_match` 是在**上一行 `let phone_match = ...`（`:1334-1340`）提前求值**的！因此只要 `keyword` 是纯数字且长度 ≥3，就会对**每一个通过标签过滤的用户**（哪怕 `user_no` 或 `nickname` 已经匹配）都执行一次 `decrypt_phone(&row.phone_cipher, &self.phone_key)`（CPU 对称解密，逐行跑，且解密失败静默 `.unwrap_or(false)`）。
  - 匹配行执行 `row.into_item()` 收集进 `filtered`；最后 `total = filtered.len() as i64`、`skip(offset).take(page_size)` 做**内存分页**（`:1349-1355`），只对切出的本页 ≤ `page_size` 个用户调 `crate::tag::load_user_tag_briefs(&self.pool, &page_user_ids)` 批量加载标签（`:1356-1364`，这一步已经是批量 `ANY`，**没有 N+1，保持不动**），响应 `AdminUserListResponse { items, total, page, page_size }`。
- 索引现状：已有 `idx_user_registered(registered_at DESC, id DESC)`（`migrations/20261225120000_create_user_module.up.sql:53`）和 `idx_user_status_registered(status, registered_at DESC, id DESC)`（`:52`）——本来完全可以支撑“按注册时间倒序取前 20 条”，但因为 SQL 不写 `LIMIT`，这两个索引的 Limit 早停能力被彻底浪费。标签表侧已有 `pk_user_tag_member(user_id, tag_id)` 与 `idx_tag_member_tag(tag_id, matched_at DESC, user_id)`（`20261228120000:55, 59`）。

##### 【具体修改方案】
分两层改，保证结果与 `total` 100% 一致，同时把最常见路径（无 `keyword` 的后台默认列表/按状态等级标签翻页）彻底变成 SQL 真分页：

1. **标签、状态、等级过滤全部下推 SQL（无条件 100% 等价，直接消除 HashSet 与全量 `user_tag_member` 拉取）**
   - 用 `QueryBuilder<Postgres>` 动态拼接 `WHERE 1 = 1`：
     - `query.status` 为 `Some(s)` → `qb.push(" AND u.status = ").push_bind(s)`；为 `None` 不拼（与原 `($1::smallint IS NULL OR ...)` 等价）。
     - `query.level_value` 为 `Some(v)` → `qb.push(" AND u.level_value = ").push_bind(v)`。
     - `tag_ids`（保持原逻辑过滤 `> 0`、排序去重）非空时，直接在 `WHERE` 里拼子查询而不把结果拉回 Rust：
       - `tag_match == "all"`（`want_all` 判定与原 `:1293` 逐字相同）：
         ```sql
         AND (SELECT COUNT(DISTINCT m.tag_id) FROM user_tag_member m
              JOIN user_tag t ON t.id = m.tag_id
              WHERE m.user_id = u.id AND m.tag_id = ANY(
             -- bind tag_ids
             ) AND t.status = 'enabled' AND t.deleted_at IS NULL) = <bind tag_ids.len() as i64>
         ```
         由于主表是 `"user" u` 每行唯一，`COUNT(DISTINCT m.tag_id)` 对固定 `u.id` 计数与原先 `GROUP BY m.user_id HAVING COUNT(DISTINCT m.tag_id) = $2` 筛出的 user_id 集合完全等价（即使一个用户有多行同 tag 也由 DISTINCT 去重，且 `pk_user_tag_member(user_id, tag_id)` 本来就保证唯一）。
       - 非 `all`（`any` 语义）：`AND EXISTS (SELECT 1 FROM user_tag_member m JOIN user_tag t ON t.id = m.tag_id WHERE m.user_id = u.id AND m.tag_id = ANY($tag_ids) AND t.status = 'enabled' AND t.deleted_at IS NULL)` → 与原 `SELECT DISTINCT m.user_id ...` 得到的集合成员判断完全等价（`EXISTS` 短路且不需物化全部 user_id）。

2. **无手机号前缀搜索（`keyword` 为空或 `phone_search == false`）时：`keyword` 条件与 `COUNT(*)`、`LIMIT/OFFSET` 全部下推**
   - `keyword` 为空：不加任何 `keyword` 条件 → 直接 `COUNT(*)` 得精确 `total`，分页 SQL 加 `ORDER BY u.registered_at DESC, u.id DESC LIMIT $size OFFSET $offset`（offset 计算保持 `((page - 1) as i64).saturating_mul(page_size as i64)`，避免原 `usize` 乘法在超大 page 下溢出差异——原 Rust 用 `saturating_mul` 在 `usize` 上饱和，SQL 用 `i64` 绑定 `saturating_mul` 结果保持一致；`offset` 超过结果集时 SQL 自然返回空 `items`，与原 `skip(offset)` 空结果、`total` 仍为总数一致）。
   - `phone_search == false` 且 `keyword` 非空：Rust 原匹配式为 `user_no.eq_ignore_ascii_case(keyword) || nickname.to_lowercase().contains(&keyword_lower) || false`。为了把非 ASCII 大小写折叠（collation）风险降为零，采用 **SQL 宽松候选 + Rust 原表达式终判 + 流式分页计数** 不划算（要保 `total` 准仍需扫候选全集）；因此提供两个子选项（见 D12）：
     - **默认推荐子选项（零语义风险）**：`keyword` 非空时保持上述 SQL 已下推的 `status/level/tag` 过滤（行数已大幅缩小）拉候选行，把 `phone_match` 移到 OR **最后面惰性求值**（见第 3 点），保留 Rust 原 `matched` 表达式做终判、`filtered.len()` 算 `total`、`skip/take` 分页 → 结果**100% 逐字一致**，同时省掉 tag HashSet 过滤与大量无效手机号解密。
     - **进阶子选项（需 D12 拍板接受 Unicode collation 边界说明）**：把 `keyword` 也写进 SQL `WHERE` 用 `lower(u.user_no) = lower($kw) OR position(lower($kw) IN lower(u.nickname)) > 0`（注意用 `position(a IN b) > 0` 而非 `LIKE`，避免用户 keyword 含 `%` 或 `_` 时触发通配符而扩大匹配集！），并在 Rust 循环里再跑一次原 `matched` 终判——若 SQL 子查询因 collation 少捞了行会影响 `total`，故只有确认 `nickname/user_no` 字符集为 ASCII/常规中英文时才用。**本方案默认采用上面的“零语义风险子选项”**。

3. **手机号搜索分支（`phone_search == true`）的两项 100% 等价优化**
   - **OR 短路惰性求值**：把 `let phone_match` 从循环前置改为放在 OR 表达式的最后一项内联求值：
     ```rust
     let matched = keyword.is_empty() || {
         row.user_no.eq_ignore_ascii_case(keyword)
             || row.nickname.to_lowercase().contains(&keyword_lower)
             || (phone_search && decrypt_phone(&row.phone_cipher, &self.phone_key)
                    .map(|phone| phone.starts_with(keyword))
                    .unwrap_or(false))
     };
     ```
     `||` 左侧为 true 时右侧不执行；`decrypt_phone` 是纯函数（输入密文与 key 输出 `Result<String, _>`），无副作用、不改日志、不抛 panic 差异（即使失败原来也是 `.unwrap_or(false)`）→ **对任意输入最终 `matched` 布尔值与原代码 100% 相等**。当 keyword 恰好命中 `user_no` 或昵称时直接省掉解密。
   - SQL 已下推 `status/level/tag` 缩小候选集（特别是传了 `tag_ids` 或 `status` 时，候选行数从全表降到子集），`total` 仍用 `filtered.len()` 精确实时计算（因为前缀解密结果无法在无盲索引情况下转成 SQL `WHERE` 且不改变 `total`）。**绝不为了推 `LIMIT` 进 SQL 而砍 `total`**（会导致页数变少、与原 `total` 不等）。

4. **响应组装保持不变**：切出本页 `items` 后仍调用原 `load_user_tag_briefs(&self.pool, &page_user_ids)` 填充 `item.tags` 并组装 `AdminUserListResponse`（保持 `tags` 的批量查询与字段格式原样）。
5. **关于手机号盲索引（长期方向，仅作 D12 选项，不在本批实施）**：若业务要求“任意大表下按手机号前缀搜索都必须毫秒级且不改 `total` 实时性”，纯代码无法在不扫描候选密文的前提下既算精确 `total` 又只读 20 行——需要另建手机号前缀检索令牌表/盲索引（涉及密钥派生、脱敏与检索安全评审），应单独立项而非夹带在性能优化里。

##### 【SQL 与索引设计（含拟定迁移 up/down 草稿，只写在正文，不写入仓库）】
- **无新增索引、无迁移文件（up/down 均无）**。现有 `idx_user_status_registered(status, registered_at DESC, id DESC)` 与 `idx_user_registered(registered_at DESC, id DESC)` 在 `status` 有值时走前者、无 `status` 时走后者，均能提供 `ORDER BY u.registered_at DESC, u.id DESC` 的免 Sort 顺序输出 + Limit 20 早停（`level_value` 过滤是索引内过滤，无需为了非默认筛选专门加宽索引；已有 `idx_user_level`（`migration:54`）可供 planner 按选择性选择，先由第五节只读 EXPLAIN 看计划）。
- `COUNT` 与分页 SELECT 的 `FROM/WHERE` 用同一个 `QueryBuilder` 条件构造辅助函数 `push_user_list_where(qb, query, tag_ids)` 生成，确保两处 WHERE 文本与 `.bind` 顺序严格一致。COUNT SQL 写 `SELECT COUNT(*) FROM "user" u WHERE 1=1` + `push_user_list_where`（**不带 `LIMIT/OFFSET`**），分页 SQL 写 `SELECT u.id, u.user_no, u.nickname, u.avatar_url, u.phone_cipher, ...（原 SELECT 列表原样复制） FROM "user" u LEFT JOIN point_account pa ON pa.user_id = u.id LEFT JOIN balance_account ba ON ba.user_id = u.id WHERE 1=1` + `push_user_list_where` + `ORDER BY u.registered_at DESC, u.id DESC LIMIT ... OFFSET ...`。
- **COUNT 省略两个账户 LEFT JOIN 的依据（已核准迁移权威定义）**：`point_account.user_id` 与 `balance_account.user_id` 都是 `BIGINT PRIMARY KEY REFERENCES "user"(id)`（`migrations/20261225120000_create_user_module.up.sql:75, :105`），因此 `LEFT JOIN pa ON pa.user_id = u.id` 与 `LEFT JOIN ba ON ba.user_id = u.id` 对每一行 `u` 严格至多匹配 1 行（1:1 基数不变）；`EXISTS user_identity` 只出现在原 SELECT 投影列中、不出现在 WHERE 中，改 `COUNT(*)` 后自然不参与。同时已下推的 `tag` 子查询只引用 `u.id` 与绑定参数，不引用 `pa/ba` 列 → 因此 **COUNT 直接去掉 `pa`、`ba` 两个 LEFT JOIN 后 `COUNT(*)` 与原查询完全相等**（且 COUNT 查询无需 SELECT 出 `phone_cipher` 等宽列与解密相关列，扫描元组更窄）。

##### 【等价性与风险论证】
- **默认/无 `keyword`（或 `phone_search == false` 走零风险子选项）路径**：
  - `status/level` 动态 `WHERE` 与 `($n IS NULL OR col = $n)` 在 SQL 三值逻辑下严格等价（`u.status`/`u.level_value` 若 NULL 时：`status = s` 为 NULL 不通过 ↔ 原 `s IS NOT NULL` 时 `u.status = s` 为 NULL 也不通过；s 为 None 时两边都恒 true）→ 100% 等价。
  - tag `all` 与 `EXISTS` 子查询集合成员等价已在上面证明（`t.status='enabled' AND t.deleted_at IS NULL` 过滤条件逐字保留，原代码的 `t.status = 'enabled'` 与统计 `covered_users` 的 `status <> 'merged'` 口径不同——我们严格保留用户列表原来的 `'enabled'` 不动！）。
  - `ORDER BY u.registered_at DESC, u.id DESC` 中 `u.id` 是主键唯一 → 全序确定，`LIMIT/OFFSET` 与 Rust `skip/take` 在无并发写入的同一快照结果集下顺序与页内容一致（并发写入时 SQL 分页第 2 页可能因新用户插入而偏移 1 行，这是所有真分页的正常行为；原内存分页也是先查快照再切，同样受下一页请求时新数据影响，非本优化引入的语义变化）。
  - `total` 来自同 WHERE 的实时 `COUNT(*)`，与原 `filtered.len()` 在该查询快照下相等。
- **带 `keyword` 走零风险子选项**：SQL 只做 `status/level/tag` 下推（原 Rust 也是先按这三个条件筛行的子集超集——原代码 `tag` 也是先筛 `allowed.contains` 再算 `matched`，等价于 `tag_ok AND (matched)`），再对候选集跑**一字不改**的 `matched` 与 `skip/take` → `total`、`items` 与原版在相同数据下完全一致；手机号解密次数只会减少或相等（OR 短路是单调减少解密调用，不改变布尔结果）。
- **预期收益**：默认列表从“全表 N 行 ×（2 LEFT JOIN + EXISTS + 排序）全拉进 Rust”变成 PG 索引顺序扫描取 20 行，传输行数从 N 降到 20；带标签筛选时不再传输与物化全部命中 `user_id`；纯数字 keyword 时解密次数从“候选全量”降为“排除 `user_no`/昵称命中后的剩余候选”。

##### 【接口契约与可观察行为变化：无 / 有（具体说明）】
- 按本方案默认推荐的“零语义风险子选项”：**无**变化。响应 JSON（`items` 所有字段含 `tags`、`total`、`page`、`page_size`）、分页参数边界（`page.max(1)`、`page_size.clamp(1, 100)`）、`keyword` 匹配规则（`eq_ignore_ascii_case` + Rust `to_lowercase().contains` + 数字 ≥3 位 `starts_with` 手机号前缀）、权限 403 行为全部保持原逻辑。极端并发写入下 SQL 分页与内存分页一样会出现常规翻页漂移，不属于契约变化。

##### 【风险等级】
- 中低（把全表内存分页改为 SQL 分页涉及分页 SQL 与 COUNT 一致性，但 WHERE 条件下推逻辑清晰、无 `keyword` 路径纯 SQL 分页零歧义；`tag_match` 子查询需核对括号与绑定顺序）。

##### 【本地单元测试方案】
1. **查询条件纯函数/SQL 生成测试（不连库）**：
   - 抽出 `push_user_list_where(qb, query, tag_ids)` 共用函数，分别用于 COUNT 与分页 `QueryBuilder`。
   - 生成 `(status=None, tag_ids=[], tag_match=None)`、`(status=Some(1), level_value=Some(2), tag_ids=[5,3,5], tag_match="all")`、`tag_match="any"` 三组查询，断言：
     - `tag_ids` 去重升序为 `[3,5]`，`all` 分支包含 `COUNT(DISTINCT m.tag_id)` 与计数绑定 `2` 且含 `t.status = 'enabled' AND t.deleted_at IS NULL`；非 `all` 分支使用 `EXISTS`；
     - `qb.sql()` 中 `status`/`level` 为 None 时不出现对应 `u.status =`/`u.level_value =` 条件；占位符编号从 `$1` 连续递增无重号漏号；分页 SQL 以 `ORDER BY u.registered_at DESC, u.id DESC LIMIT ... OFFSET ...` 结尾且 COUNT SQL 不含 `LIMIT`。
2. **纯 Rust 过滤/分页等价模型测试**：构造 500 条模拟用户行（覆盖不同 `status/level`、tag 集合、大小写混合 `user_no`、中文/英文 `nickname`、模拟可解密手机号映射表替代 `decrypt_phone`——把手机号判定抽象成传入闭包 `decrypt: Fn(&Row) -> Option<String>` 以便纯测试注入假解密并统计调用次数！），对多组 `tag_ids/tag_match/status/level/keyword`（含 2 位数字 keyword 不触发 phone_search、3 位纯数字 keyword 触发 phone_search、带 `%_` 的 keyword）：
   - 比较“原算法（tag HashSet + 先算 phone_match 的循环 + 内存 skip/take）”与“新算法（模拟 SQL WHERE 子集下推 + 短路 OR + 对应 COUNT/skip/take）”的输出 `(items.id 列表, total)` **完全相等**。
   - 用带原子计数器的假 `decrypt` 闭包断言短路后：对 `keyword` 已匹配 `user_no` 或昵称的行，**解密调用次数严格为 0**，且所有行总解密次数 ≤ 原实现。
3. 分页边界单测：`page=None→1`、`page=Some(0)→1`、`page_size=Some(0)→1`、`page_size=Some(999)→100`、超末页 `offset >= total` 返回 `items=[]` 且 `total` 不变。

##### 【预计改动文件列表】
- `crates/infra/src/user/service.rs`（`admin_list_users` 改为动态 `QueryBuilder` 下推 `status/level/tag`；无手机号前缀分支下推 `COUNT` + `LIMIT/OFFSET`；保留 `keyword` 分支做 OR 短路惰性解密 + Rust 终判 `skip/take`；补充纯单测）
- 无迁移文件、无 `Cargo.toml` 变更。若 D12 选择进阶 `keyword` SQL 下推或手机号盲索引，再单独立项追加对应迁移与安全评审。

---

#### 9B `TagService::admin_list_tags` 每次列表请求都重算与筛选无关的全表去重统计

##### 【代码现状事实】
- 位置：`crates/infra/src/tag/mod.rs:1094-1182`（`admin_list_tags`，先做 `ensure_perm(actor, PERM_TAG_READ, ...)` 权限校验并记 denied 日志）。
- 入参处理：`layer` 校验、`status` 白名单 `enabled/disabled/merged`、`keyword` trim 非空后，按 `validate_page` 算 `(page, page_size, offset)`（`:1102-1131`）。
- 每次请求在 `self.pool` 上依次执行 **3 条 SQL**（各自独立 autocommit）：
  1. 带筛选条件的 `SELECT COUNT(*) FROM user_tag t WHERE t.deleted_at IS NULL AND ($1::text IS NULL OR t.layer=$1) AND ($2::text IS NULL OR t.status=$2) AND ($3::text IS NULL OR t.name ILIKE '%'||$3||'%')`（`:1133-1143`）→ 这是**分页真实 `total`**，与筛选相关，应该保留实时查询。
  2. 同筛选条件的分页 `SELECT {TAG_SELECT_COLS} ... ORDER BY t.id DESC LIMIT $4 OFFSET $5`（`:1144-1154`）→ 分页数据，保留。
  3. **`stats_row`（`:1156-1167`）——完全不看 `layer/status/keyword/page` 的全局聚合**：
     ```sql
     SELECT COUNT(*)::bigint AS total,
            COUNT(*) FILTER (WHERE status = 'enabled')::bigint AS enabled,
            COUNT(*) FILTER (WHERE layer <> 'manual')::bigint AS auto,
            COUNT(*) FILTER (WHERE layer = 'manual')::bigint AS manual,
            (SELECT COUNT(DISTINCT m.user_id) FROM user_tag_member m JOIN user_tag t ON t.id = m.tag_id
             WHERE t.deleted_at IS NULL AND t.status <> 'merged')::bigint AS covered_users
     FROM user_tag WHERE deleted_at IS NULL
     ```
     前 4 列只是扫 `user_tag` 主表计数（行数通常不大），**但 `covered_users` 的子查询要把 `user_tag_member` 关联 `user_tag` 过滤 `t.deleted_at IS NULL AND t.status <> 'merged'` 后对整个大集合做 `COUNT(DISTINCT m.user_id)`**（去重通常需要 HashAggregate/Sort，成员表大时每次都要扫一遍全部有效标签成员关系）。而 `stats`（`TagListStats { total, enabled, auto, manual, covered_users }`，`:1174-1180`）只是标签管理页顶部几张汇总卡片的数据，**翻页、改关键词搜索、切 status/layer 筛选时这 5 个数字全都一模一样**，却被反复重算。
- 关联表与字段约束：`user_tag.member_count` 字段虽然存在，但它是**单个标签的成员计数**，跨标签一个用户可属于多个标签，所以 `SUM(user_tag.member_count)` **不等于** `COUNT(DISTINCT user_id)` 的全局去重覆盖人数，**绝不能用 `SUM(member_count)` 替代**（会虚高）。现有索引：`pk_user_tag_member(user_id, tag_id)` 和 `idx_tag_member_tag(tag_id, matched_at DESC, user_id)`（`20261228120000:55, 59`）。

##### 【具体修改方案】
- 对第 3 条 `stats_row` 的 5 元组统计结果做**进程内单槽（容量 1）带 TTL 的缓存**，TTL 建议 **30 秒**（D13 给 15/30/60s 选项）：
  - 存储结构：放在 `TagService` 内（或包 `TagService` 的 `Arc` 内部，查看 `TagService` 现有字段定义后在结构体加字段并在其构造函数里初始化）：
    `stats_cache: std::sync::Arc<tokio::sync::Mutex<Option<(std::time::Instant, (i64, i64, i64, i64, i64))>>>`（存 5 个 `i64` 元组而非依赖 `TagListStats: Clone` 派生，零额外 trait 要求；内存占用 **固定几十字节 O(1)**，单槽只有 1 份全局统计，因为 `stats_row` 本来就不受筛选条件影响，所以**连 HashMap 都不需要**！）。
  - 流程：
    1. 第 1、2 条分页 `COUNT` 与 `items` SQL 照常实时执行，完全不动（分页列表和列表 `total` 永远实时）。
    2. 读 `stats`：先快速 `lock().await` 检查 `loaded_at.elapsed() < TTL`，命中则把 `(total, enabled, auto, manual, covered_users)` 拷出来构造 `TagListStats` 返回；未命中时**保持该 `tokio::sync::Mutex` 持有跨越这一次 `stats_row` 查询**（单槽全局锁只有 1 个 key，30s 才查 1 次，持锁查询不会造成并发瓶颈，反而天然实现了 **single-flight**：同时发现过期的并发请求会排队等第一个查完，后面的拿到锁后再检查一次 `loaded_at` 是否已被刷新（双重检查 `if let Some((t, ref v)) = *guard { if t.elapsed() < TTL { return ... } }`），过期后并发 50 个请求也只回源 **1 次** SQL）。
    3. 查询失败（`.map_err(db_only)?`）时不更新缓存、直接把 Err 返回给当前请求（不缓存错误），已释放锁后后续请求可重试。
  - 可选增强（不需要就能满足性能要求，列作备选）：在各标签成员变动或标签增删改/合并的写路径 commit 后主动清掉这个 `Option`（置 `None`）。由于写路径分散，纯 TTL 30s 已足够简单可靠，若负责人要求“标签合并后顶部数字立即变”再补写路径失效点清单，本期默认纯 TTL 更稳。

##### 【SQL 与索引设计（含拟定迁移 up/down 草稿，只写在正文，不写入仓库）】
- 保留第 3 条 SQL 原文不变（只是 30s 才执行一次），**无新增索引、无迁移文件（up/down 均无）**。
- 不改 `where_sql`（保留原 `ILIKE '%' || $3 || '%'` 无 `ESCAPE` 的现有行为，避免顺手改匹配语义）。
- 若未来不缓存而想优化 SQL 本身（仅备选说明）：`user_tag_member` 上 `(tag_id, user_id)` 覆盖索引可减少回表，但 `COUNT(DISTINCT m.user_id)` 仍需聚合去重，效果远不如直接缓存，故不推荐为它加索引。

##### 【等价性与风险论证】
- `stats` 内 5 个数字在缓存窗口（≤30s）内与最近一次回源结果一致；它与本次请求的 `layer/status/keyword/page` 参数本就无关，所以缓存 key 就是全局常量单槽，**不存在不同筛选条件之间串数据的问题**。
- 权限安全：`ensure_perm` 在 `admin_list_tags` 开头每次请求照常执行（`:1100-1101`），缓存不跳过权限检查，也无越权数据（标签汇总人数本来就是所有有 `tag:read` 权限的后台角色共享的全局统计，不按角色 scope 区分——原代码 `stats_row` 也不带任何 `actor` 过滤，故无权限隔离差异）。
- 唯一可观察差异：标签新建/编辑/启停/合并/成员变动后的 **30 秒内**，顶部 5 个汇总卡片数字可能滞后（最长 30s），而列表项、列表总条数 `total` 与分页**实时准确**（原代码 `total` 与 `stats.total` 也是两个不同口径：前者带筛选、后者全表未删标签数，缓存后 `stats.total` 滞后 ≤30s、`total` 不滞后）。TTL 到期自动刷新，不会永久脏读。

##### 【接口契约与可观察行为变化：无 / 有（具体说明）】
- **有（轻微时效性变化）**：响应 JSON 字段与类型完全不变，`items/total/page/page_size` 实时不变；仅 `stats` 内的 5 个汇总指标（`stats.total/enabled/auto/manual/covered_users`）允许最多滞后 TTL（推荐 30 秒）。需负责人拍板是否接受（D13）。若拍板完全不能接受滞后，则 9B 放弃缓存不做（它对核心下单与前台读路径无直接影响）。

##### 【风险等级】
- 低（单槽 O(1) 内存，无跨 key 串数据风险，`tokio::sync::Mutex` 自动双重检查实现防击穿；风险仅限汇总卡片数字 ≤TTL 延迟，需业务确认）。

##### 【本地单元测试方案】
1. 抽出纯泛型/测试友好的辅助结构 `SingleSlotCache<T>`（内部 `tokio::sync::Mutex<Option<(Instant, T)>>`，`T: Copy` 用 5 元组满足），用 `tokio::test(start_paused = true)` 或注入时钟/手动 `Instant`（测试里直接用可传入 `now: Instant` 的纯判定方法 `fn is_fresh(cached_at: Instant, now: Instant, ttl: Duration) -> bool`）做单测，避免依赖真实 sleep：
   - 缓存新鲜期（`now - cached_at < ttl`）内命中时不执行回源闭包；恰好等于 TTL（`>= ttl`）或超过 TTL 时回源刷新。
   - 回源闭包返回 `Err` 时不覆盖旧缓存状态（或本次调用返回 Err 且不写入新值，下次调用仍会尝试回源）。
2. `tokio::test` 并发防击穿测试（不连 DB）：20 个任务共享 `Arc<SingleSlotCache<(i64,i64,i64,i64,i64)>>` 并发调用 `get_or_refresh`，回源闭包内 `fetch_add(1)` 计数并 sleep 20ms → 断言回源计数 == **1**，且所有任务拿到的 5 元组一致。
3. 字段映射测试：确认元组 `(a, b, c, d, e)` 与 `TagListStats { total: a, enabled: b, auto: c, manual: d, covered_users: e }` 顺序一一对应（防字段错位把 `enabled` 和 `auto` 对调）。

##### 【预计改动文件列表】
- `crates/infra/src/tag/mod.rs`（`TagService` 增加单槽 `stats_cache` 字段及构造函数初始化；`admin_list_tags` 第 3 段改为带 TTL 的单槽缓存读取；附单元测试）
- 无迁移文件、无 `Cargo.toml` 依赖变更（若 `tokio` `sync` feature 未显式声明，与方向 8 一并在根 `Cargo.toml` 补 `"sync"`）。
- 若 `TagService` 定义不在 `tag/mod.rs` 而在同目录子文件（本次核实的 `admin_list_tags` 实现在 `tag/mod.rs:1094`，结构体字段需实施时在该 struct 定义处加一行），改动仍仅限 `crates/infra/src/tag/` 目录内文件。

---

#### 9C `list_products_admin` 后台商品列表白拉 `detail_html` 等大字段丢弃（附带发现分类名查询绑错参数 bug）

##### 【代码现状事实】
- 位置：`crates/infra/src/product/catalog.rs:1364` 起的 `list_products_admin`（函数签名在 `:1364-1367`）。
- SQL 序列（同一 `conn` 串行）：
  1. `SELECT COUNT(*) FROM product p` + `push_admin_filters`（`:1371-1377`）。
  2. 分页列表（`:1380-1392`）：`SELECT {PRODUCT_COLUMNS} FROM product p` + `push_admin_filters` + `ORDER BY p.updated_at DESC, p.id DESC LIMIT $.. OFFSET $..`，其中 `PRODUCT_COLUMNS`（`product/model.rs:98`）包含全部 **28 列**，含 **`image_urls`（JSONB 图片数组）、`image_asset_ids`（JSONB）、`detail_html`（富文本详情 HTML，单条常达几十 KB）**，被反序列化为 `ProductRow`（`product/model.rs:24-53`，三字段均为非空 `Value`/`Value`/`String`）。
  3. 分类名查询（`:1394-1404`）：收集 `product_ids` 后执行 `SELECT id, name FROM category WHERE id = ANY($1)`，**但 `.bind(&product_ids)` 绑的是商品 id 列表，而不是商品的 `category_id` 列表**！随后 `:1437` 用 `category_id.and_then(|id| category_names.get(&id))` 去 map 里找 `category_id` → 因为 map 的 key 是“与商品 id 数值相等的分类 id”（偶然撞上或根本查不到），导致 **`category_name` 长期为 `null` 或错配分类名**（这是一个真实正确性 bug，不只是性能问题）。
  4. 本页 SKU id 查询（`:1408-1420`，`WHERE product_id = ANY($1) AND deleted_at IS NULL`，已是本页批量无 N+1）+ `fetch_stock_on`（1 条库存查询，本页 SKU）。
- 字段映射核对（`:1432-1465` 构造 `ProductAdminListItem`）：从 `ProductRow` 读取的字段只有 `id, spu_code, name, category_id, status, main_image_url, main_image_asset_id, exclude_member_discount, purchase_limit, price_min_cents, price_max_cents, sku_count, scheduled_action, scheduled_at, schedule_failed_at, schedule_fail_reason, published_at, off_shelf_at, version, deleted_at, created_at, created_by, updated_at, updated_by`（共 24 列）→ **`image_urls`、`image_asset_ids`、`detail_html` 这 3 个最宽、最占传输和解码成本的字段被 SELECT 出来并在 `into` 映射后随 `products` 一起丢弃**。分页 SQL 已经做了 `LIMIT/OFFSET`（不是全表拉取），所以问题纯粹是“20 行 × 富文本大字段白传输”。
- 现有 `idx_product_updated`（`20261224093000:66`）在库中（排序 `p.updated_at DESC, p.id DESC` 计划是否免 Sort 可在第五节用只读 EXPLAIN 顺手看，非主要矛盾）。

##### 【具体修改方案】
1. **主优化（纯零契约收益）**：在 `crates/infra/src/product/model.rs` 新增列表专用常量：
   `ADMIN_LIST_PRODUCT_COLUMNS = "id, spu_code, name, category_id, status, main_image_url, main_image_asset_id, exclude_member_discount, purchase_limit, price_min_cents, price_max_cents, sku_count, scheduled_action, scheduled_at, schedule_failed_at, schedule_fail_reason, published_at, off_shelf_at, version, deleted_at, created_at, created_by, updated_at, updated_by"`（**24 列，严格按上面映射用到的 24 个字段逐一核对，不含 `image_urls, image_asset_ids, detail_html`**）。
   - 在 `catalog.rs`（或 `product/model.rs`）定义 `#[derive(Debug, sqlx::FromRow)] struct AdminListProductRow`（24 个字段，字段名与 SQL 列名一致，类型与 `ProductRow` 对应字段完全相同），把 `:1381` 的 `SELECT {PRODUCT_COLUMNS}` 换成 `SELECT {ADMIN_LIST_PRODUCT_COLUMNS}`，`.build_query_as::<AdminListProductRow>()`，`:1423-1465` 映射代码读取的 24 个字段名原封不动（因为字段名一致，几乎只需改 row 类型名）。
   - 不动 `PRODUCT_COLUMNS` 本身（其它详情接口、`list_products_mp` 等仍依赖完整 `ProductRow`），不动 `push_admin_filters`、`ORDER BY`、分页、SKU 与库存查询逻辑。
2. **顺带发现的 `category_name` 绑错参数 bug（分开提交，需负责人确认是否同批上线）**：
   - 修法：`:1394` 处额外收集 `let category_ids: Vec<i64> = products.iter().filter_map(|p| p.category_id).collect::<std::collections::BTreeSet<_>>().into_iter().collect();`（去重后的分类 id），`if !category_ids.is_empty()` 时执行 `SELECT id, name FROM category WHERE id = ANY($1)` 并 **`.bind(&category_ids)`**。`category_name` 映射逻辑 `:1437` 不用改。
   - **注意契约影响**：修复后 `category_name` 会由原来错误的 `null`/错值变成**正确的分类名称**——这是修 bug 带来的字段值变化，必须单独成 commit 并在发布说明中告知前端/负责人，不能混在“纯性能优化、行为完全不变”里悄悄上线。若负责人要求本批严格零行为变化，可先只上第 1 项（窄列），把第 2 项放单独 bugfix PR（D15 列出决策）。

##### 【SQL 与索引设计（含拟定迁移 up/down 草稿，只写在正文，不写入仓库）】
- **无新增索引、无迁移文件（up/down 均无）**。只把分页 SELECT 的投影列从 28 列缩为 24 列，WHERE、ORDER BY、LIMIT/OFFSET 完全不变。

##### 【等价性与风险论证】
- **窄列优化（第 1 项）100% 等价**：分页 `WHERE` 条件只引用 `product` 的过滤列（在 `WHERE` 中，不受 SELECT 投影列删减影响——前提是确认 `push_admin_filters` 不引用 `detail_html/image_urls` 作为 SELECT 输出别名，它直接操作 `product p` 表列，SELECT 里都有这些表本身无需输出即可用于 WHERE）；`ORDER BY p.updated_at DESC, p.id DESC` 用的 `updated_at` 和 `id` 两列都在 24 列内且仍在 `product` 表中；`ProductAdminListItem` 用到的每个字段全部包含在 24 列中，因此输出 `ProductAdminListItem` 每个字段的值与类型与改前逐字相等。少传的 3 个字段都是大对象，PG→Rust 序列化/反序列化/内存占用显著下降。
- **bug 修复（第 2 项）**：只改变 `category_names` map 的构建输入（从 `product_ids` 改为 `category_ids`），让原本逻辑意图（按 `category_id` 查分类名）真正实现；空 `category_ids`（本页商品都无分类或空页）时与原一样得到空 map 且不执行 SQL，行为一致。

##### 【接口契约与可观察行为变化：无 / 有（具体说明）】
- 第 1 项窄列优化：**无**变化（请求与响应 JSON 完全不变）。
- 第 2 项分类名 bug 修复：**有**（正确性修复导致的变化）——后台商品列表 `items[].category_name` 从错误的 `null`/撞名结果恢复为商品所属分类的真实 `name`（若分类已被物理删除导致查不到仍为 `None`→`null`）。需负责人明确批准单独上线（D15）。

##### 【风险等级】
- 窄列优化：**低**（纯 SELECT 少取未用列）。
- 分类名 bug 修复：**低**（单行 bind 修正，但因改变返回字段值，需单独提交与说明）。

##### 【本地单元测试方案】
1. **列集合精确匹配测试（纯 Rust）**：定义 24 个预期列名的常量数组，断言 `ADMIN_LIST_PRODUCT_COLUMNS.split(", ").collect::<Vec<_>>()` 与该数组完全一致（24 个元素、无重复、不含 `detail_html`/`image_urls`/`image_asset_ids`），且断言 `ProductAdminListItem` 映射所需列都在其中（用编译期字段读取 + 映射函数单测覆盖）。
2. **`AdminListProductRow` → `ProductAdminListItem` 映射测试**：构造包含 `schedule_failed_at: Some(...)`（验证 `schedule_failed == true`）、`category_id: None/Some`、价格区间 `price_display` 的 row，验证除 `category_name`（来自外部 map）外所有映射字段与用完整 `ProductRow` 走原映射逻辑得到的字段值一致。
3. **bug 修复参数测试（若批准修）**：把“提取去重非空 `category_ids`”抽成小纯函数，断言输入商品行 `[{id:10, category_id:Some(3)}, {id:11, category_id:Some(3)}, {id:12, category_id:None}]` 返回 `[3]` 而不是 `[10,11,12]`；并在代码评审中核对 `.bind(&category_ids)` 不再绑 `product_ids`。若可在隔离 PG 跑集成测试，验证返回的 `category_name` 等于 `category` 表中对应 `id` 的 `name`。

##### 【预计改动文件列表】
- `crates/infra/src/product/model.rs`（新增 `ADMIN_LIST_PRODUCT_COLUMNS` 常量与 `AdminListProductRow` `FromRow` 结构体，或结构体放 `catalog.rs` 私有定义更内聚——推荐放 `catalog.rs` 私有，只改常量放 `model.rs` 或直接常量也放 `catalog.rs` 私有，最终只动 `catalog.rs` 一个文件即可）
- `crates/infra/src/product/catalog.rs`（`list_products_admin` 分页查询换用 24 列常量与私有 `AdminListProductRow`；若批准修 bug 再改 `:1394-1404` 的分类 id 收集与绑定，单独 commit）
- 无迁移文件、无 `Cargo.toml` 变更。

---

#### 9D `DistributionService::admin_list_distributors` 团队数过滤与列表计算逐行多层标量子查询及冗余 JOIN

##### 【代码现状事实】
- 位置：`crates/infra/src/distribution/service.rs:637-717`（`admin_list_distributors`；详情复用函数 `fetch_distributor_list_row` 在 `:719-744` 也有同样的 `base` 字符串，但详情按 `d.id = $1` 只算 1 行，不慢，**不要动详情单条函数**）。
- 过滤参数：`keyword_like/keyword_raw/phone_hash`（`:651-652`）、`status`（`:653`）、`team_size`（`:654-660`：支持 `"none"`（含 `0/no_downline` 别名）、`"1-10"`、`"11+"`，非法值被归为 `None`）。
- `base` SQL（`:661-680`）SELECT 列表末尾每行带 **2 个标量子查询**：
  - `direct_count`：`(SELECT COUNT(*) FROM distributor_relation r WHERE r.parent_id = d.id)::bigint`；
  - `second_level_count`：三层嵌套 `IN`——`r2.parent_id IN (SELECT d2.id FROM distributor d2 WHERE d2.user_id IN (SELECT r.user_id FROM distributor_relation r WHERE r.parent_id = d.id))`（`:666-668`）。
  - `FROM` 部分（`:669-673`）固定 4 个 LEFT JOIN：`"user" u`（昵称/手机号/编号筛选与展示用）、`distributor_relation pr ON pr.user_id = d.user_id`、`distributor pd ON pd.id = pr.parent_id`、`"user" pu ON pu.id = pd.user_id`——后 3 个 `pr/pd/pu` JOIN **只服务于输出列 `parent_id` 和 `parent_nickname`**，在 `WHERE`（`:674-680` 的 `$1..$4` 条件）和 `team_condition`（`:681-684`）里**一次都没用到**！
  - `WHERE` 条件为：`$1` 模糊匹配（`dist_code/nickname/user_no/phone_masked ILIKE '%'||$1||'%' ESCAPE '\'` 或 `CAST(d.id AS text) = $2 OR CAST(d.user_id AS text) = $2`）、`$3`（`u.phone_hash = $3`）、`$4`（`d.status = $4`）。注意 `$3` 和 `$1` 分支引用 `u.phone_hash/u.nickname...`，`$3` 非 NULL 时 INNER 行为受 `u.phone_hash` 为 NULL 影响（LEFT JOIN `u` 保留即可，不改语义）。
- 两条外层 SQL（`:686-708`，同 `conn`）：
  - `COUNT`：`SELECT COUNT(*) FROM ({base}) t WHERE ($5::text IS NULL OR ($5='none' AND t.direct_count + t.second_level_count = 0) OR ($5='1-10' AND ... BETWEEN 1 AND 10) OR ($5='11+' AND ... >= 11))`；
  - 分页：`SELECT * FROM ({base}) t <同上 team_condition> ORDER BY t.id DESC LIMIT $6 OFFSET $7`。
  - 问题：
    1. 只要 `team_size` 是 Some，外层 WHERE 就必须用到 `t.direct_count + t.second_level_count` → 所有满足基础条件的候选行（**在 `ORDER BY ... LIMIT 20` 之前**）都要算出两层团队人数（第一层 COUNT + 三层 IN 的子计划/连接），代销量越大、候选行越多越慢。
    2. 即使 `team_size` 是 `None`（默认列表场景），COUNT 查询把带 `direct_count/second_level_count` 投影的 `({base}) t` 整体包起来，是否被 PG 裁剪掉无用目标列取决于 planner 对 `$5::text IS NULL` 参数化 OR 条件的常量折叠与裁剪顺序；不能依赖 planner 一定省掉，**直接在 SQL 结构上不写出这些子查询最确定**。同样分页查询即使只取 20 行，也可能让目标列子查询在 Sort/Limit 之前对大量候选行执行。
- 表与索引约束（distribution 迁移 SQL 已核对）：`distributor` 有 `uk_distributor_user UNIQUE(user_id)`（`:25`）和 `idx_distributor_status(status, id DESC)`（`:37`）；`distributor_relation` `user_id` 为主键（`:41`）且有 `uk_relation_user` UNIQUE（`:46`）、`parent_id REFERENCES distributor(id)`（`:42`）和 `idx_relation_parent(parent_id, bound_at DESC)`（`:51`）。

##### 【具体修改方案】
保持 `AdminDistributorListRow`（代码里叫 `DistributorListRow`）结构与 `to_item()` 输出完全不变，按 `team_size` 是否为 `None` 分两条路径（两条路径结果都与原 SQL 严格等价）：

1. **默认路径 `team_size.is_none()`（最常见，零聚合过滤需求）**：拆成“轻量 COUNT + 先取本页 20 个 id + 只对这 20 个 id 查完整 `DistributorListRow` 字段”3 步（或 2 步 SQL：把 COUNT 和 page_ids 合并或保留 3 条索引小查询，远低于原计算成本）：
   - **COUNT（新）**：不再包 `({base}) t`，直接：
     ```sql
     SELECT COUNT(*) FROM distributor d
     LEFT JOIN "user" u ON u.id = d.user_id
     WHERE ($1::text IS NULL OR d.dist_code ILIKE '%' || $1 || '%' ESCAPE '\' OR ... )
       AND ($3::text IS NULL OR u.phone_hash = $3)
       AND ($4::text IS NULL OR d.status = $4)
     ```
     原封不动复用原 `WHERE` 片段（`$1..$4` 绑定与原文本一致，不需要 `$5`）；去掉 `pr/pd/pu` 三个 LEFT JOIN，去掉两个团队标量子查询。
     - 等价证明：① `u` JOIN 条件 `u.id = d.user_id` 是主键匹配，每行 `d` 至多匹配 1 行 `u`（原查询就是 `LEFT JOIN "user" u`，保留）；② 去掉的 `pr` 连接条件是 `pr.user_id = d.user_id`，`distributor_relation.user_id` 有 PK/UNIQUE 约束 → `pr` 对每个 `d` 至多 1 行 → `LEFT JOIN pr` 既不丢行也不复制行；`pd` 连接条件 `pd.id = pr.parent_id`（`pd.id` 主键）至多 1 行、`pu` 连接条件 `pu.id = pd.user_id`（`pu.id` 主键）至多 1 行 → 这 3 个 LEFT JOIN 对行数基数严格为 1:1，删去它们后 `COUNT(*)` 完全不变。③ 原外层 `WHERE ($5 IS NULL OR ...)` 在 `team_size` 为 `None`（绑定 `$5 = NULL`）时 `NULL IS NULL` 为 true，整个 OR 恒为 true，删去后过滤条件不变。
   - **本页 `page_ids`**：执行 `SELECT d.id FROM distributor d LEFT JOIN "user" u ON u.id = d.user_id WHERE <同一 $1..$4 WHERE> ORDER BY d.id DESC LIMIT $5 OFFSET $6`（注意这里参数重编号为 `$1..$6`：bind 顺序依次 `&keyword_like, &keyword_raw, &phone_hash, &status, (page_size as i64), (((page - 1) * page_size) as i64)`，用 QueryBuilder 自动编号最稳妥）。只访问 `d` 和 `u`、按 `d.id` 有序取 ≤20 个主键 id。
   - **本页完整行**：若 `page_ids` 非空，执行与 `base` 完全相同的 SELECT 列、FROM 4 个 LEFT JOIN（因为输出需要 `parent_id`/`parent_nickname`），但 WHERE 改为 **`WHERE d.id = ANY($1)`**（`.bind(&page_ids)`），外面加 `ORDER BY d.id DESC`：
     `SELECT <base 的 SELECT 列原样含 direct_count/second_level_count> FROM distributor d <原4个LEFT JOIN原样> WHERE d.id = ANY($1) ORDER BY d.id DESC`
     - 此时 `base` 里的两个团队标量子查询**只对 ≤ `page_size`（默认 20）个 `d.id` 计算**，绝对不可能对几千候选行算子查询。
     - 输出列与原 `DistributorListRow` 完全相同，按 `ORDER BY d.id DESC` 排好序，顺序与 `page_ids` 相同（因为 `page_ids` 就是同一 ORDER BY `d.id DESC` 切出来的），`total` 用上面的轻量 COUNT，`has_more` 保持 `(page as i64 * page_size as i64) < total`（`:709` 原公式不动）。`page_ids` 为空时跳过第 3 步直接返回空 `items`，`total` 仍为真实 COUNT。

2. **非默认路径 `team_size.is_some()`（`none` / `1-10` / `11+` 团队规模筛选）**：因为过滤条件本身依赖每个分销员的团队总人数（`direct_count + second_level_count`），无法在取 20 条 id 前跳过团队数计算。保守保留原分页与 COUNT 逻辑（避免改动边界条件语义），但可做两点低风险 SQL 简化：
   - `second_level_count` 标量子查询可等价改写为扁平 JOIN（可选）：
     ```sql
     (SELECT COUNT(*) FROM distributor_relation r
       JOIN distributor d2 ON d2.user_id = r.user_id
       JOIN distributor_relation r2 ON r2.parent_id = d2.id
      WHERE r.parent_id = d.id)::bigint AS second_level_count
     ```
     - **等价证明**：原式统计满足 `r2.parent_id ∈ {d2.id : d2.user_id ∈ {r.user_id : r.parent_id = d.id}}` 的 `distributor_relation r2` 行数。由于 `distributor.user_id` UNIQUE，`{d2.user_id ∈ S}` 与 `JOIN distributor d2 ON d2.user_id = r.user_id` 对每个 `r.user_id` 至多命中 1 个 `d2.id`；反过来每个 `d2` 若被命中对应唯一 `user_id`，而 `distributor_relation.user_id` UNIQUE 保证 `(r.parent_id = d.id, r.user_id = d2.user_id)` 的 `r` 至多 1 行 → `r JOIN d2` 产出的 `(r.user_id, d2.id)` 对集合**无重复且与原 IN 集合一一对应**。最后每个 `d2.id` 连接 `distributor_relation r2 ON r2.parent_id = d2.id`：因为 `r2` 表的每一行都有唯一确定的 `r2.parent_id`（单个值，非数组），每个 `r2` 最多与 1 个 `d2.id`（且 `d2.id` 在本结果集中互不重复）匹配 → 扁平 JOIN 的 `COUNT(*)` 恰好等于满足 IN 条件的 `r2` 行数，既不放大也不遗漏。扁平 JOIN 可直接利用 `idx_relation_parent(parent_id, ...)` 走索引嵌套循环，避免多层 SubPlan 开销。
   - `team_size` 筛选下的 COUNT 仍需保留 `direct_count` 计算（因 `team_condition` 用到它），把 COUNT 写成只 SELECT `direct_count, second_level_count`（不需要完整 16 列基础字段与 `pr/pd/pu` JOIN）的子查询可再省 `pr/pd/pu` 的 JOIN 成本：
     把 COUNT 写成 `SELECT COUNT(*) FROM (SELECT d.id, (SELECT COUNT(*) ...) AS direct_count, (<上式或原IN>) AS second_level_count FROM distributor d LEFT JOIN "user" u ON u.id = d.user_id WHERE $1..$4) t <team_condition>` —— 去掉了 `pr/pd/pu` 3 个 JOIN 和无关 SELECT 列，`t` 只需含 `direct_count, second_level_count` 两列即可被 `team_condition` 引用（`team_condition` 只用 `t.direct_count` 和 `t.second_level_count`，不引用 `t.id`！已核对 `:681-684` 只引用这两列）。这点对 `team_size = Some` 也是**严格等价**的零风险简化。

##### 【SQL 与索引设计（含拟定迁移 up/down 草稿，只写在正文，不写入仓库）】
- **无新增索引、无迁移文件（up/down 均无）**：
  - `distributor` 主键 `id` 支持 `ORDER BY d.id DESC` 与 `WHERE d.id = ANY($1)`；`d.status` 有 `idx_distributor_status`；`keyword` 的 `'%...%'` ILIKE 前导通配本就无法走普通 B-tree（原逻辑如此，保持不改，不强加 pg_trgm 扩展——新扩展涉及权限与迁移风险，不值得在本期做）。
  - 团队计数 JOIN 使用现有 `idx_relation_parent(parent_id, ...)`（`parent_id` 前导匹配）与 `distributor.user_id` 唯一索引/`distributor_relation.user_id` 主键，已够用。
- 上述新写的几条只读 SQL 已在第五节列出对应 `EXPLAIN (COSTS OFF)`，供上线前确认无意外计划退化。

##### 【等价性与风险论证】
- `team_size.is_none()` 路径等价性：
  - `total`：轻量 COUNT 去掉了 3 个对行数严格 1:1 的 LEFT JOIN 和 `WHERE true` 的 `team_condition`，与原 `SELECT COUNT(*) FROM ({base}) t WHERE ($5 IS NULL OR ...)` 在 `$5 = NULL` 时的结果完全相等。
  - `items`：第 1 步 `page_ids` 用与 `base` 完全相同的 `$1..$4` WHERE 和相同的 `ORDER BY d.id DESC LIMIT/OFFSET` 切出本页 id；第 2 步 `WHERE d.id = ANY($1)` 用主键集合取回这些行并再次 `ORDER BY d.id DESC` 排序 → 得到的 `DistributorListRow` 列表与原 `SELECT * FROM ({base}) t WHERE true ORDER BY t.id DESC LIMIT/OFFSET` 在相同数据快照下**逐行、逐列、同顺序相等**（`DistributorListRow` 字段来自相同的列与 LEFT JOIN，无任何遗漏）。
  - `has_more` 公式不变。多语句间（轻量 COUNT、page_ids、本页行）若遇并发新增分销员，可能COUNT与页内容有 1 条差异——原代码的 COUNT 与分页 SELECT 本来也是**两条分开的 autocommit SQL**（`:687` 与 `:696` 各自 `.fetch_...(&mut *conn)` 非事务执行），同样存在此特性，未改变事务隔离级别。
- `team_size.is_some()` 路径：只去掉了未被 `team_condition` 或 `WHERE` 引用的 JOIN 和输出列（`pr/pd/pu` 已证 1:1 不改行数基数；`direct_count` 仍保留原 SQL 表达式计算，`second_level_count` 若采用扁平 JOIN 已给出严格不放大不遗漏证明；若保守起见也可连 `second_level_count` 都保留原三层 IN 文本只去掉多余 JOIN，更稳——**推荐保守版：保留原 `second_level_count` 与 `direct_count` 文本一字不改，只在 COUNT 的 `base` 子查询中去掉未引用的 `pr/pd/pu` JOIN 和无关 SELECT 列**；扁平 JOIN 作为可选加速留单测/EXPLAIN 对比后再定）。**本方案默认采用这个保守版**（原两个标量子查询文本一字不动，风险更低）。

##### 【接口契约与可观察行为变化：无 / 有（具体说明）】
- **无**变化。请求参数、`keyword`/`status`/`team_size` 归一化规则、分页默认值与上限、`DistributorListResponse` 的所有字段（`items` 内 `direct_count`/`second_level_count`/`parent_id`/`parent_nickname` 等值、排序、`total/page/page_size/has_more`）全部保持不变。

##### 【风险等级】
- 低到中低（纯读 SQL 结构等价改写；`team_size=None` 默认路径收益大且证明简洁，`team_size=Some` 保守版只删未引用 JOIN 与无关列，风险很低）。

##### 【本地单元测试方案】
1. **SQL 构造与参数绑定测试（不连库）**：抽出三个 SQL 构造函数（`count_sql(team_size: bool)`、`page_ids_sql()`、`page_rows_by_ids_sql()`），断言：
   - `team_size=None` 的 COUNT SQL 不含 `direct_count`、`second_level_count`、`pr.`、`pd.`、`pu.`、`LEFT JOIN distributor_relation pr`，但保留 `$1..$4` 过滤文本及 `ESCAPE '\'`；`page_ids` SQL 含 `ORDER BY d.id DESC LIMIT ... OFFSET ...` 且不含标量子查询；`page_rows_by_ids_sql` 含 `WHERE d.id = ANY($1)` 和 `ORDER BY d.id DESC`，且 `SELECT` 列与原 `base` 的 SELECT 列逐字一致。
   - 用 `sqlx::query` 构建对应 `.bind(...)` 后检查参数个数与 SQL 最大 `$n` 编号一致（或直接断言 `QueryBuilder` 生成的占位符连续）。
   - `team_size=Some` 保守版 COUNT 的包装子查询只含 `direct_count, second_level_count` 两列输出且仍带 `team_condition` 原文（`$5` 绑定保留）。
2. **纯 Rust 数据等价模型测试**：在测试里用 Vec 模拟 `distributor`、`user`、`distributor_relation` 三张表（构造多级下线树：二级关系交叉、无上级 `parent_id=NULL`、直推多二级多、空团队等），用纯 Rust 实现“原三层 IN 计数”与“简化后查询逻辑”对同一批过滤条件（覆盖 `$1` 四种匹配分支、`phone_hash`、`status`、`team_size` 的 `None/none/1-10/11+`）计算结果，断言 `(items 各字段, total, has_more)` 完全相等（同时可用于核对若未来采用扁平 JOIN 计数时与原三层 IN 的等价性——用随机树 1,000 组做模型对拍，不依赖 DB）。
3. 边界测试：`page_ids` 为空时不执行按 `ANY` 查行的 SQL（用封装函数提前返回空 Vec 的分支测试验证），`total` 非 0 但 `offset` 超范围时返回 `items=[]`、`has_more=false`（与原 `(page*page_size) < total` 公式一致：注意若 `total=0` 则 `page*size < total` 为 false；若 `total > page*size` 但因并发删除导致本页空，原公式 `page*size < total` 仍为 true——我们保留原公式 `has_more = (page as i64 * page_size as i64) < total` 而不是改成 `items.len() == page_size`，确保连这种并发边界行为都和原代码一模一样！）。

##### 【预计改动文件列表】
- `crates/infra/src/distribution/service.rs`（仅改 `admin_list_distributors` `:661-717` 的 SQL 拼装与查询步骤；`fetch_distributor_list_row` 与详情接口保持原样不动；补模块内纯单测）
- 无迁移文件、无 `Cargo.toml` 变更。

---

**顺带核查过、确认不是本次性能硬伤的热点（明确排除，避免误改）**：
- 后台优惠券模板列表 `marketing/coupon.rs:19-48` 的 `TEMPLATE_STATS_SELECT`：已使用 `LATERAL (SELECT count... FROM coupon_instance ci WHERE ci.template_id = t.id) s` 并在 PG 内完成聚合，且 `coupon_instance` 已有 `idx_coupon_instance_template(template_id, status)`（`20261225200000` 迁移 `:131`），**不是 Rust 循环 N+1**，不建议为它改动。
- `PlatformConfigProvider`（`platform/provider.rs:120-175`）：已有带 `loaded_at` 过期判断的进程内缓存（`Arc<RwLock<...>>`），**不是每次请求都查库读平台配置**，无需重复加缓存。
- 数据分析 `compute_day_live` 的明细行查询（`queries.rs:322` 附近）：已经使用 `order_id = ANY($1)` 批量查询订单项，不在按订单循环里逐条查，无需再去 N+1。
- 后台用户列表页内标签填充 `load_user_tag_briefs`（`user/service.rs:1358`）与后台商品列表页内 SKU/库存批量查询（`product/catalog.rs:1409, 1421`）：均已是按本页 id 批量查询，没有 N+1，9A/9C 均保留不动。

---

## 三、需要负责人拍板的决策点清单（D1–D16）

> 使用说明：每项列出 2–3 个选项、推荐项与理由。若负责人只回复“同意第一批推荐项”，即视为对标注为【推荐】的选项一次性授权，未标注授权的第二批/可选方向仍不启动开发。所有改动均在负责人明确批准后才实施，本次交付未修改仓库代码。

### D1 库存流水（`inventory_ledger`）默认排序与索引路线（方向 2B）
- **选项 A（推荐）**：接受默认排序由 `ORDER BY l.id DESC` 改为 **`ORDER BY l.created_at DESC, l.id DESC`**，新建 `(created_at DESC, id DESC)` 复合索引（`20261229120200`，`CONCURRENTLY` 无事务执行），使 `WHERE l.created_at >= cutoff` + 排序天然走该索引顺序输出、消除全区间 Sort 或全表扫描；保留旧 `idx_ledger_created(created_at DESC)` 不删（首批只建不删）。
- **选项 B**：保持 `ORDER BY l.id DESC` 不变（用 `inventory_ledger` PK `id` 倒序扫描天然有序，配合 COUNT 优化与过滤索引），不建 `(created_at DESC, id DESC)` 索引，仅做 `list_balances` 的 COUNT 按需 JOIN / summary 缓存等治理。
  - 补充说明（基于已核实计划特征）：默认无筛选时 PK 倒扫 + `LIMIT 20` 本来就很快，真正慢的是带筛选的 COUNT 和 cutoff 过滤下的排序；因此若选 B，也可按 EXPLAIN 选择补 `(biz_type, id DESC)` 部分或普通索引（`20261229120400` 草稿已在 2B 给出）。
- **选项 C**：暂不动流水排序与流水索引，本批只做 `list_balances` 低风险治理和流水 COUNT 按需 JOIN，等负责人拿到第五节 EXPLAIN 结果后再决定。
- **推荐 A 的理由**：`created_at` 与 `id`（BIGSERIAL）在正常写入下基本同序，改排序后新索引 `(created_at DESC, id DESC)` 同时满足 `created_at >= cutoff` 范围过滤与精确排序，扩展 `sku_id`/`biz_type` 过滤时 PG 也可在索引扫描上边过滤边停满 20 行；`cutoff` 是 730 天前（`retention_notice` 固定保留近 2 年提示已原样保留），线上绝大部分数据可能都在 730 天内导致 `cutoff` 过滤选择性弱（第五节 SQL-02 可查实际占比），此时 `(created_at DESC, id DESC)` 直接沿时间序取前 20 行优势最大。
- **可观察变化与回滚**：同微秒内两行仍按 `id DESC`（BIGSERIAL 递增即后插入在前，与同微秒原 `id DESC` 顺序**完全一致**）；跨微秒时若两行 `created_at` 与 `id` 顺序不一致（如补录历史 `created_at` 流水），列表先后顺序按 `created_at` 排列而不再严格按写入 `id` 排列。回滚只需改回代码字符串，索引可保留或回滚 down 删除。若不能接受任何跨微秒次序变化，选 B。

### D2 操作日志（`list_logs`）`COUNT(*)` 策略（方向 2A）
- **选项 A（推荐，第一批）**：保持实时 `COUNT(*)`，靠“去掉 4 个被丢弃宽列（`before_json/after_json/user_agent/request_id`） + QueryBuilder 按需条件去掉重复 `created_at >= cutoff` 与 `$n IS NULL OR` + `(created_at DESC, id DESC)` 索引”解决慢查询。
- **选项 B**：在选项 A 的 SQL 优化之上，对相同过滤条件的 `COUNT(*)` 结果加 **10 秒进程内缓存**，带容量硬上限（最多 **512 个 key**，超出时清空或淘汰最旧项，单条只存一个 `i64` 和插入时间戳，总内存 **< 200 KB**）与过期清理；缓存 key 必须由**原始过滤参数**（`actor_id`、`actor_like`、`module`、`action`、`result_filter`、归一化后的 `from/to`）组成，**严禁把每次变动的 `now - 365d` cutoff 时间戳直接拼进 key**（否则每秒 key 都不同、缓存永远失效且涨满 512 上限；应在缓存项内部用当前 `now` 计算 cutoff 或按请求归一化时间桶 key——推荐缓存 key 存归一化秒级时间桶或只缓存固定 `from/to` 已显式传入的查询，实施按 2A 方案给定的 key 规则执行）。
- **选项 C**：默认实时 COUNT，但代码内置缓存开关/常量，首批上线 EXPLAIN 与压测确认实时 COUNT 仍然 >500ms 时，不重新发版改逻辑、仅改配置开启 B。
- **推荐 A（或 C 的保守姿态）的理由**：实时 COUNT 数据 100% 准确，且 `operation_log` 约 10.8 万行 / 51MB 体量并不大（PG `shared_buffers=512MB` 基本能全装进内存），慢的根因主要是排序 + 宽列 IO + 多条件 OR 写法而非 COUNT 本身；把简单索引和 SQL 改对后大概率 COUNT 已降到毫秒级。
- **若选 B 的可观察影响（必须知晓）**：`total` 与分页末页边界最多滞后 **10 秒**（刚写入的新操作日志前 10 秒内可能 `items` 里已出现但 `total` 暂未 +1，或筛选下新匹配行 `total` 少算几个）；注意该响应类型 `OperationLogListResponse` **没有 `has_more` 字段**（前端翻页依据 `total` 或返回条数判断），所以影响体现为总条数数字与总页数轻微滞后，10 秒后自动恢复准确，无脏数据持久化。

### D3 库存流水 COUNT 与 `list_balances` 的 `summary` 缓存组合（方向 2B）
- **选项 A（推荐）**：`list_ledger` 的 `COUNT(*)` **保持实时**，`list_balances` 的 `load_summary`（已核准为不接收筛选参数的全局汇总，`WHERE s.deleted_at IS NULL`）加**容量 = 1 的单槽 10 秒进程内缓存**（O(1) 内存 < 200 B，天然不随筛选参数串数据）+ `list_balances` 按方向 2B 给出的 `push_balance_from` / `push_balance_where` 拆分，让 COUNT 在无需特定 JOIN 表时省掉不必要的表连接。
- **选项 B**：`list_ledger` 的 `COUNT(*)` 和 `load_summary` **都加 10 秒进程内缓存**（流水 COUNT 缓存容量硬上限 512 条、内存 < 200 KB 并带过期清理；`load_summary` 因是全局唯一汇总仍用容量 = 1 的单槽 10 秒缓存）。对 `list_ledger` 翻页 COUNT 卡顿改善最大（COUNT 常与流水筛选扫描一样贵）。
- **选项 C**：两个 COUNT 和 `summary` 都**不缓存**，只做动态 SQL、按需 JOIN 和索引。
- **推荐 A 的理由**：`load_summary` 往往比单页 `LIMIT 20` 贵得多（要对所有匹配行做聚合，无法靠 LIMIT 早停），给它 10s 缓存收益大且只影响顶部汇总卡；而流水列表的 `total` 直接影响运营对账页数预期，先保持实时。若压测发现流水 COUNT 仍是 P95 主要来源，再升级到 B。
- **可观察影响**：选 B 时，筛选条件下的 `list_ledger` 的 `total` 与 `has_more`（`list_ledger` 有 `has_more` 字段，`:257`）最多滞后 **10 秒**（`has_more` 由缓存的 `total` 或按当前页推导——保持按 `(page as i64 * size as i64) < cached_total` 计算则同步滞后 ≤10s）；选 A 时流水 `total/has_more` 实时准确，只有 `list_balances` 顶部 `summary` 汇总数字最多滞后 10 秒（`items` 与分页 `total` 实时）。

### D4 会话 `last_seen_at` 节流间隔与空闲超时边界（方向 3）
- **选项 A（推荐）**：节流间隔 **X = 30 秒**。内存先判断 `now - row.last_seen_at >= 30s` 才执行 `UPDATE ... SET last_seen_at = $2 WHERE id = $1 AND last_seen_at <= $2 - interval '30 seconds'`。
- **选项 B**：节流间隔 **X = 60 秒**，SQL 间隔同步用 `interval '60 seconds'`。写放大比 30s 再降一半（从 30s 一次降到 60s 一次），但会话空闲死线误差窗口扩大到 60 秒。
- **选项 C**：只做 SQL 条件更新（去掉内存预检，每请求仍发 UPDATE SQL，靠 SQL 的 WHERE 条件不满足时不写行）。写 WAL 确实减少了，但**每请求仍要多发 1 条 SQL、多占用 1 次池连接 checkout、多一次 PG 查询解析与行锁检查**，对连接池占用的缓解远不如 A/B，**不推荐**作为首选（可作为过度保守时的折中）。
- **推荐 A（30s）的理由与误差论证**：
  - 后台 `SESSION_IDLE_MINUTES = 30`（30 分钟空闲超时，`domain/src/settings.rs:11`），前台 `SESSION_TTL_DAYS = 7`（7 天，`user/service.rs:48`，前台过期判断只看 `expires_at` 与 `status/revoked`，不看 `last_seen_at` → **前台过期时刻误差为 0**）。
  - 节流后 `last_seen_at` 落库值最多落后真实最后活跃时间 X 秒（30 或 60 秒）→ 后台基于 `row.last_seen_at` 算 `idle_deadline = last_seen_at + 30min` 时，活跃会话在节流窗口内不会把空闲死线推后（即**空闲死线最多比不节流时早到 X 秒，绝不会推迟会话过期**；原本用户活跃每 1 秒请求一次死线会不断续期，节流后最多每 30s 续一次，对持续活跃的用户，`now - last_seen_at` 永远 < 30s ≪ 30min，**绝不会误杀活跃用户**；只有恰好在最后活跃后 29分30秒~30分00秒这个 30 秒窗口边缘的请求，比原逻辑提前几秒被判空闲超时）。
  - 会话列表“最近活跃时间”展示：已核实全仓**没有任何接口把 `admin_session.last_seen_at` 或 `user_session.last_seen_at` 作为“最近活跃时间”直接返回展示**（后台账号列表展示的是 `last_login_at`），因此界面展示影响为 **0**。
  - 写放大收益：30s 节流可消除稳态活跃期约 95%–99% 的 `UPDATE session`（行锁冲突、HOT update WAL、autovacuum 压力、每请求 1 次池 checkout）；60s 再省一半剩余部分，相对 30s 边际收益已很小而边缘误差翻倍，故推荐 **30s**。

### D5 后台登录 Argon2id 并发上限与过载返回码（方向 4）
- **选项 A（推荐）**：`SettingsService` 内建 `tokio::sync::Semaphore` **4 个 permit**（move 进 `spawn_blocking` 闭包保证 permit 在阻塞哈希跑完前绝不释放），获取 permit 用 **300ms 有界超时**；超时后返回 **HTTP 429 `LOGIN_BUSY`**（“登录验证繁忙，请稍后重试”，已核实 `AppError::too_many_requests(code, message)` 存在于 `domain/src/product/error.rs:76-78`）。理论 Argon2id（m≈19MiB, t=2, p=1）并发内存峰值上限约 **4 × 19MiB ≈ 76MiB**；按实测单次 Argon2 CPU 约 80ms（由 VU20 25.3 次/s 时 API CPU 2.2 核粗估单次 ≈ 87ms CPU）估算，4 permit 理论吞吐上限约 **45 次/s**，高于当前实测峰值 25.3 次/s 约 1.8 倍，正常压测不触发 429。
- **选项 B（更保守省内存）**：`Semaphore` **2 个 permit**，排队超时 500ms 返回 **HTTP 429 `LOGIN_BUSY`**（内存峰值约 38MiB，理论哈希吞吐约 22~25 次/s，接近当前实测峰值，VU20 集中登录时偶发触发 429 的概率高于 A）。适合希望给 4 核宿主机上的 PG 留出更多 CPU 余量、允许登录端过载时明确限流的场景。
- **选项 C**：不设 `Semaphore`，只用裸 `spawn_blocking` 跑 Argon2（每次排队无限等）。
  - **明确不推荐**：Tokio `spawn_blocking` 默认上限高达数百线程，突发大量登录/撞库流量会同时启动几十上百个 Argon2id（每个 19MiB 内存）→ **瞬间数 GB 内存导致 OOM**，且多核 100% 打满拖垮同进程 Tokio worker；即便排队无限等也违反“不依赖无限资源、有过载保护”的约束。若选 B 的变体不想新增 429 响应码，可把过载状态码改成 **503 `LOGIN_BUSY`**，但 429 语义更贴切且 `AppError::too_many_requests` 现成可用。
- **现有登录限流现状（补充说明）**：代码里已有的是**按账号的失败次数锁定**（`MAX_LOGIN_FAILURES = 5`、`LOCK_MINUTES = 15` 分钟，`domain/src/settings.rs:12-13`）与 `login` 内 `phone_hash` 查询，**没有按 IP 或全局限流器**；本次并发 `Semaphore` 是进程内资源保护闸门，不替代账号锁定策略，也不改变 `MAX_LOGIN_FAILURES` 计数规则。哈希移出事务后多实例各自 4 permit，单实例行为完全可控。

### D6 下单限购锁与库存锁快速路径的上线范围（方向 5，高风险区）
- **选项 A（推荐分两步，先 1 后 2）**：核心只做**改动 1（下单只对 `purchase_limit > 0` 商品加锁 + 批量 `occupied_purchase_qty_map` 带 `oi.spu_id = ANY($2)`）**，同步改唯一外部调用方 `cart/service.rs:227` 传购物车全部非 NULL 商品 id；**改动 2（fresh `order_no` 库存锁快速路径跳过 advisory lock 与首次 replay）放到第二批**，先在隔离环境通过防超卖/幂等/高并发压测后单独上线。购物车加购/改量完全不动，合并可选小项不动。
  - 细分 A1（若只批准极小步）：只做改动 1 中“下单 `limited_product_ids` 过滤”而不改 `_map` 签名——这样甚至不用动 `cart/service.rs`，但省不掉 `occupied` 循环查询。不推荐停在 A1，改动 1 完整版只多改 2 个函数且等价性证明完备。
- **选项 B（一次上核心 1 + 改动 2）**：改动 1 与改动 2（`lock_fresh_order_stock_on` / `lock_stock_on_inner(..., assume_fresh_key)`）一起上，附带小项（`order_item` `push_values` 合并、`removed == 0` 跳过 UPDATE）也一起上。
  - 收益最大（SQL 往返砍得最多，直接缩短热点 SKU 库存行锁持有临界区），但一次性同时改了限购与库存幂等两块交易核心逻辑，需要更强的并发测试证据。若选 B，建议**把附带小项拆成紧随其后的独立 commit**，方便二分回滚定位。
- **选项 C（最保守）**：只做 `order_item` 批量 INSERT 合并与 `removed == 0` 跳过 UPDATE 两个零锁语义变化的附带小项，限购锁和 `lock_stock_on` 完全不动。
- **推荐理由（选项 A）**：改动 1 不触碰库存扣减原子性和 `create_key` 幂等锁，风险中低，可先独立拿压测证据；改动 2 虽然跳过两条 SQL 推理严密，但绕过了库存层通用幂等保护，值得单独一批做更强的并发回归与防超卖对账验证（不在同一批把两个风险源叠加，便于快速定位与回滚）。
- **业务口径红线**：无论选 A 还是 B，都**不改** `occupied_purchase_qty` 的状态过滤与 `pending_pay` 时间口径（见 D16），**不动** `create_key` 咨询锁和事务内幂等复查，**不动**库存条件 `UPDATE ... WHERE on_hand - locked >= $2` 原子防超卖 SQL。

### D7 素材选择器瘦身路线与 `thumbnail_url` 测算确认（方向 6）
- **选项 A（推荐分两步）**：
  1. 立即执行零代码动作（方案 A）：压测脚本与裸调方显式传 `size=10`，压测带上 `Accept-Encoding: gzip`（并由负责人确认 Caddy 对 `application/json` 的 gzip/zstd 压缩已开启），区分“压缩后公网出口字节”和“解压后 JSON 字节”两种口径复测 picker。
  2. 若复测仍受公网带宽限制，或希望降低 JSON 编解码与解析开销，上**方案 C**：后端加可选 `compact=true`（默认不传时响应逐字节不变，`items` 11/12 键、`selected` 保持原 6/7 键），前端 `AssetPickerDialog.vue` 两处 `assetApi.picker` 调用同步传 `compact: true`。
- **选项 B（纯后端不改前端）**：只上后端方案 C 的 `compact` 可选参数，前端暂不改（后端先可供压测对比验证 `compact=true` 的字节与 QPS 收益，默认线上行为零变化，之后前端随时一行参数启用）。
- **选项 C（不推荐）**：直接改默认 `size`（24→10）或直接默认精简 `PickerItem` 字段（方案 B）——对未传参调用方有可观察的契约变化。
- **关于 `thumbnail_url` 开关的明确测算结论（负责人决策参考）**：
  - 当前 `thumbnail_url` 本身就是默认关闭（`None` 不序列化）的可选直链字段，开启条件是 `thumbnail_enabled` + 直链策略 + 无 `x-oss-process` + 尺寸/字节合规。
  - 开启后每条命中记录的 `thumbnail_url` = 完整 `url`（102 B）+ `?x-oss-process=...`（93 B），即**把 URL 又完整复制了一遍**，在统一 fixture 下单条 JSON 净增精确为 **214 B**（通用公式 `len(url) + 112` B，webp 关时 `len(url) + 90` B），且 `items` 和 `selected` 里都会各加一次！因此 `size=10, sel=5` 时仅这一个字段就让响应增加 **3,210 B（+44% ~ +55%）**。
  - 若负责人核心目标是省公网带宽，**在开启 `thumbnail_url` 的情况下，压缩传输（`Accept-Encoding`）和 `compact` 字段精简比纠结要不要 `thumbnail_url` 更有效**（因 URL 高度重复，gzip 对重复 `thumbnail_url` 的压缩率极高）；若允许前端自己拼 OSS 处理参数（`url + '?x-oss-process=...'`）而不传 `thumbnail_url`，前端只需一处拼接逻辑就能让后端在 compact 下保持 `thumb OFF` 的 3,311 B 而不丢缩略图能力——**这属于前后端契约小调整，需前端确认后另行决定是否做，不放进本批默认方案**。

### D8 价格排序 `price_asc` / `price_desc` 本期取舍（方向 7）
- **选项 A（推荐）**：本期做**方案 A（同库 SQL 等价可售最低价排序 + 窄 CTE 分页取 id + 本页回表）**，配套 `(product_id, price_cents)` 部分索引（`20261229120500`），保留 `price_asc/price_desc` 现有三级排序语义（`COALESCE(有库存SKU最低价, price_min_cents)` NULLS LAST、`published_at DESC NULLS LAST`、`id DESC`）**完全不变**，同时接受一个极窄的故障边界变化：库存子查询发生 DB 错误时由“降级按 `price_min_cents` 返回 200”变为“SQL 失败返回 500”。
- **选项 B（同样做 SQL 排序，但要求 100% 保留原故障降级 200 行为）**：在 `list_products_mp` 的 price 分支先单独执行一次本库库存探测（例如对当前候选 SKU 或一次轻量 `inventory_balance` 探测查询）——更干净的做法是**把方案 A 的第 1 步 SQL 包在 `SAVEPOINT` 子事务里执行（需开显式事务，稍增复杂度），或者先跑一条轻量 `available_stock_on` 健康探测，若失败则直接 fallback 回原 Rust 分支**。若选 B，实施时把 SQL 第 1 步出错捕获改为“回退执行原 Rust 排序代码”（注意若连接本身已坏 fallback 也会失败，仅对语句级错误有效）——会多保留约 60 行原 Rust 代码作为 fallback。收益略增复杂度，适合对故障期可用性有强诉求的团队。
- **选项 C**：本期不改代码（维持现状约 25 QPS、P95 2.5s 和全量 `detail_html` 搬运），留到后续窗口；**不做**方案 B（商品级可售最低价冗余字段）——除非未来在售 SKU 规模大到 SQL 聚合都扛不住且已评估库存变动回写 `product` 的写放大与锁竞争，再单独立项冗余字段方案。
- **推荐 A 的理由**：正常业务排序 100% 不变、无需冗余字段、改动集中在一个纯读函数内、收益确定（消除全表富文本传输与全量 SKU 内存排序）。DB 正常时库存查询不会报错，500 边界只在 DB 已故障时出现，且此时返回按可能失效库存算出的“伪可售低价”排序反而会误导买家，直接报错更诚实。若负责人极其在意任何分支行为一致，选 B 也可以。

### D9 后台 `role_id` 权限缓存是否本期做（方向 8 上半部分）
- **选项 A（推荐）**：**本期不做**权限缓存。`load_role_permissions` 非超管走 `(role_id, permission_id)` 主键前缀几十行小查询，超管 0 SQL，没有慢查询证据；保持现状权限实时生效、代码零复杂度。
- **选项 B**：做 `(role_id, is_super)` 进程内缓存（超管不进缓存、key 仍保留 `is_super` 维度），TTL **10~15 秒**，容量硬上限 256 条（<1MB），配全局 `epoch` 防在途旧值回填，`save_role_permissions` **commit 成功后**递增 epoch 并清空缓存。
  - 一致性影响：单实例下改权限几乎立即生效；未来多实例部署时，未改权限的其它实例在主动失效覆盖不到时最多有 **10~15 秒**权限延迟窗口（撤销权限最多晚 15 秒生效，存在短暂越权窗口，需要安全上认可）。登出、禁用账号、改密、`role_id` 变更因不缓存 session 查询仍然**即时生效**。
- **选项 C**：做更短 TTL（如 **3~5 秒**）进程内缓存且只在 commit 后本实例立即失效，尽量压低多实例不一致窗口，但缓存命中率在 >5s 间隔的后台操作下会明显下降，不如 B 或 A。
- **推荐 A 的理由**：把有限的开发、测试与独立复核精力集中在已实测的 P0/P1 慢查询与连接占用黑洞上；权限缓存省的是主键点查几毫秒，引入的却是鉴权安全语义变化，ROI 极低。

### D10 数据分析 single-flight 合并范围与 Redis 缓存范围（方向 8 下半部分）
- **选项 A（推荐）**：**Redis 缓存范围保持现状不变**（仅含今天 `includes_today`/`includes_now` 的区间写 Redis，TTL 仍为 300s，纯历史区间仍不读写 Redis，保证纯历史数据每次能反映最新补单/重算）；**进程内 single-flight 对 `cache_key` 为 `Some` 的路径默认启用**（含今天缓存未命中时的并发回源合并，对缓存雪崩和超时降级风暴最有效）。纯历史区间（`cache_key = None`）暂不加 single-flight，保持行为最保守。
- **选项 B（推荐的加强版，若担心纯历史并发回源也重）**：Redis 缓存范围仍保持现状不变，但**进程内 single-flight 对含今天和纯历史区间的同 key 并发请求都合并**（注意 key 需额外带上 `endpoint` 前缀或保证不同端点的 map 分开——我们按 4 张端点独立 map 实现，同端点内 key 已含所有查询参数与 `scope`，不会跨端点串）。
  - 影响：纯历史区间只有在“**完全同一瞬间（在途窗口内）**、参数与 scope 完全相同的多个并发请求”之间共享一次计算，结果不落内存、不进 Redis，前一个请求完成后再来的新请求照常重新查库 → **不改变纯历史区间获取最新数据的能力**，只削掉瞬时并发重复查询。收益比 A 更大，语义变化极小。
- **选项 C**：把纯历史区间也纳入 Redis 300s 缓存（去掉 `if includes_today` 限制）。
  - **不推荐默认做**：会改变纯历史区间当前的时效行为——例如后台刚对历史订单做了退款状态修正或重算补录后，纯历史报表在 300 秒内可能仍显示 Redis 旧数字，运营对账容易困惑。若产品确认纯历史允许 5 分钟延迟，才可选 C。
- **推荐**：若负责人认可“在途合并本身不改变口径”，**B 最优**；若想最保守，**A 已能解决实测的缓存冷启动并发击穿大头**（基线里冷查询 480~711ms 主要发生在含今天的缓存 TTL 到期/未覆盖范围上）。两者都会同时做 `first_paid` SQL 等价优化和 `idx_orders_user_paid` 索引（这项是纯 SQL 等价优化，建议无论选 A/B/C 都包含）。

### D11 非事务 `CONCURRENTLY` 迁移执行、旧索引清理与 `migrations/README.md` 漏登处理（工程规范）
- **选项 A（推荐）**：所有新建索引迁移遵循铁律：`.up.sql` 与 `.down.sql` **均以 `-- no-transaction` 作为文件第 1 字节开始（前面不能有空行或 BOM）**，且**每个 `.sql` 文件只写 1 条 `CREATE INDEX CONCURRENTLY` / `DROP INDEX CONCURRENTLY` DDL**（原因：sqlx 0.8.6 源码 `sqlx-core/src/migrate/source.rs:127` 按文件头识别 `no_tx`；`sqlx-postgres/src/migrate.rs:214-225,275-298` 非事务直接 `conn.execute(&str)` 走 PG simple query，而 PG 会把同一个 Query 消息里的多条语句包进隐式事务块，写两条 `CONCURRENTLY` 必报 `cannot run inside a transaction block`）。**首批所有迁移只建新索引、不删任何旧索引**（回滚 down 只 `DROP INDEX CONCURRENTLY IF EXISTS <新索引>`，业务代码回滚与 DB 回滚完全对称干净）。非事务迁移失败后的处置手册：先查 `SELECT indexrelid::regclass, indisvalid FROM pg_index WHERE NOT indisvalid;`，若残留 `indisvalid=false` 的半成品索引，先用迁移账号手动执行 `DROP INDEX CONCURRENTLY IF EXISTS <失败索引名>;`（不要在仓库改已失败的迁移文件内容或 checksum），再让负责人重新执行 `migrate`（因为 `_sqlx_migrations` 记录尚未插入）。
  - 关于 `migrations/README.md`：已核实现有最大版本是 `20261229100000_growth_level_recalc`，目录实际 19 个 up 文件但 README 表格只列了 12 个，**漏登了 7 个历史版本**（`20261225190000, 20261225220000, 20261226230000, 20261227200000, 20261227210000, 20261228120000, 20261228180000`）。在第一批新增迁移时**顺便把漏登的 7 行按各自实际功能补登进 README 表格**（只补表格行、不改动任何已合入的 SQL 文件，不影响 `_sqlx_migrations` checksum 校验），并登记本次新迁移。
- **选项 B**：非事务并发建索引时允许在同一 `.sql` 文件写多条 `CONCURRENTLY`（假设 sqlx 会逐句拆开发送）——**技术上错误，明确不可选**（上面源码已证明走 simple query 单条 Query 消息会被 PG 包进隐式事务块报错）。
- **选项 C（备选节奏）**：首批只建不删同上；上线稳定观察 ≥1~2 周后，另开**单独的索引清理迁移批次**，用 `pg_stat_user_indexes` 与 EXPLAIN 确认旧索引（如方向 2A 的 `idx_log_created(created_at DESC)` 在 `(created_at DESC, id DESC)` 面前已完全被覆盖）不再被使用或确实冗余后，再用独立 `CONCURRENTLY` 单语句迁移删除旧索引（up `DROP INDEX CONCURRENTLY IF EXISTS idx_log_created;`、down `CREATE INDEX CONCURRENTLY idx_log_created ON operation_log (created_at DESC);`）。删除旧索引与上线代码不在同一批，保证随时能无锁回滚代码。
- **不推荐的替代做法**：在非高峰直接跑普通事务内 `CREATE INDEX`（不带 `CONCURRENTLY`）以换取 sqlx 事务原子性——虽然失败会自动回滚不留脏索引，但 `CREATE INDEX` 会持有 `SHARE` 锁**阻塞 `orders`、`operation_log`、`inventory_ledger` 表的写操作**直到全索引建完，在 2 核 PG 与大表上会直接卡住下单和支付回调写日志，因此不推荐在运行库用普通非并发 `CREATE INDEX` 替代（小表如 `sku` 若行数极少且负责人在维护窗口确认可锁写除外，可单独拍板）。

### D12 后台用户列表（9A）手机号前缀搜索与 `keyword` SQL 下推的取舍
- **选项 A（推荐）**：9A 按“零语义风险”版本做——`status/level/tag` 三个精确条件下推 SQL；无手机号前缀（`keyword` 空或 `phone_search=false`）走真 SQL `COUNT + LIMIT/OFFSET`；带 `keyword` 时保留 Rust 原匹配逻辑与精确 `total`，只做 OR 短路（`user_no`/`nickname` 命中后不再调 `decrypt_phone`）以及 SQL `tag` 过滤下推缩小候选集。**不引入手机号盲索引、不改手机号搜索契约**。
- **选项 B**：在选项 A 基础上，对非手机号搜索的 `keyword`（非纯数字或 <3 位数字）也下推 SQL 到 `COUNT` 与 `LIMIT/OFFSET`（用 `lower(u.user_no) = lower($kw) OR position(lower($kw) IN lower(u.nickname)) > 0`，不用 `LIKE` 避免 `%_` 通配）。
  - 收益：昵称/编号搜索也从“拉候选全量内存过滤”变成 SQL 精确分页，数据库传输进一步减少。
  - 风险：PostgreSQL 的 `lower()` 依赖数据库 locale/collation，Rust 的 `str::to_lowercase()` 遵循 Unicode 默认大小写折叠，在极少数特殊字符（例如土耳其语 `İ` 展开为 `i` + 组合点）上结果字符串可能不完全一致；且 PG `eq_ignore_ascii_case` 与 `lower(u.user_no)=lower($kw)` 的差异仅限非 ASCII 字符（`user_no` 若为系统生成的 ASCII 编号则完全等价）。若接受“`user_no`/`nickname` 常规中英文数字场景完全一致、极端非 ASCII 大小写字符存在理论边界差异”，可选 B；否则保持 A。
- **选项 C**：手机号前缀搜索也必须彻底消灭全量候选扫描 → 单独立项设计**手机号盲索引/前缀令牌表**（对手机号前 3/4 位等前缀存带密钥的 HMAC 令牌并建索引，查询时用索引匹配候选再解密核验，保留精确 `total`），或产品改为“手机号搜索必须输入完整手机号精确查询”（后者改搜索交互契约，需产品确认）。
  - 说明：盲索引 C 涉及密钥派生、存储敏感令牌的安全评审和回填迁移，工作量与安全责任明显超出本次性能优化范畴，建议另立需求单独立项，**不夹带在本批**。

### D13 后台标签列表 `stats` 全局汇总缓存是否接受滞后及 TTL（9B）
- **选项 A（推荐）**：`admin_list_tags` 的 `stats`（`total/enabled/auto/manual/covered_users` 5 个全局汇总数字）加进程内单槽缓存，TTL **30 秒**（带双重检查防击穿，回源失败不缓存）。`items` 列表、`total`（筛选后的分页总条数）、`page`、`page_size` 保持实时不变。
- **选项 B**：同样加单槽缓存，但 TTL 取 **15 秒**（延迟更短，回源频率翻倍——不过把原来每次请求都跑变成 15 秒一次已能省掉绝大部分查询）或 **60 秒**（最省 DB，延迟最长 60 秒）。负责人按业务对顶部卡片数字新鲜度的直觉选择，默认 **30s** 折中。
- **选项 C**：不接受任何汇总数字滞后 → **9B 本期不做**（保留每次请求实时 `COUNT(DISTINCT m.user_id)`）。注意不能改用 `SUM(user_tag.member_count)` 来“优化”成实时又不慢，因为跨标签用户去重口径不同，结果会虚高，那是错误数据。
- **推荐理由**：9B 是可选补充项，只有业务确认顶部卡片允许 ≤30s 延迟才值得上；若标签页 QPS 在整体 305 混合负载里占比很小，即使不做对全局影响也有限，可作为授权可选项排在最后。

### D14 分析用 `RedisCache` 客户端是否改为有界长连接复用（方向 8 配套可选）
- **选项 A（推荐放第二批独立小步做）**：给 `crates/infra/src/cache.rs` 的 `RedisCache` 做**固定上限（如 4 条）TCP 长连接池**（`AtomicUsize` 轮询 + 每条连接独立 `tokio::sync::Mutex<Option<TcpStream>>`，出错重连并重试 1 次；连接建立时一次性完成 `AUTH`/`SELECT` 初始化）。固定最多占 4 个进程 FD（相对 `LimitNOFILESoft=1024` 微不足道），消除每次 GET/SET 新建 TCP + AUTH + SELECT 的 1~3 次额外内网 RTT 和大量 `TIME_WAIT`。
- **选项 B**：本期不改 `cache.rs`（只做方向 8 的 single-flight 与 SQL 优化），先把连接复用留到后续。
  - 理由：改动底层自实现 RESP 客户端的连接生命周期涉及断线、半包读、超时后连接残留脏数据（必须在超时/读错误后丢弃该连接并重连，绝不能在残留未读响应的旧 socket 上下一条命令）等细节，需要专门的压力与故障注入测试验证，不适合与 single-flight 混在同一 commit 里一把梭。若选 A，也强烈建议作为**独立 commit 单独灰度上线**。
- **选项 C（轻量折中）**：不做池，只维持**单条持久 TCP 连接 + `tokio::sync::Mutex` 串行化**复用（同样遇错即丢弃重连、一条连接最多占 1 个 FD）。实现最简单，缓存内网 RTT 在 0.2~1ms 时串行处理 100+ QPS 仅占连接 ~10% 时间完全够用，但突发并发 GET 大 value 时会排队；因此更推荐 A 的 4 条连接小池。

### D15 是否顺带修复 `list_products_admin` 分类名查询绑错参数 bug（9C 发现的正确性问题）
- **选项 A（推荐）**：**单独建一个 bugfix commit**（与 9C 窄列性能 commit 分开）修复 `product/catalog.rs:1398-1399` 把 `WHERE id = ANY($1)` 的绑定从 `&product_ids` 改成去重非空的 `&category_ids`，在发布说明中明确告知前端“后台商品列表 `category_name` 从原先的 null/错值恢复为正确分类名”，回归验证后上线。
- **选项 B**：本批性能优化里**完全只上窄列性能优化（行为 0 变化）**，分类名 bug 登记到缺陷列表由负责人另排期修复（不在性能 PR 里夹带任何可观察字段值变化）。这也是非常干净的做法，若负责人当前批次只允许“纯性能无契约变化”，直接选 B。
- **选项 C**：暂不修复，继续忍受 `category_name` 错误/为 null。不推荐，因为修复代码只需改几行，风险极低。
- **推荐理由**：代码上 A 与 B 的改动本身都很小，核心差别只在“是否允许本批 `category_name` 字段值发生变化”。选 A（单独 commit 单独说明）最清爽，既修了真实 bug 又不混淆性能收益归因；若本批发布纪律严格禁任何行为差异，选 B 同样妥当。

### D16 下单占用量 `occupied_purchase_qty` 对 `pending_pay` 未取消订单的支付窗口口径（方向 5 顺带发现的口径疑点）
- **代码事实**：`cart/limit.rs` 注释写的是“支付窗口内预占”类语义，但单条 `occupied_purchase_qty` 与批量 `occupied_purchase_qty_map` 的 SQL 实际只过滤 `o.status IN ('pending_pay', 'paid', 'shipped', 'completed')`，**没有判断订单支付截止时间是否已过**（若存在已超时但尚未被定时取消任务改成 `cancelled` 的 `pending_pay` 订单，它仍会被计入已占用限购数量，直到状态被改为取消）。单条与批量两版在这点上**完全一致**，本次性能优化保持了这个现状。
- **选项 A（推荐）**：**本期纯性能优化不改这个业务口径**（下单与购物车展示、批量 `_map` 和单条版继续 100% 使用同一状态过滤条件），只在报告里向负责人如实提示该口径与注释的差异。
- **选项 B**：另开需求单由产品确认“超过支付窗口但未取消的 `pending_pay` 是否应立即释放限购额度”，确认后统一修改单条版与批量版（需同步加支付截止时间条件或关联支付窗口字段），并做并发限购回归。
  - 注意：这属于**业务限购规则变更**（会直接改变用户在某时刻能买几件的结果），绝不能混进“100% 等价的性能优化”里静默上线。故推荐 **A**。

---

## 四、建议实施批次与前后压测对比方案

### 4.0 批次划分总原则
- 按题目要求，**第一批打包“低风险、高确定性、默认契约零变化、无状态机/锁序改动”的改动**；其余涉及排序展示细微差异、统计数字时效缓存、登录/下单锁边界与状态机、进程内并发回源合并、前端联调的改动**放第二批**，并在第二批内部按模块拆成独立小批逐个上线（不要一把梭全上，便于出现问题时用指标二分定位与快速回滚）。
- 所有 DDL 迁移与代码部署分离：迁移由负责人用迁移账号（`MIGRATION_DATABASE_URL`，与运行账号隔离）在非高峰窗口执行 `cargo run --bin migrate`（`CONCURRENTLY` 建索引不阻塞业务写入，但避免在每秒上百单写洪峰同时跑多个并发索引构建）；首批**只建不删旧索引**，保证代码回滚旧版本后旧 SQL 计划完全不受损。
- 压测前提红线（遵循团队规范与题目约束）：
  - 压测只在**负责人明确批准的隔离/预发环境**或**负责人批准的时间窗口与压测配比**下执行，事先确定并发、吞吐、P95/P99、错误率与**停止条件**（建议停止条件：错误率 > 0.5% 持续 1 分钟、PG 连接池等待超时开始报错、API RSS 异常增长 >20%、或任何业务对账/超卖校验失败时立即停止）。
  - `DATABASE_MAX_CONNECTIONS = 32` **固定不改**。宿主机 systemd `LimitNOFILESoft = 1024` 属运维配置不在代码方案内处理；本方案所有代码改动都不依赖增加 FD（方向 5 减少 SQL 往返、方向 3 减少会话 SQL 反而减少瞬时连接与 socket 压力；若选 D14 Redis 长连接复用也只用固定 4 条 FD）。做 300 单/s 以上冲击前请运维先评估 FD 限制，否则压测会再次撞上 `Too many open files`（这是 OS/运维层瓶颈，不能误判成代码优化无效或代码新 bug）；建议压测中同步采集进程 `/proc/<pid>/fd` 数量与 `ss -s`/TIME_WAIT 指标。
  - 对比纪律：同一份脱敏/构造数据快照、同样的 VU、同样的持续时间、同样的接口参数与分页页码（例如固定第 1 页与第 50 页分开测）、同样的 Caddy/客户端压缩设置，优化前后各跑至少 2 次取稳态中位数；区分**目标值**与**实测值**，下表列出的“基线数值”均为你已提供的实测基线，优化后的预期只做方向性判断，具体数字以复测为准、不虚报。
  - 上线前工程门禁（在负责人批准的环境由实施人执行，本次调研未运行）：`cargo fmt --all -- --check`、`cargo clippy`（静态检查）、单元测试与集成测试（隔离 PG），并由质量负责人做独立关键路径、权限与数据一致性复核（不自验放行）。

### 4.1 第一批：低风险高确定性（默认接口契约与数值时效 0 变化）

**打包范围（均需负责人批准本批派工后实施）**：
1. **方向 1 订单列表去 N+1 与索引**（前台 `mp_list_orders` + 后台 `admin_list_orders`）：4 个子查询改为 `= ANY($1)` 批量查询 + 内存分组（`order_address`/`shipment` 靠 PK/UNIQUE 每单至多 1 行，放 `HashMap`；`after_sale` 用 `SELECT DISTINCT order_id` 放 `HashSet`；`order_item` 批量按 `order_id ASC, id ASC` 排序保证组内与原 `ORDER BY id ASC` 完全一致）；admin 的 `user` 摘要按去重 `user_id` 批量查；抽纯函数组装 `OrderListItem`（21 个恒定键 + 5 个 `skip` 键字段集合与 `OrderItemBrief`/`item_count`/`total_qty`/`has_after_sale` 规则一字不动）；C 端 `status` 与后台过滤改 QueryBuilder 按需拼接、后台无地址条件时省掉 `LEFT JOIN order_address`；执行迁移 `20261229120000_perf_orders_user_id_index` 建 `idx_orders_user_id_desc(user_id, id DESC)`（**保留 `idx_orders_user_status` 不删**）。
2. **方向 2A 选项 A 操作日志治理（COUNT 保持实时）**：`list_logs` 使用 13 字段 `LogListRow`（不再 SELECT `before_json, after_json, request_id, user_agent`，详情接口 `get_log` 完全不改）；QueryBuilder 按需拼 `actor_id`（`AND actor_id =`）、`actor_like`（`AND (actor_name ILIKE ... ESCAPE '\' OR actor_role ILIKE ... ESCAPE '\' )` 注意外层括号）、`module`、`action`、`result_filter`、时间条件，去掉重复的 `created_at >= cutoff`（`retention_notice` 计算逻辑原样保留）；执行迁移 `20261229120100_perf_log_created_id_index` 建 `idx_log_created_id(created_at DESC, id DESC)`（**保留 `idx_log_created` 不删、不执行 `20261230120000` 删旧索引稿**）。
3. **方向 3 会话 `last_seen_at` 写放大节流（间隔按 D4，推荐 30s）**：后台 `authenticate_session` 用已查出的 `row.last_seen_at` 在内存先比较 `now - last_seen_at`，达到阈值才执行带条件的 `UPDATE admin_session SET last_seen_at = $2 WHERE id = $1 AND last_seen_at <= $2 - interval 'X seconds'`；前台 `user/service.rs` `authenticate_session` 的 SELECT 补查 `s.last_seen_at` 后做同样内存预检与条件 UPDATE。不做会话鉴权进程内缓存。
4. **`list_balances` 的 COUNT 按需 JOIN（方向 2B 中零契约变化的那一半）**：把 `push_balance_filters` 拆为 `push_balance_from` / `push_balance_where`，COUNT 在不涉及 `category`/`stock_status` 等特定表字段时不 JOIN 多余表（严格遵守 2B 给出的列引用→JOIN 依赖规则，保证所有 WHERE 引用的表别名都已 JOIN 且 bind 数量顺序匹配）；**暂不改流水排序、暂不加 `summary` 或 COUNT 缓存**（它们有时效/展示取舍，留给第二批按 D1/D3 决定）。

> 第一批不包含：方向 4 登录、方向 5 下单、方向 6 picker、方向 7 价格排序、方向 8 权限/分析、方向 9 所有可选方向、任何旧索引删除。`migrations/README.md` 漏登 7 个历史版本的表格补登（D11）属于纯文档登记，可在第一批迁移同批处理。

**第一批上线后建议的前后压测对比接口与观测项**：

| 压测接口（已核准真实路由） | VU / 场景配比建议 | 必测请求参数组合（优化前后完全一致） | 基线参考（你提供的实测值） | 重点对比指标与预期方向 |
|---|---|---|---|---|
| 30 分钟只读混合 soak（70% 前台读 + 30% 后台读，固定混合脚本） | 50 VU，30 分钟 | 与基线脚本同一 URL 配比、同一分页参数 | 稳态约 305 QPS；PG 池 32/32 占满；PG 容器 CPU 125–166%；整机 CPU 84–86%；API CPU ~53%；RSS 恒定 137.9 MB | **主看池占用**：PG 池 active 均值与 32/32 满载时间占比是否显著下降；PG 容器 CPU%、整机 CPU% 是否回落；稳态 QPS 是否上升；API RSS 是否依然恒定（无泄漏）；进程 FD 数是否平稳 |
| `GET /mp/orders` | VU20 与 VU60 各跑 | ① 不传 `status` 默认全部 Tab（最能体现 `idx_orders_user_id_desc`）；② `status=paid`（或线上真实状态值） | VU60 约 94.5 QPS / P95 746ms / PG ~1.76 核 / 响应带宽 11.36 Mbps | QPS、P50/P95/P99；PG CPU；PG→API 往返与 SQL 条数（本地/隔离环境开语句日志计数验证 service 内 **82 → 6** 条）；响应 JSON 逐字段一致性抽对（保证 `OrderListItem` 字节/字段不变） |
| `GET /admin/orders` | VU40 | ① 默认无过滤；② 带 `status`；③ 带订单号/关键词过滤；④ 带地址相关过滤（验证保留 `LEFT JOIN order_address` 分支） | VU40 约 78 QPS | QPS、P95、PG CPU 与池 active 数；隔离环境语句计数验证 service 内 **102 → 7** 条（无过滤时少 JOIN `order_address`） |
| `GET /admin/settings/logs` | VU20 与 VU60 | ① 默认（不传过滤条件，看默认时间窗口）；② 仅 `module`；③ 仅 `actor_id`；④ 仅 `actor_like`；⑤ 仅 `result`（参数名以现有 `LogQuery` 定义为准）；⑥ 组合过滤 + 第 1 页/第 50 页深翻页 | VU20：21.6 QPS / P95 1622ms；VU60：16.9 QPS / P95 4232ms；PG 活跃连接峰值 ~33；API CPU ~5% | **QPS 与 P95 长尾、PG 活跃连接峰值、PG CPU**；抽样同一请求在新旧版本只读快照下对比 13 个响应字段完全一致；`retention_notice` 文案一致；确认详情 `GET /admin/settings/logs/{id}` 仍能正常返回 `before_json/after_json` 详情 |
| `GET /admin/inventory/balances` | VU60（及 VU20） | ① 无过滤默认首页；② `keyword` 过滤；③ `category_id` 过滤；④ `stock_status=in_stock` / `low_stock` | VU60 约 110 QPS / P95 614ms / PG CPU 157–184% | QPS、P95、PG CPU；执行前后只读 EXPLAIN（见第五节 SQL-04）确认默认无过滤 COUNT 不再 JOIN `product`/`category` 多余表（分页行字段 `spu_code/category_name` 仍完整） |
| 会话写放大专项观测（嵌入上述任一 soak 中顺带采集） | 复用上面 soak | 无需额外流量 | 每请求 1 次 `admin_session` / `user_session` UPDATE | 用第五节 SQL-00 的只读统计查询在 soak 前后各采一次 `pg_stat_user_tables` 的 `n_tup_upd` 差值：对比 30 分钟 UPDATE 总行数应下降 **约 95% 以上**（推荐 X=30s 时），WAL/数据库写入量与池 checkout 次数同步下降 |

### 4.2 第二批：涉及取舍拍板、锁边界、统计回源合并或前后端联调的改动

建议按下面 7 个**独立小包**逐个拍板、逐个上线、逐个压测（每个小包可独立回滚代码而不动其它包）：

| 子批次 | 包含内容与前置决策 | 前后压测对比接口、场景与基线参考 | 除 QPS/P95 外必须同步验证的业务/正确性指标 |
|---|---|---|---|
| **2-1 库存流水与汇总缓存**（可紧随第一批之后先上） | 方向 2B `list_ledger` 排序/索引（按 **D1** 选 A 则执行 `20261229120200` 建 `idx_inventory_ledger_created_id` 并改 `ORDER BY l.created_at DESC, l.id DESC`；选 B 不改排序，按 EXPLAIN 决定是否建 `20261229120400` 的 `(biz_type, id DESC)`）+ `summary` / COUNT 缓存（按 **D3**，推荐 `summary` 单槽 10s、流水 COUNT 先实时）。首批仍不删 `idx_ledger_sku_created` 与 `idx_ledger_created` | `GET /admin/inventory/ledger`：VU20（基线 **59 QPS 就把 PG 打到 203.5% CPU**）与 VU60（基线 **62.4 QPS / P95 1168ms**）；场景：① 默认无筛选首页与深翻页；② `sku_id` 过滤；③ `biz_type` 过滤；④ `doc_no` 关键词过滤；⑤ `from/to` 窄时间窗。同时复测 `GET /admin/inventory/balances`（叠加 summary 缓存后看 VU60 能否显著超过基线 110 QPS、PG CPU 是否从 157–184% 大降） | 核对 `retention_notice`（`from < cutoff \|\| to < cutoff` 时文案 `"仅保留近 2 年"`）原样保留；若选 D1-A 抽对同微秒记录顺序不变、`total` 不变；若选 D3 缓存确认 `summary`（或流水 `total/has_more`）滞后不超过 10s 且 10s 后自动恢复真实值；对拍分页行字段零变化 |
| **2-2 后台密码登录三阶段改造**（独立小包） | 方向 4：`login` 改为事务外普通 SELECT → `spawn_blocking` + `Semaphore`（按 **D5**，推荐 4 permit + 300ms 超时 429 `LOGIN_BUSY`）→ 短事务 `SELECT ... FOR UPDATE` 复核最新状态/密码哈希/锁定后更新计数写 session；保留 `uk_admin_phone_hash` 点查，无迁移 | `POST /admin/auth/login`：① 60 个不同账号分散请求，VU2 / VU5 / VU10 / VU20（对比基线 **7.0 / 14.9 / 20.6 / 25.3 次/s**，P95 **191 / 253 / 427 / 850ms**，基线 0 报错）以及新增 VU40 / VU60 过载组；② 在 50 VU 只读 soak 进行中叠加后台登录请求（检验是否还互相拖慢） | ① API CPU 与 RSS：确认 Argon2 期间 PG CPU 仍低、池连接不被哈希期占用，但 API 哈希并发受 4 permit 封顶（RSS 不随并发线性暴涨）；② 过载组观察 429 `LOGIN_BUSY` 比例与排队延迟是否符合预期；③ **隔离库并发安全对拍（自动化断言）**：同账号 20 并发输错密码 → `failed_count` 精确递增不丢计数（两请求同时读到 2 后仍写成 3,4,5 而非都写 3）、触发 `MAX_LOGIN_FAILURES=5` 后绝不再签发 token；哈希期间被管理员停用/改密/锁定 → 阶段 ③ 兜底拒绝登录；锁定到期并发正确密码 → `auth.unlock` 日志**只写一次**；锁定失败日志顺序仍为 `login_fail` 在 `lock` 前 |
| **2-3 下单限购与库存往返精简**（最高风险区，按 D6 拆 2~3 个独立步骤上） | 第一步只上**方向 5 改动 1**（下单只锁 `limit > 0` 商品 + 带 `oi.spu_id = ANY($2)` 的批量 `occupied_purchase_qty_map`，同步改 `cart/service.rs:227` 传购物车全部非 NULL 商品 id）；验证稳定后第二步单独上**改动 2**（`lock_fresh_order_stock_on` 跳过锁键 advisory 与首次 replay）；可选附带小项（`order_item` `push_values` 合并、`removed==0` 跳过 UPDATE）再独立 commit。按 **D6** 决定切分粒度 | 在隔离压测环境跑三类下单（`POST /mp/orders`）：① 纯下单分散 SKU（基线 **~139 单/s**）；② 50% 取消混合（基线 **净下单 ~106 单/s**）；③ 热点单一 SKU（基线 **~73–75 单/s**）。VU 建议覆盖 20 / 50 / 100，固定 run 时长；同时记录客户端+PG 事务耗时 | ① **超卖 = 0、限购超发 = 0**（压测后用只读 SQL 对账 `SUM(oi.qty - oi.refunded_qty)` 与限购上限、`inventory_balance.locked` 与有效未释放预占流水对账）；② `create_key` 幂等重放返回同一订单、不重复扣库存；③ 隔离环境语句计数验证基线 `K=1,P=1,L=0` 单请求 SQL 从 **37** 条按 D6 范围降到 **34**（仅改动 1+2）或 **33**（再叠加 `removed==0` 小项），多商品 `P` 大 `L` 小时验证省的锁 SQL 条数符合公式 `P - δ`；④ 监控 `pg_stat_activity` 的 `Lock` 等待与 `inventory_balance` 行锁等待时间是否下降；⑤ 购物车列表 `purchased_qty` 与 `remaining_purchasable` 对拍不变；⑥ 压测时监控 FD 不触发 `Too many open files`（运维层限制不混入代码层对比） |
| **2-4 数据分析防击穿与 `first_paid` 优化** | 方向 8：watch + RAII guard single-flight（按 **D10** 选合并范围，推荐对含今天和/或纯历史在途合并但 Redis 缓存范围不变）；`first_paid` LATERAL SQL 改写 + 迁移 `20261229120600` 建 `idx_orders_user_paid(user_id, paid_at) WHERE paid_at IS NOT NULL`（不删 `idx_orders_paid_at`/`idx_orders_paid_user`）；`stock_total_at` 请求内 memo。可选 **D14** Redis 连接复用**另开独立小步灰度** | `/admin/analytics/overview`、`/admin/analytics/goods`、`/admin/analytics/category`、`/admin/analytics/distributors`（可顺带 `/admin/analytics/users`）：① **热命中**：与基线 **108–114 QPS / P95 68–81ms** 对比；② **缓存过期冷启动瞬间并发冲击**：先等 TTL（或换新日期参数制造未命中 key），同一时刻用脚本齐发 20 / 50 个**完全相同参数**请求（含今天区间），对比基线无合并时的回源风暴与合并后的表现；③ **含今天但不同时间范围/筛选组合**并发；④ **纯历史 `includes_today=false` 区间**冷查询（基线单次 **480–711ms**，含约 150ms 公网 RTT，建议压测从服务器内网/VPC 或尽量靠近服务器的位置测以剔除 150ms 公网 RTT 噪声，把公网 RTT 单独标注） | ① 统计数值口径验证：在静态只读数据集上对拍新旧 `overview` 四个核心指标（活跃、复购、新客 GMV、老客 GMV 等 `first_paid` 相关值）**逐项完全相等**；② 冷启动并发时用只读监控（或测试环境慢查询/语句日志计数）验证同一 key 并发回源的 DB 计算查询并发度从 N 降为 **~1**；③ 验证降级时不写 Redis、不会永久卡住后续请求（leader 故障后 map 清空，后续请求正常回源）；④ **权限回归**：非超管不同角色/分类 scope 并发请求同一 URL 不串数据，越权 `category_id`/`scope` 仍 403；⑤ 若做 D14，监控 `RedisCache` 错误 warn 日志为 0 且 Redis `connected_clients` 稳定在个位数而非每秒数百新建 |
| **2-5 价格排序 `price_asc` / `price_desc`** | 方向 7 方案 A（按 **D8**：选项 A 接受库存 SQL 故障时返回 500 边界；选 B 保留 fallback）+ 迁移 `20261229120500` 建 `idx_sku_active_product_price(product_id, price_cents) WHERE deleted_at IS NULL AND price_cents IS NOT NULL` | `GET /mp/products?sort=price_asc` 与 `GET /mp/products?sort=price_desc`（对比基线 **约 25 QPS、P95 最高 ~2.5s**）：分别测无过滤、`category_id` 过滤、`keyword` 过滤、不同 `page`（首页与中间页）；对照组加测 `sort=comprehensive` 确认非价格分支未受影响 | 在相同数据集上对拍新旧两版分页返回的 `items` 商品 `id` 顺序与全部卡片字段（`price_min_cents, price_max_cents, price_display, stock_total, sold_out` 等）100% 一致（含 `price=NULL`、`price_min_cents=NULL`、部分 SKU 无货/无库存行的商品）；监控 PG CPU 与 PG→API 传输字节数应大幅下降 |
| **2-6 素材选择器瘦身与压缩核验** | 方向 6：先做零代码方案 A 复测口径；代码按 **D7** 选方案 C 后端（默认路径原样）并视拍板加前端 `AssetPickerDialog.vue` 传 `compact=true`；无迁移 | `GET /admin/assets/picker`：基线 **接口 P95 145ms / VU60 347.6 QPS / 响应带宽 28.72 Mbps / 单响应约 10KB**。压测**必须分两种传输口径各测一轮**：(I) 客户端带 `Accept-Encoding: gzip` 且**统计公网网卡/Caddy 出口压缩后字节**；(II) 不带压缩统计未压缩字节。每轮再分 `compact` 未传/false 与 `compact=true`、thumbnail 开关 ON/OFF（若负责人可切换配置），参数覆盖 `size=10, sel=0/5/9`、`size=24, sel=0`、`size=1 + selected_ids` 确认请求 | ① 记录公网出口 Mbps（确认是否还触顶 30 Mbps）与 QPS/P95；② 对拍默认路径与旧版响应 JSON **逐字节相等**，对拍 `compact=true` 的 `selected` 与原完全一致、`items` 保留的 11/12 个键值完全一致；③ 前端弹窗手工回归：跨页选中、满 9 张（`limit` 上限）提示文案、翻页/切分组/关键词筛选、确认时已删除素材仍弹出 409 `ASSET_DELETED` 提示 |
| **2-7 额外可选硬伤（仅在负责人授权范围内选做）** | 9A（`/admin/users` SQL 下推+OR 短路，按 **D12**）；9B（`/admin/tags` `stats` 缓存，按 **D13**）；9C（`list_products_admin` 24 列窄投影，分类名 bug 按 **D15** 单独处理）；9D（`admin_list_distributors` 分页先取 id 与去冗余 JOIN） | - `GET /admin/users`（基线未单列，先在优化前补测一轮做基线）：无过滤首页/翻页、`status`/`level` 过滤、带昵称 `keyword`、带 3 位以上纯数字手机号前缀 `keyword`、带 `tag_ids` 的 `all`/`any` 组合。记录 QPS、P95、PG CPU、PG→API 传输行数与字节。<br>- `GET /admin/tags`：不同 `layer/status/keyword/page` 组合翻页压测。<br>- `GET /admin/products`（后台商品列表）：首页与多页翻页压测，记录 PG→API 网络字节与 `detail_html` 平均长度下的提升。<br>- `GET /admin/distribution/distributors`：`team_size` 传 `None/none/1-10/11+`、带 `keyword`、`status` 过滤下压测 | ① 9A：对拍 `total`、`items`（含 `tags` 顺序、`point_balance`、`balance` 等字段）与旧版在静态数据快照下完全一致；手机号搜索检查解密调用短路但结果集合不变；② 9B：仅 `stats` 5 个值在 TTL（≤30s）内可能滞后、之后刷新，分页 `total` 实时；③ 9C：窄列优化响应逐字节不变；若批准 D15-A 修分类名，单独验证 `category_name` 等于 DB 中该商品 `category_id` 对应的 `category.name`；④ 9D：对拍 `total`、`has_more` 以及每行 `direct_count`、`second_level_count`、`parent_id`、`parent_nickname` 与旧版完全相等 |

### 4.3 回滚建议与顺序
- **代码回滚优先于索引回滚**：第一批和第二批所有“只建索引不删旧索引”的迁移，在代码回滚到旧版本后旧查询仍然使用原有索引，不会因为新索引存在而变慢或报错；因此**紧急回滚时先只回滚应用版本**，新索引可以留在线上做观察，不必在故障现场跑 `DROP INDEX CONCURRENTLY`。
- 若确认要清理新索引，用对应迁移 `.down.sql`（全部是 `DROP INDEX CONCURRENTLY IF EXISTS`，按 D11 用迁移账号执行），切勿在业务高峰期手工执行不带 `CONCURRENTLY` 的 `DROP INDEX`（会锁表阻塞写入）。
- 第二批含时效缓存的子项（D2-B、D3 缓存、D13、D9-B）若上线后业务反馈数字延迟不可接受，只需把对应缓存常量/TTL 关闭改回实时分支即可，无需回滚数据库。
- 方向 4 登录、方向 5 下单属于交易/鉴权核心路径，若灰度期间出现任何超卖、限购超发、失败计数丢失、非预期锁死或 401/403 异常上升，**立即停止放量并回滚该子批次代码**，同时保持连接池上限 32 不变、不在故障期叠加其它优化包。

---

## 五、需要负责人手动执行的只读验证 SQL 清单

### 5.0 执行约定（重要，先读）
1. **本次调研全程未连接任何数据库、Redis 或远程服务器**（未连接 `8.152.204.21`、`test3.aition.xin` 或任何远端地址），以下 SQL 全部由负责人自行决定在合适的只读副本/生产只读账号下执行，再把输出回贴。**本次没有也不能替你执行它们**。
2. **全部语句严格只读**：只包含普通 `SELECT`（查系统目录视图）与 `EXPLAIN (COSTS OFF) SELECT ...`。
   - `EXPLAIN (COSTS OFF)` **不会真正执行 SQL、不读堆数据、不写任何统计**，只让 PG 优化器生成并打印计划树（`COSTS OFF` 只是不打印 cost 数值，优化器内部仍按代价选计划）。因此它显示的 `Seq Scan`/`Index Scan`/`Sort`/`SubPlan`/`Limit` 节点类型就是上线前判断“有没有免排序索引、有没有全表扫”的依据。
   - **故意不使用 `EXPLAIN ANALYZE` 和 `ANALYZE`**（`EXPLAIN ANALYZE` 会真实执行 SQL 消耗 CPU/IO；`ANALYZE` 会写统计信息）。若负责人日后想测单条 SQL 的真实毫秒耗时，需要**单独确认后**自行对**纯 SELECT** 加 `ANALYZE`（本清单不要求也不默认包含）。
   - 建议用**只读账号**（或开启会话只读事务 `BEGIN READ ONLY; ... ROLLBACK;` 包裹多条查询——不列在单条 SQL 里以免误判，负责人按习惯自行包裹）执行；本清单不写临时表、不做 `PREPARE`、不做 `pg_stat_statements_reset()`。
3. **关于字面量与常量折叠（看结果时必须知道）**：
   - 因为不用 `PREPARE`/`$1` 绑定参数，下面 SQL 直接把值写成字面量（例如 `12345`、`'paid'`），PG 会对 `'paid'::text IS NULL`、`$n IS NULL`（代入 NULL 或字面量）做**常量折叠**。
   - 这正好说明一件事：直接代字面量时，原静态 SQL 里的 `'paid'::text IS NULL OR status = 'paid'` 会被折叠掉 `OR`，**看起来可能与新 SQL 差不多**；而线上驱动发 `$1`/`$2` 参数时，PG 在 custom plan 里绑定具体参数会折叠，在 **generic plan（默认第 5 次执行后可能选择）** 里无法折叠 `$2 IS NULL`，才会出现 OR 阻碍索引等值定位。因此：**本清单 EXPLAIN 的主要用途是验证“新索引/新 ORDER BY 能否做到 Index Scan 且不带 Sort”“COUNT 要扫多少范围/哪些表”“有无 SubPlan/JOIN 冗余”，而不是靠字面量 OR 折叠来证明 QueryBuilder 收益**；QueryBuilder 消除 generic plan OR 参数化的收益由上线后的压测和 `pg_stat_activity`/语句日志实测验证。
4. **替换占位值**：下面所有示例中的数字（如 `12345`、`1001`、`[101,102,103]`）和字符串（如 `'paid'`、`'auth'`）都是**语法合法的示例字面量**，请先用下面“5.1 样本选取查询”查出你们库里真实存在的 `user_id / sku_id / biz_type / category_id` 替换后执行，才能看到真实的过滤选择性与 Limit 早停效果。

### 5.1 基础元数据、样本选取与数据分布（纯 `SELECT`，不需要 EXPLAIN）

**SQL-00-A：核对线上迁移版本与数据库索引真实清单（防线上结构与 `migrations/` 漂移）**
```sql
-- 目的：确认当前已执行的最大迁移版本（预期最大 version = 20261229100000）及是否有 failed 记录
SELECT version, description, success, execution_time
FROM _sqlx_migrations
ORDER BY version;
```
```sql
-- 目的：列出本方案涉及表的全部现有索引定义（唯一权威定义应为 migrations SQL，这里核对线上是否有额外/缺失索引）
SELECT tablename, indexname, indexdef
FROM pg_indexes
WHERE schemaname = 'public'
  AND tablename IN (
      'orders', 'order_item', 'order_address', 'shipment', 'after_sale',
      'operation_log', 'inventory_ledger', 'inventory_balance',
      'product', 'sku', 'admin_session', 'user_session', 'admin_user',
      'point_account', 'balance_account',
      'user_tag', 'user_tag_member', 'distributor', 'distributor_relation', 'analytics_role_scope'
  )
ORDER BY tablename, indexname;
```
```sql
-- 目的：并发索引上线前预检/失败排障：是否存在 invalid 或 not ready 索引（正常应返回 0 行）
SELECT indexrelid::regclass AS index_name, indrelid::regclass AS table_name, indisvalid, indisready
FROM pg_index
WHERE NOT indisvalid OR NOT indisready;
```
```sql
-- 目的：核对关键运行参数（重点看 work_mem 是否过小导致 Sort 外溢磁盘、jit 是否触发慢查询 JIT 编译开销、plan_cache_mode）
SELECT name, setting, unit
FROM pg_settings
WHERE name IN ('shared_buffers', 'work_mem', 'random_page_cost', 'effective_cache_size', 'max_connections', 'plan_cache_mode', 'jit');
```
```sql
-- 目的：核对 point_account / balance_account 的 user_id 是否确实为主键/唯一（佐证 9A COUNT 去这两个 JOIN 的安全性；预期各 1 个 unique/pk 约束）
SELECT conrelid::regclass AS table_name, conname, contype, pg_get_constraintdef(oid) AS def
FROM pg_constraint
WHERE conrelid IN ('point_account'::regclass, 'balance_account'::regclass)
  AND contype IN ('p', 'u');
```

**SQL-00-B：压测前后连接/锁等待/会话写放大采样（压测期间与前后各执行一次，纯只读）**
```sql
-- 目的：压测时看 PG 当前连接都在干什么（ClientRead=在等 API 发 SQL；Lock=在等行锁；CPU=active 无等待）
SELECT state, wait_event_type, wait_event, COUNT(*) AS conn_count
FROM pg_stat_activity
WHERE datname = current_database()
GROUP BY state, wait_event_type, wait_event
ORDER BY conn_count DESC;
```
```sql
-- 目的：在 30 分钟 soak 开始前和结束后各执行一次，对比 n_tup_upd 增量验证方向 3 会话 UPDATE 节流效果（压测区间差值对比）
SELECT relname, n_tup_ins, n_tup_upd, n_tup_del, n_live_tup, n_dead_tup, last_autovacuum
FROM pg_stat_user_tables
WHERE relname IN ('admin_session', 'user_session', 'operation_log', 'inventory_ledger', 'orders', 'order_item')
ORDER BY relname;
```
```sql
-- 目的：检查是否已启用 pg_stat_statements（只读查扩展是否安装；若已安装再执行下面第二条读已有统计，绝不执行 reset）
SELECT COUNT(*) AS has_pg_stat_statements FROM pg_extension WHERE extname = 'pg_stat_statements';
```
```sql
-- 目的：（仅在上一句返回 > 0 时执行）按总耗时找出当前库里最耗 PG 时间的 SQL Top 20，验证慢查询大头分布
SELECT calls, round(mean_exec_time::numeric, 2) AS mean_ms, round(total_exec_time::numeric, 0) AS total_ms, left(query, 240) AS query_head
FROM pg_stat_statements
WHERE dbid = (SELECT oid FROM pg_database WHERE datname = current_database())
ORDER BY total_exec_time DESC
LIMIT 20;
```

**SQL-01：数据分布与关键假设验证（为 D1/D3/D5/方向 5/方向 7 拍板提供真实依据）**
```sql
-- 目的：方向 1 挑样本——找出订单量最大的 3 个 user_id，下面订单列表 EXPLAIN 用其中一个替换 12345
SELECT user_id, COUNT(*) AS order_cnt
FROM orders
GROUP BY user_id
ORDER BY order_cnt DESC
LIMIT 3;
```
```sql
-- 目的：验证 2A——operation_log 总行数、7 天/365 天窗口行数、以及 7 天内被丢弃的 before/after/user_agent 宽列总字节数
-- （如果 7 天宽列字节达几十 MB，证明列表 SELECT 去掉这 4 列能省大量 IO/内存/网络，尽管 EXPLAIN (COSTS OFF) 计划节点看起来相似）
SELECT
    (SELECT COUNT(*) FROM operation_log) AS total_rows,
    (SELECT COUNT(*) FROM operation_log WHERE created_at >= now() - interval '7 days') AS rows_7d,
    (SELECT COUNT(*) FROM operation_log WHERE created_at >= now() - interval '365 days') AS rows_365d,
    pg_relation_size('operation_log') AS heap_bytes,
    pg_indexes_size('operation_log') AS index_bytes;
```
```sql
-- 目的：量化近 7 天窗口内那 4 个将被列表查询去掉的列的字节总量（EXPLAIN 看不出 IO 字节差异，用这条估算）
SELECT
    COUNT(*) AS rows_7d,
    COALESCE(SUM(pg_column_size(before_json)), 0) AS before_bytes_7d,
    COALESCE(SUM(pg_column_size(after_json)), 0) AS after_bytes_7d,
    COALESCE(SUM(pg_column_size(request_id)), 0) AS reqid_bytes_7d,
    COALESCE(SUM(pg_column_size(user_agent)), 0) AS ua_bytes_7d
FROM operation_log
WHERE created_at >= now() - interval '7 days';
```
```sql
-- 目的：验证 2A 排序并列情况——7 天内同一 created_at 微秒值出现多行的分布（同微秒多行会导致单列 created_at 索引无法保证 id DESC 顺序）
SELECT same_ts_rows, COUNT(*) AS group_cnt
FROM (
    SELECT created_at, COUNT(*) AS same_ts_rows
    FROM operation_log
    WHERE created_at >= now() - interval '7 days'
    GROUP BY created_at
    HAVING COUNT(*) > 1
) t
GROUP BY same_ts_rows
ORDER BY same_ts_rows DESC
LIMIT 10;
```
```sql
-- 目的：D1 最关键依据——inventory_ledger 总行数、730 天 cutoff 内行数占比、最早最晚时间（验证 cutoff 是否为弱选择性）
SELECT COUNT(*) AS total_rows,
       COUNT(*) FILTER (WHERE created_at >= now() - interval '730 days') AS within_730d_rows,
       ROUND(100.0 * COUNT(*) FILTER (WHERE created_at >= now() - interval '730 days') / GREATEST(COUNT(*), 1), 2) AS pct_within_730d,
       MIN(created_at) AS min_created_at,
       MAX(created_at) AS max_created_at
FROM inventory_ledger;
```
```sql
-- 目的：2B/2-7 挑样本——真实 biz_type 值及行数分布（替换下面 EXPLAIN 中 'biz_type_sample'）
SELECT biz_type, COUNT(*) AS cnt
FROM inventory_ledger
WHERE created_at >= now() - interval '730 days'
GROUP BY biz_type
ORDER BY cnt DESC
LIMIT 10;
```
```sql
-- 目的：方向 5 改动 1 收益预估——全部商品中 purchase_limit = 0 的占比（不限购商品越多，取消空锁省的锁 SQL 越多）
SELECT COUNT(*) AS total_products,
       COUNT(*) FILTER (WHERE purchase_limit = 0) AS limit_zero_products,
       COUNT(*) FILTER (WHERE purchase_limit > 0) AS limited_products,
       COUNT(*) FILTER (WHERE status = 'on_sale' AND deleted_at IS NULL) AS on_sale_products
FROM product;
```
```sql
-- 目的：方向 7 收益预估——在售商品规模、SKU 规模、有可用库存 SKU 规模、detail_html 富文本平均长度及 TOAST 表物理大小
SELECT
    (SELECT COUNT(*) FROM product WHERE status = 'on_sale' AND deleted_at IS NULL) AS on_sale_products,
    (SELECT COUNT(*) FROM sku WHERE deleted_at IS NULL) AS active_skus,
    (SELECT COUNT(*) FROM sku s JOIN inventory_balance b ON b.sku_id = s.id
      WHERE s.deleted_at IS NULL AND (b.on_hand - b.locked) > 0) AS skus_with_positive_available,
    (SELECT COALESCE(ROUND(AVG(length(detail_html)))::bigint, 0) FROM product WHERE status = 'on_sale' AND deleted_at IS NULL) AS avg_detail_html_chars,
    (SELECT pg_relation_size(reltoastrelid) FROM pg_class WHERE relname = 'product') AS product_toast_bytes;
```
```sql
-- 目的：方向 8 first_paid 扫描范围预估——订单总量、已支付订单量、最早支付时间（决定历史首购子查询回溯深度）
SELECT COUNT(*) AS total_orders,
       COUNT(paid_at) AS paid_orders,
       MIN(paid_at) AS earliest_paid_at,
       MAX(paid_at) AS latest_paid_at
FROM orders;
```
```sql
-- 目的：9A 规模预估——user 表用户数、常用 status 值分布、标签成员表行数（证明全表拉取与 COUNT(DISTINCT) 量级）
SELECT
    (SELECT COUNT(*) FROM "user") AS total_users,
    (SELECT COUNT(*) FROM user_tag_member) AS total_tag_members,
    (SELECT COUNT(*) FROM user_tag WHERE deleted_at IS NULL) AS active_tags;
```
```sql
-- 目的：方向 7 CTE 挑样本——选一个商品数较多的 category_id（下面价格排序 EXPLAIN 可代入）
SELECT category_id, COUNT(*) AS product_cnt
FROM product
WHERE status = 'on_sale' AND deleted_at IS NULL AND category_id IS NOT NULL
GROUP BY category_id
ORDER BY product_cnt DESC
LIMIT 5;
```

### 5.2 方向 1（订单列表）只读 EXPLAIN 清单

> 统一把下面的 `12345` 替换为 SQL-01 第一条查出的真实 `user_id`。索引上线**前**跑一遍记录计划，**后**再跑一遍对比。

```sql
-- 目的：C 端“全部订单”（不传 status）分页现状 vs 建 (user_id, id DESC) 后的变化
-- 现有 idx_orders_user_status(user_id, status, id DESC) 第 2 列是 status，只过滤 user_id 时全局输出顺序是 (status, id) 而非纯 id DESC；
-- 观察建索引前是否出现 Sort / 走 PK 扫描 + Filter，建 idx_orders_user_id_desc 后是否变成 Index Scan using idx_orders_user_id_desc 且无 Sort。
EXPLAIN (COSTS OFF)
SELECT o.id
FROM orders o
WHERE o.user_id = 12345
ORDER BY o.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：同上但深分页（OFFSET 2000），观察旧计划跳行扫描量与新索引顺序扫描提前跳过的差异（COSTS OFF 只看节点结构）
EXPLAIN (COSTS OFF)
SELECT o.id
FROM orders o
WHERE o.user_id = 12345
ORDER BY o.id DESC
LIMIT 20 OFFSET 2000;
```
```sql
-- 目的：C 端带具体 status 等值过滤——如实验证：此时现有 idx_orders_user_status(user_id, status, id DESC) 已经能提供 id DESC 顺序！
-- 若建 idx_orders_user_id_desc 后该查询仍优先选 idx_orders_user_status 属正常现象，说明带 status 查询的收益主要来自 N+1 批量化而非新索引。
EXPLAIN (COSTS OFF)
SELECT o.id
FROM orders o
WHERE o.user_id = 12345
  AND o.status = 'paid'
ORDER BY o.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：后台订单列表默认无过滤分页（确认后台 COUNT 与分页本身的扫描方式，同时对比省略 LEFT JOIN order_address 后的计划）
EXPLAIN (COSTS OFF)
SELECT o.id
FROM orders o
ORDER BY o.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：后台带收货人关键词（receiver 参数非空）时保留 LEFT JOIN order_address 的计划形态
-- （完全对应 admin.rs:75, :81 原查询条件与别名 addr；order_address 列 receiver 权威定义见 20261225150000:138）
EXPLAIN (COSTS OFF)
SELECT o.id
FROM orders o
LEFT JOIN order_address addr ON addr.order_id = o.id
WHERE o.status = 'paid'
  AND (NULL::text IS NULL OR addr.receiver ILIKE '%' || '张' || '%' ESCAPE '\')
ORDER BY o.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：验证方向 1 四个批量查询（替换 [101,102,103] 为真实一页订单 id）是否都命中索引、单页数据读取是否有索引支持
EXPLAIN (COSTS OFF)
SELECT oi.order_id, oi.id, oi.sku_id, oi.qty
FROM order_item oi
WHERE oi.order_id = ANY(ARRAY[101, 102, 103]::bigint[])
ORDER BY oi.order_id ASC, oi.id ASC;
```
```sql
-- 目的：shipment 批量按 order_id 查询（uk_shipment_order UNIQUE(order_id) 保证每单最多一行，应走唯一索引 Index Scan）
EXPLAIN (COSTS OFF)
SELECT s.order_id, s.id
FROM shipment s
WHERE s.order_id = ANY(ARRAY[101, 102, 103]::bigint[]);
```
```sql
-- 目的：after_sale 批量查 has_after_sale 用的 DISTINCT order_id 计划（确认走 after_sale(order_id) 相关索引或 PK 路径）
EXPLAIN (COSTS OFF)
SELECT DISTINCT a.order_id
FROM after_sale a
WHERE a.order_id = ANY(ARRAY[101, 102, 103]::bigint[]);
```

### 5.3 方向 2A（操作日志 `list_logs`）只读 EXPLAIN 清单

```sql
-- 目的：默认 7 天窗口分页（把新 SQL 的列与条件代入）——建 idx_log_created_id 前后各跑一次
-- 重点看：① 旧 idx_log_created(created_at DESC) 下计划树里是否出现 Sort 或 Incremental Sort；
--         ② 建 idx_log_created_id(created_at DESC, id DESC) 后是否变为 Index Scan using idx_log_created_id + Limit，完全没有 Sort 节点。
-- 注意：这里用 13 列窄投影与 17 列宽投影各跑一遍可确认排序/扫描路径一致，宽列收益由 SQL-01 的字节统计和压测体现。
EXPLAIN (COSTS OFF)
SELECT l.id, l.actor_id, l.actor_name, l.actor_role, l.module, l.action, l.object_type, l.object_id, l.object_label,
       l.result, l.error_code, l.created_at, l.ip
FROM operation_log l
WHERE l.created_at >= now() - interval '7 days'
  AND l.created_at <= now()
ORDER BY l.created_at DESC, l.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：365 天全保留窗口（模拟用户拉满一年数据）下的排序/扫描——旧单列索引在长窗口下更容易 Sort 溢出或回表多
EXPLAIN (COSTS OFF)
SELECT l.id
FROM operation_log l
WHERE l.created_at >= now() - interval '365 days'
ORDER BY l.created_at DESC, l.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：按 actor_id 过滤时现有 idx_log_actor(actor_id, created_at DESC) 与新索引的选择情况
-- （如实预期：带 actor_id 等值且数据集中在近期时 planner 可能选 idx_log_actor 再做小范围排序，因为 idx_log_actor 不含 id 列；若 actor 命中行少代价很低，无需为每个组合加索引）
EXPLAIN (COSTS OFF)
SELECT l.id
FROM operation_log l
WHERE l.actor_id = 12345
  AND l.created_at >= now() - interval '30 days'
ORDER BY l.created_at DESC, l.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：按 module（如 'auth'）与 actor_like 组合过滤时的索引利用与括号语义（验证新 SQL 括号结构与索引扫描条件）
EXPLAIN (COSTS OFF)
SELECT l.id
FROM operation_log l
WHERE l.module = 'auth'
  AND (l.actor_name ILIKE '%admin%' ESCAPE '\' OR l.actor_role ILIKE '%admin%' ESCAPE '\')
  AND l.created_at >= now() - interval '30 days'
ORDER BY l.created_at DESC, l.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：记录优化前后 operation_log 各索引的调用统计（判断未来能否进入旧索引清理阶段 D11-C；跨较长时间窗口观察而非瞬间对比）
SELECT indexrelname, idx_scan, idx_tup_read, idx_tup_fetch
FROM pg_stat_user_indexes
WHERE relname = 'operation_log'
ORDER BY indexrelname;
```

### 5.4 方向 2B（库存流水 `list_ledger` 与余额 `list_balances`）只读 EXPLAIN 清单

```sql
-- 目的：验证 VU20 把 PG 打到 203.5% CPU 的最大单一来源——每次请求都跑的 COUNT(*)
-- 注意该查询没有 LIMIT 早停，必须扫完 cutoff 内全部匹配行。COSTS OFF 看它是 Seq Scan 还是 Bitmap/Index Scan。
EXPLAIN (COSTS OFF)
SELECT COUNT(*)
FROM inventory_ledger l
WHERE l.created_at >= now() - interval '730 days';
```
```sql
-- 目的：流水当前分页 ORDER BY l.id DESC 首页计划——预期默认无过滤第 1 页会走 PK (inventory_ledger_pkey) 倒序扫描 + Filter(created_at >= cutoff)，很快停满 20 行
-- （这条计划能帮助确认“首页单看 SELECT 其实不慢，CPU 大头在 COUNT 和带筛选翻页”的判断）
EXPLAIN (COSTS OFF)
SELECT l.id
FROM inventory_ledger l
WHERE l.created_at >= now() - interval '730 days'
ORDER BY l.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：方案 A 改 ORDER BY l.created_at DESC, l.id DESC 后的首页与深分页计划（建 idx_inventory_ledger_created_id 前后各跑一次）
-- 重点确认：建索引后走 Index Scan using idx_inventory_ledger_created_id 且无 Sort 节点；深分页 OFFSET 5000 时也保持索引有序扫描。
EXPLAIN (COSTS OFF)
SELECT l.id
FROM inventory_ledger l
WHERE l.created_at >= now() - interval '730 days'
ORDER BY l.created_at DESC, l.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：方案 B（保留 ORDER BY l.id DESC）在深分页 OFFSET 5000 时的计划（对比方案 A 同深度计划，看 PK 倒扫过滤旧行/丢弃行的代价）
EXPLAIN (COSTS OFF)
SELECT l.id
FROM inventory_ledger l
WHERE l.created_at >= now() - interval '730 days'
ORDER BY l.id DESC
LIMIT 20 OFFSET 5000;
```
```sql
-- 目的：带 sku_id 过滤时 COUNT 与分页（把 1001 替换为 SQL-01 或库存表真实 sku_id）的计划与索引选择
-- 重点看 idx_ledger_sku_created(sku_id, id DESC) 是否被选用；若选方案 A 且线上 sku_id 过滤极多，再决定是否执行可选迁移 20261229120300。
EXPLAIN (COSTS OFF)
SELECT COUNT(*)
FROM inventory_ledger l
WHERE l.created_at >= now() - interval '730 days'
  AND l.sku_id = 1001;
```
```sql
-- 目的：带 sku_id 过滤分页（方案 A 排序 vs 方案 B 排序）在现有索引下的计划（若此处出现 Sort，说明按 sku_id 查流水时排序代价来源清晰）
EXPLAIN (COSTS OFF)
SELECT l.id
FROM inventory_ledger l
WHERE l.created_at >= now() - interval '730 days'
  AND l.sku_id = 1001
ORDER BY l.created_at DESC, l.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：按 biz_type 过滤时的 COUNT 计划（把 'biz_type_sample' 替换为 5.1 查出的真实 biz_type，观察 idx_inventory_ledger_biz_time 的使用）
EXPLAIN (COSTS OFF)
SELECT COUNT(*)
FROM inventory_ledger l
WHERE l.created_at >= now() - interval '730 days'
  AND l.biz_type = 'biz_type_sample';
```
```sql
-- 目的：list_balances 现状 COUNT（固定 4 表 FROM：sku + product + category + inventory_balance，balance.rs:14-19）——记录基线计划结构
EXPLAIN (COSTS OFF)
SELECT COUNT(*)
FROM sku s
JOIN product p ON p.id = s.product_id
LEFT JOIN category c ON c.id = p.category_id
LEFT JOIN inventory_balance b ON b.sku_id = s.id
WHERE s.deleted_at IS NULL;
```
```sql
-- 目的：list_balances 优化后“默认无过滤”COUNT——因为 s.product_id 非空 FK 对应 p.id 主键、pa/b/c/b 均为 1:1 LEFT JOIN，
-- 在不涉及 p/c/b 字段的过滤条件下只剩 s.deleted_at IS NULL，观察计划是否缩减为单表 Index Only/Index Scan on sku。
EXPLAIN (COSTS OFF)
SELECT COUNT(*)
FROM sku s
WHERE s.deleted_at IS NULL;
```
```sql
-- 目的：list_balances 带 category_id 过滤的 COUNT（此时 WHERE 引用 p.category_id 与 c.parent_id，必须保留 p 和 c JOIN，但 b 不引用仍可省）
-- 把 123 替换为 5.1 查出的真实 category_id；验证 push_balance_from 依赖表推导规则正确、计划里只剩 s, p, c。
EXPLAIN (COSTS OFF)
SELECT COUNT(*)
FROM sku s
JOIN product p ON p.id = s.product_id
LEFT JOIN category c ON c.id = p.category_id
WHERE s.deleted_at IS NULL
  AND (p.category_id = 123 OR c.parent_id = 123);
```
```sql
-- 目的：list_balances 分页 SELECT 计划（必须保留 s, p, c 输出 spu_code/category_name 等；库存过滤用 left join b）
EXPLAIN (COSTS OFF)
SELECT s.id
FROM sku s
JOIN product p ON p.id = s.product_id
LEFT JOIN category c ON c.id = p.category_id
LEFT JOIN inventory_balance b ON b.sku_id = s.id
WHERE s.deleted_at IS NULL
ORDER BY s.id ASC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：load_summary 全量汇总计划（balance.rs:146-156 原文）——展示不缓存时每次列表请求都要跑一次全 SKU 聚合
EXPLAIN (COSTS OFF)
SELECT COUNT(*)::bigint,
       COALESCE(SUM(COALESCE(b.on_hand, 0)), 0)::bigint,
       COALESCE(SUM(COALESCE(b.locked, 0)), 0)::bigint,
       COALESCE(SUM(COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0)), 0)::bigint,
       COALESCE(SUM(CASE WHEN COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0) > 0
                          AND COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0) <= 10
                         THEN 1 ELSE 0 END), 0)::bigint,
       COALESCE(SUM(CASE WHEN COALESCE(b.on_hand, 0) - COALESCE(b.locked, 0) <= 0
                         THEN 1 ELSE 0 END), 0)::bigint
FROM sku s
LEFT JOIN inventory_balance b ON b.sku_id = s.id
WHERE s.deleted_at IS NULL;
```
```sql
-- 目的：方向 8 关联的 stock_total_at（queries.rs:544-547）现状 DISTINCT ON 计划——看它用 idx_ledger_sku_created 是否仍需大量 Heap Fetch 与 Filter(created_at < ts)
EXPLAIN (COSTS OFF)
SELECT DISTINCT ON (sku_id) on_hand_after
FROM inventory_ledger
WHERE created_at < now()
ORDER BY sku_id, id DESC;
```

### 5.5 方向 5（下单限购占用）只读 EXPLAIN 清单（代码已足够确定，EXPLAIN 为可选佐证）

> 方向 5 的核心收益来自**减少 SQL 条数和去掉空锁/预查锁往返**，这是代码路径决定的确定性事实，不依赖执行计划变化。以下两条只用于确认批量 `occupied_purchase_qty_map` 加 `oi.spu_id = ANY` 后 PG 计划合理（走 `idx_orders_user_id_desc` 或 `orders` 索引 + `order_item` 索引），**非必做**。

```sql
-- 目的：原单条 occupied_purchase_qty 计划（替换 12345=user_id、1001=spu_id）
EXPLAIN (COSTS OFF)
SELECT COALESCE(SUM(GREATEST(oi.qty - oi.refunded_qty, 0)), 0)::bigint
FROM order_item oi
JOIN orders o ON o.id = oi.order_id
WHERE o.user_id = 12345
  AND oi.spu_id = 1001
  AND o.status IN ('pending_pay', 'paid', 'shipped', 'completed');
```
```sql
-- 目的：改造后批量 occupied_purchase_qty_map（带 oi.spu_id = ANY）计划——确认 1 条 SQL 替代 N 条循环时走 user_id 或 spu_id 索引且行数可控
EXPLAIN (COSTS OFF)
SELECT oi.spu_id, COALESCE(SUM(GREATEST(oi.qty - oi.refunded_qty, 0)), 0)::bigint
FROM order_item oi
JOIN orders o ON o.id = oi.order_id
WHERE o.user_id = 12345
  AND oi.spu_id = ANY(ARRAY[1001, 1002]::bigint[])
  AND o.status IN ('pending_pay', 'paid', 'shipped', 'completed')
GROUP BY oi.spu_id;
```

### 5.6 方向 7（`price_asc` 方案 A CTE 排序）只读 EXPLAIN 清单

> 索引 `idx_sku_active_product_price` 上线前跑一遍、上线后再跑一遍对比（`123` 可替换为 `NULL::bigint` 或不写 `category_id` 条件测全量在售场景）。

```sql
-- 目的：方案 A 窄 CTE + 可售最低价排序计划——验证：
-- ① candidate 只输出 id, price_min_cents, published_at 窄列（计划中不应看到 detail_html 列被计算）；
-- ② 建 idx_sku_active_product_price 后 sellable 的 sku 聚合扫描走新部分索引 + inventory_balance 主键 pk_inventory_balance 查找；
-- ③ 顶层是 Limit 下的 Sort（Top-N 堆排序，COSTS OFF 显示 Sort 节点）输出窄 id，排序不再搬全行宽表。
EXPLAIN (COSTS OFF)
WITH candidate AS (
    SELECT p.id, p.price_min_cents, p.published_at
    FROM product p
    WHERE p.deleted_at IS NULL AND p.status = 'on_sale'
      AND p.category_id = 123
),
sellable AS (
    SELECT s.product_id, MIN(s.price_cents) AS min_price
    FROM sku s
    JOIN candidate c ON c.id = s.product_id
    JOIN inventory_balance b ON b.sku_id = s.id AND (b.on_hand - b.locked) > 0
    WHERE s.deleted_at IS NULL AND s.price_cents IS NOT NULL
    GROUP BY s.product_id
)
SELECT c.id
FROM candidate c
LEFT JOIN sellable sm ON sm.product_id = c.id
ORDER BY COALESCE(sm.min_price, c.price_min_cents) ASC NULLS LAST,
         c.published_at DESC NULLS LAST, c.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：第 2 步按 page_ids 回表计划——确认走 product 主键 Index Scan，只查本页 ≤20 个 id
EXPLAIN (COSTS OFF)
SELECT p.id
FROM product p
WHERE p.id = ANY(ARRAY[101, 102, 103]::bigint[]);
```

### 5.7 方向 8（`first_paid` SQL 与索引）只读 EXPLAIN 清单

> 以下时间字面量请替换成线上最近有真实订单的日期范围（示例用 `2026-12-01` ~ `2026-12-30`）。`{cond}` 在 All scope（`scope.kind = All`）下 `order_scope_cond(4,5,6)` 的逻辑值恒为真，因此示例里用 `TRUE` 代入（代码原 SQL 的其余 5 个参数 `$4..$6` 在非 All 分支才用到，这里展开为 `TRUE` 便于直接以字面量执行）。若负责人还想测 Category scope（`$4=1`）的真实计划，把下面 SQL 中的 `TRUE` 整段替换为：`(1 = 0 OR (1 = 1 AND EXISTS(SELECT 1 FROM order_item _soi JOIN product _sp ON _sp.id = _soi.spu_id WHERE _soi.order_id = o.id AND _sp.category_id = ANY(ARRAY[123]::bigint[]))) OR (1 = 2 AND FALSE))`（替换 `<cond>` 内层别名均保持 `o` 一致）。索引 `idx_orders_user_paid` 上线前后各跑一次对比。

**优化前（`queries.rs:182-203` 原 SQL 原样，`{cond}` 代入 `TRUE`）：**
```sql
-- 目的：原 first_paid SQL 计划——观察是否对同一窗口 orders 扫描多次（day_users、first_paid、day_orders 三个 CTE）以及对 first_paid 聚合的方式
EXPLAIN (COSTS OFF)
WITH day_users AS (
    SELECT DISTINCT o.user_id
    FROM orders o
    WHERE o.paid_at IS NOT NULL AND o.paid_at >= timestamptz '2026-12-01 00:00:00+08' AND o.paid_at < timestamptz '2026-12-30 00:00:00+08' AND TRUE
),
first_paid AS (
    SELECT o.user_id, MIN((o.paid_at AT TIME ZONE 'Asia/Shanghai')::date) AS first_day
    FROM orders o
    WHERE o.paid_at IS NOT NULL AND o.paid_at < timestamptz '2026-12-30 00:00:00+08'
      AND o.user_id IN (SELECT user_id FROM day_users)
      AND TRUE
    GROUP BY o.user_id
),
day_orders AS (
    SELECT o.user_id, COUNT(*)::bigint AS orders, SUM(o.pay_amount)::bigint AS gmv
    FROM orders o
    WHERE o.paid_at IS NOT NULL AND o.paid_at >= timestamptz '2026-12-01 00:00:00+08' AND o.paid_at < timestamptz '2026-12-30 00:00:00+08' AND TRUE
    GROUP BY o.user_id
)
SELECT COALESCE(COUNT(*), 0)::bigint,
       COALESCE(COUNT(*) FILTER (WHERE d.orders >= 2), 0)::bigint,
       COALESCE(SUM(CASE WHEN f.first_day = date '2026-12-29' THEN d.gmv ELSE 0 END), 0)::bigint,
       COALESCE(SUM(CASE WHEN f.first_day < date '2026-12-29' THEN d.gmv ELSE 0 END), 0)::bigint
FROM day_orders d
JOIN first_paid f ON f.user_id = d.user_id;
```

**优化后（新 LATERAL SQL，外层 SELECT 4 列与原逐字相同）：**
```sql
-- 目的：新 SQL 计划——重点确认：① day_orders 只物化一次；② LATERAL 子查询在 idx_orders_user_paid 建成后走该索引 (user_id, paid_at)
-- 对每天订单涉及的用户按序 Limit 1 早停（计划中应看到 Index Scan using idx_orders_user_paid 且带 user_id = d.user_id 与 paid_at < 条件，而非全表 Seq Scan + GroupAggregate 全历史用户）。
EXPLAIN (COSTS OFF)
WITH day_orders AS MATERIALIZED (
    SELECT o.user_id, COUNT(*)::bigint AS orders, SUM(o.pay_amount)::bigint AS gmv
    FROM orders o
    WHERE o.paid_at IS NOT NULL AND o.paid_at >= timestamptz '2026-12-01 00:00:00+08' AND o.paid_at < timestamptz '2026-12-30 00:00:00+08' AND TRUE
    GROUP BY o.user_id
)
SELECT COALESCE(COUNT(*), 0)::bigint,
       COALESCE(COUNT(*) FILTER (WHERE d.orders >= 2), 0)::bigint,
       COALESCE(SUM(CASE WHEN f.first_day = date '2026-12-29' THEN d.gmv ELSE 0 END), 0)::bigint,
       COALESCE(SUM(CASE WHEN f.first_day < date '2026-12-29' THEN d.gmv ELSE 0 END), 0)::bigint
FROM day_orders d
CROSS JOIN LATERAL (
    SELECT (o.paid_at AT TIME ZONE 'Asia/Shanghai')::date AS first_day
    FROM orders o
    WHERE o.paid_at IS NOT NULL AND o.paid_at < timestamptz '2026-12-30 00:00:00+08' AND TRUE
      AND o.user_id = d.user_id
    ORDER BY o.paid_at ASC
    LIMIT 1
) f;
```

### 5.8 额外可选方向（9A / 9B / 9C / 9D）只读 EXPLAIN 清单

**9A 后台用户列表（`/admin/users`）**
```sql
-- 目的：9A 现状主查询（无 LIMIT 全表拉取）计划——确认它是全表/大结果集 Sort 后才把全部行交给 API
EXPLAIN (COSTS OFF)
SELECT u.id, u.registered_at
FROM "user" u
LEFT JOIN point_account pa ON pa.user_id = u.id
LEFT JOIN balance_account ba ON ba.user_id = u.id
WHERE u.status = 1
ORDER BY u.registered_at DESC, u.id DESC;
```
```sql
-- 目的：9A 优化后默认分页（status/level/tag 下推 + LIMIT/OFFSET）计划——确认走 idx_user_status_registered(status, registered_at DESC, id DESC)
-- 或 idx_user_registered 的 Index Scan 且无 Sort、Limit 提前早停（同时 COUNT 查询去掉了 pa/ba JOIN）
EXPLAIN (COSTS OFF)
SELECT u.id
FROM "user" u
WHERE u.status = 1
ORDER BY u.registered_at DESC, u.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：9A 优化后带 tag_match='all'（tag_ids=[10,20]，请替换真实 tag_id）的 SQL 下推子查询计划——确认走 user_tag_member 索引而不是拉回全部 user_id 在 Rust 建 HashSet
EXPLAIN (COSTS OFF)
SELECT u.id
FROM "user" u
WHERE (SELECT COUNT(DISTINCT m.tag_id)
       FROM user_tag_member m
       JOIN user_tag t ON t.id = m.tag_id
       WHERE m.user_id = u.id
         AND m.tag_id = ANY(ARRAY[10, 20]::bigint[])
         AND t.status = 'enabled' AND t.deleted_at IS NULL) = 2
ORDER BY u.registered_at DESC, u.id DESC
LIMIT 20 OFFSET 0;
```

**9B 标签全局 `covered_users` 统计**
```sql
-- 目的：9B 中 stats_row 的 covered_users 子查询计划——确认 COUNT(DISTINCT m.user_id) 需要多少聚合/排序节点（论证单槽 TTL 缓存必要性）
EXPLAIN (COSTS OFF)
SELECT COUNT(DISTINCT m.user_id)::bigint
FROM user_tag_member m
JOIN user_tag t ON t.id = m.tag_id
WHERE t.deleted_at IS NULL AND t.status <> 'merged';
```

**9C 后台商品列表宽列 vs 窄列**
```sql
-- 目的：9C 分页 SELECT 现状与窄列对比（说明：EXPLAIN (COSTS OFF) 节点可能相近，因为 detail_html 的 TOAST 解包成本在节点执行内部；
-- 真正的收益证据是 SQL-01 查出的 product_toast_bytes 体量 + 压测中 PG→API 网络字节与 P95 对比，不要只看 EXPLAIN 节点数下结论）
EXPLAIN (COSTS OFF)
SELECT p.id
FROM product p
WHERE p.deleted_at IS NULL
ORDER BY p.updated_at DESC, p.id DESC
LIMIT 20 OFFSET 0;
```

**9D 分销员列表（验证 planner 是否裁剪 `base` 中的子查询与 3 个无用 LEFT JOIN）**
```sql
-- 目的：模拟现状 team_size = NULL（$5 传 NULL）时 COUNT 的计划——看 SubPlan（direct_count / 三层 IN second_level_count）是否仍出现在计划中没被裁剪
-- 若计划中确实看不到 SubPlan，说明 COUNT 子查询裁剪在 PG 当前版本已生效，9D 收益主要来自分页和 team_size 过滤分支；若有 SubPlan 则 9D 收益确定更大。这条验证能避免盲猜优化器行为！
EXPLAIN (COSTS OFF)
SELECT COUNT(*)
FROM (
    SELECT d.id,
           (SELECT COUNT(*) FROM distributor_relation r WHERE r.parent_id = d.id)::bigint AS direct_count,
           (SELECT COUNT(*) FROM distributor_relation r2
             WHERE r2.parent_id IN (
                 SELECT d2.id FROM distributor d2
                 WHERE d2.user_id IN (
                     SELECT r.user_id FROM distributor_relation r WHERE r.parent_id = d.id
                 )
             ))::bigint AS second_level_count
    FROM distributor d
    LEFT JOIN "user" u ON u.id = d.user_id
    LEFT JOIN distributor_relation pr ON pr.user_id = d.user_id
    LEFT JOIN distributor pd ON pd.id = pr.parent_id
    LEFT JOIN "user" pu ON pu.id = pd.user_id
    WHERE (NULL::text IS NULL OR d.status = NULL::text)
) t
WHERE (NULL::text IS NULL
       OR (NULL::text = 'none' AND t.direct_count + t.second_level_count = 0)
       OR (NULL::text = '1-10' AND t.direct_count + t.second_level_count BETWEEN 1 AND 10)
       OR (NULL::text = '11+' AND t.direct_count + t.second_level_count >= 11));
```
```sql
-- 目的：模拟现状 team_size = '1-10'（$5 非 NULL）时分页计划——此时 team_condition 引用计数列，SubPlan 必然对所有候选行执行且在 Limit 前，预期能看到 SubPlan 开销
EXPLAIN (COSTS OFF)
SELECT t.id, t.direct_count, t.second_level_count
FROM (
    SELECT d.id,
           (SELECT COUNT(*) FROM distributor_relation r WHERE r.parent_id = d.id)::bigint AS direct_count,
           (SELECT COUNT(*) FROM distributor_relation r2
             WHERE r2.parent_id IN (
                 SELECT d2.id FROM distributor d2
                 WHERE d2.user_id IN (
                     SELECT r.user_id FROM distributor_relation r WHERE r.parent_id = d.id
                 )
             ))::bigint AS second_level_count
    FROM distributor d
    LEFT JOIN "user" u ON u.id = d.user_id
    LEFT JOIN distributor_relation pr ON pr.user_id = d.user_id
    LEFT JOIN distributor pd ON pd.id = pr.parent_id
    LEFT JOIN "user" pu ON pu.id = pd.user_id
    WHERE (NULL::text IS NULL OR d.status = NULL::text)
) t
WHERE (('1-10'::text) IS NULL
       OR ('1-10'::text = 'none' AND t.direct_count + t.second_level_count = 0)
       OR ('1-10'::text = '1-10' AND t.direct_count + t.second_level_count BETWEEN 1 AND 10)
       OR ('1-10'::text = '11+' AND t.direct_count + t.second_level_count >= 11))
ORDER BY t.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：9D 优化后 team_size = NULL 时的两步：① 本页 id 查询计划（只有 d 和 u，Order By id DESC Limit 早停）；② 按本页 id 取行计划
EXPLAIN (COSTS OFF)
SELECT d.id
FROM distributor d
LEFT JOIN "user" u ON u.id = d.user_id
WHERE (NULL::text IS NULL OR d.status = NULL::text)
ORDER BY d.id DESC
LIMIT 20 OFFSET 0;
```
```sql
-- 目的：9D team_size = '1-10' 优化后 COUNT 子查询计划——确认去掉了未引用的 pr/pd/pu 三个 JOIN 后行数不变且扫描更窄
EXPLAIN (COSTS OFF)
SELECT COUNT(*)
FROM (
    SELECT d.id,
           (SELECT COUNT(*) FROM distributor_relation r WHERE r.parent_id = d.id)::bigint AS direct_count,
           (SELECT COUNT(*) FROM distributor_relation r2
             WHERE r2.parent_id IN (
                 SELECT d2.id FROM distributor d2
                 WHERE d2.user_id IN (
                     SELECT r.user_id FROM distributor_relation r WHERE r.parent_id = d.id
                 )
             ))::bigint AS second_level_count
    FROM distributor d
    LEFT JOIN "user" u ON u.id = d.user_id
    WHERE (NULL::text IS NULL OR d.status = NULL::text)
) t
WHERE ('1-10'::text = 'none' AND t.direct_count + t.second_level_count = 0)
   OR ('1-10'::text = '1-10' AND t.direct_count + t.second_level_count BETWEEN 1 AND 10)
   OR ('1-10'::text = '11+' AND t.direct_count + t.second_level_count >= 11);
```

### 5.9 代码已足够确定、暂不需要执行 EXPLAIN 的项（说明原因）

以下项性能根因已由源码直接证实、且不依赖“选哪条索引/有没有 Sort”的计划选择，**不需要负责人额外跑 EXPLAIN**（压测对比直接验证即可）：

1. **方向 3 会话 `last_seen_at` 写放大**：两条 UPDATE 都是 `WHERE id = $1`（`admin_session` 主键）或 `WHERE id = $1`（`user_session` 主键）的单行主键点更新，索引访问路径毫无悬念；根因是**每请求都执行写事务**，方案靠内存预检减少发送次数 + `last_seen_at <= $2 - interval` 双保险，收益用 soak 前后 `n_tup_upd` 差值（SQL-00-B）即可直接验证。
2. **方向 4 后台登录查询本身**：阶段 ① `WHERE u.phone_hash = $1` 命中已核实的唯一索引 `uk_admin_phone_hash`（`20261224180000:65`），阶段 ③ `WHERE u.id = $1 FOR UPDATE OF u` 走 `admin_user` 主键，均为毫秒级点查。慢与阻塞的根因是 **Argon2id CPU 计算发生在事务开启、`FOR UPDATE` 行锁与池连接持有期间**，解决办法是把哈希移出事务并加并发上限，与查询计划无关。
3. **方向 6 素材选择器 SQL**：接口本身实测已达 P95 145ms / VU60 347.6 QPS，DB 查询不是瓶颈；方案 C 是序列化后 JSON 字段投影，不改 `picker` SQL。因此不需要 EXPLAIN，直接看第五节外的压测矩阵（压缩前后公网字节 + `compact` 开关）即可。
4. **方向 5 中的 `order_item` 批量 INSERT、`clear_ordered_items_on` 跳过 `removed==0` UPDATE、`lock_fresh_order_stock_on` 去掉的 advisory lock / 首次 replay SELECT**：减少的是固定代码循环里**确定发出的 SQL 语句次数**和持有的锁/事务时长，不是执行计划退化问题；用隔离环境语句日志计数 + 并发压测与库存/限购对账验证即可。

---

> **交付边界声明**：本文档为纯只读代码调研交付物。调研基线为提交 `7bff9887b421905d4ad24b2b89e64008a5e19ca2`（数据库结构与索引权威定义取自 `migrations/*.sql`）。本次未修改或新建任何仓库源文件、迁移文件或配置文件，未执行 `git commit` / `git apply`，未运行构建测试或压测，未连接任何远端或本地数据库/Redis。文中所有迁移 SQL 草稿、代码修改方案与预期收益均只在本文档内给出，待负责人对第三部分 D1–D16 拍板并明确批准派工后才进入实施，实施后由质量负责人独立复核验证。

