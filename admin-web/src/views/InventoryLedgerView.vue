<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import Icon from '../components/Icon.vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import { api } from '../api/endpoints';
import { ApiClientError } from '../api/client';
import type { InventoryLedgerItem } from '../api/types';
import { navigate, route } from '../router';
import { formatShortTime, dayEndIso, dayStartIso } from '../utils/format';
import { bizTypeMeta, formatQty, formatSignedQty, parseIntegerInput } from '../utils/inventory';

const LIST_PATH = '/admin/inventory/ledger';
const items = ref<InventoryLedgerItem[]>([]);
const total = ref(0);
const page = ref(1);
const pageSize = ref(20);
const loading = ref(true);
const loadError = ref('');
const filterError = ref('');
const retentionNotice = ref('');
let handledKey = '';

const filter = reactive({ sku_id: '', doc_no: '', biz_type: '', from: '', to: '' });
const hasFilters = computed(() => Boolean(filter.sku_id.trim() || filter.doc_no.trim() || filter.biz_type || filter.from || filter.to));
const distinctSkus = computed(() => new Set(items.value.map((i) => i.sku_id)).size);

function readQuery(): void {
  filter.sku_id = route.query.sku_id || '';
  filter.doc_no = route.query.doc_no || '';
  filter.biz_type = route.query.biz_type || '';
  filter.from = route.query.from || '';
  filter.to = route.query.to || '';
  page.value = Math.max(1, Number.parseInt(route.query.page || '1', 10) || 1);
  pageSize.value = Math.max(1, Number.parseInt(route.query.page_size || '20', 10) || 20);
}

function routeQuery(p = page.value, ps = pageSize.value): Record<string, string | number | undefined> {
  return {
    sku_id: filter.sku_id.trim() || undefined,
    doc_no: filter.doc_no.trim() || undefined,
    biz_type: filter.biz_type || undefined,
    from: filter.from || undefined,
    to: filter.to || undefined,
    page: p > 1 ? p : undefined,
    page_size: ps !== 20 ? ps : undefined,
  };
}

async function load(): Promise<void> {
  const skuId = filter.sku_id.trim() ? parseIntegerInput(filter.sku_id, 1) : undefined;
  if (filter.sku_id.trim() && skuId === null) {
    filterError.value = 'SKU ID 需为正整数；可从库存台账点击「流水」按 SKU 精确定位。';
    loading.value = false;
    return;
  }
  filterError.value = '';
  loading.value = true;
  loadError.value = '';
  try {
    const res = await api.inventoryLedger({
      sku_id: skuId || undefined,
      doc_no: filter.doc_no.trim() || undefined,
      biz_type: filter.biz_type || undefined,
      from: filter.from ? dayStartIso(filter.from) : undefined,
      to: filter.to ? dayEndIso(filter.to) : undefined,
      page: page.value,
      page_size: pageSize.value,
    });
    items.value = res.items;
    total.value = res.total;
    page.value = res.page;
    pageSize.value = res.page_size;
    retentionNotice.value = res.retention_notice || '';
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
  filter.sku_id = ''; filter.doc_no = ''; filter.biz_type = ''; filter.from = ''; filter.to = '';
  filterError.value = '';
  applyFilters();
}
function goPage(p: number, ps: number): void {
  page.value = p; pageSize.value = ps;
  navigate(LIST_PATH, routeQuery(p, ps), { replace: true });
  handledKey = route.fullKey;
  void load();
}
function filterByDoc(docNo: string): void {
  filter.doc_no = docNo;
  applyFilters();
}
function diffClass(n: number): string {
  return n > 0 ? 'pos' : n < 0 ? 'neg' : 'zero';
}

onMounted(() => { void syncFromRoute(); });
watch(() => route.fullKey, () => {
  if (route.path === LIST_PATH && route.fullKey !== handledKey) void syncFromRoute();
});
</script>

<template>
  <section class="page" data-testid="inventory-ledger-page">
    <div class="page-head">
      <div>
        <h2 class="page-title">库存流水</h2>
        <p class="page-sub">每次余额变动都写一条流水，记录类型、数量、变动前后在库与锁定、单据号与操作人；流水只追加，不提供编辑与删除。</p>
      </div>
      <div class="page-actions"><button class="btn btn-secondary" :disabled="loading" @click="load"><Icon name="refresh" :size="14" />刷新</button></div>
    </div>

    <div class="card">
      <div class="card-body">
        <form class="inv-filter inv-filter-ledger-line" @submit.prevent="applyFilters">
          <div class="field">
            <label>SKU ID</label>
            <input v-model="filter.sku_id" class="input num" placeholder="如 1（可精确到 SKU）" />
            <div v-if="filterError" class="field-error">{{ filterError }}</div>
          </div>
          <div class="field"><label>单据号</label><input v-model="filter.doc_no" class="input mono" placeholder="RK / CK / PD 单号" /></div>
          <div class="field">
            <label>类型</label>
            <select v-model="filter.biz_type" class="select">
              <option value="">全部类型</option><option value="in">入库</option><option value="out">出库</option><option value="gain">盘盈</option><option value="loss">盘亏</option><option value="lock">锁定</option><option value="unlock">释放</option><option value="deduct">扣减</option><option value="initial">初始入库</option>
            </select>
          </div>
          <div class="field">
            <label>发生时间</label>
            <div class="date-range"><input v-model="filter.from" type="date" class="input num" aria-label="开始日期" /><span>至</span><input v-model="filter.to" type="date" class="input num" aria-label="结束日期" /></div>
          </div>
          <div class="inv-filter-actions"><button type="submit" class="btn btn-primary">查询</button><button type="button" class="btn btn-secondary" @click="resetFilters">重置</button></div>
        </form>
      </div>
      <div class="inv-list-toolbar">
        <div class="inv-list-count">共 <b>{{ formatQty(total) }}</b> 条流水 · 本页涉及 <b>{{ distinctSkus }}</b> 个 SKU</div>
        <span class="hint">流水只读 · 幂等键唯一 · 在线保留 2 年</span>
      </div>

      <div v-if="retentionNotice" class="inv-banner is-amber" style="margin:14px 20px 0">
        <Icon name="clock" :size="14" /><div>{{ retentionNotice }}：早于保留期的历史记录已归档，不在在线查询范围内。</div>
      </div>

      <div class="inv-table-wrap" style="margin-top:0">
        <table class="inv-table" data-testid="ledger-table">
          <colgroup><col style="width:132px" /><col style="width:80px" /><col style="width:200px" /><col style="width:78px" /><col style="width:112px" /><col style="width:100px" /><col style="width:155px" /><col style="width:105px" /><col /></colgroup>
          <thead>
            <tr><th>时间</th><th>类型</th><th>SKU / 商品</th><th class="th-right">数量</th><th class="th-right">在库 前→后</th><th class="th-right">锁定 前→后</th><th>单据号</th><th>操作人</th><th>幂等键</th></tr>
          </thead>
          <InventoryTableState v-if="loading || loadError || !items.length" :mode="loading ? 'loading' : loadError ? 'error' : 'empty'" :columns="9" :message="loadError" :has-filters="hasFilters" empty-text="没有符合条件的库存流水" @retry="load" @reset="resetFilters" />
          <tbody v-else>
            <tr v-for="row in items" :key="row.id" :data-ledger-id="row.id">
              <td class="num muted ellipsis" :title="row.created_at">{{ formatShortTime(row.created_at) }}</td>
              <td><span class="chip" :class="bizTypeMeta(row.biz_type).chip">{{ bizTypeMeta(row.biz_type).label }}</span></td>
              <td>
                <div class="ellipsis mono" style="font-size:12px" :title="row.sku_code || ''">{{ row.sku_code || `SKU-${row.sku_id}` }}</div>
                <div class="cell-sub ellipsis" :title="`${row.product_name || ''} ${row.spec_text || ''}`">{{ row.product_name || '—' }} {{ row.spec_text || '' }}</div>
              </td>
              <td class="qty"><span class="diff" :class="diffClass(row.change_qty)">{{ formatSignedQty(row.change_qty) }}</span></td>
              <td class="qty">{{ formatQty(row.on_hand_before) }} → <b>{{ formatQty(row.on_hand_after) }}</b></td>
              <td class="qty muted">{{ formatQty(row.locked_before) }} → {{ formatQty(row.locked_after) }}</td>
              <td><button class="btn-link mono ellipsis" style="max-width:100%;font-size:11px" :title="`按单据号筛选：${row.doc_no}`" @click="filterByDoc(row.doc_no)">{{ row.doc_no }}</button></td>
              <td class="ellipsis" :title="row.operator_name">{{ row.operator_name }}</td>
              <td class="mono muted ellipsis" style="font-size:11px" :title="row.idempotency_key">{{ row.idempotency_key }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <InventoryPager v-if="!loadError && total > 0" :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="goPage" />
    </div>
  </section>
</template>
