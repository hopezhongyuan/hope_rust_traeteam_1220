<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import Icon from '../components/Icon.vue';
import ConfirmDialog from '../components/ConfirmDialog.vue';
import ScheduleDialog, { type ScheduleTarget } from '../components/ScheduleDialog.vue';
import BatchResultDialog from '../components/BatchResultDialog.vue';
import BatchScheduleDialog from '../components/BatchScheduleDialog.vue';
import BatchCancelScheduleDialog from '../components/BatchCancelScheduleDialog.vue';
import { api } from '../api/endpoints';
import { ApiClientError } from '../api/client';
import type { BatchOperationResponse, CategoryAdminItem, ProductAdminListItem, ScheduleState } from '../api/types';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { dayEndIso, dayStartIso, formatFullTime, formatPriceRange, formatBeijingDateTime } from '../utils/format';
import { sanitizeMerchantMessage } from '../utils/merchantError';
import { PRODUCT_TABLE_COLUMNS, PRODUCT_TABLE_FREEZE_FIRST_COL_WIDTH, PRODUCT_TABLE_MIN_WIDTH } from '../utils/productList';
import {
  buildBatchResultView,
  checkBatchSelection,
  formatBatchRequestError,
  scheduleStatusLabel,
  visibleBatchActions,
  type BatchResultView,
} from '../utils/productBatch';

function formatFullTimeLabel(iso: string | null): string {
  return formatFullTime(iso);
}

const categories = ref<CategoryAdminItem[]>([]);
const items = ref<ProductAdminListItem[]>([]);
const total = ref(0);
const page = ref(1);
const pageSize = ref(20);
const loading = ref(true);
const loadError = ref('');
const actionError = ref('');
const actionErrorId = ref<number | null>(null);
const rowPending = ref<Set<number>>(new Set());
const selected = ref<Set<number>>(new Set());
const selectedNames = ref<Map<number, string>>(new Map());
const selectedIdList = computed(() => Array.from(selected.value));
const batchPermission = computed(() => ({
  canWrite: Boolean(session.canWrite),
  canSchedule: Boolean(session.canSchedule),
}));
const canBatchWrite = computed(() => visibleBatchActions(batchPermission.value).includes('publish'));
const canBatchSchedule = computed(() => visibleBatchActions(batchPermission.value).includes('schedule'));
const compact = ref(false);
const batchPending = ref(false);
const batchError = ref('');
const batchResultOpen = ref(false);
const batchResult = ref<BatchResultView | null>(null);
const batchScheduleOpen = ref(false);
const batchCancelOpen = ref(false);
const batchCancelLoading = ref(false);
const batchCancelError = ref('');

const filter = reactive({
  keyword: '',
  category_id: '',
  status: '',
  updated_from: '',
  updated_to: '',
  deleted: 'false',
});

let lastAppliedKey = '';

const level1List = computed(() => categories.value.filter((c) => c.level === 1));
const enabledLevel2Groups = computed(() =>
  level1List.value
    .map((p) => ({ parent: p, children: categories.value.filter((c) => c.parent_id === p.id) }))
    .filter((g) => g.children.length),
);

const totalPages = computed(() => Math.max(1, Math.ceil(total.value / pageSize.value)));
const pageNumbers = computed(() => {
  const pages: number[] = [];
  const start = Math.max(1, Math.min(page.value - 2, totalPages.value - 4));
  const end = Math.min(totalPages.value, start + 4);
  for (let i = start; i <= end; i++) pages.push(i);
  return pages;
});

function readQueryToFilter(): void {
  filter.keyword = route.query.keyword || '';
  filter.category_id = route.query.category_id || '';
  filter.status = route.query.status || '';
  filter.updated_from = route.query.updated_from || '';
  filter.updated_to = route.query.updated_to || '';
  filter.deleted = route.query.deleted === 'true' ? 'true' : 'false';
  page.value = Math.max(1, Number.parseInt(route.query.page || '1', 10) || 1);
  pageSize.value = Number.parseInt(route.query.page_size || '20', 10) || 20;
}

function buildRouteQuery(p = page.value, ps = pageSize.value): Record<string, string | number | undefined> {
  return {
    keyword: filter.keyword.trim() || undefined,
    category_id: filter.category_id || undefined,
    status: filter.status || undefined,
    updated_from: filter.updated_from || undefined,
    updated_to: filter.updated_to || undefined,
    deleted: filter.deleted === 'true' ? 'true' : undefined,
    page: p > 1 ? p : undefined,
    page_size: ps !== 20 ? ps : undefined,
  };
}

function buildApiQuery() {
  return {
    keyword: filter.keyword.trim() || undefined,
    category_id: filter.category_id || undefined,
    status: filter.status || undefined,
    updated_from: filter.updated_from ? dayStartIso(filter.updated_from) : undefined,
    updated_to: filter.updated_to ? dayEndIso(filter.updated_to) : undefined,
    deleted: filter.deleted === 'true' ? true : undefined,
    page: page.value,
    page_size: pageSize.value,
  };
}

async function load(): Promise<void> {
  loading.value = true;
  loadError.value = '';
  try {
    const res = await api.products(buildApiQuery());
    items.value = res.items;
    total.value = res.total;
    page.value = res.page;
    pageSize.value = res.page_size;
  } catch (err) {
    if (err instanceof ApiClientError && err.status === 403) return;
    loadError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '加载失败') : '加载失败';
  } finally {
    loading.value = false;
  }
}

async function applyFilters(pushUrl = true): Promise<void> {
  page.value = 1;
  clearSelection();
  if (pushUrl) {
    navigate('list', buildRouteQuery(1), { replace: true });
  }
  await load();
  lastAppliedKey = JSON.stringify(route.query);
}

function resetFilters(): void {
  filter.keyword = '';
  filter.category_id = '';
  filter.status = '';
  filter.updated_from = '';
  filter.updated_to = '';
  filter.deleted = 'false';
  void applyFilters(true);
}

function goPage(target: number): void {
  const next = Math.min(totalPages.value, Math.max(1, target));
  if (next === page.value) return;
  page.value = next;
  navigate('list', buildRouteQuery(next), { replace: true });
  void load();
}

function categoryLabel(item: ProductAdminListItem): string {
  if (!item.category_id) return '未分类';
  const child = categories.value.find((c) => c.id === item.category_id);
  if (!child) return item.category_name || `分类编号 ${item.category_id}`;
  const parent = categories.value.find((p) => p.id === child.parent_id);
  return parent ? `${parent.name} / ${child.name}` : child.name;
}

function statusLabel(status: string): string {
  return status === 'draft' ? '草稿' : status === 'on_sale' ? '已上架' : '已下架';
}

function scheduleText(item: ProductAdminListItem): string {
  return scheduleStatusLabel(item);
}

function toggleSelect(id: number, name?: string): void {
  const next = new Set(selected.value);
  const nextNames = new Map(selectedNames.value);
  if (next.has(id)) {
    next.delete(id);
    nextNames.delete(id);
  } else {
    next.add(id);
    if (name) nextNames.set(id, name);
  }
  selected.value = next;
  selectedNames.value = nextNames;
}

function allPageSelected(): boolean {
  return items.value.length > 0 && items.value.every((i) => selected.value.has(i.id));
}

function toggleSelectAll(): void {
  const next = new Set(selected.value);
  const nextNames = new Map(selectedNames.value);
  if (allPageSelected()) {
    for (const item of items.value) {
      next.delete(item.id);
      nextNames.delete(item.id);
    }
  } else {
    for (const item of items.value) {
      next.add(item.id);
      nextNames.set(item.id, item.name);
    }
  }
  selected.value = next;
  selectedNames.value = nextNames;
}

function clearSelection(): void {
  selected.value = new Set();
  selectedNames.value = new Map();
  batchError.value = '';
}

function validateSelectionOrShow(): number[] | null {
  const check = checkBatchSelection(selectedIdList.value);
  if (!check.ok) {
    batchError.value = check.error;
    return null;
  }
  batchError.value = '';
  return check.ids;
}

async function runBatch(action: 'publish' | 'off_sale'): Promise<void> {
  if (batchPending.value) return;
  const ids = validateSelectionOrShow();
  if (!ids) return;
  const names = new Map(selectedNames.value);
  batchPending.value = true;
  try {
    const response = action === 'publish'
      ? await api.batchPublishProducts(ids)
      : await api.batchOffSaleProducts(ids);
    batchResult.value = buildBatchResultView(response, names);
    batchResultOpen.value = true;
    clearSelection();
    await load();
  } catch (err) {
    batchError.value = formatBatchRequestError(err, 'product:write');
  } finally {
    batchPending.value = false;
  }
}

function openBatchSchedule(): void {
  const ids = validateSelectionOrShow();
  if (!ids) return;
  batchScheduleOpen.value = true;
}

function onBatchScheduleDone(response: BatchOperationResponse, scheduledAt: string): void {
  const names = new Map(selectedNames.value);
  batchScheduleOpen.value = false;
  batchResult.value = buildBatchResultView(response, names, scheduledAt);
  batchResultOpen.value = true;
  clearSelection();
  void load();
}

function openBatchCancel(): void {
  const ids = validateSelectionOrShow();
  if (!ids) return;
  batchCancelError.value = '';
  batchCancelOpen.value = true;
}

async function confirmBatchCancel(): Promise<void> {
  if (batchCancelLoading.value) return;
  const check = checkBatchSelection(selectedIdList.value);
  if (!check.ok) {
    batchCancelError.value = check.error;
    return;
  }
  const names = new Map(selectedNames.value);
  batchCancelLoading.value = true;
  batchCancelError.value = '';
  try {
    const response = await api.batchCancelScheduleProducts(check.ids);
    batchCancelOpen.value = false;
    batchResult.value = buildBatchResultView(response, names);
    batchResultOpen.value = true;
    clearSelection();
    await load();
  } catch (err) {
    batchCancelError.value = formatBatchRequestError(err, 'product:schedule');
  } finally {
    batchCancelLoading.value = false;
  }
}

function markRowPending(id: number, pending: boolean): void {
  const next = new Set(rowPending.value);
  if (pending) next.add(id);
  else next.delete(id);
  rowPending.value = next;
}

function clearActionError(): void {
  actionError.value = '';
  actionErrorId.value = null;
}

async function quickPublish(item: ProductAdminListItem): Promise<void> {
  if (rowPending.value.has(item.id)) return;
  clearActionError();
  markRowPending(item.id, true);
  try {
    await api.publishProduct(item.id);
    showToast(`「${item.name}」已上架`);
    await load();
  } catch (err) {
    if (!(err instanceof ApiClientError && err.status === 403)) {
      actionError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '上架失败') : '上架失败';
      actionErrorId.value = item.id;
    }
  } finally {
    markRowPending(item.id, false);
  }
}

async function quickOffSale(item: ProductAdminListItem): Promise<void> {
  if (rowPending.value.has(item.id)) return;
  clearActionError();
  markRowPending(item.id, true);
  try {
    await api.offSaleProduct(item.id);
    showToast(`已下架「${item.name}」`);
    await load();
  } catch (err) {
    if (!(err instanceof ApiClientError && err.status === 403)) {
      actionError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '下架失败') : '下架失败';
      actionErrorId.value = item.id;
    }
  } finally {
    markRowPending(item.id, false);
  }
}

function goEdit(item: ProductAdminListItem): void {
  sessionStorage.setItem('hope.admin.listReturn', buildHashWithCurrentQuery());
  navigate('edit', { id: item.id });
}

function buildHashWithCurrentQuery(): string {
  const params = new URLSearchParams();
  for (const [k, v] of Object.entries(buildRouteQuery(page.value))) {
    if (v !== undefined) params.set(k, String(v));
  }
  const qs = params.toString();
  return `#list${qs ? `?${qs}` : ''}`;
}

function goNew(): void {
  sessionStorage.setItem('hope.admin.listReturn', buildHashWithCurrentQuery());
  navigate('edit');
}

// 删除
const deleteOpen = ref(false);
const deletingProduct = ref<ProductAdminListItem | null>(null);
const deleteLoading = ref(false);
const deleteError = ref('');

function openDelete(item: ProductAdminListItem): void {
  deletingProduct.value = item;
  deleteError.value = '';
  deleteOpen.value = true;
}

async function confirmDelete(): Promise<void> {
  if (!deletingProduct.value || deleteLoading.value) return;
  deleteLoading.value = true;
  deleteError.value = '';
  try {
    await api.deleteProduct(deletingProduct.value.id);
    showToast(`已软删「${deletingProduct.value.name}」：SPU/SKU 编码仍被占用`);
    deleteOpen.value = false;
    await load();
  } catch (err) {
    deleteError.value = err instanceof ApiClientError ? sanitizeMerchantMessage(err.message, '删除失败，请重试') : '删除失败，请重试';
  } finally {
    deleteLoading.value = false;
  }
}

// 定时
const scheduleOpen = ref(false);
const scheduleTarget = ref<ScheduleTarget | null>(null);

function openSchedule(item: ProductAdminListItem): void {
  scheduleTarget.value = {
    id: item.id,
    name: item.name,
    status: item.status,
    scheduled_action: item.scheduled_action,
    scheduled_at: item.scheduled_at,
  };
  scheduleOpen.value = true;
}

function onScheduleChanged(_state: ScheduleState): void {
  void load();
}

async function openDeepLinkSchedule(): Promise<void> {
  const idParam = route.query.id ? Number(route.query.id) : null;
  const target = idParam
    ? items.value.find((i) => i.id === idParam)
    : items.value.find((i) => i.status === 'on_sale') || items.value[0];
  const cleanQuery = { ...route.query };
  delete cleanQuery.openSchedule;
  navigate('list', cleanQuery, { replace: true });
  if (target) openSchedule(target);
  else showToast('暂无可设置定时的商品，请先新建商品');
}

onMounted(async () => {
  readQueryToFilter();
  lastAppliedKey = JSON.stringify(route.query);
  try {
    const res = await api.categories();
    categories.value = res.items;
  } catch {
    // category names degrade gracefully
  }
  await load();
  if (route.query.openSchedule === '1') await openDeepLinkSchedule();
});

watch(
  () => route.fullKey,
  async () => {
    if (route.path !== '/admin/product') return;
    const key = JSON.stringify(route.query);
    if (key === lastAppliedKey) return;
    lastAppliedKey = key;
    readQueryToFilter();
    await load();
    if (route.query.openSchedule === '1') await openDeepLinkSchedule();
  },
);

watch(
  () => session.roleKey,
  () => {
    clearSelection();
    void load();
  },
);
</script>

<template>
  <section class="page" data-page="list">
    <Teleport to="#admin-top-actions" defer>
      <button class="btn btn-primary" data-testid="new-product-btn" @click="goNew"><Icon name="plus" :size="14" />新建商品</button>
    </Teleport>

    <div class="card" style="margin-bottom:16px">
      <div class="card-body">
        <form class="filter-grid" data-testid="list-filter-form" @submit.prevent="applyFilters(true)">
          <div class="field">
            <label>名称 / SPU 编码</label>
            <input v-model="filter.keyword" class="input" placeholder="搜索商品名称或 SPU 编码" data-testid="filter-keyword" />
          </div>
          <div class="field">
            <label>末级分类</label>
            <select v-model="filter.category_id" class="select" data-testid="filter-category">
              <option value="">全部</option>
              <optgroup v-for="g in enabledLevel2Groups" :key="g.parent.id" :label="g.parent.name">
                <option v-for="c in g.children" :key="c.id" :value="String(c.id)">{{ c.name }}</option>
              </optgroup>
            </select>
          </div>
          <div class="field">
            <label>商品状态</label>
            <select v-model="filter.status" class="select" data-testid="filter-status">
              <option value="">全部</option>
              <option value="draft">草稿</option>
              <option value="on_sale">已上架</option>
              <option value="off_sale">已下架</option>
            </select>
          </div>
          <div class="field">
            <label>数据范围</label>
            <select v-model="filter.deleted" class="select" data-testid="filter-deleted">
              <option value="false">正常商品</option>
              <option value="true">已删除（软删）</option>
            </select>
          </div>
          <div class="field">
            <label>更新时间</label>
            <div style="display:flex;align-items:center;gap:6px">
              <input v-model="filter.updated_from" type="date" class="input num" aria-label="更新日期起" />
              <span class="muted" style="font-size: 12px">至</span>
              <input v-model="filter.updated_to" type="date" class="input num" aria-label="更新日期止" />
            </div>
          </div>
          <div style="display:flex;gap:8px">
            <button class="btn btn-primary" type="submit" data-testid="filter-submit">查询</button>
            <button class="btn btn-secondary" type="button" @click="resetFilters">重置</button>
          </div>
        </form>
      </div>
    </div>

    <div class="card">
      <div style="display:flex;align-items:center;justify-content:space-between;gap:16px;padding:13px 20px;border-bottom:1px solid var(--line)">
        <div style="font-size:12px;color:var(--text-2)" data-testid="list-count">
          共 <b class="num" style="color:var(--text)">{{ total }}</b> 件商品
          <span class="muted" style="margin-left:10px">· 已选 {{ selected.size }} 件</span>
          <span v-if="filter.deleted === 'true'" class="chip chip-red" style="margin-left:8px">当前查看已删除商品</span>
        </div>
        <div style="display:flex;align-items:center;gap:10px">
          <span class="hint">默认按更新时间倒序</span>
          <button class="btn btn-secondary btn-sm" type="button" data-testid="product-compact-toggle" :aria-pressed="compact" @click="compact = !compact">{{ compact ? '标准视图' : '紧凑模式' }}</button>
          <button class="btn btn-secondary btn-sm" @click="load"><Icon name="refresh" :size="12" />刷新</button>
        </div>
      </div>

      <div v-if="selected.size > 0" class="batch-bar" data-testid="batch-action-bar">
        <div class="batch-bar-info">
          已选 <b class="num">{{ selected.size }}</b> 件商品
          <span v-if="selected.size > 100" class="chip chip-red" style="margin-left:6px">超出单批 100 上限</span>
        </div>
        <div class="batch-bar-actions">
          <button
            v-if="canBatchWrite"
            class="btn btn-secondary btn-sm"
            type="button"
            :disabled="batchPending"
            data-testid="batch-publish-btn"
            @click="runBatch('publish')"
          >
            {{ batchPending ? '处理中…' : '批量上架' }}
          </button>
          <button
            v-if="canBatchWrite"
            class="btn btn-secondary btn-sm"
            type="button"
            :disabled="batchPending"
            data-testid="batch-off-sale-btn"
            @click="runBatch('off_sale')"
          >
            {{ batchPending ? '处理中…' : '批量下架' }}
          </button>
          <button
            v-if="canBatchSchedule"
            class="btn btn-secondary btn-sm"
            type="button"
            :disabled="batchPending"
            data-testid="batch-schedule-btn"
            @click="openBatchSchedule"
          >
            批量定时
          </button>
          <button
            v-if="canBatchSchedule"
            class="btn btn-secondary btn-sm"
            type="button"
            :disabled="batchPending"
            data-testid="batch-cancel-schedule-btn"
            @click="openBatchCancel"
          >
            取消定时
          </button>
          <span v-if="!canBatchWrite && !canBatchSchedule" class="hint">当前角色无批量操作权限</span>
          <button class="btn-link" type="button" data-testid="batch-clear-selection" @click="clearSelection">取消选择</button>
        </div>
      </div>

      <div v-if="batchError" class="alert-banner" data-testid="batch-error">
        <Icon name="alert" :size="14" />
        <div style="flex:1">{{ batchError }}</div>
        <button class="dialog-close" style="width:22px;height:22px" aria-label="关闭提示" @click="batchError = ''"><Icon name="close" :size="10" /></button>
      </div>

      <div v-if="actionError" class="alert-banner" data-testid="row-action-error">
        <Icon name="alert" :size="14" />
        <div style="flex:1">
          <b>操作未完成：</b>{{ actionError }}
          <div v-if="actionErrorId" style="margin-top:4px">
            <button class="btn-link" @click="navigate('edit', { id: actionErrorId })">前往编辑页补全信息</button>
          </div>
        </div>
        <button class="dialog-close" style="width:22px;height:22px" aria-label="关闭提示" @click="clearActionError"><Icon name="close" :size="10" /></button>
      </div>

      <div v-if="loadError" class="alert-banner" data-testid="list-load-error">
        <Icon name="alert" :size="14" />
        <div style="flex:1">商品列表加载失败：{{ loadError }}</div>
        <button class="btn-link" @click="load">重新加载</button>
      </div>

      <div class="tbl-wrap">
        <table class="tbl product-table tbl-wide" :class="{ 'is-compact': compact }" :style="{ minWidth: `${PRODUCT_TABLE_MIN_WIDTH}px`, '--freeze-col1-w': `${PRODUCT_TABLE_FREEZE_FIRST_COL_WIDTH}px` }" data-testid="product-table">
          <thead>
            <tr>
              <th :style="{ width: `${PRODUCT_TABLE_COLUMNS[0].width}px` }" class="sticky-col" :title="PRODUCT_TABLE_COLUMNS[0].title">
                <label class="select-all-label">
                  <input type="checkbox" class="checkbox" :checked="allPageSelected()" :disabled="!items.length" :title="PRODUCT_TABLE_COLUMNS[0].title" :aria-label="PRODUCT_TABLE_COLUMNS[0].title" data-testid="select-all-page" @change="toggleSelectAll" />
                </label>
              </th>
              <th :style="{ width: `${PRODUCT_TABLE_COLUMNS[1].width}px` }" class="sticky-col-2 sticky-edge">{{ PRODUCT_TABLE_COLUMNS[1].label }}</th>
              <th :style="{ width: `${PRODUCT_TABLE_COLUMNS[2].width}px` }">{{ PRODUCT_TABLE_COLUMNS[2].label }}</th>
              <th :style="{ width: `${PRODUCT_TABLE_COLUMNS[3].width}px` }">{{ PRODUCT_TABLE_COLUMNS[3].label }}</th>
              <th :style="{ width: `${PRODUCT_TABLE_COLUMNS[4].width}px` }">{{ PRODUCT_TABLE_COLUMNS[4].label }}</th>
              <th :style="{ width: `${PRODUCT_TABLE_COLUMNS[5].width}px` }">{{ PRODUCT_TABLE_COLUMNS[5].label }}</th>
              <th :style="{ width: `${PRODUCT_TABLE_COLUMNS[6].width}px` }">{{ PRODUCT_TABLE_COLUMNS[6].label }}</th>
              <th :style="{ width: `${PRODUCT_TABLE_COLUMNS[7].width}px` }">{{ PRODUCT_TABLE_COLUMNS[7].label }}</th>
              <th :style="{ width: `${PRODUCT_TABLE_COLUMNS[8].width}px` }">{{ PRODUCT_TABLE_COLUMNS[8].label }}</th>
              <th :style="{ width: `${PRODUCT_TABLE_COLUMNS[9].width}px` }">{{ PRODUCT_TABLE_COLUMNS[9].label }}</th>
              <th :style="{ width: `${PRODUCT_TABLE_COLUMNS[10].width}px` }" class="th-right sticky-right sticky-right-edge">{{ PRODUCT_TABLE_COLUMNS[10].label }}</th>
            </tr>
          </thead>
          <tbody v-if="loading">
            <tr v-for="n in 5" :key="n" style="height:80px">
              <td><div class="skeleton" style="width:16px;height:16px"></div></td>
              <td><div style="display:flex;gap:12px"><div class="skeleton" style="width:56px;height:56px;border-radius:12px"></div><div><div class="skeleton" style="width:180px;height:15px;margin-bottom:8px"></div><div class="skeleton" style="width:140px;height:12px"></div></div></div></td>
              <td><div class="skeleton" style="width:90px;height:14px"></div></td>
              <td><div class="skeleton" style="width:100px;height:14px"></div></td>
              <td><div class="skeleton" style="width:44px;height:14px"></div></td>
              <td><div class="skeleton" style="width:56px;height:14px"></div></td>
              <td><div class="skeleton" style="width:44px;height:14px"></div></td>
              <td><div class="skeleton" style="width:70px;height:22px;border-radius:7px"></div></td>
              <td><div class="skeleton" style="width:90px;height:22px;border-radius:7px"></div></td>
              <td><div class="skeleton" style="width:72px;height:14px"></div></td>
              <td class="sticky-right sticky-right-edge"><div class="skeleton" style="width:122px;height:14px;margin-left:auto"></div></td>
            </tr>
          </tbody>
          <tbody v-else-if="items.length">
            <tr v-for="item in items" :key="item.id" :data-product-id="item.id">
              <td class="sticky-col"><input type="checkbox" class="checkbox" :checked="selected.has(item.id)" :aria-label="`选择商品 ${item.name}`" :data-testid="'product-select-' + item.id" @change="toggleSelect(item.id, item.name)" /></td>
              <td class="sticky-col-2 sticky-edge">
                <div class="prod-cell">
                  <div class="thumb lg">
                    <img v-if="item.main_image_url" :src="item.main_image_url" :alt="item.name" />
                    <span v-else>暂无图片</span>
                  </div>
                  <div class="prod-meta">
                    <div class="cell-name" :title="item.name">{{ item.name }}</div>
                    <div class="cell-sub num cell-ellipsis" :title="`${item.spu_code || '未生成 SPU'} · ${item.sku_count} 个 SKU`">{{ item.spu_code || '未生成 SPU' }} · {{ item.sku_count }} 个 SKU</div>
                  </div>
                </div>
              </td>
              <td><div style="max-width:100%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap" :title="categoryLabel(item)">{{ categoryLabel(item) }}</div></td>
              <td>
                <div class="price-range">{{ formatPriceRange(item.price_min_cents, item.price_max_cents) }}</div>
                <div class="price-sub">
                  {{ item.price_min_cents === null ? '待补 SKU 价格' : item.price_min_cents !== item.price_max_cents ? '规格价' : '统一价' }}
                </div>
              </td>
              <td>
                <span class="num" style="font-size:12px">{{ item.sku_count }} 个</span>
              </td>
              <td>
                <span class="num" style="font-size:12px">{{ item.inventory_connected && item.stock_total !== null ? `${item.stock_total.toLocaleString('en-US')} 件` : '—' }}</span>
                <div v-if="!item.inventory_connected" class="price-sub" style="color:var(--amber)">库存暂未同步</div>
              </td>
              <td :data-testid="'purchase-limit-cell-' + item.id">
                <span class="num" style="font-size:12px">{{ item.purchase_limit && item.purchase_limit > 0 ? '限购 ' + item.purchase_limit + ' 件' : '不限' }}</span>
              </td>
              <td>
                <div class="status-cell">
                  <div class="status-row">
                    <span v-if="item.deleted_at" class="chip chip-red">已删除</span>
                    <span v-else class="chip" :class="item.status === 'on_sale' ? 'chip-green' : 'chip-gray'">
                      <span class="dot"></span>{{ statusLabel(item.status) }}
                    </span>
                    <span v-if="item.sold_out === true && item.inventory_connected" class="chip chip-gray">全部售罄</span>
                  </div>
                </div>
              </td>
              <td :data-testid="'schedule-status-cell-' + item.id">
                <div class="status-cell">
                  <span v-if="scheduleText(item)" class="chip chip-blue" :title="formatFullTimeLabel(item.scheduled_at)" data-testid="schedule-status-chip">
                    <Icon name="clock" :size="10" />{{ scheduleText(item) }}
                  </span>
                  <span v-else class="muted" style="font-size:12px" data-testid="schedule-status-empty">未设置</span>
                  <span v-if="item.schedule_failed" class="chip chip-red" :title="item.schedule_fail_reason || ''">定时失败</span>
                  <div v-if="item.schedule_failed && item.schedule_fail_reason" class="price-sub" style="color:var(--red);max-width:140px;overflow:hidden;text-overflow:ellipsis" :title="item.schedule_fail_reason">
                    {{ item.schedule_fail_reason }}
                  </div>
                </div>
              </td>
              <td class="muted num update-cell" style="font-size:12px">{{ formatBeijingDateTime(item.updated_at) }}</td>
              <td class="td-right sticky-right sticky-right-edge">
                <div class="row-actions">
                  <template v-if="!item.deleted_at">
                    <button class="btn-link" :data-edit-id="item.id" @click="goEdit(item)">编辑</button>
                    <button v-if="item.status === 'on_sale'" class="btn-link" :disabled="rowPending.has(item.id)" @click="quickOffSale(item)">下架</button>
                    <button v-else class="btn-link" :disabled="rowPending.has(item.id)" @click="quickPublish(item)">上架</button>
                    <button class="btn-link" :disabled="rowPending.has(item.id)" @click="openSchedule(item)">{{ item.scheduled_action ? '改期' : '定时' }}</button>
                    <button class="btn-link danger" :disabled="item.status === 'on_sale' || rowPending.has(item.id)" :title="item.status === 'on_sale' ? '已上架商品需先下架才能删除' : ''" @click="openDelete(item)">删除</button>
                  </template>
                  <button v-else class="btn-link" @click="goEdit(item)">查看</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>

        <div v-if="!loading && !items.length && !loadError" class="empty-state" data-testid="list-empty">
          <div class="empty-icon"><Icon name="bag" :size="26" /></div>
          <div class="empty-title">{{ filter.deleted === 'true' ? '暂无已删除商品' : '暂无商品' }}</div>
          <div class="empty-desc">{{ filter.keyword || filter.status || filter.category_id ? '没有符合当前筛选条件的商品，可尝试重置筛选。' : '点击右上角「新建商品」录入第一件商品。' }}</div>
          <div style="display:flex;gap:8px;justify-content:center">
            <button v-if="filter.keyword || filter.status || filter.category_id || filter.deleted === 'true'" class="btn btn-secondary" @click="resetFilters">清除筛选</button>
            <button class="btn btn-primary" @click="goNew"><Icon name="plus" :size="14" />新建商品</button>
          </div>
        </div>
      </div>

      <div class="pager">
        <span>共 <span class="num">{{ total }}</span> 条 · 每页
          <select v-model.number="pageSize" class="select" style="width:68px;height:28px;display:inline-block;padding:0 24px 0 6px;font-size:12px" aria-label="每页条数" @change="goPage(1)">
            <option :value="10">10</option><option :value="20">20</option><option :value="50">50</option>
          </select>
          条</span>
        <div class="pager-pages">
          <button class="pg" aria-label="上一页" :disabled="page <= 1" @click="goPage(page - 1)"><Icon name="back" :size="13" /></button>
          <button v-for="p in pageNumbers" :key="p" class="pg num" :class="{ 'is-active': p === page }" @click="goPage(p)">{{ p }}</button>
          <button class="pg" aria-label="下一页" :disabled="page >= totalPages" @click="goPage(page + 1)"><Icon name="chev" :size="13" /></button>
        </div>
      </div>
    </div>

    <ScheduleDialog :open="scheduleOpen" :product="scheduleTarget" @close="scheduleOpen = false" @saved="onScheduleChanged" @cancelled="onScheduleChanged" />

    <BatchScheduleDialog
      :open="batchScheduleOpen"
      :product-ids="selectedIdList"
      @close="batchScheduleOpen = false"
      @done="onBatchScheduleDone"
    />

    <BatchCancelScheduleDialog
      :open="batchCancelOpen"
      :count="selected.size"
      :loading="batchCancelLoading"
      :server-error="batchCancelError"
      @close="batchCancelOpen = false"
      @confirm="confirmBatchCancel"
    />

    <BatchResultDialog :open="batchResultOpen" :result="batchResult" @close="batchResultOpen = false" />

    <ConfirmDialog
      :open="deleteOpen"
      :title="`删除商品「${deletingProduct?.name || ''}」？`"
      subtitle="软删后商品从所有列表与小程序隐藏"
      body="删除后 SKU 编码仍被全局占用、不可复用；已上架商品需先下架才能删除。"
      :server-error="deleteError"
      :loading="deleteLoading"
      @confirm="confirmDelete"
      @close="deleteOpen = false"
    />
  </section>
</template>

<style scoped>
.filter-grid {
  display: grid;
  grid-template-columns: minmax(200px, 1.2fr) minmax(128px, 0.9fr) minmax(120px, 0.85fr) minmax(128px, 0.9fr) minmax(310px, 2.05fr) auto;
  gap: 12px;
  align-items: end;
}
.product-table .cell-name { max-width: 100%; }
.product-table .row-actions { gap: 8px; }
.product-table .update-cell { white-space: nowrap; }
.product-table th,
.product-table td { padding-left: 10px; padding-right: 10px; }
.select-all-label { display: inline-flex; align-items: center; justify-content: center; cursor: pointer; }
.batch-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 10px 20px;
  border-bottom: 1px solid var(--line);
  background: var(--blue-soft);
}
.batch-bar-info { font-size: 12px; color: var(--text); }
.batch-bar-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
</style>
