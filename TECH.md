# HOPE 商城 · 技术说明

## 1. 技术基线

- 唯一业务后端：Rust（Cargo workspace：api / domain / infra）。
- 关系数据库：PostgreSQL（唯一主库）。
- 缓存与限流：Redis（01 / 05 未接入缓存，列表/详情直接读库，下架即时生效 ≤5s；05 上传并发以数据库上传任务约束）。
- 素材存储：OSS（05 已实现 V1 签名直传凭据、HEAD/前缀读取与清理；未配置环境变量时上传接口明确返回 503 `OSS_NOT_CONFIGURED`；01 通过 `AssetGateway` 调用 05 真实实现）。
- 前端形态：PC Web 管理后台（固定 1440，不做响应式）+ 微信小程序（375）；原生 App 未立项。

## 2. Cargo workspace 结构

```text
Cargo.toml                  workspace 根（resolver = "2"）
crates/
  api/                      shop-api：Axum 路由、鉴权适配、DTO 处理、shop-api / migrate 二进制
  domain/                   shop-domain：01 领域类型、校验规则、外部契约 trait（无框架依赖）
  infra/                    shop-infra：SQLx 数据访问、事务服务、网关桩与系统时钟
migrations/                 PostgreSQL 迁移（成对 up/down）
docs/product/               冻结产品文档 23 份（原样，未修改）
.env.example                配置样例（仅占位符）
.github/workflows/ci.yml    CI：fmt / clippy / migrate / test（含 PostgreSQL 17 service）
```

### 2.1 分层与依赖方向

- `shop-domain`：01 商品、05 素材、08 库存、09 设置、02 用户、03 订单、04 分销员、06 装修、10 营销与 07 数据分析模块实体/DTO、业务校验、状态规则辅助、外部契约 trait（`InventoryGateway` / `AssetGateway` / `OssGateway` / `WechatGateway` / `OrderInventoryGateway` / `PaymentGateway` / `MarketingGateway` / `CommissionGateway` / `DistributorResolver` / `OrderAlertGateway` / `DistributionShareGateway` / `DistributionAlertGateway` / `CouponGateway` / `NotificationGateway` / `OperationLogGateway` / `AnalyticsCache` / `AnalyticsAlertGateway` / `Clock`）；不依赖 axum / sqlx / tokio。
- `shop-infra`：依赖 `shop-domain`；`product` 模块实现分类、商品、规格 SKU、定时任务、小程序查询；`inventory` 模块实现 08 台账/流水/入库/出库/盘点/内部契约与真实 `SqlInventoryGateway`；`asset` 模块实现 05 分组/上传/列表/编辑/删除/选择器/引用与真实 `SqlAssetGateway`；`oss` 模块实现 OSS V1 签名与对象访问；`user` 模块实现 02 登录/换绑/资料/流水/后台/内部记账/归档与微信适配层；`order` 模块实现 03 地址簿、下单/支付/退款/售后/发货/取消、定时任务与支付/10/04 适配层；`distribution` 模块实现 04 佣金规则、分销员与关系、佣金快照/流水/回冲/结算、提现与微信分享参数适配；`decoration` 模块实现 06 微页面/导航/主题/店铺/条款与优惠券启用态适配；`marketing` 模块实现 10 会员等级与成长值、积分规则与兑换、优惠券、弹窗广告、社区审核与 03/06 契约网关；`analytics` 模块实现 07 只读聚合、T+1 跑批/对账/归档、角色数据范围、异步导出与签名下载。
- `shop-api`：依赖 `shop-domain` 与 `shop-infra`；提供 HTTP 路由、后台 `Principal` 与 C 端 `MpUser` / 服务凭证鉴权适配、错误映射与二进制入口。
- 05 素材、08 库存、09 设置、02 用户、03 订单、04 分销员、06 装修、10 营销与 07 数据分析模块均已实现（见 §10、§9、§11、§12、§13、§14、§15、§16、§17）。

## 3. 01 商品模块实现

### 3.1 数据表与迁移

迁移文件：

- 正向：[migrations/20261224093000_create_product_module.up.sql](migrations/20261224093000_create_product_module.up.sql)
- 回退：[migrations/20261224093000_create_product_module.down.sql](migrations/20261224093000_create_product_module.down.sql)

表（仅 01 范围）：

| 表 | 说明 |
| --- | --- |
| `category` | 一二级同表；`parent_id/level/sort_no/status/image_url/image_asset_id`；软删与审计字段 |
| `product` | SPU 编码、名称、末级分类、主图/轮播（URL + asset_id）、富文本、状态机、定时、价格区间冗余、`sku_count`、`exclude_member_discount`、版本号、软删与审计；含 `schedule_failed_at` / `schedule_fail_reason` |
| `spec_group` | 商品规格项（≤3），软删与审计 |
| `spec_value` | 规格值（每项 1–20），软删与审计 |
| `sku` | 编码、整数分价格、`initial_stock`（仅草稿初始库存输入，非可用库存）、`spec_text`、软删与审计 |
| `sku_spec_value` | SKU 与规格值关系，联合主键 `(sku_id, spec_value_id)` |

关键约束/索引：

- `uk_product_spu_code (spu_code)`、`uk_sku_code (code)`：不附加 `deleted_at IS NULL`，软删后仍占用、不复用。
- `uk_category_name ON category (COALESCE(parent_id, 0), name) WHERE deleted_at IS NULL`：修复 PostgreSQL 唯一索引对 NULL `parent_id` 不判重的问题，保证一级/二级同级均不重名。
- `idx_category_parent`、`idx_product_category_status`、`idx_product_updated`、`idx_product_published`、`idx_product_schedule`、`idx_sku_product`、`idx_sku_spec_value_value`。
- 01 不建任何库存余额/流水字段；`sku.initial_stock` 仅为提交 08 初始入库前的草稿输入值。

迁移执行与回退：

- 迁移专用入口：`MIGRATION_DATABASE_URL=... cargo run --bin migrate`（`sqlx::migrate!("../../migrations")`）。
- 回退脚本按外键逆序删除 6 张表；已在本地 PostgreSQL 17 验证 up → down → up 及测试内 down → up。
- 应用运行账号仅需 DML；迁移账号需 DDL，两者通过 `DATABASE_URL` / `MIGRATION_DATABASE_URL` 分离。
- 并发建索引（D11）：含 `CREATE INDEX CONCURRENTLY` 的 `.up.sql` 第一字节即 `-- no-transaction`（无 BOM/空行/前置注释），且单文件仅一条 DDL（多语句同一 simple query 会被 PostgreSQL 包进隐式事务块而报错）；对应 `.down.sql` 按仓库约定用普通 `DROP INDEX IF EXISTS`。性能优化第一批（2026-12-29）新增两条索引迁移（首批只建不删旧索引，回滚以代码回退为主，回退代码后保留新索引无功能影响；`migrations/README.md` 同步补登 7 个历史遗漏版本并登记本批两条）：
  - `migrations/20261229120000_perf_orders_user_id_index.up.sql`：`CREATE INDEX CONCURRENTLY idx_orders_user_id_desc ON orders (user_id, id DESC);`
  - `migrations/20261229120100_perf_log_created_id_index.up.sql`：`CREATE INDEX CONCURRENTLY idx_log_created_id ON operation_log (created_at DESC, id DESC);`（不删旧 `idx_log_created (created_at DESC)`）。
- 性能优化第二批 2-1（2026-12-30）新增库存流水排序索引迁移（`20261229120200` 与方案 A 第二步获批的 `20261229120300`），保留全部既有索引（`idx_ledger_created`、`idx_ledger_sku_created`、`idx_inventory_ledger_biz_time`、`idx_ledger_doc`、主键与幂等唯一索引均不删）：
  - `migrations/20261229120200_perf_inventory_ledger_created_id_index.up.sql`：`CREATE INDEX CONCURRENTLY idx_inventory_ledger_created_id ON inventory_ledger (created_at DESC, id DESC);`（第 1 字节即 `-- no-transaction`、无 BOM、LF 换行、文件内仅此一条 DDL）。
  - `migrations/20261229120300_perf_inventory_ledger_sku_created_id_index.up.sql`：`CREATE INDEX CONCURRENTLY idx_inventory_ledger_sku_created_id ON inventory_ledger (sku_id, created_at DESC, id DESC);`（第 1 字节即 `-- no-transaction`、无 BOM、LF 换行、单文件仅此一条 DDL；`sku_id` 等值前缀 + `(created_at DESC, id DESC)` 尾部排序列，供 `sku_id` 过滤同时消除排序与 COUNT 回表）。
  - 该版本回退方式与限制（本机隔离库 PG 17.12 实测）：对应 `.down.sql` 按本批指定仅一条 `DROP INDEX CONCURRENTLY IF EXISTS idx_inventory_ledger_created_id;`，**首字节为 `D`，不带 `-- no-transaction` 头**。sqlx 0.8.6 以 `sql.starts_with("-- no-transaction")` 判定免事务，因此 `sqlx::migrate!().undo(&pool, ...)`（`Migrator::undo`）会把它放进显式事务执行，PostgreSQL 必报 `DROP INDEX CONCURRENTLY cannot run inside a transaction block`（实测 SQLSTATE **`25001`**、`routine=PreventInTransactionBlock`）；`Migrator::undo(&pool, 20261229120100)` 实测返回 `ExecuteMigration(Database(PgDatabaseError { code: "25001", ... }), 20261229120200)`，失败回滚后台账 `22` 行与索引均保持原样。显式 `BEGIN; DROP INDEX CONCURRENTLY ...;` 经 `psql -v ON_ERROR_STOP=1` 亦实测报错退出（exit 3）、索引保留。同时，手工在 autocommit 会话执行 down SQL 不会删除 `_sqlx_migrations` 台账行：实测手工删除索引后直接重跑 `cargo run --bin migrate` 返回 `migrations applied`（no-op）但**不会补建索引**。因此回滚以代码回退为主（回退代码后保留本索引不影响旧逻辑正确性）；若经审批必须物理回退，顺序须为：① 先在非事务 autocommit 会话单条执行 down SQL（`DROP INDEX CONCURRENTLY IF EXISTS ...`）；② 确认 `pg_indexes` 中该索引已删除后，再执行 `DELETE FROM _sqlx_migrations WHERE version = 20261229120200;` 清理台账行（**不可颠倒顺序**——若先删台账行而 down 未执行/失败，索引仍在，重跑 `migrate` 会因 `CREATE INDEX CONCURRENTLY` 未带 `IF NOT EXISTS` 报 `42P07 relation already exists`）；处理后核对 `pg_indexes`、`pg_index.indisvalid` 与台账一致。完整恢复闭环已在本机按 `up → autocommit down → 删台账行 → migrate 重新 up` 实测通过。`20261229120300` 的 `.down.sql` 同样仅一条 `DROP INDEX CONCURRENTLY IF EXISTS idx_inventory_ledger_sku_created_id;`（无 `-- no-transaction` 头），具有完全相同的 `Migrator::undo` 事务包装 `25001` 限制、autocommit down 不动台账的 no-op 陷阱与逆序 `42P07` 风险，物理回退须按完全相同顺序执行：① autocommit 单条执行 `20261229120300` down SQL → ② 确认 `idx_inventory_ledger_sku_created_id` 已从 `pg_indexes` 消失 → ③ `DELETE FROM _sqlx_migrations WHERE version = 20261229120300;` → ④ 需要恢复时再执行 `migrate`（多条回退按版本倒序处理；若同时回退 `20261229120200` 与 `20261229120300`，依次按上述闭环清理，确认两索引均删除后再删对应台账行）。
- `CREATE INDEX CONCURRENTLY` 失败处置与台账人工核对（D11，已在本机隔离库实测演练）：`no-transaction` 迁移先执行 SQL、成功后才写入 `_sqlx_migrations`，两者不在同一事务。若失败发生在 CIC 首次提交前（如初始加锁即 `lock_timeout`），事务整体回滚、无残留索引；若失败发生在建索引提交后（如等待旧事务快照/锁超时、取消、连接中断），可能残留 `pg_index.indisvalid = false` 的无效索引（不被查询使用，但 `indisready` 可能为 `true` 且占用索引名），而 `_sqlx_migrations` 无该版本记录，直接重跑同名 `CREATE INDEX CONCURRENTLY`（未带 `IF NOT EXISTS`）会报 `42P07 relation ... already exists`：
  1. 先查实际索引与台账（默认 schema 为 `public`，其他部署按查询出的 `nspname` 核对）：`SELECT n.nspname, c.relname AS index_name, t.relname AS table_name, i.indisvalid, i.indisready FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid JOIN pg_namespace n ON n.oid = c.relnamespace JOIN pg_class t ON t.oid = i.indrelid WHERE c.relname IN ('idx_orders_user_id_desc', 'idx_log_created_id', 'idx_inventory_ledger_created_id', 'idx_inventory_ledger_sku_created_id');`，并用 `SELECT indexname, indexdef FROM pg_indexes WHERE indexname IN ('idx_orders_user_id_desc', 'idx_log_created_id', 'idx_inventory_ledger_created_id', 'idx_inventory_ledger_sku_created_id');` 核对定义与所属表；再查 `SELECT version, description, success FROM _sqlx_migrations WHERE version IN (20261229120000, 20261229120100, 20261229120200, 20261229120300);`。
  2. 残留无效索引（`indisvalid = false`）且台账无对应版本：在非事务 autocommit 会话逐条执行 `DROP INDEX CONCURRENTLY IF EXISTS <nspname>.<index_name>;`（如 `DROP INDEX CONCURRENTLY IF EXISTS public.idx_orders_user_id_desc;`；`DROP INDEX CONCURRENTLY` 同样不能在显式事务块或多语句 simple query 中执行），确认 `pg_indexes` 中该索引已消失后重跑 `MIGRATION_DATABASE_URL=... cargo run --bin migrate` 即可恢复（`indisvalid = true` 且台账补齐）。
  3. 台账与实际索引不一致的人工核对与处置（不能只凭 `migrate` 输出 `migrations applied` 判断索引已存在）：
     - 台账已有 `success = true` 记录，但 `pg_indexes` 无该索引或 `indisvalid = false`（如人工误删或异常后误清索引）：单纯重跑 `migrate` 是 **no-op，不会补建索引**（已实测确认）。须先清理残留无效索引，再由迁移负责人二选一处理并复核：① 在 autocommit 下手工执行对应 `.up.sql` 中完全一致的 `CREATE INDEX CONCURRENTLY` DDL 补建（台账 `checksum` 对应 SQL 文件不变，补建后 `migrate` 正常通过）；② 经负责人审批后删除该版本 `_sqlx_migrations` 行、确认无残留索引，再重跑 `migrate` 由迁移重建并登记。处理后均须确认 `indisvalid = true` 且 `migrate` 幂等通过。
     - `pg_indexes` 有该索引且 `indisvalid = true`、`indexdef` 与 `.up.sql` 完全一致，但台账无记录（如索引 SQL 成功而台账写入前断连）：不得直接重跑 `migrate`（会报 `already exists`）；最简干净路径是在 autocommit 下执行 `DROP INDEX CONCURRENTLY IF EXISTS <nspname>.<index_name>;` 删除该孤儿索引后重跑 `migrate`，由迁移统一重建并登记台账（若改用手工补登 `_sqlx_migrations`，须使用迁移文件真实 `checksum` 并复核，禁止随意填值）。

### 3.2 接口清单

鉴权适配：09 设置模块已实现（见 §11.2），原 `x-operator-id` / `x-permissions` 请求头适配已移除，统一改为 `Authorization: Bearer <会话令牌>` 真实会话鉴权；伪造请求头失效。写操作要求对应权限点，无权限返回 `403 {"code":"FORBIDDEN"}`。

后台分类（写需 `product:write`，读需已认证）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/admin/categories` | 一二级同表扁平列表（一级后紧跟其二级），含排序、启停、分类图、商品数 |
| POST | `/admin/categories` | 新建一级/二级分类；新分类必须提供分类图（asset_id 或 URL） |
| PATCH | `/admin/categories/{id}` | 编辑名称、排序值、状态、分类图 |
| DELETE | `/admin/categories/{id}` | 软删；有未删除子级或有未删除商品时 409 阻止 |
| POST | `/admin/categories/{id}/move` | `{"direction":"up"|"down"}` 同级移动；一级整组移动 |

后台商品：

| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| GET | `/admin/products` | 已认证 | 筛选：`keyword`（名称/SPU 模糊）、`name`、`spu_code`、`category_id`、`status`、`updated_from`、`updated_to`、`deleted`、`page`、`page_size`；默认 `updated_at DESC` |
| POST | `/admin/products` | `product:write` | 新建草稿；支持规格/SKU、初始库存、素材、`exclude_member_discount` |
| POST | `/admin/products/spu-code/generate` | `product:write` | 生成 `SPU-YYYYMMDD-NNN`（含软删占用顺延） |
| GET | `/admin/products/{id}` | 已认证 | 详情（含规格、SKU、可用库存、价格区间、定时失败标记、只读标记） |
| PATCH | `/admin/products/{id}` | `product:write` | 草稿增量保存；`version` 乐观锁，冲突 409 `VERSION_CONFLICT` |
| DELETE | `/admin/products/{id}` | `product:write` | 仅草稿/已下架可软删；上架中 409；不级联删 SKU |
| POST | `/admin/products/{id}/publish` | `product:write` | 上架校验（BR-PRD-04）；已上架再调 409 `商品已上架` |
| POST | `/admin/products/{id}/off-sale` | `product:write` | 下架即时生效 |
| POST | `/admin/products/{id}/schedule` | `product:schedule` | 设置/覆盖定时上下架（时间须晚于当前 5 分钟以上） |
| DELETE | `/admin/products/{id}/schedule` | `product:schedule` | 取消定时任务 |
| POST | `/admin/products/batch/publish` | `product:write` | 批量上架：`product_ids`（别名 `ids`）1–100 个，超限 400 `BATCH_LIMIT`；逐条返回 `success/code/message`，允许部分成功；写 1 条 `product.batch_publish` 审计 |
| POST | `/admin/products/batch/off-sale` | `product:write` | 批量下架：同上，逐条校验当前已上架；写 1 条 `product.batch_off_sale` 审计 |
| POST | `/admin/products/batch/schedule` | `product:schedule` | 批量设置同一定时动作/生效时间；逐条按当前状态校验，非法项返回原因而非整批失败；写 1 条 `product.batch_schedule.{on_sale\|off_sale}` 审计 |
| DELETE | `/admin/products/batch/schedule` | `product:schedule` | 批量取消定时任务（请求体 `product_ids`）；已存在商品幂等成功；写 1 条 `product.batch_schedule.cancel` 审计 |
| POST | `/admin/products/{id}/skus/generate-codes` | `product:write` | 为缺失编码的 SKU 批量生成 `SKU-YYYYMMDD-NNN` |

小程序（公开只读，无缓存直读库）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/mp/categories` | 启用的一级导轨 + 启用二级宫格；缺失分类图返回 `image_url: null` + `image_placeholder: true` |
| GET | `/mp/products` | `category_id`、`keyword`（仅名称，`%`/`_` 字面转义）、`sort`（`comprehensive`/`price_asc`/`price_desc`/`sales_desc`/`sales_asc`/`sales`；销量新值与 legacy `sales` 口径见 §44）、`page`（默认 1）、`page_size`（默认 20，最大 100）；仅已上架未删除 |
| GET | `/mp/products/{id}` | 详情含规格值售罄标记、SKU 可用库存/可售/售罄；已下架返回 409 `PRODUCT_OFF_SALE`（`商品已下架`）；草稿/已删除 404 |

其他：`GET /healthz` 返回 `{"status":"ok"}`。

### 3.3 外部依赖适配层（未联通桩）

| Trait | 冻结契约 / 方法 | 本地桩 | 行为 |
| --- | --- | --- | --- |
| `InventoryGateway` | 08 `POST /internal/inventory/initial-stock`：`product_id + sku_id + qty + idempotency_key`，幂等键 `initial:{product_id}`；另有 `available_stock(sku_ids)` 只读 | 默认：`SqlInventoryGateway`（08 真实实现，同库进程内调用）；仅测试显式注入 `UnconnectedInventoryGateway` | 真实实现：`initial_stock` 写 08 初始入库单/余额/`initial` 流水，`available_stock` 读 08 `on_hand - locked`，`is_connected=true`；`shop-api` 默认不再使用未联通桩。未联通桩仅在 01 桩单测中显式构造，返回 `NotConnected`，不写库存、不伪造成功 |
| `AssetGateway` | 05 选择器/引用：只保存 `asset_id` 与素材服务返回的 URL；`resolve` + `register_reference` / `unregister_reference` / `sync_references`（`POST/DELETE /internal/assets/references`） | 默认：`SqlAssetGateway`（05 真实实现，同库进程内调用）；仅测试显式注入 `UnconnectedAssetGateway` | 真实实现读取 `asset` 表校验规格与软删状态，原子同步引用集合；素材已软删返回 409 `ASSET_DELETED`；`shop-api` 默认不再使用未联通桩，`UnconnectedAssetGateway` 仅保留为显式测试替身 |
| `NotificationGateway` | 站内消息（创建人 + 商品管理员） | `UnconnectedNotificationGateway` | 返回 `NotConnected`；定时失败仍完成状态/任务/标签落库，通知失败只记告警日志 |
| `OperationLogGateway` | 操作日志（操作人、动作、前后值） | `TracingOperationLogGateway` | 仅写 `tracing::info!`；持久化操作日志归 09，未实现 |
| `Clock` | 当前时间 | `SystemClock` | 测试注入固定时钟 `2026-12-19T02:00:00Z`（北京时间 10:00） |

定时任务：`shop-api` 启动后每 30s 调用 `execute_due_schedules(Utc::now())`；执行使用 `FOR UPDATE SKIP LOCKED` + 清空任务保证同商品同动作只生效一次；并发执行时被跳过的行由持锁执行者完成，若持锁事务回滚则该行保留 `scheduled_action/scheduled_at` 由下一轮补偿，不重复执行也不丢执行；上架校验失败保持原状态、清空任务、写 `schedule_failed_at/reason` 并向创建人与管理员发通知。

### 3.4 实现口径与文档偏差（已确认（2026-12-24））

状态：已确认（2026-12-24），以下 13 项内容按现实现保留。

冻结文档存在以下不一致或空缺，本次按验收断言与可执行性实现，未修改冻结文档：

1. **草稿不完整字段**：AC-N-03（仅填名称保存草稿成功）与 AC-N-04（生成 SKU 价格为空）同 §5.3/§5.5「必填」冲突。实现为草稿允许 `spu_code/category_id/main_image_url/detail_html` 及 `sku.code/price_cents` 为空，上架时按 BR-PRD-04 强制完整。
2. **轮播图上架要求**：BR-PRD-02 写轮播 1–9 张，但 BR-PRD-04 与 AC-N-06 上架前置未列轮播。实现为保存时最多 9 张、上架允许 0 张（有则 1–9）。
3. **分类图必填与历史为空**：§5.2 标 `image_url` 必填，A5/BR-CAT-09 允许历史分类为空。实现为 DB 可空、新建分类强制提供、更新可选。
4. **定时失败落库字段**：Q-07/BR-PRD-12 要求「定时失败」标签与失败原因，但 §5.3 无字段。新增 `schedule_failed_at`、`schedule_fail_reason` 两列；手动上架/下架/删除/重新设置定时会清空挂起任务或失败标记。
5. **一级分类唯一索引**：§5.6 `UNIQUE(parent_id, name)` 在 PostgreSQL 中 NULL 不判重，无法阻止一级重名。改用 `COALESCE(parent_id, 0)` 表达式唯一索引。
6. **SPU 生成序号**：AC-N-17 示例「当日再生成得到 -002」；实现按库内当日已有编码（含软删）最大值 +1，不预留未保存的生成结果（保存第一件后再次生成得到 -002）。
7. **详情图 asset_id**：§5.3 无详情图 asset_id 字段，P01-MED-03 的详情图素材引用未落 01 表；主图、轮播、分类图的 `asset_id` 与引用已实现。富文本详情按 HTML 保存。
8. **价格排序**：BR-MP-07 写「最低可售 SKU 价格」。08 已联通（注入实现）时按可用库存 > 0 的 SKU 最低价排序；全部售罄或 08 未联通时退回 `price_min_cents`。
9. **初始库存提交时机**：BR-SKU-05 写「提交商品时」，AC-N-25 为「保存商品」。实现为草稿保存/更新时若首次填写 `initial_stock > 0` 即调用 `initial-stock`（幂等键 `initial:{product_id}`），失败则回滚本次保存；`qty=0` 不调用。
10. **只读边界**：SPU 编码在 `published_at IS NOT NULL` 或 `on_sale` 时只读；规格值与 SKU 编码仅 `on_sale` 时只读（BR-SKU-07 明确「改规格需先下架」）。
11. **编码日期时区**：SPU/SKU 生成日期按 Asia/Shanghai（+08:00）。
12. **图片校验**：服务端对请求或 05 返回的 `width/height/size_bytes/mime` 做 1:1、尺寸、大小、格式校验；01 不实现 OSS 直传与 HEAD 校验（归 05）。
13. **权限/日志/消息归属**：09 鉴权与操作日志、02/09 站内消息未实现，分别以请求头适配与 trait 桩隔离，不能直接作为生产鉴权。

补充（F-01 修复）：草稿 SKU 若 `initial_stock` 为空或 0（从未提交过初始库存），规格变更移除该 SKU 时不查询 08；非草稿 SKU 或 `initial_stock > 0`（已有初始入库）的草稿 SKU 仍按原规则查询 08，未联通返回 503、有可用库存返回 409。

## 4. 配置与密钥

- 配置样例：[.env.example](.env.example)，仅占位符；`.env` 及 `.env.*`（除 `.env.example`）已忽略。生产严格校验、必需变量与失败行为见 §21.2。
- `APP_ENV`：白名单仅 `development` / `test` / `production`（未设置或空值按 `development`）；其他值（如拼写 `prod`）启动即失败并列出合法值；`production` 下四个适配器变量任一为 `mock` 启动失败并打印变量名。非生产保持既有 mock/开发兜底行为。
- 连接池参数（§18）：`DATABASE_MAX_CONNECTIONS`（默认 10，clamp 1–64）、`DATABASE_ACQUIRE_TIMEOUT_SECS`（默认 3，clamp 1–30）、`DATABASE_CONNECT_TIMEOUT_SECS`（默认 5，clamp 1–30）。
- 09 设置配置：`PHONE_ENCRYPTION_KEY`（手机号密文 AES-256-GCM 密钥，64 位 hex 或 base64 32 字节；生产必配且禁止回退代码内 dev 常量，非生产未设置时使用开发兜底值并每次启动打印含「该密钥泄漏即数据可解密」的警告）、`SERVICE_API_TOKEN`（内部接口静态服务凭证，生产必配；非生产未配置时内部接口 503）、可选 Argon2id 参数 `PASSWORD_HASH_MEMORY_KIB`（默认 19456）、`PASSWORD_HASH_ITERATIONS`（默认 2）、`PASSWORD_HASH_PARALLELISM`（默认 1）。
- 05 OSS 配置：`OSS_ENDPOINT`、`OSS_BUCKET`、`OSS_ACCESS_KEY_ID`、`OSS_ACCESS_KEY_SECRET` 必填（生产启动即校验，缺失/非法启动失败；非生产缺一即视为未配置，上传接口返回 503 `OSS_NOT_CONFIGURED`）；可选 `OSS_PUBLIC_BASE_URL`（原图公开访问基地址，默认由 bucket + endpoint 构造）、`OSS_REQUEST_TIMEOUT_SECS`（默认 10）。
- 03 订单配置：`WECHAT_PAY_ADAPTER`（`real` 默认 / `mock` 仅非生产生效；生产设为 `mock` 启动失败）、`WECHAT_PAY_MCH_ID`、`WECHAT_PAY_APP_ID`（缺省回退 `WECHAT_APP_ID`）、`WECHAT_PAY_MCH_SERIAL_NO`、`WECHAT_PAY_PRIVATE_KEY`（PEM 内容或文件路径）、`WECHAT_PAY_API_V3_KEY`（32 字节）、`WECHAT_PAY_PLATFORM_PUBLIC_KEY`（PEM 内容或文件路径）、`WECHAT_PAY_NOTIFY_URL`、`WECHAT_PAY_API_BASE`（默认 `https://api.mch.weixin.qq.com`）、`WECHAT_PAY_REQUEST_TIMEOUT_SECS`（默认 10）；`MARKETING_ADAPTER`（缺省 `internal` 走进程内真实 10 网关；`http` 调 `MARKETING_API_BASE` 的 `/internal/marketing/*`；`mock` 仅非生产生效，生产设为 `mock` 启动失败，缺省当作 `internal`）/ `MARKETING_API_BASE` / `MARKETING_REQUEST_TIMEOUT_SECS`、`COMMISSION_ADAPTER` / `COMMISSION_API_BASE` / `COMMISSION_REQUEST_TIMEOUT_SECS`（默认 `http`，`mock` 仅非生产生效，HTTP 适配沿用 `SERVICE_API_TOKEN`）。10 营销补充表与接口见 §16。
- 07 数据分析配置：`ANALYTICS_CAL_VERSION`（默认 `v1`，可选）、`ANALYTICS_QUERY_TIMEOUT_MS`（默认 8000，可选）、`ANALYTICS_EXPORT_SIGNING_SECRET`（导出签名密钥；生产必填且禁止回退 `SERVICE_API_TOKEN`/代码内 dev 常量，非生产未设置时回退并在每次启动打印含「该密钥泄漏即数据可解密」的警告）。
- 缓存：`REDIS_URL`（`redis://` 连接串；生产启用缓存且启动必填并校验格式，非生产可选，未配置或不可达降级 `NoopCache`）。
- 测试读取 `TEST_DATABASE_URL` 或 `DATABASE_URL`；未设置时集成测试打印跳过提示并返回（CI 已配置 PostgreSQL 服务，不会跳过）。

## 5. CI 与本地检查

- CI：[.github/workflows/ci.yml](.github/workflows/ci.yml)，`push`/`pull_request` 到 `main` 执行：
  1. `cargo fmt --all -- --check`
  2. `cargo clippy --workspace --all-targets -- -D warnings`
  3. `cargo run --bin migrate`（PostgreSQL 17 service）
  4. `cargo test --workspace`
- 本地等价：

```bash
export DATABASE_URL=postgres://<user>:<password>@127.0.0.1:5432/<db>
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
MIGRATION_DATABASE_URL="$DATABASE_URL" cargo run --bin migrate
cargo test --workspace
```

- 依赖漏洞扫描与 SBOM 门禁见 §20（独立并行 job `security`，不改变上述 `rust` job 的 4 个步骤）。

## 6. 冻结文档入库

- 23 份冻结文档原样存于 `docs/product/`，未修改内容；01 实现未触碰 `docs/product/`。

## 7. 当前限制与未覆盖

- 02 用户后端已实现（见 §12）：微信平台接口为可配置适配层与测试替身，未在真实微信环境联调；10 营销积分入账/扣回通过 02 同事务内部方法（`internal_point_change_on` / `internal_point_debit_up_to_on`）联调，真实 04 业务联调未开始。
- 03 订单后端已实现（见 §13）：08 锁库/扣减/释放通过同库真实 `InventoryService` 内部契约进程内联调；微信支付 JSAPI 按官方 API v3 协议实现签名/验签/AES-GCM 解密与可配置适配层，**未与真实微信支付商户联调**；10 营销默认通过进程内真实 `MarketingContractGateway` 联调（见 §16），保留 `MARKETING_ADAPTER=http|mock` 适配；04 佣金通过可配置 HTTP/模拟适配层按契约调用，**04 模块尚未实现，真实业务联调未开始**；04 分销关系未实现，`distributor_id` 默认空。
- 07 数据分析后端已实现（见 §17）：只读聚合与 T+1 跑批/对账/归档；导出文件当前落 07 自有 `export_file` 表（未上传真实 OSS）、看板前端页面不在本次范围、跨分类订单在分类范围下的订单级与明细级归属差异等取舍见 §17.8。
- 06 装修后端已实现（见 §15），其素材引用通过 05 `SqlAssetGateway` 进程内真实联调（引用计数、被引用禁删 409、解除引用），优惠券引用通过 `MarketingCouponGateway` 接真实 10 券模板启用态（见 §16）；10 营销后端已实现（见 §16），广告图片与社区主题图片引用通过 05 `SqlAssetGateway` 进程内真实联调；09 设置后端、真实会话鉴权与操作日志已实现（见 §11），01/05/08/03/06/07/10 的 `OperationLogGateway` 在生产二进制由 `SqlOperationLogGateway` 落库（07 拒绝访问日志直接写 `operation_log`）。
- 08 库存后端已实现并与 01 `InventoryGateway`、03 `OrderInventoryGateway` 进程内联调（同一数据库）；03 内部接口缺少 `sku_id` 现返回 400（含字段级错误），满足 ORD-E-23。
- 05 素材后端已实现并与 01 `AssetGateway` 进程内联调（同一数据库）；真实 OSS Bucket 未联通验证（测试使用 `FakeOss`，真实适配的 V1 签名仅单测）；Redis 限流未接入（上传并发以 `upload_task` pending 记录 + 15 分钟凭据有效期判定）。
- 前端页面已在 `admin-web/` 与 `miniprogram/` 实现并完成本地自检（待独立验收）；05 素材/08 库存前端页面不在本次后端任务范围；微信开发者工具与真机未验证。
- 本模块自检不等于验收；独立复核与验收由质量负责人完成。

## 8. 前端（01 商品模块）运行与契约说明

### 8.1 目录与命令

- `admin-web/`：Vue 3.5 + TypeScript 5.7 + Vite 6，固定 1440 基线不做响应式：侧栏 200、1440 下主区 1240、内容区 1144；三档内容宽口径：`<1600` 内容 1144；`1600–1919` 上限 1600（1600→1336、1919→1600）；`≥1920` 上限 1728（1920→1656、1992 起满载 1728）。宽表在 `.tbl-wrap` 表内横滚并冻结左侧关键列；商品表 1440 表内横滚 74px（容器可用宽 1142px、表最小宽 1216px）为负责人确认口径。
  - 启动：`npm run dev:admin`（`http://localhost:5173/`）。
  - 深链：`#cat` 分类管理、`#list` 商品列表、`#edit`（可加 `?id=`）商品编辑、`#schedule` 商品列表并打开定时弹层、`#catmodal` 新建分类弹层、`#403` 无权限页；亦兼容 `#/admin/category`、`#/admin/product`、`#/admin/product/edit?id=`、`#/admin/403`。
  - 列表筛选与页码写入 URL query 并记录返回地址，编辑页返回时保留筛选分页状态。
- `miniprogram/`：原生微信小程序（WXML/WXSS/TS），源码在 `src/`，`npm run build --workspace=miniprogram` 用 `tsc` 编译 TS 并拷贝静态资源到 `miniprogram/dist/`。`project.config.json` 配置 `miniprogramRoot: "dist/"`、`appid: touristappid`（本地联调需在开发者工具勾选不校验合法域名；生产须替换正式 appid 与 HTTPS 域名）。
  - 小程序页面：`pages/category/index`（M1）、`pages/product/list`（M2）、`pages/product/detail`（M3 + 选规格弹层 M4）。
  - 本地请求基地址：`miniprogram/src/config.ts` 的 `API_BASE_URL`（默认 `http://127.0.0.1:8080`），仅依赖 `/mp/*` 公开接口。
- 375 WXML/WXSS 浏览器模拟预览：`npm run dev:mp-preview`（`http://localhost:5174/`）。直接加载 `miniprogram/src` 的 WXML/WXSS 与页面 TS 逻辑，通过 `wx.request` 适配层请求同源代理到 8080 的 `/mp/*`；深链支持 `#m1`–`#m4` 与 `#/pages/...`。该预览用于无 Linux 微信 IDE 环境下的渲染与交互自检，**不替代微信开发者工具或真机验收**。预览工具栏的「异常注入」与「演示售罄夹具」仅作用于预览适配层，不进入产品代码。

### 8.2 接口、鉴权与构建代理

- 仅调用 TECH §3.2 已合入的 `/admin/*` 与 `/mp/*`，不修改 Rust 业务代码。
- 09 鉴权未上线，后台通过 Vite dev/preview 的 `server.proxy` / `preview.proxy` 将 `/admin`、`/mp`、`/healthz` 同源转发到 `http://127.0.0.1:8080`（避免后端未配置 CORS 导致浏览器跨域失败；生产应由网关同源反代）。后台请求携带本地适配头 `x-operator-id`、`x-permissions`；顶栏侧栏可切换「商品运营 / 客服只读 / 排期专员」预设角色验证服务端鉴权。
- 写操作在请求加载后禁重复提交；`product:write` / `product:schedule` 写接口返回 403 时全局跳转 `#403` 无权限页并展示服务端 `message`/`code`，支持一键切回运营身份。并发版本冲突展示 `VERSION_CONFLICT` 并提供刷新最新版本按钮。
- 金额一律从整数分格式化（`formatCents` / `formatPriceRange` 两位小数、千分位、`tabular-nums`）；价格录入通过字符串整数解析转分，拒绝三位小数、0、负数与超 ¥9,999,999.99 值；全站仅内联/本地 SVG 线性图标，无 emoji，字号限定在 34/28/22/17/15/13/12/11 及 9.5/9。

### 8.3 05 / 08 未联通桩与后端边界（前端不改 Rust）

- **05 素材选择器 / OSS 直传**：弹层内显式预留「打开素材选择器」按钮与「未联通」标签，点击展示 `ASSET_SERVICE_NOT_CONNECTED` 说明，不返回假 `asset_id`、不伪造上传成功；同时提供契约允许的 `ImageInput.url` 录入通道与本地文件尺寸/大小/格式预校验（本地校验通过后明确提示 OSS 未联通无法上传）。
- **08 初始库存与可用库存**：接口返回 `inventory_connected=false`、`available_stock/stock_total/sold_out` 为 `null` 时，后台与小程序均显示「— / 库存未联通 / 库存待 08 联通」，绝不把 null 当作 0 库存伪造售罄。初始库存填 >0 保存时调用真实保存接口，服务端返回 503 `INVENTORY_NOT_CONNECTED` 并回滚，前端如实展示回滚文案。
- **后端限制记录（供后端/负责人后续决策，前端未改 Rust）**：
  1. （F-01 已修复）此前 08 未联通时 `rebuild_specs` 无法回读库存而拒绝任何 SKU 移除（503 `INVENTORY_NOT_CONNECTED`）。现对从未提交初始库存（`initial_stock` 为空/0）的草稿 SKU 移除不查询 08，「先仅名称保存草稿 → 再添加规格保存」可正常完成；非草稿或已提交过初始库存的 SKU 仍按原规则校验 08。
  2. `ProductUpdateRequest.skus[].price_cents` 为 `None/null` 时后端视为「不修改」而非清空为 null；前端在已保存价格被清空时本地阻断并提示输入新价格，避免界面空值与库内旧值不一致。
  3. `/admin/categories` 一级分类的 `product_count` 仅统计直接挂在一级的商品（业务上一级不挂商品故常为 0）；后台表格一级行展示「自身 + 二级子类商品数合计」与 MP/商品计数口径保持一致。
- 自检命令：根目录 `npm run lint`、`npm run typecheck`、`npm test`（Vitest 18 项纯逻辑用例）、`npm run build`；在 8080 后端、5173 后台、5174 预览均已启动并执行过 `node e2e/seed-demo.mjs` 后运行 `node e2e/verify.mjs`（31 项端到端检查与 1440 / 375 截图输出至 `artifacts/`）。微信开发者工具模拟器、扫码与真机均未验证（当前环境无微信 IDE 与真机签名条件）。

## 9. 08 库存模块实现

### 9.1 数据表与迁移

- 正向：[migrations/20261224120000_create_inventory_module.up.sql](migrations/20261224120000_create_inventory_module.up.sql)
- 回退：[migrations/20261224120000_create_inventory_module.down.sql](migrations/20261224120000_create_inventory_module.down.sql)
- 独立时间戳 `20261224120000`，未修改 01 迁移。

表（10 张，含 1 张实现辅助表）：

| 表 | 说明 |
| --- | --- |
| `inventory_balance` | `sku_id` 主键；`on_hand`、`locked`、`version`、`updated_at`；`ck_inventory_on_hand (on_hand >= 0)`、`ck_inventory_locked (locked >= 0 AND locked <= on_hand)` |
| `inventory_ledger` | 只追加流水；`biz_type in/out/gain/loss/lock/unlock/deduct/initial`、带符号 `change_qty`、在库/锁定前后值、`doc_type/doc_no`、`operator_id/operator_name`；`uk_inventory_ledger_idem (idempotency_key)` 唯一；`idx_ledger_sku_created`、`idx_ledger_doc`、`idx_ledger_created`、`idx_inventory_ledger_biz_time`，以及性能优化第二批 2-1 新增 `idx_inventory_ledger_created_id (created_at DESC, id DESC)`（迁移 `20261229120200`）与方案 A 第二步 `idx_inventory_ledger_sku_created_id (sku_id, created_at DESC, id DESC)`（迁移 `20261229120300`），旧索引全部保留 |
| `stock_in_order` / `stock_in_item` | 入库单及明细；`uk_in_doc_no` 唯一；`uk_stock_in_initial_source (source_id) WHERE source_type='initial'` 保证每商品 1 张初始入库单；`uk_in_item_order_sku` 保证同一商品同 SKU 明细唯一；`qty > 0` |
| `stock_out_order` / `stock_out_item` | 出库单及明细；`uk_out_doc_no` 唯一；`reason in ('other','sample','damage','internal_use')`；`qty > 0` |
| `stocktake_order` / `stocktake_item` | 盘点单及明细；`uk_cnt_doc_no` 唯一；`scope in ('all','category','sku')`；`actual_qty >= 0`、`diff_qty = actual_qty - snapshot_qty` 约束；`uk_cnt_item_order_sku` |
| `stocktake_draft_sku` | 盘点草稿锁表，`sku_id` 主键（全盘 / 分类 / 单 SKU 草稿统一写锁，冲突 409 `STOCKTAKE_DRAFT_EXISTS`） |
| `inventory_doc_seq` | 实现辅助表（`prefix + seq_date` 主键，`last_seq`），保证同日单据号连续且草稿删除/清理后不复用（Q-02）；不属于业务数据 |

迁移验证：本地 PostgreSQL 17.12 执行 up → down → up 成功，`cargo run --bin migrate` 在全新库记录 `20261224120000 create inventory module success=t`；集成测试 `inventory_migration_down_then_up_reversible` 覆盖 down → up。

### 9.2 接口清单

鉴权已切换为 09 真实会话（见 §11.2）：后台读接口需 `inventory:read`；写接口分别需 `inventory:in` / `inventory:out` / `inventory:stocktake`；内部接口改用 `x-service-token` 服务凭证（环境变量 `SERVICE_API_TOKEN`），不走用户会话。

库存余额列表 `list_balances`（2026-12-29 性能优化第一批④ COUNT 按需 JOIN；2026-12-30 性能优化第二批 2-1 summary 单槽缓存）：COUNT 按 WHERE 列依赖按需 JOIN（`keyword` 非空需 `JOIN product p`；`category_id` 需 `JOIN product p` + `LEFT JOIN category c`；`stock_status` trim 后非空且非 `all` 需 `LEFT JOIN inventory_balance b`；WHERE 引用别名保证均已 JOIN），分页 SELECT 仍保持原 4 表 FROM/WHERE 与字段顺序，过滤结果、`total` 与分页数据严格一致。`load_summary` 仍为全局口径（不受筛选影响）。自 2026-12-30 起全局 `summary` 加进程内单槽缓存 `SummaryCache`（挂在 `InventoryService` 实例字段上，容量 1，TTL 固定 10 秒）：
- **并发与双重检查**：未命中/过期时先检查短临界区缓存（`std::sync::Mutex<Option<(Instant, InventorySummary)>>`，不跨 `.await` 持锁；锁中毒统一用 `.lock().unwrap_or_else(|e| e.into_inner())` 毒锁恢复，单次 panic 不会导致后续请求全部 panic），再进入 `tokio::sync::Mutex<()>` 单飞回源锁，拿锁后二次检查 TTL（双重检查），并发冷启动/同时过期只触发一次 `load_summary` SQL；TTL 判定为 `now - stored_at < 10s`（恰好 `10s` 视为过期回源）。
- **池连接占用边界（05 P2-2 整改后）**：`list_balances` 实时 COUNT 与分页 SELECT 在一条 acquire 的池连接上执行，查询完成后**先 `drop(conn)` 归还连接再调用 `summary_cache.get_or_load`**；`get_or_load` 命中缓存槽直接返回（summary 0 连接占用），未命中/过期者等待 `refresh_lock` 期间**也不持有任何池连接**，仅获得单飞锁且二次检查仍未命中的回源者在 `loader` 闭包内临时 `self.pool.acquire()` 取连接执行 `load_summary` 并写槽（`max_connections=1` 极窄池下分页连接已先释放，loader 重新 acquire 不会死锁）。热缓存 32 并发实测池 acquire 计数恰为 32 次（无 summary 连接获取），冷缓存 32 并发恰为 33 次（32 次 COUNT/items + 1 次单飞 loader），4 连接小池跑完后 `num_idle` 全部归还无泄漏。
- **失效与滞后口径**：纯 **TTL 到期惰性失效**——库存入库/出库/盘点/锁定等写操作**不主动失效**本缓存，进程重启自然清空；因此同一进程内缓存命中期间（含不同筛选参数共享同一全局 summary 槽）`summary` 可能滞后于最新库存，**最长滞后约 10 秒**；`items`、`total`、`has_more` 与分页每次实时查询，流水 `COUNT(*)` 也保持实时不缓存。多实例部署时各进程实例各自维护本地缓存，跨实例 `summary` 也可能存在最长约 10 秒偏差。
- **回源失败**：不写入缓存、也不返回已过期的旧 summary，直接把数据库错误（含 loader 内 `pool.acquire()` 失败）返回给调用方；下次请求会再次尝试回源。
- **SQL 条数**：缓存命中时每请求由 3 条 SQL 降为 2 条（COUNT + 分页 SELECT），冷回源或 TTL 过期回源时为 3 条（COUNT + 分页 SELECT + summary）。

库存流水列表 `list_ledger`（2026-12-30 性能优化第二批 2-1 排序调整 + 经 CTO 拍板的选项 1 延迟关联回退修法）：分页 SELECT 按延迟关联（deferred join）结构编写——内层子查询 `SELECT l.id, l.created_at FROM inventory_ledger l WHERE l.created_at >= $cutoff ...（原 push_ledger_filters 筛选条件不变）ORDER BY l.created_at DESC, l.id DESC LIMIT $page_size OFFSET $offset` 只做窄列过滤、排序与分页定位；外层 `... ) AS page JOIN inventory_ledger l ON l.id = page.id LEFT JOIN sku s ON s.id = l.sku_id LEFT JOIN product p ON p.id = s.product_id ORDER BY l.created_at DESC, l.id DESC` 按主键 `id` 回表（`id` 为 `BIGSERIAL PRIMARY KEY`，回表严格 1:1 不增行不丢行）并保留原 `sku`/`product` 两个 `LEFT JOIN` 与原 17 个 SELECT 字段/别名（含 `sku_code`/`product_name`/`spec_text` 可空列与字段顺序不变），外层对页内 `page_size` 行按同一 `ORDER BY l.created_at DESC, l.id DESC` 输出。实时 `COUNT(*)` SQL、`total`、`has_more`（`offset + items.len() < total`）、`retention_notice`（`from < cutoff || to < cutoff` 时为 `"仅保留近 2 年"`，否则不返回该字段）与参数绑定顺序完全不变。排序等价性：任一相同 `created_at`（同一微秒）分组内新排序按 `id DESC` 排列，与旧 `ORDER BY l.id DESC` 组内相对顺序严格一致；跨不同时间戳按 `created_at DESC, id DESC` 排序（业务正常写入 `id` 与 `created_at` 同向单调时全局行序与旧 `id DESC` 完全一致；若历史/人工写入导致 `id` 与 `created_at` 不同向，跨时间戳先后次序按新口径 `created_at` 优先）。索引 `idx_inventory_ledger_created_id (created_at DESC, id DESC)`（迁移 `20261229120200`）供默认与时间窗内层按新排序范围定位，索引 `idx_inventory_ledger_sku_created_id (sku_id, created_at DESC, id DESC)`（迁移 `20261229120300`）供 `sku_id` 过滤内层 Index Only Scan 有序定位与 COUNT Index Only Scan 免回表；PG `plan_cache_mode=auto` 下不同查询是否使用 generic 计划由 generic 与 custom 成本比较决定。**05 P1 整改后**：分页 SELECT 调用 `select_qb.build_query_as::<LedgerJoinRow>().persistent(false).fetch_all(...)`——sqlx 0.8.6 对 `persistent(false)` 使用未命名语句（`StatementId::UNNAMED`）执行且**不写入 `cache_statement`**（`get_or_prepare` 仅 `persistent==true` 才查/写缓存，但非持久查询从不落缓存，新进程连接上该 SQL 不会命中持久语句），在默认 `plan_cache_mode=auto` 下**每次执行均按本次绑定参数生成 custom plan**，不再缓存 generic plan，消除持久语句切换并缓存 generic 计划后退化到全表 Seq Scan（最坏 64–95ms）或 Bitmap 全扫的风险；流水实时 `COUNT(*)`（`build_query_scalar()`）保持默认 `persistent(true)` 语句缓存不变。逐场景实测与规划开销见下段及「05 复核四项整改」小节。**部署基线与上线检查项**：`.persistent(false)` 消除的是默认 `plan_cache_mode=auto` 下缓存 generic 翻转的风险；若有人显式 `SET plan_cache_mode=force_generic_plan`，未命名语句同样会退化为 `Seq Scan on inventory_ledger` + Hash Join，05 复验（`QUALITY.md` §22）实测首页/20 万/50 万页客户端 p50 约 **98 / 106 / 118ms**；因此部署基线**禁止**对该库设置该 GUC（含 `SET`、连接串 `options` / `PGOPTIONS`、`ALTER DATABASE` / `ALTER ROLE ... SET plan_cache_mode` 持久默认值），并列入上线检查项（核验 SQL 见本节「05 复核四项整改」小节口径事实 2）。

**性能第二批 2-1 实测摘要（2026-12-30 本机隔离 `perf21-pg` PG 17.12、1,000,000 行流水、`shared_buffers=128MB`、表堆 142MB/全索引 172MB、`work_mem=4MB` 未调大、非超管运行角色 `perf21_app`；方案 A 各轮原始数据为当时开发自检实测。05 随后对 `8c1f68e` 独立复核结论为「有条件通过、无 P0」并列出 P1/P2-1/P2-2/P2-3 四项整改；03 已完成四项整改并自检门禁全过，整改结果见本节末「05 复核四项整改」小节，尚待 05 对新 HEAD 复验确认）：**
- **结果一致性、`retention_notice` 与 SQL 条数（选项 1 最新复测）**：25 个场景（首页/末页/越界页/深翻页/`sku_id`/`biz_type`/`from-to`/组合过滤/cutoff 边界/`doc_no`）做**三方对拍**：新跑改前二进制（`origin/main` `234b71d`）vs 改后选项 1 完整 JSON **不一致数 = 0**；新跑改前与此前存档 `before-capture.json` **0 差异**（证明数据集未变且场景参数精确还原）；改后 vs 存档 **0 差异**；两侧与独立 ground-truth SQL（`ORDER BY created_at DESC, id DESC`）逐行核对 `total`、`has_more` 与 17 字段 **mismatch 均为 0**。显式乱序/非连续 id 集成测试验证任一微秒分区内与旧 `ORDER BY id DESC` 组内顺序严格一致、跨页无重无漏，`pg_stat_statements` 确认实际发出延迟关联内层窄列+外层回表 SQL（断言已同步覆盖内外层结构）。`retention_notice` 触发条件与 `"仅保留近 2 年"` 文案、`== cutoff` 不触发边界不变。流水 SQL 条数前后均为**每请求 2 条业务 SQL**（`pg_stat_statements` 按类别统计 30 次请求 `count_calls=30`、`select_calls=30`，另有测试脚本自身 1 次 `SELECT pg_stat_statements_reset()` 调用被计入 `other_calls=1`，非业务 SQL）。
- **PG `plan_cache_mode=auto` 与计划形态说明**：PG 并非第 6 次执行必然切 generic plan——仅当 generic 成本不高于 custom 均值时才切换并缓存，否则持续使用 custom plan（每次 EXECUTE 重规划）。本轮实测：改前 `default_deep_page_200k/500k`、`sku_filter_deep`、`biz_type_initial_deep`、`from_to_14d_deep` 使用缓存 generic 计划（21/21），而 `default_first_page`、`sku_filter_first`、`from_to_14d_first` 保持 custom plan；改后选项 1 因新索引/延迟关联使 generic 成本不占优，`default_deep_page_200k/500k`、`biz_type_initial_deep`、`from_to_14d_deep` 转为 custom plan（21/21，`plan_ms` 约 0.35–0.70ms，已计入下方 `exec+plan` 列），`sku_filter_deep` 两侧 21/21 均为缓存 generic plan（`plan_ms` 0.01–0.04ms）。延迟关联后**外层 Sort 全部为页内 20 行的小内存 quicksort（Memory 约 28kB，无磁盘外排）**；内层索引选择依过滤条件与计划模式而定（并非全部场景直接命中新索引无 Sort：`biz_type_initial_deep` custom 内层走 `idx_inventory_ledger_biz_time` 扫描后内存排序约 1.94MB，`from_to` 深翻页消除改前 `external merge Disk: 20856kB` 外排，`sku_filter_deep` generic 内层走 `Bitmap Heap Scan` 全量 20,000 行 + `quicksort 1550kB`）。
- **选项 1 服务端纯执行时间（主口径）与客户端参考延迟**：服务端主口径用 **ABBA 四轮交错**（`before1 → after1 → after2 → before2` 背靠背，全程 `build_procs=0`）测 `PREPARE` + 8 次预热 `EXECUTE` 后 21 次 `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF) EXECUTE` 的 **`Execution Time` 中位数**（PG 后端纯执行器计时，不含 Planning Time、无逐行计时器开销；表取四轮两轮中位数均值），`exec+plan` 另计 Planning Time 中位数均值；同窗口普通 `EXECUTE` 30 次（`srv4`）与客户端 `list_ledger`（预热 20、测 100 取 p50，仅供参考）交叉印证。结果（单位 ms）：
  - `default_first_page`：服务端 exec **0.050 → 0.067**（exec+plan **0.24 → 0.32**，两侧均亚毫秒内存命中）；客户端 p50 19.95 → 21.54（差异主要在 COUNT 波动）。
  - `default_deep_page_200k`（offset 200,000）：服务端 exec **92.483 → 9.209**（exec+plan **92.54 → 9.73**；原非延迟关联曾回退至 111.66ms，选项 1 彻底消除并远快于基线）；客户端 p50 **87.47 → 30.38**。
  - `default_deep_page_500k`（offset 500,000）：服务端 exec **187.815 → 24.718**（exec+plan **187.87 → 25.28**；原非延迟关联 262.28ms 回退彻底消除）；客户端 p50 **188.81 → 43.05**（p95 233.3 → 63.6）。
  - `sku_filter_first`（`sku_filter_page1`）：服务端 SELECT exec **0.169 → 0.205**（两侧亚毫秒持平）；客户端 p50 41.04 → 50.56（受 COUNT 堆块缓存波动影响）。
  - **`sku_filter_deep`（`sku_id=21`, offset 9,980）在第一阶段（仅 `20261229120200` 索引、未含 `20261229120300`）曾显著高于基线（随后经下方方案 A 第二步新增 `20261229120300` 索引彻底修复，最终保留索引）**——服务端 SELECT exec 改前两轮 **3.908 / 3.729**（均值 3.819，与原基线 3.31ms 同量级）→ 改后两轮 **45.504 / 38.306**（均值 **41.905ms**，仍 >20ms，约基线 11–12 倍）；`exec+plan` 3.84 → 41.94ms；`srv4` 普通 EXECUTE 测量同向（3.57→51.01ms）；客户端参考 p50 **42.35 → 101.77ms**。根因：`idx_ledger_sku_created (sku_id, id)` 不含 `created_at` 列（既不能按新排序有序输出，也不能 Index Only 提供 `created_at`），generic plan 对 `rows=75` 的小行数误估（实际 `sku_id=21` 匹配 20,000 行）选了 `Bitmap Heap Scan` 按物理堆块顺序读全部 18,182 个堆块（低命中时 `read=18302`）+ `quicksort 1.55MB`；延迟关联消除了外层宽行多表 JOIN 放大（较非延迟关联的 51–59ms 进一步下降，且不再磁盘外排），但无法替代内层排序列索引。
  - `biz_type_initial_deep`：服务端 exec **78.976 → 10.841**（exec+plan **79.02 → 11.49**，内层走 `idx_inventory_ledger_biz_time`）；客户端 p50 **30.89 → 16.78**。
  - `from_to_14d_first` / `from_to_14d_deep`：服务端 exec 分别 **43.169 → 0.067**（exec+plan 43.66 → 0.31）与 **64.581 → 1.391**（exec+plan 64.62 → 1.74）；客户端 p50 **55.54 → 6.99** 与 **71.35 → 8.05**。`from_to_narrow_2h` 服务端 exec **1.023 → 0.067**。
  - COUNT 条数与延迟说明：COUNT SQL 与执行计划前后完全相同（默认全表/大范围为并行 `Finalize Aggregate`，`sku_id` 过滤为 `Aggregate` + `Bitmap Heap Scan` 扫描全部 20,000 行/18,182 堆块的 generic plan）；`sku_id` COUNT 实测在 33–47ms 间波动（如 `before1` 读 `hit=6834 read=11486`、`after1` `hit=0 read=18320`、`after2` `hit=5567 read=12753`），原因是前序深翻页扫描改变 128MB `shared_buffers` 驻留比例，非 COUNT 代码回归。
- **方案 A 第二步新增 `(sku_id, created_at DESC, id DESC)` 索引实测结论：命中且收益达标，正式保留迁移 `20261229120300`（索引 `idx_inventory_ledger_sku_created_id`）**。判定标准（CTO 拍板）为“generic plan 稳定选中且深页回到个位数毫秒、COUNT 明显下降则保留；否则撤掉”，实测**全部超额满足**，最终分支保留两条新索引（`20261229120200` 与 `20261229120300`），流水表现存索引共 **8 个**（原 6 个旧索引 + 主键/幂等索引全部保留）：
  - **迁移专项（`mig2-verify-summary.json`，非超管迁移角色 `perf21_migrator` `rolsuper=f`，故意把 `DATABASE_URL` 设为错误口令 URL 验证迁移只用 `MIGRATION_DATABASE_URL`）**：`migrations/README.md` 表格 **23 行 == 磁盘 23 个 `.up.sql` == 磁盘 23 个 `.down.sql`**；up 首字节 `-- no-transaction`、无 BOM、纯 LF、单条 CIC `CREATE INDEX CONCURRENTLY idx_inventory_ledger_sku_created_id ON inventory_ledger (sku_id, created_at DESC, id DESC);`；down 为单条 `DROP INDEX CONCURRENTLY IF EXISTS idx_inventory_ledger_sku_created_id;`（无 `-- no-transaction` 头）。① 空库全量 23 个 up exit=0，台账 23 个版本与磁盘版本集合 **1:1 完全一致**，`success` 全 `true`，索引 `indisvalid=t, indisready=t`，`pg_get_indexdef` = `CREATE INDEX idx_inventory_ledger_sku_created_id ON public.inventory_ledger USING btree (sku_id, created_at DESC, id DESC)`；② 幂等重跑 exit=0、台账仍 23、索引 `oid` 不变（未重建）；③ 在已应用前 22 个迁移的库上增量执行 `migrate` 只应用 `20261229120300`，22→23、索引建立且有效；④ `--single-transaction` 执行 down 实测报 **`ERROR: 25001: DROP INDEX CONCURRENTLY cannot run inside a transaction block`**（PG 17.12 `PreventInTransactionBlock`），回滚后索引仍在、台账仍 23；⑤ autocommit `psql -f down.sql` exit=0 后该索引从 `pg_indexes` 消失，其余 7 个索引全部保留（台账仍 23）；⑥ 紧接着直接重跑 `migrate` exit=0 但索引**仍缺失**（实证 no-op 陷阱同样存在）；⑦ 按 `autocommit down → 确认索引消失 → DELETE 台账行 version=20261229120300 → migrate` 闭环恢复后索引重建有效、台账回到 **23 并与磁盘版本 1:1**；⑧ 在 100 万行 `perf21_bench` 上经 `migrate.exe` 正式 CIC 增量构建实测 `execution_time` = **842,124,900 ns（约 0.842s）**，索引实测体积 **40,583,168 字节（约 38.70 MiB / 40.58 MB）**，有效且无无效索引。
  - **命中计划节点原文要点（`srv6-plans/`）**：`sku_filter_deep`（`sku_id=21, offset 9980`）在 B 态（有本索引）的 `auto` 与 `force_generic` 计划均为：`Limit (cost=0.43..26.80 rows=8 width=16) -> Index Only Scan using idx_inventory_ledger_sku_created_id on inventory_ledger l_1 (cost=0.42..1416.63 rows=75 width=16) (actual time=0.017..0.385 rows=10000 loops=1) / Index Cond: ((sku_id = $2) AND (created_at >= $1)) / Heap Fetches: 0`——**内层排序列由索引顺序天然提供、内层无 Sort、Index Only Scan 零堆回表（`Heap Fetches: 0`，扫描 10,000 条索引元组仅 `Buffers: shared hit=53`）**；计划最外层的 `Sort` 只是延迟关联对回表后的 **20 行**页结果按 `ORDER BY l.created_at DESC, l.id DESC` 排列的小内存 `Sort Method: quicksort Memory: 28kB`（`rows=20`，耗时 <0.05ms），绝非内层 1 万行重排。`sku_id` 过滤的 COUNT 同样为 `Aggregate -> Index Only Scan using idx_inventory_ledger_sku_created_id on inventory_ledger (Index Cond: ((sku_id = $2) AND (created_at >= $1)), Heap Fetches: 0)`（20,000 行仅 `Buffers: shared hit=102`），实现**零堆访问 Index Only Scan**。
  - **命中与收益实测（`srv6-sku-idx-summary.json`，1M 行同表仅切 `20261229120300` 索引有无：A 态 drop CIC 无该索引/台账 22，B 态官方 `migrate` 建该索引/台账 23；两侧跑完全相同的延迟关联 SELECT 与 COUNT SQL；ABBA `A1→B1→B2→A2` 四轮交错，每轮 8 预热 `EXECUTE` + 21 次 `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF) EXECUTE` 取纯后端 `Execution Time` 中位数，表取两轮中位均值；全程 `build_procs=0`）**：
    - **`auto`（sqlx 默认 `plan_cache_mode=auto` 稳态）SELECT 纯执行耗时**：`sku_filter_deep` A 两轮 **52.015 / 50.758ms**（均值 **51.386ms**，21/21 为缓存 generic plan 走 `idx_ledger_sku_created`+内层 Bitmap/Sort）→ B 两轮 **0.566 / 0.576ms**（均值 **0.571ms**，两轮 **21/21 使用缓存 generic plan 且 21/21 命中新索引**），**单场景收益 50.815ms，深页回到亚毫秒（0.57ms，比原 `id DESC` 基线 3.31ms 还快约 5.8 倍）**；`sku_filter_first` SELECT **0.191 → 0.072ms**（A 态 auto 下 generic 太贵而保持 custom `gen=0/0` 走 `idx_ledger_created` 亚毫秒，B 态因新索引使 generic 成本足够低，`auto` 在 21/21 中均稳定切换并命中新索引，进一步降到 0.072ms）。强制 generic（`force_generic_plan`）下验证 generic 计划本身：`sku_filter_deep` SELECT **52.531 → 0.660ms**（21/21 新索引）、`sku_filter_first` SELECT **51.330 → 0.116ms**（无索引时强制 generic 会选 Bitmap 全扫 51ms，有索引后 generic 直接走新索引 Index Only 0.12ms）。注：强制 generic 非线上行为，例如强制 generic 下 `default_first_page` 无论有无本索引都走 `idx_ledger_created` 全扫排序（64.5 vs 72.0ms，与本索引无关且均不碰本索引 `newIdx=0/21`），线上 `auto` 首页仍是 custom 亚毫秒（见回归表）。
    - **`sku_id` 过滤 COUNT 实测（本次主要收益之一，SQL 未改）**：纯执行耗时在 `sku_filter_deep` 组 **49.490 → 1.264ms**（降低 **48.23ms，约 39 倍**），在 `sku_filter_first` 组 **50.148 → 1.424ms**；强制 generic 口径 **50.946 → 1.332ms**（降低 **49.61ms**）。B 态两轮 21/21 均为 `Index Only Scan`、**`Heap Fetches` 中位数 = 0**（零回表），而 A 态为 `Bitmap Heap Scan` 扫 18,182 堆块。效果：`sku_filter_deep` 单请求服务端 SQL 合计（SELECT + COUNT，不含客户端网络）从 A 态约 **100.9ms**（且相对最初 `id DESC` 基线 COUNT~38–50ms + SELECT 3.31ms 约 42–53ms 也回退过）降至 B 态约 **1.84ms**（**比最初基线还快约 20 倍以上**）；`sku_filter_first` 服务端 SQL 合计从约 **50ms** 降至约 **1.3ms**。深页与 COUNT 收益均远超“收益不足 5ms 则撤回”的阈值。
  - **其它场景回归确认（未因新索引变差）**：在 `auto` 稳态下新索引对非 `sku_id` 场景的新索引命中次数均为 **0/21**（优化器完全不选它，计划索引与 A 态完全一致）：`default_first_page` exec **0.120 → 0.067ms**（均 custom `gen=0/0` 走 `idx_inventory_ledger_created_id`）；`default_deep_page_200k` **10.682 → 11.113ms**（两轮 A `10.998/10.366`、B `11.704/10.522`，同一 `idx_inventory_ledger_created_id` 计划，`exec+plan` 约 11.0→11.6ms 差异 <0.5ms 属内存/缓冲波动）；`default_deep_page_500k` **25.057 → 25.046ms**（持平）；`biz_type_initial_deep` **12.502 → 12.131ms**（同一 `idx_inventory_ledger_biz_time` custom 计划，略快）；`from_to_14d_first` **0.064 → 0.182ms**（同一计划，两侧均 <0.2ms 亚毫秒内存级，差值 0.12ms 无业务影响）；`from_to_14d_deep` **1.223 → 1.165ms**（同一计划略快）。`default_*` COUNT 仍走 `idx_ledger_created` 的 Index Only Scan（约 21ms）不变。无内层回退、无新增 Sort 开销。
  - **第二步保留后的代价与剩余边界（如实记录）**：新增索引占用 1M 行约 **40.58MB** 磁盘（比事前预估 30–45MB 上界略小），`inventory_ledger` 高频 INSERT 每行多维护一个二级索引（写放大与 WAL 增加，写吞吐下降未在本批压测范围内量化，生产全量写入压测如有需要另行批准）；CIC 在 1M 行耗时 0.842s，线上大表按行数放大须避峰执行；旧索引 `idx_ledger_sku_created` 按批要求保留未删（因此同一 `sku_id` 查询的多余候选索引仍存在，优化器在本场景稳定选新索引，未删旧索引保持回滚安全）。
- **`list_balances` summary 缓存实测**：单测 5 项验证 `10s-1ns` 命中、恰好 `10s` 过期回源；32 并发冷启动及慢回源期间错峰到达（双重检查）loader 均只调用 **1** 次；冷启动/过期后 loader 返回 `Err` 均**不写缓存**、过期失败返回 `Err` **不供过期旧值**、后续请求再次回源成功才写入；容量 1 单槽跨筛选上下文共享。集成测试在直改 DB `on_hand+500` 并新增 SKU 后验证 TTL 内 `summary` 保持旧值、`items`（`on_hand=600`）与 `total`（2→3）与分页实时，真实 `sleep(10.15s)` 后 `summary` 刷新。压测库真实墙钟验证：`t=0` 改库真值 `1,408,500→1,409,500`（SKU1 `8→1008`），`t=0.21/2.01/5.01/9.01/9.80s` `summary` 仍为 `1,408,500` 而 `items` 已为 `1008`，`t=10.408s` 起 `summary` 刷新为 `1,409,500`。32 并发冷启动 `pg_stat_statements` 实测：改前 5 轮每轮 summary SQL **32** 次（总 96 SQL/32 请求），改后 5 轮每轮 summary SQL **1** 次（总 **65** SQL/32 请求），5 轮返回 summary 完全一致。SQL 条数：冷回源前后均 **3** 条/请求；热缓存命中由 **3 降为 2** 条/请求，热中位延迟 `bal_default_p1` 6.011→3.046ms、`bal_low_stock_p1` 6.794→4.035ms、`bal_deep_p150` 8.098→4.475ms。
- **迁移与回落实测**（本段为首阶段仅含 `20261229120200`、共 22 个迁移时实测；第 23 个迁移 `20261229120300` 的迁移专项见上方方案 A 第二步小节）：迁移角色 `perf21_migrator`（`rolsuper=f`，与运行角色分离）在空库全量 22 个 up 一次通过、重跑幂等 no-op（测试故意将 `DATABASE_URL` 指向运行账号 URL，确认只使用 `MIGRATION_DATABASE_URL`）；100 万行表增量 `CREATE INDEX CONCURRENTLY` 实测 `execution_time` **1,365,548,800 ns（约 1.37s）**，`indisvalid=t, indisready=t`、`indoption="3 3"`（双列 DESC NULLS FIRST），全部旧索引保留。`Migrator::undo` 与显式 `BEGIN; ... COMMIT;` 执行 down 在 PG 17.12 实测报 SQLSTATE **`25001`**（非 `2D000`），失败回滚后数据、台账与索引无损；非事务 autocommit `psql -f down.sql` 连续两次成功（`IF EXISTS` 幂等）且不修改 `_sqlx_migrations`（此时直接重跑 `migrate` 为 no-op 不会补索引）。完整回退/重放顺序必须为：**autocommit 执行 down → 确认索引已删除 → 删除 `_sqlx_migrations` 对应行（version `20261229120200`）→ 执行 `migrate`**（若先删台账行而索引未删，重跑 up 会因无 `IF NOT EXISTS` 报 `42P07`）。
- **全量门禁实测（低磁盘参数 `CARGO_PROFILE_DEV_DEBUG=0`、`CARGO_PROFILE_DEV_STRIP=debuginfo`、`CARGO_BUILD_JOBS=4`，测试 `-j 4 --test-threads=4`，隔离库 `perf21_it` + `perf21-redis`）**：`cargo fmt --all -- --check` **exit=0**；`cargo clippy --workspace --all-targets --locked -- -D warnings` **exit=0**；`cargo test --workspace --locked --offline --no-fail-fast -j 4 -- --test-threads=4` 完整执行 36 个套件结果 **708 passed / 2 failed / 共 710**（`exit_code=101` 仅因基线同名 2 个失败），相对基线 `699 passed / 2 failed / 共 701` 净增 9 个通过（5 缓存单测 + 4 流水/缓存集成测试全过），2 个失败与基线**逐名一致**（`reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid` 与 `plt_x_production_missing_env_and_db_fails_startup`，均实测为 Windows `env_clear` 缺 `SystemRoot` 触发 Winsock `os error 10106`），`failed_tests_exactly_match_baseline=true`，其中 `inventory_tests` 套件 `36 passed; 0 failed`。**上述全量门禁已在最终保留 `20261229120300` 新索引的状态完整重跑通过**（最新结果：fmt 2.29s exit=0、clippy 24.75s exit=0、全量 `cargo test` 完整重跑 36 套件耗时 220.19s 得 **708 passed / 2 failed / 共 710**，`failed_tests_exactly_match_baseline=true`，`inventory_tests` 36/36 通过且其中已扩充断言验证测试 schema 内同时存在 `idx_inventory_ledger_sku_created_id`；选项 1 无 `120300` 索引时的上一轮 708/2 门禁记录留存于 `gate-summary-opt1.json` 与 `test-after-opt1.log`）。更早过程留痕：首轮 `run-final-gates.ps1` 曾跑出全量测试 708/2（r3），首轮 clippy 因新测试代码 1 处 `clippy::useless_vec`（`tie_ts = vec![...]`）报 101，改数组字面量后通过。本段为 05 复核前 r4（`8c1f68e`）门禁留痕（当时文件 `gate-summary.json`/`test-after.log`/`gate-clippy.log` 已归档为 `gate-summary-r4-skuidx.json`/`test-after-skuidx.log`/`gate-clippy-skuidx.log`）；整改后最新 `gate-summary.json` 结果见下方「05 复核四项整改」小节。
- **本机干扰、重跑与证据位置**：早期（12:42 前）首轮改前延迟因同机 `perf26` 并发跑编译测试作废重跑（`ab-rerun-load.jsonl`），12:42–12:47 窗口干净无编译/测试负载（`perf26-pg` CPU 0.00–0.01%，用户 ComfyUI 13:19:42 才启动，不在该窗口内）。14:27–14:35 的全量门禁重编译曾受外部 ComfyUI `python.exe`（PID 50796）占用约 72.4GB 提交内存影响触发系统 commit 配额耗尽（`os error 1455`，`commit-exhaustion-diag.json`），负责人关闭 ComfyUI 后系统 `CommitFree` 恢复至约 25GB。本轮选项 1 基准前，曾有一轮客户端背靠背基准起始时同机存在 4 个外部编译进程（`ab-v2-load.jsonl` 记录 `build_procs=4`）故客户端数字仅作参考；随后 **ABBA 服务端纯后端计时复核全程 `build_procs=0`**（`srv5-abba-load.jsonl`，桌面 Chrome/IDE 背景 CPU 约 7–29%），且用 PG 后端内部 `Execution Time` 与 `srv4` 普通 `EXECUTE` 双口径交叉验证一致。临时基准示例 `crates/api/examples/`、改前临时源码导出目录与改前 target 目录均已删除，不留多余构建产物副本。完整证据在工作树外 `C:\My_Project_Leo\TraeStage3\wt\evidence\perf-2-1\`：`PERF-2-1-EVIDENCE-SUMMARY.md`（总汇总与早期根因/选项 1 前对比）、`srv5-abba-parsed-clean.json` 与 `srv5-raw/`（选项 1 ABBA 服务端纯执行时间、Planning Time、generic 计划占比与完整 EXPLAIN 计划）、`srv5-abba-load.jsonl`、`capture-comparison-v2.json` 与 `capture-before-v2.json`/`capture-after-v2.json`/`before-capture.json`（25 场景三方对拍）、`bench-before-v2.json`/`bench-after-v2.json` 与 `srv4-summary.json`（客户端参考延迟、业务 SQL 条数与普通 EXECUTE 对比）、`ab-v2-load.jsonl`、`mig-verify-summary.json`、`after-ttl-wallclock.json`、`gate-summary.json` 与 `gate-summary-r3-uselessvec.json`、`test-after.log`/`test-after-r3.log`/`test-baseline.log`。方案 A 第二步（`20261229120300`）专项证据：`mig2-verify-summary.json`/`mig2-verify.log`、`srv6-sku-idx-summary.json` 与 `srv6-plans/`/`srv6-raw/`、`srv6-load.jsonl`（15:42:29–15:47:03 全程 `build_procs=0`，背景 CPU 7.7–30.4% 为桌面进程）、`capture-with-skuidx.json`/`capture-opt1-no-skuidx.json` 与 `capture-comparison-skuidx.json`（25 场景真实 `InventoryService::list_ledger` 在有/无新索引两态采集并与 `origin/main` 存档四方深度 JSON 对拍 **0 差异**、四份独立 ground-truth 核对均 **0 差异**）；对拍用临时示例 `crates/api/examples/perf21_cap25b.rs` 已在采集后立即删除，未入提交。

**05 独立复核四项整改（复核对象 `8c1f68e`，05 结论「有条件通过、无 P0」；03 已完成整改与自检门禁，待 05 独立复验确认）：**
- **P1 风险定位（generic 计划形态与触发条件、最坏值 64ms 来源）**：在 `persistent=true` 持久语句缓存下，PG 为命名预备语句维护 `CachedPlan`，一旦 `plan_cache_mode=auto` 比较 generic 成本不高于 custom 均值（或统计信息/行数误估变化使成本翻转），连接后续执行会持续复用已缓存 generic plan 且 `plans` 不再增长（`pg_stat_statements` 实测 `auto` 下 `sku_filter_first` 与 `sku_filter_deep` 在 A 侧 60 次执行 `plans/calls = 0/60`，即全部走缓存 generic）。本次 `PREPARE`+8 预热+21 次 `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF) EXECUTE` 探测（`prepare-cache-summary.json`）实测缓存 generic 形态：
  - `auto` 当前统计下 `default_*`/`from_to`/`biz_type_initial_deep` 仍为 `0/21` generic（custom plan），`sku_filter_first`/`sku_filter_deep` 为 `21/21` generic（内层 `Index Only Scan using idx_inventory_ledger_sku_created_id` `Heap Fetches: 0`）。
  - 强制 generic 下 `default_first_page` **21/21 选 `Seq Scan on inventory_ledger`（全扫 1,000,000 行）+ Hash Join + 外层 20 行 Sort**，`Execution Time` 中位 **70.124ms**（与 05 报告最坏 **64ms**、历史 `srv6` A 态 **64.482ms** 同源）；`default_deep_page_200k` **79.657ms**（`auto` custom 9.777ms，`seq_scan` 21/21）；`default_deep_page_500k` **94.541ms**（`auto` custom 24.421ms，`seq_scan` 21/21）；`biz_type_initial_deep` generic 改走 `idx_ledger_created` 大范围扫描 **42.595ms**（`auto` custom 走 `idx_inventory_ledger_biz_time` 13.557ms）。即 generic 一旦在统计/参数分布漂移后被选中缓存，单页最坏可放大到 64–95ms。
- **P1 选优实现与口径事实**：
  - **采用方案**：仅 `list_ledger` 分页 SELECT 改 `.persistent(false)`，COUNT 保持 `persistent(true)`。不采用连接池全局 `statement_cache_capacity(0)`（会让 COUNT 与 `list_balances` 等所有查询失去语句缓存，COUNT 每请求多一次重规划与 Parse/Describe 往返）；也不必回退延迟关联或撤销 `20261229120300` 索引。实测 P1 **可行且收益明确，予以保留不回退**。
  - **口径事实 1（EXPLAIN 与真实执行缓存路径不同）**：PG `EXPLAIN ANALYZE SELECT ...` 直接为 EXPLAIN 重新生成 custom plan（不经 `CachedPlan`，参数被内联为字面量），故单看 EXPLAIN 文本看不到缓存 generic 的 `$1` 标记；P1 验证因此同时使用：① 真实 `InventoryService::list_ledger` 普通查询的 `pg_stat_statements` 非 EXPLAIN 执行器耗时（`exec_time`）与规划耗时（`track_planning=on` 下 `total_plan_time`/`plans`）；② `PREPARE+EXECUTE` 的 `EXPLAIN EXECUTE`（真实命名预备语句缓存路径）看 generic 树与耗时；③ sqlx `.persistent(false)` 执行 `EXPLAIN` 看每次 custom 计划树与 `Planning Time`。
  - **口径事实 2（非默认 `force_generic_plan` GUC 的作用范围与上线检查项）**：`SET plan_cache_mode=force_generic_plan` 是管理员强制 GUC，PG 对未命名语句 `Bind` 的当次执行也会按其强制生成 generic plan（开发实测强制 GUC 下 B 侧 `default_first_page` SELECT 服务端 exec 约 82ms）。`.persistent(false)` 在**默认 `plan_cache_mode=auto`（sqlx 与线上默认，本库实测 `SHOW plan_cache_mode=auto`）**下保证每次 custom plan，不承诺覆盖管理员显式 `SET force_generic_plan` 的强制语义。补充 05 复验（§22）端到端实测：显式 `force_generic_plan` 下未命名语句同样退化为 **`Seq Scan on inventory_ledger` + Hash Join**，首页/20 万/50 万页客户端 p50 约 **98 / 106 / 118ms**。**上线检查项（部署基线禁止项）**：禁止对本库设置 `plan_cache_mode=force_generic_plan`（含连接串 `options` 如 `options=-c plan_cache_mode=force_generic_plan`、环境变量 `PGOPTIONS`、会话 `SET`、库/角色级 `ALTER DATABASE` / `ALTER ROLE ... SET plan_cache_mode` 持久默认值）；上线与发布前检查 SQL：`SELECT setting FROM pg_settings WHERE name = 'plan_cache_mode';`（须为 `auto`），以及 `SELECT d.datname, s.setrole, s.setconfig FROM pg_db_role_setting s LEFT JOIN pg_database d ON d.oid = s.setdatabase WHERE array_to_string(s.setconfig, ',') LIKE '%plan_cache_mode=%';`（须返回 **0 行**；同时人工/脚本核对部署连接串与环境变量不含 `plan_cache_mode` 覆盖）。
- **P1 ABBA 前后实测（默认 `auto`，真实 `InventoryService::list_ledger` 普通查询，`pg_stat_statements` 服务端计时，`track_planning=on`；每场景专用 `max_connections=1` 池先预热 12 次再测 60 次取 `total_time/60`，按 `A1(persistent=true)→B1(persistent=false)→B2(persistent=false)→A2(persistent=true)` 四腿背靠背，`build_procs=0`，背景桌面 CPU 约 20–30%；下表 `A`/`B` 为两轮均值 ms）**：
  | 场景 | A SELECT exec | B SELECT exec | A plan | B plan | A plan+exec | B plan+exec | Δ plan+exec | A COUNT plan+exec | B COUNT plan+exec | A 客户端 p50 | B 客户端 p50 | `plans/60` A vs B |
  | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
  | `default_first_page` | 0.090 | 0.098 | 0.412 | 0.539 | 0.501 | 0.637 | +0.135 | 22.049 | 22.597 | 24.241 | 25.249 | 60/60 vs 60/60 |
  | `default_deep_page_200k` | 7.817 | 7.792 | 0.432 | 0.442 | 8.249 | 8.234 | -0.015 | 22.050 | 22.077 | 33.628 | 34.299 | 60/60 vs 60/60 |
  | `default_deep_page_500k` | 21.456 | 20.695 | 0.476 | 0.472 | 21.932 | 21.167 | -0.765 | 22.090 | 21.303 | 45.884 | 46.566 | 60/60 vs 60/60 |
  | `sku_filter_first` | 0.144 | 0.127 | 0.000 | 0.533 | 0.144 | 0.660 | +0.516 | 1.221 | 1.231 | 3.916 | 5.295 | **0/0 vs 60/60** |
  | `sku_filter_deep` | 0.599 | 0.624 | 0.000 | 0.478 | 0.599 | 1.101 | +0.503 | 1.041 | 1.192 | 4.372 | 6.113 | **0/0 vs 60/60** |
  | `biz_type_initial_deep` | 14.193 | 19.919 | 0.504 | 0.690 | 14.698 | 20.607 | +5.909 | 12.318 | 12.768 | 16.366 | 28.088 | 60/60 vs 60/60 |
  | `from_to_14d_first` | 0.137 | 0.110 | 0.469 | 0.597 | 0.606 | 0.706 | +0.100 | 22.065 | 22.610 | 25.630 | 26.694 | 60/60 vs 60/60 |
  | `from_to_14d_deep` | 1.046 | 0.998 | 0.524 | 0.571 | 1.570 | 1.569 | -0.001 | 22.050 | 21.803 | 25.111 | 26.246 | 60/60 vs 60/60 |

  - **计划形态核对（B 侧 sqlx `.persistent(false)` 实际执行的 custom plan，`p1-plans/B1,B2/*.np_custom.plan.txt`）**：`default_first_page`、`200k`、`500k`、`sku_filter_first`、`sku_filter_deep`、`from_to_14d_*` 内层全部为 **`Index Only Scan` 且 `Heap Fetches: 0`**（默认与 `from_to` 走 `idx_inventory_ledger_created_id`，`sku_id` 走 `idx_inventory_ledger_sku_created_id`；`200k`/`500k` 内层仅顺索引扫描 200,020/500,020 个索引元组后 `Limit` 停住，内层零 Sort），外层主键 `id` 回表仅 20 行 + `sku`/`product` 主键 `LEFT JOIN` 20 次，最外层 `Sort` 仅 **20 行 `quicksort Memory: 28kB`**；10 个场景全部 `seq_scan_ledger=0`、`disk_sort=0`（无磁盘外排）。`biz_type_initial_deep` 内层与 A 的 custom 完全一致（`idx_inventory_ledger_biz_time` Bitmap Heap Scan + 约 20,000 行内存 `quicksort Memory: 1940kB`，非磁盘外排，属延迟关联既有 custom 形态）。`biz_type_initial_deep` 的 B 两轮分别为 `B1=14.415ms`（与 A `14.221/14.193ms` 持平）与 `B2=25.422ms`（离群高值：`p1-abba/load.jsonl` 显示该腿前后宿主可用物理内存从 2.44GB 突增到 4.27GB，存在外部进程退出/内存释放背景活动），故如实并列两轮而非只取均值掩盖波动。COUNT 计划不变（默认 `idx_ledger_created` Index Only Scan 无 Sort 约 21–22ms；`sku_id` `idx_inventory_ledger_sku_created_id` Index Only Scan `Heap Fetches: 0` 约 1.0–1.2ms，`PREPARE auto` COUNT `generic` 树同样无内层 Sort，前端代码未改 COUNT 缓存），前后 `plan+exec` 差异在缓冲/背景噪声范围内，**无退化**。
  - **每次规划开销是否可接受**：sqlx `.persistent(false)` `EXPLAIN` 的 `Planning Time` 中位实测 **0.177–0.602ms**（预期区间 0.3–0.7ms 内）；非 EXPLAIN 真实服务端每次规划均值中，原本已 custom 的 7 个场景 B−A 增量约 **-0.04～+0.13ms**（A 在这些场景本来就 60/60 每次规划，B 同样每次规划，仅多一次 Parse/Describe 网络往返使客户端 p50 增约 0.6–1.2ms），原本走缓存 generic 的 `sku_filter_first`/`sku_filter_deep` 各新增规划 **+0.533/+0.478ms**（恰在预期 0.3–0.7ms 内，使 SELECT 服务端 `plan+exec` 仅从 0.14/0.60ms 变为 0.66/1.10ms，客户端 `list_ledger` p50 约 3.9→5.3ms / 4.4→6.1ms，仍处个位数毫秒，同时换来了在默认 `auto` 下 60/60 固定 custom plan、不受统计漂移后 generic 缓存翻转影响的确定性）。**结论：额外规划开销明确且可控，收益大于成本，P1 保留不回退**。
- **P2-1 扩展硬依赖修复与验证**：`inventory_tests.rs` 的 `perf21_ledger_same_microsecond_order_and_ground_truth_across_pages` 改为通过 `pg_catalog.pg_extension e JOIN pg_catalog.pg_namespace n` 查 `extname='pg_stat_statements'` 的真实 schema 名并双引号限定视图名（避免 `to_regclass('pg_stat_statements')` 在 `TestEnv` `search_path=<test_schema>` 下误判）；扩展缺失时跳过该 `pg_stat_statements` SQL 观测断言并 `eprintln!` 输出明确 `SKIP ...` 说明，`pg_indexes` 系统目录断言保留不变。实测：① 本机已装扩展库中扩展断言照常执行且通过（`.persistent(false)` 的未命名扩展协议语句仍被 `pg_stat_statements` 记录，LIKE 匹配成立）；② 在本机 `perf21-pg` 新建临时库 `perf21_noext`（`pg_extension` 中 `pg_stat_statements` 数为 0、`to_regclass('public.pg_stat_statements')` 为 NULL）运行 `inventory_tests` 全部 5 个 `perf21_` 测试：**5 passed / 0 failed**、输出 SKIP 说明、日志无 `42P01`，测后 `perf21_noext` 已删除（证据 `p2-noext-verification.json`、`p2-noext-tests.log`）。
- **P2-2 池连接释放与 P2-3 毒锁恢复验证**：
  - P2-2：`list_balances` 在 COUNT/items 后 `drop(conn)` 再进入 `get_or_load`，loader 内 acquire 连接回源。并发单次回源与失败不供旧值语义由既有单测（32 并发单次 loader、错峰双重检查、失败不缓存不供旧值）全部通过保持，并新增单测 `perf21_summary_cache_loader_pool_acquire_error_not_cached_and_recovers` 验证 loader 内真实 `pool.acquire()` 失败返回 `Err`、不写槽、后续恢复可写。新增集成测试 `perf21_summary_cache_releases_page_conn_and_never_holds_conn_on_hit`（专用 `max_connections=4` 预热池 + `before_acquire` 确定性计数，不依赖 sleep 计时）：冷缓存 32 并发 acquire 次数恰为 **33**（32 次 COUNT/items + 1 次单飞 loader；旧实现为 32 且各等待者持有连接）且完成后 4 连接全部归还；热缓存 32 并发（半默认半 `keyword` 过滤共享全局 summary）acquire 次数恰为 **32**（summary 0 次 acquire）且各请求 `items`/`total` 按自身过滤实时返回；TTL 内直改库 `on_hand+11` 后命中仍只 acquire **1** 次且 `items[0].on_hand=51` 实时、`summary.on_hand_total=100` 仍为缓存值；另用 `max_connections=1` 极窄池跑 16 并发冷请求在超时保护内全部成功返回且无死锁（`perf21_it` 实测通过）。
  - P2-3：`SummaryCache` 两处 `slot.lock()` 全部改为 `.lock().unwrap_or_else(|e| e.into_inner())`。新增 2 个毒锁单测：`perf21_summary_cache_poisoned_slot_loads_hits_errors_and_recovers`（线程持锁 panic 使槽 `is_poisoned=true` 后，冷启动回源写槽、TTL 内命中不调用 loader、过期回源失败仍返回 `Err` 不供旧值、再下次成功恢复全链路不 panic）与 `perf21_summary_cache_poisoned_slot_recovers_preexisting_cached_value`（先写缓存再注毒，毒锁内原有缓存数据可正常读出且不触发回源）。两测试均用 `Arc` 跨线程无 `unsafe` 注入，join 断言 panic 已发生，后续全部断言通过。
- **整改后 25 场景对拍与最终门禁（在同一最终 `.rs` 源码上跑完）**：
  - 25 场景对拍：P1 改后二进制 `--capture-only` 与 `before-capture.json` **25/25 完整 JSON 0 差异**、独立 ground-truth SQL 核对 **0 失败**（`retention_notice` 触发与文案含在其中）；ABBA 四腿（A1/B1/B2/A2）内置 capture 检查也全部 `mismatched_count=0`、`ground_truth_failures=0`。临时基准示例源码已从工作树删除，未入提交。
  - 门禁：沿用低磁盘参数（`DEBUG=0`、`STRIP=debuginfo`、`CARGO_BUILD_JOBS=4`、测试 `-j 4 --test-threads=4`）与隔离库 `perf21_it`/`perf21-redis`：`cargo fmt --all -- --check` **exit=0**（2.90s）；`cargo clippy --workspace --all-targets --locked -- -D warnings` **exit=0**（24.39s）；`cargo test --workspace --locked --offline --no-fail-fast -j 4 -- --test-threads=4` 36 个套件 **712 passed / 2 failed / ignored 0 / 共 714**（耗时 231.31s，`exit_code=101` 仅因基线 2 个 `os error 10106` 失败），`failed_tests_exactly_match_baseline=true`。较 r4 `708` 净增 **4** 个通过全为新增测试（3 单测 + 1 集成测试），其中 `inventory_tests` **37 passed / 0 failed**（18.71s）、`shop-infra` 单测 **78 passed / 0 failed**（0.86s）。证据 `gate-summary.json`（副本 `gate-summary-05fix.json`）、`gate-clippy.log`、`test-after.log`。

后台接口：

| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| GET | `/admin/inventory/balances` | `inventory:read` | 库存台账；`keyword`（商品名/SPU/SKU 编码，`%`/`_` 字面转义）、`category_id`（含一级下二级）、`stock_status`（`all`/`in_stock`/`zero_stock`/`low_stock`，阈值固定 10）、`page`、`page_size`；返回 `items/total/has_more/summary`，可用 = 在库 − 锁定，未建余额行的 SKU 展示 0/零库存；汇总含 SKU 数、在库/锁定/可用总量、低库存数、零库存数；`summary` 为进程内单槽缓存（TTL 10 秒、惰性到期、不主动失效，缓存期内最长滞后约 10s），`items/total/has_more` 实时 |
| GET | `/admin/inventory/ledger` | `inventory:read` | 库存流水；`sku_id`、`biz_type`、`doc_no`、`from`、`to`、`page`、`page_size`；始终限制 `created_at >= now - 730 天`，分页排序 `created_at DESC, id DESC`（分页 SELECT 采用内层 `(id, created_at)` 窄列定位 + 外层主键回表延迟关联且 `.persistent(false)` 每次 custom plan，配索引 `idx_inventory_ledger_created_id` 与 `idx_inventory_ledger_sku_created_id`（后者覆盖 `sku_id` 过滤排序与 COUNT 免回表），`total`/流水 COUNT 实时且 COUNT 保留语句缓存；查询窗口早于保留期时返回 `retention_notice = "仅保留近 2 年"` |
| GET | `/admin/inventory/in` | `inventory:read` | 入库单列表；`doc_no`、`status`、`source_type`、`from`、`to`、分页 |
| POST | `/admin/inventory/in` | `inventory:in` | 新建入库草稿；自动生成 `RK+YYYYMMDD+3 位`；明细至少 1 行、数量 1–99999、同单 SKU 不重复；校验 SKU 未删除 |
| GET | `/admin/inventory/in/{id}` | `inventory:read` | 入库单详情 |
| PATCH | `/admin/inventory/in/{id}` | `inventory:in` | 编辑草稿备注/明细；已提交 409 `DOC_NOT_DRAFT` |
| DELETE | `/admin/inventory/in/{id}` | `inventory:in` | 删除草稿；已提交 409 `DOC_NOT_DRAFT`；单号不复用 |
| POST | `/admin/inventory/in/{id}/submit` | `inventory:in` | 提交入库：单事务锁余额行（按 `sku_id` 升序）→ 在库 + qty → 写 `in` 流水 → 单据提交；重复提交返回原单据与原流水 |
| GET | `/admin/inventory/out` | `inventory:read` | 出库单列表；`doc_no`、`status`、`reason`、`from`、`to`、分页 |
| POST | `/admin/inventory/out` | `inventory:out` | 新建出库草稿；`reason` 必填，枚举 `other`/`sample`/`damage`/`internal_use`（兼容中文「其他出库/样品/报损/内部领用」输入，响应附 `reason_label`）；自动生成 `CK+YYYYMMDD+3 位` |
| GET | `/admin/inventory/out/{id}` | `inventory:read` | 出库单详情 |
| PATCH | `/admin/inventory/out/{id}` | `inventory:out` | 编辑草稿原因/备注/明细；已提交 409 `DOC_NOT_DRAFT` |
| DELETE | `/admin/inventory/out/{id}` | `inventory:out` | 删除草稿；已提交 409 `DOC_NOT_DRAFT` |
| POST | `/admin/inventory/out/{id}/submit` | `inventory:out` | 提交出库：先逐行校验可用，再用 `UPDATE ... SET on_hand = on_hand - qty WHERE sku_id=? AND on_hand - locked >= qty` 条件扣减，写 `out` 负数流水；不足 409 `INSUFFICIENT_STOCK`（附 `available`/`requested`），条件更新 0 行且重查仍足够时 409 `CONCURRENT_STOCK_CHANGED`，整单回滚；重复提交返回原结果 |
| GET | `/admin/inventory/stocktake` | `inventory:read` | 盘点单列表；`doc_no`、`status`、`scope`、`from`、`to`、分页；草稿附 `snapshot_stale` |
| POST | `/admin/inventory/stocktake` | `inventory:stocktake` | 新建盘点草稿；`scope`=`all`/`category`（`category_id` 必填） / `sku`（`sku_id` 或 `sku_ids`）；写快照与 `stocktake_draft_sku` 锁；同 SKU 已有草稿 409 `STOCKTAKE_DRAFT_EXISTS`；自动生成 `PD+YYYYMMDD+3 位` |
| GET | `/admin/inventory/stocktake/{id}` | `inventory:read` | 盘点单详情；含快照、实盘、差异、`current_on_hand`、`snapshot_stale`/`stale_skus` |
| PATCH | `/admin/inventory/stocktake/{id}` | `inventory:stocktake` | 录入/修改实盘数（≥0 整数，否则 400 字段 `actual_qty`）与备注；差异 = 实盘 − 快照；已提交 409 `DOC_NOT_DRAFT` |
| POST | `/admin/inventory/stocktake/{id}/recalculate` | `inventory:stocktake` | 按当前在库重算快照与差异（不写流水、不改余额） |
| POST | `/admin/inventory/stocktake/{id}/submit` | `inventory:stocktake` | 提交盘点：须全部录入实盘；快照与当前在库不一致且未传 `{recalculate:true, confirm:true}` 时 409 `SNAPSHOT_STALE`（附差异明细），不生成流水；一致或重算确认后按差异更新在库并写 `gain`/`loss` 流水，差异 0 只提交单据不写流水；释放草稿锁；重复提交返回原结果 |
| DELETE | `/admin/inventory/stocktake/{id}` | `inventory:stocktake` | 删除草稿并释放 `stocktake_draft_sku` 锁；已提交 409 `DOC_NOT_DRAFT` |

内部接口（03 / 01 服务间契约；`idempotency_key` 可省略并按规则派生，若传入则必须与规则一致，否则 409 `IDEMPOTENCY_CONFLICT`）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| POST | `/internal/inventory/lock` | 入参 `biz_no + sku_id + qty`（1–999），幂等键 `lock:{biz_no}:{sku_id}`；可用 ≥ qty 时条件更新 `locked += qty` 并写 `lock` 流水；不足 409 `INSUFFICIENT_STOCK` + 当前可用量；重复/并发同键返回原结果 |
| POST | `/internal/inventory/deduct` | 幂等键 `deduct:{biz_no}:{sku_id}`；校验该业务单已锁数量与全局锁定，条件更新 `on_hand -= qty`、`locked -= qty` 并写 `deduct` 负数流水；扣减后不出现负数 |
| POST | `/internal/inventory/release` | 幂等键 `release:{biz_no}:{sku_id}`；仅用于待支付取消与超时（由 03 判定并发起，08 不自动扫描/释放）；校验该单已锁且未扣减，条件更新 `locked -= qty` 并写 `unlock` 负数流水；重复调用返回原结果 |
| POST | `/internal/inventory/initial-stock` | 入参 `product_id + sku_id + qty`（1–999），请求幂等键 `initial:{product_id}`；校验 SKU 存在（404 `SKU_NOT_FOUND`）且归属商品（409 `SKU_PRODUCT_MISMATCH`）；单事务生成/追加唯一 `source_type=initial`、`source_id=product_id` 的已提交入库单与 `initial` 流水；同一商品串行加锁，同 `product_id + sku_id` 并发/重复只入账一次并返回原结果；不同 SKU 追加到同一张初始入库单 |

统一响应字段：锁/扣减/释放返回 `sku_id/on_hand/locked/available/ledger_id/doc_no`；初始入库返回 `product_id/sku_id/qty/on_hand/locked/available/ledger_id/doc_no/order_id`。

### 9.3 并发、幂等与事务口径

- **防超卖**：出库提交、内部扣减使用带 `on_hand - locked >= qty` 条件的原子更新并检查影响行数；多 SKU 按 `sku_id` 升序处理，失败整体回滚。
- **锁库**：`UPDATE ... SET locked = locked + qty WHERE sku_id = ? AND on_hand - locked >= qty`；可用不足不写入任何流水。
- **幂等**：`uk_inventory_ledger_idem` 唯一约束 + 单据行锁；同键并发插入唯一冲突时回滚后读取原流水返回；单据提交先锁定单据行（`FOR UPDATE`），已提交直接返回原结果（并发提交同一单据只生效一次）；初始入库按 `product_id` 使用 `pg_advisory_xact_lock` 串行，明细 `(order_id, sku_id)` 唯一。
- **盘点**：不冻结交易；提交时按 `sku_id` 升序锁定余额行后再次比对当前在库与快照，不一致必须重算并二次确认；盘盈/盘亏后余额不得为负，且实盘低于已锁定数量时返回 409 `STOCKTAKE_BELOW_LOCKED` 拒绝盘亏。任何非 0 差异（实盘 ≠ 当前在库）提交时服务端强制 `confirm=true` 且备注非空，缺失分别返回 400 `STOCKTAKE_CONFIRM_REQUIRED` / `STOCKTAKE_REMARK_REQUIRED`；0 差异提交保持兼容可不传（D4 整改）。
- **草稿过期**：草稿创建超过 30 天，访问/提交/编辑/删除时清理并返回 404 `DOC_EXPIRED`（列表请求也会清理全部超期草稿）；`shop-api` 启动后每小时执行一次清理任务。已提交单据不受影响。
- **保留期**：流水与单据查询限制近 730 天，超期查询返回空结果（流水附「仅保留近 2 年」提示）或 404 `DOC_ARCHIVED`；归档清理任务与导出本期不做。
- **操作日志**：所有后台写操作（创建/编辑/删除/提交/重算）与内部写操作、初始入库均调用 `OperationLogGateway`（当前 `TracingOperationLogGateway` 仅 tracing，持久化归 09）。

### 9.4 实现口径与文档冲突处理

1. **断言条数口径**：任务描述写「14 正常 / 19 异常」，冻结需求 [product-08-requirements.md](docs/product/product-08-requirements.md) §8 实际为 15 条正常 + 21 条异常；以需求文档 §8 为准并全部转为测试。
2. **内部接口实现范围**：冻结文档 §0.6/§1.1/INV-API-06 写「本期只定义契约、不实现、不联调」；本次任务明确授权实现内部锁库/扣减/释放并替换 01 桩，故按 §11 契约实现内部接口与联调测试；03 订单实际流程仍未联调。
3. **流水幂等键按 SKU 派生**：§4.2/§4.3 写 `in:{doc_no}` / `out:{doc_no}`，§11.6 写 `initial:{product_id}`，但一单/一商品可有多行/多 SKU 流水且 `idempotency_key` 全局唯一。实现：请求级初始入库幂等键仍为 `initial:{product_id}`（并由 `uk_stock_in_initial_source` + `uk_in_item_order_sku` 保证唯一），流水的唯一键按 SKU 派生：`in:{doc_no}:{sku_id}`、`out:{doc_no}:{sku_id}`、`stocktake:{doc_no}:{sku_id}`、`initial:{product_id}:{sku_id}`；内部接口与 §11 一致保持 `lock|deduct|release:{biz_no}:{sku_id}`。
4. **初始入库与 01 事务**：01 在自身事务内创建商品/SKU 后调用 `InventoryGateway`，真实 08 实现使用独立事务且不读取未提交的 01 SKU 行（`initial_stock_trusted` 跳过 01 SKU 存在校验，归属由 01 保证；HTTP 内部接口仍完整校验）；为避免 01 事务持锁导致死锁，按 `product_id` 使用事务级 advisory lock 而非 `product` 行锁。01 调用时机调整到素材引用同步之后、事务提交之前，失败时 01 事务回滚。
5. **表结构补充**：`stocktake_order` 增加 `item_count` 以返回单据统计；新增辅助计数器表 `inventory_doc_seq` 保证同日单号删除后不复用；`stocktake_draft_sku` 严格按 §5.5 仅保留 `sku_id` 主键。
6. **出库原因枚举**：存储英文码 `other/sample/damage/internal_use`，输入兼容中文文案，响应返回 `reason` + `reason_label`。
7. **出库提交判定顺序**：已提交单据重复提交先按幂等返回原结果，再对草稿校验；编辑/删除已提交单据仍返回 409 `DOC_NOT_DRAFT`。条件更新 0 行后重查可用，仍不足返回 409 `INSUFFICIENT_STOCK`（满足 INV-OUT-04/INV-E-02），重查足够才返回 409 `CONCURRENT_STOCK_CHANGED`（满足 §6.2）。
8. **锁/释放/扣减流水数量符号**：`lock` 记 `+qty`（锁定增加）、`unlock` 记 `-qty`、`deduct` 记 `-qty`（在库与锁定同减），前后值均落库，可用 `on_hand - locked` 校验。
9. **盘点重算入口**：提供独立 `POST .../recalculate`，提交接口同时支持 `{recalculate:true, confirm:true}` 单次重算并确认；差异非 0 提交不强制二次确认标志（UI 二次确认与备注由前端承担，`remark` 可在提交时写入）。
10. **内部鉴权**：按 §11 作用域约定要求 `inventory:internal`，当前通过 `x-permissions` 请求头适配，09 令牌/服务凭证未实现，不能直接暴露公网。
11. **低库存与筛选**：阈值固定 10；`in_stock`=可用>0（含低库存），`low_stock`=1..=10，`zero_stock`=可用≤0（未建余额行的 SKU 视为零库存）。
12. **01 桩清理**：`shop-api` 默认注入 `SqlInventoryGateway`；`UnconnectedInventoryGateway` 仅保留为 01 明确未联通测试的显式测试替身，不再作为默认路径。
13. **盘点非 0 差异二次确认与备注（D4 整改）**：冻结文档仅写提交确认由界面承担，验收整改要求服务端强制；非 0 差异提交缺少 `confirm=true` 返回 400 `STOCKTAKE_CONFIRM_REQUIRED`（field `confirm`），缺少或空白备注返回 400 `STOCKTAKE_REMARK_REQUIRED`（field `remark`）；0 差异或重算后差异为 0 仍允许空对象提交。已更新既有盘盈/盘亏测试传 `confirm=true` 与备注，并新增 `inv_d4_stocktake_non_zero_diff_requires_confirm_and_remark`。

## 10. 05 素材模块实现

### 10.1 数据表与迁移

- 正向：[migrations/20261224150000_create_asset_module.up.sql](migrations/20261224150000_create_asset_module.up.sql)
- 回退：[migrations/20261224150000_create_asset_module.down.sql](migrations/20261224150000_create_asset_module.down.sql)
- 独立时间戳 `20261224150000`，未修改 01 / 08 迁移。本地 PostgreSQL 17.12 验证 `cargo run --bin migrate` 与 down → up（集成测试 `asset_migration_down_then_up_reversible`）。

表（4 张）：

| 表 | 说明 |
| --- | --- |
| `asset_group` | 单层分组：`name`（≤20 唯一 `uk_group_name`）、`sort`、`asset_count`（有效素材数冗余，`>=0`）、`created_by/created_at/updated_at` |
| `asset` | 素材：`group_id`（可空，`ON DELETE SET NULL`）、`name`（≤60 允许重名）、`object_key`（`uk_asset_key` 唯一）、`url`、`mime`（`image/jpeg|png|webp`）、`ext`（`jpg|png|webp`）、`bytes`（1–5242880）、`width/height`（>0）、`ref_count`（>=0）、`uploaded_by`、`status`（`active|deleted`）、审计与软删 `deleted_at/deleted_by` |
| `asset_reference` | 引用：`asset_id`（`ON DELETE CASCADE`）、`module`（`product|category|decoration|marketing|community`）、`target_type`、`target_id`、`target_no`、`field`、`created_at`；`uk_ref_unique (asset_id, module, target_type, target_id, field)`、`idx_ref_asset` |
| `upload_task` | 上传任务：`idempotency_key`（`uk_task_idem` 唯一）、`object_key`、`file_name`、`status`（`pending|success|failed`）、`error_code`、`asset_id`、`created_by`、时间；`idx_task_owner_status` |

实现补充列（§9.4 同类处理，已记录于此）：

- `upload_task.created_by`：单账号并发 3 个上传按账号统计 pending 任务；`upload_task.file_name`：回调未传 `name` 时生成默认素材名；`idx_task_owner_status` 支撑并发计数。
- `asset.group_id` 外键 `ON DELETE SET NULL`：仅空分组（有效素材数 0）可硬删；若分组内只剩软删素材，删除分组时软删记录失去分组但保留数据，避免违反「仅空分组可删」又避免阻塞删除。
- `asset.bytes <= 5242880`、`width/height > 0`、`ref_count >= 0` 由 CHECK 兜底。

### 10.2 接口清单

鉴权沿用请求头适配：`x-operator-id`（i64）与 `x-permissions`（逗号分隔）。新增权限点：`asset:read`（列表/详情/分组列表/选择器）、`asset:upload`（上传凭据/批量凭据/完成入库）、`asset:manage`（改名/移动/删除/分组维护/恢复占位接口）、`asset:internal`（内部引用登记/解除）；`super_admin`（或 `*`）标识超管，用于软删记录清理。

后台与选择器接口：

| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| GET | `/admin/assets/groups` | `asset:read` | 分组列表：`id/name/sort/asset_count/created_by/created_at/updated_at`；`ORDER BY sort, created_at DESC` |
| POST | `/admin/assets/groups` | `asset:manage` | 新建分组；名称必填 ≤20 字，重名 409 `GROUP_NAME_DUPLICATE`，空/超长 400 `GROUP_NAME_INVALID` |
| PATCH | `/admin/assets/groups/{id}` | `asset:manage` | 重命名/改排序；不改素材 `group_id`，重名 409 `GROUP_NAME_DUPLICATE` |
| DELETE | `/admin/assets/groups/{id}` | `asset:manage` | 仅有效素材数 0 可硬删；非空 409 `GROUP_NOT_EMPTY`（附 `asset_count`） |
| GET | `/admin/assets` | `asset:read` | 筛选：`group_id`（`all`/`ungrouped`/ID）、`keyword`（名称包含忽略大小写，`%`/`_`/`!` 字面转义）、`ext`（jpg/jpeg/png/webp 归一）、`width`/`height`（精确）、`status`（`active` 默认/`deleted`/`all`）、`deleted=true`、`include_deleted=true`、`page`、`size`/`page_size`（默认 24，1–100）；默认 `created_at DESC, id DESC`；返回 `items/total/page/size/has_more` |
| GET | `/admin/assets/{id}` | `asset:read` | 详情与引用来源；软删记录仍可按 ID 追溯（`status=deleted`、`deleted_at/by`），默认列表与选择器不可见 |
| POST | `/admin/assets/upload-ticket` | `asset:upload` | 单张直传凭据：入参 `filename + size_bytes/bytes + mime + idempotency_key?`；返回 `idempotency_key/object_key/method=POST/upload_url/headers/expires_at/max_bytes` |
| POST | `/admin/assets/upload-tickets` | `asset:upload` | 批量直传凭据：`files` ≤20，超过返回 400 `BATCH_LIMIT` 且整批不处理；全部文件先校验；批量同样受单账号 pending 上限 3 约束，超过剩余额度整批返回 429 `UPLOAD_CONCURRENCY_LIMIT`（`details: limit/pending/remaining/requested`） |
| POST | `/admin/assets` | `asset:upload` | 上传完成入库：入参 `object_key/name?/group_id?/width/height/idempotency_key`；服务端 HEAD + 读取文件头校验真实 MIME/字节数，并解码图片显示方向真实宽高（JPEG/PNG/WebP；JPEG 按 EXIF Orientation 5–8 交换宽高）与服务端上报宽高比对，不一致 400 `ASSET_DIMENSION_MISMATCH`；幂等重放返回原素材 |
| PATCH | `/admin/assets/{id}` | `asset:manage` | 改名（≤60 字，允许重名）与/或移动分组（`group_id: null` 为未分组）；传 `url`/`object_key`/`replace_url` 返回 400 `ASSET_REPLACE_UNSUPPORTED` |
| POST | `/admin/assets/move` | `asset:manage` | 批量移动：`ids + group_id`，返回 `moved/ids/group_id`；不改引用关系 |
| DELETE | `/admin/assets/{id}` | `asset:manage` | 软删：引用数 >0 返回 409 `ASSET_IN_USE` 与 `details.references`；成功写 `deleted_at/deleted_by`，保留 30 天 |
| POST | `/admin/assets/batch-delete` | `asset:manage` | 批量软删：任一素材被引用整批取消失败，返回 409 与阻塞列表 |
| POST | `/admin/assets/{id}/restore` | `asset:manage` | 本期不提供恢复：始终 404 `ASSET_RESTORE_DISABLED`，数据保持软删 |
| POST | `/admin/assets/{id}/purge` | 超管（`super_admin`/`*`） | 仅超管可清理软删满 30 天记录与 OSS 对象；非超管 403 `SUPER_ADMIN_REQUIRED`；非软删 409 `ASSET_NOT_DELETED`；未满 30 天 409 `PURGE_NOT_DUE` |
| GET | `/admin/assets/picker` | `asset:read` | 选择器查询：`mode=single|multiple`（默认 multiple）、`limit`（single 固定 1；multiple 默认 9，1–50）、`ext`/`group_id`/`keyword`/`width`/`height`、`selected_ids`（逗号分隔，按选择顺序）、分页；仅返回 active；软删素材不出现在列表，`selected_ids` 含软删返回 409 `ASSET_DELETED`；超上限 `SELECTION_LIMIT`；返回 `selected`（按顺序的 `asset_id/url/name/ext/width/height`）、`limit_reached`、每项 `selected/selectable/unselectable_reason`；可选 `compact`（布尔 `true`/`false`，缺省或 `false` 时响应与默认逐字节一致；`compact=true` 仅精简 `items` 每项键集，契约与实测见 §10.5） |

内部引用接口：

| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| POST | `/internal/assets/references` | `asset:internal` | 登记引用：`asset_id/module/target_type/target_id/target_no/field`；按唯一键幂等，重复不重复计数；素材不存在 404、已软删 409 `ASSET_DELETED` |
| DELETE | `/internal/assets/references` | `asset:internal` | 解除引用：按业务对象与位置（可带 `asset_id`）；幂等，引用数递减且不低于 0 |

错误码补充：413 `ASSET_TOO_LARGE`、415 `ASSET_TYPE_UNSUPPORTED` / `ASSET_MIME_MISMATCH`、429 `UPLOAD_CONCURRENCY_LIMIT`、503 `OSS_NOT_CONFIGURED` / `OSS_UNAVAILABLE`、409 `ASSET_IN_USE` / `ASSET_DELETED` / `GROUP_NOT_EMPTY` / `GROUP_NAME_DUPLICATE`、400 `GROUP_NAME_INVALID` / `BATCH_LIMIT` / `ASSET_REPLACE_UNSUPPORTED` / `SELECTION_LIMIT` / `ASSET_DIMENSION_MISMATCH` / `ASSET_INVALID_IMAGE`、404 `ASSET_RESTORE_DISABLED`、403 `SUPER_ADMIN_REQUIRED`。`ErrorKind` 新增 `PayloadTooLarge`(413) / `UnsupportedMediaType`(415) / `TooManyRequests`(429)。

### 10.3 上传、并发、幂等、引用与删除口径

- **直传 OSS**：`RealOssGateway` 读取 OSS 环境变量，生成 OSS V1 PostObject 凭据（`policy` 限制 `content-length-range` 1–5MB、`eq $key`、`eq $Content-Type`，`Signature = base64(HMAC-SHA1(secret, policy))`），浏览器直传；服务端不接收文件流。完成回调 HEAD 对象获取字节数与 Content-Type，再 Range GET 前 512KB 嗅探文件头（JPEG/PNG/WebP/GIF）并解析真实宽高（JPEG SOF、PNG IHDR、WebP VP8X/VP8/VP8L），按真实 MIME 与扩展名、HEAD Content-Type、客户端上报宽高交叉校验；未配置 OSS 时所有上传相关接口返回 503 `OSS_NOT_CONFIGURED`，不写任务/素材、不伪造成功。
- **并发上限（D1 整改）**：单账号 3 个上传进行中。凭据签发事务开始先取账号级事务咨询锁 `pg_advisory_xact_lock(hashtext('asset:upload:{operator_id}')::bigint)`，在锁内统计该账号 `status='pending' AND updated_at > now - 15min`（凭据有效期 900s）的占用数并计算剩余额度，再插入/重置任务；单张与批量共用同一原子路径，不再先查后插。单张超限或批量 `requested > remaining` 均整批返回 429 `UPLOAD_CONCURRENCY_LIMIT`（`details: limit=3, pending, remaining, requested`），不创建任何任务；同一幂等键重试/续跑不重复占槽。并发 10 单张测试断言 3 成功 7 个 429、pending=3。
- **幂等与重试**：`uk_task_idem` + 任务行锁。相同 `idempotency_key` 重试复用同一 `object_key` 与任务记录，失败任务重置为 pending；完成回调成功后再次调用返回原素材，不新增记录；不同账号复用同一幂等键 409 `IDEMPOTENCY_CONFLICT`。
- **校验**：扩展名仅 jpg/jpeg/png/webp（存 `jpg/png/webp`）；单张 ≤5MB（6.2MB 等返回 413）；单批 ≤20；服务端解码真实宽高，客户端上报的 `width/height` 与解码值不一致返回 400 `ASSET_DIMENSION_MISMATCH`（附 `reported/actual`），无法解码返回 400 `ASSET_INVALID_IMAGE`，任务标记 failed；400×400 等真实最短边 <600px 仅返回 `size_warning="最短边建议 ≥600px"`，不阻断；名称允许重名；不做内容去重、不裁剪不压缩。
- **引用计数**：登记/解除与素材行 `FOR UPDATE` 串行；`asset_reference` 唯一键防止重复计数；`ref_count` 只在引用行实际新增/删除时 ±1；解除即删除引用行（失效引用不参与删除校验）。软删素材不可登记新引用（409 `ASSET_DELETED`）。
- **删除**：软删前以实际引用行与 `ref_count` 双重判断，>0 返回 409 `ASSET_IN_USE` 与来源列表；成功后 `status=deleted`、写 `deleted_at/deleted_by`、分组有效计数 -1；数据保留 30 天，不提供恢复；仅超管可按满 30 天清理记录与 OSS 对象。
- **01 联调与事务**：01 `AssetGateway` 默认注入 `SqlAssetGateway`；`sync_references` 在单事务内按素材 ID 升序锁定、先校验全部新增素材 active 再增删引用，任一素材已软删则整体回滚返回 409 `ASSET_DELETED`。01 在自身主事务内调用引用同步，若后续 `initial_stock`、分类图更新/分类软删后的 SQL 或提交失败则调用反向 `sync_references` 补偿回滚（D3 整改：分类新建/更新/删除均补齐补偿，提交失败补偿已有集成测试验证）；`resolve` 读取真实素材宽高/字节/MIME 并检查软删（避免与 `FakeAssets` 固定元数据不一致）。01 商品引用 `target_no` 取 SPU 编码（无编码时回退商品名），分类引用取分类名，供引用来源展示。
- **分组计数**：上传完成/移动/软删时同步维护 `asset_group.asset_count`；非空判断按 `asset` 表有效素材计数，避免冗余漂移导致误删。
- **审计**：上传完成 `asset.upload`、改名/移动/删除/清理 `asset.update|move|delete|purge`、分组增删改 `asset_group.create|update|delete` 均调用 `OperationLogGateway`（当前 `TracingOperationLogGateway` 仅 tracing，09 持久化未实现）；权限拒绝写操作记录 `*.denied` 日志条目与 `tracing::warn!`，不在素材表落任何变更。

### 10.4 实现口径与文档偏差

1. **批量凭据接口补充**：冻结 §11.1 仅列单张 `/admin/assets/upload-ticket`；为承载 BR-UP-04「单批 ≤20 张，超出整批拒绝」（E-12），新增 `POST /admin/assets/upload-tickets`（`files` 数组）；单张接口保持 §11.1 入参/返回不变。
2. **`upload_task` 补充列**：冻结 §5.5 未列账号与原始文件名；新增 `created_by`（并发上限按账号统计）与 `file_name`（默认素材名），其余字段与 §5.5 一致。
3. **超管标识**：09 已实现（见 §11），改为会话账号 `admin_user.is_super = 1` 认定超管，用于 `purge` 与软删追溯；原 `super_admin` 请求头标识已失效。
4. **软删详情可读**：`GET /admin/assets/{id}` 对软删素材保留只读追溯（N-12「记录与原图仍在」）；「按 ID 直选 409」在 `/admin/assets/picker?selected_ids=` 与 01 保存引用时生效，默认列表/选择器始终排除软删。
5. **并发上限与批量关系（D1 整改）**：pending 任务超过凭据有效期（15 分钟）后不再计入并发，防止中断任务永久阻塞账号；单张与批量凭据均在账号级事务咨询锁内计入/预占 pending 额度，批量按剩余额度整批接受或拒绝（429 `UPLOAD_CONCURRENCY_LIMIT`），不会出现先查后插竞态或批量绕过。
6. **分组删除与软删素材**：仅有效素材数为 0 可删；分组内仅软删素材时通过 `asset.group_id ON DELETE SET NULL` 解除归属，软删记录保留至 30 天清理。
7. **替换不支持**：`PATCH /admin/assets/{id}` 显式识别 `url`/`object_key`/`replace_url` 并返回 400 `ASSET_REPLACE_UNSUPPORTED`；不改原图、对象 key 与既有引用。
8. **恢复占位接口**：为满足 E-18 提供 `POST /admin/assets/{id}/restore`，固定返回 404 `ASSET_RESTORE_DISABLED`，无恢复入口。
9. **选择器上限**：`mode=single` 强制 `limit=1`；`multiple` 默认 9、可按调用方传入（1–50）；`selected_ids` 超过上限返回 400 `SELECTION_LIMIT`，未达上限但已满时返回 `limit_reached=true` 且未选项 `selectable=false`、`unselectable_reason="已达上限"`（E-14 前端置灰依据）。
10. **格式与尺寸筛选**：`ext=jpeg` 归一为 `jpg`；宽高为精确匹配（满足 N-09 1200×600）；`deleted=true`/`status=deleted` 仅看软删；`include_deleted=true` 返回含软删的全部。
11. **01 引用来源编号**：01 商品同步引用时 `target_no` 使用 `spu_code`（空则商品名），使引用来源可展示「商品 SPU-1042 · 主图」（N-02/N-08）；分类使用分类名。
12. **真实 OSS 未联调**：`RealOssGateway` 实现 V1 签名（PostObject 策略、HEAD/GET Range/DELETE 签名）与 reqwest rustls 访问；测试使用 `FakeOss`（显式测试替身）覆盖全部断言，真实 OSS Bucket 凭证未在本地联通验证。
13. **06 / 10 调用未联调**：N-03 装修轮播以 01 商品轮播同契约（多图 `asset_id` + 引用 + 上限/顺序/解除）覆盖；06 装修与 10 营销模块尚未实现，其页面保存调用待后续联调。
14. **01 分类图/分类软删引用事务取舍（D3 整改）**：01 与 05 同库，但 `AssetGateway` 仍是独立连接/事务接口，无法将 05 引用写入直接并入 01 主事务（除非把 sqlx 连接传入 domain trait，破坏分层）。取舍：01 分类新建/更新/删除与商品保持一致，先原子同步 05 引用，再在主事务 SQL/提交失败时调用反向 `sync_references` 补偿回滚；正常失败路径（校验失败、SQL 失败、提交失败）不留悬空引用并由 `asset_d3_category_commit_failure_rolls_back_references` 用延迟约束触发器强制提交失败验证；仅进程在同步后、补偿前崩溃的极端窗口依赖后续 09 对账/人工核对，未做 2PC/outbox。商品与分类引用同步本身为单事务原子。
15. **宽高解码（D2 整改 + D-05-01 修复）**：不引入重量级图像解码依赖，服务端读取 OSS 对象前 512KB，按格式解析 JPEG SOF、PNG IHDR、WebP VP8X/VP8/VP8L 真实宽高并与客户端上报值比对；无法解析视为损坏图片拒绝（400 `ASSET_INVALID_IMAGE`）。未做完整像素解码/CRC 校验，极端畸形头部仍可能通过（仅校验头部声明宽高与文件头）。**EXIF 方向口径（D-05-01）**：浏览器 `createImageBitmap` 会按 EXIF Orientation 旋转显示，相机竖拍 JPEG（SOF 原始 1240×800、Orientation=6）在前端报 800×1240；服务端在解析 JPEG 段时读取 APP1 `Exif\0\0` 后 IFD0 的 Orientation（0x0112，支持 II/MM 字节序），值为 5–8（存在 90° 旋转/镜像）时交换 SOF 宽高后再与客户端上报值比对，并以交换后的显示宽高入库；Orientation=1–4、缺失/畸形 EXIF、非 EXIF APP1 均保持 SOF 原值；PNG/WebP 无此逻辑不受影响。伪造宽高仍按上述显示方向真实尺寸校验并拒绝（400 `ASSET_DIMENSION_MISMATCH`），D2 校验未削弱。回归用例：`jpeg_exif_orientation_swaps_dimensions`（单元，覆盖 1–8、大小端、XMP/畸形 EXIF）与 `asset_d05_exif_orientation_matches_browser_display_dimensions`（集成：Orientation=6 通过并落库 800×1240、反向上报 1240×800 拒绝、Orientation=1 保持 1240×800、带 EXIF 的 100×100 伪报 1200×1200 拒绝）。

### 10.5 自检结果

- 本地 PostgreSQL 17.12：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`MIGRATION_DATABASE_URL=... cargo run --bin migrate`、`cargo test --workspace` 通过。
- 测试计数：11 单元（domain 9 + infra 2）+ 126 PostgreSQL 集成 = 137；其中 05 `asset_tests` 36 项 + `asset_gateway_tests` 7 项 + 单元 5 项，§8 12 正常 / 19 异常覆盖与 D1–D4 整改测试见 [QUALITY.md](QUALITY.md) §8。

### 10.5 选择器 `compact` 可选投影（性能第二批 2-6 / D7-A，2026-12-30）

- **参数与默认值契约**：`PickerQuery` 新增可选查询参数 `compact: Option<bool>`（`#[serde(default)]`，缺省为 `None`）。`compact` 缺省或 `compact=false` 时走原 `Json<PickerResponse>` 分支，响应体字节与改动前**逐字节一致**；`compact=true` 时在 `ImageUrlPolicy::map_picker` 之后用私有借用结构 `CompactPickerResponse` / `CompactPickerItem` 投影，复用 `resp.selected` 原类型序列化。
- **布尔解析边界（前端 04 接入必读）**：与 Axum `Query` 既有 `Option<bool>`（如 `deleted`/`include_deleted`）一致，只接受小写字面量 `true`/`false`；实测 `compact=1`、`compact=0`、`compact=TRUE`、`compact=`（空串）均返回 400 文本 `Failed to deserialize query string: compact: provided string was not \`true\` or \`false\``（86 字节）。前端接入须传 `compact=true` 或不传该参数。
- **`compact=true` 键集合**：
  - `items` 每条固定 11 键：`id, name, url, ext, bytes, width, height, status, selected, selectable, unselectable_reason`；当且仅当该条默认项含非空 `thumbnail_url` 时多 1 键 `thumbnail_url`（12 键，`skip_serializing_if = "Option::is_none"`），且 `thumbnail_url` 与默认项值完全一致；默认项为 22 键（无缩略图）/23 键（含缩略图）不变。
  - `selected` 完全复用默认序列化，键集合与数组内容不变：6 键 `asset_id, url, name, ext, width, height`，含 `thumbnail_url` 时 7 键。
  - 顶层 10 键不变：`mode, limit, selected_count, limit_reached, items, selected, total, page, size, has_more`，除 `items` 外各字段值与默认逐项相等；`items` 内每条 11/12 字段值也与默认对应项逐项相等、顺序一致。
- **不变边界**：不改 SQL（`AssetService::picker` 查询/筛选/排序原样不动，只在 API handler 响应层投影）；不改 `limit`/`selected_ids`/`size`/`page`/`mode` 校验与 `404 ASSET_NOT_FOUND`、`409 ASSET_DELETED`、`400 SELECTION_LIMIT`/`VALIDATION_ERROR` 语义（实测这些错误响应在缺省、`compact=false`、`compact=true` 下三者逐字节一致）；无数据库迁移；未改 `admin-web`；未改 `local/develop`、`wt\perf-batch1`、`wt\perf-2-1`，未推送。
- **gzip / zstd 网关层只读检查结论**：本机后端应用未开启响应压缩（`crates/api/src/lib.rs` 无 `CompressionLayer`；`cargo tree -i tower-http -e features` 实测 `tower-http` 仅经 `reqwest` `follow-redirect` 特性引入，`compression-gzip`/`compression-zstd` 等压缩特性均未启用）。仓库受控文件内无 Caddyfile、无 Nginx 配置（`git ls-files` 与全库检索均无），`TECH.md` 仅在文案提到 Caddy `/oss-file/` 路由限制并在 §30.6 明确「Caddy 生产配置与 `/oss-file/` 代理行为…未执行、未验证」；本机无运行中的 Caddy/Nginx 进程，直连后端专用端口实测属**本地无网关层**（生产 Caddy 部署层是否存在 gzip/zstd 配置无法从本仓库证实，未做生产外发实测）。实测结果：带 `Accept-Encoding: gzip` 与不带时，响应均无 `Content-Encoding`（值为空），实测 HTTP 响应体传输字节与 JSON 原始字节相等（未将离线压缩估算值当传输字节结果）。

#### 10.5.1 零代码基线与改后实测字节表（真实本机 HTTP 响应）

- 隔离环境：容器 `perf26-pg`（`postgres:17`，`127.0.0.1:55443`）、`perf26-redis`（`redis:7-alpine`，`127.0.0.1:56383`），库 `hope_perf26`（全量 21 个基线迁移，`public` 内合成 230 条 active + 10 条 deleted 素材，`asset.url` 默认存 `https://test3.aition.xin/oss-file/<object_key>`），后端运行账号为 DML 权限专用角色 `hope_app`，迁移用独立 `postgres` 账户执行 `migrate` 二进制。
- 测量方式：基线代码（`origin/main` `234b71d`）编译 `shop-api` 备份为 `bin-baseline`，改后编译为 `bin-after`，在**同一数据库、同一批素材行、同一参数**上先后启动直连 HTTP 服务（默认缩略图关端口 `18086`；H1 `ASSET_URL_NORMALIZE_PERCENT=100` + `OSS_THUMBNAIL_ENABLED=true` 使 `url` 映射直链且 `thumbnail_url` 命中的端口 `18087`），用 `http.client` 关闭自动 `Accept-Encoding` 发送精确请求头，每场景请求两次校验字节完全一致；`sel` 为 `selected_ids` 条数（取最新 active 素材前 5/9 条），不传 `limit` 与 `mode`（故 `mode=multiple`、默认 `limit=9`，`sel=9` 时 `limit_reached=true`、本页未选项带 `"已达上限"`）。

**缩略图默认关闭（`items` 默认 22 键 / `compact=true` 11 键，`selected` 6 键）**

| 参数场景 | 默认 JSON 原始字节 | 默认带 `Accept-Encoding: gzip` 实测传输字节 | `compact=true` JSON 原始字节 | `compact=true` 带 `Accept-Encoding: gzip` 实测传输字节 | 减少字节 | 降幅 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 无参数默认（等价 `size=24`, sel=0） | 13784 | 13784 | 6714 | 6714 | 7070 | 51.29% |
| `size=10`, sel=0 | 5811 | 5811 | 2870 | 2870 | 2941 | 50.61% |
| `size=10`, sel=5 | 6722 | 6722 | 3781 | 3781 | 2941 | 43.75% |
| `size=10`, sel=9 | 7463 | 7463 | 4522 | 4522 | 2941 | 39.41% |
| `size=24`, sel=0 | 13784 | 13784 | 6714 | 6714 | 7070 | 51.29% |
| `size=24`, sel=5 | 14695 | 14695 | 7625 | 7625 | 7070 | 48.11% |
| `size=24`, sel=9 | 15590 | 15590 | 8520 | 8520 | 7070 | 45.35% |
| `size=1 + selected_ids`, sel=1 | 878 | 878 | 589 | 589 | 289 | 32.92% |
| `size=1 + selected_ids`, sel=5 | 1614 | 1614 | 1325 | 1325 | 289 | 17.91% |
| `size=1 + selected_ids`, sel=9 | 2347 | 2347 | 2058 | 2058 | 289 | 12.31% |

**缩略图开关命中（H1 100% + 缩略图开：`items` 默认 23 键 / `compact=true` 12 键，`selected` 7 键）**

| 参数场景 | 默认 JSON 原始字节 | 默认带 `Accept-Encoding: gzip` 实测传输字节 | `compact=true` JSON 原始字节 | `compact=true` 带 `Accept-Encoding: gzip` 实测传输字节 | 减少字节 | 降幅 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 无参数默认（等价 `size=24`, sel=0） | 18904 | 18904 | 11834 | 11834 | 7070 | 37.40% |
| `size=10`, sel=0 | 7944 | 7944 | 5003 | 5003 | 2941 | 37.02% |
| `size=10`, sel=5 | 9922 | 9922 | 6981 | 6981 | 2941 | 29.64% |
| `size=10`, sel=9 | 11516 | 11516 | 8575 | 8575 | 2941 | 25.54% |
| `size=24`, sel=0 | 18904 | 18904 | 11834 | 11834 | 7070 | 37.40% |
| `size=24`, sel=5 | 20882 | 20882 | 13812 | 13812 | 7070 | 33.86% |
| `size=24`, sel=9 | 22630 | 22630 | 15560 | 15560 | 7070 | 31.24% |
| `size=1 + selected_ids`, sel=1 | 1304 | 1304 | 1015 | 1015 | 289 | 22.16% |
| `size=1 + selected_ids`, sel=5 | 2894 | 2894 | 2605 | 2605 | 289 | 9.99% |
| `size=1 + selected_ids`, sel=9 | 4480 | 4480 | 4191 | 4191 | 289 | 6.45% |

- 实测规律：节省字节只随 `size`（`items` 条数）变化（`size=10` 每页少 10×~294B ≈ 2941 B，`size=24` 少 7070 B，`size=1` 少 289 B），与 `sel` 无关，因为 `selected` 数组按契约原样保留；因此 `size` 小且 `sel` 大时百分比降幅自然较低（`selected` 占比高）。本地未压缩响应下「减少字节」在开启 `Accept-Encoding: gzip` 后原样保留（传输仍不压缩）；若未来网关开启压缩，压缩后差值须按线上网关实测。

#### 10.5.2 默认路径逐字节相等证据（快照与错误响应）

- 基线自一致性：基线二进制两次独立进程启动在缩略图关/开各 50 个快照文件互比，50/50 与 50/50 全部逐字节相等（0 差异）；基线代码对 `compact=true`/`compact=false` 参数忽略，快照与不带 `compact` 默认响应逐字节相等。
- 改前 vs 改后（同一 DB 同一数据集）：缩略图关、缩略图开两组各对比默认路径快照 `default`、`default_gzip_hdr`、`compact_false` 共 30 个 `.bin` 文件，合计 **60/60 逐字节相等（0 差异）**；SHA-256 全部一致。
- 错误与参数边界：404 `ASSET_NOT_FOUND`、409 `ASSET_DELETED`、`limit=0/51`、`size=0/101`、`page=0`、非法 `mode`、`SELECTION_LIMIT` 共 9 类错误 × 3 种 `compact` 取值（缺省/`false`/`true`），加 `mode=single`（`compact` 缺省/`false`）在缩略图关/开各 31 项检查，合计 **62/62 响应状态码与响应体 SHA-256 全部与改前一致（0 差异）**。
- 键集合断言：集成测试 `crates/api/tests/picker_compact_tests.rs`（4 项）+ `admin.rs` 单元测试（3 项）与上述 HTTP 快照对比脚本双重断言 `compact=true` 键集合（关 11/12、开 12、selected 6/7、顶层 10），`selected` 键集合与数组值与默认完全一致；`compact=true` 单项 11 键断言同时覆盖 `unselectable_reason` 为 `null` 与 `"已达上限"` 两种情况（`skip_serializing_if` 未加在该字段上，`unselectable_reason` 始终保留键位）。
- 快照与机器可读证据（工作树外，不入库）：`C:\My_Project_Leo\TraeStage3\wt\evidence-2-6\`（`snap-before*`、`snap-after*` 原始 `.bin` 与 `measurements.json`、`errors-before.json`/`errors-after.json`、`comparison-report.json`、`final-byte-verify.json`、`tdd-red.log`、`tdd-green-unit.log`、`tdd-green-int.log`、`clippy-final.log`、`cargo-test-workspace-final.log`）。
- 跨轮次复跑复核：Docker 恢复后对基线二进制与改后二进制在同库顺序重测（`snap-before-final*` / `snap-after-final*`），基线改前改后与崩溃前基线默认响应均 `baseline_same_across_runs=true`，默认路径 30+30 个文件再次 0 差异，`compact=true` 各场景字节数与上表完全一致（`final-byte-verify.json`）。

#### 10.5.3 静态检查、测试统计与运行环境干扰记录（2026-12-30）

- 代码提交（不含文档）：`814f6ba`（分支 `perf/2-6-asset-picker-compact`，基线 `origin/main` = `234b71dc23f9057e24c686961197fe2d623fba9f`）。
- TDD 过程：先加 `PickerQuery.compact` 字段并写集成测试（未实现投影）→ RED 失败 2 项（`picker_compact_thumb_off_key_sets_and_default_byte_identical`、`picker_compact_thumb_and_h1_key_sets_11_12_6_7`，断言 `compact=true` 未变小，EXIT=101，见 `tdd-red.log`）；实现后转绿。
- 最终提交代码静态检查（本机 ARM64 Windows，MSVC/LLVM 路径 `C:\My_Project_Leo\TraeStage3\llvm\SourceDir\LLVM\bin` 入 PATH，`cargo` 1.101.0）：
  - `cargo fmt --all -- --check`：EXIT=0（通过）。
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`：EXIT=0（0 warning，`clippy-final.log`）。
- 隔离库全量测试命令：`TEST_DATABASE_URL`/`DATABASE_URL`/`MIGRATION_DATABASE_URL` 均指向 `postgres://postgres:***@127.0.0.1:55443/hope_perf26`（专用隔离容器 `perf26-pg`，`max_locks_per_transaction=256`、`max_connections=300`，未修改仓库测试代码），执行 `cargo test --workspace --locked --no-fail-fast -- --test-threads=4`（`CARGO_BUILD_JOBS=2`）：
  - 单元测试（各 crate lib 单元测试）：**150 通过 / 0 失败**（含新增 `asset::admin::tests` 3 项）。
  - 集成测试：**556 通过 / 2 失败**（含新增 `picker_compact_tests.rs` 4 项全部通过；既有 `asset_tests` 37/37 通过）。
  - doc-tests：0。全量合计：**706 通过 / 2 失败**（EXIT=101，`cargo-test-workspace-final.log`）。
  - 仅失败的 2 项为 Windows 既有 `env_clear()` 缺 `SystemRoot` 触发 Winsock `os error 10106`（`无法加载或初始化请求的服务提供程序`）的已知失败，未做任何临时补丁隐藏：① `reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`（`payment_recovery_tests.rs:1325`，CLI 子进程 `env_clear()` 后连库报 10106）；② `plt_x_production_missing_env_and_db_fails_startup`（`platform_tests.rs:1957`，子进程 `stderr` `Os { code: 10106 }`）。
- 同机干扰与复跑如实记录：同机另有 `perf-2-1`（`wt\target-perf-2-1`）及 `verify-05` 等任务并发构建/测试。本次已做隔离与错峰约束：独立 `CARGO_TARGET_DIR=wt\target-perf-2-6`（不共享其他任务 target 目录）、`-j` 经 `CARGO_BUILD_JOBS=2` 限流、`--test-threads=4`，且全程仅做低负载单次字节测量（无并发压测）。**仍发生过一次环境级干扰**：首次全量测试运行期间，同机并发构建使 C 盘可用空间降至 0 字节，Docker Desktop 后端崩溃退出，导致 `perf26-pg` 连接断开（`expected to read 5 bytes, got 0 bytes at EOF`）及 `order_tests`/`oss_plan_c_tests` 等无关用例成批失败。该轮结果作废；待 Docker Desktop 自动恢复（引擎 `29.10.1`）后重启 `perf26-pg`/`perf26-redis`（PG WAL 崩溃恢复成功，迁移 21 条与合成数据 230 active/10 deleted 完整未变），清理残留测试 schema 并改用更低磁盘的构建配置（`DEBUG=0`、`STRIP=debuginfo`、`INCREMENTAL=false`，实测 target 峰值 <2 GB）后**完整复跑**全量测试，得上述 706 通过 / 2 失败（仅 2 个既有 Windows 用例），并已做改前/改后快照跨轮次复测确认字节结论不受该次中断影响。

#### 10.5.4 前端 `admin-web` 接入（04 多端前端工程师，2026-12-30）

- **改动范围**：`admin-web/src/components/assets/AssetPickerDialog.vue` 两处 `assetApi.picker` 调用——`loadPicker` 列表加载（已有 `size: pageSize`）与 `confirmSelection` 确认校验（`size: 1` 带 `selected_ids`）——均增加 `compact: true`；`admin-web/src/api/types.ts` 的 `AssetPickerQuery` 增加可选 `compact?: boolean`（`admin-web/src/utils/asset.ts` 未定义 picker 查询参数类型，无需改动）。未改其它页面、未改后端、未改默认行为。
- **字段消费核对**：弹窗模板与脚本对 picker 响应仅读取 `id, name, url, ext, bytes, width, height, status, selected, selectable, unselectable_reason` 及可选 `thumbnail_url`（缩略图经 `assetThumbSrc` 取 `thumbnail_url || url`）；未读取 `size_warning`、`group_name`、`object_key`、`ref_count`、`mime` 或时间字段。`size_warning` 仅出现在 `handleUploaded`，读取的是上传完成接口直接返回的 `AssetDetail`，不来自 picker 响应。
- **布尔序列化**：`admin-web/src/api/client.ts` 以 `params.set(key, String(value))` 序列化查询参数，布尔 `true` 输出小写 `compact=true`，符合后端仅接受小写 `true`/`false` 的解析边界。
- **本机自检命令与结果**（复用已有依赖：将主工作树根 `node_modules` 复制到本工作树，未重新 `npm install`；C 盘可用约 48 GB）：
  - `node node_modules/vue-tsc/bin/vue-tsc.js --noEmit -p admin-web/tsconfig.json`：EXIT=0。
  - `node node_modules/vitest/vitest.mjs run admin-web/src`：21 个测试文件 / 137 个用例全部通过。
  - `node ..\node_modules\vite\bin\vite.js build`（`admin-web`）：EXIT=0（仅有既有 >500 kB chunk 体积告警）。
  - `node node_modules/eslint/bin/eslint.js admin-web/src/components/assets/AssetPickerDialog.vue admin-web/src/api/types.ts`：EXIT=0。
  - e2e 未执行：无该弹窗专用组件测试；仓库 `e2e/` 脚本（`verify.mjs`、`decoration06-verify.mjs` 等）需运行中的后端、PostgreSQL 与浏览器环境，本次未启动，不能记为通过。
- **边界**：未推送、未合并 `local/develop`、未改动 `wt\perf-2-1` 与主工作树。

## 11. 09 设置模块实现与全线鉴权改造

### 11.1 数据表与迁移

- 正向：[migrations/20261224180000_create_settings_module.up.sql](migrations/20261224180000_create_settings_module.up.sql)
- 回退：[migrations/20261224180000_create_settings_module.down.sql](migrations/20261224180000_create_settings_module.down.sql)
- 独立时间戳 `20261224180000`，未修改既有迁移。本地 PostgreSQL 17.12 已验证 up → down → up（新库执行 `20261224180000_create_settings_module.{up,down,up}.sql`，最终 `role=5 / permission=41 / role_permission=55` 且表与触发器存在）；`cargo run --bin migrate` 在全新库记录 `20261224180000 create settings module` 成功；集成测试 `settings_migration_down_then_up_reversible` 覆盖 down → up。

表（6 张 + 预置数据）：

| 表 | 说明 |
| --- | --- |
| `role` | `code` 唯一 `uk_role_code`、`name` 唯一 `uk_role_name`、`description`、`is_preset`、`is_system`（仅超管）、`created_at`、`updated_at` |
| `permission` | `code` 唯一 `uk_permission_code`、`name`、`type in (menu,button,api)`、`parent_id`、`module`、`sort_no`；种子 10 个菜单结构码 + 31 个 §5.4 业务鉴权码（共 41 项，角色只保存业务码） |
| `role_permission` | 联合主键 `pk_role_permission (role_id, permission_id)`；外键级联删除 |
| `admin_user` | 手机号密文/哈希/脱敏、Argon2id 密码哈希、`role_id`（单角色，`ON DELETE RESTRICT`）、`is_super`、`status`、`must_change_password`、`failed_count`（`ck_admin_failed >= 0`）、`locked_until`、`last_login_at/ip`、停用审计、`created_by` 与时间；`uk_admin_phone_hash (phone_hash)`、`uk_admin_super (is_super) WHERE is_super = 1` |
| `admin_session` | `token_hash` 唯一（不存明文令牌）、`issued_at/expires_at/last_seen_at/revoked_at`、`ip/user_agent`；`idx_admin_session_user` |
| `operation_log` | 只追加审计：操作人 ID/姓名/角色名快照、`module/action`、对象类型/ID/标签、`before_json/after_json`、`result`、`error_code/request_id`、`ip/user_agent`、`created_at`；`idx_log_created`、`idx_log_actor`、`idx_log_module`、`idx_log_created_id (created_at DESC, id DESC)`（2026-12-29 新增） |

实现补充（未改冻结文档，记录于此）：

- `admin_user.password_history`（jsonb，默认 `[]`）：保存最近密码哈希，用于“不得与最近 3 次重复”（实现检查当前密码 + 历史哈希，实际更严格；负责人已按“严于规格、无安全风险”接受，不改代码，见 §11.4）。
- `role.updated_at`：角色列表“更新时间”字段。
- `operation_log` 触发器 `trg_operation_log_append_only` / `trg_operation_log_no_truncate` 在数据库层拒绝 UPDATE / DELETE / TRUNCATE（错误码 `55000`）；应用 DML 账号权限建议同步 `REVOKE UPDATE, DELETE, TRUNCATE ON operation_log`（迁移账号与应用账号分离约定不变）。
- 预置五类角色：`super_admin`（`is_system=1`，全量 31 个业务码）、`product_ops`、`order_cs`、`finance`、`audit_readonly`；除超管外可改权限，不可删除或改编码。

### 11.2 全线鉴权改造（真实会话 + 服务凭证）

- **后台用户会话**：所有 `/admin/*`（除 `/admin/auth/login`）必须携带 `Authorization: Bearer <token>`；服务端对 token 做 SHA-256 后查询 `admin_session`，联查 `admin_user` 与 `role`。伪造的 `x-operator-id` / `x-permissions` 请求头完全不再读取，无会话时返回 401。
- **会话规则（UX8 改版，2027-01，详见 §43.2）**：签发后 8 小时绝对到期（`expires_at = issued_at + 8h`），不因活动延长；**已移除 30 分钟闲置失效与 30 秒节流 touch**，后台请求不再 `UPDATE admin_session.last_seen_at`（列保留兼容、登录初始化仍为 `issued_at`），`admin_session_expired` 仅判 `revoked_at` 与 `expires_at`（3 参，判定顺序 `revoked_at` → `expires_at` → `status` → `must_change_password`）；退出登录写入 `revoked_at`；停用、重置密码撤销该账号全部会话；改密撤销该账号其他设备会话（当前会话保留）；旧 token 按原因返回 401 `SESSION_EXPIRED`（`details.reason` ∈ `absolute_expired`/`revoked`/`account_disabled` 并带 `details.expires_at`，文案分别为「登录状态已到期，请重新登录」/「登录状态已失效，请重新登录」）；`/admin/auth/me` 返回 `expires_at`。C 端 `user_session` 7 天会话、`session_last_seen_stale` 30 秒节流与 touch 保持不变。
- **登录两阶段（Argon2 移出事务，2026-12-30 性能第二批 2-2）**：`POST /admin/auth/login` 不再在单个事务内完成密码校验，改为「事务一 → 事务外 Argon2 → 事务二」，Argon2id 校验期间不占用数据库连接、不持有 `admin_user` 行锁：
  - **事务一**：按 `phone_hash` 执行 `SELECT ... FOR UPDATE OF u` 读用户。账号不存在（401 `BAD_CREDENTIALS`）、停用（403 `ACCOUNT_DISABLED`）、锁定未到期（423 `ACCOUNT_LOCKED`，`details.remaining_seconds/locked_until`）时回滚事务、按原口径 best-effort 写 `auth.login_fail` 并**直接返回原错误码，不执行 Argon2**；判定「锁定已到期」时在同一事务内清零 `failed_count`、`locked_until = NULL` 并写 `auth.unlock`，随后 `COMMIT` 释放连接与行锁。
  - **事务外校验**：`tokio::task::spawn_blocking` 执行 Argon2id 校验（不阻塞异步工作线程），此时不持有任何连接与行锁。
  - **事务二**：按 `id` 重新 `SELECT ... FOR UPDATE OF u` 读同一行，**重新校验**状态与锁定（停用 / 锁定未到期按原错误码返回；校验期间被并发锁定但此刻已到期，按同一口径自动解锁并写 `auth.unlock`），并**重新核对 `password_hash` 是否与事务外校验所用哈希一致**——不一致（校验期间密码被改）一律按登录失败处理，绝不放行。失败分支以事务二读到的 `failed_count` 为基准累加（`next_count >= MAX_LOGIN_FAILURES` 时加锁），成功分支清零失败计数与锁定、写 `last_login_at/last_login_ip`、插入 `admin_session`、事务内写 `auth.login_success` 后提交，再取 `load_role_permissions` / `build_profile`。保留原分支差异：失败但未锁定 → 提交后 best-effort 写 `auth.login_fail`；锁定分支 → 先 `auth.login_fail`（`ACCOUNT_LOCKED`）再 `auth.lock`；`auth.unlock` 与 `auth.login_success` 仍在事务内写。响应结构、`must_change_password`、`permissions`、手机号脱敏一律不变；不新增迁移、未改表结构。
- **登录并发保护（D5-A，2026-12-30，05 复验后按决策 A 整改）**：进程级全局信号量常量 `LOGIN_VERIFY_PERMITS = 4`（最多 4 个并发）、`LOGIN_VERIFY_WAIT_MS = 300`（排队上限 300ms），实现见 `crates/infra/src/settings/login_guard.rs`，**为代码常量而非环境变量**。
  - **闸门位置：查库之前**。准入判定在 `login()` 最开始、任何数据库访问（含事务一的 `SELECT ... FOR UPDATE`）之前完成：先拿名额，再做任何查库。300ms 内拿到名额则按上面两阶段流程继续；排队超 300ms 直接返回 **429 `LOGIN_BUSY`**（`details.limit = 4`、`details.wait_ms = 300`，无 `field`，消息「登录请求过多，请稍后重试（最多 4 个并发密码校验，排队 300ms）」），沿用现有错误响应封装 `{code,message,field?,details?}`。
  - **饱和期统一 429（瞬时降级）**：饱和期账号「不存在 / 停用 / 锁定未到期 / 正常」四个分支一律返回 429 `LOGIN_BUSY`，**不产生任何 SQL、不开事务、不写 `auth.login_fail`、不计失败次数、不写 `auth.unlock`（不免费解锁）、不签发会话**，也不泄露账号是否存在与状态。这是排队超时的瞬时降级，不是状态判定；非饱和期四个分支的响应码、审计写入位置与条数与改动前完全一致。
  - **名额归还**：名额以 `OwnedSemaphorePermit` 形式持有，事务一 / 事务二早退（401/403/423）、校验成功、校验失败、排队超时（未取得名额）、请求取消、panic 各路径均由 RAII 归还，无泄漏；已取得名额后移入 `spawn_blocking` 闭包，随阻塞任务结束归还。
  - **明确边界（P2-2）**：闸门为**进程级全局**、不按账号或 IP 区分，因此 429 可能跨账号发生——任一账号的登录洪峰会挤掉其它账号的登录请求；名额不跨进程共享，多副本部署时每进程各自 4 个名额与 300ms 窗口。不影响其它接口（`/admin/auth/me` 等在冲击期间仍正常响应）。
  - **明确边界（P2-3）**：饱和期失败计数被稀释——被 429 拦下的尝试不计入 `failed_count`、不写 `auth.login_fail`，因此并发错误密码风暴下的失败累计次数可能少于实际尝试次数，锁定时刻相应推迟；但**一旦进入流程即无丢失更新**：已准入的每次失败恰计 1 次，计满 `MAX_LOGIN_FAILURES` 必然锁定且只写一条 `auth.lock`，不会因 429 而出现「计数少于已验证失败数」的不一致。
  - 不新增迁移、不改表结构；不限制同一账号的合法并发（非饱和期 4 个以内并发正常通过）。
- **首次改密限制**：`must_change_password = 1` 时仅放行 `/admin/auth/change-password` 与 `/admin/auth/logout`，其余后台接口返回 403 `PASSWORD_CHANGE_REQUIRED`（鉴权提取器按请求路径统一拦截）。
- **权限码与超管旁路**：权限来源为 `role_permission JOIN permission` 的业务码（`type <> 'menu'`）；`is_super = 1` 的账号旁路全部权限检查。09 写接口统一要求 `role:write`；09 读接口登录即用；01 读写沿用既有口径（写 `product:write`/`product:schedule`，读已认证）；05 沿用 `asset:read/upload/manage` 与 `purge` 超管；08 沿用 `inventory:read/in/out/stocktake`。缺失权限返回 403 `FORBIDDEN` 且不进入业务写库；09 写接口的权限拒绝额外写入 `operation_log` 失败记录。
- **服务间内部接口**：`/internal/inventory/{lock,deduct,release,initial-stock}` 与 `/internal/assets/references`（POST/DELETE）不再接受后台用户会话或 `x-permissions`，改为请求头 `x-service-token` 与启动环境变量 `SERVICE_API_TOKEN` 常量时间比对；缺失 / 错误凭证返回 401 `UNAUTHORIZED`，未配置 `SERVICE_API_TOKEN` 返回 503 `SERVICE_AUTH_NOT_CONFIGURED`。内部库存操作人记为系统（`operator_id = NULL`，流水 `operator_name = system`）。
- **C 端令牌隔离**：小程序 token 不属于后台会话表，调用 `/admin/*` 一律 401，不返回任何后台数据；`/mp/*` 保持公开只读。

### 11.3 接口清单

公共 / 会话：

| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| POST | `/admin/auth/login` | 公开 | 手机号 + 密码；严格按 §6.2 六步判定；成功返回 `token/expires_at/must_change_password/user/permissions`；失败按账号累计，第 5 次返回 423 `ACCOUNT_LOCKED`（`details.remaining_seconds/locked_until`）；两阶段流程见 §11.2；并发闸门在**查库之前**判定：排队超 300ms 一律返回 429 `LOGIN_BUSY`（`details.limit/wait_ms`），饱和期四个分支统一 429 且不产生任何 SQL、不写审计、不计失败次数 |
| POST | `/admin/auth/logout` | 登录 | 当前会话立即失效，写日志 |
| POST | `/admin/auth/change-password` | 登录（含首次改密） | 校验原密码、强度 8–20 含大小写与数字、最近密码不得复用；成功后撤销其他会话并清 `must_change_password` |
| POST | `/admin/auth/self-reset` | 仅 `super_admin`（`is_super=1` 或角色 `super_admin`） | 超管自助重置自己的手机号与/或密码：`{current_password, new_phone?, new_password?}`（`current_password` 兼容别名 `old_password`，至少提供一个新字段）；校验当前密码、手机号 11 位且不与其他账号重复、密码强度与最近 3 次复用规则；响应 `{account_id, changed_fields, other_sessions_revoked}`；**选择保留当前会话**：改密成功后仅吊销该账号其他会话，仅改手机号不吊销；审计 `auth.self_reset` 只记 `changed_fields` 字段名，不含手机号/密码值；非超管 403 `FORBIDDEN` |
| GET | `/admin/auth/me` | 登录 | 当前账号资料与权限码列表 |

子账号（写需 `role:write`，读登录即用）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/admin/settings/accounts` | 列表；`keyword`（姓名/手机号/脱敏号）、`role_id`、`status`、`page`、`page_size` |
| GET | `/admin/settings/accounts/{id}` | 详情（手机号仅脱敏值） |
| POST | `/admin/settings/accounts` | 创建；姓名 2–20 字、手机号 11 位、角色存在、初始密码可指定或系统生成（响应 `generated_password`）；`must_change_password=1`；手机号重复 409 `PHONE_EXISTS`（含停用账号，附原账号状态） |
| PATCH | `/admin/settings/accounts/{id}` | 编辑姓名、角色、备注；手机号不可改；超管不可降级、不可分配超管角色；角色变更后下一次请求实时按新权限判定 |
| DELETE | `/admin/settings/accounts/{id}` | 固定拒绝：最后/唯一超管（`is_super=1` 或角色 `code=super_admin`）409 `SUPER_ADMIN_PROTECTED`（“系统必须保留唯一超管”）、自己 409 `SELF_PROTECTED`、普通账号 409 `ACCOUNT_DELETE_NOT_ALLOWED`；写失败日志 |
| POST | `/admin/settings/accounts/{id}/disable` | 停用；`reason` 必填、`note` 可选；会话立即失效；最后/唯一超管（`is_super=1` 或角色 `code=super_admin`）或自己 409 `SUPER_ADMIN_PROTECTED` / `SELF_PROTECTED` 并写失败日志 |
| POST | `/admin/settings/accounts/{id}/enable` | 启用；清停用审计、失败计数与锁定 |
| POST | `/admin/settings/accounts/{id}/reset-password` | 重置密码（`new_password` 可选，缺省生成并返回 `generated_password`）；撤销全部会话，`must_change_password=1` |
| POST | `/admin/settings/accounts/{id}/unlock` | 手动解锁；`reason` 必填；未锁 409 `ACCOUNT_NOT_LOCKED`；清零失败计数并写日志 |

角色与权限（写需 `role:write`，读登录即用）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/admin/settings/permissions` | 权限树（10 菜单 + 31 业务码，共 41 项；菜单为结构码） |
| GET | `/admin/settings/roles` | 角色列表（名称、类型、成员数、权限数、更新时间） |
| GET | `/admin/settings/roles/{id}` | 角色详情 + 已保存业务权限码 |
| POST | `/admin/settings/roles` | 新建自定义角色；名称 2–12 字唯一、编码可选（缺省 `custom_xxxxxxxx`）、权限码可选；未知码 400 `UNKNOWN_PERMISSION_CODE` |
| PATCH | `/admin/settings/roles/{id}` | 编辑名称/说明；编码不可改（预置 409 `SYSTEM_ROLE_PROTECTED`，自定义 409 `ROLE_CODE_IMMUTABLE`）；超管角色 409 `SYSTEM_ROLE_PROTECTED` |
| DELETE | `/admin/settings/roles/{id}` | 超管角色 409 `SYSTEM_ROLE_PROTECTED`；被成员引用 409 `ROLE_IN_USE`（`details.member_count` + 前 3 名成员）；预置角色未引用 409 `SYSTEM_ROLE_PROTECTED`；自定义空角色删除成功并写日志 |
| PUT / POST | `/admin/settings/roles/{id}/permissions` | 单事务全量覆盖权限；菜单码可传但不落库；未知码 400 `UNKNOWN_PERMISSION_CODE`；超管 409 `SYSTEM_ROLE_PROTECTED`；写前后值差异日志 |

操作日志（登录即用）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/admin/settings/logs` | 筛选：`actor_id` / `actor`（ID 或姓名/角色模糊）、`module`、`action`、`result`（`1/0/success/fail/成功/失败`）、`from` / `to`（RFC3339 或 `YYYY-MM-DD`）、`page`、`page_size`；默认近 7 天倒序；强制 `created_at >= now - 365 天`，请求窗口早于保留期附 `retention_notice` |
| GET | `/admin/settings/logs/{id}` | 只读详情（前后值、IP、请求 ID、UA）；超期 404 `LOG_EXPIRED`；不提供 PUT/DELETE（405） |

### 11.4 口径、冲突与未覆盖

- **S-E-01 已由 02 覆盖（2026-12-25）**：02 用户详情接口已实现。按 02 文档口径：普通详情对具备 `user:read` 的商品运营返回 200 且手机号脱敏；申请完整手机号（`?include_phone=true`）但无 `user:phone:read` 返回 403 `FORBIDDEN`、不返回手机号并写 `user.phone_view` 失败审计；用户列表始终脱敏。对应测试 `user_tests.rs::user_s_e_01_product_ops_detail_phone_denied_and_list_masked`。其余 §8 正常 15 条 / 异常 25 条均已转为 `settings_tests.rs` 断言。
- **换角色后会话口径冲突**：S-BR-AUTH-06 写“换角色后旧会话立即失效”，S-BR-ACC-06 / S-N-07 / S-N-14 写“变更角色后下一次请求按新权限判定”。实现选择保留会话、每次请求实时读取角色权限（下一次请求即按新权限放行/拒绝），未在换角色时撤销会话；已记录待负责人确认。
- **预置角色删除冲突**：S-E-03 要求被引用财务角色删除返回 `ROLE_IN_USE`，S-E-22 要求未引用预置角色删除返回 `SYSTEM_ROLE_PROTECTED`。实现顺序：系统超管角色固定 `SYSTEM_ROLE_PROTECTED`；其余预置角色先统计成员，有引用返回 `ROLE_IN_USE`，无引用返回 `SYSTEM_ROLE_PROTECTED`。
- **09 写权限码**：§5.4 仅列 `role:write`、`shop:manage` 等设置类写权限且要求“不再新增未列出的业务码”。实现不新增码，09 全部写操作统一校验 `role:write`，读操作登录即用；`shop:manage` 已入权限树供 06 使用。
- **密码历史（按接受，不修）**：实现保存最近 3 个历史哈希并同时校验当前密码，实际阻止复用“当前 + 前 3 次”共 4 个密码，比规格“不得与最近 3 次重复”的最低要求多拦 1 个；仅轻微可用性收紧，无安全风险。负责人 2026-12-27 已决定不改代码，按“严于规格、无安全风险”接受，并在 [PROJECT.md](PROJECT.md) §7 标注“按接受，不修”。
- **日志脱敏精确匹配密码字段（D-03 已修复，2026-12-27）**：`sanitize_log_value` 对密码类字段改为按精确字段名剔除（`password/old_password/new_password/confirm_password/confirm_new_password/current_password/password_hash/password_history`），保留 `must_change_password`；`secret/token/hash/cipher` 仍按既有子串规则剔除。改密日志 before/after 恢复 `must_change_password` 布尔值，密码类字段仍不落库；单测见 `crates/domain/src/settings.rs`，集成断言见 `settings_tests.rs::settings_log_password_change_keeps_must_change_password`。修复提交 `63663bc`。
- **`account.update` 仅记录变更字段（D-04 已修复，2026-12-27）**：`update_account` 的 before/after 只包含实际变化的键（`name`；角色变化时 `role_id/role_name`；`remark`）；无任何变化时仍写成功日志，before/after 为空对象 `{}`，不伪造差异。集成断言见 `settings_tests.rs::settings_n_08_log_detail_is_readonly_with_diff`。修复提交 `63663bc`。
- **测试辅助角色并发冲突（O-05-04 已修复，2026-12-27）**：`tests/common/mod.rs` 的 `auth_token` 角色名追加 schema 哈希后缀，插入改为 `ON CONFLICT DO NOTHING` 后按 `code` 执行 `SELECT ... FOR UPDATE`，消除并发请求撞 `uk_role_name`；并发回归重复运行通过。修复提交 `63663bc`。
- **会话续期（UX8 改版后）**：8 小时为签发后绝对到期，不因活动延长；30 分钟闲置判定与 `last_seen_at` 30 秒节流刷新已移除（见 §11.2 与 §43.2），后台会话不再有闲置失效，亦不因请求续期。
- **操作日志列表口径（2026-12-29 性能优化第一批②）**：`list_logs` 列表 SELECT 仅取响应所需 13 列（去掉随后丢弃的 `before_json/after_json/request_id/user_agent`，独立 `LogListRow` 映射，详情 `get_log` 仍取全部字段不变）；过滤改为 `QueryBuilder` 动态参数化（仅拼非 None 条件，`actor_id` 与 `actor_like` 任意组合均保持严格 `AND` 语义与括号边界，去掉冗余 `created_at >= cutoff` 因 `effective_from >= cutoff` 恒成立），每页仍 2 条 SQL（COUNT + 分页列表），排序 `ORDER BY created_at DESC, id DESC` 由 `idx_log_created_id` 覆盖无排序；**COUNT 保持实时查询，不加缓存**（D2 方案 A）。
- **操作日志全局覆盖（2026-12-27 已修复元数据缺口）**：`shop-api` 默认将 01/05/08 既有 `OperationLogGateway` 落库实现替换为 `SqlOperationLogGateway`（写入同一 `operation_log`，含操作人/角色快照与脱敏）；现已由统一请求上下文中间件补齐 `ip/user_agent/request_id`，覆盖 01/03/04/05/06/07/08/10 全部经该网关的后台成功写日志，详见 §19。09 登录/设置日志与 02 用户后台日志仍直接写入并保持原口径；各模块失败/拒绝日志语义不变。
- **归档清理**：S-LOG-07（P1）超期归档清理任务本期未实现；查询与详情已强制 1 年保留边界并返回提示。
- **手机号加密**：`phone_cipher` 使用 AES-256-GCM；密钥取 `PHONE_ENCRYPTION_KEY`（64 位 hex 或 base64 32 字节），未配置时使用开发兜底值并记录为生产必配项。密码使用 Argon2id（默认 m=19456KiB / t=2 / p=1，可环境变量调整；集成测试下调为 m=4096 / t=1）。
- **鉴权切换对既有测试的修改**：`tests/common/mod.rs` 将 `x-operator-id/x-permissions` 适配替换为惰性创建角色/子账号/会话并签发真实 Bearer 令牌，新增 `request_on`、`internal_request`、`request_with_headers`；`product_admin_tests.rs`（9 处直接 `request` 调用）与 `schedule_tests.rs`（1 处）改为传 `&env` / `request_on`；`inventory_tests.rs` 的 `inv_e_07_e_16_permissions_enforced_server_side` 内部接口断言由“缺少 `inventory:internal` 返回 403”改为“用户会话/错误凭证/缺失凭证返回 401 UNAUTHORIZED”；`asset_tests.rs` 中 4 处 `ASSET_INTERNAL` 内部引用调用改走服务凭证，1 处 `ASSET_READ` 调内部接口由期望 403 改为 401 UNAUTHORIZED；其余用例业务断言未改。
- **子账号列表关键词分流（D-01 修复）**：`GET /admin/settings/accounts` 的 `keyword` 按输入形态分流：完整 11 位有效手机号（`is_valid_phone`）仅按 `phone_hash` 精确匹配；其余关键词（姓名/脱敏号/部分数字）走 `name ILIKE OR phone_masked ILIKE` 模糊匹配（`%`/`_` 转义）。
- **新增测试**：`crates/api/tests/settings_tests.rs`（39 项：§8 断言、伪造头/C 端令牌、迁移 down→up、自动解锁与密码历史、改密日志脱敏保留 `must_change_password`、`account.update` 仅变更字段与无变化空差异、子账号完整手机号与模糊关键词搜索等）。

### 11.5 自检结果

- `cargo fmt --all -- --check` 通过；`cargo clippy --workspace --all-targets -- -D warnings` 通过；`cargo test --workspace` 通过（全量测试数见提交说明与本文件历史）。
- 真实 PostgreSQL 17.12 上验证迁移 up → down → up、`cargo run --bin migrate` 与全量集成测试。
- 全量测试 178 项通过：01 商品 `category_tests` 11 + `product_admin_tests` 26 + `schedule_tests` 4 + `product_mp_tests` 8；05 素材 `asset_tests` 36 + `asset_gateway_tests` 7；08 库存 `inventory_tests` 32 + `inventory_gateway_tests` 2；09 设置 `settings_tests` 38；单元测试 domain 9 + infra 5（含 09 crypto 3 项）。
- 实现提交 `eaa0b62` 已推送 `main`；CI [run 51616751909](https://github.com/hopezhongyuan/hope_rust_traeteam_1220/actions/runs/51616751909) `success`（Format / Clippy / Migration / Test 全绿）。
- D-01 修复后本地复验：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`（178 项）与 `npm run test:e2e`（52 项）全部通过；回归用例 `settings_acc_01_list_accounts_search_full_phone_and_fuzzy_keyword` 覆盖完整手机号 `phone_hash` 检索与非 11 位姓名/脱敏号模糊检索。
- 低风险缺陷收口（2026-12-27，修复提交 `63663bc`）：D-03/D-04/D-02-01/O-05-04 已修复并补回归；D-02 按负责人决定「按接受，不修」。本地复验 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`（474 项，含新增 4 项回归）与 `npm run test:e2e`（186 项）全部通过；并发角色测试连续 15 轮通过。

## 12. 02 用户模块实现

### 12.1 数据表与迁移

- 正向：[migrations/20261225120000_create_user_module.up.sql](migrations/20261225120000_create_user_module.up.sql)
- 回退：[migrations/20261225120000_create_user_module.down.sql](migrations/20261225120000_create_user_module.down.sql)
- 独立时间戳 `20261225120000`，未修改既有迁移。本地 PostgreSQL 17.12 在全新库验证：`cargo run --bin migrate` 记录 `20261225120000 create user module` 成功；执行 down → up 成功，表/序列/函数/触发器均可逆；集成测试 `user_migration_down_then_up_reversible` 覆盖 down → up 与约束/种子检查。

表：

| 表 | 说明 |
| --- | --- |
| `"user"`（文档名 `user`，PostgreSQL 保留字需双引号） | 用户主档：`user_no`（`U` + 6 位，序列 `user_no_seq` 从 100001 起）、昵称、头像 URL、手机号密文/哈希/脱敏、等级值与等级名快照、状态（1 正常 / 0 禁用）、注册/最近登录、禁用审计、`version` 乐观锁；`uk_user_phone_hash (phone_hash)`、`uk_user_no (user_no)`、`idx_user_status_registered (status, registered_at DESC, id DESC)`、`idx_user_registered`、`idx_user_level`；`CHECK` 状态/编号格式/昵称 2–20 字 |
| `user_identity` | 第三方绑定：`user_id`、`provider='wechat'`、`openid`（`uk_identity_openid` 唯一）、`unionid`（可空，`idx_identity_unionid`）、`bound_at`、`unbound_at`（换绑后旧记录保留并写解绑时间） |
| `user_level` | 等级值只读表：预置 1 普通会员 / 2 银卡会员 / 3 金卡会员 / 4 钻石会员；02 不提供修改接口 |
| `point_account` | 积分账户：`balance/total_earned/total_spent`（`CHECK >= 0`）、`version` |
| `point_ledger` | 积分流水：带符号 `change_amount`（`CHECK <> 0`）、`balance_after`（`CHECK >= 0`）、`biz_type/biz_id/idempotency_key`（`uk_point_idem` 唯一）、`remark`、`created_at`；`idx_point_ledger_user (user_id, id DESC)` |
| `balance_account` | 余额账户（分）：`balance_cents`（`ck_balance_non_negative CHECK >= 0`）、`version` |
| `balance_ledger` | 余额流水（分）：`change_cents`、`balance_after_cents`、`biz_type IN ('commission','commission_reversal')`、`biz_id`、`idempotency_key`（`uk_balance_idem` 唯一）、`remark`；`idx_balance_ledger_user (user_id, id DESC)` |
| `user_status_log` | 状态/绑定/资料审计：`action IN ('disable','enable','rebind','login','profile_update')`、`reason`、`operator_id/operator_name`（管理员或 `system`）、`before_status/after_status`、`created_at` |
| `user_session`（实现补充） | C 端登录态：`token_hash` 唯一（不存明文）、`issued_at/expires_at/last_seen_at/revoked_at`、`ip/user_agent`；7 天绝对到期 |
| `wechat_code_usage`（实现补充） | 微信登录/手机号 code 单次使用记录：`code_hash` 主键、`purpose IN ('login','phone')`、`used_at/expires_at`（5 分钟），防重放 |
| `point_ledger_archive` / `balance_ledger_archive`（实现补充） | 超 2 年流水归档表（原字段 + `archived_at`），供归档清理后追溯；不提供导出接口 |

流水只追加：触发器 `trg_*_ledger_append_only` 拒绝 UPDATE/DELETE（DELETE 仅在事务内 `SET LOCAL app.ledger_archive = 'on'` 时放行，供归档任务使用），`trg_*_ledger_no_truncate` 拒绝 TRUNCATE。

### 12.2 接口清单

全局沿用既有约定：响应为 JSON；错误 `{code,message,field?,details?}`；`ErrorKind` 映射 400/401/403/404/409/413/415/503。小程序登录/刷新不在后台会话表，后台令牌与 C 端令牌互不识别。

小程序（`/mp/auth/*` 公开或自带 C 端令牌；`/mp/me*` 需 `Authorization: Bearer <C 端会话令牌>`）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| POST | `/mp/auth/login` | 请求 `{code, phone_code?, confirm_rebind?, agreed_terms, agreed_privacy, agreement_version?}`；两个协议必须同时为 true（否则 400 `AGREEMENT_REQUIRED`），版本号仅上报/记入登录审计，版本策略归 06。code 换 openid/unionid；openid 已绑定直接签发登录态（`status=authenticated`）；未绑定且无 `phone_code` 返回 `status=phone_required`（不建号、不签发）；手机号绑定其他账号且未 `confirm_rebind` 返回 409 `PHONE_BOUND_OTHER`（`details.phone_masked/rebind_required`，不建号不合并）；`confirm_rebind=true` 执行换绑（解绑旧 openid、撤销旧会话、写 `rebind` 审计、资产/等级保留）后登录。code 过期/伪造/重放 401 `CODE_INVALID`；禁用 403 `ACCOUNT_DISABLED`；手机号授权拒绝/解密失败 400 `PHONE_AUTH_FAILED` 且不落库 |
| POST | `/mp/auth/refresh` | 以当前 Bearer 刷新：签发新令牌并撤销旧会话（旧 token 立即失效），7 天到期；禁用用户 403 `ACCOUNT_DISABLED` 不签发；后台令牌/失效会话 401 |
| POST | `/mp/auth/logout` | 撤销当前 C 端会话 |
| GET | `/mp/me` | 个人中心：`user_no/nickname/avatar_url/avatar_is_default/phone_masked/level_value/level_name/status/points{balance,total_earned,total_spent}/balance{balance_cents,balance_yuan}/profile_completed/need_profile/version/registered_at/last_login_at`；永不返回全量手机号、密文或哈希 |
| PATCH / PUT | `/mp/me/profile` | 请求 `{nickname?, avatar_object_key?, avatar_url?, version?}`；昵称 trim 后 2–20 字（否则 400 `VALIDATION_ERROR` field `nickname`）；头像仅接受自己 `user-avatar/{user_id}/` 前缀的 OSS 对象 key（先凭据直传），服务端 HEAD + 前缀解码校验 ≤2MB、真实 jpg/png/webp、1:1，失败保留原头像；直接传 `avatar_url`（如微信临时链接）400 `AVATAR_URL_NOT_ALLOWED`；`version` 可选，传入时做乐观锁校验：与当前版本不匹配且内容不同返回 409 `{"code":"VERSION_CONFLICT","message":"资料已被修改，请刷新后重试","field":"version"}`，同内容重复提交幂等返回 200 当前资料（不递增版本）；不传 `version` 保持内容幂等（同内容 200 不递增，不同内容更新并 `version + 1`） |
| POST | `/mp/me/avatar-ticket` | 请求 `{filename, size_bytes, mime?}`；校验 jpg/jpeg/png/webp、≤2MB（3MB 413 `AVATAR_TOO_LARGE`）、MIME 一致；返回 OSS 直传凭据 `{object_key,upload_url,headers,expires_at}`；OSS 未配置 503 `OSS_NOT_CONFIGURED` |
| GET | `/mp/me/points/ledger?page=&page_size=&biz_type=` | 积分流水分页：每页最多 20，按 `id DESC`，返回 `items/total/page/page_size/has_more/account` |
| GET | `/mp/me/balance/ledger?page=&page_size=&biz_type=` | 余额流水分页：同上，金额整数分并附 `balance_yuan` |

后台用户（需后台会话；权限码仅使用 09 §5.4 清单 `user:read` / `user:write` / `user:phone:read`，超管旁路）：

| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| GET | `/admin/users` | `user:read` | 筛选：`keyword`（用户 ID 精确、昵称模糊、手机号前缀 ≥3 位）、`level_value`、`status`、`page`、`page_size`（默认 20，最大 100）；默认 `registered_at DESC`；列表手机号始终脱敏，不返回密文/全量号/微信 openid/unionid；每行 `avatar_url` 仅返回已同步到自有存储的头像地址，未同步（默认占位）或疑似微信临时链接返回空串 `""` 且 `avatar_is_default=true` |
| GET | `/admin/users/{id}` | `user:read` | 详情：`AdminUserItem` 全字段 + 绑定列表（openid/unionid 脱敏）+ 积分/余额账户 + 最近 20 条状态审计 + 禁用操作人姓名；`phone_full` 默认仅在有 `user:phone:read` 时返回全量并写 `user.phone_view` 成功审计；无权限时返回脱敏；显式 `?include_phone=true`（别名 `full_phone`）但无 `user:phone:read` 返回 403 `FORBIDDEN`、不返回手机号并写失败审计 |
| GET | `/admin/users/{id}/points/ledger` | `user:read` | 后台积分流水分页（口径同小程序） |
| GET | `/admin/users/{id}/balance/ledger` | `user:read` | 后台余额流水分页（口径同小程序） |
| POST | `/admin/users/{id}/disable` | `user:write` | 请求 `{reason, note?}`；原因限 `违规 / 异常交易 / 账号安全 / 其他`（兼容英文别名），可补充说明；重复禁用 409 `USER_ALREADY_DISABLED`（消息「已是禁用状态」，不重复写审计）；成功改状态、写 `disable` 审计（操作人/前后状态/原因）、撤销全部 C 端会话、写 `operation_log`（`user.disable`，摘要含脱敏手机号）；无权限 403 且写失败审计 |
| POST | `/admin/users/{id}/enable` | `user:write` | 恢复状态、清空禁用字段、写 `enable` 审计与 `operation_log`（`user.enable`）；已正常 409 `USER_ALREADY_ENABLED`；历史流水与资产不变，旧会话不复活 |

内部契约（`x-service-token` 服务凭证，`ServiceAuth`；后台/C 端令牌一律 401）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| POST | `/internal/users/{user_id}/points/change` | 10 营销记账：`{change_amount(带符号非 0), biz_type, biz_id, idempotency_key, remark?}`；幂等键必填（缺失/空白 400 `IDEMPOTENCY_KEY_REQUIRED`）；重复键同负载返回原流水（`idempotent=true`），不同负载 409 `IDEMPOTENCY_CONFLICT`；扣减后 <0 返回 409 `INSUFFICIENT_POINTS`，不写负向流水；账户与流水同事务，更新 `total_earned/total_spent` |
| POST | `/internal/users/{user_id}/balance/credit` | 04 佣金入账：`{amount_cents(>0), biz_id, idempotency_key, remark?}`；`biz_type=commission`；幂等键必填；账户与流水同事务；重复回调返回原流水与当前余额（`idempotent=true`） |
| POST | `/internal/users/{user_id}/balance/reversal` | 04 退款回冲扣款：`{amount_cents(>0), biz_id, idempotency_key, remark?}`；`biz_type=commission_reversal`，流水 `change_cents=-amount_cents`；条件更新 `WHERE balance_cents >= $amount` 不足 409 `INSUFFICIENT_BALANCE` 不写负余额、不写流水；幂等口径同上 |

### 12.3 鉴权与登录态口径

- **C 端会话独立**：`user_session` 与 09 `admin_session` 分离；C 端令牌调 `/admin/*` 或内部接口 401，后台令牌调 `/mp/me`、`/mp/auth/refresh` 等 401（覆盖 09 S-E-16）。
- **有效期与续期**：签发后 7 天绝对到期（`now >= expires_at` 判过期，与 `last_seen_at` 新旧无关）；`POST /mp/auth/refresh` 轮换令牌（旧会话立即撤销）；`last_seen_at` 按 30 秒节流刷新（与后台同一 `session_last_seen_stale` 判定与 SQL 条件守护：`now - last_seen_at >= 30s` 才执行 `UPDATE user_session ... WHERE id = $1 AND last_seen_at <= $2 - interval '30 seconds'`，`status != 1` 与 `revoked_at` / `expires_at` 校验顺序与错误码不变且先于更新，无会话/失效会话不新增查询与 401）。
- **请求级状态校验**：`MpUser` 提取器每次请求联查用户状态；禁用后下一次请求立即 403 `ACCOUNT_DISABLED`（不返回任何业务数据），刷新同样 403；禁用时同时撤销全部 C 端会话，启用后旧令牌不复活。
- **换绑**：`user_identity` 以 openid 唯一；换绑将旧 active 记录写 `unbound_at`（保留历史），新 openid 绑定同一 `user_id`，撤销该用户全部会话（旧 token 立即 401），写 `rebind` 审计（openid 脱敏）。
- **权限**：后台写/读/看全量手机号分别使用 09 §5.4 既有 `user:write` / `user:read` / `user:phone:read`，未新增权限码；权限拒绝写 `operation_log` 失败记录（手机号仅脱敏）。

### 12.4 微信平台适配边界（未真实联调）

- 契约：`shop_domain::user::WechatGateway`（`exchange_login_code` 与 `resolve_phone`），测试与运行可通过 `AppState::with_user_service` / 环境变量装配。
- `RealWechatGateway`（`WECHAT_ADAPTER=real`，默认）：按微信官方协议调用 `GET /sns/jscode2session` 与 `POST /wxa/business/getuserphonenumber`（access_token 由 `GET /cgi-bin/token` 获取并按 `expires_in-120s` 缓存）；配置项 `WECHAT_APP_ID`、`WECHAT_APP_SECRET`、`WECHAT_API_BASE`（默认 `https://api.weixin.qq.com`）、`WECHAT_REQUEST_TIMEOUT_SECS`（默认 10）；未配置时返回 503 `WECHAT_NOT_CONFIGURED`。**本环境无法访问微信平台，Real 适配仅编译与单测「未配置返回 NotConfigured」，未与真实微信接口/真机小程序联调，不得视为已联调。**
- `MockWechatGateway`（测试替身）：集成测试直接注入；`WECHAT_ADAPTER=mock` 仅在 `APP_ENV` 为 `development`/`test`（或未设置）时生效，用于本地/隔离环境手工验证；`production` 下设 mock 启动直接失败（§21.1）。约定格式：
  - 登录 code：`mock-login:<unix_secs>:<openid>:<nonce>[:<unionid>]`（5 分钟窗口，nonce 保证同秒多请求 code 不同）；
  - 手机号 code：`mock-phone:<unix_secs>:<11 位手机号>:<nonce>`；`mock-phone-denied` → 授权拒绝；`mock-phone-decrypt-fail` → 解密失败。
- **不落微信临时链接**：头像走「`POST /mp/me/avatar-ticket` → 客户端直传 OSS → `PATCH /mp/me/profile` 提交 `avatar_object_key`」，服务端按 OSS HEAD 长度、文件头真实类型与真实宽高校验；默认头像为占位路径 `/assets/default-avatar.png`（前端按 `avatar_is_default` 渲染默认态）。
- 手机号沿用 09 方案：`PHONE_ENCRYPTION_KEY` 下 AES-256-GCM（`v1:<nonce>:<cipher>`）+ 09 `hash_phone` SHA-256 检索 + `phone_masked`；日志与 `operation_log` 仅写脱敏值（沿用 `sanitize_log_value`）。

### 12.5 实现口径与取舍

1. **表名 `"user"`**：需求文档表名为 `user`，PostgreSQL 中为保留字，迁移与查询统一使用双引号 `"user"`，不改业务表名。
2. **手机号哈希**：按任务要求沿用 09 现有方案（`hash_phone` 为统一 SHA-256、非逐用户加盐），与 09 `admin_user` 一致，便于后续检索口径统一；未新造加密格式。
3. **登录两步与 code 消耗**：openid 未绑定且未带 `phone_code` 返回 200 `status=phone_required`（不建号、不签发 token）；本次登录 code 已记入 `wechat_code_usage`，客户端需重新 `wx.login`。此路径用于「openid 未绑定：进入手机号绑定」。
4. **协议校验范围**：按 Q/06 归属仅校验 `agreed_terms && agreed_privacy` 且必填；`agreement_version` 可选，上报后写入登录审计 reason（如「微信登录（协议版本 v1）」），不解析条款版本；06 条款模块上线后接管版本与同意校验。
5. **openid 唯一与旧 openid**：`uk_identity_openid` 全表唯一，换绑保留旧记录（`unbound_at`）；旧微信换绑后再次登录视为未绑定（需重新走手机号绑定，U-E-15），若再次用原手机号登录并显式确认换绑则更新同一 openid 行重新绑定。`§6.2`「openid 未绑定 + 手机号已绑同一用户」在用户无其他 active openid 时直接绑定并登录。
6. **手机号前缀检索（U-BR-ADM-01）**：后台列表关键字为纯数字且 ≥3 位时按解密后手机号前缀匹配（11 位等价精确）；昵称走大小写不敏感子串、用户 ID 精确。当前实现先在 SQL 按状态/等级过滤，再在服务内存中解密手机号做前缀匹配与分页，使 1,286 用户测试场景准确且不落明文索引；用户量大时后续可增加前缀索引表（已记录取舍）。列表手机号永远脱敏。
7. **S-E-01 与手机号权限口径**：普通详情（`user:read`）返回 200 且仅脱敏；显式申请完整手机号（`?include_phone=true` / `full_phone=true`）且无 `user:phone:read` 返回 403 `FORBIDDEN` 并写失败审计，有权限则返回 `phone_full` 并写成功审计（审计只存脱敏号）。默认详情在有 `user:phone:read` 时返回全量并写审计，UI 可按需传 `include_phone=false` 强制脱敏。该口径同时满足 02 U-E-16 与 09 S-E-01。
8. **资料版本幂等（D-02-02 已端到端启用，2026-12-27）**：`GET /mp/me` 及登录/刷新返回的 `user` 对象均返回资料 `version`（初始 0，每次实际修改 +1）；`PATCH/PUT /mp/me/profile` 的 `version` 为可选乐观锁——传入时与当前版本不匹配且内容不同返回 409 JSON `{"code":"VERSION_CONFLICT","message":"资料已被修改，请刷新后重试","field":"version"}`；同内容重复提交（无论版本是否匹配）返回 200 当前资料（不递增版本、不重复写审计）；与当前版本匹配且内容不同则更新并递增版本；不传 `version` 保持旧版小程序内容幂等行为（同内容 200 不递增，不同内容更新并递增版本，不返回 409）。仅改 `/mp/me` 与 `/mp/me/profile`，未改 PC 后台用户管理接口。资料是否完善按「头像非默认且昵称非默认」推导（未加额外列），`need_profile` 为 `!profile_completed`。
9. **头像校验与默认头像**：上传凭据先校验扩展名/大小（≤2MB）/MIME；完成时以 OSS 实际对象长度、文件头真实类型、真实宽高与 1:1 校验（不信任客户端上报尺寸）；非 1:1 400 `AVATAR_NOT_SQUARE`、超大 413 `AVATAR_TOO_LARGE`、非图片/类型不符 415；失败不改 `avatar_url`。`avatar_url` 字段直传一律拒绝。
10. **流水保留与归档（U-E-17）**：Q-03 写「导出与归档不在本期」，但 U-E-17 在异常断言清单中；实现为最小归档机制：超 730 天流水由 `UserService::archive_expired_ledgers(now)` 在单事务内移入 `*_ledger_archive`（不修改余额与累计值），`shop-api` 启动后及每 6 小时执行；不提供导出/查询归档 API（仅数据库可追溯）。流水触发器仅在该归档事务的 `app.ledger_archive='on'` 下允许 DELETE，其它 UPDATE/DELETE/TRUNCATE 均被数据库拒绝。
11. **积分类型与错误码**：10 营销未定 biz_type 清单，02 不做白名单，仅存调用方传入值；测试验证 10 定义类型可入流水且不包含「抵现」「签到」；积分不足用 409 `INSUFFICIENT_POINTS`，余额不足用 409 `INSUFFICIENT_BALANCE`。幂等键仅校验必填与长度（积分 64 / 余额 80），不强制前缀，推荐格式 `commission:{biz_id}` / `commission_reversal:{biz_id}`；并发以账户行 `FOR UPDATE` + 条件更新 + 唯一约束兜底，冲突回滚后重查原流水返回。
12. **审计归属**：`user_status_log` 记录 `disable/enable/rebind/login/profile_update`（需求列出的 3 类 + 登录/资料修改审计需求）；后台禁用/启用/手机号查看另写 09 `operation_log`（module=`user`，含操作人/角色快照、脱敏手机号、请求 IP/UA/request_id）。未登录 C 端用户审计 `operator_id=NULL`、`operator_name='system'`。
13. **后台列表分页行为**：默认 20、最大 100；与 02 文档一致的 `registered_at DESC` 排序；`page` 越界返回空数组且 total 仍为筛选后总数，不报错。
14. **默认等级与用户编号**：`user_no` 由 `user_no_seq` 生成 `U` + 6 位（`U100001` 起），全局唯一且无修改接口；新用户默认等级取 `user_level` 中 1 的启用记录（普通会员），快照 `level_name`。`10` 更新等级时直接更新 `"user".level_value/level_name`，02 只读展示。
15. **禁用用户请求体校验（D-02-01 已修复，2026-12-27）**：`POST /admin/users/{id}/disable` 改为接收 `Result<Json<...>, JsonRejection>` 并映射为统一 JSON 400 `VALIDATION_ERROR`：缺 `reason` / 类型错误返回 `field=reason`，非法 JSON 返回 JSON 400；空 `reason` 继续由领域校验返回 `field=reason`。仅影响该接口，未改其他接口既有 JSON 提取行为。集成断言见 `crates/api/tests/user_tests.rs::user_e_14b_disable_reason_rejection_returns_unified_json_400`。修复提交 `63663bc`。

### 12.6 测试与自检结果

- `crates/api/tests/user_tests.rs`：41 项集成测试（逐条映射 U-N-01..U-N-14、U-E-01..U-E-20，另含 09 `S-E-01`、迁移 down→up、C 端/后台/内部令牌隔离、协议校验与资料版本幂等、刷新/退出审计、数据库约束与流水只追加；2026-12-27 新增禁用接口缺 `reason`/非法 JSON/空 `reason` 三类统一 JSON 400 回归）。并发防超卖（U-E-06）用 `tokio::join!` 两笔并发扣减验证仅一笔成功、余额 50；幂等（U-E-05/U-E-20）3 次回调仅一笔流水；手机号前缀/等级/状态检索用 1,286 用户夹具验证分页总数联动。
- D-02-02 回归（2026-12-27）：`user_agreements_required_and_profile_version_idempotent` 扩展断言 `/mp/me` 返回 `version`（初始 0）、实际修改后 `version` 递增、同版本同内容幂等不递增、旧版本不同内容 409 `code=VERSION_CONFLICT` + `field=version`、不传 `version` 同内容幂等/不同内容更新并递增版本；覆盖 `crates/api/tests/user_tests.rs`。
- 新增单元测试：domain 3 项（用户校验/头像元数据/幂等键）+ infra 2 项（Mock 微信 code 校验、Real 微信未配置），单元测试合计 domain 12 + infra 7。
- `cargo fmt --all -- --check` 通过；`cargo clippy --workspace --all-targets -- -D warnings` 通过；`cargo test --workspace` 全量 223 项通过（集成 204 + 单元 19：01 商品 49、05 素材 43、08 库存 34、09 设置 38、02 用户 40；单元 domain 12、infra 7）。
- 迁移：本地 PostgreSQL 17.12 新库 `cargo run --bin migrate` 成功记录 5 个迁移；`20261225120000` down → up 成功，表/序列/函数/触发器恢复（测试内同样覆盖）。
- e2e：在本机 PostgreSQL 17.12 + 种子超管 + 演示数据下启动 `shop-api` / `admin-web` / 小程序预览，`npm run test:e2e` 76 项全部通过（既有 52 项 + 02 用户前端补充 24 项；03 前端页面未在本次后端任务范围，本次验证既有前后端回归不被 03 后端影响）。
- 未联调边界：真实微信 `jscode2session` / `getuserphonenumber` 与真机小程序未联调；真实 OSS Bucket 头像直传使用 FakeOss 与本地未配置返回 503 路径验证；04/10 实际业务调用内部契约未联调（仅内部契约测试覆盖）。

## 13. 03 订单模块实现（含售后）

### 13.1 数据表与迁移

- 正向：[migrations/20261225150000_create_order_module.up.sql](migrations/20261225150000_create_order_module.up.sql)
- 回退：[migrations/20261225150000_create_order_module.down.sql](migrations/20261225150000_create_order_module.down.sql)
- 发号修正迁移（2026-12-25 追加，未改既有迁移）：正向 [migrations/20261225160000_order_doc_no_sequences.up.sql](migrations/20261225160000_order_doc_no_sequences.up.sql)、回退 [migrations/20261225160000_order_doc_no_sequences.down.sql](migrations/20261225160000_order_doc_no_sequences.down.sql)，新增 `order_no_seq` / `after_sale_no_seq` / `refund_no_seq` 三个独立序列；本地 PostgreSQL 17.12 与集成测试 `order_doc_no_sequence_migration_up_down_up` 验证 up → down → up。
- 异常退款幂等迁移（2026-12-25 追加，未改既有迁移）：正向 [migrations/20261225170000_order_anomaly_cancelled_paid_idem.up.sql](migrations/20261225170000_order_anomaly_cancelled_paid_idem.up.sql)、回退 [migrations/20261225170000_order_anomaly_cancelled_paid_idem.down.sql](migrations/20261225170000_order_anomaly_cancelled_paid_idem.down.sql)，新增部分唯一索引 `uk_order_anomaly_cancelled_paid_txn`（`order_anomaly (transaction_id) WHERE type = 'cancelled_order_paid' AND transaction_id IS NOT NULL`）；迁移前保留同交易号最早一条异常的 `transaction_id`，历史重复记录的 `transaction_id` 置空（`detail` JSON 保留原交易号、不删除审计记录），回退仅删除索引。
- 独立时间戳 `20261225150000`，未修改既有迁移；本地 PostgreSQL 17.12 验证 up → down → up，集成测试 `order_migration_down_then_up_reversible` 覆盖 down → up。

表（12 张）：

| 表 | 说明 |
| --- | --- |
| `order_doc_seq` | 历史辅助计数器（`prefix + seq_date` 主键，仅保留兼容与回退同步，现行发号不再写入）：订单号 `HP+YYYYMMDD+8 位`、售后单号 `AS+YYYYMMDD+6 位`、退款单号 `RF+YYYYMMDD+6 位` 按 Asia/Shanghai 日期递增；现行发号由独立序列 `order_no_seq` / `after_sale_no_seq` / `refund_no_seq` 承担，回滚不复用 |
| `user_address` | C 端地址簿：收货人 2–20、手机号 11 位、省市区、详细地址 5–120、`is_default`；`uk_user_address_default (user_id) WHERE is_default` 保证唯一默认 |
| `orders` | 订单主表：`order_no` 唯一、状态机枚举、金额整数分、`discount_amount = 会员折扣 + 券抵扣`、`pay_amount = item_amount - discount_amount + shipping_fee` 且 `>= 1` 分、`shipping_fee = 0`、`refunded_amount <= pay_amount`、两级佣金万分比快照（0–10000）与金额、`point_awarded`、`create_idempotency_key` 唯一、`close_reason`、买家备注与内部备注 |
| `order_item` | 明细快照：商品/SKU 名称、规格、图片、单价、数量 1–99、`item_amount = unit_price * qty`；实现补充 `paid_amount`（按行分摊实付）、`refunded_qty`、`refunded_amount`，CHECK 保证不超行上限 |
| `order_address` | 订单地址快照（`order_id` 主键）：收货人、手机号、省市区、详细地址 |
| `payment` | 支付记录：`uk_payment_txn (transaction_id)`、`uk_payment_idem (idempotency_key = pay:{transaction_id})`、成功支付每单唯一（部分唯一索引）；金额 >= 1 |
| `after_sale` | 售后单：单号唯一、类型 `refund_only` / `return_refund`、状态枚举、金额 >= 1、凭证 JSONB 数组 ≤3、拒绝时必须有拒绝理由；`uk_after_sale_active (order_id) WHERE status IN ('pending','approved','returning')` 保证同单同时仅一张进行中售后 |
| `after_sale_item` | 售后明细：`uk_after_sale_item (after_sale_id, order_item_id)`、数量 1–99、金额 >= 1 |
| `refund` | 退款：`uk_refund_no`、`uk_refund_idem (idempotency_key = refund:{after_sale_no|refund_no})`、每张售后单最多一条退款（部分唯一索引）、金额 >= 1、状态 pending/success/failed |
| `shipment` | 物流：一单一条（`uk_shipment_order`）、快递公司必填、运单号字母数字 6–32、`original_tracking_no` 与 `tracking_change_count`（0–1，仅可更正一次） |
| `order_log` | 只追加订单日志：状态变更、动作、操作人类型/ID/姓名、详情；触发器 `trg_order_log_append_only` / `trg_order_log_no_truncate` 在数据库层拒绝 UPDATE/DELETE/TRUNCATE |
| `order_anomaly` | 异常记录：金额不一致、已取消订单支付、非待支付重复支付、重复交易号冲突、订单不存在、扣减/释放/营销/佣金/退款失败等，状态 `open` / `manual_refund` / `resolved`；部分唯一索引 `uk_order_anomaly_cancelled_paid_txn` 保证同一 `transaction_id` 仅一条 `cancelled_order_paid` 异常（已取消订单支付回调异常退款幂等） |

实现补充列（未改冻结文档，记录于此）：`orders.buyer_note`、`orders.create_idempotency_key`、`orders.refunded_amount`、`order_item.paid_amount/refunded_qty/refunded_amount`、`after_sale.approved_at/refund_started_at/completed_at/reminded_at`、`shipment.original_tracking_no/tracking_change_count`、`order_anomaly` 表。为保持 02 迁移 `down` 可逆，`user_address/orders/after_sale.user_id` 为逻辑关联（不建到 `"user"` 的外键，与 01/08 用户引用口径一致）。

### 13.2 接口清单

C 端接口（`MpUser`，02 真实用户会话令牌；后台令牌与内部令牌一律 401；逐对象校验订单/地址/售后归属，越权返回 403/404）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET / POST | `/mp/addresses` | 地址簿列表 / 新增（上限 20 条，超出 400 `ADDRESS_LIMIT`） |
| PATCH / PUT / DELETE | `/mp/addresses/{id}` | 编辑 / 删除（删除默认后不自动指定新默认） |
| POST | `/mp/addresses/{id}/default` | 设为默认（事务内先清旧默认再置新默认，唯一默认） |
| GET / POST | `/mp/orders` | 列表（`status`、分页）/ 提交订单（`sku_id`、`qty`、`address_id`、`coupon_instance_id?`、`nonce`、`buyer_note?`）；幂等键 `create:{user_id}:{sku_id}:{nonce}`。列表 SQL 目标（2026-12-29 性能优化第一批①）：`mp_list_orders` service 内 SQL 由 `2 + 20×4 = 82` 条降到 **6 条/满页（空页 2 条）**——COUNT + 分页主查（无状态过滤时 `WHERE user_id=$1 ORDER BY id DESC`，命中 `idx_orders_user_id_desc`）+ 明细（`ORDER BY order_id ASC, id ASC`）/地址/物流/售后（`SELECT DISTINCT order_id ... WHERE order_id = ANY($1)`）4 条批量查询，空页跳过全部批量查询；`has_after_sale` 按 `DISTINCT order_id` 集合判定（任何售后记录含历史已拒绝/已关闭即为 true），空 `items` 时 `item_count/total_qty` 仍为 0，响应字段与顺序不变，`user` 字段前台保持 `None` |
| GET | `/mp/orders/{id}` | 详情（id 或 order_no；含明细、地址快照、支付、退款、物流、日志、售后、售后窗口与可申请标记） |
| POST | `/mp/orders/{id}/cancel` | 待支付取消并调用 08 `release`；重复取消幂等；非待支付 409 `ORDER_NOT_CANCELABLE` |
| POST | `/mp/orders/{id}/confirm-receipt` | 待收货确认收货；重复确认返回原结果且完成时间不变 |
| POST | `/mp/orders/{id}/pay` | 微信 JSAPI 预支付（待支付可重复发起并复用订单号）；未配置返回 503 `WECHAT_PAY_NOT_CONFIGURED` |
| POST | `/mp/orders/{order_id}/query-payment` | 登录用户主动查询微信支付结果并幂等改单（仅本人订单，非本人 403、未登录 401；含限流、超时 504、金额不一致 400、未支付 `not_paid`；详见 §26.3） |
| POST | `/mp/payments/wechat/notify` | 微信支付结果通知：官方协议验签（平台公钥兼容 SPKI/PKCS#1/X.509 证书，内部统一 SPKI）+ AES-256-GCM 解密 + 金额/状态判定；公开接口；**任何异常绝不返回 500**，成功返回 200 `code=SUCCESS`，异常返回非 200（永久错误 4xx、内部/超时/配置异常 503）供微信按规范重试（详见 §26.2） |
| POST | `/mp/orders/{id}/after-sales` | 申请售后（按明细行与数量、类型、原因、说明、退款金额、凭证 ≤3） |
| GET | `/mp/after-sales` / `/mp/after-sales/{id}` | 售后列表 / 进度详情（含退款单与拒绝理由） |
| POST | `/mp/after-sales/{id}/cancel` | 待处理售后撤销（→ `closed`）；已同意/退货中不可撤销 |

后台接口（09 真实会话 + 权限码 `order:read` / `order:ship` / `order:refund` / `order:aftersale`，无权限 403 `FORBIDDEN` 且写接口记失败操作日志；所有写操作成功记 `operation_log`）：

| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| GET | `/admin/orders` | `order:read` | 筛选 `order_no`、`phone`、`receiver`、`keyword`、`status`、`from`、`to`（RFC3339 或 YYYY-MM-DD 按 Asia/Shanghai）、分页；地址与用户手机号脱敏。列表 SQL 目标（2026-12-29 性能优化第一批①）：`admin_list_orders` service 内 SQL 由 `2 + 20×5 = 102` 条降到 **7 条/满页（空页 2 条）**——COUNT + 分页主查 + 明细/地址/物流/售后 `DISTINCT` 集合/批量用户简述（`SELECT id, user_no, nickname, phone_masked FROM "user" WHERE id = ANY($1)`）5 条批量查询；`keyword/phone/receiver` 均为 None 时 COUNT 与分页主查均省略无用的 `LEFT JOIN order_address`（该表 `order_id` 为主键 1:1，不改变行数），任一非 None 时保留原 `LEFT JOIN` 与 `$1..$9` 绑定语义；响应字段与顺序、手机号脱敏口径不变 |
| GET | `/admin/orders/{id}` | `order:read` | 订单详情（含用户、商品、金额、地址、支付、退款、物流、日志、售后；手机号脱敏） |
| POST | `/admin/orders/{id}/ship` | `order:ship` | 仅待发货可发货；快递公司/运单号必填且校验；物流一单一条；重复发货 409 `ALREADY_SHIPPED` |
| PATCH | `/admin/orders/{id}/shipment` | `order:ship` | 运单号/快递公司 24 小时内更正一次，超期 409 `TRACKING_CHANGE_EXPIRED`、再次更正 409 `TRACKING_CHANGE_LIMIT`；写日志 |
| POST | `/admin/orders/{id}/remark` | `order:ship` | 追加内部备注 ≤200 字；不向 C 端返回，写操作日志 |
| POST | `/admin/orders/{id}/cancel` | `order:refund` | 仅未发货可取消：待支付取消释放库存；已支付取消只原路退款、不调用 08 release、库存不回补 |
| GET | `/admin/after-sales` / `/admin/after-sales/{id}` | `order:read` | 售后列表（状态/类型/订单号/时间筛选）/ 详情（含用户、明细、退款、处理记录） |
| POST | `/admin/after-sales/{id}/approve` | `order:refund` | 同意：`refund_only` 直接发起原路退款；`return_refund` 进入 `returning` 等待退货确认 |
| POST | `/admin/after-sales/{id}/reject` | `order:aftersale` | 拒绝必须填理由；仅待处理/已同意/退货中且未发起退款可拒绝 |
| POST | `/admin/after-sales/{id}/confirm-return` | `order:refund` | 退货退款确认收货后触发原路退款并完成售后 |

### 13.3 状态机、幂等与并发口径

- **订单状态**：`pending_pay → paid → shipped → completed`；`pending_pay → cancelled`（用户/超时/后台）；`paid → cancelled`（后台取消仅退款）；`completed → refunded`（全部明细退完且累计退款 ≥ 实付）；已完成部分退款保持 `completed` 并记录 `refunded_amount`。所有迁移用行锁 `FOR UPDATE` + 条件更新，重复/并发只有一个成功。
- **售后状态**：`pending → closed`（用户撤销）；`pending → approved → completed`（仅退款，同意即发起退款，退款成功转完成）；`pending → approved/returning → completed`（退货退款，同意后进入 `returning`，退货确认后发起退款）；`pending/approved/returning → rejected`（拒绝）；`rejected/completed/closed` 只读。`refund_started_at` 作为发起退款的一次性条件，并发审核只有一个进入退款（另一笔 409 `AFTER_SALE_ALREADY_PROCESSED`）。
- **下单顺序**：校验地址/商品 SKU 上架 → 按 `create:{user_id}:{sku_id}:{nonce}` 事务咨询锁幂等 → 用 PostgreSQL 独立序列 `nextval('order_no_seq')` 生成 `HP...` 订单号（不随业务事务回滚，回滚不复用）→ 调 10 `quote`（键 `quote:{order_no}`）校验金额勾稽与实付 ≥1 分 → 调 08 `lock`（`biz_no=order_no`，键 `lock:{order_no}:{sku_id}`）→ 落订单/明细/地址快照/日志；quote 失败或锁库不足不创建订单、不写锁库流水；锁库成功后落库失败会回滚并尽力 `release` 补偿。
- **支付回调（§6.3）**：① 验签/时间戳/解密失败 401 不落库；② 同一 `transaction_id` 幂等返回 200 并按原幂等键重放支付成功副作用（08 deduct / 10 paid / 04 snapshot），不产生二次记账；已支付后又取消（`status=cancelled` 且已有支付记录）的重复回调仅幂等返回 `idempotent_success`，不再重放副作用；③ 订单不存在 404 + 异常；④ 金额不一致 400 + 异常 + 告警，订单保持待支付；⑤ 已取消订单 200 记 `cancelled_order_paid` 异常（`manual_refund`）并创建/发起异常退款（不扣减、不调用 10 paid/04 snapshot），以 `order_anomaly (type='cancelled_order_paid', transaction_id)` 唯一索引为幂等键，同一 `transaction_id` 顺序/并发重放直接返回首次 `anomaly_refund` 结果，不再生成退款与异常记录；同一交易号用于其他订单/金额不一致返回 409 `PAYMENT_TRANSACTION_CONFLICT` 并记异常；⑥ 非待支付 200 忽略并记异常；⑦ 成功：条件更新为 `paid`、写支付记录（`pay:{transaction_id}`）、08 `deduct`、10 `paid`（返回 `points_awarded` 写 `point_awarded`）、04 `snapshot` 回写 `l1_bps/l1_amount/l2_bps/l2_amount`，各副作用失败重试 3 次并记异常/告警。
- **超时取消 / 自动收货 / 售后提醒**：`shop-api` 启动后每 5 分钟扫描；待支付 `created_at <= now-30min` 条件取消并 08 `release` 重试 3 次；发货后 `shipped_at <= now-10d` 条件完成且幂等；待处理售后 `created_at <= now-48h` 仅写 `reminded_at`、订单日志 `after_sale_reminder` 并调用告警适配层，不自动同意/拒绝。
- **退款与售后金额**：行实付按订单实付按商品金额占比分摊（向下取整、余数最后一行）；行内按数量平均分摊、除不尽最后一件补差（`unit_allocations`）；同一行累计退款不超过行实付，累计退款不超过订单实付；超过返回 409 `REFUND_EXCEEDS_PAID`，数量超过可退数量返回 400 `QTY_EXCEEDS_REFUNDABLE`，金额 0 返回 400 字段级错误。退款不自动回补库存（ORD-BR-AS-11）。
- **售后窗口**：完成时间所在 Asia/Shanghai 自然日 + 7 天的 23:59:59.999999999 为截止；第 7 天 23:59 前可提交，第 8 天起 409 `AFTER_SALE_EXPIRED`。
- **幂等键**：下单 `create:{user_id}:{sku_id}:{nonce}`；支付 `pay:{transaction_id}`；已取消订单异常退款 `uk_order_anomaly_cancelled_paid_txn (transaction_id)`（`type='cancelled_order_paid'`）；退款 `refund:{after_sale_no}`（售后）或 `refund:{refund_no}`（后台整单取消/异常退款，`refund_no=RF...`；售后场景 `refund_no=after_sale_no`）；10 营销 `quote:{order_no}` / `paid:{order_no}` / `refund:{refund_no}`；04 佣金快照 `snapshot:{order_no}`、回冲 `refund:{refund_no}`；08 `lock|deduct|release:{order_no}:{sku_id}`（入参 `biz_no=order_no`、`sku_id`、`qty`，03 不直接访问库存表）。
- **权限与对象鉴权**：C 端接口从 `MpUser` 取用户并校验订单/售后/地址 `user_id` 归属；后台接口按 09 权限码逐接口校验，写接口拒绝时直接写 `operation_log`（result=0, error_code=FORBIDDEN），成功经 `SqlOperationLogGateway` 落库；C 端令牌访问 `/admin/*`、后台令牌访问 `/mp/orders` 均 401。

### 13.4 微信支付、10 营销与 04 佣金适配边界（均未真实联调）

- **微信支付（`WECHAT_PAY_ADAPTER=real`，默认）**：`RealWechatPayGateway` 按微信支付 API v3 官方协议实现：商户私钥 SHA256-RSA 请求签名（`METHOD\nURL\nTIMESTAMP\nNONCE\nBODY\n` 与 `WECHATPAY2-SHA256-RSA2048` Authorization）、JSAPI 预支付 `/v3/pay/transactions/jsapi`、调起参数 `paySign` 签名（`appId\ntimeStamp\nnonceStr\npackage\n`）、回调 `Wechatpay-Timestamp/Nonce/Signature/Serial` 验签（时间戳 5 分钟窗口）与 `AEAD_AES_256_GCM` 解密、退款 `/v3/refund/domestic/refunds`。未配置必需环境变量时 `is_configured=false`，预支付返回 503 `WECHAT_PAY_NOT_CONFIGURED`。**本环境无法访问微信支付商户平台，仅以单元/集成测试验证协议实现，不得视为已与微信支付联调。**
- **微信支付模拟实现（`WECHAT_PAY_ADAPTER=mock`，仅 `APP_ENV` 为 `development`/`test` 或未设置时生效；`production` 下设 mock 启动失败，§21.1）**：`MockWechatPayGateway` 内置测试 RSA 密钥对与测试 APIv3 密钥（仅测试/本地模拟，非生产凭据），同样走官方 v3 签名/验签/AES-GCM 协议；提供 `notification_request` 构造签名回调报文供集成测试注入，记录预支付/退款/验签次数并支持模拟退款通道失败（Q-07 转人工）。
- **10 营销适配**：`HttpMarketingGateway` 调用 `POST {MARKETING_API_BASE}/internal/marketing/{quote,paid,refund}`（`x-service-token`，请求体含上述幂等键与订单/商品/用户/券/地址字段），409 `COUPON_UNAVAILABLE` 直接映射为下单冲突；`MockMarketingGateway` 为非生产模拟实现（quote 无优惠、paid 按实付每 1 元返 1 积分、refund 幂等缓存）。**10 模块已实现（见 §16）**：生产二进制默认 `MARKETING_ADAPTER` 缺省（或 `internal`）注入 `MarketingContractGateway`，在进程内调用真实 10 `quote/paid/refund`（幂等键 `quote:{order_no}` / `paid:{order_no}` / `refund:{refund_no}` 与 HTTP 契约一致）；`http` 仍可指向外部或本地 10 模拟桩（兼容旧环境；当前 e2e 使用缺省 `internal` 真实 10 网关），`mock` 仅非生产。03 → 10 全链路（下单报价 → 支付回调返积分/成长值/核销券 → 售后退款退券/扣回）由 `marketing_tests` 真实网关用例覆盖。**未与外部独立部署的 10 HTTP 服务联调。**
- **04 佣金适配**：`HttpCommissionGateway` 调用 `POST {COMMISSION_API_BASE}/internal/commission/snapshot`（传订单号、买家、实付、分销员，返回 `l1_bps/l1_amount/l2_bps/l2_amount` 由 03 落库）与 `/internal/commission/reversal`（退款完成传订单号、退款单号、售后单号、退款金额、实付）。`MockCommissionGateway` 仅在非生产模拟 04 两级 10%/5% 计算；03 自身不计算佣金。`DistributorResolver` 为 04 分销关系预留契约，04 未实现时默认返回 `None`（`distributor_id` 为空，不接受客户端传入）。**真实 04 HTTP 联调未开始。**

### 13.5 实现口径、歧义与取舍

1. **单 SKU 下单与多行售后**：冻结文档 ORD-BR-BUY-01 只允许立即购买单个 SKU；实现下单接口按单 SKU 创建，但订单/明细/售后/退款数据结构与流程支持多明细行（ORD-N-13 两行场景通过测试夹具构造），行实付按商品金额占比分摊并落 `order_item.paid_amount`（文档 §5.3 未列该列）。
2. **「未发货」售后同意直接退款的歧义（ORD-N-08 / ORD-AS-04）**：冻结文档同时规定仅已完成订单可申请售后、已发货需先退货确认，而 N-08 写「售后待处理，未发货」同意即退款。实现按售后类型区分：`refund_only`（仅退款，对应 N-08）同意后直接原路退款；`return_refund`（退货退款）同意后进入 `returning`，必须 `confirm-return` 后才发起退款。售后类型默认 `refund_only`。
3. **7 天售后截止时刻**：按 ORD-BR-ORD-04 示例「12-11 完成，12-18 23:59 截止」，截止时间取完成时间在 Asia/Shanghai 的自然日 +7 天的 23:59:59.999999999（到期后 409 `AFTER_SALE_EXPIRED`），覆盖 N-12 第 7 天 23:59 允许与 E-06 第 8 天拒绝。
4. **后台取消已支付订单的终态**：ORD-N-17 只要求退款且不调用 release、不回补库存；实现将订单置为 `cancelled`（`close_reason=admin`）并记录全额退款成功、`refunded_amount=pay_amount`，不改为 `refunded`（`refunded` 仅用于已完成订单全部售后明细退完，ORD-BR-ADM-06）。
5. **退款单号与幂等键**：售后场景 `refund_no = after_sale_no`，使 `refund:{after_sale_no}` 与 `refund:{refund_no}` 统一；后台整单取消生成 `RF+YYYYMMDD+6 位` 并以 `refund:{refund_no}` 为键；`uk_refund_after_sale` 保证一张售后单最多一条退款。异常退款（已取消订单收到支付回调）使用 `RF...` 并自动原路退款，成功后将异常状态置 `resolved`，失败保持 `open` 人工处理。
6. **支付回调重放口径**：同一 `transaction_id` 重复推送视为幂等重放：已支付订单不新增支付记录，按相同幂等键重新驱动 08 扣减/10 paid/04 快照并返回 200（满足 E-01 只记一次与 E-22 三推副作用各调用 3 次但只生效一次）；已支付后又取消的订单重复回调仅返回 `idempotent_success`，不再重放副作用；`transaction_id` 与其他订单/金额冲突返回 409 并记异常。
7. **后台权限映射**：严格使用 09 §5.4 四个权限码，不新增权限码：`order:read` 读取订单/售后；`order:ship` 发货、运单更正、内部备注；`order:refund` 退款审核（同意/退货确认）、后台取消、以及需退款动作；`order:aftersale` 拒绝售后。无 `order:refund` 调用审核固定 403 并写失败操作日志（E-14）。后台取消待支付订单同样要求 `order:refund`（本模块统一口径）。
8. **金额与 0 元订单**：术语表提及「含 0 元订单」，ORD-BR-BUY-07 规定券后实付最低 1 分；实现按 BR-BUY-07 与数据库 CHECK 强制 `pay_amount >= 1`，quote 返回 0 分视为上游金额非法（503 `QUOTE_AMOUNT_INVALID`）。
9. **手机号展示脱敏**：后台订单列表/详情与售后详情返回脱敏手机号；C 端仅返回本人地址完整手机号与脱敏副本；`user_address` 保存完整手机号用于下单快照（与 02 加密存储口径不同，订单收货手机号需用于发货，已记录取舍）。
10. **用户外键取舍**：`orders/after_sale/user_address.user_id` 不建到 `"user"` 的外键，避免破坏 02 迁移 down 可逆测试（既存测试在含 03 表的 schema 回退 02）；用户删除不在本期范围，归属校验在服务层强制。
11. **库存错误映射（ORD-E-23）**：08 内部接口请求体缺字段原由 Axum 返回 422；本次将 lock/deduct/release 的 JSON 拒绝映射为 400 `VALIDATION_ERROR` 并在缺 `sku_id` 时返回字段级错误与「幂等键必须含 sku_id」提示，不改 08 契约本身。
12. **内部备注不通知用户**：`orders.remark` 仅后台详情/列表写操作返回（C 端详情置空），写入订单日志与 09 操作日志（前后值）。
13. **定时任务测试性**：`run_timeout_cancel` / `run_auto_confirm` / `run_after_sale_reminders` 接受显式 `now` 供测试注入；生产二进制每 5 分钟以 `Utc::now()` 执行。超时取消/自动收货/售后提醒均幂等可重复执行。
14. **测试替身与持久化操作日志**：测试订单服务使用真实 `InventoryContractGateway`（08 同库真实余额/流水）与 `SqlOperationLogGateway`（写 09 `operation_log`），仅支付/10/04/分销/告警注入测试替身；`MockWechatPayGateway` 为真实协议实现的模拟适配器。生产二进制默认 `SqlOperationLogGateway`。
15. **未覆盖/未联调**：真实微信支付商户平台、真实 10 营销与 04 佣金 HTTP、04 分销关系、真实微信小程序前端 03 页面均未联调；物流轨迹、发票、导出、自动退款重试、跨订单合并售后不在本期范围。
16. **03 前端实现歧义与取舍（2026-12-25，04 多端前端工程师记录，不改冻结文档与 crates）**：
    - **无购物车**：派工描述提到「购物车」，但冻结规格 `product-03-requirements.md` v0.4 §0/§1.2/§1.3/ORD-BUY-01 与 TECH §13.5 第 1 条均明确「本期不做购物车，仅商品详情立即购买单个 SKU」，且「范围按文档界定，文档未写的不做」。因此不实现购物车；商品详情底栏保留「选规格」并新增「立即购买」（进 M1 确认订单），个人中心「我的订单 / 收货地址」接入 03 页面，`e2e/user02-verify.mjs` 中对应「地址占位不跳转」断言同步更新为「进入真实 03 地址页并返回个人中心」（02 用例总数仍 24，不减少既有检查）。
    - **订单状态筛选映射**：后端 `orders.status` 原始值为 `pending_pay / paid / shipped / completed / cancelled / refunded`，`mp_list_orders` 仅按精确 `status` 过滤；前端「待支付」传 `pending_pay`、`待发货`传 `paid`、`待收货`传 `shipped`、`已完成`传 `completed`，另加「售后」分栏调真实 `GET /mp/after-sales` 列表（对应任务要求「售后」栏），未把 `paid` 错传为状态筛选导致空表。
    - **M1 预估金额与 10 quote**：后端无独立 quote 预览接口，quote 在 `POST /mp/orders` 内执行并落优惠/实付快照。确认订单页展示商品金额 = 单价×数量（整数分），会员折扣/券抵扣标明「提交后由 10 quote 计算」，底部展示「预估金额」并明确提示不含优惠、以提交后快照为准；订单生成后详情/支付结果页全部展示服务端快照金额。
    - **后台「用户筛选」**：`AdminOrderQuery` 支持 `order_no`、`keyword`（模糊匹配订单号/地址手机号/收货人）、`phone`（精确）、`receiver`、`status`、`from`、`to`（Asia/Shanghai 自然日）。后台列表提供订单号、关键词（手机号/收货人）、状态、起止日期筛选；无 `user_id` 参数，不做前端内存假筛选。
    - **审核退款弹层金额只读**：`POST /admin/after-sales/{id}/approve` 不接收 body，按售后单快照 `amount` 退款；`refund-review-modal` 按设计 A4 展示订单实付/已退/本次退款与幂等键，退款金额只读展示（申请阶段已由后端校验 `REFUND_EXCEEDS_PAID`），不伪造审核改额参数。并发二次审核返回 409 `AFTER_SALE_ALREADY_PROCESSED` 弹层内展示并刷新底层详情。
    - **内部备注「追加」与权限**：后端 `admin_remark_order` 将 `orders.remark` 覆盖为新值（≤200 字）并写含 before/after 的 `order_log` 与 `operation_log`，权限要求 `order:ship`。前端备注弹层预填当前备注供继续追加编辑、展示字数计数，并说明历史版本在日志时间线查看。发货/运单更正/备注按 `order:ship`、取消与同意/退货确认按 `order:refund`、拒绝按 `order:aftersale` 处理 403；写接口设置 `skipForbiddenRedirect: true` 在弹层内显示 403 权限码与失败审计提示（无 `order:read` 访问页面仍跳 403 页）。
    - **内部备注时间线 & 售后时间线数据源**：订单详情时间线直接使用 `OrderDetail.logs`（含支付、发货、退款、售后申请/审核/退货确认、备注、取消）；后端 `AfterSaleDetail` 未暴露独立日志数组，A6/M7 售后时间线按 `created_at / approved_at / updated_at / completed_at` 与 `refund` 记录还原节点，不编造处理记录。
    - **售后凭证**：C 端无独立凭证 OSS 上传票据接口，`validate_evidence_urls` 要求 `http(s)` 链接且最多 3 张；M6 提供 `http(s)` 图片链接添加、缩略图预览与删除（≤3 张）并如实说明本地不伪造 OSS 上传。售后 `refund_only` 同意后直接原路退款完成、`return_refund` 同意后进入 `returning`、确认收到退货后调 `confirm-return` 退款（TECH §13.5 第 2 条）。
    - **用户取消原因**：`POST /mp/orders/{id}/cancel` 不接收 body，后端固定写 `close_reason=user`；M5 页面提供原因选择与说明展示，提交按真实接口调用，不在前端伪造原因落库。
17. **03 前端本地支付 mock 联调方式与发现的后端边界**：
    - **支付走 mock 适配层**：本地启动 `WECHAT_PAY_ADAPTER=mock`（非生产），预支付 `POST /mp/orders/{id}/pay` 返回 `adapter='mock'` 与按官方 v3 签名的 JSAPI 参数；前端仍调 `wx.requestPayment`（375 浏览器预览通过 `wxShim.requestPayment` 模拟用户确认/取消/失败并记录调用参数）。`mock` 网关只验签回调、不会主动回调，因此在**本地 Vite 预览开发服务器**（`vite.preview.config.ts`）提供仅限本地预览的中间件 `POST /__local-mock/wechat-notify`，用 `e2e/mock-wechat-notify.mjs` 中的后端公开测试密钥按 v3 协议 AES-256-GCM 加密 + RSA-SHA256 签名构造回调，POST 到后端真实 `/mp/payments/wechat/notify` 验签解密、扣库存、10 paid、04 快照入账；前端随后轮询 `/mp/orders/{id}` 终态，不本地改支付状态。该桥不进入小程序 `build` 产物。微信开发者工具/真机与真实微信商户平台**未验证**；非 mock 或桥不可达时前端回退轮询并展示「支付结果确认中」。
    - **10 营销本地无状态 HTTP 模拟**：10 模块未实现，联调采用 `MARKETING_ADAPTER=http` + 本地无状态 10 桩（`quote` 无会员折扣、券实例 `888888` 模拟抵 10 元、`999999` 模拟返回 409 `COUPON_UNAVAILABLE`；`paid` 按实付每 1 元返 1 积分；校验 `x-service-token`），走通后端真实 `HttpMarketingGateway` HTTP 契约、优惠快照与券冲突映射。04 佣金本地为 `COMMISSION_ADAPTER=mock`（无分销员 `distributor_id` 时快照为 0）。
    - **发现并已修复的后端 `main` 风险**：`order_doc_seq` 订单号序号递增与业务订单同一事务，锁库失败（如 ORD-E-02 库存不足）回滚事务时序号一并回滚，下一次下单会复用同一 `order_no`；而 10 `quote` 在锁库**之前**执行且幂等键为 `quote:{order_no}`（`MockMarketingGateway` 还在进程内存按 key 缓存结果）——当复用的 `order_no` 本次商品金额不同，10 返回旧缓存报价触发 `503 QUOTE_AMOUNT_INVALID`，或真实 10 HTTP 按幂等键返回旧订单金额同样勾稽失败。后端已于 2026-12-25 将订单/售后/退款发号改为 PostgreSQL 独立序列（不随业务回滚复用单号），口径见 §13.5 第 18 条与迁移 `20261225160000_order_doc_no_sequences`。另预览器 `miniprogram/preview/wxml.ts` 的 `evalTemplate` 单插值正则跨多插值文本匹配会抛 `SyntaxError`，前端已修为 `[^{}]` 并补单元测试。

18. **单据号发号口径（2026-12-25 修复单号复用）**：订单 `HP`、售后 `AS`、退款 `RF` 全部改为 PostgreSQL 独立序列 `order_no_seq` / `after_sale_no_seq` / `refund_no_seq` 的 `nextval`（在业务事务连接上取号，`nextval` 不随事务回滚，且不额外占用连接池），格式保持 `HP+YYYYMMDD+8 位`、`AS+YYYYMMDD+6 位`、`RF+YYYYMMDD+6 位`（Asia/Shanghai 日期，序号按定宽取模，容量与旧格式一致：订单 1e8/日、售后与退款 1e6/日）。事务回滚、锁库不足、报价失败或售后/退款冲突时序号不回收，下一笔单号与 `quote:{order_no}` 幂等键必不相同；并发取号由序列原子递增保证不重号。`order_doc_seq` 保留为历史计数器（不再写入），迁移 `20261225160000_order_doc_no_sequences` 从既有计数器与已落库单号最大序号初始化序列，回退时先按已落库单号同步 `order_doc_seq` 再删除序列，up → down → up 已验证。08 库存 `inventory_doc_seq`（RK/CK/PD）未改动：其单号仅在同一数据库事务内与库存流水/单据一起提交，回滚时没有按单号命中的外部幂等缓存，不存在本次 10 quote 同类风险。

19. **已取消订单支付回调异常退款幂等（2026-12-25 修复 D-03-01）**：原实现仅以 `payment.transaction_id` 判重，已取消分支不落支付记录，同一 `transaction_id` 重复回调会重复创建退款与 `cancelled_order_paid` 异常，第 2 次退款累加 `refunded_amount` 触发 `ck_orders_refunded` 失败并遗留 pending 退款与 `manual_refund` 异常。修复：已取消分支在业务事务内先插入 `cancelled_order_paid` 异常（带 `refund_no`、`transaction_id`），由迁移 `20261225170000_order_anomaly_cancelled_paid_idem` 的部分唯一索引 `uk_order_anomaly_cancelled_paid_txn` 兜底；回调入口在锁订单行后先查该异常幂等记录，同一订单同 `transaction_id` 且金额一致直接返回首次 `anomaly_refund`（200，`anomaly=cancelled_order_paid`），不再建退款/异常/日志/告警；并发重放由 `orders` 行锁串行化并由唯一索引兜底，仅首次进入 `process_refund`（退款网关调用 1 次）；同交易号用于其他订单或金额不一致返回 409 `PAYMENT_TRANSACTION_CONFLICT` 并记异常。同类分支检查：已支付后取消的订单已有 `payment` 记录，重复回调幂等返回 `idempotent_success` 且不再驱动支付副作用；系统无微信退款回调接口，`process_refund` 对已成功退款早返回且退款/售后/取消入口均以行锁/条件更新串行化，重放不产生二次退款；`amount_mismatch` / `order_not_found` / 非成功状态等异常分支不产生资金动作，仍按每次回调记录审计异常。

### 13.6 测试与自检结果

- 新增集成测试：`crates/api/tests/order_tests.rs` 58 项（原 55 项 + 2026-12-25 D-03-01 新增 3 项：`ord_cancelled_order_callback_replay_is_idempotent` 覆盖取消后同交易号回调 3 次仅 1 条退款/1 条异常/返回结果幂等及跨订单同交易号 409；`ord_cancelled_order_callback_concurrent_replay_processed_once` 覆盖 4 并发重放仅处理一次、退款网关仅调用 1 次；`ord_paid_then_cancel_callback_replay_is_idempotent` 覆盖已支付后取消的重复回调不新增退款/异常且不重放副作用），逐条覆盖 §8 正常 18 条（ORD-N-01..N-18）与异常 23 条（ORD-E-01..E-23），并补充拒绝/退货退款流程、后台取消待支付、运单更正、内部备注、已取消订单异常退款、预支付重试、后台列表筛选与脱敏、对象/令牌隔离、地址校验、未知订单/非待支付回调、数据库约束与迁移 down→up 等用例。
- 新增单元测试：domain 5 项（售后截止边界、实付分摊与单位分摊、退款上限/数量/零金额、地址/运单/凭证/幂等键校验、时间边界解析）；infra 2 项（微信支付官方协议签名/验签/篡改拒绝与 AES-GCM 回调解密、模拟预支付/退款与失败注入）。
- 自检命令（2026-12-25 D-03-01 修复后复验）：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`MIGRATION_DATABASE_URL=... cargo run --bin migrate`、`cargo test --workspace` 全部通过：全量 290 项（PostgreSQL 集成 263 项含 03 的 58 项；单元测试 27 项：domain 18 + infra 9，其中 03 新增 domain 5 + infra 2）。本地 PostgreSQL 17.12 另验证 `20261225150000` 全量 up → down（12 张表与触发器清零）→ up（12 张表 + 2 触发器恢复）、`20261225160000` up → down → up（三个发号序列创建/删除/重建，回退同步 `order_doc_seq`）与 `20261225170000` up → down → up（含历史重复 `cancelled_order_paid` 异常去重后建唯一索引）成功。
- e2e（2026-12-25 D-03-01 修复后复验）：在本地 PostgreSQL 17.12 + 种子超管 + 演示数据 + 本地 OSS 替身 + 无状态 10 营销 HTTP 模拟下启动 `shop-api` / `admin-web` / 小程序预览，`npm run test:e2e` 95 项全部通过（既有 76 项 + 03 订单前端 19 项，`artifacts/e2e-results.json` `passed=95, failed=0`）。
- **03 前端自检（04 多端前端工程师，2026-12-25）**：`npm run lint`、`npm run typecheck`、`npm run test`（13 文件 **77 项**全过，较基线 62 项新增 15 项：后台订单工具 6 + 小程序订单/分摊/地址工具 7 + WXML 预览多插值回归 2）、`npm run build` 全部通过。`npm run test:e2e` **95 项全部通过**（既有 **76 项无回退** + `e2e/order03-verify.mjs` 新增 **19 项**，`artifacts/e2e-results.json` `passed=95, failed=0, fontViolations=[]`）。本地验证环境：独立 PostgreSQL 17 实例（端口 55432）+ 真实迁移 + 真实 09 超管/子账号 Bearer 会话与 02 C 端会话 + `WECHAT_ADAPTER=mock` + `WECHAT_PAY_ADAPTER=mock`（mock 预支付参数 + 本地预览回调桥经真实 `/mp/payments/wechat/notify` 验签入账）+ `MARKETING_ADAPTER=http` 指向本地无状态 10 模拟 HTTP 服务（覆盖券抵扣 888888 与 `COUPON_UNAVAILABLE` 999999；亦验证后端内置 `MARKETING_ADAPTER=mock` 下无券下单支付链路）+ `COMMISSION_ADAPTER=mock` + 本地 OSS PostObject 兼容替身（02 头像直传回归通过）。**模拟与真机区分**：以上为浏览器 1440 实渲染与 375 WXML/WXSS/TS 模拟预览结果；微信开发者工具、真机小程序、真实微信支付商户平台与真实 10/04 外部服务均未验证（未联调）。

## 14. 04 分销员模块实现

### 14.1 数据表与迁移

- 正向：[migrations/20261225180000_create_distribution_module.up.sql](migrations/20261225180000_create_distribution_module.up.sql)
- 回退：[migrations/20261225180000_create_distribution_module.down.sql](migrations/20261225180000_create_distribution_module.down.sql)
- 独立时间戳 `20261225180000`，未修改既有迁移。本地 PostgreSQL 17.12 验证：全新库 `cargo run --bin migrate` 记录 `20261225180000 create distribution module` 成功；`20261225180000` down → up 成功（11 张表、2 个序列、5 个触发器与 2 个函数可逆）；集成测试 `dist_migration_down_then_up_reversible` 覆盖 down → up。

表（11 张 + 2 个序列）：

| 表 | 说明 |
| --- | --- |
| `distributor` | 分销员：`user_id` 唯一（`uk_distributor_user`）、`dist_code` 唯一（`uk_distributor_code`，`D` + 6 位序列）、状态 `active/disabled`、`total_commission/settled_commission/withdrawn_amount/frozen_amount`（分，非负 CHECK）、`bound_at` 与时间；`idx_distributor_status/bound` |
| `distributor_relation` | 两级关系：`user_id` 主键 + `uk_relation_user`（单上级、下级唯一）、`parent_id → distributor(id)`、`depth IN (1,2)`（`ck_relation_depth`）、`source IN ('link','admin')`、`bound_at`；触发器 `trg_relation_no_self` 拒绝自绑（父分销员 `user_id` 等于下级 `user_id`）；`idx_relation_parent` |
| `product_commission_rule` | 商品级比例：`product_id` 主键、`level1_bps/level2_bps`（0–10000，`ck_rule_sum` 两级合计 ≤ 10000）、`updated_by/updated_at` |
| `commission_snapshot`（实现补充） | 订单佣金快照与零佣金幂等记录：`order_no` 唯一（`uk_commission_snapshot_order`）、`idempotency_key` 唯一、买家/实付/上级/商品/`self_purchase` 与两级 `bps/amount`；保证「未配置/自购/停用」零佣金订单重复回调也不重算 |
| `commission_ledger` | 佣金流水：`order_no/order_item_id`、`distributor_id/user_id`、`level IN (1,2)`、`base_amount/rate_bps/amount`、`status IN (pending,settled,reversed,offset)`、`reversed_amount/pending_offset/offset_amount`、`settlement_id`、`idempotency_key` 唯一 `commission:{order_no}:{level}`、`uk_commission_order_level (order_no, level)`、`settled_at`；CHECK 约束回冲+待抵扣不超原佣金、`offset` 必有待抵扣、`reversed` 必有回冲金额、`settled` 必有结算时间；索引 `distributor/user/order/status/offset` |
| `commission_reversal`（实现补充） | 退款回冲事件幂等表：`idempotency_key` 唯一（`refund:{refund_no}` 或请求键）、`order_no/refund_no/after_sale_no`、`refund_amount/pay_amount`、`l1/l2_reversed`、`l1/l2_debited`、`refunded_at`；`idx_commission_reversal_order` |
| `commission_offset`（实现补充） | 待抵扣抵扣明细：`from_ledger_id/to_ledger_id`、`amount`，`uk_commission_offset (from_ledger_id, to_ledger_id)`，用于对账与审计 |
| `settlement` | 结算批次：`distributor_id`、`period`（Asia/Shanghai `YYYY-MM-DD`）、`amount`、`status='settled'`、`settled_at`；`uk_settlement_period (distributor_id, period)` 幂等 |
| `withdraw_order` | 提现单：`withdraw_no` 唯一（`WD` + 日期 + 4 位序列，`ck_withdraw_no`）、`distributor_id/user_id/amount`、`status IN (pending,approved,completed,rejected)`、`reject_reason/fail_reason/reviewed_by/reviewed_at/paid_at/payout_ref/payout_note`；`ck_withdraw_min` 金额 ≥ 100 分；部分唯一索引 `uk_withdraw_pending (distributor_id) WHERE status='pending'`；`completed` 必填 `paid_at/payout_ref`、`rejected` 必填拒绝原因 |
| `withdraw_log` | 提现日志只追加：`withdraw_id/action(submit/approve/reject/payout_success/payout_fail)/operator/operator_id/detail/created_at`；触发器拒绝 UPDATE/DELETE/TRUNCATE |
| `bind_log` | 绑定日志只追加：`user_id/parent_id/action(bind/unbind)/source(link/admin)/operator/operator_id/detail/created_at`；触发器拒绝 UPDATE/DELETE/TRUNCATE |

- 序列：`withdraw_no_seq`（提现单号）、`dist_code_seq`（推广码）。
- 跨模块引用（`user`、`product`、`orders`）均为逻辑关联不建外键，避免破坏 01/02/03 既有迁移回退测试。
- 实现补充列/表（`commission_snapshot`、`commission_reversal`、`commission_offset`、`commission_ledger.pending_offset/offset_amount/settlement_id`、`withdraw_order.user_id/reviewed_at/reject_reason/payout_note`、`bind_log.operator_id/detail`）已记录于此，未修改冻结文档。

### 14.2 接口清单

内部契约（`x-service-token` 服务凭证 `ServiceAuth`；后台/C 端令牌一律 401）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| POST | `/internal/commission/snapshot` | 03 支付成功调用：请求 `CommissionSnapshotRequest {idempotency_key, order_no, user_id(买家), pay_amount, distributor_id(买家上级分销员 ID), product_id?}`；04 按商品规则与两级关系计算并返回 `{l1_bps,l1_amount,l2_bps,l2_amount}`；`product_id` 缺省时按 03 `orders/order_item` 查询（当前单 SKU）；幂等键 `snapshot:{order_no}` + `commission_snapshot.order_no` 唯一，重复/并发只生成一次流水；零佣金不生成流水但仍落快照保证后续配置变更不回溯 |
| POST | `/internal/commission/reversal` | 03 退款完成调用：请求 `CommissionReversalRequest {idempotency_key, order_no, after_sale_no?, refund_no, refund_amount, pay_amount, refunded_at}`；返回 `{ok:true}`；事件幂等键 `refund:{refund_no}`（或请求键）；重复推送不重复回冲 |

后台接口（09 真实会话 + 权限码 `distribution:read/config/manage/withdraw`，超管旁路；无权限 403 `FORBIDDEN` 且写接口落失败操作日志 `operation_log`；所有写操作成功经 `SqlOperationLogGateway` 落 `operation_log`，module=`distribution`）：

| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| GET | `/admin/distribution/rules` | `distribution:read` | 商品佣金规则列表：`keyword`（商品名/SPU/SKU）、`category_id`、`configured`（true/false/all）、`page`、`page_size`；未配置商品按 0 展示 |
| PUT / PATCH | `/admin/distribution/rules/{product_id}` | `distribution:config` | 保存两级比例（万分比整数，0–10000，合计 ≤ 10000，超限 409 `RATE_SUM_EXCEEDS` 不保存）；写前后值操作日志；只影响后续订单 |
| POST | `/admin/distribution/rules/batch-by-category`（别名 `/batch`） | `distribution:config` | 按分类批量设置（一级分类含未删除子分类下全部未删除商品），需 `confirm=true`（否则 400 `CONFIRM_REQUIRED`）；返回 `updated_count`，只写 1 条批量操作日志（含前后值摘要） |
| GET | `/admin/distribution/distributors` | `distribution:read` | 分销员列表：`keyword`（昵称/手机号脱敏/用户号/ID/推广码）、`status`、`team_size`（none/1-10/11+）、分页；含上级、直属/二级/团队人数、佣金与可提现汇总 |
| GET | `/admin/distribution/distributors/{id或dist_code}` | `distribution:read` | 详情：资料、上级、直属下级、团队人数、佣金汇总（累计/已入账/待结算/已回冲/待抵扣/已提现/冻结/可提现）、最近 20 条流水/提现/结算与绑定日志；停用后历史仍可读 |
| POST | `/admin/distribution/distributors/{id}/enable` / `/disable` | `distribution:manage` | 启用 / 停用（可带 `{reason?,note?}`）；重复操作幂等不重复写日志；停用只停新佣金，不阻止历史待结算 T+7 入账与历史读取 |
| POST | `/admin/distribution/distributors/{id}/unbind` | `distribution:manage` | 解绑该分销员与上级的关系（删除关系、写 `bind_log` `unbind`/`source=admin` 与操作日志）；历史佣金/待结算保留，新订单不再归属原上级 |
| GET | `/admin/distribution/commissions` | `distribution:read` | 佣金流水：`status`、`level`、`keyword`（订单号/分销员昵称/手机号脱敏/推广码/ID）、`order_no`、`distributor_id`、`from/to`、分页；附汇总（待结算/已入账/已回冲/待抵扣） |
| GET | `/admin/distribution/settlements` | `distribution:read` | 结算批次：`distributor_id`、`period`、`from/to`、分页 |
| GET | `/admin/distribution/withdrawals` | `distribution:read` | 提现审核列表：`status`、`keyword`（提现单号/昵称/脱敏手机号/用户号/推广码/ID）、`from/to`、分页 |
| POST | `/admin/distribution/withdrawals/{id或withdraw_no}/approve` | `distribution:withdraw` | 待审核 → 待打款（`approved`），记录审核人/时间与 `withdraw_log`；重复审核幂等 |
| POST | `/admin/distribution/withdrawals/{id或withdraw_no}/reject` | `distribution:withdraw` | 待审核 → 已拒绝，`reason` 必填，解冻 `frozen_amount`；重复拒绝幂等 |
| POST | `/admin/distribution/withdrawals/{id或withdraw_no}/payout` | `distribution:withdraw` | 待打款 → 已完成，`payout_ref` 必填、`note?`；扣减 `frozen_amount` 并增加 `withdrawn_amount`（不自动转账）；重复/并发点击幂等只扣一次、只写 1 条打款日志 |
| POST | `/admin/distribution/withdrawals/{id或withdraw_no}/payout-fail` | `distribution:withdraw` | 待打款记录打款失败：`reason` 必填，状态保持 `approved`、写 `fail_reason` 与 `withdraw_log`，不自动重试；相同原因重复触发幂等仅保留 1 条失败记录 |

小程序 C 端（02 真实用户令牌 `MpUser`；后台令牌 401；逐对象仅返回/操作本人数据）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| POST | `/mp/distribution/bind` | 请求 `{dist}`（推广码，去空白转大写校验 4–16 位字母数字）；首次访问建立关系 1 条 + `bind_log` 1 条；已绑定不换绑（同上级 `already_bound` / 其他上级 `already_bound_to_other`，不新增日志）；自绑 400 `SELF_BIND`、循环（祖先/直属下级/间接下级）400 `CYCLE_BINDING`、超过两级 409 `DEPTH_EXCEEDED`、停用上级 409 `DISTRIBUTOR_DISABLED`、不存在 404 `DISTRIBUTOR_NOT_FOUND` |
| GET | `/mp/distribution/center` | 分销中心：累计/已入账/待结算/已回冲/已提现/冻结/可提现、直属/二级/团队人数、上级、最近 5 条佣金；非分销员返回 `is_distributor=false` 与零值，但已绑定未开通用户仍返回 `parent`（上级 ID/昵称/深度，见 §14.5 第 13 条） |
| GET | `/mp/distribution/team` | 我的团队：上级、直属下级、二级下级与人数；非分销员 404 `NOT_A_DISTRIBUTOR` |
| GET | `/mp/distribution/commissions` | 佣金明细：`status`（pending/settled/reversed/offset；`reversed` 同时包含待抵扣 `offset`）、`level`、分页（默认 20 最大 50），仅本人流水 |
| GET / POST | `/mp/distribution/withdrawals` | 提现记录（`status?`、分页、附可提现/冻结）/ 申请提现 `{amount}`（整数分，最低 100，≤ 可提现；有在审 409 `WITHDRAW_PENDING`，超可提现 409 `WITHDRAW_EXCEEDS`，低于最低 400 `WITHDRAW_BELOW_MIN`）；提交即冻结并写 `withdraw_log` 与 C 端操作日志 |
| GET | `/mp/distribution/share?product_id=` | 生成带 `dist` 参数的分享参数：`{dist_code, product_id, spu_code, product_name, title, path:"/p/{spu_code或id}", query:"dist={code}", link, app_id?, adapter, l1_bps, l2_bps}`；用户首次生成推广链接时自动成为启用分销员（生成推广码）；停用分销员 409 `DISTRIBUTOR_DISABLED` |

### 14.3 状态机、幂等与并发口径

- **绑定与关系**：`distributor_relation.user_id` 为下级用户 ID、`parent_id` 为上级 `distributor.id`；`depth` 为下级在上游树中的层级（上级无关系 → 1；上级 depth=1 → 2；上级 depth=2 再绑 → 409 `DEPTH_EXCEEDED`）。`mp_bind` 在事务内以 `pg_advisory_xact_lock('dist_bind:{user_id}')` 串行化同一用户并发绑定，并做双向循环检测：沿当前用户上级链发现目标则拒绝（A→B→C 时 C 绑 A），沿目标上级链发现当前用户则拒绝（上级 A 反向绑直属下级 B 或间接下级 C），两种循环均返回 400 `CYCLE_BINDING` 且关系不变；自绑返回 400 `SELF_BIND`。解绑删除关系行、写 `bind_log`（保留全部历史日志与流水）。
- **分销员身份口径**：仅「绑定关系」不自动创建 `distributor` 记录；用户首次生成推广链接（`GET /mp/distribution/share`）或后台/夹具创建时成为启用分销员并分配 `dist_code`。这样普通买家经分享链接绑定后仍可获得上级佣金，而分销员本人下单触发自购不计佣（详见 §14.5 第 1 条）。
- **佣金快照（支付成功）**：03 传入 `distributor_id`（买家直接上级分销员 ID）；04 先判自购（买家存在 `distributor` 记录，无论启用/停用 → 两级均 0 且不生成流水）；否则一级受益人为 `distributor_id` 对应分销员、二级受益人为该分销员关系中的上级分销员；受益人须为 `active` 且对应商品规则比例 > 0；`amount = floor(pay_amount × bps / 10000)`；`amount=0` 不生成流水。流水幂等键 `commission:{order_no}:{level}`（唯一约束兜底），并额外以 `commission_snapshot(order_no)` 唯一 + 事务内 `ON CONFLICT DO NOTHING` 保证并发快照只生效一次；`distributor.total_commission` 同事务累加。
- **退款回冲（退款完成）**：事件表 `commission_reversal(idempotency_key)` 唯一；同键同负载重放直接成功、不同负载 409 `IDEMPOTENCY_CONFLICT`。累计退款额 = 该订单此前回冲事件 `refund_amount` 之和 + 本次（不超过快照 `base_amount`）；每个层级累计目标 = `min(amount, floor(amount × 累计退款 ÷ base_amount))`，本次增量 = 目标 − 已确认（`reversed_amount + pending_offset + offset_amount`，其中 `offset_amount` 为结算时已用于抵扣历史欠款、从未实入余额的部分），保证部分退款按比例向下取整、多次累计不超原佣金、最终全额退款差额补足。待结算流水：直接增加 `reversed_amount`（全额则 `reversed`，部分保持 `pending`，剩余部分 T+7 仍可入账），并按退款目标进度扣减 `total_commission`；已入账/已回冲/待抵扣流水：在 04 事务内调用 02 同事务 `internal_balance_debit_up_to_on` 最多扣减 `min(当前余额, 现金增量)`，实际扣减计入 `reversed_amount`，不足部分计入 `pending_offset` 并置 `offset`；扣减成功且无待抵扣置 `reversed`；`total_commission` 按退款目标进度（`target − (reversed_amount + pending_offset)`）扣减，`settled_commission` 按本次现金增量扣减，保证已抵扣流水再全额退款时余额、流水与冗余统计一致（例：amount=990、offset_amount=490、实入 500，全额退款后 `reversed/rev=500/pending=0/offset=490`，余额 0、`settled_commission=0`、`total_commission=0`）。全程不写负余额（02 `ck_balance_non_negative` 兜底）。
- **T+7 结算**：每日 02:00（Asia/Shanghai，`shop-api` 启动后循环至下一次 02:00 执行）运行 `run_settlement(now)`；资格为流水 `pending` 且 03 `orders.completed_at` 所在上海自然日 ≤ `上海今日 − 7 天`（例：12-01 完成 → 12-08 02:00 入账），重复执行/并发因 `status='pending'` 行锁与 `settlement(distributor_id, period)` 唯一而幂等。结算顺序：锁流水行 → 先抵扣该分销员更早的 `offset` 流水（FIFO，写 `commission_offset`，待抵扣清零转 `reversed`）→ 剩余 `credited = amount − reversed_amount − 本次抵扣` 调 02 `internal_balance_credit_on` 入账（幂等键 `commission:{order_no}:{level}`）→ 写/累加 `settlement` 批次 → 流水置 `settled`、记 `settled_at/offset_amount/settlement_id` → `distributor.settled_commission += credited`。单笔失败重试 3 次并调用告警适配层，失败保持 `pending` 待下次任务重试。停用/解绑不阻止已产生待结算流水结算。
- **提现**：申请在事务内锁 `distributor` 行，先校验最低 100 分（400 `WITHDRAW_BELOW_MIN`），再查在审（409 `WITHDRAW_PENDING`），再校验 ≤ 可提现（409 `WITHDRAW_EXCEEDS`），条件更新 `frozen_amount += amount` 并插入 `pending` 提现单（`uk_withdraw_pending` 兜底）；审核通过 → `approved`（金额继续冻结）；拒绝 → `rejected` 并解冻；打款成功 → `completed`、`frozen_amount -= amount`、`withdrawn_amount += amount`；打款失败 → 保持 `approved` 并记录 `fail_reason`，不自动重试。可提现 = `max(0, settled_commission − frozen_amount − withdrawn_amount)`。同一分销员同时仅 `pending` 一笔（与 §5.7 部分唯一索引一致），`approved` 不阻塞新申请但冻结金额会占用可提现。
- **状态机**：流水 `pending → settled`（T+7）/ `pending → reversed`（退款作废或部分后退完）/ `settled|reversed|offset → offset`（余额不足）/ `offset → reversed`（后续佣金抵扣完）；提现 `pending → approved → completed`、`pending → rejected`、`approved → approved`（打款失败）；分销员 `active ↔ disabled`。
- **权限与审计**：后台接口逐接口校验 09 §5.4 既有四个权限码，不新增权限码；写接口无权限 403 `FORBIDDEN` 并直接写 `operation_log`（`result=0,error_code=FORBIDDEN`，含 IP/UA/request_id）。成功写操作经 `SqlOperationLogGateway` 落 `operation_log`（module=`distribution`，含操作人/角色快照、对象与前后值）；C 端提现申请另写 `operation_log`（`actor_id=NULL`、`actor_role='C端用户'`、脱敏昵称）。`withdraw_log`/`bind_log` 由数据库触发器拒绝改删。

### 14.4 微信侧与外部适配边界（均未真实联调）

- **04 微信分享参数适配层**：契约 `shop_domain::distribution::DistributionShareGateway`（`adapter_name` / `normalize_dist` / `build_product_share`）。
  - `RealDistributionShareGateway`（`DISTRIBUTION_WECHAT_ADAPTER=real`，默认）：按 `SHARE_LINK_BASE`（默认 `https://hopemall.cn`）生成 `/p/{spu_code或product_id}?dist={dist_code}` 路径、查询串、链接与标题，`app_id` 取 `WECHAT_APP_ID`/`MINIPROGRAM_APP_ID`（可选）。**不调用微信服务端接口**（二维码/海报归 05）。
  - `MockDistributionShareGateway`（`DISTRIBUTION_WECHAT_ADAPTER=mock`，仅 `APP_ENV` 为 `development`/`test` 或未设置时生效；`production` 下设 mock 启动失败，§21.1）：返回 `https://mock.hopemall.local/p/...` 与 `adapter='mock'`，用于测试与本地验证。
  - **未联调边界**：本环境没有微信小程序运行时/真机/开发者工具，`onShareAppMessage` 分享卡片渲染、`dist` 参数经微信转发实际透传、`wx.login` 会话（由 02 的 `WECHAT_ADAPTER` 负责）均未真实联调；后端只保证推广码规范化、分享路径/查询串/链接生成与绑定校验，**不得视为已与微信平台联调**。
- **02 余额同事务扩展（实现补充）**：为满足「余额不足扣至 0 并生成待抵扣」与跨表原子性，在 02 `UserService` 增加同连接事务方法 `internal_balance_credit_on` 与 `internal_balance_debit_up_to_on`（在 04 的业务事务连接上执行，不自行提交；后者扣减 `min(余额, 请求额)`、余额为 0 不写流水、同幂等键幂等返回）。未新增 `balance_ledger.biz_type`（仍为 `commission`/`commission_reversal`），02 既有 HTTP 内部接口、表结构与 02 文档口径不变。
- **03 订单接线**：`order_service_with` 在 `AppState` 默认装配中使用进程内 `DistributionCommissionGateway`（调用 04 `snapshot_commission`/`reversal_commission`）与 `SqlDistributorResolver`（按 `distributor_relation.parent_id` 返回买家上级分销员 ID）；`CommissionSnapshotRequest` 增加可选 `product_id`（`#[serde(default)]`，03 不传时 04 查 `orders/order_item`）。原 `order_service_from_env`（HTTP/mock 佣金 + `NoDistributorResolver`）保留供显式环境变量装配；03 既有测试注入替身不受影响。
- **跨模块读取**：04 T+7 结算读取 03 `orders.completed_at`（逻辑关联、无外键，不修改 03 表），因 03 内部契约只定义支付快照与退款回冲，未定义订单完成事件。

### 14.5 实现口径、歧义与取舍

1. **绑定关系与分销员身份（关键取舍，待负责人确认）**：冻结文档同时写「分销员 = 已绑定成功、可推广并获得佣金的小程序用户」「首次绑定 → 启用」与「买家本人是分销员时自购两级均不计佣」。若「首次经带参链接进入即绑定」就自动创建分销员，则所有经链接绑定的买家都会成为分销员，其任何购买都命中自购 → 上级永远无法获得佣金，与 D-N-01/N-02 直接矛盾。实现取舍：`POST /mp/distribution/bind` 只建立 `distributor_relation` 与 `bind_log`（普通买家保持非分销员，上级可正常获得佣金）；用户首次调用 `GET /mp/distribution/share` 生成推广链接时自动成为启用分销员并分配推广码（也可由后台/测试夹具预置）。自购判定为「买家存在 `distributor` 记录（启用或停用）」。该口径满足 D-N-01/02/03/06 与 E-02/15/14，如产品意图是其他成为分销员方式（如申请审核），仅需替换 `mp_share` 自动开通与 `self_purchase` 判定入口。
2. **自购与停用范围**：自购按买家本人是否为分销员判定，买家为分销员时两级均 0 且不生成任何流水；停用分销员不再作为新佣金受益人（该级比例与金额返回 0、不生成流水），但不影响其他仍启用的上级层级（如一级停用、二级仍启用时二级按规则计算），停用前已产生的待结算流水照常 T+7 入账。
3. **T+7 时点**：按完成日（Asia/Shanghai 自然日）+ 7 天的 02:00 任务入账（与 D-BR-CMS-09「12-01 完成，12-08 02:00 入账」一致），而非精确 7×24 小时；任务由 `shop-api` 启动后循环至下一次上海 02:00 执行，测试通过 `run_settlement(now)` 注入时间。
4. **部分退款与待抵扣记账**：`reversed_amount` 记已确认回冲中已实际收回部分（余额扣减 + 后续佣金抵扣），`pending_offset` 记尚未收回的待抵扣，`offset_amount` 记结算时已抵扣历史欠款而从未实入余额的部分；累计退款目标按 `floor(amount × 累计退款 ÷ base_amount)` 计算，本次现金增量 = 目标 − (`reversed_amount + pending_offset + offset_amount`)，因此多次退款累计不超过原佣金且最后差额补足（E-17），已抵扣流水再次全额退款仅回冲实入差额（D-04-02）；入账前部分退款保留 `pending` 并回冲相应金额，T+7 只入账剩余净额；全额退款在入账前置 `reversed` 作废。`total_commission` 按退款目标进度扣减（不受 `offset_amount` 影响），`settled_commission` 按本次现金增量扣减，`reversed_amount` 仅累计实际回冲/抵扣金额。
5. **幂等键分层**：流水幂等键按文档 `commission:{order_no}:{level}`；快照幂等 `snapshot:{order_no}` + `commission_snapshot.order_no` 唯一；退款事件幂等 `refund:{refund_no}`（03 `CommissionReversalRequest.idempotency_key`）；02 入账幂等 `commission:{order_no}:{level}`，回冲扣款幂等 `commission_reversal:{order_no}:{level}:{refund_no}`；同键不同负载返回 409 `IDEMPOTENCY_CONFLICT`。
6. **提现打款「余额」口径**：02 冻结文档规定 `balance_ledger.biz_type` 仅 `commission`/`commission_reversal`，且 02 不充值、不提现；因此 04 打款成功不调用 02 扣款，只更新 04 自身 `distributor.frozen_amount -= amount`、`withdrawn_amount += amount`（即「余额 = 已入账 − 已提现」与冻结各减 amount，可提现仍为 `已入账 − 冻结 − 已提现`）。若后续要求 02 余额账户同步扣减，需要 02 扩展提现扣款内部契约与 biz_type。
7. **重复提现申请语义冲突**：D-BR-WD-02 写「重复提交返回原单」，而 E-05 要求已有待审再申请返回 409 `WITHDRAW_PENDING`、E-06 并发两笔 5000 仅一笔成功另一笔 409。实现优先验收断言：同一分销员存在 `pending` 时新申请一律 409 `WITHDRAW_PENDING`（并发由 `distributor` 行锁 + `uk_withdraw_pending` 兜底），不返回原单。
8. **解绑语义**：解绑对象为分销员本人与其上级的关系（删除 `distributor_relation` 行）；该分销员的下级关系保留（其下级订单仍归该分销员一级），但该分销员不再归属原上级，因此原上级不再获得新的二级佣金；解绑前已产生流水与待结算照常结算；绑定日志永久保留。
9. **分销员冗余统计**：`total_commission` 为累计净佣金（快照 +amount，退款回冲 −增量，含待抵扣义务）；`settled_commission` 为已入账净额（T+7 入账 +实入金额，入账后退款 −增量义务）；`withdrawn_amount` 累计已打款；`frozen_amount` 当前冻结（提交 +，拒绝/打款成功 −）。可提现按 `max(0, settled − frozen − withdrawn)` 计算；极端场景（在审/待打款期间发生退款导致 `settled < frozen`）不阻断已审批提现打款，可提现钳制为 0，后续佣金优先抵扣待抵扣，已在 TECH 记录未额外冻结提现单。
10. **商品规则归属**：快照请求缺省 `product_id` 时取 03 订单首条明细 `spu_id`；03 当前仅单 SKU 下单，未来多商品订单需按明细拆分/加权口径另行确认。
11. **错误码**：比例超限 409 `RATE_SUM_EXCEEDS`；批量未确认 400 `CONFIRM_REQUIRED`；绑定自绑/循环（祖先或下级）400 `SELF_BIND`/`CYCLE_BINDING`、超两级/上级停用 409 `DEPTH_EXCEEDED`/`DISTRIBUTOR_DISABLED`；不存在 404 `DISTRIBUTOR_NOT_FOUND`/`RELATION_NOT_FOUND`/`PRODUCT_NOT_FOUND`/`CATEGORY_NOT_FOUND`/`WITHDRAW_NOT_FOUND`/`NOT_A_DISTRIBUTOR`；提现 400 `WITHDRAW_BELOW_MIN`（低于 100 分）、409 `WITHDRAW_PENDING`/`WITHDRAW_EXCEEDS`/`WITHDRAW_NOT_PENDING`/`WITHDRAW_NOT_APPROVED`/`WITHDRAW_ALREADY_COMPLETED`；必填校验 400 `VALIDATION_ERROR`（`reason`/`payout_ref`/`amount`/`dist` 等）；无权限 403 `FORBIDDEN`；服务凭证缺失/错误 401 `UNAUTHORIZED`。
12. **未覆盖/未做**：04 前端页面（PC 后台 P1–P5、小程序 M1–M6）不在本次后端任务范围；微信真机/开发者工具分享与 `dist` 透传未联调；无导出、对账文件、自动打款/转账、三级及以上分销、自动换绑、跨店分销；结算失败告警当前仅落 tracing（测试用 Fake 断言），未接入站内消息/外部告警通道；`settlement` 仅记录成功批次，失败不落表仅重试 3 次并告警。
13. **分销中心「绑定≠开通」与上级展示（与需求 §2 字面的偏差）**：需求 §2 将「分销员」定义为「已绑定成功、可推广并获得佣金的小程序用户」，而实现保留 §14.5 第 1 条「仅绑定关系不自动创建 `distributor`」的取舍（避免普通买家被误判为自购、上级永远拿不到佣金）。为兼顾小程序展示归属，`GET /mp/distribution/center` 对已绑定但未开通分销员的用户仍返回 `is_distributor=false`、`distributor_id=null` 与零值，但 `parent` 返回其上级信息（`id`/`user_id`/`nickname`/`dist_code`/`bound_at`/`depth`）；团队 `/mp/distribution/team`、佣金 `/mp/distribution/commissions`、提现 `/mp/distribution/withdrawals` 等仍要求分销员身份（非分销员 404 `NOT_A_DISTRIBUTOR`），查询 center 不触达开通逻辑。该行为与需求 §2 字面（已绑定即分销员）及 §7 M2 上级信息展示存在口径偏差，已按 D-04 验收意见修正并在本条声明，未修改冻结文档。

### 14.6 测试与自检结果

- 新增集成测试：`crates/api/tests/distribution_tests.rs` **61 项**，逐条覆盖 §8 正常 17 条（D-N-01..D-N-17）与异常 20 条（D-E-01..D-E-20），并补充：快照重放/4 并发幂等（`dist_e_12_*`）、退款事件 3 次重放幂等（`dist_e_13_*`）、多次部分退款累计与差额补足（`dist_e_17_*`）、入账前部分/全额退款、待抵扣由后续佣金抵扣、结算日边界与同日重复执行（`dist_n_16_*`）、结算失败重试 3 次与告警（`dist_settlement_retry_three_times_and_alert_on_failure`）、提现并发两笔 5000 仅一笔成功（`dist_e_06_*`）、并发重复打款仅扣一次（`dist_e_16_*`）、连续 3 次打款失败仅 1 条失败原因（`dist_e_20_*`）、权限矩阵与令牌隔离（`dist_permission_matrix_and_token_isolation`）、03 进程内契约网关与分销员解析（`dist_03_contract_inprocess_gateway_and_resolver`）、内部接口服务凭证校验、数据库约束（`ck_rule_sum`/`uk_relation_user`/`ck_relation_depth`/`uk_commission_key`/`ck_withdraw_min`/`uk_withdraw_pending`/自绑触发器/日志只追加触发器）与迁移 down→up 可逆（`dist_migration_down_then_up_reversible`）。
- D-04 缺陷回归用例（2026-12-25）：`dist_e_14_reverse_cycle_direct_and_indirect_downline_rejected`（自绑/直接下级/间接下级反向绑定 400 拒绝、正常绑定与层级上限不回归）；`dist_refund_offset_ledger_full_refund_zeroes_and_is_idempotent`（已抵扣 490、实入 500 流水全额退款后余额/流水/统计归零且重放幂等）；`dist_refund_offset_ledger_partial_refunds_top_up_without_negatives`（已抵扣流水分次部分退款差额补足且总佣金/已入账不出现负值）；`dist_admin_search_full_phone_exact_and_boundaries`（三类列表覆盖完整 11 位号、姓名、脱敏号、部分数字与 10/12 位边界，且不泄漏完整手机号）；`dist_center_bound_non_distributor_returns_parent_only`（已绑定未开通 center 返回上级，团队/佣金/提现仍 404 `NOT_A_DISTRIBUTOR`）。
- 新增单元测试：domain 5 项（比例范围与合计、佣金向下取整、累计回冲与差额补足、提现最低/超额与可提现、T+7 上海自然日与 02:00 计算）；infra 2 项（推广码规范化、real/mock 分享参数路径与链接）。单元测试合计 domain 23 + infra 11 = 34。
- 自检命令（2026-12-25）：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 全部通过：全量 **358 项**（PostgreSQL 集成 324 项含 04 的 61 项；单元 34 项：domain 23 + infra 11）。本地 PostgreSQL 17.12 验证全新库迁移成功（9 个迁移含 `20261225180000 create distribution module`），`20261225180000` down → up 成功（表 0 → 11、触发器 5 个恢复）。
- e2e（2026-12-25）：本地 PostgreSQL 17.12 + 种子超管 + 演示数据 + 本地 OSS 替身 + 无状态 10 营销 HTTP 模拟 + `WECHAT_ADAPTER=mock` + `WECHAT_PAY_ADAPTER=mock` + `DISTRIBUTION_WECHAT_ADAPTER=mock` 启动 `shop-api` / `admin-web` / 小程序预览，`npm run test:e2e` **113 项**全部通过（含 04 的 18 项；补一笔真实待审核提现夹具以消除「只读权限矩阵」用例对历史残留数据的依赖）。**模拟与真机区分**：微信小程序分享、微信支付、真实 10/04 外部服务均未真实联调。
- 实现提交与 CI：待推送 `main` 后以最终提交哈希为准（见本轮交付报告）。

## 15. 06 装修模块实现

### 15.1 数据表与迁移

- 正向：[migrations/20261225190000_create_decoration_module.up.sql](migrations/20261225190000_create_decoration_module.up.sql)
- 回退：[migrations/20261225190000_create_decoration_module.down.sql](migrations/20261225190000_create_decoration_module.down.sql)
- 独立时间戳 `20261225190000`，未修改既有迁移。本地 PostgreSQL 17.12 验证全新库 `cargo run --bin migrate` 成功；集成测试 `dec_migration_down_then_up_reversible` 覆盖 down → up（8 表、3 触发器、种子行恢复）。

表（8 张）：

| 表 | 说明 |
| --- | --- |
| `micro_page` | 微页面：`name`（≤30，允许重名）、`status`（`draft/published/offline`）、`is_home`（唯一部分索引 `uk_page_home`）、`draft_json`（草稿区块数组）、`published_version_id`、`has_unpublished`、`version`（发布乐观锁计数，实现补充）、审计与时间、软删 `deleted_at/deleted_by`（实现补充）；`idx_page_status_updated`、`idx_page_updated` |
| `page_block` | 区块：`page_id`（`ON DELETE CASCADE`）、`type`（七类校验）、`sort`（0 起）、`props` jsonb、时间；`idx_block_page (page_id, sort)`；每次保存草稿/发布/回滚按顺序重建 |
| `page_version` | 版本快照：`page_id`、`version_no`（`uk_version_no (page_id, version_no)`）、`snapshot`（`blocks + theme_ref`）、`block_count`、`published_by`、`published_at`、`op_key`（可选幂等键，`uk_version_op_key` 部分唯一，实现补充）；`idx_version_page (page_id, published_at DESC)`、`idx_version_page_no` |
| `nav_config` | 单例导航：`items`（草稿/当前编辑）、`published_items`（已生效，实现补充）、`status`（`draft/published`）、`has_unpublished`（实现补充）、`published_at`、`updated_by`、`updated_at` |
| `theme_config` | 单例主题：`primary_color/light_color/dark_color`（`char(7)` + hex CHECK）、`updated_by/updated_at` |
| `shop_profile` | 单例店铺：`name`（≤20 非空 CHECK）、`logo_asset_id/logo_url`、`intro`（≤100）、`service_phone`（≤20）、`business_hours`（≤24）、审计 |
| `terms_version` | 条款版本：`doc_type`（`agreement/privacy`）、`version_no`（`vN` 且 `uk_terms_version (doc_type, version_no)`）、`title/content/status(current/history)`、`published_by/published_at`；`uk_terms_current (doc_type) WHERE status='current'`；触发器 `trg_terms_version_immutable` 禁止发布后修改文档类型/版本号/标题/内容/发布人/发布时间 |
| `terms_consent` | 同意记录：`user_id`、`doc_type`、`version_id → terms_version(id) ON DELETE RESTRICT`、`version_no`、`agreed_at`、`ip`（varchar(45)）、`source`（≤32）；`uk_consent_user (user_id, version_id)`；`idx_consent_doc_version`、`idx_consent_user`；触发器 `trg_terms_consent_append_only`/`trg_terms_consent_no_truncate` 拒绝 UPDATE/DELETE/TRUNCATE（永久保留仅追加） |

种子：内置唯一首页（`name='首页（默认）'`，`is_home=true`，初始为已发布空白 v1，0 区块，`published_version_id` 指向 v1）、导航单例（空草稿）、主题默认 `#0071E3`（派生 `#0D85FF/#005DBA`）、店铺默认 `HOPE 严选 / 400-820-1188 / 09:00-22:00`。跨模块引用（`product/category/user/asset`）均为逻辑关联，不建跨模块外键；`admin_user` 不建外键以便迁移回退。

### 15.2 接口清单

后台（09 真实会话 `Authorization: Bearer` + 权限码：读 `decoration:read`；写草稿 `decoration:edit`；发布/回滚/下线 `decoration:publish`；店铺信息与条款发布 `shop:manage`；超管旁路；无权限 403 `FORBIDDEN` 且写操作落 `operation_log` 失败日志）：

| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| GET | `/admin/pages` | `decoration:read` | 页面列表（`status`、`keyword`、`page/page_size`）：名称、状态、`is_home/builtin`、区块数、已发布版本号、最近发布时间、`has_unpublished`；默认首页在前、更新时间倒序 |
| POST | `/admin/pages` | `decoration:edit` | 新建草稿；名称必填 ≤30；总数 ≤20（含首页），超出 400 `PAGE_LIMIT`；并发创建以 schema 级事务咨询锁串行 |
| GET | `/admin/pages/{id}` | `decoration:read` | 详情：草稿 `blocks/draft_json`、线上版本号、发布人/修改人姓名、`has_unpublished` |
| PATCH | `/admin/pages/{id}` | `decoration:edit` | 保存草稿（`name?`、`blocks?`、`autosave?`）；校验区块类型/数量/属性/链接/素材/01 商品分类引用；同步 `page_block` 与 05 素材引用（草稿 ∪ 线上）；自动保存幂等、不改线上 |
| DELETE | `/admin/pages/{id}` | `decoration:edit` | 软删页面（非首页）；解除页面全部素材引用；首页 400 `HOME_PAGE_PROTECTED` |
| GET | `/admin/pages/{id}/preview` | `decoration:read` | 草稿预览：按当前草稿渲染（商品/分类/优惠券应用降级规则），返回 `unpublished/badge`（未发布） |
| POST | `/admin/pages/{id}/publish` | `decoration:publish` | 以最新草稿发布（可带 `base_version` 乐观锁版本号、`idempotency_key`）；校验后生成版本、保留最近 5 个、清理旧版本；返回 `version_no/id/block_count/idempotent` |
| POST | `/admin/pages/{id}/offline` | `decoration:publish` | 已发布页面下线（`offline`），版本保留；首页 400 `HOME_PAGE_PROTECTED`；非已发布 409 `PAGE_NOT_PUBLISHED` |
| POST | `/admin/pages/{id}/rollback` | `decoration:publish` | 回滚到历史发布版本（`version_no`/`version_id`，可选 `base_version`/`idempotency_key`）；目标不存在 404 `VERSION_NOT_FOUND`；目标是当前线上 400 `VERSION_IS_CURRENT`；成功生成新版本并立即生效 |
| GET | `/admin/pages/{id}/versions` | `decoration:read` | 最近 5 个发布版本（倒序）：版本号、区块数、发布人/时间、快照、`is_current` |
| GET | `/admin/nav` | `decoration:read` | 导航草稿/已发布项、`status`、`has_unpublished`、`published_at` |
| PUT/PATCH/POST | `/admin/nav` | `decoration:edit` | 保存导航草稿（`items` 或直接数组）；tab 数 2–5（越界 400 `NAV_COUNT_INVALID`）；文字 >6 字截断并返回 `warnings`；校验目标/图标素材；不生效直到发布 |
| POST | `/admin/nav/publish` | `decoration:publish` | 发布导航（可带 `items` 同时保存发布）；校验 tab 数、图标必填（缺图标 400 `ICON_REQUIRED`）、跳转目标为站内已发布对象；同内容重复发布幂等 |
| GET | `/admin/theme` | `decoration:read` | 主题主色、派生浅/深色、对比度与可读性警告 |
| POST/PUT/PATCH | `/admin/theme` | `decoration:edit` | 保存主色（6 位 hex，非法 400 `COLOR_INVALID` 保留原值）；服务端派生浅/深色；立即失效缓存并全站生效；对比度 <3:1 返回 `contrast_warning` 不阻断 |
| GET | `/admin/shop` | `decoration:read` | 店铺信息 |
| GET | `/admin/brand` | 任意已登录后台会话（不依赖 `decoration:read`，不放宽写权限） | 店铺品牌只读：`{configured, name, logo_url}`，数据源为装修-店铺信息已保存内容；未配置（无 `shop_profile` 记录）返回 200 `{configured:false, name:null, logo_url:null}`，不报错；未设 Logo 时 `logo_url=null`；未登录 401 |
| GET | `/api/brand` | 公开匿名可读（UX8 新增，见 §43.3） | 与 `/admin/brand` 同源 `BrandView`，仅 `{configured, name, logo_url}` 3 键；服务端缓存 `brand:public` 60s（`update_shop` 失效），进程内按 IP 120 次/60s 限流（超限 429 `BRAND_RATE_LIMITED`），响应 `Cache-Control: public, max-age=60` |
| PATCH/PUT | `/admin/shop` | `shop:manage` | 修改名称/Logo（`logo_asset_id` 经 05 校验并同步引用，支持仅 `logo_url`）/简介/客服电话/营业时间；写操作日志与前后值 |
| GET | `/admin/terms` | `decoration:read` | 条款版本列表与两份文档当前版本（`doc_type` 过滤） |
| POST | `/admin/terms` | `shop:manage` | 按 `doc_type` 发布新版本（自动 `vN+1` 或显式递增 `version_no`；内容为空 400 `TERMS_EMPTY`；旧当前转 `history`；返回需重新同意用户数） |
| GET | `/admin/terms/consents` | `decoration:read` | 同意记录筛选（`doc_type/version_id/version_no/user/from/to/page/page_size`），永久保留无保留期截断；返回用户昵称/脱敏手机号/用户号、版本、时间、IP、来源 |

小程序（公开读；`/api/terms/consent` 需 02 C 端会话 `MpUser`；后台令牌与 C 端令牌互相隔离）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/page/{id}` | 仅返回已发布版本（`{id}` 支持数字 ID 与 `home`）；草稿/下线 404 `PAGE_NOT_PUBLISHED`；不存在/已删 404 `PAGE_NOT_FOUND`；按区块类型解析 01 商品/分类、过滤下架商品、优惠券经 `CouponGateway` 过滤、富文本再清洗；无可见区块返回 200 `blocks=[]/empty=true/degraded=true` |
| GET | `/api/nav` | 返回已发布导航；目标失效的 tab 自动隐藏，剩余不足 2 个回退默认导航（首页/分类/社区/我的，`fallback=true`）；未发布时同样回退默认；无目标固定类型 `cart`（购物车）与 `product_list`（商品列表）始终视为有效，不隐藏、不计入 `hidden_count` |
| GET | `/api/theme` | 返回已生效主色与派生色（缓存 + DB 回源） |
| GET | `/api/shop` | 返回已生效店铺信息（缓存 + DB 回源） |
| GET | `/api/terms/current` | 返回协议与隐私各自当前版本；携带有效 C 端 Bearer 时附带各文档 `accepted`、`pending`、`terms_required` |
| POST | `/api/terms/consent` | C 端上报同意 `{doc_type, version_no?, version_id?, source?}`：仅当前版本可同意，`UNIQUE(user_id, version_id)` 幂等（重复上报返回原记录 `idempotent=true`）；记录 `agreed_at`、请求 IP、来源，永久仅追加 |

内部契约（`x-service-token` 对应 `SERVICE_API_TOKEN`，`ServiceAuth`；后台/C 端令牌一律 401）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/internal/decoration/pages/{id}` | 已发布页面原始快照与版本元数据（供后续 07 统计/跨模块读取预留） |
| GET | `/internal/decoration/terms/status/{user_id}` | 用户当前条款版本与待同意文档列表（供跨服务门禁预留；进程内 03 下单门禁直接同库查询） |

### 15.3 状态、幂等、并发与缓存口径

- **页面状态机**：新建 `draft`；保存草稿不改线上（已发布/下线保存后按草稿 JSON 与线上快照比较置 `has_unpublished`）；发布 `draft|published|offline → published`，生成递增 `version_no`，`has_unpublished=false`；下线仅 `published → offline`（保留版本与 `published_version_id`）；可重新发布；首页内置不可删除/下线（400 `HOME_PAGE_PROTECTED`）。
- **发布校验**：区块 ≤20（保存即 400 `BLOCK_LIMIT`）；轮播 1–10 张且发布时 ≥1、间隔 2–8 秒；图片发布时 ≥1；商品手动/按分类发布时至少 1 个上架商品、最多 30；分类导航 2–10 个且发布时每项必须有图标与分类；优惠券 ≤6；公告发布时非空；富文本入库清洗（移除 script/style/iframe 等、事件属性、`javascript:` 链接）。失败引用不阻断发布：商品下架渲染跳过、分类停用渲染隐藏、优惠券停用整块隐藏。
- **发布幂等与并发**：每次发布/回滚在事务内取 `pg_try_advisory_xact_lock(hashtext('deco:publish:{page_id}:' || current_schema()))`，并发冲突立即 409 `PUBLISH_CONFLICT`；同时校验预读版本号/可选 `base_version`（当前已发布版本号，未发布为 0）与 `micro_page.version` 乐观锁，版本号另有 `uk_version_no` 唯一约束兜底。无未发布修改且已发布时重复发布返回当前版本（`idempotent=true`，不生成新版本）；请求带 `idempotency_key` 时通过 `page_version.op_key` 返回首次生成的版本（回滚同理）。每次发布/回滚清理超出最近 5 个的最旧版本。
- **回滚**：仅发布版本可回滚；目标版本快照的 `blocks` 写回草稿与 `page_block` 并立即发布为新版本；回滚到当前线上版本 400 `VERSION_IS_CURRENT`；不存在或已超保留期 404 `VERSION_NOT_FOUND`；发布与回滚均写 `operation_log`（操作人、前后版本/区块数）。
- **导航**：保存草稿不改变小程序已发布导航；发布时校验后原子替换 `published_items`；跳转目标仅允许 `page/product/category/community/mine/cart/product_list`（`page/product/category` 需为站内已发布/上架/启用对象；`cart` 与 `product_list` 为无需 `target_id` 的固定站内类型，未传 `target_id` 时归一化为 `target_id:null`，传入非空 `target_id` 按现有规则保留），缺图标 400 `ICON_REQUIRED`；渲染时目标失效隐藏 tab，`cart` 与 `product_list` 始终有效不隐藏，剩余 <2 个回退默认导航。
- **条款与同意**：每份文档各自 `vN` 递增，同一时刻仅一个 `current`；旧版本保留为 `history` 只读；内容发布后数据库触发器拒绝修改；同意按 `(user_id, version_id)` 唯一幂等、永久保留且数据库层拒绝改删；`POST /api/terms/consent` 三次重复仅 1 条。
- **登录与下单门禁**：02 `POST /mp/auth/login` 未勾选协议/隐私统一返回 403 `TERMS_NOT_ACCEPTED` 且不建会话/不落用户（已按 02 U-AUTH-08「以 06 条款模块为准」更新原 `user_tests` 断言）。首次登录（无任何历史同意）且勾选时，按当前版本写入同意记录（`source=login`，IP 取请求头）；已有历史同意但当前版本变化时不自动写入，登录成功并在响应附加 `terms_required/pending_terms`，用户显式同意（可来自 `version_update`）后清除待同意；03 下单前调用 `ensure_terms_accepted`，存在未同意当前文档返回 403 `TERMS_NOT_ACCEPTED`（无当前条款时不限制，浏览不受限）。
- **素材与 01/10 引用**：页面区块/导航图标/店铺 Logo 均保存 05 `asset_id` 与原图 URL，保存前调用 05 `resolve` 校验存在且未软删（缺失 404 `ASSET_NOT_FOUND`、已删 409 `ASSET_DELETED`）并回填权威 URL；页面引用按「草稿 ∪ 线上快照」同步，避免草稿删除仍被线上使用的素材被误删；发布/回滚/删除页面/移除区块/更换 Logo 时同步解除，主事务提交失败时反向补偿；05 删除被引用素材返回 409 `ASSET_IN_USE`。商品与分类引用直接校验 01 的 `product/category`（存在、未删；发布商品需上架、导航商品需上架/分类需启用）；优惠券引用经 `CouponGateway.active_coupon_ids` 过滤。
- **Redis 缓存与失效**：`shop-infra::cache` 实现轻量 RESP `RedisCache`（`REDIS_URL`，GET/SET EX/DEL，单命令 400ms 超时），未配置或不可达时使用 `NoopCache`/失败降级直读 DB；`app` 层缓存键 `deco:page:{id}`、`deco:page:home`（TTL 120s）、`deco:nav`/`deco:theme`/`deco:shop`/`deco:terms:current`（TTL 300s）；页面发布/下线/回滚/删除同时失效页面缓存与导航缓存，主题/导航/店铺/条款发布失效对应键；缓存 JSON 非法时删除并回源数据库，缓存永不作为唯一数据源。跨模块（01 商品下架/分类停用）依赖 TTL 过期与下次回源重建。
- **错误码汇总**：400 `PAGE_LIMIT`/`BLOCK_LIMIT`/`BLOCK_TYPE_INVALID`/`BANNER_LIMIT`/`BANNER_IMAGES_REQUIRED`/`IMAGE_LIMIT`/`IMAGE_REQUIRED`/`GOODS_LIMIT`/`GOODS_EMPTY`/`CATEGORY_LIMIT`/`COUPON_LIMIT`/`NOTICE_EMPTY`/`NAV_COUNT_INVALID`/`ICON_REQUIRED`/`COLOR_INVALID`/`LINK_INVALID`/`TERMS_EMPTY`/`TERMS_VERSION_INVALID`/`HOME_PAGE_PROTECTED`/`VERSION_IS_CURRENT`；403 `FORBIDDEN`/`TERMS_NOT_ACCEPTED`；404 `PAGE_NOT_FOUND`/`PAGE_NOT_PUBLISHED`/`VERSION_NOT_FOUND`/`PRODUCT_NOT_FOUND`/`CATEGORY_NOT_FOUND`/`ASSET_NOT_FOUND`/`TERMS_NOT_PUBLISHED`；409 `PUBLISH_CONFLICT`/`ASSET_IN_USE`/`ASSET_DELETED`/`TERMS_VERSION_EXISTS`/`PAGE_NOT_PUBLISHED`（下线非已发布）。

### 15.4 实现口径、歧义与取舍

1. **首页种子与空装修降级**：文档未明确内置首页初始状态；实现将首页种子为已发布空白 v1（0 区块），占 1 个页面名额，首页始终可访问且不可删除/下线；空页面允许发布，MP 返回 200 `blocks=[]/empty=true`（若原始区块因失效被全部隐藏则 `degraded=true`），不返回 500/404；存在区块的发布校验（轮播缺图等）仍拦截。
2. **派生色公式**：按 Q-04「亮度 ±8% 保色相」实现为 HSL 亮度 ±0.08、色相饱和度不变（默认 `#0071E3 → #0D85FF/#005DBA`）；冻结文档示例 `#4A9BEC/#0057B0` 与严格 HSL ±8% 计算结果不一致，按公式口径实现并记录，未修改冻结文档。
3. **优惠券网关（原 06 实现时 10 未实现）**：原 `CouponGateway` 默认 `UnconnectedCouponGateway` 返回空集合，渲染时优惠券区块整块隐藏（不会伪造启用）；测试注入 `FakeCoupon` 覆盖启用/部分停用/全部停用；发布不因券引用失效阻断（符合 E-15 降级）。**10 营销已实现（见 §16），06 后端默认注入 `MarketingCouponGateway`（10 券模板 `status='enabled'` 为启用态），被引用的券模板均非启用态时整块隐藏。**
4. **条款草稿**：冻结 §6.3 提到条款草稿，但 §11.1 仅列 `POST /admin/terms` 发布与同意记录查询；实现不单独存储条款草稿，发布直接生成 `current` 版本并将旧版转 `history`（`status` 预留 `draft` 值但未使用），发布后内容不可修改。
5. **登录未勾选错误码**：按 06 `DEC-E-09` 统一为 403 `TERMS_NOT_ACCEPTED`（不再返回 02 旧 400 `AGREEMENT_REQUIRED`），并同步更新 `user_tests.rs` 对应断言；02 U-AUTH-08 已写明「版本与同意校验以 06 条款模块为准」。
6. **首次同意与版本更新弹窗**：首次登录（无历史同意）且勾选时自动写入当前版本同意记录（来源 `login`，满足 DEC-N-13）；已有历史同意但当前版本变化时不自动写入，登录成功返回 `terms_required=true` + `pending_terms`，需显式 `POST /api/terms/consent`（来源可传 `version_update`，记录 IP/时间），满足 DEC-N-09/N-17；未同意前下单返回 403 `TERMS_NOT_ACCEPTED`，浏览与登录态保留（Q-05）。同意接口仅允许当前版本，旧版本号返回 400 `TERMS_VERSION_INVALID`。
7. **导航校验与降级**：保存草稿即校验跳转目标必须为站内已发布/上架/启用对象或允许的固定类型（Q-06，`cart`、`product_list` 无需目标对象），保存允许缺图标，发布时缺图标 400 `ICON_REQUIRED`；文字超 6 字截断并返回 `warnings`；运行时目标失效隐藏 tab，剩余 <2 个回退默认导航并返回 `fallback=true`。页面发布/下线/删除同时失效导航缓存；01 商品/分类状态变化不做跨模块主动失效，依赖缓存 TTL。
8. **链接合法性**：仅允许站内对象（轮播/图片白名单为 `page/product/category/coupon/product_list`；公告白名单为 `page/product/category/coupon/community/mine/product_list`，不含 `cart`；导航白名单为 `page/product/category/community/mine/cart/product_list`，不含 `coupon`；`product_list` 为商品列表固定跳转类型，无需 `target_id`，缺省/null 时归一化为 `target_id:null`）或站内路径（`/`、`pages/` 开头，且拒绝 `http(s)://` 外链、`javascript:`、`data:`、`vbscript:`、`//`）；区块链接允许 `path`，导航目标不允许 `path`；区块微页面链接在发布时要求目标已发布（指向自身页面除外）；商品/分类区块链接校验存在未删，导航更严格（商品上架、分类启用）；优惠券 ID 在 10 未实现时只在渲染过滤，10 实现后仍按 06 `CouponGateway` 渲染过滤（模板启用态见 §16），不在 06 保存期强校验存在性。
9. **区块尺寸/上限补充**：文档未明确图片区块最多张数与公告字数，实现图片区块 ≤10（`IMAGE_LIMIT`）、公告文字 ≤200 字（`NOTICE_EMPTY`/校验）、轮播高度 80–600（默认 172）；分类导航保存允许 0–10 便于草稿占位、发布强制 2–10 且图标必填；商品按分类渲染包含该分类及二级子分类，最多 30 个上架商品；富文本采用白名单标签清洗（允许 p/h1-h6/strong/b/em/i/u/s/ul/ol/li/blockquote/a/img/span/div/pre/br/hr）并过滤事件属性与危险协议。
10. **页面删除与版本**：文档仅规定首页不可删除；实现允许删除非首页（软删 `deleted_at/deleted_by`，解除素材引用，保留历史版本数据但不参与列表/小程序），不提供恢复入口；未删除页面的版本超 5 个自动清理最旧。
11. **素材引用字段编码**：`asset_reference.module='decoration'`；页面 `target_type='page'`、`field=b{block}.img{item}/b{block}.icon{item}/b{block}.rich{item}`（≤24 字符）；导航 `target_type='nav'`、`field=t{index}`；店铺 `target_type='shop'`、`field='logo'`；`target_no` 取页面名/店铺名（截断 32）/固定标签。草稿与线上引用取并集，页面删除/区块移除/Logo 更换时核减。
12. **内部契约**：除文档 §11 的后台/小程序接口外，补充两个 `x-service-token` 内部只读契约（已发布页面原始快照、用户条款同意状态），用于后续 07 统计与跨服务门禁预留；本期不实现装修曝光/点击统计（§11.3 预留对象标识，不在范围）。
13. **后台保存与发布权限拆分**：`decoration:edit` 负责草稿/导航草稿/主题保存（主题保存即生效，按编辑权限），`decoration:publish` 负责页面发布/回滚/下线与导航发布，`shop:manage` 负责店铺信息与条款发布；权限拒绝写失败操作日志（`module=decoration`, `result=0`, `error_code=FORBIDDEN`）。
14. **未覆盖/未做**：06 前端页面（PC 后台 9 页面/10 弹层与小程序 6 帧）不在本次后端任务范围；真实 Redis 服务未启动，`RedisCache` 通过 RESP 协议单测（mock TCP）验证，集成测试用 `MemoryCache` 与不可达 Redis 验证失效/降级；真实 10 营销、微信真机未联调；装修曝光与点击统计不在本期。

### 15.5 测试与自检结果

- 新增集成测试 `crates/api/tests/decoration_tests.rs` **45 项**（含 D-06-01 回归 2 项），覆盖 §8 全部正常 18 条（DEC-N-01..18）与异常 21 条（DEC-E-01..21，其中 E-20 由 `dec_n_16_home_page_builtin_protected` 覆盖），并补充：导航失效隐藏/回退（`dec_nav_target_invalid_hides_tab_or_falls_back`）、权限与令牌隔离/内部服务凭证（`dec_permissions_and_token_isolation_and_internal_service_token`）、缓存命中/脏缓存回源/失效/Redis 不可达降级（`dec_cache_and_redis_fallback_not_source_of_truth`）、区块与链接/店铺校验、发布校验与对比度警告（`dec_validation_limits_links_and_publish_rules`）、店铺 Logo 引用与 05 禁删（`dec_shop_logo_reference_and_asset_delete_path`）、条款门禁与内部状态（`dec_terms_order_gate_and_internal_status`）、数据库约束/只追加触发器/条款不可变（`dec_db_constraints_append_only_and_immutable_terms`）、迁移 down→up 可逆（`dec_migration_down_then_up_reversible`）、回滚素材引用重登与已删素材拒绝（`dec_d_06_01_rollback_reregisters_asset_ref_and_blocks_delete`、`dec_d_06_01_rollback_to_version_with_deleted_asset_conflict`）。
- 新增单元测试：`shop-infra::cache` 4 项（URL 解析、RESP 编码、`MemoryCache` 过期计数、`RedisCache` 对 mock RESP 服务的 SET/GET/DEL 往返）。
- `product_list` 链接白名单回归（2026-12-29）：轮播、图片、公告区块与底部导航保存 `{"type":"product_list"}` 成功并归一化为 `{"type":"product_list","target_id":null}`，区块发布与导航发布、小程序 `/api/nav` 展示通过；未知类型与跨白名单类型（区块 `cart`、导航 `coupon`）仍返回 400 `LINK_INVALID`（新增领域单测 3 项、集成测试 3 项）。无数据库迁移，链接仍存 JSON，接口结构不变，回滚仅需回退代码。自检（本沙箱独立 PostgreSQL 17.12，全新库 `hope_product_list_test`）：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked` 退出码均为 0，全量 **661 passed / 0 failed**（基线 655 + 新增 6），集成测试跳过数为 0。
- 自检命令（2026-12-25，本地 PostgreSQL 17.12）：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo run --bin migrate`（全新库 10 个迁移含 `20261225190000 create decoration module`）、`cargo test --workspace` 全部通过：全量 **407 项**（PostgreSQL 集成 369 项含 06 的 45 项；单元 38 项：domain 23 + infra 15）。
- e2e（2026-12-25）：本地 PostgreSQL 17.12 + 种子超管 + `e2e/seed-demo.mjs` + 05 素材夹具 + 本地 OSS/10 模拟 + `mock` 微信适配启动 `shop-api` / `admin-web` / 小程序预览，`npm run test:e2e` **129 项**全部通过（既有 113 项零回退 + 06 前端 16 项；06 后端修复后复跑全绿）。

### 15.6 06 前端实现与口径/歧义自决记录（PC 后台 + 小程序）

实现位置：`admin-web/src/views/Decoration*.vue`（9 页面）、`components/decoration/`（区块画布卡片、链接目标、01 商品/分类选择弹层、M3 发布确认、M4/M5 版本历史与回滚弹层）、`api/decoration.ts`、`utils/decoration.ts`；小程序 `pages/index/`（微页面渲染器，首页及 `?id=` 微页面）、`pages/shop/`、`pages/terms/`、`api/decoration.ts`、`utils/decoration.ts`、`utils/termsGate.ts`；预览壳 `miniprogram/preview/main.ts` 与两端 Vite `/api` 代理。未改 `crates/`、`migrations/` 与 `docs/product/` 冻结文档。

歧义与口径自决（按用户授权先查文档与 TECH §15 自决）：

1. **深链冲突**：设计稿小程序 `#m1–#m6` 已被 01 分类/商品占用（04 亦避让用 `#d` 前缀），故 06 预览深链用 `#dec1–#dec6`（首页微页面 / 店铺信息 / 条款页 / 首次登录 / 版本更新弹窗态 / 导航主题态）及 `#/pages/index/index?id=...` 等完整路径。后台设计短链 `pages/editor/preview/nav/theme/shop/terms/consents` 已映射，`states` 已被 01 库存占用，装修异常态用 `#dec-states`（完整路径 `/admin/decoration/states` 均可达）。
2. **直接发布与草稿顺序**：后端 `POST /admin/pages/{id}/publish` 仅接收 `base_version`、`idempotency_key`，发布的是服务端最新草稿。为同时满足 DEC-PAGE-11 无须手动保存与 DEC-N-14 以最新草稿为准，前端「直接发布」在确认后先自动保存本地脏草稿（`autosave=false`），保存失败则中止发布，再调发布接口。幂等键在同一次发布意图（重复点击/网络重试）内复用；409 `PUBLISH_CONFLICT` 弹层展示「同步最新线上状态」按钮刷新 `base_version` 并换发新幂等键后由用户确认重试。
3. **自动保存**：停止编辑 2 秒防抖与切换区块立即触发；所有 PATCH 经串行 Promise 链执行（避免并发写 `page_block` 与素材引用冲突），失败链自动恢复不阻塞后续重试。失败时顶部显示「草稿未保存」与重试按钮，保留本地修改并写 `localStorage` 备份（按页面 ID 区分），重进编辑器自动恢复未同步修改或放弃；线上版本始终不变。
4. **主题即时取色**：`/api/page/home` 快照内嵌 `theme` 在主题保存时随页面缓存最长 120s TTL 过期，故小程序页面渲染样式以实时 `/api/theme` 返回的 `primary_color/light_color/dark_color` 为准，保证 DEC-THM-04 保存即全站生效无需重发布页面。
5. **条款草稿与发布**：按 §15.4 第 4 条服务端无条款草稿接口，前端不伪造「保存到服务端草稿」，编辑器内容在本地 `localStorage` 暂存并明确标注「本地草稿未发布」；历史版本只读展示，可一键将内容载入下一版本编辑器。发布省略 `version_no` 由服务端原子递增 `vN+1` 避免显式版本号竞争；M10 通过 `GET /admin/terms/consents?version_id={当前版本id}` 的 `total` 展示真实需重新同意用户数。
6. **权限与 403 呈现**：权限码严格按 09 §5.4 与 TECH §15.2（`decoration:read` 控制装修菜单与页面访问，缺则进 `/admin/403`；`decoration:edit` 管草稿/导航草稿/主题保存；`decoration:publish` 管发布/回滚/下线；`shop:manage` 管店铺信息与条款发布）。06 API 客户端统一 `skipForbiddenRedirect`，对按钮级越权采用「禁用 + 权限标签 + 内联/弹层展示真实 403 `FORBIDDEN`（含失败操作日志已写说明）」或后台入口禁用，避免操作途中被强制跳走丢失上下文；同时提供服务端直调 403 验证与失败 `operation_log` 断言。
7. **小程序首页入口与导航**：`app.json` 首页置于首位 `pages/index/index`，`navigationStyle: custom` 沿用项目风格；自定义底部 tab 栏在各页面内联渲染（预览渲染器不支持自定义组件，内联保证原生 WXML 与浏览器预览一致）。原生 `wx:for`/`wx:key` 避免 `<picker>`/`bindchange`（预览层未实现），勾选交互用 `view` + `bindtap`。05 图片 URL 直接渲染原图 URL；`category` 导航自定义目标带 `target_id` 时跳 `/pages/product/list?category_id=`，默认回退导航 `category` 无 `target_id` 时跳 `/pages/category/index`。
8. **条款登录与门禁**：登录页协议版本号动态取 `/api/terms/current`，`agreement_version` 参数按当前版本拼接（≤32 字符），不再硬编码 v3/v2。`403 TERMS_NOT_ACCEPTED` 与 `ACCOUNT_DISABLED` 分支拆开：前者显示专门条款引导面板且不建会话，后者才显示禁用页。首次登录勾选由后端写 `source=login`；已有历史同意但版本更新时登录成功返回 `terms_required` 并 `reLaunch` 到首页弹更新窗（显式上报 `source=version_update`）。按 Q-05「浏览不受限」，重同意弹窗提供「稍后再说」收起为顶部提示条；下单在 `order/confirm` 提交前预检条款状态并捕获真实 `403 TERMS_NOT_ACCEPTED` 弹同意引导，领券入口同样先查同意状态。已同意文档在弹窗内默认勾选标识「当前版本已同意」，仅未同意文档需显式勾选，支持只同意部分文档后拦截其余文档（BR-TRM-08）。
9. **05 素材引用联动**：更新既有 `utils/asset.ts` `referencePresentation`，`module='decoration'` 的 `page`/`nav`/`shop` 引用可分别跳转装修编辑器、导航页、店铺页（解析 `b{i}.img{j}/icon{j}/rich{j}`、`t{i}`、`logo` 为中文位置说明），并将原「装修未上线不可跳转」单测同步更新为跳转断言（引用计数与 409 行为完全由 05 后端裁决）。富文本插图同步写入 `props.images`（供后端按 `b{i}.rich{j}` 追踪 05 引用）与清洗后的 `<img src>`。
10. **字号阶梯与无 emoji**：06 页面与富文本 `rich-text` 内 `h1–h6`/`p`/`li` 统一显式约束到项目 e2e 阶梯（34/28/22/17/15/13/12/11/9.5/9），06 e2e 对后台列表、编辑器、预览、异常页与小程序首页、店铺/条款页执行了 `auditVisual` 检查通过。设计稿 §9 的 `13.5/12.5/11.5/10.5` 未直接用于正文（沿用全站 `auditVisual` 既有阶梯），属已记录样式口径取舍。
11. **未联通边界（如实呈现，未伪造）**：10 优惠券模块未实现，`CouponGateway` 默认返回空集，故小程序优惠券区块在 10 未联通时由服务端整块隐藏（DEC-E-15），编辑器/后台预览保留券模板 ID 引用编辑；点击领券按钮在条款同意后明确提示 10 券接口未联通（未伪造领券成功）。社区跳转仅提示属 10 占位（X-32），我的跳既有 `/pages/mine/index`。同意记录导出按钮按 DEC-TRM-06 禁用标注后续提供。

自检与验证（2026-12-25，本地隔离 PostgreSQL 17 `127.0.0.1:55440` 新库 `migrate` 全新迁移 + 种子超管 + `seed-demo` + 05 素材夹具，后端二进制为 `6cf48f3` 构建产物，`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`MARKETING_ADAPTER=http` 指向本地 10 模拟 HTTP 服务、本地 OSS PostObject 兼容替身）：

- `npm run lint` 退出码 0（0 error）；`npm run typecheck` 通过（admin `vue-tsc` + miniprogram `tsc` 及 preview tsconfig）；`npm run test` **105 项**通过（17 个测试文件；既有 94 项零回退，其中 05 素材引用 1 项断言原位更新为已上线装修跳转 + 新增 06 纯逻辑单测 11 项）；`npm run build` 通过。
- `npm run test:e2e` **129 项全部通过**（既有 113 项零回退 + 新增 `e2e/decoration06-verify.mjs` **16 项** 06 关键路径断言），截图输出至 `artifacts/screenshots/06-*.png`。06 用例中重复执行同一测试套件两次亦通过（幂等/清理可重跑）。
- 浏览器模拟预览已验证；**微信开发者工具与真机未验证**，10 优惠券真实领取与真实 OSS/微信环境未联调。


### 15.7 06 验收整改记录（D-06-01，中危）

- **缺陷与根因**：独立验收 D-06-01 指出 `rollback_page` 计算素材引用差集时把目标版本区块误并入 `old_refs`（原为 `old_refs = merge(草稿, 当前线上, target_blocks)`，`new_refs = target_blocks`）。当目标版本独有的素材 X 当前未被草稿/线上引用时，`old_set` 与 `new_set` 都包含 X，05 `sync_references` 的 `added = new_set - old_set` 为空，既不重新登记 `asset_reference`/`ref_count`，也不校验素材状态；导致回滚后线上仍引用 X 但 `ref_count=0`、05 可 `DELETE` 返回 200（应 409 `ASSET_IN_USE`），且回滚到引用已软删素材 Y 的版本返回 200（应 409 `ASSET_DELETED`）。
- **修复口径**：`old_refs` 仅取「当前草稿 ∪ 当前线上已发布快照」的引用并集（`collect_block_asset_refs(old_draft) ∪ collect_block_asset_refs(old_published)`），**不再并入 `target_blocks`**；`new_refs = collect_block_asset_refs(target_blocks)`。`sync_page_refs` 在发布事务提交前执行：目标版本独有素材作为 `added` 经 05 `sync_references` 重新登记（`ref_count +1`、写入 `asset_reference`，05 删除返回 409 `ASSET_IN_USE`），若目标素材已软删则由 05 同步返回 409 `ASSET_DELETED` 并回滚本事务（版本、线上页面、`page_block` 均不变）；目标版本不再包含的旧引用作为 `removed` 核减（解除后可删）；提交失败仍按既有逻辑反向补偿。
- **失效引用口径确认**：回滚按目标版本快照直接还原区块，不重新执行发布期的商品/分类业务校验；引用已停用/下架商品或停用/删除分类时继续按渲染降级处理（商品跳过、分类隐藏/整块隐藏、不足时页面空态），不因业务对象状态阻断回滚；仅 05 素材引用在同步阶段做存在性与未软删校验并在失败时拒绝回滚（409 `ASSET_DELETED`/404 `ASSET_NOT_FOUND`），以保护 05 引用计数与线上素材可用性。
- **回归用例**：
  - `dec_d_06_01_rollback_reregisters_asset_ref_and_blocks_delete`：v1(素材 X) → v2(无 X，X `ref_count=0`) → 回滚 v1 生成 v3，断言 X `ref_count=1`、`asset_reference` 1 行（`decoration/page/{page_id}/b0.img0`）、05 删除 409 `ASSET_IN_USE`；再回滚 v2 生成 v4，断言引用释放为 0 且 05 删除 200。
  - `dec_d_06_01_rollback_to_version_with_deleted_asset_conflict`：v1(素材 Y) → v2(无 Y) → 05 软删 Y 200 → 回滚 v1 断言 409 `ASSET_DELETED`；断言线上仍为 v2（`published_version_no=2`、内容为 v2、版本列表仍为 v2/v1）、`ref_count=0`、引用 0 行。
- **验证**：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`（**407 项**）、`npm run test:e2e`（**129 项**）全绿；O-06-01..05 观察项按验收建议保留现状并记录于 `PROJECT.md` §7 待决策，不改代码。

## 16. 10 营销模块实现

实现位置：`crates/domain/src/marketing.rs`；`crates/infra/src/marketing/{mod,model,contract,levels,exchange,coupon,ads,community,gateway}.rs`；`crates/api/src/marketing/{mod,admin,mp,internal}.rs` 与路由 `crates/api/src/routes.rs`；02 同事务积分辅助 `crates/infra/src/user/service.rs`；03/06 装配 `crates/infra/src/order/{mod,gateways}.rs`、`crates/infra/src/decoration/service.rs`、`crates/api/src/state.rs`；集成测试 `crates/api/tests/marketing_tests.rs`。未改动 `docs/product/` 冻结文档，未触碰 1224/1221 仓库。

### 16.1 数据表与迁移

- 正向：[migrations/20261225200000_create_marketing_module.up.sql](migrations/20261225200000_create_marketing_module.up.sql)
- 回退：[migrations/20261225200000_create_marketing_module.down.sql](migrations/20261225200000_create_marketing_module.down.sql)
- D-10-01 约束放宽（独立时间戳）：[migrations/20261225210000_relax_coupon_instance_expired_used_check.up.sql](migrations/20261225210000_relax_coupon_instance_expired_used_check.up.sql) / [down.sql](migrations/20261225210000_relax_coupon_instance_expired_used_check.down.sql)。放宽 `ck_coupon_instance_used`，允许 `expired` 保留 `used_order_no/used_at`（已核销券退款时过期，审计痕迹不丢）；down 先清理 `expired` 行的使用字段再恢复旧约束（可逆）。
- 积分兑换 SKU 绑定（独立时间戳 `20261228180000`，详见 §28）：[migrations/20261228180000_exchange_goods_sku_binding.up.sql](migrations/20261228180000_exchange_goods_sku_binding.up.sql) / [down.sql](migrations/20261228180000_exchange_goods_sku_binding.down.sql)。给 `exchange_goods` 与 `exchange_order` 增加可空 `product_id/sku_id` 及成对非空 CHECK，并给有效绑定建部分唯一索引；存量行保持 NULL（legacy），不猜测回填。
- G-07 等级重算运行表（独立时间戳 `20261229100000`，详见 §16.6）：`migrations/20261229100000_growth_level_recalc.{up,down}.sql`。纯新增 `growth_level_recalc_run` 表与索引（不改既有热表），down 直接 DROP 该表。
- 独立时间戳 `20261225200000`、`20261225210000`，未修改既有迁移。本地 PostgreSQL 17.12 验证：全新库 `migrate` 记录两条迁移成功；独立库 up → down → up 成功（含 20261225210000 写入 `expired` + 使用字段后 down 清理为 NULL、再 up 可重新写入）；集成测试 `mkt_decoration_gateway_auth_and_migration_reversible` 按 `20261225210000.down → 20261225200000.down → 20261225200000.up → 20261225210000.up` 覆盖 down（18 张表全部移除、02 `"user"` 等既有表保留）→ up（4 条等级种子、`point_rule` 种子与 `member_level` 自增（ID > 4）恢复）。迁移账号（DDL）与运行账号（仅 DML + 序列 USAGE）分离沿用既有口径，新表通过 `migrate` 后授权应用账号。

表（18 张 + 1 序列 + 1 函数 + 4 触发器；冻结文档清单 13 张 + 实现补充 5 张：`growth_account`、`coupon_claim_counter`、`ad_display`、`marketing_quote`、`marketing_order`/`marketing_refund` 中后两张为 03 契约幂等补充）：

| 表 | 说明 |
| --- | --- |
| `member_level` | 等级：`name`（`uk_level_name`）、`threshold`（≥0，`uk_level_threshold`）、`discount_rate`（万分比 0–10000，9000 = 9 折）、`status`（enabled/disabled）、时间；`id BIGINT GENERATED BY DEFAULT AS IDENTITY (START WITH 101)`。种子 4 级：普通会员 0/10000、银卡会员 500/9500、金卡会员 2000/9000、钻石会员 8000/8500 |
| `growth_account`（补充） | 成长值账户：`user_id` 主键、`level_id → member_level(id) ON DELETE RESTRICT`（等级权威指针）、`balance`（≥0，累计成长值）、`version`、时间；`idx_growth_account_level` |
| `growth_ledger` | 成长值流水：`user_id`、`change_value`（≠0，正增负减）、`balance_after`（≥0）、`source`（order/refund/manual）、`order_no`、`idempotency_key`（`uk_growth_idem`）、`level_before/level_after/remark`（补充）、`created_at`；`idx_growth_user (user_id, id DESC)`、`idx_growth_order`；触发器 `trg_growth_ledger_append_only/no_truncate` 拒绝 UPDATE/DELETE/TRUNCATE |
| `growth_level_recalc_run`（G-07 新增，迁移 `20261229100000`） | 等级重算运行单：`status`（pending/running/succeeded/failed）、`trigger_level_id`（逻辑关联 `member_level.id`）、`trigger_action`、`changed_fields JSONB` 数组、`requested_by`、`batch_size`、`last_user_id`（主键游标）、`total_count/processed_count/changed_count/unchanged_count/failed_count`、`batch_count/pass_count/retry_count`、`rerun_requested`、`duration_ms`、`last_error`、时间戳；**`uk_growth_level_recalc_active ((1)) WHERE status IN ('pending','running')` 部分唯一索引**保证同一时刻至多一条活动任务；进度更新可改（非流水表），终态与 `operation_log` 完成审计同事务提交（详见 §16.6） |
| `point_rule` | 单一生效规则：`id`（固定 1）、`ratio_tenths`（0–100 十分位整数）、`status`、`updated_by/updated_at`；种子 `ratio_tenths = 10`（1.0 分/元，即每 1 元实付返 1 积分） |
| `coupon_template` | 券模板：`name`（≤60）、`type`（full_reduction/no_threshold）、`amount`（≥1 分）、`threshold`（≥0 分）、`valid_type`（fixed/relative）、`valid_from/valid_to/valid_days`、`total_qty`（≥1）、`issued_qty`、`per_user_limit`（默认 1，1–100，补充）、`status`、`created_by/updated_by`、时间；CHECK：`ck_coupon_issued_range`、`ck_coupon_threshold_matches_type`、`ck_coupon_validity`（fixed 须起止且 `valid_to > valid_from` 且无 `valid_days`；relative 须 `valid_days` 1–365 且无起止）；`idx_coupon_template_status`、`idx_coupon_template_created` |
| `coupon_instance` | 券实例：`template_id → coupon_template(id) ON DELETE RESTRICT`、`user_id`（不建跨模块外键）、`status`（unused/used/expired/voided）、`valid_from/valid_to`、`used_order_no/used_at`、时间；`uk_coupon_use` 部分唯一索引 `(used_order_no) WHERE used_order_no IS NOT NULL`（一单一券）；`ck_coupon_instance_used`（经 `20261225210000` 放宽）：used 必有订单号与核销时间；expired 允许保留使用字段（已核销后退款过期，审计可追溯）或两字段为空（未使用即过期）；unused/voided 必须清空；`idx_coupon_user (user_id, status, valid_to)`、`idx_coupon_instance_template` |
| `coupon_claim_counter`（补充） | 每人限领计数：主键 `(template_id, user_id)`、`claimed_qty ≥ 0`、`updated_at`、`template_id` 级联删除；条件更新保证同人并发领取不超限 |
| `coupon_grant` | 发放记录：`template_id`、`user_id`、`instance_id → coupon_instance(id) ON DELETE RESTRICT`、`channel`（claim/grant/exchange）、`operator`、`operator_id`（补充）、`created_at`；`idx_coupon_grant_template/user/created` |
| `exchange_goods` | 兑换商品：`name`（≤60）、`type`（goods/coupon）、`points`（≥1）、`stock`（≥0；非自管项仅作兼容列值保留，展示与占用按库存源计算：绑 SKU 项取 SKU 可售库存，未绑 SKU 券类取券模板剩余可发量，仅未绑 SKU 实物 goods 沿用自管 `stock`，见 §28.7）、`coupon_template_id → coupon_template(id) ON DELETE RESTRICT`、`product_id?/sku_id?`（跨模块逻辑关联，`ck_exchange_goods_sku_binding` 要求两列同时 NULL 或同时非 NULL；NULL 即 `legacy=true`）、`status`、`created_by/updated_by`、时间；`uk_exchange_goods_active_sku` 部分唯一索引 `(sku_id) WHERE sku_id IS NOT NULL AND status='enabled'`；`idx_exchange_goods_product`、`idx_exchange_goods_status` |
| `exchange_no_seq`（补充） | 兑换单号独立序列（不随业务回滚复用） |
| `exchange_order` | 兑换单：`exchange_no`（`uk_exchange_no`）、`user_id`、`goods_id`、`goods_name/goods_type/points` 快照、`product_id?/sku_id?` 快照（`ck_exchange_order_sku_binding`；NULL 即该单来自 legacy 未绑定商品）、`status`（completed/failed）、`idempotency_key`（`uk_exchange_idem`）、`coupon_instance_id → coupon_instance(id) ON DELETE RESTRICT`、`created_at`；`idx_exchange_order_sku`、`idx_exchange_user`、`idx_exchange_created` |
| `ad_config` | 弹窗广告：`title`（≤60）、`image_url`、`asset_id`（05 素材）、`jump_type`（product/category/page）、`jump_target`、`start_at/end_at`（可空，`ck_ad_window` 要求结束晚于开始）、`priority`（默认 0）、`status`、`created_by/updated_by`、时间；`idx_ad_status_priority (status, priority DESC, id DESC)` |
| `ad_display`（补充） | 自然日展示占用：主键 `(user_id, display_date)`（北京时间自然日）、`ad_id → ad_config(id) ON DELETE RESTRICT`、`closed_at`、`created_at` |
| `community_topic` | 主题：`user_id`、`title`（≤60）、`content`（TEXT）、`images` jsonb（`[{asset_id,url}]`）、`asset_ids` jsonb、`status`（pending/approved/rejected/hidden）、`reject_reason`、`hit_words` jsonb（敏感词命中，补充）、`resubmit_of`（旧主题 ID，补充）、`reviewed_by/reviewed_at`（补充）、时间；`idx_topic_status (status, created_at DESC, id DESC)`、`idx_topic_user` |
| `community_comment` | 评论：`topic_id → community_topic(id) ON DELETE RESTRICT`、`user_id`、`content`（≤200）、`status`（同四态）、`reject_reason`、`hit_words`、`reviewed_by/reviewed_at`、时间；`idx_comment_topic/status/user` |
| `audit_log` | 审核日志（只追加）：`target_type`（topic/comment）、`target_id`、`action`（submit/resubmit/approve/reject/hide）、`from_status/to_status`、`operator`、`operator_id`（补充）、`reason`、`created_at`；`idx_audit_target`；触发器 `trg_audit_log_append_only/no_truncate` |
| `marketing_quote`（补充） | 03 quote 幂等快照：`idempotency_key`（唯一）、`order_no`（唯一）、`user_id`、`coupon_instance_id`、`item_amount/member_discount_amount/coupon_discount_amount/pay_amount`（pay ≥1）、`created_at` |
| `marketing_order`（补充） | 03 paid 幂等与退款累计：`order_no`（唯一）、`idempotency_key`（唯一）、`user_id`、`pay_amount`（≥1）、`points_awarded/growth_awarded/points_reversed/growth_reversed/refunded_amount`（CHECK 不超过原值/实付）、`coupon_instance_id`、时间 |
| `marketing_refund`（补充） | 03 refund 幂等与退券结果：`refund_no`（唯一）、`idempotency_key`（唯一）、`order_no`、`user_id`、`amount`（≥1）、`growth_reversed/points_reversed/coupon_returned`、`created_at`；`idx_marketing_refund_order` |

触发器函数 `marketing_log_append_only()` 统一抛异常拒绝只追加表的改删截断。跨模块引用（user / product / category / micro_page / asset）全部为逻辑关联，不建跨模块外键。

### 16.2 接口清单

后台（09 真实会话 `Authorization: Bearer` + 权限码 `marketing:read` / `marketing:config` / `marketing:coupon` / `marketing:community`，超管旁路；无权限 403 `FORBIDDEN` 且写操作落 `operation_log` 失败日志 `module='marketing'`、`result=0`、`error_code='FORBIDDEN'`；写操作成功经 `SqlOperationLogGateway` 记录对象/前后值/操作人；分页默认 20，后台最大 100、C 端最大 50）：

| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| GET | `/admin/marketing/levels` | `marketing:read` | 等级列表（阈值升序）：名称、阈值、折扣率、折扣文案（如「9 折」「9.5 折」）、状态、`member_count` |
| POST | `/admin/marketing/levels` | `marketing:config` | 新增等级：`name`（≤20 唯一）、`threshold`（≥0 唯一）、`discount_rate`（0–10000 必填）、`status?`（默认 enabled）；重名 409 `LEVEL_NAME_DUPLICATE`，重复阈值 409 `LEVEL_THRESHOLD_DUPLICATE`；**新建后同事务入队存量等级重算**（G-07，见 §16.6） |
| PATCH | `/admin/marketing/levels/{id}` | `marketing:config` | 编辑等级（部分字段）；404 `LEVEL_NOT_FOUND`；同阈值 409 `LEVEL_THRESHOLD_DUPLICATE`（E-16）；折扣率 >10000 或 <0 → 400 字段级错误（E-17）；**阈值或启停状态实际变化时同事务触发存量等级重算**（G-07，见 §16.6） |
| GET | `/admin/marketing/growth-level-recalc` | `marketing:read` | 查询最近重算运行记录（查询参数 `limit?` 默认 20，1–100，按 `id DESC`）→ `{ items: [GrowthLevelRecalcRunView] }`：状态、变更字段、游标、成功/失败数、批次与耗时（见 §16.6.3） |
| GET | `/admin/marketing/growth-level-recalc/{id}` | `marketing:read` | 查询单条重算运行详情 `GrowthLevelRecalcRunView`；不存在 404 `GROWTH_RECALC_NOT_FOUND` |
| POST | `/admin/marketing/growth-level-recalc/{id}/retry` | `marketing:config` | 非 `succeeded` 重算运行重入执行（重置游标计数后异步后台分批重跑；已有其他活动运行则合并补跑；`succeeded` 幂等返回不重跑）；不存在 404 `GROWTH_RECALC_NOT_FOUND` |
| GET | `/admin/marketing/points/rule` | `marketing:read` | 积分返还比例：`{id, ratio, ratio_tenths, status, updated_by, updated_at}` |
| PUT/PATCH | `/admin/marketing/points/rule` | `marketing:config` | 保存比例 `{ratio}`：0–10 且最多 1 位小数（`0.5` → `ratio_tenths=5`，`1.0` → `10`），越界/多位小数 400 |
| GET | `/admin/marketing/exchange-goods` | `marketing:read` | 兑换商品列表：`keyword/type/status/page/page_size`（`keyword` 匹配兑换名/绑定商品名/SKU 编码），返回 `product_id/sku_id/product_name/spec_text/sku_code/sku_available_stock/legacy/exchangeable` 与关联券模板名 |
| POST | `/admin/marketing/exchange-goods` | `marketing:config` | 新增兑换商品：**实物（`type='goods'` 或省略）必须传 `sku_id`**（>0；`product_id` 可省略由 SKU 推导，传入则须一致）；**券类（`type='coupon'`）可不传 `sku_id`**（默认 `null`，券库存由券模板承载；显式传正整数 `sku_id` 则保持 SKU 绑定），但必传 `coupon_template_id`；`name` 省略或空白时券类默认取券模板名、实物默认「商品名 规格名」（≤60 字截断），也可自定义；`points`（≥1）、`stock?`（非负，非自管项仅写兼容列）、`status?`；校验见 §28 |
| PATCH | `/admin/marketing/exchange-goods/{id}` | `marketing:config` | 编辑名称/积分价/状态；存量未绑实物 `legacy` 可继续改自管 `stock`，未绑 SKU 券类无需 `sku_id` 即可编辑/启停（`stock` 仅写兼容列，展示库存仍取券模板余量），两者均可通过 `sku_id`（可同时核对 `product_id`）绑定到合法可售 SKU；已绑定行不可解绑成 NULL，单独传 `product_id` 不带 `sku_id` 报 400 `field=sku_id`；`type` 与券模板不可变；启用或改绑重复 SKU 409 `EXCHANGE_SKU_DUPLICATE`；404 `EXCHANGE_GOODS_NOT_FOUND` |
| GET | `/admin/marketing/exchange-goods/products` | `marketing:read` | 绑定商品检索（轻量、无需 `product:read`）：`keyword`（商品名/SPU/SKU 编码模糊，转义 `%_\\`）、`page/page_size`（默认 20，最大 100）；只返回 `status='on_sale'`、未软删且至少有一个可售 SKU 的商品，每项 `{product_id,name,spu_code,main_image_url}` + `total/page/page_size/has_more` |
| GET | `/admin/marketing/exchange-goods/products/{product_id}/skus` | `marketing:read` | 列出该已上架、未软删商品下 `sku.deleted_at IS NULL` 且 `inventory_balance(on_hand - locked) > 0` 的可售 SKU（按 `sku_id` 升序，最多 500 条）：`{items:[{sku_id,product_id,spec_text,sku_code,available_stock}], total}` |
| GET | `/admin/marketing/exchanges` | `marketing:read` | 兑换记录：`user_id/goods_id/status/from/to/page/page_size`，含用户号、昵称、`product_id/sku_id/legacy` 与券摘要 |
| GET | `/admin/marketing/coupons` | `marketing:read` | 券模板列表：`keyword/type/status/state/page/page_size`；每项含 `state`（active/upcoming/ended/disabled）、`issued_qty/remaining_qty`、`used_count/unused_count/expired_count` |
| POST | `/admin/marketing/coupons` | `marketing:coupon` | 创建券模板（`name/type/amount/threshold/valid_type/valid_from/valid_to/valid_days/total_qty/per_user_limit?/status?`）；门槛为 0 自动归为无门槛券；校验见 §16.3/16.4 |
| GET | `/admin/marketing/coupons/{id}` | `marketing:read` | 券模板详情（含统计）；404 `COUPON_TEMPLATE_NOT_FOUND` |
| PATCH | `/admin/marketing/coupons/{id}` | `marketing:coupon` | 编辑券模板；`total_qty` 不得小于 `issued_qty`（409 `TOTAL_QTY_BELOW_ISSUED`）；写前后值 |
| POST | `/admin/marketing/coupons/{id}/enable` | `marketing:coupon` | 上架/启用（已是启用幂等返回） |
| POST | `/admin/marketing/coupons/{id}/disable` | `marketing:coupon` | 停用（已是停用幂等返回）；停用后不可领取/发放/兑换，已领实例可用 |
| POST | `/admin/marketing/coupons/{id}/grant` | `marketing:coupon` | 定向发放 `{target:"users", user_ids:[...], remark?}`（≤10000 且全部存在）或 `{target:"all"}`（全部启用用户中未达限领者）；返回 `{template_id, granted, skipped, instance_ids}`；停用 409 `COUPON_OFF_SHELF`、过期 409 `COUPON_EXPIRED`、达限领 409 `COUPON_LIMIT_EXCEEDED`、量不足/无人可发 409 `COUPON_SOLD_OUT` |
| GET | `/admin/marketing/coupon-grants` | `marketing:read` | 发放与领取记录：`template_id/user_id/channel/from/to/page/page_size`，含渠道（claim/grant/exchange）、操作人、券状态与有效期 |
| GET | `/admin/marketing/ads` | `marketing:read` | 广告列表：`keyword/status/page/page_size` |
| POST | `/admin/marketing/ads` | `marketing:config` | 创建广告：`title`（≤60）、`asset_id`（05 素材存在未删，回填权威 URL 并登记引用）、`jump_type`（product/category/page）、`jump_target`、`start_at?/end_at?`、`priority?`（默认 0）、`status?`；跳转目标保存期仅校验格式 |
| PATCH | `/admin/marketing/ads/{id}` | `marketing:config` | 编辑广告（部分字段；省略 `start_at/end_at` 保留原值；更换素材同步 05 引用）；404 `AD_NOT_FOUND` |
| POST | `/admin/marketing/ads/{id}/enable` | `marketing:config` | 启用（幂等） |
| POST | `/admin/marketing/ads/{id}/disable` | `marketing:config` | 停用（幂等），立即不再展示 |
| GET | `/admin/marketing/community/items` | `marketing:read` | 审核列表（主题+评论合并）：`status/type(topic\|comment)/keyword/page/page_size`，返回 `summary{pending_count,today_approved,today_rejected,hit_pending_count}`、`hit_words`、`reject_reason` |
| GET | `/admin/marketing/community/topics/{id}` | `marketing:read` | 主题审核详情：主题 + 全部评论 + `audit_logs`（操作人/前后状态/理由） |
| GET | `/admin/marketing/community/comments/{id}` | `marketing:read` | 评论审核详情：评论 + 所属主题 + `audit_logs` |
| POST | `/admin/marketing/community/topics/{id}/approve` | `marketing:community` | 通过（仅 pending → approved）；返回审核项 |
| POST | `/admin/marketing/community/topics/{id}/reject` | `marketing:community` | 拒绝 `{reason}`（仅 pending → rejected，理由必填 1–200 字，缺失 400） |
| POST | `/admin/marketing/community/topics/{id}/hide` | `marketing:community` | 隐藏（仅 approved → hidden） |
| POST | `/admin/marketing/community/comments/{id}/approve` | `marketing:community` | 评论通过（仅 pending → approved） |
| POST | `/admin/marketing/community/comments/{id}/reject` | `marketing:community` | 评论拒绝 `{reason}`（理由必填） |
| POST | `/admin/marketing/community/comments/{id}/hide` | `marketing:community` | 评论隐藏（仅 approved → hidden） |

小程序 C 端（全部经 02 `MpUser` 令牌鉴权；无令牌/后台令牌/伪造 401）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/member/center` | 会员中心：当前等级（id/名称/阈值/折扣率/文案）、`growth_value`、`next_level`（含 `points_needed`）、`points_balance`（读 02 积分账户） |
| GET | `/api/member/growth-ledger` | 成长值流水（`page/page_size`，倒序）：`change_value/balance_after/source/order_no/level_before/level_after`，返回 `growth_value/level_name` |
| GET | `/api/points/goods` | 积分商城：仅 `status='enabled'` 兑换商品；`keyword/type/page/page_size`；返回 `product_id/sku_id/legacy` 等绑定字段；绑 SKU 项 `stock` 为 SKU 实时可售库存（`on_hand-locked`），`exchangeable` 还要求商品上架未删、SKU 未删且可售库存 >0；未绑 SKU 券类 `stock` 为券模板剩余可发量 `max(total_qty-issued_qty,0)`，`exchangeable` 还要求模板 `enabled`、fixed 有效期未过期且余量 >0；未绑 SKU 存量实物沿用自管 `stock` |
| POST | `/api/points/exchanges` | 提交兑换 `{goods_id, idempotency_key}`：同事务按库存源扣减（SKU 项扣 SKU 可售库存并写库存台账；未绑 SKU 券类原子占用券模板 `issued_qty` 并即时发券，不扣 SKU 库存也不写 `inventory_ledger`；未绑存量实物扣自管 `stock`）+ 扣 02 积分 + 写积分台账 + 落兑换单；返回 `{order, points_spent, points_balance}`（`order` 含 `product_id/sku_id/legacy`）；积分不足 409 `POINTS_INSUFFICIENT`、SKU 或存量实物库存不足 409 `EXCHANGE_STOCK_INSUFFICIENT`、券模板发放量占满 409 `COUPON_SOLD_OUT`、券达每人限领 409 `COUPON_LIMIT_EXCEEDED`、模板停用/过期 409 `COUPON_TEMPLATE_UNAVAILABLE`/`COUPON_EXPIRED`、兑换商品停用或绑定商品/SKU 下架 409 `EXCHANGE_GOODS_UNAVAILABLE`、不存在 404 `EXCHANGE_GOODS_NOT_FOUND`、同键不同人/不同 `goods_id` 409 `IDEMPOTENCY_CONFLICT` |
| GET | `/api/points/exchanges` | 我的兑换记录：`status/page/page_size`，含 `product_id/sku_id/legacy`、券摘要与有效期 |
| GET | `/api/points/exchanges/{exchange_no}` | 兑换单详情（含 `product_id/sku_id/legacy`；仅本人，他人/不存在 404 `EXCHANGE_NOT_FOUND`） |
| POST | `/api/points/exchanges/{exchange_no}/cancel` | 撤销入口：存在且属于本人统一 409 `EXCHANGE_FINAL`，积分/库存/流水不变（E-23）；不存在 404 |
| GET | `/api/coupons/center` | 领券中心：启用且未过期模板，含 `remaining_qty/sold_out/claimed_count/per_user_limit/limit_reached/claimable` |
| GET | `/api/coupons/mine` | 我的券：`status?=unused\|used\|expired\|voided` 筛选 + `counts{unused,used,expired,voided,total}`；查询前惰性过期（unused 且 `valid_to < now` → expired） |
| POST | `/api/coupons/{template_id}/claim` | 领取：每人限领 + 总量条件更新；停用 409 `COUPON_OFF_SHELF`、过期 409 `COUPON_EXPIRED`、达限领 409 `COUPON_LIMIT_EXCEEDED`、领完 409 `COUPON_SOLD_OUT`；不存在 404 `COUPON_TEMPLATE_NOT_FOUND` |
| GET | `/api/popup-ad` | 弹窗广告：当天（北京时间自然日）未展示过时按优先级取当前时段内首个跳转目标存活的启用广告并占用当天名额，返回 `{ad}`；已展示/无可用/全失效返回 `{ad:null}` |
| POST | `/api/popup-ad/{id}/close` | 关闭计次：按 `(user_id, 当天)` upsert 并保留首次 `closed_at`；返回 `{closed:true, ad_id}`；广告不存在 404 `AD_NOT_FOUND` |
| GET | `/api/community/topics` | 社区列表：已通过 + 本人待审/已拒绝（隐藏对所有人不可见）；`keyword/page/page_size`；仅返回已通过评论数 `comment_count` |
| POST | `/api/community/topics` | 发主题 `{title, content, asset_ids?}`：必填校验、图片 ≤9 且不重复、05 校验并回填 `images`、敏感词记录 `hit_words`；始终落 pending，返回待审主题 |
| GET | `/api/community/my/topics` | 我的主题（pending/approved/rejected，不含 hidden）；`page/page_size` |
| GET | `/api/community/topics/{id}` | 主题详情：待审/拒绝仅作者可见、隐藏对所有人 404 `TOPIC_NOT_FOUND`；仅已通过主题展示评论（已通过 + 本人待审/拒绝评论） |
| POST | `/api/community/topics/{id}/resubmit` | 被拒绝主题修改重提（仅作者，body 同发主题）：生成新 pending 主题（`resubmit_of` 指向旧 ID），旧记录与拒绝理由保留；非已拒绝 409 `TOPIC_NOT_REJECTED` |
| POST | `/api/community/topics/{id}/comments` | 发表评论 `{content}`（≤200）：仅已通过主题可评论（未通过 409 `TOPIC_NOT_APPROVED`、隐藏 404），落 pending 返回待审评论 |

内部契约（`x-service-token` 对应 `SERVICE_API_TOKEN`，`ServiceAuth`；后台/C 端令牌一律 401，未配置服务凭证 503）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| POST | `/internal/marketing/quote` | 入参 `{idempotency_key, order_no, user_id, items[{sku_id, product_id, product_name?, qty, unit_price_cents, item_amount_cents, exclude_member_discount?}], coupon_instance_id?, coupon_instance_ids?, address?}`；返回 `{item_amount, member_discount_amount, coupon_discount_amount, pay_amount, coupon_instance_id}`；校验 `item_amount_cents = unit_price_cents × qty`、商品金额 >0；幂等键 `quote:{order_no}` 或传入值，同一订单/幂等键重放返回首次报价，键与订单号不一致 409 `IDEMPOTENCY_CONFLICT`；多张不同券 409 `COUPON_STACK_FORBIDDEN`（details 保留首张）；用户不存在 404 `USER_NOT_FOUND`；券不存在/非本人 404 `COUPON_NOT_FOUND`；券已用 409 `COUPON_USED`、已过期 409 `COUPON_EXPIRED`（并惰性落库 expired）、已作废 409 `COUPON_VOIDED`、未到生效 409 `COUPON_NOT_STARTED`、未达门槛 409 `COUPON_THRESHOLD`（details 含 threshold/item_amount） |
| POST | `/internal/marketing/paid` | 入参 `{idempotency_key, order_no, user_id, pay_amount, distributor_id?}`；幂等键 `paid:{order_no}`，同一订单只生效一次：重复同负载返回原 `{points_awarded, idempotent:true}`，不同键/用户/实付 409 `IDEMPOTENCY_CONFLICT`；同事务完成：券核销（按该订单 quote 快照的券，条件更新 + `uk_coupon_use`）、成长值 `growth_for_pay_amount(pay_amount)`（按实付元向下取整，写 `growth:{order_no}` 流水并自动升降级）、返积分 `points_for_pay_amount(pay_amount, ratio_tenths)` 经 02 同事务入账（`point:{order_no}`，`biz_type=order_award`）；返回 `points_awarded` 写入 03 `orders.point_awarded` |
| POST | `/internal/marketing/refund` | 入参 `{idempotency_key, order_no, refund_no, after_sale_no?, user_id, amount, pay_amount, coupon_instance_id?}`；幂等键 `refund:{refund_no}`（`uk_marketing_refund_idem` + `pg_advisory_xact_lock`），重放返回首次结果 `idempotent:true`；累计退款超过实付 409 `REFUND_EXCEEDS_PAID`、订单无营销记录 404 `MARKETING_ORDER_NOT_FOUND`、归属不一致 409 `REFUND_ORDER_MISMATCH`；同事务完成：成长值按累计退款元向下取整扣回（`growth_refund:{refund_no}`，余额下限 0，重算等级允许降级）、积分按退款占实付比例扣回（`point_refund:{refund_no}`，经 02 扣至 0 为止，全额退款差额补足）、券退还未过期原券（未过期 → unused 且有效期不变；已过期 → 落库 expired 不退；仅对 `status='used'` 且 `used_order_no=order_no` 条件更新一次）；返回 `{refund_no, idempotent, growth_reversed, points_reversed, coupon_returned}` |

### 16.3 状态、幂等、并发与跨模块口径

- **券实例状态机**：领取/发放/兑换 → `unused`；`unused → used`（核销，绑定 `used_order_no/used_at`）；`unused → expired`（到期惰性落库：我的券/领券中心查询、quote 校验时 `valid_to < now` 触发，使用字段为空）；`used → unused`（退款退券，`used_order_no/used_at` 清空，`valid_to` 不变）；`used → expired`（退款时原券已过期：状态置 `expired` 且**保留** `used_order_no/used_at` 作为使用痕迹，不退券；`20261225210000` 放宽约束以支持，见 §16.4#5 与 D-10-01）；`voided` 枚举保留但本期无作废接口，遇 `voided` 核销返回 409 `COUPON_VOIDED`。有效状态展示口径 `effective_coupon_status`：`unused` 且 `valid_to < now` 视为 `expired`。
- **兑换单状态**：提交成功即 `completed`（`completed` 为终态，`failed` 枚举保留但本期不落库：库存、券发放量、限领、02 积分任一步失败整单回滚，不产生半成品，符合 MKT-BR-PTS-05 / Q-05）。
- **社区审核状态机**：发布/重提 → `pending`；`pending → approved`（通过，清空 `reject_reason`）；`pending → rejected`（拒绝，理由必填并写入 `reject_reason`）；`approved → hidden`（隐藏）；其余迁移返回 409 `COMMUNITY_STATUS_INVALID`（details 含 current_status/action）。被拒绝后重提生成新的 `pending` 主题（新 ID，`resubmit_of=旧 ID`），旧主题保持 `rejected` 且理由保留；`hidden` 不可见（列表、详情、评论均不可见/不可评论）。
- **等级与成长值**：`growth_account` 为权威账户（`user_id` 主键、`balance ≥ 0`、`level_id` 权威等级指针），变更时 `SELECT ... FOR UPDATE` 行锁 + 写 `growth_ledger`（`uk_growth_idem` 幂等）。正向按累计实付元增加、达到启用等级中不超过余额的最高阈值即升级；退款按累计退款元向下取整扣回（实际扣减以余额为限，`actual_delta` 落流水），重算等级允许降级；流水 `level_before/level_after` 记录名称。同步 02 用户等级快照：`"user".level_value = 等级按阈值升序序号 clamp(1,4)`（02 `user_level` 仅 1–4）、`"user".level_name = 等级名称截断 20 字符`；不修改 02 表结构。
- **广告频次**：按北京时间自然日（`shanghai_date`，UTC+8 00:00 切换）每人最多展示 1 次。`GET /api/popup-ad` 先查 `ad_display`，未占用则按 `priority DESC, id DESC` 遍历启用且在 `[start_at, end_at]` 内（可空视为不限）的广告，跳过跳转目标失效者，对首个有效广告执行 `INSERT INTO ad_display ... ON CONFLICT (user_id, display_date) DO NOTHING RETURNING ad_id` 占用当天名额；占用失败或均无有效广告返回 `{ad:null}`。`POST /api/popup-ad/{id}/close` 按 `(user_id, 当天)` upsert 并 `closed_at = COALESCE(existing.closed_at, now)`。即进入展示即占用名额，关闭后重进不再展示（MKT-BR-ADS-01）。
- **幂等键**：03 契约 `quote:{order_no}` / `paid:{order_no}` / `refund:{refund_no}`（03 传入，10 落 `marketing_quote` / `marketing_order` / `marketing_refund` 唯一约束，重放返回首次结果，键与单号/归属不一致 409 `IDEMPOTENCY_CONFLICT`）；成长值 `growth:{order_no}` / `growth_refund:{refund_no}`（`uk_growth_idem`）；02 积分 `point:{order_no}` / `point_refund:{refund_no}`（02 `point_ledger` 幂等键 + `biz_id=order_no/refund_no`，`biz_type=order_award/refund_reversal`）；兑换 `exchange:{exchange_no}`（`biz_type=exchange`）与请求幂等键 `idempotency_key`（`uk_exchange_idem`，重复请求返回原兑换单，跨用户 409）；券核销由 `coupon_instance` 条件更新 + `uk_coupon_use (used_order_no)` 保证一单一券 / 同券只核销一次；券发放/领取由 `coupon_claim_counter` 与 `coupon_template.issued_qty` 条件更新保证。
- **并发防超发/超领/超核销（全部数据库约束或条件更新，不靠应用层先查后写）**：
  - 券总量超发（E-20 并发）：`UPDATE coupon_template SET issued_qty = issued_qty + 1 WHERE id=$1 AND status='enabled' AND issued_qty < total_qty RETURNING issued_qty, total_qty`（批量发放为 `issued_qty + n <= total_qty`），失败 409 `COUPON_SOLD_OUT` 并回滚已占限领计数。
  - 同人并发领取：`coupon_claim_counter` 主键 `(template_id, user_id)` + `INSERT ... ON CONFLICT DO UPDATE SET claimed_qty = claimed_qty + 1 WHERE claimed_qty < per_user_limit RETURNING claimed_qty`，无返回即达限领（409 `COUPON_LIMIT_EXCEEDED`）；批量发放/兑换券同样经该条件更新。
  - 同券并发核销（E-21）：`UPDATE coupon_instance SET status='used', used_order_no=$order_no, used_at=$now WHERE id=$1 AND user_id=$2 AND status='unused' AND valid_from <= $now AND valid_to >= $now RETURNING id`，无返回时诊断原因（`COUPON_USED`/`COUPON_EXPIRED`/`COUPON_NOT_STARTED`/`COUPON_UNAVAILABLE`）并回滚整笔 paid；`uk_coupon_use` 部分唯一索引兜底一单一券。
  - 积分兑换库存：绑定 SKU 项在同一事务执行 `UPDATE inventory_balance SET on_hand = on_hand - 1, version = version + 1 WHERE sku_id=$1 AND on_hand - locked >= 1 RETURNING on_hand, locked` 并写 `inventory_ledger`（`biz_type='out'`、`doc_type='exchange'`、`doc_no=exchange_no`、幂等键 `exchange:{exchange_no}:{sku_id}`），与普通下单锁库存共用 `inventory_balance` 行锁与可售量条件，防跨场景超卖；未绑 SKU 券类不在此处扣库存，改由同一步券模板原子占用 `UPDATE coupon_template SET issued_qty = issued_qty + 1 ... WHERE issued_qty < total_qty` 承载（券模板 `issued_qty` 即占用口径，跨领券/发放/兑换共享）；仅存量未绑 `goods` legacy 实物沿用 `UPDATE exchange_goods SET stock = stock - 1 ... WHERE stock >= 1`。
  - 积分扣减（E-06/E-04）：02 `internal_point_change_on` 以账户行 `FOR UPDATE` + 条件更新保证余额不为负，同事务内失败整体回滚（库存、券发放量、限领计数一并回滚）；不足映射 409 `POINTS_INSUFFICIENT`。
  - paid 并发/重复：`INSERT INTO marketing_order ... ON CONFLICT DO NOTHING` 抢占 + 已存在分支 `FOR UPDATE` 校验一致性后幂等返回；`paid` 业务全在同一事务内，券核销/成长值/积分/回写 `marketing_order` 同时提交或回滚。
  - refund 并发/重放：对 `refund_no` 取 `pg_advisory_xact_lock(hashtext('marketing:refund:{refund_no}'))` 串行化 + `uk_marketing_refund_idem/no`；订单行 `FOR UPDATE` 后累计退款校验。
  - 兑换并发/重复：对幂等键取 `pg_advisory_xact_lock(hashtext('marketing:exchange:{idempotency_key}'))` + `uk_exchange_idem`；重放先查 `exchange_order`，同用户同 `goods_id` 返回原单与当前积分余额（不再扣库存/积分、不再受之后下架影响），跨用户或同键不同 `goods_id` 返回 409 `IDEMPOTENCY_CONFLICT`；固定锁顺序 `exchange_goods(FOR UPDATE) → sku/product(FOR SHARE) → inventory_balance → coupon_template(券类) → point_account(FOR UPDATE)`；事务内任何 `Err` 统一显式 `rollback`（含积分不足前已执行的 SKU 库存扣减与台账插入）。`exchange_no` 由独立序列 `exchange_no_seq` 生成（`EX + 北京时间 YYYYMMDD + 6 位`），序列间隙允许，不回滚复用。
  - 广告并发：`ad_display` 主键 `(user_id, display_date)` + `ON CONFLICT DO NOTHING`。
- **02 积分/余额边界**：不改 02 表结构，只在 `UserService` 新增同事务连接级方法 `internal_point_change_on(&mut PgConnection, ...)` 与 `internal_point_debit_up_to_on(...)`（退款扣回扣至 0 为止，返回 `InternalPartialDebitOutcome{idempotent, debited_cents, balance_after_cents, ledger_id}`），与 02 既有 `/internal/users/{user_id}/points/change` 共用同一套账户/流水幂等与条件更新逻辑；10 不触碰 02 余额账户，也不写 04 佣金表（04 按 03 折后实付自行计算，10 不参与，MKT-API-05）。
- **03 订单接线**：`order_service_with` 增加第 7 个参数 `marketing: Arc<dyn MarketingGateway>`；`marketing_gateway_with_service(service)` 按环境变量选择：`MARKETING_ADAPTER=http` → `HttpMarketingGateway`（e2e 桩兼容）；`mock` 且非生产 → `MockMarketingGateway`；缺省或 `internal` → `MarketingContractGateway`（进程内真实 10 `internal_quote/internal_paid/internal_refund`，幂等键与订单号/退款单号由 03 传入并保持一致）。`state.rs` 装配顺序：`marketing` → `decoration`（真实 `MarketingCouponGateway`）→ `order`（真实 10 网关）。
- **06 装修接线**：新增 `DecorationService::from_parts_with_coupons(pool, assets, coupons, operation_log, clock)`，`state.rs` 注入 `MarketingCouponGateway`（`active_coupon_ids` 只返回 10 `coupon_template.status='enabled'` 的引用模板；06 渲染时被引用模板均非启用态则优惠券区块整块隐藏，符合 DEC-E-15 降级）。
- **05 素材引用**：广告图片 `asset_reference (module='marketing', target_type='ad', field='image')`；社区主题图片 `(module='community', target_type='topic', field='images')`，通过 05 `SqlAssetGateway` 校验存在未删并回填权威 URL；创建/更新/重提时同步引用，主事务失败反向补偿；被 10 引用的素材 05 删除返回 409 `ASSET_IN_USE`。
- **后台鉴权与审计**：逐接口按 §16.2 权限码校验（09 §5.4 预置权限，不新增权限码）；无权限 403 `FORBIDDEN`，写接口拒绝时额外写 `operation_log`（`module='marketing', result=0, error_code='FORBIDDEN'`，含操作人/对象/动作）；成功写操作记录 `operation_log` 前后值（等级、积分规则、兑换商品、券模板/启停/发放、广告、社区审核）。C 端所有 `/api/*` 仅认 02 `MpUser` 令牌并逐对象校验归属（券/兑换单/主题仅本人）；内部接口仅认 `x-service-token`。

### 16.4 实现口径、歧义与取舍

1. **范围严格按文档，不扩展未写能力**：黑名单、按会员等级限制领取、限时活动独立玩法、券作废入口、券模板复制、敏感词后台配置、按等级定向发放、券叠加/转赠、积分抵现/过期/清零、点赞/关注/私信、广告曝光/点击统计均不实现；`coupon_instance.status` 保留 `voided` 枚举与筛选（文档 §6.1 提及「已作废不可用」）但无作废接口。文档「满减/折扣/限时活动」在本期由会员等级折扣、优惠券（满减/无门槛）、限时展示时段（券模板 fixed 起止、广告展示时段）覆盖，不新增独立营销活动表。
2. **`per_user_limit` 扩展**：文档字段清单未列每人限领，设计稿写「每人限领1张」，实现落 `coupon_template.per_user_limit`（默认 1，1–100）与 `coupon_claim_counter`，供领券/发放/兑换统一校验限领（E-20、同人并发领取依赖它）；不传时默认 1 与设计稿一致。
3. **券类型由门槛派生**：创建/编辑时 `threshold=0` 自动归 `no_threshold`，`>0` 归 `full_reduction`（与 CHECK `ck_coupon_threshold_matches_type` 一致）；若请求同时传 `type` 仍做合法性校验，最终以门槛归一，避免类型与门槛矛盾。
4. **有效期口径**：固定日期券 `valid_to` 过期（`< now`）即不可用/不可领/不可发放（409 `COUPON_EXPIRED`）；领取后 N 天券自领取/发放/兑换时刻起算 `valid_to = now + valid_days`（N 天，第 N 天结束前可用、第 N+1 天不可用，覆盖 N-08 第 7 天允许/第 8 天不可用）；固定日期券的 `valid_from > now` 时不可核销（409 `COUPON_NOT_STARTED`），领券中心仅展示未过期模板。
5. **退券口径（Q-04 / MKT-BR-CPN-06，含 D-10-01 修复）**：任意退款（非仅全额）在「原券未过期」时退回 `unused` 并清空 `used_order_no/used_at`、`valid_to` 不变；已过期则落库 `expired` 且不返还（`coupon_returned=false`），并**保留** `used_order_no/used_at` 作为核销→退款的审计痕迹——原约束要求非 used 清空使用字段导致该分支撞 `ck_coupon_instance_used` 使整笔退款（含成长值/积分扣回、`marketing_refund`）回滚 500，修复采用迁移 `20261225210000` 放宽约束（不改动核销/退券 SQL、不清空审计字段；回退迁移 `down` 会清理 expired 行使用字段再恢复旧约束，回退后核销痕迹以 `marketing_refund`/`marketing_order` 为准）。条件更新仅匹配 `status='used' AND used_order_no=order_no`，因此同一退款单号重放幂等返回首次结果（`coupon_returned` 取首次），新退款单号再次传入原券不会再退（`coupon_returned=false`），券只退回一次（E-13）；`marketing_refund.coupon_returned` 记录每次结果。审计链路：`coupon_instance`（status/used_order_no/used_at/valid_to）+ `marketing_order`（coupon_instance_id/refunded_amount/growth_reversed/points_reversed）+ `marketing_refund`（refund_no/amount/growth_reversed/points_reversed/coupon_returned）+ `growth_ledger`（`growth_refund:{refund_no}`）+ 02 `point_ledger`（`point_refund:{refund_no}`，biz_type=`refund_reversal`），任一步失败整事务回滚，重放由 `uk_marketing_refund_idem` + advisory lock 幂等。
6. **积分退款扣回（MKT-BR-PTS-03 / E-08）**：按累计退款占实付比例向下取整计算目标扣回（`refund_points_target`），全额退款时差额补足至原返还积分；实际扣回调用 02 `internal_point_debit_up_to_on`「扣至 0 为止」（用户已消费积分时不扣为负），`marketing_order.points_reversed` 累计实际扣回；`marketing_refund.points_reversed` 记本次实际扣回。
7. **成长值退款扣回与降级（Q-01 / N-15）**：按累计退款元向下取整且不超过原奖励成长值；`change_growth` 对余额下限夹取 0，实际变动写流水；等级按当前累计值在启用等级中重算（允许降级），流水记录 `level_before/level_after` 名称并同步 02 等级快照。
8. **等级阈值校验口径**：MKT-LV-03 写「阈值递增校验，同阈值不可重复」；实现强制阈值唯一（`uk_level_threshold` → 409 `LEVEL_THRESHOLD_DUPLICATE`）与名称唯一（409 `LEVEL_NAME_DUPLICATE`），不额外限制新增阈值的区间顺序（允许后台先建高等级再调整），等级按阈值升序动态取名次，不依赖 `id` 顺序；等级名称 ≤20 字符（受 02 `"user".level_name` 长度约束）；`member_count` = 持有该 `level_id` 的成长账户数 + 最低等级计入尚无成长账户的注册用户数（与 M1 默认普通会员口径一致）。
9. **`ratio` 与 `ratio_tenths`**：API 使用 `ratio` 浮点（0–10，最多 1 位小数，`1.0` = 每 1 元实付返 1 积分），落库为十分位整数 `ratio_tenths`；`points_for_pay_amount = pay_cents × ratio_tenths / 1000` 向下取整（实付 8000 分 × 1.0 = 80 分）；允许比例 0（不返积分）；`point_rule.updated_by` 记录 09 操作人 ID。
10. **quote 扩展与计算口径**：`InternalQuoteRequest` 在 03 既有字段之外新增 `coupon_instance_ids`（可选多张券，用于按 MKT-E-01 返回 409 `COUPON_STACK_FORBIDDEN` 并 details 保留首张）与 `address`（仅接收不参与计算）；03 现有 Http/Mock/Contract 网关按单券 `coupon_instance_id` 传参（界面与 03 流程本就不支持叠加），多张券路径由契约测试直接验证；`exclude_member_discount` 由 03 从 01 商品字段读取后传入（10 不跨模块直接读 01 表）；会员折扣 = `参与商品金额 × (10000 − 折扣率) / 10000` 向下取整并封顶 `item_amount − 1`（折扣率 0 也保证实付 ≥1 分）；门槛按商品原价（`item_amount`）判定，券在折后金额上扣减，实付最低 1 分、超出不找零（`compute_coupon_settlement`，N-13/E-22）；报价落 `marketing_quote` 保存快照，paid 按该订单 quote 的券核销。
11. **quote 会员等级读取**：按 10 自身 `growth_account.level_id` 读折扣率；无成长账户、当前等级停用时回退到最低启用等级，无启用等级则不打折（10000）；不直接依赖 02 `user_level`（仅 1–4 档且为快照）。
12. **积分兑换**：自 `20261228180000` 起，新建兑换商品必须绑定具体 `sku_id`（同时落 `product_id`），库存权威为 SKU 可售库存 `inventory_balance(on_hand - locked)`，不再自管 `exchange_goods.stock` 履约；迁移前已存在且未绑定 SKU 的行保持原行为（自管 `exchange_goods.stock` 扣减），API 以 `legacy=true` 标识且禁止新建同类（详见 §28）。兑换提交后不可撤销（`cancel` 接口校验归属后统一 409 `EXCHANGE_FINAL`，E-23）；任一步失败整单回滚不落 `failed` 单；幂等键必填 ≤64 字符，同用户同商品重复请求返回原兑换单与当前积分余额（不重复扣积分/库存），跨用户或同键改投其他 `goods_id` 返回 409 `IDEMPOTENCY_CONFLICT`；券类兑换仍需 `coupon_template_id` 存在启用未过期（否则 409 `COUPON_TEMPLATE_UNAVAILABLE`/`COUPON_EXPIRED`）并消耗模板发放量、计入每人限领，生成实例及 `coupon_grant (channel='exchange', operator='system')`（若显式以 `type=coupon` 新建并绑定 SKU，则 SKU 库存扣减与券模板发放规则叠加生效；存量券类 legacy 只走券模板与自管库存）；兑换单号 `EX + 北京时间 YYYYMMDD + 6 位`（独立序列）。
13. **券发放与记录**：`target='users'` 须提供 1–10000 个去重正整数用户且全部存在，任一用户达限领整批 409 `COUPON_LIMIT_EXCEEDED` 回滚；`target='all'` 对全部启用用户（`status=1`）中未达限领者发放，返回 `skipped`（已达限领数），无人可发 409 `COUPON_SOLD_OUT`；发放量不足整批回滚 409 `COUPON_SOLD_OUT`；`coupon_grant.operator` 记录管理员姓名（截断 64）或 `system`，`operator_id` 记录 09 操作人 ID；停用/启用幂等；停用不回收已发放实例；管理端仅提供模板 CRUD/启停/发放/发放记录与兑换记录列表（无模板复制、无兑换商品详情/删除）。
14. **广告口径**：创建/编辑只校验跳转格式（`product`/`category` 为正整数 ID，`page` 为 `home` 或正整数微页面 ID），不校验目标当前是否存在（允许先配广告后上架/发布），展示时逐条校验：商品 `status='on_sale' AND deleted_at IS NULL`、分类 `status=1 AND deleted_at IS NULL`、微页面 `status='published' AND deleted_at IS NULL`（`home` 取 `is_home` 已发布未删首页），失效跳过取下一优先级，全失效不展示（E-15）；时段 `start_at/end_at` 闭区间、可分别省略；PATCH 省略 `start_at/end_at` 保留原值（不支持显式清空，避免误清空投放时段）；图片仅接受 05 `asset_id`（URL 由 05 回填，1:1 为建议比例、大小/格式沿用 05 规则）；`ad_display` 以自然日主键占用名额，展示即计次、关闭保底 upsert，统一满足「每人每天最多 1 次、关闭后重进不弹」（N-09/E-14）。
15. **社区口径**：文档要求「敏感词过滤、命中转人工复核、不自动拒绝」但未提供词库与后台配置，本期内置最小词库 `["违禁词","最低价","加微信","刷单","假货","走私"]`（子串匹配，命中词写入 `hit_words` 并在后台审核列表/详情展示，不自动拒绝，Q-08）；不建敏感词表与后台维护。主题标题 ≤60、正文 ≤5000、图片 ≤9 张且 `asset_ids` 不重复；评论 ≤200 字；审核拒绝理由必填 1–200 字（E-09），通过清空理由，隐藏保留原理由并记 `audit_log`（含操作人与前后状态）；用户提交/重提的审核日志 `operator='user:{user_no}'`，管理员为脱敏姓名 + `operator_id`；重提仅作者且旧主题为 `rejected` 时允许，每次生成新 `pending` 行（`resubmit_of=旧 ID`，新 `submit` 语义记 `resubmit` 日志，from=rejected），旧记录与拒绝理由保留（N-16/E-19）；评论不支持重提；主题/评论无编辑、删除接口；审核列表默认按 `created_at DESC, id DESC` 合并主题与评论并返回汇总计数（`pending_count`、`today_approved`、`today_rejected` 按北京时间自然日、`hit_pending_count`）。
16. **错误码汇总**：400 字段级校验（`VALIDATION_ERROR`：名称/面额/门槛/有效期/库存/积分/比例/跳转格式/reason 缺失/评论与主题超长等）；401 未登录/令牌无效/服务凭证错误；403 `FORBIDDEN`；404 `LEVEL_NOT_FOUND`/`GROWTH_RECALC_NOT_FOUND`/`EXCHANGE_GOODS_NOT_FOUND`/`SKU_NOT_FOUND`/`EXCHANGE_NOT_FOUND`/`COUPON_TEMPLATE_NOT_FOUND`/`COUPON_NOT_FOUND`/`AD_NOT_FOUND`/`TOPIC_NOT_FOUND`/`COMMENT_NOT_FOUND`/`USER_NOT_FOUND`/`MARKETING_ORDER_NOT_FOUND`/`ASSET_NOT_FOUND`；409 `LEVEL_NAME_DUPLICATE`/`LEVEL_THRESHOLD_DUPLICATE`/`TOTAL_QTY_BELOW_ISSUED`/`COUPON_OFF_SHELF`/`COUPON_EXPIRED`/`COUPON_NOT_STARTED`/`COUPON_USED`/`COUPON_VOIDED`/`COUPON_UNAVAILABLE`/`COUPON_STACK_FORBIDDEN`/`COUPON_THRESHOLD`/`COUPON_SOLD_OUT`/`COUPON_LIMIT_EXCEEDED`/`COUPON_TEMPLATE_UNAVAILABLE`/`POINTS_INSUFFICIENT`/`EXCHANGE_STOCK_INSUFFICIENT`/`EXCHANGE_SKU_DUPLICATE`/`PRODUCT_NOT_ON_SALE`/`SKU_PRODUCT_MISMATCH`/`EXCHANGE_GOODS_UNAVAILABLE`/`EXCHANGE_FINAL`/`COMMUNITY_STATUS_INVALID`/`TOPIC_NOT_APPROVED`/`TOPIC_NOT_REJECTED`/`REFUND_EXCEEDS_PAID`/`REFUND_ORDER_MISMATCH`/`IDEMPOTENCY_CONFLICT`；503 `ASSET_SERVICE_ERROR`（05 不可用）与未配置 `SERVICE_API_TOKEN`；05 素材 409 `ASSET_DELETED`/404 `ASSET_NOT_FOUND` 透传。
17. **未覆盖/未联调**：10 前端页面（PC 后台与小程序 M1–M11）不在本次后端任务范围；07 统计由 §17 实现（07 前端页面不在本次后端任务范围）；广告曝光/点击、券转赠、积分过期/清零、社区举报/封禁不在本期；未与外部独立部署的 10 HTTP 服务及真实微信环境联调；集成测试使用可控时钟（`MutableClock`）固定北京时间 2026-12-19 10:00 验证有效期/自然日边界，生产使用系统时钟。

### 16.5 测试与自检结果

- 新增集成测试 `crates/api/tests/marketing_tests.rs` **12 项**（含 D-10-01 回归 1 项）：覆盖 §8 全部 **16 条正常断言（MKT-N-01..N-16）** 与 **23 条异常断言（MKT-E-01..E-23）**（共 39 条），并补充 03 → 10 真实网关全链路、02 积分同事务、05 素材引用、06 优惠券网关、权限与令牌隔离、迁移可逆与并发用例。断言 ID 与测试函数对应关系：
  - `mkt_n01_n11_n13_e01_e12_e22_quote_rules`：MKT-N-01、MKT-N-11、MKT-N-13、MKT-E-01、MKT-E-12、MKT-E-22（quote 计算、不参与折扣、门槛按原价、叠加禁止、券后最低 1 分）
  - `mkt_order_e2e_real_gateway_quote_paid_refund`：MKT-N-01、MKT-N-02、MKT-N-06、MKT-N-07、MKT-E-03（03 下单→支付回调→核销→售后全额退款→退券/扣回积分与成长值，走真实 `MarketingContractGateway`）
  - `mkt_levels_point_rule_member_center`：MKT-N-10、MKT-E-16、MKT-E-17（等级 CRUD、阈值重复、折扣率越界、积分规则、会员中心、升级流水与 09 操作日志/越权失败日志）
  - `mkt_paid_idempotency_e07_and_refund_e08_n15`：MKT-E-07、MKT-E-08、MKT-N-15、MKT-E-13（paid 幂等、退款累计扣回与差额补足、扣至 0、降级流水、退券幂等不重复退回）
  - `mkt_exchange_n03_n04_n14_e04_e23`：MKT-N-03、MKT-N-04、MKT-N-14、MKT-E-04、MKT-E-23、MKT-E-06（迁移前存量 legacy 夹具的券即时发放与自管库存兑换、扣至 0、积分不足不建单、撤销 409 `EXCHANGE_FINAL`、幂等重放，并断言未绑定 `POST` 返回 400 `sku_id`）
  - `mkt_exchange_concurrency_e05_e06`：MKT-E-05、MKT-E-06（存量 legacy 自管库存 1 两人并发、积分 300 并发两次兑换；绑定 SKU 并发与重放见 §28）
  - `mkt_coupon_admin_claim_expire_n08_e02_e11_e20`：MKT-N-08、MKT-E-02、MKT-E-11、MKT-E-20（模板 CRUD/启停、领券中心/我的券分栏、7 天有效期边界、过期券、发放量领完、无 `marketing:coupon` 发券 403 与失败日志）
  - `mkt_coupon_concurrency_overissue_same_user_and_e21`：MKT-E-20（总量 1 两人并发不超发）、同人并发领取不超限、MKT-E-21（同一张券两订单并发核销仅一单成功、失败单无营销记录/成长值/积分）
  - `mkt_ads_n09_e14_e15_assets_and_windows`：MKT-N-09、MKT-E-14、MKT-E-15、N-09（优先级、关闭后当天不再展示、失效跳转跳过、时段/启停、05 引用与禁删）
  - `mkt_community_n05_n12_n16_e09_e10_e18_e19`：MKT-N-05、MKT-N-12、MKT-N-16、MKT-E-09、MKT-E-10、MKT-E-18、MKT-E-19（审核通过/拒绝理由/隐藏、待审仅作者可见、评论先审后发、敏感词转人工、重提新记录、素材引用、只追加审核日志）
  - `mkt_decoration_gateway_auth_and_migration_reversible`：06 优惠券网关启用态过滤、内部/后台/C 端鉴权守卫、10 与积分 SKU 绑定及 G-07 重算迁移逆序回退/正序恢复（`20261229100000.down → 20261228180000.down → 20261225210000.down → 20261225200000.down → 20261225200000.up → 20261225210000.up → 20261228180000.up → 20261229100000.up`）可逆与种子/自增恢复
  - `mkt_refund_expired_coupon_d10_01`（D-10-01 回归）：券已核销、退款时已过期 → 退款 **200**（不 500）、`coupon_returned=false`、券落库 `expired` 且保留 `used_order_no/used_at/valid_to` 审计痕迹、积分 40 与成长值 40 正常扣回（流水幂等键 `growth_refund:{refund_no}` / `point_refund:{refund_no}`）、`marketing_refund` 与 `marketing_order` 扣回落库、同一退款单号重放 `idempotent=true` 且不新增流水/退款记录
- 新增 domain 单元测试 6 项（`shop-domain::marketing`）：`member_and_coupon_math`、`points_growth_and_refund_math`、`ratio_and_discount_label`、`sensitive_words_and_jump_validation`、`coupon_state_and_validation`、`shanghai_day_boundaries`。
- 自检命令（2026-12-25，本地 PostgreSQL 17.12，`127.0.0.1:55440`）：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`MIGRATION_DATABASE_URL=... cargo run --bin migrate`、`cargo test --workspace` 全部通过：全量 **425 项**（既有 407 项零回退 + 新增 10 集成 12 项 + domain 单元 6 项）；10 迁移（含 `20261225210000`）独立库 up → down → up 与集成测试内 down → up 均通过；`20261225210000` 另在独立库验证：写入 `expired` + 使用字段成功 → down 清理使用字段为 NULL 并恢复旧约束 → 再 up 成功。
- e2e（2026-12-25，本地隔离 PostgreSQL 17.12 + 全新库迁移（含 `20261225210000`）+ 迁移/应用账号分离 + 种子超管 `13800000001` + `seed-demo` + 05 素材夹具；`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`COMMISSION_ADAPTER=mock`、`DISTRIBUTION_WECHAT_ADAPTER=mock`、`MARKETING_ADAPTER=internal`（缺省，进程内真实 10 网关）、本地 OSS/RESP 替身；后端二进制由本次 `main` + 10 实现 + D-10-01 修复构建）：`npm run test:e2e` **151 项**全部通过（`passed=151, failed=0`；既有 129 项零回退，其余为当前 main 合入 10 前端后的端到端用例，含后台建券 → C 端领券 → 确认订单选券 → 真实 10 quote 抵扣/核销/支付返积分）。**模拟与真机区分**：e2e 为浏览器实渲染（1440 后台）与 375 WXML/WXSS 浏览器模拟预览，非微信开发者工具/真机；03 券链路现由真实 10 进程内网关覆盖（原 `MARKETING_ADAPTER=http` 10 模拟桩保留兼容，模拟桩只识别假券 ID，不用于真实券用例），**未与外部独立部署的 10 HTTP 服务及真实微信环境联调**。

### 16.6 成长值规则与重算（G-01..G-09 核对与 G-07 实施）

> 口径来源：负责人确认会员成长值规则 G-01..G-09 全按 `docs/product/product-10-requirements.md` §13（A 方案）执行。本轮**仅对 G-07 改代码**，G-01..G-06、G-08、G-09 只核对现状不改行为；核对结论见 §16.6.4。实现代码：`crates/domain/src/marketing.rs`、`crates/infra/src/marketing/{recalc,levels,contract,model}.rs`、`crates/api/src/marketing/admin.rs`、`crates/api/src/routes.rs`、`crates/api/src/bin/shop-api.rs`；迁移 `migrations/20261229100000_growth_level_recalc.{up,down}.sql`；测试 `crates/api/tests/growth_recalc_tests.rs`。

#### 16.6.1 G-07 方案选型与理由（不长时间阻塞请求）

在备选「同步短事务 + 后台任务」与「直接后台任务 + 运行状态」之间，采用**显式短事务入队 + 持久化运行状态的后台任务（即「同步短事务 + 后台任务」的持久化运行单形态，同时提供运行状态接口）**：

- **同步短事务内做什么（毫秒级返回，不扫描用户表）**：在保存等级配置的同一个数据库事务内，先取入队 advisory 锁，再写入 `member_level`、合并/插入一条 `status='pending'` 的 `growth_level_recalc_run` 运行单、写入 `operation_log` 触发审计（`level.recalc_trigger`），四者**要么一起提交要么一起回滚**。不在请求事务内做全量 `growth_account` 扫描，也不执行 `COUNT(*)` 全表统计。
- **后台任务做什么**：请求事务提交返回后，`tokio::spawn` 立即拉起后台 worker，按 `growth_account` 主键游标分批（默认每批 500 账户，批间 2ms 让出）逐批短事务更新 `level_id` 并提交进度游标；所有用户都能通过 `GET /admin/marketing/growth-level-recalc[/{id}]` 查询实时进度与终态。
- **为什么不选「纯直接后台任务（请求内不落运行单、只投递消息）」**：若只在请求后内存发消息、由后台再建运行记录，进程在提交后崩溃会丢投递，出现「阈值已保存但漏重算」；多实例下也难做原子去重。把运行单与等级配置放在**同一事务**落库，彻底消除「配置已改但无重算任务」窗口，且天然可跨进程重入。
- **为什么不选「请求内同步全量重算再返回」**：用户量大时会长时间占用 HTTP 请求与连接、长持账户行锁拖慢支付/退款入账并触发网关超时，违背 G-07「用户量大时不要长时间阻塞请求」。

#### 16.6.2 触发条件、重算范围与并发互斥

- **触发条件**：
  - `POST /admin/marketing/levels`（新建等级，新阈值进入等级体系）总是触发一次重算，`trigger_action='level.create'`，`changed_fields=["threshold","status"]`。
  - `PATCH /admin/marketing/levels/{id}` 仅当 **`threshold` 或 `status` 实际发生变化**时触发，`trigger_action='level.update'`，`changed_fields` 只记本次实际变化的字段（`"threshold"` 和/或 `"status"`）。仅改 `name`/`discount_rate` 或重复保存相同阈值/状态不触发（折扣率由 `quote` 实时按 `level_id` 读取 `member_level.discount_rate` 立即生效，会员中心名称按 `level_id` 实时读 `member_level.name`）。
- **重算范围**：`growth_account` 中的全部存量成长账户行（成长值权威账户）。尚无 `growth_account` 行的用户没有成长账户记录、成长值视为 0，会员中心与 `change_growth` 本就按基础等级回退处理，重算不为其批量插入空账户（避免无意义膨胀）。
- **等级判定一致性**：重算与支付入账/退款回退的 `change_growth` 调用同一个 `pick_level_or_base`（`contract.rs:61`：启用等级中 `threshold <= balance` 的最高 `(threshold, id)`，无匹配回退最低启用等级，全等级停用时兜底最低 `(threshold, id)`）。`level_id` 变化时同步 02 `"user".level_value`（沿用 `level_rank` 1–4 夹取，与 `change_growth` 完全一致）与 `level_name` 快照。
- **同一时刻只允许一个重算任务（双层硬保证）**：
  1. **运行单唯一**：数据库部分唯一索引 `uk_growth_level_recalc_active ON growth_level_recalc_run ((1)) WHERE status IN ('pending','running')` 强制全库（或测试隔离 schema）任何时刻最多一行 `pending`/`running`。
  2. **执行 worker 互斥**：worker 在一根专用池连接上对整个运行周期持有会话级 `pg_try_advisory_lock`（key 为 `hashtextextended('marketing:growth_level_recalc:worker:' || current_schema(), 0)`，按 schema 隔离使测试多 schema 并行互不干扰）。未抢到锁立即关闭连接退出，**不占池连接等锁**；结束或出错路径显式 `pg_advisory_unlock` 后 `close()` 物理连接，确保会话锁归还 PG 不泄漏进连接池。
  3. **并发保存合并不丢配置**：保存事务先取 `pg_advisory_xact_lock`（`marketing:growth_level_recalc:enqueue:` + `current_schema()` 64 位哈希）→ 锁 `member_level` 行 `FOR UPDATE` → 锁活动运行行 `FOR UPDATE` 合并 `changed_fields`（去重并集）并更新 `member_level`；若活动运行已 `running` 则置 `rerun_requested=TRUE`。worker 每趟扫完后在同一运行行 `FOR UPDATE` 锁内原子检查 `rerun_requested`：为真则清标记并从游标 0 重跑一趟（`pass_count+1`）；为假则转 `succeeded`。若配置提交时运行恰已转 `succeeded`，`SELECT ... WHERE status IN ('pending','running') FOR UPDATE` 在 READ COMMITTED 下重评估跳过已终态行而新建 `pending` 运行单并再拉起 worker——**最后一次提交的阈值/启停必然被重算覆盖**。
- **与支付成功入账、退款回退不互相踩（锁顺序与账务隔离）**：
  - 重算单批事务顺序：`SELECT member_level`（普通读无行锁）→ `SELECT ... FROM growth_account WHERE user_id > $cursor ORDER BY user_id ASC LIMIT $batch FOR UPDATE`（按 `user_id` 升序锁账户行）→ 仅对等级变化用户 `UPDATE growth_account ... AND level_id <> $new` 后 `UPDATE "user" ... WHERE id=$1 AND (level_value<>$2 OR level_name<>$3)` → `UPDATE growth_level_recalc_run` 写游标/计数 → `COMMIT`。
  - `change_growth` 顺序为普通读 `member_level` → `growth_account` 行锁（`FOR UPDATE`）→ `"user"` 行锁 → 追加 `growth_ledger`；`internal_paid`/`internal_refund` 另先持订单/退款幂等锁或 `marketing_order` 行锁，**重算永远不获取**这些订单/退款锁，也不锁 `member_level` 行。重算批锁（`growth_account` 升序 → `"user"` 升序）与单账户 `change_growth`（单个 `growth_account` → 单个 `"user"`）无锁顺序倒置，**不构成死锁环**；配置保存只持 `member_level` 行锁与运行单行锁，不碰 `growth_account` 行锁，也不与重算/入账成环。
  - 账务不变量：重算**只写 `level_id` 与快照，绝不修改 `balance`、绝不写 `growth_ledger`、绝不触碰 `uk_growth_idem` 与积分账户**。支付/退款在 `FOR UPDATE` 等待后读取的是最新已提交 `balance` 并自行加减，因此成长值增减绝不丢失（余额守恒 `balance = SUM(growth_ledger.change_value)`）；支付在重算过程中按当时配置写入的 `level_id`，由当前/补跑趟统一收敛到最终阈值配置。
- **幂等与「不重复扣、不重复写」**：重算不动余额（无扣减概念）；仅当 `level_id` 实际不同才更新该行（`version` 只在真实改等级时 +1），快照也仅在值不同时更新；已正确的账户重复跑多少遍都不会新增写、`version` 不空增、`growth_ledger` 不增行。每批的用户更新与游标（`last_user_id`、`processed_count`、`changed_count`、`unchanged_count`、`batch_count`）在**同一事务**提交或回滚，崩溃不会留下「游标已推进但账户未改」或反向的不一致。对 `succeeded` 运行调用 `retry` 直接幂等返回原成功结果，不重新执行。
- **失败可重入与中断恢复**：
  - 批内对瞬时错误（SQLSTATE `40001`/`40P01`/`53300` 或池获取超时）最多尝试 3 次（40ms、80ms 退避）；非瞬时错误（如数据/约束错误）快速失败。
  - 彻底失败时落 `status='failed'`：游标保留在最后一个已成功提交的批次末行（已成功账户不回滚），`failed_count = GREATEST(0, total_count - processed_count)`（未成功处理账户数），`last_error` 记 `sqlstate` 与主错误信息截断 200 字（不记用户明细），`finished_at` 落库，并与 `result=0` 完成审计同事务提交。
  - `POST /admin/marketing/growth-level-recalc/{id}/retry`（`marketing:config`）将非 `succeeded` 运行重置游标/计数后从 0 全量重跑（`retry_count+1`），若此时已有另一个活动运行则合并到该活动运行并置 `rerun_requested=TRUE`，保持单活动任务。
  - **进程崩溃/重启恢复**：进程死亡时 PG 会话自动释放 worker advisory 锁。`shop-api` 启动后每 30 秒执行一次非阻塞恢复任务 `drive_growth_level_recalc()`（`shop-api.rs`，仅尝试 `pg_try_advisory_lock`，不阻塞服务启动）：若存在未完成 `pending/running` 运行则接管；其中 `running` 且已有已提交批次游标且未要求补跑时，**从已提交游标断点续跑**，无需从头重扫。
  - 边界：重算运行期间若新增了 `growth_account` 行，`total_count` 为趟开始时快照，游标会一并扫过新行（新行本已由 `change_growth` 按最新等级写入，重算检查幂等无副作用）；`processed_count` 始终等于 `changed_count + unchanged_count`。

#### 16.6.3 可观测点与审计（只记字段名与数量，不记用户明细）

- **运行记录查询（实时状态 + 历史）**：
  - `GET /admin/marketing/growth-level-recalc?limit=`（`marketing:read`）与 `GET /admin/marketing/growth-level-recalc/{id}`（`marketing:read`）返回 `GrowthLevelRecalcRunView`：`id`、`status`、`trigger_level_id`、`trigger_action`、`changed_fields`、`requested_by`、`batch_size`、`last_user_id`（游标水位，非用户画像）、`total_count`/`processed_count`/`changed_count`/`unchanged_count`/`failed_count`、`batch_count`/`pass_count`/`retry_count`、`duration_ms`、`last_error`、四个时间戳。`processed_count / total_count` 可用于前端/运维进度展示。
  - `duration_ms` 用 `std::time::Instant` 实测每趟耗时并在每批提交后刷新（不受业务测试固定时钟影响），`started_at`/`finished_at` 使用数据库 `now()` 真实时钟；`updated_at` 每次进度推进刷新，可用于观测运行存活心跳。
- **日志（tracing）**：运行完成输出 `tracing::info!`（`run_id`、`processed_count`、`changed_count`、`batch_count`、`pass_count`、`duration_ms`）；运行失败输出 `tracing::error!`（`run_id`、`failed_count`、`duration_ms`、脱敏 `error` 摘要）；后台任务退出异常由 spawn 包装层 `tracing::warn!` 记录。
- **审计（写入 append-only 保护的 `operation_log`，`module='marketing'`）**：
  - `level.recalc_trigger`（**与等级保存同事务**，`result=1`）：记录谁（`actor_id`/`actor_name`/`actor_role`）、什么时候（`created_at` 数据库时间）、请求元数据（`request_id`/`ip`/`user_agent`）；`before_json`/`after_json` **只包含本次变化的字段名和前后值**（如 `threshold: 500 → 800` 或 `status: enabled → disabled`）以及 `changed_fields`、`changed_field_count`、`run_id`、`run_status`、`coalesced`。`object_id` 为重算运行 ID，`object_label` 为 `level:{member_level_id}`——**不含任何 `user_id`/`user_ids`/昵称/手机号等用户明细**。
  - `level.recalc_finish`（**与运行终态 `succeeded`/`failed` 更新同事务**，绝无「状态已终态但审计缺失」窗口）：`actor_id` 等记录触发该运行的操作人，`after_json` 记 `run_id`、`trigger_level_id`、`trigger_action`、`status`、`changed_fields`、`changed_field_count` 以及成功/失败/处理数量（`total_count`、`processed_count`、`changed_count`、`unchanged_count`、`failed_count`、`batch_count`、`pass_count`、`retry_count`）和 `duration_ms`；成功 `result=1`，失败 `result=0` 且 `error_code='GROWTH_RECALC_FAILED'`。
  - `level.recalc_retry`（与重入重置同事务，`result=1`）：记录重入操作人、`before_json.status` 原状态、`after_json` 中 `changed_fields`/`status`/`retry_count`。

#### 16.6.4 九条成长值规则核对结论（G-01..G-09）

核对基准：负责人确认全按 A 方案（`docs/product/product-10-requirements.md` §13）。本轮 G-07 已实现；其余八条逐条核对代码，**全部符合，未改行为**：

| 规则 | A 方案确认口径 | 代码位置 | 判断 | 核对说明 |
| --- | --- | --- | --- | --- |
| **G-01** | 按 `pay_amount` 含运费 | `crates/infra/src/marketing/contract.rs:653`；`crates/infra/src/order/payment.rs:1096`；`crates/infra/src/order/service.rs:847-859`；`crates/domain/src/marketing.rs:222-224` | **符合** | `internal_paid` 唯一基数为 `req.pay_amount`（`growth_for_pay_amount(req.pay_amount)`）；03 支付副作用传 `order.pay_amount`（订单实付含运费列 `shipping_fee`，当前全场包邮运费恒 0，`pay_amount` 存含运费实付）；`/100` 向下取整。非商品标价、非扣运费前自定义基数 |
| **G-02** | 按券后折后实付 | `crates/infra/src/marketing/contract.rs:321-331`；`crates/infra/src/order/service.rs:1444-1449`；`crates/infra/src/order/payment.rs:1096`；`crates/infra/src/marketing/contract.rs:653` | **符合** | `internal_quote_on` 先减会员折扣（`item_amount - member_discount_amount`）再结算优惠券得到 `pay_amount`（最低 1 分）；03 `validate_quote_result` 校验 `quote.pay_amount == item_amount - (member_discount + coupon_discount)`；订单支付入账用 `order.pay_amount` 计算成长值（券后折后实付），非原价或券前折前 |
| **G-03** | 退款回退并允许降级 | `crates/infra/src/marketing/contract.rs:839-852`；`contract.rs:119-149,161-174`；`contract.rs:34-45`；`contract.rs:61-67` | **符合** | 退款调 `change_growth(-growth_delta, GROWTH_SOURCE_REFUND, ...)`；`change_growth` 按扣后 `balance` 用 `pick_level_or_base` 重算等级，不限制升降方向（`new_level.id != account.level_id` 即更新，含降级），同步 02 `"user"` 等级快照；只在启用等级中选取（`pick_level` 过滤 `enabled`），流水记 `level_before`/`level_after` 名称 |
| **G-04** | 部分退款按累计退款元向下取整减已扣 | `crates/infra/src/marketing/contract.rs:828-840`；`crates/domain/src/marketing.rs:246-249` | **符合** | `new_refunded` 为累计退款分，`refund_growth_target` 按 `new_refunded / 100`（整数除法即向下取整到元）且不超过 `growth_awarded`；本次应扣 `growth_delta = (growth_target - order.growth_reversed).clamp(0, growth_awarded)`（减已记累计 `growth_reversed` 应扣值），多次部分退款合计精确、不重复多扣 |
| **G-05** | 固定 1 元 1 点无倍率配置 | `crates/domain/src/marketing.rs:222-224`；`crates/infra/src/marketing/contract.rs:653`；`migrations/20261225200000_create_marketing_module.up.sql:10-21,63-72` | **符合** | `growth_for_pay_amount` 硬编码 `(pay_amount.max(0) / 100)`（100 分 = 1 点），无倍率参数；`member_level` 无成长倍率列，`point_rule.ratio_tenths` 仅用于积分返还（`points_for_pay_amount`），不影响成长值 |
| **G-06** | 等级不设数量上限、不可删、可停用 | `crates/infra/src/marketing/levels.rs:80-140`；`crates/api/src/routes.rs:554-561`；`crates/domain/src/marketing.rs:352-361`；`migrations/20261225200000_create_marketing_module.up.sql:10-21,30`；`contract.rs:81-88` | **符合** | 创建无 COUNT 上限校验、表无数量约束；路由只有 `GET`/`POST /admin/marketing/levels` 与 `PATCH /admin/marketing/levels/{id}`，**无 `DELETE`**，`growth_account.level_id` 还有 `ON DELETE RESTRICT` 兜底；`status` 支持 `enabled`/`disabled` 切换。**已知既有边界（文档 G-06 已注明，非本轮改动项）**：`"user".level_value` 因 02 `user_level` 仅 1–4 档由 `level_rank` 夹取到 1–4，权威等级指针是 `growth_account.level_id`、名称快照为 `level_name` |
| **G-07** | 修改阈值或启停保存即重算存量等级（原缺陷：改阈值不重算） | `crates/infra/src/marketing/levels.rs:80-270`；`crates/infra/src/marketing/recalc.rs:102,217,603,682-800`；`crates/api/src/routes.rs:562-573`；`migrations/20261229100000_growth_level_recalc.up.sql` | **已实现（原不符合已修复）** | 原 `admin_update_level` 仅更新 `member_level` 不重算，导致 `growth_account.level_id` 与阈值/启停不一致。现新建等级或阈值/启停变更在请求同一短事务内落配置、入队重算单和审计，后台按成长值主键游标分批重算，幂等可重入、单任务互斥、与支付/退款并发互不踩踏 |
| **G-08** | 流水记实际扣减、`growth_reversed` 记应扣值 | `crates/infra/src/marketing/contract.rs:127-131,161-174`；`contract.rs:840`；`contract.rs:911-920,927-929` | **符合** | `growth_ledger.change_value` 绑 `actual_delta`（余额下限夹 0 后的实际变动，`actual_delta == 0` 不写流水）；`growth_delta`（按累计退款目标减已记应扣计算、不按当前余额夹取）写入 `marketing_refund.growth_reversed` 并累加进 `marketing_order.growth_reversed`。与文档示例一致：累计 50、应扣 80 时余额扣至 0（流水实际 −50），退款记录 `growth_reversed` 记 80 |
| **G-09** | 不做后台流水查询与人工调整 | `crates/api/src/routes.rs:553-573,672`；`crates/api/src/marketing/mp.rs:20-31`；`crates/infra/src/marketing/levels.rs:430-465`；`contract.rs:655-664,839-852` | **符合** | 后台 `/admin/marketing/*` 无成长值流水查询接口、无人工调整接口（`/admin/marketing/points/rule` 是积分返还比例非成长值）；仅 C 端 `GET /api/member/growth-ledger` 由 `MpUser` 会话鉴权后按 `user.user_id` 查本人（`WHERE user_id = $1`）。`change_growth` 全仓仅被 `internal_paid`（`source='order'`）与 `internal_refund`（`source='refund'`）调用，无 `'manual'` 调用方；G-07 重算也不写流水 |

#### 16.6.5 迁移、回滚与运维配置

- **迁移文件**：`migrations/20261229100000_growth_level_recalc.up.sql` / `.down.sql`（成对可逆迁移，版本号大于既有最大迁移 `20261228180000`）。
  - `up.sql`：纯新增 `growth_level_recalc_run` 表（含主键索引）+ 2 个显式索引（部分唯一索引 `uk_growth_level_recalc_active` + 普通索引 `idx_growth_level_recalc_created_id`）。**不修改 `member_level`/`growth_account`/`growth_ledger`/`"user"` 任何既有列或约束**，仅在建新表时短暂取锁，不阻塞交易热表读写；无需回填存量数据。执行入口沿用 `MIGRATION_DATABASE_URL=... cargo run --bin migrate`（迁移账号执行，与应用运行账号隔离；运行账号需具备新表 `SELECT/INSERT/UPDATE` DML 权限，与既有营销表一致）。
  - `down.sql`：`DROP TABLE IF EXISTS growth_level_recalc_run;`（表与索引一并删除，不影响其他表与 `operation_log` 审计记录）。
- **回滚顺序与影响**：
  1. **先回滚应用代码到不含 G-07 的版本**（停止新重算触发与后台 worker，避免旧代码不查此表而新 worker 仍写表）。若尚有在跑的 worker，可在回滚前调 `GET /admin/marketing/growth-level-recalc` 确认无 `pending/running`，或停服后等连接断开（worker advisory 锁随会话断开释放）。
  2. 再执行 `20261229100000_growth_level_recalc.down.sql`。
  3. **数据影响**：仅丢失重算任务的运行进度/历史记录（`operation_log` 中的触发/完成/重入审计仍保留可追溯）；`member_level` 已保存的新阈值/启停以及已重算到 `growth_account`/`"user"` 的等级结果**不会自动回滚**（等级回退涉及业务口径，如确需回退阈值由运营在旧版后台再改回阈值或人工评估，不在自动 `down.sql` 中做隐式用户数据改写）。生产回滚前须备份并单独审批。
  - 若回滚后需重新执行 `up.sql`，本迁移幂等使用 `IF NOT EXISTS`，且集成测试与 `mkt_decoration_gateway_auth_and_migration_reversible` 均已验证 `up → down → up` 及全模块逆序回退/正序恢复。
- **运维配置**：环境变量 `GROWTH_LEVEL_RECALC_BATCH_SIZE`（可选整数，默认 `500`，合法区间 `1..=10000`）控制新建运行单的批大小；每批行大小落在运行单 `batch_size` 列持久化，重启/重入按该值执行。`GROWTH_RECALC_NOT_FOUND`（404）：查询或重入不存在的运行 ID 返回。外部告警可基于 `operation_log` 中 `action='level.recalc_finish' AND result=0` 或应用 `tracing::error!` 日志中的 `growth level recalc run failed` 配置告警。

#### 16.6.6 测试覆盖与实测记录

- 新增集成测试 `crates/api/tests/growth_recalc_tests.rs` **6 项**（均跑在隔离 PostgreSQL 17.12 schema 上，使用真实迁移、真实 HTTP 路由、真实 `change_growth`/`internal_paid`/`internal_refund` 和真实 03 `OrderService` + `MarketingContractGateway`）：
  - `g07_threshold_and_status_change_e2e_recalc`：阈值变更端到端（03 真实下单银卡 9.5 折 → 调阈值 → 重算降级 → 会员中心/新订单折扣即时变为无会员折扣）、启停停用/恢复重算、余额与 `growth_ledger` 条数不变、支付回调后成长值入账正确且按最终阈值不互踩。
  - `g07_audit_fields_counts_and_endpoint_auth`：401/403 权限隔离（读/配置权限分离）、`retry` 不存在运行 404、新建等级触发 `level.create` 重算、`level.recalc_trigger`/`level.recalc_finish` 审计记录操作人/时间/字段名/`changed_field_count`/各项数量与耗时、递归断言审计 JSON 不含任何用户明细键。
  - `g07_batch_progress_cursor_and_idempotent_no_rewrite`：小批次 `batch_size=7` 下用行锁暂停第 2 批，验证第 1 批已提交进度（`processed_count=7`、`last_user_id` 游标、`batch_count=1`、`status='running'`）与请求内未同步全量重算；最终 4 批精确完成；对已 `succeeded` 运行 `retry` 幂等；新全量重入运行 `changed_count=0` 且全部账户 `version`/`balance`/`growth_ledger` 完全不变。
  - `g07_concurrent_triggers_single_active_and_worker_lock`：12 路并发 `PATCH` 不同阈值全部 200，运行收敛后零 `failed`、所有账户 `level_id`/快照与最终 `member_level` 一致；测试持有 worker advisory 锁时后台 worker 无法绕过锁执行；数据库部分唯一索引直接验证第二条活动行插入报 `23505`。
  - `g07_failure_retry_reentrant_and_migration_reversible`：`20261229100000` `down → up` 可逆；触发器注入第 2 批失败验证落 `failed`、游标停在第 1 批、`failed_count` 记未处理账户数、`last_error` 长度受限、`result=0` 审计落库；移除故障后 `retry` 恢复 `succeeded`，首轮已改的 4 个账户不重复写（`changed_count=16`、全部 `version=1`）；全部等级停用时重算与支付入账回退等级一致。
  - `g07_paid_refund_concurrent_no_interference`：后台小批次重算与 8 路真实 `/internal/marketing/paid` + 8 路 `/internal/marketing/refund` + 并发阈值变更同时执行，验证所有请求成功、每个账户 `balance == SUM(growth_ledger.change_value)`、零非业务来源流水、最终所有账户 `level_id` 与余额/当前阈值一致。
- 新增 domain 单元测试 **1 项**：`growth_recalc_trigger_and_merge_fields`（验证仅 `threshold`/`status` 变化触发及字段合并去重顺序）。
- 本轮隔离 PostgreSQL **17.12**（独立实例、独立库 `hope_test`）实测命令与结果（`APP_ENV=test`，`DATABASE_URL`/`MIGRATION_DATABASE_URL` 指向该隔离实例）：
  - `cargo fmt --all -- --check` → 退出码 **0**；
  - `cargo clippy --workspace --all-targets --locked -- -D warnings` → 退出码 **0**，**0 告警**；
  - 干净库上 `cargo run --locked --bin migrate` → 退出码 **0**（`migrations applied`，`_sqlx_migrations` 共 **19** 条成功，最大版本 `20261229100000`）；
  - `cargo test --workspace --locked` → 退出码 **0**，**34 个测试目标全部 `ok`**，合计 **646 passed / 0 failed / 0 ignored / 0 filtered out**（其中新增 G-07 集成测试 6/6 通过、新增 domain 单测 1/1 通过），测试期间 PostgreSQL 服务端日志 `deadlock detected` 次数为 **0**。

## 17. 07 数据分析模块实现

> 规格：`docs/product/product-07-requirements.md` v0.5 与 `docs/product/product-07-design.html`（冻结文档未修改）。代码：`crates/domain/src/analytics.rs`、`crates/infra/src/analytics/{mod,model,queries,dimensions,etl,export}.rs`、`crates/api/src/analytics.rs`、迁移 `migrations/20261225220000_create_analytics_module.{up,down}.sql`、集成测试 `crates/api/tests/analytics_tests.rs`。

### 17.1 权限与数据范围

- 权限码沿用 09 §5.4 预置：`analytics:read`（查询全部看板接口与范围列表）、`analytics:export`（创建/列表/URL/下载/重试导出）、`role:write`（`PUT /admin/analytics/roles/{id}/scope`），不新增权限码；`super_admin`（`is_super=1`）始终全部范围。未登录 401；缺权限 403 `FORBIDDEN`，拒绝与越权请求写 `operation_log`（`module='analytics', result=0, error_code='FORBIDDEN'`，`after_json.reason` 为 `scope_denied`/`category_scope_denied`/`export_owner_only` 等），成功创建/重试/取 URL/下载/范围变更写 `operation_log`（`export.create` / `export.retry` / `export.download_url` / `export.download` / `analytics.scope_change`，含 `data_scope`、`range_start`、`range_end` 与时间字段）。
- 数据范围按角色固定：`analytics_role_scope(role_id PK, data_scope IN ('all','category','self'), category_ids jsonb, updated_by, updated_at)`；未配置默认 `all`。`POST/PUT` 角色范围仅接受 `data_scope`、`category_ids`、`reason`，携带 `user_ids`/`order_ids` 等未知字段或 `data_scope='row'`/`custom` 一律 400 `ROW_LEVEL_SCOPE_NOT_SUPPORTED`（不支持行级自定义，E-18）；超管角色 1 固定 `all`（400 字段 `role_id`）；`category` 须非空且全部存在的分类（自动展开子分类）；`self` 不存分类。
- 服务端逐接口校验：请求 `scope` 参数非法 400 `SCOPE_INVALID`，与角色固定范围不一致（如分类角色请求 `scope=all`）403 `FORBIDDEN`（E-11），不返回任何指标字段；商品下钻 `category_id` 必须在授权集合（含祖先）内，否则 403 并记 `category_scope_denied`。`category` 范围按下单订单归属（`EXISTS order_item JOIN product p.category_id = ANY(授权分类及子类)`）；`self` 范围按 `shipment.shipped_by = operator_id OR order_log.operator_id = operator_id` 归属订单；非 `all` 范围逐日实时聚合（`freshness.cache_mode='scoped_live'`），不读全量汇总表，避免越权口径泄露。

### 17.2 指标定义与统一口径（全页面同口径，落 `metric_definitions()` 随响应返回）

| 指标/规则 | 实现口径 |
| --- | --- |
| 时区与边界 | 固定 Asia/Shanghai（+08:00），自然日 `[00:00:00, 次日 00:00:00)`；自然月按 1 日 00:00 起；日期边界统一 `day_bounds_utc` 左闭右开；时区不随系统/用户变化。 |
| 时间格式（TIME-A，详见 §29） | 时间点接口字段为 `YYYY-MM-DDTHH:mm:ss+08:00`；`data_updated_to_label` 为 `YYYY-MM-DD HH:mm:ss`（带秒）；`stat_date` 等 `DATE` 自然日标签保持 `YYYY-MM-DD`；界面展示统一 `YYYY-MM-DD HH:mm:ss`。 |
| GMV | `orders.paid_at IS NOT NULL` 的 `SUM(pay_amount)`（实付含运费，分），按 `paid_at`（支付成功时间）归日；未支付/未支付取消不计；已支付后取消仍保留 `paid_at`，GMV 当日计入、退款按成功时间另计。 |
| 退款额/退款单数 | `refund.status='success'` 的 `SUM(amount)` / `COUNT(*)`，按 `refunded_at`（退款成功时间）归日；净 GMV = GMV − 退款额。 |
| 支付订单数 | 当日 `paid_at` 非空订单数（一单计 1）。 |
| 客单价 | `avg_cents(gmv, paid_orders)` 四舍五入到分；分母 0 → `null`（前端显示「—」）。 |
| 退款率 | 整体口径 `ratio_bps(refund_amount, gmv)`（万分比四舍五入，600 bps = 6.00%）；分母 0 → `null`。商品/分类页用**维度退款率** = 维度退款额 ÷ 维度销售额（页面 `note` 与 `definitions` 明示，二者不可混用，N-17）。 |
| 新增用户 | `"user".registered_at` 落入统计日的人数；与 02 用户表实时对账（`reconciliation_with_user_table=true`）。 |
| 下单用户数与下单转化 | `order_users` = 统计日内下单（`orders.created_at`）去重 `user_id`（含未支付下单、按用户去重；注册未下单不计入）；下单转化 = `paid_orders ÷ order_users`（万分比），分母 0 → `null`。示例 800 ÷ 1000 = 8000 bps。**取舍**：§1.3 字面「取消与未支付订单不计入任何指标」与 ANL-BR-CAL-05 示例 800/1000 存在张力，本实现按「下单用户数」字面与示例口径将未支付下单计入分母、GMV/订单数/退款等金额与单数指标不计未支付/取消单，并在定义与测试中固化。 |
| 新客/老客与复购 | 新客 = 期内首次支付成功用户（`MIN(paid_at)` 所在日 ∈ 本期；注册未支付不算新客也不计入转化分母）；老客 = 本期有支付且在期前已有支付；复购用户 = 期内支付成功订单 ≥ 2 的用户；复购率 = 复购用户 ÷ 期内支付用户；新/老客 GMV 与客单价按用户粒度实时聚合，无支付时回退 `stat_user_daily`/`stat_daily`。 |
| 佣金支出 | 按 `commission_ledger.created_at` 归日：已入账 = `status='settled'` 的 `amount - offset_amount`；待结算 = `status='pending'` 的 `amount - reversed_amount`；佣金支出 = 已入账 + 待结算（= 一级 + 二级）；`status='reversed'` 不计支出，回冲 = `SUM(reversed_amount + pending_offset)`；`status='offset'`（待抵扣）只进回冲单列，不重复计入支出/已入账/待结算；与 04 当前余额口径一致。 |
| 库存周转 | 周期内 `inventory_ledger` 中 `biz_type IN ('out','deduct') AND change_qty < 0` 的出库数量 ÷ 平均库存；平均库存 =（期初库存 + 期末库存）÷ 2；期初/期末按 `DISTINCT ON (sku_id)` 取各时点 `on_hand_after`；默认近 14 天（`period_end=min(end, today)`）；仅本人范围标记不可用（`available=false, source='unavailable_for_self_scope'`）；历史全量范围优先读 `stat_daily` 的库存列（`source='stat_daily'`），今日实时读台账（`source='inventory_ledger'`）；`turnover_ratio_bps = 出库 ÷ 平均库存`，`turnover_days_bps = 周期天数 ÷ 周转率`（分母 0 → `null`）。 |
| 去重规则 | 支付订单按 `orders.id`；下单用户/支付用户/复购/新客按 `user_id` 去重；商品维度用户按订单用户去重、支付订单按 `DISTINCT order_id`；整单退款按商品 `paid_amount` 权重分摊金额与数量（`allocate_proportional` 保证分摊合计不偏差），有 `after_sale_item` 时按售后明细归属商品/分类。 |
| 口径版本 | 常量当前 `CAL_VERSION="v1"`（可按 `ANALYTICS_CAL_VERSION` 配置）；跑批写入 `stat_*` 的 `cal_version`；查询按历史行版本返回 `cal_versions` 与 `legacy_cal_version`（含不等于当前版本即为旧版本），不自动重算历史；今日实时按当前版本计算（N-14）。 |
| 归档 | 日汇总保留 3 年（`STAT_RETENTION_DAYS=1095`）；`archive_expired_stats` 将 `stat_date < today - 1095 天` 的五表行写 `archived_at`；归档行仍可查询并在响应/趋势/新鲜度/`meta` 标注 `archived`/`archived_dates`/`archive_cutoff_date`（N-16）。**取舍**：§5/ANL-BR-ETL-07 写「到期归档不参与在线查询」与 ANL-N-16「归档数据仍可查并标注归档」冲突，本实现按断言 N-16 保留可查并显式标注。 |

### 17.3 数据表与索引（迁移 `20261225220000_create_analytics_module`）

- 五张日汇总表：`stat_daily`（PK `stat_date`）、`stat_goods_daily`（PK `(stat_date, goods_id)`）、`stat_category_daily`（PK `(stat_date, category_id)`）、`stat_distributor_daily`（PK `(stat_date, distributor_id, level)`，`level IN (1,2)`）、`stat_user_daily`（PK `stat_date`）；均含 `cal_version`、`archived_at`、`updated_at`，金额 `BIGINT` 分、比率按万分比整数计算不落浮点。
- 运行表：`stat_etl_batch`（`uk_etl_batch_no`、`uk_etl_stat_date`，状态 `running/success/failed`、`attempts`、`finished_at`、`error_message`）；`stat_reconciliation`（`stat_date`、`alerted`、`threshold_bps`、`max_diff_bps`、`details jsonb`）；`analytics_role_scope`；`export_task`（`uk_export_task_no`、`uk_export_task_idem(user_id, idempotency_key)` 部分唯一、索引 `idx_export_task_user/status/hash`、约束校验 `status`/`data_scope`/区间/`row_count <= 100000`、独立序列 `export_task_no_seq`）；`export_file`（仅外键到 `export_task ON DELETE CASCADE`，CSV 内容落本表，`file_key` 记逻辑对象键 `analytics/exports/{task_no}.csv`）。
- 只读优化索引（支持聚合过滤/排序，不建到既有表的外键，避免影响既有 down/up 迁移测试）：`idx_orders_paid_at`、`idx_orders_paid_user`、`idx_order_item_spu`、`idx_refund_success_time`、`idx_commission_ledger_created`、`idx_order_log_operator`、`idx_inventory_ledger_biz_time`、`idx_distributor_created_at`；另 `idx_stat_daily_archived`、`idx_stat_goods_amount(stat_date, sales_amount DESC)`、`idx_stat_goods_id_date`、`idx_stat_category_amount`、`idx_stat_distributor_id_date`。
- 迁移独立时间戳 `20261225220000`；`down` 先删索引（8 个只读索引）、`export_file`、`export_task`、序列、`analytics_role_scope`、`stat_reconciliation`、`stat_etl_batch`、五张汇总表；集成测试在隔离 schema 验证 down → 表/索引/序列消失且业务表完整 → up 恢复可写可查。

### 17.4 接口清单

均为后台接口，需 09 `Authorization: Bearer <会话令牌>`：

| 方法与路径 | 权限 | 说明 |
| --- | --- | --- |
| `GET /admin/analytics/overview` | `analytics:read` | 经营总览：`start/end`（缺省今日；≤366 天）、`scope`、`compare`；返回 `metrics`（16 项，含 GMV/净 GMV/客单价/退款率/新增/下单转化/佣金各口径）、`comparison`（上一同长周期，含 `delta`/`change_rate_bps`/`change_pp_bps`/`direction`）、`compare_range`、`trend`（逐日）、`stock_turnover`、`reconciliation`、`freshness`、`definitions`、`cal_version(s)`、`legacy_cal_version`、`degraded/degradation_tip`、`empty`、`scope*` 字段。 |
| `GET /admin/analytics/goods` | `analytics:read` | 商品分析：`category_id` 下钻（授权校验）、`keyword`、`sort=sales_amount|sales_qty|refund_rate`、`order=desc|asc`、`page/page_size`（默认 20，上限 100）；返回 `items`（销量、销售额、退款额/量、维度退款率、下单用户、支付订单、转化）、`total/has_more/empty`、`note`、范围/新鲜度/降级。 |
| `GET /admin/analytics/category` | `analytics:read` | 分类分析：`level`（1/2，默认 1）、`parent_id`（授权分类或其祖先，祖先自动按授权子集汇总）、排序与分页；一级汇总子树不重复；含 `goods_count`、`sub_category_count`、`scope_limited`。 |
| `GET /admin/analytics/distributors` | `analytics:read` | 分销分析：`distributor_total/new`、`commission_l1/l2/total`、`settled_amount`、`pending_amount`、`pending_offset`、`reversal_amount`、`top`（默认 5，上限 20，含佣金/订单/客单价/回冲）、`items` 明细、`trend`、关键字/分页。 |
| `GET /admin/analytics/users` | `analytics:read` | 用户分析：`summary`（新增、支付用户、新老客数/单/金额/客单/占比、复购用户/率）、`composition`、`segments`（new/old/total）、`new_users_trend`、`reconciliation_with_user_table=true`、`note`。 |
| `GET /admin/analytics/meta` | `analytics:read` | 看板元信息：`last_batch_no/date`、`data_updated_to/label`、`batch_status`、`delayed`、`retry_count`、`delay_message`、`missing_*`、`archived_dates`、`archive_cutoff_date`、`cal_versions`、`legacy_cal_version`、`reconciliation`、`retention`（1095/7/366/100000/3/300）、`notes`、`definitions`。 |
| `GET /admin/analytics/scopes` | `analytics:read` 或 `role:write` | 角色数据范围列表（含超管固定全部说明、configured/updated_by/updated_at）。 |
| `PUT /admin/analytics/roles/{id}/scope` | `role:write` | 配置 `data_scope`/`category_ids`/`reason`；返回 `changed`、`before_scope`、`before_category_ids`、`role`，写 `analytics.scope_change` 日志（含前后范围与时间）；不支持字段/`row` 400 `ROW_LEVEL_SCOPE_NOT_SUPPORTED`。 |
| `POST /admin/analytics/exports` | `analytics:export` | 创建异步导出（`data_scope` ∈ `overview/goods/category/distributor/user`、`start/end`、`scope`、`category_id`/`keyword`/`sort`/`order`、`idempotency_key` 可选）；校验区间/跨度/范围/行数（>100000 → 400 `EXPORT_ROW_LIMIT` 提示收窄）、用户维度 advisory lock 串行、30 秒内同请求哈希或显式幂等键去重（返回 `idempotent=true` 原任务；同键不同参 409 `IDEMPOTENCY_CONFLICT`）、同账号 queued+running 上限 3（超出 429 `EXPORT_CONCURRENCY_LIMIT`）；返回任务视图。 |
| `GET /admin/analytics/exports` | `analytics:export` | 仅返回当前账号任务（仅 `analytics:read` 访问返回 403 `FORBIDDEN`、不返回列表并写失败日志 `analytics.exports`）；筛选 `status/data_scope/keyword`、分页；返回 `counts`（五状态）、`active_count`、`concurrency_limit/row_limit/file_ttl_days/download_url_ttl_seconds`；惰性标记过期并清理文件。 |
| `POST /admin/analytics/exports/{id}/retry` | `analytics:export` | 仅本人且 `failed` 可重试，创建新 `queued` 任务并写 `retry_of` 日志，原失败任务保留；非 `failed` 409 `EXPORT_NOT_RETRYABLE`。 |
| `GET /admin/analytics/exports/{id}/url` | `analytics:export` | 仅创建人；未完成 409 `EXPORT_NOT_READY`，过期 410 `EXPORT_EXPIRED`；成功返回 10 分钟 HMAC-SHA256 签名链接 `/admin/analytics/exports/{id}/download?token=&expires=`、`expires_at`、`filename`，写 `export.download_url` 日志。 |
| `GET /admin/analytics/exports/{id}/download` | `analytics:export`（且创建人） | 校验创建人（他人 403）、任务 7 天有效期（过期 410 `EXPORT_EXPIRED`，旧链接点击亦先返回 410）、签名与 10 分钟有效期（链接过期 403 `EXPORT_URL_EXPIRED`，签名错误 403 `EXPORT_URL_INVALID`）；返回 `text/csv` + `Content-Disposition`，写 `export.download` 日志（含范围、文件名、字节数、时间）。 |

错误码：`VALIDATION_ERROR`（字段）、`RANGE_INVALID`（结束早于开始）、`RANGE_TOO_LONG`（>366 天，`details.max_days/days`）、`SCOPE_INVALID`、`FORBIDDEN`（缺所需权限、角色范围越权或非创建人；导出列表/创建/重试/URL/下载均要求 `analytics:export`，仅 `analytics:read` 访问导出列表同样 403 并写失败日志 `analytics.exports`）、`ROW_LEVEL_SCOPE_NOT_SUPPORTED`、`ROLE_NOT_FOUND`、`EXPORT_ROW_LIMIT`、`EXPORT_CONCURRENCY_LIMIT`、`IDEMPOTENCY_CONFLICT`、`EXPORT_NOT_READY`、`EXPORT_NOT_RETRYABLE`、`EXPORT_EXPIRED`（410）、`EXPORT_URL_EXPIRED`、`EXPORT_URL_INVALID`。

### 17.5 跑批、对账、缓存、超时与后台任务

- **T+1 跑批**：`run_daily_batch_for(date)` 写 `stat_etl_batch`（`batch_no=YYYYMMDD` 唯一、每 `stat_date` 唯一），同日重跑先清后插五表并覆盖同日结果（幂等重跑，N-07）；失败自动重试 3 次（`attempts=3`），仍失败写 `failed`、`finished_at=NULL`、保留上一版数据并调用 `AnalyticsAlertGateway.batch_failed` 告警一次（E-17）；成功再执行 `run_reconciliation`。
- **新鲜度与延迟**：`expected_latest_stat_date(now)` 在 02:30 前期望前日、02:30 后期望昨日；期望批次缺失/失败且此前有成功批次 → `delayed=true`、`status='delayed'`、`status_label='数据延迟'`、`retry_count`、`delay_message` 含「数据更新至 {上一成功批次 stat_date}（批次时间 …）」并保留上一版数据（E-08）；今日查询 `today_cache`/标签「实时缓存」，昨日及更早 `summary`/「已汇总 · 批次 YYYYMMDD」，跨今日+历史 `mixed`；区间内历史日在 `stat_daily` 无行 → `partial_missing=true`、`missing_dates`、`missing_notice`「部分数据缺失…」（E-09）。
- **对账**：`run_reconciliation(date)` 对比 `stat_daily` 与实时明细 7 项指标（gmv、paid_orders、refund_amount、new_users、commission_total、commission_l1、commission_l2），`diff_bps = |stat - live| × 10000 ÷ max(live, 1)`，严格大于 50 bps（0.5%）置 `alerted`、写 `stat_reconciliation` 并调用 `reconciliation_alert`（E-14：0.6% = 60 bps 告警，0.5% = 50 bps 不告警）；看板 `freshness.reconciliation_alerted/reconciliation_message`、`reconciliation` 与 `meta.reconciliation` 展示口径差异提示。
- **缓存**：仅含今日（及未来）的查询走 `AnalyticsCache`（`MemoryCache`/`RedisCache`/`NoopCache`，Redis 由 `REDIS_URL` 配置），TTL 300 秒；key 含 endpoint/区间/范围/分类/操作人/排序分页/口径版本/过滤参数，缓存仅保存同一口径计算结果，命中只置 `freshness.cache.hit=true`，不改变任何指标口径；缓存不可用时降级直读。
- **超时降级**：每次查询 `tokio::time::timeout(query_timeout_ms, …)`，默认 8000ms（`ANALYTICS_QUERY_TIMEOUT_MS`，0 用于测试强制降级）；超时返回 200 简化响应 `degraded=true`、`degradation_tip` 提示收窄时间，空指标/空列表且不报 5xx（E-13）；权限/区间校验先于超时执行。
- **归档**：`archive_expired_stats(now)` 标记 3 年前五表行 `archived_at`。
- **导出 worker**：`process_pending_exports(limit)` 领取 `queued`→`running`，按导出范围生成粒度日行 CSV（overview/user 每日一行；goods/category/distributor 为汇总日行 + 今日实时日行；非全量范围逐日实时），成功写 `export_file`、`success/row_count/file_key/finished_at/expire_at(now+7 天)`；失败写 `failed` 与截断原因；`expire_exports(now)` 将到期任务置 `expired` 并删除 `export_file`；文件名/表头稳定（UTF-8 CSV）。
- **生产二进制调度**（`crates/api/src/bin/shop-api.rs`）：启动时执行一次 `ensure_due_batch`，随后每日上海 02:30 触发 T+1 跑批、每 6 小时归档；500ms 轮询处理导出队列与过期清理。

### 17.6 限制与取舍

> 下列取舍与 `order_users` 口径张力已同步记入 [PROJECT.md](PROJECT.md) §7 待决策（O-07-01..O-07-05，均不阻断、待产品确认）。

1. **只读分析**：所有看板/跑批/对账/归档/导出仅 SELECT 业务表，不写 `orders/order_item/refund/after_sale*/commission_ledger/inventory_ledger/user/product/sku/category/distributor/order_log/shipment`；唯一写入为 07 自有表与 `operation_log`。集成测试对 14 张业务表做全表摘要前后比对。
2. **导出文件落库而非真实 OSS**：`export_file.content` 存 CSV 文本、`file_key` 记逻辑对象键 `analytics/exports/{task_no}.csv`，未调用真实 OSS SDK/上传；后续接入 OSS 时只需替换 `generate_export` 的存储写入与 `admin_download_export` 的读取，签名 URL/权限/有效期逻辑不变。该取舍避免本次引入跨模块凭据与外部依赖。
3. **分类范围跨分类订单归属差异**：分类范围的总览 GMV/订单/佣金按下单订单是否含授权分类商品整单归属；商品/分类明细仅汇总授权分类商品的明细项金额。单分类订单两页完全一致；跨分类订单在分类范围下总览大于明细合计（`scope_locked`/`scope_limited` 与 `note` 提示范围）。全量范围无此差异（测试覆盖单分类与全量同口径）。
4. **非全量范围逐日实时**：`category`/`self` 范围最多 366 天逐日执行 `compute_day_live`（每日约 8 组聚合 + 商品/分类/分销明细），有 8 秒超时降级保护；未做权限范围预聚合表，避免越权组合爆炸。
5. **大区间全量明细内存聚合**：全量范围 `goods/category/distributors` 历史读汇总表后在应用层合并排序分页；单次最多 366 天、导出上限 10 万行，单日汇总行规模受商品/分类/分销员数量约束；后续如单日维度行数显著增长可下推 SQL 聚合/物化视图。
6. **`order_users` 包含未支付下单用户**：与 §17.2 所述定义一致，保证 800/1000 = 80% 示例与跨页同口径；如未来产品要求仅支付用户请调整 `compute_day_live` 的 order_users 查询与定义版本并升 `CAL_VERSION`。
7. **今日缓存时效**：含今日的查询结果缓存 300 秒，跑批刚完成或新增业务数据后 5 分钟内仍可能命中旧缓存（各页一致），过期自动回源；昨日及更早始终读汇总表。测试中唯一时钟固定场景通过不同 range 避免缓存干扰。
8. **归档可查**：见 §17.2 归档行取舍（按 N-16 可查并标注，不物理删除）。
9. **分布/集中式 worker**：导出队列与跑批在同一进程二进制内以轮询/定时驱动，无独立队列；多实例部署时依赖 `export_task` 行级领取与 advisory lock 避免重复生成，跑批以批次唯一键与事务覆盖保证幂等，后续可拆分独立 worker。
10. **未覆盖**：07 前端页面（PC 后台看板、导出中心 UI）不在本次后端任务范围；未做预测/地域/渠道/自定义指标/订阅推送等文档范围外能力；未与真实 OSS 联调。

### 17.7 测试与自检结果

- 新增集成测试 `crates/api/tests/analytics_tests.rs` **25 项**（全部使用隔离 schema、可控时钟固定北京时间 2026-12-19 10:00、真实迁移与 `Router` 请求），覆盖 07 全部 **17 条正常断言（ANL-N-01..N-17）**、**18 条异常断言（ANL-E-01..E-18）** 及业务规则/权限/只读/迁移可逆：
  - `anl_n01_n06_core_caliber_and_cross_page`：ANL-N-01..N-06（800 单×125,000 分=100,000,000；48 退款=6,000,000；净 GMV 94,000,000；客单价 125,000；退款率 600 bps；新增用户 320；下单转化 800/1000=8000 bps；一级 1,200,000 + 二级 350,000 = 1,550,000）、今日缓存命中、与 03/02/04 原表对账、总览↔商品↔分类↔分销↔用户同口径。
  - `anl_n07_t_plus_1_batch_switch_and_idempotent_rerun`：ANL-N-07、ANL-BR-ETL-04/API-03（T+1 批次 20261218、标签「已汇总 · 批次 20261218」、批后新增不读实时、幂等重跑覆盖同日、meta/数据更新至）。
  - `anl_n08_n09_ranges_comparison_and_validation`：ANL-N-08、ANL-N-09、ANL-E-03、ANL-E-04、ANL-BR-QRY-01/02（默认今日、近 7 天与上一同长周期环比、2026-01-01..2026-12-31 365 天允许、366 允许/367 拒绝、RANGE_TOO_LONG、RANGE_INVALID 全接口、导出同校验）。
  - `anl_n10_category_drilldown_and_sort_paging`：ANL-N-10、ANL-GDS-01..05（外套 12 商品下钻仅 12、面包屑根分类 13、一/二级分类汇总不重复、销售额/销量/退款率排序、分页、关键字、空态、参数校验）。
  - `anl_n11_category_and_self_scope_with_e11_forbidden`：ANL-N-11、ANL-E-11、ANL-AUTH-02/03（分类角色仅外套 scope_locked/scope_category_ids、scope=all 403 与失败日志、越权下钻 403、一级 scope_limited 与二级祖先允许、self 范围按 shipment/order_log 归属、非法 scope 400）。
  - `anl_e18_role_scope_config_and_audit_logs`：ANL-E-18、ANL-AUTH-04/05（row/user_ids/custom 400 拒绝、超管固定全部、无 role:write 403、合法切换 category/all/self 写 `analytics.scope_change` 前后范围日志、参数与 404、范围即时生效）。
  - `anl_n13_empty_day_and_e10_zero_denominator`：ANL-N-13、ANL-E-10（空日全指标 null 非 0、空态、混合区间、无支付日客单价/退款率 null 且无 NaN/∞、零值日 T+1 行存在非缺数）。
  - `anl_n14_cal_version_history_not_recomputed`：ANL-N-14（v1 历史值不重算、标注旧版本、v2 新数据落 v2、混合版本、纯 v2 不标旧、今日按当前版本）。
  - `anl_n15_and_dst01_dst05_commission_and_distributors`：ANL-N-15、ANL-DST-01..05、ANL-BR-CAL-06（已入账 2,419,000/待结算 324,000/回冲 62,000+50,000=112,000/支出 2,743,000、offset 不重复计入、与 04 台账公式一致、分销员新增/累计、一/二级佣金、Top 佣金/订单/客单价、回冲净额标注、汇总表+实时双路径、关键字/top_limit）。
  - `anl_n16_archived_data_queryable_with_label`：ANL-N-16、ANL-DATA-05/ETL-07（3 年前五表行归档边界 2023-12-20、归档仍可查并标注 archived/archived_dates、近期不归档、meta 边界）。
  - `anl_n17_goods_dimension_refund_rate`：ANL-N-17 独立回归（商品 A 销售额 1,000,000 分、退款 60,000 分 → 维度退款率 600 bps；商品 B 销售额 500,000 分无退款 → 0 bps；按退款率降序与分类下钻；总览同区间整体退款率 400 bps 与商品维度 600 bps 不混用；分类服饰 400 bps / 外套 600 bps；`note` 与 `definitions` 明示维度口径；与 03 订单/退款原表对账）。
  - `anl_ov03_stock_turnover_live_and_summary`：ANL-OV-03（initial 1000 / lock 不计 / deduct 240：期初 1000、期末 760、平均 880、周转率 2727 bps、周转天数 513333 bps、近 14 天标签；历史 `stat_daily` 路径与口径定义）。
  - `anl_br_cal08_timezone_day_and_month_boundaries`：ANL-BR-CAL-08（12-18 23:59:59+08 归 12-18；12-19 00:00:00 与 23:59:59 归 12-19；12-20 00:00:00 归 12-20；11-30 23:59:59 与 12-01 00:00:00 自然月边界；批前实时与批后汇总、批次号/完成时间）。
  - `anl_usr01_usr05_user_analytics`：ANL-USR-01..05、ANL-BR-CAL-10（新增趋势 1+3、与 02 用户表对账 3、注册未支付不计入转化/新客、新老客构成与客单价拆分、复购率 1/3 与跨日 2/3、与总览同口径）。
  - `anl_n12_export_full_flow_and_ownership`：ANL-N-12、ANL-EXP-01..04、ANL-BR-EXP-01/02/05、ANL-BR-AUTH-04（创建 queued→未完成 409→worker 生成 success→列表 7 天有效/行数/file_key→10 分钟签名 URL→CSV 表头/数据/响应头→日志含范围与时间→他人 URL/下载 403 与列表不可见→链接 10 分钟过期与刷新→错误签名→商品导出 CSV）。
  - `anl_e05_e07_e16_export_limits_and_idempotency`：ANL-E-05、ANL-E-07、ANL-E-16、ANL-EXP-05/06、ANL-BR-EXP-03/04（第 4 个并发 429 `EXPORT_CONCURRENCY_LIMIT` 前 3 保持；连续相同创建 3 次同任务仅 1 条与 1 条创建日志；显式幂等键同参复用、异参 409 `IDEMPOTENCY_CONFLICT`；12 万行 400 `EXPORT_ROW_LIMIT` 提示收窄）。
  - `anl_e06_expiry_and_e15_failure_retry`：ANL-E-06、ANL-E-15、ANL-EXP-03/07（失败原因展示与 retryable；重试新任务/日志/原任务保留/非失败 409；第 8 天旧链接与新 URL 均 410 `EXPORT_EXPIRED`、列表 expired、文件清理）。
  - `anl_e08_e17_batch_failure_retry_and_delay_label`：ANL-E-08、ANL-E-17、ANL-BR-ETL-03/06（注入 12-18 插入失败 → 重试 3 次 attempts=3、告警一次、保留 12-17 数据、看板/ meta「数据延迟」与「数据更新至 2026-12-17」、恢复后重跑成功）。
  - `anl_e09_partial_missing_dates_notice`：ANL-E-09、ANL-BR-ETL-05（缺 12-17：partial_missing、missing_dates、灰条「部分数据缺失」、其余日期正常、meta 同步）。
  - `anl_e13_query_timeout_degradation`：ANL-E-13、ANL-BR-QRY-04（超时 0：overview/goods/category/distributors/users 均 200 `degraded=true` 提示收窄、简化响应；权限/区间校验仍先行）。
  - `anl_e14_reconciliation_diff_alert`：ANL-E-14、ANL-BR-CAL-07（50 bps 不告警、60 bps=0.6% 告警、台账落库、告警网关、总览/meta 口径差异提示）。
  - `anl_e01_e02_permission_denied_and_logged`：ANL-E-01、ANL-E-02、ANL-BR-AUTH-01（未登录 401；无 `analytics:read` 所有查询/列表 403 不返回指标且写失败日志；无 `analytics:export` 创建/读列表/重试/URL 403 不建任务并写日志；仅 `analytics:read` 读导出列表亦 403）。
  - `anl_d07_01_export_list_requires_export_permission`：D-07-01 回归（仅 `analytics:read` 读导出列表 403 `FORBIDDEN`、不返回 `items` 且写 `analytics.exports` 失败日志；仅 `analytics:export` 账号可创建导出、读列表并取签名 URL；超管可读列表且可创建）。
  - `analytics_readonly_does_not_modify_business_tables`：只读约束（14 张业务表摘要前后一致；分析表/操作日志有写入；总览口径与实时一致）。
  - `analytics_migration_up_down_is_reversible`：07 迁移独立时间戳 up/down 可逆（表、索引、序列增删与业务表保留、恢复后可写可查）。
- 新增 domain 单元测试 7 项（`shop-domain::analytics::tests`）：`shanghai_day_bounds_are_fixed_utc_plus_eight`、`natural_month_boundaries_work_across_year`、`range_validation_rejects_reversed_and_overlong`、`rate_and_average_rounding_is_half_up`、`proportional_allocation_preserves_total`、`expected_latest_stat_date_respects_0230_boundary`、`scope_filter_json_roundtrip`。
- 自检命令（2026-12-25，本地 PostgreSQL 17.12 `127.0.0.1:55440` 独立库）：`cargo fmt --all -- --check` 通过；`cargo clippy --workspace --all-targets -- -D warnings` 通过；`cargo test --workspace` 全量 **457 项**全部通过（既有 425 项零回退 + 07 集成 25 项 + 07 domain 单测 7 项）；e2e（全新隔离库 `hope_e2e07` 迁移 + 种子超管 + `seed-demo` + 05 素材 + 本地 OSS 替身 + `WECHAT_ADAPTER/PAY/COMMISSION/DISTRIBUTION_WECHAT=mock` + `MARKETING_ADAPTER=internal`，后端二进制为本次含 07 的构建）`npm run test:e2e` **186 项**全部通过（pass=186, fail=0，零回退；含 07 数据分析前端 35 项，其中 ANL-E-02 已实测仅 `analytics:read` 访问导出列表返回真实 403）。未改冻结文档、未触碰 1224/1221、未发布、未自验放行。

### 17.8 分析缓存与同键在途请求合并（性能 2-4）

- 现状（本次未改动其语义）：`AnalyticsCache`（`get/set/del`，字符串值）+ `CACHE_TTL_SECONDS = 300`；仅当区间含今天时生成 `anl:{endpoint}:{cal_version}:{start}:{end}:{scope.kind}:{scope.category_ids}:{scope.operator_id|0}:{各接口归一化参数}`；命中只置 `freshness.cache.hit = true` 直接返回；未命中执行 `tokio::time::timeout(ANALYTICS_QUERY_TIMEOUT_MS, compute_*_inner)`，成功写缓存，失败/超时走既有降级（`degraded_overview` / `empty:true`）。`admin_meta` 与导出接口不参与该缓存。
- 合并键（仅进程内，不写入 Redis、不落库）：`merge_key = "{现有 cache key 原文}|actor:{role_id}:{operator_id}:{is_super}"`。复用现有 cache key 保证接口 + 全部归一化参数 + effective scope 不遗漏；追加 actor 后比 cache key 更严格，不同角色即使 effective scope 相同也不共享在途结果。**cache key 与 TTL 保持现状不变**；纯历史区间（无 cache key）不合并、不落缓存。
- 合并范围：仅 overview / goods / category / distributors / users 五条含今天的缓存读路径。授权（`require_read`）、scope 解析（`authorize_scope`）、拒绝日志与参数校验仍**每请求各自执行**，不合并。
- 状态机：登记表 `SingleFlight`（`std::sync::Mutex<HashMap<String, Arc<Flight>>>`，锁内不 await，PoisonError 用 `into_inner` 兜底）。领跑者持 `LeaderGuard`，结束顺序为「先按 `Arc::ptr_eq` 精确移除登记，再用 `watch` 广播 `Done(Arc<Result<T, AppError>>)`」；等待方 `timeout(query_timeout_ms + 200ms, wait_terminal)`：
  - `Done` → 复用同一 `Arc` 结果（不写缓存、不改 `freshness.cache.hit`，与领跑者逐字节一致）；
  - `Abandoned`（领跑者 panic / 被取消 / 未发布即结束）→ 允许接管（重新登记）最多 1 次，接管上限用尽后直接自行回源（防活锁与登记膨胀）；
  - **等待超时 → 立即自行 `compute()` 回源，不重新登记、不再开始下一轮等待**（走原有 timeout + 既有降级逻辑），**不返回空数据或旧值**。
- P1 整改（05 复核 QUALITY.md §26）：原实现把「等待超时」与「领跑者放弃」并入同一接管分支，超时后重新 `acquire` 又成为等待方，实测多等一整轮（`wait_timeout=200ms` 时回源起点 409ms ≈ 2×）。现已按终态分流：超时立即自行回源且不重新登记，仅 `Abandoned` 走接管（上限 1）。新增单轮等待回归用例 `analytics::singleflight::tests::waiter_timeout_computes_after_single_wait_round`（`wait_timeout=200ms` 实测回源起点整改后 215ms ≈ 1×，断言 < 1.5×）。
- 错误与降级语义（口径不变）：回源超时/失败仍按既有降级返回（`degraded_overview` / `empty:true`），等待方拿到**同一份降级响应**；回源报错（如 `build_freshness` 失败）时所有等待方拿到**同一错误码与响应体**（`AppError: Clone`，共享 `Arc`），不写缓存、不返回旧值；不新增错误路径、不改响应字段与文案。
- 领跑者异常：`LeaderGuard::drop` 在 panic / 被取消 / 提前返回时广播 `Abandoned` 并清理登记，保证不永久挂住、后续请求可重新回源；`AnalyticsService::in_flight_len()` 供测试断言无泄漏。
- Redis 不可用 / 缓存读失败：`cache_get` 仍 `warn` + 返回 `None` 降级直查；合并层不依赖 Redis，不新增失败模式，响应与错误处理与改前逐字节一致。
- 单实例边界：登记在 `AnalyticsService` 实例内（`AppState` 持 `Arc<AnalyticsService>`），多实例各自合并；不引入分布式锁、不跨实例协调。
- 回源计数口径：`AnalyticsService::compute_calls()` 统计 `compute_{overview,goods,category,distributors,users}_inner` 的实际调用次数（= 回源次数），不含授权 / scope / freshness 等每请求既有查询；`with_compute_probe()` 可注入计数器（测试用），不改 `AnalyticsServiceDeps` 字段。
- 依赖：workspace `tokio` 增加 `sync` feature（`watch`）；与 2-2 的同名改动合并时保留一处。
- 明确不做：stale-if-error / 过期旧值兜底、分布式锁、缓存 key 或 TTL 变更、新增迁移、接口响应字段与文案变更。

## 18. 压测过载修复（连接池重入、支付-库存一致性、无主锁定与营销入账补偿）

### 18.1 根因

压测报告（06，`/home/trae/perf-20261226/report.md`；对象 `main = c6e1cfa`）：读 100 并发 1,883.8 QPS / P95 4.33ms / 错误率 0，写 100 并发 279.1 链/s / P95 101ms / 错误率 0；300/500 并发在预热阶段即中止，应用连接池 `pool timed out`、错误率 5.15%–97.44%、P95 10–12.4s。中止窗口遗留 55 笔已支付未扣减库存、17 笔无主锁定流水、81 笔已支付缺营销入账（100 并发稳定窗口三项均为 0）；硬约束未破（无负库存、无超卖、订单号唯一、取消释放与退款核对通过）。

1. **持有连接/事务时再次申请连接（池饥饿主因）**：各模块共享同一个 `PgPool`，读路径与下单/取消/支付/商品写路径在已持有 `PoolConnection` 或已开启事务时，调用兄弟服务/网关/辅助方法再次 `pool.acquire()`/`begin()`。连接池耗尽时每个持有者都在等待第二连接且无人释放，形成互等，直到 `acquire_timeout` 报 `pool timed out`；并发越高越必然在预热阶段触发。典型重入路径：商品读/写中获取库存/素材、装修素材解析与引用同步、营销内部报价/社区素材同步、订单创建中的分销员解析/营销报价/锁库/订单详情读取、库存操作日志与订单日志落库、支付/退款中的库存调用。
2. **库存锁与单据跨事务**：下单「先锁库再插单」、取消「先改状态再释放」分属不同连接/事务；客户端超时断开或进程中断时留下已锁定库存但无有效订单（17 笔无主锁定）。
3. **支付状态与库存扣减分裂**：支付回调先提交「订单置已支付 + 支付流水」，再另取连接扣减库存；扣减失败仅记日志/异常（55 笔已支付未扣减）。
4. **支付后营销入账/佣金快照仅日志**：支付成功后的 10 营销入账与 04 佣金快照失败只记录日志/异常，无重试任务或补偿 worker（81 笔已支付缺营销入账）。

### 18.2 修复口径

**A. 同一请求/事务复用同一连接，禁止持 `tx`/连接时再 `pool.get`**

- **连接池**（[db.rs](crates/infra/src/db.rs)）：`DbConfig::from_env` 可配置 `DATABASE_MAX_CONNECTIONS`（默认 10，clamp 1–64，超限 warn）、`DATABASE_ACQUIRE_TIMEOUT_SECS`（默认 3，clamp 1–30）、`DATABASE_CONNECT_TIMEOUT_SECS`（默认 5，clamp 1–30）；`create_pool` 使用 `max_connections`、`acquire_timeout`、`test_before_acquire(true)` 与 `connect_timeout`（超时映射 `PoolTimedOut`）。默认上限保持 10，不靠放大连接池掩盖重入根因。
- **库存内部契约**（[internal.rs](crates/infra/src/inventory/internal.rs)）：提供 `available_stock_on` / `lock_stock_on` / `deduct_stock_on` / `release_stock_on` / `initial_stock_trusted_on` 等 `&mut PgConnection` 版本，同幂等键使用 `pg_advisory_xact_lock` 串行并支持 replay；返回 `StockInternalOutcome { response, log }`，库存流水/操作日志不在方法内另取连接，由调用方在提交后经 `record_inventory_logs` / `InventoryService::record_operation_log` 写入。公共 `lock_stock/deduct_stock/release_stock/initial_stock/initial_stock_trusted` 自开事务并提交后写日志，保持原对外行为。
- **素材/营销/装修/社区/条款**：`AssetService::sync_references_on` / `resolve_assets_on`；`MarketingService::internal_quote_on` 与 `quote_contract_on(&mut tx, req)`（报价、会员折扣率、券校验同连接）；弹窗广告后台 `admin_create_ad` / `admin_update_ad` 事务内改调 `sync_ad_refs_on(&mut tx, ...)`（真实 05 路径走 `realtime_assets.sync_references_on`，失败随主事务整体回滚；仅未注入 `realtime_assets` 的测试替身保留内存网关补偿，见 §18.5）；`DecorationService::with_asset_service` + `prepare_blocks_on` / `validate_block_refs_on` / `validate_link_target_on` / `prepare_nav_items_on` / `sync_page_refs_on` / `sync_nav_refs_on` / `sync_shop_refs_on`；`MarketingService::with_realtime_assets` + 社区 `sync_topic_refs_on`；`decoration::terms::ensure_terms_accepted_on` 等条款门禁 `_on` 版本。
- **商品**（[service.rs](crates/infra/src/product/service.rs)、[catalog.rs](crates/infra/src/product/catalog.rs)、[mp.rs](crates/infra/src/product/mp.rs)、[category.rs](crates/infra/src/product/category.rs)）：`ProductService::with_realtime_inventory` / `with_realtime_assets`；商品读接口同一连接查询库存并解析素材（`fetch_stock_on` / `resolve_images_on`）；商品创建/更新将素材引用同步、初始入库、商品写入置于同一事务，失败 rollback（仅对测试替身补偿）；删除与分类创建/更新/删除同连接处理素材引用与初始库存。
- **订单创建**（[service.rs](crates/infra/src/order/service.rs) `mp_create_order`）：分销员解析移至主事务前；获取单个 `PoolConnection`，`ensure_terms_accepted_on` 门禁 → `conn.begin()` → advisory 锁/查重/SKU/地址/昵称/发号 → `quote_contract_on(&mut tx)` → `lock_stock_on(&mut tx)` → 写入订单/明细/地址/日志 → commit；任一步失败整体 rollback。commit 后先释放连接（`drop(conn)`）再写库存流水与读取订单详情（避免提交后仍持连接再取连接）。
- **订单取消/支付/退款**：所有库存调用改为当前事务内 `_on`；库存日志统一在事务提交后写；订单读与退款/物流等路径不再在持连接时调用其他取池方法。
- **接线**（[state.rs](crates/api/src/state.rs)、[shop-api.rs](crates/api/src/bin/shop-api.rs)）：生产入口为商品、装修、营销、订单注入真实库存/素材/内部营销服务（`ProductService::with_realtime_inventory/with_realtime_assets`、`DecorationService::with_asset_service`、`MarketingService::with_realtime_assets`、`OrderService::with_marketing_internal`，由 `marketing_adapter_is_internal()` 判定）；测试替身场景保持显式注入的 Fake/Unconnected 路径。

**B. 支付「订单置已支付 + 支付流水 + 库存扣减」同事务**

- [payment.rs](crates/infra/src/order/payment.rs) `handle_payment_notify` 的 `pending_pay` 分支：同一事务内写入 `payment`、加载订单明细并逐项 `deduct_stock_on(&mut tx, ...)`；任一扣减失败立即整体 rollback（订单保持 `pending_pay`、无支付流水、无扣减流水），写 `order_anomaly`（`type='inventory_deduct_failed'`，状态 `open`）并向微信返回错误，由其按幂等重试；成功后提交，再写库存流水并驱动支付成功副作用。幂等重放（`uk_payment_txn`/`uk_payment_idem`/`uk_payment_order_success`）校验后返回 `idempotent_success` 并确保副作用任务已落库/驱动。取消订单重复支付（`cancelled_order_paid`）保持原自动退款/人工异常流程。
- 故障注入用例：`ord_e_24_payment_deduct_failure_rolls_back_paid_and_retries_idempotently`（破坏 `locked` 使扣减失败 → 断言待支付、无 payment、无扣减流水、营销未调用、异常落库；恢复后同 `transaction_id` 重试成功且仅一笔 payment/一次扣减）。

**C. 库存锁与单据原子化（失败/超时/取消必释放）**

- **下单**：锁库与订单/明细/地址/日志同一事务，失败、客户端超时断开或进程中断均整体回滚，不产生无主锁定。
- **用户取消**（`mp_cancel_order`）：待支付订单状态更新、取消日志、逐项 `release_stock_on` 同一事务；释放失败整体回滚并记 `inventory_release_failed` 异常，订单保持待支付可重试；重复取消幂等。已删除原先「提交后再释放 + `release_order_stock_with_retry`」的两段式实现。
- **后台取消待支付**（[admin.rs](crates/infra/src/order/admin.rs)）与**超时取消**（[scheduler.rs](crates/infra/src/order/scheduler.rs) `run_timeout_cancel`）：同样在单事务内完成状态更新、日志与逐项释放；释放失败回滚、计数 `failed`、写 `inventory_release_failed` 异常，下一轮重试。
- 用例：`ord_e_26_create_failure_after_lock_rolls_back_order_and_lock_atomically`（触发器使 `order_item` 插入失败 → 无订单、无 lock 流水、余额不变；恢复后同 nonce 重试成功）；`ord_e_27_cancel_release_atomic_with_status_and_timeout_retry`（用户取消与超时取消释放失败均回滚、恢复后成功）；`ord_e_28_concurrent_timeout_cancel_and_user_cancel_release_once`（并发用户取消与超时取消竞争，每单恰一条取消日志与一次 unlock、无孤儿）；`ord_e_29_client_timeout_aborted_creates_leave_no_orphan_lock_and_pool_recovers`（`pg_sleep` 触发器 + 40ms 客户端超时并发 12 → 无孤儿锁定、锁定余额与订单一致、连接池恢复）；`mkt_order_concurrent_create_real_gateway_with_pool_five_no_pool_timeout`（池上限 5、20 并发真实内部报价下单全部成功、无池超时）。

**D. 支付后 10 营销入账/佣金快照：持久任务 + 退避重试 + 定时补偿 + 可观测**

- 新迁移：[20261226230000_order_side_effect_task.up.sql](migrations/20261226230000_order_side_effect_task.up.sql) / [down.sql](migrations/20261226230000_order_side_effect_task.down.sql)。新表 `order_side_effect_task`：`id`、`order_id`（FK `orders`）、`order_no`、`task_type`（`marketing_paid` / `commission_snapshot`）、`status`（`pending` / `completed`）、`attempts`、`next_retry_at`、`last_error`、`payload`、`created_at/updated_at/completed_at`，唯一约束 `(order_no, task_type)`，索引 `(status, next_retry_at, id)`。回滚删除索引与表，不影响订单主表；与订单迁移一并验证 up → down → up。
- **落任务**：`pending_pay` 支付成功事务内 `ensure_side_effect_tasks_on(&mut tx, ...)` 写入两项任务（`ON CONFLICT DO NOTHING`），随订单置已支付一起提交；提交后 `drive_paid_side_effects` 立即执行（幂等重放也会补齐任务并驱动）。
- **执行与重试**：`marketing.paid`（幂等键 `paid:{order_no}`）与 `commission.snapshot`（`snapshot:{order_no}`）每次驱动最多 3 次（`RETRY_ATTEMPTS`）尝试；成功在短事务内回写订单 `point_awarded` 或 `l1_bps/l1_amount/l2_bps/l2_amount`，同时任务置 `completed`、`completed_at`、清空 `last_error`；失败累计 `attempts`、按 `30s × 2^(min(attempts,6)-1)`（上限 1800s）设置 `next_retry_at`、写 `last_error`（500 字截断）、保持 `pending`，记录 `order_anomaly`（`marketing_paid_failed` / `commission_snapshot_failed`）与 error 告警日志，并写订单日志 `side_effect_failed`、回调响应携带 `anomaly=side_effect_failed`。
- **补偿 worker**：`OrderService::process_side_effect_compensations(now)` 扫描 `status='pending' AND next_retry_at <= now`（`ORDER BY id LIMIT 50`）逐项重试，返回 `SideEffectCompensationResult { processed, succeeded, failed }`；若订单已非已支付则关闭任务（`order_not_paid`）。[shop-api.rs](crates/api/src/bin/shop-api.rs) 每 10s 触发一次，失败/异常记录 error 日志。
- 用例：`ord_e_25_marketing_paid_failure_creates_retry_task_and_recovers`（`FakeMarketingState::set_paid_failing(true)` 注入失败 → 支付回调成功且同事务扣减、`marketing_paid` 保持 `pending` 且 `attempts>=1`、`commission_snapshot` 完成、异常/告警落库；恢复后以 `now+120s` 执行补偿 `processed=1/succeeded=1`、营销入账恰一次、积分回写、任务完成，再次扫描 `processed=0`）。

### 18.3 兼容性与边界

- 零新增外部依赖与密钥；未改冻结文档（`docs/product/`）、未改 06 压测脚本、未触碰 1224/1221，未做发布。
- 支付回调仍以微信重复通知作为扣减失败时的重试来源（整体回滚后返回非 2xx）；若微信重试窗口耗尽仍失败，保留 `inventory_deduct_failed` 异常供对账处理。
- 支付后副作用任务为「至少一次」驱动、下游按幂等键去重（`paid:{order_no}` / `snapshot:{order_no}`）；`completed` 后不再扫描。
- 历史压测库遗留（55/17/81 三批数据）属旧版本中止窗口产物，本次修复不自动改写历史数据，需运维按对账流程处理（已记入 [PROJECT.md](PROJECT.md) §7 待决策）。
- 压测阶段未部署 Redis（缓存/限流未接入该链路）、压测器与支付签名同机争用 4 vCPU 属压测环境限制，本次未改动（记入 [PROJECT.md](PROJECT.md) §7）。

### 18.4 验证与证据（2026-12-26，本地隔离环境）

- **静态检查**：`cargo fmt --all -- --check` 通过；`cargo clippy --workspace --all-targets -- -D warnings` 通过。
- **工作区测试**：`cargo test --workspace -- --test-threads=4`（本地 PostgreSQL 17.12 `127.0.0.1:55433/hope_test`，隔离 schema）**466 项全部通过、0 失败**（既有 457 项零回退 + 新增 `ord_e_24`..`ord_e_29` 6 项 + `mkt_order_concurrent_create_real_gateway_with_pool_five_no_pool_timeout` 1 项 + `db::tests::default_pool_bounds_are_reasonable` 1 项 + OBS-PERF-05 广告并发回归 1 项，见 §18.5；`order_migration_up_down_is_reversible` 已同步覆盖新增迁移回退顺序）。
- **前端 e2e**：隔离库 `hope_e2e03`（最新迁移 + 种子超管 + `e2e/seed-demo.mjs` + 经 05 真实上传流程写入 8 张 800×800 PNG 素材 + 本地 OSS 替身 + `WECHAT_ADAPTER/PAY/COMMISSION/DISTRIBUTION_WECHAT=mock` + `MARKETING_ADAPTER=internal`，后端二进制含 §18.5 修复后的全部改动）执行 `npm run test:e2e`：**186 项全部通过（passed=186, failed=0，EXIT=0）**，零回退；e2e 期间后端日志无 `pool timed out` / `database error` / panic。
- **压测复现（06 脚本 `read_test.js` / `write_test.js` / `reconcile.py`，未修改脚本）**：本地独立 PG 17 库 `hope_perf`，debug 构建 `shop-api`，**`DATABASE_MAX_CONNECTIONS=5` + 默认 `DATABASE_ACQUIRE_TIMEOUT_SECS=3`**（不放大连接池），每项 5s 预热 + 15s 稳态、`ABORT=1`（错误率 ≥5% 或 P95 ≥5s 中止）：
  - 读 100 并发稳态：12,990 次 / 15.11s = 859.5 QPS，错误 0，P95 8.08ms / P99 20.64ms / max 94.23ms（预热 3,402 次 0 错误）。
  - 读 300 并发稳态：23,895 次 / 15.20s = 1,572.5 QPS，错误 0，P95 265.13ms / P99 345.11ms / max 744.53ms（预热 7,412 次 0 错误）。
  - 写 100 并发稳态：2,190/2,190 链成功（141.2 链/s），错误率 0，链 P95 521ms / P99 563ms，下单 P95 240.14ms、回调 P95 287.36ms（预热 712/712）。
  - 写 300 并发稳态：2,323/2,323 链成功（143.1 链/s），错误率 0，链 P95 1,930.9ms / P99 1,999ms，下单 P95 937.66ms、回调 P95 1,104.81ms（预热 874/874）。
  - 服务日志 `pool timed out` = 0、ERROR/WARN = 0；06 `reconcile.py` 输出 `{"passed": true, "failures": [], "checks": 28}`，其中 `paid_orders_missing_deduct=0`、`order_ledger_docs_without_order=0`、`paid_orders_missing_marketing_side_effect=0`、`open_anomalies_total=0`、`inventory_release_failed_anomalies=0`，三类不一致均为 0。
  - 说明：debug 构建在本地单机（4 vCPU，压测器与签名同机）下吞吐低于发布版基线；本轮目标是验证「小连接池 100/300 并发不再池超时、三类不一致为 0」，不是容量达标结论；连接池上限 10/硬上限 64 与生产数据库连接数配比另按部署规格核定。

### 18.5 05 复核收尾（OBS-PERF-05：营销广告后台同事务复用连接）

- **复核发现**：05 独立复核在 `main = 41acea0` 上发现 [ads.rs](crates/infra/src/marketing/ads.rs) 的 `admin_create_ad` / `admin_update_ad` 在已开启事务内调用 `sync_ad_refs` → `self.assets.sync_references`（生产为 `SqlAssetGateway` → `AssetService::sync_references`）另开事务；池=5、20 并发 + 0.5s 素材引用延迟实测 15/20 返回 503/500、15 次 `pool timed out`（数据一致但后台配置不可用，属后台配置路径、非压测热路径）。
- **修复**：新增 `MarketingService::sync_ad_refs_on(&mut PgConnection, ...)`；真实 05 路径（`realtime_assets` 已注入）在调用方事务内调用 `AssetService::sync_references_on(&mut tx, "marketing", "ad", ...)`，与 `ad_config` 插入/更新及素材引用计数同事务原子提交/回滚，失败或提交失败不再另取连接补偿；仅未注入 `realtime_assets` 的测试替身路径（`FakeAssets`）保留 `sync_ad_refs` 内存补偿。`MarketingService::with_realtime_assets` 注释同步补充弹窗广告。
- **测试环境对齐**：[common/mod.rs](crates/api/tests/common/mod.rs) 的 `TestEnv` 连接池显式设置 `.acquire_timeout(3s)`，与生产默认 `DATABASE_ACQUIRE_TIMEOUT_SECS=3` 对齐（此前沿用 sqlx 默认 30s，掩盖了连接池排队超时）；`use_real_assets` 模式下将 `MarketingService` 的 `assets` 网关设为 `SqlAssetGateway`（与 `state.rs` 生产接线一致），使 `resolve_assets_required` 走真实 `asset` 表，旧嵌套实现在测试中可复现池等待。
- **回归用例**（[marketing_tests.rs](crates/api/tests/marketing_tests.rs)，测试池上限 5 + 3s 获取超时 + 25s 级整体超时保护）：
  - `mkt_ad_concurrent_pool_five_independent_assets_no_nesting_timeout`：20 个独立素材、20 并发（10 条 `POST /admin/marketing/ads` 创建各自素材 + 10 条 `PATCH /admin/marketing/ads/{id}` 标题更新各自基线广告）→ 20/20 成功、0 池超时；断言 20 条广告、20 条引用、20 个素材 `ref_count` 均为 1、无孤儿引用、标题更新不改变素材引用。旧嵌套取池实现会在 5 连接上互等至 3s 超时失败，此用例为 OBS-PERF-05 的通过断言。
  - `mkt_ad_concurrent_pool_five_shared_asset_50ms_delay_no_timeout`：共享同一素材 A + `asset_reference` BEFORE INSERT 触发器注入 **50ms**（贴近真实毫秒级）引用延迟，20 并发（10 条创建引用 A + 10 条更新基线广告 A→B）→ 20/20 成功；断言 11 条广告、11 条引用、基线引用指向 B、`ref_count(A,B)=(10,1)`、无孤儿/重复。此用例为共享素材场景的通过断言。
  - `mkt_ad_concurrent_pool_five_shared_asset_500ms_extreme_delay_keeps_data_consistent`：共享素材 + **0.5s 极端延迟**（OBS-PERF-08 场景）**不作为 20/20 通过条件**；仅断言失败请求全部为 5xx 非 2xx、成功返回的广告 id 集合与库内 `ad_config` 一致、失败事务整体回滚、引用行数与素材 `ref_count` 等于成功数、无孤儿引用/脏数据，且至少首个请求成功。
- **OBS-PERF-08 边界口径（已知边界，按此接受）**：05 定向复验在 `main = 17e172d`（嵌套取池修复后）发现：20 并发共用同一素材 + 注入 0.5s 异常慢依赖 + 池上限 5 + 默认 3s 获取超时下仅 13/20 成功，其余返回非 2xx/`pool timed out`，但数据整体回滚、无脏数据；根因是 `AssetService::sync_references_on` 对共享素材行 `FOR UPDATE` 串行持锁导致连接排队，并非嵌套取池。**决定不改锁粒度，按已知边界接受**：仅影响后台广告配置路径（非压测/交易热路径），事务原子且数据一致；生产部署须按 PostgreSQL 连接预算同时配置 `DATABASE_MAX_CONNECTIONS` 与 `DATABASE_ACQUIRE_TIMEOUT_SECS`（连接上限与获取超时需共同覆盖慢依赖排队），若后台广告并发配置成为高频场景再评估锁粒度或去共享行化。
- **本轮验证（2026-12-26）**：`cargo fmt --all -- --check` 通过；`cargo clippy --workspace --all-targets -- -D warnings` 通过；`cargo test --workspace -- --test-threads=4` **468 项通过、0 失败**（上一轮 466 项中将原广告并发用例拆分为 3 条，净增 2 条：独立素材、50ms 共享素材、0.5s 极端延迟一致性）；`npm run test:e2e`（最新 `shop-api` 二进制，隔离库 `hope_e2e03` 重新迁移 14 条 + 种子超管 + `seed-demo` + 05 真实上传 8 张素材 + 本地 OSS 替身）**186/186 通过（passed=186, failed=0, EXIT=0）**，e2e 期间后端无 `pool timed out`/`database error`/panic；`QUALITY.md` 已按共享目录 05 复核文档原样覆盖入库（sha256 `26c91377a02c1ec6e707a33e1777808fdfee67683a99e17efee130f11a07f5ae`，单独提交；其中 OBS-PERF-05 状态保持 05 所写「嵌套取池已修复、整体待定」，由 05 后续关闭）；未改冻结文档、未碰 1224/1221、未发布。遗留项与历史 55/17/81 运维对账口径见 [PROJECT.md](PROJECT.md) §7（PERF-01 / OBS-PERF-05 / OBS-PERF-08，不影响本轮验收）。

## 19. 操作日志元数据修复与部署安全要求（2026-12-27）

### 19.1 问题与范围

- **问题**：`SqlOperationLogGateway::record` 的 INSERT 未写 `request_id/ip/user_agent`，导致所有经该网关落库的后台成功操作日志三字段恒为 NULL；影响范围 01 商品、03 订单、04 分销、05 素材、06 装修、07 数据分析、08 库存、10 营销（如 `product.create`、`asset_group.create`、`inventory.initial_stock`、`export.create`）。
- **不在本次改动范围**：09 登录/设置日志与 02 用户后台日志（直接写入且已带三字段）、各模块失败/拒绝日志（直接写入且已带三字段）均保持原语义；不改业务逻辑、不改日志字段含义、不新增日志表、不做数据迁移、不回填历史 NULL 值。

### 19.2 实现口径

- **请求上下文传递**：新增 `shop_infra::request_context`（Tokio task-local 保存 `RequestMeta`），由 `crates/api/src/routes.rs` 的 `build_router` 统一挂载 `request_context_middleware`（`crates/api/src/auth.rs`）。中间件对每个 HTTP 请求解析一次 `RequestMeta`：
  - `x-request-id` 缺失、空串或纯空白时一律生成新 id（合法值 trim 后截断 40 保持原值），中间件**无条件**将解析结果回填请求头并回写响应头 `x-request-id`，保证同请求内后续 `request_meta(&headers)`（含 02/09 直写路径）与统一网关读取同一个值，日志 `request_id` 与响应头一致。
  - `ip/user_agent` 解析：`x-forwarded-for` 首项（多级代理取网关覆盖后的客户端值）/ `x-real-ip` / socket 地址回退（无 socket 上下文时 `127.0.0.1`），支持 IPv4 带端口、IPv6 带/不带方括号与 zone，非法头回退 socket IP 并记一次 WARN（详见 §21.4）；UA 截断 255，不改变原字段含义。
  - 异步任务内通过 `scope_request_meta(meta, future)` 绑定，请求结束自动恢复，不跨请求泄漏；定时任务、后台 worker 等无请求上下文场景读取为 `None`，日志三字段保持 NULL。
- **统一网关落库**：`SqlOperationLogGateway::record` 从 `current_request_meta()` 读取上下文，按与 09 直接写入一致的口径写入 `operation_log.request_id`（截断 40）、`ip`（校验为合法 IP 后绑定 `$::inet`）、`user_agent`（截断 255）。该网关是 01/03/04/05/06/07/08/10 成功日志的统一出口，因此一次改动覆盖上述 8 个模块；失败/拒绝日志与 02/09 的直接写入路径未改。
- **测试支撑**：`crates/api/tests/common/mod.rs` 新增 `TestEnv::new_with_sql_logs()`（01/05/08 使用真实 `SqlOperationLogGateway` + 真实库存/素材联调），用于验证实际落库列值。

### 19.3 集成断言与验证证据

- 新增 `crates/api/tests/operation_log_metadata_tests.rs`（3 项）：
  - `operation_log_success_metadata_from_request`：携带自定义 `x-forwarded-for` / `user-agent` / `x-request-id` 请求并断言响应头回写一致；验证 `product.create`、`inventory.initial_stock`（同请求链路）、`asset_group.create`、`export.create` 四条成功日志的 `ip/user_agent/request_id` 非空且与请求一致。
  - `operation_log_failure_and_existing_02_09_behavior_unchanged`：验证 07 无权限导出 403 的失败日志（`result=0, error_code=FORBIDDEN`）三字段仍直接写入；09 `account.create` 与 02 `user.disable` 成功日志三字段保持、手机号仍脱敏（`139****2222`，不含明文）。
  - `request_id_backfill_consistent_for_empty_whitespace_missing_and_valid`（D-R4-01 回归）：对 09 `account.create` 分别发送不发送、空串 `""`、纯空白 `"   "`、合法 id 四种 `x-request-id`，断言响应头非空且日志 `request_id` 与响应头一致（合法 id 保持原值）；同时回归非法 IP 兜底 `127.0.0.1` 与 `request_id` 截断 40、`user_agent` 截断 255。
- 全量验收（2026-12-27，本地 PostgreSQL 17）：`cargo fmt --all -- --check` 通过；`cargo clippy --workspace --all-targets -- -D warnings` 通过；`cargo test --workspace` **470 项通过、0 失败**（原 468 + 新增 2）；`npm run test:e2e` **186/186 通过（EXIT=0）**。e2e 隔离库 `operation_log` 复核：成功日志 504/504 三字段非空（01/02/03/04/05/06/07/08/09/10 全模块），失败日志 44/44 三字段非空。
- D-R4-01 修复复验（2026-12-27，本地隔离 PostgreSQL 17）：`cargo fmt --all -- --check` 通过；`cargo clippy --workspace --all-targets -- -D warnings` 通过；`cargo test --workspace` **475 项通过、0 失败**（新增 D-R4-01 回归 1 项）；`npm run test:e2e` **186/186 通过（EXIT=0）**。

### 19.4 部署与安全要求（本轮不改代码）

- **`X-Forwarded-For` 策略（负责人已决定）**：生产部署的网关（Nginx/SLB/API Gateway）必须**强制剥离并覆盖**客户端传入的 `X-Forwarded-For`、`X-Real-IP`，再写入真实客户端地址；应用层只信任网关传入值。无网关直连时，兜底方案为应用只取 socket IP，或维护可信代理白名单后仅对白名单代理采信转发头；网关强制覆盖仍作为部署配置与上线检查项执行。应用层解析修复（IPv6/方括号/端口/zone、非法回退 socket IP 并记一次警告）见 §21.4。
- **操作日志账号权限**：延续 §11.1 约定，应用 DML 账号建议 `REVOKE UPDATE, DELETE, TRUNCATE ON operation_log`，迁移账号与应用账号分离。
- **历史数据**：历史成功日志的 NULL 三字段与历史压测脏数据（55 笔已支付未扣减、17 笔无主锁定、81 笔缺营销入账、2 笔历史 pending 退款）按负责人决定**不删除、不写迁移改写、保留原样**，需要时由运维按对账流程处理，详见 [PROJECT.md](PROJECT.md) §7。

## 20. CI 依赖漏洞扫描与 SBOM 门禁（2026-12-27）

### 20.1 位置与触发

- [.github/workflows/ci.yml](.github/workflows/ci.yml) 新增独立并行 job `security`（name `dependency-security`），与原 `rust` job（fmt/clippy/migrate/test）并行，不改变原 4 步、不设置 `needs` 依赖；`push`/`pull_request` 到 `main` 均执行，`timeout-minutes: 20`。
- 实现脚本：[.github/scripts/security_gate.py](.github/scripts/security_gate.py)；npm 存量高危豁免清单：[.github/security/npm-audit-baseline.json](.github/security/npm-audit-baseline.json)。不触碰 `crates/`、`admin-web/`、`miniprogram/`、`migrations/` 与冻结文档。

### 20.2 扫描项与固定版本

- Rust：`cargo-audit v0.23.0`（RustSec 预编译包，工作流校验 SHA256 `b77993532b253fcbf550996d7716465ec3d734d4e74e7f87bfb65a19add0fb59`），运行时拉取/更新 `rustsec/advisory-db`（默认 GitHub 源），扫描根 `Cargo.lock`。
- npm：`npm audit --json --audit-level=high --registry=https://registry.npmjs.org`（Node 22 / npm 10，覆盖根 `workspaces`：`admin-web`、`miniprogram`）。**必须显式使用官方 registry**：npmmirror 未实现 `/-/npm/v1/security/audits/quick`，返回 404。
- 漏洞分级：Rust 使用 `cvss==3.6` 对 advisory 的 CVSS v2/v3/v4 向量计算 base score 与等级；npm 使用 audit 返回的 severity。
- SBOM：`cargo-cyclonedx 0.5.10`（预编译包，工作流校验 SHA256 `2e4ef64a53c0a38d4b7d805c593b5f47ecd29821e98d81e484d03abaa0edb95f`，`--spec-version 1.5 --override-filename sbom`）为 `crates/{api,domain,infra}` 生成 CycloneDX 1.5 JSON；`npm sbom --sbom-format=cyclonedx --package-lock-only` 生成根 workspaces 的 CycloneDX 1.5 JSON（无需 `npm ci`）。

### 20.3 分级与阻断口径

- 阻断合并：`critical` / `high`；Rust advisory 缺少 CVSS 向量或解析失败按 `unknown` 保守阻断。
- 只报告不阻断：`medium`/`moderate`/`low`/`info`；`cargo-audit` 的 `unmaintained`/`unsound`/`notice` 告警只报告。
- npm 存量豁免：当前 `main` 已有 3 critical + 2 high 个脆弱包（去重后 5 critical + 3 high 共 8 个 GHSA，含生产依赖 `vue@3.5.13` 的 high XSS 公告）登记于 `.github/security/npm-audit-baseline.json`，仅豁免清单内 GHSA；新出现未登记的 high/critical 一律阻断。修复依赖升级后应删除对应条目；`review_by` 过期仅打印告警、不自动失败。Rust 当前无 high/critical，不设豁免清单。
- 脚本退出码：`0` 通过；`2` 阻断（未豁免 high/critical/unknown）；`3` 扫描未执行或结果不可判定（漏洞库/registry 不可达、输出缺失或损坏、基线配置无效）。

### 20.4 「未执行」与「通过」的区分

- 日志固定输出 `SCAN_STATUS: EXECUTED` 或 `SCAN_STATUS: NOT_EXECUTED`，并输出漏洞清单、包级/公告级数量与 `RESULT: PASS/BLOCK/FAIL`。
- Rust：`cargo-audit` 无输出、JSON 无法解析、或缺少 `database.advisory-count` / `lockfile.dependency-count` / `vulnerabilities.list` 时判 `NOT_EXECUTED`（exit 3），绝不按 0 漏洞通过；`cargo-audit` 自身退出码记录在 `security-reports/rust-audit.exit`，是否阻断由脚本按分级判定（cargo-audit 发现任意漏洞即返回 1，不能直接作为门禁退出码）。
- npm：JSON 缺少 `metadata.vulnerabilities`/`vulnerabilities`，或返回 `{message, error}`（registry 不可达/404）时判 `NOT_EXECUTED`（exit 3）；`npm audit` 发现任意 high 即返回 1，是否阻断由脚本按分级与基线判定。
- SBOM：校验每个 `*.cdx.json` 的 `bomFormat=CycloneDX`、`specVersion`、`components` 非空；任一缺失/无效则 `SBOM_STATUS: FAILED` 并失败。

### 20.5 构建产物

- `actions/upload-artifact@v4`（`if: always()`，`if-no-files-found: error`，保留 90 天）上传 artifact `dependency-security-sbom`：`sbom/rust-{api,domain,infra}.cdx.json`、`sbom/npm.cdx.json`、`security-reports/`（原始 audit JSON、stderr、退出码、门禁报告 JSON、SBOM 报告 JSON）。

### 20.6 本地验证与当前基线（2026-12-27 沙箱实测）

- 网络：GitHub `rustsec/advisory-db` 可达（`cargo-audit 0.23.0` 拉取成功，`advisory-count=1691`，`last-updated=2026-12-27T01:01:15+01:00`）；`registry.npmjs.org` 可达且审计接口正常；`registry.npmmirror.com` 的 audit 接口返回 404（开发机默认镜像不可用）。
- Rust 实跑：274 个依赖，**high=0 / critical=0，medium=2**（`RUSTSEC-2026-0459 libsqlite3-sys` CVSS 6.8；`RUSTSEC-2023-0071 rsa` CVSS 5.9），另有 1 条 `unmaintained` 告警（`RUSTSEC-2026-0543 chrono`）；门禁结论 PASS。
- npm 实跑：20 个脆弱包（**critical=3 / high=2 / moderate=13 / low=2**），去重 30 条公告（critical=5 / high=3 / moderate=18 / low=4），8 条 high/critical 全部命中基线，`new_blocking=0`；中低危 22 条仅报告；门禁结论 PASS（存量债务见 20.3）。
- 未执行/阻断分支已本地验证：Rust 空输出（模拟漏洞库不可达）→ `NOT_EXECUTED` exit 3；npm 不可达/镜像 404 JSON → `NOT_EXECUTED` exit 3；空基线 → 8 条 high/critical 触发 `BLOCK` exit 2；Rust 模拟 CVSS 9.8 与无 CVSS → `BLOCK` exit 2；SBOM 缺失 → exit 1。
- 限制：`npm audit` 依赖 registry 审计接口，`cargo audit` 依赖 GitHub 上的 RustSec 漏洞库；在无外网/自建 runner 环境需放行 `github.com`、`registry.npmjs.org` 或配置代理，否则门禁按「未执行」失败（不会静默通过）。SBOM 为依赖清单快照，不包含构建产物签名与 VEX；存量高危/中危漏洞需独立依赖升级任务修复。

## 21. 发布前 P0 后端修复：生产严格配置校验、密钥兜底移除与审计 IP 解析（2026-12-27）

### 21.1 范围与行为

- **适配器生产强制 + 启动 fail-fast**：`APP_ENV` 白名单仅 `development` / `test` / `production`（未设置或空值按 `development` 处理）；其他值（如拼写 `prod`、`staging`）启动即失败并列出合法值。`production` 下 `WECHAT_ADAPTER` / `WECHAT_PAY_ADAPTER` / `MARKETING_ADAPTER` / `DISTRIBUTION_WECHAT_ADAPTER` 任一为 `mock`（大小写不敏感）启动直接失败并逐项打印变量名；库内 mock 门禁同步收紧为「仅 `development`/`test` 允许，`production` 与非法 `APP_ENV` 一律禁止」。
- **启动期必需配置校验**：`production` 启动时在连接数据库前执行校验，缺失/非法项一次性汇总输出到 stderr 并 `exit 1`，不再等到具体接口调用时才返回 503；`APP_ENV` 非法单独立即失败。
- **非生产兼容**：未设置 `APP_ENV` 或 `APP_ENV=development`/`test` 时不执行生产必需变量校验，保持既有开发/测试/e2e 行为（含 mock 适配器与开发兜底密钥）。

### 21.2 部署前置校验（`APP_ENV=production` 必需变量与失败行为）

实现位置：`crates/infra/src/config.rs`（`validate_startup_from_env` / `AppEnv`），由 `crates/api/src/bin/shop-api.rs` 在 dotenv、tracing 初始化之后、读取 `DATABASE_URL` 与建立连接池之前调用。

| 变量 | 生产要求 | 校验规则与失败行为 |
| --- | --- | --- |
| `APP_ENV` | 必填 | 白名单 `development`/`test`/`production`（未设置/空值按 `development`）；其他值启动失败并列出合法值 |
| `WECHAT_ADAPTER` / `WECHAT_PAY_ADAPTER` / `MARKETING_ADAPTER` / `DISTRIBUTION_WECHAT_ADAPTER` | 不得为 `mock` | 任一为 `mock`（忽略大小写）启动失败并打印对应变量名 |
| `DATABASE_URL` | 必填 | 以 `postgres://` 或 `postgresql://` 开头且可被 `PgConnectOptions` 解析，拒绝占位符 |
| `PHONE_ENCRYPTION_KEY` | 必填 | 64 位 hex 或 base64 编码的 32 字节，拒绝占位符；缺失/非法启动失败，不回退代码内 dev 常量 |
| `SERVICE_API_TOKEN` | 必填 | 至少 8 位、不含空白/控制字符/占位符 |
| `ANALYTICS_EXPORT_SIGNING_SECRET` | 必填 | 至少 8 位、不含空白/控制字符/占位符；不回退 `SERVICE_API_TOKEN` 或 dev 常量 |
| `WECHAT_APP_ID` | 必填 | 以 `wx` 开头、至少 8 位、仅字母数字 |
| `WECHAT_APP_SECRET` | 必填 | 至少 8 位、不含空白/控制字符/占位符 |
| `WECHAT_PAY_MCH_ID` | 必填 | 至少 6 位纯数字 |
| `WECHAT_PAY_API_V3_KEY` | 必填 | 32 字节 ASCII、不含空白/控制字符 |
| `WECHAT_PAY_MCH_SERIAL_NO` | 必填 | 至少 4 位、不含空白/控制字符/占位符 |
| `WECHAT_PAY_PRIVATE_KEY` | 必填 | 含 `PRIVATE KEY` 的 PEM 内容（支持 `\n` 转义）或可读 PEM 文件路径 |
| `WECHAT_PAY_PLATFORM_PUBLIC_KEY` | 必填 | 含 `PUBLIC KEY` 的 PEM 内容（支持 `\n` 转义）或可读 PEM 文件路径 |
| `WECHAT_PAY_NOTIFY_URL` | 必填 | 合法 `http`/`https` URL |
| `OSS_ENDPOINT` | 必填 | 合法 `http`/`https` URL |
| `OSS_BUCKET` | 必填 | 3–63 位，仅字母数字、`-`、`_`、`.` |
| `OSS_ACCESS_KEY_ID` | 必填 | 至少 8 位、不含空白/控制字符/占位符 |
| `OSS_ACCESS_KEY_SECRET` | 必填 | 至少 8 位、不含空白/控制字符/占位符 |
| `OSS_PUBLIC_BASE_URL` | 可选 | 若配置须为合法 `http`/`https` URL，否则启动失败 |
| `REDIS_URL` | 必填（生产启用缓存） | 合法 `redis://[user:password@]host[:port][/db]`；缺失/非法启动失败 |

- 非必需（有代码默认值或可选）：`DATABASE_MAX_CONNECTIONS`（10，clamp 1–64）、`DATABASE_ACQUIRE_TIMEOUT_SECS`（3，clamp 1–30）、`DATABASE_CONNECT_TIMEOUT_SECS`（5，clamp 1–30）、`WECHAT_PAY_APP_ID`（缺省回退 `WECHAT_APP_ID`）、`WECHAT_API_BASE`、`WECHAT_PAY_API_BASE`、`MARKETING_API_BASE`、`COMMISSION_API_BASE`、`*_REQUEST_TIMEOUT_SECS`、`PASSWORD_HASH_*`、`ANALYTICS_CAL_VERSION`、`ANALYTICS_QUERY_TIMEOUT_MS`、`SHARE_LINK_BASE`、`OSS_REQUEST_TIMEOUT_SECS`、`COMMISSION_ADAPTER`。
- 失败输出示例（实测见 §21.6）：`生产环境启动配置校验失败（共 N 项）：` 后逐行列出变量名与原因，进程退出码 1。
- **§22 平台参数变更（2026-12-27）**：`WECHAT_APP_ID`、`WECHAT_APP_SECRET`、`WECHAT_PAY_MCH_ID`、`WECHAT_PAY_MCH_SERIAL_NO`、`WECHAT_PAY_PRIVATE_KEY`、`WECHAT_PAY_API_V3_KEY`、`WECHAT_PAY_PLATFORM_PUBLIC_KEY`、`WECHAT_PAY_NOTIFY_URL`、`SHARE_LINK_BASE` 不再在连库前强制必填与按 env 格式拦截，改为连库后「env 或库内任一存在即可」（格式由保存强校验与自检拦截）；新增连库前必填 `CONFIG_ENCRYPTION_KEY`（64 位 hex 或 base64 的 32 字节）。完整口径见 §22.6。

### 21.3 密钥开发兜底移除与旧数据不可换钥风险

- **生产**：`PHONE_ENCRYPTION_KEY` 与 `ANALYTICS_EXPORT_SIGNING_SECRET` 必须显式提供；除启动校验外，`phone_key_from_env()` 与 `AnalyticsServiceDeps::from_env()` 在 `production` 下也禁止回退代码内 dev 常量（缺失/非法直接 panic 兜底，正常启动路径先由 §21.2 拦截）。
- **非生产**：保留既有默认值（`PHONE_ENCRYPTION_KEY` 缺失时使用开发兜底种子 SHA-256；`ANALYTICS_EXPORT_SIGNING_SECRET` 缺失时依次回退 `SERVICE_API_TOKEN` 与 `analytics-export-signing-secret` dev 常量），但每次启动分别打印一条明确 WARN，包含「该密钥泄漏即数据可解密」。
- **不可换钥与迁移风险（不提供重加密工具）**：已有 `phone_cipher` 若由旧开发兜底密钥加密，切换 `PHONE_ENCRYPTION_KEY` 后旧密文无法解密（手机号检索虽走 `phone_hash`，但密文解密/展示会失败）；本期不做重加密工具或双密钥兼容，生产启用正式密钥前须先确认存量数据策略（新库直接使用正式密钥，或另行评估离线重加密方案），**禁止在已有密文数据上直接轮换密钥**。变更 `ANALYTICS_EXPORT_SIGNING_SECRET` 会使既有导出签名 URL 立即失效（重新生成即可）。

### 21.4 审计 IP 解析（IPv6 / 端口 / zone / socket 回退）

- **解析顺序**：`X-Forwarded-For` 逗号分隔首项（多级代理时取网关覆盖后的客户端值）；首项为空或头缺失则忽略该头，继续按 `X-Real-IP` → socket 地址（`ConnectInfo<SocketAddr>`；无 socket 上下文的测试/非 HTTP 调用回退 `127.0.0.1`）回退。
- **支持形态**：IPv4、`IPv4:port`、IPv6、`[IPv6]`、`[IPv6]:port`、含 zone 的 IPv6（`fe80::1%eth0`、`[fe80::1%eth0]:8080`）；输出统一为不带端口与 zone 的规范 IP（兼容 `operation_log.ip inet`）。
- **非法回退与告警**：转发头首项非空但无法解析时回退 socket IP（不再尝试 `X-Real-IP`）并记录一次 WARN（`invalid client IP header; falling back to socket IP`，值截断 64 字符）；请求内后续 `request_meta(&headers)` 复用中间件已解析的 `RequestMeta`，不重复告警、不出现网关路径与 02/09 直写路径 IP 不一致。
- **部署配合**：`shop-api` 通过 `into_make_service_with_connect_info::<SocketAddr>()` 暴露 socket 地址；生产网关仍须按 §19.4 强制剥离并覆盖客户端传入的 `X-Forwarded-For`/`X-Real-IP`。

### 21.5 部署前置事项引用（不新增分册）

- **迁移账号与应用账号分离**：`MIGRATION_DATABASE_URL` 仅 `migrate` 使用；应用账号仅 DML。`migrate` 不自动执行应用账号授权，部署时须手工执行：`REVOKE CREATE ON SCHEMA public FROM PUBLIC; GRANT CONNECT ON DATABASE <db> TO <app_user>; GRANT USAGE ON SCHEMA public TO <app_user>; GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO <app_user>; REVOKE UPDATE, DELETE, TRUNCATE ON operation_log FROM <app_user>; GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO <app_user>;`（沿用 §11.1、§16.1 口径）。
- **4 条不可逆迁移（发布预检口径；生产回退前须备份并单独审批，勿直接执行 down）**：
  1. `20261225160000_order_doc_no_sequences`：down 将 `order_doc_seq` 同步到已落库最大单号后删除序列，已消耗未落库序号丢失，重新 up 可能复用单号。
  2. `20261225170000_order_anomaly_cancelled_paid_idem`：up 将历史重复 `transaction_id` 置空且不回填，down 仅删除索引，原值不可恢复。
  3. `20261225210000_relax_coupon_instance_expired_used_check`：down 会清理 `expired` 券的 `used_order_no/used_at` 后恢复旧约束，核销痕迹仅剩退款记录。
  4. `20261226230000_order_side_effect_task`：down 删除 `order_side_effect_task`，存在 `pending` 副作用任务时会丢失待补偿的营销入账/佣金快照任务。
- 其余模块迁移的 down 会 `DROP` 对应模块表，生产回退前同样须备份；各模块表/迁移/回滚细节见 §3.1、§9.1、§10.1、§11.1、§12.1、§13.1、§14.1、§15.1、§16.1、§17.3、§18.2。

### 21.6 测试与证据（2026-12-27，本地隔离环境）

- 静态检查：`cargo fmt --all -- --check` 通过；`cargo clippy --workspace --all-targets -- -D warnings` 通过。
- 工作区测试：`cargo test --workspace` **498 项通过、0 失败**（基线 475 项零回退 + 新增 23 项：`config::tests` 8 项、`auth::tests` IP 解析 9 项、`config_startup_tests` 独立进程 6 项）。
- 前端 e2e：`npm run test:e2e` **186 项通过、0 失败（EXIT=0）**（隔离库 `hope_p0_e2e` + 种子超管 + `seed-demo` + 真实 05 上传 8 张素材 + 本地 OSS 替身 + `APP_ENV=development` 与 mock 适配器；未影响开发/测试/e2e 行为）。
- 「生产模式故意配错」实测输出摘要：
  - `APP_ENV=prod` → `APP_ENV=prod 非法：合法值仅为 development / test / production（未设置或空值按 development 处理）`，exit 1。
  - `APP_ENV=production` 且未提供必需变量 → `生产环境启动配置校验失败（共 17 项）`，逐项列出 `DATABASE_URL`、`PHONE_ENCRYPTION_KEY`、`SERVICE_API_TOKEN`、`ANALYTICS_EXPORT_SIGNING_SECRET`、`WECHAT_*`、`OSS_*`、`REDIS_URL` 等 17 项，exit 1。
  - `APP_ENV=production` + 其余配置齐全 + `WECHAT_PAY_ADAPTER=mock`、`MARKETING_ADAPTER=mock` → `生产环境启动配置校验失败（共 2 项）：生产环境禁止使用 mock 适配器：WECHAT_PAY_ADAPTER=mock…；MARKETING_ADAPTER=mock…`，exit 1。

---

## 22. 09 设置 · 平台参数模块（2026-12-27）

依据负责人 2026-12-27 决策：读写权限分离（读 `platform:read`、写仅超管 `is_super = 1`）；先保存（强校验 + 热生效）后自动本地自检，三组整组原子提交、失败整组回滚；库优先、env 兜底并返回来源（`db` / `env` / `missing`）；解密失败直接报错不回落；平台证书 30 / 7 天预警、过期禁止保存；私钥禁止下载；审计只记字段名、来源变化与结果，不记值、掩码、指纹或 PEM。

### 22.1 数据表、索引与迁移

迁移：`20261227200000_create_platform_config_module.{up,down}.sql`（`down` 可逆：删除权限种子、索引与表）。

| 列 | 类型/约束 | 说明 |
| --- | --- | --- |
| `field` | `VARCHAR(64) PRIMARY KEY` | 平台参数字段名（规范 key，见 §22.2） |
| `group_code` | `VARCHAR(16) NOT NULL`，CHECK ∈ `miniprogram / pay / share` | 分组 |
| `cipher_text` | `TEXT NOT NULL`，CHECK 长度 > 0 | AES-256-GCM 密文（所有字段统一加密落库，格式见 §22.3） |
| `metadata` | `JSONB NOT NULL DEFAULT '{}'` | 结构化元数据：私钥 `pem_type / rsa_bits / fingerprint`；平台证书/公钥 `pem_type / serial_no / not_before / not_after / rsa_bits / fingerprint`；其他字段 `{}` |
| `version` | `INT NOT NULL DEFAULT 1`，CHECK `>= 1` | 每次更新 `+1` |
| `updated_by` / `updated_by_name` | `BIGINT` / `VARCHAR(32)` | 修改人 ID 与名称快照 |
| `created_at` / `updated_at` | `TIMESTAMPTZ NOT NULL DEFAULT now()` | 创建 / 更新时间 |

索引：`idx_platform_config_group (group_code, field)`、`idx_platform_config_updated (updated_at DESC)`。

权限种子：`permission` 新增 `platform:read`（`type = 'menu'`，父节点 `setting:menu`，`module = 'platform'`，`sort_no = 95`）；不新增 `platform:write`，写操作服务端按 `admin_user.is_super = 1` 强制。为支持授权给非超管只读角色，`load_role_permissions` / `get_role` / `save_role_permissions` / `validate_and_filter_permissions` 对 `platform:read` 单独放行（其余 `menu` 结构码仍不作为业务权限）。

审计只追加写入既有 `operation_log`（`module = 'platform'`，`object_type = 'platform_config'`），不新增审计表。

### 22.2 字段清单与接口契约（前端对接）

字段规范 key、分组与环境变量映射（`PUT`/`DELETE` 同时接受对应环境变量名大小写不敏感别名，以及 `mp.app_id` / `miniprogram.app_id`、`mp.app_secret` / `miniprogram.app_secret`、`pay.mch_id`、`pay.mch_serial_no`、`pay.private_key`、`pay.api_v3_key`、`pay.platform_cert` / `pay.platform_public_key`、`pay.notify_url`、`share.link_base` / `share.base_url` 别名，服务端统一归一化为规范 key；不接受 `share.share_link_base`）：

| 分组 `group` | 字段 `field` | 对应 env | 敏感 | 保存强校验 |
| --- | --- | --- | --- | --- |
| `miniprogram` | `wechat_app_id` | `WECHAT_APP_ID` | 否 | `wx` 开头、≥8 位、仅字母数字 |
| `miniprogram` | `wechat_app_secret` | `WECHAT_APP_SECRET` | 是 | 8–128 位可打印 ASCII，无空白/控制字符/占位符 |
| `pay` | `wechat_pay_mch_id` | `WECHAT_PAY_MCH_ID` | 否 | 恰好 10 位数字 |
| `pay` | `wechat_pay_mch_serial_no` | `WECHAT_PAY_MCH_SERIAL_NO` | 否 | 8–64 位十六进制 |
| `pay` | `wechat_pay_private_key` | `WECHAT_PAY_PRIVATE_KEY` | 是（禁止下载） | PEM（PKCS#8 / PKCS#1）可解析为 RSA 私钥，RSA ≥ 2048 位，≤8KB |
| `pay` | `wechat_pay_api_v3_key` | `WECHAT_PAY_API_V3_KEY` | 是 | 恰好 32 字节 ASCII，无空白/控制字符/占位符 |
| `pay` | `wechat_pay_platform_public_key` | `WECHAT_PAY_PLATFORM_PUBLIC_KEY` | 否（仅返回元数据） | X.509 `CERTIFICATE` 或 `PUBLIC KEY`（SPKI）/ `RSA PUBLIC KEY`（PKCS#1）可解析并可导出 SPKI，RSA ≥ 2048 位，≤16KB；证书未过期（`not_after > now`）且已生效；保存与自检同步强校验（见 §26.1），内部验签与查单统一按 SPKI 公钥使用 |
| `pay` | `wechat_pay_notify_url` | `WECHAT_PAY_NOTIFY_URL` | 否 | 必须 `https`，有主机，路径非 `/`、无 `..` / `//` / 空白，字符集合法 |
| `share` | `share_link_base` | `SHARE_LINK_BASE` | 否 | 合法 `http/https` URL，有主机，无用户信息、查询串、片段，路径为空或 `/` |

所有接口要求真实管理员会话（`Authorization: Bearer <token>`），未登录/携带 C 端 token 返回 401。

**GET `/admin/settings/platform`**（需 `platform:read`，超管旁路；每次读取从库重载并校验解密，返回最近自检结果；若尚无结果则即时本地自检）：

```json
{
  "groups": [
    {
      "group": "miniprogram",
      "label": "小程序",
      "fields": [
        {
          "field": "wechat_app_id",
          "label": "小程序 AppID",
          "group": "miniprogram",
          "sensitive": false,
          "configured": true,
          "masked": "wx****cdef",
          "source": "db",
          "version": 1,
          "updated_by_name": "系统超管",
          "updated_at": "2026-12-27T08:00:00Z"
        }
      ]
    }
  ],
  "last_self_check": {
    "checked_at": "2026-12-27T08:00:00Z",
    "overall": "pass",
    "items": [
      {
        "code": "APP_ID_FORMAT",
        "name": "AppID 格式",
        "field": "wechat_app_id",
        "status": "pass",
        "message": "AppID 格式合法"
      }
    ],
    "unverified": [
      {
        "code": "MCH_KEY_MATCH",
        "name": "商户号与私钥匹配",
        "status": "unverified",
        "message": "未验证：本地无法核验商户号与私钥是否匹配"
      }
    ]
  }
}
```

- 分组顺序固定 `miniprogram`(2 字段) / `pay`(6 字段) / `share`(1 字段)，共 9 字段。
- `source` 取值 `db` / `env` / `missing`；`configured = source ∈ {db, env}`。
- `masked`：敏感字段固定 `"********"`（不返回明文、密文、长度、指纹片段）；非敏感字段部分掩码（AppID 保留前 2 后 4；商户号前 2 后 2；序列号前 4 后 4；URL 仅保留 `scheme://host/****`）；`wechat_pay_platform_public_key`（O-PLT-04 已修复，2026-12-27）固定返回空串 `""`，不返回任何 PEM 字符（含固定首尾边界符 `--`），前端以 `configured=true` 展示「已配置」并仅展示 `metadata` 中的证书元数据，不渲染掩码字符。未配置为 `null`。
- `metadata` 仅私钥与平台证书/公钥字段返回：平台证书/公钥含 `pem_type / serial_no / not_before / not_after / rsa_bits / fingerprint / expiry_status / days_remaining`，`expiry_status ∈ valid | warn_30d | warn_7d | expired | no_expiry`；私钥仅 `pem_type / rsa_bits / fingerprint`（无任何 PEM/私钥材料）。
- `version` / `updated_by_name` / `updated_at` 仅当来源为 `db` 时返回。
- 解密失败：返回 503 `PLATFORM_SECRET_DECRYPT_FAILED`，不返回任何字段数据，不回落 env。

**PUT `/admin/settings/platform`**（仅超管；非超管 403 `SUPER_ADMIN_ONLY` 并写失败审计）——按组提交、支持部分字段（只更新提交字段，未提交字段保持原值；不强制整组必填；省略字段表示保持不变，显式空串 / 纯空白返回 400 `PLATFORM_FIELD_INVALID`（`details.rule = EMPTY_VALUE`），清空请用 DELETE）：

```json
{
  "group": "pay",
  "values": {
    "wechat_pay_mch_id": "1234567890",
    "wechat_pay_mch_serial_no": "1A2B3C4D5E6F708192A3B4C5D6E7F809",
    "wechat_pay_private_key": "-----BEGIN PRIVATE KEY-----\n...\n-----END PRIVATE KEY-----",
    "wechat_pay_api_v3_key": "0123456789abcdef0123456789abcdef",
    "wechat_pay_platform_public_key": "-----BEGIN CERTIFICATE-----\n...\n-----END CERTIFICATE-----",
    "wechat_pay_notify_url": "https://shop.example.com/mp/pay/notify"
  }
}
```

响应（`self_check` 与 `settings` 结构同上）：

```json
{
  "saved": true,
  "group": "pay",
  "updated_fields": ["wechat_pay_api_v3_key", "wechat_pay_mch_id"],
  "sources": { "wechat_pay_mch_id": "db", "wechat_pay_api_v3_key": "db" },
  "self_check": { "checked_at": "...", "overall": "pass", "items": [], "unverified": [] },
  "settings": { "groups": [], "last_self_check": {} }
}
```

- 整组原子：先完成本次提交字段的全部强校验（未知字段/跨组/格式/证书过期/大小限制），再在单个事务内 upsert + 校验全量密文可解密 + 写成功审计；强校验失败整组不落库，事务 / 切换校验失败整组回滚，不出现部分字段生效。
- 事务内 `pg_advisory_xact_lock(7122026122700)` 串行化平台参数写入；提交前从事务读取全量行并逐行解密校验（切换校验），失败回滚事务并保留旧运行时值。同组并发保存均按顺序返回 200，各自 `version + 1` 并记成功审计，无 409 冲突码。
- 提交成功后原子替换内存快照并自动执行本地自检；保存成功即热生效，无需重启；自动自检结果仅诊断展示，不撤销已提交保存（组内其他字段 `missing` 时 `self_check.overall` 可为 `fail`）；不主动失效任何已登录会话。
- 不接收 `version` 入参，不使用 `Idempotency-Key`：无 `409 VERSION_CONFLICT` / `409 PLATFORM_CONFIG_BUSY` / `PLATFORM_SELF_CHECK_FAILED` / `rolled_back`；重复提交每次生效（`version + 1`），由前端提交中禁用按钮防连点。
- 业务错误：`400 INVALID_GROUP / EMPTY_VALUES / UNKNOWN_PLATFORM_FIELD / FIELD_GROUP_MISMATCH / PLATFORM_FIELD_INVALID`（`details.rule` 标明规则，错误信息不回显提交值）、`400 PLATFORM_CERT_EXPIRED / PLATFORM_CERT_NOT_YET_VALID / PLATFORM_FILE_TOO_LARGE`；`503 PLATFORM_SECRET_DECRYPT_FAILED`；`403 SUPER_ADMIN_ONLY`；`404 PLATFORM_CONFIG_NOT_FOUND` / `UNKNOWN_PLATFORM_FIELD`（DELETE）。

**POST `/admin/settings/platform/self-check`**（需 `platform:read`，超管旁路；只读诊断，不写配置、不改 `version`，仅更新内存「最近自检结果」；**不写操作日志 / 不记审计**）：

响应体即 `last_self_check` 结构（`checked_at / overall / items[13] / unverified[3]`）；解密失败返回 503 `PLATFORM_SECRET_DECRYPT_FAILED`。

**DELETE `/admin/settings/platform/{field}?confirm=true`**（仅超管；`confirm` 必须为 `true`，否则 400 `CONFIRM_REQUIRED`；非超管 403 `SUPER_ADMIN_ONLY` 并写失败审计）：

- 删除库内该字段值并回落 env；库内不存在该字段返回 404 `PLATFORM_CONFIG_NOT_FOUND`；未知字段返回 404 `UNKNOWN_PLATFORM_FIELD`。
- 响应：

```json
{
  "deleted": true,
  "field": "wechat_app_secret",
  "source": "env",
  "self_check": { "checked_at": "...", "overall": "pass", "items": [], "unverified": [] },
  "settings": { "groups": [], "last_self_check": {} }
}
```

`source` 为删除后该字段的新来源（`env` 或 `missing`）。

### 22.3 加密格式与密钥

- 算法：AES-256-GCM（96-bit 随机 nonce，`OsRng`），密文格式 `v1:<nonce_hex>:<cipher_hex>`；`v1` 为密文/密钥版本前缀，后续轮换可引入新版本前缀按前缀分派解密。
- 密钥 `CONFIG_ENCRYPTION_KEY`：64 位 hex 或 base64（标准/无填充）编码的 32 字节；拒绝空值、空白、控制字符与 `<...>` 占位符。
  - 生产：缺失或非法在连库前启动校验失败（exit 1）；`config_key_from_env()` 在 production 下缺失/非法也会 panic 兜底。
  - 非生产：缺失或非法回退代码内固定测试密钥（`SHA-256(dev seed)`），并在启动时打印 WARN（「该密钥泄漏即数据可解密」）。
- 解密失败（密钥错误、密文损坏、未知版本前缀、格式非法、非 UTF-8）：统一返回 `AppError { code: "PLATFORM_SECRET_DECRYPT_FAILED", kind: ServiceUnavailable }`（HTTP 503），**绝不回落同名 env、绝不返回空串**；运行时提供者保留加密行快照，后续读取持续报错直至修复。换钥风险：已有密文不自动重加密，切换 `CONFIG_ENCRYPTION_KEY` 前须评估存量密文处理方案。

### 22.4 运行时提供者、优先级与热加载

模块：`crates/infra/src/platform/`（`crypto.rs`、`cert.rs`、`self_check.rs`、`provider.rs`、`service.rs`）；`crates/domain/src/platform.rs` 定义字段/分组/来源/DTO/掩码；`crates/api/src/platform.rs` 为接口层。

- 优先级（字段级）：库内存在该字段 → 解密使用并标记 `db`（解密失败直接报错）；库内不存在 → 启动期捕获的 env 快照（非空）标记 `env`；都无 → `missing`。
- 消费者改造（全部经 `PlatformConfigProvider` 读取，库 > env）：
  - 微信登录 `RealWechatGateway`（`WECHAT_APP_ID` / `WECHAT_APP_SECRET`）：每次调用动态读取；`access_token` 缓存绑定 `(app_id, app_secret)`，换 Secret 后旧 token 立即失效；解密失败映射为 503 `PLATFORM_SECRET_DECRYPT_FAILED`。
  - 微信支付 `RealWechatPayGateway`（`WECHAT_APP_ID`（遗留 `WECHAT_PAY_APP_ID` 兜底）/ `WECHAT_PAY_MCH_ID` / `WECHAT_PAY_MCH_SERIAL_NO` / `WECHAT_PAY_PRIVATE_KEY` / `WECHAT_PAY_API_V3_KEY` / `WECHAT_PAY_PLATFORM_PUBLIC_KEY` / `WECHAT_PAY_NOTIFY_URL`）：预支付/退款/回调验签每次读取；解密失败返回 503 `PLATFORM_SECRET_DECRYPT_FAILED`，不回落、不发起外部请求。D-PLT-01 修复：订单预支付路径不再用 `is_configured()` 布尔预检吞掉解密错误，错误由 `prepay_jsapi` 直接传播（错误码仍为 `PLATFORM_SECRET_DECRYPT_FAILED`，不会退化为 `WECHAT_PAY_NOT_CONFIGURED`）。
  - 分销分享 `RealDistributionShareGateway`（`SHARE_LINK_BASE` / `WECHAT_APP_ID`）：每次生成分享链接动态读取；`SHARE_LINK_BASE` 均缺失时保留历史默认 `https://hopemall.cn`，但来源仍为 `missing`。
- 热加载：`PlatformConfigProvider` 持有 `RwLock<HashMap<field, PlatformConfigRow>>` 加密行快照。保存/删除事务提交前从事务内读取全量行并逐行解密校验，提交成功后以单次写锁替换快照（不可失败），下一请求立即使用新值；若切换校验失败则事务回滚且不替换快照，旧运行时值保留。`GET`/自检会从库重载（换实例/外部修正后可同步；库内损坏行会先安装再返回 503，避免回落 env）。
- 不主动失效现有后台会话；无 `platform:write` 权限码，PUT/DELETE 直接校验 `is_super`。

### 22.5 自检清单（13 项本地规则 + 3 项未验证）

本地规则（`items`，共 13 项；`status ∈ pass | warn | fail`；缺失字段记为 `fail`）：

| # | code | 规则 |
| --- | --- | --- |
| 1 | `APP_ID_FORMAT` | AppID 以 `wx` 开头、≥8 位、仅字母数字 |
| 2 | `APP_SECRET_LENGTH` | Secret 8–128 位、可打印 ASCII、无空白/控制字符/占位符 |
| 3 | `MCH_ID_FORMAT` | 商户号恰好 10 位数字 |
| 4 | `MCH_SERIAL_HEX` | 序列号 8–64 位十六进制 |
| 5 | `API_V3_KEY_LENGTH` | APIv3 密钥恰好 32 字节 ASCII、无空白/控制字符 |
| 6 | `PRIVATE_KEY_PEM` | 私钥 PEM（PKCS#8 / PKCS#1）结构可解析为 RSA 私钥 |
| 7 | `PRIVATE_KEY_RSA_BITS` | 私钥 RSA 位数 ≥ 2048 |
| 8 | `PLATFORM_KEY_PARSE` | 平台证书/公钥 PEM 可解析为 RSA 且 ≥ 2048 位 |
| 9 | `PLATFORM_CERT_EXPIRY` | 未过期；剩余 ≤30×24h 为 `warn`/`warning_level=30d`，≤7×24h 为 `warn`/`warning_level=7d`，≤0 为 `fail`；公钥无有效期判 `pass` |
| 10 | `NOTIFY_URL_HTTPS` | 回调地址 scheme 为 `https` 且主机存在 |
| 11 | `NOTIFY_URL_PATH` | 路径非 `/`、无 `..` / `//` / 空白，字符集合法 |
| 12 | `SHARE_LINK_BASE_FORMAT` | 分享域名为合法 `http/https` URL，无用户信息/查询串/片段，路径为空或 `/` |
| 13 | `CONFIG_ENCRYPTION_KEY` | 配置加密密钥已配置（AES-256-GCM，密文版本 `v1`） |

- `overall`：任一 `fail` → `fail`；否则任一 `warn` → `warn`；否则 `pass`。
- `unverified`（固定 3 项，`status = "unverified"`，不计入本地 13 项）：`MCH_KEY_MATCH`（商户号与私钥匹配）、`CREDENTIAL_VALIDITY`（凭据真实有效）、`PUBLIC_REACHABILITY`（公网可达），文案统一「未验证：…」。
- 自检仅本地静态/密码学解析，不发起任何微信网络请求；响应/日志不得出现「已联通」「支付可用」等平台联通状态。
- 保存强校验与自检共用规则：过期平台证书保存返回 400 `PLATFORM_CERT_EXPIRED` 且整组不落库；30 / 7 天预警不阻断保存，体现在 `self_check.items` 与 GET `metadata.expiry_status / days_remaining`。

### 22.6 启动校验变化

- 连库前（`validate_startup_with`）：
  - 新增必填 `CONFIG_ENCRYPTION_KEY`（缺失/格式非法列入启动错误，exit 1）。
  - 移除对 `WECHAT_APP_ID`、`WECHAT_APP_SECRET`、`WECHAT_PAY_*`、`SHARE_LINK_BASE` 的生产必填与 env 格式拦截（库内值优先，env 可缺失或非法不妨碍库内覆盖）。
  - `DATABASE_URL`、`CONFIG_ENCRYPTION_KEY`、`PHONE_ENCRYPTION_KEY`、`SERVICE_API_TOKEN`、`ANALYTICS_EXPORT_SIGNING_SECRET`、`OSS_*`、`REDIS_URL` 等其余硬依赖仍在连库前校验；mock 适配器生产禁用不变。
- 连库后（`shop-api` 启动时先 `reload_and_collect_missing` + `validate_post_db_production_fields`）：
  - 从库重载全部平台参数并逐行解密校验；解密失败 → `平台参数加载失败（PLATFORM_SECRET_DECRYPT_FAILED）：…`，exit 1，不回落 env。
  - 生产环境校验 9 个平台字段是否「库或 env 任一存在」；缺失则一次性输出 `生产环境启动配置校验失败（连库后，共 N 项平台参数在 env 与数据库均缺失）：` 并逐行列出环境变量名与字段名，exit 1；不打印任何值、密文或 PEM。
  - 非生产不强制必填，但库内密文解密失败同样启动失败。
  - 运行期（非启动）依赖解密失败（登录/支付/读取）返回 503 `PLATFORM_SECRET_DECRYPT_FAILED`，不回落 env、不发起外部请求。

### 22.7 审计口径

- 写入 `operation_log`：`module = 'platform'`，`object_type = 'platform_config'`，动作 `platform.config_update`（保存）/ `platform.config_delete`（删除）；`result = 1` 成功、`0` 失败；`error_code` 记明确错误码（如 `SUPER_ADMIN_ONLY`、`PLATFORM_FIELD_INVALID`、`PLATFORM_CERT_EXPIRED`、`CONFIRM_REQUIRED`、`PLATFORM_SECRET_DECRYPT_FAILED`）；记录操作人快照、IP、请求 ID、时间。
- `before_json` / `after_json` 只允许字段名与来源：`{ "fields": [...], "sources": { field: "db|env|missing" }, "source_before" | "source_after": { ... } }`；失败 `after_json = { "fields": [...], "result": "failed" }`。
- 绝不含字段值明文、密文、掩码片段、值长度、哈希/指纹、PEM、证书序列号或错误详情中的用户输入；敏感字段校验失败尝试同样记失败审计（只含字段名、来源与错误码）。
- 失败审计覆盖强校验失败、切换校验 / 解密失败、非超管写尝试、DELETE 缺 `confirm=true` / 未知字段 / 库内无值、数据库异常；读取接口（含无权限 403）与 `POST /admin/settings/platform/self-check` **不写操作日志**。
- O-PLT-03 已修复（2026-12-27）：非超管 DELETE 未知平台参数字段时，`operation_log.object_id/object_label` 不落原始路径片段，统一归一化为固定标记 `unknown_field`（已知字段/别名仍记规范 key）；超管 DELETE 未知字段仍 404 `UNKNOWN_PLATFORM_FIELD` 且 `object_id/object_label` 为空。

### 22.8 测试与证据（2026-12-27，本地隔离环境）

- 静态检查：`cargo fmt --all -- --check` 通过；`cargo clippy --workspace --all-targets -- -D warnings` 通过。
- 工作区测试：`cargo test --workspace --no-fail-fast` **555 项通过、0 失败**（原有 498 项零回退，按新口径更新 4 处既有断言：权限树总数 41→42、`config::tests` 平台变量延后校验与 3 条 dev 告警、`config_startup_tests` 前置必填列表；新增 57 项：平台接口/集成 44 项（`crates/api/tests/platform_tests.rs`）+ infra 单元 13 项（`crypto` 4、`cert` 5、`self_check` 2）+ domain 2 项）。2026-12-27 D-PLT-01 修复后复跑：`cargo fmt --all -- --check` 通过、`cargo clippy --workspace --all-targets -- -D warnings` 通过、`cargo test --workspace --no-fail-fast` 555 passed / 0 failed；新增回归用例 `plt_x_prepay_decrypt_failure_propagates_error_code`（真实下单 → 保存合法支付组 → 篡改库内 APIv3 密文 → GET 安装损坏快照返回 503 → `/mp/orders/{id}/pay` 返回 503 `PLATFORM_SECRET_DECRYPT_FAILED`，响应不含 env 值、不出现 `WECHAT_PAY_NOT_CONFIGURED`、不发起外部请求）。
- 2026-12-27 三项后端小修复验（D-02-02 / O-PLT-03 / O-PLT-04）：`cargo fmt --all -- --check` 通过、`cargo clippy --workspace --all-targets -- -D warnings` 通过、`cargo test --workspace` **556 passed / 0 failed**（较上轮 +1：`platform_tests` 44→45，新增 `plt_x_non_super_delete_unknown_field_audit_normalized`；`plt_n_03_full_save_self_check_pass_and_cert_metadata` 补 `wechat_pay_platform_public_key.masked == ""` 且响应不含 PEM；`domain::platform::tests::masking_never_exposes_sensitive_values` 补平台证书/公钥 PEM 空串断言；`user_tests::user_agreements_required_and_profile_version_idempotent` 补 `/mp/me` version 与 409 `field=version`、不传 version 兼容断言）。
- 覆盖矩阵：正常 `PLT-N-01..16`（GET 结构、加密落库与掩码、三组整组保存与 13 项自检、证书元数据、分享组、部分更新与版本递增、热生效登录行为变化、删除回落 env/missing、自检接口与最近结果、有效期展示、密文版本/往返、库>env、env 兜底、审计无明文、会话不失效、`platform:read` 只读、权限种子菜单型）；异常 `PLT-E-01..22`（401 ×4、403 读缺失/非超管写 403 + 审计、非法组/空提交/未知字段/跨组、AppID/Secret/商户号/序列号/APIv3/私钥 PEM/RSA 1024/证书损坏/证书过期/回调 http 与路径/分享域名 400 且整组回滚）；专项（confirm=true 必填、解密失败 503 不回落 env、切换校验失败整组回滚并保留旧运行时值、迁移 down/up 可逆、生产 env 与库都缺启动失败列出 9 字段）。
- 「配错被拦」实测摘要（均由集成测试真实库+HTTP 断言）：
  - `wechat_app_id="bad-id"` 同组附带合法 Secret → `400 PLATFORM_FIELD_INVALID`（`field=wechat_app_id`），两字段均未落库（`platform_config` 0 行），失败审计 `module=platform / result=0 / error_code=PLATFORM_FIELD_INVALID`，审计含字段名不含 Secret 值。
  - `wechat_app_secret="short"` → `400`（`details.rule=APP_SECRET_LENGTH`），响应体不含 `short`；`wechat_pay_mch_id="12345"` → `MCH_ID_FORMAT`；`wechat_pay_mch_serial_no="not-hex-serial"` → `MCH_SERIAL_HEX`；`wechat_pay_api_v3_key="too-short"` → `API_V3_KEY_LENGTH`。
  - 1024 位 RSA 私钥 → `400`（`PRIVATE_KEY_RSA_BITS`）且未落库；损坏证书 PEM → `400`（`PLATFORM_KEY_PARSE`）；已过期 X.509 证书 → `400 PLATFORM_CERT_EXPIRED` 且未落库；`http://` 回调 → `NOTIFY_URL_HTTPS`；回调路径 `/` 或含 `..` → `NOTIFY_URL_PATH`；非法分享域名（非 URL / `ftp://` / 带路径 / 带 query / 带用户信息）→ `SHARE_LINK_BASE_FORMAT`。
  - 库内密文被篡改/密钥错误 + 同名 env 存在 → GET 与自检均 `503 PLATFORM_SECRET_DECRYPT_FAILED`，不返回 env 值；保存时存在损坏行 → 事务回滚（新字段未写、旧 Secret 密文与版本不变、运行时旧值保留）；订单预支付（D-PLT-01 回归）→ `503 PLATFORM_SECRET_DECRYPT_FAILED`（不再被 `is_configured()` 吞成 `WECHAT_PAY_NOT_CONFIGURED`）。
  - 非超管调用 PUT/DELETE → `403 SUPER_ADMIN_ONLY` 并写失败审计（`result=0`，无值）；删除不带 `confirm=true` → `400 CONFIRM_REQUIRED` 且库内值保留。
  - `APP_ENV=production`、合法硬依赖、空库且未提供任何 `WECHAT_*` / `SHARE_LINK_BASE` → 进程 exit 1，`stderr` 含 `生产环境启动配置校验失败（连库后，共 9 项平台参数在 env 与数据库均缺失）` 及 9 个变量名/字段名，不打印配置值。
- 前端 e2e：`e2e/verify.mjs` 中权限树节点断言同步为 42 项（10 菜单结构码 + 32 子节点，新增 `platform:read` 菜单权限）；完整 186 项浏览器 e2e 需安装前端依赖与启动隔离环境，由 QA 独立复跑确认（本记录不将未复跑项标为通过）。

## 23. 11 购物车与商品级限购模块实现（2026-12-27）

> 本节为 11 模块立项后的现行口径，替代 §13.5 第 1 条「本期不做购物车」的历史结论；范围以 `docs/product/product-11-requirements.md` v0.1 与负责人 2026-12-27 确认口径为准。仅新增 `crates/` 代码与迁移脚本，未改动 `admin-web/`、`miniprogram/`、`e2e/`，未新增依赖。

### 23.1 数据表、索引与迁移

迁移文件：`migrations/20261227210000_cart_and_purchase_limit.up.sql` / `.down.sql`（可逆；按逆序 down 后重建验证通过）。执行账号与运行账号分离沿用既有 `migrate` 二进制（`MIGRATION_DATABASE_URL`）与 `DATABASE_URL` 隔离要求。

| 对象 | 结构与约束/索引 | 说明 |
| --- | --- | --- |
| `product.purchase_limit` | `INT NOT NULL DEFAULT 0`，`ck_product_purchase_limit CHECK (purchase_limit >= 0 AND purchase_limit <= 9999)` | 商品级每人限购件数，`0` 表示不限；后台创建/编辑/专用接口可读写 |
| `cart_item` | `id BIGSERIAL PK`、`user_id BIGINT NOT NULL`、`sku_id BIGINT NOT NULL`、`qty INT NOT NULL`、`selected BOOLEAN NOT NULL DEFAULT true`、`created_at/updated_at TIMESTAMPTZ`；`uk_cart_user_sku UNIQUE (user_id, sku_id)`、`ck_cart_qty CHECK (qty BETWEEN 1 AND 99)`；`idx_cart_user_updated (user_id, updated_at DESC, id DESC)` | 服务端购物车；一用户一 SKU 唯一；按最近改量排序 |
| `cart_merge_batch` | `id BIGSERIAL PK`、`user_id BIGINT`、`batch_id VARCHAR(64)`、`result JSONB NOT NULL`、`created_at`；`uk_cart_merge_user_batch UNIQUE (user_id, batch_id)`；`idx_cart_merge_user_created (user_id, created_at DESC)` | 登录合并幂等键 + 首次返回快照（重放返回完全相同响应） |
| `cart_clear_log` | `order_no VARCHAR(32) PK`、`user_id BIGINT NOT NULL`、`removed_count INT NOT NULL DEFAULT 0 CHECK (removed_count >= 0)`、`created_at` | 下单成功后按订单号幂等清理已结算 SKU，同一订单号只执行一次 |

- 不建商品/SKU 外键（保持 01/03/08 模块边界，失效判断由 JOIN 快照得出）；`cart_item` 不存价格快照，列表/合并/下单价格始终读取服务端 `sku.price_cents`。
- 金额全部以「分」为整数计算与存储（`i32`/`i64`），展示字符串由 `format_cents` 整数拼接，全链路无浮点。
- Down 回退：`DROP TABLE cart_clear_log, cart_merge_batch, cart_item; ALTER TABLE product DROP CONSTRAINT ck_product_purchase_limit; ALTER TABLE product DROP COLUMN purchase_limit`。

### 23.2 接口清单

#### 小程序购物车（均需 02 登录态 `Authorization: Bearer <token>`，未登录 401；归属登录 `user_id`）

| 方法 | 路径 | 请求 | 行为与响应 |
| --- | --- | --- | --- |
| GET | `/mp/cart?page=&page_size=` | 查询参数可选，默认 `page=1,page_size=20`（上限 100） | 返回 `items`（有效项在前、失效项置底，分页）、`valid_items`、`invalid_items`、`summary`、`adjustments`、`page/page_size/total/has_more`。有效项 `status=valid`；失效项 `status/invalid_reason ∈ off_shelf|sold_out`、`invalid_label ∈ 已下架|已售罄`、`selected=false`、`line_amount_cents=0`。`summary` 含 `selected_qty/selected_amount_cents/selected_amount/valid_count/invalid_count/valid_qty/total_qty/all_selected`。读取时若有效项 `qty` 超过 `min(可售库存, 99)` 自动写回截断值并返回 `adjustments[] { sku_id, previous_qty, qty, reason: stock|qty_limit, message }` |
| POST | `/mp/cart/items` | `{ sku_id, qty }`（`qty` 必须为 1–99 整数） | 同 SKU 数量相加后按 `min(可售库存, 99)` 截断（返回 `requested_qty/qty/adjusted/adjusted_reason/available_stock/created/item`）；SKU 不存在 `404 SKU_NOT_FOUND`；下架/软删/价格无效 `409 CART_SKU_OFF_SHELF`；可售 0 `409 CART_SKU_SOLD_OUT`；`qty>99` `400 CART_QTY_LIMIT_EXCEEDED`；非正整数/小数 `400 VALIDATION_ERROR`；新 SKU 且已有 100 项 `409 CART_LIMIT_EXCEEDED`；超限购 `409 PURCHASE_LIMIT_EXCEEDED` |
| PATCH | `/mp/cart/items/{sku_id}` | `{ qty }`（1–99 整数） | 购物车项不存在 `404 CART_ITEM_NOT_FOUND`；失效项不可改量（`409 CART_SKU_OFF_SHELF|CART_SKU_SOLD_OUT`）；超库存截断至可售并标记 `adjusted`；超限购 `409 PURCHASE_LIMIT_EXCEEDED` |
| PATCH | `/mp/cart/items/{sku_id}/selected` | `{ selected: bool }` | 单项勾选/取消勾选；失效项勾选为真 `409 CART_ITEM_INVALID`；返回 `{ selected, updated_count, summary }` |
| POST | `/mp/cart/items/remove` | `{ sku_ids: i64[] }` | 去重后按 `user_id + sku_id` 删除，幂等；返回 `{ removed, removed_count, sku_ids }`（重复删除返回 0） |
| POST | `/mp/cart/invalid/clear` | 无 | 一键清理全部失效项，返回同删除响应结构的 `removed/removed_count/sku_ids` |
| POST | `/mp/cart/select` | `{ selected: bool, sku_ids?: i64[] }` | 批量勾选/取消；`sku_ids` 缺省等价全选/全不选；仅作用于有效项（勾选与取消均跳过失效项） |
| POST | `/mp/cart/select-all` | `{ selected: bool }` | 全选/取消全选，仅作用于有效项；`updated_count` 为实际更新的有效项数（不含失效项），失效行 `updated_at` 不改写、对外 `selected` 恒为 `false`；返回 `{ selected, updated_count, summary }` |
| POST | `/mp/cart/merge` | `{ batch_id, items: [{ sku_id, qty }] }` | 登录合并：`batch_id` 1–64 字符无空白；`items` 最多 100 条、重复 SKU 先累加；返回合并后购物车字段（`items/valid_items/invalid_cart_items/summary/adjustments/...`）+ 摘要（顶层与 `merge_summary`）：`merged_qty/clamped_qty/invalid_items/limit_clamped_qty/invalid_sku_ids/limit_rejected_sku_ids`。同 `(user_id,batch_id)` 重放直接返回首次快照，不重复累加 |

- 购物车写操作（POST/PATCH）限流：同一用户 60 秒滚动窗口最多 30 次，超限 `429 CART_RATE_LIMITED`（进程内滑窗，多实例不共享，见 §23.3 限制）。GET 列表不计入写限流。

#### 下单接口多明细扩展（03）

- `POST /mp/orders` 新增可选 `items: [{ sku_id, qty }]`（最多 100 条、`qty` 1–99、同单 SKU 不可重复）；`items` 非空时优先，旧版 `{ sku_id, qty }` 入参完全保留兼容。返回仍为原订单详情结构，`items[]` 为多条明细。
- 多明细幂等键：`create:{user_id}:items:{sku-qty_...}:{nonce}`（超 128 字符退化为条数+nonce），与旧版单 SKU 键空间隔离；同 nonce 重放返回原订单，不重复报价/锁库/清理购物车。
- 一笔订单只调用 10 营销 `quote` 一次（`items` 全量传入），校验 `item_amount = Σ(服务端单价 × qty)` 不变；订单实付按各明细商品金额占比分摊到 `order_item.paid_amount`（向下取整，余数从后往前补齐且每行不超过该行 `item_amount`，总和恒等于 `pay_amount`）。
- 08 按 SKU 逐条锁库，按 `sku_id` 升序加锁；任一 SKU 失败整单事务回滚（订单、明细、已锁库存、购物车清理全部不生效）。
- 订单创建（锁库成功）后同事务按 `order_no` 幂等清理购物车已结算 `sku_id`；同一订单号只清理一次，失败重试/幂等重放不重复删除、不误删之后新加购项。

#### 商品限购后台读写（01 扩展）

| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| GET | `/admin/products/{id}/purchase-limit` | 登录后台会话（与商品详情一致） | 返回 `{ product_id, purchase_limit, updated_at }`；不存在/已删除 `404 PRODUCT_NOT_FOUND` |
| PUT / PATCH | `/admin/products/{id}/purchase-limit` | `product:write` | 请求 `{ purchase_limit }`（0 不限，1–9999）；校验失败 `400 VALIDATION_ERROR field=purchase_limit`；写操作日志 `product.update_purchase_limit`（before/after 仅含限购值），`version + 1` |
| — | `POST /admin/products`、`PATCH /admin/products/{id}` | 同上 | 新增可选 `purchase_limit`（缺省 0 / 更新时缺省保持原值）；`GET /admin/products`、`GET /admin/products/{id}`、`GET /mp/products/{id}` 返回 `purchase_limit` |

### 23.3 口径、并发、幂等与实现取舍

- **限购口径（商品级，跨 SKU 累计）**：`purchase_limit = 0` 不限；`>0` 时按「该用户在该商品上的占用件数」计算：
  - 计入：待支付 `pending_pay`（支付窗口内预占额度，保证并发下单不超额；取消/超时/关单自动释放）、待发货 `paid`、已发货 `shipped`、已完成 `completed`；
  - 扣减：`order_item.refunded_qty`（部分/全额退款成功后自动释放）；已取消 `cancelled`、已全额退款 `refunded` 订单不计入；
  - 公式：`占用 = Σ(order_item.qty - order_item.refunded_qty)`，条件 `orders.user_id = ? AND order_item.spu_id = ? AND orders.status IN ('pending_pay','paid','shipped','completed')`；
  - 购物车加购/改量/合并、直接购买（旧版单 SKU）与多明细下单使用同一占用 SQL 与错误结构。加购按 `占用 + 同商品其他购物车项 + 本 SKU 改后数量 ≤ limit` 校验；下单按商品聚合本单请求件数校验。
  - 超限错误：`409 PURCHASE_LIMIT_EXCEEDED`，`details = { product_id, sku_id, purchase_limit, purchased_qty, occupied_qty, cart_other_qty, requested_qty, remaining_qty, remaining_purchasable }`（明确返回剩余可购数；加购错误中 `remaining` 已扣除该 SKU 购物车已有数量与同商品其他项）。
  - 并发防超额：`pg_advisory_xact_lock(hashtext('purchase_limit:{user_id}:{product_id}'))`；下单与购物车写操作共用该键，多商品按 `product_id` 升序加锁避免死锁；在事务内持锁后重新计算占用再落单，4 并发下 `limit=2` 实测恰好 2 单成功、2 单 `409 PURCHASE_LIMIT_EXCEEDED`，库存锁定 2 件。
  - 限购字段值范围 `0..=9999`；单 SKU 购物车 `qty` 上限仍为 99（schema 与校验双重约束）。
- **合并规则**：同 SKU 数量相加（`existing + local`），最终 `min(合计, 可售库存, 99, 限购剩余)`；`merged_qty` 为本机并入件数 = `final - existing`，`clamped_qty = 合计 - final`（含库存/99/限购截断），`limit_clamped_qty` 单列限购截断；失效 SKU（不存在/已删除/非 `on_sale`/价格无效/可售 0）不写入、不改服务端已有失效项，计入 `invalid_items` 与 `invalid_sku_ids`；限购剩余为 0 无法并入时同样计入不可并入并记录 `limit_rejected_sku_ids`。价格/名称/规格均以服务端当前数据为准。
- **失效处理**：列表有效项满足 `SKU 存在未删 && 商品存在未删 && product.status='on_sale' && price_cents>=1 && 可售库存>0`；否则 `off_shelf`（置灰/已下架，`invalid_label=已下架`）或 `sold_out`（已售罄，`invalid_label=已售罄`）。失效项不参与选中汇总，不可改量/勾选，可通过 `/mp/cart/invalid/clear` 或删除接口清理；原商品恢复上架且补库存后自动重新判定为有效项，保留原 `qty` 与勾选状态。列表 GET 自动截断回写只在有效项上执行。
- **合并与清购物车幂等**：`cart_merge_batch` 唯一约束 + 购物车用户级事务锁 `pg_advisory_xact_lock(hashtext('cart:user:{user_id}'))`；`cart_clear_log` 主键 `order_no` 在订单事务内 `INSERT ... ON CONFLICT DO NOTHING`，只有首次清理执行 `DELETE`。
- **勾选态实现差异（待确认）**：`product-11-requirements.md` v0.1 `CART-DATA-02`/`Q-01` 原设「服务端不保存勾选态」，本轮负责人交付清单明确要求「勾选/全选」接口，故实现为 `cart_item.selected` 服务端持久化（默认 `true`）并配套三组接口；如负责人/QA 确认仍由小程序本地维护勾选态，可移除 `selected` 列及接口并改为客户端传 `sku_ids` 汇总，不影响加购/合并/限购/下单主链路。
- **实现限制与未覆盖**：① 写限流为单进程内存滑窗，多实例部署时每实例独立计数，未接入 Redis 共享计数（当前无跨实例缓存依赖注入）；② 跨 SKU 限购剩余数按「该用户该商品已占用 + 同商品其他购物车项」实时计算，未对购物车项做预占；③ 后台商品限购接口沿用商品模块权限模型（读接口与商品详情一致仅校验后台登录会话，写接口校验 `product:write`）；④ 未改动 `admin-web/`、`miniprogram/`、`e2e/` 与营销/佣金/分销逻辑，多明细订单的佣金快照仍由 04 按既有 `order_no` 契约处理；⑤ 金额分摊已加行上限保护，避免多行极小额优惠出现单行分摊超过行金额。

### 23.4 测试与自检结果（2026-12-27，本地隔离 PostgreSQL 17）

- 新增测试：**18 项**（`shop-domain` 单元 6 项：请求解析/合并数量规则/截断原因/限购错误剩余数/分金额格式化；`crates/api/tests/cart_tests.rs` 集成 12 项）。
  - 集成覆盖：加购累加与库存截断、失效/售罄/下架/非法数量/不存在 SKU、列表有效与失效分组及自动截断写回、勾选/全选/批量勾选、失效清理、改量截断与错误、删除去重幂等、购物车 100 项容量、合并相加/库存截断/99 截断/失效不覆盖已有项/价格服务端/同批次幂等重放/跨用户同批次、限购 5 档合并截断、后台限购读写与校验、小程序/后台商品详情回读、创建带限购、加购/改量/跨 SKU 限购错误与剩余数、待支付预占与并发防超额（4 并发/限购 2 → 2 成功 2 冲突）、支付/发货/完成计入与退款成功释放、多明细下单一次 quote/逐条锁库/金额与实付分摊/幂等重放/不误删新加购项/旧版单 SKU 兼容/重复 SKU 与非法数量拒绝/任一 SKU 库存不足整单回滚、多明细优惠分摊无浮点、写限流第 31 次 429、迁移 down/up 可逆与索引列检查。
- 静态检查：`cargo fmt --all -- --check` 通过；`cargo clippy --workspace --all-targets -- -D warnings` 通过。
- 工作区测试：`cargo test --workspace --no-fail-fast` **574 项通过、0 失败**（既有 556 项零回退，新增 18 项）。
- 未完成/未验证：真实微信登录/支付、真实 Redis 共享限流、真实小程序端合并与勾选联调、压测（并发/吞吐/P95/P99）均未在本轮执行，不标为通过；需 QA 独立复核与负责人确认 §23.3 勾选态差异。

### 23.5 2026-12-28 增补：底部导航 `cart` 固定站内类型

- 范围：仅装修底部导航新增无目标固定站内类型 `cart`（行为对齐 `mine`），无数据库迁移，公告区块白名单未改。
- 改动：`crates/domain/src/decoration.rs` `normalize_nav_items` 白名单加入 `cart`（`normalize_link` 归一化为 `{"type":"cart","target_id":null}`，非空 `target_id` 按现有规则保留）；`crates/infra/src/decoration/service.rs` `validate_link_target_on` 无目标白名单与 `nav_item_target_valid` 同步识别 `cart`。
- 测试：新增 `crates/api/tests/decoration_tests.rs` 集成 1 项（`dec_nav_cart_fixed_tab_legacy_types_and_coupon_unchanged`，覆盖草稿保存/发布、`/api/nav` 含购物车项且 `hidden_count=0`、非空 `target_id` 保留、原有 5 种类型与公告 `coupon` 行为不变）及 `shop-domain` 单元 2 项；`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 通过；隔离 PostgreSQL 17 下 `cargo test --workspace` **577 项通过、0 失败**（既有 574 项零回退 + 新增 3 项）。

## 24. PC 后台改版配套后端（2026-12-28，设计稿 `docs/design/admin-nav-redesign.html` main `195d0d5`）

> 范围仅 `crates/` 与 `TECH.md`；无新增迁移、无数据库结构变更（无需回退迁移）。未改动 `admin-web/`、`miniprogram/`、`e2e/`。

### 24.1 店铺品牌只读接口

| 方法 | 路径 | 权限 | 响应与口径 |
| --- | --- | --- | --- |
| GET | `/admin/brand` | 任意已登录后台会话（`Principal`）；不依赖 `decoration:read`，未登录 401 `UNAUTHORIZED` | `{configured, name, logo_url}`：读取 `shop_profile` 已保存的 `name` / `logo_url`（与 `/admin/shop` 同一份数据，不自动初始化）。`shop_profile` 无记录时返回 **200** `{configured:false, name:null, logo_url:null}`，作为明确缺省标记、不报错；已保存但未设 Logo 时 `configured:true, logo_url:null`。`/admin/shop` 的 `GET` 仍要求 `decoration:read`，`PATCH/PUT` 仍要求 `shop:manage`，写权限未放宽 |
| GET | `/api/brand` | 公开匿名可读（UX8 新增，无需 `Principal`；详见 §43.3） | 与 `/admin/brand` 同源 `BrandView`，仅返回 `{configured, name, logo_url}` 3 键；服务端 `brand:public` 缓存 60s（`update_shop` 同步失效），进程内每 IP 120 次/60s 滑动窗口限流（429 `BRAND_RATE_LIMITED` + `Retry-After: 60`），200 响应带 `Cache-Control: public, max-age=60`；`/admin/brand` 保持需登录不变 |

### 24.2 用户列表头像口径

- `GET /admin/users` 每行 `avatar_url` 仅返回已同步到自有存储的头像地址（http/https 且长度 ≤512，排除默认占位 `/assets/default-avatar.png`、`wxfile://`、`/tmp/` 临时路径及微信头像域名 `qlogo.cn`/`weixin.qq.com`）；未同步或疑似微信临时链接返回空串 `""` 并令 `avatar_is_default=true`。
- 列表仍只返回脱敏手机号；不返回 `phone_cipher`、`phone_hash`、`openid`、`unionid` 或微信原始临时链接。

### 24.3 超管自助重置与最后超管保护

| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| POST | `/admin/auth/self-reset` | 仅 `super_admin`（`is_super=1` 或角色 `code=super_admin`）；非超管 403 `FORBIDDEN` | 修改当前超管自己的手机号与/或密码。请求 `{current_password, new_phone?, new_password?}`（`current_password` 兼容别名 `old_password`，`new_phone`/`new_password` 至少提供一项）；响应 `{account_id, changed_fields, other_sessions_revoked}`，`changed_fields` 为 `["phone"]` / `["password"]` / `["phone","password"]` 的子集 |

- 校验与错误码：当前密码错误 400 `INVALID_OLD_PASSWORD`（field `current_password`）；新手机号非 11 位有效号码 400 `VALIDATION_ERROR`（field `new_phone`）；未提供新字段 400 `VALIDATION_ERROR`；新手机号被其他账号占用 409 `PHONE_EXISTS`（field `new_phone`，同号本人不冲突，含停用账号）；弱密码沿用现有 8–20 位含大小写与数字 400 `WEAK_PASSWORD`（field `new_password`）；复用当前或最近 3 次密码 400 `PASSWORD_REUSED`（field `new_password`）。
- 会话策略（已选择并固定）：**改密成功后保留当前会话，仅吊销该账号其他会话**（`admin_session.revoked_at`，排除当前 `session_id`）；仅改手机号不吊销任何会话。
- 手机号以 `normalize_phone` + `is_valid_phone` 校验，更新 `phone_hash` / AES-GCM `phone_cipher` / `phone_masked`；密码更新 `password_hash` / `password_history`（保留最近 3 个）/清 `must_change_password`。
- 审计：`operation_log.action = 'auth.self_reset'`，成功日志 `after_json = {"changed_fields":["phone","password"]}`（仅字段名），`object_label` 为空，不记录旧/新手机号、脱敏号或密码值；失败日志同样无值。
- 最后超管保护：`is_super_admin_identity` 统一认定 `is_super=1` 或角色 `code='super_admin'`；`PATCH /admin/settings/accounts/{id}` 降级/分配超管角色、`POST .../disable`、`DELETE .../{id}` 均对超管返回 409 `SUPER_ADMIN_PROTECTED` 且不落库；已有 `uk_admin_super` 唯一索引保持不变。

### 24.4 测试与自检结果（本地隔离 PostgreSQL 17）

- 新增测试 **6 项**：`shop-domain` 单元 1 项（`synced_avatar_url` 仅返回已同步地址）；`crates/api/tests/decoration_tests.rs` 集成 1 项（`dec_brand_read_any_logged_in_role_and_unconfigured_marker`）；`crates/api/tests/user_tests.rs` 集成 1 项（`user_admin_list_returns_synced_avatar_only_and_omits_sensitive_fields`）；`crates/api/tests/settings_tests.rs` 集成 3 项（`settings_super_self_reset_phone_and_password_audits_field_names_only`、`settings_super_self_reset_validates_scope_password_and_phone_uniqueness`、`settings_last_super_admin_cannot_delete_demote_or_disable`）。
- 静态检查：`cargo fmt --all -- --check` 通过；`cargo clippy --workspace --all-targets -- -D warnings` 通过。
- 全量测试：`cargo test --workspace` **583 项通过、0 失败**（既有 577 项零回退 + 新增 6 项）。
- 未做：真实 PC 前端联调（本轮仅后端契约）、真实生产 OSS/微信联调；按角色权限与接口契约由 QA 独立复验。

## 25. 01 商品批量上下架与批量定时（2026-12-28）

> 范围仅 `crates/` 与 `TECH.md`；无新增数据库迁移（复用 `product` 既有 `status`、`scheduled_action`、`scheduled_at`、`schedule_failed_at`、`schedule_fail_reason` 列，未改动既有迁移脚本，因此无需新增回退迁移）。

### 25.1 接口契约

批量即时上下架（权限沿用单商品写权限 `product:write`）：

| 方法 | 路径 | 请求 | 响应与逐条规则 |
| --- | --- | --- | --- |
| POST | `/admin/products/batch/publish` | `{"product_ids":[1,2]}`（兼容别名 `ids`） | 1–100 个；空数组 400 `VALIDATION_ERROR`（field `product_ids`）；提交数组长度 >100 整批 400 `BATCH_LIMIT`（`details: {limit:100, count:N}`），不处理任何商品；重复 ID 按首次出现顺序去重。逐商品独立事务处理，200 返回 `{action:"publish", total, success_count, failure_count, items:[{product_id, success, code?, message?}]}`；失败项 `code/message` 复用单商品语义：`PRODUCT_NOT_FOUND`、`PRODUCT_ALREADY_ON_SALE`、`PUBLISH_VALIDATION_FAILED`。上架成功清空挂起定时与失败标记（同单商品上架） |
| POST | `/admin/products/batch/off-sale` | 同上 | 逐商品校验当前 `on_sale`；未上架返回 `PRODUCT_NOT_ON_SALE`，不存在/已删除返回 `PRODUCT_NOT_FOUND`；成功置 `off_sale`、写 `off_shelf_at` 并清空挂起定时（同单商品下架）；响应 `action:"off_sale"` |

- 允许部分成功：整批返回 200，`items` 顺序与去重后的提交顺序一致；前端可仅提取 `success=false` 的 `product_id` 重试失败项。

批量定时上下架（权限沿用单商品定时权限 `product:schedule`）：

| 方法 | 路径 | 请求 | 响应与逐条规则 |
| --- | --- | --- | --- |
| POST | `/admin/products/batch/schedule` | `{"product_ids":[...], "action":"on_sale"\|"off_sale", "scheduled_at":"RFC3339"}`（`ids` 别名） | `product_ids` 1–100 校验同批量上下架；`action` 非枚举 400 `VALIDATION_ERROR`（field `action`）；`scheduled_at` 须晚于当前时间 5 分钟以上，否则 400 `SCHEDULE_TIME_TOO_SOON`。逐商品按当前状态校验：`on_sale` 仅 `draft`/`off_sale` 合法（已上架返回 409 语义 `SCHEDULE_ACTION_NOT_ALLOWED`「当前已上架，不能设置定时上架」）；`off_sale` 仅 `on_sale` 合法（未上架返回 `SCHEDULE_ACTION_NOT_ALLOWED`「当前未上架，不能设置定时下架」）；不存在/已删除返回 `PRODUCT_NOT_FOUND`。合法项写入同一 `scheduled_at` 与 `scheduled_action`、清空失败标记、`version+1`；非法项不改动并在 `items[]` 返回具体 `code/message`，不整批失败。200 返回 `{action:"on_sale"\|"off_sale", total, success_count, failure_count, scheduled_at, items}` |
| DELETE | `/admin/products/batch/schedule` | `{"product_ids":[...]}`（`ids` 别名） | 批量取消挂起定时：已存在商品清空 `scheduled_action/scheduled_at`、`version+1`，商品状态不变；无挂起任务时幂等成功（不写库）；不存在/已删除逐条返回 `PRODUCT_NOT_FOUND`；200 返回 `{action:"cancel", total, success_count, failure_count, items}`（无 `scheduled_at`） |

批量定时规则：

1. **重复提交**：同一商品在状态仍合法时重复提交相同动作/时间，覆盖同一行 `scheduled_action/scheduled_at`，不产生多条挂起任务；到点执行只生效一次。每次请求各记 1 条批量审计。
2. **到点前改时间**：再次提交合法商品并传入新的 `scheduled_at`（仍须 > 当前时间 5 分钟）覆盖旧时间；旧时间到点不执行，仅新时间到点执行一次；若期间商品状态已变为不合法（如已上架再设定时上架），该商品返回 `SCHEDULE_ACTION_NOT_ALLOWED`。
3. **到点前取消**：`DELETE /admin/products/batch/schedule` 清空挂起任务后到点不执行，商品保持原状态；取消对已存在商品幂等（重复取消仍成功）；不存在/已删除商品逐条返回 `PRODUCT_NOT_FOUND`。
4. **只对当前状态合法商品生效**：批量定时设置逐条校验，不合法项返回具体原因，合法项正常写入；不合法项不改变商品任何字段。

### 25.2 权限、审计与并发幂等

- **权限未放宽**：批量上架/下架要求 `product:write`；批量定时设置/取消要求 `product:schedule`；未新增权限码。无权限请求在鉴权阶段返回 403 `FORBIDDEN`，不修改商品、不写审计。
- **批量审计单条**：每个批量请求（含全部失败）仅写 1 条 `OperationLogEntry`（`module="product"`、`target_type="spu_batch"`、`target_id=0`），不逐商品写 `product.publish` / `product.off_sale` / `product.schedule.*` 日志；请求级 400 校验失败不写审计。`action` 与 `after_json` 如下：

| 操作 | 日志 `action` | `after_json` |
| --- | --- | --- |
| 批量上架 | `product.batch_publish` | `{"action":"publish","product_count":N,"success_count":X,"failure_count":Y}` |
| 批量下架 | `product.batch_off_sale` | `{"action":"off_sale","product_count":N,"success_count":X,"failure_count":Y}` |
| 批量定时上架/下架 | `product.batch_schedule.on_sale` / `product.batch_schedule.off_sale` | `{"action":"on_sale"\|"off_sale","product_count":N,"success_count":X,"failure_count":Y,"scheduled_at":"..."}` |
| 批量取消定时 | `product.batch_schedule.cancel` | `{"action":"cancel","product_count":N,"success_count":X,"failure_count":Y}` |

- **并发与幂等**：批量逐商品使用独立事务并对 `product` 行 `FOR UPDATE`，与单商品操作及重叠批量串行化、每次仅锁一行不产生交叉锁死；任一商品失败仅回滚该商品事务，不影响同批其他商品。定时到点执行沿用 `execute_due_schedules`：`FOR UPDATE SKIP LOCKED` 取行并在同一事务内更新状态与清空 `scheduled_action/scheduled_at`；多实例并发时同一商品只会被一个执行者处理并生效一次，被跳过行由持锁执行者完成，持锁事务若回滚则该行保留挂起任务并由下一轮补偿，保证不重复执行、不丢执行。

### 25.3 测试与自检结果（本地隔离 PostgreSQL 17）

- 新增测试 **7 项**：`shop-domain` 单元 1 项（`batch_product_ids_limit_and_dedup`：空数组/100 上限/101 超限 `BATCH_LIMIT`/重复 ID 去重）；`crates/api/tests/product_batch_tests.rs` 集成 6 项：100 上限与 101 超限整批拒绝（含批量定时/取消超限、空数组、非法动作、时间过近与全失败单条审计）、批量上下架部分成功与逐条原因及单条审计（含仅重试失败项、重复 ID 去重、无逐条日志）、批量定时规则（非法状态逐条失败、到点执行、到点前改时间旧时间不触发、重复提交到点只执行一次）、到点前取消与取消幂等及审计、权限边界（`product:write` 不能定时、`product:schedule` 不能上下架、越权不改状态不写审计）、并发到点执行幂等（两路 `execute_due_schedules` 并发处理 6 个商品，总计恰好成功 6 次、无重复无遗漏、再次执行为 0）。
- 静态检查：`cargo fmt --all -- --check` 通过；`cargo clippy --workspace --all-targets -- -D warnings` 通过。
- 全量测试：`cargo test --workspace` **590 项通过、0 失败**（既有 583 项零回退 + 新增 7 项）。
- 未做：真实前端联调、真实生产环境部署与压测；按角色权限与接口契约由 QA 独立复验。

## 26. 微信支付回调验签与异常处理修复、主动查单与运维补单（2026-12-28 线上事故修复，PAY-INC-20261228）

> 范围仅 `crates/` 与 `TECH.md`；无新增数据库迁移、无 `Cargo.toml`/`Cargo.lock` 变更、未触碰标签模块与前端文件。基线 `origin/main` 最新（`44cd4d6`）。

### 26.1 根因与平台公钥/证书三种格式兼容、保存与自检强校验

- **根因**：`wechat_pay_platform_public_key` 在平台参数保存与自检阶段已通过 `inspect_platform_key` 兼容 `CERTIFICATE`、`PUBLIC KEY`、`RSA PUBLIC KEY`，并以原始格式入库；但回调验签 `verify_sha256_rsa` 直接调用 `RsaPublicKey::from_public_key_pem`（只接受 SPKI `BEGIN PUBLIC KEY`）。当库内保存的是 `BEGIN CERTIFICATE` 或 `BEGIN RSA PUBLIC KEY` 时，回调抛 `平台公钥解析失败：expecting "PUBLIC KEY"` 并映射 HTTP 500，导致微信回调失败、已扣款订单（如 `HP202612280000002`）停留待支付。
- **统一解析与内部 SPKI**（`crates/infra/src/platform/cert.rs`）：
  - `parse_platform_rsa_public_key(raw, allow_file)` 与 `platform_spki_pem(raw, allow_file)` 支持三种 PEM 输入及字面量 `\n` 换行转义：
    1. `-----BEGIN PUBLIC KEY-----`（SPKI）；
    2. `-----BEGIN RSA PUBLIC KEY-----`（PKCS#1）；
    3. `-----BEGIN CERTIFICATE-----`（X.509 证书，提取证书中 SPKI 公钥）。
  - 运行时回调验签与主动查单响应验签统一经 `parse_platform_rsa_public_key` 得到 `RsaPublicKey`（SPKI 语义）后做 SHA256-RSA 验签，不再依赖单一 PEM 头；库内存储值与 `metadata`（`pem_type` 仍区分 `certificate`/`public_key`、`serial_no`、有效期、证书 `fingerprint`）保持原格式与既有语义不变，`masked` 固定返回 `""`。
- **保存接口强校验**：`PUT /admin/settings/platform`（`group="pay"`，字段 `wechat_pay_platform_public_key`）在写入前校验 PEM 结构、单块边界（拒绝多余 PEM/尾部数据）、证书有效期与未生效时间、RSA ≥ 2048 位，并额外执行 SPKI 导出验证：
  - PEM 损坏、base64 非法、截断、非 RSA（如 EC 证书或 EC 公钥）、SPKI 导出失败 -> **400 `PLATFORM_FIELD_INVALID`**，`field="wechat_pay_platform_public_key"`，`details={"field":"wechat_pay_platform_public_key","rule":"PLATFORM_KEY_PARSE"}`；失败**不落库**、不回显任何 PEM 原文。
  - RSA < 2048 -> 400 `PLATFORM_FIELD_INVALID`（`rule="PLATFORM_KEY_RSA_BITS"`）；证书已过期 -> 400 `PLATFORM_CERT_EXPIRED`；证书未生效 -> 400 `PLATFORM_CERT_NOT_YET_VALID`。
- **自检明确反馈**：`POST /admin/settings/platform/self-check` 的 `PLATFORM_KEY_PARSE` 项现在同时覆盖可解析、RSA ≥ 2048、可导出 SPKI；失败时返回具体静态原因（如 `"平台证书 / 公钥解析失败：PEM base64 解码失败"`），对 env 兜底来源中的坏证书也返回 `status="fail"`，不再等到回调才暴露。

### 26.2 支付回调 `POST /mp/payments/wechat/notify`：绝不返回 500、按微信规范应答、脱敏日志、失败可重试幂等

- **应答规范**（微信依据 HTTP 状态码判定是否重推：`200`/`204` 停止重试，其他状态码按官方退避策略重推）：
  - **处理成功（含幂等 `idempotent_success`、忽略 `ignored`、异常退款 `anomaly_refund`）**：**HTTP 200**，Body 为：
    `{"code":"SUCCESS","message":"成功","result":"success"|"idempotent_success"|"ignored"|"anomaly_refund","order_no":"...","transaction_id":"...","order_status":"...","anomaly":...}`（保留原有 `result` 等全部字段）。
  - **任何异常均不返回 500**：
    - 永久/业务类错误保留对应非 2xx 状态码与错误码（既有客户端与测试契约不变）：400 `PAYMENT_AMOUNT_MISMATCH` / `PAYMENT_NOTIFY_INVALID` / `UNSUPPORTED_NOTIFY_EVENT` / `PAYMENT_NOTIFY_MISMATCH`，401 `PAYMENT_SIGNATURE_INVALID`（缺头、时间戳超 5 分钟窗口、签名不符、解密失败），404 `ORDER_NOT_FOUND`，409 `PAYMENT_TRANSACTION_CONFLICT` 等；
    - 所有 `ErrorKind::Internal`（如 PostgreSQL 事务/连接失败）映射为 **503 Service Unavailable**（不再映射 500）；平台公钥解析失败映射为 **503 `WECHAT_PLATFORM_KEY_INVALID`**；处理任务 panic 或被取消统一捕获并返回 **503 `PAYMENT_NOTIFY_INTERNAL`**；APIv3 密钥配置异常等其他内部原因同样映射为非 500（503）。非 UTF-8 报文返回 400。
    - 异常 Body：`{"code":"<具体错误码>","message":"<脱敏原因>","result":"fail","retryable":true|false}`（`retryable` 在 429/5xx 为 `true`）。
- **失败可重试与改单幂等**：回调处理核心抽为 `OrderService::apply_payment_event`，验签后与幂等逻辑解耦；数据库唯一约束（`payment.uk_payment_txn(transaction_id)`、部分唯一索引 `uk_payment_order_success(order_id) WHERE status='success'`）、行锁 `FOR UPDATE`、库存扣减账本幂等与状态机条件迁移保证重试/并发/跨通道到达时只改单一次、只扣一次库存、只记一笔账。内部故障（如短暂 DB 抖动）返回 503 后，微信重推或主动查单/运维补单均可恢复。
- **日志脱敏**：回调仅输出脱敏结构化日志：`code`、剔除控制字符并截断至 200 字符的 `reason`、平台证书公开序列号 `serial`、`has_signature`（布尔值）、`body_len`（字节数）、`status`；绝不打印签名值、`nonce`、APIv3 密钥、商户私钥、平台公钥 PEM、`ciphertext` 或完整报文原文。

### 26.3 主动查单接口 `POST /mp/orders/{order_id}/query-payment`

- **鉴权与参数**：`Authorization: Bearer <小程序会话 token>`（`MpUser` 提取器，未登录/无效 token 返回 401）。路径参数 `order_id` 支持订单数字 ID 或商户订单号 `order_no`（如 `/mp/orders/HP202612280000002/query-payment`）。
- **处理顺序**：按 ID 或 `order_no` 查本地订单（不存在 -> 404 `ORDER_NOT_FOUND`）→ 本人归属校验（`order.user_id != 当前用户` -> **403 `FORBIDDEN`**）→ 频率限制（超限 -> **429 `PAYMENT_QUERY_RATE_LIMITED`**，带 `Retry-After: 60`）→ 调用微信查单。鉴权、归属、限流被拒绝时不发起任何微信请求、不修改订单。
- **微信查单协议**：`GET {WECHAT_PAY_API_BASE}/v3/pay/transactions/out-trade-no/{out_trade_no}?mchid={mchid}`；使用商户 API 私钥对 `GET\n<path+query>\n<timestamp>\n<nonce>\n\n` 签名（`Authorization: WECHATPAY2-SHA256-RSA2048 ...`）。响应必须 HTTP 2xx、平台公钥对 `Wechatpay-Timestamp\nWechatpay-Nonce\n<body>\n` 验签通过（含 ±300 秒时间戳窗口）且 `mchid`、`appid`（非空时）、`out_trade_no` 与配置/请求订单完全一致；验签失败返回 401 `PAYMENT_SIGNATURE_INVALID`，绝不改单。
- **结果契约**（所有分支均**绝不修改订单金额 `pay_amount`**）：

| 场景 | HTTP | `code` | `result` | `paid` | 本地订单与副作用 |
| --- | --- | --- | --- | --- | --- |
| 验签通过且 `trade_state=SUCCESS`，本次完成改单 | 200 | `PAYMENT_QUERY_SUCCESS` | `success` | `true` | 与回调同一 `apply_payment_event` 事务逻辑：记 `payment`、扣库存（账本幂等）、写状态流水、入队并驱动营销/佣金副作用；响应返回提交后最新 `order_status` |
| 已改单过（主动查单/回调先到），幂等命中 | 200 | `PAYMENT_QUERY_SUCCESS` | `idempotent_success` | `true` | 不重复记账/扣库存/发券/快照佣金，返回当前订单状态 |
| 已取消后收到成功款等既有回调分支 | 200 | `PAYMENT_QUERY_SUCCESS` | `anomaly_refund` / `ignored` | `false` | 与回调完全一致：记录异常、必要时发起异常退款，绝不把已取消单误改回已支付 |
| 微信侧未支付（`NOTPAY` / `USERPAYING`）或微信返回 404 `ORDERNOTEXIST` | 200 | `WECHAT_PAY_NOT_PAID` | `not_paid` | `false` | `trade_state` 分别为 `NOTPAY`/`USERPAYING`/`ORDERNOTEXIST`；本地订单状态不变，**不写 `order_anomaly`**（避免用户点击查询产生误告警） |
| 微信侧其他非成功状态（`CLOSED` / `REVOKED` / `PAYERROR` / `REFUND` 等） | 200 | `WECHAT_TRADE_NOT_SUCCESS` | `not_success` | `false` | 返回实际 `trade_state`；本地订单状态不变、不写异常 |
| 查单超时（服务层 `tokio::time::timeout` 或网关/HTTP 超时） | 504 | `PAYMENT_QUERY_TIMEOUT` | `timeout` | `false` | `message` 提示稍后重试；本地订单状态与流水不变，可安全重试 |
| 查单金额与订单金额不一致 | 400 | `PAYMENT_AMOUNT_MISMATCH` | `amount_mismatch` | `false` | 复用回调金额核对：不改订单状态与金额，`order_anomaly` 记 `amount_mismatch` |
| 查单响应验签失败 / 商户号或订单号不符 | 401 / 400 | `PAYMENT_SIGNATURE_INVALID` / `PAYMENT_QUERY_MISMATCH` | 标准错误体 | — | 拒绝处理，不改单 |
| 非本人订单 / 未登录 / 本地订单不存在 | 403 / 401 / 404 | `FORBIDDEN` / `UNAUTHORIZED` / `ORDER_NOT_FOUND` | 标准错误体 | — | 不请求微信、不改单 |
| 频率超限 | 429 | `PAYMENT_QUERY_RATE_LIMITED` | 标准错误体 | — | 带 `Retry-After: 60`，不请求微信、不改单 |
| 微信上游非 2xx（非 404）/网络异常/响应缺关键字段 | 503 / 400 | `PAYMENT_UPSTREAM_ERROR` / `PAYMENT_QUERY_INVALID` | 标准错误体 | — | 不改单（DB 内部错误映射为 503） |

- **限流与超时环境变量**（进程内基于 `Instant` 的滑动窗口，单实例内生效；数据库行锁与唯一约束跨实例兜底）：
  - `PAYMENT_QUERY_RATE_LIMIT_MAX_PER_USER`：每窗口每用户最大请求数，默认 `20`；
  - `PAYMENT_QUERY_RATE_LIMIT_MAX_PER_ORDER`：每窗口同订单最大请求数，默认 `10`；
  - `PAYMENT_QUERY_RATE_LIMIT_WINDOW_SECS`：窗口秒数，默认 `60`；
  - `WECHAT_PAY_QUERY_TIMEOUT_MS`：主动查单单次超时毫秒，默认 `10000`（网关 HTTP 读取超时与服务层整体超时双重保护）。

### 26.4 运维补单命令行 `reconcile_payment`（用于 `HP202612280000002`）

- **二进制**：`crates/api/src/bin/reconcile_payment.rs`（Cargo 自动识别 `src/bin/reconcile_payment.rs` 为 bin `reconcile_payment`，未改 `Cargo.toml`/`Cargo.lock`）。
- **安全口径**：
  - 按精确 `order_no` 查本地订单（不存在返回 `ORDER_NOT_FOUND`），只读调用微信查单（`GET .../out-trade-no/{order_no}?mchid=...`）并做平台公钥响应验签、商户号/AppID/订单号核对；**不接受任何金额参数、绝不手工修改订单金额 `pay_amount`**，只有验签通过且 `trade_state=SUCCESS` 才走与回调完全一致的幂等改单逻辑（金额不一致时记录 `amount_mismatch` 异常并拒绝改单）。
  - 进程内装配与 `shop-api` 完全一致（真实库存服务、`MarketingService` 营销核销与 `DistributionCommissionGateway` 佣金快照、支付成功副作用补偿任务、操作日志）；`APP_ENV=production` 下拒绝 `WECHAT_PAY_ADAPTER=mock`。
  - 平台参数与线上一致按「库 > env」读取并用 `CONFIG_ENCRYPTION_KEY` 解密（只连接运行 DML 账号 `DATABASE_URL`，不需要迁移账号、不执行迁移）；三种平台公钥格式均直接可用，因此线上已保存的 `BEGIN CERTIFICATE` 无需先改配置即可补单。
- **构建与执行用法**：

```bash
# 服务器上构建补单工具（或在发布流水线与 shop-api 一同构建并部署到同一机器）
cargo build --release --locked --bin reconcile_payment

# 补单指定商户订单号（支持 --order-no 与位置参数两种写法）
./target/release/reconcile_payment --order-no HP202612280000002
./target/release/reconcile_payment HP202612280000002

# 查看用法帮助（退出码 0）
./target/release/reconcile_payment --help
```

- **环境要求**：`DATABASE_URL`（运行 DML 账号，指向业务库对应 schema；如需指定非默认 schema 可在 URL 传 `options=-c%20search_path%3D<schema>`）；平台参数来源为 `platform_config` 表时需提供与线上一致的 `CONFIG_ENCRYPTION_KEY` 以解密；若走 env 兜底则需提供完整的 `WECHAT_APP_ID`、`WECHAT_PAY_MCH_ID`、`WECHAT_PAY_MCH_SERIAL_NO`、`WECHAT_PAY_PRIVATE_KEY`、`WECHAT_PAY_API_V3_KEY`、`WECHAT_PAY_PLATFORM_PUBLIC_KEY`、`WECHAT_PAY_NOTIFY_URL`（`WECHAT_PAY_API_BASE` 默认 `https://api.mch.weixin.qq.com`）。
- **输出与退出码**：`stdout` **只输出一行 JSON**，所有日志写 `stderr`（`RUST_LOG` 默认 `warn`，不含密钥与完整报文）。
  - `0`：已确认支付成功（`result="success"` 或 `idempotent_success`、`paid=true`），可安全重复执行。
  - `2`：查单完成但微信侧未支付/未成功（`code="WECHAT_PAY_NOT_PAID"` 或 `"WECHAT_TRADE_NOT_SUCCESS"`、`paid=false`），本地订单未改动——代表该单在微信侧实际未成功扣款，需按真实未支付核查，而非脚本故障。
  - `1`：执行异常（`PAYMENT_QUERY_TIMEOUT` 超时、`PAYMENT_AMOUNT_MISMATCH` 金额不一致、`ORDER_NOT_FOUND` 订单不存在、验签/上游/数据库/参数错误等），stdout JSON 含具体 `code` 与脱敏 `message`，本地订单状态与金额保持原样。
  - 成功 `stdout` 示例：
    `{"code":"PAYMENT_QUERY_SUCCESS","result":"success","message":"查单确认支付成功，已按幂等逻辑完成改单","paid":true,"order_id":123,"order_no":"HP202612280000002","order_status":"paid","pay_amount":2,"transaction_id":"420000...","trade_state":"SUCCESS"}`
- **补单后核对 SQL（只读）**：

```sql
SELECT o.order_no, o.status AS order_status, o.pay_amount,
       p.transaction_id, p.pay_amount AS payment_amount, p.status AS payment_status, p.paid_at
FROM orders o
LEFT JOIN payment p ON p.order_id = o.id AND p.status = 'success'
WHERE o.order_no = 'HP202612280000002';
```

- **顺序建议**：新代码部署上线后，配置修复自动热生效（`RealWechatPayGateway` 每次经 `PlatformConfigProvider` 读库/env），可任选其一或组合恢复卡单：
  1. 立即执行 `reconcile_payment --order-no HP202612280000002` 主动补单（退出码 0 即已补为已支付；也可由微信后台「重新发送通知」触发新回调逻辑补单）；
  2. 若用户仍在小程序端停留支付页，前端也可调用 `POST /mp/orders/{order_id}/query-payment` 自助触发查单改单（受上述限流保护）。

### 26.5 回退方案与兼容性

- **代码回退**：本次无数据库迁移、无表结构变更、无破坏性写入；回退 `shop-api` 代码与摘除 `reconcile_payment` 二进制即可回到基线，已按幂等逻辑改为 `paid` 的订单保持 `paid`，不需要也不允许手工回改订单状态。
- **兼容性**：
  - 回调成功应答保留原有 `result/order_no/transaction_id/order_status/anomaly` 字段，仅新增 `code="SUCCESS"`、`message="成功"`；既有 200/400/401/404/409 非内部错误码与 `code` 字符串全部保持不变；原 500 内部异常改为 503（仍属非 2xx，微信重试策略不变）。
  - 平台参数库内存储格式与 `metadata`（含 `pem_type="certificate"`、证书序列号与有效期）保持不变；无需重存已有配置，部署后立即兼容三种格式。

### 26.6 测试与自检结果（隔离 PostgreSQL 17 实测）

- **新增测试共 15 项**：
  - `shop-infra` 单元测试 **4 项**：`platform_spki_accepts_spki_pkcs1_and_certificate`（三种格式规范化得到完全一致的 SPKI 且支持 `\n` 转义，证书元数据保持不变）、`platform_spki_rejects_invalid_cert_pkcs1_and_non_rsa`（假证书、截断 DER、EC 证书、EC 公钥、假 PKCS#1、尾部多余数据均拒绝且不泄露原文）、`platform_key_three_formats_verify_notify_and_bad_key_not_internal`（三种格式 + `\n` 转义真实网关回调验签通过，坏证书报 `WECHAT_PLATFORM_KEY_INVALID` 且非 Internal）、`query_transaction_real_http_verifies_signature_and_maps_outcomes`（本地 HTTP 服务校验商户 GET path+query 请求签名、平台响应验签、SUCCESS/NOTPAY/404/伪造签名/订单号不符/超时全分支）。
  - `crates/api/tests/payment_recovery_tests.rs` 集成测试 **11 项**：三种公钥格式保存+自检+真实网关回调与幂等重放、非法证书/EC 证书保存 400 与 env 坏证书自检 fail、DB 异常回调 503 非 500 且恢复后重推成功幂等、回调 panic 与坏平台密钥均不返回 500 且不泄露密钥/报文、主动查单成功改单幂等与回调跨通道幂等、金额不一致不改单并记异常、未支付/`USERPAYING`/`CLOSED`/微信 404/响应验签失败不改单且无异常误报、非本人 403/未登录 401/不存在 404 且不调上游、频率限制 429（订单级+用户级独立桶）且在触发前拦截上游请求、超时 504 不误改单、补单二进制 `reconcile_payment` 子进程端到端（证书/PKCS#1/SPKI 三种 key 补单成功与幂等、金额不一致退出码 1 且不改金额与状态、未支付退出码 2、订单不存在退出码 1）。
- 静态检查：`cargo fmt --all -- --check` 通过；`cargo clippy --workspace --all-targets --locked -- -D warnings` 通过。
- 全量测试：`cargo test --workspace --locked`（真实连接本地隔离 PostgreSQL 17，未跳过集成测试）**605 项通过、0 失败**（既有 590 项零回退 + 新增 15 项）。
- **查单真实 HTTP 用例时序策略（2026-12-31 稳定化，仅测试）**：`query_transaction_real_http_verifies_signature_and_maps_outcomes` 正常查单分支使用 5s 秒级超时余量，超时映射断言单独切换为 500ms 短超时并配 10s 显式长延迟脚本（确定差距 9.5s）；断言不删减、不 ignore、不加重试，生产超时语义不变（`WECHAT_PAY_QUERY_TIMEOUT_MS` 默认 `10000`）。
- 未验证边界：真实微信商户平台线上网络联调与生产部署本身由发布窗口执行（本次仅完成本地真实 PG 与模拟微信 HTTP/协议级全链路验证）；前端「主动查单」按钮接入不在本次后端范围内。

## 27. 用户标签模块第一期（product-12-tags，2026-12-28）

权威依据：`docs/product/product-12-tags-requirements.md` v0.3（T-01~T-14 已确认）与 `docs/product/product-12-tags-design.html`。基线说明：实施基线已同步至最新 `origin/main`（`93de572`），其中已包含 v0.3 已确认规格全文；派工提及的 `b18c31e` 提交对象在当前仓库与远端引用列表中均不存在（内容经核对与库内 v0.3 T-01..T-14 已确认版本一致）。因 `93de572` 已占用 `TECH.md` 第 26 节，本节顺延编号为第 27 节。派工范围优先于文档处：T-06 的按标签发券（`target=tag`）券侧逻辑不在本轮；券引用校验仅落地服务端接口抽象（`CouponTagReferenceGateway`），生产默认 `NoopCouponTagReferenceGateway` 返回空引用，测试与后续券模块可注入实现。

### 27.1 本轮范围与边界

- **已实现**：四层标签（`trade`/`behavior`/`source`/`manual`）数据模型与软删除、100 全局上限、单用户 20 上限、trim 后全局唯一同名冲突（`lower(name)` 部分唯一索引）；标签 CRUD、启停、同层不可撤销合并（源被券引用禁止合并与删除）；手动打标/移除、批量手工打标；白名单自动规则校验与真实 SQL 命中/取消判定；规则保存后同步即时全量重算、手动重算入口、每日 03:00（Asia/Shanghai）全量重算进程内调度，以及供后续事件接入调用的 `TagService::recalculate_user_tags` 服务方法（单用户重算同样走单标签锁与幂等差集写入）。
- **权限与审计**：`tag:read` / `tag:manage` / `tag:assign` 逐接口服务端校验；写操作、打标/移除、重算、合并各写审计；403 写失败操作日志；审计只记字段与数量。
- **用户域联动**：`GET /admin/users` 支持 `tag_ids` 多选筛选并返回 `items[].tags`；`GET /admin/users/{id}`（含启用/禁用返回的 `AdminUserDetail`）返回 `tags`。分页、既有过滤与手机号脱敏规则不变（`phone_masked`，完整手机号不新增暴露）。
- **明确不在本轮（未做）**：
  - 券侧 `target=tag` 发放、券模板标签绑定存储与按标签发券 API（原 403/501 不做）——**2027-01-02 按负责人批准范围更正（见 §42）**：按标签发券已单独定案为「异步批次 + 发放时点成员快照 + 超预算整批拦截 + 失败可重试幂等」契约，新增 `coupon_tag_grant_batch` / `coupon_tag_grant_item` 两张表；旧 `POST /admin/marketing/coupons/{id}/grant` 保持仅支持 `users/all` 不变，按标签走独立批次接口。当前仅完成接口契约与数据设计、尚未实现；券引用校验仍由 `CouponTagReferenceGateway` 承担，§42 决定实现时改为查询批次表引用模板，使标签删除/合并的 409 `TAG_IN_USE` 真正生效（此前生产默认空引用，仅由注入网关测试验证拦截与提示）。
  - 小程序/消费端展示与筛选（C 端 `/mp/*` 响应无 `tags` 字段，已有集成测试验证）。
  - 注册渠道字段（`register_channel` 规则条件一律 400 `TAG_RULE_FIELD_UNSUPPORTED`，提示本期不可用）。
  - 用户明细导出按标签筛选/导出（`/admin/users/export` 未接入标签条件）。
  - 支付成功/退款/取消/加购等订单与营销业务事务内的事件钩子未接入（本轮派工第 2 项指定触发时机为规则保存即时重算 + 每日 03:00 全量重算；两时点之间的规则未命中变化由每日 03:00 或手动重算收敛，`recalculate_user_tags` 已就绪供后续单点接入）。
  - 外部告警 Webhook（重算连续失败告警以 `tracing::error!` 结构化 `ALERT tag recalculation failed after retries` 日志落地）。

### 27.2 数据表、约束、索引与迁移回退

迁移文件：`migrations/20261228120000_create_user_tag_module.up.sql` / `.down.sql`（可逆，已验证 down → up 与全新 schema 下 `sqlx::migrate!`（`bin/migrate` 同一 `run_migrations` 机制）全量执行通过）。迁移与运行账号隔离沿用既有 `migrate` 二进制（`MIGRATION_DATABASE_URL`）与应用 `DATABASE_URL` 分离约定；运行账号仅业务 DML（应用代码不向 `user_tag_member_log` 发 UPDATE/DELETE/TRUNCATE）。

| 表 | 主键与唯一约束 | CHECK 与关键字段 | 索引 | 说明 |
| --- | --- | --- | --- | --- |
| `user_tag` | PK `id`；`uk_user_tag_name` 唯一部分索引 `(lower(name)) WHERE deleted_at IS NULL` | `layer IN (trade,behavior,source,manual)`；`status IN (enabled,disabled,merged)`；`ck_user_tag_name_len char_length(name) BETWEEN 1 AND 16`；`ck_user_tag_rule` 手工层 `rule_json IS NULL`、自动层 `rule_json` 非空且为 JSON object；`ck_user_tag_merge (status='merged') = (merged_into IS NOT NULL)`；`member_count >= 0`；`rule_version >= 1` | `idx_user_tag_layer_status (layer,status,id DESC) WHERE deleted_at IS NULL`、`idx_user_tag_auto_status (status,id) WHERE deleted_at IS NULL AND layer<>'manual'` | 存 `description`（≤200 字）、`rule_version`、`member_count`（由服务回写非实时 COUNT 展示）、`last_run_at`、`last_run_status`、`merged_into`（自引用 FK）、`created_by/updated_by`、`deleted_at` |
| `user_tag_member` | 复合 PK `(user_id, tag_id)`（无硬重复行） | `source IN (auto,manual,merge)`；`tag_id` 引用 `user_tag(id)`（模块内 FK）；`user_id` 逻辑关联 `"user"`（跨模块不建 FK） | `idx_tag_member_tag (tag_id, matched_at DESC, user_id)`、`idx_user_tag_member_user (user_id, tag_id)` | 自动重算只增删 `source='auto'`，`manual`/`merge` 不动（手动优先与合并迁入保护） |
| `user_tag_member_log` | PK `id`（只追加） | `action IN (add,remove,merge_in)`；`source IN (auto,manual,merge)` | `idx_tag_member_log_user (user_id,id DESC)`、`idx_tag_member_log_tag (tag_id,id DESC)` | 触发器 `trg_user_tag_member_log_append_only`（BEFORE UPDATE OR DELETE）与 `trg_user_tag_member_log_no_truncate`（BEFORE TRUNCATE）执行 `user_tag_member_log_append_only()` 抛 SQLSTATE `55000`（对表属主与迁移账号同样生效） |
| `user_tag_rule_run` | PK `id` | `"trigger" IN (event,schedule,manual,rule_save)`；`status IN (running,success,failed)`；`scanned/added/removed >= 0`；`tag_id` 模块内 FK | `idx_tag_run_tag (tag_id,id DESC)` | 每次重算在成员事务内写 1 条 `success` 行；每次失败尝试在独立短事务写 1 条 `failed` 行并记 `error`（截断 500 字）；`user_tag.last_run_status`/`last_run_at` 取最近全量重算结果，`last_run_error` 读取最新一条 run 的 `error` |

跨模块关联（`"user"`、订单、等级等）均逻辑关联不建跨模块外键。`down.sql` 按依赖逆序删除 4 表（连带行级/语句级触发器）、删除函数 `user_tag_member_log_append_only()`，并清理 `permission` 中 `tag:read/tag:manage/tag:assign` 三行及对应 `role_permission`（与 `platform_config` 回退约定一致；注意若运行期曾给自建角色分配这三个权限，down 会一并删除这些角色的对应授权行，回滚前须确认）。

权限种子：三码均为 `type='button'`、`parent_code='user:menu'`、`module='user'`、`sort_no` 14/15/16，同时写入 `PERMISSION_CATALOG` 与 `permission` 表（幂等 `ON CONFLICT DO NOTHING`）；预置只读审计角色（`role_id=5`，`audit_readonly`）在迁移中补授 `tag:read`；超管由 `is_super` + `PERMISSION_CATALOG` 自动具备三码。既有 `settings` 权限树总节点断言相应由 42 更新为 45（仅新增 3 个权限行，既有预置角色权限不变）。

### 27.3 状态机、生命周期与计数口径

- **创建**：`name` trim 后 1–16 个 Unicode 字符，落库存 trim 后值；`manual` 层禁止携带 `rule`；自动层必须携带合法白名单 `rule`，初始 `rule_version=1`。`status` 默认 `enabled`（创建时允许 `enabled`/`disabled`）。非手工标签创建且为 `enabled` 时立即执行一次 `trigger='rule_save'` 的全量重算后再返回最新详情。
- **上限口径**：
  - 全局 100：统计 `user_tag WHERE deleted_at IS NULL`（**含停用、含已合并源行，不含已软删**）；创建在全局元数据事务锁内先数再插，超出返回 409 `TAG_LIMIT_EXCEEDED`；软删后释放名额。
  - 单用户 20：统计 `user_tag_member` 中标签 `deleted_at IS NULL AND status <> 'merged'` 的成员数（**含停用冻结成员、含自动成员、含合并来源成员，不含已软删标签**）；手工打标新增时按 `现有数 + 本次净新增数 <= 20` 校验，超限整批回滚并返回 409 `USER_TAG_LIMIT_EXCEEDED`。
- **唯一同名**：名称 trim 后全局唯一（不区分层，`lower(name)` 大小写不敏感部分唯一索引），冲突返回 409 `TAG_NAME_DUPLICATE`；软删后同名可重新创建（分配新 `id`）。
- **停用（`PATCH status=disabled`）**：规则与成员保留、成员冻结，不再参与 `tag_ids` 用户筛选与手动打标选择；每日与手动/保存重算均跳过非 `enabled` 标签（返回 `skipped` 不改成员）。重新 `PATCH status=enabled` 立即全量重算一次。
- **软删除（`DELETE`）**：校验未删除、非 `merged`、未被券引用（网关返回空引用才放行）；置 `deleted_at=now` 并将 `enabled` 置为 `disabled`（自动标签同时停用规则），`member_count` 保留软删时点值，成员行与日志保留但所有列表/详情/筛选/打标/名额计数均因 `deleted_at IS NULL` 条件不再生效。已合并源标签不可软删（409 `TAG_MERGED`）。
- **合并（同层、不可撤销）**：源与目标必须都存在未软删、同层且 `status='enabled'`；源被券引用（含合并预览）返回 409 `TAG_IN_USE` 并列出引用模板。`confirm != true` 只返回预览不改动数据；`confirm == true` 在单个事务内按 `id` 升序锁源与目标行并复核状态后执行：源中不在目标的成员以 `source='merge'` 写入目标（已存在目标成员保持原来源不重复），新增目标成员写 `merge_in` 成员日志，源成员行删除并为源写 `remove` 日志；目标 `member_count` 重算回写，源置 `status='merged'`、`merged_into=target_id`、`member_count=0`；写 1 条 `tag.merge` 操作日志。合并后源标签只读：不可 `PATCH` 编辑/启停（含改回 `enabled`）、不可再合并、不可删除，系统无反合并接口。因目标成员并入为 `source='merge'`，后续目标自动重算不会将其移除。
- **手工打标与移除**：仅允许 `layer='manual'` 且 `status='enabled'` 且未软删的标签（自动层标签一律 400 `TAG_AUTO_READONLY`；停用或已合并标签 400 `TAG_DISABLED`；不存在或软删 404 `TAG_NOT_FOUND`）。原因选填、trim 后 ≤100 字。重复打标幂等（`ON CONFLICT (user_id, tag_id) DO NOTHING`，已有该标签不重复写成员与成员日志）。移除手工标签原因必填（空或缺省 400 `VALIDATION_ERROR`，field=`reason`），仅删除 `source <> 'auto'` 的成员行，写 `remove` 成员日志；移除用户未拥有的标签幂等成功（`removed_count=0`）。
- **批量打标**：`user_ids` 去重后 1–500 个，`tag_ids` 去重后 1–20 个；原子整批语义（单个事务）：先按序锁全部 `user_tag` 再按序锁 `"user"`，逐用户计算净新增与 20 上限，任一用户超限则整批回滚返回 409 `USER_TAG_LIMIT_EXCEEDED`（不写部分成员、不写成功审计）。全部通过时一次性插入并仅为真实插入的成员写成员日志，每个有新增标签的用户写 1 条 `tag.assign` 操作日志（与 TAG-N-11 的 3 用户 3 日志一致）。

### 27.4 自动规则白名单与命中口径

`rule_json` 存储规范结构 `{"match":"all","conditions":[{"field":"...","op":"...","value":...}]}`；请求体字段名兼容 `rule` 或 `rule_json`，值兼容上述对象或纯条件数组 `[...]`；`match` 仅允许 `"all"`（省略默认 `"all"`）；`conditions` 数量 1–5；同一 `field` 不可重复出现；字段必须属于标签对应层（跨层字段 400 `TAG_RULE_FIELD_UNSUPPORTED`）；`rule_version` 仅在 `rule_json` 内容实际变化时递增，保存后若标签为 `enabled` 立即执行 `trigger='rule_save'` 同步重算并返回重算后的详情。摘要字段 `rule_summary` 由条件白名单标签与阈值拼接（如 `累计实付金额 ≥ 100 元`）。

| 层 | 字段 `field` | 运算符 `op` | 值类型与范围 | SQL 口径（所有值参数绑定） |
| --- | --- | --- | --- | --- |
| `trade` | `total_paid_amount` | `gte`, `lt` | 整数元 `0–1,000,000,000`（内部 ×100 转分） | `COALESCE(SUM(orders.pay_amount - shipping_fee - refunded_amount),0)` 比较 `value*100`，仅 `paid_at IS NOT NULL` 订单 |
| `trade` | `paid_order_count` | `gte`, `eq`, `lt` | 整数 `0–1,000,000,000` | `COUNT(*)` 订单 `paid_at IS NOT NULL AND status NOT IN ('cancelled','refunded')` |
| `trade` | `last_paid_at` | `within_days`, `before_days` | 整数天数 `1–365` | `today_sh = (now AT TIME ZONE 'Asia/Shanghai')::date`，`d = today_sh - (MAX(paid_at) AT TIME ZONE 'Asia/Shanghai')::date`（`paid_at IS NOT NULL`）：`within_days` 要求存在下单且 `d <= N`（第 30 天 23:59 命中，第 31 天自然日重算不再命中）；`before_days` 要求存在下单且 `d > N`（从未下单两者均不命中） |
| `trade` | `member_level_id` | `in` | 非空正整数数组，长度 1–50 | `COALESCE(growth_account.level_id, 最低启用等级 id)` `= ANY(ids)`；最低启用等级按 `member_level.status='enabled' ORDER BY threshold ASC, id ASC LIMIT 1`，不直接读 `user.level_value` |
| `behavior` | `cart_item_count` | `gte` | 整数 `1–99` | `COUNT(cart_item)` where `user_id = u.id` |
| `behavior` | `unused_coupon_count` | `gte` | 整数 `1–99` | `COUNT(coupon_instance)` where `user_id = u.id AND status='unused' AND valid_to >= now`（时钟取服务注入时钟，过期即取消） |
| `behavior` | `pending_pay_order_count` | `gte` | 整数 `1–99` | `COUNT(orders)` where `user_id = u.id AND status='pending_pay'` |
| `behavior` | `approved_topic_count` | `gte` | 整数 `1–99` | `COUNT(community_topic)` where `user_id = u.id AND status='approved'` |
| `behavior` | `exchange_order_count` | `gte` | 整数 `1–99` | `COUNT(exchange_order)` where `user_id = u.id AND status='completed'` |
| `source` | `has_distributor_relation` | `eq` | 布尔 `true/false` | `EXISTS` / `NOT EXISTS (SELECT 1 FROM distributor_relation WHERE user_id = u.id)` |
| `source` | `registered_days` | `gte`, `lt` | 整数 `1–3650` | `((now AT TIME ZONE 'Asia/Shanghai')::date - (u.registered_at AT TIME ZONE 'Asia/Shanghai')::date)` 与 `N` 比较 |

SQL 拼接使用 `sqlx::QueryBuilder<Postgres>`，字段与运算符只由固定 `match` 分支产生，所有数值、日期、数组、时间戳均通过 `push_bind` 参数绑定，不接受前端传入列名或运算符片段。全量重算目标用户集为 `"user"` 表中满足全部条件（AND）的用户；成员新增与取消在同一事务内按集合差集执行：

1. 新增：`INSERT INTO user_tag_member (...) SELECT u.id, ... FROM "user" u WHERE <rule> ON CONFLICT (user_id, tag_id) DO NOTHING RETURNING user_id`，仅为 `RETURNING` 返回的真实新增用户批量写 `user_tag_member_log(action='add', source='auto')`（已有任何来源成员均不插入、不写日志）。
2. 取消：`WITH del AS (DELETE FROM user_tag_member m WHERE m.tag_id=$1 AND m.source='auto' AND NOT EXISTS (SELECT 1 FROM "user" u WHERE u.id=m.user_id AND (<rule>)) RETURNING m.user_id) SELECT user_id FROM del`，仅为真实删除的用户批量写 `action='remove', source='auto'`。`source='manual'` 与 `source='merge'` 永不触碰。
3. 同事务回写精确 `COUNT(*)` 到 `user_tag.member_count`、更新 `last_run_at`/`last_run_status='success'` 并插入 `user_tag_rule_run(status='success')`。

### 27.5 并发幂等、锁顺序、重算触发与失败回滚

- **并发幂等与原子性**：所有重算路径（`rule_save`、手动 `/recalculate`、每日 `schedule`、事件服务方法 `recalculate_user_tags`）都在单个数据库事务内先取 `pg_advisory_xact_lock(9_100_000_000_000 + tag_id)` 再 `SELECT ... FROM user_tag WHERE id=$1 FOR UPDATE`；同一标签的并发重算被串行化，后进入者在前者提交后按最新快照计算差集，因此重复/并发触发不重复打标、不重复写成员日志（新增/取消只写真实变化行），且成员、成员日志、`member_count`、运行记录同生共死（不会只打一半）。不同标签的重算锁互不阻塞。
- **手动打标并发安全与死锁避免**：
  - 锁顺序约定：手动打标/移除事务内先按 `id` 升序锁 `user_tag`（`FOR UPDATE`），再按 `"user".id` 升序锁 `"user"`（`FOR UPDATE`）；批量插入的 `(user_id, tag_id)` 对排序后执行，标签 `member_count` 统一在写入后按精确 `COUNT(*)` 更新。重算与合并只锁 `user_tag`、不锁 `"user"`，手动打标不取元数据锁，因此锁有向图无环。
  - 100 上限与改名的元数据锁为 `pg_advisory_xact_lock(9_000_000_000_000)`（创建/更新/软删/合并共用短事务），与重算锁区间（`9.1e12` 起）隔离；外部券引用网关调用在进入数据库事务与获取行锁**之前**执行，不持锁等待外部调用。
- **触发方式与运行记录**：
  - 规则保存即时重算：创建自动标签或 `PATCH` 修改规则（`rule_version+1`）/重新启用自动标签时，在标签事务提交后同步执行重算再返回详情；单次重算失败重试 3 次仍失败时不回滚已保存的规则本身，详情返回 `last_run_status='failed'` 与 `last_run_error`，成员保持上次成功结果（TAG-E-09）。
  - 手动重算：`POST /admin/tags/{id}/recalculate`（`tag:manage`）执行 `trigger='manual'` 重算并写一条 `tag.recalculate` 操作日志，返回最新 `TagDetail`。
  - 每日 03:00 全量重算：`shop-api` 启动时 `tokio::spawn` 循环，按 `shop_domain::tag::next_shanghai_0300(Utc::now())`（固定 UTC+8 下一 `03:00:00`，恰好 03:00 触发时顺延次日避免同轮重复）睡眠至到点调用 `run_daily_recalc()`；`run_daily_recalc` 逐个处理所有 `enabled`、未软删、非手工标签，单标签失败不影响其余标签继续执行（汇总返回 `{tags_total, succeeded, failed}`）。多实例同时触发或手动与定时并发时由单标签事务锁与差集写入保证幂等。
  - 重试策略：全量与单用户重算均最多尝试 3 次（首次 + 2 次重试，间隔 20ms）；4xx 领域/参数错误（如标签不存在、手工层标签）不重试；DB/连接类错误（`Internal`/`ServiceUnavailable`）每次失败记录一条 `user_tag_rule_run(status='failed', error=...)`；3 次均失败后置 `user_tag.last_run_status='failed'` 并输出 `ALERT` error 日志，不改 `member_count` 与成员关系。故障解除后再次重算成功即恢复 `success` 并正常收敛成员。
- **单用户服务方法（供后续事件接入）**：`TagService::recalculate_user_tags(user_id, trigger)`（`trigger` 取 `event`/`schedule`/`manual`/`rule_save`）对所有启用自动标签在该用户粒度做幂等差集更新（同一用户同一标签同样持单标签锁，与全量重算互斥串行，不破坏手动/合并来源，重复调用不重复打标）。用户不存在返回 404 `USER_NOT_FOUND`。

### 27.6 接口契约清单

所有标签接口均经 `Principal` 登录态校验（未登录 401 `UNAUTHORIZED`），并在 `TagService` 内逐接口精确校验权限（超管 `is_super` 放行；不自动做 `manage -> read` 或 `manage -> assign` 的权限推导）。

| 方法 | 路径 | 权限 | 请求要点 | 成功响应（均 200）与规则 |
| --- | --- | --- | --- | --- |
| GET | `/admin/tags` | `tag:read` | query：`layer`、`status`（`enabled/disabled/merged`）、`keyword`（名称模糊）、`page`（默认 1）、`page_size`（默认 20，上限 100） | `TagListResponse`：`{items:[TagDetail], total, page, page_size, stats:{total, enabled, auto, manual, covered_users}}`；`stats` 统计未软删全局标签与未软删非合并标签覆盖的去重用户数；`TagDetail` 含 `id, name, layer, description, rule, rule_json, rule_summary, rule_version, status, merged_into, member_count, last_run_at, last_run_status, last_run_error, created_by, updated_by, created_at, updated_at, deleted_at` |
| POST | `/admin/tags` | `tag:manage` | JSON：`{name, layer, description?, rule? \| rule_json?, status?}` | 返回 `TagDetail`；自动层 `enabled` 已同步完成首次重算 |
| GET | `/admin/tags/{id}` | `tag:read` | 路径 `id` | 返回 `TagDetail`；不存在或软删 404 `TAG_NOT_FOUND`（合并后的源标签仍可查看详情，`status='merged'`） |
| PATCH | `/admin/tags/{id}` | `tag:manage` | JSON：`{name?, description?, rule? \| rule_json?, status?}`；`layer` 创建后不可改（传 `layer` 忽略）；`status` 仅 `enabled`/`disabled` | 返回 `TagDetail`；规则变化或重新启用自动标签已同步重算；已合并源返回 409 `TAG_MERGED` |
| DELETE | `/admin/tags/{id}` | `tag:manage` | 路径 `id` | 软删返回含 `deleted_at` 的 `TagDetail`（自动标签 `status` 同时置 `disabled`）；被券引用 409 `TAG_IN_USE`；已合并 409 `TAG_MERGED` |
| GET | `/admin/tags/{id}/members` | `tag:read` | query：`page`、`page_size`、`keyword`（`user_no`/`nickname` 模糊）、`source`（`auto/manual/merge`） | `{items:[{user_id, tag_id, user_no, nickname, avatar_url, phone_masked, user_status, source, matched_at, rule_version, operator_id, reason, created_at, updated_at}], total, page, page_size}`；手机号仅脱敏字段；标签已软删 404 |
| DELETE | `/admin/tags/{id}/members/{user_id}` | `tag:assign` | `reason` 可放 query 或 JSON body `{"reason":"..."}`（必填 ≤100 字） | 同移除接口 `UserTagMutationResponse`；自动标签成员 400 `TAG_AUTO_READONLY` |
| GET | `/admin/tags/{id}/merge-preview` | `tag:manage` | query：`target_tag_id`（兼容 `target_id`） | `TagMergeResponse`：`{source_tag_id, target_tag_id, source_member_count, target_member_count, overlap_count, expected_new_count, added_count, target_member_count_after, requires_confirmation:true, merged:false}`；同样校验同层、启用与源未被券引用，不改数据 |
| POST | `/admin/tags/{id}/merge` | `tag:manage` | JSON：`{target_tag_id（兼容 target_id）, confirm:bool}` | `confirm != true`（含省略）：返回上述预览（200，`merged=false`）；`confirm == true`：执行合并并返回同结构（`merged=true, requires_confirmation=false`，`added_count` 为实际并入新增人数） |
| POST | `/admin/tags/{id}/recalculate` | `tag:manage` | 空 body 或 `{}` | 执行手动全量重算后返回最新 `TagDetail`（若重算失败 `last_run_status='failed'`）；手工标签 400 `TAG_AUTO_READONLY` |
| POST | `/admin/users/{id}/tags` | `tag:assign` | JSON：`{tag_ids:[...]（兼容单个 tag_id）, reason?}` | `UserTagMutationResponse`：`{tags:[UserTagBrief], added_count, removed_count:0, tag_count}`（`tags` 为该用户全部生效标签；`UserTagBrief` 含 `id, name, layer, source, status, matched_at`） |
| DELETE | `/admin/users/{id}/tags` | `tag:assign` | JSON `{"tag_ids":[...], "reason":"..."}`（兼容 `tag_id`）或 query `?tag_id=...&tag_ids=...&reason=...` | `UserTagMutationResponse`：`{tags, added_count:0, removed_count, tag_count}` |
| POST | `/admin/users/tags/batch` | `tag:assign` | JSON：`{user_ids:[...], tag_ids:[...], reason?}` | `{requested_user_count, requested_tag_count, affected_user_count, added_count, skipped_count}`（`added_count` 为新增用户-标签对数；`skipped_count = 去重用户数×标签数 - added_count`） |
| GET | `/admin/users` | `user:read`（不变） | 新增 query：`tag_ids`（支持重复参数 `tag_ids=1&tag_ids=2`、`tag_ids[]=1` 与逗号分隔 `tag_ids=1,2`）、`tag_match`（`any` 默认并集，`all` 取交集） | `AdminUserListResponse` 不变结构，`items[]` 新增 `tags:[UserTagBrief]`；`tag_ids` 只在 `enabled` 未软删标签成员中匹配（停用/软删标签筛选结果为 0），`total` 与分页按筛选后结果计算 |
| GET | `/admin/users/{id}` | `user:read`（不变） | 路径 `id` | `AdminUserDetail`（`user` flatten 到顶层），顶层新增 `tags`；`POST /admin/users/{id}/disable` 与 `/enable` 等返回 `AdminUserDetail` 的响应同样携带 `tags` |

说明：`POST /admin/users/{id}/tags` 与 `DELETE` 的响应均返回用户当前全部生效标签 `tags`（`deleted_at IS NULL AND status <> 'merged'`），停用标签会以 `status='disabled'` 出现在 `tags` 中表明成员冻结；`tag_ids` 筛选严格按 `enabled` 过滤。

### 27.7 权限与审计规则

- **403 失败审计**：缺少接口权限时在 `operation_log` 写入 `module='tag'`、`action=<目标接口动作>`、`result=0`、`error_code='FORBIDDEN'`、`object_id`（如有目标标签或用户 ID 则为其字符串，否则 NULL），不改业务数据。审计写库失败会打 `error` 日志但仍向客户端返回 403。未登录由 `Principal` 返回 401 `UNAUTHORIZED`（未进入业务层，与现有后台接口一致）。
- **成功与业务失败审计**：`module='tag'`，成功 `result=1`、`error_code=NULL`；业务 4xx 失败（如 400 规则/参数错误、409 同名/上限/券引用/已合并冲突）在业务事务回滚后通过独立连接写 `result=0`、`error_code=<业务错误码>` 的失败审计（仅字段与数量），便于追溯拒绝原因。
- **审计动作映射**：
  - `POST /admin/tags` → `tag.create`；`PATCH /admin/tags/{id}` 默认 `tag.update`，仅状态改 `disabled` 为 `tag.disable`、改 `enabled` 为 `tag.enable`（字段与状态同改时若 `status` 变化记对应启停动作）；`DELETE /admin/tags/{id}` → `tag.delete`；合并执行（`confirm=true`）→ `tag.merge`；手动重算 → `tag.recalculate`；手工打标/批量打标 → `tag.assign`（`object_type='user'`、`object_id=user_id`，批量按受影响用户逐人写）；手工移除 → `tag.revoke`（`object_type='user'`）。
  - 读接口 403 的拒绝动作：列表/详情/成员读取为 `tag.read`（合并预览的拒绝动作为 `tag.merge`）。
- **只记字段与数量，不落敏感值**：`insert_op_log` 对 `before_json`/`after_json` 再做一层键白名单过滤，仅允许以下键：
  `fields`, `changed_fields`, `layer`, `status`, `rule_version`, `member_count`, `added_count`, `removed_count`, `tag_count`, `tag_ids`, `merged_into`, `target_member_count`, `overlap_count`, `deleted`, `run_status`, `batch`, `limit`, `current_count`, `reason_recorded`。
  `object_label` 恒为 NULL；不写标签名称正文、描述正文、打标/移除原因正文（只记 `reason_recorded` 布尔）、手机号/昵称/openid 等个人数据，也不写规则阈值内的敏感明细。打标原因按规格保存于 `user_tag_member_log.reason`（成员审计轨迹）与 `user_tag_member.reason`（最近来源说明）。

### 27.8 错误码清单

统一错误响应沿用全局 `{code, message, request_id, field?, details?}`（不含 SQL/堆栈等内部细节）。

| HTTP | `code` | 触发条件 | 附加字段 / `details` |
| --- | --- | --- | --- |
| 400 | `VALIDATION_ERROR` | `name` trim 后非 1–16 字、`layer` 非法、`reason` 缺失/超 100 字、`description` 超 200 字、`tag_ids`/`user_ids` 为空或超单批上限、`status` 筛选值非法、`source` 非法、`trigger` 非法 | `field`（如 `name`、`layer`、`reason`、`tag_ids` 等） |
| 400 | `TAG_RULE_REQUIRED` | 创建自动层标签未提供 `rule` | `field: "rule"` |
| 400 | `TAG_RULE_NOT_ALLOWED` | 手工层标签创建/更新传 `rule`；对手工标签调用重算逻辑 | `field: "rule"` |
| 400 | `TAG_RULE_FIELD_UNSUPPORTED` | `register_channel`（提示本期不可用）、白名单外字段、条件字段不属于标签所在层 | `field: "rule"`，`details.field` 为问题字段代码 |
| 400 | `TAG_RULE_INVALID` | 条件数不在 1–5、`match` 非 `all`、同字段重复、运算符不支持、值非整数/布尔/非空 ID 数组或数值越界 | `field: "rule"`，`details.field` 为字段代码 |
| 400 | `TAG_AUTO_READONLY` | 对手工打标、手动移除、成员页移除、批量打标传入自动层（非手工）标签；或对手工标签重算 | `field: "tag_ids"` |
| 400 | `TAG_DISABLED` | 打标/批量/合并源或目标为 `disabled` 或目标为 `merged` 标签 | — |
| 400 | `TAG_STATUS_INVALID` | 创建或 `PATCH` 传入 `enabled`/`disabled` 以外的状态（如试图置 `merged`） | `field: "status"` |
| 400 | `TAG_MERGE_SELF` | 合并源与目标 `id` 相同 | — |
| 400 | `TAG_MERGE_LAYER_MISMATCH` | 跨层合并 | `details: {source_layer, target_layer}` |
| 401 | `UNAUTHORIZED` | 无 Bearer token、token 无效/过期/用户禁用 | — |
| 403 | `FORBIDDEN` | 已登录但缺少该接口要求的 `tag:read`/`tag:manage`/`tag:assign` | 写 `operation_log`（`result=0, error_code='FORBIDDEN'`） |
| 404 | `TAG_NOT_FOUND` | 标签 `id` 不存在或已软删除 | — |
| 404 | `USER_NOT_FOUND` | 打标/移除/单用户重算目标用户不存在 | — |
| 409 | `TAG_NAME_DUPLICATE` | 未删除标签中同名（trim 后、大小写不敏感）冲突（创建或改名） | `field: "name"` |
| 409 | `TAG_LIMIT_EXCEEDED` | 未软删标签总数达到 100（含停用）再创建 | `details: {limit: 100, current_count}` |
| 409 | `USER_TAG_LIMIT_EXCEEDED` | 手工/批量打标导致某用户生效标签超过 20（批量整批回滚） | `details: {user_id, current_count, limit: 20}` |
| 409 | `TAG_IN_USE` | 被 `CouponTagReferenceGateway` 返回的非空优惠券模板引用时执行删除、合并或合并预览 | `details: {references: [{template_id, template_name}], reference_count}` |
| 409 | `TAG_MERGED` | 对 `status='merged'` 源标签执行编辑/启停、删除、再次合并 | — |
| 500 | `INTERNAL_ERROR` | 存储连接/SQL 异常（重算内部捕获重试，只有直接接口的非重算类存储失败才透出） | 客户端 `message` 为通用文案，DB 详情仅入内部日志与 `user_tag_rule_run.error` |

### 27.9 测试覆盖与自检证据

- **测试环境**：本沙箱隔离 PostgreSQL 17.12（独立实例 `127.0.0.1:55439`，库 `hope_tags_test`，`max_connections=500`），`TEST_DATABASE_URL` 与 `DATABASE_URL` 均指向该隔离实例（`Common::require_env` 检查日志 `skip integration test` 出现 **0** 次，全部数据库集成测试实际执行未跳过）。
- **新增测试 25 项（全部通过）**：
  - `shop-domain` 单元 7 项（`crates/domain/src/tag.rs`）：白名单各层合法示例、register_channel 与白名单外字段 400、条件数 0/6/同字段重复/跨层字段/`match` 非 all、运算符与值类型/范围越界、手工层禁配规则与名称/原因/描述边界、对象与数组反序列化及摘要、`next_shanghai_0300` 时区边界（02:59:59→03:00、恰好 03:00 顺延次日、02:00→当天 03:00）。
  - HTTP + 数据库集成 13 项（`crates/api/tests/tag_tests.rs`）：CRUD/跨层同名与 trim 同名 409 `TAG_NAME_DUPLICATE`/改名冲突/1–16 字/手工禁规则与自动缺规则 400/软删后 404 与同名复用；100 上限含停用计数、超限 409 `TAG_LIMIT_EXCEEDED`、并发 3 路同时创建不超 100、软删释放名额；规则白名单 400 不落库；交易累计实付与订单数（扣退款、不含运费、取消与退款单不计订单数）命中与退款取消、规则修改 `rule_version+1` 即时重算取消；行为 5 字段/会员等级权威 `growth_account.level_id` 与回退/分销绑定/注册天数/`within_days` 时钟前进跨日自动取消与每日重算；手工打标与移除原因必填/幂等/自动标签人工打标与移除 400 `TAG_AUTO_READONLY`/单用户 20 上限 409/停用不可打标；批量打标 TAG-N-11 的 3 用户 3 成员 3 日志、幂等不重复写、含自动标签整批拒绝、逐用户上限整批 409 回滚与审计不落原因正文；逐接口权限分离（含 `tag:manage` 不可打标、`tag:manage` 不可读列表）与 401/403、403 失败审计计数；合并跨层/自合并/停用拒绝、预览人数（源/目标/重叠/预计新增）与 `confirm=false` 不改数据、`confirm=true` 执行与 `merge_in` 日志、已合并不可改回/再合并/删除、合并来源不受自动重算移除、手工层合并后仍可手工移除；用户列表 `tag_ids`（重复参数与逗号格式、any/all）筛选返回 `tags` 与分页总数一致、停用/软删不参与筛选、用户详情 `tags` 区分 `manual`/`auto`、手机号脱敏与 C 端 `/mp/me` 无 `tags`；成员日志 `UPDATE`/`DELETE`/`TRUNCATE` 全被触发器拒绝与 PK 防重复；标签迁移 down→up 可逆（表与权限种子清理重建）及 `sqlx::migrate!` 全新 schema 全量执行通过。
  - 服务级与并发集成 5 项（`crates/api/tests/tag_service_tests.rs`）：券引用网关拦截删除与合并（返回 409 `TAG_IN_USE` 并列引用模板名）与解除引用后放行、软删自动标签同时停用规则且保留成员；8 路并发规则重算与每日全量幂等（20 人仅 20 条 `add` 日志、无重复无半批）与并发取消（10 人仅 10 条 `remove` 日志）及停用标签不被每日任务重算；注入日志写入失败触发器验证重算整事务回滚（成员保持上次结果、`member_count` 不变、不留部分日志）、3 次尝试失败落 3 条 `failed` run 记录与原因、`last_run_status='failed'`、详情返回最近失败原因，撤除故障后重算恢复正常；`recalculate_user_tags` 重复投递只打一次只写一条日志与手工成员优先保留；20 个并发手工打标竞争满 20 上限恰好成功 10 个拒绝 10 个（`USER_TAG_LIMIT_EXCEEDED`）且全部标签 `member_count` 缓存与真实成员行数零漂移。
- **静态检查（退出码均为 0）**：`cargo fmt --all -- --check` 通过；`cargo clippy --workspace --all-targets --locked -- -D warnings` 通过（0 warning）。
- **全量测试（退出码 0）**：`TEST_DATABASE_URL=... DATABASE_URL=... cargo test --workspace --locked`：32 个测试套件全部 `ok`，**630 passed / 0 failed / 0 ignored / 0 filtered out**（既有基线 605 项零回退 + 新增 25 项全部通过；既有 `settings_tests` 仅权限树总数断言因新增 3 个权限码从 42 更新为 45）。
- **未做与未验证**：真实微信支付/退款回调触发标签自动重算（事件钩子未接入订单/营销写入链路，见 §27.1）、真实券模板引用拦截（券侧 `target=tag` 未建，网关默认空引用，拦截逻辑已由注入网关测试验证）、真实生产多实例部署压测、前端联调；由质量岗独立复核与验收。

## 28. 积分兑换商品绑定具体 SKU（2026-12-28）

> 代码范围：`crates/domain/src/marketing.rs`、`crates/infra/src/marketing/{exchange,model}.rs`、`crates/api/src/marketing/admin.rs`、`crates/api/src/routes.rs`、迁移 `migrations/20261228180000_exchange_goods_sku_binding.{up,down}.sql`、集成测试 `crates/api/tests/exchange_sku_tests.rs` 与 `marketing_tests.rs` 中的存量兑换回归。未改动 `admin-web/`、`miniprogram/`。

### 28.1 请求/响应与前端接入契约

- **后台列表与 C 端积分商城/兑换记录**：`ExchangeGoodsItem` 新增 `product_id: number|null`、`sku_id: number|null`、`product_name: string|null`、`spec_text: string|null`、`sku_code: string|null`、`sku_available_stock: number|null`、`legacy: boolean`；`ExchangeOrderItem` 新增 `product_id`、`sku_id`、`legacy`。`legacy = (sku_id IS NULL)`，由服务端计算，前端不可通过请求指定。
- **库存展示口径**：按三类库存源判定（见 §28.7）：① `sku_id` 非空（含显式绑 SKU 券类）时 `stock` 返回当前 SKU 可售库存 `max(inventory_balance.on_hand - inventory_balance.locked, 0)`，`sku_available_stock` 同值，`exchangeable` = 商品 `enabled` 且商品 `status='on_sale'` 未软删、SKU 未软删、可售库存 >0；② `sku_id` 为 NULL 且 `type='coupon'` 时，`stock` 为券模板剩余可发量 `max(total_qty - issued_qty, 0)`，`sku_available_stock=null`，`exchangeable` = 商品 `enabled` 且券模板 `status='enabled'`、fixed 有效期 `valid_to` 未早于当前时钟且剩余可发量 >0；③ `sku_id` 为 NULL 且 `type='goods'`（存量 legacy 实物）时，`stock` 为 `exchange_goods.stock` 自管库存、`sku_available_stock=null`，`exchangeable` 仍为 `enabled` 且自管 `stock >0`。三种情况下 `legacy` 均按 `(sku_id IS NULL)` 计算。
- **新建兑换商品** `POST /admin/marketing/exchange-goods`（`marketing:config`）：
  - 实物 `type='goods'`（或省略）仍必传正整数 `sku_id`（缺省、`null` 或 `<=0` 一律 400 `VALIDATION_ERROR`，`field="sku_id"`）；券类 `type='coupon'` 允许省略 `sku_id` 或传 `null`（落库 `sku_id` 与 `product_id` 均为 NULL），但此时不得单独传 `product_id`（否则 400 `field="sku_id"`）；券类显式传正整数 `sku_id` 时仍校验并写入 SKU 绑定。绑 SKU 时 `product_id` 可选，省略时由 SKU 权威推导，传入时必须等于 SKU 所属商品。
  - `name` 可省略或为空白：券类默认取关联券模板名称，实物默认取 `"{商品名} {规格名}"`（规格名空则只取商品名，按字符截断至 60 字）；传非空字符串时按自定义名保存（trim 后 1–60 字）。
  - `type` 可省略默认 `goods`（显式传入仍只接受 `goods|coupon`）；`points` 必填 `>0`；`stock` 可选非负整数（仅为兼容旧表单保留，SKU 绑定项与未绑 SKU 券类的履约与展示均不采用该列值）；`status` 默认 `enabled`。
  - `type='coupon'` 仍按原 DB CHECK 要求非空 `coupon_template_id`（缺失报 400 `field="coupon_template_id"`，模板不存在报 404 `COUPON_TEMPLATE_NOT_FOUND`），普通实物兑换使用 `type='goods'`（不可传 `coupon_template_id`）。券类不绑 SKU 时库存占用完全走券模板发放量；券类若显式绑定 SKU，则保留原「SKU 库存扣减与券发放同时生效」语义（见 §28.7）。
  - 未绑定 SKU 的新建限制只针对 `type='goods'` 实物商品（缺 `sku_id` 或伪造 `legacy:true` 均返回 400 `field="sku_id"`）；`type='coupon'` 不再强制 `sku_id`，与 UX8 已确认交互稿 §2.6 优惠券分支「仅提交 `type` 与 `coupon_template_id`」对齐。
- **编辑** `PATCH /admin/marketing/exchange-goods/{id}`（`marketing:config`）：支持 `name/points/stock/status`；可选传不同的 `sku_id` 将存量 legacy 绑定或更换 SKU（须通过完整 SKU 存在/上架/可售库存校验且启用态不重复），不支持传 `null` 解绑已绑定行；仅传 `product_id` 或相同 `sku_id` 时须与当前绑定商品一致。为便于运营止损，**目标为 `disabled`（停用）或在未换 SKU 情况下保持 `enabled` 仅改非绑定字段时不重复以 SKU 实时下架/缺货阻断保存**（兑换下单仍实时拒绝）；**停用项从 `disabled` 重新启用到 `enabled` 时**若未走换绑分支则重校 SKU 已上架且可售库存 >0，所有启用绑定均做同 SKU 查重。
- **关键词搜商品 → 列可售 SKU**（均只需 `marketing:read`，不依赖 `product:read`，避免积分运营角色额外授权）：
  1. `GET /admin/marketing/exchange-goods/products?keyword=<关键词>&page=1&page_size=20`：`keyword` 匹配 `product.name`、`spu_code` 或未删 SKU `code`（`ILIKE` 且 `%/_/\\` 已转义）；只返回已上架未删且至少有一个可售 SKU 的商品。响应 `{items:[{product_id,name,spu_code,main_image_url}], total, page, page_size, has_more}`。（UX8 起本期保留兼容旧弹窗；新兑换商品选择器改走 `GET /admin/products?only_sellable=true`，可售口径与本接口 `EXCHANGE_PRODUCT_OPTION_WHERE` 完全一致，见 §43.4 与 §43.8 取舍 6。）
  2. `GET /admin/marketing/exchange-goods/products/{product_id}/skus`：返回 `{items:[{sku_id,product_id,spec_text,sku_code,available_stock}], total}`，仅包含商品已上架未删、SKU 未软删且 `on_hand - locked > 0` 的 SKU（按 `sku_id` 升序，上限 500）；商品不存在/未上架或无可售 SKU 返回 `200 {"items":[],"total":0}`。
  - 前端也可复用既有 `GET /admin/products?keyword=...&status=on_sale` 与 `GET /admin/products/{id}`；推荐上述轻量接口以便只授营销权限并以 `inventory_balance` 为可售库存口径。前端提交时只需把选中项映射为 `{product_id, sku_id, name?, type:'goods', points, coupon_template_id?}`，`stock` 不再必填。

### 28.2 创建/编辑校验与错误码

| HTTP | `code` | 场景 | 附加字段 |
| --- | --- | --- | --- |
| 400 | `VALIDATION_ERROR` | 新建实物（`type='goods'`）缺 `sku_id` 或任意类型 `sku_id <=0`；券类缺 `coupon_template_id`；`points <=0`；自定义 `name` 超 60；`stock <0`；`product_id` 只在未绑 SKU 编辑/新建时单独出现（此时 `field=sku_id`） | `field`（`sku_id`/`coupon_template_id`/`points`/`name`/`stock`） |
| 409 | `COUPON_SOLD_OUT` | 兑换发券时券模板发放量已满（`issued_qty >= total_qty`），同事务回滚不扣积分、不残留限领计数 | — |
| 401 / 403 | 既有鉴权错误码 / `FORBIDDEN` | 未带后台令牌或令牌无效 / 缺 `marketing:read` 或 `marketing:config` | 无权限按既有规则落 `operation_log` |
| 404 | `SKU_NOT_FOUND` | `sku_id` 不存在、SKU 已软删或其商品已软删 | — |
| 404 | `COUPON_TEMPLATE_NOT_FOUND` | `type=coupon` 指定的券模板不存在 | — |
| 409 | `PRODUCT_NOT_ON_SALE` | 新建/改绑/重新启用时商品不是 `on_sale`（草稿或已下架） | — |
| 409 | `EXCHANGE_STOCK_INSUFFICIENT` | 新建/改绑/重新启用时 SKU 可售库存 `on_hand-locked <= 0`（或无 `inventory_balance` 行） | `details:{sku_id,available_stock}`（绑定校验分支） |
| 409 | `SKU_PRODUCT_MISMATCH` | 请求 `product_id` 与 SKU 所属商品不一致（或存量绑定数据损坏） | — |
| 409 | `EXCHANGE_SKU_DUPLICATE` | 同一 `sku_id` 已存在另一个 `status='enabled'` 的兑换商品（含并发新建、把重复停用项启用）；预检 + `uk_exchange_goods_active_sku` 唯一索引（SQLSTATE 23505）双重保障 | — |
| 404 | `EXCHANGE_GOODS_NOT_FOUND` | PATCH/兑换目标兑换商品不存在 | — |

说明：`uk_exchange_goods_active_sku` 只约束 `sku_id IS NOT NULL AND status='enabled'`。同一 SKU 可以保留历史 `disabled` 项；原启用项停用后允许新建或启用另一个绑定项，新启用项立即成为唯一有效绑定。未软删的 legacy 行 `sku_id` 全为 NULL，不受该索引影响。

### 28.3 兑换下单事务、幂等、并发与可追溯对账

`POST /api/points/exchanges`（`MpUser`）请求仍为 `{goods_id, idempotency_key}`：

1. **开启 PostgreSQL 事务** → `pg_advisory_xact_lock(hashtext('marketing:exchange:' || idempotency_key))` 串行化同一幂等键。
2. **幂等先查**：按 `idempotency_key` 查 `exchange_order`。已存在且 `user_id`、`goods_id` 均一致：返回原 `order`（含原 `exchange_no`）与当前积分余额，**不扣积分、不扣库存、不写流水**，即使之后商品下架或库存售罄也返回原成功单；`user_id` 不同或 `goods_id` 不同 → 409 `IDEMPOTENCY_CONFLICT` 并回滚。唯一索引 `uk_exchange_idem` 兜底。
3. **锁定兑换商品并判状态**：`SELECT ... FROM exchange_goods WHERE id=$1 FOR UPDATE`；不存在 → 404 `EXCHANGE_GOODS_NOT_FOUND`，`status != 'enabled'` → 409 `EXCHANGE_GOODS_UNAVAILABLE`（message「兑换商品已下架」）。先判 `exchange_goods` 停用再看 SKU 状态与库存。
4. **库存扣减（按库存源三选一）**：
   - **绑定 SKU（`sku_id` 非空）**：`SELECT ... FROM sku JOIN product LEFT JOIN inventory_balance ... FOR SHARE OF s, p` 校验绑定 `product_id` 一致、商品 `status='on_sale'` 且商品/SKU 未软删；任一不满足或 SKU 已被物理删除 → 409 `EXCHANGE_GOODS_UNAVAILABLE`（message「绑定商品已下架或不可兑换」）。随后原子执行 `UPDATE inventory_balance SET on_hand=on_hand-1, version=version+1, updated_at=$now WHERE sku_id=$1 AND on_hand - locked >= 1 RETURNING on_hand, locked`；0 行（可售不足，含被普通订单全部锁定的情况）→ 409 `EXCHANGE_STOCK_INSUFFICIENT`（message「SKU 可售库存不足」）。受影响 1 行则同事务插入 `inventory_ledger`：`biz_type='out'`、`change_qty=-1`、`on_hand_before/after`、`locked_before/after`（锁定量不变）、`doc_type='exchange'`、`doc_no=exchange_no`、`idempotency_key='exchange:' || exchange_no || ':' || sku_id`、`operator_name='points_exchange'`。
   - **未绑 SKU 券类（`sku_id` 为 NULL 且 `type='coupon'`）**：跳过 `exchange_goods.stock` 自管扣减与一切 SKU 库存动作，不产生 `inventory_ledger`；可兑换量与占用完全由下一步骤的 `coupon_template.issued_qty < total_qty` 原子条件更新承载（满额报 409 `COUPON_SOLD_OUT`）。
   - **未绑 SKU 存量实物（`sku_id` 为 NULL 且 `type='goods'`）**：沿用 `UPDATE exchange_goods SET stock=stock-1 ... WHERE status='enabled' AND stock>=1`；不足 → 409 `EXCHANGE_STOCK_INSUFFICIENT`，不触碰任何 SKU 库存。
5. **券与积分同事务**：券类按 §16 原规则校验模板启用/未过期、条件增加 `issued_qty`、检查每人限领并生成券实例与 `coupon_grant(channel='exchange')`；调用 `internal_point_change_on` 扣减 `goods.points`，积分不足映射 409 `POINTS_INSUFFICIENT`。
6. **落单与整体提交/回滚**：插入 `exchange_order(status='completed', product_id, sku_id, points, goods_name, goods_type, exchange_no, idempotency_key, coupon_instance_id)` 并读回明细，最后 `COMMIT`。外层对内部函数返回的所有 `Err` 统一显式 `ROLLBACK`，保证积分不足、券超发/限领/停用/过期、台账写入失败等任一错误都不会留下已扣 SKU 库存、部分积分扣减或流水。
7. **防超卖与死锁规避**：可售库存扣减与普通下单 `lock_stock_on` 同样以 `on_hand - locked >= qty` 条件更新同一 `inventory_balance` 行，普通下单锁定量会压缩兑换可用量。兑换事务内固定锁顺序为 `exchange_goods → sku/product(SHARE) → inventory_balance → coupon_template → point_account`；后台 `PATCH` 只更新 `exchange_goods` 单行（SKU 预校验在更新语句前完成），不与库存锁交叉成环。
8. **追溯与对账键**：`exchange_order.id / exchange_no` 为业务主索引；积分侧 `point_ledger(biz_type='exchange', biz_id=exchange_no, idempotency_key='exchange:'||exchange_no)`；库存侧 `inventory_ledger(doc_type='exchange', doc_no=exchange_no, biz_type='out', change_qty=-1, idempotency_key='exchange:'||exchange_no||':'||sku_id)`。成功绑定 SKU 的兑换一单严格对应「1 行 `exchange_order` + 1 行 `point_ledger`（02 内既有规则）+ 1 行 `inventory_ledger`（-1）」；未绑 SKU 券类一单对应「1 行 `exchange_order(product_id=NULL, sku_id=NULL)` + 1 行 `point_ledger` + 1 行 `coupon_instance` + 1 行 `coupon_grant(channel='exchange')` + 券模板 `issued_qty +1`」，且 `inventory_ledger` 为 **0** 行；未绑 SKU 存量实物为「1 行 `exchange_order` + 1 行 `point_ledger` + `exchange_goods.stock -1`」，同样不写 `inventory_ledger`。`inventory_ledger.biz_type='out'` 会被 07 出库/库存周转统计按既有口径计入出库。

### 28.4 存量 legacy 兼容规则

- 迁移把既有 `exchange_goods` 行的 `product_id/sku_id` 留为 NULL（不根据 `name` 猜商品）。这些行在所有后台/C 端列表、详情与兑换响应中带 `legacy=true`（`legacy` 定义始终为 `sku_id IS NULL`，本次不变）。未绑 SKU 存量实物（`type='goods'`）继续使用 `exchange_goods.stock` 自管库存、`status`、原 `type` 规则；未绑 SKU 券类（`type='coupon'`）自本次 P0 修复起 `stock` 展示值与可兑换余量改按券模板剩余可发量 `max(total_qty - issued_qty, 0)` 返回，下单占用改走 `issued_qty`（数据库 `exchange_goods.stock` 列原值保留不改写，详见 §28.7）。
- legacy 行可继续通过 `PATCH` 改名、调积分、启停；未绑存量实物行还可调自管 `stock`（未绑券类的 `stock` 入参仅更新兼容列，不影响展示与履约）。也可显式传一个合法 `sku_id` 完成绑定（绑定后转为 `legacy=false` 并受 SKU 库存规则约束）。接口不提供把已绑定行清空为未绑定（传 `null` 解绑）的能力，也不允许 `POST` 新建 `sku_id` 为空的 `goods` 实物项（即使请求体伪造 `legacy:true`）；`POST` 新建未绑 SKU 的 `coupon` 券类是本次明确放开的正式能力。
- **不批量自动转绑定**：只有运营显式对某行发起合法 `sku_id` 编辑才把 legacy 转为绑定项；转换校验要求 SKU 存在、商品上架、可售库存 >0 且不与其他启用绑定冲突。

### 28.5 迁移、锁影响、权限与回退预案

- **文件与 SQL 影响**：`20261228180000_exchange_goods_sku_binding.up.sql`：
  - `exchange_goods` 与 `exchange_order` 各加两个 `BIGINT NULL` 列（PostgreSQL 11+ 仅元数据变更，无全表重写）；各加 `ck_exchange_goods_sku_binding` / `ck_exchange_order_sku_binding`（先 `NOT VALID` 再 `VALIDATE`）。
  - 建部分唯一索引 `uk_exchange_goods_active_sku(sku_id) WHERE sku_id IS NOT NULL AND status='enabled'`、部分索引 `idx_exchange_goods_product(product_id)` 与 `idx_exchange_order_sku(sku_id, created_at DESC)`。跨模块引用按营销既有约定为逻辑关联，不加 `product/sku` 外键，避免跨模块删除耦合。
- **锁与超时**：`ALTER TABLE` 加列、加约束及 `DROP COLUMN/INDEX` 需短暂 `ACCESS EXCLUSIVE` 元数据锁；`CREATE UNIQUE/普通 INDEX`（非 `CONCURRENTLY`，因 `sqlx::migrate` 默认在事务中执行）在索引构建期间对目标表持 `SHARE` 锁，阻塞该表写入；`VALIDATE CONSTRAINT` 持 `SHARE UPDATE EXCLUSIVE` 锁（允许普通 DML）扫描两张表。`exchange_goods` 为运营配置小表，但仍应在低峰执行并由迁移账号配置有限 `lock_timeout`（如角色级 `ALTER ROLE <migration_user> SET lock_timeout='5s'` 后执行，完成后复位），锁等待超时则重试，不无限阻塞后台/兑换写入。
- **账号权限**：DDL 由迁移账号执行，应用运行账号只做 DML。本次未建新表/新序列，不新增授权面；需确认运行账号已具备既有订单库存链路所需的 `product/sku/inventory_balance` `SELECT`、`inventory_balance` `UPDATE`、`inventory_ledger` `INSERT`（单库同源账号已具备），迁移后验证一次积分兑换冒烟即可。生产迁移和回退须单独审批。
- **down 行为与数据丢失边界**：`down.sql` 先删三个新索引和两个 CHECK，再删 `exchange_goods` 与 `exchange_order` 的 `product_id/sku_id` 四列；**不删除**任何 `exchange_goods` 或 `exchange_order` 行，也不动 `product/sku/inventory_balance/inventory_ledger/point_ledger`。`exchange_order` 行保留（失去列内 SKU 快照），积分与库存台账仍可按 `biz_id/doc_no = exchange_no` 追溯。再次 `up` 会恢复可空列、CHECK 与索引，但无法凭空恢复 down 删除的列值，必须靠迁移前备份回填。
- **回退前置条件（防止已绑定项被当成 legacy 误履约）**：
  1. 回退应用二进制前先停用全部当前绑定 SKU 的启用项，避免旧代码将其当自管库存继续售卖：
     `UPDATE exchange_goods SET status='disabled', updated_at=now() WHERE sku_id IS NOT NULL AND status <> 'disabled';`
  2. 用迁移账号导出绑定映射归档（CSV/快照表均可，迁移回切恢复并核对完成后清理临时快照表）：
     `COPY (SELECT id, product_id, sku_id FROM exchange_goods WHERE sku_id IS NOT NULL ORDER BY id) TO STDOUT WITH (FORMAT CSV, HEADER);`
  3. 执行 `down.sql` 并核对 `information_schema.columns` 四列已移除、存量行数不变；回退应用版本。旧版本下历史未绑定 legacy 行仍可继续按自管库存兑换。
  4. 若要重新升级：部署含本功能的新二进制 → 执行 `up.sql` → 从步骤 2 的归档按 `id` 回填 `product_id/sku_id`（回填前确认目标 SKU 未与其他行违反 `uk_exchange_goods_active_sku`）→ 核验启用项绑定后按审批恢复上架。

### 28.6 本次验证与测试覆盖

- 新增 HTTP + 真实 PostgreSQL 集成测试文件 `crates/api/tests/exchange_sku_tests.rs`：最初 9 项（前 8 项在实现前首次执行 **8 failed / 0 passed**，第 9 项亦先复现 RED 后通过）；本次 UX8 P0 修复再新增第 10–14 项（见 §28.7），现共 **14 项**：
  1. `exchange_sku_search_and_binding_validation`：关键词按名称/SPU/中文/通配符转义搜已上架有货商品、权限隔离（无权限 403）、可售 SKU 过滤零可用/软删 SKU、`available_stock = on_hand-locked`、实物缺 `sku_id`（含伪造 `legacy:true`）拒绝、券类未绑定可创建且按券模板余量展示、`sku_id<=0` 与只传 `product_id` 拒绝、积分 0、SKU 不存在/软删、草稿/下架商品、商品与 SKU 不匹配、默认名称与自定义名称、后台列表绑定字段。
  2. `exchange_sku_duplicate_binding_concurrent_and_lifecycle`：6 路并发创建同一 SKU 恰 1 个成功、其余 409 `EXCHANGE_SKU_DUPLICATE`；重复项停用不能启用、原项停用后启用另一项成功、改自定义名/积分与积分负数拒绝。
  3. `exchange_sku_atomic_deduction_traceability_and_idempotency`：创建传 `stock=999` 但真实履约按 `on_hand=3, locked=1`；兑换后 `on_hand` 减 1、`locked` 不变、积分扣减；串行重放不重复扣/不重复写台账；同键改投其他 `goods_id` 409 `IDEMPOTENCY_CONFLICT`；`point_ledger` 与 `inventory_ledger` 各 1 行可对账；后台/用户侧记录与 C 端列表返回绑定字段和实时可售库存。
  4. `exchange_sku_concurrent_no_oversell_and_concurrent_replay`：可售 3（`on_hand=5, locked=2`）由 12 个不同用户 12 路并发抢兑，恰好 3 成功 9 个 `EXCHANGE_STOCK_INSUFFICIENT`，终态 `on_hand=2, locked=2`、只落 3 单、总扣积分 `3×points`；同用户同幂等键 10 路并发全部 200 且返回同一单、只扣一次积分和库存、只落 1 单。
  5. `exchange_sku_failure_codes_and_transaction_rollback`：积分不足 409 `POINTS_INSUFFICIENT` 且 SKU 库存回滚不变；商品转 `off_sale`、SKU 软删、兑换商品 `disabled` 分别验证 409 `EXCHANGE_GOODS_UNAVAILABLE`；创建后库存被全部锁定 409 `EXCHANGE_STOCK_INSUFFICIENT`；全部失败 0 张 `exchange_order`、0 行积分兑换流水、积分/库存台账零漂移。
  6. `exchange_legacy_unbound_keeps_original_behavior_and_marked_legacy`：存量未绑定 `goods` 行标记 `legacy=true`、继续扣自管 `stock`、不动 SKU 库存、积分正常扣，售罄报 `EXCHANGE_STOCK_INSUFFICIENT`，改库存/停用后报 `EXCHANGE_GOODS_UNAVAILABLE` 且保留 `legacy`。
  7. `exchange_legacy_coupon_still_issues_coupon_without_sku`：存量未绑定 `coupon` 行正常即时发券（`channel='exchange'`、关联模板与有效期）、按券模板 `issued_qty` 占用、不扣自管 `stock` 与 SKU 库存、不扣积分失败回滚并标 `legacy=true`。
  8. `exchange_sku_migration_reversible_and_preserves_existing_unbound_rows`：在独立 schema 先只执行本迁移之前的全部 `up` 并插入存量未绑定行，再执行本迁移 `up`（存量行保持 NULL 且数值不变）→ 验证数据库部分唯一索引 SQLSTATE 23505 与 disabled 不占名额 → 执行 `down`（四个新列与约束/索引移除、原行与库存保留）→ 再执行 `up`（四个可空列恢复）。
  9. `exchange_sku_update_disable_unavailable_and_legacy_rebind`：商品转下架且 SKU 全被锁定后，后台带完整 `product_id/sku_id` 表单改名及停用仍 200；重新启用依次校验商品上架（`PRODUCT_NOT_ON_SALE`）与可售库存（`EXCHANGE_STOCK_INSUFFICIENT`），恢复后启用成功；legacy 行绑定同 SKU 在原启用项存在时 409 `EXCHANGE_SKU_DUPLICATE`、原项停用后绑定成功并转为 `legacy=false`。
- 既有回归更新：`marketing_tests.rs` 原自管库存/发券/并发断言改由显式 `seed_legacy_exchange_goods` 直插存量行驱动，券模板缺失/库存负数校验先附合法 `sku_id` 以继续覆盖原校验分支，断言未绑定 `POST` 对 `type='goods'` 返回 400 `field=sku_id`；本次 `mkt_exchange_n03_n04_n14_e04_e23` 同步更新未绑券类断言为「发券后 `issued_qty` +1、券模板剩余量减 1、`exchange_goods.stock` 自管列保持原值不变」，未绑 `goods` 自管扣减断言保持不变；`mkt_decoration_gateway_auth_and_migration_reversible` 回退/恢复序列保持 `20261228180000.down → 20261225210000.down → 20261225200000.down → 20261225200000.up → 20261225210000.up → 20261228180000.up`（本次零迁移变更）。
- **查询计划核对（只读 `EXPLAIN (COSTS OFF)`，未执行 `ANALYZE`）**：商品检索走 `idx_product_published` + `Nested Loop Semi Join`，SKU 存在性与可售库存用 `idx_sku_product` 和 `pk_inventory_balance`（条件 `on_hand - locked > 0`）；单商品可售 SKU 列表为 `idx_sku_product (product_id, deleted_at)` → `pk_inventory_balance` 主键连接；启用 SKU 查重为 `Index Only Scan using uk_exchange_goods_active_sku`。关键词为前后 `%...%` 包含匹配，名称列不做不可用的前缀 B-tree 假设；运营后台小分页（默认 20，最大 100）可接受。
- **迁移 CLI 实测**：独立全新数据库执行 `MIGRATION_DATABASE_URL=... cargo run --locked --bin migrate` 成功写入 `_sqlx_migrations`（`version=20261228180000, success=true`）；随后手工执行本迁移 `down.sql`（4 个目标列均移除）与 `up.sql`（3 个索引均恢复）后再次执行 `cargo run --locked --bin migrate` 通过。
- **自检命令与结果（提交前实测，退出码均为 0）**：
  - `cargo fmt --all -- --check`：通过。
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`：通过（0 warning）。
  - `TEST_DATABASE_URL=postgresql://postgres@127.0.0.1:55439/hope_exchange_test cargo test --workspace`（本任务沙箱内独立启动的 PostgreSQL 17.12 实例，非共享/他人库；`Cargo.lock` 未改动）：**33 个测试套件全部 `ok`，639 passed / 0 failed / 0 ignored / 0 filtered out**；日志中 `skip integration test` 出现 **0** 次，数据库集成测试全部实际执行。基线（含首轮 8 个新测试）为 638 项全绿，补齐第 9 项生命周期测试后 639 项全绿，较 §27 记录的 630 项净增 **9** 项集成测试，既有测试零回退。普通合并最新 `origin/main`（含 `4ad7a65` Rust 1.101.0 工具链钉版）后，已在 `rustc 1.101.0` 下再次执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings` 与上述 `cargo test --workspace`，结果完全一致（639 passed / 0 failed / 0 skip）。该结果为本岗位自检证据，不替代质量岗独立复核放行；前端联调与真机不在本后端任务验证范围。

### 28.7 UX8 P0 修复：券类放开 SKU 绑定并按券模板承载库存

- **根因与口径取舍**：提交 `8e58361`（`feat(marketing): bind points exchange goods to SKU`）在 `admin_create_exchange_goods` 对 `goods` 与 `coupon` 一刀切强制 `sku_id` 必填，导致后台券类只提交 `type='coupon' + coupon_template_id` 时返回 400 `VALIDATION_ERROR field=sku_id`（「新建兑换商品必须选择具体 SKU」）。经核查，SKU 对券类的发券链路毫无作用（`grant_exchange_coupon` 只锁 `coupon_template` 并按 `issued_qty < total_qty` 发放与计限领），强行绑 SKU 反而会让发虚拟券去扣实物 SKU 库存、写实物出库 `inventory_ledger`，且绑定商品下架后券也无法兑换。UX8 已批准交互修订稿 §2.6 优惠券分支明确「不显示商品选择、可售规格、SKU 库存；保存仅提交 `type: 'coupon'` 与 `coupon_template_id`」。故按**路径 1（语义正确优先）**放开券类 `sku_id`，不走路径 2。
- **券类与商品类区分（既有字段，无新增 type）**：`exchange_goods."type"` 区分 `'goods'` / `'coupon'`（领域常量 `EXCHANGE_TYPE_GOODS` / `EXCHANGE_TYPE_COUPON`），`type` 与 `coupon_template_id` 在 `PATCH` 中不可变；`ck_exchange_goods_coupon` 保证 `type='coupon'` 必有 `coupon_template_id`、`type='goods'` 必无 `coupon_template_id`。注意 `coupon_template."type"` 是券面优惠类型（`full_reduction`/`no_threshold`），与兑换商品 `type` 无关。
- **新建契约（给 04 对齐）**：券类 `POST /admin/marketing/exchange-goods` 传 `{type:'coupon', coupon_template_id, points, name?, status?, stock?}` 即可成功（201/200 按既有路由返回 `ExchangeGoodsItem`）：
  - `sku_id`/`product_id` 省略或 `null` 时落库均为 NULL；显式传 `sku_id` 为正整数时仍走完整 SKU 绑定校验与扣库存语义（向后兼容历史显式绑 SKU 券）；`sku_id<=0` 报 400 `field=sku_id`；只传 `product_id` 不传 `sku_id` 报 400 `field=sku_id`。
  - `name` 省略或空白时默认取券模板名称（trim 后校验 1–60 字，超长报 400 `field=name`）；券模板不存在返回 **404 `COUPON_TEMPLATE_NOT_FOUND`**（`load_exchange_coupon_template`，注意与下单时模板被删/停用 409 `COUPON_TEMPLATE_UNAVAILABLE` 区分）。
  - 落库 `stock` 兼容列：显式传 `stock` 时校验 `>=0` 后原样存列；省略时写入创建时刻券模板剩余量 `max(total_qty-issued_qty, 0)`。该列对未绑 SKU 券类**仅作回退兼容存储**，展示与兑换履约均不读它。
  - 响应与列表 `ExchangeGoodsItem`：`legacy` 仍为 `sku_id == null`（**未绑券类的 `legacy` 为 `true`，04/05 不得把 `legacy` 当作实物自管库存的判断条件**，请用 `type === 'coupon'` / `goods_type === 'coupon'` 判断）；`stock` 返回券模板实时剩余可发量 `max(total_qty - issued_qty, 0)`，`sku_available_stock` 为 `null`；`exchangeable` = 本项 `status='enabled'` 且券模板 `status='enabled'` 且非（`valid_type='fixed'` 且 `valid_to < now`）且剩余可发量 `>0`。
  - `PATCH /admin/marketing/exchange-goods/{id}`：券类未绑 SKU 时可改 `name/points/stock/status`（`stock` 仍只改兼容列）；显式传新 `sku_id` 可转为 SKU 绑定券（之后按 SKU 扣库存 + 发券双占用，`legacy=false`）；不支持传 `sku_id:null` 解绑已有 SKU；单独传 `product_id` 报 400 `field=sku_id`。未绑券类重新启用不校验 SKU，只受下单时券模板状态/有效期/余量约束。
- **兑换下单、幂等与错误码**：未绑 SKU 券类在 `execute_exchange` 中跳过 `deduct_exchange_sku` 与自管 `stock` 扣减，直接进入 `grant_exchange_coupon`（锁顺序 `exchange_goods(FOR UPDATE) → coupon_template(FOR UPDATE) → coupon_claim_counter → point_account`，不再触碰 `sku/product/inventory_balance/inventory_ledger`）。任何失败由外层事务整体回滚，`issued_qty` 与限领计数自动还原。错误码保持既有口径：
  - 409 `COUPON_SOLD_OUT`：券模板 `issued_qty >= total_qty`（并发下由条件 UPDATE 保证不超发）；
  - 409 `COUPON_TEMPLATE_UNAVAILABLE`：券模板不存在或非 `enabled`；
  - 409 `COUPON_EXPIRED`：`valid_type='fixed'` 且 `valid_to < now`；
  - 409 `COUPON_LIMIT_EXCEEDED`：超过 `per_user_limit`；
  - 409 `POINTS_INSUFFICIENT`：用户积分不足（券发放占用与限领计数全部回滚）；
  - 幂等键 `idempotency_key` 重放仍命中原 `exchange_order` 直接返回，不重复发券、不重复扣积分、不重复加 `issued_qty`。
- **迁移评估（结论：零 DDL，不改表、不占迁移序号）**：
  - `exchange_goods.sku_id` 与 `product_id` 自 `20261228180000` 起即为 `BIGINT NULL`，无 `NOT NULL` 约束；
  - `ck_exchange_goods_sku_binding` 为 `(sku_id IS NULL AND product_id IS NULL) OR (sku_id IS NOT NULL AND product_id IS NOT NULL)`，未绑券类两列同 NULL 合法通过；
  - `uk_exchange_goods_active_sku` 为部分唯一索引 `WHERE sku_id IS NOT NULL AND status='enabled'`，NULL 不参与唯一性，多个未绑券类可同时 `enabled` 而不冲突；
  - `stock` 为 `INT NOT NULL CHECK (stock >= 0)`，代码始终写入非负兼容值（默认券模板剩余量），无需放宽该列；
  - 三张券表（`coupon_template` / `coupon_instance` / `coupon_grant`）以及 `coupon_claim_counter` 结构完全未改，满足「不改三张券表以外既有结构优先、能代码解决不动表」约束。**up/down SQL：无；迁移序号冲突风险：无。**
- **对存量数据的影响**：
  - `type='goods'` 已绑 SKU 项：代码路径与 SQL 完全未变，零影响。
  - 显式绑定了 SKU 的 `type='coupon'` 项：`sku_id IS NOT NULL` 分支优先，仍扣 SKU 库存并发券，`legacy=false`，零影响。
  - 存量 `type='coupon' AND sku_id IS NULL` 的 legacy 行：数据库列值（含 `stock` 列、`product_id`、`sku_id`、状态、创建时间）零改写；行为上由「展示并扣 `exchange_goods.stock` 自管库存」切换为「展示券模板剩余量并按 `issued_qty < total_qty` 占用发券」。若某存量券模板本身 `issued_qty` 已接近 `total_qty`，上线后可兑余量按模板真实剩余量展示（这本身就是语义修正）；`exchange_goods.stock` 原数值仍原封不动保存在表中。
- **回滚方式（无需 DB down，秒级代码回退）**：
  1. 直接回退后端二进制到基线 `7da19d2` 即可恢复旧逻辑；由于本次从不改写未绑券类的 `exchange_goods.stock` 列，回退后存量 legacy 行会立即按原自管 `stock` 继续履约，无数据丢失。
  2. 唯一注意点：新版本上线期间若运营**新建了未绑 SKU 券类**（其 `stock` 列默认值是当时模板剩余量，可能与回退时点预期不符），建议在回退二进制前先执行可选止损 SQL（仅停用新上线后创建的未绑券类，不删数据）：
     `UPDATE exchange_goods SET status='disabled', updated_at=now() WHERE type='coupon' AND sku_id IS NULL AND created_at >= '<本次上线时间ISO8601>';`
     需要恢复上线时重新执行迁移检查（本次无新迁移）并部署新二进制即可。
- **新增测试与实测证据（本任务独立库 `ux8_be_coupon_p0` 真实 PostgreSQL）**：
  - 先写测试后改实现：基线实现（`7da19d2`）上 RED 实测——`exchange_sku_tests` 相关新增/调整项 **6 failed / 8 passed**，`marketing_tests::mkt_exchange_n03_n04_n14_e04_e23` **1 failed / 1 passed**（失败原因即未绑券类新建 400 `field=sku_id`）。
  - 最小实现后新增 5 项测试（`exchange_sku_tests.rs` 共 14 项全绿）：
    10. `exchange_coupon_without_sku_create_and_edit_by_template`：券类无 SKU（省略/`null`）新建成功、默认名称取券模板名、自定义名称与 trim 校验、`stock` 返回模板剩余量、`legacy=true`、`exchangeable` 随券模板状态/有效期联动；`PATCH` 改名/积分/启停正常，只传 `product_id` 或 `sku_id<=0` 拒绝，单独传 `sku_id` 走正常绑定转换；模板不存在报 404 `COUPON_TEMPLATE_NOT_FOUND`。
    11. `exchange_coupon_without_sku_exchange_and_occupancy_traceability`：不绑 SKU 券类兑换成功即时发券，`issued_qty +1`、模板剩余量 `-1`、自管 `stock` 列不变、`inventory_balance` 与 `inventory_ledger` 零变化、`exchange_order` 的 `product_id/sku_id` 为 NULL 且 `coupon_instance_id` 非空、`point_ledger` 与 `coupon_grant(channel='exchange')` 各 1 行；同幂等键重放返回原单不重复占用。
    12. `exchange_coupon_without_sku_stock_limits_and_rollback`：模板发完（`total_qty` 占满）报 409 `COUPON_SOLD_OUT`、模板停用报 409 `COUPON_TEMPLATE_UNAVAILABLE`、fixed 过期报 409 `COUPON_EXPIRED`、超每人限领报 409 `COUPON_LIMIT_EXCEEDED`、积分不足报 409 `POINTS_INSUFFICIENT`；全部失败场景 `issued_qty`、限领计数、积分余额、`exchange_order` 行数零漂移；本项 `disabled` 报 409 `EXCHANGE_GOODS_UNAVAILABLE`。
    13. `exchange_coupon_without_sku_concurrent_quota_no_oversell`：券模板余量 N 下多用户并发抢兑恰好 N 单成功、其余 `COUPON_SOLD_OUT`（或超个人限领拒绝），无超发、无 `inventory_ledger`；同一幂等键高并发只发 1 张券、只扣 1 次积分。
    14. `exchange_goods_and_sku_bound_coupon_keep_sku_inventory_rules`：实物无 SKU 新建仍 400 `field=sku_id`、正常绑 SKU 实物仍扣库存写流水；显式绑 SKU 的券类仍同时扣 SKU 库存（含 `inventory_ledger`）与券模板 `issued_qty`，缺货时拒绝发券且整体回滚。
  - 定向回归：`exchange_sku_tests`（14/14）、`marketing_tests`（19/19）、`oss_plan_c_tests`（7/7）、`product_admin_tests`（29/29）共 **69 passed / 0 failed / 0 ignored**；`shop-domain` 72 + `shop-infra` 97 共 169 项 lib 单测通过；`cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` 退出码均为 0。提交后在新 HEAD 上复跑结果见当次交接简报（本岗位自检证据，不替代 05 独立验收）。
- **给 04 / 05 的后续配合事项**：
  - **04（前端）**：券类新建/编辑表单维持只提交 `{type:'coupon', coupon_template_id, points, name?, status?}`（不传 `sku_id`/`product_id`/`stock` 即可）。但列表/详情/记录展示需去掉对 `legacy` 的一刀切实物文案假设：当前 `MarketingExchangeGoodsView.vue` 若以 `item.legacy`（或 `goods-stock-mode-hint` 中 `legacy` 分支）判断「早期兑换商品 / 自管库存」，未绑 SKU 券类会误显「自管库存」；请改为优先按 `item.type === 'coupon' && item.sku_id == null` 显示「券模板库存 / 按券模板余量发放」、绑定列显示「—（券模板发放）」；C 端兑换记录里未绑券类 `order.legacy === true` 但 `goods_type === 'coupon'` 且带 `coupon` 简要信息，应按券展示而非实物。新建失败现在只剩券模板 404 `COUPON_TEMPLATE_NOT_FOUND`（提示重新选择券模板）等常规错误，不再出现 `sku_id` 必填 400。
  - **05（质量验收）**：复验 P0 时建议覆盖：① 后台券类不选商品/SKU 直接保存成功（201/200），列表库存显示券模板 `total_qty - issued_qty` 而非「自管 stock」；② 小程序积分商城兑换该券：券包即时到账、`coupon_template.issued_qty` +1、对应实物 SKU `inventory_balance` 与 `inventory_ledger` 完全不变；③ 券模板停用/发满/积分不足时兑换拒绝且 `issued_qty` 与积分无残留；④ 实物类新建不选 SKU 仍返回 400 `field=sku_id`。注意 e2e 脚本（如 `marketing10-verify.mjs`）若断言未绑行 `legacy===true` 代表实物自管库存需按 `type` 区分；兑换未绑券单 `c.data` / `order` 断言用 `goods_type==='coupon' && sku_id===null` 更稳。

## 29. 时间体系统一（口径 A / TIME-A，2026-12-29）

### 29.1 口径与接口时间格式

- **存储层**：全部业务时刻列继续为 PostgreSQL `TIMESTAMPTZ`（UTC），Rust 内部类型继续为 `chrono::DateTime<Utc>`；不做任何历史数据迁移，不新增或修改迁移脚本。
- **API 时间点字段**：所有面向客户端的可序列化 `DateTime<Utc>` / `Option<DateTime<Utc>>` DTO 字段统一序列化为固定秒精度的北京时间 ISO8601（RFC3339）：`YYYY-MM-DDTHH:mm:ss+08:00`（例：`2026-12-29T11:01:05+08:00`）。
  - 选型理由：`T` 分隔 + `+08:00` 偏移是标准 RFC3339，浏览器（含 Safari/WebKit）与微信小程序 iOS/Android JSCore 的 `Date.parse` 均稳定支持；不使用空格分隔避免 WebKit `Invalid Date`；固定秒精度（`SecondsFormat::Secs`）不输出变长小数秒，与界面秒级展示一一对应。
  - **反序列化保持兼容**：只增加 `#[serde(serialize_with = ...)]`，`Deserialize` 保持 chrono 原生 `DateTime<Utc>` 实现（同时接受 `Z`、`+08:00` 及其他合法偏移）。因此请求体/查询入参回传、Redis 缓存回读、DB JSONB 回读完全不受影响。
  - 注意：`GET` Query 参数若以 `+08:00` 偏移传入，`+` 在 `application/x-www-form-urlencoded` 中会被解码为空格，客户端需标准百分号编码为 `%2B08%3A00`（管理后台 `apiRequest` 使用 `URLSearchParams` 会自动编码；后台筛选日界转换仍使用 `dayStartIso`/`dayEndIso` 生成 `...Z` UTC ISO，行为不变）。
- **纯日历日期标签（非时刻）**：`NaiveDate` 对应的 `stat_date`、`range_start`/`range_end`/`start`/`end`/`date`/`batch_date`/`last_batch_date`/`archive_cutoff_date`/`missing_dates`/`archived_dates` 继续保持 `YYYY-MM-DD`。理由：它们是北京自然日维度标签（区间首尾均含），拼上虚构的 `00:00:00` 会把日期区间误导为午夜时刻。同理 `settlement.period`（`YYYY-MM-DD` 结算批次键）保持原格式。
- **分析时间标签**：`shop_domain::analytics::shanghai_time_label` 改为委托统一 `format_beijing_datetime`，输出 `YYYY-MM-DD HH:mm:ss`（原先缺秒）；`data_updated_to_label` 随之带秒，延迟/降级提示文案中的批次时间同步带秒。
- **不改的协议/日志字段**：
  - `PrepayResponse.time_stamp`（微信 JSAPI `wx.requestPayment` 要求的 Unix 秒字符串）与 `PaymentNotifyEvent.success_time`（微信支付回调协议字段）不改；
  - `operation_log` 审计表内的 `before`/`after`/`details` JSONB 快照及 tracing 日志按口径不动；接口 DTO 顶层的 `OperationLogItem.created_at` / `OperationLogDetail.created_at` 已统一 `+08:00`。

### 29.2 后端统一时间层与历史 JSONB 兼容

- 新增模块 `shop_domain::time`（`crates/domain/src/time.rs`）：
  - `format_iso8601_beijing(DateTime<Utc>) -> String`（`YYYY-MM-DDTHH:mm:ss+08:00`）、`format_beijing_datetime(DateTime<Utc>) -> String`（`YYYY-MM-DD HH:mm:ss`）、`beijing_offset()`、`to_beijing()`；
  - 序列化适配器 `time::serde_beijing`（非空 `DateTime<Utc>`）与 `time::serde_beijing_opt`（`Option<DateTime<Utc>>`），与 `skip_serializing_if = "Option::is_none"`、`default` 合并写在同一个 `#[serde(...)]` 属性内。
- 覆盖范围：`crates/domain/src` 所有派生 `Serialize` 的 DTO 中全部 225 个 `DateTime<Utc>`/`Option<DateTime<Utc>>` 字段（订单、支付、退款/售后、发货、物流与订单日志、佣金/结算/提现/分销关系、积分/余额流水、成长值/等级、优惠券模板与实例与发券记录、积分兑换商品与记录、弹窗广告、社区/评论/审核日志、素材/分组/上传凭据、装修页面/版本/导航/主题/店铺/协议与同意记录、用户/地址/身份/状态日志/归档 `cutoff`、标签/标签成员、后台登录/账号/角色/操作日志、平台参数与自检、库存余额/流水/入库/出库/盘点、商品/分类/定时上下架与批量定时、分析缓存与新鲜度/导出任务等）均已接入；`shop-infra` 的 `PlatformKeyInfo.not_before/not_after`（位于 `metadata`）也已接入。
- 内部私有缓存 `infra/src/decoration/terms.rs::CachedTermItem`（私有 struct，仅存 Redis，不直接作为 HTTP 响应）不改 serde；其公开输出经 `TermsPublicItem` / `TermsVersionView` 等 DTO 序列化时统一转为 `+08:00`，无需清缓存。
- **历史 JSONB 中的 UTC 字符串（不做数据迁移）**：`platform_config` 平台公钥证书行的 `metadata` JSONB 中 `not_before`/`not_after` 历史落库值为 `...Z` 字符串。`infra/src/platform/service.rs::enrich_key_metadata` 在每次 API 读取出口将非空 `not_before`/`not_after` 原地重写为 `+08:00` ISO8601 字符串（保留 `fingerprint` 等其余键与 `expiry_status`/`days_remaining`），旧行原样保留在库中但接口输出恒为 `+08:00`。

### 29.3 前端统一时间层（admin-web 与 miniprogram 共用规则）

- **单一事实源**：`shared/time.ts`（纯 ES2020 函数，无外部依赖、不用 `Intl.DateTimeFormat`、不读取运行环境本地时区）。
  - `formatBeijingDateTime(input, placeholder = '—')`：输出北京时间 `YYYY-MM-DD HH:mm:ss`。内部解析支持带 `Z`/`+08:00` 等偏移的 RFC3339、以及无时区后缀的历史 `YYYY-MM-DD HH:mm[:ss]` / `YYYY-MM-DDTHH:mm[:ss]`（一律按 `+08:00` 解释而非浏览器本地时区）；换算用 `new Date(ms + 8*3600_000)` 的 UTC 分量，彻底规避午夜 `24` 点问题和非东八区系统时区错位。空值/非法值返回 `placeholder`（默认 `—`）。
  - `formatBeijingIso8601`（`YYYY-MM-DDTHH:mm:ss+08:00`）、`formatBeijingDate` / `beijingTodayDateStr`（自然日标签 `YYYY-MM-DD`）。
  - 输入控件与筛选日界转换统一收口：`isoToBeijingInput`、`beijingInputToIso`、`beijingInputAfterMinutes`、`beijingTodayAt`、`dayStartIso`、`dayEndIso`（`<input type="datetime-local">` / `<input type="date">` 原生值格式由浏览器控件规范约束，不属于展示文本）。相对倒计时（剩余 `mm:ss`）与相对天数（`注册 N 天`）逻辑不变。
- **双端落地与防漂移**：
  - `admin-web/src/utils/time.ts` 直接 `export * from '../../../shared/time'`；
  - `miniprogram/src/utils/time.ts` 由 `scripts/sync-shared-time.mjs` 生成（带生成声明头注释，正文与 `shared/time.ts` 逐字节一致），已提交 git；`miniprogram/scripts/build.mjs` 在 `tsc -p tsconfig.build.json` 前自动执行同步脚本，保证原生小程序 `rootDir=src` 编译与 `dist/` 内部相对 require 可用；`shared/time.test.ts` 含一致性单测与「禁止页面自拼时区偏移/截断时间/模板裸渲染时间字段」静态防回归测试。
- **页面收口（不自行拼格式）**：
  - admin-web：原 `formatShortTime`（`MM-DD HH:mm`）已删除，全部调用点直接改用 `formatBeijingDateTime`；`formatFullTime`（`utils/format.ts`）、`formatTimeLabel`（`utils/analytics.ts`）、`formatDateTimeZh`（`utils/platform.ts`，原先用本地 `getFullYear/getHours` 导致非东八区系统显示错误的 bug 已修复）均为仅委托 `formatBeijingDateTime` 的薄别名。`FreshnessBanners.vue` 与 `AnalyticsStatesView.vue` 改为 `formatTimeLabel(data_updated_to || data_updated_to_label)`，避免后端 label 字符串绕过格式化；`InventoryLedgerView.vue` 悬停 `:title` 不再裸显示原始 UTC 时间；`OrderListView.vue`、`AnalyticsExportsView.vue` 默认今日改用 `beijingTodayDateStr()`。
  - miniprogram：原 `formatMinuteBj`、`formatBjMinute`、`formatMpTime`、`shortBjDate` 已全部删除，页面与工具统一调用 `formatBeijingDateTime`。优惠券 `valid_to` 原先在 `coupons/mine`、`order/confirm`、`points/exchanges` 与 `couponValidityText` 被截成 `YYYY-MM-DD` 纯日期、以及 `points/exchanges.wxml` 详情直接裸渲染 `detail.coupon.valid_to` 原始时间串的问题均已修复，统一展示 `YYYY-MM-DD HH:mm:ss`。
- **与 `origin/main` 前端列宽修复（`ed69a2e`）合并兼容**：保留 `ProductListView.vue` 的 `.update-cell` `nowrap`、副行 `cell-ellipsis` 与 `title`、`main.css` 侧栏资料区修复；因 `102px` 列宽（扣除左右各 `12px` padding 后可用内容宽 `78px`）放不下 `110.94px` 宽的 `YYYY-MM-DD HH:mm:ss` 文本（Chrome 实测 `scrollWidth=135 > clientWidth=102` 被裁切），最小必要调整为更新时间 `th` 宽 `102→136px`（可用内容宽 `112px`，`scrollWidth=136 == clientWidth=136` 单行不裁切），表格 `min-width` 同步由 `1182px` 调为 `1216px`，其余列宽与冻结列均不变。合并后 1440 实测：内容区 1144px、表格容器可用宽 1142px（卡片左右各 1px 边框）、表最小宽 1216px，表内横滚最大 **74px**（冻结列横滚位移 0、页面无横向溢出）；**74px 为负责人确认口径**（不再按改造前 `1182−1142=40px` 口径）。

### 29.4 导出（CSV / Excel）口径

- 全系统仅有分析模块的 CSV 导出（`GET /admin/analytics/exports/{id}/download`），无 Excel 导出实现。5 种 `data_scope`（`overview`/`goods`/`category`/`distributor`/`user`）的 CSV 列中唯一的时间相关列是自然日 `stat_date`（`YYYY-MM-DD`），不含时刻列，因此不存在 CSV 内 UTC 泄漏；后续如新增 CSV 时刻列，必须使用 `shop_domain::time::format_beijing_datetime` 输出 `YYYY-MM-DD HH:mm:ss`。
- 导出任务接口 `ExportTaskView` 的 `created_at`/`started_at`/`finished_at`/`expire_at` 及 `ExportUrlResponse.expires_at` 均为 `+08:00` ISO8601，导出管理页对应展示（创建时间、有效期至、签名链接有效至）均走统一 `formatBeijingDateTime` 显示 `YYYY-MM-DD HH:mm:ss`。

### 29.5 迁移与回滚

- 数据库迁移：无（0 个新增 migration 文件，0 条历史数据 UPDATE）。`Cargo.lock` / `Cargo.toml` 无变更，无新增依赖。
- 回滚：纯代码回滚即可（后端 DTO 序列化与前端格式化均为无状态纯函数转换；`metadata` 仅读取时转换不回写库；Redis 缓存内 `DateTime<Utc>` 格式新旧代码均可反序列化），回滚时无需执行 down 迁移或数据修复。

### 29.6 自检命令与实测结果（提交前在本沙箱隔离环境实测，退出码均为 0）

测试环境：本任务沙箱内独立启动的 PostgreSQL 17.12 实例（`127.0.0.1:55439`，非共享/他人库）；测试通过独立 schema 隔离执行；未修改 `Cargo.toml`/`Cargo.lock`。

- `cargo fmt --all -- --check`：通过（退出码 0）。
- `cargo clippy --workspace --all-targets --locked -- -D warnings`：通过（退出码 0，0 warning）。
- `TEST_DATABASE_URL=postgres://postgres@127.0.0.1:55439/postgres DATABASE_URL=$TEST_DATABASE_URL MIGRATION_DATABASE_URL=$TEST_DATABASE_URL cargo test --workspace --locked`：**35 个测试套件全部 `ok`，655 passed / 0 failed**（基线 646 项全部通过 + 新增 9 项时间测试全部通过）。
  - 新增 9 项 Rust 测试分布：`shop-domain` 时间单测 4 项（`crates/domain/src/time.rs`）、`shop-infra` 证书元数据历史 `Z` 归一化单测 1 项（`crates/infra/src/platform/service.rs::time_meta_tests`）、`shop-api` 集成测试 `crates/api/tests/time_format_tests.rs` 4 项（商品跨日/月末/闰年边界与 `+08:00` 查询入参、券有效期 `+08:00`、分析 `data_updated_to_label` 带秒且 `stat_date` 自然日不变、导出 CSV 抽样与导出任务接口时间字段）。
- 前端 `npm test`（Vitest）：**38 个测试文件全部通过，264 passed / 0 failed**（基线 251 项全部通过 + `shared/time.test.ts` 新增 13 项）。
- 前端 `npm run typecheck`（admin-web `vue-tsc` + miniprogram `tsc` 与 preview `tsc`）、`npm run lint`：均通过（退出码 0，0 warning）。
- 前端 `MINIPROGRAM_API_BASE_URL=https://api.example.com npm run build`：admin-web Vite 构建与 miniprogram 原生 `tsc` 构建均成功（退出码 0），`scan-dist` 扫描 209 个文件 `violations=0`。
- 未执行项与边界：未做微信开发者工具真机上传/发布，未做生产推送（按规范需另行批准）；本轮由实现角色自测，尚未经质量负责人独立验收放行。

## 30. OSS 方案 C 应用层实现：C-1、H1 读时映射与两档缩略图（2026-12-29）

范围：仅应用代码（Rust 后端 + 后台列表缩略图展示引用）与 `.env.example`/本文档；**不含** OSS 桶权限/P 策略变更、**不含** 微信后台 request/uploadFile 合法域名变更、**不含** 部署或生产切换、**不含** 数据库迁移与历史数据改写。设计依据为已批准方案 C 文档（SHA256 `8f9e098983763be8eb56efa9532154afc8def01f8c8d550cba3c6e1e14ffc32f`）中的 C-1、H1 与 §6 两档缩略图。负责人批准组合：P 权限（运维侧另行执行）+ R1（test3 保留历史 key 残余风险）+ H1 切换 + 两档缩略图。

### 30.1 C-1 随机对象 key

- `crates/infra/src/asset/service.rs` 的 `AssetService::generate_object_key` 改为 `assets/v2/{32 位小写 hex}.{ext}`：16 字节（128-bit）来自 `rand::rngs::OsRng.fill_bytes`（CSPRNG），经 `hex::encode` 编码；`ext` 仅取通过类型校验的 `jpg/png/webp`，不含时间戳、序列号、文件名或目录。
- 取代原 `assets/YYYY/MM/{毫秒}-{序号}.{ext}`；C-1 无独立开关，部署后新签发上传凭据即使用 v2 key。
- 幂等行为不变：同一上传幂等键重放返回原 `object_key`，不同幂等键生成不同随机 key；素材唯一约束仍兜底。
- 历史 `assets/YYYY/MM/...` key 不改名、不复制、不删除，原 URL 与 `/oss-file/` 代理访问保持可读；H1 映射对任意合法 `{key}` 原样拼接到目标直链基址，因此同时覆盖历史 `assets/YYYY/MM/...` 与新增 `assets/v2/...`（R1）。

### 30.2 新增环境变量与默认值

目标直链基址复用既有 `OSS_PUBLIC_BASE_URL`（去末尾 `/`；未配置时与 `public_url` 一致回退为 `https://{bucket}.{endpoint_host}`，本变量本身默认与现网一致不改）。新增 5 个环境变量：

| 变量 | 默认值 | 含义与安全边界 |
| --- | --- | --- |
| `ASSET_URL_NORMALIZE_ENABLED` | `false` | H1 出口读时映射总开关；`false` 立即恢复代理链接（输出原样，不解析不改写） |
| `ASSET_URL_NORMALIZE_PERCENT` | `0` | 灰度比例 `0`–`100` 整数百分比；`0` 表示不映射任何链接，`100` 表示映射全部匹配链接；仅在总开关为 `true` 时生效 |
| `ASSET_LEGACY_PROXY_BASE` | `https://test3.aition.xin/oss-file` | 需识别的已落库绝对代理基址（去末尾 `/`）；相对前缀 `/oss-file/<key>` 与同主机 `http://` 变体始终额外支持 |
| `OSS_THUMBNAIL_ENABLED` | `false` | 缩略图总开关；`false` 时完全不追加 `x-oss-process` |
| `OSS_THUMBNAIL_WEBP_ENABLED` | `false` | 缩略图回退开关：仅在 `OSS_THUMBNAIL_ENABLED=true` 时有意义；`false` = 回退档（去掉 `format,webp/quality,Q_*` 段），`true` = WebP 档 |

校验口径：生产启动校验（`config.rs` 的 `production_config_errors`）对非空值校验布尔格式（`true/false/1/0/yes/no/on/off` 大小写不敏感）、比例 `0`–`100` 纯数字整数、代理基址为无账号密码/query/fragment 的 http/https URL；非生产或未走到严格启动校验时运行态解析对非法值 fail-closed（布尔按 `false`、比例按 `0%` 并打 `tracing::warn!`）。H1 直链目标若 `direct_base_url` 为空则 H1 不激活；目标仍是代理基址（`.../oss-file`）时缩略图不激活，避免向 Caddy `/oss-file/` 代理发送 `x-oss-process`。

### 30.3 H1 出口读时映射与灰度

- 触发条件：`normalize_enabled == true && normalize_percent > 0 && direct_base_url` 非空。
- 源匹配：仅匹配精确字符串前缀 `<ASSET_LEGACY_PROXY_BASE>/`、其 `https→http` 变体前缀和相对前缀 `/oss-file/`；映射时 `format!("{direct_base}/{key}{原 query/fragment 后缀}")`。
  - key 校验：非空、不以 `/` 开头、不含 `..` 路径段、不含空白/控制字符/反斜杠。
  - 防伪：精确前缀比较天然拒绝 `test3.aition.xin.evil.com` 后缀域名、`https://user@test3...` userinfo、其他域名路径里嵌 URL 等伪装；相对 `/oss-file/` 同时支持。外部域名、data URI、静态资源路径、已直链 URL 原样返回（重复调用幂等）。
  - query 与 fragment 原字节保留（包括 HTML 中的 `&amp;` 原编码），不做多余编码改写。
- 灰度分桶：SHA-256(`"hope-oss-h1-gray-v1\0"` + subject) 前 8 字节大端 `u64 % 10000 < percent * 100`。
  - **分桶主体口径（05 复验 D-OSSC-01 修复后的实际可保证语义）**：分桶键只允许四类，**已移除原 `token:{token}` 原始令牌字符串分桶**（同一用户换 token、token 过期或不同接口是否携带 token 不再分裂到不同桶）：
    1. 后台管理出口（`Principal` 已认证）：`operator:{operator_id}`（与 C 端 `user:{user_id}` 属不同身份域）。
    2. 已由提取器/入参解析到登录 C 端用户的出口（`MpUser` 已认证会话或已知 `user_id`，统一经 `mp_gray_subject` 构造）：一律 `user:{user_id}`，零额外查库。覆盖 `/api/popup-ad`、购物车、订单售后、社区、个人中心、分销团队等。
    3. 公开 C 端接口的可选身份解析（`/mp/products`、`/mp/products/{id}`、`/mp/categories`、`/api/page/{id}`、`/api/nav`、`/api/shop`，调 `mp_gray_subject(..., None)`）：当图片策略非 `is_noop()` 且请求带 `Authorization: Bearer` 时，经 `UserService::authenticate_session` 解析有效 C 端会话 → `user:{user_id}`（与 `/api/popup-ad` 同桶）；无效/过期/注销 token **不报错、不返回 401**，继续走第 4 条退化。`is_noop()` 时不做会话解析与 DB 查询（出口本身也不改写）。
    4. 未解析到登录用户的退化键：统一为请求上下文客户端 IP `ip:{ip}` 或 `"anonymous"`（无 IP 上下文时）。内部接口 `GET /internal/decoration/pages/{id}`（`x-service-token`）无用户身份，也走同一退化规则。
  - **选择原因与口径边界**：原实现公开接口只按 `token:{token}` 分桶而 `/api/popup-ad` 按 `user:{id}`，同一用户同比例下出现相反结果。修正后：**同一身份解析结果（`user:{id}` 或同一退化 IP/anonymous）下，所有出口在同比例下分桶 100% 一致**。小程序当前对 `/mp/products` 等公开接口不带 token，设计上无法获得用户身份，只能落入退化 IP/anonymous 桶；这与登录后解析出的 `user:{id}` 桶属于**身份解析结果不同**，不承诺跨“未携带身份 ↔ 已解析登录身份”切换命中结果不变；但多个未解析请求（无 Bearer、不同伪造/过期 Bearer、内部服务调用）在同一 IP/anonymous 退化桶下彼此完全一致。同步修正原 `gray_subject` 单测与集成灰度分布测试（纯策略按 `user:{id}` 校验 37% 分布，HTTP 层用真实 C 端登录用户测稳定性与跨出口一致性）。
  - 纯函数 `subject = None` 时按 object key 哈希（同 key 不同 query 决策一致）。按请求映射、不缓存映射结果。
- 实现位置与缓存安全：`AppState.image_urls` 在启动时从环境读取一次（`ImageUrlPolicy`），API handler 在调用 Service **之后**、返回 `Json` 之前对响应 DTO 原地映射；`policy.is_noop()` 时 `map_json` 直接返回原 DTO 不触碰任何字段，且 `AssetItem.thumbnail_url` 标记 `skip_serializing_if = "Option::is_none"`，保证默认/开关关闭时序列化字节与现网一致。
  - 不改 `OssGateway::public_url`、不改 `resolve_assets_on`/`AssetInfo` 内部值：`asset_id` 引用解析仍返回数据库 `asset.url` 原值，商品/装修/店铺/广告保存快照继续使用原始代理 URL，不会把某一次灰度命中的直链写进库或破坏比例灰度。
  - 装修 Redis/内存缓存保存的是 Service 原始快照，出口映射在缓存读取之后执行；关闭开关或调整比例立即生效（重启进程换环境变量后），即使缓存中已有条目也不会输出脏直链，无需清缓存。
- 覆盖字段与出口：
  - 商品：`main_image_url`、`image_urls`、`detail_html`。覆盖 `/mp/products`、`/mp/products/{id}`、后台 `/admin/products` 与商品详情/保存/上下架响应（后台可编辑 `ProductAdminDetail` 仅做 H1 映射，不拼缩略图参数，避免污染编辑表单）。
  - `detail_html` / 富文本：自研字节扫描仅改写 `<img>` 标签首个 `src` 属性（兼容单双引号、`=` 两侧空白、大小写、无引号值），保留标签其余字节与实体；跳过 `<!-- -->` 注释和 `script/style/textarea/title` 原文块；不改正文纯文本、`href`、`data-src` 等非目标字符串。装修 richtext 读出口覆盖 `props.html` 及合法别名 `props.content`/`props.text`。
  - 素材 `asset.url`：`/admin/assets` 列表、`/admin/assets/{id}`、上传完成与更新响应、`/admin/assets/picker` 的 `items[].asset.url` 与 `selected[].url`；`asset.url` 仅 H1 映射，绝不带 `x-oss-process`。
  - Logo：`/api/shop`（`MpShopResponse.logo_url`）、`/admin/shop`（`ShopView.logo_url`）、`/admin/brand`（`BrandView.logo_url`）。
  - 装修 `snapshot` / `blocks`：C 端 `/api/page/{id}`（`blocks`）、内部 `/internal/decoration/pages/{id}`（`snapshot`）、后台预览 `/admin/pages/{id}/preview`、版本列表 `versions[].snapshot`、后台页面详情 `blocks`/`draft_json`。块内处理图片字段：banner/image `images[].url`、goods `items[].main_image_url`、category `items[].icon_url`、richtext `html`/`content`/`text` 的 `<img src>` 与 `images[].url`；不碰 `link`、`product_ids` 等普通字段。
  - 方案文档 §5.3 同步的关联图片字段：分类图（`/mp/categories` `image_url`、后台分类 `image_url` 仅 H1）、导航图标（`MpNavResponse`/`NavAdminResponse` 的 `icon_url`/`iconUrl`/字符串 `icon`/`icon.url` 仅 H1）、营销弹窗/广告 `image_url`（`/api/popup-ad` 与后台广告 CRUD/列表/启停接口仅 H1）。
  - **P2 补齐出口（05 复验后新增；以下全部只做 H1 纯映射，仅 `normalize_active()` 时改写、不拼缩略图参数；外部头像/外部凭证链接不改；开关关闭输出与基线逐字节一致）**：
    - 购物车（MP，`user:{id}`）：`GET /mp/cart`（`items`/`valid_items`/`invalid_items`）、`POST /mp/cart/items`、`PATCH /mp/cart/items/{sku_id}`（`item`）、`POST /mp/cart/merge`（`items`/`valid_items`/`invalid_cart_items`）中 `CartItemView.image_url`。
    - 订单与售后（MP `user:{id}`，Admin `operator:{id}`）：
      - 订单项图 `image_url`：`OrderListResponse.items[].items[].image_url`（MP `GET /mp/orders`、Admin `GET /admin/orders`）与 `OrderDetail.items[].image_url`（MP `POST /mp/orders`、`GET /mp/orders/{ref}`、`cancel`、`confirm`；Admin `get_order`、`ship_order`、`update_shipment`、`remark_order`、`cancel_order` 等返回 `OrderDetail` 的出口）。
      - 售后凭证与项图：`AfterSaleDetail.items[].image_url` 与 `AfterSaleDetail.evidence_urls`（MP `create_after_sale`、`get_after_sale`、`cancel_after_sale`；Admin `get_after_sale`、`approve_after_sale`、`reject_after_sale`、`confirm_return`）。`AfterSaleListResponse` 无图片字段不映射。
    - 兑换商品选项：Admin `GET /admin/marketing/exchange-goods/products`（`ExchangeProductOptionListResponse.items[].main_image_url`）。
    - 社区主题图片与头像：MP `list_topics`、`my_topics`、`get_topic`、`create_topic`、`resubmit_topic`（`images[].url`、`author.avatar_url`，详情另含 `comments[].author.avatar_url`）、`create_comment`（`CommunityCommentResponse.comment.author.avatar_url`）；Admin `list_community_items`（`AdminCommunityListResponse.items`）、`get_community_topic`（`AdminTopicDetail` 扁平主题 + `comments`）、`get_community_comment`（`AdminCommentDetail` 的 `comment` 以 `#[serde(flatten)]` 平铺在顶层、`topic` 为嵌套字段）以及审核通过/拒绝/隐藏主题与评论共 6 个 `review` 出口（统一在私有 `review` 内映射 `AdminCommunityItem.images[].url`、`author.avatar_url`）。
    - 用户头像：MP `GET /mp/me`、`PATCH|PUT /mp/me/profile`（`MpUserProfile.avatar_url`）、`POST /mp/auth/login`（`MpLoginResponse.user.avatar_url`）、`POST /mp/auth/refresh`（`MpRefreshResponse.user.avatar_url`）。`login`/`refresh` 仅在 `!policy.is_noop()` 且响应含用户资料时按 `user_no` 只读查一次 `user.id`（`UserService::user_id_by_user_no`）构造 `user:{id}` 分桶键，失败退化为 IP/anonymous 且不阻断登录；`is_noop()` 零额外查询。Admin `GET /admin/users`、`GET /admin/users/{id}`、`POST /admin/users/{id}/disable`、`POST /admin/users/{id}/enable`（`AdminUserItem.avatar_url` / `AdminUserDetail` 扁平字段）。`mp_update_profile` 本就不接收 `avatar_url` 入参（只收 `avatar_object_key`），无头像 URL 写库污染。
    - 分销头像：MP `GET /mp/distribution/team`（`MpTeamResponse.direct_downlines` 与 `second_level_downlines` 的 `MpDownlineItem.avatar_url`）；Admin `get_distributor`、`enable_distributor`、`disable_distributor`、`unbind_distributor`（`DistributorDetail.avatar_url` 与 `direct_downlines[].avatar_url`）。`DistributorListItem` 无头像字段，列表不映射。
    - 标签成员头像：Admin `GET /admin/tags/{id}/members`（`TagMemberListResponse.items[].avatar_url`）。
- 写库前回正（防灰度期表单回写固化直链）：在 `!policy.is_noop()`（任一特性开启）时，商品/分类/店铺/导航/装修/售后申请写接口在入库前对存储 URL 调用 `canonicalize_storage_*`：
  - 仅对本存储直链基址或旧代理基址的 URL 生效（外部域名原样不动基址），剥离 `x-oss-process` query 参数（**大小写不敏感**）并保留其他 query/fragment；
  - 当 H1 开关开启（`normalize_enabled=true`）且 URL 属于 `<direct_base>/<key>` 时回正为 `<legacy_proxy_base>/<key>`（防管理员在 H1 开启期间编辑保存把出口直链固化到 `detail_html` / `blocks`）；若仅开缩略图而 H1 关闭，则只剥离自身存储 URL 上的 `x-oss-process`，保留直链本身不改为代理；
  - 富文本与 blocks 同样只回正图片 `src`/URL 字段，不改正文纯文本与外部 URL。
  - **D-OSSC-02 别名回正覆盖**：保留归一化现有落库字段结构（`normalize_richtext` 仍写 `html` 并保留原输入 `content`/`text`，`normalize_nav_items` 仍只落规范 `icon_url`），让回正在归一化之前覆盖全部合法输入别名：
    - `canonicalize_storage_blocks`（`save_page` 写库前）：`richtext` 的 `props.html`、`props.content`、`props.text` 三个键都经 `canonicalize_storage_html` 处理 `<img src>`。因回正先于 `normalize_richtext` 执行，从 `content`/`text` 派生的 `html` 和保留的 `content`/`text` 别名落库时均为无参代理值，关开关或桶回私有不会破图。
    - `canonicalize_nav_items`（`save_nav`/`publish_nav` 写库前）：覆盖 `icon_url`、`iconUrl`、字符串 `icon` 以及对象 `icon.url`（防御性）。字符串 `icon` 在复制进规范 `icon_url` 前已被回正。开关关闭时 `canonicalize_nav_items`/`canonicalize_blocks` 直接返回，入参逐字节不动。
    - 售后凭证 `create_after_sale`：入参 `AfterSaleCreateRequest.evidence_urls` 在非 `is_noop()` 时逐条经 `canonicalize_storage_url` 回正（`canonicalize_url_list`）再落库为干净代理原图，出口再按 H1 灰度映射；开关关闭时写库入参不改写。

### 30.4 两档缩略图参数、拼接规则与前端展示

固定参数串（顺序固定 `auto-orient` → `resize` → `format,webp` → `quality`；值不做百分号编码，`?x-oss-process=` 原样拼接）：

| 档位 | WebP 档（`OSS_THUMBNAIL_WEBP_ENABLED=true`） | 回退档（`OSS_THUMBNAIL_WEBP_ENABLED=false`） |
| --- | --- | --- |
| 列表（`ThumbnailTier::List`） | `image/auto-orient,1/resize,m_lfit,w_480,h_480,limit_1/format,webp/quality,Q_80` | `image/auto-orient,1/resize,m_lfit,w_480,h_480,limit_1` |
| 详情（`ThumbnailTier::Detail`） | `image/auto-orient,1/resize,m_lfit,w_1080,h_4800,limit_1/format,webp/quality,Q_82` | `image/auto-orient,1/resize,m_lfit,w_1080,h_4800,limit_1` |

- 参数顺序与 PNG：`format,webp` 必须排在 `quality` 前；原生 PNG 不响应 `quality`，先转 WebP 后 `Q_80`/`Q_82` 作用于 WebP 输出，无需也不允许对 `.png` 改变参数顺序或去掉 `format`。
- 拼接条件与幂等：
  - 仅当 `OSS_THUMBNAIL_ENABLED=true` 且 URL 以 `<direct_base_url>/` 开头且非代理基址时追加；代理 `/oss-file/` 链接（含未命中 H1 灰度而保持代理的链接）与外部域名 URL 不拼参数。因此 H1 未命中灰度的用户直接拿到干净代理原图，符合阶段 A→B 顺序与回滚要求。
  - 已含 `x-oss-process` 查询参数的 URL 原样返回（幂等，不叠加）。参数名识别大小写不敏感（`x-oss-process`、`X-OSS-PROCESS`、`X-Oss-Process` 均识别），裸参数 `?x-oss-process` 与带值 `x-oss-process=...` 均识别；`x-oss-process-extra` 等其他参数不误判（统一函数 `is_oss_process_param`：`param.split_once('=').map_or(param, |(k,_)| k).trim().eq_ignore_ascii_case("x-oss-process")`，写库回正剥离参数复用同一函数）。原 URL 有非空 query 时用 `&` 连接；`#fragment` 始终保留在最后。
  - 已知素材元数据超 OSS 图片处理限制时不处理并返回未加参数的直链：`bytes > OSS_PROCESS_MAX_SOURCE_BYTES`、宽或高 `> 30,000`（回退档上限）、总像素 `> 250,000,000`；WebP 档另限制宽或高 `> 16,383`。
  - **字节阈值口径统一（05 复验 P2 修正）**：`pub const OSS_PROCESS_MAX_SOURCE_BYTES: i64 = 20 * 1024 * 1024`（**20 MiB = 20,971,520 字节**）。方案设计文档《OSS_PLAN_C_DESIGN_AND_ROLLBACK.md》中写的“20 MB”统一按 **20 MiB（20,971,520 字节）**执行，不使用十进制 20,000,000 字节（因此 `20,000,001` 字节未超限仍处理，`20,971,521` 字节不处理）。代码与本文档口径一致；冻结的设计文档外部文件不改动，在此登记口径映射。
- 场景分配：
  - 列表档：小程序 `/mp/products` 的 `main_image_url`、后台 `/admin/products` 的 `main_image_url`（纯列表展示字段，不回写表单）、`/mp/categories` `image_url`、装修 `goods` 的 `items[].main_image_url` 与 `category` 的 `items[].icon_url`。
  - 详情档：小程序 `/mp/products/{id}` 的 `main_image_url`、`image_urls`、`detail_html` `<img src>`、装修 `banner`/`image` `images[].url`、装修 `richtext` 的 `html`/`content`/`text` `<img>` 与 `images[].url`。P2 新补出口（购物车、订单售后与凭证、兑换商品选项、社区、各类头像）只走 H1 映射，不拼缩略图参数。
  - 后台素材中心/选择器列表：不改 `AssetItem.url`（保持原图与选择值），仅在有可用直链缩略图时下发可选字段 `thumbnail_url`；前端新增 `assetThumbSrc`（`thumbnail_url || url`）用于 `AssetCenterView` 卡片/表格/移动条与 `AssetPickerDialog` 宫格/已选条 `<img>` 展示。`AssetPreviewModal`、选择确认 `selected` 的 `url` 与富文本插入 `url` 仍用原图地址（无 `x-oss-process`）。
- 风险与回退注意（继承方案 §6.2/§9.1）：小程序 `<rich-text>` 内节点无 `webp` 属性，详情富文本 WebP 档上线前应在灰度窗口观察；需快速规避时设 `OSS_THUMBNAIL_WEBP_ENABLED=false`（详情富文本立即转为不带 `format` 的回退档）或 `OSS_THUMBNAIL_ENABLED=false`。微信后台 `downloadFile` 合法域名（含 OSS 直链域名）需运维另行配置后才可在真机全量生效，本任务未改微信配置。

### 30.5 灰度操作与回滚方式（改环境变量 + 重启后端；不改库、不清缓存、不迁 key）

前提：后端启动时读取上述环境变量（修改后须重启/滚动重启进程生效）。R1 下历史 key 可读与 `/oss-file/` 代理可用是回滚兜底；P 桶权限（公共读/按需策略）由运维按独立批准执行，不在本代码任务内。

1. H1 灰度放量：
   - 先确认 `OSS_PUBLIC_BASE_URL` 设为 OSS 直链基址（例如 `https://<bucket>.oss-cn-<region>.aliyuncs.com`）；若仍为代理 `.../oss-file`，H1 映射结果与源地址相同。
   - 部署时保持默认 `ASSET_URL_NORMALIZE_ENABLED=false`、`ASSET_URL_NORMALIZE_PERCENT=0`。
   - 小流量：`ASSET_URL_NORMALIZE_ENABLED=true`、`ASSET_URL_NORMALIZE_PERCENT=5`（或 `10`）重启；指定测试后台账号（`operator:{id}`）或小程序用户（`user:{id}`，公开接口携带该用户有效 Bearer 亦可稳定命中 `user:{id}` 桶）验证，或逐步调整 `ASSET_URL_NORMALIZE_PERCENT=10 → 30 → 50 → 100` 验证。同一分桶主体在同比例下结果稳定，可固定复测。
   - `ASSET_URL_NORMALIZE_PERCENT` 运行态若误填非 `0-100` 整数，安全回退为 `0%`（不放量）。
2. H1 回滚（恢复代理链接）：
   - 快速恢复全部已落库代理链接：`ASSET_URL_NORMALIZE_ENABLED=false`（可同时显式置 `ASSET_URL_NORMALIZE_PERCENT=0`）重启；所有出口立即恢复代理 URL（包括已写入缓存的装修页面，因缓存内是原代理值）。也可先将 `ASSET_URL_NORMALIZE_PERCENT=0` 立即降灰到 0% 而不改开关。
   - 若灰度窗口内执行过把 `OSS_PUBLIC_BASE_URL` 切为直链的步骤，且要求窗口内新上传素材的 `asset.url` 也回到代理基址：同步恢复 `OSS_PUBLIC_BASE_URL=https://test3.aition.xin/oss-file` 再重启。注意：窗口内已作为新素材落库的 `asset.url` 是 DB 新行原值，应用遵循“不改写数据库已存值”不会批量改它；如需处理该极少量新行属数据治理，需另行批准（R3 运维脚本范畴），本代码任务不执行。
3. 缩略图回滚：
   - 回退档（去掉 `format/quality` 段，保留 `auto-orient` + `resize`）：`OSS_THUMBNAIL_ENABLED=true` 保持，`OSS_THUMBNAIL_WEBP_ENABLED=false` 重启。
   - 彻底关闭（URL 完全去掉 `?x-oss-process...`）：`OSS_THUMBNAIL_ENABLED=false` 重启（即使 `OSS_THUMBNAIL_WEBP_ENABLED=true` 也忽略）。
4. 组合回滚顺序建议（先关缩略图，再关 H1）：先设 `OSS_THUMBNAIL_ENABLED=false` 重启确认 → 再设 `ASSET_URL_NORMALIZE_ENABLED=false`、`ASSET_URL_NORMALIZE_PERCENT=0`（必要时连同 `OSS_PUBLIC_BASE_URL` 恢复代理基址）重启。全程无 down migration、无 DB 写回、无 OSS 对象移动/删除、无需清 Redis。代码版本回滚（revert）亦安全：新增列/表为 0，`thumbnail_url` 仅后端输出字段，历史代码忽略；C-1 已落库的 `assets/v2/...` key 与对象在旧代码下照常可读与删除（旧代码仅生成新 key 格式不同，不校验 key 必须带日期）。

### 30.6 自检与验证证据

测试环境：本沙箱独立启动的 PostgreSQL 17.12（`127.0.0.1:5432/hope_test`，非共享/线上库，`max_connections=300` 适配默认并行），集成测试每用例独立 schema 隔离；`OSS_PUBLIC_BASE_URL` 与新增开关变量未在测试进程环境预置（默认全关）。`Cargo.toml` / `Cargo.lock` 零变更、无新增依赖、0 个迁移文件新增或修改。

- TDD RED→GREEN 证据（提交前实测）：首轮测试桩下 `image_url` 14 个策略用例中 11 项按预期断言失败（`exit=101`），C-1 `assets/v2/` key 格式用例断言失败，生产环境新变量非法值校验 `expect_err` 失败；实现后全部转绿。后续新增“仅开缩略图时存储回正只剥离 `x-oss-process`、不把直链改为代理”用例先 RED（实测 `left=.../oss-file/...`，`right=...直链`）再实现转绿；前端 `assetThumbSrc` 单测亦先 RED 后 GREEN。
- 后端门禁（本地 PostgreSQL 17.12，退出码全部为 0）：
  - `cargo fmt --all -- --check`：exit 0。
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`：exit 0，0 warning。
  - `DATABASE_URL=<本机测试库> MIGRATION_DATABASE_URL=<本机测试库> cargo run --locked --bin migrate`：exit 0（`migrations applied`；另在全新独立空库 `hope_migrate_c` 正向迁移 exit 0）。
  - `DATABASE_URL=<本机测试库> MIGRATION_DATABASE_URL=<本机测试库> TEST_DATABASE_URL=<本机测试库> cargo test --workspace --locked`：exit 0；日志 36 段 `test result: ok`（30 个含用例测试目标 + 6 个 0 用例目标），合计 **681 passed / 0 failed / 0 ignored**。
- 新增 Rust 测试 **20 项**（全部包含在上述 681 内）：
  - 单元 **17 项**：`crates/infra/src/image_url.rs` 15 项（默认全关与 env 解析/非法值 fail-closed、绝对/相对/http 代理映射与历史 key 保留、开关关/0%、伪装域名/userinfo/`..`/空 key 拒绝与幂等、灰度 0/100/37% 分布与主体一致性、`<img src>` 引号/实体/大小写/无引号/script/注释/非目标保护、两档固定参数与 WebP/回退/关闭、H1 与缩略图组合仅作用于直链、各 DTO 出口覆盖、后台列表/分类/像素与字节超限守卫、版本/预览/导航映射、默认策略序列化逐字节一致、存储回正两场景）、`asset/service.rs` 1 项（`OsRng` 生成 1,536 个 v2 key 校验 32 位小写 hex 与无碰撞）、`config.rs` 1 项（生产新变量合法/非法值校验）。
  - 集成 **3 项**（`crates/api/tests/oss_plan_c_tests.rs`，真实 PostgreSQL）：默认/显式关闭全出口逐字节一致与 v2 key 幂等；H1 开关/0%/100%/37% 切换、共享内存装修缓存无污染、开关关闭逐字节回基线、DB 原值不变、灰度分桶稳定与比例实测；WebP 档/回退档/关闭逐字节回退、素材原图 `url` 不带处理参数而 `thumbnail_url` 单独下发、商品 `detail_html` 与装修 `blocks` 写库前回正。
- 前端门禁与构建（因改动 `admin-web` 引用而执行，全部 exit 0）：
  - `npm run typecheck`：exit 0（admin-web `vue-tsc` + miniprogram `tsc`）。
  - `npm run lint`：exit 0，0 warning。
  - `npm test`（Vitest）：38 个测试文件全部通过，**269 passed / 0 failed**（含新增 `assetThumbSrc` 单测 1 项）。
  - `MINIPROGRAM_API_BASE_URL=https://api.example.com npm run build`：exit 0，`scanned 209 files, violations=0`。
- 工具与未验证边界：`cargo-audit` / SBOM 扫描工具本沙箱未安装（`Cargo.lock` 未变、无新增依赖，未在本地执行依赖漏洞扫描，交由 CI）。真实 OSS 桶权限/P 策略、Caddy 生产配置与 `/oss-file/` 代理行为、OSS 直链域名公网连通与微信 `downloadFile` 合法域名、真机 `<rich-text>` WebP 渲染、线上部署均**未执行、未验证**（本任务测试使用 `FakeOss` + 本地 PostgreSQL，验证出口 URL 映射与参数拼接及 DB/缓存行为，不代表 OSS 公网对象 HTTP 200 已实测）。本轮由实现角色自测，尚未经质量负责人独立验收放行；发布需另行批准。

#### 30.6.1 05 复验缺陷修复轮证据（D-OSSC-01、D-OSSC-02 与三项 P2，基于首轮 `b56ad44`）

- 本轮只改后端 Rust 代码、`TECH.md` 测试与契约说明；**前端代码零改动、`Cargo.toml`/`Cargo.lock` 零改动、迁移零改动**，默认关闭行为不变，未改 OSS 桶/微信配置、未部署。
- TDD RED→GREEN（提交前实测）：
  - RED 阶段（先写测试、仅补常量声明使可编译，未改行为逻辑）：
    - `cargo test -p shop-infra --lib image_url`：新增 2 个单测失败（exit 101），大写 `X-OSS-PROCESS` 重复追加且 `content`/`text`/`icon` 未回正/未映射。
    - `cargo test -p shop-api --lib image_urls`：新增 2 个单测失败（exit 101），`gray_subject` 仍产出 `token:...` 桶、`icon` 字符串/`icon.url` 未回正。
    - `cargo test -p shop-api --test oss_plan_c_tests`：原 3 项通过、新增 4 个集成用例全部因目标缺陷断言失败（exit 101）：① 同一真实用户带 Bearer 请求 `/mp/products`（`token:{token}` 桶未命中保持代理）与 `/api/page/{id}` 等结果不一致；② `richtext` 仅传 `content` 时 `props.html`/`props.content` 落库残留 `?X-OSS-Process=...` 直链；③ `GET /mp/cart` 开启 H1 后 `image_url` 仍为代理值；④ `GET /mp/me` 开启 H1 后 `avatar_url` 仍为代理值。
  - GREEN 阶段（实现后）：`cargo test -p shop-infra --lib image_url`（17 passed）、`cargo test -p shop-api --lib image_urls`（3 passed）、`cargo test -p shop-api --test oss_plan_c_tests`（7 passed，0 failed）全部 exit 0；随后全量工作区测试 exit 0。
- 本轮后端门禁（本地 PostgreSQL 17.12，`DATABASE_URL`/`MIGRATION_DATABASE_URL`/`TEST_DATABASE_URL` 均已设置，全部 exit 0）：
  - `cargo fmt --all -- --check`：exit 0。
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`：exit 0，0 warning。
  - `cargo test --workspace --locked`：exit 0，日志 **36 段 `test result: ok`**（30 个含用例测试目标 + 6 个 0 用例目标），合计 **690 passed / 0 failed / 0 ignored**（首轮 681 + 本轮净增 9）。
  - 前端门禁：本轮未修改任何前端文件（`git status` 仅含 Rust 与 `TECH.md`），未触发前端 typecheck/lint/test 改动门禁。
- 本轮新增 Rust 测试 **9 项**（净增 9，同时改写了 `h1_gray_switch_cache_safety_and_db_immutability` 中 600 个假 token 的灰度分布段为 2,000 个 `user:{id}` 主体纯策略分布 + 2 个真实登录用户重复请求稳定性）：
  - 单元新增 **5 项**：
    - `crates/infra/src/image_url.rs` 2 项：`oss_process_param_is_case_insensitive_and_20mib_boundary_explicit`（`X-OSS-PROCESS`/混合大小写/裸参数幂等不追加、不误判 `x-oss-process-extra`、回正剥离大小写混合参数、20 MiB=20,971,520 边界与 20,000,001 字节按 MiB 口径处理）、`richtext_aliases_and_nav_icon_forms_canonicalize_and_map`（`html`/`content`/`text` 回正无参数代理且纯文本不改、非存储读出口 `content` 映射、导航字符串 `icon` 与 `icon.url` 映射）。
    - `crates/api/src/image_urls.rs` 3 项：`gray_subject_never_buckets_by_raw_bearer_token`（带 Bearer 也不产生 `token:` 桶，operator/user 优先级正确）、`canonicalize_nav_items_covers_icon_aliases_and_off_is_unchanged`（`icon_url`/`iconUrl`/字符串 `icon`/`icon.url` 回正与剥离、外部链接不动、关开关逐字节一致）、`canonicalize_url_list_strips_case_insensitive_process_and_off_keeps_bytes`。
  - 集成新增 **4 项**（`crates/api/tests/oss_plan_c_tests.rs`，真实 PostgreSQL + FakeOss）：
    - `d_ossc_01_mp_subject_consistency_across_endpoints`：60 个真实 C 端登录用户在 43% 比例下带 Bearer 请求 `/mp/products`、`/mp/products/{id}`、`/api/page/{id}`、`/api/nav`、`/api/shop`、`/api/popup-ad` 6 个出口结果与各自 `user:{user_id}` 期望决策 100% 一致（同时存在命中与未命中用户）；无 Bearer 与两种不同伪造 Bearer 在全部公开接口（含 Logo/导航）及内部 `x-service-token` 接口上结果逐值一致且状态均为 200。
    - `d_ossc_02_alias_canonicalization_and_case_insensitive_process`：H1+WebP 缩略图开启下，仅传 `content`、仅传 `text`、三键混传的 richtext 带 `X-OSS-Process` 直链回写，DB `draft_json`、发布快照 `snapshot` 全部回正为无参代理 `<img src>`、纯文本保留；关开关读取 `/api/page/{id}` 无直链与处理参数残留；导航字符串 `icon` 在保存与发布两条链路落库 `icon_url` 均为无参代理，关开关 `/api/nav` 干净。
    - `p2_trade_cart_order_aftersale_h1_and_canonicalization`：购物车（列表/新增/修改/合并）、订单列表与详情、售后详情 `image_url` 与 `evidence_urls` 在 MP+Admin 出口的 H1 映射与外部凭证不动；全部 GET 出口在开关关闭时与基线逐字节一致；`create_after_sale` 提交带 `X-OSS-PROCESS` 的 H1 直链凭证在开启时落库回正为代理原图且出口无参数，关闭时落库原样不改写。
    - `p2_community_user_dist_tag_exchange_h1_and_byte_identical`：社区主题图与作者/评论者头像（MP 列表/我的/详情/创建评论、Admin 列表/主题详情/评论详情及 `review` 隐藏主题出口）、兑换商品选项主图、用户/分销/标签头像共 13 个 GET 出口在 H1 100% 映射正确、外部值不动、开关关闭逐字节回基线；另覆盖 `login`/`refresh` 响应头像映射与关闭对照。
- 本轮未验证边界：公开接口携带伪造/过期 token 时回退 IP 桶的行为已在 HTTP 层实测（200 + 桶一致），但未在线上真实 Redis/DB 负载下评估开启 H1 后公开接口 `authenticate_session` 带来的额外一次会话查询开销（仅当请求携带 Bearer 且策略开启时发生，无 Bearer 与策略关闭零额外查询；`authenticate_session` 成功时会更新 `user_session.last_seen_at`）；其余外部边界同首轮（真实 OSS 公网回源、微信合法域名、真机、生产部署未执行，需 05 定向复验与运维独立批准）。

## 31. 店铺装修 P0 券链路整改（第 1 批，后端侧，2026-12-31）

范围：后端侧（Rust/API/TECH.md）及 §31.7 前端落点追溯（前端 15 个文件位于 `fix/1-coupon-web`）。基线 `origin/main = 80b6a6a`；后端工作树 `wt/fix-1-coupon`、分支 `fix/1-coupon-chain`；前端工作树 `wt/fix-1-coupon-web`、分支 `fix/1-coupon-web`。不改 `local/develop`，不推送、不合并远端，不新增迁移与依赖。

### 31.1 现状核对结论（落点）

| 事项 | 现状（改动前） | 结论/落点 |
| --- | --- | --- |
| 券模板查询（选择器） | `GET /api/admin/marketing/coupons`（`crates/api/src/marketing/admin.rs` → `MarketingService::admin_list_coupons`，`crates/infra/src/marketing/coupon.rs`）支持 `keyword`（`t.name ILIKE`）、`type`、`status`、`state`、`page`、`page_size`，返回 `CouponTemplateItem`：`id/name/type/amount/threshold/valid_type/valid_from/valid_to/valid_days/status/state` 等；权限 `marketing:read`（超管旁路） | **字段与按名称搜索已够用，接口不改、保持兼容**。前端选择器直接复用，见 §31.2.1 |
| 装修页面模型/保存链路 | `PATCH /admin/pages/{id}` → `DecorationService::update_page` → `prepare_blocks(..., ValidationStage::Draft)` → `validate_block_refs_on`；券区块仅做 `coupon_template_ids` 正整数/去重/≤6（`COUPON_LIMIT`），**未校验券存在/启停** | 保存（含 `autosave=true`）增加券引用校验：不存在/已停用阻断；未开始/已结束仅 warning |
| 发布校验落点 | **实际强制校验在后端** `POST /admin/pages/{id}/publish` → `prepare_blocks_on(..., ValidationStage::Publish)` → `validate_block_refs_on`（商品/分类/图标/链接等）；前端 `admin-web/src/utils/decoration.ts::buildPublishChecks` 仅在发布弹层展示清单，不拦截按钮、也未写券校验。因此本轮在后端既有校验点内补券校验，**不是把前端校验搬到后端** | `crates/infra/src/decoration/service.rs::validate_block_refs_on` 增加券校验；前端只做展示 |
| 预览与小程序渲染 | `GET /admin/pages/{id}/preview`（`preview_page`，草稿）与 `GET /api/page/{id}`（`mp_page`，已发布快照）**共用** `DecorationService::render_blocks`；券区块此前仅输出 `props.coupon_template_ids`（仅 `status='enabled'` 的券），后台 `BlockPreviewCard.vue` 与小程序 `utils/decoration.ts` 都只能显示占位「券模板 #ID」 | 在 `render_blocks` 同一出口增加 `props.coupons[]` 券卡真实数据，预览与小程序同源；字段对齐领券中心 `CouponCenterItem`，见 §31.2.3 |
| 存量数据 | 已发布页面线上内容以 `micro_page.published_version_id` 对应 `page_version.snapshot` 为准 | 只读扫描，口径与结果见 §31.4 |

### 31.2 契约（先行定义，实现与测试按此执行）

#### 31.2.1 券模板选择器查询（复用既有接口；本批仅调整两读接口鉴权）

- 接口：`GET /api/admin/marketing/coupons?keyword=<券名子串>&status=enabled|disabled&state=active|upcoming|ended|disabled&page=1&page_size=20`
- 权限（B-lite）：券模板列表/详情只读接口接受 `marketing:read` 或 `decoration:edit` 任一（超管旁路；统一判定 `can_read_coupon_templates`，仅此两口，写接口不变）；无权限 403 `FORBIDDEN` 并写失败操作日志。
- 按名称搜索：`keyword` 去空白后按 `name ILIKE %keyword%` 匹配（`%`/`_` 已转义）；空或 `all` 不筛选。
- 响应 `items[]` 选择器所需字段（既有字段，不改名不删）：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `id` | number | 券模板 ID（写入 `coupon_template_ids`） |
| `name` | string | 券名（≤60 字） |
| `amount` | number | 面额（分） |
| `threshold` | number | 使用门槛（分，0=无门槛） |
| `valid_type` | string | `fixed` 固定日期 / `relative` 领取后 N 天 |
| `valid_from` / `valid_to` | string \| null | `fixed` 为北京时间 RFC3339（`+08:00`）；`relative` 为 `null` |
| `valid_days` | number \| null | `relative` 有效天数；`fixed` 为 `null` |
| `status` | string | `enabled` 启用 / `disabled` 停用 |
| `state` | string | `active` 进行中 / `upcoming` 未开始 / `ended` 已结束 / `disabled` 已停用（服务端按当前时间计算） |
| `type` | string | `full_reduction` 满减 / `no_threshold` 无门槛 |

- 分页响应：`{ items, total, page, page_size, has_more }`。
- 兼容说明：前端若以 `state` 过滤，`status=disabled` 的券 `state=disabled`；选择器需能展示停用券供存量整改（建议不传 `status`，用 `state` 标签区分）。

#### 31.2.2 保存/发布券校验 + 未开始/已结束警告

校验触发点（后端既有校验点内）：

- 保存草稿：`PATCH /admin/pages/{id}` 请求携带 `blocks` 时（`autosave=true` 同规则），阶段 `stage="save"`；未携带 `blocks`（仅改名等）不重校验既有草稿；`POST /admin/pages` 新建空页不涉及。
- 发布：`POST /admin/pages/{id}/publish` 对最新草稿重跑校验，阶段 `stage="publish"`；校验失败时不生成 `page_version`、不改页面状态与草稿。
- 回滚 `POST /admin/pages/{id}/rollback` 沿用 §15.7 口径，不重跑业务引用校验，不返回券 warning。
- 券引用数据来源：经 `CouponGateway::coupon_cards` 读取 10 营销 `coupon_template`；**网关未联通（`is_connected()==false`）时跳过券存在/停用校验且不产生券 warning**（无法确认，保持原降级口径；生产装配为已联通的 `MarketingCouponGateway`）。

判定与处置：

| 判定（按 `status` / `state`） | HTTP | 错误码 / warning 码 | 是否阻断 | 说明 |
| --- | --- | --- | --- | --- |
| 模板不存在（或无返回） | 404 | `COUPON_TEMPLATE_NOT_FOUND` | 阻断 | 与营销后台 `GET /admin/marketing/coupons/{id}` 同码；message 含区块定位 |
| `status = disabled`（停用） | 400 | `COUPON_DISABLED` | 阻断 | message 含区块定位 |
| `status = enabled` 且 `state = upcoming`（未开始） | 200 | warning `COUPON_NOT_STARTED` | 不阻断 | 保存/发布成功并写入响应 `warnings` |
| `status = enabled` 且 `state = ended`（已结束） | 200 | warning `COUPON_ENDED` | 不阻断 | 保存/发布成功并写入响应 `warnings` |
| `status = enabled` 且 `state = active` | 200 | 无 | — | 通过 |

同一区块多个券按数组顺序取第一个不通过的定位；跨区块按区块顺序取第一个。

**错误结构（区块定位）**：沿用统一错误体 `{ code, message, field?, details? }`。券校验错误必带：

```json
{
  "code": "COUPON_DISABLED",
  "message": "第 2 个区块 · 优惠券 → #104 已停用",
  "field": "blocks[1].props.coupon_template_ids",
  "details": {
    "block_index": 1,
    "block_no": 2,
    "block_type": "coupon",
    "block_key": "blk_xxx",
    "coupon_template_id": 104,
    "location": "第 2 个区块 · 优惠券 → #104",
    "stage": "save"
  }
}
```

```json
{
  "code": "COUPON_TEMPLATE_NOT_FOUND",
  "message": "第 1 个区块 · 优惠券 → #999999 不存在或已删除",
  "field": "blocks[0].props.coupon_template_ids",
  "details": {
    "block_index": 0,
    "block_no": 1,
    "block_type": "coupon",
    "block_key": "blk_abc",
    "coupon_template_id": 999999,
    "location": "第 1 个区块 · 优惠券 → #999999",
    "stage": "publish"
  }
}
```

| `details` 字段 | 类型 | 说明 |
| --- | --- | --- |
| `block_index` | number | 区块 0 基下标（对应 `blocks[i]`） |
| `block_no` | number | 区块 1 基序号（「第 N 个区块」的 N） |
| `block_type` | string | 固定 `"coupon"` |
| `block_key` | string? | 区块 `key`（若有；数字 key 转字符串），无则不出现 |
| `coupon_template_id` | number | 券模板 ID |
| `location` | string | 固定格式 `第 {N} 个区块 · 优惠券 → #{ID}`（N 为 1 基；分隔符为「 · 」与「 → 」） |
| `stage` | string | `save`（保存草稿）/ `publish`（发布） |

- `field` 固定 `blocks[{block_index}].props.coupon_template_ids`，便于表单定位。
- `AppError` 映射：`COUPON_TEMPLATE_NOT_FOUND` → 404；`COUPON_DISABLED` → 400；message 均以 `location` 开头。

**warning 结构**（仅未开始/已结束，不阻断）：以下响应新增 `warnings: DecorationWarning[]` 字段（无警告为空数组 `[]`，既有字段不变）：

- `PATCH /admin/pages/{id}` 保存响应（`PageDetail`）
- `GET /admin/pages/{id}` 详情响应（`PageDetail`，按当前草稿计算；查询失败降级为空数组）
- `POST /admin/pages/{id}/publish` 成功响应（`PagePublishResponse`；幂等命中、回滚返回 `[]`）
- `GET /admin/pages/{id}/preview` 响应（`PagePreviewResponse`，按草稿计算）

```json
{
  "code": "COUPON_ENDED",
  "message": "第 1 个区块 · 优惠券 → #103 已结束（已过失效时间）",
  "block_index": 0,
  "block_no": 1,
  "block_type": "coupon",
  "block_key": "blk_abc",
  "coupon_template_id": 103,
  "location": "第 1 个区块 · 优惠券 → #103"
}
```

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `code` | string | `COUPON_NOT_STARTED` / `COUPON_ENDED` |
| `message` | string | `{location} 尚未开始（未到生效时间）` / `{location} 已结束（已过失效时间）` |
| `block_index` / `block_no` / `block_type` / `block_key?` / `coupon_template_id` / `location` | 同上 | 与错误 `details` 同口径（无 `stage`） |

- 警告按区块顺序、区块内券 ID 数组顺序逐条列出（同一券被多个区块引用则每个区块各一条）。
- 保存响应样例（未开始券不阻断）：`200 OK`，`blocks[0].props.coupon_template_ids=[102]`，`warnings=[{ "code":"COUPON_NOT_STARTED", ... }]`。

#### 31.2.3 预览/小程序券卡真实数据（同一渲染出口）

`render_blocks` 的 `coupon` 区块输出（预览 `preview_page` 与小程序 `GET /api/page/{id}` 共用，保持向后兼容）：

```json
{
  "type": "coupon",
  "props": {
    "coupon_template_ids": [101, 102],
    "coupons": [
      {
        "template_id": 101,
        "name": "满100减10",
        "type": "full_reduction",
        "amount": 1000,
        "threshold": 10000,
        "valid_type": "fixed",
        "valid_from": "2026-12-01T00:00:00+08:00",
        "valid_to": "2027-01-31T23:59:59+08:00",
        "valid_days": null,
        "status": "enabled",
        "state": "active"
      },
      {
        "template_id": 102,
        "name": "无门槛5元券",
        "type": "no_threshold",
        "amount": 500,
        "threshold": 0,
        "valid_type": "relative",
        "valid_from": null,
        "valid_to": null,
        "valid_days": 7,
        "status": "enabled",
        "state": "active"
      }
    ]
  }
}
```

| `coupons[]` 字段 | 类型 | 说明（与领券中心 `CouponCenterItem` 同名字段一致；`status`/`state` 为增量字段） |
| --- | --- | --- |
| `template_id` | number | 券模板 ID（对齐 `GET /api/coupons/center` 的 `template_id`；前端小程序若沿用 `wx:key="id"` 可在视图模型里映射 `id: template_id`，不改 WXML 亦可） |
| `name` | string | 券名 |
| `type` | string | `full_reduction` / `no_threshold` |
| `amount` | number | 面额（分） |
| `threshold` | number | 使用门槛（分，0=无门槛） |
| `valid_type` | string | `fixed` / `relative` |
| `valid_from` / `valid_to` | string \| null | 北京时间 RFC3339（`+08:00`）或 `null` |
| `valid_days` | number \| null | 领取后有效天数或 `null` |
| `status` | string | `enabled` / `disabled` |
| `state` | string | `active` / `upcoming` / `ended` / `disabled`（服务端按当前时间计算） |

口径：

- `props.coupon_template_ids` 保留（仅 `status='enabled'` 且按原顺序），供既有小程序/后台保底；`props.coupons` 为其同序真实券卡；某券无法取得卡数据时不伪造，仅不出现在 `coupons`。
- 仍遵循 DEC-E-15：停用券不展示；过滤后为空则整块隐藏并 `degraded=true`。未开始/已结束但 `status='enabled'` 的券仍渲染，附 `state` 供后台提示（与 §31.2.2 warning 一致）。
- **与小程序券卡对齐方案**：两端均以本出口为唯一数据来源（后台预览取草稿，小程序取已发布快照）。字段口径：与领券中心 `CouponCenterItem` 同名字段完全一致（`template_id/name/type/amount/threshold/valid_type/valid_from/valid_to/valid_days` 共 9 个），`status`/`state` 为券卡增量字段（共 11 字段）；前端下一批（04）只需：① 后台 `BlockPreviewCard.vue` 用 `props.coupons` 渲染真实券名/面额（分→元）/门槛（`threshold>0` 满减，0 无门槛）/有效期（`fixed` 取 `valid_to`，`relative` 取 `valid_days`），`coupons` 缺失时回退现有 ID 占位；② 小程序 `utils/decoration.ts::buildBlockViewModels` 将 `props.coupons` 映射为券卡字段（保留 `id: template_id` 兼容现有 WXML `cp.id`），复用 `utils/marketing.ts` 的 `money/couponConditionText/couponValidityText` 格式化，卡片展示券名/面额/门槛/有效期。上线兼容：旧缓存响应最长 120s TTL 内可能无 `coupons` 字段（前端回退）；新字段为增量，旧前端忽略不受影响。

### 31.3 实现落点

- `crates/domain/src/decoration.rs`：新增 `CouponCard`、`DecorationWarning`、`coupon_block_location`；`CouponGateway` 增加默认方法 `coupon_cards`（未联通默认空集）；`PageDetail`/`PagePublishResponse`/`PagePreviewResponse` 增加 `warnings`。
- `crates/infra/src/marketing/coupon.rs`：`MarketingService::coupon_template_cards`（按 ID 批量读 `coupon_template`，复用 `coupon_template_state`）；`gateway.rs` 的 `MarketingCouponGateway` 实现 `coupon_cards`。
- `crates/infra/src/decoration/service.rs`：`render_blocks` 券区块输出 `props.coupons`；`validate_block_refs_on` 增加券存在/停用校验（保存/发布两阶段）；`coupon_warnings_for_blocks` 供 `page_detail`/`preview_page`/`publish_page` 输出 warning；`PreparedBlocks` 不变。
- 无迁移、无新依赖、无路由变更；错误体沿用 `ApiError`。

### 31.4 存量扫描口径与结果（只读）

口径：

- 扫描对象：本机 `stage_local`（`127.0.0.1:55433`，账号 `stage_app`，会话 `default_transaction_read_only = on`，不写库、不改数据）；时间 2026-12-31 北京时间。
- 「已发布装修页面」：`micro_page.status = 'published' AND deleted_at IS NULL`，内容以 `published_version_id` 关联的 `page_version.snapshot -> 'blocks'` 为准（线上生效快照，不含草稿）。
- 「引用券」：`blocks[]` 中 `type = 'coupon'` 的 `props.coupon_template_ids`（兼容 `coupon_ids`），每个 `(page_id, block_no, coupon_template_id)` 记为一条引用。
- 「已失效」：`missing`（券模板不存在）与 `disabled`（`status = 'disabled'`）为**阻断级失效**（与 §31.2.2 保存/发布阻断口径一致）；另单列提示级 `ended`（`status='enabled'` 且 `valid_type='fixed'` 且 `valid_to < now()`）与 `upcoming`（`valid_from > now()`）。

只读 SQL（CTE `published` / `refs` / `classified`；汇总与清单同一口径）：

```sql
WITH published AS (
  SELECT p.id AS page_id, p.name AS page_name, v.id AS version_id, v.version_no, v.snapshot
  FROM micro_page p
  JOIN page_version v ON v.id = p.published_version_id
  WHERE p.status = 'published' AND p.deleted_at IS NULL
),
refs AS (
  SELECT pu.page_id, pu.page_name, pu.version_no,
         (b.ord - 1)::int AS block_index, b.ord::int AS block_no,
         COALESCE(b.blk->>'key', b.blk->>'id') AS block_key,
         cid.value::bigint AS coupon_template_id
  FROM published pu
  CROSS JOIN LATERAL jsonb_array_elements(COALESCE(pu.snapshot->'blocks', '[]'::jsonb))
       WITH ORDINALITY AS b(blk, ord)
  CROSS JOIN LATERAL jsonb_array_elements_text(
       COALESCE(b.blk->'props'->'coupon_template_ids', b.blk->'props'->'coupon_ids', '[]'::jsonb)
  ) AS cid(value)
  WHERE b.blk->>'type' = 'coupon'
),
classified AS (
  SELECT r.*, t.name AS coupon_name, t.status AS tpl_status, t.valid_type, t.valid_from, t.valid_to,
    CASE
      WHEN t.id IS NULL THEN 'missing'
      WHEN t.status <> 'enabled' THEN 'disabled'
      WHEN t.valid_type = 'fixed' AND t.valid_to < now() THEN 'ended'
      WHEN t.valid_type = 'fixed' AND t.valid_from > now() THEN 'upcoming'
      ELSE 'active'
    END AS coupon_state
  FROM refs r LEFT JOIN coupon_template t ON t.id = r.coupon_template_id
)
-- 汇总：published_pages / pages_with_coupon_refs / coupon_refs / distinct_coupons /
--       invalid_blocking_refs(missing+disabled) / ended_refs / upcoming_refs / active_refs
-- 清单：WHERE coupon_state <> 'active' 按 page_id, block_no, coupon_template_id 排序，附 action
SELECT * FROM classified ORDER BY page_id, block_no, coupon_template_id;
```

本机 `stage_local` 实测结果：

| 指标 | 数值 |
| --- | --- |
| 已发布装修页面 | 1（`micro_page#1 首页（默认）`，`published_version_id=1`，`version_no=1`，`block_count=0`，空快照） |
| 引用券的已发布页面 | 0 |
| 券引用条数 | 0 |
| 涉及券模板数 | 0 |
| 阻断级失效（不存在+已停用） | 0 |
| 提示级（已结束 / 未开始） | 0 / 0 |
| 有效引用 | 0 |
| 运营处理清单 | **0 行（空清单）** |

- 运营处理清单文件（UTF-8 BOM CSV，仅表头，本次无待处理行）：`c:\Users\leooo\.trae-cn\team\projects\temp_20261231_07\coupon-stock-scan-20261231.csv`；列：`page_id,page_name,published_version_no,block_no,block_key,coupon_template_id,coupon_name,coupon_state,tpl_status,valid_from_bj,valid_to_bj,action`；处理建议：`missing`→替换或移除引用；`disabled`→重新启用或替换/移除；`ended`→确认展示策略并替换有效券；`upcoming`→确认上线时间跟踪。
- 说明：本机 `stage_local` 仅含极简种子（1 张券、空首页快照），**不是生产/UAT 存量**；本批未连接任何云端或生产库。生产/UAT 需另行授权后在同一只读会话用上述 SQL 重扫并替换 CSV。

### 31.5 测试与自检证据

- 环境：本机工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-1-coupon`，分支 `fix/1-coupon-chain`，基线 `origin/main = 80b6a6a`；`CARGO_PROFILE_DEV_DEBUG=0`、`CARGO_PROFILE_DEV_STRIP=debuginfo`、`CARGO_BUILD_JOBS=3`；未出现 os error 1455 / 链接器内存错误。
- `cargo fmt --all -- --check`：通过（0 差异）。
- `cargo clippy -p shop-domain -p shop-infra -p shop-api --all-targets --locked --offline -- -D warnings`：通过（0 warning），日志 `wt\evidence\coupon-clippy.log`。
- `cargo test -p shop-api --test decoration_tests --locked --offline -- --test-threads=3`：**53 passed; 0 failed**（含新增 3 项：`dec_coupon_save_and_publish_block_missing_or_disabled_with_location`、`dec_coupon_upcoming_and_ended_only_warn_and_preview_and_mp_share_cards`、`dec_coupon_selector_api_and_real_marketing_gateway_roundtrip`），日志 `wt\evidence\coupon-decoration-tests.log`。
- `cargo test -p shop-api --test marketing_tests --locked --offline -- --test-threads=3`：**16 passed; 0 failed**（既有券/营销回归）。
- `cargo test -p shop-infra --lib image_url --locked --offline`：**17 passed; 0 failed**（新增 `warnings` 字段后的 DTO 测试）。
- 新增测试覆盖：保存（含 autosave）与发布两阶段的不存在（404 `COUPON_TEMPLATE_NOT_FOUND`）/已停用（400 `COUPON_DISABLED`）阻断及 `location/field/details` 定位；未开始/已结束仅 warning 且保存/发布/预览/详情响应均返回；预览与小程序 `GET /api/page/{id}` 的 `props.coupons` 完全一致；真实 `MarketingCouponGateway` + 真实营销券接口的创建/停用/启用/列表搜索/预览/发布闭环；网关未联通时跳过校验（既有测试默认 `UnconnectedCouponGateway` 仍全绿，保持兼容）。
- 未执行：全量工作区测试、迁移测试、e2e/压测（不在本批范围）；未推送、未合并、未改 `local/develop`、未连接云端。

### 31.6 未决问题与前端对接清单

后端侧已完成，以下由前端批次（04）对接/确认：

1. 券选择器：复用 `GET /admin/marketing/coupons?keyword=<券名>&page_size=20`。**已按负责人确定的 B-lite 方案解决权限问题**：券列表与券详情只读接口接受 `marketing:read` 或 `decoration:edit` 任一即可（统一判定 `can_read_coupon_templates` / `require_coupon_read`，超管旁路；所有写接口维持 `marketing:coupon` 等原权限不变；两者都无仍 403 并写失败日志）；不新开接口、不扩营销权限，无未决项。
2. 后台发布弹层 `admin-web/src/utils/decoration.ts::buildPublishChecks` 目前无券检查；后端已在保存/发布响应返回 `warnings`、错误 `message + details.location + field`，前端只需展示并定位到区块；若要在弹层预告警，可读 `warnings` 或选择器返回的 `state/valid_from/valid_to`。
3. 后台预览 `BlockPreviewCard.vue`：改用 `block.props.coupons[]` 渲染真实券名/面额/门槛/有效期；`coupons` 缺失时回退现有 `coupon_template_ids` 占位（兼容旧缓存 ≤120s）。`state=upcoming/ended` 可展示提示标签但不隐藏（停用券仍由后端过滤，整块无可用券时隐藏）。
4. 小程序 `miniprogram/src/utils/decoration.ts::buildBlockViewModels` + `pages/index/index.wxml`：读取 `props.coupons[]`，视图模型保留 `id: template_id` 以兼容 `wx:key="id"`/`data-coupon-id`，复用 `utils/marketing.ts` 的 `money/couponConditionText/couponValidityText` 格式化，与领券中心券卡同字段同视觉；旧缓存无 `coupons` 时回退现有占位。
5. 口径确认：① 回滚沿用 §15.7 不重跑券校验、不返回券 warning；② 营销网关未联通（降级）时跳过券校验与 warning；③ 仅携带 `blocks` 的保存（含 autosave）触发校验，仅改名不阻断历史草稿；④ 已发布页面若券后置停用，无改动重复发布走幂等早退不再校验，靠运营清单清理后重新保存/发布生效。
6. 存量：本机 `stage_local` 空清单；UAT/生产只读扫描需另行授权执行并更新运营 CSV。

### 31.7 前端实现落点（04，分支 `fix/1-coupon-web`，功能提交 `e3afbbf`）

前端 15 个文件（10 个 `admin-web` + 5 个 `miniprogram`），与后端 `f7e1375`/`35dc9de` 配合；本轮 03 仅改文档，未改任何前端文件。

| 文件 | 落点摘要 |
| --- | --- |
| `admin-web/src/api/decoration.ts` | 封装券模板查询（复用 `GET /admin/marketing/coupons`）、页面详情/预览/保存/发布响应中的 `warnings` 与错误 `details` |
| `admin-web/src/components/decoration/CouponPickerDialog.vue` | 新增券模板选择器：按名称搜索、最多 6 张、可选显示停用券供存量整改、已选券名回显 |
| `admin-web/src/components/decoration/BlockPreviewCard.vue` | 预览券区块优先读 `props.coupons` 渲染真实券名/面额/门槛/有效期，缺失时回退编辑器缓存/无裸 ID 占位 |
| `admin-web/src/components/decoration/PublishPageDialog.vue` | 发布预检含券项；展示后端 `warnings` 与阻断错误 `details.location` 并支持定位（预检仅展示，最终以后端校验为准） |
| `admin-web/src/views/DecorationEditorView.vue` | 编辑器接入券选择弹层、已选券名卡片/状态标签、保存阻断与警告定位高亮（替换手工券 ID 输入） |
| `admin-web/src/views/DecorationPreviewView.vue` | 预览页展示真实券卡与 `warnings` 提示 |
| `admin-web/src/views/MarketingCouponsView.vue` | 营销券列表/弹窗新增「模板 ID」列与复制，便于填入/核对券引用 |
| `admin-web/src/utils/decoration.ts` | 前端预检/券状态与区块定位工具（错误码 `COUPON_TEMPLATE_NOT_FOUND`/`COUPON_DISABLED`、`details`/`location` 解析、`warnings` 映射） |
| `admin-web/src/styles/decoration.css` | 券选择器、已选券卡、阻断/警告定位高亮样式 |
| `admin-web/src/utils/__tests__/decoration06.test.ts` | admin-web 单测：券选择器上限/搜索、定位解析、预览真实券卡/回退 |
| `miniprogram/src/api/decoration.ts` | 小程序页面数据 `props.coupons` 类型补充 |
| `miniprogram/src/utils/decoration.ts` | `buildBlockViewModels`/`toCouponCardViews` 读 `props.coupons`，复用 `utils/marketing.ts` 的 `money/couponConditionText/couponValidityText`，保留 `id: template_id` 兼容 `wx:key="id"`，旧缓存回退占位且不展示裸 ID |
| `miniprogram/src/pages/index/index.wxml` | 首页券区块改用与领券中心一致的 `mk-coupon*` 券卡结构渲染真实券名/面额/门槛/有效期 |
| `miniprogram/src/app.wxss` | `@import "styles/marketing.wxss"` 复用领券中心券卡样式 |
| `miniprogram/src/utils/__tests__/decoration06.test.ts` | 小程序单测：`props.coupons` 映射、回退占位不出现「券模板 #」裸 ID |

验证方式（05 独立验收证据见 `QUALITY.md` §27.5/§27.6/§27.9）：

- 前端单测：`npx vitest run --reporter=dot` → 38 文件 / **273 passed / 0 failed**（含两端 `decoration06.test.ts`）。
- 前端类型与静态：`npm run typecheck`（admin-web `vue-tsc` + miniprogram `tsc` ×2）exit 0；`npm run lint` exit 0。
- 端到端（真实后端 + 后台前端 + 无头 Chrome）：`e2e-qa.mjs` 19/19、`e2e-qa2.mjs` 15/17（2 项为脚本等待无变更保存的假失败）、`e2e-qa3.mjs` 7/7。
- 后端联动回归：`decoration_tests` 53 passed / `marketing_tests` 17 passed（隔离库、skip=0）；05 独立权限矩阵 48/48（B-lite）。
- 未测：小程序真机/微信开发者工具（仅浏览器 375 预览与 WXML/WXSS 同源类名核对）、全量 `npm run test:e2e`、生产/UAT 存量只读扫描；明细见 `QUALITY.md` §27.8/§27.9.6。

## 32. 第 2 批前端实现落点

范围：店铺装修 P0/P1 预览与链接整改（第 2 批，前端侧）。基线 `origin/main = f5c2377`；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-2-preview`，分支 `fix/2-preview-links`，提交 `981d5e3`；不改 `local/develop` 与 fix-1 工作树，不推送、不合并远端，不改 Rust，不新增依赖与迁移。

### 32.1 改动文件与职责（10 个）

| 文件 | 变更 | 职责摘要 |
| --- | --- | --- |
| `admin-web/src/components/decoration/LinkPicker.vue` | 新增 | 统一跳转选择器：轮播图/图片/公告/底部导航四处共用；类型集合按能力配置（基础 `page/product/category/product_list`，轮播图/图片/公告开启 `coupon`，公告开启社区/我的，底导开启社区/我的/购物车且不开启 `coupon`）；`coupon` 统一显示「优惠券」；切换类型清空旧目标、清空目标不残留旧目标提示；支持内联布局与自定义 testid |
| `admin-web/src/components/decoration/LinkTargetInput.vue` | 删除 | 旧的三处区块专用选择器移除，能力由 LinkPicker 统一承载 |
| `admin-web/src/utils/decoration.ts` | 修改 | `NAV_TARGET_LABELS` 补齐 `coupon: '优惠券'`；新增 `linkTypesForCapabilities` / `linkRequiresTarget`；新增 `findInvalidBlockLinks` / `validateBlockLinks`（类型非空且为 `page/product/category/coupon` 时目标必须为正整数，`product_list/community/mine/cart` 不要求目标）；`buildPublishChecks` 新增 `link` 校验项；新增 `buildPreviewUrl`（新标签页 hash 路由）；导航发布预检复用目标必填规则 |
| `admin-web/src/views/DecorationPreviewView.vue` | 修改 | 默认模式由 `preview.unpublished` 决定：无未发布修改默认线上快照、隐藏「直到点击发布」蓝条并禁用发布按钮；有未发布修改保持草稿预览；区块索引改用 `blockTypeLabel` 中文名 |
| `admin-web/src/views/DecorationEditorView.vue` | 修改 | 预览按钮改为 `target="_blank"` 新标签页；保存草稿前前端拦截无效跳转并展示定位错误；三处跳转选择器（轮播图/图片/公告）改用 LinkPicker 并去掉硬编码类型数组；属性标题去除英文类型键名 |
| `admin-web/src/views/DecorationPagesView.vue` | 修改 | 页面列表预览入口改为新标签页打开 |
| `admin-web/src/views/DecorationNavView.vue` | 修改 | 底部导航接入 LinkPicker（内联、开启社区/我的/购物车能力、不开启 `coupon`，恢复后端白名单集合、展示未上线页面标记）；移除原有内联类型下拉、目标下拉与重复的页面/商品/分类加载逻辑 |
| `admin-web/src/components/decoration/PublishPageDialog.vue` | 修改 | 发布提交前调用 `validateBlockLinks` 前端拦截，返回 `400 LINK_INVALID` 定位提示，不发送发布请求 |
| `admin-web/src/styles/decoration.css` | 修改 | 新增 `.dec-link-picker-inline` 内联选择器布局样式 |
| `admin-web/src/utils/__tests__/decoration06.test.ts` | 修改 | 新增单测：四类入口中文标签与能力类型集合（`coupon` 显示「优惠券」）、区块跳转目标校验与旧目标不残留、发布校验 `link` 项 |

### 32.2 接口与数据结论

- 线上快照复用既有公开接口 `GET /api/page/:id`（`decorationApi.getOnlinePage`），预览页 `unpublished` 已由 `GET /admin/pages/:id/preview` 返回，**无需新增后端接口或数据迁移**。
- 后端口径核对：后端已对 `coupon` 缺目标在保存与发布双路径返回 400 拦截；前端预检与后端保持同向。

### 32.3 已知缺口与验证

- **已知缺口（P2，不立项）**：后端已对 `coupon` 缺目标在保存与发布双路径返回 400 拦截；真正缺口是券目标的存在性与停用状态未校验，列为 P2、不立项。
- 验证结果（分支 `fix/2-preview-links`，功能提交 `981d5e3`）：`npm run typecheck`（admin-web + miniprogram）通过；`npm run lint` 通过；`npm run test -- --run` 38 个测试文件 / **278 passed**；`npm run build --workspace=admin-web` 通过；根 `npm run build` 中 miniprogram 因未设置 `MINIPROGRAM_API_BASE_URL` 按既有脚本退出（本轮未改小程序代码）。
- 未执行：e2e、后端 Rust 测试；状态：已实现、待 05 验收。

### 32.4 P1 整改补充（负责人定案）

| 文件 | 变更 | 职责摘要 |
| --- | --- | --- |
| `admin-web/src/stores/session.ts` | 修改 | 会话存储由 `sessionStorage` 迁至 `localStorage`：旧 `sessionStorage` 值一次性迁移后删除；登录写入 `localStorage` 并清理旧值；退出、401 与恢复失败清理、过期判断覆盖两种来源；保留新标签页预览 |
| `admin-web/src/stores/__tests__/session.test.ts` | 修改 | 新增单测：旧 `sessionStorage` 迁移删除、新标签页/刷新读取 `localStorage` 会话、登录写入与退出/401 后两种存储彻底清空、过期会话两种来源均清理 |
| `admin-web/src/utils/decoration.ts`、`admin-web/src/components/decoration/LinkPicker.vue`、`admin-web/src/views/DecorationEditorView.vue`、`admin-web/src/views/DecorationNavView.vue` | 修改 | `coupon` 改为能力开关：轮播图/图片/公告开启并显示「优惠券」，底部导航不开启 `coupon`（恢复后端白名单集合：`page/product/category/product_list/community/mine/cart`）；导航发布预检拒绝 `coupon` |
| `admin-web/src/utils/__tests__/decoration06.test.ts` | 修改 | 更新能力配置单测：底导类型集合不含 `coupon`、含购物车；`validateNavClient` 对导航 `coupon` 返回 `LINK_INVALID` |

- P1 整改后验证（分支 `fix/2-preview-links`）：`npm run typecheck`（admin-web + miniprogram）通过；`npm run lint` 通过；`npm run test -- --run` 38 个测试文件 / **278 passed**；`npm run build --workspace=admin-web` 通过；根 `npm run build` 中 miniprogram 因未设置 `MINIPROGRAM_API_BASE_URL` 按既有脚本退出。
- 已知缺口口径：后端已对 `coupon` 缺目标在保存与发布双路径返回 400 拦截；真正缺口是券目标的存在性与停用状态未校验，列为 P2、不立项。

## 33. 性能优化第二批 2-5：小程序商品列表价格排序下沉同库 SQL（D8-A，2026-12-31）

范围：方向 7 方案 D8-A，仅改 `GET /mp/products` 的 `price_asc` / `price_desc` 分支的 SQL 下沉；**本批不新增迁移、不新增索引，旧索引不变**（负责人定案 A，理由见 §33.3）；不改接口契约、不改 `comprehensive` / `sales`、不改 COUNT/分页公式。分支 `perf/2-5-price-sort`，基线 `origin/main = b1fe82aff7b027ac767434095b05cd39288b4d66`，工作树 `C:\My_Project_Leo\TraeStage3\wt\perf-2-5`，证据目录（工作树外）`C:\My_Project_Leo\TraeStage3\wt\evidence-2-5\`。

### 33.1 契约（不变项与分支选择）

- 请求：`GET /mp/products`，参数 `category_id`、`keyword`（仅名称，`%`/`_` 字面转义）、`sort`（`comprehensive`/`price_asc`/`price_desc`/`sales_desc`/`sales_asc`/`sales`，非法值 400；其中 `sales_desc`/`sales_asc` 为 §44 UX9 新增，见 §44）、`page`（默认 1，0 报 400）、`page_size`（默认 20，1–100）；仅 `status='on_sale' AND deleted_at IS NULL`。
- 响应：`items/page/page_size/total/has_more/sales_pending/inventory_connected` 字段与 `MpProductCard` 结构、`total` 的 COUNT 查询、`has_more = offset + items.len() < total` 公式、空页与 offset 超出行为一律不变；`items[].price_min_cents/price_max_cents/price_display` 仍取 `product` 冗余列，不因排序键改为可售最低价而变化。
- 分支选择（`list_products_mp`）：
  1. `sort ∈ {price_asc, price_desc}` 且 `inventory.is_connected()` 且 `realtime_inventory.is_some()`（生产 `shop-api` 与真实库存联调测试环境）→ **新单条 SQL**：`candidates`（窄列）→ `sellable`（可售最低价）→ `page_ids`（排序 + LIMIT/OFFSET）→ 回表 `product`；
  2. `sort ∈ {price_asc, price_desc}` 且 `inventory.is_connected()` 且 `realtime_inventory.is_none()`（仅测试注入 `FakeInventory` 等 mock/桩）→ **保留原 Rust 分支**（全量商品宽行 + 全量 SKU + 全量库存 + Rust 稳定排序），相关 mock 与既有断言不改；
  3. `inventory` 未连通 → 保留原通用 SQL 分支（`ORDER BY p.price_min_cents ASC/DESC NULLS LAST, p.published_at DESC NULLS LAST, p.id DESC`）；
  4. `comprehensive` / `sales` 分支未改动（本节为价格批次历史口径；UX9 起非 legacy `sales` 的列表请求会回填真实 `sales_30d` 并将 `sales_pending` 置 `false`，`sales_desc`/`sales_asc` 独立 SQL 分支详见 §44）。
- 本页商品卡片的 `stock_total` / `sold_out` / `inventory_connected` 仍由页面级 SKU 查询 + `fetch_stock_on` 汇总，口径不变。

### 33.2 SQL 结构与等价性

单条 SQL（`ProductService::mp_price_sort_builder`，[mp.rs](crates/infra/src/product/mp.rs)）：

1. `candidates AS MATERIALIZED (SELECT p.id AS product_id, p.price_min_cents, p.published_at FROM product p <push_mp_filters>)`：`push_mp_filters` 在 candidate 的 `FROM product p` 之后、闭合括号之前调用，过滤条件与 COUNT 查询同源；`MATERIALIZED` 只算一次并让计划器知道候选规模。
2. `sellable AS (SELECT s.product_id, MIN(s.price_cents) AS sellable_min FROM sku s JOIN inventory_balance ib ON ib.sku_id = s.id JOIN candidates c ON c.product_id = s.product_id WHERE s.deleted_at IS NULL AND s.price_cents IS NOT NULL AND (ib.on_hand - ib.locked) > 0 GROUP BY s.product_id)`：只在候选商品范围内求可售最低价。
3. `page_ids AS (SELECT c.product_id AS page_id, COALESCE(sellable.sellable_min, c.price_min_cents) AS sort_price, c.published_at AS sort_published_at FROM candidates c LEFT JOIN sellable ON sellable.product_id = c.product_id ORDER BY COALESCE(sellable.sellable_min, c.price_min_cents) ASC|DESC NULLS LAST, c.published_at DESC NULLS LAST, c.product_id DESC LIMIT $n OFFSET $m)`：三级排序键与分页参数。
4. 外层 `SELECT {PRODUCT_COLUMNS} FROM page_ids JOIN product p ON p.id = page_ids.page_id ORDER BY page_ids.sort_price ASC|DESC NULLS LAST, page_ids.sort_published_at DESC NULLS LAST, page_ids.page_id DESC`：按 `page_ids` 排序键回表取完整商品列，仅本页 20 行（或 `page_size` 行）进入宽行与 Rust，顺序与第 1 步严格一致。

等价性对照（旧 Rust 分支 → 新 SQL）：

| 语义 | 旧 Rust 分支 | 新 SQL |
| --- | --- | --- |
| 可售 SKU 过滤 | `sku.deleted_at IS NULL`，`price_cents` 为 `None` 跳过 | `s.deleted_at IS NULL AND s.price_cents IS NOT NULL` |
| 可用库存判定 | `available_stock_on` 返回 `(on_hand - locked).max(0)`，`> 0` 才计入；无余额行视为 0 | `JOIN inventory_balance ib ON ib.sku_id = s.id AND (ib.on_hand - ib.locked) > 0`（无余额行不匹配） |
| 商品可售最低价 | 每个 `product_id` 取满足条件 SKU 的 `MIN(price_cents)`，无则缺省 | `GROUP BY s.product_id` 取 `MIN(s.price_cents)`，无则 LEFT JOIN 为 NULL |
| 排序主键 | `sellable_min.or(price_min_cents)`：`Some` 在前、`None` 在后（升/降序均如此），同值按 `a.cmp(b)` 或 `b.cmp(a)` | `COALESCE(sellable.sellable_min, c.price_min_cents) ASC/DESC NULLS LAST` |
| 次序键 | `published_at` 降序且 `None` 在后（`right.published_at.cmp(&left.published_at)`） | `published_at DESC NULLS LAST` |
| 末级键 | `right.id.cmp(&left.id)` | `product_id DESC` |
| 分页切片 | `all_products[offset .. offset+page_size]`，offset 超出为空 | `LIMIT $n OFFSET $m`，offset 超出为空 |

旧实现需要「全量商品宽行（含 `detail_html`）+ 全量 SKU + 全量库存」三条 autocommit SELECT 再在 Rust 排序；新实现为单条 SQL，**不存在旧实现中「分页查询与库存/改价读取之间毫秒级不一致」的窗口**（单语句快照内完成排序与回表；页面级库存汇总仍是随后独立查询，与旧实现一致）。

### 33.3 索引：本批不新增索引（负责人定案 A）

- 原方案拟新增部分索引 `idx_sku_active_product_price ON sku (product_id, price_cents) WHERE deleted_at IS NULL AND price_cents IS NOT NULL`（迁移 `20261229120400`）。隔离库实测结论（`perf25_bench`，20k 商品 / 80k SKU 合成数据）：该新索引仅在候选 ≤30（关键词命中 10 个候选）时被计划器选中，`EXPLAIN ANALYZE` 7.941ms；无该索引时同查询走既有 `idx_sku_product (product_id, deleted_at)` 的 `Bitmap Index Scan`，`EXPLAIN ANALYZE` 7.727ms，计划代价等价，**收益接近零**（`10-explain-kw-without-index.log` / `11-explain-kw-with-index.log`）。
- 负责人定案 A：不引入该索引，已删除 `migrations/20261229120400_perf_sku_active_product_price_index.{up,down}.sql` 与 `migrations/README.md` 对应登记；**本批无新增迁移，旧索引（`idx_sku_product`、`uk_sku_code` 等）一律不变**。提速来源是 SQL 下沉（窄 CTE + 单条 SQL + 仅本页回表），不是新索引。
- 无新索引状态核验（`perf25_bench` 已删除该索引；日志 `16-explain-new-noindex.log`、`17-bench-after-noindex.json`）：
  - 全量 `price_asc` 第 1 页 / 第 50 页 / 分类筛选：计划仍为 `CTE candidates → Hash Left Join → Sort (Sort Method: top-N heapsort, Memory 26kB/164kB/27kB) → Limit → Nested Loop → Index Scan using product_pkey (loops=20)`，回表仅本页 20 行；sku 侧在候选 18,750 / 1,000 行时选 `Seq Scan on sku` + `HashAggregate`。
  - 关键词筛选（10 个候选，`name ILIKE '%0012%'`）：sku 侧 `Nested Loop → Bitmap Index Scan on idx_sku_product (rows=3 loops=10)`，即走既有索引，`EXPLAIN ANALYZE` 6.801ms。
  - 空库从零迁移核验（隔离库 `perf25_mig2`，PG 17.12，`18-fresh-migrate-23.log`）：`cargo run --bin migrate` 应用 **23** 条、`max(version)=20261229120300`；`idx_sku_active_product_price` 不存在；`sku` 索引集合仍为 `idx_sku_product / sku_pkey / uk_sku_code`；历史 4 条性能索引（`idx_orders_user_id_desc`、`idx_log_created_id`、`idx_inventory_ledger_created_id`、`idx_inventory_ledger_sku_created_id`）保留。
- 注：`EXPLAIN ANALYZE` 的 `Execution Time`（全量 137–184ms）包含向 psql 客户端传输 20 行完整 `PRODUCT_COLUMNS`（含 `detail_html`，约 120KB）的时间，不等于接口耗时；接口耗时见 §33.4。

### 33.4 测试、门禁与耗时对比

- 单元测试（纯 SQL 结构断言，`crates/infra/src/product/mp.rs::tests`，3 项）：有过滤升序（断言三段 CTE 顺序、`push_mp_filters` 位于 candidate 的 `FROM product p` 之后且闭合括号之前、`sellable` 过滤条件、`page_ids` 排序键与 `LIMIT $3 OFFSET $4`、占位符 `$1..$4` 连续且外层无占位符、回表排序键）、无过滤降序（`$1..$2`）、仅关键词（`$1..$3`）。
- 集成测试（`crates/api/tests/product_mp_tests.rs`，`new_with_real_inventory()` 走 SQL 分支；既有 8 项走 `FakeInventory` 的 Rust 分支用例全部保留通过，共 11/11）：
  - `price_sort_sql_sellable_min_nulls_ties_fallback_and_exclusions`：可售最低价（忽略零库存/无余额/软删 SKU）、全部锁定回退 `price_min_cents`、同价按 `published_at DESC` 与 `id DESC`、`price_min_cents` 为 NULL 但可售 SKU 有价时取 SKU 价、排序键 NULL 在升/降序均 NULLS LAST、二级键 `published_at` NULLS LAST、已下架/软删排除、页面库存字段（`stock_total/sold_out/inventory_connected`）。
  - `price_sort_sql_pagination_has_more_and_offset_beyond`：`page_size=2` 三页拼接顺序与不重复、`has_more` 边界、`page=4`（offset 6 > total 5）空页且 `total=5/has_more=false`、降序首页、无匹配空结果。
  - `price_sort_sql_applies_category_and_keyword_filters`：分类、关键词、二者组合在 CTE 内过滤且 `total` 一致。
- 门禁（本机隔离环境，`CARGO_PROFILE_DEV_DEBUG=0`/`STRIP=debuginfo`/`CARGO_BUILD_JOBS=4`，`TEST_DATABASE_URL` 指向 `perf25_it`；定案 A 删除迁移后重跑，日志 `19-gate-fmt-final.log`、`20-gate-clippy-final.log`、`21-gate-test-workspace-final.log`）：
  - `cargo fmt --all -- --check` EXIT=0；
  - `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` EXIT=0；
  - `cargo test --workspace --locked --offline --no-fail-fast -j 4 -- --test-threads=4`：38 个目标 **756 passed / 2 failed / 758**；基线 `b1fe82a` 只读副本（`wt\perf-2-5-baseline`）同环境同命令 **750 passed / 2 failed / 752**；两轮失败逐名同因：`reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`、`plt_x_production_missing_env_and_db_fails_startup`（Windows `env_clear` `os error 10106`）；净增 6 个通过全为本次新增（3 单测 + 3 集成），既有断言未放宽。
- 定向前后耗时（同一 `perf25_bench`、同一参数、同机同库；HTTP 端到端墙钟，warmup 3 + 20 次取中位数；基线二进制 `b1fe82a` 与改后二进制均在**无新索引**的同一状态运行（改后即交付代码，未建 `idx_sku_active_product_price`）；6 场景响应体 `sha256` 与基线逐一完全一致）：

| 场景（page_size=20） | 基线中位 | 改后中位 | 变化 | 基线 p95 | 改后 p95 |
| --- | --- | --- | --- | --- | --- |
| `price_asc` 全量第 1 页（total 18750） | 731.782ms | 66.169ms | -91.0% | 766.124ms | 83.185ms |
| `price_asc` 全量第 50 页（offset 980） | 698.614ms | 63.304ms | -90.9% | 744.092ms | 86.946ms |
| `price_desc` 全量第 1 页 | 726.119ms | 65.823ms | -90.9% | 826.087ms | 101.323ms |
| `price_asc` 分类 9003（total 1000） | 67.300ms | 36.627ms | -45.6% | 98.364ms | 53.108ms |
| `price_asc` 关键词 0012（total 10） | 42.197ms | 45.802ms | 同计划噪声范围（均走 `idx_sku_product`） | 57.935ms | 67.197ms |
| 对照 `comprehensive` 第 1 页 | 28.202ms | 29.455ms | 噪声范围 | 42.822ms | 44.105ms |

（证据：`07-bench-baseline.json`、`17-bench-after-noindex.json`；此前建新索引状态下同机实测中位为 48.3–58.5ms，与无索引的 63.3–66.2ms 差异属同机波动，进一步印证新索引无实质收益，故按定案 A 不引入；结论不依赖该索引。）

数据量口径：`perf25_bench` 合成数据——product 20,000（on_sale 18,750 / off_sale 625 / 软删 625）、`detail_html` 每行 5,760B（180 段 md5，合计原始约 110MB，表总大小 126MB）、sku 80,000（每商品 4 个：1 软删最低价 + 1 零库存最低价 + 2 有库存）、inventory_balance 80,000、category 21。属本机隔离合成数据定向对比，非生产压测，不作为吞吐/并发承诺。

### 33.5 已知边界变化与故障语义

- **已接受的行为变化（不得视为回归）**：`price_asc` / `price_desc` 且 `realtime_inventory.is_some()` 时，新 SQL 直接读同库 `inventory_balance`。若该子查询因数据库错误失败（例如库存表不可读/权限异常），旧实现会在 `fetch_stock_on` 中吞掉错误、按 `price_min_cents` 排序返回 200 且 `inventory_connected=false`；新实现将整条 SQL 失败映射为 500（`AppError::internal`，与其它数据库错误一致）。页面级库存汇总（`fetch_stock_on`）的降级语义不变。
- `realtime_inventory.is_none()` 的 Rust 全量排序分支与 `FakeInventory` mock 语义完整保留，仅 `new_with_real_inventory()` 等注入同库库存的场景走新 SQL。
- 单条 SQL 消除了旧实现「全量商品读取 → 全量 SKU 读取 → 全量库存读取 → Rust 排序」三段 autocommit SELECT 之间的改价/库存瞬时不一致窗口；新 SQL 仍读取一次语句快照，排序与回表一致，页面级库存汇总为随后独立查询（与旧实现相同，可能晚于排序快照数毫秒）。
- 未做：不改 `miniprogram` 前端；不改 `sales`/`comprehensive`；不改 `MpProductCard` 响应字段；不新增迁移/索引、不改任何旧索引；不新增缓存。

## 34. 第 3 批前端实现落点：PC 后台店铺装修五类 P1 体验整改

范围：PC 后台店铺装修模块五类 P1（去技术黑话/调试入口、真实滚动定位、拖拽排序与任意位置插入、可执行发布校验与字段级即时校验、弹层焦点与看小程序/导航字数）。基线 `origin/main = 5304e723b0d1a539cc5f9e34e26c6643952b855d`；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-3-ux`，分支 `fix/3-ux-p1`；**不改 Rust 后端、不改接口契约、不新增依赖与迁移**，未推送、未合并远端，不动 `local/develop`。五类均可在前端独立实现，无需后端配合。

### 34.1 改动文件与职责

| 文件 | 变更 | 职责摘要 |
| --- | --- | --- |
| `admin-web/src/utils/dialogFocus.ts` | 新增 | 弹层焦点工具与 `vFocusTrap` 指令：打开时焦点移入首个可聚焦元素、Tab/Shift+Tab 循环、Esc 关闭（`preventDefault/stopPropagation`）、卸载归还焦点；导出 `getFocusableElements`/`nextFocusIndex`/`handleDialogKeydown` 供单测 |
| `admin-web/src/components/decoration/MiniProgramLink.vue` | 新增 | 统一「看小程序」链接：读取 `VITE_MP_PREVIEW_URL`，仅接受 http(s) 且拒绝 localhost/127.0.0.1/::1；未配置时展示禁用占位「看小程序（未配置地址）」与配置提示 |
| `admin-web/src/utils/decoration.ts` | 修改 | 新增 `insertBlockAt`（0..length 任意位置插入，保留 `insertBlockAtEnd`）、`moveBlockTo`、`canvasScrollTopForBlock`、`buildLocateQuery`、`canConfirmPublish`、`navTextLength`/`validateNavTextInput`、`resolveMiniProgramPreviewUrl`/`miniProgramPreviewUrl`、`isDecorationQaStatesEnabled`、`merchantFriendlyMessage`；`buildPublishChecks` 改为逐项输出并带 `blockIndex/blockNo/blockType/blockTypeLabel/target/reason/field/itemIndex/couponTemplateId/code`，未通过项 `label` 固定为「第 N 个区块 · 类型 · 具体对象 · 原因」；`findInvalidBlockLinks` 增加结构化 `reason` 并去除错误码；`DECO_ERROR_EXPLAIN` 去除全部内部编号/错误码原文，`describeDecorationError` 的 `banner` 为商户友好文案、`codeText` 承载错误码/字段/HTTP 状态次级信息；`validateNavClient` 增加导航文字超 6 字阻断（`NAV_TEXT_TOO_LONG`） |
| `admin-web/src/views/DecorationEditorView.vue` | 修改 | 结构列表选中/深链 `?block=&coupon=&field=`/定位统一走 `locateBlock`：`canvasScrollRef` 画布滚动并加 `is-located` 高亮、属性面板滚动并聚焦字段、券卡高亮；结构项支持 HTML5 拖拽排序（`moveBlockTo`）并保留上移/下移；区块库新增插入位置选择与结构项「下方插入」；字段级即时校验（`touchedFields` + `buildPublishChecks` 复用）覆盖轮播图片/间隔/高度、图片、商品选品与分类、分类项数量/名称/图标、公告文字、券数量/单券、跳转；清理 `05 素材`/`01 分类`/`DEC-E-14/15/17`/`BANNER_IMAGES_REQUIRED`/`BLOCK_LIMIT`/权限码等可见黑话，错误码次级展示，技术说明收进「技术详情」折叠区；区块库/删除弹层接入 `vFocusTrap` |
| `admin-web/src/components/decoration/PublishPageDialog.vue` | 修改 | 新增「未通过项」逐条列表（`publish-failed-item` + 定位按钮）与完整校验列表；`confirmDisabled = !canConfirmPublish({confirming, canPublish, failedCount})`，有未通过项时确认发布禁用并显示 `publish-blocked-hint`；`runPublish` 增加未通过项/权限前端拦截；错误码次级展示；发布提示去 `idempotency_key` 原文并收进「技术详情」；接入 `vFocusTrap` |
| `admin-web/src/views/DecorationPreviewView.vue` | 修改 | 发布校验逐条未通过项列表与定位按钮（携带 `field`）；错误文案走 `describeDecorationError` + 次级错误码；移除 `DEC-E-01/02`/`decoration:publish` 等可见黑话；区块索引改 1-based 中文；发布弹层透传 `field` 定位 |
| `admin-web/src/views/DecorationPagesView.vue` | 修改 | 「看小程序」改用 `MiniProgramLink`；清理 `05 素材`/`decoration:edit`/`decoration:publish`/`400 PAGE_LIMIT`/`400 HOME_PAGE_PROTECTED` 等可见黑话；错误码次级展示；发布弹层加载券信息（`marketingApi.coupon`，404 标缺失，403/网络异常保留服务端校验）并支持 `@locate` 跳编辑器定位；新建/下线/删除弹层接入 `vFocusTrap` |
| `admin-web/src/views/DecorationNavView.vue` | 修改 | 「看小程序」改用 `MiniProgramLink`；导航文字 `validateNavTextInput` 输入即时提示 6 字上限（`nav-text-error-*`）并在保存/发布前阻断超限；清理 `点击看拦截提示`/`400 NAV_COUNT_INVALID`/`ICON_REQUIRED`/`05 素材`/`decoration:publish` 等可见黑话；错误码次级展示；数量上限/发布弹层接入 `vFocusTrap` |
| `admin-web/src/views/DecorationShopView.vue`、`DecorationThemeView.vue`、`DecorationTermsView.vue`、`DecorationConsentsView.vue` | 修改 | 「看小程序」改用 `MiniProgramLink`；清理 `05 素材`/`shop:manage`/`decoration:edit`/`400 COLOR_INVALID`/`DEC-THM-04`/`DEC-TRM-06`/`400 TERMS_EMPTY`/`TECH §15.4`/幂等等可见黑话；错误码次级展示；条款发布弹层接入 `vFocusTrap` |
| `admin-web/src/components/decoration/{CouponPickerDialog,CategoryPickerDialog,ProductPickerDialog,VersionsDialog,BlockPreviewCard}.vue`、`admin-web/src/components/assets/AssetPickerDialog.vue` | 修改 | 弹层接入 `vFocusTrap`；清理 `05 素材`/`01 分类/商品`/`06 ...`/`400 GOODS_LIMIT`/`VERSION_IS_CURRENT`/`asset:read` 等可见黑话；版本/素材错误码次级展示 |
| `admin-web/src/utils/navigation.ts`、`admin-web/src/App.vue` | 修改 | 从装修模块导航移除 `dec-states`「异常与边界态」；`/admin/decoration/states` 路由默认回退微页面列表，仅 `VITE_SHOW_DECORATION_STATES=1` 或 `?qa=1` 显式开启时渲染 QA 页（代码保留） |
| `admin-web/src/views/CategoryView.vue`、`AssetCenterView.vue`、`utils/pageRules.ts` | 修改 | 同步清理商户可见 `05 素材选择器`/`01 分类管理`/`01 商品主图场景`/`06 装修轮播场景`/`asset:read` 等编号与权限码黑话 |
| `admin-web/src/styles/decoration.css` | 修改 | 新增拖拽/定位/字段错误/错误码/下拉错误样式（`is-dragging`/`is-drag-over`/`is-located`/`is-field-error`/`dec-field-error`/`dec-error-code`） |
| `admin-web/src/utils/__tests__/decorationUx.test.ts` | 新增 | 7 项单测：画布滚动定位与深链参数、拖拽排序与任意位置插入、发布校验逐项文案与按钮禁用、焦点困守与 Esc、素材选择器 Tab 循环（跳过隐藏/不可聚焦元素并可到达确认选择，见 §34.5）、导航字数即时校验、黑话清理/技术详情/QA 入口/看小程序地址断言 |
| `admin-web/src/utils/__tests__/decoration06.test.ts`、`navigation.test.ts` | 修改 | 适配新的逐项校验文案/错误码次级展示/链接校验结构；导航测试断言装修 6 个页签且不含 `dec-states` |

### 34.2 接口、配置与兼容性

- **无后端改动**：不改 Rust、不改 `/admin/pages`、`/admin/navigation`、`/admin/theme`、`/admin/terms` 等既有接口与响应字段；发布校验全部在前端复用既有 `blocks`、`couponLookup` 与 `getPage/getNav/listVersions` 数据；列表页发布弹层的券预检复用既有 `GET /admin/marketing/coupons/{id}`（404 标记缺失，403/网络异常不阻断弹层，最终由服务端裁决）。
- **新增前端配置（可选）**：`VITE_MP_PREVIEW_URL` 配置「看小程序」跳转地址（必须 http/https，localhost/127.0.0.1/::1 视为未配置并展示占位）；`VITE_SHOW_DECORATION_STATES=1` 或 URL `?qa=1` 显式开启已隐藏的 QA 探测页。
- **兼容性**：保留券选择器、预览默认模式（线上快照/草稿）、LinkPicker、中文标签与既有 `data-testid`；保留 `insertBlockAtEnd`、`moveItemInArray`、`validateBlockLinks` 等既有导出供既有调用/测试使用；`describeDecorationError` 保留 `banner` 字段但改为商户友好文案，新增 `codeText`。
- **排序保存**：拖拽/上移/下移/任意位置插入均只修改 `blocks` 顺序，沿用既有草稿自动保存 PATCH 全量 `blocks`，服务端按数组顺序落库，无新增排序字段。

### 34.3 验证结果

- `npm run typecheck`（admin-web `vue-tsc` + miniprogram `tsc` ×2）：通过（exit 0）。
- `npm run lint`：通过（exit 0，0 errors / 0 warnings）。
- `npm test`（vitest）：**39 个测试文件 / 285 passed / 0 failed**（含新增 `decorationUx.test.ts` 7 项；`decoration06.test.ts` 14 项；`navigation.test.ts` 5 项）。
- `npm run build --workspace=admin-web`：通过（vite 296 modules，dist 生成成功；仅既有 chunk >500kB 提示）。

### 34.4 风险与未测项

- **未做浏览器端真实交互验收**：本轮未启动真实后端/e2e/无头浏览器，也未在微信开发者工具或真机验证；以下行为仅由纯函数单测与组件源码断言覆盖，需 05/06 在真实后台联调时重点复核：① 画布 `scrollIntoView({block:'center'})` 在真实滚动容器中的视觉定位与 `is-located` 高亮；② HTML5 拖拽在浏览器中的拖拽手柄/放置指示与移动端无关（PC 固定 1440）；③ `vFocusTrap` 在真实浏览器中首个焦点元素选择、Tab 循环与 Esc 关闭、关闭后焦点归还（P1-1 修复后需 05 复验素材选择器 Tab 循环）；④ 字段定位后 `focus()` 对具体输入控件/按钮的聚焦效果。
- **`?block=&coupon=` 深链**：编辑器读取 `block/coupon/field` 并定位；仅当目标区块存在时生效，越界/无效参数静默忽略（不报错）。
- **「看小程序」**：默认未配置时显示禁用占位，需部署环境设置 `VITE_MP_PREVIEW_URL` 才可跳转；未改小程序预览壳地址本身。
- **QA 探测页**：代码保留但默认路由回退微页面列表，仅显式开关可见；既有针对 `#dec-states` 的旧 e2e 脚本未在本批更新（本批未运行 e2e）。
- **既有其他模块**：订单/库存/营销/商品编辑等模块仍存在 `idempotency_key` 或编号文案（非本批店铺装修范围），未在本批改动。
- **发布校验边界**：前端预检与后端规则同向但以后端最终裁决为准；券信息未加载（如缺少 `marketing:read` 或网络异常）时该项按「发布时由服务端校验」处理，不误报缺失；后端并发冲突 409 仍由发布接口返回并在弹层展示（错误码次级）。

### 34.5 05 验收 P1-1 修复：素材选择器 Tab 困守死锁

- **根因**：`getFocusableElements` 仅过滤 `hidden/disabled/aria-hidden` 属性，未判断真实布局与可聚焦性；`AssetPickerDialog.vue` 无条件渲染的隐藏 `<input type="file" style="display:none" data-testid="picker-upload-input">` 进入焦点列表，且对其调用 `focus()` 无效，导致 Tab 在同一元素打转、无法到达「确认选择」。
- **修复**：
  - `admin-web/src/utils/dialogFocus.ts`：`isElementFocusable(el, doc)` 增加真实可聚焦判定：排除 `disabled`/`aria-disabled`、`hidden`/`inert`、`aria-hidden` 自身及祖先、`tabindex<0`、`type=hidden`、自身/祖先 `display:none` 或 `visibility:hidden/collapse`、`getClientRects()` 为空或 `getBoundingClientRect()` 零尺寸；`focusNextFocusable`/`focusFirstFocusable` 在 `focus()` 后校验 `document.activeElement`，未生效则继续下一个候选，全部失败回退聚焦弹层容器；`vFocusTrap` 指令接入同一逻辑。
  - `admin-web/src/components/assets/AssetPickerDialog.vue`：隐藏 file input 增加 `aria-hidden="true"` 与 `tabindex="-1"`，上传按钮仍通过 `fileInputRef?.click()` 触发，保证不进 Tab 序列但上传可用。
  - `admin-web/src/utils/__tests__/decorationUx.test.ts`：新增「素材选择器 Tab 困守」用例，注入元素集与可聚焦判定模拟隐藏 file input/disabled/tabindex=-1/aria-hidden 祖先/visibility:hidden/零尺寸元素，断言 Tab 依次遍历可见控件并到达「确认选择」、Shift+Tab 反向循环、focus() 未生效时跳过到下一个、全部失败回退容器、Esc 关闭，并断言选择器隐藏 input 属性与上传/确认控件存在。覆盖边界：Node 环境无真实布局引擎，采用纯函数注入模拟；真实浏览器布局由 05 复验。
- **验证**：`npm run typecheck` 通过；`npm run lint` 通过（0/0）；`npm test` **39 个测试文件 / 285 passed**（`decorationUx.test.ts` 7 项）；`npm run build --workspace=admin-web` 通过（296 modules，`index-MhZXjrNj.js` 1,346.65 kB）。

## 35. 第 4 批前端实现落点：PC 后台店铺装修 P2 八条整改（2026-12-31）

范围：按走查报告 8 条与负责人拍定口径整改 PC 后台店铺装修。基线 `origin/main = cd42c1832981040b1705c35e8289dfd925418a9e`（已含第 1/2/3 批合并）；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-4-ux`，分支 `fix/4-ux-p2`；**只改 admin-web 前端与文档，不改 Rust、接口契约、迁移与依赖**；未推送、未合并远端，不动 `local/develop`。

### 35.1 改动文件与职责

| 文件 | 变更 | 职责摘要 |
| --- | --- | --- |
| `admin-web/src/utils/decoration.ts` | 修改 | 新增纯函数：`buildPreviewUrl(pageId,{from,block})`（追加 `from=pages/editor`，编辑器入口带 0 基 `block`）、`previewBackTarget`、`resolvePreviewBadge`、`currentVersionLabel`（0/空→「尚未发布」，否则「当前线上 vN」）、`imagePickerConfig`（单图 single/1、双列 multiple/10）、`trimImagesForLayout`；`buildPublishChecks` 计数项文案「页面区块数量」→「微页面区块数量」；`DECO_ERROR_EXPLAIN` 四类文案统一「微页面」 |
| `admin-web/src/views/DecorationEditorView.vue` | 修改 | 术语/按钮：「页面结构」→「微页面结构」、「保存草稿」→「立即保存」（保留自动保存状态「草稿已自动保存 HH:mm:ss」）、「直接发布」→「发布…」、错误/提示/空态文案统一「微页面」；左栏结构项常驻拖拽手柄 + 「更多」菜单收纳上移/下移/下方插入/复制/删除（`block-more-*`/`block-more-menu-*`，原 `block-up/down/insert-after/remove-*` testid 保留在菜单项，点外/Esc 关闭）；右侧属性面板保留唯一一套操作并在删除前加分隔（`prop-ops-sep`）；单图模式计数 `x / 1`、选图走 `imagePickerConfig` 单选只回填 1 张、切单图收敛为首张，双列才多选 10 张；预览入口 `from=editor&block=selectedIndex` |
| `admin-web/src/views/DecorationPagesView.vue` | 修改 | 术语统一「微页面」；发布按钮文案统一「发布页面」；预览入口 `from=pages`；行内操作保留 编辑/预览/版本/发布页面，下线/删除收进行级「更多」菜单（`page-more-btn-*`/`page-more-menu-*`，原 `page-offline-btn`/`page-delete-btn` testid 保留）并保留二次确认弹层 `offline-modal`/`delete-page-modal`；发布弹层每次打开按当前券状态刷新本页引用券缓存，避免与编辑器校验结论不一致（弹层组件与检查项自第 3 批起已与编辑器同一套 `PublishPageDialog` + `buildPublishChecks`，无列表侧合并行） |
| `admin-web/src/views/DecorationPreviewView.vue` | 修改 | 返回按钮按 `from` 显示「返回列表」/「返回编辑」并跳 `/admin/decoration` 或 `/admin/decoration/edit`（编辑器来源带 `block`）；徽标未发布简化为「未发布」；线上版本未发布空态改为「该页面尚未发布」+「发布后，这里会显示小程序线上效果。当前草稿仅后台可见。」，错误码 `PAGE_NOT_PUBLISHED` 收进「技术详情」折叠，正文不再出现 `404 PAGE_NOT_PUBLISHED`/`DEC-E-01/E-02`；术语统一「微页面」；发布按钮「发布…」 |
| `admin-web/src/components/decoration/VersionsDialog.vue` | 修改 | 版本历史当前线上文案改用 `currentVersionLabel`：`current_version_no` 为 0/空显示「尚未发布」，有版本保持「当前线上 vN」；回滚确认文案同步映射；空快照摘要改「空白微页面」 |
| `admin-web/src/components/assets/AssetPickerDialog.vue` | 修改 | 单选模式不显示「多选 · 最多 N 张」、不显示卡片顺序角标与底部缩略图序号，副标题改「已选 x / 1 张；再次点击已选素材可取消」；多选模式保持顺序角标与回填顺序说明 |
| `admin-web/src/components/decoration/PublishPageDialog.vue` | 修改 | 错误提示「页面发布已中止」→「微页面发布已中止」；校验组件、逐条定位与 `canConfirmPublish` 逻辑不变 |
| `admin-web/src/views/DecorationNavView.vue`、`DecorationShopView.vue`、`DecorationThemeView.vue` | 修改 | 「保存草稿」→「立即保存」；「页面内容区」→「微页面内容区」；「重新发布页面」→「重新发布微页面」；导航图标按钮与店铺页脚 11px→12px |
| `admin-web/src/styles/decoration.css` | 修改 | 装修页面根节点局部覆盖 `--text-3: #6e6e73`，`.hint/.field-hint/.chip/.card-sub/.counter/.tag` 12px、`.card-title` 14px；全部 11px 操作/说明文字提到 12px，`#8e8e93` 全部调深为 `#6e6e73`；新增更多菜单/分隔线/行内菜单位置样式；装修内打开的素材选择器说明与操作文字局部 12px（素材中心页面不受影响） |
| `admin-web/src/utils/__tests__/decorationP2.test.ts` | 新增 | 14 项单测覆盖：术语与按钮文案、1 基展示与 0 基定位参数、列表与编辑器校验项一致与确认按钮状态、单图单选与双列多选、预览 `from` 与返回目标、未发布徽标/空态/技术详情、版本 v0 映射、更多菜单收纳后操作可达、样式字号与浅灰检查 |

### 35.2 八条口径逐条落点

1. **术语统一**：装修可见文案统一「微页面」；编辑器「立即保存」+保留自动保存状态、「发布…」；列表「发布页面」；导航「发布导航」。
2. **编号 1 基**：左栏 `{{ idx + 1 }}`、画布 `{{ idx + 1 }}`、预览 `第 {{ i + 1 }} 个`、右侧「第 N 个」与校验「第 N 个区块」保持 1 基；`buildLocateQuery`/深链 `block` 参数仍 0 基，定位行为未改。
3. **发布校验一致**：编辑器与列表均使用 `PublishPageDialog` + `buildPublishChecks`（券按张拆开 `coupon-{blockIndex}-{id}`、每条带 `blockIndex/field/couponTemplateId` 与「第 N 个区块」定位），列表页不再存在合并版「优惠券引用存在且启用」行；`canConfirmPublish` 同一输入两侧结论一致；列表打开弹层时刷新引用券缓存避免旧缓存偏差。
4. **单图模式**：面板计数 `x / 1`；选图打开 `single` 单选（无「多选 · 最多 10 张」、无顺序角标），确认只回填 1 张；切到双列才 `multiple/10` 并显示顺序角标；双列切单图收敛为首张。
5. **预览来源**：列表 `from=pages`、编辑器 `from=editor&block={selectedIndex}`；预览返回按钮按来源显示「返回列表」/「返回编辑」并跳对应路由，返回编辑时携带 `block` 恢复定位。
6. **预览未发布**：徽标简化为「未发布」；线上版本空态「该页面尚未发布」+「发布后，这里会显示小程序线上效果。当前草稿仅后台可见。」；`PAGE_NOT_PUBLISHED` 等错误码仅置于「技术详情」`<details>`，正文无 `404 PAGE_NOT_PUBLISHED` 与 `DEC-E-01/E-02`。
7. **版本历史**：`current_version_no` 为 0/空显示「尚未发布」，有版本显示「当前线上 vN」；仅前端映射，未改后端。
8. **操作密度**：左栏常驻拖拽手柄 + 「更多」菜单；右侧属性面板底部唯一一套操作且删除前分隔；列表行「更多」菜单收拢下线/删除并保留二次确认；装修模块 11px→12px、浅灰 `#8e8e93`→`#6e6e73`、12/13/14 字号节奏。

### 35.3 兼容性与 P1 成果保持

- 不改 Rust、接口契约、数据库迁移、依赖；不新增/修改 e2e 脚本。
- 第 3 批 P1 成果全部保留：`vFocusTrap` 焦点困守与 Esc、定位滚动与高亮（`locateBlock`/`is-located`）、拖拽排序与任意位置插入（`moveBlockTo`/`insertBlockAt`/下方插入）、发布校验逐条定位与按钮禁用、底导字数即时校验、黑话清理与技术详情折叠。
- 既有 `data-testid` 保留：`block-up/down/insert-after/remove-*` 移至更多菜单项内；`page-offline-btn`/`page-delete-btn` 移至行级更多菜单内；`preview-back-edit` 在编辑器来源保留，列表来源使用 `preview-back-list`。

### 35.4 验证结果

- `npm run typecheck`（admin-web）：通过（exit 0）。
- `npm run lint`：通过（exit 0，0 errors / 0 warnings）。
- `npx vitest run`（admin-web）：**23 个测试文件 / 166 passed / 0 failed**（含新增 `decorationP2.test.ts` 14 项；既有 `decorationUx.test.ts` 7 项、`decoration06.test.ts` 14 项等全部通过）。
- `npm run build --workspace=admin-web`：通过（296 modules，dist 生成成功；仅既有 chunk >500kB 提示）。

### 35.5 风险与未测项

- **未运行浏览器 e2e / 真机 / 微信开发者工具**：本轮只跑 typecheck、lint、vitest 与 admin-web 构建；下拉菜单真实点击、键盘可达性、菜单在表格/滚动列表中的视觉位置、字体与浅灰对比度需 05 走查复核。
- **既有 e2e 脚本需同步**：`e2e/decoration06-verify.mjs` 直接点击 `block-down-*`/`block-remove-*`/`page-offline-btn` 等，现这些操作位于「更多」菜单内，运行前需先点击 `block-more-*` / `page-more-btn-*`（本轮未改 e2e，未执行）。
- **预览页发布校验券信息**：预览页「发布校验」卡片仍使用预览 `props.coupons` 构造的券缓存（沿用第 2/3 批口径），缺失券按「服务端校验」处理，未在本批改动；列表与编辑器发布弹层已一致。
- **列表页发布弹层**：第 3 批合并后本批只补券缓存刷新与回归测试，未改弹层结构；「共 10 项」随页面区块内容动态生成，测试以多券区块断言逐张拆分与定位。
- **切换单图为破坏性收敛**：双列多图切单图时只保留首张（有字段 touched 标记，可撤销依赖浏览器/页面回退前状态，未提供二次确认）；如 05 认为需二次确认再另行评估。
- **字号与颜色范围**：仅装修页面根节点内局部覆盖，素材中心、商品等其它模块样式不变；手机壳内 9/9.5px 为小程序仿真字号保留。

### 35.6 05 复验 P2 × 4 整改（D1–D4，2026-12-31）

05 复核（QUALITY §33）结论：八条中 6 条完全通过、2 条部分通过，无 P0/P1，需修 4 项，均落在本批新增的「更多」菜单与预览空态。保留 05 的 `QUALITY.md` 与 `e2e/decoration06-verify.mjs` 改动不动。

| 编号 | 问题 | 修复落点 |
| --- | --- | --- |
| D1 | 菜单项焦点按 Esc 落 body；上移/复制后丢焦点 | `admin-web/src/utils/dialogFocus.ts` 新增 `restoreFocusTo(preferred, fallbackRoot, doc)`：优先聚焦目标，目标不可用（断开/禁用/不可聚焦）时回退容器内首个可聚焦元素；`DecorationEditorView.vue` 为「更多」按钮与菜单登记元素引用（`setBlockMoreRef`/`setBlockMenuRef`、`blockMoreButtonNear`），`toggleBlockMenu`/`closeBlockMenu`/`onBlockMenuDocumentClick`/`onDocumentKeydown` 在 Esc、点外部（焦点在菜单内或空白处）、执行动作后调用 `focusBlockMenuReturn` 归还焦点，上移/下移/复制按动作后新索引定位（`idx-1`/`idx+1`），目标已变时回退就近「更多」按钮或「添加区块」/列表容器；`DecorationPagesView.vue` 同样以 `setPageMoreRef`/`setPageMenuRef`、`pageMoreButtonNear`、`focusPageMenuReturn` 处理行内「更多」菜单 |
| D2 | 菜单项触发弹层 Esc 后焦点未归还 | `vFocusTrap` 绑定值扩展为 `(() => void) \| { onClose?, returnFocus? }`（兼容既有函数写法），卸载时优先解析 `returnFocus()`，为 null 再退回打开前焦点元素，仍失败则回退页面主内容区首个可聚焦元素并在下一微任务重试一次；编辑器 `block-lib-modal` 绑定 `returnFocus: blockLibReturnFocus`（菜单「下方插入」来源，回「更多」或添加按钮）、`delete-block-modal` 绑定 `returnFocus: deleteBlockReturnFocus`（菜单来源回原「更多」按钮，删除后回就近可聚焦元素）；列表 `offline-modal`/`delete-page-modal` 绑定 `returnFocus: offlineReturnFocus`/`deleteReturnFocus`；属性面板等非菜单入口保持原有归还逻辑 |
| D3 | 20 区块长列表底部「更多」菜单落在可视区外 | 左栏菜单本身内联展开在滚动列表项内（`.dec-struct-item .dec-more-menu { position: static }`）不被 `overflow-y:auto` 裁剪；菜单展开后 `nextTick` 调用 `scrollBlockMenuIntoView`/`scrollPageMenuIntoView` 执行 `scrollIntoView({ block: 'nearest', inline: 'nearest' })` 自动滚入可视区 |
| D4 | 预览线上空态含裸「页面」且已下线复用未发布文案 | `DecorationPreviewView.vue` 新增 `onlineEmptyTitle`/`onlineEmptyDesc`：`detail.status === 'offline'` 显示「该微页面已下线」+ 下线说明，其余未发布显示「该微页面尚未发布」+「发布后，这里会显示小程序线上效果。当前草稿仅后台可见。」；标题/说明挂 `data-testid="online-empty-title"`/`online-empty-desc`，预览页可见文本不再出现裸「页面」 |

验证（整改后重跑）：`npm run typecheck`（admin-web）exit 0；`npm run lint` exit 0（0 errors / 0 warnings）；`npm test`（根目录全量 vitest）**40 个测试文件 / 303 passed / 0 failed**（其中 `decorationP2.test.ts` 18 项，含 `restoreFocusTo` 纯函数用例与 D1–D4 源码/样式断言；`decorationUx.test.ts` 7 项、`decoration06.test.ts` 14 项全过）；`npm run build --workspace=admin-web` 通过（296 modules，`index-DdgFiO9A.js` 1,355.54 kB）。

未测项：D1–D3 的真实浏览器焦点路径与菜单滚动定位未在本机跑 e2e（需 05 定向复验）；`e2e/decoration06-verify.mjs` 由 05 维护，本轮未改未跑；`restoreFocusTo` 纯函数用例使用注入文档模拟，真实布局与 `getClientRects` 行为以浏览器为准。

## 36. PC 后台体验整改第一批：P0 四条 + 全局弹层键盘 + 伴随项（2027-01-01，分支 `fix/ux-p0-clean`，基线 `origin/main` `35e1207`）

仅改 `admin-web`，未改 Rust、接口契约、迁移、依赖、`miniprogram`、`QUALITY.md`。按走查报告（`wt/audit-20270101/report.html`）编号落点：

| 编号 | 落点 |
| --- | --- |
| G-01 / A-02 / I-01 | `utils/navigation.ts` 为 5 个内部验收页签（库存·异常与边界态、营销·边界说明、分销·异常与冲突处理、数据·数据范围、数据·批次与对账）加 `internal: true`，`visibleTabsForModule`/`visibleModules` 默认排除（`includeInternal` 默认 false），新增 `internalNavTabs`/`isInternalPath`；新建 `stores/internalAccess.ts`（默认关闭、不持久化、仅超级管理员可开，退出/降级自动复位）；`App.vue` 侧边栏仅超级管理员渲染「内部验收」开关（`data-testid="internal-access-toggle"`）与独立分组，非超管访问内部路径重定向 `/admin/403` 且 `activeView` 兜底为 `ForbiddenView`；`AnalyticsScopesView` 的「验证行级范围拒绝（400）」、权限边界卡与「验证接口 403」、`StockInEditView`/`StockOutEditView`/`StocktakeEntryView` 的「再次提交（幂等验证）」、`AssetCenterView` 的「单选/多选选择器」测试入口均加 `internalToolsOn`（超管且显式开启）门控，代码保留不删；新建入库/出库单面包屑改为「新建入库单 / 新建出库单」，编辑/详情分别显示「编辑入库单 / 入库单详情」「编辑出库单 / 出库单详情」。 |
| G-02 | `main.ts` 全局注册 `v-focus-trap`（复用装修 `utils/dialogFocus.ts`，不改装修已验收行为）；`dialogFocus.ts` 增加活动弹层栈，嵌套时仅最上层响应 Esc/Tab，挂载时补 `role="dialog"` 与 `aria-modal`；全部非装修弹层（`components/*`、`components/order|tag|user|settings|assets|marketing|analytics/*` 及 `views/*` 共 30+ 弹层/抽屉）补 `v-focus-trap`（带保存中/加载中守卫）与 `role="dialog"`/`aria-modal`/`aria-labelledby` 或 `aria-label`；营销系列原先缺少 dialog 语义的弹层已补齐。装修侧 20 弹层与素材选择器未改模板绑定。 |
| U-01 | `UserListView.vue` 新增 `clearSelection()`，在筛选/搜索字段变化 `watch`、查询、重置与翻页时清空已选并关闭批量弹层，计数与批量按钮禁用态随 `selectedUserIds` 同步；相关 `user:write` 权限码文案改为商户语言。 |
| P-01 | `ProductEditView.vue` 移除 `TECH §3.4.2/§3.4.7`、`BR-PRD-04`、`BR-SKU-06/07`、`Q-03/Q-08`、`08 initial-stock`、`initial:{product_id}` 幂等键、模块序号与接口名，改为商户语言。 |
| G-03 / P-01 等文案清理 | 覆盖：`ProductEditView`、`ProductListView`、`CategoryView`、`UserTagListView`、`TagFormModal`/`TagMergeModal`/`TagAssignModal`/`TagMembersDrawer`/`TagDeleteModal`、`MarketingLevelsView`/`MarketingCouponsView`/`MarketingAdsView`/`MarketingCommunityListView`/`MarketingExchangesView`/`MarketingExchangeGoodsView`/`MarketingPointsRuleView`、`DistributionRulesView`/`DistributionDetailView`/`DistributionCommissionsView`/`DistributionDistributorsView`/`DistributionWithdrawalsView`、`StockInEditView`/`StockOutEditView`/`StockInListView`/`StockOutListView`/`StocktakeListView`/`StocktakeEntryView`/`InventoryBalanceView`/`InventoryLedgerView`（删除「幂等键」列）、`SettingsLogView`、`SettingsRoleView`、`PlatformSettingsView` 及 `PlatformGroupEditModal`/`PlatformDeleteModal`、`SettingsAccountView`/`SettingsSelfResetView`、`OrderListView`/`OrderDetailView`/`AfterSaleListView`/`AfterSaleDetailView` 与订单 5 个弹层、`AnalyticsOverviewView`/`AnalyticsGoodsView`/`AnalyticsUsersView`/`AnalyticsDistributorsView`/`AnalyticsExportsView`/`FreshnessBanners`/`ExportCreateModal`、`UserDetailView`、`AssetCenterView`/`AssetUploadPanel`/`AssetPickerDialog`/`AssetPreviewModal`/`AssetReferencesDrawer`、`OverviewView`、`LoginView`、`ForbiddenView`、`App.vue`、`utils/pageRules.ts`（使用说明全量改商户口径）、`utils/settings.ts`（日志字段中文映射与 ISO 时间格式化）。错误码/权限码/幂等键从正文移除，`StockIn/OutEditView`、`PlatformSettingsView`、`SettingsLogView`、`ForbiddenView` 将原始码/键/ID 收进仅超级管理员可见的 `<details>`「技术详情」折叠区；「超管」统一为「超级管理员」。 |
| M-01 | 积分单位统一为「积分」/「元」：`MarketingPointsRuleView`、`UserDetailView`、`UserEnableDialog`、`MarketingExchangesView` 等「分」改「积分」；金额沿用 `¥`。 |
| I-02 | `InventoryBalanceView` 低库存文案改为「低库存标准：可用库存 ≤ 10」；分类下拉二级选项改为「└ 分类名」去除重复根节点。 |
| S-02 | `utils/settings.ts` 扩充 `ACTION_LABELS`（含 `decoration/theme.save`、`page.create`、`inventory.release` 等）并为未知动作码按业务前缀回落中文；`SettingsLogView` 列表只显示中文模块/动作/对象，原始动作码、对象类型、错误码、请求 ID、UA 收进超管「技术详情」；差异字段名映射中文（`logFieldLabel`），ISO 时间前端格式化。 |
| S-03（部分） | `PlatformSettingsView` 平台参数页面移除权限码、环境变量键名与库内/来源原始代码；字段键名、组标识、版本、来源原始码收进超管「技术详情」；「删除库内值」改为「移除库内配置」；`PlatformGroupEditModal`/`PlatformDeleteModal` 同步商户语言；未做按 02 业务分组的完整重命名与结构重排（留第二批）。 |
| G-09（部分） | `OverviewView`「刷新品牌」改「同步品牌信息」并清理规划口吻文案；导航「概览」更名因涉及已验收 `navigation.test.ts` 断言与路由文案，未在本批改名（留第二批）。 |

验证（本机工作树 `C:\My_Project_Leo\TraeStage3\wt\ux-p0`）：`npm run typecheck --workspace=admin-web` exit 0；`npm run lint` exit 0（0 errors / 0 warnings）；`npm test`（根目录全量，含 admin-web 与 miniprogram）40 个测试文件：39 通过 / 1 失败，303 用例：302 passed / 1 failed；唯一失败为 `admin-web/src/utils/__tests__/platform.test.ts`「证书解析序列号…」时间相关夹具（当前系统日期 2027-01-01，固定证书夹具已过期），已在基线主仓库同文件复现为既有失败，与本次改动无关，未修改该测试；`npm run build --workspace=admin-web` exit 0（297 modules，`index-BGpAXI83.js` 1,357.83 kB）。

未做项 / 留第二批：G-09 导航「概览」更名；S-03 平台参数按 02 业务分组完整重命名与折叠结构；部分页面次要文案（如 `MarketingCouponGrantsView` 渠道英文括注、`SettingsAccountView` 其余提示、`AssetPickerDialog` 角色提示）仍有个别研发口吻；内部验收页（已隐藏）正文未逐条改写；未跑浏览器 e2e 与 05 独立验收（弹层键盘焦点与内部验收入口需 05 在浏览器复验）。

## 37. 05 复验整改 4 项（P2-01 / P2-02 / P2-03 / 测试夹具时间漂移，2027-01-02）

在 §36 基础上追加，仅改 `admin-web` 前端与其测试、文档，未改业务代码、`QUALITY.md`、Rust/依赖，未推送未合并。

| 编号 | 落点 |
| --- | --- |
| P2-01 | `MarketingLevelsView.vue` 会员数合计卡片提示由「来自服务端各等级 member_count」改为「按各等级会员数汇总」，原始字段名 `member_count` 仅保留在仅超级管理员可见的 `<details>`「技术详情」折叠区；同卡片「折扣率为万分比（9000 = 9 折）」改为「折扣率如 90 表示 9 折」。 |
| P2-02 | `StockInEditView.vue`（`in-action-error`）、`StockOutEditView.vue`（`out-action-error`）、`StocktakeEntryView.vue`（`stocktake-action-error`）错误横幅正文只展示商户可读提示，服务端错误码移入仅超级管理员可见的「技术详情」折叠区；`StocktakeEntryView.vue` 明细区底部残留的 `SNAPSHOT_STALE` 原文改为「快照差异未处理时无法直接提交，请先重算差异」。 |
| P2-03 | `App.vue` 路由守卫与 `activeView` 将 `/admin/decoration/states` 纳入内部验收口径：仅 `session.isSuperAdmin && internalAccessState.enabled`（侧边栏显式开启「内部验收」）且 `isDecorationQaStatesEnabled(route.query)` 为真时才渲染 `DecorationStatesView`；普通账号直访重定向 `/admin/403`（「该页面为内部验收工具，仅超级管理员可见。」），超级管理员未开启开关时提示「内部验收工具默认隐藏，请在侧边栏开启「内部验收」后进入。」；`DecorationStatesView.vue` 的 5 个探测按钮与探测结果区加 `internalToolsVisible()` 门控（未开启时显示一行提示，代码保留不删）；`isDecorationQaStatesEnabled` 纯函数与既有装修测试不变。 |
| 测试夹具时间漂移 | `admin-web/src/utils/__tests__/platformFixtures.ts` 的 4 个证书夹具改为以模块加载时 `Date.now()` 为基准动态生成有效期：`CERT_VALID_60D`（+60 天）、`CERT_WARN_30D_18D`（+18 天）、`CERT_WARN_7D_5D`（+5 天）、`CERT_EXPIRED`（−5 天），notBefore 统一为 −1 天（过期证书为 −60 天）；实现为仅替换 X.509 DER 中固定 13 字节的 UTCTime，序列号（如 `5B90D2E7A1C47F38`）、RSA 位数、公钥与签名等字节不变，`platform.test.ts` 断言与覆盖未降级，未改业务代码。 |

验证（本机工作树 `wt/ux-p0`）：`npm run typecheck --workspace=admin-web` exit 0；`npm run lint` exit 0（0 errors / 0 warnings）；根目录全量 `npm test`（admin-web + miniprogram）**40 个测试文件 / 303 用例全部通过（303 passed / 0 failed）**；`npm run build --workspace=admin-web` exit 0（297 modules，`index-C0g-Owrh.js` 1,359.03 kB）。

未测项：P2-03 的浏览器直访/开关路径与库存错误横幅真实渲染未在本机跑 e2e，待 05 定向复验；未推送、未合并、未动 `local/develop`、未改 `QUALITY.md`。

补充（P2-04 残留，2027-01-02）：`admin-web/src/components/NewStocktakeDialog.vue` 移除对所有账号展示的「服务端错误码：{{ errorCode }}」行，正文仅保留 `InventoryModal` 的商户可读错误提示，错误码收进仅超级管理员可见的 `<details>`「技术详情」折叠区；仅改该组件，未动其它文件。后续批次 P3（本批不动，已登记）：① 装修「发布页面」弹层 Esc 关闭后焦点落在 `main` 而非触发按钮；② 超级管理员新开会话直访内部页时 403 文案误用普通账号措辞。

## 38. PC 后台体验整改第二批（P1 纯前端项，2027-01-02）

依据 `wt/audit-20270101/report.html` 与 `decisions.md`（全部取 B 侧口径），在基线 `origin/main = 686012d7f639bd30e185093f5bc47d6031e5713b` 上新建工作树 `wt/ux-p1`、分支 `fix/ux-p1-batch2`；仅改 `admin-web` 前端与文档，未改 Rust、接口契约、迁移、依赖、`miniprogram`、`QUALITY.md`，未推送未合并。

| 报告编号 | 落点 |
| --- | --- |
| G-04 | `main.css` 新增 `.sticky-right` / `.sticky-right-edge`；商品列表 `ProductListView.vue` 表格 `min-width` 1216→1140、压缩列宽并拆出「SKU 数」「库存」列，操作列吸附右侧；优惠券列表 `MarketingCouponsView.vue` 1180→1080 并吸附操作列；订单、售后、兑换商品、兑换记录、操作日志操作/详情列同样吸附；`inventory.css` `.inv-table-wrap` 由 `overflow:hidden` 改 `overflow-x:auto`（库存流水/盘点/入库/出库原列宽已可容纳 1440 容器）。 |
| G-05 | `main.css` 文字变量 `--text-2` #6e6e73→#5f5f66、`--text-3` #8e8e93→#6e6e73（白底/浅灰底对比度 ≥4.5:1）；非装修样式与 Vue 内联 `11px`→`12px`、`9–10.5px`→`11px`（含徽标、表头、辅助说明）；`.thumb` / `.upload-fill` 占位文字加深；`decoration.css` 与装修页面未改。 |
| G-06 | 商品列表新增「紧凑模式」切换（隐藏次行、缩小缩略图与行高）；角色权限页 `.perm-scroll` 改 `max-height: calc(100vh - 300px); overflow-y:auto`；经营总览新增页内锚点按钮（核心指标/库存周转/趋势与环比/明细对比，避免改写 hash 路由），「销售与订单明细对比」「指标口径说明」改为 `<details>` 折叠；平台参数底部「配置来源与操作日志说明」折叠，默认聚焦首屏。 |
| G-07 | 新增 `components/DateTime24Input.vue`（文本输入，固定展示 `YYYY-MM-DD HH:mm` 24 小时制，兼容 `T`/空格分隔，保留原 `data-testid`），替换商品定时/批量定时、弹窗广告起止、优惠券起止共 4 处原生 `datetime-local`；`main.css` 日期输入 `min-width:140px`、`inventory.css` 日期区间输入 `min-width:136px` 防占位截断；订单/售后筛选新增「今天/近 7 天/近 30 天」快捷区间（北京时间）；`DateRangeFilter.vue`「时区 Asia/Shanghai」改「北京时间（UTC+8）」，定时/广告/券弹层统一标注「北京时间，24 小时制」并给格式提示；基线中已无「UTC ISO」提示。 |
| G-08 | `InventoryTableState.vue` 新增 `emptyDesc` 属性与 `empty-action` 插槽，区分「筛选无结果（清除筛选）」与「暂无数据（原因+下一步）」；补齐订单、售后、优惠券发放记录、弹窗广告、兑换商品、兑换记录、社区内容、佣金流水、结算批次、提现申请、库存流水、盘点/入库/出库单的空态说明；分类页与经营总览移除错误码后缀；空态不出现内部错误码。 |
| P-02 | 商品列表价格副标题「单价格」改「统一价/规格价」；「SKU / 库存」拆为「SKU 数（个）」与「库存（件，千分位）」两列；缩略图占位「1:1」改「暂无图片」；定时状态列不再被裁切。 |
| P-03 | `CategoryView.vue` 摘要移除「二级缩进 24px」、提示移除「按 ID 兜底」、表头「分类名称 / 分类图」、行内移除 ID、「占位图」改「待补分类图」、占位符「1:1」改「无图」、弹层移除「未删除」、选图 toast 不再暴露 `asset_id`、保存/删除错误仅展示可读提示。 |
| P-04 | 基线已由上一批处理：素材中心测试入口由 `internalToolsVisible()` 门控默认隐藏、分组删除/上传队列文案已改业务语言；本批复核未回退。`stores/assetUpload.ts` 中 429/503 字符串因现有 `assetUpload.test.ts` 断言 `ossConfigError` 含 `503` 保留。 |
| O-01 | 订单列表工具栏仅保留「手机号脱敏展示」与权限置灰提示，「全场包邮」移入 `pageRules.ts` 订单规则弹层；发货/取消按钮在缺少 `order:ship`/`order:refund` 时置灰并提示「无操作权限」。 |
| O-02 | 订单详情时间线副标题「订单日志只追加」改「记录关键操作」；地址说明改「收货地址以下单时填写为准；订单发货后不能再修改。」；内部备注提示改「仅后台可见，不通知买家；最多 200 字。」；售后空态补充 7 天申请/48 小时响应说明并新增快捷日期。 |
| O-03 | 订单/售后可点击 KPI 卡片新增 hover 边框、阴影与箭头（`order.css`）；列表默认近 30 天属 G-12 口径，本批未改默认筛选，留待后续。 |
| I-03 | 盘点列表提示收短为「提交即生效，无需审核」，「无需审核/不冻结交易」并入 `pageRules.ts` 盘点规则弹层；库存流水「幂等键」列基线已移除；库存各列表补空态说明。 |
| M-05 | `utils/marketing.ts` 新增 `operatorLabel`，发放记录操作人 `system` 显示「系统」；用户列仅显示昵称 + 用户编号，移除 `（#user_id）`；社区/兑换空态补原因与下一步。 |
| D-02 | 分销员详情绑定日志操作人 `system` 显示「系统」并移除原始动作码；解绑关系/停用分销员改为红色危险操作分组（分隔线隔离，保留二次确认与既有 `data-testid` 直点）；公式与「直属上级」基线已改文字；结算空态改北京时间表述。未折叠进「更多」菜单以避免破坏既有 e2e 直接点击。 |
| D-03 | 可点击分销统计卡片新增 hover 与箭头（`distribution.css`）；分段切换基线已是胶囊页签；佣金流水/结算批次/提现空态补业务说明。 |
| A-03 | 导出中心错误提示基线已改业务语言；工具栏提示「仅显示当前账号创建的任务，他人任务不可见」改「仅展示本账号创建的导出任务」。 |
| S-04 | 账号角色下拉仅显示中文角色名，英文角色标识移到下方辅助说明；初始密码/重置密码提示与创建 toast 改为用户视角（仅本次显示、线下告知、首次登录修改）。 |
| G-10 | 顶栏面包屑改为单级（仅当前页名，移除父模块与分隔符，保留 `crumb-current` 以兼容既有导航 e2e）；`RulePopover.vue` 移除底部「悬停、焦点或点击查看…」交互提示。 |
| G-13 | 登录页安全说明改为用户视角（连续输错 5 次锁定 15 分钟 / 停用账号联系超级管理员 / 登录记录写入操作日志）；修改密码弹层提示改「新密码不能与当前密码或最近 3 次相同；修改成功后其他设备需重新登录」；安全说明样式已随 G-05 提升至 12px 并加深颜色。 |

跳过 / 未纳入本批（逐条）：
- 需产品口径或后端配合、且不在本批明确列表：G-12（含 O-03 默认近 30 天）、S-01、S-02、S-03、M-01~M-04、D-01、A-01、A-02、I-02、P-01 等，未改。
- G-03 残留：`utils/marketing.ts`、`utils/order.ts` 等错误映射原含错误码字符串；已按 05 复验阻断在 §39 修复（单测断言同步更新，仍 303 全过）。
- P-04 上传队列 429/503 文案受既有单测断言约束保留（见上）。
- D-02「更多」折叠菜单未做，改为危险操作红色分组，原因见上。
- U-02、I-01 等不在本批明确列表，基线已由上一批覆盖或保持原状。

验证（本机工作树 `wt/ux-p1`）：`npm run typecheck` exit 0（admin-web + miniprogram）；`npm run lint` exit 0（0 errors / 0 warnings）；根目录全量 `npm test` **40 个测试文件 / 303 用例全部通过（303 passed / 0 failed）**；`npm run build --workspace=admin-web` exit 0（299 modules，`index-w6eCOXFx.css` 135.85 kB，`index-BylwWb3W.js` 1,364.13 kB）。本地为跑测试从 `wt/ux-p0` 复制 `node_modules`（已 gitignore，未提交）。

未测项：未启动后端与浏览器/真机，1440 宽表格吸附、24 小时输入交互、折叠与空态的真实渲染待 05 独立复验；未推送、未合并、未动 `local/develop`、未改 `QUALITY.md`。

## 39. G-03 复验阻断修复：商户可见正文去除状态码/错误码/权限码/幂等键（2027-01-02）

针对 05 复验 5 处实证与同类回退前缀，新增 `admin-web/src/utils/merchantError.ts`（`sanitizeMerchantMessage` / `permissionLabel`），统一清洗 HTTP 4xx/5xx、英文错误码、权限码、字段名与幂等键；原始 `status` / `code` 仍保留在对象上供逻辑判断与超管技术详情使用。

- `utils/marketing.ts`：`ERROR_TEXT` 全部改为商户可读文案（如 `LEVEL_THRESHOLD_DUPLICATE` →「该阈值已被占用，请换一个数值。」）；新增 `DB_UNAVAILABLE` →「数据库暂时不可用，请稍后重试。」；`marketingErrorMessage` 去掉 `HTTP {status} · {code}：` 回退前缀与 `（字段 xxx）` 后缀，403 统一无权限提示，其余经 `sanitizeMerchantMessage` 清洗。
- `utils/order.ts`：`formatOrderActionError` 403 按权限映射为「当前角色没有发货/退款取消/售后处理权限，请联系管理员。」（不再输出 `403 FORBIDDEN` 与 `order:xxx`）；409 改为「订单状态已变化：…，请刷新后重试。」；弱网保留「结果未知/最新订单状态」指引且不含 `NETWORK_ERROR`；售后时间线退款节点移除「幂等键 idem-…」，待退款显示「退款处理中」，失败原因经清洗。
- `utils/distribution.ts`：`FORBIDDEN` 映射去码；`distributionErrorMessage` 去掉 `[HTTP xxx CODE] ` 标签与未知 code 拼接，409/403/网络异常均输出可读文案。
- `utils/productBatch.ts`：`batchFailureReason` 不再拼接 `（CODE）`；`formatBatchRequestError` 403 输出「当前角色没有商品编辑/上下架/商品定时权限，请联系管理员。」，通用错误不再拼接错误码。
- `utils/tag.ts`：`formatTagError` 403 去 `403 FORBIDDEN` 与 `tag:read/manage/assign` 权限码，其他错误仅保留清洗后的业务消息。
- `utils/selfReset.ts`：403 文案改「仅超级管理员可使用自助重置，当前账号没有该权限」。
- `stores/assetUpload.ts`：移除排队文案「（429）」、`OSS_NOT_CONFIGURED` 的「503 OSS_NOT_CONFIGURED」、直传失败「（HTTP x）」；任务错误消息经清洗。`api/client.ts`、`api/analytics.ts`、`stores/session.ts` 兜底文案改「请求失败，请稍后重试」「下载失败，请稍后重试」。
- `components/analytics/AsyncState.vue`：错误态标题固定「数据加载失败」，移除 `请求失败（HTTP xxx）` 与 `错误码：...` 展示；`views/AnalyticsGoodsView.vue` 刷新错误去掉错误码后缀；`views/MarketingCommunityDetailView.vue` 去掉「（404）」。
- 装修视图（Consents/Editor/Nav/Pages/Preview/Shop/Terms/Theme、`PublishPageDialog`、`VersionsDialog`）移除商户可见的「错误码：...」展示行；`DecorationPreviewView` 的线上错误码保留在仅超管可见的「技术详情」折叠区；库存/盘点单据页既有超管「技术详情」折叠区保留不变。
- 单测同步更新（未删除断言、未放宽覆盖，并新增不含码/状态的负向断言）：`marketing.test.ts`、`order.test.ts`、`distribution.test.ts`、`productBatch.test.ts`、`tag.test.ts`、`selfReset.test.ts`、`stores/__tests__/assetUpload.test.ts`。
- 验证：`npm run typecheck` exit 0（admin-web + miniprogram）；`npm run lint` exit 0（0 errors / 0 warnings）；根目录全量 `npm test` **40 文件 / 303 用例全过**；`npm run build --workspace=admin-web` exit 0（`index-zlZq4oDB.css` 135.89 kB，`index-BsJ0YqLU.js` 1,361.44 kB）。
- 已知遗留（不在本次可改范围）：`e2e/marketing10-verify.mjs:199` 与 `e2e/product-batch-verify.mjs:346` 仍断言界面包含 `LEVEL_THRESHOLD_DUPLICATE` / `SCHEDULE_ACTION_NOT_ALLOWED`，需由 QA 在 e2e 侧按新文案更新；未推送未合并，未动 `QUALITY.md` 与 `local/develop`。


## 40. 商户文案规范（G-03 落地）

适用于 `admin-web` 商户可见正文、按钮、表头、提示、空态、弹层、Toast 与确认文案；仅改展示层与文案，不改接口契约、鉴权模型与数据结构。

- 硬规则一：不出现模块序号与内部编号（如 02/04/05/08/09、TECH §、BR-、ANL-E-、DEC-E-、T-10 等）。
- 硬规则二：不出现权限码（如 `order:refund`）、HTTP 状态码、英文错误码（如 `409 RATE_SUM_EXCEEDS`）、幂等键、表名与字段名。
- 硬规则三：错误提示用中文业务语，说明「发生了什么、会怎样、该怎么做」；原始码与字段名只进入折叠的「技术详情 / 高级信息」，且该折叠区统一按 `session.isSuperAdmin` 门控。
- 错误消息清洗统一沿用 `admin-web/src/utils/merchantError.ts` 的 `sanitizeMerchantMessage`；原始 `status` / `code` 仅保留在对象上供内部判断与超管技术详情使用。
- 内部验收页签、探测按钮与幂等验证按钮仅超级管理员可见，且默认隐藏，需在侧边栏显式开启「内部验收」后才显示；不删除代码。
- 不承诺未实现能力；不出现「本页不伪造数据」「另立需求」「XX 不承接」等研发过程口吻说明。
- 全站禁止 emoji；徽标与状态统一中文业务词。
- 范围说明：券发放本期已支持按标签圈选；按标签/等级圈选用户人群（人群包）列为二期，不在本批实现；本批用户选择器复用现有用户列表接口（分页 + 关键词搜索），并保留直接填写用户编号的入口。

## 41. 术语与格式约定（G-11 落地）

- 角色：统一称「超级管理员」，不使用「超管」「系统超管」。
- 金额：统一「¥」+ 千分位 + 两位小数并右对齐（如 `¥1,234.50`）；输入框单位用「元」；接口金额以分存储，由前端统一格式化。
- 积分：统一「积分」；积分返还比例单位统一「积分/元」，范围 0–10、步进 0.1，删除百分比表述。
- 时间：统一北京时间 24 小时制 `YYYY-MM-DD HH:mm:ss`，日期筛选使用 `YYYY-MM-DD`；接口返回的 ISO 时间由前端 `formatFullTime` / `formatBeijingDateTime` 统一格式化，正文不直接展示 ISO 字符串。
- 口径：当前页统计必须明确标注「本页 / 当前页」，不冒充全量；口径说明收进「口径说明」弹层或折叠区。

## 42. 按标签发券接口契约与数据设计（2027-01-02，仅设计，分支 `feat/coupon-tag-grant`）

权威范围（负责人已批准）：优惠券从「手填用户 ID 定向发放」扩展到「按用户标签圈人发放」，只做立即发放；按发放时点的标签成员快照；单批上限 5 万人、每人 1 张、按「券模板 + 用户」唯一；超预算整批拦截、不部分发放；按批次记录进度、失败可重试且幂等；后台入口与现有定向发放合并，小程序只复用现有「我的券」。范围外：定时发放与调度补偿、实时匹配、按标签圈其他营销场景、券模板改造、短信/推送/订阅消息。本节只落设计与 DDL 草案，**不写业务实现代码、不落 migration 文件**；基线为本机 `main` `d67ff621d0b053353925efcd606fbb6a0a63ad78`。

### 42.1 三条前置假设核实结论（本机基线 `d67ff62` 源码与迁移核对）

| 假设 | 核实结论 | 证据位置 |
| --- | --- | --- |
| 1. 现有券结构、预算口径、定向发放接口与权限 | **成立**。模板表 `coupon_template` 预算口径为 `total_qty - issued_qty`（无独立预算列），`CHECK (issued_qty >= 0 AND issued_qty <= total_qty)`；每人限领 `per_user_limit`（1–100，默认 1）由 `coupon_claim_counter` 主键 `(template_id, user_id)` + 条件更新 `claimed_qty < per_user_limit` 保证。券实例 `coupon_instance` **没有** `(template_id, user_id)` 唯一约束，只有 `uk_coupon_use (used_order_no)` 部分唯一索引；发放记录 `coupon_grant` 的 `channel` CHECK 仅 `claim/grant/exchange`，无 `remark/tag_id/batch_id` 列。现有定向发放 `POST /admin/marketing/coupons/{id}/grant` 权限码 `marketing:coupon`，`target` 仅 `users`（≤10000 去重正整数且全部存在）/`all`（`status=1` 启用用户中未达限领者），单事务整批原子、失败整体回滚；发放记录列表 `GET /admin/marketing/coupon-grants` 权限 `marketing:read`。无批次、进度、重试、导出能力。 | `migrations/20261225200000_create_marketing_module.up.sql` L76–155；`20261225210000_relax_coupon_instance_expired_used_check.up.sql`；`crates/domain/src/marketing.rs` L884–890、L973–1031；`crates/infra/src/marketing/coupon.rs` L484–796、L1089–1111；`crates/api/src/routes.rs` L598–619 |
| 2. 标签成员查询能力、规模上限、是否含停用用户 | **成立但需新增专用快照查询**。`user_tag_member` 主键 `(user_id, tag_id)`，索引 `idx_tag_member_tag (tag_id, matched_at DESC, user_id)` 可按 `tag_id` 过滤；现有后台成员列表 `GET /admin/tags/{id}/members`（`tag:read`，`page_size` 上限 100）`INNER JOIN "user"` 且**不按用户状态过滤，包含禁用用户**（`user_status` 仅回显，`status=0` 为禁用、`1` 为启用）；只校验 `deleted_at IS NULL`，不校验标签 `enabled`。标签成员数无硬上限（`member_count INT`，仅全局标签 100、单用户 20 标签限制；禁用用户允许打标）。因此 5 万级圈人需要新增按 `tag_id` 全量取 `user_id` 的快照 SQL（排除 `user.status <> 1`、用户不存在、已持有该模板券者），不能复用后台成员分页接口。 | `migrations/20261228120000_create_user_tag_module.up.sql` L45–60；`crates/infra/src/tag/mod.rs` L1728–1844；`20261225120000_create_user_module.up.sql` L26–47 |
| 3. 权限码能否复用 | **可复用，无需新增权限码**。`PERMISSION_CATALOG` 中券相关仅 `marketing:read`（查看营销）、`marketing:coupon`（优惠券管理），另有 `tag:read/manage/assign`；现有发券写接口用 `marketing:coupon`、券/发放记录读接口用 `marketing:read`（券模板只读另兼容 `decoration:edit`，但发券写不兼容）。本设计沿用：**写（创建/执行/重试）→ `marketing:coupon`；读（预览/批次进度与列表/明细/导出）→ `marketing:read`**；标签下拉复用现有 `GET /admin/tags`（`tag:read`）。不新增权限码、不改 `permission` 种子与 `PERMISSION_CATALOG`。 | `crates/domain/src/settings.rs` L89–110、L377–417；`crates/domain/src/marketing.rs` L14–52；`crates/infra/src/marketing/mod.rs` L210–239 |

### 42.2 数据设计

#### 42.2.1 总体模型与取舍

- **复用现有券实例与发放记录**：实际发券仍写 `coupon_instance`（`status='unused'`、有效期按模板 `resolve_instance_validity(now)` 计算）与 `coupon_grant`（`channel='grant'`、`operator`=创建批次管理员姓名截断 64、`operator_id`=创建人 ID、`created_at`=写入时刻），并沿用 `coupon_claim_counter` 条件更新校验模板每人限领。小程序「我的券」（`/api/coupons/mine`）、核销、退款退券、发放记录列表**零改动**即可看到新券。
- **新增两张表**：`coupon_tag_grant_batch`（批次、预览/快照计数、进度、拦截与错误、幂等键）与 `coupon_tag_grant_item`（批次内用户快照明细，承载「模板 + 用户」唯一约束、逐人状态、跳过原因、失败信息与实例/发放记录关联）。不修改 `coupon_template` / `coupon_instance` / `coupon_grant` 表结构（符合「券模板改造」范围外）。
- **「券模板 + 用户」唯一落点**：落在明细表 `uk_coupon_tag_item_template_user (template_id, user_id)`（全表唯一，含 `pending/failed/skipped` 行），保证同一用户在同一模板的按标签发券中跨批次最多出现一次；不改 `coupon_instance` 唯一约束（其 `per_user_limit` 允许 1–100 张且存量数据可能存在同模板多张，直接加唯一会破坏现有领券/定向发放/兑换）。预览、创建计数与执行快照**统一排除已存在任意 `coupon_tag_grant_item` 行的用户（不论 `pending/granted/failed/skipped` 状态）**，使正常路径下新批次不会插入与历史批次冲突的 `(template_id, user_id)` 明细，`uk` 与闸门行数校验仅作最后防线（异常触发仍整体回滚、绝不部分发放）。跨渠道「是否已持有」在快照与发放时以 `coupon_instance(template_id, user_id)` 存在性 + `coupon_claim_counter` 条件更新兜底：发放瞬间被其他渠道抢先领取/发放者记为 `skipped/already_owned` 或 `limit_reached` 并释放对应预算。对历史 `failed/pending` 明细的用户如需继续发放，应在**原批次执行重试**（明细提示语「已有历史发放记录，请在原批次重试」），不在新批次重复建行。
- **每人 1 张口径（01 裁定确认）**：按标签渠道每个用户对同一模板**最多发 1 张**，由「快照/预览排除 + 明细表全表唯一 `uk` + 逐项状态机」共同保证——即使模板 `per_user_limit > 1`，只要用户已持有该模板 `coupon_instance`（或已有 `granted` 明细）即计入 `already_owned` 排除，**不再按标签补发第 2 张**（不存在「限领 2、已领 1 时按标签再发 1 张」的情形）。模板 `per_user_limit` 仍作为**全渠道总领取/发放上限**通过 `coupon_claim_counter` 条件递增对按标签渠道生效：当用户当前无券实例、但历史领取计数 `claimed_qty` 已达 `per_user_limit`（例如领后退券）时，`increment_claim_counter` 条件不命中，该明细记 `skipped/limit_reached` 并释放 1 个预留预算。
- **标签引用保护**：实现 `CouponTagReferenceGateway` 时按 `coupon_tag_grant_batch.tag_id` 查引用模板（去重 `template_id`、`name`），在 `state.rs` 替换现有 `NoopCouponTagReferenceGateway`，使标签删除/合并的 409 `TAG_IN_USE` 生效；已拦截批次也算引用（仍可重试，删除标签会破坏重试快照语义）。批次行不提供删除接口。

#### 42.2.2 迁移 up/down 草案（文件名 `20270102120000_create_coupon_tag_grant_batch.{up,down}.sql`，编号顺延现有最新 `20261229120300`）

```sql
-- 20270102120000_create_coupon_tag_grant_batch.up.sql
-- 10 营销扩展：按标签发券批次与成员快照明细（仅立即发放；跨模块 user_tag / "user" 为逻辑关联，不建跨模块外键）。
-- 不改 coupon_template / coupon_instance / coupon_grant 结构；不新增权限码与种子数据。

CREATE TABLE coupon_tag_grant_batch (
    id BIGSERIAL PRIMARY KEY,
    template_id BIGINT NOT NULL REFERENCES coupon_template(id) ON DELETE RESTRICT,
    tag_id BIGINT NOT NULL,
    tag_name VARCHAR(16) NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'running', 'succeeded', 'partial_failed', 'blocked')),
    idempotency_key VARCHAR(64) NOT NULL,
    remark VARCHAR(200),
    preview_member_count INT NOT NULL DEFAULT 0 CHECK (preview_member_count >= 0),
    preview_disabled_count INT NOT NULL DEFAULT 0 CHECK (preview_disabled_count >= 0),
    preview_missing_user_count INT NOT NULL DEFAULT 0 CHECK (preview_missing_user_count >= 0),
    preview_already_owned_count INT NOT NULL DEFAULT 0 CHECK (preview_already_owned_count >= 0),
    preview_history_item_count INT NOT NULL DEFAULT 0 CHECK (preview_history_item_count >= 0),
    preview_eligible_count INT NOT NULL DEFAULT 0 CHECK (preview_eligible_count >= 0),
    preview_remaining_qty INT NOT NULL DEFAULT 0 CHECK (preview_remaining_qty >= 0),
    snapshot_at TIMESTAMPTZ,
    snapshot_member_count INT NOT NULL DEFAULT 0 CHECK (snapshot_member_count >= 0),
    snapshot_disabled_count INT NOT NULL DEFAULT 0 CHECK (snapshot_disabled_count >= 0),
    snapshot_missing_user_count INT NOT NULL DEFAULT 0 CHECK (snapshot_missing_user_count >= 0),
    snapshot_already_owned_count INT NOT NULL DEFAULT 0 CHECK (snapshot_already_owned_count >= 0),
    snapshot_history_item_count INT NOT NULL DEFAULT 0 CHECK (snapshot_history_item_count >= 0),
    snapshot_eligible_count INT NOT NULL DEFAULT 0 CHECK (snapshot_eligible_count >= 0),
    snapshot_remaining_qty INT NOT NULL DEFAULT 0 CHECK (snapshot_remaining_qty >= 0),
    total_count INT NOT NULL DEFAULT 0 CHECK (total_count >= 0),
    granted_count INT NOT NULL DEFAULT 0 CHECK (granted_count >= 0),
    failed_count INT NOT NULL DEFAULT 0 CHECK (failed_count >= 0),
    skipped_count INT NOT NULL DEFAULT 0 CHECK (skipped_count >= 0),
    budget_reserved INT NOT NULL DEFAULT 0 CHECK (budget_reserved >= 0),
    block_reason_code VARCHAR(48),
    block_reason_message VARCHAR(200),
    last_error_code VARCHAR(48),
    last_error_message VARCHAR(200),
    retry_count INT NOT NULL DEFAULT 0 CHECK (retry_count >= 0),
    created_by BIGINT NOT NULL,
    created_by_name VARCHAR(64) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    started_at TIMESTAMPTZ,
    finished_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_coupon_tag_batch_idem UNIQUE (idempotency_key),
    CONSTRAINT ck_coupon_tag_batch_counts CHECK (
        granted_count + failed_count + skipped_count <= total_count
    ),
    CONSTRAINT ck_coupon_tag_batch_blocked CHECK (
        status <> 'blocked'
        OR (total_count = 0 AND granted_count = 0 AND failed_count = 0
            AND skipped_count = 0 AND budget_reserved = 0)
    ),
    CONSTRAINT ck_coupon_tag_batch_block_reason CHECK (
        (status = 'blocked') = (block_reason_code IS NOT NULL)
    ),
    CONSTRAINT ck_coupon_tag_batch_succeeded CHECK (
        status <> 'succeeded'
        OR (failed_count = 0 AND granted_count + skipped_count = total_count)
    )
);

CREATE INDEX idx_coupon_tag_batch_template ON coupon_tag_grant_batch (template_id, id DESC);
CREATE INDEX idx_coupon_tag_batch_tag ON coupon_tag_grant_batch (tag_id, id DESC);
CREATE INDEX idx_coupon_tag_batch_status ON coupon_tag_grant_batch (status, id)
    WHERE status IN ('pending', 'running');
CREATE INDEX idx_coupon_tag_batch_created ON coupon_tag_grant_batch (created_at DESC, id DESC);

CREATE TABLE coupon_tag_grant_item (
    id BIGSERIAL PRIMARY KEY,
    batch_id BIGINT NOT NULL REFERENCES coupon_tag_grant_batch(id) ON DELETE RESTRICT,
    template_id BIGINT NOT NULL REFERENCES coupon_template(id) ON DELETE RESTRICT,
    user_id BIGINT NOT NULL,
    status VARCHAR(12) NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'granted', 'failed', 'skipped')),
    skip_reason VARCHAR(24)
        CHECK (skip_reason IS NULL OR skip_reason IN ('already_owned', 'limit_reached', 'user_missing')),
    error_code VARCHAR(48),
    error_message VARCHAR(200),
    attempts INT NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    instance_id BIGINT REFERENCES coupon_instance(id) ON DELETE RESTRICT,
    grant_id BIGINT REFERENCES coupon_grant(id) ON DELETE RESTRICT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    processed_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT uk_coupon_tag_item_template_user UNIQUE (template_id, user_id),
    CONSTRAINT ck_coupon_tag_item_skip CHECK ((status = 'skipped') = (skip_reason IS NOT NULL)),
    CONSTRAINT ck_coupon_tag_item_failed CHECK ((status = 'failed') = (error_code IS NOT NULL)),
    CONSTRAINT ck_coupon_tag_item_grant_refs CHECK (
        (status = 'granted') = (instance_id IS NOT NULL AND grant_id IS NOT NULL)
    )
);

CREATE INDEX idx_coupon_tag_item_batch_status ON coupon_tag_grant_item (batch_id, status, user_id);
CREATE INDEX idx_coupon_tag_item_batch_user ON coupon_tag_grant_item (batch_id, user_id);
CREATE INDEX idx_coupon_tag_item_instance ON coupon_tag_grant_item (instance_id)
    WHERE instance_id IS NOT NULL;
CREATE INDEX idx_coupon_tag_item_grant ON coupon_tag_grant_item (grant_id)
    WHERE grant_id IS NOT NULL;
```

```sql
-- 20270102120000_create_coupon_tag_grant_batch.down.sql
DROP TABLE IF EXISTS coupon_tag_grant_item;
DROP TABLE IF EXISTS coupon_tag_grant_batch;
```

迁移与回滚说明：
- 仅新增两表与索引，无历史数据 UPDATE、无权限种子、无既有表结构改动；`down` 逆序删明细与批次表即可，已发放的 `coupon_instance` / `coupon_grant` 不受影响（小程序「我的券」与发放记录继续可用）。
- 回滚会丢失批次、进度、拦截原因与逐人明细（明细是「模板+用户」唯一与审计追溯依据）；生产回滚前须先备份这两张表。`down → up` 与全新库 `sqlx::migrate!` 须在隔离库实测。
- 迁移账号与运行账号分离沿用既有 `migrate` 二进制（`MIGRATION_DATABASE_URL`）与 `DATABASE_URL` 约定；运行账号需对新表具备 `SELECT/INSERT/UPDATE`（应用不删批次/明细；若既有授权未覆盖新表，由 06 在迁移/授权脚本按现有方式补齐）。
- 上线顺序：先迁移（新增表对旧代码无影响）→ 发布后端 → 发布后台前端；回退：先前端后后端，必要时再执行 `down`。

#### 42.2.3 状态机

- **批次状态**（`coupon_tag_grant_batch.status`）：`pending`（待执行）→ `running`（执行中）→ `succeeded`（成功）| `partial_failed`（部分失败）；`pending` → `blocked`（已拦截）；`blocked` → `running`（重试重新过闸）| `blocked`（重试仍拦截）；`partial_failed` → `running`（重试续发）；`succeeded` 终态（重试幂等无操作）。非法迁移不修改数据。
  - `blocked` 语义：整批未发放任何一张（`total_count=0`、`granted_count=0`、`budget_reserved=0`），仅记录快照计数与 `block_reason_code/message`；此时不创建明细行，重试时按当时标签成员重新取快照（因尚未发放，符合「发放时点快照」）。
  - `partial_failed` 语义：闸门已通过并已整批预留预算、已落快照明细，但处理中某分块失败或存在 `pending/failed` 明细；已 `granted` 的明细不再处理，重试只处理 `pending/failed`，沿用同一快照明细，不重新快照。
  - `running` 的 `updated_at` 作为心跳，每个分块事务更新；进程重启不自动补偿（调度补偿范围外），人工重试时若 `status='running'` 且 `updated_at < now() - 5 分钟` 且可取得批次 advisory lock，则回收为 `partial_failed` 后继续（非定时调度）。
- **明细状态**（`coupon_tag_grant_item.status`）：`pending` → `granted` | `failed` | `skipped`；`failed` → `granted` | `skipped` | `failed`；`granted`/`skipped` 终态。`skipped` 必带 `skip_reason`：`already_owned`（已持有该模板券或并发被其他渠道发放/领取）、`limit_reached`（已达模板 `per_user_limit`）、`user_missing`（用户已不存在）。`failed` 必带 `error_code`（本期固定 `COUPON_TAG_GRANT_ITEM_FAILED`，`error_message` ≤200 字）。

#### 42.2.4 预算与进度口径

- **计数互斥划分口径（01 方案 A 裁定）**：标签成员按互斥且完备的五类计数划分，严格满足 `total_member_count = disabled_user_count + missing_user_count + already_owned_count + history_item_count + eligible_count`：
  - `disabled_user_count`：`user` 存在但 `status <> 1`；
  - `missing_user_count`：`user_tag_member` 中存在但在 `user` 无对应行（`u.id IS NULL`）；
  - `already_owned_count`：有效成员（`u.id IS NOT NULL AND u.status = 1`）中 `EXISTS(coupon_instance WHERE template_id AND user_id)` 或 `EXISTS(coupon_tag_grant_item WHERE template_id AND user_id AND status='granted')`（语义保持「已持有」，不把非持有历史失败行混入已持有）；
  - `history_item_count`：有效成员中**未计入 `already_owned`**、但 `EXISTS(coupon_tag_grant_item WHERE template_id AND user_id)`（任意状态，典型为历史 `failed/pending/skipped` 明细且无券实例）的人数；
  - `eligible_count`：有效成员中 `NOT EXISTS(coupon_instance)` 且 `NOT EXISTS(任意 coupon_tag_grant_item 行)` 的人数，即 `eligible_count = total - disabled - missing - already_owned - history_item_count`。
- **预算口径**：`remaining_qty = coupon_template.total_qty - issued_qty`（与现有定向发放/领券/兑换共用同一 `issued_qty`，不新增预算列）。闸门在单个事务内先 `SELECT ... FROM coupon_template WHERE id=$1 FOR UPDATE`，按快照 `eligible_count` 校验 `issued_qty + eligible_count <= total_qty`；不足则整批 `blocked`（不写明细、不动 `issued_qty`）；足够则以条件更新 `UPDATE coupon_template SET issued_qty = issued_qty + $n, updated_at = $now WHERE id = $1 AND status = 'enabled' AND issued_qty + $n <= total_qty RETURNING issued_qty, total_qty` 一次性预留整批预算，再写入快照明细并置批次 `running`。预留失败同样整批 `blocked` 回滚。**任何预算不足都不会出现部分发放**。
- **预算释放**：处理分块时若某明细因 `already_owned/limit_reached/user_missing` 转 `skipped`，同事务释放 1 个预留额度：`UPDATE coupon_template SET issued_qty = issued_qty - 1, updated_at = $now WHERE id = $template_id AND issued_qty >= 1`，并 `budget_reserved = budget_reserved - 1`。`partial_failed` 未完成明细占用的预算保持预留，直到重试完成或转 `skipped` 释放；若运营长期不重试会暂时占用模板剩余量（防重试超发），需通过重试收敛；本期不提供取消/释放接口（列为后续可选项）。
- **进度口径**：`total_count` = 快照明细总数；`granted_count/failed_count/skipped_count` 为终态计数，随分块事务增量更新；响应派生 `processed_count = granted+failed+skipped`、`pending_count = total - processed`。成功判定：`pending_count = 0` 且 `failed_count = 0` 且 `processed = total`；否则 `partial_failed`。分块大小默认 500（按 `user_id` 升序、`batch_id + status='pending'` 索引取块），每块一个短事务。

### 42.3 接口契约

统一约定：后台真实会话鉴权（未登录 401 `UNAUTHORIZED`）；错误体沿用 `{code, message, field?, details?}`；时间为 `+08:00` ISO8601（CSV 内时刻用 `YYYY-MM-DD HH:mm:ss`）；`page_size` 默认 20、范围 1–100（越界 clamp，与现有营销接口一致）；路径均在 `/admin/marketing/coupons` 下，前端 `inferRequiredPermission` 现有规则（GET→`marketing:read`，非 GET→`marketing:coupon`）天然匹配，无需改权限映射。旧 `POST /admin/marketing/coupons/{id}/grant` 契约保持不变（`target=tag` 仍 400 `VALIDATION_ERROR`，按标签统一走下列批次接口）。

#### 42.3.1 接口清单

| # | 方法与路径 | 用途 | 权限 | 幂等/上限 |
| --- | --- | --- | --- | --- |
| 1 | `GET /admin/marketing/coupons/{template_id}/tag-grant/preview?tag_id=` | 圈人预览（实时计数） | `marketing:read` | 只读；`sample_users` ≤20；不写库 |
| 2 | `POST /admin/marketing/coupons/{template_id}/tag-grant-batches` | 创建批次（待执行） | `marketing:coupon` | 请求体必填 `idempotency_key`（1–64）；同键同负载返回原批次，异负载 409 `IDEMPOTENCY_CONFLICT`；可发人数 >50000 或 =0 拒绝 |
| 3 | `POST /admin/marketing/coupons/{template_id}/tag-grant-batches/{batch_id}/execute` | 执行批次（过闸+快照+异步发券） | `marketing:coupon` | 状态机幂等：仅 `pending` 过闸，其余状态返回当前视图；单批 ≤50000；预算不足返回 200 + `status=blocked` |
| 4 | `GET /admin/marketing/coupons/{template_id}/tag-grant-batches/{batch_id}` | 进度/详情查询 | `marketing:read` | 只读；返回预览/快照/差异解释/计数/拦截或错误字段 |
| 5 | `GET /admin/marketing/coupons/{template_id}/tag-grant-batches?status=&page=&page_size=` | 批次列表（按模板） | `marketing:read` | 只读；`page_size` 1–100，默认 20，按 `id DESC` |
| 6 | `POST /admin/marketing/coupons/{template_id}/tag-grant-batches/{batch_id}/retry` | 失败重试 | `marketing:coupon` | 状态机幂等：`partial_failed` 续发 `pending/failed`、`blocked` 重新过闸、`succeeded`/`running` 返回当前视图、`pending` 409 `COUPON_TAG_BATCH_NOT_RETRYABLE` |
| 7 | `GET /admin/marketing/coupons/{template_id}/tag-grant-batches/{batch_id}/items?status=&skip_reason=&user_id=&page=&page_size=` | 批次明细列表 | `marketing:read` | 只读；`page_size` 1–100，默认 20，按 `user_id ASC` |
| 8 | `GET /admin/marketing/coupons/{template_id}/tag-grant-batches/{batch_id}/items/export?status=&skip_reason=` | 明细导出 CSV | `marketing:read` | 单批最多 50000 行，UTF-8 `text/csv; charset=utf-8`，文件名 `coupon-tag-grant-{batch_id}.csv`；成功导出写 1 条读审计日志（不含用户名单明文） |

#### 42.3.2 圈人预览 `GET .../tag-grant/preview?tag_id=8`

- 权限：`marketing:read`；只读，不写操作日志。校验：`tag_id` 正整数否则 400 `VALIDATION_ERROR`；模板不存在 404 `COUPON_TEMPLATE_NOT_FOUND`；标签不存在/已软删 404 `TAG_NOT_FOUND`；标签 `status != enabled`（停用/已合并）400 `TAG_DISABLED`。
- 计数口径（按 §42.2.4 互斥划分）：`total_member_count` = `user_tag_member` 实时 `COUNT(*) WHERE tag_id=$1`（不用缓存 `member_count`）；`disabled_user_count` = 其中 `user` 存在但 `"user".status <> 1`；`missing_user_count` = `user_tag_member` 中在 `"user"` 无对应行；`already_owned_count` = 有效成员中 `EXISTS(coupon_instance WHERE template_id=$1 AND user_id=m.user_id)` 或 `EXISTS(coupon_tag_grant_item WHERE template_id=$1 AND user_id=m.user_id AND status='granted')`；`history_item_count` = 有效成员中**未计入 `already_owned`** 但 `EXISTS(coupon_tag_grant_item WHERE template_id=$1 AND user_id=m.user_id)`（不限明细 `status`）的人数；`eligible_count = total - disabled - missing - already_owned - history_item_count`（等价于有效成员中 `NOT EXISTS(coupon_instance)` 且 `NOT EXISTS(任意 coupon_tag_grant_item)`）。`sample_users` 按与 `eligible_count` 完全相同的过滤条件取 `user_id` 升序前 20 人（不含历史明细用户）。`remaining_qty = total_qty - issued_qty`；`budget_sufficient = eligible_count <= remaining_qty`；`within_batch_limit = eligible_count <= 50000`。
- 响应样例：

```json
{
  "template_id": 12,
  "template_name": "新客立减 10 元",
  "template_status": "enabled",
  "template_state": "active",
  "remaining_qty": 500,
  "tag_id": 8,
  "tag_name": "高意向客户",
  "tag_layer": "manual",
  "tag_status": "enabled",
  "total_member_count": 200,
  "disabled_user_count": 5,
  "missing_user_count": 0,
  "already_owned_count": 0,
  "history_item_count": 0,
  "eligible_count": 195,
  "batch_limit": 50000,
  "within_batch_limit": true,
  "budget_sufficient": true,
  "sample_users": [
    { "user_id": 1001, "user_no": "U100001", "nickname": "周予涵" }
  ],
  "generated_at": "2027-01-02T12:00:00+08:00"
}
```

- 模板停用/过期时预览仍返回 200，由 `template_status/template_state` 提示；创建/执行才拦截（见错误码）。

#### 42.3.3 创建批次 `POST .../tag-grant-batches`

- 权限：`marketing:coupon`；请求体：

```json
{ "tag_id": 8, "idempotency_key": "coupon-tag:12:8:20270102120000", "remark": "元旦回馈" }
```

- 校验与幂等：`idempotency_key` 必填、trim 后 1–64 字符；`remark` 可选、trim 后 ≤200 字符；`tag_id` 正整数。模板不存在 404 `COUPON_TEMPLATE_NOT_FOUND`；模板停用 409 `COUPON_OFF_SHELF`；固定日期券已过期 409 `COUPON_EXPIRED`；标签不存在/软删 404 `TAG_NOT_FOUND`；标签停用/合并 400 `TAG_DISABLED`（`details.tag_status`）。按 42.3.2 同口径计算并落库 `preview_*` 字段；`preview_eligible_count = 0` 返回 409 `COUPON_TAG_NO_ELIGIBLE_USER`；`preview_eligible_count > 50000` 返回 409 `COUPON_TAG_BATCH_LIMIT_EXCEEDED`（`details:{eligible_count, limit:50000}`）。**预算不足不在创建阶段拒绝**（`preview_remaining_qty` 如实保存），由执行闸门整批拦截并落 `blocked` 批次。幂等：先按 `idempotency_key` 查批次，存在且 `(template_id, tag_id, remark)` 一致则返回原批次（`idempotent=true`）；不一致 409 `IDEMPOTENCY_CONFLICT`；并发同键以 `uk_coupon_tag_batch_idem` 兜底（`ON CONFLICT DO NOTHING` 后回查比对）。写入批次 `status='pending'`、`created_by/created_by_name`、`created_at/updated_at`；写操作日志 `coupon.tag_grant_create`（`module='marketing'`、`target_type='coupon_tag_grant_batch'`、`target_id=batch_id`、`after` 仅含 template_id/tag_id/预览计数，不含用户明细）。
- 响应：200，返回批次视图（结构见 42.3.5「BatchView」），首次 `idempotent=false`。

#### 42.3.4 执行 `POST .../tag-grant-batches/{batch_id}/execute`

- 权限：`marketing:coupon`；无请求体（空对象或省略均可）。批次不存在或不属于路径 `template_id` 统一 404 `COUPON_TAG_BATCH_NOT_FOUND`（不泄露跨模板批次）。
- 行为：`status='pending'` 时进入闸门事务，锁顺序固定为 `coupon_template(FOR UPDATE) → coupon_tag_grant_batch(FOR UPDATE)`（与现有定向发放/领取先锁模板一致，降低死锁）：
  1. 复核模板启用/未过期、标签存在且 `enabled`；
  2. 按 42.3.2 口径实时取快照计数（`snapshot_member_count/disabled/missing/already_owned/history_item/eligible/remaining_qty`，`snapshot_at=now`）；
  3. 拦截条件（任一命中则本事务不写明细、不改 `issued_qty`，置 `status='blocked'`、写 `block_reason_code/message`、`total_count=0`、`budget_reserved=0` 并提交）：模板停用 `COUPON_OFF_SHELF`；固定券过期 `COUPON_EXPIRED`；标签不存在 `TAG_NOT_FOUND`；标签停用/合并 `TAG_DISABLED`；`eligible > 50000` → `COUPON_TAG_BATCH_LIMIT_EXCEEDED`；`eligible = 0` → `COUPON_TAG_NO_ELIGIBLE_USER`；`eligible > remaining_qty` → `COUPON_TAG_BUDGET_INSUFFICIENT`（`block_reason_message` 含所需/剩余张数）；
  4. 通过则一次性预留整批预算（42.2.4 条件更新），写快照明细：`INSERT INTO coupon_tag_grant_item (batch_id, template_id, user_id, status, created_at, updated_at) SELECT ... FROM user_tag_member m JOIN "user" u ... WHERE m.tag_id=$tag AND u.status=1 AND NOT EXISTS(coupon_instance 同模板用户) AND NOT EXISTS(任意状态 coupon_tag_grant_item 同模板用户) ORDER BY m.user_id`（与 `eligible_count` 过滤谓词完全一致；行数须等于 `eligible`，否则回滚并按内部错误处理）。因闸门全程持有 `coupon_template FOR UPDATE` 行锁串行化并发闸门，且已排除全部历史明细行用户，**正常路径不会触发 `uk_coupon_tag_item_template_user` 23505**；`uk` 与行数一致性检查保留为最后防线，一旦触发数据库异常整批事务回滚（批次保持原状态、`issued_qty` 不变、0 明细、0 部分发放，HTTP 500 中文提示不泄露约束名），绝不部分发放；置批次 `status='running'`、`total_count=eligible`、`budget_reserved=eligible`、`started_at=COALESCE(started_at, now)`、`finished_at=NULL`、清空 `block_reason_*`；提交后 `tokio::spawn` 后台 worker（同 §16.6 成长值重算模式）并立即返回批次视图。
- `status='running'`：不重复启动，返回当前进度视图（`idempotent=true`）；并发 execute 由模板行锁 + 批次行锁 + 状态条件更新串行化，worker 另以会话级 `pg_try_advisory_lock(hashtext('marketing:coupon_tag_grant:' || batch_id))` 防重。
- `status='succeeded'/'partial_failed'/'blocked'`：幂等返回当前视图（`idempotent=true`），不改状态。
- 预算不足时 **HTTP 仍为 200**，`status='blocked'` 且 `block_reason_code='COUPON_TAG_BUDGET_INSUFFICIENT'`，便于前端展示与批次审计；不产生任何 `coupon_instance`/`coupon_grant`。写操作日志 `coupon.tag_grant_execute`（开始/拦截分别记录）。

#### 42.3.5 进度查询 `GET .../tag-grant-batches/{batch_id}` 与列表

- 权限：`marketing:read`；批次不存在/不属于模板 404 `COUPON_TAG_BATCH_NOT_FOUND`。列表 `status` 可选（枚举校验，非法 400 `VALIDATION_ERROR`），`page/page_size` 默认 1/20、最大 100，返回 `{items:[BatchView...], total, page, page_size, has_more}`。
- **BatchView 字段**（创建/执行/重试/详情共用）：

```json
{
  "id": 31,
  "template_id": 12,
  "template_name": "新客立减 10 元",
  "tag_id": 8,
  "tag_name": "高意向客户",
  "status": "running",
  "idempotency_key": "coupon-tag:12:8:20270102120000",
  "remark": "元旦回馈",
  "preview": {
    "member_count": 200,
    "disabled_count": 5,
    "missing_user_count": 0,
    "already_owned_count": 0,
    "history_item_count": 0,
    "eligible_count": 195,
    "remaining_qty": 500,
    "captured_at": "2027-01-02T12:00:00+08:00"
  },
  "snapshot": {
    "captured_at": "2027-01-02T12:00:05+08:00",
    "member_count": 203,
    "disabled_count": 6,
    "missing_user_count": 0,
    "already_owned_count": 2,
    "history_item_count": 0,
    "eligible_count": 195,
    "remaining_qty": 500,
    "budget_required": 195,
    "budget_reserved": 195
  },
  "delta": {
    "member_count": 3,
    "disabled_count": 1,
    "missing_user_count": 0,
    "already_owned_count": 2,
    "history_item_count": 0,
    "eligible_count": 0,
    "remaining_qty": 0,
    "explanation_codes": [
      "TAG_MEMBERS_CHANGED",
      "TAG_DISABLED_COUNT_CHANGED",
      "TAG_ALREADY_OWNED_CHANGED"
    ],
    "note": "执行快照较创建预览：成员 +3（禁用 +1、已持有 +2），可发人数 195 → 195，剩余发放量 500 → 500"
  },
  "counters": {
    "total": 195,
    "processed": 80,
    "pending": 115,
    "granted": 80,
    "failed": 0,
    "skipped": 0
  },
  "block_reason_code": null,
  "block_reason_message": null,
  "last_error_code": null,
  "last_error_message": null,
  "retry_count": 0,
  "created_by": 9001,
  "created_by_name": "林若溪",
  "created_at": "2027-01-02T12:00:00+08:00",
  "started_at": "2027-01-02T12:00:05+08:00",
  "finished_at": null,
  "updated_at": "2027-01-02T12:00:07+08:00",
  "idempotent": false
}
```

- **预览与执行人数差的解释字段**：`preview.*` 为创建时点计数；`snapshot.*` 为执行闸门时点计数（未执行前为 0、`captured_at=null`）；`delta.* = snapshot - preview`（含 `history_item_count`；无快照时各差值全 0、`explanation_codes=[]`、`note=null`）；`explanation_codes` 仅在对应差值非 0 时出现，固定顺序为：`TAG_MEMBERS_CHANGED`（成员总数变化）、`TAG_DISABLED_COUNT_CHANGED`（禁用排除变化）、`TAG_MISSING_USER_CHANGED`（用户缺失变化）、`TAG_ALREADY_OWNED_CHANGED`（已持有排除变化）、**`TAG_HISTORY_ITEM_CHANGED`（历史明细排除人数 `history_item_count` 变化，即两次时点之间新增/减少的「无券实例但已有任意 `coupon_tag_grant_item` 行」成员数）**、`TAG_BUDGET_CHANGED`（模板剩余量变化）；`note` 为后端按上述差值生成的中文说明（可空）：`history_item_count` 差值非 0 时在成员分项中包含「历史明细 ±n」，且**只要 `snapshot.history_item_count > 0`**（不论差值是否为 0）即在 `note` 末尾追加「；{n} 人已有历史发放记录，请在原批次重试」。`blocked` 批次 `snapshot.budget_required = snapshot.eligible_count`、`budget_reserved = 0`、`counters.total = 0`；`partial_failed` 批次 `counters.pending > 0` 或 `failed > 0`。
- 进度轮询建议前端 1–2 秒一次，直到 `status ∈ {succeeded, partial_failed, blocked}` 停止；后端不提供推送。

#### 42.3.6 失败重试 `POST .../tag-grant-batches/{batch_id}/retry`

- 权限：`marketing:coupon`；无请求体。批次不存在 404 `COUPON_TAG_BATCH_NOT_FOUND`。
- 状态处理：`partial_failed` → 递增 `retry_count`、清空 `last_error_*`、置 `running`、`finished_at=NULL`，启动 worker 仅处理 `status IN ('pending','failed')` 的既有明细（不重新快照、不再预留预算；逐项条件更新 `WHERE id=$1 AND status IN ('pending','failed')` 防重复）；`blocked` → 递增 `retry_count`，按 42.3.4 闸门重新取快照并复核（通过则预留预算+写明细转 `running`；仍不通过则刷新 `block_reason_*` 保持 `blocked`）；`succeeded` → 200 返回当前视图（`idempotent=true`，不再发放）；`running` → 200 返回当前进度（`idempotent=true`）；仅当 `running` 且 `updated_at < now() - 5 分钟` 且可取得批次 advisory lock 时，先回收为 `partial_failed` 再续发（人工恢复，非自动调度）；`pending` → 409 `COUPON_TAG_BATCH_NOT_RETRYABLE`。
- 响应：200 批次视图；写操作日志 `coupon.tag_grant_retry`（记录 `retry_count`、触发前状态）。

#### 42.3.7 批次明细与导出

- 明细列表 `GET .../items`：权限 `marketing:read`；过滤 `status`（pending/granted/failed/skipped）、`skip_reason`（already_owned/limit_reached/user_missing）、`user_id`（正整数），非法值 400 `VALIDATION_ERROR`；`page/page_size` 默认 1/20、最大 100；按 `user_id ASC`；`LEFT JOIN "user"` 返回 `user_no/nickname`（缺失为空串），不返回手机号。响应样例：

```json
{
  "items": [
    {
      "id": 5001,
      "batch_id": 31,
      "user_id": 1001,
      "user_no": "U100001",
      "nickname": "周予涵",
      "status": "granted",
      "skip_reason": null,
      "error_code": null,
      "error_message": null,
      "attempts": 1,
      "instance_id": 88001,
      "grant_id": 77001,
      "created_at": "2027-01-02T12:00:05+08:00",
      "processed_at": "2027-01-02T12:00:06+08:00",
      "updated_at": "2027-01-02T12:00:06+08:00"
    }
  ],
  "total": 195,
  "page": 1,
  "page_size": 20,
  "has_more": true,
  "summary": { "total": 195, "pending": 0, "granted": 195, "failed": 0, "skipped": 0 }
}
```

- 明细导出 `GET .../items/export`：权限 `marketing:read`；过滤同明细列表（不分页，单批 ≤50000 行）；响应头 `Content-Type: text/csv; charset=utf-8`、`Content-Disposition: attachment; filename="coupon-tag-grant-{batch_id}.csv"`；列固定为 `batch_id,template_id,user_id,user_no,nickname,status,skip_reason,error_code,error_message,instance_id,grant_id,attempts,processed_at`；CSV 转义沿用 `csv_escape`（含逗号/引号/换行时双引号包裹、引号翻倍）；`processed_at` 等时刻按北京时间 `YYYY-MM-DD HH:mm:ss`（§29.4），空值为空串；不含手机号等敏感信息。**导出读审计（01 裁定新增）**：每次成功导出写 1 条 `operation_log` 记录（经 `record_admin_action` → `SqlOperationLogGateway`），字段为 `module='marketing'`、`action='coupon.tag_grant_export'`、`object_type='coupon_tag_grant_batch'`、`object_id={batch_id}`、`object_label=模板名称`、`result=1`（并带请求上下文 `request_id/ip/user_agent`）；`after_json` 仅含 `template_id`、`template_name`、`batch_id`、`tag_id`、`tag_name`、`export_count`（实际导出数据条数，含筛选后为 0 的情况）及筛选条件 `status`/`skip_reason`，**不记录 `user_id`/`user_no`/`nickname` 或用户名单明文**。参数校验 400、无权限 403（既有 `result=0, FORBIDDEN` 失败日志）、跨模板/不存在 404 均不写成功导出读审计日志。

#### 42.3.8 错误码表（稳定码 + 中文可读消息）

| HTTP | code | 中文可读消息 | 触发与落点 |
| --- | --- | --- | --- |
| 400 | `VALIDATION_ERROR` | 参数校验失败（`field` 指明字段） | `tag_id` 非正整数、`idempotency_key` 为空/超 64、`remark` 超 200、`status/skip_reason/user_id/page/page_size` 非法 |
| 400 | `TAG_DISABLED` | 标签已停用或已合并，不能作为发放对象 | 预览/创建校验；执行时作为 `block_reason_code`（复用标签模块既有码，`details.tag_status`） |
| 401 | `UNAUTHORIZED` | 未登录或缺少操作人身份 | 后台会话缺失/无效（既有） |
| 403 | `FORBIDDEN` | 无权限执行该操作 | 缺 `marketing:read` / `marketing:coupon`；写拒绝额外写 `operation_log` 失败日志（既有 `require_permission`） |
| 404 | `TAG_NOT_FOUND` | 标签不存在或已删除 | 预览/创建；执行时作为 `block_reason_code`（复用标签模块既有码） |
| 404 | `COUPON_TEMPLATE_NOT_FOUND` | 优惠券模板不存在 | 预览/创建（既有码） |
| 404 | `COUPON_TAG_BATCH_NOT_FOUND` | 发券批次不存在 | 执行/详情/重试/明细/导出，含批次不属于路径模板 |
| 409 | `COUPON_OFF_SHELF` | 优惠券模板已停用，不能发放 | 创建；执行时作为 `block_reason_code`（既有码） |
| 409 | `COUPON_EXPIRED` | 优惠券模板已过期，不能发放 | 创建；执行时作为 `block_reason_code`（既有码） |
| 409 | `IDEMPOTENCY_CONFLICT` | 幂等键已用于不同的发放请求 | 创建批次同 `idempotency_key` 但 `template_id/tag_id/remark` 不一致（沿用既有码） |
| 409 | `COUPON_TAG_BATCH_LIMIT_EXCEEDED` | 单批发放人数不能超过 50000 人 | 创建时预览可发人数 >50000；执行时作为 `block_reason_code`（`details:{eligible_count, limit}`） |
| 409 | `COUPON_TAG_NO_ELIGIBLE_USER` | 标签下没有可发放用户（已排除禁用用户与已持有用户） | 创建时预览可发人数 =0；执行时作为 `block_reason_code` |
| 409 | `COUPON_TAG_BUDGET_INSUFFICIENT` | 优惠券模板剩余发放量不足，整批已拦截，未发放任何券 | 执行/重试过闸预算不足 → 批次 `blocked`（`block_reason_code`，`details:{required, remaining}`；HTTP 200 返回批次视图，不抛 409 错误体） |
| 409 | `COUPON_TAG_BATCH_NOT_RETRYABLE` | 当前批次状态不可重试 | 对 `pending` 批次调用重试 |
| 409 | `TAG_IN_USE` | 标签已被优惠券引用，不能删除或合并 | 标签删除/合并时网关返回引用模板（§27 既有码；实现网关后生效） |

批次级 `block_reason_code` 取值：`COUPON_TAG_BUDGET_INSUFFICIENT` / `COUPON_TAG_BATCH_LIMIT_EXCEEDED` / `COUPON_TAG_NO_ELIGIBLE_USER` / `COUPON_OFF_SHELF` / `COUPON_EXPIRED` / `TAG_DISABLED` / `TAG_NOT_FOUND`。明细/批次内部失败码：`COUPON_TAG_GRANT_ITEM_FAILED`（中文消息「发券明细写入失败，可重试」，写 `item.error_code` 与批次 `last_error_code`）。

### 42.4 关键规则落点与实现约束

1. **超预算整批拦截、不部分发放**：预算校验与整批预留只在执行闸门的单个事务内、持有模板行锁时完成；不足即整批 `blocked` 且不创建明细、不改 `issued_qty`。发券阶段不再因预算失败（预算已整批预留），逐人失败仅为可重试的明细失败，不会出现「发了一部分才发现预算不够」。
2. **重试幂等不重复发券**：三层保障——①明细状态机条件更新（`pending/failed → granted` 才写实例/发放记录，`granted` 不再处理）；②明细 `uk_coupon_tag_item_template_user (template_id, user_id)` 兜底同模板同用户跨批次唯一，正常路径由预览/快照排除「已存在任意 `coupon_tag_grant_item` 行的用户」主动避让，`uk` 仅作最后防线；③发放前查 `coupon_instance(template_id, user_id)` 存在性与 `coupon_claim_counter` 条件更新（复用 `increment_claim_counter`），并发被其他渠道发放/领取则转 `skipped` 并释放 1 个预留预算。批次级由 `uk_coupon_tag_batch_idem` + 状态机 + 模板/批次行锁 + 批次 advisory lock 防重入。
3. **快照口径**：快照在执行闸门（实际发放开始）时点生成并冻结为明细行；之后标签成员增删、禁用、重算均不影响本批（重试也不重取快照，`blocked` 重试除外，因其尚未产生任何发放）。预览与执行差异通过 42.3.5 的 `preview/snapshot/delta/explanation_codes/note` 解释（含 `history_item_count` 差值与 `TAG_HISTORY_ITEM_CHANGED` / 「已有历史发放记录，请在原批次重试」提示），前端须展示「创建预览 → 执行快照」差异原因，不得把预览人数当作最终发放人数。
4. **5 万单批异步执行与进度可见**：创建时即可发人数 >50000 拒绝，执行时再次校验；执行接口快速返回 `running`，后台 worker 按 500 条/块短事务推进并每块更新批次计数与 `updated_at` 心跳；前端轮询详情获取 `processed/total/granted/failed/skipped/pending`；`partial_failed` 可人工重试续发；重启不自动恢复（范围外），仅支持超 5 分钟心跳的 `running` 批次人工重试回收。
5. **后台入口合并与前端约束**：现有 `CouponGrantDialog.vue` 在「发放对象」增加「按标签」选项（与指定用户/全部启用用户并列），选择启用标签后调用预览接口展示预计人数、排除禁用/已持有/历史明细（`history_item_count`）数、模板剩余量、5 万上限与是否足够；确认后按 创建 → 执行 → 轮询进度 → 展示结果/差异/拦截原因/重试/导出 串行调用；`idempotency_key` 由前端在每次确认提交时生成（≤64 字符，如 `coupon-tag:{template_id}:{tag_id}:{uuid}`），同一次提交网络重试复用同一键，改变标签或重新打开弹层重新生成。预览 `history_item_count > 0` 或 `delta.note` 含「已有历史发放记录，请在原批次重试」时提示运营前往原批次重试。小程序无改动，复用 `/api/coupons/mine`。
6. **权限、审计与脱敏**：写接口 `marketing:coupon`，读接口 `marketing:read`，无新增权限码；写操作、导出读审计与 403 拒绝均写 `operation_log`（`module='marketing'`，写动作 `coupon.tag_grant_create/execute/retry/finish` 与读审计动作 `coupon.tag_grant_export`，仅记 ID、状态、标签/模板标识与计数/导出条数，不记用户明细/手机号/昵称列表/用户 ID 名单）；接口与 CSV 不输出手机号；日志不打印完整 SQL 参数中的用户列表。
7. **与既有流程的兼容**：`POST /admin/marketing/coupons/{id}/grant`（users/all）行为与错误码不变；`GET /admin/marketing/coupon-grants` 不变（按标签发放的记录以 `channel='grant'` 出现，可经明细表 `grant_id` 反查批次）；`coupon_template.issued_qty` 仍由所有渠道共用，按标签批次与领券/手动发放/兑换在同一行锁与条件更新下互不超发；`coupon_instance` 退款/核销/过期逻辑零改动。

### 42.5 验收与测试要点（交 07/05）

- 迁移：独立隔离库 `up → down → up` 与全新库 `sqlx::migrate!` 通过；确认旧代码在迁移后无回归。
- 核心用例：预览排除禁用/已持有/缺失用户计数正确；创建幂等（同键同负载返回原批次、异负载 409）；执行超预算整批 `blocked`（无实例、无发放记录、`issued_qty` 不变，复现 TAG-E-11）；执行成功 195 人发 195 张且我的券/发放记录可见（TAG-N-08 语义）；快照后成员变化不影响已发；`partial_failed` 重试仅补发失败/待处理且不重复（`uk_coupon_tag_item_template_user` 与状态条件更新验证）；`blocked` 预算增加后重试成功；并发 execute/retry 不重复发放；并发手动发券/领券与闸门/逐人发放不超发、不重复；跨批次同模板同用户只发 1 张；批次 1 留 `failed/skipped` 历史明细 → 批次 2 预览与快照排除该用户（计入 `history_item_count`）且不报 500、`delta` 差异码与「请在原批次重试」提示、原批次重试可补发；导出 CSV 列/时间格式/转义/行数与导出读审计日志（字段齐全、无用户名单明文、400/404 不写成功日志）；标签引用网关 `TAG_IN_USE` 删除/合并拦截。
- 性能：50k 批次在本地隔离环境观察执行耗时、分块事务时长、模板行锁持有时间（仅闸门事务）；不在未获准环境压测。

### 42.6 对原估工期（3–4 个工作日）的实际影响与开工输入清单

- **工期影响**：原 3–4 个工作日估算对应「同步复用现有发放事务的 `target=tag`」量级；本设计新增异步批次状态机、整批预算预留与释放、失败重试幂等、50k 分块进度、明细导出、标签引用网关，实现与验证面明显扩大。按现有单后端实现（07）+ 前端并行（04）+ 独立验收（05）假设，预计总工期 **5–6 个工作日**，较原估算增加约 **1.5–2.5 个工作日**；主要增量在：迁移与闸门/worker/重试（+0.5–1 天）、并发与幂等集成测试（+0.5–1 天）、后台弹层合并与批次进度/导出界面（+0.5 天）。若要求保留 3–4 天，需要缩减范围（例如去掉明细导出或不做 blocked 重试），否则建议按 5–6 天排期；此为实现前估算，非承诺日期。
- **交 07（Rust 后端）开工输入**：① 以本节 §42.2 DDL 落 `migrations/20270102120000_create_coupon_tag_grant_batch.{up,down}.sql` 并在隔离库验证；② 领域层新增批次/明细常量、状态与错误码（`crates/domain/src/marketing.rs`），实现 `CouponTagReferenceGateway`（查 `coupon_tag_grant_batch` 去重模板）；③ 基础设施层新增按标签发券服务（预览/创建/闸门/worker/重试/列表详情/明细/导出），复用 `resolve_instance_validity`、`increment_claim_counter`、`record_admin_action`/`require_permission`、`csv_escape` 与时间格式工具；锁顺序固定 `coupon_template → coupon_tag_grant_batch → coupon_tag_grant_item/coupon_claim_counter`，worker 用会话级 advisory lock，分块默认 500；④ API 层按 §42.3 路径挂到 `routes.rs`（置于 `/admin/marketing/coupons` 下以沿用权限映射）与 `crates/api/src/marketing/admin.rs`，导出走 `text/csv; charset=utf-8`；⑤ `state.rs` 将 `NoopCouponTagReferenceGateway` 替换为真实实现；⑥ 不改 `coupon_template`/`coupon_instance`/`coupon_grant` 结构与旧 `/grant` 行为；⑦ 按 §42.5 补齐单元/集成/并发/迁移测试并执行 fmt、clippy、workspace 测试；⑧ 实现完成后在 TECH 新增实现落点与证据（勿改 PROGRESS.md 由 01 统一维护）。
- **交 04（admin-web 前端）开工输入**：① 在现有 `CouponGrantDialog.vue` 的「发放对象」增加「按标签」单选，复用 `GET /admin/tags?status=enabled`（需 `tag:read`，无权限时给出降级提示），选中后调 `GET .../tag-grant/preview` 展示预计可发人数、排除禁用/已持有数、模板剩余量、5 万上限与不足提示；② 提交时生成 `idempotency_key`（同次重试复用、换标签/重开弹层重新生成），依次调 创建 → 执行 → 轮询详情（1–2 秒，终态停止），展示进度 `processed/total`、成功/失败/跳过、拦截原因、预览→快照差异（`delta.explanation_codes/note`）；③ `partial_failed`/`blocked` 提供「重试」按钮调 retry 并继续轮询；④ 在发放与领取页提供批次列表/明细查看与 CSV 导出入口（下载链接带鉴权头需沿用现有下载方式或由后端支持，按现有 admin-web 下载模式实现）；⑤ 商户文案遵循 §40（不显示错误码/表名/权限码，错误经 `sanitizeMerchantMessage` 清洗；技术详情仅超管可见）；⑥ 现有渠道 `grant` 文案与筛选保持兼容（可标注「定向发放/按标签」），`inferRequiredPermission` 无需新增规则；⑦ 补 Vitest 组件/工具测试与手工联调截图；小程序不改。

### 42.7 实现落点与口径说明（07 后端实现补充，2027-01-02）

#### 42.7.1 迁移与代码落点

- 迁移（普通事务型 DDL，非 `-- no-transaction`）：
  - `migrations/20270102120000_create_coupon_tag_grant_batch.up.sql`：按 §42.2.2 原文建 `coupon_tag_grant_batch`、`coupon_tag_grant_item` 及全部 CHECK / UK / FK / 索引（批次表含 01 裁定方案 A 新增的 `preview_history_item_count`、`snapshot_history_item_count` 两列）。
  - `migrations/20270102120000_create_coupon_tag_grant_batch.down.sql`：逆序 `DROP TABLE IF EXISTS coupon_tag_grant_item; DROP TABLE IF EXISTS coupon_tag_grant_batch;`（不影响已发放的 `coupon_instance` / `coupon_grant`）。
  - `migrations/README.md` 已补登 `20270102120000`；不改 `coupon_template`/`coupon_instance`/`coupon_grant` 结构，不改权限表与种子（无新增权限码）。
- 领域层 `crates/domain/src/marketing.rs`：批次/明细状态、跳过原因、差异码、`COUPON_TAG_LIMIT=50000`、`DEFAULT_COUPON_TAG_BATCH_SIZE=500`、`COUPON_TAG_GRANT_ITEM_FAILED` 常量与中文消息，全部请求/响应 serde 结构（时间字段统一 `serde_beijing` / `serde_beijing_opt`，输出 `YYYY-MM-DDTHH:mm:ss+08:00`），纯函数 `build_coupon_tag_delta`（含 `TAG_HISTORY_ITEM_CHANGED` 差异码固定顺序与「已有历史发放记录，请在原批次重试」中文 `note`）、`coupon_tag_csv_escape`（逗号/双引号/LF/CR 包裹并双写双引号）、`coupon_tag_parse_page` 等，附 6 个纯逻辑单元测试。
- 基础设施层 `crates/infra/src/marketing/tag_grant.rs`（挂入 `marketing/mod.rs` 并 re-export）：
  - `SqlCouponTagReferenceGateway`：查询 `coupon_tag_grant_batch JOIN coupon_template` 按 `template_id` 去重升序（含 `blocked` 批次）；`crates/api/src/state.rs` 已将 `TagService` 的 `coupon_refs` 从 `NoopCouponTagReferenceGateway` 替换为该实现（生产 `assemble`/`new`/`new_with_services` 唯一装配点），删除、合并预览、合并确认均返回既有 409 `TAG_IN_USE`。
  - `MarketingService` 扩展 8 个方法：`admin_coupon_tag_preview`、`admin_create_coupon_tag_batch`、`admin_execute_coupon_tag_batch`、`admin_get_coupon_tag_batch`、`admin_list_coupon_tag_batches`、`admin_retry_coupon_tag_batch`、`admin_list_coupon_tag_items`、`admin_export_coupon_tag_items`。
  - 复用 `coupon.rs` 的 `increment_claim_counter`（可见性 `private` → `pub(crate)`，逻辑未改）与 `model.rs` `CouponTemplateRow::to_input().resolve_instance_validity(now)`，写 `coupon_instance(status='unused')` 与 `coupon_grant(channel='grant', operator=batch.created_by_name 已截 64 字符, operator_id=batch.created_by)`。
  - 分块大小：`MarketingService::coupon_tag_batch_size` 默认 `500`（可用环境变量 `COUPON_TAG_GRANT_BATCH_SIZE` 覆盖，范围 1–5000）。
- API 层：
  - `crates/api/src/marketing/admin.rs` 新增 8 个 handler；`crates/api/src/routes.rs` 在 `/admin/marketing/coupons` 下挂 7 条 route（对应 8 个方法，参数段沿用 `{id}` 避免 matchit 同位置通配参数名冲突，运行时路径与 §42.3 完全一致）：
    1. `GET /admin/marketing/coupons/{template_id}/tag-grant/preview`（`marketing:read`）
    2. `POST /admin/marketing/coupons/{template_id}/tag-grant-batches`（`marketing:coupon`）
    3. `POST /admin/marketing/coupons/{template_id}/tag-grant-batches/{batch_id}/execute`（`marketing:coupon`）
    4. `GET /admin/marketing/coupons/{template_id}/tag-grant-batches/{batch_id}`（`marketing:read`）
    5. `GET /admin/marketing/coupons/{template_id}/tag-grant-batches`（`marketing:read`）
    6. `POST /admin/marketing/coupons/{template_id}/tag-grant-batches/{batch_id}/retry`（`marketing:coupon`）
    7. `GET /admin/marketing/coupons/{template_id}/tag-grant-batches/{batch_id}/items`（`marketing:read`）
    8. `GET /admin/marketing/coupons/{template_id}/tag-grant-batches/{batch_id}/items/export`（`marketing:read`）
  - 全部鉴权经 `MarketingService::require_permission`（`operation_log` 失败日志由既有 `write_denied_log` 落库）；请求体用 `Bytes` 解析保证非法 JSON/字段类型统一返回 400 `VALIDATION_ERROR`（含 `field`），查询参数手动解析保证 `status/skip_reason/user_id/page/page_size/tag_id` 非法均返回 `VALIDATION_ERROR` 而非 Axum 默认纯文本 400。
  - CSV 导出返回 `text/csv; charset=utf-8` 与 `Content-Disposition: attachment; filename="coupon-tag-grant-{batch_id}.csv"`，无 BOM、LF 行尾、`processed_at` 为 `YYYY-MM-DD HH:mm:ss` 北京时间；成功导出复用 `record_admin_action` 写 1 条 `coupon.tag_grant_export` 读审计日志（`result=1`，`after_json` 含 `template_id/template_name/batch_id/tag_id/tag_name/export_count` 与筛选 `status/skip_reason`，不含用户名单明文；参数 400 与 403/404 失败不写成功导出日志）。

#### 42.7.2 并发、预算与锁实现要点

- 固定锁顺序：`coupon_template FOR UPDATE` → `coupon_tag_grant_batch FOR UPDATE` → `item` / `coupon_claim_counter`（gate 用 `FOR UPDATE OF b` 仅锁批次行）。所有重试的状态判定都在取得 template + batch 行锁后重新读取，保证并发 `execute`/`retry` 下状态机迁移幂等（`retry_count` 只对一次合法迁移递增）。
- 预算与计数口径：
  - 预留：闸门事务内 `UPDATE coupon_template SET issued_qty = issued_qty + eligible WHERE ... AND issued_qty + eligible <= total_qty` 成功后一次性写入 `eligible` 条明细（`INSERT ... SELECT ... ORDER BY m.user_id`），行数 != `eligible` 时整体回滚（`tx` 丢弃回滚），批次保持原状、`issued_qty` 不变、0 实例。
  - 释放：worker 逐人处理（项级 SAVEPOINT 隔离），`skipped`（`user_missing`/`already_owned`/`limit_reached`）在同一分块事务内 `issued_qty - 1` 并将 `budget_reserved` 累减跳过数；`granted`/`failed` 不释放预留。批次计数每块按 `coupon_tag_grant_item` 实际 `COUNT(*) FILTER` 回写，避免 `failed -> granted` 重试造成重复计数。预算全部处理完后满足 `issued_qty`（本批未释放部分）守恒。
  - `budget_reserved` 为「尚未因跳过而释放的预留量」（初始 = `eligible`，随跳过递减，`blocked` = 0）；BatchView `snapshot.budget_required = snapshot_eligible_count`、`snapshot.budget_reserved` 取该列，`preview.captured_at` 取 `created_at`（DDL 无独立 `preview_at` 列）。`retry` 仅置 `running` 后处理 `pending/failed`，不重取快照、不新增预算预留（响应在 `tokio::spawn` 前读取，稳定返回 `status='running', idempotent=false`）。
- 三层防重与跳过口径：
  - 明细条件更新 `WHERE id=$1 AND status IN ('pending','failed')`（受影响行数 != 1 时项级 SAVEPOINT 回滚，撤销本项 counter/instance/grant 写入），跨批次/跨渠道 `uk_coupon_tag_item_template_user(template_id, user_id)`，以及 `coupon_instance` 存在性检查 + `increment_claim_counter` 条件递增。
  - 跳过优先级：用户物理不存在 → `user_missing`；已有 `coupon_instance` → `already_owned`；无实例但 `coupon_claim_counter` 达限/递增失败 → `limit_reached`。快照后账号仅被禁用（`status<>1`）但行仍存在时不跳过（快照冻结，§42.4.3）。
- worker 会话级锁与连接安全：
  - 锁表达式严格为 `pg_try_advisory_lock(hashtext('marketing:coupon_tag_grant:' || $1))` / 对应 `pg_advisory_unlock`，`$1` 为 `batch_id` 字符串（会话级，非 `pg_advisory_xact_lock`）。
  - worker 只从池中取 **1 个专用连接**（`pool.acquire()` 并立刻 `close_on_drop()`）：抢锁重试、分块短事务（`lock_conn.begin()`）与 finalize 全部复用该物理连接，全程池占用恒为 1（避免持锁连接再取池连接导致小连接池饥饿）。拿到锁后复核批次仍 `running` 才驱动；显式 `unlock` 后 `lock_conn.close().await` 物理关闭，异常/panic/取消时 `close_on_drop` 直接关闭物理连接释放会话锁。进程重启不注册任何自动补偿任务。
  - 抢锁策略：非阻塞 `pg_try_advisory_lock` 失败时，若批次仍 `running` 则 50ms 短睡重试至多 30s（避免前序 worker 已完成提交但尚未 unlock 时新 worker 直接退出导致卡 `running`），拿到后再次校验 `status='running'`。
  - 分块游标：`WHERE batch_id=$1 AND user_id > $last_user_id AND status IN ('pending','failed') ORDER BY user_id ASC LIMIT $chunk_size FOR UPDATE`，单遍推进 `last_user_id`（同一轮内失败项不在本轮重复尝试，终态由 finalize 汇总为 `succeeded` 或 `partial_failed`）。块级事务失败（连接/锁超时等）：回滚该块，另以锁连接短事务将仍 `running` 的批次标记为 `partial_failed`（写 `last_error_code=COUPON_TAG_GRANT_ITEM_FAILED`、中文消息、重算计数、`finished_at`），并写 `coupon.tag_grant_finish` 后退出。
  - finalize：仍 `running` 时，若 `failed=0 && pending=0` 置 `succeeded` 并清 `last_error_*`，否则置 `partial_failed` 并保留固定错误码与中文消息（内部错误细节仅进服务端 `tracing` 日志，不落 `error_message` 原始 SQL 错误），写 `finished_at`，提交并释放锁后写 `coupon.tag_grant_finish` 日志。

#### 42.7.3 契约细节调和与 01 裁定落地记录

以下为契约文本内部张力或未唯一确定点；其中第 1、2 项已由 01 于 2027-01-02 裁定并落地到代码与 §42.2/§42.3 正文，第 3–5 项为保持一致的实现口径（在测试中固定行为）：

1. **`per_user_limit > 1` 与「每人最多 1 张」口径张力 —— 【01 已裁定（2027-01-02），已落地】**：维持「按标签渠道同一模板同一用户至多 1 张」实现不变（与 §42.3.2、uk 一致，即使 `per_user_limit > 1`，已有该模板券实例的用户也计入 `already_owned` 排除）；已修正 §42.2.1 第 4 点「限领 2、已领 1 可再发 1 张」的矛盾举例，明确 `per_user_limit` 仅作为全渠道上限经 `coupon_claim_counter` 对无券实例用户兜底（领后退券等场景记 `skipped/limit_reached` 并释放预算）。
2. **跨批次历史非 `granted` 明细与 `uk_coupon_tag_item_template_user` 冲突 —— 【01 已裁定方案 A（2027-01-02），已落地】**：
   - 预览计数、`sample_users`、创建 `preview_*`、闸门快照与 `INSERT ... SELECT` 统一排除「已存在任意 `coupon_tag_grant_item` 行（`pending/granted/failed/skipped` 不论状态）」的用户（有券实例或 `granted` 明细的归 `already_owned`，其余历史明细用户计入 `history_item_count`），正常路径不再触发 uk `23505`；`uk` 约束、`inserted_rows != eligible` 检查与错误整体回滚保留为最后防线。
   - 计数划分与展示：新增互斥计数 `history_item_count`（不含已计入 `already_owned` 的用户，保持 `already_owned_count` 「已持有」语义纯粹），`eligible_count = total - disabled - missing - already_owned - history_item_count`。批次表 `coupon_tag_grant_batch`（本任务未合并新表）新增 `preview_history_item_count` / `snapshot_history_item_count` 两列（含 `>=0` CHECK 与默认值 0），迁移文件名与版本号 `20270102120000` 不变、不改 `uk` 与三张旧券表。
   - 差异解释：新增稳定码 **`TAG_HISTORY_ITEM_CHANGED`**（`history_item_count` 快照减预览差值非 0 时出现，固定顺序位于 `TAG_ALREADY_OWNED_CHANGED` 之后、`TAG_BUDGET_CHANGED` 之前）；当 `snapshot.history_item_count > 0` 时 `delta.note` 末尾追加「；{n} 人已有历史发放记录，请在原批次重试」（差值为 0 也提示）。预览响应与 BatchView 的 `preview/snapshot/delta` 均返回 `history_item_count` 字段。
3. **时间与 stale 判定时钟源**：`updated_at`/`started_at`/`finished_at`/`processed_at` 均使用 `MarketingService.now()`（与现有营销服务时钟一致），`running` 的 stale 判定用 `updated_at < self.now() - 5 分钟`（而非 SQL `now()`），避免测试 `FixedClock` 与数据库系统时钟不一致导致误判 stale；05 可用推进 `marketing_clock` 或直接 SQL 更新 `updated_at` 构造。
4. **分页越界与导出参数**：`status/skip_reason` 空字符串按现有营销列表 `clean_text` 视为不筛选、非枚举值 400；`page`/`page_size` 非整数 400 `VALIDATION_ERROR`（field 对应），整数越界 clamp（`page` 最小 1，`page_size` 限制在 1–100，默认 1/20）。导出「不分页」忽略 `page/page_size`，过滤参数 `status/skip_reason/user_id` 与明细列表一致（`user_id` 可选正整数，非法 400）。
5. **幂等视图与审计日志**：`execute`/`retry` 的幂等重放（`idempotent=true`）与 409 拒绝不写成功操作日志（403 拒绝已由 `require_permission` 写失败日志）；`blocked` 重试仍被拦截也写 `coupon.tag_grant_retry`（记录 `retry_count`、`from_status`、`block_reason_code`）。`stale running` 人工回收在单事务内直接置为 `running`（续发语义）并 `retry_count+1`、清 `last_error_*`，避免暴露瞬时 `partial_failed` 窗口；`stale running` 判定到外部 worker 正持锁时不回收、返回 `idempotent=true`。

#### 42.7.4 验证证据与未覆盖规模项

验证环境：本机 HopeRight · leooo（Windows ARM64，Rust 1.101.0），工作树 `C:\My_Project_Leo\TraeStage3\wt\coupon-tag-be`（分支 `feat/coupon-tag-be`）；隔离 PostgreSQL 17.12 容器 `coupon-tag-be-pg`（`127.0.0.1:45025`）。`PATH` 追加本机 `C:\My_Project_Leo\TraeStage3\llvm\SourceDir\LLVM\bin`（`ring` 在 Windows ARM64 MSVC 构建需 `clang`）；测试设置 `TEST_DATABASE_URL`（真实 PG schema 集成，非 skip 假通过）。

以下首轮验证在 `68fcb70` 执行；01 三点裁定后的**最终修改提交**按 01 指定复跑了 `fmt` / `clippy` / 域单测 / 定向集成测试（以及新 DDL 的 CLI 迁移闭环），全部在最终代码上通过（未在最终提交重跑 workspace 全量，下方 workspace 全量数字如实标注为 `68fcb70` 历史记录）：

- `cargo fmt --all -- --check`：通过（exit 0，首轮与最终修改后均通过）。
- `cargo clippy --workspace --all-targets --locked -- -D warnings`：通过（exit 0，首轮与最终修改后均通过）。
- 领域单元测试：`cargo test -p shop-domain --lib --locked` → 最终修改后实测 **71 passed, 0 failed**（含 `coupon_tag_unit_tests` 6 项：差异码固定顺序与中文 note 样式（含 `TAG_HISTORY_ITEM_CHANGED` 顺序与「已有历史发放记录，请在原批次重试」提示）、差值为 0 不出码但有历史人数仍出提示/历史归零不出提示规则、无快照零值/null note、参数解析与 CSV 转义、北京时区序列化、`history_item_count=0` 时样例 `note` 与 §42.3.5 完全吻合）。
- 本功能定向集成测试：`cargo test -p shop-api --test coupon_tag_grant_tests --locked -- --test-threads=4` → 最终修改后实测 **18 passed, 0 failed**（`crates/api/tests/coupon_tag_grant_tests.rs`，含真实 PG schema 与真实后台 worker，非 skip），逐条对应：
  1. `preview_counts_exclusions_and_error_codes`：排除禁用/已持有/缺失用户与去重计数（`history_item_count` 默认 0）、`sample_users` ≤20 排序且无手机号、非法/缺失 `tag_id` 400、模板/标签 404、软删优先 `TAG_NOT_FOUND`、停用/合并 `TAG_DISABLED` 带 `details.tag_status`、模板停用/过期预览仍 200、预览不写操作日志。
  2. `create_idempotency_conflict_validation_and_concurrency`：trim 规范化、同键同负载幂等重放不重写 create 日志、异负载（remark/tag_id/template）409 `IDEMPOTENCY_CONFLICT`、64 中文字符 key 通过/65 拒绝、remark 201 拒绝、`eligible=0`/模板停用/过期/标签缺失错误码、预算不足创建不拒绝、8 并发同键仅 1 落库/1 非幂等返回/1 条 create 日志。
  3. `budget_insufficient_blocks_whole_batch_no_partial_grant`：超预算 HTTP 200 `blocked` + `COUPON_TAG_BUDGET_INSUFFICIENT`（消息含所需 5/剩余 3），0 实例、0 发放记录、0 明细、`issued_qty` 不变、预算字段全 0，写 execute 拦截日志，再 execute 幂等，直接 SQL 违反 blocked CHECK 被拒。
  4. `execute_success_visible_in_mp_and_admin_grants_and_audit_logs`：execute 返回 `running, idempotent=false` → 后台 worker 至 `succeeded`；我的券 `/api/coupons/mine`（真实 mp 登录用户，`channel=grant`）与后台 `/admin/marketing/coupon-grants?channel=grant` 可见；明细 `instance_id/grant_id` 齐全、attempts=1；`coupon.tag_grant_finish` 日志落库且不含手机号；终态 execute/retry 幂等。
  5. `snapshot_frozen_after_create_and_delta_explanation_codes`：创建后增删成员/禁用/缺失行/手工发券改变预算 → 执行快照实时重算，5 个差异解释码按固定顺序全部出现、`note` 非空，按快照冻结仅发目标用户（后续成员变动与重试不补发）。
  6. `retry_partial_failed_only_resumes_pending_failed_and_never_duplicates`：`partial_failed`（15 granted + 3 failed + 2 pending）retry 只补 5 条，`granted` 明细 `instance_id/grant_id/attempts` 完全不变、重试 `issued_qty` 不二次增加、实例 `COUNT(DISTINCT user_id)=20` 无重复、`retry_count=1`、写 retry 日志。
  7. `retry_skips_release_budget_and_three_layer_dedup_holds`：构造 `user_missing`（删用户）、`already_owned`（他渠道抢先发）、`limit_reached`（无实例但计数器达限）三类跳过 → `skip_reason` 精确对应，每次跳过同步释放预算（`issued_qty` 与实例数守恒为 4，`budget_reserved` 减至 granted 数 3），`succeeded` 且 `granted=3, skipped=3, failed=0, total=6` 满足终态 CHECK，`skip_reason` 过滤生效。
  8. `blocked_retry_recheck_and_gate_block_reasons_and_50000_limit`：`blocked` 预算仍不足 retry 保持 blocked 并 `retry_count+1`，预算补足后 retry 成功 `succeeded`；执行闸门逐一验证 `COUPON_OFF_SHELF`/`COUPON_EXPIRED`/`TAG_DISABLED`（恢复标签后 retry 成功）/`TAG_NOT_FOUND`/`COUPON_TAG_NO_ELIGIBLE_USER`/`COUPON_TAG_BATCH_LIMIT_EXCEEDED`；真实造 **50001** 个启用用户验证预览 `within_batch_limit=false`、创建 409（含 `details.eligible_count=50001, limit=50000`）与执行闸门二次超限 `blocked` 0 发放。
  9. `state_machine_illegal_transitions_and_concurrent_execute_and_retry`：`pending` retry 409 `COUPON_TAG_BATCH_NOT_RETRYABLE` 且状态不变；12 并发 execute 仅 1 个非幂等、40 张恰好一次；`succeeded` execute 幂等；`partial_failed` 调 execute 返回 `idempotent=true` 且停留 `partial_failed` 不续发（只有 retry 续发）；12 并发 retry 同一 `partial_failed` 后 `retry_count=1`、30 人各 1 实例无重复。
  10. `stale_running_recovery_and_advisory_lock_guard`：`running` 心跳未超 5 分钟不回收；超 5 分钟但外部会话持批次 advisory lock 不回收；释放锁后 stale 回收续发成功且不重复预留预算。
  11. `cross_batch_and_other_channels_uniqueness_and_no_oversell`：`per_user_limit=5` 下跨批次同模板同用户仍至多 1 张（EXISTS 排除 + 预览口径）；SQL 直插重复 `(template_id, user_id)` 明细被 uk 拒绝；按标签 execute 与 mp 领取、手动 `/grant` 并发后 `issued_qty <= total_qty` 且实例总数等于 `issued_qty`；旧 `/grant` `target=tag` 仍 400 `VALIDATION_ERROR`。
  12. `permissions_401_403_denied_logs_and_no_new_permission_seeds`：8 接口无 token/坏 token 401 `UNAUTHORIZED`；仅 `marketing:read` 读全通、写全 403 且有 `result=0, error_code='FORBIDDEN'` 失败日志；仅 `marketing:coupon` 读全 403；`decoration:edit` 不可读；无营销权限 8 接口全 403；权限表无新增标签发券权限码且 `marketing:read/coupon` 各 1 条。
  13. `items_pagination_filters_csv_export_and_cross_template_scoping`：分页、`has_more`、越界 clamp、`user_id` 过滤、6 类非法参数 400 field；CSV 响应头/固定表头/无手机号/含逗号+双引号+内嵌换行昵称经完整 CSV 解析还原正确、每条 13 列、`processed_at` 为 `YYYY-MM-DD HH:mm:ss`；**导出读审计日志断言**：`?status=bogus` 400 导出前 0 条成功日志 → 全量导出后产生 1 条 `action='coupon.tag_grant_export', result=1, module/object_type/object_id` 正确的日志，`after_json` 含 `template_id/batch_id/tag_id/tag_name/export_count=6` 且不含哨兵昵称/`user_id`/`user_no`/`nickname` → `?status=skipped` 筛选导出记录第 2 条日志且 `export_count=0, status='skipped'` → 跨模板 404 导出后成功导出日志仍为 2 条；批次列表 `status` 过滤/分页/非法 status 400；跨模板访问 5 个接口统一 404 `COUPON_TAG_BATCH_NOT_FOUND`。
  14. `multi_chunk_1200_users_progress_consistency_and_export_count`：1200 用户（>2 个默认 500 分块）多块进度 `pending=total-processed`、分项和=processed 单调推进至 `succeeded`，1200 实例与 `issued_qty` 一致、明细 summary 一致、CSV 1201 行。
  15. `tag_reference_gateway_real_wiring_blocks_delete_and_merge`：生产默认 `AppState` 装配真实网关，未引用标签可预览合并/删除，存在 `blocked` 批次及其他批次引用时删除/合并预览/合并确认全部 409 `TAG_IN_USE` 且 `references` 去重包含 `blocked` 批次模板；无引用标签可正常删除。
  16. `migration_up_down_up_preserves_instances_and_fresh_db_sqlx_migrate`：三张旧券表无新增列；schema 内 down→up 保留既有券实例并完整恢复索引；全新空库 `sqlx::migrate!` run → `undo` 本版本 → 再 `run` 全部通过、两表与台账正确重建（最终修改后已随 18 用例全量通过）。
  17. `cross_batch_non_granted_uk_conflict_rolls_back_atomically`（保留并扩展为「正常避让 + 最后防线回滚」双验证）：批次 1 留 `failed` + `granted` 明细 → 批次 2 预览 `already_owned=1, history_item=1, eligible=1`、`sample_users` 仅含可发新用户；**最后防线**：测试专用 `BEFORE INSERT` 触发器对本批强制抛 SQLSTATE `23505` → 闸门整批回滚（HTTP 500 `INTERNAL_ERROR`、中文消息不含约束名/触发器名），批次保持 `pending`、`snapshot_at` 为空、`issued_qty` 不变、0 部分明细、同批新用户未发放；删除触发器后再次 execute 正常 200 `running` → `succeeded`，只写新用户 1 条明细与 1 张券，`delta.explanation_codes=[]` 且 `note` 含「已有历史发放记录，请在原批次重试」。
  18. `cross_batch_failed_history_excluded_preview_no_500_and_original_batch_retry`（01 裁定 2 指定新增）：**批次 1 留 `failed`（2 人）+ `skipped`（1 人）明细 → 批次 2 同标签预览排除这些用户且不 500**（`history_item_count=3, already_owned=1, eligible=0, sample_users=[]`）；全被历史占用时创建返回 409 `COUPON_TAG_NO_ELIGIBLE_USER`（非 500）；加入新用户后批次 2 创建/执行/终态全通（仅新用户得券，历史 `failed/skipped` 用户 0 实例）；随后**在原批次 `b1` retry** 成功补发 `u1/u2`（`u3` skipped 终态不动，`succeeded` 且 `issued_qty` 与实例数守恒为 4）；第二部分构造创建预览后另一批次留下 `failed` 明细，执行时 `delta.history_item_count=1` 且 `explanation_codes=["TAG_HISTORY_ITEM_CHANGED","TAG_BUDGET_CHANGED"]`（后者因前批预留 1 张未释放预算 `remaining_qty 100→99`），`note` 精确等于「执行快照较创建预览：成员 0（历史明细 +1），可发人数 3 → 2，剩余发放量 100 → 99；1 人已有历史发放记录，请在原批次重试」，全模板无重复明细用户（uk 维度 0 冲突）。
- 全量 workspace 测试（**`68fcb70` 裁定修改前历史记录，最终提交未重跑**）：`cargo test --workspace --locked --no-fail-fast -- --test-threads=6`（真实连 `TEST_DATABASE_URL`）→ **39 个测试目标中 37 个全绿；测试累计 778 passed, 2 failed（共 780 项）**，当时本功能 17 个集成测试在 workspace 全量内亦 17/17 通过（domain 70 passed）。仅以下 2 项失败，均与本次改动无关（`payment_recovery_tests.rs` 与 `platform_tests.rs` 相对基线 `73527e9` 零改动），已在本机用独立对照实验确证根因：
  - `payment_recovery_tests::reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`（10 过 1 败）与 `platform_tests::plt_x_production_missing_env_and_db_fails_startup`（44 过 1 败）：两处既有测试都用 `Command.env_clear()` 启动子进程但未保留 Windows `SystemRoot` 环境变量。Windows Winsock 缺少 `SystemRoot` 时无法加载协议提供者，报 `WSAEPROVIDERFAILEDINIT`（`os error 10106`「无法加载或初始化请求的服务提供程序」），导致子进程尚未发出 TCP 连接即在 socket 初始化失败。对照实验：同一 `reconcile_payment.exe` 清空全部环境变量时稳定复现 `DATABASE_CONNECT_FAILED (10106)`，仅补上 `SystemRoot` 后立即连库成功执行 SQL；同一 `shop-api.exe` 清空环境变量时稳定报 `Error: Io(Os { code: 10106 ... })`，补上 `SystemRoot` 后连库成功进入参数加载阶段（Linux CI 无 `SystemRoot` 概念因此不暴露）。属于 Windows 本机既有测试环境兼容问题，本次按最小范围原则不修改他人测试文件，已如实报告供 01/05 知悉。
- 迁移 forward 与物理回滚闭环（本机隔离 PG，新建空库 `coupon_tag_cli_mig` 实测后已删除该库）：
  - 空库执行 `MIGRATION_DATABASE_URL=postgres://postgres:****@127.0.0.1:45025/coupon_tag_cli_mig cargo run -p shop-api --bin migrate --locked` → 输出 `migrations applied`（exit 0），`_sqlx_migrations` 含 `20270102120000, success=true`，`coupon_tag_grant_batch` 与 `coupon_tag_grant_item` 均建成。
  - 在 autocommit `psql -v ON_ERROR_STOP=1` 执行 `.down.sql` → 两表删除（exit 0），台账行仍在（与仓库既有 autocommit down 行为一致）。
  - 按仓库顺序 `DELETE FROM _sqlx_migrations WHERE version = 20270102120000` 同步台账后再次 `cargo run ... migrate` → 两表与全部 **12 个索引**完整重建、台账 `success=true`；重复执行 `migrate` 幂等通过。
  - **01 裁定新增 2 列后复测（最终代码实测）**：在新建空库 `coupon_tag_cli_mig_r2` 用同一 `cargo run -p shop-api --bin migrate --locked` 流程执行 up → `.down.sql` → 删台账行 → up → 幂等 up：首次 up 与重 up 后 `coupon_tag_grant_batch` 均含 `preview_history_item_count,snapshot_history_item_count` 两列（`>=0` CHECK 与 `DEFAULT 0`），12 个索引完整；验证后已删除该临时库。

- **未做真实 5 万规模压测**：未在本地功能库执行 5 万用户整批发放压测/基准测试（未获 01 压测窗口、并发模型与 P95/P99/错误率停止条件，且按规范基准测试需独占安静窗口）。替代覆盖：① 真实构造 50001 名启用用户验证预览 `within_batch_limit=false`、创建 409 `COUPON_TAG_BATCH_LIMIT_EXCEEDED`（含 `details.eligible_count/limit`）及执行闸门二次超限 `blocked` 不部分发放；② 1200 名真实用户（>2 个默认 500 分块）完整走 HTTP 创建→execute→后台 worker→多块进度/计数/`succeeded` 终态与 CSV 1200 行导出核对；③ 并发 execute/retry/手动发券/mp 领券并发不超发、不重复、不超预算。多进程/真实进程崩溃恢复未做（以会话锁外部持有 + `updated_at` 超 5 分钟模拟人工回收路径）。

## 43. PC 后台 8 项体验改版四项后端接口契约（2027-01-02，仅设计，分支 `feat/ux8-contract`）

> 权威范围（负责人已确认）：为「后台 8 项体验改版」前端实现出四项后端改动契约——① 会话移除 30 分钟闲置、只保留 8 小时绝对到期；② 未登录可读的公开品牌接口；③ 商品查询扩展（一级/二级分类、规格摘要、仅可售 SKU、按 ID 批量补齐）；④ 广告列表补商品展示字段。**本节只写设计与契约，不写业务代码、不落迁移、不改 `admin-web/`、`crates/`、`e2e/`、`PROGRESS.md`**；基线为本机 `main` `fddd2961f3ddadf475a736dc1d2330bc2e2793ce`，工作树 `C:\My_Project_Leo\TraeStage3\wt\ux8-contract`。设计依据：`C:\My_Project_Leo\TraeStage3\wt\ux-review-8\_design\ux-8-items\交互修订稿.md`（需求 1/2/6/7/8）与 `接入点替换清单.md`。
>
> 已确认口径：登录页用品牌 logo，未配置时回退默认标记；会话去掉 30 分钟闲置失效、只留 8 小时绝对到期；兑换弹窗不做历史兼容；商品选择器全站统一并支持分类查询。
>
> 全局结论：**四项契约均不需要 DDL / 迁移 / 新表 / 新列**；**不新增任何权限码**（`PERMISSION_CATALOG` 与 `permission` 种子零改动）；**仅新增 1 个错误码** `BRAND_RATE_LIMITED`（429，公开品牌限流），其余错误码全部复用现有码与既有中文消息口径。错误响应统一沿用 `crates/api/src/error.rs` 的 `{code, message, field?, details?}`；时间字段沿用 `serde_beijing` 的 ISO8601 北京时区（如 `2027-01-02T20:00:00+08:00`）；金额一律以分存储、区间价用 `price_min_cents/price_max_cents`。

### 43.1 四项契约总览

| # | 契约 | 方法与路径 | 权限口径 | 接口变化 | 迁移 | 错误码变化 |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 会话：去闲置、留 8h 绝对到期 | `POST /admin/auth/login`（不变）、`GET /admin/auth/me`（加字段）、其余 `/admin/*` 401 行为 | 不变（登录态模型、token、表结构、撤销规则均不变） | 改行为 + `me` 加 `expires_at` + 401 `details` | 无 | 无新码（`SESSION_EXPIRED` 保留，补 `details.reason/expires_at`） |
| 2 | 公开品牌接口 | `GET /api/brand`（新增） | 匿名公开（无权限码；仅登录页未登录读取） | 新接口，返回 3 字段 | 无 | 新增 `BRAND_RATE_LIMITED`（429） |
| 3 | 商品查询扩展 | `GET /admin/products`（既有，扩参数与字段） | 复用现有「已认证」读口径（无 `product:read`，不新造） | 加 `parent_category_id`/`only_sellable`/`ids` 参数与 `spec_summary` 字段 | 无 | 无新码（`VALIDATION_ERROR` 等复用） |
| 4 | 广告列表补商品展示字段 | `GET /admin/marketing/ads` 及 `POST/PATCH/enable/disable` 单条响应（扩字段） | 复用 `marketing:read`（读）/`marketing:config`（写） | 加 `jump_target_product` 可选对象；MP `/api/popup-ad` 不变 | 无 | 无新码 |

公共约定：`GET /admin/products` 的 `page/page_size` 沿用 `normalize_pagination`（`page>=1`、`page_size` 1–100、默认 20，越界返回 400）；营销列表分页沿用 `normalize_page`（`page` 最小 1、`page_size` clamp 到 1–100、默认 20，不报 400；非整数字符串由 Axum Query 拒绝为 400）。所有新增响应字段均为**附加字段**，旧调用方忽略即兼容。

### 43.2 契约一：会话（移除 30 分钟闲置，只保留 8 小时绝对到期）

#### 43.2.1 口径与不变项

- 只保留「签发后 8 小时绝对到期」（`SESSION_TTL_HOURS = 8`，不因操作续期）；**删除 30 分钟闲置失效**（`SESSION_IDLE_MINUTES` 与 `admin_session_expired` 的 `now >= last_seen_at + 30min` 分支）。
- 不再按 30 秒节流刷新 `admin_session.last_seen_at`（去掉每次请求的条件 `UPDATE`，消除写放大）；`last_seen_at` 列保留（`NOT NULL`，登录插入时写 `= issued_at`），**不改表结构、不落迁移**。`admin_session` 其余列（`issued_at/expires_at/revoked_at`）不变。
- 鉴权模型不变：Bearer token、SHA-256 存 `token_hash`、`Principal` 提取器、权限加载、`must_change_password` 限制、登录两阶段与并发闸门、失败锁定、退出登录写 `revoked_at`、停用/重置密码撤销全部会话、改密撤销其他设备会话（保留当前会话）全部不变。
- **C 端 `user_session`（小程序 7 天绝对到期 + `last_seen_at` 30 秒节流）完全不变**：`crates/infra/src/user/service.rs:22,436-460,3051-3052` 仍使用 `session_last_seen_stale` 与 `USER_SESSION_TOUCH_SQL`；07 实施时不得删除 `session_last_seen_stale`（如需整理可见性，仅移动/重导出，行为与 30 秒闭区间口径不变）。

#### 43.2.2 接口签名与字段

1）`POST /admin/auth/login`：请求/响应结构不变（`{token, expires_at, must_change_password, user, permissions}`）；`expires_at = issued_at + 8h`。

2）`GET /admin/auth/me`（需 Bearer）：响应新增 `expires_at`（必返，取自当前 `admin_session.expires_at`，ISO8601 `+08:00`）；其余字段不变。实现约束：`me()` 目前只拿 `Principal`，按 `principal.session_id` 单行 PK 查询 `admin_session.expires_at`（`admin_session` 主键），无新增表/索引。

3）所有 `/admin/*` 会话失效统一返回 **401 `SESSION_EXPIRED`**（`code` 不变），错误体新增 `details`：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `details.reason` | `"absolute_expired" \| "revoked" \| "account_disabled"` | `absolute_expired`：`now >= expires_at`；`revoked`：`revoked_at IS NOT NULL`（退出登录、改密踢其他设备、停用/重置密码撤销）；`account_disabled`：`admin_user.status != 1` 且未写 `revoked_at` |
| `details.expires_at` | ISO8601 `+08:00` | 该会话的 `admin_session.expires_at`（撤销/停用场景同样返回，供前端展示与清理本地会话） |

判定顺序保持现有顺序：`revoked_at` → `expires_at` → `status` → `must_change_password` → （已删除）闲置判断与 touch；未命中会话返回 401 `UNAUTHORIZED`「未登录或会话无效，请重新登录」（不变）。

#### 43.2.3 请求/响应样例

`GET /admin/auth/me` 200（节选）：

```json
{
  "user": {
    "id": 12,
    "name": "运营小李",
    "phone_masked": "139****6661",
    "role_id": 2,
    "role_code": "product_ops",
    "role_name": "商品运营",
    "is_super": false,
    "status": 1,
    "must_change_password": false,
    "last_login_at": "2027-01-02T10:00:00+08:00",
    "last_login_ip": "203.0.113.88"
  },
  "permissions": ["product:write", "decoration:edit"],
  "expires_at": "2027-01-02T18:00:00+08:00"
}
```

到期（8 小时）401：

```json
{
  "code": "SESSION_EXPIRED",
  "message": "登录状态已到期，请重新登录",
  "details": { "reason": "absolute_expired", "expires_at": "2027-01-02T18:00:00+08:00" }
}
```

退出登录 / 改密踢其他设备 / 停用撤销后 401：

```json
{
  "code": "SESSION_EXPIRED",
  "message": "登录状态已失效，请重新登录",
  "details": { "reason": "revoked", "expires_at": "2027-01-02T18:00:00+08:00" }
}
```

停用但未写 `revoked_at` 的历史会话 401：`reason` 为 `"account_disabled"`，`message` 同为「登录状态已失效，请重新登录」。

#### 43.2.4 错误码与中文消息

| HTTP | code | 中文消息 | 场景 | 变化 |
| --- | --- | --- | --- | --- |
| 401 | `SESSION_EXPIRED` | `登录状态已到期，请重新登录` | `now >= expires_at`（`reason=absolute_expired`） | 消息由「会话已过期，请重新登录」调整；`code` 不变；新增 `details` |
| 401 | `SESSION_EXPIRED` | `登录状态已失效，请重新登录` | 已撤销或账号停用（`reason=revoked/account_disabled`） | 同上；前端按 `reason` 选择文案 |
| 401 | `UNAUTHORIZED` | `未登录或会话无效，请重新登录` | token 缺失/查无会话 | 不变 |
| 403 | `PASSWORD_CHANGE_REQUIRED` | `首次登录需先修改密码` | `must_change_password=1` | 不变 |
| 401/403/423 | `BAD_CREDENTIALS`/`ACCOUNT_DISABLED`/`ACCOUNT_LOCKED`/`LOGIN_BUSY` | 既有消息 | 登录接口 | 不变 |

前端文案对齐（04，见交互稿 2.2）：`LoginView.vue:39` 到期提示改「登录状态已到期，请重新登录。登录成功后将返回原页面。」、`LoginView.vue:119` 副标题改「登录状态最长 8 小时，到期需重新登录」、`App.vue:118` 401 toast 按 `details.reason` 取「登录状态已到期，请重新登录」/「登录状态已失效，请重新登录」、`utils/pageRules.ts:71` 改「后台子账号真实登录；登录状态最长 8 小时，到期需重新登录。」。全站不再出现「30 分钟」「闲置」的会话表述。

#### 43.2.5 权限码

无新增、无修改。登录/会话不属于 `PERMISSION_CATALOG` 业务权限码，鉴权模型不变。

#### 43.2.6 现有代码点核对（基线 `fddd296`）

| 层 | 位置 | 现状 | 本次改动 |
| --- | --- | --- | --- |
| 领域 | `crates/domain/src/settings.rs:10-11` | `SESSION_TTL_HOURS=8`、`SESSION_IDLE_MINUTES=30` | 保留 8h；删除 `SESSION_IDLE_MINUTES` |
| 基础设施 | `crates/infra/src/settings/service.rs:477-536` `authenticate_session` | 查 `last_seen_at`；`admin_session_expired(...)` 判闲置；超 30 秒节流 `UPDATE last_seen_at` | 去掉闲置判断与 touch `UPDATE`；查询可不再取 `last_seen_at`；错误体补 `details` |
| 基础设施 | 同文件 `:2645-2663` | `ADMIN_SESSION_TOUCH_SQL`、`SESSION_LAST_SEEN_THROTTLE_SECS`、`session_last_seen_stale`、`admin_session_expired`（含闲置） | 删除 `ADMIN_SESSION_TOUCH_SQL` 与后台节流常量；`admin_session_expired` 去掉 `last_seen_at` 参数与闲置分支；**保留 `session_last_seen_stale` 供 C 端复用** |
| 基础设施 | 同文件 `:367-373` `session_expired()` | 固定消息「会话已过期，请重新登录」 | 改为按 `reason` 生成消息与 `details` |
| 基础设施 | 同文件 `:869-933` `login` | 插 `admin_session`（`last_seen_at=issued_at=now`，`expires_at=now+8h`），返回 `expires_at` | 不变 |
| 基础设施 | 同文件 `:954-963` `me` | 仅返回 `user/permissions` | 新增 `expires_at`（按 `session_id` 查 `admin_session.expires_at`） |
| API | `crates/api/src/auth.rs:52-81` `Principal` | 提取器调用 `authenticate_session` | 不改（已带 `session_id`，供 `me` 使用） |
| C 端 | `crates/infra/src/user/service.rs:22,436-460,3051-3052` | 7 天 + 30 秒 touch | **不改** |
| 前端 | `admin-web/src/stores/session.ts:76-80,171-181,231-237,274-290,312-328` | 本地 `expiresAt` 判断、`applyLogin` 存 `expires_at`、`restoreSession` 401 清本地会话 | `applyMe` 同步 `expires_at`；`restoreSession` 401 时保留 `code/details` 供跳转带 `reason=session_expired`；不新增轮询 |
| 前端 | `admin-web/src/App.vue:109-119`、`views/LoginView.vue:37-45,109-119`、`utils/pageRules.ts:71` | 4 处含「30 分钟/闲置」文案；旧会话提示含姓名角色 | 文案按交互稿 2.2/2.1 替换；品牌区另见契约二 |
| 前端轮询 | `admin-web/src` 无会话轮询（仅 `LoginView` 锁定倒计时 1 秒、`AnalyticsExportsView` 导出轮询） | — | 不新增轮询；到期前 10 分钟轻提示（若采纳 Q6 可选增强）由前端按 `expires_at` 本地计算，后端无需新接口 |
| 测试 | `crates/api/tests/settings_tests.rs:1219-1273`（`settings_e_11_e_19_session_idle_absolute_expiry_and_logout`） | 断言 `last_seen_at` 回拨 31 分钟 → 401 | 改为：回拨 31 分钟仍 200（并断言 `last_seen_at` 不被刷新）；`expires_at` 回拨 → 401 `SESSION_EXPIRED` + `details.reason=absolute_expired`；logout/停用/改密 → 401 `reason=revoked`；`me` 返回 `expires_at` |
| 测试 | `crates/infra/src/settings/service.rs:2732-2808` 单元测试 | 覆盖 30 秒节流与 30 分钟闲置边界 | 改为覆盖：仅 `revoked_at`/`expires_at` 判定；`last_seen_at` 久远不再失效 |
| 测试 | `crates/api/tests/settings_tests.rs:384` | `me` 401 `SESSION_EXPIRED` | 补断言 `details.reason/expires_at` |
| 文档 | `TECH.md` §11.2 L590、§11.4 L662；`docs/product/product-09-requirements.md` L22/59/95/160/242/466/509；`docs/product/product-09-design.html` L459/525；`QUALITY.md:566` | 仍写「8 小时 + 30 分钟闲置」 | 由 01 在实施批同步更新为「仅 8 小时绝对到期」（本设计稿不改旧段，避免与实现脱节时产生双口径） |

#### 43.2.7 到期时未保存草稿的处理约定

- **后端不保存草稿**：不新增草稿表/接口/字段，不在会话过期后保留任何写上下文。401 由 `Principal` 提取器在进入业务 handler 之前返回，**不会产生任何部分写入**；已过期请求不自动重试。
- **前端本地草稿（交互稿 2.2.1，是否纳入本次实现待负责人拍板 Q6）**：`sessionStorage` 键 `hope.admin.draft:{userId}:{routeKey}`（弹窗加 `modalKey`），脏表单 5 秒/800ms 防抖写入；密码、原密码、新密码、支付密钥/私钥/证书、`reauth` 令牌、验证码一律不写；仅存素材 ID 与预览 URL，不存二进制。
- **到期时序约定**：任意接口返回 401 `SESSION_EXPIRED` → 前端清本地 token/profile（`clearSessionLocal`），**不清除草稿**；跳转 `/admin/login?redirect=<原路由>&reason=session_expired`；`LoginView` 按 `reason` 展示「登录状态已到期，请重新登录。登录成功后将返回原页面。」；重新登录成功后回到 `redirect` 路由，若同用户同路由存在草稿，页面顶部提示条由用户选择「恢复草稿」或「丢弃」；恢复只回填表单、**绝不自动提交/重放到期前的保存、支付、退款等写请求**；保存成功、主动放弃、丢弃、超 24 小时、切换账号时清除草稿（键含 `userId`，跨账号不可见）。
- **边界**：到期前已提交成功但响应丢失的写请求，重登后不自动重放，由用户核对后手动提交（依赖各写接口既有幂等键/版本号）；到期时多标签页各自按服务端 401 处理，草稿按标签页隔离（`sessionStorage`）。

#### 43.2.8 空态与异常态

| 场景 | 服务端行为 | 前端表现 |
| --- | --- | --- |
| 无操作 31 分钟（未到 8h） | 200，会话有效；不再写 `last_seen_at` | 正常操作 |
| 恰好/超过 8h | 401 `SESSION_EXPIRED` + `reason=absolute_expired` + `expires_at` | 清会话、跳登录带 `redirect` 与到期提示；保留草稿 |
| 退出登录/改密踢其他设备/停用 | 401 `SESSION_EXPIRED` + `reason=revoked` | 清会话、跳登录；提示「登录状态已失效，请重新登录」 |
| 网络失败/超时（非 401） | — | 不误判到期，保留当前页与表单，提示网络异常 |
| 多标签页 A 退出、B 继续操作 | B 下一次请求 401 `revoked` | 同到期处理 |
| `restoreSession` 启动校验 401 | 返回 401 `SESSION_EXPIRED`/`UNAUTHORIZED` | 清本地会话并跳登录（带 `reason`），不保留半登录态 |
| 本地 `expiresAt` 已过但服务端未到期（时钟偏差） | 以服务端为准 | 本地按 `expiresAt` 拦截时提示重新登录；登录后以新 `expires_at` 覆盖 |
| `me` 的会话行缺失（并发撤销） | 401 `SESSION_EXPIRED`（`revoked`） | 同到期处理 |

#### 43.2.9 对现有调用方的影响

- 所有 `/admin/*` 调用方：`code` 不变（仍 `SESSION_EXPIRED`），仅 `message` 更精确、新增可选 `details`；按 `code` 判断的调用方零改动。
- 既有测试：`settings_tests.rs` 闲置用例与 `infra` 单元测试需按 §43.2.6 改写；`user_tests.rs`/C 端会话测试不受影响。
- 行为变化：30 分钟闲置不再失效（安全权衡见交互稿 2.2：共享电脑风险上升，由敏感操作二次校验 Q7 与离场退出补偿）；写放大下降（每次请求少一次节流 UPDATE）。
- 兼容性：前端未升级时仍可正常工作（`me` 多字段被忽略；旧文案仍显示「30 分钟」直到 04 更新）。

#### 43.2.10 回滚方式

- 代码回滚：恢复 `SESSION_IDLE_MINUTES`、`admin_session_expired` 闲置分支与 `ADMIN_SESSION_TOUCH_SQL` 调用、`session_expired()` 原消息与 `me` 去字段（无 DDL、无数据变更，纯代码 revert）。
- **回滚注意**：停用闲置期间 `last_seen_at` 停留在登录时刻；回滚后旧会话会被立即判为闲置失效。若需平滑回滚，回滚前执行一次 `UPDATE admin_session SET last_seen_at = now() WHERE revoked_at IS NULL AND expires_at > now();`（或接受一次全员重新登录）。
- 前端文案与 `me.expires_at` 可独立回滚（后端字段附加，旧前端忽略）。

### 43.3 契约二：公开品牌接口 `GET /api/brand`

#### 43.3.1 签名与字段

- 方法/路径：`GET /api/brand`（新增，挂在 `crates/api/src/routes.rs` 公开区，与 `/api/shop`、`/api/nav` 同段）。选 `/api` 而非 `/admin/*`：① 保持「所有 `/admin/*`（除登录）必须 Bearer」不变式；② `admin-web/vite.config.ts` 已代理 `/api`，开发/预览零配置改动；③ 与小程序公开店铺接口同命名空间。
- 鉴权：**匿名公开**，不解析/不要求 `Authorization`；即使携带无效或过期 Bearer 也按匿名 200 处理（不返回 401，不触发会话校验）；不写 `operation_log`。
- 响应 200（结构与既有 `BrandView` 完全一致，前端可复用 `normalizeBrandPayload`）：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `configured` | boolean | `shop_profile` 存在且 `name` trim 后非空为 `true`；无记录或店铺名为空为 `false`（与 `GET /admin/brand` 同口径，不自动初始化 `shop_profile`） |
| `name` | string \| null | 店铺名称（已 trim）；未配置为 `null` |
| `logo_url` | string \| null | 已保存的店铺 Logo 地址（经出口 URL 策略映射）；未设置/空白为 `null` |

- 不返回：`intro`、`service_phone`、`business_hours`、`logo_asset_id`、`updated_by`、`updated_at`、任何管理员/操作人/账号/会话字段；响应不设 Cookie。

#### 43.3.2 请求/响应样例

```http
GET /api/brand HTTP/1.1
Accept: application/json
```

已配置店铺名与 Logo（200，`Cache-Control: public, max-age=60`）：

```json
{ "configured": true, "name": "HOPE 严选", "logo_url": "https://cdn.example.com/assets/brand/logo.png" }
```

已配置店铺名、未设置 Logo（200）：

```json
{ "configured": true, "name": "HOPE 严选", "logo_url": null }
```

未配置（无 `shop_profile` 记录或店铺名为空，200）：

```json
{ "configured": false, "name": null, "logo_url": null }
```

#### 43.3.3 回退约定（服务端只给事实，前端负责回退）

- **服务端不返回回退图地址**：`logo_url=null` 即「未配置 Logo」，服务端不拼 `aiton.png` 或任何默认图 URL，避免把默认标记写进品牌配置口径。
- **前端回退**（04，见交互稿 2.1）：① 品牌标记：`logo_url` 为空 → 用随包资源 `admin-web/public/brand/brand-mark-180.png`（`aiton.png` 加工的品牌标记）；`logo_url` 非空但 `img @error`（404/网络/格式错误）→ 同样切回该资源，不显示破图；② 品牌名称：`name` 为空 → 显示 `HOPE 商城`（待 Q2 最终确认）；③ 接口失败/超时（8 秒）/非 200/非 JSON/字段缺失 → 回退 `brand-mark-180.png` + `HOPE 商城`，不弹错误条、不阻塞登录提交；加载中先显示回退资源再原地替换，不闪骨架、不改布局尺寸。
- 回退资源与登录页同源打包，不依赖 OSS 或接口可用性（接口整体不可用时仍可完整展示品牌区）。

#### 43.3.4 权限码与不暴露边界

- 无权限码（匿名公开接口，不进入 `PERMISSION_CATALOG`，不新增权限码，不改角色种子）。
- 不暴露管理员信息：响应仅 3 个店铺展示字段；不返回 `logo_asset_id`、店铺联系信息、操作人 ID/姓名、任何会话/账号信息；不因携带任意 Bearer 而返回登录态信息；不写审计日志（仅匿名限流 `tracing::warn!`，不含 token/账号）。
- 既有 `GET /admin/brand` 保持原样（需登录、任意已登录后台账号可读、不依赖 `decoration:read`）；`GET /api/shop` 保持原样（公开返回店铺全量字段，供小程序用），不改为品牌接口、不删字段。

#### 43.3.5 缓存策略

- 服务端：复用装修模块现有 `DecorationCache`（`crates/domain/src/decoration.rs:171`；Redis 配置时走 `RedisCache`，未配置时 `cache_from_env` 返回 `NoopCache` 退化直查 DB，与 `KEY_SHOP` 一致；测试可用 `MemoryCache`）。新增缓存键 `brand:public`（与 `deco:*` 同库），TTL **60 秒**；缓存的是**未做图片出口映射的原始 `BrandView`**，每次响应再按当前请求主体调用 `ImageUrlPolicy::map_brand`（`crates/infra/src/image_url.rs:978-980`），避免把按主体分桶的 URL 固化进缓存。读缓存失败/反序列化失败只告警并回源 DB（沿用 `cache_get_json` 口径）。
- 失效：`update_shop` 成功后与 `KEY_SHOP` 一起 `cache_invalidate(&[KEY_SHOP, "brand:public"])`（`crates/infra/src/decoration/service.rs:2577`），Redis 模式下保存后立即生效；多实例共享 Redis 即时一致；`NoopCache` 下无缓存即无失效问题。
- HTTP 缓存：200 响应加 `Cache-Control: public, max-age=60`（无 `ETag`/`Last-Modified` 需求）；429/500 响应加 `Cache-Control: no-store`。
- 说明：品牌数据非敏感且变化低频；60 秒 TTL 保证保存店铺信息后（Redis 模式）立即可见、无 Redis 时直查 DB 也无需失效。

#### 43.3.6 限流

- 维度：按客户端 IP（复用 `RequestMeta.ip`，已按 `X-Forwarded-For` 首项 → `X-Real-IP` → socket 地址解析，见 `crates/api/src/auth.rs:264-331`），进程内滑动窗口 **120 次 / 60 秒**；实现沿用既有 `CART_RATE_LIMITED`/`PAYMENT_QUERY_RATE_LIMITED` 的进程内滑动窗口模式（不引入 Redis 限流组件；多实例各自计数，与既有口径一致）。
- 超限返回 **429 `BRAND_RATE_LIMITED`**，`details: { "limit": 120, "window_secs": 60 }`，响应头 `Retry-After: 60`，中文消息「请求过于频繁，请稍后重试」。限流在缓存读取之前执行（命中缓存同样计数）；被限流不写库、不写操作日志，仅 `tracing::warn!(ip, "brand rate limited")`（不记录其他头信息）。
- 前端对 429 与 500 一视同仁：直接使用回退品牌，不重试、不弹错（登录页刷新即恢复）。

#### 43.3.7 错误码与中文消息

| HTTP | code | 中文消息 | 场景 | 备注 |
| --- | --- | --- | --- | --- |
| 200 | — | — | 已配置 / 未配置均 200（未配置用 `configured=false` 标记） | 与 `/admin/brand` 一致 |
| 429 | `BRAND_RATE_LIMITED` | `请求过于频繁，请稍后重试` | 单 IP 超 120 次/60 秒 | **新增错误码（本次唯一新增）**；`details.limit/window_secs`；`Retry-After: 60` |
| 500 | `INTERNAL_ERROR` | `数据库操作失败` | DB 异常（`AppError::internal` 既有口径） | 前端回退，不暴露 SQL/表名 |
| 503 | — | — | 无（Redis 不可用时缓存降级直查 DB，不返回 503） | — |
| 401/403 | — | — | 不适用（匿名公开，不鉴权、不校验 Bearer） | — |

#### 43.3.8 现有代码点核对

| 位置 | 现状 | 本次改动 |
| --- | --- | --- |
| `crates/api/src/routes.rs:531` | `GET /admin/brand` → `deco_admin::get_brand`（`Principal` 需登录） | 新增 `GET /api/brand` → 新 handler（无 `Principal` 提取器）；原路由不动 |
| `crates/api/src/decoration/admin.rs:313-326` | 已登录可读，`gray_subject(Some(operator_id))` + `map_brand` | 不改；公开 handler 复用 `state.decoration.get_brand()` 或新增带缓存的 `get_public_brand()` |
| `crates/infra/src/decoration/service.rs:2441-2464` | `get_brand()` 直查 `shop_profile`，不自动初始化，`configured = !name.is_empty()` | 新增 `get_public_brand()`：先读 `DecorationCache("brand:public")`，未命中查 `get_brand()` 后写缓存 60 秒（原始视图）；`update_shop`（`:2577`）失效列表加 `brand:public` |
| `crates/domain/src/decoration.rs:1859-1866` | `BrandView{configured,name,logo_url}` | 复用，不新增响应类型 |
| `crates/api/src/decoration/mp.rs:45-56`、`crates/domain/src/decoration.rs:2003-2012` | `/api/shop` 公开返回 `MpShopResponse`（含 intro/phone/hours，走 `KEY_SHOP` 缓存 300 秒） | 不改（小程序继续用）；公开品牌接口独立 60 秒缓存，不读 `KEY_SHOP`（避免带出多余字段） |
| `crates/api/src/image_urls.rs:18-35,60-73` | `gray_subject` 匿名退化为 `ip:{ip}` / `"anonymous"`；`map_json` | 公开 handler 用 `gray_subject(&headers, None, None)` + `ImageUrlPolicy::map_brand`，与 `/api/shop` 同策略 |
| 限流参照 | `crates/infra/src/cart/service.rs:112-118`（`CART_RATE_LIMITED`）、`crates/infra/src/order/payment.rs:27-92`（滑动窗口） | 新增进程内 IP 滑动窗口（120/60s），不共用购物车/查单桶 |
| 前端 | `admin-web/src/api/brand.ts:4,25-37`、`stores/brand.ts`、`App.vue:312-319,339-341`、`views/LoginView.vue:109-115` | 04 新增未登录读取 `/api/brand` 路径（复用 `normalizeBrandPayload`/`fetchShopBrand` 的无 auth 版本或加参数），登录页渲染 Logo/名称与回退；已登录侧栏继续走 `/admin/brand`（见 §43.8 取舍 1） |

#### 43.3.9 空态与异常态

| 场景 | 服务端 | 前端展示 |
| --- | --- | --- |
| 未配置（无 `shop_profile` 或店铺名为空） | 200 `{configured:false,name:null,logo_url:null}` | 回退标记 + `HOPE 商城` |
| 仅配置店铺名 | 200 `{configured:true,name:"…",logo_url:null}` | 回退标记 + 店铺名 |
| 已配置 Logo + 店铺名 | 200 | 配置 Logo + 店铺名；Logo `@error` 切回退 |
| 限流 429 | 429 `BRAND_RATE_LIMITED` + `Retry-After` | 静默回退，不弹错、不重试 |
| DB 异常 500 / 超时（8s）/ 非 JSON | 500 `INTERNAL_ERROR` | 静默回退，登录表单不受影响 |
| Redis 不可用 | 缓存降级直查 DB，仍 200 | 无感 |
| 携带过期/无效 Bearer | 忽略，按匿名 200 | 无感（不触发 401 跳转） |

#### 43.3.10 对现有调用方的影响

- 纯新增路由与缓存键，不改 `/admin/brand`、`/api/shop`、`/api/nav` 等既有接口的入参、出参、缓存与权限。
- 新增每实例 IP 滑动窗口与一次 Redis `GET`（或 DB 查询）；对既有接口无限流/连接池影响（缓存命中不占 DB 连接）。
- `admin-web` 登录页从静态 `HP` 改为读取品牌（04 实施）；已登录侧栏品牌逻辑不变。

#### 43.3.11 回滚方式

- 后端：删除 `GET /api/brand` 路由、handler、`get_public_brand()` 与 `brand:public` 失效项（无 DDL、无数据变更）；前端登录页回退到静态品牌区或内置回退资源即可，不依赖该接口。

### 43.4 契约三：商品查询扩展 `GET /admin/products`

#### 43.4.1 接口签名与参数

既有接口 `GET /admin/products`（`crates/api/src/product/admin.rs:113-126` → `ProductService::list_products_admin`），**扩展查询参数与响应字段，不新增路径、不改写接口、不落 DDL**。

| 参数 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `keyword` / `name` / `spu_code` | string | 否 | 既有；`keyword` 匹配 `p.name` 或 `p.spu_code`（`ILIKE`，`%/_/!` 已转义） |
| `category_id` | i64 | 否 | 既有；二级分类精确匹配 `p.category_id = ?` |
| **`parent_category_id`** | i64 | 否 | **新增**；一级分类筛选，等价于 `p.category_id IN (SELECT c.id FROM category c WHERE c.parent_id = ? AND c.level = 2 AND c.deleted_at IS NULL)`；参数须为存在、未软删、`level=1` 的分类，否则 400。与 `category_id` 同时传时按 AND 组合（非父子关系则空结果） |
| `status` | string | 否 | 既有；`draft`/`on_sale`/`off_sale`，空串视为不筛选；其他值 400 |
| **`only_sellable`** | `true`/`false` | 否 | **新增**；默认 `false`。`true` 时追加 `p.status = 'on_sale' AND p.deleted_at IS NULL AND EXISTS (SELECT 1 FROM sku s JOIN inventory_balance b ON b.sku_id = s.id WHERE s.product_id = p.id AND s.deleted_at IS NULL AND b.on_hand - b.locked > 0)`，与既有 `GET /admin/marketing/exchange-goods/products`（`crates/infra/src/marketing/exchange.rs:90-97`）同口径（不要求 `price_cents` 非空）；若同时传 `status` 且非 `on_sale` → 400；非 `true`/`false` → 400 |
| **`ids`** | 逗号分隔正整数 | 否 | **新增**；按 ID 批量补齐（选择器初始已选回显、广告编辑回填），最多 **50** 个（去重保留首次出现顺序）；空白忽略；非正整数/超 50 个 → 400。**`ids` 存在时进入批量模式**：忽略 `keyword/name/spu_code/category_id/parent_category_id/status/only_sellable/updated_from/updated_to/deleted/page/page_size`，只返回未软删商品（含 `off_sale`/`draft`，便于回显已下架/草稿已选项），**按请求 `ids` 顺序**返回；响应 `page=1`、`page_size=items.length`、`total=items.length`、`has_more=false`；不存在或已软删的 ID 不返回（前端按差集显示「已选商品（暂不可用）」） |
| `updated_from` / `updated_to` / `deleted` | 既有 | 否 | 普通模式保持既有语义（`deleted=true` 只看软删；`ids` 模式忽略） |
| `page` / `page_size` | u32 | 否 | 既有；`page` 从 1 开始（`page=0` 400），`page_size` 1–100、默认 20（`normalize_pagination`）；选择器传 `page_size=8`（或 8/10/20）即可；越界返回 400 |

排序：普通模式保持既有 `ORDER BY p.updated_at DESC, p.id DESC`（不改现有列表排序，不新增 `sort` 参数）；`ids` 模式按请求顺序。

分页上限：`page_size` 上限 100（既有）；`ids` 批量上限 50（选择器多选上限 30 + 余量；见 §43.8 取舍 5）。

#### 43.4.2 响应字段新增：`spec_summary`

`ProductAdminListResponse.items[]`（`ProductAdminListItem`）新增 `spec_summary: string`（非空）；`ProductAdminDetail` 同步新增同名字段（保持前端 `ProductAdminDetail extends ProductAdminListItem` 类型继承）。其余字段不变。规则（服务端统一函数，广告契约四复用）：

1. 取该商品 `sku.deleted_at IS NULL` 的 SKU，按 `sku.id ASC` 排序，取 `spec_text`（trim）。
2. 0 个 SKU → `"未配置规格"`。
3. 1 个 SKU：`spec_text` 为空或等于 `"默认"` → `"默认规格"`；否则 `"1 个规格：{spec_text}"`。
4. n≥2：`"{n} 个规格：{前 3 个 spec_text 以 " / " 连接}"`；`n > 3` 末尾追加 `" 等"`；空 `spec_text` 以 `"默认"` 参与拼接。
5. 结果按字符数（Unicode char，非字节）上限 **60**：超过时截断为 59 字符 + `"…"`。
6. 示例：`"默认规格"`；`"未配置规格"`；`"1 个规格：红 / M"`；`"3 个规格：S / M / L"`；`"4 个规格：S / M / L / XL 等"`。

取数约束：现有列表已在 `catalog.rs:1406-1420` 一次性查询本页全部商品的未删 SKU（只取 `id, product_id`），扩展为同时取 `spec_text` 即可在 Rust 侧按商品分组计算，**不新增 SQL、不产生 N+1**；`spec_summary` 以实际未删 SKU 行为准（不以冗余列 `product.sku_count` 为准）。`ProductAdminDetail` 侧直接用已加载的 `skus`（`spec_text`）计算，无额外查询。

#### 43.4.3 请求/响应样例

普通筛选（选择器点一级分类「服饰」+ 仅可售 + 第 1 页 8 条）：

```http
GET /admin/products?parent_category_id=2&status=on_sale&only_sellable=true&keyword=%E9%92%88%E7%BB%87&page=1&page_size=8
Authorization: Bearer <token>
```

```json
{
  "items": [
    {
      "id": 123,
      "spu_code": "SPU-20270102-001",
      "name": "轻盈羊毛针织开衫",
      "category_id": 21,
      "category_name": "针织衫",
      "status": "on_sale",
      "main_image_url": "https://cdn.example.com/assets/products/123.jpg",
      "main_image_asset_id": 501,
      "exclude_member_discount": false,
      "purchase_limit": 0,
      "price_min_cents": 29900,
      "price_max_cents": 39900,
      "price_display": "¥299.00–¥399.00",
      "sku_count": 3,
      "spec_summary": "3 个规格：S / M / L",
      "stock_total": 42,
      "inventory_connected": true,
      "sold_out": false,
      "scheduled_action": null,
      "scheduled_at": null,
      "schedule_failed": false,
      "schedule_fail_reason": null,
      "published_at": "2027-01-01T10:00:00+08:00",
      "off_shelf_at": null,
      "version": 3,
      "deleted_at": null,
      "created_at": "2027-01-01T09:00:00+08:00",
      "created_by": 12,
      "updated_at": "2027-01-02T09:00:00+08:00",
      "updated_by": 12
    }
  ],
  "page": 1,
  "page_size": 8,
  "total": 1,
  "has_more": false
}
```

按 ID 批量补齐（选择器已选 `[25, 3, 12]`，其中 3 已软删）：

```http
GET /admin/products?ids=25,3,12
```

```json
{
  "items": [
    { "id": 25, "name": "纯棉基础 T 恤", "status": "off_sale", "spec_summary": "默认规格", "price_min_cents": 9900, "price_max_cents": 9900, "main_image_url": null, "spu_code": "SPU-20261230-008", "category_id": 22, "category_name": "T 恤", "version": 2 },
    { "id": 12, "name": "轻盈羊毛针织开衫", "status": "on_sale", "spec_summary": "3 个规格：S / M / L", "price_min_cents": 29900, "price_max_cents": 39900, "main_image_url": "https://cdn.example.com/assets/products/12.jpg", "spu_code": "SPU-20270101-001", "category_id": 21, "category_name": "针织衫", "version": 3 }
  ],
  "page": 1,
  "page_size": 2,
  "total": 2,
  "has_more": false
}
```

（样例中 `items` 仅节选关键字段，实际返回完整 `ProductAdminListItem` 全部字段；顺序与请求 `25,3,12` 一致，`3` 缺失由前端按差集判定为不可用。）

#### 43.4.4 错误码与中文消息

| HTTP | code | 中文消息 | `field` | 场景 |
| --- | --- | --- | --- | --- |
| 400 | `VALIDATION_ERROR` | `parent_category_id 需为一级分类` | `parent_category_id` | 传入的是二级分类或非正数 |
| 400 | `VALIDATION_ERROR` | `一级分类不存在或已删除` | `parent_category_id` | 分类不存在/已软删 |
| 400 | `VALIDATION_ERROR` | `only_sellable 只能为 true 或 false` | `only_sellable` | 非布尔字符串 |
| 400 | `VALIDATION_ERROR` | `only_sellable=true 时 status 只能为 on_sale 或省略` | `status` | 冲突组合 |
| 400 | `VALIDATION_ERROR` | `ids 需为逗号分隔的正整数，最多 50 个` | `ids` | 非法片段/重复后超 50/非正数 |
| 400 | `VALIDATION_ERROR` | `status 只能为 draft / on_sale / off_sale` | `status` | 既有消息（`catalog.rs:1347-1352`） |
| 400 | `VALIDATION_ERROR` | `页码需从 1 开始` / `每页条数需为 1–100` | `page` / `page_size` | 既有（`service.rs:444-458`） |
| 401 | `UNAUTHORIZED` / `SESSION_EXPIRED` | 既有消息 | — | 未登录/会话失效（契约一） |
| 403 | `PASSWORD_CHANGE_REQUIRED` | `首次登录需先修改密码` | — | 全局限制；本接口不产生 `FORBIDDEN` |
| 500 | `INTERNAL_ERROR` | `数据库操作失败` | — | DB 异常 |

#### 43.4.5 权限复用

- 复用现有 `GET /admin/products` 的**「已认证」读口径**（路由只要求 `Principal`，不调用 `principal.require`；`crates/api/src/product/admin.rs:113-126`），写操作仍 `product:write`/`product:schedule`。`PERMISSION_CATALOG` 中不存在 `product:read`（仅 `product:menu`/`product:write`/`product:schedule`），**不新增权限码、不改种子**。
- 原兑换商品接口 `GET /admin/marketing/exchange-goods/products` 要求 `marketing:read`；统一到 `/admin/products` 后任何已登录后台账号均可读商品列表——这与商品管理/装修既有权限一致（`/admin/categories`、`/admin/products` 均登录即读），未扩大既有读边界。若负责人坚持营销角色最小权限，备选为新增 `product:read` 并授权既有角色（见 §43.8 取舍 8，不推荐）。
- 前端 `api/client.ts:63-65` 对 `GET /admin/products` 的 `inferRequiredPermission` 返回 `undefined`，不触发 403 跳转，无需改。

#### 43.4.6 现有代码点核对

| 位置 | 现状 | 本次改动 |
| --- | --- | --- |
| `crates/domain/src/product/dto.rs:310-332` `AdminProductQuery` | 无 `parent_category_id/only_sellable/ids` | 新增 3 个可选字段（`ids` 建议按 `Option<String>` 接收后手动解析，保证错误体为 JSON `VALIDATION_ERROR`） |
| 同文件 `:225-262` `ProductAdminListItem`、`:264-308` `ProductAdminDetail` | 无 `spec_summary` | 各加 `spec_summary: String` |
| `crates/infra/src/product/catalog.rs:1293-1362` `push_admin_filters` | `category_id` 精确匹配（`:1338-1339`）；`status` 校验（`:1347`） | 新增 `parent_category_id`（子查询 + 一级校验）、`only_sellable`（EXISTS + 冲突校验）、`ids` 批量分支（独立路径，不走 `push_admin_filters`） |
| 同文件 `:1364-1476` `list_products_admin` | `updated_at DESC, id DESC`；`:1406-1420` 查本页 SKU `id, product_id` | `ids` 分支按请求顺序回表；SKU 查询多取 `spec_text` 并计算 `spec_summary`；其余不变 |
| `crates/infra/src/product/service.rs:444-458` `normalize_pagination` | `page>=1`、`page_size` 1–100 | 复用；`ids` 模式不调用 |
| `crates/api/src/product/admin.rs:113-126` `list_products` | 登录即可读，`map_product_admin_list` 做图片出口映射 | 不改权限；响应映射只处理 `main_image_url`，`spec_summary` 透传 |
| `crates/infra/src/product/category.rs:108-136` `list_categories_admin` | 返回扁平列表（一级后紧跟其二级，含 `level/parent_id/status/product_count`，含停用分类） | 不改；选择器分类树直接复用 `GET /admin/categories`（登录即读） |
| `crates/infra/src/product/service.rs:520-547` | 商品只能挂未删、启用的二级分类 | 作为 `parent_category_id` 口径依据（未删二级必有所属一级；一级删除被 `category.rs:406-441` 的 `CATEGORY_HAS_CHILDREN` 阻断） |
| `crates/infra/src/marketing/exchange.rs:90-97,408-465` | `EXCHANGE_PRODUCT_OPTION_WHERE` 仅上架 + 未删 + 有可售 SKU | `only_sellable=true` 与其口径一致（并额外要求 `p.status='on_sale'`）；旧接口保留不删 |
| `crates/api/tests/*` 既有商品列表测试 | 断言既有字段与排序 | 附加字段不破坏；新增参数/字段需补测试（见 §43.6） |
| 前端 | `admin-web/src/api/types.ts:114-144,162-168`、`api/endpoints.ts:52-54`、`api/client.ts:128-134` | TS `ProductAdminListItem` 加 `spec_summary?: string`（或必填）；`api.products` 查询对象支持 `ids` 字符串（`apiRequest` 用 `String(value)` 序列化，逗号数组可用 `ids: ids.join(',')`） |

#### 43.4.7 空态与异常态

| 场景 | 服务端 | 前端选择器表现 |
| --- | --- | --- |
| 分类筛选无商品 / 关键词无结果 | 200 `items:[]`、`total:0`、`has_more:false` | 空态「没有找到符合条件的商品」+ 清除筛选 |
| `only_sellable=true` 但无 `inventory_balance` 行或可售为 0 | 200 空结果（SQL 口径，与兑换接口一致） | 同无结果 |
| `parent_category_id` 不存在/已删/二级 | 400 `VALIDATION_ERROR` | 分类树来自 `/admin/categories`，正常不会触发；就地错误 + 重试 |
| `ids` 全部不存在或已软删 | 200 `items:[]`、`total:0` | 已选条显示「已选商品（暂不可用）」并允许移除 |
| `ids` 部分缺失 | 200 仅返回存在项（按请求顺序） | 缺失项显示不可用占位，不静默丢弃顺序 |
| 页码超过总页数 | 200 `items:[]`、`total>0` | 自动回退最后一页重查一次（交互稿 2.8.5） |
| 未登录/会话到期 | 401（契约一） | 全局跳登录 |
| 无网络/500 | — | 列表区「商品加载失败」+ 重试，保留筛选与已选区 |

#### 43.4.8 对现有调用方的影响

- `admin-web` 商品列表页（`ProductListView.vue`）等既有 `GET /admin/products` 调用：不传新参数时行为、排序、分页、总数字段与现状完全一致；响应多 `spec_summary` 字段，旧前端忽略。
- 既有测试：如断言响应键集精确相等需补 `spec_summary`；其余不变。
- 既有兑换商品接口 `/admin/marketing/exchange-goods/products` 与 `/skus` 保留兼容（旧弹窗未替换前仍可用）；新兑换弹窗改走统一选择器（`/admin/products?only_sellable=true` + 既有 `/skus` 接口），旧接口下线另行确认（§43.8 取舍 6）。
- 性能：普通模式仅 SKU 查询多取一列 `spec_text`；`only_sellable` 的 EXISTS 走 `idx_sku_product(product_id, deleted_at)` 与 `inventory_balance` 主键，无新增索引需求（08 可用 EXPLAIN 复核）；`ids` 模式主键点查 + `product_id = ANY`，上限 50。

#### 43.4.9 回滚方式

- 代码回滚：移除 3 个查询参数、`spec_summary` 字段与相关校验（无 DDL、无数据变更，纯代码 revert）。
- 前端需同步回退或按缺失兜底（`spec_summary` 缺失显示 `—`）；旧兑换接口在回滚期间保持可用，不受影响。

### 43.5 契约四：广告列表补商品展示字段

#### 43.5.1 接口签名与新增字段

扩展既有后台广告接口的响应（路径、请求体、权限、分页均不变）：

- `GET /admin/marketing/ads`（列表，`marketing:read`）
- `POST /admin/marketing/ads`、`PATCH /admin/marketing/ads/{id}`、`POST /admin/marketing/ads/{id}/enable`、`POST /admin/marketing/ads/{id}/disable`（单条响应，`marketing:config`）

`AdItem`（`crates/domain/src/marketing.rs:1036-1053`）新增**可选字段** `jump_target_product`：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `jump_target_product` | object \| 缺省 | 仅后台接口且 `jump_type == "product"` 时返回；其他 `jump_type` 与 MP `/api/popup-ad` 响应中**不出现该键**（`skip_serializing_if = "Option::is_none"`） |
| `jump_target_product.available` | boolean | 商品存在、未软删且 `status == 'on_sale'` 为 `true`（与 `ads.rs:452-504` `jump_target_alive` 展示有效性同口径，不看库存）；`off_sale`/`draft`/已软删/不存在为 `false` |
| `jump_target_product.name` | string \| null | 商品名称；已软删或不存在为 `null` |
| `jump_target_product.price_min_cents` | i32 \| null | `product.price_min_cents`；未定价/缺失为 `null` |
| `jump_target_product.price_max_cents` | i32 \| null | `product.price_max_cents`；未定价/缺失为 `null` |
| `jump_target_product.spec_summary` | string \| null | 复用契约三 §43.4.2 同口径计算（服务端共用函数，非 HTTP 调用）；已软删或不存在为 `null` |

`jump_target`（字符串 ID）**原样保留**，保存请求字段不变（`jump_type: "product"`, `jump_target: String(id)`）；响应不新增 `product_id`/`spu_code` 等内部编号字段（超管「技术详情」由前端用 `jump_target` 调 `GET /admin/products/{id}` 或选择器项获取）。

#### 43.5.2 缺失商品时的表现

| 商品状态 | `available` | `name` / `price_*` / `spec_summary` | 前端展示（04） |
| --- | --- | --- | --- |
| 存在且 `on_sale` 未删 | `true` | 按库值返回 | 列表 `商品 · {name}`；编辑摘要卡正常展示名称/价格/规格 |
| 存在但 `off_sale` 或 `draft` | `false` | 按库值返回（可得字段） | 列表 `商品 · {name}`（可加失效标识）；编辑摘要卡展示名称/价格/规格 + amber 提示「该商品当前不可售，保存后广告将无法展示，建议重新选择」，保留 `jump_target` 不静默清空 |
| 已软删（`deleted_at IS NOT NULL`） | `false` | 全部 `null` | 列表 `商品 · 已失效`（非超管不显示编号）；编辑摘要卡显示「已失效」+「更换商品」 |
| 不存在 / `jump_target` 非正整数脏数据 | `false` | 全部 `null` | 同已失效 |
| `jump_type` 为 `category`/`page` | — | 不返回 `jump_target_product` 键 | 保持现状（手填编号） |

#### 43.5.3 请求/响应样例

```http
GET /admin/marketing/ads?page=1&page_size=20
Authorization: Bearer <token>
```

```json
{
  "items": [
    {
      "id": 7,
      "title": "新年特惠",
      "image_url": "https://cdn.example.com/assets/ads/7.jpg",
      "asset_id": 21,
      "jump_type": "product",
      "jump_target": "123",
      "start_at": "2027-01-01T00:00:00+08:00",
      "end_at": "2027-01-31T23:59:59+08:00",
      "priority": 10,
      "status": "enabled",
      "created_at": "2027-01-02T10:00:00+08:00",
      "updated_at": "2027-01-02T10:00:00+08:00",
      "jump_target_product": {
        "available": true,
        "name": "轻盈羊毛针织开衫",
        "price_min_cents": 29900,
        "price_max_cents": 39900,
        "spec_summary": "3 个规格：S / M / L"
      }
    },
    {
      "id": 8,
      "title": "旧活动",
      "image_url": "https://cdn.example.com/assets/ads/8.jpg",
      "asset_id": 22,
      "jump_type": "product",
      "jump_target": "999",
      "start_at": null,
      "end_at": null,
      "priority": 0,
      "status": "disabled",
      "created_at": "2026-12-20T10:00:00+08:00",
      "updated_at": "2026-12-20T10:00:00+08:00",
      "jump_target_product": {
        "available": false,
        "name": null,
        "price_min_cents": null,
        "price_max_cents": null,
        "spec_summary": null
      }
    },
    {
      "id": 9,
      "title": "首页入口",
      "image_url": "https://cdn.example.com/assets/ads/9.jpg",
      "asset_id": 23,
      "jump_type": "page",
      "jump_target": "home",
      "start_at": null,
      "end_at": null,
      "priority": 5,
      "status": "enabled",
      "created_at": "2026-12-28T10:00:00+08:00",
      "updated_at": "2026-12-28T10:00:00+08:00"
    }
  ],
  "total": 3,
  "page": 1,
  "page_size": 20,
  "has_more": false
}
```

#### 43.5.4 取数与实现约束

- 列表（最多 `page_size ≤ 100` 行）：先按现有查询取本页 `ad_config`，收集 `jump_type='product'` 且 `jump_target` 可解析为正整数的商品 ID 去重集合，执行至多 2 条批量查询：① `SELECT id, name, status, deleted_at, price_min_cents, price_max_cents FROM product WHERE id = ANY($1)`；② `SELECT product_id, spec_text FROM sku WHERE product_id = ANY($1) AND deleted_at IS NULL ORDER BY product_id, id`（计算 `spec_summary`，规则同 §43.4.2）；无 N+1、与分页无耦合。商品集合为空时 0 条额外查询。
- 单条响应（create/update/enable/disable）：对返回的 `AdItem` 按同一函数补齐（仅 `jump_type='product'` 时 1–2 条主键/`ANY` 查询）。
- 商品查询异常：整个请求返回 500 `INTERNAL_ERROR`（不降级省略字段，避免前端把查询失败误判为「商品已失效」）。
- MP `/api/popup-ad`（`PopupAdResponse.ad: Option<AdItem>`）：`jump_target_product` 恒为 `None` 且不序列化，**响应 JSON 与现状逐字节一致**；`ad_display`/展示逻辑不变。
- `ImageUrlPolicy::map_ads/map_ad_item`（`crates/infra/src/image_url.rs:1042-1056`）只映射 `image_url`，新增字段无图片地址，不受影响。

#### 43.5.5 错误码与中文消息

无新增错误码；列表与单条接口沿用既有错误：

| HTTP | code | 中文消息 | 场景 |
| --- | --- | --- | --- |
| 400 | `VALIDATION_ERROR` | `状态仅支持 enabled / disabled`（`field=status`） | 列表 `status` 过滤值非法（`exchange.rs:1192-1201`） |
| 400 | `VALIDATION_ERROR` | `跳转目标必须为正整数 ID` 等既有校验 | 写接口 `jump_type/jump_target/title/asset_id/end_at/priority`（`marketing.rs:1115-1179`） |
| 401 | `UNAUTHORIZED` / `SESSION_EXPIRED` | 既有消息 | 未登录/会话失效 |
| 403 | `FORBIDDEN` | `无权限执行该操作` | 缺 `marketing:read`（列表）或 `marketing:config`（写）；按既有规则落失败操作日志 |
| 404 | `AD_NOT_FOUND` | `弹窗广告不存在` | `PATCH/enable/disable` 目标不存在 |
| 500 | `INTERNAL_ERROR` | `数据库操作失败` | DB/商品补齐查询异常 |

#### 43.5.6 权限与分页影响

- 权限：完全复用 `marketing:read`（列表）与 `marketing:config`（写），**不新增权限码**；新增字段仅商品展示信息（名称、区间价、规格摘要、是否可售），不含内部编号/SPU；`jump_target` 为既有字段，前端对非超管不渲染编号。
- 分页：过滤（`keyword` 匹配 `ad_config.title`、`status`）、排序（`priority DESC, id DESC`）、总数与 `page/page_size`（clamp 1–100、默认 20）**均不变**；补齐字段与分页条件无关，单页额外查询固定 ≤2 条。

#### 43.5.7 现有代码点核对

| 位置 | 现状 | 本次改动 |
| --- | --- | --- |
| `crates/domain/src/marketing.rs:1036-1053` `AdItem` | 无商品展示字段 | 新增 `#[serde(skip_serializing_if = "Option::is_none")] jump_target_product: Option<AdJumpProductView>` 与视图结构 `AdJumpProductView{available,name,price_min_cents,price_max_cents,spec_summary}` |
| `crates/infra/src/marketing/model.rs:506-523` `AdConfigRow::into_item` | 直接构造 `AdItem` | `into_item` 置 `jump_target_product: None`（MP 与未补齐路径）；后台路径由 `MarketingService` 用批量函数回填 |
| `crates/infra/src/marketing/ads.rs:27-73` `admin_list_ads` | 2 条 SQL（COUNT + 分页），`ORDER BY priority DESC, id DESC`，`normalize_page(…,20,100)` | 分页后批量补齐 `jump_target_product`（≤2 条额外 SQL）；分页/排序/权限不动 |
| 同文件 `:75-160,161-268,269-310` create/update/enable/disable | 返回 `AdConfigRow::into_item()` | 返回前按同一函数补齐（`jump_type='product'`） |
| 同文件 `:452-504` `jump_target_alive` | 小程序弹窗展示校验：`on_sale AND deleted_at IS NULL` | 不改；`available` 与其同口径 |
| `crates/api/src/marketing/admin.rs:386-479` | 各 handler `map_json(..., ImageUrlPolicy::map_ads/map_ad_item)` | 不改权限与映射；响应类型沿用 `AdListResponse`/`AdItem` |
| `crates/api/src/marketing/mp.rs` `/api/popup-ad` | 使用 `AdItem` | 不补齐、不序列化新键，响应不变 |
| 前端 | `admin-web/src/api/marketing.ts:306-319` `AdItem`、`:454-456` `ads/createAd/updateAd`；`views/MarketingAdsView.vue:188` 直接显示 `jump_target` | 04 加 TS 字段 `jump_target_product?: JumpTargetProduct`；列表跳转列与编辑摘要卡改读该对象；保存仍提交 `jump_target: String(id)` |

#### 43.5.8 空态与异常态

| 场景 | 服务端 | 前端展示 |
| --- | --- | --- |
| 无广告 | 200 `items:[]`、`total:0` | 既有列表空态 |
| 商品已下架/草稿 | `available:false` + 可得 name/price/spec | 名称可见 + 失效提示；保存不阻断（由服务端兜底不展示） |
| 商品已软删/不存在 | `available:false` + 其余 `null` | 列表 `商品 · 已失效`；编辑摘要卡「已失效」+ 重新选择 |
| `jump_target` 历史脏值（非正整数） | 同不存在（不报错） | 同已失效 |
| 商品补齐查询失败 | 500 `INTERNAL_ERROR` | 列表错误条 + 重试 |
| 非 `product` 跳转 | 无 `jump_target_product` 键 | 保持手填编号现状 |
| 非超管查看 | 响应含 `jump_target`（既有），不含编号新字段 | 不渲染技术详情与编号 |

#### 43.5.9 对现有调用方的影响

- 小程序 `/api/popup-ad`：响应逐字节不变（新字段不出现）。
- 后台 `MarketingAdsView.vue` 及其他调用方：新字段为附加；`jump_type/jump_target` 语义不变；`create/update/enable/disable` 返回体多一个可选对象，旧前端忽略即可。
- 既有营销测试：如断言广告响应键集精确相等需补可选字段；新增字段需补测试（见 §43.6）。
- 性能：列表单页至多 2 条额外批量查询（`product` 主键/`ANY`、`sku` `idx_sku_product`），无 N+1。

#### 43.5.10 回滚方式

- 代码回滚：移除 `AdJumpProductView`、`AdItem.jump_target_product` 与补齐函数调用（无 DDL、无数据变更，纯代码 revert）；前端回退为逐条 `productDetail` 补齐或显示编号。

### 43.6 实施约束、测试与验收要点（交 07/05）

- **实施文件归属（07，后端）**：`crates/domain/src/settings.rs`、`crates/domain/src/decoration.rs`、`crates/domain/src/product/dto.rs`、`crates/domain/src/marketing.rs`、`crates/infra/src/settings/service.rs`、`crates/infra/src/decoration/service.rs`、`crates/infra/src/product/catalog.rs`、`crates/infra/src/marketing/{ads.rs,model.rs}`、`crates/api/src/{routes.rs,settings.rs,decoration/mp.rs 或新增公开 handler,product/admin.rs,marketing/admin.rs}`（及限流/规格摘要辅助模块）。**不新增迁移、不改 `PERMISSION_CATALOG` 与 `permission` 种子、不改 MP 契约**。04 只写 `admin-web/src`；05 独立复验；06 负责环境/CI。
- **07 建议顺序**：契约一（独立、改动集中）→ 契约三（商品查询，`spec_summary` 函数沉淀）→ 契约四（复用 `spec_summary` 函数）→ 契约二（公开品牌 + 限流/缓存，独立）。
- **测试要点（07 自测，05 复核）**：
  1. 会话：无操作 31 分钟仍 200 且 `last_seen_at` 不更新；8 小时边界（`expires_at` 前 1ms 有效 / 恰好到期 401 `absolute_expired`）；logout/改密/停用 → 401 `revoked` 且 `details.expires_at` 存在；`me` 返回 `expires_at`；C 端 7 天会话回归不受影响；`ADMIN_SESSION_TOUCH_SQL` 不再被调用（可用日志/触发器断言无 `UPDATE admin_session SET last_seen_at`）。
  2. 公开品牌：无 Authorization 200；带过期 Bearer 仍 200 且不含账号信息；未配置/仅名称/已配置 3 种响应；保存店铺信息后（Redis/Memory 缓存）立即读到新值；缓存命中不查 DB（可注入计数或改库后未过 TTL 仍返回缓存值）；429 `BRAND_RATE_LIMITED` 含 `Retry-After`；`/admin/brand` 未登录仍 401；响应键仅 3 个（`configured/name/logo_url`）。
  3. 商品查询：`parent_category_id` 命中该一级下全部二级商品、与 `category_id` AND、非法/二级/已删 400 中文消息；`only_sellable=true` 排除下架/无库存/软删 SKU，与 `exchange-goods/products` 结果集一致；`status=off_sale` + `only_sellable=true` 400；`ids` 保序、去重、忽略其他筛选、排除软删、缺失不返回、超 50/非法 400；`spec_summary` 5 类规则与 60 字截断、空 SKU/默认规格；普通模式排序与分页回归；未登录 401。
  4. 广告列表：product 广告返回 `jump_target_product`（on_sale / off_sale / draft / 软删 / 不存在 / 脏 target 各断言）；非 product 无该键；`/api/popup-ad` 响应不含该键；列表单页只发固定 ≤2 条补齐 SQL（无 N+1，可用 SQL 计数断言）；`create/update/enable/disable` 单条响应同样补齐；权限 403 与失败日志回归；分页/排序/总数回归。
- **文档同步（实施批由 01/07 处理，本稿不改）**：§11.2 L590、§11.4 L662、§24.1（`/admin/brand` 段补一句公开品牌）、§28.1（兑换接口与新选择器关系）、`docs/product/product-09-requirements.md` 会话条目、`QUALITY.md:566`。

### 43.7 给 07 与 04 的开工输入

- **交 07（Rust 后端）**：① 契约一：删 `SESSION_IDLE_MINUTES` 与后台闲置/touch，`admin_session_expired` 改 3 参，`session_expired` 按 `reason` 出消息与 `details`，`me` 补 `expires_at`（按 `session_id` 查），**保留 C 端 `session_last_seen_stale`/`USER_SESSION_TOUCH_SQL`**；② 契约二：`GET /api/brand` 匿名 handler（`get_public_brand` + `DecorationCache("brand:public",60s)` + `update_shop` 失效 + `map_brand`/IP 分桶 + `Cache-Control: public, max-age=60` + 每 IP 120/60s 进程内限流 429 `BRAND_RATE_LIMITED`）；③ 契约三：`AdminProductQuery` 加 `parent_category_id/only_sellable/ids`，`push_admin_filters`/`list_products_admin` 实现校验与过滤、`ids` 保序批量分支，列表与详情加 `spec_summary`（共用纯函数，SKU 查询多取 `spec_text`）；④ 契约四：`AdItem` 加可选 `jump_target_product`，后台列表/单条批量补齐（≤2 条 SQL，MP 不补齐不序列化）；⑤ 全部复用现有权限码与错误码（仅新增 `BRAND_RATE_LIMITED`）；⑥ 不落迁移、不改种子、不改 MP 接口；⑦ 按 §43.6 补测试并执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、定向集成测试（隔离 PostgreSQL），完成后在 TECH 追加实现落点与证据（不改 `PROGRESS.md`）。
- **交 04（admin-web 前端）**：① 契约一：`LoginView.vue` 4 处文案、`App.vue` 401 按 `details.reason` 选文案、`stores/session.ts` `applyMe` 同步 `expires_at` 且 `restoreSession` 401 保留 `details` 并带 `reason=session_expired`；不新增轮询；草稿恢复按 §43.2.7（若 Q6 获批）；② 契约二：`api/brand.ts` 增加公开路径 `/api/brand`（不带 `authHeaders`），登录页无 token 时调用，`normalizeBrandPayload` 复用；未配置/失败/`@error` 回退 `public/brand/brand-mark-180.png` + `HOPE 商城`；已登录侧栏仍走 `/admin/brand`；③ 契约三：`ProductAdminListItem` 加 `spec_summary`，`api.products` 支持 `parent_category_id/only_sellable/ids`；`ProductSelectorDialog` 分类树用 `GET /admin/categories`（一级传 `parent_category_id`、二级传 `category_id`，AND `keyword/status`，`onlySellable` 传 `only_sellable=true`，初始已选缺失用 `ids` 一次补齐）；`status=on_sale` 默认；④ 契约四：`AdItem` 加 `jump_target_product?`，`MarketingAdsView` 列表跳转列读 `jump_target_product.name`（缺失显示「已失效」）、编辑摘要卡读 `name/price_min_cents/price_max_cents/spec_summary` 与 `available`（失效 amber 提示不阻断保存），超管技术详情用 `jump_target` 调 `productDetail`；⑤ 契约未落地前可用 mock 按本文字段开发，不得以「前端拉全量分类再筛」冒充服务端分类筛选；⑥ 文案遵循 §40（不向商户暴露错误码/表名/权限码）。
- **验收对齐（05）**：按 §43.6 断言 + 交互稿 2.1/2.2/2.7/2.8.7 验收要点独立复验；重点复核会话边界（31 分钟/8 小时/停用/改密）、公开品牌未暴露管理员信息与匿名 200、一级分类服务端过滤与总数准确、`ids` 顺序与缺失处理、广告失效商品不静默清空 `jump_target`、MP 弹窗广告响应未变。

### 43.8 待负责人拍板的取舍（含建议）

| # | 取舍 | 选项 A（推荐） | 选项 B | 影响与建议理由 |
| --- | --- | --- | --- | --- |
| 1 | 公开品牌接口路径与回退归属 | `GET /api/brand`，服务端只返 `configured/name/logo_url`，回退资源与回退名由前端负责 | 放宽 `/admin/brand` 匿名；或登录引导接口附带品牌 | A 保持 `/admin/*` 全部鉴权不变式、复用 `/api` 代理与既有 `BrandView` 结构、不扩大登录响应；B 破坏鉴权约定或耦合登录接口。若 Q1 决定品牌改由「平台参数」维护，则需另加字段与保存权限，范围扩大（建议仍沿用 `shop_profile`） |
| 2 | 广告展示字段形态 | 嵌套对象 `jump_target_product{available,name,price_min_cents,price_max_cents,spec_summary}`（仅 product 出现） | 平铺 5 字段 `jump_target_name/jump_target_price_min_cents/.../jump_target_available`（交互稿 2.7 原拟名） | A 语义集中、非 product 与 MP 响应完全不出现、避免 5 个可空平铺键歧义；B 与交互稿字段名一致但需 5 个 `Option` 且易与既有 `jump_target` 混淆。若选 B，04 仅改字段名，其余契约不变 |
| 3 | 401 错误码与文案拆分 | 保留单一 `SESSION_EXPIRED`，用 `details.reason` 区分 `absolute_expired`/`revoked`/`account_disabled`，`message` 按 reason 给两种中文 | 新增 `SESSION_IDLE_...` 或拆分 `SESSION_EXPIRED`/`SESSION_REVOKED` 等码 | A 兼容既有按 `code` 判断的前端与测试、同时满足「到期」与「已失效」两种文案；B 需改前端与全部既有断言，收益低 |
| 4 | 到期未保存草稿是否纳入本次实现（Q6） | 纳入：前端 `sessionStorage` 草稿 + 重登恢复条（仅前端，后端零改动） | 不纳入：本次仅改文案与提示，到期仍丢未保存内容 | 后端契约已约定不存草稿、401 无写入、不自动重放，两种选择后端均无需变更；仅影响 04 工作量与验收项 |
| 5 | `ids` 批量上限与模式语义 | 上限 50（去重后），`ids` 模式忽略其他筛选/分页、只排除软删、按请求顺序返回、缺失不返回 | 上限 100；或 `ids` 仅作附加过滤与 `status` 等 AND | A 匹配选择器上限 30 且一次请求完成回显、语义简单；B 需前端处理分页/缺失混排，复杂且无收益 |
| 6 | 兑换商品旧接口 `/admin/marketing/exchange-goods/products` | 本期保留兼容，新弹窗改走统一选择器；后续单独确认下线 | 本期直接删除/下线 | A 避免影响未替换的旧调用与其他测试；B 需同步改旧调用与测试，风险高。`exchangeGoodsSkus` 继续保留使用 |
| 7 | `only_sellable` 是否要求 SKU 已定价 | 不要求（与兑换接口 `EXCHANGE_PRODUCT_OPTION_WHERE` 一致；未定价显示「未定价」） | 要求 `price_cents IS NOT NULL` | A 与兑换现有口径一致、避免同一商品在两个接口可见性不同；B 会造成兑换可选但选择器不可选的矛盾 |
| 8 | 是否为 `GET /admin/products` 新增 `product:read` 权限码 | 不新增，复用「已认证」读口径（与现状一致） | 新增 `product:read` 并授予既有角色 | A 遵守「复用现有目录不新造」且不改种子/角色；B 需迁移权限种子并回归全部角色权限测试，且兑换弹窗切换后营销角色可能因未授权不可用 |
| 9 | 分类跳转（广告 `jump_type=category`）与品牌名回退 | 按交互稿保持：分类跳转本次不改（Q9 另议）；店铺名空回退 `HOPE 商城`（Q2 确认） | 本次一并做分类选择器 / 改回退名 | 属前端/产品口径，后端契约不阻塞；若分类改选择器需另行扩展契约（本次未含） |

（本稿未执行任何构建、测试或迁移；四项均为纯代码改动设计，回滚均为代码 revert。待 01 汇总拍板并派工后，由 07/04 按 §43.7 实施、05 独立复验。）

### 43.9 实现落点与验证证据（07 后端实施批，2027-01-02）

- **分支与执行环境**：工作树 `C:\My_Project_Leo\TraeStage3\wt\ux8-be`，分支 `feat/ux8-be`（自契约提交 `eb91c4e` 拉出，未改 `local/develop`、未推送/合并其他分支）。本机 `HOPERIGHT`（`leooo`），目标 `aarch64-pc-windows-msvc`（Rust `1.101.0`）；后端测试库为本任务独立 Docker 容器 `ux8-be-pg`（`postgres:17.12`，`127.0.0.1:55461`，库 `ux8_it`，启动参数含 `shared_preload_libraries=pg_stat_statements`、`max_locks_per_transaction=256`、`track_io_timing=on`，并已 `CREATE EXTENSION pg_stat_statements`）。未做任何 DDL/业务表迁移代码改动、未改权限种子、未改现有三张券表、未改 e2e 脚本，回滚为代码 revert。

#### 实际落点（文件与函数）

- **契约一（会话）**：
  - `crates/domain/src/settings.rs`：删 `SESSION_IDLE_MINUTES`；`MeResponse` 增 `expires_at: DateTime<Utc>`（`serde_beijing`，`YYYY-MM-DDTHH:mm:ss+08:00`）。
  - `crates/infra/src/settings/service.rs:366` `session_expired(reason, expires_at)`：输出 `SESSION_EXPIRED`、`details.reason` 与 `details.expires_at`（`format_iso8601_beijing`），消息按 `absolute_expired`（「登录状态已到期，请重新登录」）与其他两类（「登录状态已失效，请重新登录」）区分；`:489` `authenticate_session` 去掉 `last_seen_at` 预取与 `UPDATE` touch，判定顺序 `revoked_at`（`revoked`）→ `expires_at`（`absolute_expired`）→ `status != 1`（`account_disabled`）→ `must_change_password`（403 `PASSWORD_CHANGE_REQUIRED` 不变）；`:952` `me()` 按 `principal.session_id` 主键查 `admin_session.expires_at` 单行返回（行物理缺失返回 `revoked`）；`:2660` `admin_session_expired` 改 3 参 `(revoked_at, expires_at, now)`（`revoked_at.is_some() || now >= expires_at`）；删 `ADMIN_SESSION_TOUCH_SQL`；保留 C 端 `session_last_seen_stale` 与 `SESSION_LAST_SEEN_THROTTLE_SECS`（`user/service.rs` `USER_SESSION_TOUCH_SQL` 与 7 天会话未动）；`crates/api/src/auth.rs` 与 `crates/api/src/settings.rs` 未改。
- **契约三（商品查询）**：
  - `crates/domain/src/product/dto.rs`：`AdminProductQuery` 增 `parent_category_id: Option<i64>`、`only_sellable: Option<String>`、`ids: Option<String>`（均 `#[serde(default)]`）；`ProductAdminListItem` 与 `ProductAdminDetail` 在 `sku_count` 后增 `spec_summary: String`；`:343` 统一纯函数 `spec_summary_from_texts`（含 Unicode char 60 字截断：前 59 字 + `…`；单测在文件末尾 `spec_summary_tests`）。
  - `crates/infra/src/product/catalog.rs`：`:1295` `push_admin_filters` 增 `parent_category_id` 二级未软删子查询、`only_sellable` 解析（非 `true/false` → 400 `field=only_sellable`）与 `only_sellable=true` + 非空非 `on_sale` `status` 冲突校验（400 `field=status`），`only_sellable=true` 拼与 `EXCHANGE_PRODUCT_OPTION_WHERE` 同口径 `p.status='on_sale' AND p.deleted_at IS NULL AND EXISTS (sku JOIN inventory_balance ... on_hand - locked > 0)`；`:1394` `parse_admin_product_ids`（trim/空白段忽略、正 `i64` 校验、去重保序、去重后 >50 即 400）；`:1416` `build_admin_list_items`（列表与 `ids` 共用；本页 SKU 单条批量 SQL 增取 `spec_text` 并 `ORDER BY product_id, id ASC`，无 N+1）；`:1506` `list_products_admin`（`ids` 存在时进批量模式，忽略其他筛选与分页参数、排除软删、缺失不返回，按请求顺序重排，`page=1, page_size=total=items.length, has_more=false`；普通模式先校验 `parent_category_id` 非正数/一级存在且未软删，再 `normalize_pagination` 与 `updated_at DESC, id DESC` 分页；详情 `get_product_admin_detail` 复用已加载 `skus` 计算 `spec_summary`）。
- **契约四（广告列表）**：
  - `crates/domain/src/marketing.rs`：新增 `AdJumpProductView { available, name, price_min_cents, price_max_cents, spec_summary }`（`Serialize`）；`AdItem` 末尾增 `#[serde(default, skip_serializing_if = "Option::is_none")] jump_target_product`。
  - `crates/infra/src/marketing/model.rs`：`into_item` 默认 `None`；`crates/infra/src/image_url.rs` 测试字面量同步补字段。
  - `crates/infra/src/marketing/ads.rs:346` `fill_ad_jump_products`：非 `product` 置 `None`（不序列化键）；`product` 先放 `available=false` 全 null 默认视图；解析正整数 `jump_target` 去重，商品集合非空时查 ① `SELECT id, name, status, deleted_at, price_min_cents, price_max_cents FROM product WHERE id = ANY($1)`（1 条 SQL），对其中未软删商品非空时再查 ② `SELECT product_id, spec_text FROM sku WHERE product_id = ANY($1) AND deleted_at IS NULL ORDER BY product_id, id ASC`（≤1 条 SQL）；软删/不存在/脏 target 保持全 null 且 `available=false`；`off_sale/draft` 给 `available=false` 并填 `name/price_*/spec_summary`（含 0 有效 SKU 的「未配置规格」）；查询错误经 `Self::db_error` 整体 500 不降级。接入 `admin_list_ads`、`admin_create_ad`、`admin_update_ad`、`admin_set_ad_status`（含状态相同提前返回分支）；`mp_get_popup_ad` 未改。
- **契约二（公开品牌）**：
  - `crates/domain/src/decoration.rs`：`BrandView` 增 `Deserialize`（供缓存反序列化）。
  - `crates/infra/src/decoration/service.rs:2467` `get_public_brand()`：先读 `cache_get_json::<BrandView>("brand:public")`（存原始未映射视图），未命中查 `get_brand()` 后 `cache_set_json(..., 60)`；`update_shop` 末尾 `cache_invalidate(&[KEY_SHOP, "brand:public"])`；`BrandView` 现有 `/admin/brand` 与 `/api/shop` 逻辑未改。
  - `crates/api/src/state.rs:35` `BrandRateLimiter`（`HashMap<String, VecDeque<Instant>>` + `Mutex`，锁不跨 `.await`；窗口边界 `<= now - window` 淘汰；超 4096 键清理过期桶；单测在文件末尾 `brand_rate_limit_tests`）；`AppState` 持 `Arc<BrandRateLimiter>`（默认 120 次/60s，`assemble` 初始化，进程内共享）。
  - `crates/api/src/decoration/mp.rs:86` `get_public_brand` handler（无 `Principal`/鉴权参数）：入口先按 `request_meta(&headers).ip` 查限流（先于缓存与 DB），超限 429 `BRAND_RATE_LIMITED`「请求过于频繁，请稍后重试」、`details={"limit":120,"window_secs":60}`、`Retry-After: 60`、`Cache-Control: no-store`；200 时以 `gray_subject(&headers, None, None)` + `ImageUrlPolicy::map_brand` 出口映射，响应 `Cache-Control: public, max-age=60`；DB 错误 500 `INTERNAL_ERROR`「数据库操作失败」且 `Cache-Control: no-store`。
  - `crates/api/src/routes.rs`：在公开 `/api/shop` 同一路由组新增 `.route("/api/brand", get(deco_mp::get_public_brand))`；`/admin/brand` 权限与路由不动。

#### 验证命令、结果与证据索引

- **环境变量**：`TEST_DATABASE_URL=DATABASE_URL=MIGRATION_DATABASE_URL=postgres://postgres:ux8_test_only_pw@127.0.0.1:55461/ux8_it`；工具链环境使用本机 VS 2022 BuildTools `14.44.35207`（`Hostarm64\arm64`）`INCLUDE/LIB` 与 `C:\My_Project_Leo\TraeStage3\llvm\SourceDir\LLVM\bin\clang.exe`（Windows ARM64 `cc-rs` 需 `clang` 在 PATH/`CC`）。构建加 `--offline`（Cargo.lock 未变）。单次 Rust 编译任务串行执行。
- **先测试后实现（红→绿记录）**：
  - 会话：改前运行 3 个集成用例全部失败（`settings_e_11_e_19...`、`settings_n_03...` 断言新 details 失败、`settings_ux8_session_reason...` 基线 200 而期望 401，日志 `ux8-session-red.log`）→ 实现后 `settings_tests` 43/43 通过、infra 会话单测 4/4 通过。
  - 商品：改前新增 `ux8_admin_products_*` 3 项全部失败（断言 `spec_summary`/筛选/状态码失败）→ 实现后 `product_admin_tests` 29/29 通过，`spec_summary_from_texts` 单测通过。
  - 广告：改前新增 `ux8_ads_*` 2 项全部失败（缺 `jump_target_product`）→ 实现后 `ux8_ads_*` 2/2 通过、`marketing_tests` 全套通过（此前一次 18/19 为本测试 page 兜底设置问题，修正测试后 2/2 与全量套件均绿）。
  - 公开品牌：改前新增 `ux8_public_brand_*` 3 项全部失败（2 项 404 路由不存在，1 项测试数据空店名违反既有 CHECK 已改为 `DELETE FROM shop_profile` 走真实未配置分支）→ 实现后 `decoration_tests` 56/56 通过、`brand_rate_limit_tests` 单测通过。
- **格式与静态检查（退出码均为 0）**：
  - `cargo fmt --all -- --check` → EXIT=0。
  - `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` → EXIT=0（等价于契约命令加 `--offline`，0 warning）。
- **定向集成回归（8 个测试目标，共 216 项，`--test-threads=4`，全部 EXIT=0）**：`settings_tests` 43、`product_admin_tests` 29、`product_mp_tests` 11、`marketing_tests` 19、`exchange_sku_tests` 9、`decoration_tests` 56、`oss_plan_c_tests` 7、`user_tests` 42 全绿（覆盖 C 端 7 天会话、`user_session` 节流与 MP 弹窗广告不变）。
- **Workspace 全量测试**：`cargo test --color never --workspace --locked --offline --no-fail-fast -- --test-threads=4` → 汇总 **792 passed / 2 failed / 0 ignored**，39 个 `test result` 块（37 个 `ok`，2 个 `FAILED`，cargo 汇总退出码 101）。仅有的 2 条失败与题目及 `QUALITY.md` 已知的 Windows `env_clear` 10106 完全一致，日志核实 stderr 均为 `os error 10106`（`无法加载或初始化请求的服务提供程序。`）：
  1. `payment_recovery_tests::reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`（子进程 env_clear 后连接库报 10106）；
  2. `platform_tests::plt_x_production_missing_env_and_db_fails_startup`（`env_clear` 后启动报 `Os { code: 10106 }`）。
  除上述 2 条既有平台问题外 0 失败；所有新增 UX8 测试与既有会话/商品/营销/装修用例在全量中均 `ok`。
- **证据日志本机归档（未入库）**：`C:\My_Project_Leo\TraeStage3\wt\ux8-test-logs\`（含 `ux8-session-red.log`、`ux8-clippy.log`、`ux8-targeted-*.log`、`ux8-workspace-test.log`）。

#### 与 §43 文字表述的出入及口径说明（请 01/05 知悉）

1. **`spec_summary` 4 规格示例 vs 规则 4 公式**：§43.4.2 规则 4 明确「`{n} 个规格：{前 3 个 spec_text 以 " / " 连接}`；`n > 3` 末尾追加 ` 等`」，而规则 6 示例第 5 项写 `"4 个规格：S / M / L / XL 等"`（列了 4 项）。实现按规范公式取**前 3 个**（`4 个规格` 且文本为 S/M/L/XL 时输出 `"4 个规格：S / M / L 等"`），未按示例 5 拼 4 项。单测与集成断言均锁定此口径，若 01 拍板以示例 5 为准只需改 `spec_summary_from_texts` 的 `.min(3)` 与对应断言。
2. **`ids` 50 上限计数口径**：§43.4.1 与 §43.8 取舍 5（选项 A）写「去重后上限 50」，§43.4.4 错误表简写为「重复后超 50」。实现按「去重保留首次出现顺序后 >50 → 400」（重复 token 不额外占用名额，已测同一 ID 重复 80 次返回 200、50 个不同 ID 200、51 个不同 ID 400）。
3. **边界细节处理**（未偏离规则语义，供测试预期对齐）：
   - `ids` 参数只要存在（`Some`）即进入批量模式并忽略其余筛选/分页参数（含非法 `status/only_sellable/parent_category_id` 与越界分页值）；token 两侧空白 trim、纯空白片段忽略；因此 `ids=` 或仅空白片段时进入批量模式并返回 `items=[]`。
   - `only_sellable` 精确匹配字符串 `"true"`/`"false"`（`"TRUE"`/`"1"`/空串 → 400 `field=only_sellable`）；`status` 空串沿用现状视为不筛选（不与 `only_sellable=true` 冲突）。
   - `parent_category_id` 类型按契约 `i64` 接收：`<=0` 或分类 `level != 1` → `parent_category_id 需为一级分类`；查无行或 `deleted_at` 非空 → `一级分类不存在或已删除`；非整数文本与既有 `category_id` 一样由 Axum `Query` 拒绝返回 HTTP 400。
   - `details.expires_at` 对 `authenticate_session` 各 401 分支均返回该会话真实 `expires_at`（`+08:00`）；仅在 `me()` 会话行被物理删除的极端并发场景（§43.2.8 要求返回 `revoked`）因行已不存在而返回 `expires_at: null`。`Principal` 未带 Authorization 头的缺失令牌提示保持原「未登录或缺少会话令牌」（§43.2.6 明确 `Principal` 不改）。
4. **范围外既有观察（未改）**：`list_products_admin` 原 `category_name` 查询绑定的是 `product_ids` 而非分类 ID（基线即如此，部分行 `category_name` 可能为 null），不属于本次四项契约改动范围，保持原样；`ProductAdminQuery`/`ids` 逻辑不依赖该字段。

#### 文档同步

- 已随本批原位同步：TECH §11.2（会话规则）、§11.4（会话续期）、§11 接口总表与 §24.1（补公开 `GET /api/brand` 行）、§28.1（兑换旧接口保留兼容与新 `only_sellable` 选择器关系），以及 `docs/product/product-09-requirements.md` 5 处「闲置 30 分钟」旧口径。
- 按约束未改 `PROGRESS.md`；`QUALITY.md:566` 历史核对行仍写「8h 绝对到期 + 30min 闲置」，因 `QUALITY.md` 属 05 独立验收记录，留由 05 在 UX8 独立复验时原位更新（07 未触碰）。

## 44. 小程序商品列表销量排序接入（UX9 后端，2027-01-02，分支 `feat/ux9-be`，基线 `main` `299a4c4`）

范围：仅改后端 crate 与小范围文档（`crates/infra/src/product/mp.rs`、`crates/api/tests/product_mp_tests.rs`、`TECH.md`、`docs/product/product-01-requirements.md`）。不改 `admin-web`、`miniprogram`、`e2e`；不改 `domain` DTO（复用已有字段）；不推送、不合并。商品列表页与分类页商品列表在前端均调用同一个接口 `GET /mp/products`（分类页传 `category_id`）；`GET /mp/categories` 为分类树、不含商品排序，本期不改。商品详情 `GET /mp/products/{id}` 不在本需求范围，仍保持原占位字段未动。

### 44.1 接口参数与返回字段最终契约（供 01 同步 04）

- 接口：`GET /mp/products`（公开只读）。商品列表与分类列表均支持 `sort=sales_desc` 与 `sort=sales_asc`，参数风格与现有 `price_asc` / `price_desc` 完全一致（下划线小写、大小写敏感、不做模糊匹配）。
- `sort` 合法值全集：`comprehensive` / `price_asc` / `price_desc` / `sales_desc` / `sales_asc` / `sales`。
  - 不传 `sort` 或传空串 / 纯空白（trim 后为空）→ 回退 `comprehensive`（默认排序完全不变：`p.published_at DESC NULLS LAST, p.id DESC`）。
  - 其它非法值（如 `sales_asc_extra`、`SALES_DESC`、`sales-desc`、`price`）→ HTTP **400**，`AppError::validation("sort", ...)`，响应体形如：
    `{"code":"VALIDATION_ERROR","message":"sort 只能为 comprehensive / price_asc / price_desc / sales_desc / sales_asc / sales","field":"sort"}`。
- 返回字段（复用既有 DTO 字段名，无新增字段）：
  - `items[].sales_30d`（`i64`）：该商品**近 30 天已支付订单的商品件数合计**；无支付记录或窗口内件数为 0 时返回 `0`。
  - `items[].sales_pending`（`bool`）与顶层 `sales_pending`（`bool`）：新排序值 `sales_desc` / `sales_asc` 以及 `comprehensive` / `price_asc` / `price_desc` 下，**恒为 `false`**（顶层与每个卡片均为 `false`），并返回真实 `sales_30d`。
- legacy 参数 `sort=sales` 兼容策略（重要，需 04 配合）：
  - 后端**保留**旧参数 `sort=sales` 不返回 400：顺序与 `comprehensive` 完全一致，卡片与顶层 `sales_pending=true`、`items[].sales_30d=0`（沿用旧占位语义，旧断言原样通过）。
  - **因此 04 前端必须改发 `sort=sales_desc`（降序默认）/ `sort=sales_asc`（升序）**，并依据 `sales_pending === false` 移除「销量待接入 / 待接入」文案、展示「近 30 天售出 {sales_30d} 件」。若继续发 `sort=sales`，后端会如实返回 `sales_pending=true` 的兼容占位。

### 44.2 销量统计口径（与 analytics `paid_qty` 对齐）

- 统计键：`order_item.spu_id`（下单时绑定 `line.sku.product_id`，即 `product.id`），聚合 `COALESCE(SUM(oi.qty), 0)::bigint`（同一订单内同一商品多个不同 SKU 明细会合并累加，多订单再累加）。
- 时间口径：按订单 **`orders.paid_at`（支付时间）** 归窗，不按 `created_at`；窗口为**闭区间 `[window_start, window_end]`**，即 `paid_at >= window_start AND paid_at <= window_end`（左端点 `now - 30d` 恰好相等计入，`now - 30d - 1s` 不计入，`paid_at` 晚于 `now` 的未来时间不计入）。
- 时间来源：`window_end = self.now()`（`ProductService` 的 `Clock`，测试 `FixedClock` / 生产 `SystemClock`），`window_start = window_end - Duration::days(30)`，作为参数 `$2/$3`（或 CTE 内绑定）传给 SQL，**不使用 SQL `now()`**，保证单请求内排序与回填窗口一致且测试可复现。
- 状态与退款：显式条件 `o.paid_at IS NOT NULL` 且落在窗口内。`paid` / `shipped` / `completed` / `refunded` 只要 `paid_at` 在窗口内均计入；`pending_pay` / `cancelled` 若 `paid_at IS NULL` 不计入；**暂不扣减售后退款（不扣 `refunded_qty` 与 `refunded_amount`）**。

### 44.3 排序规则、0 销量置后与分页稳定性

- 排序键（升序 `sales_asc` 与降序 `sales_desc` 通用）：
  `ORDER BY (sort_sales = 0) ASC, sort_sales ASC|DESC, sort_published_at DESC NULLS LAST, id DESC`
  其中 `sort_sales = COALESCE(窗口内销量合计, 0)`。
- **0 销量 / 无支付记录商品在 `sales_desc` 与 `sales_asc` 两个方向都排最后**：PostgreSQL 布尔 `false(0) < true(1)`，故 `(sort_sales = 0) ASC` 把所有非 0 销量行放前面、把 0 销量行统一放在最后；非 0 内部再按 `sales_asc`（升）或 `sales_desc`（降）排。
- 确定 tie-breaker（升降序方向完全一致，不随主键反转）：`published_at DESC NULLS LAST, id DESC`（与现有价格排序的 tie-breaker 完全相同；`published_at` 为 NULL 时排在该并列组末尾再按 `id DESC`）。0 销量组的内部相对顺序在 `sales_asc` 与 `sales_desc` 中**完全同序**。
- 分页稳定：`page` / `page_size` 归一化、`total` COUNT 查询、`has_more = offset + items.len() < total` 公式与现有完全一致；同序键跨页不重复不丢项，超尾页 `items=[]`、`has_more=false`、`total` 不变。
- 与价格排序 / 库存注入互不干扰：
  - 销量分支在 `list_products_mp` 中作为最前面的独立分支（`matches!(sort, "sales_desc" | "sales_asc")`）直接走 SQL 分页，**不依赖 `inventory.is_connected()` 或 `realtime_inventory.is_some()`**，也不会退回 Rust 内存排序；`stock_total` / `sold_out` / `inventory_connected` 仍由页面级 SKU 查询 + `fetch_stock_on` 按原逻辑汇总（0 库存商品在销量排序中照常返回）。
  - `category_id` 与 `keyword` 过滤通过同一个 `push_mp_filters` 下推到候选 CTE，仅过滤 `status='on_sale' AND deleted_at IS NULL`（下架 / 软删商品即使有高销量也不参与排序与计数）。

### 44.4 SQL 下推结构与本页批量回填

- 销量排序单条 SQL（`ProductService::mp_sales_sort_builder`，[mp.rs](crates/infra/src/product/mp.rs)）：三段 CTE + 外层按排序键回表，结构与价格 SQL 下沉同构，但 `candidates` 使用 **`NOT MATERIALIZED`**：

```sql
WITH candidates AS NOT MATERIALIZED (
    SELECT p.id AS product_id, p.published_at FROM product p
    WHERE p.deleted_at IS NULL AND p.status = 'on_sale'
      -- 可选参数化条件：AND p.category_id = $1 / AND p.name ILIKE $2 ESCAPE '!'
), sales AS (
    SELECT oi.spu_id AS product_id, SUM(oi.qty)::bigint AS sales_30d
    FROM candidates c
    JOIN order_item oi ON oi.spu_id = c.product_id
    JOIN orders o ON o.id = oi.order_id
    WHERE o.paid_at IS NOT NULL AND o.paid_at >= $start AND o.paid_at <= $end
    GROUP BY oi.spu_id
), page_ids AS (
    SELECT c.product_id AS page_id, COALESCE(sales.sales_30d, 0) AS sort_sales,
           c.published_at AS sort_published_at
    FROM candidates c LEFT JOIN sales ON sales.product_id = c.product_id
    ORDER BY (COALESCE(sales.sales_30d, 0) = 0) ASC, COALESCE(sales.sales_30d, 0) ASC|DESC NULLS LAST,
             c.published_at DESC NULLS LAST, c.product_id DESC
    LIMIT $page_size OFFSET $offset
)
SELECT {PRODUCT_COLUMNS} FROM page_ids JOIN product p ON p.id = page_ids.page_id
ORDER BY (page_ids.sort_sales = 0) ASC, page_ids.sort_sales ASC|DESC,
         page_ids.sort_published_at DESC NULLS LAST, page_ids.page_id DESC
```

- `NOT MATERIALIZED` 取舍（对比实测）：若用 `MATERIALIZED`，CTE 物化屏障使全量窗口聚合退化为非并行 Hash Join（本机大表热缓存约 164–201ms），而纯窗口聚合（`sales` 不带候选）对小分类会全表窗口聚合（约 160ms）。改为 `NOT MATERIALIZED` 后由优化器按候选规模自适应选择：窄候选走 `idx_order_item_spu` 索引 Nested Loop（小分类 ~10ms），宽候选走并行 Hash 聚合 + Hash Left Join（全量热缓存 ~120ms）。
- 分页下推与排序位置：`ORDER BY` + `LIMIT/OFFSET` 在 SQL 内 `page_ids` 执行，排序对象是聚合后的窄行（每候选 1 行、`product_id + sales + published_at` 共 25 字节负载），PostgreSQL 用 `top-N heapsort`（26KB ~ 1MB 内存）或组内 `quicksort` 完成；外层只回表本页 `page_size`（默认 20）行宽列并按相同键还原顺序。Rust 侧**不做任何商品内存排序、不拉全量商品**。
- 参数化：`direction` 仅来自代码内 `if ascending { "ASC" } else { "DESC" }` 常量，用户输入不拼 SQL；分类、关键词、时间窗起止、`LIMIT`、`OFFSET` 全部 `.push_bind(...)`，占位符 `$1..$N` 连续（单测断言锁定）。
- 非 legacy `sales` 的本页 `sales_30d` 批量回填（仅 1 条 SQL 查本页 ≤ `page_size` 个商品 id，无 N+1）：
  为稳定走索引而不被优化器在部分参数下改走全表 Hash Join 历史订单，采用 `unnest` + `CROSS JOIN LATERAL` 固定「本页商品 → `idx_order_item_spu` → `orders_pkey`」路径：

```sql
SELECT u.spu_id, COALESCE(SUM(oi.qty), 0)::bigint
FROM unnest($1::bigint[]) AS u(spu_id)
CROSS JOIN LATERAL (
    SELECT oi.qty FROM order_item oi
    JOIN orders o ON o.id = oi.order_id
    WHERE oi.spu_id = u.spu_id AND o.paid_at IS NOT NULL
      AND o.paid_at >= $2 AND o.paid_at <= $3
) oi
GROUP BY u.spu_id
```

  结果收进 `HashMap<i64, i64>`，组装卡片时 `.get(&product.id).copied().unwrap_or(0)`。legacy `sort=sales` 跳过该查询（直接 `0` + `sales_pending=true`）。

### 44.5 索引结论：不新增迁移、不新增索引

- 结论：**本期不需要数据库迁移，也不新增任何索引**；因此无新增迁移序号、无 up/down 脚本，存量数据与表结构零影响。回滚方式 = 直接回退代码提交即可，无数据库回滚步骤。迁移目录 `migrations/` 未做任何增改。
- 复用的既有索引（`migrations` 原有）：
  - `idx_orders_paid_at ON orders (paid_at) WHERE paid_at IS NOT NULL`、`idx_orders_paid_user`（部分索引，30 天支付时间窗扫描可用）；
  - `idx_order_item_spu ON order_item (spu_id)`（按候选商品取明细）；
  - `idx_order_item_order ON order_item (order_id)`、`orders_pkey (id)`（订单与明细互查）；
  - `idx_product_category_status (category_id, status, deleted_at)`（分类过滤）、`product_pkey (id)`（外层窄行回表只取本页 20 行）。
- 隔离库大表实测（本机 Docker `ux8-be-pg`，`postgres:17.12`，`127.0.0.1:55461`；独立测试库 `ux9_be_it` 内独立 schema `ux9_explain` 跑全部真实 `.up.sql` 迁移后造合成数据，`ANALYZE` 后测 `EXPLAIN (ANALYZE, BUFFERS)`）：
  - 数据规模与刻意加难的分布：`product` 20,000（on_sale 18,000，其余 off_sale/软删，含 `published_at` NULL）、`orders` 200,000（近 30 天窗口内 70,000 单占 **35%**、其余在 30–400 天前或未支付）、`order_item` 600,000（每单 3 条；`spu_id` 按 `power(random(),2.2)` 幂律偏斜，最热单品有 ~1.2 万条明细，部分尾部商品无明细）；**特意令 `paid_at` 与物理写入顺序不相关**（真实订单按时间追加本有更好的页局部性，此处为最不利布局）。
  - 实测计划与耗时汇总（`EXPLAIN ANALYZE` 含执行器逐行插桩开销；热缓存无插桩重复墙钟另列）：

| 场景（`page_size=20`） | 关键计划节点与既有索引使用 | 排序内存（SQL 内） | EXPLAIN ANALYZE 耗时 | 热缓存重复耗时（无插桩） |
| --- | --- | --- | --- | --- |
| 全量 `sales_desc` 第 1 页 | `candidates`（on_sale 窄列）→ 并行 Hash 聚合窗口内 `SUM(oi.qty)`（`Parallel HashAggregate`）→ Hash Left Join → `Limit 20` → 外层 `Index Scan using product_pkey`（`loops=20`，仅 20 行回表） | `top-N heapsort` **26KB** | 243–351ms | 97–145ms（3 次） |
| 全量 `sales_asc` 第 1 页 | 同上，0 置后 `ASC` + `sort_sales ASC` | `top-N heapsort` **27KB** | 290ms | — |
| 全量 `sales_asc` 深分页 `offset=5000` | 同上，`Limit` 带 `OFFSET 5000`，外层仍只回表 20 行 | `top-N heapsort` **1079KB**（约 1MB） | 257ms | — |
| 分类 `category_id=42`（100 候选）`sales_desc` 第 3 页 | `idx_product_category_status` Bitmap Index Scan（100 行）→ Nested Loop：`Index Scan using idx_order_item_spu` + `Index Scan using orders_pkey` → `Limit 20 OFFSET 40` → `product_pkey` 回表 20 行 | 分组/排序 `quicksort` **32KB / 82KB** | **14.0ms** | 9.2–29.5ms |
| 关键词 `ILIKE '%关键词%'`（200 候选，含热销偏斜）`sales_desc` 第 1 页 | 候选商品 `Seq Scan product`（仅 2 万窄表 5ms）→ 并行 GroupAggregate + `orders_pkey` Index Scan → `top-N heapsort` → `product_pkey` 回表 20 行 | `top-N heapsort` **26KB**（分组 sort 44KB/worker） | 159ms | 39–61ms |
| 高选择性 `paid_at` 窗口对照（1 天窗口，约 1% 订单选择率） | `Bitmap Index Scan on idx_orders_paid_at`（`paid_at` 范围命中）→ `Index Scan using idx_order_item_order` → `product_pkey` → `product_pkey` 回表 20 行 | `top-N heapsort` **26KB** | **51.8ms** | — |
| 本页 20 个商品 `sales_30d` 批量回填（LATERAL） | `unnest`（20 个 id）→ Nested Loop：`Bitmap Index Scan on idx_order_item_spu` + `Index Scan using orders_pkey`（只探查这 20 个商品的明细对应订单，不扫历史订单） | `quicksort` 29KB（普通页） | 普通页 20 id **6.3ms**；含极端爆款页（单品 1.2 万条明细）EXPLAIN 45.6ms / 热缓存 20.4ms | 普通页 ~6ms |

  - 为什么全量 35% 窗口占比时计划器选并行 Seq Scan 而非强制索引：近 30 天订单占全部历史订单 35% 时，优化器基于代价选择并行扫描 + Parallel HashAggregate 比随机回表 20 万行更便宜（对照 1% 选择率窗口立即走 `idx_orders_paid_at` Bitmap Index Scan）。即使如此，窗口聚合与排序均在数据库内完成，排序内存为 KB 级、回表仅 20 行主键查询，无任何 Rust 内存排序或全量数据传输。
  - 证据日志（工作树外本机路径，未入库）：`C:\My_Project_Leo\TraeStage3\wt\ux9-be-logs\`（`explain.log`、`bench_variants.log`、`warm.log`、`warm4.log`、`final_explain.log`、`q6_q7.log`、`batch_lateral.log`）。属本机隔离合成数据验证，非生产压测，不承诺线上并发吞吐指标。

### 44.6 测试与门禁证据

- 先补测试看红 → 再最小实现看绿：
  - 红灯日志 `wt/ux9-be-logs/red.log`：实现前运行 `cargo test -p shop-api --test product_mp_tests --locked --offline ux9_ -- --test-threads=4`（隔离库 `ux9_be_it`），新增 **6 个用例 0 passed / 6 failed**（`sales_desc`/`sales_asc` 400 拒绝、`sales_pending` 仍为 `true` 等预期失败）。
  - 绿灯：`product_mp_tests` 17 passed / 0 failed（含既有 11 个用例原样通过，含 `ac_e_23_sales_sort_pending_does_not_break_pagination` 对 legacy `sort=sales` 的断言未放宽）。
- 新增单元测试（`crates/infra/src/product/mp.rs::tests`，共 2 项新增，本文件单测 5 项全过，`shop-infra --lib` 全量 99 项全过）：
  - `mp_sales_sort_builder_desc_with_filters_structure_and_placeholders`：三段 CTE 顺序、`NOT MATERIALIZED`、过滤参数位置、`paid_at` 闭区间绑定 `$3/$4`、无 SQL `now()`、0 置后 + `DESC` + `published_at DESC NULLS LAST, product_id DESC` + `LIMIT $5 OFFSET $6`、外层同键回表、占位符 `$1..$6` 连续且外层无 `$`。
  - `mp_sales_sort_builder_asc_without_filters_uses_asc_and_four_binds`：无分类/关键词时 `$1/$2` 窗口、`$3/$4` LIMIT/OFFSET，内外层均 `ASC` 且 0 置后。
- 新增集成测试（`crates/api/tests/product_mp_tests.rs`，共 6 项新增）：
  1. `ux9_sales_window_qty_aggregation_status_and_refund_rules`：同单多 SKU 合并与多单累加 `SUM(qty)`、`paid_at` 而非 `created_at` 归窗、`now-30d` 边界计入与 `now-30d-1s` 排除、未来 `paid_at` 排除、`paid`/`shipped`/`completed`/`refunded` 计入、`refunded` 不扣 `refunded_qty`（计 5 而非 2）、`pending_pay`/`cancelled` 无 `paid_at` 排除、`sales_30d` 数值与 `sales_pending=false` 断言。
  2. `ux9_sales_zero_last_both_directions_and_deterministic_tie_breaker`：`sales_desc` 与 `sales_asc` 两个方向 0 销量（含无订单、仅未支付单）均排最后；同销量按 `published_at DESC NULLS LAST` 再 `id DESC`；0 销量组内同样 tie-breaker 有序；升降序间 0 组相对顺序一致；重复请求顺序完全一致。
  3. `ux9_sales_pagination_stable_no_duplicate_or_missing`：13 个含并列销量与 0 销量及 NULL 发布时间商品，`page_size=3` 翻 5 页拼接与 `page_size=50` 一次性结果完全一致、去重后 13 个不重复不丢项、`page`/`page_size`/`total`/`has_more` 边界正确、`page=6` 超尾页空且 `total` 不变。
  4. `ux9_sales_coexists_with_price_default_filters_and_legacy_sales`：在 `TestEnv::new()`（FakeInventory）与 `new_with_real_inventory()` 两种模式下交叉验证：默认/`comprehensive` 顺序不变且带真实 `sales_30d`；`price_asc`/`price_desc` 顺序不受销量影响且卡片带真实 `sales_30d`；分类 + 关键词筛选叠加销量排序正确且 `total` 精确；已下架/软删/其他分类高销量商品不混入；legacy `sort=sales` 仍返回 200 + `sales_pending=true` + `sales_30d=0` + 综合顺序。
  5. `ux9_sales_invalid_sort_returns_400_and_blank_falls_back`：`invalid` / `sales_asc_extra` / `SALES_DESC` / `SALES_ASC` / `price` / `desc` / `sales-desc` / `sales_asc extra` 共 8 个非法值均 400 `code=VALIDATION_ERROR`、`field=sort`；纯空白 `%20%20` 返回 200 且回退默认综合顺序。
  6. `ux9_sales_sort_works_with_real_inventory_and_zero_stock_items`：注入真实库存网关时，销量最高但库存为 0（售罄）的商品照常参与 `sales_desc`/`sales_asc` 排序，`stock_total`/`sold_out`/`inventory_connected` 准确，`sales_30d` 正确。
- 门禁命令与结果（本机 ARM64 VS BuildTools + LLVM clang 环境，`--locked --offline`，`TEST_DATABASE_URL`/`DATABASE_URL`/`MIGRATION_DATABASE_URL` 指向 `127.0.0.1:55461/ux9_be_it`，全部实际连库执行未 skip）：
  - `cargo fmt --all -- --check` → EXIT 0；
  - `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` → EXIT 0（0 warning）；
  - `cargo test -p shop-api --test product_mp_tests --test product_admin_tests --test category_tests --locked --offline -- --test-threads=4` → **57 passed / 0 failed**（`category_tests` 11、`product_admin_tests` 29、`product_mp_tests` 17）；
  - `cargo test -p shop-infra --lib --locked --offline` → **99 passed / 0 failed**。
  - 日志归档（未入库）：`C:\My_Project_Leo\TraeStage3\wt\ux9-be-logs\`（`gate-fmt.log`、`gate-clippy.log`、`gate-it.log`、`gate-infra-lib.log`）。独立验收由 05 执行，本报告不自验放行。

