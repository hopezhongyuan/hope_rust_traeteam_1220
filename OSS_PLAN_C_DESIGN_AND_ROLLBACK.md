# OSS 桶公共读 + 上传随机文件名（方案 C）落地设计与回滚方案

> **文档状态**：待负责人确认执行（本次只出方案，未改任何桶策略/ACL/Referer/CORS/DNS/微信后台配置，未改代码，未动生产）。
> **编制日期**：2026-12-29（北京时间）。
> **适用范围**：仅 test3（`https://test3.aition.xin`）。生产环境、共享入口、账号级防护策略不在本方案执行范围内。
> **执行前提**：负责人另行批准具体执行窗口、目标代码制品（含 SHA256）、灰度方式、停止线和回滚负责人后，才可由指定执行人按本文操作。确认本方案不等于授权执行。

---

## 目录速查

| 章节 | 内容 | 对应任务要求 |
|---|---|---|
| §0 | 一页结论、桶名地域核实、八条关键事实（F1–F8） | 总体结论与前置边界 |
| §1 | Bucket ACL 与 Bucket Policy 两种方式、最小权限边界、Block Public Access、变更前快照、分阶段落地顺序与门禁 | 要求 1（桶策略变更） |
| §2 | 防盗链机制、小程序各路径 Referer 分层评估、前缀匹配与尾随 `/` 规则、H-Base/H-StrictApp XML、无 SLS 黑盒判别法、热度监控与替代方案 | 要求 2（防盗链） |
| §3 | 常规回滚 R1–R9（先切回 URL 再改私有）、安全紧急回滚 E1–E6、回滚验证表 RB-V1–RB-V7、影响面矩阵 | 要求 3（回滚） |
| §4 | `downloadFile` 合法域名清单、必须同步核对的 `uploadFile`/`request` 域名、HTTPS/ICP 备案与 `:443` 陷阱、自有备案子域备选 | 要求 4（小程序域名） |
| §5 | `/oss-file/` 到直链映射、URL 落库快照真相、H1 读时映射与 H2 纯配置对比、代理过渡期保留、旧链接失效矩阵 | 要求 5（历史图片兼容） |
| §6 | 列表图/详情图两档 WebP 与回退参数、WebP 兼容策略、样式版本化与原图保护禁开说明、体积对比实测 SOP 与公式 | 要求 6（缩略图） |
| §7 | 风险登记表、流量与费用计算公式（不含具体金额）、发布放行核对表、V1–V6 验证清单、灰度停止线 | 要求 7（风险与验证） |
| §8 | 负责人最小决策包（D-1–D-6）与一句可直接回复的确认话术 | 执行前确认入口 |

---

## 0. 一页结论与必须先知道的核实事实

### 0.1 桶名与地域核实结论（已双向核实）

| 项目 | 核实值 | 证据 |
|---|---|---|
| test3 真实 Bucket | **`rust-b2c-hope-1227`** | 部署分支 `deployment-plan/deploy-test3/deploy.sh` 的 `DEFAULT_OSS_BUCKET`；线上 OSS 403 XML 的 `<BucketName>rust-b2c-hope-1227</BucketName>` |
| 地域 / Region | **华北2（北京）`cn-beijing`** | 部署配置 `DEFAULT_OSS_ENDPOINT="https://oss-cn-beijing.aliyuncs.com"`；线上 OSS XML `<HostId>rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com</HostId>` |
| 外网 Endpoint（服务端 SDK / 公网客户端用） | `https://oss-cn-beijing.aliyuncs.com` | 部署脚本默认值 |
| Bucket 外网直链基址 | **`https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`** | 由上述桶名与地域组成，线上实测可达 OSS 并返回 OSS 标准 XML |
| 同地域内网 Endpoint（仅 VPC 内服务端用） | `https://oss-cn-beijing-internal.aliyuncs.com` | 阿里云同地域 ECS 内网访问口径；**不可直接替换 `OSS_ENDPOINT`**，原因见 F6 |
| 当前桶 ACL | **外部行为确认为私有拒绝（预期 `private`，以 `GetBucketAcl` 导出为最终准）** | 匿名 HEAD/GET 已知对象返回 403，`EC=0003-00000001`，Message 含 `ImplicitDeny by BucketAcl` |
| 当前图片访问入口 | **`https://test3.aition.xin/oss-file/{object_key}`（Caddy 代理）** | 实测 `/api/shop` 的 `logo_url` 与该 URL 匿名 GET 206/200 |

**防混淆说明**：当前 `main` 代码 `crates/infra/src/config.rs:432-435` 与 `crates/infra/src/oss.rs:347-358` 单测里的 `hope-assets-prod` / `hope-assets` / `oss-cn-hangzhou.aliyuncs.com`，以及 `.env.example:26-31` 的 `<bucket>` / `<oss-endpoint>` 占位，都是测试或模板样例，**不是 test3 真实桶**。仓库未在当前 `main` 中保留 `deployment-plan/` 目录，test3 部署配置在远端分支 `trae/agent-eec899ae31477994` 的提交 `41e5d4cda266e60ef2e29a69bc39c462b5bccb39`（`deployment-plan/deploy-test3/deploy.sh`）。

### 0.2 八条关键事实（直接决定方案怎么做、回滚怎么做）

- **F1｜当前 05 商品/素材对象 key 不是随机名，改随机文件名必须改后端代码，纯配置做不到。**
  `crates/infra/src/asset/service.rs:13,517-527` 生成 `assets/YYYY/MM/{毫秒时间戳}-{进程内递增序号}.{ext}`，`ID_SEQ` 初值为 1。线上公开返回的 key 实测就是 `1798376921684-9.png`、`1798375332339-2.png`（同批序号 `-2`、`-3`、`-4` 连续）。头像 key 则不同，已是 `user-avatar/{user_id}/{24位hex}`，其中 token 来自 `OsRng` 32 字节随机数 hex 编码并取前 24 个字符（`crates/infra/src/settings/crypto.rs:155-158`、`crates/infra/src/user/service.rs:936-940`），随机部分为 96 bit。

- **F2｜当前“桶私有”不等于“图片对公网保密”：`/oss-file/` 代理本身就是匿名无登录可读。**
  2026-12-29 只读实测：直连 OSS 对象 403，但 `https://test3.aition.xin/oss-file/assets/2026/12/1798376921684-9.png` 不带 Referer、带 `https://evil.invalid/` Referer 均返回 200/206 图片字节，URL 中没有过期签名参数。因此：
  1. 现状安全模型实际是“**代理层无鉴权公开读（靠 key 难猜兜底）+ 字节消耗 ECS 带宽**”；方案 C 是把这种无鉴权读扩展到 OSS 直连并绕开 ECS 带宽，同时开放直连图片处理参数。
  2. **回滚把桶改回 `private` 不会让已发出的 `/oss-file/` 旧链接失效，也不会让它们变成私有。** 若某具体文件因泄露/违规必须禁止公网访问，必须另行审批处理该对象（删除、换 key 或代理侧拦截），仅改桶 ACL 不够。

- **F3｜只改 `OSS_PUBLIC_BASE_URL` 不会把存量图片切成直链。**
  `asset.url` 在上传完成时落库（`asset/service.rs:860,887`），列表/选择器/`resolve_assets_on` 直接读 `asset.url`（`asset/service.rs:1413,1758-1770`）；商品保存时把当时解析到的 `img.url` 快照写入 `product.main_image_url` 与 `image_urls`，更新商品若未传轮播图则保留旧 `image_urls`（`catalog.rs:645-666,850-860`）；`detail_html` 原样落库并原样渲染（`catalog.rs:666`、`product/mp.rs:348`、`miniprogram/src/pages/product/detail.wxml:83`）；`shop_profile.logo_url` 也是保存时快照（`decoration/service.rs:2437,2318`）；装修 URL 在保存/发布准备阶段 enrich 进 `snapshot`（`decoration/service.rs:1455,428-434`）。因此**只改 env 只会改变新上传和之后重新解析/保存的部分 URL，历史快照和富文本继续走 ECS `/oss-file/`**。要达成“图片字节基本不再经过 ECS 带宽”，需采用 §5.3 推荐的出口读时映射（H1，单独审批一个小后端版本）或受控数据迁移；否则必须如实接受新旧并存。

- **F4｜小程序 Referer 既不能假设“非空”，也不能假设“都为空”。**
  官方网络文档规定 `wx.request`/`wx.uploadFile`/`wx.downloadFile` 的 Referer 不可手动设置，格式为 `https://servicewechat.com/{appid}/{version}/page-frame.html`；但官方 `wx.previewImage` 的 `referrerPolicy` **默认值就是 `no-referrer`（不发 Referer）**；阿里云 OSS 官方防盗链文档也明确小程序在部分情况下“不会携带 Referer 或 Referer 为空”；微信社区与真机反馈 `<image>` 抓图还可能出现非空的裸根 `https://servicewechat.com/`（不带 AppID/version）。
  - 若设 `AllowEmptyReferer=false`：空 Referer 全部 403（错误码 `0003-00000501`），会直接打挂默认 `wx.previewImage`、直接打开链接/书签/分享等场景，**不推荐**。
  - 若设 `AllowEmptyReferer=true`：**空 Referer 返回 200 是预期行为**；只有“非空且不在白名单”的 Referer 才返回 403（`0003-00000503`）。
  - **最大误伤陷阱**：`AllowEmptyReferer=true` 只放行“空”，**不会放行“非空的裸 `https://servicewechat.com/`”**。若白名单只配 AppID 规则而真机某路径发裸根 Referer，照样 403。

- **F5｜历史顺序 key 在公共读后可被枚举，且 OSS 直连带宽远高于 ECS 3Mbps。**
  随机命名只能保护**新代码上线后新上传**的对象。现存 `assets/YYYY/MM/{ms}-{seq}.{ext}` 暴露上传时间且序号连续；原代理受 ECS 3Mbps 出口限制，改 OSS 公共读后攻击者可直接从 OSS 高带宽入口批量枚举和拉取。并且公共读开启后，不存在的 key 匿名 GET 通常返回 **404 `NoSuchKey`**（而不是私有桶常见的 403），便于攻击者区分“存在（200）/不存在（404）”。这必须由负责人在 R1/R2（§7.1、§8）中明确选择，不能在方案里假称“全桶都不可枚举”。

- **F6｜两个高危配置误区必须禁止。**
  1. **禁止把 `OSS_ENDPOINT` 直接改成 `oss-cn-beijing-internal.aliyuncs.com`**：当前代码用同一个 `cfg.endpoint` 同时构造服务端请求和签发给客户端的 `ticket.upload_url`（`crates/infra/src/oss.rs:92-112` 的 `bucket_base`/`object_url` 与 `176-186` 的 `presigned_post` `upload_url` 拼接）。改成内网后，浏览器和小程序拿到的 PostObject 上传地址会变成内网域名，**所有直传立即失败**。要拆内网上传/外网上传必须先改代码拆配置项，单独审批。
  2. **不要在 Bucket Policy 里写 Referer 条件或笼统的 `Deny oss:*` 来防盜链**：阿里云官方 Bucket Policy 文档明确，`Principal="*"` 且带任意 `Condition` 时规则对**包括 Bucket Owner 在内的所有用户**生效；显式 Deny 优先级高于一切 Allow，极易把 Owner、后端 SDK 一并锁死。防盗链统一用 OSS 原生「数据安全 → 防盗链」（`PutBucketReferer`），官方确认带 `Authorization` Header 的 SDK/API 请求不受防盗链限制，只有匿名访问和签名 URL 会触发。

- **F7｜防盗链只是弱过滤；原图保护不能在本方案开启。**
  Referer 是可伪造请求头；开启 `AllowEmptyReferer=true` 后，第三方网页用 `<img referrerpolicy="no-referrer">` 或 `<meta name="referrer" content="no-referrer">` 即可绕过非空白名单。因此真正的补充手段是 **128-bit 随机 key（新对象）+ 热度/异常流量与预算监控 + 必要时回滚**，而不是指望 Referer 防刷。另外**不要开启“原图保护”**：官方说明原图保护开启后匿名访问必须带样式参数或签名 URL，裸原图 URL 会 403，直接破坏本方案的裸直链；且它只对公共读 Bucket/Object 生效、对 Bucket Policy 公开的文件不生效，当前还属公测申请能力。

- **F8｜线上 `/oss-file/` 不在已入库部署基线里，严禁用重跑 `deploy.sh` 做回滚。**
  `41e5d4c` 的 `deploy.sh` 生成的 Caddy 站点配置片段（`1477-1534` 行）只有 `/internal/*`、`/admin/*`、`/api/*`、`/mp/*`、`/healthz` 反代与静态文件回退，**没有 `/oss-file/`**；远端 GitHub 默认分支代码搜索 `oss-file` 为 0，多个后续 `trae/agent-*` 分支也不含 `deployment-plan/` 目录。而线上 `/oss-file/` 确实存在并生效，属于 test3 机器上的**未入库运行时配置（手工或旁路脚本）**。预检必须完整备份 ECS 上实际 Caddy 配置与签名代理单元；回滚 OSS 只改 OSS 与 `shop-api` URL 配置，**不要重跑 `deploy.sh`**（它会重写应用环境、覆盖 Caddy 托管块或保留未知状态并重启服务）。

---

## 1. 桶策略变更：公共读配置方式与最小权限边界

### 1.1 本次已执行的只读核实（证据，不含任何写操作）

本次仅发起无凭据公开 HTTP `GET`/`HEAD`/`OPTIONS` 与本地/远端仓库只读查询，未使用任何云 AK、未登录 ECS、未调用任何云写接口：

| 探测项 | 结果摘要 |
|---|---|
| `GET https://test3.aition.xin/healthz` | 200，`{"status":"ok","db":"up"}` |
| `GET https://test3.aition.xin/api/shop` | `logo_asset_id=9`，`logo_url="https://test3.aition.xin/oss-file/assets/2026/12/1798376921684-9.png"` |
| 上述代理 URL 匿名 GET（带 Range 0-1023） | 206，`Content-Range: bytes 0-1023/64002`（原对象 64,002 B），`Via: 1.1 Caddy`，`Access-Control-Allow-Origin: *`，`Cache-Control: public, max-age=86400`，`Referrer-Policy: strict-origin-when-cross-origin`，含 `x-oss-request-id` 与 `X-Oss-Server-Time`（多次请求 40–86ms 且每次 `x-oss-request-id` 不同） |
| 同一代理 URL 分别带空 Referer / `https://test3.aition.xin/` / `https://evil.invalid/` / `https://servicewechat.com/wx123.../0/page-frame.html` | 均返回相同 206：当前代理层未按 Referer 拦截，且每次实时回 OSS 取数（未观察到本地磁盘缓存命中特征） |
| `GET /oss-file/__sre_readonly_probe_nonexistent__` | 403，空响应体，`Via: 1.1 Caddy` |
| 直连 OSS 已知对象 `GET`/`HEAD` | 403，`Code=AccessDenied`，`EC=0003-00000001`，`<BucketName>rust-b2c-hope-1227</BucketName>`，`ImplicitDeny by BucketAcl` |
| 匿名 `GET https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com/` | 403，`ImplicitDeny by BucketAcl`（当前私有桶下列举被拒） |
| OSS CORS `OPTIONS` 预检，`Origin: https://test3.aition.xin` | 200，`Allow-Methods: POST, GET, HEAD`，`Expose-Headers: ETag, x-oss-request-id`，`Max-Age: 600`，Allow-Headers 回显请求头，`Allow-Credentials: true` |
| OSS CORS `OPTIONS` 预检，`Origin: https://evil.invalid` | 403，`Code=AccessForbidden`（非白名单 Origin 的跨域预检被拒） |

由公开采样接口还看到 `/mp/products` 的商品主图、`/api/popup-ad` 的图片 URL 也是 `/oss-file/assets/...` 形式，`detail_html` 含 `https://test3.aition.xin/oss-file/assets/...` 绝对 URL；线上商品/店铺数据中未采样到 `aliyuncs.com` 直链。

**当前未核实（必须在执行前阶段 0 用已授权只读权限补齐）**：
1. ECS `/etc/hope/shop-api.env` 中当前 `OSS_PUBLIC_BASE_URL` 的实际值（根据 `asset.url` 推断很可能为 `https://test3.aition.xin/oss-file`，但不能用推断替代读取）；`OSS_BUCKET`/`OSS_ENDPOINT` 是否被环境覆盖（部署脚本第 520 行起允许旧 env 或外部环境覆盖 `DEFAULT_*`）。
2. `/oss-file/` 的完整 Caddy/上游配置原文：上游是 `oss-cn-beijing.aliyuncs.com`（公网）还是 `oss-cn-beijing-internal.aliyuncs.com`（内网），回源鉴权是 `Authorization` Header 还是签名 URL，是否限制 key 前缀、是否透传 query、由哪个 systemd unit/Caddy 文件加载。
3. 桶级与账号级 Block Public Access（阻止公共访问）状态、现有 Bucket Policy 原文、现有 `GetBucketReferer` 原文（防盗链当前是否开启未知）。
4. 是否存在非默认 Object ACL（尤其显式 `private` 或危险的 `public-read-write`）、是否配置 WORM 保留策略（保留期内不能改 Object ACL）、生命周期规则与对象存储类型（标准/低频/归档/冷归档）。若历史图片已转归档且未解冻，开公共读也不会让 GET 直接成功。
5. 桶内是否存放非公开前缀/文件（导出、备份、临时文件、孤儿对象），以及 SLS 实时日志是否已开通。

### 1.2 两种公共读配置方式与推荐选择

| 方式 | 具体配置 | 公开面 | 优点 | 局限与前提 |
|---|---|---|---|---|
| **方式 A：Bucket ACL = `public-read`（方案 C“桶公共读”字面主路径）** | 权限控制 → 读写权限 → `公共读`（API `PutBucketAcl`，ACL=`public-read`）。**同时保留/不新增多余公共 Bucket Policy**。 | 所有 **Object ACL 为 `default`/未单独设置** 的对象全部匿名可读（含 `assets/`、`user-avatar/` 以及桶内任何其他前缀下的默认继承对象）。 | 配置最简单，与现有部署文档方案 A（公共读直连）一致；`oss.rs` 的 PostObject 未指定 `x-oss-object-acl`，新对象默认继承桶 ACL。 | **全桶默认继承对象暴露**；若桶内混有非公开前缀、备份、孤儿文件或头像不宜公开，则越界。若显式设过 Object ACL=`private` 的对象仍保持私有。 |
| **方式 P：Bucket ACL 保持 `private` + Bucket Policy 仅放行公开前缀 `oss:GetObject`（最小权限收紧变体）** | ACL 不改；附加下方 JSON Bucket Policy。 | 仅 `Resource` 列出的前缀可读；其他前缀和桶列举仍私有。 | 非公开前缀继续私有；回滚只需恢复/删除这条 Policy，ACL 无需来回切。 | 同属 `assets/*` 前缀下的孤儿对象**仍会被一起公开**（Policy 分不清孤儿与正式素材）；`Principal="*"` 且无固定 VPC/IP 限制时 OSS 仍判定为公共访问，`IsPublic=true`，同样要求 Block Public Access 允许公共策略；仍需负责人确认这是对“桶公共读”范围的收窄调整。 |

**执行选择规则**：
- 默认按负责人已选方案 C 准备 **方式 A**。但阶段 0 若发现桶内存在非公开前缀/敏感文件且无法在本窗口前清理或隔离，**立即停止方式 A，不得硬开全桶公共读**；向负责人报告后改走经确认的 **方式 P**（或把非公开对象迁往独立私有桶，另需单独审批）。
- 方式 A 下若希望额外保留个别对象私有，可对特定对象显式设 Object ACL=`private`（官方规则：非 `default` 的 Object ACL 优先于 Bucket ACL；WORM 保留期内除外）。反之也要核查是否有历史对象 ACL 已是 `public-read-write`——发现 `public-read-write` 属高危配置，立即停止并单独上报处理（不可顺手在方案 C 里批量改权限）。

**方式 P 的 Bucket Policy JSON（仅示例，Resource 前缀按实际公开范围确认）**：

```json
{
  "Version": "1",
  "Statement": [
    {
      "Effect": "Allow",
      "Principal": ["*"],
      "Action": ["oss:GetObject"],
      "Resource": [
        "acs:oss:*:*:rust-b2c-hope-1227/assets/*"
      ]
    }
  ]
}
```

- 若确认 `user-avatar/` 允许链接公开且需要直链，再向 `Resource` 增加 `"acs:oss:*:*:rust-b2c-hope-1227/user-avatar/*"`；否则 `user-avatar/` 不在匿名策略内（注意它当前仍可能经匿名 `/oss-file/` 代理被读到，代理策略需一并核对）。
- 该 JSON **无 `Condition`、无 `Deny`、无 `oss:*`、无 `oss:ListObjects`、Resource 不带桶根 `bucket`**，避免误伤 Owner 或开放列举。
- 若变更前已有 Bucket Policy，不得直接整份覆盖丢弃原策略：必须在原 Statement 列表基础上合并这一条（或按快照决定），回滚时恢复原完整 JSON。

### 1.3 最小权限边界（公共读到底允许什么、禁止什么）

| 操作 | 匿名互联网用户预期 | 说明与门禁验证 |
|---|---|---|
| `GetObject`（读取已知完整 key 的图片字节、Range 读取、直连 `?x-oss-process=...` 图片处理 GET） | **允许（200/206）** | 前提：对象 ACL 允许（默认继承方式 A，或命中方式 P 的公开前缀）、未被 Referer 防盗链拒绝、未被 Block Public Access 拦截、对象非未解冻归档。 |
| `HeadObject` | **允许（200）** | 切换后用已知 key `curl -I` 实测确认。 |
| 列举桶 `ListObjects` / `ListObjectsV2`（`GET /`、`?list-type=2`） | **禁止（403）** | `public-read` 只放对象读，不应放桶列举。**必须实测作为放行门禁**：若匿名 `GET /?list-type=2` 返回 200 和对象列表，立即中止并回滚 ACL，检查是否存在额外 Policy/授权。 |
| 写对象 `PutObject` / `PostObject`（无有效签名票据）/ 覆盖对象 | **禁止（403）** | 上传仍必须走后端签发绑定 `eq $key`、`eq $Content-Type`、大小范围与 900 秒过期的 PostObject Policy（`oss.rs:163-170`）。 |
| 删除对象 `DeleteObject`、修改对象 ACL、修改桶配置 | **禁止（403）** | 用专用不存在探针 key 验证，绝不对真实素材发 DELETE 测试。 |
| 后端 `shop-api` 使用 AK/STS 签名 Header 调 OSS（HEAD、读前 512KB、删除过期对象） | **不受影响** | 走签名 Header 的服务端请求不受防盗链拦截（官方确认）；方式 A 下匿名读放开也不影响已授权 SDK 写删。 |

### 1.4 Block Public Access（阻止公共访问）处理边界

- OSS 公共权限优先级：账号全局 Block Public Access > Bucket 级 Block Public Access；上层开启时，下层公共 ACL/Bucket Policy 会被忽略且无法新建（官方文档：开启后“已有的公共访问权限会被忽略，关闭后已有权限恢复生效”）。
- **执行规则**：
  1. 阶段 0 分别只读查询账号全局 `GetPublicAccessBlock` 与桶级 `GetBucketPublicAccessBlock`。
  2. 若仅 **桶级** 开启：经负责人在执行单批准后，只关闭 `rust-b2c-hope-1227` 这一桶的 Block Public Access，并在回滚末尾按快照恢复（顺序：先改 ACL=`private`、恢复无公共语义 Policy，再重新开启桶级 Block）。
  3. 若 **账号全局** 开启：**严禁为 test3 去关闭账号全局开关**（会让账号内其他项目/桶已有的公共配置全部恢复生效，触碰共享与其他项目红线）。立即停在预检，向负责人报告两条替代路径（另行审批专用公共桶，或改私有桶+CDN 签名方案），不在方案 C 上强行推进。

### 1.5 变更前快照清单（缺一不可，快照文件权限 `0600`，不含密钥）

执行人在 ECS 与阿里云控制台/已授权 CLI 上完成并计算 SHA256，存档位置写入执行单：

1. **OSS 配置快照**：
   - `GetBucketAcl` 原始返回；
   - `GetBucketPolicy` 原始 JSON（无则记录空）及 `GetBucketPolicyStatus` 的 `IsPublic`；
   - `GetBucketReferer` 完整 XML（含 `AllowEmptyReferer`、`AllowTruncateQueryString`、`TruncatePath`、`RefererList`、`RefererBlacklist`，**一个字段都不能漏**，因为恢复是覆盖语义）；
   - `GetBucketCors` 完整 XML；
   - `GetBucketPublicAccessBlock` 与账号级 `GetPublicAccessBlock`；
   - `GetBucketCname`（自定义域名绑定）、`GetBucketLifecycle`（生命周期）、`GetBucketWorm`（保留策略）、跨域/同区域复制配置（如存在）；
   - 对象 ACL 抽查/清单：是否存在非 `default` Object ACL（尤其 `private` 或 `public-read-write`），可结合只读 `ListObjects`/`GetObjectAcl` 按前缀分页统计（设置限速，不并发猛拉）。
2. **对象与前缀盘点、孤儿对账**：
   - 列出桶内一级前缀、各前缀对象数与总字节、存储类型分布、最大单对象大小、非 `jpg/jpeg/png/webp` 扩展名对象清单；
   - 与数据库 `asset` 表（含 `object_key`、`status`、`deleted_at`）对账，列出“OSS 有但 `asset` 无 active 记录”的对象清单（含上传后未 complete 的 pending 对象、complete 失败遗留对象、已软删未满 30 天对象、软删清理边界对象）；
   - **注意**：代码里软删后满 30 天才允许 `purge_asset` 物理删除 OSS 对象（`asset/service.rs:1250-1272`），complete 失败时只把任务标失败并不删 OSS 对象（`asset/service.rs:802-846`）。这些对象在公共读下都会公开。清理/删除属于写操作，**必须凭 dry-run 清单另获负责人删除授权后执行**，不能混入无确认的自动清理脚本。
3. **ECS 配置与运行状态快照（只读）**：
   - `systemctl cat caddy`、`systemctl cat shop-api`、实际生效的 Caddy 配置文件全集（`/etc/caddy/Caddyfile`、`/etc/caddy/*.caddy` 及 drop-in 引用的文件）与权限/属主/SHA256；
   - `/oss-file/` 关联的本机代理进程（若有）的 systemd unit、启动参数、二进制 SHA256 与代码来源；
   - `/etc/hope/shop-api.env` 的**受控备份副本**（仅放在 ECS 受限目录，不回传工单明文），另单独导出仅含非敏感键 `OSS_ENDPOINT`、`OSS_BUCKET`、`OSS_PUBLIC_BASE_URL` 的核对清单（屏蔽所有 `KEY`/`SECRET`/`PASSWORD`/`TOKEN`）；
   - 当前运行中的应用镜像/二进制 SHA256、Git commit（如可得）、Caddy 版本与已加载模块（`caddy version`、`caddy list-modules`）、近一次 Caddy reload 时间与 `systemctl is-active`；
   - Caddy access log 是否开启及路径（决定后续能否精确统计 `/oss-file/` 字节占比；若未开启，不在本方案中擅自开启高 IO 日志）。
4. **数据库 URL 分布只读统计（dry-run，设置 `statement_timeout`）**：
   - `asset.url` 各前缀计数（`https://test3.aition.xin/oss-file/`、本桶 `aliyuncs.com` 直链、其他域名、空值）及 `object_key` 非预期格式计数；
   - `product.main_image_url`、`product.image_urls` 数组元素、`category.image_url`、`shop_profile.logo_url`、`micro_page.draft_json`、当前生效 `page_version.snapshot`、导航配置、营销弹窗/广告 `image_url` 等字段中包含 `/oss-file/` 或 `aliyuncs.com` 的行数；
   - `detail_html` 与装修 `html` 中 `<img>` 的 `src` 形态分布（双引号/单引号、绝对 `https://test3.aition.xin/oss-file/`、相对 `/oss-file/`、是否带 query），禁止不区分形态直接全文 `replace`；
   - 历史图片尺寸分布：是否存在宽或高 >16,383 px（不能转 WebP）、宽或高 >30,000 px 或总像素 >2.5 亿（不能缩放）、单对象 >20 MB（不能图片处理）的原图。App 上传只限文件 ≤5MB，并未设最大像素上限（`crates/domain/src/asset.rs:11,114-122,190-212`），所以小体积大尺寸 PNG 完全可能存在。

### 1.6 落地实施顺序（阶段拆解与准入门禁）

> 说明：本方案把**公共读/直链**与**缩略图**拆成两个独立阶段，避免一次叠加过多变量导致无法定位故障和扩大回滚面。所有代码版本必须走团队工程基线（格式、静态检查、单元/集成测试、独立质量复核），本次 SRE 不编写或提交代码。

#### 阶段 A0：前置代码版本准备与验收（不在桶上做任何变更）
必须先具备以下后端能力并部署到 test3（**部署时所有新开关默认关闭**，行为与现状一致）：

- **C-1 新素材 128-bit 随机 key（必做，否则“上传随机文件名”未落地）**：
  - 05 素材新对象 key 改为：`assets/v2/{32位小写hex}.{ext}`，其中 32 位 hex 由密码学安全随机源（Rust `OsRng` / 等价 CSPRNG）生成 **16 字节（128 bit）** 编码，扩展名仍取服务端校验后的 `meta.ext`（仅 `jpg|png|webp`）。扁平 v2 目录不含顺序号、不含用户原始文件名、不含毫秒时间戳，且与旧 `assets/YYYY/MM/` 天然区分。
  - 碰撞与幂等：128-bit 随机碰撞概率可忽略；同一幂等键重试仍复用 `upload_task` 中已保存的 `object_key`（现有逻辑先按 `idempotency_key` 锁定查询已有任务并复用其 `object_key`，不存在时才 `generate_object_key`，见 `asset/service.rs:581-591,638-653`），不同幂等键必须生成新随机 key。生成后仍保留任务表唯一约束兜底。
  - PostObject 票据现有 `["eq", "$key", key]` 条件不变，客户端无法把随机 key 替换为自定义路径。
  - 头像 key 已有 96-bit `OsRng` 随机段（`user-avatar/{user_id}/{24hex}.{ext}`）；如需统一提升到 128 bit 可顺带调整，但不强制阻塞本次方案 C，验收时分开断言格式。
  - 建议在随机 key 上线同时评估一个既有安全小项（单独评审）：现票据 900 秒内可对同一 key 重复 PostObject，攻击者若持有上传权限票据可在 complete 校验通过后覆盖同 key 对象。可与后端讨论用新 key 重试 + OSS 禁止覆盖（`x-oss-forbid-overwrite` 需与幂等重试兼容）或在票据有效期内绑定已验证摘要；**未评审前不在 OSS 表单里贸然加 `forbid-overwrite`**，以免误伤正常重试。
- **C-2 历史 URL 出口读时映射（H1，推荐，含灰度比例与总开关）**：详见 §5.3。支持按百分比/内部测试账号白名单下发直链，支持一键关闭回代理 URL，不改历史业务表和已发布快照。
- **C-3（可选，建议同批小改）上传对象缓存元数据**：当前直传 PostObject 只签 `content-length-range`、`key`、`Content-Type`（`oss.rs:163-170,187-193`），对象未显式写 `Cache-Control`；现在 `/oss-file/` 响应上的 `Cache-Control: public, max-age=86400` 来自代理层，切直链后不会自动存在。若希望直链缓存稳定，可在 PostObject policy 与表单中加入受控固定值 `Cache-Control: public, max-age=86400`（仅对新生成随机不可变 key；精确 `eq` 条件防表单伪造）。**若不加此 C-3 也能上线方案 C**，只是需在验收时实测直链实际 `Cache-Control` 头并评估客户端重复拉取量。

A0 准出门禁：制品 SHA256 明确；开关关闭时部署后核心页面与现有 `/oss-file/` 行为零变化；新随机 key 在开关允许的非公开灰度或隔离测试任务中验证生成格式正确。

#### 阶段 A1：快照归档、预检清零、开启公共读（客户端 URL 仍走代理）
1. 按 §1.5 完成全部快照并双人核对 `OSS_BUCKET=rust-b2c-hope-1227`、地域 `cn-beijing`；核对目标桶与 ECS 实例（部署脚本只允许 `i-2zei7swtyi0ut254ax0f`）对应关系，杜绝改到别的桶。
2. 处理预检阻塞项：
   - 非公开前缀未隔离、发现 `public-read-write` 对象、WORM 锁导致后续 ACL 策略不可行、生命周期把图片转归档未处理、Block Public Access 在账号全局开启 —— **任一命中即停止，出专项请示**，不得带问题放量。
   - 孤儿/非公开默认继承对象：如负责人授权清理，按快照清单清理并把清理记录归档；未获删除授权则改用方式 P（仍需解决同 `assets/` 前缀孤儿混放问题，必要时仅清理或隔离孤儿）。
3. 按 §1.4 处理 **桶级** Block Public Access（仅在它原先开启时关闭）；执行方式 A（ACL `public-read`）或已确认的方式 P。
4. **先不开新 Referer 规则、不批量切客户端 URL**。立即做三项桶层验证：
   - 已知公开测试 key 的 OSS 直链匿名 GET 200；`/oss-file/` 代理仍 200；后端服务 SDK 校验正常。
   - 匿名 `GET /` 与 `?list-type=2` 返回 403（门禁）。
   - 匿名写/删/改 ACL 探针全部 403（门禁，异常按 §3.4 紧急回滚）。

#### 阶段 A2：Referer 防盗链配置与无 SLS 黑盒 Referer 实测（低峰、受控窗口）
- 利用“客户端正式 URL 尚未切直链”的窗口，用专用测试对象做 §2.5 的黑盒测试，避免防盗链误伤真实用户（真实用户仍走 `/oss-file/`，而 `/oss-file/` 已实测不受客户端 Referer 影响；仍须对代理做四种 Referer 回归确认）。
- 防盗链配置使用 §2.4 的完整 XML；改完立刻执行 §7.4 V1 的非白名单 Referer 403 和代理回归。
- **门禁**：白名单内所有来源测试通过；非白名单非空 Referer 返回 403 且 `EC=0003-00000503`；`/oss-file/` 在四种 Referer 下与基线一致。任一项失败，立即恢复原 `GetBucketReferer` XML。

#### 阶段 A3：小程序合法域名配置 + 直链灰度放量
1. 先完成 §4 的微信后台域名配置与回执截图（尤其是 `uploadFile` 域名和 `downloadFile` 域名）。微信后台域名保存属外部配置变更，由获授权的小程序管理员在本次窗口执行。
2. 打开后端 `OSS_PUBLIC_BASE_URL=https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`（只改这一 URL 基址键，不动 `OSS_ENDPOINT`、不动任何密钥；按现有 systemd EnvironmentFile 配置生效方式重启 `shop-api` 并重跑健康检查）。
3. 打开 C-2 出口读时映射开关，按 **内部测试账号/指定设备 → 10% → 30% → 100%**（比例由执行单确认）逐级放量。每档准入下一档的条件采用**样本量与场景覆盖门禁**而非单纯等待固定时长：
   - 覆盖首页轮播/图片块、商品列表、商品详情（含富文本）、分类、店铺 Logo、后台素材选择与预览；
   - 每档累计至少取得约定有效样本量（建议每档直链图片成功请求 ≥200 次且覆盖 iOS、Android 至少各一台真机）且 §7.5 停止线零触发；
   - 若未批准 C-2 读时映射代码（只做 H2 纯配置），则如实记录“本次为进程级全局 env 切换，无按用户百分比灰度能力”，切完只做新上传与小范围业务验证，存量仍大量走代理（缺口见 §5.3）。
4. 灰度稳定后保留 `/oss-file/` 代理过渡期（§5.4），进入持续热度/费用/错误率监控。

#### 阶段 B：缩略图两档灰度（独立变更单）
- 阶段 A 全量稳定且核心链路验收通过后再启动；仅按 §6 给指定场景拼参数/样式 URL，支持场景级开关。
- 回滚缩略图只关闭缩略图开关（URL 去掉 `?x-oss-process` 或样式段），**不动桶 ACL、不动防盗链、不动原图对象**，与阶段 A 回滚完全解耦。

---

## 2. 防盗链：Referer 白名单与小程序空 Referer 策略

### 2.1 OSS 防盗链机制事实（官方文档核实）

1. **判断顺序**（[OSS 防盗链工作原理](https://help.aliyun.com/zh/oss/user-guide/verify-hotlink-protection)）：
   - 先查 Referer 是否为空：为空时，`AllowEmptyReferer=true` 直接通过；`AllowEmptyReferer=false` 且白名单非空则直接拒绝。
   - 非空时再查黑名单（命中即拒），然后查白名单（命中才通过，否则拒绝）。
   - 边界规则：**“不允许空 Referer 且白名单为空”时请求会通过**——所以只设 `AllowEmptyReferer=false` 而白名单留空是假防盗链。
2. **生效范围**：防盗链是 **Bucket 级**配置，不能按目录设置不同 Referer 策略；白/黑名单记录总大小上限 **20 KB**；`PutBucketReferer` 是**整体覆盖语义**（漏传原字段即被清空/置默认）。
3. **签名方式差异**（[官方错误码 0003-00000501](https://help.aliyun.com/zh/oss/user-guide/0003-00000501)）：
   - 带 `Authorization` 请求头的 SDK/API 调用（后端 `head_object`、`read_prefix`、`put`、`delete_object`）**不受防盗链限制**。
   - **匿名访问和签名 URL（含 STS 临时凭证生成的 URL 签名）会触发防盗链**。因此如果 ECS 上 `/oss-file/` 代理是用“生成签名 URL 再拉取”的方式回源，且上游请求携带了非白名单 Referer 或空 Referer（当 `AllowEmptyReferer=false`），代理会被防盗链打挂。这也是本方案推荐 `AllowEmptyReferer=true` 并要求切换后对 `/oss-file/` 做回归的原因。
4. **错误码区分**：
   - 空 Referer 被拒：HTTP 403，错误码页面标识 **`0003-00000501`**。
   - 非空 Referer 不在白名单：HTTP 403，官方文档给出的错误码 **`0003-00000503`**。
   - ACL/权限拒绝（桶私有或策略未授权）：HTTP 403，`EC=0003-00000001`，Message 含 `ImplicitDeny by BucketAcl` 或权限拒绝说明。
   - **因此验证防盗链必须在桶已开放公共读（方式 A 或方式 P 对目标 key 已放行）的状态下做**：桶私有状态下匿名请求先撞 ACL 403，根本测不到 Referer 规则，会把“私有拒绝”误判成“防盗链生效”。

### 2.2 微信小程序各路径 Referer 分层评估（不臆测）

| 访问路径 | 官方文档事实 | 实际风险判断 | 对配置的要求 |
|---|---|---|---|
| `wx.downloadFile` / `wx.uploadFile` / `wx.request` | 网络文档规定 Referer 不可设置，格式固定 `https://servicewechat.com/{appid}/{version}/page-frame.html`；`version` 开发/体验/审核版为 `0`、工具为 `devtools`、其余为正式版本号；API 参数页明确 `header` 中不能设 Referer | 按规范应为非空且含 AppID；但网络抓图 API 与客户端版本行为仍应以真机实测为准 | AppID 规则必须覆盖 `0`、`devtools` 和正式数字版本（用目录边界通配一次覆盖） |
| `wx.previewImage` 全屏预览 | 官方参数 `referrerPolicy` **默认 `no-referrer`**；可选 `origin` | **默认必为空 Referer** | 只要业务允许用户预览大图且不想改前端传 `referrerPolicy:"origin"`，`AllowEmptyReferer` 就应为 `true`（当前仓库 `miniprogram/src` 尚未调用 `wx.previewImage`，属后续能力/验证探针风险） |
| `<image src="...">` 直接展示网络图 | 官方 `image` 组件 WebView 特有属性只有 `webp`、`lazy-load`、`forceHttps`，**没有 `referrerPolicy` 属性**；Skyline/WebView 双引擎支持 | 不完全等同 `wx.request`：社区实测反馈存在 `https://servicewechat.com/`（无 AppID）或空 Referer；阿里云 OSS 官方防盗链文档也写明小程序部分场景 Referer 为空或缺失 | **必须真机矩阵实测**；不能只用 AppID 精确规则赌它一定带 AppID |
| `<rich-text>` 内 `<img>` / 装修 `extraImages` / CSS 背景图（若有） | 富文本节点 HTML 渲染，无统一 `referrerPolicy` 入参控制每张图；当前代码 `miniprogram/src/pages/product/detail.wxml:83` 和 `miniprogram/src/pages/index/index.wxml:100` 使用 `<rich-text>` | 与 `<image>` 一样存在客户端差异；图片字节格式还需兼顾 `<rich-text>` 解码 | 同 `<image>` 实测；详情富文本首版缩略图建议保留非强制 WebP 回退档 |
| PC Web 后台 `<img>` / 预览 / XHR 直传 | 页面源 `https://test3.aition.xin`，Caddy 当前下发 `Referrer-Policy: strict-origin-when-cross-origin`（线上代理响应头已实测到） | 跨源到 OSS 时浏览器发送源 Origin，即 `https://test3.aition.xin/`（非空）；用户在地址栏直接打开、书签、复制到新窗口时 Referer 可能为空 | 白名单含 `https://test3.aition.xin/`；直开链接依赖 `AllowEmptyReferer=true` 才能 200 |

**结论**：面向消费者的微信小程序商城 + 运营后台场景，推荐 **`AllowEmptyReferer=true`**。代价是防盗链挡不住空 Referer（也挡不住主动 `no-referrer` 的外链），它只能拦“浏览器默认带非白名单 Referer”的初级盗链；核心防线转为 **新对象高熵随机 key + 热度/流量/异常来源监控 + 预算与回滚停止线**。

### 2.3 Referer 匹配规则（极易配错的地方）

1. **前缀匹配 + 通配符，协议严格区分**：
   官方说明：配置 `http://www.aliyun.com` 可匹配 `http://www.aliyun.com/123`，**也会误匹配 `http://www.aliyun.com.cn`**；不匹配 `https://www.aliyun.com/123`（`http`/`https` 不通用，不能省略协议）。`*` 匹配 0 个或多个字符，`?` 匹配 1 个字符。
2. **规则必须以 `/` 结尾锁住域名边界**：
   - 错误写法：`https://test3.aition.xin` → 前缀匹配会放掉 `https://test3.aition.xin.evil.com/...`。
   - 正确写法：`https://test3.aition.xin/` → 精确锁在 `/` 目录边界，域名后缀拼接攻击失效。
   - AppID 同理：写 `https://servicewechat.com/__WECHAT_APPID__/`（末尾带 `/`），既覆盖 `.../{AppID}/0/page-frame.html`、`.../{AppID}/devtools/page-frame.html` 和正式版路径，又不会把 `wx123` 误匹配到 `wx1234`。
3. **XML 开关参数推荐值**：
   - `TruncatePath = false`：**必须 false**。若设 true，匹配前会把 Referer 的 Path（含 AppID 段）截掉，只剩 scheme+host，AppID 规则永远匹配不上。
   - `AllowTruncateQueryString = true`：匹配时截掉 **Referer 字符串自身**的 `?` 后 query（例如后台页面带查询参数的 Referer）。它处理的是 Referer，不是用户请求 OSS 图片时的 `?x-oss-process=...`；OSS 图片处理参数照常工作。
   - 黑名单：默认留空（黑名单优先于白名单，非必要不增加误伤面；发现明确盗链源经监控核实后可单独加）。

### 2.4 推荐防盗链配置（两档供确认，执行时二选一）

先把 `__WECHAT_APPID__` 替换为 test3 小程序真实 AppID（形如 `wx` 开头的完整字符串，从微信公众平台「开发管理 → 开发设置 → AppID」或 test3 平台参数只读核对取得；**严禁把占位字符串原样提交**）。

#### 档位 H-Base（test3 起步兼容版，**防误伤优先，推荐首轮采用**）

- 适用：首次上防盗链、尚未完成全量真机 Referer 采样。
- 放行：空 Referer + `test3` 后台源 + 整个 `servicewechat.com/`（覆盖 AppID 格式和裸根 `https://servicewechat.com/`）。
- 拦截：非白名单的非空 Referer（如外部普通网站默认 `<img>` 盗链、`https://test3.aition.xin.evil.com/`）。
- 代价：其他微信小程序若带 `servicewechat.com` 域名的非空 Referer 也会命中白名单（与阿里云官方示例 `*servicewechat.com` 相比，我们至少锁了 `https` 协议与 host 边界）。防盗链强度属于“基础过滤”，明确依赖随机 key 与监控。

```xml
<?xml version="1.0" encoding="UTF-8"?>
<RefererConfiguration>
  <AllowEmptyReferer>true</AllowEmptyReferer>
  <AllowTruncateQueryString>true</AllowTruncateQueryString>
  <TruncatePath>false</TruncatePath>
  <RefererList>
    <Referer>https://test3.aition.xin/</Referer>
    <Referer>https://servicewechat.com/</Referer>
  </RefererList>
  <RefererBlacklist/>
</RefererConfiguration>
```

#### 档位 H-StrictApp（收紧终态，**仅在黑盒/日志证明裸根 `https://servicewechat.com/` 从不出现后切换**）

- 白名单只放 `test3` 后台与**本小程序 AppID** 目录：
  - 当 `AllowEmptyReferer=true` 时，空 Referer（含默认 `wx.previewImage`）仍可访问，带本 AppID 的标准 Referer 可访问，**其他 AppID 的非空 Referer 也会被 403**。
- 风险：若任何 `<image>`/`<rich-text>` 真机路径实际发非空裸根 `https://servicewechat.com/`，切到此档该路径会立即 403。因此必须在 H-Base 跑过真机矩阵且黑盒/采样未观察到裸根后才能升到此档。
- 若运维需要在阿里云 OSS 控制台网页里直接预览图片且遇到 403，可临时加 `<Referer>https://oss.console.aliyun.com/</Referer>`（若实际预览 Referer 来自其他 `*.console.aliyun.com` 子域，按实测值精确添加，不用宽泛通配）。

```xml
<?xml version="1.0" encoding="UTF-8"?>
<RefererConfiguration>
  <AllowEmptyReferer>true</AllowEmptyReferer>
  <AllowTruncateQueryString>true</AllowTruncateQueryString>
  <TruncatePath>false</TruncatePath>
  <RefererList>
    <Referer>https://test3.aition.xin/</Referer>
    <Referer>https://servicewechat.com/__WECHAT_APPID__/</Referer>
  </RefererList>
  <RefererBlacklist/>
</RefererConfiguration>
```

> 控制台对应位置：Bucket `rust-b2c-hope-1227` → 数据安全 → 防盗链 → 启用防盗链；白名单逐行填上述 `<Referer>` 内容；空 Referer 选“允许”；截断 QueryString 选“是”；截断 Path 对应参数保持 `false`（若控制台无该开关，用带管理员权限的 API `PutBucketReferer` 提交完整 XML，提交后立即 `GetBucketReferer` 回读 diff）。

### 2.5 小程序 Referer 实测方法（无 SLS 也能精确判别）与热度监控

#### 方法 1：不依赖日志服务的黑盒判别法（推荐，窗口内分钟级受控测试）

原理：OSS 先判“Referer 是否为空”，再判白名单。因此用**同一个非敏感专用测试对象** `probe/<128bit随机>.txt.png`（内容为普通测试 PNG，测完由授权人删除）在不同防盗链参数下的通过/拒绝结果，可反推客户端 Referer 类型，无需开通任何日志服务。

操作窗口选择：在**客户端正式 URL 尚未切直链**的阶段 A2 执行（真实用户仍在用 `/oss-file/` 代理，直链测试 URL 只有测试人员访问）。若担心测试窗口对桶内其他已知直链的影响，先向负责人报备窗口并预置恢复原 XML 命令；原 XML 为未开启防盗链时，恢复为 `<RefererConfiguration><AllowEmptyReferer>true</AllowEmptyReferer><RefererList/></RefererConfiguration>`。

对每个客户端场景（iOS `<image>`、Android `<image>`、`rich-text` 图、`wx.previewImage` 默认参数、`wx.previewImage referrerPolicy:origin`、`wx.downloadFile`、开发者工具 `<image>`），用一次性测试页/远程调试加载 `KEY`（URL 加一次性缓存穿透 query `&probe=1` 不影响防盗链匹配，避免客户端命中本地缓存），依次记录 HTTP 状态：

| 步骤 | 临时防盗链设置 | 若返回 200（含图片加载成功） | 若返回 403 |
|---|---|---|---|
| T1 | 白名单仅 `https://test3.aition.xin/`，`AllowEmptyReferer=true` | 说明 Referer 为**空**或已被 `test3` 前缀覆盖（小程序里通常就是空） | 说明 Referer **非空且不属于 test3** |
| T2 | 同上，仅把 `AllowEmptyReferer` 改为 `false` | T1 200 时 T2 也 200 → 非空且命中 test3；T1 200 而 **T2 变 403** → 确证 Referer 为**空** | 结合 T1：T1 也 403 则与空无关，确证为非空 Referer |
| T3 | 恢复 `AllowEmptyReferer=true`，白名单为 `https://test3.aition.xin/` + `https://servicewechat.com/`（裸根） | 若 T1 为 403 而此处变 200 → 非空 Referer 属于 `servicewechat.com` | 仍 403 → Referer 是其他来源或自定义值，需抓包 |
| T4 | 在 T3 基础上把 `https://servicewechat.com/` 换成 `https://servicewechat.com/__WECHAT_APPID__/` | 200 → Referer 精确属于**本 AppID** 目录（可进 H-StrictApp） | 403 → 属于裸根或其他 AppID（**必须保留 H-Base 裸根规则或调整客户端**） |

每次改完临时配置后立即用 `curl` 做对照校准（不带 Referer 与 `-H 'Referer: https://evil.invalid/'`），确认测试本身配置已生效，再读真机结果。测完恢复选定正式配置并删除专用测试对象（删除用管理凭证，不用匿名请求）。

#### 方法 2：已开通且已获授权的 OSS 实时日志（如未开通，不得为方案擅自开通）

- 先只读确认桶是否已开通实时日志查询；未开通时，开通会自动创建 SLS Project/Logstore 并涉及 SLS 授权与潜在计费，**必须负责人单独批准费用与资源后才可开通**（官方计费规则见 §7.2）。绝不能在未批准情况下开通付费/计费资源。
- 若已开通，在 OSS 控制台「日志管理 → 实时查询」查看（日志约 3 分钟内推送；`referer` 字段名以实际 Logstore 索引为准）：

```sql
* and __topic__: oss_access_log and bucket: rust-b2c-hope-1227 and operation: GetObject
| select referer, http_status, count(*) as cnt, sum(content_length_out) as bytes_out
  group by referer, http_status order by cnt desc limit 100
```

> 字段名 `http_status`、`content_length_out` 在不同版本 OSS 日志字段映射中可能有差异，执行时以控制台「日志字段详情」自动补全字段为准；若聚合报错，先用 `select * limit 10` 核对真实字段名再改查询，不盲目重试大查询。

#### 热度与异常监控（开与不开 SLS 两套口径）

| 监控目标 | 数据源（未开 SLS 时优先用免费/已开通能力） | 建议告警/停止线（数值在发布单由负责人确认） |
|---|---|---|
| 图片流量热度与外网流出激增 | 云监控 OSS `NetworkOut`、桶级 GetObject 次数；阿里云费用中心预算告警 | 滚动 1 小时外网流出流量 > 前 7 天同小时基线的 **3 倍** 且持续采样窗口（建议 15 分钟），或达到预算阈值（建议 50%/80%/100% 分档通知）→ 暂停放量；触发 100% 紧急阈值或伴随异常扫描时回滚 |
| 防盗链是否误伤 | OSS 4xx 请求量与比例（云监控）、客户端 `<image bind:error>` 采样日志/业务监控、后台 XHR 图片加载错误 | 任一白名单内真机场景出现 `0003-00000503`/`0003-00000501` **1 例可复现即停止放量**；全桶 403 占比较基线上升 >1 个百分点且非主动测试产生 → 排查或回滚防盗链 |
| 枚举/爬取探测（识别随机 key 爆破） | 若已有日志：按来源 IP 聚合 404 `NoSuchKey` 数与 Top Referer；未开日志：看云监控 404/4xx 突增与总请求 QPS 突增（注：4xx 不计 OSS 流量与请求费，但高频扫描可能找到历史顺序 key） | 4xx 请求量较基线放大 5 倍以上且持续，或发现来源集中批量请求 `assets/YYYY/MM/` 相邻时间戳 → 评估临时拦截来源 IP（Bucket Policy IP Deny 需精确范围且不伤 NAT 用户，慎重）或回滚私有 |
| 图片处理费用异常 | 云监控图片处理相关计量 + 账单 `ProcessImgSize`（按小时出账）与数据处理免费额度使用进度 | 超出负责人设定处理量上限或免费额度消耗速度异常 → 立即关闭缩略图参数开关（阶段 B 独立回滚） |

### 2.6 防盗链替代/补充方案对比（负责人可理解的取舍）

| 组合 | 用户体验影响 | 成本影响（定性，具体公式见 §7.2） | 防盗刷能力 | 结论 |
|---|---|---|---|---|
| **推荐：128-bit 随机新 key + `AllowEmptyReferer=true` + 分档白名单（先 H-Base 后评估 H-StrictApp）+ 热度/预算监控 + 代理过渡** | 所有正常端（含空 Referer）可用；非白名单非空 Referer 的网页被 403 | OSS NetworkOut 与 GET 按实际 2xx/3xx 发生；防盗链把普通外链盗链转成 403（4xx 不计流量与请求费） | **中低**：挡普通网页默认盗链，挡不住 `no-referrer`/curl/转发链接；随机 key 挡猜测 | **推荐作为方案 C 基线** |
| 先只开公共读，防盗链维持变更前快照（如原本未开则不启用）24h/观察期后再开 | 误伤概率最低，先把直链跑通 | 观察窗口内无 Referer 过滤，盗链不产生 403 拦截 | 低（纯靠 key 与监控） | 若负责人对首次变更风险极敏感，可选此更保守两步走 |
| `AllowEmptyReferer=false` 严格模式 | **严重误伤**：默认 `wx.previewImage`、空 Referer `<image>`、直接打开/书签/分享、无 Referer curl 全 403 | 空 Referer 盗刷被拦，但正常用户也大面积破图 | 对“非空非白名单+空”都拦，但 Referer 仍可伪造 | **不推荐**用于当前小程序商城；除非业务显式接受上述功能全部失效并改客户端 `referrerPolicy` 后全量真机通过 |
| 长期替代：私有桶 + CDN/ESA 私有回源 + URL 鉴权（TypeA/B/C 时间戳签名） | 图片走 CDN 边缘节点不经过 ECS；需签名 URL，链接有时效 | 引入 CDN 流量与回源/HTTPS 请求等费用项，账单结构改变（需单独测算）；防盗刷强，且源站私有不被直连 | **高** | 强防盗刷/防费用的长期正道；但签名 URL 不宜直接持久化到 `asset.url`，需签名分发服务/边缘逻辑，超出本次方案 C 范围，不混入本次执行 |

---

## 3. 回滚方案：改回私有读的完整步骤、验证方法与影响面

### 3.1 回滚原则与角色分工

**四条铁律**：
1. **常规回滚（非安全泄露）必须先切回 URL 出口并验证 `/oss-file/` 可读，最后才把桶 ACL 改回 `private`。** 如果先把桶改私有，所有已落库/已下发到客户端的 OSS 直链会立即 403（`0003-00000001`），人为制造一次全站破图。
2. **绝不通过重跑 `deploy.sh` 回滚**。它“不修改桶 ACL”（脚本明示），却会重写 env、渲染 Caddy 托管块、切换应用版本并执行迁移，风险远大于收益。回滚只改三项：OSS 权限/防盗链/策略状态、`shop-api` 的 URL 出口配置（或回退本次应用小版本）、必要时的精确 URL 数据恢复。
3. **Caddy `/oss-file/` 代理在整个切换和回滚过程中保持原样运行，不重启 Caddy、不改它的文件、不删 OSS 对象。** 这样历史 `/oss-file/` 链接始终有兜底。若 H1/C-2 随本次应用版本回退，回退应用时确保 `/oss-file/` 代理仍然可达。
4. **区分常规回滚与安全紧急回滚**：常规回滚保业务连续；安全紧急回滚先立即断公共读止血，接受直链短暂 403，同时牢记仅改桶私有不会封掉 `/oss-file/` 代理链接（见 F2）。

**角色（执行前在执行单填真实姓名并获确认）**：
- 回滚决策/批准人：负责人 / 团队助理（CTO）。
- 回滚执行人：当班 SRE（双人核对桶名与环境）。
- 回滚复核与业务验收人：质量负责人（复核技术证据）+ 产品/运营指定验收人（确认核心页面）。
- 紧急止血预授权（请负责人明确勾选“批准/不批准”）：若批准，当桶内非公开数据正被匿名直链批量读取等 P0 泄露发生时，当班 SRE 可先将 Bucket ACL 改为 `private` 止血，并立即上报负责人；未批准则 SRE 立即电话/IM 请示，按负责人即时指令执行。

### 3.2 回滚触发条件（满足任一即进入回滚）

- 触发 §7.5 任一硬性停止线且无法在当次窗口内通过小修正消除（例如非白名单配置正确但仍持续误伤真机、代理链接异常、图片处理参数导致费用激增、发现非公开对象可被匿名直链读取）。
- 后台上传/complete 失败连续发生且与本次 OSS/URL 变更相关（例如误改 `OSS_ENDPOINT`、防盗链/策略拦截签名 URL、CORS 被改动）。
- 核心页面破图对比失败超阈值或负责人明确要求回滚。

### 3.3 常规回滚完整步骤（R1–R9，目标：改回私有读且不丢可用性）

**前置准备**：通知后台运营在回滚操作期间暂停商品保存、装修发布、Logo/分类图片修改（减少回滚途中产生新直链引用）；准备管理凭证的 OSS 操作通道（控制台或已授权 CLI，核对 `ossutil version` 与 `ossutil api <cmd> --help` 参数格式）和 ECS `shop-api` 配置修改权限。

#### R1：保存回滚前现场状态（审计留档）
导出并记录当前 `GetBucketAcl`、`GetBucketPolicy`、`GetBucketReferer`、两级 Block Public Access、`/etc/hope/shop-api.env` 非敏感三项、当前应用镜像/二进制 SHA256 与运行配置开关值。记录回滚开始时间戳（北京时间，精确到秒）。

#### R2：确认 `/oss-file/` 代理配置未被改动且可用（桶仍处于公共读）
- 核对 R1 读取的 Caddy 配置 SHA256 与 §1.5 变更前快照一致（若有人动过 Caddy，先恢复到变更前备份，`caddy validate --config <文件>` 通过后 `systemctl reload caddy`，**不要 restart 整个 Caddy 造成连接闪断**，reload 失败立即还原并排查）。
- 用**与变更前私有状态完全相同的请求**测试 30 个抽样 `/oss-file/{key}`（覆盖 Logo、商品主图、轮播、分类、详情图、头像），确认全部 200 且字节 SHA256 与 OSS 对象一致。
- **关于“代理对私有桶回源鉴权”的验证闭环**：
  - 当前（2026-12-29 实测）在桶 ACL 私有时 `/oss-file/` 返回 200 而 OSS 直连 403，已证明代理在私有桶下具备取数能力；且本次全程不改代理鉴权配置，此能力不会因切直链丢失。
  - 但注意：桶处于 `public-read` 时，任何不签名的普通反代也会返回 200，可能掩盖代理鉴权故障。因此 R8 把桶改回 `private` 之后**必须立即重跑同一批 30 个 `/oss-file/` 抽样请求**；若有任何非 200，立即按 R9 回退动作处置（非安全原因回滚时先把 ACL 临时恢复 `public-read` 恢复图片可用，再修代理，修好后重新走回滚）。

#### R3：把 `shop-api` 下发 URL 切回代理基址（桶仍公共读，客户端无感）
- 若采用 **H1 读时映射（推荐）**：
  1. 将 `OSS_PUBLIC_BASE_URL` 恢复为变更前快照中的原值（推断为 `https://test3.aition.xin/oss-file`，**必须以 `/etc/hope/shop-api.env` 的变更前备份精确值为准**，去掉末尾多余 `/` 后保存；若快照原值带尾斜杠，先核对 `public_url` 拼接逻辑 `trim_end_matches('/')` 兼容）。
  2. 将出口读时映射总开关设为关闭（回代理语义），按比例/白名单直接置 0%/关闭。
  3. 若本次切换还依赖新部署的后端代码且决定连应用版本一起回退：按既有应用回滚流程切回变更前已验证制品（记录上一版本 SHA256）。本方案**不包含任何数据库结构 DDL 迁移**，因此回退代码不应涉及数据库降级；若实际发布夹带了其他需求迁移，必须先停下单独确认兼容性，不得执行破坏性数据库回滚。
  4. 按现有运行方式重启 `shop-api`（修改 `/etc/hope/shop-api.env` 后需重启进程使 env 生效；先 `systemctl cat shop-api` 确认 EnvironmentFile 与启动用户，再 `systemctl restart shop-api`）。重启后立即查 `/healthz` 返回 200 且 `"db":"up"`。

- 若采用的是 **H2（直接改过 DB 中 `asset.url` 或业务快照列，不推荐方式）**：
  - 优先使用切换前导出的 **`id/主键 → 原 url` 精确备份表**按主键逐行恢复原值（不要依赖泛匹配盲目替换）。
  - 若只做过纯字符串前缀映射且有 100% dry-run 证明无碰撞，才可做精确反向映射：仅把 `https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com/`（或本次配置的图片自定义域名基址）**开头**的 URL 替换回 `<原代理基址>/`；JSONB 数组（如 `product.image_urls`）用 JSONB 元素逐个映射函数处理，不直接对整列 JSON 文本做不可控替换；带 `WHERE` 精确限定本桶前缀并先 SELECT 核对行数等于 dry-run 预期。
  - 注意乐观锁与草稿覆盖风险：`product` 有 `version` 乐观锁，直接 SQL 改值若递增 `version` 会导致正在编辑的后台用户提交报冲突，不递增则可能随后被旧编辑页覆盖。因此回滚窗口的“暂停后台写操作”必须真实生效。

#### R4：验证所有下发 URL 已回到代理（桶仍公共读）
请求并解析以下接口（递归检查所有图片 URL 字段与 HTML `src`）：
- `/api/shop`、`/mp/categories`、`/mp/products`（及抽样详情页接口）、`/api/nav`、`/api/popup-ad`、已发布装修页接口、后台素材列表/选择器接口（带后台测试账号认证）。
- 预期：本桶图片 URL 均指向 `<原代理基址>/...`，不再含 `https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com/`；若业务明确保留的个别外部/自定义 URL 存在，列入白名单逐项核对。
- 对每个抽样 URL 实际发起 GET：全部 200，图片可解码。
- 若后端有 Redis/缓存：使用应用自身的缓存失效机制或依靠刚完成的进程重启清理进程内缓存；**严禁执行 Redis `FLUSHALL` / `FLUSHDB`**（会误伤会话、限流与订单幂等键）。

#### R5：恢复 Bucket Policy 与 Block Public Access（在 ACL 仍为公共或 Policy 受控状态下，注意先后顺序）
分方式处理：
- **若本次用的是方式 P（Bucket Policy 公开前缀，ACL 一直 `private`）**：
  - 此时 R3/R4 已把所有下发切回代理，直接恢复原 Bucket Policy：原无 Policy 则 `DeleteBucketPolicy`；原有 Policy 则用快照原 JSON `PutBucketPolicy` 完整恢复。桶 ACL 本来就是 `private`，恢复后匿名直链立即 403。然后跳到 R7 核对防盗链与 Block Public Access，跳过 R6 的“改 ACL”步骤（只需复核 ACL 仍为 `private`）。
- **若本次用的是方式 A（ACL=`public-read`）**：
  - 若本次新建/合并过公共 Bucket Policy，先用快照原 Bucket Policy 恢复（原无则删本次新增的公共 Allow，保留/恢复原策略）。
  - **此时不要先开 Block Public Access 或动其他无关项，直接进入 R6 把 ACL 改回 `private`**（先落 ACL 私有，再做锁，防止公共策略复活）。

#### R6：把 Bucket ACL 改回 `private`
- 控制台路径（推荐人工双人核对执行）：OSS 控制台 → Bucket 列表 → **`rust-b2c-hope-1227`** → 权限控制 → 读写权限 → 设置 → **私有（private）** → 保存。
- 或用已授权管理凭证调用 API `PutBucketAcl`（参数 `x-oss-acl: private`，使用 `ossutil` 时先以现场 `ossutil version` 对应官方命令 `--help` 核对参数名，不在未核实版本的情况下硬抄 flag）。
- 保存后立即 `GetBucketAcl` 确认返回 `<AccessControlList><Grant>private</Grant></AccessControlList>`（或 SDK 对应 `private`）。

#### R7：恢复防盗链与桶级 Block Public Access 到变更前快照
1. **防盗链（`PutBucketReferer`）**：
   - 提交 §1.5 备份的完整 `RefererConfiguration` XML（含 `AllowEmptyReferer`、`AllowTruncateQueryString`、`TruncatePath`、全部 `RefererList` 与 `RefererBlacklist`）。
   - 若变更前未开启防盗链/配置为空，以快照原样恢复（或恢复默认 `<RefererConfiguration><AllowEmptyReferer>true</AllowEmptyReferer><RefererList/></RefererConfiguration>`，以执行单记录的快照为准）。
   - 执行后 `GetBucketReferer` 与快照做规范化 XML diff，结果必须为 **0 差异**。注意：桶私有后即使 Referer 配置为默认宽松，匿名直链仍因私有 ACL 403，防盗链只在将来重新开放公共读时影响匿名访问；保留与快照一致的 Referer 是为了回滚状态可预测。
2. **桶级 Block Public Access**：
   - 若变更前桶级 Block Public Access 为**开启**（本次临时关过）：在 R5/R6 已确认 ACL=`private` 且无公共 Bucket Policy 后，重新开启桶级 Block Public Access，并用 `GetBucketPublicAccessBlock` 确认 `true`。
   - 若变更前为**关闭**：保持关闭（不要为了“更安全”擅自改成与快照不同的状态，变更状态偏离审计快照同样需要负责人批准）。
   - **账号全局 Block Public Access** 本次全程未动；只读核对与快照一致，若发现变化立即停止上报（可能有人在外部改动共享设置，不能盲目覆盖）。

#### R8：改回私有后的立即验证（5 分钟内连续完成）
1. 匿名 OSS 直链 GET 抽样 10 个 key（含已知 Logo、新上传随机 key、历史 key）：不带 Referer 和**带白名单 Referer `https://test3.aition.xin/`** 各测一次 → **必须全部 403**，XML 中 `EC=0003-00000001` / Message 为 BucketAcl 权限拒绝（证明连白名单 Referer 也救不了匿名私有访问）。
2. 匿名 `GET /?list-type=2`、匿名 PUT 探针、匿名 DELETE 不存在探针 → **全部 403**。
3. 重跑 R2 的 30 个 `/oss-file/` 代理 URL（不带 Referer、admin Referer、servicewechat Referer）→ **全部 200**，抽样 sha256 与原对象一致。若出现非 200，立即按 R9 处理。
4. 后台执行一次**全新上传闭环**（新票据 → PostObject 直传 → complete → 素材列表显示）：
   - 确认服务端 `head_object`/`read_prefix` 正常；
   - 确认落库 `asset.url` 以 `<原代理基址>/` 开头（而不是 `aliyuncs.com` 直链，否则回私有后这张图自己就会 403）；
   - 确认该新 URL 在后台 `<img>` 预览 200。
5. 核心链路冒烟：`/healthz`、PC 后台登录与商品列表/详情编辑打开、装修预览、分类列表、`/api/shop`、小程序首页/商品详情加载（真机或体验版非调试模式）。

#### R9：回滚验证失败时的二次止损闭环
- 若 R8.3 发现 `/oss-file/` 代理在桶私有下取数失败（例如代理配置被人改过、上游鉴权失效），且当前回滚原因是**非安全泄露类**（只是方案 C 效果不好或误伤）：
  1. 立即将 Bucket ACL 临时改回 `public-read` 恢复全部图片显示（这属于已批准的回滚预案内止损回退），同时保持 R3 已切回的 `/oss-file/` URL 不变（这样 URL 走代理，不受影响；若有残留直链也能暂时打开）。
  2. 暂停排障对外影响，定位代理为何在私有桶取不到数（对照 R1 的 Caddy 快照、上游 Endpoint 与签名逻辑），修复后经私有态代理验证通过再重走 R5–R8。
  - 若当前回滚原因是**安全泄露 P0**：不得为恢复图片而把 ACL 改回公共读！应保持私有止血，立即启用应急预案（如临时限制 `/oss-file/` 仅白名单来源或紧急切换签名链接，须按已批准安全预案由负责人下令执行）。

### 3.4 安全紧急回滚步骤（桶泄露/恶意爬取/费用攻击，先止血后修 URL）

适用：发现非公开对象被匿名读取、匿名 List/写权限意外开放、或外部流量盗刷导致费用快速上升，业务连续性让位于安全止损。

- **E1（立即止血）**：在已获负责人紧急指令（或获批了 §3.1 的 P0 止血预授权）的前提下，**立即将 `rust-b2c-hope-1227` 的 Bucket ACL 设为 `private`**。同时删除/恢复本次新增的公共 Bucket Policy Allow（若它能让特定前缀继续匿名读，必须一并恢复原策略或删除公共 Statement，不能只改 ACL 留着一个公共 Policy）。
- **E2（可选第二道锁，防误操作复活）**：若桶级 Block Public Access 原为开启，立即重新开启桶级 Block Public Access。注意：**不要只开 Block 而不改 ACL=`private` 就以为永久回滚完成**——官方说明关闭 Block 后已有公共 ACL 会恢复生效；若后续有人为别的目的关闭该 Block，残留的 `public-read` ACL 会复活。所以 E1 改 ACL 是必做项，Block 只是加固。
- **E3（关闭 Referer 放行带来的误读，非必改项）**：桶私有后匿名直链已 403。防盗链是否立即恢复原快照按负责人指令执行（默认按快照恢复，避免留下非预期白名单）。
- **E4（处理代理这条独立公开通道，极易遗漏！）**：桶私有后 `https://test3.aition.xin/oss-file/{key}` 若仍匿名可读，则**任何已经外泄的 `/oss-file/` URL 依然公开有效**（F2）。若本次安全事件的诉求是阻断某个已泄露文件或全量未授权公网访问：
  - 仅对特定泄露对象：另行获负责人批准后**物理删除/覆盖该对象或更换其公开 key 并撤销引用**（对正在使用它的页面先换图或下架），并清理 CDN/客户端缓存残留；
  - 对整个代理匿名通道：需负责人单独批准临时在 `/oss-file/` 前加来源/鉴权限制（如仅允许特定后端内网签名请求、临时加 Referer 校验、或限时回源签名 URL 改造）。**不要在没有新方案验证的情况下直接删除 `/oss-file/` 路由**——那会瞬间打挂所有仍在使用代理 URL 的客户端，把安全事件升级成全网破图。
- **E5（随后做 URL 修复）**：在保持桶 `private` 的前提下，立即执行常规回滚的 **R3 → R4 → R7（与快照核对）**（跳过 R5/R6 中重复关闭公共读的动作，直接核对 ACL=`private` 和 Policy 非公共），把所有下发 URL 切回 `/oss-file/`，消除客户端内存中新直链持续报 403 的现象。
- **E6（紧急回滚后验证）**：执行 §3.3 R8 的全部验证（含白名单 Referer 下直链仍 403、代理抽样 200、新上传落代理 URL 并可读），另加安全复测：确认泄露样本 URL（直链）返回 403，对 E4 处理过的具体泄露对象确认原直链与原代理链接均不再能取到该内容（若代理已按批准方案限制则返回 403/404，若对象已删除则 OSS 侧 404/403）。记录泄露窗口起止时间、影响对象清单、实际恢复时间与残余风险。

### 3.5 回滚验证汇总表（逐项打勾留证据）

| 编号 | 验证项 | 通过标准 | 证据留存 |
|---|---|---|---|
| RB-V1 | Bucket ACL 与 Policy | `GetBucketAcl` = `private`；`GetBucketPolicy` 与变更前快照一致（或空） | 原始返回文件 + 时间戳 |
| RB-V2 | 匿名直链拒绝（含白名单 Referer） | 抽样直链在无 Referer、空 Referer、`https://test3.aition.xin/`、AppID Referer 下均 **403**，`EC=0003-00000001`（ACL 拒绝） | `curl -w` 状态码 + XML 摘要 |
| RB-V3 | 匿名列举/写/删拒绝 | `GET /?list-type=2`、PUT 探针、DELETE 不存在探针、PUT `?acl` 均 **403** | 状态码日志 |
| RB-V4 | 防盗链/Block 快照一致 | `GetBucketReferer` 与快照 diff=0；桶级与账号级 Block Public Access 与快照一致 | 规范化 XML diff 结果 |
| RB-V5 | 代理链接完整可读 | 30 个抽样 `/oss-file/` URL 全部 200，下载字节 sha256 与变更前/OSS 原对象一致 | 抽样对照表 |
| RB-V6 | 新上传回落到私有兼容路径 | 新票据上传成功、complete 200、`asset.url` 为代理基址且打开 200；直连 OSS key 匿名 403 | 后台操作截图 + DB 该行非敏感字段核对 |
| RB-V7 | 客户端核心链路 | 后台强制刷新后商品/装修/分类/Logo 正常；小程序删除重进或下拉刷新后核心图片正常 | iOS/Android 真机截图或录屏 |

### 3.6 回滚影响面（负责人必须提前知悉）

| 对象/群体 | 常规回滚（先切 URL 后改私有）影响 | 安全紧急回滚（先改私有止血）影响 |
|---|---|---|
| 历史 `/oss-file/` 旧链接 | **不失效、仍可用**，字节仍经 ECS（这正是现状） | **不失效**（除非 E4 单独处置了代理或该对象） |
| 切换期间新上传、已落库为直链的 `asset.url` | R3/R4 若用 H1 无需改库即可映射回代理；若用 H2 按备份恢复，切换期间新产生的直链记录需精确替换/按备份处理后才能关私有 | 在 E5 完成前，这些直链匿名访问 **403**；E5 切回后新请求恢复走代理 |
| 已保存/已发布的直链快照（商品主图/轮播、Logo、页面快照） | H1 下出口映射关闭即回代理；H2 若未完整恢复快照列，残留直链在关私有后会 **403** | 同左，E5 修复前可能破图 |
| 已打开但未刷新的后台页面、小程序页面内存中的旧 JSON | 仍持有直链 URL；关私有后对这些内存 URL 发起的新图片请求会 **403**，刷新页面/重进/下拉刷新重新拉接口后恢复 | 影响窗口更长，直到用户刷新或重新拉取接口 |
| 浏览器/微信 HTTP 图片缓存 | `/oss-file/` 响应原带 `max-age=86400`，命中缓存的旧代理图不受影响；直链缓存命中期内不重复请求，过期或新 URL 才回源 | 同左；不得把“部分用户看着正常”当成回滚无问题，必须清缓存/无缓存复测 |
| 外部已分享的 OSS 直链 | 改私有后匿名访问全部 **403**（符合回私有预期） | 立即 **403**（止血目的） |
| 外部已分享的 `/oss-file/` 链接 | **仍可访问**（代理本身匿名可读） | 仍可访问，除非执行 E4 |
| 后端 SDK 上传/校验/清理、支付/下单等核心交易 | 使用签名 Header 访问 OSS 不受影响；只要 `OSS_ENDPOINT` 与 AK 未动，核心后端不受影响。`shop-api` 单次重启期间短暂连接排空/重试，健康检查通过即恢复 | 同左 |
| 费用与带宽 | 流量逐步回到 ECS：ECS 公网出带宽回升（若固定带宽包月，账单不变但 3Mbps 拥塞风险恢复）；OSS 直链 NetworkOut/GetRequest 随直链 403/停止而停止增长（4xx 不计流量/请求费） | OSS 直链流出立即被 403 切断（403 不计 OSS 外网流出流量费与请求费）；若代理仍在公网回源，流量成本结构回到代理模式 |

**恢复确认口径**：回滚完成后由 SRE 汇总时间线（触发时刻、各步骤完成时刻、桶私有生效时刻、全链路验证通过时刻）与实测恢复用时（`验证通过时刻 - 开始回滚时刻`），附快照 diff、抽样哈希比对、真机截图和剩余风险，提交团队助理（CTO）与质量负责人复核。仅有备份文件不等于验证过恢复，**必须在正式放量前实际演练过一次 R1–R8 并记录实测恢复用时**（建议放在阶段 A1 开启公共读并用测试 URL 验证后的低峰窗口演练：开公共读 → 小流量测试 URL → 完整回滚私有 → 验证 → 再按窗口批准开启）。演练结果未通过不得进入正式放量。

---

## 4. 小程序合法域名清单（微信后台）

### 4.1 `downloadFile` 合法域名清单

路径：微信公众平台 → 管理/开发管理 → 开发设置 → 服务器域名 → `downloadFile` 合法域名。

| 序号 | 域名（配置时填完整 `https://` 源，不带路径） | 用途 | 是否需 HTTPS | 是否需 ICP 备案及当前核验状态 | 当前代码是否已用到 |
|---|---|---|---|---|---|
| D1（**主项，必配**） | **`https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`** | `wx.downloadFile` 直接下载 OSS 原图/缩略图到本地临时文件；同时覆盖未来调用 `wx.getImageInfo` 读取网络图尺寸（官方明确“网络图片需先配置 download 域名”）及基于本地下载图的处理 | **必须 HTTPS**（仅支持 `https` 协议；OSS 默认域名由阿里云提供有效证书，仍须真机验证证书链） | 微信官方要求“域名必须经过 ICP 备案”且“不支持配置父域名”。`aliyuncs.com` 主域为阿里云备案域，但**该三级子域能否直接添加成功以微信公众平台实时校验为准**（第三方共享云域名策略可能调整；本次未登录负责人小程序后台，标为**未实测**）。若被拒，走 §4.4 自有已备案子域方案 | 当前 `miniprogram/src` **未调用** `wx.downloadFile` / `wx.getImageInfo`（已全仓 grep 核实）；属直链下载能力与后续保存/画布/图片信息能力的必备前置配置 |
| D2（过渡兼容项，按实际下载逻辑选配） | `https://test3.aition.xin` | 若测试探针页或未来功能在过渡期对旧 `/oss-file/` URL 调用 `wx.downloadFile`，需要它。注意 `request` 合法域名和 `downloadFile` 合法域名是**两个独立列表**，配过 `request` 不代表 `downloadFile` 自动放行 | 必须 HTTPS（test3 证书已实测握手与访问正常） | `aition.xin` 主体 ICP 备案状态未在本次向工信部独立查询核实，添加时以微信后台校验结果为准；若 `request` 里已有该域名则说明微信后台至少已接受过该域名，但仍以本次保存校验为准 | 当前代码未调用 `wx.downloadFile`；若过渡期无 API 下载旧链接需求可不加，减少域名面 |
| D3（备选自有图片域名，**仅当 D1 被微信备案校验拒绝或负责人决定用自有域名时替换/并列**） | `<自有已备案图片子域名>`，例如规划中的 `https://img-test3.aition.xin`（**该名称仅为格式示例，本次未注册解析、未绑定 OSS、未配证书，严禁当作现成域名配置**） | 自有域名绑定 OSS 后的直链下载与展示 | 必须 HTTPS，且**必须在 OSS 自定义域名配置里上传/托管覆盖该子域的有效证书**（只做 DNS CNAME 不配 OSS 证书会导致 HTTPS 握手失败） | 必须已完成 ICP 备案的子域（父域备案且子域可备案解析按微信校验规则执行）；新备案域名可能需等待数据同步（微信文档提示新备案域名需满足后台校验时效，以实际提示为准） | 取决于 `OSS_PUBLIC_BASE_URL` 是否切到该域名；若使用自定义域名，客户端所有图片直链与缩略图都走该域名，D1 可保留过渡或按验证后下线 |

### 4.2 不是 `downloadFile`、但方案 C 上线必须一起核对的微信域名（配错位置会白配）

| 配置类别 | 应包含的精确域名 | 用途与代码依据 | 关键注意 |
|---|---|---|---|
| **`uploadFile` 合法域名**（与 downloadFile 分开） | **`https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`**（或实际 `ticket.upload_url` 的源） | 小程序头像**直传 OSS**：后端 `POST /mp/me/avatar-ticket` 签发 `upload_url`，前端 `miniprogram/src/api/user.ts:125-129` 直接调用 `wx.uploadFile({ url: ticket.upload_url, filePath, name:'file', formData: ticket.headers })` 发到 OSS。若 `uploadFile` 域名没加该 OSS 域名，正式版/非调试真机的头像直传会被微信拦截（开发工具勾了“不校验合法域名”时会假通过！） | `upload_url` 由 **`OSS_ENDPOINT`** 拼接（`oss.rs:176-186`），**不受 `OSS_PUBLIC_BASE_URL` 影响**。因此即使把图片展示切到自定义 CDN/图片域名，`uploadFile` 域名仍要按实际 `ticket.upload_url` 的 host 配置。在真机关闭域名校验豁免后实测一次头像上传 |
| `request` 合法域名 | `https://test3.aition.xin`（现有后端 API） | 小程序所有 `wx.request` 调后端接口（`miniprogram` 构建变量 `MINIPROGRAM_API_BASE_URL`） | 本次不改后端 API 域名；只核对原配置不被误删 |

**不需要也不建议配置的地方**：
- **业务域名（web-view 业务域名）**：`<image>` 展示图片、`wx.downloadFile`/`wx.uploadFile` 都不使用 web-view 业务域名；不要把 OSS 域名加到业务域名里（业务域名校验还要求在校验文件放置到根目录，无意义地扩大暴露面）。
- `<image>` 组件与 `wx.downloadFile` 的域名校验关系：微信官方「网络」文档将服务器域名强制约束列在 `wx.request`、`wx.uploadFile`、`wx.downloadFile`、`wx.connectSocket` 等**网络 API**上，`wx.getImageInfo` 文档也单独注明网络图需先配 download 域名；日常 `<image src="https://...">` 组件展示网络图并不按 `wx.downloadFile` 校验。因此**只配 downloadFile 不代表 `<image>` 才会显示，不配 downloadFile 也不应导致 `<image>` 必然不显示**——但真机上必须在关闭“不校验合法域名”的情况下同时验证 `<image>`、`<rich-text>`、`wx.previewImage` 与真正的 `wx.downloadFile` 探针，避免把不同机制混为一谈。

### 4.3 微信后台配置的硬性规则（官方网络文档核实）

1. 只允许 `https://`（网络 API）或 `wss://`；不支持 IP（局域网调试特殊场景除外）或 `localhost`。
2. **不支持父域名通配**：不能填 `aliyuncs.com` 或 `*.aliyuncs.com` 来覆盖所有桶，必须填完整精确主机名 `rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`。
3. **端口陷阱**：配置时不带端口号（标准 443 写法），**请求 URL 里也绝不能显式写 `:443`**。微信官方明确：若配置为 `https://example.com`，请求 `https://example.com:443/...` 也会失败。同理配置项本身不要画蛇添足写成 `https://...:443` 导致不带端口 URL 失配。
4. 域名必须经过 ICP 备案；`api.weixin.qq.com` 禁止配置；服务器域名修改次数有限，务必先按 §4.1/§4.2 合并核对完整清单后一次性提交，具体剩余修改次数以微信后台页面提示为准。
5. 证书要求：证书在有效期内、系统信任根 CA、域名与证书匹配、证书链完整、非自签名，TLS 支持 1.2（微信官方提示 TLS 1.2 及以上，并注意旧机兼容要求）。
6. **域名缓存陷阱**：修改服务器域名后客户端可能缓存旧域名列表。真机回归时若刚保存完仍报 `url not in domain list`，**先在微信里删除该小程序（或退出体验版后重新扫码进入）再测**，并确认手机端未开启“开发调试模式”（调试模式会跳过域名校验，造成假通过/假失败判断偏差）。

### 4.4 若被迫使用自有备案图片子域名（仅当前置条件满足时启用）

- 前置：子域名 ICP 备案可用；DNS CNAME 到 `rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`（按 OSS 控制台绑定提示的精确 CNAME 目标）；在 OSS「传输管理/域名管理 → 绑定自定义域名」绑定并配置 HTTPS 证书（自动续期托管优先，避免证书到期无人续）。
- 配置联动：
  - `OSS_PUBLIC_BASE_URL` 改为 `https://<自有子域>`（`public_url` 拼接不受影响）；
  - `ticket.upload_url` 默认仍走 `OSS_ENDPOINT` 的 bucket 域名，**除非也改了 `OSS_ENDPOINT`**——不建议仅为自定义图片展示域名去改 `OSS_ENDPOINT`，保持上传与下载域名职责分离，微信后台 `uploadFile` 与 `downloadFile` 清单按 §4.1/§4.2 各填对应域名；
  - Referer 防盗链白名单校验的是**客户端来源页面 Referer**，不是图片自身 URL，所以图片换成自有域名**不需要**往 Referer 白名单里加图片域名本身；
  - CORS 校验的 `Origin` 也是发起请求的页面源（后台仍是 `https://test3.aition.xin`），不是图片自身域名，所以换图片域名不需要改 OSS CORS（除非后台页面 Origin 变了）。
- 回滚影响：若启用过自定义图片域名再回滚，需把 `OSS_PUBLIC_BASE_URL` 和 H1 直链基址一起切回目标值，并考虑自定义域名 DNS/CNAME TTL 对存量解析的影响（默认 OSS 官方域名直链方案无此项 DNS 风险，这也是本方案默认推荐官方域名直链的原因）。

---

## 5. 历史图片兼容：`/oss-file/` 代理链接切换与旧链接有效性

### 5.1 URL 映射关系（对象本身不动，key 不变）

- 现有代理链接：`https://test3.aition.xin/oss-file/{object_key}`
  例：`https://test3.aition.xin/oss-file/assets/2026/12/1798376921684-9.png`
- 切换后 OSS 直链：`https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com/{object_key}`
  例：`https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com/assets/2026/12/1798376921684-9.png`
- **核心结论**：切换只改变客户端访问对象用的入口域名与鉴权方式，**OSS 内的对象、key、字节内容完全不变**（不需要复制迁移 OSS 对象即可映射直链）。映射条件必须严格限定：
  1. 原 URL 为 `https://test3.aition.xin/oss-file/{key}`（以及预检明确识别并经负责人确认的旧绝对代理前缀；若发现 `http://test3.aition.xin/oss-file/` 存量 URL，映射时统一输出 `https` 直链）；
  2. 去前缀后的 `{key}` 非空、不以 `/` 开头、不含 `..` 路径段；只映射真实指向本桶对象的前缀；
  3. 已经是 `https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com/` 或其他外部域名的 URL **保持不变**（幂等映射，重复执行不会叠加）；
  4. 原 URL 若已带 query（如缓存参数或既有 `x-oss-process`），追加缩略图参数时按 `?`/`&` 规则拼接；本方案 `x-oss-process` 内部用 `/` 分隔操作，不含裸 `&`，放进 HTML 属性时无需引入新的 `&` 转义问题（若追加在原 query 后用 `&`，HTML 属性中按 HTML 规则写 `&amp;` 或交给框架转义）。

### 5.2 为什么改 env 不够：URL 在代码里的生成与存储真相

| 数据位置 | 代码事实（证据） | 改 `OSS_PUBLIC_BASE_URL` 并重启后会发生什么 |
|---|---|---|
| `OssGateway::public_url(object_key)` | 已配置 OSS 时取 `cfg.public_base_url`（去除末尾 `/`）拼 `/{key}`，未配 public_base_url 则用 `bucket_base`（`https://{bucket}.{endpoint_host}`），再拼 `/{key}`（`oss.rs:223-234`） | 所有**新调用 `public_url`** 的地方立刻使用新 base |
| `asset.url`（素材表）与后台素材列表、选择器、详情、`AssetInfo` | 上传 complete 时把 `oss.public_url(&object_key)` 存进 `asset.url`（`asset/service.rs:860,887`）；列表/选择器返回 `row.url`（`service.rs:1413`）；`resolve_assets_on` 直接 `SELECT id, url, ... FROM asset`（`service.rs:1758-1770`） | **存量素材的 `asset.url` 不会变**。后台打开旧素材列表/选择器仍看到 `/oss-file/`；即使新选一张“旧素材”，解析出来的 `AssetInfo.url` 仍是它的旧 `asset.url`（`/oss-file/`）！ |
| 新上传素材 | complete 时写入新 `public_url`（`service.rs:860`） | 切 env 后**新上传素材**的 `asset.url` 直接为直链（但其 key 要变随机仍必须靠 C-1 代码） |
| 商品 `main_image_url`、`image_urls` | 创建/更新商品时从 `carousel_resolved`/`main_resolved` 取 `img.url` 存快照（`catalog.rs:645-666`）；更新时若未传 `carousel` 则 `image_urls` 沿用 `before.image_urls`（`catalog.rs:858-860`）；小程序接口直接下发这两个字段（`product/mp.rs:243,346-347`） | 已保存商品继续下发旧 `/oss-file/`；**仅在后台“保存一下”商品但没重传轮播图，连 `image_urls` 都不会刷新**（主图若重新传了 asset 字段才会重解析） |
| 商品 `detail_html` 富文本 | 原样保存 `req.detail_html`（`catalog.rs:666`），小程序直接 `<rich-text nodes="{{product.detail_html}}">` 渲染（`miniprogram/src/pages/product/detail.wxml:83`） | 完全不受 env 或 `asset.url` 影响；除非 HTML 字符串中的 `src` 被替换，否则里面的 `<img>` 永远请求旧 URL |
| 店铺 `logo_url`、分类 `image_url` | Logo 更新资料时优先从素材解析快照 `info.url` 写入 `shop_profile.logo_url`，也允许传入经 `is_safe_image_url` 校验的手填 URL（`decoration/service.rs:2437-2446,2453-2454`），`/api/shop` 直接返回 `row.logo_url`（`decoration/service.rs:2318`）；分类保存时快照 `image_url`，小程序分类接口下发 `parent.image_url`/`child.image_url`（`product/mp.rs:35-43`）；线上实测 `logo_asset_id=9` 对应 `logo_url` 正是 `/oss-file/...` | 存量 `shop_profile.logo_url` 不变；只有重新保存 Logo 且底层 `asset.url` 已变时才刷新 |
| 装修页面（banner、image、richtext 的 `images[].url` / `extraImages`）与导航 | `enrich_asset_urls` 在 `prepare_blocks`（保存草稿/发布准备阶段，`service.rs:1455`）写入快照；已发布内容读取 `page_version.snapshot`（`service.rs:428-434`） | 已发布页面快照不重发布会继续带旧 `/oss-file/`；草稿重新保存并走正常发布会用解析时的 `asset.url` 重填 |
| 营销弹窗等广告图片（`/api/popup-ad` 的 `image_url`） | 线上实测当前值也是 `/oss-file/assets/...` | 属于持久化图片 URL 字段，不随 env 自动变化，需纳入 H1 出口扫描或重存范围 |

### 5.3 两种切换路径对比与推荐

#### 路径 H1（推荐）：后端出口统一 URL 映射 + 一键回滚开关（需单独批准一个小后端版本）

设计要点（概念设计，具体函数/配置名由后端开发评审确定）：
1. 新增两个非敏感运行参数（示例名）：
   - `ASSET_PUBLIC_READ_DIRECT_BASE=https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`（目标直链 base；也可复用切后 `OSS_PUBLIC_BASE_URL`）；
   - `ASSET_URL_NORMALIZE_MODE`：`off`（默认，原样返回）/ `percent:<0-100>` / `whitelist`（指定内部运营账号或测试微信号）/ `all`，以及固定 `ASSET_LEGACY_PROXY_BASE=https://test3.aition.xin/oss-file`（若 env 切到直链后仍需知道旧代理前缀，旧前缀必须作为独立参数保留，不能切完 env 就找不到旧前缀了——这一点很关键！）。
2. 统一映射入口 `normalize_asset_url(raw)`：
   - 同时接受 `<legacy_proxy_base>/<key>` 以及显式配置的相对前缀 `/oss-file/<key>`（若 DB 真有相对值则映射为绝对直链；先在 dry-run 统计确认有无相对路径）；
   - 非精确本桶代理前缀的外部 URL 一律原样返回；
   - 幂等：直链 URL 再次进入函数不重复改写；已有 `x-oss-process` 的 URL 不重复追加。
3. 接入位置（覆盖所有出口，避免漏项）：
   - `AssetService` 所有返回 `AssetRow`/视图/`AssetInfo`/`Picker` 的地方对 `url` 过 `normalize_asset_url`（包括列表、详情、选择器、`resolve_assets_on` 返回前，注意保持数据库读出的 `url` 原值用于引用比对/统计，仅在构造输出 DTO/`AssetInfo` 时转换）；
   - `OssGateway::public_url` 本身仍返回 `OSS_PUBLIC_BASE_URL` 拼接结果（新上传直接是直链）；
   - 商品、分类、店铺 Logo、导航、营销弹窗/广告、装修块（C 端已发布页输出与后台预览/详情 DTO）中的图片字符串字段统一过 `normalize_asset_url`；
   - **富文本 `detail_html` 与装修块 `html`**：只解析/匹配 `<img>` 标签的 `src` 属性（兼容双引号与单引号；用经过测试的受限 HTML 属性扫描或经过验证的正则，不替换正文普通文本里的 URL），对每个 `src` 调 `normalize_asset_url` 后写回；对 HTML 实体（如 `&amp;`）保持合法编码。
4. **数据库零批量改写**：不 `UPDATE` `product`、`asset`、`micro_page`、`page_version` 的历史快照，因此**不产生乐观锁 `version` 冲突、不覆盖后台正在编辑的旧草稿、不篡改已发布版本历史记录与审计快照**。
5. 灰度与回滚：
   - 放量通过 `ASSET_URL_NORMALIZE_MODE` 调整下发直链的比例（旧代理链接仍由保留的 `/oss-file/` 提供，客户端两边都能读）；
   - 回滚只需把开关设回 `off` 并将 `OSS_PUBLIC_BASE_URL` 恢复原代理基址（或回退应用版本），**无需任何数据库回写**，这也是 H1 相比 DB 迁移在回滚上的最大优势。
6. 必配测试：单测覆盖外部域名不动、后缀拼接欺骗域名（`test3.aition.xin.evil.com`）不改、相对/绝对代理前缀、带 query、双/单引号 HTML `src`、非 `img` 文本中的 URL 字符串不被误改、开关关闭时与旧序列化逐字节一致；集成测试覆盖商品、装修发布快照读取、Logo、营销弹窗。

#### 路径 H2（不改 URL 映射代码的纯配置/少量重存路径）：只能部分切流

- 做法：只改 `OSS_PUBLIC_BASE_URL` 为 OSS 直链基址并重启 `shop-api`；保留 `/oss-file/` 代理；历史页面和商品链接靠“自然重新保存”或运营手动重新上传/重新选择图片触发重存。
- 必须与负责人明示的两个局限：
  1. **它本身不能实现 05“上传随机文件名”**。因为 key 是 Rust 代码写死的毫秒+序号（F1）。若方案 C 的“随机文件名”不可妥协，则 H2 也必须搭配 C-1 后端代码版本，H2 只是省掉了 C-2 的读时映射代码。
  2. **历史图片字节仍会大量经过 ECS 带宽**。如 §5.2 表所示，连“重新保存商品”在不重新传轮播图时都不会刷新 `image_urls`；`asset.url` 不改时选择器选旧素材仍旧走代理。因此 H2 上线后不能宣称“图片字节已不再经过 ECS”，带宽下降幅度只能用代理实际残余流量实测。

| 维度 | H1（出口读时映射 + C-1） | H2（仅改 env，可叠 C-1） |
|---|---|---|
| 05 新上传随机文件名 | 支持（来自 C-1） | 不支持；叠 C-1 才支持 |
| 存量商品/富文本/装修/Logo 切直链 | 开关打开即对下发 URL 生效 | 基本保持代理，除非逐条重传/改 HTML |
| 是否直接改业务表与已发布快照 | 否 | 不改库时否；若用 SQL 强刷则有乐观锁/草稿覆盖风险 |
| 按用户/比例灰度 | 支持（需在 C-2 实现比例/白名单逻辑） | 不支持（进程级 env 一刀切） |
| 常规回滚 | 关开关 + 恢复 env + 重启，零 DB 回写 | 恢复 env + 重启只影响新生成 URL；存量若未改库则仍走代理，本就未全切 |
| 对“图片不经 ECS”目标达成度 | 高（按映射比例逐步收敛到接近全量） | 低到中（历史存量仍走 ECS） |
| 推荐结论 | **推荐（连同 C-1 作为 A0 代码前置单独审批开发验收）** | 仅作为负责人暂不想加映射代码时的过渡折中，且须签字接受带宽收益打折 |

### 5.4 过渡期是否需要保留代理？——**必须保留，且本次不下线**

- **保留内容**：Caddy `/oss-file/` 路由及其上游鉴权配置原样保留；OSS 原对象不删除、不改 key。
- **为什么必须保留**：
  1. 存量历史 URL（数据库快照、已缓存页面、用户收藏/转发链接、第三方引用）大量仍是 `/oss-file/`；立即删代理会让旧链接瞬间 404/落到 SPA `index.html`（参考旧 Caddy `handle { root * /var/www/admin-web ... }` 对非 API 路径回退静态页的行为），客户端拿到 HTML 当图片直接破图。
  2. 它是 H1 按比例灰度期间未命中灰度的那部分流量的承载通道，也是直链配置异常时最快的业务兜底路径。
  3. 它是 R2 历史顺序 key 处理策略 D2（如选用）保持私有旧 key 可读的后端鉴权通道。
- **过渡期退出条件（满足后才可另立变更单讨论下线代理，本方案不自动下线）**：
  - 负责人确认线上正式版微信小程序主要活跃用户已完成版本覆盖（旧版本客户端本地缓存或页面参数里的 `/oss-file/` 已不再是主要访问来源，具体版本覆盖门槛由运营确认）；
  - 代理侧 `/oss-file/` 请求数与字节量连续处于极低水位（建议以 Caddy access log 或前端统计实测其占图片总请求比例低于负责人设定阈值，例如 `<1%`，连续 7 天，阈值在发布单确认）；
  - 连续无破图工单、无外部依赖声明（确认无外部合作方直接引用 `/oss-file/` URL；代理 URL 无过期时间，外部引用同样不会自然失效）；
  - 且已完成一次“模拟代理不可用”的影响评估。下线代理属另一个独立破坏性变更，必须单独审批与回滚预案。

### 5.5 旧链接会不会失效（结论矩阵）

| 场景 | 旧 `https://test3.aition.xin/oss-file/<key>` 链接 | OSS 直链 `https://<bucket>.oss-cn-beijing.aliyuncs.com/<key>` |
|---|---|---|
| 当前（桶私有、代理运行） | **200/206 可读（实测）** | **403**（`0003-00000001`） |
| 开公共读后、切直链后，代理保留 | **不失效，继续 200**（防盗链配置后按 §7.4 V3 做四种 Referer 回归） | **变为 200**（目标 key 在公开范围内且未被 Referer 拒绝时） |
| 常规回滚改回私有，代理保留 | **不失效，继续 200**（前提代理回源私有桶鉴权正常，R8.3 已验证） | 回滚前先切回代理则客户端不再请求；残留直链全部变回 **403** |
| 若回滚时误操作重跑了 `deploy.sh` 导致手工 `/oss-file/` 配置丢失 | **会失效/返回非图片**（路由落回后端或前端静态回退） | 桶私有后 **403** —— 这就是本方案严禁重跑 `deploy.sh` 的核心原因之一 |
| 软删除某素材但未满 30 天未 purge | 只要 OSS 对象还在，当前代理按 key 直接取 OSS，**仍可访问**（现状如此） | 公共读期间直链也**仍可访问**；回私有后直链 403，但代理仍可读（现状如此）。若因违规下架必须立即断链，需走对象删除/覆盖审批而非仅软删 |

---

## 6. 缩略图：OSS 图片处理参数与体积对比方法

### 6.1 两档参数建议（列表图、详情图）

使用方式：对直链 URL 追加 query 参数 `?x-oss-process=image/...`（公共读图片官方支持直接 URL 参数处理；无需在 OSS 预先创建样式即可生效）。原图对象本身不被修改（只有显式调用持久化 `saveas` 才会另存对象，本方案不用 `saveas`）。

| 档位 | 推荐 WebP 档参数（`?x-oss-process=` 后的值） | 兼容回退档参数（不强转 WebP，用于未验证 WebP 解码的场景） | 设计理由 |
|---|---|---|---|
| **列表图档 `list`**（商品列表卡、后台素材/商品列表缩略图、分类小图等边界框场景） | `image/auto-orient,1/resize,m_lfit,w_480,h_480,limit_1/format,webp/quality,Q_80` | `image/auto-orient,1/resize,m_lfit,w_480,h_480,limit_1` | ① 先 `auto-orient,1` 按 EXIF 转正，避免手机竖拍 EXIF 图把宽/高缩反；② `m_lfit` 等比缩进 480×480 外接框**不裁切**，不破坏 banner/非方图主体，前端 `<image mode="aspectFill">` 自行框内展示（若仅对已保证 1:1 的商品主图想服务端直接裁方，可单独变体 `resize,m_fill,w_400,h_400`，但不作为通用列表档，防裁坏非 1:1 图）；③ `limit_1` 小于目标尺寸不放大（避免小图标被放大反而体积变大）；④ `format,webp` 放在 resize 后（官方推荐顺序），`quality,Q_80` 用**绝对质量 Q** 避免 `q` 相对原质量乘算（如原图 80% × `q_90` 变 72%）的不透明性。 |
| **详情图档 `detail`**（商品详情轮播大图、详情长图插图，宽度优先） | `image/auto-orient,1/resize,m_lfit,w_1080,h_4800,limit_1/format,webp/quality,Q_82` | `image/auto-orient,1/resize,m_lfit,w_1080,h_4800,limit_1` | ① 列表卡只需 480 框，详情要兼顾 375pt 屏幕 2.88x 物理像素（约 1080px 宽）清晰度；② 不只用 `w_1080` 而不限高，因为长详情图若超窄超长会把高度拉到 OSS 输出上限报错：限定 `w_1080,h_4800` 外接框后，常见宽高比至 **1:4.44** 都能保足 1080px 宽，更长的长图按高度 4800 等比收敛（长宽比失真为零），输出最大仅 `1080×4800=518.4 万像素`，远低于 OSS 缩放后单维 ≤16,384 px、总像素 ≤16,777,216 px 的硬上限；③ `limit_1` 保证本身宽 ≤1080 且高 ≤4800 的小图不被放大重编码膨胀尺寸。 |

**参数执行顺序注意**：OSS 按参数出现顺序依次处理，本方案严格采用 `auto-orient → resize → format → quality`。官方明确 PNG 为无损格式，`quality` 对 PNG 无效会被忽略；所以要压缩 PNG 体积必须先 `format,webp`（或转 JPG）再 `quality`。详情图 JPG/PNG/WebP 之外的格式：本系统上传扩展名白名单仅允许 JPG/JPEG/PNG/WebP（`crates/domain/src/asset.rs` `kind_from_filename`），若 OSS 中存在其他来源 BMP/TIFF 等文件，先抽样验证处理结果再使用。

### 6.2 WebP 与客户端兼容策略（不能默认所有微信环境都能吃强制 WebP）

1. **官方组件差异**：微信官方 `<image>` 文档列出 WebView 特有属性 `webp`（boolean），**默认 `false`**（文档说明“默认不解析 webP 格式，只支持网络资源”，基础库 2.9.0 起）；Skyline 与 WebView 渲染路径不同，`<rich-text>` 里的 `<img>` 没有 `webp` 属性开关。当前仓库 `miniprogram/src` 的 `<image>` 均**未添加 `webp` 属性**。
2. **落地分配建议**（避免第一阶段直链直接带 WebP 参数造成部分机型破图）：
   - **阶段 A（直链切换）默认不下发强制 WebP**：先把原图直链跑通，或仅用回退档做无副作用灰度验证（回退档也走 OSS 处理，成本另计，若只想先稳直链就阶段 A 不带 `x-oss-process`）。
   - **阶段 B 列表图 WebP**：若前端同步在目标 `<image>` 上加 `webp` 属性（一行组件属性小改，并入阶段 B 前端版本）且真机通过，则用推荐 WebP 档；若不改前端属性，先在开发者工具 + iOS/Android 真机确认当前目标基础库下 `?x-oss-process=.../format,webp` 的响应能否被现有 `<image>` 解码，**实测通过才开 WebP，否则列表档先用回退参数**。
   - **`<rich-text>` 详情富文本插图**：首版默认使用**回退档**（保留原格式，只缩放与 auto-orient；其中 JPG 如需进一步压缩可加 `quality` 分支，但通用回退档不强加避免对 PNG 无效造成误解），待全目标机型 WebP 解码矩阵验证通过后再切 `detail` WebP 档。
   - **透明 PNG**：需重点验证 alpha 透明通道。`format,webp` 支持透明通道，但要在深色与浅色背景下检查透明边缘是否有白边/杂色；若个别原图转 WebP 视觉不合格，对该类素材走回退档（PNG 原格式缩放）或单独 JPG 白底策略（带透明图严禁直接转 JPG 导致透明变黑/底色异常）。
3. **OSS 官方硬限制（使用前过滤/预检）**：
   - 图片处理原图大小 ≤ **20 MB**（超出需配额申请，本方案直接不对超 20 MB 原图拼处理参数）；
   - 原图宽高均 ≤ **30,000 px**，总像素 ≤ **2.5 亿**（GIF 按宽×高×帧数；本系统禁 GIF 但需防非正规渠道导入动图）；
   - **转 WebP 时原图宽和高均不能超过 16,383 px**（否则转换失败）；
   - 目标 WebP 宽高 ≤ **16,383 px**；缩放后宽高 ≤ **16,384 px** 且总像素 ≤ **16,777,216 px**。
   - 代码现状只限上传文件 ≤5 MB，不限最大像素宽高，且 complete 只读前 512 KB 解析尺寸。因此前端/后端拼缩略参数前，若已知 `asset.width/height/bytes` 超过上述安全线，**直接回退原图直链 URL 或先用非 WebP 缩放验证**，不要让客户端频繁吃到 4xx/5xx 图片处理错误。GIF 动图与动态 WebP 处理规则不同（官方：动态图片仅支持缩放、裁剪、旋转与水印等部分操作），若业务未来允许动图需单独排除 `format,webp`。

### 6.3 直接参数 URL vs 图片样式（Style），以及参数滥用风险

- **直接参数 URL**（§6.1 表格形式）：
  - 优点：无需在 OSS 建样式，改代码/配置即可调整；回滚就是去掉 `?x-oss-process=...` 回到原图直链。
  - 缺点：URL 较长；参数暴露在 URL 里，前端拼错组合会产生很多低频 URL。
- **图片样式（可选，阶段 B 若希望缩短 URL 再启用）**：
  - 在 OSS「数据处理 → 图片处理 → 样式」创建两个样式，建议名称 `list_v1`、`detail_v1`（规则名 1–63 字符，限英文字母、数字、`_`、`-`、`.`）；使用 `?x-oss-process=style/list_v1` 或配置自定义分隔符后使用 `!list_v1`（样式分隔符需桶级配置，未确认前默认用 `?x-oss-process=style/...` 标准形式，避免分隔符未配置导致 404）。每个 Bucket 最多 50 个样式。
  - **样式内容必须版本化，不原地改参数**：一旦把 `list_v1` 的样式内容从 Q_80 改成 Q_70 而 URL 不变，客户端缓存的旧 URL 仍可能返回旧内容（且 URL 不可变原则被破坏）。要调参就新建 `list_v2` 并改下发样式名，旧样式保留到客户端切换完成后再清理，回滚只把样式名改回 `list_v1`。
- **重要风险澄清：样式不能阻止攻击者自造 `x-oss-process` 参数**。
  因为方案 C 允许匿名裸直链访问原图，任何知道图片 URL 的人都可以手工请求 `?x-oss-process=image/resize,w_1234/format,webp/quality,Q_77` 等无穷多种组合。每一种新参数组合都是一次独立的 GetObject 与图片处理调用，带来图片处理计量（按原图大小）与请求次数开销。
  - 为什么不能靠“原图保护”来锁死参数？因为官方明确原图保护开启后匿名访问**只允许带样式参数或签名 URL**，裸原图 URL 会 403，会打挂本方案所有不带样式的直链 URL（而且它不对 Bucket Policy 公开文件生效，还属公测申请能力）。因此**本方案明确关闭/不开启原图保护**。
  - 可行缓解：前端只生成固定的两档受控参数（不开放用户自定义宽高输入）；监控图片处理量 `ProcessImgSize` 与外网流量异常（§2.5、§7.2）；设置预算告警和超阈值时临时在网关/配置层关闭缩略参数下发，极端盗刷时回滚阶段 B 或桶 ACL。

### 6.4 体积对比方法（可复现实测 SOP，不编造体积数字）

**当前状态声明**：本次只实测到线上一个公开 Logo 原对象字节数为 **64,002 B（PNG）**；因桶当前私有、图片处理 URL 需公共读/签名访问且本次不允许产生额外处理调用，**未做任何 OSS 图片处理实测**。下文阈值均为建议目标，正式数值须阶段 B 按以下方法实测填入，不得预填百分比当结论。

1. **分层抽样集**：
   - 从 `asset` 表中 `status='active'` 且扩展名为 jpg/jpeg/png/webp 的对象中抽取 **N ≥ 100**（不足 100 则全量有效素材），并先排除超过 §6.2 官方硬限制或疑似动图的样本。
   - 分层覆盖：JPG、PNG（含带 alpha 透明通道）、WebP 各 ≥25 张；正方形、横图、竖长图（长宽比 >3）各 ≥20 张；商品实拍/人像、文字密集详情图、Logo/图标类各覆盖；大小覆盖 <100 KB、100–500 KB、500 KB–2 MB、>2 MB 四档。
2. **测量基线与两档处理结果**：
   - 基线 `B_i`：通过 OSS 直链（公共读后）完整 GET 原图，记录实际下载字节数 `B_i`（同时核对 `Content-Length` 与解码宽高）、`Content-Type`、SHA256。每次测量从非浏览器缓存环境发起（例如带 `Cache-Control: no-cache` 请求头防中间缓存干扰计时，但计算字节体积始终以完整响应体实际字节为准）。
   - 对同一样本分别请求 `list` WebP、`list` 回退、`detail` WebP、`detail` 回退四种 URL（每种各请求 2 次，第 1 次记冷处理时延 `t_cold`，第 2 次记重复请求时延与体积 `t_warm`、`T_i`）。
   - **限速**：测试客户端并发 ≤2、请求间隔控制使图片处理 QPS 远低于北京地域上限（官方参考：北京地域图片处理默认 50 QPS / 20 MB/s 原图处理吞吐，见 [OSS 图片处理概述](https://help.aliyun.com/zh/oss/user-guide/overview-17/)），避免测试本身触发限流或尖峰费用。
3. **记录与校验字段**（逐样本表格）：
   `asset_id`、`object_key`、原格式、原宽高、原字节 `B_i`、档位名、HTTP 状态、响应 `Content-Type`、处理后字节 `T_i`、处理后解码宽高、冷时延、重复请求时延、解码是否成功、视觉/透明通道检查结论。
4. **计算公式**：
   - 单样本体积节省率：`S_i = (B_i - T_i) / B_i × 100%`；
   - **集合字节加权总节省率（主指标，用于预测流量费用变化）**：
     `S_total = (Σ B_i - Σ T_i) / (Σ B_i) × 100%`（所有字节统一单位后再求和）；
   - 同时报告单图 `T_i` 的 **P50 / P95** 与 `S_i` 中位数（避免少数超大图拉高总节省率而掩盖多数图收益一般的情况）；
   - 有效产出率 = `HTTP 200 且 Content-Type 符合预期且客户端解码成功的样本数 / 总样本数`；两档正式上线的门禁是**目标样本集非预期失败率 = 0%**（任何超规格已过滤样本必须走明确的回退路径而非报错）。
5. **建议验收参考线（由负责人确认后生效，非实测结论）**：
   - 列表 WebP 档：`S_total ≥ 50%`，文字/Logo 边缘无不可接受糊化，透明底正常；
   - 详情 WebP 档：`S_total ≥ 40%`（详情长图若原图本身尺寸小、压缩空间小，单组可能低于 40%，应同时看 P50 单图体积与主观画质，由产品/质量共同签字）；
   - 未达标调参顺序：列表优先调 `w`（如 `480` ↔ `400`）再调 `Q`（如 `80` ↔ `75`）；详情优先调 `w`（`1080` ↔ `960`）再调 `Q`（`82` ↔ `78`），每次只改一个变量并生成新样式名/新 URL 参数重测。
6. **演算示例（纯公式示范，非实测值）**：若某原图 200 KB、列表处理输出 40 KB，则单图节省 `1 - 40/200 = 80%`；OSS 外网流出按返回的 **40 KB** 计量，而超出免费额度后的图片处理费按被处理的**原图 200 KB** 计量（§7.2）——这也解释了为什么“缩略图变小”节省的是流量费，不代表图片处理费也按 40 KB 算。

---

## 7. 风险、流量费用计算口径与验证清单

### 7.1 风险登记表（区分“现状已存在”与“方案 C 新增/放大”）

| 风险 | 来源与影响 | 缓解措施 | 残余风险与归属 |
|---|---|---|---|
| R1 历史顺序 key 可枚举（**现状已存在，公共读后放大拉取速度与规模**） | 05 key 为毫秒时间戳+连续序号，公开接口已暴露样本 key；改公共读后 OSS 直连高带宽可直接枚举与批量下载，旧代理的 ECS 3Mbps 瓶颈消失 | 上线 C-1 新 key 128-bit CSPRNG；预检盘点历史对象敏感级别；负责人对历史 key 在 R1（接受）与 R2（复制新随机公开 key + 旧 key 保持 Object ACL `private` + `public_key` 映射，旧 `/oss-file/` 继续走代理鉴权可读）中显式二选一 | R1 下历史 key 仍可被猜到并匿名直链访问；即使改新 key 后，已外泄的新随机 URL 也永久可读。归属：负责人签字确认 |
| R2 “桶私有”与代理匿名公开混淆（**现状已存在**） | 桶私有但 `/oss-file/` 无鉴权可读，回滚私有不会收回已外泄代理链接的访问能力 | 执行前核实代理是否有 key 前缀限制/鉴权；安全事件按 E4 处理具体泄露对象或代理策略 | 只要保留匿名代理且对象未删，知道代理 URL 就能读。归属：负责人确认安全模型 |
| R3 全桶 ACL 公共读波及其他前缀/孤儿/头像/软删对象（**方案 C 新增放大**） | 桶内默认继承 ACL 的非公开对象、上传失败遗留孤儿、软删未满 30 天未 purge 对象、用户头像全部变成匿名可读 | 阶段 0 前缀盘点与 `asset` 对账；发现非公开内容优先清理（单独删除授权）或改方式 P；方式 P 仍需注意同前缀孤儿问题 | 头像/软删 30 天对象在方式 A 下公开可读；归属：负责人确认公开范围 |
| R4 防盗链误伤小程序与过度自信（**配置不当新增**） | 裸根 `servicewechat.com`、空 Referer、`previewImage` 默认 `no-referrer` 导致 403；或负责人误以为 `AllowEmpty=true` 能防刷 | `AllowEmptyReferer=true`；H-Base 起步 + 黑盒 T1–T4 实测后再评估收紧；严格区分 200（预期放行）与 403 `0003-00000503` | 防盗链可被伪造/`no-referrer` 绕过，防刷主要靠监控+回滚/长期 CDN 签名方案。归属：SRE 监控 + 负责人预算止损 |
| R5 历史 URL 切不干净导致带宽目标落空或回滚破图（**方案设计风险**） | 只改 env 不改快照/富文本，流量仍走代理；或改库后回滚漏恢复快照导致私有后 403 | 推荐 H1 出口读时映射 + 回滚开关；常规回滚严格先切 URL 验证再改私有；正式放量前演练回滚 | 客户端内存未刷新页面短暂直链 403，需刷新引导。归属：SRE + 质量验收 |
| R6 Bucket Policy / Block Public Access 误配置锁死 Owner 或波及其他项目（**高严重度**） | `Principal:*` + `Condition` 对 Owner 也生效；显式 Deny 覆盖一切；擅关账号级 Block Public Access 使其他桶公共 ACL 复活 | 防盗链只用原生 Referer；Policy JSON 无 Condition/Deny/通配写权限；账号级 Block 绝不动；操作前全量快照 | 控制台误点共享项仍需双人核对桶名与环境。归属：执行 SRE + 复核人 |
| R7 误改 `OSS_ENDPOINT` 为内网导致上传全挂（**高危代码耦合**） | `ticket.upload_url` 与后端 SDK 共用 `cfg.endpoint` | 本方案明确只改 `OSS_PUBLIC_BASE_URL`，`OSS_ENDPOINT` 保持原值；上线前 diff 非敏感 env 只许白名单键变化 | 若未来要拆内外网 Endpoint，须代码拆键并单独测试 `upload_url` 主机名 |
| R8 图片处理参数被滥用与 WebP 兼容失败（**阶段 B 新增**） | 攻击者构造海量不同 `x-oss-process` 组合产生图片处理与请求开销；旧 WebView/`<rich-text>` 不解码 WebP 破图 | 缩略图独立阶段灰度；客户端 WebP 真机矩阵不过则用回退参数；监控 `ProcessImgSize` 与预算；超尺寸原图过滤 | 无法在原图裸公开的前提下彻底禁止手工拼参，需监控止损；归属：负责人预算阈值 |
| R9 直接 OSS 响应头与 Caddy 代理差异 | 代理现在补了 `Cache-Control: public,max-age=86400`、`X-Content-Type-Options: nosniff`、`X-Robots-Tag` 等；直链由 OSS 对象元数据与默认头决定 | C-3（可选）固定写入 `Cache-Control`；后端继续严格限制图片扩展名/Content-Type/魔数；验收实测直链响应头 | 直链无代理自定义的 `nosniff`/`X-Robots-Tag` 头（防盗链不防搜索引擎收录已公开 URL，若需禁止收录属搜索引擎策略非权限控制）。归属：SRE/安全复核确认接受 |
| R10 监控资源新增费用或误触碰其他项目 | SLS 实时日志自动建 Project/Logstore，超免费条件或读取/投递/外网流量收费；关闭实时日志不自动删 SLS Project | 未获单独批准不开通 SLS；先用云监控基础指标与无日志黑盒判别法；如获批开通，设置保存天数与预算并记录 SLS Project 名称，回滚后按批准范围清理 | SLS 读取/投递等费用以账单为准；归属：负责人费用审批 |
| R11 WORM / 生命周期 / 归档与 Object ACL 冲突 | 归档对象未解冻 GET 失败或产生取回费；WORM 期内不能改 Object ACL（影响方式 P 或 R2 策略） | 阶段 0 `GetBucketLifecycle`/`GetBucketWorm`/存储类型盘点；不对未确认对象改 Object ACL | 若发现历史图片已归档，单独制定标准存储转换方案（产生取回/存储费用，另批） |

### 7.2 流量费用与带宽计算口径（不编具体金额，只给公式与计量项）

**先记住三个账单事实（官方文档核实）**：
1. **4xx、5xx 不计 OSS 流量费；4xx、5xx 也不计 OSS 请求费**（官方[流量费用](https://help.aliyun.com/zh/oss/traffic-fees)与[请求费用](https://help.aliyun.com/zh/oss/api-operation-calling-fees)页均写明 2xx、3xx 计请求费，4xx、5xx 不计请求费；流量页写明 4xx、5xx 不产生流量费用）。所以防盗链返回 403 能把盗链的字节流截掉，但不代表防盗链能拦住“知道 URL 且不带 Referer/伪造白名单 Referer 拿到 200”的人。
2. **OSS 外网流出流量 `NetworkOut` 按实际下发给客户端的字节计**：访问原图按原图大小；带 `?x-oss-process` 图片处理按**处理后图片大小**计（官方缩放文档示例明确 20MB 原图缩成 2MB 时外网流量按 2MB 计）。只要客户端直连公网 OSS 域名（无论是否微信内），就是 OSS 公网外网流出；**直连官方 OSS 域名不经过 CDN，不能用 CDN 流量单价抵扣**。
3. **图片处理费 `ProcessImgSize` 按“被处理的原图实际大小”计**，不是按处理后大小，也不是按操作步骤数累加（一次请求里串了 resize+format+quality 也只按原图实际大小收一次图片处理费，见官方[数据处理费用](https://help.aliyun.com/zh/oss/data-processing-fees)）。官方缩放页当前说明图片处理有月度免费额度（具体额度数值与超出单价**执行日**以阿里云价格页/合同折扣为准），免费额度内不收图片处理费，超出才计费。
4. **请求费按 `GetRequest`/`PutRequest` 次数计**：每次原图 GET 计 1 次 GetObject；每次带处理参数的 GET 也计 1 次 GetObject 请求；后端 `head_object`（HeadObject）、删除对象（Delete 归 Put 类型计费类，以官方 PutRequest 表为准，官方表注明“删除等操作”计入 Put 类型）都按各自 API 类别计请求费。注意 `/oss-file/` 代理每次未命中本地缓存的回源同样调用 OSS GetObject，也计 GetRequest。

#### 单位换算与单价约定
- 字节数 `V`（Byte）换算为计费 GB 时使用与阿里云账单一致的换算进制（按账单项说明统一为 `V / 单位换算系数`，所有对比项用同一进制，不混用 MB/MiB）。
- 下文所有单价符号只代表执行日官方价格页或合同有效折扣单价，**本文不写任何具体金额**：
  - `P_oss_out`：OSS 外网流出流量（NetworkOut）有效单价（如有流量包/阶梯，按账单实际抵扣顺序与阶梯价计算）；
  - `P_get`、`P_put`：OSS Get 类 / Put 类请求每千次（或官方计价单位）有效单价；
  - `P_img`：图片处理超出免费额度后的每 GB 有效单价；
  - `P_ecs_flow`：ECS 公网按流量计费时的公网出流量单价（**仅当 ECS 是按流量计费时适用**）。

#### 当前模式（全走 `/oss-file/` 代理）成本项
设一个计费周期内：
- 客户端从代理下载的图片总字节为 `V_client_proxy`；
- 代理向 OSS 回源拉取的总字节为 `V_upstream_oss`（**优先用 OSS 侧实测 GetObject 字节/账单 NetworkOut 与内网流量核对**，不要默认 `V_upstream_oss = V_client_proxy`：若有本地缓存，`V_upstream_oss` 会更小；若无缓存，每次请求都回源则二者接近）；
- 代理回源使用公网 Endpoint 的比例记为 `r_pub ∈ [0,1]`（若全程公网回源 `r_pub=1`，全程内网回源 `r_pub=0`）。

则当前模式与图片代理相关的月成本近似为：
```text
Cost_before =
    ECS固定带宽月租（若按固定带宽计费，切换前后不变，除非另行降配）
  + ECS按流量计费出流量费（若按流量计费）：V_client_proxy / GB系数 × P_ecs_flow
  + 代理回源产生的 OSS 外网流出费：r_pub × V_upstream_oss / GB系数 × P_oss_out
  + 代理回源与后端校验的 OSS 请求费：(N_proxy_upstream_get + N_backend_head_read) × P_get_单位换算
  + 原有 OSS 存储费 Cost_storage_before
```
> **重点财务预期**：部署配置显示 ECS 为 `4C8G / 3M 起` 带宽。若 test3 的 ECS 带宽是**固定带宽包月**，把图片字节切到 OSS 直链后，**ECS 月租不会因为流量减少而自动下降**；直接收益是**解除 3Mbps 出口带宽争抢、降低图片加载延迟与超时、提升并发能力**（只有后续单独申请降配带宽或改按流量计费，才会反映到 ECS 账单变化，且降配属另一个变更）。OSS 侧成本则会从“（可能的）代理公网回源流出”转为“直链客户端外网流出 + GetRequest（+ 若开缩略图的图片处理费）”。

#### 目标模式（直链为主、代理兜底）成本项
设同一周期内：
- 直链下发原图总字节 `V_direct_raw`，直链缩略图请求返回的**处理后**总字节 `V_direct_thumb`；
- 直链原图请求次数 `N_direct_raw`，直链缩略图请求次数 `N_direct_thumb`；
- 缩略图请求涉及的**原图**总字节 `V_src_for_img`（注意：这是 `ProcessImgSize` 的计费基数，与 `V_direct_thumb` 不同！）；
- 过渡期仍走 `/oss-file/` 的客户端总字节 `V_proxy_remain` 及对应公网回源字节 `r_pub × V_proxy_up_remain`；
- 后端自身 `head_object`/`read_prefix` 等请求次数 `N_backend_req`（若 `OSS_ENDPOINT` 仍是公网 Endpoint，后端 `read_prefix` 读取的前 512KB 预览字节也会产生 OSS 外网流出，记为 `V_backend_read`）。

```text
Cost_after =
    ECS固定带宽月租（与 before 相同，未降配则差值为 0）
  + 剩余代理对应 ECS 按流量费（若 ECS 按流量计费）：V_proxy_remain / GB系数 × P_ecs_flow
  + OSS 外网流出费：(V_direct_raw + V_direct_thumb + r_pub × V_proxy_up_remain + V_backend_read) / GB系数 × P_oss_out
  + OSS 请求费：(N_direct_raw + N_direct_thumb + N_proxy_up_req + N_backend_req) × P_get_单位换算（及 Put 类另算）
  + OSS 图片处理费：max(0, V_src_for_img / GB系数 - 当月剩余免费处理额度GB) × P_img
  + 存储费 Cost_storage_after（未复制对象则与 before 相同；若选 R2 复制历史随机副本，过渡期多一份副本存储）
  + 可选 SLS/其他监控新增费用 Cost_monitor（未批准开通则为 0）
```
**月度净变化**：`ΔCost = Cost_after - Cost_before`。建议拆成三张表向负责人汇报：`OSS 流量费增量`、`OSS 请求+处理费增量`、`ECS 带宽占用变化（Mbps 与 ECS 账单是否变化分开写）`，不要只给一个含混净额。

#### 带宽释放计算口径（解释为什么切直链能提速）
- 设 ECS 公网出口可用带宽上限为 `B_ecs`（Mbps，test3 基线标称 `3M` 起，以实际 ECS 带宽配置为准）。不计算 TCP/TLS/HTTP 头部开销的理想情况下，把字节量 `S_MB`（MB，十进制）通过带宽传完的理论下界为：
  `t_min(秒) = 8 × S_MB / B_ecs(Mbps)`。
- **纯物理换算示例（非实测）**：一张 1 MB 原图在独占 3 Mbps 出口时的理论传输下界是 `8 × 1 / 3 ≈ 2.67 秒`（不含 RTT、握手与服务端排队）；若有 10 个用户同时各拉 1 MB 原图并共享这 3 Mbps，理想均分下每人传输阶段理论下界约 `26.7 秒`。切到 OSS 直链后，这部分流量从 ECS 3 Mbps 出口移除，单张图片传输只受用户本地带宽与 OSS 服务能力限制。
- **验证方法**：变更前后同业务负载时段对比云监控 ECS 实例公网出带宽（Mbps）P95/峰值、Caddy `/oss-file/` 响应字节统计（若已有 access log）、以及 OSS `NetworkOut` 曲线：确认 ECS 公网出带宽峰值下降部分与切到直链的图片字节量吻合，而 OSS 直链流量正常增长。

#### SLS 实时日志计费口径（仅当负责人另行批准开通时适用）
按官方[实时 OSS 日志查询](https://help.aliyun.com/zh/oss/user-guide/real-time-log-query)页当前口径：LogStore 采用“按使用功能计费”时，存储时间 ≤7 天且当天写入（压缩后）或索引流量不超过官方免费阈值（官方页当前标注 900 GB）时不收日志存储和索引流量费；超保存天数或超阈值部分收费；Shard 超出免费额度、任意时刻对专属 Logstore 的读取流量、外网流量、数据加工、数据投递等按标准另行收费。**关闭 OSS 实时日志不会自动删除自动创建的 SLS Project**，若批准停用还须按批准范围在 SLS 控制台清理对应 Project，避免残留计费。所有具体单价与免费额度以执行日官方页面和账号合同为准。

### 7.3 进入执行窗口前的放行核对表（未全部填满 = 停在预检）

| 项 | 必填内容 | 当前状态 |
|---|---|---|
| 负责人本次执行授权 | 明确批准方案 C 在 test3 执行（区分“批准方案”与“批准执行”） | 未授权执行 |
| 目标版本/制品 | 后端 commit SHA、镜像或二进制 SHA256；若纯配置阶段则写明“代码版本不变，当前运行 SHA256=...” | 待 A0 开发验收与部署后填 |
| 变更范围确认 | 方式 A（ACL）还是方式 P（前缀 Policy）；历史 key 选 R1 还是 R2；H1 还是 H2；防盗链首轮 H-Base 还是保持快照原配置 | 待负责人按 §8 确认 |
| 角色实名 | 执行人（SRE）、复核人（质量）、回滚决策人（负责人/CTO）、微信后台管理员；是否授予 P0 紧急先关私有预授权 | 待填姓名与是/否 |
| 窗口与观察安排 | 具体日期与起止时间（北京时间，有人值守低峰，避免无人值守夜间首次放量）；观察样本量门禁与汇报节点 | 待批准 |
| 配置快照与哈希 | §1.5 全部快照归档路径与 SHA256 清单（含 ECS Caddy 实际配置与 env 备份） | 未执行快照 |
| 上一版本回退制品 | 当前运行 `shop-api` 制品 SHA256 与一键切回脚本/命令验证可用（不经 `deploy.sh`） | 待核 |
| 停止线与预算数值 | §7.5 各项阈值数值、月度/日度预算上限与告警接收人 | 待负责人填数 |

### 7.4 改完后的验证清单（执行时逐条留证；命令仅为获批窗口内的执行模板）

> 下列命令中的 `<...>` 必须替换为执行单确认值后才可运行。本次方案编制**没有执行**其中任何写权限探测；所有涉及 PUT/DELETE 的验证都使用**随机生成的不存在探针 key**，绝不指向真实对象，并设定“若意外返回 2xx 立即按应急步骤处理”。
> 准备：在已获授权的执行终端设置 `BASE="https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com"`，`KEY="<一个已公开测试图片的object_key>"`，`TMP="$(mktemp -d)"`。

#### V1｜权限最小边界与非白名单 Referer 403（核心验收项）

1. **配置回读**（需已授权只读管理凭证）：
   - `GetBucketAcl`：方式 A 为 `public-read`，方式 P 为 `private`；
   - `GetBucketPolicy`（或方式 P 合并后策略）：确认没有 `oss:Put*`、`oss:Delete*`、`oss:ListObjects`、也没有对桶根 `/*` 的意外公共通配；`GetBucketPolicyStatus` 在公共模式下 `IsPublic=true` 属预期；
   - Block Public Access：核对桶级与账号级与发布单批准值一致（账号全局值必须与变更前一致）；
   - `GetBucketReferer`：与所选 H-Base 或 H-StrictApp XML 逐项一致（确认无 `__WECHAT_APPID__` 未替换占位符）。
2. **非白名单非空 Referer 必须 403 且是防盗链拒绝**：

```bash
curl -sS -D "$TMP/h1" -o "$TMP/b1" \
  -H 'Referer: https://evil.invalid/' "$BASE/$KEY"
head -n 1 "$TMP/h1"          # 预期 HTTP/... 403
python3 - "$TMP/b1" <<'PY'
import sys,re
s=open(sys.argv[1],'rb').read().decode('utf-8','replace')
ec=re.findall(r'<EC>([^<]+)</EC>',s)
code=re.findall(r'<Code>([^<]+)</Code>',s)
print('Code=',code,'EC=',ec)
assert ec==['0003-00000503'], f'预期防盗链 0003-00000503，实际: {s[:500]}'
PY
```

3. **域名后缀拼接欺骗与协议欺骗也必须 403**：
   - `Referer: https://test3.aition.xin.evil.invalid/` → 预期 403 + `EC=0003-00000503`（验证白名单末尾 `/` 生效）。
   - `Referer: http://test3.aition.xin/`（注意是 http）→ 因为我们白名单只放 `https://`，预期 403 + `0003-00000503`（验证协议严格匹配）。
   - 用 `https://test3.aition.xin/`（正确 https 与斜杠）请求 → 预期 **200** 且返回图片字节。
4. **裸 `servicewechat` 与 AppID Referer 按所选档位精确断言**：
   - `Referer: https://servicewechat.com/<真实AppID>/0/page-frame.html`、`.../devtools/page-frame.html`、`.../12345/page-frame.html` → 两种档位下均应 **200**。
   - `Referer: https://servicewechat.com/`（裸根）：选 **H-Base** 预期 **200**（明确放宽）；选 **H-StrictApp** 预期 **403 `0003-00000503`**（明确收紧）。
   - `Referer: https://servicewechat.com/<其他非本AppID>/0/page-frame.html`：H-Base 下 200（已知放宽），H-StrictApp 下应 **403 `0003-00000503`**（验证收紧有效）。
5. **空 Referer 行为记录（不混淆）**：
   - `curl -sS -o /dev/null -w '%{http_code}\n' "$BASE/$KEY"`（不带 Referer）→ 在推荐配置下预期 **200**。**这是 `AllowEmptyReferer=true` 的预期放行，不是防盗链失效证据**；防盗链有效性由上一步非白名单非空 403 证明。把该结果写入验收报告“已知允许面”栏。
6. **匿名写/删/列举/改 ACL 全部 403**：

```bash
PROBE="probe/never-exist-$(date +%s)-$$.txt"
# 列举（GET / 与 ?list-type=2）
curl -sS -o "$TMP/l.xml" -w 'list=%{http_code}\n' "$BASE/?list-type=2&prefix=assets/"
# 写（禁止用真实 key）
curl -sS -X PUT -H 'Content-Type: text/plain' --data-binary 'probe' -o "$TMP/p.xml" -w 'put=%{http_code}\n' "$BASE/$PROBE"
# 删除与改 ACL（用不存在探针 key，验证鉴权先行拒绝）
curl -sS -X DELETE -o /dev/null -w 'del=%{http_code}\n' "$BASE/$PROBE"
curl -sS -X PUT -H 'x-oss-acl: public-read' -o /dev/null -w 'acl=%{http_code}\n' "$BASE/$PROBE?acl"
```

预期四个输出全部 `403`。**应急分支**：若 `list` 返回 200（泄露对象清单）或 `put` 返回 2xx（允许匿名写入），属 P0 配置越权：立即停止发布，立即把桶 ACL 改回 `private` 并移除公共 Bucket Policy（按 §3.4 E1 紧急止血），若 `put` 意外创建了对象，用管理凭证立即删除该探针对象并排查为何 Bucket Policy 放开了写权限，上报负责人。方式 P 下另加测一个预留在非公开前缀的专用测试对象：匿名直链 GET 必须 **403**。
7. **后端签名请求不受防盗链影响**：后台连续完成 3 次“获取上传票据 → PostObject 直传 → complete 校验”闭环，全部成功（证明 `head_object`/`read_prefix` 的 `Authorization` Header 未被防盗链误伤）。

#### V2｜随机名不可枚举（区分新 key 与历史 key）

1. **新 key 来源与格式证据**：
   - 代码审查确认生成使用 `OsRng`（或语言/库标准 CSPRNG）生成 16 字节随机数编码为小写 hex，**不能仅用 `timestamp` 哈希/UUID 非随机版本或自增序列伪装 hex**；
   - 实际上传 ≥20 个新素材（覆盖单个、批量 20 张、幂等重试、后台多端同时上传），收集落库 `object_key`：
     - 全部匹配 `^assets/v2/[0-9a-f]{32}\.(jpg|png|webp)$`；
     - 20 个随机段两两不重复（脚本集合大小 = 20）；
     - 同一幂等键重试返回相同 `object_key`，不同幂等键返回不同 `object_key`；
     - key 中不包含原始文件名、不包含可推断顺序的递增整数。
2. **抗推导探测（预期精确区分 404 与 403）**：
   在桶公共读、Referer 条件放行（测试中显式带白名单 Referer，排除防盗链干扰）的情况下：
   - 对每个真实新 key 做 5 种变形（改最后 2 位 hex、改中间 2 位 hex、序号式改成 `-1`/`-2` 后缀形式、相邻前缀目录 `assets/2026/12/` 同名伪造、追加随机 4 位 hex）以及 **20 个纯本地新生成的随机 32-hex 不存在 key**，共 ≥120 个请求（控制在低 QPS）：
     - 预期全部返回 **404 `NoSuchKey`**（`Code=NoSuchKey`），响应为 XML 错误体、**不含任何图片字节**；
     - **注意**：公共读下不存在的 key 返回 404 是正常行为，不是配置失败；验证“不可枚举”的含义是攻击者无法从已知 key 推导出另一个真实 key，且不能列举桶，而不是要求不存在对象返回 200 或必为 403。
   - 再抽 10 个不存在随机 key 带 `Referer: https://evil.invalid/` 请求：预期 **403 `0003-00000503`**（防盗链层就拒绝，同样不泄露内容）。
   - 匿名 `GET /?list-type=2&prefix=assets/v2/`：预期 **403**（无法直接列出全部随机 key）。
3. **历史顺序 key 按负责人选定策略验收（二选一，不混测）**：
   - **选 R1（接受历史残余风险）**：确认负责人已在执行单签字知悉“`assets/YYYY/MM/{ms}-{seq}` 旧 key 在公共读下匿名直链可命中 200、可被猜测”，报告将其列入已知风险而非“不可枚举通过项”。
   - **选 R2（历史旧 key 私有化保护）**：核对已迁移旧对象显式设置了 Object ACL=`private`（用管理凭证 `GetObjectAcl` 抽查与全量清单核对）；则匿名直链请求旧顺序 key 必须 **403**（即使带白名单 Referer 也 403），而对应的 `/oss-file/<旧key>` 代理链接在过渡期仍 **200**（代理有签名鉴权），新随机公开副本直链 200。

#### V3｜历史链接切换、一致性与代理过渡验证

1. 抽样 ≥30 个已发布在用的图片（Logo、轮播、商品主图、分类图标、详情富文本图、弹窗图）：
   - 对比 `<代理URL>` 与 `<映射直链URL>` 完整 GET 字节的 **SHA256 完全一致**、图片解码宽高一致；
   - 在 H1 开启到 100% 后，递归扫描 §3.3 R4 列出的 C 端/后台接口返回 JSON 与 HTML `src`：除明确白名单中的外部 URL 外，本桶图片均为 OSS 直链（H1 映射模式），不再残留 `https://test3.aition.xin/oss-file/`；若选 H2，则按实际改到的范围统计直链覆盖率，未覆盖部分明确记录仍走代理。
2. 映射幂等与边界测试：`normalize_asset_url` 对已是直链 URL、外部 CDN 域名、非本桶相似域名 `rust-b2c-hope-1227.evil.com`、包含相似字符串的正文文本均**不修改**。
3. **代理旧链接四种 Referer 回归**：对抽样 `/oss-file/` URL 分别不带 Referer、带 `https://test3.aition.xin/`、带本 AppID `servicewechat` Referer、带 `https://evil.invalid/` 请求，与变更前快照记录的状态一致（过渡期目标均为 **200/206**）。若配完防盗链后代理突然对某类请求 403，说明代理回源用了签名 URL 且受防盗链影响，立即检查代理上游 `Referer` 处理或恢复原 `GetBucketReferer`，不带病进入下一档。
4. 头像展示与直传回归：已有头像 URL 可加载；新上传一张头像走完整 `wx.uploadFile` 流程，新 `avatar_url` 可正常显示。

#### V4｜缩略图生效（仅阶段 B 执行）

1. 对两档参数 URL 分别 `curl -sS -D headers -o out.bin`：
   - HTTP 200；WebP 档 `Content-Type` 为 `image/webp` 且文件头为 `RIFF....WEBP`；回退档 `Content-Type` 与原格式匹配；
   - 用图片解码工具读取尺寸：列表档 ≤480×480，详情档 ≤1080×4800；小于目标尺寸的图未被放大（`limit_1` 生效）；
   - **原图未变**：不带参数的同一对象直链再次下载，字节 SHA256 与阶段 A 原图 SHA256 完全一致，证明缩略处理没有覆盖原对象；
   - 同一 URL 请求第 2 次仍返回相同字节数与正确 `Content-Type`。
2. 特殊样本：EXIF Orientation=6 和 8 的实拍图经 `auto-orient,1` 后方向正向且宽高比符合预期（不因先 resize 后转正导致缩错边）；带透明通道 PNG 转 WebP 在深色/浅色背景下检查 alpha 保留；超官方尺寸线的样本走预定回退直链而非 4xx/5xx。
3. 若创建了图片样式：`?x-oss-process=style/list_v1` 与对应参数式返回尺寸与 `Content-Type` 一致；确认**原图保护开关为关闭**（开启会导致裸原图 403，若误开立即关闭并用裸原图 URL 验证恢复 200）。
4. 按 §6.4 输出体积对比实测表（含 `B_i`、`T_i`、`S_total`、P50/P95、失败样本明细），不达标档位不开全量。

#### V5｜小程序真机加载验证（开发者工具通过不算验收通过）

**准备**：
- 微信公众平台 `downloadFile`、`uploadFile`、`request` 合法域名已保存并截图留档；核对无显式 `:443`、无路径后缀、无 IP、无父域通配。
- 微信开发者工具**关闭**「开发环境不校验请求域名、TLS 版本及 HTTPS 证书」；手机端**关闭**小程序“开发调试”模式（用正式体验版二维码进入）。
- 因为当前仓库 `miniprogram/src` **没有调用** `wx.downloadFile`、`wx.getImageInfo`、`wx.previewImage`，除验证现有页面 `<image>`/`<rich-text>` 外，需用一个**仅部署在 test3 测试分支的一次性探针页**（不进生产发布范围）调用这三个 API 分别打真实 OSS 直链 URL，并记录 `statusCode`、`tempFilePath`、失败 `errMsg`。

**设备与网络矩阵（最小集）**：

| 客户端 | 渲染/版本覆盖 | 网络 | 必测场景 |
|---|---|---|---|
| 微信开发者工具 | 记录基础库版本；分别切 WebView 与 Skyline（若项目配置支持 Skyline） | 办公网 | 首页轮播/图片块、商品列表/详情、`detail_html` `<rich-text>`、探针页 `wx.downloadFile` / `wx.getImageInfo` / `wx.previewImage`（默认参数） |
| iOS 真机 ≥1 台 | 记录 iOS 版本、微信版本、基础库版本 | Wi-Fi + 移动数据各一轮 | 同上全部页面真机滑动浏览；探针页预览、下载；长按下图片（若有保存交互需先下载/权限） |
| Android 真机 ≥2 台（不同厂商/屏幕密度 DPR） | 记录 Android/微信/基础库版本，至少一台验证 WebP 默认解码 | Wi-Fi + 4G/5G 各一轮 | 同上；高 DPR 屏看列表 480 档清晰度是否可接受、详情 1080 档文字清晰度 |

**探针页 API 预期结果**：
- 域名已配且防盗链兼容时：`wx.downloadFile` 回调 `success` 且 `statusCode=200`、`tempFilePath` 非空可读文件；`wx.getImageInfo` 成功返回 `width/height/path`；`wx.previewImage`（不传 `referrerPolicy`）默认 `no-referrer` 正常全屏显示，再传 `referrerPolicy:'origin'` 也正常显示；把 OSS 域名从 `downloadFile` 临时去掉做反向验证（需管理员批准改后台且改后恢复）确认 `wx.downloadFile` 确实被域名校验拦截，以证明不是在调试豁免下假通过。
- 现有 `<image>` 若加载 WebP 档出现 HTTP 200 但 `bind:error`：判定为客户端 WebP 解码问题，立刻按 §6.2 切该场景回退档或补 `webp` 属性，不要误判为网络/域名问题。
- 头像上传反向验证：在未开调试模式下执行一次头像 `wx.uploadFile`，若报 `uploadFile:fail url not in domain list`，说明 `uploadFile` 合法域名漏配了 `ticket.upload_url` 的 host，补齐后删除小程序重进再测。

#### V6｜核心交易与后端健康回归（证明改图不碰坏商城主链路）

- `/healthz` 持续 200 且 `"db":"up"`；`shop-api` 重启后无持续 ERROR 日志（查看日志时过滤敏感信息）。
- 后台：登录、商品列表/编辑保存（用测试商品，不改动正式在售业务数据）、上下架测试商品、装修保存/发布到测试页、素材上传与删除（仅本次创建的测试素材）。
- 交易冒烟（在 test3 隔离测试账号/测试商品上按现有 e2e 口径）：下单、库存扣减、订单查询、售后/退款幂等回归（按质量负责人指定的核心冒烟脚本执行，不重复发明交易压测）。
- 性能与带宽：对比变更前后 ECS 公网出带宽 P95/峰值、API `/mp/products` 与首页接口 P95/P99（由现有监控读取，不新造负载压测；如需压测另按 S11 独立授权流程审批），确认图片流量从 ECS 剥离且 API 延迟无异常上升。

#### 若执行回滚演练：验证 §3.3 R1–R8 全部通过
记录实测恢复用时与所有 RB-V1..RB-V7 证据；回滚演练未完整通过前，禁止进入正式 100% 放量。

### 7.5 灰度停止线（任一触发立即停止放量并执行预案）

> 下表数值为建议默认停止线，执行单必须由负责人确认或改写为明确数值后生效。

| 类别 | 触发条件（建议默认） | 触发后立即动作 |
|---|---|---|
| **P0 权限失控** | 匿名 `ListObjects` 返回 200；匿名 PUT/DELETE/改 ACL 返回 2xx；发现非公开前缀或敏感文件可被匿名直链 200 读取 | **立即按 §3.4 E1 把 ACL 改回 `private` 并清除公共 Policy Allow**（不等常规 R3），随后按 E4–E6 处置；上报负责人 |
| 防盗链误伤 | 白名单内任一合法客户端场景出现 `0003-00000503` 或 `0003-00000501` 且可稳定复现；或直链图片请求 403 比例超过同批请求 **1%** 且非测试构造流量 | 立即停止扩大灰度；单点规则写错则回退上一步已验证 Referer XML（H-StrictApp → H-Base → 变更前快照）；若快速改配置后 5 分钟内未恢复，走常规回滚 R3–R4 |
| 图片破图/加载失败 | 核心页面（首页、商品列表、详情、装修页）对比代理基线出现“代理 200 而直链非 200/解码失败”的 URL 比例 >**0.5%**，或任一核心页面首屏关键图必现破图 | 把 C-2 映射开关降回上一稳定比例或 `off`（H1 秒级/进程配置回退无需改桶 ACL）；H2 下恢复 env 代理基址并重启 `shop-api` |
| 上传链路故障 | 新上传票据签发、PostObject 或 complete 连续失败 **3 次**（排除客户端主动传坏图测试），或上传成功率 <**99%**（样本 ≥50） | 检查是否误改 `OSS_ENDPOINT`/CORS/Bucket Policy；立即关闭直链相关变更或回退应用版本；桶权限如受影响先恢复 ACL/Policy 快照 |
| 后端/API 健康 | `/healthz` 非 200 或 API 5xx 比例 >**1%** 持续 3 个监控采样周期，或 `shop-api` 重启后反复崩溃 | 回退上一版本应用制品（不经 `deploy.sh`、不跑数据库迁移回滚）；确认核心交易恢复 |
| 代理兜底失效 | 过渡期 `/oss-file/` 抽样返回非 200（尤其代理上游鉴权失效） | 若直链已正常，先保持/扩大直链下发让客户端脱离坏代理（但不得删除代理对象）；若直链与代理双受损，按安全/非安全路径回滚到最近已知良好组合并上报 |
| 流量/费用异常 | 桶小时级外网流出流量 >前 7 天同小时基线 **3 倍** 且持续超过约定观察窗口（默认 15 分钟）；或图片处理量突增超阈值；或费用中心预算告警达负责人设定紧急阈值 | 先暂停灰度增量；确认为盗刷/参数攻击时，阶段 B 参数攻击立即关闭缩略图参数下发，盗链流量攻击且监控确认异常持续则执行常规回滚或安全紧急回滚（P0 费用失控按获批预案止损） |

---

## 8. 需负责人确认的最小决策包（确认方案 ≠ 授权执行）

负责人已选定方案 C，以下不再讨论“要不要做方案 C”，只确认落地参数与残余风险边界。**所有项在批准执行窗口前确认即可；未确认前一律停在预检，不执行任何配置或代码变更**（未确认的后果就是本方案不执行，不会对环境造成新增风险）。

| 决策编号 | 要决定什么 | 选项 A / B（含对体验、成本、工作量/审批、风险的影响） | 推荐 | 最迟决策点与未决定后果 |
|---|---|---|---|---|
| **D-1 公开读落地方式** | 桶 ACL 还是前缀 Bucket Policy | **A**：Bucket ACL=`public-read`（真正“桶公共读”，默认继承对象全部公开；体验一致、改动少、回滚改 ACL；若桶有私有/孤儿文件风险最大）。**B**：ACL 保持 `private` + 仅公开前缀 `oss:GetObject` 的 Bucket Policy（非公开前缀更安全，回滚只回 Policy；但仍会公开 `assets/*` 内孤儿，且需负责人认可对方案 C 字面“桶公共读”的收窄）。 | **默认 A，但附硬停止条件**：预检若发现非公开前缀且未获隔离/清理授权，必须停下改报 B，绝不硬开 A | 阶段 0 盘点完成、进入窗口前；未定则不执行 |
| **D-2 防盗链首轮档位** | 空 Referer 与 servicewechat 白名单宽度 | **A**：H-Base（`AllowEmptyReferer=true` + `test3` + `https://servicewechat.com/`，防误伤最好，但所有带 servicewechat Referer 的小程序都能命中白名单；依赖随机 key+监控）。**B**：H-StrictApp（只放本 AppID 目录 + `test3`，非空 Referer 收得更窄，但未实测裸根前若真机发裸根会破图；或首轮保持防盗链原配置不切白名单，观察后再开） | **首轮 A（或首轮不动原防盗链、黑盒测完再开 A）**；跑过真机矩阵且确认无裸根后再评估切 H-StrictApp | 阶段 A2 前；未定则保持变更前防盗链快照不开启新规则，只做受控测试对象验证 |
| **D-3 随机 key 与历史切换代码前置** | 是否批准 C-1（128 位随机 key）与 C-2/H1（读时映射开关）的小后端版本开发审批 | **A**：批准 C-1 + H1 作为 A0 前置（随机文件名真正落地；历史 URL 出口统一可切、可按比例灰度、回滚零 DB 回写；需要新增一个后端开发/测试/质量复核批次与单独发布审批，工作量大于纯改 env，不承诺具体天数）。**B**：只批 C-1 随机 key，不批 H1（新上传随机且新上传直链，存量大多仍走代理，带宽收益打折、无按用户比例灰度）。**C**：只改 env（不满足“随机文件名”，不推荐） | **A（若目标坚持图片不经 ECS 与随机文件名）**；若负责人本次想最快试直链可先批 C-1 + H2 过渡，但要接受存量仍走 ECS | A0 开发立项前；未定则不进入任何 OSS 策略变更（纯桶测试性验证也不做全量放量） |
| **D-4 历史顺序 key 可枚举残余风险** | 历史 `timestamp-seq` key 怎么办 | **R1**：接受 test3 历史顺序 key 在公共读后仍可能被猜到（无额外迁移工作量与存储开销；风险是攻击者可能顺着已知 key 枚举旧素材，公共读带宽放大拉取速度；仅适用于确认历史素材全部允许公开）。**R2**：历史对象复制到 `assets/v2/<128bit随机>` 公开 key，旧 key 显式保持 Object ACL=`private`（匿名直链旧 key 403），建立 `public_key` 映射并靠 `/oss-file/` 签名代理继续兜住旧代理链接（公开直链不可枚举最彻底；需要迁移/映射表开发、DB 变更审批与过渡期双份存储费用，回滚复杂度上升） | test3 非敏感数据选 **R1（需负责人明示接受）**；若桶内历史图含不可枚举要求的内容则必须 **R2**（另行方案细化与审批） | 阶段 A1 开公共读之前；未定则不开公共读（这是硬门禁） |
| **D-5 小程序下载域名路线** | OSS 官方域名直链还是自有备案子域名 | **A**：先用 `https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`（无 DNS/证书变更；HTTPS 阿里云托管；备案方面微信后台能否直接添加该三级子域以实时校验为准，未实测）。**B**：自有已备案子域（备案可控、品牌一致；需绑定 CNAME、上传 OSS 证书、验证续期，且修改 `OSS_PUBLIC_BASE_URL` 与微信域名清单；新增配置工作量与域名证书维护责任） | 先在获批窗口由管理员尝试 **A** 的微信后台域名校验；若微信校验拒绝再转 **B** | 阶段 A3 配置微信后台域名前；若 A 被拒且 B 未就绪，则直链下载域名门禁不满足，只保留已完成验证的部分，不强推未备案域配置 |
| **D-6 P0 安全事件紧急止血预授权** | 泄露/匿名写权限失控时 SRE 能否先把 ACL 改回 private 再立即上报 | **批准**：P0 止损快，几秒内断掉直链匿名访问，代价是直链在 URL 切回代理前短暂 403。**不批准**：必须先联系到负责人再动手，沟通期间泄露/费用损失可能继续扩大 | **批准**（仅限目标桶 `rust-b2c-hope-1227` ACL 改 private、移除本次公共 Policy Allow 的止血动作，不含删对象、不含改共享入口） | 签署执行单时；未勾选视为“不预授权”，执行人必须先请示 |

**给负责人的一句可直接回复示例（仅确认方案默认参数，不触发执行）**：

> “确认方案 C 方案文档默认组合为 D-1A（预检无私有残留才开桶 public-read）、D-2 首轮 H-Base（AllowEmptyReferer=true）、D-3A（C-1 128 位随机 key + H1 读时映射开关，另行走开发审批与测试验收）、D-4 R1（test3 接受历史顺序 key 可枚举残余风险）、D-5 先试 OSS 官方域名、D-6 批准仅限 ACL 改私有与撤公共 Policy 的紧急止血预授权；本次仍只批准方案定稿，代码开发、桶配置与微信后台变更均待我另行下达执行窗口和版本授权。”

---

## 附录 A：证据、代码位置与官方参考链接

### A.1 仓库与部署配置证据（只读）

- 当前工作区代码基线：`c256b8754b458c3b7a9e97bce8c6cb7f12ce2298`（本文件为本次唯一新增方案文档；未改任何既有代码或项目基线文档）。仓库在编写期间分支指针由环境外部从初始任务分支切到 `trae/agent-9dfb24faa5935ca1`，HEAD 仍为 `c256b87`，本方案未执行任何 `git checkout`/`git switch`/提交操作。
- 关键代码与配置位置（相对仓库根目录）：
  - `crates/infra/src/oss.rs:19-26,28-61`（`OssConfig` 与 `from_env` 读取 `OSS_ENDPOINT`/`OSS_BUCKET`/`OSS_PUBLIC_BASE_URL` 等，`public_base_url` 去除末尾 `/`）、`92-112`（`bucket_base` 与 `object_url`）、`157-198`（`presigned_post`：policy 条件在 `163-170`，表单字段在 `187-193`，`upload_url` 拼接在 `176-186`）、`223-234`（`public_url` 实现）；`OssGateway` trait 定义在 `crates/domain/src/asset.rs:834`
  - `crates/infra/src/config.rs:252-275`（启动校验 `OSS_ENDPOINT`/`OSS_BUCKET` 格式）、`crates/infra/src/config.rs:432-435` 与 `crates/infra/src/oss.rs:347-358`（单测样例 `hope-assets-prod`/`hope-assets`/`oss-cn-hangzhou`，非 test3 配置）、`.env.example:25-32`（模板占位）
  - `crates/infra/src/asset/service.rs:13`（`ID_SEQ` 初值 1，同时被 `generate_idempotency_key` 与 `generate_object_key` 递增）、`517-527`（`assets/YYYY/MM/{ms}-{seq}` key 生成）、`581-591,638-653`（按 `idempotency_key` 查 `upload_task` 并复用已有 `object_key` 或生成新 key）、`802-846,860,887`（complete 校验失败只 `mark_task_failed` 不删 OSS 对象；成功取 `public_url` 插入 `asset` 表 `url` 列）、`1413`（picker 返回 `row.url`）、`1250-1272`（软删满 30 天 `purge_asset` 才 `delete_object`）、`1758-1770`（`resolve_assets_on` 直接读 `asset.url` 列）
  - `crates/domain/src/asset.rs:11-20,55,114-122,190-212,383`（5MB 上传上限、512KB 解码前缀、票据 900 秒、软删保留 30 天、允许扩展名 `kind_from_filename`、尺寸解析只查宽高 >0，`validate_completed_object` 完整校验，未设最大像素限制）
  - `crates/domain/src/user.rs:32,252`（`AVATAR_OBJECT_PREFIX="user-avatar"` 与前缀规则）、`crates/infra/src/settings/crypto.rs:155-158`（`generate_token` 用 `OsRng`）、`crates/infra/src/user/service.rs:935-940`（取 `&token[..24]` 拼 `user-avatar/{user_id}/{24hex}.{ext}`）
  - `crates/infra/src/product/catalog.rs:645-666,850-860,912-928`（商品 URL 快照与乐观锁 `version = version + 1`）、`crates/infra/src/product/mp.rs:35-43,243,346-348`（分类 `image_url` 与商品 `main_image_url`/`image_urls`/`detail_html` 直接下发）
  - `crates/infra/src/decoration/service.rs:421-434,1455,2305,2318,2437-2454,3130`（已发布快照读取、`prepare_blocks` 中 `enrich_asset_urls`、店铺 `logo_url` 读取与快照/手填 URL 保存、`enrich_asset_urls` 函数）
  - `admin-web/src/views/ProductEditView.vue:425`（商品详情 HTML 插入 `<p><img src="${item.url...}" data-asset-id=...>`）、`admin-web/src/views/DecorationEditorView.vue:490` 与 `admin-web/src/views/DecorationTermsView.vue:175`（装修富文本与条款富文本插入 `a.url`）
  - `admin-web/src/components/assets/AssetThumb.vue:39-46`（`<img :src="src">`），调用处 `admin-web/src/views/AssetCenterView.vue:844` 与 `admin-web/src/components/assets/AssetPickerDialog.vue:504`（传 `:src="item.url"`，即直接用原图 URL 展示缩略图）；`admin-web/src/stores/assetUpload.ts:67-80`（PostObject `FormData` 表单字段提交）
  - `miniprogram/src/api/user.ts:125-129`（头像 `wx.uploadFile` 直传 `ticket.upload_url`）、`miniprogram/src/pages/product/detail.wxml:35-37,83,115`（详情轮播 `<image>`、`<rich-text>` 与规格弹层主图）、`miniprogram/src/pages/index/index.wxml:56-70,100-101,147`（轮播、图片块、富文本、`extraImages`、弹窗图）
  - 远端部署分支 `trae/agent-eec899ae31477994` commit `41e5d4cda266e60ef2e29a69bc39c462b5bccb39` 的 `deployment-plan/deploy-test3/deploy.sh`（行号按该提交原件核对）：
    - 第 `59` 行 `DEFAULT_OSS_ENDPOINT="https://oss-cn-beijing.aliyuncs.com"`、第 `60` 行 `DEFAULT_OSS_BUCKET="rust-b2c-hope-1227"`；`OSS_PUBLIC_BASE_URL` 在环境变量与旧 `.env` 均未提供时，于第 `366-369` 行默认拼为 `https://${OSS_BUCKET}.${oss_host}`（即 `https://rust-b2c-hope-1227.oss-cn-beijing.aliyuncs.com`）；
    - 第 `373` 行注释明确“仅展示提示，不探测/不修改桶 ACL”；第 `356-358` 行明确覆盖优先级为“外部环境变量 > 旧 `.env` > `DEFAULT_OSS_*`”；
    - Caddy 站点片段在第 `1477-1534` 行：`header` 块（`1482-1487`）下发 HSTS、`X-Content-Type-Options "nosniff"`、`Referrer-Policy "strict-origin-when-cross-origin"` 并 `-Server`；反代块（`1493-1527`）以 `header_up Host {host}` 等头转发至 `127.0.0.1:8080`；末尾（`1529-1533`）为静态 `file_server` 与 `try_files {path} /index.html`；**没有 `/oss-file/`**；
    - 第 `54` 行 `KEEP_CADDY` 默认 `1`；第 `1540-1553` 行逻辑显示：同域名站点块冲突会报错退出，而 `KEEP_CADDY=0` 会重写整个 Caddyfile，脚本自身警告此举会导致 `1224/1221` 或其他项目站点不再由 Caddy 提供服务——进一步印证绝不能用重跑 `deploy.sh` 做回滚；
    - 本地只读评审归档原件 SHA256：`original-41e5d4c-deploy.sh.baseline` = `31e7465b256c21d53c4a97f38190b6d1c9d53cbcf089901fef1efea67f77b39f`（评审工作副本含评审加注，`deploy.sh` SHA256 = `16a295639b3a9a34b6b3b0ba2addbff6059d6299e11a12975c15b21358a93425`，以远端 commit 原件基线哈希为准）。

### A.2 阿里云官方文档

- [Bucket ACL（private / public-read / public-read-write，继承与阻止公共访问）](https://help.aliyun.com/zh/oss/user-guide/oss-bucket-acl)
- [Object ACL（非 default 时优先级高于 Bucket ACL）](https://help.aliyun.com/zh/oss/user-guide/object-acl)
- [Bucket Policy（工作原理、Principal `*` + Condition 对 Owner 生效、显式 Deny 优先）](https://help.aliyun.com/zh/oss/user-guide/oss-bucket-policy/)
- [OSS 授权语法与元素](https://help.aliyun.com/zh/oss/user-guide/authorization-syntax-and-elements)
- [阻止公共访问（优先级、关闭后恢复已有公共权限、IsPublic 判定）](https://help.aliyun.com/zh/oss/user-guide/block-public-access)
- [防盗链工作原理与白/黑名单、空 Referer、通配符说明](https://help.aliyun.com/zh/oss/user-guide/verify-hotlink-protection)（备用入口：https://help.aliyun.com/zh/oss/hotlink-protection/ ）
- [PutBucketReferer（完整 XML 字段、覆盖语义、20KB 上限）](https://help.aliyun.com/zh/oss/developer-reference/putbucketreferer)
- [错误码 0003-00000501（空 Referer 拒绝、签名 URL 受防盗链限制、Authorization Header 豁免、非白名单返回 0003-00000503）](https://help.aliyun.com/zh/oss/user-guide/0003-00000501)
- [图片处理概述（参数顺序、样式上限 50、处理限制、费用项与处理 QPS）](https://help.aliyun.com/zh/oss/user-guide/overview-17/)
- [图片缩放参数（lfit/fill/limit、l/s、16,384 与像素上限）](https://help.aliyun.com/zh/oss/user-guide/resize-images-4)
- [格式转换（format,webp、顺序建议、16,383 原图宽高原图限制）](https://help.aliyun.com/zh/oss/user-guide/convert-image-formats-2)
- [质量变换（Q 绝对质量与 q 相对质量、PNG quality 无效）](https://help.aliyun.com/zh/oss/user-guide/adjust-image-quality)
- [自适应方向 auto-orient](https://help.aliyun.com/zh/oss/user-guide/auto-rotate-4)
- [图片样式](https://help.aliyun.com/zh/oss/user-guide/image-styles)
- [原图保护（只放样式/签名 URL、对公共 ACL 生效而不对 Bucket Policy 公开生效、公测说明）](https://help.aliyun.com/zh/oss/user-guide/protect-source-images)
- [流量费用（NetworkOut、4xx/5xx 不计流量费、内网 Endpoint）](https://help.aliyun.com/zh/oss/traffic-fees)
- [数据处理费用（ProcessImgSize 按原图实际大小计费）](https://help.aliyun.com/zh/oss/data-processing-fees)
- [请求费用（2xx/3xx 计费，4xx/5xx 不计）](https://help.aliyun.com/zh/oss/api-operation-calling-fees)
- [实时 OSS 日志查询（SLS 计费边界、7 天免费条件、关闭不自动删 Project）](https://help.aliyun.com/zh/oss/user-guide/real-time-log-query)

### A.3 微信官方文档

- [小程序网络使用说明（服务器域名配置流程、HTTPS/ICP 备案、不支持父域与 IP、`:443` 端口陷阱、Referer 固定格式、证书要求、跳过域名校验）](https://developers.weixin.qq.com/miniprogram/dev/framework/ability/network.html)
- [`image` 组件（WebP 属性默认 false、WebView 属性列表）](https://developers.weixin.qq.com/miniprogram/dev/component/image.html)
- [`wx.downloadFile`（网络 GET、header 不能设置 Referer）](https://developers.weixin.qq.com/miniprogram/dev/api/network/download/wx.downloadFile.html)
- [`wx.uploadFile`（multipart POST、header 不能设置 Referer）](https://developers.weixin.qq.com/miniprogram/dev/api/network/upload/wx.uploadFile.html)
- [`wx.previewImage`（`referrerPolicy` 默认 `no-referrer`）](https://developers.weixin.qq.com/miniprogram/dev/api/media/image/wx.previewImage.html)
- [`wx.getImageInfo`（网络图片需先配置 download 域名）](https://developers.weixin.qq.com/miniprogram/dev/api/media/image/wx.getImageInfo.html)

