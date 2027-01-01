<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import {
  marketingApi,
  type CouponTemplateItem,
  type ExchangeGoodsItem,
  type ExchangeGoodsPayload,
  type ExchangeProductOption,
  type ExchangeSkuOption,
} from '../api/marketing';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatBeijingDateTime } from '../utils/format';
import { defaultExchangeGoodsName, fetchBoundSkuStock, formatPoints, marketingErrorMessage, marketingStatusChipClass, marketingStatusLabel, parseNonNegativeInt, parsePositiveInt } from '../utils/marketing';

const PRODUCT_PAGE_SIZE = 8;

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

const productKeyword = ref('');
const productItems = ref<ExchangeProductOption[]>([]);
const productTotal = ref(0);
const productPage = ref(1);
const productHasMore = ref(false);
const productLoading = ref(false);
const productError = ref('');
const selectedProduct = ref<ExchangeProductOption | null>(null);
const selectedProductId = ref<number | null>(null);

const skuOptions = ref<ExchangeSkuOption[]>([]);
const skuLoading = ref(false);
const skuError = ref('');
const selectedSkuId = ref('');
const initialBoundSkuId = ref<number | null>(null);
const editSkuStock = ref<number | null>(null);
const editStockLoading = ref(false);
const editStockError = ref('');
let productReqSeq = 0;
let skuReqSeq = 0;
let editStockReqSeq = 0;

const hasFilters = computed(() => Boolean(filters.keyword.trim() || filters.type || filters.status));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});

const isLegacyEditUnbound = computed(() => Boolean(editItem.value && isLegacyItem(editItem.value) && !parsePositiveInt(selectedSkuId.value)));

const skuSelectOptions = computed(() => {
  const opts = skuOptions.value.map((s) => ({
    sku_id: s.sku_id,
    label: `${s.spec_text || '默认规格'}（SKU：${s.sku_code || s.sku_id}，可售 ${s.available_stock}）`,
  }));
  const current = editItem.value;
  if (current && !isLegacyItem(current) && current.sku_id !== null && !opts.some((o) => o.sku_id === current.sku_id)) {
    const stockLabel = editStockLoading.value || editSkuStock.value === null ? '库存查询中' : `当前可售 ${editSkuStock.value}`;
    opts.unshift({
      sku_id: current.sku_id,
      label: `${current.spec_text || '当前规格'}（SKU：${current.sku_code || current.sku_id}，${stockLabel}）`,
    });
  }
  return opts;
});

const selectedSkuStock = computed<number | null>(() => {
  const id = Number(selectedSkuId.value);
  if (!id) return null;
  const found = skuOptions.value.find((s) => s.sku_id === id);
  if (found) return found.available_stock;
  if (editItem.value && id === editItem.value.sku_id) return editSkuStock.value;
  return null;
});

const boundStockText = computed(() => {
  if (editStockLoading.value) return '加载中…';
  return editSkuStock.value === null ? '—' : `${editSkuStock.value} 件`;
});

const selectedSkuCode = computed(() => {
  const id = Number(selectedSkuId.value);
  const found = skuOptions.value.find((s) => s.sku_id === id);
  if (found) return found.sku_code || String(found.sku_id);
  if (editItem.value && id === editItem.value.sku_id) return editItem.value.sku_code || String(editItem.value.sku_id);
  return '';
});

const autoNamePreview = computed(() => {
  if (!selectedProduct.value) return '';
  const found = skuOptions.value.find((s) => s.sku_id === Number(selectedSkuId.value));
  const spec = found ? found.spec_text : (editItem.value && Number(selectedSkuId.value) === editItem.value.sku_id ? editItem.value.spec_text || '' : '');
  return defaultExchangeGoodsName(selectedProduct.value.name, spec);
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

function isLegacyItem(item: ExchangeGoodsItem): boolean {
  return item.legacy ?? item.sku_id === null;
}

function itemStockValue(item: ExchangeGoodsItem): number {
  return isLegacyItem(item) ? item.stock : (item.sku_available_stock ?? item.stock);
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

function resetPicker() {
  productKeyword.value = '';
  productItems.value = [];
  productTotal.value = 0;
  productPage.value = 1;
  productHasMore.value = false;
  productLoading.value = false;
  productError.value = '';
  selectedProduct.value = null;
  selectedProductId.value = null;
  skuOptions.value = [];
  skuLoading.value = false;
  skuError.value = '';
  selectedSkuId.value = '';
  initialBoundSkuId.value = null;
  editStockReqSeq += 1;
  editSkuStock.value = null;
  editStockLoading.value = false;
  editStockError.value = '';
}

async function loadProducts(p: number) {
  const seq = ++productReqSeq;
  productLoading.value = true;
  productError.value = '';
  try {
    const res = await marketingApi.exchangeGoodsProducts({ keyword: productKeyword.value.trim(), page: p, page_size: PRODUCT_PAGE_SIZE });
    if (seq !== productReqSeq) return;
    productItems.value = res.items;
    productTotal.value = res.total;
    productPage.value = res.page || p;
    productHasMore.value = Boolean(res.has_more);
  } catch (err) {
    if (seq !== productReqSeq) return;
    productError.value = marketingErrorMessage(err, '商品搜索失败');
  } finally {
    if (seq === productReqSeq) productLoading.value = false;
  }
}

function searchProducts(p: number) {
  void loadProducts(p);
}

async function loadSkus(productId: number) {
  const seq = ++skuReqSeq;
  skuLoading.value = true;
  skuError.value = '';
  try {
    const res = await marketingApi.exchangeGoodsSkus(productId);
    if (seq !== skuReqSeq) return;
    skuOptions.value = res.items || [];
  } catch (err) {
    if (seq !== skuReqSeq) return;
    skuOptions.value = [];
    skuError.value = marketingErrorMessage(err, '规格加载失败');
  } finally {
    if (seq === skuReqSeq) skuLoading.value = false;
  }
}

async function selectProduct(p: ExchangeProductOption) {
  selectedProduct.value = p;
  selectedProductId.value = p.product_id;
  selectedSkuId.value = '';
  await loadSkus(p.product_id);
}

async function loadBoundSkuStock(item: ExchangeGoodsItem) {
  const seq = ++editStockReqSeq;
  editStockLoading.value = true;
  editStockError.value = '';
  editSkuStock.value = null;
  try {
    const stock = await fetchBoundSkuStock((query) => marketingApi.exchangeGoods(query), item);
    if (seq !== editStockReqSeq || !editOpen.value || editItem.value?.id !== item.id) return;
    editSkuStock.value = stock;
    if (stock === null) editStockError.value = '未查询到当前绑定规格的实时库存，请刷新列表后重试';
  } catch (err) {
    if (seq !== editStockReqSeq || !editOpen.value || editItem.value?.id !== item.id) return;
    editSkuStock.value = null;
    editStockError.value = marketingErrorMessage(err, 'SKU 实时库存查询失败，请稍后重试');
  } finally {
    if (seq === editStockReqSeq) editStockLoading.value = false;
  }
}

function openCreate() {
  editItem.value = null;
  resetPicker();
  Object.assign(form, { name: '', type: 'coupon', points: '100', stock: '10', couponTemplateId: couponOptions.value[0] ? String(couponOptions.value[0].id) : '', status: 'enabled' });
  saveError.value = '';
  editOpen.value = true;
  void loadProducts(1);
}

function openEdit(item: ExchangeGoodsItem) {
  editItem.value = item;
  resetPicker();
  Object.assign(form, { name: item.name, type: item.type, points: String(item.points), stock: String(item.stock), couponTemplateId: item.coupon_template_id ? String(item.coupon_template_id) : '', status: item.status });
  saveError.value = '';
  if (item.product_id && item.sku_id !== null) {
    selectedProductId.value = item.product_id;
    selectedProduct.value = { product_id: item.product_id, name: item.product_name || '', spu_code: null, main_image_url: null };
    selectedSkuId.value = String(item.sku_id);
    initialBoundSkuId.value = item.sku_id;
  }
  editOpen.value = true;
  void loadProducts(1);
  if (selectedProductId.value) void loadSkus(selectedProductId.value);
  if (item.sku_id !== null) void loadBoundSkuStock(item);
}

async function save() {
  if (saving.value) return;
  saveError.value = '';
  const nameText = form.name.trim();
  const points = parsePositiveInt(form.points);
  if (points === null) { saveError.value = '积分价须为大于 0 的正整数'; return; }
  if (!editItem.value && nameText.length > 60) { saveError.value = '名称不超过 60 字，或留空自动命名'; return; }
  if (editItem.value && (!nameText || nameText.length > 60)) { saveError.value = '编辑时名称须为 1–60 字；新建时可留空自动命名'; return; }
  const couponId = parsePositiveInt(form.couponTemplateId);
  if (form.type === 'coupon' && !editItem.value && !couponId) { saveError.value = '券类兑换商品必须选择关联券模板'; return; }

  const skuId = parsePositiveInt(selectedSkuId.value);
  const productId = selectedProductId.value && selectedProductId.value > 0 ? selectedProductId.value : null;
  const editing = editItem.value;

  let payload: ExchangeGoodsPayload;
  if (!editing) {
    if (!productId || !skuId) { saveError.value = '请选择绑定商品与可售规格（均为必选）'; return; }
    payload = {
      ...(nameText ? { name: nameText } : {}),
      type: form.type,
      points,
      product_id: productId,
      sku_id: skuId,
      status: form.status,
    };
    if (form.type === 'coupon' && couponId) payload.coupon_template_id = couponId;
  } else if (isLegacyItem(editing) && !skuId) {
    const stock = parseNonNegativeInt(form.stock);
    if (stock === null) { saveError.value = '早期兑换商品自管库存须为非负整数'; return; }
    payload = { name: nameText, points, stock, status: form.status };
  } else {
    if (isLegacyItem(editing) && (!productId || !skuId)) { saveError.value = '绑定 SKU 前请同时选择商品与可售规格'; return; }
    payload = { name: nameText, points, status: form.status };
    if (skuId && skuId !== initialBoundSkuId.value) {
      if (!productId) { saveError.value = '更换规格时请确认绑定商品已选择'; return; }
      payload.product_id = productId;
      payload.sku_id = skuId;
    }
  }

  saving.value = true;
  try {
    if (editing) {
      await marketingApi.updateExchangeGoods(editing.id, payload);
    } else {
      await marketingApi.createExchangeGoods(payload);
    }
    editOpen.value = false;
    showToast(editing ? '兑换商品已更新' : '兑换商品已创建');
    await loadList();
  } catch (err) {
    saveError.value = marketingErrorMessage(err, '保存兑换商品失败');
  } finally { saving.value = false; }
}
</script>

<template>
  <section class="page" data-testid="marketing-exchange-goods-page">
    <Teleport to="#admin-top-actions" defer>
      <button v-if="session.canMarketingConfig" type="button" class="btn btn-primary" data-testid="exchange-goods-create-btn" @click="openCreate">新建兑换商品</button>
    </Teleport>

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
        <table class="tbl tbl-wide" style="min-width:1124px" data-testid="exchange-goods-table">
          <thead><tr><th style="width:200px" class="sticky-col sticky-edge">名称 / 类型</th><th style="width:200px">绑定规格</th><th style="width:130px">关联券模板</th><th style="width:88px">积分价</th><th style="width:92px">库存</th><th style="width:90px">可兑换</th><th style="width:84px">状态</th><th style="width:106px">更新时间</th><th style="width:134px" class="th-right sticky-right sticky-right-edge">操作</th></tr></thead>
          <InventoryTableState v-if="tableMode !== 'success'" :mode="tableMode" :columns="9" :message="loadError" :has-filters="hasFilters" empty-text="暂无兑换商品" empty-desc="点击右上角“新建兑换商品”添加首个商品，保存后会显示在这里。" @retry="loadList" @reset="resetFilters" />
          <tbody v-else>
            <tr v-for="item in items" :key="item.id" :data-goods-id="item.id" :data-testid="`exchange-goods-row-${item.id}`">
              <td class="sticky-col sticky-edge"><b class="cell-ellipsis" :title="item.name">{{ item.name }}</b><div class="hint">{{ item.type === 'coupon' ? '优惠券（即时发券）' : '实物兑换商品' }}</div></td>
              <td :data-testid="`exchange-goods-binding-${item.id}`">
                <template v-if="!isLegacyItem(item)">
                  <div class="cell-ellipsis" :title="`${item.product_name || '—'} / ${item.spec_text || '默认规格'}`">{{ item.product_name || '—' }} / {{ item.spec_text || '默认规格' }}</div>
                  <div class="hint cell-ellipsis" :title="`SKU 编码：${item.sku_code || item.sku_id}`">SKU 编码：{{ item.sku_code || item.sku_id }}</div>
                </template>
                <span v-else class="chip chip-amber">早期兑换商品</span>
              </td>
              <td><div class="cell-ellipsis" :title="item.coupon_template_name || (item.coupon_template_id ? `#${item.coupon_template_id}` : '—')">{{ item.coupon_template_name || (item.coupon_template_id ? `#${item.coupon_template_id}` : '—') }}</div></td>
              <td class="num">{{ formatPoints(item.points) }} 分</td>
              <td class="num" :data-testid="`exchange-goods-stock-${item.id}`">
                {{ formatPoints(itemStockValue(item)) }}
                <div class="hint">{{ isLegacyItem(item) ? '自管库存' : 'SKU 可售' }}</div>
              </td>
              <td>{{ item.exchangeable ? '可兑换' : itemStockValue(item) <= 0 ? '库存不足' : '不可兑换' }}</td>
              <td><span class="chip" :class="marketingStatusChipClass(item.status)">{{ marketingStatusLabel(item.status) }}</span></td>
              <td class="num muted">{{ formatBeijingDateTime(item.updated_at) }}</td>
              <td class="td-right sticky-right sticky-right-edge"><button v-if="session.canMarketingConfig" class="btn-link" type="button" :data-testid="`exchange-goods-edit-${item.id}`" @click="openEdit(item)">编辑 / 上下架</button><span v-else class="hint">只读</span></td>
            </tr>
          </tbody>
        </table>
      </div>
      <InventoryPager :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="changePage" />
    </div>

    <div v-if="editOpen" class="modal-mask" data-testid="exchange-goods-modal" @click.self="editOpen = false">
      <div v-focus-trap="() => { if (!saving) editOpen = false; }" class="dialog" role="dialog" aria-modal="true" aria-labelledby="exchange-goods-title">
        <div class="dialog-head"><div><div id="exchange-goods-title" class="dialog-title">{{ editItem ? '编辑兑换商品' : '新建兑换商品' }}</div><div class="dialog-sub">绑定后库存取 SKU 实时可售库存；类型与关联券模板创建后不可变</div></div><button type="button" class="dialog-close" aria-label="关闭" @click="editOpen = false">×</button></div>
        <div class="dialog-body">
          <div v-if="editItem && !isLegacyItem(editItem)" class="mkt-note-bar" style="margin-top:0" data-testid="goods-bound-summary">
            <div>当前绑定：{{ editItem.product_name || '—' }} / {{ editItem.spec_text || '默认规格' }}（SKU 编码：{{ editItem.sku_code || editItem.sku_id }}）</div>
            <div>SKU 实时可售库存：{{ boundStockText }}</div>
          </div>
          <div v-if="selectedSkuStock === 0" class="mkt-warn-box" data-testid="goods-sku-soldout-tip">该规格已售罄，兑换将不可用</div>
          <div v-if="editStockError" class="field-error" data-testid="goods-bound-stock-error">{{ editStockError }}</div>
          <div v-if="editItem && isLegacyItem(editItem)" class="mkt-warn-box" style="margin:0" data-testid="goods-legacy-tip">
            早期兑换商品：当前未绑定 SKU，继续使用自管库存；也可在下方显式选择商品与可售规格完成绑定。
          </div>

          <div class="field">
            <label>绑定商品与规格 <span v-if="!editItem" class="req">*</span></label>
            <div style="display:flex;gap:8px">
              <input v-model="productKeyword" class="input" style="flex:1" placeholder="搜索已上架商品名 / SPU / SKU 编码" data-testid="exchange-product-keyword" @keyup.enter="searchProducts(1)" />
              <button type="button" class="btn btn-secondary" data-testid="exchange-product-search-btn" :disabled="productLoading" @click="searchProducts(1)">搜索</button>
            </div>
            <div v-if="selectedProduct" class="hint" data-testid="exchange-selected-product">当前已选商品：{{ selectedProduct.name }}</div>
            <div class="sku-prod-list" data-testid="exchange-product-results">
              <div v-if="productLoading" class="hint" style="padding:10px">商品加载中…</div>
              <div v-else-if="!productItems.length" class="hint" style="padding:10px">没有匹配的已上架且有可售库存商品</div>
              <button
                v-for="p in productItems"
                v-else
                :key="p.product_id"
                type="button"
                class="sku-prod-row"
                :class="{ 'is-active': selectedProductId === p.product_id }"
                :data-testid="`exchange-product-option-${p.product_id}`"
                @click="selectProduct(p)"
              >
                <span>{{ p.name }}<span class="hint">（SPU：{{ p.spu_code || '—' }}）</span></span>
                <span v-if="selectedProductId === p.product_id" class="chip chip-blue">已选</span>
              </button>
            </div>
            <div class="sku-pager">
              <button type="button" class="btn-link" data-testid="exchange-product-prev" :disabled="productPage <= 1 || productLoading" @click="searchProducts(productPage - 1)">上一页</button>
              <span class="hint">第 {{ productPage }} 页 / 共 {{ productTotal }} 件</span>
              <button type="button" class="btn-link" data-testid="exchange-product-next" :disabled="!productHasMore || productLoading" @click="searchProducts(productPage + 1)">下一页</button>
            </div>
            <div v-if="productError" class="field-error" data-testid="exchange-product-error">{{ productError }}</div>
          </div>

          <div v-if="selectedProductId" class="field">
            <label>可售规格 <span v-if="!editItem || isLegacyEditUnbound" class="req">*</span></label>
            <select v-model="selectedSkuId" class="select" data-testid="goods-sku-select" :disabled="skuLoading">
              <option value="">{{ editItem && isLegacyItem(editItem) ? '不绑定（保留早期兑换商品自管库存）' : '请选择可售规格' }}</option>
              <option v-for="opt in skuSelectOptions" :key="opt.sku_id" :value="String(opt.sku_id)">{{ opt.label }}</option>
            </select>
            <div v-if="skuLoading" class="field-hint">规格加载中…</div>
            <div v-if="skuError" class="field-error" data-testid="exchange-sku-error">{{ skuError }}</div>
            <div v-if="selectedSkuId && selectedSkuStock !== null" class="field-hint" data-testid="goods-selected-sku-stock">
              所选 SKU 实时可售库存：{{ selectedSkuStock }} 件<template v-if="selectedSkuCode">；SKU 编码：{{ selectedSkuCode }}</template>
            </div>
          </div>

          <div class="field">
            <label>名称{{ editItem ? ' *' : '（选填）' }}</label>
            <input v-model="form.name" class="input" maxlength="60" :placeholder="editItem ? '请输入兑换商品名称' : '留空自动使用「商品名 规格名」'" data-testid="goods-name-input" />
            <div v-if="!editItem" class="field-hint" data-testid="goods-name-hint">
              name 留空时将自动用「商品名 规格名」<template v-if="autoNamePreview">（当前预计：{{ autoNamePreview }}）</template>；也可手填（1–60 字）。
            </div>
          </div>

          <div class="field"><label>类型 *</label><select v-model="form.type" class="select" :disabled="Boolean(editItem)" data-testid="goods-type-select"><option value="coupon">优惠券</option><option value="goods">实物商品</option></select></div>
          <div v-if="form.type === 'coupon' && !editItem" class="field">
            <label>关联券模板 *</label>
            <select v-model="form.couponTemplateId" class="select" data-testid="goods-coupon-select"><option value="">请选择券模板</option><option v-for="c in couponOptions" :key="c.id" :value="String(c.id)">{{ c.name }}（{{ c.status === 'enabled' ? '启用' : '停用' }}）</option></select>
          </div>
          <div v-else-if="editItem" class="mkt-note-bar" style="margin-top:0">关联券模板：{{ editItem.coupon_template_name || '无（实物）' }}</div>
          <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
            <div class="field"><label>所需积分 *</label><input v-model="form.points" class="input num" data-testid="goods-points-input" /></div>
            <div v-if="isLegacyEditUnbound" class="field"><label>自管库存 *</label><input v-model="form.stock" class="input num" data-testid="goods-stock-input" /></div>
            <div v-else class="field">
              <label>库存来源</label>
              <div class="field-hint" data-testid="goods-stock-mode-hint">绑定项展示并扣减 SKU 实时可售库存，无需填写自管库存</div>
            </div>
          </div>
          <div class="field"><label>状态</label><select v-model="form.status" class="select" data-testid="goods-status-select"><option value="enabled">上架（启用）</option><option value="disabled">下架（停用）</option></select></div>
          <div v-if="saveError" class="mkt-error-box" data-testid="goods-save-error">{{ saveError }}</div>
        </div>
        <div class="dialog-foot"><button type="button" class="btn btn-secondary" @click="editOpen = false">取消</button><button type="button" class="btn btn-primary" :disabled="saving" data-testid="goods-save-btn" @click="save">{{ saving ? '保存中…' : '保存' }}</button></div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.sku-prod-list { border: 1px solid var(--line); border-radius: 10px; max-height: 180px; overflow: auto; background: #fff; }
.sku-prod-row { display: flex; justify-content: space-between; align-items: center; gap: 8px; width: 100%; padding: 8px 10px; font-size: 12px; text-align: left; border-bottom: 1px solid var(--line); color: var(--text); }
.sku-prod-row:last-child { border-bottom: none; }
.sku-prod-row:hover { background: var(--gray-soft); }
.sku-prod-row.is-active { background: var(--blue-soft); }
.sku-pager { display: flex; align-items: center; justify-content: space-between; margin-top: 4px; }
</style>
