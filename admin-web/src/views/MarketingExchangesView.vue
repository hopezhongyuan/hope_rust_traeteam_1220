<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import { marketingApi, type ExchangeOrderItem } from '../api/marketing';
import { navigate, route } from '../router';
import { formatFullTime, formatBeijingDateTime } from '../utils/format';
import { formatMoney, formatPoints, marketingErrorMessage, marketingStatusChipClass, marketingStatusLabel, parseNonNegativeInt } from '../utils/marketing';
import { exchangeRecordCouponName, exchangeRecordStockSource, isCouponExchangeRecord } from '../utils/exchangeGoods';

const filters = reactive({
  status: String(route.query.status || ''),
  userId: String(route.query.user_id || ''),
  goodsId: String(route.query.goods_id || ''),
});
const page = ref(Math.max(1, Number(route.query.page) || 1));
const pageSize = ref([10, 20, 50].includes(Number(route.query.page_size)) ? Number(route.query.page_size) : 20);
const items = ref<ExchangeOrderItem[]>([]);
const total = ref(0);
const loading = ref(true);
const loadError = ref('');
const detailItem = ref<ExchangeOrderItem | null>(null);

const hasFilters = computed(() => Boolean(filters.status || filters.userId || filters.goodsId));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});

onMounted(() => void loadList());

async function loadList() {
  loading.value = true;
  loadError.value = '';
  try {
    const uid = filters.userId.trim() ? parseNonNegativeInt(filters.userId.trim()) : undefined;
    const gid = filters.goodsId.trim() ? parseNonNegativeInt(filters.goodsId.trim()) : undefined;
    if (filters.userId.trim() && uid === null) { loadError.value = '用户 ID 须为正整数'; loading.value = false; return; }
    if (filters.goodsId.trim() && gid === null) { loadError.value = '兑换商品 ID 须为正整数'; loading.value = false; return; }
    const res = await marketingApi.exchanges({ status: filters.status, user_id: uid || undefined, goods_id: gid || undefined, page: page.value, page_size: pageSize.value });
    items.value = res.items;
    total.value = res.total;
    navigate('/admin/marketing/exchanges', { status: filters.status, user_id: filters.userId.trim(), goods_id: filters.goodsId.trim(), page: page.value, page_size: pageSize.value }, { replace: true });
  } catch (err) {
    loadError.value = marketingErrorMessage(err, '兑换记录加载失败');
  } finally {
    loading.value = false;
  }
}

function applyFilters() { page.value = 1; void loadList(); }
function resetFilters() { Object.assign(filters, { status: '', userId: '', goodsId: '' }); applyFilters(); }
function changePage(p: number, size: number) { page.value = p; pageSize.value = size; void loadList(); }
</script>

<template>
  <section class="page" data-testid="marketing-exchanges-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="exchanges-refresh-btn" @click="loadList">
        刷新
      </button>
    </Teleport>
<div class="card" style="margin-top:16px">
      <div class="card-body mkt-filter-bar">
        <select v-model="filters.status" class="select" style="width:140px" data-testid="exchange-status-filter"><option value="">全部状态</option><option value="completed">已完成</option><option value="failed">失败</option></select>
        <input v-model="filters.userId" class="input num" style="width:160px" placeholder="用户 ID" data-testid="exchange-user-filter" @keyup.enter="applyFilters" />
        <input v-model="filters.goodsId" class="input num" style="width:170px" placeholder="兑换商品 ID" @keyup.enter="applyFilters" />
        <button type="button" class="btn btn-primary" @click="applyFilters">查询</button>
        <button type="button" class="btn btn-secondary" @click="resetFilters">重置</button>
      </div>
      <div v-if="loadError && items.length" class="mkt-warn-box">刷新失败：{{ loadError }} <button class="btn-link" @click="loadList">重试</button></div>
      <div class="tbl-wrap">
        <table class="tbl tbl-wide" style="min-width:1078px" data-testid="exchanges-table">
          <thead><tr><th style="width:172px" class="sticky-col sticky-edge">兑换单号</th><th style="width:140px">用户</th><th style="width:180px">兑换内容</th><th style="width:84px">积分</th><th style="width:180px">券 / 实例</th><th style="width:96px">状态</th><th style="width:112px">时间</th><th style="width:114px" class="th-right sticky-right sticky-right-edge">详情</th></tr></thead>
          <InventoryTableState v-if="tableMode !== 'success'" :mode="tableMode" :columns="8" :message="loadError" :has-filters="hasFilters" empty-text="暂无兑换记录" empty-desc="用户在积分商城提交兑换后会显示在这里，可调整筛选条件或稍后刷新。" @retry="loadList" @reset="resetFilters" />
          <tbody v-else>
            <tr v-for="item in items" :key="item.id" :data-exchange-no="item.exchange_no">
              <td class="num sticky-col sticky-edge"><b>{{ item.exchange_no }}</b></td>
              <td><div class="cell-ellipsis" :title="item.nickname || '—'">{{ item.nickname || '—' }}</div><div class="hint num">{{ item.user_no || `#${item.user_id}` }}</div></td>
              <td><div class="cell-ellipsis" :title="item.goods_name">{{ item.goods_name }}</div><div class="hint">{{ isCouponExchangeRecord(item) ? '优惠券 · 券模板发放' : `实物 · #${item.goods_id}` }}</div></td>
              <td class="num">{{ formatPoints(item.points) }}</td>
              <td>
                <template v-if="isCouponExchangeRecord(item)">
                  <div class="cell-ellipsis" :title="exchangeRecordCouponName(item)">{{ exchangeRecordCouponName(item) }}</div>
                  <div class="hint cell-ellipsis">{{ exchangeRecordStockSource(item) }}</div>
                </template>
                <div v-else class="cell-ellipsis" :title="item.coupon ? `${item.coupon.name}（#${item.coupon.instance_id}）` : '—'">{{ item.coupon ? `${item.coupon.name}（#${item.coupon.instance_id}）` : '—' }}</div>
              </td>
              <td><span class="chip" :class="marketingStatusChipClass(item.status)">{{ marketingStatusLabel(item.status) }}</span></td>
              <td class="num muted">{{ formatBeijingDateTime(item.created_at) }}</td>
              <td class="td-right sticky-right sticky-right-edge"><button type="button" class="btn-link" :data-testid="`exchange-detail-${item.id}`" @click="detailItem = item">查看详情</button></td>
            </tr>
          </tbody>
        </table>
      </div>
      <InventoryPager :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="changePage" />
    </div>

    <div v-if="detailItem" class="modal-mask" data-testid="exchange-detail-modal" @click.self="detailItem = null">
      <div v-focus-trap="() => (detailItem = null)" class="dialog" role="dialog" aria-modal="true" aria-labelledby="exchange-detail-title">
        <div class="dialog-head"><div><div id="exchange-detail-title" class="dialog-title">兑换单详情</div><div class="dialog-sub num">{{ detailItem.exchange_no }}</div></div><button type="button" class="dialog-close" aria-label="关闭" @click="detailItem = null">×</button></div>
        <div class="dialog-body">
          <div class="mkt-kv"><span>用户</span><span>{{ detailItem.nickname }}（{{ detailItem.user_no || detailItem.user_id }}）</span></div>
          <div class="mkt-kv"><span>兑换内容</span><span>{{ detailItem.goods_name }}</span></div>
          <div class="mkt-kv"><span>库存口径</span><span data-testid="exchange-detail-stock-source">{{ exchangeRecordStockSource(detailItem) }}</span></div>
          <div class="mkt-kv"><span>消耗积分</span><b class="num">{{ formatPoints(detailItem.points) }} 积分</b></div>
          <div class="mkt-kv"><span>状态</span><span class="chip" :class="marketingStatusChipClass(detailItem.status)">{{ marketingStatusLabel(detailItem.status) }}</span></div>
          <div class="mkt-kv"><span>提交时间</span><span class="num">{{ formatFullTime(detailItem.created_at) }}</span></div>
          <template v-if="detailItem.coupon">
            <div class="mkt-divider"></div>
            <div class="mkt-kv"><span>券实例</span><span>#{{ detailItem.coupon.instance_id }} · {{ detailItem.coupon.name }}</span></div>
            <div class="mkt-kv"><span>面额 / 门槛</span><span class="num">{{ formatMoney(detailItem.coupon.amount) }} / 满 {{ formatMoney(detailItem.coupon.threshold) }}</span></div>
            <div class="mkt-kv"><span>有效期至</span><span class="num">{{ formatFullTime(detailItem.coupon.valid_to) }}</span></div>
          </template>
          <div class="mkt-note-bar">兑换单提交后不可撤销。</div>
        </div>
        <div class="dialog-foot"><button type="button" class="btn btn-secondary" @click="detailItem = null">关闭</button></div>
      </div>
    </div>
  </section>
</template>
