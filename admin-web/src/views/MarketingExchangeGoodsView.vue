<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import MarketingSubNav from '../components/marketing/MarketingSubNav.vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import { marketingApi, type CouponTemplateItem, type ExchangeGoodsItem } from '../api/marketing';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatShortTime } from '../utils/format';
import { formatPoints, marketingErrorMessage, marketingStatusChipClass, marketingStatusLabel, parseNonNegativeInt, parsePositiveInt } from '../utils/marketing';

const filters = reactive({
  keyword: String(route.query.keyword || ''),
  type: String(route.query.type || ''),
  status: String(route.query.status || ''),
});
const page = ref(Math.max(1, Number(route.query.page) || 1));
const pageSize = ref([10, 20, 50].includes(Number(route.query.page_size)) ? Number(route.query.page_size) : 20);
const items = ref<ExchangeGoodsItem[]>([]);
const total = ref(0);
const loading = ref(true);
const loadError = ref('');
const couponOptions = ref<CouponTemplateItem[]>([]);

const editOpen = ref(false);
const editItem = ref<ExchangeGoodsItem | null>(null);
const saving = ref(false);
const saveError = ref('');
const form = reactive({ name: '', type: 'coupon', points: '', stock: '0', couponTemplateId: '', status: 'enabled' });

const hasFilters = computed(() => Boolean(filters.keyword.trim() || filters.type || filters.status));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});

onMounted(() => {
  void loadList();
  void loadCoupons();
});

async function loadCoupons() {
  try {
    couponOptions.value = (await marketingApi.coupons({ page: 1, page_size: 100 })).items;
  } catch { couponOptions.value = []; }
}

function syncQuery() {
  navigate('/admin/marketing/exchange-goods', { keyword: filters.keyword.trim(), type: filters.type, status: filters.status, page: page.value, page_size: pageSize.value }, { replace: true });
}

async function loadList() {
  loading.value = true;
  loadError.value = '';
  try {
    const res = await marketingApi.exchangeGoods({ keyword: filters.keyword.trim(), type: filters.type, status: filters.status, page: page.value, page_size: pageSize.value });
    items.value = res.items;
    total.value = res.total;
    syncQuery();
  } catch (err) {
    loadError.value = marketingErrorMessage(err, '兑换商品加载失败');
  } finally {
    loading.value = false;
  }
}

function applyFilters() { page.value = 1; void loadList(); }
function resetFilters() { Object.assign(filters, { keyword: '', type: '', status: '' }); applyFilters(); }
function changePage(p: number, size: number) { page.value = p; pageSize.value = size; void loadList(); }

function openCreate() {
  editItem.value = null;
  Object.assign(form, { name: '', type: 'coupon', points: '100', stock: '10', couponTemplateId: couponOptions.value[0] ? String(couponOptions.value[0].id) : '', status: 'enabled' });
  saveError.value = '';
  editOpen.value = true;
}

function openEdit(item: ExchangeGoodsItem) {
  editItem.value = item;
  Object.assign(form, { name: item.name, type: item.type, points: String(item.points), stock: String(item.stock), couponTemplateId: item.coupon_template_id ? String(item.coupon_template_id) : '', status: item.status });
  saveError.value = '';
  editOpen.value = true;
}

async function save() {
  if (saving.value) return;
  saveError.value = '';
  const points = parsePositiveInt(form.points);
  const stock = parseNonNegativeInt(form.stock);
  if (!form.name.trim() || form.name.trim().length > 60) { saveError.value = '名称必填且不超过 60 字'; return; }
  if (!points) { saveError.value = '积分价须为大于 0 的整数'; return; }
  if (stock === null) { saveError.value = '库存须为非负整数'; return; }
  const couponId = parsePositiveInt(form.couponTemplateId);
  if (form.type === 'coupon' && !couponId) { saveError.value = '券类兑换商品必须选择关联券模板'; return; }
  saving.value = true;
  try {
    if (editItem.value) {
      await marketingApi.updateExchangeGoods(editItem.value.id, { name: form.name.trim(), points, stock, status: form.status });
    } else {
      await marketingApi.createExchangeGoods({ name: form.name.trim(), type: form.type, points, stock, coupon_template_id: form.type === 'coupon' ? couponId : null, status: form.status });
    }
    editOpen.value = false;
    showToast(editItem.value ? '兑换商品已更新' : '兑换商品已创建');
    await loadList();
  } catch (err) {
    saveError.value = marketingErrorMessage(err, '保存兑换商品失败');
  } finally { saving.value = false; }
}
</script>

<template>
  <section class="page" data-testid="marketing-exchange-goods-page">
    <div class="page-head">
      <div><h2 class="page-title">兑换商品</h2><p class="page-sub">支持实物与优惠券；库存为积分商城自管库存（不占 01/08 库存），扣库存与扣积分同事务。</p></div>
      <div class="page-actions"><button v-if="session.canMarketingConfig" type="button" class="btn btn-primary" data-testid="exchange-goods-create-btn" @click="openCreate">新建兑换商品</button></div>
    </div>
    <MarketingSubNav />

    <div class="card" style="margin-top:16px">
      <div class="card-body mkt-filter-bar">
        <input v-model="filters.keyword" class="input" placeholder="搜索兑换商品名称" style="width:240px" data-testid="exchange-goods-keyword" @keyup.enter="applyFilters" />
        <select v-model="filters.type" class="select" style="width:140px" data-testid="exchange-goods-type"><option value="">全部类型</option><option value="coupon">优惠券</option><option value="goods">实物商品</option></select>
        <select v-model="filters.status" class="select" style="width:140px"><option value="">全部状态</option><option value="enabled">启用</option><option value="disabled">停用</option></select>
        <button type="button" class="btn btn-primary" @click="applyFilters">查询</button>
        <button type="button" class="btn btn-secondary" @click="resetFilters">重置</button>
      </div>
      <div v-if="loadError && items.length" class="mkt-warn-box">刷新失败：{{ loadError }} <button class="btn-link" @click="loadList">重试</button></div>
      <div class="tbl-wrap">
        <table class="tbl" data-testid="exchange-goods-table">
          <thead><tr><th>名称 / 类型</th><th>关联券模板</th><th>积分价</th><th>库存</th><th>可兑换</th><th>状态</th><th>更新时间</th><th class="th-right">操作</th></tr></thead>
          <InventoryTableState v-if="tableMode !== 'success'" :mode="tableMode" :columns="8" :message="loadError" :has-filters="hasFilters" empty-text="暂无兑换商品" @retry="loadList" @reset="resetFilters" />
          <tbody v-else>
            <tr v-for="item in items" :key="item.id" :data-goods-id="item.id" :data-testid="`exchange-goods-row-${item.id}`">
              <td><b>{{ item.name }}</b><div class="hint">{{ item.type === 'coupon' ? '优惠券（即时发券）' : '实物兑换商品' }}</div></td>
              <td>{{ item.coupon_template_name || (item.coupon_template_id ? `#${item.coupon_template_id}` : '—') }}</td>
              <td class="num">{{ formatPoints(item.points) }} 分</td>
              <td class="num">{{ formatPoints(item.stock) }}</td>
              <td>{{ item.exchangeable ? '可兑换' : item.stock <= 0 ? '库存不足' : '不可兑换' }}</td>
              <td><span class="chip" :class="marketingStatusChipClass(item.status)">{{ marketingStatusLabel(item.status) }}</span></td>
              <td class="num muted">{{ formatShortTime(item.updated_at) }}</td>
              <td class="td-right"><button v-if="session.canMarketingConfig" class="btn-link" type="button" :data-testid="`exchange-goods-edit-${item.id}`" @click="openEdit(item)">编辑 / 上下架</button><span v-else class="hint">只读</span></td>
            </tr>
          </tbody>
        </table>
      </div>
      <InventoryPager :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="changePage" />
    </div>

    <div v-if="editOpen" class="modal-mask" data-testid="exchange-goods-modal" @click.self="editOpen = false">
      <div class="dialog">
        <div class="dialog-head"><div><div class="dialog-title">{{ editItem ? '编辑兑换商品' : '新建兑换商品' }}</div><div class="dialog-sub">类型与关联券模板创建后不可变</div></div><button type="button" class="dialog-close" @click="editOpen = false">×</button></div>
        <div class="dialog-body">
          <div class="field"><label>名称 *</label><input v-model="form.name" class="input" maxlength="60" data-testid="goods-name-input" /></div>
          <div class="field"><label>类型 *</label><select v-model="form.type" class="select" :disabled="Boolean(editItem)" data-testid="goods-type-select"><option value="coupon">优惠券</option><option value="goods">实物商品</option></select></div>
          <div v-if="form.type === 'coupon' && !editItem" class="field">
            <label>关联券模板 *</label>
            <select v-model="form.couponTemplateId" class="select" data-testid="goods-coupon-select"><option value="">请选择券模板</option><option v-for="c in couponOptions" :key="c.id" :value="String(c.id)">{{ c.name }}（{{ c.status === 'enabled' ? '启用' : '停用' }}）</option></select>
          </div>
          <div v-else-if="editItem" class="mkt-note-bar" style="margin-top:0">关联券模板：{{ editItem.coupon_template_name || '无（实物）' }}</div>
          <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
            <div class="field"><label>所需积分 *</label><input v-model="form.points" class="input num" data-testid="goods-points-input" /></div>
            <div class="field"><label>库存 *</label><input v-model="form.stock" class="input num" data-testid="goods-stock-input" /></div>
          </div>
          <div class="field"><label>状态</label><select v-model="form.status" class="select" data-testid="goods-status-select"><option value="enabled">上架（启用）</option><option value="disabled">下架（停用）</option></select></div>
          <div v-if="saveError" class="mkt-error-box" data-testid="goods-save-error">{{ saveError }}</div>
        </div>
        <div class="dialog-foot"><button type="button" class="btn btn-secondary" @click="editOpen = false">取消</button><button type="button" class="btn btn-primary" :disabled="saving" data-testid="goods-save-btn" @click="save">{{ saving ? '保存中…' : '保存' }}</button></div>
      </div>
    </div>
  </section>
</template>
