<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import Icon from '../components/Icon.vue';
import UserDisableDialog from '../components/user/UserDisableDialog.vue';
import UserEnableDialog from '../components/user/UserEnableDialog.vue';
import TagAssignModal from '../components/tag/TagAssignModal.vue';
import { ApiClientError } from '../api/client';
import {
  disableAdminUser,
  enableAdminUser,
  listAdminUsers,
  type AdminUserItem,
} from '../api/users';
import { listTags, type TagDetail, type TagBatchAssignResponse } from '../api/tags';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { navigate, route } from '../router';
import { formatCents, formatBeijingDateTime } from '../utils/format';
import { tagLayerClass } from '../utils/tag';
import {
  USER_LEVEL_OPTIONS,
  formatPoints,
  levelChipClass,
} from '../utils/user';

import { sanitizeMerchantMessage } from '../utils/merchantError';
const failedAvatars = ref<Set<number>>(new Set());

function onAvatarError(id: number): void {
  const next = new Set(failedAvatars.value);
  next.add(id);
  failedAvatars.value = next;
}

const pageSize = 20;

const initialTagIds = String(route.query.tag_ids || '')
  .split(',')
  .map((s) => Number(s.trim()))
  .filter((n) => Number.isSafeInteger(n) && n > 0);

const filters = reactive({
  keyword: String(route.query.keyword || ''),
  level_value: route.query.level_value ? Number(route.query.level_value) : ('' as number | ''),
  status: route.query.status !== undefined && route.query.status !== '' ? Number(route.query.status) : ('' as number | ''),
  tagIds: Array.from(new Set(initialTagIds)) as number[],
  tagMatch: (route.query.tag_match === 'all' ? 'all' : 'any') as 'any' | 'all',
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
const canTagRead = computed(() => session.hasPermission('tag:read'));
const canTagAssign = computed(() => session.hasPermission('tag:assign'));

const enabledTags = ref<TagDetail[]>([]);
const tagFilterOpen = ref(false);
const tagFilterError = ref('');
const selectedUserIds = ref<number[]>([]);
const batchOpen = ref(false);
const batchNotice = ref('');

const selectedTagObjects = computed(() => enabledTags.value.filter((t) => filters.tagIds.includes(t.id)));
const tagFilterSummary = computed(() => {
  if (!selectedTagObjects.value.length) return '+ 选择标签（可多选）';
  const names = selectedTagObjects.value.map((t) => t.name);
  return names.length <= 2 ? names.join('、') : `${names.slice(0, 2).join('、')} 等 ${names.length} 个`;
});
const allPageSelected = computed(() =>
  items.value.length > 0 && items.value.every((item) => selectedUserIds.value.includes(item.id)),
);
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
  if (canTagRead.value) void loadEnabledTags();
});

async function loadEnabledTags(): Promise<void> {
  tagFilterError.value = '';
  try {
    const res = await listTags({ status: 'enabled', page: 1, page_size: 100 });
    enabledTags.value = res.items || [];
  } catch (err) {
    enabledTags.value = [];
    tagFilterError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '标签选项加载失败') : '标签选项加载失败';
  }
}

function syncListUrl(): void {
  navigate('/admin/user', {
    keyword: filters.keyword.trim() || undefined,
    level_value: filters.level_value === '' ? undefined : filters.level_value,
    status: filters.status === '' ? undefined : filters.status,
    tag_ids: canTagRead.value && filters.tagIds.length ? filters.tagIds.join(',') : undefined,
    tag_match: canTagRead.value && filters.tagIds.length ? filters.tagMatch : undefined,
    page: page.value > 1 ? page.value : undefined,
  }, { replace: true });
}

function listFromKey(): string {
  const params: Record<string, string> = {};
  if (filters.keyword.trim()) params.keyword = filters.keyword.trim();
  if (filters.level_value !== '') params.level_value = String(filters.level_value);
  if (filters.status !== '') params.status = String(filters.status);
  if (canTagRead.value && filters.tagIds.length) {
    params.tag_ids = filters.tagIds.join(',');
    params.tag_match = filters.tagMatch;
  }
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
      tag_ids: canTagRead.value ? filters.tagIds : [],
      tag_match: filters.tagMatch,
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
    loadError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '用户列表加载失败') : '用户列表加载失败';
  } finally {
    if (seq === loadSeq) loading.value = false;
  }
}

/** 筛选 / 搜索 / 翻页变化后，之前勾选的用户已不在当前列表视野内，必须清空选择并同步计数与批量操作禁用态。 */
function clearSelection(): void {
  selectedUserIds.value = [];
  batchOpen.value = false;
}

watch(
  () => [filters.keyword, filters.level_value, filters.status, filters.tagIds.join(','), filters.tagMatch].join('|'),
  () => {
    if (selectedUserIds.value.length) clearSelection();
  },
);

function applyFilters(): void {
  clearSelection();
  page.value = 1;
  syncListUrl();
  void loadList();
}

function resetFilters(): void {
  clearSelection();
  filters.keyword = '';
  filters.level_value = '';
  filters.status = '';
  filters.tagIds = [];
  filters.tagMatch = 'any';
  tagFilterOpen.value = false;
  page.value = 1;
  syncListUrl();
  void loadList();
}

function toggleSelectAll(): void {
  if (allPageSelected.value) {
    const pageIds = new Set(items.value.map((i) => i.id));
    selectedUserIds.value = selectedUserIds.value.filter((id) => !pageIds.has(id));
  } else {
    selectedUserIds.value = Array.from(new Set([...selectedUserIds.value, ...items.value.map((i) => i.id)]));
  }
}

function toggleSelectUser(id: number): void {
  if (selectedUserIds.value.includes(id)) {
    selectedUserIds.value = selectedUserIds.value.filter((n) => n !== id);
  } else {
    selectedUserIds.value = [...selectedUserIds.value, id];
  }
}

function onBatchAssigned(result: TagBatchAssignResponse | import('../api/tags').UserTagMutationResponse): void {
  if (!('requested_user_count' in result)) return;
  batchOpen.value = false;
  batchNotice.value = `批量打标完成：共提交 ${result.requested_user_count} 位用户、${result.requested_tag_count} 个标签，新增 ${result.added_count} 个用户-标签关系（跳过已存在 ${result.skipped_count} 个）。`;
  selectedUserIds.value = [];
  showToast(`批量打标完成：新增 ${result.added_count} 个标签关系`);
  void loadList();
}

function goPage(target: number): void {
  if (loading.value || target < 1 || target > totalPages.value || target === page.value) return;
  clearSelection();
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
    return '无操作权限：请联系超级管理员为当前角色开通用户管理操作权限后重试。';
  }
  return err instanceof Error ? sanitizeMerchantMessage(err.message, '操作失败，请稍后重试') : '操作失败，请稍后重试';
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
        <form class="u-filter" :class="{ 'u-filter-with-tags': canTagRead }" data-testid="user-filter-form" @submit.prevent="applyFilters">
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
          <div v-if="canTagRead" class="field" data-testid="user-tag-filter-box" style="position:relative">
            <label>标签（多选）</label>
            <button type="button" class="input tg-ms-trigger" data-testid="user-tag-filter-toggle" @click="tagFilterOpen = !tagFilterOpen">
              <span :style="filters.tagIds.length ? '' : 'color:var(--text-3)'">{{ tagFilterSummary }}</span>
              <Icon name="down" :size="12" />
            </button>
            <div v-if="tagFilterOpen" class="tg-ms-pop" data-testid="user-tag-filter-pop" @click.stop>
              <div class="field" style="margin-bottom:8px">
                <label>匹配方式</label>
                <select v-model="filters.tagMatch" class="select" data-testid="user-tag-match">
                  <option value="any">任一标签（并集）</option>
                  <option value="all">全部标签（交集）</option>
                </select>
              </div>
              <div v-if="tagFilterError" class="field-error" style="margin-bottom:6px">{{ tagFilterError }}</div>
              <div class="tg-ms-list">
                <label v-for="t in enabledTags" :key="t.id" class="tg-ms-item">
                  <input v-model="filters.tagIds" type="checkbox" :value="t.id" :data-testid="`user-tag-filter-check-${t.id}`" />
                  <span>{{ t.name }}</span>
                  <span class="hint" style="margin-left:auto">{{ t.layer === 'manual' ? '手工' : '自动' }}</span>
                </label>
                <div v-if="!enabledTags.length && !tagFilterError" class="hint" style="padding:8px 0">暂无启用的标签</div>
              </div>
              <div style="display:flex;justify-content:space-between;margin-top:10px">
                <button type="button" class="btn-link" data-testid="user-tag-filter-clear" @click="filters.tagIds = []">清空</button>
                <button type="button" class="btn btn-primary btn-sm" data-testid="user-tag-filter-ok" @click="tagFilterOpen = false; applyFilters()">确定</button>
              </div>
            </div>
          </div>
          <div style="display:flex;gap:8px">
            <button type="submit" class="btn btn-primary" data-testid="user-filter-submit">查询</button>
            <button type="button" class="btn btn-secondary" data-testid="user-filter-reset" @click="resetFilters">重置</button>
          </div>
        </form>
      </div>

      <div class="u-list-toolbar">
        <div class="u-list-count" data-testid="user-list-count">共 <b>{{ total.toLocaleString('en-US') }}</b> 位用户</div>
        <div style="display:flex;align-items:center;gap:10px">
          <template v-if="canTagAssign">
            <span v-if="selectedUserIds.length" class="hint" style="color:var(--text)" data-testid="user-selected-count">已选 {{ selectedUserIds.length }} 位用户</span>
            <button
              type="button"
              class="btn btn-secondary btn-sm"
              :disabled="selectedUserIds.length === 0"
              data-testid="user-batch-tag-btn"
              @click="batchOpen = true"
            >
              批量打标
            </button>
            <button v-if="selectedUserIds.length" type="button" class="btn-link" data-testid="user-batch-clear" @click="selectedUserIds = []">清空</button>
          </template>
          <span class="hint">手机号脱敏展示<template v-if="!canWrite"> · 当前账号仅可查看</template></span>
        </div>
      </div>

      <div v-if="batchNotice" class="tg-save-banner is-blue" data-testid="user-batch-tag-notice" role="status">
        <Icon name="check" :size="14" /><span>{{ batchNotice }}</span>
      </div>

      <div v-if="loadError && items.length" class="u-ledger-error-bar" data-testid="user-list-refresh-error" @click="loadList">
        <span>刷新失败：{{ loadError }}（已保留当前列表，点击重试）</span>
        <Icon name="refresh" :size="13" />
      </div>

      <!-- 首次加载骨架（6 行） -->
      <div v-if="tableState === 'loading'" class="tbl-wrap" data-state="loading" data-testid="user-list-loading">
        <table class="tbl">
          <thead>
            <tr><th v-if="canTagAssign" style="width:40px"></th><th>用户</th><th>手机号</th><th>等级</th><th v-if="canTagRead">标签</th><th>积分</th><th>余额</th><th>状态</th><th>注册时间</th><th class="th-right">操作</th></tr>
          </thead>
          <tbody>
            <tr v-for="i in 6" :key="i">
              <td colspan="11"><div class="skeleton" style="height:24px;width:100%"></div></td>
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
        <table class="tbl tbl-wide" :style="canTagAssign ? 'min-width:1108px;--freeze-col1-w:40px' : 'min-width:1068px'" data-testid="user-table">
          <thead>
            <tr>
              <th v-if="canTagAssign" style="width:40px" class="sticky-col">
                <input type="checkbox" class="tg-row-check" :checked="allPageSelected" aria-label="全选本页用户" data-testid="user-select-all" @change="toggleSelectAll" />
              </th>
              <th style="width:210px" :class="canTagAssign ? 'sticky-col-2 sticky-edge' : 'sticky-col sticky-edge'">用户</th>
              <th style="width:112px">手机号</th>
              <th style="width:92px">等级</th>
              <th v-if="canTagRead" style="width:160px">标签</th>
              <th class="th-right" style="width:80px">积分</th>
              <th class="th-right" style="width:92px">余额</th>
              <th style="width:108px">状态</th>
              <th style="width:96px">注册时间</th>
              <th class="th-right" style="width:118px">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="item in items" :key="item.id" :data-user-id="item.id" :data-testid="`user-row-${item.id}`">
              <td v-if="canTagAssign" class="sticky-col">
                <input
                  type="checkbox"
                  class="tg-row-check"
                  :checked="selectedUserIds.includes(item.id)"
                  :aria-label="`选择用户 ${item.nickname}`"
                  :data-testid="`user-select-${item.id}`"
                  @change="toggleSelectUser(item.id)"
                />
              </td>
              <td :class="canTagAssign ? 'sticky-col-2 sticky-edge' : 'sticky-col sticky-edge'">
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
              <td v-if="canTagRead" data-testid="user-row-tags">
                <div v-if="item.tags && item.tags.length" style="display:flex;gap:4px;flex-wrap:wrap;align-items:center">
                  <span
                    v-for="t in item.tags.slice(0, 2)"
                    :key="t.id"
                    class="tg-layer-chip"
                    :class="tagLayerClass(t.layer)"
                    :title="t.name + (t.status === 'disabled' ? '（已停用冻结）' : '')"
                    data-testid="user-tag-chip"
                    :data-tag-id="t.id"
                  >{{ t.name }}</span>
                  <span
                    v-if="item.tags.length > 2"
                    class="tg-layer-chip"
                    :title="item.tags.slice(2).map((t) => t.name).join('、')"
                    data-testid="user-tag-more"
                  >+{{ item.tags.length - 2 }}</span>
                </div>
                <span v-else class="hint">—</span>
              </td>
              <td class="td-right num">{{ formatPoints(item.points_balance) }}</td>
              <td class="td-right num" style="font-weight:500">{{ formatCents(item.balance_cents) }}</td>
              <td>
                <span v-if="item.status === 1" class="chip chip-green"><span class="dot"></span>正常</span>
                <template v-else>
                  <span class="chip chip-red"><span class="dot"></span>禁用</span>
                  <div v-if="item.disabled_reason" class="u-sub-cell" :title="item.disabled_reason" :data-testid="`user-reason-${item.id}`">{{ item.disabled_reason }}</div>
                </template>
              </td>
              <td class="muted num">{{ formatBeijingDateTime(item.registered_at) }}</td>
              <td class="td-right">
                <div class="row-actions">
                  <button type="button" class="btn-link" :data-testid="`user-detail-btn-${item.id}`" @click="openDetail(item)">详情</button>
                  <button
                    v-if="item.status === 1"
                    type="button"
                    class="btn-link danger"
                    :disabled="!canWrite"
                    :title="canWrite ? '禁用该用户' : '当前账号无禁用权限'"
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
                    :title="canWrite ? '启用该用户' : '当前账号无启用权限'"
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
    <TagAssignModal
      :open="batchOpen"
      :user-ids="selectedUserIds"
      is-batch
      title="批量打手工标签"
      @close="batchOpen = false"
      @done="onBatchAssigned"
    />
  </section>
</template>
