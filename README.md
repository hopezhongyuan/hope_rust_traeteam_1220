# HOPE 商城

高并发 B2C 微信分销商城。当前仓库已实现 **01 商品、05 素材与 08 库存模块后端**，其余模块仍为占位；冻结产品文档保持原样。

## 当前状态

- 后端：Rust Cargo workspace（`api` / `domain` / `infra`），Tokio + Axum + SQLx，实现 01 商品、05 素材与 08 库存模块接口与事务服务。
- 数据库：PostgreSQL 迁移 `migrations/20261224093000_create_product_module.{up,down}.sql`（01，6 张表）、`20261224120000_create_inventory_module.{up,down}.sql`（08，10 张表）、`20261224150000_create_asset_module.{up,down}.sql`（05，4 张表），提供 `migrate` 二进制；迁移账号与应用账号分离。
- 外部依赖：08 库存与 05 素材已接真实实现（01 `InventoryGateway` / `AssetGateway` 默认走同库真实实现）；05 默认 `RealOssGateway`（未配置时上传返回 503 `OSS_NOT_CONFIGURED`）；站内消息、09 操作日志仍为 trait 隔离的未联通桩/适配层。
- 鉴权：09 未实现，暂以 `x-operator-id` / `x-permissions` 请求头适配（含 `inventory:*`、`asset:*`、`super_admin`），生产需替换。
- 文档：10 份需求文档、12 份设计稿、1 份设计总览原样入库至 [docs/product/](docs/product/)，未修改。
- 测试：11 个单元测试 + 126 个 PostgreSQL 集成测试（覆盖 01/05/08 §8 断言、联调与 D1–D4 整改，详见 [QUALITY.md](QUALITY.md)）；未覆盖项已列明。
- 前端（自检通过，待独立验收）：`admin-web/`（Vue 3 + TS，固定 1440 管理后台）与 `miniprogram/`（WXML/WXSS/TS 原生小程序，源码在 `src/`、构建产物在 `dist/`）。运行方式见 [TECH.md](TECH.md) §8。

## 目录结构

```text
crates/
  api/        Axum 路由、鉴权适配、错误映射、shop-api / migrate 二进制
  domain/     01/05/08 领域类型、校验规则、外部契约 trait
  infra/      SQLx 数据访问、事务服务、真实网关与 OSS 适配
admin-web/    PC 管理后台（Vue 3 + TS + Vite，固定 1440，端口 5173）
miniprogram/  微信原生小程序源码（src/）与构建产物（dist/）及 375 WXML 预览配置
e2e/          真实接口演示数据种子（seed-demo.mjs）与端到端自检脚本（verify.mjs）
migrations/   PostgreSQL 迁移（成对 up/down）
docs/product/ 冻结产品文档 23 份
.github/workflows/ci.yml  CI：fmt / clippy / migrate / test（PostgreSQL 17）
```

## 文档入口

- [PROJECT.md](PROJECT.md)：项目总览与决策记录
- [PRODUCT.md](PRODUCT.md)：已定稿模块、版本与断言条数
- [TECH.md](TECH.md)：技术基线、01/05/08 数据/接口/适配层、迁移与实现口径
- [PROGRESS.md](PROGRESS.md)：任务责任与当前状态
- [QUALITY.md](QUALITY.md)：自检结果、断言覆盖与待独立验证事项

## 本地检查

```bash
export DATABASE_URL=postgres://<app_user>:<password>@127.0.0.1:5432/<database>
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
MIGRATION_DATABASE_URL="$DATABASE_URL" cargo run --bin migrate
cargo test --workspace
```

说明：集成测试使用 `TEST_DATABASE_URL` 或 `DATABASE_URL`，每个测试创建独立 schema 并执行迁移；未配置数据库时测试打印跳过提示并返回。CI 通过 PostgreSQL 17 service 提供数据库，不会跳过。

配置样例见 [.env.example](.env.example)，仅含占位符，不含真实密钥或凭据。部署前置校验（`APP_ENV` 白名单、`production` 必需变量与失败行为、4 条不可逆迁移与手工 GRANT 引用）见 [TECH.md](TECH.md) §21。
