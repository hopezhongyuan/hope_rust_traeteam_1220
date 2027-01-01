# HOPE 商城 · 进度与责任

> 只记录事实状态，不使用百分比。自检不等于验收，独立验收由质量负责人完成。

## 1. 当前任务（01 商品模块后端主链路）

| 任务 | 责任 | 状态 | 证据 |
| --- | --- | --- | --- |
| 01 数据库迁移（6 张表 + 约束/索引 + down 回退） | 03 Rust 架构与数据库 | 已实现，待独立验收 | [migrations/20261224093000_create_product_module.up.sql](migrations/20261224093000_create_product_module.up.sql)、[down](migrations/20261224093000_create_product_module.down.sql) |
| 分类接口与规则（一二级同表、排序、启停、分类图、商品数、占用拦截） | 03 Rust 架构与数据库 | 已实现，待独立验收 | [category.rs](crates/infra/src/product/category.rs)、[category_tests.rs](crates/api/tests/category_tests.rs) |
| 商品与规格 SKU（SPU/SKU 编码、草稿/上架/下架/软删、价格区间、初始库存、素材） | 03 Rust 架构与数据库 | 已实现，待独立验收 | [catalog.rs](crates/infra/src/product/catalog.rs)、[product_admin_tests.rs](crates/api/tests/product_admin_tests.rs) |
| 定时上下架、失败通知与幂等执行 | 03 Rust 架构与数据库 | 已实现，待独立验收 | [schedule.rs](crates/infra/src/product/schedule.rs)、[schedule_tests.rs](crates/api/tests/schedule_tests.rs) |
| 小程序分类/列表/详情接口（搜索、排序、售罄、下架可见性） | 03 Rust 架构与数据库 | 已实现，待独立验收 | [mp.rs](crates/infra/src/product/mp.rs)、[product_mp_tests.rs](crates/api/tests/product_mp_tests.rs) |
| 08 / 05 契约 trait 与未联通桩、鉴权头适配、操作日志/通知桩 | 03 Rust 架构与数据库 | 已实现，待独立验收 | [gateway.rs](crates/domain/src/product/gateway.rs)、[gateway.rs（桩）](crates/infra/src/product/gateway.rs)、[auth.rs](crates/api/src/auth.rs) |
| F-01 修复：未提交初始库存的草稿 SKU 移除不查询 08 | 03 Rust 架构与数据库 | 已修复，待独立验收 | [catalog.rs](crates/infra/src/product/catalog.rs)、[product_admin_tests.rs](crates/api/tests/product_admin_tests.rs) |
| fmt / clippy / migrate / test 本地自检 | 03 Rust 架构与数据库 | 通过（自检，88 项测试：6 单元 + 82 集成） | [QUALITY.md](QUALITY.md) |
| 推送 main 与远端 CI | 03 Rust 架构与数据库 | F-01 修复提交 `8501e5e` 已推送；CI [run 51589815821](https://github.com/hopezhongyuan/hope_rust_traeteam_1220/actions/runs/51589815821) `success`；08 提交与 CI 见下方 08 任务表 | [.github/workflows/ci.yml](.github/workflows/ci.yml)、[QUALITY.md](QUALITY.md) |

## 1A. 当前任务（08 库存模块后端）

| 任务 | 责任 | 状态 | 证据 |
| --- | --- | --- | --- |
| 08 数据库迁移（余额/流水/入库/出库/盘点/草稿锁 + 约束/索引/计数器，up/down/up） | 03 Rust 架构与数据库 | 已实现，待独立验收 | [up](migrations/20261224120000_create_inventory_module.up.sql)、[down](migrations/20261224120000_create_inventory_module.down.sql) |
| 台账、流水、入库单、出库单、盘点单后台接口与权限（`inventory:read/in/out/stocktake`） | 03 Rust 架构与数据库 | 已实现，待独立验收 | [inventory](crates/infra/src/inventory/mod.rs)、[admin.rs](crates/api/src/inventory/admin.rs) |
| 内部契约 lock/deduct/release/initial-stock 与幂等/并发防超卖 | 03 Rust 架构与数据库 | 已实现，待独立验收 | [internal.rs](crates/infra/src/inventory/internal.rs)、[api internal](crates/api/src/inventory/internal.rs) |
| 01 `InventoryGateway` 真实实现替换桩 + AC-N-25/E-25 联调测试 | 03 Rust 架构与数据库 | 已实现，待独立验收 | [gateway.rs](crates/infra/src/inventory/gateway.rs)、[inventory_gateway_tests.rs](crates/api/tests/inventory_gateway_tests.rs) |
| §8 断言测试（正常 15 / 异常 21）与迁移/约束/并发测试 | 03 Rust 架构与数据库 | 已实现（08 新增 33 项，自检 88 项全过），待独立验收 | [inventory_tests.rs](crates/api/tests/inventory_tests.rs)、[QUALITY.md](QUALITY.md) |
| 08 提交推送与远端 CI | 03 Rust 架构与数据库 | 实现提交 `2a9fccf` 已推送 `main`；CI [run 51597544482](https://github.com/hopezhongyuan/hope_rust_traeteam_1220/actions/runs/51597544482) `success`（Format / Clippy / Migration / Test 全绿） | [.github/workflows/ci.yml](.github/workflows/ci.yml)、[QUALITY.md](QUALITY.md) |

## 1B. 当前任务（05 素材模块后端）

| 任务 | 责任 | 状态 | 证据 |
| --- | --- | --- | --- |
| 05 数据库迁移（`asset_group`/`asset`/`asset_reference`/`upload_task` + 约束/索引，down/up 可逆） | 03 Rust 架构与数据库 | 已实现，待独立验收 | [up](migrations/20261224150000_create_asset_module.up.sql)、[down](migrations/20261224150000_create_asset_module.down.sql) |
| 分组、素材列表/筛选、上传凭据与完成入库、改名/移动/批量移动/软删/批量删、清理与恢复占位 | 03 Rust 架构与数据库 | 已实现，待独立验收 | [service.rs](crates/infra/src/asset/service.rs)、[admin.rs](crates/api/src/asset/admin.rs) |
| 选择器（单选/多选、上限、已选顺序、软删 409）与内部引用登记/解除（幂等、原子同步） | 03 Rust 架构与数据库 | 已实现，待独立验收 | [service.rs](crates/infra/src/asset/service.rs)、[internal.rs](crates/api/src/asset/internal.rs) |
| OSS V1 直传凭据与 HEAD/前缀校验/删除；未配置 503 不伪造成功 | 03 Rust 架构与数据库 | 已实现（真实 OSS Bucket 未联通，测试用 FakeOss），待独立验收 | [oss.rs](crates/infra/src/oss.rs)、[asset.rs](crates/domain/src/asset.rs) |
| 01 `AssetGateway` 真实实现替换桩（管理后台/分类图/主图/轮播走真实素材表）与引用补偿 | 03 Rust 架构与数据库 | 已实现，待独立验收 | [gateway.rs](crates/infra/src/asset/gateway.rs)、[service.rs（01）](crates/infra/src/product/service.rs)、[catalog.rs](crates/infra/src/product/catalog.rs) |
| 05 §8 断言（正常 12 / 异常 19）与 01 联调测试 | 03 Rust 架构与数据库 | 已实现（05 新增 42 项集成 + 5 项单元；全量 137 项通过），待独立验收 | [asset_tests.rs](crates/api/tests/asset_tests.rs)、[asset_gateway_tests.rs](crates/api/tests/asset_gateway_tests.rs)、[QUALITY.md](QUALITY.md) §8 |
| 独立验收整改 D1–D4（上传并发原子限流/批量配额、服务端解码真实宽高、01 分类引用提交失败补偿、08 盘点非 0 差异强制确认与备注） | 03 Rust 架构与数据库 | 已修复并推送 `e95e35b`；CI [run 51610047650](https://github.com/hopezhongyuan/hope_rust_traeteam_1220/actions/runs/51610047650) `success`（全量 137 项测试通过），待独立验收 | [service.rs](crates/infra/src/asset/service.rs)、[asset.rs](crates/domain/src/asset.rs)、[category.rs](crates/infra/src/product/category.rs)、[stocktake.rs](crates/infra/src/inventory/stocktake.rs)、[QUALITY.md](QUALITY.md) §9 |
| 05 提交推送与远端 CI | 03 Rust 架构与数据库 | 实现提交 `d87d066` 已推送 `main`；CI [run 51603046384](https://github.com/hopezhongyuan/hope_rust_traeteam_1220/actions/runs/51603046384) `success`（Format / Clippy / Migration / Test 全绿） | [.github/workflows/ci.yml](.github/workflows/ci.yml)、[QUALITY.md](QUALITY.md) §8 |

## 1C. 当前任务（09 设置模块后端与全线鉴权改造）

| 任务 | 责任 | 状态 | 证据 |
| --- | --- | --- | --- |
| 09 数据库迁移（6 表 + 唯一索引 + 预置角色/权限种子 + 日志只追加触发器，up/down/up） | 03 Rust 架构与数据库 | 已实现，待独立验收 | [up](migrations/20261224180000_create_settings_module.up.sql)、[down](migrations/20261224180000_create_settings_module.down.sql) |
| 登录/会话/改密/退出、失败锁定与解锁、停用/启用/重置/子账号管理 | 03 Rust 架构与数据库 | 已实现，待独立验收 | [service.rs](crates/infra/src/settings/service.rs)、[api settings.rs](crates/api/src/settings.rs) |
| 角色与权限树、预置/自定义角色保护、权限码校验与 01/05/08 全线鉴权切换 | 03 Rust 架构与数据库 | 已实现，待独立验收 | [domain settings.rs](crates/domain/src/settings.rs)、[auth.rs](crates/api/src/auth.rs)、[TECH.md](TECH.md) §11 |
| 内部接口服务凭证（`x-service-token` / `SERVICE_API_TOKEN`）替换用户会话 | 03 Rust 架构与数据库 | 已实现，待独立验收 | [inventory internal.rs](crates/api/src/inventory/internal.rs)、[asset internal.rs](crates/api/src/asset/internal.rs)、[TECH.md](TECH.md) §11.2 |
| 操作日志持久化、脱敏、只追加、筛选与只读详情 | 03 Rust 架构与数据库 | 已实现，待独立验收 | [service.rs](crates/infra/src/settings/service.rs)、[gateway.rs](crates/infra/src/settings/gateway.rs) |
| §8 断言（正常 15 / 异常 26，S-E-01 因 02 未实现未覆盖）、既有测试鉴权切换更新 | 03 Rust 架构与数据库 | 已实现（新增 37 项设置测试），待独立验收 | [settings_tests.rs](crates/api/tests/settings_tests.rs)、[TECH.md](TECH.md) §11.4 |
| fmt / clippy / migrate / 全量 test 与推送 main/CI | 03 Rust 架构与数据库 | 实现提交 `eaa0b62` 已推送 `main`；CI [run 51616751909](https://github.com/hopezhongyuan/hope_rust_traeteam_1220/actions/runs/51616751909) `success`（Format / Clippy / Migration / Test 全绿；全量 177 项测试通过），待独立验收 | [.github/workflows/ci.yml](.github/workflows/ci.yml)、[TECH.md](TECH.md) §11.5 |

## 1D. 当前任务（02 用户模块前端）

| 任务 | 责任 | 状态 | 证据 |
| --- | --- | --- | --- |
| 后台用户列表 `/admin/user`（搜索/等级/状态筛选/分页、刷新保留筛选返回状态、A3 禁用弹层与 A4 启用弹层） | 04 多端前端工程师 | 已实现并自检通过，待独立验收 | [UserListView.vue](admin-web/src/views/UserListView.vue)、[UserDisableDialog.vue](admin-web/src/components/user/UserDisableDialog.vue)、[UserEnableDialog.vue](admin-web/src/components/user/UserEnableDialog.vue) |
| 后台用户详情 `/admin/user/detail`（资料/绑定记录/积分余额/流水分页/状态审计、手机号按权限脱敏与查看审计、禁用/启用、四态与 403/404） | 04 多端前端工程师 | 已实现并自检通过，待独立验收 | [UserDetailView.vue](admin-web/src/views/UserDetailView.vue)、[users.ts](admin-web/src/api/users.ts)、[user.css](admin-web/src/styles/user.css) |
| 小程序 02 会话层（C 端 token 本地存储、7 天有效期、单飞刷新轮换、旧 token 失效、403 禁用清理、弱网刷新失败不清 token）与资料/头像上传/流水接口封装 | 04 多端前端工程师 | 已实现并自检通过，待独立验收 | [user.ts（api）](miniprogram/src/api/user.ts)、[request.ts](miniprogram/src/api/request.ts)、[session.ts](miniprogram/src/utils/session.ts) |
| 小程序 M1 `pages/login/index`、M2 `pages/profile/setup`、M3 `pages/mine/index`、M4 `pages/points/ledger`、M5 `pages/balance/ledger`（WXML/WXSS/TS + 本地 SVG 图标） | 04 多端前端工程师 | 已实现并自检通过，待独立验收 | [app.json](miniprogram/src/app.json)、[app.wxss](miniprogram/src/app.wxss)、`miniprogram/src/pages/{login,mine,profile,points,balance}/` |
| 小程序 375 浏览器预览适配（`wx.login`/`getPhoneNumber`/`chooseAvatar`/`wx.uploadFile`/存储桥接，保留既有 `#m1–#m4` 与按钮 ID，新增 `#u1–#u5` 与完整路径深链） | 04 多端前端工程师 | 已实现（预览层桥接非微信真机） | [main.ts](miniprogram/preview/main.ts)、[wxml.ts](miniprogram/preview/wxml.ts) |
| 单测、类型检查、构建与 e2e（既有 52 项 + 新增 24 项 02 项 = 76 项全绿） | 04 多端前端工程师 | 本地自检全绿，待独立质量验收 | [user.test.ts](admin-web/src/utils/__tests__/user.test.ts)、[user02.test.ts](miniprogram/src/utils/__tests__/user02.test.ts)、[user02-verify.mjs](e2e/user02-verify.mjs) |

**02 前端自决口径记录（未改冻结文档、`crates/`、`migrations/`、`TECH.md`）**：

1. 范围外不做：用户标签/分组（§1.2 明确排除）、多账号合并、人工调账、充值/提现、自助注销。派工描述提到的「标签/备注/黑名单/收货地址」按文档与已实现接口界定：标签不做；备注对应禁用 `note`（≤100 字）；黑名单对应文档内禁用/启用；收货地址无 02 接口与 §7.1 页面定义，仅按设计稿保留个人中心占位行并提示未开放，不做假页面。
2. 禁用原因取后端合法值与 §4.4 一致的「违规 / 异常交易 / 账号安全 / 其他」（设计稿弹层写「违规内容」，后端 `normalize_disable_reason` 只认「违规」，故用「违规」）。启用接口不接收请求体，A4 为纯二次确认弹层，不提交不存在的 `启用说明` 参数。
3. 设计稿列表「注册时间」起止输入在 `AdminUserListQuery` 与 TECH §12.2 中无对应参数，为避免假筛选省略该日期框（不发送后端不支持的参数、不做当前页假过滤）。
4. M4「全部 / 获得 / 消耗」：后端仅支持精确 `biz_type` 过滤不支持正负方向，「全部」按页 20 直查后端；「获得 / 消耗」按后端页（20/页）顺序拉取筛选正/负变动凑满视图页 20 条 +1 探测 `hasMore`，保证倒序与 `balance_after` 连续（见 `ledgerPage.ts` 单测）。M5 无类型筛选条与设计一致。
5. 资料保存：`/mp/me` 不返回 `version`，按后端不传版本即无条件更新口径只传 `nickname` 与可选 `avatar_object_key`（绝不直传 `avatar_url`）。M2 路由严格按 §7.1 字面路径 `pages/profile/setup`（扁平页面文件）。登录跳转：仅 `is_new_user && need_profile` 新用户进 M2，已绑定老用户（含跳过资料用户）直登回 M3，避免每次登录重复强制填资料。
6. 字号阶梯沿用仓库 `main.css`/`app.wxss` 与 `e2e` `auditVisual` 统一阶梯 `34/28/22/17/15/13/12/11/9.5/9`（02 设计稿页脚亦标注 `34/28/22/17/15/13/12/11`），所有 02 新页面通过 `auditVisual` 且无 emoji。
7. 模拟与未验证边界：微信 `jscode2session`/`getuserphonenumber` 使用后端 `WECHAT_ADAPTER=mock` 模拟口径；浏览器预览中 `wx.login`、`getPhoneNumber`、`chooseAvatar`、`wx.uploadFile` 为预览桥接模拟，**未与真实微信平台联调，微信开发者工具/扫码/真机未验证**。头像直传走后端真实 `RealOssGateway` 与后端魔数/尺寸/1:1 校验，本地联调使用本地 OSS V1 兼容存储服务（非阿里云生产 OSS Bucket）。e2e 中的测试积分/余额流水通过内部契约 `x-service-token` 写入，前端页面不调用内部接口。
## 1E. 当前任务（03 订单模块后端，含售后）

| 任务 | 责任 | 状态 | 证据 |
| --- | --- | --- | --- |
| 03 数据库迁移（12 张表 + 金额/状态/唯一/默认地址/进行中售后/日志只追加约束，up → down → up） | 03 Rust 架构与数据库 | 已实现，待独立验收 | [up](migrations/20261225150000_create_order_module.up.sql)、[down](migrations/20261225150000_create_order_module.down.sql)、`order_migration_down_then_up_reversible` |
| 地址簿、下单（10 quote → 08 锁库 → 落单）、订单列表/详情/取消/确认收货、超时取消与自动收货 | 03 Rust 架构与数据库 | 已实现，待独立验收 | [order service](crates/infra/src/order/service.rs)、[scheduler](crates/infra/src/order/scheduler.rs) |
| 支付回调（官方 v3 签名验签/AES-GCM 解密）、可配置微信支付适配层与模拟实现、退款/异常退款 | 03 Rust 架构与数据库 | 已实现（真实微信支付未联调），待独立验收 | [wechat_pay.rs](crates/infra/src/order/wechat_pay.rs)、[payment.rs](crates/infra/src/order/payment.rs) |
| 售后申请/进度/撤销、后台审核/拒绝/退货确认、48 小时提醒、部分退款与全额转已退款 | 03 Rust 架构与数据库 | 已实现，待独立验收 | [aftersale.rs](crates/infra/src/order/aftersale.rs) |
| 后台订单列表/详情/发货/运单更正/备注/取消（待支付释放、已支付仅退款不 release）与逐接口鉴权/操作日志 | 03 Rust 架构与数据库 | 已实现，待独立验收 | [admin.rs](crates/infra/src/order/admin.rs)、[api admin.rs](crates/api/src/order/admin.rs) |
| 10 营销 / 04 佣金 / 08 库存内部契约适配（08 真实同库联调；10/04 HTTP 与模拟适配未联调） | 03 Rust 架构与数据库 | 已实现（10/04 真实联调未开始），待独立验收 | [gateways.rs](crates/infra/src/order/gateways.rs) |
| §8 断言（正常 18 / 异常 23）与补充并发/幂等/约束/边界测试 | 03 Rust 架构与数据库 | 已实现（新增 52 项集成 + 7 项单元），待独立验收 | [order_tests.rs](crates/api/tests/order_tests.rs)、[TECH.md](TECH.md) §13 |
| fmt / clippy / migrate / 全量 test / e2e 与推送 main | 03 Rust 架构与数据库 | 自检通过（全量测试 284 项、e2e 76 项），提交见下 | [TECH.md](TECH.md) §13.6 |
| 03 前端（PC 后台订单列表/详情/发货/运单更正/备注/取消、售后列表/详情/同意/拒绝/退货确认与权限异常态；小程序 M1–M8 立即购买、mock 支付、订单、售后与地址簿） | 04 多端前端工程师 | 已实现并完成本地自检，待独立质量验收；真机/开发者工具与真实微信支付、10/04 真实 HTTP 业务联调未验证 | [TECH.md](TECH.md) §13.5 第 16–17 条与 §13.6、`admin-web/src/views/Order*`、`miniprogram/src/pages/order/`、`e2e/order03-verify.mjs` |

## 1F. 今晚任务（2026-12-27 晚 ~ 2026-12-28 凌晨，main `c75fa5b`）

> 提交号与结论均取自已提交的 QUALITY §11/§12、TECH §23 与 main 历史；未验证项不写成通过。

| 任务 | 责任 | 状态 | 证据 |
| --- | --- | --- | --- |
| 11 购物车需求与设计稿 v0.1（含 8 帧设计稿） | 02 产品与交互设计 | 已提交 `d3f7d17`；v0.2 按实现与负责人确认回写（本次文档同步） | [product-11-requirements.md](docs/product/product-11-requirements.md)、[product-11-design.html](docs/product/product-11-design.html)、[design-index.html](docs/product/design-index.html) |
| 11 后端：购物车 + 商品级每人限购 + 多明细下单（迁移 `20261227210000_cart_and_purchase_limit`） | 03 Rust 架构与数据库 | 已实现 `3237a87`；QUALITY §11 独立复验 119/120（唯一失败 D-11-01 低危，后已修复） | [TECH.md](TECH.md) §23、[QUALITY.md](QUALITY.md) §11 |
| 11 前端：小程序购物车、后台每人限购字段/接口/列表列、OBS-07-06 收口、`e2e/cart11-verify.mjs` | 04 多端前端工程师 | 已实现 `75589ef`（merge `a13eb57` / `650295f`）；QUALITY §11 最后一轮 7 项 6 通过（唯一不通过 D-11-FINAL-01 低危，后已修复） | [QUALITY.md](QUALITY.md) §11、[e2e/cart11-verify.mjs](e2e/cart11-verify.mjs) |
| D-11-01 修复：全不选仅作用有效项、失效行 `updated_at` 不改写 | 03 Rust 架构与数据库 | 已修复 `4ad95b3`；QUALITY §11 最后一轮独立复验通过并关闭 | [TECH.md](TECH.md) §23.2、[QUALITY.md](QUALITY.md) §11 |
| D-11-FINAL-01 修复：详情 M7 / 列表多规格 M8 加购弹层数量上限并入限购 | 04 多端前端工程师 | 已修复 `b559235`（merge `9c27557`）；QUALITY §12 定向复验 5/5 通过并关闭；e2e 223/223、定向 UI 探针 16/16、前端单测 166/166、typecheck / lint EXIT=0 | [QUALITY.md](QUALITY.md) §12、[detail.ts](miniprogram/src/pages/product/detail.ts)、[list.ts](miniprogram/src/pages/product/list.ts) |
| 03/04 两组小修：D-02-02 / O-PLT-03 / O-PLT-04 / O-05-01 / OBS-07-06 / O-02-04 | 03 Rust 架构与数据库 / 04 多端前端工程师 | 03 `096e9ab`（merge `7142a28`）、04 `9a705b0`（merge `ccf0a1f`）；QUALITY「03/04 两组小修独立复验」5/6 通过（当时 OBS-07-06 未通过，其余 5 项关闭；OBS-07-06 后由 `75589ef` 收口并在 QUALITY §11 通过关闭） | [QUALITY.md](QUALITY.md)「03/04 两组小修独立复验」、[PROJECT.md](PROJECT.md) §7 |
| 后台布局优化：后台栅格对齐、视觉层次与滚动布局（17 个 admin-web 文件） | 提交作者 `trae-agent`（分支 `feat/admin-ux-layout-20261227`，未注明具体角色） | 已入 main `7086047`（merge `37723eb`）；作为 QUALITY §11 复验基线包含，e2e 222/222 与 §12 的 223/223 通过（`fontViolations=0`），无专项验收结论 | [QUALITY.md](QUALITY.md) §11 基线说明 |
| 09 平台参数前端页面与 e2e | 04 多端前端工程师（提交作者 `traeagent`） | 已实现 `400018d`（merge `dd6e61a`，自检 e2e 196 项通过）；QUALITY 无前端独立验收证据，待前端独立验收（O-PLT-08 未覆盖 UI） | [QUALITY.md](QUALITY.md) 09 平台参数后端独立验收 |
| 05 独立复验：11 购物车后端（119/120）、最后一轮（6/7）、D-11-FINAL-01 定向复验（5/5） | 05 独立质量与安全 | 已入库 QUALITY §11（两节）与 §12；main `9fea55c`、`caf2bc0`、`c75fa5b` | [QUALITY.md](QUALITY.md) §11、§12 |

**11 购物车未验证项（不记为通过）**：微信开发者工具、真机、真实微信登录与支付、真实 OSS、Redis 多实例共享限流、压测（并发 / 吞吐 / P95 / P99 / 长稳）；仅 Chrome headless 375 预览壳与独立库 mock 适配验证。观察项（非阻断）：O-11-FINAL-01、O-11-FINAL-02、O-12-REV-01、O-12-REV-02。

## 1G. 2026-12-29 五项验收登记（main `df94782`）

> 结论、关键证据数字与未测项（真机、真实微信支付、真实 OSS、压测、生产发布与回滚，不计为通过）详见 [QUALITY.md](QUALITY.md) §19。

| 任务 | 责任 | 状态 | 关键提交 | 证据 |
| --- | --- | --- | --- | --- |
| 成长值 G-07（等级阈值/启停保存即重算存量等级） | 03 Rust 架构与数据库 | 已验收（通过） | `7b236c7` | [QUALITY.md](QUALITY.md) §19；`/home/trae/05-reverify-20261229/`（`logs/50-probe-g07-resume.log`、`logs/52-reverse-g07-fault.log`、`data/e2e-results.json`） |
| 分类页新布局（M1 按设计稿重画 + 列表 keyword 入参） | 04 多端前端工程师 | 已验收（通过） | `cc932d1` | [QUALITY.md](QUALITY.md) §19；`/home/trae/05-reverify-20261229/`（`data/e2e-results.json`、`data/probe-category-states.json`、`logs/60-probe-category-states.log`）；设计稿交接 `/home/trae/02-category-redesign-20261229/HANDOFF.txt` |
| 后台宽度与留白（左栏 200 / 三档内容宽 / 宽表冻结首列） | 04 多端前端工程师 | 已验收（有条件通过后已关闭；商品表 1440 表内横滚 74px 为负责人确认口径） | `c256b87`、`ed69a2e` | [QUALITY.md](QUALITY.md) §19；`/home/trae/05-verify-7229a4d/`（`data/probe-width-list.json`、`logs/60-probe-width-list.log`、`data/99b2c82-recon-from-99706ee.diff`）；`/home/trae/05-width-review-20261229/` |
| 时间体系统一（口径 A / TIME-A） | 03 Rust 架构与数据库 / 04 多端前端工程师 | 已验收（有条件通过后已关闭；P2-1 已关闭） | `a2677fd`、合并 `ae5df29` | [QUALITY.md](QUALITY.md) §19；`/home/trae/05-verify-7229a4d/`（`data/probe-time.json`、`data/probe-time-mp-rich.json`、`logs/61-probe-time.log`、`logs/62-probe-time-mp-rich.log`） |
| 两页独立（商品列表页与分类页彻底独立 + `product_list` 链接） | 03 Rust 架构与数据库（后端白名单）/ 04 多端前端工程师（前端） | 已验收（通过） | 后端 `99706ee`、前端 `99b2c82`、合并 `7229a4d` | [QUALITY.md](QUALITY.md) §19；`/home/trae/05-verify-7229a4d/`（`data/probe-width-list.json`、`logs/60-probe-width-list.log`、`logs/42-e2e.log`、`data/e2e-results.json`） |
| P2-1 修复与验收收口（操作日志默认日期改北京时间 / QUALITY §19 登记） | 04 多端前端工程师（修复）/ 05 独立质量与安全（复核与文档收口） | 已关闭/已入库 | 修复 `a9e192f`、文档收口 `df94782` | [QUALITY.md](QUALITY.md) §19；`/home/trae/05-verify-a9e192f/`（`logs/01-related-vitest.log`、`logs/02-npm-test.log`、`logs/03-typecheck.log`、`logs/04-lint.log`）；`/workspace/hope_rust_traeteam_1220-lkvnog9a/独立复核报告-7229a4d.md` |

## 1H. 2026-12-29 性能优化第一批（本机隔离开发自检登记）

| 任务 | 责任 | 状态 | 关键提交 | 证据 |
| --- | --- | --- | --- | --- |
| 性能优化第一批四项 + 两条 `CONCURRENTLY` 索引迁移 + README 补登（①订单列表去 N+1 前台 82→6/后台 102→7/空页 2；②`list_logs` 去 4 宽列 + 动态参数化、COUNT 实时；③前后台会话 `last_seen_at` 30 秒节流；④`list_balances` COUNT 按需 JOIN；排除计划 D15 与后续批次） | 03 Rust 架构与数据库 | 已实现、任务分支已提交并完成本机隔离库自检；**未经独立质量验收，未合并 `local/develop`，未推送/未部署** | 代码与迁移 `33fa35b`（分支 `perf/batch1-orders-logs-session-balance`，基于 `origin/main` `7bff988`；独立工作树 `C:\My_Project_Leo\TraeStage3\wt\perf-batch1`） | 本机隔离容器 `perf-batch1-pg`（PG 17.12，`127.0.0.1:55441`）与 `perf-batch1-redis`（`56381`），合成数据 22,840 订单 / 108,000 日志；`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings` 均 EXIT=0；`cargo test`：临时叠加未提交 ARM64 测试环境补丁（`1c2939c`）时 701/701 通过（含新增 11 项单测），纯 `origin/main` 测试代码下 699 通过 / 2 失败（仅与基线 `origin/main` 相同的 `reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid` 与 `plt_x_production_missing_env_and_db_fails_startup` 两个 Windows `env_clear` 缺 `SystemRoot` 环境用例）；81 场景响应 JSON 改前改后 0 差异；`list_balances` 跨页 `total` 与独立 COUNT/去重 SKU 一致、`summary` 全局口径不变；35s 稳态 700+700 次会话请求 UPDATE 由 700+700 降至 20+20（-97.14%）；两条迁移在空库全量、已有数据增量、`Migrator` undo→re-up 均验证通过（全量证据在工作树外 `C:\My_Project_Leo\TraeStage3\wt\evidence\`，口径见 [TECH.md](TECH.md) §3.1/§9.2/§11/§12.3/§13.2 与 [PROJECT.md](PROJECT.md) D-016） |

## 1I. 2026-12-30 性能第二批 2-6 素材选择器瘦身（D7-A，本机隔离自检登记）

| 任务 | 责任 | 状态 | 关键提交 | 证据 |
| --- | --- | --- | --- | --- |
| 性能第二批 2-6 素材选择器瘦身（D7-A）：零代码口径实测 `GET /admin/assets/picker` 响应字节与 gzip/网关层只读核查 + 后端可选 `compact` 参数（前端 `admin-web` 改动不在本轮，留给 04） | 03 Rust 架构与数据库 | 已实现、任务分支已提交并完成本机隔离库自检；**未经独立质量验收，未合并 `local/develop`，未推送/未部署** | 代码与测试 `814f6ba`（分支 `perf/2-6-asset-picker-compact`，基于 `origin/main` `234b71dc23f9057e24c686961197fe2d623fba9f`；独立工作树 `C:\My_Project_Leo\TraeStage3\wt\perf-2-6`） | 本机隔离容器 `perf26-pg`（`127.0.0.1:55443`）与 `perf26-redis`（`127.0.0.1:56383`），合成 230 active + 10 deleted 素材；`cargo fmt --all -- --check` EXIT=0、`cargo clippy --workspace --all-targets --locked -- -D warnings` EXIT=0；全量 `cargo test --workspace --locked --no-fail-fast -- --test-threads=4`：单元 150/0、集成 556/2、合计 706 通过 / 2 失败（仅既有 Windows `env_clear` `os error 10106` 的 `reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid` 与 `plt_x_production_missing_env_and_db_fails_startup`，未打临时补丁）；首次全量测试曾因同机并发构建致 C 盘满、Docker Desktop 崩溃中断，Docker 与容器恢复后完整复跑取得上述结果并复测快照。`compact=true` 在缩略图默认关闭下实测 `size=10`（sel 0/5/9）字节 5811/6722/7463 → 2870/3781/4522，`size=24`（sel 0/5/9）13784/14695/15590 → 6714/7625/8520，`size=1+selected_ids`（sel 1/5/9）878/1614/2347 → 589/1325/2058；`compact` 缺省/false 默认响应改前改后 60/60 快照文件与 62/62 错误/默认检查逐字节一致；后端与本地均无 JSON gzip/zstd 压缩层（详见 [TECH.md](TECH.md) §10.5，完整原始证据在工作树外 `C:\My_Project_Leo\TraeStage3\wt\evidence-2-6\`） |
| 2-6 前端接参数：`admin-web` 的 `AssetPickerDialog` 两处 `assetApi.picker` 调用传 `compact: true`，`AssetPickerQuery` 补可选 `compact?: boolean`（仅改前端，不改其它页面/后端/默认行为） | 04 多端前端工程师 | 已实现、任务分支已提交并完成本机自检；**未经独立质量验收，未合并 `local/develop`，未推送/未部署** | 前端提交（分支 `perf/2-6-asset-picker-compact`，接续 `814f6ba`；工作树 `C:\My_Project_Leo\TraeStage3\wt\perf-2-6`） | 复用既有依赖（复制主工作树根 `node_modules` 至本工作树，未重新安装）；`vue-tsc --noEmit -p admin-web/tsconfig.json` EXIT=0；`vitest run admin-web/src` 21 文件 / 137 用例全通过；`vite build` EXIT=0；`eslint` 两个改动文件 EXIT=0；弹窗内未读取被裁字段；e2e 未运行（无专用组件测试，仓库 e2e 需完整后端/DB/浏览器环境未启动），详见 [TECH.md](TECH.md) §10.5.4 |

## 1J. 2026-12-30 性能优化第二批 2-1（库存流水排序/索引 + summary 缓存，D1-A + D3-A）本机隔离开发自检登记

| 任务 | 责任 | 状态 | 关键提交 | 证据 |
| --- | --- | --- | --- | --- |
| 性能第二批 2-1（①`list_ledger` 排序 `ORDER BY l.created_at DESC, l.id DESC` + 经 CTO 拍板的选项 1 延迟关联分页 SELECT（内层 `l.id, l.created_at` 原 WHERE/ORDER BY/LIMIT/OFFSET 定位、外层按 PK `id` 回表保留原 `sku`/`product` LEFT JOIN 取齐 17 字段，COUNT/`total`/`has_more`/`retention_notice` 不变，分页 SELECT `.persistent(false)` 每次 custom plan）；②两条获批的 `no-transaction` 单条 CIC 索引迁移：`20261229120200` `idx_inventory_ledger_created_id (created_at DESC, id DESC)` 与方案 A 第二步经实测命中达标后保留的 `20261229120300` `idx_inventory_ledger_sku_created_id (sku_id, created_at DESC, id DESC)`，登记 `migrations/README.md` 23:23:23，旧索引全部保留；③`list_balances` 全局 `summary` 容量 1 单槽缓存 TTL 10s 双重检查单飞、回源失败不缓存不供过期值、`items`/`total` 实时、COUNT/items 后先释放连接再取 summary 且毒锁可恢复；④同步 `TECH.md` 与本表） | 03 Rust 架构与数据库 | **05 对 `8c1f68e` 独立复核结论为「有条件通过、无 P0」（P1 generic 计划翻转风险、P2-1 测试硬依赖 `pg_stat_statements`、P2-2 回源等待者占用池连接、P2-3 std Mutex 毒锁共四项）。03 已完成四项整改并自检门禁全过：分页 SELECT `.persistent(false)`（COUNT 保留语句缓存）默认 `auto` 下实测 60/60 custom plan（A 在 `sku_filter` 上为缓存 generic 0/60 新规划），消除 generic 缓存翻转退化风险（强制 generic 下 `default_first_page` Seq Scan 1M 行实测 70.124ms、历史 64.482ms / 05 最坏 64ms），额外规划开销在 `sku_filter` 约 +0.48~+0.53ms（预期 0.3–0.7ms 内）、其余已 custom 场景约 0~+0.13ms，COUNT 未退化；P2-1 改为按 `pg_extension`/`pg_namespace` 判断存在并按真实 schema 限定视图，缺失跳过并打印说明，无扩展临时库 `perf21_noext` 实测 5/5 通过、无 `42P01`；P2-2 实测 4 连接池冷 32 并发 acquire 恰为 33 次（热 32 并发恰为 32 次、summary 0 次），`max_connections=1` 极窄池并发不死锁，`items`/`total` 实时；P2-3 毒锁恢复并新增 2 条毒锁单测与 1 条 loader acquire 失败单测全过。最终源码门禁 fmt exit=0、clippy `-D warnings` exit=0、全量测试 712 通过 / 2 失败（与基线逐名一致的 Windows `env_clear` `os error 10106`）/ 共 714（`inventory_tests` 37/37、infra 单测 78/78）；25 场景对拍完整 JSON 0 差异、ground-truth 0 失败。当前状态为 03 整改自检完成，待 05 独立复验确认（未代 05 宣告放行）；未合并 `local/develop`，未推送/未部署** | 基础四项 `86e61f8` → 初版 PROGRESS `b6783ca` → 选项 1 代码 `7081f8b` → PROGRESS/TECH 文档 `c714597`、`b46fbfb` → 新增 `20261229120300` 索引及验证 `08372a3` → 05 复核基线 `8c1f68e`（`perf/2-1-inventory-ledger`，基线 `origin/main` `234b71d`）；05 四项整改代码/测试 `dfaca83`、文档同步见本行所在 docs 提交 | 本机隔离 `perf21-pg`（PG 17.12，`127.0.0.1:55442`）与 `perf21-redis`（`127.0.0.1:56382`）。低磁盘门禁（`DEBUG=0`、`STRIP=debuginfo`、`CARGO_BUILD_JOBS=4`，测试 `-j 4 --test-threads=4`，隔离库 `perf21_it`）在保留第 23 条迁移后完整重跑：`fmt --check` exit=0（2.29s）、`clippy --workspace --all-targets --locked -- -D warnings` exit=0（24.75s）、`cargo test --workspace --locked --offline --no-fail-fast -j 4 -- --test-threads=4` 36 套件 **708 passed / 2 failed / 710**（`exit_code=101` 仅因基线同名 2 个失败，`failed_tests_exactly_match_baseline=true`，较基线 699/2/701 净增 9 个通过全为新增测试；2 个失败 `reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`、`plt_x_production_missing_env_and_db_fails_startup` 均 `env_clear` `os error 10106`；`inventory_tests` 36/36 通过并含新索引存在断言）。`20261229120300` 迁移专项（`perf21_migrator` 非超管，故意设错 `DATABASE_URL` 验证只用 `MIGRATION_DATABASE_URL`）：空库全量 23 up 台账与磁盘版本 1:1、`indisvalid/indisready=t`、幂等 OID 不变、22→23 增量通过、事务内 down 实测 `25001` 回滚无损、autocommit down 后索引消失且 no-op 不补、按 runbook 闭环恢复回 23 版本 1:1；1M 行官方 CIC 增量 `execution_time` 842,124,900ns（0.842s）、索引体积 40,583,168B（40.58MB）。命中与收益（ABBA `A1→B1→B2→A2` 切索引、21 次 `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF) EXECUTE` 纯执行 `Execution Time` 两轮中位均值，`build_procs=0`）：`sku_filter_deep` auto 与强制 generic 下 B 态均 21/21 generic（auto 下）且 21/21 用新索引，内层 `Index Only Scan using idx_inventory_ledger_sku_created_id` `Index Cond: ((sku_id = $2) AND (created_at >= $1))` `Heap Fetches: 0`、内层无 Sort（外层仅 20 行 `quicksort Memory: 28kB`），SELECT 服务端 auto **51.386→0.571ms**、强制 generic **52.531→0.660ms**；`sku_filter_first` SELECT auto **0.191→0.072ms**（auto 因新索引使 generic 更便宜切到 21/21 缓存 generic）、强制 generic **51.330→0.116ms**；`sku_id` COUNT 走 `Index Only Scan` `Heap Fetches: 0` **49.49→1.264ms**（另一组 50.148→1.424ms）。非 `sku_id` 回归场景 auto 下均 0/21 选中本新索引且计划不变：`default_first_page` 0.120→0.067ms、`default_deep_page_200k` 10.682→11.113ms（计划相同波动 <0.5ms）、`default_deep_page_500k` 25.057→25.046ms、`biz_type_initial_deep` 12.502→12.131ms、`from_to_14d_first` 0.064→0.182ms（均 <0.2ms 亚毫秒）、`from_to_14d_deep` 1.223→1.165ms。`list_balances` 缓存 10s 边界/32 并发 summary SQL 32→1 实测不变。证据在工作树外 `C:\My_Project_Leo\TraeStage3\wt\evidence\perf-2-1\`（`mig2-verify-summary.json`、`srv6-sku-idx-summary.json`、`srv6-plans/`、`capture-comparison-skuidx.json`、`capture-with-skuidx.json`、`capture-opt1-no-skuidx.json`、`gate-summary.json`、`test-after.log`；选项 1 阶段记录 `gate-summary-opt1.json`、`srv5-abba-parsed-clean.json`）。05 四项整改专项证据（均在工作树外 `C:\My_Project_Leo\TraeStage3\wt\evidence\perf-2-1\`）：整改后最终门禁 `gate-summary.json` / `gate-summary-05fix.json` / `gate-clippy.log` / `test-after.log`（r4 门禁已归档为 `gate-summary-r4-skuidx.json` 等）；P1 ABBA 与缓存计划探测 `p1-abba/`（`A1,B1,B2,A2.json`、`*-capture.json`、`p1-abba-comparison.json`、`p1-abba-final-table.json`、`prepare-cache-summary.json`、`p1-abba/prep-plans/`、`load.jsonl`）与 `p1-plans/B1,B2/*.np_custom.plan.txt`（改前/改后二进制与源码备份在 `p1-bin/`，临时示例已不在仓库中）；P2-1 无扩展临时库验证 `p2-noext-verification.json` 与 `p2-noext-tests.log`；扩展存在时定向测试与 8 缓存单测日志 `p2-targeted-tests.log`；汇总说明 `PERF-2-1-EVIDENCE-SUMMARY.md` 第 11 节 |
## 1K. 2026-12-30 性能优化第二批 2-2 登录保护（Argon2 移出事务 + 密码校验并发保护 D5-A）本机隔离开发自检登记

| 任务 | 责任 | 状态 | 关键提交 | 证据 |
| --- | --- | --- | --- | --- |
| 性能第二批 2-2 登录保护（①`/admin/auth/login` 两阶段：事务一 `SELECT ... FOR UPDATE OF u` 只判定不存在 / 停用 / 锁定未到期（后两者及不存在均直接返回原错误码、不跑 Argon2），锁定已到期在同一事务内解锁并写 `auth.unlock` 后提交；Argon2id 移出事务并放入 `tokio::task::spawn_blocking`；事务二按 id 重新 `FOR UPDATE` 复核状态、`password_hash` 是否与刚校验的一致、失败次数与锁定是否被并发改变，再更新失败次数 / 锁定 / 清零 / 写日志，校验期间改密按登录失败处理不放行；分支差异（失败未锁定提交后 best-effort `auth.login_fail`、锁定先 `auth.login_fail` 再 `auth.lock`、`auth.unlock`/`auth.login_success` 仍在事务内）与响应结构、`must_change_password`、`permissions`、手机号脱敏全部不变；②D5-A 登录并发保护：新增 `crates/infra/src/settings/login_guard.rs`，常量 `LOGIN_VERIFY_PERMITS = 4`、`LOGIN_VERIFY_WAIT_MS = 300`（非环境变量），仅包住 Argon2 校验段，超时返回 429 `LOGIN_BUSY`，名额随 `spawn_blocking` 闭包以 `OwnedSemaphorePermit` 持有、成功/失败/超时/panic/取消均归还；不新增迁移、不改表结构、不影响其它接口、不对同账号合法并发额外限制；③新增 `crates/api/tests/login_guard_tests.rs` 5 项与 3 项闸门单测） | 03 Rust 架构与数据库 | 已实现、任务分支已提交并完成本机隔离库自检；05 独立验收「有条件通过」（1 项 P1、3 项 P2，见 `QUALITY.md` §24），已按决策 A 完成整改并追加提交，**待 05 复验；未合并 `local/develop`，未推送/未部署** | 代码与测试 `251bfff`（分支 `perf/2-2-login-guard`，基于 `origin/main` `61455ed`；独立工作树 `C:\My_Project_Leo\TraeStage3\wt\perf-2-2`）；文档同步见本行所在 docs 提交 | 本机隔离容器 `perf22-pg`（PG 17.12，`127.0.0.1:55445`，库 `perf22_it` / `perf22_bench`，已预加载 `pg_stat_statements`）与 `perf22-redis`（`127.0.0.1:56385`）；低磁盘参数 `CARGO_PROFILE_DEV_DEBUG=0`、`STRIP=debuginfo`、`CARGO_BUILD_JOBS=4`、测试 `-j 4 --test-threads=4`。门禁：`cargo fmt --all -- --check` EXIT=0、`cargo clippy --workspace --all-targets --locked -- -D warnings` EXIT=0、全量 `cargo test --workspace --locked --offline --no-fail-fast -j 4 -- --test-threads=4` **727 通过 / 2 失败（共 729，整改前首轮口径；整改后最终门禁见下方「05 独立验收后整改」）**；同一隔离环境 `origin/main` `61455ed` 基线实测 **719 通过 / 2 失败（共 721）**，净增 8 个通过全为新增测试（5 集成 + 3 单测），2 个失败逐名一致：`reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`、`plt_x_production_missing_env_and_db_fails_startup`（Windows `env_clear` `os error 10106`）；既有 `settings_tests` 42/42 通过、未改任何既有断言。首轮全量曾出现第 3 个失败 `perf21_ledger_same_microsecond_order_and_ground_truth_across_pages`（`55000 pg_stat_statements must be loaded via shared_preload_libraries`），属隔离库环境缺口而非本包回归，重建容器预加载扩展后复跑通过。实测（非推断）：并发 8 次错误密码恰好累加到 `MAX_LOGIN_FAILURES` 并锁定（`auth.lock`=1、`auth.login_fail`=8，无丢失更新）、锁定后正确密码仍 423 `ACCOUNT_LOCKED`、锁定到期自动解锁写 `auth.unlock`；校验期间改密返回 401 `BAD_CREDENTIALS`、无会话、失败次数 1（另有未改密对照账号）；4 正确 + 2 错误并发下正确密码全 200 且失败计数清零；饱和 3 轮 × 并发 32 每轮 `ok=4 busy=28`、无 500、冲击期间 `/admin/auth/me` 200、`idle_in_transaction`=0、多轮后仍可正常登录（无名额泄漏）；Argon2 执行期间对同一行 `SELECT id FROM admin_user WHERE id=$1 FOR UPDATE NOWAIT` 成功且 `idle_in_transaction`=0（行锁与连接均已释放）。前后对比（同一 harness、m=19456/t=2、pool=5、10s）：并发 8 吞吐 **14.75→15.74 次/s**、p50 515.5→497.7ms、p95 775.5→554.3ms、p99 1208.7→567.6ms、最大事务 **490→14ms**、idle-in-tx 5→2、`authenticate_ok` 34→161；并发 32 吞吐 **14.39→15.81 次/s**（905 次尝试中 160 成功、745 个 429 `LOGIN_BUSY`、0 其它错误）、p50 1940.0→310.4ms、p95 3821.0→562.8ms、p99 4270.3→584.4ms、最大事务 **509→16ms**、idle-in-tx 5→4、`authenticate_ok` 5→160；串行单请求 p50 266.8→274.9ms、p95 341.6→325.1ms（未明显变差）。`last_seen_updated=false` 为既有 30 秒节流口径（10s 窗口内不刷新），改前改后一致。完整证据在工作树外 `C:\My_Project_Leo\TraeStage3\wt\evidence\perf-2-2\`（`test-login-guard.log`、`test-infra-lib.log`、`test-settings.log`、`gate-fmt.log`、`gate-clippy.log`、`gate-test-workspace.log`、`baseline-test-workspace.log`、`bench-before.json`、`bench-after.json`、`bench-before-c32.json`、`bench-after-c32.json` 及对应 `.log`、`env.ps1`）；口径见 [TECH.md](TECH.md) §11.2/§11.3 |

**05 独立验收后整改（同一分支追加提交，未改动 `QUALITY.md`）**：按 05 §24 决策 A 完成 P1-1 与 P2-1/2/3。

- **P1-1 修复**：并发闸门准入判定**前移到事务一之前、任何查库之前**（`login()` 首行 `global_gate().acquire()`，先拿名额再做 DB 访问）；排队超 300ms 直接返回 429 `LOGIN_BUSY`，响应体与整改前逐字节一致（`details.limit=4`、`details.wait_ms=300`、无 `field`）。`verify_password_guarded` 改为接收已取得的名额并移入 `spawn_blocking` 闭包；常量 `LOGIN_VERIFY_PERMITS = 4`、`LOGIN_VERIFY_WAIT_MS = 300` 未改。
- **0 SQL / 0 事务证据（`pg_stat_statements` 前后快照，非推断）**：饱和期四个分支（不存在 / 停用 / 锁定未到期 / 正常）**全部 429**，语句数增量 **0**、事务控制语句（BEGIN/COMMIT/ROLLBACK）增量 **0**；同一测试内含非饱和期对照（同样四个分支语句数与事务数均递增），证明快照非失灵。实测输出：`saturated 429 path: sql_calls before=1288008 after=1288008 (delta 0)`、`xact_calls before=93333 after=93333 (delta 0)`；四个分支各自等满 300ms 排队窗口（304.8 / 310.2 / 311.1 / 309.0ms）。同一探针**前后对比**：整改前（HEAD `00fd43d`）饱和期 `sql_delta = 15`、`xact_delta = 8` 且返回 `401 BAD_CREDENTIALS / 403 ACCOUNT_DISABLED / 423 ACCOUNT_LOCKED / 429 LOGIN_BUSY` 混合（泄露账号存在与状态）；整改后 `sql_delta = 0`、`xact_delta = 0` 且四分支统一 429。
- **429 零副作用**：不写 `auth.login_fail`、不计失败次数、不写 `auth.unlock`（锁定账号不被免费解锁）、不签发会话、不改 `failed_count`/`locked_until`；名额归还后立即可正常登录。
- **名额全路径归还**：新增闸门单测覆盖早退路径（401/403/423）、panic、请求取消、排队超时（信号量状态不变）、排队窗口内获得，共 6 项单测全通过；集成侧覆盖校验成功 / 校验失败 / 超时 429 / 多轮压测后 4 并发全成功。
- **非饱和期全部行为回归**（新增 `login_non_saturated_semantics_and_audit_are_unchanged`）：不存在 401 `BAD_CREDENTIALS`、停用 403 `ACCOUNT_DISABLED`、锁定未到期 423 `ACCOUNT_LOCKED`（不写 `auth.unlock`、不签发会话）、失败逐次累计到 `MAX_LOGIN_FAILURES` 并锁定（`auth.lock`=1、`auth.login_fail` 条数与整改前一致）、锁定到期同事务自动解锁写 `auth.unlock`、成功后失败计数清零；校验期间改密仍按登录失败处理不放行（401、无会话、失败次数 1，未改密对照账号 200）；既有 `settings_tests` 断言未放宽。
- **P2-1**：并发错误密码改为确定性断言——按结果三分支判定：全部 429（无任何副作用）、计满上限并锁定（`failed_count == MAX_LOGIN_FAILURES`、`auth.lock`=1、401 数恰为 `MAX-1`）、或被 429 分流未达上限（`failed_count` 恰等于实际验证失败数即 401 数，且不得出现 423），不再依赖概率；本轮实测 `n401=4 n423=4 busy=0 failed=5`。
- **P2-2 / P2-3**：`TECH.md` §11.2 明确写入「闸门为进程级全局、429 可能跨账号发生、名额不跨进程共享」与「饱和期失败计数被稀释、但一旦进入流程无丢失更新」两条边界。
- **门禁（整改后最终）**：`cargo fmt --all -- --check` EXIT=0、`cargo clippy --workspace --all-targets --locked -- -D warnings` EXIT=0、`login_guard_tests` 7/7 通过、闸门单测 6/6 通过（`shop-infra` 单测 84/84）；全量 `cargo test --workspace --locked --offline --no-fail-fast -j 4 -- --test-threads=4` **732 通过 / 2 失败（共 734，38 个测试目标）**，退出码 101 仅因下述 2 个既有失败；较同一隔离环境 `origin/main` `61455ed` 基线 **719 通过 / 2 失败（共 721，37 个目标）** 净增 13 个通过全为新增测试（`login_guard_tests` 7 项集成 + 闸门单测 6 项），其余目标与基线逐目标一致（`settings_tests` 42/42、`payment_recovery_tests` 10 通过 1 失败、`platform_tests` 44 通过 1 失败），2 个失败逐名一致且均为 Windows `env_clear` `os error 10106`：`reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`、`plt_x_production_missing_env_and_db_fails_startup`；未放宽任何既有断言（`settings_tests.rs` 等既有测试文件本次未改动）。整改前后探针日志：`probe-head-429-sql.log`（改前）、`probe-after-429-sql.log`（改后），探针源码 `saturated_429_sql_probe.rs` 均在工作树外不入库。

## 1L. 2026-12-30 性能优化第二批 2-4（分析接口同键在途请求合并，D10-B）本机隔离开发自检登记

| 任务 | 责任 | 状态 | 关键提交 | 证据 |
| --- | --- | --- | --- | --- |
| 性能第二批 2-4：分析接口缓存过期瞬间回源风暴——在现有缓存层上加**同键在途请求合并**（合并键 = 现有 cache key 原文 + `actor:{role_id}:{operator_id}:{is_super}`；`watch` 状态机 + `LeaderGuard`；等待方超时 = 查询超时 + 200ms，**等待超时立即自行 `compute()` 回源且不重新登记、不再等下一轮**，仅领跑者放弃（`Abandoned`）后最多接管 1 次、超出自行回源（与 TECH.md §17.8 一致）；领跑者 panic/取消由 `Drop` 广播 `Abandoned` 并清理登记；仅覆盖 overview/goods/category/distributors/users 五条含今天路径；cache key / TTL / 降级口径不变；不做 stale-if-error；不新增迁移、不改接口契约；workspace `tokio` 增加 `sync` feature；新增 `compute_calls()` / `in_flight_len()` 计数与泄漏断言） | 03 Rust 架构与数据库 | **代码、单元测试、集成测试与文档已完成；本机门禁与隔离实测已全部完成（03 自检，未代 05 宣告放行）**；**05 复核（QUALITY.md §26）判定 P1 阻断：等待方等待超时与领跑者放弃走同一分支，超时后重新登记再等一轮（实测 ≈2×wait_timeout）；03 已整改**：`singleflight.rs` 按终态分流——等待超时立即自行 `compute()` 回源且不重新登记、不再等下一轮，仅 `Abandoned` 保持接管上限 1；新增单轮等待回归用例 `analytics::singleflight::tests::waiter_timeout_computes_after_single_wait_round`（`wait_timeout=200ms`，回源起点整改前 409ms → 整改后 215ms）；同步统一 TECH.md §17.8 与本行表述。**待 05 定向复验，未代 05 放行**（05 复核基线 `646d094`）；整改前（`97c96c1`）全量门禁自检：`fmt --check` exit=0；`clippy --workspace --all-targets --locked -- -D warnings` exit=0；`cargo test --workspace --locked --no-fail-fast -- --test-threads=2`（隔离库 `perf24_it`）37 套件 **732 passed / 2 failed / 734**，2 个失败与基线逐名一致（Windows `env_clear` `os error 10106`：`reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`、`plt_x_production_missing_env_and_db_fails_startup`），较基线 719/2/721 净增 13 个通过全为本次新增（infra 单测 8 项 + `analytics_tests` 集成 5 项）；整改后定向自检结果见证据列。分支 `perf/2-4-analytics-singleflight`，基线 `origin/main` `61455ed`；未合并 `local/develop`、未推送、未部署 | P1 整改提交（本表所在提交；前序 `97c96c1` 功能实现、`646d094` 05 复核） | 设计文档与全部门禁/实测日志（工作树外，不入库）：`C:\My_Project_Leo\TraeStage3\wt\evidence\perf-2-4\`（`DESIGN.md`、`env.ps1`、`01-fmt.log`、`02-fmt-check.log`、`03-clippy.log`（前两次失败尝试保留为 `03-clippy-attempt1-missing-llvm.log`、`03-clippy-attempt2-type-inference.log`）、`04-test-unit-analytics.log`、`05-test-workspace.log`、`06-containers.log`、`07-test-workspace-db.log`、`08-measure.log`、`09-redis-ttl.log`、`10-final-fmt-check.log`、`11-final-clippy.log`）。隔离实测（`perf24-pg` PG 17.12 `127.0.0.1:55446` + `perf24-redis` `127.0.0.1:56386`，空库仅迁移，连接池 20）：①冷缓存 64 并发同参 `compute=1`（对照组 64 个不同 actor `compute=64`）、64 份响应逐字节一致（`distinct_bodies=1`）、`in_flight=0`、仅 1 次缓存写；②同门控口径延迟：合并 p50/p95/p99 = 70.3/71.6/71.7ms，对照 303.4/315.6/315.7ms；无门控自然合并 p50/p95/p99 = 125.8/127.6/127.7ms；③8 组参数×8 并发 `compute=8`、`group_mismatch=0`；④2 个不同 actor 同参同 scope `compute=2`（合并键含 actor，不共享）；⑤命中路径 key/TTL 不变（`anl:overview:v1:2026-12-31:2026-12-31:all::0:true`、TTL 300，Redis 实测 TTL 253s）、命中不回源不重复写；⑥回源内部 DB 错误（临时改名 `orders` 后恢复）32 并发全部拿到同一份既有降级响应、未写缓存、登记清空、恢复后重试成功；⑦`query_timeout_ms=1` 降级 32 并发同一份降级响应、未写缓存；⑧领跑者 `abort` 后 4 个等待方接管返回 200、登记清空、后续可重新回源。实现与测试位置见 `crates/infra/src/analytics/singleflight.rs`、`crates/infra/src/analytics/{mod,queries,dimensions}.rs`、`crates/api/tests/analytics_tests.rs`、`TECH.md` §17.8。P1 整改定向日志（同一目录）：`12-p1-before-fix-unit.log`（整改前单轮等待回归用例失败：回源起点 **409ms** / `wait_timeout=200ms`，≈2×）、`13-p1-after-fix-unit.log`（整改后通过：回源起点 **215ms**，≈1×）、`17-p1-singleflight-unit-final.log`（singleflight 单测 8/8 通过）、`14-p1-fmt-check.log`、`15-p1-clippy.log`、`16-p1-analytics-it.log`。整改后定向自检（2026-12-31）：`cargo fmt --all -- --check` exit=0；`cargo clippy --workspace --all-targets --locked --offline -- -D warnings` exit=0；`cargo test -p shop-infra --lib --locked --offline analytics::singleflight` 8/8 通过；`cargo test -p shop-api --test analytics_tests --locked --offline -- --test-threads=2`（隔离库 `perf24_it`，容器 `perf24-pg`/`perf24-redis`）30/30 通过；全量门禁由 05 统一复跑 |

## 1M. 2026-12-31 店铺装修 P0 券链路整改（第 1 批，后端侧 + B-lite 权限）

> 本机隔离开发，基线 `origin/main = 80b6a6a`；后端工作树 `wt\fix-1-coupon` 分支 `fix/1-coupon-chain`，前端工作树 `wt\fix-1-coupon-web` 分支 `fix/1-coupon-web`；不动 `local/develop`，未推送、未合并远端。

| 段 | 责任 | 状态 | 分支/提交 | 证据 |
| --- | --- | --- | --- | --- |
| 后端：券模板选择器复用既有接口；保存/发布券引用校验（不存在/停用阻断，`第 N 个区块 · 优惠券 → #ID` 定位）；未开始/已结束仅 warning；预览与小程序同源真实券卡（`props.coupons`）；存量只读扫描（本机空清单） | 03 Rust 架构与数据库 | 已实现、05 复验通过、待合并 | `fix/1-coupon-chain`：`f7e1375`（后端主体）+ `35dc9de`（B-lite 权限整改） | [TECH.md](TECH.md) §31、[QUALITY.md](QUALITY.md) §27/§27.9（05 独立验收与复验）、[decoration_tests.rs](crates/api/tests/decoration_tests.rs)（53 passed）、[marketing_tests.rs](crates/api/tests/marketing_tests.rs)（17 passed，skip=0）；运营清单 `coupon-stock-scan-20261231.csv`（工作树外，本机 `stage_local` 0 行） |
| 前端：装修后台券模板选择器、发布校验/警告展示与区块定位、预览真实券卡、小程序券卡字段对齐（15 个前端文件，落点见 TECH §31.7） | 04 多端前端工程师 | 已实现、05 复验通过、待合并 | `fix/1-coupon-web`：功能提交 `e3afbbf`；已并入后端 `35dc9de`（merge `b9b2a37`；其后 `b8e7c5e` 仅追加 `QUALITY.md` §27.9，未改前端）；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-1-coupon-web` | [TECH.md](TECH.md) §31.7、[QUALITY.md](QUALITY.md) §27.5/§27.6/§27.9；前端单测 273 passed、typecheck/lint exit 0、e2e 验收见 QUALITY §27.6（未测项见 §27.8） |
| 权限（B-lite）：`GET /admin/marketing/coupons` 与 `GET /admin/marketing/coupons/{id}` 只读接受 `marketing:read` 或 `decoration:edit` 任一；统一判定 `can_read_coupon_templates` / `require_coupon_read`；所有写接口维持 `marketing:coupon` 不变；两者都无仍 403 并写失败日志 | 03 Rust 架构与数据库 | 已实现、05 复验通过、待合并 | `fix/1-coupon-chain`：`35dc9de` | [TECH.md](TECH.md) §31.2.1/§31.6、[QUALITY.md](QUALITY.md) §27.9（05 独立权限矩阵 48/48）、[marketing_tests.rs](crates/api/tests/marketing_tests.rs) `mkt_coupon_read_permission_b_lite_matrix`；[coupon.rs](crates/infra/src/marketing/coupon.rs)、[admin.rs](crates/api/src/marketing/admin.rs) |

## 1N. 店铺装修 P0/P1 预览与链接整改（第 2 批，前端侧）

> 本机隔离开发，基线 `origin/main = f5c2377`；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-2-preview`，分支 `fix/2-preview-links`；不动 `local/develop`、fix-1 工作树，未推送、未合并远端。

| 序号 | 改动 | 责任 | 状态 | 分支/提交 | 证据 |
| --- | --- | --- | --- | --- | --- |
| 1 | 预览默认模式由有无未发布修改决定：无修改默认线上快照，隐藏「直到点击发布」蓝条并禁用发布按钮；有未发布修改保持草稿预览 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/2-preview-links`：`981d5e3` | [TECH.md](TECH.md) §32；[DecorationPreviewView.vue](admin-web/src/views/DecorationPreviewView.vue) |
| 2 | 预览入口（编辑器与页面列表）改为新标签页打开，不丢失编辑现场 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/2-preview-links`：`981d5e3` | [TECH.md](TECH.md) §32；[DecorationEditorView.vue](admin-web/src/views/DecorationEditorView.vue)、[DecorationPagesView.vue](admin-web/src/views/DecorationPagesView.vue) |
| 3 | 发布校验补「跳转目标」：类型非空但目标为空阻断；编辑器保存与发布弹层前端双拦截，并新增发布校验项 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/2-preview-links`：`981d5e3` | [TECH.md](TECH.md) §32；[decoration.ts](admin-web/src/utils/decoration.ts)、[PublishPageDialog.vue](admin-web/src/components/decoration/PublishPageDialog.vue) |
| 4 | 抽统一 LinkPicker 组件（轮播图/图片/公告/底部导航四处共用），`coupon` 显示「优惠券」，类型集合按能力配置（底导按后端白名单不含 coupon），移除四套硬编码；切换或清空目标不残留旧目标提示 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/2-preview-links`：`981d5e3` | [TECH.md](TECH.md) §32；[LinkPicker.vue](admin-web/src/components/decoration/LinkPicker.vue)、[decoration.ts](admin-web/src/utils/decoration.ts) |
| 5 | 预览区块索引与属性标题改纯中文，不出现英文键名 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/2-preview-links`：`981d5e3` | [TECH.md](TECH.md) §32；[DecorationPreviewView.vue](admin-web/src/views/DecorationPreviewView.vue)、[DecorationEditorView.vue](admin-web/src/views/DecorationEditorView.vue) |

P1 整改（负责人定案）：① 会话存储由 sessionStorage 迁至 localStorage（旧 sessionStorage 值一次性迁移后删除；登录写入、退出与 401 清理、过期判断覆盖两种来源），保留新标签页预览；② 底部导航可选跳转类型移除 `coupon`，恢复后端白名单集合（含购物车）；③ 文档纠错：后端已对 `coupon` 缺目标在保存与发布双路径返回 400 拦截；真正缺口是券目标的存在性与停用状态未校验，列为 P2、不立项。

验证：`npm run typecheck`（admin-web + miniprogram）通过；`npm run lint` 通过；`npm run test -- --run` 38 个测试文件 / **278 passed**；`npm run build --workspace=admin-web` 通过（根 `npm run build` 中 miniprogram 因未设置 `MINIPROGRAM_API_BASE_URL` 按既有脚本退出，本轮未改小程序代码）。未执行 e2e；已知缺口按上条口径：券目标存在性与停用状态未校验为 P2、不立项。

## 1O. 2026-12-31 CI 支付测试偶发超时稳定化（仅测试，小批次）

> 本机隔离开发，基线 `origin/main = 3e2a12fa7fd5e3b3b82dc559491f23b12c7ffafb`；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-3-pay-flake`，分支 `fix/3-pay-test-flake`；只改测试、不改业务逻辑与超时语义，不动 `local/develop`，未推送、未合并远端。

| 项 | 责任 | 状态 | 分支/提交 | 证据 |
| --- | --- | --- | --- | --- |
| 稳定 `crates/infra/src/order/wechat_pay.rs` 的 `order::wechat_pay::tests::query_transaction_real_http_verifies_signature_and_maps_outcomes`（CI 三次红灯，最近 push run 52937691904）：正常查单分支超时余量由 120ms 放大为 5s；超时映射断言单独切换为 500ms 短超时，并对 10s 显式长延迟脚本断言 `PAYMENT_QUERY_TIMEOUT`（9.5s 确定差距）；未删断言、未 ignore、未加重试、未改生产默认超时语义（`WECHAT_PAY_QUERY_TIMEOUT_MS=10000`） | 03 Rust 架构与数据库 | 已实现、本机自检与门禁完成；**待 05 独立验收**；未合并 `local/develop`，未推送/未部署 | 代码 `fix/3-pay-test-flake`：`1bf870f`（仅该测试文件 +6/-2）；文档同步见本行所在提交 | 证据目录（工作树外）`C:\My_Project_Leo\TraeStage3\wt\evidence\fix-3-pay-flake\`：改动前 `01-baseline-seq-30.log`（顺序 30/30 通过）、`02-baseline-stress-summary.log`（48 并发进程 ×4 波共 192 次：**172 通过 / 20 失败**，失败全为 `PAYMENT_QUERY_TIMEOUT`，17 次在原 1641 行首查 `.unwrap()`、3 次在原 1654 行次查 `.unwrap()`，明细 `02-baseline-stress-failure-index.txt`、`02-baseline-stress-failures.log`）；改动后 `04-after-seq-30.log`（30/30）、`05-after-stress-summary.log`（同压测 **192/192**）、`06-after-lib-test-threads-32-x10.log`（`cargo test -p shop-infra --lib -- --test-threads=32` 10 轮每轮 93 passed / 0 failed）；门禁 `10-gate-fmt.log` EXIT=0、`11-gate-clippy-shop-infra.log`（`cargo clippy -p shop-infra --all-targets --locked -- -D warnings`）EXIT=0、`12-gate-test-workspace.log`（隔离 PG 17.12 容器 `fix3pay-pg`，`cargo test --workspace --locked --no-fail-fast -j 4 -- --test-threads=4`）**750 passed / 2 failed / 752（38 个测试目标，skip=0）**；基线同环境同命令 `14-baseline-test-workspace-rerun.log`（`3e2a12f` 只读源码副本，**750 passed / 2 failed / 752**）与本批改后逐项一致 |

**基线固定失败同名同因（改前改后一致，文件不在本批 diff）**：① `reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`（`crates/api/tests/payment_recovery_tests.rs:1325`，CLI 子进程 `env_clear()` 后连库 `无法加载或初始化请求的服务提供程序。 (os error 10106)`）；② `plt_x_production_missing_env_and_db_fails_startup`（`crates/api/tests/platform_tests.rs:1957`，子进程 stderr `Os { code: 10106 }`）。

**同文件/同包同类紧超时盘点（仅登记，未擅改）**：本文件其余单测无时间/超时依赖（`MockWechatPayGateway::set_query_timeout` 的 60s sleep 无单测使用）；同包（`shop-infra`）其他文件存在同类时序敏感用例，本批未改：`cache.rs::tests::redis_cache_roundtrips_over_resp`（生产 `REDIS_TIMEOUT=400ms` 包住本机回环 mock RESP 命令）、`analytics/singleflight.rs::tests::waiter_timeout_computes_after_single_wait_round`（`wait_timeout=200ms` 且断言回源起点 `< 300ms`）、`settings/login_guard.rs::tests::gate_limits_concurrency_to_permits_and_times_out`（等待 `300ms`，上界 `< 1300ms`）及 `gate_grants_permit_to_queued_waiter_within_window` / `gate_returns_permit_when_holder_is_cancelled`（50ms sleep 与 300ms 窗口）、`inventory/balance.rs::tests::perf21_summary_cache_32_concurrent_cold_start_calls_loader_once` / `perf21_summary_cache_double_checked_locking_staggered_arrivals_during_refresh`（80/120ms 模拟回源与 20ms 错峰）。另登记本轮基线全量首跑偶发 `anl_perf_2_4_t2_64_concurrent_8_param_groups`（`crates/api/tests/analytics_tests.rs:5690`，64 并发下 1 次 HTTP 500；重建空库重跑通过，不在本批范围，未改）。

## 1P. 2026-12-31 性能优化第二批 2-5 小程序商品列表价格排序下沉同库 SQL（方向 7，D8-A）

> 本机隔离开发，基线 `origin/main = b1fe82aff7b027ac767434095b05cd39288b4d66`；工作树 `C:\My_Project_Leo\TraeStage3\wt\perf-2-5`，分支 `perf/2-5-price-sort`；证据目录（工作树外）`C:\My_Project_Leo\TraeStage3\wt\evidence-2-5\`；基线只读副本 `C:\My_Project_Leo\TraeStage3\wt\perf-2-5-baseline`（detached `b1fe82a`）。不动 `local/develop`，未推送、未合并远端，未部署。

| 任务 | 责任 | 状态 | 关键提交 | 证据 |
| --- | --- | --- | --- | --- |
| 性能第二批 2-5（D8-A，负责人定案 A）：`list_products_mp` 的 `price_asc`/`price_desc` 在 `realtime_inventory.is_some()` 时改为单条 SQL「`candidates`（窄列，MATERIALIZED，内调 `push_mp_filters`）→ `sellable`（候选范围内 `sku.deleted_at IS NULL AND price_cents IS NOT NULL` JOIN `inventory_balance` 且 `(on_hand-locked)>0`，`GROUP BY product_id` 取 `MIN(price_cents)`）→ `page_ids`（`COALESCE(可售最低价, price_min_cents)` ASC/DESC NULLS LAST、`published_at DESC NULLS LAST`、`id DESC`，LIMIT/OFFSET）→ 按 `page_ids` 排序键回表本页商品」；`realtime_inventory` 非 Some 的原 Rust 全量排序分支与 `FakeInventory` mock 用例保留不改；COUNT/`total`/`has_more`/分页参数/响应字段一律不变；**本批不新增索引/迁移**：原拟新增的 `20261229120400 idx_sku_active_product_price` 经隔离库实测在 20k 商品合成数据下收益接近零（仅在候选 ≤30 时被选中，`EXPLAIN ANALYZE` 7.941ms vs 无新索引走既有 `idx_sku_product` 7.727ms 代价等价），按定案 A 已删除该迁移与 README 登记，旧索引不变，提速来自 SQL 下沉（窄 CTE + 本页回表）；已知并接受边界：该分支库存子查询 DB 报错由旧「降级按 `price_min_cents` 返回 200 + `inventory_connected=false`」变为 500；同步 `TECH.md` §33（§3.1 无新增迁移）与 `migrations/README.md`（恢复原状） | 03 Rust 架构与数据库 | 已实现、定案 A 整改完成、本机隔离库自检与门禁重跑通过；**待 05 独立验收**；未合并 `local/develop`，未推送/未部署 | 初版实现 `2ce139fa200cef60c3c9385507258f4432cc708e` + 定案 A 整改（删除迁移文件、文档改为不新增索引）见本行所在提交（分支 `perf/2-5-price-sort`，基线 `origin/main` `b1fe82a`） | 本机隔离容器 `perf25-pg`（PG 17.12，`127.0.0.1:55448`，库 `perf25_it`/`perf25_mig2`/`perf25_bench`）。门禁（定案 A 后重跑）：`cargo fmt --all -- --check` EXIT=0；`cargo clippy --workspace --all-targets --locked --offline -- -D warnings` EXIT=0；全量 `cargo test --workspace --locked --offline --no-fail-fast -j 4 -- --test-threads=4` **38 目标 756 passed / 2 failed / 758**，同环境基线只读副本 `b1fe82a` **750 passed / 2 failed / 752**，两轮失败逐名同因：`reconcile_payment_cli_end_to_end_idempotent_mismatch_unpaid`、`plt_x_production_missing_env_and_db_fails_startup`（Windows `env_clear` `os error 10106`），净增 6 个通过全为本次新增（`infra` 纯单测 3 项 + `product_mp_tests` 集成 3 项，既有 8 项 mock/Rust 分支用例与断言未改，`product_mp_tests` 11/11）。等价性：`price_sort_sql_sellable_min_nulls_ties_fallback_and_exclusions` 覆盖可售最低价/回退 `price_min_cents`/同价按 `published_at` 与 `id`/`NULLS LAST`（升序与降序）/软删与下架排除/页面库存字段，`price_sort_sql_pagination_has_more_and_offset_beyond` 覆盖分页/空页/offset 超出/`has_more`，`price_sort_sql_applies_category_and_keyword_filters` 覆盖过滤；另在 `perf25_bench`（无新索引状态）上基线二进制与改后二进制 6 场景响应体 `sha256` 逐一完全一致（`07-bench-baseline.json`/`17-bench-after-noindex.json`）。无新索引核验：`perf25_bench` 删除新索引后 EXPLAIN 全量/分类仍为 `top-N heapsort + product_pkey 回表 20 行`，关键词 10 候选走既有 `Bitmap Index Scan on idx_sku_product`（`16-explain-new-noindex.log`）；空库从零 `migrate`（`perf25_mig2`）**23 条、`max(version)=20261229120300`**、`idx_sku_active_product_price` 不存在、`sku` 索引集合仍为 `idx_sku_product/sku_pkey/uk_sku_code`、历史 4 条性能索引保留（`18-fresh-migrate-23.log`）。定向前后耗时（同库同参数、无新索引、HTTP 墙钟、warmup 3 + 20 次中位数）：`price_asc` 全量第 1 页 **731.782→66.169ms（-91.0%）**、第 50 页 **698.614→63.304ms（-90.9%）**、`price_desc` 全量第 1 页 **726.119→65.823ms（-90.9%）**、分类 9003 **67.300→36.627ms（-45.6%）**、关键词 0012 **42.197→45.802ms**（同计划噪声范围，均走 `idx_sku_product`）、对照 `comprehensive` **28.202→29.455ms**（噪声范围，响应体一致）；属本机隔离合成数据定向对比，非生产压测。风险/未测项：库存子查询 DB 报错 500 为已接受口径变化；未做生产/真实数据规模压测与并发压测；未改前端；本批无迁移；未测真实 `local/develop` 合并后回归（未合并）。完整证据：`C:\My_Project_Leo\TraeStage3\wt\evidence-2-5\`（`01-unit-mp.log`、`02-it-product-mp.log`、`07-bench-baseline.json`、`10-explain-kw-without-index.log`、`16-explain-new-noindex.log`、`17-bench-after-noindex.json`、`18-fresh-migrate-23.log`、`19-gate-fmt-final.log`、`20-gate-clippy-final.log`、`21-gate-test-workspace-final.log`、`15-baseline-test-workspace.log`、`seed_bench.sql`、`bench_mp.py`） |

## 1Q. 2026-12-31 PC 后台店铺装修五类 P1 体验整改（前端侧）

> 本机隔离开发，基线 `origin/main = 5304e723b0d1a539cc5f9e34e26c6643952b855d`；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-3-ux`，分支 `fix/3-ux-p1`；不动 `local/develop`，未推送、未合并远端，不改 Rust 后端与接口契约，不新增依赖与迁移。

| 类别 | 改动 | 责任 | 状态 | 分支/提交 | 证据 |
| --- | --- | --- | --- | --- | --- |
| 1 商户界面去技术黑话与调试入口 | 装修各页/弹层清理 `05 素材`、`01 分类/商品`、`06 店铺/底部/条款`、`DEC-E-xx`、`BANNER_IMAGES_REQUIRED` 等错误码原文与 `idempotency_key` 等实现术语；错误文案改商户可懂、错误码以 `错误码：...` 次级展示；技术说明收进「技术详情」折叠区；「异常与边界态」移出装修导航，路由需 `VITE_SHOW_DECORATION_STATES=1` 或 `?qa=1` 才渲染；同步清理分类/素材中心等入口的编号标签 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/3-ux-p1`（本行所在提交） | [TECH.md](TECH.md) §34；[decoration.ts](admin-web/src/utils/decoration.ts)、[navigation.ts](admin-web/src/utils/navigation.ts)、[App.vue](admin-web/src/App.vue)、[decorationUx.test.ts](admin-web/src/utils/__tests__/decorationUx.test.ts) |
| 2 定位真滚动并高亮 | 结构列表选中、预览页「定位」、`?block=&coupon=` 深链统一走 `locateBlock`：画布滚动容器居中滚动到区块并加 `is-located` 高亮，属性面板滚动/聚焦具体字段，券项高亮；预览/列表定位携带 `field` 查询 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/3-ux-p1`（本行所在提交） | [DecorationEditorView.vue](admin-web/src/views/DecorationEditorView.vue)、[DecorationPreviewView.vue](admin-web/src/views/DecorationPreviewView.vue)、[DecorationPagesView.vue](admin-web/src/views/DecorationPagesView.vue)、[decoration.ts](admin-web/src/utils/decoration.ts) |
| 3 区块拖拽排序与任意位置插入 | 结构列表支持 HTML5 拖拽排序（`moveBlockTo`），保留上移/下移兜底；区块库新增插入位置选择，结构项提供「下方插入」，`insertBlockAt` 支持 0..length 任意位置并保持保存顺序与后端一致 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/3-ux-p1`（本行所在提交） | [DecorationEditorView.vue](admin-web/src/views/DecorationEditorView.vue)、[decoration.ts](admin-web/src/utils/decoration.ts) |
| 4 发布校验可执行与字段级即时校验 | `buildPublishChecks` 改为逐项输出「第 N 个区块 · 类型 · 具体对象 · 原因」并带 `blockIndex/field/couponTemplateId`；发布弹层/预览/列表逐条列出未通过项与定位按钮；存在未通过项时确认发布按钮禁用并提示；编辑器各字段输入/失焦/选择后即时提示并标红，定位时高亮到具体字段 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/3-ux-p1`（本行所在提交） | [PublishPageDialog.vue](admin-web/src/components/decoration/PublishPageDialog.vue)、[DecorationPreviewView.vue](admin-web/src/views/DecorationPreviewView.vue)、[DecorationEditorView.vue](admin-web/src/views/DecorationEditorView.vue) |
| 5 弹层焦点与链接/导航字数 | 新增 `vFocusTrap` 指令：弹层打开焦点移入、Tab 在弹层内循环、Esc 关闭、关闭归还焦点，覆盖装修页与选择器/发布/版本弹层；P1-1 修复：`getFocusableElements` 排除 display:none/visibility:hidden/零尺寸/disabled/tabindex=-1/aria-hidden 祖先，focus() 失败自动尝试下一个；素材选择器隐藏 file input 加 `aria-hidden` + `tabindex="-1"`；「看小程序」改为 `VITE_MP_PREVIEW_URL` 可配置地址，未配置或为 localhost 时显示明确占位；底部导航文字输入即时提示 6 字上限并阻断超限保存/发布 | 04 多端前端工程师 | 已实现；05 验收 P1-1 已修复待复验 | `fix/3-ux-p1`（本行所在提交） | [dialogFocus.ts](admin-web/src/utils/dialogFocus.ts)、[AssetPickerDialog.vue](admin-web/src/components/assets/AssetPickerDialog.vue)、[MiniProgramLink.vue](admin-web/src/components/decoration/MiniProgramLink.vue)、[DecorationNavView.vue](admin-web/src/views/DecorationNavView.vue) |

验证：`npm run typecheck`（admin-web + miniprogram）通过；`npm run lint` 通过（0 errors / 0 warnings）；`npm test` **39 个测试文件 / 285 passed**（`decorationUx.test.ts` 7 项，含 P1-1 素材选择器 Tab 困守用例；`decoration06.test.ts` 14 项；`navigation.test.ts` 5 项）；`npm run build --workspace=admin-web` 通过。未执行浏览器端 e2e/真机；未验证项见 TECH §34.4、P1-1 修复记录见 TECH §34.5。

## 1S. 2026-12-31 PC 后台店铺装修 P2 八条整改（前端侧）

> 本机隔离开发，基线 `origin/main = cd42c1832981040b1705c35e8289dfd925418a9e`；工作树 `C:\My_Project_Leo\TraeStage3\wt\fix-4-ux`，分支 `fix/4-ux-p2`；不动 `local/develop`，未推送、未合并远端；只改 admin-web 前端与文档，不改 Rust、接口契约、迁移与依赖。

| 走查条目 | 改动 | 责任 | 状态 | 分支/提交 | 证据 |
| --- | --- | --- | --- | --- | --- |
| 1 术语统一 | 装修可见文案统一「微页面」；「保存草稿」→「立即保存」并保留「草稿已自动保存 HH:mm:ss」；「直接发布」→「发布…」；列表「发布页面」、导航「发布导航」 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/4-ux-p2`（本行所在提交） | [TECH.md](TECH.md) §35.2、[DecorationEditorView.vue](admin-web/src/views/DecorationEditorView.vue)、[DecorationPagesView.vue](admin-web/src/views/DecorationPagesView.vue) |
| 2 编号 1 基 | 左栏结构标题/画布角标/预览区块标签/右侧第 N 个/校验文案保持 1 基；定位 URL `block` 仍 0 基不改定位行为 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/4-ux-p2`（本行所在提交） | [decorationP2.test.ts](admin-web/src/utils/__tests__/decorationP2.test.ts)、[decoration.ts](admin-web/src/utils/decoration.ts) |
| 3 发布校验统一 | 列表与编辑器共用 `PublishPageDialog` + `buildPublishChecks`（券按张拆开、每条带定位），无列表侧合并版「优惠券引用存在且启用」；列表打开弹层刷新引用券缓存，两侧确认发布可用状态一致 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/4-ux-p2`（本行所在提交） | [PublishPageDialog.vue](admin-web/src/components/decoration/PublishPageDialog.vue)、[DecorationPagesView.vue](admin-web/src/views/DecorationPagesView.vue)、[decorationP2.test.ts](admin-web/src/utils/__tests__/decorationP2.test.ts) |
| 4 单图模式 | 面板计数 `x / 1`；单图打开单选选择器（无「多选 · 最多 10 张」与顺序角标）只回填 1 张；切双列才多选 10 张并显示顺序角标 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/4-ux-p2`（本行所在提交） | [AssetPickerDialog.vue](admin-web/src/components/assets/AssetPickerDialog.vue)、[DecorationEditorView.vue](admin-web/src/views/DecorationEditorView.vue) |
| 5 预览来源 | 列表 `from=pages`、编辑器 `from=editor&block=当前区块`；预览返回按来源显示「返回列表」/「返回编辑」并跳对目标 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/4-ux-p2`（本行所在提交） | [DecorationPreviewView.vue](admin-web/src/views/DecorationPreviewView.vue)、[decoration.ts](admin-web/src/utils/decoration.ts) |
| 6 预览未发布 | 徽标简化为「未发布」；线上空态「该页面尚未发布」+「发布后，这里会显示小程序线上效果。当前草稿仅后台可见。」；`PAGE_NOT_PUBLISHED` 等收进「技术详情」折叠，正文无 404 与 DEC-E-01/E-02 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/4-ux-p2`（本行所在提交） | [DecorationPreviewView.vue](admin-web/src/views/DecorationPreviewView.vue) |
| 7 版本历史 v0 | `current_version_no` 为 0/空显示「尚未发布」，有版本保持「当前线上 vN」（仅前端映射） | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/4-ux-p2`（本行所在提交） | [VersionsDialog.vue](admin-web/src/components/decoration/VersionsDialog.vue)、[decoration.ts](admin-web/src/utils/decoration.ts) |
| 8 操作密度与字号 | 左栏常驻拖拽手柄 + 「更多」菜单；右侧属性面板唯一一套操作且删除前分隔；列表下线/删除收进更多菜单并保留二次确认；11px→12px、浅灰 `#8e8e93`→`#6e6e73`、12/13/14 字号节奏 | 04 多端前端工程师 | 已实现、待 05 验收 | `fix/4-ux-p2`（本行所在提交） | [decoration.css](admin-web/src/styles/decoration.css)、[DecorationEditorView.vue](admin-web/src/views/DecorationEditorView.vue)、[DecorationPagesView.vue](admin-web/src/views/DecorationPagesView.vue) |

验证：`npm run typecheck`（admin-web）通过；`npm run lint` 通过（0 errors / 0 warnings）；`npx vitest run` **23 个测试文件 / 166 passed**（新增 `decorationP2.test.ts` 14 项；既有 `decorationUx.test.ts` 7 项、`decoration06.test.ts` 14 项等全部通过）；`npm run build --workspace=admin-web` 通过。未执行浏览器 e2e/真机/开发者工具；P1 成果保持（焦点困守与 Esc、定位滚动高亮、拖拽排序与任意插入、发布校验逐条定位与按钮禁用、底导字数即时校验、黑话清理）；风险与未测项见 TECH §35.5（既有 e2e 脚本需先点开更多菜单再操作，本轮未改 e2e）。

复验整改（05 复核 QUALITY §33：6 条完全通过、2 条部分通过、无 P0/P1，需修 D1–D4；保留 05 的 `QUALITY.md` 与 `e2e/decoration06-verify.mjs` 改动不动）：

| 编号 | 整改 | 责任 | 状态 | 分支/提交 | 证据 |
| --- | --- | --- | --- | --- | --- |
| D1 | 「更多」菜单 Esc / 点外部 / 执行动作后焦点归还对应「更多」按钮；上移/下移/复制按动作后新索引定位，目标已变回退就近可聚焦元素（编辑器与列表一致） | 04 多端前端工程师 | 已实现、待 05 定向复验 | `fix/4-ux-p2`（本行所在提交） | [dialogFocus.ts](admin-web/src/utils/dialogFocus.ts) `restoreFocusTo`、[DecorationEditorView.vue](admin-web/src/views/DecorationEditorView.vue)、[DecorationPagesView.vue](admin-web/src/views/DecorationPagesView.vue) |
| D2 | 菜单项触发弹层（删除区块、下方插入、列表下线/删除）关闭后焦点回到触发「更多」按钮；`vFocusTrap` 支持 `returnFocus` 解析并保留既有函数绑定兼容 | 04 多端前端工程师 | 已实现、待 05 定向复验 | `fix/4-ux-p2`（本行所在提交） | [dialogFocus.ts](admin-web/src/utils/dialogFocus.ts)、[DecorationEditorView.vue](admin-web/src/views/DecorationEditorView.vue)、[DecorationPagesView.vue](admin-web/src/views/DecorationPagesView.vue) |
| D3 | 左栏/列表菜单展开后 `scrollIntoView({block:'nearest'})` 自动滚入可视区；左栏菜单内联展开不被滚动容器裁剪 | 04 多端前端工程师 | 已实现、待 05 定向复验 | `fix/4-ux-p2`（本行所在提交） | [DecorationEditorView.vue](admin-web/src/views/DecorationEditorView.vue)、[DecorationPagesView.vue](admin-web/src/views/DecorationPagesView.vue)、[decoration.css](admin-web/src/styles/decoration.css) |
| D4 | 预览线上空态改「该微页面尚未发布」；`status==='offline'` 区分显示「该微页面已下线」；预览可见文本无裸「页面」，补单测覆盖 | 04 多端前端工程师 | 已实现、待 05 定向复验 | `fix/4-ux-p2`（本行所在提交） | [DecorationPreviewView.vue](admin-web/src/views/DecorationPreviewView.vue)、[decorationP2.test.ts](admin-web/src/utils/__tests__/decorationP2.test.ts) |

复验整改后验证：`npm run typecheck`（admin-web）exit 0；`npm run lint` exit 0（0 errors / 0 warnings）；`npm test` **40 个测试文件 / 303 passed**（`decorationP2.test.ts` 18 项，含 `restoreFocusTo` 纯函数用例与 D1–D4 断言；`decorationUx.test.ts` 7 项、`decoration06.test.ts` 14 项全过）；`npm run build --workspace=admin-web` 通过（`index-DdgFiO9A.js` 1,355.54 kB）。未跑浏览器 e2e，D1–D3 真实焦点与滚动定位待 05 定向复验（见 TECH §35.6）。

## 1T. 2027-01-01 PC 后台体验整改第一批（P0 + 全局弹层键盘 + 伴随项，前端侧）

- 范围：走查报告（`wt/audit-20270101/report.html`）G-01、A-02/I-01、G-02、U-01、P-01/G-03 文案研发化、M-01、I-02、S-02、S-03（部分）、G-09（部分）；分支 `fix/ux-p0-clean`，基线 `origin/main` `35e1207`，工作树 `wt/ux-p0`，仅改 `admin-web`。
- 落点详见 [TECH.md](TECH.md) §36。内部验收 5 页与探测/越权/幂等验证/选择器测试入口改为仅超级管理员可见且默认隐藏（侧边栏「内部验收」显式开关，代码保留不删）；全部非装修弹层接入 `v-focus-trap`（Esc 关闭、焦点进入/循环/归还、dialog 语义），装修侧行为未改；用户列表筛选/搜索/翻页清空已选并禁用批量操作；多页面研发口吻文案与错误码/权限码/幂等键清理并收进超管「技术详情」。
- 验证：typecheck 通过；lint 0 errors/0 warnings；根目录全量 `npm test` 40 文件 / 303 用例：302 通过、1 失败（`platform.test.ts` 证书时间夹具在 2027-01-01 过期，基线主仓库同失败，既有问题，未改测试）；admin-web build 通过。
- 状态：待 05 独立验收（含浏览器弹层键盘与内部验收入口复验）；未推送、未合并。
- 留第二批：G-09 导航「概览」更名；S-03 平台参数按业务分组完整重命名与折叠结构；个别页面次要研发口吻文案；内部验收页正文改写。

## 1U. 2027-01-02 05 复验整改 4 项（P2-01 / P2-02 / P2-03 / 测试夹具时间漂移，前端侧）

- 落点详见 [TECH.md](TECH.md) §37：会员等级页 `member_count` 字段名改商户语言并收进超管「技术详情」；库存入库/出库/盘点单据错误横幅移除错误码原文并收进超管「技术详情」、盘点残留 `SNAPSHOT_STALE` 改商户提示；`/admin/decoration/states` 纳入内部验收口径（仅超管且显式开启「内部验收」可访问，普通账号直访 403，5 个探测按钮门控，代码保留）；`platformFixtures.ts` 证书夹具改为相对当前时间动态生成，不改业务代码与断言。
- 验证：typecheck 通过；lint 0 errors/0 warnings；根目录全量 `npm test` **40 文件 / 303 用例全部通过**；admin-web build 通过。
- 状态：待 05 定向复验（含浏览器直访 `/admin/decoration/states?qa=1` 与库存错误横幅）；未推送、未合并。
- P2-04 残留已补：`NewStocktakeDialog.vue` 错误码收进仅超管「技术详情」折叠区（详见 [TECH.md](TECH.md) §37 补充）；全量测试 303 全过。
- 后续批次 P3（本批不动，仅登记）：装修「发布页面」弹层 Esc 后焦点落在 main 而非触发按钮；超管新开会话直访内部页时 403 文案误用普通账号措辞。

## 1V. 2027-01-02 PC 后台体验整改第二批（P1 纯前端项，前端侧）

- 落点详见 [TECH.md](TECH.md) §38：G-04 宽表操作列 sticky + 商品/优惠券列宽压缩至 1440 容器内、库存表容器改横向滚动；G-05 非装修样式与内联小字 11→12px、9–10.5→11px，文字变量加深至对比度 ≥4.5:1；G-06 商品列表紧凑模式、角色权限树滚动、经营总览锚点与折叠、平台参数底部说明折叠；G-07 新增 `DateTime24Input` 24 小时制北京时间组件替换 4 处原生时间输入，日期输入防截断，订单/售后加今天/近 7 天/近 30 天快捷区间；G-08 空态组件支持原因+下一步并补齐各列表；P-02 商品字段语义/单位与占位；P-03 分类页实现词与 ID 清理；P-04 基线已处理并复核；O-01/O-02 订单售后文案与权限置灰；O-03 KPI hover/箭头；I-03 盘点提示与规则弹层；M-05 发放记录系统操作人/用户列；D-02 危险操作红色分组；D-03 统计卡 hover/箭头；A-03 导出中心提示；S-04 角色下拉与初始密码提示；G-10 顶栏单级与规则弹层去交互提示；G-13 登录/改密安全说明。
- 跳过/保留：G-12（含 O-03 默认近 30 天）、S-01~S-03、M-01~M-04、D-01、A-01~A-02、I-02、P-01 等需口径/后端或不在本批列表，未改；G-03 错误码映射已按 05 复验阻断在 §1W 修复；D-02 未做「更多」折叠菜单（既有 e2e 直接点击依赖），改为危险操作分组+红色。
- 验证：typecheck 通过（admin-web + miniprogram）；lint 0 errors / 0 warnings；根目录全量 `npm test` **40 文件 / 303 用例全部通过**；admin-web build 通过（299 modules）。未跑浏览器/e2e/真机，真实渲染待 05 独立复验。
- 状态：工作树 `wt/ux-p1`，分支 `fix/ux-p1-batch2`，基线 `origin/main = 686012d7f639bd30e185093f5bc47d6031e5713b`；未推送、未合并、未动 `local/develop`、未改 `QUALITY.md`。

## 1W. 2027-01-02 G-03 复验阻断修复（商户可见正文去码，前端侧）

- 落点详见 [TECH.md](TECH.md) §39：新增 `utils/merchantError.ts` 统一清洗 HTTP 状态码/英文错误码/权限码/幂等键；修复营销等级/社区/兑换/优惠券、订单发货/取消/售后时间线、分销、商品批量、标签、自助重置、素材上传、API 兜底、经营分析错误态与装修各页可见「错误码」展示（仅超管技术详情折叠区保留）。
- 单测同步更新并加强负向断言（marketing/order/distribution/productBatch/tag/selfReset/assetUpload），未删除或放宽断言。
- 验证：typecheck 通过；lint 0 errors / 0 warnings；根目录全量 `npm test` **40 文件 / 303 用例全过**；admin-web build 通过。
- 遗留：`e2e/marketing10-verify.mjs:199`、`e2e/product-batch-verify.mjs:346` 仍断言旧含码文案（e2e 不在本次允许改动范围，需 QA 更新）；未推送、未合并、未动 `local/develop`、未改 `QUALITY.md`。

## 2. 业务模块状态

| 模块 | 需求版本 | 状态 | 责任 |
| --- | --- | --- | --- |
| 01 商品 | v0.5 | 后端主链路已实现，待独立验收；PC 后台与小程序前端已实现并完成本地自检（待独立验收；微信开发者工具/真机未验证）；实现口径/偏差 13 项已确认（2026-12-24，见 [TECH.md](TECH.md) §3.4、§8.3）；F-01 已修复 | 03 Rust 架构与数据库 / 04 多端前端工程师 |
| 02 用户 | v0.5 | 后端已实现（`f65ddb2`，TECH §12），待独立验收；PC 后台用户列表/详情/禁用启用与小程序 M1–M5 前端已实现并通过本地自检（待独立质量验收；微信授权为 mock 模拟，真实微信/真机与生产 OSS 未联通） | 03 Rust 架构与数据库 / 04 多端前端工程师 |
| 03 订单 | v0.4 | 后端已实现（含售后；08 真实内部契约、微信支付官方协议适配与模拟实现未真实联调；10/04 真实联调未开始），待独立验收；PC 后台订单/售后与小程序 M1–M8 前端已实现并通过本地自检（支付走 mock 适配 + 本地签名回调桥，10 本地 HTTP 模拟；真机/微信开发者工具与真实微信、10/04 真实联调未验证）；11 购物车多明细下单已由 `3237a87` 扩展 `items[]`（见 §1F） | 03 Rust 架构与数据库 / 04 多端前端工程师 |
| 04 分销员 | v0.4 | 未开发 | 未派工 |
| 05 素材 | v0.4 | 后端已实现（含 01 真实网关联调），待独立验收；05 前端页面未在本任务范围 | 03 Rust 架构与数据库 |
| 06 装修 | v0.4 | 后端已实现（`6cf48f3`，TECH §15）待独立验收；PC 后台装修 9 页面/弹层与小程序首页区块渲染/店铺与条款页/登录勾选与版本重同意前端已实现并通过本地自检（lint/typecheck/105 单测/build/129 e2e 全绿，含既有 113 项零回退；口径见 [TECH.md](TECH.md) §15.6；10 券未联通与微信 mock、真机/微信开发者工具未验证，待独立质量验收） | 03 Rust 架构与数据库 / 04 多端前端工程师 |
| 07 数据分析 | v0.5 | 未开发 | 未派工 |
| 08 库存 | v0.4 | 后端已实现（含 01 真实网关联调），待独立验收；08 前端页面未实现；03 实际联调未开始 | 03 Rust 架构与数据库 |
| 09 设置 | v0.6 | 既有设置能力：后端已实现（真实会话鉴权、角色权限、操作日志、服务凭证），待独立验收；S-E-01 已由 02 详情接口覆盖；前端 04 处理中；平台参数配置见下行 | 03 Rust 架构与数据库 |
| 09 平台参数配置 | v0.7 | 后端已验收通过（05 独立验收 + D-PLT-01 定向复验关闭；需求 §12 与 TECH §22 口径已对齐；D-PLT-01、O-PLT-03、O-PLT-04 已关闭；O-PLT-05 / O-PLT-06 按接受延后）；前端页面已实现（`400018d`，merge `dd6e61a`，自检 e2e 196 项通过），但 QUALITY 无前端独立验收证据，待前端独立验收（O-PLT-08 前端 UI 未独立验收，不写成通过） | 03 Rust 架构与数据库 / 04 多端前端工程师 |
| 10 营销 | v0.5 | 未开发 | 未派工 |
| 11 购物车 | v0.2 | 已按负责人授权开发，待负责人复看（后端 `3237a87`、前端 `75589ef`、修复 `4ad95b3` / `b559235`）；QUALITY §11/§12 独立复验：D-11-01、D-11-FINAL-01 已关闭，O-11-FINAL-01/02、O-12-REV-01/02 非阻断观察；未验证：微信开发者工具、真机、真实微信登录与支付、真实 OSS、Redis 多实例共享限流、压测（见 §1F） | 02 产品与交互设计 / 03 Rust 架构与数据库 / 04 多端前端工程师 |

## 3. 阻塞与待决

- 冻结文档的 13 项不一致/空缺已按验收断言实现并记录于 [TECH.md](TECH.md) §3.4，负责人已确认（2026-12-24）；未修改冻结文档。
- F-01 已修复：未提交初始库存的草稿 SKU 移除不查询 08；已提交初始库存/非草稿 SKU 仍按原规则校验 08。
- 05 素材后端已实现并与 01 进程内联调（真实素材表/引用/软删校验），真实 OSS Bucket 未联通验证（测试用 FakeOss）；06 装修、10 营销引用调用与 05 前端页面待后续；03 订单后端已实现并与 08 真实内部契约进程内联调，微信支付真实商户与 10/04 真实业务联调未开始；08 前端页面待后续；05/08/03 的约束/迁移/并发测试见 [QUALITY.md](QUALITY.md) §6–§8 与 [TECH.md](TECH.md) §13。
- PC 后台与小程序前端已由 04 实现并通过本地自检（31 项端到端检查，截图证据未提交进仓库）；OSS 直传、缓存仍未实现，微信开发者工具/扫码/真机与独立质量验收待进行（见 [TECH.md](TECH.md) §8）。
- 独立质量复核与验收待进行（01 / 05 / 08 均自检通过，待独立验收）。
- 11 购物车已按负责人授权开发并完成多轮独立复验（QUALITY §11/§12）：D-11-01、D-11-FINAL-01 已关闭；O-11-FINAL-01/02、O-12-REV-01/02 为非阻断观察项；Q-04（取消 / 超时取消不回填购物车）待负责人确认；未验证：微信开发者工具、真机、真实微信登录与支付、真实 OSS、Redis 多实例共享限流、压测；待负责人复看。
- 09 平台参数前端页面已提交（`400018d` / `dd6e61a`，自检 e2e 196 项通过），QUALITY 无前端独立验收证据，待前端独立验收；真实微信支付商户 / 平台证书联通、微信开发者工具 / 真机、真实 OSS 未验证。
