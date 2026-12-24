<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import Icon from '../components/Icon.vue';
import ConfirmDialog from '../components/ConfirmDialog.vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import NewStocktakeDialog from '../components/NewStocktakeDialog.vue';
import { api } from '../api/endpoints';
import { ApiClientError } from '../api/client';
import type { CategoryAdminItem, StocktakeOrderDetail, StocktakeOrderDto } from '../api/types';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { dayEndIso, dayStartIso, formatFullTime } from '../utils/format';
import { creatorLabel, docStatusMeta, formatQty, INVENTORY_STOCKTAKE, scopeLabel } from '../utils/inventory';
import { categoryDisplayName, loadCategories } from '../utils/inventory-data';

const LIST_PATH = '/admin/inventory/stocktake';
const categories = ref<CategoryAdminItem[]>([]);
const items = ref<StocktakeOrderDto[]>([]);
const total = ref(0);
const page = ref(1);
const pageSize = ref(20);
const loading = ref(true);
const loadError = ref('');
const createOpen = ref(false);
let handledKey = '';

const filter = reactive({ doc_no: '', scope: '', status: '', from: '', to: '' });
const hasFilters = computed(() => Boolean(filter.doc_no.trim() || filter.scope || filter.status || filter.from || filter.to));
const pageDraftCount = computed(() => items.value.filter((i) => i.status === 'draft').length);
const pageStaleCount = computed(() => items.value.filter((i) => i.status === 'draft' && i.snapshot_stale).length);

function categoryNameOf(id: number | null): string {
  return id ? categoryDisplayName(categories.value, id) : '';
}

function readQuery(): void {
  filter.doc_no = route.query.doc_no || '';
  filter.scope = route.query.scope || '';
  filter.status = route.query.status || '';
  filter.from = route.query.from || '';
  filter.to = route.query.to || '';
  page.value = Math.max(1, Number.parseInt(route.query.page || '1', 10) || 1);
  pageSize.value = Math.max(1, Number.parseInt(route.query.page_size || '20', 10) || 20);
}

function routeQuery(p = page.value, ps = pageSize.value): Record<string, string | number | undefined> {
  return {
    doc_no: filter.doc_no.trim() || undefined,
    scope: filter.scope || undefined,
    status: filter.status || undefined,
    from: filter.from || undefined,
    to: filter.to || undefined,
    page: p > 1 ? p : undefined,
    page_size: ps !== 20 ? ps : undefined,
  };
}

async function load(): Promise<void> {
  loading.value = true;
  loadError.value = '';
  try {
    const res = await api.stocktakeList({
      doc_no: filter.doc_no.trim() || undefined,
      scope: filter.scope || undefined,
      status: filter.status || undefined,
      from: filter.from ? dayStartIso(filter.from) : undefined,
      to: filter.to ? dayEndIso(filter.to) : undefined,
      page: page.value,
      page_size: pageSize.value,
    });
    items.value = res.items;
    total.value = res.total;
    page.value = res.page;
    pageSize.value = res.page_size;
  } catch (err) {
    if (err instanceof ApiClientError && err.status === 403) return;
    loadError.value = err instanceof Error ? err.message : '加载失败';
  } finally {
    loading.value = false;
  }
}

async function syncFromRoute(): Promise<void> {
  handledKey = route.fullKey;
  readQuery();
  await load();
  if (route.query.new === '1') openCreate();
}

function applyFilters(): void {
  navigate(LIST_PATH, routeQuery(1, pageSize.value), { replace: true });
  handledKey = route.fullKey;
  void load();
}
function resetFilters(): void {
  filter.doc_no = ''; filter.scope = ''; filter.status = ''; filter.from = ''; filter.to = '';
  applyFilters();
}
function goPage(p: number, ps: number): void {
  page.value = p; pageSize.value = ps;
  navigate(LIST_PATH, routeQuery(p, ps), { replace: true });
  handledKey = route.fullKey;
  void load();
}

function openCreate(): void {
  if (!session.canInventoryStocktake) {
    navigate('/admin/403', { perm: INVENTORY_STOCKTAKE, message: '缺少权限码 inventory:stocktake，无法新建盘点单。', from: LIST_PATH });
    return;
  }
  createOpen.value = true;
}

function closeCreate(): void {
  createOpen.value = false;
  if (route.query.new) navigate(LIST_PATH, routeQuery(), { replace: true });
}

function onCreated(detail: StocktakeOrderDetail): void {
  showToast(`盘点单 ${detail.doc_no} 已生成快照`);
  navigate(`/admin/inventory/stocktake/${detail.id}`);
}

function openEntry(item: StocktakeOrderDto): void {
  const canEdit = item.status === 'draft' && session.canInventoryStocktake;
  navigate(`/admin/inventory/stocktake/${item.id}`, canEdit ? {} : { mode: 'view' });
}

const deleteOpen = ref(false);
const deleteTarget = ref<StocktakeOrderDto | null>(null);
const deleteLoading = ref(false);
const deleteError = ref('');
function askDelete(item: StocktakeOrderDto): void {
  if (!session.canInventoryStocktake) {
    navigate('/admin/403', { perm: INVENTORY_STOCKTAKE, message: '缺少权限码 inventory:stocktake，无法删除盘点草稿。', from: LIST_PATH });
    return;
  }
  deleteTarget.value = item;
  deleteError.value = '';
  deleteOpen.value = true;
}
async function confirmDelete(): Promise<void> {
  if (!deleteTarget.value || deleteLoading.value) return;
  deleteLoading.value = true;
  deleteError.value = '';
  try {
    await api.stocktakeDelete(deleteTarget.value.id);
    showToast(`已删除盘点草稿 ${deleteTarget.value.doc_no}`);
    deleteOpen.value = false;
    await load();
  } catch (err) {
    if (!(err instanceof ApiClientError && err.status === 403)) deleteError.value = err instanceof Error ? err.message : '删除失败';
  } finally {
    deleteLoading.value = false;
  }
}

onMounted(() => {
  void syncFromRoute();
  void loadCategories().then((list) => { categories.value = list; }).catch(() => {});
});
watch(() => route.fullKey, () => {
  if (route.path === LIST_PATH && route.fullKey !== handledKey) void syncFromRoute();
});
</script>

<template>
  <section class="page" data-testid="stocktake-list-page">
    <div class="page-head">
      <div>
        <h2 class="page-title">盘点单</h2>
        <p class="page-sub">保存即锁定时点快照；无快照差异时按「实盘 − 快照」生成盈亏流水，快照过期先重算。盘点不冻结交易。</p>
      </div>
      <div class="page-actions">
        <button class="btn btn-secondary" :disabled="loading" @click="load"><Icon name="refresh" :size="14" />刷新</button>
        <button class="btn btn-primary" data-testid="new-stocktake-btn" @click="openCreate"><Icon name="plus" :size="14" />新建盘点单</button>
      </div>
    </div>

    <div class="card">
      <div class="card-body">
        <form class="inv-filter inv-filter-cnt" @submit.prevent="applyFilters">
          <div class="field"><label>单据号</label><input v-model="filter.doc_no" class="input mono" placeholder="PD20261224001" /></div>
          <div class="field">
            <label>盘点范围</label>
            <select v-model="filter.scope" class="select"><option value="">全部范围</option><option value="all">全盘</option><option value="category">按分类</option><option value="sku">按 SKU</option></select>
          </div>
          <div class="field">
            <label>状态</label>
            <select v-model="filter.status" class="select"><option value="">全部状态</option><option value="draft">草稿</option><option value="submitted">已提交</option></select>
          </div>
          <div class="field">
            <label>创建时间</label>
            <div class="date-range"><input v-model="filter.from" type="date" class="input num" aria-label="开始日期" /><span>至</span><input v-model="filter.to" type="date" class="input num" aria-label="结束日期" /></div>
          </div>
          <div class="inv-filter-actions"><button type="submit" class="btn btn-primary">查询</button><button type="button" class="btn btn-secondary" @click="resetFilters">重置</button></div>
        </form>
      </div>
      <div class="inv-list-toolbar">
        <div class="inv-list-count">共 <b>{{ formatQty(total) }}</b> 张 · 本页草稿 <b>{{ pageDraftCount }}</b> 张 · 快照差异 <b>{{ pageStaleCount }}</b> 张</div>
        <span class="hint">不设审核 · 提交即生效 · 不冻结交易</span>
      </div>

      <div class="inv-table-wrap">
        <table class="inv-table" data-testid="stocktake-table">
          <colgroup><col style="width:158px" /><col style="width:190px" /><col style="width:150px" /><col style="width:75px" /><col style="width:115px" /><col style="width:95px" /><col style="width:105px" /><col /><col style="width:135px" /></colgroup>
          <thead><tr><th>单据号</th><th>盘点范围</th><th>快照时间</th><th>明细</th><th>快照状态</th><th>单据状态</th><th>创建人</th><th>备注</th><th class="th-right">操作</th></tr></thead>
          <InventoryTableState v-if="loading || loadError || !items.length" :mode="loading ? 'loading' : loadError ? 'error' : 'empty'" :columns="9" :message="loadError" :has-filters="hasFilters" empty-text="暂无盘点单" @retry="load" @reset="resetFilters" />
          <tbody v-else>
            <tr v-for="item in items" :key="item.id" :class="{ 'tr-stale': item.status === 'draft' && item.snapshot_stale }" :data-doc-id="item.id">
              <td class="mono ellipsis" :title="item.doc_no">{{ item.doc_no }}</td>
              <td class="ellipsis" :title="scopeLabel(item.scope, categoryNameOf(item.category_id), item.item_count)"><span class="tag">{{ scopeLabel(item.scope, categoryNameOf(item.category_id)) }}</span></td>
              <td class="num muted ellipsis">{{ formatFullTime(item.snapshot_at) }}</td>
              <td class="num">{{ item.item_count }} 行</td>
              <td>
                <span v-if="item.status === 'draft' && item.snapshot_stale" class="chip chip-amber">快照差异</span>
                <span v-else class="chip chip-gray">{{ item.status === 'draft' ? '快照一致' : '已核对' }}</span>
              </td>
              <td><span class="doc-status" :class="docStatusMeta(item.status).cls">{{ docStatusMeta(item.status).label }}</span></td>
              <td class="ellipsis">{{ creatorLabel(item.created_by, session.role.operatorId, session.role.name) }}</td>
              <td class="muted ellipsis" :title="item.remark || ''">{{ item.remark || '—' }}</td>
              <td class="td-right">
                <div class="row-actions">
                  <button class="btn-link" @click="openEntry(item)">{{ item.status === 'draft' && session.canInventoryStocktake ? '继续录入' : '查看' }}</button>
                  <button v-if="item.status === 'draft'" class="btn-link danger" @click="askDelete(item)">删除</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <InventoryPager v-if="!loadError && total > 0" :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="goPage" />
    </div>

    <NewStocktakeDialog :open="createOpen" :categories="categories" @close="closeCreate" @created="onCreated" />
    <ConfirmDialog :open="deleteOpen" title="删除盘点草稿" :body="`确认删除盘点草稿 ${deleteTarget?.doc_no || ''}？删除后将释放草稿锁定的 SKU。`" confirm-text="确认删除" :loading="deleteLoading" :server-error="deleteError" @close="deleteOpen = false" @confirm="confirmDelete" />
  </section>
</template>
