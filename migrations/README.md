# PostgreSQL 迁移约定

本目录存放数据库迁移脚本与约定。

## 命名约定

- 文件名：`<UTC 时间戳 YYYYMMDDHHMMSS>_<snake_case_描述>.up.sql` 与同名 `.down.sql` 成对提交（对应 `sqlx migrate add -r <描述>`）。
- 时间戳全局唯一且递增；已合入 `main` 的迁移禁止修改，只能追加新迁移修正。
- 每个迁移只做一件事，正向与回退脚本必须成对；无法安全回退的变更须在脚本头部注释说明并单独确认。

## 账户与执行约定

- 迁移由迁移专用账号执行（需 DDL 权限），应用运行账号仅授予业务所需 DML 权限，两者不复用。
- 迁移脚本不得写入真实凭据、个人数据或生产数据。
- 破坏性迁移、生产环境执行须单独确认。
- 执行入口：`MIGRATION_DATABASE_URL=... cargo run --bin migrate`（`sqlx::migrate!`）。
- 并发建索引（D11）：`.up.sql` 第一字节即 `-- no-transaction`（无 BOM/前置空行/前置普通注释），且一个文件只放一条 DDL（多语句同一 simple query 消息会被 PostgreSQL 包进隐式事务块导致 `CREATE INDEX CONCURRENTLY` 报错）。对应 `.down.sql` 按既有约定用普通 `DROP INDEX IF EXISTS`（例外：`20261229120200`、`20261229120300` 与 `20261229120400` 的 `down.sql` 按本批指定为 `DROP INDEX CONCURRENTLY IF EXISTS`，不带 `-- no-transaction` 头，sqlx `Migrator` 会将其放入事务执行，实测报 `25001 DROP INDEX CONCURRENTLY cannot run inside a transaction block`，回滚须在非事务 autocommit 会话单条执行，详见 `../TECH.md` §3.1）；回滚以代码回退为主。
- `CONCURRENTLY` 失败处置（与 `TECH.md` §3.1 一致，已在本机隔离库实测演练）：`no-transaction` 迁移 SQL 与 `_sqlx_migrations` 写入不在同一事务。若 `CREATE INDEX CONCURRENTLY` 在建索引提交后失败，可能残留 `indisvalid = false` 的无效索引（`indisready` 可能为 `true`，仍占用索引名）而台账无记录，直接重跑会报 `42P07 relation ... already exists`。处置步骤：
  1. 检查 `pg_index`（联 `pg_class`/`pg_namespace` 查看 `indisvalid`、`indisready` 与 `nspname`）与 `pg_indexes`（核对 `indexdef`），并对照 `_sqlx_migrations`（`SELECT version, description, success FROM _sqlx_migrations WHERE version IN (20261229120000, 20261229120100, 20261229120200, 20261229120300, 20261229120400);`）。
  2. 对 `indisvalid = false` 且台账无对应记录的残留索引，在 autocommit（非事务）会话单条执行 `DROP INDEX CONCURRENTLY IF EXISTS <nspname>.<index_name>;`（如 `DROP INDEX CONCURRENTLY IF EXISTS public.idx_orders_user_id_desc;`，不可放在显式事务或多语句 simple query 中），确认 `pg_indexes` 已无该索引后重跑 `MIGRATION_DATABASE_URL=... cargo run --bin migrate`。
  3. 人工核对台账与实际索引是否一致（`migrate` 返回成功不代表索引一定存在）：① 台账有 `success = true` 记录但索引缺失或 `indisvalid = false` 时，重跑 `migrate` 是 no-op 不会补建，须先清理无效索引，再手工在 autocommit 执行同定义 `CREATE INDEX CONCURRENTLY` 补建（或经负责人审批修正该版本台账行后重跑 `migrate`），处理后确认 `indisvalid = true`；② 索引 `indisvalid = true` 且定义与 `.up.sql` 一致但台账无记录时，直接重跑会报已存在，先 `DROP INDEX CONCURRENTLY` 删除该孤儿索引再重跑 `migrate` 统一重建登记（手工补登台账须核对真实 `checksum`）。完整核对 SQL 见 `../TECH.md` §3.1。

## 当前迁移

| 版本 | 文件 | 内容 |
| --- | --- | --- |
| 20261224093000 | `20261224093000_create_product_module.{up,down}.sql` | 01 商品模块：`category`、`product`、`spec_group`、`spec_value`、`sku`、`sku_spec_value` |
| 20261224120000 | `20261224120000_create_inventory_module.{up,down}.sql` | 08 库存模块：`inventory_balance`、`inventory_ledger`、`inventory_doc_seq`、`stock_in_order/item`、`stock_out_order/item`、`stocktake_order/item`、`stocktake_draft_sku` |
| 20261224150000 | `20261224150000_create_asset_module.{up,down}.sql` | 05 素材模块：`asset_group`、`asset`、`asset_reference`、`upload_task` |
| 20261224180000 | `20261224180000_create_settings_module.{up,down}.sql` | 09 设置模块：`role`、`permission`、`role_permission`、`admin_user`、`admin_session`、`operation_log` + 预置角色/权限种子 + 日志只追加触发器 |
| 20261225120000 | `20261225120000_create_user_module.{up,down}.sql` | 02 用户模块：`user`（"user"）、`user_identity`、`user_level`（预置 4 级）、`point_account/point_ledger`、`balance_account/balance_ledger`、`user_status_log`、`user_session`、`wechat_code_usage`、`point_ledger_archive/balance_ledger_archive` + 流水只追加触发器 |
| 20261225150000 | `20261225150000_create_order_module.{up,down}.sql` | 03 订单模块：`order_doc_seq`、`user_address`、`orders`、`order_item`、`order_address`、`payment`、`after_sale`、`after_sale_item`、`refund`、`shipment`、`order_log`、`order_anomaly` + 订单日志只追加触发器 |
| 20261225160000 | `20261225160000_order_doc_no_sequences.{up,down}.sql` | 03 单据号发号修正：新增 `order_no_seq` / `after_sale_no_seq` / `refund_no_seq` 独立序列（不随业务事务回滚），从既有 `order_doc_seq` 与已落库单号初始化；回退同步 `order_doc_seq` 后删除序列 |
| 20261225170000 | `20261225170000_order_anomaly_cancelled_paid_idem.{up,down}.sql` | 03 已取消订单支付回调异常退款幂等：`uk_order_anomaly_cancelled_paid_txn` 部分唯一索引（`type='cancelled_order_paid'` 且 `transaction_id IS NOT NULL`），迁移前将历史重复记录的 `transaction_id` 置空仅保留最早一条；回退删除索引 |
| 20261225180000 | `20261225180000_create_distribution_module.{up,down}.sql` | 04 分销员模块：`distributor`、`distributor_relation`、`product_commission_rule`、`commission_snapshot`、`commission_ledger`、`commission_reversal`、`commission_offset`、`settlement`、`withdraw_order`、`withdraw_log`、`bind_log` + `withdraw_no_seq`/`dist_code_seq` + 自绑禁止与日志只追加触发器 |
| 20261225190000 | `20261225190000_create_decoration_module.{up,down}.sql` | 06 装修模块：`micro_page`、微页面区块/版本快照、底部导航、主题、店铺信息与条款/同意记录；跨模块仅逻辑关联不建外键 |
| 20261225200000 | `20261225200000_create_marketing_module.{up,down}.sql` | 10 营销模块：`member_level`（种子 4 级）、`growth_account`、`growth_ledger`、`point_rule`（种子比例 1.0）、`coupon_template`、`coupon_instance`、`coupon_claim_counter`、`coupon_grant`、`exchange_goods`、`exchange_no_seq`、`exchange_order`、`ad_config`、`ad_display`、`community_topic`、`community_comment`、`audit_log`、`marketing_quote`、`marketing_order`、`marketing_refund` + `uk_coupon_use`/`uk_growth_idem`/`uk_exchange_idem` 等约束 + 成长值流水与审核日志只追加触发器（表/口径见 TECH §16） |
| 20261225210000 | `20261225210000_relax_coupon_instance_expired_used_check.{up,down}.sql` | D-10-01：放宽 `coupon_instance.ck_coupon_instance_used`，允许 `expired` 保留 `used_order_no/used_at`（已核销券退款时过期，退款成功且审计痕迹不丢）；down 先清理 `expired` 行使用字段再恢复旧约束 |
| 20261225220000 | `20261225220000_create_analytics_module.{up,down}.sql` | 07 数据分析模块（只读分析）：`stat_daily` 等日粒度汇总表、导出任务/文件、批次/对账/数据范围配置与只读聚合索引 |
| 20261226230000 | `20261226230000_order_side_effect_task.{up,down}.sql` | 03 订单支付成功副作用任务表 `order_side_effect_task`（`marketing_paid` / `commission_snapshot`，`uk_order_side_effect_task` 幂等唯一约束与退避重试索引）；与置已支付同事务写入 |
| 20261227200000 | `20261227200000_create_platform_config_module.{up,down}.sql` | 09 平台参数密文配置表 `platform_config`（字段名主键、AES-256-GCM 密文 `v1:<nonce>:<cipher>`、分组/版本约束）与菜单型只读权限 `platform:read` 种子（写仅超管）；审计复用 `operation_log` |
| 20261227210000 | `20261227210000_cart_and_purchase_limit.{up,down}.sql` | 11 购物车与商品级限购：`product.purchase_limit`（0 不限）与 `ck_product_purchase_limit`、`cart_item`（`uk_cart_user_sku`）、`cart_merge_batch`、`cart_clear_log` |
| 20261228120000 | `20261228120000_create_user_tag_module.{up,down}.sql` | 12 用户标签第一期：`user_tag` 四层标签定义、成员关系、只追加成员变更日志、自动规则重算运行记录与 `tag:read`/`tag:manage`/`tag:assign` 权限种子 |
| 20261228180000 | `20261228180000_exchange_goods_sku_binding.{up,down}.sql` | 积分兑换商品绑定具体商品与 SKU：`exchange_goods` 增 `product_id`/`sku_id` 与校验约束（存量 NULL 不回填）、`uk_exchange_goods_active_sku` 等索引与 `exchange_order` SKU 快照；down 删列删约束 |
| 20261229100000 | `20261229100000_growth_level_recalc.{up,down}.sql` | G-07 等级重算运行表 `growth_level_recalc_run`：部分唯一索引 `uk_growth_level_recalc_active` 保证同一时刻至多一条 pending/running 活动任务，记录游标/批次/计数/耗时；纯新增表，down 直接 DROP（口径与回滚见 TECH 新增「成长值规则与重算」一节） |
| 20261229120000 | `20261229120000_perf_orders_user_id_index.{up,down}.sql` | 性能优化第一批①：`CREATE INDEX CONCURRENTLY idx_orders_user_id_desc ON orders (user_id, id DESC)`（`-- no-transaction` 单语句迁移，消除前台按用户倒序分页回表/排序）；不删旧索引，回滚以代码回退为主（`down` 仅删本索引） |
| 20261229120100 | `20261229120100_perf_log_created_id_index.{up,down}.sql` | 性能优化第一批②：`CREATE INDEX CONCURRENTLY idx_log_created_id ON operation_log (created_at DESC, id DESC)`（`-- no-transaction` 单语句迁移，覆盖 `ORDER BY created_at DESC, id DESC` 消除同秒/同时间戳排序）；不删 `idx_log_created`，回滚以代码回退为主（`down` 仅删本索引） |
| 20261229120200 | `20261229120200_perf_inventory_ledger_created_id_index.{up,down}.sql` | 性能优化第二批 2-1：`CREATE INDEX CONCURRENTLY idx_inventory_ledger_created_id ON inventory_ledger (created_at DESC, id DESC)`（up 首字节 `-- no-transaction`、单条 DDL）；不删 `idx_ledger_created`、`idx_ledger_sku_created`、`idx_inventory_ledger_biz_time` 等全部旧索引；down 为单条 `DROP INDEX CONCURRENTLY IF EXISTS idx_inventory_ledger_created_id;`（无 `-- no-transaction` 头，`Migrator::undo` 会包事务实测报 `25001`；须用 autocommit 会话执行 down SQL，确认删除后再清理台账行，或代码回退保留索引；见 TECH §3.1） |
| 20261229120300 | `20261229120300_perf_inventory_ledger_sku_created_id_index.{up,down}.sql` | 性能优化第二批 2-1（方案 A 第二步）：`CREATE INDEX CONCURRENTLY idx_inventory_ledger_sku_created_id ON inventory_ledger (sku_id, created_at DESC, id DESC);`（up 首字节 `-- no-transaction`、单条 DDL）；不删 `idx_ledger_sku_created` 等全部旧索引；down 为单条 `DROP INDEX CONCURRENTLY IF EXISTS idx_inventory_ledger_sku_created_id;`（无 `-- no-transaction` 头，`Migrator::undo` 包事务实测报 `25001`；须用 autocommit 会话执行 down SQL，确认索引删除后再清理台账行 `20261229120300`，顺序不可颠倒；见 TECH §3.1） |
| 20261229120400 | `20261229120400_perf_sku_active_product_price_index.{up,down}.sql` | 性能优化第二批 2-5（D8-A）：`CREATE INDEX CONCURRENTLY idx_sku_active_product_price ON sku (product_id, price_cents) WHERE deleted_at IS NULL AND price_cents IS NOT NULL;`（up 首字节 `-- no-transaction`、单条 DDL，供小程序商品列表 `price_asc`/`price_desc` 可售最低价聚合与选择性候选回查）；不删 `idx_sku_product`、`uk_sku_code` 等全部旧索引；down 为单条 `DROP INDEX CONCURRENTLY IF EXISTS idx_sku_active_product_price;`（无 `-- no-transaction` 头，`Migrator::undo` 包事务实测报 `25001`；须用 autocommit 会话执行 down SQL，确认索引删除后再清理台账行 `20261229120400`，顺序不可颠倒；见 TECH §3.1/§33） |

- 正向与回退已在本地 PostgreSQL 17.12 验证（up → down → up）；集成测试 `inventory_migration_down_then_up_reversible`、`asset_migration_down_then_up_reversible`、`settings_migration_down_then_up_reversible`、`user_migration_down_then_up_reversible`、`order_migration_down_then_up_reversible`、`order_doc_no_sequence_migration_up_down_up`、`dist_migration_down_then_up_reversible` 与 `mkt_decoration_gateway_auth_and_migration_reversible` 分别覆盖 08 / 05 / 09 / 02 / 03 / 04 / 10 迁移 down → up 及 03 发号序列 up → down → up（10 含 `20261225210000` 放宽约束迁移的 down/up 顺序与可逆）。
- 回退脚本按外键/依赖逆序删除对应表；生产回退前须确认数据备份与单独审批。
