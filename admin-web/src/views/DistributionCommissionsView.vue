<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import Icon from '../components/Icon.vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import {
  listCommissions,
  listSettlements,
  type AdminCommissionItem,
  type CommissionListSummary,
  type SettlementItem,
} from '../api/distribution';
import { listAdminOrders } from '../api/orders';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatCents, formatBeijingDateTime } from '../utils/format';
import {
  COMMISSION_STATUS_OPTIONS,
  commissionStatusChip,
  commissionStatusLabel,
  distributionErrorMessage,
  formatBpsPercent,
  levelLabel,
} from '../utils/distribution';

const tab = ref<'ledger' | 'settlements'>(route.query.tab === 'settlements' ? 'settlements' : 'ledger');
const filters = reactive({
  keyword: String(route.query.keyword || ''),
  status: String(route.query.status || ''),
  level: String(route.query.level || ''),
  order_no: String(route.query.order_no || ''),
  distributor_id: String(route.query.distributor_id || ''),
  from: String(route.query.from || ''),
  to: String(route.query.to || ''),
});
const sFilters = reactive({
  distributor_id: String(route.query.distributor_id || ''),
  period: String(route.query.period || ''),
  from: String(route.query.from || ''),
  to: String(route.query.to || ''),
});

const page = ref(Math.max(1, Number(route.query.page) || 1));
const pageSize = ref([10, 20, 50].includes(Number(route.query.page_size)) ? Number(route.query.page_size) : 20);
const items = ref<AdminCommissionItem[]>([]);
const total = ref(0);
const summary = ref<CommissionListSummary>({
  pending_count: 0,
  pending_amount: 0,
  settled_count: 0,
  settled_amount: 0,
  reversed_amount: 0,
  offset_count: 0,
  offset_amount: 0,
});

const sItems = ref<SettlementItem[]>([]);
const sTotal = ref(0);
const loading = ref(true);
const loadError = ref('');
const jumpingOrder = ref('');

const hasFilters = computed(() => Boolean(filters.keyword.trim() || filters.status || filters.level || filters.order_no || filters.distributor_id || filters.from || filters.to));
const sHasFilters = computed(() => Boolean(sFilters.distributor_id || sFilters.period || sFilters.from || sFilters.to));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});
const sTableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !sItems.value.length) return 'loading';
  if (!sItems.value.length && loadError.value) return 'error';
  if (!sItems.value.length) return 'empty';
  return 'success';
});

onMounted(() => {
  void loadCurrent();
});

async function loadCurrent(): Promise<void> {
  if (tab.value === 'ledger') await loadList();
  else await loadSettlements();
}

function syncUrl(): void {
  const params: Record<string, string | number | undefined> = { tab: tab.value === 'settlements' ? 'settlements' : undefined };
  if (tab.value === 'ledger') {
    for (const [k, v] of Object.entries(filters)) if (v) params[k] = v;
  } else {
    for (const [k, v] of Object.entries(sFilters)) if (v) params[k] = v;
  }
  if (page.value > 1) params.page = page.value;
  if (pageSize.value !== 20) params.page_size = pageSize.value;
  navigate('/admin/distribution/commissions', params, { replace: true });
}

function switchTab(next: 'ledger' | 'settlements'): void {
  if (tab.value === next) return;
  tab.value = next;
  page.value = 1;
  items.value = [];
  sItems.value = [];
  loadError.value = '';
  syncUrl();
  void loadCurrent();
}

let loadSeq = 0;
async function loadList(): Promise<void> {
  const seq = ++loadSeq;
  loading.value = true;
  loadError.value = '';
  try {
    const res = await listCommissions({
      keyword: filters.keyword.trim() || undefined,
      status: filters.status || undefined,
      level: filters.level ? Number(filters.level) : undefined,
      order_no: filters.order_no.trim() || undefined,
      distributor_id: filters.distributor_id ? Number(filters.distributor_id) : undefined,
      from: filters.from || undefined,
      to: filters.to || undefined,
      page: page.value,
      page_size: pageSize.value,
    });
    if (seq !== loadSeq) return;
    items.value = res.items;
    total.value = res.total;
    summary.value = res.summary;
    if (!res.items.length && res.total > 0 && page.value > 1) {
      page.value = Math.max(1, Math.ceil(res.total / pageSize.value));
      syncUrl();
      await loadList();
    }
  } catch (err) {
    if (seq !== loadSeq) return;
    loadError.value = distributionErrorMessage(err);
  } finally {
    if (seq === loadSeq) loading.value = false;
  }
}

async function loadSettlements(): Promise<void> {
  const seq = ++loadSeq;
  loading.value = true;
  loadError.value = '';
  try {
    const res = await listSettlements({
      distributor_id: sFilters.distributor_id ? Number(sFilters.distributor_id) : undefined,
      period: sFilters.period.trim() || undefined,
      from: sFilters.from || undefined,
      to: sFilters.to || undefined,
      page: page.value,
      page_size: pageSize.value,
    });
    if (seq !== loadSeq) return;
    sItems.value = res.items;
    sTotal.value = res.total;
    if (!res.items.length && res.total > 0 && page.value > 1) {
      page.value = Math.max(1, Math.ceil(res.total / pageSize.value));
      syncUrl();
      await loadSettlements();
    }
  } catch (err) {
    if (seq !== loadSeq) return;
    loadError.value = distributionErrorMessage(err);
  } finally {
    if (seq === loadSeq) loading.value = false;
  }
}

function applyFilters(): void {
  page.value = 1;
  syncUrl();
  void loadCurrent();
}

function resetFilters(): void {
  filters.keyword = '';
  filters.status = '';
  filters.level = '';
  filters.order_no = '';
  filters.distributor_id = '';
  filters.from = '';
  filters.to = '';
  sFilters.distributor_id = '';
  sFilters.period = '';
  sFilters.from = '';
  sFilters.to = '';
  page.value = 1;
  syncUrl();
  void loadCurrent();
}

function applyOffsetCard(): void {
  filters.status = 'offset';
  applyFilters();
  showToast('已筛选「待抵扣」佣金流水：退款回冲后待抵扣的金额，将在后续佣金入账时优先抵扣');
}

function clearDistributorFilter(): void {
  filters.distributor_id = '';
  page.value = 1;
  syncUrl();
  void loadCurrent();
}

function onPageChange(nextPage: number, nextSize: number): void {
  page.value = nextPage;
  pageSize.value = nextSize;
  syncUrl();
  void loadCurrent();
}

function openDistributor(id: number): void {
  navigate('/admin/distribution/detail', { id });
}

async function openOrder(item: AdminCommissionItem): Promise<void> {
  if (!session.canOrderRead || jumpingOrder.value) return;
  jumpingOrder.value = item.order_no;
  try {
    const res = await listAdminOrders({ order_no: item.order_no, page: 1, page_size: 5 });
    const found = res.items.find((o) => o.order_no === item.order_no) || res.items[0];
    if (found) navigate('/admin/order/detail', { id: found.id, from: '/admin/distribution/commissions' });
    else showToast(`未找到订单 ${item.order_no}，可能已归档或无访问权限`);
  } catch (err) {
    showToast(distributionErrorMessage(err));
  } finally {
    jumpingOrder.value = '';
  }
}
</script>

<template>
  <section class="page" data-testid="dist-commissions-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="commissions-refresh-btn" @click="loadCurrent">
          <Icon name="refresh" :size="14" />刷新
        </button>
    </Teleport>

    <div style="display:flex;align-items:center;justify-content:space-between;margin-bottom:16px">
      <div class="d-tabs" role="tablist">
        <button type="button" class="d-tab" :class="{ 'is-active': tab === 'ledger' }" data-testid="commissions-tab-ledger" @click="switchTab('ledger')">佣金流水明细</button>
        <button type="button" class="d-tab" :class="{ 'is-active': tab === 'settlements' }" data-testid="commissions-tab-settlements" @click="switchTab('settlements')">T+7 结算批次</button>
      </div>
      <span class="hint">T+7 结算：订单完成满 7 天后进入可结算（按北京时间自然日计算）</span>
    </div>

    <template v-if="tab === 'ledger'">
      <div class="d-stat-grid">
        <div class="d-stat-card">
          <div class="d-stat-k">当前筛选 · 待结算</div>
          <div class="d-stat-v num" style="font-size:22px;color:var(--amber)" data-testid="commission-sum-pending">{{ formatCents(summary.pending_amount) }}</div>
          <div class="d-stat-sub num">{{ summary.pending_count }} 笔 · 净额（扣已回冲部分）</div>
        </div>
        <div class="d-stat-card">
          <div class="d-stat-k">当前筛选 · 已入账</div>
          <div class="d-stat-v num" style="font-size:22px;color:var(--green)" data-testid="commission-sum-settled">{{ formatCents(summary.settled_amount) }}</div>
          <div class="d-stat-sub num">{{ summary.settled_count }} 笔 · 余额已入账</div>
        </div>
        <div class="d-stat-card">
          <div class="d-stat-k">当前筛选 · 已回冲相关</div>
          <div class="d-stat-v num" style="font-size:22px;color:var(--red)" data-testid="commission-sum-reversed">{{ formatCents(summary.reversed_amount) }}</div>
          <div class="d-stat-sub">已回冲金额与待抵扣合计</div>
        </div>
        <button
          type="button"
          class="d-stat-card"
          title="点击筛选待抵扣佣金流水；退款回冲后待抵扣的金额将在后续佣金入账时优先抵扣"
          data-testid="commission-offset-card"
          @click="applyOffsetCard"
        >
          <div class="d-stat-k">当前筛选 · 待抵扣</div>
          <div class="d-stat-v num" style="font-size:22px">{{ formatCents(summary.offset_amount) }}</div>
          <div class="d-stat-sub num">{{ summary.offset_count }} 笔 · 后续佣金优先抵扣 · 点击查看明细</div>
        </button>
      </div>

      <div class="card">
        <div class="card-body">
          <form class="d-filter-grid-5" data-testid="commissions-filter-form" @submit.prevent="applyFilters">
            <div class="field">
              <label>订单号 / 分销员昵称 / 推广码 / ID</label>
              <input v-model="filters.keyword" class="input" placeholder="模糊搜索，完整手机号另支持精确" data-testid="commissions-filter-keyword" />
            </div>
            <div class="field">
              <label>状态</label>
              <select v-model="filters.status" class="select" data-testid="commissions-filter-status">
                <option value="">全部状态</option>
                <option v-for="o in COMMISSION_STATUS_OPTIONS" :key="o.value" :value="o.value">{{ o.label }}</option>
              </select>
            </div>
            <div class="field">
              <label>层级</label>
              <select v-model="filters.level" class="select" data-testid="commissions-filter-level">
                <option value="">全部层级</option>
                <option value="1">一级</option>
                <option value="2">二级</option>
              </select>
            </div>
            <div class="field">
              <label>创建日期（起 / 止）</label>
              <div style="display:flex;align-items:center;gap:6px">
                <input v-model="filters.from" type="date" class="input num" data-testid="commissions-filter-from" />
                <span class="hint">至</span>
                <input v-model="filters.to" type="date" class="input num" data-testid="commissions-filter-to" />
              </div>
            </div>
            <div class="d-filter-actions">
              <button type="submit" class="btn btn-primary" data-testid="commissions-filter-submit">查询</button>
              <button type="button" class="btn btn-secondary" data-testid="commissions-filter-reset" @click="resetFilters">重置</button>
            </div>
          </form>
          <div v-if="filters.distributor_id || filters.order_no" style="display:flex;gap:8px;margin-top:10px;align-items:center" data-testid="commissions-extra-filters">
            <span v-if="filters.distributor_id" class="chip chip-blue">分销员 ID：{{ filters.distributor_id }}<button type="button" class="btn-link" style="margin-left:4px" @click="clearDistributorFilter">移除</button></span>
            <span v-if="filters.order_no" class="chip chip-gray">订单号：{{ filters.order_no }}</span>
          </div>
        </div>

        <div class="d-toolbar" style="border-top:1px solid var(--line)">
          <span style="font-size:12px;color:var(--text-2)" data-testid="commissions-list-count">共 <b class="num">{{ total }}</b> 条佣金流水</span>
          <span class="hint">同一订单两级佣金各记一条，不会重复入账</span>
        </div>

        <div v-if="loadError && items.length" class="d-error-bar" data-testid="commissions-refresh-error" @click="loadList">
          <span>刷新失败：{{ loadError }}（已保留当前列表）</span>
          <button type="button" class="btn-link" @click.stop="loadList">重试</button>
        </div>

        <div class="tbl-wrap">
          <table class="tbl" data-testid="commissions-table">
            <thead>
              <tr>
                <th style="width:185px">时间 / 订单号</th>
                <th style="width:145px">分销员</th>
                <th style="width:55px">层级</th>
                <th class="th-right" style="width:95px">基数</th>
                <th style="width:65px">比例</th>
                <th class="th-right" style="width:95px">佣金</th>
                <th style="width:85px">状态</th>
                <th>说明</th>
                <th class="th-right" style="width:90px">操作</th>
              </tr>
            </thead>
            <InventoryTableState
              v-if="tableMode !== 'success'"
              :mode="tableMode"
              :columns="9"
              :message="loadError"
              :has-filters="hasFilters"
              empty-text="暂无佣金流水"
              empty-desc="订单支付并产生佣金后会显示在这里；结算成功后可在“结算批次”查看。"
              @retry="loadList"
              @reset="resetFilters"
            />
            <tbody v-else>
              <tr v-for="item in items" :key="item.id" :data-ledger-id="item.id" data-testid="commission-row">
                <td>
                  <div class="num" style="font-size:12px">{{ formatBeijingDateTime(item.created_at) }}</div>
                  <div class="cell-sub num">{{ item.order_no }}</div>
                </td>
                <td>
                  <button type="button" class="btn-link" @click="openDistributor(item.distributor_id)">{{ item.distributor_name || `分销员 #${item.distributor_id}` }}</button>
                  <div class="cell-sub num">#{{ item.distributor_id }}</div>
                </td>
                <td>{{ levelLabel(item.level) }}</td>
                <td class="td-right num">{{ formatCents(item.base_amount) }}</td>
                <td class="num">{{ formatBpsPercent(item.rate_bps) }}</td>
                <td class="td-right num" style="font-weight:600">{{ formatCents(item.amount) }}</td>
                <td><span class="chip" :class="commissionStatusChip(item.status)" data-testid="commission-status-chip">{{ commissionStatusLabel(item.status) }}</span></td>
                <td style="font-size:12px;color:var(--text-2)">
                  {{ item.note }}
                  <div v-if="item.pending_offset > 0" class="cell-sub num">待抵扣 {{ formatCents(item.pending_offset) }}</div>
                  <div v-else-if="item.reversed_amount > 0" class="cell-sub num">已回冲 {{ formatCents(item.reversed_amount) }}</div>
                </td>
                <td class="td-right">
                  <button
                    v-if="session.canOrderRead"
                    type="button"
                    class="btn-link"
                    :data-testid="`commission-order-btn-${item.id}`"
                    :disabled="jumpingOrder === item.order_no"
                    @click="openOrder(item)"
                  >
订单
</button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>

        <InventoryPager :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="onPageChange" />
      </div>
    </template>

    <template v-else>
      <div class="card">
        <div class="card-body">
          <form class="d-filter-grid" data-testid="settlements-filter-form" @submit.prevent="applyFilters">
            <div class="field">
              <label>分销员 ID</label>
              <input v-model="sFilters.distributor_id" class="input num" placeholder="按分销员 ID 精确筛选" data-testid="settlements-filter-distributor" />
            </div>
            <div class="field">
              <label>结算周期（YYYY-MM-DD）</label>
              <input v-model="sFilters.period" class="input num" placeholder="如 2026-12-18" data-testid="settlements-filter-period" />
            </div>
            <div class="field">
              <label>入账日期（起 / 止）</label>
              <div style="display:flex;align-items:center;gap:6px">
                <input v-model="sFilters.from" type="date" class="input num" data-testid="settlements-filter-from" />
                <span class="hint">至</span>
                <input v-model="sFilters.to" type="date" class="input num" data-testid="settlements-filter-to" />
              </div>
            </div>
            <div class="d-filter-actions">
              <button type="submit" class="btn btn-primary" data-testid="settlements-filter-submit">查询</button>
              <button type="button" class="btn btn-secondary" data-testid="settlements-filter-reset" @click="resetFilters">重置</button>
            </div>
          </form>
        </div>

        <div v-if="loadError && sItems.length" class="d-error-bar" data-testid="settlements-refresh-error" @click="loadSettlements">
          <span>刷新失败：{{ loadError }}（已保留当前列表）</span>
          <button type="button" class="btn-link" @click.stop="loadSettlements">重试</button>
        </div>

        <div class="tbl-wrap">
          <table class="tbl" data-testid="settlements-table">
            <thead>
              <tr><th style="width:150px">批次 ID</th><th style="width:160px">结算周期</th><th>分销员</th><th class="th-right" style="width:150px">入账金额</th><th style="width:110px">状态</th><th style="width:180px">入账时间</th></tr>
            </thead>
            <InventoryTableState
              v-if="sTableMode !== 'success'"
              :mode="sTableMode"
              :columns="6"
              :message="loadError"
              :has-filters="sHasFilters"
              empty-text="暂无结算批次"
              empty-desc="订单完成满 7 天后，每日 02:00 自动生成结算批次，成功后会显示在这里。"
              @retry="loadSettlements"
              @reset="resetFilters"
            />
            <tbody v-else>
              <tr v-for="s in sItems" :key="s.id" data-testid="settlement-row">
                <td class="num">#{{ s.id }}</td>
                <td class="num">{{ s.period }}</td>
                <td><button type="button" class="btn-link" @click="openDistributor(s.distributor_id)">{{ s.distributor_name || `分销员 #${s.distributor_id}` }}</button></td>
                <td class="td-right num" style="font-weight:600">{{ formatCents(s.amount) }}</td>
                <td><span class="chip chip-green">已结算</span></td>
                <td class="num" style="font-size:12px">{{ formatBeijingDateTime(s.settled_at) }}</td>
              </tr>
            </tbody>
          </table>
        </div>
        <InventoryPager :total="sTotal" :page="page" :page-size="pageSize" :loading="loading" @change="onPageChange" />
      </div>
    </template>
  </section>
</template>
