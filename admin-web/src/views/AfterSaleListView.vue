<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import Icon from '../components/Icon.vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import { listAdminAfterSales, type AfterSaleListItem } from '../api/orders';
import { navigate } from '../router';
import { route } from '../router';
import { formatCents, formatBeijingDateTime } from '../utils/format';
import { beijingDateOffset, beijingTodayDateStr } from '../utils/time';
import {
  AFTER_SALE_STATUS_OPTIONS,
  afterSaleStatusChip,
  afterSaleStatusLabel,
  afterSaleTypeLabel,
  defaultRecentRange,
} from '../utils/order';

import { sanitizeMerchantMessage } from '../utils/merchantError';
const defaultRange = defaultRecentRange(30);
const filters = reactive({
  order_no: String(route.query.order_no || ''),
  status: String(route.query.status || ''),
  type: String(route.query.type || ''),
  from: String(route.query.from || defaultRange.from),
  to: String(route.query.to || defaultRange.to),
});

const page = ref(Math.max(1, Number(route.query.page) || 1));
const pageSize = ref([10, 20, 50].includes(Number(route.query.page_size)) ? Number(route.query.page_size) : 20);
const items = ref<AfterSaleListItem[]>([]);
const total = ref(0);
const loading = ref(true);
const loadError = ref('');
const counts = reactive<{ pending: number | null; returning: number | null }>({ pending: null, returning: null });
const countsLoaded = ref(false);
const isDefaultRecent30 = computed(() => filters.from === defaultRange.from && filters.to === defaultRange.to);
const hasDateRange = computed(() => Boolean(filters.from || filters.to));

const hasFilters = computed(() => Boolean(filters.order_no.trim() || filters.status || filters.type || filters.from || filters.to));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});

onMounted(() => {
  void loadList();
  void loadCounts();
});

function listFromKey(): string {
  const params: Record<string, string> = {};
  for (const [k, v] of Object.entries(filters)) if (v) params[k] = String(v);
  if (page.value > 1) params.page = String(page.value);
  if (pageSize.value !== 20) params.page_size = String(pageSize.value);
  const qs = new URLSearchParams(params).toString();
  return `/admin/after-sale${qs ? `?${qs}` : ''}`;
}

function syncListUrl(): void {
  navigate('/admin/after-sale', {
    ...filters,
    page: page.value > 1 ? page.value : undefined,
    page_size: pageSize.value !== 20 ? pageSize.value : undefined,
  }, { replace: true });
}

let loadSeq = 0;

async function loadList(): Promise<void> {
  const seq = ++loadSeq;
  loading.value = true;
  loadError.value = '';
  try {
    const res = await listAdminAfterSales({
      order_no: filters.order_no.trim() || undefined,
      status: filters.status || undefined,
      type: filters.type || undefined,
      from: filters.from || undefined,
      to: filters.to || undefined,
      page: page.value,
      page_size: pageSize.value,
    });
    if (seq !== loadSeq) return;
    items.value = res.items;
    total.value = res.total;
    if (!res.items.length && res.total > 0 && page.value > 1) {
      page.value = Math.max(1, Math.ceil(res.total / pageSize.value));
      syncListUrl();
      await loadList();
    }
  } catch (err) {
    if (seq !== loadSeq) return;
    loadError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '售后列表加载失败') : '售后列表加载失败';
  } finally {
    if (seq === loadSeq) loading.value = false;
  }
}

async function loadCounts(): Promise<void> {
  try {
    const [pending, returning] = await Promise.all([
      listAdminAfterSales({ status: 'pending', page: 1, page_size: 1 }),
      listAdminAfterSales({ status: 'returning', page: 1, page_size: 1 }),
    ]);
    counts.pending = pending.total;
    counts.returning = returning.total;
  } catch {
    // 概览计数失败不影响列表
  } finally {
    countsLoaded.value = true;
  }
}

function toggleAllTime(): void {
  if (hasDateRange.value) {
    filters.from = '';
    filters.to = '';
  } else {
    filters.from = defaultRange.from;
    filters.to = defaultRange.to;
  }
  applyFilters();
}

function applyQuickRange(days: number): void {
  const today = beijingTodayDateStr();
  filters.from = days <= 1 ? today : beijingDateOffset(-(days - 1));
  filters.to = today;
  applyFilters();
}

function applyFilters(): void {
  page.value = 1;
  syncListUrl();
  void loadList();
}

function resetFilters(): void {
  filters.order_no = '';
  filters.status = '';
  filters.type = '';
  filters.from = defaultRange.from;
  filters.to = defaultRange.to;
  page.value = 1;
  syncListUrl();
  void loadList();
}

function onPageChange(nextPage: number, nextSize: number): void {
  page.value = nextPage;
  pageSize.value = nextSize;
  syncListUrl();
  void loadList();
}

function openDetail(item: AfterSaleListItem): void {
  navigate('/admin/after-sale/detail', { id: item.id, from: listFromKey() });
}

function openOrder(item: AfterSaleListItem): void {
  navigate('/admin/order/detail', { id: item.order_id, from: '/admin/after-sale' });
}
</script>

<template>
  <section class="page" data-testid="after-sale-list-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="as-refresh-btn" @click="loadList(); loadCounts()">
          <Icon name="refresh" :size="14" />刷新
        </button>
    </Teleport>

    <div class="o-stat-grid" style="grid-template-columns:repeat(3,1fr)">
      <div class="o-stat-card">
        <div class="o-stat-k">当前筛选售后单</div>
        <div class="o-stat-v num" data-testid="as-stat-total">{{ total }} <small>笔</small></div>
      </div>
      <button type="button" class="o-stat-card o-stat-btn" @click="filters.status = 'pending'; applyFilters()">
        <div class="o-stat-k">待处理（48 小时 SLA）</div>
        <div class="o-stat-v num o-stat-amber" data-testid="as-stat-pending"><span v-if="!countsLoaded" class="skeleton o-stat-skeleton" data-testid="as-stat-pending-loading"></span><template v-else>{{ counts.pending ?? '—' }} <small>笔</small></template></div>
      </button>
      <button type="button" class="o-stat-card o-stat-btn" @click="filters.status = 'returning'; applyFilters()">
        <div class="o-stat-k">退货中 / 待退货确认</div>
        <div class="o-stat-v num o-stat-blue" data-testid="as-stat-returning"><span v-if="!countsLoaded" class="skeleton o-stat-skeleton" data-testid="as-stat-returning-loading"></span><template v-else>{{ counts.returning ?? '—' }} <small>笔</small></template></div>
      </button>
    </div>

    <div class="card">
      <div class="card-body">
        <form class="o-as-filter-grid" data-testid="as-filter-form" @submit.prevent="applyFilters">
          <div class="field">
            <label>关联订单号（精确）</label>
            <input v-model="filters.order_no" class="input" placeholder="输入完整 HP 开头订单号" data-testid="as-filter-order-no" />
          </div>
          <div class="field">
            <label>售后状态</label>
            <select v-model="filters.status" class="select" data-testid="as-filter-status">
              <option value="">全部状态</option>
              <option v-for="opt in AFTER_SALE_STATUS_OPTIONS" :key="opt.value" :value="opt.value">{{ opt.label }}</option>
            </select>
          </div>
          <div class="field">
            <label>售后类型</label>
            <select v-model="filters.type" class="select" data-testid="as-filter-type">
              <option value="">全部类型</option>
              <option value="refund_only">仅退款</option>
              <option value="return_refund">退货退款</option>
            </select>
          </div>
          <div class="field">
            <label>申请日期（起 / 止）</label>
            <div style="display:flex;align-items:center;gap:6px">
              <input v-model="filters.from" type="date" class="input num" data-testid="as-filter-from" />
              <span class="hint">至</span>
              <input v-model="filters.to" type="date" class="input num" data-testid="as-filter-to" />
            </div>
          </div>
          <div class="o-filter-actions">
            <button type="submit" class="btn btn-primary" data-testid="as-filter-submit">查询</button>
            <button type="button" class="btn btn-secondary" data-testid="as-filter-reset" @click="resetFilters">重置</button>
          </div>
        </form>
        <div class="quick-range" style="margin-top:10px">
          <span class="hint">快捷日期（北京时间）：</span>
          <button type="button" data-testid="as-quick-today" @click="applyQuickRange(1)">今天</button>
          <button type="button" data-testid="as-quick-7d" @click="applyQuickRange(7)">近 7 天</button>
          <button type="button" data-testid="as-quick-30d" @click="applyQuickRange(30)">近 30 天</button>
        </div>
        <div class="quick-range" style="margin-top:8px" data-testid="as-range-banner">
          <span class="hint" v-if="hasDateRange">当前时间范围：{{ filters.from || '不限' }} 至 {{ filters.to || '不限' }}（北京时间）<template v-if="isDefaultRecent30"> · 默认展示近 30 天</template></span>
          <span class="hint" v-else>当前时间范围：全部时间</span>
          <button type="button" data-testid="as-view-all-time" @click="toggleAllTime">{{ hasDateRange ? '查看全部时间' : '只看近 30 天' }}</button>
        </div>
      </div>

      <div class="o-list-toolbar">
        <div class="o-list-count" data-testid="as-list-count">共 <b class="num">{{ total }}</b> 笔售后单</div>
        <span class="hint">退款金额不得超过所选明细行可退金额 · 拒绝需填写理由 · 同意退款需退款权限</span>
      </div>

      <div v-if="loadError && items.length" class="o-error-bar" data-testid="as-refresh-error" @click="loadList">
        <Icon name="alert" :size="14" />刷新失败：{{ loadError }}（已保留当前列表，点击重试）
      </div>

      <div class="tbl-wrap">
        <table class="tbl" data-testid="as-table">
          <thead>
            <tr>
              <th style="width:170px">售后单号</th>
              <th style="width:190px">订单号</th>
              <th style="width:150px">用户</th>
              <th style="width:100px">类型</th>
              <th class="th-right" style="width:110px">退款金额</th>
              <th style="width:100px">状态</th>
              <th style="width:120px">申请时间</th>
              <th class="th-right sticky-right sticky-right-edge" style="width:100px">操作</th>
            </tr>
          </thead>
          <InventoryTableState
            v-if="tableMode !== 'success'"
            :mode="tableMode"
            :columns="8"
            :message="loadError"
            :has-filters="hasFilters"
            empty-text="暂无售后单"
            empty-desc="买家在订单完成后 7 天内可申请售后，待处理售后请在 48 小时内响应；新申请会显示在这里。"
            @retry="loadList"
            @reset="resetFilters"
          />
          <tbody v-else data-testid="as-tbody">
            <tr v-for="item in items" :key="item.id" :data-after-sale-id="item.id" data-testid="as-row">
              <td><button type="button" class="o-link-mono num" :data-testid="`as-detail-link-${item.id}`" @click="openDetail(item)">{{ item.after_sale_no }}</button></td>
              <td><button type="button" class="btn-link num" @click="openOrder(item)">{{ item.order_no }}</button></td>
              <td>
                <div class="cell-name">{{ item.user?.nickname || `用户 ${item.user_id}` }}</div>
                <div class="cell-sub">{{ item.user?.phone_masked || '' }}</div>
              </td>
              <td>{{ afterSaleTypeLabel(item.type) }}</td>
              <td class="td-right num o-amount">{{ formatCents(item.amount) }}</td>
              <td><span class="chip" :class="afterSaleStatusChip(item.status)">{{ afterSaleStatusLabel(item.status) }}</span></td>
              <td class="num" style="font-size:12px;color:var(--text-3)">{{ formatBeijingDateTime(item.created_at) }}</td>
              <td class="td-right sticky-right sticky-right-edge"><button type="button" class="btn-link" @click="openDetail(item)">详情</button></td>
            </tr>
          </tbody>
        </table>
      </div>

      <InventoryPager :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="onPageChange" />
    </div>
  </section>
</template>

<style scoped>
.o-stat-skeleton { display: inline-block; width: 56px; height: 22px; vertical-align: middle; border-radius: 6px; }
</style>
