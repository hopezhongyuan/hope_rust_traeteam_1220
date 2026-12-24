# PostgreSQL 迁移约定

本目录存放数据库迁移脚本与约定。

## 命名约定

- 文件名：`<UTC 时间戳 YYYYMMDDHHMMSS>_<snake_case_描述>.up.sql` 与同名 `.down.sql` 成对提交（对应 `sqlx migrate add -r <描述>`）。
- 时间戳全局唯一且递增；已合入 `main` 的迁移禁止修改，只能追加新迁移修正。
- 每个迁移只做一件事，正向与回退脚本必须成对；无法安全回退的变更须在脚本头部注释说明并单独确认。

## 账户与执行约定

- 迁移由迁移专用账号执行（需 DDL 权限），应用运行账号仅授予业务所需 DML 权限，两者不复用。
- 迁移脚本不得写入真实凭据、个人数据或生产数据。
- 破坏性迁移、生产环境执行须单独确认。
- 执行入口：`MIGRATION_DATABASE_URL=... cargo run --bin migrate`（`sqlx::migrate!`）。

## 当前迁移

| 版本 | 文件 | 内容 |
| --- | --- | --- |
| 20261224093000 | `20261224093000_create_product_module.{up,down}.sql` | 01 商品模块：`category`、`product`、`spec_group`、`spec_value`、`sku`、`sku_spec_value` |

- 正向与回退已在本地 PostgreSQL 17 验证（up → down → up）。
- 回退脚本按外键逆序删除 6 张表；生产回退前须确认数据备份与单独审批。
