# HOPE 商城阿里云部署方案与资源清单

> 状态：**仅方案 / 只读预检结论，不构成采购、开通、连接或发布授权**。本次未登录阿里云、未调用云 API、未采购任何资源、未部署、未改仓库代码、未执行压测或真实微信/支付/OSS 联调。
>
> 代码基线：`main = dd6e61a`（`dd6e61a1ddbf2b7d19b8881f7e196f1c3bcdbd19`，工作树干净）。
>
> 依据：仓库 `TECH.md` §19/§21/§22、`.env.example`、`.github/workflows/ci.yml`、`migrations/`、`crates/` 实际代码、`e2e/README.md`、`PROJECT.md` §7。`/workspace/preflight/report.md` 与 `checklist.md` 在本环境不存在，已按任务要求改用仓库事实核对。
>
> 安全约定：本文所有 `<...>` 均为占位符，不含任何真实密钥、口令、账号 ID 或域名；文中 `example.com` 均为占位域名。价格均为预算级估算，不是阿里云报价。

---

## 0. 一页摘要

| 项目 | 结论 |
| --- | --- |
| 当前是否可上线 | **否（No-Go）**。方案可照做，但上线前仍有真实微信/支付/OSS/Redis 联调、网关头部覆盖、数据库恢复演练、300/500 并发复测及负责人逐项批准未完成。 |
| 推荐试部署档 | 1 台 ECS 2C4G（Nginx + `shop-api`）、RDS PostgreSQL 2C4G 基础版 50GB、Redis 1GiB 主从、OSS 私有桶 + CDN 回源、Nginx 终止 TLS、SLS 日志；**不启用双实例**。预估 **¥800–1,700/月**。 |
| 推荐初期流量档 | 2 台 ECS 2C4G + CLB/ALB、RDS PostgreSQL 4C8G 高可用 100GB、Redis 2GiB 主从、OSS 私有桶 + CDN、NAT/EIP、SLS、KMS；预估 **¥2,700–5,500/月**。容量目标为峰值 300 并发，**须压测确认**。 |
| 最小可跑 | 1 台 ECS 2C2G/40GB、RDS PostgreSQL 1C2G 基础版 20–40GB、Redis 1GiB 单节点、Nginx/EIP、OSS+CDN 低流量、SLS 0.5–1GB/日；预估 **¥440–1,000/月**。仅适合内部试运行，无高可用承诺。 |
| 网络与安全 | 单 VPC；`shop-api` 仅监听 `127.0.0.1:8080` 且安全组不放行 8080；RDS/Redis 仅私网；公网只开 443（80 仅跳转）；`/internal/*` 在公网 Nginx 直接 404；Nginx 用 `$remote_addr` 强制覆盖 `X-Forwarded-For`/`X-Real-IP`；全站 HTTPS + HSTS。 |
| 数据库与迁移 | 迁移账号 `hope_migrator` 与应用账号 `hope_app` 分离；应用账号无 DDL，`operation_log` 仅 `SELECT/INSERT`；15 个迁移、99 张表；4 个 down 明确不可逆，其余 down 均删表；生产不执行 down，回退靠快照/恢复。 |
| 配置口径纠偏 | `TECH.md` §21.2 的“17 项”是 §22 之前口径（9 项硬必需 + 8 项微信/支付 env）。`dd6e61a` 实际为 **10 项启动硬必需 env + 9 项平台参数（后台填写，库>env；空库空 env 不能启动）**。本文给出可直接照做的“17 项生产环境配置 = 10 硬必需 + `APP_ENV` + 4 个非 mock 适配器 + 2 个连接池参数”，9 项平台参数另表。 |
| 关键部署陷阱 | ① 空库 + 平台参数 env 全空时，生产启动会在连库后校验失败退出，无法先进后台填写；需受控的“首次引导 env → 后台入库 → 删除 env → 重启”。② 迁移不创建管理员账号，需受控超管初始化。③ 当前 OSS 代码无签名 GET，私有桶 + 签名 URL 必须改代码；本次推荐“私有桶 + CDN 回源”。④ 当前 SQLx 未启用 TLS 特性、Redis 客户端仅 `redis://`，DB/Redis 只能走 VPC 私网。 |
| 需负责人先决定 | 单/双实例；OSS 签名 URL 或 CDN 回源；是否上线前做 300/500 压测；历史脏数据是否清理/是否全新库；平台参数首次引导方式；DB/Redis 仅 VPC 明文是否接受。详见 §8.1。 |

**建议下一步**：负责人先就 §8.1 六项作出选择并指定发布/回滚负责人；批准资源与预算后，在隔离环境按 §6 构建、按 §7 实测；全部通过并取得本次明确发布授权后，才可采购/部署/切流量。当前不启动任何云上动作。

---

## 1. 基线与边界

### 1.1 已核对事实（`main = dd6e61a`）

| 事实 | 说明 / 对部署的影响 |
| --- | --- |
| 后端 | Rust Cargo workspace（`crates/api`、`crates/domain`、`crates/infra`），Tokio + Axum + SQLx；二进制 `shop-api`、`migrate`。迁移通过 `sqlx::migrate!` 编译进二进制，发布时两个二进制必须同提交构建。 |
| 数据库 | PostgreSQL；`migrations/` 共 **15 个 up 迁移、99 张表**；CI 与本地验证使用 PostgreSQL 17。 |
| 管理后台 | `admin-web/`（Vue 3 + Vite，固定 1440 PC），构建产物为静态文件，API 使用相对路径 `/admin/...`，路由为 hash 模式；由 Nginx 托管。 |
| 小程序 | `miniprogram/` 原生微信小程序；`MINIPROGRAM_API_BASE_URL` 为生产构建必填，构建脚本会拒绝回环地址、mock 桥与未替换占位符，并自动扫描 `dist/`；`project.config.json` 当前 `appid=touristappid`，上传前须换真实 AppID。 |
| 健康检查 | 仅有 `GET /healthz` 返回 `{"status":"ok"}`，**不检查 DB/Redis/OSS/平台参数**；只能当存活探针，不能当就绪/业务健康检查。 |
| 后台任务 | `shop-api` 进程内启动多个定时任务：30s 排期、1h 草稿清理、6h 流水/统计归档、5min 订单扫描、10s 支付副作用补偿、每日 02:00 佣金结算、02:30 数据分析、500ms 导出 worker。多实例都会各自运行；代码大量使用行锁/幂等键/任务表，但**未做多实例端到端验证**。 |
| 平台参数 | 9 个字段（`miniprogram` 2、`pay` 6、`share` 1）存 `platform_config`，AES-256-GCM 密文，库优先、env 兜底；写仅超管，读需 `platform:read`；保存后只热更新处理该请求的实例，其他实例需 `GET /admin/settings/platform`/自检重载或重启。 |
| 管理员初始化 | 迁移只预置 5 个角色与权限，不创建任何 `admin_user`；后端无超管初始化接口。`e2e/README.md` 明确生产须走受控运维流程初始化。 |
| OSS | 使用 OSS V1 PostObject 直传凭据（`POST` + policy，资产/头像有效期分别 900s/600s；单张 ≤5MB，单批 ≤20，同账号并发 3）；后台校验 HEAD/前缀读取后完成入库；`public_url` 由 `OSS_PUBLIC_BASE_URL` 或 bucket 域名静态拼接，**没有签名 GET 能力**。头像前缀 `user-avatar/`，素材前缀 `assets/`。 |
| Redis | 仅用于 06 装修缓存与 07 分析缓存（`cache_from_env`）；未配置/失败降级直读数据库。客户端每次命令新建 TCP、超时 400ms、仅支持 `redis://`（无 TLS、无连接池）；**当前未实现 Redis 限流**。 |
| 导出 | 07 导出 CSV 当前落数据库 `export_file` 表（`PROJECT.md` O-07-02 已决策暂不接 OSS），本方案不把导出文件纳入 OSS。 |
| 通知与回调 | 微信支付回调路径为 `POST /mp/payments/wechat/notify`；`.env.example` 示例路径 `/mp/payments/wechat/notify` 与之对应，生产需把域名替换为已备案 HTTPS 域名。 |
| 测试基线 | 仓库记录后端 555 项通过、最近合并提交记录全量 e2e 196 项通过；本方案未重跑。单元/e2e 通过不等于真实微信、真实 OSS、真实 Redis、网关头部或生产容量已验收。 |
| 已知历史数据 | `PROJECT.md` §7 记录：历史压测库存在 55 笔已支付未扣减、17 笔无主锁定、81 笔缺营销入账、2 笔历史 pending 退款。负责人此前决定“不删除、不写迁移改写”；**新建生产库不应带入这些数据**。 |
| 真实未验证项 | 真实微信登录/手机号、真实微信支付预支付/回调/退款、真实阿里云 OSS 直传/CORS、真实 Redis 连通与降级、Nginx 强制覆盖转发头、隔离压测机 300/500 复测、生产恢复演练均未完成。 |

### 1.2 本方案明确不做

- 不采购/开通 ECS、RDS、Redis、OSS、CDN、SLB/ALB、SLS、KMS、域名或证书；不连接任何阿里云账号或 API。
- 不修改仓库受版本控制的代码/迁移/文档；只在 `/workspace/hope_rust_traeteam_1220-shw27v50/deployment-plan/` 生成一份未跟踪的交付方案文件。
- 不调用真实微信、支付、OSS、Redis；不执行压测、不执行迁移、不执行恢复演练。
- 不将任何真实密钥、AK/SK、数据库口令、私钥、证书私钥、商户号或个人数据写入本文件或示例。

### 1.3 成本与容量口径

- 费用为 **2026-12 中国内地地域（以华东1/华东2为例）包年包月目录价的预算级估算**，按 30 天/月折算；不含一次性微信认证费、域名年费、超额流量、跨地域流量、优惠券与税费；实际以阿里云费用中心和结算页为准，误差可能 ±30%。
- 并发/日活为规划假设，不是承诺；每秒请求、P95/P99、CDN 流量须以压测与真实流量校准。
- “试部署”定位为内部/验收/极小流量试运行；“可承载初期流量”定位为通过 §7 压测后可接待初期真实流量，未压测前不得引用为容量结论。

---

## 2. 目标架构与资源清单

### 2.1 逻辑架构（推荐）

```text
                        Internet / 微信小程序 / 微信支付回调
                                        │
                         DNS: api.example.com / admin.example.com
                                        │
                    [EIP 直连(试部署)] 或 [CLB/ALB + EIP/NAT(初期)]
                                        │  443 (80 → 301 HTTPS)
                      ┌─────────────────┴─────────────────┐
                      │ ECS: Nginx（TLS 终止、静态后台、头覆盖、/internal 404）│
                      │        └─ proxy_pass 127.0.0.1:8080              │
                      │ ECS: shop-api（仅监听 127.0.0.1:8080）            │
                      └───────┬───────────────────────┬──────────────────┘
                              │ VPC 私网 5432          │ VPC 私网 6379
                        [RDS PostgreSQL]          [Redis/Tair]
                              │
                  [RDS 自动备份 + 日志备份/PITR + 手动快照]

  后台浏览器 ──HTTPS──> admin.example.com（Nginx 静态 admin-web + /admin/ API 反代）
  直接上传 ──HTTPS POST（预签名表单）──> <bucket>.oss-cn-xxx.aliyuncs.com（私有桶，CORS 仅允许后台域名）
  素材读取 ──HTTPS──> cdn.example.com（CDN 私有桶回源）──> OSS 私有桶
  日志：systemd/应用 stdout+stderr、Nginx → Logtail → SLS；RDS 慢日志 → SLS/云监控
```

要点：

- 公网只暴露 Nginx 的 443/80；`shop-api` 永远绑定 `127.0.0.1:8080`，安全组不开放 8080。Nginx 同机反代到回环地址，因此不需要在安全组放行 8080。
- 试部署为单 ECS 单可用区；初期流量为 2 ECS（建议跨可用区）+ RDS 高可用版；若负责人选择单实例，则“初期流量”降为单 ECS 4C8G + RDS 高可用，仍存在应用层单点。
- OSS 私有桶 + CDN 回源是唯一“不改代码即可上线”的方案；私有桶 + 签名 URL 需要后端代码改造（见 §3.6）。

### 2.2 两档资源与预估月费用

单位：人民币/月；每格为“规格；预估月费区间”。`Nginx` 不单独计费（与 ECS 同机）。

| 资源 | 最小可跑（仅内部试运行） | 试部署（推荐） | 可承载初期流量（目标，须压测） | 选择说明 |
| --- | --- | --- | --- | --- |
| ECS（应用 + 后台静态站 + Nginx） | 1×2 vCPU 2 GiB，40GB ESSD，1–3 Mbps；¥150–300 | 1×2 vCPU 4 GiB，60GB ESSD，3 Mbps；¥220–450 | 2×2 vCPU 4 GiB，60GB ESSD，无公网 IP（走 NAT/ALB）；¥500–900 | 构建不在生产 ECS 上做；Ubuntu 22.04 LTS 或与构建机同 glibc 版本；单 ECS 是单点。 |
| RDS PostgreSQL | 1×1 vCPU 2 GiB 基础版，20–40GB；¥180–400 | 1×2 vCPU 4 GiB 基础版/单节点，50GB；¥350–700 | 1×4 vCPU 8 GiB **高可用版**，100GB；¥1,500–2,800 | 优先 PG 17（与 CI 一致）；若地域无 17，选 16 并先在隔离库重跑全部迁移与核心集成测试。基础版无跨 AZ 高可用。 |
| Redis / Tair（Redis 兼容） | 1GiB 单节点；¥80–150 | 1GiB 主从/标准高可用；¥150–300 | 2GiB 主从/高可用；¥300–550 | 仅私网访问、设密码；应用仅支持 `redis://` 非 TLS；版本选 Redis 6/7 兼容即可。 |
| OSS + CDN | 10GB 标准存储 + 少量流量；¥5–30 | 20–50GB 存储 + 20–50GB 流量；¥10–60 | 50–100GB 存储 + 100–300GB CDN 流量；¥80–300 | 存储约 ¥0.12/GB/月；流量按量。采用私有桶 + CDN 回源；详见 §3.6。 |
| 负载均衡（SLB/CLB/ALB） | 0（Nginx 直接 EIP） | 0（Nginx 直接 EIP） | CLB 或 ALB；¥50–200 | 仅双实例时需要；单实例用 Nginx + EIP；选型见 §3.3。 |
| 公网网络（EIP/NAT） | EIP 1–3 Mbps；¥20–70 | EIP 3–5 Mbps；¥40–100 | NAT 网关 + EIP；¥120–250 | 试部署 ECS 直接绑定 EIP；初期建议 2 ECS 无公网 IP，NAT 统一出站、CLB/ALB 入站。 |
| 域名与证书 | 1 个主域名（api/admin/cdn 子域）；¥3–10 | 同左；¥5–15 | 同左（可加监控/分享域名）；¥5–15 | 主域名年费约 ¥30–90；DV 单域名证书可用免费证书或 Let's Encrypt；**不采购通配符也可**。CDN 证书在 CDN 侧单独配置。 |
| 日志服务 SLS | 0.5–1GB/日，30 天；¥5–25 | 1GB/日，30 天；¥15–40 | 3–10GB/日，30–90 天；¥80–300 | 采集应用 stdout/stderr、Nginx、RDS 慢查询；配置错误关键词告警。 |
| KMS/凭据托管 + 备份增量 | 0–20 | 10–40 | 50–150 | 试部署可先用仅 root 可读的环境文件；初期用 KMS 凭据管家 + 手动快照/备份存储。 |
| **合计（估算）** | **约 ¥440–1,000/月** | **约 ¥800–1,700/月** | **约 ¥2,700–5,500/月** | 均为区间估算；未含压测临时机器（约 ¥20–60/天，用完释放）。 |

一次性/临时费用（未计入上表）：

- 域名年费约 ¥30–90/年；ICP 备案本身免费但需时间与主体材料；微信小程序/商户认证费用以微信侧为准。
- 压测用独立 ECS（4C8G 或 8C16G，按量付费）与隔离 RDS/Redis（可复用临时实例，压测后释放）约 ¥20–150/天，取决于规格与时长；**不得在 production 上压测**。
- 若选“初期流量”双实例且不想自建 NAT，可评估 ALB 直接公网入口 + 各 ECS 绑定小带宽 EIP，成本与 NAT 方案接近。

### 2.3 每项最小可跑配置（可直接勾选）

| 资源 | 最小可跑配置 | 必须同时满足 |
| --- | --- | --- |
| ECS | 2 vCPU / 2–4 GiB / 40GB ESSD / Ubuntu 22.04 或同 glibc 发行版 | 安全组只开 22（运维 IP）与 80/443（入口）；`shop-api` 以非 root 用户 systemd 运行；无构建工具链/源码在机器上。 |
| RDS PostgreSQL | 1C2G 基础版 / 20–40GB / PG 16 或 17 | 开自动备份 + 日志备份（PITR）；只开私网；迁移/应用账号分离；`max_connections≥100`。 |
| Redis | 1GiB / 标准或主从 | 私网、密码认证、禁止公网；安全组只允许 ECS；`REDIS_URL` 用 `redis://:<password>@<private-host>:6379/0`。 |
| OSS | 任意最小容量（按量）标准存储 | 私有桶、阻止公共访问、版本控制（可选）、HTTPS、只授权必要 Action；配 CORS 与 CDN 回源。 |
| Nginx | 与 ECS 同机 | 终止 TLS、80→443、强制覆盖转发头、`/internal/` 公网 404、后台静态缓存策略。 |
| 域名与证书 | 1 个主域名 + `api/admin/cdn` 子域 | 内地 ECS/ALB/CDN 需 ICP 备案；证书覆盖所有对外域名；自动续期。 |
| SLS | 1 个 Project/Logstore | 采集应用 stdout+stderr、Nginx access/error；配置告警与保留期；禁止采集请求体/密钥。 |

---

## 3. 网络与安全

### 3.1 VPC / 子网 / 可用区规划

示例网段，部署时替换：

| 对象 | 规划 | 说明 |
| --- | --- | --- |
| Region | 华东1（杭州）或离主要用户更近的内地地域 | 与微信/OSS/CDN 同地域延迟低；ICP 备案需内地节点。 |
| VPC | `10.0.0.0/16`（`hope-prod-vpc`） | 应用、RDS、Redis 同 VPC；不跨 VPC 访问。 |
| 应用交换机 | `10.0.1.0/24`（`app-az-a`） | ECS、Nginx、NAT/ALB 后端；初期可再建 `10.0.3.0/24`（`app-az-b`）跨可用区。 |
| 数据交换机 | `10.0.2.0/24`（`data-az-a`） | RDS、Redis；不分配公网 IP。 |
| 压测环境 | **独立 VPC 或独立子网 + 独立 RDS/Redis** | 不与 production 共用数据库、Redis、OSS 桶；压测结束释放或停止。 |
| 出站 | 试部署：EIP 直接出站；初期：NAT 网关 + EIP | 访问微信 API、微信支付、OSS Endpoint、SLS；固定出口便于排障。 |
| 内网 DNS/安全 | 使用阿里云私网 DNS / RDS 私网域名 | 应用连接 RDS/Redis 用私网域名，不写公网 IP。 |

### 3.2 域名、解析与证书

| 域名（占位） | 解析指向 | 用途 | 暴露面 |
| --- | --- | --- | --- |
| `api.example.com` | EIP（试部署）或 CLB/ALB（初期） | 小程序 API `/mp/*`、店铺 `/api/*`、微信支付回调 `/mp/payments/wechat/notify`、`/healthz` | 公网 443；不提供 `/admin/*`、`/internal/*` |
| `admin.example.com` | 同一入口（Nginx 按 `server_name` 分流） | 管理后台静态站 + `/admin/*` API | 公网 443；建议加办公网/VPN 白名单；不提供 `/mp/*`、`/internal/*`、`/api/*` |
| `cdn.example.com` | CDN CNAME（不是 ECS） | OSS 私有桶回源加速 / 素材读取 | 公网 HTTPS；源站为私有 OSS |
| `shop.example.com`（可选） | 预留/未部署 | `SHARE_LINK_BASE` 分享链接域名 | 当前仓库没有 H5 商城前端；若只复制链接无落地页，需负责人决定域名与后续承接 |

- **ICP 备案**：内地 ECS/ALB/CLB/CDN 对外提供 Web 服务，域名需完成 ICP 备案；微信小程序“服务器域名”也要求已备案 HTTPS 域名。备案主体与域名持有者需负责人提供，SRE 不代持。
- **微信小程序合法域名**：在微信公众平台配置：
  - request 合法域名：`https://api.example.com`
  - uploadFile 合法域名：`https://<bucket>.oss-cn-<region>.aliyuncs.com`（OSS 直传）
  - downloadFile 合法域名：`https://cdn.example.com`（若代码使用 `wx.downloadFile`；素材 `<image>` 仍建议配置）
  - 全部 HTTPS、TLS ≥1.2、无 IP/端口、无 localhost。
- **证书**：申请覆盖 `api.example.com`、`admin.example.com` 的 DV 证书（可用阿里云免费 DV 单域名证书或 Let's Encrypt 自动续期），`cdn.example.com` 证书在 CDN 控制台配置；私钥文件仅 root 可读（`0600`），目录 `0700`；续期后 `nginx -t && systemctl reload nginx`。禁止自签证书上线。
- **TLS/HSTS**：仅 TLS 1.2/1.3；80 一律 301 到 HTTPS；响应头 `Strict-Transport-Security: max-age=31536000; includeSubDomains`（确认 `api/admin/cdn` 全部长期 HTTPS 后再加 `includeSubDomains`；如需 preload 另行评估）。验收：`curl -sI https://api.example.com/healthz` 含 HSTS；`curl -sI http://api.example.com/` 返回 301 到 https。

### 3.3 安全组与端口矩阵

**原则：默认拒绝；只放行必要来源；8080/5432/6379 永不对公网开放。**

| 资源 / 安全组 | 入站规则 | 出站规则 | 备注 |
| --- | --- | --- | --- |
| 入口（CLB/ALB，若启用） | 443/tcp 来自 `0.0.0.0/0`；80/tcp 来自 `0.0.0.0/0`（仅跳转） | 到 ECS 安全组 443（TCP 透传）或 80/8088（七层反代） | 仅初期双实例需要；按监听器最小化。 |
| ECS（`sg-hope-app`） | 443/tcp、80/tcp 来自 **CLB/ALB 后端网段**（当前阿里云常见为 `100.64.0.0/10`，**以控制台实际为准**）；若试部署 EIP 直连则来自 `0.0.0.0/0`；22/tcp 仅来自运维固定 IP/堡垒机 | 5432/tcp 到 RDS 安全组；6379/tcp 到 Redis 安全组；443/tcp 到微信/支付/OSS/SLS 域名（或经 NAT `0.0.0.0/0:443`）；53/123 到阿里云内网 DNS/NTP | **不添加 8080 入站规则**；应用绑定 `127.0.0.1:8080`。22 仅密钥登录、禁用口令/root 直登。 |
| RDS（`sg-hope-db`） | 5432/tcp 仅来自 `sg-hope-app` 与迁移/运维安全组 | 无公网出站 | 不分配公网地址、不加入白名单 `0.0.0.0/0`；迁移只在变更窗口从堡垒机执行。 |
| Redis（`sg-hope-redis`） | 6379/tcp 仅来自 `sg-hope-app` | 无公网出站 | 私网访问 + 强密码 + 禁止公网；应用不支持 TLS，风险见 §8.1。 |
| 压测机（临时） | 仅运维 IP 22；禁止公网业务入站 | 仅到压测环境入口/DB（独立安全组） | 压测结束销毁；不得加入生产 `sg-hope-app`。 |
| 堡垒机/运维机（可选） | 22 仅运维 IP | 到 RDS 5432、ECS 22、云监控 API | 迁移账号只存在于此/部署机，不落到应用 ECS 的 `shop-api` 环境。 |

主机层（ECS 防火墙/安全加固）作为第二道防线：默认拒绝入站，仅允许 22/80/443；禁用密码 SSH、关闭未用端口；系统自动安全更新按变更窗口执行；时区统一日志为 UTC 或统一标注 Asia/Shanghai。

**8080 验证（上线门禁）**：从公网执行 `nc -vz api.example.com 8080` 应超时/拒绝；ECS 上 `ss -lntp | grep 8080` 仅见 `127.0.0.1:8080`；RDS/Redis 公网地址不存在/不可达。

### 3.4 Nginx 配置（试部署单机版，可直接套用）

以下假设证书在 `/etc/hope/tls/`，静态后台发布目录为 `/var/www/hope-admin/current`（指向当前 release 的 `admin-web/` 目录）。替换所有 `example.com` 占位域名。

`/etc/nginx/snippets/hope-security-headers.conf`：

```nginx
add_header Strict-Transport-Security "max-age=31536000; includeSubDomains" always;
add_header X-Content-Type-Options nosniff always;
add_header Referrer-Policy strict-origin-when-cross-origin always;
```

`/etc/nginx/snippets/hope-proxy.conf`（**强制覆盖客户端转发头，禁止用 `$proxy_add_x_forwarded_for`**）：

```nginx
proxy_http_version 1.1;
proxy_set_header Host $host;
proxy_set_header X-Real-IP $remote_addr;
proxy_set_header X-Forwarded-For $remote_addr;
proxy_set_header X-Forwarded-Proto https;
proxy_set_header X-Request-Id $request_id;
proxy_set_header Connection "";
proxy_connect_timeout 5s;
proxy_send_timeout 60s;
proxy_read_timeout 60s;
```

`/etc/nginx/conf.d/hope.conf`：

```nginx
server_tokens off;

# ---------- API 域名：只放行 /mp/、/api/、/healthz ----------
server {
    listen 80;
    listen [::]:80;
    server_name api.example.com;
    return 301 https://$host$request_uri;
}

server {
    listen 443 ssl http2;
    listen [::]:443 ssl http2;
    server_name api.example.com;

    ssl_certificate     /etc/hope/tls/api.example.com.fullchain.pem;
    ssl_certificate_key /etc/hope/tls/api.example.com.key;
    ssl_protocols TLSv1.2 TLSv1.3;
    ssl_prefer_server_ciphers off;
    ssl_session_cache shared:SSL:10m;
    ssl_session_timeout 1d;

    include /etc/nginx/snippets/hope-security-headers.conf;

    client_max_body_size 2m;
    access_log /var/log/nginx/hope-api.access.log;
    error_log  /var/log/nginx/hope-api.error.log warn;

    location = /healthz {
        proxy_pass http://127.0.0.1:8080;
        include /etc/nginx/snippets/hope-proxy.conf;
    }
    location ^~ /mp/ {
        proxy_pass http://127.0.0.1:8080;
        include /etc/nginx/snippets/hope-proxy.conf;
    }
    location ^~ /api/ {
        proxy_pass http://127.0.0.1:8080;
        include /etc/nginx/snippets/hope-proxy.conf;
    }
    location ^~ /internal/ { return 404; }
    location ^~ /admin/    { return 404; }
    location /             { return 404; }
}

# ---------- 管理后台域名：静态站 + /admin/ API ----------
server {
    listen 80;
    listen [::]:80;
    server_name admin.example.com;
    return 301 https://$host$request_uri;
}

server {
    listen 443 ssl http2;
    listen [::]:443 ssl http2;
    server_name admin.example.com;

    ssl_certificate     /etc/hope/tls/admin.example.com.fullchain.pem;
    ssl_certificate_key /etc/hope/tls/admin.example.com.key;
    ssl_protocols TLSv1.2 TLSv1.3;
    ssl_prefer_server_ciphers off;

    include /etc/nginx/snippets/hope-security-headers.conf;

    # 可选：限制后台来源（推荐在能固定办公/VPN 出口时启用）
    # allow <OFFICE_OR_VPN_CIDR>;
    # deny all;

    root /var/www/hope-admin/current;
    index index.html;
    client_max_body_size 2m;
    access_log /var/log/nginx/hope-admin.access.log;
    error_log  /var/log/nginx/hope-admin.error.log warn;

    location = /healthz {
        proxy_pass http://127.0.0.1:8080;
        include /etc/nginx/snippets/hope-proxy.conf;
    }
    location = /index.html {
        include /etc/nginx/snippets/hope-security-headers.conf;
        add_header Cache-Control "no-store" always;
        try_files /index.html =404;
    }
    location ^~ /assets/ {
        include /etc/nginx/snippets/hope-security-headers.conf;
        add_header Cache-Control "public, max-age=2592000, immutable" always;
        try_files $uri =404;
    }
    location ^~ /admin/ {
        proxy_pass http://127.0.0.1:8080;
        include /etc/nginx/snippets/hope-proxy.conf;
    }
    location ^~ /internal/ { return 404; }
    location ^~ /mp/      { return 404; }
    location ^~ /api/     { return 404; }
    location / {
        try_files $uri $uri/ /index.html;
        include /etc/nginx/snippets/hope-security-headers.conf;
        add_header Cache-Control "no-store" always;
    }
}
```

注意：Nginx 的 `add_header` 在 location 中声明后**不会继承** server 级 `add_header`，因此上面对设置了 `Cache-Control` 的 location 重新 `include` 安全头；改配置时不要删掉。若使用 ALB 七层健康检查，健康检查的 Host 应设为 `api.example.com`（或对 `/healthz` 配独立默认 server/匹配规则），避免 Host 不匹配导致检查失败；CLB 四层 TCP 健康检查无此问题。

**初期双实例 + CLB/ALB 时的调整（按顺序做）**：

1. 优先方案：**CLB 四层 TCP:443 → ECS Nginx:443**（Nginx 仍终止 TLS、做路径隔离与头覆盖）。安全组仅允许 CLB 后端网段访问 ECS 443。先在隔离环境确认 CLB 四层转发时后端看到的源地址：若 `$remote_addr` 已是真实客户端 IP，上述配置无需改；若显示 CLB 内网地址，**不得直接把客户端 XFF 当真**，需按控制台实际转发行为配置 `set_real_ip_from <CLB后端网段>` 与 `real_ip_header`（并确认 CLB 会清洗/追加），然后用 §7 T-08 伪造头测试验证后再上线。
2. 若用 ALB 七层 HTTPS 终止：ALB 443 → ECS Nginx 内部 HTTP 端口（如 `10.0.1.10:8088`，安全组仅允许 ALB 后端网段）→ `127.0.0.1:8080`；Nginx 需按 ALB 实际下发的客户端真实 IP 头配置 `real_ip`，并继续强制覆盖出站头。此方案多一层头信任，必须实测；不确定时选方案 1。
3. 不论哪种方案，公网 Nginx 的 `/internal/` 永远返回 404；应用的 `x-service-token` 校验只是第二层防护。

**仅内网使用的 `/internal/*`（如未来拆分服务时）**：不要挂在公网 server 上；另建只监听 VPC 私网 IP 的 server（如 `listen 10.0.1.10:8443 ssl;`），`allow 10.0.0.0/16; deny all;`，仅反代 `/internal/`，安全组仅允许调用方安全组；当前单体应用的营销、佣金、库存内部调用为进程内实现，生产无需开放内网 `/internal/*`。

### 3.5 网关头部强制覆盖与验收

- 应用解析顺序：`X-Forwarded-For` 首项（空则忽略）→ `X-Real-IP` → socket 地址；因此只要外部能直达应用或 Nginx 透传客户端头，审计 IP 就可被伪造。
- 本方案的安全边界：`shop-api` 只监听回环；公网只有 Nginx；Nginx 总是用 `$remote_addr` **覆盖** `X-Forwarded-For` 与 `X-Real-IP`。若前端有 CLB/ALB，必须先把 `$remote_addr` 还原为真实客户端 IP（按 §3.4 验证），再覆盖。
- 上线验收（T-08）：从公网带伪造头访问会导致审计落库的接口（如错误登录 `POST /admin/auth/login`），查询最新 `operation_log.ip` 必须等于请求方公网出口 IP，而不是 `203.0.113.9`/`203.0.113.10` 等伪造值；`request_id` 与响应头 `x-request-id` 一致。内网直连/CLB 健康检查 IP 不应出现在正常用户审计中。

### 3.6 OSS：私有桶 + 签名 URL vs 私有桶 + CDN 回源（二选一）

**先给结论**：当前代码下，不改代码的只有 **B：私有桶 + CDN 回源** 与 **C：公共读 + OSS 直连（仅试部署）**；A（私有桶 + 签名 URL）需要改后端和客户端，不建议本次上线前临时改造。**`test3` 试部署默认按 C（公共读）路径**，具体见下方“test3 试部署二选一（2026-12-27 补充）”。

### 3.6.1 test3 试部署二选一（2026-12-27 补充）

已知：Bucket `rust-b2c-hope-1227`，Endpoint `oss-cn-beijing.aliyuncs.com`（代码需 URL，使用 `https://oss-cn-beijing.aliyuncs.com`），当前为**私有桶**；`deploy.sh` 预填 Endpoint/Bucket，AccessKey 只从运行时交互或环境变量读取，不写进脚本/文档/聊天。脚本**不调用 OSS 管理 API、不自动修改桶权限**。

**路径 C（默认，试部署最快）：桶改“公共读” + `OSS_PUBLIC_BASE_URL` 指向 OSS 直连域名**

1. 负责人在阿里云 OSS 控制台手工把 `rust-b2c-hope-1227` 读写权限改为 **公共读**（不是公共读写；如开启“阻止公共访问”需按控制台提示放行公共读）。
2. Bucket CORS 配置：Origin 仅 `https://test3.aition.xin`；Methods `POST/GET/HEAD`；Headers `*` 或 `content-type`、`x-oss-*`；Expose `ETag`、`x-oss-request-id`；Max-Age 600s（后台浏览器直传必须）。
3. `deploy.sh` 默认 `OSS_PUBLIC_BASE_URL=https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`；上传仍走后端签发的 PostObject 临时表单，读取走公共读直连，**无需改代码/无需 CDN**。
4. 代价/风险：Bucket 内所有对象任何拿到 URL 的人可读（仅适合 test3 非敏感测试素材）；无每对象签名；脚本不自动改权限，如要收回公共读，改回私有并切换路径 D（下方）或另立项做签名 GET。

**路径 D（保持私有，手工配置）：私有桶 + CDN 回源**

1. 保持 Bucket 私有、阻止公共访问；不要设置公共读。
2. 手工准备单独的 CDN 加速域名（如 `cdn-test3.<your-domain>`；中国内地 CDN 需该域名 ICP 备案）、HTTPS 证书；在阿里云 CDN/DCDN 添加加速域名，源站选 OSS Bucket `rust-b2c-hope-1227`，开启“私有 Bucket 回源”并授权 CDN 服务角色回源读取；回源协议 HTTPS；给 `/assets/*`、`/user-avatar/*` 配置缓存；配置 CNAME 与强制 HTTPS。
3. 重新部署/重跑脚本时设置 `OSS_PUBLIC_BASE_URL=https://cdn-test3.<your-domain>`（或写入 `/etc/hope/shop-api.env` 后重跑）；脚本只写 env，不配置 CDN、不改桶权限。
4. 验证：直连 `https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com/<key>` 应 403；`https://cdn-test3.<your-domain>/<key>` 应 200；Bucket CORS 仍按路径 C 第 2 步配置（浏览器直传仍走 OSS Bucket 域名）。
5. 代价/风险：需单独域名 + ICP 备案 + 证书 + CDN 流量费；拿到 CDN URL 的人可访问（对象 key 可预测）。若要求严格每对象短时签名，则需走 A（改代码：签名 GET、改存 `object_key`、客户端刷新），不在本次脚本范围。


| 维度 | A. 私有桶 + 签名 URL（预签名 GET） | B. 私有桶 + CDN 回源（推荐） |
| --- | --- | --- |
| 与当前代码兼容 | **不兼容**：`RealOssGateway::public_url` 只做静态拼接，`asset.url`/`user.avatar_url` 落库的是静态 URL；没有签名 GET 接口；需要改后端、数据库语义与前端/小程序 | **兼容**：设置 `OSS_PUBLIC_BASE_URL=https://cdn.example.com` 后，`public_url` 返回 CDN 地址；直传仍走 OSS PostObject |
| 访问控制 | 最强：每个对象按短时签名访问；私有对象不会被未授权枚举（仍需防路径猜测） | 桶保持私有、禁止公共读；CDN 回源用服务授权；任何拿到 CDN URL 的人可访问该素材（商品/店铺素材本就要公开展示；未发布素材 URL 若被猜到可访问） |
| 配置步骤 | 桶私有/阻止公共访问；创建 RAM 用户最小权限；开发并发布签名 GET 接口/批量签名；改为存 `object_key` 或读取时签名；处理 URL 过期、刷新、分享海报/小程序缓存；补充安全与回退测试 | 桶私有/阻止公共访问；开启 CDN“私有 Bucket 回源”授权；绑定 `cdn.example.com` 与 HTTPS 证书；配置源站、缓存、Range；设置 `OSS_PUBLIC_BASE_URL`；配置桶 CORS；端到端验证直连 OSS 403、CDN 200 |
| 代价/费用 | 改代码与回归成本最高；回滚复杂；直接走 OSS 公网流出约 ¥0.50/GB 且无缓存；签名过期需客户端重取 | 配置成本低；CDN 流量约 ¥0.20–0.30/GB，缓存降低 OSS 请求；若后续要求未公开素材也严格防泄露，仍需开发 CDN URL 鉴权/签名（届时等同 A 的改造） |
| 适用 | 含敏感/未发布素材，或合规要求每对象鉴权 | 商品图、装修素材、头像等公开展示内容，本阶段快速合规上线 |

**B 的落地步骤（推荐）**：

1. 创建 Bucket：地域与 ECS 相近（如华东1），名称 `<hope-assets-prod>`（全局唯一），读写权限 **私有**，开启“阻止公共访问”，开启版本控制（保留 30 天历史版本可按成本调整），开启服务端加密（SSE-OSS 或 KMS，按合规要求选择）。
2. 创建 RAM 用户 `<hope-app-oss>`（仅 OpenAPI/编程访问，不登录控制台），授予**仅该 Bucket** 的最小权限策略（资源必须同时含 `assets/*` 与 `user-avatar/*`）：

```json
{
  "Version": "1",
  "Statement": [
    {
      "Effect": "Allow",
      "Action": ["oss:PutObject", "oss:GetObject", "oss:DeleteObject"],
      "Resource": [
        "acs:oss:*:*:<OSS_BUCKET>/assets/*",
        "acs:oss:*:*:<OSS_BUCKET>/user-avatar/*"
      ]
    }
  ]
}
```

> 说明：浏览器/小程序直传使用后端签发的 PostObject 表单（带 AK ID 与短期 policy 签名）；`OSS_ACCESS_KEY_ID/SECRET` 为该 RAM 用户凭证，不是阿里云主账号 AK。`GetObject` 覆盖服务端 `HEAD` 与 Range 前缀读取；`DeleteObject` 仅用于清理软删素材；不授予 `ListObjects`、`PutBucketAcl`、`DeleteBucket` 等。

3. 配置 Bucket CORS（数据安全 → 跨域设置）：
   - 来源 Origin：`https://admin.example.com`（生产只填后台域名，不用 `*`；如另有预览/测试域名，放到测试 Bucket，不与生产混用）。
   - 允许 Methods：`POST`、`GET`、`HEAD`。
   - 允许 Headers：`*`（或至少 `content-type`、`x-oss-*`）；暴露 Headers：`ETag`、`x-oss-request-id`；缓存时间 600s。
   - 直传表单约束：`key` 固定、`Content-Type` 固定、大小 1B–5MB、凭据 900s 过期（代码已实现）；后台域名必须与 CORS Origin 一致，否则浏览器直传失败。
4. 配置 CDN（或 DCDN）：
   - 加速域名 `cdn.example.com`，CNAME 解析到 CDN 分配的域名；源站类型 OSS Bucket，选择该私有 Bucket，开启**私有 Bucket 回源**并按控制台提示授权 CDN 服务角色访问 OSS（不要改为公共读）。
   - 源站协议选 HTTPS（若 Bucket 策略强制 HTTPS，回源也必须 HTTPS）；回源 Host 使用 Bucket 域名；开启 Range 回源（小程序图片/断点）。
   - 缓存规则：`/assets/*` 与 `/user-avatar/*` 缓存 7–30 天；忽略查询串（素材 URL 无签名参数）；开启 HTTPS 强制跳转、TLS 1.2+、HTTP/2；配置 `cdn.example.com` 证书。
   - 由于对象 key 含时间戳且通常不覆盖写，缓存无需频繁刷新；清理素材/替换后按需刷新 CDN URL。注意对象 key 可预测（`assets/YYYY/MM/<毫秒>-<序号>.<ext>`），若未发布素材也属敏感，需负责人选择 A 或后续开发 CDN URL 鉴权。
5. 应用环境：`OSS_ENDPOINT=https://oss-cn-<region>.aliyuncs.com`、`OSS_BUCKET=<bucket>`、`OSS_ACCESS_KEY_ID=<ram-ak-id>`、`OSS_ACCESS_KEY_SECRET=<ram-ak-secret>`、`OSS_PUBLIC_BASE_URL=https://cdn.example.com`。**在上传第一张生产素材前设置好 `OSS_PUBLIC_BASE_URL`**；否则入库的 `asset.url`/头像 URL 会指向私有 OSS 直链（403），后续需数据订正。
6. 验证：后台真实上传一张 ≤5MB JPG/PNG/WebP → 完成入库 → `asset.url`/`user.avatar_url` 以 `https://cdn.example.com/` 开头；`curl -I <cdn-url>` 200 且有缓存命中；`curl -I https://<bucket>.oss-cn-<region>.aliyuncs.com/<object_key>` 应 403；`curl -i -X OPTIONS` 预检返回正确 CORS；小程序真机头像上传成功（`uploadFile` 合法域名含 Bucket 域名）。同时测试 5MB+、伪造 MIME、批量 20+、并发第 4 张（应 429）等边界。

**A 的配置步骤（仅当负责人选择并另立代码改造任务）**：

1. 桶仍按 B 的步骤 1 创建为私有、阻止公共访问、开启版本控制/加密；RAM 用户按 B 的步骤 2 授权（必要时增加签名所需权限，仍不授 List/管理权限）。
2. 后端新增签名 GET 能力（推荐 OSS V4 或 V1 预签名 URL，TTL 10–15 分钟）：明确读取接口（如素材详情/头像/店铺装修读取时批量签名）及鉴权，禁止任意 key 签名；统一封装签名 URL 生成。
3. 数据层改造：`asset.url`、`user.avatar_url`、装修素材 JSON 等改为存 `object_key`（或保留旧字段但读取时重写），避免持久化过期签名 URL；数据库迁移与回滚方案同步评审。
4. 客户端改造：管理后台素材预览/选择器、小程序 `<image>`/分享海报/头像、装修页面全部使用动态签名 URL；处理过期刷新、加载失败重试、缓存策略（签名 URL 不可长期缓存）。
5. 安全与验收：签名 TTL 越权/过期测试、未授权 key 拒绝、越权读取他人头像/未发布素材测试、批量签名限流；重跑 e2e、真机与 §7 T-06。
6. 费用与取舍：无需 CDN 固定配置，直接走 OSS 公网流出约 ¥0.50/GB 且无缓存；若加 CDN 仍需解决 CDN 鉴权/回源签名，复杂度更高。**在代码未改动前，不要把桶改为私有后直接上线**，否则所有素材 403。

### 3.7 其他安全基线

- 阿里云主账号开启 MFA；日常用 RAM 子账号/角色，按最小权限；不使用主账号 AK；RAM 用户 AK 90 天轮换或泄露立即禁用；开启 ActionTrail 操作审计（如账号已有）。
- ECS：仅密钥登录、禁用 root 远程与密码认证；`shop-api` 用独立系统用户 `hope` 运行；systemd 加固（`NoNewPrivileges=true`、`ProtectSystem=strict`、`PrivateTmp=true`、工作目录仅 `/opt/hope` 与必要日志/缓存可写）；不安装编译工具链。
- 后台域名可选 IP 白名单（办公/VPN）；登录已有 5 次失败锁定（业务代码）；可在 Nginx 为 `/admin/auth/login` 增加 `limit_req`（需压测确认不误伤正常登录）。
- 日志禁止打印密钥、Authorization、请求体、完整手机号；应用已做脱敏，Nginx 默认 combined 不记录请求头/body；禁止把 `.env`、PEM、AK 放入镜像、Git、工单或聊天。
- 个人数据：手机号密文/哈希落库、日志脱敏；备份与快照按敏感数据管理；访问审计开启；离职/换人立即轮换密钥与账号。

---

## 4. 数据库、账号与迁移

### 4.1 账号分离与初始化

- `hope_migrator`：数据库/对象所有者，具备 DDL；仅在迁移窗口由堡垒机/部署机使用，不放进 `shop-api` 的 systemd 环境。
- `hope_app`：应用运行账号，仅 DML；无 SUPERUSER/CREATEDB/CREATEROLE/CREATE；不能建表/删表。
- 生产库建议在 RDS 控制台创建，账号口令由 RDS/密码管理器生成并存 KMS；以下 SQL 中尖括号均为占位符。

```sql
-- 以 RDS 高权限账号执行（若 RDS 限制 CREATE ROLE，改用控制台创建账号后再执行授权）
CREATE ROLE hope_migrator LOGIN PASSWORD '<MIGRATION_DB_PASSWORD>';
CREATE ROLE hope_app      LOGIN PASSWORD '<APP_DB_PASSWORD>'
  NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT;

CREATE DATABASE hope_prod WITH OWNER = hope_migrator ENCODING = 'UTF8';
```

连接 `hope_prod`（以高权限/库所有者执行）：

```sql
REVOKE CREATE ON DATABASE hope_prod FROM PUBLIC;
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
-- 确认 hope_migrator 对 public schema 有 CREATE/USAGE（PG15+ public 归 pg_database_owner，库所有者应可用）
```

然后以 `hope_migrator` 连接执行迁移（见 §4.4）；迁移完成后执行 §4.2 授权。

### 4.2 GRANT/REVOKE 清单（每次迁移后重跑）

```sql
-- 以 hope_migrator（对象所有者）连接 hope_prod 执行
REVOKE ALL PRIVILEGES ON ALL TABLES IN SCHEMA public FROM PUBLIC;
REVOKE ALL PRIVILEGES ON ALL SEQUENCES IN SCHEMA public FROM PUBLIC;

GRANT CONNECT ON DATABASE hope_prod TO hope_app;
GRANT USAGE ON SCHEMA public TO hope_app;

-- 业务表 DML（不含 TRUNCATE/REFERENCES/TRIGGER）
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO hope_app;

-- 操作日志只追加：显式收回改删，只保留读与追加
REVOKE ALL PRIVILEGES ON TABLE operation_log FROM hope_app;
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE operation_log FROM hope_app;
GRANT SELECT, INSERT ON TABLE operation_log TO hope_app;

-- 序列
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO hope_app;

-- 可选：让后续 hope_migrator 新建的表/序列自动继承 DML 授权；
-- 但每次迁移仍须复核新表（尤其只追加表）并重跑本脚本的 REVOKE 段。
ALTER DEFAULT PRIVILEGES FOR ROLE hope_migrator IN SCHEMA public
  GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO hope_app;
ALTER DEFAULT PRIVILEGES FOR ROLE hope_migrator IN SCHEMA public
  GRANT USAGE, SELECT ON SEQUENCES TO hope_app;
```

`operation_log` 在数据库层还有 `trg_operation_log_append_only`（`BEFORE UPDATE OR DELETE`）与 `trg_operation_log_no_truncate`（`BEFORE TRUNCATE`）触发器，即使对象所有者误操作也会被拒绝；账号权限与触发器形成双层防护。其他只追加表（积分/余额/库存/佣金/营销流水等）由触发器保护，应用账号仍可能被授予 UPDATE/DELETE，但会被触发器拒绝；禁止因此放开 `operation_log` 权限。

**权限验收 SQL（以 `hope_app` 连接执行）**：

```sql
SELECT current_user;                         -- 应为 hope_app，不是 hope_migrator
CREATE TABLE _should_fail(id int);           -- 预期 permission denied
UPDATE operation_log SET actor_name = 'x' WHERE id = 1; -- 预期 permission denied
DELETE FROM operation_log WHERE id = 1;      -- 预期 permission denied
TRUNCATE operation_log;                      -- 预期 permission denied
INSERT INTO operation_log(actor_name, module, action, result)
VALUES ('perm-test', 'ops', 'perm.test', 0);  -- 预期成功（测试后以 migrator 保留/清理按审计要求）
SELECT count(*) FROM operation_log;          -- 预期成功
```

> 验收后不要在 production 留下无意义测试日志；可在预发/隔离库执行上述探针，并在 production 只做 `SELECT`/事务回滚方式或授权检查（`has_table_privilege`）。

补充校验（不写数据）：

```sql
SELECT has_table_privilege('hope_app', 'operation_log', 'SELECT') AS sel,
       has_table_privilege('hope_app', 'operation_log', 'INSERT') AS ins,
       has_table_privilege('hope_app', 'operation_log', 'UPDATE') AS upd,
       has_table_privilege('hope_app', 'operation_log', 'DELETE') AS del,
       has_table_privilege('hope_app', 'operation_log', 'TRUNCATE') AS trc;
-- 期望：t / t / f / f / f
```

### 4.3 `max_connections` 与连接池联合预算

- SQLx 默认 `DATABASE_MAX_CONNECTIONS=10`，硬上限 64；`DATABASE_ACQUIRE_TIMEOUT_SECS` 默认 3s（上限 30）；`DATABASE_CONNECT_TIMEOUT_SECS` 默认 5s。
- `test_before_acquire(true)` 每次取连接前会测试，增加一次往返；连接预算必须同时覆盖 API、后台定时任务、worker 与滚动发布新增实例。
- 预算公式：`实例峰值数 × 每实例 pool + 迁移 2 + 监控/备份/DBA 3 + superuser_reserved 3 + 安全余量 ≥ 10 ≤ RDS max_connections`。

| 档位 | 实例峰值（含滚动） | 每实例 `DATABASE_MAX_CONNECTIONS` | `DATABASE_ACQUIRE_TIMEOUT_SECS` | 预算明细 | RDS `max_connections` 参数 |
| --- | --- | --- | --- | --- | --- |
| 试部署 | 1 | 20 | 8 | 20 + 迁移 2 + 监控/DBA 3 + 保留 3 + 余量 12 = 40 | 100（有 60 余量） |
| 初期流量 | 3（2 常驻 + 滚动新增 1） | 30 | 10 | 90 + 迁移 2 + 监控/DBA 3 + 保留 3 + 余量 22 = 120 | 200（有 80 余量） |

- 设置方式：RDS 参数组修改 `max_connections`（静态参数通常需重启生效，放在维护窗口）；应用在 systemd 环境设置 `DATABASE_MAX_CONNECTIONS` 与 `DATABASE_ACQUIRE_TIMEOUT_SECS`。
- 禁止把每实例 pool 直接设成 64 了事（2 实例就 128，叠加滚动与备份易冲高 RDS 连接）；若出现 `pool timed out`，先查慢 SQL/锁等待/长事务，再评估调参或加实例。
- 已知边界：`OBS-PERF-08` 记录后台广告配置共享同一素材 + 0.5s 极慢依赖时会出现 `pool timed out`（仅后台配置路径、事务回滚无脏数据）。将获取超时从 3s 提到 8–10s 可缓解排队，但会增加慢请求占用；不得据此认为热路径容量达标，须以 §7 压测为准。
- `DATABASE_URL` 不建议加 `sslmode=require`：当前 `Cargo.toml` 的 SQLx 未启用 TLS 特性，启用后可能直接连接失败；请在隔离环境验证 RDS 未强制 SSL 的连接。详见 §8.1 TLS 决策。

### 4.4 迁移执行流程（变更窗口内）

1. 确认 `MIGRATION_DATABASE_URL` 仅存在堡垒机/部署机 root 可读文件，且 `hope_migrator` 口令正确；确认发布包中 `migrate` 与 `shop-api` 来自同一提交。
2. 公告维护窗口；Nginx 将 API 切维护（或停止入口），等待在途请求结束；记录当前 release/DB 版本。
3. 在 RDS 控制台创建**发布前手动快照**（名称 `pre-<version>-<YYYYMMDD-HHMM>`），确认自动备份与日志备份正常。
4. 以 `hope_migrator` 执行迁移（幂等，sqlx 会记录到 `_sqlx_migrations`）：

```bash
MIGRATION_DATABASE_URL='postgres://hope_migrator:<MIGRATION_DB_PASSWORD>@<RDS_PRIVATE_HOST>:5432/hope_prod' \
  /opt/hope/releases/<version>/migrate
```

5. 检查 `_sqlx_migrations`：15 条基线（加本次新增）全部 `success = t`；检查失败计数为 0；如失败，停止发布、保留现场，不要盲目重试破坏性迁移。
6. 以 `hope_migrator` 重跑 §4.2 GRANT/REVOKE，并核验 `hope_app` 权限（`has_table_privilege`）。
7. 启动新 `shop-api`；完成 §6.5 健康与冒烟后恢复流量。

**生产原则**：迁移前向后再兼容（先加列/表/索引，后切应用，再清理旧结构）；不执行 `down`；破坏性变更（删列/改类型/清数据）单独审批 + 快照 + 回滚方案。

### 4.5 15 个迁移与回滚风险

| # | 迁移 | 内容/影响 | down 回滚结论 |
| --- | --- | --- | --- |
| 1 | `20261224093000_create_product_module` | 01 商品 6 表 | down 删 6 表；生产不可直接执行 |
| 2 | `20261224120000_create_inventory_module` | 08 库存 10 表 | down 删表；生产不可直接执行 |
| 3 | `20261224150000_create_asset_module` | 05 素材 4 表 | down 删表；生产不可直接执行 |
| 4 | `20261224180000_create_settings_module` | 09 设置 6 表 + 角色/权限种子 + `operation_log` 只追加触发器 | down 删表/函数/种子；生产不可直接执行 |
| 5 | `20261225120000_create_user_module` | 02 用户 12 表 + 流水只追加触发器 | down 删表；生产不可直接执行 |
| 6 | `20261225150000_create_order_module` | 03 订单 12 表 + 日志触发器 | down 删表；生产不可直接执行 |
| 7 | `20261225160000_order_doc_no_sequences` | 新增独立发号序列 `order_no_seq` 等 | **不可逆**：down 先同步旧 `order_doc_seq` 再删序列；已消耗未落库序号丢失，重新 up 可能复用单号 |
| 8 | `20261225170000_order_anomaly_cancelled_paid_idem` | 历史重复 `transaction_id` 置空 + 部分唯一索引 | **不可逆**：被置空的原值不保留，down 只删索引 |
| 9 | `20261225180000_create_distribution_module` | 04 分销 11 表 + 触发器/序列 | down 删表/序列；生产不可直接执行 |
| 10 | `20261225190000_create_decoration_module` | 06 装修 8 表 + 触发器 | down 删表；生产不可直接执行 |
| 11 | `20261225200000_create_marketing_module` | 10 营销 18 表 + 触发器/序列 | down 删表；生产不可直接执行 |
| 12 | `20261225210000_relax_coupon_instance_expired_used_check` | 放宽已核销券过期 CHECK，保留使用痕迹 | **不可逆**：down 清理 `expired` 券的 `used_order_no/used_at` 后恢复旧约束，核销痕迹仅剩退款记录 |
| 13 | `20261225220000_create_analytics_module` | 07 分析 10 表 | down 删表；生产不可直接执行 |
| 14 | `20261226230000_order_side_effect_task` | 支付后营销/佣金补偿任务表 | **不可逆**：down 删表，存在 `pending` 任务时丢失待补偿任务 |
| 15 | `20261227200000_create_platform_config_module` | 09 平台参数表 + `platform:read` 权限种子 | down 结构可逆但**删表即丢全部平台参数密文**，生产不可直接执行（需用 `CONFIG_ENCRYPTION_KEY` 重录或从备份恢复） |

结论：**生产回退不执行任何迁移 down**；应用回退优先换旧二进制（仅当本次迁移向后兼容）；涉及上述 4 个不可逆迁移或任何删表/改写数据时，只能恢复发布前快照/PITR（会丢失快照后的写入），且须负责人明确批准。

### 4.6 备份策略与一次恢复演练

**备份策略（建议）**：

| 对象 | 策略 | 保留 | 备注 |
| --- | --- | --- | --- |
| RDS 自动备份 | 每日全量 + 日志备份（PITR） | 试部署 14 天；初期 30 天 | 备份窗口设在 **03:30–04:30 Asia/Shanghai**，避开 02:00 佣金结算、02:30 分析跑批；确认日志备份开启，记录可恢复时间范围。**注意**：若试部署所选基础版规格不支持日志备份/PITR，须改用支持 PITR 的规格，或由负责人书面接受“仅每日快照、RPO≤24h”。 |
| RDS 手动快照 | 每次发布/迁移前，命名 `pre-<version>-<date>` | 至少保留最近 3 次/30 天 | 发布失败返回快照的唯一依据；不依赖自动备份时间点。 |
| OSS | 开启版本控制；历史版本 30 天过期（按成本调整）；禁止公共读；RAM 最小权限 | 30 天历史版本 | 防误删/覆盖；Bucket 策略与 RAM 策略纳入配置备份。 |
| 配置与密钥 | Nginx/systemd/部署脚本入私有运维仓库（无密钥）；密钥在 KMS 凭据管家/密码管理器加密备份 | 长期 | 不要把密钥写进 Git 或普通文本备份。 |
| 监控/告警 | 备份失败、存储超 80%、PITR 异常、连接数超预算 80% 告警 | — | 每周巡检一次备份结果。 |

**恢复演练步骤（上线前必须完成一次并留证）**：

1. 准备：在 RDS 控制台确认自动备份与日志备份开启；记录演练开始时间与目标恢复时间点（例如 10 分钟前）；确认操作人具备 RDS 恢复/RAM 权限。
2. 在 RDS 恢复功能中选择“恢复到新实例”：基于最近备份或时间点，PG 版本一致，放置到隔离 VPC/子网，安全组只放行堡垒机，不绑定公网；命名 `hope-restore-drill-<date>`。**不要覆盖生产实例。**
3. 等待新实例可用，用 `hope_migrator`（或只读账号）连接；会话设为只读（`SET default_transaction_read_only = on;`）以免误写。
4. 校验：
   - `_sqlx_migrations` 条数 = 当前版本迁移总数（基线 15 条 + 本次新增）且全部 `success = t`；业务表数量 = 基线 99 张 + 本次新增（与主库对照，排除系统表）；
   - 关键表行数与生产快照时间点一致（`orders`、`payment`、`inventory_ledger`、`commission_ledger`、`operation_log` 等）；
   - 关键约束/触发器存在：`trg_operation_log_append_only`、`trg_operation_log_no_truncate` 等；
   - 关键一致性 SQL（按实际列名微调）：已支付订单与扣减流水/营销副作用任务无缺口、库存余额非负、账户余额与流水汇总一致、`ref_count` 与引用行数一致；
   - 随机抽取一笔订单/退款/平台参数行，验证数据完整；平台参数行能否解密需用应用做隔离验证（或另行核对密文与 `CONFIG_ENCRYPTION_KEY` 版本）。
5. 记录 RTO（从开始恢复到校验完成）与 RPO（恢复时间点与演练前最新写入的差距）；保存控制台截图/命令输出到运维证据目录，**不写入本文**。
6. 由负责人确认演练通过后释放临时实例（避免持续计费）；如失败，修正备份/权限/流程后重做，未通过不得上线。
7. 频次：上线前 1 次；之后每季度 1 次（或重大 schema 变更后）。

建议目标（需负责人确认）：试部署 RPO ≤ 15 分钟、RTO ≤ 4 小时；初期 RPO ≤ 5–15 分钟、RTO ≤ 2 小时；实际以演练记录为准。

---

## 5. 配置与密钥

### 5.1 17 项生产环境变量清单（与 TECH §21/§22 对账）

**口径纠偏（必须知道）**：

- `TECH.md` §21.2 的“17 项”是 §22 之前的清单：9 项硬必需（`DATABASE_URL`、`PHONE_ENCRYPTION_KEY`、`SERVICE_API_TOKEN`、`ANALYTICS_EXPORT_SIGNING_SECRET`、4 个 OSS 项、`REDIS_URL`）+ 8 项微信/支付 env（`WECHAT_APP_ID`、`WECHAT_APP_SECRET`、`WECHAT_PAY_MCH_ID`、`WECHAT_PAY_MCH_SERIAL_NO`、`WECHAT_PAY_PRIVATE_KEY`、`WECHAT_PAY_API_V3_KEY`、`WECHAT_PAY_PLATFORM_PUBLIC_KEY`、`WECHAT_PAY_NOTIFY_URL`）。`QUALITY.md` 中 `P0 配置收口` 复核的 17 项也是该版本（`648cfd0`）。
- `dd6e61a` 已包含 §22：新增 `CONFIG_ENCRYPTION_KEY`（连库前硬必需），新增 `SHARE_LINK_BASE` 为第 9 个平台字段；9 个平台字段（微信 2 + 支付 6 + 分享 1）不再要求写进 env，改为“env 或数据库任一存在”，且明确库优先。**若把旧 17 项原样当生产 env 清单，会漏 `CONFIG_ENCRYPTION_KEY`，并与“平台参数后台填写”冲突。**
- 为同时满足部署核对与当前代码，本方案给 **17 项生产环境配置** = 10 项启动硬必需 env + `APP_ENV` + 4 个必须非 mock 的适配器 + 2 个连接池参数；另 9 项平台参数单列在 §5.3，由超管在后台填写。17 项中前 10 项、`APP_ENV`、4 适配器由代码强校验或默认值约束；2 个连接池参数有默认值但生产必须按 §4.3 显式设定。
- **旧 17 项逐项去向**：保留在硬必需 env 的 9 项为 `DATABASE_URL`、`PHONE_ENCRYPTION_KEY`、`SERVICE_API_TOKEN`、`ANALYTICS_EXPORT_SIGNING_SECRET`、`OSS_ENDPOINT`、`OSS_BUCKET`、`OSS_ACCESS_KEY_ID`、`OSS_ACCESS_KEY_SECRET`、`REDIS_URL`；新增硬必需 `CONFIG_ENCRYPTION_KEY`（第 10 项）；原 8 项微信/支付 env 全部移到后台 9 项平台参数中，另新增后台字段 `SHARE_LINK_BASE`。因此最终态 env **不含**任何微信/支付/分享参数。

| # | 变量 | 生产要求（代码实际口径） | 建议值/占位符 | 生成/托管 |
| --- | --- | --- | --- | --- |
| 1 | `APP_ENV` | 必须 `production`；拼写错误（如 `prod`）启动即失败；production 禁止 mock 适配器 | `production` | 明文配置，systemd 注入 |
| 2 | `DATABASE_URL` | 硬必需；`postgres://` 或 `postgresql://`，应用账号仅 DML；缺/非法启动失败 | `postgres://hope_app:<APP_DB_PASSWORD>@<RDS_PRIVATE_HOST>:5432/hope_prod` | 口令在 KMS；不在 Git |
| 3 | `DATABASE_MAX_CONNECTIONS` | 有默认 10、硬上限 64；超限 clamp 并 warn；**生产必须按预算显式设置** | 试部署 `20`；初期每实例 `30` | 配置项，非密钥 |
| 4 | `DATABASE_ACQUIRE_TIMEOUT_SECS` | 有默认 3、上限 30；**生产必须与 pool 联合设置** | 试部署 `8`；初期 `10` | 配置项 |
| 5 | `CONFIG_ENCRYPTION_KEY` | 硬必需；64 位 hex 或 base64 编码的 32 字节；缺/非法/占位符启动失败；AES-256-GCM 加密平台参数 | `<openssl rand -hex 32>`（独立生成） | KMS 凭据管家；禁止轮换已有密文 |
| 6 | `PHONE_ENCRYPTION_KEY` | 硬必需；64 位 hex 或 base64 的 32 字节；缺/非法启动失败；加密手机号/超管手机号 | `<openssl rand -hex 32>`（与 #5 不同） | KMS；禁止在已有密文上直接换钥 |
| 7 | `SERVICE_API_TOKEN` | 硬必需；≥8 位、无空白/控制字符/占位符；`x-service-token` 静态凭证 | `<openssl rand -hex 32>` | KMS；仅内部使用 |
| 8 | `ANALYTICS_EXPORT_SIGNING_SECRET` | 硬必需；≥8 位、无空白/占位符；不回退 `SERVICE_API_TOKEN` 或 dev 常量 | `<openssl rand -hex 32>` | KMS；轮换仅使未过期导出链接失效 |
| 9 | `OSS_ENDPOINT` | 硬必需；合法 http/https URL | `https://oss-cn-<region>.aliyuncs.com` | 配置项 |
| 10 | `OSS_BUCKET` | 硬必需；3–63 位字母数字/`-`/`_`/`.` | `<hope-assets-prod>` | 配置项 |
| 11 | `OSS_ACCESS_KEY_ID` | 硬必需；≥8 位、无空白/占位符 | `<RAM_USER_AK_ID>` | 专用 RAM 用户 AK；KMS；90 天轮换 |
| 12 | `OSS_ACCESS_KEY_SECRET` | 硬必需；≥8 位、无空白/占位符 | `<RAM_USER_AK_SECRET>` | KMS；禁止主账号 AK |
| 13 | `REDIS_URL` | 硬必需；`redis://[user:password@]host[:port][/db]`；缺失/非法启动失败；不支持 `rediss://` | `redis://:<REDIS_PASSWORD>@<TAIR_PRIVATE_HOST>:6379/0` | 密码 KMS；VPC 私网 |
| 14 | `WECHAT_ADAPTER` | production 不得为 `mock`；建议显式 `real` | `real` | 配置项 |
| 15 | `WECHAT_PAY_ADAPTER` | production 不得为 `mock`；建议显式 `real`；默认 `real` | `real` | 配置项 |
| 16 | `MARKETING_ADAPTER` | production 不得为 `mock`；默认/建议 `internal`（进程内真实 10 营销）；`http` 仅用于独立 10 服务兼容 | `internal` | 配置项 |
| 17 | `DISTRIBUTION_WECHAT_ADAPTER` | production 不得为 `mock`；默认/建议 `real` | `real` | 配置项 |

**补充环境变量（不计入 17 项，但部署时按需配置）**：

| 变量 | 用途 | 建议 |
| --- | --- | --- |
| `APP_BIND_ADDR` | 监听地址；默认已是 `127.0.0.1:8080` | 显式写 `127.0.0.1:8080`，防止误改 `0.0.0.0` |
| `OSS_PUBLIC_BASE_URL` | 素材/头像对外 URL 前缀；选 CDN 回源时必设 | `https://cdn.example.com`；**首张上传前设置** |
| `OSS_REQUEST_TIMEOUT_SECS` | OSS HEAD/GET/DELETE 超时 | `10`（默认 10） |
| `DATABASE_CONNECT_TIMEOUT_SECS` | 建连超时 | `5`（默认 5，上限 30） |
| `RUST_LOG` | 日志级别；非 .env.example 但 tracing 读取 | `info`（生产禁止长期 `debug`） |
| `MIGRATION_DATABASE_URL` | 仅 `migrate` 二进制读取的 DDL 账号连接串 | 只放堡垒机/部署机独立 root 文件；**不进 `shop-api` env** |
| `COMMISSION_ADAPTER` | `.env.example` 旧项；当前主装配使用进程内佣金网关，生产不设或不要设 mock | 留空/不依赖；生产即使设 `mock` 也会回落非 mock，但不应依赖该行为 |

其余可选默认值（`PASSWORD_HASH_MEMORY_KIB=19456`、`PASSWORD_HASH_ITERATIONS=2`、`PASSWORD_HASH_PARALLELISM=1`、`ANALYTICS_CAL_VERSION=v1`、`ANALYTICS_QUERY_TIMEOUT_MS=8000`、`WECHAT_API_BASE`、`WECHAT_PAY_API_BASE`、`*_REQUEST_TIMEOUT_SECS`）不写进 env 即用默认；如要调整须先测试性能/兼容性，不要照搬开发值随意修改。

### 5.2 9 项平台参数（部署后在后台页面填写，不写生产 env）

入口：管理后台 `系统设置 → 平台参数`（路由 `/admin/settings/platform`，需 `platform:read` 读取；写/删仅 `is_super=1` 超管）。所有字段 AES-256-GCM 加密落库；保存强校验 + 自动本地自检（13 项 + 3 项 unverified）；保存后立即热生效，但**仅当前处理请求的实例**（双实例见 §8.2）。

| 分组 | 后台字段（规范 key） | 对应 env 名（仅首次引导/兜底用） | 生产填写值/规则 |
| --- | --- | --- | --- |
| 小程序 | `wechat_app_id` | `WECHAT_APP_ID` | 真实小程序 AppID；`wx` 开头、≥8 位字母数字 |
| 小程序 | `wechat_app_secret` | `WECHAT_APP_SECRET` | 真实 AppSecret；8–128 位可打印 ASCII，无空白/占位符 |
| 支付 | `wechat_pay_mch_id` | `WECHAT_PAY_MCH_ID` | 微信支付商户号；恰好 10 位数字 |
| 支付 | `wechat_pay_mch_serial_no` | `WECHAT_PAY_MCH_SERIAL_NO` | 商户 API 证书序列号；8–64 位十六进制 |
| 支付 | `wechat_pay_private_key` | `WECHAT_PAY_PRIVATE_KEY` | 商户 API 私钥 PEM（RSA ≥2048，≤8KB，禁止下载）；保存/传输仅在后台 HTTPS 页面，不复制到聊天/工单 |
| 支付 | `wechat_pay_api_v3_key` | `WECHAT_PAY_API_V3_KEY` | APIv3 密钥；恰好 32 字节 ASCII，无空白 |
| 支付 | `wechat_pay_platform_public_key` | `WECHAT_PAY_PLATFORM_PUBLIC_KEY` | 微信支付平台证书或公钥 PEM（RSA ≥2048，≤16KB，不得过期；30/7 天预警） |
| 支付 | `wechat_pay_notify_url` | `WECHAT_PAY_NOTIFY_URL` | `https://api.example.com/mp/payments/wechat/notify`；必须 HTTPS，路径非 `/`、无 `..`/`//`/空白 |
| 分享 | `share_link_base` | `SHARE_LINK_BASE` | 合法 http/https URL、仅 scheme+host（可 `/`），无 query/fragment/用户信息；当前建议 `https://shop.example.com`，但该域名的 H5 落地页尚未实现，见 §8.1 |

注意：

- 平台参数**不要长期写入生产 env**；env 只保留首次引导用的临时值（见 §5.3），最终状态以数据库 `platform_config` 为唯一来源。
- 后台自检“通过”只代表本地格式/密码学解析通过；`MCH_KEY_MATCH`、`CREDENTIAL_VALIDITY`、`PUBLIC_REACHABILITY` 三项固定为 `unverified`。真实连通性必须按 §7 在微信/支付环境实测，不能把自检当联调通过。
- 保存后若某字段为 `source=env`，说明数据库中该字段未入库，仍依赖 env；上线前逐项确认 `source=db`。

### 5.3 首次启动 / 超管 / 平台参数引导（关键，不能跳过）

**为什么需要引导**：`shop-api` 在 `APP_ENV=production` 启动时，连库后执行 `reload_and_collect_missing` + `validate_post_db_production_fields`；若 `platform_config` 为空且 9 个字段 env 也缺失，进程直接 exit 1，监听端口都不会打开，因此无法登录后台填写。另一方面，迁移不创建任何 `admin_user`。必须按受控流程打破这个“鸡生蛋”：

1. 完成 RDS 建库、15 条迁移、GRANT/REVOKE、快照；准备生产 `PHONE_ENCRYPTION_KEY`、`CONFIG_ENCRYPTION_KEY`（先生成并托管，不可后补随意换）。
2. 在**网络未对公网开放**（安全组仅运维 IP，Nginx 未切公网/未绑定域名）的前提下，给 `shop-api` 临时注入 9 个平台字段的占位 env（非空、非真实值，例如 `bootstrap-pending`；仅用于通过“存在性”检查，绝不可对外服务/不可用于真实支付）。此时 `APP_ENV=production` 可启动，`/healthz` 可用。
3. 用受控脚本/堡垒机以 `hope_migrator` 或受控高权限账号写入一条真实超管 `admin_user`：手机号密文必须用**生产 `PHONE_ENCRYPTION_KEY`** 加密，密码用 Argon2id 哈希（参数与后端一致），使用强随机初始密码并置 `must_change_password=1`（参考 `e2e/README.md` 的算法，但**不要复用示例手机号/示例密码**；脚本与临时口令不写入 Git/工单）。
4. 超管通过仅运维可访问的后台登录，立即修改密码；进入“系统设置 → 平台参数”，依次填写 `miniprogram`、`pay`、`share` 三组真实配置，保存后运行自检并确认 9 个字段 `source=db`。
5. 在 ECS 的 `shop-api` 环境文件中**删除全部 9 个临时平台 env**（仅保留 §5.1 的 17 项及必要补充项），重启 `shop-api`；确认启动成功（此时平台参数从 DB 解密加载），再次核对自检全部 `source=db`。
6. 完成 §7 真实测试后，才配置公网 DNS/开放 443 并把小程序切到生产 API 域名。
7. 备选：若负责人不接受临时 env，可选择“长期把平台参数放 env”（与“后台填写”要求不符，但启动可用），或另立代码任务提供离线加密种子工具/初始化 CLI；不得用 `APP_ENV=development` 或 mock 适配器在生产引导。

**不要做的事**：不要用示例超管密码上线；不要把真实平台私钥写入 env 后忘记删除；不要在占位 env 状态开放公网或接入微信支付；不要在空库时反复用 `production` 启动期望自动放行。

### 5.4 密钥生成、托管与轮换

**生成命令（在可信运维机执行；每个变量独立生成，不复用）**：

```bash
openssl rand -hex 32   # 生成 CONFIG_ENCRYPTION_KEY（64 位十六进制 = 32 字节）
openssl rand -hex 32   # 单独生成 PHONE_ENCRYPTION_KEY
openssl rand -hex 32   # 单独生成 SERVICE_API_TOKEN
openssl rand -hex 32   # 单独生成 ANALYTICS_EXPORT_SIGNING_SECRET
```

- 均满足代码格式校验（64 位 hex 或 base64 编码的 32 字节；`SERVICE_API_TOKEN`/`ANALYTICS_EXPORT_SIGNING_SECRET` ≥8 位且无空白/占位符）。
- 不同环境（试部署/压测/生产）使用不同密钥；压测与生产绝不共用；生成后不要通过聊天/邮件/工单传递。

| 密钥/凭据 | 保护的数据 | 托管建议 | 丢失/轮换后果 | 轮换规则 |
| --- | --- | --- | --- | --- |
| `CONFIG_ENCRYPTION_KEY` | 平台参数密文（含微信支付私钥、APIv3 密钥等） | KMS 凭据管家；ECS 环境文件仅 root 0600；离线加密备份 | 丢失/错误：启动报 `平台参数加载失败` exit 1，或运行期 503 `PLATFORM_SECRET_DECRYPT_FAILED`；密文无法解密 | **禁止直接换钥**；如需轮换必须先用旧钥全量解密、新钥重加密并演练回退（当前无现成工具） |
| `PHONE_ENCRYPTION_KEY` | 用户/管理员手机号密文 | 同上 | 丢失/错误：手机号解密/展示失败；换钥后旧密文不可解 | 禁止在已有密文上直接换钥；新库首启前生成并固定；轮换需离线重加密方案 |
| `SERVICE_API_TOKEN` | `/internal/*` 的 `x-service-token` | KMS；仅应用 env（及受控调用方） | 泄露可调用内部接口（仍受私网/Nginx 阻断）；轮换需协调重启 | 疑似泄露立即轮换 + 重启；不复用于其他系统 |
| `ANALYTICS_EXPORT_SIGNING_SECRET` | 分析导出签名 URL | KMS | 轮换使既有未过期导出链接（10 分钟）立即失效，重新生成即可 | 可定期轮换（例如 90 天），影响低 |
| `OSS_ACCESS_KEY_ID/SECRET` | OSS 桶读写 | 专用 RAM 用户 AK，KMS | 泄露可能被写/删桶内对象；旧 AK 可立即禁用 | 90 天轮换或泄露即停用；禁止主账号 AK |
| RDS 口令 | 迁移/应用账号 | RDS + KMS | 应用无法连接/数据风险 | 应用账号口令按周期轮换并滚动重启；迁移账号仅在变更窗口启用/轮换 |
| 平台私钥/证书/APIv3 | 微信支付 | 仅后台加密入库，不写 env/文件 | 泄露导致资金风险；平台证书过期导致支付失败 | 按微信要求轮换；Save 时强校验；关注 30/7 天证书预警 |

**ECS 注入方式**：

- 环境文件建议 `/etc/hope/shop-api.env`，`chown root:root`、`chmod 0600`；systemd 单元 `EnvironmentFile=/etc/hope/shop-api.env`，进程以 `hope` 用户运行，不把密钥放命令行参数/镜像/CI 变量日志。
- 初期档：KMS 凭据管家作为唯一真源；部署脚本由堡垒机/受信执行环境用 RAM 角色读取后写入 root-only 环境文件（当前应用无 KMS SDK，需人工/脚本注入，不宣称自动轮换）。试部署至少做到环境文件 0600 + 密码管理器加密备份。
- 备份环境文件时先加密（KMS/age/GPG），与数据库备份分开权限；任何密钥泄露按安全事件处理：禁用/轮换、排查日志、通知负责人。

参考 systemd 单元（`/etc/systemd/system/shop-api.service`；目录 `install -d -o hope -g hope -m 0750 /var/log/hope`；`/opt/hope/current` 为 release 符号链接）：

```ini
[Unit]
Description=HOPE mall API (shop-api)
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=hope
Group=hope
WorkingDirectory=/opt/hope/current
EnvironmentFile=/etc/hope/shop-api.env
ExecStart=/opt/hope/current/shop-api
Restart=on-failure
RestartSec=3
TimeoutStopSec=30
KillSignal=SIGTERM
NoNewPrivileges=true
PrivateTmp=true
ProtectHome=true
ProtectSystem=strict
ReadWritePaths=/var/log/hope

# 应用日志输出到 stdout/stderr；由 journald 或下列落盘文件供 Logtail 采集（二选一，避免重复）
# StandardOutput=append:/var/log/hope/shop-api.log
# StandardError=append:/var/log/hope/shop-api.err.log

[Install]
WantedBy=multi-user.target
```

- 若采用 `append:` 落盘：配置 logrotate（daily、rotate 14、compress、copytruncate 或经评审的 reopen 方案），Logtail 采集 `/var/log/hope/*.log` 与 `/var/log/nginx/hope-*.log`；若采用 journald，则用日志采集器读取 journald。两种方式都必须覆盖 stdout 与 stderr（启动校验错误走 stderr，普通 tracing 日志走 stdout）。
- 工作目录中不要放 `.env`（`dotenvy` 会尝试读取 cwd 下 `.env`）；所有生产变量只来自 root-only 的 `EnvironmentFile`。

---

## 6. 发布流程

### 6.1 发布前门禁（全部满足才可进入发布）

- [ ] 负责人已就 §8.1 做出书面选择（至少单/双实例、OSS 方案、压测、引导方式、脏数据/新库、TLS 接受度）。
- [ ] 质量/研发确认发布候选提交、测试报告与已知缺陷清单；本次发布**只读方案**未替代质量验收。
- [ ] 隔离环境完成 §7 真实集成测试、网关头部测试、权限测试、备份恢复演练与 300/500 压测，结果达到负责人接受标准。
- [ ] `APP_ENV=production` 启动校验、超管初始化、平台参数入库与“删除引导 env 后重启”验证通过。
- [ ] 发布前 RDS 快照完成；回滚版本二进制/静态包已齐备；回滚负责人和决策人已指定。
- [ ] 负责人给出**本次**明确发布授权（含范围、窗口、资源）；本方案文件本身不构成授权。
- [ ] 若涉及新地域、备案、新域名、微信/支付资质变更，已另行确认。

### 6.2 构建产物（在可信构建机/CI，不在生产 ECS 编译）

基线：`<RELEASE_SHA>`（当前 `dd6e61a`，实际发布候选由负责人批准）；构建环境应与目标 ECS 的发行版/glibc 兼容（推荐 Ubuntu 22.04 或与 ECS 同版本；Rust stable，Node 22）。

1. **后端二进制**：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --locked --bin shop-api --bin migrate
```

  产物：`target/release/shop-api`、`target/release/migrate`；两者来自同一 SHA；`strip` 可选；记录 `sha256sum`。迁移 SQL 已编译进 `migrate`（运行时无需 `migrations/` 目录），因此**严禁混用不同版本的 `migrate` 与 `shop-api`**。

2. **管理后台静态包**：

```bash
npm ci
npm run typecheck
npm run build --workspace=admin-web
# 产物：admin-web/dist/（index.html + assets/...）
```

  检查 `dist/index.html` 引用 `/assets/...`、无本地 `API_PROXY_TARGET`/开发域名；打包为 `admin-web-<version>.tar.gz` 并记录校验和。

3. **小程序生产包**：

```bash
MINIPROGRAM_API_BASE_URL='https://api.example.com' npm run build --workspace=miniprogram
node miniprogram/scripts/scan-dist.mjs
# 产物：miniprogram/dist/；构建脚本自身也会扫描并拒绝回环/mock 标识
```

  上传前确认 `project.config.json` 的 AppID 为真实小程序 AppID（当前仓库是 `touristappid`，需在微信开发者工具/上传流程替换，或经批准后修改配置）；用微信开发者工具上传为体验版/候选版本，提交审核，利用微信“分阶段发布”逐步放量。保留上一线上版本以便回退。

4. **发布包结构**：

```text
/opt/hope/releases/<version>/
  shop-api
  migrate
  admin-web/          # 静态文件
  VERSION             # <RELEASE_SHA> + 构建时间 + 校验和
  SHA256SUMS
/opt/hope/current -> /opt/hope/releases/<version>
/var/www/hope-admin/current -> /opt/hope/releases/<version>/admin-web
```

  保留最近 3 个 release 用于回滚；文件属主 root、二进制 `0755`、配置/环境文件 `0600`。

### 6.3 发布单模板（发布前必须填全）

| 字段 | 本次要求/建议 | 当前状态 |
| --- | --- | --- |
| 发布版本 | `<RELEASE_VERSION>` / `<RELEASE_SHA>` / 后端 + admin-web + 小程序版本 | 待填；当前基线 `dd6e61a` |
| 数据库迁移 | 本次包含迁移版本、是否含 4 个不可逆之一、是否向后兼容 | 基线 15 条；新增待填 |
| 发布窗口 | 建议 Asia/Shanghai 工作日 **04:00–05:00**（避开 02:00/02:30 定时任务）；试部署停机 30–60 分钟，初期滚动发布 | 待负责人确认 |
| 灰度/停机 | 试部署：维护窗口全停；初期：ALB/CLB 10%→50%→100% 或逐台滚动（每台 15 分钟观察）；小程序：微信分阶段发布 | 待确认 |
| 停止线 | 见 §6.6；任一触发即停止放量/回滚 | 已列，需确认 |
| 回滚负责人 | 决策：负责人/CTO（或其授权发布负责人）；执行：SRE；数据恢复批准：负责人；研发/QA 值班 | **待负责人指定，未指定不得发布** |
| 发布授权 | 负责人本次明确批准的范围/时间/资源 | **未提供（当前仅方案）** |
| 应急联系 | 发布负责人、SRE、后端、QA、微信支付/账号管理员 | 待填 |

### 6.4 发布步骤（试部署：维护窗口）

1. **T-0 准备**：确认发布包校验和、上一 release 可用、备份环境文件、发布单填全；公告维护窗口。
2. **切维护**：Nginx 对 `api.example.com` 返回维护响应（或停止放量）；等待在途请求完成；记录监控基线。
3. **停应用**：`systemctl stop shop-api`（等待优雅退出，systemd `TimeoutStopSec=30`）；确认无监听 8080。
4. **数据库**：创建 RDS 手动快照；执行 `migrate`（如本次有迁移）；重跑 GRANT/REVOKE；核对 `_sqlx_migrations`。
5. **部署文件**：上传并解包到新 release；校验 `SHA256SUMS`；切换 `/opt/hope/current` 与 `/var/www/hope-admin/current` 符号链接；若 systemd/Nginx 配置有变更，先 `nginx -t`、`systemd-analyze verify`；证书续期不在此步骤临时做。
6. **启动**：`systemctl daemon-reload && systemctl start shop-api`；查看 `journalctl -u shop-api` / 日志，确认无生产配置校验失败、平台参数加载失败、panic；`ss -lntp` 确认仅 `127.0.0.1:8080`。
7. **机器冒烟**：`curl -fsS http://127.0.0.1:8080/healthz`；`curl -fsS https://api.example.com/healthz`；`curl -fsS https://admin.example.com/` 返回 HTML；公网 `curl -s -o /dev/null -w '%{http_code}' https://api.example.com/internal/marketing/quote` 应为 404；检查 HSTS/跳转。
8. **业务冒烟**：后台登录（只读页面）、`/admin/settings/platform` 自检全 `db`、商品/装修读取、购买链路只读/小额验证（按发布批准范围）；不做破坏性操作。
9. **恢复流量**：移除维护页；观察 15–30 分钟：5xx、P95、RDS 连接/CPU、错误日志、支付回调可达性。
10. **记录**：发布版本、时间、执行人、验证结果、回滚点，归档到运维记录（含截图/日志摘要，不含密钥）。

**初期双实例滚动发布**：先发布 1 台，健康通过后加入负载；再发布另 1 台；期间新旧二进制必须兼容同一 DB schema（先迁移后发布）；每次切换后观察 15 分钟；若平台参数有改动，保存后对每台实例执行一次 `GET /admin/settings/platform`（直连各实例内网 Nginx 或逐台重启）确保缓存同步；无法保证时逐台重启。

### 6.5 健康检查层级

| 层级 | 方法 | 判据 | 局限 |
| --- | --- | --- | --- |
| 存活/负载均衡 | `GET /healthz`（ALB/CLB 健康检查；Nginx/本地 curl） | 200 `{"status":"ok"}` | **不查 DB/Redis/OSS/平台参数**；依赖故障时仍可能返回 200 |
| 进程/端口 | `systemctl is-active shop-api`；`ss -lntp`；`journalctl` | active；监听 127.0.0.1:8080；无 panic/校验失败/`pool timed out` | 需日志告警 |
| 深度业务探针 | 外部拨测：后台首页 200；`GET /api/theme` 或 `/mp/products` 200；支付回调路由可达性；SLS 错误日志变化 | 2xx 且关键接口延迟正常；无 ERROR 激增 | 不代替真实交易；建议后续开发 `/readyz`（本任务不改代码） |
| 依赖告警 | 云监控：RDS 连接数/CPU/慢查询/存储、Redis 内存/连接、ECS CPU/内存/磁盘、证书到期、SLS 错误关键词 | 阈值告警 | 见 §5 预算与 §4.6 备份 |

告警至少覆盖：`panic`、`pool timed out`、`PLATFORM_SECRET_DECRYPT_FAILED`、`生产环境启动配置校验失败`、5xx 激增、RDS 连接 > 80% 预算、RDS CPU > 80% 持续 10 分钟、磁盘 > 80%、CLB/ALB 不健康后端 > 0、证书剩余 < 14 天、备份失败、OSS 4xx/5xx 激增。通知到值班渠道并留痕。

### 6.6 回滚步骤与判定条件

**回滚判定（任一满足即停止放量并评估回滚；默认先止损再定位）**：

- 启动失败/重启循环 > 2 次，或 `/healthz` 连续不可用 > 1 分钟；
- 5xx 比例 > 1% 持续 5 分钟，或核心接口 P95 > 2s 持续 5 分钟、`pool timed out` 持续出现；
- 支付预支付/回调/退款失败、金额/幂等异常、订单-库存-营销/佣金任一对账不一致；
- `/internal/*` 公网可达、8080 公网可达、伪造 X-Forwarded-For 被采信、密钥泄露等安全事件；
- RDS 连接逼近预算/CPU > 85% 持续 10 分钟/磁盘 > 80%；不可控错误日志激增。

**回滚步骤**：

1. 回滚决策人下达回滚；SRE 切维护/摘除新实例；保留日志、现场与数据库快照信息。
2. **无 schema 变更或迁移向后兼容**：`systemctl stop shop-api` → 切回上一 release 符号链接（及 admin-web 静态目录）→ 启动 → 验证 `VERSION`/校验和、`/healthz`、后台与核心只读接口 → 恢复流量 → 持续观察。数据库保持现状（本次迁移保留，不跑 down）。
3. **迁移不向后兼容或已确认数据损坏**：停止写入；由负责人批准后，使用发布前手动快照恢复到新实例，再按负责人决策切换连接（会丢失快照后的交易数据）；或由研发提供前滚修复；禁止直接对生产执行 `migrate` 的 down。
4. **管理后台静态回滚**：切回上一 `admin-web` 目录并 reload Nginx；`index.html` 为 no-store，哈希资源不会命中旧缓存；确认页面可加载。
5. **小程序回滚**：在微信公众平台回退/暂停分阶段发布到上一审核版本；服务端 API 保持至少一个版本向后兼容；无法即时回滚客户端时，通过服务端兼容/开关控制（本仓库无 feature flag，需研发预案）。
6. 记录事故时间线、影响范围、恢复时间、根因与改进项；数据对账完成前不得视为恢复结束。

---

## 7. 上线前必须实测清单

> 所有项目在**隔离预发/生产等价环境**执行；除特别注明外不使用生产真实资金。每项保留命令/日志/截图/查库结果，结果写入验收记录（不改冻结文档）。未通过项不得标“已验收”。

### 7.1 清单总表

| ID | 必须实测项 | 通过标准（摘要） | 当前状态 |
| --- | --- | --- | --- |
| T-01 | 生产启动与配置校验 | 缺任一硬必需/适配器 mock/占位符 → exit 1 且列全；合法配置能启动；生成的首个超管可登录并改密 | 未测（真实生产配置） |
| T-02 | 平台参数后台填写与引导 | 按 §5.3 完成“临时 env 引导 → 后台入库 → 删 env → 重启”；9 字段 `source=db`；自检本地 13 项无 fail；删除 env 后重启成功 | 未测（仅代码/测试证据） |
| T-03 | 真实微信登录/手机号 | 真机 `wx.login` + 手机号授权：登录成功、手机号解密一致、新老用户/换绑/取消授权路径正确；无 mock 日志；后台手机号脱敏/授权查看正常 | **未测真实微信** |
| T-04 | 真实微信支付预支付与回调 | 真实商户小额支付：预支付参数有效、`wx.requestPayment` 成功；回调验签/解密/金额校验通过；重复回调幂等（订单/库存/营销/佣金不重复）；已取消订单回调按异常退款处理；回调 URL 公网可达 | **未测真实支付** |
| T-05 | 真实退款 | 后台退款成功、微信受理/结果一致；重复请求幂等；库存/营销/佣金冲正与退款记录一致；pending/失败有对账与重试；对账查询无异常 | **未测真实支付** |
| T-06 | 真实 OSS 直传、CORS、CDN | 后台真实上传 JPG/PNG/WebP ≤5MB 成功入库，URL 为 CDN 且可访问；直连 OSS 私有对象 403；CORS 预检只允许后台 Origin；5MB+/伪 MIME/超并发/超批量被拒；小程序真机头像上传成功 | **未测真实 OSS** |
| T-07 | 真实 Redis 连通与降级 | Redis 正常时能读写缓存键；阻断/停掉 Redis 后核心读取仍 200（降级 DB），延迟与错误可接受；恢复后缓存恢复；确认无 Redis 限流 | **未测真实 Redis** |
| T-08 | 网关头部覆盖、内部隔离、HTTPS/HSTS | 伪造 `X-Forwarded-For`/`X-Real-IP` 不生效，`operation_log.ip` 为真实出口 IP；公网 `/internal/*` 404、8080 不可达；`http` 301 到 `https`，HSTS 存在；TLS 仅 1.2/1.3 | **未测部署网关** |
| T-09 | 数据库账号权限与恢复演练 | `hope_app` 无 DDL/不能改删 `operation_log`（`has_table_privilege` t/t/f/f/f）；`hope_migrator` 迁移成功；按 §4.6 恢复演练成功并记录 RTO/RPO | 未测生产等价 |
| T-10 | 隔离压测 300/500 并发 | 独立压测机 + 独立环境 + release 构建 + Redis；300/500 读与下单-回调写链路达到确认目标；`pool timed out`=0、数据不一致=0；详见 §7.3 | **历史未复测；当前无 k6 脚本入库** |
| T-11 | 小程序/管理后台生产构建与真机 | `MINIPROGRAM_API_BASE_URL` 生产构建 + `scan-dist` 零违规；真机访问生产 API 域名；合法域名配置齐全；后台静态站 HTTPS 可访问、无开发代理 | 未测真实发布 |

### 7.2 关键实测步骤与命令

**T-01/T-02 生产启动与引导**

- 在隔离主机用 `env -i` 仅注入目标 env 启动 `shop-api`，验证缺失 `CONFIG_ENCRYPTION_KEY`、`PHONE_ENCRYPTION_KEY`、`SERVICE_API_TOKEN`、`ANALYTICS_EXPORT_SIGNING_SECRET`、`OSS_*`、`REDIS_URL` 及 `WECHAT_PAY_ADAPTER=mock` 等情况均 exit 1；不得出现真实密钥。
- 完成迁移后首次启动按 §5.3 操作；每步留日志（启动日志、自检 JSON 的字段名/来源，不含密文/明文）；删除引导 env 后重启必须成功。
- 后台以超管登录后立即改密；验证 `must_change_password` 流程、失败锁定、超管唯一性、`platform:write` 不存在（写仅 `is_super`）。

**T-03 真实微信登录/手机号**

- 环境：真实 AppID/AppSecret 已入库，`WECHAT_ADAPTER=real`，`APP_ENV=production`，`api.example.com` 已在微信公众平台合法域名中，使用真机体验版（非预览 mock）。
- 步骤：冷启动进入登录页 → `wx.login` 获取 code → 后端换 openid/session → 授权手机号（`getPhoneNumber` code）→ 后端调用微信 `getuserphonenumber` 并解密/入库；检查 `user_identity`、`user.phone_masked`、`phone_hash`、`phone_cipher`；验证取消授权不占号/不建脏数据；同手机号换绑流程；后台查看手机号（脱敏/有权限查看全量）与审计；检查日志无明文手机号/Secret/access_token。
- 证据：真机录屏/截图、后端日志片段（脱敏）、库内记录核对（用测试手机号）。禁止把真实用户资料写入方案/工单。

**T-04 真实支付预支付与回调**

- 前置：平台参数 `pay` 组 6 个字段均为 DB 且自检无 fail；`WECHAT_PAY_NOTIFY_URL=https://api.example.com/mp/payments/wechat/notify`；商户平台配置与证书有效；公网 HTTPS 可达；回调路由不被 Nginx/鉴权拦截。
- 步骤：真机下单（最小金额商品/测试金额）→ 调用 `/mp/orders/{id}/pay` 获取 JSAPI 参数 → 调起支付并完成 → 在微信支付商户平台确认回调送达；检查 `payment`/`orders`/库存扣减/营销入账/佣金快照/`order_side_effect_task`/`operation_log`；重放同一回调（或商户平台重发）验证幂等返回成功且不重复扣减/入账/计佣；篡改签名/金额验证拒绝且不落账；取消订单后支付回调验证异常退款/幂等；观察回调响应时间与 Nginx 日志。
- 证据：支付/回调日志（脱敏）、订单/支付/库存/佣金对账 SQL 输出、商户平台交易截图（不含敏感凭证）。

**T-05 退款**

- 对已支付订单发起全额/部分退款（按业务支持），验证后台权限、退款单状态、微信退款受理与结果查询/回调、重复提交幂等、库存/营销/佣金冲正、售后单状态与日志；对历史/并发 pending 退款按对账流程核验；检查未知/失败退款不会重复扣减。
- 证据：前后库内记录、微信商户平台退款记录截图、幂等重放结果；受限金额真实交易按负责人批准范围执行。

**T-06 OSS 直传 / CORS / CDN**

- 先用真实 `admin.example.com` 登录，文件上传：分别 JPG/PNG/WebP ≤5MB 成功；5MB+、GIF/伪 MIME、单批 >20、同账号第 4 并发（429）被正确拒绝；完成上传后校验宽高/字节/`asset.url` 为 `https://cdn.example.com/...`。
- CORS 预检（替换 bucket）：
```bash
curl -i -X OPTIONS 'https://<OSS_BUCKET>.oss-cn-<region>.aliyuncs.com/' \
  -H 'Origin: https://admin.example.com' \
  -H 'Access-Control-Request-Method: POST' \
  -H 'Access-Control-Request-Headers: content-type'
# 期望 200/204，Access-Control-Allow-Origin 精确等于后台域名；用非法 Origin 应无 ACAO
```
- 访问控制：`curl -I https://<OSS_BUCKET>.oss-cn-<region>.aliyuncs.com/<object_key>` → 403；`curl -I https://cdn.example.com/<object_key>` → 200，且 `X-Cache` 等头部显示 CDN 命中；`curl -I` 真实图片确认 Content-Type/长度正确；后台删除素材后确认引用/对象清理策略。
- 小程序真机：头像上传（`user-avatar/<user_id>/...`）成功；OSS 域名已加入 uploadFile 合法域名；CDN 域名可加载图片；无 mock/本地桥请求。检查上传凭据不含长期密钥，policy 条件限制 key/type/size/过期。

**T-07 Redis 连通与降级**

- 正常：从 ECS 用 `redis-cli -h <TAIR_PRIVATE_HOST> -p 6379 -a "$REDIS_PASSWORD" --no-auth-warning ping` 返回 PONG；访问 `/api/theme`、`/api/page/<id>` 两次，观察 Redis keyspace 命中与 TTL（键前缀以代码为准，如 `deco:`、分析缓存）；确认 `REDIS_URL` 启动校验通过。
- 降级：临时在安全组阻断 ECS→Redis 6379（或停止测试 Redis，勿动生产）；连续请求首页/装修/分析接口，期望仍返回 200（直读 DB），观察 400ms 超时导致的延迟增加与日志（不应出现 500/panic）；恢复网络，确认缓存重新命中。记录降级期间 P95 与 DB QPS 增量。
- 观察：应用无 Redis 连接池（每命令新建 TCP），确认高频访问下延迟可接受；确认当前没有限流依赖 Redis，不把 Redis 当限流已实现。

**T-08 网关头、内部隔离、HSTS**

```bash
# 1) 伪造转发头（公网发起；使用独立测试账号的错误登录，避免锁定真实超管；不要在生产留测试账号）
curl -s -X POST 'https://admin.example.com/admin/auth/login' \
  -H 'Content-Type: application/json' \
  -H 'X-Forwarded-For: 203.0.113.9' \
  -H 'X-Real-IP: 203.0.113.10' \
  -d '{"phone":"<TEST_PHONE>","password":"<WRONG_PASSWORD>"}'
# 2) 查库最新审计（只在隔离/受控环境查，输出脱敏）
#    期望 ip = 实际公网出口 IP，而不是 203.0.113.9/10；request_id 与响应头一致
# 3) 公网访问内部接口
curl -s -o /dev/null -w '%{http_code}\n' 'https://api.example.com/internal/marketing/quote'   # 期望 404
curl -s -o /dev/null -w '%{http_code}\n' 'https://admin.example.com/internal/inventory/lock' # 期望 404
# 4) 8080 公网直连
nc -vz -w 3 api.example.com 8080   # 期望超时/拒绝
# 5) HTTPS/HSTS
curl -sI 'https://api.example.com/healthz' | grep -i strict-transport-security # 期望 max-age=...
curl -sI 'http://api.example.com/healthz' | head -n 5                          # 期望 301 Location: https://...
```

另测：后台域名非白名单 IP（如启用）返回 403；`api.example.com/admin/...` 返回 404；TLS 扫描/`openssl s_client` 确认仅 TLS1.2/1.3；`x-request-id` 在 Nginx 日志、响应头与 `operation_log.request_id` 一致。

**T-09 数据库权限与恢复演练**：按 §4.2 执行 `has_table_privilege` 与权限测试；按 §4.6 完整做一次恢复到新实例并记录 RTO/RPO。

### 7.3 隔离压测机复测 300/500 并发的执行方法

> 背景：仓库记录的历史压测为 **debug 构建、本地单机 4 vCPU、压测器与支付签名同机、未部署 Redis、连接池 5**，只证明“小连接池不池超时/数据一致”，不是容量达标结论；`PROJECT.md` PERF-01 明确要求后续“隔离压测机并补齐 Redis 后复测”。当前仓库**未包含** `read_test.js` / `write_test.js` / `reconcile.py`（原 06 脚本未入库），需向原压测负责人/QA 取得脚本，或按 `e2e/order03-verify.mjs` 的接口流程重写 k6 脚本。

**环境要求（缺一不可）**：

1. **独立环境**：与 production 隔离的 VPC/子网、独立 RDS（规格与目标初期档一致，如 4C8G 高可用或同规格）、独立 Redis、独立压测库（从 15 条迁移新建，不导入历史脏数据）；不得连接生产 DB/Redis/OSS/微信。
2. **发布构建**：使用 `cargo build --release` 的 `shop-api`（与生产包同编译方式/发行版），不得用 debug；`DATABASE_MAX_CONNECTIONS=30`、`DATABASE_ACQUIRE_TIMEOUT_SECS=10`、连接预算与目标档一致；RDS `max_connections=200`。
3. **压测机独立**：单独 ECS 4C8G 或 8C16G（同地域、靠近被测端），只跑压测器/回调签名，不与 `shop-api`、RDS、Redis 争 CPU；压测机只允许访问压测环境。
4. **适配器与数据**：`APP_ENV=test`（允许测试用 mock 支付适配器；真实生产 `production` 禁止 mock）；`WECHAT_PAY_ADAPTER=mock` 仅用于隔离环境构造支付通知；`MARKETING_ADAPTER=internal`、`WECHAT_ADAPTER=real` 或 mock 不影响压测链路；种子数据包含足够测试用户、地址、SKU 与库存（库存需覆盖整个压测消耗，或使用可重置/补货策略），预置每个 VU 的用户令牌（避免把登录算进写链路）。
5. **Redis 开启**并确认缓存命中；SLS/日志采集开启；监控记录 ECS/RDS/Redis/应用日志与 k6 指标。
6. **压测授权**：仅负责人批准资源与窗口后执行；压测结束释放/停止压测机与临时 DB；不复用压测库作生产库。

**执行步骤**：

1. 部署并初始化压测环境，写入种子数据；确认 `GET /healthz`、`GET /mp/products`、下单→预支付→mock 通知→订单已支付链路单次成功。
2. 安装 k6（压测机），准备两个脚本：
   - `read.js`：主要只读接口（如 `GET /mp/products?page=1&page_size=20`、`GET /api/theme`、`GET /api/nav`），保持 300 / 500 VU。
   - `write.js`：每个 VU 循环执行“登录令牌预置 → `POST /mp/orders` 下单（幂等/唯一 nonce）→ `POST /mp/orders/{id}/pay`（mock 预支付）→ 用 `e2e/mock-wechat-notify.mjs` 同协议在压测机生成签名通知 → `POST /mp/payments/wechat/notify` → 轮询 `GET /mp/orders/{id}` 到终态”，大量 SKU/库存与用户隔离，避免热点争用失真；mock 签名只在压测机，不占 `shop-api` CPU。
3. 执行顺序（每项前 5s 预热，稳态至少 15–30 分钟；先 300 后 500，不通过 300 不进入 500）：

```bash
# 示例：读取 300 VU；脚本内部用 stages 也可
k6 run --vus 300 --duration 30m -e BASE_URL='https://<PERF_API_HOST>' read.js 2>&1 | tee read-300.log
k6 run --vus 500 --duration 30m -e BASE_URL='https://<PERF_API_HOST>' read.js 2>&1 | tee read-500.log
k6 run --vus 300 --duration 30m -e BASE_URL='https://<PERF_API_HOST>' -e RUN_TAG='perf-300' write.js 2>&1 | tee write-300.log
k6 run --vus 500 --duration 30m -e BASE_URL='https://<PERF_API_HOST>' -e RUN_TAG='perf-500' write.js 2>&1 | tee write-500.log
```

   k6 脚本建议阈值（**需在压测前由负责人确认，以下是建议，不是既有承诺**）：

```javascript
export const options = {
  vus: 300,          // 命令行 --vus 300/500 可覆盖；duration 由 --duration 30m 覆盖
  duration: '30m',
  thresholds: {
    http_req_failed:   [{ threshold: 'rate<0.01', abortOnFail: true, delayAbortEval: '1m' }],
    http_req_duration: [{ threshold: 'p(95)<5000', abortOnFail: true, delayAbortEval: '1m' }],
  },
};
```

> 写链路脚本不要直接用 `http_req_failed` 作为唯一业务判据（轮询中的非 2xx/业务 4xx 可能被误计）；应增加自定义 `Rate`/`Counter` 指标（如 `order_chain_success`、`reconcile_bad`、`poll_5xx`），按业务成功率和硬停止线判定。

4. 采集：k6 summary（RPS、迭代数、P95/P99、max、错误率）、各接口分项（下单/预支付/回调/读）、`shop-api` 日志 `pool timed out`/ERROR/WARN、RDS CPU/连接数/慢查询/IOPS、Redis 命中/延迟、ECS CPU/内存/网络。
5. **建议验收目标（待负责人确认）**：

| 并发 | 读 P95 | 写链路 P95 | 错误率 | 硬约束 |
| --- | --- | --- | --- | --- |
| 300 | ≤ 500ms | ≤ 2.5s | ≤ 0.5% | `pool timed out` = 0；支付/库存/营销/佣金对账不一致 = 0；无 ERROR 激增 |
| 500 | ≤ 1s | ≤ 4s | ≤ 1% | 同上；RDS 连接 ≤ 80% 预算、CPU 持续 ≤ 80%、无慢查询风暴 |

   若负责人选择不同 SLA，以书面确认的数值替换本表；**未达目标即视为“不可承载该并发”，不得降格为“通过”**。

6. **硬停止线（任一触发立即停压、保留现场，不继续升档）**：
   - 任一数据不一致（已支付未扣减、无主锁定、已支付缺营销入账/佣金任务、异常单新增、退款/余额/库存对不上）；
   - 错误率 ≥ 5% 或 P95 ≥ 5s 持续 1 分钟（沿用历史 `ABORT=1` 停止口径），或出现连续 5xx/panic/死锁；
   - `pool timed out` > 0、RDS 连接 > 80% 预算、RDS CPU > 90% 持续 2 分钟、磁盘 > 85%、Redis 触发内存上限；
   - 压测机/服务 CPU 互相争用导致结果失真（需先修环境再测）。
7. **对账（压测后必做）**：对压测库执行核对，至少包括：已支付订单缺少库存扣减 = 0、订单锁定/扣减与订单状态一致、已支付订单缺少营销入账/佣金任务 = 0、未关闭异常 = 0、重复扣减/超卖 = 0、退款/冲正一致；可使用原 `reconcile.py`（需先取得并适配当前 15 条迁移）或按相同口径编写只读 SQL 脚本；输出 `passed=true` 与各项计数。压测库对账通过后**仍不得直接作为生产库**。
8. **产出**：压测报告（环境规格、构建版本、参数、脚本版本、各档结果、停止线、对账结果、瓶颈与建议、未通过项），由 QA/负责人复核；结论只覆盖被测规格+版本+数据模型。

---

## 8. 风险与未决项

### 8.1 需负责人先决定（未决定前暂停相关实施）

| # | 决策事项 | 选项与影响 | 建议 | 最迟时间/未决定后果 |
| --- | --- | --- | --- | --- |
| 1 | **单实例还是双实例** | A 单 ECS：成本低、无多实例一致性风险，但应用/ECS 单点，故障需重启/恢复；B 双 ECS + CLB/ALB：应用层高可用、可滚动发布，但需验证平台参数缓存跨实例同步、进程内定时任务/导出 worker 多实例幂等与滚动发布，且月费约增 ¥600–1,200。 | 试部署选 A；在未完成多实例隔离验证前，**不要用 B 承载真实交易**。初期流量可在验证通过后选 B；若无法验证，选单 ECS 4C8G + RDS 高可用，明确接受应用单点。 | 采购前。未决则按最小单实例方案预算，但不得宣称高可用。 |
| 2 | **OSS 私有桶 + 签名 URL（A）还是私有桶 + CDN 回源（B）** | A 访问控制最强，但当前 `public_url` 无签名 GET，必须改后端/DB/客户端并回归，工期与风险最高，OSS 直接流出更贵；B 不改代码，CDN 缓存便宜，但拿到 CDN URL 即可访问（公开素材可接受；未发布素材有被猜测风险）。 | 选 **B**，并在首张上传前设 `OSS_PUBLIC_BASE_URL=https://cdn.example.com`；若未发布素材属敏感，再单独立项开发 CDN 鉴权/签名 URL。 | 创建 Bucket/上传前。未决会阻塞上传验证与上线。 |
| 3 | **是否上线前做隔离压测 300/500** | A 做：需要独立压测机/DB/Redis 与脚本，耗时与少量费用，但能验证容量/连接预算/Redis 降级；B 不做：只能定位“试部署/小流量”，不得宣称可承载初期流量，真实高峰风险自担。 | 若目标是“可承载初期流量”，**必须做**（至少读 300/500 + 写链路 300/500 + 对账）；若只做内部试部署，可延后但须书面接受无容量结论。 | 切真实流量前。未决只能按试部署上线且限流/限量。 |
| 4 | **历史脏数据是否清理 / 是否全新生产库** | A 全新生产库：无 55/17/81/2 历史脏数据，迁移从 15 条干净建立；B 复用旧库/旧备份：需先按对账流程处理历史脏数据并承担审计/退款追溯风险，负责人此前决定“保留不删不改”。 | **选 A：生产使用全新空库，不导入测试/历史压测库数据**；历史库仅作证据保留。若确需迁移历史业务数据，另立对账与清洗方案并逐项审批。 | 建库前。未决会污染新生产对账基线。 |
| 5 | **空库/空平台 env 的首次引导方式** | A 临时引导 env（仅运维网络可达，后台保存 DB 后删除并重启）；B 长期把 9 项平台参数放 env（违背“后台填写”但启动简单，轮换需重启）；C 研发新增离线加密种子工具（改代码/加测试，本次不做）。 | 选 **A**，严格按 §5.3，引导期间不开放公网、不接支付。 | 首次启动前。未决会直接卡在 `validate_post_db_production_fields` exit 1。 |
| 6 | **DB/Redis 传输加密（TLS）是否接受 VPC 明文** | 当前构建 SQLx 未启用 TLS 特性、Redis 客户端仅 `redis://` 且无连接池；选项 A 接受 VPC 私网 + 安全组隔离（当前可立即部署）；B 另立代码任务启用 SQLx TLS、Redis TLS/连接池并重测（更合规，工期增加）。 | 试部署/初期接受 A，但需在安全评审中记录为已知风险；若合规要求传输加密，先做 B 再上线。 | 安全评审/上线前。未决按“仅 VPC 明文”处理但需负责人签字接受。 |

其他需负责人提供（不要求写入方案）：阿里云账号/Region、域名与 ICP 主体、微信小程序/商户号/证书材料（只由授权人录入后台）、发布/回滚负责人姓名与值班联系方式、预算上限。

### 8.2 技术风险登记（除上述决策）

| 风险 | 影响 | 现状/证据 | 缓解 |
| --- | --- | --- | --- |
| 真实微信/支付/OSS/Redis 未联调 | 上线即失败或资金/数据异常 | TECH/QUALITY 多处标注仅 mock/本地替身 | §7 T-03~T-07 全量实测，通过前不切真实流量 |
| 平台参数缓存仅单实例热更新 | 双实例下 A 保存后，B 仍用旧 Secret/旧回调地址，出现登录/支付不一致 | `PlatformConfigProvider` 内存快照，仅保存实例替换；GET/自检才 reload | 双实例前验证；保存后对每台实例 GET 或滚动重启；不改代码则单实例优先 |
| 多实例定时任务/worker | 重复结算、重复导出、重复扫描或锁竞争 | 所有任务随 `shop-api` 启动，无 leader election；部分逻辑有幂等/行锁 | 单实例试部署；双实例前在隔离环境长稳验证；必要时拆 worker（另立任务） |
| `/healthz` 不检查依赖 | LB 仍转发到“活着但连不上 DB/Redis”的实例 | 路由仅返回固定 JSON | 用外部业务拨测 + RDS/Redis/错误日志告警；后续考虑 `/readyz`（本次不改代码） |
| SQLx/Redis 无 TLS | VPC 内明文，合规/内网嗅探风险 | Cargo 特性与 `cache.rs` 实读 | 安全组最小化、VPC 隔离；高风险场景走 §8.1 #6 选项 B |
| Redis 客户端每次新建 TCP、无连接池 | 高并发下连接/延迟开销，400ms 超时可能误判 | `cache.rs` 实现 | 压测验证；监控延迟；后续可改连接池（另立项） |
| OSS 对象 URL 可预测且 CDN 无鉴权 | 未发布素材可能被猜到 URL 访问 | key 为时间戳+序号；CDN 回源方案无签名 | 选 A 或单独未发布桶；监控异常流量；不在外部分享未发布素材 URL |
| OSS V1 签名（HMAC-SHA1） | 旧签名算法；依赖 HTTPS 与 AK 保护 | `oss.rs` | 强制 HTTPS、RAM 最小权限、AK 轮换；后续评估 V4 签名（另立项） |
| 单 ECS 单点/单 AZ | ECS/磁盘/网络故障即停服 | 试部署/预算方案 | 初期双实例 + RDS 高可用；定期快照；明确试部署 SLA |
| 管理后台公网暴露 | 账号撞库/漏洞利用面 | 公网 `admin.example.com` | 强密码 + 登录锁定 + 可选办公 IP 白名单 + HTTPS/HSTS + 最小权限；后续评估 WAF/SSO |
| 07 导出落 DB、`operation_log` 仅增 | 长期数据膨胀，备份/查询变慢 | O-07-02、O-4 记录 | 监控表大小/磁盘；容量规划；超期归档任务待后续实现 |
| 历史压力/测试数据混入生产 | 对账基线错误、误导验收 | 55/17/81/2 历史记录 | 全新生产库；禁止导入测试库；如必须迁移先对账审批 |
| 分享链接无 H5 落地页 | `SHARE_LINK_BASE` 链接可能 404 | 仓库只有 admin-web 与小程序，无 H5 商城 | 负责人确认域名用途；小程序内优先用 path/query；若需 H5 另立项 |
| 成本估算偏差/流量超支 | 预算超支 | CDN/SLS/RDS 规格与流量波动 | 设预算与费用告警；CDN 流量包/防盗链；月度复核；不买不需要的高配 |
| 预检报告缺失 | 可能与内部预检项不完全一致 | `/workspace/preflight` 不存在 | 本文基于仓库当前事实重核；如负责人有原预检报告，发布前做差异比对 |
| 无现成压测脚本/生产等价环境 | 无法直接复现 300/500 | 仓库无 `read_test.js` 等，只有历史文字证据 | 向原负责人/QA 取脚本或按 e2e 重写；独立压测环境按 §7.3 |

### 8.3 当前结论与下一步

- **当前结论**：方案可执行、边界清晰，但生产上线为 **No-Go**；本文件只是部署方案与资源清单，不代替采购审批、发布预检签署、质量验收或上线授权。
- **下一步（按顺序）**：
  1. 负责人就 §8.1 六项决策并指定发布/回滚负责人；
  2. 批准预算与资源后，按 §2/§3 采购并在隔离环境搭建（先试部署档）；
  3. 按 §6.2 构建、§4 建库/迁移/授权、§5.3 完成超管与平台参数引导；
  4. 按 §7 完成真实集成、网关头、权限、恢复演练与 300/500 压测，输出验收记录；
  5. 负责人给出本次明确发布授权后，按 §6 发布单执行并持续观察；未授权则停留在方案/预检阶段。

---

## 附录 A：占位符环境变量模板（生产最终态示例，不含真实密钥）

> 仅示意字段；尖括号全部替换为真实值/占位符，不提交 Git；`#` 后可删。首次引导临时平台 env 不列入最终态。

```dotenv
# ===== 17 项生产环境配置 =====
APP_ENV=production
DATABASE_URL=postgres://hope_app:<APP_DB_PASSWORD>@<RDS_PRIVATE_HOST>:5432/hope_prod
DATABASE_MAX_CONNECTIONS=20
DATABASE_ACQUIRE_TIMEOUT_SECS=8
CONFIG_ENCRYPTION_KEY=<64-hex-from-openssl-rand-hex-32>
PHONE_ENCRYPTION_KEY=<64-hex-from-openssl-rand-hex-32>
SERVICE_API_TOKEN=<64-hex-from-openssl-rand-hex-32>
ANALYTICS_EXPORT_SIGNING_SECRET=<64-hex-from-openssl-rand-hex-32>
OSS_ENDPOINT=https://oss-cn-<region>.aliyuncs.com
OSS_BUCKET=<hope-assets-prod>
OSS_ACCESS_KEY_ID=<RAM_USER_AK_ID>
OSS_ACCESS_KEY_SECRET=<RAM_USER_AK_SECRET>
REDIS_URL=redis://:<REDIS_PASSWORD>@<TAIR_PRIVATE_HOST>:6379/0
WECHAT_ADAPTER=real
WECHAT_PAY_ADAPTER=real
MARKETING_ADAPTER=internal
DISTRIBUTION_WECHAT_ADAPTER=real

# ===== 补充运行项（按需） =====
APP_BIND_ADDR=127.0.0.1:8080
DATABASE_CONNECT_TIMEOUT_SECS=5
OSS_PUBLIC_BASE_URL=https://cdn.example.com
OSS_REQUEST_TIMEOUT_SECS=10
RUST_LOG=info
# 可选默认值：ANALYTICS_CAL_VERSION=v1 / ANALYTICS_QUERY_TIMEOUT_MS=8000 / PASSWORD_HASH_*=默认
# 不要在 shop-api 环境放 MIGRATION_DATABASE_URL；不要保留任何临时平台参数 env
```

## 附录 B：核对来源与证据索引

- 仓库：`/workspace/hope_rust_traeteam_1220-shw27v50`，`main = dd6e61a`；工作树干净；本方案文件位于 `deployment-plan/aliyun-deployment-plan.md`，未修改任何受 Git 跟踪的代码/文档。
- 关键源码/文档（相对仓库根）：
  - `TECH.md` §19（转发头与操作日志）、§21（生产配置校验、17 项旧口径、不可逆迁移、GRANT）、§22（平台参数、`CONFIG_ENCRYPTION_KEY`、启动校验变化）、§18（压测历史与连接池边界）；
  - `.env.example`（配置样例与占位符）、`crates/infra/src/config.rs`（实际硬校验）、`crates/api/src/bin/shop-api.rs`（启动顺序、定时任务）、`crates/infra/src/db.rs`（连接池默认/上限）、`crates/infra/src/cache.rs`（Redis 实现）、`crates/infra/src/oss.rs`（OSS 直传/静态 URL）、`crates/infra/src/platform/*` 与 `crates/domain/src/platform.rs`（9 字段/缓存行为）、`crates/api/src/routes.rs`（路由/健康检查/回调路径）；
  - `migrations/*.up.sql`（15 条、99 表）、`e2e/README.md`（无内置超管、种子/生产构建/合法域名说明）、`.github/workflows/ci.yml`（CI 构建与测试）、`PROJECT.md` §7（待决策/历史脏数据/多实例与压测遗留）、`QUALITY.md`（历史验证与未验证项）。
- 本次只读核对未发现 `/workspace/preflight/report.md` 与 `/workspace/preflight/checklist.md`；如后续提供，建议由负责人/质量将其与 §8 差异合并后再排发布窗口。
- 本文不含真实密钥/凭据/个人数据；所有示例域名 `example.com`、IP 段与金额均为占位或预算估算。
