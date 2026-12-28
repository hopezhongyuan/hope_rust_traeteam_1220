<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import Icon from '../components/Icon.vue';
import UserDisableDialog from '../components/user/UserDisableDialog.vue';
import UserEnableDialog from '../components/user/UserEnableDialog.vue';
import { ApiClientError } from '../api/client';
import {
  disableAdminUser,
  enableAdminUser,
  listAdminUsers,
  type AdminUserItem,
} from '../api/users';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { navigate, route } from '../router';
import { formatCents, formatShortTime } from '../utils/format';
import {
  USER_LEVEL_OPTIONS,
  formatPoints,
  levelChipClass,
} from '../utils/user';

const failedAvatars = ref<Set<number>>(new Set());

function onAvatarError(id: number): void {
  const next = new Set(failedAvatars.value);
  next.add(id);
  failedAvatars.value = next;
}

const pageSize = 20;

const filters = reactive({
  keyword: String(route.query.keyword || ''),
  level_value: route.query.level_value ? Number(route.query.level_value) : ('' as number | ''),
  status: route.query.status !== undefined && route.query.status !== '' ? Number(route.query.status) : ('' as number | ''),
});

const page = ref(Math.max(1, Number(route.query.page) || 1));
const items = ref<AdminUserItem[]>([]);
const total = ref(0);
const loading = ref(true);
const loadError = ref('');

const disableTarget = ref<AdminUserItem | null>(null);
const enableTarget = ref<AdminUserItem | null>(null);
const actionLoading = ref(false);
const actionServerError = ref('');

const canWrite = computed(() => session.hasPermission('user:write'));
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / pageSize)));
const pageNumbers = computed(() => {
  const pages: (number | string)[] = [];
  const tp = totalPages.value;
  if (tp <= 7) {
    for (let i = 1; i <= tp; i++) pages.push(i);
    return pages;
  }
  const start = Math.max(2, page.value - 1);
  const end = Math.min(tp - 1, page.value + 1);
  pages.push(1);
  if (start > 2) pages.push('…');
  for (let i = start; i <= end; i++) pages.push(i);
  if (end < tp - 1) pages.push('…');
  pages.push(tp);
  return pages;
});

const tableState = computed(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});

onMounted(() => {
  void loadList();
});

function syncListUrl(): void {
  navigate('/admin/user', {
    keyword: filters.keyword.trim() || undefined,
    level_value: filters.level_value === '' ? undefined : filters.level_value,
    status: filters.status === '' ? undefined : filters.status,
    page: page.value > 1 ? page.value : undefined,
  }, { replace: true });
}

function listFromKey(): string {
  const params: Record<string, string> = {};
  if (filters.keyword.trim()) params.keyword = filters.keyword.trim();
  if (filters.level_value !== '') params.level_value = String(filters.level_value);
  if (filters.status !== '') params.status = String(filters.status);
  if (page.value > 1) params.page = String(page.value);
  const qs = new URLSearchParams(params).toString();
  return `/admin/user${qs ? `?${qs}` : ''}`;
}

let loadSeq = 0;

async function loadList(): Promise<void> {
  const seq = ++loadSeq;
  loading.value = true;
  loadError.value = '';
  try {
    const res = await listAdminUsers({
      keyword: filters.keyword,
      level_value: filters.level_value,
      status: filters.status,
      page: page.value,
      page_size: pageSize,
    });
    if (seq !== loadSeq) return;
    items.value = res.items;
    total.value = res.total;
    if (res.items.length === 0 && res.total > 0 && page.value > 1) {
      page.value = Math.max(1, Math.ceil(res.total / pageSize));
      syncListUrl();
      await loadList();
    }
  } catch (err) {
    if (seq !== loadSeq) return;
    loadError.value = err instanceof Error ? err.message : '用户列表加载失败';
  } finally {
    if (seq === loadSeq) loading.value = false;
  }
}

function applyFilters(): void {
  page.value = 1;
  syncListUrl();
  void loadList();
}

function resetFilters(): void {
  filters.keyword = '';
  filters.level_value = '';
  filters.status = '';
  page.value = 1;
  syncListUrl();
  void loadList();
}

function goPage(target: number): void {
  if (loading.value || target < 1 || target > totalPages.value || target === page.value) return;
  page.value = target;
  syncListUrl();
  void loadList();
}

function openDetail(item: AdminUserItem): void {
  navigate('/admin/user/detail', { id: item.id, from: listFromKey() });
}

function openDisable(item: AdminUserItem): void {
  if (!canWrite.value) return;
  actionServerError.value = '';
  disableTarget.value = item;
}

function openEnable(item: AdminUserItem): void {
  if (!canWrite.value) return;
  actionServerError.value = '';
  enableTarget.value = item;
}

function errText(err: unknown): string {
  if (err instanceof ApiClientError && err.status === 403) {
    return `无权限执行该操作（403 FORBIDDEN）：${err.message}。请联系超管授予 user:write 权限。`;
  }
  return err instanceof Error ? err.message : '操作失败，请稍后重试';
}

async function confirmDisable(payload: { reason: string; note: string }): Promise<void> {
  const target = disableTarget.value;
  if (!target || actionLoading.value) return;
  actionLoading.value = true;
  actionServerError.value = '';
  try {
    await disableAdminUser(target.id, payload);
    disableTarget.value = null;
    showToast(`已禁用 ${target.nickname}（${target.user_no}），登录态立即失效`);
    await loadList();
  } catch (err) {
    actionServerError.value = errText(err);
    void loadList();
  } finally {
    actionLoading.value = false;
  }
}

async function confirmEnable(): Promise<void> {
  const target = enableTarget.value;
  if (!target || actionLoading.value) return;
  actionLoading.value = true;
  actionServerError.value = '';
  try {
    await enableAdminUser(target.id);
    enableTarget.value = null;
    showToast(`已启用 ${target.nickname}（${target.user_no}），可重新登录`);
    await loadList();
  } catch (err) {
    actionServerError.value = errText(err);
    void loadList();
  } finally {
    actionLoading.value = false;
  }
}
</script>

<template>
  <section class="page" data-testid="user-list-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="user-refresh-btn" @click="loadList">
          <Icon name="refresh" :size="14" />刷新
        </button>
    </Teleport>

    <div class="card">
      <div class="card-body">
        <form class="u-filter" data-testid="user-filter-form" @submit.prevent="applyFilters">
          <div class="field">
            <label>关键词</label>
            <div class="u-input-affix">
              <Icon name="search" :size="15" />
              <input
                v-model="filters.keyword"
                class="input"
                placeholder="手机号（≥3 位前缀）/ 昵称 / 用户 ID"
                data-testid="user-filter-keyword"
              />
            </div>
          </div>
          <div class="field">
            <label>等级</label>
            <select v-model="filters.level_value" class="select" data-testid="user-filter-level">
              <option value="">全部等级</option>
              <option v-for="lv in USER_LEVEL_OPTIONS" :key="lv.value" :value="lv.value">{{ lv.label }}</option>
            </select>
          </div>
          <div class="field">
            <label>状态</label>
            <select v-model="filters.status" class="select" data-testid="user-filter-status">
              <option value="">全部状态</option>
              <option :value="1">正常</option>
              <option :value="0">禁用</option>
            </select>
          </div>
          <div style="display:flex;gap:8px">
            <button type="submit" class="btn btn-primary" data-testid="user-filter-submit">查询</button>
            <button type="button" class="btn btn-secondary" data-testid="user-filter-reset" @click="resetFilters">重置</button>
          </div>
        </form>
      </div>

      <div class="u-list-toolbar">
        <div class="u-list-count" data-testid="user-list-count">共 <b>{{ total.toLocaleString('en-US') }}</b> 位用户</div>
        <span class="hint">手机号脱敏展示；查看全量需 user:phone:read · {{ canWrite ? '已具备禁用/启用权限' : '当前无 user:write 权限，禁用/启用按钮不可用' }}</span>
      </div>

      <div v-if="loadError && items.length" class="u-ledger-error-bar" data-testid="user-list-refresh-error" @click="loadList">
        <span>刷新失败：{{ loadError }}（已保留当前列表，点击重试）</span>
        <Icon name="refresh" :size="13" />
      </div>

      <!-- 首次加载骨架（6 行） -->
      <div v-if="tableState === 'loading'" class="tbl-wrap" data-state="loading" data-testid="user-list-loading">
        <table class="tbl">
          <thead>
            <tr><th>用户</th><th>手机号</th><th>等级</th><th>积分</th><th>余额</th><th>状态</th><th>注册时间</th><th class="th-right">操作</th></tr>
          </thead>
          <tbody>
            <tr v-for="i in 6" :key="i">
              <td colspan="8"><div class="skeleton" style="height:24px;width:100%"></div></td>
            </tr>
          </tbody>
        </table>
      </div>

      <!-- 首次失败错误态 -->
      <div v-else-if="tableState === 'error'" class="empty-state" data-state="error" data-testid="user-list-error">
        <div class="empty-icon" style="color:var(--red);background:var(--red-soft)"><Icon name="alert" :size="28" /></div>
        <div class="empty-title">用户列表加载失败</div>
        <div class="empty-desc">{{ loadError }}</div>
        <button type="button" class="btn btn-primary" data-testid="user-list-retry-btn" @click="loadList">重新加载</button>
      </div>

      <!-- 空态 -->
      <div v-else-if="tableState === 'empty'" class="empty-state" data-state="empty" data-testid="user-list-empty">
        <div class="empty-icon"><Icon name="user" :size="28" /></div>
        <div class="empty-title">未找到匹配的用户</div>
        <div class="empty-desc">可调整关键词、等级或状态筛选条件后重新查询。</div>
        <button type="button" class="btn btn-secondary" data-testid="user-empty-reset-btn" @click="resetFilters">重置筛选</button>
      </div>

      <!-- 列表态 -->
      <div v-else class="tbl-wrap" data-state="success">
        <table class="tbl" data-testid="user-table">
          <thead>
            <tr>
              <th style="width:270px">用户</th>
              <th style="width:130px">手机号</th>
              <th style="width:110px">等级</th>
              <th class="th-right" style="width:100px">积分</th>
              <th class="th-right" style="width:110px">余额</th>
              <th style="width:120px">状态</th>
              <th style="width:130px">注册时间</th>
              <th class="th-right" style="width:140px">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="item in items" :key="item.id" :data-user-id="item.id" :data-testid="`user-row-${item.id}`">
              <td>
                <div class="u-user-cell">
                  <div class="u-avatar u-avatar-default" :data-avatar-state="!item.avatar_is_default && item.avatar_url && !failedAvatars.has(item.id) ? 'custom' : 'default'" data-testid="user-avatar">
                    <img
                      v-if="!item.avatar_is_default && item.avatar_url && !failedAvatars.has(item.id)"
                      :src="item.avatar_url"
                      alt=""
                      data-testid="user-avatar-img"
                      @error="onAvatarError(item.id)"
                    />
                    <Icon v-else name="user" :size="18" />
                  </div>
                  <div style="min-width:0">
                    <div class="cell-name" :title="item.nickname">{{ item.nickname }}</div>
                    <div class="cell-sub">{{ item.user_no }} · {{ item.wechat_bound ? '微信已绑定' : '微信未绑定' }}</div>
                  </div>
                </div>
              </td>
              <td class="num" data-testid="user-row-phone">{{ item.phone_masked }}</td>
              <td><span :class="levelChipClass(item.level_value)">{{ item.level_name }}</span></td>
              <td class="td-right num">{{ formatPoints(item.points_balance) }}</td>
              <td class="td-right num" style="font-weight:500">{{ formatCents(item.balance_cents) }}</td>
              <td>
                <span v-if="item.status === 1" class="chip chip-green"><span class="dot"></span>正常</span>
                <template v-else>
                  <span class="chip chip-red"><span class="dot"></span>禁用</span>
                  <div v-if="item.disabled_reason" class="u-sub-cell" :title="item.disabled_reason" :data-testid="`user-reason-${item.id}`">{{ item.disabled_reason }}</div>
                </template>
              </td>
              <td class="muted num">{{ formatShortTime(item.registered_at) }}</td>
              <td class="td-right">
                <div class="row-actions">
                  <button type="button" class="btn-link" :data-testid="`user-detail-btn-${item.id}`" @click="openDetail(item)">详情</button>
                  <button
                    v-if="item.status === 1"
                    type="button"
                    class="btn-link danger"
                    :disabled="!canWrite"
                    :title="canWrite ? '禁用该用户' : '缺少 user:write 权限'"
                    :data-testid="`user-disable-btn-${item.id}`"
                    @click="openDisable(item)"
                  >
禁用
</button>
                  <button
                    v-else
                    type="button"
                    class="btn-link"
                    :disabled="!canWrite"
                    :title="canWrite ? '启用该用户' : '缺少 user:write 权限'"
                    :data-testid="`user-enable-btn-${item.id}`"
                    @click="openEnable(item)"
                  >
启用
</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div v-if="tableState === 'success' || (items.length > 0)" class="pager">
        <span>共 {{ total.toLocaleString('en-US') }} 条 · 每页 {{ pageSize }} 条</span>
        <div class="pager-pages">
          <button type="button" class="pg" aria-label="上一页" :disabled="loading || page <= 1" @click="goPage(page - 1)">
            <Icon name="back" :size="12" />
          </button>
          <template v-for="(p, i) in pageNumbers" :key="`${p}-${i}`">
            <button v-if="typeof p === 'number'" type="button" class="pg num" :class="{ 'is-active': p === page }" :disabled="loading" @click="goPage(p)">{{ p }}</button>
            <span v-else class="pg" style="cursor:default">…</span>
          </template>
          <button type="button" class="pg" aria-label="下一页" :disabled="loading || page >= totalPages" @click="goPage(page + 1)">
            <Icon name="chev" :size="12" />
          </button>
        </div>
      </div>
    </div>

    <UserDisableDialog
      :open="Boolean(disableTarget)"
      :user="disableTarget"
      :loading="actionLoading"
      :server-error="actionServerError"
      @close="!actionLoading && (disableTarget = null)"
      @submit="confirmDisable"
    />
    <UserEnableDialog
      :open="Boolean(enableTarget)"
      :user="enableTarget"
      :loading="actionLoading"
      :server-error="actionServerError"
      @close="!actionLoading && (enableTarget = null)"
      @confirm="confirmEnable"
    />
  </section>
</template>
