<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import PlatformGroupEditModal from '../components/settings/PlatformGroupEditModal.vue';
import PlatformDeleteModal from '../components/settings/PlatformDeleteModal.vue';
import {
  getPlatformSettings,
  runPlatformSelfCheck,
  type PlatformFieldView,
  type PlatformGroupCode,
  type PlatformSettingsResponse,
} from '../api/platform';
import { ApiClientError } from '../api/client';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import {
  certExpiryBadge,
  computeGroupStatus,
  fieldDisplayValue,
  fieldSpecOf,
  formatDateTimeZh,
  PLATFORM_FIELD_SPECS,
  PLATFORM_GROUP_META,
  selfCheckItemBadge,
  selfCheckOverallLabel,
  sourceChipClass,
  sourceText,
} from '../utils/platform';

const settings = ref<PlatformSettingsResponse | null>(null);
const loading = ref(true);
const loadError = ref('');
const loadErrorCode = ref('');
const decryptError = ref(false);
const checking = ref(false);
const checkError = ref('');
const notice = ref<{ kind: 'green' | 'blue' | 'red'; text: string } | null>(null);

const editGroup = ref<PlatformGroupCode | null>(null);
const deleteTarget = ref<PlatformFieldView | null>(null);

const isSuper = computed(() => Boolean(session.isSuperAdmin));

const groupSummaries = computed(() => {
  return PLATFORM_GROUP_META.map((meta) => ({
    meta,
    status: computeGroupStatus(meta.group, settings.value, decryptError.value),
  }));
});

const certField = computed<PlatformFieldView | undefined>(() => {
  for (const g of settings.value?.groups || []) {
    const found = g.fields.find((f) => f.field === 'wechat_pay_platform_public_key');
    if (found) return found;
  }
  return undefined;
});

const certBadge = computed(() => certExpiryBadge(certField.value?.metadata));

const report = computed(() => settings.value?.last_self_check || null);

const checkCounts = computed(() => {
  const items = report.value?.items || [];
  const unverified = report.value?.unverified?.length || 0;
  return {
    pass: items.filter((i) => i.status === 'pass').length,
    warn: items.filter((i) => i.status === 'warn').length,
    fail: items.filter((i) => i.status === 'fail').length,
    unverified,
  };
});

onMounted(() => {
  if (!session.hasPermission('platform:read')) {
    navigate('/admin/403', {
      perm: 'platform:read',
      message: '当前角色缺少 platform:read 权限，无法查看平台参数。',
      from: route.fullKey,
    }, { replace: true });
    return;
  }
  void loadSettings();
});

async function loadSettings(initial = false): Promise<void> {
  if (initial) loading.value = true;
  loadError.value = '';
  loadErrorCode.value = '';
  try {
    const res = await getPlatformSettings();
    settings.value = res;
    decryptError.value = false;
  } catch (err) {
    const apiErr = err instanceof ApiClientError ? err : null;
    const code = apiErr?.code || 'UNKNOWN_ERROR';
    if (apiErr?.status === 403) {
      navigate('/admin/403', {
        perm: 'platform:read',
        code,
        message: '当前账号缺少 platform:read 权限，服务端已拒绝读取平台参数。',
        from: route.fullKey,
      }, { replace: true });
      return;
    }
    if (code === 'PLATFORM_SECRET_DECRYPT_FAILED') {
      decryptError.value = true;
      settings.value = null;
      notice.value = null;
      return;
    }
    loadErrorCode.value = code;
    loadError.value = apiErr?.status === 0
      ? '网络连接失败，无法读取平台参数；未展示缓存或伪造状态。'
      : '平台参数读取失败，请重试；页面未展示伪造的配置或自检状态。';
  } finally {
    loading.value = false;
  }
}

async function onSelfCheck(): Promise<void> {
  if (checking.value || !session.hasPermission('platform:read')) return;
  checking.value = true;
  checkError.value = '';
  notice.value = null;
  try {
    const result = await runPlatformSelfCheck();
    if (settings.value) settings.value = { ...settings.value, last_self_check: result };
    decryptError.value = false;
    notice.value = {
      kind: result.overall === 'fail' ? 'red' : 'green',
      text: `本地自检已完成：${selfCheckOverallLabel(result.overall)}（${result.items.length} 项本地规则 + ${result.unverified.length} 项未验证）。本地校验不代表已在微信侧生效。`,
    };
  } catch (err) {
    const apiErr = err instanceof ApiClientError ? err : null;
    if (apiErr?.code === 'PLATFORM_SECRET_DECRYPT_FAILED') {
      decryptError.value = true;
      settings.value = null;
      return;
    }
    checkError.value = apiErr?.code === 'SUPER_ADMIN_ONLY'
      ? '无权限执行该操作（SUPER_ADMIN_ONLY）'
      : apiErr?.code === 'FORBIDDEN'
        ? '缺少 platform:read 权限，无法读取自检结果'
        : '本地自检请求失败，请稍后重试（未写入任何配置）';
  } finally {
    checking.value = false;
  }
}

function rowsForGroup(group: PlatformGroupCode): PlatformFieldView[] {
  const apiFields = settings.value?.groups.find((g) => g.group === group)?.fields || [];
  return PLATFORM_FIELD_SPECS.filter((spec) => spec.group === group).map((spec) => {
    const found = apiFields.find((f) => f.field === spec.key);
    if (found) return found;
    return {
      field: spec.key,
      label: spec.label,
      group,
      sensitive: spec.sensitive,
      configured: false,
      masked: null,
      source: 'missing',
    };
  });
}

function specLabel(field: string): string {
  return fieldSpecOf(field)?.dotKey || field;
}

function expiryNote(field: PlatformFieldView): string {
  const badge = certExpiryBadge(field.metadata);
  if (badge.status === 'warn_30d') return `${badge.label}（剩余 ${badge.daysRemaining ?? '—'} 天）`;
  if (badge.status === 'warn_7d') return `${badge.label}（剩余 ${badge.daysRemaining ?? '—'} 天）`;
  if (badge.status === 'expired') return '证书已过期 · 禁止保存并替换';
  if (badge.status === 'valid') return `有效期正常${badge.daysRemaining !== undefined ? `（剩余 ${badge.daysRemaining} 天）` : ''}`;
  return '';
}

function goAudit(): void {
  navigate('/admin/settings/log', { module: 'platform' });
}

function onGroupApplied(payload: { settings: PlatformSettingsResponse; message: string }): void {
  settings.value = payload.settings;
  decryptError.value = false;
  showToast(payload.message);
}

function onGroupReconciled(payload: { settings: PlatformSettingsResponse; message: string }): void {
  settings.value = payload.settings;
  decryptError.value = false;
}

function onFieldDeleted(payload: { source: string; fieldLabel: string; settings: PlatformSettingsResponse }): void {
  settings.value = payload.settings;
  decryptError.value = false;
  deleteTarget.value = null;
  notice.value = {
    kind: 'green',
    text: `已删除「${payload.fieldLabel}」的库内配置，当前来源：${sourceText(payload.source)}。已重新执行本地自检并写审计（仅字段名与来源）。`,
  };
  showToast(`已删除库内配置，当前来源：${sourceText(payload.source)}`);
}

function onDeleteError(code: string): void {
  if (code === 'SUPER_ADMIN_ONLY') {
    notice.value = { kind: 'red', text: '删除被拒绝：写操作仅超管可执行（403 SUPER_ADMIN_ONLY），已写失败审计。' };
  }
}
</script>

<template>
  <section class="page platform-page" data-testid="platform-page">
    <div class="page-head">
      <div>
        <h2 class="page-title">平台参数配置</h2>
        <p class="page-sub">
          小程序、微信支付与分享 3 组 9 字段集中配置。库内加密配置优先（db）、环境变量兜底（env）；库内密文解密失败直接报错（503），绝不回落环境变量。读取需 <span class="mono">platform:read</span>，写操作仅超管。
        </p>
      </div>
      <div class="page-actions">
        <button type="button" class="btn btn-secondary btn-sm" data-testid="platform-audit-btn" @click="goAudit">
          <Icon name="list" :size="13" />平台参数审计
        </button>
        <button
          type="button"
          class="btn btn-secondary btn-sm"
          :disabled="checking"
          title="手动执行只读本地自检（需 platform:read，不改配置、不写审计）"
          data-testid="platform-self-check-btn"
          @click="onSelfCheck"
        >
          <Icon name="refresh" :size="13" />{{ checking ? '自检中…' : '重新自检' }}
        </button>
      </div>
    </div>

    <div v-if="!isSuper" class="plt-banner plt-banner-gray plt-readonly-banner" data-testid="platform-readonly-banner">
      <div class="plt-banner-title">
        <Icon name="lock" :size="14" /><strong>只读视图 · 当前角色 {{ session.user?.role_name || '—' }}</strong>
        <span class="chip chip-gray mono">platform:read</span>
      </div>
      <div class="plt-banner-detail">
        当前账号仅具备读取权限，页面不展示保存、上传、替换与删除入口。可查看来源、掩码值、平台证书解析元数据与最近本地自检结果，并可触发只读本地自检（不改配置、不写审计）；写接口由服务端强制 403 SUPER_ADMIN_ONLY。
      </div>
    </div>
    <div v-else class="plt-banner plt-banner-blue">
      <div class="plt-banner-title">
        <Icon name="shield" :size="14" /><strong>超级管理员视图</strong>
        <span class="chip chip-blue">仅超管可写</span>
      </div>
      <div class="plt-banner-detail">按组原子提交、保存后自动本地自检；高危凭据 / 证书变更需二次确认；删除库内值需输入确认词。</div>
    </div>

    <!-- 证书到期预警条 -->
    <template v-if="!decryptError && certField && certField.metadata">
      <div v-if="certBadge.status === 'warn_30d'" class="plt-banner plt-banner-amber" data-testid="platform-cert-banner-warn30">
        <div class="plt-banner-title"><Icon name="clock" :size="14" /><strong>平台证书将在 {{ certBadge.daysRemaining ?? '—' }} 天后过期</strong><span class="chip chip-amber">30 天预警</span></div>
        <div class="plt-banner-detail">到期时间 {{ formatDateTimeZh(certField.metadata.not_after) }}。当前为 30 天预警，配置仍可使用；建议尽快上传新平台证书替换。</div>
      </div>
      <div v-else-if="certBadge.status === 'warn_7d'" class="plt-banner plt-banner-red" data-testid="platform-cert-banner-warn7">
        <div class="plt-banner-title"><Icon name="alert" :size="14" /><strong>平台证书将在 {{ certBadge.daysRemaining ?? '—' }} 天内过期，请立即更换</strong><span class="chip chip-red">7 天预警</span></div>
        <div class="plt-banner-detail">到期时间 {{ formatDateTimeZh(certField.metadata.not_after) }}。7 天预警允许保存生效，但请立即上传替换。</div>
      </div>
      <div v-else-if="certBadge.status === 'expired'" class="plt-banner plt-banner-red" data-testid="platform-cert-banner-expired">
        <div class="plt-banner-title"><Icon name="alert" :size="14" /><strong>平台证书已过期</strong><span class="chip chip-red">已过期</span></div>
        <div class="plt-banner-detail">过期时间 {{ formatDateTimeZh(certField.metadata.not_after) }}，禁止以过期证书保存。</div>
      </div>
    </template>

    <!-- 主密钥 / 解密故障：不回落 env、不展示字段值 -->
    <div v-if="decryptError" class="card" data-testid="platform-decrypt-error">
      <div class="card-head">
        <div class="card-title">主密钥故障 · 库内密文解密失败</div>
        <span class="chip chip-red mono">503 PLATFORM_SECRET_DECRYPT_FAILED</span>
      </div>
      <div class="card-body">
        <div class="plt-banner plt-banner-red" data-state="decrypt_failed">
          <div class="plt-banner-title"><Icon name="alert" :size="14" /><strong>无法解密数据库中的平台参数密文</strong></div>
          <div class="plt-banner-detail">
            请检查 CONFIG_ENCRYPTION_KEY 是否匹配或库内密文行是否被篡改。系统不会回退使用同名环境变量，也不会展示任何字段明文、掩码或环境变量回退值。请修复密钥 / 密文后重新读取。
          </div>
        </div>
        <div class="plt-status-grid" style="margin-top:16px">
          <div v-for="s in groupSummaries" :key="s.meta.group" class="plt-status-card" :data-group="s.meta.group">
            <div class="plt-status-title">{{ s.meta.title }} <span class="chip chip-red">主密钥故障</span></div>
            <div class="plt-muted" style="margin-top:8px;font-size:12px">字段来源与配置状态暂不可读（已阻断环境变量回退）</div>
          </div>
        </div>
        <div style="display:flex;gap:10px;margin-top:18px">
          <button type="button" class="btn btn-primary btn-sm" data-testid="platform-decrypt-retry-btn" @click="loadSettings(true)">重新读取</button>
          <button type="button" class="btn btn-secondary btn-sm" data-testid="platform-decrypt-audit-btn" @click="goAudit">查看失败审计</button>
        </div>
      </div>
    </div>

    <!-- 加载骨架屏 -->
    <div v-else-if="loading" class="card" data-testid="platform-loading-skeleton">
      <div class="card-body">
        <div class="plt-skeleton-line" style="width:40%"></div>
        <div class="plt-skeleton-line" style="width:90%;margin-top:14px"></div>
        <div class="plt-skeleton-line" style="width:82%;margin-top:12px"></div>
        <div class="plt-skeleton-line" style="width:76%;margin-top:12px"></div>
        <div class="plt-muted" style="margin-top:14px;font-size:12px">正在从服务端读取加密配置与本地自检结果…</div>
      </div>
    </div>

    <!-- 普通加载失败（非 503 解密失败） -->
    <div v-else-if="loadError" class="card" data-testid="platform-load-error">
      <div class="card-body">
        <div class="plt-banner plt-banner-red">
          <div class="plt-banner-title"><Icon name="alert" :size="14" /><strong>{{ loadError }}</strong></div>
          <div v-if="loadErrorCode" class="mono plt-banner-detail">{{ loadErrorCode }}</div>
        </div>
        <button type="button" class="btn btn-secondary btn-sm" style="margin-top:12px" data-testid="platform-load-retry-btn" @click="loadSettings(true)">重试读取</button>
      </div>
    </div>

    <template v-else>
      <div v-if="notice" class="plt-banner" :class="`plt-banner-${notice.kind}`" data-testid="platform-notice" role="status">
        <div class="plt-banner-title"><Icon :name="notice.kind === 'green' ? 'check' : 'alert'" :size="14" /><strong>{{ notice.text }}</strong></div>
      </div>
      <div v-if="checkError" class="plt-banner plt-banner-red" data-testid="platform-check-error" role="alert">
        <div class="plt-banner-title"><Icon name="alert" :size="14" /><strong>{{ checkError }}</strong></div>
      </div>

      <!-- 三组状态摘要 + 最近自检摘要 -->
      <div class="plt-summary-grid" data-testid="platform-summary-grid">
        <div v-for="s in groupSummaries" :key="s.meta.group" class="plt-summary-card" :data-group="s.meta.group" :data-testid="`platform-summary-${s.meta.group}`">
          <div class="plt-summary-head">
            <span class="plt-summary-title">{{ s.meta.title }}</span>
            <span class="chip" :class="s.status.chipClass" :data-testid="`platform-group-status-${s.meta.group}`">{{ s.status.text }}</span>
          </div>
          <div class="plt-summary-count">{{ s.status.configuredCount }} / {{ s.status.totalCount }} 已配置</div>
          <div class="plt-muted plt-small-line">库内配置 {{ s.status.dbCount }} 项 · 环境变量 {{ s.status.envCount }} 项</div>
          <div class="plt-muted plt-small-line">{{ s.meta.groupKeyText }}</div>
        </div>
        <div class="plt-summary-card" data-testid="platform-last-check-summary">
          <div class="plt-summary-head">
            <span class="plt-summary-title">最近本地自检</span>
            <span v-if="report" class="chip" :class="report.overall === 'fail' ? 'chip-red' : report.overall === 'warn' ? 'chip-amber' : 'chip-green'">
              {{ selfCheckOverallLabel(report.overall) }}
            </span>
          </div>
          <div class="plt-summary-time">{{ report ? formatDateTimeZh(report.checked_at) : '—' }}</div>
          <div class="plt-muted plt-small-line">{{ report?.items.length || 0 }} 项本地规则 · {{ report?.unverified.length || 0 }} 项未验证</div>
          <div class="plt-muted plt-small-line">读：platform:read · 写：仅超管</div>
        </div>
      </div>

      <!-- 三组字段明细 -->
      <div v-for="meta in PLATFORM_GROUP_META" :key="meta.group" class="card plt-group-card" :data-testid="`platform-card-${meta.group}`">
        <div class="card-head">
          <div>
            <div class="card-title">
              {{ meta.title }}
              <span v-if="groupSummaries.find((s) => s.meta.group === meta.group)" class="chip" :class="computeGroupStatus(meta.group, settings, false).chipClass">
                {{ computeGroupStatus(meta.group, settings, false).text }}
              </span>
              <span class="chip chip-gray">{{ computeGroupStatus(meta.group, settings, false).configuredCount }} / {{ computeGroupStatus(meta.group, settings, false).totalCount }} 已配置</span>
            </div>
            <div class="card-sub">{{ meta.desc }} 组标识：{{ meta.group }}。</div>
          </div>
          <div v-if="isSuper" class="page-actions">
            <button
              type="button"
              class="btn btn-primary btn-sm"
              :data-testid="`platform-edit-group-${meta.group}`"
              @click="editGroup = meta.group"
            >
              <Icon name="edit" :size="12" />编辑本组
            </button>
          </div>
        </div>
        <div class="tbl-wrap">
          <table class="tbl plt-table">
            <thead>
              <tr>
                <th style="width:27%">字段</th>
                <th style="width:31%">当前值（掩码）/ 元数据</th>
                <th style="width:12%">来源</th>
                <th>规则与状态</th>
                <th v-if="isSuper" style="width:112px">库内值操作</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="row in rowsForGroup(meta.group)"
                :key="row.field"
                :data-field="row.field"
                :data-source="row.source"
                :data-testid="`platform-row-${row.field}`"
              >
                <td>
                  <div class="plt-field-name">{{ row.label }}</div>
                  <div class="mono plt-key-line">{{ specLabel(row.field) }}</div>
                  <div class="mono plt-key-sub">{{ row.field }}</div>
                </td>
                <td>
                  <div class="plt-value-primary" :class="{ 'mono': row.sensitive || row.field !== 'wechat_pay_platform_public_key' }" :data-testid="`platform-value-${row.field}`">
                    {{ fieldDisplayValue(row).primary }}
                  </div>
                  <div class="plt-value-sub">{{ fieldDisplayValue(row).secondary }}</div>
                  <div v-if="row.field === 'wechat_pay_platform_public_key' && row.configured" style="margin-top:5px">
                    <span class="chip" :class="certExpiryBadge(row.metadata).chipClass" :data-testid="`platform-cert-badge-${certExpiryBadge(row.metadata).status}`">
                      {{ certExpiryBadge(row.metadata).label }}
                    </span>
                  </div>
                </td>
                <td>
                  <span class="chip" :class="sourceChipClass(row.source)" :data-testid="`platform-source-${row.field}`">{{ sourceText(row.source) }}</span>
                  <div class="mono plt-key-sub" style="margin-top:4px">{{ row.source }}</div>
                </td>
                <td>
                  <div v-if="expiryNote(row)" class="plt-status-note">{{ expiryNote(row) }}</div>
                  <div v-if="row.updated_by_name && row.source === 'db'" class="plt-muted plt-small-line">
                    v{{ row.version || 1 }} · {{ row.updated_by_name }} · {{ formatDateTimeZh(row.updated_at) }}
                  </div>
                  <div v-else class="plt-muted plt-small-line">{{ fieldSpecOf(row.field)?.ruleText }}</div>
                </td>
                <td v-if="isSuper">
                  <button
                    v-if="row.source === 'db'"
                    type="button"
                    class="btn btn-danger btn-sm"
                    :data-testid="`platform-delete-${row.field}`"
                    @click="deleteTarget = row"
                  >
删除库内值
</button>
                  <span v-else class="plt-muted plt-small-line">非库内来源</span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>

      <!-- 本地自检结果 -->
      <div v-if="report" class="card" data-testid="platform-self-check-panel">
        <div class="card-head">
          <div>
            <div class="card-title">
              最近本地自检结果
              <span class="chip" :class="report.overall === 'fail' ? 'chip-red' : report.overall === 'warn' ? 'chip-amber' : 'chip-green'">{{ selfCheckOverallLabel(report.overall) }}</span>
            </div>
            <div class="card-sub">检查时间 {{ formatDateTimeZh(report.checked_at) }} · 仅本地静态与密码学校验，不发起任何微信网络请求</div>
          </div>
          <div style="display:flex;gap:6px;flex-wrap:wrap">
            <span class="chip chip-green">通过 {{ checkCounts.pass }}</span>
            <span class="chip" :class="checkCounts.fail > 0 ? 'chip-red' : 'chip-gray'">失败 {{ checkCounts.fail }}</span>
            <span v-if="checkCounts.warn > 0" class="chip chip-amber">预警 {{ checkCounts.warn }}</span>
            <span class="chip chip-gray">未验证 {{ checkCounts.unverified }}</span>
          </div>
        </div>
        <div class="card-body">
          <div class="plt-banner plt-banner-gray" style="margin-bottom:14px">
            自检边界：自检仅做本地检查，不发起微信网络请求；固定提示「本地配置校验通过，不代表已在微信侧生效」。不验证凭据在微信侧真伪，不验证商户号与私钥匹配，不验证回调地址公网可达。手动自检不写操作日志。
          </div>
          <div class="plt-check-grid">
            <div v-for="item in report.items" :key="item.code" class="plt-check-item" :data-code="item.code" :data-status="item.status">
              <div class="plt-check-item-top">
                <span class="plt-check-name">{{ item.name }}</span>
                <span class="chip" :class="selfCheckItemBadge(item.status).chipClass" :data-testid="`platform-check-status-${item.code}`">
                  {{ selfCheckItemBadge(item.status).text }}
                </span>
              </div>
              <div class="mono plt-key-sub">{{ item.code }}<span v-if="item.field"> · {{ item.field }}</span></div>
              <div class="plt-check-msg">{{ item.message }}</div>
            </div>
          </div>

          <div class="plt-unverified-section" data-testid="platform-unverified-list">
            <div class="plt-unverified-title">未验证项（本地无法判定，固定标记「未验证」）</div>
            <div class="plt-unverified-grid">
              <div v-for="u in report.unverified" :key="u.code" class="plt-check-item" :data-code="u.code" data-status="unverified">
                <div class="plt-check-item-top">
                  <span class="plt-check-name">{{ u.name }}</span>
                  <span class="chip chip-gray" data-testid="platform-unverified-badge">未验证</span>
                </div>
                <div class="mono plt-key-sub">{{ u.code }}</div>
                <div class="plt-check-msg">{{ u.message }}</div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- 来源优先级与审计口径 -->
      <div class="plt-bottom-grid">
        <div class="card">
          <div class="card-head"><div class="card-title">来源优先级与解密口径</div></div>
          <div class="card-body">
            <div class="plt-source-row"><span class="chip chip-blue">db · 库内配置</span><span>库内有密文且可解密，优先使用并覆盖环境变量</span></div>
            <div class="plt-source-row"><span class="chip chip-gray">env · 环境变量</span><span>库内无该字段，回落启动期环境变量快照</span></div>
            <div class="plt-source-row"><span class="chip chip-gray">missing · 未配置</span><span>库内与环境变量均无该字段</span></div>
            <div class="plt-source-row"><span class="chip chip-red">503 解密失败</span><span>明确报错（主密钥故障），绝不回落环境变量</span></div>
          </div>
        </div>
        <div class="card">
          <div class="card-head">
            <div class="card-title">操作日志与审计口径</div>
            <button type="button" class="btn btn-secondary btn-sm" data-testid="platform-audit-card-btn" @click="goAudit">查看 09 操作日志</button>
          </div>
          <div class="card-body">
            <p class="plt-p">审计记录模块 <span class="mono">platform</span>，只包含本次变更的字段名数组、来源变化（<span class="mono">db / env / missing</span>）、结果与错误码。</p>
            <p class="plt-p plt-muted">绝不记录字段值明文、密文、掩码片段、长度、指纹、PEM 或证书序列号；日志详情只读，不可修改或删除。</p>
          </div>
        </div>
      </div>
    </template>

    <PlatformGroupEditModal
      v-if="editGroup"
      :open="Boolean(editGroup)"
      :group="editGroup"
      :settings="settings"
      :is-super="isSuper"
      @close="editGroup = null"
      @applied="onGroupApplied"
      @reconciled="onGroupReconciled"
    />
    <PlatformDeleteModal
      :field="deleteTarget"
      @close="deleteTarget = null"
      @deleted="onFieldDeleted"
      @error="onDeleteError"
    />
  </section>
</template>
