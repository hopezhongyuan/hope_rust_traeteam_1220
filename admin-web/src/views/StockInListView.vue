<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import Icon from '../components/Icon.vue';
import ConfirmDialog from '../components/ConfirmDialog.vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import { api } from '../api/endpoints';
import { ApiClientError } from '../api/client';
import type { StockInOrderDto } from '../api/types';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { dayEndIso, dayStartIso, formatFullTime } from '../utils/format';
import { creatorLabel, docStatusMeta, formatQty, INVENTORY_IN, sourceTypeLabel } from '../utils/inventory';

const LIST_PATH = '/admin/inventory/in';
const items = ref<StockInOrderDto[]>([]);
const total = ref(0);
const page = ref(1);
const pageSize = ref(20);
const loading = ref(true);
const loadError = ref('');
let handledKey = '';

const filter = reactive({ doc_no: '', status: '', source_type: '', from: '', to: '' });
const hasFilters = computed(() => Boolean(filter.doc_no.trim() || filter.status || filter.source_type || filter.from || filter.to));
const pageTotalQty = computed(() => items.value.reduce((sum, row) => sum + row.total_qty, 0));

function readQuery(): void {
  filter.doc_no = route.query.doc_no || '';
  filter.status = route.query.status || '';
  filter.source_type = route.query.source_type || '';
  filter.from = route.query.from || '';
  filter.to = route.query.to || '';
  page.value = Math.max(1, Number.parseInt(route.query.page || '1', 10) || 1);
  pageSize.value = Math.max(1, Number.parseInt(route.query.page_size || '20', 10) || 20);
}

function routeQuery(p = page.value, ps = pageSize.value): Record<string, string | number | undefined> {
  return {
    doc_no: filter.doc_no.trim() || undefined,
    status: filter.status || undefined,
    source_type: filter.source_type || undefined,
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
    const res = await api.stockInList({
      doc_no: filter.doc_no.trim() || undefined,
      status: filter.status || undefined,
      source_type: filter.source_type || undefined,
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
}

function applyFilters(): void {
  navigate(LIST_PATH, routeQuery(1, pageSize.value), { replace: true });
  handledKey = route.fullKey;
  void load();
}

function resetFilters(): void {
  filter.doc_no = ''; filter.status = ''; filter.source_type = ''; filter.from = ''; filter.to = '';
  applyFilters();
}

function goPage(p: number, ps: number): void {
  page.value = p; pageSize.value = ps;
  navigate(LIST_PATH, routeQuery(p, ps), { replace: true });
  handledKey = route.fullKey;
  void load();
}

function requireInPermission(action: string): boolean {
  if (session.canInventoryIn) return true;
  navigate('/admin/403', { perm: INVENTORY_IN, message: `缺少权限码 inventory:in，无法${action}。`, from: LIST_PATH });
  return false;
}

function openNew(): void {
  if (requireInPermission('新建入库单')) navigate('/admin/inventory/in/new');
}
function openDoc(item: StockInOrderDto): void {
  if (item.status === 'draft' && session.canInventoryIn) navigate('/admin/inventory/in/new', { id: item.id });
  else navigate('/admin/inventory/in/new', { id: item.id, mode: 'view' });
}
function goLedger(item: StockInOrderDto): void {
  navigate('/admin/inventory/ledger', { doc_no: item.doc_no });
}

const deleteOpen = ref(false);
const deleteTarget = ref<StockInOrderDto | null>(null);
const deleteLoading = ref(false);
const deleteError = ref('');

function askDelete(item: StockInOrderDto): void {
  if (!requireInPermission('删除草稿')) return;
  deleteTarget.value = item;
  deleteError.value = '';
  deleteOpen.value = true;
}

async function confirmDelete(): Promise<void> {
  if (!deleteTarget.value || deleteLoading.value) return;
  deleteLoading.value = true;
  deleteError.value = '';
  try {
    await api.stockInDelete(deleteTarget.value.id);
    showToast(`已删除入库草稿 ${deleteTarget.value.doc_no}`);
    deleteOpen.value = false;
    await load();
  } catch (err) {
    if (!(err instanceof ApiClientError && err.status === 403)) {
      deleteError.value = err instanceof Error ? err.message : '删除失败';
    }
  } finally {
    deleteLoading.value = false;
  }
}

onMounted(() => { void syncFromRoute(); });
watch(() => route.fullKey, () => {
  if (route.path === LIST_PATH && route.fullKey !== handledKey) void syncFromRoute();
});
</script>

<template>
  <section class="page" data-testid="stock-in-list-page">
    <div class="page-head">
      <div>
        <h2 class="page-title">入库单</h2>
        <p class="page-sub">提交后在同一事务内增加在库并写入正数流水；已提交单据只读，重复提交按幂等键返回原结果。</p>
      </div>
      <div class="page-actions">
        <button class="btn btn-secondary" :disabled="loading" @click="load"><Icon name="refresh" :size="14" />刷新</button>
        <button class="btn btn-primary" data-testid="new-stock-in-btn" @click="openNew"><Icon name="plus" :size="14" />新建入库单</button>
      </div>
    </div>

    <div class="card">
      <div class="card-body">
        <form class="inv-filter inv-filter-doc" @submit.prevent="applyFilters">
          <div class="field"><label>单据号</label><input v-model="filter.doc_no" class="input mono" placeholder="RK20261224001" /></div>
          <div class="field">
            <label>状态</label>
            <select v-model="filter.status" class="select"><option value="">全部状态</option><option value="draft">草稿</option><option value="submitted">已提交</option></select>
          </div>
          <div class="field">
            <label>来源</label>
            <select v-model="filter.source_type" class="select"><option value="">全部来源</option><option value="manual">手工入库</option><option value="initial">初始入库</option></select>
          </div>
          <div class="field">
            <label>创建时间</label>
            <div class="date-range"><input v-model="filter.from" type="date" class="input num" aria-label="开始日期" /><span>至</span><input v-model="filter.to" type="date" class="input num" aria-label="结束日期" /></div>
          </div>
          <div class="inv-filter-actions"><button type="submit" class="btn btn-primary">查询</button><button type="button" class="btn btn-secondary" @click="resetFilters">重置</button></div>
        </form>
      </div>
      <div class="inv-list-toolbar">
        <div class="inv-list-count">共 <b>{{ formatQty(total) }}</b> 张 · 本页合计 <b>{{ formatQty(pageTotalQty) }}</b> 件</div>
        <span class="hint">入库只增加在库，不受锁定影响 · 草稿保留 30 天</span>
      </div>

      <div class="inv-table-wrap">
        <table class="inv-table" data-testid="stock-in-table">
          <colgroup><col style="width:158px" /><col style="width:98px" /><col style="width:65px" /><col style="width:95px" /><col style="width:98px" /><col style="width:105px" /><col style="width:148px" /><col /><col style="width:155px" /></colgroup>
          <thead><tr><th>单据号</th><th>来源</th><th>明细</th><th class="th-right">合计数量</th><th>状态</th><th>制单人</th><th>提交时间</th><th>备注</th><th class="th-right">操作</th></tr></thead>
          <InventoryTableState v-if="loading || loadError || !items.length" :mode="loading ? 'loading' : loadError ? 'error' : 'empty'" :columns="9" :message="loadError" :has-filters="hasFilters" empty-text="暂无入库单" @retry="load" @reset="resetFilters" />
          <tbody v-else>
            <tr v-for="item in items" :key="item.id" :data-doc-id="item.id">
              <td class="mono ellipsis" :title="item.doc_no">{{ item.doc_no }}</td>
              <td><span class="tag">{{ sourceTypeLabel(item.source_type) }}</span></td>
              <td class="num">{{ item.item_count }} 行</td>
              <td class="qty"><b>{{ formatQty(item.total_qty) }}</b></td>
              <td><span class="doc-status" :class="docStatusMeta(item.status).cls">{{ docStatusMeta(item.status).label }}</span></td>
              <td class="ellipsis">{{ creatorLabel(item.created_by, session.role.operatorId, session.role.name) }}</td>
              <td class="num muted ellipsis">{{ formatFullTime(item.submitted_at) }}</td>
              <td class="muted ellipsis" :title="item.remark || ''">{{ item.remark || '—' }}</td>
              <td class="td-right">
                <div class="row-actions">
                  <button class="btn-link" @click="openDoc(item)">{{ item.status === 'draft' && session.canInventoryIn ? '编辑' : '查看' }}</button>
                  <button class="btn-link" @click="goLedger(item)">流水</button>
                  <button v-if="item.status === 'draft'" class="btn-link danger" @click="askDelete(item)">删除</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <InventoryPager v-if="!loadError && total > 0" :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="goPage" />
    </div>

    <ConfirmDialog :open="deleteOpen" title="删除入库草稿" :body="`确认删除草稿 ${deleteTarget?.doc_no || ''}？删除后单据号不复用，此操作不可撤销。`" confirm-text="确认删除" :loading="deleteLoading" :server-error="deleteError" @close="deleteOpen = false" @confirm="confirmDelete" />
  </section>
</template>
