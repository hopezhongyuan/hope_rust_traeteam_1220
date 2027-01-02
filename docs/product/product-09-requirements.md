# 09 设置模块 · 需求与交互说明

| 项目 | 内容 |
| --- | --- |
| 版本 | v0.7（对齐修订；v0.7 字段分组与 key 对齐 TECH §22，并按 05 独立验收 O-PLT-01 对齐实现口径） |
| 范围 | 后台登录、子账号、角色与权限树、操作日志、平台参数配置 |
| 终端 | PC Web 管理后台（固定 1440，不做响应式） |
| 关联设计稿 | [product-09-design.html](product-09-design.html)；平台参数三份设计稿见 §12.10（入口 [docs/design/design-index.html](../design/design-index.html)） |
| 上游依赖 | 02 用户已定权限点 `user:phone:read`；01 商品、03 订单、04 分销、05 素材、06 装修、07 分析、08 库存、10 营销提供权限点（以 §5.4 清单为准）；平台参数凭据与启动校验衔接见 §12.8 |
| 状态 | v0.7 对齐修订完成（2026-12-27）：按 05 独立验收 O-PLT-01 对齐 TECH §22 实现口径（自检权限、保存契约、`overall`/`status` 枚举、`self_check` 不记审计、响应元数据与错误码），删除实现不接受的别名，同步三份设计稿；后端已验收通过，待前端验收 |

---

## 0. 一页结论

1. 后台账号与小程序用户完全隔离：独立表、独立登录入口、独立会话，C 端 token 不能调用后台接口，C 端手机号也不在后台子账号里复用。
2. 登录用手机号 + 密码；同一账号连续 5 次失败锁定 15 分钟，锁定期间正确密码同样拒绝；失败与成功都写日志。
3. 唯一超管是系统兜底：不可停用、不可删除、不可被降级；停用自己、删除最后一个超管均被服务端拦截并写审计。
4. 角色分预置五类（超管、商品运营、订单客服、财务、只读审计）与自定义角色；权限树按菜单 / 按钮 / 接口三级勾选，服务端只认权限码，界面隐藏不等于放行。
5. 操作日志覆盖所有写操作与登录失败，记录操作人、对象、前后值摘要、IP、时间与结果；只追加、不可改、不可删，保留 1 年，不做导出。
6. 六个必须守住的边界：无权限接口 403、重复手机号被拒、被引用角色不可删、超管不能停用自己、连续失败锁定、日志不可改不可删。
7. §10 八项已于 v0.2 按建议确认：预置角色可改权限、不可删或改编码；停用手机号不释放；会话 8 小时绝对到期（UX8 起移除 30 分钟闲置失效，不再续期）；初始密码首次登录强制修改；日志密码不记录、手机号脱敏；单角色；按账号锁定且超管可解锁；日志存角色名快照。
8. 平台参数（v0.7，§12）：miniprogram / pay / share 3 组 9 个字段，字段分组与 key 对齐 TECH §22，库内加密配置优先、环境变量兜底；读需 `platform:read`、写仅超管；先保存后本地自检且整组原子回滚；自检不显示平台联通状态；库内密文解密失败必须报错、不回落环境变量；平台证书 30 / 7 天预警，商户 API 私钥无下载；审计只记字段名与来源。

---

## 1. 范围与口径

### 1.1 范围内

| 分组 | 内容 |
| --- | --- |
| 登录 | 手机号 + 密码登录、失败计数与锁定、解锁、改密、退出登录 |
| 子账号 | 列表、创建、编辑、停用 / 启用、重置密码、分配角色 |
| 角色 | 预置五类与自定义角色、列表、增删改、权限树勾选（菜单 / 按钮 / 接口） |
| 权限 | 权限码校验、菜单与按钮可见性、接口级 403、超管旁路 |
| 操作日志 | 写操作与登录失败留痕、列表筛选、详情只读、保留 1 年 |
| 平台参数（v0.7） | 小程序（miniprogram）/ 支付（pay）/ 分享（share）3 组 9 字段的字段展示、来源判定、超管整组保存与本地自检、证书与私钥上传、30 / 7 天到期预警、审计与生产启动校验衔接（详见 §12） |
| 数据 | 子账号主档、会话、角色、权限点、角色权限、操作日志、状态与审计字段 |

### 1.2 范围外（本期不做）

行级数据权限、微信扫码登录、强制双因素、日志导出、审批流、C 端账号进后台、子账号自助注册、手机号短信验证、密码找回自助流程、多语言。

### 1.3 已确认口径

- 子账号与小程序用户完全隔离，不共用表、不共用会话，C 端账号不进后台。
- 唯一超管不可停用或删除；超管权限不可被裁剪。
- 预置角色五类：超管、商品运营、订单客服、财务、只读审计；可另建自定义角色。
- 权限树必须包含 02 已定的 `user:phone:read`（查看完整手机号）。
- 删除角色前校验引用，被任何子账号引用即不可删。
- 操作日志记录所有写操作与登录失败；保留 1 年，不做导出；详情只读。
- 登录连续 5 次失败锁定 15 分钟；支持改密与退出。

### 1.4 已确认口径补充（v0.2，对应 §10）

- 预置角色（超管除外）可调整权限，不可删除、不可改编码；超管角色不可编辑权限（Q-01）。
- 子账号手机号停用后不释放，保留审计；重建时引导启用原账号（Q-02）。
- 会话 8 小时绝对到期、无闲置失效（Q-03 原口径；2027-01 UX8 改版移除 30 分钟闲置失效，不自动续期）。
- 初始密码由超管设置或系统生成，首次登录强制修改，不发短信（Q-04）。
- 日志中密码永不记录，手机号脱敏，金额与状态明文（Q-05）。
- 一个子账号只对应一个角色；权限不足时新建自定义角色（Q-06）。
- 锁定按账号计数、不区分 IP；超管可手动解锁并写日志（Q-07）。
- 日志保存操作时的角色名快照，不受角色改名或删除影响（Q-08）。
- 平台参数配置（v0.7，负责人 2026-12-27 决策；字段分组与 key 对齐 TECH §22）：读写权限分离且写仅超管；先保存后自检且整组原子回滚；自检不显示平台联通状态；解密失败不静默回落环境变量；平台证书 30 / 7 天预警且私钥无下载；审计只记字段名与来源。完整口径见 §12。

---

## 2. 术语

| 术语 | 含义 |
| --- | --- |
| 子账号 | 后台管理员账号，以手机号唯一标识，与 C 端用户无关 |
| 超管 | 系统内置唯一超级管理员，拥有全部权限且不可停用 / 删除 |
| 角色 | 一组权限码的集合，子账号通过角色获得权限 |
| 权限点 | 业务权限码统一为 `模块:动作` 两段式（如 `product:write`）；敏感资源可用 `模块:资源:动作`（如 `user:phone:read`）；完整清单见 §5.4 |
| 权限树 | 菜单 → 按钮 → 接口三级结构，勾选结果落为权限码集合 |
| 锁定 | 连续 5 次密码错误后 15 分钟内拒绝登录的临时状态 |
| 操作日志 | 只追加的审计记录，含操作人、对象、前后值摘要、IP、结果 |

---

## 3. 需求 ID

### 3.1 登录与会话（AUTH）

| ID | 需求 | 优先级 |
| --- | --- | --- |
| S-AUTH-01 | 手机号 + 密码登录，账号不存在与密码错误返回同一提示 | P0 |
| S-AUTH-02 | 连续 5 次失败锁定 15 分钟，锁定期间拒绝任何密码 | P0 |
| S-AUTH-03 | 登录成功清零失败计数，记录登录时间与 IP | P0 |
| S-AUTH-04 | 停用账号禁止登录，提示联系超管 | P0 |
| S-AUTH-05 | 改密：校验原密码、新密码强度、不得与最近 3 次重复 | P0 |
| S-AUTH-06 | 退出登录：会话立即失效，回登录页 | P0 |
| S-AUTH-07 | 会话 8 小时绝对到期（无闲置失效、不续期；UX8 起） | P1 |
| S-AUTH-08 | C 端 token 调用后台接口一律 401，不识别为管理员 | P0 |
| S-AUTH-09 | 登录失败、锁定、解锁、改密全部写操作日志 | P0 |
| S-AUTH-10 | 超管可手动解锁账号，需填写原因 | P1 |

### 3.2 子账号（ACC）

| ID | 需求 | 优先级 |
| --- | --- | --- |
| S-ACC-01 | 子账号列表：姓名 / 手机号搜索、角色与状态筛选、分页 | P0 |
| S-ACC-02 | 创建：姓名、手机号、角色、初始密码、备注；手机号唯一 | P0 |
| S-ACC-03 | 编辑：姓名、角色、备注；手机号不可改 | P1 |
| S-ACC-04 | 停用 / 启用：停用需原因，停用后会话立即失效 | P0 |
| S-ACC-05 | 重置密码：生成或指定新密码，首次登录强制修改 | P0 |
| S-ACC-06 | 分配角色：单选，变更后下一次请求生效并写日志 | P0 |
| S-ACC-07 | 唯一超管不可停用、不可删除、不可降级 | P0 |

### 3.3 角色与权限（ROLE）

| ID | 需求 | 优先级 |
| --- | --- | --- |
| S-ROLE-01 | 预置五类角色：超管、商品运营、订单客服、财务、只读审计 | P0 |
| S-ROLE-02 | 角色列表：名称、类型、成员数、权限数、更新时间 | P0 |
| S-ROLE-03 | 新建 / 编辑自定义角色，名称唯一，可填写说明 | P0 |
| S-ROLE-04 | 权限树按菜单 / 按钮 / 接口三级勾选，父子联动 | P0 |
| S-ROLE-05 | 权限树包含 02 已定 `user:phone:read`，未勾选则手机号始终脱敏 | P0 |
| S-ROLE-06 | 删除角色前校验引用，被引用返回 409 `ROLE_IN_USE` | P0 |
| S-ROLE-07 | 超管角色不可编辑权限、不可删除；其余预置角色可改权限不可删 | P1 |
| S-ROLE-08 | 接口按权限码校验，未授权返回 403 `FORBIDDEN`；超管旁路 | P0 |

### 3.4 操作日志（LOG）

| ID | 需求 | 优先级 |
| --- | --- | --- |
| S-LOG-01 | 记录所有写操作（增删改、停用启用、重置密码、权限变更） | P0 |
| S-LOG-02 | 记录登录成功、登录失败、锁定、解锁、退出 | P0 |
| S-LOG-03 | 字段：操作人、角色快照、模块、动作、对象、前后值摘要、结果、IP、时间 | P0 |
| S-LOG-04 | 列表按操作人 / 模块 / 时间范围 / 结果筛选，分页 | P0 |
| S-LOG-05 | 详情只读，展示前后值差异与请求标识，不提供编辑入口 | P0 |
| S-LOG-06 | 日志只追加：无修改、无删除接口，数据库拒绝 UPDATE / DELETE | P0 |
| S-LOG-07 | 在线保留 1 年，超期归档清理；本期不做导出 | P1 |

### 3.5 数据（DATA）

| ID | 需求 | 优先级 |
| --- | --- | --- |
| S-DATA-01 | 子账号、会话、角色、权限、角色权限、操作日志六张表 | P0 |
| S-DATA-02 | 手机号唯一索引、角色编码唯一、权限码唯一 | P0 |
| S-DATA-03 | 密码仅存哈希（Argon2id / bcrypt），全链路不落明文 | P0 |
| S-DATA-04 | 日志只追加，应用账户无 UPDATE / DELETE 权限 | P0 |
| S-DATA-05 | 状态变更、角色变更、密码重置写审计并保留角色名快照 | P0 |

---

## 4. 业务规则

### 4.1 登录与会话

| 规则 | 内容 | 具体例子 |
| --- | --- | --- |
| S-BR-AUTH-01 | 账号不存在与密码错误统一返回 401 `BAD_CREDENTIALS`，不区分原因 | 未注册手机号与错误密码提示完全一致 |
| S-BR-AUTH-02 | 连续 5 次失败锁定 15 分钟，第 5 次即锁定；锁定按账号计数、不区分 IP，锁定期间不再校验密码 | 第 5 次失败返回 423 `ACCOUNT_LOCKED`，剩余 15:00；换 IP 仍锁定 |
| S-BR-AUTH-03 | 登录成功失败计数清零；锁定到期自动解锁，超管可提前解锁并写日志，解锁后重新计数 | 超管解锁后首次登录从 0 开始计数 |
| S-BR-AUTH-04 | 停用账号登录返回 403 `ACCOUNT_DISABLED`，不进入密码校验分支 | 停用后输入正确密码仍拒绝 |
| S-BR-AUTH-05 | 新密码 8–20 位，含大小写字母与数字，不得与最近 3 次相同 | 输入 `12345678` 强度不足被拒 |
| S-BR-AUTH-06 | 会话 8 小时绝对到期（无闲置失效、不续期；UX8 起）；停用、改密、换角色后旧会话立即失效 | 改密后其他设备被踢出 |
| S-BR-AUTH-07 | 后台会话与 C 端会话使用不同签发域与 audience，互不识别 | C 端 token 调 `/admin/*` 返回 401 |
| S-BR-AUTH-08 | 登录失败按手机号记录 IP 与时间；连续失败写日志，不提示剩余次数阈值 | 日志结果列显示「失败 · 密码错误」 |

### 4.2 子账号

| 规则 | 内容 | 具体例子 |
| --- | --- | --- |
| S-BR-ACC-01 | 手机号在子账号内唯一（哈希唯一索引），重复返回 409 `PHONE_EXISTS`；停用后不释放，重建时提示启用原账号 | 已存在 `138****6621`，再建返回 409；停用账号的手机号仍占用 |
| S-BR-ACC-02 | 姓名 2–20 字；备注 ≤ 100 字；手机号 11 位且格式校验 | 输入 10 位手机号字段级报错 |
| S-BR-ACC-03 | 初始密码由超管设置或系统生成，不发短信；首次登录强制修改，未改密不能访问业务接口 | 首次登录弹改密层，直接调业务接口返回 403 |
| S-BR-ACC-04 | 停用需选择原因并填写说明；停用后会话立即失效 | 原因「离职」写入审计 |
| S-BR-ACC-05 | 唯一超管 `is_super = 1`：不可停用、不可删除、不可改角色；停用自己同样拒绝 | 点击停用返回 409 `SUPER_ADMIN_PROTECTED` |
| S-BR-ACC-06 | 一个子账号只对应一个角色；变更角色后，目标账号下一次请求按新权限判定 | 降级为只读审计后写接口 403 |
| S-BR-ACC-07 | 重置密码后旧会话全部失效，新密码首次登录强制修改 | 重置后原设备被踢出 |

### 4.3 角色与权限

| 规则 | 内容 | 具体例子 |
| --- | --- | --- |
| S-BR-ROLE-01 | 角色编码唯一，预置编码固定；名称 2–12 字，不可与现有重复 | 新建「财务」提示名称已存在 |
| S-BR-ROLE-02 | 权限码统一采用 `模块:动作`（敏感资源 `模块:资源:动作`），全局唯一，以 §5.4 权威清单为准；服务端按码校验，不按菜单名 | `product:write` 编辑商品，`user:phone:read` 控制完整手机号 |
| S-BR-ROLE-03 | 勾选按钮自动勾选所属菜单与依赖接口；取消菜单级联取消子项 | 勾「查看完整手机号」自动带 `user:view` 与接口 |
| S-BR-ROLE-04 | 保存权限在单事务内全量覆盖该角色权限，失败回滚 | 保存 12 个权限点全部成功或全部不变 |
| S-BR-ROLE-05 | 删除角色前统计引用：成员数 > 0 返回 409 `ROLE_IN_USE`，提示先改派 | 财务角色被 3 人引用，不可删 |
| S-BR-ROLE-06 | 超管角色 `is_system = 1`：不可改权限、不可删、不可改编码 | 超管权限树全选且禁用编辑 |
| S-BR-ROLE-07 | 其余预置角色不可删、不可改编码，可调整权限；自定义角色可删可改 | 商品运营可加「导出」按钮，不可删除或改编码 |
| S-BR-ROLE-08 | 无权限调用接口统一 403 `FORBIDDEN`，不返回数据；前端隐藏按钮仅作提示 | 无 `role:write` 调用保存返回 403 |

### 4.4 操作日志

| 规则 | 内容 | 具体例子 |
| --- | --- | --- |
| S-BR-LOG-01 | 写操作成功后写日志；失败操作同样记录，结果列区分成功 / 失败 | 创建子账号失败也留痕，含错误码 |
| S-BR-LOG-02 | 前后值摘要仅记录变更字段，长文本截断 200 字；密码永不记录，手机号脱敏，金额与状态明文 | 改角色记录 before/after 角色名，手机号显示 `138****6621` |
| S-BR-LOG-03 | 操作人存 ID + 姓名 + 角色名快照，角色改名不影响历史日志 | 角色改名后旧日志仍显示旧名 |
| S-BR-LOG-04 | 日志无编辑、无删除入口；接口不提供 PUT / DELETE，数据库账户无权限 | 直接 DELETE 被数据库拒绝 |
| S-BR-LOG-05 | 详情只读，展示请求 ID、IP、UA 与差异；不提供复制全量敏感数据 | 手机号显示 `138****6621` |
| S-BR-LOG-06 | 在线保留 1 年；超期由归档任务清理，清理本身写系统日志 | 13 个月前的日志不可查 |

---

## 5. 数据模型与字段

### 5.1 关系

```
admin_user (1) ──< admin_session
admin_user (n) ── role (1)
role (1) ──< role_permission >── permission (1)
admin_user (1) ──< operation_log
```

### 5.2 admin_user 子账号

| 字段 | 类型 | 必填 | 规则 |
| --- | --- | --- | --- |
| id | bigserial | 是 | 主键 |
| name | varchar(32) | 是 | 2–20 字 |
| phone_cipher | text | 是 | 手机号密文 |
| phone_hash | char(64) | 是 | 唯一，检索用 |
| phone_masked | varchar(20) | 是 | `138****6621` |
| password_hash | varchar(100) | 是 | Argon2id，禁止明文 |
| role_id | bigint | 是 | 单角色，外键 role |
| is_super | smallint | 是 | 1 超管 / 0 普通，全表仅一条为 1 |
| status | smallint | 是 | 1 正常 / 0 停用 |
| must_change_password | smallint | 是 | 1 首次登录需改密 |
| failed_count | smallint | 是 | 连续失败次数，成功清零 |
| locked_until | timestamptz | 否 | 锁定截止时间，空为未锁定 |
| last_login_at / last_login_ip | timestamptz / inet | 否 | 最近登录 |
| remark | varchar(100) | 否 | 备注 |
| disabled_at / disabled_by / disabled_reason | timestamptz / bigint / varchar(100) | 否 | 停用审计 |
| created_by | bigint | 是 | 创建人 |
| created_at / updated_at | timestamptz | 是 | 审计 |

### 5.3 admin_session 会话

| 字段 | 类型 | 规则 |
| --- | --- | --- |
| id | bigserial | 主键 |
| admin_user_id | bigint | 归属子账号 |
| token_hash | char(64) | 唯一，不存明文 token |
| issued_at / expires_at / last_seen_at | timestamptz | 8 小时绝对到期（UX8 起不再判闲置；`last_seen_at` 列保留但后台不再刷新） |
| revoked_at | timestamptz | 停用、改密、换角色时写入 |
| ip / user_agent | inet / varchar(255) | 登录环境 |

### 5.4 role / permission / role_permission

| 表 | 字段 | 规则 |
| --- | --- | --- |
| role | id, code varchar(32), name varchar(20), description varchar(100), is_preset, is_system, created_at | `code` 唯一；`is_system` 仅超管 |
| permission | id, code varchar(64), name varchar(40), type, parent_id, module, sort_no | `code` 唯一；type = menu / button / api |
| role_permission | role_id, permission_id | 联合主键；全量覆盖保存 |

预置角色：`super_admin` 超管、`product_ops` 商品运营、`order_cs` 订单客服、`finance` 财务、`audit_readonly` 只读审计。预置编码固定；除超管外可调整权限，不可删除或改编码。

权限树示例（节选；菜单与接口节点使用结构码 `模块:menu` / `模块:动作:api`，仅作树结构、不作鉴权；业务码以权威清单为准）：

| 层级 | 名称 | 权限码 |
| --- | --- | --- |
| 菜单 | 用户管理 | `user:menu` |
| 按钮 | 查看用户 | `user:read` |
| 按钮 | 查看完整手机号 | `user:phone:read` |
| 接口 | 用户详情接口 | `user:detail:api` |
| 接口 | 禁用 / 启用用户接口 | `user:write` |
| 菜单 | 角色权限 | `role:menu` |
| 按钮 | 新建 / 编辑 / 删除角色 | `role:write` |

**权威权限码清单（各模块以本表为准，不再新增未列出的业务码）**：

| 模块 | 权限码 |
| --- | --- |
| 01 商品 | `product:write`、`product:schedule` |
| 02 用户 | `user:write`、`user:phone:read`、`user:read` |
| 03 订单 | `order:read`、`order:ship`、`order:refund`、`order:aftersale` |
| 04 分销 | `distribution:read`、`distribution:config`、`distribution:manage`、`distribution:withdraw` |
| 05 素材 | `asset:read`、`asset:upload`、`asset:manage` |
| 06 装修 | `decoration:read`、`decoration:edit`、`decoration:publish`、`shop:manage` |
| 07 数据分析 | `analytics:read`、`analytics:export` |
| 08 库存 | `inventory:read`、`inventory:in`、`inventory:out`、`inventory:stocktake`（服务间 `inventory:internal` 不入权限树） |
| 09 设置 | `role:write`、`shop:manage` 等设置类写权限，读取按登录即用；平台参数读取新增 `platform:read`，写操作仅超管（`is_super = 1`），不新增 `platform:write` |
| 10 营销 | `marketing:read`、`marketing:config`、`marketing:coupon`、`marketing:community` |

### 5.5 operation_log 操作日志

| 字段 | 类型 | 规则 |
| --- | --- | --- |
| id | bigserial | 主键 |
| actor_id | bigint | 操作人 ID，登录失败可为空 |
| actor_name / actor_role | varchar(32) / varchar(20) | 角色名快照，不随改名变化，角色删除后仍可读 |
| module / action | varchar(32) / varchar(40) | 模块与动作，如 auth / login_fail |
| object_type / object_id / object_label | varchar(32) / varchar(64) / varchar(80) | 操作对象 |
| before_json / after_json | jsonb | 差异摘要，密码与密钥永不记录 |
| result | smallint | 1 成功 / 0 失败 |
| error_code / request_id | varchar(40) / varchar(40) | 失败码与请求标识 |
| ip / user_agent | inet / varchar(255) | 来源 |
| created_at | timestamptz | 时间，只追加 |

### 5.6 索引与约束

| 名称 | 定义 | 目的 |
| --- | --- | --- |
| uk_admin_phone_hash | UNIQUE (phone_hash) | 子账号手机号唯一 |
| uk_admin_super | UNIQUE (is_super) WHERE is_super = 1 | 唯一超管 |
| uk_role_code / uk_role_name | UNIQUE (code) / UNIQUE (name) | 角色唯一 |
| uk_permission_code | UNIQUE (code) | 权限码唯一 |
| pk_role_permission | PRIMARY KEY (role_id, permission_id) | 权限关联 |
| idx_log_created | (created_at DESC) | 日志列表 |
| idx_log_actor | (actor_id, created_at DESC) | 按操作人筛选 |
| idx_log_module | (module, created_at DESC) | 按模块筛选 |
| ck_admin_failed | CHECK (failed_count >= 0) | 失败计数非负 |

---

## 6. 状态与判定

### 6.1 子账号状态

| 当前 | 动作 | 结果 | 校验 |
| --- | --- | --- | --- |
| — | 创建 | 正常 | 手机号唯一、角色存在 |
| 正常 | 停用 | 停用 | 原因必填、非超管 |
| 停用 | 启用 | 正常 | 角色仍存在 |
| 正常 / 停用 | 删除 | 不允许 | 仅停用不删除，保留审计 |
| 正常 | 连续 5 次密码错误 | 锁定 15 分钟 | 第 5 次即锁定，按账号计数 |
| 锁定 | 超管手动解锁 | 正常 | 填写原因、写日志、计数清零 |
| 锁定 | 到期或超管解锁 | 正常 | 计数清零、写日志 |

锁定为临时状态，存于 `locked_until`，不改变 `status`；停用与锁定可并存，登录提示以停用优先。

### 6.2 登录判定顺序

| 顺序 | 判定 | 返回 |
| --- | --- | --- |
| 1 | 账号不存在 | 401 `BAD_CREDENTIALS` |
| 2 | 账号停用 | 403 `ACCOUNT_DISABLED` |
| 3 | 锁定未到期 | 423 `ACCOUNT_LOCKED`（含剩余时间） |
| 4 | 密码错误 | 401，计数 +1，第 5 次转 423 |
| 5 | 密码正确但需改密 | 200 + `must_change_password` |
| 6 | 正常 | 200，签发会话 |

### 6.3 角色状态

| 场景 | 结果 |
| --- | --- |
| 预置超管 | 全权限，不可编辑、不可删除 |
| 预置其他四类 | 可编辑权限，不可删除 |
| 自定义角色 | 可编辑、可删除（成员数为 0） |
| 删除被引用角色 | 409 `ROLE_IN_USE`，返回引用人数 |
| 保存权限 | 事务内全量覆盖，失败回滚 |

---

## 7. 页面清单与流程

### 7.1 页面清单

| 编号 | 页面 / 弹层 | 端 | 关键操作 | 对应需求 |
| --- | --- | --- | --- | --- |
| P1 | 后台登录 /admin/login | 后台 | 手机号、密码、登录、锁定提示 | S-AUTH-01..04 |
| P2 | 子账号列表 /admin/settings/account | 后台 | 搜索筛选、新建、编辑、停用 / 启用、重置密码 | S-ACC-01..06 |
| P3 | 子账号编辑弹层 | 后台 | 姓名、手机号、角色、初始密码、备注 | S-ACC-02/03 |
| P4 | 角色列表 /admin/settings/role | 后台 | 角色选择、新建、删除、保存权限 | S-ROLE-01..07 |
| P5 | 权限树面板 | 后台 | 菜单 / 按钮 / 接口勾选、父子联动、全选 | S-ROLE-04/05 |
| P6 | 操作日志 /admin/settings/log | 后台 | 筛选、分页、查看详情 | S-LOG-03..07 |
| P7 | 日志详情抽屉 | 后台 | 只读查看差异、IP、请求 ID | S-LOG-05 |
| P8 | 403 无权限页 | 后台 | 提示缺少权限码、返回工作台 | S-ROLE-08 |
| P9 | 改密弹层（首次登录强制 / 登录后修改） | 后台 | 原密码、新密码、确认、强度校验 | S-AUTH-05 |
| P10 | 平台参数配置 /admin/settings/platform | 后台 | 字段与来源展示、超管整组保存与自检、证书 / 私钥上传、到期预警、重新校验（详见 §12） | PLT-N-01..16、PLT-E-01..22 |

### 7.2 F1 登录（含锁定）

1. 输入手机号与密码，点「登录」。
2. 服务端按 §6.2 顺序判定；失败统一提示「手机号或密码错误」，不暴露账号是否存在。
3. 连续第 5 次失败 → 返回 423，页面显示「已锁定 15:00」，登录按钮禁用并开始倒计时。
4. 锁定期间即使密码正确也返回 423；到期自动解锁，计数清零。
5. 成功 → 会话 8 小时，记录登录时间与 IP；`must_change_password = 1` 时先弹改密层，未改密不能进后台。

### 7.3 F2 创建子账号

1. 子账号列表点「新建子账号」→ 弹层填写姓名、手机号、角色、初始密码、备注。
2. 手机号实时校验唯一；重复时字段级提示「该手机号已存在」，并给出「去启用原账号」入口。
3. 提交 → 创建成功、写日志、返回列表；新账号首次登录强制改密。
4. 角色下拉只展示启用中的角色，超管角色仅超管可选。

### 7.4 F3 停用 / 启用

1. 列表行点「停用」→ 弹层选择原因、填写说明。
2. 确认 → 状态停用、该账号全部会话失效、写日志。
3. 超管行「停用」置灰，点击提示「唯一超管不可停用」；直接调接口返回 409 `SUPER_ADMIN_PROTECTED`。
4. 「启用」→ 状态正常，可重新登录，角色与历史日志不变。

### 7.5 F4 重置密码

1. 行操作「重置密码」→ 弹层输入新密码或使用系统生成。
2. 确认 → 密码更新、旧会话全部失效、`must_change_password = 1`、写日志。
3. 新密码不在界面回显，只提示「已重置，请线下告知本人」。

### 7.6 F5 角色与权限

1. 角色列表左侧选中角色，右侧展示权限树与成员数。
2. 勾选菜单自动带出子项；取消菜单级联取消；按钮勾选补齐依赖接口。
3. 保存 → 单事务全量覆盖，成功提示「已保存 12 个权限点」并写日志。
4. 超管角色权限树全选且禁用编辑，仅可查看。

### 7.7 F6 删除角色

1. 角色行点「删除」→ 服务端先查引用。
2. 成员数 > 0 → 拦截弹层展示引用人数与前 3 个成员，提供「去改派」；返回 409 `ROLE_IN_USE`。
3. 成员数为 0 → 二次确认后删除，写日志；预置角色删除按钮置灰。

### 7.8 F7 日志查询与详情

1. 按操作人、模块、时间范围、结果筛选，默认近 7 天倒序。
2. 点「详情」→ 右侧抽屉只读展示操作人、对象、前后值差异、IP、请求 ID。
3. 抽屉无保存 / 删除按钮，选中文本可复制，密码字段显示「已隐藏」。

### 7.9 加载、空、失败

| 场景 | 处理 |
| --- | --- |
| 登录中 | 按钮 loading，禁止重复提交 |
| 账号锁定 | 显示倒计时与「联系超管解锁」，不显示剩余尝试次数 |
| 列表为空 | 空态图 + 清除筛选 / 新建入口 |
| 无权限 | 403 页，显示缺失权限码与当前角色 |
| 保存失败 | 保留已勾选状态，提示重试，不静默丢弃 |
| 会话过期 | 弹层提示重新登录，保留当前筛选条件 |

---

## 8. 验收断言

### 8.1 正常路径

| ID | 前置 | 操作 | 期望 |
| --- | --- | --- | --- |
| S-N-01 | 超管已登录 | 创建子账号「周明 / 13900001111 / 商品运营」 | 创建成功，列表新增 1 条，日志记录创建人与初始角色 |
| S-N-02 | 新子账号 | 首次登录 | 强制弹改密层，改密后进入工作台，原密码失效 |
| S-N-03 | 子账号存在 | 停用并填写原因「离职」 | 状态停用，会话立即失效，登录返回 403 |
| S-N-04 | 已停用账号 | 启用 | 状态正常，可登录，角色与历史日志不变 |
| S-N-05 | 子账号存在 | 重置密码 | 旧会话失效，新密码可登录且强制改密，日志记录操作人 |
| S-N-06 | 正常账号 | 输入正确手机号与密码 | 登录成功，失败计数清零，记录时间与 IP |
| S-N-07 | 自定义角色 | 勾选 12 个权限点并保存 | 保存成功，日志记录权限变更，成员下次请求生效 |
| S-N-08 | 任一写操作 | 查看操作日志 | 新增 1 条记录，含操作人、对象、前后值、IP、结果 |
| S-N-09 | 1,000 条日志 | 按模块「用户」+ 近 7 天 + 成功筛选 | 结果与条件一致，分页总数联动 |
| S-N-10 | 超管登录 | 访问任意后台页面与接口 | 全部放行，权限树不可编辑 |
| S-N-11 | 自定义角色成员数为 0 | 删除角色 | 二次确认后删除成功，写日志 |
| S-N-12 | 预置五类角色 | 打开角色列表 | 五类齐全，超管标记「系统内置」，成员数与权限数正确 |
| S-N-13 | 账号已被锁定 | 超管解锁并填写原因 | 状态恢复正常、计数清零、可立即登录，解锁写日志 |
| S-N-14 | 商品运营角色 | 增加 2 个、移除 1 个权限点并保存 | 保存成功，角色编码与名称不变，成员下次请求生效 |
| S-N-15 | 角色权限树 | 勾选 `product:write` 与 `order:read` 并保存 | 两码均来自 §5.4 权威清单，保存成功并写日志 |

### 8.2 异常与边界

| ID | 前置 | 操作 | 期望 |
| --- | --- | --- | --- |
| S-E-01 | 商品运营无 `user:phone:read` | 调用用户详情接口 | 普通用户详情返回 200 且手机号脱敏；显式请求完整手机号时返回 403 `FORBIDDEN`，不返回完整手机号，并记失败审计 |
| S-E-02 | 手机号已存在 | 创建子账号 | 409 `PHONE_EXISTS`，字段级报错，不创建账号 |
| S-E-03 | 财务角色被 3 人引用 | 删除该角色 | 409 `ROLE_IN_USE`，弹层展示 3 名成员，角色保留 |
| S-E-04 | 唯一超管登录 | 停用自己 | 409 `SUPER_ADMIN_PROTECTED`，状态不变，写失败日志 |
| S-E-05 | 账号正常 | 连续 5 次输入错误密码 | 第 5 次返回 423 `ACCOUNT_LOCKED`，锁定 15 分钟 |
| S-E-06 | 已锁定 | 15 分钟内输入正确密码 | 仍返回 423，不签发会话，剩余时间递减 |
| S-E-07 | 任意日志 | 调用修改 / 删除接口或直连 UPDATE / DELETE | 接口 405 / 403，数据库拒绝，日志不变 |
| S-E-08 | 未注册手机号 | 登录 | 401 `BAD_CREDENTIALS`，提示与密码错误完全一致 |
| S-E-09 | 失败 4 次 | 第 5 次再失败 | 立即锁定，不等待第 6 次 |
| S-E-10 | 账号停用 | 登录 | 403 `ACCOUNT_DISABLED`，提示联系超管 |
| S-E-11 | 会话闲置 31 分钟 | 发起请求 | 401 `SESSION_EXPIRED`，回登录页并保留原路由 |
| S-E-12 | 超管角色 | 删除或裁剪权限 | 409 `SYSTEM_ROLE_PROTECTED`，权限保持全量 |
| S-E-13 | 系统仅 1 个超管 | 删除超管账号 | 拒绝，提示「系统必须保留唯一超管」 |
| S-E-14 | 删除角色事务中 | 并发新增该角色成员 | 删除与新增互斥，最终不出现成员挂在已删角色 |
| S-E-15 | 13 个月前日志 | 查询该时间段 | 无结果，提示「仅保留近 1 年」，不返回归档数据 |
| S-E-16 | 携带 C 端小程序 token | 调用后台接口 | 401，不识别为管理员，不返回任何后台数据 |
| S-E-17 | 商品运营无 `role:write` | 保存角色权限 | 403 `FORBIDDEN`，权限未变更，写失败日志 |
| S-E-18 | 新密码 `12345678` | 改密 | 400 `WEAK_PASSWORD`，字段级提示强度要求 |
| S-E-19 | 会话已持续 8 小时 | 发起请求 | 401 `SESSION_EXPIRED`，需重新登录；仅到期前主动操作可续期 |
| S-E-20 | 同一账号换 3 个 IP | 连续 5 次密码错误 | 仍按账号锁定 15 分钟，换 IP 不能绕过 |
| S-E-21 | 某角色参与过历史操作 | 角色改名后删除 | 旧日志仍显示操作时的角色名快照，不显示空白或新名 |
| S-E-22 | 预置角色「财务」未被引用 | 删除或修改编码 | 409 `SYSTEM_ROLE_PROTECTED`，角色保留、编码不变 |
| S-E-23 | 手机号属于已停用账号 | 用该手机号新建子账号 | 409 `PHONE_EXISTS`，提示去启用原账号，不创建新账号 |
| S-E-24 | 新账号首次登录未改密 | 直接调用业务接口 | 403 `PASSWORD_CHANGE_REQUIRED`，仅放行改密与退出 |
| S-E-25 | 重置密码成功 | 查看对应操作日志 | 日志无密码或哈希字段，手机号显示 `138****6621` |
| S-E-26 | 调用保存接口 | 提交清单外权限码 `order:export` | 400 `UNKNOWN_PERMISSION_CODE`，角色权限不变 |

---

## 9. 视觉与交互规范摘要

| 项目 | 约定 |
| --- | --- |
| 风格 | 与 01 商品、02 用户一致：Apple 风格、大留白、大圆角、弱阴影 |
| 画布 | 固定 1440，侧栏 232 + 内容 1208（内边距 32，内容区 1144）；不做响应式 |
| 字号 | 统一阶梯 `34 / 28 / 22 / 17 / 15 / 13 / 12 / 11 / 9.5 / 9`，不新增字号；数字 `tabular-nums`；设计稿作为历史视觉参考，不再逐处维护字号数值，以该阶梯为准（含 v0.7 三份平台参数设计稿） |
| 色彩 | 背景 #F5F5F7、正文 #1D1D1F、次要 #6E6E73、强调 #0071E3；成功 #1A7F45、警告 #A05A00、危险 #C8102E |
| 圆角 | 卡片 18、弹层 20、控件 10、按钮胶囊 999 |
| 图标 | 仅内联 SVG，禁止 emoji 与外部图片 / 字体 |
| 权限树 | 三级缩进 0 / 22 / 44px，父项半选态用横杠，超管全选禁用 |
| 日志 | 前后值用等宽数字与红绿差异底色，只读抽屉无保存按钮 |
| 安全提示 | 登录页明示「连续 5 次失败锁定 15 分钟」，不在错误提示中暴露账号存在性 |

---

## 10. 已确认问题与结论（v0.2）

2026-12-19 负责人确认 Q-01..Q-08 全部按建议执行，以下结论已同步至 §1.4、§4、§5、§6 与 §8；后续如需变更，须重新提出并记录结论与影响。

| ID | 状态 | 问题 | 结论（已确认） |
| --- | --- | --- | --- |
| Q-01 | 已确认 | 预置角色（超管除外）是否允许修改权限？ | 允许调整权限；禁止删除与修改编码，超管角色不可编辑 |
| Q-02 | 已确认 | 子账号手机号停用后是否释放给新账号？ | 不释放；保留审计，重建时引导启用原账号 |
| Q-03 | 已确认 | 登录态时长与闲置超时？ | 8 小时到期、闲置 30 分钟失效，停用 / 改密 / 换角色立即失效 |
| Q-04 | 已确认 | 初始密码如何交付？是否首次登录强制修改？ | 超管设置或系统生成，首次登录强制修改，不发短信 |
| Q-05 | 已确认 | 日志中手机号、金额等字段如何脱敏？ | 密码永不记录，手机号脱敏，金额与状态明文 |
| Q-06 | 已确认 | 一个子账号是否允许绑定多个角色？ | 单角色；权限不足时新建自定义角色 |
| Q-07 | 已确认 | 锁定是否按 IP 计数？超管能否手动解锁？ | 按账号计数、不区分 IP；超管可解锁并写日志 |
| Q-08 | 已确认 | 角色删除后历史日志中的角色如何展示？ | 存角色名快照，不受删除与改名影响 |

---

## 11. 交付与下一步

- 设计稿：[product-09-design.html](product-09-design.html)，包含登录页三种状态与改密 / 退出条、子账号列表、角色列表与权限树（菜单节点为结构码、业务码取 §5.4 权威清单）、操作日志列表与只读抽屉、403 页与 9 类异常态；共 8 个弹层（改密、子账号、重复手机号、重置密码、停用、解锁、超管拦截、角色引用拦截）。
- 本说明 v0.7：字段分组与 key 对齐 TECH §22（miniprogram 2 / pay 6 / share 1，共 3 组 9 字段；删除重复 `pay.app_id`）；验收断言仍为正常 16 条（PLT-N-01..16）/ 异常 22 条（PLT-E-01..22），全文累计正常 31 条 / 异常 48 条（S-* 15 / 26 + PLT-* 16 / 22）。
- 变更记录 v0.7（2026-12-27）：字段分组与 key 对齐 TECH §22，删除重复 pay.app_id，依据 CTO 2026-12-27 裁决。
- 对齐修订 v0.7（2026-12-27，依据 05 独立验收 O-PLT-01）：§12 与 TECH §22 统一——自检权限（POST self-check 需 `platform:read`）、保存契约（支持同组部分字段、无 version/Idempotency-Key、强校验与切换校验失败回滚、自动自检不回滚已保存配置、错误码与 §22.2 一致）、`overall` 与 `status` 枚举（`pass / warn / fail`）、`self_check` 不记审计、响应元数据（`masked`/`metadata`/`expiry_status`）与别名清单；同步三份设计稿。
- 变更记录 v0.6（2026-12-27）：按负责人 2026-12-27 决策六条追加 §12「平台参数配置」（2 组 9 字段、状态与流程、证书上传规则、自检边界、审计口径、与生产启动校验衔接、PLT 断言 38 条）；同步 §0 / §1 / §5.4（新增 `platform:read`）/ §7.1（P10）/ §9 字号口径。依据：负责人 2026-12-27 决策。
- 平台参数设计稿三份：[09-平台参数-01-配置总览.html](../design/09-平台参数-01-配置总览.html)、[09-平台参数-02-编辑与自检.html](../design/09-平台参数-02-编辑与自检.html)、[09-平台参数-03-证书与审计.html](../design/09-平台参数-03-证书与审计.html)；统一入口 [docs/design/design-index.html](../design/design-index.html)。
- 变更记录 v0.5（2026-12-27）：按负责人 2026-12-27 决策回写 S-E-01：普通用户详情返回 200 并脱敏；显式请求完整手机号且无 `user:phone:read` 时返回 403 并记失败审计。依据：负责人 2026-12-27 决策。
- 当前状态：09 平台参数后端已按 TECH §22 实现并通过独立验收（D-PLT-01 已修复），待前端验收；需求与实现口径以 [TECH.md](../../TECH.md) §22 为准。

---

## 12. 平台参数配置（v0.7）

依据：负责人 2026-12-27 决策六条——① 读写权限分离且写仅超管；② 先保存后自检且整组原子回滚；③ 自检不显示平台联通状态；④ 解密失败不静默回落环境变量；⑤ 平台证书 30 / 7 天预警且私钥无下载；⑥ 审计只记录字段名与来源。实现口径以 [TECH.md](../../TECH.md) §22 为准（2026-12-27 按 05 验收 O-PLT-01 对齐）。

### 12.0 一页结论

1. 平台参数指小程序（`miniprogram`）、支付（`pay`）与分享（`share`）三类配置，共 **3 组 9 个字段**（小程序 2 + 支付 6 + 分享 1）：库内加密保存、环境变量兜底；同一字段库内配置优先于环境变量，两者都没有才算未配置。小程序 AppID（`wechat_app_id`）同时用于小程序登录与 JSAPI 支付，不再单独维护支付 AppID。
2. 读权限与写权限分离：查看平台参数页、读取配置与手动本地自检（只读诊断）需 `platform:read`（超管旁路）；保存整组、上传证书 / 私钥、删除字段仅超管（`is_super = 1`）可执行，非超管直接调用返回 403 `SUPER_ADMIN_ONLY`；不新增 `platform:write` 权限码。
3. 保存整组原子提交：超管身份与字段强校验 → 单事务保存同组提交的字段（支持部分字段，未提交字段保持原值）→ 事务内全量密文解密切换校验与成功审计提交 → 原子切换运行时快照热生效 → 自动执行本地自检并返回结果。强校验失败整组不落库；切换校验失败整组回滚并保留旧运行时值；自动自检结果仅诊断展示，不撤销已提交保存。
4. 自检只做本地格式与密码学校验，不访问微信平台；结论枚举为 `overall ∈ pass | warn | fail`、逐项 `status ∈ pass | warn | fail`（另固定 3 项 `unverified`），界面与接口不出现「已联通」「已连接」「联通成功」「支付可用」等平台联通状态，固定说明「本地配置校验通过，不代表已在微信侧生效」。
5. 解密失败必须明确报错：库内存在密文但解密失败时，不得回落同名环境变量值；生产启动同样失败退出；运行期返回 503 `PLATFORM_SECRET_DECRYPT_FAILED`。
6. 平台证书剩余 ≤30 天黄色预警、≤7 天红色预警、≤0 天视为过期；商户 API 私钥仅可上传与替换，不提供查看、复制、下载、导出。
7. 审计只记字段名与来源（`db` / `env` / `missing`）：不记录任何字段值、密文、掩码片段、长度、哈希 / 指纹、PEM 或证书序列号；仅保存 / 删除（成功与失败）写审计，读取与手动自检不写审计。

### 12.1 范围与口径

| 分组 | 内容 |
| --- | --- |
| 范围内 | 字段清单与来源展示、读写权限分离、超管整组 / 部分字段保存与本地自检、事务原子回滚、平台证书与商户私钥上传 / 替换、30 / 7 天到期预警、手动只读自检、删除库内值回落环境变量、审计口径、与生产启动校验衔接 |
| 范围外 | 微信侧真实联通性测试、真实下单 / 退款 / 登录联调；支付宝 / 抖音等其他平台；多租户；证书历史版本与下载；自动轮换；独立「清除库内配置并回退环境变量」操作（本版由 DELETE `?confirm=true` 提供，未提交字段 = 保持原值，显式空串 / 纯空白被拒绝）；密钥托管服务建设 |

| 术语 | 含义 |
| --- | --- |
| 平台参数 | 小程序、支付与分享配置所需参数，字段见 §12.2 |
| 库内配置 | 保存在数据库中的平台参数值；所有字段统一以 AES-256-GCM 密文保存，实现细节归 03 在 TECH.md 维护 |
| 环境变量配置 | 与字段一一对应的既有环境变量（§12.2「对应环境变量」列） |
| 来源 | 字段当前生效值来自 `db`（库内配置）/ `env`（环境变量）/ `missing`（未配置）；由服务端按 §12.3 判定 |
| 整组 | 按 `miniprogram` / `pay` / `share` 三组分别保存；同组一次请求提交一个或多个字段，同一事务保存与回滚，未提交字段保持原值 |
| 本地自检 | 仅在服务端本地执行的格式、密码学与装配校验，不发起任何微信网络请求（§12.6） |
| 平台证书 / 公钥 | 微信支付平台证书或 RSA 公钥（`wechat_pay_platform_public_key`），用于回调验签；页面仅展示解析元数据 |
| 商户 API 私钥 | 商户侧 RSA 私钥（PEM），仅可上传 / 替换，禁止查看、复制、下载、导出 |

### 12.2 字段清单（3 组 9 字段，对齐 TECH §22.2）

| 分组（group） | 字段 key（field） | 界面名称 | 对应环境变量 | 敏感 | 必填 | 保存强校验 / 说明 |
| --- | --- | --- | --- | --- | --- | --- |
| `miniprogram` | `wechat_app_id` | 小程序 AppID | `WECHAT_APP_ID` | 否 | 是 | `wx` 开头、≥8 位、仅字母数字；同时用于小程序登录与 JSAPI 支付 |
| `miniprogram` | `wechat_app_secret` | 小程序 AppSecret | `WECHAT_APP_SECRET` | 是 | 是 | 8–128 位可打印 ASCII，无空白 / 控制字符 / 占位符；不回显 |
| `pay` | `wechat_pay_mch_id` | 微信支付商户号 | `WECHAT_PAY_MCH_ID` | 否 | 是 | 恰好 10 位数字 |
| `pay` | `wechat_pay_mch_serial_no` | 商户证书序列号 | `WECHAT_PAY_MCH_SERIAL_NO` | 否 | 是 | 8–64 位十六进制 |
| `pay` | `wechat_pay_private_key` | 商户 API 私钥 | `WECHAT_PAY_PRIVATE_KEY` | 是（仅上传，禁止下载） | 是 | PEM（PKCS#8 / PKCS#1）可解析为 RSA 私钥，RSA ≥2048 位，≤8KB；不可查看 / 下载 |
| `pay` | `wechat_pay_api_v3_key` | APIv3 密钥 | `WECHAT_PAY_API_V3_KEY` | 是 | 是 | 恰好 32 字节 ASCII，无空白 / 控制字符 / 占位符；密码框输入、不回显 |
| `pay` | `wechat_pay_platform_public_key` | 微信支付平台证书 / 公钥 | `WECHAT_PAY_PLATFORM_PUBLIC_KEY` | 否（仅返回元数据） | 是 | X.509 `CERTIFICATE` 或 `PUBLIC KEY` / `RSA PUBLIC KEY` 可解析，RSA ≥2048 位，≤16KB；证书未过期且已生效；见 §12.5 |
| `pay` | `wechat_pay_notify_url` | 支付回调地址 | `WECHAT_PAY_NOTIFY_URL` | 否 | 是 | 必须 `https`，有主机，路径非 `/`、无 `..` / `//` / 空白，字符集合法 |
| `share` | `share_link_base` | 分享链接基础域名 | `SHARE_LINK_BASE` | 否 | 是 | 合法 `http` / `https` URL，有主机，无用户信息、查询串、片段，路径为空或 `/` |

字段展示与返回口径：

- 分组顺序固定 `miniprogram`（2 字段）/ `pay`（6 字段）/ `share`（1 字段），共 9 字段；字段 key 以 TECH §22.2 规范 key 为准；PUT 按分组提交，支持同组部分字段。
- `PUT` / `DELETE` 同时接受对应环境变量名（大小写不敏感）与实现保留的点分别名：`mp.app_id` / `miniprogram.app_id`、`mp.app_secret` / `miniprogram.app_secret`、`pay.mch_id`、`pay.mch_serial_no`、`pay.private_key`、`pay.api_v3_key`、`pay.platform_cert` / `pay.platform_public_key`、`pay.notify_url`、`share.link_base` / `share.base_url`，服务端统一归一化为上表规范 key；`pay.app_id` 已删除，登录与 JSAPI 支付共用 `wechat_app_id`。
- 非敏感字段：字段视图返回 `masked`（部分掩码：AppID 前 2 后 4；商户号前 2 后 2；序列号前 4 后 4；URL 保留 `scheme://host/****`）与 `source`（库内优先）；`version` / `updated_by_name` / `updated_at` 仅来源为 `db` 时返回，未配置 `masked = null`。
- 敏感字段（`wechat_app_secret`、`wechat_pay_private_key`、`wechat_pay_api_v3_key`）：`masked` 固定 `"********"`（不含原值片段），不返回明文、密文、长度或原值；响应与日志不得出现值、密文或掩码片段。
- `wechat_pay_platform_public_key`：`metadata` 返回 `pem_type`、`serial_no`、`not_before`、`not_after`、`rsa_bits`、`fingerprint`、`expiry_status`（`valid / warn_30d / warn_7d / expired / no_expiry`）、`days_remaining`（无有效期公钥无此字段）；不回显 PEM 原文，不提供下载。
- `wechat_pay_private_key`：`metadata` 仅返回 `pem_type`、`rsa_bits`、`fingerprint`（SHA-256 摘要，非密钥材料）；不回显、不下载。
- 所有字段密文只入库，不存 OSS、不写明文临时文件、不入日志；证书与私钥文件经后台接口上传，不走 OSS 直传。
- `WECHAT_API_BASE`、`WECHAT_PAY_API_BASE`、`WECHAT_PAY_REQUEST_TIMEOUT_SECS` 等非凭据运行参数不进入本页，仍由环境变量 / 部署配置管理。

### 12.3 权限与来源判定

| 操作 | 权限要求 | 无权限返回 |
| --- | --- | --- |
| 查看平台参数页、读取配置与最近自检结果（GET） | 已登录 + `platform:read`（超管旁路） | 403 `FORBIDDEN`（不返回任何字段数据，不写审计） |
| 手动触发本地自检（POST `/admin/settings/platform/self-check`） | 已登录 + `platform:read`（超管旁路）；只读诊断 | 403 `FORBIDDEN`（不写审计） |
| 保存整组（PUT）、上传平台证书、上传 / 替换私钥、删除字段（DELETE） | 仅 `is_super = 1` 超管 | 403 `SUPER_ADMIN_ONLY`，写失败审计 |
| 未登录或携带 C 端 token | — | 401 |
| 越权写尝试 / 强校验失败 / 切换校验失败 / 删除缺 `confirm=true` | — | 拒绝并写失败审计（仅字段名、来源、结果与错误码，不记录提交内容） |

- 不新增 `platform:write` 权限码：写操作只认超管身份，避免通过角色授权绕过「写仅超管」。
- 仅有 `platform:read` 的账号页面为只读：可查看字段、来源、元数据与最近自检结果，并可触发只读本地自检；不渲染保存、上传、替换、删除入口。

来源判定（字段级独立计算，顺序固定）：

| 场景 | 使用值 | `source` | 说明 |
| --- | --- | --- | --- |
| 库内该字段有值且可解密 | 库内值（覆盖环境变量） | `db` | 库内优先 |
| 库内无值、环境变量有值（启动期非空快照） | 环境变量值 | `env` | 兜底来源 |
| 两者都无 | 无 | `missing` | 必填字段为 `missing` 即组「未配置」 |
| 库内有密文但解密失败 | 不提供值，明确报错 | `db`（错误态） | **不回落环境变量**，返回 503 `PLATFORM_SECRET_DECRYPT_FAILED` |

- 保存 / 删除通过后立即原子替换运行时快照，下一请求生效，无需重启；不主动失效已登录会话。
- 解密失败不得被缓存为环境变量值；错误修复（重新保存或修正密钥）前保持报错。

### 12.4 状态与流程

#### 12.4.1 状态

| 状态 | 判定 | 页面表现 | 运行时 |
| --- | --- | --- | --- |
| 未配置 | 任一必填字段 `source = missing` | 灰色「未配置」，引导超管配置 | 相关能力不可用，调用返回 503 `WECHAT_NOT_CONFIGURED` / `WECHAT_PAY_NOT_CONFIGURED` |
| 已生效 | 必填齐全、可读 / 可解密、最近自检 `overall = pass`、平台证书 `expiry_status = valid` | 绿色「本地配置校验通过」 | 使用生效配置 |
| 已生效 · 30 天预警 | 已生效且 `7 天 < 剩余 ≤ 30 天`（`expiry_status = warn_30d`） | 黄色「平台证书将在 N 天内过期」 | 正常使用，提示尽快更换 |
| 已生效 · 7 天预警 | 已生效且 `0 < 剩余 ≤ 7 天`（`expiry_status = warn_7d`） | 红色「平台证书将在 N 天内过期，请立即更换」 | 正常使用，强提示更换 |
| 已失效 | 平台证书已过期（`≤ 0`、`expiry_status = expired`）、库内密文解密失败或配置非法 | 红色错误并展示字段名 / 原因；解密失败不得显示为「环境变量」 | 相关能力拒绝请求并返回明确错误，不回落环境变量 |

- 自检报告字段：`checked_at`、`overall ∈ pass / warn / fail`、`items[13]`（每项含 `code / name / field / status(pass / warn / fail) / message`，证书预警项附 `warning_level = 30d | 7d`）、`unverified[3]`（固定 `status = "unverified"`）；无 `not_run` 状态，禁止联通态枚举或文案。
- GET 每次从库重载；若尚无最近自检结果则即时本地自检并返回（若库内存在损坏密文，重载先安装损坏快照并返回 503 `PLATFORM_SECRET_DECRYPT_FAILED`，不回落环境变量）。

#### 12.4.2 保存流程（先强校验、整组原子保存后自动自检）

| 步骤 | 服务端 / 前端动作 | 失败处理 |
| --- | --- | --- |
| 1 | 仅超管进入编辑；GET 展示当前字段、来源、`version`、最近自检；敏感字段不回填，未提交（前端省略该字段）表示保持原值（显式空串 / 纯空白返回 400 `EMPTY_VALUE`） | 非超管入口隐藏，直接调用 403 `SUPER_ADMIN_ONLY` 并写失败审计 |
| 2 | 前端本地校验后提交 `{ group, values }`（支持同组部分字段；不携带 `version` / `Idempotency-Key`）；提交中按钮禁用并显示 loading | 前端字段级提示，不发送请求 |
| 3 | 服务端校验：超管身份 → 分组合法（`miniprogram / pay / share`）→ `values` 非空 → 字段规范 key 与组归属 → 逐字段强校验（格式、PEM、RSA 位数、大小、证书有效期） | 400：`INVALID_GROUP` / `EMPTY_VALUES` / `UNKNOWN_PLATFORM_FIELD` / `FIELD_GROUP_MISMATCH` / `PLATFORM_FIELD_INVALID`（`details.rule`）/ `PLATFORM_CERT_EXPIRED` / `PLATFORM_CERT_NOT_YET_VALID` / `PLATFORM_FILE_TOO_LARGE`；整组不落库，写失败审计 |
| 4 | 单事务内取 `pg_advisory_xact_lock` 串行化，upsert 本次提交字段（首次 `version = 1`，再次 `version + 1`）；提交前读取全量行逐行解密校验（切换校验），并写入成功审计（字段名与来源） | 事务 / 数据库异常 500 `INTERNAL_ERROR`；切换校验失败 503 `PLATFORM_SECRET_DECRYPT_FAILED` 或明确错误码；整组回滚、库内值 / `version` 不变、旧运行时快照保留，写失败审计 |
| 5 | 提交成功后以单次写锁原子替换运行时快照（热生效，无需重启），自动执行本地自检并写入内存「最近自检结果」 | 保存已生效；自动自检结果仅诊断展示，不回滚本次保存 |
| 6 | 返回 `{ saved, group, updated_fields, sources, self_check, settings }`；`self_check` 为保存后自动自检结果，`settings` 为最新同 GET 结构 | — |

- 原子性：任何外部读取要么看到事务提交前的旧版本（含旧运行时快照），要么看到完整提交的新版本；快照替换为单次写锁，不存在部分字段生效。
- 部分字段与必填：PUT 不强制整组必填，只强校验本次提交字段；未提交字段保持原值；组内必填齐全性与证书有效性由 `self_check.overall` 如实反映，自检 `fail`（如组内仍有字段 `missing`）不撤销已提交保存。
- 并发与幂等：同组并发保存由 `pg_advisory_xact_lock` 串行处理，均按各自提交顺序生效，最终库内为单笔完整提交结果、不出现字段混合；无 `version` 入参 / 409 `VERSION_CONFLICT` / 409 `PLATFORM_CONFIG_BUSY`；不支持 `Idempotency-Key`，重复提交按每次保存生效（每次 `version + 1` 与一条成功审计），前端提交中禁用按钮。
- 删除：`DELETE /admin/settings/platform/{field}?confirm=true` 仅超管；`confirm` 非 `true` 返回 400 `CONFIRM_REQUIRED`；删除库内值并回落 env，事务内同样做全量密文切换校验，提交后原子切换快照并自动自检，响应 `{ deleted, field, source, self_check, settings }`，其中 `source` 为删除后新来源（`env` 或 `missing`）；库内不存在返回 404 `PLATFORM_CONFIG_NOT_FOUND`，未知字段返回 404 `UNKNOWN_PLATFORM_FIELD`。
- 手动「重新校验」：`POST /admin/settings/platform/self-check` 需已登录 + `platform:read`；只执行 §12.6 本地自检，不写配置、不改 `version`，更新内存最近自检并返回报告（含 `checked_at / overall / items[13] / unverified[3]`）；不写操作日志；解密失败返回 503 `PLATFORM_SECRET_DECRYPT_FAILED`。

#### 12.4.3 加载、空与失败

| 场景 | 处理 |
| --- | --- |
| 页面加载 | 骨架屏；加载失败显示错误码与重试，不展示伪造的成功 / 自检通过状态 |
| 组未配置 | 空态提示超管配置；只读账号显示「未配置」不可编辑 |
| 保存中 | 按钮 loading 并禁用，禁止重复提交 |
| 强校验 / 切换校验失败 | 保留用户输入，字段级或逐项展示失败原因；整组未保存或已整组回滚，明确提示旧配置继续生效 |
| 自动自检未通过 | 如实展示 `self_check.overall` 与逐项失败 / 预警原因；明确提示保存已生效但本地自检未通过（例如组内仍有字段未配置），不伪造通过 |
| 解密失败 | 红色错误指明字段名，提示联系技术处理；不展示、不回落环境变量值 |
| 无权限 | 403 页显示缺失权限码与当前角色 |

### 12.5 证书上传规则

通用规则：

- 文件均经后台接口上传至服务端解析校验，不走 OSS 直传、不存 OSS、不写明文临时文件；单次单个文件。
- 前端先校验扩展名与大小，服务端以内容解析为最终判定，不信任扩展名 / MIME；后端无文件名 / 扩展名规则，非 PEM 或类型不符一律 400 `PLATFORM_FIELD_INVALID`（`details.rule`）；失败字段级提示，整组不保存。
- 文件解析失败不写入任何部分结果。

| 对象 | 格式与大小 | 服务端校验 | 拒绝条件 | 保存 / 展示行为 |
| --- | --- | --- | --- | --- |
| 平台证书 / 公钥 `wechat_pay_platform_public_key` | `.pem` / `.cer`，UTF-8，≤16KB | X.509 `CERTIFICATE` 或 `PUBLIC KEY` / `RSA PUBLIC KEY` 可解析；公钥为 RSA 且 ≥2048 位；证书解析 `serial_no`（去前导零转大写）、`not_before`、`not_after` | 含 `PRIVATE KEY`；无法解析；非 RSA 或 <2048；证书未生效 / 已过期（`not_after ≤ 当前时间`）；超 16KB；类型不符（400 `PLATFORM_FIELD_INVALID`，`details.rule = PLATFORM_KEY_PARSE`；超限 400 `PLATFORM_FILE_TOO_LARGE`；过期 400 `PLATFORM_CERT_EXPIRED`；未生效 400 `PLATFORM_CERT_NOT_YET_VALID`） | 单证书模式：新证书保存强校验通过并提交后替换当前证书；旧证书不保留、不提供历史下载；页面仅展示元数据，不回显 PEM 原文、无下载入口 |
| 商户 API 私钥 `wechat_pay_private_key` | `.pem` / `.key`，UTF-8，≤8KB | 含 `PRIVATE KEY` 的 PEM（PKCS#8 或 RSA PKCS#1）；可解析为 RSA 私钥且 ≥2048 位 | 含 `CERTIFICATE`；损坏或无法解析；非 RSA 或 <2048；超 8KB；类型不符（400 `PLATFORM_FIELD_INVALID`，`details.rule = PRIVATE_KEY_PEM` / `PRIVATE_KEY_RSA_BITS`；超限 400 `PLATFORM_FILE_TOO_LARGE`） | 仅上传 / 替换；无查看、复制、下载、导出入口与接口；上传后清空前端文件选择；库内只存密文；替换即覆盖，不保留旧私钥历史；GET 仅 `masked = "********"` 与元数据 `pem_type / rsa_bits / fingerprint` |
| APIv3 密钥 `wechat_pay_api_v3_key` | 文本输入（密码框） | 恰好 32 字节 ASCII，不含空白 / 控制字符 / 占位符 | 长度不为 32 字节；含空白 / 控制字符 / 占位符（400 `PLATFORM_FIELD_INVALID`，`details.rule = API_V3_KEY_LENGTH` / 占位符） | 不回显、不落日志；库内只存密文；未提交（省略字段）表示保持原值，显式空串 / 纯空白返回 400 `PLATFORM_FIELD_INVALID`（`details.rule = EMPTY_VALUE`） |

平台证书到期预警（服务端按当前时间计算 `remaining = not_after - 当前时间`，界限按 30×24h 与 7×24h 精确判定）：

| `remaining` | `metadata.expiry_status` | 页面表现 | 对保存 / 生效的影响 |
| --- | --- | --- | --- |
| `> 30 天` | `valid` | 正常，显示剩余天数 | 自检项 `PLATFORM_CERT_EXPIRY` 为 `pass` |
| `7 天 < remaining ≤ 30 天`（含恰好 30×24h） | `warn_30d` | 黄色「平台证书将在 N 天内过期」 | 自检项 `status = warn`、`warning_level = 30d`，`overall = warn`，允许保存生效 |
| `0 < remaining ≤ 7 天`（含恰好 7×24h） | `warn_7d` | 红色「平台证书将在 N 天内过期，请立即更换」 | 自检项 `status = warn`、`warning_level = 7d`，`overall = warn`，允许保存生效 |
| `remaining ≤ 0` | `expired` | 红色「平台证书已过期」 | 保存强校验返回 400 `PLATFORM_CERT_EXPIRED` 且整组不落库；运行时拒绝依赖该证书的能力 |
| 无有效期（RSA 公钥） | `no_expiry` | 正常，不展示到期日 | 自检项 `pass`（`days_remaining` 不返回） |

### 12.6 本地自检边界

本地规则（`items`，共 13 项；`status ∈ pass | warn | fail`；缺失字段记为 `fail`）：

| 编号 | 检查项 `code` | 规则 |
| --- | --- | --- |
| C1 | `APP_ID_FORMAT` | AppID 以 `wx` 开头、≥8 位、仅字母数字 |
| C2 | `APP_SECRET_LENGTH` | Secret 8–128 位、可打印 ASCII、无空白 / 控制字符 / 占位符 |
| C3 | `MCH_ID_FORMAT` | 商户号恰好 10 位数字 |
| C4 | `MCH_SERIAL_HEX` | 序列号 8–64 位十六进制 |
| C5 | `API_V3_KEY_LENGTH` | APIv3 密钥恰好 32 字节 ASCII、无空白 / 控制字符 |
| C6 | `PRIVATE_KEY_PEM` | 私钥 PEM（PKCS#8 / PKCS#1）可解析为 RSA 私钥 |
| C7 | `PRIVATE_KEY_RSA_BITS` | 私钥 RSA 位数 ≥ 2048 |
| C8 | `PLATFORM_KEY_PARSE` | 平台证书 / 公钥 PEM 可解析为 RSA 且 ≥ 2048 位 |
| C9 | `PLATFORM_CERT_EXPIRY` | 未过期；剩余 ≤30×24h 为 `warn` / `warning_level = 30d`，≤7×24h 为 `warn` / `warning_level = 7d`，≤0 为 `fail`；公钥无有效期判 `pass` |
| C10 | `NOTIFY_URL_HTTPS` | 回调地址 scheme 为 `https` 且主机存在 |
| C11 | `NOTIFY_URL_PATH` | 路径非 `/`、无 `..` / `//` / 空白，字符集合法 |
| C12 | `SHARE_LINK_BASE_FORMAT` | 分享域名为合法 `http / https` URL，无用户信息 / 查询串 / 片段，路径为空或 `/` |
| C13 | `CONFIG_ENCRYPTION_KEY` | 配置加密密钥已配置（AES-256-GCM，密文版本 `v1`） |

- `overall`：任一 `fail` → `fail`；否则任一 `warn` → `warn`；否则 `pass`。
- `unverified`（固定 3 项，`status = "unverified"`，不计入本地 13 项）：`MCH_KEY_MATCH`（商户号与私钥匹配）、`CREDENTIAL_VALIDITY`（凭据真实有效）、`PUBLIC_REACHABILITY`（公网可达），文案统一「未验证：…」。
- 明确不做：不调用微信任何接口；不校验 AppID / AppSecret / 商户号 / APIv3 密钥 / 证书在微信侧真伪；不验证回调地址公网可达；不下单、不退款、不发起真实登录；不检测网络连通性。
- 结论只使用 `pass / warn / fail`（逐项 `status` 与 `overall`）；任何页面、接口字段、Toast、日志不得显示「已联通」「已连接微信」「联通成功」「支付可用」等平台联通状态；固定提示「本地配置校验通过，不代表已在微信侧生效」。
- `warn` 不阻断保存生效；自动自检 `fail` 只在响应的 `self_check` 与页面如实展示，不撤销已提交保存（强校验或切换校验失败才不落库 / 整组回滚，见 §12.4.2）。
- 手动自检与 GET 触发的自检均**不写操作日志（不记审计）**，只更新内存「最近自检结果」；响应与 `last_self_check` 返回 `checked_at / overall / items[13] / unverified[3]`。
- 保存强校验与自检共用规则：过期平台证书保存返回 400 `PLATFORM_CERT_EXPIRED` 且整组不落库；30 / 7 天预警不阻断保存，体现在 `self_check.items` 与 GET `metadata.expiry_status / days_remaining`。

### 12.7 审计口径

- 写入 09 操作日志（§5.5 / [TECH.md](../../TECH.md) §22.7）；`module = platform`，`object_type = platform_config`；`action` 为 `platform.config_update`（PUT 保存）/ `platform.config_delete`（DELETE 删除）；`result = 1` 成功、`0` 失败并带 `error_code`（如 `SUPER_ADMIN_ONLY`、`PLATFORM_FIELD_INVALID`、`PLATFORM_CERT_EXPIRED`、`CONFIRM_REQUIRED`、`PLATFORM_SECRET_DECRYPT_FAILED`、`INTERNAL_ERROR`）；操作人快照、IP、请求 ID、时间沿用 09 既有字段；`object_id / object_label` 记分组或字段名。
- `before_json` / `after_json` **只允许**以下结构与键：`fields`（本次提交字段名数组）、`sources`、`source_before` / `source_after`（每个字段来源 `db | env | missing`）；成功示例（保存 `wechat_app_secret`，来源由 `env` 变为 `db`）：

```json
{
  "fields": ["wechat_app_secret"],
  "sources": { "wechat_app_secret": "db" },
  "source_before": { "wechat_app_secret": "env" },
  "source_after": { "wechat_app_secret": "db" }
}
```

- 失败审计 `after_json = { "fields": [...], "result": "failed" }`，`before_json` 只含字段名与来源；严禁记录：字段值明文、密文、掩码片段、值长度、哈希 / 指纹、PEM 内容、证书序列号、错误详情中的用户输入。
- 失败审计覆盖：强校验失败、切换校验 / 解密失败、越权写尝试、删除缺 `confirm=true` / 未知字段 / 库内无值、数据库异常；敏感字段校验失败尝试同样只记字段名、来源与错误码。
- 读取接口（含无权限 403）与手动自检（POST self-check）**不写操作日志**；日志列表可按模块「平台参数」筛选，详情只读。

### 12.8 与启动校验的衔接（生产）

- 生产启动（`APP_ENV=production`）对 §12.2 的 9 个字段改为**连库后**校验：库内存在且可解密，或环境变量非空，任一存在即可；不再在连库前按 env 格式拦截（格式由保存强校验与本地自检负责）。
- 两者都缺时启动失败，一次性输出 `生产环境启动配置校验失败（连库后，共 N 项平台参数在 env 与数据库均缺失）：` 并逐行列出环境变量名与字段名，`exit 1`；不打印任何值、密文或 PEM。
- **库内有密文但解密失败时：必须报错，不得回落同名环境变量**——生产启动直接失败，输出 `平台参数加载失败（PLATFORM_SECRET_DECRYPT_FAILED）` 并 `exit 1`，不回落环境变量；运行期返回明确错误 `PLATFORM_SECRET_DECRYPT_FAILED`。
- 连库前硬依赖：`DATABASE_URL`、`CONFIG_ENCRYPTION_KEY`（新增必填，缺失 / 非法 exit 1）、`PHONE_ENCRYPTION_KEY`、`SERVICE_API_TOKEN`、`ANALYTICS_EXPORT_SIGNING_SECRET`、`OSS_*`、`REDIS_URL` 等仍按 TECH §21.2 / §22.6 校验；mock 适配器生产禁用不变。
- 优先级与运行期一致：库内配置存在即优先解密使用（不要求环境变量存在）；库内无配置时使用 env 快照值。

| 生产启动场景（以商户 API 私钥为例） | 结果 | 实际使用来源 |
| --- | --- | --- |
| 环境变量非空 + 库内无配置 | 启动通过 | `env` |
| 环境变量缺失 + 库内配置存在且可解密 | 启动通过 | `db` |
| 环境变量合法 + 库内存在密文但解密失败 | 启动失败（`PLATFORM_SECRET_DECRYPT_FAILED`，不回落 env） | 不启动 |
| 环境变量缺失 + 库内无配置 | 启动失败（列出全部缺失字段名与 env 名） | 不启动 |
| 非生产（`development` / `test`） | 不强制生产必需校验，保留 mock / 开发行为；但库内密文解密失败同样启动失败，不静默回落环境变量 | 按来源判定 |

- 运行期（非启动）解密失败且业务调用依赖该凭据时（微信登录、支付预支付 / 退款 / 回调验签等）：返回 503 `PLATFORM_SECRET_DECRYPT_FAILED`，不回落环境变量、不发起外部请求、不返回密钥材料。

### 12.9 验收断言

#### 正常路径（PLT-N-01..16）

| ID | 前置 | 操作 | 期望 |
| --- | --- | --- | --- |
| PLT-N-01 | 超管已登录；小程序、支付与分享配置混合来源（部分库内、部分环境变量） | 打开 `/admin/settings/platform` | 200；`groups` 为 3 组 9 字段（`miniprogram` 2 / `pay` 6 / `share` 1）；非敏感字段返回 `masked`（部分掩码）与 `source`（`db / env / missing`）；敏感字段 `masked = "********"` 且无明文、密文、原值片段；证书 / 公钥返回 `metadata`（`serial_no / not_before / not_after / rsa_bits / fingerprint / expiry_status / days_remaining`），私钥 `metadata` 仅 `pem_type / rsa_bits / fingerprint`；`last_self_check` 含 `checked_at / overall / items[13] / unverified[3]` |
| PLT-N-02 | 环境变量已配置且库内未配置（如 APIv3 密钥来自环境变量） | 查看字段行与来源 | `source = env`、`configured = true`、敏感字段 `masked = "********"`，响应不含 env 原值；运行时使用环境变量，页面不因库内无记录而显示未配置 |
| PLT-N-03 | 超管；其余组已配置完整 | 修改微信小程序组（AppID + AppSecret）并保存 | 200 `saved = true`、`group = miniprogram`、`updated_fields` 含两字段、`sources` 为 `db`、`version` 首次 1 再次递增、`self_check.overall = pass`；枚举仅 `overall / status ∈ pass | warn | fail`，界面与响应不含任何平台联通状态文案；下一请求使用新配置（热生效） |
| PLT-N-04 | 超管；库内未配置微信支付组，其他组已配置 | 填写支付组 6 字段（商户号、商户证书序列号、商户 API 私钥、APIv3 密钥、平台证书 / 公钥、回调地址）并保存 | 200 `saved = true`，`updated_fields` 含 6 字段，库内落 6 行密文（`v1:` 前缀不可读）、来源为 `db`；平台证书解析出 `serial_no / not_before / not_after / rsa_bits / expiry_status = valid / days_remaining`；`self_check.overall = pass`；运行时优先使用库内值覆盖同名环境变量 |
| PLT-N-05 | 超管 | 保存合法平台证书 PEM（≤16KB、X.509、RSA ≥2048、非私钥、有效期 >30 天） | 200；`metadata` 返回序列号（去前导零转大写）、`not_before / not_after`、`rsa_bits`、`fingerprint`、`days_remaining`、`expiry_status = valid`；`self_check.items` 项 `PLATFORM_KEY_PARSE` 与 `PLATFORM_CERT_EXPIRY` 为 `pass`；响应不回显 PEM 原文、无下载入口 |
| PLT-N-06 | 平台证书剩余 18 天 | 打开配置页并调用读取接口 | `metadata.expiry_status = warn_30d`、返回 `days_remaining`；页面显示黄色「平台证书将在 N 天内过期」；`self_check.items` 的 `PLATFORM_CERT_EXPIRY` 为 `status = warn`、`warning_level = 30d`，`overall = warn`，允许保存生效 |
| PLT-N-07 | 平台证书剩余 5 天 | 打开配置页并调用读取接口 | `metadata.expiry_status = warn_7d`；页面显示红色「平台证书将在 N 天内过期，请立即更换」；已有配置仍可读取，`self_check.overall = warn`（`warning_level = 7d`），保存不阻断 |
| PLT-N-08 | 已有平台证书；超管未改私钥 | 仅提交新平台证书并保存 | `updated_fields` 仅 `wechat_pay_platform_public_key`，其 `metadata` 更新为新 `serial_no / not_after / fingerprint`；未提交的敏感字段 `masked / source / version` 不变；审计记录字段名与来源 |
| PLT-N-09 | 任一保存成功 | 查看 09 操作日志（模块 = 平台参数） | 新增 1 条 `action = platform.config_update`、`object_type = platform_config`、`result = 1`；`before_json / after_json` 仅含 `fields / sources / source_before / source_after`（来源 `db / env / missing`），不含任何值、密文、掩码片段、长度、指纹、PEM 或证书序列号；详情只读 |
| PLT-N-10 | 库内已有整组配置且可解密 | 超管修改分享组 `share_link_base` 与支付组回调地址等非敏感字段并保存，随后读取 | 保存成功即时生效、无需重启；读取返回新值，来源为 `db`，`version` 按保存次数递增；`updated_by_name / updated_at` 更新；运行时分享域名动态生效 |
| PLT-N-11 | 非超管子账号仅有 `platform:read` | 打开平台参数页、调用读取接口与手动自检接口 | GET 200、POST `/admin/settings/platform/self-check` 200（只读诊断允许）；敏感字段仅见 `masked` 与来源；PUT / DELETE 返回 403 `SUPER_ADMIN_ONLY` 并写失败审计；页面不展示保存、上传、替换、删除入口，可查看并触发只读自检 |
| PLT-N-12 | 拥有 `platform:read` 的账号（含只读或超管） | 调用 `POST /admin/settings/platform/self-check` | 200 返回 `{ checked_at, overall, items[13], unverified[3] }`；不写配置、不改 `version`、不刷新数据库值；仅更新内存 `last_self_check`；不写操作日志（不记审计） |
| PLT-N-13 | 生产启动；环境变量未配置平台凭据、库内 9 字段完整且可解密 | 启动服务 | `APP_ENV=production` 连库后校验通过（库内存在且可解密即可）；服务正常监听；运行时使用库内配置；GET 9 字段 `source = db` |
| PLT-N-14 | 生产启动；环境变量完整、库内无平台配置 | 启动服务 | 连库后校验通过；运行时使用环境变量；GET 来源 `env` |
| PLT-N-15 | 两个超管同时提交同一组（可分别不同字段或整组，不携带 `version`） | 同时保存 | 两笔均 200（`pg_advisory_xact_lock` 串行处理，无 409）；最终库内为单笔完整提交结果、无字段混合；每笔成功保存各自 `version + 1` 并各写 1 条成功审计；无 `VERSION_CONFLICT` / `PLATFORM_CONFIG_BUSY` |
| PLT-N-16 | 商户 API 私钥与平台证书已配置 | 检查页面、读取接口及常见下载路径（`/admin/settings/platform/{field}/download`、`/export`、`/private-key`） | GET 中私钥 `masked = "********"`、`metadata` 仅 `pem_type / rsa_bits / fingerprint`，无明文 / 密文 / PEM；平台证书仅返回解析元数据；7 类下载 / 导出 / 查看路径 × 3 身份均 404 / 405，响应不含 PEM；页面无下载 / 复制 / 查看私钥入口 |

#### 异常与边界（PLT-E-01..22）

| ID | 前置 | 操作 | 期望 |
| --- | --- | --- | --- |
| PLT-E-01 | 非超管账号无 `platform:read` | 访问平台参数页或调用 GET / POST self-check 接口 | 403 `FORBIDDEN`，不返回任何字段值、来源或证书元数据；不写审计（读取失败不留痕） |
| PLT-E-02 | 仅有 `platform:read` 的非超管 | 直接调用 PUT 保存、DELETE 删除或上传接口 | 403 `SUPER_ADMIN_ONLY`，配置与 `version` 不变，写失败审计（`result = 0`、`error_code = SUPER_ADMIN_ONLY`，不含提交内容）；POST self-check 允许 200 |
| PLT-E-03 | 未登录或携带 C 端小程序 token | 调用平台参数 GET / PUT / POST self-check / DELETE 接口 | 401，不识别为管理员，不返回任何配置数据（8 组组合一致） |
| PLT-E-04 | 超管 | 提交组内合法部分字段（如支付组缺其他必填，或删证书后仅保存回调地址） | 200 `saved = true`（支持部分字段，不返回 400 `PLATFORM_VALIDATION_FAILED`）；本次提交字段强校验通过即落库并热生效；`self_check.overall` 如实为 `fail`（缺失项 / `PLATFORM_KEY_PARSE` 等 `fail`）；需清除时走 DELETE `?confirm=true` |
| PLT-E-05 | 超管 | 提交非法组名、空 `values`、未知字段 / 跨组字段 / 已删除的 `pay.app_id`、显式空串，或非法格式（AppID / 商户号 / 序列号 / APIv3 / 回调地址 / 分享域名） | 400，返回 `INVALID_GROUP` / `EMPTY_VALUES` / `UNKNOWN_PLATFORM_FIELD` / `FIELD_GROUP_MISMATCH` / `PLATFORM_FIELD_INVALID`（`details.rule`）；响应不回显提交值；整组不保存（0 行变化），写失败审计（仅字段名与错误码） |
| PLT-E-06 | 超管 | 上传伪造平台证书（内容为私钥、乱码或非证书） | 400 `PLATFORM_FIELD_INVALID`（`details.rule = PLATFORM_KEY_PARSE`），不写入证书元数据，整组不保存 |
| PLT-E-07 | 超管 | 上传已过期平台证书（`not_after ≤ 当前时间`） | 400 `PLATFORM_CERT_EXPIRED`；整组不落库 / 回滚，旧证书密文、`version` 与元数据不变，写失败审计 |
| PLT-E-08 | 超管 | 上传超过 16KB 的平台证书，或非 PEM / `.p12` / `.pfx` / `.zip` 等不支持内容 | 超限 400 `PLATFORM_FILE_TOO_LARGE`；不支持内容 400 `PLATFORM_FIELD_INVALID`（`details.rule = PLATFORM_KEY_PARSE`）；服务端只按内容判定、无文件名 / 扩展名规则；不入库 |
| PLT-E-09 | 超管 | 上传损坏私钥、含 `CERTIFICATE` 的私钥文件、非 RSA 私钥或 RSA < 2048 私钥 | 400 `PLATFORM_FIELD_INVALID`（`details.rule = PRIVATE_KEY_PEM` / `PRIVATE_KEY_RSA_BITS`）；整组不保存，旧私钥继续生效 |
| PLT-E-10 | 超管 | 上传超过 8KB 的商户 API 私钥文件 | 400 `PLATFORM_FILE_TOO_LARGE`，字段级提示；无部分保存，旧私钥不变 |
| PLT-E-11 | 超管；先保存非法字段与合法同组字段，或库内已存在损坏密文行时保存其他组 | 提交保存 | 强校验失败先于事务：400 `PLATFORM_FIELD_INVALID` 整组 0 行落库；损坏行切换校验失败：503 `PLATFORM_SECRET_DECRYPT_FAILED` 整组回滚（`version` 与旧运行时快照不变）+ 失败审计；无 `PLATFORM_SELF_CHECK_FAILED` / `rolled_back` 字段 |
| PLT-E-12 | 超管保存过程中数据库写入异常（如回收写权限模拟） | 提交保存 | 整组回滚，返回 500 `INTERNAL_ERROR`，写失败审计（`result = 0`，不含提交值）；页面保留用户输入提示重试；重新读取仍为保存前完整配置 |
| PLT-E-13 | 同一组并发整组保存（两个请求同时到达） | 同时提交 | `pg_advisory_xact_lock` 串行处理，两笔均 200（无 409 `PLATFORM_CONFIG_BUSY`）；最终库内为单笔完整提交，不出现混合字段，每次成功保存各自 `version + 1` 并写成功审计 |
| PLT-E-14 | 超管 | 相同保存请求重复提交两次（无 `Idempotency-Key`） | 不承诺幂等：两次均生效（`version` 递增两次、写 2 条成功审计）；前端提交中禁用按钮防连点；不伪造「只生效一次」 |
| PLT-E-15 | 库内敏感字段密文存在但无法解密（密钥错误或密文损坏），同名环境变量存在且合法 | 读取配置 / 触发使用该凭据的接口 | 503 `PLATFORM_SECRET_DECRYPT_FAILED`（GET / 自检 / 运行期一致）；不回退环境变量值、不返回任何字段数据、不发起外部请求；页面红色错误指明字段名，不显示为「环境变量」 |
| PLT-E-16 | 生产启动；环境变量与库内配置均缺少任一必填平台字段（如商户私钥） | 启动服务 | 连库后校验失败 `exit 1`，输出 `生产环境启动配置校验失败（连库后，共 N 项平台参数在 env 与数据库均缺失）：` 并列全缺失 env 名与字段名；不打印任何配置值；不进入监听 |
| PLT-E-17 | 生产启动；库内存有某敏感字段密文但解密失败，且同名环境变量合法 | 启动服务 | 启动失败 `exit 1`，输出 `平台参数加载失败（PLATFORM_SECRET_DECRYPT_FAILED）` 并指明字段；不得回落环境变量启动；非生产同样失败；错误输出不含密文、明文或密钥 |
| PLT-E-18 | 非超管（含仅读账号）或匿名 | 请求平台证书 / 私钥下载或导出端点 | 404 / 405（不泄露端点存在）；响应不含 PEM、私钥或证书文件；页面无任何私钥下载 / 复制 / 查看入口 |
| PLT-E-19 | 平台证书剩余时间恰为 30×24h、7×24h、0 或负数 | 调用读取接口并尝试保存 | 边界按服务端当前时间：=30 天 `warn_30d`、=7 天 `warn_7d`、≤0 `expired`；`expired` 保存返回 400 `PLATFORM_CERT_EXPIRED` 且整组不落库；`warn_*` 不阻断生效；无有效期公钥为 `no_expiry` 判 `pass` |
| PLT-E-20 | 超管编辑敏感字段时不提交（省略字段 / 不重新上传 / 不输入新值）或显式提交空串 / 纯空白 | 保存 | 未提交保持原值，不被当作清空或降级为环境变量，来源与 `configured` 不变；显式空串 / 纯空白返回 400 `PLATFORM_FIELD_INVALID`（`details.rule = EMPTY_VALUE`），不清空、不回落 env |
| PLT-E-21 | 运行中库内敏感字段解密失败，env 存在合法同名值 | 小程序登录 / 微信支付预支付、退款、回调验签等依赖平台凭据的请求 | 返回 503 `PLATFORM_SECRET_DECRYPT_FAILED`（预支付路径亦不得被吞成 `WECHAT_PAY_NOT_CONFIGURED`，D-PLT-01 回归）；不回落环境变量、不发起微信支付或其他外部请求、不返回任何密钥材料 |
| PLT-E-22 | 构造含敏感标记的提交内容（AppSecret / APIv3 / 私钥 / 平台证书） | 保存成功与失败各一次，随后检索响应、操作日志与应用日志 | 审计 `before_json / after_json`、错误响应与应用日志均不含明文、密文、掩码片段、长度、指纹、PEM 或证书序列号，仅出现字段名、来源与错误码；业务成功响应 `settings` 按 TECH §22.2 仅对证书 / 公钥返回 `serial_no / fingerprint` 元数据、私钥返回 `fingerprint` 元数据（不含任何原料） |

### 12.10 页面清单与设计稿

| 编号 | 页面 / 面板 | 端 | 关键操作 | 对应需求 |
| --- | --- | --- | --- | --- |
| P10-1 | 平台参数配置总览 `/admin/settings/platform` | 后台 1440 | 三组（`miniprogram` / `pay` / `share`）字段与来源展示、只读视图、预警条、本地自检摘要 | PLT-N-01/02/05/06/07/11/16 |
| P10-2 | 编辑整组与保存自检面板 | 后台 1440 | 整组 / 部分字段表单、保存并自检、成功热生效、强校验与切换校验失败回滚提示、证书 / 私钥上传弹层 | PLT-N-03/04/08/10/12/15、PLT-E-04..14/20 |
| P10-3 | 证书与审计面板 | 后台 1440 | 30 / 7 天预警阈值、上传规则、权限与异常态、审计只读详情、启动校验对照 | PLT-N-09/13/14、PLT-E-01..03/06..10/15..19/21/22 |

三份设计稿（固定 1440，无 emoji，字号阶梯 `34/28/22/17/15/13/12/11/9.5/9`，仅内联 SVG、无外链，统一入口 [docs/design/design-index.html](../design/design-index.html)）：

1. [09-平台参数-01-配置总览.html](../design/09-平台参数-01-配置总览.html)：配置总览、字段来源、预警条、只读视图、自检摘要与边界。
2. [09-平台参数-02-编辑与自检.html](../design/09-平台参数-02-编辑与自检.html)：整组 / 部分字段编辑、保存并自检、强校验与切换校验失败回滚提示、平台证书上传弹层、商户私钥上传弹层。
3. [09-平台参数-03-证书与审计.html](../design/09-平台参数-03-证书与审计.html)：证书四态与 30 / 7 天阈值、上传规则、权限与异常状态墙、审计只读详情、生产启动校验对照。
