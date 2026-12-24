# HOPE 商城 · 质量与验证记录

> 本页记录本地自检与断言覆盖情况。**自检不等于验收**；独立复核与验收由质量负责人完成，当前状态为“待独立验收”。

## 1. 自检环境

- 日期：2026-12-24
- 工具链：`rustc 1.96.0`、`cargo 1.96.0`（Linux x86_64）
- 数据库：PostgreSQL 17.12（本地与 CI service 均使用 17）
- 范围：01 商品模块后端主链路、迁移、单元与集成测试；未触碰 1224 / 1221；未修改 `docs/product/` 冻结文档

## 2. 必跑检查（本地自检）

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| 格式 | `cargo fmt --all -- --check` | 通过（exit 0） |
| 静态检查 | `cargo clippy --workspace --all-targets -- -D warnings` | 通过（exit 0，无告警） |
| 迁移正向 | `MIGRATION_DATABASE_URL=... cargo run --bin migrate`（全新库 `hope_ci`） | 成功；`_sqlx_migrations` 记录 `20261224093000 create product module success=t`，生成 6 张业务表 |
| 迁移回退/重放 | `psql -f ...down.sql && psql -f ...up.sql`；集成测试 `migration_down_then_up_reversible` | 通过 |
| 测试 | `DATABASE_URL=... cargo test --workspace` | 55 passed / 0 failed（6 单元 + 49 集成） |

测试分布：

| 测试目标 | 数量 | 说明 |
| --- | --- | --- |
| `shop-domain` 单元测试 | 6 | 编码/名称/价格/图片/规格/定时时间/生成码校验 |
| `category_tests` 集成 | 11 | 分类 CRUD、排序移动、占用拦截、启停可见性、分类图/素材/元数据、空分类、迁移回退 |
| `product_admin_tests` 集成 | 26 | 草稿、SPU/SKU 编码、规格、价格、初始库存、素材、并发锁、只读、权限、未联通桩、F-01 回归（仅名称草稿→加规格不查询 08；已提交初始库存/非草稿仍校验 08） |
| `product_mp_tests` 集成 | 8 | 小程序列表分页/搜索/排序/售罄/下架、价格排序可售最低价、销量降级 |
| `schedule_tests` 集成 | 4 | 定时下架执行、定时上架失败与通知、时间/状态规则、覆盖取消与权限 |

> 集成测试每个用例创建独立 schema 并执行全部 `.up.sql`；未配置 `DATABASE_URL`/`TEST_DATABASE_URL` 时打印跳过提示并返回。CI 配置 PostgreSQL 17 service 与 `DATABASE_URL`，不会跳过。

F-01 回归测试：

- `f01_draft_only_name_then_add_specs_skips_inventory_for_unsubmitted_draft_sku`：仅名称草稿 → 添加 3×4 规格 → 生成 12 个编码；移除默认 SKU 不查询 08，默认 SKU 软删；`initial_stock=0` 边界同样不查询 08。
- `f01_unconnected_inventory_allows_unsubmitted_draft_specs_but_checks_initialized_sku`：08 未联通桩下上述流程成功；`initial_stock=8` 草稿 SKU 与非草稿 SKU 移除仍查询 08 并返回 503 `INVENTORY_NOT_CONNECTED`。

## 3. §8 验收断言覆盖情况

### 3.1 正常路径（27 条）

| ID | 状态 | 覆盖说明 / 未覆盖原因 |
| --- | --- | --- |
| AC-N-01 | 覆盖 | `category_tests::ac_n_01_category_sort_changes_mp_order`（改 sort_no 后小程序顺序） |
| AC-N-02 | 覆盖 | `ac_n_02_*`：新建二级、商品数 0、默认启用、小程序立即可见（无缓存，60s 内满足） |
| AC-N-03 | 覆盖 | `product_admin_tests::ac_n_03_*`：仅填名称草稿保存成功、后台可见、小程序不可见；F-01 回归覆盖「仅名称草稿→加规格」组合流程 |
| AC-N-04 | 覆盖 | `ac_n_04_*`：3×4 生成 12 个 `SKU-20261219-001..012`，价格空并逐行提示；F-01 回归覆盖默认 SKU 移除不查询 08 |
| AC-N-05 | 覆盖 | `ac_n_05_n_10_*`：8900/9900/12900 → 后台与小程序 `¥89.00–¥129.00` |
| AC-N-06 | 覆盖 | `ac_n_06_*`：必填齐全 + 6 SKU 有价上架，写 published_at，小程序可访问 |
| AC-N-07 | 覆盖 | `schedule_tests::ac_n_07_*`：定时标签、到点变已下架、详情提示已下架（注入时钟执行） |
| AC-N-08 | 覆盖 | `product_mp_tests::ac_n_08_*`：下架后列表立即消失、详情 409 `商品已下架` |
| AC-N-09 | 覆盖 | `ac_n_09_*`：A 库存 12 可选、B 库存 0 售罄、总库存 12（fake 08） |
| AC-N-10 | 覆盖 | `ac_n_05_n_10_*`：SKU 数 6、价格区间、总库存 43 与后台/小程序一致 |
| AC-N-11 | 覆盖 | `ac_n_11_*`：已下架软删、默认列表不显示、`deleted=true` 可见、SPU 仍占用 |
| AC-N-12 | 覆盖 | `ac_n_12_*`：38 件首屏 20、第二页 18、去重无重复 |
| AC-N-13 | 覆盖 | `ac_n_13_*`：空分类软删、后台列表消失、新建商品挂该分类被拒 |
| AC-N-14 | 部分覆盖 | `product_image_meta_and_carousel_limits` 覆盖 1200×1200 主图保存与 600×600 拒绝；**真实 OSS 直传与原图保留属 05/OSS，未联通** |
| AC-N-15 | 覆盖 | `ac_n_15_*`：女装整组下移、6 个二级归属/顺序不变、其他一级顺序不变 |
| AC-N-16 | 部分覆盖 | `category_local_image_600_jpg_updates_mp_tree_and_empty_category` 覆盖 600×600 校验与分类图更新后 MP 树即时反映；**60s 传播无缓存/CDN 可测，真实 OSS 上传未联通** |
| AC-N-17 | 覆盖 | `ac_n_17_*`：生成 `SPU-20261219-001`，保存第一件后再生成 `-002`（按库内已有编码顺延，未保存不预留） |
| AC-N-18 | 覆盖 | `ac_n_18_*`：已上架 SPU 只读；`ac_e_18_*` 软删商品编码仍占用 |
| AC-N-19 | 覆盖 | `ac_n_19_n_20_n_21_*`：搜索「针织」返回 A/B 不含已下架 C，按综合排序 |
| AC-N-20 | 覆盖 | 同上：价格升序 89→399、降序 399→89、综合恢复上架时间倒序；另测最低可售 SKU 价格 |
| AC-N-21 | 覆盖 | 同上：销量排序可用、`sales_pending=true`、顺序与综合一致、不报错 |
| AC-N-22 | 部分覆盖 | `ac_n_22_*`：非创建人 `product:write` 保存成功、updated_by 更新、OperationLogGateway 记录操作人与前后值；**持久化操作日志属 09，默认仅 tracing** |
| AC-N-23 | 部分覆盖 | `ac_n_23_e_07_*`：定时上架失败保持草稿、清空任务、列表 `schedule_failed=true`、原因、通知网关收到创建人+管理员各 1 条；**真实站内消息服务未实现** |
| AC-N-24 | 覆盖 | `ac_n_24_*`：999999999 分保存成功并显示 `¥9,999,999.99` |
| AC-N-25 | 部分覆盖 | `ac_n_25_*`：2 SKU 初始 12/8 触发 2 次 `initial-stock`（同键 `initial:{product_id}`）、回显 12/8、01 表无库存列；**真实 08 未联通，桩返回未联通且不伪造** |
| AC-N-26 | 部分覆盖 | `ac_n_26_*`：`exclude_member_discount=true` 落库；**10 会员折扣跳过该商品未实现（10 模块范围外）** |
| AC-N-27 | 部分覆盖 | `ac_n_27_*`：主图/轮播 `asset_id` 落库且 URL 来自素材服务、AssetGateway 引用登记（fake 引用数 +1）；**真实 05 未联通** |

### 3.2 异常与边界（25 条）

| ID | 状态 | 覆盖说明 / 未覆盖原因 |
| --- | --- | --- |
| AC-E-01 | 覆盖 | `ac_e_01_*`：216 组合阻止，提示「当前组合 216 个，超过上限 200」，不落库 |
| AC-E-02 | 覆盖 | `ac_e_02_*`：第二次上架 409「商品已上架」，published_at/version 不变 |
| AC-E-03 | 覆盖 | `ac_e_03_*`：旧 version 保存 409 `VERSION_CONFLICT`「内容已被他人更新，请刷新后重试」，不覆盖 |
| AC-E-04 | 覆盖 | `ac_e_04_*`：18 个商品阻止删除，提示含 18 与商品 |
| AC-E-05 | 覆盖 | `ac_e_05_*`：6 个二级阻止删除一级，提示先删除或迁移二级分类 |
| AC-E-06 | 覆盖 | `schedule_tests::ac_e_06_*`：3 分钟定时 400 `SCHEDULE_TIME_TOO_SOON` |
| AC-E-07 | 覆盖 | `ac_n_23_e_07_*`：模拟主图被删后定时上架失败，保持草稿、记录原因、列表标失败（通知为 fake） |
| AC-E-08 | 覆盖 | `ac_e_08_*`：XXL 已提交初始库存 8，取消规格值 409「该规格下有 8 件库存」并确认查询 08；库存 0 后移除并软删，编码不可复用 |
| AC-E-09 | 覆盖 | `ac_n_24_*`：整数分 0/-1/1000000000 拒绝、89.00=8900 通过；89.005 小数在整数分契约下由 JSON 反序列化拒绝，未单独断言前端范围提示 |
| AC-E-10 | 覆盖 | `ac_e_10_e_19_*`：SKU 编码中文/空格/33 位 400 且字段 `code` |
| AC-E-11 | 覆盖 | `ac_e_11_*`：软删 SKU 编码被占用，提示「编码已被占用（含已删除 SKU）」 |
| AC-E-12 | 部分覆盖 | 后端空分类列表 `total=0 / items=[] / has_more=false` 已覆盖；**小程序空态 UI 未实现（前端不在本任务）** |
| AC-E-13 | 未覆盖 | 弱网第二页失败保留首屏并重试属小程序前端交互；本任务未实现前端 |
| AC-E-14 | 覆盖 | `ac_e_14_*`：全部库存 0 → `all_sold_out=true`、`purchasable=false`、SKU/规格值全标售罄 |
| AC-E-15 | 部分覆盖 | 后端已下架详情返回 409 `PRODUCT_OFF_SALE`「商品已下架」；**前端「返回分类」交互未实现** |
| AC-E-16 | 覆盖 | `ac_e_16_*`：已上架改规格 409「上架后规格只读，下架后可编辑」；改 SKU 编码 409 `SKU_CODE_READONLY` |
| AC-E-17 | 覆盖 | `category_image_asset_reference_and_validation`：500×500 与 3MB 分类图 400 且不落库（基于元数据校验；真实 OSS 上传未联通） |
| AC-E-18 | 覆盖 | `ac_e_18_*`：软删商品 SPU 编码仍占用，字段级错误 |
| AC-E-19 | 覆盖 | `ac_e_10_e_19_*`：SPU 编码中文/空格/33 位 400 且字段 `spu_code` |
| AC-E-20 | 部分覆盖 | 后端搜索无结果返回空列表、`has_more=false`；**前端「未找到相关商品 + 清除搜索」UI 未实现** |
| AC-E-21 | 覆盖 | `ac_e_20_e_21_e_22_*`：关键词 `%`/`_` 按字面匹配，不返回全量、不报错 |
| AC-E-22 | 覆盖 | 同上：搜索词命中已下架商品时结果不含已下架商品 |
| AC-E-23 | 覆盖 | `ac_e_23_*`：销量排序 `sales_pending=true`、按 0 降级、分页正常 |
| AC-E-24 | 覆盖 | `ac_e_24_*`：无 `product:write` / `product:schedule` 更新与定时返回 403 `FORBIDDEN`、数据不变；失败日志写 tracing（未持久化到 09） |
| AC-E-25 | 覆盖 | `ac_e_25_*`：草稿未填初始库存保存/取消不调用 08（fake 调用数 0） |

### 3.3 未覆盖项汇总与原因

1. **前端页面与交互**：AC-E-12 空态 UI、AC-E-13 弱网重试、AC-E-15 返回分类按钮、AC-E-20 搜索空态与清除搜索；本任务仅后端主链路。
2. **真实外部服务**：08 初始入库/可用库存、05 素材选择器/引用、02/09 站内消息、09 操作日志与鉴权；已以 trait/请求头隔离，测试使用 fake 或未联通桩，不伪造真实联调结果。
3. **OSS 直传与原图保留**：AC-N-14 / AC-N-16 的 OSS 上传、HEAD 校验与原图保留归 05/OSS，未实现；01 仅校验传入元数据并保存 URL/asset_id。
4. **下游模块联动**：AC-N-26 中 10 会员折扣跳过、AC-N-27 中 05 真实引用计数、AC-N-25 中 08 真实入库单与流水均需对应模块落地后联调。
5. **小数价格 89.005 的前端范围提示**：后端整数分契约下 JSON 反序列化拒绝，未单独断言前端提示文案。

## 4. 冻结文档与边界核对

- `docs/product/` 23 份冻结文档未修改（`git diff --stat docs/product/` 为空）。
- 未实现 01 以外模块、未建 01 以外业务表；未触碰 1224 / 1221 仓库。
- 迁移与应用账号分离通过 `DATABASE_URL` / `MIGRATION_DATABASE_URL` 环境变量约定，`.env.example` 仅占位符。
- 文档口径偏差 13 项已确认（2026-12-24），见 [TECH.md](TECH.md) §3.4。

提交历史核对（2026-12-24）：`main` 实际线性历史为 `4c6f7ee` → `f72e3d8` → `49a90d5` → `b4e146a` → `8501e5e`，未压平、未变基、未重写；当前验收工作区为浅克隆（`.git/shallow` 含 `49a90d5`、`b4e146a`），故本地 `git log` 仅显示 `b4e146a` 为 grafted，远端 GitHub API 与 `origin/main` 均确认完整父链存在。

## 5. 待独立验证与验收事项

| 事项 | 状态 | 责任 |
| --- | --- | --- |
| 独立复核 01 实现、迁移、权限与数据一致性 | 待进行 | 质量负责人 |
| 独立验收 01 后端主链路 | 未验收 | 质量负责人 / 负责人 |
| 产品确认 [TECH.md](TECH.md) §3.4 的 13 项实现口径/偏差 | 已确认（2026-12-24），内容按现实现保留 | 产品 / 负责人 |
| F-01 修复（未提交初始库存的草稿 SKU 移除不查询 08） | 已修复，55 项测试通过；待独立复核 | 03 / 质量负责人 |
| 远端 CI（fmt / clippy / migrate / test） | 已通过：F-01 修复提交 `8501e5e`，[run 51589815821](https://github.com/hopezhongyuan/hope_rust_traeteam_1220/actions/runs/51589815821) `success`（Format / Clippy / Migration forward / Test 全绿）；历史提交 `f72e3d8` / `49a90d5` / `b4e146a` 均通过 | 质量负责人复核 |

---

# 08 库存模块自检（2026-12-24）

> 本节为 03 自检记录，**自检不等于验收**；独立复核与验收由质量负责人完成。冻结需求 [product-08-requirements.md](docs/product/product-08-requirements.md) v0.4 §8 实际列 15 条正常 + 21 条异常（任务描述为 14 / 19，存在口径差异，按需求文档 §8 全覆盖）。

## 6. 必跑检查（本地自检）

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| 格式 | `cargo fmt --all -- --check` | 通过（exit 0） |
| 静态检查 | `cargo clippy --workspace --all-targets -- -D warnings` | 通过（exit 0，无告警） |
| 迁移正向 | `MIGRATION_DATABASE_URL=... cargo run --bin migrate`（全新库 `hope_ci`） | 成功；`_sqlx_migrations` 记录 `20261224093000` 与 `20261224120000` 均 `success=t`，共 16 张业务表（01 的 6 张 + 08 的 10 张） |
| 迁移回退/重放 | `psql -f ...down.sql && psql -f ...up.sql`；集成测试 `inventory_migration_down_then_up_reversible` | 通过（up → down → up 及 down → up 均成功） |
| 测试 | `DATABASE_URL=... cargo test --workspace` | 88 passed / 0 failed（6 单元 + 82 集成） |
| 远端 CI | push `main`（实现提交 `2a9fccf`），[run 51597544482](https://github.com/hopezhongyuan/hope_rust_traeteam_1220/actions/runs/51597544482) | `success`（Format check / Clippy / Migration forward / Test 全部通过） |

测试分布（08 新增 33 项）：

| 测试目标 | 数量 | 说明 |
| --- | --- | --- |
| `inventory_tests` 集成 | 31 | §8 正常/异常断言、并发、约束、草稿过期、2 年保留期、迁移回退、初始入库 |
| `inventory_gateway_tests` 集成 | 2 | 01 `InventoryGateway` 真实实现联调（AC-N-25、AC-E-25） |
| 既有 01 测试 | 55 | 全部保持通过（6 单元 + 49 集成），未回归 |

## 7. §8 验收断言覆盖（08）

### 7.1 正常路径（15 条）

| ID | 状态 | 覆盖说明 / 未覆盖原因 |
| --- | --- | --- |
| INV-N-01 | 覆盖 | `inv_n_01_stock_in_increases_on_hand_and_writes_ledger`：入库 100 → 在库 100/锁定 0/可用 100，流水 +100（0→100） |
| INV-N-02 | 覆盖 | `inv_n_02_stock_out_decreases_on_hand_and_writes_negative_ledger`：出库 30 → 70，流水 −30（100→70） |
| INV-N-03 | 覆盖（后端） | `inv_n_03_stocktake_loss_updates_balance_and_submitted_doc_is_readonly`：快照 70 实盘 65 → 盘亏 −5、在库 65、提交后 PATCH/DELETE 409 `DOC_NOT_DRAFT`；**前端只读展示未覆盖（无 08 前端）** |
| INV-N-04 | 覆盖 | `inv_n_04_locked_stock_is_not_available_for_stock_out`：在库 70 锁定 20 → 可用 50，出库 51 被拒、50 成功 |
| INV-N-05 | 覆盖（后端） | `inv_n_05_n_06_low_and_zero_stock_filters_and_summary`：可用 8 命中低库存且标 `low_stock`；**前端筛选交互未覆盖** |
| INV-N-06 | 覆盖（后端） | 同上：可用 0 命中零库存、`stock_status=zero_stock`；**前端筛选交互未覆盖** |
| INV-N-07 | 覆盖（后端） | `inv_n_07_search_spu_sku_category_and_pagination_total`：1,284 SKU，按商品名/SPU/SKU+分类筛选，分页 total 与尾页条数联动；**前端翻页交互未覆盖** |
| INV-N-08 | 覆盖（后端） | `inv_n_08_ledger_fields_and_continuity`：流水类型/数量/前后值/单据号/操作人/时间齐全；**前端展示未覆盖** |
| INV-N-09 | 覆盖 | `inv_n_09_n_10_n_11_lock_deduct_and_release_contract`：锁库 20 → 在库不变、锁定 20、可用 80 |
| INV-N-10 | 覆盖 | 同上：扣减 20 → 在库/锁定各减 20，写 `deduct` 流水 |
| INV-N-11 | 覆盖 | 同上：释放 20 → 锁定减 20、可用恢复，写 `unlock` 流水 |
| INV-N-12 | 覆盖 | `inv_n_12_zero_diff_stocktake_submits_without_ledger`：差异 0 → 单据提交、余额不变、无 gain/loss 流水 |
| INV-N-13 | 覆盖 | `inv_n_13_doc_numbers_sequential_and_unique_per_day`：`RK/CK/PD20261219` + 001/002，连续唯一；草稿删除后新单为 RK004（不复用） |
| INV-N-14 | 部分覆盖 | `inv_n_14_timeout_release_is_called_by_03_and_idempotent`：锁定保持（08 不自动释放）且 03 调用释放后恢复、重复释放返回原结果；**03 订单超时判定模块未实现，仅按契约测试** |
| INV-N-15 | 覆盖 | `inv_n_15_initial_stock_creates_one_order_and_two_initial_ledgers` + `ac_n_25_real_inventory_gateway_initial_stock_and_available_read`：P1 两 SKU 依次初始入库 → 1 张 `source_type=initial/source_id=P1` 单据（2 行明细）、+12/+8 两条 `initial` 流水、可用 12/8 |

### 7.2 异常与边界（21 条）

| ID | 状态 | 覆盖说明 / 未覆盖原因 |
| --- | --- | --- |
| INV-E-01 | 覆盖 | `inv_e_01_insufficient_stock_rejects_whole_out_order`：可用 70 出库 80 → 409 `INSUFFICIENT_STOCK` + 可用 70，余额/流水不变，草稿保留 |
| INV-E-02 | 覆盖 | `inv_e_02_concurrent_stock_out_only_one_succeeds`：可用 70 并发两笔各 50 → 仅一笔成功、另一笔 409，最终在库 20 |
| INV-E-03 | 覆盖 | `inv_e_03_db_check_constraints_reject_negative_and_invalid_balance`：`on_hand=-1` 被 DB CHECK 拒绝并回滚；`locked>on_hand` 被拒；幂等键唯一/单据号唯一约束均验证 |
| INV-E-04 | 覆盖 | `inv_e_04_stale_snapshot_blocks_submit_until_recalculate`：快照 70 期间出库 5 → 直接提交 409 `SNAPSHOT_STALE` 且无流水；重算后差异 0 提交成功 |
| INV-E-05 | 覆盖 | `inv_e_05_e_06_repeated_submit_is_idempotent`：入库单重复提交 3 次均返回原单据，只入库一次 |
| INV-E-06 | 覆盖 | 同上：出库单重复提交 3 次均返回原结果，只扣减一次 |
| INV-E-07 | 覆盖（后端） | `inv_e_07_e_16_permissions_enforced_server_side`：只读权限调用入库提交 403 `FORBIDDEN`、不落库；**失败日志仅 `tracing::warn!`，09 持久化操作日志未实现** |
| INV-E-08 | 覆盖 | `inv_e_08_e_09_invalid_qty_returns_field_errors`：出库数量 0/−5 → 400 字段 `qty` 不落库；另覆盖出库原因必填/枚举 400 |
| INV-E-09 | 覆盖 | 同上：盘点实盘 −1 → 400 字段 `actual_qty`，实盘保持为空 |
| INV-E-10 | 覆盖 | `inv_e_10_stocktake_gain_updates_balance_and_ledger`：快照 10 实盘 20 → 盘盈 +10、余额 20、流水 +10，提交备注落库 |
| INV-E-11 | 覆盖 | `inv_e_11_locked_stock_cannot_be_used_by_stock_out`：在库 100 锁定 100 出库 1 → 409 可用 0，锁定不变 |
| INV-E-12 | 覆盖 | `inv_e_12_e_19_stocktake_draft_lock_blocks_second_draft`：同 SKU 已有草稿再建 → 409 `STOCKTAKE_DRAFT_EXISTS`，仅 1 张草稿、1 条锁 |
| INV-E-13 | 覆盖 | `inv_e_13_submitted_stock_in_cannot_be_edited_or_deleted`：已提交入库单 PATCH/DELETE → 409 `DOC_NOT_DRAFT`，数据与余额不变 |
| INV-E-14 | 覆盖 | `inv_e_14_concurrent_submit_same_order_only_applies_once`：同单据并发提交两次均 200，只入库一次、1 条流水 |
| INV-E-15 | 覆盖 | `inv_e_15_repeated_release_returns_original_result`：重复释放 2 次返回原结果，锁定不重复减少，1 条 unlock 流水 |
| INV-E-16 | 覆盖 | `inv_e_07_e_16_permissions_enforced_server_side`：无 `inventory:read` 打开台账 → 403 且不返回库存数据 |
| INV-E-17 | 部分覆盖 | `inv_e_17_expired_drafts_cleaned_and_return_doc_expired`：草稿回拨 31 天 → 打开/提交返回 404 `DOC_EXPIRED` 并清理，盘点草稿释放锁，已提交单据不受影响；**`shop-api` 每小时后台清理任务的定时触发未单独集成测试（访问时清理已测）** |
| INV-E-18 | 部分覆盖 | `inv_e_18_ledger_older_than_two_years_not_returned`：3 年前流水/单据查询无结果，流水提示「仅保留近 2 年」、单据 404 `DOC_ARCHIVED`；**归档清理任务与 2 年前数据物理清理未实现（仅查询层过滤）** |
| INV-E-19 | 覆盖 | `inv_e_12_e_19_stocktake_draft_lock_blocks_second_draft`：全盘草稿含 SKU-A 后再建单 SKU 草稿 → 409，草稿 1 张、锁表仅 1 条 |
| INV-E-20 | 覆盖 | `inv_e_20_e_21_initial_stock_concurrency_and_validation`：同 product_id+sku_id 并发 2 次 + 顺序重放 → 1 张单、1 条 initial 流水、库存只加 1 次，返回同一 ledger_id |
| INV-E-21 | 覆盖 | 同上：qty 0/1000 → 400 `INVALID_QTY`；SKU 不属于商品 → 409 `SKU_PRODUCT_MISMATCH`；不存在 SKU → 404 `SKU_NOT_FOUND`，均不建单不入账 |

### 7.3 01 联调断言（AC-N-25 / AC-E-25）

| ID | 状态 | 覆盖说明 / 未覆盖原因 |
| --- | --- | --- |
| AC-N-25（真实 08） | 覆盖（后端进程内） | `ac_n_25_real_inventory_gateway_initial_stock_and_available_read`：`SqlInventoryGateway` 默认替换桩，01 保存 2 SKU 初始 12/8 → 08 生成 1 张 `source_type=initial/source_id=product_id` 单据（2 行明细），2 条 `initial` 流水，01 详情/列表读真实 08 可用 12/8、`inventory_connected=true`、01 表无库存字段；重放同 SKU 返回原结果不重复入库；**HTTP 跨进程调用未使用（同库进程内）；01 前端未重新验证** |
| AC-E-25（真实 08） | 覆盖（后端进程内） | `ac_e_25_unsaved_initial_stock_does_not_create_inventory_docs`：填初始库存但保存失败 400 → 08 无入库单/流水/余额；未填初始库存草稿保存/修改 → 08 仍无任何数据；**01 前端取消交互未重新验证** |

### 7.4 未覆盖项汇总与原因（08）

1. **08 前端页面与交互**：台账/入库/出库/盘点/流水页面、弹层与 403 页属前端任务，本次仅实现后端；§8 中断言的前端展示/交互部分未验证。
2. **03 订单实际联调**：03 模块未实现；锁库/扣减/释放仅按 §11 契约提供内部接口与测试，INV-N-14 的超时释放在真实订单链路中未验证。
3. **09 鉴权与操作日志**：内部接口 `inventory:internal` 与后台权限仍为 `x-operator-id`/`x-permissions` 请求头适配；操作日志仅 `tracing`，未持久化；403 失败日志未落 09。
4. **归档清理任务**：单据/流水超 2 年仅在查询层过滤并提示，未实现物理归档/清理任务；E-17 的后台定时清理任务未单独等待触发验证（访问时清理已验证）。
5. **文档口径差异**：任务描述「14 正常 / 19 异常」与冻结需求 §8 的 15/21 不一致，按需求文档执行；冻结文档 §0.6/§1.1 写内部接口不实现，本次按任务授权实现并记录于 [TECH.md](TECH.md) §9.4。
6. **05 素材未改动**；1224 / 1221 仓库未触碰；冻结文档 `docs/product/` 未修改。

---

# 05 素材模块自检（2026-12-24）

## 8. 必跑检查（本地自检）

环境：PostgreSQL 17.12（本地独立测试库，每个测试创建独立 schema 并执行全部迁移）；Rust 1.96.0；`DATABASE_URL=postgres://postgres:postgres@127.0.0.1:5432/hope_test`；OSS 使用显式测试替身 `FakeOss`（真实 `RealOssGateway` 未联调，见 §8.4）。

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| 格式 | `cargo fmt --all -- --check` | 通过 |
| 静态检查 | `cargo clippy --workspace --all-targets -- -D warnings` | 通过 |
| 迁移 | `MIGRATION_DATABASE_URL=... cargo run --bin migrate` | 通过；4 张素材表落库，down → up 由 `asset_migration_down_then_up_reversible` 覆盖 |
| 测试 | `cargo test --workspace` | 137 项通过（11 单元 + 126 集成），0 失败 |

05 新增测试：`crates/api/tests/asset_tests.rs` 36 项、`crates/api/tests/asset_gateway_tests.rs` 7 项、domain 单元 3 项、infra OSS 单元 2 项；另 08 盘点 D4 新增 1 项集成测试。

远端 CI：初始实现提交 `d87d066` 已推送 `main`，[run 51603046384](https://github.com/hopezhongyuan/hope_rust_traeteam_1220/actions/runs/51603046384) `success`（Format / Clippy / Migration forward / Test 全绿；PostgreSQL 17 service）。独立验收整改 D1–D4 的提交与 CI 见 §9。

## 8.1 正常路径（12 条）

| ID | 状态 | 测试 / 证据 |
| --- | --- | --- |
| ASSET-N-01 | 覆盖 | `asset_n_01_upload_into_group_and_list_fields`：分组「商品主图」上传 1240×1240、422195 字节（412.30 KB）jpg → 入库成功、尺寸/字节/引用数 0/分组/列表/分组计数 1/`asset.upload` 日志 |
| ASSET-N-02 | 覆盖（01 真实联调） | `asset_n_02_product_main_image_creates_real_reference`：`new_with_real_assets`，商品保存主图 `asset_id` → 素材 `ref_count=1`，来源 `product/spu/SPU-1042/main_image` |
| ASSET-N-03 | 覆盖（以 01 商品轮播契约替代 06 装修） | `asset_n_03_product_carousel_refs_sync_on_update_and_delete`：3 图保存 → 3 条引用各 +1，URL 返回；更新移除 2 张 → 引用依次解除；删除商品 → 引用归 0 可删素材。**06 装修模块未实现，见 §8.4** |
| ASSET-N-04 | 覆盖 | `asset_n_04_rename_asset_and_audit_log`：`IMG_2041.jpg` → `首页主图-01`，其他字段不变，日志记录前后名称与操作人 |
| ASSET-N-05 | 覆盖 | `asset_n_05_batch_move_group_keeps_references`：3 张批量移动到「商品主图」，`group_id` 更新、引用不变、分组计数迁移 |
| ASSET-N-06 | 覆盖 | `asset_n_06_delete_empty_group`：空分组「临时素材」删除成功，列表不再出现，写 `asset_group.delete` 日志 |
| ASSET-N-07 | 覆盖 | `asset_n_07_soft_delete_hidden_by_default_visible_in_deleted_filter`：软删成功，默认列表不可见、`status=deleted` 可见，`deleted_by` 写入，分组计数 -1 |
| ASSET-N-08 | 覆盖 | `asset_n_08_preview_shows_ref_count_and_sources`：商品与装修 2 处引用 → 详情 `ref_count=2` 且列出两来源对象与位置 |
| ASSET-N-09 | 覆盖 | `asset_n_09_search_and_combined_filters`：`keyword=banner`（忽略大小写）+ `ext=jpg` + `width=1200&height=600` 仅命中 2 条；分组/分页/`jpeg` 归一验证 |
| ASSET-N-10 | 覆盖 | `asset_n_10_retry_reuses_idempotency_key_and_single_record`：对象缺失回调失败 → 任务 failed；同幂等键重试成功 → 仅 1 条素材，重放返回同一 ID |
| ASSET-N-11 | 覆盖 | `asset_n_11_duplicate_names_allowed_with_independent_refs`：两张同名 `banner.jpg` 生成不同 ID，引用互不影响 |
| ASSET-N-12 | 覆盖（记录/原图 URL 数据层） | `asset_n_12_superadmin_can_query_soft_deleted_20_days`：软删 20 天后记录与原图 URL/`deleted_at` 可追溯；默认列表与选择器不可见（picker `selected_ids` 409）；**真实 OSS 原图 URL 可访问性未联通验证** |

## 8.2 异常与边界（19 条）

| ID | 状态 | 测试 / 证据 |
| --- | --- | --- |
| ASSET-E-01 | 覆盖 | `asset_e_01_file_too_large_rejected`：6.2MB → 413 `ASSET_TOO_LARGE`，不建任务/素材，提示 ≤5MB |
| ASSET-E-02 | 覆盖 | `asset_e_02_gif_extension_rejected`：`a.gif` → 415 `ASSET_TYPE_UNSUPPORTED`，不建任务 |
| ASSET-E-03 | 覆盖 | `asset_e_03_fake_jpg_with_gif_content_rejected_by_real_mime`：`a.jpg` 实为 GIF → 415 `ASSET_MIME_MISMATCH`，任务 failed `error_code` 落库，不入库 |
| ASSET-E-04 | 覆盖（含 01 真实联调） | `asset_e_04_referenced_asset_cannot_be_deleted`（内部引用）+ `asset_e_04_product_main_image_reference_blocks_delete_and_releases`（真实商品主图）：409 `ASSET_IN_USE` 返回来源，素材仍 active 可用；解除后可删 |
| ASSET-E-05 | 覆盖 | `asset_e_05_non_empty_group_cannot_be_deleted`：分组 42 张 → 409 `GROUP_NOT_EMPTY`（附 `asset_count=42`），分组保留 |
| ASSET-E-06 | 覆盖 | `asset_e_06_soft_deleted_asset_hidden_in_picker_and_direct_select_409`：软删不出现在选择器搜索；`selected_ids` 直选 409 `ASSET_DELETED` |
| ASSET-E-07 | 覆盖 | `asset_e_07_missing_manage_permission_403_and_failed_log`：无 `asset:manage` 删除 → 403，素材未删，写 `asset.delete.denied` 日志（`OperationLogGateway` + warning） |
| ASSET-E-08 | 覆盖 | `asset_e_08_missing_upload_permission_no_credentials`：无 `asset:upload` 调凭据 → 403，不返回 `upload_url/object_key`，不建任务 |
| ASSET-E-09 | 覆盖（01 真实联调 + 原子同步） | `asset_e_09_product_save_with_deleted_asset_409_no_dangling_reference`：商品保存引用已软删素材 → 409 `ASSET_DELETED`，商品未落库、无悬空引用；内部登记 409；`sync_references` 含失效素材时整体回滚，已有引用不变 |
| ASSET-E-10 | 覆盖 | `asset_e_10_duplicate_group_name_conflict`：已存在「装修」再建 → 409 `GROUP_NAME_DUPLICATE` |
| ASSET-E-11 | 覆盖 | `asset_e_11_invalid_group_name_400`：空名与 21 字 → 400 `GROUP_NAME_INVALID`（新建与重命名） |
| ASSET-E-12 | 覆盖（含 D1 配额） | `asset_e_12_batch_over_20_rejected_whole_batch`：21 张 → 400 `BATCH_LIMIT`，整批不建任务；20 张按单账号剩余额度拒绝 429 `UPLOAD_CONCURRENCY_LIMIT`；额度内 3 张批量成功，用尽后再批量 429 remaining=0 |
| ASSET-E-13 | 覆盖 | `asset_e_13_small_image_allowed_with_size_hint`：400×400 允许入库，返回并持久 `size_warning` 含 ≥600px |
| ASSET-E-14 | 覆盖（后端可选项语义） | `asset_e_14_picker_limit_marks_remaining_unselectable`：多选上限 1 且已选 1 → `limit_reached=true`，其余素材 `selectable=false`、`unselectable_reason="已达上限"`；超上限 `selected_ids` 400 `SELECTION_LIMIT`。**前端置灰/提示交互未验证** |
| ASSET-E-15 | 覆盖 | `asset_e_15_unregister_refs_decrement_then_asset_deletable`：2 处引用先后解除 2→1→0，减至 0 后才可删除；商品/分类/轮播删除在 gateway 测试覆盖 |
| ASSET-E-16 | 覆盖 | `asset_e_16_replace_url_unsupported_and_original_unchanged`：PATCH 传 `url` → 400 `ASSET_REPLACE_UNSUPPORTED`，原图、`object_key`、引用均不变 |
| ASSET-E-17 | 覆盖 | `asset_e_17_fourth_concurrent_upload_rejected_429`：同账号 3 个 pending 后第 4 个 → 429 `UPLOAD_CONCURRENCY_LIMIT`，前 3 个任务保持 pending 不受影响；其他账号不受影响 |
| ASSET-E-18 | 覆盖 | `asset_e_18_restore_endpoint_disabled_404`：软删 10 天调用恢复 → 404 `ASSET_RESTORE_DISABLED`，数据保持 deleted |
| ASSET-E-19 | 覆盖（超管标识为请求头适配） | `asset_e_19_purge_requires_super_admin_and_retains_record`：软删 31 天，普通 `asset:manage` 清理 → 403 `SUPER_ADMIN_REQUIRED` 记录保留；补测超管清理成功并删除 OSS 对象 |

## 8.3 额外覆盖（非 §8 断言）

| 测试 | 覆盖点 |
| --- | --- |
| `asset_group_rename_keeps_assets_and_validates_sort` | GRP-03 重命名历史素材归属不变、排序更新、重名 409、分组不存在 404 |
| `asset_e_13` / `asset_picker_single_mode_and_selection_order` | 单选固定上限 1；多选按 `selected_ids` 顺序回填 `asset_id` 与原图 URL；未分组筛选 |
| `asset_oss_not_configured_returns_explicit_error` | OSS 未配置上传凭据 503 `OSS_NOT_CONFIGURED`，不建任务/素材、不伪造成功 |
| `asset_reference_idempotent_and_validation` | 引用登记/解除幂等、非法 module 400、内部接口缺 `asset:internal` 403 |
| `asset_permissions_read_required_and_soft_delete_group_behavior` | 读接口需 `asset:read`；名称 >60 字 400；移动目标分组不存在 404 |
| `asset_gateway_resolve_uses_real_asset_metadata` | 01 读取真实素材尺寸/字节/MIME（400×400 被 01 商品图规则拦截，800×800 通过） |
| `asset_category_image_uses_real_asset_table_and_refs` | 01 分类图走真实素材表、更换/删除分类解除引用、软删素材保存分类图 409 |
| `asset_migration_down_then_up_reversible` | 05 迁移 down → up 可逆与 4 张表校验 |
| `oss::tests::*` | 真实 OSS 适配未配置状态与 V1 PostObject 字段/签名生成单测 |
| `asset_d1_ten_concurrent_tickets_allow_at_most_three` | D1：同账号并发 10 个单张凭据 → 恰好 3 成功、7 个 429 `UPLOAD_CONCURRENCY_LIMIT`，pending=3 |
| `asset_d2_forged_dimensions_rejected_and_webp_decoded` | D2：100×100 JPEG 伪报 1200×1200 → 400 `ASSET_DIMENSION_MISMATCH` 不落素材、任务 failed；PNG 同样拒绝；WebP 真实宽高通过；如实 100×100 可入库 |
| `asset_d3_category_commit_failure_rolls_back_references` | D3：延迟约束触发器强制分类更新/软删提交失败 → 补偿恢复原素材引用，无悬空引用、分类状态不变 |
| `asset_gateway_resolve_uses_real_asset_metadata`（扩充） | D2 联调：100×100 伪报 1200×1200 上传被拒，01 无素材可引用；真实 400×400 被 01 商品图规则拒绝、800×800 通过 |

## 8.4 未覆盖项汇总与原因（05）

1. **05 前端页面与交互**：素材中心网格/列表、上传队列进度与失败重试、预览/重命名/移动/删除二次确认弹层、选择器弹窗置灰与 403 页均属前端任务（04 负责 `admin-web/`）；本次仅实现后端接口与数据层，未改前端目录。
2. **06 装修 / 10 营销真实调用**：06、10 模块未实现；N-03 以 01 商品轮播同契约覆盖多图引用与顺序/解除，06 装修页轮播、10 广告/社区图片保存时的引用登记联调待后续。
3. **真实 OSS Bucket 联通**：`RealOssGateway` 实现 V1 签名与 HEAD/GET Range/DELETE，但本地无真实 OSS 凭证；全部断言通过显式 `FakeOss` 测试替身验证，真实 Bucket 直传、对象读取与清理未实测。
4. **09 鉴权与操作日志持久化**：权限点、超管与内部接口凭证仍通过 `x-operator-id`/`x-permissions` 请求头适配；操作日志仍为 `TracingOperationLogGateway`/测试 `FakeOperationLog`，未落 09 持久化表；失败操作日志为 `OperationLogGateway` 条目 + `tracing::warn!`。
5. **Redis 缓存/限流**：上传并发上限使用 PostgreSQL `upload_task` pending 记录（15 分钟凭据有效期）判定，未接入 Redis；多实例部署下依赖数据库行一致性，足够防超限但非 Redis 计数。
6. **01 引用与主事务跨连接**：01 与 05 同库但 `AssetGateway` 为独立事务；引用同步本身原子，01 主事务提交/初始入库/分类提交失败时通过反向 `sync_references` 补偿回滚（D3 已补齐分类新建/更新/删除并测提交失败补偿）；极端进程崩溃窗口未做异步对账（无 09 日志/对账任务）。
7. **清理入口与恢复**：恢复接口固定 404 `ASSET_RESTORE_DISABLED`；清理仅提供超管后端接口（无前端入口），未验证 30 天定时任务（本期不提供定时清理）。
8. **边界**：1224 / 1221 仓库未触碰；冻结文档 `docs/product/` 未修改；`admin-web/` 未修改；08 已有库存实现仅按 D4 整改增加非 0 差异提交的 confirm/备注强制校验并更新相关测试。

---

# 独立验收整改（D1–D4，2026-12-24）

| 编号 | 修改位置 | 修复内容 | 验证 |
| --- | --- | --- | --- |
| D1 限流与批量绕过 | [service.rs](crates/infra/src/asset/service.rs) `lock_upload_account` / `issue_tickets` / `upload_ticket` / `upload_tickets`、`db_error` | 单张与批量统一走 `issue_tickets`：事务开始取 `pg_advisory_xact_lock(hashtext('asset:upload:{operator_id}')::bigint)`，锁内统计有效 pending 与剩余额度（含批量内重试/失败任务占用计算），按剩余额度插入或整批 429 `UPLOAD_CONCURRENCY_LIMIT`（details `limit/pending/remaining/requested`），批量不再有 `enforce_concurrency=false` 绕过；`uk_task_idem` 冲突映射 409 | `asset_d1_ten_concurrent_tickets_allow_at_most_three`（10 并发 → 3 成功 7 个 429，pending=3）；`asset_e_12_batch_over_20_rejected_whole_batch`（21 批 400；20 批按剩余额度 429；3 批成功、满额再批 429）；`asset_e_17_fourth_concurrent_upload_rejected_429` |
| D2 宽高校验缺失 | [asset.rs](crates/domain/src/asset.rs) `decode_image_dimensions` / `validate_completed_object`、[service.rs](crates/infra/src/asset/service.rs) `complete_upload` | 读取 OSS 对象前 512KB 解析 JPEG SOF / PNG IHDR / WebP VP8X/VP8/VP8L 真实宽高，与客户端上报宽高比对；不一致 400 `ASSET_DIMENSION_MISMATCH`（附 reported/actual）且任务 failed、不入库；无法解码 400 `ASSET_INVALID_IMAGE`；入库与日志使用真实宽高 | `asset_d2_forged_dimensions_rejected_and_webp_decoded`（100×100 伪报 1200×1200 拒绝、PNG 拒绝、WebP 通过、如实 100×100 可入库）；`asset_gateway_resolve_uses_real_asset_metadata`（01 无法引用伪造素材）；domain 单元 `detect_real_mime_and_dimensions`；测试图片夹具改为带真实头部的 JPEG/PNG |
| D3 分类引用无补偿 | [category.rs](crates/infra/src/product/category.rs) `create_category` / `update_category` / `delete_category` | 分类新建、换图、软删在同步 05 引用后，若主事务 SQL 或提交失败调用 `rollback_asset_references` 反向回滚引用；TECH.md §10.4 记录独立事务 + 补偿取舍与极端崩溃窗口 | `asset_d3_category_commit_failure_rolls_back_references`（延迟约束触发器强制 UPDATE 提交失败：分类换图失败保留原图引用、撤销新引用；分类软删失败恢复引用、分类未删） |
| D4 盘点非 0 差异未强制确认/备注 | [stocktake.rs](crates/infra/src/inventory/stocktake.rs) `submit_stocktake` | 非 0 差异（实盘 ≠ 当前在库）提交强制 `confirm=true` 与非空备注，缺失返回 400 `STOCKTAKE_CONFIRM_REQUIRED` / `STOCKTAKE_REMARK_REQUIRED`；0 差异保持兼容；更新既有盘盈/盘亏测试传参 | `inv_d4_stocktake_non_zero_diff_requires_confirm_and_remark`（空对象 400、仅 confirm 400、空白备注 400、齐全 200 并落账）；`inv_n_03`、`inv_e_10`、`inv_n_12`、`inv_e_04` 全量回归通过 |

整改后本地自检：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 通过（11 单元 + 126 集成 = 137，0 失败）；定时/迁移无变更。

整改提交：`e95e35b`（`fix(asset,inventory): 修复验收 D1-D4 并发限流、宽高校验、引用补偿与盘点确认`）已推送 `main`；远端 CI [run 51610047650](https://github.com/hopezhongyuan/hope_rust_traeteam_1220/actions/runs/51610047650) `success`（Format / Clippy / Migration forward / Test 全绿）。
