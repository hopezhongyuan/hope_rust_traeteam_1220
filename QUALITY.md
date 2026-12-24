# HOPE 商城 · 质量与验证记录

> 本页记录本地自检与断言覆盖情况。**自检不等于验收**；独立复核与验收由质量负责人完成。
>
> **独立验收结论（2026-12-24，详见第 9 节；D1–D4 整改复验见 9.9）**：08 库存后端 §8 全量通过；05 素材后端经 `e95e35b` 整改复验后 §8 31/31 通过，**本轮 05 后端可判通过**；08 库存前端分支 `trae/agent-bca3838626c157e1`（`4d6b266`）**可合入 main**（与含 `e95e35b` 的 main 无冲突）。未测项见 9.5，均不写成通过。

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
| 测试 | `cargo test --workspace` | 133 项通过（11 单元 + 122 集成），0 失败 |

05 新增测试：`crates/api/tests/asset_tests.rs` 34 项、`crates/api/tests/asset_gateway_tests.rs` 6 项、domain 单元 3 项、infra OSS 单元 2 项。

远端 CI：实现提交 `d87d066` 已推送 `main`，[run 51603046384](https://github.com/hopezhongyuan/hope_rust_traeteam_1220/actions/runs/51603046384) `success`（Format / Clippy / Migration forward / Test 全绿；PostgreSQL 17 service）。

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
| ASSET-E-12 | 覆盖 | `asset_e_12_batch_over_20_rejected_whole_batch`：21 张 → 400 `BATCH_LIMIT`，整批不建任务；20 张边界成功返回 20 张凭据 |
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

## 8.4 未覆盖项汇总与原因（05）

1. **05 前端页面与交互**：素材中心网格/列表、上传队列进度与失败重试、预览/重命名/移动/删除二次确认弹层、选择器弹窗置灰与 403 页均属前端任务（04 负责 `admin-web/`）；本次仅实现后端接口与数据层，未改前端目录。
2. **06 装修 / 10 营销真实调用**：06、10 模块未实现；N-03 以 01 商品轮播同契约覆盖多图引用与顺序/解除，06 装修页轮播、10 广告/社区图片保存时的引用登记联调待后续。
3. **真实 OSS Bucket 联通**：`RealOssGateway` 实现 V1 签名与 HEAD/GET Range/DELETE，但本地无真实 OSS 凭证；全部断言通过显式 `FakeOss` 测试替身验证，真实 Bucket 直传、对象读取与清理未实测。
4. **09 鉴权与操作日志持久化**：权限点、超管与内部接口凭证仍通过 `x-operator-id`/`x-permissions` 请求头适配；操作日志仍为 `TracingOperationLogGateway`/测试 `FakeOperationLog`，未落 09 持久化表；失败操作日志为 `OperationLogGateway` 条目 + `tracing::warn!`。
5. **Redis 缓存/限流**：上传并发上限使用 PostgreSQL `upload_task` pending 记录（15 分钟凭据有效期）判定，未接入 Redis；多实例部署下依赖数据库行一致性，足够防超限但非 Redis 计数。
6. **01 引用与主事务跨连接**：01 与 05 同库但 `AssetGateway` 为独立事务；引用同步本身原子，01 主事务提交/初始入库失败时通过反向 `sync_references` 补偿回滚；极端进程崩溃窗口未做异步对账（无 09 日志/对账任务）。
7. **清理入口与恢复**：恢复接口固定 404 `ASSET_RESTORE_DISABLED`；清理仅提供超管后端接口（无前端入口），未验证 30 天定时任务（本期不提供定时清理）。
8. **边界**：1224 / 1221 仓库未触碰；冻结文档 `docs/product/` 未修改；`admin-web/` 未修改；08 已有库存实现未改动（除共享 `ErrorKind` 新增 413/415/429 映射与 01 引用同步补偿外）。

---

# 9. 05 素材与 08 库存独立质量验收（2026-12-24）

> 角色：05 独立质量与安全。方式：只读复核，未修改业务代码；自建 PostgreSQL 与真实服务进程，按断言逐条打真实接口并直查数据库。以下结论为独立实测，不采信自检结论；未测项单独列于 9.5，不写成通过。
>
> 版本：初验 `main` `2194fb4`（05 实现 `d87d066` / 08 实现 `2a9fccf`）；D1–D4 整改后复验 `main` `e95e35b`（文档 `a7a9c2c`，见 9.9）。

## 9.1 总结论

| 范围 | 版本核对 | 结论 |
| --- | --- | --- |
| 08 库存后端 | `main` `2a9fccf`（文档 `670b87a`）；复验 `e95e35b`（D4 修复），规格 v0.4（15 正常 / 21 异常） | **通过**：§8 共 36 条断言独立实测全部通过；初验缺陷 D4 已于 `e95e35b` 修复并复验关闭（9.9）；未测项见 9.5 |
| 05 素材后端 | `main` `d87d066`（文档 `2194fb4`）；复验 `e95e35b`（D1/D2/D3 修复），规格 v0.3（12 正常 / 19 异常） | **通过（本轮 05 后端验收范围）**：初验 §8 30/31（ASSET-E-17 失败、D2 高缺陷）；`e95e35b` 整改后复验 D1/D2/D3 全部通过、§8 31/31；未测项见 9.5 |
| 01 网关接线 | `main` `a7a9c2c`（含 `e95e35b`） | **通过**：01 默认路径为真实 `SqlInventoryGateway` / `SqlAssetGateway`，未联通桩不在生产路径；实测 01 商品/分类落真实 08/05 表 |
| 08 前端分支 | `origin/trae/agent-bca3838626c157e1` `4d6b266`，只读检出 `/tmp/fe08` | **可合入 main**（意见与条件见 9.7；仅 `admin-web/`，与含 `e95e35b` 的 main 无冲突，类型检查/构建/单测/1440 浏览器实测通过） |

- 阻断项排序与当前状态见 9.8：D1–D4 已于 `e95e35b` 整改并经 9.9 独立复验关闭，**本轮无未关闭阻断项；05 后端可判通过（限本轮范围）**。
- 本轮未做性能压测、未连接真实 OSS Bucket（按要求另行批准）；未改业务代码，仅更新本文件。

## 9.2 独立实测环境与证据

- 数据库：本机独立 PostgreSQL 17.12（`hope_qa`、`hope_qa_b`、`hope_qa_mig`）；应用从 `main` 当前代码构建 `target/debug/shop-api`。
- 真实 HTTP 双实例（均独立连接各自库）：
  - A：`127.0.0.1:18090`（`hope_qa`），启动时清除全部 OSS 环境变量 → 验证 08 全量断言、01↔08 真实网关、OSS 未配置 503。
  - B：`127.0.0.1:18091`（`hope_qa_b`），配置本地 OSS HTTP 边界替身（仅实现 HEAD/GET Range/DELETE，用于验证服务端契约）→ 验证 05 全量断言、01↔05 真实网关、超管清理。真实 OSS 未连接。
- 方法：逐条真实接口调用 + 直查表/行（余额、流水、幂等键、锁表、引用、上传任务、软删/清理）；并发使用线程屏障同时发起真实请求；权限缺失用真实请求头调用并对比表计数。既有测试可运行并已全量复跑，但不作为独立通过的唯一依据。
- 独立证据（共享目录，非交付物）：
  - `/home/trae/qa05-08-evidence/inventory_probe.log`、`inventory_report.json`：68 PASS / 0 FAIL / 2 INFO
  - `/home/trae/qa05-08-evidence/asset_probe.log`、`asset_report.json`：43 PASS / 2 FAIL（2 FAIL 均为 ASSET-E-17 并发/批量）
  - `/home/trae/qa05-08-evidence/dim_spoof_probe.log`：真实 100×100 PNG 伪造为 1200×1200 的复现
  - `/home/trae/qa05-08-evidence/supplemental_probe.log`：同一入库单并发提交、N-08 两处引用来源补测
  - `/home/trae/qa05-08-evidence/qa_frontend.mjs`、`frontend_probe.log`、`frontend_report.json`、`fe08-screens/01..21-*.png`（1440×1000 截图）
  - `/home/trae/qa05-08-evidence/shop-api-a.log`、`shop-api-b.log`、`vite-fe08.log`
  - 整改复验（`e95e35b`）：`/home/trae/qa05-08-evidence/reverify_probe.log`、`reverify_report.json`（31 PASS / 0 FAIL）、`reverify-api-a.log`、`reverify-api-b.log`
  - 说明：`frontend_report.json` 中 `FE-CONSOLE-ERRORS` 一项为脚本将预期的 409 与故障注入的 500 资源日志计为 console error；`FE-PAGE-ERRORS` 为空，业务 24 项均 PASS；另补测真实 API 403 跳转 403 页通过（`21-forbidden-api403.png`）。
- 独立必跑检查：
  - `cargo fmt --all -- --check`：通过（exit 0）
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（exit 0）
  - `cargo run --bin migrate`（全新库）：通过，20 张业务表
  - `cargo test --workspace`：133 passed / 0 failed
  - 迁移回退/重放独立 psql 验证：20 表 → 05/08 down 后剩 6 张 01 表 → 重新 up 后 20 表，通过
  - 前端分支：`vue-tsc --noEmit` 通过；`vite build` 通过；`vitest run` 24 passed / 0 failed；Playwright 1440×1000 浏览器实测 24 项通过

## 9.3 通过（按断言编号与证据）

### 9.3.1 08 库存后端（§8 全部 36 条通过）

| 断言编号 | 独立证据（真实接口 + 直查库） |
| --- | --- |
| INV-N-01 | 入库100：`balance=(100,0)`、可用100、流水 `in +100 0→100`、单号 `RK20261224001`；台账字段齐全 |
| INV-N-02 | 出库30：`balance=(70,0)`、流水 `out -30 100→70`；单号 `CK20261224001` |
| INV-N-03 | 快照70录入实盘65→差异-5；提交后 `balance=(65,0)`、`loss -5 70→65`；PATCH/DELETE 均 409 `DOC_NOT_DRAFT` |
| INV-N-04 | 在库70锁定20→可用50；出库51 返回 409 `INSUFFICIENT_STOCK` 附 available=50/requested=51；锁定100出库1 返回可用0 |
| INV-N-05 | 可用8命中 `stock_status=low_stock` 且 `low_stock=true`；阈值常量10 |
| INV-N-06 | 未建余额行与可用0均命中 `zero_stock`；台账返回零库存行 |
| INV-N-07 | 造 1,284 个 SKU：keyword/SPU 筛选 `total=1284`，20/50 分页条数与 `has_more` 正确，SKU 精确搜索 1 条；分类筛选由既有测试通过 |
| INV-N-08 | 流水类型/数量/前后值/单据号/操作人 `admin:201`/时间齐全；0→100→70 连续；台账流水页显示 RK |
| INV-N-09 | 锁库20：响应与表均为在库100/锁定20/可用80，重复调用同 `ledger_id`、1 条 lock 流水 |
| INV-N-10 | 扣减20：在库80/锁定0/可用80，`deduct -20`，重复调用同结果、仅 1 条流水 |
| INV-N-11 | 释放20：在库80/锁定0/可用80，`unlock -20`，重复3次同结果、仅 1 条流水 |
| INV-N-12 | 差异0提交：单据 submitted，余额不变，无 gain/loss 流水 |
| INV-N-13 | `RK/CK/PD` + `YYYYMMDD` + 001/002 同日连续；草稿删除不复用由既有测试 `inv_n_13` 通过 |
| INV-N-14 | 锁库后等待 1.2s 未被 08 自动释放；调用方 release 后恢复且幂等（03 真实超时链路未实现，见 9.5） |
| INV-N-15 | 商品初始12/8 → 1 张 `source_type=initial/source_id=商品` 入库单（2 行）、2 条 `initial` 流水、余额12/8；第二 SKU 追加同一张单；01 详情读真实可用 `[8,12]` 且 01 表无库存列 |
| INV-E-01 | 可用70出库80：409 `INSUFFICIENT_STOCK` details 70/80，草稿保留，余额与流水不变 |
| INV-E-02 | 在库70并发两笔50：仅1笔200、1笔409，余额20，1条出库流水；另在库10并发15笔各出1：10成功/5失败，余额0，10条流水 |
| INV-E-03 | 直接 SQL 写 `on_hand=-1`、`locked>on_hand`、`locked=-1` 均被 `ck_inventory_*` 拒绝且余额不变；幂等键/单号唯一由既有测试通过 |
| INV-E-04 | 快照70期间出库5（当前65）：直接提交409 `SNAPSHOT_STALE` 且无流水；recalculate 后快照65/差异0/stale=false，提交200且无盈亏流水 |
| INV-E-05 | 入库单重复提交3次均200返回原单，余额100不变，in 流水仅1条 |
| INV-E-06 | 出库单重复提交3次均200原结果，余额70不变，out 流水仅1条 |
| INV-E-07 | 只读账号调用入库/出库/盘点/内部锁均403 `FORBIDDEN`；4 张业务表计数不变；失败日志仅 tracing（09 未测） |
| INV-E-08 | 出库 qty=0/-5/100000 与原因空/非法均400且 `field=qty/reason`，不落库 |
| INV-E-09 | 盘点实盘 -1 → 400 `field=actual_qty` |
| INV-E-10 | 快照10实盘20 → `gain +10 10→20`，余额20，备注落库 |
| INV-E-11 | 在库100锁定100出库1：409 `INSUFFICIENT_STOCK` available=0，锁定不变 |
| INV-E-12 | 同 SKU 已有草稿再建：409 `STOCKTAKE_DRAFT_EXISTS`，仅1张草稿/1条锁；并发6次仅1成功；删草稿释放锁 |
| INV-E-13 | 已提交入库/出库/盘点 PATCH/DELETE 均409 `DOC_NOT_DRAFT`，数据与余额不变 |
| INV-E-14 | 同一入库单并发提交2次均200且只入账1次；内部 lock/deduct/release 同键各并发8次均200、唯一 ledger、余额只变一次 |
| INV-E-15 | release 重复2/3次均返回原结果，锁定只减一次，unlock 流水1条 |
| INV-E-16 | 无 `x-operator-id` → 401；无 `inventory:read` → 403 且响应不含库存数据 |
| INV-E-17 | 31天入库/盘点草稿 GET → 404 `DOC_EXPIRED` 且行已删除、盘点锁释放；29天草稿仍可见 |
| INV-E-18 | 3年前流水查询 total=0 且 `retention_notice=仅保留近 2 年`；3年前已提交单据 GET → 404 `DOC_ARCHIVED` |
| INV-E-19 | 全盘草稿含已锁 SKU 时再建冲突409、仅1张草稿/1条锁；既有测试覆盖先全盘后单SKU，本轮覆盖对称场景与并发建草稿 |
| INV-E-20 | 同 `product_id+sku_id` 并发8次 initial-stock 5：全部200同 `ledger_id`，1单/1明细/1条 initial 流水，余额5；顺序重放同结果 |
| INV-E-21 | qty 0/1000 → 400 `INVALID_QTY`；不存在 SKU → 404；跨商品 SKU → 409 `SKU_PRODUCT_MISMATCH`；错误幂等键 → 409 `IDEMPOTENCY_CONFLICT`；均不建单不入账 |

### 9.3.2 05 素材后端（初验 30/31；`e95e35b` 整改后复验 31/31 通过）

| 断言编号 | 独立证据（真实接口 + 直查库；上传走本地 OSS 边界替身） |
| --- | --- |
| ASSET-N-01 | 分组「商品主图」上传 1240×1240/422195B jpg → 200，字段/字节/尺寸/ref_count=0/mime=jpg 正确，分组计数1、列表1条、上传任务 success+asset_id |
| ASSET-N-02 | 01 商品保存主图 → 素材 ref_count=1，来源 `product/spu/main_image`；分类图 → 来源 `category/category/image` |
| ASSET-N-03 | 01 商品保存主图+2张轮播 → 3 素材各 ref_count=1（`main_image`/`image_0`/`image_1`）；删商品后均归0；多选顺序回填通过（06装修未实现，见 9.5） |
| ASSET-N-04 | 重命名为「首页主图-01」→ 200，名称更新，url/object_key/尺寸/引用数不变；tracing 操作日志记录新旧名称 |
| ASSET-N-05 | 3 张批量移动 → moved=3，库内 group_id 全更新，分组计数迁移，已有引用保持1 |
| ASSET-N-06 | 空分组删除 → 200，列表不再出现，写日志 |
| ASSET-N-07 | 软删后默认列表不可见、`deleted=true` 可见，`deleted_by`/`deleted_at` 落库，分组计数减1 |
| ASSET-N-08 | 详情展示2处引用（product/SPU-7001/main_image 与 decoration/PAGE-7002/banner），ref_count=2，来源齐全（补测） |
| ASSET-N-09 | `keyword=banner&ext=jpg&width=1200&height=600` 仅命中 2 条；`ext=jpeg` 归一为 jpg 命中 2 条 |
| ASSET-N-10 | 对象缺失失败任务 `failed/ASSET_OBJECT_MISSING`；补传对象后同幂等键重试复用同 object_key 并成功，仅1条素材，重放返回同 ID |
| ASSET-N-11 | 两张同名 `banner.jpg` 生成两条独立记录，引用互不影响（1/0） |
| ASSET-N-12 | 软删20天：记录/URL/deleted_at 可追溯；默认列表与选择器不可见；原图对象保留至清理时被删（模拟 OSS；真实 OSS URL 未测） |
| ASSET-E-01 | 6.2MB → 413 `ASSET_TOO_LARGE`，不建任务/素材 |
| ASSET-E-02 | `a.gif` → 415 `ASSET_TYPE_UNSUPPORTED`，不建任务 |
| ASSET-E-03 | 凭据阶段 MIME 与扩展名不一致 → 415 `ASSET_MIME_MISMATCH`；完成阶段 `a.jpg` 实为 GIF 字节 → 415，任务 `failed/ASSET_MIME_MISMATCH`，0 素材 |
| ASSET-E-04 | 被引用删除 → 409 `ASSET_IN_USE` 返回 `references` 与来源；商品主图引用同样阻止；素材仍 active |
| ASSET-E-05 | 含3张素材分组删除 → 409 `GROUP_NOT_EMPTY`（details asset_count=3），分组保留 |
| ASSET-E-06 | 软删素材不出现在选择器；`selected_ids` 直选 → 409 `ASSET_DELETED` |
| ASSET-E-07 | 只读账号 12 个写接口全部403（含删除），4张表计数不变、名称未改；失败操作日志仅 tracing（09 未测） |
| ASSET-E-08 | 无 `asset:upload` 调上传凭据/批量凭据/完成回调均403，不返回凭证，不建任务/素材 |
| ASSET-E-09 | 商品保存引用已软删素材 → 409 `ASSET_DELETED`，商品未落库、无悬空引用；内部登记同样409 |
| ASSET-E-10 | 同名分组 → 409 `GROUP_NAME_DUPLICATE` |
| ASSET-E-11 | 分组空名/21字 → 400 `GROUP_NAME_INVALID`（field=name），新建与重命名一致 |
| ASSET-E-12 | 初验：21张批量 → 400 `BATCH_LIMIT` 且0任务；20张批量原为200绕过（D1）。`e95e35b` 复验：21张仍400；20张在剩余额度不足时 → 429 `UPLOAD_CONCURRENCY_LIMIT`（remaining=3/requested=20，0任务）；剩余额度内批量3张 → 200 返回3张（9.9） |
| ASSET-E-13 | 400×400 png 允许入库并返回/持久 `size_warning=最短边建议 ≥600px` |
| ASSET-E-14 | limit=1 且已选1：`limit_reached=true`、其余 `selectable=false`、原因「已达上限」；`selected_ids` 超上限 → 400 `SELECTION_LIMIT` |
| ASSET-E-15 | 商品+装修2处引用 2→1→0 后可删除；分类软删后引用归0；商品删除后3张图引用归0 |
| ASSET-E-16 | PATCH 传 `url`/`replace_url`/`object_key` 均400 `ASSET_REPLACE_UNSUPPORTED`，原 url/object_key/ref_count 不变 |
| ASSET-E-17 | 初验失败（D1）；`e95e35b` 复验**通过**：3组×并发10单张均 200×3 / 429×7 / pending=3；顺序第4个429；批量20按剩余额度429（remaining=3/requested=20，0任务）；剩1额度并发批量2+单张1仅1成功；完成1张释放额度。证据 `reverify_probe.log` / 9.9 |
| ASSET-E-18 | 软删10天调恢复 → 404 `ASSET_RESTORE_DISABLED`，仍 deleted |
| ASSET-E-19 | 普通 manage 清理 → 403 `SUPER_ADMIN_REQUIRED` 记录保留；软删20天超管 → 409 `PURGE_NOT_DUE`；31天超管 → 200，行删除且模拟 OSS 对象已删；未配置 OSS 超管清理 → 503 且记录保留 |

### 9.3.3 指定验证点对照

| 验证点 | 结果 | 证据 |
| --- | --- | --- |
| 库存并发抢最后库存不超卖 / 条件更新 / CHECK | 通过 | 最后1件并发2笔1成功1失败；在库10并发15笔10成功；在库5并发12锁1笔5成功；多行反序并发整单回滚；CHECK 直接拒绝（9.3.1） |
| 三个内部接口幂等键（lock/deduct/release） | 通过 | 顺序重放与并发8次同键均返回同一 `ledger_id`、仅1条流水；错误键409 `IDEMPOTENCY_CONFLICT`；缺内部权限403 |
| `release` 只用于待支付取消与超时 | 通过（08 契约边界） | 无锁单 release 409；已扣减后 release 409；08 不自动释放、重复释放幂等；03 订单状态判定不在 08（见 9.5） |
| 初始入库每商品一张单 | 通过 | 初始单2行明细/2条 initial 流水；并发8次同商品+SKU只加一次；第二SKU追加同单；三类异常400/404/409 |
| 出库超可用 409 | 通过 | 可用70出库80 → 409 details 70/80，整单不落库；多行任一行不足整单不落库 |
| 盘点快照差异与差异0不写流水 | 通过 | 差异过期直接提交409 `SNAPSHOT_STALE`；重算后差异0提交；0差异无 gain/loss 流水；盘盈 +10、盘亏 -5 流水正确 |
| 单人盘点草稿锁 | 通过 | 同 SKU 全盘/分类/单SKU 草稿冲突409；并发6次仅1成功；锁表1条；删除/提交/30天过期释放锁 |
| 素材引用只计有效引用 | 通过（D3 已复验关闭） | 商品/分类软删释放引用归0；解除引用2→1→0；登记幂等；`e95e35b` 复验分类换图/软删/新建主事务失败后引用回滚、无悬空引用（9.9） |
| 被引用素材删除 409 | 通过 | 内部引用与真实商品主图/分类图引用均409 `ASSET_IN_USE` 并返回来源 |
| 软删30天与超管清理 | 通过（模拟 OSS） | 20天可查/默认与选择器不可见/恢复404/清理409；31天超管200删行删对象；普通403；未配置OSS 503 |
| 单批 20 与并发 3 限流 | 通过（D1 已复验关闭） | 单批21整批400+0任务；`e95e35b` 复验：3组并发10单张均最多3成功/pending=3、批量20按剩余额度429、跨入口并发批量+单张仅1成功、完成1张释放额度（9.9） |
| OSS 未配置必须 503 不得假成功 | 通过 | 凭据/批量/完成回调/超管清理均503 `OSS_NOT_CONFIGURED`；无新任务/素材；pending任务保持 pending；清理记录保留 |
| 选择器顺序回填与上限 | 通过 | selected_ids 乱序→按选择顺序返回 asset_id/url；单选 limit 强制1；多选默认9；上限1其余置灰；超限400 |
| 不可替换 | 通过 | url/replace_url/object_key 均400 `ASSET_REPLACE_UNSUPPORTED`，原值不变 |
| 桩是否已真接 | 通过 | `shop-api.rs` 默认注入 `SqlInventoryGateway`/`SqlAssetGateway`；生产代码仅 `UnconnectedNotificationGateway`（02/09 范围外）；实测 01 创建商品初始库存写 08、保存主图/分类图写 05 |
| 权限码 `inventory:*` / `asset:*` 缺失 403 且不落库 | 通过 | 库存读/写/内部缺失均403且4表计数不变；素材12写+3读+2内部缺失均403且4表计数不变 |
| 08 前端（1440 五页/弹层/禁用与409/重算/403/四态） | 通过 | 见 9.3.4 与 9.7 |

### 9.3.4 08 前端分支（只读复核 `4d6b266`）

| 页面/断言 | 结果与证据（Playwright，1440×1000，截图见 `fe08-screens/`） |
| --- | --- |
| `vue-tsc` / `vite build` / `vitest` | 通过：typecheck exit 0、build 成功、24 tests passed（含 inventory 单测6） |
| P1 台账（INV-N-04/05/06/07） | 通过：标题/汇总/表格/低库存筛选/关键词搜索正常，`docW=bodyW=1440`；截图 `01-balance.png` |
| P2/P3 入库单列表/新建/确认弹层 P11（INV-N-01/08/E-05） | 通过：新建→选SKU→提交确认弹层→提交200→单据只读「已提交」，库内余额 10→15；截图 `02..04` |
| P4/P5 出库单/超可用禁用/P9（INV-E-01/02） | 通过：可用15填20时提交按钮禁用并显示超可用横幅；改5恢复可用；外部扣减后提交触发 409 `INSUFFICIENT_STOCK` 弹层（显示可用0/申请5，整单不落库）；截图 `05..07` |
| P6/P7/P12 盘点/新建弹层/快照差异（INV-N-03/E-04/10/12） | 通过：新建弹层选SKU→快照20；录入实盘15显示差异−5；保存后外部出库5，刷新出现快照差异横幅；提交弹出 409 `SNAPSHOT_STALE` 重算弹层；按当前重算并提交200，余额15，该单无盈亏流水；截图 `08..13` |
| P8 流水（INV-N-08/LED） | 通过：库存流水页展示 RK 等流水与筛选/分页，1440无横向溢出；截图 `14-ledger.png` |
| P13 异常与边界态页 | 通过：`异常与边界态` 页渲染加载/空/失败/403等入口与说明；截图 `15-states.png` |
| P10 403（AUTH-02） | 通过：viewer 访问台账跳403并显示缺失 `inventory:read` 与角色；只读角色访问出库新建显示缺失 `inventory:out`；真实 API 403 也跳403并显示 `FORBIDDEN` 与权限码；截图 `16/17/21` |
| 加载/空/失败/正常四态 | 通过：台账页实测 `table-loading`（延迟响应）→表格、`table-empty`（无匹配+清除筛选）、`table-error`（500 模拟失败+重试恢复）；截图 `18..20` |
| 1440 固定画布与弹层 | 通过：五页及异常页 `document.scrollWidth=body.scrollWidth=1440`，主区 `232..1440`；弹层宽 560/640 位于视口内，无按钮裁切 |

## 9.4 初验失败（D1–D4，已于 `e95e35b` 整改并复验关闭）

> 以下为初验（`2194fb4`）发现的失败与缺陷，保留原始复现记录；整改结果与独立复验见 9.9。**四项当前均已关闭，不再构成阻断。**

| 编号 | 级别与是否阻断（初验） | 断言/规则 | 复现、根因与证据 |
| --- | --- | --- | --- |
| D1（已关闭） | 高；初验阻断 05 验收 | ASSET-E-17、ASSET-BR-UP-09、ASSET-BR-UP-04 | 顺序3个 pending 后第4个429正常、其他账号正常；但同账号**并发10个**单张 `POST /admin/assets/upload-ticket` 实测 200×6 / 429×4、`upload_task` pending=6（复跑另一次 200×5、pending=5）；`POST /admin/assets/upload-tickets` 一次为同账号创建20个 pending 凭据（pending=20），直接绕开并发3且随后单张即429。根因：`AssetService::issue_ticket`（`crates/infra/src/asset/service.rs:526-631`）在默认 READ COMMITTED 事务内先 `COUNT pending` 再 `INSERT`，无行锁/咨询锁/串行化；批量路径 `upload_tickets` 显式 `enforce_concurrency=false`（643-673）。证据：`asset_probe.log` / `asset_report.json` |
| D2（已关闭） | 高；初验阻断 05 验收 | 需求 §0.2、§7.3、ASSET-AST-03（服务端校验真实宽高） | 用真实 100×100 PNG（IHDR=100×100）调用完成回调并填写 `width=1200,height=1200`：素材入库 200 且库内保存 1200×1200；随后 01 商品以该素材为主图创建成功（`product_id=2`）。根因：`complete_upload` 直接信任请求 `req.width/req.height`（`service.rs:713-720,823-837`），`validate_completed_object` 仅嗅探前32字节 MIME，不解析实际像素。证据：`dim_spoof_probe.log` |
| D3（已关闭） | 中；初验非阻断但建议发布前修复 | ASSET-REF-05（引用与业务保存同事务，失败整体回滚）/ 01↔05 | 01 分类新建/更新/软删在自身事务提交前调用 `sync_asset_references`（独立事务提交），且未像商品删除路径那样做失败补偿（`crates/infra/src/product/category.rs:198-208,284-293,424-443`）；若随后更新/提交失败或进程中断，引用已提前建立/解除，可能与分类实际状态不一致（素材可被提前删除或留悬空引用）。为静态审查确认，未做故障注入复现。 |
| D4（已关闭） | 中低；初验非阻断（08 §8 断言全过，但规则缺口） | 08 Q-04、§1.4、§4.4（差异非0二次确认并留备注） | 快照70、实盘65，直接 `POST /admin/inventory/stocktake/{id}/submit` 传 `{}`（无 confirm、无新 remark）仍返回 200 submitted，并沿用草稿旧备注；前端已强制备注与确认。根因：`submit_stocktake`（`crates/infra/src/stocktake.rs:513-685`）仅对快照差异使用 `recalculate/confirm`，未校验非0差异的 confirm 与备注。证据：`inventory_probe.log` 的 `EXTRA-ST-DIFF-CONFIRM`。 |

## 9.5 未测（原因明确，不写成通过）

| 未测项 | 原因与影响 |
| --- | --- |
| 真实 OSS 直传、HEAD/Range/DELETE、真实 Bucket URL 可访问性 | 本轮按指示不做真实 OSS 直传、无真实凭据；服务端契约用本地 OSS HTTP 边界替身验证（N-01/N-10/E-03/E-19/N-12）。真实云 OSS 签名、Bucket CORS、原图访问、对象删除需另行批准后补证 |
| 性能压测/并发压测/长稳 | 用户明确本轮不做，需另行批准隔离环境、负载模型与停止线；本轮仅功能并发断言（如并发15笔出库） |
| 03 订单锁库/扣减/超时释放真实链路（INV-N-14） | 03 未实现；仅验证 08 内部接口、不自动释放、幂等释放与拒绝无锁/已扣减释放；真实 03 超时判定与调用链未测 |
| 06 装修 / 10 营销真实引用（ASSET-N-03） | 06/10 未实现；以 01 商品主图+轮播同契约与内部引用接口替代，真实装修/广告/社区保存未测 |
| 09 会话鉴权与持久化操作日志 | 09 未实现；当前为 `x-operator-id`/`x-permissions` 请求头适配（不可直接暴露公网）与 tracing 日志；真实账号权限、失败日志落库、超管真实身份未测 |
| 05 素材前端（素材中心网格/列表、上传队列、选择器 UI、异常弹层） | 未实现，不在本次复核分支；仅验证后端接口与选择器契约 |
| 08 每小时后台草稿清理定时触发（INV-E-17） | 已验证访问时清理（31天404已删/29天保留）与启动代码存在（`shop-api.rs:78-88`）；未等待每小时定时器真实触发 |
| 08 单据/流水 2 年物理归档清理（INV-E-18） | 未实现物理归档/清理任务，仅查询层过滤与提示；查询断言通过，2年存储治理未测 |
| 01↔05/08 跨进程 HTTP 调用与超时重试 | 当前为同库进程内 gateway（真实实现但非独立服务进程）；跨进程网络拆分、重试/幂等对账未测 |
| 真实多实例部署、Redis 限流 | `e95e35b` 上传并发改为 PostgreSQL 事务级 advisory lock + pending 计数（单库多连接并发已实测原子，跨入口一致）；未接 Redis，真实多实例部署未测 |
| 08 前端其余页面四态逐一故障注入、跨浏览器/真机 | 台账页四态已实测；其他列表页复用同一状态组件、编辑页有骨架/错误重试但未逐页注入；仅 Chrome headless 1440 实测 |
| 多店铺素材隔离、回收站/恢复入口 | 需求待定/本期不做；无实现，未测 |
| 01 前端在真实 08/05 联调后的回归 | 本轮只做后端真实网关与独立接口验证；01 前端未重新跑 E2E（AC-N-25/E-25 的前端交互未测） |

## 9.6 补充观察与边界（不计为断言失败）

- 08 `release` 无订单状态字段，无法区分「待支付取消/超时」与其他状态；实现以「存在 lock 且无 deduct」判定并拒绝已扣减/无锁释放，符合 Q-07（由 03 判定并发起）；真实 03 联动上线时需在 03 侧校验状态。
- 08 快照差异时直接传 `recalculate=true&confirm=true` 可在单次提交事务内按当前在库重算并提交（实测200），与前端「重算并提交」一致；直接提交无参仍409 `SNAPSHOT_STALE`。
- 05 操作日志已验证 tracing 含操作人、动作、前后值（`asset.upload/update/delete/purge/denied` 等）；持久化归 09。
- 05 批次接口在 `e95e35b` 已改为单事务内完成额度校验、任务创建与全部凭据签发；任一张校验/幂等键冲突/OSS 失败整体回滚，不再留下部分 pending 任务；批量超过剩余额度按 429 拒绝并返回 `remaining/requested`。
- 01 商品新建时若 08 初始入库成功后 01 主事务提交失败，只回滚引用，未回滚已入账初始库存（`catalog.rs:725-739`）；属极端故障窗口风险，未复现。

## 9.7 08 前端分支合入意见

- **意见：可合入 main**（不建议再拆）。
- 依据：
  1. 分支 `origin/trae/agent-bca3838626c157e1` 提交 `4d6b266`，改动仅 `admin-web/` 27 个文件；对含 `e95e35b` 的 `main`（`a7a9c2c`）执行 `git merge-tree --write-tree` 无冲突（merge-base `d87d066`，双侧改动不相交）。
  2. `vue-tsc`、`vite build`、`vitest`（24 passed）通过；1440 浏览器实测五页、弹层、超可用禁用与 409、盘点快照重算、403（含真实 API 403）、加载/空/失败/正常四态全部通过，无 `pageerror`。
  3. 分支不含后端改动；05/08 后端整改已复验通过（9.9），合入不受影响。
- 合入条件/注意：走正常 PR 与仓库 CI（含 lint）；合并后 `admin-web` 仍使用本地角色请求头适配（09 上线替换）；本分支不含 05 素材前端；`fetchBalanceMap` 为前 100 条 + 关键词补查（在 1,300+ SKU 实测可用，非阻断，后续可优化）。

## 9.8 阻断项排序与当前状态

1. **D1（初验高/阻断 05）→ 已于 `e95e35b` 关闭**：ASSET-E-17 并发/批量上传限流。复验见 9.9：单账号 advisory lock 串行化，并发单张/批量/跨入口均原子；批量20按剩余额度 429 拒绝。
2. **D2（初验高/阻断 05）→ 已于 `e95e35b` 关闭**：完成回调改为服务端解码 JPEG/PNG/WebP 真实宽高并比对，伪造宽高拒收不落库；WebP 真实宽高通过（9.9）。
3. **D3（初验中/建议发布前修）→ 已于 `e95e35b` 关闭**：01 分类新建/换图/软删主事务失败后引用已回滚，实测无悬空引用（9.9）。
4. **D4（初验中低/非阻断）→ 已于 `e95e35b` 关闭**：08 盘点非0差异缺 confirm 或缺备注均 400 且不落库存/流水；0差异不受影响（9.9）。
5. **未测项**（真实 OSS、03/06/09/10、2年归档、定时清理、压测、05前端、多实例部署等）：按阶段与另行批准补齐证据；未补证前不得写成通过或宣称全链路验收。

**当前结论**：本轮 D1–D4 全部整改经独立复验关闭，**无未关闭阻断项；05 素材后端可判通过（限本轮 05 后端验收范围）**。

## 9.9 D1–D4 整改独立复验（`e95e35b` / 文档 `a7a9c2c`）

- 复验时间：2026-12-24 晚（新环境重新安装 PostgreSQL 17.12 与构建工具；不沿用上一轮进程/数据库状态）。
- 代码版本：`git archive e95e35b` 解包至 `/tmp/qa-main`，构建 `/tmp/qa-main-target/debug/shop-api`；未使用开发自测结论。
- 数据库/服务：全新库 `hope_qa2`（库存，`127.0.0.1:18094`，清空 OSS 环境）与 `hope_qa_b2`（素材，`127.0.0.1:18095`，本地 OSS HTTP 边界替身 `127.0.0.1:19998`，仅实现 HEAD/GET Range/DELETE）。真实 OSS 仍未连接；压测未做。
- 真实图片夹具：用 `ffmpeg` 生成真实有效文件——640×480 JPEG/PNG/WebP、100×80 JPEG、100×100 PNG、120×90 WebP、1200×1200 JPEG，经真实 HTTP 上传完成回调验证。
- 结果：独立复验脚本 `reverify_probe.log` / `reverify_report.json` **31 项 PASS / 0 FAIL**；`cargo fmt --all -- --check` 通过；`cargo test --workspace`（`hope_qa_test`）**137 passed / 0 failed**；`shop-api` 构建成功。

| 整改项 | 复验结果 | 独立证据 |
| --- | --- | --- |
| D1 并发/批量限流 | **通过（关闭）** | ① 3 个新账号各并发 10 个单张凭据（线程屏障同时请求）：均为 200×3 / 429×7 / `upload_task` pending=3 / 唯一 object_key=3，429 details `{limit:3,pending:3,remaining:0,requested:1}`；② 顺序 3 张后第 4 张 429（remaining=0），其他账号 200；③ 额度满时重放已有 pending 幂等键 200 返回同 object_key，新键 429、pending 仍 3；④ 空额度批量 20 → 429 `UPLOAD_CONCURRENCY_LIMIT` details `{limit:3,pending:0,remaining:3,requested:20}`、0 任务；批量 2 → 200 pending=2；余 1 时批量 2 → 429 `{remaining:1,requested:2}`、pending 仍 2；批量 1 → 200 pending=3；再 1 → 429 remaining=0；⑤ 余 1 额度并发「批量2 + 单张1」仅 1 个成功、另 1 个 429、最终 pending=3；⑥ 完成 1 张后释放额度，新凭据 200、pending=3；⑦ 批量 21 → 400 `BATCH_LIMIT`、批内重复幂等键 → 400 field `idempotency_key`、0 任务。根因修复：`lock_upload_account` 事务级 advisory lock + 统一 `issue_tickets` 单事务额度校验/插入（`service.rs:529-760`）。 |
| D2 真实宽高校验 | **通过（关闭）** | ① 真实 640×480 JPEG / PNG / WebP 如实上报 640×480 → 全部 200，库内 `width=640,height=480`（WebP ext=webp、mime=image/webp）；② 100×80 JPEG 伪报 1200×1200 → 400 `ASSET_DIMENSION_MISMATCH`（field=width，details actual `100×80` / reported `1200×1200`），上传任务 `failed/ASSET_DIMENSION_MISMATCH`，素材表 0 行；③ 100×100 PNG 伪报 1200×1200 → 400，actual `100×100`，任务 failed，素材 0 行；④ 120×90 WebP 伪报 640×480 → 400，actual `120×90`，任务 failed，素材 0 行；⑤ 损坏 PNG 头 → 400 `ASSET_INVALID_IMAGE`、任务 failed、素材 0 行；⑥ 回归：真实 1200×1200 JPEG 上传 200 并可被 01 商品主图引用（ref_count=1）；gif ext 仍 415、6.2MB 仍 413。根因修复：`decode_image_dimensions`（PNG IHDR / JPEG SOF / WebP VP8X·VP8·VP8L）与 `validate_completed_object` 返回真实宽高，完成回调比对不符即拒绝（`domain/src/asset.rs:189-360`、`service.rs:816-940`）。 |
| D3 分类引用补偿 | **通过（关闭）** | ① 分类绑定素材 A（ref_count A=1/B=0）；② DB 建 BEFORE UPDATE 抛错触发器 → PATCH 换图为 B：返回 500，状态为 A rc1/refs1、B rc0/refs0、分类仍指向 A，B 无 `asset_reference` 行；③ 改为 deferred 提交失败触发器 → PATCH 换图 B：500，A rc1/refs1、B rc0/refs0、分类仍 A；④ 同触发器下 DELETE 分类：500，分类 `deleted_at` 仍为 NULL，A rc1/refs1（引用行 `category/category/{id}/image` 恢复），B rc0/refs0；⑤ 移除触发器后正常换图 B → 200（A0/0、B1/1、分类指向 B），删除分类 → 200（B0/0、已软删），素材 B 可删除 200；⑥ AFTER INSERT deferred 失败触发器 → 新建分类 500，新素材 C rc0/refs0，分类数不变。结论：主事务 UPDATE/提交失败后引用均回滚、无悬空引用。 |
| D4 盘点确认/备注 | **通过（关闭）** | 非 0 差异（快照10/实盘5，diff=-5）：① 空 body `{}` → 400 `STOCKTAKE_CONFIRM_REQUIRED` field=`confirm`；② `confirm=false,remark=x` → 400 `STOCKTAKE_CONFIRM_REQUIRED`；③ `confirm=true` 无备注 → 400 `STOCKTAKE_REMARK_REQUIRED` field=`remark`；④ `confirm=true,remark="   "` → 400 `STOCKTAKE_REMARK_REQUIRED`；以上余额均保持 10/0、盈亏流水 0 条、单据仍 draft；⑤ `confirm=true,remark="盘亏确认"` → 200 submitted、remark 正确、余额 5/0、`loss -5` 流水 1 条；⑥ 0 差异 SKU（快照20/实盘20）空 body 提交 → 200 submitted、余额 20/0、无盈亏流水。 |

- 复验结论：**D1、D2、D3、D4 全部关闭；05 素材后端在本轮验收范围内可判通过（§8 31/31），08 库存后端维持通过；08 前端分支仍可合入 main。** 未测项（9.5）保持未测，不因本次整改而视为通过。
