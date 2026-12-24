<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import UserDisableDialog from '../components/user/UserDisableDialog.vue';
import UserEnableDialog from '../components/user/UserEnableDialog.vue';
import { ApiClientError } from '../api/client';
import {
  disableAdminUser,
  enableAdminUser,
  getAdminUserDetail,
  listAdminUserBalances,
  listAdminUserPoints,
  type AdminUserDetail,
  type BalanceLedgerListResponse,
  type PointLedgerListResponse,
} from '../api/users';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { navigate, navigateFull, route } from '../router';
import { formatCents, formatFullTime, formatShortTime } from '../utils/format';
import {
  avatarTone,
  balanceBizLabel,
  formatDisplayPhone,
  formatPoints,
  formatSignedPoints,
  formatSignedYuan,
  levelChipClass,
  pointBizLabel,
  registeredDaysText,
  statusActionLabel,
} from '../utils/user';

const userId = Number(route.query.id || 0);

const detail = ref<AdminUserDetail | null>(null);
const loading = ref(true);
const loadError = ref('');
const notFound = ref(false);

const showFullPhone = ref(false);
const phoneLoading = ref(false);
const phoneError = ref('');

const ledgerTab = ref<'points' | 'balance'>(route.query.tab === 'balance' ? 'balance' : 'points');
const pPage = ref(1);
const bPage = ref(1);
const pData = ref<PointLedgerListResponse | null>(null);
const bData = ref<BalanceLedgerListResponse | null>(null);
const pLoading = ref(false);
const bLoading = ref(false);
const pError = ref('');
const bError = ref('');
const bLoadedOnce = ref(false);

const disableOpen = ref(false);
const enableOpen = ref(false);
const actionLoading = ref(false);
const actionServerError = ref('');
const avatarLoadFailed = ref(false);

const canWrite = computed(() => session.hasPermission('user:write'));
const activeIdentity = computed(() => detail.value?.identities.find((i) => i.active) || null);
const displayPhone = computed(() => detail.value ? formatDisplayPhone(showFullPhone.value ? detail.value.phone_full : null, detail.value.phone_masked) : '—');

onMounted(() => {
  if (!userId) {
    loading.value = false;
    notFound.value = true;
    loadError.value = '缺少用户 ID 参数';
    return;
  }
  void loadDetail(false);
  if (ledgerTab.value === 'balance') void loadBalances(1);
  else void loadPoints(1);
});

async function loadDetail(includePhone: boolean): Promise<void> {
  if (!detail.value) loading.value = true;
  loadError.value = '';
  try {
    const res = await getAdminUserDetail(userId, { includePhone });
    detail.value = res;
    showFullPhone.value = includePhone && Boolean(res.phone_full);
    avatarLoadFailed.value = false;
  } catch (err) {
    loadError.value = err instanceof Error ? err.message : '用户详情加载失败';
    if (err instanceof ApiClientError && err.status === 404) notFound.value = true;
  } finally {
    loading.value = false;
  }
}

async function revealPhone(): Promise<void> {
  if (phoneLoading.value) return;
  phoneLoading.value = true;
  phoneError.value = '';
  try {
    const res = await getAdminUserDetail(userId, { includePhone: true, skipForbiddenRedirect: true });
    detail.value = res;
    showFullPhone.value = Boolean(res.phone_full);
  } catch (err) {
    showFullPhone.value = false;
    if (detail.value) detail.value.phone_full = null;
    if (err instanceof ApiClientError && err.status === 403) {
      phoneError.value = `申请查看完整手机号被服务端拒绝（403 ${err.code}），已记录失败审计，仍仅展示脱敏手机号。`;
    } else {
      phoneError.value = err instanceof Error ? err.message : '查看完整手机号失败';
    }
  } finally {
    phoneLoading.value = false;
  }
}

async function hidePhone(): Promise<void> {
  showFullPhone.value = false;
  if (detail.value) detail.value.phone_full = null;
  phoneError.value = '';
  await loadDetail(false);
}

async function loadPoints(targetPage: number): Promise<void> {
  pLoading.value = true;
  pError.value = '';
  try {
    const res = await listAdminUserPoints(userId, { page: targetPage, page_size: 20 });
    pData.value = res;
    pPage.value = res.page;
  } catch (err) {
    pError.value = err instanceof Error ? err.message : '积分流水加载失败';
  } finally {
    pLoading.value = false;
  }
}

async function loadBalances(targetPage: number): Promise<void> {
  bLoading.value = true;
  bError.value = '';
  try {
    const res = await listAdminUserBalances(userId, { page: targetPage, page_size: 20 });
    bData.value = res;
    bPage.value = res.page;
    bLoadedOnce.value = true;
  } catch (err) {
    bError.value = err instanceof Error ? err.message : '余额流水加载失败';
  } finally {
    bLoading.value = false;
  }
}

function switchTab(tab: 'points' | 'balance'): void {
  ledgerTab.value = tab;
  if (tab === 'balance' && !bLoadedOnce.value) void loadBalances(1);
}

function goBack(): void {
  const from = String(route.query.from || '');
  if (from.startsWith('/admin/user')) navigateFull(from, { replace: true });
  else navigate('/admin/user', {}, { replace: true });
}

function openOrdersTip(): void {
  showToast('我的订单属 03 订单模块，本期不接入');
}

async function confirmDisable(payload: { reason: string; note: string }): Promise<void> {
  if (!detail.value || actionLoading.value) return;
  actionLoading.value = true;
  actionServerError.value = '';
  try {
    await disableAdminUser(detail.value.id, payload);
    disableOpen.value = false;
    showToast('已禁用账号，登录态立即失效，审计已写入');
    await Promise.all([loadDetail(showFullPhone.value), ledgerTab.value === 'points' ? loadPoints(1) : loadBalances(1)]);
  } catch (err) {
    actionServerError.value = err instanceof Error ? err.message : '禁用失败';
    if (err instanceof ApiClientError && err.code === 'USER_ALREADY_DISABLED') {
      actionServerError.value = `已是禁用状态：${err.message}`;
    } else if (err instanceof ApiClientError && err.status === 403) {
      actionServerError.value = `无权限执行该操作（403）：${err.message}`;
    }
  } finally {
    actionLoading.value = false;
  }
}

async function confirmEnable(): Promise<void> {
  if (!detail.value || actionLoading.value) return;
  actionLoading.value = true;
  actionServerError.value = '';
  try {
    await enableAdminUser(detail.value.id);
    enableOpen.value = false;
    showToast('已启用账号，用户可重新登录');
    await loadDetail(showFullPhone.value);
  } catch (err) {
    actionServerError.value = err instanceof ApiClientError && err.code === 'USER_ALREADY_ENABLED'
      ? `当前已是正常状态：${err.message}`
      : err instanceof Error ? err.message : '启用失败';
  } finally {
    actionLoading.value = false;
  }
}
</script>

<template>
  <section class="page" data-testid="user-detail-page">
    <div class="back-link" data-testid="user-detail-back" @click="goBack"><Icon name="back" :size="13" />返回用户列表</div>

    <div v-if="loading" class="card" data-state="loading" data-testid="user-detail-loading">
      <div class="card-body">
        <div class="skeleton" style="height:54px;width:60%;margin-bottom:20px"></div>
        <div class="skeleton" style="height:90px;width:100%;margin-bottom:16px"></div>
        <div class="skeleton" style="height:220px;width:100%"></div>
      </div>
    </div>

    <div v-else-if="!detail" class="card empty-state" data-state="error" data-testid="user-detail-error">
      <div class="empty-icon" style="color:var(--red);background:var(--red-soft)"><Icon name="alert" :size="28" /></div>
      <div class="empty-title">{{ notFound ? '用户不存在' : '用户详情加载失败' }}</div>
      <div class="empty-desc">{{ loadError }}</div>
      <div style="display:flex;gap:10px;justify-content:center">
        <button type="button" class="btn btn-secondary" @click="goBack">返回列表</button>
        <button v-if="!notFound" type="button" class="btn btn-primary" data-testid="user-detail-retry-btn" @click="loadDetail(showFullPhone)">重新加载</button>
      </div>
    </div>

    <template v-else>
      <div class="u-detail-head">
        <div class="u-detail-id">
          <div class="u-avatar lg" :class="avatarTone(detail.id)">
            <img v-if="!detail.avatar_is_default && detail.avatar_url && !avatarLoadFailed" :src="detail.avatar_url" :alt="detail.nickname" @error="avatarLoadFailed = true" />
            <span v-else>{{ (detail.nickname || '微').slice(0, 1) }}</span>
          </div>
          <div>
            <div class="u-detail-name">
              <span data-testid="user-detail-nickname">{{ detail.nickname }}</span>
              <span v-if="detail.status === 1" class="chip chip-green"><span class="dot"></span>正常</span>
              <span v-else class="chip chip-red" data-testid="user-detail-disabled-chip"><span class="dot"></span>禁用</span>
              <span :class="levelChipClass(detail.level_value)" data-testid="user-detail-level">{{ detail.level_name }}</span>
            </div>
            <div class="u-detail-meta">
              <span class="num" data-testid="user-detail-no">{{ detail.user_no }}</span>
              <span class="num" data-testid="user-detail-phone">{{ displayPhone }}</span>
              <span>{{ detail.wechat_bound ? '微信已绑定' : '微信未绑定' }}</span>
              <span>{{ registeredDaysText(detail.registered_at) }}</span>
            </div>
          </div>
        </div>
        <div class="page-actions">
          <button type="button" class="btn btn-secondary" aria-disabled="true" data-testid="user-view-orders-btn" @click="openOrdersTip">查看订单</button>
          <button
            v-if="detail.status === 1"
            type="button"
            class="btn btn-danger"
            :disabled="!canWrite"
            :title="canWrite ? '' : '缺少 user:write 权限'"
            data-testid="user-detail-disable-btn"
            @click="actionServerError = ''; disableOpen = true"
          >
禁用账号
</button>
          <button
            v-else
            type="button"
            class="btn btn-primary"
            :disabled="!canWrite"
            :title="canWrite ? '' : '缺少 user:write 权限'"
            data-testid="user-detail-enable-btn"
            @click="actionServerError = ''; enableOpen = true"
          >
启用账号
</button>
        </div>
      </div>

      <div class="u-stat-grid">
        <div class="u-stat">
          <div class="u-stat-label"><Icon name="star" :size="12" />积分</div>
          <div class="u-stat-value" data-testid="user-detail-points">{{ formatPoints(detail.points.balance) }}<small>分</small></div>
          <div class="u-stat-sub">累计获得 {{ formatPoints(detail.points.total_earned) }} · 消耗 {{ formatPoints(detail.points.total_spent) }}</div>
        </div>
        <div class="u-stat">
          <div class="u-stat-label"><Icon name="wallet" :size="12" />余额</div>
          <div class="u-stat-value" data-testid="user-detail-balance">¥{{ detail.balance.balance_yuan }}</div>
          <div class="u-stat-sub">{{ formatPoints(detail.balance.balance_cents) }} 分 · 仅佣金入账</div>
        </div>
        <div class="u-stat">
          <div class="u-stat-label"><Icon name="shield" :size="12" />等级</div>
          <div class="u-stat-value" style="font-size:17px">{{ detail.level_name }}</div>
          <div class="u-stat-sub">等级值 {{ detail.level_value }} · 由 10 营销维护</div>
        </div>
        <div class="u-stat">
          <div class="u-stat-label"><Icon name="clock" :size="12" />最近登录</div>
          <div class="u-stat-value" style="font-size:17px">{{ formatShortTime(detail.last_login_at) }}</div>
          <div class="u-stat-sub">注册于 {{ formatFullTime(detail.registered_at) }}</div>
        </div>
      </div>

      <div class="u-detail-grid">
        <div class="card">
          <div class="card-head">
            <div class="card-title">基本资料</div>
            <span class="hint">{{ showFullPhone && detail.phone_full ? '手机号已授权查看全量 · 本次查看已写审计' : '手机号默认脱敏展示' }}</span>
          </div>
          <div class="card-body">
            <div v-if="phoneError" class="alert-banner" style="margin:0 0 14px" data-testid="user-phone-error">
              <Icon name="lock" :size="14" /><div>{{ phoneError }}</div>
            </div>
            <div class="u-kv-grid">
              <div class="u-kv"><div class="u-kv-label">用户 ID</div><div class="u-kv-value num">{{ detail.user_no }}</div></div>
              <div class="u-kv">
                <div class="u-kv-label">手机号</div>
                <div class="u-kv-value num">
                  <span>{{ displayPhone }}</span>
                  <button
                    v-if="!showFullPhone"
                    type="button"
                    class="btn-link"
                    style="font-size:11px"
                    :disabled="phoneLoading"
                    data-testid="user-phone-reveal-btn"
                    @click="revealPhone"
                  >
{{ phoneLoading ? '查询中…' : '查看完整手机号' }}
</button>
                  <button v-else type="button" class="btn-link" style="font-size:11px" data-testid="user-phone-hide-btn" @click="hidePhone">隐藏</button>
                </div>
              </div>
              <div class="u-kv"><div class="u-kv-label">昵称</div><div class="u-kv-value">{{ detail.nickname }}</div></div>
              <div class="u-kv">
                <div class="u-kv-label">头像来源</div>
                <div class="u-kv-value">{{ detail.avatar_is_default ? '默认头像（资料未完善）' : '微信头像 · 已转存 OSS' }}</div>
              </div>
              <div class="u-kv"><div class="u-kv-label">openid（脱敏）</div><div class="u-kv-value num">{{ activeIdentity?.openid_masked || '未绑定' }}</div></div>
              <div class="u-kv"><div class="u-kv-label">unionid（脱敏）</div><div class="u-kv-value num">{{ activeIdentity?.unionid_masked || '可空 · 未提供' }}</div></div>
              <div class="u-kv"><div class="u-kv-label">绑定时间</div><div class="u-kv-value num">{{ formatFullTime(activeIdentity?.bound_at) }}</div></div>
              <div class="u-kv"><div class="u-kv-label">最近登录</div><div class="u-kv-value num">{{ formatFullTime(detail.last_login_at) }}</div></div>
            </div>

            <div v-if="detail.identities.length" class="u-id-list" data-testid="user-identities">
              <div class="u-id-row" style="background:transparent;padding:0 2px;font-weight:600;color:var(--text)">
                <span>微信绑定记录（含换绑历史）</span><span>状态</span>
              </div>
              <div v-for="idn in detail.identities" :key="idn.id" class="u-id-row" :data-identity-id="idn.id" :data-active="idn.active ? '1' : '0'">
                <span class="num">openid {{ idn.openid_masked }} · 绑定 {{ formatShortTime(idn.bound_at) }}</span>
                <span :class="idn.active ? 'chip chip-green' : 'chip chip-gray'">{{ idn.active ? '当前绑定' : `已解绑 ${formatShortTime(idn.unbound_at)}` }}</span>
              </div>
            </div>
          </div>
          <div class="u-card-foot">手机号以密文 + 哈希存储，检索走哈希与前缀匹配；更换微信在登录流程中完成换绑并写审计。</div>
        </div>

        <div class="card">
          <div class="card-head"><div class="card-title">状态与操作</div></div>
          <div class="card-body u-status-box">
            <div class="u-status-line"><span class="k">当前状态</span><span :class="detail.status === 1 ? 'chip chip-green' : 'chip chip-red'">{{ detail.status === 1 ? '正常' : '禁用' }}</span></div>
            <div class="u-status-line"><span class="k">登录态</span><b>{{ detail.status === 1 ? '有效 · 7 天' : '已撤销（禁用即刻失效）' }}</b></div>
            <div class="u-status-line"><span class="k">最近状态变更</span><span>{{ detail.latest_status_log ? `${statusActionLabel(detail.latest_status_log.action)} · ${formatShortTime(detail.latest_status_log.created_at)}` : '无' }}</span></div>

            <div v-if="detail.status === 0" class="u-reason-box" data-testid="user-disable-info">
              <div>禁用原因：{{ detail.disabled_reason || '—' }}</div>
              <div style="margin-top:4px">操作人：{{ detail.disabled_by_name || '系统' }}<span v-if="detail.disabled_at"> · {{ formatFullTime(detail.disabled_at) }}</span></div>
            </div>

            <div class="danger-box">
              <Icon name="alert" :size="14" />
              <div>{{ detail.status === 1 ? '禁用后立即失效登录态，小程序请求返回 403；资产、积分、余额与流水全部保留。' : '启用后用户可重新登录；旧会话不会复活，积分、余额与历史流水保持不变。' }}</div>
            </div>

            <button
              v-if="detail.status === 1"
              type="button"
              class="btn btn-danger"
              style="width:100%"
              :disabled="!canWrite"
              data-testid="user-side-disable-btn"
              @click="actionServerError = ''; disableOpen = true"
            >
{{ canWrite ? '禁用账号' : '禁用账号（无 user:write 权限）' }}
</button>
            <button
              v-else
              type="button"
              class="btn btn-secondary"
              style="width:100%"
              :disabled="!canWrite"
              data-testid="user-side-enable-btn"
              @click="actionServerError = ''; enableOpen = true"
            >
{{ canWrite ? '启用账号' : '启用账号（无 user:write 权限）' }}
</button>
          </div>
          <div class="u-card-foot">禁用 / 启用 / 换绑均记录操作人、时间与原因；本期不提供重置登录态操作。</div>
        </div>
      </div>

      <!-- 流水卡片 -->
      <div class="card" style="margin-top:16px" data-testid="user-ledger-card">
        <div class="u-tabs">
          <div class="u-tabs-left">
            <button type="button" class="u-tab" :class="{ 'is-active': ledgerTab === 'points' }" data-testid="user-tab-points" @click="switchTab('points')">积分流水</button>
            <button type="button" class="u-tab" :class="{ 'is-active': ledgerTab === 'balance' }" data-testid="user-tab-balance" @click="switchTab('balance')">余额流水</button>
          </div>
          <span class="hint">每页 20 条 · 按 id 倒序</span>
        </div>

        <template v-if="ledgerTab === 'points'">
          <div v-if="pLoading && !pData" class="card-body" data-state="loading">
            <div v-for="i in 4" :key="i" class="skeleton" style="height:26px;margin-bottom:10px"></div>
          </div>
          <div v-else-if="pError && !pData?.items.length" class="empty-state" data-state="error" data-testid="user-points-error">
            <div class="empty-title">积分流水加载失败</div>
            <div class="empty-desc">{{ pError }}</div>
            <button type="button" class="btn btn-secondary" @click="loadPoints(pPage)">重试</button>
          </div>
          <div v-else-if="!pData?.items.length" class="empty-state" style="padding:32px 20px" data-state="empty" data-testid="user-points-empty">
            <div class="empty-title">暂无积分流水</div>
            <div class="empty-desc" style="margin-bottom:0">积分发放与扣减由 10 营销写入后会在此展示。</div>
          </div>
          <template v-else>
            <table class="tbl u-mini-tbl" data-state="success" data-testid="user-points-table">
              <thead><tr><th>时间</th><th>类型</th><th>变动</th><th>变动后</th><th>业务单号</th><th class="th-right">来源</th></tr></thead>
              <tbody>
                <tr v-for="row in pData.items" :key="row.id" :data-ledger-id="row.id">
                  <td class="muted num">{{ formatShortTime(row.created_at) }}</td>
                  <td :title="row.biz_type">{{ pointBizLabel(row.biz_type, row.remark) }}</td>
                  <td :class="row.change_amount >= 0 ? 'u-amt-plus' : 'u-amt-minus'">{{ formatSignedPoints(row.change_amount) }}</td>
                  <td class="num">{{ formatPoints(row.balance_after) }}</td>
                  <td class="num">{{ row.biz_id }}</td>
                  <td class="muted td-right" style="font-size:12px">{{ row.remark || '10 营销' }}</td>
                </tr>
              </tbody>
            </table>
            <div v-if="pError" class="u-ledger-error-bar" data-testid="user-points-more-error" @click="loadPoints(pPage)">
              <span>加载失败：{{ pError }}（已保留已加载流水，点击重试）</span>
            </div>
            <div class="u-ledger-foot">
              <span>共 {{ formatPoints(pData.total) }} 条积分流水 · 第 {{ pPage }} / {{ Math.max(1, Math.ceil(pData.total / 20)) }} 页</span>
              <div class="pager-pages">
                <button type="button" class="pg" aria-label="上一页" :disabled="pLoading || pPage <= 1" data-testid="user-points-prev" @click="loadPoints(pPage - 1)">‹</button>
                <button type="button" class="pg" aria-label="下一页" :disabled="pLoading || !pData.has_more" data-testid="user-points-next" @click="loadPoints(pPage + 1)">›</button>
              </div>
            </div>
          </template>
        </template>

        <template v-else>
          <div v-if="bLoading && !bData" class="card-body" data-state="loading">
            <div v-for="i in 4" :key="i" class="skeleton" style="height:26px;margin-bottom:10px"></div>
          </div>
          <div v-else-if="bError && !bData?.items.length" class="empty-state" data-state="error" data-testid="user-balance-error">
            <div class="empty-title">余额流水加载失败</div>
            <div class="empty-desc">{{ bError }}</div>
            <button type="button" class="btn btn-secondary" @click="loadBalances(bPage)">重试</button>
          </div>
          <div v-else-if="!bData?.items.length" class="empty-state" style="padding:32px 20px" data-state="empty" data-testid="user-balance-empty">
            <div class="empty-title">暂无余额流水</div>
            <div class="empty-desc" style="margin-bottom:0">余额仅由 04 佣金入账与回冲扣款写入，不充值、不提现。</div>
          </div>
          <template v-else>
            <table class="tbl" data-state="success" data-testid="user-balance-table">
              <thead><tr><th>时间</th><th>类型</th><th>变动</th><th>变动后</th><th>来源单号</th><th class="th-right">来源</th></tr></thead>
              <tbody>
                <tr v-for="row in bData.items" :key="row.id" :data-ledger-id="row.id">
                  <td class="muted num">{{ formatShortTime(row.created_at) }}</td>
                  <td>{{ balanceBizLabel(row.biz_type) }}</td>
                  <td :class="row.change_cents >= 0 ? 'u-amt-plus' : 'u-amt-minus'">{{ formatSignedYuan(row.change_cents) }}</td>
                  <td class="num">{{ formatCents(row.balance_after_cents) }}</td>
                  <td class="num">{{ row.biz_id }}</td>
                  <td class="muted td-right" style="font-size:12px">{{ row.biz_type === 'commission' ? '04 佣金' : '04 退款回冲' }}</td>
                </tr>
              </tbody>
            </table>
            <div v-if="bError" class="u-ledger-error-bar" data-testid="user-balance-more-error" @click="loadBalances(bPage)">
              <span>加载失败：{{ bError }}（已保留已加载流水，点击重试）</span>
            </div>
            <div class="u-ledger-foot">
              <span>共 {{ formatPoints(bData.total) }} 条余额流水 · 第 {{ bPage }} / {{ Math.max(1, Math.ceil(bData.total / 20)) }} 页</span>
              <div class="pager-pages">
                <button type="button" class="pg" aria-label="上一页" :disabled="bLoading || bPage <= 1" data-testid="user-balance-prev" @click="loadBalances(bPage - 1)">‹</button>
                <button type="button" class="pg" aria-label="下一页" :disabled="bLoading || !bData.has_more" data-testid="user-balance-next" @click="loadBalances(bPage + 1)">›</button>
              </div>
            </div>
          </template>
        </template>
      </div>

      <!-- 状态审计 -->
      <div class="card" style="margin-top:16px">
        <div class="card-head"><div class="card-title">状态与审计记录</div><span class="hint">最近 20 条 · 操作人、前后状态与原因</span></div>
        <div v-if="!detail.status_logs.length" class="empty-state" style="padding:24px"><div class="empty-desc">暂无状态审计记录</div></div>
        <div v-else class="u-audit-list" data-testid="user-audit-table">
          <div v-for="log in detail.status_logs" :key="log.id" class="u-audit-row" :data-action="log.action" data-testid="user-audit-row">
            <div class="u-audit-head">
              <b>{{ statusActionLabel(log.action) }}<span class="muted" style="font-weight:400"> · 操作人 {{ log.operator_name }}</span></b>
              <span class="muted num">{{ formatFullTime(log.created_at) }}</span>
            </div>
            <div class="u-audit-reason">{{ log.reason || '无补充说明' }}<span v-if="log.before_status !== null && log.after_status !== null"> · 状态 {{ log.before_status }} → {{ log.after_status }}</span></div>
          </div>
        </div>
      </div>

      <UserDisableDialog
        :open="disableOpen"
        :user="detail"
        :loading="actionLoading"
        :server-error="actionServerError"
        @close="!actionLoading && (disableOpen = false)"
        @submit="confirmDisable"
      />
      <UserEnableDialog
        :open="enableOpen"
        :user="detail"
        :loading="actionLoading"
        :server-error="actionServerError"
        @close="!actionLoading && (enableOpen = false)"
        @confirm="confirmEnable"
      />
    </template>
  </section>
</template>
