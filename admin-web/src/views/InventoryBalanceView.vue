<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import Icon from '../components/Icon.vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import { api } from '../api/endpoints';
import { ApiClientError } from '../api/client';
import type { CategoryAdminItem, InventoryBalanceItem, InventorySummary } from '../api/types';
import { navigate, route } from '../router';
import { formatFullTime } from '../utils/format';
import { formatQty, stockStatusMeta } from '../utils/inventory';
import { categoryDisplayName, loadCategories } from '../utils/inventory-data';

const LIST_PATH = '/admin/inventory';
const categories = ref<CategoryAdminItem[]>([]);
const items = ref<InventoryBalanceItem[]>([]);
const summary = ref<InventorySummary | null>(null);
const total = ref(0);
const page = ref(1);
const pageSize = ref(20);
const loading = ref(true);
const loadError = ref('');
let handledKey = '';

const filter = reactive({ keyword: '', category_id: '', stock_status: '' });

const totalPages = computed(() => Math.max(1, Math.ceil(total.value / pageSize.value)));
const hasFilters = computed(() => Boolean(filter.keyword.trim() || filter.category_id || filter.stock_status));

function readQuery(): void {
  filter.keyword = route.query.keyword || '';
  filter.category_id = route.query.category_id || '';
  filter.stock_status = route.query.stock_status || '';
  page.value = Math.max(1, Number.parseInt(route.query.page || '1', 10) || 1);
  pageSize.value = Math.max(1, Number.parseInt(route.query.page_size || '20', 10) || 20);
}

function routeQuery(p = page.value, ps = pageSize.value): Record<string, string | number | undefined> {
  return {
    keyword: filter.keyword.trim() || undefined,
    category_id: filter.category_id || undefined,
    stock_status: filter.stock_status || undefined,
    page: p > 1 ? p : undefined,
    page_size: ps !== 20 ? ps : undefined,
  };
}

async function load(): Promise<void> {
  loading.value = true;
  loadError.value = '';
  try {
    const res = await api.inventoryBalances({
      keyword: filter.keyword.trim() || undefined,
      category_id: filter.category_id || undefined,
      stock_status: filter.stock_status || undefined,
      page: page.value,
      page_size: pageSize.value,
    });
    items.value = res.items;
    total.value = res.total;
    page.value = res.page;
    pageSize.value = res.page_size;
    summary.value = res.summary;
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

function selectStatus(status: string): void {
  filter.stock_status = filter.stock_status === status ? '' : status;
  applyFilters();
}

function resetFilters(): void {
  filter.keyword = '';
  filter.category_id = '';
  filter.stock_status = '';
  applyFilters();
}

function goPage(p: number, ps: number): void {
  page.value = p;
  pageSize.value = ps;
  navigate(LIST_PATH, routeQuery(p, ps), { replace: true });
  handledKey = route.fullKey;
  void load();
}

function goLedger(item: InventoryBalanceItem): void {
  navigate('/admin/inventory/ledger', { sku_id: item.sku_id });
}

onMounted(() => {
  void syncFromRoute();
  void loadCategories().then((list) => { categories.value = list; }).catch(() => {});
});

watch(
  () => route.fullKey,
  () => {
    if (route.path === LIST_PATH && route.fullKey !== handledKey) void syncFromRoute();
  },
);
</script>

<template>
  <section class="page" data-testid="inventory-balance-page">
    <div class="page-head">
      <div>
        <h2 class="page-title">库存台账</h2>
        <p class="page-sub">按 SKU 展示在库、锁定与可用；低库存阈值固定 10，零库存按可用为 0 判定。数量只统计实物，不含金额。</p>
      </div>
      <div class="page-actions">
        <button class="btn btn-secondary" :disabled="loading" @click="load"><Icon name="refresh" :size="14" />{{ loading ? '刷新中…' : '刷新' }}</button>
      </div>
    </div>

    <div class="inv-stat-grid">
      <div class="inv-stat">
        <div class="inv-stat-label"><Icon name="box" :size="12" />SKU 数</div>
        <div class="inv-stat-value">{{ summary ? formatQty(summary.sku_count) : '—' }}<small>个</small></div>
        <div class="inv-stat-sub">单仓全部有效 SKU</div>
      </div>
      <div class="inv-stat">
        <div class="inv-stat-label">在库总量</div>
        <div class="inv-stat-value">{{ summary ? formatQty(summary.on_hand_total) : '—' }}<small>件</small></div>
        <div class="inv-stat-sub">仓库实际在库</div>
      </div>
      <div class="inv-stat">
        <div class="inv-stat-label">锁定总量</div>
        <div class="inv-stat-value">{{ summary ? formatQty(summary.locked_total) : '—' }}<small>件</small></div>
        <div class="inv-stat-sub">订单占用不可出库</div>
      </div>
      <div class="inv-stat">
        <div class="inv-stat-label">可用总量</div>
        <div class="inv-stat-value">{{ summary ? formatQty(summary.available_total) : '—' }}<small>件</small></div>
        <div class="inv-stat-sub">在库 − 锁定</div>
      </div>
      <div class="inv-stat is-amber">
        <div class="inv-stat-label">低库存 SKU</div>
        <div class="inv-stat-value">{{ summary ? formatQty(summary.low_stock_count) : '—' }}<small>个</small></div>
        <div class="inv-stat-sub">可用 ≤ 10 · 零库存 {{ summary ? formatQty(summary.zero_stock_count) : '—' }}</div>
      </div>
    </div>

    <div class="card">
      <div class="card-body">
        <form class="inv-filter inv-filter-ledger" @submit.prevent="applyFilters">
          <div class="field">
            <label>关键词</label>
            <input v-model="filter.keyword" class="input" placeholder="商品名 / SPU 编码 / SKU 编码" />
          </div>
          <div class="field">
            <label>分类</label>
            <select v-model="filter.category_id" class="select">
              <option value="">全部分类</option>
              <option v-for="c in categories" :key="c.id" :value="String(c.id)">
                {{ c.level === 2 ? '└ ' : '' }}{{ categoryDisplayName(categories, c.id, c.name) }}
              </option>
            </select>
          </div>
          <div class="field">
            <label>库存状态</label>
            <div class="pill-tabs" role="tablist" aria-label="库存状态筛选">
              <button type="button" :class="{ 'is-active': !filter.stock_status }" data-testid="tab-all" @click="filter.stock_status = ''; applyFilters()">全部</button>
              <button type="button" :class="{ 'is-active': filter.stock_status === 'in_stock' }" data-testid="tab-in" @click="selectStatus('in_stock')">有货</button>
              <button type="button" :class="{ 'is-active': filter.stock_status === 'low_stock' }" data-testid="tab-low" @click="selectStatus('low_stock')">低库存</button>
              <button type="button" :class="{ 'is-active': filter.stock_status === 'zero_stock' }" data-testid="tab-zero" @click="selectStatus('zero_stock')">零库存</button>
            </div>
          </div>
          <div class="inv-filter-actions">
            <button type="submit" class="btn btn-primary">查询</button>
            <button type="button" class="btn btn-secondary" @click="resetFilters">重置</button>
          </div>
        </form>
      </div>

      <div class="inv-list-toolbar">
        <div class="inv-list-count">筛选命中 <b>{{ formatQty(total) }}</b> 个 SKU · 共 {{ totalPages }} 页</div>
        <span class="hint">低库存阈值固定 10 · 不提供配置</span>
      </div>

      <div class="inv-table-wrap">
        <table class="inv-table" data-testid="balance-table">
          <colgroup>
            <col style="width:348px" /><col style="width:200px" /><col style="width:120px" /><col style="width:120px" /><col style="width:120px" /><col style="width:132px" /><col style="width:102px" />
          </colgroup>
          <thead>
            <tr>
              <th>SKU / 商品</th><th>分类</th><th class="th-right">在库</th><th class="th-right">锁定</th><th class="th-right">可用</th><th>状态</th><th class="th-right">操作</th>
            </tr>
          </thead>
          <InventoryTableState v-if="loading || loadError || !items.length" :mode="loading ? 'loading' : loadError ? 'error' : 'empty'" :columns="7" :message="loadError" :has-filters="hasFilters" empty-text="未找到匹配的库存记录" @retry="load" @reset="resetFilters" />
          <tbody v-else>
            <tr v-for="item in items" :key="item.sku_id" :data-sku-id="item.sku_id">
              <td>
                <div class="cell-name mono ellipsis" :title="item.sku_code || ''">{{ item.sku_code || `SKU-${item.sku_id}` }}</div>
                <div class="cell-sub ellipsis" :title="`${item.product_name} · ${item.spec_text} · ${item.spu_code || ''}`">{{ item.product_name }} · {{ item.spec_text }} · {{ item.spu_code || '—' }}</div>
              </td>
              <td><span class="tag ellipsis" :title="categoryDisplayName(categories, item.category_id, item.category_name)">{{ categoryDisplayName(categories, item.category_id, item.category_name) }}</span></td>
              <td class="qty"><b>{{ formatQty(item.on_hand) }}</b></td>
              <td class="qty" :class="{ 'text-muted': item.locked === 0 }">{{ formatQty(item.locked) }}</td>
              <td class="qty"><span :class="{ low: item.stock_status === 'low_stock', zero: item.available === 0 }"><b>{{ formatQty(item.available) }}</b></span></td>
              <td>
                <span class="chip" :class="stockStatusMeta(item.stock_status).chip"><span class="dot"></span>{{ stockStatusMeta(item.stock_status).label }}</span>
              </td>
              <td class="td-right">
                <button class="btn-link" :data-testid="`ledger-btn-${item.sku_id}`" @click="goLedger(item)">流水</button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <InventoryPager v-if="!loadError && total > 0" :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="goPage" />
      <div v-if="items.length && items[0].updated_at" class="card-foot">最近余额更新时间：{{ formatFullTime(items[0].updated_at) }} · 可用实时按在库减锁定计算</div>
    </div>
  </section>
</template>
