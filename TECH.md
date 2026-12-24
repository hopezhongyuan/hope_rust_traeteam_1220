# HOPE 商城 · 技术说明

## 1. 技术基线

- 唯一业务后端：Rust。
- 关系数据库：PostgreSQL（唯一主库）。
- 缓存与限流：Redis。
- 素材存储：OSS（最小授权）。
- 前端形态：PC Web 管理后台（固定 1440，不做响应式）+ 微信小程序（375）；原生 App 未立项。

> 当前为空骨架，尚未引入 Tokio / Axum / SQLx 等外部依赖；业务实现获准后再按基线引入。

## 2. Cargo workspace 结构

```text
Cargo.toml                  workspace 根（resolver = "2"）
crates/
  api/                      shop-api：API 层（routes 占位）
  domain/                   shop-domain：领域层（01–10 模块占位）
  infra/                    shop-infra：基础设施层（db / cache / oss 占位）
migrations/                 PostgreSQL 迁移目录与约定（无 SQL 文件）
docs/product/               冻结产品文档 23 份（原样）
.env.example                配置样例（仅占位符）
.github/workflows/ci.yml    CI 工作流
```

### 2.1 分层与依赖方向

- `shop-domain`：业务实体与规则，无外部依赖、无框架依赖。
- `shop-infra`：数据库、缓存、OSS 适配，约定依赖 `shop-domain`。
- `shop-api`：HTTP 路由与请求处理，约定依赖 `shop-domain` 与 `shop-infra`。
- 当前所有模块文件均为占位注释，无业务代码；空骨架未声明 crate 间依赖（避免未使用依赖告警），获准实现时按上述方向引入；可编译、可跑测试（0 个测试）。

领域层占位与需求模块对应：`product`(01)、`user`(02)、`order`(03)、`distribution`(04)、`asset`(05)、`decoration`(06)、`analytics`(07)、`inventory`(08)、`settings`(09)、`marketing`(10)。

## 3. PostgreSQL 迁移约定

- 目录：`migrations/`，当前只有 [migrations/README.md](migrations/README.md)，**无业务表、无 SQL 文件**。
- 命名：`<UTC 时间戳 YYYYMMDDHHMMSS>_<snake_case_描述>.up.sql` 与同名 `.down.sql` 成对提交。
- 已合入 `main` 的迁移禁止修改，只能追加新迁移。
- 账户分离：迁移专用账号执行 DDL；应用运行账号仅授予业务所需 DML 权限，两者不复用。
- 回退：每个迁移须提供成对回退脚本；破坏性迁移与生产执行须单独确认。
- 配置样例中的 `DATABASE_URL`（应用账号）与 `MIGRATION_DATABASE_URL`（迁移账号）均为占位符。

## 4. 配置与密钥

- 配置样例：[.env.example](.env.example)，仅含 `<placeholder>` 等占位符，不含真实密钥或凭据。
- `.env` 及 `.env.*`（除 `.env.example`）已由 [.gitignore](.gitignore) 忽略，禁止提交真实值。
- 日志脱敏、最小权限等基线在业务实现时落实。

## 5. CI 与本地检查

- CI：[.github/workflows/ci.yml](.github/workflows/ci.yml)，在 `push` / `pull_request` 到 `main` 时执行：
  1. `cargo fmt --all -- --check`
  2. `cargo clippy --workspace --all-targets -- -D warnings`
  3. `cargo test --workspace`
- 本地等价命令见 [README.md](README.md#本地检查)。

## 6. 冻结文档入库

- 23 份冻结文档原样存于 `docs/product/`，与共享源逐文件 SHA256 一致，未修改内容。
- 未拆分需求与设计子目录：冻结文档内的相对链接（需求 → 设计稿、`design-index.html` → 12 份设计稿）均以同目录为基准，单目录存放可保持链接原样可用。
- 源目录另含 `issues.md`，不在本次 23 份冻结文档清单内，未入库。

## 7. 当前限制

- 无 HTTP 服务入口、无数据库连接、无 Redis/OSS 适配、无迁移脚本、无业务表、无业务测试。
- 迁移执行、连接池参数、鉴权与交易一致性等实现细节待业务开发批准后随对应模块落地并在本文件补充。
