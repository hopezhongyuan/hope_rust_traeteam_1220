# HOPE 商城 · 质量与验证记录（01 商品模块独立验收）

> 记录人：05 独立质量与安全（独立复验，不采信开发自测结论）。仅记录结论、分级缺陷、复现与证据、未测项；未修改业务代码、前端代码与 `docs/product/` 冻结文档。

## 1. 验收对象与总结论

- 验收提交：`main` = `b4e146a06ec50a2802c2f188d8b09cb638803f24`（`feat(product-01): 实现 PC 商品后台与微信小程序前端`）。
- 版本追溯说明：任务所述后端提交 `f72e3d8` 在当前仓库 `git cat-file -t f72e3d8` 不存在；仓库 `main` 仅含单一提交 `b4e146a`，本轮按用户指定的提交版本 `b4e146a` 全量验收。
- **总结论：本轮不建议通过 01 完整验收，不建议放行发布。**
  - §8 共 52 条断言：**通过 41 / 断言级失败 0 / 未测 11**。
  - 后端核心主链路、权限、金额边界、可见性、编码、状态机、桩诚实性，以及 PC 1440 / 小程序 375（浏览器 WXML 预览）逐页与四态均独立复验通过。
  - 发现 **1 项 P1 流程缺陷（F-01）**、2 项 P2 风险/缺陷、3 项 P3 观察；无伪造成功、无把未知库存当 0 售罄。
  - 阻断项：05/08/09/10/02 未联通导致 11 条断言无法端到端验证；F-01；真机/微信开发者工具与 OSS 直传未验；依赖漏洞扫描未执行；生产鉴权仍为请求头适配。
- 证据目录：`artifacts/quality-01/`（截图、脚本、原始输出日志；该目录在 `.gitignore` 中，仅工作区留存）。

## 2. 独立复验环境与执行记录

| 项 | 独立执行结果 |
| --- | --- |
| 代码静态检查 | `cargo fmt --all -- --check` exit 0；`cargo clippy --workspace --all-targets -- -D warnings` exit 0 |
| 后端测试 | `DATABASE_URL=postgres://postgres@127.0.0.1:55432/hope_test cargo test --workspace`：53 passed / 0 failed（6 单元 + 47 集成；逐条检查用例断言，非空跑） |
| 迁移 | 全新库 `hope_verify` 执行 `migrate`：`_sqlx_migrations` 记录 `20261224093000 create product module success=t`，6 张业务表；独立 `up → down → up`：7 表 → 1 表（仅 `_sqlx_migrations`）→ 7 表 |
| 独立后端实测 | PostgreSQL 17.12 + `target/debug/shop-api`（8080）；自写脚本 `artifacts/quality-01/verify_api.mjs`、`verify_mp.mjs` 按断言逐条请求真实接口并直查数据库；输出 `verify-api-output.txt`（81 项，77 PASS / 4 项为未测或口径差异）、`verify-mp-output.txt`（10 项，语义 10 PASS） |
| 前端静态与单测 | `npm run lint`、`npm run typecheck` exit 0；`npm test` 18 passed（3 文件） |
| 独立前端实测 | `npm run dev:admin`（5173）+ `npm run dev:mp-preview`（5174）+ 真实后端 8080，`node e2e/seed-demo.mjs` 种子后，自写 Playwright 脚本 `artifacts/quality-01/verify_ui.mjs`（Chromium 157，1440×960 / 375×812 手机画布）：38 PASS / 0 FAIL，输出 `verify-ui-output.txt`、`ui-results.json`；另补测空分类 375 空态（`mp-14-empty-category-375.png`） |
| 边界核对 | `git status --short docs/product/` 为空；未触碰 1224 / 1221；本轮只改 `QUALITY.md` |

## 3. 分级缺陷与风险

| 编号 | 级别 | 现象与复现 | 证据 | 判定与建议 |
| --- | --- | --- | --- | --- |
| F-01 | **P1** | 仅名称保存草稿后，再添加规格保存被 503 拒绝：`POST /admin/products {"name":"仅名称草稿"}` → 200（自动生成 1 条默认 SKU）→ `PATCH /admin/products/{id} {"spec_groups":[{"name":"颜色","values":["红"]}]}` → `503 {"code":"INVENTORY_NOT_CONNECTED","message":"08 库存服务未联通，无法校验规格移除时的库存"}`。根因：`rebuild_specs` 对任何被移除 SKU 都要求读取 08 可用库存，08 未联通时一律拒绝。 | `artifacts/quality-01/verify-api-output.txt` 的 `FAIL DRAFT-ADD-SPEC`；代码 `crates/infra/src/product/catalog.rs` `rebuild_specs` 第 257-264 行 | 影响「AC-N-03 草稿可存 → 继续补规格/SKU」自然路径（AC-N-03、AC-N-04 单独均通过，但组合流程被阻断）。建议负责人/后端决策：对从未提交过初始库存的草稿 SKU 放行移除，或明确 08 联通后再联合验收；本轮只记录未改代码。 |
| F-02 | P2 | 请求体类型/小数不合法时未走统一 JSON 错误体：`price_cents: 89.005` → `422` 纯文本 `Failed to deserialize the JSON body into the target type: skus[0].price_cents: invalid type: floating point ...`，无 `{code,message,field}`，也无范围提示。 | `verify-api-output.txt` `AC-E-09-float` | 后端确实拒绝，前端 `yuanToCents` 也有范围提示；但 API 错误契约不统一，建议为 JSON 反序列化拒绝增加统一 JSON 错误映射。 |
| F-03 | P2 | 08 初始入库调用位于数据库事务提交前，且按 SKU 逐条调用（同一幂等键 `initial:{product_id}`）。多 SKU 时若前一条在 08 成功、后一条失败，DB 事务回滚但 08 可能已有部分数据；与 AC-N-25「08 生成 1 张初始入库单（明细 2 行）」的原子/幂等语义需与 08 契约确认。 | 代码 `crates/infra/src/product/catalog.rs` `create_product`/`update_product` 中 `submit_initial_stock` 在 `tx.commit()` 之前；`ac_n_25_*` 用例 | 当前 08 未联通不触发；联通前需确认失败补偿/幂等语义，避免账实不一致。 |
| F-04 | P3 | 定时任务由 `shop-api` 每 30s 轮询执行：实测将 `scheduled_at` 置为过去后，约 24s 后的 tick 才执行下架；AC-N-07「到点变已下架」存在最多约 30s 延迟（注入时钟测试为即时）。 | `verify-api-output.txt` `AC-N-07 ... waited=24s`；`crates/api/src/bin/shop-api.rs` 第 38-49 行 | 若产品要求秒级到点需缩短轮询或调度器；当前口径请在验收结论中注明。 |
| F-05 | P3 | TECH §3.4-4 称「手动上架/下架/删除/重新设置定时会清空挂起任务或失败标记」，实际 `off_sale_product`、`delete_product` 只清 `scheduled_action/scheduled_at`，未清 `schedule_failed_at/schedule_fail_reason`（仅 `publish_product` 与 `set_schedule` 清失败标记）。 | 代码 `crates/infra/src/product/catalog.rs` 第 975-979、1027-1031 行 | 影响小（失败后为草稿态，下架不适用；已删记录在已删除列表仍带失败标记），建议统一实现或修正文档口径。 |
| F-06 | P3（生产阻断前提） | 鉴权为请求头 `x-operator-id` / `x-permissions` 本地适配，任何调用方可伪造；09 未上线。 | `crates/api/src/auth.rs`；TECH §3.2/§3.4-13 | 本轮权限断言按该适配验证通过；生产必须由 09 会话/令牌鉴权替换，属已知边界。 |

## 4. 通过（41 条）

> 后端证据均来自 `artifacts/quality-01/verify-api-output.txt` / `verify-mp-output.txt` 对应 PASS 行（真实服务 8080 + PostgreSQL）；前端证据来自 `verify-ui-output.txt` 与 `artifacts/quality-01/*.png`。

### 4.1 正常路径（18 条）

| 编号 | 独立判定依据（实测） | 证据 |
| --- | --- | --- |
| AC-N-01 | 改针织衫 `sort_no=5` 后，管理端与 `/mp/categories` 顺序均为「针织衫, 连衣裙, 外套, 衬衫」 | `verify-api-output.txt` `AC-N-01` |
| AC-N-02 | 新建二级「外套」返回 `product_count=0`、`status=1`，`/mp/categories` 立即可见（无缓存） | `AC-N-02` |
| AC-N-03 | 仅名称创建返回 200 `status=draft`；后台列表可见；`/mp/products` 不含、`/mp/products/{id}` 404 | `AC-N-03`、`AC-N-03-MP` |
| AC-N-04 | 3×4 生成 12 行，编码 `SKU-20261224-001..012` 唯一递增；每行 `price_cents=null` 且 `validation_errors` 含「价格未填写」 | `AC-N-04` |
| AC-N-05 | 8900/9900/12900 分：后台与 MP `price_display` 均为 `¥89.00–¥129.00` | `AC-N-05-ADMIN`、`AC-N-05-MP` |
| AC-N-06 | 完整商品上架 200、`status=on_sale`、写 `published_at`、MP 详情 200；不完整草稿上架 400 `PUBLISH_VALIDATION_FAILED` 且列出缺项 | `AC-N-06`、`AC-N-06-INCOMPLETE`、`AC-N-06-NOCAROUSEL` |
| AC-N-07 | 设置定时下架后列表 `scheduled_action=off_sale`；将到期时间置前后 24s 内 tick 执行：`status=off_sale`、任务清空、MP 详情 409「商品已下架」；见 F-04 延迟说明 | `AC-N-07-SET`、`AC-N-07` |
| AC-N-08 | 直接下架后实测 6ms：MP 列表消失、详情 409 `PRODUCT_OFF_SALE`「商品已下架」、`purchasable` 不可购买（≤5s） | `AC-N-08` |
| AC-N-11 | 已下架删除 200；默认列表不显示；`deleted=true` 可见且 `deleted_at` 非空；SPU 与 SKU 编码复用均 409 仍占用 | `AC-N-11` |
| AC-N-12 | 38 个在售：默认首屏 20、`has_more=true`、total=38；第二页 18、`has_more=false`；38 个 ID 去重无重复 | `AC-N-12`、`AC-N-12-ORDER` |
| AC-N-13 | 空分类软删后后台与 MP 均消失；新建商品挂该分类 400「分类不存在或已删除」 | `AC-N-13` |
| AC-N-15 | 分类下移后二级顺序变化且缩进层级不变（另有集成测试覆盖多一级不变） | `AC-N-15` |
| AC-N-17 | 按已确认口径 §3.4-6：首次生成 `SPU-20261224-001`，保存该商品后再生成 `-002`（未保存不预留） | `AC-N-17-FIRST`、`AC-N-17-SAVED` |
| AC-N-18 | 上架后详情 `spu_code_readonly=true`；改 SPU 409 `SPU_CODE_READONLY`；软删商品 SPU 新建占用 409 字段 `spu_code` | `AC-N-18-READONLY`、`AC-E-18` |
| AC-N-19 | 搜索「针织」返回 A/B 与既有在售同名款，不含已下架 C；顺序为综合（`published_at DESC`） | `verify-mp-output.txt` `AC-N-19` |
| AC-N-20 | 5 档价格 8900/13900/16900/25900/39900：升序 89→399、降序 399→89；综合恢复上架时间倒序 | `AC-N-20`、`AC-N-20-COMP` |
| AC-N-21 | `sort=sales` 200、`sales_pending=true`、每项 `sales_30d=0`、顺序与综合一致、不报错 | `AC-N-21 / AC-E-23` |
| AC-N-24 | `price_cents=999999999` 保存成功，后台与 SKU 展示 `¥9,999,999.99` | `AC-N-24` |

### 4.2 异常与边界（23 条）

| 编号 | 独立判定依据（实测） | 证据 |
| --- | --- | --- |
| AC-E-01 | 6×6×6=216 返回 400 `SKU_COMBINATION_LIMIT`「当前组合 216 个，超过上限 200」，不落库 | `AC-E-01` |
| AC-E-02 | 已上架再上架 409 `PRODUCT_ALREADY_ON_SALE`「商品已上架」 | `AC-E-02` |
| AC-E-03 | 旧 version 保存 409 `VERSION_CONFLICT`「内容已被他人更新，请刷新后重试」，名称未被覆盖；前端提供刷新最新版本按钮 | `AC-E-03`；`admin-web/src/views/ProductEditView.vue` |
| AC-E-04 | 分类下 18 个商品删除 409「该分类下还有 18 个商品」 | `AC-E-04` |
| AC-E-05 | 一级分类有 4 个二级时删除 409「该分类下还有 4 个二级分类，请先删除或迁移二级分类」 | `AC-E-05` |
| AC-E-06 | 定时 3 分钟返回 400 `SCHEDULE_TIME_TOO_SOON`「定时时间需晚于当前时间 5 分钟以上」；前端弹层同样拦截 | `AC-E-06`；`verify-ui-output.txt` `UI-ADMIN-E06`；`06-admin-schedule-dialog-1440.png` |
| AC-E-07 | 主图缺失的定时上架：到点执行失败后 `status=draft`、`schedule_failed=true`、原因「上架校验未通过：主图未上传」、任务清空、列表带失败标签 | `AC-N-23 / AC-E-07` |
| AC-E-09 | 0/-1/1000000000 分均 400 且提示「价格需为 ¥0.01–¥9,999,999.99（1–999999999 分）」；89.00=8900 通过；89.005 被 422 拒绝（错误体问题见 F-02）；前端 `yuanToCents` 单测拒绝三位小数/0/负数/超上限 | `AC-E-09-*`；`npm test` 18 passed |
| AC-E-10 | SKU 编码中文/空格/33 位均 400 且 `field=code` | `AC-E-10-*` |
| AC-E-11 | 软删 SKU 编码复用 409「编码已被占用（含已删除 SKU）」，`field=code` | `AC-E-11` |
| AC-E-12 | 空分类 `#m2?category_id=` 实测显示「该分类暂无在售商品」+「去其他分类」，无「加载更多」；搜索空态显示「未找到相关商品」+「清除搜索」 | `mp-14-empty-category-375.png`、`mp-05-list-empty-375.png`、`verify-ui-output.txt` `UI-MP-EMPTY` |
| AC-E-13 | 拦截第二页请求失败：保留首屏 20 条，底部显示「加载失败，点击重试」，重试后加载至 27 条 | `verify-ui-output.txt` `UI-MP-LOADMORE-ERROR`、`UI-MP-LOADMORE-RETRY`；`mp-08-loadmore-error-375.png` |
| AC-E-15 | 已下架商品通过分享链接进入详情：提示「商品已下架」+「返回分类」；后端 409 `PRODUCT_OFF_SALE` | `verify-ui-output.txt` `UI-MP-OFFSALE`；`mp-09-off-sale-375.png` |
| AC-E-16 | 已上架改规格 409 `SPEC_READONLY`「上架后规格只读，下架后可编辑」；改 SKU 编码 409 `SKU_CODE_READONLY`；编辑页显示只读横幅 | `AC-E-16-SPEC`、`AC-E-16-SKUCODE`；`04-admin-edit-onsale-1440.png` |
| AC-E-17 | 分类图 500×500 与 3MB 均 400「需 1:1、≥600×600、≤2MB」，DB 无新增行 | `AC-E-17-01/02/03` |
| AC-E-18 | 软删商品 SPU 编码复用 409「SPU 编码已被占用（含已删除商品）」，`field=spu_code` | `AC-E-18` |
| AC-E-19 | SPU 编码中文/空格/33 位均 400 且 `field=spu_code` | `AC-E-19-*` |
| AC-E-20 | 搜索「羽绒服」无结果：后端 `total=0/items=[]/has_more=false`；小程序显示「未找到相关商品」+「清除搜索」且无加载更多 | `AC-E-20`；`UI-MP-EMPTY`；`mp-05-list-empty-375.png` |
| AC-E-21 | 关键词 `%`、`_` 各仅返回含字面字符的 1 条（全量 48 条），不返回全量、不报错 | `AC-E-21` |
| AC-E-22 | 搜索词命中已下架 C 时结果不含 C | `AC-E-22` |
| AC-E-23 | 销量排序 `sales_pending=true`，按 0 降级顺序同综合，分页正常；小程序展示「待接入」说明 | `AC-N-21 / AC-E-23`；`UI-MP-M2-SALES` |
| AC-E-24 | 只读身份实测：新建分类/新建商品/生成 SPU 编码/更新商品/设置与取消定时均 403 `FORBIDDEN`，定时任务数据未被修改；`product:write` 缺 `product:schedule` 时定时 403、`product:schedule` 缺 `product:write` 时写接口 403；删除/上架/下架/生成 SKU 编码同经 `principal.require` 鉴权（代码核对）。服务端日志含 `WARN permission denied operator_id=2002 required_permission="product:write"` 与 `request forbidden`；前端 403 页展示服务端 message/code 并可切回运营 | `verify-api-output.txt` `AC-E-24-*`、`AUTH-01..04`；`artifacts/quality-01/api-log-permission-operation.txt`；`UI-ADMIN-403`；`07-admin-403-1440.png` |
| AC-E-25 | 草稿初始库存为 0/未填写不调用 08、保存成功；未保存取消不触发入库（前端仅保存时提交）；01 表仅 `sku.initial_stock`，无库存余额/流水列 | `AC-E-25`、`AC-N-25-SCHEMA`；集成测试 `ac_e_25_*` |

### 4.3 前端专项（非断言编号，独立复验）

| 检查 | 结果与证据 |
| --- | --- |
| PC 固定 1440 布局 | 实测侧栏 232px + 主区 1208px + 容器 1440px，`scrollWidth=1440`（`UI-ADMIN-LAYOUT`） |
| 逐页（PC） | 商品列表、分类管理、新建分类弹层/05 素材桩、已上架编辑、草稿编辑、定时弹层、403、列表加载/失败/空态：全部通过（`01`–`10-*.png`、`verify-ui-output.txt`） |
| 逐页（375 小程序 WXML 预览） | 手机画布实测 375×812；M1 分类、M2 列表、M3 详情、M4 选规格、搜索空态、首次加载骨架、首次失败重试、第二页失败重试、已下架、详情失败、分类失败/空态、空分类：全部通过（`mp-01`–`mp-14-*.png`） |
| 字号阶梯 | 逐元素计算样式检查：PC 与 MP 全部落在 34/28/22/17/15/13/12/11/9.5/9px（`UI-*-AUDIT`） |
| 无 emoji | 源码扫描与渲染文本 `Extended_Pictographic` 检查均为 0（`UI-*-AUDIT`） |
| 四态与 403 | PC 列表加载骨架/失败/空态、403 无权限页；MP 加载/空/失败/重试/加载更多失败/已下架；见 `verify-ui-output.txt` |
| 桩诚实性（05/08） | 05 素材弹层显式「未联通 + ASSET_SERVICE_NOT_CONNECTED」不生成假 asset_id；08 未知库存显示「— / 库存未联通 / 库存待 08」且不显示售罄；后端传 asset_id 503 不落库、初始库存 >0 503 回滚、库存字段 null 不伪造 0（`UI-ADMIN-05-STUB`、`UI-ADMIN-08-STUB`、`UI-ADMIN-EDIT-ONSALE`、`UI-MP-M2/M3/M4-STUB`、`STUB-05-ASSET`、`STUB-08-INITIAL`、`AC-N-10`） |
| 控制台 | 无未捕获 JS 错误（仅预期 403/409 网络日志） |

## 5. 失败

- **断言级失败：0 条。**
- **跨断言流程缺陷：F-01（P1）**——AC-N-03（仅名称草稿可存）与 AC-N-04（带规格生成 SKU）单独通过，但「先仅名称存草稿 → 再添加规格保存」被 503 阻断（见 §3 F-01）。该路径不在单条断言字面范围内，但属于商品草稿完善的核心流程，列为阻断项。
- 口径说明（非失败）：AC-N-17 未保存连续点击「生成」返回同一 `-001`，与已确认的 TECH §3.4-6「不预留未保存结果，保存第一件后再生成得到 -002」一致；按确认口径判通过。

## 6. 未测（11 条断言 + 非断言项）

### 6.1 断言未测

| 编号 | 本轮已独立验证的部分 | 未测原因与影响 |
| --- | --- | --- |
| AC-N-09 | 真实服务 08 未联通时返回 `inventory_connected=false`、`available_stock/stock_total/sold_out/sellable` 全为 `null`，不伪造 0/售罄；集成测试 `ac_n_09_*` 用 FakeInventory 验证 A=12 可选、B=0 售罄、总库存 12 | 真实 08 未联通，无法端到端验证库存数值与售罄联动 |
| AC-N-10 | SKU 数 6、价格区间后台/MP 一致；总库存字段在 08 未联通时为 null；`ac_n_05_n_10_*` 用 fake 验证总库存 43 | 总库存「与实际一致」依赖真实 08 |
| AC-N-14 | 主图 1200×1200 元数据保存成功、600×600 拒绝、10 张轮播拒绝；PC/MP 主图渲染正常（`mp-03`、`04`） | 真实 OSS 直传与「原图 OSS 保留」属 05，未联通 |
| AC-N-16 | 分类图 600×600 校验、更新后后台与 MP 树即时反映（`AC-N-16`）；`category_local_image_600_*` 集成用例 | 弹层真实上传 OSS 未联通，仅走 URL 契约 + 元数据校验 |
| AC-N-22 | 非创建人 `product:write` 保存成功、`updated_by=5555`；真实服务 tracing 输出 `operation_log operator_id=1001 action=product.create before=None after={...}` | 持久化操作日志属 09 未实现；当前仅应用日志，无法核对落库审计 |
| AC-N-23 | 定时失败保持草稿、清空任务、写 `schedule_failed_at/reason`、列表标签均已 live 验证；`ac_n_23_e_07_*` 用 fake 验证通知创建人 + 管理员各 1 条 | 站内消息网关未联通（仅告警日志），真实送达未验 |
| AC-N-25 | 01 表无库存列；初始库存 0/未填不调用 08；>0 时 503 回滚不落库；`ac_n_25_*` 用 fake 验证 12/8 两次调用、同键 `initial:{product_id}`、回显 12/8 | 真实 08 初始入库单（1 单 2 行）与回显未联通 |
| AC-N-26 | 编辑页勾选「不参与会员折扣」保存后 `exclude_member_discount=true` 落库（`AC-N-26`） | 10 会员折扣计算跳过未实现，无法验证联动 |
| AC-N-27 | 传 `asset_id` 时 05 未联通返回 503 且不落库、不伪造；`ac_n_27_*` 用 FakeAssets 验证 `main_image_asset_id` 与引用登记 | 真实 05 素材库与引用计数未联通 |
| AC-E-08 | 真实服务移除规格返回 503 `INVENTORY_NOT_CONNECTED`（不把未知库存当 0 放行）；`ac_e_08_*` 用 FakeInventory 验证库存 8 拒绝并提示、库存 0 后软删编码仍占用 | 真实 08 未联通，无法端到端复现「库存 8」场景 |
| AC-E-14 | 真实服务 08 未联通时 `all_sold_out/purchasable/sold_out` 为 `null` 不伪造；`ac_e_14_*` 用 fake 验证全 0 时全标售罄且不可购买；预览层售罄夹具仅验证 UI（`mp-10-soldout-fixture-375.png`，非真实数据） | 真实 08 未联通，无法端到端验证全售罄 |

### 6.2 非断言未测项

| 事项 | 原因 |
| --- | --- |
| 性能压测 / 并发（编码生成、下单级库存竞争等） | 本轮按用户限制未做，需另行批准与隔离环境、负载/停止线 |
| 微信开发者工具、扫码、真机 | 当前环境无微信 IDE/真机条件；375 结果来自浏览器 WXML/WXSS 模拟预览，不等同真机验收 |
| 依赖漏洞扫描 | `npm audit` 因 npmmirror 未实现审计接口失败（`[NOT_IMPLEMENTED]`）；环境无 `cargo-audit`，未完成依赖漏洞扫描 |
| 05/08/09/10/02 真实联调 | 对应模块均未实现，仅 trait 桩/请求头适配 |
| 生产鉴权与权限隔离 | 09 未上线，当前 `x-operator-id`/`x-permissions` 可伪造（F-06） |

## 7. 阻断项排序与放行建议

1. **外部模块未联通（P0，阻断完整验收）**：05/08/09/10/02 缺失，11 条断言无法端到端验证；其中 08 库存与初始入库、05 素材引用、站内消息、操作日志持久化、10 会员折扣跳过直接影响 01 业务闭环。桩诚实性已验证（无假成功、无未知库存当 0），但不得据此判定上述断言通过。
2. **F-01 草稿添加规格被 503 阻断（P1）**：影响「仅名称存草稿 → 补规格/SKU」核心流程，需负责人/后端决定放行规则或调整与 08 的联调顺序。
3. **真机/微信开发者工具与 OSS 直传未验（P1，需条件/另行批准）**：当前前端仅完成 1440/375 浏览器级验收。
4. **依赖漏洞扫描未执行（P1，发布前必须补齐）**：需在可用审计源环境执行 `npm audit` 与 `cargo audit`。
5. **生产鉴权仍为请求头适配（P1，生产阻断前提）**：09 会话/令牌鉴权上线前不得暴露公网。
6. **P2/P3 项（F-02 错误体、F-03 08 事务边界、F-04 定时 30s 延迟、F-05 失败标记清理口径）**：不阻断本轮核心断言，但建议在 08 联调/发布前修复或确认口径。

**放行建议**：01 后端主链路与前端页面可在「桩未联通、仅内部验证」前提下进入下一阶段联调；**不得对外发布**，待上述阻断项 1–5 关闭并补齐 11 条未测断言的端到端证据后，再提交完整验收。
