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
| fmt / clippy / migrate / test 本地自检 | 03 Rust 架构与数据库 | 通过（自检，55 项测试） | [QUALITY.md](QUALITY.md) |
| 推送 main 与远端 CI | 03 Rust 架构与数据库 | F-01 修复提交 `8501e5e` 已推送；CI [run 51589815821](https://github.com/hopezhongyuan/hope_rust_traeteam_1220/actions/runs/51589815821) `success` | [.github/workflows/ci.yml](.github/workflows/ci.yml)、[QUALITY.md](QUALITY.md) |

## 2. 业务模块状态

| 模块 | 需求版本 | 状态 | 责任 |
| --- | --- | --- | --- |
| 01 商品 | v0.5 | 后端主链路已实现，待独立验收；PC 后台与小程序前端已实现并完成本地自检（待独立验收；微信开发者工具/真机未验证）；实现口径/偏差 13 项已确认（2026-12-24，见 [TECH.md](TECH.md) §3.4、§8.3）；F-01 已修复 | 03 Rust 架构与数据库 / 04 多端前端工程师 |
| 02 用户 | v0.4 | 未开发 | 未派工 |
| 03 订单 | v0.4 | 未开发 | 未派工 |
| 04 分销员 | v0.3 | 未开发 | 未派工 |
| 05 素材 | v0.3 | 未开发（01 仅 trait 桩） | 未派工 |
| 06 装修 | v0.3 | 未开发 | 未派工 |
| 07 数据分析 | v0.4 | 未开发 | 未派工 |
| 08 库存 | v0.4 | 未开发（01 仅 trait 桩） | 未派工 |
| 09 设置 | v0.4 | 未开发（01 仅请求头/日志适配） | 未派工 |
| 10 营销 | v0.4 | 未开发 | 未派工 |

## 3. 阻塞与待决

- 冻结文档的 13 项不一致/空缺已按验收断言实现并记录于 [TECH.md](TECH.md) §3.4，负责人已确认（2026-12-24）；未修改冻结文档。
- F-01 已修复：未提交初始库存的草稿 SKU 移除不查询 08；已提交初始库存/非草稿 SKU 仍按原规则校验 08。
- 08 库存、05 素材、站内消息、09 鉴权/操作日志真实联调未开始，相关断言仅覆盖到适配层/桩。
- PC 后台与小程序前端已由 04 实现并通过本地自检（31 项端到端检查，截图证据未提交进仓库）；OSS 直传、缓存仍未实现，微信开发者工具/扫码/真机与独立质量验收待进行（见 [TECH.md](TECH.md) §8）。
- 独立质量复核与验收待进行。
