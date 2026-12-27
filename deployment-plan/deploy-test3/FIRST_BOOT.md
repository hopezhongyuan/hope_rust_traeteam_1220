# 首次引导（test3）：生产启动变量、临时 env 引导与后台平台参数

> 适用：`deploy.sh` 首次部署到 `test3.aition.xin`（代码基线 `dd6e61a`）。  
> 核心矛盾：`APP_ENV=production` 启动时，除硬性环境变量外，还要求 **9 项平台参数**（微信/支付/分享）在 `platform_config` 表或环境变量中“至少存在一项”。空库 + env 为空 → 启动校验失败退出，无法进后台填写。本脚本用受控的“临时引导 env → 后台入库 → 自动移除 env → 重启”解决。  
> 安全：后台保存的真实 Secret/私钥/APIv3 密钥只加密入库，不要写入 env、聊天或工单；支付私钥在后台禁止下载。

---

## 1. 生产模式启动需要什么

### 1.1 代码强校验/生产必设环境变量（最终态见 `/etc/hope/shop-api.env`，root 600）

| 类别 | 变量 | 说明 |
| --- | --- | --- |
| 启动硬必需（10 项） | `DATABASE_URL`、`CONFIG_ENCRYPTION_KEY`、`PHONE_ENCRYPTION_KEY`、`SERVICE_API_TOKEN`、`ANALYTICS_EXPORT_SIGNING_SECRET`、`OSS_ENDPOINT`、`OSS_BUCKET`、`OSS_ACCESS_KEY_ID`、`OSS_ACCESS_KEY_SECRET`、`REDIS_URL` | 缺失/非法/占位符会启动失败；脚本自动生成/写入（OSS AK 由负责人运行时提供） |
| 运行模式（1 项） | `APP_ENV=production` | 禁止拼写错误；production 下禁止 mock 适配器 |
| 适配器（4 项） | `WECHAT_ADAPTER=real`、`WECHAT_PAY_ADAPTER=real`、`MARKETING_ADAPTER=internal`、`DISTRIBUTION_WECHAT_ADAPTER=real` | 任一为 `mock` 启动失败 |
| 连接池（建议/脚本已设） | `DATABASE_MAX_CONNECTIONS=20`、`DATABASE_ACQUIRE_TIMEOUT_SECS=8`、`DATABASE_CONNECT_TIMEOUT_SECS=5` | 单实例 4C8G 预算：20 + 预留 ≤ 40 ≤ PG `max_connections`（默认 100） |
| OSS 读取基址 | `OSS_PUBLIC_BASE_URL` | 默认 `https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`（公共读直连路径）；私有桶 + CDN 时改为 CDN 域名，见 §4 |
| 迁移单独文件 | `/etc/hope/migrate.env` 的 `MIGRATION_DATABASE_URL` | **只在部署/迁移时使用**，不放进 `shop-api` 的 env |

> 说明：`TECH.md` §21.2 的“17 项”是 §22 之前口径（9 项硬必需 + 8 项微信/支付 env）；`dd6e61a` 已改为 10 项硬必需 + 9 项平台参数（后台库优先）。最终态 **不应该** 有 `WECHAT_*` / `WECHAT_PAY_*` / `SHARE_LINK_BASE` 环境变量。

### 1.2 9 项平台参数（后台“系统设置 → 平台参数”填写，入库）

| 分组 | 字段 | 填写说明 |
| --- | --- | --- |
| 小程序 | 小程序 AppID、AppSecret | 真实小程序凭据；AppID 以 `wx` 开头、≥8 位字母数字；Secret 8–128 位无空白/占位符 |
| 微信支付 | 商户号、商户证书序列号、商户 API 私钥、APIv3 密钥、微信支付平台证书/公钥、支付回调地址 | 商户号 10 位数字；序列号 8–64 位十六进制；私钥 PEM RSA ≥2048；APIv3 32 字节 ASCII；平台证书/公钥 RSA ≥2048 且未过期；回调地址必须 HTTPS：`https://test3.aition.xin/mp/payments/wechat/notify` |
| 分享 | 分享链接基础域名 | 合法 http/https、仅 scheme+host（如 `https://test3.aition.xin`），无路径/查询串；当前仓库无 H5 商城落地页，test3 仅作小程序 path/query 分享与占位 |

自检 13 项本地规则通过只代表格式/密码学解析正确；`MCH_KEY_MATCH`、`CREDENTIAL_VALIDITY`、`PUBLIC_REACHABILITY` 三项固定为 `unverified`，不代表真实联通。支付/微信真实可用性必须按 §6 实测。

---

## 2. 临时引导机制（脚本自动处理）

当脚本迁移完成后发现 `platform_config` 中上述 9 个字段未全部入库时，会在 `/etc/hope/shop-api.env` 末尾写入受管块（已存在则重建）：

```dotenv
# >>> HOPE_BOOTSTRAP_PLATFORM_BEGIN
# 临时首次引导占位值（非真实参数）：仅用于通过生产启动的“9 项平台参数存在”校验。
# ...说明...
WECHAT_APP_ID=bootstrap-pending
WECHAT_APP_SECRET=bootstrap-pending
WECHAT_PAY_MCH_ID=bootstrap-pending
WECHAT_PAY_MCH_SERIAL_NO=bootstrap-pending
WECHAT_PAY_PRIVATE_KEY=bootstrap-pending
WECHAT_PAY_API_V3_KEY=bootstrap-pending
WECHAT_PAY_PLATFORM_PUBLIC_KEY=bootstrap-pending
WECHAT_PAY_NOTIFY_URL=bootstrap-pending
SHARE_LINK_BASE=bootstrap-pending
# <<< HOPE_BOOTSTRAP_PLATFORM_END
```

- 这些占位值**不是真实参数**，仅让进程通过启动时的“是否存在”检查；此时真实微信登录/支付会失败，属于预期。**不要**对外宣称可用，也不要把测试支付接进来。
- 脚本只修改自己的 `>>> ... <<<` 块；若块外已手工写了某项真实 env，则尊重它，不为该项添加占位（但仍建议最终全部入库并从 env 删除）。
- 当 9 项全部出现在数据库后（后台保存成功），**重新执行 `deploy.sh`**：脚本检测 9/9，自动删除整个引导块并重启；最终 env 不含任何平台参数。脚本只管理自己的块，块外手工残留的 `WECHAT_*` 等会以 WARN 提示，不会擅自删。
- 如果只保存了部分分组（例如只保存了小程序 2 项），数据库计数为 2/9，引导块仍保留其余 7 项占位；继续保存剩余分组后再重跑即可。

---

## 3. 首次部署 → 后台填写 → 移除引导（按顺序）

### 步骤 0：准备（服务器上操作）

- 确认已按 `README.md` 准备好并执行 `sudo bash deploy.sh` 成功（摘要显示服务/HTTPS/首页自检通过）。
- 若脚本未新建超管（摘要显示“已有 super_admin”），跳过步骤 2；若新建了，继续。

### 步骤 1：查看摘要中的关键信息

终端摘要/`/var/log/hope/deploy-*.log` 中确认：

- `平台参数：pending（数据库 0/9；.env 含临时引导占位…）`
- `超管状态：已创建 super_admin（手机号 …；随机口令仅保存在 /root/hope-admin-initial.txt…）`
- `OSS：… PublicBase=…`（公共读直连或自定义/CDN）
- `Caddy：KEEP_CADDY=…`、`Caddyfile 备份：…`

### 步骤 2：登录后台并改密（仅首次新建超管）

```bash
# 只在本机 root 会话查看；不要截图、不要发到聊天/工单
sudo cat /root/hope-admin-initial.txt
```

1. 浏览器打开 `https://test3.aition.xin/`，用文件中的手机号 + 初始密码登录。
2. 系统会要求修改密码：设置 8–20 位含大小写字母与数字的新密码；完成改密。
3. 确认新密码可重新登录后，删除明文文件：
   ```bash
   sudo shred -u /root/hope-admin-initial.txt
   ```
   若忘记改密或文件已删，按 `README.md` §7 的“超管登录失败”受控处理；不要删库。

### 步骤 3：处理 OSS（二选一，脚本不会自动改桶权限）

- **方案 A（试部署默认，公共读直连）**：在阿里云 OSS 控制台将 `rust-b2c-hope-1227` 读写权限改为 **公共读**（不要公共读写；如开启“阻止公共访问”按提示放行），并配置 CORS（来源 `https://test3.aition.xin`，方法 `POST/GET/HEAD`）。`OSS_PUBLIC_BASE_URL` 保持默认 `https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`。
- **方案 B（保持私有 + CDN 回源，手工）**：不开公共读；按 `README.md` §6 配置 CDN 加速域名（单独域名 + ICP 备案 + HTTPS 证书 + 私有 Bucket 回源），然后设置 `OSS_PUBLIC_BASE_URL` 为 CDN 域名：
  ```bash
  export OSS_PUBLIC_BASE_URL='https://cdn-test3.<你的域名>'
  # 用 README §3 的 sudo --preserve-env=...（或交互）重跑 deploy.sh
  ```
  未设置 CDN 前，私有桶用默认直连域名读取会 403；这符合预期，不是脚本故障。

### 步骤 4：后台填写平台参数

1. 以超管登录 → **系统设置 → 平台参数**（路由 `/admin/settings/platform`）。
2. 填写三组：
   - **小程序**：真实 AppID、AppSecret；
   - **微信支付**：商户号、商户证书序列号、商户 API 私钥（PEM，禁止下载）、APIv3 密钥、微信支付平台证书/公钥（注意 30/7 天到期预警，过期禁止保存）、支付回调地址 `https://test3.aition.xin/mp/payments/wechat/notify`；
   - **分享**：`https://test3.aition.xin`（合法无路径/查询串；如后续有独立分享域名再改）。
3. 每组保存后等待自动自检；点击/调用“重新自检”，确认：
   - 9 个字段全部 `configured=true` 且 `source=db`；
   - 13 项本地自检无 `fail`（证书临期可能 `warn`）；
   - 3 项 `unverified` 属正常，**不代表真实联通**。
4. 不要在此阶段做真实支付验收；先完成引导收尾。

### 步骤 5：移除临时引导 env（自动或手工）

#### 方式一（推荐）：重跑 `deploy.sh` 自动移除

用与首次相同的命令重跑（若选了方案 B，带上 `OSS_PUBLIC_BASE_URL`；OSS AK 会从现有 `.env` 复用，不必重新输入，除非要更换）：

```bash
cd /root/deploy-test3
sudo bash deploy.sh
# 或非交互：sudo --preserve-env=OSS_ACCESS_KEY_ID,OSS_ACCESS_KEY_SECRET,OSS_PUBLIC_BASE_URL,... bash deploy.sh
```

脚本会：检测数据库平台字段 `9/9` → 从 `/etc/hope/shop-api.env` 删除 `# >>> HOPE_BOOTSTRAP_PLATFORM_BEGIN ... # <<< ... END` 整块（先备份到 `/etc/hope/backup/`）→ 重启 `shop-api` → 自检 `/healthz`、首页、`/internal/*` 等。成功摘要应为：

```text
平台参数：complete（数据库 9/9；无临时平台 env）
```

并在日志中看到“平台参数引导完成：9/9 已入库，临时引导 env 已移除”。

#### 方式二（手工，仅当无法重跑脚本时）

```bash
# 1) 备份（root 600）
sudo install -d -m 700 /etc/hope/backup
sudo sh -c 'umask 077; cp -a /etc/hope/shop-api.env /etc/hope/backup/shop-api.env.pre-finalize.$(date -u +%Y%m%dT%H%M%SZ).bak'

# 2) 仅删除受管引导块（不会动其他变量）
sudo sed -i '/^# >>> HOPE_BOOTSTRAP_PLATFORM_BEGIN$/,/^# <<< HOPE_BOOTSTRAP_PLATFORM_END$/d' /etc/hope/shop-api.env
sudo chmod 600 /etc/hope/shop-api.env

# 3) 只检查变量名，不打印任何值（确认平台变量已消失）
awk -F= '/^[A-Z]/{print $1}' /etc/hope/shop-api.env | grep -E '^(WECHAT_|WECHAT_PAY_|SHARE_LINK_BASE)' || echo "OK: no platform env"

# 4) 重启并自检
sudo systemctl restart shop-api
sudo systemctl is-active shop-api
curl -fsS http://127.0.0.1:8080/healthz
curl -fsS --resolve test3.aition.xin:443:127.0.0.1 https://test3.aition.xin/healthz
sudo journalctl -u shop-api -n 40 --no-pager
```

若重启失败：查看 `journalctl -u shop-api -n 100 --no-pager` 与 `/var/log/hope/shop-api.err.log`。常见原因：9 项并未全部入库（回退：把备份的 env 恢复并重启，或先补后台保存），或 `CONFIG_ENCRYPTION_KEY` 与库内密文不匹配（`PLATFORM_SECRET_DECRYPT_FAILED`，检查是否误换了 env 密钥/恢复了错误备份）。不要用删库解决。

### 步骤 6：最终状态核对

```bash
# 1) 后台平台参数应全部 source=db（浏览器/API 查看，脚本不代替）
#    系统设置→平台参数→自检：9 项 db，13 项无 fail，3 项 unverified

# 2) env 中无平台参数（只输出变量名，不输出值）
awk -F= '/^[A-Z]/{print $1}' /etc/hope/shop-api.env | grep -E '^(WECHAT_|WECHAT_PAY_|SHARE_LINK_BASE)' || echo "OK: no platform env"

# 3) 密钥/环境文件权限
sudo stat -c '%a %U:%G %n' /etc/hope /etc/hope/shop-api.env /etc/hope/migrate.env
# 期望：700 root:root /etc/hope；600 root:root 两个 env 文件

# 4) 数据库平台字段计数（只返回数量，不含密文）
sudo runuser -u postgres -- psql -d hope_test3 -tAc \
  "SELECT count(DISTINCT field) FROM platform_config WHERE field IN ('wechat_app_id','wechat_app_secret','wechat_pay_mch_id','wechat_pay_mch_serial_no','wechat_pay_private_key','wechat_pay_api_v3_key','wechat_pay_platform_public_key','wechat_pay_notify_url','share_link_base');"
# 期望：9
```

---

## 4. 真实联通验证（引导收尾后做，未通过不要接真实流量）

以下均为**服务器上**执行；不要打印密钥/明文。

1. **网关头部覆盖**：公网/本机带伪造头触发审计（用独立测试账号错误登录，避免锁定超管），查最新 `operation_log.ip` 应等于真实客户端出口 IP，而非伪造的 `203.0.113.9`：
   ```bash
   curl -s -X POST 'https://test3.aition.xin/admin/auth/login' \
     -H 'Content-Type: application/json' \
     -H 'X-Forwarded-For: 203.0.113.9' -H 'X-Real-IP: 203.0.113.10' \
     -d '{"phone":"<测试账号手机号>","password":"<错误密码>"}' >/dev/null
   sudo runuser -u postgres -- psql -d hope_test3 -tAc \
     "SELECT ip, request_id, action FROM operation_log ORDER BY id DESC LIMIT 3;"
   ```
   同时确认 `https://test3.aition.xin/internal/marketing/quote` 返回 404（Caddy 已拒绝）；安全组/`ss -ltnp` 无公网 8080。
2. **OSS 直传与读取**：后台上传 JPG/PNG/WebP（≤5MB）→ 入库成功 → `asset.url`/头像 URL 以预期 `OSS_PUBLIC_BASE_URL` 开头且浏览器可打开；若是私有桶 + CDN，直连 OSS 应 403、CDN 200；CORS 预检只允许 `https://test3.aition.xin`。不通过时先核对 §3 方案 A/B 与 Bucket CORS。
3. **微信登录/手机号**：真机 + 真实 AppID/Secret，`wx.login` + 手机号授权成功，后台脱敏/按权限查看正常，日志无明文手机号/Secret。需要小程序合法域名：request `https://test3.aition.xin`，uploadFile `https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`。
4. **支付预支付/回调/退款**：用小额真实交易或批准范围验证预支付参数、回调验签/解密/金额校验、重复回调幂等（订单/库存/营销/佣金不重复）、取消订单异常退款、后台退款与冲正；`WECHAT_PAY_NOTIFY_URL` 必须是上面的 HTTPS 回调地址且公网可达。平台自检 `unverified` 三项不能替代本项。
5. **Redis 连通与降级**：正常时缓存命中（本项目独立实例 `hope-redis`，`127.0.0.1:6380`；不要动系统 Redis 6379）；在测试窗口临时 `sudo systemctl stop hope-redis`，核心读取应仍返回 200（降级 DB），随后 `sudo systemctl start hope-redis` 恢复；不要在生产交易时段测试。
6. **备份**：按 `README.md` §8.2 配置每日 `pg_dump` 并做一次恢复演练后再上线。

---

## 5. 不要做的事

- 不要用 `APP_ENV=development`/mock 适配器在生产“临时启动”填参数；不要用引导占位值接入真实支付。
- 不要把微信 AppSecret、支付私钥、APIv3 密钥、平台证书私钥写入 env/脚本/Git/聊天/工单；它们只通过后台 HTTPS 页面保存到加密库。
- 不要修改或轮换 `PHONE_ENCRYPTION_KEY`/`CONFIG_ENCRYPTION_KEY`（已有密文不会自动重加密；丢失/更换会导致手机号或平台参数不可解、启动失败）。
- 不要把 AccessKey 发到对话；脚本只接受服务器本机交互/环境变量。
- 不要执行迁移 `down`、不要手工 `DROP/TRUNCATE` 业务表；回滚见 `README.md` §9。
- 不要自动把 OSS 桶改公共读/公共读写；桶权限由负责人在阿里云控制台决定并手动设置（脚本不调用 OSS 管理 API）。
