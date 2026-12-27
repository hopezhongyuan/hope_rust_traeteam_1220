#!/usr/bin/env bash
# =============================================================================
# HOPE 商城 test3 一键部署脚本（可重复执行 / 幂等）
#
# 目标机：阿里云 ECS（4C8G / 3M 起），root 执行；域名 test3.aition.xin。
# 基线：https://github.com/hopezhongyuan/hope_rust_traeteam_1220 （公开仓库）
#
# 重要说明：
#   - 本脚本不含任何真实凭据。OSS AccessKey 只从环境变量或交互式隐藏输入读取。
#   - 默认假定 OSS 桶走「公共读」试部署路径（需负责人在 OSS 控制台手工设置，
#     脚本不会、也不会尝试修改桶权限）。若保持私有桶，请手动配置 CDN 回源域名
#     并通过 OSS_PUBLIC_BASE_URL 传入 CDN 地址，详见 README.md / FIRST_BOOT.md。
#   - 已有数据库、已有 .env、已有 admin_user/业务数据不会被覆盖或删除。
#   - 不触碰 hope_rust_traeteam_1224 / hope_rust_traeteam_1221。
#   - 生产首次启动需要平台参数（9 项）；空库且 env 为空会启动失败。本脚本在
#     首次部署时自动写入「临时引导占位 env」，待后台保存全部 9 项后重跑本脚本
#     会自动移除引导块并重启；手工移除步骤见 FIRST_BOOT.md。
# =============================================================================

set -Eeuo pipefail
export PATH="/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"

# ============================ 可覆盖参数 ============================
DOMAIN="${DOMAIN:-test3.aition.xin}"
EXPECTED_IP="${EXPECTED_IP:-8.152.204.21}"
REPO_URL="${REPO_URL:-https://github.com/hopezhongyuan/hope_rust_traeteam_1220.git}"
GIT_REF="${GIT_REF:-main}"

DEPLOY_USER="${DEPLOY_USER:-hope}"
APP_DIR="/opt/hope"
SRC_DIR="$APP_DIR/src"
RELEASES_DIR="$APP_DIR/releases"
CURRENT_LINK="$APP_DIR/current"
TOOLS_DIR="$APP_DIR/tools"
ETC_DIR="/etc/hope"
ENV_FILE="$ETC_DIR/shop-api.env"
MIGRATE_ENV_FILE="$ETC_DIR/migrate.env"
# 本项目独立 Redis 实例（不改系统 Redis / 不与其他项目共用）；端口可用 HOPE_REDIS_PORT 覆盖
REDIS_PORT="${HOPE_REDIS_PORT:-6380}"
REDIS_CONF_DIR="/etc/hope-redis"
REDIS_CONF="$REDIS_CONF_DIR/redis.conf"
REDIS_DATA_DIR="/var/lib/hope-redis"
REDIS_UNIT="/etc/systemd/system/hope-redis.service"

LOG_DIR="/var/log/hope"
RUN_ID="$(date -u +%Y%m%dT%H%M%SZ)"
DEPLOY_LOG="$LOG_DIR/deploy-$RUN_ID.log"
BUILD_LOG="$LOG_DIR/build-$RUN_ID.log"

DB_NAME="${DB_NAME:-hope_test3}"
DB_HOST="127.0.0.1"
DB_PORT="5432"

KEEP_CADDY="${KEEP_CADDY:-1}"          # 1=保留现有 Caddyfile 其他站点（默认）；0=备份后仅保留本项目站点
ENABLE_SWAP="${ENABLE_SWAP:-0}"        # 4C8G 默认不创建 swap；需要时设 ENABLE_SWAP=1
SWAP_SIZE_MB="${SWAP_SIZE_MB:-2048}"

# OSS：Endpoint / Bucket 预填；AccessKey 仅运行时输入或环境变量；PublicBase 默认直连 OSS 域名
DEFAULT_OSS_ENDPOINT="https://oss-cn-beijing.aliyuncs.com"
DEFAULT_OSS_BUCKET="rust-b2c-hope-1227"
OSS_ENDPOINT="${OSS_ENDPOINT:-}"
OSS_BUCKET="${OSS_BUCKET:-}"
OSS_ACCESS_KEY_ID="${OSS_ACCESS_KEY_ID:-}"
OSS_ACCESS_KEY_SECRET="${OSS_ACCESS_KEY_SECRET:-}"
OSS_PUBLIC_BASE_URL="${OSS_PUBLIC_BASE_URL:-}"

# 可选：公开仓库无需 token；设置后脚本自动走 askpass，不把 token 写入 URL/文件
GITHUB_TOKEN="${GITHUB_TOKEN:-}"

# 超管：已有 super_admin 则自动跳过；没有则创建（脚本生成口令，仅 root 600 文件可读）
ADMIN_PHONE="${ADMIN_PHONE:-}"
ADMIN_PASSWORD="${ADMIN_PASSWORD:-}"

# 可选镜像（服务器访问外网慢时使用；默认官方源）
NPM_REGISTRY="${NPM_REGISTRY:-}"
RUSTUP_INIT_URL="${RUSTUP_INIT_URL:-https://sh.rustup.rs}"
NODE_SOURCE_URL="${NODE_SOURCE_URL:-https://deb.nodesource.com/setup_22.x}"
if [ -n "${RUSTUP_DIST_SERVER:-}" ]; then export RUSTUP_DIST_SERVER; fi
if [ -n "${RUSTUP_UPDATE_ROOT:-}" ]; then export RUSTUP_UPDATE_ROOT; fi

# 系统级 Rust 路径
RUSTUP_HOME_SYS="/usr/local/rustup"
CARGO_HOME_SYS="/usr/local/cargo"

# ============================ 全局状态（仅路径/计数，不含密钥） ============================
CURRENT_STAGE="初始化"
LAST_ELAPSED=0
MIGRATE_BUILD_SECONDS=0
SHOP_BUILD_SECONDS=0
NPM_CI_SECONDS=0
ADMIN_BUILD_SECONDS=0
HELPER_BUILD_SECONDS=0
PREVIOUS_RELEASE=""
OSS_MODE="unknown"
ADMIN_STATUS="未检查"
ADMIN_INITIAL_FILE=""
PLATFORM_DB_COUNT=0
DB_WAS_EXISTING=0
DB_BACKUP_PATH=""
CADDY_BACKUP=""
ASKPASS_FILE=""
TMP_FILES=()
OS_ID="unknown"
OS_LIKE=""
PKG="unknown"

# ============================ 日志 / 错误定位 ============================
mkdir -p "$LOG_DIR"
chmod 0755 "$LOG_DIR"
umask 022
: > "$DEPLOY_LOG"
: > "$BUILD_LOG"
chmod 0600 "$DEPLOY_LOG" "$BUILD_LOG"

log() {
  printf '[%s] %s\n' "$(date -u '+%H:%M:%S')" "$*" | tee -a "$DEPLOY_LOG"
}

die() {
  local msg="${1:-未知错误}"
  printf '[%s] ERROR [阶段=%s] %s\n' "$(date -u '+%H:%M:%S')" "$CURRENT_STAGE" "$msg" | tee -a "$DEPLOY_LOG" >&2
  printf '定位：部署日志=%s；命令/构建输出=%s\n' "$DEPLOY_LOG" "$BUILD_LOG" >&2
  printf '已停止；未删除已有数据或配置。修复后直接重新执行本脚本即可（幂等）。\n' >&2
  exit 1
}

cleanup() {
  if [ -n "${ASKPASS_FILE:-}" ] && [ -f "$ASKPASS_FILE" ]; then rm -f "$ASKPASS_FILE" || true; fi
  local f
  for f in "${TMP_FILES[@]:-}"; do
    [ -n "$f" ] && [ -f "$f" ] && rm -f "$f" || true
  done
}

on_error() {
  local rc=$? line=${BASH_LINENO[0]:-?}
  printf '[%s] ERROR [阶段=%s] 第 %s 行命令失败（退出码 %s）\n' "$(date -u '+%H:%M:%S')" "$CURRENT_STAGE" "$line" "$rc" >&2
  printf '定位：部署日志=%s；命令/构建输出=%s\n' "$DEPLOY_LOG" "$BUILD_LOG" >&2
  printf '请截图上面 20 行 + 构建日志最后 50 行（如为构建失败）发给研发；已有数据未删除。\n' >&2
  exit "$rc"
}

trap on_error ERR
trap cleanup EXIT

begin_stage() {
  CURRENT_STAGE="$1"
  STAGE_STARTED=$SECONDS
  log "===== $CURRENT_STAGE ====="
}

end_stage() {
  log "----- $CURRENT_STAGE 完成（$((SECONDS - STAGE_STARTED))s） -----"
}

# 运行命令并把完整输出写入 BUILD_LOG；失败时打印最后 50 行并停止。
run_logged() {
  local label="$1"
  shift
  local start=$SECONDS rc=0
  log ">>> $label"
  trap - ERR
  set +e
  "$@" >>"$BUILD_LOG" 2>&1
  rc=$?
  set -e
  trap on_error ERR
  LAST_ELAPSED=$((SECONDS - start))
  if [ "$rc" -ne 0 ]; then
    log "!! $label 失败（退出码 $rc，耗时 ${LAST_ELAPSED}s）。以下是最后 50 行输出："
    tail -n 50 "$BUILD_LOG" | tee -a "$DEPLOY_LOG" >&2 || true
    die "$label 失败"
  fi
  log "<<< $label 完成（${LAST_ELAPSED}s）"
}

# 以受限部署用户执行命令（不修改仓库，不使用登录 shell）
as_hope() {
  local -a envs=(
    "HOME=$APP_DIR"
    "CARGO_HOME=$APP_DIR/.cargo"
    "RUSTUP_HOME=$RUSTUP_HOME_SYS"
    "NPM_CONFIG_CACHE=$APP_DIR/.npm"
    "CARGO_HTTP_TIMEOUT=600"
    "CARGO_NET_RETRY=5"
    "PATH=/usr/local/cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
  )
  if [ -n "${RUSTUP_DIST_SERVER:-}" ]; then envs+=("RUSTUP_DIST_SERVER=$RUSTUP_DIST_SERVER"); fi
  if [ -n "${RUSTUP_UPDATE_ROOT:-}" ]; then envs+=("RUSTUP_UPDATE_ROOT=$RUSTUP_UPDATE_ROOT"); fi
  if [ -n "${NPM_REGISTRY:-}" ]; then envs+=("NPM_CONFIG_REGISTRY=$NPM_REGISTRY"); fi
  # 显式移除 CARGO_BUILD_JOBS，确保 cargo build --release 按 4 核默认并行、不加额外限制
  runuser -u "$DEPLOY_USER" -- env -u CARGO_BUILD_JOBS "${envs[@]}" "$@"
}

# PostgreSQL 管理命令（本机 peer，以 postgres 系统用户执行）
psql_admin() {
  runuser -u postgres -- psql -X -v ON_ERROR_STOP=1 "$@"
}

# ============================ 文件 / 环境变量工具 ============================
env_get() {
  local key="$1" file="$2"
  [ -f "$file" ] || return 0
  awk -v k="$key" 'BEGIN{FS="="} $1==k {sub(/^[^=]*=/, ""); v=$0} END{if (v != "") print v}' "$file"
}

# 保留文件中其他行，只更新/追加指定 key=value（0600；不打印值）
set_env_kv() {
  local file="$1" key="$2" value="$3" tmp
  tmp="$(mktemp "${file}.tmp.XXXXXX")"
  TMP_FILES+=("$tmp")
  if [ -f "$file" ]; then
    awk -v k="$key" -v v="$value" '
      BEGIN { done=0 }
      $0 ~ ("^[[:space:]]*" k "=") {
        if (!done) { print k "=" v; done=1 }
        next
      }
      { print }
      END { if (!done) print k "=" v }
    ' "$file" > "$tmp"
  else
    printf '%s=%s\n' "$key" "$value" > "$tmp"
  fi
  chmod 0600 "$tmp"
  mv -f "$tmp" "$file"
  chmod 0600 "$file"
}

backup_file() {
  local file="$1" dir="$2" base dst
  [ -f "$file" ] || return 0
  mkdir -p "$dir"
  chmod 0700 "$dir" 2>/dev/null || true
  base="$(basename "$file")"
  dst="$dir/${base}.${RUN_ID}.bak"
  cp -a "$file" "$dst"
  chmod 0600 "$dst" 2>/dev/null || true
  printf '%s' "$dst"
}

is_url() { [[ "$1" =~ ^https?://[^[:space:]]+$ ]]; }

normalize_oss_endpoint() {
  local v="$1"
  if [[ "$v" =~ ^https?:// ]]; then printf '%s' "${v%/}"; else printf 'https://%s' "${v%/}"; fi
}

# 64-hex 或 base64 编码的 32 字节
is_valid_32byte_key() {
  local v="$1" n=0
  [[ "$v" =~ ^[0-9a-fA-F]{64}$ ]] && return 0
  n="$(printf '%s' "$v" | base64 -d 2>/dev/null | wc -c || true)"
  n="${n//[[:space:]]/}"
  [ "$n" = "32" ]
}

prompt_text() {
  local key="$1" desc="$2" secret="$3" def="${4:-}" val=""
  if [ ! -t 0 ]; then
    printf ''
    return 0
  fi
  if [ "$secret" = "1" ]; then
    read -r -s -p "请输入 $key（$desc，输入不回显）: " val || true
    printf '\n' >&2
  elif [ -n "$def" ]; then
    read -r -p "请输入 $key（$desc；回车使用默认值 $def）: " val || true
  else
    read -r -p "请输入 $key（$desc）: " val || true
  fi
  val="$(printf '%s' "$val" | sed 's/^[[:space:]]*//; s/[[:space:]]*$//')"
  if [ -z "$val" ]; then val="$def"; fi
  printf '%s' "$val"
}

# 解析输入：环境变量 > 已有 .env > 交互输入（可选默认值）
resolve_value() {
  local key="$1" desc="$2" secret="$3" def="${4:-}" cur old val
  cur="${!key:-}"
  old=""
  if [ -f "$ENV_FILE" ]; then old="$(env_get "$key" "$ENV_FILE")"; fi
  if [ -n "$cur" ]; then
    val="$cur"
  elif [ -n "$old" ]; then
    val="$old"
  else
    val="$(prompt_text "$key" "$desc" "$secret" "$def")"
  fi
  val="$(printf '%s' "$val" | sed 's/^[[:space:]]*//; s/[[:space:]]*$//')"
  if [ -z "$val" ] && [ -n "$def" ]; then val="$def"; fi
  printf '%s' "$val"
}

# ============================ 预检 ============================
preflight() {
  CURRENT_STAGE="预检"
  if [ "${EUID:-$(id -u)}" -ne 0 ]; then die "必须使用 root 执行（sudo bash deploy.sh）"; fi
  if [ ! -r /etc/os-release ]; then die "无法读取 /etc/os-release，不支持的系统"; fi
  # shellcheck disable=SC1091
  . /etc/os-release
  OS_ID="${ID:-unknown}"
  OS_LIKE="${ID_LIKE:-}"
  case " ${OS_ID} ${OS_LIKE} " in
    *" debian "*|*" ubuntu "*) PKG="apt" ;;
    *" rhel "*|*" centos "*|*" fedora "*|*" alinux "*|*" anolis "*|*" rocky "*|*" almalinux "*) PKG="dnf" ;;
    *) die "不支持的发行版：ID=${OS_ID} ID_LIKE=${OS_LIKE}（支持 Debian/Ubuntu 或 RHEL 系）" ;;
  esac
  command -v systemctl >/dev/null 2>&1 || die "未找到 systemctl，需要 systemd 系统"
  [[ "$DB_NAME" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || die "DB_NAME 非法：仅允许字母/数字/下划线且不以数字开头"
  [[ "$DOMAIN" =~ ^[A-Za-z0-9.-]+$ ]] || die "DOMAIN 非法：$DOMAIN"
  [[ "$KEEP_CADDY" =~ ^[01]$ ]] || die "KEEP_CADDY 只能为 1（保留现有 Caddy 站点）或 0（备份后仅保留本项目站点）"
  [[ "$ENABLE_SWAP" =~ ^[01]$ ]] || die "ENABLE_SWAP 只能为 0 或 1"
  [[ "$SWAP_SIZE_MB" =~ ^[0-9]+$ ]] || die "SWAP_SIZE_MB 必须为数字"
  [[ "$REDIS_PORT" =~ ^[0-9]+$ ]] && [ "$REDIS_PORT" -ge 1024 ] && [ "$REDIS_PORT" -le 65535 ] || die "HOPE_REDIS_PORT/REDIS_PORT 非法（1024–65535）"
  [[ "$GIT_REF" =~ ^[A-Za-z0-9._/@-]+$ ]] || die "GIT_REF 含非法字符"

  local cpu mem_mb disk_mb
  cpu="$(nproc 2>/dev/null || echo '?')"
  mem_mb="$(awk '/MemTotal/{printf "%d", $2/1024}' /proc/meminfo 2>/dev/null || echo 0)"
  disk_mb="$(df -Pm / | awk 'NR==2{print $4}')"
  log "系统：${PRETTY_NAME:-$OS_ID}；CPU=${cpu}；内存≈${mem_mb}MiB；根分区可用≈${disk_mb}MiB；包管理器=${PKG}"
  log "目标：域名=$DOMAIN（预期 A 记录=$EXPECTED_IP）；仓库=$REPO_URL；ref=$GIT_REF；部署用户=$DEPLOY_USER；数据库=$DB_NAME"
  log "选项：KEEP_CADDY=$KEEP_CADDY；ENABLE_SWAP=$ENABLE_SWAP（默认 0，4C8G 不建 swap）；GITHUB_TOKEN=$([ -n "$GITHUB_TOKEN" ] && echo '已设置（不回显，公开仓库可不设）' || echo '未设置（公开仓库可直接 clone）')"
  if [ "$mem_mb" -gt 0 ] && [ "$mem_mb" -lt 3500 ]; then log "WARN: 内存小于 4G，构建可能较慢；可考虑 ENABLE_SWAP=1 重跑"; fi
  if [ "$disk_mb" -lt 4000 ]; then die "根分区可用空间不足 4GB（当前 ${disk_mb}MiB），无法安全构建 Rust/Node"; fi
  if [ "$disk_mb" -lt 8000 ]; then log "WARN: 根分区可用空间小于 8GB，构建后请注意磁盘；可清理 /opt/hope/src/target 后重跑"; fi

  if command -v getent >/dev/null 2>&1; then
    local resolved
    resolved="$(getent ahostsv4 "$DOMAIN" 2>/dev/null | awk '{print $1}' | sort -u | tr '\n' ' ' || true)"
    if [ -z "$resolved" ]; then
      log "WARN: 本机暂无法解析 $DOMAIN（可能 DNS 未生效或本机解析受限）；Caddy 自动 HTTPS 需要公网 A 记录指向 $EXPECTED_IP"
    elif ! printf ' %s ' "$resolved" | grep -q " ${EXPECTED_IP} "; then
      log "WARN: $DOMAIN 解析为 [$resolved]，与预期 $EXPECTED_IP 不一致；若确为当前服务器公网 IP 可继续，否则 Caddy 申请证书会失败"
    else
      log "DNS 预检：$DOMAIN → $resolved（包含预期 IP $EXPECTED_IP）"
    fi
  fi
}

# 收集/校验 OSS 输入（敏感值只来自环境变量或隐藏交互；绝不打印）
gather_oss_inputs() {
  CURRENT_STAGE="OSS 输入"
  # Endpoint / Bucket 预填；环境变量或已有 .env 可覆盖
  local old_endpoint old_bucket old_base old_id old_secret
  old_endpoint=""; old_bucket=""; old_base=""; old_id=""; old_secret=""
  if [ -f "$ENV_FILE" ]; then
    old_endpoint="$(env_get OSS_ENDPOINT "$ENV_FILE")"
    old_bucket="$(env_get OSS_BUCKET "$ENV_FILE")"
    old_base="$(env_get OSS_PUBLIC_BASE_URL "$ENV_FILE")"
    old_id="$(env_get OSS_ACCESS_KEY_ID "$ENV_FILE")"
    old_secret="$(env_get OSS_ACCESS_KEY_SECRET "$ENV_FILE")"
  fi

  if [ -n "${OSS_ENDPOINT:-}" ]; then :; elif [ -n "$old_endpoint" ]; then OSS_ENDPOINT="$old_endpoint"; else OSS_ENDPOINT="$DEFAULT_OSS_ENDPOINT"; fi
  if [ -n "${OSS_BUCKET:-}" ]; then :; elif [ -n "$old_bucket" ]; then OSS_BUCKET="$old_bucket"; else OSS_BUCKET="$DEFAULT_OSS_BUCKET"; fi
  if [ -n "${OSS_PUBLIC_BASE_URL:-}" ]; then :; elif [ -n "$old_base" ]; then OSS_PUBLIC_BASE_URL="$old_base"; fi

  # 交互模式允许修改 Endpoint/Bucket/PublicBase（给默认值）；非交互直接用默认
  if [ -t 0 ]; then
    OSS_ENDPOINT="$(prompt_text "OSS_ENDPOINT" "OSS Endpoint URL" 0 "$OSS_ENDPOINT")"
    OSS_BUCKET="$(prompt_text "OSS_BUCKET" "OSS Bucket 名称" 0 "$OSS_BUCKET")"
  fi
  OSS_ENDPOINT="$(normalize_oss_endpoint "$OSS_ENDPOINT")"
  if [ -z "$OSS_PUBLIC_BASE_URL" ]; then
    local oss_host="${OSS_ENDPOINT#https://}"; oss_host="${oss_host#http://}"; oss_host="${oss_host%%/*}"
    OSS_PUBLIC_BASE_URL="https://${OSS_BUCKET}.${oss_host}"
  fi
  if [ -t 0 ]; then
    OSS_PUBLIC_BASE_URL="$(prompt_text "OSS_PUBLIC_BASE_URL" "素材访问基址；试部署公共读请回车用默认 OSS 域名，私有桶+CDN 填 CDN 域名" 0 "$OSS_PUBLIC_BASE_URL")"
  fi
  # 根据最终 PublicBase 判断模式（仅展示提示，不探测/不修改桶 ACL）
  local oss_host_check="${OSS_ENDPOINT#https://}"; oss_host_check="${oss_host_check#http://}"; oss_host_check="${oss_host_check%%/*}"
  if [ "$OSS_PUBLIC_BASE_URL" = "https://${OSS_BUCKET}.${oss_host_check}" ] || [ "$OSS_PUBLIC_BASE_URL" = "http://${OSS_BUCKET}.${oss_host_check}" ]; then
    OSS_MODE="public-read-direct（OSS 直连域名；需负责人在 OSS 控制台将桶设为公共读）"
  else
    OSS_MODE="custom/CDN（自定义访问域名；若桶私有请确认已手工配置 CDN 回源）"
  fi

  # AK：只从环境变量/已有 .env/隐藏交互读取；缺失则明确报错
  if [ -z "${OSS_ACCESS_KEY_ID:-}" ]; then OSS_ACCESS_KEY_ID="$old_id"; fi
  if [ -z "${OSS_ACCESS_KEY_SECRET:-}" ]; then OSS_ACCESS_KEY_SECRET="$old_secret"; fi
  # 已有值非法时视为缺失（允许重新输入覆盖）
  if [ "${#OSS_ACCESS_KEY_ID}" -lt 8 ] || [[ "$OSS_ACCESS_KEY_ID" =~ [[:space:]] ]] || [[ "$OSS_ACCESS_KEY_ID" == *"<"* ]] || [[ "$OSS_ACCESS_KEY_ID" == *">"* ]]; then OSS_ACCESS_KEY_ID=""; fi
  if [ "${#OSS_ACCESS_KEY_SECRET}" -lt 8 ] || [[ "$OSS_ACCESS_KEY_SECRET" =~ [[:space:]] ]] || [[ "$OSS_ACCESS_KEY_SECRET" == *"<"* ]] || [[ "$OSS_ACCESS_KEY_SECRET" == *">"* ]]; then OSS_ACCESS_KEY_SECRET=""; fi
  if [ -z "$OSS_ACCESS_KEY_ID" ] && [ -t 0 ]; then
    OSS_ACCESS_KEY_ID="$(prompt_text "OSS_ACCESS_KEY_ID" "RAM 用户 AccessKey ID（输入不回显）" 1)"
  fi
  if [ -z "$OSS_ACCESS_KEY_SECRET" ] && [ -t 0 ]; then
    OSS_ACCESS_KEY_SECRET="$(prompt_text "OSS_ACCESS_KEY_SECRET" "RAM 用户 AccessKey Secret（输入不回显）" 1)"
  fi
  if [ -z "$OSS_ACCESS_KEY_ID" ] || [ -z "$OSS_ACCESS_KEY_SECRET" ]; then
    die "缺少 OSS_ACCESS_KEY_ID / OSS_ACCESS_KEY_SECRET。请交互运行本脚本，或在执行前 export OSS_ACCESS_KEY_ID='<RAM_AK_ID>' OSS_ACCESS_KEY_SECRET='<RAM_AK_SECRET>'；也可先写入 $ENV_FILE（root 600）后重跑。不要把 AccessKey 发到聊天/工单；Endpoint 默认 ${DEFAULT_OSS_ENDPOINT}，Bucket 默认 ${DEFAULT_OSS_BUCKET}。"
  fi

  # 校验（报错只报变量名，不回显值）
  is_url "$OSS_ENDPOINT" || die "OSS_ENDPOINT 格式非法（需要 http/https URL）"
  [[ "$OSS_BUCKET" =~ ^[A-Za-z0-9._-]{3,63}$ ]] || die "OSS_BUCKET 格式非法（3–63 位字母数字/._-）"
  [ "${#OSS_ACCESS_KEY_ID}" -ge 8 ] && [[ ! "$OSS_ACCESS_KEY_ID" =~ [[:space:]] ]] || die "OSS_ACCESS_KEY_ID 格式非法（至少 8 位且不含空白）"
  [ "${#OSS_ACCESS_KEY_SECRET}" -ge 8 ] && [[ ! "$OSS_ACCESS_KEY_SECRET" =~ [[:space:]] ]] || die "OSS_ACCESS_KEY_SECRET 格式非法（至少 8 位且不含空白）"
  is_url "$OSS_PUBLIC_BASE_URL" || die "OSS_PUBLIC_BASE_URL 格式非法（需要 http/https URL，例如 https://${OSS_BUCKET}.oss-cn-beijing.aliyuncs.com 或 https://cdn.example.com）"
  [[ "$OSS_PUBLIC_BASE_URL" != *"<"* && "$OSS_PUBLIC_BASE_URL" != *">"* ]] || die "OSS_PUBLIC_BASE_URL 仍是占位符，请填写真实域名"
  log "OSS 输入已就绪：Endpoint=$OSS_ENDPOINT；Bucket=$OSS_BUCKET；PublicBase=$OSS_PUBLIC_BASE_URL；模式=$OSS_MODE；AccessKey 已提供（不回显）"
  log "提示：脚本不会修改 OSS 桶权限。默认公共读直连路径需负责人在 OSS 控制台手工将 Bucket 设为公共读；若保持私有，请走 CDN 回源并设置 OSS_PUBLIC_BASE_URL 为 CDN 域名。"
}

# ============================ 系统依赖 ============================
ensure_caddy_binary() {
  if command -v caddy >/dev/null 2>&1; then
    log "Caddy 已存在：$(caddy version 2>/dev/null | head -n1)"
    return 0
  fi
  log "未发现 Caddy，尝试用系统包源安装 caddy（不覆盖已有 80/443 服务）"
  local rc=0
  trap - ERR
  set +e
  if [ "$PKG" = "apt" ]; then
    DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends caddy >>"$BUILD_LOG" 2>&1
  else
    dnf install -y caddy >>"$BUILD_LOG" 2>&1
  fi
  rc=$?
  set -e
  trap on_error ERR
  if ! command -v caddy >/dev/null 2>&1; then
    log "WARN: 系统源未能安装 Caddy（exit=$rc）。若 80/443 已由 Caddy 占用，请确认 /usr/bin/caddy 或 /usr/local/bin/caddy 在 PATH 中。"
    die "Caddy 2 未安装且自动安装失败；请先安装 Caddy 2（保留现有 80/443 服务）后重跑本脚本"
  fi
  log "Caddy 已安装：$(caddy version 2>/dev/null | head -n1)"
}

node_major() {
  node -v 2>/dev/null | sed -E 's/^v([0-9]+).*/\1/' || true
}

ensure_node() {
  local maj=0
  if command -v node >/dev/null 2>&1 && command -v npm >/dev/null 2>&1; then
    maj="$(node_major)"
  fi
  if [ "${maj:-0}" -ge 18 ]; then
    log "Node.js 已就绪：$(node -v)；npm $(npm -v)"
    return 0
  fi
  log "安装 Node.js >=18（当前：$(command -v node >/dev/null 2>&1 && node -v || echo '未安装')）"
  if [ "$PKG" = "apt" ]; then
    local tmp="/tmp/hope-nodesource-setup.$$.sh"
    TMP_FILES+=("$tmp")
    run_logged "下载 NodeSource 22 安装脚本" curl -fsSL "$NODE_SOURCE_URL" -o "$tmp"
    run_logged "执行 NodeSource 安装脚本" bash "$tmp"
    rm -f "$tmp"
    run_logged "安装 Node.js（NodeSource）" env DEBIAN_FRONTEND=noninteractive apt-get install -y nodejs
  else
    dnf module reset -y nodejs >>"$BUILD_LOG" 2>&1 || true
    dnf module enable -y nodejs:22 >>"$BUILD_LOG" 2>&1 || dnf module enable -y nodejs:20 >>"$BUILD_LOG" 2>&1 || true
    run_logged "安装 Node.js/npm（dnf）" dnf install -y nodejs npm
  fi
  maj="$(node_major)"
  if [ "${maj:-0}" -lt 18 ] || ! command -v npm >/dev/null 2>&1; then
    die "Node.js 仍需 >=18 且需 npm（当前：$(command -v node >/dev/null 2>&1 && node -v || echo 未安装)）；请检查网络或手工安装 Node 22 后重跑"
  fi
  log "Node.js 已安装：$(node -v)；npm $(npm -v)"
}

ensure_rust() {
  if [ -x "$CARGO_HOME_SYS/bin/cargo" ] && "$CARGO_HOME_SYS/bin/cargo" --version >/dev/null 2>&1; then
    log "Rust 已就绪（系统级）：$("$CARGO_HOME_SYS/bin/cargo" --version)"
    return 0
  fi
  if command -v cargo >/dev/null 2>&1 && cargo --version >/dev/null 2>&1; then
    local cpath; cpath="$(command -v cargo)"
    if [ "$cpath" != "/root/.cargo/bin/cargo" ]; then
      log "Rust 已就绪（系统 PATH）：$(cargo --version) @ $cpath"
      return 0
    fi
  fi
  log "安装 Rust stable（rustup，系统级 /usr/local；不改动 .bashrc；4 核构建不限制并行）"
  local installer="/tmp/hope-rustup-init.$$.sh"
  TMP_FILES+=("$installer")
  run_logged "下载 rustup 安装脚本" curl --proto '=https' --tlsv1.2 -fsSL "$RUSTUP_INIT_URL" -o "$installer"
  local -a envs=("RUSTUP_HOME=$RUSTUP_HOME_SYS" "CARGO_HOME=$CARGO_HOME_SYS")
  if [ -n "${RUSTUP_DIST_SERVER:-}" ]; then envs+=("RUSTUP_DIST_SERVER=$RUSTUP_DIST_SERVER"); fi
  if [ -n "${RUSTUP_UPDATE_ROOT:-}" ]; then envs+=("RUSTUP_UPDATE_ROOT=$RUSTUP_UPDATE_ROOT"); fi
  run_logged "安装 Rust stable toolchain" env "${envs[@]}" sh "$installer" -y --no-modify-path --profile minimal --default-toolchain stable
  rm -f "$installer"
  chmod -R a+rX "$RUSTUP_HOME_SYS" "$CARGO_HOME_SYS" 2>/dev/null || true
  if [ ! -x "$CARGO_HOME_SYS/bin/cargo" ]; then
    die "rustup 安装后未找到 $CARGO_HOME_SYS/bin/cargo；请检查网络（可 export RUSTUP_DIST_SERVER=https://rsproxy.cn RUSTUP_INIT_URL=... 后重跑）"
  fi
  log "Rust 已安装：$("$CARGO_HOME_SYS/bin/cargo" --version)"
}

ensure_postgres() {
  if [ "$PKG" = "apt" ]; then
    systemctl enable --now postgresql >>"$BUILD_LOG" 2>&1 || true
  else
    if [ ! -s /var/lib/pgsql/data/PG_VERSION ] && command -v postgresql-setup >/dev/null 2>&1; then
      run_logged "初始化 PostgreSQL 数据目录" postgresql-setup --initdb
    fi
    local svc=""
    svc="$(systemctl list-unit-files --type=service --no-legend 2>/dev/null | awk '{print $1}' | grep -E '^postgresql(-[0-9]+)?\.service$' | head -n1 || true)"
    [ -n "$svc" ] || die "未找到 PostgreSQL systemd 服务，请确认已安装 postgresql-server"
    systemctl enable --now "$svc" >>"$BUILD_LOG" 2>&1 || true
  fi
  local i=0
  for i in $(seq 1 30); do
    if pg_isready -q >/dev/null 2>&1; then break; fi
    sleep 1
  done
  if ! pg_isready -q >/dev/null 2>&1; then
    die "PostgreSQL 未就绪；请检查 systemctl status postgresql 与 $BUILD_LOG"
  fi
  local vnum
  vnum="$(psql_admin -tAc 'SHOW server_version_num' | tr -d '[:space:]')"
  log "PostgreSQL 已就绪：server_version_num=$vnum（$(psql_admin -tAc 'SHOW server_version' | tr -d '\r')）"
  if ! [[ "$vnum" =~ ^[0-9]+$ ]] || [ "$vnum" -lt 140000 ]; then
    die "PostgreSQL 版本过低（需 >=14；推荐 16/17 或发行版可用版本）。请升级后重跑"
  fi
}

ensure_redis_binary() {
  command -v redis-server >/dev/null 2>&1 || die "未找到 redis-server，请确认 Redis 已安装"
  command -v redis-cli >/dev/null 2>&1 || die "未找到 redis-cli，请确认 Redis 已安装"
  log "Redis 二进制已就绪：$(redis-server --version 2>/dev/null | head -n1)（将使用本项目独立实例 127.0.0.1:${REDIS_PORT}，不改系统 Redis）"
}

install_system_deps() {
  begin_stage "1/10 系统依赖（PostgreSQL/Redis/git/编译工具/curl/Node/Rust/Caddy）"
  if [ "$PKG" = "apt" ]; then
    run_logged "apt-get update" env DEBIAN_FRONTEND=noninteractive apt-get update -y
    run_logged "安装基础依赖（apt）" env DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      ca-certificates curl git build-essential pkg-config libssl-dev openssl \
      postgresql postgresql-contrib redis-server iproute2 xz-utils gnupg
  else
    dnf module reset -y postgresql >>"$BUILD_LOG" 2>&1 || true
    if dnf module list --available postgresql 2>/dev/null | grep -Eq 'postgresql[[:space:]]+16'; then
      dnf module enable -y postgresql:16 >>"$BUILD_LOG" 2>&1 || true
    fi
    run_logged "安装基础依赖（dnf）" dnf install -y \
      git gcc gcc-c++ make pkgconf-pkg-config openssl-devel curl ca-certificates \
      postgresql-server postgresql-contrib redis iproute xz
  fi
  ensure_caddy_binary
  ensure_node
  ensure_rust
  ensure_postgres
  ensure_redis_binary
  end_stage
}

# ============================ 可选 swap ============================
setup_swap() {
  begin_stage "2/10 Swap（可选；默认不创建）"
  if [ "$ENABLE_SWAP" != "1" ]; then
    log "未启用 swap 创建（4C8G 默认不建；如确需 2G swap，重跑时加 ENABLE_SWAP=1）"
    end_stage
    return 0
  fi
  local want_kb=$((SWAP_SIZE_MB * 1024))
  local cur_kb
  cur_kb="$(awk '/SwapTotal/{print $2}' /proc/meminfo)"
  if [ "${cur_kb:-0}" -ge "$want_kb" ]; then
    log "现有 swap 已 >= ${SWAP_SIZE_MB}MiB，跳过"
    end_stage
    return 0
  fi
  local swapfile="/swapfile"
  if [ -f "$swapfile" ]; then
    log "检测到已有 $swapfile，尝试启用"
  else
    log "创建 ${SWAP_SIZE_MB}MiB 的 $swapfile"
    fallocate -l "${SWAP_SIZE_MB}M" "$swapfile" >>"$BUILD_LOG" 2>&1 || dd if=/dev/zero of="$swapfile" bs=1M count="$SWAP_SIZE_MB" status=none >>"$BUILD_LOG" 2>&1
    chmod 0600 "$swapfile"
    mkswap "$swapfile" >>"$BUILD_LOG" 2>&1
  fi
  if ! swapon --show=NAME --noheadings 2>/dev/null | grep -qx "$swapfile"; then
    swapon "$swapfile" >>"$BUILD_LOG" 2>&1 || die "swapon $swapfile 失败"
  fi
  if ! grep -qE "^${swapfile}[[:space:]]" /etc/fstab; then
    printf '%s none swap sw 0 0\n' "$swapfile" >> /etc/fstab
  fi
  log "swap 已启用：$(swapon --show=NAME,SIZE --noheadings | tr '\n' ' ')"
  end_stage
}

# ============================ 用户与目录 ============================
create_user_and_dirs() {
  begin_stage "3/10 部署用户与目录"
  if ! id -u "$DEPLOY_USER" >/dev/null 2>&1; then
    local nologin
    nologin="$(command -v nologin || echo /sbin/nologin)"
    useradd --system --create-home --home-dir "$APP_DIR" --shell "$nologin" "$DEPLOY_USER"
    log "已创建受限系统用户：$DEPLOY_USER（shell=$nologin，无 sudo，不用于交互登录）"
  else
    log "复用已有系统用户：$DEPLOY_USER"
  fi

  install -d -m 0755 -o root -g root "$APP_DIR" "$RELEASES_DIR"
  chmod 0755 "$APP_DIR" "$RELEASES_DIR"   # Caddy 需要可穿越读取 /opt/hope/current/admin-web
  install -d -m 0750 -o "$DEPLOY_USER" -g "$DEPLOY_USER" "$SRC_DIR" "$TOOLS_DIR" "$APP_DIR/.cargo" "$APP_DIR/.rustup" "$APP_DIR/.npm"
  install -d -m 0700 -o root -g root "$ETC_DIR" "$ETC_DIR/backup"
  install -d -m 0750 -o "$DEPLOY_USER" -g "$DEPLOY_USER" "$LOG_DIR"
  # 预创建应用日志文件（systemd append 用；不改变已有日志内容）
  touch "$LOG_DIR/shop-api.log" "$LOG_DIR/shop-api.err.log"
  chown "$DEPLOY_USER:$DEPLOY_USER" "$LOG_DIR/shop-api.log" "$LOG_DIR/shop-api.err.log"
  chmod 0640 "$LOG_DIR/shop-api.log" "$LOG_DIR/shop-api.err.log"
  # 目录下旧日志/部署日志保持 root 属主，避免被应用读取
  find "$LOG_DIR" -maxdepth 1 -type f -name 'deploy-*.log' -exec chmod 0600 {} + 2>/dev/null || true
  find "$LOG_DIR" -maxdepth 1 -type f -name 'build-*.log' -exec chmod 0600 {} + 2>/dev/null || true
  log "目录：源码=$SRC_DIR；发布=$RELEASES_DIR/current；配置=$ETC_DIR（700）；日志=$LOG_DIR"
  end_stage
}

# ============================ 拉取代码 ============================
prepare_git_askpass() {
  if [ -z "$GITHUB_TOKEN" ]; then return 0; fi
  ASKPASS_FILE="$APP_DIR/.git-askpass.$$"
  (
    umask 077
    cat > "$ASKPASS_FILE" <<'ASKPASS_EOF'
#!/bin/sh
case "$1" in
  Username*) printf '%s\n' "x-access-token" ;;
  *) printf '%s\n' "${GITHUB_TOKEN:-}" ;;
esac
ASKPASS_EOF
  )
  chown "$DEPLOY_USER:$DEPLOY_USER" "$ASKPASS_FILE"
  chmod 0700 "$ASKPASS_FILE"
}

run_git_as_hope() {
  if [ -n "$GITHUB_TOKEN" ] && [ -n "$ASKPASS_FILE" ]; then
    as_hope env GITHUB_TOKEN="$GITHUB_TOKEN" GIT_ASKPASS="$ASKPASS_FILE" GIT_TERMINAL_PROMPT=0 git -c credential.helper= "$@"
  else
    as_hope env GIT_TERMINAL_PROMPT=0 git -c credential.helper= "$@"
  fi
}

clone_or_update_repo() {
  begin_stage "4/10 拉取代码（公开仓库 HTTPS；可选 GITHUB_TOKEN）"
  # 只操作本项目默认仓库；防止误触其他仓库
  case "$REPO_URL" in
    *hope_rust_traeteam_1220*) ;;
    *) die "REPO_URL 不是 hope_rust_traeteam_1220：$REPO_URL（本脚本仅允许部署 1220）" ;;
  esac
  prepare_git_askpass
  if [ ! -d "$SRC_DIR/.git" ]; then
    # 空目录允许 git clone
    if [ -d "$SRC_DIR" ] && [ -n "$(ls -A "$SRC_DIR" 2>/dev/null || true)" ]; then
      die "$SRC_DIR 已存在但不是 Git 仓库；为避免覆盖已有文件，请先人工确认/移走"
    fi
    chown "$DEPLOY_USER:$DEPLOY_USER" "$SRC_DIR"
    log "克隆仓库（首次）：$REPO_URL"
    run_logged "git clone 1220" run_git_as_hope clone "$REPO_URL" "$SRC_DIR"
  else
    chown -R "$DEPLOY_USER:$DEPLOY_USER" "$SRC_DIR"
    local dirty
    dirty="$(as_hope git -C "$SRC_DIR" status --porcelain)"
    if [ -n "$dirty" ]; then
      printf '%s\n' "$dirty" >&2
      die "源码目录存在未提交改动（见上）；为避免覆盖，请先处理 $SRC_DIR 的本地修改后重跑"
    fi
    log "更新现有仓库：fetch origin"
    run_logged "git fetch origin" run_git_as_hope -C "$SRC_DIR" fetch --prune origin
  fi
  chown -R "$DEPLOY_USER:$DEPLOY_USER" "$SRC_DIR"

  # 切换到指定 ref：优先远端分支，否则按 tag/commit；只向前/切换，不做 reset 到未知
  if as_hope git -C "$SRC_DIR" show-ref --verify --quiet "refs/remotes/origin/$GIT_REF"; then
    run_logged "检出分支 $GIT_REF（跟随 origin/$GIT_REF）" as_hope git -C "$SRC_DIR" checkout -B "$GIT_REF" "origin/$GIT_REF"
    run_logged "对齐 origin/$GIT_REF" as_hope git -C "$SRC_DIR" reset --hard "origin/$GIT_REF"
  elif as_hope git -C "$SRC_DIR" rev-parse --verify --quiet "${GIT_REF}^{commit}" >/dev/null 2>&1; then
    run_logged "检出指定提交/标签 $GIT_REF" as_hope git -C "$SRC_DIR" checkout --detach "$GIT_REF"
  else
    run_logged "fetch ref $GIT_REF" run_git_as_hope -C "$SRC_DIR" fetch origin "$GIT_REF"
    run_logged "检出 FETCH_HEAD" as_hope git -C "$SRC_DIR" checkout --detach FETCH_HEAD
  fi

  local head short
  head="$(as_hope git -C "$SRC_DIR" rev-parse HEAD)"
  short="$(as_hope git -C "$SRC_DIR" rev-parse --short=12 HEAD)"
  log "源码就绪：HEAD=$head（$short）"
  # 清理 askpass
  if [ -n "$ASKPASS_FILE" ] && [ -f "$ASKPASS_FILE" ]; then rm -f "$ASKPASS_FILE"; ASKPASS_FILE=""; fi
  end_stage
}

# ============================ 独立 Redis 实例 ============================
configure_dedicated_redis() {
  local redis_bin redis_user="redis" redis_group="redis"
  redis_bin="$(command -v redis-server || true)"
  [ -n "$redis_bin" ] || die "未找到 redis-server"
  if ! id -u redis >/dev/null 2>&1; then
    local nologin; nologin="$(command -v nologin || echo /sbin/nologin)"
    if ! getent group redis >/dev/null 2>&1; then groupadd --system redis; fi
    useradd --system --no-create-home --gid redis --shell "$nologin" redis
    log "已创建 redis 系统用户/组（仅运行本项目独立 Redis 实例）"
  fi
  redis_user="$(id -un redis)"
  redis_group="$(id -gn redis)"

  install -d -m 0750 -o root -g "$redis_group" "$REDIS_CONF_DIR"
  install -d -m 0750 -o "$redis_user" -g "$redis_group" "$REDIS_DATA_DIR"

  local tmp_conf tmp_unit
  tmp_conf="$(mktemp "${REDIS_CONF}.tmp.XXXXXX")"
  TMP_FILES+=("$tmp_conf")
  cat > "$tmp_conf" <<EOF
# Managed by HOPE deploy.sh — 本项目独立 Redis（仅缓存，不做持久化；不改系统 Redis）
bind 127.0.0.1
port ${REDIS_PORT}
protected-mode yes
requirepass ${REDIS_PASSWORD}
daemonize no
dir ${REDIS_DATA_DIR}
dbfilename dump.rdb
save ""
appendonly no
maxmemory 512mb
maxmemory-policy allkeys-lru
EOF
  chmod 0640 "$tmp_conf"
  chown "root:${redis_group}" "$tmp_conf"
  mv -f "$tmp_conf" "$REDIS_CONF"

  tmp_unit="$(mktemp "${REDIS_UNIT}.tmp.XXXXXX")"
  TMP_FILES+=("$tmp_unit")
  cat > "$tmp_unit" <<EOF
[Unit]
Description=HOPE test3 local Redis (127.0.0.1:${REDIS_PORT}; cache only)
After=network.target

[Service]
Type=simple
User=${redis_user}
Group=${redis_group}
ExecStart=${redis_bin} ${REDIS_CONF}
Restart=on-failure
RestartSec=2
NoNewPrivileges=true
PrivateTmp=true
ProtectHome=true
ProtectSystem=strict
ReadWritePaths=${REDIS_DATA_DIR}

[Install]
WantedBy=multi-user.target
EOF
  chmod 0644 "$tmp_unit"
  chown root:root "$tmp_unit"
  mv -f "$tmp_unit" "$REDIS_UNIT"
  systemctl daemon-reload

  if ! systemctl enable --now hope-redis >>"$BUILD_LOG" 2>&1; then
    tail -n 50 "$BUILD_LOG" | tee -a "$DEPLOY_LOG" >&2 || true
    die "hope-redis.service 启动失败；请检查 journalctl -u hope-redis"
  fi
  if ! systemctl restart hope-redis >>"$BUILD_LOG" 2>&1; then
    tail -n 50 "$BUILD_LOG" | tee -a "$DEPLOY_LOG" >&2 || true
    die "hope-redis.service 重启失败；请检查 journalctl -u hope-redis"
  fi
  local i=0 ok=0
  for i in $(seq 1 15); do
    if REDISCLI_AUTH="$REDIS_PASSWORD" redis-cli -h 127.0.0.1 -p "$REDIS_PORT" ping 2>>"$BUILD_LOG" | grep -qx 'PONG'; then ok=1; break; fi
    sleep 1
  done
  if [ "$ok" != "1" ]; then
    tail -n 50 "$BUILD_LOG" | tee -a "$DEPLOY_LOG" >&2 || true
    journalctl -u hope-redis --no-pager -n 40 | tee -a "$DEPLOY_LOG" >&2 || true
    die "独立 Redis（127.0.0.1:${REDIS_PORT}）未就绪；请检查 journalctl -u hope-redis 与 $REDIS_CONF"
  fi
  log "独立 Redis 已就绪：127.0.0.1:${REDIS_PORT}（hope-redis.service，仅缓存；未改动系统 Redis；密码不回显）"
}

# ============================ 环境文件与密钥 ============================
check_existing_db_without_env() {
  local exists
  exists="$(psql_admin -tAc "SELECT 1 FROM pg_database WHERE datname = '${DB_NAME}'" | tr -d '[:space:]')"
  if [ "$exists" = "1" ] && [ ! -f "$ENV_FILE" ]; then
    die "检测到已有数据库 ${DB_NAME}，但缺少 ${ENV_FILE}。为保护已有手机号/平台参数密文，禁止自动生成新密钥；请先恢复原 ${ENV_FILE}（含 PHONE_ENCRYPTION_KEY/CONFIG_ENCRYPTION_KEY）后重跑，或改用全新 DB_NAME。已有数据未改动。"
  fi
}

parse_pg_password() {
  local url="$1" pw=""
  if [[ "$url" =~ ^postgres(ql)?://[^:/@]+:([^@]+)@[^/]+/ ]]; then
    pw="${BASH_REMATCH[2]}"
  fi
  # 仅接受 URL 安全字符，否则重新生成，避免 SQL/URL 注入
  if [[ "$pw" =~ ^[A-Za-z0-9._-]+$ ]]; then printf '%s' "$pw"; fi
}

parse_redis_password() {
  local url="$1" auth pw=""
  if [[ "$url" =~ ^redis://([^@]+)@ ]]; then
    auth="${BASH_REMATCH[1]}"
    if [[ "$auth" == *:* ]]; then pw="${auth#*:}"; else pw="$auth"; fi
  fi
  if [[ "$pw" =~ ^[A-Za-z0-9._-]+$ ]]; then printf '%s' "$pw"; fi
}

extract_pg_password_plain() {
  local url="$1" pw=""
  if [[ "$url" =~ ^postgres(ql)?://[^:/@]+:([^@]+)@ ]]; then pw="${BASH_REMATCH[2]}"; fi
  printf '%s' "$pw"
}

generate_env_and_keys() {
  begin_stage "5/10 生成/复用 .env 与密钥（0600；不打印明文）"
  check_existing_db_without_env

  local env_existed=0
  if [ -f "$ENV_FILE" ]; then
    env_existed=1
    local b; b="$(backup_file "$ENV_FILE" "$ETC_DIR/backup")"
    log "已备份现有环境文件：$b"
  else
    : > "$ENV_FILE"
    chmod 0600 "$ENV_FILE"
    log "未发现现有 $ENV_FILE，将首次生成（权限 600）"
  fi
  if [ -f "$MIGRATE_ENV_FILE" ]; then
    local mb; mb="$(backup_file "$MIGRATE_ENV_FILE" "$ETC_DIR/backup")"
    log "已备份现有迁移环境文件：$mb"
  else
    : > "$MIGRATE_ENV_FILE"
    chmod 0600 "$MIGRATE_ENV_FILE"
  fi

  # ---- 四个加密/签名密钥：已有且合法则复用；数据库已存在时缺失/非法直接停止 ----
  local key db_exists=0
  db_exists="$(psql_admin -tAc "SELECT 1 FROM pg_database WHERE datname = '${DB_NAME}'" | tr -d '[:space:]')"
  for key in CONFIG_ENCRYPTION_KEY PHONE_ENCRYPTION_KEY SERVICE_API_TOKEN ANALYTICS_EXPORT_SIGNING_SECRET; do
    local cur val valid=0
    cur="$(env_get "$key" "$ENV_FILE")"
    if [ -n "$cur" ]; then
      if [ "$key" = "CONFIG_ENCRYPTION_KEY" ] || [ "$key" = "PHONE_ENCRYPTION_KEY" ]; then
        if is_valid_32byte_key "$cur"; then valid=1; fi
      else
        # 代码只要求 >=8 位且不含空白/占位符；同时要求不含引号/换行，避免环境文件注入
        if [ "${#cur}" -ge 8 ] && [[ ! "$cur" =~ [[:space:]] ]] && [[ "$cur" != *"<"* && "$cur" != *">"* ]]; then valid=1; fi
      fi
    fi
    if [ "$valid" = "1" ]; then
      log "复用 $key（不回显）"
    else
      if [ "$db_exists" = "1" ] && [ "$env_existed" = "1" ]; then
        die "已有数据库 ${DB_NAME}，但 $ENV_FILE 中 $key 缺失或格式非法。禁止自动换钥（会导致已有密文不可解）；请恢复原值后重跑"
      fi
      val="$(openssl rand -hex 32)"
      set_env_kv "$ENV_FILE" "$key" "$val"
      log "新生成 $key（64 位 hex；已写入 0600 文件，不回显）"
    fi
  done

  # ---- 数据库应用/迁移口令（可复用；丢失时重新生成并 ALTER ROLE，不触碰数据） ----
  local old_app_url old_mig_url app_pw mig_pw
  old_app_url="$(env_get DATABASE_URL "$ENV_FILE")"
  old_mig_url="$(env_get MIGRATION_DATABASE_URL "$MIGRATE_ENV_FILE")"
  app_pw="$(parse_pg_password "$old_app_url")"
  if [ -z "$app_pw" ]; then app_pw="$(openssl rand -hex 24)"; log "新生成 hope_app 数据库口令（不回显）"; else log "复用 hope_app 数据库口令（不回显）"; fi
  mig_pw="$(parse_pg_password "$old_mig_url")"
  if [ -z "$mig_pw" ]; then
    # 兼容旧文件名：如 ENV_FILE 中误放 MIGRATION_DATABASE_URL，尝试解析但迁移到独立文件
    local alt; alt="$(env_get MIGRATION_DATABASE_URL "$ENV_FILE")"
    mig_pw="$(parse_pg_password "$alt")"
  fi
  if [ -z "$mig_pw" ]; then mig_pw="$(openssl rand -hex 24)"; log "新生成 hope_migrator 数据库口令（不回显）"; else log "复用 hope_migrator 数据库口令（不回显）"; fi

  set_env_kv "$ENV_FILE" "APP_ENV" "production"
  set_env_kv "$ENV_FILE" "APP_BIND_ADDR" "127.0.0.1:8080"
  # 连接池：已有合法值保留，否则默认 20 / 8 / 5（单实例 4C8G，预算 40 <= max_connections 100）
  for key in DATABASE_MAX_CONNECTIONS DATABASE_ACQUIRE_TIMEOUT_SECS DATABASE_CONNECT_TIMEOUT_SECS; do
    if [ -z "$(env_get "$key" "$ENV_FILE")" ]; then
      case "$key" in
        DATABASE_MAX_CONNECTIONS) set_env_kv "$ENV_FILE" "$key" "20" ;;
        DATABASE_ACQUIRE_TIMEOUT_SECS) set_env_kv "$ENV_FILE" "$key" "8" ;;
        DATABASE_CONNECT_TIMEOUT_SECS) set_env_kv "$ENV_FILE" "$key" "5" ;;
      esac
    fi
  done
  set_env_kv "$ENV_FILE" "DATABASE_URL" "postgres://hope_app:${app_pw}@${DB_HOST}:${DB_PORT}/${DB_NAME}"

  local redis_pw old_redis_url
  old_redis_url="$(env_get REDIS_URL "$ENV_FILE")"
  redis_pw="$(parse_redis_password "$old_redis_url")"
  if [ -z "$redis_pw" ]; then redis_pw="$(openssl rand -hex 24)"; log "新生成 Redis 本地密码（不回显）"; else log "复用 Redis 本地密码（不回显）"; fi
  set_env_kv "$ENV_FILE" "REDIS_URL" "redis://:${redis_pw}@127.0.0.1:${REDIS_PORT}/0"

  set_env_kv "$MIGRATE_ENV_FILE" "MIGRATION_DATABASE_URL" "postgres://hope_migrator:${mig_pw}@${DB_HOST}:${DB_PORT}/${DB_NAME}"
  chmod 0600 "$MIGRATE_ENV_FILE"

  # ---- 适配器：生产禁止 mock ----
  set_env_kv "$ENV_FILE" "WECHAT_ADAPTER" "real"
  set_env_kv "$ENV_FILE" "WECHAT_PAY_ADAPTER" "real"
  set_env_kv "$ENV_FILE" "MARKETING_ADAPTER" "internal"
  set_env_kv "$ENV_FILE" "DISTRIBUTION_WECHAT_ADAPTER" "real"

  # ---- OSS 五项（值来自本轮预检/交互/环境变量/现有 .env，绝不打印） ----
  set_env_kv "$ENV_FILE" "OSS_ENDPOINT" "$OSS_ENDPOINT"
  set_env_kv "$ENV_FILE" "OSS_BUCKET" "$OSS_BUCKET"
  set_env_kv "$ENV_FILE" "OSS_ACCESS_KEY_ID" "$OSS_ACCESS_KEY_ID"
  set_env_kv "$ENV_FILE" "OSS_ACCESS_KEY_SECRET" "$OSS_ACCESS_KEY_SECRET"
  set_env_kv "$ENV_FILE" "OSS_PUBLIC_BASE_URL" "$OSS_PUBLIC_BASE_URL"
  if [ -z "$(env_get OSS_REQUEST_TIMEOUT_SECS "$ENV_FILE")" ]; then set_env_kv "$ENV_FILE" "OSS_REQUEST_TIMEOUT_SECS" "10"; fi
  if [ -z "$(env_get RUST_LOG "$ENV_FILE")" ]; then set_env_kv "$ENV_FILE" "RUST_LOG" "info"; fi
  chmod 0600 "$ENV_FILE"
  chown root:root "$ENV_FILE" "$MIGRATE_ENV_FILE"

  # 全局变量供后续阶段使用（绝不打印）
  APP_PW="$app_pw"
  MIG_PW="$mig_pw"
  REDIS_PASSWORD="$redis_pw"
  MIG_URL="postgres://hope_migrator:${mig_pw}@${DB_HOST}:${DB_PORT}/${DB_NAME}"
  APP_URL="postgres://hope_app:${app_pw}@${DB_HOST}:${DB_PORT}/${DB_NAME}"

  configure_dedicated_redis
  log "环境文件就绪：$ENV_FILE（600，应用账号）；$MIGRATE_ENV_FILE（600，仅迁移）"
  log "注意：OSS_PUBLIC_BASE_URL=$OSS_PUBLIC_BASE_URL；$OSS_MODE。脚本未修改 OSS 桶权限。"
  end_stage
}

# ============================ 数据库账号与授权 ============================
test_db_login() {
  local user="$1" pw="$2"
  PGPASSWORD="$pw" psql -X -h "$DB_HOST" -p "$DB_PORT" -U "$user" -d "$DB_NAME" -tAc 'SELECT 1' >>"$BUILD_LOG" 2>&1 | grep -qx '1'
}


ensure_pg_hba_tcp() {
  local hba tmp
  hba="$(psql_admin -tAc 'SHOW hba_file' | tr -d '\r')"
  [ -f "$hba" ] || die "无法定位 pg_hba.conf（$hba）"
  if grep -q '# HOPE_DEPLOY_TCP_AUTH' "$hba"; then return 0; fi
  local b; b="$(backup_file "$hba" "$ETC_DIR/backup")"
  log "本地 TCP 密码认证未通过，向 pg_hba.conf 顶部添加本项目专用规则（已备份：$b）"
  tmp="$(mktemp "$hba.hope.XXXXXX")"
  TMP_FILES+=("$tmp")
  {
    printf '# HOPE_DEPLOY_TCP_AUTH\n'
    printf 'host\t%s\thope_app\t127.0.0.1/32\tscram-sha-256\n' "$DB_NAME"
    printf 'host\t%s\thope_migrator\t127.0.0.1/32\tscram-sha-256\n' "$DB_NAME"
    cat "$hba"
  } > "$tmp"
  cat "$tmp" > "$hba"
  rm -f "$tmp"
  psql_admin -c 'SELECT pg_reload_conf();' >/dev/null
}

ensure_roles_and_database() {
  begin_stage "6/10 数据库账号分离与库初始化"
  local exists owner
  exists="$(psql_admin -tAc "SELECT 1 FROM pg_database WHERE datname = '${DB_NAME}'" | tr -d '[:space:]')"

  # 角色：存在则仅重置口令/收紧属性（不删角色、不删数据）
  psql_admin -q <<SQL
SET password_encryption = 'scram-sha-256';
DO \$\$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'hope_migrator') THEN
    CREATE ROLE hope_migrator LOGIN PASSWORD '${MIG_PW}' NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION;
  ELSE
    ALTER ROLE hope_migrator WITH LOGIN PASSWORD '${MIG_PW}' NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'hope_app') THEN
    CREATE ROLE hope_app LOGIN PASSWORD '${APP_PW}' NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOINHERIT;
  ELSE
    ALTER ROLE hope_app WITH LOGIN PASSWORD '${APP_PW}' NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOINHERIT;
  END IF;
END
\$\$;
SQL
  log "数据库角色就绪：hope_migrator（DDL）、hope_app（受限 DML）"

  if [ "$exists" != "1" ]; then
    psql_admin -q -c "CREATE DATABASE \"${DB_NAME}\" OWNER hope_migrator ENCODING 'UTF8' TEMPLATE template0"
    log "已创建数据库：${DB_NAME}（OWNER=hope_migrator）"
  else
    owner="$(psql_admin -tAc "SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname = '${DB_NAME}'" | tr -d '[:space:]')"
    if [ "$owner" != "hope_migrator" ]; then
      die "已有数据库 ${DB_NAME} 的 OWNER 是 ${owner}，不是 hope_migrator。为避免影响已有数据，停止执行；请人工确认该库归属后重跑（不会覆盖或改名）"
    fi
    log "复用已有数据库：${DB_NAME}（OWNER=hope_migrator；已有数据保留）"
    DB_WAS_EXISTING=1
  fi

  psql_admin -q -d "$DB_NAME" <<SQL
REVOKE CREATE ON DATABASE "${DB_NAME}" FROM PUBLIC;
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
ALTER SCHEMA public OWNER TO hope_migrator;
GRANT USAGE, CREATE ON SCHEMA public TO hope_migrator;
GRANT CONNECT ON DATABASE "${DB_NAME}" TO hope_app;
GRANT USAGE ON SCHEMA public TO hope_app;
SQL

  if ! test_db_login hope_app "$APP_PW" || ! test_db_login hope_migrator "$MIG_PW"; then
    ensure_pg_hba_tcp
  fi
  if ! test_db_login hope_migrator "$MIG_PW"; then
    tail -n 50 "$BUILD_LOG" | tee -a "$DEPLOY_LOG" >&2 || true
    die "hope_migrator TCP 密码登录失败（127.0.0.1:${DB_PORT}）；请检查 pg_hba.conf / listen_addresses / 口令"
  fi
  if ! test_db_login hope_app "$APP_PW"; then
    tail -n 50 "$BUILD_LOG" | tee -a "$DEPLOY_LOG" >&2 || true
    die "hope_app TCP 密码登录失败（127.0.0.1:${DB_PORT}）；请检查 pg_hba.conf / listen_addresses / 口令"
  fi
  log "TCP 密码认证校验通过（hope_app / hope_migrator）"
  end_stage
}

apply_app_grants() {
  psql_admin -q -d "$DB_NAME" -v dbname="$DB_NAME" <<'SQL'
REVOKE ALL PRIVILEGES ON ALL TABLES IN SCHEMA public FROM PUBLIC;
REVOKE ALL PRIVILEGES ON ALL SEQUENCES IN SCHEMA public FROM PUBLIC;

GRANT CONNECT ON DATABASE :"dbname" TO hope_app;
GRANT USAGE ON SCHEMA public TO hope_app;

GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO hope_app;
REVOKE ALL PRIVILEGES ON TABLE operation_log FROM hope_app;
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE operation_log FROM hope_app;
GRANT SELECT, INSERT ON TABLE operation_log TO hope_app;

GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO hope_app;

ALTER DEFAULT PRIVILEGES FOR ROLE hope_migrator IN SCHEMA public
  GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO hope_app;
ALTER DEFAULT PRIVILEGES FOR ROLE hope_migrator IN SCHEMA public
  GRANT USAGE, SELECT ON SEQUENCES TO hope_app;
SQL
}

verify_app_privileges() {
  local priv schema_create db_create
  priv="$(PGPASSWORD="$APP_PW" psql -X -h "$DB_HOST" -p "$DB_PORT" -U hope_app -d "$DB_NAME" -tAc \
    "SELECT has_table_privilege('public.operation_log','SELECT')::int::text || '/' || has_table_privilege('public.operation_log','INSERT')::int::text || '/' || has_table_privilege('public.operation_log','UPDATE')::int::text || '/' || has_table_privilege('public.operation_log','DELETE')::int::text || '/' || has_table_privilege('public.operation_log','TRUNCATE')::int::text" | tr -d '[:space:]')"
  if [ "$priv" != "1/1/0/0/0" ]; then
    die "应用账号 operation_log 权限不符合预期（期望 1/1/0/0/0，实际 $priv）；请检查 GRANT/REVOKE"
  fi
  schema_create="$(PGPASSWORD="$APP_PW" psql -X -h "$DB_HOST" -p "$DB_PORT" -U hope_app -d "$DB_NAME" -tAc "SELECT has_schema_privilege('hope_app','public','CREATE')::int" | tr -d '[:space:]')"
  db_create="$(PGPASSWORD="$APP_PW" psql -X -h "$DB_HOST" -p "$DB_PORT" -U hope_app -d "$DB_NAME" -tAc "SELECT has_database_privilege('hope_app','${DB_NAME}','CREATE')::int" | tr -d '[:space:]')"
  if [ "$schema_create" != "0" ] || [ "$db_create" != "0" ]; then
    die "应用账号仍具备 DDL 权限（schema CREATE=$schema_create，database CREATE=$db_create）；已停止"
  fi
  log "权限校验通过：hope_app 无 DDL；operation_log=SELECT/INSERT only（1/1/0/0/0）"
}

# ============================ 构建与迁移 ============================
build_migrate_and_migrate() {
  begin_stage "7/10 构建 migrate → 执行迁移 → 授权复核"
  log "先构建 migrate 二进制（迁移需要），再执行仅向前迁移；不会执行任何 down/删库"
  run_logged "cargo build --release --locked --bin migrate（4 核不限制并行）" \
    as_hope env CARGO_TERM_COLOR=never cargo build --release --locked --bin migrate --manifest-path "$SRC_DIR/Cargo.toml"
  MIGRATE_BUILD_SECONDS="$LAST_ELAPSED"
  [ -x "$SRC_DIR/target/release/migrate" ] || die "未找到构建产物 $SRC_DIR/target/release/migrate"

  if [ "$DB_WAS_EXISTING" = "1" ]; then
    install -d -m 0700 -o root -g root /var/backups/hope
    local dump="/var/backups/hope/${DB_NAME}-pre-migrate-${RUN_ID}.dump"
    log "迁移前自动备份数据库：$dump（pg_dump -Fc；数据不覆盖）"
    local brc=0
    trap - ERR
    set +e
    ( umask 077; runuser -u postgres -- pg_dump -Fc -d "$DB_NAME" ) >"$dump" 2>>"$BUILD_LOG"
    brc=$?
    set -e
    trap on_error ERR
    if [ "$brc" -ne 0 ]; then
      rm -f "$dump" || true
      tail -n 50 "$BUILD_LOG" | tee -a "$DEPLOY_LOG" >&2 || true
      die "迁移前 pg_dump 失败（退出码 $brc）；已停止，未执行迁移"
    fi
    chmod 0600 "$dump"
    DB_BACKUP_PATH="$dump"
  else
    log "首次创建数据库（不存在旧数据），无需迁移前 pg_dump"
  fi

  if systemctl is-active --quiet shop-api; then
    log "停止旧 shop-api 服务以避免迁移期间与新 schema 交叉写入…"
    systemctl stop shop-api
  fi

  run_logged "执行数据库迁移（migrate）" \
    as_hope env MIGRATION_DATABASE_URL="$MIG_URL" "$SRC_DIR/target/release/migrate"

  local bad count
  bad="$(psql_admin -d "$DB_NAME" -tAc 'SELECT count(*) FROM _sqlx_migrations WHERE success = false' | tr -d '[:space:]')"
  count="$(psql_admin -d "$DB_NAME" -tAc 'SELECT count(*) FROM _sqlx_migrations' | tr -d '[:space:]')"
  [ "$bad" = "0" ] || die "迁移记录存在失败项（success=false：$bad 条）；请检查 $BUILD_LOG，切勿手工删表或执行 down"
  log "迁移完成：_sqlx_migrations 共 ${count} 条，全部成功"

  apply_app_grants
  verify_app_privileges
  end_stage
}

write_seed_helper() {
  mkdir -p "$TOOLS_DIR/src"
  chown -R "$DEPLOY_USER:$DEPLOY_USER" "$TOOLS_DIR"
  cat > "$TOOLS_DIR/Cargo.toml" <<EOF
[package]
name = "hope-seed-admin"
version = "0.1.0"
edition = "2021"

[dependencies]
shop-infra = { path = "$SRC_DIR/crates/infra" }
EOF
  cat > "$TOOLS_DIR/src/main.rs" <<'RUST_EOF'
use std::env;

use shop_infra::settings::crypto::{encrypt_phone, hash_password, hash_phone, parse_phone_key_strict};

fn fail(msg: &str) -> ! {
    eprintln!("hope-seed-admin: {msg}");
    std::process::exit(2);
}

fn main() {
    let phone = env::var("SEED_ADMIN_PHONE").unwrap_or_default();
    let phone = phone.trim();
    let bytes = phone.as_bytes();
    if bytes.len() != 11
        || bytes[0] != b'1'
        || !(b'3'..=b'9').contains(&bytes[1])
        || !bytes.iter().all(|b| b.is_ascii_digit())
    {
        fail("SEED_ADMIN_PHONE 需为 11 位手机号（1[3-9]xxxxxxxxx）");
    }
    let password = env::var("SEED_ADMIN_PASSWORD").unwrap_or_default();
    let plen = password.chars().count();
    let has_lower = password.chars().any(|c| c.is_ascii_lowercase());
    let has_upper = password.chars().any(|c| c.is_ascii_uppercase());
    let has_digit = password.chars().any(|c| c.is_ascii_digit());
    if !(8..=20).contains(&plen) || !has_lower || !has_upper || !has_digit {
        fail("SEED_ADMIN_PASSWORD 需为 8–20 位且包含大小写字母与数字");
    }
    let raw_key = env::var("PHONE_ENCRYPTION_KEY").unwrap_or_default();
    let key = parse_phone_key_strict(&raw_key).unwrap_or_else(|| fail("PHONE_ENCRYPTION_KEY 格式非法"));
    let cipher = encrypt_phone(phone, &key).unwrap_or_else(|_| fail("手机号加密失败"));
    let phone_hash = hash_phone(phone);
    let pwd_hash = hash_password(&password).unwrap_or_else(|_| fail("密码哈希失败"));
    let masked = format!("{}****{}", &phone[..3], &phone[7..11]);
    // 全部输出值均为密文/哈希/掩码（无明文口令/手机号）；SQL 由 psql 直接消费
    println!(
        "INSERT INTO admin_user (name, phone_cipher, phone_hash, phone_masked, password_hash, password_history, role_id, is_super, status, must_change_password, failed_count, created_by)\n\
         SELECT '系统超管', '{}', '{}', '{}', '{}', '[]'::jsonb, r.id, 1, 1, 1, 0, 1\n\
         FROM role r\n\
         WHERE r.code = 'super_admin'\n\
           AND NOT EXISTS (SELECT 1 FROM admin_user WHERE is_super = 1);",
        cipher, phone_hash, masked, pwd_hash
    );
}
RUST_EOF
  if [ -f "$SRC_DIR/Cargo.lock" ]; then cp -f "$SRC_DIR/Cargo.lock" "$TOOLS_DIR/Cargo.lock"; fi
  chown -R "$DEPLOY_USER:$DEPLOY_USER" "$TOOLS_DIR"
  chmod 0750 "$TOOLS_DIR" "$TOOLS_DIR/src"
}

build_app_and_frontend() {
  begin_stage "8/10 构建 shop-api 与管理后台静态包（构建耗时 + 失败尾部 50 行）"
  run_logged "cargo build --release --locked --bin shop-api（4 核，未加并行限制）" \
    as_hope env CARGO_TERM_COLOR=never cargo build --release --locked --bin shop-api --manifest-path "$SRC_DIR/Cargo.toml"
  SHOP_BUILD_SECONDS="$LAST_ELAPSED"
  [ -x "$SRC_DIR/target/release/shop-api" ] || die "未找到构建产物 $SRC_DIR/target/release/shop-api"

  # npm ci：仅当 package-lock 或 Node 版本变化时执行；失败尾部 50 行
  local lock_hash marker current
  lock_hash="$(sha256sum "$SRC_DIR/package-lock.json" | awk '{print $1}')-$(node -v)"
  marker="$SRC_DIR/node_modules/.hope-npm-lock"
  current=""
  if [ -f "$marker" ]; then current="$(cat "$marker" 2>/dev/null || true)"; fi
  if [ -x "$SRC_DIR/node_modules/.bin/vite" ] && [ "$current" = "$lock_hash" ]; then
    log "npm 依赖未变化（package-lock/Node 版本未变），跳过 npm ci"
  else
    run_logged "npm ci（管理后台依赖安装）" \
      as_hope env npm_config_fund=false npm_config_audit=false npm --prefix "$SRC_DIR" ci
    NPM_CI_SECONDS="$LAST_ELAPSED"
    printf '%s\n' "$lock_hash" > "$marker"
    chown "$DEPLOY_USER:$DEPLOY_USER" "$marker"
  fi

  run_logged "npm run build --workspace=admin-web" \
    as_hope env npm_config_fund=false npm_config_audit=false npm --prefix "$SRC_DIR" run build --workspace=admin-web
  ADMIN_BUILD_SECONDS="$LAST_ELAPSED"
  [ -f "$SRC_DIR/admin-web/dist/index.html" ] || die "管理后台构建产物缺失：$SRC_DIR/admin-web/dist/index.html"
  if ! grep -q 'id="app"' "$SRC_DIR/admin-web/dist/index.html"; then
    die "admin-web/dist/index.html 未包含 id=\"app\"，构建产物异常"
  fi
  log "管理后台静态包就绪：$SRC_DIR/admin-web/dist"

  # 管理员种子工具（独立临时 Cargo 项目，不修改仓库；复用编译缓存）
  write_seed_helper
  run_logged "构建管理员初始化工具（hope-seed-admin）" \
    as_hope env CARGO_TERM_COLOR=never cargo build --release --manifest-path "$TOOLS_DIR/Cargo.toml" --target-dir "$SRC_DIR/target"
  HELPER_BUILD_SECONDS="$LAST_ELAPSED"
  [ -x "$SRC_DIR/target/release/hope-seed-admin" ] || die "未找到 hope-seed-admin 构建产物"
  end_stage
}

# ============================ 首次引导 / 管理员 ============================
required_platform_fields="wechat_app_id wechat_app_secret wechat_pay_mch_id wechat_pay_mch_serial_no wechat_pay_private_key wechat_pay_api_v3_key wechat_pay_platform_public_key wechat_pay_notify_url share_link_base"
required_platform_envs=(WECHAT_APP_ID WECHAT_APP_SECRET WECHAT_PAY_MCH_ID WECHAT_PAY_MCH_SERIAL_NO WECHAT_PAY_PRIVATE_KEY WECHAT_PAY_API_V3_KEY WECHAT_PAY_PLATFORM_PUBLIC_KEY WECHAT_PAY_NOTIFY_URL SHARE_LINK_BASE)

reconcile_platform_bootstrap_env() {
  local db_fields tmp stripped old_hash new_hash field env_name missing_db_count=0 added=0
  db_fields="$(psql_admin -d "$DB_NAME" -tAc "SELECT field FROM platform_config WHERE field IN ('wechat_app_id','wechat_app_secret','wechat_pay_mch_id','wechat_pay_mch_serial_no','wechat_pay_private_key','wechat_pay_api_v3_key','wechat_pay_platform_public_key','wechat_pay_notify_url','share_link_base')" | tr -d '\r')"
  PLATFORM_DB_COUNT="$(printf '%s\n' "$db_fields" | grep -c . || true)"
  if [ "$PLATFORM_DB_COUNT" -gt 9 ]; then PLATFORM_DB_COUNT=9; fi

  old_hash="$(sha256sum "$ENV_FILE" | awk '{print $1}')"
  tmp="$(mktemp "${ENV_FILE}.tmp.XXXXXX")"
  TMP_FILES+=("$tmp")
  stripped="$(mktemp "${ENV_FILE}.strip.XXXXXX")"
  TMP_FILES+=("$stripped")

  # 移除旧引导块（如存在），保留用户手工填写的其他变量
  awk '
    /^# >>> HOPE_BOOTSTRAP_PLATFORM_BEGIN$/ { skip=1; next }
    /^# <<< HOPE_BOOTSTRAP_PLATFORM_END$/ { skip=0; next }
    skip != 1 { print }
  ' "$ENV_FILE" > "$tmp"
  cp "$tmp" "$stripped"

  local -a add_lines=()
  local i=0
  for field in $required_platform_fields; do
    env_name="${required_platform_envs[$i]}"
    i=$((i + 1))
    if printf '%s\n' "$db_fields" | grep -qx "$field"; then
      continue
    fi
    missing_db_count=$((missing_db_count + 1))
    # 若引导块之外已显式提供该 env（非空），尊重它，不覆盖
    if [ -n "$(env_get "$env_name" "$stripped")" ]; then
      continue
    fi
    add_lines+=("${env_name}=bootstrap-pending")
    added=$((added + 1))
  done

  if [ "${#add_lines[@]}" -gt 0 ]; then
    {
      printf '\n# >>> HOPE_BOOTSTRAP_PLATFORM_BEGIN\n'
      printf '# 临时首次引导占位值（非真实参数）：仅用于通过生产启动的“9 项平台参数存在”校验。\n'
      printf '# 请在后台“系统设置→平台参数”填写真实微信/支付/分享参数并保存，确认 9 项均为 source=db 后，\n'
      printf '# 重新执行 deploy.sh；脚本检测到 9 项均已入库会自动删除本块并重启。手工步骤见 FIRST_BOOT.md。\n'
      printf '%s\n' "${add_lines[@]}"
      printf '# <<< HOPE_BOOTSTRAP_PLATFORM_END\n'
    } >> "$tmp"
  fi

  new_hash="$(sha256sum "$tmp" | awk '{print $1}')"
  if [ "$old_hash" != "$new_hash" ]; then
    local b; b="$(backup_file "$ENV_FILE" "$ETC_DIR/backup")"
    log "已备份原环境文件：$b"
    chmod 0600 "$tmp"
    mv -f "$tmp" "$ENV_FILE"
    chmod 0600 "$ENV_FILE"
    chown root:root "$ENV_FILE"
    log "已更新平台参数引导状态：数据库已入库 ${PLATFORM_DB_COUNT}/9；本文件新增临时占位 ${added} 项"
  else
    rm -f "$tmp"
    log "平台参数引导状态无变化：数据库已入库 ${PLATFORM_DB_COUNT}/9"
  fi
  rm -f "$stripped"

  if [ "$PLATFORM_DB_COUNT" = "9" ]; then
    local leftover
    leftover="$(awk -F= '/^[A-Z]/{print $1}' "$ENV_FILE" | grep -E '^(WECHAT_|WECHAT_PAY_|SHARE_LINK_BASE)' || true)"
    if [ -n "$leftover" ]; then
      log "WARN: 引导块之外仍存在平台参数环境变量：$(printf '%s' "$leftover" | tr '\n' ' ')。建议确认后台已入库后手工删除这些行（本脚本只管理自己的引导块）。"
    else
      log "平台参数引导完成：9/9 已入库，临时引导 env 已移除（最终态不依赖平台 env）"
    fi
  else
    log "平台参数尚未全部入库（${PLATFORM_DB_COUNT}/9）：已保留/写入临时引导占位，服务可启动以便进后台填写；占位值不可用于真实微信/支付。"
  fi
}

mask_phone() {
  local p="$1"
  if [ "${#p}" -eq 11 ]; then printf '%s****%s' "${p:0:3}" "${p:7:4}"; else printf '***'; fi
}

gen_admin_password() {
  local digit
  digit="$(od -An -N1 -tu1 /dev/urandom | tr -d '[:space:]')"
  printf 'Hp%s%s9' "$((digit % 10))" "$(openssl rand -hex 6)"
}

seed_super_admin_if_needed() {
  local cnt
  cnt="$(psql_admin -d "$DB_NAME" -tAc 'SELECT count(*) FROM admin_user WHERE is_super = 1' | tr -d '[:space:]')"
  if [ "$cnt" != "0" ]; then
    ADMIN_STATUS="已有 super_admin（${cnt} 个），跳过创建，不重置口令"
    log "$ADMIN_STATUS"
    return 0
  fi

  local phone="$ADMIN_PHONE" pwd="$ADMIN_PASSWORD" generated_pwd=0
  if [ -z "$phone" ] && [ -t 0 ]; then
    phone="$(prompt_text "ADMIN_PHONE" "初始超级管理员手机号（仅本地登录用，不会发短信；回车用测试号 13800000001）" 0 "13800000001")"
  fi
  if [ -z "$phone" ]; then phone="13800000001"; fi
  [[ "$phone" =~ ^1[3-9][0-9]{9}$ ]] || die "ADMIN_PHONE 非法（需 11 位手机号 1[3-9]xxxxxxxxx）"

  if [ -z "$pwd" ] && [ -t 0 ]; then
    local entered=""
    read -r -s -p "请输入初始超管密码（8–20 位含大小写字母与数字；回车则自动生成并写入 root 600 文件）: " entered || true
    printf '\n' >&2
    pwd="$(printf '%s' "$entered" | sed 's/^[[:space:]]*//; s/[[:space:]]*$//')"
    if [ -n "$pwd" ]; then ADMIN_PASSWORD="$pwd"; fi
  fi
  if [ -z "$pwd" ]; then
    pwd="$(gen_admin_password)"
    generated_pwd=1
  fi
  local L="${#pwd}"
  if [ "$L" -lt 8 ] || [ "$L" -gt 20 ] || ! [[ "$pwd" =~ [a-z] ]] || ! [[ "$pwd" =~ [A-Z] ]] || ! [[ "$pwd" =~ [0-9] ]]; then
    die "初始超管密码不符合规则：需 8–20 位且包含大小写字母与数字（不会回显密码）"
  fi

  local phone_key helper_bin
  phone_key="$(env_get PHONE_ENCRYPTION_KEY "$ENV_FILE")"
  [ -n "$phone_key" ] || die "读取 PHONE_ENCRYPTION_KEY 失败"
  helper_bin="$SRC_DIR/target/release/hope-seed-admin"
  [ -x "$helper_bin" ] || die "缺少管理员初始化工具：$helper_bin"

  local rc=0 rc2=0
  trap - ERR
  set +e
  SEED_ADMIN_PHONE="$phone" SEED_ADMIN_PASSWORD="$pwd" PHONE_ENCRYPTION_KEY="$phone_key" "$helper_bin" \
    | psql_admin -d "$DB_NAME" -q >/dev/null 2>>"$BUILD_LOG"
  local -a ps=("${PIPESTATUS[@]}")
  rc="${ps[0]:-1}"
  rc2="${ps[1]:-1}"
  set -e
  trap on_error ERR
  if [ "$rc" -ne 0 ] || [ "$rc2" -ne 0 ]; then
    tail -n 50 "$BUILD_LOG" | tee -a "$DEPLOY_LOG" >&2 || true
    die "初始化超级管理员失败（helper=$rc psql=$rc2）；请检查 $BUILD_LOG"
  fi
  cnt="$(psql_admin -d "$DB_NAME" -tAc 'SELECT count(*) FROM admin_user WHERE is_super = 1' | tr -d '[:space:]')"
  [ "$cnt" = "1" ] || die "超级管理员写入后数量异常（期望 1，实际 $cnt）；请人工检查 admin_user 表"

  if [ "$generated_pwd" = "1" ]; then
    ADMIN_INITIAL_FILE="/root/hope-admin-initial.txt"
    (
      umask 077
      cat > "$ADMIN_INITIAL_FILE" <<EOF
HOPE test3 初始超级管理员（仅本文件保存明文；登录后立即改密并删除本文件）
登录地址: https://${DOMAIN}/
手机号: ${phone}
初始密码: ${pwd}
说明: 首次登录会要求修改密码；修改完成后执行 shred -u ${ADMIN_INITIAL_FILE}
EOF
    )
    chmod 0600 "$ADMIN_INITIAL_FILE"
    ADMIN_STATUS="已创建 super_admin（手机号 $(mask_phone "$phone")；随机口令仅保存在 $ADMIN_INITIAL_FILE，root 600；未打印明文）"
  else
    ADMIN_INITIAL_FILE=""
    ADMIN_STATUS="已创建 super_admin（手机号 $(mask_phone "$phone")；口令由 ADMIN_PASSWORD 环境变量提供，未写入文件/未打印）"
  fi
  log "$ADMIN_STATUS"
}

# ============================ 发布安装 / systemd ============================
install_release_and_systemd() {
  begin_stage "9/10 发布安装与 systemd 单元"
  # 先处理首次引导 env 与超管（需在启动服务前完成）
  reconcile_platform_bootstrap_env
  seed_super_admin_if_needed

  local commit short rel
  commit="$(as_hope git -C "$SRC_DIR" rev-parse HEAD)"
  short="$(as_hope git -C "$SRC_DIR" rev-parse --short=12 HEAD)"
  rel="$RELEASES_DIR/${RUN_ID}-${short}"
  if [ -e "$rel" ]; then rel="${rel}-$$"; fi

  if [ -L "$CURRENT_LINK" ] || [ -d "$CURRENT_LINK" ]; then
    PREVIOUS_RELEASE="$(readlink -f "$CURRENT_LINK" 2>/dev/null || true)"
  fi

  install -d -m 0755 -o root -g root "$rel" "$rel/admin-web"
  install -m 0755 -o root -g root "$SRC_DIR/target/release/shop-api" "$rel/shop-api"
  install -m 0755 -o root -g root "$SRC_DIR/target/release/migrate" "$rel/migrate"
  cp -a "$SRC_DIR/admin-web/dist/." "$rel/admin-web/"
  chown -R root:root "$rel"
  chmod -R a+rX "$rel"
  chmod 0755 "$rel/shop-api" "$rel/migrate"

  {
    printf 'version=%s\ncommit=%s\nbuilt_at=%s\n' "${RUN_ID}-${short}" "$commit" "$(date -u '+%Y-%m-%dT%H:%M:%SZ')"
  } > "$rel/VERSION"
  ( cd "$rel" && sha256sum shop-api migrate VERSION > SHA256SUMS )
  chmod 0644 "$rel/VERSION" "$rel/SHA256SUMS"

  ln -sfn "$rel" "${CURRENT_LINK}.new"
  mv -Tf "${CURRENT_LINK}.new" "$CURRENT_LINK"
  log "发布目录就绪：$rel；current -> $(readlink "$CURRENT_LINK")"
  if [ -n "$PREVIOUS_RELEASE" ]; then log "上一版本保留于：$PREVIOUS_RELEASE（回滚用）"; fi

  local unit_tmp="/etc/systemd/system/shop-api.service.tmp.$$"
  cat > "$unit_tmp" <<EOF
[Unit]
Description=HOPE mall API (shop-api)
After=network-online.target postgresql.service hope-redis.service
Wants=network-online.target hope-redis.service
StartLimitIntervalSec=300
StartLimitBurst=10

[Service]
Type=simple
User=${DEPLOY_USER}
Group=${DEPLOY_USER}
WorkingDirectory=${CURRENT_LINK}
EnvironmentFile=${ENV_FILE}
ExecStart=${CURRENT_LINK}/shop-api
Restart=on-failure
RestartSec=5
TimeoutStopSec=30
KillSignal=SIGTERM
NoNewPrivileges=true
PrivateTmp=true
ProtectHome=true
ProtectSystem=strict
ReadWritePaths=${LOG_DIR}
StandardOutput=append:${LOG_DIR}/shop-api.log
StandardError=append:${LOG_DIR}/shop-api.err.log

[Install]
WantedBy=multi-user.target
EOF
  install -m 0644 -o root -g root "$unit_tmp" /etc/systemd/system/shop-api.service
  rm -f "$unit_tmp"
  systemctl daemon-reload
  systemctl enable shop-api >>"$BUILD_LOG" 2>&1
  log "systemd 单元已安装：/etc/systemd/system/shop-api.service（User=${DEPLOY_USER}，仅监听 127.0.0.1:8080）"
  end_stage
}

# ============================ Caddy 与启动自检 ============================
check_port_owners() {
  local listeners bad
  listeners="$(ss -ltnp 2>/dev/null | awk '$4 ~ /:(80|443)$/ {print}' || true)"
  if [ -n "$listeners" ]; then
    bad="$(printf '%s\n' "$listeners" | grep -v 'caddy' || true)"
    if [ -n "$bad" ]; then
      printf '%s\n' "$bad" >&2
      die "80/443 被非 Caddy 进程占用（见上）；为保留现有服务，脚本停止。请先处理占用或确认 Caddy 运行方式后重跑"
    fi
    log "端口检查：80/443 当前由 Caddy 占用（将保留 Caddy 服务）"
  else
    log "端口检查：80/443 当前无监听（将启动 Caddy 并自动 HTTPS）"
  fi
}

write_caddy_config() {
  local main_backup="" site_backup="" caddy_was_active=0
  if systemctl is-active --quiet caddy; then caddy_was_active=1; fi
  mkdir -p "$ETC_DIR/backup" "$(dirname "$CADDY_SITE_FILE")"
  if [ -f "$CADDYFILE" ]; then
    main_backup="$(backup_file "$CADDYFILE" "$ETC_DIR/backup")"
    CADDY_BACKUP="$main_backup"
    log "已备份原 Caddyfile：$main_backup"
  fi
  if [ -f "$CADDY_SITE_FILE" ]; then
    site_backup="$(backup_file "$CADDY_SITE_FILE" "$ETC_DIR/backup")"
  fi

  local site_tmp; site_tmp="$(mktemp /etc/caddy/hope-test3.caddy.tmp.XXXXXX)"
  TMP_FILES+=("$site_tmp")
  cat > "$site_tmp" <<EOF
# Managed by HOPE deploy.sh — do not edit manually.
# 站点：${DOMAIN}
${DOMAIN} {
    encode gzip
    header {
        Strict-Transport-Security "max-age=31536000; includeSubDomains"
        X-Content-Type-Options "nosniff"
        Referrer-Policy "strict-origin-when-cross-origin"
        -Server
    }

    handle /internal/* {
        respond "Not Found" 404
    }

    handle /admin/* {
        reverse_proxy 127.0.0.1:8080 {
            header_up Host {host}
            header_up X-Real-IP {remote_host}
            header_up X-Forwarded-For {remote_host}
            header_up X-Forwarded-Proto https
        }
    }

    handle /api/* {
        reverse_proxy 127.0.0.1:8080 {
            header_up Host {host}
            header_up X-Real-IP {remote_host}
            header_up X-Forwarded-For {remote_host}
            header_up X-Forwarded-Proto https
        }
    }

    handle /mp/* {
        reverse_proxy 127.0.0.1:8080 {
            header_up Host {host}
            header_up X-Real-IP {remote_host}
            header_up X-Forwarded-For {remote_host}
            header_up X-Forwarded-Proto https
        }
    }

    handle /healthz {
        reverse_proxy 127.0.0.1:8080 {
            header_up Host {host}
            header_up X-Real-IP {remote_host}
            header_up X-Forwarded-For {remote_host}
            header_up X-Forwarded-Proto https
        }
    }

    handle {
        root * ${CURRENT_LINK}/admin-web
        try_files {path} /index.html
        file_server
    }
}
EOF
  chmod 0644 "$site_tmp"
  mv -f "$site_tmp" "$CADDY_SITE_FILE"

  if [ "$KEEP_CADDY" = "1" ]; then
    # 若现有 Caddyfile 已有同域名站点，直接停止并提示二选一
    if [ -f "$CADDYFILE" ] && grep -Eq "^[[:space:]]*(https?://)?${DOMAIN//./\\.}([[:space:]{,]|$)" "$CADDYFILE"; then
      die "现有 $CADDYFILE 已包含 ${DOMAIN} 站点块，继续追加会冲突。若要保留其他站点，请先手工移除该冲突块；若此机只跑本项目，可用 KEEP_CADDY=0 重跑（脚本会先备份原 Caddyfile 再重写）"
    fi
    if [ ! -f "$CADDYFILE" ]; then : > "$CADDYFILE"; fi
    local import_line="import ${CADDY_SITE_FILE}"
    if ! grep -Fqx "$import_line" "$CADDYFILE"; then
      printf '\n# HOPE deploy managed site import\n%s\n' "$import_line" >> "$CADDYFILE"
      log "已将本项目站点导入追加到现有 Caddyfile（保留其他站点）"
    fi
  else
    cp -f "$CADDY_SITE_FILE" "$CADDYFILE"
    log "KEEP_CADDY=0：已备份原 Caddyfile 并重写为仅 ${DOMAIN} 的站点配置"
    log "WARN: 若本机 Caddy 还承载 1224/1221 或其他项目站点，本次重写会使它们不再由 Caddy 提供服务；请恢复原 Caddyfile 后改用 KEEP_CADDY=1 并手工合并。"
  fi

  # 校验配置；失败则恢复备份
  if ! caddy validate --config "$CADDYFILE" --adapter caddyfile >>"$BUILD_LOG" 2>&1; then
    tail -n 50 "$BUILD_LOG" | tee -a "$DEPLOY_LOG" >&2 || true
    if [ -n "$main_backup" ] && [ -f "$main_backup" ]; then cp -a "$main_backup" "$CADDYFILE"; fi
    if [ -n "$site_backup" ] && [ -f "$site_backup" ]; then cp -a "$site_backup" "$CADDY_SITE_FILE"; elif [ -z "$site_backup" ]; then rm -f "$CADDY_SITE_FILE"; fi
    die "caddy validate 失败；已恢复原 Caddyfile（如有备份）。请检查 $BUILD_LOG 与配置"
  fi
  log "Caddyfile 语法校验通过"

  systemctl enable caddy >>"$BUILD_LOG" 2>&1 || true
  if [ "$caddy_was_active" = "1" ]; then
    if ! systemctl reload caddy >>"$BUILD_LOG" 2>&1; then
      systemctl restart caddy >>"$BUILD_LOG" 2>&1 || {
        if [ -n "$main_backup" ] && [ -f "$main_backup" ]; then cp -a "$main_backup" "$CADDYFILE"; fi
        systemctl reload caddy >>"$BUILD_LOG" 2>&1 || true
        die "Caddy reload/restart 失败；已尝试恢复原配置。请检查 journalctl -u caddy"
      }
    fi
  else
    systemctl start caddy >>"$BUILD_LOG" 2>&1 || die "Caddy 启动失败；请检查 journalctl -u caddy"
  fi
  log "Caddy 已加载配置（自动 HTTPS；80 仅跳转 443）"
}

api_health_local() {
  curl -fsS --max-time 3 http://127.0.0.1:8080/healthz 2>/dev/null | grep -q '"status":"ok"'
}

api_health_https() {
  curl -fsS --max-time 8 --resolve "${DOMAIN}:443:127.0.0.1" "https://${DOMAIN}/healthz" 2>/dev/null | grep -q '"status":"ok"'
}

start_and_self_check() {
  begin_stage "10/10 生成 Caddyfile → 重启服务 → 自检"
  check_port_owners
  write_caddy_config

  log "启动/重启 shop-api（systemd）…"
  if ! systemctl restart shop-api >>"$BUILD_LOG" 2>&1; then
    tail -n 50 "$BUILD_LOG" | tee -a "$DEPLOY_LOG" >&2 || true
    systemctl status shop-api --no-pager -l | tee -a "$DEPLOY_LOG" >&2 || true
    die "systemctl restart shop-api 失败；请检查 journalctl -u shop-api"
  fi

  local i=0 ok=0
  for i in $(seq 1 45); do
    if api_health_local; then ok=1; break; fi
    if ! systemctl is-active --quiet shop-api; then break; fi
    sleep 2
  done
  if [ "$ok" != "1" ]; then
    log "本地 /healthz 未通过；服务状态与最近日志如下："
    systemctl status shop-api --no-pager -l | tee -a "$DEPLOY_LOG" >&2 || true
    journalctl -u shop-api --no-pager -n 80 | tee -a "$DEPLOY_LOG" >&2 || true
    tail -n 40 "$LOG_DIR/shop-api.err.log" 2>/dev/null | tee -a "$DEPLOY_LOG" >&2 || true
    die "shop-api 未就绪（127.0.0.1:8080/healthz）。常见原因：.env 校验失败、数据库/Redis 连接失败、端口占用；见上面日志"
  fi
  log "本地健康检查通过：http://127.0.0.1:8080/healthz"

  # 等待 Caddy 自动 HTTPS 证书与反代就绪（最多约 120s）
  ok=0
  for i in $(seq 1 60); do
    if api_health_https; then ok=1; break; fi
    sleep 2
  done
  if [ "$ok" != "1" ]; then
    log "HTTPS 自检未通过，Caddy 最近日志如下："
    journalctl -u caddy --no-pager -n 80 | tee -a "$DEPLOY_LOG" >&2 || true
    die "https://${DOMAIN}/healthz 未通过。请检查：A 记录=${EXPECTED_IP}、安全组放行 80/443、$CADDYFILE 配置及 journalctl -u caddy（常见为 ACME 证书申请失败）"
  fi
  log "HTTPS 健康检查通过：https://${DOMAIN}/healthz"

  # 首页静态自检
  local home_file; home_file="$(mktemp)"
  TMP_FILES+=("$home_file")
  if ! curl -fsS --max-time 10 --resolve "${DOMAIN}:443:127.0.0.1" "https://${DOMAIN}/" -o "$home_file"; then
    die "https://${DOMAIN}/ 首页访问失败"
  fi
  if ! grep -q 'id="app"' "$home_file" || ! grep -q 'HOPE' "$home_file"; then
    die "首页内容异常（未找到 id=\"app\" 或 HOPE 标识）；请检查 admin-web 构建产物与 Caddy root"
  fi
  log "首页静态自检通过：https://${DOMAIN}/"

  # /internal/* 必须由 Caddy 直接拒绝（404）
  local internal_code
  internal_code="$(curl -s -o /dev/null -w '%{http_code}' --max-time 8 --resolve "${DOMAIN}:443:127.0.0.1" "https://${DOMAIN}/internal/marketing/quote")"
  if [ "$internal_code" != "404" ]; then
    die "/internal/* 公网访问应返回 404，实际 ${internal_code}；请检查 Caddyfile handle 顺序与配置"
  fi
  log "/internal/* 隔离自检通过：HTTP 404"

  # 反向代理到后端自检：/admin/auth/me 未登录应为 401（非 404/502）
  local admin_code
  admin_code="$(curl -s -o /dev/null -w '%{http_code}' --max-time 8 --resolve "${DOMAIN}:443:127.0.0.1" "https://${DOMAIN}/admin/auth/me")"
  if [ "$admin_code" != "401" ]; then
    die "/admin/* 反代自检失败（/admin/auth/me 期望 401，实际 ${admin_code}）；请检查 Caddyfile 与 shop-api 日志"
  fi
  log "/admin/* 反代自检通过：未登录返回 401"

  # HSTS / HTTP→HTTPS
  if ! curl -sI --max-time 8 --resolve "${DOMAIN}:443:127.0.0.1" "https://${DOMAIN}/healthz" | grep -qi '^strict-transport-security:'; then
    die "响应缺少 Strict-Transport-Security（HSTS）头"
  fi
  local redirect_code
  redirect_code="$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 --resolve "${DOMAIN}:80:127.0.0.1" "http://${DOMAIN}/healthz")"
  case "$redirect_code" in
    301|302|307|308) ;;
    *) die "HTTP 未跳转 HTTPS（期望 301/302/307/308，实际 ${redirect_code}）" ;;
  esac
  log "HTTPS 强制与 HSTS 自检通过（HTTP 跳转 ${redirect_code}）"
  end_stage
}

print_summary() {
  local total=$((SECONDS - SCRIPT_STARTED))
  local platform_note
  if [ "${PLATFORM_DB_COUNT:-0}" = "9" ]; then
    platform_note="complete（数据库 9/9；无临时平台 env）"
  else
    platform_note="pending（数据库 ${PLATFORM_DB_COUNT:-0}/9；.env 含临时引导占位；后台保存 9 项后重跑本脚本自动移除）"
  fi
  printf '\n================= 部署完成摘要（不打印任何密钥明文） =================\n' | tee -a "$DEPLOY_LOG"
  cat <<EOF | tee -a "$DEPLOY_LOG"
访问地址：https://${DOMAIN}/
健康检查：https://${DOMAIN}/healthz
源码版本：$(as_hope git -C "$SRC_DIR" rev-parse --short=12 HEAD)（$(as_hope git -C "$SRC_DIR" log -1 --format='%s' | cut -c1-80)）
发布目录：$(readlink -f "$CURRENT_LINK")
上一版本：${PREVIOUS_RELEASE:-无（首次部署）}
服务用户：${DEPLOY_USER}（nologin；systemd unit: shop-api；仅监听 127.0.0.1:8080）
数据库：${DB_NAME} @ 127.0.0.1:${DB_PORT}（hope_migrator=DDL / hope_app=仅 DML；operation_log 仅 SELECT/INSERT）
Redis：127.0.0.1:${REDIS_PORT}（本项目独立 hope-redis.service；仅缓存、不改系统 Redis；密码不回显）
环境文件：${ENV_FILE}（root 600）；迁移文件：${MIGRATE_ENV_FILE}（root 600，仅迁移用）
迁移前数据库备份：${DB_BACKUP_PATH:-无（首次建库或未执行）}
OSS：Endpoint=${OSS_ENDPOINT}；Bucket=${OSS_BUCKET}；PublicBase=${OSS_PUBLIC_BASE_URL}；模式=${OSS_MODE}
      Reminder：脚本未修改桶权限。默认公共读路径需手工在 OSS 控制台设为“公共读”；若保持私有，请手工配置 CDN 回源并设置 OSS_PUBLIC_BASE_URL 为 CDN 域名，否则图片会 403。
超管状态：${ADMIN_STATUS}
平台参数：${platform_note}
Caddy：KEEP_CADDY=${KEEP_CADDY}（1=保留现有站点+追加本项目；0=重写为仅本项目）；配置=${CADDYFILE} / ${CADDY_SITE_FILE}
       Caddyfile 备份：${CADDY_BACKUP:-无（首次）}
构建耗时（4 核，未限制并行）：
  migrate：${MIGRATE_BUILD_SECONDS}s；shop-api：${SHOP_BUILD_SECONDS}s
  npm ci：${NPM_CI_SECONDS}s；admin-web build：${ADMIN_BUILD_SECONDS}s；admin 工具：${HELPER_BUILD_SECONDS}s
部署总耗时：${total}s
日志：部署=${DEPLOY_LOG}；命令/构建输出=${BUILD_LOG}；应用=${LOG_DIR}/shop-api.log / shop-api.err.log
下一步：首次部署请按 FIRST_BOOT.md 登录后台修改超管密码、填写微信/支付/分享参数，然后重跑 deploy.sh 完成引导收尾；回滚与安全收尾见 README.md。
EOF
  if [ -n "$ADMIN_INITIAL_FILE" ] && [ -f "$ADMIN_INITIAL_FILE" ]; then
    printf '初始超管口令文件：%s（root 600；登录改密后请 shred -u 删除；不要截图/外传）\n' "$ADMIN_INITIAL_FILE" | tee -a "$DEPLOY_LOG"
  fi
  printf '=======================================================================\n' | tee -a "$DEPLOY_LOG"
}

# ============================ 主流程 ============================
main() {
  SCRIPT_STARTED=$SECONDS
  log "HOPE test3 部署开始：run_id=${RUN_ID}；日志目录=${LOG_DIR}"
  preflight
  gather_oss_inputs
  install_system_deps
  setup_swap
  create_user_and_dirs
  clone_or_update_repo
  generate_env_and_keys
  ensure_roles_and_database
  build_migrate_and_migrate
  build_app_and_frontend
  install_release_and_systemd
  start_and_self_check
  print_summary
}

main "$@"
