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
