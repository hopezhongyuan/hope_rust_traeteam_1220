# e2e 运行说明与种子超管复现（09 真实会话）

09 设置模块合入后，所有 `/admin/*` 接口只认 `Authorization: Bearer <后台会话令牌>`（伪造的 `x-operator-id` / `x-permissions` 已失效，内部接口使用 `x-service-token` 且不得用于前端）。`e2e/verify.mjs` 与 `e2e/seed-demo.mjs` 均通过真实 `/admin/auth/login` 获取超管令牌。

数据库迁移只预置 5 个角色与 41 个权限点，不内置任何管理员账号；后端亦未提供超管初始化接口，因此在**本地 / 隔离测试库**中需用 SQL 写入一条 `admin_user`（`is_super = 1`）。密码使用 **Argon2id** 哈希、手机号使用 **AES-256-GCM** 加密 + SHA-256 哈希索引，格式与 `crates/infra/src/settings/crypto.rs` 完全一致，无需修改 `crates/`。

> 仅用于本地或隔离测试环境。生产超管初始化请走受控运维流程，勿复用示例密码。

---

## 小程序生产构建命令与地址 / mock 桥隔离（`miniprogram/dist/`）

`miniprogram/dist/` 只作为**生产构建产物**（`project.config.json` 的 `miniprogramRoot`），必须显式注入后端地址；不再内置硬编码 `127.0.0.1:8080`：

```bash
# 单构建小程序生产 dist/
MINIPROGRAM_API_BASE_URL="https://api.example.com" npm run build --workspace=miniprogram

# 或一次构建 admin-web + 小程序生产 dist/
MINIPROGRAM_API_BASE_URL="https://api.example.com" npm run build
```

变量与行为说明：

- **`MINIPROGRAM_API_BASE_URL`（生产构建必填）**：小程序 API 基础地址，须为合法的 `http://` 或 `https://` 绝对 URL（生产/真机应使用已备案 HTTPS 域名）；不得以 `/` 以外形式拼接 query/hash，不得为 `127.x`、`localhost`、`::1` 回环地址，也不得指向本地 mock 桥路径。未提供或校验失败时，`scripts/build.mjs` 立即以非零码退出并清理未完成的 `dist/`，错误信息明确提示缺少 `MINIPROGRAM_API_BASE_URL`。
- **地址注入方式**：`src/config.ts` 只声明编译期占位标识 `__MINIPROGRAM_API_BASE_URL__`；`scripts/build.mjs` 编译后把该标识替换为经校验的生产 URL 字面量写入 `dist/config.js`。
- **开发/预览默认本地地址**：浏览器预览命令 `npm run dev:mp-preview`（或 `npm run dev --workspace=miniprogram`）由 `vite.preview.config.ts` 在内存编译中注入 `MINIPROGRAM_API_BASE_URL || API_PROXY_TARGET || http://127.0.0.1:8080`，不写入 `dist/`。原生微信开发者工具若直接加载 `dist/`，同样需传入一个非回环的开发域名执行上述生产构建命令。
- **本地 mock 支付回调桥隔离**：模拟回调桥中间件仅存在于 `vite.preview.config.ts`；模拟微信确认支付后的回调触发逻辑仅存在于 `preview/main.ts`（捕获预览壳收到的 `/pay` mock 预支付响应后调用本地桥）。`src/utils/payFlow.ts` 只调用 `wx.requestPayment` 并轮询服务端订单终态，生产源码不引用桥 URL。
- **构建后扫描断言**：每次生产构建自动执行 `miniprogram/scripts/scan-dist.mjs`（也可单独运行 `node miniprogram/scripts/scan-dist.mjs` 复扫现有 `dist/`），逐文件（含二进制 ASCII）检查 `127.0.0.1`、`localhost`（不区分大小写）、`__local-mock`、本地 mock 回调桥标识、mock 开关标识（如 `ENABLE_MOCK`/`USE_MOCK`/`MOCK_PAY_ENABLED`）和未替换占位标识；命中任意一项即打印命中文件与规则、清理 `dist/` 并以非零码退出。负向自检命令：`env -u MINIPROGRAM_API_BASE_URL npm run build --workspace=miniprogram`（预期失败）。

---

## 1. 前置条件

1. PostgreSQL 17 已启动，可执行 `psql`；Python 3.10+；依赖 `argon2-cffi` 与 `cryptography`（下方提供免安装临时环境的 `uv run` 命令，也可自行 `pip install argon2-cffi cryptography`）。
2. 已完成数据库迁移（超管角色 `super_admin` 必须存在）：

```bash
export MIGRATION_DATABASE_URL="postgres://postgres:postgres@127.0.0.1:5432/hope_dev"
export DATABASE_URL="$MIGRATION_DATABASE_URL"
cargo run --bin migrate
```

3. **与后端进程环境一致**：若启动 `shop-api` 时设置了非空 `PHONE_ENCRYPTION_KEY` 或自定义了 `PASSWORD_HASH_MEMORY_KIB` / `PASSWORD_HASH_ITERATIONS` / `PASSWORD_HASH_PARALLELISM`，执行下方种子脚本时必须使用同一组环境变量（未设置时脚本默认与后端一致：开发兜底密钥 `hope-dev-phone-encryption-key-change-me` 的 SHA-256 作为 AES 密钥，Argon2id `m=19456, t=2, p=1`）。

---

## 2. 一键生成并写入种子超管（默认 `13800000001` / `AdminPass1`）

默认账号密码可通过 `SEED_ADMIN_PHONE`、`SEED_ADMIN_PASSWORD`、`SEED_ADMIN_NAME` 覆盖。脚本幂等：同一手机号重复执行会重置为给定密码、启用账号并清除锁定与强制改密标记，便于 e2e 反复重跑。

```bash
SEED_DATABASE_URL="postgres://postgres:postgres@127.0.0.1:5432/hope_dev" \
SEED_ADMIN_PHONE="13800000001" \
SEED_ADMIN_PASSWORD="AdminPass1" \
uv run --quiet --with argon2-cffi --with cryptography python - <<'PY'
import base64, hashlib, os, re, subprocess
from argon2.low_level import hash_secret, Type
from cryptography.hazmat.primitives.ciphers.aead import AESGCM

phone = os.environ.get('SEED_ADMIN_PHONE', '13800000001').strip()
password = os.environ.get('SEED_ADMIN_PASSWORD', 'AdminPass1')
name = os.environ.get('SEED_ADMIN_NAME', '系统超管').strip()
db_url = (os.environ.get('SEED_DATABASE_URL') or os.environ.get('MIGRATION_DATABASE_URL') or os.environ.get('DATABASE_URL')).strip()

assert re.fullmatch(r'1[3-9]\d{9}', phone), f'手机号格式无效: {phone}'
assert 8 <= len(password) <= 20 and re.search(r'[a-z]', password) and re.search(r'[A-Z]', password) and re.search(r'\d', password), \
    '密码需 8-20 位且含大小写字母与数字'

# 1) Argon2id 密码哈希（PHC 字符串，参数与后端 env_u32 默认值一致）
m = int(os.environ.get('PASSWORD_HASH_MEMORY_KIB', '19456'))
t = int(os.environ.get('PASSWORD_HASH_ITERATIONS', '2'))
p = int(os.environ.get('PASSWORD_HASH_PARALLELISM', '1'))
pwd_hash = hash_secret(password.encode(), os.urandom(16), time_cost=t, memory_cost=m, parallelism=p, hash_len=32, type=Type.ID).decode()
# 说明：os.urandom(16) 为随机盐；argon2-cffi 会输出标准 PHC 字符串（base64 无填充），与后端 argon2 crate 完全兼容。

# 2) 手机号 AES-256-GCM 密文（v1:<nonce_hex>:<cipher+tag_hex>）与 SHA-256 phone_hash（与后端 phone_key_from_str 对齐）
raw_key = os.environ.get('PHONE_ENCRYPTION_KEY', '').strip()
if not raw_key:
    key = hashlib.sha256(b'hope-dev-phone-encryption-key-change-me').digest()
elif len(raw_key) == 64 and re.fullmatch(r'[0-9a-fA-F]{64}', raw_key):
    key = bytes.fromhex(raw_key)
else:
    try:
        decoded = base64.b64decode(raw_key, validate=True)
        key = decoded if len(decoded) == 32 else hashlib.sha256(raw_key.encode()).digest()
    except Exception:
        key = hashlib.sha256(raw_key.encode()).digest()

nonce = os.urandom(12)
ct = AESGCM(key).encrypt(nonce, phone.encode(), None)
cipher_text = f'v1:{nonce.hex()}:{ct.hex()}'
phone_hash = hashlib.sha256(phone.encode()).hexdigest()
phone_masked = f'{phone[:3]}****{phone[-4:]}'

sql = f"""
INSERT INTO admin_user (
  name, phone_cipher, phone_hash, phone_masked, password_hash, password_history,
  role_id, is_super, status, must_change_password, failed_count, created_by
)
SELECT '{name}', '{cipher_text}', '{phone_hash}', '{phone_masked}', '{pwd_hash}', '[]'::jsonb,
       id, 1, 1, 0, 0, 1
FROM role WHERE code = 'super_admin'
ON CONFLICT (phone_hash) DO UPDATE SET
  name = EXCLUDED.name,
  phone_cipher = EXCLUDED.phone_cipher,
  phone_masked = EXCLUDED.phone_masked,
  password_hash = EXCLUDED.password_hash,
  role_id = EXCLUDED.role_id,
  status = 1,
  must_change_password = 0,
  failed_count = 0,
  locked_until = NULL,
  updated_at = now();
"""
subprocess.run(['psql', db_url, '-v', 'ON_ERROR_STOP=1', '-q'], input=sql, text=True, check=True)
print(f'种子超管已就绪: {phone}（密码见 SEED_ADMIN_PASSWORD，默认 AdminPass1）')
PY
```

如果没有 `uv`，先用虚拟环境安装依赖后把上面 Python 代码块保存为脚本运行即可：

```bash
python3 -m venv /tmp/seed-venv && /tmp/seed-venv/bin/pip install argon2-cffi cryptography
# 然后用 SEED_DATABASE_URL=... /tmp/seed-venv/bin/python seed_admin.py 执行上面同一段 Python 代码
```

验证登录（`shop-api` 需已启动且与脚本使用相同的数据库和 `PHONE_ENCRYPTION_KEY`）：

```bash
curl -s -X POST http://127.0.0.1:8080/admin/auth/login \
  -H 'content-type: application/json' \
  -d '{"phone":"13800000001","password":"AdminPass1"}'
# 期望返回 200，包含 token、must_change_password=false、user.is_super=true
```

---

## 3. `E2E_ADMIN_PHONE` / `E2E_ADMIN_PASSWORD` 用法

`e2e/verify.mjs` 和 `e2e/seed-demo.mjs` 默认使用 `13800000001` / `AdminPass1`；若种子脚本使用了自定义手机号或密码，运行前导出同名环境变量即可：

```bash
export API_BASE_URL="http://127.0.0.1:8080"        # 后端地址（默认即此）
export ADMIN_URL="http://127.0.0.1:5173"           # admin-web 地址（默认即此）
export E2E_ADMIN_PHONE="13800000001"
export E2E_ADMIN_PASSWORD="AdminPass1"

# 1. 可选：通过真实登录后的 Bearer 令牌写入分类与商品演示数据（脚本也会读取 ADMIN_PHONE/ADMIN_PASSWORD，未设则用 E2E_*）
node e2e/seed-demo.mjs

# 2. 跑完整 54 项基础浏览器 e2e（需本机 Chrome；非 /opt/google/chrome/chrome 时设 CHROME_BIN）
npm run test:e2e
```

注意事项：

- `verify.mjs` 中业务接口辅助函数 `apiJson` 在收到 401 时会自动重新登录刷新超管令牌；浏览器端登录态存放在 `sessionStorage`，退出登录即调 `/admin/auth/logout` 使服务端会话立即失效。
- e2e 的 403 与锁定用例会**自行通过 API 创建临时子账号**（随机手机号）并触发真实 5 次失败锁定/超管解锁，不会消耗种子超管的失败计数；`e2e` 本身不直接写数据库（唯一不经过接口的初始化仅为本地超管种子写入）。
- 基础断言还依赖库中存在可用分类/商品演示数据（先跑 `seed-demo.mjs`）以及若干尺寸合规的素材行（`asset` 表）。隔离新库首次跑通素材选择器断言前，需先通过 05 上传流程或等价素材数据准备 `width=height>=800` 且 `bytes<=5MB` 的 jpg/png/webp 素材。
- 完整跑完后请勿将 `e2e` 临时子账号当作真实账号复用；测试账号密码仅在当次运行内存中使用。

---

## 4. 02 用户模块前端补充 e2e（含在 `npm run test:e2e` 内）

`e2e/verify.mjs` 基础 **54 项**通过后继续执行 `e2e/user02-verify.mjs` 的 **25 项** 02 用例，合计 **79 项**，结果统一写入 `artifacts/e2e-results.json`，截图位于 `artifacts/screenshots/`。

- 基础新增：`O-05-01` 素材预览无「替换原图」入口/提示且 0 PATCH；`O-02-04` `/assets/default-avatar.png` 在 5173 与 5174 均返回真实 `image/png`（96×96、≤5KB）。
- 后台：09 真实登录会话、`/admin/user` 列表筛选/前缀/昵称/ID/分页、空/骨架/首屏失败/刷新失败保留列表、详情脱敏与按权限查看全量（403 + 审计）、无 `user:write`/`user:phone:read`/`user:read` 权限表现与 403 页、禁用/启用与重复禁用 409、后台积分/余额流水与 404/重试、C 端与后台令牌隔离。
- 小程序（5174 预览）：协议独立勾选、伪造/重放 code `CODE_INVALID`、手机号授权取消与解密失败不占号、`is_new_user` 进资料页与跳过默认态、已绑 openid 免手机号直登、退出撤销 token、同号换绑 409 确认与旧 openid 重绑、头像 2MB/1:1/昵称 2–20 校验与 OSS 直传、资料保存回传 `version`，与真实后端发生旧版本 409 后明确提示并刷新最新资料、再带新版本重试成功（`D-02-02`）、积分 20+5 与获得/消耗筛选、余额幂等与按元展示、首屏/第 2 页流水失败保留重试、手动续期与 401 自动刷新轮换旧 token 失效、禁用独立联系客服页。
- 模拟与本地环境前提：后端需以 `WECHAT_ADAPTER=mock` 与非生产 `APP_ENV` 启动（微信侧为模拟登录口径，非真实微信联调）；e2e 通过内部契约写入测试流水，请求头 `x-service-token` 取 `E2E_SERVICE_TOKEN`（其次 `SERVICE_API_TOKEN`，本地默认 `local-e2e-service-token-2026`），需与后端 `SERVICE_API_TOKEN` 一致；头像直传使用后端配置的 `OSS_*`，未配置真实云 OSS 时可在本地运行 OSS PostObject 兼容存储服务联调。
- 375 预览 02 深链：`#u1`（登录）、`#u2`（完善资料）、`#u3`（个人中心）、`#u4`（积分明细）、`#u5`（余额明细），或 `#/pages/login/index` 等完整路径；既有 `#m1–#m4` 仍指向 01 分类/商品页面。预览工具栏提供 mock openid、模拟手机号、授权结果模式及 02 故障注入选项。

## 5. 03 订单前端补充 e2e（含在 `npm run test:e2e` 内）

`e2e/verify.mjs` 在既有 **79 项**通过后继续执行 `e2e/order03-verify.mjs` 的 **19 项** 03 用例（合计 **98 项**）。其中 02 原「地址占位不跳转」断言在 03 地址簿上线后更新为「点击地址入口进入真实地址页并返回个人中心」，02 用例数不变。

- 后端启动需 `WECHAT_ADAPTER=mock` 与 `WECHAT_PAY_ADAPTER=mock`（仅非生产生效）。支付在浏览器中调后端 `/pay` 获取真实 JSAPI 预支付参数并调用 `wx.requestPayment`（预览 `wxShim` 模拟弹窗结果），随后由预览壳 `preview/main.ts` 请求本地 Vite 预览中间件 `/__local-mock/wechat-notify`（签名与加密实现见 `e2e/mock-wechat-notify.mjs`）构造符合官方 v3 协议的模拟回调，POST 到真实 `/mp/payments/wechat/notify` 验签入账。**这不是真实微信支付；触发逻辑只在预览壳，中间件只在 Vite 预览配置，小程序生产源码与 `dist/` 构建产物均不包含该桥。**
- 10 营销已实现：默认 `MARKETING_ADAPTER` 缺省（`internal`，进程内真实 10 网关）即可覆盖真实券创建/领取、券抵扣快照与 `COUPON_UNAVAILABLE` 409；`MARKETING_ADAPTER=http` 仅保留兼容外部/无状态 10 模拟 HTTP 服务（该模拟桩只识别固定假券 ID，不适用于真实券用例），`mock` 仅非生产无券路径。原 `order_no` 回滚复用导致旧 quote 缓存碰撞的后端风险已于 2026-12-25 修复，发号改为独立序列，口径见 TECH §13.5 第 18 条。04 佣金本地可用 `COMMISSION_ADAPTER=mock`。
- 375 预览 03 深链：`#o1` 确认订单、`#o2` 支付结果、`#o3` 订单列表、`#o4` 订单详情、`#o5` 取消订单、`#o6` 售后申请、`#o7` 售后进度、`#o8` 地址簿，也可直接用 `#/pages/order/...` 完整路径。工具栏「模拟支付弹窗结果」可选用户确认支付 / 取消支付 / 调起失败；异常注入新增订单列表与订单详情请求失败。

## 6. 04 分销员前端补充 e2e（含在 `npm run test:e2e` 内）

`e2e/verify.mjs` 在既有 **98 项**通过后继续执行 `e2e/dist04-verify.mjs` 的 **18 项** 04 用例（合计 **116 项**）。后端需以 `WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`DISTRIBUTION_WECHAT_ADAPTER=mock` 与非生产 `APP_ENV` 启动（支付回调为本地协议有效的模拟回调，分享参数来自后端 mock 适配器，均非真实微信联调）。

- 覆盖：后台佣金规则单品/分类批量与 409 `RATE_SUM_EXCEEDS` 保留原值、分销员搜索/详情返回保留筛选、启停/解绑与绑定日志、两级真实支付佣金流水/筛选/订单跳转/结算批次、提现审核/拒绝解冻/打款成功与失败重打/重复打款幂等、四权限码按钮禁用与真实 403 与缺 `distribution:read` 403 页、刷新失败保留列表；小程序成为分销员、mock 链接复制与分享卡片 mock 预览、商品详情带 `dist` 绑定/幂等/不换绑/自绑拦截、团队分栏、佣金明细筛选与故障重试、提现申请冻结与 409 `WITHDRAW_PENDING`、四态恢复。
- **T+7 额度前置**：T+7 结算无 HTTP 触发接口且测试时钟不可快进，04 用例通过 `psql` 仅对本轮新建专用分销员预置 `settled_commission` 作为可提现额度夹具（不写佣金流水或提现状态），之后的冻结、审核、拒绝、打款全部走真实接口。数据库连接取 `E2E_DATABASE_URL`（其次 `MIGRATION_DATABASE_URL` / `DATABASE_URL` / 本地默认 5432 `hope_dev`），`psql` 路径可用 `E2E_PSQL_BIN` 指定。用例结束在 `finally` 中自动下架并软删本轮测试商品、删除专用子分类，保证重复运行不污染 01 分页断言。
- 375 预览 04 深链：`#d1` 分销中心（可带 `?dist=推广码`）、`#d2` 我的团队、`#d3` 佣金明细、`#d4` 提现申请、`#d5` 提现记录、`#d6` 分享商品（也可 `#dist1`–`#dist6` 或 `#/pages/distribution/...` 完整路径）。为避免与 01 既有 `#m1–#m4` 冲突，04 不使用 `#m` 前缀。预览工具栏提供 04 页面入口与专属故障注入选项。

## 7. 06 装修前端补充 e2e（含在 `npm run test:e2e` 内）

`e2e/verify.mjs` 在既有 **116 项**通过后执行 `e2e/decoration06-verify.mjs` 的 **16 项** 06 用例（合计 **132 项**）。前置沿用本文 §1–§6（超管 `13800000001` / `AdminPass1` 或可覆盖环境变量、`WECHAT_ADAPTER=mock`、01 演示商品分类与若干 05 素材、本地 OSS 替身；`E2E_DATABASE_URL` 供清理脚本）。用例内自建 `E2E06*` 测试页面与独立上传 1 张专用素材，结束后自动软删清理（专用素材释放引用后软删，不污染活动素材池；测试失败时 `finally` 亦执行清理）。

- 覆盖：微页面新建草稿/首页内置保护与 `HOME_PAGE_PROTECTED`；编辑器增删排序、05 选图/01 选品选分类、富文本脚本过滤、2 秒自动保存与直接发布前自动落库；M3 发布 v1/v2 与草稿不改线上；A3 未发布徽标与线上快照对比；最近 5 版清理与 M4/M5 回滚、回滚到当前版本/不存在版本 400/404；单页 20 区块与页面 20 页上限；自动保存断网「草稿未保存」与恢复重试；`decoration:read`/`edit`/`publish`/`shop:manage` 权限分离与真实 403、失败操作日志；`idempotency_key` 幂等与 409 `PUBLISH_CONFLICT` 弹层同步重试；素材引用 +1、草稿∪线上引用保护与 05 删除 409 `ASSET_IN_USE` 弹层跳转装修编辑器；底部导航草稿/发布分离、1 个保存拒绝、第 6 个 M6 弹层不插入、缺图标 `ICON_REQUIRED`、超 6 字截断 warnings 与发布后小程序 4 tab；小程序首页按已发布渲染、下架商品跳过、券隐藏、草稿/下线 404 无泄露；主题 `#C8102E` 小程序价格与选中态即时换色及 `#GGGGGG` 保留原值、对比度警告；店铺信息即时更新与拨号、条款页切换；条款首次勾选 `login` 记录、真实 403 `TERMS_NOT_ACCEPTED` 引导不误判禁用、版本更新分别重同意 `version_update`、重复上报幂等、A8 筛选与空态、下单 403 门禁弹窗引导解除；A9 非破坏真实接口探测。
- 后台深链：`#dec-pages`、`#dec-editor?id=`、`#dec-preview?id=`、`#dec-nav`、`#dec-theme`、`#dec-shop`、`#dec-terms`、`#dec-consents`、`#dec-states`（亦支持 `#pages`/`#editor` 等短别名，`#states` 保留给 01 库存）。
- 375 预览 06 深链：`#dec1`–`#dec6`（首页微页面、店铺信息、条款页、首次登录、版本更新态、导航主题态），微页面完整路由 `#/pages/index/index?id={页面ID}`，首页 `#dec1`（注意 `#m1–#m6` 为 01 既有路由未占用）。


## 8. 09 平台参数前端补充 e2e（含在 `npm run test:e2e` 内）

`e2e/verify.mjs` 在既有 **190 项**（含 `OBS-07-06` 无 `analytics:read` 隐藏返回总览按钮断言）通过后继续执行 `e2e/platform09-verify.mjs` 的 **10 项**平台参数用例（合计 **200 项**，以 `artifacts/e2e-results.json` 实际 `passed` 为准）。

- 覆盖：菜单与路由 `platform:read`、权限树 42 节点（10 菜单 + 32 子）及 `platform:read` 勾选保存、3 组 9 字段掩码与来源徽标、自检「通过/失败/未验证」三态与禁用「已联通 / 支付可用」文案、私钥无查看/复制/下载入口与下载端点 404/405、本地格式与 PEM/RSA 位数/证书 30/7 天预警/过期拦截、保存中防重、保存失败已回滚与字段级错误定位、网络中断「结果待确认」与重新读取核对、高危变更二次确认、部分字段保存（自检 `overall=fail` 仅诊断不回滚）、显式空串 `EMPTY_VALUE` 与未接受别名拒绝、删除 `confirm=true` 与弹层确认词「确认删除」及回落 `env`/`missing`、非超管只读（可触发只读 `POST self-check` 且不写审计，PUT/DELETE 403 `SUPER_ADMIN_ONLY` 记失败审计）、无权限 GET/自检 403、审计入口跳转操作日志并带 `module=platform` 筛选且前后值不含明文/密文/序列号、篡改库内 `cipher_text` 后 GET/自检/保存 503 不回落 env 并验证清除损坏行后恢复（对齐需求 v0.7 与 TECH §22）。
- 环境前提：后端按 TECH §22 编译启动（非生产 `development` + `WECHAT_ADAPTER=mock` / `WECHAT_PAY_ADAPTER=mock` / `DISTRIBUTION_WECHAT_ADAPTER=mock`），本地隔离环境需为 AppID / AppSecret / APIv3 配置环境变量以便验证「删除后回落 env」与「篡改密文不回落 env」（本套件本地实测后端 env 示例：`WECHAT_APP_ID=wxenvapp1234`、`WECHAT_APP_SECRET` 为合法 Secret、`WECHAT_PAY_API_V3_KEY` 为 32 字节 ASCII）。数据库连接与 `psql` 同 §6（`E2E_DATABASE_URL`、`E2E_PSQL_BIN`）；SQL 仅用于篡改/清理测试专用 `platform_config` 密文夹具与清理临时角色引用，业务写入、删除、自检与读取全部走真实 HTTP 接口。

## 9. 11 购物车与商品限购前端补充 e2e（含在 `npm run test:e2e` 内）

`e2e/verify.mjs` 在原 **200 项**（含 OBS-07-06 基础断言）基础上新增：`analytics07-verify.mjs` 内 OBS-07-06 收口断言 **1 项**（无 `analytics:read` 时「返回来源页」不指向 overview、点击路径 overview 请求为 0，安全来源 `exports` 点击返回正常）与 `e2e/cart11-verify.mjs` **22 项**（含模块末尾 `pageerror` / `fontViolations` 汇总断言；未含下方 §10 前合计 **223 项**，全量以 `artifacts/e2e-results.json` 实际 `passed` 与 `fontViolations` 为准）。

- 覆盖：后台商品新建/编辑「每人限购」回填、`0–9999` 整数前端校验、`purchase_limit` 随创建/编辑保存、`GET/PUT/PATCH /admin/products/{id}/purchase-limit` 专用接口与列表「每人限购」列；小程序 M1–M8（购物车列表、空态、未登录态、失效置灰、一键清理二次确认、详情加购底栏、选规格加购弹层数量与库存/99/限购上限、列表单 SKU 直加与多规格弹层与售罄置灰）；勾选/全选服务端 `selected` 持久化、改量乐观更新与失败回滚、左滑删除与幂等重删及失败恢复、本机 50 款上限、未登录本地失效清理不调服务端、登录自动合并与结果摘要、同 `batch_id` 重放不翻倍、合并失败保留暂存与同批次重试、`登录后结算` 真实 mock 直登回跳合并、`source=cart` + `items[]` 多明细确认订单与下单成功按单清理购物车（未勾选保留）、停留确认订单期间并发库存不足 409 不删购物车、`PURCHASE_LIMIT_EXCEEDED`（`details` 剩余可购数）/ `CART_ITEM_NOT_FOUND` / `CART_RATE_LIMITED` 第 31 次 429 的具体提示。全部关键页执行 `auditVisual`（字号白名单 34/28/22/17/15/13/12/11/9.5/9 + 无 emoji）与截图。
- 深链与预览工具：375 深链 `#cart`（或 `#/pages/cart/index`）直达购物车，工具栏「11 购物车（#cart）」按钮可直接进入；预览故障注入下拉新增 `cart_load_fail`（列表加载失败整页重试）、`cart_qty_fail`（改量回滚）、`cart_remove_fail`（删除恢复）、`cart_merge_fail`（合并失败保留暂存重试）、`cart_add_fail`、`cart_select_fail`、`cart_clear_fail`（均仅在 `preview/` 预览壳生效，生产 `dist/` 不含故障注入逻辑）。左滑手势在预览壳通过标准 `touchstart/touchmove/touchend` 事件分发支持。
- 环境注意：购物车写接口按用户 30 次/分钟限流，各用例组使用独立 C 端测试用户避免跨组触发限流（`CART_RATE_LIMITED` 用例显式构造第 31 次写请求）；测试商品在 `finally` 中下架并软删，测试账号间数据隔离。后端需为包含 `TECH.md` §23 购物车与多明细下单接口的版本。

## 10. B 方案：导航 `cart` 类型与共享底部栏（含在 `npm run test:e2e` 内）

`e2e/nav-cart-verify.mjs` 在 `cart11-verify.mjs` 之后执行，新增 **4 项**浏览器端到端断言，全量 `npm run test:e2e` 合计 **227 项**（实测以 `artifacts/e2e-results.json` 的 `passed` 与 `fontViolations` 为准）：

- 后台「底部导航」类型下拉出现「购物车」（`cart`），选中后不渲染目标 ID 下拉、提示「跳转站内购物车」，草稿实时预览与发布确认本地预检同步通过，并通过 UI 真实发布。
- `/api/nav` 返回已发布 `cart` 项；小程序首页与分类、商品列表、购物车、我的四页读取同一组已发布导航项（文案、类型、图标一致），高亮分别按页面类型/分类目标匹配；分类页高亮分类、购物车页高亮购物车、我的页高亮我的。
- 从首页及分类/列表/我的点击底栏购物车均通过 `reLaunch` 进入 `/pages/cart/index`，无「未配置跳转目标」或旧「未开放」toast；四页底栏复用 `.mtab`（高 62px、文字 9.5px、图标 21px），375 画布不横向溢出，且 `fontViolations=0`。
- 发布含购物车导航后真实加购 1 件，列表/分类底栏购物车角标通过现有 `getCartBadgeText` / 购物车汇总同步为 `1`。11 购物车 M8 用例适配「已发布导航不含购物车时不渲染该 tab」的新规则：始终核对服务端购物车有效件数，并在 cart tab 存在时核对底栏角标 DOM。
- 拦截 `/api/nav` 返回服务端无发布配置的 `fallback=true` 载荷及模拟接口失败，四页均回退本地默认四项「首页 / 分类 / 购物车 / 我的」，角标沿用页面现有 `cartBadgeText`。用例 `finally` 恢复原已发布导航与草稿。

### 上线顺序风险（必须遵守）

统一后分类、商品列表、购物车、我的四页的底栏与首页一样**以已发布导航为准**。负责人当前线上导航只有 4 项且不含购物车，若先发新版小程序而不先改导航，这四页会立即按旧发布项渲染，分类等页面将暂时看不到购物车入口（服务端无发布配置回退项也含购物车，但已有 4 项发布导航时不会触发回退）。因此必须严格按以下顺序发布：

1. **先部署支持 `cart` 链接类型的后端与新版 `admin-web`**（否则后台保存/发布 `cart` 会被后端以 `400 LINK_INVALID` 拒绝）。
2. **在后台把「购物车」设为一个底部导航项（`cart`）并点击「发布导航」**，确认公开 `/api/nav` 返回 `fallback=false` 且包含 `link.type === "cart"`。
3. **最后再发布新版微信小程序**（不加 `app.json` 原生 `tabBar`，所有底栏跳转统一 `wx.reLaunch`）。

回滚时先回退小程序版本，再按需恢复旧后台导航；不要在未给后端升级前强写 `cart` 导航。

## 11. 六项界面与文案快修 e2e（含在 `npm run test:e2e` 内）

`e2e/quickfix-verify.mjs` 在既有套件之后追加 **8 项**浏览器断言（全量通过数以 `artifacts/e2e-results.json` 的 `passed` 与 `fontViolations` 为准）：

- 左侧一级菜单第 9 项为「数据」，并同步 `docs/design/admin-nav-redesign.html` 侧栏示例与 `docs/product/design-index.html` 索引。
- 后台装修预览与小程序装修轮播在多张图时显示小圆点、切换后选中态同步，单张图不显示圆点，且不再以 `1 / 3` 数字替代圆点。
- 「我的」社区行图标与底部导航社区默认图标同源 `/assets/icons/chat.svg`、非白色描边且真实加载成功。
- 商品详情底栏「店铺」进入 `pages/shop/index`；店铺未配置或明确返回未配置时显示「店铺信息暂未配置」空态而非报错，不再弹「店铺装修模块未开发」。
- 购物车页正常加载且无 `onLoad` / `guestUnchecked` 警告（非简单 `Set` 值移入 `onLoad` 内初始化）。
- 佣金编辑、分类批量与本地预检统一为两位小数百分比输入（`0.00%`–`100.00%`），底层仍提交整数 bps，弹窗无 `BP` / `/ 10000` 文案且合计显示百分比。
- 积分规则主区显示「每消费 1 元返 X 积分」与 80 元示例，仅保留 1 个每元积分/百分比输入；`ratio_tenths` 等技术字段收在默认收起的「高级」折叠内。

上述页面均执行 `auditVisual` 字号与 emoji 检查，全量要求 `fontViolations=0`。
