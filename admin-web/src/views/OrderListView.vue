<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import Icon from '../components/Icon.vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import ShipOrderDialog from '../components/order/ShipOrderDialog.vue';
import CancelOrderDialog from '../components/order/CancelOrderDialog.vue';
import { listAdminAfterSales, listAdminOrders, type OrderListItem, type OrderListResponse } from '../api/orders';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { navigate, route } from '../router';
import { formatCents, formatFullTime, formatBeijingDateTime } from '../utils/format';
import { beijingDateOffset, beijingTodayDateStr } from '../utils/time';
import {
  ORDER_STATUS_OPTIONS,
  canAdminCancelOrder,
  canShipOrder,
  closeReasonLabel,
  defaultRecentRange,
  orderStatusChip,
  orderStatusLabel,
  snapshotPhone,
} from '../utils/order';

import { sanitizeMerchantMessage } from '../utils/merchantError';
const defaultRange = defaultRecentRange(30);
const filters = reactive({
  order_no: String(route.query.order_no || ''),
  keyword: String(route.query.keyword || ''),
  status: String(route.query.status || ''),
  from: String(route.query.from || defaultRange.from),
  to: String(route.query.to || defaultRange.to),
});

const page = ref(Math.max(1, Number(route.query.page) || 1));
const pageSize = ref([10, 20, 50].includes(Number(route.query.page_size)) ? Number(route.query.page_size) : 20);
const items = ref<OrderListItem[]>([]);
const total = ref(0);
const loading = ref(true);
const loadError = ref('');

const stats = reactive<{ today: number | null; paid: number | null; shipped: number | null; afterSalePending: number | null }>({
  today: null,
  paid: null,
  shipped: null,
  afterSalePending: null,
});
const statsLoaded = ref(false);
const isDefaultRecent30 = computed(() => filters.from === defaultRange.from && filters.to === defaultRange.to);
const hasDateRange = computed(() => Boolean(filters.from || filters.to));

const shipTarget = ref<OrderListItem | null>(null);
const cancelTarget = ref<OrderListItem | null>(null);

const hasFilters = computed(() => Boolean(filters.order_no.trim() || filters.keyword.trim() || filters.status || filters.from || filters.to));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});

onMounted(() => {
  void loadList();
  void loadStats();
});

function todayDate(): string {
  return beijingTodayDateStr();
}

function applyQuickRange(days: number): void {
  const today = beijingTodayDateStr();
  filters.from = days <= 1 ? today : beijingDateOffset(-(days - 1));
  filters.to = today;
  applyFilters();
}

function listFromKey(): string {
  const params: Record<string, string> = {};
  for (const [k, v] of Object.entries(filters)) if (v) params[k] = String(v);
  if (page.value > 1) params.page = String(page.value);
  if (pageSize.value !== 20) params.page_size = String(pageSize.value);
  const qs = new URLSearchParams(params).toString();
  return `/admin/order${qs ? `?${qs}` : ''}`;
}

function syncListUrl(): void {
  navigate('/admin/order', {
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
    const res: OrderListResponse = await listAdminOrders({
      order_no: filters.order_no.trim() || undefined,
      keyword: filters.keyword.trim() || undefined,
      status: filters.status || undefined,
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
    loadError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '订单列表加载失败') : '订单列表加载失败';
  } finally {
    if (seq === loadSeq) loading.value = false;
  }
}

async function loadStats(): Promise<void> {
  try {
    const [today, paid, shipped, asPending] = await Promise.all([
      listAdminOrders({ from: todayDate(), page: 1, page_size: 1 }),
      listAdminOrders({ status: 'paid', page: 1, page_size: 1 }),
      listAdminOrders({ status: 'shipped', page: 1, page_size: 1 }),
      listAdminAfterSales({ status: 'pending', page: 1, page_size: 1 }),
    ]);
    stats.today = today.total;
    stats.paid = paid.total;
    stats.shipped = shipped.total;
    stats.afterSalePending = asPending.total;
  } catch {
    // 概览统计失败不阻断主列表展示
  } finally {
    statsLoaded.value = true;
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

function applyFilters(): void {
  page.value = 1;
  syncListUrl();
  void loadList();
}

function resetFilters(): void {
  filters.order_no = '';
  filters.keyword = '';
  filters.status = '';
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

function openDetail(item: OrderListItem): void {
  navigate('/admin/order/detail', { id: item.id, from: listFromKey() });
}

function openAfterSaleFor(item: OrderListItem): void {
  navigate('/admin/after-sale', { order_no: item.order_no });
}

function onDialogCompleted(label: string): void {
  showToast(label);
  void loadList();
  void loadStats();
}
</script>

<template>
  <section class="page" data-testid="order-list-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="order-refresh-btn" @click="loadList(); loadStats()">
          <Icon name="refresh" :size="14" />刷新
        </button>
    </Teleport>

    <div class="o-stat-grid">
      <div class="o-stat-card">
        <div class="o-stat-k">今日订单（北京时间）</div>
        <div class="o-stat-v num" data-testid="stat-today"><span v-if="!statsLoaded" class="skeleton o-stat-skeleton" data-testid="stat-today-loading"></span><template v-else>{{ stats.today ?? '—' }} <small>笔</small></template></div>
      </div>
      <button type="button" class="o-stat-card o-stat-btn" @click="filters.status = 'paid'; applyFilters()">
        <div class="o-stat-k">待发货</div>
        <div class="o-stat-v num o-stat-blue" data-testid="stat-paid"><span v-if="!statsLoaded" class="skeleton o-stat-skeleton" data-testid="stat-paid-loading"></span><template v-else>{{ stats.paid ?? '—' }} <small>笔</small></template></div>
      </button>
      <button type="button" class="o-stat-card o-stat-btn" @click="filters.status = 'shipped'; applyFilters()">
        <div class="o-stat-k">待收货</div>
        <div class="o-stat-v num"><span v-if="!statsLoaded" class="skeleton o-stat-skeleton"></span><template v-else>{{ stats.shipped ?? '—' }} <small>笔</small></template></div>
      </button>
      <button type="button" class="o-stat-card o-stat-btn" @click="navigate('/admin/after-sale', { status: 'pending' })">
        <div class="o-stat-k">售后待处理</div>
        <div class="o-stat-v num o-stat-amber" data-testid="stat-as-pending"><span v-if="!statsLoaded" class="skeleton o-stat-skeleton" data-testid="stat-as-pending-loading"></span><template v-else>{{ stats.afterSalePending ?? '—' }} <small>笔</small></template></div>
      </button>
    </div>

    <div class="card">
      <div class="card-body">
        <form class="o-filter-grid" data-testid="order-filter-form" @submit.prevent="applyFilters">
          <div class="field">
            <label>订单号</label>
            <input v-model="filters.order_no" class="input" placeholder="输入完整或部分订单号" data-testid="order-filter-no" />
          </div>
          <div class="field">
            <label>用户 / 手机号 / 收货人</label>
            <input v-model="filters.keyword" class="input" placeholder="手机号数字 / 收货人姓名" data-testid="order-filter-keyword" />
          </div>
          <div class="field">
            <label>订单状态</label>
            <select v-model="filters.status" class="select" data-testid="order-filter-status">
              <option value="">全部状态</option>
              <option v-for="opt in ORDER_STATUS_OPTIONS" :key="opt.value" :value="opt.value">{{ opt.label }}</option>
            </select>
          </div>
          <div class="field">
            <label>下单开始日期</label>
            <input v-model="filters.from" type="date" class="input num" data-testid="order-filter-from" />
          </div>
          <div class="field">
            <label>下单结束日期</label>
            <input v-model="filters.to" type="date" class="input num" data-testid="order-filter-to" />
          </div>
          <div class="o-filter-actions">
            <button type="submit" class="btn btn-primary" data-testid="order-filter-submit">查询</button>
            <button type="button" class="btn btn-secondary" data-testid="order-filter-reset" @click="resetFilters">重置</button>
          </div>
        </form>
        <div class="quick-range" style="margin-top:10px">
          <span class="hint">快捷日期（北京时间）：</span>
          <button type="button" data-testid="order-quick-today" @click="applyQuickRange(1)">今天</button>
          <button type="button" data-testid="order-quick-7d" @click="applyQuickRange(7)">近 7 天</button>
          <button type="button" data-testid="order-quick-30d" @click="applyQuickRange(30)">近 30 天</button>
        </div>
        <div class="quick-range" style="margin-top:8px" data-testid="order-range-banner">
          <span class="hint" v-if="hasDateRange">当前时间范围：{{ filters.from || '不限' }} 至 {{ filters.to || '不限' }}（北京时间）<template v-if="isDefaultRecent30"> · 默认展示近 30 天</template></span>
          <span class="hint" v-else>当前时间范围：全部时间</span>
          <button type="button" data-testid="order-view-all-time" @click="toggleAllTime">{{ hasDateRange ? '查看全部时间' : '只看近 30 天' }}</button>
        </div>
      </div>

      <div class="o-list-toolbar">
        <div class="o-list-count" data-testid="order-list-count">共 <b class="num">{{ total.toLocaleString('en-US') }}</b> 笔订单</div>
        <span class="hint">
          手机号脱敏展示<template v-if="!session.canOrderShip || !session.canOrderRefund"> · 无操作权限的按钮已置灰</template>
        </span>
      </div>

      <div v-if="loadError && items.length" class="o-error-bar" data-testid="order-refresh-error" @click="loadList">
        <Icon name="alert" :size="14" />刷新失败：{{ loadError }}（已保留当前列表，点击重试）
      </div>

      <div class="tbl-wrap">
        <table class="tbl order-table tbl-wide" style="min-width:1062px" data-testid="order-table">
          <thead>
            <tr>
              <th style="width:184px" class="sticky-col sticky-edge">订单号</th>
              <th style="width:152px">用户 / 收货人</th>
              <th style="width:204px">商品摘要</th>
              <th class="th-right" style="width:112px">实付</th>
              <th style="width:132px">状态</th>
              <th style="width:122px">下单时间</th>
              <th class="th-right sticky-right sticky-right-edge" style="width:156px">操作</th>
            </tr>
          </thead>
          <InventoryTableState
            v-if="tableMode !== 'success'"
            :mode="tableMode"
            :columns="7"
            :message="loadError"
            :has-filters="hasFilters"
            empty-text="暂无订单"
            empty-desc="还没有符合条件的订单；买家下单后会显示在这里，也可通过顶部日期或状态筛选查找历史订单。"
            @retry="loadList"
            @reset="resetFilters"
          />
          <tbody v-else data-testid="order-tbody">
            <tr v-for="item in items" :key="item.id" :data-order-id="item.id" data-testid="order-row">
              <td class="sticky-col sticky-edge">
                <button type="button" class="o-link-mono num" @click="openDetail(item)">{{ item.order_no }}</button>
                <div class="cell-sub">ID {{ item.id }}</div>
              </td>
              <td>
                <div class="cell-name" :title="item.address?.receiver || item.user?.nickname || `用户 ${item.user_id}`">{{ item.address?.receiver || item.user?.nickname || `用户 ${item.user_id}` }}</div>
                <div class="cell-sub num">{{ snapshotPhone(item.address) }}<span v-if="item.user"> · {{ item.user.user_no }}</span></div>
              </td>
              <td>
                <div class="cell-name" :title="item.items[0]?.product_name || '—'">{{ item.items[0]?.product_name || '—' }}<span v-if="item.items.length > 1"> 等 {{ item.item_count }} 种</span></div>
                <div class="cell-sub">{{ item.items[0]?.sku_spec || '' }} · 共 {{ item.total_qty }} 件</div>
              </td>
              <td class="td-right">
                <div class="num o-amount">{{ formatCents(item.pay_amount) }}</div>
                <div v-if="item.refunded_amount > 0" class="cell-sub num">已退 {{ formatCents(item.refunded_amount) }}</div>
                <div v-else-if="item.discount_amount > 0" class="cell-sub num">优惠 {{ formatCents(item.discount_amount) }}</div>
              </td>
              <td>
                <div class="o-chip-stack">
                  <span class="chip" :class="orderStatusChip(item.status)">{{ orderStatusLabel(item.status) }}</span>
                  <span v-if="item.has_after_sale" class="tag" data-testid="has-after-sale-tag">有售后</span>
                </div>
                <div v-if="item.status === 'cancelled'" class="cell-sub">{{ closeReasonLabel(item.close_reason) }}</div>
              </td>
              <td class="num" style="font-size:12px;color:var(--text-3)" :title="formatFullTime(item.created_at)">{{ formatBeijingDateTime(item.created_at) }}</td>
              <td class="td-right sticky-right sticky-right-edge">
                <div class="row-actions" style="justify-content:flex-end">
                  <button type="button" class="btn-link" :data-testid="`order-detail-link-${item.id}`" @click="openDetail(item)">详情</button>
                  <button v-if="canShipOrder(item.status)" type="button" class="btn-link" :disabled="!session.canOrderShip" :title="session.canOrderShip ? '' : '无操作权限'" data-testid="row-ship-btn" @click="shipTarget = item">发货</button>
                  <button v-if="canAdminCancelOrder(item.status)" type="button" class="btn-link danger" :disabled="!session.canOrderRefund" :title="session.canOrderRefund ? '' : '无操作权限'" data-testid="row-cancel-btn" @click="cancelTarget = item">取消</button>
                  <button v-if="item.has_after_sale" type="button" class="btn-link" @click="openAfterSaleFor(item)">售后</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <InventoryPager :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="onPageChange" />
    </div>

    <ShipOrderDialog
      :open="Boolean(shipTarget)"
      :order="shipTarget"
      @close="shipTarget = null"
      @refresh="loadList()"
      @completed="(d) => onDialogCompleted(`订单 ${d.order_no} 已发货`)"
    />
    <CancelOrderDialog
      :open="Boolean(cancelTarget)"
      :order="cancelTarget"
      @close="cancelTarget = null"
      @refresh="loadList()"
      @completed="(d) => onDialogCompleted(`订单 ${d.order_no} 已取消`)"
    />
  </section>
</template>

<style scoped>
.o-stat-skeleton { display: inline-block; width: 56px; height: 22px; vertical-align: middle; border-radius: 6px; }
</style>
