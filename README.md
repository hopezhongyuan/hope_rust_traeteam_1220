# HOPE 商城

高并发 B2C 微信分销商城。当前仓库仅包含 Rust 工程空骨架与已冻结的产品文档，**业务功能尚未开发**。

## 当前状态

- 后端：Rust Cargo workspace，按 `api` / `domain` / `infra` 三层建空骨架，模块占位均可编译。
- 数据库：仅提供 PostgreSQL 迁移目录与命名约定（[migrations/README.md](migrations/README.md)），无业务表、无 SQL 文件。
- 文档：10 份需求文档、12 份设计稿、1 份设计总览原样入库至 [docs/product/](docs/product/)，入口为 [design-index.html](docs/product/design-index.html)。
- 进度：未进入业务开发排期，无业务代码、无接口、无业务表。

## 目录结构

```text
crates/
  api/        API 层（路由占位）
  domain/     领域层（10 个模块占位）
  infra/      基础设施层（db / cache / oss 占位）
migrations/   PostgreSQL 迁移约定（当前无迁移文件）
docs/product/ 冻结产品文档 23 份
.github/workflows/ci.yml  CI：fmt / clippy / test
```

## 文档入口

- [PROJECT.md](PROJECT.md)：项目总览与决策记录
- [PRODUCT.md](PRODUCT.md)：已定稿模块、版本与断言条数
- [TECH.md](TECH.md)：技术基线、骨架结构、迁移与配置约定
- [PROGRESS.md](PROGRESS.md)：任务责任与当前状态
- [QUALITY.md](QUALITY.md)：自检结果与待独立验证事项

## 本地检查

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

配置样例见 [.env.example](.env.example)，仅含占位符，不含真实密钥或凭据。
