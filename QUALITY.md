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

1. **05 前端页面与交互**：素材中心网格/列表、上传队列进度与失败重试、预览/重命名/移动/删除二次确认弹层、选择器弹窗置灰与 403 页均属前端任务（04 负责 `admin-web/`）；本次仅实现后端接口与数据层，未改前端目录。（2026-12-25 已补齐独立验收，见下方「05 前端独立验收（2026-12-25）」；此处保留后端自检时的范围说明。）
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

---

# 05 前端独立验收（2026-12-25）

## F-05.0 结论（先写）

- **结论：通过（2026-12-25 D-05-01 定向复验后）**。初验唯一未通过项 **D-05-01（中危，EXIF 旋转 JPEG 被 400 误拒）** 已在 `878b845` 修复；本轮按任务要求仅定向复验该条、未重跑全量，`probe_d0501_reverify.mjs` **8/8 PASS**：UPL-12 原夹具（Orientation=6，原始 1240×800）经原 UI 上传链路成功入库且库内宽高 **800×1240**；同一夹具按原始 1240×800 上报仍 400 `ASSET_DIMENSION_MISMATCH`；伪造宽高仍被拒；方向 1/3/8、MM 大端、畸形 EXIF 与 PNG/WebP 抽测均符合预期；新增回归用例 `jpeg_exif_orientation_swaps_dimensions`（单元）与 `asset_d05_exif_orientation_matches_browser_display_dimensions`（集成）单独运行通过。**无剩余阻断项/失败项。**
- 其余结论沿用初验（`main = 5f433d9`，本轮未重跑）：`npm run test:e2e` **52/52 PASS**；独立探针 API **8/8**、素材库 **16/16**、选择器 **6/6**、上传 **12/13**（唯一失败 UPL-12 已随 D-05-01 关闭，按修复后口径合计 **43/43**）；素材库/分组/筛选/分页、上传（三格式、5MB 边界、单批 20/21、并发 3、429 退避、失败重试幂等）、选择器接入（主图上限 1、轮播上限 9 与顺序、分类图回显/保存/更换）、权限码按钮与 UI 状态均通过。
- 视觉（初验，本轮未重跑）：素材中心（含加载/空/失败/403/已删除）、上传队列（成功/超限/GIF/MIME/批量/429/重试）、选择器（加载/空/失败/403/置灰/角标/上传条）、预览/引用抽屉/各编辑与确认弹层、分类弹层、商品编辑图片区共 **42 个状态**审计：**字号全部落在 TECH §8.1 基线阶梯**（实测 9/9.5/11/12/13/15/17/22/28px），**0 emoji**，**0 pageerror**；console error 仅为用例刻意触发的 400/403/409/415/429/500 与网络中断。
- 缺陷：初验中危 1（D-05-01，已修复并定向复验通过，关闭）、低危 2（D-05-02 只读角色仍显示上传队列菜单、D-05-03 重试失败项包含不可重试项）、观察项 4（替换原图按钮命名、分组创建人/时间未展示、字号文档口径、O-05-04 03 报告 `auth_token` 测试辅助并发建角色偶发撞 `uk_role_name`），见 §F-05.4。
- 验收对象：初验 `main = 5f433d9`；D-05-01 定向复验 `main = 878b845`（仅复验该条，未重跑全量 e2e/其余探针）；工作树未改动产品代码，仅原位更新本文件；未做发布、部署、压测与真实 OSS。

## F-05.1 独立环境与可复现性

| 项 | 实测 |
| --- | --- |
| 数据库 | 全新隔离库 `hope_qa05fe`（PostgreSQL 17.12）；迁移账号 `qa05fe_migrator` / 应用账号 `qa05fe_app` 分离；`migrate` 正向 27 表（含 `asset/asset_group/asset_reference/upload_task`），预置 5 角色/41 权限 |
| 后端 | `cargo build --bin shop-api --bin migrate`（rustc 1.96.0）；`shop-api` 绑 `127.0.0.1:8080`，`DATABASE_URL=qa05fe_app`，`SERVICE_API_TOKEN` 已配；OSS 指向本地替身 `http://oss.local:19000`（`/etc/hosts` 映射 `oss.local`/`hope-assets.oss.local`） |
| 本地存储替身 | `oss_stub.mjs`（Node HTTP）：实现 `POST /` PostObject 表单直传、`HEAD`、`GET`（含 Range）、`DELETE` 与 `/__control`、`/__log`；对象落 `oss-stub/objects/`；**未连接真实 OSS Bucket** |
| 前端 | `admin-web` Vite 5173、`miniprogram` 预览 5174（e2e 需要）；Chrome 157 headless，1440×960；`node_modules` 来自共享缓存 |
| 数据 | `e2e/seed-demo.mjs`（4 一级/11 二级分类、31 商品）+ `seed_assets.mjs` 经真实上传流程（凭据 → 本地替身 → 完成入库）写入 31 条素材（8×800×800 商品主图、装修 9、未分组 14）；超管 `13800000001/AdminPass1` |
| 复现 | `/home/trae/qa05-fe-evidence/run_all.sh`（重置库→种子→52 项 e2e→4 个探针）、`reset_env.sh`、`start_services.sh`、`oss_stub.mjs` |

证据：`logs/00-reset.log`、`logs/00-services.log`、`logs/01-migrate.log`、`logs/02-seed-admin.log`、`logs/03-db-schema.txt`、`logs/04-seed-demo.log`、`logs/05-seed-assets.log`/`json`、`logs/shop-api.log`、`logs/oss-stub.log`。

## F-05.2 范围与逐项结果

### F-05.2.1 素材库（列表/分组/筛选/搜索/分页）

| 项 | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| 网格初载与字段 | 通过 | LIB-01：分组栏全部/未分组/各分组计数与接口一致；卡片展示缩略图、名称、大小、引用数；`fontSizes=11/12/13/28/9.5px`、无 emoji |
| 列表视图 | 通过 | LIB-07：切换列表视图，表头含素材/尺寸/大小/格式/引用/上传人/上传时间/操作，首屏 24 行与网格一致 |
| 搜索 | 通过 | LIB-05：`banner` 包含匹配忽略大小写 6 条（`Home-Banner-*` 等），与接口 total 一致 |
| 格式/尺寸/分组叠加筛选 | 通过 | LIB-05：`banner+jpg` 4 条、`+1240×1240` 3 条、装修+webp 1 条；分页统计同步 |
| 分页 | 通过 | LIB-06：38 条→24/页 2 页（24+14）、下一页切换数据、48/页单页、页码禁用态与 URL 同步 |
| 加载/空/失败态 | 通过 | LIB-02 真实延迟 1.2s 捕获骨架；LIB-04 搜索无结果「未找到匹配的素材」+清除筛选、空分组「该分组还没有素材」；LIB-03 注入 500 展示服务端信息并失败重试恢复 |
| 分组新建/校验/重名 | 通过 | LIB-08：空名/21 字本地 `400 GROUP_NAME_INVALID`；同名「装修」`409 GROUP_NAME_DUPLICATE`；新建成功入栏 |
| 分组重命名/删空 | 通过 | LIB-08：重命名落库并同步分组栏；空分组二次确认硬删后消失 |
| 非空分组删除 409 | 通过 | LIB-08：商品主图 8 张→`409 GROUP_NOT_EMPTY` 弹层展示数量与「去移动素材」，点击后筛选该分组；分组保留 |
| 预览/元信息/复制 URL/引用来源 | 通过 | LIB-09：原图加载（naturalWidth>0）、尺寸/大小/MIME/上传人/object_key/URL；引用来源展示商品主图、轮播图第 2 张、分类配图；复制 URL toast；引用抽屉与跳转商品/分类 |
| 重命名 | 通过 | LIB-10：空/61 字本地拦截；保存后列表与详情更新，ID/URL/object_key/字节数不变 |
| 移动分组 | 通过 | LIB-11：批量 2 个二次确认展示「将移动 2 个素材」，归属与分组计数更新；被引用素材移动后 `ref_count=1` 不变并还原 |
| 软删 30 天与入口 | 通过 | LIB-12/13：单删二次确认、默认列表消失、已删除筛选可见且灰化不可选、无改名/移动/删除/恢复/清理入口、预览提示「保留 30 天；本期不提供恢复或清理入口」；批量 2 个软删落库 |
| 被引用禁删 409 | 通过 | LIB-14：单删被引用素材直接 409 `ASSET_IN_USE` 弹层列来源（商品 `SPU-QA05-*` 主图）且素材保留；混合批量（引用+未引用）409 整批取消、未引用素材仍 active |
| 替换不支持 400 | 通过 | API-04：`PATCH /admin/assets/{id} {url}` → 400 `ASSET_REPLACE_UNSUPPORTED`，原图 URL/object_key 不变；LIB-09 点击「替换原图」仅展示说明、无 PATCH 请求 |
| 宽高不符 400（防伪造） | 通过 | API-02：真实 100×100 伪报 1200×1200 → 400 `ASSET_DIMENSION_MISMATCH`（details actual 100×100 / reported 1200×1200），任务 failed 不建素材；API-03 如实 100×100 入库并返回 `size_warning` |
| 软删 30 天仅超管 purge | 通过 | API-05：普通 `asset:manage`（product_ops）清理 403 `SUPER_ADMIN_REQUIRED` 记录保留；超管未满 30 天 409 `PURGE_NOT_DUE`；回拨 31 天后超管 200 删除记录且 OSS 替身对象 HEAD 200→404；恢复接口 404 `ASSET_RESTORE_DISABLED`；LIB-12/16 已删除页无 purge/恢复入口 |

### F-05.2.2 上传流程

| 项 | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| 上传页与规则提示 | 通过 | UPL-01：拖拽区、jpg/jpeg/png/webp、≤5MB、单批≤20、并发上限 3、空队列提示；视觉审计通过 |
| jpg/png/webp 上传入库 | 通过 | UPL-02：3 张同时上传至商品主图，逐项成功「已入库 #A-*」，分组 +3，尺寸/格式/MIME/分组与服务端一致 |
| 单张 ≤5MB（含边界） | 通过 | UPL-04：6.2MB 本地 413 `ASSET_TOO_LARGE`「超过单张 5MB 上限」未入库、不可重试；UPL-05：恰好 5,242,880 字节 jpg 成功入库（边界放行）；API-01 服务端 413 兜底 |
| 格式/真实 MIME | 通过 | UPL-06：`.gif` 本地 415 `ASSET_TYPE_UNSUPPORTED` 未入库不可重试；UPL-07：`.jpg` 实为 GIF 内容经直传+服务端复核 415 `ASSET_MIME_MISMATCH`，任务失败未入库；API-01 服务端 415 兜底 |
| 单批 ≤20 | 通过 | UPL-08：21 张→横幅 `400 BATCH_LIMIT`「单批最多上传 20 张，本次选择了 21 张，已整批拒绝且未处理任何文件」，队列为空未入库；API-07 服务端 21 条 400 且不建任务 |
| 单账号并发 3 | 通过 | UPL-09：20 张上传时 UI 同时进行峰值 3、排队峰值 17，OSS 替身并发重叠峰值 3，全部成功入库 20 条；API-06：4 个并发凭据 3×200 + 1×429 `UPLOAD_CONCURRENCY_LIMIT`（details limit 3/pending 3/remaining 0），前 3 个保持可用 |
| 超额退避重试 | 通过 | UPL-10：首个凭据请求返回 429 → 任务「排队中」展示「已有 3 个上传任务进行中，排队等待空位（429）」，约 1.2s（实测 1319ms）自动第 2 次请求成功，无需手动操作，仅 1 条素材 |
| 失败重试幂等 | 通过 | UPL-11：拦截 OSS 直传模拟网络中断 → 任务 failed 提示网络中断/未入库、可重试；点击重试后 ticket/complete 复用同一 `idempotency_key`（`upl-*`），成功仅 1 条素材 |
| 400×400 建议尺寸 | 通过 | UPL-03：允许入库并显示「最短边建议 ≥600px（已允许入库，不阻断）」，`size_warning` 落库；API-03 同 |
| 选择器内上传 | 通过 | PICK-06：弹窗内上传成功自动入库并自动选中（角标 1）、归档到商品主图、提示「上传成功已入库并自动选中」；关闭重开素材仍在 |
| EXIF 旋转 JPEG | 通过（定向复验） | 初验 UPL-12 失败 → `878b845` 修复后定向复验：REV-01 原夹具 UI 上传 200 入库且库内 800×1240；REV-02 原始 1240×800 上报仍 400；REV-03 伪造宽高仍 400；REV-04/05/06 方向 1/3/8、MM 大端、畸形 EXIF 均符合预期；详见 D-05-01 修复与定向复验 |

### F-05.2.3 选择器接入（01 商品主图/轮播、分类图）

| 项 | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| 主图单选上限 1 | 通过 | PICK-02：弹窗「单选·上限 1」；选 1 张后其余卡片 `is-disabled`+「已达上限」，点第二张提示「已达选择上限（最多 1 张）」选择仍为 1；取消后可改选；确认回填槽位 asset_id/URL；保存草稿后 `main_image_asset_id/url` 落库且引用 +1（0→1）；重开回显已选与角标 1 |
| 轮播多选上限 9 与顺序 | 通过 | PICK-03：按 9 张指定顺序选择角标 1..9，第 10 张置灰并提示上限；取消第 5 张后重选第 10 张顺序重排为第 9；确认后槽位顺序/URL 一致；保存后 `image_asset_ids/image_urls` 顺序落库、9 张引用各 +1、被取消项不增 |
| 轮播回显与二次改选 | 通过 | PICK-03：重开回显 9 张已选与角标顺序；取消第 1 张后追加新素材为第 9 张并保存，顺序更新落库，旧素材引用回落、新素材 +1 |
| 分类图新建/回显/保存 | 通过 | PICK-04：分类图选择器单选新建分类，槽位/服务端 `image_asset_id/url` 落库、引用 0→1、来源 `category/image`；编辑回显槽位与选择器已选（1/1、角标 1）；不改图保存引用仍为 +1（不重复）；换图后旧图引用 -1、新图 +1；删除分类后新图引用回落 0/0 |
| 选择器状态 | 通过 | PICK-01：真实延迟捕获骨架；无结果空态+清除筛选；注入 500 失败态+重试恢复；注入 403 展示「403 · 缺少 asset:read」；视觉均通过 |
| 软删素材 | 通过 | PICK-05：选中后并发软删，确认返回 409 `ASSET_DELETED`，提示（409/已自动取消选中）且选择器保持打开；软删素材搜索不出现；初始已选被并发软删时打开选择器自动取消选中并提示「已软删（409 ASSET_DELETED）…已自动取消选中」；API-05 按 ID 直选 409 |
| 选择器权限/写入口 | 通过 | API-08：无 asset:read 读列表/选择器/分组 403；只读角色上传凭据/改名/移动/删除/建分组均 403 且数据不变；LIB-15：只读预览无改名/移动/删除按钮 |

### F-05.2.4 UI 状态、权限码与视觉

| 项 | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| 加载/空/失败态 | 通过 | 素材中心 LIB-02/03/04、上传页 UPL-01、选择器 PICK-01、引用抽屉加载/空/错误；点击重试均恢复 |
| 权限码控制按钮 | 通过（附低危 D-05-02） | LIB-15/16：`asset:read` 只读角色隐藏上传素材/新建分组/分组重命名删除/卡片改名移动删除/预览写按钮，可看列表/预览/引用；无 `asset:read` 角色隐藏素材菜单、直访 #assets 显示 403 状态且隐藏分组面板；`asset:upload+manage` 角色按钮可见；服务端逐接口 403（API-08）。只读角色侧栏仍显示「上传队列」菜单（D-05-02） |
| 字号阶梯 | 通过 | 42 个状态计算样式审计，实测集合 `9/9.5/11/12/13/15/17/22/28px`，全部落在 TECH §8.1 基线（34/28/22/17/15/13/12/11/9.5/9），0 越界；与需求 §9 文档口径差异见 O-05-03 |
| 无 emoji | 通过 | 上述 42 状态 innerText 及 title/aria-label/alt/placeholder/输入值扫描 0 命中；图标均为内联 SVG |
| 无页面脚本错误 | 通过 | 各探针 `pageErrors=[]`；console error 均为用例注入/负向业务响应（400/403/409/415/429/500/网络中断） |
| 移动端/响应式 | 不适用 | 后台固定 1440（需求口径），1440×960 验收 |

## F-05.3 必跑检查（e2e 与探针）

| 检查 | 结果 | 证据 |
| --- | --- | --- |
| `npm run test:e2e`（初验 `5f433d9`，本轮未重跑；真实后端+隔离库+Chrome 1440×960+小程序 375×812 预览） | **52/52 PASS**（`ALL E2E PASSED: 52 checks`） | `logs/e2e-verify.log`、`logs/e2e-results.json` |
| 独立探针 · API/契约 `probe_api.mjs`（初验） | **8/8 PASS** | `logs/probe_api.log`、`logs/probe_api.report.json` |
| 独立探针 · 素材库 `probe_ui_library.mjs`（初验） | **16/16 PASS**，视觉 20/20 | `logs/probe_ui_library.log`、`logs/probe_ui_library.report.json` |
| 独立探针 · 上传 `probe_ui_upload.mjs` | 初验 **12/13 PASS**（失败 UPL-12 = D-05-01，已修复；定向复验见下行），视觉 8/8 | `logs/probe_ui_upload.log`、`logs/probe_ui_upload.report.json`、`logs/exif_probe.log` |
| D-05-01 定向复验 `probe_d0501_reverify.mjs`（`main = 878b845`，仅本项，未重跑全量） | **8/8 PASS**：REV-00 浏览器尺寸口径、REV-01 UI 原夹具 200 入库 800×1240、REV-02 原始尺寸上报 400、REV-03 伪造宽高 400、REV-04 方向 1/3/8、REV-05 MM 大端、REV-06 畸形 EXIF、REV-07 PNG/WebP | `logs/probe_d0501_reverify.log`/`.report.json`、`screens/reverify-d0501-upl12-success.png`、`logs/d0501-reset.log` |
| 新增回归用例（定向单跑） | `jpeg_exif_orientation_swaps_dimensions` 1 passed（12 filtered）；`asset_d05_exif_orientation_matches_browser_display_dimensions` 1 passed（36 filtered） | `logs/d0501-unit-test.log`、`logs/d0501-integration-test.log` |
| 独立探针 · 选择器 `probe_ui_picker.mjs`（初验） | **6/6 PASS**，视觉 14/14 | `logs/probe_ui_picker.log`、`logs/probe_ui_picker.report.json` |
| 视觉审计合计（初验） | **42/42 状态通过**（0 字号越界、0 emoji、0 pageerror） | 各 `*.report.json` `visual[]` |
| 截图 | 53 张（`05-*.png`），关键：`05-library-grid/list/loading/empty/error`、`05-preview-ref`、`05-in-use-409`、`05-deleted-list`、`05-upload-*`、`05-picker-*`、`05-category-*`、`05-403-state` | `/home/trae/qa05-fe-evidence/screens/` |

## F-05.4 缺陷与观察项

| 编号 | 级别 | 是否阻断 | 摘要 |
| --- | --- | --- | --- |
| D-05-01 | 中危 | 否（已修复并定向复验通过，关闭） | EXIF Orientation=6 的 1240×800 JPEG 上传被误判宽高不符 400 `ASSET_DIMENSION_MISMATCH`，不入库；`878b845` 修复，见下方定向复验记录 |
| D-05-02 | 低危 | 否 | 只读角色（仅 asset:read）侧栏仍显示「上传队列」菜单，点击后才提示缺少 asset:upload |
| D-05-03 | 低危 | 否 | 队列仅含不可重试本地校验失败时仍显示「重试失败项」，点击会重新排队并再次本地失败 |
| O-05-01 | 观察 | 否 | 预览底部「替换原图」按钮（设计稿未列）仅展示不支持替换说明，不发请求；按钮命名易误解 |
| O-05-02 | 观察 | 否 | 需求 ASSET-GRP-01 要求分组列表展示创建人与时间；设计稿与前端分组栏仅展示名称与数量（接口已返回） |
| O-05-03 | 观察 | 否 | 需求 §9 字号阶梯记为 34/28/26/22/17/15/13.5/12.5/11.5/10.5/9.5，实际统一为 TECH §8.1 基线 34/28/22/17/15/13/12/11/9.5/9 |
| O-05-04 | 观察（测试基础设施，非 05 范围） | 否 | 03 报告 `auth_token` 测试辅助并发插入角色偶发撞 `uk_role_name`（重跑即过、与本次改动无关）；本轮不要求修复 |

**D-05-01（中危，初验记录，已修复）EXIF 旋转 JPEG 上传被 400 误拒**
- 位置（初验 `5f433d9`）：前端 [assetUpload.ts](admin-web/src/stores/assetUpload.ts#L109-L137) `readImageDimensions` 使用 `createImageBitmap(file)`（Chrome 默认按 EXIF orientation 显示方向返回 800×1240），回退 `<img>` 同样应用方向；后端 [asset.rs](crates/domain/src/asset.rs#L214-L268) `decode_jpeg_dimensions` 直接读 SOF 原始宽高 1240×800；[service.rs](crates/infra/src/asset/service.rs#L843-L855) 比对后返回 400 `ASSET_DIMENSION_MISMATCH`。
- 复现步骤：
  1. 构造 1240×800 的 JPEG 并写入 EXIF `Orientation=6`（顺时针旋转 90°，常见于手机竖拍原图），文件 ≤5MB（本次夹具 `images/exif_orient6.jpg`，15.88 KB）。
  2. 以超管登录后台进入 `#asset-upload`，点击/拖拽该文件上传。
  3. 观察队列；API 等价复现：`upload-ticket` → 直传替身 → `POST /admin/assets` 上报 `width=800,height=1240`。
- 预期：合法 jpg（≤5MB）应上传入库；前后端对宽高口径一致（要么都取原始像素、要么都按 EXIF 归一化）。
- 实际：队列显示 `800 × 1240 · 15.88 KB` → `上报宽高与图片实际宽高不一致；未入库 400 ASSET_DIMENSION_MISMATCH`，任务 failed；API 返回 `details: {"actual":{"width":1240,"height":800},"reported":{"width":800,"height":1240}}`；无素材记录。
- 影响：带 EXIF 方向的非正方形 JPEG（手机竖拍常见）被整体拒收，管理员无法上传此类正常照片，报错文案会被误解为文件问题；正方形图片因旋转前后相等不受影响。证据：`logs/probe_ui_upload.log` UPL-12、`logs/exif_probe.log`、`screens/05-upload-exif.png`。
- 建议修复（已按后端解析 EXIF 方案修复，见下方定向复验）：统一宽高口径并补 EXIF 旋转 JPEG 回归用例。可选：前端 `createImageBitmap(file, { imageOrientation: 'none' })` 读取原始像素宽高（与后端 SOF 对齐），或后端解析 EXIF Orientation 归一化宽高并与前端默认行为对齐（同时确认需求「实际像素」口径与预览方向一致）。修复后复验 UPL-12 及 `asset_d2_forged_dimensions_rejected_and_webp_decoded`。

**D-05-01 修复与定向复验（2026-12-25，`main = 878b845`）**
- 修复实现：[asset.rs](crates/domain/src/asset.rs#L214-L330) `decode_jpeg_dimensions` / `parse_exif_orientation`：解析 APP1 `Exif\0\0` 的 TIFF IFD0 `0x0112`（支持 II/MM 字节序），Orientation 5–8 交换 SOF 宽高以与浏览器显示方向一致；畸形/非 EXIF 返回 None 保持原值；PNG/WebP 路径未改。新增单元 [asset.rs](crates/domain/src/asset.rs#L1005-L1051) `jpeg_exif_orientation_swaps_dimensions` 与集成 [asset_tests.rs](crates/api/tests/asset_tests.rs#L1230) `asset_d05_exif_orientation_matches_browser_display_dimensions`。
- 定向实测（`probe_d0501_reverify.mjs`，隔离库 `hope_qa05fe` + 本地 OSS 替身 + Chrome 1440×960，**8/8 PASS**，`logs/probe_d0501_reverify.log`/`.report.json`）：
  - REV-00 浏览器 `createImageBitmap` 口径：UPL-12 夹具 800×1240；Orientation=1/3 为 1240×800；8、MM(6) 为 800×1240；畸形 EXIF 为 1240×800。
  - REV-01 原 UPL-12 夹具按原 UI 上传链路：队列成功「已生成素材记录 #A-1，已入库」，响应 200，`width=800,height=1240`，库内 `SELECT width,height` = **800x1240**，bytes=16264；截图 `screens/reverify-d0501-upl12-success.png`。
  - REV-02 同一夹具按原始 1240×800 上报：仍 **400 `ASSET_DIMENSION_MISMATCH`**（details actual 800×1240 / reported 1240×800），任务 `failed|ASSET_DIMENSION_MISMATCH`，未入库。
  - REV-03 伪造宽高：100×100 伪报 1200×1200 → 400（actual 100×100）；Orientation=6 伪报 1200×1200 → 400（actual 800×1240）；均未入库且任务 failed。
  - REV-04 方向 1/3/8：1→1240×800、3→1240×800、8→800×1240，均 200 且库内一致（#A-2/#A-3/#A-4）。
  - REV-05 MM 大端 Orientation=6 → 200，库内 800×1240（#A-5）；REV-06 畸形 EXIF → 200，库内 1240×800（#A-6）；REV-07 PNG/WebP → 200，库内 800×800（#A-7/#A-8）。
- 新增回归用例单独运行：`cargo test -p shop-domain jpeg_exif_orientation_swaps_dimensions` → **1 passed**（12 filtered）；`TEST_DATABASE_URL=...hope_qa05_test cargo test -p shop-api --test asset_tests asset_d05_exif_orientation_matches_browser_display_dimensions` → **1 passed**（36 filtered）。日志：`logs/d0501-unit-test.log`、`logs/d0501-integration-test.log`。
- 结论：D-05-01 关闭；按任务要求未重跑 52 项 e2e 与其余探针，初验其余结论继续有效。

**D-05-02（低危）只读角色仍显示「上传队列」菜单**：[App.vue](admin-web/src/App.vue#L227-L242) 素材区菜单整体仅以 `session.canAssetRead` 控制，只读角色（audit_readonly）侧栏出现「上传队列」，点击后页面展示「缺少 asset:upload 权限」（[AssetUploadPanel.vue](admin-web/src/components/assets/AssetUploadPanel.vue#L73-L77)），无上传按钮、拖拽拒绝、服务端 403，不构成越权。复现：audit_readonly 子账号登录→侧栏可见「上传队列」→点击进入只见无权限提示。预期（按 ASSET-BR-AUTH-01「只读账号隐藏上传按钮」）可隐藏该菜单或标注只读；实际可见。证据：LIB-15（navUpload=true）、`screens/05-readonly-upload.png`。建议按 `canAssetUpload` 控制该菜单显隐。

**D-05-03（低危）「重试失败项」包含不可重试的本地校验失败**：[assetUpload.ts](admin-web/src/stores/assetUpload.ts#L290-L304) `retryFailed()` 将所有 `status=failed` 置为 `queued`（含本地 413/415 且 `retryable=false` 的任务），[AssetUploadPanel.vue](admin-web/src/components/assets/AssetUploadPanel.vue#L144-L146) 只要 `failed>0` 即显示「重试失败项」。复现：上传 `anim.gif`→队列仅 1 个失败（415、不可重试、无单条重试按钮）→点击「重试失败项」→任务重新排队后再次本地校验失败（实测无网络请求、不产生重复记录，`UPL-13`）。影响：轻微困惑与闪动，无数据风险。证据：`logs/probe_ui_upload.log` UPL-13。建议仅重试 `retryable=true` 的任务，或按钮仅在存在可重试失败时显示。

**观察项**
- O-05-01：预览弹层底部有「替换原图」按钮（[AssetPreviewModal.vue](admin-web/src/components/assets/AssetPreviewModal.vue#L191-L200)），设计稿未列；点击只展示「不支持替换原图（ASSET_REPLACE_UNSUPPORTED）」说明且不发请求（LIB-09 实测无 PATCH）。行为符合 BR-REF-07，建议改文案为「不支持替换」或移除以免误解。
- O-05-02：需求 ASSET-GRP-01 要求分组列表展示创建人与时间；分组栏仅展示名称与素材数（[AssetCenterView.vue](admin-web/src/views/AssetCenterView.vue#L697-L726)），设计稿同样未展示；接口已返回 `created_by/created_at`，建议产品确认是否接受设计稿口径。
- O-05-03：字号口径：需求 §9 列 34/28/26/22/17/15/13.5/12.5/11.5/10.5/9.5，设计稿 mock 含 13.5/12.5/11.5/10.5；实际 admin-web 统一遵循 TECH §8.1 与 01/08/09 基线（34/28/22/17/15/13/12/11/9.5/9），本次实测均在基线上，无越界；建议文档统一口径。
- O-05-04（测试基础设施，非 05 范围，不阻断）：03 报告 `auth_token` 测试辅助在并发插入角色时偶发撞 `uk_role_name`（重跑即过、与本次改动无关）。[common/mod.rs](crates/api/tests/common/mod.rs#L582-L632) `auth_token` 以固定 `role_code=test_role_{operator_id}` / `role_name=测试角色{operator_id}` 执行 `INSERT ... ON CONFLICT (code) DO UPDATE`，`ON CONFLICT` 仅仲裁 code 唯一约束；并发/重入时名称唯一约束仍可能竞争（主要影响测试夹具稳定性，不涉及产品逻辑与本次 D-05-01）。建议角色名/编码带 schema 或随机后缀（或按 name/code 双冲突处理并串行化）；本轮不要求修复。

## F-05.5 未测项、范围外与证据路径

- **按要求未做**：发布、部署、压测、真实 OSS Bucket 直传/原图访问（统一使用本地存储替身 `oss_stub.mjs`；V1 表单字段/签名由后端单测覆盖）；未触碰 1224/1221 仓库；未修改 `docs/product/`、产品代码与测试；仅原位更新本文件。
- **范围外/未测**：06 装修、10 营销/社区对选择器的真实调用（模块未实现）；选择器 `ext`/`groupId` 入参限制场景（现调用方未传该入参）；真实微信小程序端（无素材功能）；非 Chrome 浏览器与真机；无障碍/键盘专项（仅代码确认 Escape 关闭选择器，未单独断言）；EXIF 仅测 Orientation=6 一种（其余旋转/镜像值未逐一验证）。
- **证据目录**：`/home/trae/qa05-fe-evidence/`
  - `run_all.sh`、`reset_env.sh`、`start_services.sh`、`oss_stub.mjs`、`seed_assets.mjs`：一键复现与本地存储替身
  - `probe_common.mjs`、`probe_api.mjs`、`probe_ui_library.mjs`、`probe_ui_upload.mjs`、`probe_ui_picker.mjs`：独立探针脚本（不依赖 `e2e/verify.mjs`）
  - `logs/e2e-verify.log`、`logs/e2e-results.json`：52 项 e2e
  - `logs/00-reset.log`、`00-services.log`、`01-migrate.log`、`02-seed-admin.log`、`03-db-schema.txt`、`04-seed-demo.log`、`05-seed-assets.log`/`json`、`accounts.json`、`shop-api.log`、`oss-stub.log`：环境与运行
  - `logs/probe_api.log`/`.report.json`、`probe_ui_library.log`/`.report.json`、`probe_ui_upload.log`/`.report.json`、`probe_ui_picker.log`/`.report.json`、`exif_probe.log`：初验独立探针结果
  - `probe_d0501_reverify.mjs`、`logs/probe_d0501_reverify.log`/`.report.json`、`logs/d0501-reset.log`、`logs/d0501-unit-test.log`、`logs/d0501-integration-test.log`、`screens/reverify-d0501-upl12-success.png`：D-05-01 定向复验（8/8）与新增回归用例单独运行记录
  - `screens/05-*.png`：53 张初验页面/弹层/状态截图；`images/`：测试图片夹具（含 `exif_orient6.jpg`、`exif1/3/8.jpg`、`exif6_mm.jpg`、`exif_malformed.jpg`）

---

# 09 设置模块独立验收（2026-12-25）

## 9.0 结论（先写）

- **09 独立验收通过（2026-12-25 定向复验后）**：初验唯一阻断项 **D-01（中危，P0 / S-ACC-01，子账号列表完整 11 位手机号搜索返回 0）** 已在 `ccfe830` 修复；本次仅定向复验该条，9/9 通过（完整 11 位手机号 `total=1` 且命中正确；姓名/脱敏号/部分可见数字模糊命中；脱敏号直接搜索可用；边界/转义/组合筛选正常），新增回归用例 `settings_acc_01_list_accounts_search_full_phone_and_fuzzy_keyword` 真实存在且单独运行通过（1 passed）。**无剩余阻断项。**
- 规格 `docs/product/product-09-requirements.md` v0.5 §8：**正常 15/15 通过；异常 26/26 通过（S-E-01 初验时依赖 02 未测，已于 2026-12-25 02 用户模块独立验收补测通过，见 §9.2.2 与文末 02 小节）**。
- 前端（初验实测，D-01 修复未改变前端交互）：`npm run test:e2e` **52/52 通过**；另跑独立 UI 探针 **8/8 通过**（真实登录全站无 401、401 跳登录保留路由并回跳、403/423 状态、权限码控制菜单与按钮、角色页/日志页/子账号页关键交互）。
- 低危缺陷 3 项（D-02/D-03/D-04）+ 观察项 6 项，均不阻断，见 §9.5。
- 验收对象：初验 `main = 41a8f38`（本地浅克隆，任务所述 eaa0b62 / accc5dd / 1a2c5fc 不在本地历史，按 main 工作树实测）；D-01 定向复验 `main = ccfe830`（含报告提交 `28ff87d`，仅复验 D-01，未重跑全量）。未修改任何产品代码，仅原位更新本文件。

## 9.1 独立环境与可复现性

| 项 | 实测 |
| --- | --- |
| 数据库 | 全新隔离库 `hope_qa09`（PostgreSQL 17.12，Debian 17.12-0+deb13u1）；迁移账号 `qa09_migrator` 与应用账号 `qa09_app` 分离，应用账号对 `operation_log` 仅 `SELECT/INSERT` |
| 后端 | `cargo build --bin shop-api --bin migrate`（rustc 1.96.0）；`shop-api` 以 `DATABASE_URL=qa09_app` 启动于 `127.0.0.1:8080`，`SERVICE_API_TOKEN` 已配置，`PHONE_ENCRYPTION_KEY` 未设（走 README 默认开发兜底） |
| 前端 | `npm ci`；`admin-web` vite dev `127.0.0.1:5173`、`miniprogram` preview `127.0.0.1:5174`；Chrome 157 headless |
| 迁移正向 | `migrate` 成功；`_sqlx_migrations` 4 条均 `success=t`；09 生成 6 张表（`role`/`permission`/`role_permission`/`admin_user`/`admin_session`/`operation_log`）+ 2 个触发器；预置 `role=5 / permission=41（menu 10 + button 31）/ role_permission=55`（31+6+4+6+8） |
| 迁移回退/重放 | 临时库执行全部 up → 09 down（6 表与触发器移除）→ 09 up，恢复 `5/41/55/2 触发器` |
| 种子超管 | 按 [e2e/README.md](e2e/README.md) 原脚本（`uv run --with argon2-cffi --with cryptography`）复现成功；**连续执行两次幂等**，`admin_user=1`（`13800000001/AdminPass1`，Argon2id、AES-GCM `v1:`、SHA-256 哈希、`is_super=1/must_change_password=0`）；`POST /admin/auth/login` 200，返回 31 权限与 8h `expires_at` |
| E2E 前置数据 | `e2e/seed-demo.mjs` 经真实超管 Bearer 写入 4 一级/11 二级分类、31 商品（含上架/下架/草稿/已删/定时）；另按 README 说明以等价素材数据向 `asset`/`asset_group` 写入 25 条 `800×800`、约 9KB 的 png 夹具（指向 `admin-web/public/seed/*.png`，`status=active`），未使用真实 OSS |

证据：`/home/trae/qa09-evidence/01-migrate.log`、`02-db-schema.txt`、`03-migration-reversible.txt`、`04-seed-admin.log`、`05-login-seed.json`、`shop-api.log`。

## 9.2 §8 验收断言逐条结果

### 9.2.1 正常路径（15 条）

| ID | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| S-N-01 | 通过 | `backend_probe.log` S-N-01 / S-N-01-LOG：创建 周明/13900001111/商品运营 200，`must_change_password=true`、手机号 `139****1111`；日志记录 `系统超管/超管` 与初始角色；e2e 创建 + 脱敏列表通过 |
| S-N-02 | 通过 | S-N-02-FIRST / S-N-02 / S-N-02-OLD：首次登录 200 带受限令牌，改密后原密码 401、新密码 200 且不再强制改密；e2e 改密弹层通过 |
| S-N-03 | 通过 | S-N-03：无原因 400，停用后旧会话 401、登录 403 `ACCOUNT_DISABLED`，日志含原因「离职」；e2e 停用弹层通过 |
| S-N-04 | 通过 | S-N-04：启用后 `status=1`、角色不变、历史日志保留、可登录；e2e 通过 |
| S-N-05 | 通过 | S-N-05：重置后旧会话 401、旧密码 401、新密码 200 且强制改密，日志记录操作人；e2e 通过 |
| S-N-06 | 通过 | S-N-06：正确登录 200，`failed_count=0`、`last_login_at/ip=10.20.30.40` 落库 |
| S-N-07 | 通过 | S-N-07 / S-N-07-LOG / S-N-07-EFFECT：12 权限自定义角色保存成功并写日志；成员既有会话下一次请求按新权限生效（加 `role:write` 放行、减 `asset:read` 403） |
| S-N-08 | 通过 | S-N-08：写操作日志含操作人/角色快照/对象/前后值/IP/请求 ID（自定义 `x-request-id` 命中）/结果；e2e 日志页通过 |
| S-N-09 | 通过 | S-N-09：库内 1,000 条 `user` 日志（900 成功/100 失败）+ 100 条 30 天前日志；`module=user&result=1&近 7 天` total=900、20/页分页联动，默认 7 天 total=1000 不含 30 天前 |
| S-N-10 | 通过 | S-N-10：超管访问 8 个后台读接口全部 200；超管角色权限树/接口不可编辑（S-E-12）；e2e 超管全选禁用通过 |
| S-N-11 | 通过 | S-N-11：0 成员自定义角色删除 200、详情 404、日志 `role.delete` 成功；e2e 二次确认删除通过 |
| S-N-12 | 通过 | S-N-12：五类齐全、`super_admin is_system=true`、权限数 31/6/4/6/8、成员数正确、字段齐全；e2e 角色页「系统内置」与 41 节点通过 |
| S-N-13 | 通过 | S-N-13 / UNLOCK-NOT-LOCKED：空原因 400；解锁 200 计数清零、立即登录 200、日志含原因与操作人；未锁 409 `ACCOUNT_NOT_LOCKED`；e2e UI 解锁通过 |
| S-N-14 | 通过 | S-N-14：商品运营加 2（`inventory:read`、`analytics:read`）减 1（`asset:read`）保存成功，编码/名称不变；成员下一次请求 /admin/assets 403、/admin/inventory/balances 200 |
| S-N-15 | 通过 | S-N-15：`product:write` + `order:read` 保存成功并写日志；传入 `product:menu` 被过滤不落库；e2e 权限树父子联动/半选通过 |

### 9.2.2 异常与边界（26 条）

| ID | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| S-E-01 | 通过（2026-12-25 02 独立验收补测） | 内置商品运营（有 `user:read`、无 `user:phone:read`）普通用户详情 200 仅返回脱敏号（无 `phone_full`/全量号/密文）；`?include_phone=true` 与 `?full_phone=true` 均 403 `FORBIDDEN`、不返回手机号并写 `operation_log user.phone_view result=0 error_code=FORBIDDEN`（审计仅含脱敏号）；后台用户列表仍为脱敏值；有 `user:phone:read` 账号查看全量返回 `phone_full` 并写成功审计。证据：`/home/trae/qa02-evidence/backend_report.json`（`U-E-16 + 09 S-E-01`）、`logs/backend_probe.stdout`、文末 02 小节 §02.2/02.3 |
| S-E-02 | 通过 | S-E-02：重复手机号 409 `PHONE_EXISTS` 字段 `phone`，账号数不变；e2e 字段级提示 + 原账号入口通过 |
| S-E-03 | 通过 | S-E-03：财务角色 3 成员 → 删除 409 `ROLE_IN_USE`，`member_count=3`、前 3 名成员返回、角色保留；e2e 拦截弹层与「去改派」通过 |
| S-E-04 | 通过 | S-E-04：超管停用自己 409 `SUPER_ADMIN_PROTECTED`，`status` 仍 1，失败日志落库；e2e 超管行置灰 |
| S-E-05 | 通过 | S-E-05：前 4 次 401，第 5 次 423 `ACCOUNT_LOCKED`，`remaining_seconds=900`，库 `failed_count=5`、`locked_until≈15min`；e2e 通过 |
| S-E-06 | 通过 | S-E-06：锁定中正确密码仍 423、不签发令牌、剩余秒数 899→898 递减 |
| S-E-07 | 通过 | S-E-07-API：PUT/DELETE/PATCH/POST `/admin/settings/logs/{id}` 均 405；S-E-07-DB-APP：应用账号 UPDATE/DELETE/TRUNCATE 被权限拒绝；S-E-07-DB-TRIGGER：owner 执行被触发器 55000 拒绝，行内容不变；e2e DELETE 拒绝通过 |
| S-E-08 | 通过 | S-AUTH-01 / e2e：未注册手机号与密码错误均 401 `BAD_CREDENTIALS`，提示完全一致「手机号或密码错误」，无剩余次数提示 |
| S-E-09 | 通过 | S-E-05：第 5 次失败立即锁定（423），不等第 6 次 |
| S-E-10 | 通过 | S-N-03：停用账号正确/错误密码均 403 `ACCOUNT_DISABLED`（停用优先于密码校验） |
| S-E-11 | 通过 | S-E-11：`last_seen_at` 回拨 31 分钟 → 401 `SESSION_EXPIRED`；29 分钟仍 200 且刷新 `last_seen_at`（S-AUTH-07-REFRESH） |
| S-E-12 | 通过 | S-E-12-PERM/UPDATE/DELETE/KEEP：超管角色裁剪/编辑/删除均 409 `SYSTEM_ROLE_PROTECTED`，权限仍 31 |
| S-E-13 | 通过 | S-E-13：删除超管 409 `SUPER_ADMIN_PROTECTED`（「系统必须保留唯一超管」），普通账号删除 409 `ACCOUNT_DELETE_NOT_ALLOWED`，均写失败日志 |
| S-E-14 | 通过 | S-E-14：8 轮并发「PATCH 改派到新角色 vs DELETE 角色」→ 6 轮改派成功/删除 409 `ROLE_IN_USE`，2 轮删除成功/改派 404 `ROLE_NOT_FOUND`，0 次出现成员挂已删角色；`admin_user_role_id_fkey` 为 RESTRICT（`r`） |
| S-E-15 | 通过 | S-E-15：13 个月前日志按该时间段查询 total=0 且 `retention_notice`「仅保留近 1 年日志，超期日志不返回」；详情 404 `LOG_EXPIRED`；跨期查询不返回旧日志 |
| S-E-16 | 通过（等价验证） | S-E-16：仓库无 C 端令牌签发器（02/小程序登录未实现），以 JWT 形态伪令牌（`aud=miniprogram`）与随机令牌调用 `/admin/*` 均 401 `UNAUTHORIZED`；真实 C 端 token 联调待 02 |
| S-E-17 | 通过 | S-E-17：无 `role:write` 成员保存角色权限 403 `FORBIDDEN`、权限不变、失败日志 `actor_role=商品运营/error_code=FORBIDDEN`；携带伪造 `x-permissions` 仍 403；e2e 只读角色真实 403 页通过 |
| S-E-18 | 通过 | S-E-18：新密码 `12345678` → 400 `WEAK_PASSWORD` 字段 `new_password`；e2e 通过 |
| S-E-19 | 通过 | S-AUTH-07-8H / S-E-19：`expires_at-issued_at=28800s`，活动后 `expires_at` 不变；到期后请求 401 `SESSION_EXPIRED` |
| S-E-20 | 通过 | S-E-20：6 个不同 `X-Forwarded-For` 的失败与锁定尝试全部按账号计数，第 5 次 423，换 IP 正确密码仍 423；日志记录 6 个不同 IP |
| S-E-21 | 通过 | S-E-21：角色「快照角色甲」成员写操作后改派、角色改名「快照角色乙」并删除，旧日志详情 `actor_role` 仍为「快照角色甲」 |
| S-E-22 | 通过 | S-E-22-DELETE/CODE/KEEP：未引用预置角色 finance 删除/改编码均 409 `SYSTEM_ROLE_PROTECTED`，角色保留、编码仍 `finance` |
| S-E-23 | 通过 | S-E-23：停用账号手机号再建 409 `PHONE_EXISTS` 字段 `phone`，`details.existing_status=0` 与原账号 ID，不新增账号 |
| S-E-24 | 通过 | S-E-24-PRODUCTS/OTHERS：未改密访问 `/admin/products`、`/admin/auth/me`、`/admin/settings/accounts` 均 403 `PASSWORD_CHANGE_REQUIRED`（仅改密/退出放行）；e2e 通过 |
| S-E-25 | 通过 | S-E-25：重置密码日志含操作人、`139****1111`，无明文密码/哈希/`password*` 键；全量日志扫描无任何测试明文密码、`$argon2`、`v1:` 密文、11 位完整手机号（S-LOG-02） |
| S-E-26 | 通过 | S-E-26：`order:export` → 400 `UNKNOWN_PERMISSION_CODE` 字段 `permission_codes`，角色权限不变，失败日志落库 |

## 9.3 必测要点核对（任务清单）

| 要点 | 结果 | 证据 |
| --- | --- | --- |
| 登录：账号密码、失败计数与锁定、解锁、停用立即失效；**仅 8h 绝对到期（2027-01-02 UX8 起已移除 30min 闲置，口径与证据见 §44）** | 通过（口径已更新） | S-AUTH-01/07/09、S-E-05/06/09/10/11/19/20、S-N-03/06/13；e2e 锁定/解锁/停用/启用；§44 独立复验 |
| 强制改密：首次登录必须改密后才能用其他接口 | 通过 | S-N-02、S-E-18/24、S-BR-AUTH-06-REVOKE；e2e 改密弹层 |
| 会话与权限：伪造 `x-operator-id`/`x-permissions` 401；内部接口只认 `x-service-token`；换角色会话不失效且下一次请求按新权限 | 通过 | AUTH-FORGED-HEADERS / AUTH-HEADERS-IGNORED；INTERNAL-AUTH（无凭证/用户会话/错误凭证 401，正确凭证进入业务 404）；S-N-07-EFFECT、e2e 换角色 |
| 超管与账号保护：唯一超管不可停用/删除/降级自己；子账号 CRUD、停用启用、重置密码、解锁 | 通过 | S-E-04、S-E-13、S-ACC-07-DEMOTE、SELF-PROTECTED、S-N-01/03/04/05/13、S-ACC-01/02/03/05 |
| 角色权限：41 个权限码、预置角色不可删不可改编码、可调权限；结构码只展示不作鉴权 | 通过（口径观察 O-1） | ROLE-PERM-41/CODES、S-ROLE-05、S-E-12/22/26、S-N-14/15；菜单码不落库、`role_permission` 仅 31 业务码；前端 10 菜单标注「结构码 · 不作鉴权」 |
| 操作日志：只追加（UPDATE/DELETE/TRUNCATE 被触发器拒绝）、手机号脱敏、密码不记录 | 通过 | S-E-07-API/DB-APP/DB-TRIGGER、S-LOG-02/03/04/05、S-E-15/25；应用账号权限拒绝 + owner 触发器 55000 |
| 前端：真实登录后全站不再 401、401 跳登录、403/423 状态、权限码控制按钮；`npm run test:e2e` 52 项 | 通过 | `e2e-verify.log` 52/52；`frontend_probe.log` 8/8（FE-LOGIN-NO-401、FE-401-REDIRECT、FE-403-PAGE、FE-423-LOCK、FE-PERM-BUTTONS、FE-ROLE-PAGE、FE-LOG-PAGE、FE-ACC-SEARCH-PHONE）；截图见 §9.6 |
| S-E-01 | 通过（补测） | 2026-12-25 02 独立验收：普通详情脱敏、无权限取完整手机号 403 + 失败审计；证据见文末 02 小节 |

## 9.4 前端验收（独立复跑）

- `npm run test:e2e`（真实后端 + 真实库 + 1440×960 Chrome + 375×812 小程序预览）：**52/52 PASS**，`ALL E2E PASSED: 52 checks`；`fontViolations=[]`；console errors 仅为用例刻意触发的 409/403/404 业务响应（分类占用、403 页、重复手机号、角色引用、已下架/草稿详情）。结果：`/home/trae/qa09-evidence/e2e-artifacts/e2e-results.json`（工作区副本 `artifacts/e2e-results.json`）。
- 独立 UI 探针（不依赖 `e2e/verify.mjs`）：8/8 PASS，覆盖：真实超管登录后访问 09/01/08/05 页面 0 个 401；服务端登出后下一次请求 401 → 跳登录带 `redirect` 与过期提示 → 重新登录回原页；403 页显示 `role:write`/当前角色/返回工作台；423 锁定倒计时/按钮禁用/联系超管提示/解锁后登录；无 `role:write` 按钮禁用与提示、无 `inventory:read` 隐藏库存菜单、有 `inventory:read` 可见；角色页 5 类/10 结构码标注/31 子项/超管全选禁用/预置角色可编辑；日志页只追加提示/筛选一致/只读抽屉含角色名快照与请求 ID 且无保存删除按钮；子账号页脱敏展示与完整手机号搜索（前端转脱敏）命中。
- 09 页面截图：`/home/trae/qa09-evidence/fe09-screens/`（13 张）与 `artifacts/screenshots/09-*.png`（e2e 5 张）。

## 9.5 缺陷与观察项

| 编号 | 级别 | 是否阻断 | 摘要 |
| --- | --- | --- | --- |
| D-01 | 中危 | 否（已修复并定向复验通过） | 子账号列表按完整 11 位手机号搜索返回 0（P0 / S-ACC-01）；`ccfe830` 修复，见下方复验记录 |
| D-02 | 低 | 否 | 密码历史阻止当前及前 3 次（共 4 个），比规格「最近 3 次」严格 1 个 |
| D-03 | 低 | 否 | 日志脱敏按 key 含 `password` 过度剔除，`must_change_password` 字段丢失，改密日志 before/after 均为 `{}` |
| D-04 | 低 | 否 | `account.update` 前后值写入全部可编辑字段（含未变更项），未严格「仅记录变更字段」 |

**D-01（中危，阻断，S-ACC-01 P0）完整手机号搜索失效**
- 位置：[service.rs](crates/infra/src/settings/service.rs#L889-L934) `SettingsService::list_accounts`；WHERE 为 `(name ILIKE $1 OR phone_masked ILIKE $1) AND (phone_hash = $2)`。
- 复现：超管创建 `周明 / 13900001111 / 商品运营`；`GET /admin/settings/accounts?keyword=13900001111`（带超管 Bearer）。
- 预期：`total=1`，返回该账号（S-ACC-01「姓名 / 手机号搜索」）。
- 实际：`total=0, items=[]`。原因：keyword 为 11 位手机号时 `$1='%13900001111%'` 不匹配姓名/脱敏串 `139****1111`，第一组条件为 false，与 `phone_hash=$2` 以 AND 连接后恒 false。脱敏号搜索 `139****1111` 与姓名搜索正常。
- 影响：后端 API 与任何直接调用方无法按完整手机号检索；前端 [SettingsAccountView.vue](admin-web/src/views/SettingsAccountView.vue) `loadList` 主动把 11 位号码转成 `139****1111` 才使界面可用（e2e 仅因此通过），属绕过而非修复，契约仍破损。证据：`backend_probe.log` `S-ACC-01-PHONE`、`backend_report.json`。
- 建议修复：条件改为 `($1 IS NULL OR u.name ILIKE $1 OR u.phone_masked ILIKE $1 OR u.phone_hash = $2)`（`phone_hash` 为空时由 `IS NULL` 兜底），并补一条后端集成断言覆盖完整 11 位手机号检索；前端变通可保留或简化。

**D-01 修复与定向复验（2026-12-25，`main = ccfe830`）**
- 修复实现：[service.rs](crates/infra/src/settings/service.rs#L889-L934) `list_accounts` 改为：关键词为合法 11 位手机号时仅按 `phone_hash` 精确匹配（`like=None, phone_hash=Some(hash)`）；其余关键词按姓名/脱敏号 `ILIKE` 模糊匹配；查询 SQL 仍为 `($1 IS NULL OR name ILIKE $1 OR phone_masked ILIKE $1) AND ($2 IS NULL OR phone_hash = $2)`，两类关键词互斥后不再恒 false。
- 回归用例：[settings_tests.rs](crates/api/tests/settings_tests.rs#L209-L253) `settings_acc_01_list_accounts_search_full_phone_and_fuzzy_keyword` 真实存在；本机 `TEST_DATABASE_URL=...hope_qa09_test cargo test --test settings_tests settings_acc_01_list_accounts_search_full_phone_and_fuzzy_keyword` 单独运行结果 `1 passed; 0 failed`（37 filtered out）。
- 独立探针（真实 HTTP + 全新库 + 超管真实登录，仅定向 D-01）：**9/9 通过**，`/home/trae/qa09-evidence/d01_reverify.log`、`d01_reverify_report.json`：
  - `D01-FULL-PHONE-ZHOU`：原始复现 `周明 / 13900001111` → `GET /admin/settings/accounts?keyword=13900001111` 返回 `total=1`，命中 `周明 / 139****1111`，响应不含完整手机号；
  - `D01-FULL-PHONE-OTHERS` / `D01-FULL-PHONE-DISABLED`：`13712345678`→Alice、`13800002222`→Bob 均精确命中；停用账号 `13600003333` 仍可搜到（`status=0`）；
  - `D01-FUZZY-NAME` / `D01-FUZZY-MASKED` / `D01-FUZZY-PARTIAL`：姓名（`alice` 忽略大小写、`周明`）、脱敏号（`139****1111`、`137****5678`）、部分可见数字（`139`/`1111`/`5678`）均模糊命中；
  - `D01-BOUNDARY-DIGITS`：10/12 位数字、脱敏串不可见片段（`0000`）、非法号段（`12900001111`）均不误命中（`total=0`）；
  - `D01-ESCAPE-EMPTY` / `D01-COMBINED-PAGE`：`%`/`_` 转义不返回全量；空关键词返回全部 5 个账号；完整手机号叠加角色/状态筛选与分页总数联动正确。
- 结论：D-01 关闭；本次未重跑全量（按任务要求），初验其余结论继续有效。

**D-02（低）密码历史多拦 1 个**：连续改密 A→B→C→D 后，尝试 A（当前之前第 3 个）返回 400 `PASSWORD_REUSED`，更早的初始密码才允许（`S-AUTH-05-HISTORY`：`cur/prev/prev2/prev3=400, prev4=200`；`password_history` 保留 3 个哈希 + 当前密码）。规格 S-BR-AUTH-05 为“不得与最近 3 次相同”；TECH §11.4 已声明“严于”。影响：轻微可用性，无安全风险。证据：`backend_probe.log`。

**D-03（低）日志脱敏误删 `must_change_password`**：[settings.rs](crates/domain/src/settings.rs) `sanitize_log_value` 对 key 含 `password` 一律丢弃，`must_change_password` 被剔除；实测 `auth.password_change` 的 `before_json/after_json` 均为 `{}`，`account.reset_password` after 仅 `{phone_masked, sessions_revoked}`，`auth.login_success` 无该字段。安全无泄漏，但审计摘要不完整（S-LOG-02/03）。建议改为精确匹配密码字段名（`password`、`old_password`、`new_password`、`password_hash`）或白名单保留 `must_change_password`。

**D-04（低）`account.update` 前后值未裁剪未变更字段**：日志 id 136/135 等 `before_json/after_json` 同时含未变的 `name`/`remark`；前端差异表用 `changed` 高亮区分。未泄漏敏感信息，仅日志冗余，与 S-BR-LOG-02「仅记录变更字段」有偏差。

**观察项（不阻断）**
- O-1 权限树为两级（10 菜单结构码 + 31 业务码），设计稿/§5.4 文字为菜单/按钮/接口三级且示例含 `:api` 结构码；任务口径 41 码与「结构码只展示不作鉴权」已满足，TECH §11.1/§11.3 已记录，建议产品确认口径。
- O-2 审计 IP 取自 `x-forwarded-for`/`x-real-ip`（[auth.rs](crates/api/src/auth.rs) `request_meta`），直连可伪造；生产必须由网关剥离并覆盖。
- O-3 迁移未自动 `REVOKE UPDATE, DELETE, TRUNCATE ON operation_log`（TECH 声明为部署建议）；本次验收手动为应用账号 REVOKE 并验证拒绝，触发器对 owner 同样拒绝（55000），双层兜底。部署需落实账号权限分离。
- O-4 S-LOG-07 超期归档清理任务未实现（P1），仅查询/详情强制 1 年边界并返回提示（S-E-15 通过）；TECH §11.4 已声明。
- O-5 会话失效跳转的 `redirect` 在无查询串时带尾随 `?`（如 `redirect=/admin/settings/log?`），回跳正常，仅观感。
- O-6 换角色会话口径：S-BR-AUTH-06 与 S-BR-ACC-06/S-N-07 冲突，实现按本次任务口径「保留会话、下一次请求按新权限生效」并通过；建议在需求文档收敛表述。

## 9.6 未测项、范围外与证据路径

- **未测**：真实 C 端 token 联调（初验时 C 端签发器未实现，已用 JWT 形态伪令牌等价验证 401；真实 C 端 token 互斥与「C 端 ↔ 后台 ↔ 服务」令牌隔离已于 2026-12-25 02 独立验收补测，见文末 02 小节）；归档清理定时任务（未实现）；真实 OSS 上传（按要求不做，素材夹具为等价库内数据）。S-E-01 已于 2026-12-25 02 独立验收补测通过，不再列为未测。
- **按要求未做**：发布、部署、压测、真实 OSS；未触碰 1224 / 1221 仓库；未修改 `docs/product/`、产品代码与测试；仅原位更新本文件。
- **证据目录**：`/home/trae/qa09-evidence/`
  - `01-migrate.log`、`02-db-schema.txt`、`03-migration-reversible.txt`、`04-seed-admin.log`、`05-login-seed.json`：迁移与种子复现
  - `backend_probe.mjs`、`backend_probe.log`、`backend_report.json`：89 项后端独立断言（88 通过，仅 `S-ACC-01-PHONE` 失败）
  - `e2e-verify.log`、`e2e-artifacts/e2e-results.json`、`e2e-artifacts/screenshots/`：52 项 e2e 复跑
  - `frontend_probe.mjs`、`frontend_probe.log`、`frontend_report.json`、`fe09-screens/`：8 项独立 UI 探针与 13 张截图
  - `shop-api.log`、`vite-admin.log`、`vite-mp.log`：运行日志
  - `d01_reverify.mjs`、`d01_reverify.log`、`d01_reverify_report.json`、`d01-regression-test.log`、`shop-api-d01.log`：D-01 定向复验（9/9）与回归用例单独运行记录
- **阻断项清单**：无（初验 D-01 已修复并定向复验通过）；低危缺陷 D-02/D-03/D-04 与观察项 O-1..O-6 不阻断，可在后续迭代处理；S-E-01 已于 2026-12-25 02 独立验收补测通过（不再未测）。

# 02 用户模块独立验收（2026-12-25）

## 02.0 结论（先写）

- **02 用户模块独立验收通过，无阻断项**。验收对象 `hope_rust_traeteam_1220` `main = 41007f7`（含 02 后端与 04 后台/小程序前端合并提交）；按本机独立环境实测（全新库、迁移、种子超管、`WECHAT_ADAPTER=mock`、admin-web 1440 + 小程序 375 预览、本地 OSS PostObject 兼容替身），不采信开发自测结论；未修改任何产品代码、迁移与冻结文档，仅原位更新本文件。
- 规格 `docs/product/product-02-requirements.md` v0.5 §8：**正常 14/14 通过；异常 20/20 通过**（U-E-15 与 U-N-10 合并验证，U-E-16 在权限/09 S-E-01 用例中验证，U-E-17 由重启触发归档后独立复核）。
- 独立后端探针 **42 项：41 通过，1 失败**；唯一失败为低危接口错误格式偏差 **D-02-01**（`POST /admin/users/{id}/disable` 缺 `reason` 字段返回 422 `text/plain`，非统一 JSON 400），不影响禁用必填校验与前端拦截，不阻断。另独立归档校验 3/3 通过。
- **09 `S-E-01` 补测通过**（§9 已同步更新为通过）：内置商品运营（有 `user:read`、无 `user:phone:read`）普通用户详情 200 仅脱敏；`?include_phone=true` / `?full_phone=true` 均 403 `FORBIDDEN`、不返回手机号并写 `operation_log user.phone_view result=0 error_code=FORBIDDEN`（仅脱敏号）；列表仍脱敏；有 `user:phone:read` 时返回 `phone_full` 并写成功审计。
- 前端：独立复跑 `npm run test:e2e` **76/76 PASS**（02 新增 24 项全通过）；独立 UI 探针 **15/15 PASS**（后端 42 + 归档 3 为独立黑盒探针，UI 15 项覆盖后台与小程序 375 预览，含异常态）；页面未捕获异常 0；实测字号集合 `[9, 9.5, 11, 12, 13, 15, 17, 22, 28, 34]`，0 越界 01 基线、0 emoji、`tabular-nums` 生效。
- 缺陷：低危 2 项（D-02-01、D-02-02）+ 观察项 6 项，均不阻断；未测项见 02.7（真实微信接口/开发者工具/真机、生产 OSS Bucket、04/10 真实业务联调均标「未测」）。
- 04 记录的 4 处文档差异核对结论见 02.5：标签/备注/黑名单/地址收敛与 M4 获得/消耗筛选实现与需求一致；资料版本口径与字号阶梯实现自洽但需产品文档收敛。

## 02.1 独立环境与可复现性

| 项 | 实测 |
| --- | --- |
| 数据库 | 全新隔离库 `hope_qa02`（PostgreSQL 17.12，本地二进制 `/home/trae/pg17`）；迁移账号 `qa02_migrator` 与应用账号 `qa02_app` 分离，应用账号对 `operation_log` 回收 UPDATE/DELETE/TRUNCATE |
| 迁移 | `./target/debug/migrate` 成功，`_sqlx_migrations` 5 条均 `success=true`（含 `20261225120000 create user module`），39 张表；临时库 `20261225120000` down → 表数 0 → up → 12 张表 + `user_level=4` 可逆（[06-migration-reversible.txt](/home/trae/qa02-evidence/logs/06-migration-reversible.txt)） |
| 种子超管 | 按 [e2e/README.md](e2e/README.md) 原脚本 `uv run --with argon2-cffi --with cryptography` 复现 `13800000001/AdminPass1`；`POST /admin/auth/login` 200 返回超管令牌 |
| 后端 | `cargo build --bin shop-api --bin migrate`（rustc 1.96.0）；`shop-api` 绑定 `127.0.0.1:8080`：`APP_ENV=development`、`WECHAT_ADAPTER=mock`、`SERVICE_API_TOKEN=qa02-service-token`、`PHONE_ENCRYPTION_KEY` 未设（README 默认开发兜底）；`OSS_*` 指向本地 OSS PostObject 兼容替身 `http://hope-assets.127.0.0.1.nip.io:19000`（**非生产 OSS Bucket**） |
| 前端 | `npm ci`；admin-web Vite `127.0.0.1:5173`、小程序预览 `127.0.0.1:5174`；Chrome headless（`/opt/google/chrome/chrome`），后台 1440×960，小程序 `#preview-phone` 375×812（预览为 WXML/WXSS 浏览器模拟，**非微信开发者工具/真机**） |
| 前置数据 | `node e2e/seed-demo.mjs` 写入 31 商品与分类；经真实 05 上传流程（ticket → 本地 OSS 替身 → 完成入库）写入 8 张 800×800 PNG 素材（素材表 8 条，未使用真实 OSS） |

证据：`/home/trae/qa02-evidence/reset_env.sh`、`start_services.sh`、`logs/01-migrate.log`、`logs/02-seed-admin.log`、`logs/03-db-schema.txt`、`logs/04-seed-demo.log`、`logs/05-seed-assets.log`/`05-seed-assets.json`、`logs/06-migration-reversible.txt`、`logs/shop-api.log`、`logs/oss-stub.log`、`logs/vite-admin.log`、`logs/vite-mp.log`。

## 02.2 §8 验收断言逐条结果

独立后端探针：`/home/trae/qa02-evidence/probe_backend.mjs`，结果 `backend_report.json`、`logs/backend_probe.stdout`；归档独立校验 `probe_archive_check.mjs`、`logs/archive_probe.log`。

### 02.2.1 正常路径（14 条）

| ID | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| U-N-01 | 通过 | 新微信 `mock-login` + 新手机号 `mock-phone` 登录 200：`status=authenticated`、`is_new_user=true`、`U`+6 位编号、普通会员、积分 0、余额 ¥0.00、脱敏号、默认头像/微信用户、7 天令牌；库内 `phone_hash=SHA-256`、`point_account`/`balance_account`/identity/登录审计齐备；响应无全量号与密文 |
| U-N-02 | 通过 | 已绑定 openid 不带 `phone_code` 直登 200，同 `user_no`、`is_new_user=false`、新 token 不同 |
| U-N-03 | 通过 | ticket → 本地 OSS 直传 → PATCH `avatar_object_key` + 昵称「小满」：200，头像为 OSS 地址、`avatar_is_default=false`、`profile_completed=true`、`need_profile=false`，写 `profile_update` 审计 |
| U-N-04 | 通过 | `/mp/me` 手机号 `138****xxxx`（前 3 后 4）；响应不含全量号、`v1:` 密文、手机号哈希；昵称/头像/等级/积分/余额字段齐全 |
| U-N-05 | 通过 | 25 条积分流水（10 正 + 15 负）：首屏 20 条、`has_more=true`；第 2 页 5 条、`has_more=false`；按 `id` 倒序；`balance_after` 逐条连续且最新=账户余额 450；累计获得 800 / 消耗 350；越界页空、`total` 不变；`page_size=100` 封顶 20 |
| U-N-06 | 通过 | 04 入账 7390 分后再入账 1250 分：余额 8640 分=¥86.40，流水 +1250、`balance_after=8640`、`biz_type=commission`，`/mp/me` 一致 |
| U-N-07 | 通过 | SQL 生成合法 AES-256-GCM 密文夹具 1,286 用户：3 位前缀 `198` 命中 1286（按注册时间倒序首条可验证）；8 位前缀 `19810000` 命中 1000（第 50 页 20 条、越界页空且 total 不变）；完整 11 位精确命中 1；昵称大小写不敏感/子串、用户 ID 精确（部分不匹配）；等级 2=500、禁用=200、组合=100（子集区间）；`page_size` 封顶 100；列表全部脱敏且无全量号/密文；2 位数字不按手机号前缀命中（专用边界账号验证） |
| U-N-08 | 通过 | 空原因/非法原因/超长备注 400 且字段定位（`reason`/`note`）；合规禁用 200 → 状态 0、原因「异常交易：独立验收风控核查」、`disabled_by=1`/`disabled_by_name=系统超管`/`disabled_at`；旧 token 下一次请求 403 `ACCOUNT_DISABLED`（实测 6ms，<5s）且无业务数据；登录（openid 与手机号路径）均 403 不发 token；列表/详情展示禁用与原因；`user_status_log disable` 1 条 + `operation_log user.disable` 含脱敏号 |
| U-N-09 | 通过 | 先写资产 123 分 / 456 分并禁用，再启用：200 状态恢复、禁用字段清空、资产不变（积分 123 / 余额 ¥4.56）、`enable` 审计与操作日志各 1 条；旧 token 不复活（401）；重新登录 200 且资产保留 |
| U-N-10 | 通过 | 未确认 409 `PHONE_BOUND_OTHER`（`details.phone_masked/rebind_required`）；确认换绑 200 进入同一 `user_no`，积分 300/余额 8640/等级「银卡会员」保留；旧 openid `unbound_at` 置位且保留历史、新 openid 绑定同 `user_id`、旧会话失效、`rebind` 审计；旧 openid 再登录 `phone_required` 不签发（U-E-15），新 openid 免手机号直登 |
| U-N-11 | 通过 | 等级值 2：`/mp/me` 与后台详情均显示「银卡会员」；`PATCH /admin/users/{id}` 不存在（404/405），C 端 profile 忽略 `level_value`，无修改入口 |
| U-N-12 | 通过 | 跳过资料：`nickname=微信用户`、`avatar_url=/assets/default-avatar.png`、`avatar_is_default=true`、`profile_completed=false`、`need_profile=true` |
| U-N-13 | 通过 | 回冲 1250 分：余额 7390 分=¥73.90，新增 `commission_reversal` 流水 −1250、`balance_after=7390`；`biz_type=commission_reversal` 筛选 total=1；倒序正确 |
| U-N-14 | 通过 | 写入 `payment_rebate +80`、`refund_reversal −40`、`exchange_deduct −100` 均落库可见，`biz_type` 精确筛选正确，无「抵现」「签到」类型流水；0 变动/空 `biz_type` 400 拒绝 |

### 02.2.2 异常与边界（20 条）

| ID | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| U-E-01 | 通过 | 手机号已绑其他账号：新微信登录 409 `PHONE_BOUND_OTHER` + `details.phone_masked/rebind_required`；不签发 token、不新建用户、不新增 identity、不自动合并；原微信仍可登录原账号 |
| U-E-02 | 通过 | 过期（now-301）与伪造/空登录 code 均 401 `CODE_INVALID` 且无用户创建；伪造/过期 phone_code 返回 400 `PHONE_AUTH_FAILED`（手机号授权路径，符合 U-AUTH-11） |
| U-E-03 | 通过 | 同一 login code 首次 200 建档、重放 401 `CODE_INVALID` 不发 token、不重复建号；phone_code 重放（换新 login code）同样 401 `CODE_INVALID` |
| U-E-04 | 通过 | 禁用用户：openid 登录、手机号路径登录、`/mp/auth/refresh` 均 403 `ACCOUNT_DISABLED` 且无 token；重新启用后旧 token 不复活 |
| U-E-05 | 通过 | 同佣金回调 3 次：首次 `idempotent=false`，后两次 `idempotent=true` 返回同一流水 id、余额只 +1250 一次、库内 1 条流水；同键不同金额 409 `IDEMPOTENCY_CONFLICT` 且余额不变 |
| U-E-06 | 通过 | 3 轮各以余额 150 并发两笔回冲 100：每轮结果严格 [200, 409]（失败 `INSUFFICIENT_BALANCE`），最终余额 50、仅 1 条 −100 流水、不为负 |
| U-E-07 | 通过 | 余额 150 回冲 200 → 409 `INSUFFICIENT_BALANCE`，余额仍 150，无新增流水 |
| U-E-08 | 通过 | 积分 0 扣 100 → 409 `INSUFFICIENT_POINTS`，余额 0，无负向流水 |
| U-E-09 | 通过 | 积分/余额入账/回冲 6 组缺键或空白键均 400 `IDEMPOTENCY_KEY_REQUIRED`；积分 65 字/余额 81 字超长 400；均无落账 |
| U-E-10 | 通过 | `mock-phone-denied` / `mock-phone-decrypt-fail` 均 400 `PHONE_AUTH_FAILED`（`details.retryable=true`），不建号、不占用手机号；恢复授权后同号登录首次建档；无 `phone_code` 仅返回 `phone_required` 不发 token |
| U-E-11 | 通过 | 昵称 1 字/21 字/空/空白/trim 后 1 字均 400 `VALIDATION_ERROR field=nickname` 且不改库；`  小满  ` trim 后保存、20 字边界成功 |
| U-E-12 | 通过 | 3MB ticket 413 `AVATAR_TOO_LARGE`、gif 415 `AVATAR_TYPE_UNSUPPORTED`、MIME 不一致 415 `AVATAR_MIME_MISMATCH`；3MB 实际对象 413、GIF 内容伪装 png 415、1200×600 非 1:1 400 `AVATAR_NOT_SQUARE`；直传 `avatar_url` 400 `AVATAR_URL_NOT_ALLOWED`；他人前缀/路径穿越/不存在对象 400；失败均保留原头像与原版本、不写 `profile_update` 审计、库内无微信临时链接 |
| U-E-13 | 通过 | 重复禁用 409 `USER_ALREADY_DISABLED`「已是禁用状态」，`user_status_log disable` 与 `operation_log user.disable` 均不新增；重复启用 409 `USER_ALREADY_ENABLED` |
| U-E-14 | 通过 | 无 `user:write` 账号调用禁用 403 `FORBIDDEN`、状态不变、无状态审计、写失败操作日志；前端按钮 `disabled` 且 title 提示缺少 `user:write`（02.3 权限与 UI 探针） |
| U-E-15 | 通过 | 换绑后旧 openid 登录返回 200 `status=phone_required`、无 token、不直接登录（与 U-N-10 合并验证） |
| U-E-16 | 通过 | 无 `user:phone:read`（自定义只读 + 内置商品运营）：普通详情 200 仅 `phone_masked`、`phone_full=null`、无密文/全量号；`include_phone=true` 与 `full_phone=true` 均 403 `FORBIDDEN`、响应无全量号、写失败审计（仅脱敏号）；列表对超管也仅脱敏；有 `user:phone:read` 时返回 `phone_full` 并写成功审计（日志不落全量号） |
| U-E-17 | 通过 | 用户近 1 条积分/余额流水 + 3 年前各 1 条：重启 `shop-api` 触发启动归档后，超期流水移入 `*_ledger_archive`（金额/余额/biz_type/幂等键/archived_at/created_at 完整可追溯），在线各保留 1 条；账户快照 `200\|250\|0#500` 归档前后不变；接口只返回在线流水且账户一致 |
| U-E-18 | 通过 | 禁用后等待 3 秒再携带旧 token：`/mp/me`、余额流水、`/mp/auth/refresh` 全部 403 `ACCOUNT_DISABLED`，响应不含 `user_no`/`phone_masked`/`items` 等业务数据 |
| U-E-19 | 通过 | SQL 直写 `balance_account=-1`、`point_account=-5` 均被 CHECK 拒绝并回滚、原值保持；流水 UPDATE/DELETE/TRUNCATE 均被触发器/权限拒绝、原流水保留 |
| U-E-20 | 通过 | 同一回冲事件 3 次：仅首次 `idempotent=false` 扣 300（1000→700），后两次 `idempotent=true` 返回原流水、余额保持 700、库内 1 条回冲流水 −300 |

## 02.3 必测要点核对（任务清单）

| 要点 | 结果 | 证据 |
| --- | --- | --- |
| 后台列表/搜索/筛选/分页 | 通过 | 探针 U-N-07（1286 用户）；UI `UI-ADMIN-LIST`（脱敏、昵称/ID/手机号前缀、等级+状态联动 643/129、20+分页、空态、首屏 503 重试、刷新失败保留 20 行） |
| 详情、脱敏与 `user:phone:read` | 通过 | 探针 `AUTH-PERM-PHONE-READ` / `U-E-16`；UI `UI-ADMIN-DETAIL`/`UI-ADMIN-PERM`（超管默认脱敏→查看全量→审计→隐藏；只读/商品运营 403 仍脱敏并记失败审计；看号账号可看全量仍禁写） |
| 禁用/启用（原因必填、旧令牌立即失效且启用后不复活、重复禁用 409 与审计） | 通过 | 探针 U-N-08/U-N-09/U-E-13/U-E-14/U-E-18；UI `UI-ADMIN-DISABLE-ENABLE`（未选原因/101 字备注拦截、禁用后列表/详情原因+操作人、旧 token 403、启用后旧 token 不复活、重复禁用 409「已是禁用状态」且审计不增） |
| 无权限按钮禁用与 403 | 通过 | UI `UI-ADMIN-PERM`/`UI-ADMIN-403`：无 `user:write` 列表/详情/侧栏按钮 disabled + 提示，接口 403 + 失败审计；无 `user:read` 403 页展示缺失权限码 `user:read` 且不渲染列表 |
| C 端模拟微信登录、协议勾选、手机号授权（模拟） | 通过 | 探针 U-AUTH-08/U-N-01/U-N-02/U-E-01/U-E-02/U-E-03/U-E-10；UI `UI-MP-LOGIN`（两份协议独立勾选/取消重新禁用、取消授权与解密失败不落库不占号、恢复后建档进 M2） |
| 昵称/头像校验 | 通过 | 探针 U-N-03/U-E-11/U-E-12；UI `UI-MP-SETUP`（1/21 字拦截、3MB 与 1200×600 拒绝且保留原默认头像、合规头像经 ticket→本地 OSS 直传→保存展示 OSS 图） |
| 个人中心、积分/余额流水分页与筛选 | 通过 | 探针 U-N-04/U-N-05/U-N-06/U-N-13/U-N-14；UI `UI-MP-MINE`/`UI-MP-POINTS`/`UI-MP-BALANCE`（50 积分分页 20/40/50，获得/消耗跨页筛选 20+5，M5 25 条 20+5，余额 ¥73.90 与 ±¥12.50 按元展示，无充值/提现入口，空态与首屏/第 2 页失败保留重试） |
| 令牌刷新轮换与退出、禁用用户客服页不泄露个人数据 | 通过 | 探针 U-AUTH-07-EXTRA（刷新轮换旧 token 401、退出撤销、7 天、仅存哈希）；UI `UI-MP-MINE`（手动续期旧 401/新 200、退出清本地并撤销）、`UI-MP-DISABLED`（个人中心与登录均独立禁用提示 + 联系客服，不渲染手机号/昵称/编号/积分） |
| C/后台/服务令牌隔离、伪造头 401、逐对象鉴权 | 通过 | 探针 `AUTH-ISOLATION`（C↔后台↔内部三端互斥 401、错误服务凭证 401）、`AUTH-FORGED-HEADERS`（四类伪造头 401）、`AUTH-OBJECT-OWNERSHIP`（C 端携带他人 `user_id` 仍只返回自身；后台逐权限码拦截） |
| 09 S-E-01 补测 | 通过 | 探针 `U-E-16 + 09 S-E-01`（自定义只读与内置商品运营两账号）；UI `UI-ADMIN-PERM` 商品运营前端 403 + 脱敏；§9 已同步更新 |

## 02.4 前端验收（独立复跑 + 独立 UI 探针）

- **`npm run test:e2e` 独立复核：76/76 PASS**（`ALL E2E PASSED: 76 checks`；含既有 52 项与 02 新增 24 项；`fontViolations=0`）。结果：`/home/trae/qa02-evidence/logs/e2e-results.json`（工作区副本 `artifacts/e2e-results.json`）、`logs/e2e-verify.log`、`e2e-screenshots/`（37 张）与工作区 `artifacts/screenshots/02-*.png`。控制台 6 条错误均为用例刻意触发的 409/403/404 业务响应（另 1 条 404 来自既有 01 商品用例）。
- **独立 UI 探针：15/15 PASS**（`probe_ui.mjs`、`ui_report.json`、`logs/ui_probe.stdout`；截图 `/home/trae/qa02-evidence/screens/` 11 张）：
  - 后台 1440：未登录跳真实登录并回跳、列表脱敏/搜索/分页/筛选/空态/两块失败恢复、详情脱敏与查看全量审计/隐藏、404/500 重试、权限按钮禁用/查看 403/无权限 403 页/商品运营只读、禁用原因必填与备注 100 字、旧 token 403、启用不复活、重复禁用 409 提示且审计不增、银卡展示与无标签/黑名单/调账入口；
  - 小程序 375 预览（`#preview-phone` 实测 375×812）：协议独立勾选、授权取消/解密失败不占号、姓名/头像校验与真实文件直传本地 OSS、个人中心脱敏/等级/资产/地址占位提示不跳转、手动续期轮换与退出、跳过资料默认态与完善入口、积分 50 条分页与获得/消耗跨页筛选、余额 25 条分页与按元展示/空态/无充值提现、换绑取消/确认与旧会话失效/旧 openid 需重绑、禁用用户个人中心与登录独立客服页无个人数据、全局字号/emoji/横向溢出审计。
- 视觉与规格字号对照：实测 02 页面计算字号集合 `[9, 9.5, 11, 12, 13, 15, 17, 22, 28, 34]`，全部落在仓库 01 基线 `34/28/22/17/15/13/12/11/9.5/9`，0 越界；`tabular-nums` 在数字元素生效；0 emoji；页面未捕获异常 0；点击 404 仅出现在刻意访问不存在用户 `999999999` 的接口（业务 404 态）。与 02 需求 §9 列举字号的差异见 02.5 第 4 项。

## 02.5 04 记录的 4 处文档差异核对（是否与需求一致）

| # | 04 记录差异 | 独立核对结论 | 证据与建议 |
| --- | --- | --- | --- |
| 1 | 标签/备注/黑名单/地址收敛 | **与需求一致**。需求 §1.2 明确排除用户标签与分组、人工调账、充值/提现、自助注销、多账号合并；§3.4/§7.1 无标签/黑名单/收货地址接口与页面。实现：无标签/黑名单/收货地址功能与入口；「备注」= 禁用补充说明（≤100 字，前后端均校验）；「黑名单」= 禁用/启用状态；设计稿 M3 的「收货地址 02+」保留为占位行，点击仅 toast 提示「不在 02 范围，本期未开放」且不跳转，无假页面 | 探针 U-N-08/U-E-11/U-N-09、UI `UI-ADMIN-LEVEL-DOC`/`UI-MP-MINE`。建议：无需改代码；若后续排期收货地址，另立需求 |
| 2 | M4 获得/消耗筛选实现 | **与需求一致（可接受口径）**。需求 U-PTS-02/03 与设计 M4 仅要求类型筛选、每页 20 与倒序；后端仅支持精确 `biz_type` 过滤，前端按后端页（20/页）顺序拉取并筛选正/负变动凑满 20 条 +1 探测 `hasMore`。独立构造「最新 25 条全为负、较早 25 条全为正」夹具：获得筛选首屏 20 条全正且可加载更多，二次加载到 25 条并显示「没有更多了」；消耗筛选同为 20+5；全部 50 条为 20→40→50 | UI `UI-MP-POINTS`。观察 O-02-02：深页每次从后端第 1 页重扫、且 `maxBackendPages=200`（约 4,000 条）上限，超大数据量下筛选可能截断/`hasMore` 误判，建议后续在内部契约支持方向筛选 |
| 3 | 资料版本口径 | **实现与 TECH §12.5.8 一致，但与需求 §7.6「服务端幂等（同一资料版本）」存在口径偏差（低危 D-02-02）**。后端支持可选 `version` 乐观锁：同内容重复提交 200 且不递增版本/不重复审计、旧版本不同内容 409 `VERSION_CONFLICT`、不传版本无条件更新并递增版本；但 `/mp/me` 不返回 `version`，小程序资料保存请求仅传 `nickname` + 可选 `avatar_object_key`，未传 `version`，依赖按钮 `saving` 禁重复提交 + 同内容幂等 | 探针 `PROFILE-VERSION-EXTRA`、UI `UI-MP-SETUP`（抓包确认请求无 `version`、`/mp/me` 无 `version`）。建议：文档明确按「内容幂等 + 按钮防重」或 `/mp/me` 增加 `version` 由前端回传，二者收敛其一 |
| 4 | 字号阶梯 | **实现与 01 仓库基线及 02 设计稿页脚一致，但与 02 需求 §9 列举值不一致（文档内部亦矛盾，观察 O-02-01）**。01 需求 §9 为 `34/28/22/17/15/13/12/11`（表格正文 13.5），02 需求 §9 写「沿用 01 同一阶梯，不新增字号」却列举 `32/27/26/21/14.5/13.5/13/12.5/12/11.5/11/10.5/10`；02 设计稿 CSS 实际混用 32/27/26/21/14.5/13.5/12.5/11.5/10.5/10 及 17/18/19/20/22/28/30，页脚标注 34/28/22/17/15/13/12/11。实现统一为 01 基线，02 全页面实测集合 `[9, 9.5, 11, 12, 13, 15, 17, 22, 28, 34]`，0 越界、无新增字号 | UI `UI-VISUAL-375` 与 `ui_report.json` audits。建议：产品/设计收敛 02 §9 与设计稿 CSS 到 01 基线，避免后续多端各按一套字号 |

## 02.6 缺陷与观察项

| 编号 | 级别 | 是否阻断 | 摘要 |
| --- | --- | --- | --- |
| D-02-01 | 低 | 否 | `POST /admin/users/{id}/disable` 缺必填 `reason` 字段返回 422 `text/plain`（Axum JSON 反序列化默认），不符合统一 JSON 错误契约与 400 字段级口径 |
| D-02-02 | 低 | 否 | 资料版本乐观锁未在小程序端启用：`/mp/me` 不返回 `version`、前端保存不传 `version`，跨端并发不同内容后写覆盖；与需求 §7.6「同一资料版本」口径偏差（TECH 已声明） |
| O-02-01 | 观察 | 否 | 02 需求 §9 字号阶梯与 01 基线/实现/设计稿页脚不一致（详见 02.5 第 4 项），文档需收敛 |
| O-02-02 | 观察 | 否 | M4 获得/消耗筛选翻页每次从后端第 1 页重扫，且有 200 个后端页（约 4,000 条）上限，超大数据量可能截断或 `hasMore` 误判；建议后端支持方向筛选 |
| O-02-03 | 观察 | 否 | 后台禁用弹层补充说明 `maxlength=120` 而业务上限 100，输入 101–120 字后由提交校验报错拦截（有计数器与错误提示、无数据风险）；建议 `maxlength=100` |
| O-02-04 | 观察 | 否 | 默认头像 URL `/assets/default-avatar.png` 在仓库/预览静态资源中无对应文件；当前后台与小程序均按 `avatar_is_default` 用首字/本地 SVG 渲染默认态，未产生可见破图，若后续直接渲染该 URL 将 404 |
| O-02-05 | 观察 | 否 | 09 需求 S-E-01 字面为「调用用户详情接口 → 403」，02 实现口径/TECH §12.5.7 为「普通详情 200 脱敏、显式申请全量 403 + 失败审计」，本次按任务口径验收通过；建议 09 文档同步收紧表述 |
| O-02-06 | 观察 | 否 | 后台用户列表手机号前缀检索先按状态/等级取全量再内存解密过滤（TECH §12.5.6 已记录取舍）；1,286 用户实测正常，用户规模继续增长时存在内存/响应时延风险，未做压测 |

**D-02-01（低危）缺必填 `reason` 字段返回 422 纯文本**
- 位置：`POST /admin/users/{id}/disable`（[admin.rs](crates/api/src/user/admin.rs#L72-L87)、`AdminUserDisableRequest` [user.rs](crates/domain/src/user.rs#L537-L541)），Axum `Json` 提取失败默认响应。
- 复现：超管 Bearer，请求体 `{}` → `HTTP 422 Unprocessable Entity`，`content-type: text/plain`，正文 `Failed to deserialize the JSON body into the target type: missing field 'reason' at line 1 column 2`。
- 期望：按 TECH §12.2 统一 JSON 错误 `{code,message,field}` 返回 400（如 `{"reason":""}` 已返回 400 `VALIDATION_ERROR field=reason`）。
- 实际：422 纯文本，字段级错误不可被前端/调用方按既有错误契约解析；不改变状态、无数据风险，前端因必选下拉与本地校验不会触发。
- 影响与建议：仅 API 调用方；建议在 Axum 侧统一 JSON rejection 映射为 400 JSON（或对该请求体把 `reason` 设为 `Option<String>` 并在 `validate_disable_reason` 处理空值），并排查其他非 Option 必填 JSON 字段。证据：`probe_backend.mjs` `ERR-FORMAT-DISABLE-OMIT-REASON`、`logs/backend_probe.stdout`、`backend_report.json`。

**D-02-02（低危）资料保存乐观锁未端到端启用**
- 位置：[service.rs](crates/infra/src/user/service.rs#L909-L998)（`version` 可选）、[setup.ts](miniprogram/src/pages/profile/setup.ts#L130-L163)（仅提交 `nickname`/`avatar_object_key`）、[service.rs](crates/infra/src/user/service.rs#L23-L29)（`PROFILE_SELECT` 不返回 `version`）。
- 复现：抓包确认资料保存请求无 `version`、`/mp/me` 无 `version`；两设备先后以不同昵称保存均 200（后写覆盖）；客户端重复点击由 `saving` 禁用按钮；同内容重复提交 200 不递增版本/不重复审计（已测）。
- 期望：需求 §7.6「按钮禁用 + 服务端幂等（同一资料版本）」；实际：同内容幂等成立，但跨端并发不同内容无 409 冲突保护，版本乐观锁仅对显式传入 `version` 的调用方生效。
- 影响与建议：轻微并发覆盖风险，无安全/资产影响；建议 `/mp/me` 返回 `version` 并由资料页回传，或把文档统一为内容幂等口径。证据：`PROFILE-VERSION-EXTRA`、`UI-MP-SETUP`。

**观察项（不阻断，摘要见上表）**：O-02-01 字号文档口径；O-02-02 M4 深页/4000 条上限与重复拉取；O-02-03 备注 textarea `maxlength=120`；O-02-04 默认头像 URL 静态文件缺失（当前无可见破图）；O-02-05 09 S-E-01 字面与 02 口径差异；O-02-06 后台列表内存解密检索性能取舍。

## 02.7 未测项、范围外与证据路径

- **未测（不得记为已联调）**：
  - 真实微信接口（`jscode2session`、`getuserphonenumber`）与微信开发者工具/扫码/真机：**未测**；本次全部使用后端 `WECHAT_ADAPTER=mock` 与 375 浏览器预览桥接模拟，不视为真实微信联调。
  - 生产/真实阿里云 OSS Bucket 头像直传（签名、跨域、公网访问、HEAD/Range）：**未测**；本次使用本地 OSS PostObject 兼容替身 `http://hope-assets.127.0.0.1.nip.io:19000`，非生产 OSS。
  - 04 佣金/10 营销真实业务链路调用内部契约、真实结算/退款/积分发放场景：**未测**（仅内部契约接口级验证与夹具写入）。
  - Redis 缓存/限流：02 未接入，本次未测。
  - 生产密钥与部署：`PHONE_ENCRYPTION_KEY` 使用 README 开发兜底；网关剥离伪造 `x-forwarded-for`、HTTPS 等未测。
  - 6 小时归档周期：仅验证启动触发归档，长周期定时未等待；未做 k6 压测/长稳（按要求不做）。
- **按要求未做**：发布、部署、压测、真实 OSS；未改产品代码、迁移、`docs/product/` 冻结文档；未触碰 1224 / 1221 仓库；仅原位更新本文件（新增 02 小节 + 更新 09 S-E-01）。
- **证据目录**：`/home/trae/qa02-evidence/`
  - 环境与复现：`reset_env.sh`、`start_services.sh`、`seed_admin.py`、`seed_assets02.mjs`、`oss_stub.mjs`（本地 OSS 替身）、`logs/01-migrate.log`、`02-seed-admin.log`、`03-db-schema.txt`、`04-seed-demo.log`、`05-seed-assets.log`/`.json`、`06-migration-reversible.txt`、`shop-api.log`、`oss-stub.log`、`vite-admin.log`、`vite-mp.log`
  - 后端独立探针：`probe_backend.mjs`、`logs/backend_probe.stdout`、`backend_report.json`（42 项：41 通过 / 1 失败 D-02-01）
  - 归档独立校验：`probe_archive_check.mjs`、`logs/archive_probe.log`（3/3 通过）
  - 前端 e2e 复跑：`logs/e2e-verify.log`、`logs/e2e-results.json`、`e2e-screenshots/`（37 张，另工作区 `artifacts/`）
  - 独立 UI 探针：`probe_ui.mjs`、`logs/ui_probe.stdout`、`ui_report.json`（15/15 通过 + 字号/emoji/错误审计）、`screens/`（11 张：后台列表/详情/禁用弹层/403 + 小程序登录/我的/积分/余额/禁用/登录禁用/换绑 375）
- **阻断项清单**：无。低危 D-02-01 / D-02-02 与观察项 O-02-01..06 不阻断验收，可在后续迭代处理；09 S-E-01 已补测通过。

# 03 订单模块独立验收（2026-12-25）

## 03.0 结论（先写）

- **03 订单模块（后端 + 前端，含售后）独立验收通过，无阻断项**。首轮验收对象 `main = e329fc1` 发现高危缺陷 D-03-01；开发于 `main = f052747` 修复后，本轮按原复现路径**只定向复验 D-03-01**（未重跑全量）**5/5 通过**，D-03-01 已关闭（详见 03.7）。验收按本机独立环境实测（全新库、迁移 up→down→up、种子超管、`WECHAT_PAY_ADAPTER=mock`、`MARKETING_ADAPTER=http` 指向自写无状态 10 模拟桩、`COMMISSION_ADAPTER=mock`、admin-web 1440 + 小程序 375 预览），不采信开发自测结论；未改产品代码、迁移与冻结文档，仅原位更新本文件。
- 规格 `docs/product/product-03-requirements.md` v0.4 §8：**正常 18/18 通过；异常 23/23 通过**。首轮补充必测「已取消订单支付回调幂等重放」失败（D-03-01：同 `transaction_id` 重复回调 3 次生成 3 条退款单/3 条异常并遗留 pending 退款）；修复后定向复验：同交易号回调 3 次仅 1 条退款/1 条异常且结果幂等，6 并发重放只处理一次，跨单同交易号 409，部分唯一索引与历史数据迁移 up→down→up 实测生效。
- 首轮独立后端探针 **45 项：44 通过 / 1 失败**（唯一失败为 D-03-01，已修复关闭）；独立 UI 探针 **12/12 通过**（后台 1440 与小程序 375，含异常态与权限 403/409）；独立复跑 `npm run test:e2e` **95/95 PASS**（既有 76 项无回退 + 03 新增 19 项，`fontViolations=0`，`consoleErrors=6` 均为刻意触发的 409/403/404 业务响应）；独立复跑 `cargo test --workspace` **287/287 通过**（首轮基线；D-03-01 定向复验未重跑全量）；D-03-01 定向复验探针 **5/5 通过**（`probe_d0301.mjs`）。
- 发号回归通过：库存不足/报价非法失败后同 nonce 重试 `order_no` 必不同且 `quote:{order_no}` 不命中旧缓存；并发下单不重号不超卖；HP/AS/RF 独立序列不复用；迁移 `20261225160000` 与 `20261225150000` up→down→up 可逆（主库与临时库均实测）。
- 权限、脱敏、操作日志、库存 08 台账、超时关单/10 天自动收货/48h 售后提醒、售后 7 天窗口、行分摊与退货退款流程均按规格通过。
- 已知延后项 02 模块 D-02-01、D-02-02 不纳入本轮范围，不作为 03 阻断。真实微信支付商户、微信开发者工具/真机、真实 10 营销与 04 佣金服务均**未测（未联调）**。

## 03.1 独立环境与可复现性

| 项 | 实测 |
| --- | --- |
| 数据库 | 全新隔离库 `hope_qa03`（PostgreSQL 17.12，`/home/trae/pg17`，端口 55433）；迁移账号 `qa03_migrator` 与应用账号 `qa03_app` 分离，应用账号对 `operation_log` 回收 UPDATE/DELETE/TRUNCATE；另建 `hope_qa03_migtest` 做迁移回退验证、`hope_qa03_test` 供集成测试 |
| 迁移 | 首轮 `./target/debug/migrate` 成功，`_sqlx_migrations` 7 条均 `success=true`（含 `20261225150000 create order module`、`20261225160000 order_doc_no_sequences`），主库 12 张 03 表 + 2 触发器 + 3 序列；`20261225160000` up→down（3 序列删除、`order_doc_seq` 保留）→up（3 序列重建）成功；临时库 `160000 down + 150000 down` 后 03 表/触发器/函数/序列均为 0，再 up 恢复 12 表 + 2 触发器 + 3 序列（[02-migrate-up.txt](/home/trae/qa03-evidence/logs/02-migrate-up.txt)、[03-module-reversible.txt](/home/trae/qa03-evidence/logs/03-module-reversible.txt)）。D-03-01 修复新增 `20261225170000_order_anomaly_cancelled_paid_idem`（部分唯一索引 `uk_order_anomaly_cancelled_paid_txn`）：在含历史重复数据的库上实测 up（最早记录保留交易号、重复记录置空且 detail 保留原号、5 条审计不删）→down（索引删除、数据保留）→up（索引重建），另在全新库 `hope_qa03_d0301_fresh` 实测 8 条迁移与索引创建成功（[08-migration-170000.txt](/home/trae/qa03-evidence/logs/08-migration-170000.txt)） |
| 种子超管 | 按 [e2e/README.md](e2e/README.md) 原脚本 `uv run --with argon2-cffi --with cryptography` 复现 `13800000001/AdminPass1`；`POST /admin/auth/login` 200 返回超管令牌 |
| 后端 | `cargo build --bin shop-api --bin migrate`（rustc 1.96.0）；`shop-api` 绑定 `127.0.0.1:8080`：`APP_ENV=development`、`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`MARKETING_ADAPTER=http` + `MARKETING_API_BASE=http://127.0.0.1:19020`（自写无状态 10 模拟桩：券 `888888` 减 10 元、`777777` 减 20 元、`666666` 模拟会员 9 折 + 券减 10 元、`999999` 返回 409 `COUPON_UNAVAILABLE`、`555555` 返回非法报价；校验 `x-service-token` 并记录调用）、`COMMISSION_ADAPTER=mock`、`SERVICE_API_TOKEN=qa03-service-token`、`OSS_*` 指向本地 OSS 替身（仅 e2e 前置，非生产 OSS） |
| 前端 | `npm ci`；admin-web Vite `127.0.0.1:5173`、小程序预览 `127.0.0.1:5174`；Chrome headless `/opt/google/chrome/chrome`，后台 1440×960，小程序 `#preview-phone` 375×812（WXML/WXSS 浏览器预览，**非微信开发者工具/真机**） |
| 前置数据 | `node e2e/seed-demo.mjs` 写入 31 商品与分类；经真实 05 上传流程（ticket → 本地 OSS 替身 → 完成入库）写入 8 张 800×800 PNG 素材 |

证据：`/home/trae/qa03-evidence/reset_env.sh`、`start_services.sh`、`restart_api.sh`、`seed_admin.py`、`seed_assets03.mjs`、`marketing_stub.mjs`、`notify.mjs`、`oss_stub.mjs`、`logs/01-migrate.log`、`02-migrate-up.txt`、`03-module-reversible.txt`、`04-seed-admin.log`、`05-db-schema.txt`、`06-seed-demo.log`、`07-seed-assets.log`、`shop-api.log`、`marketing-stub.log`、`oss-stub.log`、`vite-admin.log`、`vite-mp.log`。

## 03.2 §8 验收断言逐条结果

独立后端探针：`/home/trae/qa03-evidence/probe_backend.mjs`，结果 `backend_report.json`、`logs/backend_probe.console`/`backend_probe.stdout`。

### 03.2.1 正常路径（18 条）

| ID | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| ORD-N-01 | 通过 | B1：99.00×2 → 待支付，`item_amount=19800`、`pay_amount=19800`、运费 0、会员/券折扣 0；地址/商品/买家备注快照；08 可用 −2、锁定 +2，`inventory_ledger` 1 条 `lock:{order_no}:{sku_id}` +2 |
| ORD-N-02 | 通过 | C2：mock 回调 200 `result=success`；订单转 `paid`、支付记录 1 条（`pay:{transaction_id}`）、08 扣减 1 条 `deduct:{order_no}:{sku}`、10 paid 积分 80 写入 `point_awarded`、佣金快照 `1000/800/500/400`（04 mock + 分销员夹具） |
| ORD-N-03 | 通过 | E2 / UI-ADMIN-SHIP：待发货发货（顺丰 + 运单号）→ 待收货，`shipment` 1 条、订单日志 `ship`、操作日志 `order.ship` 含前后值 |
| ORD-N-04 | 通过 | G1：发货 10 天订单重启触发启动扫描 → `completed`、写 `completed_at` 与 `auto_confirm_receipt` 日志；再次扫描状态与完成时间不变 |
| ORD-N-05 | 通过 | F1：完成订单 2 件每件 9900，选 1 件申请 → 售后单待处理、1 行 1 件 9900、凭证 1 张、订单仍 `completed`、写 `after_sale_apply` 日志 |
| ORD-N-06 | 通过 | D2 / UI-MP-DETAIL-CANCEL：待支付用户取消 → `cancelled/user`、08 `unlock` −2 流水、可用恢复；重复取消幂等且不重复释放 |
| ORD-N-07 | 通过 | G1：待支付 31 分钟订单重启扫描 → `cancelled/timeout`、`unlock` 流水 1 条、订单日志 `timeout_cancel`、库存可用恢复 |
| ORD-N-08 | 通过 | F6：待处理未发货 `refund_only` 同意 → 退款 9900 成功（`refund_no=after_sale_no`）、订单保持 `completed`、`refunded_amount=9900`、明细已退 1 件；10 refund 调用 1 次 |
| ORD-N-09 | 通过 | D1：下单后修改地址与商品名称/价格，订单详情仍为下单快照；后台备注不返回 C 端 |
| ORD-N-10 | 通过 | A2 / UI-MP-ADDRESS：2 条地址设第二条默认 → 仅第二条默认、原默认取消（部分唯一索引兜底） |
| ORD-N-11 | 通过 | F4：待处理售后用户撤销 → `closed`、写 `after_sale_closed` 日志，7 天内可重新申请；重复撤销幂等 |
| ORD-N-12 | 通过 | F9：完成时间置为上海时区 7 天前 23:59:59 → `after_sale_eligible=true`，申请成功 |
| ORD-N-13 | 通过 | F10：SQL 夹具构造两行已完成订单（鞋 21200×1 + T 恤 9900×1），两行各 1 件申请 → 2 行合计 31100、按行实付分摊；同意后全部退完转 `refunded`，10 refund 31100 |
| ORD-N-14 | 通过 | F7：2 件已退 1 件后 7 天内再申请剩余 1 件成功；全部退完订单转 `refunded`、`close_reason=refund`，之后申请 409 `ORDER_NOT_AFTER_SALEABLE` |
| ORD-N-15 | 通过 | B4：商品 10000，模拟 10 quote 返回会员折扣 1000 + 券 1000 → 订单快照 `member=1000/coupon=1000/discount=2000/pay=8000`、`coupon_instance_id=666666`；quote 调用键 `quote:{order_no}` 与明细/券/地址契约正确（10 规则为模拟桩，非真实 10） |
| ORD-N-16 | 通过 | C2：实付 8000，分销员夹具 `distributor_id=777` → 10 paid 返回 80 积分写入 `point_awarded=80`；04 mock 回写 `l1_bps=1000,l1_amount=800,l2_bps=500,l2_amount=400`（模拟 04，非真实联调） |
| ORD-N-17 | 通过 | E5 / UI-ADMIN-CANCEL：已支付待发货 212.00 后台取消 → 原路全额退款成功（`RF` 单号）、订单 `cancelled/admin`、`refunded_amount=pay_amount`、不调用 08 release、库存 on_hand/locked 不变、10 refund 按 `refund:{refund_no}` 调用 1 次 |
| ORD-N-18 | 通过 | G1：待处理售后 `created_at` 置 49 小时前重启扫描 → `reminded_at` 写入、订单日志 `after_sale_reminder` 1 条、状态仍 `pending`（不自动同意/拒绝）；47 小时售后不提醒；重复扫描不重复提醒 |

### 03.2.2 异常与边界（23 条）

| ID | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| ORD-E-01 | 通过 | C3：同一 `transaction_id` 连续 3 次回调 → 200（首次 `success`，后两次 `idempotent_success`）；支付记录 1 条、`payment_success` 日志 1 条、扣减流水 1 条、库存只扣 1 次、积分不重复 |
| ORD-E-02 | 通过 | B6：可用 1 买 2 → 409 `INSUFFICIENT_STOCK`（details `available=1,requested=2`），无订单、无锁库流水、库存不变 |
| ORD-E-03 | 通过 | C8：3 轮用户取消与支付回调并发，仅一方生效且库存一致（paid 无 release / cancelled 无 deduct）；超时取消后回调 200 `anomaly_refund`、不扣减；已取消订单重复回调幂等见 03.7 定向复验通过 |
| ORD-E-04 | 通过 | F2：行实付 9900 申请 10000 → 409 `REFUND_EXCEEDS_PAID`，不创建售后 |
| ORD-E-05 | 通过 | F6：待处理售后两个并发同意 → 严格 `[200, 409 AFTER_SALE_ALREADY_PROCESSED]`，退款记录仅 1 条、10 refund 仅 1 次 |
| ORD-E-06 | 通过 | F9：完成时间置为上海时区 8 天前 → `after_sale_eligible=false`，申请 409 `AFTER_SALE_EXPIRED`，不创建售后 |
| ORD-E-07 | 通过 | D2：已发货订单用户取消 → 409 `ORDER_NOT_CANCELABLE`，状态仍 `shipped` |
| ORD-E-08 | 通过 | E2：待支付订单后台发货 → 409 `ORDER_NOT_SHIPPABLE`，不写物流 |
| ORD-E-09 | 通过 | D3：待收货确认收货成功；重复确认 200 返回原结果，`completed_at` 不变 |
| ORD-E-10 | 通过 | F3：已有进行中售后再次申请 → 409 `AFTER_SALE_EXISTS`；3 并发申请仅 1 成功 2 冲突，库内 1 张 |
| ORD-E-11 | 通过 | C5：回调金额 10000 ≠ 订单 9900 → 400 `PAYMENT_AMOUNT_MISMATCH`，订单保持待支付，`order_anomaly amount_mismatch open=1` |
| ORD-E-12 | 通过 | C4：伪造签名/缺签名头/缺时间戳/过期或未来 301s 时间戳/篡改报文均 401；商户号/appid 不一致 400；订单保持待支付、无支付记录、库存不变 |
| ORD-E-13 | 通过 | E2 / UI-ADMIN-SHIP：待发货重复发货 → 409 `ALREADY_SHIPPED`，`shipment` 仍 1 条 |
| ORD-E-14 | 通过 | E7 / UI-ADMIN-AFTERSALE：只读账号调用同意 → 403 `FORBIDDEN`，不产生退款，写 `operation_log` `order.aftersale_approve` `result=0 error_code=FORBIDDEN`；前端弹层展示 403 与缺失权限码 |
| ORD-E-15 | 通过 | F2 / UI-MP-AFTERSALE：售后金额 0 → 400 字段级（`refund_amount` / 顶层 `amount`），不创建售后；前端本地拦截 |
| ORD-E-16 | 通过 | A2 / UI-MP-ADDRESS：地址簿 20 条后新增第 21 条 → 400 `ADDRESS_LIMIT`；前端提示上限与 `ADDRESS_LIMIT` |
| ORD-E-17 | 通过 | B2：同 nonce 重复提交（顺序 3 次 + 并发 4 次）均返回原订单，仅 1 条订单/1 条锁库流水 |
| ORD-E-18 | 通过 | E5：已取消（已退款）订单再次取消 → 409 `ORDER_NOT_CANCELABLE`，退款记录仍 1 条 |
| ORD-E-19 | 通过 | F2 / F7：行数量 2 已退 1 再申请 2 → 400 `QTY_EXCEEDS_REFUNDABLE`，不创建售后 |
| ORD-E-20 | 通过 | F10：多行订单退完一行后再次申请该行 → 409 `REFUND_EXCEEDS_PAID`，累计退款不超行实付；另一行可继续退完转 `refunded` |
| ORD-E-21 | 通过 | B5 / UI-MP-BUY-PAY：券 `999999` → 10 返回 409 `COUPON_UNAVAILABLE` 映射为下单 409，不建单、不锁库、库存不变 |
| ORD-E-22 | 通过 | C3：同交易号回调 3 次，10 paid 按 `paid:{order_no}` 被调用 3 次（仅首次生效、后两次 `idempotent=true`）；04 mock 快照按 `snapshot:{order_no}` 幂等，积分与佣金字段不重复 |
| ORD-E-23 | 通过 | G2：内部 `release` 缺 `sku_id` → 400 `VALIDATION_ERROR field=sku_id`（含「幂等键必须含 sku_id」）；无服务令牌 401；错误幂等键 409；补齐后按 SKU 释放 1 条 `release:{order_no}:{sku_id}` 流水且重放幂等 |

## 03.3 必测要点核对（任务清单）

| 要点 | 结果 | 证据 |
| --- | --- | --- |
| C 端下单（地址、金额、运费、优惠） | 通过 | B1/B4/B5/B6/B7/B8：金额整数分勾稽、运费 0、模拟 quote 折扣快照、券不可用 409、库存不足 409、下单幂等 |
| mock 支付回调（验签、解密、幂等重放） | 通过（D-03-01 修复后复验） | C3/C4/C5/C6/C8 正常与非法回调、金额校验、未知单 404、重复交易号 409、并发取消/回调互斥通过；首轮 C7 已取消订单重复回调不幂等 → D-03-01，f052747 修复后 03.7 定向复验 5/5 通过（1 退款/1 异常/结果幂等、并发只处理一次、跨单 409、索引与迁移可逆） |
| 库存 lock/deduct/release 与 08 台账一致 | 通过 | B1/C2/D2/E5/G1：`inventory_ledger` 幂等键与流水逐笔核对；取消/超时 release；已支付取消/退款不 release；E-23 内部契约校验 |
| 超时关单 | 通过 | G1：31 分钟待支付启动扫描取消并释放、日志 `timeout_cancel`；重复扫描幂等 |
| 后台列表/筛选/脱敏 | 通过 | E1 / UI-ADMIN-LOGIN-LIST：订单号/手机号/收货人/关键词/状态/上海自然日筛选、分页、空态、失败重试；列表与详情无完整手机号 |
| 详情时间线、发货与运单更正 | 通过 | E1/E2/E3 / UI-ADMIN-DETAIL/SHIP：商品/地址/支付/物流/日志/售后时间线；发货校验、重复 409、24h 更正一次/二次 409/超期 409/相同值不耗次数 |
| 取消待支付、退款（已支付取消只退款） | 通过 | E5/E6 / UI-ADMIN-CANCEL：待支付释放库存无退款；已支付全额退款不 release 不回补；已发货/完成/已取消 409；原因超 200 字 400 |
| 售后审核、内部备注、权限码与 403/409 | 通过 | F1–F12、E4、E7 / UI-ADMIN-AFTERSALE：同意/拒绝/退货确认、备注前后值日志与 C 端隔离、权限矩阵 403+失败审计+成功操作日志、并发 409 |
| 售后规则（申请/审核/退货退款/撤销/7 天） | 通过 | F1–F12：行与数量、金额上限、进行中唯一、撤销/再申请、拒绝理由、退货流程、7 天窗口、按件分摊 3333/3333/3334、多行 31100 |
| 发号回归（失败重试不重号、quote 不命中旧缓存、并发不重号、AS/RF 同口径） | 通过 | B7：报价非法失败单 `HP...0007` → 重试 `HP...0008`；库存失败 `HP...0009` → 补货重试 `HP...0010`，`quote:{order_no}` 均未命中缓存；B8 并发 6×2 件 5 成功单号互异不超卖；F12 末尾失败单 `HP...0064` 占号不回退、下一单 `HP...0065`；AS 18 个/RF 6 个唯一且格式正确 |
| 前端 e2e 复核 95 项 + 独立 UI 探针 | 通过 | `npm run test:e2e` **95/95 PASS**（`artifacts/e2e-results.json` 与证据副本）；独立 UI 探针 **12/12 PASS**（后台 6 项 + 小程序 6 项） |

## 03.4 前端验收（独立复跑 + 独立 UI 探针）

- **`npm run test:e2e` 独立复核：95/95 PASS**（`ALL E2E PASSED: 95 checks`；既有 76 项 + 03 新增 19 项；`fontViolations=0`；`consoleErrors=6` 均为用例刻意触发的 409/403/404 业务响应）。环境：`E2E_SERVICE_TOKEN=qa03-service-token` 与后端一致；`WECHAT_PAY_ADAPTER=mock` + 本地预览回调桥经真实 `/mp/payments/wechat/notify` 验签入账；`MARKETING_ADAPTER=http` 指向自写无状态 10 桩。结果：`/home/trae/qa03-evidence/logs/e2e-verify.log`、`e2e-artifacts/e2e-results.json`、`e2e-artifacts/screenshots/`（45 张，另工作区 `artifacts/`）。
- **独立 UI 探针：12/12 PASS**（`probe_ui.mjs`、`ui_report.json`、`logs/ui_probe.stdout`；截图 `/home/trae/qa03-evidence/screens/` 9 张）：
  - 后台 1440（6 项）：真实登录/列表脱敏/订单号与关键词筛选/空态/分页/首屏 503 重试保留筛选/刷新失败保留列表；详情金额/快照/脱敏/时间线/备注空与 201 字拦截/备注不回传 C 端；发货校验与成功/滞留重复发货 409 `ALREADY_SHIPPED`/运单更正一次成功、二次 409、超 24h 409 `TRACKING_CHANGE_EXPIRED`；取消弹层待支付释放库存、已支付不 release 说明与退款 ¥212、已发货隐藏取消入口；售后列表筛选脱敏/仅退款同意与并发 409/拒绝必填与用户可见/退货同意→退货中→确认退款/只读账号 403 权限码/无 `order:read` 403 页；详情 404 与 503 重试；视觉 1440 字号合规、0 emoji、0 横向溢出。
  - 小程序 375 预览（6 项）：立即购买→无地址禁用与新增校验→选择回填→券 888888 实付 18800/积分 188→取消支付保留订单与重试成功；订单列表状态分栏/加载更多/售后栏/空态去逛逛/列表与详情故障注入重试；详情快照/物流/确认收货/取消页释放库存/已发货无取消入口；售后申请 0 元拦截、超额 409、凭证最多 3 张、默认分摊 ¥99、撤销→关闭→再申请、拒绝理由可见、同意后已完成+¥99；地址簿唯一默认/切换/编辑校验/删除默认不自动指定/20 条上限提示；375 画布 375×812 视觉合规、pageerror=0。
- 与 e2e 互补：UI 探针额外覆盖「刷新失败保留列表」「详情 503 重试」「超 24h 运单更正 409」「只读账号拒绝 403」「地址簿 20 条上限提示」「支付取消→重试」等异常态；e2e 覆盖完整 19 项 03 用例与既有 76 项回归。

## 03.5 缺陷与观察项

| 编号 | 级别 | 是否阻断 | 摘要 |
| --- | --- | --- | --- |
| D-03-01 | 高 | 否（已关闭） | 已取消订单收到重复支付回调（同一 `transaction_id`）未幂等：重复创建退款单/异常记录并重复进入退款通道，后续因 `ck_orders_refunded` 失败遗留 `pending` 退款与 `manual_refund` 异常；**f052747 已修复，03.7 定向复验 5/5 通过** |
| O-03-01 | 观察 | 否 | 内部备注实现为覆盖写 `orders.remark`（历史 before/after 在订单日志与操作日志），需求 ORD-ADM-04 字面为「追加」；TECH §13.5 #16 已声明，建议产品确认口径 |
| O-03-02 | 观察 | 否 | 后台取消已支付订单终态为 `cancelled`（`close_reason=admin`）而非 `refunded`；ORD-N-17 未约束终态，TECH §13.5 #4 已声明 |
| O-03-03 | 观察 | 否 | ORD-E-20 单行全退后订单转 `refunded`，再次申请返回 409 `ORDER_NOT_AFTER_SALEABLE`；`REFUND_EXCEEDS_PAID` 仅在多行部分退款场景命中（已用夹具验证），建议需求明确错误码优先级 |
| O-03-04 | 观察 | 否 | 已取消订单异常退款因 `paid_at` 为空不调用 10 refund/04 回冲（10 paid 亦未调用），与「退款完成调用 10 refund」字面有差异，建议文档明确异常退款口径 |
| O-03-05 | 观察 | 否 | Q-07 退款通道失败转人工在运行二进制无黑盒注入入口（`MockWechatPayGateway::set_refund_failure` 仅进程内/单测可控），本次仅由 `cargo test` 单元测试覆盖，未做接口级实测 |
| O-03-06 | 观察 | 否 | 48h 售后提醒告警适配器 `TracingOrderAlertGateway` 仅输出 tracing WARN 日志，未接真实通知通道（TECH 已声明）；本次验证 `reminded_at`/订单日志/状态不变，告警送达未测 |
| O-03-07 | 观察 | 否 | 小程序确认订单页预估金额不含会员折扣/券抵扣（提交后以服务端快照为准，TECH §13.5 #16 已声明）；与 ORD-BUY-02「金额明细」字面略有差异 |
| O-03-08 | 观察 | 否 | 已知延后项 02 D-02-01、D-02-02 按任务要求不纳入本轮，不作为 03 阻断 |
| O-03-09 | 观察 | 否 | 历史库中修复前已产生的重复异常退款单（如 `RF20261225000003/00004` `pending`）按迁移口径仅去重 `order_anomaly` 幂等键、不自动清理退款记录；上线后需按运维/人工对账处理历史 pending 退款 |

**D-03-01（高危，已修复关闭）已取消订单重复支付回调未幂等，重复退款并遗留 pending 退款**
- 位置：[payment.rs](crates/infra/src/order/payment.rs#L210-L243)（幂等判定仅查询 `payment.transaction_id`）与 [payment.rs](crates/infra/src/order/payment.rs#L367-L443)（`ORDER_STATUS_CANCELLED` 分支只创建 `RF` 退款与 `order_anomaly`，不落 `pay:{transaction_id}` 或等价幂等记录）。
- 复现：创建待支付订单 `HP2026122500000028`（9900）→ 用户取消 → 以同一 `transaction_id` 连续 3 次调用 `POST /mp/payments/wechat/notify`（v3 合法签名/加密、金额一致）。3 次均返回 200 `result=anomaly_refund`；库内产生 3 条 `refund`：`RF20261225000002:9900:success`、`RF20261225000003:9900:pending`、`RF20261225000004:9900:pending`；3 条 `order_anomaly` `cancelled_order_paid`（1 条 `resolved` + 2 条 `manual_refund`）；3 条 `payment_anomaly_refund` 订单日志；`shop-api.log` 出现 2 次 `new row for relation "orders" violates check constraint "ck_orders_refunded"`。
- 期望：按 ORD-PAY-03 / ORD-BR-PAY-03 / §6.3，同一 `transaction_id` 重放应命中幂等键 `pay:{transaction_id}`（或异常退款独立幂等键），只生成 1 条退款/异常记录、只调用 1 次退款通道，后续重放返回首次结果。
- 实际：第 2/3 次回调重新进入 `ORDER_STATUS_CANCELLED` 分支 → 新建退款单与异常 → `process_refund` 再次调用支付网关退款（`MockWechatPayGateway::refund`）→ DB 更新 `orders.refunded_amount` 触发 `ck_orders_refunded` 失败回滚 → 退款记录停留 `pending`、异常停留 `manual_refund`（接口仍返回 200，调用方误以为成功）。
- 影响与建议：微信支付回调在超时/未收到 200 时会重试，真实通道下可能重复发起退款/超额退款并遗留待处理退款与人工异常，属资金安全高风险；建议在 cancelled 分支先落支付/异常幂等记录（或为异常退款按 `transaction_id` 建唯一约束并在重放时直接返回原结果），并补充「已取消订单重复回调」自动化测试。证据：`probe_backend.mjs` C7、`backend_report.json`、`logs/backend_probe.console`、`logs/shop-api.log`、DB 查询（订单 23 退款 3 条/异常 3 条）。
- 修复与复验（`main = f052747`）：cancelled 分支事务内先写 `cancelled_order_paid` 异常并由 `uk_order_anomaly_cancelled_paid_txn` 部分唯一索引兜底，入口先查该异常幂等记录，同单同交易号同额重放直接返回首次 `anomaly_refund`；跨单或金额不一致 409 `PAYMENT_TRANSACTION_CONFLICT` 并记 `duplicate_txn_conflict`；迁移 `20261225170000` 去重历史重复异常并建索引。独立定向复验 5/5 通过，详见 03.7。

**观察项（不阻断，摘要见上表）**：O-03-01 备注覆盖写口径；O-03-02 已支付取消终态；O-03-03 E-20 错误码优先级；O-03-04 异常退款不调 10/04；O-03-05 退款失败注入不可黑盒测；O-03-06 告警仅日志；O-03-07 确认页预估金额不含优惠；O-03-08 02 已知延后项不纳入。

## 03.6 未测项、范围外与证据路径

- **未测（不得记为已联调）**：
  - 真实微信支付商户平台（JSAPI 预支付、平台证书验签、真实退款通道、商户密钥与回调公网可达）：**未测**；本次全部使用 `WECHAT_PAY_ADAPTER=mock`（内置公开测试密钥，按 v3 协议签名/验签/AES-GCM 解密），不视为真实微信支付联调。
  - 微信开发者工具 / 扫码 / 真机小程序：**未测**；本次为 375 浏览器 WXML/WXSS/TS 预览（`wxShim` 模拟 `wx.requestPayment` 与本地预览回调桥），非真实微信运行环境。
  - 真实 10 营销服务：**未测**；本次 `MARKETING_ADAPTER=http` 指向自写无状态本地 10 模拟桩（会员折扣/券/积分规则为模拟返回），不视为 10 真实业务规则与 HTTP 联调；`MARKETING_ADAPTER=mock` 仅覆盖无券基础链路。
  - 真实 04 佣金服务与分销关系：**未测**；本次 `COMMISSION_ADAPTER=mock`，分销员由 SQL 夹具注入，04 回冲仅内存模拟不可外部观测。
  - 真实 OSS：**未测**（本地 PostObject 兼容替身仅用于 e2e 02/05 前置，不涉及 03 上传）；真实物流轨迹、发票、导出、自动退款重试、跨订单合并售后为范围外。
  - 退款通道失败转人工（Q-07）：运行二进制无黑盒注入入口，未做接口级实测（见 O-03-05）。
  - 5 分钟定时周期：通过重启触发启动即执行的扫描验证逻辑与幂等，未等待完整 5 分钟周期；失败重试 3 次/告警送达未做故障注入实测。
  - 压测、长稳、Redis 缓存/限流、生产部署/发布：按要求未做。
- **按要求未做**：未改产品代码、迁移、`docs/product/` 冻结文档；未触碰 1224 / 1221 仓库；未做发布/部署/压测/真实 OSS/真实微信支付；仅原位更新本文件（新增 03 小节）。
- **证据目录**：`/home/trae/qa03-evidence/`
  - 环境与复现：`reset_env.sh`、`start_services.sh`、`restart_api.sh`、`seed_admin.py`、`seed_assets03.mjs`、`marketing_stub.mjs`、`notify.mjs`、`oss_stub.mjs`、`logs/00-reset.log`、`00-start.log`、`01-migrate.log`、`02-migrate-up.txt`、`03-module-reversible.txt`、`04-seed-admin.log`、`05-db-schema.txt`、`06-seed-demo.log`、`07-seed-assets.log`/`.json`、`shop-api.log`、`marketing-stub.log`、`oss-stub.log`、`vite-admin.log`、`vite-mp.log`
  - 后端独立探针（首轮）：`probe_backend.mjs`、`logs/backend_probe.console`、`logs/backend_probe.stdout`、`backend_report.json`（45 项：44 通过 / 1 失败 D-03-01）
  - D-03-01 定向复验（f052747）：`probe_d0301.mjs`、`logs/d0301_probe.console`、`logs/d0301_probe.stdout`、`d0301_report.json`（5/5 通过）、`logs/08-migration-170000.txt`（170000 up/down/up 与全新库迁移）
  - 集成/单元测试独立复跑：`logs/cargo-test.log`（`cargo test --workspace` 287/287 通过，独立库 `hope_qa03_test`）
  - 前端 e2e 复跑：`logs/e2e-verify.log`、`e2e-artifacts/e2e-results.json`、`e2e-artifacts/screenshots/`（45 张，另工作区 `artifacts/`）
  - 独立 UI 探针：`probe_ui.mjs`、`logs/ui_probe.console`、`logs/ui_probe.stdout`、`ui_report.json`（12/12 通过 + 字号/emoji/横向溢出/pageerror 审计）、`screens/`（9 张：后台列表/详情/发货/售后 + 小程序支付结果/订单列表/详情/售后进度/地址簿 375）
- **阻断项清单**：无。D-03-01（高危）已由 `main = f052747` 修复并经 03.7 定向复验通过关闭；03 模块独立验收结论更新为通过（未测项与边界同 03.6，真实微信支付/开发者工具真机/真实 10 与 04 仍未联调）。

## 03.7 D-03-01 定向复验（2026-12-25，main `f052747`）

- **范围**：仅按首轮 C7 复现路径定向复验 D-03-01，不重跑全量 e2e / UI / 45 项后端探针；首轮结果与证据保留于 03.1–03.6。测试树为 `f052747`（本地合并提交 `0450879`，仅额外保留本文件 03 小节，无产品代码冲突）；重新 `cargo build --bin shop-api --bin migrate`，在含修复前历史重复数据的库上执行 `migrate` 后启动新 `shop-api` 实测。
- **定向探针：5/5 通过**（`probe_d0301.mjs`、`d0301_report.json`、`logs/d0301_probe.console`）：
  1. **取消后同交易号回调 3 次**：订单 `HP2026122500000086`（2 件 19800）用户取消后，同 `transaction_id` 连续 3 次回调均返回 200 `result=anomaly_refund`、`anomaly=cancelled_order_paid`，第 2/3 次响应与首次完全一致；库内仅 1 条退款（`RF20261225000011`，19800，`success`，`refund:{refund_no}`）、1 条 `cancelled_order_paid` 异常（`resolved`，交易号保留）、订单日志 `payment_anomaly_refund` 与 `refund_success` 各 1 条；`refund_no_seq` 仅前进 1；库存 on_hand/locked 不变、未调 10 paid/refund；运行日志无 `ck_orders_refunded`/DB 错误。
  2. **并发重放**：新取消订单同交易号 6 并发回调，全部 200 `anomaly_refund`；1 条退款（success）/1 条异常/日志各 1 条、RF 序列仅 +1、订单 `refunded_amount=pay_amount`、无 DB 错误。
  3. **跨单同交易号 409**：取消订单 A 首次回调 200 `anomaly_refund` 后，同交易号用于取消订单 B → 409 `PAYMENT_TRANSACTION_CONFLICT`，B 无退款、写 1 条 `duplicate_txn_conflict` 异常且不写 `cancelled_order_paid`；同单同交易号金额不一致 → 409 并记 `duplicate_txn_conflict`，A 退款/异常仍各 1 条，正常重放仍幂等。
  4. **部分唯一索引与历史数据**：`pg_indexes` 确认 `uk_order_anomaly_cancelled_paid_txn` 为 `UNIQUE (transaction_id) WHERE type='cancelled_order_paid' AND transaction_id IS NOT NULL`；直接 SQL 重复插入同类型同交易号被该索引拒绝；其他 type 同交易号允许、`transaction_id IS NULL` 多条允许。历史订单 `HP2026122500000028` 的 3 条 `cancelled_order_paid` 保留全部 3 条审计记录：最早一条（id 7）保留交易号，其余（id 8/9）`transaction_id` 置空且 `detail.transaction_id` 保留原号；`_sqlx_migrations` 已记录 `20261225170000:true`。
  5. **回归**：正常已支付订单同交易号 3 次回调仍为首次 `success` + 后两次 `idempotent_success`，支付记录 1、扣减流水 1、10 paid 调用 3 次仅首次生效；已支付后后台取消订单重放同交易号 2 次均 `idempotent_success`，退款仍 1 条、无新增异常/副作用、10 refund 仅取消时 1 次。
- **迁移可逆**（`logs/08-migration-170000.txt`）：含历史重复异常的库上 `migrate` 应用 `20261225170000` → 最早记录留号、其余置空、detail 保留原号、5 条审计记录不删、索引创建；down → 索引删除、数据保留；up → 索引重建且无重复可更新；全新库 `hope_qa03_d0301_fresh` 迁移 8 条成功并创建索引。
- **备注**：历史库中修复前已产生的重复退款单（`RF20261225000003/00004` `pending`）按迁移口径未自动清理（见 O-03-09），不属本次代码修复缺陷，需运维对账处理。**结论：D-03-01 关闭，03 订单模块独立验收通过（无阻断项）。**

# 04 分销员模块独立验收（2026-12-25）

## 04.0 结论（先写）

- **04 分销员模块（后端 + 前端）独立验收结论：通过（无阻断项）**。首轮验收对象 `main = ced2771`（后端 `11416a5`，前端 `ced2771`）发现 2 项高危阻断缺陷（D-04-01、D-04-02）与 1 项中危缺陷（D-04-03）；开发于 `main = 6c21b47`（代码 `59c7150`）修复后，本轮按原复现路径**定向复验 7/7 通过**（详见 04.8），**D-04-01、D-04-02、D-04-03 均已关闭**，`center` 口径已按验收意见修正（已绑定未开通返回 `parent`）。首轮与复验均按本机独立隔离环境实测（全新库、迁移、种子超管、mock 支付回调、自写无状态 10 营销桩、`DISTRIBUTION_WECHAT_ADAPTER=mock`、admin-web 1440 + 小程序 375 预览），不采信开发自检结论；未改产品代码、迁移与冻结文档，仅原位更新本文件。
- 规格 `docs/product/product-04-requirements.md` v0.4 §8：**正常 17/17 通过；异常 20/20 通过**。首轮独立补充探针在 §8 之外发现 2 项高危资金/关系完整性缺陷（均已于 `main = 6c21b47` 修复关闭，见 04.8）：
  - **D-04-01（高，阻断，已修复关闭）**：反向循环绑定未被拦截——上级分销员绑定自己直接下级的推广链接返回 200 并写入 2 节点环（X→Y、Y→X），违反 D-DIS-06 / D-BR-LNK-03；首轮实测环内下级因此获得本应不存在的二级佣金（订单 `HP2026122500000001`：一级 990 给上级 X，二级 495 给其下级 Y，平台多付 5%），并使 X 后续新绑定因 `depth=3` 被拒（`DEPTH_EXCEEDED`）。
  - **D-04-02（高，阻断，已修复关闭）**：已用待抵扣抵扣后入账的佣金流水再次退款时回冲失败——`reversal_commission` 计算回冲增量未计入 `offset_amount`，且 `settled_commission` 超额扣减触发 `ck_distributor_amounts`，04 事务回滚；首轮实测订单 `HP2026122500000013`（佣金 990、已抵扣 490、实入 500）全额退款后：用户退款成功（9900），但流水仍 `settled / offset=490 / rev=0`、02 余额仍 500、`commission_reversal` 0 条、`order_anomaly(commission_reversal_failed)` 1 条 open（`shop-api.log` 报 `ck_distributor_amounts`）。佣金无法回冲，仅留人工异常。
  - **D-04-03（中，不阻断，已修复关闭）**：列表「完整手机号精确搜索」失效——分销员列表 `phone_hash` 条件与 `keyword` OR 条件 AND 叠加导致恒假；佣金流水/提现审核仅有 `phone_masked ILIKE`、无 `phone_hash` 分支；三个列表完整手机号搜索均 0 条，与前端占位符「支持完整手机号精确匹配 / 完整手机号另支持精确」不符（脱敏手机号搜索可用、响应与日志无完整手机号泄漏）。
- 首轮独立后端探针 **26/30 通过**（4 项失败对应 D-04-01×2、D-04-02、D-04-03）；补充实测 D-E-09 真实停用订单 0 佣金与 D-N-12 停用后详情可读通过；独立 UI 探针 **15/15 通过**（后台 1440 + 小程序 375，字号违规 0、emoji 0、横向溢出 0、pageerror 0）；独立复跑 `npm run test:e2e` **113/113 PASS**（既有 95 项无回退 + 04 新增 18 项，`fontViolations=0`，`consoleErrors=6` 均为刻意触发的 409/403/404 业务响应）；独立复跑 `cargo test --workspace` **353/353 通过**；`npm test` 15 文件 **94 项通过**。**定向复验（04.8）**：探针 **7/7 通过**；`cargo test -p shop-api --test distribution_tests` **61/61 通过**；distribution 单元测试 domain **5/5** + infra **2/2 通过**。
- **已知风险结论**（`GET /mp/distribution/center` 对已绑定未开通分销员返回 `parent=null`）：首轮实测属实且与需求 §2「分销员 = 已绑定成功…」及 §7 M2「上级信息」字面偏离（前端「你已归属上级」因此永不显示）；**`main = 6c21b47` 已按验收意见修正**：已绑定未开通用户 `is_distributor=false` 且仍返回 `parent`（ID/昵称/推广码/深度），小程序引导态实测展示「你已归属上级」，团队/佣金/提现仍 404 `NOT_A_DISTRIBUTOR`（TECH §14.5#13 声明，见 04.8）。「绑定≠开通」与需求 §2/§6.3 字面的口径偏差（O-04-01）仍建议产品确认并回写冻结文档（见 04.5），不阻断验收。
- 真实微信平台/开发者工具/真机、真实微信支付商户、真实打款、真实 OSS、真实 10 营销、02:00 真实定时等待、压测/长稳/发布均**未测**（见 04.7）。

## 04.1 独立环境与可复现性

| 项 | 实测 |
| --- | --- |
| 数据库 | 全新隔离库 `hope_qa04`（PostgreSQL 17.12，数据目录 `/tmp/qa04-pgdata`，端口 55436）；迁移账号 `qa04_migrator` 与应用账号 `qa04_app` 分离：应用账号仅 DML（`has_schema_privilege CREATE=false`，`CREATE TABLE` 被拒；`operation_log` / `withdraw_log` / `bind_log` 回收 UPDATE/DELETE/TRUNCATE，实测改 `operation_log` 被拒）；另建 `hope_qa04_migtest` 做 04 迁移回退、`hope_qa04_test` 供集成测试（353 项） |
| 迁移 | `./target/debug/migrate` 成功，`_sqlx_migrations` 9 条均 `success=true`（含 `20261225180000 create distribution module`）；主库 04 表 11 + 序列 2 + 触发器 5 + 函数 2；临时库 `20261225180000` down（表 0/序列 0/触发器 0/函数 0）→ up（11/2/5/2 恢复）（[02-migrate-up.txt](/home/trae/qa04dist-evidence/logs/02-migrate-up.txt)、[03-module-reversible.txt](/home/trae/qa04dist-evidence/logs/03-module-reversible.txt)） |
| 种子超管 | 按 [e2e/README.md](e2e/README.md) 脚本复现 `13800000001/AdminPass1`；`POST /admin/auth/login` 200 |
| 后端 | `cargo build --bin shop-api --bin migrate`（rustc 1.96.0，gcc-14）；`shop-api` 绑定 `127.0.0.1:8080`：`APP_ENV=development`、`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`MARKETING_ADAPTER=http` + `MARKETING_API_BASE=http://127.0.0.1:19020`（自写无状态 10 模拟桩）、`DISTRIBUTION_WECHAT_ADAPTER=mock`、`SERVICE_API_TOKEN=qa04-service-token`、`OSS_*` 指向本地 OSS 替身（19000，仅前置素材，非生产 OSS） |
| 前端 | `npm ci`；admin-web Vite `127.0.0.1:5173`、小程序预览 `127.0.0.1:5174`；Chrome headless `/opt/google/chrome/chrome`，后台 1440×960，小程序 `#preview-phone` 375×812（WXML/WXSS 浏览器预览，**非微信开发者工具/真机**） |
| 前置数据 | `node e2e/seed-demo.mjs` 写入 31 商品与分类；`seed_assets.mjs` 经真实 05 上传流程写入 8 张 800×800 PNG |
| T+7 结算方式 | 无 HTTP 触发入口且系统时钟不可快进：独立白盒探针 `settle-harness`（仅链接仓库 domain/infra 库，注入 `now` 调 `DistributionService::run_settlement(now)`；并可注入余额网关失败验证重试 3 次/告警）执行时间边界与重放；**未等待真实 02:00 定时**。夹具：`orders.completed_at`、`balance_account.balance_cents`（02 无消费接口）、提现专用 `distributor.settled_commission`，逐项列于 `backend_report.json` `fixtures` |

证据：`/home/trae/qa04dist-evidence/reset_env.sh`、`start_services.sh`、`run_probe_clean.sh`、`settle-harness/`、`probe_backend.mjs`、`probe_extra.mjs`、`probe_ui.mjs`、`logs/00-reset.log`、`01-migrate.log`、`02-migrate-up.txt`、`03-module-reversible.txt`、`04-seed-admin.log`、`06-seed-demo.log`、`07-seed-assets.log`、`shop-api.log`、`vite-admin.log`、`vite-mp.log`。

## 04.2 §8 验收断言逐条结果

独立后端探针：`/home/trae/qa04dist-evidence/probe_backend.mjs`，结果 `backend_report.json`、`logs/backend_probe.console`；补充探针 `probe_extra.mjs`、`logs/extra_probe.json`。

### 04.2.1 正常路径（17 条）

| ID | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| D-N-01 | 通过 | SETUP-ORDERS：买家 B3 实付 19800（2×9900），1000/500 → 一级 1980（distMid）、二级 990（distP）均 `pending`；S1 订单快照回写 `1000/1980/0/0`；P4 页面 9900 → ¥9.90/¥4.95 |
| D-N-02 | 通过 | SETTLE-BOUNDARY：12-26 02:00（注入）结算 7 笔，distMid 余额 +1980、distP +990，流水 `settled`，`settlement` 批次生成 |
| D-N-03 | 通过 | IDENTITY-KNOWN-RISK：分销员本人下单支付后 0 条流水，快照 `self_purchase=true, 0/0`；e2e `[04]` 自购 0 流水 |
| D-N-04 | 通过 | REFUND-N-04：R1 已入账 1980，退款 9900（50%）→ 回冲 990、02 余额 1980→990、流水 `reversed`、`commission_reversal=9900/990/990` |
| D-N-05 | 通过 | CFG-OWN：1000/500 保存 200（合计 15%），规则列表 `configured=true`，`rule_update` 操作日志含 before/after |
| D-N-06 | 通过 | BIND-D-N-06：新用户首次绑定 1 条关系 + 1 条 `bind_log`，depth=1；e2e 商品详情带 `dist` 首访绑定通过 |
| D-N-07 | 通过 | WITHDRAW-MAIN-FLOW：可提现 5000 申请 5000 → `pending`、冻结 5000、可提现 0，`submit` 日志 + C 端操作日志 |
| D-N-08 | 通过 | WITHDRAW-MAIN-FLOW：通过→打款完成，冻结 0、已提现 5000，`withdraw_log` `submit,approve,payout_success` 与操作日志齐全 |
| D-N-09 | 通过 | WITHDRAW-MAIN-FLOW：拒绝原因必填（空白 400）→ 拒绝解冻恢复 5000，重复拒绝幂等仅 1 条日志 |
| D-N-10 | 通过 | SNAPSHOT-IDEMPOTENCY：未配置商品真实订单支付后 0/0、无流水、仍落 0/0 快照，订单快照 0/0 |
| D-N-11 | 通过（等价夹具） | CFG-BATCH：分类 3（5 商品）与一级分类 1（19 商品，含子分类）批量 800/400 均覆盖全部商品且各仅 1 条批量日志；未确认 400 `CONFIRM_REQUIRED`（隔离库无 42 商品固定分类，按实际分类商品数验证同口径） |
| D-N-12 | 通过 | probe_extra：停用后后台详情 200（`status=disabled`，流水/提现/绑定日志可读）；`/mp/distribution/center` 返回 `status=disabled`；e2e 停用横幅与历史可读 |
| D-N-13 | 通过 | SETTLE-BOUNDARY：停用前待结算 990 在 12-26 任务仍入账 distDis 余额 990 |
| D-N-14 | 通过 | SETUP-ORDERS + SETTLE-BOUNDARY：解绑 distMid 与 distP 后旧单 L2 990 仍入账 distP、L1 1980 入账 distMid；新订单仅一级 990（快照 `990/0`） |
| D-N-15 | 通过 | OFFSET-E-10-D-N-15：待抵扣 490 + 新佣金 990 → 抵扣 490、实入 500、旧流水 `reversed`（待抵扣 0）、新流水 `settled offset_amount=490`、`commission_offset=490`、结算批次 500 |
| D-N-16 | 通过 | SETTLE-BOUNDARY + SETTLE-REPLAY：`next0200(12-25 23:59)=12-26 02:00`；12-25 23:59 结算 0；12-26 02:00 结算 7 笔；同日 02:05 重放 0 笔，余额与结算批次不变 |
| D-N-17 | 通过 | WITHDRAW-N-17：打款失败退回 `approved` 记原因、重复失败幂等仅 1 日志、重打成功 `completed` 且只扣一次冻结、`fail_reason` 清空 |

### 04.2.2 异常与边界（20 条）

| ID | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| D-E-01 | 通过 | CFG-E-01：6000/5000 → 409 `RATE_SUM_EXCEEDS`，原值 1000/500 不变 |
| D-E-02 | 通过 | IDENTITY-KNOWN-RISK：买家为分销员时两级均无流水（本人与上级），快照 `true/0/0` |
| D-E-03 | 通过 | BIND-D-N-06：已绑定 A 打开 B 链接 → 200 `already_bound_to_other`，关系仍 A，无新日志 |
| D-E-04 | 通过 | BIND-D-N-06：同链接 3 次 → `already_bound`，关系 1 条、`bind_log` 1 条 |
| D-E-05 | 通过 | WITHDRAW-MAIN-FLOW：有待审再申请 → 409 `WITHDRAW_PENDING`，不创建 |
| D-E-06 | 通过 | WITHDRAW-E-06：并发两笔 5000 → 一 200 一 409 `WITHDRAW_PENDING`，仅 1 单冻结 5000 |
| D-E-07 | 通过 | WITHDRAW-MAIN-FLOW：申请 6000 > 可提现 5000 → 409 `WITHDRAW_EXCEEDS` 不创建 |
| D-E-08 | 通过 | WITHDRAW-MAIN-FLOW：50/99/0/-100 → 400 `WITHDRAW_BELOW_MIN` |
| D-E-09 | 通过 | SNAPSHOT（停用受益人 0/0 无流水）+ probe_extra 真实路径：停用后买家下单支付成功，佣金流水 0、订单快照 `0/0` |
| D-E-10 | 通过 | OFFSET-E-10：已入账 990、余额夹具 500，全额退款 → 扣 500（02 流水 `-500→0`）、待抵扣 490、全库无负余额 |
| D-E-11 | 通过 | PERM-MATRIX：只读账号保存比例 403 `FORBIDDEN`，规则不变，`operation_log result=0 error_code=FORBIDDEN` |
| D-E-12 | 通过 | PAY-CALLBACK-E-12：同 `transaction_id` 回调 3 次 → 支付记录 1、佣金流水 1（990）、订单快照 `990/0` |
| D-E-13 | 通过 | REFUND-E-13：退款事件顺序 3 次 + 并发 3 次 → 1 条 `commission_reversal`，流水只回冲一次 |
| D-E-14 | 通过 | BIND-E-14：X→Y→Z 后 Z 绑 X → 409 `CYCLE_BINDING`，关系不变 |
| D-E-15 | 通过 | BIND-D-N-06：自绑 → 409 `SELF_BIND`，不建关系 |
| D-E-16 | 通过 | WITHDRAW-N-17：5 并发重复打款 + 顺序重放 → 均 200 `completed`，`payout_success` 日志 1、余额只扣一次 |
| D-E-17 | 通过 | REFUND-E-17 真实两次部分退款 990→1980 `reversed`；REFUND-E-13 内部 5000/5000/9999 累计 L1 499→999→1999、L2 249→499→999 向下取整且差额补足，同键异负载 409 `IDEMPOTENCY_CONFLICT` |
| D-E-18 | 通过 | PERM-MATRIX：无 `distribution:withdraw` 审核/拒绝/打款均 403，提现状态不变，落 FORBIDDEN 失败日志 |
| D-E-19 | 通过 | CFG-E-01：商品 A 9000/2000 被拒 409，A 原值及其他商品（1000/500）不受影响 |
| D-E-20 | 通过 | WITHDRAW-N-17：连续 3 次相同失败 → 状态始终 `approved`、`fail_reason` 1 条、`payout_fail` 日志 1 条、无自动重试/无打款日志 |

## 04.3 必测要点核对（任务清单）

| 要点 | 结果 | 证据 |
| --- | --- | --- |
| 佣金规则、商品级合计 ≤100%、批量、日志、快照不回算 | 通过 | CFG-BATCH/CFG-OWN/CFG-E-01/SNAPSHOT：409 保留原值、10000/0 合法、10001/负数 400、批量 1 条日志、改比例 1000/500→300/200 不影响旧流水 |
| 关系绑定、单上级、永久、不换绑、自绑、循环、层级 ≤2 | **部分失败（D-04-01）** | 首次/重复/不换绑/自绑/三节点循环/超两级均通过；**上级反向绑定直接下级形成 2 环未被拦截且下级获二级佣金（D-04-01）** |
| 佣金快照与回冲、T+7 日期边界、同日重放、停用/解绑后旧单结算 | **部分失败（D-04-02）** | 常规快照/部分退款/入账前退款/待抵扣/T+7 边界与重放/停用与解绑旧单结算通过；**已抵扣流水再次全额退款回冲失败仅落异常（D-04-02）** |
| 提现申请/审核/拒绝/打款/失败/重打幂等、并发提现、最低与超额 | 通过 | WITHDRAW-MAIN-FLOW/WITHDRAW-N-17/WITHDRAW-E-06/WITHDRAW-REAL-SETTLED：冻结/解冻/扣减、并发 409、5 并发打款幂等、失败 3 次幂等、真实 T+7 入账 3960 可提 |
| 退款事件重放（含部分退款差额补足）、入账前退款、待抵扣后续抵扣 | **部分失败（D-04-02）** | REFUND-N-04/E-17/E-13/OFFSET：重放、向下取整差额补足、入账前作废与净额入账、待抵扣抵扣通过；**抵扣后流水再退款失败（D-04-02）** |
| 自购不计佣、绑定≠开通（显式生成链接开通）与需求一致性 | 通过（口径待确认） | IDENTITY-KNOWN-RISK：绑定不建 distributor；开通前订单给上级 990；显式 share 才开通；自购 0 流水；与 §2/§6.3 字面冲突见 04.5 |
| 权限矩阵 09 §5.4、三套令牌隔离、对象级越权、409 冲突、手机号脱敏 | **部分失败（D-04-03）** | PERM-MATRIX/TOKEN-ISOLATION/OBJECT-LEVEL：四码逐接口 200/403、403 落失败日志、后台/C 端/内部令牌隔离、C 端仅本人、脱敏与日志无完整手机号通过；**完整手机号精确搜索三列表均 0 命中（D-04-03）** |
| 前端后台 5 入口与关键弹层、小程序 M1–M6、权限禁用与 403、空/加载/失败重试 | 通过 | 独立 UI 探针 15/15 + e2e 113/113；截图 16 张（后台 7 + 小程序 9）；字号/emoji/横向溢出/pageerror 0 |
| 已知风险 `center` 对已绑定未开通返回 `parent=null` | 属实，偏离 §7 | IDENTITY-REQUIREMENT-SECTION7 + UI 探针 `MP-CENTER-ONBOARDING-KNOWN-RISK`；结论见 04.5 |
| 独立复跑 `npm run test:e2e` 与 `cargo test --workspace` | 通过 | e2e **113/113 PASS**；cargo test **353/353 通过**；`npm test` **94/94 通过** |

## 04.4 前端验收（独立复跑 + 独立 UI 探针）

- **`npm run test:e2e` 独立复核：113/113 PASS**（`ALL E2E PASSED: 113 checks`；既有 95 项无回退 + 04 新增 18 项；`fontViolations=0`；`consoleErrors=6` 均为用例刻意触发的 409/403/404 业务响应）。环境：`E2E_SERVICE_TOKEN=qa04-service-token`、`E2E_DATABASE_URL` 指向隔离库应用账号、`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`DISTRIBUTION_WECHAT_ADAPTER=mock`、`MARKETING_ADAPTER=http` 指向自写 10 桩。结果：`logs/e2e-verify.log`、`e2e-artifacts/e2e-results.json`、`e2e-artifacts/screenshots/`（51 张）。
- **独立 UI 探针：15/15 PASS**（`probe_ui.mjs`、`ui_report.json`、`logs/ui_probe.console`、`screens/` 16 张）：
  - 后台 1440（8 项）：真实登录页超管登录 + 侧栏 5 个分销入口逐一点击进入；P1 佣金配置延迟响应骨架、空态清除筛选、首屏 503 重试、刷新失败保留 20 行并重试、编辑弹层本地范围校验禁用提交 + 真实 409 `RATE_SUM_EXCEEDS` 保留原值、批量弹层未勾选二次确认拦截与确认成功；P2 分销员加载/空态/首屏失败/刷新失败保留、启停弹层取消不改状态与确认落库；P3 详情上级/流水/提现/结算空态/绑定日志切换、解绑原因必填与成功禁用、不存在 ID 失败态与重试；P4 流水两级展示与层级筛选（¥4.95）、空态、首屏失败、刷新失败保留、结算批次页；P5 提现详情/打款失败原因/失败模式/取消、拒绝空原因拦截与取消、审核弹层、空态与首屏失败重试；异常说明页 9 类与本地预检；只读账号 5 类写按钮全部禁用且 title 提示缺失权限码、无 `distribution:read` 账号 5 个入口均进入 403 页显示缺失权限码；字号/emoji/横向溢出/console 错误审计通过。
  - 小程序 375 预览（7 项）：已绑定未开通引导态（无「你已归属上级」，对应 `parent=null`）、延迟响应骨架、分享页未点击不开通→点击生成 mock 带 `dist` 链接→复制→分享卡片 mock 预览与未联调说明；分销中心金额与后端一致、最近佣金、停用横幅保留历史、新分销员空态、失败重试；团队上级/直属/二级分栏、空下级、非分销员态、失败重试；佣金明细状态筛选、空态清除筛选、非分销员态、25 条分页失败保留 20 条重试补到 25、首屏失败重试；提现申请非分销员态/最低-超额-格式校验/提交成功跳转横幅/在审 409 展示，记录页空态、失败与拒绝原因、筛选、失败重试；分享页生成失败行内重试与商品列表失败整页重试；375×812 画布、字号违规 0、emoji 0、横向溢出 0、pageerror 0。
- 模拟与真机区分：小程序为 375 浏览器 WXML/WXSS/TS 预览（`wxShim`），分享参数来自后端 `DISTRIBUTION_WECHAT_ADAPTER=mock`，**非微信开发者工具/真机/真实转发**。

## 04.5 已知风险与需求一致性结论

1. **自购不计佣与「绑定不等于开通分销员」**：实测 `POST /mp/distribution/bind` 仅建 `distributor_relation` + `bind_log`，不建 `distributor`；普通买家（绑定未开通）下单仍正常给上级一级佣金（实测 990）；用户首次调用 `GET /mp/distribution/share` 才创建 `active` 分销员并分配 `dist_code`；开通后本人下单 `self_purchase=true` → 两级 0 且无流水。与需求一致性：需求 §2 定义「分销员 = 已绑定成功、可推广并获得佣金的小程序用户」、§6.3「首次绑定 → 启用」字面上是「绑定即分销员」；但若按字面实现，所有经链接绑定的买家都会成为分销员，其任何购买命中 D-BR-CMS-03 自购，上级永远无法获得 D-N-01/N-02 佣金，与 §8 直接矛盾。因此当前「绑定≠开通、显式生成链接才开通、自购按是否存在 distributor 记录判定」是自洽取舍，满足 D-N-01/02/03/06 与 E-02/14/15；TECH §14.5#1 已声明待负责人确认。**建议产品确认该口径并回写冻结文档 §2/§6.3，避免文档与实现长期偏离。**
2. **`GET /mp/distribution/center` 对已绑定但未开通分销员返回 `parent=null`（已知风险）**：实测 `is_distributor=false`、`parent=null`、`dist_code=null`、金额与团队全 0；`/mp/distribution/team`、`/commissions`、`/withdrawals` 均 404 `NOT_A_DISTRIBUTOR`；前端 `center.ts` 的 `parentName` 取自 `res.parent`，故 `center.wxml`「你已归属上级」提示永不显示（UI 证据 `screens/mp04-01-onboarding.png`）。**结论：属实，与需求 §7 M1/M2（D-MINI-02 上级信息）及 §2 字面偏离**——按 §2 已绑定用户应能看到上级，而当前实现看不到。该偏离是「绑定≠开通」取舍的直接副作用，TECH §14.5#1 已声明待确认。建议二选一：a) 保留「绑定≠开通」，但 `center` 对已绑定用户仍返回 `parent`（不依赖 `is_distributor`），并允许只读查看上级/团队；b) 改为绑定即开通，则须同步调整自购判定（否则 D-N-01/02 失败）。**不单独作为本轮阻断项，但需产品明确并更新冻结文档与测试。**
3. **其他口径**：`approved`（待打款）不阻塞新 `pending` 申请（实测冻结占用可提现、新增 pending 返回 200；DB 唯一索引仅 `status='pending'`，TECH §14.3 已声明；需求 D-WD-02「同一时间仅一笔在审」如包含待打款需澄清）；D-N-11 隔离库无 42 商品固定分类，按实际分类 5/19 商品验证同口径。

## 04.6 缺陷与观察项

| 编号 | 级别 | 是否阻断 | 摘要 |
| --- | --- | --- | --- |
| D-04-01 | 高 | 否（已关闭 04.8） | 反向循环绑定未拦截：上级绑直接下级链接形成 2 节点环，下级获得本应不存在的二级佣金（平台多付 5%）并阻断后续新绑定；`6c21b47` 已修复（400 `CYCLE_BINDING`）并经 04.8 定向复验通过 |
| D-04-02 | 高 | 否（已关闭 04.8） | 已抵扣流水再次退款回冲失败：`offset_amount` 未计入已回冲基数 + `settled_commission` 超额扣减触发 `ck_distributor_amounts`，退款成功但佣金不回冲、仅落 `order_anomaly`；`6c21b47` 已修复并经 04.8 定向复验通过 |
| D-04-03 | 中 | 否（已关闭 04.8） | 完整手机号精确搜索失效：分销员列表 `phone_hash` 条件恒假；佣金流水/提现审核无 `phone_hash` 分支；与前端占位符不符；`6c21b47` 已修复并经 04.8 定向复验通过 |
| O-04-01 | 观察 | 否 | 绑定≠开通与需求 §2/§6.3 字面偏离（TECH §14.5#1 已声明待负责人确认；仍建议产品确认并回写冻结文档） |
| O-04-02 | 观察 | 否（已修正 04.8） | `center` 对已绑定未开通曾返回 `parent=null`、`team` 404；`6c21b47` 已修正为返回 `parent`（TECH §14.5#13 声明，见 04.8） |
| O-04-03 | 观察 | 否 | `approved` 待打款不阻塞新 `pending` 申请（TECH 声明；需求「在审」口径待澄清） |
| O-04-04 | 观察 | 否 | T+7 仅真实 02:00 定时触发，无 HTTP 触发/手工重跑入口；本次以独立白盒 harness 注入 `now` 验证 |
| O-04-05 | 观察 | 否 | 已完成提现重复打款直接返回原单且不校验 `payout_ref` 是否一致；不同失败原因会覆盖 `fail_reason` 并新增日志（同原因幂等） |
| O-04-06 | 观察 | 否 | 退款事件早于佣金快照（乱序）时 `commission_reversal` 落库但无流水可冲，后续快照不回减；正常 03 流程不会乱序 |

**D-04-01（高危，阻断）反向循环绑定未被拦截并导致下级获得二级佣金**
- 位置：[service.rs](crates/infra/src/distribution/service.rs#L1048-L1074)（循环检测仅沿当前用户向上追溯祖先，未检查目标是否为当前用户的下级）、[service.rs](crates/infra/src/distribution/service.rs#L1106-L1119)（depth 仅取目标深度）。
- 复现：X、Y 均通过 `GET /mp/distribution/share` 开通；`Y POST /mp/distribution/bind {dist:X}` 200（Y.parent=X depth1）；买家 Q 绑定 X；随后 `X POST /mp/distribution/bind {dist:Y}` 返回 **200 `bound=true`**，写入 `distributor_relation(X.user, parent=Y.id, depth=2)`，形成 X→Y→X 环；Q 下单支付 9900 → 流水 `HP2026122500000001`：一级 990 给 X、**二级 495 给 Y**（`logs/defect-evidence.txt`）。
- 期望：按 D-DIS-06 / D-BR-LNK-03「禁止自绑与循环」返回 409 `CYCLE_BINDING`，关系不变。
- 实际：200 建环；Y（X 的下级）作为 X 的「上级」获得 Q 订单二级佣金 495，平台多付 5%；同时 X 的关系 depth=2，后续新用户绑定 X 的链接被 `DEPTH_EXCEEDED` 拒绝，关系树与归属损坏。
- 影响与建议：P0 关系完整性规则被绕过，可被用于让下级赚取上级推广订单的二级佣金（资金成本与层级语义错误）。建议循环检测同时校验目标是否位于当前用户的下级子树（或等价地：目标向上追溯链是否包含当前用户），并补充反向绑定/环测试与回归。证据：`probe_backend.mjs` `BIND-REVERSE-CYCLE-EXPLORATORY`/`BIND-REVERSE-CYCLE-IMPACT`、`backend_report.json`、`logs/defect-evidence.txt`。

**D-04-02（高危，阻断）已抵扣佣金流水再次退款回冲失败，退款成功但佣金不回冲**
- 位置：[commission.rs](crates/infra/src/distribution/commission.rs#L362-L366)（`already = reversed_amount + pending_offset` 未包含 `offset_amount`）、[commission.rs](crates/infra/src/distribution/commission.rs#L440-L449)（`settled_commission = settled_commission - incremental` 按全额增量扣减，未扣除已通过抵扣收回部分）。
- 复现（D-N-15 正常链路后继续）：待抵扣 490 的旧流水 + 新佣金 990 入账时先抵扣 490、实入 500（流水 `settled, offset_amount=490`，余额 500，`settled_commission=500`）；随后对该订单 `HP2026122500000013` 全额退款 9900。结果：退款接口 200、订单 `refunded 9900/9900`，但 04 报 `new row for relation "distributor" violates check constraint "ck_distributor_amounts"`（`logs/shop-api.log`），事务回滚：流水仍 `settled/offset=490/rev=0`、02 余额仍 500、`commission_reversal` 0 条、`order_anomaly(commission_reversal_failed, open)` 1 条（`logs/defect-evidence.txt`）。
- 期望：全额退款应回冲该笔佣金 990（其中 490 已通过抵扣收回，仅需从余额扣回 500），流水 `reversed`、余额 500→0、已入账/累计归 0、无异常；部分退款同理不应重复扣减已抵扣部分（当前实现会把 `offset_amount` 再次计入应扣金额，存在超额扣款/失败风险）。
- 影响与建议：退款后佣金无法回冲、账实不符且无自动补偿（仅人工异常），且 `ck_distributor_amounts` 使整个回冲事务失败；属资金对账高风险。建议将 `offset_amount` 计入已收回基数（剩余应冲 = `amount - offset_amount - reversed_amount - pending_offset`），`settled_commission` 仅扣减实际入账部分被冲回金额，并补充「抵扣入账后部分/全额退款」测试。证据：`probe_backend.mjs` `REFUND-OFFSET-LEDGER`、`backend_report.json`、`logs/defect-evidence.txt`、`logs/shop-api.log`。

**D-04-03（中危，不阻断）列表完整手机号精确搜索失效**
- 位置：[service.rs](crates/infra/src/distribution/service.rs#L667-L673)（`($1 OR ... ) AND ($3 IS NULL OR u.phone_hash = $3)`，完整手机号时第一括号内无 `phone_hash` 分支故恒假）；[commission.rs](crates/infra/src/distribution/commission.rs#L702-L715) 与 [withdraw.rs](crates/infra/src/distribution/withdraw.rs#L273-L281)（仅 `phone_masked ILIKE`，无 `phone_hash`）；前端 [DistributionDistributorsView.vue](admin-web/src/views/DistributionDistributorsView.vue#L223)「支持完整手机号精确匹配」、[DistributionCommissionsView.vue](admin-web/src/views/DistributionCommissionsView.vue#L282)「完整手机号另支持精确」。
- 复现：管理端以完整 11 位手机号 `keyword` 查询三个列表 → 均 `total=0`；以脱敏手机号 `136****xxxx` 查询可命中（分销员/佣金/提现均通过）；响应与日志无完整手机号泄漏。
- 期望：按前端承诺与 D-DIS-01「手机号搜索」，完整手机号精确命中对应分销员/流水/提现。
- 影响与建议：列表手机号搜索功能部分失效（脱敏串可临时替代），不影响数据与权限；建议将 `u.phone_hash = $3` 并入 `keyword` 的 OR 条件，并为佣金流水/提现审核补充 `phone_hash` 精确分支及测试。证据：`probe_backend.mjs` `SEARCH-PHONE-EXACT`、`OBJECT-LEVEL-AND-MASKING`、`backend_report.json`。

**观察项（不阻断，摘要见上表）**：O-04-01 绑定≠开通口径待产品确认；O-04-02 center parent=null 偏离 §7；O-04-03 approved 不阻塞新 pending；O-04-04 T+7 无 HTTP 触发（白盒 harness 注入时间）；O-04-05 重复打款不校验凭证一致性；O-04-06 退款事件早于快照乱序不回溯。

## 04.7 未测项、范围外与证据路径

- **未测（不得记为已联调）**：
  - 真实微信平台（`jscode2session`、手机号解密、`onShareAppMessage` 分享卡片渲染、`dist` 经微信转发透传）、微信开发者工具/扫码/真机小程序：**未测**；本次为 `WECHAT_ADAPTER=mock`、`DISTRIBUTION_WECHAT_ADAPTER=mock` 与 375 浏览器 WXML/WXSS 预览，不视为真实微信联调。
  - 真实微信支付商户平台：**未测**；本次 `WECHAT_PAY_ADAPTER=mock` + 本地协议有效模拟回调。
  - 真实人工打款/银行转账/凭证回单：**未测**（04 仅记录打款单号与备注，不自动转账）。
  - 真实 10 营销服务：**未测**；本次 `MARKETING_ADAPTER=http` 指向自写无状态本地模拟桩。
  - 真实 OSS、真实 02 余额消费场景：**未测**；余额不足场景用 `balance_account.balance_cents` 夹具模拟（02 无消费接口）。
  - 真实 02:00 定时等待与跨进程并发调度：**未测**；以 `settle-harness` 注入 `now` 调用 `run_settlement(now)` 验证日期边界/重放/重试 3 次/告警（告警为捕获桩，未接外部告警通道）。
  - 压测、长稳、Redis 缓存/限流、生产部署/发布：按要求未做。
- **按要求未做**：未改产品代码、迁移、`docs/product/` 冻结文档；未触碰 1224/1221 仓库；未发布；仅原位更新本文件（新增 04 小节）。
- **证据目录**：`/home/trae/qa04dist-evidence/`
  - 环境与复现：`reset_env.sh`、`start_services.sh`、`run_probe_clean.sh`、`settle-harness/`（`Cargo.toml`、`src/main.rs`）、`seed_admin.py`、`seed_assets.mjs`、`marketing_stub.mjs`、`oss_stub.mjs`、`logs/00-reset.log`、`01-migrate.log`、`02-migrate-up.txt`、`03-module-reversible.txt`、`04-seed-admin.log`、`06-seed-demo.log`、`07-seed-assets.log`/`.json`、`shop-api.log`、`marketing-stub.log`、`oss-stub.log`、`vite-admin.log`、`vite-mp.log`
  - 后端独立探针：`probe_backend.mjs`、`logs/backend_probe.console`、`backend_report.json`（30 项：26 通过 / 4 失败：D-04-01×2、D-04-02、D-04-03）；补充 `probe_extra.mjs`、`logs/extra_probe.json`（D-E-09/D-N-12 通过）；缺陷 DB/日志证据 `logs/defect-evidence.txt`
  - 集成/单元测试独立复跑：`logs/cargo-test.log`（`cargo test --workspace` 353/353 通过，隔离库 `hope_qa04_test`）；`logs/npm-test.log`（vitest 15 文件 94 项通过）
  - 前端 e2e 复跑：`logs/e2e-verify.log`、`e2e-artifacts/e2e-results.json`（113/113）、`e2e-artifacts/screenshots/`（51 张）
  - 独立 UI 探针：`probe_ui.mjs`、`logs/ui_probe.console`、`ui_report.json`（15/15 通过 + 字号/emoji/横向溢出/pageerror 审计）、`screens/`（16 张：后台规则/分销员/详情/流水/提现/异常说明/403 + 小程序引导/分享卡片/中心/停用中心/团队/明细/提现记录/在审 409/分享）
- **阻断项清单**：**无**。D-04-01（高）、D-04-02（高）、D-04-03（中）已由 `main = 6c21b47`（代码 `59c7150`）修复并经 04.8 定向复验通过关闭；`center` 已绑定未开通返回 `parent` 已修正；O-04-01（绑定≠开通口径）与 O-04-03..06 为观察项不阻断。**结论：04 分销员模块独立验收通过（无阻断项；未测项与边界见上）。**

## 04.8 D-04-01/02/03 与 center 口径定向复验（2026-12-25，main `6c21b47` / 代码 `59c7150`）

- **范围**：仅按首轮原复现路径定向复验 D-04-01、D-04-02、D-04-03 与 `center` 口径 4 项修复及相关回归，不重跑全量 e2e / UI 探针 / 全量 `cargo test --workspace`；首轮全量结果与证据保留于 04.1–04.7（归档于 `logs/round1/`）。测试树 `main = 6c21b47`（代码修复 `59c7150`，含本文件首轮 04 结论）；重新 `cargo build --bin shop-api --bin migrate` 并重建 `settle-harness`；全新隔离库 `hope_qa04`（PostgreSQL 17.12，`/tmp/qa04-pgdata`，端口 55436，迁移账号/应用账号分离，9 条迁移成功）、种子超管、`seed-demo` 31 商品与 8 张素材、自写无状态 10 桩、`WECHAT_ADAPTER=mock`/`WECHAT_PAY_ADAPTER=mock`/`DISTRIBUTION_WECHAT_ADAPTER=mock`、admin-web 1440 与小程序 375 预览。
- **结论：定向复验 7/7 通过；D-04-01、D-04-02、D-04-03 关闭，`center` 口径符合复验要求；04 分销员模块独立验收结论更新为通过（无阻断项）**。探针：`/home/trae/qa04dist-evidence/probe_reverify.mjs`，结果 `reverify_report.json`、`logs/reverify_probe.console`。

| 复验项 | 结果 | 独立实测证据（main `6c21b47`） |
| --- | --- | --- |
| 1. D-04-01 自绑/绑直接下级/绑间接下级 400 且无环、无佣金副作用；正常绑定与层级上限不回归 | 通过 | `D-04-01-SELF-AND-CYCLE`：X→Y（depth1）→Z（depth2）链上，X 自绑 → **400 `SELF_BIND`**；X 绑直接下级 Y → **400 `CYCLE_BINDING`**；X 绑间接下级 Z → **400 `CYCLE_BINDING`**；DB 确认 X 无 `distributor_relation`、无 `bind_log`，Y.parent=X、Z.parent=Y 不变（`logs/r2-evidence.txt`）；买家 Q 绑 X 后下单支付 9900 → 仅一级流水 990 给 X（`HP2026122500000001`），无二级、订单快照 `990/0`；正常绑定 X depth1、Y depth2 成功，重复 `already_bound`、换链 `already_bound_to_other`、绑 Z depth3 → 409 `DEPTH_EXCEEDED`、停用上级 409 `DISTRIBUTOR_DISABLED`、不存在 404、非法 400 均无回归 |
| 2. D-04-02 已抵扣 490/实入 500 订单全额退款后归零、无 open 异常、重复退款幂等；部分退款差额补足 | 通过 | `D-04-02-SETUP-SETTLE`/`D-04-02-OFFSET-AND-FULL-REFUND`/`D-04-02-PARTIAL-TOPUP`：按原链路构造（A/A2 结算 990、Dp 入账前部分退款 990 净额入账 990）；02 内部接口占用 490（余额 990→500）后首单全额退款 → 待抵扣 490；新佣金 B/B2 结算各抵扣 490、实入 500；对 B 全额退款后：流水 `reversed`（`reversed_amount=500`、`pending_offset=0`、`offset_amount=490`）、02 余额 500→0、`distributor` 已入账/累计 500/990→0/0、`commission_reversal` 1 条 `9900/500/500`、`order_anomaly(commission_reversal_failed)=0`、本轮 `shop-api` 日志 ERROR/`ck_distributor_amounts`=0（`logs/r2-shop-api.log`）；同一退款事件顺序 3 次 + 并发 3 次重放均 200 且流水/余额/汇总/事件数不变，同键异负载 409 `IDEMPOTENCY_CONFLICT`；B2 两次部分退款 4950+4950 → `reversed_amount` 5→500（`offset=490`）、余额 495→0、汇总 495→0；待结算 C 三次部分退款 3333/3333/3234 → 累计回冲 333→666→990（差额补足）并转 `reversed` |
| 3. D-04-03 三列表完整 11 位手机号精确命中且不泄漏，10/12 位边界 0 条 | 通过 | `D-04-03-PHONE-SEARCH`：分销员列表、佣金流水、提现审核以完整 11 位手机号 `keyword` 查询均命中目标（`total=1`、目标 ID 匹配），响应文本不含完整号，分销员/提现 `phone_masked` 正确；10 位前缀与 12 位（手机号+1 位）边界三列表均 `total=0`；脱敏号 `138****xxxx` 与带前后空白完整号仍命中；另一手机号仅命中对应分销员（非目标隔离） |
| 4. `center` 已绑定未开通返回 `is_distributor=false` 且含 `parent`；团队/佣金/提现仍 404 | 通过 | `CENTER-BOUND-NOT-ACTIVATED`：绑定上级后未开通用户 `GET /mp/distribution/center` → 200：`is_distributor=false`、`distributor_id=null`、`dist_code=null`、金额与团队 0；`parent={id:10,user_id:19,nickname:"复验中心上级965",dist_code:"D000010",bound_at,depth:1}`；查询 center 不创建 `distributor`；`/team`、`/commissions`、`/withdrawals`（GET 与 POST）均 404 `NOT_A_DISTRIBUTOR`；未绑定新用户 `parent=null`；显式 `GET /share` 开通后 `is_distributor=true` 且 `parent` 保持。`CENTER-UI-PARENT-HINT`：小程序 375 预览引导态展示「你已归属上级：复验中心上级965（D000010）」且无资产卡（`screens/r2-mp-center-bound-parent.png`） |
| 相关后端用例复跑 | 通过 | `cargo test -p shop-api --test distribution_tests` **61/61 通过**（含新增反向循环、已抵扣全额/部分退款、完整手机号搜索边界用例；`logs/r2-cargo-test-distribution.log`）；distribution 单元测试 domain **5/5**、infra **2/2** 通过（`logs/r2-cargo-test-unit.log`） |

- **备注**：本轮未重跑全量 e2e / UI 探针 / 全量 `cargo test --workspace`（首轮结果保留于 04.4/04.1；`e2e/dist04-verify.mjs` 仅有 1 处只读权限矩阵待审核提现夹具补强，未改业务断言）；D-04-03 与 `center` 为后端 + 已存在前端提示的定向验证，未做后台页面回归（首轮 UI 探针 15/15 保留）。未测项与首轮一致（04.7）。**结论：D-04-01 关闭、D-04-02 关闭、D-04-03 关闭；O-04-02 已修正；O-04-01（绑定≠开通口径）仍待产品确认（不阻断）。04 分销员模块独立验收通过（无阻断项）。**
- **证据路径（定向复验）**：`/home/trae/qa04dist-evidence/`：`probe_reverify.mjs`、`run_reverify.sh`、`reverify_report.json`、`logs/reverify_probe.console`（7/7 通过）、`logs/r2-evidence.txt`、`logs/r2-shop-api.log`（本轮 ERROR/ck=0）、`logs/r2-cargo-test-distribution.log`（61/61）、`logs/r2-cargo-test-unit.log`（5+2）、`logs/r2-reset.log`、`logs/r2-seed-admin.log`、`logs/r2-start.log`、`logs/r2-seed-demo.log`、`logs/r2-seed-assets.log`、`logs/r2-cargo-build.log`、`logs/r2-harness-build.log`、`screens/r2-mp-center-bound-parent.png`；首轮证据归档 `logs/round1/`。

# 06 店铺装修模块独立验收（2026-12-25）

## 06.0 结论（先写）

- **06 店铺装修模块（后端 + 前端）独立验收结论：通过（无阻断项）。** 首轮验收对象 `main = f05e1de`（后端 `6cf48f3` + 前端 `f05e1de`；本仓库快照仅含单一合并提交 `f05e1de`，`6cf48f3` 不在本仓库对象库，内容以 `main = f05e1de` 为准）发现 1 项中危缺陷 D-06-01；开发于 `main = adb81de`（代码修复 `adb81de`）修复后，本轮按原复现路径**定向复验 3/3 通过**（详见 06.8），**D-06-01 已关闭**；O-06-01..05 观察项按 `PROJECT.md` 记录保留现状、不阻断。首轮与复验均按本机全新隔离库独立实测（全新库、迁移/应用账号分离、独立构建 `shop-api`、admin-web 1440×960 + 小程序 375×812 预览、自写 OSS/10 营销/RESP 替身、自写探针），不采信开发自检结论；未改产品代码、迁移与冻结文档，未发布，未触碰 1224/1221，仅原位更新本文件。规格 `docs/product/product-06-requirements.md` v0.4 与设计稿、TECH.md §15。
- 规格 §8：**正常 18/18 通过；异常 21/21 通过**（逐条见 06.2）。
- 首轮独立探针结果（`main = f05e1de`）：后端探针 **72/76**（4 失败 = D-06-01×3 + O-06-01×1）；条款/权限/缓存探针 **41/42**（1 失败 = O-06-02）；D-06-01 最小复现 **0/2**（缺陷复现）；UI 探针 **42/42**；补充 E-14 探针 **2/2**。失败项全部对应 D-06-01 或观察项，无其它未解释失败。**定向复验（`main = adb81de`，06.8）**：D-06-01 原复现路径 **3/3 通过**（回滚重登引用 `ref_count=1`/`asset_reference` 1 行/05 删除 409 `ASSET_IN_USE`；再回滚到不引用版本后 `ref_count=0`/05 删除 200；已软删素材回滚 409 `ASSET_DELETED` 且线上版本、内容、版本列表、草稿、`page_block` 与事务均不变）；两条新增回归用例单独运行均通过。
- 独立复跑：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 通过；`cargo test --workspace` **405/405 通过**（隔离库 `hope_qa06_test`）；`npm run lint` / `typecheck` / `build` 通过，`npm test` **105/105 通过**；`npm run test:e2e` **129/129 PASS**（既有 113 项零回退 + 06 的 16 项；`fontViolations=0`；`consoleErrors=6` 均为刻意触发的 409/403/404 业务响应）。
- **D-06-01（中危，已修复关闭）**：首轮回滚到引用旧素材的历史版本时未重新登记 05 素材引用——`rollback_page` 计算 `old_refs` 时误并入目标版本区块（[service.rs](crates/infra/src/decoration/service.rs#L1211-L1219)），使「仅存在于目标版本」的素材被视为已登记（`added=∅`）。首轮实测：v1(素材 X)→v2(无 X)→回滚 v1 得 v3 后，线上 v3 引用 X 但 05 `ref_count=0`、`asset_reference` 0 行，05 `DELETE /admin/assets/{X}` 返回 **200 已软删**（应 409 `ASSET_IN_USE`），线上页面继续引用已删除素材；且回滚到引用已软删素材 Y 的版本返回 **200**（应 409 `ASSET_DELETED`）。详见 06.6。**已于 `main = adb81de` 修复（`old_refs` 改为「当前草稿 ∪ 当前线上」，不含目标版本区块）并经 06.8 定向复验 3/3 通过关闭。**
- 观察项（不阻断）：O-06-01 店铺 `PATCH logo_url:''` 不释放 `logo_asset_id`/05 引用（UI 仅「更换 Logo」无清除入口）；O-06-02 `/api/page/*` 缓存快照内嵌 `theme` 在主题保存后最长 120s 陈旧（小程序以 `/api/theme` 实时取色，UI 实测即时换色，DEC-THM-04 满足）；O-06-03 主题页原生取色器计算字号 13.3333px（无可见文本）；O-06-04 跨模块 01 商品/分类状态变化依赖缓存 TTL 120s（TECH §15.4#7 已声明）；O-06-05 已知取舍核对（条款无服务端草稿、券区块因 10 未实现隐藏、派生色示例值、字号阶梯）——结论见 06.5。
- **未测**：真实微信开发者工具/真机、真实 OSS、真实 10 营销（券启用态渲染）、真实 Redis 服务（以自写 RESP 替身验证真实 `RedisCache` 协议路径）、高并发压测/长稳/生产部署与发布。

## 06.1 独立环境与可复现性

| 项 | 实测 |
| --- | --- |
| 数据库 | 全新隔离库 `hope_qa06`（PostgreSQL 17.12，数据目录 `/tmp/qa06-pgdata`，端口 55438）；迁移账号 `qa06_migrator` 与应用账号 `qa06_app` 分离：应用账号仅 DML（`has_schema_privilege('qa06_app','public','CREATE')=f`，`CREATE TABLE` 被拒；`TRUNCATE terms_consent` 权限不足被拒）；另建 `hope_qa06_migtest` 做 06 迁移回退、`hope_qa06_test` 供 `cargo test --workspace` |
| 迁移 | `migrate` 成功，`_sqlx_migrations` 10 条均 `success=true`（含 `20261225190000 create decoration module`）；06 表 8、触发器 3、内置首页 1（v1）；临时库 `20261225190000` down（表 0/触发器 0）→ up（表 8/触发器 3 恢复）（`logs/04-migrate-up.txt`、`logs/05-migrate-reversible.txt`、`logs/06-role-separation.txt`） |
| 种子超管 | 按 [e2e/README.md](e2e/README.md) 脚本复现 `13800000001/AdminPass1`；`POST /admin/auth/login` 200 |
| 后端 | 独立构建 `cargo build --bin shop-api --bin migrate`（目标目录 `/home/trae/qa06-target`，rustc 1.96.0 / gcc-14）；`shop-api` 绑定 `127.0.0.1:8080`：`DATABASE_URL` 为应用账号、`APP_ENV=development`、`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`MARKETING_ADAPTER=http` + `MARKETING_API_BASE=http://127.0.0.1:19020`（自写 10 桩）、`COMMISSION_ADAPTER=mock`、`DISTRIBUTION_WECHAT_ADAPTER=mock`、`SERVICE_API_TOKEN=qa06-service-token`、`OSS_*` 指向自写本地 OSS 替身（19000）、`REDIS_URL=redis://127.0.0.1:19079/0` 指向自写 RESP 替身（走真实 `RedisCache` 协议路径） |
| 前端 | `npm ci`；admin-web Vite `127.0.0.1:5173`、小程序预览 `127.0.0.1:5174`；Chrome headless `/opt/google/chrome/chrome`，后台 1440×960，小程序 `#preview-phone` 375×812（WXML/WXSS 浏览器预览，**非微信开发者工具/真机**） |
| 前置数据 | `node e2e/seed-demo.mjs` 写入 31 商品与分类（注意：演示商品初始库存为 0，下单门禁探针按 03 e2e 同口径新建专用商品 `initial_stock=20`）；自写 `seed_assets.mjs` 经真实 05 上传流程写入 8 张 800×800 PNG |

证据：`/home/trae/qa06-evidence/`：`reset_env.sh`、`reset_seed.sh`、`stop_services.sh`、`start_services.sh`、`run_all_probes.sh`、`seed_admin.py`、`seed_assets.mjs`、`oss_stub.mjs`、`marketing_stub.mjs`、`resp_stub.mjs`、`probe_common.mjs`、`probe_backend.mjs`、`probe_terms_perm_cache.mjs`、`probe_ui.mjs`、`probe_extra.mjs`、`defect_06_01.mjs`、`logs/30-reset.log`、`logs/31-seed-admin.log`、`logs/32-start.log`、`logs/33-seed-demo.log`、`logs/34-seed-assets.log`、`logs/13-shop-api.log`、`logs/10-oss-stub.log`、`logs/11-marketing-stub.log`、`logs/12-resp-stub.log`、`logs/14-vite-admin.log`、`logs/15-vite-mp.log`。

## 06.2 §8 验收断言逐条结果

独立后端探针：`probe_backend.mjs`（`backend_report.json`、`logs/40-probe-backend.console`）；条款/权限/缓存探针：`probe_terms_perm_cache.mjs`（`terms_perm_cache_report.json`、`logs/41-probe-terms-perm-cache.console`）；补充：`probe_extra.mjs`（`extra_report.json`）；UI：`probe_ui.mjs`（`ui_report.json`）。

### 06.2.1 正常路径（18 条）

| ID | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| DEC-N-01 | 通过 | `N-01-DRAFT-CREATE-NOT-EXPOSED`：新建「双十二活动页-…」200 默认 `draft`，列表可见，`GET /api/page/{id}` 404 `PAGE_NOT_PUBLISHED` 且响应不含 `blocks`；UI 新建后进入编辑器 |
| DEC-N-02 | 通过 | `N-02-PUBLISH-V1-RENDER`：轮播 3 图 + 商品 6 个发布 v1，`/api/page/{id}` 200 顺序一致（3 图 + 6 商品 ID 同序） |
| DEC-N-03 | 通过 | `N-03-PUBLISH-V2-KEEP-V1`：修改后再发布 v2，线上 v2 新内容，版本列表保留 v1、v2 |
| DEC-N-04 | 通过 | `N-04-ROLLBACK-V2-TO-V4`：v1–v3 后回滚 v2 → 生成 v4 立即生效，线上公告为 v2 快照，v1–v4 均保留、`is_current`=v4 |
| DEC-N-05 | 通过 | `N-05-KEEP-LAST-5`：连续发布 6 次返回 v1..v6；版本列表与 DB 仅留 v2..v6（5 条，min=2） |
| DEC-N-06 | 通过 | `N-06-NAV-PUBLISH-4-TABS` + `UI-A4`：4 tab 发布后 `/api/nav` `fallback=false` 4 项，文案/图标 URL 一致；MP `mp-tabbar` 4 项 |
| DEC-N-07 | 通过 | `N-07-THEME-SAVE-DERIVE-IMMEDIATE` + `UI-A5` + `UI-MP-HOME-RENDER-THEME-NAV`：`#c8102e` 规范化 `#C8102E`，派生浅/深色生成，`/api/theme` 立即生效；MP 价格与选中态计算色即时为 `rgb(200,16,46)` / `rgb(15,118,110)`（`#0F766E`），无需重发页面 |
| DEC-N-08 | 通过 | `N-08-SHOP-UPDATE-IMMEDIATE` + `UI-A6` + `UI-MP-SHOP-IMMEDIATE-CALL`：简介/电话保存后 `/api/shop` 即时更新；MP 店铺页展示新简介/电话，拨号传入最新电话 |
| DEC-N-09 | 通过 | `N-09-RELOGIN-PENDING-NO-AUTO-CONSENT` + `E-18` + `UI-MP-VERSION-UPDATE-MODAL-RECONSENT`：协议发布 v2 后老用户登录 `terms_required=true`、`pending_terms=["agreement"]` 且不自动写 v2；弹窗勾选同意后记录版本 v2、`source=version_update`、含 IP 与时间，待同意清零 |
| DEC-N-10 | 通过 | `N-10-REORDER-PREVIEW-SAVED-ONLINE` + `UI-A2-BLOCKS-ADD-REORDER-DELETE`：顺序变更后预览/保存/线上/`page_block.sort` 一致（0,1,2） |
| DEC-N-11 | 通过 | `N-11-DELETE-BLOCK-CONTINUOUS`：5 区块删除第 3 个 → 剩 4 个，`sort` 0..3 连续、其它区块文本不变；UI 二次确认弹层含「仅从当前草稿移除」 |
| DEC-N-12 | 通过 | `N-12-DRAFT-REF-COUNT-AND-DELETE-409`、`N-12-SWAP-ASSET-REF-COUNT`、`ASSET-UNION-DRAFT-AND-PUBLISHED`、`ASSET-DRAFT-ONLY-REMOVE-RELEASES`：草稿引用 +1、更换素材引用转移且 URL 回填权威 URL、05 删除 409 `ASSET_IN_USE`；草稿移除但线上仍引用计数保持 1；发布不含该素材版本后归零可删 |
| DEC-N-13 | 通过 | `N-13-FIRST-LOGIN-AUTO-CONSENT-LOGIN-SOURCE` + `UI-MP-LOGIN-UNCHECKED-403-GUIDE-THEN-LOGIN`：首次登录勾选后按当前版本各写 1 条（协议+隐私），`source=login`、IP 取 `x-forwarded-for`，`terms_required` 不置位 |
| DEC-N-14 | 通过 | `N-14-DIRECT-PUBLISH-LATEST-DRAFT` + `UI-A2-DIRECT-PUBLISH-V1`：自动保存后未手动非自动保存即发布，生成 v2 且线上为最新草稿，`has_unpublished=false` |
| DEC-N-15 | 通过 | `N-15-AUTOSAVE-DRAFT-ONLINE-UNCHANGED` + `UI-A2-AUTOSAVE-2S-RELOAD`：自动保存后详情草稿更新、线上仍旧版本；UI 2 秒自动保存后重进编辑器保留修改 |
| DEC-N-16 | 通过 | `SETUP-HOME-SEED` + `E-20-HOME-*` + `UI-A1`：首页内置唯一（`is_home/builtin=true`，占 1 名额），删除/下线入口禁用且接口 400 `HOME_PAGE_PROTECTED` |
| DEC-N-17 | 通过 | `N-17-SEPARATE-DOC-CONSENT`、`N-17-CONSENT-PRIVACY-CLEARS`：只同意协议新版本时 `agreement.accepted=true`、`privacy.accepted=false`、`pending=["privacy"]`、`terms_required=true`；再同意隐私后清零；另一用户首次登录自动同意当前两份 |
| DEC-N-18 | 通过 | `N-18-12-MONTH-OLD-CONSENT-QUERYABLE`：夹具（用户 V 对协议 v1 同意，`agreed_at`=12 个月前、IP `10.0.0.8`）按日期筛选仍可查（total=1，含文档/版本/时间/IP/用户）；永久保留触发器另见 `CONSENT-APPEND-ONLY-DB-TRIGGERS` |

### 06.2.2 异常与边界（21 条）

| ID | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| DEC-E-01 | 通过 | `E-01-DRAFT-NOT-LEAKED` + `UI-MP-DRAFT-404-AND-EMPTY-200`：草稿页 MP 404 `PAGE_NOT_PUBLISHED`，响应与页面均不含草稿机密内容 |
| DEC-E-02 | 通过 | `E-02-OFFLINE-404-VERSIONS-KEPT`：已发布下线 200 `offline` → MP 404，版本记录保留（1 条）；重复下线 409 `PAGE_NOT_PUBLISHED`；重新发布生成 v2 可访问 |
| DEC-E-03 | 通过 | `E-03-ROLLBACK-NOT-FOUND`：仅 v1–v3 时回滚 v9 → 404 `VERSION_NOT_FOUND`，线上仍 v3 原内容 |
| DEC-E-04 | 通过 | `E-04-ROLLBACK-CURRENT-400`：回滚当前 v3 → 400 `VERSION_IS_CURRENT`，版本数仍 3 不新增 |
| DEC-E-05 | 通过 | `E-05-E-06-NAV-COUNT-INVALID` + `UI-A4`：1 个 tab 保存 400 `NAV_COUNT_INVALID`，UI 展示同错误码 |
| DEC-E-06 | 通过 | `E-05-E-06-NAV-COUNT-INVALID` + `UI-A4`：6 个 tab 400 `NAV_COUNT_INVALID`；UI 第 6 个弹 M6（含错误码）且不插入（仍 5 行） |
| DEC-E-07 | 通过 | `E-07-ICON-REQUIRED` + `UI-A4`：缺图标保存草稿允许、发布 400 `ICON_REQUIRED` 且 `/api/nav` 仍回退默认（未生效） |
| DEC-E-08 | 通过 | `E-08-COLOR-INVALID-KEEP-OLD` + `UI-A5`：`#GGGGGG` 与 `#FFF` 400 `COLOR_INVALID`，原主色不变；UI 展示错误 |
| DEC-E-09 | 通过 | `E-09-LOGIN-UNCHECKED-403` + `UI-MP-LOGIN-UNCHECKED-403-GUIDE-THEN-LOGIN`：未勾选协议/隐私分别 403 `TERMS_NOT_ACCEPTED`（`field=agreed_terms/agreed_privacy`、`details.missing`），不建会话/不落用户（用户数 0→0），UI 展示 403 引导面板而非禁用页且不写本地 token |
| DEC-E-10 | 通过 | `E-10-TERMS-EMPTY-400` + `UI-A7`：空/空白内容（含显式 `version_no=v2`）400 `TERMS_EMPTY` 不生成版本；非法 `doc_type` 400；UI 弹层展示 `TERMS_EMPTY` |
| DEC-E-11 | 通过 | `E-11-PUBLISH-FORBIDDEN-403-LOG` + `PERM-WRITE-MATRIX` + `UI-PERM-READER-DISABLED-HINTS`：无 `decoration:publish` 调发布 403 `FORBIDDEN`，页面仍 `draft`，`operation_log` 写 `module=decoration/action=page.publish/result=0/error_code=FORBIDDEN`；UI 发布按钮禁用并显示权限提示 |
| DEC-E-12 | 通过 | `E-12-SHOP-FORBIDDEN-403-LOG` + `PERM-WRITE-MATRIX` + `UI-PERM-READER`：无 `shop:manage` 改店铺 403、信息不变、写失败日志；UI 保存按钮禁用且提示 `shop:manage` |
| DEC-E-13 | 通过 | `E-13-BLOCK-LIMIT-20`：20 区块保存 200；第 21 个 400 `BLOCK_LIMIT` 且草稿仍 20 个 |
| DEC-E-14 | 通过 | `E-14-OFFSALE-PRODUCT-SKIPPED-ORDER-KEPT`（`probe_extra.mjs`）：4 商品含 1 下架发布后 MP 只渲染 3 个上架且顺序保持；恢复上架清缓存回源后重新渲染 4 个 |
| DEC-E-15 | 通过 | `E-15-COUPON-HIDDEN-OTHERS-OK` + `UI-MP-HOME-RENDER-THEME-NAV`：券区块（10 未联通过滤为空）整块隐藏，其余区块正常；仅券区块页面 200 `blocks=[]/empty=true/degraded=true` |
| DEC-E-16 | 通过 | `E-16-PUBLISH-LOCK-CONTENTION-409`、`E-16-CONCURRENT-TWO-ACCOUNTS` + `UI-A2-CONFLICT-409-RECOVER`：持咨询锁时发布 409 `PUBLISH_CONFLICT`；两账号同时发布同一页面实测 `A=200(v4)`、`B=409/PUBLISH_CONFLICT`，版本号无重复；UI 冲突弹层含 `PUBLISH_CONFLICT`，同步最新状态后重试成功 |
| DEC-E-17 | 通过 | `E-17-RICHTEXT-SANITIZED`、`E-17-DRAFT-STORED-SANITIZED` + `UI-MP-HOME`：含 `<script>`/`onclick`/`onerror`/`javascript:` 的富文本入库与渲染均被清洗（保留 `<strong>` 与正文），MP 无脚本节点且未执行 |
| DEC-E-18 | 通过 | `E-18-CONSENT-IDEMPOTENT-3X`：同一用户同一版本连续上报 3 次均 200，第 2/3 次 `idempotent=true` 且 ID 相同，DB 仅 1 条 |
| DEC-E-19 | 通过 | `E-19-PAGE-LIMIT-20`：补足至 20 页（含首页）后新建第 21 页 400 `PAGE_LIMIT`，总数仍 20；清理后名额恢复 |
| DEC-E-20 | 通过 | `E-20-HOME-DELETE-400`、`E-20-HOME-OFFLINE-400`、`E-20-HOME-STAYS-ONLINE`：首页删除/下线均 400 `HOME_PAGE_PROTECTED`，`/api/page/home` 仍 200 |
| DEC-E-21 | 通过 | `E-21-AUTOSAVE-FAIL-ONLINE-UNCHANGED-RETRY` + `UI-A2-AUTOSAVE-OFFLINE-RETAIN-RETRY`：UI 拦截 PATCH 断网后顶部提示「草稿未保存」、本地修改保留、线上版本不变；恢复后重试保存成功且线上仍不变 |

## 06.3 必测要点核对（任务清单）

| 要点 | 结果 | 证据 |
| --- | --- | --- |
| 草稿/发布/回滚版本链：草稿绝不外泄（小程序只取已发布）、回滚生成新版本并生效、并发发布 409、幂等键重放 | 通过 | `E-01`/`DRAFT-SAVE-NOT-ONLINE`/`N-02..N-05`/`HAS-UNPUBLISHED-CLEARED`/`PUBLISH-IDEMPOTENCY-*`/`ROLLBACK-IDEMPOTENCY-KEY-REPLAY`/`E-16-*`/`UI-A2-*`；草稿/下线 MP 404 无泄露；回滚 v2→v4 生效；并发 409 且版本唯一；同键重放返回原版本 `idempotent=true`（含 `Idempotency-Key` 头）；无修改重复发布幂等 |
| 素材引用：装修引用后 05 删除仍 409 且计数正确，解除引用后可删 | 通过（D-06-01 已修复关闭，见 06.8） | 草稿引用 +1/线上∪草稿保护/发布移除后归零可删/更换素材引用转移/导航图标与店铺 Logo 引用保护与释放均通过（`N-12-*`、`ASSET-*`、`NAV-ICON-*`、`SHOP-LOGO-REF/REPLACE`）；**回滚重登引用/释放引用/已软删素材拒绝回滚经 `main = adb81de` 定向复验通过（`D-06-01-SCENARIO-1A/1B/2`）** |
| 条款：登录未勾选 403 `TERMS_NOT_ACCEPTED`、版本更新需重同意且幂等、同意记录永久保留与筛选、下单门禁 | 通过 | `E-09`/`N-13`/`N-09`/`N-17`/`E-18`/`CONSENT-OLD-VERSION-REJECTED`/`CONSENT-OBJECT-LEVEL-OWN-USER-ONLY`/`N-18`/`CONSENT-FILTERS-AND-PAGINATION`/`CONSENT-RESPONSE-MASKED-PHONE`/`CONSENT-APPEND-ONLY-DB-TRIGGERS`/`TERMS-IMMUTABLE-AFTER-PUBLISH`/`ORDER-GATE-403-BROWSE-OK`/`ORDER-GATE-CLEARED-AFTER-CONSENT`/`INTERNAL-TERMS-STATUS-*`；DB 触发器拒绝 UPDATE/DELETE/TRUNCATE（含超管）；筛选覆盖 doc_type/version_no/version_id/user（用户号/脱敏手机号/ID）/from-to/分页；浏览不受限、下单 403 且同意后解除 |
| 缓存：Redis 不可达降级、发布后失效、脏缓存回源 | 通过 | `CACHE-PAGE-HIT-AND-TTL`（120s）、`CACHE-CONFIG-KEYS-TTL`（300s）、`CACHE-THEME-INVALIDATE`、`CACHE-PUBLISH-INVALIDATES-PAGE-AND-NAV`、`CACHE-NAV-SHOP-TERMS-INVALIDATE`、`CACHE-DIRTY-FALLBACK-DB`（非法 JSON 回源并覆盖）、`CACHE-REDIS-UNREACHABLE-DEGRADE`（停 RESP 后 6 读 + 1 写全 200 直读 DB）、`CACHE-REDIS-RESTART-RESUMES`；均走真实 `RedisCache` RESP 协议路径 |
| 导航与链接合法性、失效目标隐藏、空装修 200 降级、内置首页保护 | 通过 | `NAV-LINK-VALIDATION`（外链/`javascript:`/`//`/站内 path/草稿页/不存在/下架商品等 9 类 400 `LINK_INVALID`）、`LINK-DRAFT-TARGET-REJECT-AT-PUBLISH`、`NAV-INVALID-TARGET-HIDE-AND-FALLBACK`（下线隐藏 1 个 → 不足 2 回退默认 4 项 `fallback=true`）、`NAV-CATEGORY-DISABLED-HIDDEN`、`EMPTY-AFTER-DEGRADE-200`、`EMPTY-PAGE-PUBLISH-200`、`SETUP-HOME-EMPTY-DEGRADE`、`E-20-*` |
| 权限矩阵 `decoration:read/edit/publish`、`shop:manage`，后台/C 端/内部令牌隔离，对象级越权 | 通过 | `PERM-READ-MATRIX`（9 读接口 × reader 200 / noPerm 403）、`PERM-WRITE-MATRIX`（22 项写矩阵）、`FORBIDDEN-FAILED-OPLOG-COVERAGE`（6 类失败日志）、`TOKEN-ISOLATION-ADMIN-MP`（无令牌/伪造头/C 端访问后台/后台访问 C 端与同意接口均 401）、`INTERNAL-PAGE-CONTRACT-ISOLATED`、`INTERNAL-TERMS-STATUS-AUTH-AND-PENDING`、`CONSENT-OBJECT-LEVEL-OWN-USER-ONLY`（伪造 `user_id` 仍记本人） |
| 前端：后台 9 页面关键交互与 403/409、断网草稿保留、字号阶梯/emoji/横向溢出；小程序首页渲染、条款阅读与重同意、门禁引导 | 通过（O-06-03 取色器字号） | UI 探针 42/42（见 06.4）；后台 9 页面 + 403 页 + 小程序 7 类场景；16 张截图；字号违规 0（除原生取色器无文本控件，O-06-03）、emoji 0、横向溢出 0、pageerror 0 |
| 已知取舍：条款无服务端草稿、券区块因 10 未实现隐藏——是否偏离需求 | 见 06.5 | 条款无服务端草稿与 §6.3 状态表字面部分偏离、与 §11.1 接口一致（前端本地暂存并明确标注）；券区块隐藏符合 E-15/BR-BLK-05 降级口径，启用态渲染未测（依赖 10） |
| 独立复跑 `npm run test:e2e` 与 `cargo test --workspace` | 通过 | e2e **129/129 PASS**（`logs/25-e2e-verify.log`、`logs/25b-e2e-results.json`）；cargo test **405/405**（`logs/20-cargo-test.log`）；fmt/clippy 通过；npm lint/typecheck/test(105)/build 通过 |

## 06.4 前端验收（独立复跑 + 独立 UI 探针）

- **`npm run test:e2e` 独立复核：129/129 PASS**（`ALL E2E PASSED: 129 checks`；既有 113 项零回退 + 06 新增 16 项；`fontViolations=0`；`consoleErrors=6` 均为用例刻意触发的 409/403/404）。环境：`E2E_SERVICE_TOKEN=qa06-service-token`、`E2E_DATABASE_URL` 指向隔离库、`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`MARKETING_ADAPTER=http` 指向自写 10 桩、自写 OSS 替身。结果：`logs/25-e2e-verify.log`、`logs/25b-e2e-results.json`。
- **独立 UI 探针：42/42 PASS**（`probe_ui.mjs`、`ui_report.json`、`logs/42-probe-ui.console`、`screens/` 16 张）：
  - 后台 1440×960：A1 列表（内置首页标记与删除/下线禁用、新建草稿跳编辑器、草稿 MP 404）；A2 编辑器（七类区块中的公告/轮播/商品新增、05 选图 2 张、01 选品 3 个、上移排序结构=画布、删除区块二次确认、2 秒自动保存重进保留、断网 PATCH 中止提示「草稿未保存」且线上不变+重试成功、直接发布 v1、保存草稿不改线上、预览未发布/线上快照切换、发布 v2、外部推进后本地发布 409 `PUBLISH_CONFLICT` 弹层→同步重试成功、版本历史 5 版内回滚到 v1 立即生效）；A3 预览（未发布徽标、草稿/线上模式、返回编辑）；A4 导航（1 tab `NAV_COUNT_INVALID`、第 6 个 M6 拦截不插入、缺图标 `ICON_REQUIRED`、超 6 字截断 warnings、草稿不生效、发布后 MP 4 tab）；A5 主题（对比度警告、`#GGGGGG` `COLOR_INVALID` 保留原值、`#0F766E` 保存与派生色一致）；A6 店铺（营业时间倒序前端拦截不落库、保存成功且 MP 即时更新）；A7 条款（本地草稿标注「本地草稿未发布」、空内容 `TERMS_EMPTY`、发布成功「需重新同意」、历史版本列表、切换隐私）；A8 同意记录（隐私筛选全为隐私、无结果空态、重置恢复、导出按钮禁用「后续提供」）；A9 异常态（5 类真实接口探测 `COLOR_INVALID`/`TERMS_EMPTY`/`HOME_PAGE_PROTECTED`/`VERSION_NOT_FOUND`/`PAGE_NOT_PUBLISHED`）；权限 UI（只读账号发布/新增/店铺/条款/主题/导航按钮禁用并显示权限码提示，同意记录可读；无 `decoration:read` 进 403 页且侧栏无装修菜单、403 页展示缺失权限码）。
  - 小程序 375×812 预览（`#preview-phone` 实测 375×812）：首页渲染顺序 `banner/notice/category/goods/richtext`（券区块隐藏）、轮播 2 图、商品 3 个、富文本正文展示且无脚本执行、4 tab 底栏、主色 `#0F766E` 应用于价格与选中态；草稿页 404 `PAGE_NOT_PUBLISHED` 无草稿泄露；空装修已发布页 200 空态；店铺页新简介/电话与拨号参数；登录页未勾选按钮禁用、篡改请求触发真实 403 `TERMS_NOT_ACCEPTED` 展示引导面板且不误判禁用/不写 token、勾选后登录成功写 `source=login` 记录；发布新协议后已登录首页弹更新弹窗（未勾选提交禁用、可稍后、勾选同意写 `version_update` 并清零）；条款页切换隐私、待同意标识、页面内同意后 `已同意`；确认订单页提交触发门禁弹窗（`data-order-gate=1`）并同意解除。
  - 视觉与运行：后台 9 页面 + 403 页、小程序 7 页面字号阶梯（34/28/22/17/15/13/12/11/9.5/9）违规 0（仅主题页原生 `input[type=color]` 无可见文本控件计算字号 13.3333px，记 O-06-03）、emoji 0、横向溢出 0、`pageerror=0`；console error 12 条均为刻意触发的 400/403/404/409 或探针主动断网 `net::ERR_FAILED`。
- 模拟与真机区分：小程序为 375 浏览器 WXML/WXSS/TS 预览（`wxShim`），登录/手机号来自 `WECHAT_ADAPTER=mock`，**非微信开发者工具/真机**。

## 06.5 已知取舍与需求一致性结论

1. **条款无服务端草稿（前端本地暂存）**：需求 §6.3 状态表列有「条款草稿（协议/隐私各自）→ 发布」，§1.1 范围含「条款 富文本编辑、版本发布」；但 §11.1 接口边界只定义 `POST /admin/terms` 发布与 `GET /admin/terms/consents`，无草稿保存/查询接口。实现按 §11.1 不建服务端草稿（`terms_version.status` 预留 `draft` 未使用），前端编辑内容暂存 `localStorage` 并明确标注「本地草稿未发布」，发布直接生成 `current` 并将旧版转 `history`，发布后内容不可修改（DB 触发器验证）。**结论：与 §11.1 接口边界一致，与 §6.3 状态表字面部分偏离（无服务端草稿态与跨端草稿共享）；属 TECH §15.4#4 已声明取舍，不阻断验收，建议产品确认并回写 §6.3 或后续补草稿接口。**
2. **券区块因 10 未实现而隐藏**：需求 DEC-BLK-06/BR-BLK-05/E-15 要求只引用已启用券模板、停用整块隐藏；10 营销未实现，`CouponGateway` 默认返回空集，故小程序渲染时券区块整块隐藏（实测含券页 `degraded=true`、仅券页 200 空态），后台编辑器/预览保留券模板 ID 引用编辑，领券点击明确提示 10 未联通（不伪造成功）。**结论：符合 E-15 降级口径与「未联通不伪造」原则，不属于 06 偏离；但「启用券正常展示」链路**未测**（依赖 10 实现），10 上线后需联调。**
3. **派生色示例值**：需求示例 `#0071E3 → 浅 #4A9BEC / 深 #0057B0`；实现按已确认 Q-04「亮度 ±8% 保色相」以 HSL 亮度 ±0.08 计算，默认派生 `#0D85FF / #005DBA`（TECH §15.4#2 已声明）。实测默认色与 `#C8102E` 派生均与公式一致、浅深不同且保色相。**结论：遵循已确认公式，仅冻结文档示例值不一致，建议同步示例。**
4. **字号阶梯**：需求 §9 列 `13.5/12.5/11.5/10.5`，实现沿用全站既有阶梯 `34/28/22/17/15/13/12/11/9.5/9`（TECH §15.6#10 已声明）；独立 UI 探针按全站阶梯审计违规 0（除 O-06-03）。**结论：口径取舍已声明，不阻断。**
5. **同意记录导出（DEC-TRM-06，P1）**：需求注明「导出能力后续单独提供」；UI 导出按钮禁用并标注「后续提供」，不属缺陷。

## 06.6 缺陷与观察项

| 编号 | 级别 | 是否阻断 | 摘要 |
| --- | --- | --- | --- |
| D-06-01 | 中 | 否（已关闭 06.8） | 回滚到引用旧素材的版本时未重新登记 05 素材引用：`rollback_page` 的 `old_refs` 误包含目标版本区块，导致目标版本独有的素材不被 `sync_references` 重新登记；05 `ref_count` 少计、可删除仍被线上引用的素材（应 409 `ASSET_IN_USE`）；回滚到引用已软删素材的版本未拒绝（应 409 `ASSET_DELETED`）；`main = adb81de` 已修复并经 06.8 定向复验 3/3 通过关闭 |
| O-06-01 | 观察（低） | 否 | `PATCH /admin/shop {logo_url:""}` 仅清空 `logo_url`，保留 `logo_asset_id` 与 05 引用（删除仍 409）；UI 仅提供「更换 Logo」无清除入口 |
| O-06-02 | 观察（低） | 否 | `/api/page/*` 缓存响应内嵌 `theme` 在主题保存后最长 120s 陈旧（实测保存 `#C8102E` 后缓存页面仍 `#0071E3`）；小程序渲染以 `/api/theme` 实时取色，UI 实测即时换色，DEC-THM-04 满足 |
| O-06-03 | 观察（低） | 否 | 主题页原生 `<input type="color" class="dec-color-picker">` 未显式设置字号，计算字号 13.3333px 不在字号阶梯内（无可见文本） |
| O-06-04 | 观察（低） | 否 | 跨模块 01 商品下架/分类停用不做主动缓存失效，依赖页面缓存 TTL 120s（TECH §15.4#7 已声明）；实测下架跳过即时、恢复上架后未清缓存仍隐藏、清缓存回源后恢复 |
| O-06-05 | 观察 | 否 | 已知取舍核对：条款无服务端草稿（与 §6.3 字面偏离、与 §11.1 一致）、券区块隐藏（符合 E-15，启用态未测）、派生色示例值、字号阶梯、导出禁用——详见 06.5 |

**D-06-01（中危，已修复关闭 06.8）回滚素材引用同步缺失**
- 位置：[service.rs](crates/infra/src/decoration/service.rs#L1211-L1219)（`rollback_page`：`let old_refs = merge_refs(merge_refs(old_draft, old_published), target_blocks); let new_refs = collect_block_asset_refs(&target_blocks);`；`old_refs` 并入 `target_blocks` 使 `sync_references` 的 `added = new_set - old_set` 对「目标版本独有素材」为空，既不重新登记引用也不校验素材状态）。
- 复现（`defect_06_01.mjs`、`logs/defect-06-01.txt`）：
  1. 上传素材 X（ref 0）；建页放轮播 X → 发布 v1（X ref=1）→ 草稿清空 → 发布 v2（X ref=0）→ `POST /admin/pages/{id}/rollback {version_no:1}` 返回 200 生成 v3，`/api/page/{id}` v3 轮播仍引用 X；但 05 `GET /admin/assets/X` `ref_count=0`、`asset_reference` 0 行；`DELETE /admin/assets/X` 返回 **200 `{"deleted":true}`**（期望 409 `ASSET_IN_USE`）；删除后线上 v3 仍引用已软删素材 X（05 status=deleted）。
  2. 素材 Y：发布 v1(Y) → v2(无 Y，Y ref=0) → 05 删除 Y 200 → 回滚 v1 返回 **200** 生成 v3（期望 409 `ASSET_DELETED`），线上 v3 引用已软删素材 Y。
- 期望：按 TECH §15.3「发布/回滚/删除页面/移除区块/更换 Logo 时同步解除（与登记）」与 05 引用保护：回滚后目标版本独有素材应重新登记引用（`ref_count` +1、05 删除 409 `ASSET_IN_USE`）；目标版本引用已软删素材时回滚应被拒绝（409 `ASSET_DELETED`）且线上不变。
- 影响与建议：回滚后 05 引用计数少计，05 可删除仍被线上页面使用的素材，导致线上页面图片失效（软删可经 05 恢复，非资金/权限/数据丢失问题，故定中危）；且回滚可把已删除素材带回线上。建议 `rollback_page` 的 `old_refs` 改为 `draft ∪ 当前线上`（不含 `target_blocks`），`new_refs = target_blocks`，并补充回归用例：回滚重新引用旧素材 `ref_count` 恢复且 05 删除 409；回滚到引用已软删素材版本 409 `ASSET_DELETED` 且线上不变；回滚到引用已停用/下架商品或分类的处理口径一并确认。证据：`probe_backend.mjs`（`D-06-01-ROLLBACK-ASSET-REFS-RESYNC`、`D-06-01-ROLLBACK-TO-VERSION-WITH-DELETED-ASSET`、`D-06-01-ROLLBACK-REF-CLEANUP-RELEASES`）、`defect_06_01.mjs`、`logs/defect-06-01.txt`、`backend_report.json`、`defect_06_01_report.json`。
- **修复与复验关闭（`main = adb81de`）**：`rollback_page` 的 `old_refs` 改为「当前草稿 ∪ 当前线上已发布快照」（不再并入 `target_blocks`），目标版本独有素材作为 `added` 经 05 `sync_references` 重新登记并校验未软删；`sync_page_refs` 在事务提交前执行，失败则事务回滚（版本、线上页面、`page_block` 不变）。定向复验 3/3 通过（详见 06.8）；两条回归用例 `dec_d_06_01_rollback_reregisters_asset_ref_and_blocks_delete`、`dec_d_06_01_rollback_to_version_with_deleted_asset_conflict` 已新增并单独运行通过。**D-06-01 关闭。**

**观察项（不阻断，摘要见上表）**：O-06-01 店铺 Logo 仅传 `logo_url:""` 不释放素材引用；O-06-02 页面快照内嵌主题最长 120s 陈旧（UI 用 `/api/theme` 不受影响）；O-06-03 主题页取色器字号；O-06-04 跨模块状态依赖缓存 TTL；O-06-05 已知取舍见 06.5。

## 06.7 未测项、范围外与证据路径

- **未测（不得记为已联调）**：
  - 真实微信平台/微信开发者工具/真机小程序：**未测**；本次为 `WECHAT_ADAPTER=mock` 与 375 浏览器 WXML/WXSS 预览。
  - 真实 OSS：**未测**；本次为自写本地 OSS PostObject 替身（19000）。
  - 真实 10 营销服务与优惠券启用态渲染：**未测**；本次 `MARKETING_ADAPTER=http` 指向自写无状态 10 桩，`CouponGateway` 默认空集使券区块整体隐藏（E-15 降级已测，启用态依赖 10 实现）；`cargo test` 中 FakeCoupon 用例独立复跑通过但不等同真实联调。
  - 真实 Redis 服务：**未测**；本次以自写 RESP 替身（19079）验证真实 `RedisCache` 协议路径的命中/TTL/失效/脏缓存/不可达降级。
  - 高并发压测、长稳、真实发布/生产部署：按要求未做；并发发布仅做 2 账号竞争 + 咨询锁占用确定性 409。
  - 条款同意记录导出（P1，需求注明后续单独提供）：未实现、未测（UI 禁用标注）。
  - 浏览器兼容矩阵（仅 Chrome headless）、微信真机字号/安全区适配：未测。
- **按要求未做**：未改产品代码、迁移、`docs/product/` 冻结文档；未触碰 1224/1221 仓库；未发布；仅原位更新本文件（新增 06 小节）。
- **证据目录**：`/home/trae/qa06-evidence/`
  - 环境与复现：`reset_env.sh`、`reset_seed.sh`、`stop_services.sh`、`start_services.sh`、`run_all_probes.sh`、`seed_admin.py`、`seed_assets.mjs`、`oss_stub.mjs`、`marketing_stub.mjs`、`resp_stub.mjs`、`logs/00-*`、`logs/30-reset.log`、`logs/31-seed-admin.log`、`logs/32-start.log`、`logs/33-seed-demo.log`、`logs/34-seed-assets.log`、`logs/04-migrate-up.txt`、`logs/05-migrate-reversible.txt`、`logs/06-role-separation.txt`、`logs/13-shop-api.log`、`logs/14-vite-admin.log`、`logs/15-vite-mp.log`
  - 独立探针：`probe_common.mjs`、`probe_backend.mjs`、`logs/40-probe-backend.console`、`backend_report.json`（76 项：72 通过 / 4 失败 = D-06-01×3 + O-06-01）；`probe_terms_perm_cache.mjs`、`logs/41-probe-terms-perm-cache.console`、`terms_perm_cache_report.json`（42 项：41 通过 / 1 观察 O-06-02）；`probe_extra.mjs`、`logs/43-probe-extra.console`、`extra_report.json`（E-14 2/2）；`defect_06_01.mjs`、`logs/40b-defect-06-01.console`、`defect_06_01_report.json`、`logs/defect-06-01.txt`
  - 前端独立探针：`probe_ui.mjs`、`logs/42-probe-ui.console`、`ui_report.json`（42/42 + 视觉/运行审计）、`screens/` 16 张（`06-admin-pages/editor/preview/nav/theme/shop/terms/consents/states/403.png`、`06-mp-home/shop/login/reconsent/terms/order-gate.png`）
  - 套件独立复跑：`logs/20-cargo-test.log`（`cargo test --workspace` 405/405）、`logs/26-cargo-fmt.log`、`logs/27-cargo-clippy.log`、`logs/21-npm-lint.log`、`logs/22-npm-typecheck.log`、`logs/23-npm-test.log`（105/105）、`logs/24-npm-build.log`、`logs/25-e2e-verify.log`、`logs/25b-e2e-results.json`（129/129，`fontViolations=[]`）
- **阻断项清单**：**无**。D-06-01（中危）已由 `main = adb81de` 修复并经 06.8 定向复验 3/3 通过关闭；O-06-01..05 为观察项不阻断（口径见 `PROJECT.md`）。**结论：06 店铺装修模块独立验收通过（无阻断项；未测项与边界见上）。**

## 06.8 D-06-01 定向复验（2026-12-25，main `adb81de`）

- **范围**：仅按首轮原复现路径定向复验 D-06-01 修复与两条新增回归用例，不重跑全量 e2e / UI 探针 / 全量 `cargo test --workspace`（按 CTO 要求）；首轮全量结果与证据保留于 06.1–06.7。复验对象 `main = adb81de`（代码修复 `adb81de`；`6467e2d` 不在本地对象库，验收文档 06 小节内容已含于 `adb81de` 快照）。重新 `cargo build --bin shop-api --bin migrate`（`/home/trae/qa06-target`）；全新隔离库 `hope_qa06`（PostgreSQL 17.12 重新初始化，`/tmp/qa06-pgdata`，端口 55438，迁移/应用账号分离，10 条迁移成功）、种子超管、`seed-demo` 31 商品与 8 张素材、自写 OSS/10 营销/RESP 替身、`shop-api` + admin-web + 小程序预览。
- **结论：定向复验 3/3 通过；D-06-01 关闭；06 店铺装修模块独立验收结论更新为通过（无阻断项）。** 探针：`defect_06_01.mjs`，结果 `defect_06_01_reverify_report.json`、`logs/51-defect-06-01-reverify.console`、`logs/defect-06-01-reverify.txt`。

| 复验项 | 结果 | 独立实测证据（main `adb81de`） |
| --- | --- | --- |
| 1A. 回滚到引用旧素材的版本：`ref_count` 与 `asset_reference` 恢复、05 删除 409 `ASSET_IN_USE` | 通过 | `D-06-01-SCENARIO-1A-ROLLBACK-REREGISTERS-REF`：上传素材 X（ref 0）→ 发布 v1（ref 1）→ 草稿清空发布 v2（ref 0）→ `rollback {version_no:1}` 返回 200 生成 v3（`block_count=1`，线上 `/api/page/{id}` v3 轮播引用 X）；回滚后 X `ref_count=1`、`asset_reference` 1 行 `["decoration","page",{page_id},"b0.img0"]`；`DELETE /admin/assets/{X}` → **409 `ASSET_IN_USE`**（`details.ref_count=1`，references 指向 `decoration/page/{page_id}/b0.img0`） |
| 1B. 再回滚到不再引用该素材的版本：引用释放、05 删除 200 | 通过 | `D-06-01-SCENARIO-1B-RE-ROLLBACK-RELEASES-AND-DELETABLE`：继续 `rollback {version_no:2}` 返回 200 生成 v4，线上 v4 `blocks=[]`；X `ref_count=0`、`asset_reference` 0 行；`DELETE /admin/assets/{X}` → **200 `{"deleted":true}`** |
| 2. 回滚到引用已软删素材的版本：409 `ASSET_DELETED`，线上版本/内容/版本列表/草稿/事务均不变 | 通过 | `D-06-01-SCENARIO-2-DELETED-ASSET-ROLLBACK-409-NO-CHANGE`：素材 Y：发布 v1(Y) → v2(无 Y，ref 0) → 05 删除 Y 200（status=deleted）→ `rollback {version_no:1}` → **409 `ASSET_DELETED`**（message=素材已删除）；回滚前后 `micro_page` 行完全一致 `["published",{version_id},2,2,"f","[]"]`（`published_version_no=2`、`version` 计数未增、`has_unpublished=f`、`draft_json=[]`）、`/api/page/{id}` 仍 200 v2 `blocks=[]`（不引用 Y）、`page_version` 列表 `["1","2"]→["1","2"]`、`page_block` 0→0、Y `asset_reference` 0→0（事务回滚无副作用） |
| 3. 两条新增回归用例存在且单独运行通过 | 通过 | `cargo test -p shop-api --test decoration_tests -- --list` 列出 45 项且含两条：`dec_d_06_01_rollback_reregisters_asset_ref_and_blocks_delete`、`dec_d_06_01_rollback_to_version_with_deleted_asset_conflict`；各自 `--exact` 单独运行均 `1 passed; 0 failed`（44 filtered out，0.54s / 0.51s）（`logs/53-regression-tests.log`）；`cargo fmt --all -- --check` 通过（`logs/52-cargo-fmt-adb81de.log`） |

- **备注**：代码修复与首轮建议一致（`old_refs = 草稿 ∪ 当前线上`，不再并入 `target_blocks`，见 [service.rs](crates/infra/src/decoration/service.rs#L1211-L1219)）；TECH §15.7 已记录失效引用口径（回滚不重跑商品/分类业务校验，仅 05 素材做存在性/未软删校验并在失败时拒绝回滚）。O-06-01..05 观察项按 `PROJECT.md` 口径保留不改代码（不阻断）。本轮未重跑全量 e2e / UI 探针 / 全量 `cargo test`；首轮结果保留于 06.4 与 `logs/25-e2e-verify.log`、`logs/20-cargo-test.log`。未改产品代码、迁移与冻结文档，未触碰 1224/1221，未发布，仅更新本文件。**结论：D-06-01 关闭；06 店铺装修模块独立验收通过（无阻断项）。**
- **证据路径（定向复验）**：`/home/trae/qa06-evidence/`：`defect_06_01.mjs`（按复验更新）、`defect_06_01_reverify_report.json`（3/3 通过）、`logs/51-defect-06-01-reverify.console`、`logs/defect-06-01-reverify.txt`、`logs/50-cargo-build-adb81de.log`、`logs/52-cargo-fmt-adb81de.log`、`logs/53-regression-tests.log`（45 项含 2 条回归，各自 1 passed）。

---

# 10 营销模块独立验收（首轮 2026-12-25 main `061c39e`；定向复验 2026-12-25 main `fa3ff25`）

## 10.0 结论（先写）

- **10 营销模块（后端 `b370177` + 前端 `061c39e`，`main = 061c39e`；复验对象 `main = fa3ff25`）独立验收结论：通过（无阻断项）。** 首轮在 `main = 061c39e` 发现 1 项高危阻断缺陷 D-10-01 与 1 项观察项 O-10-01；开发于 `main = fa3ff25` 修复（迁移 `20261225210000` 放宽 `ck_coupon_instance_used` 允许 `expired` 保留 `used_order_no/used_at`；社区配图/选图器改类选择器）后，本轮按原复现路径**定向复验 13/13 通过**，D-10-01 与 O-10-01 均已关闭（详见 10.7）。首轮与复验均在本机全新隔离库独立实测（全新库、迁移/应用账号分离、独立构建 `shop-api`/`migrate`、`MARKETING_ADAPTER=internal` 走进程内真实 10 网关、自写 OSS 替身与自写探针），不采信开发自检结论；未改产品代码、迁移与冻结文档，未发布，未触碰 1224/1221，仅原位更新本文件。规格 `docs/product/product-10-requirements.md` v0.5 与设计稿、TECH.md §16。`b370177` 不在本仓库对象库，首轮内容以 `main = 061c39e` 为准。
- 规格 §8 断言：**正常 16/16 通过；异常与边界 23/23 通过**（逐条见 10.2）。§10 已确认口径 **Q-04（及 §1.4 / MKT-BR-CPN-06 / TECH §16.4#5）首轮实测失败 → D-10-01**（已使用券退款时已过期，`internal_refund` 置 `expired` 未清空使用字段，违反原 `ck_coupon_instance_used` 返回 500 并整笔回滚，真实 03 售后重试 3 次失败告警、订单退款成功但 10 侧积分/成长值未扣回、无 `marketing_refund`）；**`main = fa3ff25` 修复后定向复验通过**（10.7 `RV-D1-1..4`、`RV-D2`、`RV-D03-1..3`）：200、`coupon_returned=false`、券 `expired` 且保留 `used_order_no/used_at`、积分/成长值扣回、`marketing_refund` 落库、同单号重放幂等；迁移 `20261225210000` up→down→up 可逆。
- 独立探针结果：首轮后端探针 **143/143 通过**（`probe_backend.mjs`）；补充探针 **8/9 通过**（唯一失败 = D-10-01 最小复现 `X-EXPIRED-NO-RETURN`）；UI 探针 **40/40 通过**（字号违规 0、emoji 0、横向溢出 0（O-10-01 图片标签选择器除外）、pageerror 0；console error 4 条均为刻意触发的 409 或探针注入 503）；D-10-01 真实 03 链路最小复现 1/1 命中。**定向复验（`main = fa3ff25`）`reverify_10.mjs` 13/13 通过**：`RV-D1-1..4`（过期券全额退款/落库/重放/超额）、`RV-D2`（过期券分两笔部分退款 30+60）、`RV-REG`（未过期退款仍退券）、`RV-D03-1..3`（真实 03 售后全链路 + 重放 + 超额）、`RV-O1..O3`（375 预览详情/列表配图 101×100、选图器缩略图 104×88，均容器内不越界）、`RV-PAGEERR`；迁移 `20261225210000` up→down→up 可逆（`logs/43-migration-210000-reversible.txt`）；回归用例 `mkt_refund_expired_coupon_d10_01` 单独运行 `1 passed`（11 filtered）。
- 首轮独立复跑（`main = 061c39e`）：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 通过；`cargo test --workspace` **424/424 通过**（19 个测试目标，隔离库 `hope_qa10_test`）；`npm run lint`、`npm run typecheck`、`npm run build` 通过，`npm test` **117/117 通过**；`npm run test:e2e` **150/150 PASS**（既有 129 项零回退 + 10 营销 21 项；`fontViolations=[]`；console errors 6 条均为用例刻意触发的 409/403/404）。
- 观察项 O-10-01（低，预览限定）：小程序社区带图主题在 375 预览中图片按 800×800 原始尺寸渲染并被画布裁切——WXSS 使用标签选择器 `.mk-topic-imgs image` / `.mk-pick-item image`，预览把 `<image>` 映射为 `<img>` 后不命中；**`main = fa3ff25` 已改类选择器（`.mk-topic-imgs-img` / `.mk-pick-item-img` / `.mk-entry-ico-img`）并经 10.7 `RV-O1..O3` 复验关闭**（101×100 / 104×88、容器内不越界；真机仍未测）。（注：`PROJECT.md` 中另有编号同名的 O-10-01 `per_user_limit` 需求口径决策项，与本观察项为不同事项。）
- **未测**：真实微信开发者工具/真机、真实微信支付商户平台、真实 OSS、真实 Redis（未启动，连接拒绝降级路径）、外部独立部署的 10 HTTP 服务、压测/长稳/生产部署与发布、06 装修优惠券区块启用态端到端 UI（启用态过滤由 cargo test `mkt_decoration_gateway_auth_and_migration_reversible` 覆盖）。
- 本轮定向复验（`main = fa3ff25`）仅按原复现路径复验 D-10-01、O-10-01 与迁移可逆，未重跑全量 e2e / UI 探针 / 全量 `cargo test --workspace`（按 CTO 要求）；首轮全量结果见 10.1–10.6。

## 10.1 独立环境与可复现性

| 项 | 实测 |
| --- | --- |
| 数据库 | 全新隔离库 `hope_qa10`（PostgreSQL 17.12，数据目录 `/tmp/qa10-pgdata`，端口 55441）；迁移账号 `qa10_migrator` 与应用账号 `qa10_app` 分离：`has_schema_privilege('qa10_app','public','CREATE')=f`，应用账号 `CREATE TABLE` 被拒（permission denied），`TRUNCATE audit_log` 被拒，`operation_log` 回收 UPDATE/DELETE/TRUNCATE；另建 `hope_qa10_migtest`（10 迁移 down/up 可逆）与 `hope_qa10_test`（`cargo test --workspace`） |
| 迁移 | 独立构建 `migrate` + 独立 `MIGRATION_DATABASE_URL` 执行：`_sqlx_migrations` **11 条全部成功**（含 `20261225200000`）；10 营销 18 张表 + 4 触发器 + 种子 4 等级 / `point_rule.ratio_tenths=10`；`hope_qa10_migtest` 上 `20261225200000` down（18 张表 → 0，`"user"`/`orders` 保留）→ up（18 张表、4 等级、1 规则、`member_level` 自增下一值 101）成功（`logs/15-migration-reversible.txt`） |
| 后端 | 独立构建 `cargo build --bin shop-api --bin migrate`（目标目录 `/home/trae/qa10-target`，rustc 1.96.0 / gcc-14）；`shop-api` 绑定 `127.0.0.1:8080`：`DATABASE_URL` 为应用账号、`APP_ENV=development`、`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、**`MARKETING_ADAPTER=internal`（进程内真实 10 网关）**、`COMMISSION_ADAPTER=mock`、`DISTRIBUTION_WECHAT_ADAPTER=mock`、`SERVICE_API_TOKEN=qa10-service-token`、`OSS_*` 指向自写本地 OSS 替身（19030） |
| 前端 | `npm ci`（230 包）；admin-web Vite `127.0.0.1:5173`、小程序预览 `127.0.0.1:5174`；Chrome headless `/opt/google/chrome/chrome`，后台 1440×960，小程序 `#preview-phone` 375×812（WXML/WXSS/浏览器 TS 预览，`<image>` 映射 `<img>`，**非微信开发者工具/真机**） |
| 前置数据 | `seed_admin.py` 写入超管 `13800000001/AdminPass1`（真实登录 200）；`node e2e/seed-demo.mjs` 写入 31 商品与分类；自写 `seed_assets.mjs` 经真实 05 上传流程写入 8 张 800×800 PNG |

## 10.2 §8 验收断言逐条结果

独立后端探针：`probe_backend.mjs` → `backend_report.json`、`logs/30-probe-backend.console`（143 项，143 通过）；补充探针：`probe_extra.mjs` → `extra_report.json`、`logs/32-probe-extra.console`（9 项，首轮 8 通过，唯一失败 = D-10-01）；UI 探针：`probe_ui.mjs` → `ui_report.json`、`logs/31-probe-ui.console`（40 项，40 通过）；**定向复验：`reverify_10.mjs` → `reverify_10_report.json`、`logs/44-reverify-10.console`（13 项，13 通过）**。注：§10 Q-04 过期原券退款首轮失败（D-10-01），`main = fa3ff25` 修复后已通过 10.7 复验（`RV-D1-*`、`RV-D2`、`RV-D03-*`）。

### 10.2.1 正常路径（16 条）

| ID | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| MKT-N-01 | 通过 | `QP-N01`：金卡夹具（`growth_account.level_id=3,balance=2000`）quote 100 元 + 满 100 减 10 → 会员折扣 1000 / 券 1000 / 实付 8000；`QP-Q02` 门槛按原价；`CH-19` 真实 03 下单金卡 9 折（10000−1000=9000）；e2e `MKT-N-01/06/N-02`（真实 10 网关券链路） |
| MKT-N-02 | 通过 | `CH-04`：真实支付回调后 `marketing_order` `pay_amount=9000, points_awarded=90, growth_awarded=90` 且 03 `orders.point_awarded=90`；`point_ledger` 幂等键 `point:{order_no}` 1 条；`X-NOTIFY-REPLAY2` 100 元返 100 分 |
| MKT-N-03 | 通过 | `EX-N03`+`EX-N03-2`：积分 500 兑换 300 分券 → 扣 300 剩 200、库存 5→4、兑换单 completed、券入我的券、`coupon_grant channel=exchange/operator=system`、`point_ledger exchange\|EX…`；e2e `MKT-N-03/E-04/E-23` |
| MKT-N-04 | 通过 | `EX-N04`：积分 500 兑换 200 分实物 → 扣 200 剩 300、库存 5→4、兑换单 completed、`goods_type=goods` |
| MKT-N-05 | 通过 | `CM-N05`：后台通过后列表与详情公开、`reject_reason=NULL`、`audit_log approve\|pending\|approved`（含 operator_id）；e2e `MKT-N-05/N-12` |
| MKT-N-06 | 通过 | `CH-01/CH-02/CH-05`：真实 03 下单 100 元用 10 元券实付 9000、`marketing_quote` 幂等键 `quote:{order_no}`、支付核销 `coupon_instance.used` 且 `used_order_no=订单号`；重复用券 `CH-07` 409；e2e |
| MKT-N-07 | 通过 | `CH-10`（退款退券：`unused`、清空 `used_order_no/used_at`、`valid_to` 与领券时一致）、`CH-16`（真实 03 售后全额退款后券退回未使用且有效期不变）；`X-RETURN-REUSE` 退回后可再次使用；e2e `MKT-N-07/E-13` |
| MKT-N-08 | 通过 | `CP-12`：领取后 7 天券 `valid_to−valid_from=7d`；第 7 天末（`valid_to=now+1min`）quote 200 实付 800；第 8 天（`valid_to=now−1s`）409 `COUPON_EXPIRED`；e2e 7 天边界 |
| MKT-N-09 | 通过 | `AD-N09`+`UI-MP-ADS`+e2e：更高优先未到时段/失效目标被跳过，展示时段内有效最高优先广告；`ad_display(user_id,display_date=北京时间当日,ad_id)` 占用；关闭后当天重进不弹 |
| MKT-N-10 | 通过 | `CH-17`：真实 03 支付 480 元→成长值 480（普通会员），再支付 30 元→510 升级银卡会员，流水 2 条（`balance_after 480→510`、`level_before 普通会员→level_after 银卡会员`），`"user".level_value=2/level_name=银卡会员`，下一级金卡 `points_needed=1490`；e2e |
| MKT-N-11 | 通过 | `QP-N11`：参与 100 元 + 不参与 50 元，金卡 → 折扣 1000、实付 14000；`CH-19`：真实 03 下单标记不参与商品原价 10000，参与商品 9 折实付 9000 |
| MKT-N-12 | 通过 | `CM-N12`：评论 pending 时他人/主题作者不可见，后台通过后主题详情公开展示；e2e `MKT-N-05/N-12` |
| MKT-N-13 | 通过 | `QP-N13`：金卡 5 元→4.5 元用 10 元券 → 实付 1 分、`coupon_discount=449`、不找零；`X-ONE-CENT-REAL`：真实 03 下单 5 元商品用 10 元券实付 1 分并可支付成功（不生成 0 元单） |
| MKT-N-14 | 通过 | `EX-N14`：积分 100 兑换 100 分 → 扣至 0 成功 |
| MKT-N-15 | 通过 | `CH-18`：支付 2000 元成长值 2000（金卡）→ 退款 200 元 → 成长值 1800 降为银卡，退款流水 `source=refund, change_value=-200, balance_after=1800, level_before 金卡会员, level_after 银卡会员, order_no`；e2e |
| MKT-N-16 | 通过 | `CM-N16`+`X-RAW-RESUBMIT`：拒绝后修改重提与原样重提均生成新 pending（`resubmit_of=旧 ID`、不自动通过、命中词仍记录），旧记录保持 rejected 且理由保留，审核日志 `resubmit\|rejected\|pending`；e2e |

### 10.2.2 异常与边界（23 条）

| ID | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| MKT-E-01 | 通过 | `QP-E01`：多张券 409 `COUPON_STACK_FORBIDDEN`，`details.kept_coupon_instance_id` 保留首张、`rejected_coupon_instance_ids=[第二张]` |
| MKT-E-02 | 通过 | `QP-E02`：过期券 quote 409 `COUPON_EXPIRED` 且惰性落库 `expired`；`QP-NOTSTART` 未到生效 409 `COUPON_NOT_STARTED` |
| MKT-E-03 | 通过 | `CH-07`：已用券再次下单 409 `COUPON_USED`、不建单不锁库（库存不变）；e2e 03 `BUY-07/E-21` |
| MKT-E-04 | 通过 | `EX-E04`：积分 100 兑换 300 分 409 `POINTS_INSUFFICIENT`，不生成兑换单/积分流水，库存与余额不变；e2e |
| MKT-E-05 | 通过 | `EX-E05`：库存 1 两人并发 → 1 成功 1 个 409 `EXCHANGE_STOCK_INSUFFICIENT`，库存 0，仅扣一份积分与 1 单 |
| MKT-E-06 | 通过 | `EX-E06`：积分 300 并发两次兑换 300 → 1 成功 1 个 409 `POINTS_INSUFFICIENT`，余额 0 不为负、库存只扣 1、1 单 |
| MKT-E-07 | 通过 | `CH-08` + `X-NOTIFY-REPLAY` + `X-NOTIFY-REPLAY2`：真实通知同 `transaction_id` 重放 3 次均 200，支付记录/成长流水/积分流水/`marketing_order` 各 1 条；`internal paid` 重放 `idempotent=true`，不同实付 409 `IDEMPOTENCY_CONFLICT` |
| MKT-E-08 | 通过 | `CH-09/11/12/13`：实付 90 元返 90 分/成长 90；退 30 元扣 30，退余 60 元补足至 90；累计不超过原值；`X-DEBIT-TO-ZERO` 已消费积分仅余 50 时退全额实扣 50、余额 0 不为负、`marketing_order.points_reversed=50` |
| MKT-E-09 | 通过 | `CM-E09`：拒绝空/空白/超 200 字/缺失理由均 400；`UI-COMMUNITY` 空理由本地拦截并提示；e2e |
| MKT-E-10 | 通过 | `CM-E10`：待审主题他人列表 0 条、详情 404 `TOPIC_NOT_FOUND`；作者详情/我的主题/作者列表可见（含命中词）；e2e |
| MKT-E-11 | 通过 | `CP-15`：仅有 `marketing:read+config` 账号发券 403 `FORBIDDEN`，实例数不变，`operation_log module=marketing/actor_id/action=coupon.grant/result=0/error_code=FORBIDDEN` 落库；e2e `MKT-E-11` |
| MKT-E-12 | 通过 | `QP-E12`：门槛 100 商品 99 → 409 `COUPON_THRESHOLD`（`details.threshold=10000,item_amount=9900`）；e2e 03 下单页真实选券门槛不足 409 不建单不锁库 |
| MKT-E-13 | 通过 | `CH-12`：同退款单号重放 `idempotent=true` 且 `coupon_returned=true` 与首次一致，券不重复退回；`CH-16`：全额退款后新退款单号 409 `REFUND_EXCEEDS_PAID` 不再退券；e2e |
| MKT-E-14 | 通过 | `AD-E14`+`UI-MP-ADS`+e2e：关闭后 `closed_at` 保留首次时间、当天再次拉取 `ad=null`、重进首页不弹 |
| MKT-E-15 | 通过 | `AD-E15`+`X-AD-CAT-DISABLED`+e2e：目标商品下架/失效 ID/分类停用均跳过该广告；全失效 `ad=null` 且不写 `ad_display` 不占名额 |
| MKT-E-16 | 通过 | `LV-02`：重复阈值 409 `LEVEL_THRESHOLD_DUPLICATE`；`LV-03` 重名 409 `LEVEL_NAME_DUPLICATE`；`UI-LV` 弹层提示并保留表单；e2e |
| MKT-E-17 | 通过 | `LV-04`：折扣率 11000 400 `VALIDATION_ERROR`；`UI-LV` 110% 本地字段错误拦截；e2e |
| MKT-E-18 | 通过 | `CM-E18`：已通过主题隐藏后他人/作者列表与详情均不可见（404）、我的主题不含 hidden、不可评论 404、`audit_log hide\|approved\|hidden`；`UI-COMMUNITY` 已通过列表可隐藏；e2e |
| MKT-E-19 | 通过 | `CM-N16`/`CM-RESUB-INVALID`/`X-RAW-RESUBMIT`：已拒绝主题原样或修改重提均生成新 pending（不自动通过），旧记录 rejected + 理由保留，非法重提 409 `TOPIC_NOT_REJECTED`；e2e |
| MKT-E-20 | 通过 | `CP-06`：总量 1、12 人并发领券仅 1 成功 11 个 409，`issued_qty=1` 实例 1 发放记录 1；`CP-07` 领完后 `sold_out/remaining=0` 继续领 409 `COUPON_SOLD_OUT`；`CP-08` 同人 10 并发限领 1 仅 1 成功 9 个 409 `COUPON_LIMIT_EXCEEDED`、`coupon_claim_counter=1`；`CP-09` 限领 2 顺序第 3 次 409；e2e |
| MKT-E-21 | 通过 | `CP-13`：同一张券两订单并发核销（`internal paid` 并发）1 成功 1 个 409 `COUPON_USED`，券绑定胜单 `used_order_no`，败单 `marketing_order`/成长流水/积分流水均 0 条；`CP-14` 败单重试仍 409 无半成品 |
| MKT-E-22 | 通过 | `QP-E22`：折后 1 分用 10 元券 → 实付 1 分、券抵扣 0（不找零）；`X-ONE-CENT-REAL`：折后 5 元用 10 元券实付 1 分真实下单/支付成功，无 0 元支付单 |
| MKT-E-23 | 通过 | `EX-E23`：撤销已完成兑换 409 `EXCHANGE_FINAL`，积分/库存/兑换单不变；不存在/他人兑换单 404 `EXCHANGE_NOT_FOUND`；e2e |

## 10.3 重点必测核对（任务清单）

| 要点 | 结果 | 证据 |
| --- | --- | --- |
| 03→10 真实网关全链路：真实 10 网关（`MARKETING_ADAPTER=internal`）quote、支付核销、全额/部分退款退券与积分扣回（含 Q-04 过期原券退款），幂等键与订单号一致 | 通过 | `CH-01..CH-16`：`marketing_quote.idempotency_key=quote:{order_no}`、`marketing_order=paid:{order_no}`、`marketing_refund=refund:{refund_no}`；真实 mock 支付回调走 `/mp/payments/wechat/notify` 验签入账；部分退款两次按比例扣回与全额补足（`CH-09/11/12/13`）、全额售后退款退券（`CH-16`）、真实 03 金卡折扣/不参与折扣/成长升级/退款降级（`CH-17..CH-19`）；`X-NOTIFY-REPLAY*` 同 transaction_id 重放 3 次；复验 `RV-D1-1..4`/`RV-D2`/`RV-D03-1..3`（过期券全额/部分退款、重放幂等、真实 03 售后）；e2e 真实 10 券下单→支付→退款全链路 |
| 券并发：超发、同人并发领取、同券并发核销由数据库约束兜底 | 通过 | 条件更新与唯一约束由 DDL 兜底：`MIG-07/08`（`uk_coupon_use` 为 `(used_order_no) WHERE used_order_no IS NOT NULL` 部分唯一）、`MIG-09`（`ad_display` 主键）、`MIG-10`（`ck_coupon_issued_range` 等 7 项 CHECK）；`CP-06`（并发超发）、`CP-08`（同人并发）、`CP-13/14`（同券并发核销）、`X-EX-COUPON-CONC`（同人并发兑换限领券）；数据库计数复核 `issued_qty/claimed_qty/used_order_no` |
| 积分：兑换扣减与失败回滚、并发兑换、规则变更影响 | 通过 | `EX-N03/N04/N14`；整单回滚 `EX-E04`、`EX-RB1`（券发完 409 `COUPON_SOLD_OUT`）、`EX-RB2`（模板停用 409 `COUPON_TEMPLATE_UNAVAILABLE`）、`EX-RB3`（达限领 409 `COUPON_LIMIT_EXCEEDED`）库存/发放量/积分/兑换单均回滚；并发 `EX-E05`/`EX-E06`/`X-EX-COUPON-CONC`；规则变更 `EX-RULE`（0.5→50、2.0→200、0→0 不写流水，历史订单不变）；`X-DEBIT-TO-ZERO` 退款扣至 0；兑换幂等/跨用户冲突 `EX-IDEM` |
| 会员等级：升级、退款降级、成长值流水口径 | 通过 | `CH-17` 480→510 升银卡、`CH-18` 2000→1800 降银卡、`CH-06/11/13` 成长值随支付/退款变动；流水字段 `source/order_no/change_value/balance_after/level_before/level_after/idempotency_key` 与 `GET /api/member/growth-ledger` 分页（`MISC-03`）；`growth_ledger` 只追加（`MIG-06/06b`：TRUNCATE/UPDATE/DELETE 均被触发器拒绝且数据不变）；`uk_growth_idem` 幂等；`MC-01/02` 会员中心；`LV-01..12` 等级 CRUD/唯一约束/操作日志；等级停用回退最低启用等级（`QP-LVDIS`） |
| 弹窗广告：时段、优先级、自然日一次、失效目标、启停 | 通过 | `AD-01..05`、`AD-N09`、`AD-E14`、`AD-DAY`（8 并发仅 1 次返回、`ad_display` 1 行；昨日记录不阻塞今日）、`AD-E15`、`AD-404`、`X-AD-CAT-DISABLED`（分类停用跳过）；素材引用 `AD-02/03/05`（+1、05 删除 409 `ASSET_IN_USE`、更换素材引用转移）；`UI-MP-ADS` 真实 375 弹窗展示/关闭/重进不弹 |
| 社区：先审后发、拒绝重提、评论审核、命中词、权限四态 | 通过 | `CM-01..CM-OPLOG`、`CM-STATE`、`CM-404`、`CM-C1/C2`、`CM-E09/E10/E18`、`CM-N05/N12/N16`、`X-RAW-RESUBMIT`；四态：pending 仅作者、approved 公开、rejected 仅作者（含理由）、hidden 所有人不可见；命中词 `["违禁词","加微信"]` 不自动拒绝并高亮；审核日志只追加（`MIG-06/06b`）；评论先审后发、拒绝需理由、隐藏后不可见；`UI-COMMUNITY`/`UI-MP-COMMUNITY` |
| 权限矩阵 `marketing:read/config/coupon/community`、后台/C 端/内部令牌隔离、对象级越权 | 通过 | `PERM-01`（11 读接口 reader 200 / 无权限 403）、`PERM-02`（无令牌/伪造头/C 令牌/内部令牌 401）、`PERM-03`（11 类写操作权限矩阵，交叉与只读 403）、`PERM-04`（失败操作日志含 `coupon.grant/level.create/ad.create/community.approve` 等）、`PERM-05`（14 类成功写日志，前后值完整）、`PERM-06`（9 个 C 端接口对无/后台/内部/伪造令牌 401）、`PERM-07`（内部 quote/paid/refund 仅认 `x-service-token`）；对象级：`QP-IDOR`（他人券 404）、`QP-USER`/`CH-15`（用户/归属不一致）、`EX-IDEM`/`EX-E23`（他人兑换单 404）、`CM-E10`/`CM-N16`（他人待审/重提 404）、`CP-15`、`UI-PERM`（只读隐藏操作按钮、无读进 403 页） |
| 前端：后台 8 入口关键交互与 403/409、空/加载/失败重试；小程序会员中心、积分兑换、领券与用券、弹窗、社区；字号阶梯/emoji/横向溢出 | 通过（O-10-01 预览图片除外） | 后台：`UI-ADMIN-ENTRIES` 8 入口 + 边界页 1440×960 渲染与 `VIS-admin-*` 9 页视觉审计；交互 `UI-LV`（新增/编辑/409/400）、`UI-PT`、`UI-GOODS`（新建/下架/空态/刷新失败保留重试/首屏失败重试/加载骨架）、`UI-EX-DETAIL`/`UI-EX-EMPTY`、`UI-CPN`（0 元拦截/发放空校验/成功/重复 409/启停）、`UI-GRANTS`、`UI-ADS`（非法跳转/创建/启停）、`UI-COMMUNITY`（命中高亮/空理由/拒绝/隐藏）、`UI-PERM`（只读/403）；小程序：`UI-MP-ADS`、`UI-MP-MEMBER`（成功/错误重试/加载骨架）、`UI-MP-MALL`（余额/差额禁用/兑换成功页/记录/故障重试）、`UI-MP-COUPONS`（已抢完禁用/领取/已达限领/我的券分栏与空态）、`UI-MP-COMMUNITY`（待审仅自己/发主题含敏感词/命中文案/被拒理由/重提/通过后评论待审/故障重试）；`VIS-mp-*` 字号阶梯与 emoji 0、pageerror 0；O-10-01 见 10.5 |
| 未实现项（黑名单、等级限领、独立限时活动、券作废、敏感词配置）不得出现伪造入口 | 通过 | `UNIMPL-01`：11 条猜测路由全 404（`/admin/marketing/blacklist`、`/sensitive-words`、`/activities`、`/coupons/{id}/void`、`/api/coupons/{id}/void`、`/api/community/reports`、`/like` 等），无黑名单/敏感词/活动/举报表，券模板无等级限领字段；`CP-16` 管理端/C 端作废路由 404；`UI-UNOPENED`：9 个后台页无黑名单/作废/限时活动/敏感词配置等按钮，仅边界页 6 行「未开放」说明（黑名单、按会员等级限制领券、独立限时活动玩法、券作废入口、敏感词后台配置、广告曝光/点击统计） |
| 独立复跑 `npm run test:e2e` 与 `cargo test --workspace` | 通过 | e2e **150/150 PASS**（`logs/26-e2e-verify.log`、`logs/26b-e2e-results.json`；既有 129 项零回退 + 10 新增 21 项）；`cargo test --workspace` **424/424**（`logs/21-cargo-test.log`；含 `marketing_tests` 11 项 + `shop-domain::marketing` 6 项）；`cargo fmt`/`clippy` 通过；npm lint/typecheck/build 通过、`npm test` **117/117** |

## 10.4 前端验收（独立复跑 + 独立 UI 探针）

- **`npm run test:e2e` 独立复核：150/150 PASS**（`ALL E2E PASSED: 150 checks`；既有 129 项零回退 + 10 营销 21 项；`fontViolations=[]`；`consoleErrors=6` 均为用例刻意触发的 409/403/404）。环境：`E2E_SERVICE_TOKEN=qa10-service-token`、`E2E_DATABASE_URL` 指向全新隔离库 `hope_qa10`、后端 `MARKETING_ADAPTER=internal`（进程内真实 10 网关）、`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、自写 OSS 替身。结果：`logs/26-e2e-verify.log`、`logs/26b-e2e-results.json`。
- **独立 UI 探针：40/40 PASS**（`probe_ui.mjs`、`ui_report.json`、`logs/31-probe-ui.console`、`screens/` 26 张）：
  - 后台 1440×960：真实登录表单登录；8 入口 + 边界说明全部渲染、`body.scrollWidth=1440`、子导航存在、9 页视觉审计（字号阶梯全为站内阶梯 34/28/22/17/15/13/12/11/9.5/9，emoji 0，横向溢出 0）；等级新增（88%→8.8 折）/重复阈值 409 弹层保留/110% 本地拦截/编辑 77%→7.7 折；积分规则 0.5 保存回显、1.25 本地拦截且保存禁用、恢复 1.0；兑换商品新建/下架、筛选空态与重置、刷新失败保留 19 行原列表并重试恢复、首屏失败态重试、真实加载骨架（`table-loading`）；兑换记录详情弹层、空筛选态；优惠券面额 0 拦截、发放空输入拦截、成功 1 张、重复发放 409 `COUPON_LIMIT_EXCEEDED` 提示、停用/启用；发放与领取渠道筛选与定向发放弹层（未选模板禁用）；广告非法跳转拦截、新建回填 05 图片、启停；社区命中词标黄/详情 `mark` 与侧栏、拒绝空理由本地拦截、填写后已拒绝且审核日志留痕、已通过主题隐藏；只读角色隐藏新增/编辑/启停/发放/审核并显示「只读」；无 `marketing:read` 进入 403 页展示缺失权限码。
  - 小程序 375×812 预览（`#preview-phone` 实测 375×812）：首页弹窗跳过失效高优先、展示有效主广告标题/05 图片、关闭后重进不弹；会员中心（普通会员/500 分/下一级银卡/4 入口）、故障注入错误态→重试恢复、真实加载骨架、成长值流水分页可达；积分商城显示 500 分、高价商品禁用并提示「还差 500 分」、兑换 300 分券成功页展示消耗 300/剩余 200/券有效期与「去我的券」、兑换记录出现、故障注入重试恢复；领券中心已抢完券禁用、领取成功提示、按钮转「已达限领」禁用、我的券未使用 4 张含「去使用」、已过期分栏空态；社区列表展示已通过主题与本人待审/被拒（他人不可见待审）、发主题选 05 素材落待审并提示「命中敏感词『加微信』，已转人工复核」且不可评论、被拒理由可见并修改重提生成新 pending、通过后可评论并提示「评论已提交（待审核）」、故障注入重试恢复；全部页面字号阶梯违规 0、emoji 0、pageerror 0、横向溢出 0（O-10-01 图片标签选择器除外，见 10.5）。
- 模拟与真机区分：小程序为 375 浏览器 WXML/WXSS/TS 预览（`<image>` 映射 `<img>`，`wxShim`），登录与支付为 mock 适配器/本地协议回调，**非微信开发者工具/真机**。

## 10.5 缺陷与观察项

| 编号 | 级别 | 是否阻断 | 摘要 |
| --- | --- | --- | --- |
| D-10-01 | 高 | 首轮阻断；**已关闭（10.7 复验）** | 已使用券在退款时已过期：`internal_refund` 过期分支 `UPDATE coupon_instance SET status='expired'` 未清空 `used_order_no/used_at`，违反原 CHECK `ck_coupon_instance_used` → 10 refund 500 `INTERNAL_ERROR` 且整笔回滚；真实 03 订单退款成功但 10 侧积分/成长值未扣回、无 `marketing_refund`；违反 Q-04 / MKT-BR-CPN-06 / TECH §16.4#5。**修复（`main = fa3ff25`）：新增迁移 `20261225210000` 放宽约束允许 `expired` 保留使用字段；复验 13/13 通过后关闭** |
| O-10-01 | 观察（低） | 否（**已关闭 10.7 复验**） | 小程序 375 预览中 `<image>` 被映射为 `<img>`，WXSS 标签选择器 `.mk-topic-imgs image` / `.mk-pick-item image` 不命中导致社区配图按 800×800 原始尺寸渲染并被画布裁切；**`main = fa3ff25` 已增类选择器 `.mk-topic-imgs-img` / `.mk-pick-item-img` / `.mk-entry-ico-img`，375 预览复验按容器缩放（101×100、104×88）不越界**（真机仍未测） |

**D-10-01（高，阻断）过期原券退款导致 10 refund 500、退款副作用全丢失**
- 位置：[contract.rs](crates/infra/src/marketing/contract.rs#L815-L843)（`internal_refund` 退券分支：先 `UPDATE coupon_instance SET status = 'expired', updated_at = $4 WHERE ... status='used' AND used_order_no=$3 AND valid_to < $4`，未清空 `used_order_no/used_at`）；约束定义 [20261225200000_create_marketing_module.up.sql](migrations/20261225200000_create_marketing_module.up.sql#L123-L126)：`ck_coupon_instance_used CHECK ((status='used' AND used_order_no IS NOT NULL AND used_at IS NOT NULL) OR (status<>'used' AND used_order_no IS NULL AND used_at IS NULL))`。
- 复现（`probe_extra.mjs` → `X-EXPIRED-NO-RETURN`；`defect_10_01.mjs` → `defect_10_01_report.json`、`logs/33-defect-10-01.console`）：
  1. 直接契约：用户领 10 元券 → quote+paid 10 元商品实付 9000 → 将券 `valid_from=now-8d, valid_to=now-1h`（模拟领取后 7 天券在退款前已过期，或固定日期券到期后发起退款）→ `POST /internal/marketing/refund` → **500 `{"code":"INTERNAL_ERROR","message":"数据库操作失败"}`**；shop-api 日志 `new row for relation "coupon_instance" violates check constraint "ck_coupon_instance_used"`；券状态仍 `used`、`used_order_no=QXEXPCUP-…`；积分/成长值/退款记录均未变化（事务回滚）。（`probe_extra.mjs` 该项在 3 个 tag 上均稳定复现。）
  2. 真实 03 链路（`defect_10_01.mjs`，`orders` 商品 100 元、10 元券实付 9000、支付成功积分 90/成长值 90、发货+确认收货、SQL 置券过期、申请全额退款售后、后台同意）：`POST /admin/after-sales/{id}/approve` **200**、售后 `completed`、`refund` 表 1 条 `success`、订单 `refunded`/`refunded_amount=9000`；但日志连续 3 次 `marketing database error … ck_coupon_instance_used` + 告警 `kind=marketing_refund_failed`；最终 `coupon_instance=used|HP2026122500000049|used_at=true`、会员中心 `growth_value=90, points_balance=90`（未扣回）、`marketing_order.refunded_amount=0/points_reversed=0/growth_reversed=0`、`marketing_refund` 0 条；后续重复调用同 refund_no/new refund_no 仍永久 500（券状态不变，无法自愈，只能人工修数）。
- 期望（Q-04 / §1.4 / MKT-BR-CPN-06 / TECH §16.4#5）：退款仍应成功 200，积分按比例扣回、成长值扣回、`marketing_refund` 落库且 `coupon_returned=false`；过期原券不可再使用并落库 `expired`。现状为 10 refund 500 且真实 03 下 10 侧副作用全部丢失（积分/成长值未扣回 = 权益泄漏；无退款营销记录 = 对账缺口；告警 3 次）。
- 影响与建议：仅命中「使用券的订单在退款时原券已过期」子集（固定日期券到期、领取后 N 天券第 N+1 天后退款），但退款为关键交易路径且失败时 03 静默继续，导致 10 账实不一致且无法自动补偿，故定为高危并阻断发布。建议在过期分支同步清空 `used_order_no/used_at`（`SET status='expired', used_order_no=NULL, used_at=NULL, updated_at=$4`，满足 `ck_coupon_instance_used` 与 `uk_coupon_use` 部分唯一）或调整约束口径；补充回归用例：过期券退款 200、`coupon_returned=false`、券状态 `expired`、积分/成长值正常扣回、`marketing_refund` 1 条、重放幂等；修复后按 `probe_extra.mjs`（`X-EXPIRED-NO-RETURN`）与 `defect_10_01.mjs` 原路径定向复验。
- 证据：`extra_report.json`（`X-EXPIRED-NO-RETURN`）、`logs/32-probe-extra.console`、`defect_10_01_report.json`、`logs/33-defect-10-01.console`、`logs/13-shop-api.log`（第 499–508 行 `ck_coupon_instance_used` / `marketing_refund_failed`）。

- **修复与复验关闭（`main = fa3ff25`）**：新增独立迁移 [20261225210000_relax_coupon_instance_expired_used_check.up.sql](migrations/20261225210000_relax_coupon_instance_expired_used_check.up.sql) / [down.sql](migrations/20261225210000_relax_coupon_instance_expired_used_check.down.sql)，将 `ck_coupon_instance_used` 放宽为「used 必有使用字段；`expired` 允许保留使用字段（未使用即过期时仍为空）；unused/voided 必须为空」，`internal_refund` 过期分支无需改 SQL 即可落 `expired` 并保留 `used_order_no/used_at` 审计痕迹；down 先清理 `expired` 行使用字段再恢复旧约束（可逆）。复验 13/13 通过（`RV-D1-1..4`、`RV-D2`、`RV-REG`、`RV-D03-1..3`），详见 10.7。**D-10-01 关闭。**

**O-10-01（观察，低）预览中 `<image>` 标签选择器不命中导致社区图片超尺寸**
- 位置：[marketing.wxss](miniprogram/src/styles/marketing.wxss#L79)（`.mk-topic-imgs image { width: 100%; height: 100px; … }`）、[marketing.wxss](miniprogram/src/styles/marketing.wxss#L96)（`.mk-pick-item image { width: 100%; height: 88px; }`）；预览映射 [wxml.ts](miniprogram/preview/wxml.ts#L182)（`image: 'img'` + `data-wxml-tag="image"`）。
- 实测（`chk_img2.mjs`、`screens/10-mp-community-img-preview.png`、`ui_report.json` observations）：375 预览社区详情带图主题时 `#mp-screen` 内 `<img data-wxml-tag="image" data-testid="detail-topic-image">` 计算尺寸 `800×800`、`right=1143`（相对画布 830），`.mk-topic-imgs` 网格宽 315 但高 800、`scrollWidth=800`、`overflow=visible`；`#mp-screen` 因 `overflow:hidden` 整体 `scrollWidth` 仍 375，视觉上图片右/下被裁切、布局被撑高。会员中心入口图标 `.mk-entry-ico image` 同类选择器但图标天然尺寸小未触发溢出；素材选择器缩略图 `.mk-pick-item image` 同类风险（未单独截图）。真机小程序 WXSS 支持标签选择器，预计正常（**未真机验证**）。建议改类选择器（如 `class="mk-topic-img"`）或预览兼容 `img[data-wxml-tag="image"]`。**修复（`main = fa3ff25`）：WXML 增类 `mk-topic-imgs-img` / `mk-pick-item-img`（会员入口 `mk-entry-ico-img` 一并补充），WXSS 同时保留原标签选择器与新增类选择器；375 预览复验社区详情/列表配图 101×100、选图器缩略图 104×88，均容器内不越界（`RV-O1..O3`、`screens/10-mp-community-fixed-*.png`），O-10-01 关闭（真机仍未测）。**

## 10.6 未测项、范围外与证据路径

- **未测（不得记为已联调）**：
  - 真实微信平台/微信开发者工具/真机小程序：**未测**；本次为 `WECHAT_ADAPTER=mock` 与 375 浏览器 WXML/WXSS 预览。
  - 真实微信支付商户平台：**未测**；本次为 `WECHAT_PAY_ADAPTER=mock` 预支付签名参数 + 本地协议有效回调经真实 `/mp/payments/wechat/notify` 验签入账。
  - 真实 OSS：**未测**；本次为自写本地 OSS PostObject 替身（19030）。
  - 真实 Redis：**未测**；本次未启动 Redis（`REDIS_URL=127.0.0.1:19039` 连接拒绝，服务降级直读 DB）。
  - 外部独立部署的 10 营销 HTTP 服务：**未测**；本次 `MARKETING_ADAPTER=internal` 走进程内真实 10 网关（`HttpMarketingGateway` 仅由既有 order 测试/e2e 桩路径间接覆盖）。
  - 06 装修优惠券区块启用态端到端 UI：**未测**（10 启用态过滤由 cargo test `mkt_decoration_gateway_auth_and_migration_reversible` 覆盖；本次未做 06 页面+10 券联合浏览器验收）。
  - 高并发压测/长稳/生产部署与发布：按要求未做；并发验证为 2–12 路 HTTP 并发 + 数据库计数/约束复核。
  - 浏览器兼容矩阵（仅 Chrome headless）、真机字号/安全区适配：未测。
  - 本轮定向复验（`main = fa3ff25`）未重跑全量 e2e / 全量 `cargo test --workspace` / 全量 UI 探针（按 CTO 要求）；仅复验 D-10-01、O-10-01 与迁移可逆，并单独运行 D-10-01 回归用例 `mkt_refund_expired_coupon_d10_01`（1 passed）。
- **按要求未做**：未改产品代码、迁移、`docs/product/` 冻结文档；未触碰 1224/1221 仓库；未发布；仅原位更新本文件（新增 10 小节）。test 与探针期间创建的临时数据位于本机隔离环境（PG 数据目录 `/tmp/qa10-pgdata`），未写入仓库。
- **证据目录**：`/home/trae/qa10-evidence/`
  - 环境与复现：`reset_env.sh`、`start_services.sh`、`stop_services.sh`、`seed_admin.py`、`seed_assets.mjs`、`oss_stub.mjs`、`logs/01-initdb.log`、`logs/02-pg.log`、`logs/10-cargo-build.log`、`logs/11-npm-ci.log`、`logs/12-migrate-hope_qa10.log`、`logs/12-migrate-hope_qa10_migtest.log`、`logs/12-migrate-hope_qa10_test.log`、`logs/13-grant.log`、`logs/13-shop-api.log`、`logs/14-migrate-summary.txt`、`logs/14-vite-admin.log`、`logs/15-migration-reversible.txt`、`logs/15-vite-mp.log`、`logs/16-seed-admin.log`、`logs/17-seed-assets.json`、`logs/18-start-services.log`、`logs/19-seed-demo.log`、`logs/20-seed-assets.log`
  - 独立探针：`probe_backend.mjs`、`logs/30-probe-backend.console`、`backend_report.json`（143/143）；`probe_extra.mjs`、`logs/32-probe-extra.console`、`extra_report.json`（8/9，唯一失败 = D-10-01）；`probe_ui.mjs`、`logs/31-probe-ui.console`、`ui_report.json`（40/40，observations: O-10-01）、`screens/` 26 张（`10-admin-*.png` 16 张 + `10-mp-*.png` 10 张，含 `10-mp-community-img-preview.png`）；`defect_10_01.mjs`、`logs/33-defect-10-01.console`、`defect_10_01_report.json`；`chk_img.mjs`、`chk_img2.mjs`
  - 套件独立复跑（首轮）：`logs/21-cargo-test.log`（`cargo test --workspace` 424/424）、`logs/22-npm-lint.log`、`logs/23-npm-typecheck.log`、`logs/24-npm-test.log`（117/117）、`logs/25-npm-build.log`、`logs/26-e2e-verify.log`、`logs/26b-e2e-results.json`（150/150，`fontViolations=[]`）、`logs/27-cargo-fmt.log`、`logs/28-cargo-clippy.log`
  - 定向复验（`main = fa3ff25`）：`reverify_10.mjs`、`reverify_10_report.json`（13/13）、`logs/44-reverify-10.console`、`logs/43-migration-210000-reversible.txt`（`20261225210000` up→down→up）、`logs/42-migrate-hope_qa10-fa3ff25.log`、`logs/42-migrate-hope_qa10_migtest-fa3ff25.log`、`logs/42-migrate-hope_qa10_test-fa3ff25.log`、`logs/40-cargo-build-fa3ff25.log`、`logs/45-d10-01-regression-test.log`（`mkt_refund_expired_coupon_d10_01` 1 passed）、`screens/10-mp-community-fixed-detail.png`、`screens/10-mp-community-fixed-list.png`、`screens/10-mp-community-fixed-picker.png`
- **阻断项清单**：**无**。首轮 D-10-01（高）已由 `main = fa3ff25` 修复并经 10.7 定向复验 13/13 通过关闭；O-10-01（观察）已修复关闭。**结论：10 营销模块独立验收通过（无阻断项；未测项见上，本轮未重跑全量套件）。** §8 39 条断言、重点路径、权限与令牌隔离、前端交互与视觉审计、未实现项核对、首轮 e2e 150 项与 cargo test 424 项均通过。

## 10.7 D-10-01 / O-10-01 定向复验（2026-12-25，main `fa3ff25`）

- **范围**：仅按首轮原复现路径定向复验 D-10-01（含迁移 `20261225210000` 可逆）与 O-10-01，不重跑全量 e2e / UI 探针 / 全量 `cargo test --workspace`（按 CTO 要求）；首轮全量结果与证据保留于 10.1–10.6。复验对象 `main = fa3ff25`（`git log` 单一提交 `fa3ff25 fix(marketing): 修复 D-10-01 过期券退款撞约束导致整笔回滚并补回归`）。重新 `cargo build --bin shop-api --bin migrate`（`/home/trae/qa10-target`，`logs/40-cargo-build-fa3ff25.log`）；全新隔离库 `hope_qa10` + `hope_qa10_migtest` + `hope_qa10_test`（PostgreSQL 17.12 重新初始化，端口 55441，迁移/应用账号分离，12 条迁移成功，含 `20261225210000 relax coupon instance expired used check`）、种子超管、`seed-demo` 31 商品、8 张 05 素材、自写 OSS 替身、`shop-api`（`MARKETING_ADAPTER=internal`）+ admin-web + 小程序预览。
- **结论：定向复验 13/13 通过；D-10-01 关闭；O-10-01 关闭；10 营销模块独立验收结论更新为通过（无阻断项）。** 探针：`reverify_10.mjs`，结果 `reverify_10_report.json`、`logs/44-reverify-10.console`；迁移：`logs/43-migration-210000-reversible.txt`；回归用例：`logs/45-d10-01-regression-test.log`。

| 复验项 | 结果 | 独立实测证据（main `fa3ff25`） |
| --- | --- | --- |
| 1. D-10-01 直接契约（过期已核销券全额退款） | 通过 | `RV-D1-1`：用户领 10 元券 → quote+paid 100 元实付 9000（返 90 分/成长 90）→ SQL 置券过期（`valid_from=now-8d, valid_to=now-1h`）→ `POST /internal/marketing/refund` 全额 9000 返回 **200**，`{"idempotent":false,"growth_reversed":90,"points_reversed":90,"coupon_returned":false}`；券 `expired` 且 `used_order_no=QXRVD1-…`、`used_at` 保留。`RV-D1-2`：会员中心积分 0/成长值 0（已扣回）；`marketing_order` `9000\|90\|90`；`marketing_refund` 1 条 `refund_no\|refund:{refund_no}\|9000\|90\|90\|false`；成长流水 `growth_refund:{refund_no}` 1 条、积分流水 `point_refund:{refund_no}` 1 条。`RV-D1-3`：同退款单号重放 **200 `idempotent=true`**、首次结果一致、不重复扣回、`marketing_refund` 仍 1 条、余额 0/0、券仍 `expired` 保留使用痕迹。`RV-D1-4`：同单新退款单号超额 1 分 → 409 `REFUND_EXCEEDS_PAID`，券状态与使用痕迹不变、退款记录仍 1 条 |
| 2. D-10-01 过期后分两笔部分退款 + 重放 | 通过 | `RV-D2`：实付 9000、过期后先退 3000 → 200、`points_reversed=30/growth_reversed=30/coupon_returned=false`，券 `expired\|used_order_no` 保留，余额 60/60；再退 6000 → 200、`60/60/false`，余额 0/0；首笔重放 → 200 `idempotent=true`、`30/30`；`marketing_order 9000\|90\|90`；`marketing_refund` 2 条 `coupon_returned=false,false` |
| 3. 回归：未过期原券退款仍退券并清空使用字段 | 通过 | `RV-REG`：未过期券订单全额退款 → 200 `coupon_returned=true`；券 `unused\|NULL\|used_at 为空\|valid_to 不变`；退回后再次 quote 该券 200、实付 9000 |
| 4. D-10-01 真实 03→10 售后全链路（原 defect_10_01 路径） | 通过 | `RV-D03-1`：商品 100 元 + 10 元券实付 9000 → 真实支付回调 200 → 发货/确认收货 → SQL 置券过期 → `refund_only` 全额售后 → 后台同意 **200**、售后 `completed`、`refund` 1 条 `success`、订单 `refunded/refunded_amount=9000`；券 `expired\|HP2026122500000001\|used_at 与过期前一致`。`RV-D03-2`：会员中心积分 0/成长值 0；`marketing_order 9000\|90\|90\|coupon_instance_id`；`marketing_refund AS20261225000001\|refund:AS20261225000001\|9000\|90\|90\|false` 1 条。`RV-D03-3`：真实退款单号重放 200 `idempotent=true`、不重复扣回；新退款单号超额 409 `REFUND_EXCEEDS_PAID`，券仍 `expired` 保留 `used_order_no`；服务日志无 `ck_coupon_instance_used` / `marketing_refund_failed` |
| 5. 迁移 `20261225210000` up→down→up 可逆 | 通过 | `logs/43-migration-210000-reversible.txt`（`hope_qa10_migtest`）：migrate 记录 `20261225200000` + `20261225210000` 均 `success=true`；up 态插入 `expired+used` 与 `expired+null` 两行均成功；执行 `down.sql` 后两行 `used_order_no=NULL/used_at 为空`，旧约束拒绝 `expired+used`（`violates check constraint "ck_coupon_instance_used"`，`OLD_CONSTRAINT_RESTORED=true`）；再执行 `up.sql` 后 `expired+used` 可重新写入（`after_up_used_ok=expired\|ORD-MIG-REUP`，`NEW_CONSTRAINT_APPLIED=true`），18 张营销表仍在 |
| 6. O-10-01 社区 800×800 配图（375 预览） | 通过 | `RV-O1` 详情：素材自然尺寸 `[800,800]`，渲染 `w=101,h=100,radius=10px`，网格 `315×100`、`scrollWidth=315`、`inside=true`（`class=mk-topic-imgs-img`）；`RV-O2` 列表：同尺寸在容器内、`#mp-screen scrollWidth=375` 无横向溢出。截图 `screens/10-mp-community-fixed-detail.png`、`10-mp-community-fixed-list.png` |
| 7. O-10-01 发布选图器 800×800 缩略图（375 预览） | 通过 | `RV-O3`：首页 banner 发布引用 800×800 素材后选图器候选 1 项，缩略图自然尺寸 `[800,800]`、渲染 `w=104,h=88`、在卡片/弹层/画布内不越界（`class=mk-pick-item-img`）；`RV-PAGEERR` 无未捕获页面异常。截图 `screens/10-mp-community-fixed-picker.png` |
| 8. 新增回归用例单独运行 | 通过 | `cargo test -p shop-api --test marketing_tests mkt_refund_expired_coupon_d10_01 -- --exact` → `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 11 filtered out`（`logs/45-d10-01-regression-test.log`） |

- **备注**：D-10-01 修复采用迁移 `20261225210000` 放宽 `ck_coupon_instance_used`（`expired` 允许保留使用字段；未使用即过期仍须为空），`internal_refund` 过期分支 SQL 未改即可成功置 `expired` 并保留 `used_order_no/used_at`，与首轮建议的「清楚/保留口径」等价且更利于审计追溯；TECH §16.1/§16.3/§16.4#5 已同步记录。O-10-01 修复在 WXML 增类 + WXSS 双选择器（保留原标签选择器兼容真机）。本轮未重跑全量 e2e / UI 探针 / 全量 `cargo test`（按 CTO 要求）；首轮结果保留于 10.4 与 `logs/26-e2e-verify.log`、`logs/21-cargo-test.log`。未改产品代码、迁移与冻结文档，未触碰 1224/1221，未发布，仅更新本文件。**结论：D-10-01、O-10-01 关闭；10 营销模块独立验收通过（无阻断项）。**
- **证据路径（定向复验）**：`/home/trae/qa10-evidence/`：`reverify_10.mjs`、`reverify_10_report.json`（13/13 通过）、`logs/44-reverify-10.console`、`logs/43-migration-210000-reversible.txt`、`logs/45-d10-01-regression-test.log`、`logs/40-cargo-build-fa3ff25.log`、`logs/42-migrate-hope_qa10-fa3ff25.log`、`logs/42-migrate-hope_qa10_migtest-fa3ff25.log`、`logs/13-shop-api.log`、`screens/10-mp-community-fixed-detail.png`、`screens/10-mp-community-fixed-list.png`、`screens/10-mp-community-fixed-picker.png`。

---

# 07 数据分析模块独立验收（首轮 2026-12-25 `main = 1a92c83`；D-07-01 定向复验 2026-12-26 `main = aed7bc6`）

## 07.0 结论（先写）

- **07 数据分析模块（首轮 `main = 1a92c83`；D-07-01 定向复验 `main = aed7bc6`，含后端 `d97ee57` 与前端 `aed7bc6`）独立验收结论：通过（无阻断项；首轮 D-07-01 已关闭，6 项低风险观察项 OBS-07-01..06）。** 首轮在全新隔离库独立实测：全新库 `hope_qa07`（迁移账号 `qa07_migrator` / 应用账号 `qa07_app` 分离）+ `hope_qa07_migtest` + `hope_qa07_test`，独立构建 `shop-api`/`migrate`（目标目录 `/home/trae/qa07-target`）与 admin-web，自写独立后端探针（`probe07_core.mjs` + 独立 Rust harness `qa07_harness` 直连真实 `AnalyticsService`，固定时钟/捕获告警/内存缓存）与 1440 UI 探针（`probe07_ui.mjs`）；不采信开发自检。未改产品代码、迁移与冻结文档，未触碰 1224/1221，未发布、未压测，仅原位更新本文件。
- 规格 §8 断言：**正常 17/17 通过；异常与边界 18/18 通过**（逐条见 07.2）。§1.3 口径与 TECH §17 核对：GMV/实收/退款/净额、客单价与退款率零分母、跨页同口径与 02/03/04 原表对账、Asia/Shanghai 自然日与自然月边界、口径版本历史不重算、归档可查标注、跑批失败重试 3 次与数据延迟、部分缺失、超时降级、对账 0.5% 阈值告警、只读性、权限与范围、导出全链路均通过。
- 已知取舍核对：**O-07-02 导出文件落库未上 OSS 确认属实**（`export_file.content` 存 CSV，`file_key` 仅逻辑对象键 `analytics/exports/{task_no}.csv`，本地 OSS 替身无 analytics 导出对象）；O-07-01 归档可查并标注（按 N-16）；O-07-03 分类范围跨分类订单总览整单归属（实测 15000）≥ 商品明细授权项合计（10000）；O-07-04 今日 5 分钟缓存与逐日实时（MemoryCache 实测二次命中 `hit=true`，TTL 300s）；O-07-05 `order_users` 含未支付下单（08-10 paid_orders=3 vs order_users=5）已在 PROJECT.md/TECH 记录，页面展示定义与公式。
- **D-07-01（中，首轮发现；`main = aed7bc6` 修复并经 07.7 定向复验 30/30 通过关闭）**：首轮 `GET /admin/analytics/exports` 按 `analytics:read` 放行（只读 200 / 仅导出 403），与 TECH §17.4 需 `analytics:export` 不一致，前端导出中心对只读账号合成 403 面板并称「服务端不返回任务列表」。修复后（后端 `d97ee57` 列表改用 `require_export`；前端 `aed7bc6` 移除合成面板与主动 POST、侧栏新增导出中心入口、`ForbiddenView` 增加申请说明并排除导出页回跳）：仅 read 列表 403 且不返回 `items`、失败审计仍写；仅 export 列表 200、可创建并下载 CSV；仅 read 从侧栏/直达深链/页内 Tab 三种入口均到标准 403 页（含「申请 analytics:export」说明、无误导文案、无「返回来源页」死循环、可返回数据总览）；超管与分类范围回归正常，无新增越权或数据泄漏。新观察 OBS-07-06（低）：无 `analytics:read` 账号在看板 403 页点击「返回数据总览」会回到同一 403（read 账号导出 403 返回总览正常无循环）。
- 独立探针结果：后端 `probe07_core.mjs` **122 项 118 通过 + 4 项探针自身期望修正后复核 4/4 通过**（见 07.1；均为探针夹具/期望问题，非产品缺陷）；UI 探针 **68/68 通过**（pageerror 0、非预期 console error 0、站内字号阶梯违规 0、emoji 0、横向溢出 0，19 张截图）；缓存命中专项 1/1；**D-07-01 定向复验 `reverify07_d01.mjs` 30/30 通过**（后端 16 项 + UI 14 项，含首轮总结论抽查 2 项，见 07.7）。
- 独立复跑：`cargo fmt --all -- --check` 通过；`cargo test --workspace` **456/456 通过**（隔离库 `hope_qa07_test`）；`npm run test:e2e` **186/186 PASS**（`fontViolations=0`，console errors 6 条均为用例刻意触发的 409/404；使用独立构建的 `E2E_SHOP_API_BIN=/home/trae/qa07-target/debug/shop-api`）。零回退。D-07-01 定向复验（`main = aed7bc6`）仅运行 `cargo test -p shop-api --test analytics_tests` **25/25 通过**（含新增 `anl_d07_01_export_list_requires_export_permission`）与 `cargo fmt --all -- --check` 通过，未重跑全量 457 项 / e2e 186 项（按 CTO 要求）。
- 未测：真实 OSS、真实 Redis（未启动，降级直读）、真实微信/小程序（07 不做小程序报表）、10 万行真实导出文件生成（仅验证上限拒绝）、多实例 worker、压测/长稳/生产部署与发布、Chrome 以外浏览器。

## 07.1 独立环境与可复现性

| 项 | 实测 |
| --- | --- |
| 数据库 | 全新隔离库 `hope_qa07`（PostgreSQL 17.12，数据目录 `/tmp/qa07-pgdata`，端口 55442）；迁移账号 `qa07_migrator` 与应用账号 `qa07_app` 分离：`has_schema_privilege('qa07_app','public','CREATE')=f`，应用账号 `CREATE TABLE` 被拒（permission denied），`TRUNCATE operation_log` 被拒；另建 `hope_qa07_migtest`（07 迁移 down/up 可逆）、`hope_qa07_test`（`cargo test --workspace`） |
| 迁移 | 独立构建 `migrate` + 独立 `MIGRATION_DATABASE_URL` 执行：`_sqlx_migrations` **13 条全部成功**（含 `20261225220000`）；07 十张表存在。`hope_qa07_migtest` 独立验证 `20261225220000` down（07 表 10→0、8 个只读索引→0、业务表保留）→ up（07 表 10、只读索引 8、`stat_daily` 可插入）成功（`logs/15-migration-reversible.txt`） |
| 后端 | 独立构建 `cargo build --bin shop-api --bin migrate`（`/home/trae/qa07-target`，rustc 1.96.0）；`shop-api` 绑定 `127.0.0.1:8080`：`DATABASE_URL` 为应用账号、`APP_ENV=development`、`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`MARKETING_ADAPTER=internal`、`COMMISSION_ADAPTER=mock`、`DISTRIBUTION_WECHAT_ADAPTER=mock`、`SERVICE_API_TOKEN=qa07-service-token`、`ANALYTICS_EXPORT_SIGNING_SECRET=qa07-analytics-signing-secret`、`OSS_*` 指向自写本地 OSS 替身（19030）、`REDIS_URL` 指向未启动端口（缓存降级直读）；另起 `127.0.0.1:8081` 独立进程 `ANALYTICS_QUERY_TIMEOUT_MS=1` 实测超时降级（`logs/13b-shop-api-timeout.log`） |
| 独立 harness | `/home/trae/qa07-evidence/harness`（独立 crate，path 依赖仓库 `shop-domain`/`shop-infra`，`CARGO_TARGET_DIR=/home/trae/qa07-target`）直接装配真实 `AnalyticsService`（`FixedClock` 固定北京时间、`CaptureAlert` 捕获告警、`MemoryCache` 观察缓存），用于无 HTTP 触发入口的 T+1 跑批/重试/对账/归档/缓存命中验证 |
| 前端 | `npm ci`（230 包）；admin-web Vite `127.0.0.1:5173`；Chrome headless `/opt/google/chrome/chrome`，后台 1440×960 |
| 前置数据 | `seed_admin.py` 写入超管 `13800000001/AdminPass1`（真实登录 200）；`node e2e/seed-demo.mjs` 写入 31 商品与分类；自写 `seed_assets.mjs` 经真实 05 上传流程写入 8 张 800×800 PNG；`fixture07.sql` 写入 2026-08-10..15 主区间 + 07-31/08-01/08-05/08-16..19/08-17 跨分类/2023-12 归档夹具（真实业务表数据，07 只读） |
| 探针期望修正说明 | `probe07_core.mjs` 首轮 4 项失败均为探针自身问题，非产品缺陷：`CROSS-02` 一级分类列表返回全部 7 个一级分类（含 5 个零数据 `has_data=false`，合计仍 90000/16000）；`TZ-02/TZ-03` 07-31/08-01/08-05 未跑批，补跑真实批次后通过（08-01 新增=2 因 u1 注册于 08-01 10:00 且 u10 注册于 00:00:00，07-31 新增=1 为 u9 23:59:59，月边界正确）；`RANGE-01` 原用 2025-01-01..2026-01-01 实为 366 天，改 2025-01-01..2026-01-02（367 天）后返回 400 `RANGE_TOO_LONG`（`details.days=367,max_days=366`）。复核结果 5/5 通过（`probe07_core_fix_report.json`、`logs/32-probe07-core-fix.console`） |

## 07.2 §8 验收断言逐条结果

独立后端探针：`probe07_core.mjs` → `probe07_core_report.json`、`logs/31-probe07-core.console`（122 项，118 通过 + 4 项探针期望修正后复核通过，见 07.1）；修正复核：`probe07_core_fix_report.json`、`logs/32-probe07-core-fix.console`（5/5）；缓存命中：`logs/34-cache-hit.json`；UI 探针：`probe07_ui.mjs` → `probe07_ui_report.json`、`logs/33-probe07-ui.console`（68/68）；e2e：`logs/26-e2e-verify.log`、`logs/26b-e2e-results.json`（186/186）。

### 07.2.1 正常路径（17 条）

| ID | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| ANL-N-01 | 通过 | `CAL-01`/`RAW-01`/`UI-OV-02`：2026-08-10..15 主区间 GMV=90000 分（¥900.00）、支付订单=13，与 `orders.paid_at` 原表 `SUM(pay_amount)=90000/COUNT=13` 一致；未支付 O3(3000) 与未支付取消 O6(2000) 未计入（`RAW-02`） |
| ANL-N-02 | 通过 | `CAL-01`/`RAW-01`/`UI-OV-03`：退款=16000 分（¥160.00），净 GMV=74000 分（¥740.00），与 `refund.status='success'` 原表一致；退款卡展示「净 GMV ¥740.00」 |
| ANL-N-03 | 通过 | `CAL-02`/`UI-OV-02`：客单价=6923 分（¥69.23 = 90000÷13 四舍五入到分） |
| ANL-N-04 | 通过 | `CAL-02`/`UI-OV-02`：退款率=1778 bps（17.78% = 16000÷90000 四舍五入） |
| ANL-N-05 | 通过 | `CAL-04`/`RAW-01`/`UI-OV-02`：一级佣金 4900 + 二级 750 = 5650 分（¥56.50），与 `commission_ledger` 原表公式一致；页面展示一/二级与已入账/待结算分项 |
| ANL-N-06 | 通过 | `CAL-03`/`CROSS-05`/`UI-USR-01`：新增用户=7，与 02 `"user".registered_at` 原表计数 7 一致；用户页「新增用户已与 02 用户表完成对账」；仅注册未下单 u7/u8 计入新增但不计入支付用户/新客/转化（`CROSS-08`） |
| ANL-N-07 | 通过 | `ETL-01`/`ETL-05`/`ETL-06`/`UI-OV-01`：T+1 批次写 `batch_no=20260810`、`finished_at`、`attempts=1`、`cal_version=v1`；08-18 批后新增支付 2222 不读实时仍返回汇总值 5000；顶部「数据更新至 / 已汇总 · 批次 / 口径 v1」；同日幂等重跑覆盖原值不重复（`ETL-04`） |
| ANL-N-08 | 通过 | `UI-OV-05` + 响应断言：默认今日切近 7 天请求 `days=7`、趋势 7 点、环比上一同长周期 `compare_range.days=7`、筛选回写 |
| ANL-N-09 | 通过 | `RANGE-02`/`RANGE-02b`：2026 全年 365 天、2024 闰年 366 天均 200；UI 状态页 365/366 探测（e2e 186 项内）；367 天见 E-03 |
| ANL-N-10 | 通过 | `GDS-07`/`GDS-08`/`UI-GDS-04`/`UI-GDS-05`：外套 9102 下钻仅 12 个商品且全部属于外套；UI 二级分类切换后下钻面包屑「商品与分类 / QA07验收外套」、12 行，可返回分类列表；下钻受时间约束（08-16 为空） |
| ANL-N-11 | 通过 | `SCOPE-03`/`SCOPE-05`/`SCOPE-08`/`SCOPE-10`/`SCOPE-11`：分类角色仅外套范围（`scope=category/locked`、GMV=75000/订单 8/退款 16000/佣金 5650/新增 2/缓存模式 `scoped_live`），商品 12 个、分类仅 9102、用户 3 支付用户/GMV 75000、分销 5650；`scope=all` 403（`SCOPE-04`） |
| ANL-N-12 | 通过 | `EXP-01..08`/`UI-EXP-02`/`UI-EXP-03`：创建 queued→worker 生成 success（`row_count=6`、`file_key=analytics/exports/{task_no}.csv`、`expire_at-finished_at=7d`）→ 10 分钟签名 URL→下载 `text/csv`（22 列表头、6 行数据、08-10 行 `18000,3,0`）；创建/取链接/下载均写 `operation_log`（含范围、字节数、时间） |
| ANL-N-13 | 通过 | `EDGE-01`/`UI-OV-06`：08-16 已汇总零值日 `empty=true`、16 项指标全 `null`、趋势 `has_data=false`；UI 空态「该区间暂无经营统计数据」且指标卡显示「—」非 0；商品/用户页空态不伪造 0（`EDGE-03`） |
| ANL-N-14 | 通过 | `VER-01..05`/`UI-OV-07`：v2 口径跑批 08-19 写 `cal_version=v2`（gmv 8000）；v1 历史 08-10 行值/版本/`updated_at` 不变；v1 服务查 v2 行值仍 8000 并标 `legacy_cal_version=true`；v2 查 v1 区间值仍 90000/16000/5650 并标旧版本 v1；混合区间标注两版本；UI 显示「含历史旧口径 · 不自动重算」与「口径 v2」 |
| ANL-N-15 | 通过 | `CAL-04`/`CROSS-03`/`UI-OV-02`：已入账净额 4900 + 待结算净额 750 = 5650；回冲 650 单列（50+500+100）；待抵扣 500 仅计入回冲、不重复计入支出/已入账/待结算；与 04 台账公式一致；卡片展示「已入账 ¥49.00 + 待结算 ¥7.50」 |
| ANL-N-16 | 通过 | `ARC-01..03`/`UI-OV-08`：归档任务将 3 年前 2023-12-01..03 五表行标 `archived_at`、3 年内 12-30/31 不归档；归档数据仍可查（GMV 37035），响应/趋势/meta 标 `archived`/`archived_dates`/`archive_cutoff_date=2023-12-26`；UI 灰条「归档数据标注…仍可查询并标注归档」 |
| ANL-N-17 | 通过 | `GDS-01..04`/`UI-GDS-01`/`UI-GDS-02`：商品 P1 维度退款率 1200 bps（6000÷50000）、P2 6667 bps（10000÷15000）；分类外套 2133 bps（16000÷75000）、服饰 2078 bps；整体退款率 1778 bps 不混用；goods `note`、`definitions.refund_rate` 与页脚「维度退款率 = 维度退款额 ÷ 维度销售额…二者不可混用」明示 |

### 07.2.2 异常与边界（18 条）

| ID | 结果 | 独立证据（实测要点） |
| --- | --- | --- |
| ANL-E-01 | 通过 | `AUTH-01`/`AUTH-02`/`UI-PERM-03`：无 `analytics:read` 对 overview/goods/category/distributors/users/meta/scopes/exports 全部 403 `FORBIDDEN`，响应不含 metrics/items/gmv；写 `operation_log`（module=analytics, result=0）；UI 进 403 页显示缺失权限码且无指标卡 |
| ANL-E-02 | 通过 | `AUTH-03`/`AUTH-04`/`UI-PERM-01`/`UI-PERM-02`：有 read 无 export 创建导出 403、`export_task` 不新增、写失败日志；retry/url 403；UI 导出按钮禁用、导出中心显示 403 面板（含 FORBIDDEN 与 analytics:export） |
| ANL-E-03 | 通过 | `RANGE-01`/`RANGE-04`：367 天（2025-01-01..2026-01-02）返回 400 `RANGE_TOO_LONG`，`details.days=367,max_days=366`；全部查询接口与导出创建统一校验；UI 状态页 367 探测返回真实 400（`UI-STATE-02`） |
| ANL-E-04 | 通过 | `RANGE-03` + e2e（186 项内）：反向区间 API 返回 400 `RANGE_INVALID` 且无指标；前端本地拦截不发请求（e2e 实测请求数 0） |
| ANL-E-05 | 通过 | `EXP-14`：同账号已有 3 个进行中（running）任务时第 4 个返回 429 `EXPORT_CONCURRENCY_LIMIT`（`details.limit=3`），前 3 保持 running 不受影响 |
| ANL-E-06 | 通过 | `EXP-20`/`UI-EXP-04`：文件到期（第 8 天）取新 URL 410 `EXPORT_EXPIRED`、旧签名链接点击同样优先 410、列表状态 `expired`/`downloadable=false`、`export_file` 已清理（0 行）；UI 行标「已过期」并给「重新导出」入口 |
| ANL-E-07 | 通过 | `EXP-15`：`stat_goods_daily` 100001 行时创建 goods 导出返回 400 `EXPORT_ROW_LIMIT`，`details.limit=100000`，消息含「收窄时间范围或数据范围」 |
| ANL-E-08 | 通过 | `DELAY-03`/`UI-OV-11`：期望批次失败时看板/meta `delayed=true`、`status_label=数据延迟`、`retry_count=3`、`delay_message` 含「数据更新至 2026-08-19（批次时间…）」，保留上一版数据（08-10..15 GMV 仍 90000）；UI 黄条与状态标签「数据延迟」 |
| ANL-E-09 | 通过 | `MISS-01`/`UI-OV-09`：08-10..08-20 缺 08-20 → `partial_missing=true`、`missing_dates=[2026-08-20]`、`missing_notice` 含「部分数据缺失」，其余日期正常；meta 同步；UI 灰条展示缺失日期且不以 0 补齐 |
| ANL-E-10 | 通过 | `EDGE-02`：08-13 无支付（gmv=0、paid_orders=0）时客单价/退款率/下单转化均为 `null`，响应无 NaN/∞；UI 零值日指标显示「—」 |
| ANL-E-11 | 通过 | `SCOPE-04`/`SELF-04`：分类/仅本人角色请求 `scope=all` 返回 403 `FORBIDDEN`，无 metrics/gmv，写 `after_json.reason=scope_denied` 失败日志 |
| ANL-E-12 | 通过 | `EXP-10`：他人列表不含该任务；他人取 URL/下载/重试均 403 且不返回内容；写 `export_owner_only` 失败日志（≥2 条） |
| ANL-E-13 | 通过 | `DEGRADE-01..03` + e2e（186 项内）：独立 1ms 超时进程下 overview/goods/category/distributors/users 均 200 `degraded=true`、`degradation_tip` 提示收窄；权限/区间校验先于超时（403/400）；简化响应空指标/空趋势/`stock_turnover.source=degraded`，无 5xx；UI 降级横幅与「收窄至近 7 天」由独立 e2e 复跑覆盖 |
| ANL-E-14 | 通过 | `RECON-01..03`/`UI-OV-10`：50 bps（0.5%）不告警（`alerted=false`、max=50）；60 bps（0.6%）告警、落 `stat_reconciliation(true:60:50)`、告警网关调用 1 次；总览/meta 返回 `reconciliation_alerted=true` 与「最大差异 0.60% 超过阈值 0.50%」；UI 红色横幅展示 |
| ANL-E-15 | 通过 | `EXP-16..18`/`UI-EXP-05`/`UI-EXP-06`：失败任务展示原因与 `retryable=true`；重试生成新任务并成功、原失败任务保留、写 `export.retry` 日志含 `retry_of`；非失败任务重试 409 `EXPORT_NOT_RETRYABLE`；UI 失败行展示原因与「重试」按钮并重试成功 |
| ANL-E-16 | 通过 | `EXP-11..13`：相同 `idempotency_key` 并发 3 次仅 1 个任务（同 id、全部 200）；同键不同参 409 `IDEMPOTENCY_CONFLICT`；无幂等键 30 秒内相同请求并发 3 次仅 1 条任务 |
| ANL-E-17 | 通过 | `DELAY-01..04`/`UI-OV-11`：注入 12-24 插入失败 → 自动重试 3 次（`attempts=3`）、状态 failed、`finished_at=NULL`、告警网关调用 1 次（attempts=3）、保留上一版 `stat_daily`（gmv=777）；看板/meta 标「数据延迟」与重试 3 次；故障解除后重跑 success，延迟标注消失 |
| ANL-E-18 | 通过 | `E18-01..05`/`SCOPE-15`/`SCOPE-16`/`UI-SCOPE-01`/`UI-SCOPE-02`：`data_scope=row`、未知字段 `user_ids`、`custom/order_ids` 均 400 `ROW_LEVEL_SCOPE_NOT_SUPPORTED` 且范围保持原值；超管角色 400；不存在分类 400；无 `role:write` 403 并写失败日志；合法切换写 `analytics.scope_change` 前后范围日志并即时生效；UI 矩阵展示超管固定全部与按角色固定说明，行级探测展示 400 拒绝 |

## 07.3 重点必测核对（任务清单）

| 要点 | 结果 | 证据 |
| --- | --- | --- |
| 口径真实性：GMV/实收/退款/净额、客单价与退款率零分母、跨页同口径、与 02/03/04 原表对账、时区自然日/月边界、口径版本历史不重算、`order_users` 张力记录与页面标注 | 通过 | `CAL-01..05`、`RAW-01..03`、`CROSS-01..08`、`TZ-01..03`、`EDGE-01..03`、`GDS-01..08`、`VER-01..05`、`ARC-01..03`、`UI-OV-02..10`；原始 SQL 对账 `rawGmv=90000/rawOrders=13/rawRefund=16000/rawNewUsers=7/rawComm=5650`；自然日 23:59:59/00:00:00 边界（08-10/08-11）与自然月边界（07-31/08-01，新增 1/2 含 u1 08-01 注册）；`order_users` 含未支付下单：PROJECT.md O-07-05、TECH §17.2/§17.6#6 已记录，页面口径说明展示定义与「支付单 ÷ 下单用户（N 人下单）」公式（观察项 OBS-07-03：未显式写「含未支付」） |
| 只读性：分析查询/跑批/对账/归档/导出/范围配置不得改业务表 | 通过 | `RO-01..03`：18 张业务表（orders/order_item/payment/refund/after_sale/after_sale_item/commission_*/inventory_*/user/product/sku/category/distributor）行数与全表 md5 摘要前后完全一致；`shipment`/`order_log` 排除探针自建归属夹具行后摘要一致；仅 07 自有表与 `operation_log` 有写入；OSS 替身无 analytics 导出对象 |
| 范围与权限：`analytics:read`/`analytics:export`、分类/自身范围、越权 403、`role` 行级自定义拒绝 | 通过（D-07-01 已关闭） | `AUTH-01..07`、`SCOPE-01..16`、`SELF-01..05`、`E18-01..05`、`UI-PERM-01..03`、`UI-SCOPE-01..02`；分类范围（外套 9102，含越权分类/父分类/导出 403 与日志）与仅本人范围（发货/操作日志归属 O1+O2）逐页核对；行级自定义 400 `ROW_LEVEL_SCOPE_NOT_SUPPORTED`；**D-07-01（首轮中风险）**：`GET /admin/analytics/exports` 按 `analytics:read` 放行（只读 200 / 仅导出 403），与 TECH §17.4 需 `analytics:export` 不一致（详见 07.5）；`main = aed7bc6` 修复后定向复验 30/30 通过关闭（07.7） |
| 导出全链路：并发 3、10 万行上限、幂等、失败重试、7 天过期、10 分钟签名 URL、他人不可见；确认导出文件当前落库未上 OSS 属已知取舍 | 通过 | `EXP-01..20`、`UI-EXP-01..06`：3 并发上限 429、100001 行 400 `EXPORT_ROW_LIMIT`、显式幂等键与 30 秒同参去重、失败原因+重试（原任务保留+日志）、`expire_at-finished_at=7d`、签名链接 600s/过期 403 `EXPORT_URL_EXPIRED`/签名错误 403 `EXPORT_URL_INVALID`/文件到期 410 `EXPORT_EXPIRED`（新旧链接均 410、文件清理）、他人列表不可见且 URL/下载/重试 403；**O-07-02 确认**：`export_file.content` 落库、`file_key` 为逻辑键 `analytics/exports/{task_no}.csv`，OSS 替身无导出对象（`EXP-07`/`RO-03`） |
| 稳定性：跑批失败/延迟/部分缺失/超时降级的页面表现；归档可查标注；对账告警 | 通过 | `DELAY-01..04`、`MISS-01`、`DEGRADE-01..03`、`ARC-01..03`、`RECON-01..03`、`CACHE-01/02`、`logs/34-cache-hit.json`（二次命中 `hit=true`、TTL 300s）、`UI-OV-06..13`、`UI-STATE-01/02`；失败重试 3 次+告警一次+保留上一版+黄条延迟；部分缺失灰条；超时 200 降级+提示收窄（页面降级横幅由独立 e2e 复跑覆盖）；归档可查并标注；对账 0.5% 边界 50bps 不告警/60bps 告警+红条；Redis 未启动降级直读（日志含 cache 降级告警） |
| 前端 1440 视觉：字号阶梯、0 emoji、无横向溢出、骨架/空态/失败重试、无未捕获异常 | 通过（字号阶梯口径见 OBS-07-01） | UI 探针 `probe07_ui.mjs` **68/68**：8 个页面（overview/goods+category/drill/distributors/users/exports/scopes/states/403）1440×960 实测 `scrollWidth=1440` 全部无横向溢出、emoji 0、计算字号集合 `9.5/11/12/13/15/17/22/28/34px` 全部命中站内阶梯（34/28/22/17/15/13/12/11/9.5/9）；骨架屏（延迟响应时 `an-skeleton`）、空态（08-16 空态 + 指标「—」）、500 失败态+重试恢复（GMV ¥900.00）、旧口径/归档/缺失/对账/延迟横幅、分类下钻与返回、排序、导出弹层/下载/过期/重试、只读与无读 403；`pageerror=0`、非预期 console error=0（3 条均为刻意触发 403/500）；截图 19 张 |
| 独立复跑 `cargo test --workspace`（456）与 `npm run test:e2e`（186） | 通过 | `cargo test --workspace` **456 passed / 0 failed**（23 个测试目标，`TEST_DATABASE_URL=hope_qa07_test`，`logs/21-cargo-test.log`）；`npm run test:e2e` **186/186 PASS**（`logs/26-e2e-verify.log`、`logs/26b-e2e-results.json`，`fontViolations=[]`、`consoleErrors=6` 均为刻意 409/404；独立 `E2E_SHOP_API_BIN`）；`cargo fmt --all -- --check` 通过（`logs/27-cargo-fmt.log`）；零回退 |

## 07.4 前端验收（独立复跑 + 独立 UI 探针）

- **`npm run test:e2e` 独立复核：186/186 PASS**（`ALL E2E PASSED: 186 checks`；`fontViolations=[]`；`consoleErrors=6` 均为用例刻意触发的 409/404；环境：全新隔离库 `hope_qa07`、独立构建 `E2E_SHOP_API_BIN=/home/trae/qa07-target/debug/shop-api`、`E2E_SERVICE_TOKEN=qa07-service-token`、自写 OSS 替身、`MARKETING_ADAPTER=internal`）。结果：`logs/26-e2e-verify.log`、`logs/26b-e2e-results.json`。
- **独立 UI 探针：68/68 PASS**（`probe07_ui.mjs`、`probe07_ui_report.json`、`logs/33-probe07-ui.console`、`screens/` 19 张）：
  - 总览：真实登录表单登录；顶部「数据更新至 / 已汇总 · 批次 / 口径 v1」；8 指标卡与 API 同口径（GMV ¥900.00、13 单、客单 ¥69.23、退款 ¥160.00 含净 GMV ¥740.00、退款率 17.78%、新增 7、转化 86.67%、佣金 ¥56.50 含已入账 ¥49.00+待结算 ¥7.50）；库存周转 143.00 天/近 14 天/期初 1,500/期末 1,360/出库 140；内联 SVG 折线图与环比；近 7 天切换同步；空态（08-16 指标「—」）；旧口径 v2 标注；归档标注；部分缺失灰条；对账告警红条；数据延迟黄条（更新至 2026-08-19、重试 3 次）；骨架屏；500 失败重试恢复。
  - 商品与分类：15 商品行、维度退款率 P2 66.67%、页脚 ANL-BR-CAL-11 维度口径说明；按销量排序首行 P1（5 件）；分类一级→二级→外套下钻 12 商品、面包屑与返回。
  - 分销/用户：佣金 ¥56.50=已入账 ¥49.00+待结算 ¥7.50、回冲 ¥6.50、待抵扣不重复计入、Top 榜 QA07用户1 ¥49.00；用户新增 7、复购率 66.67%、客单价 ¥69.23、与 02 对账通过、新客/老客分层与页脚说明。
  - 范围/状态/导出：角色矩阵与超管固定全部、行级探测 400 `ROW_LEVEL_SCOPE_NOT_SUPPORTED`；状态页批次/保留策略（1095 天/7 天/366 天/100000 行/3 并发/600 秒）与 367 天真实 400；导出弹层（10 万行/7 天/366 天/并发 3）、创建→成功、下载 CSV（`EXP-*.csv`，表头 `stat_date,gmv,...`）、过期行「已过期」+重新导出、失败行原因+重试成功。
  - 权限：只读账号导出按钮禁用与 403 面板；无 `analytics:read` 403 页不渲染指标卡；`pageerror=0`、非预期 console error=0；所有页面 `scrollWidth=1440`、emoji 0、字号均在站内阶梯（OBS-07-01）。
- 模拟与真机区分：07 仅 PC 后台固定 1440，Chrome headless 实渲染；小程序报表不在 07 范围（未测）。

## 07.5 缺陷与观察项

| 编号 | 级别 | 是否阻断 | 摘要 |
| --- | --- | --- | --- |
| D-07-01 | 中 | 否（**已关闭，07.7 定向复验**） | `GET /admin/analytics/exports` 权限校验与 TECH §17.4 不一致：实现按 `analytics:read` 放行，TECH 标注需 `analytics:export`；只读账号可列本人任务（200），仅 `analytics:export` 账号可创建但列表 403（前端误报缺少 analytics:export）。**修复（`main = aed7bc6`）：列表改用 `require_export`；前端移除合成 403 面板与主动 POST，三种入口统一走标准 403 页（含申请 analytics:export 说明、无回跳死循环），仅导出账号可列表/创建/下载 CSV；定向复验 30/30 通过后关闭** |
| OBS-07-01 | 观察（低） | 否 | 07 规格 §9 字号阶梯（34/28/26/22/17/15/13.5/12.5/11.5/10.5/9.5）与设计稿/站内 01–06 实际阶梯（34/28/22/17/15/13/12/11/9.5/9）不一致；实现采用站内阶梯（实测 9.5/11/12/13/15/17/22/28/34px，站内违规 0），按 07 规格字面 13/12/11 不在其列 |
| OBS-07-02 | 观察（低） | 否 | TECH §17.5 写 `ANALYTICS_QUERY_TIMEOUT_MS`「0 用于测试强制降级」，但 `from_env` 过滤 0 回退 8000ms；e2e 用 1ms 触发并已注释说明 |
| OBS-07-03 | 观察（低） | 否 | `order_users` 含未支付下单已记录（PROJECT.md O-07-05 / TECH §17.2/§17.6#6），页面口径说明展示「下单用户数=自然日内下单的去重用户数…」与「支付单 ÷ 下单用户（N 人下单）」，但未显式写明「含未支付/取消下单」；实测 08-10 paid_orders=3 vs order_users=5 |
| OBS-07-04 | 观察（低） | 否 | 分类数据范围下「新客」按授权范围内首次支付判定：u1 历史针织订单不在外套范围，故在外套范围计为新客（新客 3/老客 0）；TECH §17.2 未单列该范围语义 |
| OBS-07-05 | 观察（低） | 否 | 新建导出弹层未展示「签名链接 10 分钟」（仅在 429 并发弹层与导出页/状态页保留策略展示）；规格 M1 仅要求提示行数上限与 7 天有效，不构成缺陷 |
| OBS-07-06 | 观察（低，复验新发现） | 否 | 无 `analytics:read` 账号（仅导出 / 无读）在 analytics:read 403 页点击「返回数据总览」会再次请求 overview 并回到同一 403（按钮对该角色无效/轻微循环）；read 账号在导出 403 页返回总览正常无循环 |

**D-07-01（中，非阻断）导出列表权限与 TECH §17.4 不一致，仅导出角色无法列出任务**
- 位置：[export.rs](crates/infra/src/analytics/export.rs#L574)（`admin_list_exports` 调用 `self.require_read(actor, meta, "analytics.exports")`）；对照 [TECH.md](TECH.md#L1198)（`GET /admin/analytics/exports` 权限列写 `analytics:export`）、[product-07-requirements.md](docs/product/product-07-requirements.md#L157)（ANL-AUTH-01 `analytics:read` 查看看板；`analytics:export` 导出）；[analytics_tests.rs](crates/api/tests/analytics_tests.rs#L5034-L5035) 断言只读账号列表 200；[AnalyticsExportsView.vue](admin-web/src/views/AnalyticsExportsView.vue#L83-L99) 在无 export 权限时主动 POST 创建接口以展示 403，[L273](admin-web/src/views/AnalyticsExportsView.vue#L273) 文案称「服务端不返回任务列表」。
- 实测（`probe07_core.mjs` `AUTH-05`/`AUTH-07`）：仅 `analytics:read` 账号 `GET /admin/analytics/exports` → **200**（可列本人任务，与 TECH 与前端文案不符）；仅 `analytics:export` 账号 `POST /admin/analytics/exports` → **200**（任务创建成功），但 `GET /admin/analytics/exports` → **403 `FORBIDDEN`**；其 `overview` 403。前端对该角色会进入导出中心列表 403 面板并显示「缺少 analytics:export」（与实际拥有 export 矛盾），无法看到/下载自己的任务（仅可按 id 直接取 URL/下载）。
- 影响与建议：列表仅返回 `user_id = 当前账号` 的任务，无越权数据泄露；默认 read+export 角色与规格 ANL-E-01/E-02 不受影响。建议将 `admin_list_exports` 改为 `require_export`（与 TECH §17.4 一致），同步修正单测 L5034 期望与前端去掉「为展示 403 主动创建」的副作用及「服务端不返回任务列表」文案；若产品确意 read 可列，则改 TECH §17.4 与前端文案并明确只读可列本人任务。证据：`logs/31-probe07-core.console`（AUTH-03..07）、`probe07_core_report.json`。
- **修复与复验关闭（`main = aed7bc6`，后端 `d97ee57` + 前端 `aed7bc6`）**：后端 [export.rs](crates/infra/src/analytics/export.rs#L574-L575) 列表改为 `require_export`；前端移除导出页内联 403 面板与主动 POST 创建（[AnalyticsExportsView.vue](admin-web/src/views/AnalyticsExportsView.vue#L76-L100)），列表 403 由 [client.ts](admin-web/src/api/client.ts#L111-L115) 统一推断 `analytics:export` 并跳转标准 403 页，侧栏新增「导出中心」入口（[App.vue](admin-web/src/App.vue#L390-L396)），[ForbiddenView.vue](admin-web/src/views/ForbiddenView.vue#L10-L35) 增加 analytics 申请权限说明、`safeFrom` 排除导出页回跳（[L70-L78](admin-web/src/views/ForbiddenView.vue#L70-L78)）、返回数据总览。定向复验 30/30 通过（详见 07.7），**D-07-01 关闭**。

**OBS-07-01（观察，低）07 规格 §9 字号阶梯与站内实际阶梯不一致**
- 位置：[product-07-requirements.md](docs/product/product-07-requirements.md#L414)（§9 字号 34/28/26/22/17/15/13.5/12.5/11.5/10.5/9.5）；实现 [analytics.css](admin-web/src/styles/analytics.css) 与视图使用 34/28/22/17/15/13/12/11/9.5/9（与 01–06 站内阶梯一致）；e2e 白名单 [verify.mjs](e2e/verify.mjs#L226) 为站内阶梯。
- 实测：UI 探针 9 个页面计算字号集合 `9.5px,11px,12px,13px,15px,17px,22px,28px,34px`，站内阶梯违规 0；按 07 规格字面 13/12/11 不在其列，26/13.5/12.5/11.5/10.5 未使用。建议规格 §9 与站内阶梯统一或确认采用站内阶梯。证据：`probe07_ui_report.json`（fontSet）、`logs/33-probe07-ui.console`。

**OBS-07-02（观察，低）TECH §17.5 超时测试参数「0」与实现不符**
- 位置：[mod.rs](crates/infra/src/analytics/mod.rs#L65-L69)（`filter(|value| *value > 0)` 将 0 回退默认 8000ms）；[TECH.md](TECH.md#L1211) 写「0 用于测试强制降级」；[analytics07-verify.mjs](e2e/analytics07-verify.mjs#L809) 已注释改用 1ms。
- 实测：`ANALYTICS_QUERY_TIMEOUT_MS=1` 独立进程 8081 上五接口均 200 降级通过（`DEGRADE-01..03`）。建议将 TECH 文案改为 1ms 或允许 0 表示立即超时。证据：`logs/13b-shop-api-timeout.log`、`probe07_core_report.json`。

**OBS-07-03（观察，低）`order_users` 含未支付下单：已记录，页面未显式注明「含未支付」**
- 位置：[PROJECT.md](PROJECT.md#L115)（O-07-05）、TECH §17.2/§17.6#6；[analytics.rs](crates/domain/src/analytics.rs#L442)（`order_users` 定义）、[AnalyticsOverviewView.vue](admin-web/src/views/AnalyticsOverviewView.vue#L410-L413)（口径说明卡）、卡片 foot「支付单 ÷ 下单用户（N 人下单）」。
- 实测：08-10 下单用户 5（含未支付 O3、未支付取消 O6 的用户）vs 支付订单 3，下单转化 6000 bps；PROJECT/TECH 已如实记录张力，页面展示定义与公式；建议在定义/页脚补一句「含未支付/取消下单」以消除与 §1.3 字面的歧义。证据：`probe07_core_report.json`（RAW-03、CROSS-01..08）。

**OBS-07-04（观察，低）分类范围下新客按授权范围内首次支付判定**
- 位置：[dimensions.rs](crates/infra/src/analytics/dimensions.rs#L1691-L1708)（`first_paid` 的 `{cond}` 按当前范围过滤订单）；TECH §17.2 新客定义未单列范围语义。
- 实测（`SCOPE-10`）：外套范围下 u1 历史针织订单不在范围 → u1 首次外套支付在 08-10，计为新客；外套范围新客 3/老客 0（全量范围新客 5/老客 1）。建议 TECH 补充范围语义或产品确认。证据：`logs/31-probe07-core.console`。

**OBS-07-05（观察，低）新建导出弹层未展示「10 分钟签名链接」**
- 位置：[ExportCreateModal.vue](admin-web/src/components/analytics/ExportCreateModal.vue#L206-L247)（展示 7 天/100,000 行/366 天/并发 3）、[L182-L183](admin-web/src/components/analytics/ExportCreateModal.vue#L182-L183)（429 弹层展示 10 分钟）。规格 M1 仅要求提示行数上限与 7 天有效，导出页/状态页展示签名链接保留策略；记录实际。

**OBS-07-06（观察，低，复验新发现）无 analytics:read 账号在看板 403 页「返回数据总览」回到同一 403**
- 位置：[ForbiddenView.vue](admin-web/src/views/ForbiddenView.vue#L31-L33)（`backHome()` 对 analytics 上下文统一导航 `/admin/analytics/overview`）；该页面本身要求 `analytics:read`，无 read 账号（仅 `analytics:export` 或 `product:write` 等）点击后 overview 再次 403 并回到同一 403 页。
- 实测（`reverify07_d01.mjs` `UI-10b`/`UI-12`）：仅导出账号在看板 403（perm=analytics:read）点击「返回数据总览」→ 1200ms 后仍在 403（perm=analytics:read）；无读账号同理。read 账号在导出 403 页点击「返回数据总览」正常回总览（`UI-03`）。不影响 D-07-01 目标场景与权限边界（无越权/无泄露），建议按 `session` 权限选择可访问落地页（仅导出回导出中心、无读回工作台）或隐藏该按钮。证据：`logs/50-reverify07-d01.console`、`reverify07_d01_report.json`。

## 07.6 未测项、范围外与证据路径

- **未测（不得记为已联调）**：
  - 真实 OSS：**未测**；按已知取舍 O-07-02 导出 CSV 落 07 自有 `export_file` 表（本地 OSS 替身仅用于 05 素材前置与 e2e 全量），未调用真实 OSS SDK。
  - 真实 Redis：**未测**；本次未启动 Redis（`REDIS_URL=127.0.0.1:19039` 连接拒绝，分析查询降级直读 DB，日志有降级告警）；今日 5 分钟缓存命中由 harness `MemoryCache` 实测（`logs/34-cache-hit.json`）。
  - 真实微信/小程序：07 不做小程序报表，未测；e2e 186 项内小程序部分为 375 浏览器预览（非微信开发者工具/真机）。
  - 10 万行真实导出文件生成：仅验证 >10 万行拒绝（`EXPORT_ROW_LIMIT`）与常规区间导出内容，未实际生成 10 万行 CSV 文件。
  - 多实例部署下导出 worker 并发领取、独立 worker 进程：未测；本次为单进程 `shop-api`（500ms 轮询）。
  - 压测/长稳/生产部署与发布：按要求未做；并发验证为 3 并发上限、3 次并发幂等与 12 路 HTTP 级并发（前序模块）范围。
  - 浏览器兼容矩阵（仅 Chrome headless 1440×960）、真机字号/缩放：未测。
  - 3 年真实业务数据归档迁移：未测；归档标注以 2023-12 汇总行夹具 + 真实 `archive_expired_stats` 验证。
- **按要求未做**：未改产品代码、迁移、`docs/product/` 冻结文档；未触碰 1224/1221 仓库；未发布；仅原位更新本文件（新增 07 小节）。test 与探针期间创建的临时数据位于本机隔离环境（PG 数据目录 `/tmp/qa07-pgdata`、目标目录 `/home/trae/qa07-target`），未写入仓库。
- **证据目录**：`/home/trae/qa07-evidence/`
  - 环境与复现：`reset_all.sh`、`setup_db.sh`、`start_services.sh`、`stop_services.sh`、`seed_admin.py`、`seed_assets.mjs`、`oss_stub.mjs`、`fixture07.sql`、`harness/`（独立 Rust harness）；`logs/01-initdb.log`、`logs/02-pg.log`、`logs/03-roles.log`、`logs/10-cargo-build.log`、`logs/11-npm-ci.log`、`logs/12-migrate-hope_qa07*.log`、`logs/13-grant.log`、`logs/13-shop-api.log`、`logs/13b-shop-api-timeout.log`、`logs/14-migrate-summary.txt`、`logs/15-migration-reversible.txt`、`logs/16-seed-admin.log`、`logs/17-seed-assets.json`、`logs/18-start-services.log`、`logs/19-seed-demo.log`、`logs/20-seed-assets.log`、`logs/27-cargo-fmt.log`
  - 独立探针：`probe07_core.mjs`、`logs/31-probe07-core.console`、`probe07_core_report.json`（122 项：118 通过 + 4 项探针期望修正）、`probe07_core_fix_report.json`、`logs/32-probe07-core-fix.console`（5/5）、`logs/34-cache-hit.json`（缓存二次命中）；`probe07_ui.mjs`、`logs/33-probe07-ui.console`、`probe07_ui_report.json`（68/68，fontSet/pageErrors/consoleErrors）、`screens/` 19 张（`07-overview*.png` 8 张、`07-goods*.png` 2 张、`07-category.png`、`07-distributors.png`、`07-users.png`、`07-scopes.png`、`07-states.png`、`07-exports*.png` 3 张、`07-forbidden.png`）
  - 套件独立复跑：`logs/21-cargo-test.log`（`cargo test --workspace` 456/456）、`logs/26-e2e-verify.log`、`logs/26b-e2e-results.json`（`npm run test:e2e` 186/186，`fontViolations=[]`）、`logs/30-harness-build.log`、`logs/30b-harness-rebuild.log`
- **阻断项清单**：**无**。首轮 D-07-01（中）已由 `main = aed7bc6` 修复并经 07.7 定向复验 30/30 通过关闭；OBS-07-01..06 为低风险观察项。**结论：07 数据分析模块独立验收通过（无阻断项；未测项见上）。** 首轮 §8 35 条断言（17 正常 / 18 异常）、重点路径、只读性、权限与数据范围、导出全链路、稳定性与降级、前端 1440 视觉与交互、`cargo test --workspace` 456 项与 `npm run test:e2e` 186 项均通过；D-07-01 定向复验见 07.7。

## 07.7 D-07-01 定向复验（2026-12-26，main `aed7bc6`，后端 `d97ee57` + 前端 `aed7bc6`）

- **范围**：仅按首轮发现 D-07-01 的原路径定向复验，不重跑全量 `cargo test --workspace`（457 项）与 `npm run test:e2e`（186 项）；首轮全量结果与证据保留于 07.1–07.6。复验对象 `main = aed7bc6`（含后端 `d97ee57`：`admin_list_exports` 改用 `require_export` + 单测 `anl_d07_01_export_list_requires_export_permission`；前端 `aed7bc6`：移除导出页合成 403 面板与主动 POST、列表 403 走统一 403 跳转、侧栏新增「导出中心」入口、`ForbiddenView` 增加 analytics 申请说明并排除导出页回跳；TECH §17.4/§17.7 同步）。
- **独立环境**：PG 17.12 重新初始化全新隔离库 `hope_qa07`（端口 55442，`qa07_migrator`/`qa07_app` 分离，13 条迁移成功）+ `hope_qa07_migtest` + `hope_qa07_test`；独立构建 `cargo build --bin shop-api --bin migrate`（`/home/trae/qa07-target`，`logs/40-cargo-build-aed7bc6.log`）、独立 harness 重建（`logs/42-harness-build-aed7bc6.log`）、`npm ci`（`logs/41-npm-ci-aed7bc6.log`）；`reset_all.sh` 种子超管/演示数据/素材 + `fixture07.sql` + 真实 T+1 批次（08-10..19、07-31/08-01/08-05、08-19 v2、2023-12 归档夹具）；`shop-api` 8080 + admin-web 5173，Chrome headless 1440×960。
- **结论：定向复验 30/30 通过；D-07-01 关闭；07 数据分析模块独立验收结论更新为通过（无阻断项；新增低风险观察 OBS-07-06）。** 探针：`reverify07_d01.mjs` → `reverify07_d01_report.json`、`logs/50-reverify07-d01.console`；定向后端套件：`logs/51-analytics-tests-aed7bc6.log`（25/25）；fmt：`logs/52-cargo-fmt-aed7bc6.log`。

| 复验项 | 结果 | 独立实测证据（main `aed7bc6`） |
| --- | --- | --- |
| 1. 仅 `analytics:read` 访问导出列表/创建/重试/URL/下载 | 通过 | `BE-01..05`：`GET /admin/analytics/exports` → **403 `FORBIDDEN`**，响应仅 `code,message`（无 `items/total/counts`、不含任何任务号）；带 `status/keyword/page` 同样 403；`operation_log` 写 `action=analytics.exports/result=0/error_code=FORBIDDEN`（≥2 条）；创建/重试/URL/下载均 403、不建任务（`export_task` 0 条）、下载不返回 CSV；overview 仍 200（GMV 90000） |
| 2. 仅 `analytics:export` 列表/创建/下载与看板隔离 | 通过 | `BE-06..10`：列表 200（`items` 数组，初始仅本人 0 条、不含超管任务）；创建 overview 08-10..12 → 200 queued（`user_id=本人`）→ worker success（`row_count=3`）；列表 200 可见本人任务；签名 URL 200（`expires_in_seconds=600`）；下载 CSV 200 `text/csv`（22 列表头 + 3 行，08-10 行 `18000,3,0`）；成功审计 `export.create/export.download_url/export.download` 齐全；overview/goods/category/distributors/users 全 403 无指标、失败审计 ≥5 条 |
| 3. 超管正常 + 他人隔离 + 分类范围回归 | 通过 | `BE-00`/`BE-11..13`：超管创建/列表/URL 正常；另一仅导出账号列表 0 条（看不到他人任务），URL/下载/重试均 403 且写 `export_owner_only` 日志（3 条），自身可创建 200；分类范围角色 overview 200 scoped（GMV 75000）、`scope=all` 403、越权下钻 403、导出列表 200、越权分类导出 403、授权范围导出 200（`scope_filter` 固化 9102） |
| 4. 首轮 07 总结论抽查（口径/跨页/原表/版本/归档/缺失） | 通过 | `SPOT-01`/`SPOT-02`：overview GMV 90000/退款 16000/净 74000/客单 6923/退款率 1778/新增 7/佣金 5650；商品/分类合计 90000、分销 5650、用户 GMV 90000/新增 7；原表 SQL `rawGmv=90000/rawRefund=16000/rawNewUsers=7` 一致；P1 维度退款率 1200bps；08-19 legacy v2=8000；2023-12-01..03 归档可查 37035；08-10..20 缺 08-20 |
| 5. 仅 read 前端：侧栏入口 / 直达深链 / 页内 Tab 三路径 | 通过 | `UI-01..06`：三路径均进入标准 403 页（`forbidden-card`），`forbidden-perm=analytics:export`，`forbidden-apply-hint` 含「申请…analytics:export」说明；无「服务端不返回任务列表」「查看完整 403 页面」、无旧 `export-forbidden` 面板与 `export-table`；无「返回来源页」死循环按钮（仅「返回数据总览」+「切换账号登录」）；点击「返回数据总览」回到可访问总览（指标区渲染、URL 非 403）；三路径期间对 `/admin/analytics/exports` 的 POST 次数=0（旧主动创建副作用已移除） |
| 6. 仅 export 前端：列表 / 创建 / 下载 CSV / 看板 403 | 通过 | `UI-07..10b`/`UI-12`：直达导出中心正常渲染列表（非 403，仅本人任务、不含超管任务）；弹层创建 overview 08-10..13 → 成功行 → 浏览器下载 `EXP-*.csv`（表头 `stat_date,gmv,paid_orders…`）；访问看板 → 403 页 `analytics:read` + 申请说明、无指标卡、无误导文案；无读账号看板 403 同样展示申请说明且无指标泄露；新观察 `OBS-07-06`：无 read 账号在 analytics:read 403 页点「返回数据总览」会回到同一 403（read 账号导出 403 返回总览正常） |
| 7. 超管前端回归 + 异常 | 通过 | `UI-11`/`UI-ERR`：超管导出中心正常显示列表（含超管任务）、无 403；全程 `pageerror=0`，console 7 条均为刻意 403 资源错误（非未捕获异常） |
| 8. 定向后端套件与格式 | 通过 | `cargo test -p shop-api --test analytics_tests` **25 passed / 0 failed**（含 `anl_d07_01_export_list_requires_export_permission` 与更新后的 `anl_e01_e02_permission_denied_and_logged`，`logs/51-analytics-tests-aed7bc6.log`）；`cargo fmt --all -- --check` 通过（`logs/52-cargo-fmt-aed7bc6.log`） |

- **备注**：D-07-01 修复与首轮建议一致（列表 `require_export` + 前端不再合成 403/不再主动 POST），并额外补齐侧栏导出中心入口与标准 403 页申请说明；`ForbiddenView` 对导出 403 排除 `from=/admin/analytics/exports` 回跳，read 账号无循环按钮。仅发现 1 项低风险观察 OBS-07-06（无 read 账号看板 403 页「返回数据总览」轻微循环），不影响权限边界、无越权或数据泄漏，不阻断。本轮未重跑全量 457 项 `cargo test` / 186 项 e2e（按 CTO 要求）；首轮结果保留于 07.1–07.6。未改产品代码、迁移与冻结文档，未触碰 1224/1221，未发布，仅更新本文件。
- **证据路径（定向复验）**：`/home/trae/qa07-evidence/`：`reverify07_d01.mjs`、`reverify07_d01_report.json`（30/30 通过）、`logs/50-reverify07-d01.console`、`logs/51-analytics-tests-aed7bc6.log`（25/25）、`logs/52-cargo-fmt-aed7bc6.log`、`logs/40-cargo-build-aed7bc6.log`、`logs/42-harness-build-aed7bc6.log`、`logs/41-npm-ci-aed7bc6.log`、`screens/rv07-read-sidebar-403.png`、`rv07-read-deeplink-403.png`、`rv07-read-tab-403.png`、`rv07-export-only-exports.png`、`rv07-export-only-dashboard-403.png`、`rv07-no-read-403.png`。

## 压测过载修复独立复核（2026-12-26，main `41acea0`，压测过载修复 28 文件）

- **结论：本轮压测过载修复独立复核通过（无阻断缺陷）；保留 1 项中低风险观察（营销广告后台路径仍有持事务再取池）与 5 项低风险观察，不阻断。** 独立复核对象 `main = 41acea0`（`41acea0732f5585829e912b6b7ab7b73abc49b55`）；未改产品代码、迁移与冻结文档，未触碰 1224/1221，未发布，仅原位更新本文件。独立结论：①热路径（读、下单、支付回调、取消、退款、库存、素材、装修、社区、商品）已消除「持事务/连接再取池」；②支付回调「订单置已支付 + 支付流水 + 库存扣减 + 副作用任务」确为同一事务；③`order_side_effect_task` 持久任务 + 10s 补偿 worker 幂等、指数退避、可观测，失败不静默丢失；④全新隔离库独立实测：连接池=5 与默认 10 下 100/300 并发读写全部 0 错误、0 `pool timed out`、0 WARN/ERROR（另以 release 二进制池=5 补测 300 并发读写 0 错误、0 池超时）；⑤三种故障注入（支付扣减失败/客户端中断、营销网关失败、客户端超时取消）33/33 检查通过，无已支付未扣减/无主锁定/缺入账；⑥对账 33 项（含 06 的 28 项 + 新增 5 项副作用一致性）在压测后 33/33 通过，硬约束 0 违例；⑦回归 `cargo test --workspace` 465/465、`npm run test:e2e` 186/186 通过。
- **独立环境与可复现性**：全新隔离 PG 17.12（`127.0.0.1:55450`，`/tmp/qa-perf-pgdata`，`perf_migrator` 迁移 / `perf_app` 仅 DML 已实测无 CREATE 权限）；独立构建 debug `shop-api`（`/home/trae/qa-perf-target/debug/shop-api`，SHA-256 `972b772ee8c174f8467c7432a29fd01f95e222d9dec4acdf57d07d839dd929a0`，rustc 1.96.0）；全新库 `hope_qa_perf` 14 条迁移（含 `20261226230000_order_side_effect_task`，up→down→up 实测可逆：down 后表 0、up 后表 1 且索引存在）；经真实 HTTP 接口造数 500 在售商品 / 2,000 SKU（每 SKU 初始 100,000）/ 10 个二级分类 / 400 C 端用户与地址 / 首页装修 4 区块（14,102 B）；`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`MARKETING_ADAPTER=internal`、`COMMISSION_ADAPTER=mock`、`DISTRIBUTION_WECHAT_ADAPTER=mock`、未设 `REDIS_URL`（NoopCache 直读 DB）、OSS 占位不可达、本地模拟支付签名（非真实微信）。压测器为自写 Node 22 闭合常量 VU 脚本（未复用/未修改 06 脚本），读 首页:列表:详情=1:3:6、思考 50ms，写 下单→本地模拟签名→真实 `/mp/payments/wechat/notify`、70% 落前 20 商品（80 SKU）/30% 均匀 2,000 SKU、思考 300ms；每档预热 8s（丢弃）+ 稳态 15s；单机 4 vCPU 配额 / 10 GiB，压测器与 SUT 同机。
- **1. 代码复核（逐项）**：
  1. **嵌套获取扫描**：库存（`internal.rs` 全部 `_on` 版本，`lock/deduct/release` 包装方法事务内只调 `_on`、提交后写日志）、订单（`mp_create_order` 分销员解析在事务前、单连接 + `ensure_terms_accepted_on` + `quote_contract_on(&mut tx)` + `lock_stock_on(&mut tx)`，`drop(conn)` 后才读详情；支付/退款/售后/后台取消/超时取消均单事务 `_on`，副作用在提交后执行）、素材（`resolve_assets_on`/`sync_references_on`，独立方法自开事务内复用同连接）、装修（`prepare_blocks_on`/`prepare_nav_items_on`/`sync_page_refs_on`/`sync_nav_refs_on`/`sync_shop_refs_on`，`state.rs` 已注入 `with_asset_service`；补偿 `sync_*` 仅在 rollback/commit 失败后调用）、社区（`sync_topic_refs_on`，已注入 `with_realtime_assets`；`prepare_topic`/`resolve_assets_required` 在事务前）、商品（`fetch_stock_on`/`resolve_images_on`/`sync_asset_references_on`/`submit_initial_stock_on` 复用调用方连接，`shop-api.rs` 已注入 `with_realtime_inventory`/`with_realtime_assets`；图片解析在事务前）均未发现热路径嵌套取池。**仍存在 1 处**：[ads.rs](crates/infra/src/marketing/ads.rs#L103-L140) `admin_create_ad`（事务开启后调用 `sync_ad_refs` → `AssetService::sync_references` 再开事务）与 [ads.rs](crates/infra/src/marketing/ads.rs#L208-L247) `admin_update_ad` 同型，未使用 `_on`；实测（见下）可复现池超时，属后台配置路径、非本次压测热路径。另有接线依赖观察：`ProductService::fetch_stock_on`/`sync_asset_references_on` 在未注入 realtime 服务时回退网关取新连接（`shop-api` 已注入，生产入口安全）。
  2. **连接池上限与获取超时**：[db.rs](crates/infra/src/db.rs) `DbConfig::from_env`：`DATABASE_MAX_CONNECTIONS` 默认 10、clamp 1–64（超限 warn）；`DATABASE_ACQUIRE_TIMEOUT_SECS` 默认 3、clamp 1–30（clamp 无 warn）；`DATABASE_CONNECT_TIMEOUT_SECS` 默认 5、clamp 1–30；`create_pool` 使用 `max_connections`、`acquire_timeout`、`test_before_acquire(true)`、`connect_timeout`（超时映射 `PoolTimedOut`）。依据见 TECH §18：默认保持 10 不靠放大池掩盖重入；生产池上限与 PG `max_connections` 配比仍待按部署规格核定（PROJECT PERF-01 ③）；06 原脚本设 100 会被 clamp 到 64 并 warn（TECH 已注明）。
  3. **支付回调与库存扣减同事务**：[payment.rs](crates/infra/src/order/payment.rs#L383-L521) `pending_pay` 分支同事务执行订单置 `paid`、写 `payment`、逐项 `deduct_stock_on(&mut tx)`、`ensure_side_effect_tasks_on(&mut tx)`、写订单日志并 commit；扣减任一失败整体 rollback（订单保持 `pending_pay`、无 payment、无 deduct、无任务、余额不变），写 `inventory_deduct_failed` open 异常与告警日志并返回非 2xx 供微信幂等重试；重试成功仅一笔 payment/一次扣减，重放返回 `idempotent_success`。取消订单重复回调沿用 `cancelled_order_paid` 自动退款/人工异常流程。
  4. **`order_side_effect_task` 补偿 worker**：迁移 `20261226230000` 建表（唯一 `(order_no, task_type)`、索引 `(status, next_retry_at, id)`）；任务在支付事务内落库；提交后 `drive_paid_side_effects` 立即执行（每任务最多 3 次尝试），成功在短事务内回写订单 `point_awarded` 或 `l1/l2_bps/amount` 并置 `completed`；失败 `attempts+1`、退避 `30s×2^(min(attempts,6)-1)` 上限 1800s、写 `last_error`（500 字）、保持 `pending`，并写 `order_anomaly`（`marketing_paid_failed`/`commission_snapshot_failed`）、error 告警日志、订单日志 `side_effect_failed`、回调响应 `anomaly=side_effect_failed`；`shop-api` 每 10s 执行 `process_side_effect_compensations`（`pending AND next_retry_at<=now LIMIT 50`），失败/异常写 error 日志。下游幂等键 `paid:{order_no}`（`marketing_order` 唯一）/`snapshot:{order_no}`（`commission_snapshot` 冲突忽略）保证至少一次执行不重复入账；失败不静默丢（任务持久 + 异常 + 日志）。观察项见下。
- **2. 独立压测实测（debug 构建，8s 预热 + 15s 稳态，单机同机，未上 Redis）**：

| 连接池 | 场景 | 并发 | 稳态样本 | 错误率 | 吞吐 | P50 / P95 / P99 (ms) | 应用日志 `pool timed out` |
|---|---|---|---|---|---|---|---|
| 5（`DATABASE_MAX_CONNECTIONS=5`，默认获取超时 3s） | 读（1:3:6） | 100 | 26,344 请求 | 0.00% | 1,750.2 QPS | 5.0 / 18.9 / 36.0 | 0 |
| 5 | 读 | 300 | 28,237 请求 | 0.00% | 1,860.9 QPS | 74.6 / 428.4 / 473.1 | 0 |
| 5 | 写（下单→回调→扣减/副作用） | 100 | 2,343/2,343 链 | 0.00% | 151.4 链/s | 链 355.8 / 497.9 / 597.3；下单 P95 225.0；回调 P95 299.4 | 0 |
| 5 | 写 | 300 | 2,379/2,379 链 | 0.00% | 148.7 链/s | 链 1,747.9 / 2,074.8 / 2,116.2；下单 P95 1,014.8；回调 P95 1,291.2 | 0 |
| 默认 10（未设环境变量，获取超时 3s） | 读 | 100 | 26,517 请求 | 0.00% | 1,761.0 QPS | 4.9 / 16.1 / 27.9 | 0 |
| 默认 10 | 读 | 300 | 28,685 请求 | 0.00% | 1,890.3 QPS | 71.6 / 409.5 / 450.4 | 0 |
| 默认 10 | 写 | 100 | 2,749/2,749 链 | 0.00% | 178.7 链/s | 链 238.1 / 522.2 / 577.9；下单 P95 205.0；回调 P95 293.4 | 0 |
| 默认 10 | 写 | 300 | 2,973/2,973 链 | 0.00% | 184.9 链/s | 链 1,309.7 / 1,550.1 / 1,579.1；下单 P95 742.2；回调 P95 952.1 | 0 |

  - 两轮压测期间应用日志 `database error`=0、`WARN/ERROR`=0、5xx=0、4xx=0、网络错误=0、回调 `anomaly`=0；与 06 首轮（池=100 时 300/500 并发预热即 `pool timed out`、错误率 5.15%–97.44%）形成对照：小池 5 与默认 10 在 100/300 并发下均未出现池超时。
  - **release 补测（`/home/trae/qa-perf-target/release/shop-api`，SHA-256 `67d3d03190f547ae7de4b67806b52e4b30070f56840bfb9693adb5ae65be97e4`，池=5，300 并发，8s+15s）**：读 29,792 请求 0 错误 1,964.4 QPS，P50/P95/P99 68.3/401.0/430.1 ms；写 2,417/2,417 链 0 错误 148.8 链/s，链 P50/P95/P99 1,699.4/2,036.7/2,084.1 ms（下单 P95 970.4、回调 P95 1,298.0）；`pool timed out`=0、`WARN/ERROR`=0；对账除 4 条注入故障遗留 open 异常外无新增违例（19,772 笔已支付订单全部一致）。注：吞吐与 debug 接近，主因单机 4 vCPU 下压测器/SUT/DB 争用，进一步印证不能据此给容量结论。
  - 对账（只读 SQL，自写 33 项）：池=5 压测后 **33/33 通过**（7,316 笔已支付订单：payment/deduct/lock/marketing_order/commission_snapshot 各 7,316，`order_side_effect_task` 全部 completed，anomaly 0，locked 0，`on_hand` 恰减 7,316）；默认 10 压测后累计 **33/33 通过**（16,004 笔已支付订单，同上全部一致；无负库存、无超卖、订单号唯一、流水连续、释放/退款对账 0 违例）。
- **3. 故障注入（独立脚本 + PG 触发器注入，不改产品代码；33/33 检查通过）**：
  - **F1 支付回调后扣减失败**：对目标订单 `inventory_ledger(deduct)` 注入异常 → 回调返回非 2xx；订单保持 `pending_pay`、payment=0、deduct=0、`order_side_effect_task`=0、`on_hand/locked` 回滚不变、无 marketing/growth/commission；写入 `inventory_deduct_failed` open 异常。移除故障后同一 `transaction_id` 重试 200 `success`：订单 `paid`、payment=1、deduct=1、两任务 completed、marketing_order/growth_ledger/commission_snapshot 各 1、`point_awarded>0`、余额 `on_hand-1 / locked 恢复`；再次重放 200 `idempotent_success` 且无重复扣减/入账。
  - **F1b 支付回调客户端中断**：对目标订单扣减注入 0.8s 延迟，客户端 120ms 超时断开 → 服务端保持原子态（实测回滚为 `pending_pay`、payment=0、deduct=0、任务=0、余额回滚），未出现已支付未扣减；同交易号重试收敛为 `paid` 且仅一次扣减。
  - **F2 营销网关失败 + 补偿 worker**：对目标订单 `marketing_order` 插入注入异常 → 回调 200 `result=success`、`anomaly=side_effect_failed`，订单 `paid` + payment + deduct 已提交；`marketing_paid` 任务 `pending`、attempts=1、`next_retry_at>now`、`last_error` 非空；`commission_snapshot` 任务 completed；`marketing_paid_failed` open 异常与 `side_effect_failed` 订单日志落库；移除故障后 10s 补偿 worker 自动恢复（实测等待 36s，30s 退避 + ≤10s 轮询），marketing_order/growth/积分恰一次，继续等待 12s 无重复。
  - **F3 客户端超时取消（下单）**：对目标 SKU `order_item` 插入注入 0.6s 延迟，12 并发下单客户端 120ms 超时全部中断 → 0 笔提交订单、0 无主锁定流水、locked 与订单一致、余额不变；移除故障后正常下单成功，用户取消写 `lock,unlock` 且余额恢复，重复取消幂等。
  - **F4 退款对账**：支付→发货→确认收货→仅退款售后审批 → 订单 `refunded`、`refunded_amount=pay_amount`、退款 success、库存流水仅 `lock,deduct`（不产生 unlock/不回补库存）、余额与退款前一致。
  - 故障后只读对账 31/33 通过：仅 `inventory_release_failed_anomalies`=2、`open_anomalies_total`=4（两次故障测试各遗留 2 条注入故障产生的 `inventory_deduct_failed` / `marketing_paid_failed` open 异常），其余硬约束与订单级核对均 0 违例。
- **4. 回归（各独立复跑一次）**：`cargo test --workspace`（独立库 `hope_qa_test`，测试自建 schema 应用 14 条迁移）**465 passed / 0 failed / 0 ignored（23 个测试二进制）**，含 `ord_e_24`..`ord_e_29`、`mkt_order_concurrent_create_real_gateway_with_pool_five_no_pool_timeout`、`default_pool_bounds_are_reasonable`、`order_migration_down_then_up_reversible`；`npm run test:e2e`（全新隔离库 `hope_qa_e2e` + 独立种子超管 + `seed-demo.mjs` + 经真实上传流程写入 8 张 800×800 PNG 素材 + 本地 OSS 替身 + 三端服务）**186 passed / 0 failed，`fontViolations=[]`，EXIT=0**；e2e 期间后端日志 `pool timed out`=0、无 `database error`（35 条请求级 WARN、2 条权限 WARN、1 条订单异常告警为用例刻意负向断言）。**与首轮 07 结论不冲突**：07 为数据分析模块（权限与口径），本轮未改动该模块路径；硬约束（无负库存、无超卖、订单号唯一、取消释放与退款对账）与 03/04/08 既有结论一致，本轮独立对账 0 违例。
- **5. 缺陷与观察项（无阻断）**：

| 编号 | 级别 | 状态 | 说明与证据 |
|---|---|---|---|
| OBS-PERF-05 | 中低（观察） | **已关闭**（17e172d 修复；7c1e927 测试对齐；2026-12-26 定向复验通过） | 营销后台广告创建/更新曾持事务再取池（[ads.rs](crates/infra/src/marketing/ads.rs#L103-L140)、[ads.rs](crates/infra/src/marketing/ads.rs#L208-L247) `sync_ad_refs` 未走 `sync_references_on`）。实测池=5、20 并发创建广告 + 0.5s 素材引用延迟：15/20 返回 503 `ASSET_SERVICE_ERROR`/500 `INTERNAL_ERROR`，应用日志 15 次 `pool timed out while waiting for an open connection`；无数据不一致。**17e172d 已改 `sync_ad_refs_on(&mut tx)` → `realtime_assets.sync_references_on(&mut tx)` 同事务复用连接；7c1e927 将 TestEnv 显式对齐 `acquire_timeout(3s)` 并拆分为三条用例。最终定稿依据：嵌套取池已消除；独立素材 20 并发 20/20（2.29s、0 池超时、20 素材 ref_count 均为 1）；共享素材 50ms 真实延迟 20 并发 20/20（独立 HTTP 1.09s、0 池超时、引用/ref_count 一致）；三用例单独复跑 3/3 通过；失败回滚无半条数据。关闭。** |
| OBS-PERF-03 | 低（观察） | 待后续优化 | 补偿 worker 扫描 `pending AND next_retry_at<=now` 未 `FOR UPDATE SKIP LOCKED`/无认领状态，且任务默认 `next_retry_at=now`，与请求提交后立即驱动存在竞态：16,004 订单中 112 个 commission 任务、64 个 marketing 任务 attempts=2（均在创建后 ≤1.04s 内 completed），下游幂等键保证账实一致（0 违例、0 异常）；多实例部署会放大重复执行。建议认领任务或初始 `next_retry_at` 延后 |
| OBS-PERF-02 | 低（观察） | 待后续优化 | 注入故障产生的 `inventory_deduct_failed` / `marketing_paid_failed` open 异常在重试成功/补偿完成后未自动置 resolved（F1 重试成功、F2 worker 恢复后仍各留 1 条 open），需人工核销；且扣减失败每次回调重试会新增一条异常（无幂等去重），运维告警噪声偏大 |
| OBS-PERF-01 | 低（观察） | 待后续优化 | 副作用任务 `last_error` 仅保存通用 `数据库操作失败`（`AppError::internal` 文案），底层 DB 异常仅见应用 error 日志（F2 实测 `last_error=数据库操作失败`）；排障需查日志 |
| OBS-PERF-04 | 低（观察） | 待后续优化 | 重放回调时 `load_side_effect_tasks_on` 不过滤状态，已完成任务会被再次驱动；若下游瞬时失败，`record_side_effect_task_failure` 会把已完成任务重置为 pending 并记异常（幂等键保证不重复入账），可能产生误报异常 |
| OBS-PERF-06 | 低（观察） | 说明 | `ProductService::fetch_stock_on`/`sync_asset_references_on` 在未注入 realtime 库存/素材服务时回退网关取新连接；`shop-api.rs` 已注入，生产入口无嵌套；后续新增入口需保持注入 |
| OBS-PERF-07 | 说明 | 设计边界 | 支付回调扣减失败依赖微信幂等重试；若重试窗口耗尽仍失败，订单保持 `pending_pay`（30 分钟后超时取消释放锁）并保留 `inventory_deduct_failed` 异常待对账（与 TECH §18.3、PROJECT PERF-01 ④ 一致，非缺陷） |

- **6. 结论口径（通过判定 / 容量边界 / 历史数据）**：
  - **本轮修复可判通过**：核心过载根因在热路径已消除，支付-库存同事务与副作用持久补偿经独立故障注入验证，池=5/默认 10 下 100/300 并发读写 0 池超时 0 错误，对账与硬约束 0 违例，465 项 Rust 测试与 186 项 e2e 通过；无阻断缺陷。OBS-PERF-01..06 不阻断，建议后续排期处理（优先 OBS-PERF-05）。
  - **容量结论仍不成立**：本轮主测为 debug 构建（另含 release 二进制池=5 的 300 并发补测，吞吐与 debug 接近，主因同机争用），单机 4 vCPU、压测器/SUT/签名同机、未部署 Redis（NoopCache 直读 DB）、本地 mock 微信登录/支付、仅 8s 预热 + 15s 稳态短窗口，未覆盖 30s+180s 长窗口、混合读写、后台并发、热点 SKU 极限、长稳与真实微信/Redis/隔离压测机；故仅证明「无池超时/无三类不一致」，不得据此给出生产 QPS/P95 或容量达标结论。生产连接池上限（默认 10、硬上限 64）与 PG `max_connections` 配比、Redis 启用后容量、隔离压测机复测仍需后续按批准模型执行。
  - **历史 55/17/81 需运维对账单独处理**：修复前压测（`c6e1cfa`）中止窗口遗留的 55 笔已支付未扣减、17 笔无主锁定、81 笔已支付缺营销入账（及 45 个 SKU 扣减不一致、55 笔 pending_pay 遗留锁定）属旧版本数据，本轮修复不自动改写历史记录；与 PROJECT PERF-01 ① 一致，须由运维按对账流程单独核销/清理。本轮隔离库为全新库，不涉及历史数据。
- **证据路径**：`/home/trae/qa-perf-evidence/`：`scripts/`（`qa_lib.mjs`、`seed_perf.mjs`、`load_read.mjs`、`load_write.mjs`、`reconcile.mjs`、`fault_tests.mjs`、`ad_nesting_test.mjs`、`start_perf.sh`、`start_e2e.sh`）、`work/`（`catalog.json`、`tokens.json`、`read_pool{5,10}_{100,300}.json`、`write_pool{5,10}_{100,300}.json`、`read_release_pool5_300.json`、`write_release_pool5_300.json`、`reconcile_pool5.json`、`reconcile_pool10.json`、`reconcile_after_faults.json`、`reconcile_release.json`、`fault_tests.json`、`ad_nesting.json`）、`logs/`（`01-build-debug.log`、`04-migrate-*.log`、`10..13-*.log` 池=5 压测、`14-reconcile-pool5.log`、`20..23-*.log` 默认池压测、`24-reconcile-pool10.log`、`30b-fault-tests.log`、`31-reconcile-after-faults.log`、`40-cargo-test.log`、`41-migrate-migtest.log`、`50..56-*.log` e2e、`60d-ad-nesting-slow20.log`、`61-build-release.log`、`70..72-*.log` release 补测、`app-*.log`）、`oss_stub.mjs`、`seed_assets.mjs`；隔离 PG 数据目录 `/tmp/qa-perf-pgdata`（端口 55450）；独立构建目标目录 `/home/trae/qa-perf-target`。

## OBS-PERF-05 定向复验（2026-12-26，main `17e172d` / 文档 `77eecef`，不重跑全量）

- **结论：OBS-PERF-05 的「营销广告后台持事务再取池」根因已修复并确认消除（代码 + 独立素材并发 20/20 + 引用失败整体回滚通过）；但按本轮指定的验收场景（池上限 5、20 并发创建/更新各 10 + 素材引用 0.5s 延迟）在应用默认获取超时 3s 下未达「20/20 成功、无 pool timed out」——混合 10 创建+10 更新 18/20（2 次 500、3 次 pool timed out）、同基线广告形态 12/20（8 次 503）、20 创建同素材 13/20（7 次 pool timed out），数据均一致无半条；仅当获取超时改为 30s（sqlx 默认，等于新增用例 TestEnv 的实际值）时 20/20、0 池超时（约 10.2s）。新增用例真实存在且单跑通过（11.31s），但其 TestEnv 连接池未设置 `acquire_timeout`（sqlx 默认 30s），与生产默认 `DATABASE_ACQUIRE_TIMEOUT_SECS=3` 不一致，不能证明默认 3s 下无池超时。因此：**OBS-PERF-05 嵌套取池缺陷关闭；本轮定向复验整体不判通过，新增 OBS-PERF-08（中低，待决策）**。**未改产品代码、迁移与冻结文档，未触碰 1224/1221，仅原位更新本文件。**
- **复核对象与环境**：`17e172d`（修复 + 回归；`git diff --stat 41acea0 17e172d` 仅 6 文件：`crates/infra/src/marketing/ads.rs`、`marketing/mod.rs` 注释、`crates/api/tests/common/mod.rs`、`marketing_tests.rs`、`PROJECT.md`、`TECH.md`，**热路径（订单/库存/商品/装修/社区）产品代码零改动**）。独立导出源码 `/home/trae/qa-perf-src` 构建 debug `shop-api`（SHA-256 `1f96589fe9aa15421f405035ffe360a92b6f39d7b50bb2a274aa4f6a1f81f25d`）；全新隔离库 `hope_qa_perf`（14 迁移、`perf_migrator`/`perf_app` 分离）+ 500 商品 / 2,000 SKU / 400 用户；`DATABASE_MAX_CONNECTIONS=5`，除注明外 `DATABASE_ACQUIRE_TIMEOUT_SECS=3`（默认）；`WECHAT_ADAPTER/PAY=mock`、`MARKETING_ADAPTER=internal`、无 Redis。
- **代码核对**：`admin_create_ad`（[ads.rs](crates/infra/src/marketing/ads.rs#L128)）与 `admin_update_ad`（[ads.rs](crates/infra/src/marketing/ads.rs#L236)）已改为 `sync_ad_refs_on(&mut tx, ...)`；`sync_ad_refs_on`（[ads.rs](crates/infra/src/marketing/ads.rs#L338)）在 `realtime_assets` 注入时调用 `AssetService::sync_references_on(conn, "marketing", "ad", ...)` 复用调用方事务连接，`state.rs` 已 `with_realtime_assets(assets.clone())`；仅未注入的测试替身路径保留内存网关补偿，且仅在失败/提交失败后触发。未再发现该路径持事务取新连接。
- **定向复验结果（独立脚本 + PG 触发器，池=5）**：

| 场景（池=5） | 获取超时 | 结果 | 广告/引用/ref_count | 日志 `pool timed out`（新增） |
|---|---|---|---|---|
| M1：20 并发创建，20 个**各自独立**素材，0.5s 引用延迟 | 3s（默认） | **20/20 成功**，2,290 ms | 20 广告 / 20 引用 / 每素材 ref_count=1，0 不匹配 | **0** |
| M2：20 并发创建，共用 1 个素材，0.5s 引用延迟 | 3s（默认） | **13/20**（3×500 `INTERNAL_ERROR` + 4×503 `ASSET_SERVICE_ERROR`），6,668 ms（另一次 14/20、6 超时） | 成功数=广告数=引用数=ref_count=13，无半条/无孤儿 | **7**（另一次 6） |
| M3：10 并发创建 + 10 并发更新（A→B，共用素材），0.5s 引用延迟 | 3s（默认） | **18/20**（10 创建 + 8 更新；2 更新 500），9,203 ms（另一次 19/20、2 超时） | 增量与成功数一致（refA=11/行 11、refB=8/行 8、mismatch=0、无半条） | **3**（另一次 2） |
| M3b：10 并发创建 + 10 并发更新**同一条基线广告**（A→B，与新增用例同形） | 3s（默认） | **12/20**（10 创建 + 2 更新；8 更新 503），6,054 ms | refA=10/行 10、refB=1/行 1，基线广告与引用均指向 B，无半条 | 新增 8 次请求失败（日志累计） |
| M2/M3 重跑（同上场景） | **30s**（=TestEnv 实际） | **M2 20/20（10,232 ms）、M3 20/20（10,198 ms）** | 全部一致（20 广告/20 引用/ref_count 与成功数一致） | **0** |
| M4：引用写入注入异常（素材 C） | 3s（默认） | 创建返回非 2xx：无广告行/无引用/ref_count 不变；更新返回非 2xx：广告 `asset_id/image_url/title`、引用、ref_count 全部不变；移除故障后重试创建+更新成功且计数一致 | 全程无半条数据/无孤儿引用 | — |

  - **残留失败根因（非嵌套取池）**：`AssetService::sync_references_on` 对共享素材行执行 `SELECT id, status FROM asset WHERE id = ANY($1) ORDER BY id FOR UPDATE`，并在同一事务内持有该行锁执行 `asset_reference` 插入（触发器 `pg_sleep(0.5)`）；应用日志可见 `slow statement ... SELECT id, status FROM asset ... FOR UPDATE elapsed≈2.0s`，随后在 `pool.begin()`（`marketing database error ... pool timed out`）或前置 `resolve_assets_required`（503 `ASSET_SERVICE_ERROR`）触发 3s 获取超时。池=5 时 1 个持锁事务 + 4 个持连接等行锁，其余排队等待连接；每 0.5s 释放一个连接，排队超过 3s 即超时；把获取超时调到 30s 即 20/20（总耗时约 10s = 20×0.5s 串行），与新增用例 11.31s 吻合。
  - **新增用例核对**：`mkt_ad_concurrent_create_update_pool_five_slow_asset_refs_no_pool_timeout` 真实存在于 [marketing_tests.rs](crates/api/tests/marketing_tests.rs)；单独执行 `cargo test -p shop-api --test marketing_tests mkt_ad_concurrent_create_update_pool_five_slow_asset_refs_no_pool_timeout -- --nocapture` → **1 passed / 0 failed / 13 filtered，11.31s，EXIT=0**。其 `TestEnv` 连接池为 `PgPoolOptions::new().max_connections(5)`（[common/mod.rs](crates/api/tests/common/mod.rs#L910-L916)）**未设 `acquire_timeout`**，sqlx 默认 30s；生产 `create_pool` 默认 3s。因此该用例通过不覆盖生产默认 3s 获取超时下的池超时。
- **热路径抽查（未重跑全量）**：`git diff` 确认订单/库存/商品/装修/社区产品代码零改动；固定版实跑：下单→支付回调→`paid`+扣减 1 条+两副作用任务 completed+marketing_order 1 条；取消写 `lock,unlock`、重复取消幂等、余额与已支付扣减一致；50 VU 读 5s 4,689 请求 0 错误 P95 7.82 ms、50 VU 写 5s 602/602 链 0 错误链 P95 296.9 ms（池=5，期间无新增 `pool timed out`）；只读对账 33/33 通过（无负库存/超卖/重号/缺扣减/缺入账）。未发现回退。
- **缺陷与观察项（新增）**：

| 编号 | 级别 | 状态 | 说明与建议 |
|---|---|---|---|
| OBS-PERF-08 | 中低（观察/待决策） | **已知边界、按此接受（关闭）** | 现象（17e172d 定向复验）：20 并发共用同一素材 + 注入 0.5s 极端引用延迟 + 池上限 5 + 默认 3s 获取超时下仅 13/20 成功（混合场景 18/20、同基线 12/20），其余非 2xx/`pool timed out`；根因为 `AssetService::sync_references_on` 对共享素材行 `FOR UPDATE` 串行持锁导致连接排队，非嵌套取池；失败事务整体回滚、无脏数据、`ref_count` 与成功数一致。**按 TECH §18.5 与 PROJECT §7 口径接受为已知边界**：仅影响后台广告配置路径（非压测/交易热路径），不改锁粒度；测试已显式 `acquire_timeout(3s)` 对齐生产默认，0.5s 极端延迟用例仅断言失败全回滚且计数一致；生产须按 PostgreSQL 连接预算同时配置 `DATABASE_MAX_CONNECTIONS` 与 `DATABASE_ACQUIRE_TIMEOUT_SECS`（连接上限与获取超时联合覆盖慢依赖排队），若后台广告并发配置成为高频场景再评估锁粒度 |

- **OBS-PERF-05 状态**：原「持事务再取池」缺陷已修复并关闭；上述默认 3s 下的共享素材行锁排队问题经 03 拆分用例与口径确认后归入 OBS-PERF-08「已知边界、按此接受」，最终定稿见下节。
- **证据路径**：`/home/trae/qa-perf-evidence/`：`scripts/obs_perf_05_matrix.mjs`、`work/obs_perf_05_matrix_acq3.json`、`work/obs_perf_05_matrix_acq30.json`、`work/reverify_read_50.json`、`work/reverify_write_50.json`、`work/reconcile_reverify.json`、`logs/81-build-fixed.log`、`logs/86-mkt-ad-test.log`、`logs/87b-matrix-acq3.log`、`logs/88-matrix-acq30.log`、`logs/89-m3b-same-baseline-acq3.log`、`logs/90-reverify-read50.log`、`logs/91-reverify-write50.log`、`logs/92-reconcile-reverify.log`、`logs/app-fixed-pool5-acq3.log`、`logs/app-fixed-pool5-acq30.log`；源码导出 `/home/trae/qa-perf-src`（`17e172d`）；独立构建目录 `/home/trae/qa-perf-target`。

## 最终定稿（2026-12-26，main `7c1e927` / 文档 `7924d59`，仅改 QUALITY.md）

- **定稿结论（原文）**：**本轮压测过载修复整体通过（无阻断缺陷）。** 修复基线 `41acea0`（连接池重入消除、支付-库存-营销最终一致）+ `17e172d`（OBS-PERF-05 营销广告后台同事务复用连接）经独立复核通过；`7c1e927` 将测试池显式对齐生产默认 3s 获取超时并拆分广告并发回归，独立确认：**OBS-PERF-05 关闭**（嵌套取池已消除；独立素材 20 并发 20/20；共享素材 50ms 真实延迟 20 并发 20/20；失败整体回滚无半条数据）；**OBS-PERF-08 标为「已知边界、按此接受」**（口径引用 TECH §18.5 与 PROJECT §7：仅后台广告配置路径，共享素材行锁 + 极端慢依赖 + 池上限 5 + 默认 3s 获取超时下部分请求非 2xx/`pool timed out`，失败整体回滚无脏数据；生产须按 PostgreSQL 连接预算联合配置 `DATABASE_MAX_CONNECTIONS` 与 `DATABASE_ACQUIRE_TIMEOUT_SECS`）；OBS-PERF-01..04/06/07 为低风险观察/说明项，不阻断。**容量结论仍不成立**：本轮为 debug 主测 + release 池=5 补测，单机 4 vCPU、压测器/SUT 同机、未部署 Redis、本地 mock 微信登录/支付、仅 8s 预热 + 15s 稳态短窗口，未覆盖 30s+180s 长稳、混合读写、后台并发、热点 SKU 极限与真实微信/Redis/隔离压测机，不得据此给出生产 QPS/P95 或容量达标结论；生产连接池上限（默认 10、硬上限 64）与获取超时（默认 3s、上限 30s）需按部署规格联合核定。**历史 55/17/81 由运维对账单独处理**：修复前压测（`c6e1cfa`）中止窗口遗留的 55 笔已支付未扣减、17 笔无主锁定、81 笔已支付缺营销入账（及 45 个 SKU 扣减不一致、55 笔 pending_pay 遗留锁定）属旧版数据，修复不自动改写，需运维按对账流程单独核销/清理（PROJECT §7 PERF-01 ①），不影响本轮验收。
- **7c1e927 核对（独立）**：`git diff --stat 77eecef 7c1e927` 仅 4 文件：`crates/api/tests/common/mod.rs`（+2 行 `.acquire_timeout(3s)` 对齐生产默认）、`crates/api/tests/marketing_tests.rs`（拆分 3 条广告并发用例）、`TECH.md`（§18.5 更新）、`PROJECT.md`（§7 更新）；**产品代码自 `17e172d` 起零改动**。三条用例真实存在并分别单独执行（`TEST_DATABASE_URL` 独立库 `hope_qa_test`，测试池=5 + 3s 获取超时）：
  - `mkt_ad_concurrent_pool_five_independent_assets_no_nesting_timeout` → **1 passed / 0 failed / 15 filtered，1.32s，EXIT=0**（20 个独立素材、10 创建 + 10 标题更新，20/20 成功，20 广告/20 引用/每素材 `ref_count=1`，无孤儿引用）。
  - `mkt_ad_concurrent_pool_five_shared_asset_50ms_delay_no_timeout` → **1 passed / 0 failed / 15 filtered，1.72s，EXIT=0**（共享素材 A + 50ms 引用延迟，20 并发 10 创建 + 10 更新 A→B，20/20 成功，`ref_count(A,B)=(10,1)`）。
  - `mkt_ad_concurrent_pool_five_shared_asset_500ms_extreme_delay_keeps_data_consistent` → **1 passed / 0 failed / 15 filtered，5.97s，EXIT=0**（0.5s 极端延迟仅断言失败请求全非 2xx、失败事务整体回滚、`ad_config`/引用/`ref_count` 与成功数一致、无脏数据）。
- **独立 HTTP 复核（共享素材 50ms，池=5，默认 3s 获取超时）**：10 并发创建（素材 A）+ 10 并发更新同一条基线广告（A→B）→ **20/20 返回 200**（10 创建 + 10 更新），总耗时 **1,090 ms**，应用日志 `pool timed out`=0、`WARN/ERROR`=0；`ref_count(A)=10` 与引用行 10 一致、`ref_count(B)=1` 与引用行 1 一致、广告与引用指向 mismatch=0、无孤儿/半条数据。与 17e172d 定向复验的 0.5s 极端场景（13–18/20、失败全回滚）共同界定 OBS-PERF-08 边界：**毫秒级真实延迟 20/20；0.5s 极端慢依赖 + 池=5 + 3s 获取超时下仅部分成功但数据一致**。
- **整体复核证据汇总**：① 池=5 与默认 10 下 100/300 并发读写全部 0 错误、0 `pool timed out`、0 WARN/ERROR（debug；release 池=5 300 并发补测亦 0 错误，见前文）；② 三类故障注入 33/33 检查通过（支付扣减失败/客户端中断、营销失败补偿、客户端超时取消），无已支付未扣减/无主锁定/缺入账；③ 只读对账 33 项压测后 33/33 通过，硬约束（无负库存/超卖、订单号唯一、流水连续、取消释放与退款对账）0 违例；④ `cargo test --workspace` 前轮独立复跑 465/465，本轮 03 报告 468/468（新增/拆分广告并发 3 条，独立单跑 3/3 通过）；`npm run test:e2e` 前轮独立复跑 186/186，03 报告 7c1e927 仍 186/186；⑤ 热路径抽查（下单/支付/取消 + 50 VU 读写 + 对账 33/33）无回退。
- **证据路径（定稿补录）**：`/home/trae/qa-perf-evidence/`：`logs/95-build-tests-7c1e927.log`、`logs/96-mkt_ad_concurrent_pool_five_independent_assets_no_nesting_timeout.log`、`logs/96-mkt_ad_concurrent_pool_five_shared_asset_50ms_delay_no_timeout.log`、`logs/96-mkt_ad_concurrent_pool_five_shared_asset_500ms_extreme_delay_keeps_data_consistent.log`、`logs/97-http-50ms-final.log`、`logs/app-fixed-pool5-final.log`；源码导出 `/home/trae/qa-perf-src`（`7c1e927`）。

## 第四轮独立复核（2026-12-27，初轮对象 main `3362b4d`；D-R4-01 修复后定稿对象 main `6323863`，四批改动 + 回归复跑 + 定向复验）

- **复核结论：四批闭环通过（含 D-R4-01 修复后）。** 依据：初轮复核对象 `main = 3362b4d`（四批改动 `eb3524e` 审计元数据、`b90b9d8` CI 安全门禁、`2af57ad`/`22106a3` 文档回写、`63663bc`/`9a7188a` 小修、`3362b4d` 文档收口）；D-R4-01 由 `6323863` 修复后经本文件**定向复验通过并关闭**，定稿对象为 `main = 6323863`。初轮在本机独立隔离环境实测：批次1 审计元数据指定四条成功日志全部补齐且一致、失败拒绝与 02/09 直写路径未变、历史 NULL 未回填；批次2 安全门禁 `NOT_EXECUTED`(3)/`BLOCK`(2)/`PASS`(0)/`CONFIG_ERROR`(3) 分支均真实生效、真实 npm/cargo 审计与 SBOM 本地跑通、豁免 8 条 ID 与到期日核对一致且新高危阻断成立；批次3 七份需求文档新表述与实现逐条一致、根文档与 QUALITY/PROGRESS 版本引用无旧值残留；批次4 七项小修逐条实测通过；回归 `cargo test --workspace` **474 passed / 0 failed（EXIT=0）**、`npm run test:e2e` **186 passed / 0 failed（EXIT=0，fontViolations=[]）**、字号与 emoji 审计 0 违规。**无阻断项**（不通过条件未触发）；**D-R4-01 已修复关闭**（`6323863`）；保留 **3 项未阻断低风险观察 O-R4-01/O-R4-02/O-R4-03** 与 **1 项 CI 豁免风险 R-R4-01（发布前处置，不阻断本轮门禁验收；`vue` 升级属发布前单独范围，不纳入本轮四批闭环）**，均附证据与复现路径，详见下。未改产品代码、测试、迁移与冻结需求文档（仅原位更新本文件），未触碰 1224/1221，未发布。独立环境：全新 PG 17 实例（127.0.0.1:55443，max_connections=500）+ 全新库 `hope_r4_main`/`hope_r4_test`/`hope_r4_e2e`，迁移账号 `qa_r4_migrator` 与应用账号 `qa_r4_app` 分离（应用无 schema CREATE、`operation_log` 已撤销 UPDATE/DELETE/TRUNCATE、只追加触发器 2 个），`3362b4d` 独立构建 `migrate`/`shop-api`；后端 `WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`MARKETING_ADAPTER=internal`、`DISTRIBUTION_WECHAT_ADAPTER=mock`、本地 OSS PostObject 替身（19030）、真实 admin-web（5173）与小程序 375 预览（5174）。

- **批次1 · 审计元数据 `eb3524e`：通过（D-R4-01 已由 `6323863` 修复并定向复验关闭）。** 初轮真实后端 + 隔离库黑盒探针 `probe_batch1.py` 41 项：39 通过、2 失败（均为 D-R4-01 同源边界，修复后复验通过，见下）。
  - 四条指定成功日志 `ip/user_agent/request_id` 全部非空且与请求/响应一致：`product.create` = `203.0.113.88 / PV-UA-PRODUCT / req-product-create`（响应头 `x-request-id: req-product-create`）；`inventory.initial_stock`（同请求链路）= 同三值；`asset_group.create` = `203.0.113.89 / PV-UA-ASSET / req-asset-group`；`export.create`（07 `POST /admin/analytics/exports`）= `203.0.113.90 / PV-UA-ANALYTICS / req-analytics-export`；库内 `host(ip)` 与 `request_id` 与断言逐项一致。
  - 失败/拒绝与 02/09 直写路径行为不变：无 `analytics:export` 的 `product_ops` 账号（先改密解除首次登录限制）调用 `POST /admin/analytics/exports` → 403 `FORBIDDEN`，日志 `analytics.export.create result=0 error_code=FORBIDDEN` 且三字段 = `203.0.113.91 / PV-UA-DENIED / req-denied`；09 直写 `account.create` = `203.0.113.92 / PV-UA-SETTINGS / req-settings-account`；02 直写 `user.disable` = `203.0.113.93 / PV-UA-USER / req-user-disable`，两条成功日志 `after_json` 手机号均为脱敏（`139****2364`、`138****8294`）且不含明文。
  - 历史空值未被回填：请求前以 SQL 写入历史 NULL 样本行（`id=26`，30 天前），全部探针结束后仍 `NULL|NULL|NULL`；`_sqlx_migrations` 前后均为 14 条（无新增迁移/回填脚本），`operation_log` 只追加触发器 2 个仍在。
  - 中间件缺失 request id 的生成与回写：无 `x-request-id` 请求由中间件生成 16 位 id 并回写响应头，且与网关日志（`product.create`：`40f6de77863393be`）、09 直写日志（`account.create`：`4f5ca96c87d6c7b0`）完全一致（请求头回填生效）。
  - 40/255 截断与非法 IP：60 字符 `x-request-id` 在网关路径与 09 直写路径均截断为前 40 字符，库内 `char_length(request_id)=40` 且响应头为同 40 字符；300 字符 `User-Agent` 截断为 255 字符且前缀一致；`X-Forwarded-For: not-an-ip` → 库内 `127.0.0.1`（默认兜底，非 NULL）；`X-Forwarded-For: 203.0.113.5, 10.0.0.1` → `203.0.113.5`（取首项）；`X-Real-IP: 198.51.100.7`（无 XFF）→ `198.51.100.7`；`X-Forwarded-For: 203.0.113.9:5555` → `203.0.113.9`（去端口）。
  - **D-R4-01 · 低风险缺陷（已修复关闭，`6323863`；原非阻断）**：初轮发现客户端发送**存在但为空/纯空白**的 `x-request-id` 请求头时，`request_context_middleware` 仅以 `headers().get("x-request-id").is_none()` 判断未回填请求头；02/09 直写 handler 再次 `request_meta(&headers)` 时各自重新生成 id，导致**日志 `request_id` 与响应头 `x-request-id` 不一致**（初轮实测 09 `account.create`：空值 响应头 `0305330d2a9e1644` vs 库 `70164fbff6854837`；空白 `"   "` 响应头 `63005edfa2609537` vs 库 `7829684978828efa`；统一网关路径因读取 task-local 上下文不受影响）。**修复（`6323863`）**：中间件改为缺失、空串、纯空白一律由 `request_meta` 生成 16 位 hex 新 id 并无条件回填请求头、回写响应头；合法值 trim 后截断 40 保持原值；仅 `crates/api/src/auth.rs` 1 处逻辑变更（另新增 `operation_log_metadata_tests.rs` 回归 1 项与 PROJECT/TECH 口径，无前端/迁移/需求文档改动）。**关闭依据**：见下「D-R4-01 定向复验（`6323863`）」独立实测 13/13 通过 + 新增回归用例通过。
  - **O-R4-01 · 低风险观察（非本批引入）**：`request_meta` 先 `split(':').next()` 去端口，导致合法 IPv6 字面量（`2001:db8::1`、`[2001:db8::2]:8080`）被误判非法并回落 `127.0.0.1`，日志丢失 IPv6 来源；沿用既有规则、不改变字段语义，建议后续对 IPv6 单独解析。
- **D-R4-01 定向复验（`6323863`）：通过，关闭。** 独立重建 `6323863` 的 `migrate`/`shop-api`（全新 PG 17 实例 + 全新库 `hope_r4_main`/`hope_r4_test`、迁移/应用账号分离 + 种子超管），真实后端探针 `probe_reverify_d_r4_01.py` **13/13 通过**：① 四态 × 三路径 = 12/12——「不发送、空串 `""`、纯空白 `"   "`」在统一网关（`asset_group.create`）、09 直写（`account.create`）、02 直写（`user.disable`）均生成 16 位 hex id，响应头 `x-request-id` 与库内 `operation_log.request_id` 逐字符一致（09 直写 absent `3ebc6e64c92a379c` / empty `b37dc4a842d0ec68` / whitespace `3576fa8b6dfd222c`；02 直写 absent `34b12a6acfd6ed01` / empty `e372f7f510f24cfb` / whitespace `d583e93d599c56ab`；网关路径 absent `a9661d8b7ff129bd` / empty `9badc7aab2b119ea` / whitespace `6e167578aa49ad92`），合法 id `req-reverify-valid-01` 三路径均保持原值且与日志一致；② 附加回归 1/1——60 字符合法 id 截断 40 且响应头/日志一致。另独立重跑 `cargo test -p shop-api --test operation_log_metadata_tests`：**3 passed / 0 failed（EXIT=0）**（含新增回归 `request_id_backfill_consistent_for_empty_whitespace_missing_and_valid`，覆盖四态 + 非法 IP 兜底 `127.0.0.1` + 40/255 截断）。`6323863` 仅改 `crates/api/src/auth.rs`、`operation_log_metadata_tests.rs`、PROJECT/TECH（无前端、迁移、需求文档改动），初轮 186 项 e2e 无受影响路径；全量 475 项与 186 项 e2e 为开发侧自报（03 称全绿），本轮按定向复验要求未重跑全量。
- **批次2 · CI 安全门禁 `b90b9d8`：通过（含 R-R4-01 豁免风险）。** 审阅 `.github/workflows/ci.yml`、`.github/scripts/security_gate.py`（521 行）、`.github/security/npm-audit-baseline.json` 并本地实跑（未采信开发自述；为测 Rust CVSS 分支在沙箱 `pip install cvss==3.6`，未改仓库）：
  - 分支有效性（合成夹具，`logs/05-security-gate-branches.log`）：Rust `NOT_EXECUTED` 退出码 **3**（输入不存在/空文件/非法 JSON/缺 database·lockfile·vulnerabilities 字段）；`BLOCK` 退出码 **2**（CVSS 9.8 high；无 CVSS 向量或非法向量按 `unknown` 保守阻断）；`PASS` 退出码 **0**（仅 medium、仅 unmaintained warning）。npm `NOT_EXECUTED` 退出码 **3**（输入不存在/空/非法 JSON/registry 错误 JSON `{"error":...}`）；无效豁免清单 `CONFIG_ERROR` 退出码 **3**；豁免清单缺失按「无豁免」处理、新高危仍 **BLOCK(2)**；已豁免 high + moderate → **PASS(0)**；新增 high → **BLOCK(2)**；经 `via` 字符串链传递的 critical → **BLOCK(2)**。工作流 `security` job 中两条审计步骤均以 `if: always()` 执行且无 `|| true`/`continue-on-error`，脚本非 0 退出即使 step 失败；`security_gate.py sbom` 校验 CycloneDX 结构（无文件/无效返回 1 → step 失败）。
  - 真实扫描本地实跑：`npm audit --json --audit-level=high --registry=https://registry.npmjs.org`（2026-12-27，root lockfile 含 workspaces）→ metadata 漏洞包 `critical=3 high=2 moderate=13 low=2 total=20`，去重唯一公告 `critical=5 high=3 moderate=18 low=4 total=30`；`security_gate.py npm` 输出 `BASELINE entries=8 matched=8 new_blocking=0 stale=0 review_by=2027-03-31`、`RESULT: PASS`、**EXIT=0**。豁免 8 条 ID 与真实高/严重公告逐一对应：`GHSA-g2v6-rqmx-r4w6`（vue/`@vue/server-renderer`，high，生产依赖 `vue@3.5.13`，锁文件 `dev=false`）、`GHSA-5gmw-xhrv-c9v3`、`GHSA-85c8-ppgw-ccpr`（tinypool，critical）、`GHSA-p9ff-h696-f583`（vite，high）、`GHSA-587h-7wmj-h5pm`（launch-editor via vite，high）、`GHSA-p4f5-76q4-ffq7`（vite，critical）、`GHSA-9crc-q9x8-hgqq`、`GHSA-5xrq-8626-4rwp`（vitest，critical）；到期日 `review_by=2027-03-31` 与清单一致。真实 `cargo audit --json`（v0.23.0，advisory-db 1691 条、lockfile 274 依赖）→ 2 条 medium 仅报告（`RUSTSEC-2023-0071` rsa cvss 5.9、`RUSTSEC-2026-0459` libsqlite3-sys cvss 6.8）+ 1 条 unmaintained warning（chrono）→ `RESULT: PASS`、**EXIT=0**。SBOM：本地 `npm sbom --sbom-format=cyclonedx --package-lock-only`（346 components）+ `cargo cyclonedx 0.5.10 --format json --spec-version 1.5`（api 223 / domain 19 / infra 208 components）→ `security_gate.py sbom` 全部 `valid=True`、`RESULT: PASS`、**EXIT=0**。CI 固定工具下载 sha256 已核对与真实产物一致：cargo-audit v0.23.0 `b7799353…fb59`、cargo-cyclonedx 0.5.10 `2e4ef64a…b95f`，两个二进制均可运行（cargo-audit 完成真实扫描、cargo-cyclonedx 完成真实 SBOM 生成，生成文件已清理）。
  - **R-R4-01 · CI 豁免风险（非阻断本轮，发布前须处置）**：① 8 条高/严重公告全部被豁免，其中 **生产依赖 `vue@3.5.13` 的 high XSS 公告 `GHSA-g2v6-rqmx-r4w6`**（经 `@vue/server-renderer`，range `<3.5.42`，修复 `vue >=3.5.42`）被放行至 2027-03-31；admin-web 为纯客户端 SPA、实际触发面有限，但属生产依赖高危公告且升级成本低，**`vue` 升级属发布前单独范围（不纳入本轮四批闭环）**，建议发布前单独升级 `vue >=3.5.42`（并清理对应豁免），另 2 high + 5 critical 均属 devDependencies（vite/vitest/tinypool/launch-editor），同样建议随版本升级清理。② 豁免到期仅打印 `BASELINE_WARNING`、**不失败**（合成过期 `review_by=2026-01-01` 实测仍 `PASS/EXIT=0`），过期豁免会持续放行；建议到期改为失败或人工复核强制项。③ 豁免匹配仅按 GHSA ID（`load_baseline` 只取 `id`，不校验 `package/severity` 字段），且 `stale` 仅提示不失败；清单变更需代码审查兜底。④ 中低危仅报告不阻断：npm 18 moderate + 4 low（含 vite 6.0.7 多项 dev server/路径穿越类、esbuild、minimatch 等），Rust 2 条 medium（rsa Marvin 5.9、libsqlite3-sys 6.8）仅报告，属既定策略，记录为残余风险。
- **批次3 · 文档回写 `2af57ad`/`22106a3`：通过。** 七份需求文档新表述与当前实现逐条比对一致（代码定位于 `3362b4d`，辅以既有回归用例与 e2e 实跑）：
  - 04 v0.4「绑定≠开通」：`mp_bind` 只写 `distributor_relation`+`bind_log`、不建 `distributor` 行（未开通返回 `distributor:null`），首次 `mp_share` 才 `ensure_distributor_row` 启用并分配 `dist_code_seq` 推广码；自购不计佣按 `commission.rs` `EXISTS(SELECT 1 FROM distributor WHERE user_id=$1)` 两级均不计、不生成佣金流水。用例 `dist_n_06_first_bind_creates_relation_log_and_distributor`（断言 `distributor is null`、行数 0）、`dist_n_03_self_purchase_no_ledger`、`dist_e_02_self_purchase_no_upline_or_grandparent_ledger` 全量运行通过。
  - 07 v0.5 三项：① `order_users` 在 `queries.rs` 按 `orders.created_at` 日窗 `COUNT(DISTINCT user_id)`、无状态/支付过滤 → 含未支付与取消下单，下单转化 = `paid_orders/order_users`（`ratio_bps`）；② 归档数据在线可查并标注：迁移 `stat_*_daily.archived_at` + `etl.archive_expired_stats` 标记、查询返回 `archived/archived_dates`；用例 `anl_n16_archived_data_queryable_with_label` 通过，e2e「07 ANL-N-16 / DATA-05：3 年外归档汇总仍可查询，页面显式标注归档日期与保留规则」通过；③ 导出文件落 `export_file` 表（迁移 `CREATE TABLE export_file`，`export.rs` 写入/下载读表，`file_key` 记逻辑键 `analytics/exports/{task_no}.csv`），未接 OSS。
  - 10 v0.5 广告频次与 `per_user_limit`：`ads.rs::mp_get_popup_ad` 首次命中即 `INSERT INTO ad_display ... ON CONFLICT (user_id, display_date) DO NOTHING` 占当天名额，`mp_close_popup_ad` 仅 `closed_at = COALESCE(...)` 补记关闭时间；用例 `mkt_ads_n09_e14_e15_assets_and_windows` 实测未关闭二次进入返回 `ad:null`、关闭后返回 `ad:null` 并写 `closed_at`，通过；`per_user_limit` 迁移默认 1、领域校验 `1..=100`（`marketing.rs:679`）、领券/发放/兑换经 `coupon_claim_counter` 条件更新限领。
  - 06 v0.4 本地草稿/缓存/派生色：条款编辑器仅 `localStorage` 暂存并显示「本地草稿未发布」、无服务端草稿（`DecorationTermsView.vue`），发布直接生成 `current`；页面缓存 TTL 120s（`DEFAULT_PAGE_CACHE_TTL=120`）、主题独立缓存 `deco:theme` 且保存即失效、小程序实时调用 `/api/theme`（`miniprogram/src/api/decoration.ts:97`）；派生色严格 HSL 亮度 ±8% 保色相，独立计算 `#0071E3 → #0D85FF / #005DBA` 与 `domain::decoration::derive_theme_colors`、admin-web `decoration06.test.ts` 一致；商品下架/分类停用无主动失效、依赖 TTL（与回写口径一致）；e2e 06 16 项全通过。
  - 09 v0.5 S-E-01：`admin_get_user` 默认 `want_full=can_phone_read`，无 `user:phone:read` 返回 200 且仅脱敏；`include_phone=true` 无权限先写 `user.phone_view` 失败审计（`result=0, error_code=FORBIDDEN`，仅脱敏号）再 403。用例 `user_s_e_01_product_ops_detail_phone_denied_and_list_masked` 全量运行通过。
  - 02/05/06 字号与 05 分组展示：三份 §9 均统一为 `34/28/22/17/15/13/12/11/9.5/9`，与 e2e `auditVisual` 允许集合（`34/28/22/17/15/13/12/11/9.5/9px`）完全一致；05 v0.4 `ASSET-GRP-01` 按设计稿口径只展示名称与素材数：`AssetCenterView.vue` 分组项仅渲染 `group.name` 与 `group.asset_count`，未渲染 `created_by/created_at`。
  - 版本引用：`check_docs_versions.py` 13/13 通过——`PRODUCT.md`/`PROJECT.md`/`PROGRESS.md` 版本表与需求文档头一致（02/07/09/10 v0.5，04/05/06 v0.4，01 v0.5、03/08 v0.4），`QUALITY.md`/`TECH.md` 规格引用一致，无量表/正文旧版本当前引用残留、无新增矛盾；仅 `PROJECT.md` 保留 2 处历史陈述旧版本号（D-011「2026-12-24 按 05 需求 v0.3 实现素材后端」与 O-10-01「原 v0.4 未列 `per_user_limit`」并已注明回写 v0.5），属当时事实记录，非当前版本引用。
  - **O-R4-02 · 低风险观察（注释滞后）**：`ads.rs::mp_close_popup_ad` 文档注释与 `marketing_tests.rs` 断言注释仍写「关闭即计次」，与实现及需求 v0.5「展示即占名额、关闭只补记关闭时间」不一致；仅注释层面，无功能偏差。
  - **O-R4-03 · 低风险观察（既有文档状态滞后，非本轮引入）**：`PROJECT.md` §3 表「开发状态」列 02/03/06/07/09/10 仍标「未开发」，与同表合计行（「01/02/03/05/08/09 后端已实现」）及 `PROGRESS.md` 不一致；本轮版本号回写未引入该问题，建议后续一并收敛。
- **批次4 · 小修 `63663bc`/`9a7188a`：通过。** 后端黑盒探针 `probe_batch4.py` 17/17 通过 + 独立并发 15 轮 + 前端单测/e2e 断言：
  - 密码脱敏与 `must_change_password`：新建账号→初始密码登录→改密 200；`auth.password_change` 日志详情/库内原始 `before_json={"must_change_password": true}`、`after_json={"must_change_password": false}`，不含 `password/old_password/new_password/password_hash` 键，响应与库内均无 `InitPass123`/`NewPass456` 明文；domain 单测 `sanitize_log_value_keeps_must_change_password_and_drops_password_fields`、`sanitize_log_value_masks_phone_without_dropping_flags` 通过，集成用例 `settings_log_password_change_keeps_must_change_password` 通过。
  - `account.update` 仅记变更键：仅改 `name` → `before={"name":"改密日志账号…"}`、`after={"name":"改后名称…"}`；完全无变化 `PATCH` → `before={}`、`after={}`；仅改 `role_id` → 仅 `role_id`/`role_name` 两键；集成用例 `settings_n_08_log_detail_is_readonly_with_diff` 通过。
  - 禁用统一 JSON 400：`POST /admin/users/{id}/disable` 实测 `{}`（缺 `reason`）→ 400 `application/json` `VALIDATION_ERROR field=reason`；非法 JSON `{"reason":` → 400 JSON `VALIDATION_ERROR`；`{"reason":""}` → 400 JSON `field=reason`；`{"reason":123}` → 400 JSON `field=reason`；四次请求后用户状态仍 `1`（未禁用）；集成用例 `user_e_14b_disable_reason_rejection_returns_unified_json_400` 通过。
  - 测试角色并发：以会并发触发同一 operator 10 路 `auth_token` 的用例 `asset_d1_ten_concurrent_tickets_allow_at_most_three`（`asset_tests`，10 并发同一 `ASSET_OPERATOR`）独立连跑 **15 轮**：15/15 `1 passed; 0 failed`、退出码均为 0，日志中 `uk_role_name`/`duplicate key` 出现 0 次。
  - 前端补充说明上限 100：`UserDisableDialog.vue` `maxlength="100"`（计数器 `/ 100` 与提交校验一致），e2e `user02-verify.mjs` 新增断言（`maxlength === '100'`）随全量 e2e 执行通过。
  - 只读角色上传队列入口：`App.vue` 上传队列菜单 `v-if="session.canAssetUpload"`（`session.ts: hasPermissionCode('asset:upload')`），`/admin/assets/upload` 直达标为需 `asset:upload` 并跳转统一 403；e2e `verify.mjs` 新增断言（只读角色无 `nav-asset-upload`、直达渲染 `forbidden-card` 且 `forbidden-perm=asset:upload`、无 `asset-upload-page`）随全量 e2e 执行通过。
  - 重试仅作用于可重试项：`AssetUploadManager.retryFailed()` 仅筛选 `status==='failed' && retryable`，`hasRetryableFailed` 控制「重试失败项」按钮；vitest 129/129 通过（`assetUpload.test.ts` 9 项，含「仅本地校验失败不显示且不重新排队」「混合失败只重试 retryable 项」2 项新增）。
  - 登录回跳无尾随 `?`：`router/index.ts` `fullKey = qs ? path?qs : path`，`App.vue` 登录/403 回跳使用 `route.fullKey`；vitest `router/__tests__/index.test.ts` 3 项通过（无查询串 `fullKey==='/admin/user'`、有查询串保留、`navigate` 无查询串不带 `?`）；e2e 新增断言（`from=/admin/assets/upload?` 不出现）随全量 e2e 执行通过。
- **批次5 · 回归复跑：通过。** ① `cargo test --workspace`（独立库 `hope_r4_test`，`3362b4d`）**474 passed / 0 failed（EXIT=0）**，含 `operation_log_metadata_tests` 2 项、`settings_tests`、`user_tests`、`asset_tests` 等全部测试目标；② `npm run test:e2e`（独立库 `hope_r4_e2e`，`seed-demo` + 真实 05 上传 8 张 800×800 素材 + 本地 OSS 替身 + 真实 admin-web/小程序预览）**186 passed / 0 failed（EXIT=0，`ALL E2E PASSED: 186 checks`）**，`artifacts/e2e-results.json` `failed=0`、`fontViolations=[]`，`consoleErrors` 6 条均为用例刻意触发的 409/403/404 业务响应；③ 字号与 emoji 审计：e2e `auditVisual` 在后台与小程序各页面执行（允许集合 `34/28/22/17/15/13/12/11/9.5/9px`，`hasEmoji` 即抛错），`fontViolations=[]`、0 违规；④ 附加：`npm test`（vitest）**21 文件 / 129 tests passed**；e2e 期间后端日志无 `pool timed out`/`database error`/panic，仅 1 条 `ERROR amount_mismatch` 为 03 用例刻意注入的金额不一致回调告警（`order03-verify.mjs:550`）。
- **未验证项（如实标注）**：① 未在 GitHub Actions 远端触发 `ci.yml`（无推送凭据/不发布）；本地以等价命令复现 gate 全分支、真实 npm/cargo 审计与 SBOM，并核对 CI 固定工具下载 sha256，但 runner 环境差异未实测；② 未联调真实微信平台、真实微信支付商户与真实云 OSS（沿用 mock/本地替身，非本轮范围）；③ 本轮未重跑性能压测（改动不涉及热路径，沿用既有压测结论）；④ 漏洞结论为 2026-12-27 本地实跑快照（npm registry 与 RustSec advisory-db 1691 条），后续新增公告需以 CI 实时扫描为准；⑤ 部署侧网关强制覆盖 `X-Forwarded-For/X-Real-IP` 的配置检查未做（TECH §19.4 上线检查项，O-2）；⑥ 本轮 D-R4-01 为定向复验：独立重建 `6323863` 并实测四态 × 三路径探针 13/13 + 新增回归用例 `operation_log_metadata_tests` 3/3，未重跑全量 475 项 `cargo test` 与 186 项 e2e（开发自报 475/186 未采信为独立全量复跑证据；`6323863` 无前端/迁移/需求文档改动，初轮 186 项 e2e 路径不受影响）。**证据路径**：`/home/trae/qa-round4-evidence/`：`scripts/`（`init_pg.sh`、`setup_db.sh`、`setup_e2e_db.sh`、`start_services.sh`、`start_api_e2e.sh`、`probe_batch1.py`、`probe_batch4.py`、`probe_reverify_d_r4_01.py`、`start_api_reverify.sh`、`check_docs_versions.py`、`seed_assets.mjs`、`seed_admin.py`、`oss_stub.mjs`）；`logs/`（`02-cargo-build.log`、`05-security-gate-branches.log`、`06b-cyclonedx.log`、`07-migrate-*.log`、`08-grant*.log`、`20-batch1-probe.log`、`21-batch4-backend-probe.log`、`30-vitest-all.log`、`40-cargo-test-workspace.log`、`41-concurrency-15-rounds.log`、`42-e2e-186.log`、`50-batch3-docs-version-check.log`、`60-reverify-cargo-build-6323863.log`、`61-shop-api-reverify.log`、`62-reverify-d-r4-01-probe.log`、`63-reverify-metadata-tests.log`）；`data/`（`batch1-audit-probe-report.json`、`batch4-backend-probe-report.json`、`batch3-doc-version-check.json`、`concurrency-15-rounds.json`、`npm-audit-real.json` 及 `npm-audit-real-report.json`、`rust-audit-real.json` 及 `rust-audit-real-report.json`、`sbom-all-report.json`、`e2e-results-186.json`、`reverify-d-r4-01-report.json`、`gate-fixtures/`）；`QUALITY.md` 副本 `/home/trae/qa-round4-docs/QUALITY.md`。

## P0 配置收口独立复核（2026-12-27，main `648cfd0`，仅改 QUALITY.md）

- **结论：通过（无阻断、无高/中风险缺陷；5 项低风险观察/文档口径项见下）。** 未采信开发自述，7 项验证均由独立进程、全新隔离 PG 17（端口 55444）与独立库实跑复现：① 生产严格模式四种配置 4/4（含混合错误一次列全 5 项）且 TCP 探针证明校验先于连库（DB 端口 0 次连接）；② 非生产 `APP_ENV` 未设/`development`/`test` 三态不执行生产校验、mock 适配器真实可用、每次启动打印 2 条兜底 WARN；③ 生产缺两密钥均 exit 1，代码无生产可命中的 dev 常量分支；④ 真实后端 IPv6/审计 IP 探针 **29/29 通过**（含真实 `[::1]` socket → 日志 `::1`，不再是 `127.0.0.1`）；⑤ `.env.example` 无遗漏（仅 `MINIPROGRAM_APP_ID` 以注释别名说明）无多余项；⑥ 回归 `cargo test --workspace` **498 passed / 0 failed（EXIT=0）**、`npm run test:e2e` **186 passed / 0 failed（EXIT=0，`ALL E2E PASSED: 186 checks`）**；⑦ TECH §21.2 17 项必需配置与代码 17 个 `require()` 逐项一致（0 多 0 少）。未改产品代码/迁移/其它文档，未触碰 1224/1221，未发布。

### 独立环境与可复现性
- 复核对象：`main = 648cfd0`（`HEAD = 648cfd01ac65a95a56ccb080e8c6ffbe5bde367c`，与 `origin/main` 一致）；工作树仅追加本文件。
- 隔离环境：全新 PG 17（`/tmp/qa-p0-pgdata`，端口 55444，`qa_p0_migrator`/`qa_p0_app` 迁移与应用账号分离；`hope_p0_main`、`hope_p0_test`、`hope_p0_e2e` 三库）；`cargo build --workspace --tests --bins` 于 `/tmp/qa-p0-target` 从零构建；e2e 用全新 `hope_p0_e2e` + 种子超管 + `seed-demo` + 真实 05 上传 8 张素材（本地 OSS 替身 19030）+ 真实 admin-web(5173)/小程序预览(5174)/shop-api(8080，`APP_ENV=development` + mock 适配器)。
- 证据目录：`/home/trae/qa-p0-evidence/`（`scripts/`、`logs/`、`data/`）；本文件副本 `/home/trae/qa-p0-docs/QUALITY.md`。

### 1. 生产严格模式（独立进程实跑）——通过
- 以 `env -i` 仅注入指定变量、`cwd=/tmp`（避开仓库 `.env`）启动 `shop-api`：
  - `APP_ENV=prod`（非法）→ exit **1**（0.04s），stderr：`APP_ENV=prod 非法：合法值仅为 development / test / production（未设置或空值按 development 处理）`；未进入生产校验/连库（`logs/20-cfg-invalid-app-env.log`）。
  - `APP_ENV=production` 全空 → exit **1**，`生产环境启动配置校验失败（共 17 项）：` 后逐行 17 条，17 个必需变量全部命中（0 遗漏），无 DB 层错误（`logs/21-cfg-prod-empty.log`）。
  - 生产齐全 + `WECHAT_PAY_ADAPTER=mock` → exit **1**，`共 1 项：生产环境禁止使用 mock 适配器：WECHAT_PAY_ADAPTER=mock，请改为真实适配器`；4 适配器同设 `MOCK`（大写）→ `共 4 项` 一次列全（`logs/22/23-*.log`）；混合错误（mock + 密钥格式非法 + 缺 `WECHAT_APP_SECRET`/`REDIS_URL` + `OSS_ENDPOINT` 非法）→ `共 5 项` 一次列全，exit 1（`logs/35-cfg-prod-mixed.log`）。
  - 生产齐全且全部合法（假但格式合法的密钥）+ 不可达 DB（`127.0.0.1:1`，超时 1s）→ 无配置校验报错，进入连库阶段以 `Error: PoolTimedOut` 退出（`logs/25-cfg-prod-valid-unreachable-db.log`）；另以可达隔离库真实启动（`127.0.0.1:18090`）→ `/healthz` **200 `{"status":"ok"}`**，且不打印非生产兜底告警（`logs/26-cfg-prod-valid-start.log`）。
- 校验先于连库：源码顺序 `validate_startup_from_env`（`shop-api.rs:26`）→ 兜底告警（:34）→ 读取 `DATABASE_URL`（:37）→ `create_pool`（:41）；且把 `DATABASE_URL` 指向自建 TCP 监听端口并设 `WECHAT_PAY_ADAPTER=mock`，进程 exit 1、该端口 **0 次连接**（`logs/24-cfg-validation-before-db.log`）。

### 2. 非生产不受影响——通过
- `APP_ENV` 未设/`development`/`test` 三态均不触发生产严格校验（无「生产环境启动配置校验失败」，仍按既有路径报 `缺少 DATABASE_URL`）；三态各带 mock 适配器 + 可达库真实启动 `/healthz` 200，`WECHAT_ADAPTER=mock` 的 `/mp/auth/login` mock 登录均 **200**（`logs/30-cfg-nonprod-mock-*.log`、`logs/33-cfg-unset-mock-start.log`）。
- 三态每次启动均打印 2 条密钥兜底 WARN（含「该密钥泄漏即数据可解密」），`development`/`test` 连跑两次每次均 2 条（tracing 输出到 stdout）；生产启动无该告警（`logs/29-*.log`、`logs/30-*.log`、`logs/26-*.log`）。

### 3. 密钥兜底与 dev 常量残留——通过
- 生产缺 `PHONE_ENCRYPTION_KEY` → exit 1，`共 1 项：缺少必需变量 PHONE_ENCRYPTION_KEY`；生产缺 `ANALYTICS_EXPORT_SIGNING_SECRET` → exit 1，`共 1 项：缺少必需变量 ANALYTICS_EXPORT_SIGNING_SECRET`（不回退 `SERVICE_API_TOKEN`）；生产填占位符密钥 → 格式非法 exit 1（`logs/27/28-*.log`）。
- 静态核对（`data/dev-constants-and-ip-tests-audit.json`）：`DEV_PHONE_KEY_SEED` 仅 `phone_key_from_str` 使用，产品代码只经 `phone_key_from_env()`（`settings/service.rs:375`、`user/service.rs:388`），生产分支只走 `parse_phone_key_strict` 失败即 panic；`dev-analytics-export-signing-secret` 位于 `is_production_from_env()` panic 分支之后；4 个 mock 网关构造均以 `mock_allowed_from_env()` 门禁（production 与非法 `APP_ENV` 均返回 false）；未发现其它生产可命中的硬编码密钥/令牌默认值。

### 4. IPv6 与审计 IP——通过（真实后端 29/29）
- 真实 `shop-api` + `hope_p0_main`，HTTP 请求写 `operation_log.ip` 后以 `host(ip)` 核对（`logs/32-ipv6-audit-probe.log`、`data/ipv6-audit-probe-report.json`）：
  - IPv4 socket（`127.0.0.1:18180`）17 种 XFF 形态：IPv6 `2001:db8::1`、`[2001:db8::2]`、`[2001:db8::3]:8080`、`fe80::12%eth0`、`[fe80::13%eth0]:9000`、`[fe80::3%en0]`、IPv4+端口 `203.0.113.9:5555`、多级代理 `203.0.113.10, 10.0.0.1, 10.0.0.2`→`203.0.113.10`、`X-Real-IP: [2001:db8::20]:8080`、空白 XFF 回退 `X-Real-IP`、6 类非法值（`not-an-ip`、`not-an-ip`+合法 `X-Real-IP`、`[2001:db8::1]:99999`、`fe80::1%eth0:80`、`[2001:db8::1`、`999.1.1.1`）均回退 socket `127.0.0.1`；非法头每请求仅 1 条 WARN、detail 截断 64 字符；`::ffff:203.0.113.77` 按 PG inet 规范存为 `::ffff:203.0.113.77`。
  - 02/09 直写路径一致：09 `account.create` XFF `[2001:db8::40]:8443`→`2001:db8::40`；02 `user.disable` XFF `fe80::41%eth0`→`fe80::41`；09 非法 XFF→`127.0.0.1`。
  - 真实 IPv6 回环 socket（`[::1]:18181`）：无转发头→`::1`（不再是 `127.0.0.1`）；XFF `[2001:db8::50]:443`→`2001:db8::50`；`X-Real-IP: 2001:db8::51`→`2001:db8::51`；非法 XFF→socket `::1` 且仅 1 条 WARN；4 条日志 IP 集合 `{::1, 2001:db8::50, 2001:db8::51}`。
- 单测形态核对：`auth.rs` 单测实际为 **9 个测试函数 / 13 个正向向量 / 8 种互异正向形态**（IPv4、IPv4:port、IPv6、`[IPv6]`、`[IPv6]:port`、`IPv6%zone`、`[IPv6%zone]:port`、`[IPv6%zone]`）+ 8 个非法样本 + 多级代理/`X-Real-IP`/socket 回退/无 socket 回退场景；仓库文档未见「10+ 形态」原文，若指开发自述：**「10+ 种互异形态」不成立**（「10+ 向量/用例」成立），与 TECH §21.4 所列形态一致且实现多支持 `[IPv6%zone]`。

### 5. `.env.example` 完整性——通过（1 项低风险标注缺口）
- 脚本对比（`scripts/env_inventory.py`、`data/env-inventory.json`）：代码实际读取 **46** 个环境变量（含动态前缀 `MARKETING_REQUEST_TIMEOUT_SECS`/`COMMISSION_REQUEST_TIMEOUT_SECS` 与别名 `MINIPROGRAM_APP_ID`）；`.env.example` 赋值 **45** 个，**无多余项**（45/45 均被代码读取）；唯一未赋值的是 `MINIPROGRAM_APP_ID`，已在 `WECHAT_APP_ID` 注释块注明为可选别名；`RUST_LOG` 由 `tracing_subscriber::EnvFilter` 读取、示例未列（可选日志级别，非必需）。
- 生产必填标注：17 项必需配置中 **13 项**明确标注「生产必填」，`MIGRATION_DATABASE_URL` 标「生产必填（执行迁移时）」，4 个禁 mock 适配器中 `WECHAT_ADAPTER`/`WECHAT_PAY_ADAPTER`/`MARKETING_ADAPTER`/`DISTRIBUTION_WECHAT_ADAPTER` 均注明 production 设 mock 启动失败。**缺口（O-P0-01）**：`OSS_ENDPOINT`、`OSS_BUCKET`、`OSS_ACCESS_KEY_ID`、`OSS_ACCESS_KEY_SECRET` 未逐项标注「生产必填」（仅文件头通用说明）。

### 6. 回归——通过
- `cargo test --workspace`（全新 `hope_p0_test`）：**498 passed / 0 failed / 0 ignored（25 个测试目标，EXIT=0）**；新增 23 项逐一确认 `ok`（`config::tests` 8、`auth::tests` 9、`config_startup_tests` 6），与 TECH §21.6 一致（`logs/40-cargo-test-workspace.log`）。
- `npm run test:e2e`（全新 `hope_p0_e2e` + 种子超管 + `seed-demo` + 真实 05 上传 8 张素材 + 本地 OSS 替身 + 真实 admin-web/小程序预览 + `APP_ENV=development` 与 mock 适配器）：**186 passed / 0 failed（EXIT=0，`ALL E2E PASSED: 186 checks`）**，`artifacts/e2e-results.json` `failed=0`、`fontViolations=[]`，6 条 console error 均为用例刻意触发的 409/403/404 业务响应（`logs/42-e2e.log`、`data/e2e-results-186.json`）。`648cfd0` 已含 04 依赖升级与小程序生产构建隔离改动，回归仍全绿。

### 7. TECH §21 与代码一致性——通过
- 脚本逐项对齐（`scripts/tech21_alignment.py`、`data/tech21-alignment.json`）：TECH §21.2 必需清单 **17 项**与 `config.rs` 的 17 个 `require()` **完全一致**（`only_in_tech=[]`、`only_in_code=[]`）；`APP_ENV` 白名单、4 个禁 mock 适配器、可选 `OSS_PUBLIC_BASE_URL`（配置时校验 URL）均与代码一致；17 项格式规则逐条比对代码（`DATABASE_URL` 前缀+`PgConnectOptions`、`PHONE_ENCRYPTION_KEY` 64 hex/base64-32B、`WECHAT_APP_ID` wx 开头≥8 位字母数字、`WECHAT_PAY_MCH_ID` ≥6 位数字、`WECHAT_PAY_API_V3_KEY` 32 字节 ASCII、PEM 含 BEGIN/END 与标记或可读文件、URL 仅 http/https、`OSS_BUCKET` 3–63 位、`REDIS_URL` `redis://`）无偏差。

### 缺陷与观察项（分级；均低风险、非阻断）
- **O-P0-01 · 低（示例标注缺口）**：`.env.example` 4 个 OSS 必需变量未逐项标注「生产必填」，与代码 17 项必需清单不完全对应；建议补注释。
- **O-P0-02 · 低（文档措辞偏差，fail-closed）**：TECH §21.4 写 XFF「首个非空项」，实现取首项（首项 trim 为空则忽略该头转 `X-Real-IP`/socket）；实测 `X-Forwarded-For: ", 203.0.113.66"` 无 `X-Real-IP` 时落 `127.0.0.1`、有 `X-Real-IP` 时取 `X-Real-IP`，未取 `203.0.113.66`（`logs/36-xff-leading-comma.log`）；安全上 fail-closed，建议文档改为「首项（空则忽略该头）」。
- **O-P0-03 · 低（一致性/静默回退）**：`COMMISSION_ADAPTER=mock` 不在生产 fail-fast 4 项清单；生产设 mock 校验通过并进入连库（`logs/34-cfg-prod-commission-mock.log`，`PoolTimedOut`），运行期因 `mock_allowed_from_env()` 为 false 回退 `HttpCommissionGateway`（不会启用 mock）；建议纳入清单或文档明确。
- **O-P0-04 · 低（口径）**：单测「10+ 形态」不准确：实际 8 种互异正向形态 / 13 个正向向量 / 9 个测试函数 + 8 个非法样本（见 §4）。
- **O-P0-05 · 低（防御纵深）**：`is_production_from_env()` 对非法 `APP_ENV` 返回 false，库层 `phone_key_from_env()`/`AnalyticsServiceDeps::from_env()` 在非法 `APP_ENV` 下按非生产走 dev 兜底；`shop-api` 入口先校验 `APP_ENV` 并 exit 1（产品路径不可达），`mock_allowed_from_env()` 对非法值 fail-closed；建议两处统一 fail-closed。
- 说明（非缺陷）：非生产兜底 WARN 经 tracing 输出到 stdout，运维日志采集需同时采集 stdout。

### 未验证项
- 未联调真实微信平台/微信支付商户/云 OSS/Redis（沿用 mock/本地替身）；未做生产真实库/生产部署验证（仅隔离 PG 17 + 假但格式合法的密钥）；未验证部署侧网关强制覆盖 `X-Forwarded-For`/`X-Real-IP`（TECH §19.4 上线检查项）；未触发 GitHub Actions 远端 CI；未做性能压测（改动不涉热路径）。
- 推送状态：仓库未配置 git 推送凭据（https 远端无内嵌凭据、无 credential helper），按约定本地提交并复制本文件到 `/home/trae/qa-p0-docs/QUALITY.md`（sha256 随交付汇报）。

**证据路径**：`/home/trae/qa-p0-evidence/`：`scripts/`（`env_inventory.py`、`tech21_alignment.py`、`dev_constants_audit.py`、`probe_config_matrix.py`、`probe_ipv6.py`、`init_pg.sh`、`setup_db.sh`、`setup_e2e_db.sh`、`start_api_main.sh`、`start_api_e2e.sh`、`start_services_e2e.sh`、`run_e2e.sh`、`oss_stub.mjs`、`seed_assets.mjs`）；`logs/`（`00-npm-ci.log`、`01-cargo-build.log`、`03/04/06/07/08/09-*.log`、`15/16-seed-*.log`、`20-config-matrix.log`、`20`–`28-cfg-*.log`、`29/30-cfg-nonprod-*.log`、`32-ipv6-audit-probe.log`、`33-cfg-unset-mock-start.log`、`34-cfg-prod-commission-mock.log`、`35-cfg-prod-mixed.log`、`36-xff-leading-comma.log`、`40-cargo-test-workspace.log`、`42-e2e.log`）；`data/`（`config-matrix-report.json`、`ipv6-audit-probe-report.json`、`env-inventory.json`、`tech21-alignment.json`、`dev-constants-and-ip-tests-audit.json`、`e2e-results-186.json`）；`QUALITY.md` 副本 `/home/trae/qa-p0-docs/QUALITY.md`。

---

## 09 平台参数后端独立验收（2026-12-27，main `9857eaa`）

- **结论：后端通过（无阻断、无中/高风险缺陷；D-PLT-01 已由 `c7e4ff9` 修复并经第 5 节定向复验关闭；需求 v0.7 与 TECH §22 口径已在 `c7e4ff9` 对齐，O-PLT-01/02/07 随之关闭；余 O-PLT-03..06、08 低风险观察）。** 首轮（`9857eaa`）未采信开发自测，全部由独立隔离环境实跑取证：`main = 9857eaa` 独立编译、全新隔离 PG 17（端口 55445，迁移/应用账号分离）、`npm ci`、5 套自写独立探针（主接口/DB 45 项、启动校验 7 项、运行时 12 项、补充 6 项；真实 HTTP + 直查库 + 独立 Python AES-256-GCM 解密 + 本地假微信/假支付上游记录外发请求）。规格断言 38 条逐条结果见下表：**后端/接口/DB/运行时层全部有独立证据；UI 层因 `admin-web` 本提交未实现平台参数页面（`grep settings/platform` 0 命中），未覆盖，单列**。关键专项：① 库内密文篡改 + 同名 env 合法 → GET/自检/登录均 503 `PLATFORM_SECRET_DECRYPT_FAILED`、无任何字段数据、假上游 0 次请求、不回落 env；② 生产缺/非法 `CONFIG_ENCRYPTION_KEY` exit 1 且自建 TCP 探针 **0 次连接**（校验先于连库）；③ 同组非法值整组不落库（0 行/库快照不变），损坏行存在时保存 503 整组回滚且旧运行时快照保留（登录仍用旧 Secret），失败审计/应用日志/错误响应哨兵扫描 0 泄露；④ 写/删仅超管（只读账号 403 `SUPER_ADMIN_ONLY` + 失败审计），`platform:read` 仅看掩码 + 跑自检（按 TECH §22.2/CTO 口径），私钥 21 组查看/下载路径 404/405 无 PEM；⑤ 30/7 天预警、过期 400 阻止保存；13 项本地自检 + 3 项 `unverified`，禁用文案「已联通/已连接/联通成功/支付可用」在响应与平台源码 0 命中；⑥ 回归：`cargo test --workspace` **554 passed / 0 failed / 0 ignored（EXIT=0）**、`cargo fmt --all -- --check` 通过、`npm run test:e2e` **186 passed / 0 failed（EXIT=0，`ALL E2E PASSED: 186 checks`，`failed=0`、`fontViolations=0`）**、权限树 **42 节点（10 菜单 + 32 子节点）**（API 与浏览器 UI 双证）。未改产品代码/迁移/其它文档，未推送，未发布。

### 独立环境与可复现性
- 复核对象：`main = 9857eaa`（`9857eaa4dbb7969780305096080f4bf35917ec35`）；工作树仅追加本文件（`node_modules/`、`artifacts/` 为 gitignore 产物）。
- 隔离环境：全新 PG 17.12（`/tmp/qa-platform-pgdata`，端口 55445；`qa_plat_migrator` 迁移 / `qa_plat_app` 应用账号分离；库 `hope_plat_main`（接口/审计/生产启动）、`hope_plat_runtime`（真实适配器 + 本地假上游）、`hope_plat_test`（cargo test，独立 schema）、`hope_plat_e2e`（e2e）、`hope_plat_prodempty/prodcert/prodenv`（启动矩阵）、`hope_plat_migtest`（迁移可逆））；`CARGO_TARGET_DIR=/tmp/qa-platform-target` 从零 `cargo build --workspace --tests --bins`（EXIT=0）；`npm ci` 204 包（EXIT=0）；e2e 为全新 `hope_plat_e2e` + 种子超管 + `seed-demo` 31 商品 + 真实 05 上传 8 张素材（自写 OSS 替身 19030）+ 真实 admin-web(5173)/小程序预览(5174)/shop-api(8080，`APP_ENV=development` + mock 适配器)。
- 证据目录：`/home/trae/qa-platform-evidence/`（`scripts/`、`logs/`、`data/`）；本文件副本 `/home/trae/qa-platform-docs/QUALITY.md`（sha256 随交付汇报）。

### 1. 规格断言逐条结果（38 条，后端/接口/DB/运行时层）
说明：字段 key/分组/错误码/响应结构以 TECH §22 为准（CTO 指定）；与需求 v0.7 文本不一致处标「TECH 口径」并在 O-PLT-01 汇总。

#### 1.1 正常路径 PLT-N-01..16

| ID | 结果 | 独立证据（探针项 / 实测值） |
| --- | --- | --- |
| PLT-N-01 | 通过（后端；UI 未实现） | `main-probe` PLT-N-01：GET 200，分组顺序/字段数 `miniprogram 2 / pay 6 / share 1`，9 个规范 key 与 TECH §22.2 完全一致；初始混合来源 `env ×7 / missing ×2`，`configured` 与来源一致；敏感字段（已配置）`masked="********"`；非敏感掩码 `wx****0001`、`11****11`、`ENVS****AABB`、`https://env.example.com/****`、`https://env-share.example.com/****`；`last_self_check` 含 `checked_at/overall=fail/items[13]/unverified[3]`；响应无 env 明文。页面展示未实现（O-PLT-08） |
| PLT-N-02 | 通过 | `main-probe` PLT-N-02：`wechat_pay_api_v3_key`（仅 env）`source=env`、`configured=true`、`masked=********`，响应不含 env 值；运行时 env 兜底 `runtime-probe` RUNTIME-DELETE-FALLBACK-ENV（删库值后登录上游收到 env Secret） |
| PLT-N-03 | 通过（TECH 口径） | `main-probe` PLT-N-03：保存小程序组 200 `saved=true`、`self_check.overall=pass`、首次 `version=1`、再次保存 `version=2`（+1）、两次密文不同且独立 AES-GCM 解密回读一致、响应无禁用文案；热生效 `runtime-probe` RUNTIME-HOT-RELOAD（改 Secret 后下一登录上游收到新值）。TECH 用 `overall=pass`（需求写 `status=passed`，O-PLT-01） |
| PLT-N-04 | 通过 | `main-probe` PLT-N-04：库空时支付组 6 字段整组保存 200、`self_check.overall=pass`、6 字段 `source=db`；密文均 `v1:<24hex>:<hex>` 非明文、独立解密回读一致；证书解析 `serial_no=1A2B3C4D5E6F708192A3B4C5D6E7F809`、`rsa_bits=2048`、`not_before/not_after`、`expiry_status=valid`、`days_remaining=364`；运行时库>env `runtime-probe` RUNTIME-DB-OVER-ENV（上游收到库内 appid/secret） |
| PLT-N-05 | 通过（后端；UI 未实现） | `main-probe` PLT-N-05：合法证书 PEM 保存 200；GET 元数据序列号（去前导零大写）、有效期、剩余天数、`expiry_status=valid`；GET 响应无 `BEGIN CERTIFICATE`/PEM 原文；下载路径见 PLT-N-16 |
| PLT-N-06 | 通过（后端；UI 未实现） | `main-probe` PLT-N-06：18 天证书保存 200、`self_check.overall=warn`、`PLATFORM_CERT_EXPIRY=warn/warning_level=30d`、`metadata.expiry_status=warn_30d`、`days_remaining=17`；黄色预警样式属前端未实现 |
| PLT-N-07 | 通过（后端；UI 未实现） | `main-probe` PLT-N-07：5 天证书保存 200、`overall=warn`、`warning_level=7d`、`metadata.expiry_status=warn_7d`、`days_remaining=4`、GET 仍可读；红色预警样式属前端未实现 |
| PLT-N-08 | 通过 | `main-probe` PLT-N-08：仅改 `wechat_pay_platform_public_key` → 200 `updated_fields` 仅该字段；私钥密文与 `version=1` 不变、仍 `configured/db`；证书元数据更新为新 serial；审计 `after_json.fields` 仅该字段、`source_before/source_after` 均为 `db` |
| PLT-N-09 | 通过 | `main-probe` PLT-N-09 + PLT-E-22：全部平台审计载荷键集合 ⊆ `{fields,sources,source_before,source_after,result}`；成功记录 `module=platform/action=platform.config_update/result=1`；`GET /admin/settings/logs?module=platform` 可查（items=13）、详情 200、DELETE 405 只读；哨兵扫描审计/日志无值、密文、掩码、指纹、PEM、serial |
| PLT-N-10 | 通过 | `main-probe` PLT-N-10：保存 `share_link_base` 与 `wechat_pay_notify_url` 均 200，立即 GET 生效（`source=db`、新 masked、version 1/2、`updated_by_name=系统超管`）；运行时热生效 RUNTIME-HOT-RELOAD / RUNTIME-SHARE-DB-ENV |
| PLT-N-11 | 通过（后端；UI 未实现） | `main-probe` PLT-N-11：仅 `platform:read` 非超管 GET 200、敏感 `masked=********`、无明文/PEM、13+3 自检；POST self-check 200（TECH §22.2/CTO 口径）；PUT/DELETE 403 `SUPER_ADMIN_ONLY`。页面只读/按钮隐藏属前端未实现 |
| PLT-N-12 | 通过（TECH 口径） | `main-probe` PLT-N-12：POST self-check 200、13+3、`overall=pass`、配置与 `version` 不变、最近自检 `checked_at` 更新；**自检审计 0 条**（TECH §22.2/§22.7 未列 `self_check` 动作；需求 PLT-N-12 要求写审计，O-PLT-01） |
| PLT-N-13 | 通过 | `startup-probe` PLT-N-13：生产（env 无任何平台变量、库内 9 字段完整）启动 healthz 200、admin GET 9 字段全 `source=db`、`/mp/auth/login` 假上游收到库内 appid/secret（运行时用库内配置） |
| PLT-N-14 | 通过 | `startup-probe` PLT-N-14：生产（env 完整合法、库空）启动 healthz 200、GET 9 字段全 `source=env`、运行时上游收到 env 凭据 |
| PLT-N-15 | 通过（TECH 口径） | `main-probe` PLT-N-15：两笔同组并发保存均 200（`pg_advisory_xact_lock` 串行）、最终为单笔完整值无混合字段、version 各 +2、成功审计 2 条；TECH §22 无 version 入参/409 `VERSION_CONFLICT`（需求乐观锁口径未实现，O-PLT-01） |
| PLT-N-16 | 通过（后端；UI 未实现） | `main-probe` PLT-N-16：GET 私钥仅 `masked=********` + `metadata={pem_type,rsa_bits,fingerprint}`（TECH §22.2；需求称敏感字段不返回指纹 → O-PLT-01），无 PEM/明文/密文；7 类查看/下载路径 × 超管/只读/匿名 = 21 组均 404/405 且无 PEM；页面无下载按钮属前端未实现 |

#### 1.2 异常与边界 PLT-E-01..22

| ID | 结果 | 独立证据（探针项 / 实测值） |
| --- | --- | --- |
| PLT-E-01 | 部分通过（403 通过；失败审计未写） | `main-probe` PLT-E-01 + `extra-probe` AUDIT-READ-403：无 `platform:read` GET/自检均 403 `FORBIDDEN`、响应无字段/来源/元数据；**该账号失败审计 0 条**（仅越权写写失败审计；需求 PLT-E-01 要求写失败审计，O-PLT-02） |
| PLT-E-02 | 通过（TECH 口径） | `main-probe` PLT-E-02：只读账号 PUT/DELETE 403 `SUPER_ADMIN_ONLY`、配置与版本不变、失败审计 2 条 `result=0/error_code=SUPER_ADMIN_ONLY` 无提交内容；POST self-check 200（TECH §22.2/CTO 口径；需求写 403，O-PLT-01） |
| PLT-E-03 | 通过 | `main-probe` PLT-E-03：未登录与 C 端 token 对 GET/PUT/POST self-check/DELETE 共 8 组均 401 `UNAUTHORIZED`，无配置数据 |
| PLT-E-04 | 通过（TECH 口径） | `main-probe` PLT-E-04：TECH §22.2 允许部分字段保存——删证书后仅保存 `wechat_pay_notify_url` 返回 200 `saved=true` 但 `self_check.overall=fail`、`PLATFORM_KEY_PARSE=fail`；需求 400 `PLATFORM_VALIDATION_FAILED` 整组必填口径未实现（O-PLT-01） |
| PLT-E-05 | 通过（TECH 口径） | `main-probe` PLT-E-05a/b/c/d：未知字段、跨组、已删 `pay.app_id`、非法组、空提交、空串 8 例；格式非法 27 例（AppID/Secret/商户号 10 位/序列号 8–64 hex/APIv3 32B/https 与路径/分享域名）；RSA1024 私钥与证书；全部 400 对应码 + `details.rule`、不回显提交值、整组不落库；`bad-id`+合法 Secret → 0 行、失败审计含字段名不含 Secret |
| PLT-E-06 | 通过（TECH 码） | `main-probe` PLT-E-06：伪造证书 3 例（乱码/非证书/私钥冒充）400 `PLATFORM_FIELD_INVALID` `rule=PLATFORM_KEY_PARSE`，无元数据写入、整组不保存（需求码 `PLATFORM_CERT_INVALID` 差异，O-PLT-01） |
| PLT-E-07 | 通过 | `main-probe` PLT-E-07：已过期证书 400 `PLATFORM_CERT_EXPIRED`，旧证书密文/版本/元数据不变 |
| PLT-E-08 | 通过（TECH 码/状态） | `main-probe` PLT-E-08：证书 >16KB、私钥 >8KB 均 400 `PLATFORM_FILE_TOO_LARGE`；`PKCS12` 标记内容 400 `PLATFORM_FIELD_INVALID`；均未入库（需求 413/`PLATFORM_FILE_TYPE_INVALID` 差异；后端按内容解析、无文件名/扩展名，O-PLT-01） |
| PLT-E-09 | 通过（TECH 码） | `main-probe` PLT-E-09：损坏私钥、证书冒充私钥、EC 非 RSA 私钥 3 例 400 `PLATFORM_FIELD_INVALID` `rule=PRIVATE_KEY_PEM`，旧私钥密文保留（需求码 `PLATFORM_KEY_INVALID` 差异，O-PLT-01） |
| PLT-E-10 | 通过（TECH 码/状态） | `main-probe` PLT-E-10：私钥 >8KB 400 `PLATFORM_FILE_TOO_LARGE`，无部分保存（需求 413 差异） |
| PLT-E-11 | 通过（TECH 口径） | `main-probe` PLT-E-11 + ATOMIC-CORRUPT：TECH 强校验先于事务，同组含非法值 400 `PLATFORM_FIELD_INVALID` 整组不落库；损坏行存在时保存 share 组 503 整组回滚（version 不变、失败审计）；无 `PLATFORM_SELF_CHECK_FAILED/rolled_back` 字段（需求口径未实现，O-PLT-01） |
| PLT-E-12 | 通过 | `main-probe` PLT-E-12：撤销应用账号 `platform_config` 写权限模拟 DB 异常 → PUT 500 `INTERNAL_ERROR`、整组回滚（库快照不变）、失败审计 `result=0`、响应/审计无提交值；恢复授权后正常 |
| PLT-E-13 | 通过（TECH 口径） | `main-probe` PLT-E-13：两笔同组并发保存均 200、串行、最终单笔完整值无混合、version 各 +2；TECH §22.2 无 409 `PLATFORM_CONFIG_BUSY` 分支 |
| PLT-E-14 | 通过（TECH 口径） | `main-probe` PLT-E-14：TECH §22.2 未定义 `Idempotency-Key`，同 key 两次 PUT 均 200、version +2、成功审计 +2（不幂等）；需求幂等口径未实现（O-PLT-01） |
| PLT-E-15 | 通过 | `main-probe` PLT-E-15 + `runtime-probe` RUNTIME-DECRYPT-NO-FALLBACK：篡改库内密文且同名 env 合法 → GET 503、自检 503、运行时登录 503 均 `PLATFORM_SECRET_DECRYPT_FAILED`，无字段数据、无 env 值、假上游 0 请求；不回落 env |
| PLT-E-16 | 通过 | `startup-probe` PLT-E-16：生产空库且无平台 env → exit 1，`生产环境启动配置校验失败（连库后，共 9 项平台参数在 env 与数据库均缺失）`，9 个 env 名 + 9 个字段名齐全，未监听，无值打印 |
| PLT-E-17 | 通过 | `startup-probe` PLT-E-17 + STARTUP-DEV-CORRUPT：生产库内密文损坏且同名 env 合法 → exit 1 `平台参数加载失败（PLATFORM_SECRET_DECRYPT_FAILED）`，不回落 env，输出无明文/密文/密钥/PEM；非生产同样启动失败 |
| PLT-E-18 | 通过 | `main-probe` PLT-E-18：7 路径 × 3 身份 = 21 组下载/导出/查看请求均 404/405，响应无 PEM/私钥/证书 |
| PLT-E-19 | 通过 | `main-probe` PLT-E-19/19b：30d−2h→`warn_30d`、30d+2h→`valid`、7d−2h→`warn_7d`、7d+2h→`warn_30d`；过期 400 `PLATFORM_CERT_EXPIRED` 整组不落库；未生效 400 `PLATFORM_CERT_NOT_YET_VALID`；公钥 `no_expiry` 自检 pass；精确等号（=30d/=7d/0/−1）由独立复跑单测 `cert::tests::expiry_status_thresholds` 覆盖 |
| PLT-E-20 | 通过 | `main-probe` PLT-E-20：未提交敏感字段保持原值（密文/版本不变）；显式空串 400 `PLATFORM_FIELD_INVALID`（`rule=EMPTY_VALUE`）；留空不清空、不降级 env |
| PLT-E-21 | 通过（`c7e4ff9` 复验） | 首轮 `9857eaa` 暴露 **D-PLT-01**（预支付 503 `WECHAT_PAY_NOT_CONFIGURED`）；**`c7e4ff9` 定向复验**（`runtime-probe` RUNTIME-PREPAY-OK / PLT-E-21，12/12）：篡改 APIv3 密文且 env 合法 → GET/登录/预支付均 503 `PLATFORM_SECRET_DECRYPT_FAILED`（预支付响应 `{"code":"PLATFORM_SECRET_DECRYPT_FAILED","message":"平台参数解密失败"}`）、假上游支付请求 **0 次**、不回落 env、无密钥材料；对照正常预支付 200 `wx_fake_prepay_001`（1 次外发）；退款/回调验签路径 `load_runtime()?` 返回同一错误码（代码审阅）；回归用例 `plt_x_prepay_decrypt_failure_propagates_error_code` 单跑 1 passed（第 5 节） |
| PLT-E-22 | 通过（TECH 口径） | `main-probe` PLT-E-22：带哨兵值的成功/失败提交后，审计、应用日志、错误响应均不含明文、密文、掩码片段、长度、指纹、PEM、证书序列号；仅字段名/来源/错误码。成功响应 `settings` 按 TECH §22.2 含证书 `serial_no/fingerprint` 与私钥 `fingerprint` 元数据（需求措辞「响应不含指纹/序列号」差异，O-PLT-01） |

### 2. 必测专项核对（任务清单）
- **加密与回落（通过）**：密文格式 `v1:<24 位 nonce hex>:<密文 hex>`（AES-256-GCM，随机 nonce，两次加密不同），独立 Python AESGCM 解密与提交值一致；库内密文篡改 + 同名 env 合法 → GET/自检/登录 503 `PLATFORM_SECRET_DECRYPT_FAILED`、无字段数据、不回落 env、假上游 0 请求；生产缺/非法 `CONFIG_ENCRYPTION_KEY` exit 1 且自建 TCP 探针 **0 次连接**（校验先于连库），非生产缺失密钥回退 dev 密钥并启动成功、WARN 含「固定测试密钥…该密钥泄漏即数据可解密」（`logs/api-DEVNOKEY.log`）。预支付错误码偏差见 D-PLT-01。
- **原子性与半条（通过）**：同组非法值（非法 AppID + 合法 Secret）400 后 `platform_config` 0 行、失败审计仅字段名/来源/错误码（哨兵扫描无 Secret/PEM/指纹）；27 例非法格式与超限/过期/1024 位密钥/证书均整组不落库（库快照逐字节一致）；损坏行存在时保存 share 组 503 整组回滚（share 密文/version 不变），运行时旧快照保留（`runtime-probe` ATOMIC-CORRUPT-RUNTIME：登录仍用旧 Secret 03，上游收到 03）；随后 GET 触发重载安装损坏行 → 503 且不回落 env；修复密文后恢复 200。
- **权限（通过）**：PUT/DELETE 仅 `is_super=1`；仅 `platform:read` 非超管 PUT/DELETE 403 `SUPER_ADMIN_ONLY` 且写失败审计（result=0，无提交内容）；`platform:read` 可 GET（仅掩码/元数据）与 POST self-check（TECH §22.2）；无权限账号 GET/自检 403 `FORBIDDEN`（失败审计未写，O-PLT-02）；未登录/C 端 token 401；权限种子 `platform:read` 为 `menu`、父 `setting:menu`、`module=platform`、`sort_no=95`，权限树 42 节点（10 菜单 + 32 子节点，API 与 e2e UI 双证）；私钥无查看/下载/导出接口（21 组 404/405，无 PEM），GET 仅 `********` + 元数据。
- **证书与自检（通过）**：30/7 天预警（18 天→`warn_30d/30d`、5 天→`warn_7d/7d`，边界 30d±2h、7d±2h 符合阈值），过期 400 `PLATFORM_CERT_EXPIRED` 阻止保存且旧证书保留；13 项本地自检 code/顺序与 TECH §22.5 完全一致（`APP_ID_FORMAT`…`CONFIG_ENCRYPTION_KEY`）+ 3 项 `unverified`（`MCH_KEY_MATCH`/`CREDENTIAL_VALIDITY`/`PUBLIC_REACHABILITY`，文案「未验证：…」）；`overall ∈ pass/warn/fail`；响应与平台模块源码均无「已联通/已连接/联通成功/支付可用」。
- **迁移与 schema（通过）**：`platform_config` 9 列 + 主键 + 2 索引 + 3 CHECK（`group_code ∈ miniprogram/pay/share`、`version≥1`、`length(cipher_text)>0`）；`down` 后表删除、`platform:read` 0 条，`up` 后恢复（表存在、`platform:read` menu 1 条、权限总数 42），可逆。
- **回归（通过）**：`npm ci` EXIT=0（204 包）；`cargo build --workspace --tests --bins` EXIT=0；`cargo test --workspace --no-fail-fast` **554 passed / 0 failed / 0 ignored（EXIT=0；含 `platform_tests` 43 项、既有 498 项零回退）**；`cargo fmt --all -- --check` EXIT=0；隔离 PG 17 + 当前 main 编译 `shop-api` + OSS 替身 + Chrome 跑 `npm run test:e2e`：**186 passed / 0 failed（EXIT=0，`ALL E2E PASSED: 186 checks`，`artifacts/e2e-results.json` `failed=0`、`fontViolations=0`）**，含 03 用例 19 项零回退（03 独立验收脚本未在本沙箱单独复跑）；权限树 UI 断言 PASS「42 项含 10 结构码」；6 条 console error 均为用例刻意触发的 409/403/404 业务响应。

### 3. 缺陷与观察项（分级）

| 编号 | 级别 | 是否阻断 | 摘要 |
| --- | --- | --- | --- |
| D-PLT-01 | 中 | 否（**已关闭，第 5 节复验**） | 预支付路径解密失败被 `is_configured()` 吞为 503 `WECHAT_PAY_NOT_CONFIGURED`，未按 TECH §22.4 / PLT-E-21 返回 `PLATFORM_SECRET_DECRYPT_FAILED`；首轮仍 fail-closed（503、不回落 env、0 外发、无密钥材料）；**`c7e4ff9`（修复 `5414fb4`）改为由 `prepay_jsapi` 直接传播错误码，定向复验 12/12 + 回归用例单跑通过** |
| O-PLT-01 | 观察（口径） | 否（**已关闭**） | 首轮需求 v0.7 与 TECH §22 多处口径差异（按 CTO 指示以 TECH §22 判定）：自检权限、保存契约（version/幂等/错误码/整组必填/自检回滚码）、`overall` vs `status` 枚举、`self_check` 审计动作、响应证书 serial/fingerprint 元数据；**`c7e4ff9` 已回写需求 §12 v0.7 与 TECH §22 对齐** |
| O-PLT-02 | 低 | 否（**已关闭**） | 首轮无权限 GET 403 未写失败审计；**`c7e4ff9` 需求 PLT-E-01/TECH §22.7 已明确「读取接口（含无权限 403）与自检不写操作日志」，实现与文档一致；越权写已写失败审计** |
| O-PLT-03 | 低 | 否 | 非超管 DELETE 未知字段时路径段原样写入 `operation_log.object_id/object_label`（实测 `PathSegmentMarker-9f2c` 入审计；body 值不入审计）；建议未知字段不落或归一化 |
| O-PLT-04 | 低 | 否 | `wechat_pay_platform_public_key` 的 GET `masked` 返回 PEM 首尾 2 字符 `--****--`（无实质泄露，语义为 PEM 片段）；建议返回 null 或仅元数据 |
| O-PLT-05 | 低 | 否 | 输入宽松口径：`wechat_pay_notify_url` 允许 query（`?x=1` 实测 200）；Secret/APIv3 首尾空白 trim 后接受（实测 200 入库去空白）；内部空白/占位符拒绝 |
| O-PLT-06 | 低 | 否 | 并发快照竞争：`PlatformConfigProvider::reload()` 独立连接读取后 `install_rows`，与写入提交后 `install_rows` 无互斥；并发 GET 旧行可能短暂覆盖新快照（下一请求/重载自愈） |
| O-PLT-07 | 低 | 否（**已关闭**） | 首轮文档滞后：`PROGRESS.md` 记 09 平台参数 v0.6「待开发/未派工」、需求 §12 仍 v0.6；**`c7e4ff9` 已同步：PROGRESS 09 平台参数 v0.7「后端已验收通过、待前端验收」，需求 §12 合入 v0.7，TECH §22.4/§22.8 补 D-PLT-01 修复与 555 项测试口径** |
| O-PLT-08 | 说明 | 否 | 本提交仅后端：`admin-web`/`miniprogram` 无平台参数页面/API 封装（`grep settings/platform` 0 命中），UI 层断言（页面展示、预警配色、按钮隐藏、上传弹层）未覆盖，待前端验收 |

**D-PLT-01（中，非阻断，已关闭）：预支付解密失败错误码被 `is_configured()` 吞为 `WECHAT_PAY_NOT_CONFIGURED`**
- 位置：[wechat_pay.rs](crates/infra/src/order/wechat_pay.rs#L530-L536)（`is_configured()` 对 `load_runtime()` 用 `unwrap_or(false)` 吞掉 `PLATFORM_SECRET_DECRYPT_FAILED`）与 [payment.rs](crates/infra/src/order/payment.rs#L180-L195)（`mp_prepay` 先判 `is_configured()` 返回 503 `WECHAT_PAY_NOT_CONFIGURED`，未进入 `prepay_jsapi` 的 `load_runtime()?`）。
- 复现（`probe_runtime.py` → PLT-E-21）：库内有效配置下正常预支付 200 `prepay_id=wx_fake_prepay_001`（假上游 `/pay/v3/pay/transactions/jsapi` 1 次）→ 篡改 `wechat_pay_api_v3_key` 密文且 env 同名合法 → GET 503 安装损坏快照 → `POST /mp/orders/1/pay` 返回 **503 `{"code":"WECHAT_PAY_NOT_CONFIGURED","message":"微信支付适配未配置"}`**，假上游支付请求 0 次、响应无 env 值/密钥材料。
- 期望（TECH §22.4 / PLT-E-21）：预支付/退款/回调验签解密失败均返回 503 `PLATFORM_SECRET_DECRYPT_FAILED`（或业务错误码携带该原因），不回落 env、不发起外部请求。
- 影响与建议：安全上 fail-closed（无回落、无外发、无泄露），但错误码误导排障（似「未配置」而非「解密失败」），与 CTO「解密失败必须明确报错」口径有偏差；建议 `is_configured()` 保留/区分解密错误（如返回 `Result`）或 `mp_prepay` 去掉前置 `is_configured()` 直接由 `prepay_jsapi` 的 `load_runtime()?` 传播，并补「预支付遇损坏密文」回归用例；修复后按原路径定向复验即可关闭。
- **修复与复验关闭（`main = c7e4ff9`，修复 `5414fb4`）**：`crates/infra/src/order/payment.rs` 的 `mp_prepay` 移除 `is_configured()` 前置布尔预检，由 `prepay_jsapi` 内部 `load_runtime()?` 直接传播错误码（正常未配置仍返回 503 `WECHAT_PAY_NOT_CONFIGURED`）；新增回归用例 `plt_x_prepay_decrypt_failure_propagates_error_code`。定向复验：`probe_runtime.py` **12/12 通过**（PLT-E-21 转 PASS：篡改密文+env 合法 → 预支付 503 `PLATFORM_SECRET_DECRYPT_FAILED`、假上游 0 请求、不回落 env、无密钥材料）；回归用例单跑 **1 passed / 0 failed**。详见第 5 节。**D-PLT-01 关闭。**

**观察项（不阻断，摘要见上表）**：O-PLT-01/02/07 已随 `c7e4ff9` 文档对齐关闭；O-PLT-03 未知字段路径段入审计 object_id/label；O-PLT-04 公钥 masked `--****--`；O-PLT-05 notify query/trim 宽松；O-PLT-06 reload 与写入安装快照无互斥；O-PLT-08 前端页面未实现（UI 未覆盖，待前端验收）。

### 4. 未验证项与范围外
- **未验证（不得记为已联调）**：真实微信小程序平台（jscode2session/手机号接口）——用本地假上游验证协议路径，未真实联调；真实微信支付商户平台（预支付、退款、回调验签、真实平台证书签发）——未测；真实 OSS——本地 PostObject 替身（19030），未测真实云 OSS；真实 Redis——未启动（连接拒绝降级）；生产网关/反向代理与回调公网可达——未测；真机小程序 / 微信开发者工具——未测；生产部署、真实密钥托管与 `CONFIG_ENCRYPTION_KEY` 轮换存量密文重加密方案——未测（TECH §22.3 声明不自动重加密）；03 独立验收未在本沙箱单独复跑（全量 e2e 186 项含 03 用例 19 项零回退）；压测/长稳/性能——按要求未做。
- **按要求未做**：未改产品代码/迁移/其它文档；未触碰 1224/1221 仓库；未推送、未发布；仅原位更新本文件（新增 09 平台参数后端小节）并复制到 `/home/trae/qa-platform-docs/QUALITY.md`。
- **证据路径**：`/home/trae/qa-platform-evidence/`：
  - `scripts/`：`env.sh`、`setup_dbs.sh`、`reset_db.sh`、`start_api.sh`、`upstream.mjs`（假微信/假支付上游，记录全部外发请求）、`probe_main.py`、`probe_startup.py`、`probe_runtime.py`、`probe_extra.py`、`oss_stub.mjs`、`seed_assets.mjs`、`env-M.sh`、`env-R.sh`、`env-E2E.sh`、`env-DEV-NOKEY.sh`
  - `logs/`：`00-npm-ci.log`、`01-cargo-build.log`、`03-initdb.log`、`04-pg.log`、`07-migrate-*.log`、`08-grant-*.log`、`09-seed-admin-*.log`、`10-upstream.log`、`10-oss-stub.log`、`12-vite-admin.log`、`13-vite-mp.log`、`15-seed-demo.log`、`16-seed-assets.log`、`20-probe-main.log`、`21-probe-startup.log`、`22-probe-runtime.log`、`23-probe-extra.log`、`40-cargo-test-workspace.log`、`41-cargo-fmt.log`、`42-e2e.log`、`startup-*.log`、`api-*.log`
  - `data/`：`materials.json`（独立生成 RSA 2048/1024、SPKI/PKCS#1 公钥、10 张不同有效期/序列号/位数证书）、`main-probe-report.json`（45/45）、`main-http-log.jsonl`、`startup-probe-report.json`（7/7）、`runtime-probe-report.json`（11/12，唯一失败=PLT-E-21/D-PLT-01）、`runtime-http-log.jsonl`、`extra-probe-report.json`（6/6）、`db-schema.txt`、`17-seed-assets.json`、`e2e-results-186.json`、`upstream-log.jsonl`
  - 本文件副本：`/home/trae/qa-platform-docs/QUALITY.md`（sha256 随交付汇报）。

### 5. D-PLT-01 定向复验（2026-12-27，main `c7e4ff9`）

- **结论：D-PLT-01 关闭；09 平台参数后端独立验收通过（无阻断、无中/高风险缺陷）。** 仅按原复现路径定向复验，不重跑全量 555 项与 186 项 e2e（按 CTO 要求）；首轮（`9857eaa`）结果与证据保留于第 1–4 节。
- **复核对象**：`main = c7e4ff9`（`c7e4ff9a17aed758350ba839dd5e70c305626564`，`origin/main` 一致；修复提交 `5414fb4` 已并入该快照，浅克隆下 `git log` 可见 `c7e4ff9`）；工作树仅追加本文件。修复点：[payment.rs](crates/infra/src/order/payment.rs#L179-L190) `mp_prepay` 移除 `is_configured()` 前置预检，直接调用 `prepay_jsapi` 由 `load_runtime()?` 传播 `PLATFORM_SECRET_DECRYPT_FAILED`；[platform_tests.rs](crates/api/tests/platform_tests.rs#L1526) 新增回归用例 `plt_x_prepay_decrypt_failure_propagates_error_code`。文档对齐核对：`PROGRESS.md` 09 平台参数 v0.7「后端已验收通过、待前端验收（D-PLT-01 已修复并补回归；需求 §12 与 TECH §22 口径已对齐）」；`docs/product/product-09-requirements.md` 合入 v0.7（PLT-E-01 明确读取失败不留痕、PLT-N-12 明确 `platform:read` 可自检且不写审计、PLT-E-21 明确预支付不得被吞码、PLT-N-15/16 等口径对齐）；`TECH.md` §22.2/§22.4/§22.7/§22.8 补 D-PLT-01 修复说明、读取/自检不写审计、555 项测试与回归用例；`.env.example` 同步。
- **独立环境**：本轮 `/tmp` 清理后重新初始化隔离 PG 17（`/tmp/qa-platform-pgdata`，端口 55445，`qa_plat_migrator`/`qa_plat_app` 分离，`hope_plat_runtime` 全新迁移 42 权限 + 种子超管）与 `cargo build --workspace --tests --bins`（`/tmp/qa-platform-target`，EXIT=0，`logs/50-cargo-build-c7e4ff9.log`）；本地假微信/假支付上游 19100 + `shop-api` 18182（`env-R.sh`：真实适配器指向假上游、库内三组配置 + env 兜底），运行原探针 `probe_runtime.py`。
- **结果 1：`probe_runtime.py` 12/12 PASS（首轮 11/12，唯一失败 PLT-E-21 转 PASS）**（`logs/22-probe-runtime-c7e4ff9.log`、`data/runtime-probe-report.json`、`data/runtime-http-log.jsonl`）：
  - 对照：正常支付配置下 `POST /mp/orders/1/pay` 200 `prepay_id=wx_fake_prepay_001`，假上游 `/pay/*` 收到 1 次请求。
  - 篡改 `wechat_pay_api_v3_key` 密文且 `WECHAT_PAY_API_V3_KEY` env 合法存在 → GET 503 安装损坏快照 → `POST /mp/orders/1/pay` **503 `{"code":"PLATFORM_SECRET_DECRYPT_FAILED","message":"平台参数解密失败"}`**（不再出现 `WECHAT_PAY_NOT_CONFIGURED`）；假上游 `/pay/*` 请求 **0 次**（不外发）；响应不含 env 值/私钥 PEM/密钥材料（不回落 env）；修复密文后 GET 恢复 200。
  - 同轮其余 11 项（库>env、热生效、删除回落 env、损坏行保存整组回滚且旧快照保留、解密失败不回落、分享库>env 与回落 env、正常预支付）全部保持 PASS，零回退。
- **结果 2：新增回归用例单跑通过**（`logs/51-regression-dplt01.log`）：`cargo test -p shop-api --test platform_tests plt_x_prepay_decrypt_failure_propagates_error_code -- --exact` → **1 passed; 0 failed; 0 ignored; 43 filtered out**（EXIT=0，0.65s）。
- **状态更新**：D-PLT-01 关闭；O-PLT-01（需求/TECH 口径差异）、O-PLT-02（读 403 不写审计）、O-PLT-07（PROGRESS/需求文档滞后）随 `c7e4ff9` 文档对齐关闭；O-PLT-03（未知字段路径段入审计 object_id/label）、O-PLT-04（公钥 masked `--****--`）、O-PLT-05（notify query / trim 宽松）、O-PLT-06（reload 与写入安装快照无互斥）为低风险观察仍开放（不阻断）；O-PLT-08 前端平台参数页面仍未实现（UI 断言待前端验收）。
- **未验证项**：同第 4 节（真实微信/微信支付/OSS/Redis、生产网关、真机、生产部署与密钥轮换、压测长稳；前端页面待前端验收）；本轮按要求未重跑全量 `cargo test --workspace`（555 项）与 `npm run test:e2e`（186 项）。
- **证据补充**：`logs/50-cargo-build-c7e4ff9.log`、`logs/22-probe-runtime-c7e4ff9.log`、`logs/51-regression-dplt01.log`、`data/runtime-probe-report.json`（12/12）、`data/runtime-http-log.jsonl`；本文件副本 `/home/trae/qa-platform-docs/QUALITY.md`。

## 03/04 两组小修独立复验（2026-12-27，main `63efa06`）

- **结论：6 项核对 5 项通过、1 项不通过（低危、非阻断）。** 通过：D-02-02、O-PLT-03、O-PLT-04、O-05-01、O-02-04；不通过：OBS-07-06（「返回数据总览」已移除且其余行为通过，但 analytics 无读/仅导出账号的 403 页仍残留指向来源 overview 的「返回来源页」，点击后再次请求 overview 并回到同一 403，不满足「不再循环」）。全量回归零失败。
- **复验对象**：基线 `main = 63efa06a696a7ccc563469c783a25b7a96da9197`（与 `origin/main` 一致，含 11 购物车文档合并）；其上已并入 03 后端小修 `096e9ab`（merge `7142a28`：D-02-02/O-PLT-03/O-PLT-04）与 04 前端/小程序小修 `9a705b0`（merge `ccf0a1f`：O-05-01/OBS-07-06/O-02-04/D-02-02）。本轮只做独立复验，未修改业务代码、迁移、冻结文档或其它报告；未触碰 1224/1221。
- **独立环境与方法**：未复用 03/04 测试结论，全部在独立目录重建：`/home/trae/05-verify-20261227/src`（从 `origin` 独立克隆并检出 `63efa06`）、独立构建目录 `target/`、独立 `npm ci`、独立 PostgreSQL 17.12 实例（`/tmp/qa05-pgdata`、端口 `55471`，`qa05_migrator`/`qa05_app` 分离，库 `hope05_test`/`hope05_e2e`，各 15 条迁移，`/tmp` 全新初始化）、本地 OSS 替身 `127.0.0.1:19030`、`shop-api` `127.0.0.1:8080`（`APP_ENV=development`、微信/支付/分销 mock、营销 internal、独立 token/密钥）、`admin-web` 5173 与小程序 375 浏览器预览 5174、Chrome 1440×960。除重跑项目测试外，另写 2 个独立探针（真实 HTTP + 直查隔离库 + 浏览器实渲染），不依赖 `e2e/verify.mjs` 断言。

### 1. 逐项结果（6 项）

| 编号 | 结论 | 独立证据与关键输出 | 备注 |
| --- | --- | --- | --- |
| **D-02-02** 资料乐观锁 | **通过** | 独立后端探针 **11/11**：`/mp/me` 初始 `version=0`；带 `version=0` 改昵称 200→`version=1`；同内容带旧 `version=0` 或当前 `version=1` 重复保存均 200 且 `version` 不递增；旧 `version=0` + 新内容 → **409 `application/json`** `{"code":"VERSION_CONFLICT","message":"资料已被修改，请刷新后重试","field":"version"}` 且资料未被覆盖；当前版本改内容 200→`version=2`；不传 `version` 同内容 200 不递增、不同内容 200 更新且 `version=3`。项目用例 `user_agreements_required_and_profile_version_idempotent` ok；全量 e2e `PASS [02] D-02-02 真实后端：保存回传 version，旧版本 409 明确提示并刷新最新资料，携带新版本重试成功`；小程序单测 `profileSetup.test.ts` 2 项通过 | 独立探针：`data/probe-backend-report.json`、`logs/20-probe-backend.log`；页面处理见 [setup.ts](miniprogram/src/pages/profile/setup.ts#L143-L166)、文案 [userFormat.ts](miniprogram/src/utils/userFormat.ts#L4) |
| **O-PLT-03** 未知字段审计归一化 | **通过** | 独立探针 **5/5**：非超管 `DELETE /admin/settings/platform/PathSegmentMarker-qa05-7c3e?confirm=true` → 403 `SUPER_ADMIN_ONLY`；最新 `operation_log`（module=platform/action=platform.config_delete）`result=0`、`error_code=SUPER_ADMIN_ONLY`、`object_id=unknown_field`、`object_label=unknown_field`，审计行（含 `before_json/after_json`）不含 marker；已知别名 `pay.platform_cert` → 403 且审计归一为 `wechat_pay_platform_public_key`；超管 DELETE 未知字段 → **404 `UNKNOWN_PLATFORM_FIELD`**，`object_id/object_label` 为 NULL 且不含 marker | `crates/api/tests/platform_tests.rs` 45 项全通过（含新增 `plt_x_non_super_delete_unknown_field_audit_normalized`）；实现 [service.rs](crates/infra/src/platform/service.rs#L29) / [L469-L481](crates/infra/src/platform/service.rs#L469-L481) |
| **O-PLT-04** 公钥掩码为空串 | **通过** | 独立探针 **5/5**：超管保存完整支付组（新鲜 RSA 2048 证书 PEM）200；`GET /admin/settings/platform` 中 `wechat_pay_platform_public_key.masked === ""`（严格空串，无 `-`/`BEGIN`/`CERTIFICATE`，整包响应无 `-----BEGIN`）、`configured=true`、`source=db`、`metadata` 完整（`serial_no=5A05C0DE12345678`、`rsa_bits=2048`、`expiry_status=valid`、`fingerprint` 64 hex、`not_before/not_after`）；改为 `BEGIN PUBLIC KEY` 平台公钥后仍 `masked=""`、`configured=true`、`pem_type=public_key` | 前端展示按 `configured`/证书元数据表达已配置（[platform.ts](admin-web/src/utils/platform.ts#L645-L672)）；domain 单测 `masking_never_exposes_sensitive_values` ok；实现 [platform.rs](crates/domain/src/platform.rs#L201-L206) |
| **O-05-01** 预览弹层移除替换原图 | **通过** | 全量 e2e `PASS O-05-01 素材预览弹层已移除「替换原图」按钮/事件与提示状态，全程 0 PATCH 请求`；独立 UI 探针实测预览弹层 `replace-asset-btn=0`、`replace-unsupported-notice=0`、弹层/底部无「替换原图」文案、`PATCH /admin/assets/* = 0`；源码检索 `replace-asset-btn`/`replace-unsupported-notice`/`replaceNotice` 在 `admin-web/src` 0 命中，无对应残留事件或样式（仅 `AssetCenterView.vue` 备注提示「不支持替换原图 URL 或文件内容」及 e2e 断言文本） | 组件 [AssetPreviewModal.vue](admin-web/src/components/assets/AssetPreviewModal.vue)；独立探针 `data/probe-ui-report.json`、`logs/21-probe-ui.log` |
| **OBS-07-06** analytics 403 回退与不循环 | **不通过（低危，非阻断）** | **已通过部分**：全量 e2e `PASS OBS-07-06 无 analytics:read 的 analytics 403 页隐藏「返回数据总览」且不再重复请求 overview，有读账号入口保留`；独立 UI 探针：无读（`product:write`）与仅导出（`product:write,analytics:export`）账号进 `#overview` 均落 403 `perm=analytics:read`，`forbidden-back-workbench=0`、页面无「返回数据总览/返回工作台」按钮，停留 403 期间额外 overview 请求 0；有 `analytics:read` 在 `#exports` 403 页显示并成功点击「返回数据总览」回总览（403 卡片消失）；非 analytics 的 `#user` 403 显示「返回工作台」并回 `/admin/product`（商品列表实渲染）。**未通过部分**：上述无读/仅导出账号的 403 页仍显示「返回来源页」（[ForbiddenView.vue](admin-web/src/views/ForbiddenView.vue#L22-L25)、[L85](admin-web/src/views/ForbiddenView.vue#L85) `safeFrom` 未排除来源 `/admin/analytics/overview`），点击后发起 **1 次** `GET /admin/analytics/overview`（403）并自动回到同一 403 页；与 OBS-07-06 原「无效按钮/轻微循环」同质，不满足「不再循环」 | 复现：仅 `product:write` 或 `product:write+analytics:export` 子账号登录 → 访问 `#overview` → 在 403 页点「返回来源页」→ 回到同一 403（`overviewReqsWhileClicking=1`、`backAt403=true`）。证据：`data/probe-ui-report.json`（`details.OBS-07-06_*`）、`artifacts/screenshots/qa05-obs0706-noread.png`、`qa05-obs0706-exportonly.png`。**修改建议**：`resolveForbiddenHomeTarget` 为 `null`（analytics 上下文且无 `analytics:read`）时，`safeFrom` 排除 `/admin/analytics/overview`（或隐藏「返回来源页」/改回 `/admin/product`、仅导出账号回导出中心），并补 e2e 断言点击「返回来源页」不新增 overview 请求。严重度低：无越权、无数据泄露，仅重复请求与体验死循环 |
| **O-02-04** 默认头像静态资源 | **通过** | 两处默认头像均存在且一致：`admin-web/public/assets/default-avatar.png` 与 `miniprogram/src/assets/default-avatar.png` 均 **514 B、96×96 PNG**（sha256 `63ca941fa6281cdc637250e5f7752d1a5b37abefd5a194c5fef84bb19287fe8a`）；独立探针 5173 与 5174 `GET /assets/default-avatar.png` → **200 `image/png`**、PNG 魔数正确、96×96、514 B（非 SPA HTML 兜底）；小程序生产构建 `MINIPROGRAM_API_BASE_URL=https://api.example.com npm run build --workspace=miniprogram` EXIT=0（扫描 192 文件 violations=0），`miniprogram/dist/assets/default-avatar.png` 同为 514 B/96×96 | 全量 e2e `PASS O-02-04 /assets/default-avatar.png 在后台与小程序预览均返回 200 image/png（96×96、≤5KB）`；预览中间件 MIME 修复见 [vite.preview.config.ts](miniprogram/vite.preview.config.ts#L83)；小程序单测 O-02-04 通过 |

### 2. 回归与静态检查（独立实跑）

- **Rust**：`cargo test --workspace --no-fail-fast`（`TEST_DATABASE_URL` 指向独立 `hope05_test`）→ **556 passed / 0 failed / 0 ignored**（26 个 test suite + 3 doc-tests 均为 0；EXIT=0）。其中 `platform_tests` 45 项、`user_tests` 41 项、`domain` 40 项等全部通过；`cargo fmt --all -- --check` EXIT=0。日志：`logs/40-cargo-test-workspace.log`、`logs/46-cargo-fmt.log`。
- **前端单测/检查**：`npm test` → **24 文件 153 tests 全通过**（含 `profileSetup.test.ts` 2、`analytics.test.ts` 8、`user02.test.ts` 11、`platform.test.ts` 15）；`npm run typecheck` EXIT=0；`npm run lint` EXIT=0。日志：`logs/41-npm-test.log`、`logs/43-npm-typecheck.log`、`logs/44-npm-lint.log`。
- **全量 e2e**（全新重建 `hope05_e2e` + `seed-demo` + 8 张 800×800 素材 + 独立服务 + Chrome 1440×960）：`npm run test:e2e` → **`ALL E2E PASSED: 200 checks`，EXIT=0**，`artifacts/e2e-results.json` `passed=200 / failed=0`、`fontViolations=0`；6 条 console error 均为用例刻意触发的 403/409/404 业务响应。日志：`logs/42-e2e.log`；结果与 77 张截图：`artifacts/e2e-results.json`、`artifacts/screenshots/`。
- **独立黑盒探针**：后端 `probe_backend.py` **21/21**（`logs/20-probe-backend.log`、`data/probe-backend-report.json`、`data/probe-backend-http-log.jsonl`）；前端/静态/浏览器 `probe_ui.mjs` **10/10**（`logs/21-probe-ui.log`、`data/probe-ui-report.json`，其中 `details` 保留 OBS-07-06 残留循环实测）。

### 3. 缺陷与观察项（分级）

| 编号 | 级别 | 是否阻断 | 摘要 |
| --- | --- | --- | --- |
| D-05-REV-01 | 低 | 否 | OBS-07-06 复验残留：无 `analytics:read` 的 analytics 403 页已移除「返回数据总览」，但「返回来源页」仍指向 `/admin/analytics/overview`，点击会再次 403 并回到同一页（1 次 overview 请求），「不再循环」未完全满足；建议无读时排除该来源或隐藏按钮并补 e2e 断言 |

- 其余 5 项无新缺陷；未发现高风险/中风险问题，未发现越权、数据泄露或敏感信息落审计。

### 4. 未测项与范围外

- **未验证（不得记为已联调）**：真实微信登录/手机号与微信支付商户平台；真实云 OSS（使用本地 PostObject 兼容替身 19030）；真实 Redis（未启动，降级直连）；微信开发者工具/真机小程序（5174 为 375 浏览器预览）；压测/长稳/性能；生产部署、发布与生产密钥托管；浏览器兼容矩阵（仅 Chrome headless 1440×960）。
- **按要求未做**：未修改业务代码/迁移/冻结文档；未触碰 1224/1221 仓库；未合并 `main`、未发布；仅将本文件提交并普通推送至工作分支 `trae/agent-a33e171fce166edc`（非强推，提交 `e4b7f2a`；补丁与说明见 `/home/trae/05-verify-20261227/`）。

### 5. 证据路径与提交

- 目录：`/home/trae/05-verify-20261227/`
  - `scripts/`：`env.sh`、`init_pg.sh`、`setup_dbs.sh`、`seed_admin.py`、`oss_stub.mjs`、`seed_assets.mjs`、`start_services.sh`、`run_e2e.sh`、`probe_backend.py`、`probe_ui.mjs`
  - `logs/`：`00-npm-ci.log`、`01-cargo-build.log`、`03-initdb.log`、`04-pg.log`、`05-roles.log`、`06-migrate-hope05_*.log`、`07-grant-hope05_*.log`、`08-seed-admin-hope05_*.log`、`09-setup-dbs.log`、`10-oss-stub.log`、`11-shop-api.log`、`12-vite-admin.log`、`13-vite-mp.log`、`14-services-status.log`、`15-seed-demo.log`、`16-seed-assets.log`、`20-probe-backend.log`、`21-probe-ui.log`、`40-cargo-test-workspace.log`、`41-npm-test.log`、`42-e2e.log`、`43-npm-typecheck.log`、`44-npm-lint.log`、`45-mp-prod-build.log`、`46-cargo-fmt.log`
  - `data/`：`probe-backend-report.json`（21/21）、`probe-backend-http-log.jsonl`、`probe-ui-report.json`（10/10，含 OBS-07-06 残留循环细节）、`e2e-results.json`（200/200）、`17-seed-assets.json`
  - `artifacts/`：`e2e-results.json`、`screenshots/`（77 张，含 `qa05-obs0706-noread.png`、`qa05-obs0706-exportonly.png`）
  - `src/`：独立克隆（commit `63efa06`，含构建产物 `miniprogram/dist/` 仅用于验证，不提交）
- 本次仅原位更新本文件（新增本节）；本地提交、补丁与推送状态见同目录 `HANDOFF.txt` 与 `0001-quality-05-reverify-63efa06.patch`。

## 11 购物车与商品级限购后端独立复验（2026-12-27，main `d898414`）

- **结论：119/120 通过（迁移 16/16、HTTP 黑盒 100/101、超时调度 3/3）；失败 1 项（D-11-01，低危、非阻断）。** 购物车鉴权/归属隔离、写限流 429、合并规则、多明细下单、限购占用/释放/并发、勾选态持久化主链路均通过；唯一失败为 `POST /mp/cart/select-all {selected:false}` 的 `updated_count` 把失效项也计入并刷新其 `updated_at`（与 TECH §23.2「全选/取消全选，仅作用于有效项」不一致；因失效项对外恒为 `selected=false`，无越权、无金额/限购/库存影响，低危非阻断）。
- **复验对象与基线**：`main = d898414c3d4149fb6947404513d098670eeebae0`（`origin/main` 一致）；含 03 提交 `3237a87`（购物车/限购/多明细下单，迁移 `20261227210000_cart_and_purchase_limit`）及后台布局 `37723eb`。`git diff 3237a87 d898414 -- crates migrations TECH.md` 为空，后端与迁移代码即 03 提交内容；本轮仅只读复验，未改业务代码/迁移，仅追加本节。
- **独立环境与数据库**：不复用 03 结论与测试报告。独立 PG 17.12 实例（`/home/trae/05-cart-verify-20261227/pgdata`，端口 `55433`，全新 `initdb`），独立库 `cart_mig` / `cart_mig2`（迁移）与 `cart_verify`（运行，由 `migrate` 二进制前向执行全部 16 个迁移）；独立构建目录 `target/`；`shop-api` 独立端口 `18937`（`APP_ENV=test`、微信登录与支付退款 mock、营销 internal，仅连本隔离库 `cart_verify`），目录 `/home/trae/05-cart-verify-20261227/`。黑盒用例全部经真实 HTTP + 直接查询隔离库断言，未复用 `crates/api/tests/cart_tests.rs` 的断言结论。

### 1. 逐项核对结果

| 核对项 | 结果 | 独立证据（实测关键输出） |
| --- | --- | --- |
| 迁移前向/回退与结构约束索引（TECH §23.1） | **16/16 通过** | 全新库按序执行全部 16 个 up 迁移成功；`cart_item`（`id BIGSERIAL PK`、`user_id/sku_id BIGINT NOT NULL`、`qty 1..99`、`selected DEFAULT true`、`uk_cart_user_sku`、`idx_cart_user_updated(user_id, updated_at DESC, id DESC)`）、`cart_merge_batch`（`uk_cart_merge_user_batch`、`idx_cart_merge_user_created`、`batch_id varchar(64)`）、`cart_clear_log`（`order_no PK`、`removed_count>=0`）、`product.purchase_limit`（`INT NOT NULL DEFAULT 0`、`ck_product_purchase_limit CHECK (0..9999)`）逐项与 TECH §23.1 一致；非法值（qty 0/100、重复 user+sku、removed_count -1、batch_id 65 字符、purchase_limit -1/10000）均被约束拒绝，0/9999 边界接受；down 逆序删 3 表并移除列/约束，重新 up 完全恢复（可逆） |
| `/mp/cart` 全部接口登录鉴权与归属隔离 | **通过** | 9 个接口未带令牌全部 `401 UNAUTHORIZED`；后台会话令牌访问 `GET /mp/cart` 与 `POST /mp/cart/items` 均 `401`；用户 B 读取看不到 A 条目，改量/改勾选返回 `404 CART_ITEM_NOT_FOUND`、删除 `removed_count=0`、全不选不影响 A；库中 `cart_item` 仅归属 A（qty=2 selected=true） |
| 写接口限流 429 | **通过** | 同一用户前 30 次写操作均 200，第 31 次 `429 CART_RATE_LIMITED`；`GET /mp/cart` 不计入写限流仍 200；另一用户写操作 200 不受影响 |
| 购物车基础校验/失效/截断 | **通过** | 加购相加（2+3=5）、超库存截断（库存 10 请求 15→10 reason=stock）、同 SKU 累加超 99 截断（5+95→99 reason=qty_limit）、qty 0/1.5→400 `VALIDATION_ERROR`、qty 100→400 `CART_QTY_LIMIT_EXCEEDED`、不存在 SKU→404、零价→409 `CART_SKU_OFF_SHELF`、可售 0→409 `CART_SKU_SOLD_OUT`；改量超库存截断；GET 超库存自动写回（8→5，adjustments 含 previous_qty=8/reason=stock）；下架行→`off_shelf/已下架/selected=false/line_amount=0` 且置底、不计入汇总；删除去重幂等；一键清理只删失效项 |
| 登录合并规则 | **通过** | 同 SKU 相加（3+2=5，merged_qty=2，clamped_qty=0）；请求内重复 SKU 先累加；超库存截断（8+5，库存 10→10，merged_qty=2/clamped_qty=3）；超 99 截断（98+3→99，merged_qty=1/clamped_qty=2）；限购截断（限 4，3+4→4，merged_qty=1/clamped_qty=3/limit_clamped_qty=3，limit_rejected 含该 SKU）与剩余 0（4+2→4，merged_qty=0/limit_clamped_qty=2）；失效本地项不覆盖服务端已有失效项（服务端 1005 qty=2 保持；不存在 SKU 不写入；恢复上架后回到有效区并保留 qty=2）；同 `(user_id,batch_id)` 重放返回首次快照完全一致且不重复累加（改量到 5 后重放仍返回首次快照，DB 仍 5）；不同用户同 batch_id 独立合并 |
| 多明细下单（03） | **通过** | `items[]` 一单两行；一笔订单 1 条营销 quote（库内 `marketing_quote` 该 `order_no` 仅 1 行，item_amount=4000、优惠 333、实付 3667）；行实付按商品金额分摊到分 `[1832,1835]` 合计 3667 且不超行金额；08 按 SKU 逐条锁库（两 SKU 各锁 1 件，`inventory_ledger` 该单 2 条 lock 流水）；下单后清理已结算 SKU 且 `cart_clear_log.removed_count=2`；同 nonce 重放返回原订单、quote=1、库存不重复锁、重新加购项不被误删、clear_log 仍 1；重复 SKU/qty=0/qty=100 均 400；任一 SKU 库存不足 409 `INSUFFICIENT_STOCK` 整单回滚（不建单、不锁另一 SKU、无流水、不清车）；旧版 `{sku_id,qty}` 兼容且幂等键仍为 `create:{user}:{sku}:{nonce}`；多明细键 `create:{user}:items:{sku-qty...}:{nonce}` 与旧键空间隔离；旧单重放返回原单、库存不重复锁 |
| 限购占用口径与释放 | **通过** | 占用=待支付+待发货+已发货+已完成−已退款：分别实测 `pending_pay`/`paid`/`shipped`/`completed` 占用 1 件时再买 3 件（限 3）均 409 `PURCHASE_LIMIT_EXCEEDED`，`details.occupied_qty=1/remaining_qty=2`；加购 `purchased_qty=1/remaining_purchasable=2`；同商品跨 SKU 累计（1003×3 + 1004×3，限 5）加购/改量/下单聚合请求均 409，合计 5 件允许并逐行锁库；取消待支付（`POST /mp/orders/{id}/cancel`）后 `cancelled/close_reason=user`，释放 3 件锁定并可重新下单 qty=3（仅再锁 3 件）；超时取消（创建时间回拨 2 小时并重启触发 scheduler）后 `cancelled/close_reason=timeout`、`order_log` 有 `timeout_cancel`、SKU1015 锁定 2→0、重新下单 qty=2 成功仅锁 2 件；售后退款成功（后台同意，mock 支付退款 success）部分退 `refunded_qty=1` 后原单占用 1 件、可再买 2 件；剩余全退后 `refunded_qty=2`、订单转 `refunded/close_reason=refund`，旧单占用 0（新单占用 2 时再买 2 件 409 `occupied_qty=2`） |
| 并发不超额 | **通过** | 4 线程同刻并发下单限购 2 件（SKU1007，4 个不同 nonce）：恰好 2 单 200、2 单 409 `PURCHASE_LIMIT_EXCEEDED`；库内该用户待支付订单 2 单、明细合计 2 件，`inventory_balance.locked=2`，`inventory_ledger` lock 流水 2 条合计 2 件（无多余锁库） |
| 勾选态持久化与勾选/全选接口 | **通过（1 项低危失败 D-11-01）** | 默认 `selected=true` 持久化；单项取消后 GET 保持且汇总排除；失效项不可勾选（true→409 `CART_ITEM_INVALID`）；批量勾选只作用有效项（`[1001 有效,1005 失效]`，`updated_count=1`）；取消勾选/全选/取消全选后 GET 状态一致；`select-all true` 仅选有效项 `updated_count=2`；`select-all false` 有效项状态正确但 `updated_count=3` 且失效行 `updated_at` 被刷新（见 D-11-01）。负责人已确认保留服务端勾选态，与产品文档 v0.1 的差异按要求不计失败 |

### 2. 失败项与严重度

| 编号 | 级别 | 是否阻断 | 复现与证据 | 建议 |
| --- | --- | --- | --- | --- |
| **D-11-01** `POST /mp/cart/select-all {selected:false}` 作用于失效项 | 低 | 否 | 购物车含 2 个有效项 + 1 个失效项（SKU1005）时调用 `POST /mp/cart/select-all {"selected":false}` → `200 updated_count=3`（TECH §23.2 要求「仅作用于有效项」，应为 2）；库内失效行 `updated_at` 由 `2026-12-27 23:17:51.08484+08` 变为 `23:17:51.314787+08`。实现位置：[service.rs](crates/infra/src/cart/service.rs#L833-L852) `select_items` 在 `selected=false` 且 `sku_ids` 缺省时取全部 `cart_item`，`select_all` 复用了该分支；`selected=true` 分支已限定 `valid_ids`。 | 低危非阻断：失效项对外恒 `selected=false`，不参与汇总，不影响加购/合并/下单/限购/库存，仅 `updated_count` 与失效行 `updated_at` 有副作用；建议 `selected=false` 缺省分支同样限定 `valid_ids`（或 `select_all` 显式传有效 SKU 集合），并补 `updated_count=valid_count`、失效行 `updated_at` 不变断言 |

- 其余核对项无失败；未发现高/中风险、越权、金额/库存/限购一致性问题。

### 3. 用例数与证据命令

- **用例总数 120：通过 119，失败 1（D-11-01）** = 迁移 16/16 + HTTP 黑盒 100/101 + 超时调度 3/3。
- 证据目录：`/home/trae/05-cart-verify-20261227/`：`migration_verify.sh` / `migration_verify.log`（16/16）、`verify.py` / `verify.log` / `results.json`（100/101，失败项 1 条）、`timeout_verify.py` / `timeout_results.json`（3/3）、`seed.sql`、`pgdata/`、`server.log`。
- 复现命令（隔离 PG 17.12 端口 55433，独立库；迁移/运行均为本复验专用库）：

```bash
# 1) 迁移前向/down/up 与结构约束索引（独立库 cart_mig2）
bash /home/trae/05-cart-verify-20261227/migration_verify.sh

# 2) 建独立运行库并前向迁移 + 种子（独立库 cart_verify）
psql -h 127.0.0.1 -p 55433 -U postgres -c "CREATE DATABASE cart_verify;"
MIGRATION_DATABASE_URL=postgres://postgres@127.0.0.1:55433/cart_verify \
  /home/trae/05-cart-verify-20261227/target/debug/migrate
psql -h 127.0.0.1 -p 55433 -U postgres -d cart_verify -f /home/trae/05-cart-verify-20261227/seed.sql

# 3) 独立 shop-api（端口 18937，test 模式 mock 登录/支付退款）后跑黑盒用例
APP_ENV=test DATABASE_URL=postgres://postgres@127.0.0.1:55433/cart_verify \
  APP_BIND_ADDR=127.0.0.1:18937 WECHAT_ADAPTER=mock WECHAT_PAY_ADAPTER=mock \
  MARKETING_ADAPTER=internal /home/trae/05-cart-verify-20261227/target/debug/shop-api &
python3 /home/trae/05-cart-verify-20261227/verify.py

# 4) 超时调度：将用例中待支付订单 created_at 回拨 2 小时后重启 shop-api 触发首轮 scheduler
#    （verify.py 已写入 timeout_state.json）
pkill -f '^/home/trae/05-cart-verify-20261227/target/debug/shop-api' && sleep 1
# 以上同一 env 再次启动 shop-api 后：
python3 /home/trae/05-cart-verify-20261227/timeout_verify.py
```

- 补充核对命令：`git diff --stat 3237a87 d898414 -- crates migrations TECH.md`（输出为空，确认基线后端/迁移与 03 提交一致）；失败项库内复核 `SELECT updated_at FROM cart_item WHERE user_id=<用例用户> AND sku_id=1005`。

### 4. 未覆盖场景（不记为通过）

- **写限流多实例**：仅验证单实例内存滑窗 30 次/60 秒→第 31 次 429；多实例/多进程或 Redis 共享计数未覆盖（TECH §23.3 已声明当前限制），跨实例总次数未测。
- **真实外部适配**：本次 `APP_ENV=test` 使用 mock 微信登录与 mock 微信支付/退款适配，未测真实微信登录、真实支付回调与真实渠道退款/超时补偿链路。
- **后台限购配置接口**：`GET/PUT/PATCH /admin/products/{id}/purchase-limit` 与商品创建/编辑携带 `purchase_limit` 未做 HTTP 独立复验（限购值通过隔离库 SQL 构造并验证字段约束）；未改 01 后台商品实现。
- **边界与容量**：购物车 100 个 SKU 上限（第 101 项 `CART_LIMIT_EXCEEDED`）、单次删除 200 上限、失效项 `PATCH .../selected {selected:false}` 语义、多明细超 100 行未单独断言；并发死锁压力（多商品乱序/高并发）与性能压测（吞吐/P95/P99/长稳）未做。
- **权限隔离**：迁移账号与运行账号最小权限分离未在本轮单独演练（隔离库由 postgres 单账号执行迁移与运行，仅验证隔离库与独立实例）。
- **前端/小程序与下游**：购物车页面勾选/全选 UI、未登录本机暂存登录合并联调、04 佣金对多明细订单快照处理均未独立复验（本轮范围限定后端接口与库表）。

## 11 购物车前端 / 每人限购 / D-11-01 / OBS-07-06 最后一轮独立复验（2026-12-27，main `650295f`）

- **结论：7 项核对 6 项通过、1 项不通过（D-11-FINAL-01，低危、非阻断）。** 通过：小程序购物车 M1–M8（列表/空态/未登录/失效置灰/一键清理二次确认/左滑删除/服务端勾选持久化/改量乐观更新与失败回滚/结算栏合计与服务端一致）、游客本地暂存与登录合并（相加/库存与 99 及限购截断/失效不覆盖/`batch_id` 重放幂等/合并失败保留暂存不阻塞登录可重试）、多明细结算（确认页多行价格金额与券门槛、`items[]` 下单、事务清理已结算 SKU）、限购后台新建/编辑保存回显与列表列及 `GET/PUT/PATCH` 接口与小程序超限剩余可购提示、D-11-01 关闭、OBS-07-06 关闭。不通过：加购弹层（详情 M7 与列表多规格弹层 M8）数量上限只取 `min(库存, 99)`，未按限购较小值收紧（服务端 409 兜底并提示剩余可购，不产生超限数据，属前端体验/需求偏差）。
- **基线与提交**：`main = 650295f47dd6b12eb840edc1c057aae646433c37`（= `origin/main`）。相对上一轮后端基线 `d898414` 新增 04 提交 `75589ef`（小程序购物车、后台每人限购字段/接口/列表列、OBS-07-06 收口、`e2e/cart11-verify.mjs`）与 03 提交 `4ad95b3`（D-11-01 `select-all` 修复 + 回归断言 + TECH §23.2 同步），以及合并 `a13eb57` / `650295f`。本轮未改业务代码/迁移/冻结文档，仅在 `QUALITY.md` 末尾追加本节。
- **独立环境（不复用 03/04 结论）**：独立克隆 `/home/trae/05-cart-final-20261227/src`（`git clone` 后 `main=650295f` 全量历史）；独立 `npm ci`（204 包，`NPM_CI_EXIT=0`）；独立 `cargo build --workspace --bins --tests`（`CARGO_TARGET_DIR=/home/trae/05-cart-final-20261227/target`，EXIT=0）；独立 PostgreSQL 17.12 实例（数据目录 `/home/trae/05-cart-final-20261227/pgdata`，端口 **55481**，`qafinal_migrator`/`qafinal_app` 角色分离），三个独立库：`hopefinal_test`（Rust 测试）、`hopefinal_e2e`（e2e + UI 探针）、`hopefinal_probe`（后端黑盒探针，独立 `shop-api` 端口 **18941**，种子超管 `13800000001`）；e2e 服务 `shop-api` 8080 + `admin-web` 5173 + 小程序预览 5174 + 本地 OSS 替身 19030（`APP_ENV=development`、微信登录/支付/退款/分销适配 mock、营销 internal）。

### 1. 逐项核对结果

| 核对项 | 结果 | 独立证据（实测关键输出） |
| --- | --- | --- |
| 1. 小程序购物车 M1–M8（列表/空态/未登录/失效置灰/一键清理二次确认/左滑删除/勾选全选服务端持久化/改量乐观更新与失败回滚/结算栏与服务端一致） | **通过** | 全量 e2e 含 `cart11-verify` **21/21 通过**（`ALL E2E PASSED: 222 checks`，`fontViolations=0`）；自写 UI 探针 **32/34**（2 项失败同属第 2 项 D-11-FINAL-01）中本项相关 12 项全通过：M2 空态（「购物车还是空的」+「去逛逛」）；M1/M4 2 有效 + 1 下架失效（「失效商品 1 件」/「已下架」/失效不计合计 ¥347.00/默认全选，与 `GET /mp/cart` 的 `selected_amount_cents=34700`、`selected_qty=3` 一致）；取消单项后服务端 `selected=false` 且刷新保持 ¥178.00；全选恢复 `all_selected=true` ¥347.00；乐观改量（拦截 PATCH 延迟 900ms）请求返回前界面已 `qty 2→3`、合计 ¥436.00，响应后服务端持久化 `qty=3`；左滑 `translateX(-80px)` 露出删除 → 行移除、服务端无该 SKU、合计 ¥267.00；M5 弹层含「清理 1 件失效商品」「清理后不可恢复」、取消 0 请求不改数据、确认只删失效项且有效项与合计不变；e2e 另覆盖改量失败回滚（`cart_qty_fail` 回滚到 3 并提示重试）、删除失败恢复原行（`cart_remove_fail`）、首屏失败整页重试（`cart_load_fail`）、M3 未登录态与 50 款上限 |
| 2. 加购入口：详情底栏与加购弹层（数量上限取库存、99、限购较小值）、列表卡片加购（单 SKU 直加/多规格弹层/售罄拦截不发请求） | **部分不通过（D-11-FINAL-01，低危）** | 通过：详情底栏「加入购物车」+「立即购买」、弹层默认 1 件且含双按钮、加购 2 件提示「已加入购物车」角标 2；库存 8 时弹层加至 8 加号置灰并提示「库存仅剩 8 件」（e2e M7）；列表单 SKU 直加 1 件不开弹层、请求体仅 `sku_id/qty`、多规格打开弹层、售罄按钮 `dis` 且 0 次加购请求、角标实时更新（e2e + 本探针）。不通过：限购 2、库存 50 的商品，详情加购弹层与列表多规格弹层点击加号数量 `1→2→3`、加号未置灰（副标题仍提示「每人限购 2 件」），见失败项表 |
| 3. 游客与登录：未登录本地暂存、登录后自动合并、同 SKU 相加、超库存/99/限购截断、失效不覆盖服务端、`batch_id` 重放幂等、合并失败保留暂存可重试且不阻塞登录跳转 | **通过** | 后端探针合并组 **8/8**：同 SKU 3+2=5；库存 10 时 8+5=13→10；99 上限 98+3→99；限购 4 时 3+3→4（`merged_qty=5/clamped_qty=5/limit_clamped_qty=2` 与 TECH §23 口径一致）；本地失效（下架 + 不存在 SKU）不计入且服务端既有失效行仍 `qty=2`；同 `(user,batch_id)` 重放响应完全一致且不重复累加；不同用户同 `batch_id` 独立合并；请求内重复 SKU 先累加。e2e 另覆盖 `CART-N-12/13/14`、`CART-E-10` 合并失败保留暂存重试、`CART-N-11` 真实 mock 直登自动合并清空暂存。本探针：未登录加购仅写 `hope_cart_guest_v1`（qty=2，0 次服务端写请求）；在登录页注入 `cart_merge_fail` 后完成登录仍跳回购物车并显示「合并失败，点击重试」，本机暂存保留、服务端 0 行；恢复后点击重试成功写入 qty=2 且暂存清空 |
| 4. 多明细结算：确认订单页多行价格与金额、券门槛、下单传 `items[]`、服务端事务清理已结算 SKU | **通过** | 本探针确认订单页：2 行明细 ¥89.00×2=¥178.00、¥169.00×1=¥169.00，商品金额 ¥347.00；满 ¥50 券显示「已满 ¥50.00」、满 ¥500 券显示「未达 ¥500.00 门槛」；选未达门槛券预估仍 ¥347.00 且预览「未达门槛」，选满 ¥50 减 ¥5 券预估 ¥342.00 并展示所选券。后端探针结算组 **15/15**：`items[]` 一单两行 `item_amount=34700/coupon_discount_amount=500/pay_amount=34200`；订单详情两行 `unit_price/qty/item_amount` 为 8900×2=17800、16900×1=16900；`marketing_quote` 该 `order_no` 仅 1 条且 34700/500/34200；`inventory_ledger` 两条 `lock` 流水 2/1；下单后购物车仅剩未勾选 SKU、`cart_clear_log.removed_count=2`；同 nonce 重放返回原单、库存不重复锁、重加购项不被误删、`clear_log` 仍 1 行；门槛不足（347<500 元）非 200 拒绝且不建单/不锁库/不清车；重复 SKU、qty 0/100 均 400；任一 SKU 库存不足 409 `INSUFFICIENT_STOCK` 整单回滚（不建单、不锁另一 SKU、不清车）。e2e `11 CART-CHK` 验证去结算带 `source=cart`、提交仅含 2 条已选 `items`、成功清理与 409 不删购物车 |
| 5. 限购：后台新建/编辑保存「每人限购」并回显、列表列展示、`GET/PUT/PATCH` 接口、小程序超限提示剩余可购数 | **通过** | 后端探针限购后台组 **17/17**：新建携带 `purchase_limit=3` 回显 3；`GET /admin/products` 列表项返回 3；`GET /admin/products/{id}/purchase-limit` 返回 `product_id/purchase_limit=3/updated_at`；`PATCH`→5、`PUT`→7、`PATCH /admin/products/{id}`→4 并再次 GET 回显 4；`-1/10000/100000` 返回 400 `VALIDATION_ERROR` 且原值不变；`0` 与 `9999` 边界接受；无 `product:write` 的只读后台账号 `PUT/PATCH` 返回 403；新建 `purchase_limit=10000` 400 拦截。e2e `11 后台商品新建/编辑页…回填、整数校验保存及专用 GET/PUT/PATCH 接口联通` 与 `列表展示「每人限购」列` 通过。小程序超限：e2e 与探针均为 `409 PURCHASE_LIMIT_EXCEEDED` 文案「每人限购 2 件，剩余可购 0 件 / 2 件，请减少数量后再试」且无笼统「操作失败」；跨 SKU 累计、改量被拒保持原量、下单占用与取消释放（后端探针限购组 **11/11**）均通过 |
| 6. D-11-01 关闭核验：`POST /mp/cart/select-all {"selected":false}` 的 `updated_count` 等于有效项数、失效行 `updated_at` 不变、失效项对外恒 `false` | **通过** | 后端探针 D-11-01 组 **9/9**：2 有效 + 1 失效（SKU 下架）时 `select-all {"selected":false}` 返回 200 `updated_count=2`、`selected=false`；库内失效行 `updated_at` 前后完全一致（`before == after`），有效行 `updated_at` 已刷新；`GET /mp/cart` 全部行 `selected=false` 且 `selected_qty=0`；再次取消全选仍 `updated_count=2` 且失效行 `updated_at` 仍不变；批量 `select {selected:false, sku_ids:[有效,失效]}` `updated_count=1` 且失效行未刷新；`select-all {selected:true}` `updated_count=2`、失效行 `updated_at` 不变且对外恒 `false`、`all_selected=true`。e2e `cart11-verify` 与 `cargo test`（`cart_tests` 新增断言）同向通过 |
| 7. OBS-07-06 关闭核验：无 `analytics:read` 账号 403 页「返回数据总览」与「返回来源页」均不再打 overview、无循环；有读权限与非 analytics 403 行为正确 | **通过** | 独立浏览器探针 OBS 组 **13/13 通过**（e2e 另有 2 项 `OBS-07-06` 断言通过）：无读账号（`product:write`）与仅导出账号（`product:write+analytics:export`）访问 `#overview` 落入 `#403?...perm=analytics:read...from=/admin/analytics/overview...`；`forbidden-back-workbench=0`、`forbidden-back-source=0`，页面无「返回数据总览」「返回来源页」文案；进入 403 页仅首次路由产生 1 次 overview 403，落页后停留与点击卡片期间新增 overview 请求 **0** 次且保持 403 不跳转；有读账号（`product:write+analytics:read`）总览正常渲染，访问 `#exports` 落 403（`analytics:export`）显示「返回数据总览」且无「返回来源页」，点击后回到总览且 overview 仅新增 1 次成功请求（0→1）；非 analytics 403（缺 `user:read` 访问 `#user`）显示 `user:read` 与「返回工作台」，点击进入商品列表页并真实渲染，overview 请求 0 次 |

### 2. 失败项、观察项与严重度

| 编号 | 级别 | 是否阻断 | 复现与证据 | 建议 |
| --- | --- | --- | --- | --- |
| **D-11-FINAL-01** 加购弹层（详情 M7 / 列表多规格 M8）数量上限未取限购较小值 | 低 | 否 | 新建 `purchase_limit=2`、库存 50 的在售商品：已登录进入详情「加入购物车」弹层，连续点加号数量 `1→2→3`，加号未置灰（`plusDisabled=false`），弹层副标题仍为「库存 50 件 · 单件最多 99 件 · 每人限购 2 件」；多规格商品在商品列表弹层同样加到 3。证据：`data/probe-ui-final.json` → `details["M7_限购弹层上限"]={qtyBefore:1,qtyAfter1:2,qtyAfter2:3,plusDis:false}`、`details["M8_限购列表弹层上限"]={listQtyAfter:3}`，截图 `artifacts/screenshots/qa05final-m7-limit-sheet.png`、`qa05final-m8-limit-sheet.png`。代码位置：[detail.ts](miniprogram/src/pages/product/detail.ts#L147-L160) `sheetQtyMeta` 与 [list.ts](miniprogram/src/pages/product/list.ts#L273-L286) `computeAddQtyMeta` 的 `maxQty = min(stock, 99)` 未并入 `product.purchase_limit`。服务端仍兜底：点击加购返回 `409 PURCHASE_LIMIT_EXCEEDED` 且弹层提示「每人限购 2 件，剩余可购 2 件，请减少数量后再试」，不产生超限购物车/订单数据；e2e `M7` 原用例只覆盖库存上限与 409 提示，未覆盖限购收紧。 | 低危非阻断：将 `maxQty` 改为 `min(stock, 99, purchase_limit > 0 ? purchase_limit : 99)`（若可取得占用/其他 SKU 数量，再以剩余可购收紧），并在 `cart11-verify` 增加「限购 2、库存 50 时弹层加号最多到 2 并置灰」断言；购物车页步进器已正确取 `min(库存, 99, remaining_purchasable)`，可复用 `cartRowMaxQty` 口径。**2026-12-28 定向复验通过并关闭，见第 12 节** |

- 其余核对项无失败；未发现越权、金额/库存/限购/券一致性问题，未发现敏感日志或接口契约回归。
- **观察项（非阻断、非本轮引入）**：
  - **O-11-FINAL-01**：`PUT/PATCH /admin/products/{id}/purchase-limit` 对非整数 JSON（`1.5`）由 Axum Json 提取器返回 `422` 纯文本而非 `400 VALIDATION_ERROR` JSON（值未写入、原值保持 4；整数越界 `-1/10000/100000` 返回 400 JSON）。属全局 Json 提取通用行为，建议后续统一映射为 400 业务错误体；不影响限购正确性。
  - **O-11-FINAL-02**：非 analytics 403 页（如缺 `user:read` 从 `#user` 路由守卫进入）仍保留「返回来源页」按钮且 `from=/admin/user`，点击会再次命中同一守卫回到同一 403；属各模块通用既有行为（OBS-07-06 专项仅收敛 analytics），建议后续统一对「无权路由来源」隐藏或回落工作台。

### 3. 用例数与证据命令

- **按核对项：7 项 → 通过 6、不通过 1（D-11-FINAL-01，低危非阻断）。**
- **按执行断言：共 1098 项 → 通过 1096、失败 2（同一缺陷 D-11-FINAL-01）** = 前端单测 166/166（25 文件）+ 静态检查 2/2（`typecheck` EXIT=0、`lint` EXIT=0）+ 全量 e2e 222/222（含 `cart11-verify` 21/21、`OBS-07-06` 2/2；`fontViolations=0`）+ 小程序生产构建与 dist 扫描 1/1（204 文件 `violations=0`）+ 后端黑盒探针 99/99（D-11-01 9/9、限购后台 17/17、限购占用释放 11/11、合并 8/8、多明细结算 15/15、鉴权隔离与限流 13/13、基础校验/失效/清理 25/25、环境夹具 1/1）+ 独立 UI 探针 32/34（2 失败均为同一 D-11-FINAL-01）+ Rust 全量 `cargo test --workspace --no-fail-fast` **574/574**（27 套件含 doc-tests，0 failed / 0 ignored，EXIT=0；独立快速库 `/tmp/qa05final-pgdata-fast` 端口 55482，日志 `40b-cargo-test-fast.log`，含 `cart_tests` 12 项）。
- **证据目录**：`/home/trae/05-cart-final-20261227/`
  - `logs/`：`00-npm-ci.log`、`01-cargo-build.log`、`03-initdb.log`~`16-seed-assets.log`、`40b-cargo-test-fast.log`（`574 passed; 0 failed; 0 ignored`）、`41-npm-test.log`、`42-e2e.log`（`ALL E2E PASSED: 222 checks`）、`43-npm-typecheck.log`、`44-npm-lint.log`、`45-mp-prod-build.log`、`45b-mp-scan.log`（`files=204, violations=0`）、`61`~`65`（探针库迁移/授权/种子/独立 API）、`70-probe-backend.log`（`99/99 passed`）、`71-probe-ui.log`（`32/34 passed`，2 失败）。
  - `data/`：`e2e-results.json`（`passed=222, failed=0, fontViolations=[]`）、`probe-backend-final.json`（`99/99`）、`probe-ui-final.json`（`32/34`，含 `details["M7_限购弹层上限"]` 与 OBS 请求计数）。
  - `artifacts/screenshots/`：`qa05final-obra-*.png`、`qa05final-nonanalytics-403-to-product.png`、`qa05final-m7-limit-sheet.png`、`qa05final-m8-limit-sheet.png` 等；`scripts/`：`env.sh`、`init_pg.sh`、`setup_dbs.sh`、`start_services.sh`、`run_e2e.sh`、`setup_probe_env.sh`、`probe_backend_final.py`、`probe_ui_final.mjs`；`src/`：独立克隆（`650295f`）；`pgdata/`：独立 PG 实例。
- **复现命令**（隔离 PG 端口 55481；API 18941 为探针库 `hopefinal_probe`，8080/5173/5174 为 e2e 环境）：

```bash
# 1) 独立克隆 + 独立构建 + 独立库与全量 e2e（222 项 + fontViolations）
cd /home/trae/05-cart-final-20261227/src
npm ci && npm run typecheck && npm run lint && npm test
bash /home/trae/05-cart-final-20261227/scripts/run_e2e.sh      # e2e 库 hopefinal_e2e，日志 logs/42-e2e.log
MINIPROGRAM_API_BASE_URL=https://api.example.com npm run build --workspace=miniprogram

# 2) 后端黑盒探针（独立库 hopefinal_probe / 独立 API 18941）
bash /home/trae/05-cart-final-20261227/scripts/setup_probe_env.sh
python3 /home/trae/05-cart-final-20261227/scripts/probe_backend_final.py   # 99/99
# 3) 独立 UI 探针（OBS-07-06 + 小程序 M1–M8 + 加购弹层限购上限 + 确认页券门槛）
node /home/trae/05-cart-final-20261227/scripts/probe_ui_final.mjs          # 32/34，失败 2 同属 D-11-FINAL-01
```

### 4. 未覆盖场景（不记为通过）

- **微信开发者工具与真机**：小程序仅通过 375 预览壳（Vite + wx shim）与生产构建 `dist/` 静态扫描验证，未在微信开发者工具运行、未真机联调（`wx.requestPayment` 仅预览模拟弹窗）。
- **真实支付与微信登录**：`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`DISTRIBUTION_WECHAT_ADAPTER=mock`、`COMMISSION_ADAPTER=mock`，真实微信登录/手机号解密、真实微信支付商户平台与回调、真实渠道退款/超时补偿未测。
- **真实外部服务与多实例**：OSS 为本地 PostObject 替身（19030），Redis 未启动（写限流为单实例内存滑窗，多实例/共享计数未测）；未做并发/性能压测与长稳（吞吐、P95/P99）。
- **浏览器兼容与极端边界**：仅 Chrome headless 1440×960 / 900×1050 预览；购物车 100 SKU 上限、单次删除 200 上限、合并超 100 条、4 并发限购竞争与多商品乱序死锁压力未在本轮重复实测（后端竞争与超时链路见上一节 03 独立复验记录，不作为本轮通过依据）。

## 12 D-11-FINAL-01 定向复验（2026-12-28，main `9c27557`，修复提交 `b559235`）

- **结论：通过；D-11-FINAL-01 关闭（低危项修复有效，回归面未被改坏）。** 核对点 5/5 通过：详情 M7 与列表多规格 M8 加购弹层数量上限按 `min(可售库存, 99, 限购上限)` 收紧（限购为 0 时忽略限购维度）；`purchase_limit=2`、库存 50 时最多到 2、加号置灰、继续点击不增、提交 `qty=2` 且服务端购物车停在 2；购物车行限购口径未改坏；e2e 新增断言真实存在且可分别失败（临时回退 `detail.ts` 命中 M7 断言失败、回退 `list.ts` 命中 M8 断言失败，恢复后 `git diff 9c27557` 为空、探针复跑 16/16 通过）。
- **基线与改动范围**：独立克隆 `main = 9c27557c560fbd928cd5dbea82551ee7dbff2572`（合并 `caf2bc0` 与 `b559235`，`b559235` 为 `9c27557` 祖先）。`git diff --stat caf2bc0 9c27557` 仅 4 个文件 71+/4-：`miniprogram/src/pages/product/detail.ts`、`miniprogram/src/pages/product/list.ts`、`miniprogram/src/utils/__tests__/cart11.test.ts`、`e2e/cart11-verify.mjs`；未改后端、迁移、购物车页与既有 e2e 断言。本轮未改业务代码，仅临时回退上述 2 个前端文件验证断言有效性并已恢复（恢复后 `git status` 干净、`HEAD=9c27557`），仅在 `QUALITY.md` 追加本节。
- **独立环境（不复用上一轮结论/服务/库）**：独立克隆 `/home/trae/05-final-reverify-20261228/src`（`npm ci` 204 包 EXIT=0；`cargo build --workspace --bins --tests`，`CARGO_TARGET_DIR=/home/trae/05-final-reverify-20261228/target`，EXIT=0）；独立 PostgreSQL 17.12 实例（端口 55501，数据目录 `/tmp/qa05rev-pgdata`，角色 `qarev_migrator`/`qarev_app` 分离，独立库 `hoperev_e2e`，迁移由 `migrate` 前向执行）；e2e 服务 `shop-api` 8080 + `admin-web` 5173 + 小程序预览 5174 + 本地 OSS 替身 19030（`APP_ENV=development`，微信登录/支付/退款/分销 mock，营销 internal）。

### 1. 逐项核对结果

| 核对点 | 结果 | 独立证据（实测关键输出） |
| --- | --- | --- |
| 1. 详情 M7 加购弹层数量上限 `min(可售库存, 99, 限购剩余可购件数)` | **通过** | 新建 `purchase_limit=2`、库存 50 商品：弹层初始 qty=1、副标题「库存 50 件 · 单件最多 99 件 · 每人限购 2 件」；连续点加号 3 次后 qty=2，加号 `class="cart-step-btn dis"` 置灰，置灰后继续点击仍为 2；提交仅 1 次 POST 且 body `{"sku_id":125,"qty":2}`、提示「已加入购物车」，`GET /mp/cart` 该 SKU `qty=2`（`purchase_limit=2`、`available_stock=50`、`remaining_purchasable=2`）。代码：[detail.ts](miniprogram/src/pages/product/detail.ts#L147-L165) `sheetQtyMeta` 改用 `cartRowMaxQty({available_stock, purchase_limit, remaining_purchasable: purchaseLimit>0?purchaseLimit:undefined})`。证据 `data/probe-ui-d11.json` → `details.M7`，截图 `artifacts/screenshots/d11-m7-detail-limit2-max2.png` |
| 2. 列表多规格 M8 加购弹层数量上限 | **通过** | 新建 `purchase_limit=2`、库存 50×2 多规格商品，列表点击加购打开弹层：连续点加号 3 次后 qty=2、加号 `class="cart-step-btn dis"` 置灰、继续点击仍为 2；提交仅 1 次 POST `{"sku_id":131,"qty":2}`，`GET /mp/cart` 该 SKU `qty=2`。代码：[list.ts](miniprogram/src/pages/product/list.ts#L273-L291) `computeAddQtyMeta` 同样改用 `cartRowMaxQty`。证据 `data/probe-ui-d11.json` → `details.M8`，截图 `artifacts/screenshots/d11-m8-list-limit2-max2.png` |
| 3. 限购为 0 时忽略限购维度 / `min` 边界 | **通过** | `purchase_limit=0`、库存 50：详情弹层点加号 2 次到 3、加号未置灰（`cart-step-btn` 无 `dis`）、副标题不含限购；单测新增 `cartRowMaxQty({available_stock:50,purchase_limit:0,remaining_purchasable:0})=50` 通过；边界「库存 1、限购 2」：初始 qty=1 即置灰、点击不增。证据 `data/probe-ui-d11.json` → `details.limitZero`、`details.edgeStock1Limit2` |
| 4. 购物车行限购口径未被改坏 | **通过** | 购物车页代码未改（[cart/index.ts](miniprogram/src/pages/cart/index.ts#L39-L69) 仍以服务端 `remaining_purchasable` 走 `cartRowMaxQty`）。UI 探针：限购 2 库存 50、行 qty=2 → 加号 `st-btn dis`、点击不增、服务端仍 2；减到 1 后加号恢复可点，加回 2 后重新置灰且服务端=2；同商品跨 SKU 各 1 件（限购 2）→ 两行 `remaining_purchasable=1`、两行加号均置灰且点击不增。证据 `data/probe-ui-d11.json` → `details.cartRow`，截图 `artifacts/screenshots/d11-cart-row-limit2-disabled.png` |
| 5. e2e 新增断言真实存在且能失败 | **通过** | 新增断言位于 [cart11-verify.mjs](e2e/cart11-verify.mjs#L316-L369)（M7/M8 各含数量=2、加号 `dis`、继续点击不增、POST `qty=2`、服务端购物车=2）。临时回退 `detail.ts` 到 `caf2bc0` → 仅跑 cart11 在 `M7 限购 2 库存 50 弹层数量最多应到 2` 失败（`logs/72-revert-detail-cart11.log`，passed=6/ok=false）；恢复 `detail.ts` 后回退 `list.ts` 到 `caf2bc0` → 在 `M8 限购 2 库存 50 列表弹层数量最多应到 2` 失败（`logs/73-revert-list-cart11.log`，passed=6/ok=false）；随后恢复两文件，`git diff 9c27557` 为空，UI 探针复跑 16/16 通过（`logs/74-probe-ui-d11-restored.log`） |

### 2. 执行结果与用例数

- **前端单测**：`npm test` 25 文件 **166/166 通过**（含 `miniprogram/src/utils/__tests__/cart11.test.ts` 新增 2 条 `cartRowMaxQty` 断言），EXIT=0（`logs/41-npm-test.log`）。
- **静态检查**：`npm run typecheck` EXIT=0（`logs/43-npm-typecheck.log`）；`npm run lint` EXIT=0（`logs/44-npm-lint.log`）。
- **全量 e2e**：`npm run test:e2e` → `ALL E2E PASSED: 223 checks`，`failed=0`，`fontViolations=[]`，E2E_EXIT=0；含新增 `11 D-11-FINAL-01 加购弹层限购上限收紧：限购 2 库存 50 时 M7/M8 弹层最多到 2、加号置灰、提交数量与购物车也停在 2` 通过（`logs/42-e2e-pass.log`、`data/e2e-results.json`）。
- **定向 UI 探针**：`scripts/probe_ui_d11.mjs` **16/16 通过**（M7 6 项、M8 4 项、限购 0/边界 2 项、购物车行限购 3 项、pageerror=0），`logs/71-probe-ui-d11.log`、`logs/74-probe-ui-d11-restored.log`、`data/probe-ui-d11.json`。
- **断言有效性反向验证**：2/2 按预期失败（`detail.ts` 回退命中 M7 断言、`list.ts` 回退命中 M8 断言），验证后已恢复源码。

### 3. 观察项（非阻断、非本轮引入）

- **O-12-REV-01（e2e 既有断言竞态，非 `b559235` 引入）**：[cart11-verify.mjs](e2e/cart11-verify.mjs#L528-L531) 在等待购物车行 DOM 移除后立即查询服务端；而 [cart/index.ts](miniprogram/src/pages/cart/index.ts#L518-L551) 先乐观移除行再异步 `POST /mp/cart/items/remove`。复现 `logs/75-observation-delete-race.log`：10 次中 2 次立即 GET 仍见该项、300ms 后均消失（FUSE 盘 PG 上 6/10）；DELETE 实际 200 且 ~10ms 返回。前两次全量 e2e 在 `/home/trae` FUSE 盘独立 PG 上因此既有断言失败（213 项通过后中断），切换 `/tmp` 独立 PG 后全量 223/223 通过。未改购物车页与既有断言，建议后续将该断言改为等待 DELETE 响应或轮询服务端。
- **O-12-REV-02（低、仅提示文案）**：[list.ts](miniprogram/src/pages/product/list.ts#L375) 列表弹层达上限后点击加号调用 `cartMaxQtyReason(this.data.addSheetMaxQty, stock)` 未传 `purchase_limit`，限购 2/库存 50 时会提示「库存仅剩 50 件」而非「每人限购 2 件，已达可购上限」（详情 M7 已正确传限购）。不影响数量上限、置灰、提交与服务端数据，建议后续与 `detail.ts` 对齐传入 `product.purchase_limit`。

### 4. 未覆盖场景（不记为通过）

- 本轮仅定向复验 D-11-FINAL-01 及其回归面，未重跑上一轮完整购物车验收、后端黑盒探针与 Rust 全量 `cargo test`（不作为本轮通过依据）。
- 微信开发者工具与真机、真实微信登录/支付/退款、真实云 OSS 与 Redis、多实例、并发/性能/长稳未测；仅 Chrome headless 375 预览壳验证。
- 详情/列表接口仅返回商品级 `purchase_limit`，未返回用户级剩余可购数；弹层按 `purchase_limit` 收紧，已购占用/跨 SKU 占用导致剩余更小时仍由服务端 `409 PURCHASE_LIMIT_EXCEEDED` 兜底并提示剩余可购（e2e 原有 409 用例通过）。

### 5. 证据路径与复现命令

- **证据目录**：`/home/trae/05-final-reverify-20261228/`
  - `src/`：独立克隆（`main=9c27557`，验证后 `git status` 干净）；`target/`：独立构建产物；`pgdata` 已停用，运行实例数据目录 `/tmp/qa05rev-pgdata`（端口 55501）。
  - `logs/`：`00-npm-ci.log`、`01-cargo-build.log`、`41-npm-test.log`、`42-e2e-pass.log`、`43-npm-typecheck.log`、`44-npm-lint.log`、`71-probe-ui-d11.log`、`72-revert-detail-cart11.log`、`73-revert-list-cart11.log`、`74-probe-ui-d11-restored.log`、`75-observation-delete-race.log`。
  - `data/`：`e2e-results.json`（`passed=223, failed=0, fontViolations=[]`）、`probe-ui-d11.json`（`16/16`，含 M7/M8/限购 0/边界/购物车行详情）、`cart11-only-pass.json`、`cart11-revert-detail.json`、`cart11-revert-list.json`。
  - `artifacts/screenshots/`：`d11-m7-detail-limit2-max2.png`、`d11-m8-list-limit2-max2.png`、`d11-cart-row-limit2-disabled.png`；`scripts/`：`env.sh`、`init_pg.sh`、`setup_dbs.sh`、`start_services.sh`、`run_e2e.sh`、`probe_ui_d11.mjs`、`run_cart11_only.mjs`。

```bash
# 1) 独立克隆 + 依赖/构建 + 单测/静态检查
cd /home/trae/05-final-reverify-20261228/src
npm ci && npm run typecheck && npm test && npm run lint
# 2) 独立 PG(55501) + 独立库 + 服务 + 全量 e2e（223 项）
bash /home/trae/05-final-reverify-20261228/scripts/run_e2e.sh
# 3) 定向 UI 探针（16 项）
node /home/trae/05-final-reverify-20261228/scripts/probe_ui_d11.mjs
# 4) 断言有效性反向验证（临时回退后恢复，勿提交回退）
cd /home/trae/05-final-reverify-20261228/src
git checkout caf2bc0 -- miniprogram/src/pages/product/detail.ts
node /home/trae/05-final-reverify-20261228/scripts/run_cart11_only.mjs   # 预期 M7 断言失败
git checkout 9c27557 -- miniprogram/src/pages/product/detail.ts
git checkout caf2bc0 -- miniprogram/src/pages/product/list.ts
node /home/trae/05-final-reverify-20261228/scripts/run_cart11_only.mjs   # 预期 M8 断言失败
git checkout 9c27557 -- miniprogram/src/pages/product/list.ts
git status --short   # 应为空
```

## 13 底部导航购物车 + 四页底栏统一 + 我的页真跳转独立复验（2026-12-28，main `6036365`，后端 `481e083` + 前端 `92e11cb`）

- **结论：通过（6/6 核对点通过，无阻断/高/中危缺陷；4 项低危观察项/说明，均非阻断）。** 后端三处白名单（保存、发布、`/api/nav` 运行时过滤）都认 `cart`；后台下拉、无目标 ID、提示、本地预检/发布预览同步通过；发布含 `cart` 导航后首页与分类/商品列表/购物车/我的底栏条目一致，四处点击购物车均 `reLaunch` 进入 `/pages/cart/index` 且无占位 toast，购物车页高亮正确，我的页购物车入口真跳转；四页在无发布配置/`/api/nav` 500/网络失败时回退默认四项「首页/分类/购物车/我的」且不白屏；`e2e/README.md` §10 已写明升级顺序且顺序在代码上成立（另实测旧版小程序在步骤 2→3 窗口的兼容风险，见 O-13-02）；`npm run typecheck`、`lint`、`test`（173/173）、`test:e2e`（227/227，`fontViolations=[]`）全绿，四页底栏 62px/7px/9.5px/21px 与改动前一致。
- **基线与改动范围**：独立克隆 `main = 6036365d4734f09483e48e4f792a6885f5f2d684`，`git rev-list --parents -n 1 6036365` 为 `481e0836df25a06549b4500ee3c5237771bc43e9`（后端）+ `92e11cbe735de82be140b5063599c535d8a3bb3c`（前端）；`git diff --stat 9ba1026 6036365` 共 24 文件 +872/-70（后端 4 文件 185+/6-，前端/测试/文档 20 文件），**无迁移文件变更**；本轮未改业务代码，独立克隆 `git status` 干净（`HEAD=6036365`），仅在 `QUALITY.md` 追加本节。
- **独立环境（不复用 03/04 结论/服务/库）**：独立克隆 `/home/trae/05-nav-cart-20261228/src`；独立 `npm ci`（EXIT=0）与 `cargo build --workspace --bins --tests`（`CARGO_TARGET_DIR=/home/trae/05-nav-cart-20261228/target`，3m10s，EXIT=0）；独立 PostgreSQL 17.12 实例（端口 55521，数据目录 `/tmp/qa05nav-pgdata`，角色 `qanav_migrator`/`qanav_app` 分离，独立库 `havenav_e2e`/`havenav_test`，全部迁移由 `migrate` 前向执行并种子超管）；e2e 服务 `shop-api`(8080) + `admin-web`(5173) + 小程序预览(5174) + 本地 OSS 替身(19040)，`APP_ENV=development`、微信登录/支付/退款/分销 mock、营销 internal、Redis 未启动（单实例内存限流）。

### 1. 逐项核对结果

| 核对点 | 结果 | 独立证据（实测关键输出） |
| --- | --- | --- |
| 1. 后端三处白名单都认 `cart`（保存、发布、`/api/nav` 运行时过滤；重点抓「后台能保存但 `/api/nav` 静默剔除」） | **通过** | 静态：① 规范化白名单 [decoration.rs](crates/domain/src/decoration.rs#L1399) `normalize_nav_items` 允许 `cart`；② 目标校验 [service.rs](crates/infra/src/decoration/service.rs#L1755) `validate_link_target_on` 对 `cart` 放行（保存 `save_nav` L1953 与发布 `publish_nav` L2041 均经 `prepare_nav_items*` → `normalize_nav_items` + `validate_link_target_on(..., nav_strict=true)` L1944-L1948；发布成功后 `cache_invalidate(&[KEY_NAV])` L2120）；③ 运行时过滤 [service.rs](crates/infra/src/decoration/service.rs#L2848) `nav_item_target_valid` 对 `cart => true`。黑盒 `scripts/probe_backend_nav.mjs` **18/18 通过**：B04 保存含 cart 草稿 200 且 `link={type:"cart",target_id:null}`；B06 草稿未发布时 `/api/nav` 仍为旧 `fallback=true`；B07 发布 200 且 `published_items` 含 cart；B08 先预热 `fallback=true` 缓存再发布，立即 `GET /api/nav` 返回 `fallback=false`、4 项含 cart、`hidden_count=0`、图标齐全；**B10/B11 两项极限 `[page, cart]`（空 body 走草稿发布路径）→ `/api/nav` `fallback=false`、2 项均保留、含 cart、`hidden_count=0`**（若运行时漏过滤会只剩 1 项并触发 fallback）；B12 携带历史 `target_id=123` 的 cart 仍保存/发布并保留；B13 非法 `not_a_type` 仍 400 `LINK_INVALID`（白名单未放宽）；B15 重复发布幂等 200；B16 仅 1 项仍 400 `NAV_COUNT_INVALID`；B18 已恢复 DB 原始草稿。证据 `logs/70-probe-backend-nav.log`、`data/probe-backend-nav.json` |
| 2. 后台：下拉出现「购物车」、选中后无目标 ID、提示正确、本地预检与发布预览同步 | **通过** | 独立 UI 探针 `scripts/probe_ui_nav.mjs` U01–U09 通过：类型下拉含 `{value:"cart", text:"购物车"}`；选中后 `nav-target-2` 不存在；提示文本 `跳转站内购物车`；草稿实时预览 4 项 `[首页,分类,购物车,我的]`；UI「保存草稿」PUT 200 且草稿含 cart、`/api/nav` 仍 `fallback=true`；发布弹窗 `nav-publish-precheck` 为 `dec-alert-success` 且文本 **精确等于** `图标与跳转目标本地预检通过：首页 · 分类 · 购物车 · 我的`（与草稿预览顺序/文案同步）；UI「确认发布导航」POST 200，`/api/nav` `fallback=false`、4 项含 `cart(target_id=null)`、`hidden_count=0`；发布后后台「小程序当前已生效导航」预览（`nav-published-preview-bar`）显示含购物车的 4 项（`probe_post_e2e_legacy.mjs` A01 实测 `tabs=[首页,分类,购物车,我的]`）。证据 `logs/71-probe-ui-nav.log`、`logs/72-probe-post-e2e-legacy.log`、`data/probe-ui-nav.json`、`data/probe-post-e2e-legacy.json`，截图 `qa05nav-admin-cart-selected.png`、`qa05nav-admin-publish-modal.png`、`qa05nav-admin-published-preview.png`。代码：[DecorationNavView.vue](admin-web/src/views/DecorationNavView.vue#L258-L273)、[decoration.ts](admin-web/src/utils/decoration.ts#L265-L305) |
| 3. 小程序：发布含 `cart` 后首页与四页底栏一致；点购物车进入 `/pages/cart/index` 无「未配置跳转目标」toast；购物车页高亮正确；我的页购物车按钮真跳转 | **通过** | U10–U16 通过：首页 `mp-tab-item` 4 项（text/type/icon）与 `/api/nav` 完全一致，四页 `shared-tabbar` 4 项与首页逐项一致（category/list/cart/mine 均 `[首页,分类,购物车,我的]`）；高亮仅 1 项且分别为 `category`（分类、商品列表带匹配 category_id）、`cart`（购物车页）、`mine`（我的页）；四页 375 画布实测 `.mtab` `height=62px`、`padding-top=7px`、文字 `9.5px`、图标 `21px×21px`、无横向溢出、贴底（`U13-*`）；从首页、分类、列表、我的页点击底栏 cart 均进入 `/pages/cart/index` 且 `#mp-toast` 不含「未配置跳转目标」「未开放」（`U14-*`、`U15`）；**我的页购物车按钮**：UI 上我的页底栏 cart 项点击真跳转（U14-mine），代码 [mine/index.ts](miniprogram/src/pages/mine/index.ts#L188-L194) `onTabCart` 已由占位 toast 改为 `wx.reLaunch({ url: '/pages/cart/index' })`，单测 `tabBar.test.ts`「我的页 onTabCart 从占位 toast 改为 reLaunch 真跳转」在 173/173 单测中通过、WXML 由共享 `onTabTap` 渲染；发布 cart 导航下真实加购 1 件后底栏购物车角标为 `1`（U16）。证据 `logs/71-probe-ui-nav.log`、`data/probe-ui-nav.json`，截图 `qa05nav-mp-{category,list,cart,mine}.png` |
| 4. 回退：无发布配置或接口失败时四页回退默认四项「首页/分类/购物车/我的」，不白屏 | **通过** | 四页均实测三种情况：① 拦截 `/api/nav` 返回服务端无发布配置 `fallback=true` 载荷（items 为 首页/分类/社区/我的）→ 四页 texts 均为 `[首页,分类,购物车,我的]`，高亮分别为 `category` / `[]`（列表页 category 目标为 null）/ `cart` / `mine`，`.page-root` 正常渲染不白屏（U17-*）；② `/api/nav` 返回 500 JSON → 同样回退四项且高亮正确（U18-*）；③ `/api/nav` 网络 abort → 同样回退四项且高亮正确（U19-*）；浏览器 `pageerror=0`（U22）。服务端真实无发布配置（初始 `nav_config` 草稿）`/api/nav` 返回 `fallback=true` 默认 4 项（B01/B02，默认项不含 cart 见 O-13-01）。证据 `logs/71-probe-ui-nav.log`、截图 `qa05nav-mp-fallback-category.png`。代码：[tabBar.ts](miniprogram/src/utils/tabBar.ts#L16-L21)、[tabBar.ts](miniprogram/src/utils/tabBar.ts#L58-L84) |
| 5. 兼容性证据：`e2e/README.md` 写明升级顺序，且顺序在代码上成立 | **通过（附窗口风险 O-13-02）** | [e2e/README.md](e2e/README.md#L215-L233) §10 已写明「1. 先部署支持 cart 的后端与新版 admin-web → 2. 后台把购物车设为底部导航项并发布、确认 `/api/nav` fallback=false 且含 `link.type="cart"` → 3. 最后发布新版小程序（不加 app.json 原生 tabBar，统一 wx.reLaunch）」，并给出回滚说明。代码/实测核对：① 旧后端（`9ba1026`）`normalize_nav_items` 白名单不含 `cart`，`normalize_link` 对不在名单类型返回 400 `LINK_INVALID`（`git show 9ba1026:crates/domain/src/decoration.rs`；`481e083` 新增单测亦断言旧名单 cart→`LINK_INVALID`，`cargo test -p shop-api --test decoration_tests` 46/46 通过），因此步骤 1 必须先于步骤 2；② 若先发新版小程序而保留旧式已发布 4 项（不含 cart）：实测发布 `[首页,分类,社区,我的]` 后新版小程序四页均按旧发布项渲染且 **无购物车入口**（U20/U21，截图 `qa05nav-mp-oldnav-nocart.png`），因此步骤 2 必须先于步骤 3；③ 新版 `app.json` 无原生 `tabBar` 字段，四页 `handleSharedTabBarTap` 对非 toast 统一 `wx.reLaunch`（单测 `tabBar.test.ts` 亦断言 WXML 共用 `navItems` 与无 `tabBar`）；④ 实测步骤 2→3 窗口旧版小程序（`9ba1026` 源码快照 375 预览）首页按新导航显示购物车 tab 但点击只弹「未配置跳转目标」toast、不跳转（L01/L02），旧分类页硬编码购物车可跳转（L03），旧我的页仍为「购物车属 03 模块，本期未开放」toast（L04，旧基线行为）——顺序整体成立但存在短暂兼容窗口，见 O-13-02 |
| 6. 回归：typecheck / lint / test / test:e2e 全绿且 `fontViolations=0`；底栏尺寸 62px/7px/9.5px 与改动前一致 | **通过** | `npm run typecheck` EXIT=0；`npm run lint` EXIT=0；`npm test` **26 文件 173/173 通过**（EXIT=0）；全量 `npm run test:e2e` **227/227 通过、failed=0、fontViolations=[]、E2E_EXIT=0**（含 `nav-cart-verify` 4 项及 `11` 适配断言，日志 `logs/42-e2e.log`、`data/e2e-results.json`）；独立 UI 探针后台 2 个页面 + 小程序四页视觉白名单/emoji 检查 0 违规（U23）；底栏尺寸：`git show 92e11cb -- miniprogram/src/app.wxss` 仅新增 1 行注释，`.mtab` 定义未改（[app.wxss](miniprogram/src/app.wxss#L40-L43) `height:62px / padding-top:7px / font-size:9.5px / .mtab-icon 21px`），四页实测 `62px/7px/9.5px/21px`（U13-*），首页沿用改动前既有 `.dec-mp-tabbar`（58px/11px，见 O-13-04）；附：`cargo test -p shop-api --test decoration_tests` 46/46、`cargo test -p shop-domain --lib` 48/48 通过 |

### 2. 缺陷与观察项（均非阻断）

- **无阻断/高/中危缺陷。**
- **O-13-01（低，默认回退口径/文案不一致）**：服务端无发布配置时 `/api/nav` `fallback=true` 使用的 `default_nav_items()`（[service.rs](crates/infra/src/decoration/service.rs#L2772-L2800)）仍是旧四项「首页/分类/社区/我的」（不含购物车）；前端四页因 `fallback=true` 忽略服务端 items 使用本地 `FALLBACK_ITEMS`「首页/分类/购物车/我的」（[tabBar.ts](miniprogram/src/utils/tabBar.ts#L16-L21)、L59），而首页 `buildNavViewItems`（[decoration.ts](miniprogram/src/utils/decoration.ts#L218-L228)）只判断 `raw.length<2`，会直接展示服务端 fallback 的「首页/分类/社区/我的」。实测 `notes.homeFallbackTexts=[{首页,page},{分类,category},{社区,community},{我的,mine}]`，导致无发布配置时首页底栏与四页底栏项不同；同时 [e2e/README.md](e2e/README.md#L227) 写「服务端无发布配置回退项也含购物车」、[DecorationNavView.vue](admin-web/src/views/DecorationNavView.vue#L322) 未发布提示「小程序当前展示默认导航（首页 / 分类 / 社区 / 我的，fallback=true）」与服务端实际默认项/四页实际展示不一致。核对点 4（四页回退四项含购物车、不白屏）通过；建议统一服务端默认项与首页兜底，并修正 README/后台提示文案。
- **O-13-02（中低，上线/回滚切换窗口的旧版兼容）**：严格按 README 顺序时，步骤 2「后台发布含 cart 导航」到步骤 3「新版小程序发布」之间，线上旧版（`9ba1026`）首页会按新导航渲染出「购物车」tab（图标取发布项），但旧版 `resolveLinkAction` 无 cart 分支，点击走默认分支弹「未配置跳转目标」且不跳转（实测 L01/L02，截图 `qa05nav-legacy-home-cart-toast.png`）；旧我的页购物车按钮也仍为「本期未开放」占位 toast（L04，旧基线行为，非本轮引入）；旧分类页硬编码底栏购物车仍可跳转（L03）。回滚按 README「先回退小程序版本，再按需恢复旧后台导航」时，先退小程序到旧版而导航仍含 cart 也存在同一窗口。建议步骤 2 与步骤 3 紧邻执行、低峰切换并备用旧导航快照；顺序本身成立、新版上线后覆盖，不阻断。
- **O-13-03（低，README 措辞 vs 首页跳转方式）**：README 第 3 步「所有底栏跳转统一 `wx.reLaunch`」仅对四页共享底栏成立（[tabBar.ts](miniprogram/src/utils/tabBar.ts#L87-L95) 对非 toast 一律 `wx.reLaunch`）；首页底栏仍走既有 `executeLinkAction(resolveLinkAction(...))`（[index.ts](miniprogram/src/pages/index/index.ts#L183-L186)、[decoration.ts](miniprogram/src/utils/decoration.ts#L257-L299)），其中 `cart/page/mine` 为 `reLaunch`，`category/community/product` 为 `navigateTo`。本轮实测从首页点击购物车确为 `reLaunch` 进入 `/pages/cart/index` 且无 toast（U14-home、U15），满足核对点 3；建议后续统一首页跳转或修正 README 措辞。
- **O-13-04（说明，首页与四页底栏视觉类不同，改动前既有）**：四页统一使用 `.mtab`（[app.wxss](miniprogram/src/app.wxss#L40-L43)，62px / padding-top 7px / 9.5px / 图标 21px）；首页未在 `92e11cb` 修改，仍使用既有 `.dec-mp-tabbar`（[app.wxss](miniprogram/src/app.wxss#L539-L542)，58px / 11px / 图标 21px）。「首页与四页底栏一致」在条目（文案、类型、图标、顺序）层面成立（U10/U11），「底栏尺寸 62/7/9.5 与改动前一致」在四页成立（`app.wxss` CSS 值未变 + U13 实测）；非本轮回归。

### 3. 未覆盖场景（不记为通过）

- **微信开发者工具与真机未验证**：小程序全部结论来自 375 预览壳（Vite + wx shim）与真实后端/独立库；未在微信开发者工具打开、未真机联调，未验证真机安全区/系统字体缩放下的底栏贴底与 375 外机型表现。旧版兼容窗口（O-13-02）使用 `9ba1026` 源码快照在 375 预览壳实测，同样未在微信开发者工具/真机验证。
- **真实微信能力与外部服务**：微信登录/手机号解密、真实微信支付与回调、真实退款、真实云 OSS、真实 Redis 未测（均为本地 mock/替身；Redis 未启动，单实例内存限流，多实例未测）。
- **浏览器兼容与性能**：仅 Chrome headless 1440×960 / 900×1050 预览壳；未做多浏览器矩阵、并发/性能压测与长稳，未评估 `cart` 导航项数上限/并发发布竞争。
- **回归范围**：未运行 Rust workspace 全量 `cargo test`（本轮仅运行后端相关的 `decoration_tests` 46 项与 `shop-domain --lib` 48 项）；未重跑除 typecheck/lint/test/test:e2e 外的 CI 安全门禁；未核对真实线上历史导航数据（按 README 声明为 4 项不含购物车，本轮以旧式 4 项夹具模拟并实测）。

### 4. 证据路径与复现命令

- **证据根目录**：`/home/trae/05-nav-cart-20261228/`（`src/` 独立克隆 `main=6036365` 且 `git status` 干净；`old-src/` 为 `git archive 9ba1026` 取出的改动前源码快照，仅用于旧版兼容窗口验证；`target/` 独立构建；PG 数据 `/tmp/qa05nav-pgdata` 端口 55521）。
- **日志**：`logs/00-npm-ci.log`、`01-cargo-build.log`、`09-setup-dbs.log`、`14-services-status.log`、`15-seed-demo.log`、`16-seed-assets.log`、`42-e2e.log`（227/227，`E2E_EXIT=0`）、`50-typecheck.log`、`51-lint.log`、`52-npm-test.log`（173/173）、`60-cargo-test-decoration.log`（46/46）、`61-cargo-test-domain.log`（48/48）、`70-probe-backend-nav.log`（18/18）、`71-probe-ui-nav.log`（53/53）、`72-probe-post-e2e-legacy.log`（6/6）、`18-old-vite-mp.log`。
- **数据**：`data/e2e-results.json`（`passed=227, failed=0, fontViolations=[]`）、`data/probe-backend-nav.json`（18/18）、`data/probe-ui-nav.json`（53/53，含 `notes.homeFallbackTexts`、四页尺寸/高亮/布局实测）、`data/probe-post-e2e-legacy.json`（6/6，含旧版首页点击 toast 证据）、`data/17-seed-assets.json`。
- **截图**：`artifacts/screenshots/qa05nav-admin-cart-selected.png`、`qa05nav-admin-publish-modal.png`、`qa05nav-admin-published-preview.png`、`qa05nav-mp-{category,list,cart,mine}.png`、`qa05nav-mp-fallback-category.png`、`qa05nav-mp-oldnav-nocart.png`、`qa05nav-legacy-home-cart-toast.png`。
- **脚本**：`scripts/probe_backend_nav.mjs`、`scripts/probe_ui_nav.mjs`、`scripts/probe_post_e2e_legacy.mjs`、`scripts/{env,init_pg,setup_dbs,start_services,run_e2e,restart_api}.sh`、`scripts/oss_stub.mjs`、`scripts/seed_admin.py`、`scripts/seed_assets.mjs`。

```bash
# 1) 独立克隆 main 6036365 + 独立构建 + 独立 PG(55521)/库/服务/种子/全量 e2e(227)
bash /home/trae/05-nav-cart-20261228/scripts/init_pg.sh
bash /home/trae/05-nav-cart-20261228/scripts/run_e2e.sh
# 2) 后端三处白名单黑盒探针（18 项；需先起服务+种子，结束自动恢复 nav_config）
PROBE_DATABASE_URL="postgres://postgres@127.0.0.1:55521/havenav_e2e" node /home/trae/05-nav-cart-20261228/scripts/probe_backend_nav.mjs
# 3) 后台/小程序 UI 独立探针（53 项；重跑前重启 shop-api 清缓存）
bash /home/trae/05-nav-cart-20261228/scripts/restart_api.sh
CHROME_BIN=/opt/google/chrome/chrome node /home/trae/05-nav-cart-20261228/scripts/probe_ui_nav.mjs
# 4) e2e 后后台已生效预览 + 旧版(9ba1026)窗口实测（6 项；需另起 old-src 预览 5175）
CHROME_BIN=/opt/google/chrome/chrome node /home/trae/05-nav-cart-20261228/scripts/probe_post_e2e_legacy.mjs
# 5) 回归命令
cd /home/trae/05-nav-cart-20261228/src && npm run typecheck && npm run lint && npm test
```

## 14 PC 后台改版独立验收（2026-12-28，main `ff8441d`，独立克隆/独立 PG17/独立黑盒探针）

- **结论：通过（9 项核对点全部通过，无阻断/高/中危缺陷；4 项低危观察/说明，均不阻断）。** 后端安全边界 20/20 通过：`/admin/brand` 任意已登录可读且仅 `configured/name/logo_url`、未登录 401、`/admin/shop` 读写权限未放宽；`/admin/users` 16 类头像夹具全部符合（3 类自有 http/https 保留，13 类临时/默认/非法链接清空且 `avatar_is_default=true`），响应无全量手机号与 `phone_cipher/phone_hash/openid/unionid`；`/admin/auth/self-reset` 非超管 403、当前密码错/弱密码/复用历史密码 400、重复手机号 409、改密吊销其他会话保留当前会话、仅改手机号不吊销会话、审计仅字段名/错误码；最后超管删除/降级/停用 409 `SUPER_ADMIN_PROTECTED`（含 `is_super=0` 但角色为 `super_admin`）。UI 独立探针 15/15 通过：46 个页签页无大标题/说明段残留、41 个有动作页面按钮均在面包屑行顶栏内、4 个状态页无顶栏动作、角色页「新建角色」仍在卡片头（见 O-14-02）；「?」口径完整可读；只读与仅导出账号页签按权限过滤且单页签保留 44px 页签行；营销 9 签/装修 7 签溢出交互可用；超管登录默认落概览、无概览权限直达深链回退首个可访问菜单不白屏；品牌保存同步侧栏与标题、未配置与接口失败各自兜底无写死商城名；三类头像与灰底占位、超管自助重置入口与非超管 403 均符合。回归全绿：`npm run typecheck` EXIT=0、`lint` EXIT=0、`npm test` 29 文件 186/186、`npm run test:e2e` **248/248**（`failed=0`、`fontViolations=[]`）、`cargo test --workspace` **583/583**（0 失败/0 跳过）、46 页 1440 下 `scrollWidth ≤ 1440` 且内容区无内部横向溢出。
- **基线与改动范围**：独立克隆 `/home/trae/05-admin-redesign-20261228/src`，`HEAD=ff8441da63f47497e973dabb55b0c1c4be44372e`（与 `origin/main` 一致）；本轮提交 `5e0fcdd`（后端品牌/头像/自助重置/最后超管）、`f13bf11`/`8b90299`（前端导航/页签/品牌头像改版）、`1c970c1`（自助重置前端入口），合并于 `3225e8e`/`ff8441d`；`git diff --stat 195d0d5..ff8441d` 共 102 文件 +3552/-1113（`crates/`、`admin-web/src/`、`e2e/`、`admin-web/index.html`、`TECH.md`），**无迁移文件变更**；本轮未改业务代码，独立克隆 `git status` 干净（仅 `QUALITY.md` 追加本节）。
- **独立环境（不复用 03/04 结论/服务/库）**：独立 `npm ci`（EXIT=0）与 `cargo build --workspace --bins --tests`（`CARGO_TARGET_DIR=/home/trae/05-admin-redesign-20261228/target`，4m02s，EXIT=0）；独立 PostgreSQL 17 实例（端口 55531，数据目录 `/tmp/qa05adm-pgdata`，迁移/应用角色 `qaadm_migrator`/`qaadm_app` 分离，独立库 `qaadm_e2e`/`qaadm_test`，全部迁移前向执行并种子超管）；服务 `shop-api`(8080) + `admin-web`(5173) + 小程序预览(5174) + 本地 OSS 替身(19040)，`APP_ENV=development`、微信登录/支付/退款/分销 mock、营销 internal，Redis 未启动（单实例内存限流）；Rust 集成测试使用独立 `qaadm_test` 库（迁移角色仅为 `platform_tests` 创建临时库授予 `CREATEDB`；首次未授权仅环境失败，日志保留于 `43-cargo-test-attempt1-perm.log`，授权后全量 583 通过）。

### 14.1 逐项核对结果

| 核对点 | 结果 | 独立证据（实测关键输出） |
| --- | --- | --- |
| 1. `GET /admin/brand`：任意已登录可读且只返回 `configured/name/logo_url`；未登录 401；不放宽 `/admin/shop` 读写 | **通过** | 独立黑盒探针 `scripts/probe_backend_admin.mjs` B1-01..04（日志 `70-probe-backend-admin.log`、数据 `probe-backend-admin.json`）：未登录 `brand=401`、`shop=401`；空权限与仅 `user:read` 账号 `GET /admin/brand` 均 200 且键集严格为 `configured,logo_url,name`；未配置（清空 `shop_profile` 后）返回 200 `{"configured":false,"name":null,"logo_url":null}` 且不自动写入 `shop_profile`（count=0）；超管保存后任意已登录账号读取 `configured=true,name=验收品牌店…,logo_url=https://cdn.example.com/probe/brand-logo.png`；同一账号 `GET/PATCH/PUT /admin/shop` 均 403，超管读 200，写权限未放宽 |
| 2. `GET /admin/users`：头像仅自有 http/https；`wxfile://`、`/tmp/`、`qlogo.cn`、`weixin.qq.com` 等临时链接为空且 `avatar_is_default=true`；无全量手机号/`phone_cipher`/`phone_hash`/`openid`/`unionid` | **通过** | 探针 B2-01/B2-02：16 类头像夹具全部符合——`http://cdn.example.com/...`、`https://cdn.example.com/...`、512 字节 https 共 3 类保留且 `avatar_is_default=false`；`wxfile://`、`http://tmp/`、`https://tmp/`、`/tmp/`、`thirdwx.qlogo.cn`、`wx.qlogo.cn`、`weixin.qq.com`、`/assets/default-avatar.png`、空串、`javascript:`、`ftp://`、含空白、协议相对共 13 类均 `avatar_url=""` 且 `avatar_is_default=true`；响应原始文本与 JSON 递归键扫描无全量测试手机号、无 `PROBE_CIPHER_SECRET_*` 密文、无 `openid`/`unionid` 夹具标记、无 `phone_cipher/phone_hash/openid/unionid` 键；列表项键集仅含脱敏手机号与 `wechat_bound` 等允许字段 |
| 3. `POST /admin/auth/self-reset`：仅超管可用非超管 403；当前密码错 400、手机号重复 409、弱密码与复用旧密码被拒；改密其他会话立即失效当前仍可用；只改手机号不吊销；审计只字段名/错误码无手机号（含脱敏）与密码 | **通过** | 探针 B3-01..10：非超管 403 `FORBIDDEN`；错误当前密码 400 `INVALID_OLD_PASSWORD`（`field=current_password`）；缺新字段/非法手机号 400 `VALIDATION_ERROR`；5 类弱密码均 400 `WEAK_PASSWORD`；重复手机号（启用与停用账号）409 `PHONE_EXISTS`；仅改手机号 200 `changed_fields=["phone"]`、`other_sessions_revoked=0`，当前+另 2 个会话均 200，新号登录 200 旧号 401；改密 200 `changed_fields=["password"]`、`other_sessions_revoked=18`（含探针外其他会话），实测 4 个其他令牌立即 401，当前会话 200，旧密码登录 401 新密码 200；当前密码与最近 2 个历史密码复用均 400 `PASSWORD_REUSED`；组合改 200 `changed_fields=["phone","password"]` 当前会话可用；新增 12 条 `auth.self_reset` 审计（成功 5/失败 7）成功 `after_json` 仅为 `{"changed_fields":[...]}` 三种、`before_json/object_label/error_code` 为空，失败仅错误码 `FORBIDDEN/INVALID_OLD_PASSWORD/PHONE_EXISTS/PASSWORD_REUSED`，逐行及全量审计文本扫描无旧/新手机号、无 `3位****4位` 形态脱敏号、无任何测试密码；落库 `phone_hash`=新号 SHA-256、`phone_masked` 更新、`must_change_password=0`、`password_history` 长度 3 |
| 4. 最后超管删除/降级/停用 409 `SUPER_ADMIN_PROTECTED`；`is_super=0` 但角色 `super_admin` 也受保护 | **通过** | 探针 B4-01..03：种子超管 `DELETE`/`PATCH role`/`POST disable` 全部 409 `SUPER_ADMIN_PROTECTED`，库内 `is_super=1/status=1/role_id=1` 未变、当前会话仍 200；直接 SQL 构造 `is_super=0` 且 `role_id=super_admin(1)` 账号（登录 200 `role_code=super_admin`），删除/降级/停用同样全部 409 `SUPER_ADMIN_PROTECTED` 且库内 `is_super=0/status=1/role=1` 未变；另验 `PATCH` 分配 `super_admin` 角色给其他账号 409 `SUPER_ADMIN_PROTECTED`；探针结束已删除夹具并恢复种子超管凭据（`B3-10` 可重新登录） |
| 5. 46 个页签页无大标题与说明段；面包屑行含刷新/新建/保存按钮；说明内容在「?」里可读 | **通过（附 O-14-02）** | 独立 UI 探针 `scripts/probe_ui_admin.mjs` U2-01..04（日志 `71-probe-ui-admin.log`、数据 `probe-ui-admin.json` `tabPages` 46 行）：46 页逐页实测 `.page-head/.page-title/.page-desc/.page-subtitle/h1` 残留=0、旧子导航=0、顶栏高 64px、激活页签=1；41 个有动作页面全部存在预期动作按钮且按钮中心与面包屑同一行、位于顶栏范围内；4 个状态页（库存/营销/分销/装修 `states`）与角色页无顶栏动作（角色页「新建角色」仍在卡片头，见 O-14-02）；每页「?」默认收起，鼠标移出后点击展开可见且浮层在 1440×960 视口内、每页 1–2 条口径文本可读、口径首句未常驻页面内容区；用户单页签行 `.tabs-rail` 高 44px；46 页可见字号全部命中 `34/28/22/17/15/13/12/11/9.5/9` 白名单 |
| 6. 页签按权限过滤（只读、仅导出各一组），单页签仍保留页签行；营销 9 签、装修 7 签溢出交互可用 | **通过** | 探针 U6-01/U6-02/U7-01/U7-02：只读账号（各模块 read + `platform:read`，无写/上传/导出）一级菜单 9 项无概览；商品页签 3 项无「上传队列」；数据分析 6 项无「导出中心」；营销 9 签且新增等级按钮不渲染；用户单页签行高 44px；仅导出账号（仅 `analytics:export`）数据分析仅剩「导出中心」单页签、行高 44px、导出创建按钮可用；两类账号直达 `#/admin/overview` 均回退到首个可访问菜单「商品列表」（`#list`）、无概览页、非 403、内容非空；营销 9 签收窄至 520px、装修 7 签收窄至 400px 后均出现箭头与「更多」，左箭头初始禁用、右箭头步进 `scrollLeft` 变化、更多菜单完整 9/7 项并定位激活项滚入可视区、Esc 与点外部关闭、恢复 1440 后溢出控件消失；1440 常态均不溢出 |
| 7. 概览：超管登录默认落概览；无权限账号直达深链回退首个可访问菜单不白屏 | **通过（内容未验证）** | 探针 U1-01：超管 UI 登录后 `hash=#/admin/overview`、`overview-page` 渲染、页签仅 `["概览"]`、`.tabs-rail` 高 44px、内容区非空白；U6-01/U6-02 验证无 `overview:read` 的只读/仅导出账号直达概览深链均跳转到「商品列表」且不白屏、不进 403。**概览业务内容（指标/数据范围口径/快捷入口业务正确性）未在本节验证，见 14.3** |
| 8. 品牌：保存店铺信息后侧栏与标题同步；未配置与接口失败各自兜底，无写死商城名 | **通过** | 探针 U1-02/U3-01/U3-02：初始品牌与标题与 `/admin/brand` 一致（实测 `HOPE 严选` / `概览 · HOPE 严选 · 管理后台`）；店铺信息页修改名称未保存时侧栏不变，保存成功后侧栏品牌与标题同步为 `店铺信息 · UI品牌店… · 管理后台`，公开 `/api/shop` 立即返回新名称；拦截 `/admin/brand` 依次返回自定义品牌、`{"configured":false,"name":null,"logo_url":null}`、503：未配置与失败均回落到侧栏「管理后台」+ 灰底店铺 SVG 占位（无 `img`）+ 标题 `概览 · 管理后台`，页面与标题均无硬编码「HOPE 商城」；恢复路由后刷新回到真实品牌 |
| 9. 用户列表三类头像（已同步、未同步、坏链）与灰底占位；超管重置入口仅超管可见，非超管直达被 403 | **通过** | 探针 U4-01/U5-01：SQL 植入 3 类夹具后，UI 实测已同步头像 36×36 `object-fit=cover`、原图加载成功、`alt=""` 无首字；未同步（后端返回空+default）与坏链（自有 http 加载失败触发 onerror）均切换 `data-avatar-state=default`、无 `img`、1 个 SVG 人像占位、文字为空、灰底 `rgb(240, 240, 243)`；超管子账号页顶栏可见「自助重置」按钮；非超管（`audit_readonly`）入口数 0、页签无「自助重置」；非超管直达 `#/admin/settings/self-reset` 填写提交触发真实 `POST` 403 `FORBIDDEN`，页面显示含「403」「超级管理员」中文错误且不明文回显密码（页面路由未拦截详见 O-14-03） |
| 10. 回归：`npm run typecheck`/`lint`/`test`/`test:e2e` 全绿且 `fontViolations=0`；`cargo test --workspace`；1440 逐页无横向溢出 | **通过** | `50-typecheck.log` EXIT=0；`51-lint.log` EXIT=0；`52-npm-test.log` 29 文件 **186/186** 通过；`42-e2e.log` **ALL E2E PASSED: 248 checks**、`E2E_EXIT=0`、`e2e-results.json` `failed=0`、`fontViolations=[]`（6 条控制台错误为负向用例预期的 403/404/409，`pageerror=0`）；`43-cargo-test.log` `CARGO_TEST_EXIT=0`，27 个测试二进制合计 **583 passed / 0 failed / 0 skipped**；独立 UI 探针 46 页逐页 `documentElement.scrollWidth=1440`、`body.scrollWidth=1440`、`contentScrollWidth ≤ contentClientWidth`、`innerWidth=1440`，无页面级或内容区横向溢出 |

### 14.2 缺陷与观察项（均非阻断）

- **无阻断/高/中危缺陷。**
- **O-14-01（低，超管身份口径一致性）**：直接写库构造 `is_super=0` 且角色为 `super_admin` 的账号可正常登录（200，`role_code=super_admin`、`is_super=false`），最后超管保护（删除/降级/停用）按 `is_super=1 或角色 super_admin` 均 409 生效；但 `POST /admin/auth/self-reset` 首行仅判断 `principal.is_super`（即 `is_super==1`），该账号返回 403 `FORBIDDEN`，与 `TECH.md` §24.3「仅 `super_admin`（`is_super=1` 或角色 `code=super_admin`）」字面不一致（见 [service.rs](crates/infra/src/settings/service.rs#L904)）。该状态无法经 API 产生（分配超管角色已被 409 拦截，仅直接改库可构造），实际效果是更严格拒绝、无提权/泄露；建议统一判定或文档注明，不阻断本轮。
- **O-14-02（低，顶栏动作覆盖口径）**：46 个页签页中 41 个有顶栏动作且全部与面包屑同行对齐；4 个状态说明页（`/admin/inventory/states`、`/admin/marketing/states`、`/admin/distribution/states`、`/admin/decoration/states`）无刷新/新建/保存类动作（内容为口径与跳转入口），`/admin/settings/role` 的「新建角色」仍在角色列表卡片头而非顶栏（改动前既有位置，见 [SettingsRoleView.vue](admin-web/src/views/SettingsRoleView.vue#L328-L342)）；按“所有刷新/新建/保存按钮均入顶栏”的严格字面口径，需产品确认角色页该按钮是否也应迁入顶栏，不阻断。
- **O-14-03（低，非超管直达自助重置页的前端表现）**：非超管设置页无自助重置入口，直接访问 `#/admin/settings/self-reset` 时前端表单仍会渲染，填写后提交由服务端返回 403 `FORBIDDEN` 并提示明确中文错误、无越权与密码回显；安全边界完全由服务端强制（与既有 `self-reset-verify.mjs` 口径一致），前端未做路由级隐藏/拦截，仅 UX 层面可进一步收敛。
- **O-14-04（低，头像“自有”域名口径说明）**：`synced_avatar_url`（[user.rs](crates/domain/src/user.rs#L274-L292)）按 `TECH.md` §24.2 仅校验 http/https、长度 ≤512 并排除默认占位/`wxfile://`/`/tmp/`/`qlogo.cn`/`weixin.qq.com` 与含空白字符，**不校验主机是否属于已配置 `OSS_PUBLIC_BASE_URL`/自有域名**；本次按 TECH 口径与任务明确列举的临时链接清单判定通过（`https://cdn.example.com/...` 等自有测试 http/https 保留）。若负责人“只出现自有地址”要求限制为已配置 OSS/CDN 主机白名单，则当前实现未做主机校验，需另行确认（无越权读取，仅列表展示）。

### 14.3 未覆盖场景（不记为通过）

- **概览内容未验证**：仅验证超管默认落概览、单页签行、页面非空白，以及无权限账号直达深链回退首个可访问菜单；概览卡片内的经营指标、数据范围口径、快捷入口业务正确性按需求另立，**未验收**。
- **微信开发者工具与真机未验证**：本轮未改小程序源码，但全量 e2e 的小程序断言来自 375 预览壳（Vite + wx shim）与 mock 微信适配器，**未在微信开发者工具或真机验证**，真机安全区/字体缩放/系统 WebView 表现未测。
- **生产 OSS 未验证**：头像/图片上传与展示仅使用本地 OSS 替身（19040）与 `http://hope-assets.127.0.0.1.nip.io`，**真实阿里云 OSS Bucket、生产 CDN/自有域名与直传签名未验证**；O-14-04 的主机白名单口径亦未实现/未验证。
- **真实外部服务与部署环境未验证**：微信登录/支付/退款、真实微信头像域名返回、真实 Redis 多实例共享限流（独立环境未启 Redis，仅进程内限流）、网关/HTTPS/生产配置（含 `CONFIG_ENCRYPTION_KEY` 轮换与生产 OSS）均未测；后端全量测试依赖 mock/internal 适配器。
- **浏览器与性能**：仅 Chrome headless 1440×960；未做多浏览器矩阵、浏览器缩放/高 DPI、长列表大数据量渲染性能与并发压测（本轮无交易热路径改动）。
- **非常规数据状态**：`is_super=0` + `super_admin` 角色仅通过直接 SQL 构造验证；未对历史库真实脏数据或迁移回滚做验证（本轮无迁移）。

### 14.4 证据路径与复现命令

- **证据根目录**：`/home/trae/05-admin-redesign-20261228/`（`src/` 独立克隆 `main=ff8441d`，验证后 `git status` 干净；`target/` 独立构建；PG 数据目录 `/tmp/qa05adm-pgdata`，端口 55531；服务日志与 OSS 替身对象在 `logs/`、`oss-objects/`）。
- **日志**：`logs/00-clone.log`、`01-npm-ci.log`（EXIT=0）、`02-cargo-build.log`（EXIT=0）、`03-initdb.log`/`04-pg.log`、`05-roles.log`~`08-seed-admin-qaadm_e2e.log`、`10-oss-stub.log`~`16-seed-assets.log`、`42-e2e.log`（248/248，`E2E_EXIT=0`）、`43-cargo-test.log`（583/583，`CARGO_TEST_EXIT=0`）、`43-cargo-test-attempt1-perm.log`（仅迁移测试角色缺 CREATEDB 的环境失败记录）、`50-typecheck.log`、`51-lint.log`、`52-npm-test.log`（186/186）、`70-probe-backend-admin.log`（20/20）、`71-probe-ui-admin.log`（15/15）。
- **数据**：`data/e2e-results.json`（`passed=248, failed=0, fontViolations=[]`）、`data/probe-backend-admin.json`（20/20，含品牌、16 类头像、12 条新 `auth.self_reset` 审计摘要、`roleSuperSelfReset`）、`data/probe-ui-admin.json`（15/15，含 46 页 `tabPages`、字号/溢出违规均为 0）。
- **截图**：`artifacts/screenshots/qa05adm-overview.png`、`qa05adm-brand-synced.png`、`qa05adm-brand-fallback.png`、`qa05adm-user-avatars.png`、`qa05adm-self-reset-non-super-403.png`、`qa05adm-readonly-tabs.png`、`qa05adm-export-only-single-tab.png`、`qa05adm-overflow-marketing9.png`、`qa05adm-overflow-decoration7.png`。
- **脚本**：`scripts/env.sh`、`init_pg.sh`、`setup_dbs.sh`、`seed_admin.py`、`start_services.sh`、`run_e2e.sh`、`probe_backend_admin.mjs`、`probe_ui_admin.mjs`、`oss_stub.mjs`、`seed_assets.mjs`。

```bash
# 1) 独立环境：PG17(55531) + 迁移/应用角色分离 + qaadm_e2e/qaadm_test + 种子超管 + 构建 + 启动服务 + 种子 + 全量 e2e(248)
source /home/trae/05-admin-redesign-20261228/scripts/env.sh
bash /home/trae/05-admin-redesign-20261228/scripts/init_pg.sh
bash /home/trae/05-admin-redesign-20261228/scripts/setup_dbs.sh
bash /home/trae/05-admin-redesign-20261228/scripts/start_services.sh
bash /home/trae/05-admin-redesign-20261228/scripts/run_e2e.sh
# 2) 独立 UI 探针（15 项，含 46 页逐页检查/权限过滤/溢出/品牌兜底/头像/自助重置入口）
CHROME_BIN=/opt/google/chrome/chrome API_BASE_URL=http://127.0.0.1:8080 ADMIN_URL=http://127.0.0.1:5173 \
  node /home/trae/05-admin-redesign-20261228/scripts/probe_ui_admin.mjs
# 3) 独立后端安全边界探针（20 项；会临时改超管凭据并在 finally 恢复种子值）
PHONE_KEY=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
PROBE_DATABASE_URL="postgres://postgres@127.0.0.1:55531/qaadm_e2e" \
  node /home/trae/05-admin-redesign-20261228/scripts/probe_backend_admin.mjs
# 4) 静态与单元回归
cd /home/trae/05-admin-redesign-20261228/src && npm run typecheck && npm run lint && npm test
# 5) Rust 全量（独立测试库；迁移测试角色需 CREATEDB 以创建 platform_tests 临时库）
/home/trae/pg17/usr/lib/postgresql/17/bin/psql "postgres://postgres@127.0.0.1:55531/postgres" -c "ALTER ROLE qaadm_migrator CREATEDB;"
TEST_DATABASE_URL="postgres://qaadm_migrator:qaadm_migrator_pw@127.0.0.1:55531/qaadm_test" \
  CARGO_TARGET_DIR=/home/trae/05-admin-redesign-20261228/target cargo test --workspace
```

## 15 2026-12-28 四批改动独立复核（此前仅自测，本次补做独立复核；基线 main `4ad7a65`，独立克隆/独立 PG17/独立构建/自写探针；复核期间远端 main 前进至 `92aef97`，底栏补验见四.1）

- **结论：以任务基线 `4ad7a65` 复核，支付、标签、批量上下架、客服四批通过；底栏六主页面固定批次在基线时未合入 main（提交 `836c5ba` 仅在 `origin/feat/mtab-fixed-six`，基线实测 0/13），构成该项交付阻断；复核期间远端 main 前进至 `92aef97`（合入同内容重基后的底栏提交 `44c8c23`），用同一独立探针补验 **16/16 通过**（六页 fixed/高亮/角标/fallback/fail 与客服全部通过，未复现中间分支 category 页 5.75px 重叠），故最新 main `92aef97` 上四批均通过。无其他阻断/高/中危缺陷；低危观察项 6 条。** 独立探针结果：支付 **27/27**（另附加 3 项：转义 PEM 保存、库内坏平台公钥回调 503、补单 CLI 参数校验）、标签 HTTP **13/13** + 注入网关/每日重算 Rust 探针 **5/5**、批量上下架 **6/6**、客服 **3/3**（5 个入口按钮）；底栏在基线 `4ad7a65` 上 **0/13**（六页已发布 + 六页 fallback + /api/nav 失败）、在未合入分支 `836c5ba` 上 **15/16**（category 页最后一项重叠约 5.75px）、在最新 main `92aef97` 上 **16/16**。回归：`cargo test --workspace --locked` **630 passed / 0 failed / 0 ignored**（32 个测试套件，独立 PG17 测试库，0 跳过）；`npm run typecheck` EXIT=0、`lint` EXIT=0、`npm test` 31 文件 **197/197**；未修改全量 e2e 在已知过期的权限树断言处失败（`passed=31, failed=1`，详见下方「已知测试断言」）；仅在测试副本把 42 改为 45 后全量 e2e 结果见回归段。
- **基线与改动范围**：独立克隆 `/home/trae/05-regress-20261228/src`，`HEAD=4ad7a6518d2911f0a6d60937ffdbe25c3877d567`（与 `origin/main` 一致）；本轮未改业务代码，仅 `QUALITY.md` 追加本节，独立克隆 `git status` 干净（构建产物与证据在忽略目录/工作区外）。今日合入批次：支付 `ecf8b06`（合并 `93de572`，13 文件 +3129/-40，无迁移）、标签 `79ee7aa`（合并 `81e49e8`，20 文件 +7228/-8，含迁移 `20261228120000_create_user_tag_module`）、批量上下架 `8aefe59`（合并 `44cd4d6`，8 文件 +1332/-1，无迁移）、客服 `ff6b26e`（合并 `a5ed7dd`，14 文件 +406/-10）。**底栏提交 `836c5ba`（"feat: unify fixed bottom tab bar across six main miniprogram pages"）不在基线 4ad7a65**：`git merge-base --is-ancestor 836c5ba 4ad7a65` 返回 1，仅 `origin/feat/mtab-fixed-six` 可达（基于 `93de572`）。复核期间远端 main 前进：`4ad7a65 → e6aa874`（合入 `8e58361` 积分兑换 SKU 绑定，**不在本轮任务范围，未验收**）`→ 92aef97`（合入 `44c8c23` 底栏提交，内容与 `836c5ba` 同源重基），对 `92aef97` 已用同一探针补验底栏 16/16。
- **独立环境（不复用 03/04 结论/服务/库）**：独立 `npm ci`（EXIT=0）与 `cargo build --workspace --bins --tests --locked`（5m11s，EXIT=0，构建于独立克隆 `src/target`）；独立 PostgreSQL 17.12 实例（端口 55541，数据目录 `/tmp/qa05reg-pgdata`，迁移/应用角色 `qa05reg_migrator`/`qa05reg_app` 分离，独立库 `qa05reg_e2e`/`qa05reg_test`，全部迁移前向执行并种子超管）；服务：`shop-api` 28080（mock 支付，全量 e2e/标签/批量/UI 探针）、`shop-api` 28082（`WECHAT_PAY_ADAPTER=real`，指向自写协议级微信查单模拟网关 28190，仅支付探针）、`admin-web` 25173、小程序预览 25174、本地 OSS 替身 19041；独立生成 RSA/EC 密钥与自签证书（`keys/`，非复用开发测试密钥）；Redis 未启动（单实例内存限流）。
- **已知测试断言待修（非产品缺陷，单列）**：`e2e/verify.mjs:752/759/767` 与 `e2e/platform09-verify.mjs:206/213/224` 仍断言权限树 42 项（10 菜单 + 32 业务码）；迁移 `20261228120000` 新增 `tag:read`/`tag:manage`/`tag:assign` 后实际为 **45 项（10 菜单 + 35 业务码）**，`PERMISSION_CATALOG` 计数 45、`permission` 表实测 10+35。未修改全量 e2e 在 `verify.mjs:759` 断言失败：`passed=31, failed=1`，错误 `权限树应为 10 菜单结构码 + 32 业务码 = 42 项，实测 10+35`，后续用例未执行。在 main 独立 worktree `wt-e2e`（仅把两处 32/42 改为 35/45，其余代码/测试零改动）重跑结果：**262/262 通过（failed=0、fontViolations=[]、E2E_PATCHED_EXIT=0）**（见回归段）。

### 15.1 逐项核对结果

| 核对点 | 结果 | 独立证据（实测关键输出） |
| --- | --- | --- |
| 一.1 平台公钥 SPKI/PKCS#1/证书三种格式均可解析并验签；损坏/截断/EC 被拒且不落库、不回显 PEM | **通过** | `probe_payment.mjs`（`70-probe-payment.log`、`data/probe-payment.json` 27/27）：三种格式分别 `PUT /admin/settings/platform` 保存 200 → `GET` 元数据 `pem_type=public_key/public_key/certificate`、`masked=""`、响应无 `BEGIN/MII` → `self-check` 对应项 `pass` → 用独立平台私钥签名的真实协议回调（AES-256-GCM 加密 resource）返回 200 `result=success`、订单 `paid`、`payment` 行=1；8 类非法输入（证书有效期改非法月份、DER 外层标签改非法、截断证书、EC 证书、EC 公钥、假 PKCS#1、尾部多余数据、非 PEM、显式空串）全部 400 `PLATFORM_FIELD_INVALID`（`rule=PLATFORM_KEY_PARSE`，空串 `EMPTY_VALUE`），`platform_config.cipher_text/version/updated_at` 前后完全一致，响应无 `-----BEGIN`、密钥体片段或输入回显；`\n` 转义 SPKI 保存 200；补单 CLI `--help` 退出 0、`--amount` 参数被拒 `INVALID_ARGUMENT` 退出 1 |
| 一.2 回调业务错误与内部错误应答（不再 500）；重复回调幂等 | **通过** | 业务错误保持 4xx：篡改签名/缺签名头/超 5 分钟时间戳均 401 `PAYMENT_SIGNATURE_INVALID`、金额不一致 400 `PAYMENT_AMOUNT_MISMATCH`（订单保持 `pending_pay`、`pay_amount` 不变、写 `amount_mismatch` 异常）、订单不存在 404 `ORDER_NOT_FOUND`、不支持事件 400 `UNSUPPORTED_NOTIFY_EVENT`、非 JSON 400 `PAYMENT_NOTIFY_INVALID`、同交易号用于他单 409 `PAYMENT_TRANSACTION_CONFLICT`（他单未改）；内部错误：临时 `REVOKE UPDATE ON orders` 制造 DB 内部错误 → **503** `INTERNAL_ERROR`、`retryable=true`、响应不含 SQL/PEM/ciphertext、订单未改；恢复权限后重推 → 200 `success`，再推 → 200 `idempotent_success`，`payment` 行=1、`payment_success` 日志=1、库存 `on_hand` 仅扣一次；库内直接写入合法加密的坏平台公钥后回调 → **503 `WECHAT_PLATFORM_KEY_INVALID`**（非 500，`retryable=true`，无 PEM 回显）；重复回调 3 次：200 `success` → 200 `idempotent_success` → 200 `idempotent_success`，`on_hand` 497→496 仅一次；回调日志仅含 `code/status/reason/serial/has_signature/body_len/retryable`，全量日志扫描无 PEM/签名值/APIv3 密钥/ciphertext |
| 一.3 `POST /mp/orders/{id}/query-payment`：本人可查、非本人 403、未支付不改单、金额不一致 400 不改单、验签失败不改单、限流 429 | **通过** | 真实协议适配 + 自写查单模拟网关（校验商户 GET 请求签名，用独立平台私钥签名响应）：本人查单 `SUCCESS` → 200 `PAYMENT_QUERY_SUCCESS/result=success/paid=true/order_status=paid`，`payment`=1、`on_hand` 494→493；重复查单 → 200 `idempotent_success`，库存/记账不重复；按 `order_no` 查单同样 200 改单；非本人 403 `FORBIDDEN`、未登录 401、不存在 404 `ORDER_NOT_FOUND` 且上游调用 0 次、订单未改；`NOTPAY` → 200 `WECHAT_PAY_NOT_PAID/not_paid/paid=false`，订单 `pending_pay`、无异常误报；金额不一致 → 400 `PAYMENT_AMOUNT_MISMATCH`，订单与 `pay_amount` 不变、写 `amount_mismatch` 异常；响应验签失败 → 401 `PAYMENT_SIGNATURE_INVALID`、无 payment 行、订单不变；订单号/商户号不符 → 400 `PAYMENT_QUERY_MISMATCH` 不改单；超时（网关延迟 4s，超时 1.5s）→ 504 `PAYMENT_QUERY_TIMEOUT` 不改单；同一订单连续查 10 次 200，第 11 次 **429 `PAYMENT_QUERY_RATE_LIMITED` + `Retry-After: 60`**，上游调用恰为 10 次、订单不变 |
| 一.4 `reconcile_payment` 对已支付订单改单且可重复执行 | **通过** | 库内保存证书格式（线上事故形态），本地协议模拟网关返回 `SUCCESS`：`reconcile_payment --order-no <order_no>` 退出 0、stdout 单行 JSON `code=PAYMENT_QUERY_SUCCESS/result=success/paid=true`，订单 `paid`、`payment`=1、`on_hand` 492→491、输出无 PEM/私钥/APIv3 密钥；重复执行退出 0、`result=idempotent_success`、库存与 payment 不再变化；金额不一致退出 1 `PAYMENT_AMOUNT_MISMATCH` 且订单/金额不变、微信侧未支付退出 2 `WECHAT_PAY_NOT_PAID` 不改单、订单不存在退出 1 `ORDER_NOT_FOUND` |
| 二.1 三个权限码逐接口精确校验（`tag:manage` 不隐含 read/assign）；403 写审计 | **通过** | `probe_tags.mjs`（`71-probe-tags.log`、`data/probe-tags.json` 13/13）：角色仅 `tag:read` / 仅 `tag:manage` / 仅 `tag:assign` / 无权限逐接口矩阵 26 项：`tag:read` 可读列表/详情/成员；`tag:manage` 可创建/改/删/合并预览/合并确认/重算，但读接口 403 `tag.read`、打标/移除/批量 403 `tag.assign`/`tag.revoke`；`tag:assign` 可单人打标/移除/批量/成员页移除，但读/管理接口 403 `tag.read`/`tag.create`/`tag.delete`；无权限与未登录分别 403/401。每个 403 均新增 1 条 `operation_log`（`module=tag`、`result=0`、`error_code=FORBIDDEN`），`action` 与 `object_id` 逐项匹配（如 `tag.read`/`tag.create`/`tag.update`/`tag.disable`/`tag.delete`/`tag.recalculate`/`tag.merge`/`tag.assign`/`tag.revoke`），越权调用后业务数据未变（成员行=0） |
| 二.2 100 上限、单用户 20、同名冲突、软删释放名额；并发不超限 | **通过** | 同名：trim 后跨层 409 `TAG_NAME_DUPLICATE`、大小写不敏感 409、软删后同名重建成功（新 id）、失败审计落库；100 上限：SQL 预置 97 个未删除标签后 **8 路并发创建 → 3 成功 + 5 个 409 `TAG_LIMIT_EXCEEDED`**，未删除总数恰 100，再建第 101 个 409 `details={limit:100,current_count:100}` 且计数不变，软删 1 个后新建成功且总数回到 100；单用户 20：批量打 20 个成功，第 21 个 409 `USER_TAG_LIMIT_EXCEEDED`（`details.limit=20/current_count=20`）不落成员，含超限用户的批量请求整批 409 回滚（另一用户成员=0），移除 1 个后可打第 21 个、软删其已有标签释放名额后可再打 1 个；并发：用户已有 10 个标签，**12 路并发打标 → 10 成功 + 2 个 409**，有效成员恰 20，涉及标签 `member_count` 缓存与真实 `COUNT(*)` 全部一致零漂移 |
| 二.3 同层合并不可撤销、跨层拒绝；券引用网关拦截删除与合并（注入网关验证） | **通过** | HTTP：预览返回 `source/target/overlap/expected_new/target_after` 与真实成员集合一致且不改数据；`confirm=false` 不改数据；跨层 400 `TAG_MERGE_LAYER_MISMATCH`、自合并 400 `TAG_MERGE_SELF`、停用源/目标 400 `TAG_DISABLED`；`confirm=true` 后源 `status=merged/merged_into=目标/member_count=0`、源成员清空、目标新增 `merge_in` 日志（数量=预计新增）、源 `remove` 日志、`tag.merge` 审计 1 条；已合并源再改/启停/删除/再合并均 409 `TAG_MERGED`，作为目标再合并 400 `TAG_DISABLED`；目标重算不删除 `source=merge` 成员；手工层合并后成员仍可手工移除。注入网关（独立 Rust 探针 `rust-probe/`，`73-probe-tag-rust.log`、`data/probe-tag-rust.json` 5/5）：`referencing_templates` 返回 2 个模板时删除与合并预览/执行均 409 `TAG_IN_USE`，`details.references` 含模板 id/名称、`reference_count=2`，标签未删/未合并并各写 1 条 `result=0 error_code=TAG_IN_USE` 失败审计；网关报错时透传错误且不误删；解除引用（空引用）后删除放行 |
| 二.4 规则保存即时重算与每日全量幂等，失败整事务回滚不留半套 | **通过** | 规则校验 8 类 400（`register_channel`/跨层字段 `TAG_RULE_FIELD_UNSUPPORTED`、非法运算符/负值/条件数 6/重复字段 `TAG_RULE_INVALID`、手工层带规则 `TAG_RULE_NOT_ALLOWED`、自动层缺规则 `TAG_RULE_REQUIRED`）均不落库；创建自动标签即时重算成员集合与 SQL 期望集合逐项一致并写 `add` 日志，PATCH 规则 `rule_version 1→2` 即时取消不再命中用户并写 `remove` 日志；连续两次手动重算成员/日志/计数均不变（幂等）；故障注入（对目标标签 `user_tag_member_log` INSERT 触发器抛错）：重算返回 `last_run_status=failed`、`last_run_error` 非空，成员=0、成员日志=0、`member_count=0`、`user_tag_rule_run` 恰 3 条 `failed` 且无 `success`（整事务回滚不留半套），撤除触发器后重算恢复 `success`、成员与日志补齐；Rust 探针直接调用 `run_daily_recalc()` 两次：成员 12→12、日志 12→12、`member_count=12`、`failed=0`，停用标签成员 0 且无运行记录；新增高额已支付用户后连续两次每日重算：仅新增 1 次成员与 1 条 `add` 日志、`member_count` 同步 +1 且一致 |
| 二.5 迁移兼容性（标签新迁移） | **通过** | 独立临时库按序执行全部 up 迁移：`permission=45`、`user_tag*` 表 4 张；执行 `20261228120000_create_user_tag_module.down.sql` 退出 0 → `permission=42`、`tag:*` 权限=0、`user_tag*` 表=0、`role_id=5` 的标签授权=0；重新执行 up 退出 0 → `permission=45`、表 4 张、`role_id=5` 的 `tag:read` 授权=1（`logs/76-migration-check.log`）；其余三批无迁移文件变更 |
| 二.6 审计不含标签名正文、原因正文与手机号 | **通过** | 以特征标签名、描述、原因、完整/脱敏手机号为标记执行创建/修改/打标/移除/重算/删除/403：新增 `module=tag` 审计 7 条，全字段（`before_json/after_json/object_label/error_code/request_id/user_agent/actor_name/actor_role`）扫描不含标签名、描述、原因正文、完整或脱敏手机号；`object_label` 恒 NULL；`before_json/after_json` 键全部命中白名单；打标审计仅含 `reason_recorded=true`（原因正文仅按设计保存在只追加的 `user_tag_member_log.reason`，见观察项）；用户列表/详情/标签成员接口仅返回脱敏手机号且无完整手机号，列表/详情含 `tags`，`tag_ids` 多选 any/all 与分页总数一致，停用/软删标签筛选返回 0，C 端 `/mp/me` 无 `tags` |
| 三.1 批量上下架：100 上限、部分成功、失败原因、单条审计 | **通过** | `probe_batch.mjs`（`72-probe-batch.log`、`data/probe-batch.json` 6/6）：101 个 ID 整批 400 `BATCH_LIMIT` `details={limit:100,count:101}`、空数组 400 `VALIDATION_ERROR(field=product_ids)`、批量定时/取消超限同样 400，请求级 400 均不改状态不写审计；100 个 ID 返回 200 逐条 `PRODUCT_NOT_FOUND` 且仅 1 条审计；上架 `[p1,p2,已上架,已删除,不存在,p1重复]` 去重后 5 项、成功 2、失败 `PRODUCT_ALREADY_ON_SALE`/`PRODUCT_NOT_FOUND`/`PRODUCT_NOT_FOUND`，成功项 `on_sale`、失败项不变；下架失败 `PRODUCT_NOT_ON_SALE`/`PRODUCT_NOT_FOUND`、上架校验失败 `PUBLISH_VALIDATION_FAILED`（含「主图」原因）逐条返回；每个批量请求恰 1 条 `operation_log`（`module=product/object_type=spu_batch/object_id=0`，`action` 与 `after_json` 的 `product_count/success_count/failure_count/scheduled_at` 匹配），无逐商品 `product.publish/off_sale/schedule.*` 日志 |
| 三.2 重复调度覆盖、到点前改时间与取消、到点并发幂等 | **通过** | 非法 `action` 400 `VALIDATION_ERROR(field=action)`、时间 < 5 分钟 400 `SCHEDULE_TIME_TOO_SOON` 且无审计；批量定时部分成功（上架中商品 `SCHEDULE_ACTION_NOT_ALLOWED`、不存在 `PRODUCT_NOT_FOUND`）；重复提交相同动作/时间覆盖同一行（`version` 递增、无多条任务、单条审计）；改时间后 `scheduled_at` 为 T2（T1 被覆盖不再存在）；`DELETE /admin/products/batch/schedule` 清空 P2 挂起任务且状态不变、重复取消幂等成功、不存在逐条失败、各 1 条审计；到点执行：用 SQL 将 4 个待上架 + 2 个待下架商品的 `scheduled_at` 置为过去后**同时启动两个独立 `shop-api` 实例**（启动首个调度 tick 并发执行）：4 个变 `on_sale`、2 个变 `off_sale`，每商品恰执行 1 次（`product.schedule_execute.on_sale`=4、`off_sale`=2，无重复无遗漏），挂起字段清空；已取消的 P2 保持 `on_sale` 且执行日志 0；权限：`product:write` 不能批量定时、`product:schedule` 不能批量上下架、无权限 403 且不改状态不写审计，合法角色调用 200 |
| 四.1 六个主页面底栏固定不随滚动消失、高亮与角标正确、未发布导航回落默认、内容不被遮挡 | **基线 4ad7a65 不通过（阻断该项，批次未合入）；最新 main 92aef97 补验通过（16/16）** | 基线 `4ad7a65`：`probe_ui.mjs`（`74-probe-ui.log`、`data/probe-ui-main.json` 3/16）发布四项导航并制造角标=2 后六页实测——**六页底栏均非 `position: fixed`**（home/shop/category/list/mine 为 `static`，cart 为 `relative`），无 `env(safe-area-inset-bottom)` 与等高底部留白；home/shop 仍为旧 `dec-mp-tabbar`（58px/11px）**且不显示购物车角标**（category/list/cart/mine 为共享 `.mtab` 且角标=2 正确）；高亮 home=`page`、category/list=`category`、cart=`cart`、mine=`mine`、shop=[]；375 预览壳内滚动到底底栏仍可见且容器底部=底栏顶部（未观察到遮挡）；**未发布/fallback 与 `/api/nav` 失败时 home/shop 回落「首页/分类/社区/我的」（无购物车）**、其余四页回落「首页/分类/购物车/我的」，六页不一致。根因：统一六页固定底栏提交 `836c5ba` 不在基线 main。中间分支补充：同一探针指向 `origin/feat/mtab-fixed-six`（`75-probe-ui-branch-mtab.log`、`data/probe-ui-branch-mtab.json`）**15/16**：六页统一 `shared-tabbar`、`position: fixed`、贴底、角标=2、高亮与 fallback/fail 默认四项一致，仅 category 页滚动到底最后一项底部 `994.125px` 与底栏顶部 `988.375px` 重叠约 **5.75px**（O-15-01）。最新 main `92aef97`（含 `44c8c23`）补验：同一探针（`77-probe-ui-main-92aef97.log`、`data/probe-ui-main-92aef97.json`）**16/16 通过**——六页均 `shared-tabbar` + `position: fixed` + 贴底 + `rootPaddingBottom=62px` + 滚动到底可见 + 角标=2 + 高亮正确（home `page`、category/list `category`、cart `cart`、mine `mine`、shop `[]`）+ 内容无遮挡；fallback 与 `/api/nav` 失败六页统一回落「首页/分类/购物车/我的」且高亮正确；未复现 category 页 5.75px 重叠 |
| 四.2 四个客服入口读同一电话源、空值与接口失败提示不同 | **通过** | 五个入口按钮（商品详情 `detail-contact-service`、店铺页 `shop-contact-btn`/`shop-call-btn`、我的禁用态 `mine-contact-service`、登录禁用态 `login-contact-service`）：后台电话 `400-820-1188` 时 5 处均以原值调起拨号；后台改为 `0571-8800-1234` 后详情/店铺页即时拨新号（同一 `/api/shop` 电话源）；电话为空时 5 处一致提示「客服电话未配置，请到后台「装修 → 店铺信息」补充」且不拨号；接口 503 时 5 处一致提示「客服电话读取失败，请到后台「装修 → 店铺信息」补充」且不拨号，空值与失败文案不同；后台「装修 → 店铺信息」客服电话说明含「展示在小程序商品详情与店铺页，点击直接拨号」 |
| 回归：`cargo test`、`typecheck`/`lint`/`test`、全量 e2e（含 42→45 已知断言） | **通过（e2e 需修断言）** | `44-cargo-test.log`：`CARGO_TEST_EXIT=0`，32 个测试套件 **630 passed / 0 failed / 0 ignored**（独立 `qa05reg_test` 库，无跳过）；`50-typecheck.log` EXIT=0、`51-lint.log` EXIT=0、`52-npm-test.log` 31 文件 **197/197**；未修改全量 e2e（`42-e2e.log`、`data/e2e-results.json`）：**passed=31, failed=1**，失败于 `e2e/verify.mjs:759` 的已知 42 项权限树断言（实测 10+35=45），其余已执行用例 31/31 通过；在 main 独立 worktree `wt-e2e`（4ad7a65，仅改 `verify.mjs` 与 `platform09-verify.mjs` 两处 42→45 断言，其余代码/测试零改动；重置独立库并重新迁移+seed-demo+seed-assets 后）全量 e2e 重跑（`43-e2e-patched.log`、`data/e2e-results-patched.json`）：**262/262 通过（failed=0、fontViolations=[]、E2E_PATCHED_EXIT=0）** |

### 15.2 缺陷与观察项

- **D-15-01（高/阻断该项交付，复核期间已解决：底栏批次合并时序）**：任务基线 `4ad7a65` 时统一六主页面固定底栏提交 `836c5ba` 未合入 main（`git merge-base --is-ancestor 836c5ba 4ad7a65` 退出 1），基线实测六页固定/首页店铺角标/默认回落不成立（0/13）。复核期间远端合入 `44c8c23`（合并 `92aef97`）后，同一独立探针补验 **16/16 通过**（`77-probe-ui-main-92aef97.log`），故该项在最新 main `92aef97` 已通过；若以基线 `4ad7a65` 作为交付版本则不通过。`92aef97` 同时合入的 `8e58361`（积分兑换 SKU 绑定）不在本轮任务范围，未验收。
- **O-15-01（低，历史中间分支 category 页底部 5.75px 重叠，最终合入版本已无）**：中间分支 `836c5ba`（`feat/mtab-fixed-six`）在 375 预览壳中 category 页滚动到底，最后一项底部 `994.125px` 高于固定底栏顶部 `988.375px`（重叠约 5.75px）；最新 main `92aef97` 的 `44c8c23` 补验 16/16 未复现该重叠。
- **O-15-02（低，平台证书未做签名链校验）**：平台公钥/证书解析只提取 SPKI 与有效期等元数据，不验证 X.509 证书自身签名；证书非密钥字段比特翻转但 DER 结构完整时仍可保存。回调/查单验签使用提取出的公钥，不影响验签正确性；属既有设计口径，建议在文档注明「只做结构/有效期/RSA≥2048 校验」。
- **O-15-03（低，查单限流为进程内单实例）**：`PaymentQueryRateLimiter` 基于进程内 `HashMap` + `Instant`，多实例部署不共享配额；实测单实例按订单桶 10 次/窗口 429 生效，改单仍由数据库行锁与唯一约束兜底。生产多实例下用户级 20 次/窗口不跨实例生效，建议如需要由网关/Redis 统一限流。
- **O-15-04（低，标签券引用默认 Noop 网关）**：生产默认 `NoopCouponTagReferenceGateway` 返回空引用，真实券模板目前不会触发 `TAG_IN_USE`；本轮按 TECH §27.1/27.9 范围以注入网关验证拦截逻辑（删除/合并/预览均 409 并列引用模板），后续券侧 `target=tag` 落地时需注入真实网关。
- **O-15-05（低，标签成员日志保存原因正文）**：`operation_log` 已严格脱敏（无标签名/描述/原因/手机号）；但 `user_tag_member_log.reason` 按设计保存打标/移除原因正文（只追加、触发器拒绝改删），属于成员轨迹而非操作日志；如负责人要求原因正文也不落库需另行确认。
- **O-15-06（低，定时到点执行日志口径）**：批量请求本身严格「每请求 1 条审计、无逐商品日志」；到点执行沿用既有 `execute_due_schedules`，按商品写 `product.schedule_execute.<action>` 日志（每商品恰 1 条），与单商品定时一致，非批量请求审计，特此说明。

### 15.3 未覆盖场景（不记为通过）

- **真实微信支付商户平台与生产部署未验证**：支付全链路使用独立生成的 RSA/EC 密钥 + 本地协议级模拟网关/回调（校验商户请求签名、平台私钥响应签名、AES-256-GCM 密文），**未接真实微信商户平台、真实平台证书轮换/序列号选择、网络超时与生产配置**；回调处理 panic 捕获（`tokio::spawn` JoinError→503）与连接池耗尽仅代码审查，未构造进程级 panic 黑盒验证。
- **查单用户级限流桶与多实例共享未验证**：仅实测单实例订单级 10 次/窗口 429；用户级 20 次/窗口未单独打满，Redis/多实例共享限流未测（独立环境未启 Redis）。
- **标签券侧真实发券与事件钩子未验证**：真实 `coupon_template` 引用拦截未测（按范围以注入网关验证）；`target=tag` 发券、订单/退款事件自动重算钩子按 TECH 范围未实现/未测；每日 03:00 墙钟触发未等待到点，直接调用 `run_daily_recalc()` 验证幂等（迁移 up/down/re-up 可逆性已单独验证，见二.5）。
- **批量上下架前端与真实调度时钟未验证**：仅后端接口/调度并发验证，未做后台页面联调；到点执行通过 SQL 将 `scheduled_at` 置为过去触发（接口强制 >5 分钟），未等待真实分钟级时钟；未在真实多机多实例部署下压测。
- **底栏与客服仅在 375 浏览器预览壳验证**：未在微信开发者工具/真机验证（`position: fixed` 安全区、真实 `wx.makePhoneCall`、真实微信滚动容器）；禁用态登录/我的页通过路由拦截模拟；未验证后台装修预览页底栏与 `92aef97` 新增的 `e2e/tabbar-fixed-verify.mjs`（底栏由独立探针补验）；`92aef97` 一并合入的 `8e58361`（积分兑换 SKU 绑定）不在本轮范围，未复核；`cargo test 630`、`e2e 262/262`、`npm test 197/197` 回归数字对应任务基线 `4ad7a65`，未在 `92aef97` 复跑。
- **全量 e2e 的 42→45 断言**：未修改测试在已知断言处中止（31 项后）；其余用例结果来自 main 独立 worktree `wt-e2e`（仅改两处 42→45 断言，未改仓库内测试与业务代码）在干净重置库上的重跑（262/262）。
- **生产安全项**：生产 `APP_ENV=production` 严格配置校验、HTTPS/网关、真实 OSS、多管理员并发与压测未在本轮范围复测。

### 15.4 证据路径与复现命令

- **证据根目录**：`/home/trae/05-regress-20261228/`（`src/` 独立克隆 `main=4ad7a65`，验证后 `git status` 干净；未合入分支 `feat/mtab-fixed-six` 曾用临时 worktree `wt-mtab/` 做补充复核（已移除，日志 `30/31/75` 保留）；`target/` 构建产物；PG 数据目录 `/tmp/qa05reg-pgdata`，端口 55541；独立密钥 `keys/`；自写探针 `scripts/probe_*.mjs`、`rust-probe/`、模拟网关 `scripts/wechat_stub.mjs`）。
- **日志**：`logs/00-clone.log`、`01-npm-ci.log`（EXIT=0）、`02-cargo-build.log`（EXIT=0）、`03-initdb.log`~`08-seed-admin-qa05reg_e2e.log`、`10-oss-stub.log`~`13-vite-mp.log`、`15-seed-demo.log`/`16-seed-assets.log`、`20-wechat-stub.log`/`21-shop-api-real.log`、`42-e2e.log`（未修改全量 e2e：31 通过后失败于 42 断言）、`43-e2e-patched.log`（main worktree 仅改两处 42→45：262/262）、`44-cargo-test.log`（630/630）、`50-typecheck.log`/`51-lint.log`/`52-npm-test.log`（197/197）、`70-probe-payment.log`（27/27）、`70b-probe-payment-extra.log`、`71-probe-tags.log`（13/13）、`72-probe-batch.log`（6/6）、`73-probe-tag-rust.log`（5/5）、`74-probe-ui.log`（基线 4ad7a65：3/16）、`75-probe-ui-branch-mtab.log`（中间分支 836c5ba：15/16）、`77-probe-ui-main-92aef97.log`（最新 main 92aef97：16/16）、`30/31/33/34-wt*/vite*.log`、`76-migration-check.log`。
- **数据**：`data/probe-payment.json`、`data/probe-tags.json`、`data/probe-tag-rust.json`、`data/probe-batch.json`、`data/probe-ui-main.json`（基线 4ad7a65）、`data/probe-ui-branch-mtab.json`（中间分支 836c5ba）、`data/probe-ui-main-92aef97.json`（最新 main 92aef97）、`data/e2e-results.json`（未修改全量 e2e）、`data/e2e-results-patched.json`（测试副本 262/262）。
- **脚本**：`scripts/env.sh`、`init_pg.sh`、`setup_dbs.sh`、`seed_admin.py`、`start_services.sh`、`start_pay_services.sh`、`run_e2e.sh`、`run_e2e_patched2.sh`、`gen_keys.py`、`wechat_stub.mjs`、`probe_payment.mjs`、`probe_tags.mjs`、`probe_batch.mjs`、`probe_ui.mjs`、`rust-probe/`（注入券引用网关 + 每日重算）。

```bash
# 1) 独立环境：PG17(55541) + 角色/库/迁移/超管 + 构建 + 启动 mock 服务与支付探针服务(28082+28190)
source /home/trae/05-regress-20261228/scripts/env.sh
bash /home/trae/05-regress-20261228/scripts/init_pg.sh
bash /home/trae/05-regress-20261228/scripts/setup_dbs.sh
bash /home/trae/05-regress-20261228/scripts/start_services.sh
bash /home/trae/05-regress-20261228/scripts/start_pay_services.sh
# 2) 自写探针
API_MOCK=http://127.0.0.1:28082 API_REAL=http://127.0.0.1:28082 node /home/trae/05-regress-20261228/scripts/probe_payment.mjs
node /home/trae/05-regress-20261228/scripts/probe_tags.mjs
node /home/trae/05-regress-20261228/scripts/probe_batch.mjs
node /home/trae/05-regress-20261228/scripts/probe_ui.mjs
DATABASE_URL="postgres://qa05reg_app:qa05reg_app_pw@127.0.0.1:55541/qa05reg_e2e" /home/trae/05-regress-20261228/src/target/debug/qa05-tag-probe
# 3) 回归（独立测试库；未修改 e2e 与仅测试副本 42→45）
TEST_DATABASE_URL="postgres://qa05reg_migrator:qa05reg_migrator_pw@127.0.0.1:55541/qa05reg_test" cargo test --workspace --locked
bash /home/trae/05-regress-20261228/scripts/run_e2e.sh          # 未修改全量 e2e
bash /home/trae/05-regress-20261228/scripts/run_e2e_patched2.sh # main worktree 仅改两处 42→45 断言
cd /home/trae/05-regress-20261228/src && npm run typecheck && npm run lint && npm test
```

## 16 积分兑换商品绑定 SKU 独立复核（2026-12-28，后端提交 `8e58361`，已并入 main `92aef97`；独立克隆/独立 PG17/独立构建/自写探针）

- **结论：通过。** 7 个核对点全部通过，未发现阻断/高/中危代码缺陷；低危观察 3 条（O-16-01~03），发布回退与迁移锁操作风险 2 条（R-16-01~02，需按 TECH §28.5 执行）。独立探针 **178/178 通过**：创建校验 **33/33**、同 SKU 唯一 **13/13**、轻量查询与权限 **32/32**、兑换事务与并发 **29/29**、幂等 **18/18**、存量 legacy **22/22**、迁移 up/down/re-up **20/20**、补充（绑定券回滚/关键字转义）**8/8**、日志脱敏 **3/3**。独立回归 `cargo test --workspace --locked` **639 passed / 0 failed / 0 ignored**（33 个测试结果段含 3 个 0 用例 doc-test，独立测试库 `qa05exch_test`，`skip integration test` 出现 0 次；其中 `exchange_sku_tests` 9/9、`marketing_tests` 16/16）。未改业务代码，仅本文件追加本节。
- **基线与范围**：独立克隆 `/home/trae/05-exchange-20261228/repo` 检出 `92aef97`（分支 `verify/92aef97`）；`git merge-base --is-ancestor 8e58361 92aef97` 退出 0（经合并 `e6aa874`）。`8e58361` 改动 10 文件（`crates/domain/src/marketing.rs`、`crates/infra/src/marketing/{exchange,model}.rs`、`crates/api/src/marketing/admin.rs`、`crates/api/src/routes.rs`、迁移 `20261228180000_exchange_goods_sku_binding.{up,down}.sql`、`crates/api/tests/{exchange_sku_tests,marketing_tests}.rs`、`TECH.md`），未改 `admin-web/`、`miniprogram/`。`92aef97` 相对 `8e58361` 另含底栏前端 `44c8c23` 与 `crates/infra/src/tag/mod.rs` +4 行（与本批无关）；本批后端/迁移代码与 `8e58361` 一致。
- **独立环境（不复用 03 结论/服务/库）**：独立 PG17.12 实例（端口 55561，数据目录 `/tmp/qa05exch-pgdata`，迁移/应用角色 `qa05exch_mig`/`qa05exch_app` 分离，独立库 `qa05exch`/`qa05exch_test`）；独立构建 `/home/trae/05-exchange-20261228/target`（Rust 1.101.0，`cargo build --locked --bin shop-api --bin migrate`）；独立 `shop-api` 监听 `127.0.0.1:28161`（`APP_ENV=development`，mock 微信登录/支付）；后台角色独立创建：`qa_ex_read` 仅 `marketing:read`（实测 `/admin/auth/me` 权限集仅 `["marketing:read"]`）、`qa_ex_config`（`marketing:read,marketing:config`）、`qa_ex_noperm`（无权限），C 端用户经真实 `/mp/auth/login` mock 登录创建；自写探针 `probes/probe_exchange.py`（Python 标准库 HTTP + psql 直查，不复用实现自带测试断言）。

### 16.1 逐项核对结果

| 核对点 | 结果 | 独立证据（实测关键输出） |
| --- | --- | --- |
| 1. 新建兑换商品必传 `sku_id`；`product_id` 可省略推导、传了必须一致；`name` 默认拼接；`points>0`；伪造 `legacy` 被拒 | **通过** | 缺 `sku_id` / 仅传 `legacy:true` / `sku_id:null` / `sku_id=0` / `sku_id=-9` / 券类未绑定 6 类均 400 `VALIDATION_ERROR` `field=sku_id`；`points=0/-10` 400 `field=points`、`stock=-1` 400 `field=stock`，失败请求后 `exchange_goods` 行数不变；仅传 `sku_id` 创建 200，`product_id` 由 SKU 推导、`legacy=false`、`type` 默认 `goods`、`stock`/`sku_available_stock` 展示 `8-3=5`、默认名恰为「商品名 规格名」（空规格只取商品名、空白 `name` 回落默认、超长截断 60 字）；显式匹配 `product_id`+自定义名 200；`product_id` 与 SKU 不一致 409 `SKU_PRODUCT_MISMATCH`；不存在/软删 SKU 及其商品软删 404 `SKU_NOT_FOUND`；草稿/下架商品 409 `PRODUCT_NOT_ON_SALE`；可售 0 的 SKU 409 `EXCHANGE_STOCK_INSUFFICIENT` 且 `details={sku_id,available_stock:0}`；带合法 `sku_id` 伪造 `legacy:true` 被忽略按绑定项创建；仅 `marketing:read` 调创建/编辑 403 |
| 2. 同一 SKU 不能建第二个有效兑换项（并发 5 路仅 1 成功），部分唯一索引生效 | **通过** | **5 路并发新建同 SKU**：恰 1 个 200、4 个 409 `EXCHANGE_SKU_DUPLICATE`，库内该 SKU `enabled` 行=1、总行=1；`pg_indexes` 确认 `uk_exchange_goods_active_sku` 为 `UNIQUE (sku_id) WHERE sku_id IS NOT NULL AND status='enabled'`；数据库直插：首个 `enabled` 成功、第二个 `enabled` 报 `uk_exchange_goods_active_sku` 唯一冲突、`disabled` 重复可插、把 `disabled` 改 `enabled` 再次冲突；API 建 `disabled` 重复项 200，改 `enabled` 409，原启用项停用后另一项启用 200，同项带同 `sku_id` 改名/改积分不误判自冲突 |
| 3. 两个轻量查询：只返回已上架且有可售库存的商品；SKU 列表只返回可售 > 0 且未删；`marketing:read` 够用，缺 `product:read` 不报 403 | **通过** | 只读角色权限集实测仅 `["marketing:read"]`（`permission` 表中无 `product:read` 权限码），两个接口均 200；商品检索仅返回 `on_sale` 未删且至少 1 个未删 SKU `on_hand-locked>0` 的商品，排除零库存/仅删 SKU/草稿/下架/已删商品/库存全锁定；关键词按名称、SPU、未删 SKU 编码、中文匹配，已删 SKU 编码不命中，`%`、`_`、`\`、`' OR 1=1 --` 均按字面匹配返回 0；分页 `page_size=2` 时 `total=3/has_more=true`，第 2 页 1 条 `has_more=false`，`page_size=1000` 夹到 100；SKU 列表只含可售 >0 且未删 SKU（实测仅返回可售 5 与 2 两条，升序，`available_stock` 精确，字段齐全），草稿/下架/已删商品/零库存/不存在商品均 200 空列表，`product_id=0` 400 `field=product_id`；无 `marketing:read` 两接口 403 且 `operation_log` 新增 `result=0` 记录，无令牌 401，后台令牌访问 C 端兑换 401 |
| 4. 兑换下单：扣积分与扣库存同事务，写 `inventory_ledger`（`doc_type='exchange'`）与兑换单快照；并发抢最后一件恰 1 单；库存不足 409 回滚积分；停用/下架/删除 SKU 返回不可用 | **通过** | 绑定项兑换 200：积分 100→70、库存 `(on_hand,locked)` `(3,1)→(2,1)`；`point_ledger` 1 行 `-30/balance_after=70/biz_type=exchange/biz_id=exchange_no/idempotency_key=exchange:<no>`；`inventory_ledger` 1 行 `biz_type=out,change_qty=-1,on_hand_before=3,on_hand_after=2,locked_before=1,locked_after=1,doc_type=exchange,doc_no=exchange_no,idempotency_key=exchange:<no>:<sku>,operator_id=NULL,operator_name=points_exchange`；`exchange_order` 快照 `product_id/sku_id/goods_name/goods_type=goods/points=30/status=completed`，单号 `EX+YYYYMMDD+6位`，`exchange_goods.stock=999` 未被扣减；积分不足 409 `POINTS_INSUFFICIENT` 后余额/库存/订单/流水均不变；可售 0 时 409 `EXCHANGE_STOCK_INSUFFICIENT` 积分与库存不变；**5 用户并发抢最后 1 件**：恰 1 个 200、4 个 409 `EXCHANGE_STOCK_INSUFFICIENT`，终态库存 `(0,0)`、`exchange_order=1`、`inventory_ledger(exchange)=1`、`point_ledger=1`、5 用户余额合计 `5×50-10=240`；兑换商品停用/商品下架/SKU 软删/商品软删/SKU 物理删除均 409 `EXCHANGE_GOODS_UNAVAILABLE` 且不扣库存积分不落单；不存在兑换商品 404 `EXCHANGE_GOODS_NOT_FOUND` |
| 5. 幂等：同用户同商品同键重放返回原单不重复扣；跨用户或改投其他 `goods_id` 返回 `IDEMPOTENCY_CONFLICT` | **通过** | 首次兑换后连续重放 3 次均 200 且返回同一 `order.id/exchange_no`，余额 80、库存 `(4,0)` 不变，DB 仅 1 单/1 条积分流水/1 条库存流水；商品转 `off_sale` 后重放仍 200 返回原单；库存被全部锁定（`locked=on_hand`）后重放仍 200 返回原单；跨用户同键 409 `IDEMPOTENCY_CONFLICT`，该用户余额 100 与库存不变；同用户同键改投另一 `goods_id` 409 `IDEMPOTENCY_CONFLICT`，余额 80、另一 SKU 库存 `(5,0)` 不变；不同键同用户同商品正常新建第 2 单并再次扣减；**10 路并发同用户同键**全部 200 且同一 `order.id`，余额 75、库存 `(9,0)`、仅 1 单 |
| 6. 存量未绑定项 `legacy=true` 仍能兑换、启停正常，且可显式绑定合法 SKU | **通过** | 直插存量未绑定 goods 行（stock=2）：后台列表与 C 端列表均 `legacy=true, product_id=null, sku_id=null, stock=2, exchangeable=true`；兑换 2 次分别扣自管库存 2→1→0、积分 100→60→20，订单 `legacy=true`，写 `point_ledger` 但 `inventory_ledger=0`；售罄 409 `EXCHANGE_STOCK_INSUFFICIENT` 且积分不变；PATCH 停用后兑换 409 `EXCHANGE_GOODS_UNAVAILABLE`，重新启用并设 `stock=2` 后兑换恢复 200；绑定下架 SKU 409 `PRODUCT_NOT_ON_SALE`、不存在 SKU 404、可售 0 SKU 409、仅传 `product_id` 400 `field=sku_id`，失败后 DB 仍 `sku_id/product_id=NULL`；显式绑定合法 SKU 200 转 `legacy=false`、`product_id` 推导、`stock=4`，随后兑换按 SKU 扣减 `(4,0)→(3,0)` 并写 `inventory_ledger(doc_type=exchange)`，原自管 stock 不变；PATCH `sku_id:null` 不会解绑；绑定到已有启用项的 SKU 409 `EXCHANGE_SKU_DUPLICATE` 且保持未绑定；存量未绑定券类仍可兑换并 `legacy=true` 正常发券、扣自管库存 |
| 7. 迁移 up/down/re-up 可逆，存量行数据保留 | **通过** | 全新独立库 `migrate` CLI 退出 0，`_sqlx_migrations` 共 18 条且 `20261228180000 success=true`；另建独立库按序执行本迁移前 17 个 up，插入存量未绑定 goods/coupon 行、存量 `exchange_order` 行及商品/SKU/库存行后：up 后 4 个可空 `bigint` 列、2 个 `CHECK` 均 `convalidated=true`、3 个索引定义符合预期，存量行原列逐字段一致且新列 NULL（未猜测回填）；CHECK 拒绝 goods/order 两表半绑定；部分唯一索引允许 1 个 enabled+disabled 重复、拒绝第 2 个 enabled；down 后 4 列/3 索引/2 约束全部移除，存量 exchange 行逐字段保留，商品/SKU/库存/台账表计数不变；re-up 后结构恢复、存量行保留、CHECK 再次生效 |
| 补充：绑定 SKU 的券类兑换与失败回滚、日志脱敏/审计 | **通过** | `type=coupon` 绑定 SKU 创建 200，兑换同时扣 SKU 库存 3→2、扣积分 100→75、发券并写 `coupon_grant(channel=exchange)`、`inventory_ledger(doc_type=exchange)` 与 `point_ledger`；每人限领 1 第二次 409 `COUPON_LIMIT_EXCEEDED`、模板停用 409 `COUPON_TEMPLATE_UNAVAILABLE`，两种失败均回滚 SKU 库存 `(2,0)` 与积分、不落单不落流水；`operation_log` 记录 create/update 成功（`after_json` 含 `product_id/sku_id/legacy`）及 403 拒绝；扫描 `shop-api.log` 无后台会话令牌、无完整手机号、无 `Bearer` 头 |
| 回归：`cargo test --workspace --locked` | **通过** | 独立 PG17 测试库 `qa05exch_test`（清空后无并行探针负载重跑）：33 个测试结果段 **639 passed / 0 failed / 0 ignored**，退出码 0，`skip integration test` 0 次；其中本批 `exchange_sku_tests` **9/9**、`marketing_tests` **16/16** |

### 16.2 缺陷与风险分级

- **阻断/高危/中危代码缺陷：无（0 条）。**
- **O-16-01（低，编辑接口 `sku_id<=0` 校验口径不一致）**：`PATCH /admin/marketing/exchange-goods/{id}` 传 `sku_id:0` 或 `-1` 时按「不存在的 SKU」返回 404 `SKU_NOT_FOUND`（新建同值返回 400 `VALIDATION_ERROR` `field=sku_id`）；不写库、不产生数据不一致，建议统一为 400 校验错误。
- **O-16-02（低，SKU 选项接口上限 500 且 `total` 为返回条数）**：`GET /admin/marketing/exchange-goods/products/{product_id}/skus` 固定 `LIMIT 500` 且 `total = items.len()`，单商品可售 SKU 超过 500 时会静默截断且 `total` 非真实总数（TECH §28.1 已注明上限 500）；常规商品 SKU 数远低于上限，暂无实际影响。
- **O-16-03（低，绑定项 `exchange_goods.stock` 列保留旧值不再维护）**：绑定 SKU 后履约与展示均以 `inventory_balance(on_hand-locked)` 为准，`exchange_goods.stock` 仍保存创建时值（实测传 999 后多次兑换仍为 999）；已 grep 确认无其他模块读取该列，但直接查库或后续报表若误用该列会产生误导，建议文档注明或后续清理。
- **R-16-01（中，发布回退操作风险，非代码缺陷）**：`down.sql` 按设计删除 `exchange_goods`/`exchange_order` 的 `product_id/sku_id` 列（存量行保留，但绑定映射与兑换单 SKU 快照丢失）；若未按 TECH §28.5 先停用全部绑定启用项并导出映射就回退旧二进制，旧代码会把绑定项当作 legacy 按 `exchange_goods.stock`（可能是创建时传入的旧值如 999）履约。本轮验证了 SQL 结构可逆与存量行保留，**未做旧二进制回退演练**；发布/回退必须按 §28.5 步骤执行并另行审批。
- **R-16-02（低/中，迁移锁操作风险）**：`up.sql` 以非 `CONCURRENTLY` 方式创建 `uk_exchange_goods_active_sku` 等索引，构建期间对 `exchange_goods` 持 `SHARE` 锁阻塞写入；`ALTER TABLE`/`DROP COLUMN` 需短暂 `ACCESS EXCLUSIVE`。`exchange_goods` 为运营配置小表，本轮隔离库实测瞬间完成；生产建议按 TECH §28.5 在低峰执行并设置有限 `lock_timeout`。

### 16.3 未覆盖场景（不记为通过）

- **前端与真机未验证**：提交未改 `admin-web/`、`miniprogram/`，本轮仅验证后端接口契约与数据库一致性；后台兑换商品表单/商品选择器、小程序积分商城与兑换记录页对新字段的展示与交互未联调，未做真机/微信开发者工具验证。
- **生产迁移与回退演练未验证**：仅在隔离小表库执行 up/down/re-up 与全新库 `migrate` CLI；未在真实并发写入下测迁移锁等待/`lock_timeout` 重试，未执行「旧二进制 + down + 回填映射 + 重新 up」完整发布回退演练（见 R-16-01/R-16-02）。
- **券类绑定 SKU 的其余失败分支未逐一构造**：已验证成功发券、每人限领超限、模板停用及对应库存/积分回滚；未单独构造固定有效期过期 `COUPON_EXPIRED`、模板发放量耗尽 `COUPON_SOLD_OUT` 与券类绑定项的并发兑换竞争（共用既有发券逻辑）。
- **性能与长稳未测**：未做吞吐、P95/P99、资源与长稳压测；并发仅覆盖 5 路并发新建同 SKU、5 路抢最后一件、10 路同键重放（本地 debug 构建、独立单实例 PG17），不能外推生产容量。
- **其他未测**：多实例部署与真实 Redis 限流/缓存、真实微信登录与支付、跨模块商品/SKU 物理删除与兑换并发竞争（仅验证删除后兑换拒绝）、`92aef97` 一并合入的底栏前端 `44c8c23`（不在本批范围，见 §15）。全量回归首次与探针并行执行时既有订单测试 `ord_e_29` 曾因负载时序挂起（非本批代码路径）；清空测试库、无并行负载重跑 639 全绿，结论以该次为准。

### 16.4 证据路径与复现命令

- **证据根目录**：`/home/trae/05-exchange-20261228/`（`repo/` 独立克隆 `92aef97`，分支 `verify/92aef97`，`git status` 干净；`target/` 独立构建；PG 数据目录 `/tmp/qa05exch-pgdata`，端口 55561；探针 `probes/probe_exchange.py`；环境变量 `env.sh`）。
- **日志与数据**：`logs/probe-run4.log`（最终 **178/178**）、`data/probe_results.json`（逐项结果）、`logs/migrate-main.log`、`logs/shop-api.log`、`logs/cargo-test-exchange.log`（exchange_sku_tests 9/9 + marketing_tests 16/16）、`logs/cargo-test-workspace2.log`（639/639，`rc=0`）。
- **关键只读核对**：`git merge-base --is-ancestor 8e58361 92aef97`（退出 0）；`SELECT version, success FROM _sqlx_migrations WHERE version=20261228180000` → `20261228180000|t`；`/admin/auth/me` 只读角色权限 `["marketing:read"]`。

```bash
# 1) 独立环境：PG17(55561) + 角色/库/迁移 + 独立构建 + 启动独立 shop-api(28161)
source /home/trae/05-exchange-20261228/env.sh
"$PGBIN/initdb" -D /tmp/qa05exch-pgdata -U postgres --auth=trust --encoding=UTF8 --locale=C.UTF-8
"$PGBIN/pg_ctl" -D /tmp/qa05exch-pgdata -o "-p $QPG_PORT -k /tmp/qa05exch-pgdata -h 127.0.0.1 -c max_connections=300" -l "$EV/logs/pg.log" start
MIGRATION_DATABASE_URL="postgres://$DB_MIG:$DB_MIG_PW@127.0.0.1:$QPG_PORT/$DB_NAME" "$TARGET/debug/migrate"
# 启动 shop-api 见 logs/shop-api.log 与 env.sh（APP_ENV=development，mock 微信适配器，28161）
# 2) 自写探针（178 项）
python3 /home/trae/05-exchange-20261228/probes/probe_exchange.py
# 3) 独立回归（先清空 qa05exch_test，避免与探针并行负载）
TEST_DATABASE_URL="postgres://qa05exch_test:qa05exch_test_pw@127.0.0.1:$QPG_PORT/qa05exch_test" \
  CARGO_TARGET_DIR=$TARGET cargo test --workspace --locked
```

## 17 全量 e2e 收口与 `1b47d2d` 两处修复定向复核（2026-12-28，main `1b47d2d`；独立克隆/独立 PG17/独立 npm ci/独立构建/自写探针）

- **结论（先写）**：
  1. **全量 e2e：通过，无失败用例。** 未修改任何测试断言与业务代码，在独立克隆（HEAD=`1b47d2df97394198699008ac278aa69455983fca`）、独立 PG17.12 实例、独立 `npm ci`、从当前源码编译的 `shop-api` 上完整执行 `npm run test:e2e`：**277/277 通过，`failed=0`，`fontViolations=0`**，退出码 0，104 张截图；`consoleErrors=6` 全部为负向用例预期的 4xx（409×4、403×1、404×1），无 pageerror。此前 §15 记录的权限树「10+32=42」过时断言在 `1b47d2d` 已更新为「10+35=45」并实测通过；本轮无断言过时或产品缺陷导致的失败。
  2. **定向复核一（小程序弹层层级）：层级/拦截/恢复通过；安全区子项未通过（D-17-01，中）。** 列表多规格弹层、购物车清理确认、详情选规格弹层的遮罩/面板 z-index 均为 100/101，高于共享底栏 `.mtab`（40）与详情底栏 `.mbar`（5）；弹层打开时底栏/底栏按钮捕获到的点击事件均为 0、路由不变；关闭后底栏恢复可点并跳转首页；独立探针 **11/14 通过**，3 项失败均为同一安全区缺陷：bottom 安全区 34px 时列表多规格/详情加购按钮底距屏底仅 20px（进入安全区 14px），详情选规格确认按钮仅 24px（进入安全区 10px），`.cart-sheet-foot`/`.msheet-foot` 固定 `padding-bottom` 未叠加 `env(safe-area-inset-bottom)`；购物车清理确认弹层居中不受影响。
  3. **定向复核二（后台兑换商品 SKU 绑定）：主流程通过；售罄+列表未刷新边界存在 1 项缺陷（D-17-02，低）。** 独立探针 **23/24 通过**：新建必须选具体 SKU（未选被前端拦截且 0 POST）、`product_id` 随最终选择带出且与 `sku_id` 一致、名称留空自动「商品名 规格名」、启用态同 SKU 重复建 409 中文提示、列表库存列取 SKU 可售库存（忽略旧自管库存 999）、编辑展示绑定规格与实时可售库存（可售>0 时 7→5 实时刷新）、legacy 行展示/显式绑定/保留自管库存、六个错误码中文提示均通过。唯一失败：绑定 SKU 实时可售变 0 且列表未刷新时直接打开编辑，弹层仍显示列表缓存「SKU 实时可售库存：5 件」而接口实际为 0（先刷新列表再打开则正确显示 0）。另有低危观察 O-17-01（编辑切换商品未选规格保存时静默保留原绑定）。
  - 全量 e2e 收口通过，不构成发布阻断；两条定向复核各遗留 1 项未完全满足验收口径的缺陷（D-17-01、D-17-02）与观察项，建议修复后定向复核。本轮未改业务代码、未放宽断言，仅本文件追加本节。
- **基线与范围**：独立克隆 `/home/trae/05-e2e-gate-20261228/repo`（分支 `main`，`git status` 在追加本节前为空）；`1b47d2d` 为 `d172090`（§16 文档）与 `d0427d1`（`fix(frontend): 修复底栏遮挡规格弹层并为积分兑换商品接入 SKU 绑定`，11 文件：`miniprogram/src/{app.wxss,pages/cart/index.ts,pages/cart/index.wxss,pages/product/detail.wxss,pages/product/list.ts}`、`miniprogram/src/utils/__tests__/overlayLayering.test.ts`、`admin-web/src/{api/marketing.ts,utils/marketing.ts,utils/__tests__/marketing.test.ts,views/MarketingExchangeGoodsView.vue}`、`e2e/marketing10-verify.mjs`）的合并提交。本轮未改业务代码/测试文件。
- **独立环境（不复用 §15/§16 的克隆、库、构建或服务）**：独立 PG17.12 实例（端口 55571，数据目录 `/tmp/qa05gate-pgdata`，迁移/应用角色 `qa05gate_mig`/`qa05gate_app` 分离，库 `qa05gate_e2e`）；独立 `npm ci`（204 packages，EXIT=0）；独立 `CARGO_TARGET_DIR=/home/trae/05-e2e-gate-20261228/target`，`cargo build --locked --bin shop-api --bin migrate`（2m43s，EXIT=0）；独立 `shop-api` 监听 `127.0.0.1:28090`（`APP_ENV=development`，`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`MARKETING_ADAPTER=internal`、`COMMISSION_ADAPTER=mock`、`DISTRIBUTION_WECHAT_ADAPTER=mock`，本地 OSS 替身 19051），独立 admin-web（25183）与小程序 375 预览（25184）；经真实接口写入 8 张 800×800 素材与 31 个演示商品后执行 `npm run test:e2e`。**全量 e2e 结果以 `/home/trae/05-e2e-gate-20261228/data/e2e-results.json` 为准（`passed=277, failed=0, fontViolations=[], results 277 项全 ok`，`generatedAt=2026-12-28T13:03:51.213Z`）。**

### 17.1 定向复核一：小程序弹层层级与安全区（独立探针 11/14）

环境：独立探针库 `qa05gate_probe` + 独立 `shop-api`（28091）+ 独立 admin-web（25185）+ 独立小程序预览（25186）；自写 Playwright 探针 `scripts/probe_mp_overlay.mjs` 在 375×812 预览壳内实测 computed style、命中测试、捕获点击计数与 CDP `Emulation.setSafeAreaInsetsOverride`。

| 核对点 | 结果 | 独立证据（实测） |
| --- | --- | --- |
| 三个浮层遮罩/面板均高于共享底栏 | **通过** | 列表多规格：`.mtab=40`、`.msheet-mask=100`、`.msheet=101`，遮罩与面板覆盖底栏区域；购物车清理确认：`.mtab=40`、`.cart-alert-mask=100`、`.cart-alert=101`，遮罩全屏覆盖；详情选规格：`.mbar=5`、`.msheet-mask=100`、`.msheet=101` |
| 弹层打开时底栏点击无效 | **通过** | 列表：底栏坐标命中 `.cart-sheet-foot`/遮罩（非 `.mtab-item`），点击后 `.mtab-item` 捕获点击计数 0、路由不变且弹层仍在；购物车清理：底栏坐标命中 `.cart-alert-mask`，捕获点击计数 0、路由不变且弹层仍在；详情：点「立即购买」原位置命中弹层按钮/遮罩，`buy-now-btn` 捕获点击 0、不跳转确认订单 |
| 关闭后底栏恢复可点 | **通过** | 列表/购物车：点遮罩关闭后底栏坐标命中 `.mtab-item`（图标）、点击捕获计数 1、路由变为 `#/pages/index/index`；详情：关闭后「立即购买」位置重新命中 `buy-now-btn`。页面级守卫 `miniprogram/src/pages/product/list.ts:268`（`addSheetVisible`）、`miniprogram/src/pages/cart/index.ts:660`（`clearConfirmVisible`）与层级双重生效 |
| 不同机型安全区下按钮不被遮挡 | **未通过（D-17-01）** | CDP 注入 bottom=34px：`.mtab` 高度由 62→96px、`padding-bottom=34px`（证明 `env()` 生效），但列表多规格/详情加购弹层 `.cart-sheet-foot` 按钮底距屏底仍 20px（进入安全区 14px）；详情选规格 `.msheet-foot` 确认按钮 24px（进入 10px）；bottom=21px 时列表按钮仍为 20px（进入 1px）；购物车清理确认弹层按钮底距 315px、面板 top/bottom 均在屏内且高于安全线（通过）。根因：`miniprogram/src/app.wxss:576` `.cart-sheet-foot { padding: 12px 16px 20px }` 与 `miniprogram/src/pages/product/detail.wxss:80` `.msheet-foot { padding: 10px 16px 24px }` 未叠加 `env(safe-area-inset-bottom, 0px)`；详情页 `.mbar`（`detail.wxss:35`）历史同样无安全区留白（O-17-03） |
| 前端单测（`overlayLayering.test.ts`） | **通过（但不覆盖安全区）** | `vitest run` 2/2 通过：仅静态断言 `.msheet-mask/.msheet`/`.cart-alert-mask/.cart-alert` z-index 关系与两个 `onTabTap` 守卫，未断言安全区留白（故全量 e2e 未暴露 D-17-01） |

### 17.2 定向复核二：后台兑换商品 SKU 绑定（独立探针 23/24）

环境：同上独立探针库/服务，`scripts/probe_admin_exchange.mjs` 走真实 admin-web UI + 真实 HTTP 接口；库存变化、legacy 行、SKU 软删使用隔离探针库 SQL 夹具（业务创建/编辑/列表读取均走真实接口）。

| 核对点 | 结果 | 独立证据（实测） |
| --- | --- | --- |
| 新建必须选到具体 SKU、`product_id` 随选择带出且一致 | **通过** | 仅选商品未选规格点保存：弹层内提示「请选择绑定商品与可售规格（均为必选）」、0 POST；选 P1/S1 新建 POST 体 `{type:"goods",points:120,product_id:38,sku_id:85,status:"enabled"}`（无 `name`/`stock`）；先选商品 B 再改选商品 A 最终 POST `product_id=38(A)`、`sku_id=86(A 曜石黑)`，与最终选择一致 |
| 名称为空自动「商品名 规格名」 | **通过** | 名称留空时提示预览「探针绑定款A162584 云白」；保存后后端返回 `name="探针绑定款A162584 云白"`、`spec_text="云白"`、`legacy=false`；名称空白不传 `name` 由后端拼接（前端 `defaultExchangeGoodsName` 与后端 `default_exchange_goods_name` 截断 60 字一致） |
| 同 SKU 不能重复建 | **通过** | 启用态同 SKU 再次新建：保存返回弹层错误「该 SKU 已被其他启用中的兑换商品绑定，请更换规格或先停用原绑定项（409 EXCHANGE_SKU_DUPLICATE）。」，弹层保留、库内该 SKU `enabled` 行仍 1。按 TECH §28.2 同 SKU 允许保留 `disabled` 历史项（API 建 disabled 重复项 200，O-17-02，非缺陷） |
| 编辑显示绑定规格与实时可售库存 | **部分未通过（D-17-02）** | 绑定项编辑弹层显示「当前绑定：探针绑定款A162584 / 云白（SKU 编码：…）」与「SKU 实时可售库存：7 件」；SQL 将可售 7→5 后刷新列表显示 5、再开编辑显示 5（通过）。**失败项**：列表缓存为 5 时外部把该 SKU 可售清零（API 返回 `stock=0`），不刷新列表直接点编辑，弹层仍显示「SKU 实时可售库存：5 件」且 SKU 下拉「当前可售 5」；先刷新列表（显示 `0 SKU 可售`）再编辑则显示 0 件（补充探针 `72-probe-admin-soldout-refreshed.log`）。根因：`MarketingExchangeGoodsView.vue:239` `openEdit` 以列表缓存初始化 `editSkuStock`，`loadSkus`（:193-202）仅对返回的可售>0 SKU 覆盖，售罄绑定 SKU 不在接口列表（后端按 TECH §28.1 故意只返回可售>0）导致保留陈旧值 |
| 列表库存列为 SKU 可售库存 | **通过** | 绑定 S3（可售 2）时传旧 `stock:999` 创建成功，列表库存列显示「2 SKU 可售」（无 999），API `stock=2`、`sku_available_stock=2`；绑定列展示「商品名 / 规格 + SKU 编码」；legacy 行显示「3 自管库存」 |
| `legacy` 行可显式绑定 | **通过** | 探针库直插 legacy 行：列表显示「早期兑换商品」+「3 自管库存」；编辑显示未绑定提示、自管库存输入 3、未选商品时不渲染 SKU 下拉；显式选择 P1+S4 保存，PATCH 体 `{name,points,status,product_id:38,sku_id:88}`（无 `stock`），保存后 `legacy=false`、`product_id/sku_id` 一致、库存取 SKU 可售 5；另一 legacy 行不改绑定改名/库存保存仍 `legacy=true`、`stock=6` 且不传 `product_id/sku_id` |
| 六个错误码中文提示 | **通过** | `PRODUCT_NOT_ON_SALE`（选中后商品下架，真实 409）→「绑定商品未上架或已下架…（409 PRODUCT_NOT_ON_SALE）」；`EXCHANGE_STOCK_INSUFFICIENT`（选中后库存清零，真实 409）→「SKU 可售库存不足…」；`SKU_NOT_FOUND`（选中后 SKU 软删，真实 404）→「所选 SKU 不存在或已删除…」；`SKU_PRODUCT_MISMATCH`（路由改写 `product_id` 跨商品，真实 409）→「所选规格不属于当前绑定商品…」；`EXCHANGE_SKU_DUPLICATE`（真实 409，见上）→「该 SKU 已被其他启用中的兑换商品绑定…」；`EXCHANGE_GOODS_UNAVAILABLE`（后台接口不返回该码，以拦截 409 响应验证）→「兑换商品已下架、绑定商品不可售或规格已失效…」且不泄露英文原文。`admin-web/src/utils/marketing.ts:180-197` 六码齐备，定向 `vitest` `marketing.test.ts` 8/8 通过 |
| 编辑切换商品未选规格 | **通过（有观察 O-17-01）** | 已绑定项编辑中改选商品 P2 但未选 SKU 直接保存：PATCH 体仅 `{name,points,status}`，原绑定 P1/S1 保持不变（未误改数据），但 UI 已显示 P2、保存成功无提示，属选择被静默忽略的低危 UX 问题 |
| 浏览器运行异常 | **通过** | 后台兑换商品全流程 pageerror=0 |

### 17.3 缺陷、观察与风险分级

- **阻断 / 高危：无（0 条）。**
- **D-17-01（中，定向复核一验收项未达，产品缺陷）**：列表多规格弹层与详情加购/选规格弹层底部按钮未叠加底部安全区留白——`.cart-sheet-foot`（`miniprogram/src/app.wxss:576`）固定 `padding-bottom: 20px`、`.msheet-foot`（`miniprogram/src/pages/product/detail.wxss:80`）固定 `24px`；在 34px 底部安全区机型上按钮分别进入安全区 14px/10px（21px 时列表进入 1px）。不影响本机 e2e（预览壳 `env=0`），但未满足「不同机型安全区下按钮不被遮挡」。建议改为 `calc(20px + env(safe-area-inset-bottom, 0px))` / `calc(24px + env(safe-area-inset-bottom, 0px))` 后在真机/安全区模拟下复验。
- **D-17-02（低，定向复核二验收边界未达，产品缺陷）**：`MarketingExchangeGoodsView.vue` 编辑弹层在绑定 SKU 已售罄且列表未刷新时展示陈旧的「SKU 实时可售库存」缓存值（实测显示 5，接口实际 0；刷新列表后显示 0）。仅影响展示口径、不写错数据；建议 `openEdit` 后由服务端返回当前绑定 SKU 实时库存（含 0）强制覆盖 `editSkuStock`，或对当前绑定 SKU 单独实时查询。
- **O-17-01（低，观察）**：已绑定项编辑时改选另一商品但未选规格直接保存，静默保留原绑定并提示成功（`save()` 编辑分支仅在新 `skuId` 存在且不同于原绑定时提交 `product_id/sku_id`）；建议选商品后要求重新选择规格或阻止保存。
- **O-17-02（低，口径说明，非缺陷）**：`uk_exchange_goods_active_sku` 只约束启用项，同 SKU 允许保留 `disabled` 历史项（TECH §28.2）；若业务口径要求任何状态均不得重复需另行调整后端契约。
- **O-17-03（低，历史既有）**：详情页底部操作条 `.mbar`（`detail.wxss:35`，padding-bottom 10px）本身也未叠加安全区留白，34px 下「立即购买」底距 21px；非本次修复引入，建议与 D-17-01 一并处理。
- **R-17-01（中，验证覆盖风险）**：全量 e2e 与弹层探针均运行在 375 浏览器预览壳（mock 微信/支付适配器、本地 OSS 替身），未在微信开发者工具/真机验证；安全区结论来自 Chrome CDP `setSafeAreaInsetsOverride(bottom=34/21)` 模拟，非 iOS 真机安全区/系统手势/字体缩放实测。
- **R-17-02（低，回归缺口）**：`e2e/marketing10-verify.mjs` 仅覆盖「UI 新建绑定 SKU/自动命名/列表库存/兑换扣减」，未覆盖编辑弹层、legacy 绑定、重复建与六个错误码提示；`overlayLayering.test.ts` 仅静态 z-index 与守卫，均无法捕获 D-17-01/D-17-02。建议将本次独立探针中的安全区与售罄编辑场景补入回归（需单独授权改动测试）。

### 17.4 未覆盖场景（不记为通过）

- **全量 e2e 边界**：非真实微信登录/支付、非真实 OSS、非真实 Redis 多实例共享限流/缓存、非生产 `miniprogram/dist/` 构建与 `MINIPROGRAM_API_BASE_URL` 注入；未跑真实微信开发者工具/真机；未做并发/长稳/压测。
- **定向安全区**：仅测 bottom 34px/21px（竖屏 375×812），未测 top（刘海/灵动岛）、横屏、Android 手势导航、系统字体缩放、微信 WebView 真机；未测弹层内容超长滚动时按钮与安全区交互；购物车清理列表超过 `max-height:168px` 截断（既有样式）未单独验证。
- **定向 SKU 绑定**：库存变化/legacy 行/SKU 软删使用隔离探针库 SQL 夹具；`SKU_PRODUCT_MISMATCH` 由路由改写请求体触发真实后端 409；`EXCHANGE_GOODS_UNAVAILABLE` 仅由拦截 409 响应验证前端中文映射（后台创建/编辑接口不返回该码；C 端兑换返回该码，后端契约已在 §16 验证，本轮未重跑 C 端兑换 UI）；未在 UI 复测同 SKU 并发新建竞争（后端 5 路并发见 §16）；未测编辑时有他端并发改绑/改库存。
- **本轮未重跑**：完整 `npm test`、`npm run typecheck`、`npm run lint`、`cargo test --workspace`（仅定向 `vitest` 2 文件 10/10；`1b47d2d` 相对 `d172090` 仅前端改动，但上述全量工程检查不在本轮范围内，不写作通过）。

### 17.5 证据路径与复现命令

- **证据根目录**：`/home/trae/05-e2e-gate-20261228/`（`repo/` 独立克隆 main `1b47d2d`；`target/` 独立构建；`scripts/env.sh`；探针 `scripts/probe_admin_exchange.mjs`、`scripts/probe_mp_overlay.mjs`、`scripts/probe_admin_soldout_refreshed.mjs`；PG 数据目录 `/tmp/qa05gate-pgdata` 端口 55571）。
- **交付**：本节在 workspace `main` 本地提交（未推送远端）；当前环境 `git push origin main` 因无 GitHub 凭据（`could not read Username`）未推送远端 main，已按约定输出补丁 `/home/trae/05-e2e-gate-20261228/0001-docs-quality-1b47d2d-e2e-277-277.patch`（在 `1b47d2d` 上 `git apply --check` 通过）。
- **关键日志与数据**：`logs/42-e2e.log`（`ALL E2E PASSED: 277 checks`，`E2E_EXIT=0`）、`data/e2e-results.json`（`passed=277, failed=0, fontViolations=[]`）、`artifacts/screenshots/`（104 张）、`logs/00-clone.log`、`logs/01-npm-ci.log`、`logs/02-cargo-build.log`、`logs/06-migrate-qa05gate_e2e.log`、`logs/08-seed-admin-qa05gate_e2e.log`、`logs/16-seed-assets.log`、`logs/15-seed-demo.log`、`logs/70-probe-admin.log` + `data/probe-admin-results.json`（23/24，2 观察）、`logs/71-probe-mp.log` + `data/probe-mp-results.json`（11/14）、`logs/72-probe-admin-soldout-refreshed.log` + `data/probe-admin-soldout-refreshed.json`、`logs/73-vitest-targeted.log`（2 文件 10/10）。

```bash
# 1) 独立全量 e2e（独立克隆/npm ci/PG17 55571/独立构建/种子/服务）
source /home/trae/05-e2e-gate-20261228/scripts/env.sh
/home/trae/05-e2e-gate-20261228/scripts/init_pg.sh
/home/trae/05-e2e-gate-20261228/scripts/setup_dbs.sh      # migrate + grant + 种子超管
/home/trae/05-e2e-gate-20261228/scripts/start_services.sh # OSS 替身 + shop-api(28090) + admin(25183) + mp(25184)
/home/trae/05-e2e-gate-20261228/scripts/run_e2e.sh        # 种子 8 素材 + 演示商品 + npm run test:e2e
# 2) 两处修复定向探针（独立库 qa05gate_probe / API 28091 / admin 25185 / mp 25186）
/home/trae/05-e2e-gate-20261228/scripts/start_probe_services.sh
cd /home/trae/05-e2e-gate-20261228/repo && API_BASE_URL=http://127.0.0.1:28091 WEB_ORIGIN=http://127.0.0.1:25185 node e2e/seed-demo.mjs
node /home/trae/05-e2e-gate-20261228/scripts/probe_admin_exchange.mjs
node /home/trae/05-e2e-gate-20261228/scripts/probe_mp_overlay.mjs
node /home/trae/05-e2e-gate-20261228/scripts/probe_admin_soldout_refreshed.mjs
# 3) 定向单测
cd /home/trae/05-e2e-gate-20261228/repo && npx vitest run miniprogram/src/utils/__tests__/overlayLayering.test.ts admin-web/src/utils/__tests__/marketing.test.ts
```

## 18 发布前门禁验收（首轮 `ad1f72e` 未通过 → 复跑 main `c5e8738` 通过；独立克隆/独立 PG17/独立 npm ci/独立构建）

- **结论（先写，2026-12-28 复跑 `c5e8738` 后更新）**：
  1. **发布前门禁：通过（复跑 main `c5e8738`），可放行。** 在全新独立克隆（HEAD=`c5e873883e0f5520ea942a9865d17c860d2d32f7`）、独立 PG17.12（55601）、独立 `npm ci`（204 packages）、独立从 `c5e8738` 源码编译的 `shop-api`/`migrate`、本地 OSS 替身上执行未修改的 `npm run test:e2e`：**实测总数 291 项，通过 291 项，`failed=0`，`fontViolations=0`**，`ALL E2E PASSED: 291 checks`，退出码 0，113 张截图；`consoleErrors=6` 均为用例预期的 4xx（409×4、403×1、404×1），无 pageerror。**独立复现了 04 自报的 291 全过 / `failed=0` / `fontViolations=0`**；291 为全量实跑总数（非源码推算）。首轮 `ad1f72e` 的「未通过（209 通过 + 1 失败中止，G-18-01）」结论由本次复跑取代。
  2. **G-18-01 已关闭（阻断项解除）。** 静态：`diff -rq` 确认 `ad1f72e`→`c5e8738` 仅 `e2e/cart11-verify.mjs` 变更（48 行 diff）；D-17-01 段（L501-L522）不再硬查 `.mtab-item[data-nav-type="cart"]`，改为枚举 `.mtab` 下全部 `.mtab-item` 逐项断言 `!inTab && inOverlay`，并新增前置断言 `assert(tabHits.length > 0, '列表页底栏未渲染任何 .mtab-item，无法核对弹层打开时底栏不可点')`（L517）。动态（全量顺序）：前序 `decoration06` 已发布无 cart 的 4 tab 导航后，第 210 项 `11 D-17-01/O-17-03` 通过，明细为 `底栏 4 项（page/category/community/mine）中心点均被弹层/遮罩覆盖`，证明用例不再依赖 cart 项。前置断言有效性（独立故障注入探针，不改仓库文件）：真实底栏 4 项时断言通过；移除全部 `.mtab-item` 后 `tabCount=0`，前置断言抛出「列表页底栏未渲染任何 `.mtab-item`…」失败；将遮罩/面板设为 `pointer-events:none` 后 4 项均 `inTab=true`，逐项断言抛出失败；探针 `ok=true`、`pageerror=0`。详见 §18.5。
  3. **上轮未跑项本轮全量覆盖**：首轮在 cart11 第 210 项中止，其后 `cart11` 余 16 项及 `nav-cart`、`nav-redesign`、`self-reset`、`quickfix`、`customer-service`、`tabbar-fixed`、`tags12`、`product-batch`、`payquery` 等套件本轮均在未修改的全量顺序中跑完并通过，逐套件明细见 §18.4（18 个套件合计 291/291）。
  4. **仍存风险（不阻断本轮门禁，但未验证、不记为通过）**：**真机未测**（仅 375 浏览器预览壳 + CDP 安全区模拟，未在 iOS/Android 微信或微信开发者工具验证，R-18-01）；**真实微信支付未测**（`WECHAT_PAY_ADAPTER=mock` + 浏览器 `page.route` 注入查单响应，未验证真实预支付/查单/回调验签重放/退款/对账，R-18-02）；**真实 OSS 未测**（本地 OSS 替身，未验证真实上传/签名/读取/删除/CDN，R-18-03）；**压测未做**（未做吞吐、P95/P99、资源与长稳压测，不能外推生产容量，R-18-05）；真实 Redis 多实例缓存/限流、生产迁移回退、并发库存竞争未验证；全量 `npm test`、`npm run typecheck`、`npm run lint`、`cargo test --workspace` 不在本轮范围未重跑；O-18-01（详情底栏 `.mbar` z=5 既有基线口径）仍待确认。
- **复跑基线与范围（2026-12-28 第二轮）**：独立克隆 `/home/trae/05-release-gate-rerun-20261228/repo`（`main`，HEAD=`c5e873883e0f5520ea942a9865d17c860d2d32f7`，`git status` 干净）；该提交为合入 `7756bef`（D-17-01 安全区用例顺序依赖修复）的合并提交，相对首轮 `ad1f72e` 仅 `e2e/cart11-verify.mjs` 一个文件变更；本轮未修改任何业务代码或测试断言，仅本文件更新 §18。
- **复跑独立环境（不复用首轮/§17 的克隆、库、构建或服务）**：独立 PG17.12 实例（端口 55601，数据目录 `/tmp/qa05rerun-pgdata`，角色 `qa05rerun_mig`/`qa05rerun_app` 分离，库 `qa05rerun_e2e`，18 条迁移）；独立 `npm ci`（204 packages，23s，EXIT=0）；独立 `CARGO_TARGET_DIR=/home/trae/05-release-gate-rerun-20261228/target`，`cargo build --locked --bin shop-api --bin migrate`（2m39s，EXIT=0）；独立 `shop-api` 监听 `127.0.0.1:28121`（`APP_ENV=development`，`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`MARKETING_ADAPTER=internal`、`COMMISSION_ADAPTER=mock`、`DISTRIBUTION_WECHAT_ADAPTER=mock`，本地 OSS 替身 19101），独立 admin-web（25213）与小程序 375 预览（25214）；经真实接口写入 8 张 800×800 素材与 31 个演示商品后执行 `npm run test:e2e`。**全量结果以 `/home/trae/05-release-gate-rerun-20261228/data/e2e-results.json` 为准（`passed=291, failed=0, fontViolations=[], results 291 项全 ok, generatedAt=2026-12-28T15:09:34.650Z`），`logs/42-e2e.log` 记录 `ALL E2E PASSED: 291 checks` 与 `E2E_EXIT=0`，`artifacts/screenshots/` 113 张。**
- **首轮门禁记录（`ad1f72e`，2026-12-28，已被本轮复跑取代）**：独立克隆、独立 PG17.12（55581）、独立 `npm ci`、独立从 `ad1f72e` 源码编译的真实 `shop-api` 上执行未修改的 `npm run test:e2e`，运行到第 210 项检查时中止：已通过 209 项、失败 1 项（`failed=1`）、`fontViolations=0`，退出码 1，未跑完；根因是 `931faed` 新增的 `e2e/cart11-verify.mjs:501-503` 在列表弹层打开后硬查 `.mtab-item[data-nav-type="cart"]` 并直接读 `getBoundingClientRect()`，而前序 `decoration06` 已发布无 cart 的 4 tab 导航（`fallback=false`，4 项为 page/category/community/mine），查询返回 `null` 抛 `TypeError` 中止，记为 **G-18-01（阻断，高；全量测试缺陷/顺序依赖，非业务代码缺陷）**。首轮定向复核一（D-17-01/O-17-03 安全区，独立探针 13/13 通过）、定向复核二（D-17-02 兑换库存，独立探针 7/7 通过）与 5 套件抽检（payquery 7/7、product-batch 5/5、tags12 10/10、cart11 23/23、marketing10 23/23）均通过，证据保留于 §18.1–§18.3 与 `/home/trae/05-release-gate-20261228/`；首轮未在全量顺序执行的剩余 82 项由本轮全量复跑全部覆盖。

### 18.1 首轮定向复核一（`ad1f72e`）：D-17-01/O-17-03 底部安全区（独立探针 13/13 通过）

环境：独立探针库 `qa05rel_probe` + 独立 `shop-api`（28101）+ 独立 admin-web（25195）+ 独立小程序预览（25196）；自写 Playwright 探针 `scripts/probe_safearea.mjs`，在 375×812 预览壳内用 CDP `Emulation.setSafeAreaInsetsOverride(bottom=34)` 注入安全区，实测 computed style、坐标命中、真实点击效果与底栏拦截。

| 核对点 | 结果 | 独立证据（实测） |
| --- | --- | --- |
| 列表多规格弹层：层级不变且 env() 生效 | **通过** | `.mtab` z=40、`.msheet-mask` z=100、`.msheet` z=101；`.mtab` 高度 62→96px、`padding-bottom=34px` |
| 列表多规格加购按钮（`list-sheet-add-cart`） | **通过** | 按钮底距屏底 **54px**（≥34px），中心点命中按钮本体；真实坐标点击后弹层关闭、提示「已加入购物车」 |
| 列表多规格立即购买按钮（`list-sheet-buy-now`） | **通过** | 按钮底距屏底 **54px**（≥34px），中心点命中按钮本体 |
| 列表弹层打开时底栏不可点 | **通过** | 底栏区域（含底栏中心与左缘）命中 `.cart-sheet-foot`/弹层按钮而非 `.mtab-item`；底栏捕获点击计数 0、hash 不变、弹层保持 1 个 |
| 详情加购弹层（cart 模式）按钮 | **通过** | `sheet-add-cart-btn`/`sheet-buy-now-btn` 底距屏底均 **54px**（≥34px），中心点均命中按钮本体；真实点击加购后弹层关闭、出现成功横幅「已加入购物车」；遮罩/面板 z=100/101，高于 `.mbar` z=5 |
| 详情选规格弹层（select 模式）确认按钮 | **通过** | `sheet-confirm-btn` 底距屏底 **58px**（≥34px），中心点命中按钮本体；真实点击后弹层关闭、已选摘要更新为「云白 · 库存 5 件」；遮罩/面板 z=100/101 |
| 详情选规格弹层打开时底栏不可点 | **通过** | 「立即购买」位置命中弹层确认按钮/弹层区域而非 `.mbar`/`buy-now-btn`；`buy-now-btn` 捕获点击计数 0、未跳转 `order/confirm` |
| 详情底部操作条（`.mbar`，弹层关闭） | **通过** | `.mbar` `padding-bottom=44px`（10+34）、高度随安全区增加；`add-cart-btn`/`buy-now-btn` 底距屏底均 **72px**（≥34px），中心点均命中按钮本体；真实点击加购打开加购弹层，真实点击立即购买跳转 `#/pages/order/confirm?id=34&sku_id=79&qty=1` |
| 层级口径说明 | **通过（附注）** | 列表/共享底栏 `.mtab` 实测 **40**，遮罩 **100**，面板 **101**，均未变；详情底栏 `.mbar` 实测 **5**（与 `1b47d2d` 及既有 e2e 断言 `barInfo.mbarZ === 5` 一致，低于遮罩/面板）。若门禁口径要求详情底栏也为 40，则与既有基线和测试不一致，需另行确认，本轮按既有基线记通过 |
| 浏览器运行异常 | **通过** | 全程 `pageerror=0` |

### 18.2 首轮定向复核二（`ad1f72e`）：D-17-02 兑换商品绑定 SKU 实时库存（独立探针 7/7 通过）

环境：同上独立探针库/服务；自写 Playwright 探针 `scripts/probe_exchange_d17.mjs` 走真实 admin-web UI + 真实 HTTP 接口；用真实买家下单锁库 5 件把绑定 SKU 可售变为 0（无 SQL 改库存），并验证接口最新 `sku_available_stock=0` 且可售规格下拉接口不再返回该售罄 SKU。

| 核对点 | 结果 | 独立证据（实测） |
| --- | --- | --- |
| 前置：列表缓存旧值 5 未刷新，接口实时可售已为 0 | **通过** | 列表库存单元格「5 SKU 可售」；新开列表接口该行 `sku_available_stock=0`；规格下拉接口不含该售罄 SKU |
| 请求在途不闪现旧值 | **通过** | 用 Playwright `page.route` 挂起按 SKU 编码的列表查询：打开编辑后立即与 300ms 后，摘要均为「SKU 实时可售库存：加载中…」、绑定规格下拉项「云白（SKU：…，库存查询中）」，全程不含「5 件」/「当前可售 5」，未提前出现售罄提示或错误提示；请求计数 1 |
| 接口返回 0 显示 0 与售罄提示 | **通过** | 放行后摘要「SKU 实时可售库存：0 件」、所选 SKU 提示「所选 SKU 实时可售库存：0 件；SKU 编码：…」、下拉项「云白（SKU：…，当前可售 0）」、售罄提示「该规格已售罄，兑换将不可用」 |
| 关闭编辑后列表仍为旧缓存 5 | **通过** | 关闭弹层不刷新列表，列表单元格仍为「5 SKU 可售」，确保失败场景处于陈旧缓存条件 |
| 查询失败（HTTP 500）显示占位不回落缓存 | **通过** | 摘要「SKU 实时可售库存：—」、错误提示「HTTP 500 · INTERNAL_ERROR：模拟实时库存查询失败」、下拉项「库存查询中」；不含「5 件」/「当前可售 5」，无误报售罄（售罄提示计数 0） |
| 查询失败（网络中断）显示占位不回落缓存 | **通过** | 摘要「SKU 实时可售库存：—」、错误提示「网络连接失败，请确认后端服务已启动」、下拉项「库存查询中」；不含「5 件」，无误报售罄 |
| 浏览器运行异常 | **通过** | 全程 `pageerror=0` |

### 18.3 首轮回归抽检（`ad1f72e`，5 套件独立运行；已由 §18.4 全量顺序覆盖）

环境：探针库 `qa05rel_probe` + `shop-api`(28101) + admin-web(25195) + 小程序预览(25196)；先写入 8 张素材与 31 个演示商品；使用仓库自带 `e2e/targeted-verify.mjs`（cart11/marketing10/payquery）及仅作入口包装的 `scripts/run_extra_suites.mjs`（复用同套件函数与 ctx，product-batch/tags12），未修改套件断言。

| 套件 | 结果 | 检查数 | 证据 |
| --- | --- | --- | --- |
| `payquery` 支付查单 | **通过** | 7/7 | `logs/72-targeted-cart11-marketing10-payquery.log`（`SUITE payquery PASSED: 7 checks`）、`data/e2e-targeted-payquery-results.json` |
| `product-batch` 批量上下架 | **通过** | 5/5 | `logs/73-targeted-productbatch-tags12.log`（`SUITE productBatch PASSED: 5 checks`）、`data/e2e-targeted-productBatch-results.json` |
| `tags12` 用户标签 | **通过** | 10/10 | `logs/74-targeted-tags12.log`（`SUITE tags12 PASSED: 10 checks`）、`data/e2e-targeted-tags12-results.json`（首轮包装入口未传与 `shop-api` 一致的 `E2E_PHONE_ENCRYPTION_KEY` 导致夹具手机号解密不一致，补设后重跑 10/10，非产品缺陷） |
| `cart11` 购物车 | **通过（仅独立运行）** | 23/23 | `logs/72-targeted-cart11-marketing10-payquery.log`（`SUITE cart11 PASSED: 23 checks`）、`data/e2e-targeted-cart11-results.json`；注意未修改的全量顺序中因 G-18-01 在 D-17-01 检查处中止 |
| `marketing10` 兑换/营销 | **通过** | 23/23 | `logs/72-targeted-cart11-marketing10-payquery.log`（`SUITE marketing10 PASSED: 23 checks`，含 D-17-02 新增回归项）、`data/e2e-targeted-marketing10-results.json` |

### 18.4 复跑全量 e2e（`c5e8738`，291/291 通过，逐套件明细）

- **命令与结果**：未修改仓库任何文件，独立环境中执行 `npm run test:e2e`（`node e2e/verify.mjs`）；`logs/42-e2e.log` 共 291 条 `PASS`，`ALL E2E PASSED: 291 checks`，`E2E_EXIT=0`；`data/e2e-results.json`：`passed=291, failed=0, fontViolations=[], results 291 项全 ok, generatedAt=2026-12-28T15:09:34.650Z`；`consoleErrors=6` 均为用例预期 4xx（409×4、403×1、404×1），无 pageerror；113 张截图。逐套件结果与 `data/suite-breakdown.json` 一致，合计 291/291：

| 套件（按 `verify.mjs` 调用顺序） | 通过/总数 | 备注 |
| --- | --- | --- |
| verify 核心（01 商品/05 素材/08 库存/09 鉴权等基础） | 54/54 | 含分类/商品/素材/库存/登录/会话等 |
| `user02` 用户与协议 | 25/25 | |
| `order03` 订单与售后 | 19/19 | |
| `dist04` 分销与佣金 | 18/18 | |
| `decoration06` 店铺装修与导航 | 16/16 | 第 126 项发布无 cart 的 4 tab 导航（page/category/community/mine） |
| `marketing10` 营销/积分/社区/兑换 | 23/23 | 含 D-17-02 实时库存回归项 |
| `analytics07` 数据分析 | 37/37 | |
| `platform09` 平台参数 | 10/10 | |
| `cart11` 购物车与限购 | 23/23 | 第 210 项 D-17-01/O-17-03 在无 cart 的已发布导航下通过（见 §18.5） |
| `nav-cart` 导航购物车项 | 4/4 | 首轮未跑到，本轮全量覆盖 |
| `nav-redesign` 后台改版 | 12/12 | 首轮未跑到，本轮全量覆盖 |
| `self-reset` 自助重置 | 9/9 | 首轮未跑到，本轮全量覆盖 |
| `quickfix` 快修 | 8/8 | 首轮未跑到，本轮全量覆盖 |
| `customer-service` 客服拨号 | 6/6 | 首轮未跑到，本轮全量覆盖 |
| `tabbar-fixed` 底栏固定与安全区 | 5/5 | 首轮未跑到，本轮全量覆盖 |
| `tags12` 用户标签 | 10/10 | 首轮未跑到，本轮全量覆盖 |
| `product-batch` 商品批量上下架 | 5/5 | 首轮未跑到，本轮全量覆盖 |
| `payquery` 支付查单 | 7/7 | 首轮未跑到，本轮全量覆盖 |
| **合计** | **291/291** | `failed=0`、`fontViolations=0` |

- 首轮未在全量顺序执行的 82 项（`cart11` 余 16 项 + 上述 8 个首轮未跑到套件 66 项）本轮均在未修改的全量顺序中执行通过。

### 18.5 G-18-01 关闭证据（静态 + 全量顺序 + 前置断言可失败）

- **静态（修复范围与断言位置）**：`diff -rq --exclude=.git --exclude=node_modules --exclude=artifacts --exclude=dist` 对比首轮克隆 `ad1f72e` 与复跑克隆 `c5e8738`，唯一差异文件为 `e2e/cart11-verify.mjs`（`data/diff-ad1f72e-to-c5e8738.txt`；逐行 diff 见 `data/g18-01-cart11-diff.txt`，48 行）。D-17-01 段（`repo/e2e/cart11-verify.mjs:501-522`）不再执行 `document.querySelector('.mtab-item[data-nav-type="cart"]')`，改为 `document.querySelector('.mtab')` 下枚举全部 `.mtab-item` 并逐项校验 `!th.inTab && th.inOverlay`（L503-L520）；新增前置断言 `assert(tabHits.length > 0, '列表页底栏未渲染任何 .mtab-item，无法核对弹层打开时底栏不可点')`（L517），并断言弹层打开时路由与弹层状态不变（L521）。
- **全量顺序动态验证**：`logs/42-e2e.log:130` 第 126 项 `decoration06` 发布无 cart 的 4 tab 导航通过；其后 `logs/42-e2e.log:216` 第 210 项 `11 D-17-01/O-17-03` 通过，detail 实测 `底栏 4 项（page/category/community/mine）中心点均被弹层/遮罩覆盖`；`data/e2e-results.json` 中该项 `ok=true`。即用例不再依赖已发布导航含 cart，G-18-01 关闭。
- **前置断言真实存在且能失败（独立故障注入探针）**：`scripts/probe_g18_01_precondition.mjs`（仅独立探针复刻 `cart11` 同款断言逻辑，不改仓库测试/业务文件），日志 `logs/75-probe-g18-01-precondition.log`，结果 `data/probe-g18-01-precondition.json`（`ok=true`、`pageErrors=[]`）：
  - 场景 A（真实页面，底栏 4 项 page/category/community/mine）：`tabCount=4`，断言通过；
  - 场景 B（故障注入移除全部 `.mtab-item`，`tabCount=0`）：前置断言失败，抛出「断言失败: 列表页底栏未渲染任何 .mtab-item，无法核对弹层打开时底栏不可点」——不会在底栏为空时静默通过；
  - 场景 C（故障注入 `.msheet`/`.msheet-mask` 为 `pointer-events:none`）：4 项均 `inTab=true, inOverlay=false`，逐项断言失败，抛出「弹层打开时底栏位置须被弹层/遮罩覆盖而非命中底栏项…」——不可点断言本身亦非空转。

### 18.6 剩余风险与未覆盖场景（不记为通过）

- **R-18-01（中，验证覆盖风险；真机未测）**：小程序仅在 375 浏览器预览壳运行；安全区通过 Chrome CDP `Emulation.setSafeAreaInsetsOverride(bottom=34)` 模拟，**未在 iOS/Android 真机或微信开发者工具验证**，未测刘海/灵动岛 top 安全区、横屏、Android 手势导航、系统字体缩放及真实 WebView 弹层滚动交互。
- **R-18-02（中，验证覆盖风险；真实微信支付未测）**：全量与 `payquery` 均在 `WECHAT_PAY_ADAPTER=mock` 下运行，查单响应由 Playwright `page.route` 注入（仅浏览器预览壳生效），回调为本地 mock；**未验证真实微信支付**下单、签名、真实查单、支付回调验签/重放、退款、对账与生产证书配置。
- **R-18-03（中，验证覆盖风险；真实 OSS 未测）**：素材上传/读取使用本地 OSS 替身（127.0.0.1:19101）；**未验证真实 OSS** 表单上传、签名/权限、回源、CDN/防盗链、跨域与对象删除。
- **R-18-05（中，压测未做）**：本轮未做性能/长稳/并发压测（无吞吐、P95/P99、资源与长稳数据），不能外推生产容量与稳定性；验证为单机 debug 构建、单实例 PG17、mock 适配器与本地 OSS 替身，未验证真实 Redis 多实例缓存/限流、生产迁移回退与高并发库存竞争。
- **R-18-06（低/中，工程检查范围外）**：全量 `npm test`、`npm run typecheck`、`npm run lint`、`cargo test --workspace` 不在本轮门禁范围，未重跑，不写作通过。
- **O-18-01（低，口径待确认）**：首轮任务口径写「底栏 40、遮罩 100、面板 101」，实测列表/共享底栏 `.mtab`=40、遮罩=100、面板=101；详情底栏 `.mbar` 为 5（既有基线且 `cart11`/`overlayLayering` 测试均断言 5），仍低于遮罩/面板。若要求详情底栏也为 40，请确认后另行调整与复验。
- **未覆盖场景（不记为通过）**：**真机**（iOS/Android 微信、微信开发者工具、真机安全区/手势/字体缩放）；**真实微信支付**（真实预支付、支付结果、查单、回调验签重放、退款、对账）；**真实 OSS**（真实上传/签名/读取/删除/CDN）；**压测/长稳**；真实 Redis 多实例；生产配置与发布回退演练；并发库存竞争与跨实例一致性。

### 18.7 证据路径与复现命令

- **复跑证据根目录**：`/home/trae/05-release-gate-rerun-20261228/`（`repo/` 独立克隆 `c5e8738` 分支 `main`，`target/` 独立构建，`scripts/env.sh`；PG 数据目录 `/tmp/qa05rerun-pgdata` 端口 55601；库 `qa05rerun_e2e` + API 28121 + admin 25213 + mp 25214 + OSS 替身 19101）。
- **关键日志与数据**：
  - 全量：`logs/00-clone.log`、`logs/01-npm-ci.log`（204 packages，23s，EXIT=0）、`logs/02-cargo-build.log`（2m39s，EXIT=0）、`logs/03-initdb.log`、`logs/04-pg.log`、`logs/05-roles.log`、`logs/06-migrate-qa05rerun_e2e.log`、`logs/08-seed-admin-qa05rerun_e2e.log`、`logs/10-oss-stub.log`、`logs/11-shop-api.log`、`logs/12-vite-admin.log`、`logs/13-vite-mp.log`、`logs/15-seed-demo.log`、`logs/16-seed-assets.log`、`logs/42-e2e.log`（`ALL E2E PASSED: 291 checks`、`E2E_EXIT=0`）。
  - 数据与产物：`data/e2e-results.json`（`passed=291, failed=0, fontViolations=[], results 291 项全 ok`）、`data/suite-breakdown.json`（逐套件 291/291）、`data/commit.txt`（`c5e873883e0f5520ea942a9865d17c860d2d32f7`）、`artifacts/screenshots/`（113 张）。
  - G-18-01：`data/diff-ad1f72e-to-c5e8738.txt`（仅 `e2e/cart11-verify.mjs` 差异）、`data/g18-01-cart11-diff.txt`（48 行 diff）、`scripts/probe_g18_01_precondition.mjs`、`logs/75-probe-g18-01-precondition.log`、`data/probe-g18-01-precondition.json`（`ok=true`）。
- **首轮证据根目录（保留）**：`/home/trae/05-release-gate-20261228/`（`ad1f72e` 克隆、首轮定向探针 13/13 与 7/7、5 套件抽检 68/68、首轮 `data/e2e-results.json` `passed=209, failed=1` 与 `data/nav-after-decoration06.json`）。
- **交付**：本节在 workspace `main` 本地提交；当前环境如 `git push origin main` 因无 GitHub 凭据失败，按约定将补丁输出至 `/home/trae/05-release-gate-rerun-20261228/`。

```bash
# 1) 独立全量 e2e（独立克隆/npm ci/PG17 55601/独立构建/种子/服务）
source /home/trae/05-release-gate-rerun-20261228/scripts/env.sh
/home/trae/05-release-gate-rerun-20261228/scripts/init_pg.sh
/home/trae/05-release-gate-rerun-20261228/scripts/setup_dbs.sh
/home/trae/05-release-gate-rerun-20261228/scripts/start_services.sh
/home/trae/05-release-gate-rerun-20261228/scripts/run_e2e.sh   # ALL E2E PASSED: 291 checks，E2E_EXIT=0
# 2) G-18-01 前置断言故障注入探针（独立环境，不改仓库文件）
node /home/trae/05-release-gate-rerun-20261228/scripts/probe_g18_01_precondition.mjs
```

## 19 2026-12-29 五项验收结论（成长值 G-07 / 分类页新布局 / 后台宽度与留白 / 时间体系统一 / 两页独立）

> 基线：`7229a4d`（时间体系 `ae5df29` + 后台宽度修复 `ed69a2e` + 后端白名单 `99706ee` + 两页独立前端重建 `99b2c82` 合并 `7229a4d`）；P2-1 修复提交 `a9e192f`（父 `7229a4d`）。独立环境复核，未修改业务代码与测试断言；除注明“自报”外数字均为独立实测。

### 19.1 结论（先写）

| 验收项 | 结论 | 关键证据数字 | 报告 / 证据路径 |
| --- | --- | --- | --- |
| 成长值 G-07（等级阈值/启停保存即重算存量等级） | **通过** | 迁移 `20261229100000`（新增 `growth_level_recalc_run` 表 + 单活动任务部分唯一索引，不修改既有热表）；`cargo test --workspace --locked` **34 个测试目标 646 passed / 0 failed**（含新增 G-07 集成 6 项 + domain 单测 1 项）；独立全量 e2e **299/299 通过**（main `cc932d1`，`failed=0`、`fontViolations=[]`）；独立崩溃断点续跑探针 `probe_g07_crash_resume_from_committed_cursor` **1/1 通过**；反向注入故障后 `g07_threshold_and_status_change_e2e_recalc` 失败（断言可证伪） | `/home/trae/05-reverify-20261229/`：`logs/40-cargo-test-workspace.log`、`logs/42-e2e.log`、`data/e2e-results.json`、`logs/50-probe-g07-resume.log`、`logs/52-reverse-g07-fault.log`、`artifacts/probe-g07-indep.rs`；口径与实现见 `TECH.md` §16.6 |
| 分类页新布局（M1 按设计稿重画 + 列表 keyword 入参） | **通过** | 独立全量 e2e **299/299**（其中 `category01` **8/8**：默认态女装/连衣裙、切一级仅刷新右栏、二级滚动与价格排序、一级图标条横滑、空态、骨架、搜索跳列表带 keyword、底栏常驻唯一高亮分类 tab）；独立状态探针 `probe-category-states.json`（加载失败重试恢复、切一级/二级滚动归 0、详情返回滚动保持、`pageErrors=[]`）；反向验证横幅标题断言与 keyword 断言均可失败（`logs/61-reverse-category-banner.log`「右栏横幅标题应为当前二级，实际 错误横幅」；`logs/62-reverse-category-keyword.log` 超时失败） | `/home/trae/05-reverify-20261229/`：`data/e2e-results.json`、`data/probe-category-states.json`、`logs/42-e2e.log`、`logs/60-probe-category-states.log`、`logs/61-reverse-category-banner.log`、`logs/62-reverse-category-keyword.log`、`artifacts/screenshots/`（121 张）；设计稿交接 `/home/trae/02-category-redesign-20261229/HANDOFF.txt` |
| 后台宽度与留白（左栏 200 / 大屏内容上限 / 宽表冻结首列） | **有条件通过后已关闭** | 独立实测 1440→内容 **1144**、1600→**1336**、1919→**1600**、1920→**1656**（另 1599→1144、1864→1600、1992/2048→1728）；侧栏资料区文本宽 150.1px / 盒宽 156px 单行不截断（e2e 反向收窄至 150px 判定截断）；商品表更新时间列 **136px**、20 行单行不折行不裁切、表最小宽 **1216px**、冻结列横滚位移 **0**；其余 9 张宽表列宽/列数/结构与 `99706ee` 一致；`99b2c82` 重建相对 `99706ee` 精确 **13 文件、409+/18-**；独立全量 e2e **312/312**（含 width-layout 8 项）。**P2-2：1440 商品表表内横滚实测 74px（容器 1142 / 表宽 1216），负责人已确认接受 74px 口径（不再按 40px）** | `/workspace/hope_rust_traeteam_1220-lkvnog9a/独立复核报告-7229a4d.md` §四；`/home/trae/05-verify-7229a4d/`（`logs/42-e2e.log`、`data/e2e-results.json`、`data/probe-width-list.json`、`logs/60-probe-width-list.log`、`data/99b2c82-recon-from-99706ee.diff`）；早期宽度独立复核构建 `/home/trae/05-width-review-20261229/` |
| 时间体系统一（口径 A / TIME-A） | **有条件通过后已关闭** | `7229a4d` 独立复核：后台接口抽样 **340** 个时间点字段 + 小程序 **83** 个均为 `YYYY-MM-DDTHH:mm:ss+08:00`（0 异常），自然日字段全 `YYYY-MM-DD`；后台 20 页与小程序关键业务页（订单/售后/积分/余额/成长值/优惠券/分销）全部到秒、0 个 `T`/`Z`/缺秒；CSV 导出无 `T…Z`；纽约/东京/UTC-11 时区显示仍为北京时间；旧格式化函数已删、`shared/time.ts` 与小程序镜像逐字节一致；独立复跑 `typecheck` 0、`lint` 0、`npm test` **267**、全量 e2e **312/312**。**P2-1（操作日志默认日期筛选取本地时区）已由 `a9e192f` 修复关闭**：`SettingsLogView.vue` 改用 `defaultLogDateRange`（`formatBeijingDate`/`beijingTodayDateStr`），相关单测 `shared/time.test.ts` **14/14**、全量单测 **268/268**（38 文件）、`typecheck`/`lint` exit 0；独立 UTC-11（`Pacific/Pago_Pago`）实测北京 2026-12-29 10:30 → 默认区间 **2026-12-22 ~ 2026-12-29**；`admin-web/src` 全量检索 `getFullYear/getMonth/getDate/getDay/getHours/getMinutes/getSeconds` **0 命中**，无其他默认日期筛选使用本地时区（其余均走 `formatBeijingDate`/`beijingTodayDateStr`） | `/workspace/hope_rust_traeteam_1220-lkvnog9a/独立复核报告-7229a4d.md` §二；`/home/trae/05-verify-7229a4d/`（`data/probe-time.json`、`data/probe-time-mp-rich.json`、`logs/61-probe-time.log`、`logs/62-probe-time-mp-rich.log`）；P2-1 关闭复核 `/home/trae/05-verify-a9e192f/`（`logs/01-related-vitest.log`、`logs/02-npm-test.log`、`logs/03-typecheck.log`、`logs/04-lint.log`） |
| 两页独立（商品列表页与分类页彻底独立 + `product_list` 链接） | **通过** | 后台导航类型「商品列表」与分类并列、轮播/图片/公告链接类型均含 `product_list`，保存归一化 `target_id:null` 并发布成功、`/api/nav` `fallback=false`；小程序商品列表 tab 打开独立列表页且唯一高亮 `product_list`、分类页唯一高亮 `category`、分类页点二级只切右栏不跳列表、列表页无「去其他分类/返回分类」/chips 页内筛选/空态页内清除/错误态返回首页/无栈返回首页、轮播点击直达列表页；非法链接 8/8 返回 400 `LINK_INVALID`；后端集成 3 项 + domain 2 项通过；反向验证 tabBar/decoration 单测与两页独立 e2e 均可在回归时失败；独立全量 e2e **312/312**（product-list-independent 5 项 + category01 8 项全过） | `/workspace/hope_rust_traeteam_1220-lkvnog9a/独立复核报告-7229a4d.md` §三；`/home/trae/05-verify-7229a4d/`（`data/probe-width-list.json`、`logs/60-probe-width-list.log`、`logs/42-e2e.log`、`data/e2e-results.json`、`logs/51-reverse-tabbar-vitest.log`、`logs/52-reverse-decoration-vitest.log`、`logs/53-reverse-domain-whitelist.log`、`logs/73-reverse-plist-suite.log`） |

### 19.2 `7229a4d` 通用复跑与反向验证（独立环境）

- 独立环境：`git archive 7229a4d`、独立 PostgreSQL 17.12（55621，迁移/应用角色分离）、独立 `npm ci`（204 packages）、独立 `CARGO_TARGET_DIR` 从该提交源码编译 `shop-api`/`migrate`、独立服务端口与 OSS 替身；未修改仓库代码/断言。
- 实测：`npm run typecheck` **exit 0**；`npm run lint` **exit 0**；`npm test` **38 文件 / 267 passed / 0 failed**；`npm run test:e2e` **passed=312、failed=0、fontViolations=[]，exit 0**（`consoleErrors=6` 均为用例预期 4xx：409×4、403×1、404×1）；额外 Rust 定向 `shop-domain` **65 passed**、`time_format_tests` **4 passed**、`decoration_tests` product_list **3 passed**。
- 关键新断言反向验证（独立副本注入变异，确认可失败）：`shared/time.test.ts` 去秒 → **8 failed**；`tabBar.test.ts` 去 `product_list` 高亮 → **1 failed**；`decoration06.test.ts` 去 `product_list` 映射 → **1 failed**；domain 白名单去 `product_list` → **2 failed**；domain 时间序列化改回 `Z` → **4 failed**；e2e `width-layout-verify`（更新时间列 136→102px）→ 断言失败（`scrollWidth=135 > clientWidth=102`）；e2e `product-list-independent-verify`（无栈返回改为跳分类）→ 断言失败（超时未回首页）。
- `a9e192f`（P2-1 修复）相对 `7229a4d` 仅 3 文件：`admin-web/src/views/SettingsLogView.vue`、`admin-web/src/utils/settings.ts`、`shared/time.test.ts`（新增 UTC-11 单测）。本轮关闭复核实测：相关单测 **14/14**、全量 `npm test` **268/268**（38 文件）、`typecheck`/`lint` exit 0、UTC-11 独立验证通过、`admin-web/src` 无本地时区日期 getter；全量 e2e 为 04 自报 **312**，本轮快速关闭复核未重跑全量 e2e（`a9e192f` 仅改操作日志默认日期函数与单测，不涉及 e2e 断言路径；`7229a4d` 基线全量 e2e 312/312 已独立实测）。
- 口径说明：**商品表 1440 表内横滚 74px（容器可用宽 1142px、表最小宽 1216px）已由负责人确认接受**，后续按 74px 口径验收，不再按 40px 判定。

### 19.3 未测项（单列，不计为通过）

- **真机未测**：小程序仅在 375 浏览器预览壳运行，未在 iOS/Android 微信或微信开发者工具验证（真机安全区/手势/字体缩放/WebView 交互）。
- **真实微信支付未测**：`WECHAT_PAY_ADAPTER=mock` + 本地模拟回调，未验证真实预支付、查单、回调验签/重放、退款与对账。
- **真实 OSS 未测**：素材使用本地 OSS 替身，未验证真实上传/签名/回源/CDN/删除。
- **压测未做**：未做吞吐、P95/P99、资源与长稳压测，不能外推生产容量与稳定性；真实 Redis 多实例缓存/限流、并发库存竞争未验证。
- **生产发布与回滚未做**：未执行生产部署、生产配置切换、生产迁移回滚演练与线上发布验证（须另行逐次批准）。
- 其他边界：`a9e192f` 全量 e2e 为自报未独立重跑；真实微信登录、真实外部 10 HTTP 服务联调、生产 `miniprogram/dist/` 构建上传不在本轮范围。

## 20 2026-12-30 性能优化第一批独立验收（基线 `origin/main` `7bff988`；代码 `33fa35b`/`1753ae1`；文档补全 `c6ab4aa`）

> 对象：工作树 `C:\My_Project_Leo\TraeStage3\wt\perf-batch1`，分支 `perf/batch1-orders-logs-session-balance`，HEAD `1753ae1`（首轮）→ `c6ab4aa`（P2 文档补全）。独立质量与安全复核，未修改业务代码、未在分支提交、未推送；复用隔离容器 `perf-batch1-pg`（PG17.12，`127.0.0.1:55441`）/`perf-batch1-redis`（`56381`），自建角色/独立库 `verify05_*`、独立 `CARGO_TARGET_DIR`、自写 harness 与合成数据（24,000 订单 / 60,000 日志 / 70 SKU / 1,920 售后），不引用 03 结论代替实测。

### 20.1 结论（先写）

| 验收项 | 结论 | 关键实测数字 |
| --- | --- | --- |
| 差异范围与工作树 | **通过** | `git diff origin/main...HEAD --stat` 仅本批 13 文件（+1088/-188，含文档）；`1753ae1..c6ab4aa` 仅 `TECH.md`、`migrations/README.md`（+11/-1），业务代码与迁移 0 变化；`1c2939c` 非祖先；`perf-batch1` clean；主工作树 `local/develop=7e16588` clean 且不含本批提交 |
| ① 订单列表去 N+1 | **通过** | 前台满页 SQL **82→6**（size100 402→6），后台满页 **102→7**（page3/size50 252→7，page240/size100 502→7），空页均 **2**；26 场景响应 JSON 与基线逐字节一致；`idx_orders_user_id_desc` 被列表（普通用户）与 COUNT 命中；0 明细/多售后/脱敏/字段顺序一致；后台无地址筛选省略 `LEFT JOIN` 等价（`order_address` 主键 1:1） |
| ② 操作日志 | **通过** | 16 场景 JSON 一致、每页 2 SQL；列表 SELECT 仅 13 列（无 `before_json/after_json/request_id/user_agent`）；动态条件与 `actor_id/actor_like` 组合等价；COUNT 实时（过滤模块插入前后 0→1）；`idx_log_created_id` 命中且旧索引保留 |
| ③ 会话 30 秒节流 | **通过** | 稳态 350+350 请求/39.03s：UPDATE 基线 350+350→HEAD **2+2（-99.43%）**，SELECT 350+350 不变，0 认证错误；恰好 30s 守护 1 行、30s-1ms 0 行；错误码与基线全一致（无新增查询/401）；撤销/停用/过期/强制改密均不 UPDATE、不延长 |
| ④ 库存余额 COUNT | **通过** | 36 组矩阵均 3 SQL；自写 ground-truth 校验 `total`/分页 SKU/`has_more`/`summary` 全一致；COUNT JOIN 按 keyword→p、category→p+c、stock→b 精确按需；非法 `stock_status` SQL=0 且同错误 |
| 迁移（空库/增量/幂等/回滚） | **通过** | 首字节 `-- no-transaction` 单语句；空库 21 条、索引 `indisvalid/indisready=t/t`；基线 19 条→24,000 订单/60,000 日志→增量 21 条数据不变、索引有效；重复 no-op；down→再 up 与真实 `sqlx::Migrator::undo(20261229100000)` 21→19（索引 null）→21（索引有效）均通过；README 21 版本与 21 up/21 down 1:1 |
| 质量门 | **通过（2 项既有失败已确认与本次无关）** | `fmt` EXIT=0；`clippy --workspace --all-targets --locked -- -D warnings` EXIT=0；顺序全量测试 **701 项：699 passed / 2 failed**；2 项在 `origin/main` 基线独立复现且报错相同（Windows `env_clear` `os error 10106`），测试文件不在本次 diff |
| 安全与风险 | **通过** | 节流不可延长已撤销会话（revoked 不 UPDATE，实测 `last_seen_at` 不变；并发窗口亦不清除 `revoked_at`）；`ANY($1)` 上限 100 且空集合早退；写放大实测日志 +19.3% WAL、订单 +12.5% WAL，本批可接受；CIC 失败处置文档已补齐并复核 |

**最终结论：通过**（首轮有条件通过；`c6ab4aa` 补齐 P2-1/P2-2 文档后复核闭环，无 P0/P1 未解决项）。

### 20.2 分项实测证据

- **差异与状态**：`HEAD=1753ae1`、`origin/main=7bff988`；`git diff origin/main...HEAD --stat` 13 文件；`git log origin/main..HEAD` 为 `33fa35b`、`1753ae1`（首轮）及 `c6ab4aa`（仅文档）；`git diff 1753ae1..c6ab4aa -- crates migrations/*.sql` 为空。
- **① 订单**：自写 harness 在独立库 `verify05_bench` 对比基线（`origin/main` 源码独立构建）与 HEAD（`target-harness-head`）：mp 满页 20 单 82→6、size100 402→6、状态筛选/第 5 页/空明细页/单明细页/用户3 均 82→6、空页 2→2；admin 默认 102→7、page3/size50 252→7、page240/size100 502→7、keyword/receiver/status/time 102→7、单行筛选 7→7、空/空白筛选 102→7、空页 2→2；26 场景响应 JSON 全等。`EXPLAIN`：用户3 列表 `Index Scan using idx_orders_user_id_desc`（无 Sort）；用户1 COUNT 走该索引 Index Only Scan；注：本合成数据中用户1 占 13,000/24,000 单且连续最新，其列表被规划器选 `orders_pkey` 倒序过滤（无 Sort），属分布选择。id=1（rejected+closed 两条售后）`has_after_sale=true`；id=74/1036 `item_count=0,total_qty=0,items=[]`；admin 地址/用户手机号脱敏（`138****3999`），mp 原手机号 `13800023992` 且无 `user` 字段；`order_address` 主键 `order_id` 1:1。
- **② 日志**：16 场景基线/HEAD 响应 JSON 全等、SQL 均 2 条；pg_stat_statements 实测列表 SELECT 13 列（`host(ip) AS ip` 保留），四个宽列未读取；`actor_like` 转义/仅 `actor_id`/数字文本/两者组合/模块/动作/结果/时间范围/保留期提示/空页/非法 result（0 SQL）全一致；COUNT 实时（`module='verify_realtime'` 插入前后 total 0→1）；`EXPLAIN` 列表命中 `idx_log_created_id`（Index Scan，无 Sort），旧 `idx_log_created/idx_log_actor/idx_log_module` 均保留。
- **③ 会话**：admin 12 场景（未知 token/新鲜/31s/29.5s/闲置31min/29min/过期/撤销 stale+revoked fresh/停用/强制改密拦截+放行）与 user 8 场景（未知/新鲜/31s/29.5s/7天到期且 last_seen 5 天前/过期/撤销/停用）实测：错误码与基线逐项一致；HEAD SQL 条数均 ≤ 基线（fresh、29.5s 由 2→1，无 UPDATE）；SQL 守护闭区间 30s 两表均 1 行、30s-1ms 0 行；稳态 350+350 请求/39.03s：基线 UPDATE 350+350、HEAD 2+2（-99.43%），SELECT 350+350 不变，0 错误；03 的 700+700→20+20 对应 10 会话（算术一致，未逐字复跑）。
- **④ 余额**：36 组（keyword 空/空格/特选/`100%`/SPU/SKU/`_`/无匹配、category 根/子/其他/不存在、stock 空/空格/all/in_stock/有货/zero_stock/zero/零库存/low_stock/low/低库存、组合与分页、非法 stock_status/ALL/page0/page_size101）均 3 SQL；自写 ground-truth SQL 校验全部 `total/ids/summary/has_more` 一致；COUNT 实测 SQL：无条件仅 `FROM sku s`，keyword 仅 `JOIN product p`，category `JOIN product p LEFT JOIN category c`，stock 仅 `LEFT JOIN inventory_balance b`，组合全加；非法 `stock_status` SQL=0，错误 JSON 与基线一致。
- **迁移**：`20261229120000/20261229120100` up 文件首字节 `-- no-transaction\n`（hex `2D2D 20 6E6F...`）、各仅 1 条 `CREATE INDEX CONCURRENTLY`，down 各 1 条 `DROP INDEX IF EXISTS`；`verify05_mig_fresh` 空库 `migrate` 21 条成功、`indisvalid/indisready=t/t`；重复执行 `installed_on/checksum` 不变；`verify05_mig_incr` 基线 19 条→灌入 24,000 订单/60,000 日志→HEAD 21 条，数据条数不变、索引有效（752kB/1872kB）；`verify05_mig_down` down 后两索引 `to_regclass` 为 null、台账 19→重跑 21 且有效；真实 `Migrator::undo(20261229100000)` 21→19（索引 null）→`run` 21（索引有效）；README 21 行与 21 up/21 down 集合相等；`sqlx-postgres 0.8.6 migrate.rs` 确认 `no_tx` 为先执行迁移 SQL、再单独 INSERT `_sqlx_migrations`（非同一事务）。
- **质量门与基线失败**：`cargo fmt --all -- --check` EXIT=0；`cargo clippy --workspace --all-targets --locked -- -D warnings` EXIT=0（私有 `target-head`）；顺序全量 `cargo test --workspace --locked --no-fail-fast -j 1 -- --test-threads=1`：699 passed / 2 failed（共 701）；两项失败 `reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`、`plt_x_production_missing_env_and_db_fails_startup` 在原始基线 `origin/main` 独立 worktree 用基线源码编译后复现，报错均为 Windows `env_clear()` 后 `os error 10106`；测试文件不在本次 diff，改动未触及启动/env 代码。并行跑全量在本机 PG 默认 `max_locks_per_transaction` 下出现 8 项无关用例 `out of shared memory`，顺序执行干净，非本次改动引入。
- **安全/写放大**：节流与撤销测试见上；批量 `ANY($1)` 由 `normalize_page` 限制 1–100，且 `mp_list_orders`/`admin_list_orders`/`load_order_list_children` 均有空结果早退（`order/service.rs` L1044/L1081、`order/admin.rs` L150），不发空集合；写放大实测（`verify05_wal_*` 库）：50k 日志插入 WAL 19.54→23.32MB（+19.3%，索引 1.55MB），20k 订单插入 WAL 14.48→16.28MB（+12.5%，索引 936kB），本批可接受；旧 `idx_log_created` 成为新复合索引前缀冗余，留待后续批次评估清理。
- **P2 文档复核（`c6ab4aa`）**：`git diff 1753ae1..c6ab4aa --stat` 仅 `TECH.md`（+8/-1）与 `migrations/README.md`（+4），无业务代码/迁移变化；`TECH.md` L67–72、`migrations/README.md` L18–21 的 `pg_index`/`pg_indexes`/`_sqlx_migrations` 核对 SQL 已在本机迁移库实际执行通过，`DROP INDEX CONCURRENTLY IF EXISTS` 在 autocommit 下语法/IF EXISTS 实测通过；证据 `C:\My_Project_Leo\TraeStage3\wt\evidence\cic-failure-drill-clean.txt` 显示 `55P03` 失败后 `public.idx_orders_user_id_desc indisvalid=f/indisready=t` 且台账 0 行→直接重跑 `42P07`→`DROP INDEX CONCURRENTLY`+`migrate` 恢复 `t/t` 并补台账；`cic-failure-drill.txt` 显示首次提交前失败无残留（0 行）→重跑成功，两种分支与文档一致；`TECH.md` L440 的 `[0, 30s)` 只提前不延长说明与 `admin_just_under_30s`（29.5s 不 UPDATE）及 `admin_stale_31s`（≥30s 才 UPDATE）实测一致。

### 20.3 缺陷、观察与风险分级

- **P0**：无。
- **P1**：无。
- **P2-1（已关闭，文档缺口）**：首轮 `TECH.md` L64 与 `migrations/README.md` L17 仅写 `-- no-transaction`/单语句/`down` 约定，未写 `CREATE INDEX CONCURRENTLY` 失败残留无效索引与台账不一致处置。复现：检索两文档无 `indisvalid|INVALID|无效索引|失败残留`。关闭：`c6ab4aa` 在 `TECH.md` L67–72、`migrations/README.md` L18–21 补齐 `indisvalid=false`、`42P07`、`pg_index`/`pg_indexes`/`_sqlx_migrations` 核对 SQL、autocommit `DROP INDEX CONCURRENTLY IF EXISTS` 与三类台账不一致处置；本复核已执行文档 SQL 并核对两份 CIC 演练证据，准确可执行。
- **P2-2（已关闭，低风险行为说明）**：首轮未在文档量化 30 秒节流使后台闲置失效最多提前 `<30s`（只提前不延长；复现：`last_seen_at=now-29.5s` 请求成功且不 UPDATE，若随即停止则失效时刻为 `last_seen+30min`）。关闭：`c6ab4aa` 在 `TECH.md` L440 明确偏差范围 `[0, 30s)`、只提前不延长、`expires_at`/`revoked_at` 不变，与本复核实测一致。
- **观察（非缺陷，不阻断）**：① 写放大与旧 `idx_log_created` 冗余（实测 +19.3% WAL，见 20.2）；② 本机并行全量测试触发 `max_locks_per_transaction`（顺序 699/2，非本次引入）；③ 两项既有 Windows `env_clear` 测试失败在基线复现，Linux CI 未验证；④ 03 的“临时 ARM64 补丁 701/701”未在分支内，不独立复现。

### 20.4 未测项（单列，不计为通过）

- **Linux CI 未执行**：仅确认 `.github/workflows/ci.yml` 为 ubuntu-latest 配置，未实际在 Linux CI 运行测试；两项 Windows `env_clear` 失败在 Linux 上是否复现/是否通过未验证，不推断。
- **03 临时补丁 701/701 未复现**：补丁未提交到分支；本复核仅验证未打补丁的 699 passed / 2 failed。
- **03 精确 81 场景 / 10 会话 20+20 未逐字复现**：本复核以自建 78 场景（26+16+36）0 差异与 1 会话稳态 2+2（-99.43%）实测；10 会话 20+20 仅算术一致。
- **生产级负载与并发写入下 CIC 未验证**：迁移验证在隔离空载容器完成，未做高并发写入/长事务压力下的 `CREATE INDEX CONCURRENTLY` 与失败残留演练；CIC 演练证据引用 03 的隔离库记录并核对 SQL/分支，未重跑全部演练。
- **生产部署/回滚未做**：未部署、未推送、未建 PR；生产配置、迁移窗口与真实回滚流程须另行审批。

### 20.5 证据路径与复现命令

- **本复核独立证据目录**：`C:\My_Project_Leo\TraeStage3\wt\verify-05\`（工作树外，私有 `target-head`/`target-harness-head`/`target-harness-base`；独立库 `verify05_head2`、`verify05_bench`、`verify05_mig_fresh/incr/down`、`verify05_wal_*`；自写 `harness\src\main.rs`、`seed.sql`）。
  - 订单/日志/余额对比：`head-orders.json`、`base-orders.json`（26 场景 0 差异）；`head-logs-after-rt.json`、`base-logs.json`（16 场景 0 差异）；`head-balances.json`、`base-balances.json`（36 场景 0 差异且 ground-truth 全真）。
  - 会话：`head-sessions.json`、`base-sessions.json`（admin/user 用例、30s 守护、稳态）。
  - 质量门：`head-clippy.log`（EXIT=0）、`head-test-seq.log`（699/2）、`base-payment-test.log`、`base-platform-test.log`（基线复现）。
- **CIC 演练证据（03 产出，本复核核对）**：`C:\My_Project_Leo\TraeStage3\wt\evidence\cic-failure-drill-clean.txt`、`cic-failure-drill.txt`；本复核另在 `verify05_mig_fresh` 执行文档 SQL 片段及 `DROP INDEX CONCURRENTLY IF EXISTS public.verify05_nonexistent_index;` 成功（NOTICE skipping）。
- **复现命令摘要**：
```powershell
# 差异与文档补全范围
git diff origin/main...HEAD --stat
git diff 1753ae1..c6ab4aa --stat
# 独立库/私有构建（在 C:\My_Project_Leo\TraeStage3\wt\perf-batch1，环境需 LLVM clang 在 PATH）
$env:CARGO_TARGET_DIR='C:\My_Project_Leo\TraeStage3\wt\verify-05\target-head'
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
$env:TEST_DATABASE_URL='postgres://verify05:verify05@127.0.0.1:55441/verify05_head2'
cargo test --workspace --locked --no-fail-fast -j 1 -- --test-threads=1
# harness（独立库 verify05_bench）
$env:VERIFY_DB_URL='postgres://verify05:verify05@127.0.0.1:55441/verify05_bench'
C:\My_Project_Leo\TraeStage3\wt\verify-05\target-harness-head\debug\verify05-harness.exe orders
C:\My_Project_Leo\TraeStage3\wt\verify-05\target-harness-head\debug\verify05-harness.exe logs
C:\My_Project_Leo\TraeStage3\wt\verify-05\target-harness-head\debug\verify05-harness.exe balances
C:\My_Project_Leo\TraeStage3\wt\verify-05\target-harness-head\debug\verify05-harness.exe sessions
```
- **交付**：本节仅修改 `QUALITY.md` 并在本分支本地提交；不修改业务代码与迁移、不推送、不建 PR。

## 21 2026-12-30 性能优化第二批 2-6 素材选择器瘦身（D7-A）独立验收（基线 `origin/main` `234b71d`；待验 HEAD `8ee00d3`；独立容器/独立库/独立构建/自写探针）

> 验收角色：05 独立质量与安全。未改业务代码、未改 TECH/PROGRESS、未推送、未合并 `local/develop`。本节全部结论均来自本轮独立实测，不引用 03/04 的自检结论代替实测；与本包文档的原始证据对账差异见 D-2-6-QA-01。

### 21.1 结论

- **通过（代码与前端），附 1 项低危文档缺陷 D-2-6-QA-01（不阻断代码行为，须更正 `TECH.md` §10.5.1 缩略图开表 7 行数值后合并）**。无高/中危缺陷、无安全或契约破坏、无默认路径字节变化。
- **范围**：`git log origin/main..HEAD` 共 3 个提交（`814f6ba` 后端+测试、`e72cad9` TECH/PROGRESS、`8ee00d3` 前端）；`git diff origin/main...HEAD --stat` 仅 7 个文件（`PROGRESS.md`、`TECH.md`、`admin-web/src/api/types.ts`、`admin-web/src/components/assets/AssetPickerDialog.vue`、`crates/api/src/asset/admin.rs`、`crates/api/tests/picker_compact_tests.rs`（新增）、`crates/domain/src/asset.rs`），无夹带；未改 `migrations/`、`crates/infra/`、其它页面与 `admin.rs` 之外的 handler；`crates/infra/src/asset/service.rs` 的 `picker` 查询/校验原样未动。
- **默认路径**：`origin/main` 独立构建 vs HEAD 独立构建，在同一隔离库、同一数据集、同一参数下 4 组（数据集 A/B × 缩略图关/开）共 **120/120** 个响应体文件（`default`、`default_gzip_hdr`、`compact_false`）SHA-256 与字节数完全一致；`compact` 缺省与 `compact=false` 逐字节相等。
- **`compact=true` 契约**：顶层 10 键键名与顺序不变；`items` 11 键（缩略图关）/12 键（命中缩略图）；`selected` 与默认数组完全相等（关 6 键/开 7 键）；除 `items` 外顶层字段一致；`items` 公共键值逐项一致；`thumbnail_url` 关闭时键不存在；`unselectable_reason` 为 `null` 时键位保留；`mode=single` 同样满足。
- **错误与校验**：9 类错误 × 缺省/`false`/`true` × 基线与改后共 6 份响应 SHA-256 全部一致（9/9 × 4 组 = 36/36）；`compact` 只接受小写 `true`/`false`，`1`/`TRUE`/`True`/空串/`0`/`False`/`yes`/`%20true` 均 400 固定文本；未认证 401 三种取值一致。
- **前端**：两处 `assetApi.picker` 均传 `compact: true`，`AssetPickerQuery` 增加可选 `compact?: boolean`；实测 `apiRequest` 序列化为 `...&compact=true`（小写、逗号保留）；独立检索弹窗未读取任何被裁字段（`size_warning` 仅在 `handleUploaded` 读取上传详情 `AssetDetail`；`group_id` 仅作筛选查询参数）。
- **字节收益**：数据集 A 缩略图关表 10 行与 03 报告逐行一致（`size=24` `13,784→6,714`、`size=10` `5,811/6,722/7,463→2,870/3,781/4,522`、`size=1+selected_ids` `878/1,614/2,347→589/1,325/2,058`）；缩略图开表仅 sel=0 行一致，sel>0 的 7 行 `TECH.md` 数值错误（与其自有原始快照及本复核实测均不符，见 D-2-6-QA-01）。本机未开 gzip，仓库无网关配置，压缩后收益记未验证。
- **质量门**：`cargo fmt --all -- --check` EXIT=0；`cargo clippy --workspace --all-targets --locked -- -D warnings` EXIT=0；全量测试 **706 通过 / 2 失败**（单元 150/0，集成 556/2；新增 `asset::admin::tests` 3/3、`picker_compact_tests` 4/4 全过；2 失败为既有 Windows `env_clear` 用例，照实列于 21.4）；前端 `vue-tsc --noEmit` EXIT=0、`vitest run admin-web/src` 21 文件 **137/137** 通过、`vite build` EXIT=0、改动的 2 个前端文件 `eslint` EXIT=0。
- **磁盘**：开始前 C 盘可用 51,875,422,208 字节（48.31 GiB）≥15 GB；前端复用工作树既有 `node_modules`，未新装依赖；后端为排除 03 构建产物影响另建私有 target 独立编译基线与改后（测试期间磁盘始终充足，无环境中断）。
- **推送与 PR 条件**：代码层具备本地提交/推送/建 PR 条件；因分支内 `TECH.md` 有 D-2-6-QA-01 低危文档数据错误，建议由 03 更正后再合并（不构成代码阻断）。本轮未推送、未建 PR。

### 21.2 分级缺陷与观察项

- **D-2-6-QA-01（低危，文档数据错误，非阻断代码）**：`TECH.md` §10.5.1「缩略图开关命中」表 10 行中 7 行（`size=10 sel=5/9`、`size=24 sel=5/9`、`size=1+selected_ids sel=1/5/9`）的默认字节、`compact=true` 字节与降幅与本复核实测及 03 自有原始快照 `C:\My_Project_Leo\TraeStage3\wt\evidence-2-6\snap-after-thumb-final\measurements.json` 均不一致（表格数值整体偏小；「减少字节」列与实测差值一致为 2941/7070/289）。实测正确值：`size=10 sel5` `9,922→6,981`（29.64%）、`size=10 sel9` `11,516→8,575`（25.54%）、`size=24 sel5` `20,882→13,812`（33.86%）、`size=24 sel9` `22,630→15,560`（31.24%）、`size=1 sel1` `1,304→1,015`（22.16%）、`size=1 sel5` `2,894→2,605`（9.99%）、`size=1 sel9` `4,480→4,191`（6.45%）；03 表格误写为 `9,058/10,027/20,018/21,055/1,083/2,016/2,931` → `6,117/7,086/12,948/13,985/794/1,727/2,642`。仅文档数值错误，不影响接口行为、默认路径或 `compact` 契约；缩略图关表 10 行与缩略图开 sel=0 行（`7,944→5,003`、`18,904→11,834`）与实测一致。**复现**：`evidence-qa-2-6\comparison-report.json` 的 `A-thumb-on` 场景与 `reconcile-03-raw.json`（03 原始快照 SHA 与本复核实测 30/30 一致）。**处置建议**：03 更正该表 7 行数值与降幅后随 PR 合并。
- **O-2-6-QA-01（观察，前端类型冗余）**：`admin-web/src/api/types.ts` 的 `PickerItem extends AssetItem` 仍把被裁字段（`group_id/group_name/object_key/mime/ref_count/uploaded_by/size_warning/created_at/updated_at/deleted_at/deleted_by`）声明为必填，而 `compact=true` 响应实际不含这些键；弹窗代码未读取（见 21.3 第 5 条），无运行时影响。后续若其他页面复用 `PickerItem` 读取被裁字段会产生 `undefined`，建议后续收敛类型（非本包必须）。
- **O-2-6-QA-02（观察，键相对位置）**：`compact=true` 且命中缩略图时，`thumbnail_url` 位于 `items` 键序末尾（`unselectable_reason` 之后），而默认路径位于 `url` 之后；键名与值与默认一致，`TECH.md` §10.5 约定为「11 键 + 额外 `thumbnail_url`」未规定其相对位置，仓库测试也只断言键集合。属已记录契约内的实现选择，不视为缺陷。
- **O-2-6-QA-03（观察，非法 `compact` 与业务错误组合的优先级）**：`compact=1&selected_ids=<不存在>` 在改后返回 400（Axum `Query` 反序列化先于 handler 业务校验），基线因忽略未知参数返回 404；这是新增参数解析的预期行为，错误文本稳定为 86 字节 `Failed to deserialize query string: compact: provided string was not \`true\` or \`false\``。

### 21.3 独立实测证据

1. **隔离环境**：自建容器 `qa26-pg`（`postgres:17.12`，`127.0.0.1:55444`，`max_locks_per_transaction=256`、`max_connections=300`）、`qa26-redis`（`redis:7-alpine`，`127.0.0.1:56384`）；库 `hope_qa26_api` 用基线 `migrate.exe` 执行 21 条迁移、运行账号 `hope_app` 仅 DML；库 `hope_qa26_test` 供全量集成测试。基线源码用 `git archive 234b71d` 导出后以私有 `CARGO_TARGET_DIR` 编译 `shop-api.exe`/`migrate.exe`，改后用 HEAD `8ee00d3` 同法独立编译（两份二进制字节大小不同：33,058,816 vs 33,070,592）。
2. **数据集**：数据集 A = 与 03 零代码基线同规格的确定性合成数据（230 active + 10 deleted，id 1–240，固定名称/时间/URL），用于与 03 绝对字节对账；数据集 B = 验收方自造（40 active + 5 deleted，id 501–545，不同名称长度/中文名/尺寸/时间/分组，含超长分组名与边界尺寸），用于排除对单一数据集过拟合。`selected_ids` 池取 `created_at DESC, id DESC LIMIT 9`（与 03 同口径）。
3. **默认路径逐字节对比**（`qa_measure.py` 以 `http.client.putrequest(..., skip_accept_encoding=True)` 关自动编码，每变体请求两次确认确定性；`qa_compare.py` 比对）：
   - 4 组（`A-thumb-off`、`A-thumb-on`、`B-thumb-off`、`B-thumb-on`）× 10 场景（`size=10/24 × sel 0/5/9`、`size=1+selected_ids × sel 1/5/9`、无参数默认）× 3 变体（`default`、`default_gzip_hdr`、`compact_false`）= **120/120 文件 SHA-256 与字节数一致**；每组 `default == compact_false`（基线与改后）全部成立；基线对未知参数 `compact=true/false` 与缺省也逐字节一致。
   - 响应头：`Content-Type: application/json`、`Content-Length` 与字节数相等、无 `Content-Encoding`、无 `Transfer-Encoding`；基线/改后一致。关键 SHA-256 前缀（`size=24 sel=0` 默认）：A 关 `53c1ccb1a83d685d`、A 开 `909e91230d3e0773`、B 关 `2ea896b2ae3f43d8`、B 开 `ff1a08cd001551ae`，基线=改后。
4. **`compact=true` 契约**：40 个场景×组全部通过（`comparison-report.json` 各场景 `compact_contract_ok=true`）——顶层键序严格为 `mode, limit, selected_count, limit_reached, items, selected, total, page, size, has_more`；`items` 键序严格为 `id, name, url, ext, bytes, width, height, status, selected, selectable, unselectable_reason`（命中缩略图时末尾追加 `thumbnail_url`）；关闭缩略图时 `items` 恒 11 键且无 `thumbnail_url`、`selected` 恒 6 键；开启时 `items` 恒 12 键（全部条目命中）、`selected` 7 键；`selected` 数组与默认解析结果相等；除 `items` 外顶层字段逐项相等；`items` 公共键逐项相等（0 处不一致）；`size=24&selected_ids=<9 个>` 下 `unselectable_reason` 为 `null` 的 9 项键位保留、为 `"已达上限"` 的 15 项值正确；`mode=single`（`compact=true`，2,868 B）同样 11 键、`selected` 与默认相等。
5. **错误与校验矩阵**（A/B × 缩略图关/开 四组均一致）：
   - 9 类错误：404 `ASSET_NOT_FOUND`（`selected_ids=999999999`，65 B）、409 `ASSET_DELETED`（`selected_ids=<软删 id>`，57 B）、`limit=0`/`limit=51`（400 `VALIDATION_ERROR`，75 B）、`size=0`/`size=101`（400，81 B）、`page=0`（400，76 B）、`mode=bad`（400，89 B）、`SELECTION_LIMIT`（`limit=2&selected_ids=3 个`，400，98 B）。每组每类 6 份响应（基线/改后 × 缺省/false/true）SHA-256 全等，状态码与 `code` 全部符合预期（**36/36**）。
   - `compact` 解析（改后，`size=10`/`selected_ids=999999999`/`limit=0` 三种基参）：`compact=true` 与小写 `false` 正常；`1`、`TRUE`、`True`、空串、`0`、`False`、`yes`、`%20true` 全部 400 `text/plain; charset=utf-8` 86 字节同一文本（`Failed to deserialize query string: compact: provided string was not \`true\` or \`false\``）；未认证三种取值均 401 同一 66 字节响应；`mode=single` 200 且缺省/false 与基线逐字节一致。
   - 鉴权边界未变：`picker` 仍先 `principal.require(PERM_ASSET_READ)`，未认证 401；`compact` 不改变权限判定。
6. **前端**：独立 grep 确认 `admin-web/src/components/assets/AssetPickerDialog.vue` 仅两处调用 `assetApi.picker`（`loadPicker` 第 104–114 行、`confirmSelection` 第 309–316 行）均带 `compact: true`；无其他页面/组件调用 picker。弹窗读取字段仅 `id/name/url/ext/bytes/width/height/status/selected/selectable/unselectable_reason` 与 `thumbnail_url`（经 `assetThumbSrc`=`thumbnail_url || url`）；全部被裁字段中仅 `size_warning` 出现在 `handleUploaded`（第 293 行，来自上传完成 `AssetDetail`，不是 picker 响应）；`group_id` 仅用于 `loadPicker` 查询参数。类型 `AssetPickerQuery`（第 825–837 行）新增 `compact?: boolean`。序列化实测：`tsx` 调真实 `apiRequest` 拦截 `fetch`，输出 `/admin/assets/picker?mode=multiple&limit=9&selected_ids=1,2,3,4,5&page=1&size=10&compact=true` 与 `...&page=1&size=1&compact=true`。
7. **字节收益对账**：数据集 A（缩略图关）与 `TECH.md` §10.5.1 表逐行一致：无参数/`size=24 sel0` 13,784→6,714（-51.29%）、`size=10 sel0/5/9` 5,811/6,722/7,463 → 2,870/3,781/4,522、`size=24 sel5/9` 14,695/15,590 → 7,625/8,520、`size=1 sel1/5/9` 878/1,614/2,347 → 589/1,325/2,058；节省字节只随 `size` 变化（每项约 294 B；`size=10` 省 2,941、`size=24` 省 7,070、`size=1` 省 289），与 `sel` 无关。数据集 B 同样：`size=10` 省 2,975、`size=24` 省 7,110、`size=1` 省 281（不同名称长度导致绝对值不同，规律一致）。缩略图开：sel=0 行 `7,944→5,003`、`18,904→11,834` 一致，sel>0 差异见 D-2-6-QA-01。与 03 原始快照对账：`default/compact_false/compact_true` × 10 场景 × 缩略图关/开共 **60/60 SHA-256 一致**（`reconcile-03-raw.json`）。
8. **gzip / 网关**：带 `Accept-Encoding: gzip` 请求（默认与 `compact=true`）响应均无 `Content-Encoding`，传输字节与 JSON 原始字节相等（如 13,784 B、6,714 B）；`crates/` 无 `CompressionLayer`；`cargo tree -p shop-api -i tower-http -e features --locked` 实测 `tower-http` 仅由 `reqwest` `follow-redirect` 引入（特性仅 `follow-redirect`/`futures-util`/`tower`，无任何 compression 特性）；`git ls-files` 无 Caddyfile/Nginx/Traefik 等网关配置。**压缩后收益未验证**（须线上网关实测）。
9. **质量门明细**（证据 `evidence-qa-2-6\logs\`）：
   - `fmt.log`：`cargo fmt --all -- --check` EXIT=0。
   - `clippy.log`：`cargo clippy --workspace --all-targets --locked -- -D warnings` EXIT=0（`Finished dev profile`，0 warning）。
   - `cargo-test.log`：`cargo test --workspace --locked --no-fail-fast -- --test-threads=4`（`TEST_DATABASE_URL`/`DATABASE_URL`/`MIGRATION_DATABASE_URL` 指向 `hope_qa26_test`）EXIT=101；按二进制汇总 **单元 150 通过/0 失败、集成 556 通过/2 失败、doc 0，合计 706 通过/2 失败**；新增 `asset::admin::tests` 3 项与 `picker_compact_tests` 4 项全部通过，`asset_tests` 37/37 通过。
   - 2 个失败（既有 Windows 环境用例，文件不在本包 diff 内，未打临时补丁掩盖）：① `reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`（`crates/api/tests/payment_recovery_tests.rs:1325`，CLI 子进程 `env_clear()` 后连库 `os error 10106 无法加载或初始化请求的服务提供程序`）；② `plt_x_production_missing_env_and_db_fails_startup`（`crates/api/tests/platform_tests.rs:1957`，子进程 stderr `Os { code: 10106 }`）。
   - 前端：`fe-vue-tsc.log` EXIT=0；`fe-vitest-admin.log` 21 个测试文件 / 137 用例通过；`fe-build-admin.log` EXIT=0（仅既有 >500 kB chunk 告警）；`fe-eslint.log` 两改动文件 EXIT=0；`fe-serialize-probe.log` 见上。
10. **交付**：本节仅修改 `QUALITY.md` 并在本分支本地提交；不修改业务代码/测试/文档其它条目，不推送、不建 PR。

### 21.4 未测项与边界（不记为通过）

- **压缩后收益未验证**：本机后端无 gzip/zstd 压缩层、仓库无网关配置、未接触生产 Caddy/Nginx；仅确认本机直连响应无压缩、`Accept-Encoding: gzip` 下传输字节=原始字节，gzip 后相对收益须在真实网关环境实测。
- **e2e / 浏览器交互未运行**：仓库 `e2e/` 需要运行中的完整后端、DB 与浏览器环境，本轮未起；前端仅做类型检查、既有 137 项单测、构建、eslint 与真实 `apiRequest` 序列化探针；弹窗在真实浏览器中配合 `compact=true` 的端到端点击/翻页/确认流程未做浏览器级实测。
- **真实 OSS / 缩略图链路未验证**：缩略图开场景通过环境变量 `ASSET_URL_NORMALIZE_ENABLED=true`+`ASSET_URL_NORMALIZE_PERCENT=100`+`OSS_THUMBNAIL_ENABLED=true`（`OSS_PUBLIC_BASE_URL=https://rust-b2c.oss-cn-beijing.aliyuncs.com`）在本地生成映射，未访问真实 OSS/CDN，未验证图片实际可加载。
- **生产部署/回滚/合并未做**：未推送、未建 PR、未合并 `local/develop`；生产配置、网关压缩策略与发布流程须另行审批与验证。
- **高并发/压测未做**：本轮仅单请求确定性字节测量，不是性能压测（吞吐/P95/P99/长稳不在本包范围）。
- **其他页面复用 `PickerItem` 读被裁字段的场景未验证**：独立检索当前仅 `AssetPickerDialog.vue` 调用 picker；未来新增调用方须遵守 `compact` 字段白名单或关闭 `compact`（见 O-2-6-QA-01）。
- **基线测试未重跑**：2 个 Windows 既有失败仅核对失败文件不在本包 diff、失败原因为 `env_clear` 子进程 Winsock 10106，未在 `origin/main` 上重跑测试复现（第一批已登记同两项失败）。

### 21.5 证据路径与复现命令

- **独立证据目录（工作树外，不入库）**：`C:\My_Project_Leo\TraeStage3\wt\evidence-qa-2-6\`
  - 探针与脚本：`seed_dataset_a.sql`、`seed_dataset_b.sql`、`qa_measure.py`、`qa_compare.py`、`invoke_measure.ps1`、`fe_serialize_probe.mts`。
  - 原始响应：`snap\A-baseline-off`、`A-after-off`、`A-baseline-on`、`A-after-on`、`B-baseline-off`、`B-after-off`、`B-baseline-on`、`B-after-on`（各含 `.bin` 快照与 `manifest.json`）。
  - 汇总：`comparison-report.json`、`reconcile-03-raw.json`；日志：`logs\build-baseline.log`、`build-after.log`、`fmt.log`、`clippy.log`、`cargo-test.log`、`cargo-test.exit.txt`、`fe-vue-tsc.log`、`fe-vitest-admin.log`、`fe-build-admin.log`、`fe-eslint.log`、`fe-serialize-probe.log`、`*-19086/19087.out/err/measure.log`。
- **复现命令摘要**（PowerShell，工作树外脚本目录）：
```powershell
# 隔离库（独立于 03 的 perf26 容器）
docker run -d --name qa26-pg -e POSTGRES_PASSWORD=qa26pass -e POSTGRES_DB=hope_qa26 -p 127.0.0.1:55444:5432 postgres:17.12 -c max_locks_per_transaction=256 -c max_connections=300
$env:MIGRATION_DATABASE_URL='postgres://postgres:qa26pass@127.0.0.1:55444/hope_qa26_api'
& 'C:\My_Project_Leo\TraeStage3\wt\target-qa-2-6-base\debug\migrate.exe'
Get-Content -Raw -Encoding UTF8 .\seed_dataset_a.sql | docker exec -i qa26-pg psql -U postgres -d hope_qa26_api -v ON_ERROR_STOP=1
# 基线 vs 改后 抓快照（缩略图关 19086 / 开 19087 加 -ThumbOn）
.\invoke_measure.ps1 -Exe '...\target-qa-2-6-base\debug\shop-api.exe' -Port 19086 -Label baseline -Out ...\snap\A-baseline-off
.\invoke_measure.ps1 -Exe '...\target-qa-2-6-after\debug\shop-api.exe' -Port 19086 -Label after -Out ...\snap\A-after-off
python qa_compare.py
# 质量门（在 C:\My_Project_Leo\TraeStage3\wt\perf-2-6）
$env:TEST_DATABASE_URL='postgres://postgres:qa26pass@127.0.0.1:55444/hope_qa26_test'
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked --no-fail-fast -- --test-threads=4
node node_modules/vue-tsc/bin/vue-tsc.js --noEmit -p admin-web/tsconfig.json
node node_modules/vitest/vitest.mjs run admin-web/src
cd admin-web; node ..\node_modules\vite\bin\vite.js build
```
- **清理**：验收结束后删除本轮私有 `wt\target-qa-2-6-base`、`wt\target-qa-2-6-after`、`wt\qa-2-6-baseline-src` 及自建 `qa26-pg`/`qa26-redis` 容器；证据目录与工作树 `QUALITY.md` 提交保留。

## 22 2026-12-30 性能优化第二批 2-1 独立复核（库存流水排序 + summary 缓存 + 两条索引；基线 `origin/main` `e4d1a569`；被复核 HEAD `8c1f68e`，分支 `perf/2-1-inventory-ledger`，工作树 `C:\My_Project_Leo\TraeStage3\wt\perf-2-1`）

> 本节为**独立复核**：不采信 03 自检数字；自建隔离 PostgreSQL 17.12 容器（`rev21-pg`，端口 55444）、自建非超管账号（`rev_migrator` 迁移 / `rev_app` 运行）、自造数据集、自写 harness（工作树外独立 crate，path 依赖被复核 `crates/infra`）。全程只读被复核工作树（`CARGO_TARGET_DIR` 指向工作树外），未改业务代码、未推送、未合并、未触碰 `local/develop` 与其他工作树；仅按要求向本文件追加本节。D1-A / D3-A 已批准，排序变化按新排序语义与 ground truth 判定，不按"与旧版逐字节相等"判缺陷。

### 22.1 结论（先写）

**有条件通过（Conditional Pass）**：7 项范围核对、2 项正确性、6 项缓存语义、索引命中与收益、迁移与回滚、质量门、安全与边界全部实测完成，**未发现 P0**；发现 **1 项 P1（潜在，auto 稳态未复现）** 与 **4 项 P2**，另有 3 项观察。功能与数据正确性、缓存语义、迁移/回滚、门禁均达标；建议在开 PR 前处理 P2-1（新增测试的未文档化环境前置依赖）并在 TECH 中补记 P1 的触发条件与最坏值。

### 22.2 分项实测证据

#### 22.2.1 范围核对（7/7 通过）

| 项 | 实测 |
|---|---|
| diff 文件数 | `git diff origin/main...HEAD` = **10 个**：`PROGRESS.md`、`TECH.md`、`crates/api/tests/inventory_tests.rs`、`crates/infra/src/inventory/balance.rs`、`crates/infra/src/inventory/service.rs`、4 个迁移文件（`20261229120200` / `20261229120300` 的 up+down）、`migrations/README.md`；无夹带 |
| 提交链 | `origin/main..HEAD` = 7 个提交，全部为 2-1 相关；`HEAD..origin/main` = 6 个提交（2-6 已合并，本分支落后）；merge-base `234b71d` |
| 工作树/推送 | `git status --porcelain` 为空（干净）；无 upstream；`refs/remotes` 中无 `perf/2-1` 远端引用（**未推送**） |
| 迁移版本号唯一 | 23 个 up 文件前缀无重复；`20261229120200` / `20261229120300` 在 `origin/main` 不存在（新增） |
| README 与磁盘 | README 登记行 **23**、去重版本号 **23**；磁盘 **23 up + 23 down**（23 对 23） |
| up/down 形态 | 两个 up 文件首字节均为 `-- no-transaction`（逐字节校验），单文件单条 DDL；两个 down 文件为单条 `DROP INDEX CONCURRENTLY IF EXISTS ...`，**无** `-- no-transaction` 头 |
| 旧索引未被删 | 全量迁移后 `inventory_ledger` 上 **8 个索引**（6 旧 + 2 新）：`inventory_ledger_pkey`、`uk_inventory_ledger_idem`、`idx_ledger_sku_created`、`idx_ledger_doc`、`idx_ledger_created`、`idx_inventory_ledger_biz_time` + `idx_inventory_ledger_created_id`、`idx_inventory_ledger_sku_created_id`，全部 `indisvalid=indisready=true` |

#### 22.2.2 正确性（自造数据集；53 场景 + 58 项检查，**0 失败**）

自造 91 行流水（86 行在保留期内、5 行在 cutoff 前 1µs 被排除），刻意构造：同一微秒 30 行 + 12 行（后者时间戳老 1µs 但 id 更大）、id 与 created_at 跨组反向（最新一组用低 id 段 `800000–800019`）、cutoff 精确边界与 cutoff-1µs、`sku_id=999999` 悬空（LEFT JOIN 产生 NULL 的 `sku_code`/`product_name`/`spec_text`）、`doc_no` 含 `%` `_` `!` 元字符、8 种 `biz_type` 全覆盖、`operator_id` 为 NULL、软删除 sku/商品。

- 排序、`total`、`has_more`、`page`/`page_size` 回显、`retention_notice`、17 个字段逐字段与**自写 ground-truth SQL**（单层直接 JOIN，非延迟关联）完全一致；53 个场景含默认 1–5 页与越界页、`page_size` 1/20/100、sku 过滤（含空集与悬空 sku）、8 个 biz_type 各 2 页、空白 biz_type、9 种 `doc_no`（含 `REV%`/`REV_`/`REV!`/`REV%%DOC4`/`REV__DOC5`/`REV!!DOC6`/`REV%_DOC7`/`REV!%DOC8`）、from/to 6 种边界（含 `from=cutoff`、`from=cutoff-1µs`、`to=cutoff`、`to=cutoff-1µs`）、三条件组合、`to` 早于 cutoff 的空集。
- 分页无重无漏：`page_size` = 1/3/7/20/100 五种全量走页，收集到的 id 序列与一次性 ground-truth 全序**逐元素相等**，无重复；同微秒组内顺序与独立 `ORDER BY id DESC` 一致（确认采用 `created_at DESC, id DESC` 而非旧的 `id DESC`）。
- 排序变化按预期：新序首 10 为 `[800019 … 800010]`，旧序（`id DESC`）首 10 为 `[900111 … 900102]`，`differs=true`；新旧差异来自分组间 id/时间戳反向，判定为**预期行为**。
- 校验：`biz_type=bogus` → `field=Some("biz_type")`；`page=0` → `field=Some("page")`；`page_size=101` → `field=Some("page_size")`，均被拒绝。

#### 22.2.3 缓存语义（6/6 通过）

- **恰好 10s 过期 / TTL 内滞后**：首次 `list_balances` 后直接改库（`on_hand +500`、新增 1 个 sku 与余额行）；轮询（150ms）观测到 summary 切换时刻 **10.054s**（区间 [9.9, 10.6] 内），且 **9.5s 时仍为旧值**；TTL 后 summary = ground truth `(6, 860, 10, 850, 1, 0, 10)`。
- **items / total 实时**：整个 TTL 窗口内 `items[sku1].on_hand=550`、`total` 由 5 变 6，**未出现滞后**。
- **并发冷启动只回源一次**：全新 service 实例 + `pg_stat_statements_reset()` 后 32 个并发请求，`SUM(COALESCE(b.on_hand,0))` 语句 `calls = 1`，32 份 summary 完全一致。
- **回源失败不供旧值**：用 RLS 策略函数按 `current_query()` 精确只让 summary 语句 `RAISE EXCEPTION`（items/COUNT 不受影响）——①缓存新鲜时命中**成功**（证明命中路径不回源）；②冷启动 → `Err(kind=Internal, "数据库操作失败")`；③TTL 过期后 → `Err`，**未返回旧值**；④恢复后首次调用即拿到新鲜 summary 且等于 ground truth。
- **多筛选共享同一 summary**：5 组不同筛选（`in_stock`/`low_stock`/`zero_stock`/两个 keyword）在同一 slot 内返回完全相同的 summary；summary 与筛选无关（全局口径），与 ground truth 一致。
- **流水 `total`/items 实时**：插入 1 行后 `total` 立即 86 → 87。

#### 22.2.4 索引命中与收益（sqlx 稳态，`plan_cache_mode=auto`，auto_explain 采真实服务语句）

数据集（自造，与 03 不同）：**1,000,000 行**、40 个 sku、热点 `sku_id=8` 共 25,000 行、`created_at` 覆盖 2025-01-29 ~ 2026-12-24（全部在保留期内）、堆约 149MB、关系总计 512.7MB；`VACUUM (ANALYZE)` 后测量。

**计划命中（`auto` 稳态，每场景 25 次真实服务调用后取最后一次计划）**

| 场景 | 内层计划 | 索引 | Sort | Heap Fetches | 计划类型 |
|---|---|---|---|---|---|
| `default_first_page` | Index Only Scan | `idx_inventory_ledger_created_id`（新） | 仅外层 20 行 quicksort 28kB | 0 | custom |
| `default_deep_200k` / `500k` | Index Only Scan | 新 `created_id` | 仅外层 | 0 | custom |
| `sku_filter_first` | Index Only Scan | `idx_inventory_ledger_sku_created_id`（新） | 仅外层 | 0 | custom |
| `sku_filter_deep`（offset 9980） | Index Only Scan | 新 `sku_created_id` | 仅外层 | 0 | custom |
| `biz_type_initial_deep`（offset 50000） | Index Scan + `Filter: biz_type`，`Rows Removed by Filter: 350,141` | 旧 `idx_ledger_created` | 内层 Incremental Sort（1564 组）+ 外层 | — | custom |
| `from_to_14d_first` / `deep` | Index Only Scan | 新 `created_id` | 仅外层 | 0 | custom |
| `doc_no_filter` | Index Scan + `Filter: like_escape(...)`，`Rows Removed by Filter: 999,980` | 旧 `idx_ledger_created` | 外层 | — | generic |
| 对应 COUNT | sku 过滤 COUNT = Index Only Scan on **新** `sku_created_id`（`Buffers: shared hit=224`，25,000 行，Heap Fetches 0）；默认 COUNT = 旧 `idx_ledger_created`（Parallel Index Only Scan）；biz_type COUNT = `idx_inventory_ledger_biz_time`；from_to COUNT = 旧 `idx_ledger_created` | | | | 全部 generic |

**`force_generic_plan` 复核**：所有 SELECT/COUNT 均转为 generic；新索引在 generic 下**仍命中**于 `default_*`、`sku_filter_*`、`from_to_*` 的 SELECT，以及默认 COUNT。**未出现"generic 下新索引不命中"**。

**计时（服务端 `Execution Time` 中位数，ms；A = 删除两条新索引，B = 有新索引；ABBA 四轮）**

| 场景 | A1 | A2 | B1 | B2 | B + `force_generic_plan` |
|---|---|---|---|---|---|
| `default_first_page` | 0.071 | 0.078 | 0.071 | 0.088 | **64.351** |
| `default_deep_200k` | 31.034 | 33.207 | 10.986 | 9.740 | 75.640 |
| `default_deep_500k` | 146.041 | 150.128 | 27.062 | 25.485 | 92.320 |
| `sku_filter_first` | 0.119 | 0.158 | 0.070 | 0.100 | 0.095 |
| `sku_filter_deep` | 36.094 | 36.638 | **0.564** | **0.552** | 0.575 |
| `biz_type_initial_deep` | 39.557 | 40.411 | 40.200 | 39.872 | 39.744 |
| `from_to_14d_first` | 0.081 | 0.128 | 0.077 | 0.057 | 0.106 |
| `from_to_14d_deep` | 1.535 | 1.546 | 0.924 | 0.569 | 1.193 |
| `doc_no_filter` | 487.151 | 491.741 | 482.396 | 503.509 | 493.140 |

结论：`sku_filter_deep` 约 **64×** 提升（36.1 → 0.56ms），默认深页 200k/500k 约 **2.8×/5.4×**；`biz_type`、时间窗、`doc_no`、各首页**无回归**（差异在 ±3% 内）。

**共享语句混合负载**：同一条 sqlx 预处理语句交替执行首页与 offset=200000 深页各 30 次，两种参数下**均保持 custom 计划且均命中新索引**（无 generic/custom 冲突）。

#### 22.2.5 迁移与回滚（全部以非超管 `rev_migrator`（`rolsuper=f`）执行）

- **空库全量**：3 个隔离库各 23 条台账、全部 `success=true`；仅使用 `MIGRATION_DATABASE_URL`（`DATABASE_URL` 指向错误口令仍成功）。
- **幂等**：重跑 `migrate` 无变更，台账 23、两条新索引 OID 不变。
- **增量**：22→23 仅应用 `20261229120300`；21→23 应用两条；台账 23/23、索引齐全。
- **down（`25001`）**：`Migrator::undo(target=20261229120100)` 报 `DROP INDEX CONCURRENTLY cannot run inside a transaction block`（25001），台账 23、两条索引**完好**；显式 `BEGIN; DROP INDEX CONCURRENTLY ...; COMMIT;` 同样 25001 且索引保留。
- **autocommit down 后台账陷阱（已复现）**：`psql -f down.sql`（autocommit）删除索引成功，台账仍 23 且含 `20261229120300`；此时重跑 `migrate` **退出码 0 却静默不重建索引**。
- **runbook 可执行性**：按 TECH §3.1 顺序（先 autocommit down → 确认索引已删 → 再删台账行 → 重跑 migrate）**恢复成功**，索引 `valid+ready` 且 `pg_get_indexdef` 正确；**顺序颠倒**（索引仍在时先删台账行）实测报 `42P07`，`migrate` 退出 1，并留下"台账 22 + 索引仍在"的中间态——文档已警告，实测确认成立。
- **CIC 耗时（1M 行）**：`20261229120200` = 0.371s，`20261229120300` = 0.679s（台账 `execution_time`）。

#### 22.2.6 质量门独立复跑（隔离库 `rev21_it`）

- `cargo fmt --all -- --check` → **EXIT 0**（1.69s）
- `cargo clippy --workspace --all-targets --locked -- -D warnings` → **EXIT 0**（43.86s）
- `cargo test --workspace --locked --offline --no-fail-fast -- --test-threads=4` → **707 passed / 3 failed**（170.9s）
  - 失败 1：`inventory_tests::perf_batch2_tests::perf21_ledger_same_microsecond_order_and_ground_truth_across_pages` —— `42P01 relation "public.pg_stat_statements" does not exist`（详见 P2-1）
  - 失败 2/3：`payment_recovery_tests::reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`、`platform_tests::plt_x_production_missing_env_and_db_fails_startup` —— 均为 **Windows `env_clear`/Winsock `os error 10106`**
- **基线对照**（`git archive origin/main e4d1a569` 独立副本、独立库 `rev21_base`）：`inventory_tests` 32 passed / 0 failed（无 `perf21_*` 用例）、`payment_recovery_tests` 10/1、`platform_tests` 44/1，**两个失败与本分支完全同名同因**。在测试库补 `CREATE EXTENSION pg_stat_statements` 后，本分支 `inventory_tests` **36/36 通过**。因此"仅剩基线那 2 个 Windows `env_clear` 失败"**成立**（前提是测试库装有该扩展）。

#### 22.2.7 安全与边界

- **逐对象鉴权**：`list_ledger` / `list_balances` 处理器均 `principal.require(PERM_INVENTORY_READ)`，本批未改动（不在 diff 内）。
- **SQL 参数化**：`push_ledger_filters` / `push_balance_where` 的全部用户输入（`sku_id`、`biz_type`、`doc_no`、`keyword`、`from`/`to`、`LIMIT`/`OFFSET`）均走 `push_bind`；唯一字符串拼接为常量 `ESCAPE '!'`；LIKE 元字符 `%` `_` `!` 已转义（实测 8 种元字符组合全部正确）。
- **缓存污染**：summary 为全局口径、与筛选无关；`InventoryService` 在 `AppState::new` 中单例创建，缓存为进程级单槽；实测 5 组筛选共享同一 slot 且等于全局 ground truth，无跨筛选污染；本库无多租户维度，不存在跨租户污染面。
- **敏感日志**：diff 未新增任何日志语句；改动路径上仅保留既有 `tracing::error!(error = %err, "database error")`。
- **panic 面**：`SummaryCache` 的 `slot` 为 `std::sync::Mutex` + `expect("summary cache mutex poisoned")`（见 P2-3）；刷新锁为 `tokio::Mutex`，仅在回源期间持有。

### 22.3 缺陷、观察与风险分级

**P0：无。**

**P1（潜在风险，`plan_cache_mode=auto` 稳态未复现）— 延迟关联在 generic plan 下外层回表退化为全表 Hash Join**

- 现象：`force_generic_plan` 下默认（无筛选）流水 SELECT 的计划变为 `Sort → Hash Left Join → Seq Scan on inventory_ledger l (actual rows=1000000)` + `Index Only Scan on idx_inventory_ledger_created_id`；因 generic 无法估计 `LIMIT/OFFSET` 的页大小，内层子查询估计行数失真，外层回表被规划为整表扫描 + 哈希。
- 实测最坏值：首页 **0.071ms（custom）→ 64.351ms（generic）**，约 900×；深页 200k 10.986 → 75.640ms、500k 27.062 → 92.320ms。
- 与改前形态对比（自建等价单层 SQL，`force_generic_plan`）：改前首页 **0.183ms**（`Limit → Nested Loop → Index Scan Backward on inventory_ledger_pkey`，无排序、无全表扫描），改后 64.351ms。**即在 generic 计划下本批对"默认首页"是显著劣化**。
- 未复现的证据：`auto` 稳态下每场景 25 次、以及"首页 + 深页共享同一条 sqlx 语句"混合负载 60 次，**全部保持 custom**；generic 成本（约 3.0 万）高于观测到的最大 custom 成本（offset 500k 时 2.27 万），翻转条件未满足。
- 触发条件（推算）：`choose_custom_plan` 以 `total_custom_cost / num_custom_plans` 与 generic 成本比较，需长期以极深页为主（1M 行下 offset 约 ≥68 万）才可能翻转；且 sqlx 语句缓存按连接独立，池内各连接状态可能不一致。
- 建议（不在本轮修复）：在 TECH 中记录该 generic 计划形态与最坏值；评估对默认流水查询设置 `force_custom_plan`、或让内层子查询在 generic 下仍可给出小行数估计、或为该语句单独使用短连接。

**P2-1 — 新增集成测试硬依赖 `pg_stat_statements`，属未文档化环境前置**

- `crates/api/tests/inventory_tests.rs:2126-2138` 直接 `SELECT ... FROM public.pg_stat_statements` 并断言命中延迟关联 SQL。测试库未装扩展时以 `42P01` 失败（本复核首轮实测）。
- 同时需要服务端 `shared_preload_libraries` 含 `pg_stat_statements`（否则视图为空、`sql_matches >= 1` 仍会失败）。
- 该依赖既不在 `migrations/` 中，也未写入测试前置说明；CI/新环境按现有文档准备测试库会稳定失败。补 `CREATE EXTENSION pg_stat_statements` 后 36/36 通过（已实测）。

**P2-2 — summary 回源期间等待者持有池连接（连接占用放大）**

- `list_balances` 先 `pool.acquire()`，再 `summary_cache.get_or_load(...)`；`refresh_lock` 为 tokio 互斥，回源期间所有并发请求在**已持有池连接**的状态下排队。若回源变慢（大 sku 表/锁等待），会按并发数放大连接占用并可能拖慢其它接口。建议回源使用独立短连接，或在取连接前先做缓存判定。

**P2-3 — `SummaryCache::slot` 使用 `std::sync::Mutex` + `expect("summary cache mutex poisoned")`**

- 临界区虽短（仅 Option 读写/clone，不跨 await），但一旦在临界区内发生 panic（如 OOM），后续**所有**余额请求都会 panic 而非降级。建议改为 `unwrap_or_else(|e| e.into_inner())` 或记录告警后继续。

**P2-4 — "零回表 / `Heap Fetches: 0`" 的表述需限定条件**

- 本复核在**刚 `VACUUM` 且无写入**的静态表上测得全部 Index Only Scan 的 `Heap Fetches: 0`。生产持续写入下，近期修改页的可见性映射未置位，`Heap Fetches` 必然 > 0，收益应按"稳定页零回表 + 热点页少量回表"表述。

**观察（不判缺陷）**

1. **索引体积与写入成本**：1M 行、堆约 149MB 下，两条新索引在"数据装载后 CIC 重建"为 **31.5MB + 40.6MB = 72.1MB（≈堆的 48%）**；与 03 文档 30–45MB 估算量级一致。注：在**空表**上先建索引再批量灌数（本复核首轮即此路径）时实测为 56.4MB + 72.7MB，约 1.8×，说明索引体积对"建索引时机"敏感。
2. **索引冗余**：`idx_inventory_ledger_created_id (created_at DESC, id DESC)` 是旧 `idx_ledger_created (created_at DESC)` 的超集；本批按要求不删旧索引，后续可评估合并以回收写入与空间成本。
3. **分支落后基线**：`HEAD..origin/main` = 6 个提交（2-6 已合并）。三点点 diff 干净，但开 PR 前需 rebase 或 merge。

### 22.4 未测项（单列，不计为通过）

- 未做并发/吞吐压测：无并发上限、吞吐、P95/P99 目标与停止条件（本轮仅单语句服务端 `Execution Time` 中位数），不构成压测结论。
- 未验证多连接池下各连接 plan cache 状态差异（sqlx 语句缓存按连接独立）。
- 未扫描 >1M 行或更大 offset 下的 generic/custom 翻转阈值，仅按成本推算。
- 未验证前端/小程序端（本批无前端改动）、Redis、OSS 路径。
- 未在 Windows 以外平台复跑；两个 `env_clear` 失败仅按基线对照判定为环境既有问题。
- 未采信、未复现 03 文档中的具体毫秒数字；本节所有数字均为自建隔离库/自造数据集独立实测。

### 22.5 证据路径与复现命令

- **本复核证据目录**：`C:\My_Project_Leo\TraeStage3\wt\evidence\rev-2-1\`（工作树外）
  - `harness\src\main.rs`、`harness\Cargo.toml`（自写独立 harness：correctness / cache / seedbench / bench / mig / migrun）
  - `analyze-plans.ps1`（auto_explain 计划块解析）
  - `logs\correctness.log`、`logs\cache.log`、`logs\seedbench.log`
  - `logs\plan-auto-withidx.log`、`logs\pglog-plan-auto-withidx.txt`、`logs\plan-analysis-auto-withidx.txt`
  - `logs\plan-forcegeneric.log`、`logs\pglog-forcegeneric-tail.txt`、`logs\plan-analysis-forcegeneric2.txt`
  - `logs\time-A1.log`、`time-A2.log`、`time-B1.log`、`time-B2.log`、`time-B-forcegeneric.log`
  - `logs\mig-undo.log`、`logs\test-branch.log`、`logs\test-rerun3.log`、`logs\test-baseline3.log`
  - `baseline\`（`git archive origin/main` 独立副本）、`migrations21\`、`migrations22\`（增量迁移目录）
- **隔离环境**：容器 `rev21-pg`（postgres:17.12，端口 55444，`shared_preload_libraries=pg_stat_statements`，`shared_buffers=256MB`，`work_mem=4MB`，`track_io_timing=on`）、`rev21-redis`（端口 56384）；库 `rev21_it` / `rev21_harness` / `rev21_bench` / `rev21_mig` / `rev21_inc` / `rev21_inc21` / `rev21_base`；账号 `rev_migrator`（非超管，迁移）、`rev_app`（仅 DML，运行）。
- **复现命令摘要**：
```powershell
# 范围
git -C C:\My_Project_Leo\TraeStage3\wt\perf-2-1 diff --name-status origin/main...HEAD
# 门禁（工作树外 target；本机需 LLVM clang 在 PATH）
$env:Path = "$env:USERPROFILE\.cargo\bin;C:\My_Project_Leo\TraeStage3\llvm\SourceDir\LLVM\bin;$env:Path"
$env:CARGO_TARGET_DIR='C:\My_Project_Leo\TraeStage3\wt\target-rev-2-1'
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
$env:APP_ENV='test'
$env:TEST_DATABASE_URL='postgres://postgres:revpass@127.0.0.1:55444/rev21_it'   # 需已 CREATE EXTENSION pg_stat_statements
cargo test --workspace --locked --offline --no-fail-fast -- --test-threads=4
# harness（正确性 / 缓存 / 迁移 / 计划与计时）
$h='C:\My_Project_Leo\TraeStage3\wt\target-rev-2-1-harness\debug\rev21.exe'
& $h correctness 'postgres://rev_migrator:revmig@127.0.0.1:55444/rev21_harness' 'postgres://rev_app:revapp@127.0.0.1:55444/rev21_harness'
& $h cache        'postgres://rev_migrator:revmig@127.0.0.1:55444/rev21_harness' 'postgres://rev_app:revapp@127.0.0.1:55444/rev21_harness'
& $h seedbench    'postgres://rev_migrator:revmig@127.0.0.1:55444/rev21_bench'
& $h bench 'postgres://rev_app:revapp@127.0.0.1:55444/rev21_bench' plan auto 8
& $h bench 'postgres://rev_app:revapp@127.0.0.1:55444/rev21_bench' time auto 8
& $h bench 'postgres://rev_app:revapp@127.0.0.1:55444/rev21_bench' time force_generic_plan 8
& $h mig    'postgres://rev_migrator:revmig@127.0.0.1:55444/rev21_mig' 'C:\My_Project_Leo\TraeStage3\wt\perf-2-1\migrations' 20261229120100
```
- **交付**：本节仅向本工作树 `QUALITY.md` 追加章节；未修改业务代码与迁移、未推送、未合并、未建 PR。

## 23 2026-12-30 性能优化第二批 2-1 整改定向复验（被复核 HEAD `dc0039a` = 代码 `dfaca83` + 文档 `dc0039a`；分支 `perf/2-1-inventory-ledger`；工作树 `C:\My_Project_Leo\TraeStage3\wt\perf-2-1`；**§22 为上一轮独立复核，§23 为本轮**）

> 本轮为**定向复验**：对 03 声称的 P1 / P2-1 / P2-2 / P2-3 四项整改逐项自测，不采信其结论。沿用上一轮自建隔离环境（容器 `rev21-pg` PG 17.12 端口 55444、`rev21-redis`；非超管 `rev_migrator` / `rev_app`；库 `rev21_harness` / `rev21_bench`（1,000,000 行、40 sku、热点 `sku_id=8` 25,000 行）/ `rev21_it` / `rev21_noext`；自写 harness 在工作树外独立编译）。全程只读被复核工作树（`CARGO_TARGET_DIR` 指向工作树外），未改业务代码、未推送、未合并、未触碰 `local/develop` 与其他工作树；仅按要求在 §22 之后追加本节。分支落后 `origin/main` 6 个提交，按指示本轮不处理。

### 23.1 结论（先写）

**通过（Pass）**：四项整改**全部独立复验成立**；**无 P0、无 P1**；上一轮 4 项 P2 全部关闭；本轮新增 **1 项 P2（残留风险，仅非默认配置）** 与 2 项观察。门禁 `fmt` / `clippy -D warnings` 全过，全量测试 **712 通过 / 2 失败**，与基线那 2 个 Windows `env_clear` 失败完全一致；`git diff origin/main...HEAD` 仍只含本批 10 个文件。

### 23.2 逐项复验

#### 23.2.1 P1（分页 SELECT 改 `.persistent(false)`）— 已修复，默认 `auto` 下成立

- **代码事实**：`crates/infra/src/inventory/balance.rs:350-355` 对延迟关联分页 SELECT 调用 `.persistent(false)`；流水 `COUNT(*)`（`build_query_scalar()`，第 316-320 行）未加该调用，保持默认语句缓存。
- **不再缓存 generic**：真实服务 9 场景 × 25 次调用后，`pg_prepared_statements` 中**不存在**任何含 `AS page` 的业务语句（仅命中我自己的诊断查询），而 `SELECT COUNT(*) FROM inventory_ledger%` 形状的缓存语句为 **5 条** → 证明分页 SELECT 走未命名语句、不落缓存，**COUNT 仍缓存**。
- **默认 `auto` 下每次都是 custom plan**（auto_explain 采真实服务语句，每场景取最后一次计划）：

| 场景 | 内层计划 | 新索引 | Sort | Heap Fetches | 计划类型 |
|---|---|---|---|---|---|
| `default_first_page` | Index Only Scan `idx_inventory_ledger_created_id`（actual rows=20） | 是 | 仅外层 20 行 quicksort 28kB | 0 | **custom** |
| `default_deep_200k` / `500k` | 同上（actual rows=200,020 / 500,020） | 是 | 仅外层 | 0 | **custom** |
| `sku_filter_first` | Index Only Scan `idx_inventory_ledger_sku_created_id` | 是 | 仅外层 | 0 | **custom** |
| `sku_filter_deep`（offset 9,980） | 同上（actual rows=10,000） | 是 | 仅外层 | 0 | **custom** |
| `biz_type_initial_deep` | 旧索引 + 内层 Incremental Sort（1564 组，26kB 内存） | 否 | 2 个，均内存 | — | **custom** |
| `from_to_14d_first` / `deep` | Index Only Scan 新 `created_id` | 是 | 仅外层 | 0 | **custom** |
| `doc_no_filter` | 旧 `idx_ledger_created` + `like_escape` 过滤 | 否 | 2 个，均内存 | — | **custom**（上一轮为 generic） |
| 9 个场景的 COUNT | 全部 generic、全部命中对应索引（默认/sku/时间窗命中新索引）、无 Sort | | | 0 | generic |

- **无全表扫、无磁盘外排**：全部分析段中 `Seq Scan on inventory_ledger` 出现 **0 次**（仅 `sku` 40 行、`product` 1 行的小表 Seq Scan）；`external`/`Disk` 外排 **0 次**，所有 Sort Method 均为 quicksort（≤28kB，Incremental Sort 25–26kB）。
- **额外 Parse/Describe 与规划开销（同一条实际发出 SQL，`persistent(true)` vs `persistent(false)` 各 30 次取 p50）**：`default_first_page` 0.873 → 0.968ms（Δ **+0.096ms**）；`sku_filter_first` 0.948 → 0.826ms（Δ −0.121ms）；`sku_filter_deep` 2.262 → 1.249ms（Δ −1.013ms）；`default_deep_200k` 9.664 → 8.964ms（Δ −0.700ms）；`default_deep_500k` 21.890 → 21.302ms（Δ −0.588ms）；`biz_type_initial_deep` 40.977 → 40.414ms；`from_to_14d_first` 1.049 → 1.714ms（Δ +0.665ms）；`from_to_14d_deep` 1.273 → 1.426ms（Δ +0.153ms）；`doc_no_filter` 510.487 → 505.887ms。服务端 `Planning Time` 单次采样 0.145–1.512ms。**Δ 全部落在 ±1.1ms 内且多数为负**（未命名路径未更慢），与 03 所称 0.18–0.60ms 量级一致，**判定可接受**。
- **客户端参考延迟**（真实 `list_ledger`，含 COUNT + 网络，30 次 p50/p95）：`sku_filter_first` 4.798 / 7.490ms、`sku_filter_deep` 5.638 / 7.843ms、`from_to_14d_first` 4.826 / 12.559ms、`from_to_14d_deep` 4.494 / 5.931ms；`default_first_page` 44.436 / 109.019ms、`default_deep_200k` 51.423 / 85.886ms、`default_deep_500k` 64.626 / 108.210ms、`biz_type_initial_deep` 49.121 / 91.466ms、`doc_no_filter` 417.034 / 504.258ms。**默认/深页/doc_no 的客户端耗时由实时 COUNT 主导**（1M 行 COUNT 约 40ms、ILIKE COUNT 约 400ms），非分页 SELECT 回归；与 03 所称"客户端 p50 5–6ms"仅在 sku/时间窗场景一致。
- **COUNT 无退化**：9 个场景 COUNT 计划与上一轮一致（默认走旧 `idx_ledger_created` 的 Parallel Index Only Scan、sku 走新 `idx_inventory_ledger_sku_created_id` 的 Index Only Scan、biz_type 走 `idx_inventory_ledger_biz_time`），无 Sort，缓存语句数 5。
- **`TECH.md` 文档**：`TECH.md:265` 已写明 `.persistent(false)` 走未命名语句且不写入 `cache_statement`、默认 `auto` 下每次按绑定参数生成 custom plan，并写明**消除"持久语句切换并缓存 generic 计划后退化到全表 Seq Scan（最坏 64–95ms）或 Bitmap 全扫"的风险**；`TECH.md:269` 另述 `auto` 的成本比较切换条件。本轮实测 64.351 / 75.640 / 92.320ms（上一轮 `force_generic_plan` 下首页/200k/500k）落在文档 64–95ms 区间内。**触发条件与最坏值均已写清**（注：文档区间 64–95ms 比"约 64–70ms"更宽，实测 500k 深页为 92.3ms，以文档区间为准）。

#### 23.2.2 P2-1（测试硬依赖 `pg_stat_statements`）— 已修复

- 代码：`crates/api/tests/inventory_tests.rs:1759-1772` 新增 `pg_stat_statements_qualified_view()`（查 `pg_catalog.pg_extension` 并返回带双引号 schema 限定的视图名，避免测试 schema 的 `search_path` 误判）；`:2165-2185` 改为 `if let Some(view) = ... { 断言 } else { eprintln!("SKIP ...") }`。
- **未装扩展的独立库**（`rev21_noext`，`pg_extension` 中 `pg_stat_statements` 计数 = 0）：`inventory_tests` **37 passed / 0 failed**，退出码 0，输出含 `SKIP pg_stat_statements SQL assertion in perf21_ledger_same_microsecond_order_and_ground_truth_across_pages: pg_stat_statements extension is not installed`，**无 `42P01`**。
- **装扩展的库**（`rev21_it`）：同套件 **37 passed / 0 failed**，**无 SKIP 输出**（断言真正执行），且该库 `pg_stat_statements` 中匹配延迟关联内外层结构的语句 **38 条** → `sql_matches >= 1` 确实成立。

#### 23.2.3 P2-2（回源期间不占用池连接）— 已修复（行为可观测部分）

- 代码：`balance.rs:233-242` 在 COUNT/items 完成后 `drop(conn)`，再进入 `summary_cache.get_or_load(...)`；loader 内 `self.pool.acquire()` 临时取连接回源。等待单飞锁的请求不再持有连接。
- **可观测验证**（`pg_stat_activity` 10ms 采样峰值 + `pg_stat_statements` 回源计数 + 池 `size/num_idle`，32 并发）：

| 场景 | 结果 | 峰值后端数 | summary 回源次数 | 池 size/idle |
|---|---|---|---|---|
| `max_connections=1` 冷缓存 | **32/32 成功，0.08s** | 1 | **1** | 1 / 1 |
| `max_connections=1` 热缓存 | 32/32 成功，0.10s | 1 | **0** | 1 / 1 |
| `max_connections=4` 冷缓存 | 32/32 成功，0.08s | 4 | **1** | 4 / 4 |

  → **极窄池（1 连接）并发 32 不死锁**（若等待者仍持连接，单连接会被等待者占住而回源者取不到连接 → 必超时）；热缓存命中 **0 次回源**；单飞仍为 1 次；无连接泄漏（`num_idle == size`）。
- 缓存语义端到端回归（连接释放改动后重跑）：TTL 切换 **10.047s**、9.5s 仍滞后、items/total 全程实时、TTL 后等于 ground truth、5 组筛选共享单槽、32 并发单飞 **1 次**、新鲜命中在 summary 语句被注入失败时仍成功返回缓存、冷启动与过期回源失败均返回 `Err(Internal)` **不供旧值**、恢复后即拿到新鲜值、流水 `total` 实时 86 → 87；**failures=0**。

#### 23.2.4 P2-3（毒锁恢复）— 已修复

- 代码：`balance.rs:61` 与 `:66` 均改为 `self.slot.lock().unwrap_or_else(|e| e.into_inner())`（不再 `expect("...poisoned")`）。
- **两条单测确实在跑且通过**（`cargo test -p shop-infra --lib`，78 passed / 0 failed）：
  - `perf21_summary_cache_poisoned_slot_loads_hits_errors_and_recovers` — 毒锁后冷回源成功写槽、TTL 内命中直接返回且**不调用 loader、不 panic**、过期后 loader 失败返回 `Err`（**不供旧值**）、下次成功回源恢复。
  - `perf21_summary_cache_poisoned_slot_recovers_preexisting_cached_value` — 毒锁后槽内原有值经 `into_inner` 仍可在 TTL 内读出。
  - 另有 `perf21_summary_cache_loader_pool_acquire_error_not_cached_and_recovers`（回源取连接失败不写缓存且可恢复）同批通过。

#### 23.2.5 回归与范围

- **正确性对拍**：自造 91 行（86 可见）数据集、**53 场景 + 58 项检查、0 失败**（排序/`total`/`has_more`/`page`/`page_size`/`retention_notice`/17 字段与自写 ground truth 逐字段一致；5 种 `page_size` 全量走页无重无漏；同微秒组内顺序等于 `id DESC`；`biz_type`/`page`/`page_size` 校验仍拒绝）。
- **`fmt`**：`cargo fmt --all -- --check` → **EXIT 0**（1.55s）。**`clippy`**：`cargo clippy --workspace --all-targets --locked -- -D warnings` → **EXIT 0**（26.33s）。
- **全量测试**（隔离库 `rev21_it`）：**712 passed / 2 failed**（159.93s），与 03 报告一致；2 个失败为 `payment_recovery_tests::reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid` 与 `platform_tests::plt_x_production_missing_env_and_db_fails_startup`，均 `os error 10106`（Windows `env_clear`/Winsock），上一轮已与 `origin/main e4d1a569` 独立副本对照确认同名同因。
- **范围**：`git diff origin/main...HEAD` 仍为 **10 个文件**（`PROGRESS.md`、`TECH.md`、`crates/api/tests/inventory_tests.rs`、`crates/infra/src/inventory/balance.rs`、`crates/infra/src/inventory/service.rs`、4 个迁移文件、`migrations/README.md`）；`git status` 仅 ` M QUALITY.md`（本节与 §22 未提交）；`ahead=9 / behind=6`；无远端引用（未推送）。

### 23.3 缺陷、观察与风险分级

**P0：无。P1：无（上一轮 P1 已在默认 `auto` 下消除并复验）。上一轮 P2-1/P2-2/P2-3 全部关闭。**

**P2（本轮新增，残留风险，仅非默认配置）— `.persistent(false)` 不能防御显式 `plan_cache_mode = force_generic_plan`**

- 现象：在会话/库/角色级显式设置 `plan_cache_mode = force_generic_plan`（**非默认**）时，未命名语句同样会被强制规划为 generic plan（`plan_cache_mode` 对未命名语句同样生效），默认（无筛选）流水 SELECT 再次退化为 `Seq Scan on inventory_ledger (cost=0.00..28182.00 rows=1000000, actual rows=1000000)` + Hash Join。
- 实测：`default_first_page` / `default_deep_200k` / `default_deep_500k` 三个场景出现全表扫；客户端 p50 由 `auto` 的 44.436 / 51.423 / 64.626ms 升至 **98.051 / 106.211 / 118.085ms**（含 COUNT）；`sku_filter_*`、`from_to_*` 不受影响（4.5–5.4ms）。
- 结论：整改达成"默认 `auto` 下不再缓存 generic plan"的目标；但 `TECH.md:265` 的表述"消除…退化到全表 Seq Scan（最坏 64–95ms）"仅覆盖**缓存 generic** 路径，未覆盖显式 `force_generic_plan` 路径。建议在 TECH 补一句"若运维在库/角色级设置 `force_generic_plan`，该退化仍会出现"，并考虑在部署基线中明确禁止对该库设置该 GUC。

**观察（不判缺陷）**

1. `biz_type_initial_deep` 与 `doc_no_filter` 仍不走两条新索引（与上一轮一致），分别依赖旧索引 + 内层内存 Incremental Sort / 全表过滤；本批不要求其命中新索引，实测未出现回归。
2. 客户端 p50 在默认/深页/`doc_no` 场景由实时 `COUNT(*)` 主导（1M 行 COUNT ~40ms、ILIKE COUNT ~400ms）；评估分页 SELECT 收益时应以服务端 `Execution Time` 为口径，避免把 COUNT 波动误读为 SELECT 回归。

### 23.4 未验证项（单列，不计为通过）

- **未做连接 acquire 计数直接插桩**：P2-2 的"热命中不额外取连接"由代码事实（`drop(conn)` 后再进缓存）+ 行为证据（`max_connections=1` 冷/热均 32/32 成功、0.08–0.10s、热命中 0 回源、峰值后端数 1、`num_idle == size`）间接证明；未在不改被复核代码的前提下拿到逐次 acquire 计数。
- 未复现 03 的"25 场景三方对拍（改前二进制 vs 改后 JSON）0 差异"；本轮以自写 ground truth 的 53 场景 / 58 项检查 0 失败作为独立正确性证据。
- 未做并发/吞吐压测（无并发上限、吞吐、P95/P99 目标与停止条件）；客户端 p50/p95 仅作参考。
- 未验证多连接池下各连接状态差异；未扫描 >1M 行或更大 offset；未验证前端/小程序/Redis/OSS 路径；未在非 Windows 平台复跑。
- 未处理分支落后 `origin/main` 6 个提交（按指示由 06 在开 PR 前整合）。

### 23.5 证据路径与复现命令

- **本轮证据**（`C:\My_Project_Leo\TraeStage3\wt\evidence\rev-2-1\`，工作树外）：
  - `logs\r2-correctness.log`（53 场景 / 58 检查 / 0 失败）、`logs\r2-cache.log`（缓存语义回归，failures=0）、`logs\r2-conn.log`（连接占用三场景）
  - `logs\r2-plan.log`、`logs\r2-pglog-tail.txt`、`logs\r2-plan-analysis.txt`（`auto` 稳态计划）
  - `logs\r2-pglog-fg-tail.txt`、`logs\r2-plan-fg-analysis.txt`（`force_generic_plan` 残留风险）
  - `logs\r2-time.log`（客户端 p50/p95 + 缓存语句数）、`logs\r2-overhead.log`（persistent vs 未命名开销）
  - `logs\r2-test-noext.log`（未装扩展 37/0 + SKIP）、`logs\r2-test-ext.log`（装扩展 37/0 无 SKIP）、`logs\r2-infra-unit.log`（毒锁单测）、`logs\r2-test-full.log`（712/2）
  - `analyze-plans2.ps1`（`REV22MARK` 版计划解析）、`harness\src\main.rs`（新增 `conn` / `bench2` 子命令）
- **复现命令摘要**：
```powershell
$env:Path = "$env:USERPROFILE\.cargo\bin;C:\My_Project_Leo\TraeStage3\llvm\SourceDir\LLVM\bin;$env:Path"
$env:CARGO_TARGET_DIR='C:\My_Project_Leo\TraeStage3\wt\target-rev-2-1'
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
$env:APP_ENV='test'
$env:TEST_DATABASE_URL='postgres://postgres:revpass@127.0.0.1:55444/rev21_it'        # 装扩展
cargo test --workspace --locked --offline --no-fail-fast -- --test-threads=4
$env:TEST_DATABASE_URL='postgres://postgres:revpass@127.0.0.1:55444/rev21_noext'     # 不装扩展
cargo test -p shop-api --locked --offline --test inventory_tests -- --nocapture
cargo test -p shop-infra --locked --offline --lib -- --nocapture
$h='C:\My_Project_Leo\TraeStage3\wt\target-rev-2-1-harness\debug\rev21.exe'
& $h correctness 'postgres://rev_migrator:revmig@127.0.0.1:55444/rev21_harness' 'postgres://rev_app:revapp@127.0.0.1:55444/rev21_harness'
& $h cache        'postgres://rev_migrator:revmig@127.0.0.1:55444/rev21_harness' 'postgres://rev_app:revapp@127.0.0.1:55444/rev21_harness'
& $h conn         'postgres://rev_migrator:revmig@127.0.0.1:55444/rev21_harness' 'postgres://rev_app:revapp@127.0.0.1:55444/rev21_harness'
& $h bench2 'postgres://rev_app:revapp@127.0.0.1:55444/rev21_bench' plan auto 8
& $h bench2 'postgres://rev_app:revapp@127.0.0.1:55444/rev21_bench' time auto 8
& $h bench2 'postgres://rev_app:revapp@127.0.0.1:55444/rev21_bench' overhead auto 8
& $h bench2 'postgres://rev_app:revapp@127.0.0.1:55444/rev21_bench' plan force_generic_plan 8
```
- **交付**：本节仅在 §22 之后向本工作树 `QUALITY.md` 追加章节；未修改业务代码与迁移、未推送、未合并、未建 PR。

## 24 2026-12-30 性能优化第二批 2-2 登录保护独立验收（基线 `origin/main` `61455ed`；被验 HEAD `a9aeeec` = 代码 `251bfff` + 文档 `a9aeeec`；分支 `perf/2-2-login-guard`；工作树 `C:\My_Project_Leo\TraeStage3\wt\perf-2-2`）

> 本节为**独立验收**：不采信 03 的自检数字，全部自测。测试源为自建探针 `qa22_probe_tests.rs`（baseline/after 通用）与 `qa22_gate_tests.rs`（after 专用），不复用 2-2 自带的 `login_guard_tests.rs`。被审工作树**未做任何修改**；编译与测试在 `git archive`/本地克隆出的**逐字节副本**上进行（副本 tree hash 与工作树 HEAD 一致），target 目录与证据均在工作树之外。环境：主机 `HOPERIGHT` / `hoperight\leooo`，20 逻辑核，隔离库 `perf22-pg`（PostgreSQL 17.12，127.0.0.1:55445）中的自建库 `qa22_it`（本包）与 `qa22_base`（基线），全部为合成数据；测试连接池 `max_connections=5`、`acquire_timeout=3s`（与 `TestEnv` 一致）。

### 24.1 结论（先写）

**有条件通过（Conditional Pass）**：无 P0；**1 项 P1**（429 在事务一查库之后判定，泄露账号存在与状态，与"429 在查库前判定、不泄露账号是否存在"的验收要求不符）；3 项 P2；3 项观察。质量门全过（fmt / clippy / 全量 727 通过 2 失败，失败逐名一致）；契约与审计写入与基线 **13/13 场景 0 差异**；两阶段正确性、Argon2 移出事务与不持锁、429 不计数不写审计、各路径名额归还均**独立证实**。

**是否具备推送与 PR 条件：否。** 存在 P1-1，建议先修复并复验后再推送/开 PR。

### 24.2 对象与范围核对

| 项 | 实测 |
| --- | --- |
| 主机 / 用户 | `HOPERIGHT` / `hoperight\leooo` |
| 工作树 | `wt\perf-2-2`，`git status --porcelain` 为空（clean） |
| 分支 / HEAD | `perf/2-2-login-guard` / `a9aeeec`；`origin/main..HEAD` = 2 提交（`251bfff` 代码、`a9aeeec` 文档） |
| 基线 | `origin/main` = `61455ed` |
| 远端引用 | `refs/remotes` 仅 `origin/HEAD`、`origin/main`；无本分支远端引用（未推送） |
| `local/develop` | `7e16588`，未变 |
| 其它工作树 | `perf-2-1` `7396aa8`、`perf-2-6` `8dbbab0`、`perf-batch1` `f9cea0d`、主仓 `7e16588`，全部 clean |

范围（`git diff origin/main...HEAD --stat`，7 文件，与要求一致）：`Cargo.toml`（workspace tokio 加 `sync`，+1）、`crates/infra/src/settings/login_guard.rs`（新，139）、`crates/infra/src/settings/mod.rs`（+1）、`crates/infra/src/settings/service.rs`（+109/-28）、`crates/api/tests/login_guard_tests.rs`（新，387）、`TECH.md`（+35）、`PROGRESS.md`（+45）。

**独立复核（逐文件 SHA256 对比基线副本与 HEAD 副本）**：仅新增 `login_guard.rs`、`login_guard_tests.rs`；内容变化仅 `Cargo.toml`、`settings/mod.rs`、`settings/service.rs`、`TECH.md`、`PROGRESS.md`。`Cargo.lock`、23 个迁移文件、`PROJECT.md`、`PRODUCT.md`、`QUALITY.md`、`crates/api/tests/settings_tests.rs`（既有断言）**全部逐字节相同**；无 2-1/2-6 文件改动。

### 24.3 逐项实测

#### 24.3.1 要求 1：两阶段正确性

| 场景 | 实测 | 结论 |
| --- | --- | --- |
| 8 并发错误密码（m=4096/t=1，隔离 429） | 401×4 + 423×4，`failed_count=5`，已锁定，`auth.lock=1`，`auth.login_fail=8`，`auth.login_success=0`，`sessions=0`，429=0，500=0；p50 97.43ms | 恰好累加到 5 并锁定，**无丢失更新** |
| 8 并发错误密码（m=19456/t=2 生产参数） | 401×4 + 423×4，`failed_count=5`，`auth.lock=1`，`auth.login_fail=8`，429=0，500=0；p50 591.81ms | 同上 |
| 8 并发错误密码可重复性（生产参数，20 轮＝两次独立运行各 10 轮） | **19/20 轮**恰好 `failed_count=5` 且锁定；1 轮为 401×4 + 429×4，`failed_count=4` 未锁定 | 正确性成立，但**边界非 100% 稳定**（见 P2-1） |
| 锁定未到期 + 正确密码 | 423 `ACCOUNT_LOCKED`，`field=phone`，`details.locked_until` + `remaining_seconds=899`，文案"账号已锁定，请稍后再试"；`failed_count` 保持 5，无会话，`auth.login_success=0`，`auth.login_fail=1` | 成立 |
| 锁定到期 + 正确密码 | 200，`auth.unlock=1`，`auth.login_success=1`，`sessions=1`，`failed_count=0`，`locked_until` 清空 | 同事务解锁写 `auth.unlock` 后提交，成立 |
| 锁定到期 + 错误密码 | 401 `BAD_CREDENTIALS`，`auth.unlock` 累计 2，`failed_count=1`（解锁后从 0 起算），未锁定 | 成立 |
| 校验期间改密（生产参数） | 目标账号 401 `BAD_CREDENTIALS`，无会话，`failed_count=1`，`auth.login_success=0`；对照账号 200；新密码随后 200；改密 `UPDATE` 未被行锁阻塞（4.86 / 5.04 / 7.33 / 8.44 / 14.38ms） | 按失败处理不放行，成立 |
| 4 正确 + 2 错误并发（m=4096/t=1） | 4×200（103–155ms）+ 2×401，阶段末 `failed_count=0`，未锁定；随后登录 200 且 `failed_count=0` | 正确密码不被挤掉且成功清零，成立 |

**基线对照（同一探针、同一隔离库口径）**：基线 8 并发错误密码同样 401×4 + 423×4、`failed_count=5`、`auth.lock=1`、`auth.login_fail=8`（正确性一致），但延迟 p50 **1421.9ms**（本包 591.81ms）。校验期间改密在基线上被行锁阻塞 **279.79ms**，目标账号**登录成功并签发会话**（`auth.login_success=1`、`sessions=1`）；本包改为 401 且不签发会话——这是**行为变更**（更安全，但并发改密会使在途登录失败），已在 `TECH.md` 记为设计意图。

#### 24.3.2 要求 2：移出事务与不持锁

| 场景 | 实测 | 结论 |
| --- | --- | --- |
| Argon2 窗口内行锁（m=49152/t=2，采样窗口 [150,400]ms，登录耗时 668ms） | 13 样本，`FOR UPDATE NOWAIT` 成功 13 / 失败 **0**；打开事务样本 **0**；最大事务年龄 **0.0ms**；`max_idle_in_tx=0`；登录后 `idle in transaction=0` | Argon2 期间行锁已释放、窗口内零事务 |
| 全程采样（本包，登录 760.93ms） | 29 样本，NOWAIT 成功 28 / 失败 1（`could not obtain lock on row in relation "admin_user"`，对应事务一/二短窗口）；最大事务年龄 8.5ms；`max_idle_in_tx=1`；登录后 0 | 成立（唯一失败落在短事务窗口，非 Argon2 期） |
| 基线对照 | NOWAIT **失败**（行锁被持有）；基线采样器在基线下仅完成 1 个样本（受限，见观察-3） | 基线持锁成立 |

并发矩阵（m=19456/t=2，池 5，自测）：

| 并发 | 基线 wall / p50 / 最大事务年龄 / 结果 | 本包 wall / p50 / 最大事务年龄 / 结果 |
| --- | --- | --- |
| 1 | 292.04ms / 291.90ms / 0.0ms（采样受限）/ ok=1 | 339.40ms / 339.40ms / 9.31ms / ok=1 |
| 4 | 1100.42ms / 1093.08ms / **1027.83ms** / ok=4 | 303.20ms / 294.15ms / **11.60ms** / ok=4 |
| 8 | 2009.76ms / 1523.42ms / **1268.00ms** / ok=8 | 534.75ms / 514.87ms / **10.69ms** / ok=8 |
| 32 | 4071.90ms / 3002.67ms / **1924.91ms** / ok=15 + **500×17** | 517.86ms / 354.85ms / **12.08ms** / ok=8 + 429×24 + **500×0** |
| 吞吐 | 3.42 / 3.63 / 3.98 / 3.68 次/s | 2.95 / 13.19 / 14.95 / 15.45 次/s |

**独立结论**：最大事务年龄由 1027.83–1924.91ms 降至 9.31–12.08ms（约 100–160 倍），吞吐由 3.4–4.0 提升至 13.2–15.5 次/s，32 并发下的 **17 个 500（连接池 acquire 超时）降为 0**。03 的"最大事务 509→16ms"方向与量级成立；我的基线值更大（池 5 下等待行锁的请求会持事务等待），本包值更小（9–12ms）。

#### 24.3.3 要求 3：429 语义与安全性

| 项 | 实测 | 结论 |
| --- | --- | --- |
| 闸门机制（自建单测，不依赖 03 单测） | 常量 `permits=4`、`wait_ms=300`；第 5 个排队 305.32–317.39ms 后 `LOGIN_BUSY` / `TooManyRequests`，`details={limit:4,wait_ms:300}`，文案逐字节一致，无 `field`；排队者在窗口内取得名额 | 成立 |
| 名额归还（panic / 持名额任务 abort / 排队中 abort / 信号量关闭） | 全部归还，`available_permits` 恢复；关闭按繁忙处理 | 无泄漏 |
| 饱和压测（m=49152/t=2，32 并发 ×3 轮，最终版） | 每轮 ok=4、busy=28、`n500=0`；429 最小耗时 319.25–361.89ms（≥300ms 窗口）；`/admin/auth/me` 200（71.34–113.97ms）；轮次后 `idle in transaction=0`；冲击期 `max_idle_in_tx` 1–4、最大事务年龄 9.07–31.69ms；4 并发 + 串行登录均 200 | 只放 4 个并发；429 体正确；不影响其它接口；无泄漏 |
| 429 不计数、不写审计（32 并发错误密码） | 401×4 + 429×28，`failed_count=4`（＝被计数次数），`auth.login_fail=4`，`auth.lock=0`，`auth.login_success=0`，`sessions=0` | 成立 |
| 请求取消（abort 在途登录） | 取消后无会话、无 `auth.login_success`；阻塞任务结束后 4 并发全部 200 | 成立 |
| **429 判定位置（确定性饱和：直接占用全局闸门 4 个名额）** | 账号不存在 **401** `BAD_CREDENTIALS`（8.01 / 8.72ms）、停用 **403** `ACCOUNT_DISABLED`（5.34 / 6.21ms）、锁定 **423** `ACCOUNT_LOCKED`（4.85 / 5.36ms）、正常账号 **429** `LOGIN_BUSY`（316.73 / 304.33ms） | **429 在事务一查库之后判定**（P1-1） |
| 跨账号影响 | 占满名额后另一账号的合法登录同样 429（全局闸门） | 成立（P2-2） |
| 同账号合法并发（生产参数，4/6/8 并发各 3 轮） | 最终版 9/9 全部成功、无 429；另一轮运行中 8 并发出现 2/3 轮 4×429 | ≤6 稳定；8 并发边界不稳定（P2-1） |
| 429 前的副作用 | 429 返回前事务一已提交 `auth.unlock=1` 且 `failed_count` 清零、无会话、无 `auth.login_success` | 成立（P2-2） |
| 一次性异常 | 早前一轮饱和压测第 0 轮出现 1 个 `500 INTERNAL_ERROR`（当时断言先于记录触发，**未捕获响应体**）；此后 3 次运行共 9 轮未复现 | 见观察-1 |

#### 24.3.4 要求 4：契约不变

自建契约捕获（13 场景：成功普通 / 首次改密 / 超管 / 账号不存在 / 密码错误 / 停用 / 锁定 / 到期+错误密码 / 空手机号 / 空密码 / 非法 JSON（400）/ 缺字段（422）/ 手机号带空格）+ 每场景 `operation_log` 行，与基线副本同口径对比。掩码 volatile 字段（`token`、`expires_at`、`last_login_at`、`id`、`role_id`、`object_id`、`actor_id`、`locked_until`、`remaining_seconds`、`request_id`；`request_id` 由框架随机生成）后：

- **13/13 场景 0 差异**（`TOTAL_DIFF_SCENARIOS=0`）：`status`、归一化响应体、非 200 且非锁定场景的 **raw 逐字节**、审计行（`action`/`result`/`error_code`/`object_type`/`before_json`/`after_json`/`actor_*`/`module`/`ip`/`user_agent`）、`failed_count`、`log_delta` 全部一致。
- 审计写入位置：`auth.unlock` / `auth.login_success` 事务内，`auth.login_fail` / `auth.lock` 提交后 best-effort，与基线一致；条数与内容逐场景一致。
- 脱敏（`phone_masked`、`last_login_ip`）、`must_change_password`、`permissions`（角色授权码 `inventory:read,product:write,role:write` 两边一致）、全部既有错误码与文案 0 差异。

#### 24.3.5 要求 5：质量门与回归（自测）

| 门 | 命令 | 结果 |
| --- | --- | --- |
| fmt | `cargo fmt --all -- --check`（**在被审工作树本身**执行） | EXIT=0（1.84s） |
| clippy | `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`（HEAD 副本，全新 target） | EXIT=0（78.35s） |
| 全量测试（本包） | `cargo test --workspace --locked --offline --no-fail-fast -j 4 -- --test-threads=4` | **727 通过 / 2 失败 / 729**（190.12s） |
| 全量测试（基线） | 同上（基线副本、全新 target、`qa22_base`） | **719 通过 / 2 失败 / 721** |
| 失败用例 | `reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`、`plt_x_production_missing_env_and_db_fails_startup` | 两边**逐名一致**，均为 Windows `env_clear`（`os error 10106`） |
| 既有断言 | `crates/api/tests/settings_tests.rs` 与基线逐字节相同；单独重跑 42/42 通过 | 未被改动 |

说明：我的**首轮**全量测试出现 4 个 `settings_tests` 失败，原因为 `connect schema pool: PoolTimedOut`（环境性连接池超时）；单独重跑 `settings_tests` 42/42 通过，第二轮全量为 727/2，故判定为环境性、非代码回归。

#### 24.3.6 要求 6：边界

仅使用本机隔离库 `qa22_it` / `qa22_base` 与合成数据；未修改业务代码、未推送、未合并、未碰其它工作树；被审工作树在验收全程保持 clean。全部证据位于工作树之外 `C:\My_Project_Leo\TraeStage3\wt\evidence-qa-2-2\`。

### 24.4 缺陷分级

**P0：无。**

**P1-1｜429 在查库之后判定，泄露账号存在与状态（用户名枚举），与验收要求不符。**
- 复现：占用全局闸门 4 个名额（`shop_infra::settings::login_guard::global_gate()` 连续 `acquire()` 4 次）后，依次对「不存在账号 / 停用账号 / 锁定账号 / 正常账号」各发一次 `POST /admin/auth/login`，得到 **401 / 403 / 423 / 429**（`qa22_g5_429_decided_after_db_lookup`，两轮一致）。
- 根因：`SettingsService::login` 先执行事务一（`SELECT ... FOR UPDATE`，并对不存在/停用/锁定分支直接返回 401/403/423），**之后**才调用 `verify_password_guarded` 申请闸门名额；429 只可能出现在"账号存在且状态正常"分支。
- 影响：攻击者可用饱和并发把 429 当作"该手机号已注册且未停用、未锁定"的**确定性**信号，无需时序分析。注：基线本身已存在时序枚举（不存在账号不跑 Argon2，8–26ms 对 300ms+），本包把该信号升级为显式状态码。
- 建议方向：把闸门判定前移到事务一之前（或让不存在/停用/锁定分支在饱和期同样返回 429）。
- **如实说明：若把 429 判定前移，除"防用户名枚举"外还会改变以下行为**（需 01/02 决策）：
  1. 饱和期锁定/停用账号将返回 429 而非 423/403，破坏"锁定后正确密码仍 `ACCOUNT_LOCKED`"这一验收点与既有错误码契约；
  2. 不存在/停用/锁定分支在饱和期不再写 `auth.login_fail` 审计（当前每分支固定 1 条）；
  3. 2-2 自带用例 `login_two_phase_concurrent_wrong_passwords_lock_at_max_without_lost_updates`（要求全部 401/423、无 429）与饱和用例的断言语义需同步调整；
  4. 正向收益：饱和期 429 不再先做事务一查库，数据库压力下降。

**P2-1｜8 并发在生产参数下边界不稳定。** 20 轮 8 并发错误密码中 19 轮恰好累加到 5 并锁定，1 轮因 4 个 429 只计 4 次失败、未锁定；同账号 8 并发正确登录在一次运行中出现 2/3 轮 4×429。边界依赖事务一在同行锁上串行化带来的到达时间分散，校验耗时（实测 256–340ms）对 300ms 排队窗口余量薄。若生产 Argon2 参数上调或机器变慢，8 并发将更易被 429 抢占。

**P2-2｜闸门为进程级全局，跨账号限流且 429 前可能已提交副作用。** 占满名额后其它账号的合法登录同样 429；`qa22_g7` 证实 429 返回前事务一已提交 `auth.unlock` 并把 `failed_count` 清零。攻击者可用一个账号的突发影响其它账号的正常登录（可用性），同时让锁定账号被"免费解锁"一次。

**P2-3｜429 不计入失败次数且不写审计（符合要求），但饱和期失败计数被稀释。** 攻击者可用高并发获得大量不计数尝试；速率仍受 4 名额限制（实测约 13–15 次/s），且每账号 5 次**被计数**失败后仍会锁定，故不构成绕过锁定，但需在文档中明确该语义。

**观察-1｜一次未复现的 500。** 早前一轮饱和压测第 0 轮出现 1 个 `500 INTERNAL_ERROR`，因断言先于记录触发未捕获响应体；此后 3 次运行共 9 轮饱和（32 并发）未复现，基线在 32 并发下反而稳定出现 17 个 500。未能定位根因，列为待查。

**观察-2｜冲击期 `idle in transaction` 峰值 1–4。** 采样到的均为事务一/二的短事务（最大事务年龄 9–32ms），每轮结束后为 0，非泄漏。

**观察-3｜基线 P5 采样受限。** 基线进程内采样器仅完成 1 个样本（基线登录在异步任务内同步执行 Argon2，且持锁），故基线"持锁"证据以 P7 事务年龄（1027.83–1924.91ms）与该次 NOWAIT 失败为准。

### 24.5 未验证项

- 未在真实 HTTP 服务器 + 外部并发客户端下验证（本轮为进程内 `router.oneshot` 并发，连接池 5）。
- 未验证多实例部署：闸门为进程内 `static`，实例数 > 1 时每实例各 4 个名额，实际并发上限随实例数放大（本轮单进程）。
- 未验证与 Redis/网关限流的联动；未验证真实生产参数与生产负载下的 P99。
- 未验证 workspace tokio `sync` 特性对生产构建的影响（仅测试与 clippy 通过）。
- 未做任何生产、破坏性或费用相关操作；未推送、未合并、未开 PR。

### 24.6 证据路径与复现命令

- 证据根目录：`C:\My_Project_Leo\TraeStage3\wt\evidence-qa-2-2\`
  - `logs\gate-fmt-worktree.log`、`logs\gate-clippy-after.log`、`logs\gate-test-workspace-after-r2.log`（727/2）、`logs\gate-test-workspace-base.log`（719/2）、`logs\rerun-settings-tests.log`（42/42）
  - `logs\qa22-after-gate-final.log`（闸门专项 10/10）、`logs\qa22-after-probes-r2.log`、`logs\qa22-base-probes.log`、`logs\qa22-base-p5p7-clean.log`
  - `after\*.json`、`base\*.json`（按 `kind` 拆分的观测）、`logs\contract-compare.log`（13/13 0 差异）
  - `qa22-env.ps1`（低磁盘编译 + 隔离库环境）、`compare-contract.ps1`（契约对比脚本）、`probe-src\`（探针源码副本）
- 复现（在被审工作树或逐字节副本上）：
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`
  - `cargo test --workspace --locked --offline --no-fail-fast -j 4 -- --test-threads=4`
  - `cargo test -p shop-api --test qa22_probe_tests --test qa22_gate_tests --locked --offline --no-fail-fast -- --test-threads=1 --nocapture`
- **交付**：本节仅向本工作树 `QUALITY.md` 追加 §24；未修改业务代码与迁移、未推送、未合并、未建 PR。

## 25 2026-12-30 性能优化第二批 2-2 登录保护整改**定向复验**（基线 `origin/main` `61455ed`；被复核 HEAD `e8b6b64` = 整改代码 + 文档；分支 `perf/2-2-login-guard`；工作树 `C:\My_Project_Leo\TraeStage3\wt\perf-2-2`；**§24 为第一轮独立验收，§25 为本轮复验**）

> 本节为**独立复验**：不采信 03 的自检数字，全部自测。探针为自建 `qa22_probe_tests.rs`（baseline/after 通用，8 项）与**本轮新写** `qa22_v2_gate_tests.rs`（after 专用，6 项）；第一轮 `qa22_gate_tests.rs` 的 `g5`/`g7` 断言针对整改前行为（429 在查库后、429 前已提交 `auth.unlock`），本轮**不再复用**，其结论已被本节取代。不复用 2-2 自带的 `login_guard_tests.rs`。被审工作树**全程未修改**（`git status --porcelain --untracked-files=all` 为空）；编译与测试在本地克隆副本上进行，after 副本 `HEAD^{tree}` = `e9c2888` 与被审工作树 `HEAD^{tree}` **逐字节一致**，base 副本 = `origin/main` `61455ed`（tree `8160a1a`）。环境：主机 `HOPERIGHT` / `hoperight\leooo`，20 逻辑核，隔离容器 `perf22-pg`（PostgreSQL 17.12，127.0.0.1:55445，已 `shared_preload_libraries=pg_stat_statements`），自建库 `qa22_it`（本包）/ `qa22_base`（基线），全部合成数据。

### 25.1 结论（先写）

**通过（Pass）：P1-1 已修复并经独立实测证实；P2-1 断言确定性成立；P2-2 中「429 前已提交 `auth.unlock` 副作用」已消除，跨账号限流作为已文档化边界保留；P2-3 作为已文档化语义保留。** 无 P0、无 P1、无新增 P2；3 项观察（均非本包引入或属口径说明）。

- **P1-1（准入在查库前）成立**：闸门准入在 `SettingsService::login` **首行**（`crates/infra/src/settings/service.rs:588`），早于 `normalize_phone`/`hash_phone`/事务一 `SELECT ... FOR UPDATE`。饱和期**五个分支**（不存在 / 停用 / 锁定未到期 / 正常 / **锁定已到期**）**全部 429**；05 自建单条快照实测**业务 SQL 增量 0、事务控制语句增量 0、客户端语句总增量恰为 1（仅 before 快照自身）**；同一测试内的非饱和对照增量为 36 / 14 / 37，证明快照未失灵。
- **429 响应体与第一轮逐字节一致**：`{"code":"LOGIN_BUSY","message":"登录请求过多，请稍后重试（最多 4 个并发密码校验，排队 300ms）","details":{"limit":4,"wait_ms":300}}`，无 `field`（第一轮 `assert_busy_body` 的常量基准，本轮实测 raw 全文记录于证据）。
- **名额归还全路径无泄漏**：HTTP 层以 `global_gate().semaphore().available_permits()` 实测 8 条路径全部回到 4；gate 层另验证 panic（与 `service.rs` 同构的 `spawn_blocking`）、取消、排队窗口内获得、排队超时；连续 5 轮饱和后 4 并发 + 串行登录全部 200。
- **非饱和期语义与审计不变**：自建契约捕获 **13/13 场景 0 差异**（`TOTAL_DIFF_SCENARIOS=0`）；锁定/到期解锁、失败累计到 5 锁定、成功清零、校验期间改密按失败处理均与 `origin/main` 独立构建对比一致。
- **质量门自跑全过**：fmt EXIT=0、clippy EXIT=0；全量本包 **732 通过 / 2 失败 / 734（38 目标）**，基线 **719 通过 / 2 失败 / 721（37 目标）**，净增 13 全为新增测试，2 个失败逐名一致且均为 Windows `env_clear`（`os error 10106`）。

**是否具备推送与 PR 条件：技术条件已具备**（无 P0/P1、质量门全过、契约 0 差异、范围仅本包 8 个文件、其余工作树与 `local/develop` 未动）。**是否推送 / 开 PR / 合并仍须 01 另行逐次批准**；本轮未推送、未合并、未开 PR。

### 25.2 对象与范围核对

| 项 | 实测 |
| --- | --- |
| 主机 / 用户 | `HOPERIGHT` / `hoperight\leooo` |
| 工作树 | `wt\perf-2-2`，`git status --porcelain --untracked-files=all` 为空（clean，全程未被本轮修改） |
| 分支 / HEAD | `perf/2-2-login-guard` / `e8b6b64`；`origin/main..HEAD` = 4 提交（`251bfff` 代码、`a9aeeec` 文档、`00fd43d` **05 §24**、`e8b6b64` 整改） |
| 基线 | `origin/main` = `61455ed`（未变） |
| 远端引用 | `refs/remotes` 仅 `origin/HEAD`、`origin/main`；**无本分支远端引用（未推送）** |
| `local/develop` | `7e16588`，未变 |
| 其它工作树 | `perf-2-1` `7396aa8`、`perf-2-4` `6f59cf1`、`perf-2-6` `8dbbab0`、`perf-batch1` `f9cea0d`、主仓 `7e16588`，均未改动 |

范围（`git diff origin/main...HEAD --stat`，**8 文件**，与要求一致）：`Cargo.toml`（workspace tokio 加 `sync`，+1/-1）、`PROGRESS.md`（+16）、`QUALITY.md`（+152，**仅 §24**）、`TECH.md`（+13/-3）、`crates/api/tests/login_guard_tests.rs`（新）、`crates/infra/src/settings/login_guard.rs`（新）、`crates/infra/src/settings/mod.rs`（+2）、`crates/infra/src/settings/service.rs`（+227/-42 累计）。

**`QUALITY.md` 只在我的提交里**：`git log --oneline -- QUALITY.md` 中本包相关提交仅 `00fd43d`（`docs(2-2): QUALITY §24 …`，`--stat` 显示只改 `QUALITY.md` 152 行）；`git diff 00fd43d..HEAD --stat` 为 `PROGRESS.md`、`TECH.md`、`login_guard_tests.rs`、`login_guard.rs`、`service.rs` 共 5 文件，**不含 `QUALITY.md`**。`Cargo.lock`、迁移文件、`PROJECT.md`、`PRODUCT.md`、`crates/api/tests/settings_tests.rs`（既有断言）本轮未改。

### 25.3 逐项复验

#### 25.3.1 要求 ①：P1-1 准入在查库之前 + 0 SQL 证据（05 自建快照）

代码位置：`service.rs:588` `let permit = login_guard::global_gate().acquire().await?;` 为 `login()` 第一条语句；`verify_password_guarded`（`service.rs:563-578`）改为接收调用方已取得的 `OwnedSemaphorePermit` 并移入 `spawn_blocking` 闭包（`service.rs:689` 传入）。事务一/事务二逻辑与整改前一致（`git diff 00fd43d..HEAD -- service.rs` 仅 3 处 hunk：注释、permit 参数、acquire 前移）。

实测（`qa22_v2_admission_precedes_all_sql`，m=49152/t=2/p=1，确定性饱和=直接占满全局闸门 4 名额）：

| 分支 | 非饱和对照（响应 / 耗时） | 饱和期（响应 / 耗时） |
| --- | --- | --- |
| 账号不存在 | 401 `BAD_CREDENTIALS` / 25.34ms | **429 `LOGIN_BUSY` / 305.27ms** |
| 停用 | 403 `ACCOUNT_DISABLED` / 15.50ms | **429 `LOGIN_BUSY` / 311.12ms** |
| 锁定未到期 | 423 `ACCOUNT_LOCKED` / 10.74ms | **429 `LOGIN_BUSY` / 312.84ms** |
| 正常 | 200 / 884.37ms | **429 `LOGIN_BUSY` / 311.11ms** |
| 锁定已到期 | 200 / 806.00ms | **429 `LOGIN_BUSY` / 310.59ms** |

05 自建**单条 SQL 快照**（一条语句内同时取三项计数，窗口内只执行 before/after 两次快照）：

| 指标 | 非饱和对照增量 | 饱和期增量 | 判定 |
| --- | --- | --- | --- |
| `pg_stat_statements` 客户端语句总数（`SUM(calls)`，不排除快照自身） | 37 | **1** | 恰为 before 快照自身 → 业务 **0** 条客户端语句 |
| 业务 SQL 数（排除含 `pg_stat_statements` 字样的快照语句） | 36 | **0** | 0 SQL |
| 事务控制语句（BEGIN/COMMIT/ROLLBACK） | 14 | **0** | 0 事务 |
| `pg_stat_database.xact_commit`（含 autovacuum 等后台事务） | 45 | 15 | **仅观测，不作判据**（见观察-C） |

饱和期零副作用（全部断言通过）：`auth.login_fail` / `auth.unlock` / `auth.lock` / `auth.login_success` 条数不变；`admin_session` 不变；正常账号 `failed_count=0`、`locked_until` 为空；锁定未到期账号 `failed_count=5` 且仍锁定；**锁定已到期账号在饱和期返回 429 且 `locked_until` 仍在、`auth.unlock` 未写**（第一轮 P2-2 的「429 前已提交解锁」副作用已消除）。名额归还后同一账号登录 **200**。

**429 响应体逐字节**（五个分支全部相同，已存入证据 `after\v2_admission_position.json` 的 `raw_bodies`）：`{"code":"LOGIN_BUSY","message":"登录请求过多，请稍后重试（最多 4 个并发密码校验，排队 300ms）","details":{"limit":4,"wait_ms":300}}` —— 与第一轮 `assert_busy_body` 的常量基准（`BUSY_MESSAGE`、`details.limit=4`、`details.wait_ms=300`、**无 `field`**）完全一致；五个 429 均等满 300ms 排队窗口（305.27–312.84ms）。

#### 25.3.2 要求 ②：名额归还各路径 + 连续饱和后仍可登录

HTTP 层实测（`qa22_v2_permit_return_all_paths_http`，以 `global_gate().semaphore().available_permits()` 逐条断言，串行无排队）：

| 路径 | 响应 | 名额（期间 → 之后） |
| --- | --- | --- |
| 早退 401（账号不存在） | 401 | 4 |
| 早退 403（停用） | 403 | 4 |
| 早退 423（锁定未到期） | 423 | 4 |
| 校验失败（错误密码，`failed_count`=1） | 401 | 4 |
| 校验成功（`failed_count` 清零） | 200 | 4 |
| 锁定到期自动解锁 + 成功（`auth.unlock` +1） | 200 | 4 |
| 排队超时 | 429 | 期间 0（未取得任何许可）→ 释放后 4 |
| 请求取消（abort 在途登录） | — | 期间 3 → 1.8s 后 4 |

gate 层独立单测（`qa22_v2_gate_mechanics_and_permit_return`，自建 `LoginVerifyGate`，不占用全局闸门）：第 5 个排队 **304.81ms** 后 `LOGIN_BUSY` / `TooManyRequests`；排队窗口内获得名额；早退路径 RAII 归还；**与 `service.rs:569-577` 同构的 `spawn_blocking` panic 路径**名额归还；持名额任务被 `abort` 后名额归还；排队超时不改变信号量。

连续饱和：5 轮（每轮占满 4 名额 → 四分支各 1 次 429 → 释放），每轮 `busy=4` 且 `available_after=4`；随后 **4 并发全部 200**、串行 200。

#### 25.3.3 要求 ③：非饱和期语义不变（与 `origin/main` 独立构建对比）

- **契约与审计**：自建捕获 13 场景（成功普通 / 首次改密 / 超管 / 不存在 / 密码错误 / 停用 / 锁定 / 到期+错误密码 / 空手机号 / 空密码 / 非法 JSON 400 / 缺字段 422 / 手机号带空格）+ 每场景 `operation_log` 行；掩码 volatile 字段后 **13/13 场景 0 差异**（`status`、归一化响应体、非 200 且非锁定场景 raw 逐字节、审计行 `action`/`module`/`object_type`/`object_id`/`object_label`/`actor_*`/`result`/`error_code`/`before_json`/`after_json`/`request_id`/`ip`/`user_agent`、`failed_count`、`log_delta`），`role_permission_codes` 两边一致。
- **锁定与到期**（`qa22_p3`）：锁定未到期 + 正确密码 → 423 `ACCOUNT_LOCKED`（`field=phone`、`remaining_seconds=899`、`failed_count=5`、`sessions=0`、`auth.login_fail=1`）；锁定到期 + 正确密码 → 200、`auth.unlock=1`、`auth.login_success=1`、`sessions=1`、`failed_count=0`；锁定到期 + 错误密码 → 401、`auth.unlock` 累计 2、`failed_count=1`（从 0 起算）、未锁定。
- **失败累计**（`qa22_p1`，m=4096/t=1）：8 并发错误密码 401×4 + 423×4，`failed_count=5`、`auth.lock=1`、`auth.login_fail=8`、`sessions=0`、429=0、500=0 —— 与基线同口径一致（本包 p50 118.78ms，基线 199.26ms）。
- **校验期间改密**（`qa22_p4`，生产参数）：目标账号 **401 `BAD_CREDENTIALS`、`sessions=0`、`failed_count=1`、`auth.login_success=0`**，改密 `UPDATE` 等待 12.94ms；未改密对照账号 200（343.30ms）。**基线对照**：目标账号**登录成功并签发会话**（`auth.login_success=1`、`sessions=1`），`UPDATE` 被行锁阻塞 73.25ms —— 行为变更（更安全）已在 `TECH.md` 记为设计意图。
- **Argon2 期间不持锁**（`qa22_p5`，m=49152/t=2）：35 样本、`FOR UPDATE NOWAIT` **成功 35 / 失败 0**、最大事务年龄 **7.36ms**、打开事务样本 1、登录后 `idle in transaction=0`、登录耗时 767.41ms（基线采样器仅完成 1 个样本，见观察）。

#### 25.3.4 要求 ④：P2-1 断言确定性（≥5 轮）

`qa22_v2_eight_concurrent_wrong_passwords_deterministic`（生产参数 m=19456/t=2，8 并发错误密码，**6 轮**）：**5 轮 `locked_at_limit`、1 轮 `partial_without_lock`、0 轮 `all_busy`**；每轮均通过全部确定性不变量（不依赖概率）：

- 只允许 401/423/429（`n500=0`、`n200=0`），`admitted + n429 == 8`；
- `auth.login_fail == admitted`（429 绝不写审计），`sessions == 0`；
- `auth.lock` 条数与锁定状态一致；
- 锁定分支：`failed_count == 5`、`n401 == 4`（仅前 4 次计数递增，第 5 次加锁）、`auth.lock == 1`；
- 未锁定分支：`failed_count == n401`、`n423 == 0`、`auth.lock == 0`；
- 全 429 分支：`failed_count == 0`、无审计、无锁定。

实测样例：round1 `401×4 + 423×2 + 429×2`（`failed=5`、`auth.lock=1`、`auth.login_fail=6`）；round5 `401×4 + 423×1 + 429×3`（`failed=5`、`auth_login_fail=5`）；round0 `401×4 + 429×4`（`failed=4`、未锁定、`auth_login_fail=4`）。另一独立运行（`qa22_p2`）同样落入第三分支且满足不变量。**结论：断言已确定性；边界本身仍受 429 分流影响（结果可在分支间变化），但每个分支都有可判定的不变量，不再出现「必须锁定」这类概率性断言。**

#### 25.3.5 饱和压测、跨账号与同账号并发

- 饱和（`qa22_v2_saturation_other_api_and_no_leak`，m=49152/t=2，32 并发 ×3 轮）：每轮 `ok=4`、`busy=28`、**500=0**；429 全部通过逐字节断言且等满窗口；`/admin/auth/me` 200；轮次后 `idle in transaction=0`；冲击期 `max_idle_in_tx` 1–2、最大事务年龄 3.87 / 19.23 / 15.20ms；单次校验 768.30ms；4 并发 + 串行 200（无泄漏）。
- 跨账号（`qa22_v2_cross_account_and_same_account_matrix`）：占满全局名额后另一账号合法登录 **429 `LOGIN_BUSY`**、无会话 —— 进程级全局闸门，**跨账号限流仍成立**（P2-2 保留为已文档化边界，`TECH.md` §11.2 已写明）。
- 同账号合法并发（生产参数，4/6/8 并发 ×2 轮）：**6/6 组全部成功、0 个 429**（本轮 8 并发未出现第一轮观察到的边界抖动）。

并发矩阵（`qa22_p7`，m=19456/t=2、池 5，同一探针）：

| 并发 | 基线 wall / p50 / 最大事务年龄 / 结果 | 本包 wall / p50 / 最大事务年龄 / 结果 |
| --- | --- | --- |
| 1 | 356.67ms / 356.51ms / 0.43ms / ok=1 | 349.86ms / 349.69ms / 13.28ms / ok=1 |
| 4 | 1257.70ms / 1245.51ms / **1193.37ms** / ok=4 | 301.35ms / 297.75ms / **3.77ms** / ok=4 |
| 8 | 2052.64ms / 1788.08ms / **2042.85ms** / ok=8 | 528.07ms / 480.60ms / **14.92ms** / ok=8 |
| 32 | 4281.83ms / 3242.63ms / **1947.37ms** / ok=16 + **500×16** | 526.76ms / 301.23ms / **19.76ms** / ok=8 + 429×24 + **500×0** |
| 吞吐（次/s） | 2.80 / 3.18 / 3.90 / 3.74 | 2.86 / 13.27 / 15.15 / 15.19 |

#### 25.3.6 要求 ⑥：质量门（自跑）

| 门 | 命令 / 对象 | 结果 |
| --- | --- | --- |
| fmt | `cargo fmt --all -- --check`（after 副本与 base 副本，探针已移出） | 两边 **EXIT=0** |
| clippy | `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`（after 副本，`e8b6b64`） | **EXIT=0**（35.43s） |
| 全量（本包） | `cargo test --workspace --locked --offline --no-fail-fast -j 4 -- --test-threads=4`（after 副本、`qa22_it`） | **732 通过 / 2 失败 / 734（38 目标）** |
| 全量（基线） | 同上（base 副本、`qa22_base`） | **719 通过 / 2 失败 / 721（37 目标）** |
| 失败用例 | `reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`、`plt_x_production_missing_env_and_db_fails_startup` | 两边**逐名一致**，均为 Windows `env_clear`（`os error 10106`） |
| 净增 | 13 个通过 = `login_guard_tests` 7 项集成 + `login_guard.rs` 6 项单测 | 与 `git diff` 一致；既有 `settings_tests` 等断言未改 |

**环境性失败如实记录（不掩盖）**：本轮 base 全量**首跑**出现 14 个 `user_tests` 失败（`could not resize shared memory segment … No space left on device`，容器 `/dev/shm` 仅 64MB）与 **第二跑** 26 个失败（`connect test database: PoolTimedOut`，隔离库膨胀至 1.78GB）；重置隔离库（`DROP`/`CREATE DATABASE qa22_it`、`qa22_base`）并 `ALTER SYSTEM SET max_parallel_workers=0 / max_parallel_workers_per_gather=0` 后**第三跑**得 719/2/721。after 全量在**同一重置环境**下复跑得 732/2/734（首跑在旧环境亦为 732/2/734）。两次环境性失败均与代码无关，已在证据中保留原日志。

### 25.4 缺陷分级

**P0：无。P1：无（第一轮 P1-1 已修复并复验通过）。新增 P2：无。**

**P2-1（第一轮）→ 已关闭**：断言改为三分支确定性不变量，6 轮 + 另一独立运行全部通过（§25.3.4）。边界本身仍可能落入不同分支，属闸门语义而非断言缺陷。

**P2-2（第一轮）→ 部分关闭**：「429 前已提交 `auth.unlock` / 清零 `failed_count`」的副作用**已消除**（饱和期到期账号返回 429 且不被解锁、不写 `auth.unlock`）；「进程级全局闸门导致跨账号限流」**仍成立**，已作为明确边界写入 `TECH.md` §11.2，属设计取舍（换取不泄露账号存在与状态 + 饱和期 0 SQL），不阻断。

**P2-3（第一轮）→ 保留为已文档化语义**：429 不计失败次数、不写审计；整改后 429 在查库前判定，饱和期**完全不产生 SQL 与审计**。一旦进入流程即无丢失更新（锁定分支 `failed_count` 恰为 5、`auth.lock` 恰为 1）。

**观察-A（既有，范围外）**：`change_password` 与 `self_reset` 的 Argon2 校验（`service.rs:993/1007/1010/1125/1139/1142`）**未纳入闸门**，且在事务内（`FOR UPDATE` 持行锁）**同步执行**，会阻塞异步工作线程；单次改密最多触发 1（旧密码）+ 1（新密码）+ 3（历史）次 Argon2。基线行为相同、非本包引入，2-2 范围仅限登录；建议后续单独立项。

**观察-B（设计后果）**：准入前移后，名额覆盖「事务一 + Argon2」（事务二在 `spawn_blocking` 结束后才进入）。事务一实测最大年龄 3.77–19.76ms，对名额占用时间影响可忽略；但若数据库变慢，名额占用时间将随之变长。

**观察-C（口径）**：`pg_stat_database.xact_commit` 含 autovacuum 等后台事务，**不能**作为「0 事务」判据（本轮首版断言 `delta == 1` 因此失败，实测饱和期增量为 15 而 `pg_stat_statements` 业务 SQL / 事务控制语句增量均为 0）。判定口径已改为只使用 `pg_stat_statements`（仅记录客户端语句）。

### 25.5 未验证项（单列，不计为通过）

- 未在真实 HTTP 服务器 + 外部并发客户端下验证（本轮为进程内 `router.oneshot` 并发，池 5）。
- 未验证多实例部署：闸门为进程内 `static`，实例数 > 1 时每实例各 4 名额，实际并发上限随实例数放大。
- 未验证与 Redis / 网关限流的联动；未验证真实生产参数与生产负载下的 P99。
- 未验证 workspace tokio `sync` 特性对生产构建的影响（仅 fmt / clippy / 测试通过）。
- 未验证「锁定已到期账号在饱和期被 429 拦下」对用户体验的影响（到期解锁需等名额，属设计取舍）。
- 未做任何生产、破坏性或费用相关操作；未推送、未合并、未开 PR。

### 25.6 证据路径与复现命令

- 证据根目录：`C:\My_Project_Leo\TraeStage3\wt\evidence-qa-2-2-v2\`
  - `logs\gate-fmt-after.exit` / `gate-fmt-base.exit`（均 0）、`logs\gate-clippy-after.log`（EXIT=0）
  - `logs\gate-test-workspace-after-r2.log`（732/2/734）、`logs\gate-test-workspace-base-r3.log`（719/2/721）、`logs\gate-test-workspace-base.log` 与 `-r2.log`（环境性失败原日志）
  - `logs\qa22-base-probes.log`（基线探针 8/8）、`logs\qa22-after-probes.log`（after 通用探针 8/8 + v2 首跑）、`logs\qa22-after-v2-gate-r2.log`（**v2 闸门专项 6/6**）
  - `after\*.json`、`base\*.json`（按 `kind` 拆分的观测，含 `v2_admission_position.json` 的 429 raw 全文与快照增量）、`logs\contract-compare.log`（13/13 0 差异）
  - `probe-src-v2\qa22_v2_gate_tests.rs`（本轮新写探针源码）、`staging\`（第一轮探针存档）、`extract-qa22j.ps1`（观测提取）、`qa22-env.ps1` 与 `compare-contract.ps1` 复用第一轮
- 复现（在被审工作树或逐字节副本上）：
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`
  - `cargo test --workspace --locked --offline --no-fail-fast -j 4 -- --test-threads=4`
  - `cargo test -p shop-api --test qa22_v2_gate_tests --test qa22_probe_tests --locked --offline --no-fail-fast -- --test-threads=1 --nocapture`
  - 隔离库需 `CREATE EXTENSION IF NOT EXISTS pg_stat_statements;`（本轮重置库后已建，扩展位于 `public`）
- **交付**：本节仅向本工作树 `QUALITY.md` 追加 §25（§24 原样保留）；未修改业务代码与迁移、未推送、未合并、未建 PR。

## 26 2026-12-31 性能优化第二批 2-4「分析接口请求合并（SingleFlight，D10-B）」独立复核（被复核 HEAD `97c96c1`；分支 `perf/2-4-analytics-singleflight`；工作树 `C:\My_Project_Leo\TraeStage3\wt\perf-2-4`；基线 `origin/main` `61455ed` 只读引用）

> 本轮为 05 独立复核：全程只读被复核工作树，**未改实现、未改既有测试、未切换/未合并基线、未触碰 `local/develop`、未推送**。独立环境为 05 自建容器 `qa24-pg`（PG 17.12，`127.0.0.1:55447`，库 `qa24_it`）与 `qa24-redis`（`127.0.0.1:56387`），与实现方 `perf24-pg` / `perf24-redis` 无关；实测脚手架为 05 自写（`crates/api/tests/qa24_measure.rs`，验证完成后已从工作树删除，副本留存工作树外 `C:\My_Project_Leo\TraeStage3\wt\evidence\qa-2-4\`）。主机 HopeRight · leooo 核对通过：工作树干净（`git status --porcelain` 空）、`HEAD=97c96c1`、`origin/main=61455ed`、`git diff --name-status 61455ed..97c96c1` 恰为任务所述 8 个文件（`Cargo.toml` M、`PROGRESS.md` M、`TECH.md` M、`crates/api/tests/analytics_tests.rs` M、`crates/infra/src/analytics/dimensions.rs` M、`crates/infra/src/analytics/mod.rs` M、`crates/infra/src/analytics/queries.rs` M、`crates/infra/src/analytics/singleflight.rs` A），`Cargo.lock` 未变。

### 26.1 结论（先写）

**不通过（阻断）**：**1 项 P1**（等待方超时未按批准口径「立即自行回源」，实测等待 2 轮 ≈ 2×`wait_timeout`）、**无 P0**、4 项 P2、2 项观察。要点 1 / 2 / 3 / 6 独立复现成立；要点 4 中「leader 失败 → 等待方同一错误」「取消不泄漏登记」「登记清零」成立，**「等待超时 8000+200ms 后自行回源」不成立**；要点 5（fmt / clippy / 全量测试门禁）**本轮未独立复跑**（发现 P1 后按指示立即停止，见 26.5）。按团队规范「高风险未解决或关键路径无证据则阻断」，**不建议合并**。

### 26.2 范围与代码事实（只读核对）

- **合并键**：`crates/infra/src/analytics/mod.rs:389-403` `merge_key_for(cache_key, actor) = "{cache_key 原文}|actor:{role_id}:{operator_id}:{is_super}"`；`cache_key` 为 `None`（纯历史区间）→ 返回 `None` → 不合并。与口径 D10-B 一致，且比 cache key 更严格（actor 维度）。
- **接入面**：`coalesce` 仅出现在 `queries.rs:1053`（overview）与 `dimensions.rs:468 / 816 / 1212 / 1636`（goods / category / distributors / users）共 5 处，且全部包在 `merge_key_for(...)` 的 `Some` 分支；`None` 分支直接 `origin().await`。`admin_meta`、导出、其它模块未接入（全仓 `grep coalesce` 另仅命中 `marketing/recalc.rs` 的跑批 `coalesced`，语义无关）。
- **每请求仍各自执行**：`require_read` → `authorize_scope`（含拒绝日志）→ 参数解析/归一化 → 分类越权校验（goods/category，含拒绝日志）→ 生成 `cache_key` → `cache_get` → 才进入合并。授权与审计未被合并。
- **cache key / TTL 未变**：`dimensions.rs` / `queries.rs` 的 key 拼装与 `cache_get` / `cache_set` 位置未改（`git diff -w` 仅新增包裹闭包与 `probe_compute`）；`CACHE_TTL_SECONDS = 300` 未改；合并层不写 Redis、不落库、无迁移。
- **计数口径**：`probe_compute()` 仅加在 5 个 `compute_*_inner` 入口（`queries.rs:1152`、`dimensions.rs:491 / 843 / 1232 / 1651`）；`degraded_overview` 等降级路径不计。`AnalyticsServiceDeps` 字段未改（既有全字段字面量构造点不受影响），仅新增 `with_compute_probe()` / `compute_calls()` / `in_flight_len()`。
- **状态机**：`singleflight.rs` `Mutex<HashMap<String, Arc<Flight>>>`（锁内不 await、`into_inner` 兜底毒锁）；`LeaderGuard::finish` 先按 `Arc::ptr_eq` 精确移除登记再 `watch` 广播 `Done`；`Drop` 在未发布时广播 `Abandoned` 并移除登记；等待方 `timeout(query_timeout_ms + 200ms, wait_terminal)`。**无 stale 缓存、无旧值兜底、无分布式锁**（符合「明确不做」）。
- **依赖**：workspace `tokio` 增加 `sync` feature（`Cargo.toml`），未新增 crate、未升级版本。

### 26.3 独立实测（05 自写脚手架 + 自建隔离容器；空库仅迁移；连接池 20；门控 = 目标表 `ACCESS EXCLUSIVE` 锁，等全部请求登记后统一释放）

| 场景 | 请求 | compute | 其它关键实测 | 判定 |
|---|---|---|---|---|
| A 冷缓存 64 并发同参同 actor（门控） | 64 | **1** | 释放前 `cache_gets=64`、`in_flight=1`；`miss=64 / hit=0`；**64 份响应体 `distinct_bodies=1`（逐字节一致）**；`cache_sets=1`；`in_flight_after=0`；写缓存 key 恰 1 个 `anl:overview:v1:2026-12-31:2026-12-31:all::0:true`、TTL 300 | ✅ 要点 2 |
| B 对照 64 个不同 actor 同参（门控，无合并） | 64 | **64** | `in_flight=64`、`cache_sets=64`、`distinct_bodies=1`、归一化后与 A **完全一致**（`normalized_same_as_merge=true`，证明对照仅 actor 不同、响应口径相同） | ✅ 对照成立 |
| C 8 组参数 × 8 并发（goods，门控） | 64 | **8** | 释放前 `in_flight=8`；`group_mismatch=0`（各组与单独请求归一化后一致，无跨组串数据）；`cache_sets=8`；`in_flight_after=0` | ✅ 要点 2 |
| D actor 隔离（门控，2 并发同参同 scope） | 2×3 | **2 / 2 / 2** | d1 不同 `operator_id`、d2 不同 `role_id`、d3 不同 `is_super` 均 `compute=2`、`in_flight=2`；三者响应体 `distinct_bodies=1`（scope 相同），证明隔离来自 actor 维度而非 scope 差异 | ✅ 要点 1/2 |
| E 命中路径 | 1+5 | 1（命中 0 回源） | key 与预期字符串**完全一致**、无 `|actor:` 后缀写入缓存；记录 TTL=300 且**原生 Redis `TTL` 实测 300**；5 次命中 `hit=true`、`ttl_seconds=300`、`compute` 保持 1、`sets` 保持 1 | ✅ 要点 3 |
| F 回源报错（隐藏 `stat_reconciliation` + 门控 `stat_etl_batch`） | 32 | **1** | **32 份全部 Err 且错误体唯一**（`INTERNAL_ERROR|数据分析查询失败`）；`cache_sets=0`；`in_flight_after_error=0`；恢复后重试成功（`retry_compute=2`、`retry_sets=1`、`in_flight=0`） | ✅ 要点 4 |
| G 既有降级（`query_timeout_ms=1`） | 32 | 1 | 全部 `degraded=true`、响应体唯一（含归一化后唯一）、`cache_sets=0`、`in_flight=0` | ✅ 口径不变 |
| H 领跑者取消（`abort`） | 1+4 | 2 | `leader_cancelled=true`；abort 后 `in_flight=1`（接管者新登记，非泄漏）；4 等待方全部 200；`in_flight_after_waiters=0`；后续请求可重新回源 | ✅ 要点 4 |
| I 等待方全部取消（6 个 `abort`） | 1+6 | 1 | 取消后 `in_flight=1`（条目属领跑者）；领跑者完成后 `in_flight=0`；**无 permit / 登记泄漏**（实现未使用 permit） | ✅ 要点 4 |
| J **等待方超时**（`query_timeout_ms=300` → `wait_timeout=500ms`，锁 `stat_daily` 使领跑者无法完成） | 3 | 3 | 领跑者回源起点 **16.6ms**；两个等待方自行回源起点 **1048.0ms**，Δ=**1031ms ≈ 2×`wait_timeout`**（口径要求 ≈ 1×）；全部降级响应一致、`cache_sets=0`、`in_flight=0` | ❌ **P1** |
| K Redis 不可用（读/写全部 `Err`） | 64 | **1** | 全部 200、响应体唯一、归一化后与正常冷缓存响应**一致**（`normalized_same_as_merge=true`）；写尝试 1 次且失败被吞；`in_flight=0` | ✅ 要点 3 |
| L 纯历史区间（不含今天） | 3 | 3 | `cache_gets=0`、`cache_sets=0`、`in_flight=0`（不合并、不落缓存） | ✅ 要点 1 |
| M 自然并发（无门控）合并 | 64 | 1 | `miss=64 / hit=0`、响应体唯一、`cache_sets=1` | ✅ |

**性能口径（要点 6，05 本机实测，允许波动）**

| 口径 | p50 | p95 | p99 | max |
|---|---|---|---|---|
| 冷缓存对照（无合并，门控同口径，B） | **208.21ms** | **214.37ms** | **214.95ms** | 215.37ms |
| 合并后（门控同口径，A） | **60.25ms** | **61.61ms** | **61.68ms** | 61.80ms |
| 合并后（自然并发，无门控，M） | 52.99ms | 55.52ms | 56.11ms | 56.68ms |

- 05 实测与实现方自测（对照 303.4/315.6/315.7ms、合并 70.3/71.6/71.7ms）**方向一致、量级可比**（05 约 3.4× 改善，实现方约 4.3×），绝对值差异来自本机/容器状态不同（05 隔离库为空库仅迁移、测量时机器空闲）。**以 05 实测为准记录**；未做阶梯/长稳/热点压测（无获批并发、吞吐与停止线）。
- 单元层面旁证：`analytics::singleflight::tests::waiter_timeout_falls_back_to_own_compute_without_leak`（`wait_timeout=50ms`）整进程耗时 **285.6ms**，同批 `coalesce_runs_compute_once_without_contention` 45.2ms、`leader_result_is_shared_with_waiters` 39.9ms → 与「≥2 轮等待」一致；该用例只断言 `calls==1`，**无法发现多等一轮**。

### 26.4 缺陷分级与整改建议

**P0：无。**

**P1（阻断）— 等待方超时未按口径立即自行回源，而是重新登记再等一整轮**

- **代码事实**：`crates/infra/src/analytics/singleflight.rs:168-180`，等待方分支把 `timeout(...)` 的 `Err(超时)` 与 `Ok(FlightState::Abandoned)` 走同一路径：`if takeovers >= MAX_TAKEOVERS { return compute().await }` 否则 `takeovers += 1` 后 `loop` 重新 `acquire(key)`。领跑者仍在登记表中时，重新 `acquire` 得到的仍是 `Role::Waiter`，于是**再等一整轮 `wait_timeout`**，`MAX_TAKEOVERS = 1` 用尽后才自行回源。
- **实测证据**：场景 J，`query_timeout_ms=300` / `wait_timeout=500ms` 下等待方自行回源起点 **1048.0ms**（领跑者 16.6ms，Δ 1031ms ≈ 2×`wait_timeout`），`compute_calls_total=3`（领跑者 + 2 等待方各回源一次）。日志：`C:\My_Project_Leo\TraeStage3\wt\evidence\qa-2-4\01-qa24-measure.log`（`j_waiter_timeout`）。
- **与口径/文档不符**：实现方 `DESIGN.md` §3.4「超时（默认 8000 + 200 = 8200 ms）→ **自行回源**」；本分支 `TECH.md` §17.8「超时 → 自行回源（走原有 timeout + 既有降级逻辑）」；而 `PROGRESS.md` 1L 写成「超时或领跑者放弃后最多接管 1 次、超出自行回源」，与 TECH.md 自相矛盾（另见 P2-1）。
- **影响**：生产默认 `QUERY_TIMEOUT_MS = 8000` → `wait_timeout = 8200ms`，等待方最坏需等 **≈16.4s** 才自行回源，其后还要执行自身回源（自身 `timeout(8000ms)` + 既有降级），最坏约 24s；改前单请求约 8s + 降级。`crates/api/src` **未发现请求级超时层**（无 `TimeoutLayer` / `tower_http`），故不会在进程内转 504，但上游/网关超时会截断，**在本功能目标场景（缓存过期 + DB 抖动）下把尾延迟放大约一倍**。不产生错误数据、不跨 actor 泄漏、不污染缓存（场景 J：降级响应一致、`cache_sets=0`、`in_flight=0`），故定为 P1 而非 P0。
- **整改建议**：
  1. `coalesce` 区分两种终态：`Err(_elapsed)`（超时）→ **立即 `compute().await`，不重新登记**；仅 `Ok(FlightState::Abandoned)` 才走接管（上限 1 次）。
  2. 若产品上确实希望「超时后再宽限等待」，必须改为**有界短宽限**（如 ≤200ms）并重新走口径确认，同时同步 `TECH.md` §17.8 与 `PROGRESS.md` 1L。
  3. 补回归测试：领跑者永不完成 + `wait_timeout=50ms`，断言等待方自行回源起点 ≤ 约 1×`wait_timeout`（现用例只断言 `calls==1`）。
  4. 修复后请 05 定向复验（场景 J + 全量门禁）。

**P2（不阻断，建议同批处理）**

1. **文档自相矛盾**：`PROGRESS.md` 1L「超时或领跑者放弃后最多接管 1 次」与 `TECH.md` §17.8「超时 → 自行回源」不一致；与 P1 同源，修 P1 时一并统一。
2. **可观测性**：回源失败 / 降级 / 缓存写失败的 `tracing` 日志与告警网关调用只由领跑者产生（`queries.rs:1036`、`cache_set` warn、`alert`），等待方复用结果不再各自记录；建议在等待方复用点补 debug 计数或指标（合并命中数 / 等待超时数 / 接管数），便于容量与故障定位。
3. **「仅领跑者写一次缓存」在异常路径不成立**：等待方超时或接管后自行回源成功时会再次执行 `origin`（内含 `cache_set`），即再写一次缓存；建议在 `TECH.md` 明确「正常路径仅领跑者写一次，超时/接管路径允许再写一次」，或加写前判断。
4. **合并键未包含权限位**（`can_read` / `can_export`）：当前授权在合并前逐请求执行（`require_read` / `authorize_scope`），**不构成越权**；但若将来把授权下沉到合并层需重新评估。

**观察（不判缺陷）**

1. 任务描述称 `singleflight.rs` 新增 389 行，`git diff --numstat` 实为 **391** 行新增（文件 391 行），差 2 行，不影响功能。
2. `SingleFlight` 单表承载 5 个接口，键前缀已区分接口；类型擦除 `downcast` 失败会静默回落到接管/回源（当前键不会碰撞）。

### 26.5 未验证项（单列，不计为通过）

- **未独立复跑门禁**：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked --no-fail-fast` **均未由 05 复跑**（发现 P1 后按指示立即停止）。实现方日志声称 fmt/clippy `exit=0` 与 **732 通过 / 2 失败 / 734**，本轮**未采信、未复核**。
- **未独立复跑基线** `origin/main 61455ed` 的 719 / 2 / 721（按指示不切换、不合并基线）。仅做算术交叉核对：本分支相对基线**只新增测试、无删除、无断言放宽**（`analytics_tests.rs` +292/-0 共 5 项；`singleflight.rs` 7 项 + `mod.rs` 1 项 = 8 项），与 721 → 734（+13）一致；两个固定失败用例名在本树确实存在（`payment_recovery_tests.rs:1262`、`platform_tests.rs:1853`），但**同名同因本轮未实测**。
- 未做阶梯 / 长稳 / 热点压测（无获批并发、吞吐、P95/P99 目标与停止线）；仅按任务要求的冷缓存对照口径做单次门控测量。
- 未验证多实例 / 多进程行为（设计声明单实例合并、未引入分布式锁）；未验证前端 / 小程序路径；未在非 Windows 平台复跑。
- 未验证与 2-2 的 `tokio sync` feature 重复添加在合并时的冲突处置。

### 26.6 证据路径与复现命令

- **本轮证据**（`C:\My_Project_Leo\TraeStage3\wt\evidence\qa-2-4\`，工作树外）：`01-qa24-measure.log`（全量 `QA24_SUMMARY` JSON，含 A–M 全部场景）、`qa24_measure.rs`（05 自写脚手架副本）。
- **复现命令摘要**：
```powershell
# 05 自建隔离环境（本轮 Docker Desktop 启动后仅新建 qa24-* 两个容器，其余容器保持 Exited 未触碰）
docker run -d --name qa24-pg -e POSTGRES_PASSWORD=qa24pass -e POSTGRES_USER=postgres -e POSTGRES_DB=qa24 -p 127.0.0.1:55447:5432 postgres:17.12
docker exec qa24-pg psql -U postgres -c "CREATE DATABASE qa24_it;"
docker run -d --name qa24-redis -p 127.0.0.1:56387:6379 redis:7-alpine
$env:Path = "$env:USERPROFILE\.cargo\bin;C:\My_Project_Leo\TraeStage3\llvm\SourceDir\LLVM\bin;$env:Path"
$env:CARGO_PROFILE_DEV_DEBUG='0'; $env:CARGO_PROFILE_DEV_STRIP='debuginfo'; $env:CARGO_BUILD_JOBS='2'
$env:CARGO_TARGET_DIR='C:\My_Project_Leo\TraeStage3\wt\perf-2-4\target'
$env:QA24_DATABASE_URL='postgres://postgres:qa24pass@127.0.0.1:55447/qa24_it'
$env:QA24_REDIS_BASE='redis://127.0.0.1:56387'
# 临时脚手架：crates/api/tests/qa24_measure.rs（验证后已删除，副本见证据目录）
cargo test -p shop-api --test qa24_measure --locked --offline -j 2 -- --nocapture --test-threads=1
```
- **交付**：本节仅向本工作树 `QUALITY.md` 追加 §26（该分支当前无 §24 / §25，按指示使用 §26 编号）；未修改业务代码与迁移、未推送、未合并、未建 PR；`git status` 仅 ` M QUALITY.md`。

### 26.7 P1 整改定向复验与门禁补齐（2026-12-31；被复核 HEAD `b8d431a`，父提交 `646d094` = 本节上一轮复核；基线仍为 `61455ed`）

> 03 整改范围（`git diff 646d094..b8d431a`）仅 3 个文件：`crates/infra/src/analytics/singleflight.rs`（+79/−13）、`TECH.md` §17.8、`PROGRESS.md` 1L；`git diff 61455ed..HEAD` 仍为本包 8 个文件 + `QUALITY.md`（05 复核章节）。工作树干净。05 全程只读被复核工作树，独立环境沿用 `qa24-pg` / `qa24-redis`；基线对照使用 05 新建的**只读 detached 工作树** `C:\My_Project_Leo\TraeStage3\wt\qa-2-4-baseline`（`61455ed`，不切换被复核工作树、不合并、不触碰 `local/develop`）。

#### 26.7.1 结论（先写）

**通过（Pass）**：**上一轮 P1 已闭合**，本轮**无新增 P0 / P1**；门禁已由 05 独立补齐并全部通过——`fmt` exit 0、`clippy -D warnings` exit 0（强制重跑）、本包全量 **733 通过 / 2 失败 / 735**、基线全量 **719 通过 / 2 失败 / 721**，两个固定失败**同名同因**。上一轮 P2-1（文档不一致）随整改关闭；P2-2 / P2-3 / P2-4 仍开放但**不阻断**。合并前需由 06 处理与 `origin/main` 的落后提交及 `tokio sync` feature 重复添加（不属本包缺陷，见 26.7.5）。

#### 26.7.2 P1 复验（等待超时 → 立即自行回源、不重新登记）

- **代码事实**：`singleflight.rs:169-190` 已按终态分流——`Ok(Done)` 复用同一 `Arc`（类型不符直接回源）；**`Err(超时) | Ok(Pending)` → 立即 `compute().await`，不重新登记、不再等下一轮**；仅 `Ok(Abandoned)` 走接管且 `MAX_TAKEOVERS = 1`，用尽后直接回源。与 `DESIGN.md` §3.4、`TECH.md` §17.8 一致。
- **服务层实测（同参数对照，`query_timeout_ms=300` → `wait_timeout=500ms`，锁 `stat_daily` 使领跑者无法完成）**：

| 项 | 整改前 `97c96c1` | 整改后 `b8d431a` |
|---|---|---|
| 领跑者回源起点 | 16.6ms | 30.3ms |
| 等待方自行回源起点 | 1048.0ms（两等待方同刻） | **530.6ms / 545.4ms** |
| Δ（等待方 − 领跑者） | **1031ms ≈ 2×`wait_timeout`** | **500.3ms ≈ 1×`wait_timeout`** |
| 在途登记峰值（5ms 采样） | 未采样 | **1**（等待方自行回源期间**未重新登记**） |
| `compute` 总数 | 3 | 3 |
| 响应 / 缓存 / 登记 | 全部降级且一致、`sets=0`、`in_flight=0` | 全部降级且一致、`sets=0`、`in_flight=0` |

- **单元层独立旁证**（05 直接执行测试二进制）：新用例 `waiter_timeout_computes_after_single_wait_round` 输出 `waiter_timeout_compute_at_ms=214 wait_timeout_ms=200`（≈1×，与 03 自报 215ms 一致）；旧用例 `waiter_timeout_falls_back_to_own_compute_without_leak`（`wait_timeout=50ms`）整进程耗时由整改前 **285.6ms** 降至 **88.1ms**（无争用基线 29.6ms），与「2 轮 → 1 轮」一致。`cargo test -p shop-infra --lib` 87/0 通过，其中 `singleflight` 8 条全通过。
- **未回归核对（整改后同脚手架重跑）**：A 冷缓存 64 并发同参 `compute=1`、64 份响应 `distinct_bodies=1`（逐字节一致）、`miss=64/hit=0`、`cache_sets=1`、`in_flight=0`；B 对照 64 不同 actor `compute=64`、归一化后与 A 一致；C 8 组×8 并发 `compute=8`、`group_mismatch=0`；D actor 隔离三类（`operator_id` / `role_id` / `is_super`）均 `compute=2`；E 命中路径 key 与 TTL 300 不变（原生 Redis `TTL`=300）、命中不回源不重复写；F 回源报错 32 并发同一错误体、`sets=0`、登记清零、恢复可重试；G 既有降级 32 并发同一降级响应；H 领跑者 `abort` 后等待方接管全部 200、登记清零、后续可回源；I 6 个等待方全部取消无 permit / 登记泄漏；K Redis 不可用 `compute=1` 且响应与正常冷缓存一致；L 纯历史区间不合并不落缓存；M 自然并发 `compute=1`。
- **Abandoned 接管上限仍为 1**：代码事实（仅 `Abandoned` 分支递增 `takeovers`，`takeovers >= MAX_TAKEOVERS` 时直接 `compute()`）+ 单测覆盖 + H 场景实测（一次放弃后接管成功、`compute` 1→2、登记最终归零）。**服务层「同一请求连续经历两次 `Abandoned`」未能确定性构造**（需任务级身份识别，按「不改实现」约束未做），列为未测项。

#### 26.7.3 行为变化（如实记录，均非缺陷）

1. **G 场景（`query_timeout_ms=1`，32 并发无门控）`compute` 由 1 → 3**：等待方超时后不再等第二轮而立即自行回源，回源次数上限回到并发数（`DESIGN.md` §10 风险表已写明「极端慢查询下回源次数上限 = 并发数」）；响应仍全部降级且一致、`cache_sets=0`、`in_flight=0`，语义未变。
2. **H 场景 `abort` 后立即采样 `in_flight` 由 1 → 0**：登记已按 `LeaderGuard::drop` 清理，接管者随后重新登记（`compute` 1→2），最终 `in_flight=0`；属采样时机差异，非语义变化。

#### 26.7.4 门禁（05 独立执行，隔离库 `qa24_it`，`--test-threads=2`）

| 项 | 命令 | 结果 |
|---|---|---|
| fmt | `cargo fmt --all -- --check` | **exit 0**（1.49s） |
| clippy | `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` | **exit 0**；首次 0.65s 命中缓存，故 touch 5 个改动源文件后**强制重跑 26.95s**（实际重查 `shop-infra` / `shop-api`）仍 exit 0 |
| 本包全量 | `cargo test --workspace --locked --offline --no-fail-fast -j 2 -- --test-threads=2` @ `b8d431a` | 37 套件 **733 passed / 2 failed / 735**（exit 101 仅因 2 个固定失败）；`analytics_tests` **30/0**、infra 单测 **87/0** |
| 基线全量 | 同命令 @ `61455ed`（独立 detached 工作树 + 独立 `CARGO_TARGET_DIR`） | 37 套件 **719 passed / 2 failed / 721**；`analytics_tests` **25/0**、infra 单测 **78/0** |

- **净增 +14 通过**（infra 78→87 = +9；`analytics_tests` 25→30 = +5），与本包新增用例数完全一致；**无删除、无断言放宽**（`analytics_tests.rs` 相对基线 +292/−0）。
- **两个固定失败同名同因**（本包与基线逐字一致）：`reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`（`payment_recovery_tests.rs:1325`，`连接数据库失败：error communicating with database: 无法加载或初始化请求的服务提供程序。 (os error 10106)`）、`plt_x_production_missing_env_and_db_fails_startup`（`platform_tests.rs:1957`，`Error: Io(Os { code: 10106, kind: Uncategorized, message: "无法加载或初始化请求的服务提供程序。" })`）——Windows Winsock 服务提供程序初始化失败，与本包改动（仅 analytics）无关。

#### 26.7.5 缺陷状态、合并前置与未测项

- **P0：无。P1：上一轮 1 项已闭合，本轮无新增。**
- **P2 状态**：P2-1（`PROGRESS.md` 与 `TECH.md` 对「超时」描述不一致）**已关闭**——两处已统一为「超时立即自行回源且不重新登记；仅 `Abandoned` 接管上限 1」；**P2-2**（回源失败/降级/缓存写失败日志与告警仅领跑者产生，建议补合并命中/超时/接管计数）、**P2-3**（超时或接管后自行回源成功会再写一次缓存，建议在 TECH 明确或加写前判断）、**P2-4**（合并键不含权限位，当前授权在合并前逐请求执行，不构成越权）**仍开放，不阻断**。
- **合并前置（不属本包缺陷）**：分支落后 `origin/main` **6 个提交**（2-2 已合并，`origin/main=7250183`），本轮按指示未处理；`Cargo.toml` 的 `tokio` `sync` feature 与 2-2 重复添加，合并时保留一处（`DESIGN.md` §7 已预期）。建议由 06 在开 PR 前整合并复跑门禁。
- **未测项（更新）**：服务层「同一请求连续两次 `Abandoned`」的接管上限场景（代码 + 单测覆盖，未做服务层确定性复现）；阶梯 / 长稳 / 热点压测（无获批并发、吞吐与停止线）；多实例 / 多进程；非 Windows 平台；前端 / 小程序路径。
- **证据**（`C:\My_Project_Leo\TraeStage3\wt\evidence\qa-2-4\`，工作树外）：`02-qa24-reverify.log`（整改后 A–M 全量 `QA24_SUMMARY`）、`03-gates-fmt-clippy.log`（fmt / clippy 含强制重跑）、`04-test-workspace-package.log`（733/2/735）、`05-test-workspace-baseline.log`（719/2/721）、`qa24_measure.rs`（05 自写脚手架副本）。基线对照复现：`git worktree add --detach C:\My_Project_Leo\TraeStage3\wt\qa-2-4-baseline 61455ed` 后以 `CARGO_TARGET_DIR=C:\My_Project_Leo\TraeStage3\wt\target-qa-2-4-baseline` 执行同一条全量命令（复验完成后 05 已删除该工作树与 target 目录，机器状态已恢复）。
- **交付**：本小节仅向本工作树 `QUALITY.md` 追加（不新开编号，§27 预留）；未修改业务代码与迁移、未推送、未合并、未建 PR；`git status` 仅 ` M QUALITY.md`。

### 26.8 整合范围核对（2026-12-31；被核对 HEAD `046461c`，merge commit，双亲 `fb5e09e` + `7250183`；**仅范围核对，未重跑全量**）

#### 26.8.1 结论（先写）

**通过**：① 双亲正确、未 rebase / 未改写历史；② `git diff origin/main...HEAD` **恰好 8 个文件、无夹带**；③ 2-4 的 5 个 Rust 文件（`singleflight.rs` / `mod.rs` / `queries.rs` / `dimensions.rs` / `analytics_tests.rs`）**零差异**，仅 `Cargo.toml` 有 1 行**非语义**差异（feature 顺序），**判定无需重跑定向复验**；④ `QUALITY.md` §24 / §25 原样保留、§26 与 `fb5e09e` **逐字一致**；⑤ `Cargo.toml` 相对 `origin/main` 无差异、`sync` 无重复、`Cargo.lock` 无变化。未发现夹带改动或 2-4 功能代码变化。

#### 26.8.2 逐项核对

1. **双亲与历史**：`git log -1 --format=%P HEAD` = `fb5e09eaa39fd8fe5239832e2888220f43d738bb 72501832348455dd528652765b7a4ab9a34514fd`；`97c96c1` / `646d094` / `b8d431a` / `fb5e09e` / `7250183` 均为 HEAD 祖先；first-parent 链 `046461c → fb5e09e → b8d431a → 646d094 → 97c96c1 → 61455ed` 完整——**未 rebase、未改写历史**。
2. **范围（`git diff --name-status origin/main...HEAD`，merge-base = `7250183`）**：恰 8 个文件——`M PROGRESS.md`、`M QUALITY.md`、`M TECH.md`、`M crates/api/tests/analytics_tests.rs`、`M crates/infra/src/analytics/dimensions.rs`、`M crates/infra/src/analytics/mod.rs`、`M crates/infra/src/analytics/queries.rs`、`A crates/infra/src/analytics/singleflight.rs`；**无** `Cargo.toml` / `Cargo.lock` / 迁移 / 其它文件。
3. **2-4 代码是否变化（`fb5e09e..HEAD`）**：`git diff --stat fb5e09e HEAD -- crates/infra/src/analytics crates/api/tests/analytics_tests.rs` = **空**（5 个 Rust 文件零差异）；唯一差异在 `Cargo.toml` 1 行：`features = ["rt-multi-thread","macros","signal","time","net","sync"]` → `["rt-multi-thread","macros","signal","sync","time","net"]`（采用 `origin/main` / 2-2 的写法，**feature 集合完全相同、无重复**，`Cargo.lock` 无变化）。合并引入的 8 个文件（`fb5e09e..HEAD`）中，除 3 个文档与 `Cargo.toml` 外均为 2-2 自身文件（HEAD 与 `origin/main` 仅在上述 8 个 2-4 文件上不同，故其余文件与 `origin/main` 逐字一致）。**判定：功能代码自 §26.7 通过后无变化，无需重跑定向复验与全量门禁。**
4. **QUALITY.md**：vs `origin/main` = `154 / 0`（仅新增 §26，**0 删除** → §24 / §25 原样保留）；vs `fb5e09e` = `323 / 0`（仅新增 2-2 的 §24 / §25 等，**0 删除** → §26 未被改动）；§26 段（`## 26 ` 至文件末）HEAD 与 `fb5e09e` **逐字一致**（各 153 行，`Compare-Object` 无差异）；`## 24` / `## 25` / `## 26` 标题各出现 **1 次**，无重复、无冲突标记（`<<<<<<<` / `=======` / `>>>>>>>` 扫描为空）。
5. **依赖**：`git diff origin/main...HEAD -- Cargo.toml` = 空；HEAD 的 tokio 行为 `tokio = { version = "1", features = ["rt-multi-thread", "macros", "signal", "sync", "time", "net"] }`（`sync` 仅 1 次）；`git diff fb5e09e HEAD -- Cargo.lock` = 空。
6. **另两个文档的双向核对**：`PROGRESS.md` vs `origin/main` `6/0`、vs `fb5e09e` `16/0`（1K 与 1L 均在，1L 保留 2-4 措辞「等待超时立即自行…」）；`TECH.md` vs `origin/main` `18/0`（§17.8 完整保留，含「等待超时 → 立即自行 `compute()` 回源，不重新登记」与「P1 整改（05 复核 QUALITY.md §26）」条目）、vs `fb5e09e` `12/1`——**唯一删除行属 2-2 自身内容**（`/admin/auth/login` 接口表行被 2-2 改写），**不在 §17.8 内**，非 2-4 内容丢失。

#### 26.8.3 未做与交付

- 按指示**未重跑**全量门禁与定向复验（③ 已判定无需）；未推送、未合并、未触碰 `local/develop`；被核对工作树 `git status` 干净。
- **交付**：本小节仅向本工作树 `QUALITY.md` 追加（不新开编号，§27 预留）；未修改业务代码与迁移、未推送、未合并、未建 PR；`git status` 仅 ` M QUALITY.md`。

## 27 2026-12-31 店铺装修 P0 券链路整改（第 1 批）独立验收（后端 `f7e1375` + 前端 `e3afbbf`；分支 `fix/1-coupon-chain` / `fix/1-coupon-web`；基线 `origin/main` `80b6a6a`）

> 编号说明：§26.7.5 / §26.8.3 曾为 2-5 预留 §27；因 2-5 尚未启动，本节（券链路第 1 批）占用 §27，**2-5 顺延为 §28**。

### 27.1 结论（先写）

- **验收口径 1 / 2 / 3 在本机隔离环境端到端实测全部通过**；后端券校验契约与 TECH §31.2 逐项一致；03 报告的 `decoration_tests` **53/0**、`marketing_tests` **16/0** 与 04 报告的前端 **273 条**、typecheck、lint 均已独立复现（0 回退）。
- **P0：无。P1：1 项（条件性，发布前置决策项，非代码缺陷）**——券选择器与已选券名卡片依赖 `marketing:read`；内置角色中**仅超管**同时具备 `decoration:edit/publish` 与 `marketing:read`，未授权角色下口径 1（选 3 张券回显 3 张券名卡片）不可达，须负责人先决策授权或另批只读券查询接口。**P2：5 项**（文档缺项 2、预检过期 1、UI 不可构造「不存在券」1、详情接口额外查询 1）。
- 未修改任何业务代码与迁移；未推送、未合并、未建 PR；本节仅向前端工作树 `QUALITY.md` 追加。

### 27.2 对象与范围核对

| 项 | 后端 | 前端 |
|---|---|---|
| 工作树 | `C:\My_Project_Leo\TraeStage3\wt\fix-1-coupon` | `C:\My_Project_Leo\TraeStage3\wt\fix-1-coupon-web` |
| 分支 / HEAD | `fix/1-coupon-chain` / `f7e137560405dbf85f1c43f73b784915a17c2bf1` | `fix/1-coupon-web` / `e3afbbf159750ef2bdcb359439afa3fcbe42d188` |
| 基线 | `origin/main` = `80b6a6a1daa0fa8136b53274462d988f650b95eb`（`merge-base --is-ancestor` exit 0） | 叠在 `f7e1375` 之上（`git log` = `e3afbbf → f7e1375 → 80b6a6a`） |
| 改动 | 8 文件 / +1231 −4（含 `TECH.md` §31） | 15 文件 / +1280 −84 |
| Rust 改动 | 有（`crates/domain`、`crates/infra`、`crates/api/tests`） | **0**（`git diff f7e1375 e3afbbf -- '*.rs' Cargo.toml Cargo.lock migrations` 为空） |
| 工作区 | 干净（`git status --porcelain` 空） | 干净（验收前为空；本节写入后仅 ` M QUALITY.md`） |

### 27.3 验收口径实测（隔离环境端到端）

环境（均为本轮自建，未触碰他人容器/库）：隔离 PostgreSQL 容器 `qa05-coupon-pg`（`127.0.0.1:55450`，`postgres:17.12`，`max_connections=300`、`max_locks_per_transaction=256`，自建角色 `qa05coupon`，`migrate.exe` 全新迁移）；后端 `wt\fix-1-coupon\target\debug\shop-api.exe`（`f7e1375` 构建产物，`127.0.0.1:8080`，`APP_ENV=development`，微信/支付 mock，Redis 未配置降级 `NoopCache`）；后台前端 `vite` `127.0.0.1:15173`（`API_PROXY_TARGET=8080`）；无头 Chrome 1440×960。数据：8 张券（`#1..#7` 启用进行中、`#8` 停用）+ 1 张已结束 `#9` + 1 张未开始 `#10`；页面 `micro_page#1`。

| 口径 | 实测 | 证据 |
|---|---|---|
| 1. 选 3 张券回显 3 张券名卡片 | 通过：选择器计数「已选 3 / 6 张」→ 属性面板 3 张券名卡片 `["QA券1","QA券2","QA券3"]`（含面额/门槛/有效期/状态标签，无「券模板 #ID」）；保存 200 且 `warnings=[]` | `e2e-qa.log`、`qa-01-picked-3.png` |
| 1. 第 7 张不可选 | 通过：选满 6 张后第 7、8 行 `class="dec-picker-row is-disabled"`、`data-selectable="false"`，提示「已选满 6 张，其余券置灰不可选」；点击第 7 张计数仍为「已选 6 / 6 张」 | `e2e-qa.log`、`qa-02-limit-7th-grey.png` |
| 2. 停用券保存阻断 + 定位 | 通过：`PATCH /admin/pages/1` → **400 `COUPON_DISABLED`**，`message="第 1 个区块 · 优惠券 → #8 已停用"`，`field="blocks[0].props.coupon_template_ids"`，`details={block_index:0, block_no:1, block_type:"coupon", block_key, coupon_template_id:8, location, stage:"save"}`；编辑器横幅显示同一定位并提供「定位到区块与券」 | `e2e-qa.log`、`qa-03-save-blocked.png` |
| 2. 停用券发布阻断 + 定位 | 通过：草稿保存后由后台停用 `#1` → `POST /admin/pages/1/publish` → **400 `COUPON_DISABLED`**，`stage="publish"`、`location="第 1 个区块 · 优惠券 → #1"`；发布弹层显示 `publish-error-location` 与定位按钮；未生成 `page_version` | `e2e-qa2.log`、`qa-04-publish-blocked.png` |
| 3. 预览与小程序同源、无裸 ID | 通过：恢复启用后发布 200（`version_no=2`）；`GET /api/page/1` 返回 `props.coupons[6]`（`template_id/name/amount/threshold/valid_type/valid_to(+08:00)/state` 齐全，金额为分）；预览页 `preview-coupon-name` = `["QA券1".."QA券6"]`、`preview-coupon-amount` = `["¥10".."¥60"]`，页面全文无「券模板 #」 | `e2e-qa2.log`、`qa-05-preview.png` |
| 附加：未开始/已结束只警告不阻断 | 通过：保存 200，`warnings` 2 条且按区块内券顺序 `COUPON_ENDED(#9)` → `COUPON_NOT_STARTED(#10)`；编辑器黄色横幅 2 条 + 各带「定位到区块与券」+ 已选卡片状态标签「已结束 / 未开始」+ 左侧结构列表 `is-warning` 高亮 | `e2e-qa3.log`、`qa-06-warnings.png` |

### 27.4 后端契约核对（对照 TECH §31.2 / §31.3）

| 核对项 | 结论 | 落点 |
|---|---|---|
| 错误码与 HTTP | 一致：不存在 → 404 `COUPON_TEMPLATE_NOT_FOUND`；停用 → 400 `COUPON_DISABLED` | `service.rs::coupon_ref_error`、`coupon.rs:203` |
| `details` 定位字段 | 一致：`block_index`(0 基) / `block_no`(1 基) / `block_type="coupon"` / `block_key`(字符串或数字转字符串，无则省略) / `coupon_template_id` / `location` / `stage`；`field` 固定 `blocks[{i}].props.coupon_template_ids` | `service.rs:3429-3462` |
| `location` 文案 | 一致：`第 {N} 个区块 · 优惠券 → #{ID}`（`coupon_block_location`） | `domain/decoration.rs:126` |
| 首个不通过定位 | 一致：区块顺序 → 区块内券数组顺序（`coupon_block_sets` + 去重保序） | `service.rs:1703-1745` |
| warnings 只警告不阻断 | 一致：`upcoming/ended` 且 `status='enabled'` 才产生；`page_detail` / `preview_page` / `publish_page` 均返回，查询失败降级空数组 | `service.rs:1422-1450`、`build_coupon_warnings` |
| 预览 `props.coupons[]` 字段 | 与领券中心 `CouponCenterItem` 的 10 个同名字段（`template_id/name/type/amount/threshold/valid_type/valid_from/valid_to/valid_days`）逐字一致；`status`/`state` 为**增量**字段（`CouponCenterItem` 无此二者，见 P2-2） | `domain/decoration.rs:91-110` vs `domain/marketing.rs:931-952` |
| 金额分 / 北京时间 | 一致：`amount`/`threshold` 为分（`i32`）；`valid_from`/`valid_to` 走 `serde_beijing_opt` 输出 `+08:00`（实测 `2027-12-31T23:59:59+08:00`） | `domain/time.rs:39-51` |
| 停用券过滤 | 一致：渲染仅保留 `status='enabled'`（`active_coupon_template_ids`），过滤后为空整块隐藏且 `degraded=true`；未开始/已结束仍渲染并附 `state` | `coupon.rs:1026-1041`、`service.rs:2739-2777` |
| ≤6 张上限 | 一致：`MAX_COUPON_ITEMS=6`，超限 400 `COUPON_LIMIT`（在券引用校验之前执行） | `domain/decoration.rs:26,1230-1235` |
| 发布幂等早退 / 回滚不校验 | 一致：op_key 命中与「已发布且无未发布改动」两条早退均 `warnings: []` 且不重跑券校验；`rollback` 不重跑券校验、`warnings: []` | `service.rs:927-978`、`1180-1186`、`1339-1350` |
| 仅携带 `blocks` 的保存触发校验 | 一致：`req.blocks` 为 `None`（仅改名）时不重校验既有草稿 | `service.rs:653-661` |
| 网关未联通降级 | 一致：`is_connected()==false` 时跳过券校验且不产生 warning；生产装配为已联通 `MarketingCouponGateway` | `service.rs:1426`、`1703`；`api/state.rs:121-130` |
| 存量扫描 | §31.4 只读口径与 SQL 复核无误；本机 `stage_local` 为 0 引用空清单，**非生产/UAT 存量**（未测项） | `TECH.md` §31.4 |

### 27.5 前端核对（15 文件）

- 选择器 `CouponPickerDialog.vue`（新增）：`max=MAX_COUPONS(6)`；`isFull` 时未选行 `is-disabled` + `data-selectable="false"`；`toggle()` 超限仅提示「最多选择 6 张券，第 7 张不可选（超出返回 400 COUPON_LIMIT）」不新增；按券名搜索复用 `GET /admin/marketing/coupons`（不传 `status`，可展示停用券供存量整改）；已选项以券名卡片回显。
- 已选券名卡片 / 定位：编辑器 `dec-coupon-picked` 显示券名 + 面额/门槛/有效期 + 状态标签，缺失券显示「已失效券模板 #ID」（带前缀，非裸 ID）；阻断错误与黄色警告均提供「定位到区块与券」并高亮（`is-error` / `is-warning`）。
- 模板 ID 列与复制：`MarketingCouponsView.vue` 列表新增「模板 ID」列 + 复制按钮（表头 8→9 列、`InventoryTableState :columns="9"` 同步），编辑弹窗同样展示并可复制。
- DEC-E-15 收进技术详情：编辑器券区块 `<details data-testid="coupon-tech-details">` 内说明，面板主文案精简为「引用营销券模板；停用或未联通时小程序端隐藏」。
- 发布弹层：`publish-check-summary` 显示 `{{passCount}} / {{checks.length}} 通过`（实测 11/12、12/12）；券检查项、警告框均带「定位」；发布失败解析 `details` 显示 `publish-error-location`。
- 预览与小程序同源：`BlockPreviewCard.vue` 优先用后端 `props.coupons`，回退编辑器券缓存，最终回退**无裸 ID** 的占位卡；小程序 `utils/decoration.ts::toCouponCardViews` 读 `props.coupons`，复用 `utils/marketing.ts` 的 `money/couponConditionText/couponValidityText`，`index.wxml` 改用与领券中心相同的 `mk-coupon*` 类（`app.wxss` 第 1 行 `@import "styles/marketing.wxss"`，样式全局可用），保留 `id: template_id` 兼容 `wx:key="id"`；旧缓存无 `coupons` 时回退占位卡且不展示裸 ID（单测断言 `not.toContain('券模板 #')`）。
- 未改 Rust 代码：见 §27.2；无裸 ID 回显路径：全仓扫描 `券模板 #` 仅剩单测断言与「已失效券模板 #ID」前缀文案。

### 27.6 独立复现的门禁与测试（证据目录 `C:\My_Project_Leo\TraeStage3\wt\evidence-qa-1-coupon\`，工作树外）

| 项 | 命令 | 结果 | 证据 |
|---|---|---|---|
| 后端券链路 | `cargo test -p shop-api --test decoration_tests --locked --offline -- --test-threads=3`（隔离库） | **53 passed / 0 failed**（14.62s，`skip integration test` 计数 **0**） | `decoration-tests.log` |
| 后端营销回归 | `cargo test -p shop-api --test marketing_tests --locked --offline -- --test-threads=3`（隔离库） | **16 passed / 0 failed**（10.27s，skip 计数 **0**） | `marketing-tests.log` |
| 前端单测 | `npx vitest run --reporter=dot` | **38 文件 / 273 passed / 0 failed**（1.40s） | `web-vitest.log` |
| 前端类型 | `npm run typecheck`（admin-web `vue-tsc` + miniprogram `tsc` ×2） | **exit 0** | `web-typecheck.log` |
| 前端静态 | `npm run lint` | **exit 0**（0 problem） | `web-lint.log` |
| 端到端 | `node e2e-qa.mjs` / `e2e-qa2.mjs` / `e2e-qa3.mjs`（真实后端 + 真实后台前端 + 无头 Chrome） | 阶段 1 **19/19**、阶段 2 **15/17**（2 项为脚本等待无变更保存的假失败，见下）、阶段 3 **7/7** | `e2e-qa*.log`、`qa-e2e-results*.json`、`qa-0*.png` |

- **验收方法学备注（重要）**：`crates/api/tests/common/mod.rs::require_env` 在未设置 `TEST_DATABASE_URL`/`DATABASE_URL` 时打印 `skip integration test` 并直接返回，测试仍报 `ok`。本轮首次运行即命中该假绿（53 passed / 0.01s），**已作废**，改用自建隔离库重跑并核对 skip 计数为 0 后才采信 53/0、16/0。建议后续验收一律核对 skip 计数（本条为既有机制，非本批缺陷）。
- 阶段 2 的 2 项 FAIL 为脚本问题：草稿已与线上一致时点击「保存草稿」不产生 `PATCH`，`waitForResponse` 超时；产品行为正常（同轮发布 200、券名卡片与预览均通过）。

### 27.7 缺陷分级

**P0：无。**

**P1-1（条件性，发布前置决策项，非代码缺陷）**：券选择器与已选券名卡片依赖 `marketing:read`（`GET /admin/marketing/coupons` 与 `/admin/marketing/coupons/{id}` 均 `require_permission(PERM_MARKETING_READ)`，见 `crates/infra/src/marketing/coupon.rs:110,193`）。迁移内置角色中**只有超管（role 1）同时具备 `decoration:edit`/`decoration:publish` 与 `marketing:read`**（role 5 有 `decoration:read`+`marketing:read` 但无编辑/发布；role 2/3/4 均无装修编辑权）。若装修编辑角色未授予 `marketing:read`：选择器列表 403（显示「优惠券列表加载失败」），`resolveMissingCoupons` 对 403 不标记缺失、券名卡片长期显示「优惠券（券信息加载中…）」，**验收口径 1 不可达**；保存/发布阻断与定位仍由后端保证，不受影响。TECH §31.6 第 1 条已将其列为待决（「授权角色」或「另批新增装修范围只读券查询接口」），本批前端按该接口实现但未闭环。**发布前须由负责人决策**；本轮以超管身份实测口径 1/2/3 全部通过。

**P2（不阻断）**

1. **P2-1**：`PROGRESS.md` 无本批（第 1 批券链路）任何条目（全文无「券」相关任务登记）。按指示**未代写**。
2. **P2-2**：`TECH.md` §31 标题与范围写明「仅后端侧」，前端批次 15 个文件的落点未在 TECH.md 增补（§31.6 对接清单可覆盖，但无实现落点与验收记录）；另 §31.2.3 表格称 `coupons[]` 字段「与领券中心 `CouponCenterItem` 同名字段口径一致」，而 `status`/`state` 并非 `CouponCenterItem` 字段（属增量字段），措辞建议修正为「10 个同名字段一致 + `status`/`state` 增量」。
3. **P2-3**：发布弹层预检为展示用且券状态缓存不刷新——实测券 `#1` 在后台被停用后，弹层仍显示「12 / 12 通过」，随后服务端 400 阻断并给出定位（阻断与定位正确，仅预检过期）。建议发布前刷新券状态或在弹层明示「以服务端校验为准」。
4. **P2-4**：编辑器移除手工券 ID 输入后，UI **无法再构造「引用不存在的券」**，该场景仅由后端覆盖（`dec_coupon_save_and_publish_block_missing_or_disabled_with_location` 已覆盖 404 + 定位）；存量草稿仍会被后端阻断并定位。
5. **P2-5**：`GET /admin/pages/{id}`（详情）与预览每次请求都会额外查询券模板以计算 `warnings`（`coupon_warnings_for_blocks`），当前无缓存；单页券数 ≤6×区块数，开销可接受，仅记录。

### 27.8 未测项与交付

- **未测**：clippy / fmt 独立复跑（03 报告 `cargo fmt --check` 与 `clippy -D warnings` 通过、日志 `wt\evidence\coupon-clippy.log`，本轮未复跑）；全量工作区测试与迁移测试；压测（无获批并发/停止线）；全量 `npm run test:e2e`；小程序真机 / 微信开发者工具渲染（本轮仅验证服务端 `/api/page` 的 `props.coupons`、视图模型单测与 WXML/WXSS 同源类名）；「引用券不存在」的 UI 端到端（见 P2-4）；生产 / UAT 存量只读扫描（需另行授权）。
- **环境**：隔离容器 `qa05-coupon-pg`、后端 `shop-api`（8080）、`vite`（15173）在验收完成后已停止；种子超管仅写入该隔离库（`admin_user` 1 条，Argon2id + AES-256-GCM，脚本 `seed-admin.mjs` / `seedtool/`），未连接任何云端、生产或他人库，未读取他人凭据。

### 27.9 权限整改（B-lite）复验（2026-12-31；被复核 HEAD `b9b2a37` = merge `c3416b4` + `35dc9de`；分支 `fix/1-coupon-web`）

#### 27.9.1 结论（先写）

- **P1-1 闭合**：券模板列表/详情只读接口已按 B-lite 接受 `marketing:read` 或 `decoration:edit` 任一；**独立实测权限矩阵 48/48 与预期一致**（6 账号 × 8 接口，真实角色 + 真实会话，非测试桩），**未发现任何写接口或其他营销接口被放宽**，`require_coupon_read` 调用点恰为 2 个只读接口。
- 复现：`decoration_tests` **53/0**、`marketing_tests` **17/0**（含新增 `mkt_coupon_read_permission_b_lite_matrix`），`skip integration test` 计数均为 **0**。
- 前端文件相对 `e3afbbf` **零差异**（`git diff e3afbbf b9b2a37 -- admin-web miniprogram` 为空）→ §27.5 前端口径结论仍适用，本轮未重跑前端 vitest/typecheck/lint。
- **P2-1 关闭**（`PROGRESS.md` §1M 已补）；**P2-2 字段措辞关闭并更正本节笔误**（见 §27.9.5）；P2-2 剩余（§31.2.1 标题「后端无改动」与前端落点未增补）、P2-3 / P2-4 / P2-5 仍开放；**新增 P2-6**（§1M 提交号与合并方向表述）。
- 矩阵成立、无权限放宽到写接口，**无需停下报告**。

#### 27.9.2 范围与代码核对

- 合并对象：`b9b2a37` 双亲 = `c3416b4`（本节 §27）+ `35dc9de`；`git diff 35dc9de b9b2a37 -- crates migrations Cargo.toml Cargo.lock` 为**空**（Rust 与迁移一致），`git diff --stat f7e1375 35dc9de` = 5 个 Rust 文件 + `PROGRESS.md` + `TECH.md`（无 `Cargo.toml`/`Cargo.lock`/迁移）；被复核工作树 `git status` 干净。
- 判定：`can_read_coupon_templates(actor) = actor.has(PERM_MARKETING_READ) || actor.can_decoration_edit`（`has` 含超管旁路；`can_decoration_edit` 来自 `principal.has_permission(PERM_DECORATION_EDIT)`，`AdminMarketingActor` 仅 `crates/api/src/marketing/admin.rs:16` 一处构造）。
- 落点：`require_coupon_read` 仅 `crates/infra/src/marketing/coupon.rs:110`（`coupon.list`）与 `:186`（`coupon.read`）；拒绝路径与 `require_permission` **同构**（`write_denied_log`，`module='marketing'`、`object_type='coupon_template'`、`result=0`、`error_code='FORBIDDEN'`，返回 403）。
- 未放宽：创建/编辑/启用/停用/发放仍 `require_permission(PERM_MARKETING_COUPON …)`（diff 未触及）；`ads.rs:33`（`ad.list`）、`coupon.rs:722`（`coupon_grant.list`）、`exchange.rs:1099`（`exchange_order.list`）仍 `PERM_MARKETING_READ`；全仓检索 `require_coupon_read` / `can_read_coupon_templates` 调用点仅上述 2 处。

#### 27.9.3 独立权限矩阵实测（真实角色 + 真实 `/admin/auth/login` 会话）

环境：隔离库 `qa05-coupon-pg`（沿用 §27.3 数据）、`shop-api`（`35dc9de` 构建产物，`127.0.0.1:8080`）；自建 5 个非超管角色（`qa_dec_edit`=decoration:edit、`qa_dec_read`=decoration:read、`qa_none`=无权限、`qa_mkt_read`=marketing:read、`qa_mkt_coupon`=marketing:coupon）+ 超管，账号经 `seed-accounts.mjs` 写入（Argon2id + AES-256-GCM，仅本隔离库）。

| 账号（角色权限） | 券列表 | 券详情 | 创建 | 停用 | 启用 | 发放记录 | 广告 | 兑换单 |
|---|---|---|---|---|---|---|---|---|
| 仅 `decoration:edit` | **200** | **200** | 403 | 403 | 403 | 403 | 403 | 403 |
| 仅 `decoration:read` | 403 | 403 | 403 | 403 | 403 | 403 | 403 | 403 |
| 无权限 | 403 | 403 | 403 | 403 | 403 | 403 | 403 | 403 |
| 仅 `marketing:read` | 200 | 200 | 403 | 403 | 403 | 200 | 200 | 200 |
| 仅 `marketing:coupon` | 403 | 403 | 200 | 200 | 200 | 403 | 403 | 403 |
| 超管 | 200 | 200 | 200 | 200 | 200 | 200 | 200 | 200 |

- **48/48 与预期一致**（`MATRIX_CHECKS=48 FAILED=0`）；「仅 marketing:read」读写行为与基线一致；「仅 marketing:coupon」读仍 403（未因 B-lite 变化）。
- 失败日志：`operation_log` 中 `action IN ('coupon.list','coupon.read') AND result=0 AND error_code='FORBIDDEN'` 共 **6 条**（仅装修读 / 无权限 / 仅券管理 各 2 条，`actor_name`/`actor_role` 正确、`object_type='coupon_template'`）；写接口与其余读接口拒绝日志各 4 条。
- 证据：`r2-permission-matrix.json`、`r2-matrix.log`（`wt\evidence-qa-1-coupon\`）。

#### 27.9.4 门禁复现

| 项 | 命令 | 结果 | 证据 |
|---|---|---|---|
| 后端券链路 | `cargo test -p shop-api --test decoration_tests --locked --offline -- --test-threads=3` | **53 passed / 0 failed**（13.01s，skip 计数 **0**） | `r2-decoration-tests.log` |
| 后端营销（含新矩阵用例） | `cargo test -p shop-api --test marketing_tests --locked --offline -- --test-threads=3` | **17 passed / 0 failed**（10.08s，skip 计数 **0**，含 `mkt_coupon_read_permission_b_lite_matrix`） | `r2-marketing-tests.log` |

#### 27.9.5 文档核对

- `PROGRESS.md` §1M：已补本批三段（后端 / 前端 / 权限 B-lite）→ **P2-1 关闭**；但前端行写 `fix/1-coupon-web`：`c3416b4`、「待并入 `fix/1-coupon-chain`」，实际前端功能提交为 `e3afbbf`、当前 HEAD `b9b2a37` 已由 `fix/1-coupon-chain` 合入；后端行只写 `f7e1375`（「本批权限提交紧随其后」）未写 `35dc9de` → **P2-6（新增）**。
- `TECH.md` §31.2.1 权限行：与代码一致（两读接口 `marketing:read` 或 `decoration:edit`；写接口不变；无权限 403 + 失败日志）；但该小节标题仍为「复用既有接口，**后端无改动**」，与本批已改这两口鉴权不符 → **P2-2 剩余项**。
- `TECH.md` §31.2.3：表头改为「与领券中心 `CouponCenterItem` 同名字段一致；`status`/`state` 为增量字段」，对齐方案写明「同名字段 9 个 + `status`/`state` 增量（共 11 字段）」。经核对结构体：`CouponCard` 11 字段、`CouponCenterItem` 17 字段且**无** `status`/`state`，交集为 `template_id/name/type/amount/threshold/valid_type/valid_from/valid_to/valid_days` **9 个** → **03 表述正确；本节 §27.4 原写「10 个同名字段」为笔误（列举名称亦为 9 个），以 03 为准，P2-2 字段措辞部分关闭**。
- `TECH.md` §31.6 第 1 条：已改为「已按负责人确定的 B-lite 方案解决权限问题……无未决项」，与代码一致 ✓。

#### 27.9.6 缺陷状态

- **P0：无。P1：P1-1 闭合，本轮无新增。**
- **P2**：P2-1 **关闭**；P2-2 **部分关闭**（字段措辞关闭并更正 §27.4 笔误；剩余「§31.2.1 标题『后端无改动』与实际不符」+「TECH 未增补前端实现落点」）；P2-3（发布弹层预检可过期）、P2-4（UI 无法构造「不存在券」）、P2-5（详情/预览每次额外查询券模板）**仍开放**；**P2-6 新增**（`PROGRESS.md` §1M 提交号与合并方向表述待更新）。
- **未测项（本轮）**：clippy / fmt 仍未独立复跑；全量工作区 / 迁移测试、压测、全量 e2e、小程序真机、生产/UAT 存量扫描同 §27.8；前端 vitest / typecheck / lint 本轮未重跑（前端文件零差异，沿用 §27.6 结果）。

#### 27.9.7 交付

- 本小节仅向前端工作树 `QUALITY.md` 追加 §27.9；未修改业务代码与迁移；未推送、未合并、未建 PR；`git status` 仅 ` M QUALITY.md`。
- 环境：隔离容器 `qa05-coupon-pg` 与 `shop-api`（8080）在本轮复验后已停止；新增 5 个 QA 角色/账号仅写入该隔离库，未连接云端、生产或他人库。
- **交付**：本节仅向前端工作树 `QUALITY.md` 追加 §27；未修改业务代码与迁移；未推送、未合并、未建 PR；`git status` 仅 ` M QUALITY.md`。

## 29 2026-12-31 店铺装修 P0/P1 预览与链接整改（第 2 批）独立验收（分支 `fix/2-preview-links`；被验 HEAD `5be88b2` = 代码 `981d5e3` + 文档 `5be88b2`；基线 `origin/main` `f5c2377`；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-2-preview`；**本轮在 P1 确认后停止，门禁未跑完**）

### 29.1 结论（先写）

- **不通过，阻断**：P0 = 0；**P1 = 2（P1-1、P1-2，均为本批新引入）**；P2 = 5。按负责人「发现 P0/P1 立即停下报告」，本轮在 P1 确认后停止，`typecheck` / `lint` / 单测 275 条复核 / 构建 / 三条口径端到端**均未执行**（见 §29.5）。
- 口径 1（已发布且无未发布修改 → 默认线上、发布按钮禁用、不出现「直到点击发布」蓝条）：**代码判定成立**（`DecorationPreviewView.vue:96-97` 按 `preview.unpublished` 定 mode；`:163` 发布按钮 `:disabled="!canPublish || !preview.unpublished"`；`:178` 蓝条 `v-if="preview.unpublished"`），但**新标签页入口进不了预览**（P1-1）→ 口径 1 的「进预览」在真实浏览器不成立。
- 口径 2（图片区块选 coupon 未选目标 → 保存被前端拦截，底部提示不再出现旧目标 #5039）：**静态核对通过**（`DecorationEditorView.vue:172-180` 保存拦截、`PublishPageDialog.vue:129-135` 发布拦截、`decoration.ts:600-638` 校验、`LinkPicker.vue:100-111` 切换类型清空 `target_id`、`decoration.ts:583-589` `describeLink` 无 id 时只输出「优惠券」）；未做端到端实测。
- 口径 3（四处下拉中文一致、coupon 显示「优惠券」）：**文案一致通过**（`decoration.ts:540-549` 单一 `NAV_TARGET_LABELS`，四处均经 `LinkPicker.vue:135` 渲染，区块 3 处 + 底导 1 处确为同一组件）；但**底导新增 coupon 选项与后端白名单冲突**（P1-2）。

### 29.2 范围核对

- `git rev-parse --abbrev-ref HEAD` = `fix/2-preview-links`；`HEAD` = `5be88b2810ec7b89eda66ee6a0c912903722bc27`；`origin/main` = `f5c2377ed905d897ab59106fe0b43f6c96773821`；`git status --porcelain` 干净、无未跟踪文件；`git log --oneline origin/main..HEAD` = 2 个提交（`981d5e3` 代码、`5be88b2` 文档），未推送未合并。
- `git diff --name-status origin/main...HEAD` = 10 个前端文件（新增 `LinkPicker.vue`、删除 `LinkTargetInput.vue`、改 `PublishPageDialog.vue` / `decoration.css` / `decoration06.test.ts` / `decoration.ts` / `DecorationEditorView.vue` / `DecorationNavView.vue` / `DecorationPagesView.vue` / `DecorationPreviewView.vue`）+ `PROGRESS.md` + `TECH.md`；**无后端、无迁移、无 `Cargo.toml`/`Cargo.lock` 改动**，与声明一致。
- 全仓检索 `LinkTargetInput` 仅剩 `TECH.md:3099` 文字引用，无残留 import。

### 29.3 缺陷分级与证据

**P1-1 新标签页预览入口丢失登录会话，预览落到登录页（口径 1「进预览」不成立）**

- 证据链：
  - `admin-web/src/stores/session.ts:4,14-28,53`：token 仅存 `window.sessionStorage`（`hope.admin.token`）；`:257-260` `authHeaders()` 只读内存 token，无 cookie / localStorage 兜底。
  - `admin-web/src/App.vue:117-125`：未认证时对任何非登录路由立即 `navigate('/admin/login', { redirect: route.fullKey, code: 'UNAUTHORIZED' }, { replace: true })`。
  - `admin-web/src/views/DecorationEditorView.vue:766`、`admin-web/src/views/DecorationPagesView.vue:290`：预览入口改为 `<a :href="buildPreviewUrl(...)" target="_blank" rel="noopener">`。
  - 实测（见 §29.4）：本机 Chrome headless 下新标签页 `window.opener === null` 且 `sessionStorage` 为空，普通 `target="_blank"`（无 `rel`）结果相同。
- 影响：编辑器与列表页点「预览」→ 新标签页无会话 → 跳登录页，须重新登录才能看到预览；口径 1 的默认线上模式、发布按钮禁用、蓝条隐藏均无法在新标签页直接验证。「不丢失编辑现场」仍满足，但预览不可达。
- 处置建议（供决策，本轮未改代码）：会话跨标签页可用需先评估安全影响（`sessionStorage` → `localStorage` 会扩大 XSS 暴露面与持久化风险）；替代方案为同页打开并保留编辑态，或一次性票据；不在本轮代为选择。

**P1-2 底部导航新增「优惠券」选项，后端白名单不含 coupon → 保存/发布导航必然 400**

- 证据链：
  - `admin-web/src/utils/decoration.ts:552` `BASE_LINK_TYPES` 含 `coupon`；`:560-569` `linkTypesForCapabilities`；`admin-web/src/views/DecorationNavView.vue:218-231` 底导使用 `LinkPicker :community :mine :cart` → 类型集合含 `coupon`。
  - `admin-web/src/utils/decoration.ts:540-549` `NAV_TARGET_LABELS` 本批新增 `coupon`；`:667-673` `validateNavClient` 以该表为白名单 → 客户端对底导 `coupon` 放行（并要求 `target_id > 0`）。
  - 后端 `crates/domain/src/decoration.rs:1459-1470`：`normalize_nav_items` → `normalize_link` 白名单 = `page/product/category/community/mine/cart/product_list`（**无 coupon**）→ 400 `LINK_INVALID`「不支持的跳转目标类型: coupon」；`crates/infra/src/decoration/service.rs:2064`（底导保存 `ValidationStage::Draft`）与 `:2168`（底导发布 `ValidationStage::Publish`）均经 `prepare_nav_items*` → `normalize_nav_items`（`:2002`）。
  - 基线对照：`origin/main` 的 `NAV_TARGET_LABELS` 无 `coupon`，底导不可选 coupon，前后端一致；本批引入不一致。
- 影响：运营在底导选「优惠券」并填券 ID → 客户端校验通过 → 保存/发布导航被后端 400 拒绝，导航无法保存/发布；不产生脏数据（后端拒绝），但为必然失败的新选项。
- 需决策：底导移除 `coupon`（保持后端白名单），或后端补 `coupon` 白名单并同步券目标校验；本轮不代为选择。

**P2-1 文档「后端 coupon 缺目标不拦截、需单独立项」与代码不符；真实缺口是券目标存在性/状态不校验**

- `crates/domain/src/decoration.rs:690-701`：`normalize_link` 对 `page|product|category|coupon` 缺 `target_id > 0` 已返回 400 `LINK_INVALID`「跳转目标需提供有效的 target_id」；区块保存 `crates/infra/src/decoration/service.rs:656`（`ValidationStage::Draft`）与发布 `:991-996`（`ValidationStage::Publish`）均经 `normalize_blocks` → `normalize_link`。
- 因此 `TECH.md` §32.2 / §32.3 与 `PROGRESS.md` §1N 关于「后端 `validate_link_target_on` 对 coupon 缺目标不拦截，本轮仅前端双拦截，服务端硬约束待另行立项」的表述不准确：**服务端硬约束已存在**，前端双拦截为同向冗余（可保留，提示更友好）。
- 真实缺口：`crates/infra/src/decoration/service.rs:1847` `validate_link_target_on` 对 `coupon` 为空操作（`page`/`product`/`category` 均查库），故券跳转目标**可指向不存在或已停用的券模板**并通过保存与发布；前端 `LinkPicker.vue:158-168` coupon 目标为自由数字输入，无存在性校验。
- **风险等级 P2，不阻断**；是否单独立项由负责人决定：建议**不为「coupon 缺目标」立项**（后端已拦截）；若要补「券目标存在性/停用校验」再单独立项。

**P2-2 `findInvalidBlockLinks` 把 `NAV_TARGET_LABELS` 之外的类型一律判为「跳转类型无效（400 LINK_INVALID）」并阻断保存与发布**

- `admin-web/src/utils/decoration.ts:600-631`；`DecorationLink` 联合类型含 `path`（`admin-web/src/api/decoration.ts:12`），`describeLink`（`decoration.ts:586`）与小程序 `miniprogram/src/utils/decoration.ts:99,349` 均支持 `path`，后端 `validate_link_target_on`（`service.rs:1847`）亦放行 `path`。
- 区块接口白名单（`decoration.rs:929` 轮播、`:981` 图片、`:1286` 公告）不含 `path`，故仅存量/直写数据可能触发；**存量数据未核查**（未连库）。提示文案与后端实际错误语义可能不一致。

**P2-3 `LinkPicker` 模块级缓存无失效**：`LinkPicker.vue:47-49` `pageCache/productCache/categoryCache` 为模块级单例、四处共用且无失效机制；新建/发布页面、上架/下架商品、启用/停用分类后，同一会话内下拉不刷新（`pageCache.published` 与 `pageCache.all` 两份分别供区块与底导）。

**P2-4 预览页 `mode` 每次 `loadAll()` 被重置**：`DecorationPreviewView.vue:96-97` 在挂载、发布后（`:134`）、回滚后（`:140`）、重试（`:154`）均按 `unpublished` 重置 mode，覆盖用户手动切换的「草稿预览 / 线上已发布版本」。

**P2-5 `normalizeBlockLink` 语义变更**：`decoration.ts:575-580` 未知类型不再返回 `null` 而返回 `{ type, target_id: null }`；当前仅单测引用（`decoration06.test.ts`），无运行期调用方，后续复用前需确认。

### 29.4 复现与证据

| 项 | 方式 | 结果 |
|---|---|---|
| 分支 / HEAD / 基线 / 工作区 | `git rev-parse --abbrev-ref HEAD`、`git rev-parse HEAD`、`git rev-parse origin/main`、`git status --porcelain` | `fix/2-preview-links` / `5be88b2` / `f5c2377` / 干净 |
| 改动清单 | `git diff --name-status origin/main...HEAD` | 10 前端文件 + `PROGRESS.md` + `TECH.md`，无后端与迁移 |
| P1-1 新标签页会话 | 自写 CDP 探针（Node 24 内置 `WebSocket` + 本机 Chrome headless，隔离临时目录 `C:\Users\leooo\AppData\Local\Temp\qa2preview\probe.mjs`，未触碰仓库、数据库与生产数据） | `browser: Chrome/159.0.8154.113`；opener `token=TOKEN-ABC`；`RESULT noopener: {"title":"EMPTY_TOKEN","out":"token=null profile=null","openerIsNull":true}`；`RESULT plain: {"title":"EMPTY_TOKEN","out":"token=null profile=null","openerIsNull":true}` |
| P1-2 底导 coupon | 静态核对（前端类型集合与白名单 vs `normalize_nav_items` 白名单 + 保存/发布调用点） | 客户端放行、后端 400 `LINK_INVALID`（行号见 §29.3） |
| P2-1 后端 coupon 缺目标 | 静态核对（`normalize_link` + `prepare_blocks` 保存/发布调用点） | 保存与发布均 400 拦截，与 `TECH.md` §32.3 / `PROGRESS.md` §1N 表述不符 |
| 口径 1 / 2 / 3 代码判定 | 静态核对（`DecorationPreviewView.vue`、`DecorationEditorView.vue`、`PublishPageDialog.vue`、`decoration.ts`、`LinkPicker.vue`） | 判定逻辑与文案成立（口径 1 受 P1-1 阻断、口径 3 受 P1-2 影响） |

### 29.5 未测项（如实）

- `npm run typecheck` / `npm run lint` / `npm run test -- --run`（275 条复核）/ `npm run build --workspace=admin-web`：**未执行**。原因：(1) 按负责人「发现 P0/P1 立即停下报告」，P1 确认后停止；(2) 本工作树及全部上级目录无 `node_modules`（仅主仓 `hope_rust_traeteam_1220\node_modules` 存在，非本工作树上级），执行需先 `npm install`（网络 + 磁盘 + 内存重负载），未擅自安装。
- 三条口径端到端（本地前后端 + 无头浏览器）：**未执行**（同上；未起后端与数据库）。
- 后端 Rust 测试：**未执行**（本批无后端改动；P2-1 涉及的 coupon 缺目标事实仅静态核对）。
- 存量数据是否含 `path` 区块链接（P2-2）：**未核查**（未连库）。
- 未推送、未合并、未建 PR；未修改任何业务代码或迁移；未创建隔离容器、数据库或账号。

### 29.6 交付

- 仅向本工作树 `QUALITY.md` 追加 §29；`git status` 仅 ` M QUALITY.md`；提交到 `fix/2-preview-links`，未推送、未合并。
- 浏览器探针仅使用本机 Chrome headless 与系统临时目录，脚本与输出不在仓库内。

### 29.7 P1 整改复验（2026-12-31；被复核 HEAD `e5cdf6d` = P1 整改代码 + 文档纠错；基线 `origin/main` `f5c2377` 不变；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-2-preview`）

#### 29.7.1 结论（先写）

- **P1-1 闭合、P1-2 闭合；本轮无新增 P0/P1。** P2-1 关闭；P2-2 / P2-3 / P2-4 / P2-5 仍开放；新增 P2-6、P2-7。
- 三条验收口径**端到端全部通过**：本地构建产物 + 同源 stub API + 无头 Chrome 159，33 项断言全通过，另有会话迁移专项 1 项在全新浏览器配置下通过。
- 门禁全部通过：`typecheck`（admin-web + miniprogram）、`lint`、单测 **38 文件 / 278 passed**（与 04 报数一致）、`npm run build --workspace=admin-web`。

#### 29.7.2 范围与代码核对

- `git diff --name-status 5be88b2..e5cdf6d` = `admin-web/src/stores/session.ts`、`stores/__tests__/session.test.ts`、`utils/decoration.ts`、`utils/__tests__/decoration06.test.ts`、`components/decoration/LinkPicker.vue`、`views/DecorationEditorView.vue`、`views/DecorationNavView.vue` + `PROGRESS.md` + `TECH.md`（另含本节前一轮 `QUALITY.md`）；**无后端、无迁移**。
- P1-1（`session.ts`）：`storageOf` 统一 local/session；`readStorage` local 优先、session 兜底；`writeStorage` 写 local 后删除 session 同键；`removeStorage` 两处都删；`migrateLegacySessionStorage()` 在模块加载时对 `hope.admin.token` / `hope.admin.profile` 一次性迁移（local 已有值则保留 local）并删除旧值；`isExpiredAt` 用于初始化清理、`isAuthenticated` 与 `hasPermissionCode`。
- 401 / 退出链路：`App.vue:100-110` `onUnauthorized` → `clearSessionLocal()`；`session.logout()` 先 `clearSessionLocal()` 再调 `/admin/auth/logout`；后端 `crates/infra/src/settings/service.rs:936-942` 撤销会话（`admin_session.revoked_at`），`crates/api/tests/settings_tests.rs:1268-1271` 断言登出后同 token 返回 401 `SESSION_EXPIRED` → 其他标签页内存 token 失效后自动清理。
- token 暴露面：`admin-web/src/api/client.ts:135` 仅 `Authorization` 头 + 随机 `x-request-id`；`admin-web/src` 全量检索无 `console.*` 输出；E2E 断言 URL 与页面文本均不含 token。
- P1-2（`decoration.ts`）：`BASE_LINK_TYPES` 去掉 `coupon`，新增 `NAV_LINK_TYPES = page/product/category/product_list/community/mine/cart`，与后端 `normalize_nav_items` 白名单（`crates/domain/src/decoration.rs:1459-1470`）集合一致；`linkTypesForCapabilities` 改为 `coupon` 能力开关；`validateNavClient` 改用 `NAV_LINK_TYPES`（`decoration.ts:667-673`）；编辑器轮播/图片/公告传 `:coupon="true"`（`DecorationEditorView.vue:943 / 968 / 1101`），底导传 `:coupon="false"`（`DecorationNavView.vue:220`）；`NAV_TARGET_LABELS.coupon` 仍为「优惠券」，四处仍共用同一 `LinkPicker`。

#### 29.7.3 门禁复现（经授权在该工作树执行 `npm ci`）

| 项 | 命令 | 结果 |
|---|---|---|
| 依赖安装 | `npm ci --no-audit --no-fund` | 203 packages（按 `package-lock.json`） |
| 类型检查 | `npm run typecheck` | 通过（admin-web `vue-tsc` + miniprogram `tsc` ×2） |
| 静态检查 | `npm run lint` | 通过 |
| 单测 | `npm run test -- --run` | **38 文件 / 278 passed**（1.51s）；`session.test.ts` 2→5（+3），`decoration06.test.ts` 用例数不变（14，仅更新断言） |
| 构建 | `npm run build --workspace=admin-web` | 通过（`dist/assets/index-*.js` 1,322.79 kB） |

#### 29.7.4 端到端（本地构建产物 + 同源 stub API + 无头 Chrome）

环境：`127.0.0.1:8791` 静态服务 `admin-web/dist` 并同源 stub `/admin/*`、`/api/*`；Chrome/159.0.8154.113 headless；脚本与输出在系统临时目录（不在仓库内）。**非真实后端 / 数据库**，用于验证前端判定、路由、会话与拦截行为（是否发出请求以 stub 侧请求记录为准）。

| 场景 | 断言要点 | 结果 |
|---|---|---|
| S1 口径 1-A（`unpublished=false`，列表页新标签页） | 新标签页创建、直接进入预览未跳登录、读到 localStorage 会话（session 为空）、默认线上快照、发布按钮禁用、无「直到点击发布」蓝条、徽标「v3 · 与线上一致」 | 8/8 PASS |
| S1b 编辑器新标签页入口 | 新标签页创建、直接进入预览、读到会话 | 2/2 PASS |
| S2 口径 1-B（`unpublished=true`） | 默认草稿预览、蓝条出现、发布按钮可用 | 3/3 PASS |
| S3 口径 2 | 选中图片区块；先选 `page #5039`（前置态确认）；切 `coupon` 后目标清空、提示为「当前目标：优惠券」且无 5039；保存无 `PATCH /admin/pages/1` 请求且错误含「未选择跳转目标」且无 5039；页面全文无 5039；发布无 `POST /admin/pages/1/publish` 请求且错误含「未选择跳转目标」 | 9/9 PASS |
| S4 口径 3 | 图片 / 轮播 / 公告下拉均含「优惠券」且无英文标签；公告含社区 / 我的且无购物车；底导 7 项（微页面/商品/分类/商品列表/社区/我的/购物车）不含 coupon；四处标签全中文 | 4/4 PASS |
| S5 会话 | 过期会话两种存储清空并跳登录；退出后两种存储清空；恢复阶段 401 后两种存储清空；token 未出现在 URL 与页面文本 | 4/4 PASS |
| S5 迁移专项 | 全新浏览器配置下仅 seed `sessionStorage`：迁移后 localStorage 持有 token+profile、sessionStorage 两键为 `null`、保持登录态 | 1/1 PASS |

说明：首轮 E2E 中迁移断言在共享浏览器配置下显示 FAIL，经核为断言设计问题（同源 localStorage 已有值时按「local 优先」保留旧值、仅删除 sessionStorage 旧值，符合实现），已在全新浏览器配置下单独复验通过；不计入缺陷。

#### 29.7.5 缺陷状态

- **P0：无。P1：P1-1 闭合、P1-2 闭合，本轮无新增。**
- **P2-1 关闭**：`TECH.md` §32.2 / §32.3 与 `PROGRESS.md` §1N 已改为「后端已对 `coupon` 缺目标在保存与发布双路径 400 拦截；真正缺口是券目标存在性与停用状态未校验，列 P2、不立项」，与代码一致。
- **P2-2 / P2-3 / P2-4 / P2-5 仍开放**（本轮 diff 未触及）。
- **P2-6 新增**：会话 token 由 `sessionStorage` 迁至 `localStorage`（负责人定案方向）后持久化于同源存储，暴露窗口由「单标签页会话」扩大为「同源持久」。已核实后端会话 8 小时到期 / 闲置 30 分钟与登出撤销仍为最终约束，401 与退出均清空两种存储；另运行期过期仅在模块加载时主动删除存储（`authHeaders()` 不校验过期），过期 token 会保留至下次 401 / 退出 / 刷新。共享或公共设备需显式退出。
- **P2-7 新增**：`TECH.md` §32.4 写「退出、401 与恢复失败清理」，实际 `restoreSession` 仅在 401 / 403 时清空（网络错误保留会话，属预期行为），措辞宜精确。

#### 29.7.6 未测项（如实）

- 真实后端 + 真实数据库端到端（保存/发布真实落库、底导 coupon 的后端 400 实测）：**未测**（本轮为前端 + stub）。
- 后端 Rust 测试：**未跑**（本批无后端改动；P1-2 前后端白名单对齐为静态核对 + 前端 E2E）。
- miniprogram 构建：**未跑**（需 `MINIPROGRAM_API_BASE_URL`，本批未改小程序代码）。
- 跨浏览器（Firefox / Safari）新标签页会话：**未测**（仅 Chrome 159 headless；localStorage 同源共享不依赖 opener）。
- 存量数据是否含 `path` 区块链接（P2-2）：**仍未核查**（未连库）。
- 多标签页并发编辑与退出广播：**未测**。

#### 29.7.7 交付

- 仅向本工作树 `QUALITY.md` 追加 §29.7；`git status` 仅 ` M QUALITY.md`（`node_modules/` 与 `admin-web/dist` 均被 `.gitignore` 忽略）；提交到 `fix/2-preview-links`，未推送、未合并。
- 经授权仅在该工作树执行 `npm ci`；E2E 脚本与输出位于系统临时目录，未写入仓库；未连接云端、生产或他人库；未修改业务代码或迁移。

## 30 2026-12-31 支付查单单测 120ms 紧超时稳定化独立复验（分支 `fix/3-pay-test-flake`；被验 HEAD `d41b6cf` = 代码 `1bf870f` + 文档 `d41b6cf`；基线 `origin/main` `3e2a12f`；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-3-pay-flake`）

### 30.1 结论（先写）

- **通过（PASS）**：本批为仅测试改动，范围、断言、生产超时语义均与声明一致；05 独立复现确认改前必现失败、改后 0 失败；门禁两侧一致。**P0：无；P1：无。**
- 独立实测（05 自写脚手架，非 03 脚本）：改前（`3e2a12f` 独立工作树）32 并发 × 6 波共 192 次 **134 通过 / 58 失败**（全部 `PAYMENT_QUERY_TIMEOUT`）；改后同法 **192/192**。顺序各 60 次，两侧均 0 失败。
- 门禁（05 自建隔离环境）：fmt 两侧 EXIT=0；`cargo clippy -p shop-infra --all-targets --locked -- -D warnings` 两侧 EXIT=0（另补跑改后 workspace 级 clippy EXIT=0）；`cargo test --workspace` 改后 2 次均 **750 passed / 2 failed / 752（38 个测试目标，ignored=0）**，改前 3 次中 2 次 **750/2/752**、1 次 **749/3/752**（多出 1 条 `anl_perf_2_4_t2_64_concurrent_8_param_groups` HTTP 500，见 §30.6）。
- 两条固定失败在全部 5 次全量中同名同因（Windows `os error 10106`），文件不在本批 diff。
- 未合并 `local/develop`（仍 `7e16588`）、未推送、未部署；本轮仅向本工作树 `QUALITY.md` 追加 §30。

### 30.2 对象与范围核对

| 项 | 声明 | 05 实测 |
|---|---|---|
| 主机 / 仓库 / 分支 / HEAD / 基线 | HopeRight · leooo；工作树 `wt\fix-3-pay-flake`；`fix/3-pay-test-flake`；`d41b6cf`（代码 `1bf870f`）；`origin/main=3e2a12f` | 全部一致；`git status` 干净；`base..HEAD` 仅 `1bf870f` + `d41b6cf` 两个提交 |
| 提交归属 | 代码仅测试文件 | `1bf870f` 仅 `crates/infra/src/order/wechat_pay.rs`（+6/-2）；`d41b6cf` 仅 `PROGRESS.md`（+12）+ `TECH.md`（+1） |
| 业务代码 | 未改 | diff 仅该测试函数体内 3 处：脚本 `delay_ms` 500→10_000、正常路径 `gateway.query_timeout` 120ms→5s、超时断言前新增 `query_timeout=500ms`（均带注释）；生产代码零改动 |
| 生产超时 | 未改 | `WECHAT_PAY_REQUEST_TIMEOUT_SECS` 默认 10（第 456/460 行）、`WECHAT_PAY_QUERY_TIMEOUT_MS` 默认 10_000（第 465/469 行）在改前改后行号与内容逐字一致，且不在 diff 内 |
| Cargo 依赖 | 未改 | `Cargo.toml` / `Cargo.lock` / 各 crate `Cargo.toml` 均无 diff（`--locked` 构建） |
| 断言 | 未放宽 | 两侧该用例 assert 语句各 **11 条**，排序后文本集合完全一致；`query_transaction` 调用各 6 次；`unwrap/expect` 各 4 处 |
| ignore / retry | 无 | 全文件 `#[ignore]` **0** 处；用例体内无 retry / loop / sleep / for；测试输出 `0 ignored` |
| 文档 | TECH + PROGRESS | `TECH.md` 新增 1 行时序策略与实测一致；`PROGRESS.md` §1O 的 48×4=192、20 失败为其自测口径，05 实测 32×6=192、58 失败，量级不同但方向一致、失败行号同为 1641 / 1654 |

### 30.3 独立复现对照（05 自写脚手架）

环境：独立基线工作树 `wt\qa05-fix3-base`（detached `3e2a12f`）+ 独立 target（`wt\qa05-fix3-target-base` / `wt\qa05-fix3-target-fix`）；两侧测试二进制 SHA256 不同（base `337E1F0F664AEEF39CCE23D38066B2771E7D9B7762835C1688E1701C183C5CC7`、fix `04CD97488BB03F34B91DCFFD88DB319FED5787F913773076D1FC524070537CC7`）；隔离 PG 容器 `qa05-fix3-pg`（postgres:17.12，127.0.0.1:55451）；主机 20 逻辑核 ARM64 / 32GB。

| 场景 | 基线 `3e2a12f` | 修复 `d41b6cf` |
|---|---|---|
| 探测：32 并发 × 1 波 | 25/32（7 失败） | 32/32 |
| 正式：32 并发 × 6 波（基线/修复逐波交错） | **134/192（58 失败，30.2%）** | **192/192（0 失败）** |
| 失败错误码 | 58/58 `PAYMENT_QUERY_TIMEOUT` | 无 |
| 失败位置 | 47 次 `wechat_pay.rs:1641`（首查 `.unwrap()`）、11 次 `1654`（次查 `.unwrap()`） | 无 |
| 顺序 60 次 | 60/60 | 60/60 |
| 单次运行 test 计时 | 0.53s | 0.92s |

结论：改前失败是并发负载下回环 mock 响应超过 120ms 紧超时造成的假超时（顺序跑 0 失败），与「仅并发偶发」的原报告一致；改后并发 192 次、顺序 60 次均 0 失败。

### 30.4 门禁独立执行（05 自建隔离环境）

| 门禁 | 基线 | 修复 |
|---|---|---|
| `cargo fmt --all -- --check` | EXIT=0 | EXIT=0 |
| `cargo clippy -p shop-infra --all-targets --locked -- -D warnings` | EXIT=0（27.2s） | EXIT=0（25.0s） |
| `cargo clippy --workspace --all-targets --locked -- -D warnings`（对齐 CI 命令） | 未跑（diff 仅 shop-infra） | EXIT=0（30.2s） |
| `cargo test --workspace --locked --offline --no-fail-fast -j 4 -- --test-threads=4` | run1 **749/3/752**、run2 **750/2/752**、run3 **750/2/752** | run1 **750/2/752**、run2 **750/2/752** |
| 测试目标 / ignored | 38 / 0 | 38 / 0 |

两条固定失败（5 次全量中同名同因，文件不在本批 diff）：

1. `reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`（`crates/api/tests/payment_recovery_tests.rs:1325`）：CLI 子进程 `env_clear()` 后连库，stderr `连接数据库失败：error communicating with database: 无法加载或初始化请求的服务提供程序。 (os error 10106)`。
2. `plt_x_production_missing_env_and_db_fails_startup`（`crates/api/tests/platform_tests.rs:1957`）：子进程 stderr `Error: Io(Os { code: 10106, kind: Uncategorized, message: "无法加载或初始化请求的服务提供程序。" })`。

说明：该错误码为 Windows 本机环境固有；`.github/workflows/ci.yml` 运行在 `ubuntu-latest`，预期不出现（05 未在 CI 实测，不计为已验证）。

### 30.5 是否「只放大余量掩盖问题」的判定

- **超时映射路径仍真实覆盖**：超时断言前显式切 500ms 短超时，配 10s 脚本延迟（确定差距 9.5s）；`received == 6` 与 `sig_ok == 6` 仍要求 6 个请求全部到达 mock（含被客户端中止的第 6 个）；错误码断言 `PAYMENT_QUERY_TIMEOUT` 原样保留；改后单次运行 test 计时 0.92s（若等满 10s 将 >10s），证明客户端在 ~500ms 由 `tokio::time::timeout` 中止并进入 `query_transaction` 的 `Err(_elapsed) → PAYMENT_QUERY_TIMEOUT` 分支（`wechat_pay.rs:744-770`），不是「等服务端返回后再判定」。
- **生产默认超时未改**：见 §30.2；本批只改测试局部变量 `gateway.query_timeout`，生产取值仍来自 `WECHAT_PAY_QUERY_TIMEOUT_MS`（默认 10_000）与 `WECHAT_PAY_REQUEST_TIMEOUT_SECS`（默认 10）。
- **覆盖损失评估**：正常路径由 120ms 放宽到 5s 后不再有紧超时压力，但该用例原紧超时的唯一用途就是触发超时映射断言，而该断言已由独立短超时段（500ms / 10s）确定性覆盖；正常路径无任何依赖紧时序的断言。判定为**未掩盖问题、无有效覆盖损失**。
- 残留（仅耗时）：若 mock 挂起，正常路径用例耗时由 120ms 变 5s，不影响正确性。

### 30.6 缺陷与观察项分级

- **P0：无。P1：无。**
- **P2-1（登记，非本批引入）**：`anl_perf_2_4_t2_64_concurrent_8_param_groups`（`crates/api/tests/analytics_tests.rs:5690`）在 05 基线全量首跑出现 1 次 HTTP 500（`left: 500 right: 200`）；03 基线首跑日志同样 FAILED、其重跑 ok。05 定向复现：基线 44 次（顺序 20 + 4 并发×3 波 12 + 整包 4 并发×3 波 12）**0 失败**，改后 32 次（顺序 20 + 4 并发×3 波 12）**0 失败**，改后 2 次全量均通过。判定：**低频、依赖全量并发/冷启动负载，可复现性存在但未稳定复现，根因未取得**（用例只断言状态码，无响应体与 tracing）。建议 07/08 捕获响应体与日志，确认是否为资源压力下应降级却返回 500；不阻塞本批。
- **P2-2（证据链，登记）**：03 的 `run-baseline-stress.ps1` 与 `run-after-stress.ps1` 指向同一 exe 路径（`target-fix-3-pay-flake\…\shop_infra-*.exe`），`00-baseline-build.log` 的编译路径为 `wt\fix-3-pay-flake\crates\infra`；改前/改后二进制区分仅依赖重建顺序且无哈希留证。05 未采信该链路，改用独立基线工作树 + 独立 target + 二进制 SHA256 复现（§30.3）。
- **P3（文档口径）**：任务说明「断言 6 条全保留」实为 6 次 `query_transaction` 调用；实际 assert 语句 11 条，两侧集合一致、无删改。建议后续按「6 次查单 + 11 条断言」表述。
- **环境登记**：本轮隔离容器 `/dev/shm` 为默认 64MB（与 `TraeStage3\compose.yaml` 及其他 QA 容器一致）。05 额外做的「4 个 analytics 整包并发」（超出标准门禁负载）在改后侧触发 PG `could not resize shared memory segment … No space left on device`，该轮 30 项失败**判为环境资源上限、不计产品缺陷**；若后续加大门禁/压测并发，建议容器显式 `--shm-size`。

### 30.7 未测项与残留风险（如实，不计为通过）

- 真实 CI（`ubuntu-latest` + `cargo test --workspace` 默认线程 + postgres:17 服务容器）**未复跑**；本轮全部为本机 ARM64 Windows 证据。
- 同包/同文件其他时序敏感用例**仅登记未处理**：`cache.rs::tests::redis_cache_roundtrips_over_resp`（400ms 包回环 mock RESP）、`analytics/singleflight.rs`（200ms / `<300ms` 断言）、`settings/login_guard.rs`（300ms / `<1300ms` / 50ms）、`inventory/balance.rs::perf21_*`（80/120ms 回源与 20ms 错峰）。
- 未验证 03 证据容器 `fix3pay-pg`（已不存在）及其数字，仅作独立复现。
- 未做 release profile、未测其他 OS、未做生产/线上验证、未触碰真实微信网关；本批无前端/小程序改动，未跑前端门禁。
- 基线侧未跑 workspace 级 clippy（改前仅 shop-infra；因 diff 仅 shop-infra 测试函数，改后 workspace 级已补跑通过）。
- 残留风险：正常路径余量放大后，该用例对「回环 mock 在高负载下超过 5s」的极端退化不再敏感（仅表现为耗时变长，不产生假失败）。

### 30.8 证据路径与复现命令

证据目录（工作树外）：`C:\My_Project_Leo\TraeStage3\wt\evidence-qa-3-pay-flake\`

- 脚本：`qa-run.ps1`（单用例并发/顺序压测）、`qa-run-binary.ps1`（整包并发观察）、`qa-workspace-test.ps1`（全量门禁 + 汇总）、`qa-assert-parity.ps1`（断言与超时默认值核对）。
- 日志：`logs\qa01-base-build-lib.log`、`qa02-fix-build-lib.log`、`qa03-base-single.out` / `qa03-fix-single.out`、`qa04-assert-parity.log`、`qa05-gate-fmt-base.log`、`qa06-gate-fmt-fix.log`、`qa07-gate-clippy-base.log`、`qa08-gate-clippy-fix.log`、`qa09-gate-test-workspace-fix.log`（+ `.summary.txt`）、`qa10-gate-test-workspace-base.log`、`qa11-…-base-run2.log`、`qa12-…-base-run3.log`、`qa13-…-fix-run2.log`、`qa14-gate-clippy-workspace-fix.log`；压测明细 `tmp\*-summary.txt`、`*-failure-index.txt`、`*-failures.log`。
- 复现命令（PowerShell；须把 `C:\My_Project_Leo\TraeStage3\llvm\SourceDir\LLVM\bin` 加入 PATH，否则 cc-rs 找不到 clang）：

```powershell
# 两侧各自独立 target 构建（cwd 分别为 qa05-fix3-base / fix-3-pay-flake）
$env:CARGO_TARGET_DIR = 'C:\My_Project_Leo\TraeStage3\wt\qa05-fix3-target-base'
cargo test -p shop-infra --lib --locked --offline --no-run

# 单用例并发压测（示例：1 波 32 并发；正式为 6 波 × 32，基线/修复逐波交错）
& C:\My_Project_Leo\TraeStage3\wt\evidence-qa-3-pay-flake\qa-run.ps1 `
  -Exe <test-exe> -Label main-base-w1 -OutDir <tmp> -Waves 1 -ProcsPerWave 32

# 全量门禁（隔离库）
& C:\My_Project_Leo\TraeStage3\wt\evidence-qa-3-pay-flake\qa-workspace-test.ps1 `
  -Worktree <worktree> -TargetDir <target> -Label BASE -LogFile <log> `
  -DbUrl 'postgres://postgres:qa05pass@127.0.0.1:55451/shopqa_base'
```

### 30.9 交付

- 仅向本工作树 `QUALITY.md` 追加 §30（当前最大章节号 29 顺延，未撞号）；提交到 `fix/3-pay-test-flake`，**未推送、未合并、未改 `local/develop`**（`local/develop` 仍 `7e16588`）。
- 05 未修改任何业务代码、测试代码或迁移。隔离产物均在工作树外：基线工作树 `wt\qa05-fix3-base`（detached `3e2a12f`）、`wt\qa05-fix3-target-base`、`wt\qa05-fix3-target-fix`、证据目录、容器 `qa05-fix3-pg`（库 `shopqa` / `shopqa_base` / `shopqa_b2` / `shopqa_b3` / `shopqa_f2` / `shopqa_r1` / `shopqa_r2`），是否清理由 01 决定。
- 未连接云端、生产或他人库；未读取 `TraeStage3\private` 下他人凭据（05 自建容器与自设口令）。

## 31 2026-12-31 性能优化第二批 2-5 小程序商品列表价格排序下沉同库 SQL（D8-A）独立验收（分支 `perf/2-5-price-sort`；被验 HEAD `2ab8740` = 代码 `2ce139f` + 文档 `2ab8740`；基线 `origin/main` `b1fe82a`；工作树 `C:\My_Project_Leo\TraeStage3\wt\perf-2-5`）

### 31.1 结论（先写）

- **通过（PASS），无 P0、无 P1**。语义等价、迁移、门禁、故障边界均经 05 独立复现成立；03 的「6 场景响应体 sha256 一致」被 05 扩展为 **132 场景全部逐字节一致**，并另用独立书写的规格 SQL 作 oracle 复核 **124 个 200 场景 0 不一致**。
- **P2-1（需负责人决策，05 不拍板）**：新增部分索引 `idx_sku_active_product_price` **实测收益接近零**（9 次中位数差异在噪声内，且被用时与既有 `idx_sku_product` 代价/行数完全等价、VACUUM 后仍未走 Index Only Scan）。建议删除该迁移以减少运维面，或保留但明确不作为本次提速来源；依据见 §31.5。
- **P2-2（性能观察）**：收益与候选集规模强相关——全量（18,778 候选）**-92.6%~-93.3%**、分类（937 候选）**-47.8%**，但关键词（112 候选）**+7.1%（略慢）**、28 候选场景持平；03 报的关键词 -19.6% 为 10 候选口径，与 05 的 112 候选口径不同，不构成矛盾但需登记。
- **P2-3（已接受边界，已如实披露）**：库存子查询 DB 报错由「200 + `inventory_connected=false` 降级」变为 **500**，05 已实证（§31.7）；`TECH.md` §33.5 与 `PROGRESS.md` §1P 表述与实测一致。
- 门禁（05 自建隔离环境）：`cargo fmt --all -- --check` EXIT=0；`cargo clippy --workspace --all-targets --locked --offline -- -D warnings` EXIT=0；`cargo test --workspace --locked --offline --no-fail-fast -j 4 -- --test-threads=4` **38 目标 756 passed / 2 failed / 758（ignored=0）**，两条失败在基线工作树定向复跑**同名同因**（`os error 10106`）。
- 未合并 `local/develop`（仍 `7e16588`）、未推送、未部署；本轮仅向本工作树 `QUALITY.md` 追加 §31。

### 31.2 对象、范围与纪律核对

| 项 | 声明 | 05 实测 |
| --- | --- | --- |
| 主机 / 用户 / 工作树 / 分支 | HopeRight · leooo；`wt\perf-2-5`；`perf/2-5-price-sort` | 全部一致；`git status --porcelain` 干净（无未跟踪文件） |
| HEAD / 实现提交 / 基线 | `2ab8740`（文档）/ `2ce139f`（代码）/ `origin/main = b1fe82aff7b027ac767434095b05cd39288b4d66` | `HEAD=2ab87407d757c38a529bbde15f0667b5970ca8c3`、`2ce139fa200cef60c3c9385507258f4432cc708e` 均在 `base..HEAD` 内；`merge-base(HEAD, b1fe82a) = b1fe82a`；`origin/main` 指向 `b1fe82a` |
| diff 范围 | `mp.rs` + `product_mp_tests.rs` + 迁移对 + `migrations/README` + `TECH` + `PROGRESS` | `git diff --name-status b1fe82a..HEAD` **恰为 7 个文件**（`M PROGRESS.md`、`M TECH.md`、`M crates/api/tests/product_mp_tests.rs`、`M crates/infra/src/product/mp.rs`、`A migrations/20261229120400_*.{up,down}.sql`、`M migrations/README.md`），+750/-5，无夹带 |
| 依赖 | 未改 | `Cargo.toml` / `Cargo.lock` 无 diff；两侧均 `--locked --offline` 构建 |
| 旧索引 | 未删 | 基线迁移集（23 条，`qa25_basemig`）索引 **326** 个 → 改后（24 条，`qa25_mig`）**327** 个，`pg_indexes` 全量对比**唯一差异**为新增 `public.sku idx_sku_active_product_price`；`sku` 表上 `idx_sku_product` / `uk_sku_code` / `sku_pkey` 均在 |
| 既有测试 | 未放宽 | `product_mp_tests.rs` 为**单处尾部追加**（`@@ -559,3 +559,418 @@`），既有 8 项 `FakeInventory` 用例与断言未改；`mp.rs` 仅新增 `mp_price_sort_builder` + 分支判定 + `#[cfg(test)] mod tests`，原 Rust 分支块为 diff 上下文（未改） |
| CTE 括号与占位符单测 | 有覆盖 | 3 项纯单测覆盖：升序+分类+关键词（`$1..$4` 各恰好一次且无 `$5`、断言三段 CTE 顺序、`push_mp_filters` 位于 `FROM product p` 之后且 `), sellable AS (` 之前、`sellable` 过滤条件、`page_ids` 排序键与 `LIMIT $3 OFFSET $4`、外层无占位符）、降序无过滤（`$1..$2`）、仅关键词（`$1..$3`）。05 复核其连续性断言逻辑（逐号计数 + 拒绝 `$n+1`）与片段断言（锁定顺序）成立 |
| 注入面 | — | `direction` 由 `bool` 生成 `ASC`/`DESC`；`sort` 先白名单校验；分类/关键词/分页全部 `push_bind`；关键词经 `escape_like` + `ESCAPE '!'`；外层无参数拼接 |

### 31.3 语义等价（05 自行 A/B，不读 03 结论）

环境：独立容器 `qa25-pg`（`postgres:17.12`，`127.0.0.1:55460`）；独立二进制由两个工作树各自构建（`target-perf-2-5` / `target-perf-2-5-baseline`），SHA256：改后 `6E456C592850869236A5CFA0B8ECC6D0FA07AAAE2623D6EE48AC51A7478B53A4`（33,335,808B）、基线 `882C479394427FB19D30C354B4893B3373FADBA1DF2F5E4E414F29E7B98B070C`（33,328,128B）、`migrate` `2DFEFD1B3E2C8325BC8386C7FDB403FFC2A17E496A283908B19408F5FF05671D`；二进制内标记核验：改后含 `WITH candidates AS MATERIALIZED`、基线不含（证明两侧源码归属正确）。

数据（05 自写 `seed_qa25.sql`，与 03 的 `seed_bench.sql` 无关）：`product` 20,030（`on_sale` 18,778）、`sku` 80,033、`inventory_balance` 75,032、`category` 22；`product` 表 137,420,800B（131MB）、`detail_html` 均长 5,751B（180 段 md5 拼接，不可压缩）；新索引 2,531,328B。每商品 4 个 SKU，按 `i % 8` 构造 8 类变体（可售最低价低于/高于/等于 `price_min_cents`、无可售回退、`price_min_cents` 为 NULL 取 SKU 价、排序键 NULL、SKU 价 NULL、无余额行、`published_at` 为 NULL），另设 30 个手工边界商品（分类 `900021`）。

1. **A/B 响应对比（132 场景）**：同一 `qa25_bench`、同一参数，基线二进制与改后二进制逐场景比对状态码与响应体 sha256 → **132/132 完全一致**（含 8 个 400 校验场景：`sort` 非法/大写、`page=0`、`page_size=0/101`、负数、非数字）。覆盖：asc/desc × 首页/第 2 页/第 50 页/末页/越界页、`page_size` 1/2/20/100、分类（含不存在分类、一级分类、`0`）、关键词（`%`、`_`、`!`、空、纯符号、大小写、首尾空格、无匹配）、分类+关键词组合、`comprehensive`/`sales` 对照、`page=100000`。
2. **独立 oracle（124 个 200 场景）**：05 按口径独立书写 SQL（`sellable` 取 `MIN(price_cents)` over 未软删 + 有价 + `(on_hand-locked)>0`，排序键 `COALESCE(可售最低价, price_min_cents)` ASC/DESC `NULLS LAST`、`published_at DESC NULLS LAST`、`id DESC`，不复用实现的 CTE 分页结构）→ `ids` 顺序、`total`、`has_more`、`page`、`page_size`、`inventory_connected=true`、`sales_pending=true` **全部一致，0 不一致**。
3. **边界实证（实际响应抽查）**：分类 `900021` 升序首页 ids = `2000010(1) / 2000009(300 回退) / 2000014(600 回退) / 2000015(700, published_at NULL) / 2000016 / 2000017 / 2000018 / 2000006(999, pmin 为 NULL 取 SKU 价) / 2000002(1100 回退, sold_out=true) / 2000004(1200, 同价同时间按 id DESC)`；降序首页以 `2000011(999999999)` 开头；升序第 3 页末尾为 `2000011` 后接 `2000005`（排序键 NULL，**升/降序均 NULLS LAST**）；`total=28`、`has_more` 边界正确；下架 `2000007` 与软删 `2000008` 既不参与排序也不计入 `total`；页面库存字段（`stock_total`/`sold_out`/`inventory_connected`）随页面级查询一致。
4. **SQL 路径确实被走到（不采信 03 日志）**：开启 PG `log_statement=all`，按标记分段抽取——基线阶段 `WITH candidates AS MATERIALIZED` **0 次**、旧全量 SKU 查询 **3 次**；改后阶段 CTE **3 次**、旧全量 SKU 查询 **0 次**；A/B 全程日志中 CTE 语句 **117 次 = 113 个价格排序 200 场景 + 1 次预热 + 3 次路径核验**，与场景清单精确吻合（基线侧 0 次）。`list_products_mp` 全仓仅 1 处调用（`crates/api/src/product/mp.rs` 的 `GET /mp/products`），爆炸半径限于该接口。
5. **数据未被污染**：A/B 前后数据指纹一致（`20030/80033/75032/18778/52469433/257592/max(updated_at)=2026-12-31 13:07:30.785868+00`）。
6. **`realtime_inventory = None` 路径**：diff 中该分支（`use_sellable_price_sort`）块体为上下文未改；既有 8 项 `FakeInventory`（`is_connected()=true`）用例仍走该分支并在全量测试中通过。生产 `shop-api` 通过 `with_realtime_inventory` 注入，故新 SQL 分支在生产生效（已由二进制标记 + 语句日志证实）。

### 31.4 迁移独立验证（`qa25_mig` / `qa25_mig2`，PG 17.12）

| 项 | 05 实测 |
| --- | --- |
| 空库从零 migrate | `cargo run --bin migrate` EXIT=0；`_sqlx_migrations` **24 行**、`max(version)=20261229120400`、`success=t` 全部为真 |
| 索引状态与定义 | `indisvalid=t`、`indisready=t`；`pg_get_indexdef` = `CREATE INDEX idx_sku_active_product_price ON public.sku USING btree (product_id, price_cents) WHERE ((deleted_at IS NULL) AND (price_cents IS NOT NULL))`，与 `.up.sql` 一致 |
| up 文件格式 | 首字节 `0x2D`（`-- no-transaction\n`）、无 BOM、LF、单文件单条 DDL；因 CIC 成功应用，反证 sqlx 免事务判定生效 |
| down 幂等 | autocommit 单条执行两次：第一次 `DROP INDEX`，第二次 `NOTICE: index ... does not exist, skipping`（`IF EXISTS` 幂等） |
| up 非幂等 | 索引已存在时重复 `CREATE INDEX CONCURRENTLY` → `ERROR: 42P07: relation "idx_sku_active_product_price" already exists`（与 README/TECH 口径一致） |
| 事务内执行 25001 | ① 单条 simple query 内 `BEGIN; DROP INDEX CONCURRENTLY ...; COMMIT;` → `ERROR: 25001 ... LOCATION: PreventInTransactionBlock`；② 显式 `BEGIN` 后单独执行同语句 → 同样 `25001`；③ 事务内 `CREATE INDEX CONCURRENTLY`（up 侧）→ `25001` 且未残留索引。三种方式索引与台账均保持原样 |
| no-op 陷阱 | 手工 autocommit down 后重跑 `migrate` → EXIT=0（`migrations applied`）但索引**仍缺失**（台账有记录即不补建），与 README 第 1/3 条一致 |
| runbook 闭环 | autocommit down → `DELETE FROM _sqlx_migrations WHERE version=20261229120400;` → `migrate` → 恢复 **24 行** 且索引 `indisvalid=t`；顺序颠倒风险（先删台账而索引仍在 → `42P07`）已实测 |
| 规范一致性 | `migrations/README.md` 与 `TECH.md` §3.1/§33 描述的执行/回滚口径与上述实测逐条吻合 |

### 31.5 索引价值判定（关键，05 独立 EXPLAIN）

方法：对同一份数据在「有新索引 `qa25_bench`」与「无新索引 `qa25_noidx`（模板复制后 `DROP INDEX CONCURRENTLY`）」上执行与实现等价的单条 SQL；两侧先 `VACUUM ANALYZE`，再**逐次交错**执行，1 次预热 + **9 次取中位数**，`EXPLAIN (ANALYZE, BUFFERS, TIMING)`。

| 场景（候选数） | 有新索引 | 无新索引 | 新索引是否被用 |
| --- | --- | --- | --- |
| 全量 `price_asc` 第 1 页（18,778） | 112.707ms | 111.728ms | 否（`Seq Scan on sku`） |
| 全量 `price_asc` 第 50 页 | 111.841ms | 111.913ms | 否 |
| 全量 `price_desc` 第 1 页 | 111.966ms | 109.493ms | 否 |
| 全量 `price_asc` `page_size=100` | 112.103ms | 105.357ms | 否 |
| 分类 `900001` 第 1 页（937） | 33.951ms | 33.586ms | 否 |
| 分类 `900001` 第 47 页 | 34.562ms | 34.589ms | 否 |
| 分类 `900021` 第 1 页（28） | 0.331ms | 0.338ms | 是（`Index Scan using idx_sku_active_product_price`） |
| 关键词 `0012` 第 1 页（112） | 31.453ms | 31.997ms | 否 |
| 关键词 `QA25边界`（28） | 7.910ms | 7.139ms | 是（`Bitmap Index Scan`） |
| 关键词 `E16`（1） | 6.457ms | 6.747ms | 是 |
| 关键词 `QA25商品`（18,750） | 113.581ms | 113.475ms | 否 |

判定依据：

1. **只在候选集很小时被选中**（本数据 ≤ ~30 候选）；候选 ≥ ~100 时计划器一律 `Seq Scan on sku`（与 03「全量走既有索引/顺序扫描、新索引只在关键词候选场景被用」方向一致，但 05 的 112 候选关键词场景并未选中该索引）。
2. **被选中时与既有 `idx_sku_product` 代价等价**：分类 `900021` 两侧 `cost=0.29..15.64 rows=3` vs `cost=0.29..15.65 rows=3`，实际每 loop 耗时同为 ~0.001ms；且**两侧都不是 Index Only Scan**（`VACUUM ANALYZE` 后仍未选 IOS），因此不节省堆访问——该部分索引的潜在价值（覆盖 `product_id, price_cents` 做 IOS）在当前数据形状下未被计划器兑现。
3. **差异落在噪声内且方向不一致**：被用场景 0.331/0.338、7.910/7.139（有索引更慢）、6.457/6.747；未用场景差 0.1%~6.4%（`page_size=100` 有索引更慢 6.4%）。这些场景的主要成本是 `Seq Scan on product`（关键词 `ILIKE` 扫 2 万行约 6~7ms）与候选集排序，与 `sku` 侧索引无关。
4. **端到端 2×2 交叉验证**：改后二进制「有/无索引」中位数 50.081/58.875、51.523/52.249、54.221/59.189、32.980/32.756、46.096/48.073、30.890/29.344、对照 32.480/30.939；基线二进制（**完全不使用该索引**）「有/无索引」为 746.041/758.196、732.678/762.539、735.031/742.733、63.228/64.917、43.047/45.626、29.640/29.245、29.955/31.003——基线侧同样呈现 1%~4% 的「无索引更慢」，说明该量级差异是本机顺序执行的环境偏置，**不能归因于索引**；且全量场景计划中根本未引用该索引。
5. **结论**：现有证据下 `idx_sku_active_product_price` 的收益接近零；本次提速来源是「窄 CTE + 单条 SQL + 仅本页回表」，与该索引无关。
6. **推荐（供负责人决策，05 不拍板）**：**建议删除该迁移**以减少运维面——少一条 `CREATE INDEX CONCURRENTLY` 迁移、少一套 `25001` / `42P07` / 台账清理 runbook、减少 `sku` 写入时的部分索引维护与存储（本数据 8 万 SKU 约 2.5MB）。**保留的唯一理由**是未来「少量候选 × 大量 SKU 且能走 Index Only Scan」时可能受益；本数据（每商品 4 SKU、`sku` 行窄）未触及该区间，删除后如需可再评估。若负责人选择保留，应在交付说明中明确「该索引非本次提速来源」，避免后续误当作性能资产。

### 31.6 性能独立复测与并发/生产规模风险

取数方式：HTTP 端到端墙钟（Python `urllib`，含 JSON 序列化与传输），同库同参数，`page_size=20`，warmup 3 + 20 次取中位数；debug 构建（`CARGO_PROFILE_DEV_DEBUG=0`）；容器 `postgres:17.12`（aarch64 镜像）；数据量见 §31.3。**属本机隔离合成数据定向对比，非生产压测，不作吞吐/并发承诺。**

| 场景（`page_size=20`） | 基线中位 / p95 | 改后中位 / p95 | 变化 | 响应体 |
| --- | --- | --- | --- | --- |
| 全量 `price_asc` 第 1 页（total 18,778） | 746.041 / 832.455ms | **50.081 / 66.690ms** | **-93.3%** | 4 配置 sha256 一致 |
| 全量 `price_asc` 第 50 页 | 732.678 / 917.091ms | **51.523 / 71.622ms** | **-93.0%** | 一致 |
| 全量 `price_desc` 第 1 页 | 735.031 / 816.353ms | **54.221 / 184.288ms** | **-92.6%** | 一致 |
| 分类 `900001` `price_asc`（total 937） | 63.228 / 91.297ms | 32.980 / 48.572ms | -47.8% | 一致 |
| 关键词 `0012` `price_asc`（total 112） | 43.047 / 67.338ms | 46.096 / 69.106ms | **+7.1%** | 一致 |
| 分类 `900021` `price_asc`（total 28） | 29.640 / 34.007ms | 30.890 / 40.291ms | +4.2%（噪声） | 一致 |
| 对照 `comprehensive` 第 1 页 | 29.955 / 47.490ms | 32.480 / 49.772ms | +8.4%（噪声） | 一致 |

与 03 声明对照：全量三场景 03 报 -93.4%/-91.6%/-92.4%，05 实测 -93.3%/-93.0%/-92.6%，**量级一致**；分类 03 报 -53.3%（1,000 候选）、05 为 -47.8%（937 候选），方向一致；关键词 03 报 -19.6%（10 候选）而 05 的 112 候选为 +7.1%，**口径不同**（候选数差一个量级），需登记而非矛盾。四配置（基线/改后 × 有/无索引）7 场景响应体 sha256 全部一致。

并发/生产规模风险（**仅描述，本轮未做压测**）：

1. 每次请求持连接时间由 ~700ms 降至 ~50ms（连接池默认 `max_connections=10`），这是该改动在并发下最实质的收益；旧的「全量宽行 + 全量 SKU + 全量库存」三段读取在高并发下会直接打满连接池。
2. 单条 SQL 仍需扫描候选集并对候选范围内的 SKU 做聚合 + top-N 排序（`Sort Method: top-N heapsort`，Memory 26kB~164kB）；候选集达百万级时单语句 CPU/内存上限需重新评估，且排序键含 `COALESCE` 无法直接用索引有序性。
3. 单语句快照读取整张候选集，长事务/高并发下与库存写入的 MVCC 快照、vacuum 压力上升（读不阻塞写，但会延长快照与膨胀窗口）。
4. `CREATE INDEX CONCURRENTLY` 在生产执行需窗口与监控；失败可能残留 `indisvalid=false` 索引并触发 `42P07`（runbook 已在 §31.4 验证）。
5. 本轮**未做**并发压测、阶梯/热点/长稳测试，不给吞吐、P95/P99、错误率结论。

### 31.7 故障边界（500）实证与前端影响判断

- 披露核对：`TECH.md` §33.5「已接受的行为变化（不得视为回归）」与 `PROGRESS.md` §1P 均如实写明「库存子查询 DB 报错由旧 200 降级变为 500」，并说明页面级库存汇总降级语义不变、`realtime_inventory=None` 分支保留。**表述与实测一致**。
- 独立实证（`qa25_edge` 模板库 + 仅 DML 的应用账号 `qa25_app`，`REVOKE SELECT ON inventory_balance`）：

| 场景 | 基线二进制 | 改后二进制 |
| --- | --- | --- |
| 全量 `price_asc` / `price_desc` | **200**，`inventory_connected=false`，按 `price_min_cents` 降级排序（首页 ids `2000011, 2000009, 2000014, ...`），`stock_total=null` | **500** `{"code":"INTERNAL_ERROR","message":"数据库操作失败"}` |
| 分类 `900021` `price_asc` | **200** + `inventory_connected=false` | **500** |
| `comprehensive` / `sales` | **200** + `inventory_connected=false` | **200** + `inventory_connected=false`（未变） |

- 错误体不含表名、SQL 或凭据（符合脱敏要求）；服务端仍按既有 `tracing::error!` 记录数据库错误。
- 前端影响判断（**只判断，未改代码、未跑小程序 UI**）：`miniprogram/src/pages/product/list.ts` 与 `pages/category/index.ts` 对 `fetchMpProducts` 均有 `try/catch` 与错误态（`moreError`、首页失败清空 `items`），500 会表现为**加载失败态 + 可重试**，不会崩溃或白屏；影响范围限于「用户主动选择价格排序且库存表不可读」，此时由「降级列表（无库存信息）」变为「错误态」。建议在交付说明补一句该前端预期（不改代码）。

### 31.8 门禁独立执行（05 自建隔离环境，`TEST_DATABASE_URL` → `qa25_it`）

| 门禁 | 05 实测 |
| --- | --- |
| `cargo fmt --all -- --check` | EXIT=0 |
| `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` | EXIT=0（`Finished` 0.38s，为同源码同参数的缓存重校验；非首次编译） |
| `cargo test --workspace --locked --offline --no-fail-fast -j 4 -- --test-threads=4` | **38 个测试目标，756 passed / 2 failed / 758，ignored=0**（与 03 声明的 756/2/758 一致） |
| 测试数量独立核对 | `cargo test --workspace -- --list` 改后 **758** / 基线 **752**，差异**恰为 6 个新增**：`price_sort_sql_sellable_min_nulls_ties_fallback_and_exclusions`、`price_sort_sql_pagination_has_more_and_offset_beyond`、`price_sort_sql_applies_category_and_keyword_filters`、`product::mp::tests::mp_price_sort_builder_asc_with_filters_keeps_structure_and_placeholder_order`、`..._desc_without_filters_uses_desc_and_two_binds`、`..._keyword_only_uses_single_filter_bind`；无其它增删改名 |
| 两条固定失败（同名同因） | 改后：`reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`（`crates/api/tests/payment_recovery_tests.rs:1325`，`stderr=连接数据库失败：... (os error 10106)`）、`plt_x_production_missing_env_and_db_fails_startup`（`crates/api/tests/platform_tests.rs:1957`，`Error: Io(Os { code: 10106, ... })`）；**基线工作树定向复跑同样两条：同名、同行号、同 `os error 10106`**（`cargo test -p shop-api --test ... -- --exact`，两侧 EXIT=101） |

### 31.9 缺陷与观察项分级

- **P0：无。P1：无。**
- **P2-1（范围/运维面，需负责人决策）**：新部分索引 `idx_sku_active_product_price` 实测收益接近零（§31.5）；建议删除迁移或明确不作为提速来源。**05 不代为拍板**。
- **P2-2（性能观察）**：候选集 ≤ ~100 时该改动无收益甚至略慢（112 候选关键词 +7.1%；28 候选 +4.2% 噪声内），收益随候选集规模单调上升；如需可考虑对小候选集保留原路径，但会引入双路径维护成本，仅作观察登记。
- **P2-3（已接受边界，已披露）**：库存子查询 DB 报错 200 → 500 已实证（§31.7），文档表述准确；建议交付说明补前端错误态预期。
- **P3（口径登记）**：03 的 EXPLAIN 结论基于单次 `EXPLAIN ANALYZE`（7.727 vs 7.941ms），05 为 VACUUM + 交错 + 9 次中位数；03 关键词场景为 10 候选、05 为 112 候选，口径不同。
- **P3（证据链）**：03 的 `evidence-2-5` 目录、二进制与日志**未被采信**；05 全部使用自建容器/自建库/自写脚本与自构建二进制（SHA256 留证）。

### 31.10 未测项与残留风险（如实，不计为通过）

- 未独立复跑**基线全量** `cargo test --workspace`（仅定向复跑 2 条失败用例确认同名同因）；03 报的基线 750/2/752 未独立复核，但测试枚举（752 → 758，差异恰为 6 个新增）已独立核对。
- 未做并发压测、阶梯/热点/长稳测试；未在生产或真实数据规模验证；未给吞吐/P95/P99/错误率结论。
- 未跑前端门禁与小程序 UI 验证（本批无前端改动，仅静态判断错误态行为）。
- 未验证真实 CI（`ubuntu-latest`）；本轮全部为本机 Windows + 容器 PG 17.12（aarch64 镜像）证据。
- 未测 release profile；clippy 为缓存重校验而非首次编译。
- 未验证「少量候选 × 大量 SKU 且可走 Index Only Scan」的数据形状下该索引是否受益（本数据每商品 4 SKU）。
- 迁移在生产执行/回滚未验证（须单独审批）；`local/develop` 合并后回归未测（未合并）。
- 残留风险：单条 SQL 的候选集扫描成本随商品规模线性增长；`sort` 非法/分页越界仍为 400（已覆盖），但未覆盖超大 `page` 导致的 offset 溢出边界（本轮 `page=100000` 正常返回空页）。

### 31.11 证据路径与复现命令

证据目录（工作树外）：`C:\My_Project_Leo\TraeStage3\wt\qa25-evidence\`

- 脚本：`seed_qa25.sql`（独立合成数据）、`qa25_ab.py`（132 场景 A/B）、`qa25_oracle.py`（独立 oracle）、`qa25_pathcheck.py` + `pathcheck.ps1`（SQL 路径标记分段）、`qa25_explain.py`（EXPLAIN 交错复测）、`qa25_perf.py`（2×2 耗时）、`qa25_boundary.py`（500 边界）、`mig_cycle.ps1` / `sqlstate.sql`（迁移闭环与 SQLSTATE）、`gate.ps1`（门禁）。
- 关键日志：`02-indexes-baseline.txt` / `03-indexes-after.txt`（索引集合对比）、`04-migration-cycle.log`、`05-sqlstate.log`、`07-seed.log`、`08-widen-detail.log`、`09-fingerprint-before.txt` / `-after.txt`、`10-ab-run.log` + `ab\report.json`、`13-pathcheck-bracketed.log` + `pg-baseline-phase.log` / `pg-after-phase.log`、`14-oracle.json`、`15-explain.json` / `16-explain-vacuum-interleave.json`、`17-perf-*.json` / `18-perf-*.json`、`19-boundary-*.json`、`20-gate-fmt.log` / `21-gate-clippy.log` / `22-gate-test.log` / `23-gate-summary.log`、`24-testlist-{after,baseline}.txt`。

```powershell
# 构建两侧二进制（须把 C:\My_Project_Leo\TraeStage3\llvm\SourceDir\LLVM\bin 加入 PATH）
$env:CARGO_TARGET_DIR='C:\My_Project_Leo\TraeStage3\wt\target-perf-2-5'
cargo build --manifest-path C:\My_Project_Leo\TraeStage3\wt\perf-2-5\Cargo.toml --bin shop-api --bin migrate --locked --offline
$env:CARGO_TARGET_DIR='C:\My_Project_Leo\TraeStage3\wt\target-perf-2-5-baseline'
cargo build --manifest-path C:\My_Project_Leo\TraeStage3\wt\perf-2-5-baseline\Cargo.toml --bin shop-api --locked --offline

# A/B（132 场景）+ oracle + 耗时 + EXPLAIN
python C:\My_Project_Leo\TraeStage3\wt\qa25-evidence\qa25_ab.py `
  --baseline C:\My_Project_Leo\TraeStage3\wt\target-perf-2-5-baseline\debug\shop-api.exe `
  --after    C:\My_Project_Leo\TraeStage3\wt\target-perf-2-5\debug\shop-api.exe `
  --out      C:\My_Project_Leo\TraeStage3\wt\qa25-evidence\ab
python C:\My_Project_Leo\TraeStage3\wt\qa25-evidence\qa25_oracle.py
python C:\My_Project_Leo\TraeStage3\wt\qa25-evidence\qa25_explain.py --vacuum --interleave --runs 9 --out C:\My_Project_Leo\TraeStage3\wt\qa25-evidence\16-explain-vacuum-interleave.json

# 门禁（隔离库）
& C:\My_Project_Leo\TraeStage3\wt\qa25-evidence\gate.ps1
```

### 31.12 交付

- 仅向本工作树 `QUALITY.md` 追加 §31（读文件确认当前最大章节号 30，顺延为 31，未撞号；文件内无 §28）；提交到 `perf/2-5-price-sort`，**未推送、未合并、未改 `local/develop`**（`local/develop` 仍 `7e16588`）。
- 05 未修改任何业务代码、测试代码或迁移。隔离产物均在工作树外：证据目录、容器 `qa25-pg`（库 `qa25_mig` / `qa25_mig2` / `qa25_basemig` / `qa25_bench` / `qa25_noidx` / `qa25_edge` / `qa25_it`，角色 `qa25_app`），是否清理由 01 决定。
- 未连接云端、生产或他人库；未读取他人凭据（05 自建容器与自设口令）。

### 31.13 定案 A（删除 `20261229120400` 索引迁移）减法复核（2026-12-31；被复核 HEAD `6c951993d85bb7c28b1c713c33e42fa30f0565cd` = `6fca60c` + 减法提交；历史 `2ce139f` → `2ab8740` → `6fca60c` → `6c95199`）

- **结论：通过（PASS），P0 无、P1 无**；新增 1 项 **P3-1（代码注释残留，不阻塞）**。
- **对象核对**：分支 `perf/2-5-price-sort`，工作树 `wt\perf-2-5`，`git status` 干净；减法提交 `6c95199` 相对 `6fca60c` **仅 5 个文件**：`M PROGRESS.md`（1 行）、`M TECH.md`、删除 `migrations/20261229120400_perf_sku_active_product_price_index.{up,down}.sql`、`M migrations/README.md`。

1. **业务代码与测试零差异（已确认）**：`git diff --stat 6fca60c..HEAD -- crates` **为空**；blob 哈希逐一相同——`crates/infra/src/product/mp.rs` `07de4761`、`crates/api/tests/product_mp_tests.rs` `5178060c`、`crates/infra/src/product/service.rs` `bbf0be74`、`crates/infra/src/product/model.rs` `26c52ada`、`crates/api/src/product/mp.rs` `ea3d1d15`。即 §31.2–§31.8 已验收的代码与测试在减法提交中未被触碰。
2. **迁移目录与 README 无残留、无空行缺口**：`git diff --name-status b1fe82a..HEAD -- migrations` **为空**（迁移目录与 `migrations/README.md` 与基线**逐字节相同**）；工作树 `23 up / 23 down`；`TECH.md` 相对基线仅 1 个 hunk（`@@ -3132,0 +3133,81 @@`，纯新增 §33），即 §3.1 中 2-5 的索引条目已完全移除、恢复基线内容；`PROGRESS.md` 相对基线仅 1 个 hunk（`@@ -198,0 +199,8 @@`）。
3. **空库从零迁移（05 独立库 `qa25_mig_a`，用新 HEAD 重建的 `migrate`）**：**23 行、`max(version)=20261229120300`、`success` 全真**；`idx_sku_active_product_price` **不存在**；`sku` 索引集合 = `idx_sku_product / sku_pkey / uk_sku_code`；历史 4 条性能索引（`idx_orders_user_id_desc` / `idx_log_created_id` / `idx_inventory_ledger_created_id` / `idx_inventory_ledger_sku_created_id`）保留；`public` 全量索引 **326 个，与基线迁移库 `qa25_basemig`（326）逐项对比差异 0**。
4. **文档表述抽查（与 05 实测一致）**：`TECH.md` §33 范围改为「本批不新增迁移、不新增索引，旧索引不变（负责人定案 A）」；§33.3 改为「索引：本批不新增索引（负责人定案 A）」，写明原拟索引仅在候选 ≤30 时被计划器选中、`7.941ms` vs 无索引走既有 `idx_sku_product` `7.727ms` 代价等价、**收益接近零**、提速来源是 SQL 下沉（窄 CTE + 单条 SQL + 仅本页回表）、无新索引状态计划核验与空库 23 条核验；§33.4 耗时表改为无新索引口径，并注明此前有索引 48.3–58.5ms 与无索引 63.3–66.2ms 属同机波动；§33.5 未做项改为「不新增迁移/索引、不改任何旧索引」。`PROGRESS.md` §1P 同步为「本批不新增索引/迁移…按定案 A 已删除该迁移与 README 登记…提速来自 SQL 下沉」。05 独立实测支持这些表述：仅 ≤~30 候选时被选中（28、1 候选被用，112 候选未用）、被用时与 `idx_sku_product` 代价/行数等价且非 Index Only Scan、收益落在噪声内（§31.5）、无索引时全量计划不变、索引集合与基线一致（本节第 3 条）。口径提示（非缺陷）：03 表中关键词 10 候选 `42.197→45.802ms`（+8.5%）与 05 的 112 候选 +7.1% 同向，均说明小候选集无收益。
5. **门禁依据（未重跑全量）**：因 `crates` 相对 05 已门禁的 `6fca60c` **零差异**（blob 哈希相同），且 `crates` 内无任何测试断言迁移条数/版本/台账（`git grep "20261229120400\|_sqlx_migrations" -- crates` 仅命中 `migrate` bin 的 `println!`），按负责人指示**未重跑全量门禁**；作为补偿，05 在 23 条迁移的全新库上定向复跑 `product_mp_tests` **11/11 通过**、迁移相关目标 `tag_tests` **13/13 通过**（EXIT=0），确认 SQL 下沉行为与迁移集合变更均无回归。03 声明其已在定案 A 后重跑 fmt/clippy/全量（756/2/758），05 **未独立复核该轮全量**。
6. **行为等价补充**：§31.6 的 2×2 矩阵已证明改后二进制在「无新索引」库上 7 场景响应体 sha256 与「有新索引」及基线**完全一致**，故删除该索引不改变接口结果；本轮代码零差异，无需重跑 A/B。

- **缺陷分级**：**P0：无。P1：无。**
- **P3-1（注释残留，不阻塞）**：`crates/infra/src/product/mp.rs:83` 文档注释仍写「`GROUP BY product_id` 取 `MIN(price_cents)`（命中部分索引 `idx_sku_active_product_price`）」，该索引已按定案 A 删除，注释与现状不符（仅注释、无行为影响、无测试断言）。建议 03 后续修正为「走既有 `idx_sku_product` 或顺序扫描」，或由负责人决定是否在合并前补一次纯注释提交。
- **未测项**：本轮未重跑全量门禁（依据见第 5 条）；未复跑 03 定案 A 后的全量门禁日志；未做并发/生产压测（与 §31.10 相同）；未验证合并 `local/develop` 后回归（未合并）；未在真实数据规模验证。
- **交付**：仅追加本子节 §31.13（§31 现有子节为 31.1–31.12，未撞号、未新开顶层章节号），提交到 `perf/2-5-price-sort`，**未推送、未合并、未改 `local/develop`**（仍 `7e16588`）；05 未修改任何业务代码、测试代码或迁移。

## 32. 店铺装修后台体验 P1 整改独立验收（2026-12-31；被验 HEAD `4fda04012683a88c1d7b1ea862c7b246daa0a46b`，基线 `origin/main` = `5304e723b0d1a539cc5f9e34e26c6643952b855d`）

- **结论：不通过（阻断）。P0 无；P1 1 项（本批新引入，直接违反验收口径 5「Tab 循环」）；P2 5 项；口径待裁定 1 项（并入 P2-2）。**
- 按负责人指示「发现 P0/P1 立即停下报告」，本轮在 P1 确认后停止：**「看小程序」链接口径、四项回归（券选择器、预览默认模式、LinkPicker、中文标签）未执行**，不计为通过。
- 五类口径中：口径 2（定位）、口径 3（排序）**通过**；口径 1、口径 4 **基本通过但有残留/口径差异**；口径 5 **部分不通过**（焦点困守与 Esc 归还通过、Tab 循环在素材选择器失效、底导 6 字阻断通过、看小程序未执行）。

### 32.1 对象与环境核对

- 主机 `HOPERIGHT` / 用户 `leooo`；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-3-ux`；分支 `fix/3-ux-p1`；`HEAD` = `4fda04012683a88c1d7b1ea862c7b246daa0a46b`；`origin/main` = `5304e723b0d1a539cc5f9e34e26c6643952b855d`——**与指令逐项一致**；`git status --porcelain` 为空（工作区干净）。
- 变更范围（`git diff --name-only origin/main...HEAD`）：**29 个文件** = `PROGRESS.md`、`TECH.md` + 27 个 `admin-web/src/**`；**无 `crates/`、无 `.rs`、无 `migrations/`、无 `package.json` / lock / `Cargo.toml`** → 确认**无 Rust、接口、迁移、依赖变更**。
- 验收方式：真实 headless Chrome（`C:\Program Files\Google\Chrome\Application\chrome.exe`，视口 1440×900）+ admin-web vite dev（5173，`API_PROXY_TARGET` 指向 05 自建隔离 stub 后端 `127.0.0.1:18971`，纯内存数据，不连真实 PG/Redis/微信/OSS）+ playwright-core（复用工作树已装依赖，未新增依赖、未改仓库文件）。逐项以 DOM 实测取证（点击、滚动、拖拽、焦点、按钮禁用），**不采信 04 日志**。

### 32.2 门禁独立执行（05 自跑，与 04 自报对照）

| 门禁 | 05 实测 | 04 自报 | 判定 |
|---|---|---|---|
| `npm run typecheck` | EXIT=0（admin-web `vue-tsc --noEmit` + miniprogram `tsc`×2） | — | 通过 |
| `npm run lint` | EXIT=0（`eslint admin-web/src miniprogram/src miniprogram/preview shared e2e`） | — | 通过 |
| `npm test`（vitest） | **39 文件 / 284 passed** | 284 | **一致** |
| `npm run build --workspace=admin-web` | EXIT=0，296 modules，产出 `dist/` | — | 通过 |

说明：284 条全绿**不代表**本批口径通过——`admin-web/src/utils/__tests__/decorationUx.test.ts:170-186` 的弹层焦点用例只对桩对象断言 `nextFocusIndex` 与 `getFocusableElements`，**未覆盖「列表内含未渲染元素」**，故 §32.4 的 P1-1 未被单测捕获。

### 32.3 五类口径逐项实测

**口径 1 商户界面不出现内部标识与调试入口**（12 个页面 + 15 个弹层，按浏览器渲染口径 `innerText` 逐页抓取可见文本，扫描编号标签 / `DEC-E-xx` / 错误码原文 / `idempotency_key` / 「点击看拦截提示」/ 权限码 / `TECH §` / 调试入口）

- 装修模块（微页面列表、编辑器×2、预览×2、底部导航、主题、店铺信息、条款与隐私、同意记录，以及区块库/删除区块/版本历史/发布确认/新建页面/下线/删除页面/导航发布/导航上限/素材选择器/商品选择器/分类选择器/券选择器等弹层）：**可见命中 0**。
- 「异常与边界态」**不在装修页签**（实测页签 6 个：微页面 / 底部导航 / 主题 / 店铺信息 / 条款与隐私 / 同意记录）；`#dec-states` 默认**回退渲染微页面列表**（`states-page` 不存在、`pages-page` 存在），`#dec-states?qa=1` 才渲染 QA 页 → **显式开关门禁成立**。
- 残留见 §32.4 的 P2-2 / P2-3 / P2-4 / P2-5。

**口径 2 定位生效**（通过）

| 入口 | 实测 |
|---|---|
| A 结构列表选中（第 6 个区块·公告） | 画布 `scrollTop` 0 → **172**，目标区块 `is-located` 且在画布可视区内，结构项 `is-located`，属性面板切到「公告 · 第 6 个」 |
| B 预览页未通过项「定位」 | URL 变为 `#dec-editor?id=2&block=1&field=text`；区块高亮；字段错误显示；**焦点落到 `textarea[data-testid=notice-text]`（`data-field=text`）** |
| C 深链 `?block=2&coupon=902&field=coupon-902` | 区块 2 高亮；券卡 902 `is-error` 高亮 + 字段错误「已停用」；**焦点落到 `coupon-remove-902`（`data-field=coupon_template_ids`）** |
| D 深链 `?block=0&field=images` | 区块 0 高亮；字段错误显示；**焦点落到 `banner-pick-images`（`data-field=images`）** |
| E 无效深链 `block=99&field=nope` | 静默忽略：无报错、无 toast、无高亮，页面正常 |

画布可滚动前提成立（`scrollHeight 784 > clientHeight 612`）。观察项：入口 A 无字段上下文，属性面板只切区块、**不聚焦具体控件**（口径未要求该入口聚焦字段，登记备查）。

**口径 3 排序**（通过）

- **真实鼠标拖拽**（Playwright `dragAndDrop`，item3 → item0）生效；**脚本模拟 `dragstart`/`dragover`/`drop`（真实 `DragEvent` + `DataTransfer`）**在首（3→0）、中（0→3）、尾（1→末）三个位置均生效，拖拽中 `is-dragging` / `is-drag-over` 指示类均出现，结构项 `draggable="true"`。
- 上移/下移可用；边界禁用正确（首项上移禁用、末项下移禁用）。
- 任意位置插入：区块库「插入位置」选 0（首）/ 2（中）/ 末尾（`length`）均落在对应索引；「下方插入」预选位置 2 并插入到索引 2。
- 保存一致性：保存后**服务端 blocks 顺序 == 结构列表 DOM 顺序 == 画布 DOM 顺序**；整页重载后三者仍一致。

**口径 4 发布校验**（基本通过，1 处口径差异）

- 待整改页（6 个区块、构造 6 类问题）发布弹层：**8 条未通过项全部符合「第 N 个区块 · 类型 · 对象 · 原因」**，每条均有「定位」按钮；确认按钮 `disabled` 且有阻断提示。
- 点击禁用按钮无任何效果；**强制解除 `disabled` 后点击被前端拦截**（提示「还有 8 项未通过校验，请按上方逐项定位修改后再发布」，弹层不关闭），stub 日志中 `/admin/pages/{id}/publish` 调用**仅 1 次**（来自全通过页的正常发布）→ 阻断有效。
- 逐条定位抽测 3 条（轮播图片 / 已停用券 / 缺少图标）：弹层关闭、区块高亮、字段级错误显示、焦点落到具体控件（`banner-pick-images` / `coupon-remove-902` / `category-name-0`）。
- 字段级即时校验：公告清空即报错、填入即消失；轮播间隔填 99 即报「需为 2–8 秒（当前 99）」、改回 4 即消失；分类名 21 字即报「分类名称不能超过 20 字」、改回即消失；未触碰字段不误报。
- 全通过页：8/8 通过、确认按钮可用、发布成功。
- 差异见 §32.4 的 P2-1。

**口径 5 弹层焦点 / 看小程序 / 底导 6 字**（部分不通过）

- 焦点困守：14 个弹层实测 Tab/Shift+Tab **全部停留在弹层内**（含素材选择器）。Esc 关闭并**归还焦点到触发按钮**：11 个弹层实测全部成立（区块库、删除区块、版本历史、发布确认、素材选择器、新建页面、列表版本历史、导航发布、券选择器、商品选择器、分类选择器）。
- **Tab 循环：12/14 通过，素材选择器 2 个入口（轮播选图、分类图标）失效 → P1-1。**
- 底导文字：4 字无错误（计数 `4/6`）；输入 8 字**即时**提示「最多 6 个字（当前 8 字），请删减」并加错误样式（计数 `8/6`）；点「保存草稿」被拦截并提示，点「发布导航」弹层预检失败且确认按钮禁用；stub 日志中 `/admin/nav` 的 PUT/POST **0 次** → **保存与发布均被阻断**。
- **「看小程序」不指向 localhost：未执行**（P1 停止）。

### 32.4 缺陷与观察项分级

- **P0：无。**
- **P1-1（本批新引入，阻断）**：素材选择器（`AssetPickerDialog`）Tab 循环死锁，键盘无法遍历弹层、**无法到达「确认选择」按钮**。
  - 实测：可聚焦序列 28 项，索引 2 为 `input[type=file][data-testid=picker-upload-input]`（`display:none`、`getClientRects().length === 0`、**`focus()` 无效**）；Tab 从索引 1（`picker-upload-btn`）按下后尝试聚焦索引 2 失败，焦点原地停留；**连续 20 次 Tab 仅在 1 个元素上打转**（distinct=1），始终未到达索引 32 的 `picker-confirm-btn`。分类图标入口同样复现（n=28，visited=1）。
  - 根因：`admin-web/src/utils/dialogFocus.ts:33-41` 的 `getFocusableElements` 只过滤 `el.hidden` 属性、`disabled`、`aria-hidden="true"`，**未排除未渲染元素（`display:none` / 无 client rect）**；`admin-web/src/components/assets/AssetPickerDialog.vue:395-403` 的隐藏 file input **无条件渲染**（上传按钮与分组下拉才是 `v-if="session.canAssetUpload"`）。
  - 影响面：其余 12 个弹层（区块库、删除区块、版本历史、发布确认、新建页面、下线、删除页面、导航发布、导航上限、商品/分类/券选择器）Tab 循环均正常（visited = n，无未渲染可聚焦项）。**推断（未实测）**：无 `asset:upload` 权限的账号下隐藏 input 将成为索引 0，弹层打开时焦点可能无法移入弹层；本轮尝试用拦截 `/admin/auth/me` 构造该账号未生效（权限未变），故按推断登记、不计为已验证。
  - 修复建议（供 04 参考，05 不改业务代码）：`getFocusableElements` 增加「实际可聚焦」判定（如 `offsetParent !== null` 或 `getClientRects().length > 0`，并排除 `visibility:hidden` / `content-visibility:hidden`），或给该 file input 加 `aria-hidden="true"` + `tabindex="-1"`。
- **P2-1（预检口径不一致，不阻塞）**：仅引用「不存在券（#999）」的页面，**编辑器入口与列表入口各报 1 条未通过项并禁用确认按钮，预览入口显示 3/3 通过、确认按钮可点**。根因是既有逻辑（预览页 `couponLookup` 取自 preview 响应 `props.coupons`，缺失券不在其中，本批未改该计算），但本批新增的「有未通过项即禁用确认」门槛在该入口存在缺口；服务端仍会 400 拒绝（`COUPON_TEMPLATE_NOT_FOUND`），无脏数据风险。另：同一待整改页预览页列出 7 条、编辑器列出 8 条，差异即「券 #999 不存在或已删除」。
- **P2-2（口径待裁定，不阻塞）**：错误态下**次级展示错误码原文**，与口径 1「不出现 `BANNER_IMAGES_REQUIRED` 等错误码原文」存在解释冲突。实测可见：`错误码：NAV_TEXT_TOO_LONG`（底导保存被拦截）、`错误码：PAGE_NOT_FOUND · HTTP 404`（编辑器加载 404）、`错误码：LINK_INVALID`（编辑器保存被拒）、`错误码：BANNER_IMAGES_REQUIRED · HTTP 400`（发布弹层，注入真实 400 响应）。默认（无错误）状态下装修模块可见命中为 0。若负责人按「任何状态都不出现错误码原文」执行，需 04 移除或折叠这些次级错误码行（该口径即升为 P1）。
- **P2-3（范围外残留，不阻塞）**：素材中心「业务口径」弹层（**悬停即显**，实测 `painted=true`）仍显示 `asset:read` / `asset:upload`（`admin-web/src/utils/pageRules.ts:12`），而 04 自报本批已清理 `asset:read`；分类管理页同类弹层已干净。
- **P2-4（范围外残留，不阻塞）**：`#dec-states` 默认回退微页面列表时，顶栏「业务口径」弹层仍显示「06 装修模块异常码…（对应需求 v0.3 §8.2 与 TECH §15.3–15.4）」（`pageRules.ts:20`，实测弹层已绘制）。该路由不在任何导航中，需手工输入 URL 才可达。
- **P2-5（折叠区残留，不阻塞）**：发布弹层折叠「技术详情」内保留 `idempotency_key`；编辑器券区块折叠「技术详情」内保留 `DEC-E-15` / `404 COUPON_TEMPLATE_NOT_FOUND` / `400 COUPON_DISABLED`。实测**默认不渲染**（`details.open === false`、弹层 `innerText` 不含该词、命中测试显示被弹层主体遮挡），**点击展开后可见**（一次点击可达）。
- **观察项**：结构列表选中入口不聚焦具体字段（无字段上下文）；预览页与编辑器未通过项条数差异（见 P2-1）。

### 32.5 未测项与残留风险（如实，不计为通过）

- **因 P1 停止而未执行**：「看小程序」不指向 localhost（默认未配置态、配置为 localhost 应回退、配置为非 localhost 应可点，三态均未实测）；回归四项（券选择器、预览默认模式、LinkPicker、中文标签）**未执行**。
- 未在真实后端（Rust + PG + Redis）上验证，全部证据来自 05 自建隔离 stub（接口形状按 `admin-web/src/api/*` 与 `types.ts` 对齐，**服务端发布/回滚/校验的最终裁决未验证**）。
- 未验证真实微信小程序端渲染、未验证多浏览器（仅 Chrome）、未做性能/并发测试（本批为前端体验整改，不涉及压测口径）。
- 未复跑 `e2e/` 既有脚本；04 自报「旧 `#dec-states` e2e 脚本未更新」——本轮结论不依赖该脚本（主要路径已用真实浏览器覆盖），但**该脚本仍不可作为回归依据**。
- 未验证 `local/develop` 合并后回归（未合并）；未触碰生产、云端或他人环境。

### 32.6 证据路径与复现命令

证据目录（工作树外）：`c:\Users\leooo\.trae-cn\team\projects\temp_20261231_22\evidence-3-ux\`

- 探针脚本：`stub-server.mjs`（隔离后端）、`probe-lib.mjs`（公共库）、`p1-text.mjs`、`p1b-details.mjs`、`p1c-states-rule.mjs`、`p2-locate.mjs`、`p3-sort.mjs`、`p4-publish.mjs`、`p4b-coupon-gap.mjs`、`p5-focus-nav.mjs`、`p5b-focus-cycle.mjs`、`p5c-confirm.mjs`、`p5d-noupload.mjs`。
- 结果 JSON：`p1-visible-text.json`、`p1b-details.json`、`p1c-states-rule.json`、`p2-locate.json`、`p3-sort.json`、`p4-publish.json`、`p4b-coupon-gap.json`、`p5-focus-nav.json`、`p5b-focus-cycle.json`、`p5c-confirm.json`、`p5d-noupload.json`；stub 请求日志 `stub-requests-p3.log` / `-p4.log` / `-p5.log` / `-p5c.log`。

```powershell
# 1) 隔离 stub 后端（05 自建，内存数据，不连真实 PG/Redis/微信）
$env:STUB_PORT='18971'; $env:STUB_LOG="$PWD\stub-requests.log"
node c:\Users\leooo\.trae-cn\team\projects\temp_20261231_22\evidence-3-ux\stub-server.mjs

# 2) admin-web dev（代理指向 stub；工作树只读运行，不改文件）
$env:API_PROXY_TARGET='http://127.0.0.1:18971'
npm --prefix C:\My_Project_Leo\TraeStage3\wt\fix-3-ux run dev --workspace=admin-web

# 3) 逐项探针（在证据目录执行）
cd c:\Users\leooo\.trae-cn\team\projects\temp_20261231_22\evidence-3-ux
node p1-text.mjs; node p1b-details.mjs; node p1c-states-rule.mjs
node p2-locate.mjs; node p3-sort.mjs
node p4-publish.mjs; node p4b-coupon-gap.mjs
node p5-focus-nav.mjs; node p5b-focus-cycle.mjs; node p5c-confirm.mjs; node p5d-noupload.mjs
```

### 32.7 交付

- 仅向本工作树 `QUALITY.md` 追加 §32（读文件确认当前最大章节号为 31，顺延为 32，未撞号；文件内无 §28）；提交到 `fix/3-ux-p1`，**未推送、未合并、未改 `local/develop`**。
- 05 未修改任何业务代码、测试代码或迁移；隔离产物（stub、探针、JSON、日志）均在工作树外的证据目录，dev server 与 stub 进程已停止，是否清理由 01 决定。
- 未连接云端、生产或他人库；未读取他人凭据（stub 自设口令与自造脱敏数据）。

### 32.8 P1-1 修复复验与上轮未执行项补跑（2027-01-01；被验 HEAD `617077405254717ced200a265ef46495e5760e88`，位于 05 的 `fa98eea` 之上）

- **结论：P1-1 已修复并复验通过；上轮因停止而未执行的「看小程序」三态与四项回归全部补跑通过；本轮未发现新的 P0/P1。**
- 修复范围（`git diff fa98eea..6170774`）：5 个文件 = `admin-web/src/utils/dialogFocus.ts`（+170/−28）、`admin-web/src/components/assets/AssetPickerDialog.vue`（+2）、`admin-web/src/utils/__tests__/decorationUx.test.ts`（+146）、`PROGRESS.md`、`TECH.md`；**未改 `QUALITY.md`，无 Rust、接口、迁移、依赖变更**。
- 对象核对：主机 `HOPERIGHT` / `leooo`；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-3-ux`；分支 `fix/3-ux-p1`；HEAD `6170774…`；`git status` 干净；`local/develop` 仍 `7e16588`（未动）。

1. **P1-1 复验**（真实 headless Chrome；判定基准为「逐元素 `focus()` 后校验 `activeElement`」得到的真实可聚焦集合，而非复刻应用判定逻辑）
   - **轮播选图入口**：候选 33 项、真实可聚焦 32 项（隐藏 `picker-upload-input` 被排除）；正向 Tab **32/32 全覆盖且严格 +1 循环**、反向 Shift+Tab **32/32 全覆盖且严格 −1 循环**；**全程从未聚焦隐藏 file input**；**到达「确认选择」**；Esc 关闭并归还焦点到 `banner-pick-images`。
   - **分类图标入口**（单选，打开即满 1/1）：10 张卡片均为 `aria-disabled="true"`；实测 DOM 点击被应用拒绝并提示「已达选择上限（最多 1 张），其余素材已置灰不可选；再次点击已选素材可取消」，选择未变 → 确为不可操作，**Tab 跳过属正确行为（非缺陷）**；键盘 Tab 到「清空已选」→ Enter 后卡片恢复 `aria-disabled="false"`，Tab **10/10 全覆盖**；Tab 到卡片 → Enter 选中 → Tab 到「确认选择」→ Enter 关闭并归还焦点到 `category-icon-btn-0`。
   - **键盘全流程**（仅 Tab / Shift+Tab / Enter）：两个入口均完成「选图 → 确认」并真实落地——轮播图片由 2 张变 3 张（字段显示「图片 · 3 / 10」），分类图标按钮变为「更换图标」。
   - **12 个其他弹层抽查**（区块库 11 / 删除区块 3 / 版本历史 4 / 发布确认 14 / 新建页面 6 / 下线 3 / 删除页面 3 / 导航发布 3 / 导航上限 2 / 商品选择器 6 / 分类选择器 4 / 优惠券选择器 5）：正反向均 **n/n 全覆盖且严格循环**、无焦点逃逸、Esc 关闭并归还焦点 → **无回归**。
   - **修复副作用核查**：新增的 `aria-disabled="true"` 排除规则在 admin-web 内仅另一处使用（`admin-web/src/views/UserDetailView.vue:280` 的页面按钮，不在任何焦点困守弹层内）→ 对其他弹层无影响。

2. **「看小程序」三态**（微页面列表 / 底部导航 / 主题 / 店铺信息 4 个页面；`VITE_MP_PREVIEW_URL` 三种取值各重启一次 dev server 实测）
   - **未配置**：4/4 渲染禁用占位「看小程序（未配置地址）」，无链接；页面可见文本与全部 `a[href]` 均无 localhost。
   - **配置为 `http://localhost:5174/#dec1`**：4/4 **仍为禁用占位**（localhost 拦截成立），无链接、无 localhost 可见文本与 href。
   - **配置为 `https://mp.example.com/#dec1`**：4/4 渲染 `<a href="https://mp.example.com/#dec1" target="_blank" rel="noopener">看小程序</a>`；真实点击弹出新标签页，popup URL = `https://mp.example.com/#dec1`（路由拦截记录 `GET document https://mp.example.com/`），原页面仍停在 `#dec-pages`（不丢失当前页）。

3. **四项回归（均通过）**
   - **券选择器**：3 行中文券名与状态（启用 / 停用 / 未开始提示），搜索框 placeholder「按券名称搜索」；按名称搜索「满」→ 仅 #901、「停用」→ 仅 #902；选中后计数「已选 1 / 6 张」；确认后弹层关闭，字段显示券名 + 面额 + 门槛 + 有效期 + 「移除」；弹层可见文本内部标识命中 **0**；**预览真实券卡**（`props.coupons`）：`preview-coupon-card` #901 名称「满 199 减 20」、金额「¥20」、条件「满 ¥199.00 可用」、有效期、「满减券」、「领券」，非 fallback 卡。
   - **预览默认模式**：无未发布修改页（#1）默认**线上快照**（`preview-mode-online` 激活）、**无草稿蓝条**、**发布按钮禁用**（title「草稿与线上一致，无需发布」）、徽标「线上快照 · 与线上一致」；手动切草稿后蓝条仍隐藏、发布仍禁用；有未发布修改页（#2）默认**草稿预览**、蓝条含「直到点击发布」、发布可用；手动切线上后蓝条隐藏。
   - **LinkPicker**：编辑器轮播图 / 图片 / 公告三处与底部导航共用同一组件；轮播图与图片类型集合含「优惠券」，公告另含「社区」「我的」；底导 7 项（微页面 / 商品 / 分类 / 商品列表 / 社区 / 我的 / 购物车）**不含 coupon** 且无「不跳转」（`allow-empty=false`）；微页面目标下拉仅列已发布页（首页（#1）、已发布活动页（#3））；选中后 summary「当前目标：微页面 #1」；**切换到优惠券后旧目标不残留**（券 ID 输入框为空、无目标下拉、summary「当前目标：优惠券」）；填 901 → 「当前目标：优惠券 #901」；**清空类型后无目标控件且无 summary**；底导选「购物车」→ 提示「跳转站内购物车」且无目标下拉。
   - **中文标签**：编辑器 7 个区块结构标题全中文（轮播图 / 图片 / 商品列表 / 分类导航 / 优惠券 / 公告 / 富文本，含「2 张图片」「单图 1 张」「手动 2 个 · 2 列」「2 个分类」「1 张券」「17 字」）；逐区块属性面板、编辑器整页、预览页 #1 / #2 的可见文本对 snake_case 与英文键名（`images` / `interval_seconds` / `layout` / `coupon_template_ids` / `product_ids` / `icon_asset_id` / `target_id` / `block_type` 等）扫描**命中均为 0**。

4. **门禁复核（05 自跑）**：`npm run typecheck` EXIT=0；`npm run lint` EXIT=0；`npm test`（vitest）**39 文件 / 285 passed**（与 04 自报一致；`decorationUx.test.ts` 由 6 条增至 7 条，新增弹层 Tab 困守用例）；`npm run build --workspace=admin-web` EXIT=0（296 modules）。

5. **本轮缺陷分级**：**P0 无、P1 无**（P1-1 已闭环）。新增观察项（不阻塞）：
   - 券选择器列表行不可键盘聚焦（`dec-picker-row` 无 `role` / `tabindex`，仅 `@click`；本轮实测该弹层真实可聚焦 5 项均不含券行）——**既有实现、非本批引入**，建议后续补键盘可达。
   - 素材卡支持 Enter 但未处理空格键（既有实现）。
   - §32.4 记录的 P2-1～P2-5 本轮**未重新扫描**（修复仅动 `dialogFocus.ts` 与 `AssetPickerDialog.vue`，与上述各项无交集），结论沿用 §32.4。

6. **本轮未测项（如实）**：仍未在真实后端（Rust + PG + Redis）验证，全部证据来自 05 自建隔离 stub；未复跑 `e2e/` 既有脚本（04 自报旧 `#dec-states` e2e 未更新）；未做多浏览器、性能与并发测试；未验证合并 `local/develop` 后回归（未合并）；`127.0.0.1` / `[::1]` 形态的 localhost 拦截仅由单测覆盖，浏览器侧只实测了 `localhost` 主机名形态。

### 32.9 本轮结论与交付

- **结论：通过。P1-1 已修复并复验通过，上轮未执行项（「看小程序」三态、四项回归）全部补跑通过，门禁与 04 自报一致（285 条），本轮无 P0/P1 → 判定「可合并」**；合并与推送仍须 01 / 负责人另行授权，05 不执行合并。
- 仅向本工作树 `QUALITY.md` 追加 §32.8–§32.9（未新开顶层章节号、未撞号）；提交到 `fix/3-ux-p1`，**未推送、未合并、未改 `local/develop`**（仍 `7e16588`）。
- 05 未修改任何业务代码、测试代码或迁移；隔离产物（stub、探针、JSON、日志）均在工作树外证据目录 `c:\Users\leooo\.trae-cn\team\projects\temp_20261231_22\evidence-3-ux\`，dev server 与 stub 进程已停止，是否清理由 01 决定。

## 33 店铺装修 PC 后台 P2 整改独立验收（2027-01-01）

### 33.1 结论

- **结论：有条件通过；未发现 P0/P1。** 八条口径中 **6 条完全通过**（口径 2 / 3 / 4 / 5 / 6 / 7）、**2 条部分通过**（口径 1、口径 8）；门禁自跑全部 EXIT=0，admin-web 单跑 **23 文件 / 166 passed**，与 04 自报 166 条一致；上一批 P1 五项回归全部通过。
- 口径 1 未完全达成：预览页线上空态**本批新增**文案「该页面尚未发布」含裸「页面」，与「术语统一微页面」冲突（**D4**）。
- 口径 8 未完全达成：左栏 / 行内「更多」菜单的真实点击、Enter/Space 展开、Esc 收起（焦点在「更多」按钮上时焦点保留）均通过；但**焦点位于菜单项时按 Esc 收起后焦点落到 `<body>`**（**D1**），**长列表滚到底时末项菜单被列表容器裁剪不可见**（**D3**）。
- 缺陷分级：**P0 无、P1 无**；**P2 × 4（D1–D4）**、既有 **P3 × 1（D5，非本批引入）**。D1–D4 均不阻断关键路径（所有操作仍可完成），但 D1 直接违反本批验收点「Esc 收起、焦点不丢」。**若负责人将该验收点视为硬门槛，D1 应升级为 P1 并阻断本批**；是否合并由 01 / 负责人决定，05 不执行合并。

### 33.2 对象与环境核对

- 主机 `HOPERIGHT` / `leooo`；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-4-ux`；分支 `fix/4-ux-p2`；HEAD `10050bc4def8bb236eb3dcddd3659067a4a94118`（单提交 `10050bc`）；基线 `origin/main = cd42c1832981040b1705c35e8289dfd925418a9e`，`merge-base HEAD origin/main = cd42c18`（HEAD 直接基于基线）；验收开始时 `git status` 干净。
- 变更范围 `git diff cd42c18..HEAD`：**14 个文件 / +649 −128** = `admin-web/src` 12 个（AssetPickerDialog、PublishPageDialog、VersionsDialog、decoration.css、decoration.ts、decorationP2.test.ts 新增、DecorationEditorView、DecorationNavView、DecorationPagesView、DecorationPreviewView、DecorationShopView、DecorationThemeView）+ `PROGRESS.md` + `TECH.md`。**无 Rust、无接口契约、无迁移、无依赖（package.json / lock / Cargo）变更**；`shared/`、`miniprogram/`、`e2e/`、`QUALITY.md` 均不在本批变更内。
- 验收环境（05 自建隔离）：stub 后端 `127.0.0.1:18981`（自造脱敏数据：14 页含首页 / 待整改页 / 已发布页 / 16 区块长页 / 多券对照页 / 已下线页 / 填充页，6 类券，10 素材，4 导航项）+ admin-web dev server `127.0.0.1:5173`（`API_PROXY_TARGET` 指向 stub）+ playwright-core 驱动本机 headless Chrome，视口 **1440×900**。未连接云端、生产或他人库；未读取他人凭据。

### 33.3 门禁（05 自跑，不采信 04 日志）

| 命令 | 结果 |
| --- | --- |
| `npm run typecheck`（admin-web `vue-tsc` + miniprogram `tsc` ×2） | EXIT=0 |
| `npm run lint`（eslint admin-web/src miniprogram/src miniprogram/preview shared e2e） | EXIT=0 |
| `npm test`（根，全量） | **40 文件 / 299 passed** |
| `npm run test --workspace=admin-web` | **23 文件 / 166 passed**（与 04 自报 166 一致） |
| `npm run test:unit --workspace=miniprogram` | **15 文件 / 116 passed** |
| `npm run build --workspace=admin-web` | EXIT=0（296 modules；>500 kB chunk 提示为既有告警） |

- 根跑 40 文件 = admin-web 23 + miniprogram 15 + `shared/time.test.ts` 1 + `miniprogram/scripts/scan-dist.test.mjs` 1（后者仅根跑包含，3 条）；299 = 166 + 116 + 14 + 3。

### 33.4 八条口径逐条验证（真实浏览器端到端）

1. **术语统一「微页面」+ 按钮文案 —— 部分通过**
   - 8 个装修页面（列表 / 编辑器 / 预览已发布态 / 导航 / 主题 / 店铺 / 条款 / 同意记录）**可见文本**裸「页面」命中 **0**、内部标识（`PAGE_NOT_PUBLISHED` / `DEC-E-*` / `idempotency_key` / snake_case 等）命中 **0**；另扫 10 个弹层与菜单（新建微页面、列表版本历史、列表更多菜单、下线确认、删除确认、区块库、编辑器更多菜单、删除区块确认、发布确认、素材选择器）可见文本内部标识命中 **0**（发布确认内 `idempotency_key` 仅在折叠「技术详情」）。
   - 文案：编辑器 `立即保存` / `发布…` / 自动保存时间「草稿已自动保存 2026-12-31 18:00:00」+ 提示「立即保存不改变线上版本…」；列表 14 行按钮统一 `发布页面`（无「重新发布」）、`新建微页面`；导航 `立即保存` / `发布导航`；结构标题「微页面结构 · 7 上限 20」。
   - **未达成**：预览页线上空态新增文案「该页面尚未发布」含裸「页面」（D4）；静态扫描（剥离 script / details / 注释）全装修模块仅此 1 处。
2. **编号 1 基展示 + 定位参数 0 基不变 —— 通过**
   - 长列表页（16 区块时）：左栏标题 `1 · 轮播图` … `16 · 轮播图`、画布角标 1 基、右侧面板「第 1 个 / 第 5 个」、预览草稿态标签「第 1 个 · 轮播图」、发布校验「第 2 个区块 · 优惠券」；后续探针把该页扩到 20 区块，末项（index 19）仍按 1 基展示。
   - 定位参数仍 0 基且行为不变：发布弹层「定位」→ 左栏高亮「2 · 优惠券」、焦点落到 `coupon-remove-902`、字段错误「已停用」；列表侧定位 → URL `#dec-editor?id=5&block=1&coupon=999&field=coupon-999` → 高亮「2 · 优惠券」、焦点 `coupon-remove-999`；深链 `block=0` → 「1 · 轮播图」、`block=2` → 「3 · 公告」、`block=99` → 忽略且无报错。1 基展示与 0 基参数并存未串号。
3. **列表页与编辑器共用同一套发布校验 —— 通过**
   - 多券对照页（券 #901 启用 / #902 停用 / #999 不存在）：两侧均 **10 项**，key 序列 / 文案 / 通过状态 / 未通过文案 / 确认按钮禁用态**完全一致**（摘要均「8 / 10 通过」，确认按钮均禁用）；券**按张拆**为 3 条（`coupon-1-901/902/999`），**无合并行**「优惠券引用存在且启用」；未通过项**逐条带定位**（仅 `count` 与 `nav` 无区块上下文故无定位）。
   - 全部通过页（#1）：两侧均 13 项、摘要「13 / 13 通过」、确认按钮均可用。
   - 强制解除禁用后点击确认：两侧均被前端拦截并提示「仍有 N 项未通过，请先修复」，弹层未关闭、无发布请求。
4. **单图模式 —— 通过**
   - 单图：字段标签「图片 · 1 / 1」；选择器标题「选择图片（单图）」+「单选」+「已选 1 / 1 张；再次点击已选素材可取消」；**无**「多选 · 最多 10 张」、**无**顺序角标（`.as-order-badge` / `.as-mini-order` 均 0）；未选卡片 `aria-disabled="true"`，真实点击被拒并提示「已达选择上限（最多 1 张）…」，选择未变；取消已选后改选另一张 → **只回填 1 张**。
   - 切双列：标签「图片 · 1 / 10」、选择器「选择图片（双列，最多 10 张）」+「多选 · 最多 10 张」+ 顺序角标 1/2/3，再选 2 张 → 回填 3 张；切回单图 → 收敛为首张、标签「图片 · 1 / 1」。
   - 空图片区块：标签「图片 · 0 / 1」，选 1 张后回填 1 张。
   - 未测：双列回填顺序依赖后端 `/admin/assets/picker` 的 `selected` 顺序（05 的 stub 按素材 id 排序），未在真实后端验证。
5. **预览入口 from 与返回 —— 通过**
   - 列表：href `#dec-preview?id=1&from=pages` → 新标签页返回按钮 `preview-back-list`「返回列表」→ 点击后 `#dec-pages`。
   - 编辑器（选中 index 2）：href `from=editor&block=2` → 返回按钮 `preview-back-edit`「返回编辑」→ 点击后 `#dec-editor?id=1&block=2`，左栏高亮「3 · 商品列表」、画布高亮 index 2。
   - 无 `from`（直接打开预览）：默认「返回编辑」；编辑器未显式选中时带 `block=0`（默认选中首块）。
6. **未发布徽标与线上空态 —— 通过（含 D4 文案问题）**
   - 从未发布页：徽标**仅**「未发布」；草稿蓝条存在；切线上 → 空态标题「该页面尚未发布」+ 说明「发布后，这里会显示小程序线上效果。当前草稿仅后台可见。」
   - **正文可见文本**无 `PAGE_NOT_PUBLISHED`、无 `404`、无 `DEC-E-01/E-02`；错误码仅存在于默认收起的 `<details>技术详情</details>`（`open=false`），展开后可见「错误码：PAGE_NOT_PUBLISHED」。
   - 已发布且无未发布修改页徽标「线上快照 · 与线上一致」。
7. **版本历史 —— 通过**
   - 0 版本页（从未发布）：弹层副标题「尚未发布」，**无**「当前线上 v0」；v3 页「当前线上 v3」；v1 页「当前线上 v1」；回滚确认文案含「当前线上 v3 的内容将被替换」。
8. **更多菜单收纳 + 右侧唯一操作带 + 字号/浅灰 —— 部分通过**
   - 左栏：`.dec-struct-ops` 行内操作 **0** 处；真实点击验证 上移 / 下移 / 下方插入（插入位置 = index+1）/ 复制 / 删除（保留二次确认：取消后不变、确认后删除）全部生效；首项「上移」、末项「下移」禁用；点外部关闭、同时只开一个菜单。
   - 键盘：Enter 展开、Space 展开、Esc 收起（焦点在「更多」按钮上时**焦点保留**）；Tab 覆盖 5 个菜单项后进入下一个「更多」按钮，Shift+Tab 可回退；菜单项 Enter / Space 均可触发。
   - 列表：菜单外 `page-offline-btn` / `page-delete-btn` **0** 处（15 行 / 15 个「更多」按钮）；首页行「下线 / 删除」均禁用、草稿行「下线」禁用、已发布行均可用；下线 / 删除均保留二次确认（取消不变、确认后状态变更 / 行移除）。
   - 右侧唯一一套操作：`prop-move-up` / `prop-move-down` / `prop-copy-block` / `prop-delete-block` 各 **1** 处，分隔线 `prop-ops-sep` 1 处（1×18px、`rgb(214,214,220)`，DOM 与视觉上均在「删除」之前）。
   - 字号 / 浅灰：8 个装修页面根内计算样式 **11px = 0 处**、`rgb(142,142,147)` = 0 处、`--text-3 = #6e6e73`；样本 `.hint` 12px、`.dec-struct-sub` 12px 且色值 `rgb(110,110,115)`、`.dec-more-item` 12px。
   - **未达成**：D1（菜单项内 Esc 焦点丢失）、D3（长列表末项菜单被裁剪）。

### 33.5 上一批 P1 回归（全部通过）

1. **焦点困守与 Esc**：11 个弹层（区块库 11 / 素材选择器 28 / 商品选择器 6 / 分类选择器 4 / 优惠券选择器 5 / 版本历史 4 / 发布确认 14 / 删除区块 3 / 新建微页面 6 / 列表版本历史 4 / 导航发布 3）正反向 Tab **n/n 全覆盖、无逃逸**、Esc 关闭并**归还焦点到触发按钮**；单图 / 分类图标单选入口在缩略图失败态稳定后复核 **14/14、12/12 全覆盖**（未选卡片 `aria-disabled="true"` 被 Tab 跳过属正确行为）。**唯一例外为菜单项触发的弹层（D2）**。
2. **定位滚动高亮**：预览页未通过项「定位」→ 编辑器左栏 `is-located` + 画布 `is-located`；长页深链 `block=<末项>&field=text` → 画布 `scrollTop>0` 且目标区块在画布可视区内。
3. **拖拽排序与任意插入**：真实 `dragAndDrop`（item3 → item0）顺序生效；插入位置 0 / 2 / 末尾三次均落在预期索引。
4. **字段级即时校验与确认按钮禁用**：公告清空 → 立即报错、回填即消失；轮播间隔 99 → 报错、回到 4 消失；分类名 21 字 → 报错、恢复「生鲜」消失；未触碰字段无错误；发布弹层存在未通过项时确认按钮禁用。
5. **底导字数拦截**：8 字文本 → 立即计数与错误提示；点击「立即保存」被拦截（错误横幅）；「发布导航」弹层预检失败且确认按钮禁用；stub 请求日志中 `/admin/nav` 的 PUT / POST **0 次**。
6. **黑话清理**：见 §33.4 第 1 条（可见文本内部标识命中 0）。

### 33.6 缺陷分级、复现与证据

- **D1（P2，违反本批验收点「Esc 收起、焦点不丢」）**：「更多」菜单展开后焦点位于**菜单项**时按 Esc，菜单收起但焦点落到 `<body>`。
  - 复现（编辑器）：`#dec-editor?id=4` → `focus('[data-testid="block-more-5"]')` → `Enter` → `Tab`（焦点 `block-up-5`）→ `Esc` → `document.activeElement` = `BODY`、`block-more-menu-5` 已关闭；对照：焦点在 `block-more-6` 上按 Esc → 焦点仍在 `block-more-6`。
  - 复现（列表）：`#dec-pages` → `page-more-btn-5` → `Enter` → `Tab`（焦点 `page-delete-btn`）→ `Esc` → `activeElement` = `BODY`。
  - 同类：菜单项执行内联动作后焦点同样丢失（上移 / 复制后 `activeElement` = `BODY`）。
  - 证据：`p8d-esc-focus.json`、`p8c-keyboard-focus.json`。
- **D2（P2，P1「Esc 归还焦点」在新增入口失效）**：由**菜单项**触发的弹层，Esc 关闭后焦点未归还（`BODY`）：删除区块（键盘与鼠标两条路径）、下方插入（区块库）、列表下线、列表删除。
  - 对照（未回归）：`add-block-btn` → 区块库、`prop-delete-block` → 删除区块、`page-versions-btn` → 版本历史、`publish-btn` → 发布确认、`create-page-btn` → 新建微页面、`nav-publish-btn` → 导航发布、素材 / 商品 / 分类 / 优惠券选择器等 **11 个弹层**均正确归还。
  - 根因：`v-focus-trap` 在 `mounted` 记录 `document.activeElement`（此时为菜单项），菜单在打开弹层的同一 tick 关闭（`runBlockMenuAction` / `closePageMenu()`），`unmounted` 因 `previous.isConnected === false` 不归还焦点。
  - 证据：`p8c-keyboard-focus.json`、`p8b-list-menu.json`、`admin-web/src/utils/dialogFocus.ts:211-245`。
- **D3（P2）**：长列表（20 区块）滚到底后点击**末项**「更多」，菜单完全落在 `.dec-struct-list`（`max-height:640px; overflow-y:auto`）可视区之外，5 个菜单项均不可见。
  - 实测：列表可视区 `292–932`、菜单 `930–1098`、`menuWithinList=false`、5 项 `elementFromPoint` 均未命中；首项 / 中部项菜单正常可见。
  - 继续滚动到新底部后菜单进入可视区（`754–922`），真实鼠标点击「删除」成功弹出确认；键盘路径（Tab 进入菜单项）浏览器自动滚动，菜单可见。
  - 列表页表格末行菜单容器底边超出 1440×900 视口 2px，但两个菜单项均可见可点（不构成缺陷）。
  - 证据：`p8-editor-menu.json`、`d3-clip-confirm.json`、`d3b-click-check.json`。
- **D4（P2 / 口径待裁定）**：预览页线上空态文案「该页面尚未发布」含**裸「页面」**，与口径 1「术语统一微页面」冲突；本批新增单测 `decorationP2.test.ts` 的裸「页面」断言仅覆盖 Editor / Pages / Nav / Shop / Theme，**未覆盖 `DecorationPreviewView.vue`**。另：已下线页（`status=offline`）线上空态同样显示「该页面尚未发布」，与实际状态不符（应为已下线）。
  - 证据：`p567-preview-versions.json`（`barePageInOnlineMode` / `offlinePage`）、`scan-terminology.json`（全模块唯一 1 处）。
- **D5（P3，既有，非本批引入）**：下线确认弹层固定显示提示「内置首页不可下线。下线后可在版本历史中查看历史版本，或随时重新发布。」，对非首页同样展示（`DecorationPagesView.vue` 该行在基线已存在，本批仅改其上方 title 文案 页面 → 微页面）。

### 33.7 e2e 脚本修改（测试脚本，非业务改动）

- 背景：`e2e/decoration06-verify.mjs` 因下线 / 删除 / 上移 / 下移移入「更多」菜单而失效。05 按要求改为**先展开菜单再操作**，共 5 处：
  1. 首页行：`page-more-btn-${homeId}` 展开 → 断言 `page-offline-btn` / `page-delete-btn` 禁用 → `Esc` 收起并等待菜单卸载。
  2. 编辑器下移：`block-more-0` → `block-more-menu-0` → `block-down-0`。
  3. 编辑器删除：`block-more-2` → `block-more-menu-2` → `block-remove-2`。
  4. 列表下线：`page-more-btn-${id}` → `page-more-menu-${id}` → `page-offline-btn`。
  5. **额外修复（既有失效，非本批菜单引起）**：编辑器预览入口为 `target="_blank"`，原脚本在原页面等待 `preview-page` 必然超时；改为 `Promise.all([adminCtx.waitForEvent('page'), p.click(...)])`，在新标签页完成徽标 / 草稿画布 / 线上画布断言与截图后 `close()`。
- 校验：`node --check e2e/decoration06-verify.mjs` EXIT=0；`npm run lint` EXIT=0；5 处改动步骤在真实浏览器按脚本选择器序列**逐步回放通过**（`e2e-replay.json`：首页菜单禁用态与 Esc 收起、更多 → 下移后结构与画布一致、更多 → 删除弹层含「仅从当前草稿移除」、列表更多 → 下线二次确认、预览新标签页徽标「未发布」且草稿画布含草稿文案 / 线上画布不含）。
- **未执行**：`e2e/verify.mjs` 全量（需真实后端 + 小程序预览服务），本轮仅回放改动步骤；其余既有 e2e 未复跑。

### 33.8 未测项（如实）

- 未在真实后端（Rust + PG + Redis）验证；全部浏览器证据来自 05 自建隔离 stub（自造脱敏数据）。
- 未复跑 `e2e/verify.mjs` 全量；未验证真实后端下发布 / 回滚 / 权限码 / 幂等与对账。
- 双列多选回填顺序（依赖后端 `selected` 顺序）、已下线页预览徽标（依赖后端 preview 的 badge 口径）未在真实后端验证。
- 小程序端本批无变更，未做开发者工具 / 真机验证；未做多浏览器、性能与并发测试；未验证合并 `local/develop` 后回归（未合并）。
- 视口为 1440×900；其他分辨率下菜单可见性未逐一验证（D3 与视口相关的部分已注明）。

### 33.9 交付

- 仅向本工作树 `QUALITY.md` 追加 §33（读文件确认当前最大章节号为 32，顺延为 33，未撞号）。
- 提交：`e2e/decoration06-verify.mjs` 单独一个提交（测试脚本修改，见 §33.7），`QUALITY.md` 单独一个提交；均在 `fix/4-ux-p2`，**未推送、未合并、未改 `local/develop`**。
- 05 未修改任何业务代码、迁移或单元测试（仅上述 e2e 脚本与本文件）；隔离产物（stub、探针、JSON、日志）均在工作树外证据目录 `c:\Users\leooo\.trae-cn\team\projects\temp_20270101_04\evidence-4-ux\`，dev server 与 stub 进程在本轮结束时停止，是否清理由 01 决定。

### 33.10 D1–D4 修复定向复验（2027-01-01；被验 HEAD `56e5313bbcf0732a46abebb7dfc2c87e83ae9eab`，位于 05 的 `066bf18` 之上）

- **结论：D1–D4 全部复验通过并关闭；本轮未发现 P0/P1，也无新增 P2。** 门禁自跑全绿（根 `npm test` **40 文件 / 303 passed**，与 04 自报 303 一致；admin-web 23 文件 / 170；miniprogram 15 文件 / 116；build 0）。
- 对象核对：主机 `HOPERIGHT` / `leooo`；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-4-ux`；分支 `fix/4-ux-p2`；HEAD `56e5313…`；`git status` 干净；`local/develop` 仍 `7e16588`（未动）。
- 修复范围 `git diff 066bf18..56e5313`：**7 个文件 / +451 −41** = `admin-web/src/utils/dialogFocus.ts`、`admin-web/src/views/DecorationEditorView.vue`、`DecorationPagesView.vue`、`DecorationPreviewView.vue`、`admin-web/src/utils/__tests__/decorationP2.test.ts`、`PROGRESS.md`、`TECH.md`；**未动 `QUALITY.md` 与 `e2e/decoration06-verify.mjs`；无 Rust、接口、迁移、依赖变更**。
- 复验环境：隔离 stub（`STUB_PORT=18981`）+ dev server `127.0.0.1:5173`（`API_PROXY_TARGET` 指向 stub）+ headless Chrome，视口 1440×900；探针 `r1-d1d4.mjs`、`r2-detail.mjs`，e2e 改动步骤回放 `e2e-replay.mjs`。

1. **D1 焦点归还（通过）**
   - 编辑器：焦点在菜单项 `block-up-5` 按 Esc → 菜单关闭、焦点回 `block-more-5`；列表：焦点在 `page-delete-btn` 按 Esc → 焦点回 `page-more-btn-2`（均为「更多」按钮，不再落 `body`）。
   - 菜单动作后焦点：上移（idx 5 → 4）→ `block-more-4`；下移（idx 0 → 1）→ `block-more-1`；复制（idx 3）→ 新副本 `block-more-4`（区块 19 → 20，副本类型与源一致）；删除末项（idx 19）→ 就近 `block-more-18`（20 → 19，未落 `body`）。
   - 目标变化与上限：复制在 20 区块上限时不新增区块、toast「单页最多 20 个区块，请先删除不需要的区块」、焦点仍回 `block-more-4`；「下方插入」在上限时按钮为禁用。
2. **D2 菜单触发弹层的焦点归还（通过）**
   - 菜单 → 删除区块：Esc → `block-more-2`；取消 → `block-more-2`；确认删除中间块（idx 5）→ 就近 `block-more-4`。
   - 菜单 → 下方插入：区块库 Esc 与关闭按钮 → `block-more-2`（= 插入点 idx+1 的「更多」按钮，就近）。
   - 列表：菜单 → 下线（Esc / 取消）→ `page-more-btn-3`；菜单 → 删除（Esc / 取消）→ `page-more-btn-2`。
   - 非菜单弹层未回归（4 个）：新建微页面 → `create-page-btn`；列表版本历史 → `page-versions-btn`；区块库 → `add-block-btn`；发布确认 → `publish-btn`。
   - `dialogFocus.ts` 本轮被改，额外复核 Tab 困守：区块库 **11/11**、素材选择器（多选）**32/32**、发布确认 **33/33**，正反向全覆盖、无焦点逃逸、Esc 关闭并归还焦点。
3. **D3 长列表末项菜单可见性（通过）**
   - 编辑器 20 区块滚到底（`scrollTop 924` / `scrollHeight 1574` / `clientHeight 640`）点击末项「更多」：菜单 `732–900` 完整落在列表可视区 `260–900` 内，5 项（上移 / 下移 / 下方插入 / 复制 / 删除）均 `withinList` + `withinWindow` + 已绘制（`elementFromPoint` 命中自身），**无需二次滚动**；键盘 Enter 展开同样 5/5 可见。
   - 列表末行菜单：菜单 `828–900`（视口 900），两项均在视口内且已绘制。
4. **D4 预览未发布 / 已下线文案（通过）**
   - 未发布页线上态显示「该微页面尚未发布」；已下线页显示「该微页面已下线」+「该微页面已下线，小程序暂不可访问。重新发布后，这里会显示小程序线上效果。」
   - 裸「页面」扫描（口径为排除「微页面」）：预览未发布（草稿态 / 线上态）、已下线、已发布、首页线上态与编辑器页均 **0** 处；技术详情仍保留 `PAGE_NOT_PUBLISHED` 且 `<details>` 默认折叠（`open=false`）。
   - 说明：列表页按钮「发布页面」为负责人拍定文案，不计入裸「页面」；上一轮 §33.6 的 D4 计数口径已按此修正后复核。
5. **e2e 脚本回归（通过）**：05 上一轮改动的 5 处步骤在 `56e5313` 上逐步回放全部通过（首页更多菜单禁用态 + Esc 收起、更多 → 下移、更多 → 删除、列表更多 → 下线二次确认、预览新标签页徽标「未发布」+ 草稿 / 线上画布断言）。全量 `e2e/verify.mjs` 仍未执行（需真实后端 + 小程序预览服务）。
6. **门禁（05 自跑）**：`npm run typecheck` EXIT=0；`npm run lint` EXIT=0；根 `npm test` **40 文件 / 303 passed**（与 04 自报一致）；`npm run test --workspace=admin-web` **23 文件 / 170 passed**（较上轮 166 增 4 条，来自 `decorationP2.test.ts`）；`npm run test:unit --workspace=miniprogram` **15 文件 / 116 passed**；`npm run build --workspace=admin-web` EXIT=0。
7. **本轮缺陷分级**：**P0 无、P1 无、新增 P2 无**；D1–D4 关闭。观察项（P3，不阻塞）：
   - 菜单 → 下方插入取消后焦点落在插入点（idx+1）的「更多」按钮而非触发块本身（设计为就近，符合「归还到触发元素或『更多』按钮」的口径）。
   - 复制在 20 区块上限时提示上限，但焦点仍跳到 idx+1 的「更多」按钮（未新增区块）。
   - D5（下线确认弹层固定显示「内置首页不可下线。」）本轮未修，属既有项。
8. **未测项（如实）**：仍未在真实后端（Rust + PG + Redis）验证；未复跑 `e2e/verify.mjs` 全量；小程序端未做开发者工具 / 真机验证；未做多浏览器、性能与并发测试；未验证合并 `local/develop` 后回归（未合并）；视口仅 1440×900。

### 33.11 本轮结论与交付

- **结论：D1–D4 修复复验通过并关闭，门禁与 04 自报一致（303 条），无 P0/P1 → 判定「可合并」**；合并与推送仍须 01 / 负责人另行授权，05 不执行合并。
- 仅向本工作树 `QUALITY.md` 追加 §33.10–§33.11（**未新开顶层章节号**）；提交到 `fix/4-ux-p2`，**未推送、未合并、未改 `local/develop`**（仍 `7e16588`）。
- 05 未修改任何业务代码、单元测试或迁移；`e2e/decoration06-verify.mjs` 保持上一轮提交 `06594ab` 未再改动；隔离产物（stub、探针、JSON、日志）均在工作树外证据目录 `c:\Users\leooo\.trae-cn\team\projects\temp_20270101_04\evidence-4-ux\`，stub 与 dev server 进程已停止，是否清理由 01 决定。

### 33.12 PC 后台体验整改第一批（P0 + 全局弹层键盘）独立验收（2027-01-01；被验 HEAD `0b3e7f9221ac0b561abfac821883af129038893a`，分支 `fix/ux-p0-clean`，基线 `origin/main` = `35e1207091eb1998daf09de3f8890f93081043da`）

1. **结论（先写）**：**有条件通过**。P0 0 项、P1 0 项；P2 3 项（2 项文案残留导致第 5 项验收标准未完全达标，1 项为既有 URL 级内部验收页暴露）；未测项 5 项。G-01 权限隔离、G-02 抽样键盘行为、提交中 Esc、U-01（筛选 / 搜索 / 重置）均实测通过；门禁除既有 `platform.test.ts` 失败外全绿。建议：修复 P2-01 / P2-02 后定向复验即可关闭文案项；未测项须在可驱动数据的隔离环境补测后再判定「可合并」。
2. **对象与环境核对（通过）**：主机 HopeRight / leooo；工作树 `C:\My_Project_Leo\TraeStage3\wt\ux-p0`；分支 `fix/ux-p0-clean`；HEAD `0b3e7f9`（与授权一致）；基线 `origin/main` = `35e1207`（与授权一致）；验收前工作区干净。变更 87 文件（+892 / −572），仅 `admin-web/src` + `PROGRESS.md` + `TECH.md`；按路径与内容双向核对**无 Rust（`.rs` / `Cargo.*`）、无 `migrations`、无 `package.json` / lock、无接口契约变更**。走查依据 `wt\audit-20270101\report.html`（44 条：P0 4 / P1 25 / P2 15）。
3. **门禁（05 自跑，不采信 04 日志）**
   - `npm run typecheck` EXIT=0（admin-web + miniprogram）；`npm run lint` EXIT=0；`npm run build --workspace=admin-web` EXIT=0。
   - 根 `npm test`：40 文件 / 303 用例，**302 passed、1 failed**（唯一失败 `admin-web/src/utils/__tests__/platform.test.ts`）。
   - **`platform.test.ts` 失败定性：既有失败，非本批引入（已独立确认）**
     - 失败点：`platform.test.ts:166`，`validateFieldInput('wechat_pay_platform_public_key', CERT_WARN_7D_5D).info?.expiryStatus` 期望 `warn_7d`、实得 `undefined`。
     - 独立复现：基线只读副本（`git archive origin/main` 35e1207 → `wt\qa05-baseline-35e1207`，仅链接 node_modules，不改动仓库）运行同一文件 → **1 failed / 14 passed，断言与行号完全一致**。
     - 根因证据（`cert-dates.cjs` 解析夹具 X509）：`CERT_WARN_7D_5D` notAfter = `2027-01-01 09:25:41 GMT`，当前 UTC `2027-01-01T16:02Z` 已过期 0.28 天 → 本地校验返回 `PLATFORM_CERT_EXPIRED` 且不带 `info`；`CERT_VALID_60D`（剩 54.7 天）、`CERT_WARN_30D_18D`（剩 12.7 天）仍通过。04 的「证书时间夹具在系统日期 2027-01-01 已过期」说法**属实**。
     - 依赖闭包核对：`platform.test.ts`、`platformFixtures.ts`、`platform.ts`、`time.ts`、`format.ts`、`api/platform.ts`、`api/types.ts` 与基线**逐文件无差异**，本批未触及该测试任何依赖。
     - 附带风险（不属本批）：`CERT_WARN_30D_18D` 于 2027-01-14 后、`CERT_VALID_60D` 于 2027-02-25 后将陆续失效，失败面会继续扩大；建议 01 派 04 把夹具改为相对当前时间生成。
4. **逐项复验结果**
   - **4.1 G-01 / A-02 / I-01 内部验收页与探测按钮（实测通过）**：普通账号侧边栏无「异常与边界态 / 边界说明 / 异常与冲突处理 / 数据范围 / 批次与对账」（泄漏 0）、无「内部验收」开关；5 个路径直接访问**全部跳转 403**；页面内探测按钮 0 个。超管默认无「内部验收」分组、开关显示「默认隐藏」、侧边栏无内部页签；开启后分组出现 **5 个入口**（库存·异常与边界态 / 营销·边界说明 / 分销·异常与冲突处理 / 数据·数据范围 / 数据·批次与对账）；开关开启时数据范围页出现「验证行级范围拒绝（400）」（1 个）、素材中心出现「单选选择器 / 多选选择器」（2 个）；关闭后探测按钮 **0** 且分组消失；开启状态（分组 5 入口）登出后重新登录，分组不出现、开关回到「默认隐藏」；刷新页面即回到默认隐藏（状态不持久化）。「再次提交（幂等验证）」**仅静态核验**（`StockInEditView.vue:276` / `StockOutEditView.vue:321` / `StocktakeEntryView.vue:310` 均为 `v-if="internalToolsOn && …"`），未做浏览器实测。
   - **4.2 G-02 弹层键盘（抽样 17 个弹层 / 抽屉实测通过，覆盖 7/9 模块；订单、售后未实测）**：统一协议 = 打开后焦点进入弹层、`role="dialog"`、`aria-modal="true"`、有可访问名称、Tab 与 Shift+Tab 各循环（可聚焦数 + 3）次**零逃逸**、Esc 关闭、焦点归还触发元素。实测通过清单（可聚焦数）：设置 5 个（修改密码 6 / 新建子账号 10 / 平台参数编辑组 5 / 操作日志详情抽屉 2 / 新建角色 6）、商品 1 个（分类新建 7）、用户 1 个（禁用账号 5）、库存 1 个（新建盘点 7）、营销 4 个（会员等级 7 / 优惠券 13 / 弹窗广告 12 / 选择券模板 3）、分销 1 个（按分类批量设置 7）、数据 1 个（新建导出 6）、装修 3 个（新建微页面 6 / 版本历史 3 / 底部导航发布 2）。
   - **4.3 提交中按 Esc 不关闭（实测通过）**：修改密码弹层提交请求挂起时按钮显示「提交中…」，按 Esc 后弹层仍为 1 个；请求返回后弹层正常关闭（0 个）。
   - **4.4 装修模块回归（未完成）**：仅 3 个弹层实测通过；20+ 弹层、素材选择器、区块库、发布确认、Tab 30+ 项全覆盖**未实测**（编辑器在本地 mock 数据下未能渲染）。静态核验：装修 5 个弹层组件 + 8 处页内弹层全部挂 `v-focus-trap` 且带提交态守卫；`dialogFocus.ts` 本批仅**新增**弹层栈（`activeTrapStack`，嵌套时仅最上层响应 Esc / Tab）与 `role="dialog"` 兜底，未删除或放宽既有逻辑；`decorationUx.test.ts` 7 条在根 `npm test` 中通过。
   - **4.5 U-01（筛选 / 搜索 / 重置实测通过；翻页未实测）**：勾选后「已选 N 位用户」出现、批量打标可用；改筛选（关键词 + 查询）后计数消失、批量打标 `disabled=true`；重置后同样清空并禁用。翻页未实测（本地 mock 仅 1 页，分页按钮禁用）；静态核验 `goPage()` 调用 `clearSelection()`（清空选择 + 关闭批量弹层）。
   - **4.6 文案（8 个抽查面中 6 个达标，2 个有残留）**：商品新建 / 编辑、标签、佣金、操作日志、角色权限、平台参数**正文已无权限码 / 错误码 / 模块序号 / 幂等键 / 表名**（权限码、原始动作码、对象 ID、错误码、幂等键、组标识、字段键、来源码均移入仅超管可见的「技术详情」折叠）；积分单位由「分」改为「积分」、余额副标题去掉错误单位；库存阈值文案改为「低库存标准：可用库存 ≤ 10」；日志动作新增 41 条中文映射并对未知动作码按业务前缀兜底，原始动作码仅超管可见；ISO 时间统一走 `formatFullTime`。**残留见 5.1 / 5.2**。
5. **缺陷分级、复现与证据**
   - **P2-01 会员等级页正文残留内部字段名**：营销 → 会员等级，「会员数合计」卡片副标题仍显示「来自服务端各等级 member_count」（`admin-web/src/views/MarketingLevelsView.vue:106`）。走查 G-03 原文即以此为例，本批未改。复现：进入会员等级页查看该卡片副标题。
   - **P2-02 库存单据正文仍显示服务端错误码**：入库 / 出库 / 盘点单详情页红色错误条在文案前拼接原始错误码（`StockInEditView.vue:298`、`StockOutEditView.vue:347`、`StocktakeEntryView.vue:337`），新建盘点弹层仍显示「服务端错误码：{{ errorCode }}」（`components/NewStocktakeDialog.vue:134`），与本批「平台参数错误码仅超管可见」的做法不一致。复现：在入库 / 出库 / 盘点单触发一次失败操作（如库存不足提交）查看错误条。
   - **P2-03（既有，非本批引入）装修内部验收页仅凭 URL 参数即可打开且含真实探测按钮**：`/admin/decoration/states?qa=1` 对任何具备 `decoration:read` 的普通账号可访问（`utils/decoration.ts:1065` 仅判断 `query.qa === '1'` 或 `VITE_SHOW_DECORATION_STATES`），页面含 5 个「真实接口非破坏探测」按钮（`views/DecorationStatesView.vue:81-88`）。不在本批 5 个内部页范围内、也不在菜单中，但与 G-01 同类；请 01 定级。
   - **观察项（P3，不阻塞）**：① 超管在开关关闭时仍可直接访问 5 个内部页路径（页面可打开、探测按钮隐藏），比走查建议的「仅研发可见调试入口 + 二次确认」偏宽；② `PublishPageDialog` 内 `<details>` 技术详情的 `<summary>` 不在焦点陷阱可聚焦选择器内，键盘无法展开；③ `OrderModalShell` 仍保留 window 级 Esc 监听（与指令重复），当前因指令在 document 捕获阶段 `stopPropagation` 未造成双关；④ `RulePopover`（`role="dialog"`，非模态）无 aria-modal 与焦点陷阱，属既有设计；⑤ 用户标签合并成功提示仍展示内部标签 ID（`UserTagListView.vue:141` 的 `#${source_tag_id}` / `#${target_tag_id}`）。
   - **静态全覆盖核验**：`admin-web/src` 内 47 个文件、69 处弹层 / 抽屉容器（66 处 `modal-mask` + 3 处抽屉）**全部**挂 `v-focus-trap`，与容器数一一对应无遗漏；含提交态的弹层均带 `if (!saving / submitting / loading / …)` 守卫，无守卫的均为只读 / 预览 / 结果 / 选择器类（无提交态）。
6. **未测项（如实）**：订单、售后模块弹层的浏览器实测（本地 mock 数据形状不匹配、视图未渲染；仅静态核验）；嵌套弹层「仅最上层响应 Esc」（仅静态核验 `activeTrapStack`）；装修 20+ 弹层 / 素材选择器 / 区块库 / 发布确认 / Tab 30+ 项全覆盖；U-01 翻页清空；「再次提交（幂等验证）」按钮的浏览器实测；真实后端（Rust + PG + Redis）与 `e2e/verify.mjs` 全量；合并 `local/develop` 后回归（未合并）；视口仅 1440×900，未做多浏览器与性能测试。
7. **证据路径（全部在工作树外）**：`C:\My_Project_Leo\TraeStage3\wt\evidence-qa-ux-p0\` 下 `gate-1-typecheck.log`、`gate-2-lint.log`、`gate-3-test.log`、`gate-4-build.log`、`gate-summary.txt`、`verify.cjs` / `verify-result.txt`、`verify2.cjs` / `verify2-result.txt`、`verify3.cjs` / `verify3-result.txt`、`cert-dates.cjs`；基线只读副本 `C:\My_Project_Leo\TraeStage3\wt\qa05-baseline-35e1207`。浏览器验证全程本地 mock（`context.route` 拦截全部 `/admin/**` 请求），**未连接任何真实后端、未产生任何真实写请求**（脚本统计：GET 182 次、非 GET 2 次均为本地拦截应答，覆盖 35 个接口）。

### 33.13 本轮结论与交付

- **结论：有条件通过（无 P0 / 无 P1）**。可合并前置条件建议：① 修复 P2-01、P2-02 两处文案残留并定向复验（对应第 5 项验收标准）；② P2-03 由 01 定级；③ 未测项（订单 / 售后弹层、嵌套弹层、装修 20+ 与 30+ 可聚焦项、U-01 翻页、再次提交按钮）在可驱动数据的隔离环境补测。**在未测项补齐前，05 不对「G-02 全量、装修回归、U-01 翻页」给出已验收结论。**
- 05 仅向本工作树 `QUALITY.md` 追加 §33.12–§33.13；**未修改任何业务代码、测试或迁移**；提交到 `fix/ux-p0-clean`，**未推送、未合并、未改动 `local/develop`**。
- 与 04 自报的差异说明：04 报「`platform.test.ts` 1 条失败」经 05 独立确认为**既有失败**（基线只读副本可复现、依赖文件与基线无差异），不计入本批缺陷。

### 33.14 PC 后台体验整改第一批·修复复验与补测（2027-01-02；被验 HEAD `97a5bfa357af31e20209c55f996da63cecd3ea26`，分支 `fix/ux-p0-clean`，基于 05 上轮提交 `0198412`，基线 `origin/main` = `35e1207091eb1998daf09de3f8890f93081043da`）

1. **结论（先写）**：**可以合并**。P0 0 项、P1 0 项；本轮新增 P2 1 项（§33.12 P2-02 的残留）、P3 2 项。4 项定向复验 3 项通过、1 项部分通过；上轮未测项中的订单 / 售后模块弹层、嵌套弹层、U-01 翻页**已补测通过**；装修模块回归完成 11 类弹层（实例级 30+ 次）且 Tab 零逃逸。门禁四项全绿。
2. **对象与环境核对（通过）**：主机 HopeRight / leooo；工作树 `C:\My_Project_Leo\TraeStage3\wt\ux-p0`；分支 `fix/ux-p0-clean`；HEAD `97a5bfa`（与 04 报一致）；工作区干净。相对 `0198412` 变更 9 文件（+88 / −12）：`App.vue`、`DecorationStatesView.vue`、`MarketingLevelsView.vue`、`StockInEditView.vue`、`StockOutEditView.vue`、`StocktakeEntryView.vue`、`platformFixtures.ts`、`PROGRESS.md`、`TECH.md`；**无 Rust / 迁移 / 依赖 / 接口契约变更**，未动 `QUALITY.md`。
3. **门禁（05 自跑）**：`npm run typecheck` EXIT=0；`npm run lint` EXIT=0；根 `npm test` **40 文件 / 303 用例全部通过（0 failed）**；`npm run build --workspace=admin-web` EXIT=0。
   - **夹具改动与断言未降级**：`platform.test.ts` 与基线**逐字节一致**（`git diff origin/main...HEAD` 为空；106 处 `expect(`、用例数不变），仅 `platformFixtures.ts` 改为按 `Date.now()` 动态重写证书 notBefore / notAfter（`certWithValidity` + `FIXTURE_NOW_MS`），用例总数仍为 303（上轮 302 passed + 1 failed）。**断言条数与覆盖未减少**。
4. **定向复验（4 项）**
   - **P2-01 会员等级：通过**。正文无 `member_count`、无「万分比」；超管可见「技术详情」折叠且其 `textContent` 含 `member_count`；普通账号无该折叠（`MarketingLevelsView.vue:106-116`，等级配置副标题改为「折扣率如 90 表示 9 折」）。
   - **P2-02 库存单据：部分通过**。入库 / 出库 / 盘点三处错误横幅正文已无服务端错误码，码移入 `v-if="session.isSuperAdmin"` 的技术详情；盘点明细 `SNAPSHOT_STALE` 原文已删（全仓仅剩代码分支与内部验收页）。**但 §33.12 P2-02 列出的第 4 处未修**：`components/NewStocktakeDialog.vue:134` 仍对所有账号显示「服务端错误码：{{ errorCode }}」。
   - **P2-03 装修内部验收页：通过**。普通账号直访 `/admin/decoration/states?qa=1` → 403；超管未开「内部验收」开关 → 403 且不渲染；开启且带 `qa=1` → 正常渲染，5 个探测按钮全部可见可点、点击后返回探测结果；再次关闭 → 探测按钮 0 且页面降级为 403 视图。**回归确认**：门控由「仅超管」收紧为「超管且开关开启」，开关开启时 5 个内部页仍可访问（数据范围 / 库存状态页探测按钮可见），关闭时 5 页全部 403 并提示，普通账号 5 页全部 403。
   - **测试夹具：通过**（见第 3 条）。
5. **补测结果（上轮未测项）**
   - **订单模块：5 个弹层全部 PASS**——订单列表行操作弹层（5 可聚焦）、订单详情「内部备注」（4）/「发货」（5）/「取消订单」（8）/「编辑」（4）；均为 Tab 与 Shift+Tab 零逃逸、可聚焦项全覆盖、Esc 关闭、焦点归还触发按钮。
   - **售后模块：2 个弹层全部 PASS**——售后详情「拒绝申请」（4）/「同意退货退款」（3）。售后列表行内只有「详情」跳转，**列表级不存在弹层按钮**（上一轮「售后行操作弹层」未出现弹层的原因即此，非缺陷）。
   - **嵌套弹层：PASS**——分类弹层 → 素材选择器：初始 1 层 → 打开上层 2 层 → 上层按 Esc 后回到 1 层（只关上层）→ 下层焦点仍困守在弹层内、下层 Tab 12 次 0 逃逸 → 下层按 Esc 后 0 层 → 焦点归还触发按钮。
   - **U-01 翻页：PASS**——stub 造 45 个用户 / 3 页；勾选后「已选 N 位用户」出现且批量打标可用；点击「下一页」后计数消失、批量打标 `disabled=true`。
   - **装修模块回归：完成 11 类弹层（实例级累计 30+ 次）**——新建微页面、版本历史、发布确认（页面列表）、发布导航、换图标、更换 Logo、发布新版本、插入图片（素材选择器）、区块库（添加区块）、编辑器版本历史、编辑器发布确认。全部满足 `role="dialog"` / `aria-modal="true"` / 有可访问名称 / 打开焦点进入 / Tab 与 Shift+Tab **零逃逸** / Esc 关闭。
     - **30+ 可聚焦项**：更换 Logo 30/30、插入图片 30/30、换图标选择器命中 33 项，按 `dialogFocus.isElementFocusable` 口径实际可聚焦 22 项（10 个 `aria-disabled="true"` 图标项 + 1 个 `aria-hidden`），**Tab 覆盖 22/22、零逃逸**（口径差异，非缺陷）。
     - **Esc 归还**：真实点击复测 10 类中 9 类归还触发按钮；**「发布页面」（页面列表）3/3 未归还**（见 6.2）。
6. **缺陷与观察**
   - **P2-04（本轮新增，§33.12 P2-02 残留）**：`admin-web/src/components/NewStocktakeDialog.vue:134` 新建盘点弹层仍对所有账号显示「服务端错误码：{{ errorCode }}」。复现：新建盘点单 → 选择分类或 SKU → 提交失败（如同一 SKU 已有草稿单）→ 弹层内显示 `STOCKTAKE_DRAFT_EXISTS` 等原始码。
   - **P3-01**：「装修-页面」列表的「发布页面」弹层按 Esc 关闭后焦点未回到触发按钮（3/3 复现）；关闭后触发器仍在 DOM、未禁用、可见，焦点回退到 `main` 内首个可聚焦元素（页签「全部 14」），**未丢失到 body**。建议 04 排查该弹层关闭瞬间触发器的可聚焦性或 `returnFocus` 绑定。
   - **P3-02**：超管**新开页面直访**内部页时，403 提示误用普通账号文案「该页面为内部验收工具，仅超级管理员可见」（会话恢复完成前触发重定向，`isSuperAdmin` 判定为 false）；已登录状态切换开关时提示正确（「内部验收工具默认隐藏，请在侧边栏开启「内部验收」后进入」）。
   - **观察**：内部页门控收紧后，超管关闭开关时直访 5 个内部页均 403，已回应 §33.12 观察项①。
7. **未测项**：真实后端（Rust + PG + Redis）与 `e2e/verify.mjs` 全量；合并 `local/develop` 后回归（未合并）；装修编辑器区块配置内的商品 / 分类 / 优惠券选择器（需先插入区块并展开配置面板，本轮未驱动）；装修主题页与授权记录页（无弹层）；「提交中按 Esc 不关闭」本轮未重跑（`dialogFocus.ts` 与修改密码弹层未改动，沿用 §33.12 实测证据）；多浏览器、性能与 1440×900 以外视口。
8. **证据路径（全部在工作树外）**：`C:\My_Project_Leo\TraeStage3\wt\evidence-qa-ux-p0\` 下 `gate2-1-typecheck.log`、`gate2-2-lint.log`、`gate2-3-test.log`、`gate2-4-build.log`、`gate2-summary.txt`、`verify4.cjs` ~ `verify8.cjs` 及其 `*-result.txt` / `*-stdout.log`。浏览器验证使用隔离 stub（`temp_20270101_04\evidence-4-ux\stub-server.mjs`，**只读复用、未修改**，内存数据）+ 本地 `vite dev` 代理，**未连接任何真实后端、未产生真实写请求**；dev server 与 stub 进程已停止。

### 33.15 本轮结论与交付

- **可否合并：可以合并**（无 P0 / 无 P1，门禁四项全绿，4 项定向复验 3 项通过 + 1 项部分通过，上轮未测项中订单 / 售后 / 嵌套弹层 / U-01 翻页已补测通过）。
- **合并后建议（不阻断）**：① 修复 P2-04（新建盘点弹层错误码，1 行改动）；② P3-01 焦点归还与 P3-02 403 提示文案择机修复；③ 装修编辑器区块配置选择器、真实后端与 `local/develop` 合并后回归可在后续批次补测。
- 05 仅向本工作树 `QUALITY.md` 追加 §33.14–§33.15；**未修改任何业务代码、测试或迁移**；提交到 `fix/ux-p0-clean`，**未推送、未合并、未改动 `local/develop`**。

## 34 PC 后台 G-03 残留清理批次独立复验（2027-01-02）

（被验 HEAD `767f389fa085aa2af2415a6ed1f90914b7e1e93e`；分支 `fix/ux-p1-batch2`；工作树 `C:\My_Project_Leo\TraeStage3\wt\ux-p1`；上一轮被验 HEAD `e199c1d8fc4f0dcf50b93e433d2426f8417317da`；基线 `origin/main` = `686012d7f639bd30e185093f5bc47d6031e5713b`）

1. **结论（先写）**：**可以合并**（本批 G-03 清理范围内 P0 0 项、P1 0 项；上轮 7 处残留全部修复并实测通过；门禁四项全绿；303 条单测未删未放宽）。**合并前需 01 决定 1 件事**：本轮按授权更新的 4 处 e2e 断言尚未提交（按「只提交 QUALITY.md」执行），另有 7 处陈旧 e2e 断言（6 处由本批引入、1 处既有）会使 e2e 失败，需授权更新或由 04 更新后再合并（见第 7、8 项）。
2. **对象与环境核对（通过）**：HEAD `767f389`（与 04 报一致）、分支 `fix/ux-p1-batch2`、复验前工作区干净；相对 `e199c1d` 变更 **58 文件（+250 / −174）**，全部位于 `admin-web/src`，**无 Rust / 迁移 / 依赖 / 接口契约变更**；提交信息 `fix(admin-web): 清理 G-03 残留技术文案并统一清洗商户可见错误信息`。
3. **门禁（05 自跑）**：`npm run typecheck` EXIT=0；`npm run lint` EXIT=0（覆盖 `e2e`，含本轮 4 处断言改动后复跑）；根 `npm test` **40 文件 / 303 用例全部通过**；`npm run build --workspace=admin-web` EXIT=0。
   - **单测未删未放宽**：按文件逐一比对基线与 HEAD 的 `it(` / `test(` 计数，**base=303 / head=303，41 个测试文件无一差异**；7 个被改测试文件的断言改动全部为「改为断言商户文案 + 新增 `not.toMatch(/状态码|错误码|权限码|HTTP/)` 反向断言」，无删除断言、无放宽。
4. **上轮 7 处残留复测（真实 Chrome 1440×900、非超管「运营」账号、全部 `/admin/**` 与 `/api/**` 自建 stub；7/7 通过）**
   - 素材上传 503 失败态：chip 由「503 STORAGE_UNAVAILABLE」改为「存储服务暂时不可用，请稍后重试」；429 排队态仍为「已有 3 个上传任务进行中，正在排队等待空位」。
   - 素材中心新建分组 409：由「409 GROUP_NAME_DUPLICATE：分组名称已存在」改为「该分组名称已存在，请换一个。」；403 状态块去掉「403」大字。
   - 经营分析反向区间：由「RANGE_INVALID · 结束日期不能早于开始日期（RANGE_INVALID）；未发起查询请求。」改为「结束日期不能早于开始日期」。
   - 经营分析超 366 天：由「…服务端将返回 400 RANGE_TOO_LONG」改为「当前跨度 731 天，超过 366 天上限，请缩小查询范围」。
   - 导出弹层本地区间：由「RANGE_INVALID：请选择完整的开始与结束日期（YYYY-MM-DD），未发起导出请求。」改为「请选择完整的开始与结束日期（YYYY-MM-DD）」。
   - 商品单个定时 409：由「当前已上架，不能设置定时上架（SCHEDULE_ACTION_NOT_ALLOWED）」改为「当前已上架，不能设置定时上架」；批量定时结果弹层同样无错误码。
   - 装修两处「技术详情」：**非超管账号下 `publish-tech-details` 与 `coupon-tech-details` 元素数均为 0**（不可见）；超管账号下两处均存在且可展开，正文保留幂等键 / 内部编号 / 状态码 / 错误码（符合「技术详情仅超管可见」）。
5. **04 新增同类清理抽查（到位且未过度清洗）**
   - 素材预览：标签改为「存储路径」「格式 / 类型」「原图链接」「复制图片链接」，**值仍完整显示**（`assets/2027/01/abc123.png`、`image/png`、原图链接），未过度清洗。
   - 平台配置：非超管实测**无字段键**（`miniprogram.app_id`）、**无 `confirm=true`**、只读横幅存在；字段键与错误码移入 `v-if="isSuper"` / `session.isSuperAdmin` 的技术详情（`PlatformSettingsView.vue:307/356/393`、`PlatformGroupEditModal.vue`、`PlatformDeleteModal.vue`），符合 01 裁定「运维术语与字段键保留（仅超管可见）」。
   - 导出中心：「签名链接」→「下载链接」、「已通过 10 分钟签名 URL 下载 CSV」→「导出文件已开始下载」；下载 403 实测横幅「无权限或链接失效 / 无权下载该导出文件」，无错误码；任务号 `EXP202701010001` 保留。
   - 装修幂等命中：文案「内容无变化，线上仍为 v3」，**版本号保留**、无「幂等」字样。
   - 分销 payout_ref：提示改为「请填写打款单号（线下转账凭证号）」，弹层无 `payout_ref` 字面；提现单号 `W202701010001` 保留。
   - 业务单号 / 版本号 / 口径版本 / SKU 保留：订单列表 `O202701010001`、售后 `AS202701010001` + `R202701010001`、分析「口径 v1」、分销规则 `SPU-0001` 与「SKU」筛选、导出任务号、装修版本号 `v3` **均正常显示**。
   - 约 25 个视图 `err.message` 接入清洗：58 文件 diff 逐条核验，均为 `sanitizeMerchantMessage(...)` 包裹或文案去码，**未见删除业务字段**。
   - 观察（不阻塞）：素材预览对非超管仍显示 `object_key` 与 `mime` 值（不属 G-03 三条硬规则禁止项）；平台配置 `confirm=true` 已从商户文案移除（超管可在技术详情看到原始码）。
6. **上轮未测项补齐**
   - G-04 通过：1440 下实测 11 张表（商品 / 优惠券 / 订单 / 售后 / 兑换 / 发放 / 提现 / 盘点 / 流水 / 入库 / 规则）`scrollWidth = clientWidth = 1142`，容器 `overflow-x: auto`，商品 63 / 优惠券 12 / 订单 4 处 sticky 吸附单元格，**无横向溢出**。
   - G-05 通过（1 处 P2 残留）：全站最小字号 **12px**（无 11px / 9.5px）；角色与权限页 `.tag` 12px 文字对比度 **4.46:1**（略低于 4.5）。
   - G-06 部分通过：经营总览有页内锚点导航 + 2 处 `section-fold`；平台参数底部 `section-fold`；商品列表有「紧凑模式」开关（`product-compact-toggle`）；**角色与权限页未见权限树限高 / 分组折叠 / 锚点**（仅关键词搜索与已选计数）。
   - G-07 通过：全站 `input[type=datetime-local]` 与 `input[type=time]` 均为 0；`DateTime24Input`（`.dt24-input`）出现在 4 处替换点（商品定时弹层、批量定时弹层、弹窗广告新建弹层开始 / 结束、优惠券固定日期）；快捷区间 4 个（15 分钟后 / 1 小时后 / 今天 20:00 / 明早 10:00）；时区文案「北京时间，24 小时制」。
   - G-08 通过：售后 / 兑换 / 发放 / 提现 / 盘点 / 流水 / 入库 / 规则 / 子账号空态均含原因与下一步。
   - P-02 通过（价格「规格价」、`2 个 SKU`、库存「100 件」、限购「不限」）；O-01 通过（说明条精简为「手机号脱敏展示」）；O-02 通过（售后说明条改业务语、空态含原因与下一步）；O-03 部分（快捷日期已提供，**默认时间范围仍未设**）；I-03 通过（三页无「幂等键」）；M-05 通过（无英文 `system`、无内部 ID 混用，发放空态含指引）；D-02 通过（危险操作归入 `danger-group` 并与「刷新」分离，解绑按钮带 `title`）；D-03 部分（二级切换已用 `role="tablist"` + `d-tab`；「冲抵」统计卡仍为可点击 button 且无提示）；A-03 通过（导出中心无 HTTP 错误码）；S-04 **未测**（需超管打开「新建子账号」弹层）；G-10 **未修复**（顶栏面包屑与页签仍重复）；G-13 **未测**（登录页需无会话上下文）。
   - 分销 / 标签 / 自助重置：分销规则页与提现页实测无技术码泄漏；自助重置页渲染正常且无泄漏关键词；**标签页未实证**（验收账号无 `user:read`，落入 403 页，按 01 裁定 403 页维持现状）。
7. **缺陷、复现与证据**
   - **P2-05** 角色与权限页 `.tag` 12px 文字对比度 4.46:1（复现：设置 → 角色与权限，查看权限计数标签）。
   - **P2-06** 角色与权限页权限树无限高 / 分组折叠 / 锚点（`SettingsRoleView.vue` 仅 `perm-tree-search` 与已选计数）；对应 G-06 与 S-01 决策项未完成。
   - **P2-07** 订单列表仍无默认时间范围（O-03 / G-12）。
   - **P2-08** 佣金与结算「冲抵」统计卡可点击但无 `title` 提示（D-03）。
   - **P2-09** 顶栏面包屑与页签重复（G-10）。
   - **P2-10 e2e 陈旧断言 7 处（会使 e2e 失败；已按 01 授权全部修复，见 §34.1）**：`order03-verify.mjs:296`（断言 `409` + `ALREADY_SHIPPED`）、`:310`（断言 `409`）、`:667`（断言 `409`）、`:708`（断言 `order:aftersale`）、`product-batch-verify.mjs:413`（断言 `403 FORBIDDEN` + `product:write` + 后端原文）、`decoration06-verify.mjs:649`（断言 `ASSET_IN_USE` + `409`）为本批清洗后失配；`decoration06-verify.mjs:557`（断言 `shop:manage`）为既有失配（店铺页横幅已改为「当前账号只有查看权限，无法修改店铺信息。」）。建议改为断言商户文案 + 反向断言不含技术码。
   - **证据路径（全部在工作树外）**：`C:\My_Project_Leo\TraeStage3\wt\evidence-qa-ux-p1\` 下 `gate3-typecheck.log`、`gate3-lint.log`、`gate3-test.log`、`gate3-build.log`、`probe-g03b.cjs` / `probe-g03b.json`、`probe-g03c.cjs` / `probe-g03c.json`、`probe-g03d.cjs` / `probe-g03d.json`、`probe-ux.cjs` / `probe-ux.json` 及 `g03b-*.png`、`g03c-*.png` 截图。浏览器验证全程本地 stub（`context.route` 拦截全部 `/admin/**` 与 `/api/**`），**未连接任何真实后端、未产生真实写请求**。
8. **e2e 断言更新与回放**
   - 按授权更新 4 处（均**保留原断言意图并新增反向断言**，未删断言、未放宽）：`marketing10-verify.mjs:199`（断言「该阈值已被占用」且不含 `LEVEL_THRESHOLD_DUPLICATE` / `409`）、`product-batch-verify.mjs:346`（断言原因文案且不含 `SCHEDULE_ACTION_NOT_ALLOWED`）、`analytics07-verify.mjs:708`（保留 `overviewReqCount === 0`，改为断言「结束日期不能早于开始日期」且不含 `RANGE_INVALID`）、`order03-verify.mjs:694`（断言「退款/取消订单」+「联系管理员」且不含 `order:refund` / `403`）。403 页 `forbidden-perm` 断言（`order03:728`、`analytics07:561/577`）按 01 裁定**维持现状未改**。
   - **未回放**：`e2e/*.mjs` 需真实 shop-api + PostgreSQL + 种子数据（脚本头部声明），本轮为纯前端批次、未启动后端，无法在隔离环境回放；仅 `npm run lint`（覆盖 `e2e`）通过以确认语法与风格。
   - 4 处 e2e 改动**未提交**（按「只提交 QUALITY.md」执行），工作区当前为 4 个 e2e 文件已修改。
9. **未测项与理由**：真实后端与 `e2e/verify.mjs` 全量（无后端环境）；S-04 新建子账号弹层（需超管 + 角色列表数据）；G-13 登录页与修改密码弹层小字对比度（需无会话上下文）；标签页可见文本（验收账号无 `user:read`）；分销员详情 / 佣金与结算主内容（stub 数据不足，仅渲染页签，D-02 公式文案与 D-03 样式为静态核验）；平台参数 / 角色与权限 / 经营总览的**实际页面高度**（stub 数据为空，仅核验折叠 / 锚点 / 开关存在性）；多浏览器、性能与 1440×900 以外视口；合并 `local/develop` 后回归（未合并）。
10. **提交范围建议（供 06 执行）**：分支 `fix/ux-p1-batch2`；提交范围 = `767f389fa085aa2af2415a6ed1f90914b7e1e93e` + 本轮 `QUALITY.md` 追加提交；目标 `main`。**不含**本轮 4 处 e2e 断言更新（未提交）与 P2-10 的 7 处陈旧断言修复；01 若要求合并后 e2e 可跑通，需先授权提交 e2e 改动并同步修复 P2-10。
11. **05 交付说明**：本轮仅向本工作树 `QUALITY.md` 追加 §34 并提交该文件；**未修改任何业务代码**；4 处 e2e 断言按授权修改但未提交；**未推送、未合并、未改动 `local/develop`**。

### 34.1 追加：e2e 断言同步提交与回放状态（2027-01-02，01 授权后追加）

1. **计数更正**：§34 第 1、7、10 项中的「8 处」实为 **7 处**（`order03` 4 处、`product-batch` 1 处、`decoration06` 2 处），其中 6 处由本批 `767f389` 清洗引入、1 处（`decoration06-verify.mjs:557` 店铺页横幅）为既有失配。
2. **e2e 断言提交（两个独立提交，均只改 `e2e/` 脚本，未改业务代码）**：
   - `b0357a6b44c1571b0e1e1d3d90de0f465f233f54`（`test(e2e): 断言改为商户可读文案并新增不含技术码的反向断言（11 处）`）：上轮 4 处 + 本轮授权 7 处，共 11 条断言，5 个文件（`analytics07` / `marketing10` / `order03` / `product-batch` / `decoration06`）。
   - `a48cfeaee1a574d8a0eb4f3aefbaf4d1350913e2`（`test(e2e): 补修分销/标签/自助重置 3 处陈旧断言为商户文案加反向断言`）：`dist04-verify.mjs:286`、`tags12-verify.mjs:560`、`self-reset-verify.mjs:273`。
3. **3 处补修的判定依据（确属断言陈旧，非缺陷）**：
   - `dist04:286`：`DistributionRulesView.vue:171` 使用 `distributionErrorMessage`，`RATE_SUM_EXCEEDS` 命中 `DIST_ERROR_MAP` → 「两级比例合计超过 100%，本次未保存，原规则保持不变」（后端消息「两级比例合计 11000 超过上限 10000（100%）」被商户文案替换）；单测已断言不含 `409` / `RATE_SUM_EXCEEDS` / `HTTP`。
   - `tags12:560`：`TagFormModal.vue:191` 使用 `formatTagError`，403 分支固定返回「当前角色没有标签管理权限，请联系管理员。」；单测已断言不含 `403` / `FORBIDDEN` / `tag:manage`。
   - `self-reset:273`：`SettingsSelfResetView.vue:73` 使用 `mapSelfResetError`，403 分支返回「仅超级管理员可使用自助重置，当前账号没有该权限」；单测已断言不含 `403` / `FORBIDDEN`。
   - 三处均改为「断言商户可读文案 + 反向断言不含状态码 / 错误码 / 权限码」，未删断言、未放宽为仅判断元素存在。
4. **回放状态：e2e 未回放**。本机无 PostgreSQL / Redis（`postgres`、`psql`、`redis-server` 均不存在，无相关服务），Docker 守护进程未运行（`docker info` 连接 `dockerDesktopLinuxEngine` 失败），仓库无 `.env`（仅 `.env.example`），无 Rust 预编译产物（`target\debug` 不存在）；且 `e2e/*.mjs` 须由 `e2e/verify.mjs` 在既有 76 项通过后驱动并依赖种子数据。**本轮 e2e 结论仅基于 `npm run lint`（覆盖 `e2e`，EXIT=0）+ 三方核对（前端实现源码、后端 Rust 真实错误消息、既有单测断言），未声称任何 e2e 用例已通过。**
5. **最终状态**：分支 `fix/ux-p1-batch2` 提交链 `767f389`（业务）→ `11eef83`（QUALITY.md §34）→ `b0357a6`（e2e 11 处）→ `a48cfea`（e2e 3 处）→ 本次 QUALITY.md 更正提交；工作区干净；**未推送、未合并、未改动 `local/develop`**。§34 第 8、10、11 项中「4 处 e2e 改动未提交」的表述以本节为准（已全部提交）。
6. **遗留**：合并后仍需在具备 PostgreSQL / Redis / 种子数据的环境执行 `e2e/verify.mjs` 全量回归，重点覆盖本次改动的 14 条断言；`order03:440/453/582` 与 `marketing10:401` 为小程序端文本（本批未改 `miniprogram`），已核对不受影响。

## 35 后台全站走查第三批（17 条口径项 + 4 项遗留 P2）独立验收（2027-01-02）

- 被验对象：工作树 `C:\My_Project_Leo\TraeStage3\wt\ux-p2`，分支 `fix/ux-p2-copy`，基线本机 `main` `89710b142ea740db39438f6381787455a971ec9f`，被验 HEAD `4a0e72444b14a2adaaf50c572987d3c538bb95c2`（9 个提交：`2775787` 全局、`e1803da` 设置、`e38ac51` 营销、`f3413f6` 分销、`bb276db` 数据、`491eff0` 库存、`45ab6c7` 测试、`4a97486` 文档 TECH §40/§41、`4a0e724` 格式）。
- 本节为 05 独立验收记录；本轮 05 另提交 1 个 e2e 断言提交 `c6cb7008ec22173db75f8feb7ad208d95e5efd2e` 与本节所在 QUALITY.md 提交；**未推送、未合并、未改动 `local/develop`、未触碰 `wt\ux-p1`**。

### 35.1 结论：**阻断**（1 项 P1 未解决）

P1：角色与权限页「变更摘要」与实际提交差异不一致，且标签三权限无法经界面授予（详见 35.6）。其余 16 条口径项与 4 项遗留 P2 的功能与文案均按决策落地，门禁四件套全通过。**建议先修复 P1（或由 01 明确降级为已知遗留并写入决策）后再合并。**

> 2027-01-02 复验更新：本结论已被 §35.13 取代——04 追加提交 `3052680` 已修复 P1 并经独立复验通过，结论改为**可合并**（新增 1 项 P2 见 §35.13）。

### 35.2 范围核对（无越界）

- `git diff 89710b1..4a0e724 --name-only`：仅 `admin-web/src/**`（含 `admin-web/src/utils/__tests__/**`）与 `TECH.md`；**无后端（`crates/`）、无接口契约（`admin-web/src/api/**` 未改）、无迁移（`migrations/` 未改）、无鉴权模型改动、无 e2e 改动**。
- 鉴权相关文件仅文案改动：`stores/session.ts`（角色标签「超级管理员 · 全部权限」）、`utils/pageRules.ts`、`utils/platform.ts`、`utils/tag.ts`、`utils/distribution.ts`；`internalAccess.ts` 门控逻辑与基线逐行一致（内部页签 `internal: true` 与 `visibleTabsForModule` 过滤在基线已存在，本批未改）。
- 04 报「未推送未合并、e2e 零改动」核实成立（本轮 05 的 e2e 提交为验收方独立提交，不属 04 交付）。

### 35.3 覆盖清单（真实 Chrome 1440×900，headless；两套身份）

验证方式：`playwright-core` 驱动本机 Chrome（`C:\Program Files\Google\Chrome\Application\chrome.exe`），视口 1440×900；**全程本地 stub**（`context.route` 拦截全部 `/admin/**` 与 `/api/**`，内存夹具，未连接任何真实后端、未产生真实写请求）；身份为 stub 夹具：非超管「运营」（`is_super=false`，31 项权限，不含 `tag:assign`）与「超级管理员」（`is_super=true`，35 项权限）。

| 项 | 结论 | 证据（`probe*.json` 键） |
| --- | --- | --- |
| G-01 / A-02 / I-01 内部页签与探测卡片、数据范围/批次对账页、入库出库「再次提交（幂等验证）」 | 通过 | `probe1-internal.json` 46/46：非超管侧边栏无内部验收入口、5 个内部页签不入页签行、5 条深链全部拦截至 403、3 个单据「再次提交」按钮计数 0；超管默认隐藏、开启「内部验收」后侧边栏分组 5 项且页面可达、3 个「再次提交」按钮可见并真实发起 `POST .../submit`；关闭后恢复拦截 |
| G-09 概览更名「功能导航」+「同步品牌信息」说明 | 通过 | `probe2-copy.json` G-09-*：页面与页签均为「功能导航」、无「概览」、无「默认进入/另立需求」、含「同步品牌信息」与「不会修改店铺资料」 |
| G-11 术语（超级管理员／¥／北京时间 24 小时制／ISO 前端格式化） | 通过 | `probe2-copy.json` G-11-*：无「超管/系统超管」、订单与日志页无 ISO 串、金额 `¥1,234.56`、时间 `YYYY-MM-DD HH:mm:ss` |
| U-02 用户详情与标签弹层 | 通过（含 1 项 P2） | `probe2-copy.json` U-02-*：非超管无「技术详情」、无 openid/unionid/头像来源/密文/本期不提供；标签弹层无 409/错误码/白名单/规则版本，重名提交显示「名称已存在」中文；列表无「规则版本」 |
| M-01 积分/元 0–10 步进 0.1 | 通过 | `probe2-copy.json` M-01-*：输入框 `type=number min=0 max=10 step=0.1`、单位「积分/元」、无「百分比/100%」；填 12 本地报错且保存禁用；填 2.5 保存发出 `PUT ratio=2.5` 且回显更新 |
| I-02 阈值文案与分类下拉去重 | 通过 | `probe2-copy.json` I-02-*：文案「低库存标准：可用库存 ≤ 10」；分类下拉无重名、不含停用分类 |
| S-01 权限树分组折叠/锚点/全选/只看已选/变更摘要 | 功能通过，**摘要一致性 P1** | `probe3-regress.json` S-01-*：折叠/锚点展开/全选本组/取消本组/只看已选均生效；保存写入成功、保存后脏态清零；**`S-01-summary-matches-actual` 失败（P1）** |
| S-02 日志动作码中文映射、对象「名称（#ID）」、技术详情 | 通过 | `probe3-regress.json` S-02-*：已映射码显示中文（登录成功/平台参数保存/保存角色权限），未映射回退原码（`inventory.in.submit` 等）；对象显示「超级管理员（#1）」「业务对象（#3）」；非超管无技术详情且无请求 ID/UA/ISO，超管展开「技术详情」可见；模块筛选与重置正常 |
| S-03 平台参数业务分组与「移除库内覆盖值」 | 通过 | `probe3-regress.json` S-03-*：分组名「微信小程序/微信支付/分享链接」；非超管只读、无字段键、无移除按钮；超管修改→回退→移除（`DELETE /admin/settings/platform/share_link_base`，来源变「环境变量」）均生效；弹层标题「移除库内覆盖值」、确认词未填时提交禁用 |
| M-02 素材/商品/用户选择器与「获取 ID」指引 | 通过 | `probe2-copy.json` M-02-*：素材 ID 输入框 `readonly`、选择器可打开并回填 ID、跳转目标含「获取 ID」指引与按钮；发券弹层用户选择器可搜索，提示「按标签/等级圈选用户列二期」 |
| M-03 折扣率百分比与 KPI 当前页标注 | 通过（含 1 项 P2） | `probe2-copy.json` M-03-*：显示 `95%`/`90%`、无「9.5 折」；优惠券 KPI 副标题「基于当前页」；无「本页不伪造流水数据」 |
| D-01 KPI 本页口径、超 100% 业务语、下拉去重 | 通过 | `probe2-copy.json` D-01-*：KPI「本页一级平均比例 · 基于当前页」；合计 110% 时预览显示业务语且提交后服务端 409 被映射为中文业务语（无 409/RATE_SUM_EXCEEDS/HTTP）；分类下拉无重名 |
| A-01 万/亿、期初 0 显示「—」、口径说明弹层 | 通过（含 1 项 P2） | `probe2-copy.json` A-01-*：期初为 0 时周转显示「—」并注「期初库存为 0，暂不计算周转天数」；金额显示「亿/万」；口径说明弹层已去除 `02/04` 模块序号、`TECH §`、`ANL-E-`；**仍含接口字段名（P2）** |
| G-12 订单与售后默认近 30 天、显式展示、一键看全部、KPI 骨架块 | 通过 | `probe2-copy.json` G-12-*：默认 `from=2026-12-04&to=2027-01-02`、横幅「默认展示近 30 天」、一键「查看全部时间」后请求不带 from/to 且条数 30→45、再点恢复 30 天；KPI 骨架块在加载期存在；售后页同样默认 30 天并可切全部时间 |
| G-03 规范本身 | 文档已落地，残留 1 项 P2 | `TECH.md` §40/§41；残留见 35.6 P2-1 |

4 项遗留 P2：权限树折叠/锚点（=S-01，通过）、订单默认时间范围（=G-12，通过）、佣金与结算「待抵扣」卡提示（代码核对 `commission-offset-card` 已有 `title` 与点击提示；**未做浏览器悬浮实测**，列入未测项）、面包屑重复（`probe3-regress.json` R-crumb-*：多页签模块面包屑显示模块名、页签行高亮当前页、详情页显示页面名，侧边栏与页签导航仍可达）。

### 35.4 回归（不只看文案）

- 订单：默认 30 天后翻页请求保留 `from/to`（`page=2`）；加状态筛选后请求同时带 `status` 与 `from/to` 且回到第 1 页；筛选后总条数 10 笔、下一页按预期禁用。
- 权限页保存：正向对照（只动权威清单内权限）摘要「移除 1 项」与实际写入完全一致；保存后脏态清零。
- 日志页：模块筛选（`module=inventory`）返回行均为库存动作，重置后恢复近 7 天查询。
- 平台参数：修改 `share_link_base` → `PUT` 成功且回显更新 → 改回原值成功 → 「移除库内覆盖值」`DELETE` 成功且来源变环境变量。
- 面包屑去重后导航仍可达：订单模块面包屑「订单」、页签切到售后管理、详情页「入库单详情」、侧边栏点击商品模块回到 `#list`。

### 35.5 单测 303→307 逐文件比对

- 逐文件用例名比对（基线 `89710b1` vs HEAD）：**无删除用例**；净增 4 条（`analytics` +1、`inventory` +1、`order` +1、`settings` +1）；3 条为改名（`marketing` 2 条、`navigation` 1 条），改名用例均保留原断言意图。
- 新增 4 条为真实断言，含不含技术码的反向断言（如折扣率 `95%` 且 `not.toMatch` 旧「9.5 折」、日志动作码未命中回退原码且不含中文猜测、订单默认近 30 天边界、库存阈值文案）。
- 被改断言为「期望改成新文案」而非弱化：`discountRateLabel(9500)` 由 `9.5 折` 改为 `95%` 并新增反向断言；`parsePointRatioInput('100%')` 由通过改为拒绝（口径 M-01 收窄）；`distribution.test.ts` 在不改用例名的前提下新增 2 条业务语断言。
- 根目录 `npm test`：40 文件 / **307 passed**（`gate-npm-test.log`）。

### 35.6 缺陷分级

- **P1（阻断）S-01 变更摘要与实际提交差异不一致 + 标签权限无法经界面授予**：勾选 `tag:assign`（DB `permission` 表存在、权限树可见、`type=button`）与 `analytics:export` 后，摘要显示「新增 2 项：用户打标、导出数据」，但保存请求体不含 `tag:assign`，落库仅新增 `analytics:export`；根因是前端 `AUTHORITATIVE_BUSINESS_CODES`（32 项）未覆盖后端 35 个业务码中的 `tag:read/tag:manage/tag:assign`，`buildPermissionPayload` 静默丢弃。过滤逻辑为基线既有，但本批新增的「变更摘要」把不一致显性化并给出错误承诺，且自定义角色经界面无法获得标签权限。证据：`probe3-regress.json` → `S-01-summary-matches-actual`（`claimedAdded=[tag:assign, analytics:export]`、`writtenAdded=[analytics:export]`、`payloadHasTagAssign=false`）。
- **P2-1（A-01/G-03 残留）** 口径说明弹层仍显示接口字段名 `user_id`/`goods_id`/`category_id`/`distributor_id`（后端 `definitions` 原文「去重规则」），弹层对所有 `analytics:read` 用户可见；`sanitizeAnalyticsCopy` 未覆盖字段名。证据：`probe2-copy.json` → `A-01-defs-no-field-names` 失败、`obs.A-01-defs-residual`。
- **P2-2（M-03）** 会员等级「折扣率」与「折扣文案」两列内容完全相同（均为百分比），后端 `discount_label` 不再展示，信息重复且表头与内容不符。证据：`probe2-copy.json` → `obs.M-03-level-columns`、`M-03-two-discount-cols-same`。
- **P2-3（U-02）** 积分流水「来源」列 `pointSourceText` 会去掉备注前两位数字，备注以两位数字开头时显示被截断（夹具「2026-12-28 活动赠送」→「26-12-28 活动赠送」），且「类型」列同时显示原始备注，两列不一致；当前后端备注无数字前缀，暂不触发。证据：`probe-remark.json`。
- **P2-4（S-03）** 「移除库内覆盖值」弹层确认词仍为「确认删除」，与「移除」口径不一致；确认按钮由 `btn-danger` 改为 `btn-secondary`，破坏性操作视觉降级（仍需输入确认词）。
- **P2-5（D-03 遗留未闭环）** 分销员页「待审核提现（全部）」卡、提现审核页「待审核/已通过」两张可点击统计卡仍无 `title`/悬停提示（本批仅处理佣金与结算页「待抵扣」卡）。
- **P2-6（S-02）** 未映射动作码按决策 B 回退原码，后端实际产生的动作码中约 20 个未在 `ACTION_LABELS` 覆盖（`category.create`、`inventory.in.submit`、`inventory.stocktake.submit`、`ad.enable`、`product.batch_publish`、`terms.publish` 等），商户可见列表会显示英文码；未映射字段键在日志差异表对所有用户显示原始键名（`FIELD_LABELS` 仅 19 项）。
- **P2-7（文档口径）** `product-12-tags-requirements.md` 记「按标签发券本期做」，与 `TECH.md` §27.1「券侧 `target=tag` 发放未做」冲突，建议 01 统一。

### 35.7 04 两处说明核实

- **M-02「按标签/等级圈选用户」确属二期：成立。** `wt/audit-20270101/decisions.md` M-02 B 明确「跳转目标与按标签圈选列二期」；后端无按标签发券接口（`target_tag_id` 仅用于标签合并）；`TECH.md` §27.1 记券侧 `target=tag` 发放未做。发券弹层已按此提示「按标签/等级圈选用户列二期」（`probe2-copy.json` M-02-user-picker）。
- **「冲抵」卡：经营总览确无该卡；04 落在分销「待抵扣」卡可接受。** `AnalyticsOverviewView.vue` 只有「佣金支出（已入账 + 待结算）」，无冲抵/待抵扣卡；走查报告 D-03 落点为「分销 → 佣金与结算」页统计卡，04 改在 `DistributionCommissionsView.vue` 的 `commission-offset-card`（待抵扣），与报告落点一致。**但报告 D-03 同时点名的分销员页与提现审核页可点击统计卡未处理**（见 P2-5）。

### 35.8 e2e 断言更新（05 单独提交 `c6cb700`，未改被测业务代码）

- 改动文件：`e2e/nav-redesign-verify.mjs`、`e2e/verify.mjs`、`e2e/marketing10-verify.mjs`、`e2e/analytics07-verify.mjs`。
- 未删断言：`assert(` 计数 `nav-redesign` 57→63、`verify` 133→137、`marketing10` 119→122、`analytics07` 127→130；被替换的旧期望行均有对应新期望或同源 API 等价断言。
- 保留原意图 + 反向断言：概览更名（新增「不得再显示旧名概览」）、面包屑去重（新增「不得再重复页签名」「内部页签不得出现在页签行、应出现在侧边栏内部验收分组」）、菜单结构码标注（新增「不得再显示不作鉴权」）、日志字段名与只追加提示（新增反向断言）、素材 ID 只读（新增「不得手填」与「选择器回填 ID」）。
- 两处因内部验收门控无法在非超管页面完成，改由同源 API 断言保留原意图：分类角色越权 `scope=all` 必须真实 403 且不返回部分指标；无 `role:write` 账号修改范围必须真实 403；同时新增非超管深链内部页被拦截的反向断言。
- **e2e 未回放**：本机无 PostgreSQL / Redis / 种子数据与 Rust 产物，`e2e/*.mjs` 依赖既有 76 项通过后的驱动与种子数据；本轮 e2e 结论仅基于 `npm run lint`（覆盖 `e2e`，EXIT=0）、`node --check` 语法检查与前端实现源码三方核对，**未声称任何 e2e 用例已通过**。

### 35.9 门禁四件套（e2e 提交后重跑）

| 门禁 | 结果 | 证据 |
| --- | --- | --- |
| `npm run typecheck` | EXIT=0 | `gate-typecheck.log` |
| `npm run lint`（含 `e2e`） | EXIT=0 | `gate-lint.log` |
| 根目录 `npm test` | EXIT=0，40 文件 / 307 passed | `gate-npm-test.log` |
| `npm run build --workspace=admin-web` | EXIT=0，`✓ built` | `gate-admin-build.log` |

### 35.10 未测项与理由

- 真实后端联调与真实数据：本轮全量 stub，未连接任何真实服务、未产生真实写请求；结论限于前端展示层、门控与请求构造。
- e2e 回放：见 35.8。
- 佣金与结算「待抵扣」卡 `title` 悬浮提示：仅代码核对，未做浏览器悬浮实测。
- 真机 / 多浏览器 / 小程序端：仅 headless Chrome 1440×900；本批未改 `miniprogram`，未复核。
- 性能与压测：本批无接口、查询与迁移改动，未执行。
- 非超管真实账号登录：使用 stub 身份夹具（运营 / 超级管理员），权限集按夹具，未验证真实账号与角色矩阵的组合。

### 35.11 证据路径

`C:\Users\leooo\.trae-cn\team\projects\temp_20270102_07\evidence-ux-p2\`
- 探针与夹具：`qa-lib.mjs`、`probe1-internal.mjs`、`probe2-copy.mjs`、`probe3-regress.mjs`、`probe-remark.mjs`、`probe-platform-debug.mjs`
- 结果：`probe1-internal.json`（46/46）、`probe2-copy.json`（52/53，唯一失败即 P2-1）、`probe3-regress.json`（36/37，唯一失败即 P1）、`probe-remark.json`、`probe-platform-debug.json`
- 截图：`probe1-ops.png`、`probe1-super.png`、`probe2-last.png`、`probe3-ops.png`、`probe3-super.png`
- 门禁日志：`gate-typecheck.log`、`gate-lint.log`、`gate-npm-test.log`、`gate-admin-build.log`

### 35.12 最终状态

分支 `fix/ux-p2-copy`：被验 9 个提交 `2775787`→`4a0e724`（04 交付）→ `c6cb700`（05 e2e 断言）→ 本节所在 QUALITY.md 提交；工作区干净；**未推送、未合并、未改动 `local/develop`、未触碰 `wt\ux-p1`**。合并前需先处理 35.6 的 P1。

### 35.13 `3052680` 定向复验（2027-01-02，结论：**可合并**）

- 被验提交：`30526803701f39e08ce005b9e3a8d824e880bb36`（04 追加，仅 `admin-web/src/**` 共 13 个文件；无后端、无接口契约、无迁移、无 e2e 改动）。05 本轮另提交 e2e `ac64d5548a2cd11bac13c693f701eaa6bac49b88` 与本节所在提交；`c6cb700`、`905e704` 保持不变。
- 结论：**可合并**。P1 已修复并复验通过；6 项 P2 全部修复；复验新发现 1 项 P2（非超管摘要显示原始未识别权限码），不构成阻断；剩余「按标签发券口径文档冲突」转负责人决策。

**P1 根因与修复验证**

- 根因：前端 `AUTHORITATIVE_BUSINESS_CODES` 仅 32 项，缺 `tag:read` / `tag:manage` / `tag:assign`，`buildPermissionPayload` 静默丢弃；摘要按勾选集合计算，与提交载荷不一致。
- 修复：权威清单扩为 35 项并新增 `AUTHORITATIVE_PERMISSION_NAMES`；新增 `splitPermissionSelection`（`payload` / `unknown` 显式拆分，不再静默丢弃）与 `permissionChangeSummary`（摘要按实际 `payload` 计算）；存在未识别码时保存前即阻止提交；超管可见「技术详情」（实际提交码 + 未识别码），非超管仅见中文提示。
- 复验（真实 Chrome 1440×900，stub 身份）：勾选 3 项当前未授权码（`tag:assign`、`analytics:export`、`decoration:publish`）→ 摘要「保存前变更摘要（按实际提交 34 项计算）：新增 3 项，移除 0 项。新增：导出数据、发布装修、用户打标」；`PUT` 载荷含 3 项、落库含 3 项、载荷与落库集合完全一致、实际新增集合与摘要逐项一致、保存后脏态清零；非超管无「技术详情」、无未识别横幅。证据：`probe4-fix.json`（`P1-*` 全通过）。
- 未识别权限码路径：构造含清单外码 `legacy:ghost` 的角色 → 未识别横幅出现（未被静默丢弃）；点击保存未发出任何 `PUT`、角色权限未变；超管横幅与「技术详情」显示原始码，非超管横幅与保存错误提示均不含原始码。
- **新增 P2（非阻断）**：非超管在变更摘要「移除」列表中仍会看到原始未识别权限码（实测 `移除：legacy:ghost`），与「非超管看不到原始码」的口径不一致；建议 04 修正 `codeName` 回退或对非超管隐藏未知码名称。证据：`probe4-fix.json` → `B-ops-no-raw-code` 失败（唯一失败项）。

**前后端权限清单一致性（静态核对 `catalog-check.json`）**

- 前端 35 码 / 35 名；后端 `crates/domain/src/settings.rs` `PERMISSION_CATALOG` 为 Button 34 项 + `platform:read`（Menu 型但参与子账号鉴权）= 35 项业务码；码集合与中文名逐项一致（`nameMismatch=[]`、`onlyBe=[]`、`onlyFe=['platform:read']` 属类型差异而非缺失，后端该条 `name` 同为「平台参数」）。
- 单测已断言 35 项长度、唯一性、`tag` 三码名称、「名称键集合 = 码集合」，并以全树勾选往返断言 `payload` 等于 35 码、`unknown` 为空；**但单测未直接读取后端 Rust 清单**，跨文件一致性由本次静态核对确认。

**6 项 P2 复验（全部通过）**

1. 口径说明弹层：字段名已替换为「用户编号 / 商品编号 / 分类编号 / 分销员编号」等，无 `user_id` 等英文键；`（分）`→`（元）`、`+ level`→`+ 层级`。
2. 等级页：仅剩「折扣率」一列（表头 7 列），骨架 / 错误 / 空态 `colspan=7` 与表头一致。
3. 积分流水来源：`pointSourceText` 不再截断，来源列完整显示「2026-12-28 活动赠送」并带 `title`。
4. 移除覆盖值弹层：确认词为「确认移除」，旧词「确认删除」不再通过门控，提交按钮为 `btn-danger`。
5. 分销统计卡：分销员页「待审核提现（全部）」与提现审核页「待审核 / 待打款」均补 `title`、副标题与点击提示；点击后带 `status=pending` 跳转 / 筛选并弹出说明。
6. 动作码映射：`ACTION_LABELS` 扩至 171 项，含 10 个 `tag.*` 与 `product.schedule_execute.off_sale` 等动态码；未命中仍回退原码（实测 `order.custom_dynamic_2027` 显示原码）。

**单测 307→311**：`settings.test.ts` 7→11（1 条改名 + 4 条新增，无删除），`analytics.test.ts` / `platform.test.ts` 仅改名并新增断言（含反向断言）；根目录 `npm test` 40 文件 / **311 passed**（`gate2-npm-test.log`）。

**e2e**：`platform09-verify.mjs:426-443` 确认词改为「确认移除」并新增旧词反向断言（该文件 assert 100→101，未删断言、未改业务代码），单独提交 `ac64d55`；上轮已改的 4 个文件经逐项核对与本批最新文案一致，无需再改。**e2e 仍未回放**（本机无 PostgreSQL / Redis / 种子数据），结论基于 `npm run lint`（覆盖 `e2e`，EXIT=0）、`node --check` 与前端实现源码核对，未声称任何 e2e 用例通过。

**门禁**：`typecheck` / `lint` / `npm test`(311) / `admin-web build` 全部 EXIT=0（`gate2-typecheck.log`、`gate2-lint.log`、`gate2-npm-test.log`、`gate2-admin-build.log`）。

**转负责人决策**：`product-12-tags-requirements.md`「按标签发券本期做」与 `TECH.md` §27.1「券侧 `target=tag` 发放未做」的口径冲突本次未处理，建议 01 统一文档或明确二期范围。

**06 提交范围建议**：分支 `fix/ux-p2-copy`，HEAD `ac64d5548a2cd11bac13c693f701eaa6bac49b88`（04 的 9 个提交 + `3052680` + 05 的 `c6cb700` / `ac64d55` / 本节提交），目标 `main`（本机基线 `89710b1` 之上）；**未推送、未合并、未改动 `local/develop`、未触碰 `wt\ux-p1`**。

---

## 43. 按标签发券独立验收（2027-01-02，05 独立复核，结论：**可合并**）

### 43.1 被验对象与环境

- 后端：工作树 `C:\My_Project_Leo\TraeStage3\wt\coupon-tag-be`，分支 `feat/coupon-tag-be`，HEAD `e7db540f098889e9a07b4ebe0836b1c534797519`（2 个提交 `68fcb70` + `e7db540`），基线 `73527e9`（= `main` = `origin/main`）；`git status` 干净。
- 前端：工作树 `C:\My_Project_Leo\TraeStage3\wt\coupon-tag-fe`，分支 `feat/coupon-tag-fe`，HEAD `28a3843091221630af2549744300cedb0a7de1e9`（3 个提交 `dc55d52` / `abde46f` / `28a3843`），基线 `73527e9`；`git status` 干净。
- `73527e9` 不是 `local/develop`（`7e16588`）的祖先（merge-base `7bff988`），本轮未触碰 `local/develop`、未推送、未合并。
- 主机 HopeRight · leooo；工具链 `cargo 1.101.0`，编译需 `PATH` 前置 `C:\My_Project_Leo\TraeStage3\llvm\SourceDir\LLVM\bin`；隔离容器 `coupon-tag-be-pg`（PostgreSQL 17.12，`127.0.0.1:45025`）。
- 05 自建库：`qa05_tag_mig`（迁移验证，已删除）、`qa05_tag_e2e`（联调，保留备查）；未动 `coupon_tag_be` / `coupon_tag_mig_29092_36` / `plt_startup_*` 与他人容器。

### 43.2 范围核对（独立 diff，不采信自述）

- 后端 12 个文件：`TECH.md`（§42）、`crates/api/src/marketing/admin.rs`、`crates/api/src/routes.rs`、`crates/api/src/state.rs`、`crates/api/tests/coupon_tag_grant_tests.rs`（新）、`crates/domain/src/marketing.rs`、`crates/infra/src/marketing/coupon.rs`（仅 `increment_claim_counter` 由 private 改 `pub(crate)`，逻辑未改）、`crates/infra/src/marketing/mod.rs`、`crates/infra/src/marketing/tag_grant.rs`（新）、`migrations/20270102120000_create_coupon_tag_grant_batch.{up,down}.sql`（新）、`migrations/README.md`。
- 8 个接口与 §42.3.1 清单逐条一致（preview / create / execute / detail / list / retry / items / export），无契约外接口；`state.rs` 仅 1 处生产装配点把 `NoopCouponTagReferenceGateway` 换成 `SqlCouponTagReferenceGateway`。
- 未改 `coupon_template` / `coupon_instance` / `coupon_grant` 结构：新迁移只含 `CREATE TABLE` / `CREATE INDEX`，无 `ALTER` / `DROP`；up → down → up → 重复 up 全程三表列/约束/索引签名 md5 完全一致（见 43.4）。
- 无新增权限码：`permission` 表 45 条，仅复用 `marketing:read` / `marketing:coupon`；登录返回的权限集合按既有实现不含 `menu` 型。
- 前端 9 个文件，全部位于 `admin-web/` 与 `TECH.md`（§40 仅 1 行）：`api/marketing.ts`、`api/__tests__/couponTagGrant.test.ts`（新）、`components/marketing/CouponGrantDialog.vue`、`components/marketing/CouponTagGrantBatchDetailDialog.vue`（新）、`utils/couponTagGrant.ts`（新）、`utils/__tests__/couponTagGrant.test.ts`（新）、`views/MarketingCouponGrantsView.vue`、`views/MarketingCouponsView.vue`（1 行）；无 `miniprogram` / `shared` / `e2e` / 后端改动，`inferRequiredPermission` 未改（GET→`marketing:read`，非 GET→`marketing:coupon`）。
- 自述「42 文件 332 单测」中的 42 指 **42 个测试文件**（05 独立复跑一致），不是改动文件数；改动文件数为 9。

### 43.3 关键代码独立通读结论（与 §42.4 / §42.7.2 一致）

- 闸门锁顺序固定 `coupon_template(FOR UPDATE)` → `coupon_tag_grant_batch(FOR UPDATE)` → `coupon_tag_grant_item` / `coupon_claim_counter`；整批预算单条条件更新 `issued_qty + n <= total_qty`，不足即 `blocked`（不写明细、不动 `issued_qty`，另有 `ck_coupon_tag_batch_blocked` 兜底）。
- 明细插入行数 != `eligible` 或触发 `uk_coupon_tag_item_template_user` 23505 → 返回 `Err` 使整批事务回滚，绝不部分发放。
- 三层防重：明细条件更新 `WHERE status IN ('pending','failed')` + `uk_coupon_tag_item_template_user(template_id, user_id)` + 发放前 `coupon_instance` 存在性与 `coupon_claim_counter` 条件递增；单条明细在项级 `SAVEPOINT` 内处理，失败回滚后标记 `failed` 等待重试，跳过时同事务释放 1 个预留额度。
- 跨批次历史明细排除：预览计数、`sample_users`、创建 `preview_*`、闸门快照与 `INSERT ... SELECT` 使用同一谓词（排除已存在任意状态 `coupon_tag_grant_item` 行的用户），`history_item_count` 与 `already_owned_count` 互斥；`TAG_HISTORY_ITEM_CHANGED` 差异码顺序固定（域单测断言）。
- worker：会话级 `pg_try_advisory_lock(hashtext('marketing:coupon_tag_grant:' || batch_id))`、专用连接 `close_on_drop` 兜底并显式 unlock + close、抢锁失败 50ms 重试至多 30s、按 `user_id` 游标 + `FOR UPDATE` 分块（默认 500）、finalize 按实际 `COUNT FILTER` 回写计数。
- 导出审计 `after_json` 仅含 `template_id` / `template_name` / `batch_id` / `tag_id` / `tag_name` / `export_count` / `status` / `skip_reason`；`require_permission` 拒绝时写 `result=0`、`error_code='FORBIDDEN'` 失败日志。

### 43.4 后端门禁与测试（05 在最终提交 `e7db540` 上独立复跑）

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| 格式 | `cargo fmt --all -- --check` | exit 0 |
| 静态检查 | `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| 域单测 | `cargo test -p shop-domain --lib --locked` | 71 passed / 0 failed |
| 定向集成 | `TEST_DATABASE_URL=... cargo test -p shop-api --test coupon_tag_grant_tests --locked -- --test-threads=4` | 18 passed / 0 failed（10.03s，真实 PG schema，非 skip） |
| 全量 | `TEST_DATABASE_URL=... cargo test --workspace --locked --no-fail-fast` | exit 101；仅 2 个目标失败（见下），其余全绿，本功能 18 项在全量内 18 passed（47.25s） |

- **既有失败（与本次改动无关，单独记录）**：`payment_recovery_tests::reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`（10 passed / 1 failed）与 `platform_tests::plt_x_production_missing_env_and_db_fails_startup`（44 passed / 1 failed），根因均为 Windows 下 `Command.env_clear()` 未保留 `SystemRoot`，Winsock 报 `WSAEPROVIDERFAILEDINIT`（`os error 10106`）；两测试文件相对基线 `73527e9` 零改动。
- 证据：`C:\Users\leooo\.trae-cn\team\projects\temp_20270102_13\qa05_workspace_full.log`。

### 43.5 迁移独立验证（05 自建空库 `qa05_tag_mig`，验证后已删除）

- 空库 `MIGRATION_DATABASE_URL=... cargo run -p shop-api --bin migrate --locked` → `migrations applied`；`_sqlx_migrations` 24 条，含 `20270102120000 create coupon tag grant batch success=t`；建成 `coupon_tag_grant_batch` / `coupon_tag_grant_item` 与 **12 个索引**，CHECK / UK / FK 与 §42.2.2 一致（含 `preview_history_item_count` / `snapshot_history_item_count`）。
- autocommit `psql -v ON_ERROR_STOP=1` 执行 `.down.sql` → 两表及其索引全部删除；按仓库既有做法 `DELETE FROM _sqlx_migrations WHERE version = 20270102120000` 后再次 `migrate` → 两表与 12 索引完整重建；再重复执行 `migrate` 幂等（台账仍 24 条、签名不变）。
- 三张旧券表（`coupon_template` / `coupon_instance` / `coupon_grant`）列 / 约束 / 索引签名 md5 在 up → down → up → 重复 up 全程一致。
- 证据：`qa05-coupon-tag-evidence\logs\mig-01-up-state.log` … `mig-09-after-repeat.log`。

### 43.6 真实前后端联调（真实 `shop-api` + `admin-web` dev + Chrome）

环境：后端 `APP_ENV=development`、`WECHAT_ADAPTER=mock`、`127.0.0.1:8080`、库 `qa05_tag_e2e`；前端 vite 端口 5174（5173 被他人 `wt\ux-p0` 占用，未动）；账号由 `gen_seed.cjs` 生成（Argon2id 与手机号密文算法复刻 `crates/infra/src/settings/crypto.rs`）：运营 `13900000001`、营销只读 `13900000002`、订单客服 `13900000003`。

| # | 链路 | 实测结果 |
| --- | --- | --- |
| 1 | 预览标签圈人 | 标签「高意向客户」成员 12 / 禁用 1 / 缺失 1 / 已持有 0 / 历史 0 / 可发 10 / 剩余 100 / 足够；示例 10 人仅 `user_no`+昵称，无手机号 |
| 2 | 创建（幂等键 `coupon-tag:1:9001:cd83…`）→ 执行 → 进度轮询 | 批次 #1 `succeeded` 10/10；DB：10 条 `granted` 明细、10 张实例、`issued_qty=10`、`budget_reserved=10`；审计 `create` / `execute` / `finish` 各 1 条 |
| 3 | 明细列表 + CSV 导出 | 明细 10 行（无手机号）；CSV 13 列表头 + 10 行、`text/csv; charset=utf-8`、`filename=coupon-tag-grant-1.csv`、`processed_at` 为 `YYYY-MM-DD HH:mm:ss`；UI 提示「已导出 …，本次导出已记录审计日志」；`operation_log` 2 条 `coupon.tag_grant_export`（`result=1`，`after_json` 仅模板/批次/标签/导出条数/筛选状态）；全部 `coupon.tag_grant*` 日志中昵称、用户编号、手机号匹配数 **0** |
| 4 | 幂等与错误码 | 同键同负载 → 200 `idempotent=true`；同键异备注 → 409 `IDEMPOTENCY_CONFLICT`；跨模板 detail / items / export → 404 `COUPON_TAG_BATCH_NOT_FOUND`；终态 `execute` → 200 `idempotent=true`；非法 `tag_id` → 400 `VALIDATION_ERROR`；不存在标签 → 404 `TAG_NOT_FOUND`；无 token → 401 `UNAUTHORIZED` |
| 5 | 预算不足整批拦截 | 模板上限 3、可发 10：预览「不足」提示 → 提交 → 批次 #2 `blocked`（`COUPON_TAG_BUDGET_INSUFFICIENT`，消息含所需 10 / 剩余 3）；0 明细、`budget_reserved=0`、`issued_qty` 保持 0、0 实例 |
| 6 | 部分失败重试 | 故障注入触发器使 2 名用户 `coupon_instance` 插入失败 → 批次 #3 `partial_failed`（3 granted / 2 failed），失败明细显示「发券明细写入失败，可重试」；移除触发器后弹层内「重试未完成部分」→ `succeeded` 5/5；DB：3 条 `attempts=1` + 2 条 `attempts=2`、`retry_count=1`、`budget_reserved=5`、15 实例 / 15 去重用户、无重复、`issued_qty=15` |
| 7 | 跨批次历史明细排除 | 批次 #4 留 1 条 `failed` → 同标签预览 `already_owned=6` / `history_item_count=1` / `eligible=0` / `sample_users=[]`；再次创建 → 409 `COUPON_TAG_NO_ELIGIBLE_USER`（非 500）；回原批次 #4 `retry` → `succeeded` 2/2，预览回到 `already_owned=7` / `history=0` |
| 8 | 权限（营销只读） | 优惠券页仅显示「发放批次」与「只读」，新建 / 发放 / 编辑 / 停用隐藏；批次页 3 条批次可见、重试按钮 0 个、定向发放隐藏；读接口 preview / list / detail / items / export 200，写接口 create / execute / retry 403 `FORBIDDEN` 并写 `result=0` 失败日志 |
| 9 | 权限（无营销权限） | 侧栏无「营销」；直连 `#coupons` → 403 页「当前角色缺少 marketing:read 权限」；8 个接口与 `/admin/marketing/coupons` 全部 403 `FORBIDDEN` |
| 10 | 小程序「我的券」 | mock 登录已绑定 openid 的成员 → `/api/coupons/mine` 返回 1 张 `unused` 券（`channel=grant`、`operator=运营-验收`） |

- 服务端日志仅在 `tracing` 记录原始数据库错误，明细 `error_message` 为固定中文，不外泄约束名/SQL。
- 证据：`qa05-coupon-tag-evidence\logs\e2e-01…09-*.log`、`qa05-coupon-tag-evidence\screens\01…12-*.png`。

### 43.7 前端独立复跑（FE 工作树，未改代码）

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| 类型 | `npm run typecheck --workspace=admin-web` | exit 0 |
| 单测 | `npm test`（根 vitest） | 42 文件 / **332 passed**，exit 0 |
| 规范 | `npm run lint` | exit 0 |

- 未跑 `admin-web build`（避免覆盖既有 `dist` 产物）与 `e2e/verify.mjs`（本轮结论基于真实浏览器手工链路 + 上述门禁）。
- 证据：`qa05-coupon-tag-evidence\logs\fe-01-checks.log`。

### 43.8 缺陷分级

- **P0 / P1：无。**
- **P2-1（前端，口径与可用性，非阻断）**：同一弹层内 `template + tag + remark` 签名不变即复用幂等键（`admin-web/src/utils/couponTagGrant.ts` `resolveTagGrantIdempotency`），第二次「确认发放」静默返回旧批次（实测批次 #2 重复提交仍为 #2，未新建），且终态后未刷新预览；与 §42.4.5「每次确认提交生成，改变标签或重新打开弹层重新生成」口径偏差。影响：补充预算后无法在同一弹层新建批次（需改备注或重开弹层）；无越权、无重复发放。建议：提交成功后重置 `selection.idempotency` 并重载预览。
- **P2-2（前端文档，非阻断）**：`TECH.md` §40 改为「券发放本期已做按标签圈选；按标签 / 等级圈选用户列为二期，不在本批实现」，同一句自相矛盾；与 §35.13 遗留的「按标签发券口径文档冲突」同源，建议 01 统一。
- **O-1（观察）**：优惠券列表「发放批次」按钮未加 `marketing:coupon` 门禁（`MarketingCouponsView.vue:220`），只读账号可见；目标页仅只读内容且写操作（定向发放 / 重试）已门禁，读接口本就允许 `marketing:read`，不构成越权。
- **O-2（观察）**：导出接口额外支持 `user_id` 过滤（超出 §42.3.1 #8 基线参数），BE 已在 §42.7.3 第 4 项记录；审计日志不记该筛选值。
- **O-3（观察）**：读接口 403 失败日志使用契约未列的 action 名（`coupon.tag_grant_preview` / `_detail` / `_list` / `_items`），仅影响审计检索口径。
- **O-4（观察）**：worker 每个分块事务都持有 `coupon_template FOR UPDATE`（跳过时释放预算所需），与 §42.5「模板行锁持有时间（仅闸门事务）」表述有张力；小规模无影响，5 万级并发争用未实测。

### 43.9 未测项与理由

1. **5 万级真实压测未做**：未获压测窗口、并发模型与 P95/P99/错误率停止线，基准测试需独占安静窗口。替代覆盖：集成用例真实造 50001 名用户验证上限拒绝与闸门二次拦截、1200 名用户多块（>2×500）进度与 1200 行 CSV；本轮联调最大 12 人。**分块事务时长、模板行锁持有时间、吞吐与 P95/P99 无实测数据。**
2. `TAG_HISTORY_ITEM_CHANGED` 差异码未在联调中触发（需「创建后、执行前另一批次留下历史明细」的时序），由集成用例与域单测覆盖；联调已验证 `history_item_count` 排除、409 与回原批次重试。
3. 多进程 / 进程崩溃恢复未做（以会话锁外部持有 + `updated_at` 超 5 分钟模拟人工回收，集成用例覆盖）。
4. 未跑 `admin-web build`、`e2e/verify.mjs`，未在 Linux CI 复跑（本机 Windows ARM64）。
5. 导出 5 万行上限与单批 50000 边界未在联调中触达。

### 43.10 合并顺序与 06 提交范围

- 两分支均基于 `main` `73527e9`，`TECH.md` 改动区域不重叠（前端 §40 第 3438–3441 行；后端 §42 自第 3466 行起）；`git merge-tree --write-tree feat/coupon-tag-be feat/coupon-tag-fe` 无冲突（exit 0），**无需 rebase**。
- 建议顺序：**先合后端 `feat/coupon-tag-be`（含迁移与 8 个接口），再合前端 `feat/coupon-tag-fe`**；若前端先合，合并窗口内后台「按标签发券」入口会 404 / 403。
- 06 提交范围：`feat/coupon-tag-be`（`68fcb70`、`e7db540` + 本节所在 QUALITY.md 提交）与 `feat/coupon-tag-fe`（`dc55d52`、`abde46f`、`28a3843`），目标 `main`；本轮**未推送、未合并、未改动 `local/develop`**。
- 合并前建议 01 处理 P2-2 文档口径、04 修复 P2-1；两者均不阻断合并。

### 43.11 证据路径（本机）

`C:\Users\leooo\.trae-cn\team\projects\temp_20270102_13\`

- `qa05_workspace_full.log`：workspace 全量测试原始输出（含 2 项既有失败）
- `qa05-coupon-tag-evidence\gen_seed.cjs`、`logs\seed.sql`、`logs\seed-run.log`：联调种子与执行记录
- `qa05-coupon-tag-evidence\logs\mig-01…09-*.log`：迁移 up / down / up / 幂等与三表签名
- `qa05-coupon-tag-evidence\logs\e2e-01…09-*.log`：联调落库、审计与脱敏核对
- `qa05-coupon-tag-evidence\logs\fe-01-checks.log`：前端 typecheck / vitest / lint
- `qa05-coupon-tag-evidence\screens\01…12-*.png`：真实浏览器截图

### 43.12 定向复验（2027-01-02，04 修复 `49895da` + `e7917a5` 后，结论：**可合并**）

- 被验提交：前端 `feat/coupon-tag-fe` 在 `28a3843` 之上新增 2 个提交 `49895da`（终态后重置幂等状态并刷新预览）与 `e7917a5`（TECH §40 措辞澄清），HEAD `e7917a52bd3035769ffeac7fbb6d1ba067a5a798`；改动 4 个文件（`TECH.md` 1 行、`components/marketing/CouponGrantDialog.vue`、`utils/couponTagGrant.ts`、`utils/__tests__/couponTagGrant.test.ts`），工作区干净（含 `admin-web build` 后仍干净）。后端分支未变（`8d07f17`）。

**P2-1 复验（真实 Chrome + 真实 `shop-api` + 隔离库 `qa05_tag_e2e`）**

环境同 §43.6（后端 `127.0.0.1:8080`、前端 dev 5174、运营账号）；新建模板「复验券-幂等」（`total_qty=2`）与标签「复验人群」（6 名成员），页面内安装 `fetch` 记录器留证。

| 场景 | 实测结果 |
| --- | --- |
| 在途重复提交（同步双击「确认发放」） | 仅 1 次 `POST .../tag-grant-batches`（键 `coupon-tag:3:9003:2eac5359…`）+ 1 次 `execute`，批次 #5 `blocked`（所需 6 / 剩余 2）；未产生第二个批次 |
| 终态后再次提交（同模板 + 标签 + 备注，未重开弹层） | 先 `PATCH` 模板 `total_qty=50`；再次提交生成**新键** `coupon-tag:3:9003:4bd2dd9c…` 并新建批次 #6 → `succeeded` 6/6；终态后自动重发预览请求 |
| 终态后预览刷新 | 批次 #6 成功后预览刷新为「可发 0 / 已持有 6 / 剩余 44」并提示无可发用户，提交按钮自动禁用（修复前预览停留旧值且可重复提交） |
| 关闭重开弹层后提交 | 追加 2 名标签成员后重开弹层 → 预览「成员 8 / 已持有 6 / 可发 2」→ 提交生成**新键** `coupon-tag:3:9003:175b8f13…` → 批次 #7 `succeeded` 2/2 |
| 落库一致性 | 模板 3 共 3 个批次、3 个**互不相同**的幂等键；明细 8 条 `granted`、实例 8 张 / 8 去重用户、无重复明细、`issued_qty=8`（`total_qty=50`）；审计 `create` 3 / `execute` 3 / `finish` 2（`blocked` 批次不写 finish） |

- 代码核对：`beginTagGrantAttempt` 在途仍复用同键（签名一致即复用），`completeTagGrantAttempt` 仅在终态（`succeeded` / `partial_failed` / `blocked`）把 `idempotency` 置空；弹层在提交与重试两条路径的终态后均重置幂等状态并 `loadPreview()`。
- 证据：`logs\reverify-01-seed.log`、`logs\reverify-02-add-members.log`、`logs\reverify-03-db.log`、`screens\20-reverify-blocked.png`、`screens\21-reverify-resubmit.png`、`screens\22-reverify-reopen.png`。

**P2-2 复验（TECH.md §40）**

- 现文：「范围说明：券发放本期已支持按标签圈选；按标签/等级圈选用户人群（人群包）列为二期，不在本批实现；本批用户选择器复用现有用户列表接口（分页 + 关键词搜索），并保留直接填写用户编号的入口。」
- 结论：原「本期已做按标签圈选 / 按标签圈选用户列为二期」的同句矛盾已消除，二期对象已限定为「圈选用户人群（人群包）」。
- 残留（观察项，不阻断）：① 句中「按标签」在两个分句各出现一次，仍需结合「人群（人群包）」限定理解；② §35.13 记录的 `TECH.md` §27.1「券侧 `target=tag` 发放未做」与 `product-12-tags-requirements.md` 的口径冲突本次未处理，仍待 01 统一。

**前端门禁复跑（FE 工作树 HEAD `e7917a5`，未改代码）**

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| 类型 | `npm run typecheck --workspace=admin-web` | exit 0 |
| 规范 | `npm run lint` | exit 0 |
| 单测 | `npm test`（根 vitest） | 42 文件 / **333 passed**，exit 0 |
| 构建 | `npm run build --workspace=admin-web` | exit 0（`built in 5.72s`，仅 chunk 体积提示） |

- 证据：`logs\fe-02-reverify-gates.log`。

**结论与合并**

- P2-1、P2-2 均已修复并复验通过，**无新增 P0/P1**；43.8 其余观察项（O-1～O-4）状态不变。
- 合并顺序不变：**先合后端 `feat/coupon-tag-be`，再合前端 `feat/coupon-tag-fe`**；`git merge-tree --write-tree feat/coupon-tag-be feat/coupon-tag-fe`（含本次前端 HEAD）无冲突（exit 0），无需 rebase。
- 06 提交清单：后端 `feat/coupon-tag-be` = `68fcb70` + `e7db540` + 本节所在 QUALITY.md 提交；前端 `feat/coupon-tag-fe` = `dc55d52` + `abde46f` + `28a3843` + `49895da` + `e7917a5`（match-head-commit `e7917a52bd3035769ffeac7fbb6d1ba067a5a798`）。目标 `main`；本轮**未推送、未合并、未改动 `local/develop`**，未动他人库、容器与 5173 端口服务。

## 44. 后台 8 项体验改版（UX8）独立验收（2027-01-02，05 独立复核，结论：**暂不可合并**，存在 4 项 P1，其中 1 项为范围待拍板）

### 44.1 被验对象与环境

- 后端：工作树 `wt\ux8-be`，分支 `feat/ux8-be`，HEAD `7da19d2ce32d54699b8d7f0756514a42d9f3c2cb`；前端：工作树 `wt\ux8-fe`，分支 `feat/ux8-fe`，HEAD `c946546774a883614b2b1ceff274ea3f37d48f79`；两者基点均为 `eb91c4e338f7a7ebc1d59c7fd18f3df2d7f86b18`，`git status` 均干净。
- 验收工作树：新建 `C:\My_Project_Leo\TraeStage3\wt\ux8-qa`（分支 `qa/ux8-accept`），先基于 `7da19d2`，再 `git merge --no-ff c946546` → **零冲突**（merge commit `0d86ca5`）；两侧文件集完全不重叠（BE 仅 `crates/`、`TECH.md`、`docs/product`；FE 仅 `admin-web/`）。未改 `local/develop`、未推送、未合并、未动他人工作树。
- 主机 HopeRight · `leooo`；`cargo 1.101.0`（`aarch64-pc-windows-msvc`），编译前置 `Hostarm64\arm64` + LLVM `clang` 并设 `INCLUDE/LIB/CC`；独立 `CARGO_TARGET_DIR=wt\ux8-qa-target`（不写他人 target）。未改业务代码，仅改本文件。
- 隔离环境：复用 07 容器 `ux8-be-pg`（`127.0.0.1:55461`），**自建库 `ux8_qa`**（迁移 24 条已应用，未动 `ux8_it` 业务数据）；自建 `ux8-qa-redis`（`127.0.0.1:56399`，仅本轮使用）；后端 `shop-api` 真实进程 `127.0.0.1:8080`；前端 vite dev `127.0.0.1:5174`（避开他人占用的 5173）；Chrome 159 headless，视口 1440×960。种子：超管 `13800000001`、非超管运营 `13900000001`（`qa_ux8_ops`），`e2e/seed-demo.mjs` 写入 4 个一级 / 11 个二级分类与 31 个商品。

### 44.2 门禁（05 在合并提交 `0d86ca5` 上独立复跑）

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| 格式 | `cargo fmt --all -- --check` | exit 0 |
| 静态检查 | `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` | exit 0（34.50s，0 warning） |
| 定向集成 | `cargo test -p shop-api --test settings_tests/product_admin_tests/product_mp_tests/marketing_tests/exchange_sku_tests/decoration_tests/oss_plan_c_tests/user_tests/category_tests/login_guard_tests -- --test-threads=4` | **234 passed / 0 failed**，exit 0（43+29+11+19+9+56+7+42+7+11） |
| 类型 | `npm run typecheck`（admin-web + miniprogram） | exit 0 |
| 规范 | `npm run lint` | exit 0 |
| 单测 | `npm test`（根 vitest） | 43 文件 / **351 passed**（= 基线 351），exit 0 |
| 构建 | `npm run build --workspace=admin-web` | exit 0（`built in 5.96s`） |

- **断言核对（无删除、无放宽）**：后端 `settings_tests.rs` 251 增 / 12 删，删除项全部是契约 §43.2.6 明确要求改写的闲置口径断言与已删除常量（`ADMIN_SESSION_TOUCH_SQL`、30 分钟边界）；`decoration_tests` / `marketing_tests` / `product_admin_tests` 为纯新增（0 删除）；`crates/infra` 单测删除的是同一批闲置断言，并新增 `session_expired_messages_reasons_and_beijing_expiry_details`。前端 `decorationUx.test.ts` 仅扩 `import.meta.glob` 范围并把组件路径由 `ProductPickerDialog.vue` 更名为 `ProductSelectorDialog.vue`，无断言删除或放宽；新增 `ux8Items.test.ts`（18 项）。

### 44.3 八条逐条实证（真实后端 + 真实前端 + Chrome 1440）

| # | 需求 | 实测结论 | 证据 |
| --- | --- | --- | --- |
| 1 | 登录页品牌 | **通过**。未配置（`DELETE shop_profile`）→ 名称回退「HOPE 商城」、Logo 回退 `/brand/brand-mark-180.png`；配置店名+Logo → 显示配置值（新上下文复核）；Logo 404 → `@error` 回退默认标记；品牌区无 `HP`/无「HOPE 商城管理后台」；副标题与卡片副标题逐字一致；全页无「30 分钟」「闲置」 | qa1 1.1–2.3；`shots/01,02,08` |
| 2 | Favicon | **通过**。`index.html` 已删除内联 `HP` SVG，改为 `/favicon.ico` + 32/16 PNG + apple-touch-icon；`/favicon.ico` 实取 200 且魔数 `00000100`（ICO），32px PNG 实取 200 | qa1 3.1–3.3 |
| 3 | 会话只留 8 小时 | **部分不通过**。无「30 分钟/闲置」文案、8 小时文案逐字正确；到期 401 → toast「登录状态已到期，请重新登录」+ `reason=session_expired` + 保留 `redirect`；失效 401 → toast「登录状态已失效，请重新登录」+ `reason=session_invalid`；**但登录页顶部提示在失效场景仍显示「已到期」**（见 P1-2） | qa1 4.1–4.5、qa2 D3–D4；`shots/03,04,09` |
| 4 | 草稿到期恢复 | **通过**。脏表单 800ms 防抖写入 `sessionStorage`（键 `hope.admin.draft:1:ads:create`）；401 跳登录不清草稿；重登回原页面出现恢复条；「恢复草稿」只回填字段且**无任何 POST `/admin/marketing/ads`**（不自动提交）；「丢弃」后草稿清除；切换账号后不出现他人草稿 | qa1 5.1–5.7；`shots/05` |
| 5 | 分类页 | **字段与小字删除通过，行高不达标**。DOM 无「复制编号」「分类编号」与第二行 `.cell-sub`；6 列无空白占位；更新时间严格匹配 `YYYY-MM-DD HH:mm`；1440 无横向滚动；**实测行高 50–52px，超出设计 44–48px**（见 P2-1） | qa1 6.1–6.5；`shots/06` |
| 6 | 商品列表 | **通过**。无「复制编号」「商品编号 #」；表头无可见「全选本页」文字，仅 `title`/`aria-label`；列宽 36/210/88/136/…/144 合计 1140；全选本页 20/20 生效；1440 无横向滚动 | qa1 7.1–7.5；`shots/07` |
| 7 | 兑换弹窗两步式 | **通过**。类型区在最上方且默认未选中并显示占位；未选类型不显示商品/券内容区；选「实物商品」只出商品选择+（禁用）规格下拉；选中商品后摘要卡出现且规格下拉可用（5 个可售规格）；切换类型弹确认框，取消保留原类型与已选内容，确认后清空并提示「已切换为「优惠券」，原已选内容已清空。」且积分保留 100；弹窗内无「早期兑换商品」分支与自管库存输入（仅保留说明文案）；兑换选择器仅返回 2 个可售商品（`only_sellable`） | qa4 X1–X9、qa5 X3；`shots/12` |
| 8 | 广告商品展示 | **不通过**。商品分支已无数字输入框/复制编号/去获取编号；超管可见「技术详情」（`商品编号 #30`、`SPU 编码 SPU-20261219-033`）；非超管不渲染该节点且 DOM 无编号/SPU；列表跳转列显示「商品 · 名称」/「商品 · 已失效」；**但摘要卡额外渲染缩略图占位「暂无图片」**（见 P1-1） | qa4 AD1–AD6、N1–N2；`shots/11,14` |
| 9 | 通用商品选择器 | **通过（上限未实测）**。默认「全部商品」+ 4 个一级分类可展开二级；点一级请求带 `parent_category_id`、点二级带 `category_id`（服务端筛选，非前端筛页）；关键词回车生效；分页「共 27 个商品 · 第 1 / 4 页」；单选点击即选中、再次点击保持、无多选顺序条；多选（P1）已选区「已选 0 / 30」、按顺序编号、跨页选择保留并追加末尾、移除后序号重排、确认按顺序写回；列表行显示名称/规格/价格且不含 `#id` 与 SPU | qa4 S1–S8、qa5 D1–D5；`shots/10,13` |
| 10 | 7 个接入点 | **通过**。P1 微页面商品区块（多选 30）、P2–P4 轮播/图片/公告共享 `LinkPicker`（商品分支改为「选择商品」按钮、不渲染原生下拉、选中后显示名称且无 `#id`）、P5 底部导航（新增导航项后 `nav-link-0-product-select` 出现且无 `#id`）、P6 弹窗广告、P7 兑换商品；全仓 `ProductPickerDialog` 仅剩测试中的「不应存在」断言，无残留引用 | qa5 D0–D7、qa6 D8a–D8c；`shots/16,17` |

### 44.4 后端四项实证

| 契约 | 实测结论 |
| --- | --- |
| 一 会话 | `me` 返回 `expires_at`；到期 401 `SESSION_EXPIRED` + `details.reason=absolute_expired`；失效 401 `details.reason=revoked`；`ADMIN_SESSION_TOUCH_SQL` 已删除、`admin_session_expired` 改 3 参；C 端 7 天会话与 30 秒节流保留（`user_tests` 42 项全绿）。**31 分钟仍有效仅由集成用例覆盖，未做 live 回拨** |
| 二 公开品牌 | 匿名 200、响应仅 `configured/name/logo_url` 三键、`Cache-Control: public, max-age=60`；携带无效 Bearer 仍 200 且无账号信息；`/admin/brand` 未登录仍 401；**真实 Redis 下**：改库后 60s 内仍返回旧值（缓存命中）、61s 后返回新值（TTL）、`PUT /admin/shop` 后立即返回新值（失效）；单 IP 第 121 次触发 429 `BRAND_RATE_LIMITED` + `Retry-After: 60` + `Cache-Control: no-store` + `details{limit:120,window_secs:60}`（前 120 次全 200） |
| 三 商品查询 | `parent_category_id` 命中该一级下全部二级（15 件，总数与全量按二级归属统计一致）；传二级 → 400「parent_category_id 需为一级分类」；传不存在 → 400「一级分类不存在或已删除」；与 `category_id` 非父子 → AND 空结果；`only_sellable=true` 仅返回上架且有可售库存商品，且与 `exchange-goods/products` 结果集一致、下架商品即使有库存也被排除；`only_sellable=true&status=off_sale` → 400 `field=status`；`only_sellable=TRUE` → 400 `field=only_sellable`；`ids` 按请求顺序返回、`page=1/page_size=total=items/has_more=false`、排除软删与不存在、去重保序、忽略其他筛选与分页、去重后 50 个 200 / 51 个 400、80 次重复 200；`spec_summary` 非空且超 3 规格按「前 3 个 + 等」输出（6 个规格 → `6 个规格：云白 / S / 云白 / M / 云白 / L 等`） |
| 四 广告 | 上架商品 `available=true` + 名称/价格/规格；下架商品 `available=false` 且仍返回名称；不存在 / 脏 `jump_target` / 软删商品 → `available=false` 且字段全 null（读路径不报错）；非 `product` 跳转不返回 `jump_target_product` 键；列表与 `disable` 单条响应同样补齐 |

### 44.5 回归

- 旧组件删除后无断裂：全仓 `admin-web/src` 无 `ProductPickerDialog` 引用（仅 `ux8Items.test.ts` 的「不应存在」断言）；7 个接入点均实测可用（44.3 #10）。
- 401 处理、登录锁定：到期/失效两种 401 均按 `details.reason` 跳转并保留 `redirect`；连续 5 次密码错误 → 锁定提示 + 15:00 倒计时 + 提交按钮禁用（qa4 L1）。
- 装修商品区块与链接选择器：编辑器内新增商品区块、打开统一选择器、确认写回已选列表均正常；`LinkPicker` 商品分支在轮播图与底部导航均改为「选择商品」按钮且不暴露 `#id`。
- `category_tests` 7 项、`login_guard_tests` 11 项、`decoration_tests` 56 项（含装修与 MP 弹窗广告）在定向集成中全绿。

### 44.6 缺陷分级

- **P0：无。**
- **P1-1（前端，必验项不达标）**：`MarketingAdsView.vue` 商品摘要卡额外渲染 `.ad-product-thumb`（实测恒为「暂无图片」，因 `selectedProductOptions` 的 `main_image_url` 恒为 `null`），违反已确认口径「弹窗广告商品只显示商品名称、价格、规格」与交互稿 2.7 验收要点「无缩略图」。修复：删除该缩略图节点（及对应样式）。
- **P1-2（前端，必验项不达标）**：`utils/sessionExpiry.ts` 的 `loginExpiredNotice` 先判 `code === 'SESSION_EXPIRED'` 再判 `reason === 'session_invalid'`，而 `App.vue` 跳转时同时带 `code=SESSION_EXPIRED`，导致**失效（`revoked`/`account_disabled`）场景登录页顶部提示仍显示「登录状态已到期，请重新登录。…」**，与全局 toast「登录状态已失效，请重新登录」不一致，`session_invalid` 分支实际不可达。修复：先按 `reason` 判定，仅在无 `reason` 时回退 `code`。
- **P1-3（回归门禁，合并前置）**：两分支均未改 `e2e/`，但 4 处既有断言引用已被本次改版删除的 UI，合并后 `npm run test:e2e` 必失败：`e2e/decoration06-verify.mjs:296-298`（`product-picker-list` / `product-picker-confirm`）、`e2e/marketing10-verify.mjs:497-500`（`exchange-product-keyword` / `-search-btn` / `-option-*`）、`e2e/marketing10-verify.mjs:705`（`ad-jump-target`，商品分支已无该输入）、`e2e/product-batch-verify.mjs:162`（断言表头展示「全选本页」文字）。交互稿 2.5/2.6/2.7 已把 e2e 更新指派给 05/06，需在合并前或同批更新为等强度断言（不得删除或放宽）。
- **P1-4（范围，需 01 拍板）**：`MarketingAdsView.vue` 新增 `CategoryPickerDialog`（`ad-category-select-btn` / `ad-category-summary`），把分类跳转由「手填编号」改为「选择分类」，列表列改为显示分类名/「已失效」；超出接入点替换清单 P6 明确「不新增分类选择器（避免超出本次范围）」与交互稿 2.7「其他跳转类型保留手填（本次只改商品）」。若 01 未批准该扩项，应回退为手填 + 更新引导文案。
- **P2-1（前端，视觉口径）**：分类页数据行实测 50–52px，超出交互稿 2.4「44–48px（建议 46px）」；`.cat-tbl .cat-row` 虽设 `height:46px`，但被单元格内容（排序输入/操作按钮）撑高。
- **P2-2（前端，可用性，未实跑复现）**：兑换选择器（`only-sellable`）仍显示状态下拉（`allowStatusChange` 默认 `true`），切到「已下架/全部状态」会命中后端 `only_sellable=true + status≠on_sale → 400`（已实测 B8），界面将显示「商品加载失败」。建议 `onlySellable` 时隐藏或锁定状态下拉。
- **O-1**：`utils/ads.ts` 的 `adJumpListText` 声明并接收 `ctx.isSuper` 但从未使用（死参数）。
- **O-2**：广告列表分类列在 `loadCategories()` 失败时会误显示「分类 · 已失效」。
- **O-3**：选择器「全部商品」计数为二级分类 `product_count` 求和（实测 30），与列表 `total`（27，仅上架）口径不同，可能出现树与列表数字不一致。
- **O-4**：`utils/pageRules.ts` 兑换商品规则文案同步改写（Q10 建议项），超出 8 项范围但属文案修正，未见副作用。

### 44.7 未测项与理由

1. **e2e 全量回放未执行**（`npm run test:e2e` 未跑）：需完整种子与合规素材，且存在 P1-3 的 4 处失效断言；本轮结论不基于 e2e。
2. **选择器多选「上限 30」提示未实测**：隔离库上架商品仅 27 个（< 30），无法触达上限分支；由 `ux8Items.test.ts` 与 `toggleSelection` 源码覆盖。
3. **`/api/popup-ad` 未做 live 校验**：该接口需小程序用户令牌（本轮未造 MP 用户）；由集成用例 `ux8_ads_sql_budget_and_mp_popup_ad_bytes_unchanged`（已通过）覆盖「响应不含新键」。
4. **会话「31 分钟仍有效」未做 live 回拨**：仅实测到期与失效两种 401；31 分钟不失效、8 小时边界、`last_seen_at` 不再刷新由 `settings_tests` 43 项覆盖。
5. 未跑 workspace 全量测试（仅 10 个定向目标 234 项）；未在 Linux CI 复跑（本机 Windows ARM64）。

### 44.8 结论与 06 提交范围

- **结论：暂不可合并。** 门禁全绿、8 项中 6 项完全通过、选择器与 7 接入点通过，但存在 P1-1（广告摘要卡缩略图）、P1-2（失效 401 登录页提示错误）、P1-3（e2e 4 处断言断裂）、P1-4（分类选择器范围扩张待拍板）。前三项修复面极小（各 1–2 处），修复后需 05 定向复验；P1-4 由 01 拍板保留或回退。
- 若上述 P1 全部处理并复验通过，06 提交范围为：后端 `feat/ux8-be`（match-head-commit `7da19d2ce32d54699b8d7f0756514a42d9f3c2cb`）与前端 `feat/ux8-fe`（match-head-commit `c946546774a883614b2b1ceff274ea3f37d48f79`），目标分支由 01 指定；建议**先合后端再合前端**（前端依赖 `/api/brand`、`spec_summary`、`jump_target_product` 与新会话 `details`）。
- 本轮**未推送、未合并、未改动 `local/develop`**，未动他人工作树与 `ux8_it` 库；自建 `ux8_qa` 库与 `ux8-qa-redis` 容器仅本轮使用。
- 本节改动位于验收工作树 `wt\ux8-qa`（分支 `qa/ux8-accept`）的 `QUALITY.md`，**尚未提交**，由 01 决定落地方式。

### 44.9 证据路径（本机）

`C:\My_Project_Leo\TraeStage3\wt\ux8-qa-logs\`

- `clippy.log`、`targeted.log`：Rust 门禁与 10 目标 234 项原始输出
- `qa1-result.txt` ～ `qa7-result.txt`：浏览器与接口实证逐条结果（含 `FAIL` 项与实测值）
- `shots\01…22-*.png`：真实 Chrome 1440 截图（登录页两种态、401 两种提示、草稿恢复、分类页、商品列表、选择器单选/多选、广告摘要卡超管/非超管、兑换切换、LinkPicker、底部导航、登录锁定）
- `gen_seed_ux8.cjs`、`seed_ux8.sql`、`qa1.mjs` ～ `qa7.mjs`：验收脚本（未入仓库）

### 44.10 复验（2027-01-02 第二轮，04 修复提交 `6fd652c`；结论：**阻断，不可合并**，新增 1 项 P0）

**合并与范围**：验收工作树 `wt\ux8-qa`（`qa/ux8-accept`）普通 merge `6fd652cfe989b81d733feaa5f6c3916d32873d56` → **零冲突**（merge `c231177`）。04 该提交仅触及 `admin-web/` 6 个文件（+66 / −14）；`git diff --name-only c946546 6fd652c -- crates/** Cargo.toml Cargo.lock migrations/**` 为空，**未触及 Rust**，故后端门禁沿用 §44.2 结果（fmt / clippy / 10 目标 234 项），本轮未重跑。环境：复用上轮 `shop-api` 二进制（Rust 未变）、`ux8_qa` 隔离库、重建 `ux8-qa-redis`（56399）、后端 8080、前端 5174、Chrome 159 headless 1440×960。

**四项复验（全部通过）**

| 项 | 结论 | 实测 |
| --- | --- | --- |
| 1 广告摘要卡 | **通过（P1-1 关闭）** | 有主图商品（`main_image_url` 有值）实测 `.ad-product-thumb` **不渲染**（thumb=0、img=0），无「暂无图片」；清空主图后同样不渲染；名称/价格/规格完整（`¥89.00–¥129.00` / `6 个规格：云白 / S / 云白 / M / 云白 / L 等`）；超管技术详情保留 |
| 2 401 提示 | **通过（P1-2 关闭）** | 真实 401：`absolute_expired` → 提示与 toast 均为「已到期」；`revoked`、`account_disabled` → 均为「已失效」。直达登录页：`reason=absolute_expired` / `session_expired` → 已到期；`revoked` / `account_disabled` / `session_invalid` → 已失效；`unauthorized` → 「请先使用后台子账号登录。」；无 `reason` 时按 `code` 回退（`SESSION_EXPIRED` → 已到期、`UNAUTHORIZED` → 未授权） |
| 3 仅可售状态筛选 | **通过（P2-2 关闭）** | 选择器不渲染状态筛选下拉（count=0）；请求恒带 `only_sellable=true&status=on_sale`；清除筛选后仍隐藏且仍锁定；已选商品后切换类型弹确认框、确认后清空并提示「已切换为「优惠券」，原已选内容已清空。」、切回后重开仍锁定；全流程 **0 个 4xx**（请求数 2） |
| 4 分类页行高 | **通过（P2-1 关闭）** | 15 行全部 **46px**（min=max=46）；更新时间 `YYYY-MM-DD HH:mm` 单行 `nowrap` 且无裁切（scrollWidth=clientWidth=148）；1440 无横向滚动 |
| 5 分类选择器 | **按 01 口径为已批准项**，本轮按保留验收，不计缺陷（P1-4 关闭） | — |

- 附带观察（O-5）：`productPreviewImageUrl` 分支在当前契约下**不可达**——`adProductPreviewFromOption` 未携带 `main_image_url`，故缩略图节点为死代码；实际效果与交互稿 2.7「无缩略图」一致，无需再改。

**新增阻断缺陷**

- **P0-1（功能回归，阻断合并）：券类兑换商品在后台无法新建。**
  - 后端契约：`crates/infra/src/marketing/exchange.rs:211-215` 明确「新建一律要求具体 SKU」，`sku_id` 缺失即 400。
  - 前端现状：两步式弹窗券类分支（`MarketingExchangeGoodsView.vue:605-616`）只提供券模板下拉，**不再提供 SKU 选择**。
  - 实测（UI）：选「优惠券」→ 选券模板 → 填名称与积分 → 保存 → `POST /admin/marketing/exchange-goods` 返回 **400 `VALIDATION_ERROR` `field=sku_id`「新建兑换商品必须选择具体 SKU」**，弹窗不关闭并显示该错误。
  - 实测（API）：带 `sku_id` 的券类创建可通过 SKU 校验（返回 409 `EXCHANGE_SKU_DUPLICATE`，因该 SKU 已有有效兑换商品），说明后端仍支持「券类 + SKU 绑定」，**是前端移除了该绑定能力**。
  - 影响：运营无法创建券类积分兑换商品，积分商城券类兑换无法配置；上轮 e2e 正是依赖「券类 + SKU 同条绑定」。
  - 覆盖说明：上轮验收未覆盖券类**新建**路径（仅验证了实物商品分支与切换清空），本轮补测发现。
  - 修复方向（供 01/04 决策，05 不代改）：A) 券类分支恢复 SKU 选择，后端契约不变；B) 后端放开券类新建的 `sku_id` 要求并明确券类库存口径（需 TECH 契约变更与迁移评估）。两者均需 05 复验。

**e2e 断言更新（等强度，未删除未放宽）**

- 已更新 3 处：`e2e/decoration06-verify.mjs:295-302`（统一选择器多选 6 个 + 已选区顺序断言 + 确认后弹窗关闭）、`e2e/product-batch-verify.mjs:162-169`（表头保留控件但无可见文字、`title`/`aria-label` 仍含「全选本页」）、`e2e/marketing10-verify.mjs:704-719`（广告商品跳转改为选择器选品，并断言摘要卡显示名称且无「暂无图片」）。
- 第 4 处 `marketing10:497-500`（兑换选品）及紧随的 `506`（旧 `goods-type-select`）**未更新**：该流程依赖「券类 + SKU 同条绑定」，在 P0-1 修复前无法写出可通过且等强度的断言。为避免留下依赖坏能力的断言，已回退该文件的兑换相关改动（`git checkout` 后仅重放广告跳转一处）。
- 修复 P0-1 后需按最终口径重写该段：若券类不再绑定 SKU，则需拆成「实物商品」+「券类」两条创建，并相应调整积分与余额断言（保持原断言强度不降）。
- lint 覆盖 e2e：根 `lint` 脚本为 `eslint admin-web/src miniprogram/src miniprogram/preview shared e2e`，本轮 exit 0。

**门禁（合并提交 `c231177` 上复跑）**

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| 规范（含 e2e） | `npm run lint` | exit 0 |
| 类型 | `npm run typecheck` | exit 0 |
| 单测 | `npm test`（根 vitest） | 43 文件 / **351 passed**（= 基线 351），exit 0 |
| 构建 | `npm run build --workspace=admin-web` | exit 0（`built in 5.69s`） |
| 后端 | 未重跑（04 提交未触及 Rust），沿用 §44.2 | fmt / clippy / 234 项全绿 |

**未测项**：e2e 全量仍未回放（3 处已更新、1 处待 P0-1 修复，且需完整种子与素材）；选择器多选上限 30 仍未实测（隔离库可售商品仅 2 个）；`/api/popup-ad` live、会话「31 分钟仍有效」live、workspace 全量、Linux CI 同上轮未测；P0-1 仅在 `ux8_qa` 隔离库实测，未在他人 `ux8_it` 复现。

**结论与 06 提交范围**

- **结论：阻断，不可合并。** P0-1 未解决前不得合并；上轮 P1-1 / P1-2 / P1-3（e2e 部分已更新 3 处）/ P1-4 与 P2-1 / P2-2 均已关闭。
- 待 P0-1 修复并经 05 复验通过后，06 提交范围：后端 `feat/ux8-be`（match-head-commit `7da19d2ce32d54699b8d7f0756514a42d9f3c2cb`）；前端 `feat/ux8-fe`（match-head-commit `6fd652cfe989b81d733feaa5f6c3916d32873d56`，若继续修复则需更新）；目标分支由 01 指定，建议先合后端。
- 本轮**未推送、未合并、未改动 `local/develop`**，未动他人工作树与 `ux8_it` 库；本节与 3 处 e2e 改动均位于 `wt\ux8-qa` 且**尚未提交**。
- 证据：`wt\ux8-qa-logs\qa8-result.txt`、`qa9-result.txt`、`qa10-result.txt`、`qa11-result.txt`、`gates2.log`、`shots\23…27-*.png`。

### 44.11 终验（2027-01-02 第三轮，后端 `1b46d3eacb…` + 前端 `c4035b7…`；结论：**可合并**）

**合并与范围**：验收工作树 `wt\ux8-qa`（`qa/ux8-accept`）按 01 指示先 merge 后端、再 merge 前端，两次均 `--no-ff` **零冲突**，HEAD `9db4f9f921c2f3e4da73e6dc04173b7184caa438`。

- **SHA 更正（须回 01）**：01 转达的后端 SHA `1b46d3eadb2c400d2f3146e130c28cd1a8a21ed8` 第 9 位为笔误（`d`），`git rev-parse feat/ux8-be` 实际为 `1b46d3eacb2c400d2f3146e130c28cd1a8a21ed8`（`c`）；前端 `c4035b7f35fa1152c51dae23bf2fcb7f34a67a76` 与 `feat/ux8-fe` 完全一致。本轮按实际 SHA 合并。
- 后端（merge-base `7da19d2`，单提交）：`crates/infra/src/marketing/exchange.rs`（+90/−10）、`crates/infra/src/marketing/model.rs`（+32/−2）、`crates/api/tests/exchange_sku_tests.rs`（+437）、`crates/api/tests/marketing_tests.rs`（+1）、`TECH.md`（+28）；`migrations/**` 无改动，**零 DDL**。
- 前端（merge-base `6fd652c`，单提交，8 文件 +196/−34）：`admin-web/src/{api/marketing.ts, utils/exchangeGoods.ts, utils/marketing.ts, utils/pageRules.ts, views/MarketingExchangeGoodsView.vue, views/MarketingExchangesView.vue, utils/__tests__/marketing.test.ts, utils/__tests__/ux8Items.test.ts}`。

**P0-1 复验（券类兑换商品）：通过，阻断项关闭**（`qa12-result.txt`，56 项断言全 PASS）

| 必验项 | 结论 | 实测 |
| --- | --- | --- |
| 后台不选商品直接新建券类 | 通过 | UI 选「优惠券」→ 选券模板 → 保存成功且无 `goods-save-error`；落库 `sku_id=null / product_id=null / legacy=true / exchangeable=true`；`stock` 取券模板余量、`sku_available_stock=null` |
| 列表余量随发券递减（不看 stock） | 通过 | 余量 5→4（券模板 5−1）；显式传 `stock=999` 时接口仍返回券模板余量，兼容列写 999 且不参与展示与扣减 |
| 兑换后券到账、`issued_qty`+1、实物零变化 | 通过 | `issued_qty` 0→1；`coupon_grant(channel=exchange)` 1 行、`point_ledger` 1 行；`inventory_balance` 快照与 `inventory_ledger` 行数**前后完全一致**；同幂等键重放返回原单不重复发券 |
| 拒绝路径无残留 | 通过 | 限领 409 `COUPON_LIMIT_EXCEEDED`、售罄 409 `COUPON_SOLD_OUT`、模板停用 409 `COUPON_TEMPLATE_UNAVAILABLE`、过期 409 `COUPON_EXPIRED`、积分不足 409 `POINTS_INSUFFICIENT`；失败后 `issued_qty`／限领计数／积分／兑换单数均不变 |
| 商品类无 SKU 仍 400 | 通过 | 商品类缺 `sku_id`、`sku_id=0`、券类只传 `product_id`、券类 `sku_id<=0` 均 400 `field=sku_id`；券类缺模板 400 `field=coupon_template_id`；模板不存在 404 `COUPON_TEMPLATE_NOT_FOUND` |

**前端展示口径：通过**（`qa12-result.txt` B8/B9、J1–J3、K1）

- 列表绑定列显示「券模板发放」，不再出现「早期兑换商品」；库存列显示「券模板余量」，不再出现「自管库存」「扣减 SKU 库存」。
- 兑换记录券类行显示「优惠券 · 券模板发放」，详情「库存口径」为「按券模板余量发放」。
- 注入 404 `COUPON_TEMPLATE_NOT_FOUND` 后 `goods-save-error` 为可读中文（含「券模板」，不含 404／错误码／HTTP）。

**e2e 断言更新（等强度，未删除未放宽）**

- 本轮重写 `e2e/marketing10-verify.mjs:494-631`（原 494–546 兑换段）与 `654`（`pass` 文案）：
  - 券类：类型卡片 `goods-type-coupon` → 断言券类分支**不出现**商品／规格选择、库存来源提示、名称占位与提示 → 不选商品直接保存 → 断言 `sku_id/product_id=null`、`legacy=true`、`stock=30`、`sku_available_stock=null`、名称自动取券模板名 → 列表「券模板发放／券模板余量 30」→ 小程序兑换 → 断言积分 500→200、`issued_qty`+1、列表余量 30→29、实物 SKU 库存与 `inventory_ledger` **零变化**、券到账 → 兑换记录行与详情口径。
  - 实物：类型卡片 `goods-type-goods` → 统一商品选择器（`product-selector-*`）选品 → 选 SKU → 断言名称占位／提示与所选 SKU 实时库存 5 → 保存 → 原断言全部保留（积分 300、库存 5、`legacy=false`、自动命名、列表 SKU 编码与库存 5）→ 小程序兑换 → 原断言保留（积分 200、库存 5→4、底层 SKU 5→4），并**新增**「写入 1 条 SKU 库存台账」「实物兑换不发券」。
  - 原「兑换券类商品后券即时进入我的券」正向断言迁移到券类路径（未删除），实物路径改为反向断言。
- **同时修复一处此前未发现的失效断言**：原 `503` 断言 `goods-name-hint` 含「「商品名 规格名」」，该文案自 `c946546`（UX8 前端）起已改为「留空自动使用商品名 规格名（当前预计：…）」，断言自那时起即失效（上一轮未回放 e2e 故未暴露）。现改为**占位符**含「「商品名 规格名」」+ **提示**含当前文案与预计名称，强度不低于原断言。
- 上轮已改 3 处保持不变：`decoration06-verify.mjs:295-302`、`product-batch-verify.mjs:162-169`、`marketing10-verify.mjs`（广告跳转统一选择器）。
- `e2e/` 全目录已无 `exchange-product-keyword`／`exchange-product-search-btn`／`exchange-product-option-*`／`goods-type-select` 等已删除 testid（检索 0 命中）。
- **定向实测**（`qa13-result.txt`，47 项全 PASS）：以 `admin-web`(5174) + 小程序预览(5175) + 真实后端(8080) 复现上述重写段全部选择器与断言（后台 UI、列表、兑换记录详情、小程序商城与结果页、接口与库存台账）。

**门禁（合并 HEAD `9db4f9f` 上复跑）**

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| 后端格式 | `cargo fmt --all -- --check` | exit 0 |
| 后端静态 | `cargo clippy --workspace --all-targets -- -D warnings` | exit 0（18.74s，无告警） |
| 后端构建 | `cargo build --bin shop-api` | exit 0（42.76s） |
| 后端定向集成 | `cargo test --test exchange_sku_tests --test marketing_tests --test product_admin_tests` | exit 0，14+19+29=**62 全通过** |
| 规范（含 e2e） | `npm run lint` | exit 0（脚本含 `e2e`） |
| 类型 | `npm run typecheck` | exit 0 |
| 单测 | `npm test`（根 vitest） | 43 文件 / **354 passed**，exit 0（基线 351 → 354，+3 全部来自 `c4035b7` 的 `ux8Items.test.ts` 18→21；`marketing.test.ts` 为新增 `COUPON_TEMPLATE_NOT_FOUND` 正向断言，属加强） |
| 构建 | `npm run build --workspace=admin-web` | exit 0（`built in 6.68s`） |
| 小程序构建 | `MINIPROGRAM_API_BASE_URL=… npm run build --workspace=miniprogram` | exit 0（`violations=0`）；不带该变量时按既有门禁要求直接报错，与本次改动无关 |

**未测项**：e2e 全量（`node e2e/verify.mjs`）仍未回放——`5173` 被他人占用、小程序预览默认端口 `5174` 与后台冲突，本轮改以 `5174`(后台) + `5175`(小程序预览) 定向复现该段；选择器多选上限 30 仍未实测；`/api/popup-ad` live、会话「31 分钟仍有效」live、workspace 全量、Linux CI 同上轮未测；本轮全部实测仅在自建隔离库 `ux8_qa`，未触碰他人 `ux8_it`。

**结论与 06 提交范围**

- **结论：可合并。** P0-1 已修复并复验通过，P0 四项与前端展示口径全部通过；上轮 P1-1／P1-2／P1-4、P2-1／P2-2 保持关闭；本轮未发现新的 P0／P1。
- 06 提交范围：后端 `feat/ux8-be`（match-head-commit `1b46d3eacb2c400d2f3146e130c28cd1a8a21ed8`）；前端 `feat/ux8-fe`（match-head-commit `c4035b7f35fa1152c51dae23bf2fcb7f34a67a76`）；**另需随同携带 05 的 4 处 e2e 断言更新**（`e2e/decoration06-verify.mjs`、`e2e/product-batch-verify.mjs`、`e2e/marketing10-verify.mjs`，当前位于 `wt\ux8-qa` 且未提交）。目标分支与合并顺序由 01 指定（建议先合后端）。
- 本轮**未推送、未合并到 `local/develop`**，未动他人工作树与 `ux8_it` 库；本节与 e2e 改动均位于 `wt\ux8-qa` 且尚未提交。
- 证据：`wt\ux8-qa-logs\qa12-result.txt`、`qa13-result.txt`、`qa13.mjs`、`clippy3.log`、`build3.log`、`targeted3.log`、`api3.*.log`、`vite3.*.log`。

## 45. 小程序 A 组（UX9）四块改造独立验收（2027-01-03，05 独立质量与安全，结论：**可合并**）

**结论：可合并。** 必验 1–7 全部取得真实后端与真实浏览器/构建证据；P0＝0、P1＝0。分级缺陷仅 P2 两项（规格弹层入口/提示载体与设计稿 §3.4/§3.5 载体细节偏差，服务端库存与加购写保护均正确、无超卖）与 P3 三项（外观 1px 盒模型、后台提示文案滞后、区间价排版省略第二个 `¥`），不构成安全、资金或库存一致性阻断。

**06 提交范围（match-head）**
- 后端 `feat/ux9-be`：match-head-commit `b5dd577220e8e0c67d6b3b626bdd6b54a8a18b2f`。
- 前端 `feat/ux9-mp`：match-head-commit `f02a72a65347f8ea65b2be6431aa45e51197245a`。
- **建议随同携带 05 的 `QUALITY.md` 第 45 节与 `e2e/**` 断言更新**：位于验收工作树 `C:\My_Project_Leo\TraeStage3\wt\ux9-qa` 分支 `qa/ux9-accept` 的本地 QA 提交（仅含 `QUALITY.md` 与 13 个 `e2e/*.mjs`，业务代码零改动；具体 SHA 以 `git rev-parse qa/ux9-accept` 及 05 汇报为准）。
- 合并顺序建议：**先合后端 `b5dd577` 再合前端 `f02a72a`**（前端新销量排序依赖后端 `sales_desc`/`sales_asc` 与 `sales_30d`）。目标分支由 01 指定；05 本轮**未推送、未合并、未改动 `local/develop`**。

### 45.1 基线、分支与工作树核对
- 主机 `HOPERIGHT` / 用户 `leooo`（HopeRight · leooo）；主仓 `C:\My_Project_Leo\TraeStage3\hope_rust_traeteam_1220`，主工作树检出 `local/develop` = `7e16588d469428522be88cd1c442ca3ca0be0e4a`（较任务书给定本机 `main` `299a4c4325d2c4c03e00014d95fe1637630b9e56` 多 11 个库存相关提交），全程未切换、未改动 `local/develop`。
- 后端 `b5dd577` 与前端 `f02a72a` 各 1 个提交，merge-base 均为 `main` `299a4c4`。后端改动 `mp.rs`（销量排序 + `sales_30d`/`sales_pending`）、`product_mp_tests.rs`（+6 个 `ux9_sales_*` 集成测试）、`TECH.md` §44（§44.1–44.5）与 `product-01-requirements.md`，**零数据库迁移/DDL**；前端改动 32 个 `miniprogram/**` 文件（+2995/−554），`admin-web`、`preview` 零改动。
- 验收工作树 `wt\ux9-qa`（分支 `qa/ux9-accept`）：基于 `b5dd577` 普通 `git merge f02a72a` → **零冲突**，merge commit `be47d7f8ced6839a48279cc63750051890f1ddbf`。
- 只读预检 `git merge-tree --write-tree local/develop be47d7f` → exit 0 **零冲突**（未写任何 ref 或工作树）。注意：`local/develop` 上多出的 11 个库存提交未纳入本次验收合并范围，本结论针对上述两个 match-head；若 01 改为合入 `local/develop` 最新点，建议合并后再做一次增量冒烟。

### 45.2 隔离环境（仅使用自建资源与脱敏测试数据）
- PG：共享容器 `ux8-be-pg`（`127.0.0.1:55461`）内**自建独立库** `ux9_qa_it`（Rust 集成测试）与 `ux9_qa_live`（live/e2e），未触碰 `ux8_it`/`ux9_be_it` 等他人库，未改动容器本身。
- Redis：自建容器 `ux9-qa-redis`（`127.0.0.1:56409`）。
- OSS：本地 PostObject HTTP 兼容替身 `127.0.0.1:19000`（后端真实执行 `head_object`、PNG 魔数与尺寸校验；替身不校验 OSS 签名）。
- 后端 `shop-api`：`127.0.0.1:18080`（`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、营销 `internal`）；管理端 Vite：`127.0.0.1:15173`；小程序 preview Vite（`vite.preview.config.ts`）：`127.0.0.1:15174`。未占用或干扰他人 `5173` 等进程。
- 干净库基线：先 `migrate.exe` 再启 `shop-api`（启动时先读 `platform_config`），`seed-admin.cjs` + `e2e/seed-demo.mjs` + 自建 2 个素材分组（各 10 张 800×800 PNG）+ `service_phone='400-820-1188'`；公开在售商品 **27**（第 1 页 20 + 第 2 页 7），超管 `13800000001`/`AdminPass1`。

### 45.3 必验 1–7 逐项结论与证据

| 必验项 | 结论 | 实测证据（日志/JSON 均位于仓库外 `C:\My_Project_Leo\TraeStage3\wt\ux9-qa-logs\`，记作 `$logs`） |
| --- | --- | --- |
| 1. 登录页 | **通过** | `browser-login-popup.json` **29/29 PASS**（真实 Chrome + 真实后端 `/mp/auth/login`）。页面仅品牌 logo + 店铺名 + 单条协议勾选（覆盖两份协议，`agree-hit`/`aria-checked`）+ 唯一快捷登录 `login-phone-btn`，`login-direct-btn` 等旧入口不存在；未勾选点击被拦截、`phoneAuthCalls=0`（不拉起手机号授权）、协议行高亮且按钮 `aria-disabled="true"`，勾选后放行。三品牌回退（正常图、加载失败 `onBrandLogoError`、空 URL）均可勾选协议后真实登录成功。渐变背景与纸纹开关默认关（类名/变量负向核对）。`user02-verify.mjs` 在官方干净库全量中 25/25 全过（含 `U-AUTH-08` 新登录口径、伪造/重放 code 401 `CODE_INVALID`、取消/解密失败不落库、同号换绑、令牌隔离 401、禁用 403）。 |
| 2. 弹窗广告 | **通过** | `browser-login-popup.json` 覆盖：容器 300×400、`aspectFill`（渲染 `object-fit: cover`）、64% 遮罩（`rgba(...,0.64)`）、点遮罩不关闭、关闭按钮热区 44×44 且点击关闭。外部自桥触发原生 `<img>` `error`/`load`（preview 壳未桥接 `binderror/bindload`，见 45.6）验证：图片加载失败展示原地重试态，点重试 `mp_retry=1` 重新请求，**不跳转、不关闭弹窗**，恢复后正常展示。`marketing10-verify.mjs` 更新后弹窗段（`data-ad-id` 精确匹配、`popup-ad-image` `src` 精确等于 `activeAd.image_url`、`popup-ad-title` 移除负向）在 `popup-targeted-result.json` 中原样断言全过（`ok=true`，2 项 `pass` 含严格 `auditVisual`）。 |
| 3. 商品详情 | **通过**（附 P2-1/P2-2/P3-3） | `browser-detail-sort.json` **53/53 PASS**：价格标签（原价/划线价标签）、长 meta、分销横幅（`product-dist-banner`）、底部三图标（店铺/客服/购物车图标栏）及 `detail-shop-entry` 均不存在；主价格 `detail-price` 数值与接口 `price_display` 一致（区间排版见 P3-3）；底部安全区双按钮 `sheet-add-cart-btn`/`sheet-buy-now-btn` 替代原三键/确认键。库存 0 件显示「库存 0 件」琥珀提示与 `soldout`、底部按钮 `aria-disabled` 且服务端加购 0 写入；库存 1/3/5 件显示「库存 N 件」、可加购至 N，再加提示「库存不足，最多可购 N 件」且数量不超限（服务端截断返回「库存仅剩 N 件」）。官方干净库全量中 M3（`sheet-stock`、弹层入车与关闭）、M4（售罄规格标、库存 0 件、加购与立即购买禁用）全过。入口载体偏差记 P2-1/P2-2。 |
| 4. 排序 | **通过** | 后端契约探针 `backend-sort-probe.json` **33/33 PASS**：`sales_desc` 实测序列 `12,5,5,5,3,8,4,0,0,0` 等场景严格按 `sales_30d` 排序；`sales_asc` 非 0 升序且 **0 销量在两方向均置后**；并列 tie-breaker 严格 `published_at DESC NULLS LAST, id DESC`（同 `published_at` 按 `id DESC`，`NULL` `published_at` 排最后）；分页跨页无重复无遗漏。独立 SQL `SUM(qty)` oracle 对账一致（近 30 天支付件数口径）；先发货+确认收货后做部分退款（`refunded_amount>0`）与全额退款（`status='refunded'`），`sales_30d` **均不扣减**。前端 `browser-detail-sort.json` 53/53：综合/价格/销量三态箭头方向与激活色、循环规则（综合 → 销量降序 ⇄ 销量升序；价格升 ⇄ 价格降；再点同级切换）、列表页与分类页规则一致；销量态显示「近 30 天售出 N 件」且顺序与后端 `sales_desc` 卡片 ID 逐一相同，切非销量态隐藏销量文案；接口 500 与断网失败均**回滚原排序态**并 toast「切换排序失败，请重试」，恢复后可重试成功。官方干净库全量 M2 销量实排与分页重试全过，`category01-verify.mjs` 8/8 全过。 |
| 5. 后端测试与 legacy/400 | **通过** | `$logs\rust-summary.txt` / `rust-it.log` / `rust-infra-lib.log` / `rust-clippy.log`：`cargo fmt --all -- --check` exit 0；`clippy` exit 0；`category_tests` **11/11**、`product_admin_tests` **29/29**、`product_mp_tests` **17/17**（含新增 6 例 `ux9_sales_*`），指定三套件合计 **57 passed / 0 failed**；`shop-infra` lib **99/99**；`shop-api` bin 构建 exit 0。契约探针实测 legacy `sort=sales` 返回 **200**，顶层 `sales_pending=true`、所有卡片 `sales_pending=true` 且 `sales_30d=0`、顺序与 `comprehensive` 完全一致（占位不误导销量）；非法 `sort`（如 `sales_foo`、`price` 等）返回 **400** `VALIDATION_ERROR` 且 `field="sort"`；空串/纯空白 `sort` 回退综合排序 200。 |
| 6. 前端门禁与构建 | **通过** | `npm run typecheck` exit 0（`fe-typecheck.log`）；`npm run lint`（含 `e2e`）在全部 e2e 改完后最终复跑 **exit 0**（`fe-lint-final.log`），`git diff --check` exit 0；`miniprogram` vitest **16 文件 / 147 passed**（原基线 116 + `ux9a.test.ts` 31＝147，满足 147 基线，`fe-mp-vitest.log`）；根 `vitest` **44 文件 / 385 passed**（`fe-root-vitest.log`）；`MINIPROGRAM_API_BASE_URL=https://ux9-qa.invalid npm run build --workspace=miniprogram` exit 0，`scanned 215 files, violations=0`（`fe-mp-build.log`）。占位域名 `ux9-qa.invalid` **未进入任何 git 跟踪文件**，`miniprogram/dist` 为 gitignored。 |
| 7. 旧 e2e 断言更新与回放 | **UX9 相关断言全部实测通过；官方单进程全量在基线 PC 文案处首败即停（83 PASS / 1 failed），非 UX9 基线存量失配已逐项定位、未删未放宽** | 详见 45.5：13 个 `e2e/*.mjs` 修改（9 个 UX9 口径更新 + 4 个纯基线历史失配修正，另 `verify.mjs`/`dist04` 兼含两类），全部保持或加强断言强度。在**真实 PG + Redis + 真实 `shop-api` + 真实 Chrome** 下完成两次全新干净库官方 `npm run test:e2e` 与逐模块/定向补测：UX9 改动涉及的核心 M1–M4、`user02`(25/25)、`cart11`(23/23)、`customer-service`(6/6)、`category01`(8/8)、`quickfix`(8/8)、`dist04` 绑定与小程序段（完整函数 17 项 pass）、`marketing10` 弹窗原样段、`decoration06` 403 `TERMS_NOT_ACCEPTED` 原样段全部通过；未全过项全部落在本批零改动的 PC `admin-web` 基线断言漂移（`admin-web` 与 `299a4c4` 完全一致）。 |

### 45.4 分级缺陷清单（P0=0，P1=0；P2×2，P3×3）

1. **P2-1｜全 0 库存商品规格弹层入口与设计 §3.5 不一致（交互偏差，无超卖）**
   - 位置：`miniprogram/pages/detail/detail.ts:168-171`（`onOpenSheet` 在 `bottomSoldOut` 直接 return）、`detail.ts` `onBuyNow`（约 L286–288，`bottomSoldOut` 直接 return）、`detail.ts:173-177`（`add-cart-btn` 仅 toast）。
   - 现象与证据：全 0 库存商品点规格行 `select-row` 不打开规格弹层；点底部「立即购买」`buy-now-btn` 静默无反应（无任何 toast/弹层）；点加购按钮只 toast「商品已售罄或已下架，无法加入购物车」。设计稿 v2 §3.5（文档行 434 附近）要求全 0 库存也先打开规格弹层展示 0 库存原因。实测服务端购物车 **0 写入**、不跳结算，底部按钮 `aria-disabled`/`soldout` 与「库存 0 件」琥珀展示正确（浏览器探针与 M4 e2e 已证无超卖）。
   - 复现：打开任一 `stock_total=0` 在售商品详情（或探针夹具 `stockFixtures.stock0.id`），分别点击规格行、`buy-now-btn`、`add-cart-btn`。
   - 建议：合并前或由 01 决定是否随小版本修：全 0 库存点击规格行/购买入口改为打开规格弹层（弹层内确认/购买按钮禁用并展示 `sheet-sold-alert`），`onBuyNow` 售罄分支补 toast 提示。若 01 接受当前交互，需同步修订设计 §3.5 文字。
2. **P2-2｜超库存加号提示载体为 toast 而非设计 §3.4 弹层内琥珀提示条（文案一致，无超卖）**
   - 位置：`miniprogram/pages/detail/detail.ts:195-209`（`onSheetPlusQty` L202–208 调 `wx.showToast`）。
   - 现象与证据：低库存（如库存 3 已选 3）再点 `sheet-qty-plus`，数量严格保持 3，提示文案「库存不足，最多可购 3 件」与设计 §3.4 完全一致，但以 `wx.showToast` 呈现；弹层内琥珀条 `sheet-sold-alert` 仅在 0 库存/选中规格售罄组合出现，超上限时不显示该琥珀条。浏览器探针实测文案一致、无超卖。
   - 建议：产品/前端确认以 toast 为准（改设计文档）或在弹层内补内联琥珀提示；不阻断合并。
3. **P3-1｜登录页回退 logo 外盒 90×90（设计 88×88 外沿差 1px）**
   - 位置：`miniprogram/pages/login/index.wxss:54-60`：`.login-logo-fallback` 宽/高 88px 且 `border:1px` 未设 `box-sizing:border-box`，外盒 rect 实测 90×90。三种回退态登录功能均实测通过。建议补 `box-sizing:border-box`。
4. **P3-2｜后台店铺电话提示文案滞后（`admin-web` 非本批改动）**
   - 位置：`admin-web/src/views/DecorationShopView.vue:226` `shop-phone-hint` 仍写「展示在小程序商品详情与店铺页，点击直接拨号」，而 v2 商品详情已移除客服入口；店铺页与「我的」/登录禁用态仍保留客服拨号。建议后续 PC 文案批次顺手改为「展示在小程序店铺页等位置」。
5. **P3-3｜详情主价格区间排版省略第二个 `¥`（金额数值准确）**
   - 位置：`miniprogram/pages/detail/detail.wxml:49` `<text class="mprice-cur">¥</text>{{summary.priceValue}}` 配 `miniprogram/pages/detail/spec.ts:178` `priceValue = priceRangeText.replace(/¥/g,'')`（开发单测 `ux9a.test.ts:682` 显式锁定 `'89.00–129.00'`）。当接口 `price_display` 为 `¥89.00–¥129.00` 时页面显示 `¥89.00–129.00`，起止金额数值与接口完全一致，仅区间右端省略 `¥`（设计线框 §3 画的是单价 `¥169`）。e2e `verify.mjs:1124` 已改为断言 `detail-price` 文本精确等于 `'¥' + price_display.replace(/¥/g,'')`（比原整页模糊 includes 更严格）。建议产品确认区间展示样式，若需双 `¥` 只需调整 `priceValue` 与对应单测。

### 45.5 e2e 断言更新明细与真实回放矩阵

**A. 仓库内 e2e 更新明细（13 个 `e2e/*.mjs`，共 +389/−164；业务代码零改动；全部等强度或加强）**

UX9 口径更新（9 个文件）：
- `e2e/user02-verify.mjs`：单协议 `agree-hit`/`aria-checked` 双向切换、唯一 `login-phone-btn`、`aria-disabled` 未勾选拦截与协议高亮、协议 `open-type` 查看不勾选、403 `TERMS_NOT_ACCEPTED` 重同意、已绑手机号免手机号/未绑需手机号口径与后端会话核对。
- `e2e/decoration06-verify.mjs`：403 `TERMS_NOT_ACCEPTED` 改断言新提示槽 `login-error`「协议已更新，请重新阅读并同意」+ 取消勾选拦截 + `login-terms-guide` 移除负向 + 重勾选后真实登录成功；显式复位 `#mock-phone-mode='ok'`。
- `e2e/marketing10-verify.mjs`：`popup-ad-title` 负向（确认标题已移除）+ `popup-ad-modal[data-ad-id]` 精确等于当前生效广告 id + `popup-ad-image` `src` 精确等于 `activeAd.image_url`。
- `e2e/cart11-verify.mjs`：`detail-add-success`/角标改负向，改为 `spec-sheet` detached + `#mp-toast`「已加入购物车」/「库存仅剩 8 件」+ 服务端购物车 `qty` 精确断言；详情三图标负向并改走真实路由进购物车；`sheet-confirm-btn` 负向 + `sheet-add-cart-btn`/`sheet-buy-now-btn` 安全区双按钮；超上限文案改「库存不足，最多可购 8 件」；CART-N-11 合并为勾选协议 + 手机号快捷登录后回购物车。
- `e2e/dist04-verify.mjs`：`product-dist-banner` 负向 + 捕获真实 `/mp/distribution/bind` 响应断言 `bound`/`already_bound`/`reason` 与自绑 `SELF_BIND` 400；另将 L441 非超管 403 断言改 `forbidden-card[data-permission]`（见下方基线项）。
- `e2e/quickfix-verify.mjs`：详情三图标负向 + 改走首页 `home-shop-header` 真实入口进店铺页与空态验证。
- `e2e/customer-service-verify.mjs`：详情客服入口移除负向；保留店铺页、「我的」禁用态、登录禁用态 **3 个存活入口**分别验证正常拨号、无电话、503、断网提示且各场景提示文案集合 `Set.size===1`（入口数不减少、判定不放宽）；禁用态探测前补 `localStorage` 测试 token 防路由守卫跳走。
- `e2e/category01-verify.mjs`：销量排序断言后端 `sales_desc` 实排与页面卡片名称顺序完全一致、`cat-sales-note` 负向、`cat-card-sales-*` 匹配 `近 30 天售出 N 件` 正则、切价格排序后销量文案隐藏。
- `e2e/verify.mjs`：M2 销量改断言点击后 `.mcard` ID 数组与后端 `/mp/products?sort=sales_desc` 20 个 ID **完全相等**、`card-sales-*` 文案正则与激活箭头，切回综合也等 ID 序列与后端 `comprehensive` 一致（修复了首版只等 class 导致读旧卡片的测试脚本竞态）；M3/M4 改断言弹层 `sheet-stock`「库存 N 件」、`.mval.is-active` 选中态、双主按钮禁用/启用与 `sheet-add-cart-btn` 入车；L1124 改 `detail-price` 精确文本断言（见 P3-3）。

非 UX9 的基线历史失配修正（根因均在基线 `admin-web` / Windows 路径，`admin-web` 与 `299a4c4` 逐字节一致；05 仅修测试脚本对齐现行基线或消除假通过，未放宽安全/权限判定）：
- `sessionStorage` → `localStorage`：`admin-web/src/stores/session.ts:36-48` 已将令牌唯一存于 `localStorage` 并清空 `sessionStorage`。将 `verify.mjs`、`analytics07`、`order03`、`product-list-independent`、`self-reset`、`user02`、`dist04` 等涉及写入/读取后台 token 的位置对齐 `localStorage`；其中 `verify.mjs:751` 与 `self-reset-verify.mjs` 原 `sessionStorage` 取值得 `null`（前者导致 401，后者出现 `null===null` **假通过**），改读 `localStorage` 后真实校验令牌值（`self-reset` 随后 9/9 真实通过）。
- 非超管 403 选择器：`0b3e7f9`（2027-01-01 PC 整改）将 `forbidden-perm` 收进 `ForbiddenView.vue:65` 的 `<details v-if="session.isSuperAdmin">`（非超管不渲染），改断言 `forbidden-card` 的 `data-permission` 精确为期望权限码 + 文本含 `403` + 非超管 `forbidden-tech-details` 为 0（不放宽权限隔离，仅改用非超管可见且带权限码属性的节点；注意 `ForbiddenView.vue` 无 query 时 `data-permission` 默认回退 `'product:write'`，涉及无 query 直达 403 处仍需结合权限码/403 文本核对）。
- 已支付取消文案：`order03-verify.mjs:334` 原断言含 `08 release`（`0b3e7f9` 已去除研发内部编号），改为精确断言「原路退款」「库存不回补」且**负向断言不含 `08 release`**（等强度保留资金与库存业务约束）。`order03` 后续 L732 非超管 `forbidden-perm` 属同类 `0b3e7f9` 基线漂移，位于非 UX9 的 PC 取消订单段，05 **未代为改动**以控制 diff 范围，如实记为未全过。
- 素材单选标记：`AssetPickerDialog.vue:514` 仅在多选模式渲染 `.as-order-badge`，单选用 `.as-seldot`。`verify.mjs` `pickAssetsInOpenPicker` 改为单选严格断言 `.as-seldot` 存在且角标数为 0、多选仍严格断言角标 1..N 顺序。
- Windows ESM 路径：`verify.mjs` 与 `analytics07-verify.mjs` 的 `ROOT` 由 `new URL(import.meta.url).pathname`（Windows 拼出 `C:\C:\...`）改为 `fileURLToPath(import.meta.url)`（跨平台等价且修 Windows 本机路径解析）。

**B. 真实回放结果（全部连接真实 PG `ux9_qa_live` + Redis + `shop-api`，真实 Chrome）**

1. 官方全新干净库 `npm run test:e2e`（即 `node e2e/verify.mjs` 顺序首败即停）：
   - 第 1 次（`full-clean-1`，`$logs\e2e-official-full-clean-1.out.log`）：**50 PASS** 后停在 `verify.mjs:1124`（区间价第二个 `¥`，随后已按 P3-3 精确口径更新断言并复跑通过）。
   - 第 2 次（`full-clean-2`，先 `rebuild-fresh-e2e.ps1` 重建全新干净库再跑官方 `npm run test:e2e`，`$logs\e2e-official-full-clean-2.out.log`/`.err.log` 与 `wt\ux9-qa\artifacts\e2e-results.json`）：**passed=83，failed=1**，`user02` 25 项全过，核心段 **54 个非 `[XX]` 项全部 PASS**（含 M1 分类、M2 搜索/价格/新销量排序实排与「近 30 天售出 N 件」/分页失败重试/空态/骨架/首屏失败恢复、联调入库与 08 库存台账一致、M3/M4 新弹层断言）；随后在 `[03]` 通过 4 项（A1 列表 2 项、A2 详情、A3 发货）后停于 `order03-verify.mjs:334`「已支付取消弹层必须说明不回补库存」（因该行仍要求旧文案含 `08 release`；05 已在该行之后补「原路退款」「库存不回补」断言，Pass A 中推进至 15 PASS 时该段 L334 已通过，后续停在 L732 非超管 `forbidden-perm`）。
2. 外部逐模块不中断回放与定向原样段补测（外部脚本在 `$tools`，仓库内模块文件原样 import；仅 `runQuickFixE2e`/`runDecoration06` Pass B 因 PC `card-title` 14px 不在旧 `auditVisual` 白名单而在**外部运行器副本**中仅跳过非 `#mp-screen` 的 PC `auditVisual`，小程序 `#mp-screen` 严格 `auditVisual` 一律未跳过；`dist04` 另以外部驱动把 2 个纯 PC 块执行结果单独记录后继续跑完后续小程序段）：

| 模块 / 段 | 结果 | 说明与失败点归属（详见 `$logs\module-summary-*.json` 与各 targeted JSON） |
| --- | --- | --- |
| `verify.mjs` 核心段（M1–M4 + PC 核心 54 项） | **全过**（官方干净库实测） | 见上 `full-clean-2` |
| `user02` | **25/25 全过**（官方干净库实测） | 含全部新登录口径与 403/401 权限隔离 |
| `cart11` | **23/23 全过**（Pass A `ok=true`） | 覆盖全部购物车/弹层/登录合并 e2e 更新；mod-sweep-1 首跑曾因脏库状态超时 3 pass 后失败，干净态 Pass A 全过 |
| `customer-service` | **6/6 全过**（Pass A `ok=true`） | 覆盖 3 存活入口 + 详情入口移除负向；mod-sweep-1 首跑失败系前序模块累积状态导致 `mine-contact-service` 未按预期出现，干净态全过 |
| `category01` | **8/8 全过** | 含销量 `sales_desc` 实排与「近 30 天售出 N 件」断言 |
| `quickfix` | **8/8 全过**（Pass B `ok=true`，外部副本隔离 PC 14px `auditVisual`） | 小程序 `#mp-screen` 视觉检查未跳过；默认 `auditVisual` 下停在 PC `card-title` 14px（基线字号白名单不含 14px） |
| `dist04` | 定向完整函数 **17 PASS**（`dist04-targeted-result.json` `ok=true`）；Pass A 10 PASS | 含我们改写的 `SELF_BIND`/bind 响应断言与 L441 `forbidden-card` 断言；外部记录的 2 个 PC 块中「提现刷新失败 UI」也通过，仅「PC 内部状态页 `dist-states-page`」超时失败（PC 内部验收路由基线） |
| `marketing10` 弹窗广告段 | **通过**（`popup-targeted-result.json` `ok=true`，2 PASS 含严格 `auditVisual`） | 原样保留更新后的弹窗断言；整模块在 `marketing10:227` PC 营销页签数 `===9` 处停（基线 PC 页签数漂移，非弹窗广告），另 `marketing10` L814 素材 `ref_count` UI 断言位于未在定向脚本执行的 PC 建广告段，如实记未单独回放该 UI 行（核心 `verify.mjs` 与后端接口素材引用已在官方核心段验证） |
| `decoration06` 403 `TERMS_NOT_ACCEPTED` 段 | **通过**（`login403-targeted-result.json` `ok=true`，原样段 16 条 `assert` 全过） | 整模块在 Pass B 推进 4 PASS 后停在 PC 微页面满 20 页 `PAGE_LIMIT` UI 文案（PC 装修后台基线） |
| 非 UX9 顺带全过模块 | `self-reset` **9/9**、`payquery` **7/7**、`tabbar-fixed` **5/5** | 均 `ok=true` |
| 其余基线 PC 模块未全过项（05 未为其放宽断言） | `order03`（15 PASS 后停 L732 `forbidden-perm`）、`analytics07`（12 PASS 后停「下载成功未提示签名有效期」，后续还有内部状态页路由）、`platform09`（环境变量来源徽标期望「环境变量」实测「未配置」，因隔离后端未配真实 `WECHAT_*` env）、`navRedesign`（一级菜单顺序断言含旧「功能导航」，现行菜单无此项）、`navCart`（PC `card-title` 14px `auditVisual`）、`tags12`（面包屑期望 `用户 › 用户标签` 实测 `用户管理 › 用户标签`）、`productBatch`（批量失败文案期望 `code=` 实测现行「失败\n商品不存在」格式）、`widthLayout`（1440/1080 下侧栏底部资料区 `nowrap` `scrollWidth 199 > clientWidth 156` 截断）、`product-list-independent`（PC `card-title` 14px `auditVisual`） | 上述失败点全部位于本批零改动的 `admin-web` 页面/路由/样式或本地环境变量配置，与 UX9 小程序四块改造及销量排序接口无关；按「不改非必要断言、不放宽标准」原则保留原状并如实登记 |

### 45.6 未测项、模拟边界与证据位置
- **未测 / 模拟边界（须区分目标与实测）**：
  1. **未在微信开发者工具 IDE 模拟器、上传编译或真机上运行**：小程序行为核对均在 `preview` 375 浏览器预览壳 + 真实 Chrome 中完成。preview 壳未桥接 `<img>` 的 `bindload`/`binderror` 与 `catchtouchmove`：本次图片加载成功/失败与重试通过**外部自桥派发原生 load/error 事件并复用节点**触发页面真实 `onPopupImageLoad`/`onPopupImageError`/`onBrandLogoError` 逻辑验证（业务源码未改）；`catchtouchmove="onNoop"` 已做 `index.wxml:151` 静态核对，未做真机滑动手势穿透测试。preview 对布尔 `false` 的 `aria-*` 属性不写入 DOM，相关断言用 `!== 'true'`（浏览器真实 `aria-disabled="true"` 已精确断言）。
  2. 微信登录/手机号授权使用后端 `WECHAT_ADAPTER=mock`（`mock-login:`/`mock-phone:` code 由后端真实校验签名/时效/一次性消费并走真实建号登录流程）；支付回调使用本地构造的合法 v3 模拟回调经真实 `/mp/payments/wechat/notify` 验签入账（非真实微信商户扣款与真机支付）。
  3. OSS 上传走本地 PostObject HTTP 兼容替身（后端真实做 `head_object` 与 PNG 魔数/尺寸/比例校验，替身本身不校验 OSS 签名）；未做生产 OSS/CDN 验证。
  4. 未做并发压测/热点库存竞争压测（本批 `mp.rs` 排序只读查询，未改下单/库存扣减写路径），未跑 Linux CI；`sales_30d` 统计 SQL 的线上大数据量执行计划与索引耗时未做压测基准（当前 `sales_30d` 走近 30 天支付订单聚合，建议在订单量上生产前由 08 评估 `(paid_at, status)` 或订单明细索引覆盖情况）。
  5. 合入目标若为 `local/develop`（`7e16588`，含 11 个额外库存提交），05 仅做了 `git merge-tree` 零冲突预检，未在 `7e16588 + 本批` 合并态上重跑全量测试；官方 `npm run test:e2e` 单进程全流程未能一次跑到最后（在基线 `order03:334` 旧 `08 release` 文案处首败即停，后续模块以不中断回放器与定向原样段补齐证据）。
- **证据位置**：
  - 仓库内：`wt\ux9-qa\QUALITY.md` 本节；`wt\ux9-qa\artifacts\e2e-results.json`（`full-clean-2` 官方结果 `passed=83, failed=1`）；13 个 `e2e/*.mjs` 改动见 `qa/ux9-accept` 本地 QA 提交 diff。
  - 仓库外（不随 git 提交，供复核）：`C:\My_Project_Leo\TraeStage3\wt\ux9-qa-logs\` 下 `rust-summary.txt`、`rust-it.log`、`rust-infra-lib.log`、`rust-clippy.log`、`fe-typecheck.log`、`fe-lint-final.log`、`fe-mp-vitest.log`、`fe-root-vitest.log`、`fe-mp-build.log`、`backend-sort-probe.json`、`browser-login-popup.json`、`browser-detail-sort.json`、`shots\*.png`、`e2e-official-full-clean-1.out.log`、`e2e-official-full-clean-2.out.log/.err.log`、`module-summary-*.json`、`login403-targeted-result.json`、`dist04-targeted-result.json`、`popup-targeted-result.json`；外部探针/回放脚本在 `C:\My_Project_Leo\TraeStage3\wt\ux9-qa-tools\`。
