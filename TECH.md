# HOPE 商城 · 技术说明

## 1. 技术基线

- 唯一业务后端：Rust（Cargo workspace：api / domain / infra）。
- 关系数据库：PostgreSQL（唯一主库）。
- 缓存与限流：Redis（本期 01 未接入缓存，列表/详情直接读库，下架即时生效 ≤5s）。
- 素材存储：OSS（05 未实现；01 通过 `AssetGateway` trait 隔离）。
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

- `shop-domain`：01 商品模块实体/DTO、业务校验、状态规则辅助、外部契约 trait（`InventoryGateway` / `AssetGateway` / `NotificationGateway` / `OperationLogGateway` / `Clock`）；不依赖 axum / sqlx / tokio。
- `shop-infra`：依赖 `shop-domain`；`product` 模块实现分类、商品、规格 SKU、定时任务、小程序查询的 SQLx 事务服务与本地桩。
- `shop-api`：依赖 `shop-domain` 与 `shop-infra`；提供 HTTP 路由、`Principal` 鉴权适配、错误映射与二进制入口。
- 02–10 模块仍为占位文件，未实现。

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

### 3.2 接口清单

鉴权适配：09 设置模块未实现，当前由请求头 `x-operator-id`（i64）与 `x-permissions`（逗号分隔权限点）注入 `Principal`。这是本地适配，生产必须由 09 会话/令牌鉴权替换。写操作要求对应权限点，无权限返回 `403 {"code":"FORBIDDEN"}` 并记录 `tracing::warn!` 失败日志。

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
| POST | `/admin/products/{id}/skus/generate-codes` | `product:write` | 为缺失编码的 SKU 批量生成 `SKU-YYYYMMDD-NNN` |

小程序（公开只读，无缓存直读库）：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/mp/categories` | 启用的一级导轨 + 启用二级宫格；缺失分类图返回 `image_url: null` + `image_placeholder: true` |
| GET | `/mp/products` | `category_id`、`keyword`（仅名称，`%`/`_` 字面转义）、`sort`（`comprehensive`/`price_asc`/`price_desc`/`sales`）、`page`（默认 1）、`page_size`（默认 20，最大 100）；仅已上架未删除 |
| GET | `/mp/products/{id}` | 详情含规格值售罄标记、SKU 可用库存/可售/售罄；已下架返回 409 `PRODUCT_OFF_SALE`（`商品已下架`）；草稿/已删除 404 |

其他：`GET /healthz` 返回 `{"status":"ok"}`。

### 3.3 外部依赖适配层（未联通桩）

| Trait | 冻结契约 / 方法 | 本地桩 | 行为 |
| --- | --- | --- | --- |
| `InventoryGateway` | 08 `POST /internal/inventory/initial-stock`：`product_id + sku_id + qty + idempotency_key`，幂等键 `initial:{product_id}`；另有 `available_stock(sku_ids)` 只读 | `UnconnectedInventoryGateway` | `is_connected=false`；`initial_stock` / `available_stock` 返回 `NotConnected`，不写库存、不伪造成功。读取可用库存时接口显式返回 `inventory_connected=false` 与 `null` 库存字段 |
| `AssetGateway` | 05 选择器/引用：只保存 `asset_id` 与素材服务返回的 URL；`resolve` + `register_reference` / `unregister_reference`（`POST/DELETE /internal/assets/references`） | `UnconnectedAssetGateway` | `is_connected=false`；调用返回 `NotConnected`，不写素材/引用数据；请求携带 `asset_id` 时保存失败 503 `ASSET_SERVICE_NOT_CONNECTED`，不使用客户端自带 URL |
| `NotificationGateway` | 站内消息（创建人 + 商品管理员） | `UnconnectedNotificationGateway` | 返回 `NotConnected`；定时失败仍完成状态/任务/标签落库，通知失败只记告警日志 |
| `OperationLogGateway` | 操作日志（操作人、动作、前后值） | `TracingOperationLogGateway` | 仅写 `tracing::info!`；持久化操作日志归 09，未实现 |
| `Clock` | 当前时间 | `SystemClock` | 测试注入固定时钟 `2026-12-19T02:00:00Z`（北京时间 10:00） |

定时任务：`shop-api` 启动后每 30s 调用 `execute_due_schedules(Utc::now())`；执行使用 `FOR UPDATE SKIP LOCKED` + 清空任务保证同商品同动作只生效一次；上架校验失败保持原状态、清空任务、写 `schedule_failed_at/reason` 并向创建人与管理员发通知。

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

- 配置样例：[.env.example](.env.example)，仅占位符；`.env` 及 `.env.*`（除 `.env.example`）已忽略。
- 新增可选连接池参数：`DATABASE_MAX_CONNECTIONS`（默认 10）、`DATABASE_ACQUIRE_TIMEOUT_SECS`（默认 5）、`DATABASE_CONNECT_TIMEOUT_SECS`（默认 5）。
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

## 6. 冻结文档入库

- 23 份冻结文档原样存于 `docs/product/`，未修改内容；01 实现未触碰 `docs/product/`。

## 7. 当前限制与未覆盖

- 02–10 模块未实现；08 库存、05 素材、站内消息、09 鉴权/操作日志均为桩或适配层，真实联调未进行。
- 前端页面已在 `admin-web/` 与 `miniprogram/` 实现并完成本地自检（待独立验收）；OSS 直传、缓存/CDN 未实现，微信开发者工具与真机未验证。
- 本模块自检不等于验收；独立复核与验收由质量负责人完成。

## 8. 前端（01 商品模块）运行与契约说明

### 8.1 目录与命令

- `admin-web/`：Vue 3.5 + TypeScript 5.7 + Vite 6，固定 1440（侧栏 232 + 主区 1208，内边距 32，内容区 1144），不做响应式。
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
