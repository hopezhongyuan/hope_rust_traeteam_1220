# HOPE 商城 test3 一键部署脚本说明

> 目标机：阿里云 ECS `8.152.204.21`（4 核 8G / 3M 起，root 执行）  
> 域名：`test3.aition.xin`（A 记录已指向该 IP）  
> 仓库：`https://github.com/hopezhongyuan/hope_rust_traeteam_1220`（**公开仓库**，HTTPS 直接 clone；仍保留可选 `GITHUB_TOKEN` 分支）  
> 适用：`test3` 试部署；不触碰 `hope_rust_traeteam_1224` / `hope_rust_traeteam_1221`。  
> 安全：脚本不含任何真实密钥/凭据；所有密钥运行时生成或交互输入；**不要把 AccessKey、私钥、密码发到对话/工单**。

文件清单（复制到服务器同一目录即可）：

- `deploy.sh`：幂等一键部署脚本（重复执行不会清库、不会覆盖已有业务数据）
- `README.md`：本说明
- `FIRST_BOOT.md`：首次引导步骤（生产启动必需变量、临时 env 引导、后台填写微信/支付参数后移除）

---

## 1. 前置条件

1. **服务器**：阿里云 ECS，Ubuntu 22.04/24.04 或 Debian 12 推荐（也兼容 RHEL 系 dnf，但需 PG ≥14）；4 核 8G，磁盘根分区建议 ≥20GB 可用；root SSH 可登录。
2. **网络与安全组**：公网入站放行 **80/tcp、443/tcp**（Caddy 自动 HTTPS/ACME 需要）；22/tcp 暂时只放行负责人当前公网 IP；**不要放行 8080、5432、6379、6380**。部署完成后收回 22，见 §8。
3. **域名**：`test3.aition.xin` 的 A 记录指向 `8.152.204.21`；若服务器在中国内地，正式对外/微信合法域名需 ICP 备案。
4. **Caddy**：80/443 已由 Caddy 占用；脚本**保留 Caddy 服务**，不会改为 Nginx。当前 443 TLS 报错常见原因是旧 Caddyfile 冲突、DNS 未生效或 80/443 被安全组/本机防火墙拦截，见 §7。
5. **系统依赖由脚本安装**：PostgreSQL（优先 PG 17，或发行版可用版本，≥14）、Redis、git、build-essential/gcc、pkg-config、libssl-dev、curl、Node.js（≥18，构建 admin-web 用）、Rust（构建后端用）、Caddy（已存在则复用）。4C8G 默认**不创建 swap**；只有显式 `ENABLE_SWAP=1` 才创建 2G swap。
6. **OSS 五项**：Bucket/Endpoint 已预填（见 §3）；AccessKey ID/Secret 需在服务器运行时交互输入或从环境变量读；`OSS_PUBLIC_BASE_URL` 默认按“公共读”直连路径预填，私有桶走 CDN 时需改为 CDN 域名（见 §6）。
7. **已有数据保护**：如数据库已存在且 `/etc/hope/shop-api.env` 丢失，脚本会拒绝自动生成新密钥（避免旧手机号/平台参数密文不可解）；不会 drop/truncate 任何库表。
8. **首次部署前**：确认没有其他服务占用 80/443（除 Caddy）；如现有 Caddyfile 已有 `test3.aition.xin` 站点块，先决定 `KEEP_CADDY=0` 还是手工处理（见 §3）。

---

## 2. 需要提前准备的三样东西

| # | 准备项 | 说明 |
| --- | --- | --- |
| 1 | **GitHub 令牌？** | 仓库公开，**可不填**，脚本直接 HTTPS clone。只有遇到 GitHub 限流、需要访问私有 fork 或自定义仓库时才 `export GITHUB_TOKEN='<token>'`；脚本走 `GIT_ASKPASS`，不把 token 写进 URL/仓库配置/日志。 |
| 2 | **是否已有超级管理员账号？** | 脚本自动检测数据库 `admin_user WHERE is_super=1`：<br>- **已有**：跳过创建，不重置口令；<br>- **没有**（首次全新库）：自动创建一个初始超管（默认测试手机号 `13800000001`，可用 `ADMIN_PHONE` 覆盖；可 `ADMIN_PASSWORD` 提供密码，否则随机生成）。随机口令只写入 `/root/hope-admin-initial.txt`（root 600），**屏幕不打印明文**；首次登录强制改密。 |
| 3 | **是否保留现有 Caddy 站点配置？** | `KEEP_CADDY=1`（默认）：保留现有 `/etc/caddy/Caddyfile` 其他站点，仅追加 `import /etc/caddy/hope-test3.caddy`；若现有 Caddyfile 已含 `test3.aition.xin` 会停止并提示。<br>`KEEP_CADDY=0`：先备份原 Caddyfile，再重写为**仅** `test3.aition.xin` 的配置（适合当前 443 报错来自旧站点/旧配置，且此机只跑本项目）。<br>**重要：若本机 Caddy 同时承载 1224/1221 或其他项目站点，禁止使用 `KEEP_CADDY=0`**，必须用默认 `KEEP_CADDY=1` 并手工合并冲突站点。<br>两种方式都保留 Caddy 程序与 systemd 服务。 |

**另外必须准备（服务器上输入，不发聊天）**：

- `OSS_ACCESS_KEY_ID`、`OSS_ACCESS_KEY_SECRET`：建议用仅授权该 Bucket 的 RAM 用户 AK（不要用主账号 AK）。
- `OSS_ENDPOINT` 默认：`https://oss-cn-beijing.aliyuncs.com`
- `OSS_BUCKET` 默认：`rust-b2c-hope-1227`
- `OSS_PUBLIC_BASE_URL` 默认：`https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`（公共读直连路径；私有桶 + CDN 时改为 CDN 域名，见 §6）
- 可选：`ADMIN_PHONE`、`ADMIN_PASSWORD`（不提供则用默认测试手机号 + 随机口令文件）、`ENABLE_SWAP=1`（默认 0）、`KEEP_CADDY=0`、`GIT_REF=<branch/tag/commit>`（默认 `main`）、`NPM_REGISTRY`、`RUSTUP_DIST_SERVER`/`RUSTUP_INIT_URL`/`NODE_SOURCE_URL`（国内网络慢时）。

---

## 3. 执行命令

把 `deploy.sh`、`README.md`、`FIRST_BOOT.md` 上传到服务器（例如 `/root/deploy-test3/`；可用阿里云控制台 Workbench/文件传输，不要提交到 Git 仓库）：

```bash
cd /root/deploy-test3
chmod +x deploy.sh

# 推荐：直接交互执行（脚本会隐藏输入 OSS AccessKey ID/Secret；Endpoint/Bucket/PublicBase 已预填，回车即可）
sudo bash deploy.sh
```

也可用环境变量非交互执行（**不要把真实值写进脚本/聊天/工单**；在服务器当前 shell 中临时 export）：

```bash
export OSS_ACCESS_KEY_ID='<RAM_USER_AK_ID>'
export OSS_ACCESS_KEY_SECRET='<RAM_USER_AK_SECRET>'
# 下面三项有默认值，需要改时再覆盖：
# export OSS_ENDPOINT='https://oss-cn-beijing.aliyuncs.com'
# export OSS_BUCKET='rust-b2c-hope-1227'
# export OSS_PUBLIC_BASE_URL='https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com'
# 可选：
# export KEEP_CADDY=0
# export ADMIN_PHONE='<11位手机号>'
# export ENABLE_SWAP=1
# export GITHUB_TOKEN='<可选，公开仓库不需要>'
sudo --preserve-env=OSS_ACCESS_KEY_ID,OSS_ACCESS_KEY_SECRET,OSS_ENDPOINT,OSS_BUCKET,OSS_PUBLIC_BASE_URL,KEEP_CADDY,ADMIN_PHONE,ADMIN_PASSWORD,ENABLE_SWAP,GITHUB_TOKEN,GIT_REF,NPM_REGISTRY,RUSTUP_DIST_SERVER,RUSTUP_INIT_URL,RUSTUP_UPDATE_ROOT,NODE_SOURCE_URL,HOPE_REDIS_PORT bash deploy.sh
```

> 注意：使用 `sudo bash deploy.sh` 时，默认 `sudo` 会清空环境变量；要么使用交互输入，要么用 `sudo --preserve-env=...`（如上），或在 `sudo -E` 下执行（确认只保留必要的变量）。  
> 首次全新部署时，脚本自动写“临时平台参数引导 env”，服务可启动；**完成 §5 首次引导并在后台填完微信/支付/分享参数后，重新执行同一条命令**，脚本检测到 9 项均已入库会自动移除引导块并重启。

**执行摘要（成功时打印一次，不显示任何密钥明文）**：访问地址、版本、发布目录、上一版本、数据库、Redis、环境文件路径、OSS Endpoint/Bucket/PublicBase（不显示 AK）、超管状态/口令文件路径、平台引导状态、Caddy 备份路径、各阶段构建耗时、日志路径。初始超管口令文件仅 root 600。

**失败行为**：任何步骤失败立即停止；打印失败阶段/行号/日志路径；构建失败额外打印最后 50 行输出（便于截图）；不会自动删除数据。修复后直接重新执行本脚本。

---

## 4. 脚本做了什么（10 个阶段）

| 阶段 | 内容 | 产物/说明 |
| --- | --- | --- |
| 1 | 系统依赖 | apt/dnf 安装 PostgreSQL（发行版可用版本，≥14）、Redis、git、gcc/make、pkg-config、libssl-dev、curl、openssl；Node.js ≥18（缺失时用 NodeSource/系统模块）；Rust stable（系统级 `/usr/local`）；Caddy（已存在则复用）。**默认不建 swap**。 |
| 2 | Swap（可选） | 仅 `ENABLE_SWAP=1` 且现有 swap <2G 时创建 `/swapfile` 并写 `/etc/fstab`；4C8G 默认跳过。 |
| 3 | 受限部署用户与目录 | 创建系统用户 `hope`（nologin、无 sudo）；`/opt/hope/src`、`/opt/hope/releases`、`/opt/hope/current`、`/etc/hope`（700）、`/var/log/hope`。 |
| 4 | 拉取代码 | 默认公开 HTTPS clone/更新 `hope_rust_traeteam_1220`；有本地改动则停止；`GITHUB_TOKEN` 仅作为可选 askpass；支持 `GIT_REF`。 |
| 5 | `.env` 与密钥 | 生成/复用 4 个密钥（`CONFIG_ENCRYPTION_KEY`、`PHONE_ENCRYPTION_KEY`、`SERVICE_API_TOKEN`、`ANALYTICS_EXPORT_SIGNING_SECRET`，均 64 位 hex）、数据库口令、Redis 本地密码；写 `/etc/hope/shop-api.env`（root 600）与 `/etc/hope/migrate.env`（root 600，仅迁移）；启动本项目**独立 Redis 实例** `hope-redis.service`（127.0.0.1:6380，requirepass，仅缓存、不持久化；**不改系统 Redis / 不与其他项目共用**）；OSS 五项写入 env（不回显 AK）。**已有 DB 但缺 env 时拒绝自动换钥**。 |
| 6 | 数据库账号与库 | `hope_migrator`（DDL）与 `hope_app`（受限 DML）分离；创建库（不存在才建，OWNER=hope_migrator，不覆盖）；收紧 public schema；校验 TCP 密码登录；必要时向 `pg_hba.conf` 顶部追加本项目专用 TCP 规则并备份。 |
| 7 | 迁移 | 先 `cargo build --release --locked --bin migrate`（4 核不限制并行，记录耗时）；若库已存在先 `pg_dump -Fc` 备份到 `/var/backups/hope/`；停旧 `shop-api`；执行仅向前 `migrate`；复核 `_sqlx_migrations` 无失败；执行 GRANT/REVOKE 并校验 `hope_app` 无 DDL、`operation_log` 仅 `SELECT/INSERT`。 |
| 8 | 构建 | `cargo build --release --locked --bin shop-api`（4 核、未加并行限制；耗时日志；失败尾部 50 行）；`npm ci`（package-lock/Node 未变则跳过）+ `npm run build --workspace=admin-web`；构建临时管理员初始化工具（独立目录 `/opt/hope/tools`，不修改仓库）。 |
| 9 | 发布与引导 | 平台参数引导 env 重建/自动移除；无超管时创建初始超管（口令只落 root 600 文件）；安装 `/opt/hope/releases/<run-id>-<sha>` 与 `current` 符号链接、`VERSION`、`SHA256SUMS`、`/etc/systemd/system/shop-api.service`（User=hope，仅监听 127.0.0.1:8080）。保留上一版本。 |
| 10 | Caddy 与自检 | 检查 80/443 仅 Caddy 占用；生成 `/etc/caddy/hope-test3.caddy`（根路径托管 `/opt/hope/current/admin-web`；`/admin/*`、`/api/*`、`/mp/*`、`/healthz` 反代 127.0.0.1:8080；`/internal/*` 直接 404；自动 HTTPS；强制覆盖 `X-Forwarded-For`/`X-Real-IP`）；`caddy validate` 后 reload；重启 `shop-api`；自检本地/HTTPS `/healthz`、首页含 `id="app"`、`/internal/*`=404、`/admin/auth/me`=401、HSTS、HTTP→HTTPS 跳转。 |

**关键路径**：

```text
/opt/hope/src/                        # 代码（部署用户 hope 所有；target/node_modules 已忽略）
/opt/hope/releases/<time>-<sha>/      # 每次发布：shop-api、migrate、admin-web/、VERSION、SHA256SUMS
/opt/hope/current -> releases/...     # systemd 与 Caddy 静态根
/opt/hope/tools/                      # 临时 seed 工具（不修改仓库）
/etc/hope/shop-api.env                # 应用环境文件 root:root 0600
/etc/hope/migrate.env                 # MIGRATION_DATABASE_URL root:root 0600（不放进应用 env）
/etc/hope/backup/                     # env/Caddyfile/pg_hba/引导前 env 备份（root 700）
/etc/hope-redis/redis.conf            # 本项目独立 Redis 配置（127.0.0.1:6380，requirepass，root:redis 0640）
/etc/systemd/system/hope-redis.service# 本项目独立 Redis（User=redis；仅缓存；不改系统 Redis）
/var/lib/hope-redis/                  # 独立 Redis 数据目录（redis:redis 0750）
/var/log/hope/deploy-<run>.log        # 部署日志（root 600）
/var/log/hope/build-<run>.log         # 依赖/构建完整输出（root 600；失败时终端打印最后 50 行）
/var/log/hope/shop-api.log|.err.log   # 应用 stdout/stderr
/var/backups/hope/                    # 迁移前 pg_dump（库已存在时自动生成，root 700）
/etc/systemd/system/shop-api.service
/etc/caddy/Caddyfile + /etc/caddy/hope-test3.caddy
/root/hope-admin-initial.txt          # 仅首次随机超管口令（root 600；改密后删除）
```

**构建性能与日志**：4 核默认并行，脚本**未设置** `CARGO_BUILD_JOBS`/`-j`（还会显式清除该环境变量）；cargo 与 npm 输出完整写入 `build-<run>.log`；终端记录每一步耗时并在最终摘要汇总；任一构建/命令失败时终端打印最后 50 行输出。3M 带宽下首次下载依赖可能较慢，可设置 `NPM_REGISTRY`、`RUSTUP_DIST_SERVER`/`RUSTUP_INIT_URL` 加速后重跑（已下载缓存会复用）。

---

## 5. 首次引导（必读，详细见 `FIRST_BOOT.md`）

1. 首次运行 `deploy.sh`，脚本发现 `platform_config` 为空时，会在 `/etc/hope/shop-api.env` 末尾写入受管引导块（`bootstrap-pending` 占位，非真实参数），否则生产模式启动会因缺 9 项平台参数直接退出。
2. 取初始超管口令（仅当脚本新建了超管）：
   ```bash
   sudo cat /root/hope-admin-initial.txt   # 不要截图/外传
   ```
   浏览器打开 `https://test3.aition.xin/` 登录 → 立即改密 → `sudo shred -u /root/hope-admin-initial.txt`。
3. 如脚本提示 OSS PublicBase 为默认直连路径，按 §6 二选一处理桶权限/CDN；否则图片 403。
4. 后台进入 **系统设置 → 平台参数**：填写小程序（2 项）、微信支付（6 项）、分享（1 项）；支付回调地址填 `https://test3.aition.xin/mp/payments/wechat/notify`；保存并运行自检，确认 9 项 `source=db`（自检有 3 项固定为 unverified，不代表真实联通）。
5. **再执行一次同样的 `deploy.sh` 命令**：脚本检测到数据库 9/9 后会自动删除引导块、重启并自检；摘要中 `平台参数：complete`。也可按 `FIRST_BOOT.md` 手工删除引导块并重启。
6. 只有完成以上步骤并完成真实微信/支付/OSS/Redis 实测后，才可把小程序/支付流量指向本环境。**占位值不能用于真实登录/支付。**

---

## 6. OSS 私有桶的现实问题：二选一（脚本不自动改桶权限）

当前 `dd6e61a` 代码的 OSS 适配只有：
- 后台/小程序用后端签发的 **PostObject 临时表单**直传（上传不经过 ECS）；
- 素材 URL 由 `OSS_PUBLIC_BASE_URL` 静态拼接，**没有签名 GET 接口**。

因此：**私有桶 + 直接把 `OSS_PUBLIC_BASE_URL` 指向私有桶 OSS 域名，浏览器/小程序读取图片会 403**。脚本只写 env、不调用 OSS API、不修改桶 ACL；请负责人二选一：

### 方案 A（试部署默认，最省事）：桶改「公共读」+ OSS 直连域名

适用：`rust-b2c-hope-1227` 仅用于 test3 试部署、素材均为可公开内容。**需负责人在阿里云 OSS 控制台手工操作**：

1. OSS 控制台 → Bucket `rust-b2c-hope-1227` → 权限控制 → 读写权限 → 改为 **公共读**（不要选公共读写）；若开启了“阻止公共访问”，按控制台提示关闭/放行公共读。
2. 建议同时开启 HTTPS 访问（不使用 HTTP 明文素材）；不要开启公共写。
3. 配置 Bucket **CORS**（数据安全 → 跨域设置）：来源 Origin 填 `https://test3.aition.xin`（不要用 `*`）；允许 Methods `POST, GET, HEAD`；允许 Headers `*`（或 `content-type`、`x-oss-*`）；暴露 `ETag`、`x-oss-request-id`；缓存 600s。否则管理后台浏览器直传会失败。
4. 脚本默认 `OSS_PUBLIC_BASE_URL=https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`（与桶公共读直连匹配）；无需改 env。
5. 验证：后台上传一张 JPG/PNG/WebP ≤5MB → 完成入库 → 图片可打开（URL 以该 OSS 域名为前缀）；`curl -I` 返回 200；未完成上传的对象不应含敏感内容。

代价/风险：该 Bucket 内**所有对象**任何拿到 URL 的人可读；脚本不修改权限，如后续要收回公共读，需改回私有并走方案 B 或改代码做签名 URL。

### 方案 B（保持私有）：私有桶 + CDN 回源（手工配置，需要单独域名 + 备案）

适用：必须保持 Bucket 私有；代码不改。**CDN 配置全部手工，脚本不自动执行**：

1. 保持 Bucket `rust-b2c-hope-1227` 为**私有**、阻止公共访问；保留脚本预填的 `OSS_ENDPOINT`/`OSS_BUCKET`。
2. 准备一个用于 CDN 的**单独加速域名**（例如 `cdn-test3.<你的域名>`；中国内地 CDN 需该域名完成 ICP 备案）并配置 HTTPS 证书。
3. 阿里云 CDN/DCDN 控制台：添加加速域名 → 源站类型 OSS Bucket → 选择 `rust-b2c-hope-1227`（后端域名 `rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`）→ 开启 **私有 Bucket 回源**并按提示授权 CDN 服务角色访问 OSS（只授权回源读取，不要把桶改公共读）→ 回源协议选 HTTPS → 配置缓存规则（`/assets/*`、`/user-avatar/*` 缓存 7–30 天，忽略查询串）→ 开启 HTTPS 强制跳转、TLS 1.2+、Range 回源 → 添加 CDN 域名的证书；DNS 将 CDN 域名 CNAME 到 CDN 分配的地址。
4. 设置 `OSS_PUBLIC_BASE_URL` 为 CDN 地址（两种方式任选）：
   ```bash
   export OSS_PUBLIC_BASE_URL='https://cdn-test3.<你的域名>'
   # 以同一 sudo 命令重跑 deploy.sh；或编辑 /etc/hope/shop-api.env 后重跑
   ```
   脚本会把该值写入 `/etc/hope/shop-api.env` 并重启服务；不会修改桶/CDN。
5. Bucket CORS 仍按方案 A 第 3 步配置（浏览器直传走 OSS Bucket 域名）；小程序 `uploadFile` 合法域名填 OSS Bucket 域名，图片下载合法域名填 CDN 域名。
6. 验证：直接访问 `https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com/<object_key>` 应 403；访问 `https://cdn-test3.<你的域名>/<object_key>` 应 200；后台/小程序读写正常。

代价/风险：需要单独 CDN 域名、ICP 备案（内地）、证书与 CDN 流量费用；对象 key 可预测，拿到 CDN URL 即可访问（公开素材可接受）。若要求“每个对象短时签名、未经授权不可读”，当前代码不支持，需另行改造后端（签名 GET + 存储 `object_key` + 客户端刷新），不在本次脚本范围。

> 脚本默认只写方案 A 的 `OSS_PUBLIC_BASE_URL`；**不会自动改桶权限**。选择 B 时务必先设置 `OSS_PUBLIC_BASE_URL` 为 CDN 域名后再上传，否则入库 URL 指向私有 OSS 直链会 403。

---

## 7. 常见失败处理

| 现象/阶段 | 处理 |
| --- | --- |
| 缺少 `OSS_ACCESS_KEY_ID/SECRET` | 脚本在任何改动前停止并提示。重新 `sudo bash deploy.sh` 交互输入（隐藏回显），或 export 后 `sudo --preserve-env=...` 执行；也可手工写入 `/etc/hope/shop-api.env`（root 600）后重跑。**不要把 AK 发到对话/工单。** 脚本报错只报变量名，不打印值。 |
| `git clone/fetch` 失败 | 仓库公开：检查服务器 DNS/出网/代理；确认 `REPO_URL` 是 1220；需要 token 时 `export GITHUB_TOKEN='<token>'` 后重跑（不会写入 URL/日志）。若 `GIT_REF` 填了不存在的分支/标签，改回 `main`。 |
| `apt/dnf` 失败、锁占用 | 等 cloud-init/自动更新结束，或 `systemctl status unattended-upgrades`；看 `BUILD_LOG` 尾部 50 行；网络慢可重试。 |
| Node/Rust 下载失败或很慢 | 3M 带宽首次下载耗时正常；看终端耗时与 `BUILD_LOG`。Rust 可设 `RUSTUP_DIST_SERVER=https://rsproxy.cn RUSTUP_INIT_URL=https://rsproxy.cn/rustup-init.sh`；npm 可设 `NPM_REGISTRY=https://registry.npmmirror.com`；Node 可设 `NODE_SOURCE_URL`。重跑会复用已下载缓存。 |
| 构建失败 | 终端会打印 **最后 50 行**；完整日志在 `/var/log/hope/build-<run>.log`。截图这 50 行 + 终端阶段/行号即可定位。常见为内存/磁盘不足、网络超时、依赖编译错误；4C8G 默认不建 swap，确需可 `ENABLE_SWAP=1`。 |
| `已有数据库 ... 但缺少 /etc/hope/shop-api.env` | **不要重建密钥或删库**。恢复原 `/etc/hope/shop-api.env`（含 `CONFIG_ENCRYPTION_KEY`、`PHONE_ENCRYPTION_KEY`）后重跑；或改用全新 `DB_NAME`。 |
| `已有数据库 ... 的 OWNER 不是 hope_migrator` | 脚本不会改归属/覆盖数据；确认该库是否本项目；如要新装请换 `DB_NAME` 或人工迁移。 |
| 应用账号 TCP 登录失败 | 脚本会自动备份并向 `pg_hba.conf` 顶部追加本项目专用规则（`# HOPE_DEPLOY_TCP_AUTH`）；仍失败看 `BUILD_LOG` 与 `/var/log/postgresql/`；检查 `listen_addresses` 是否包含 `127.0.0.1`。 |
| 独立 Redis（`hope-redis`）未就绪 / 6380 被占 | 脚本使用独立实例 `127.0.0.1:6380`，不修改系统 Redis（6379）。看 `journalctl -u hope-redis -n 80 --no-pager` 与 `/etc/hope-redis/redis.conf`；用 `ss -ltnp` 确认 6380 未被其他进程占用。若 6380 已被占用，可 `export HOPE_REDIS_PORT=6381`（配合 `sudo --preserve-env=...`）或改脚本顶部 `REDIS_PORT` 后重跑（不要影响占用它的服务）。 |
| Caddy 提示 `现有 Caddyfile 已包含 test3.aition.xin 站点块` | 默认 `KEEP_CADDY=1` 不会覆盖：若此机只跑本项目，使用 `sudo --preserve-env=KEEP_CADDY,OSS_ACCESS_KEY_ID,OSS_ACCESS_KEY_SECRET KEEP_CADDY=0 bash deploy.sh`（先备份原 Caddyfile 再重写）；若要保留其他站点，先手工移除冲突站点块后重跑。 |
| `caddy validate` 失败 | 脚本已备份并自动恢复原 Caddyfile；看 `BUILD_LOG` 最后 50 行与 `/etc/caddy/Caddyfile`、`/etc/caddy/hope-test3.caddy`。若原 Caddyfile 本身有问题，用 `KEEP_CADDY=0` 重写为仅本项目站点。 |
| 首页 403/404 但文件存在 | 检查 Caddy 运行用户对 `/opt/hope/current/admin-web` 的读取/穿越权限（`sudo namei -l /opt/hope/current/admin-web/index.html`）、`journalctl -u caddy -n 80 --no-pager`；RHEL 系还需检查 SELinux/AppArmor 是否拦截。 |
| 80/443 被非 Caddy 进程占用 | 脚本打印占用进程并停止；检查 `ss -ltnp`、`systemctl status caddy nginx apache2`；不要强杀未知服务。 |
| 443 TLS/ACME 失败或 `http://` 不跳转 | 检查：① `getent ahostsv4 test3.aition.xin` 是否为 `8.152.204.21`；② 阿里云安全组与系统防火墙放行 80/443；③ 当前 `systemctl cat caddy` 使用的配置路径是否是 `/etc/caddy/Caddyfile`；④ `journalctl -u caddy -n 100 --no-pager`（DNS、ACME 限流、端口被占、旧站点冲突最常见）。修复后重跑脚本。 |
| `shop-api` 启动失败 / `/healthz` 不通 | 看 `journalctl -u shop-api -n 100 --no-pager` 与 `/var/log/hope/shop-api.err.log`（启动配置校验会列出变量名，不打印值）。常见：`.env` 缺项/格式非法、数据库/Redis 口令不一致、首次平台参数引导块丢失。不要手工 `cat .env` 贴到聊天。 |
| `/internal/*` 不是 404 | 检查 `/etc/caddy/Caddyfile` 是否真的 reload；`caddy validate --config /etc/caddy/Caddyfile`；`systemctl reload caddy`；确认没有其他反代覆盖。 |
| 超管登录失败/忘记密码 | 若 `/root/hope-admin-initial.txt` 仍在且未改密，按其初始口令登录；已改密则用受控运维流程重置（不要删库）；已有 super_admin 时脚本不会重置。 |
| 想重置整个测试环境 | **破坏性操作，需负责人明确同意并先备份**：停 `shop-api`；`pg_dump` 备份；再由人工决定是否 drop 数据库/删除 `/opt/hope`。本脚本不会自动执行任何重置/删库。 |

日志定位命令：

```bash
ls -lt /var/log/hope/ | head
sudo tail -n 80 /var/log/hope/deploy-*.log
sudo tail -n 80 /var/log/hope/build-*.log
sudo journalctl -u shop-api -n 80 --no-pager
sudo journalctl -u caddy -n 80 --no-pager
sudo systemctl status shop-api caddy hope-redis postgresql --no-pager
sudo journalctl -u hope-redis -n 80 --no-pager
```

---

## 8. 上线后必须做的收尾

### 8.1 收紧 SSH / 安全组

1. **先确认密钥登录可用**（新开一个 SSH 会话测试，不要关闭当前会话）；编辑 `/etc/ssh/sshd_config` 或 `/etc/ssh/sshd_config.d/99-hope-hardening.conf`：
   ```text
   PermitRootLogin prohibit-password
   PasswordAuthentication no
   KbdInteractiveAuthentication no
   ```
   校验并重载：`sudo sshd -t && sudo systemctl reload sshd`（或 `ssh`，视发行版 unit 名）；确认新会话能登录后再关闭旧会话。更推荐后续改用普通 sudo 用户并设 `PermitRootLogin no`。
2. 阿里云安全组：22/tcp 只保留负责人固定公网 IP/堡垒机（或改用 ECS Workbench/云助手）；**收回对 `0.0.0.0/0` 的 22**；保持 80/443 按需；**确认 8080/5432/6379/6380 没有公网放行**。
3. `/root/hope-admin-initial.txt` 使用后 `sudo shred -u /root/hope-admin-initial.txt`；确认 `.env`/备份目录权限：`/etc/hope` 700、`shop-api.env` 600、`migrate.env` 600、`/root` 700。

### 8.2 备份策略（本机自建 PostgreSQL，无 RDS 自动备份）

脚本只在“已有库 + 重跑迁移前”自动 `pg_dump` 一次；**日常备份需配置 cron/systemd timer**：

```bash
sudo install -d -m 0700 /var/backups/hope
sudo crontab -e
# 每日 03:30 Asia/Shanghai 逻辑备份，保留 14 天（示例；按时区/保留期调整）
30 3 * * * umask 077; runuser -u postgres -- pg_dump -Fc -d hope_test3 > /var/backups/hope/hope_test3-$(date +\%Y\%m\%d).dump && find /var/backups/hope -name 'hope_test3-*.dump' -mtime +14 -delete
```

- 每周至少一次把备份加密后复制到**异机/OSS/离线介质**（本机磁盘损坏会同时失去库和备份）；备份文件权限 root 600/目录 700。
- 每季度至少做一次恢复演练（恢复到临时库/临时实例，核对 `_sqlx_migrations`、订单/库存/佣金/流水与 `operation_log`，记录 RTO/RPO）；恢复命令示例见 §9，**先在临时库验证**。
- `/etc/hope/shop-api.env`（含加密密钥）离线加密备份；丢失 `PHONE_ENCRYPTION_KEY`/`CONFIG_ENCRYPTION_KEY` 将无法解密已有手机号/平台参数。
- OSS 素材：按需开版本控制/生命周期；敏感素材不要放公共读桶。
- 建议开启日志轮转/清理（`/var/log/hope`、`journalctl --vacuum-time=30d`），避免磁盘被日志占满；监控磁盘、内存、`/healthz`、Caddy 证书到期（Caddy 自动续期，但需保证 80/443 可达）。

### 8.3 业务上线前核对

- 按 `FIRST_BOOT.md` 完成超管改密、OSS 权限二选一、平台参数 9 项入库、临时引导 env 移除。
- 真机实测：真实微信登录/手机号、真实支付预支付/回调/退款、OSS 直传与 CORS、Redis 停用降级、伪造 `X-Forwarded-For`/`X-Real-IP` 时 `operation_log.ip` 为真实出口 IP（见 `FIRST_BOOT.md` 验证命令）。
- 小程序：用 `MINIPROGRAM_API_BASE_URL=https://test3.aition.xin npm run build --workspace=miniprogram` 构建，配置微信合法域名（request：`https://test3.aition.xin`；uploadFile：`https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`；downloadFile：CDN 域名如启用）；上传前替换 `project.config.json` 的 `touristappid`。
- 本脚本部署的是 `main` 当前代码（或 `GIT_REF`）；正式上线前仍需质量验收与负责人发布授权。

---

## 9. 回滚步骤

**原则**：不执行数据库迁移 `down`；应用回滚优先切回上一二进制目录；数据库 schema 不兼容或数据异常时用备份恢复（会丢失备份后的写入，需负责人明确批准）。脚本 `current` 切换前保留上一 release；迁移前对已有库自动 `pg_dump` 到 `/var/backups/hope/`（路径见部署摘要）。

### 9.1 停服务与备份库（任何回滚前先做）

```bash
# 1) 停止应用（Caddy 仍占 80/443，会返回 502）
sudo systemctl stop shop-api

# 2) 先备份当前库（即使已损坏也保留现场）
sudo install -d -m 0700 /var/backups/hope
sudo sh -c 'umask 077; runuser -u postgres -- pg_dump -Fc -d hope_test3 > /var/backups/hope/hope_test3-rollback-$(date -u +%Y%m%dT%H%M%SZ).dump'
ls -lh /var/backups/hope/
```

### 9.2 回滚二进制目录（应用层，首选）

```bash
# 查看当前与历史版本
ls -lt /opt/hope/releases/
readlink -f /opt/hope/current
# 部署摘要中“上一版本”路径；若没有记录，从 releases/ 选择上一个正常版本（不要选错日期）
PREV='/opt/hope/releases/<上一版本目录名>'
sudo test -x "$PREV/shop-api" && sudo test -f "$PREV/admin-web/index.html"

# 原子切换 current（Caddy 静态根自动跟随），重启并验证
sudo ln -sfn "$PREV" /opt/hope/current.new
sudo mv -Tf /opt/hope/current.new /opt/hope/current
sudo systemctl restart shop-api
sudo systemctl is-active shop-api
curl -fsS http://127.0.0.1:8080/healthz
curl -fsS --resolve test3.aition.xin:443:127.0.0.1 https://test3.aition.xin/healthz
```

- 若本次迁移对旧二进制不兼容，不能只回滚二进制，需走 §9.3 数据库恢复（先负责人批准）。
- 若回滚后旧二进制不识别新表/列，先不要放业务流量，按 §9.3 恢复迁移前备份。

### 9.3 恢复数据库备份（最后手段，需负责人批准）

```bash
# 假设已确认使用某个 dump（迁移前自动备份 / 手工备份）
DUMP='/var/backups/hope/hope_test3-pre-migrate-<RUN_ID>.dump'
sudo test -f "$DUMP"

# 停应用；终止残留连接；重建空库（会清空当前库，务必确认备份可用且已获批准）
sudo systemctl stop shop-api
sudo runuser -u postgres -- psql -d postgres -v ON_ERROR_STOP=1 -c \
  "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname='hope_test3' AND pid <> pg_backend_pid();"
sudo runuser -u postgres -- dropdb --if-exists hope_test3
sudo runuser -u postgres -- createdb -O hope_migrator -E UTF8 -T template0 hope_test3
sudo runuser -u postgres -- pg_restore -d hope_test3 --clean --if-exists --no-owner --role=hope_migrator "$DUMP"

# 复核对象/权限（脚本的授权 SQL 可重跑；不要跑 migrate down）
sudo -u postgres psql -d hope_test3 -c "SELECT count(*), count(*) FILTER (WHERE NOT success) AS failed FROM _sqlx_migrations;"
# 重新执行 /opt/hope/current/migrate（仅向前）前先确认备份库的迁移版本；若与当前代码不一致，选匹配的 release 二进制启动
sudo systemctl start shop-api
curl -fsS http://127.0.0.1:8080/healthz
```

- 若只是平台参数引导/配置问题，不要 restore 数据库：恢复对应备份的 `/etc/hope/shop-api.env` 或后台重新录入即可。
- 如回滚了 Caddy 配置：从部署摘要的 `Caddyfile 备份` 路径恢复，`caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile && systemctl reload caddy`，再验证 HTTPS。
- 回滚后记录事故时间线、原因、数据对账结果；对账未完成前不要恢复真实交易。

---

## 10. 安全与文件说明

- `deploy.sh` 源码不含任何真实密钥；运行时生成的密钥/口令写入 root 600 文件，终端不打印明文；OSS AccessKey 只从环境变量/隐藏交互读取。
- 脚本只操作：本机系统包/服务、`/opt/hope`、`/etc/hope`、`/etc/hope-redis`、`/etc/caddy`（备份后）、`/etc/systemd/system/shop-api.service`、`/etc/systemd/system/hope-redis.service`、`/var/log/hope`、`/var/backups/hope`、`/var/lib/hope-redis`、`/root/hope-admin-initial.txt`、本机 PostgreSQL 与**新建的独立 Redis 实例**（不改系统 Redis 配置）。**不操作其他 Git 仓库、不访问 OSS 管理 API、不修改桶权限、不采购任何资源。**
- 部署脚本与 README 请保留在服务器 `/root/deploy-test3/` 或仓库外，**不要提交到 `hope_rust_traeteam_1220` 仓库**。
- 当前脚本面向 `test3` 试部署；生产使用前请按负责人/质量要求完成发布审批、真实联调、压测与恢复演练。
