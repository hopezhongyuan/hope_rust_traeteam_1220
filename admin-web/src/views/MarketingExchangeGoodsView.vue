<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import DraftRecoveryBar from '../components/DraftRecoveryBar.vue';
import ProductSelectorDialog from '../components/product/ProductSelectorDialog.vue';
import {
  marketingApi,
  type CouponTemplateItem,
  type ExchangeGoodsItem,
  type ExchangeGoodsPayload,
  type ExchangeSkuOption,
} from '../api/marketing';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatBeijingDateTime, formatPriceRange } from '../utils/format';
import { defaultExchangeGoodsName, fetchBoundSkuStock, formatPoints, marketingErrorMessage, marketingStatusChipClass, marketingStatusLabel, parsePositiveInt } from '../utils/marketing';
import {
  EXCHANGE_TYPE_LOCK_NOTE,
  EXCHANGE_TYPE_OPTIONS,
  EXCHANGE_TYPE_PLACEHOLDER_DESC,
  EXCHANGE_TYPE_PLACEHOLDER_TITLE,
  applyExchangeTypeSwitch,
  buildExchangePayload,
  exchangeGoodsBindingChip,
  exchangeGoodsStockHint,
  exchangeGoodsStockValue,
  exchangeHasContent,
  exchangeStockMode,
  exchangeSwitchConfirmBody,
  exchangeSwitchHint,
  exchangeTypeLabel,
  validateExchangeForm,
  type ExchangeFormState,
  type ExchangeType,
} from '../utils/exchangeGoods';
import type { ProductSelectorOption } from '../utils/productSelector';
import { clearSessionDraft, loadSessionDraft, saveSessionDraft, type SessionDraft } from '../utils/sessionDraft';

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
const form = reactive({ name: '', type: '' as ExchangeType, points: '', couponTemplateId: '', status: 'enabled' });

const productPickerOpen = ref(false);
const selectedProduct = ref<ProductSelectorOption | null>(null);
const selectedProductId = computed(() => selectedProduct.value?.id ?? null);
const skuOptions = ref<ExchangeSkuOption[]>([]);
const skuLoading = ref(false);
const skuError = ref('');
const selectedSkuId = ref('');
const initialBoundSkuId = ref<number | null>(null);
const editSkuStock = ref<number | null>(null);
const editStockLoading = ref(false);
const editStockError = ref('');
let skuReqSeq = 0;
let editStockReqSeq = 0;

const typeSwitchTarget = ref<'goods' | 'coupon' | null>(null);
const typeSwitchHint = ref('');
let typeSwitchHintTimer: ReturnType<typeof setTimeout> | null = null;

const draftAvailable = ref<SessionDraft<ExchangeDraftPayload> | null>(null);
let draftTimer: ReturnType<typeof setTimeout> | null = null;
let restoringDraft = false;

interface ExchangeDraftPayload {
  name: string;
  type: ExchangeType;
  points: string;
  status: string;
  couponTemplateId: string;
  product: ProductSelectorOption | null;
  skuId: string;
}

const hasFilters = computed(() => Boolean(filters.keyword.trim() || filters.type || filters.status));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});

const isEditLocked = computed(() => Boolean(editItem.value));
const draftRouteKey = computed(() => (editItem.value ? `exchange:edit:${editItem.value.id}` : 'exchange:create'));

const skuSelectOptions = computed(() => {
  const opts = skuOptions.value.map((s) => ({
    sku_id: s.sku_id,
    label: `${s.spec_text || '默认规格'}（SKU：${s.sku_code || s.sku_id}，可售 ${s.available_stock}）`,
  }));
  const current = editItem.value;
  if (current && current.sku_id !== null && !opts.some((o) => o.sku_id === current.sku_id)) {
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

const selectedSkuSpecText = computed(() => {
  const id = Number(selectedSkuId.value);
  const found = skuOptions.value.find((s) => s.sku_id === id);
  if (found) return found.spec_text || '';
  if (editItem.value && id === editItem.value.sku_id) return editItem.value.spec_text || '';
  return '';
});

const autoNamePreview = computed(() => {
  if (form.type === 'goods') {
    if (!selectedProduct.value) return '';
    return defaultExchangeGoodsName(selectedProduct.value.name, selectedSkuSpecText.value);
  }
  if (form.type === 'coupon') {
    const coupon = couponOptions.value.find((c) => String(c.id) === form.couponTemplateId);
    return coupon ? coupon.name : '';
  }
  return '';
});

const namePlaceholder = computed(() => {
  if (form.type === 'goods') return '留空自动使用「商品名 规格名」';
  if (form.type === 'coupon') return '留空自动使用券模板名称';
  return '请先选择兑换类型';
});

const nameHint = computed(() => {
  if (form.type === 'goods') {
    return `留空自动使用商品名 规格名${autoNamePreview.value ? `（当前预计：${autoNamePreview.value}）` : ''}；也可手填（1–60 字）。`;
  }
  if (form.type === 'coupon') {
    return `留空自动使用券模板名称${autoNamePreview.value ? `（当前预计：${autoNamePreview.value}）` : ''}；也可手填（1–60 字）。`;
  }
  return '';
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

function clearTypeSwitchHint(): void {
  if (typeSwitchHintTimer) {
    clearTimeout(typeSwitchHintTimer);
    typeSwitchHintTimer = null;
  }
  typeSwitchHint.value = '';
}

function showTypeSwitchHint(text: string): void {
  clearTypeSwitchHint();
  typeSwitchHint.value = text;
  typeSwitchHintTimer = setTimeout(() => { typeSwitchHint.value = ''; typeSwitchHintTimer = null; }, 4000);
}

function resetPicker() {
  selectedProduct.value = null;
  skuOptions.value = [];
  skuLoading.value = false;
  skuError.value = '';
  selectedSkuId.value = '';
  initialBoundSkuId.value = null;
  editStockReqSeq += 1;
  editSkuStock.value = null;
  editStockLoading.value = false;
  editStockError.value = '';
  productPickerOpen.value = false;
  typeSwitchTarget.value = null;
  clearTypeSwitchHint();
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

function currentFormState(): ExchangeFormState {
  return {
    type: form.type,
    name: form.name,
    points: form.points,
    status: form.status,
    product: selectedProduct.value,
    skuId: selectedSkuId.value,
    couponTemplateId: form.couponTemplateId,
  };
}

function draftPayload(): ExchangeDraftPayload {
  return {
    name: form.name,
    type: form.type,
    points: form.points,
    status: form.status,
    couponTemplateId: form.couponTemplateId,
    product: selectedProduct.value,
    skuId: selectedSkuId.value,
  };
}

function scheduleDraftSave(): void {
  if (!editOpen.value || restoringDraft || !session.user?.id) return;
  if (draftTimer) clearTimeout(draftTimer);
  draftTimer = setTimeout(() => {
    draftTimer = null;
    if (!editOpen.value) return;
    saveSessionDraft(session.user?.id, draftRouteKey.value, draftPayload());
  }, 800);
}

function clearCurrentDraft(): void {
  clearSessionDraft(session.user?.id, draftRouteKey.value);
  draftAvailable.value = null;
}

function applyDraft(payload: ExchangeDraftPayload): void {
  restoringDraft = true;
  form.name = payload.name || '';
  form.type = payload.type === 'goods' || payload.type === 'coupon' ? payload.type : '';
  form.points = payload.points || '100';
  form.status = payload.status || 'enabled';
  form.couponTemplateId = payload.couponTemplateId || '';
  selectedProduct.value = payload.product || null;
  selectedSkuId.value = payload.skuId || '';
  draftAvailable.value = null;
  if (form.type === 'goods' && selectedProduct.value) void loadSkus(selectedProduct.value.id);
  setTimeout(() => { restoringDraft = false; }, 0);
}

function restoreDraft(): void {
  if (!draftAvailable.value) return;
  applyDraft(draftAvailable.value.payload);
}

function discardDraft(): void {
  clearCurrentDraft();
  draftAvailable.value = null;
}

function openCreate() {
  editItem.value = null;
  resetPicker();
  Object.assign(form, { name: '', type: '', points: '100', couponTemplateId: '', status: 'enabled' });
  saveError.value = '';
  editOpen.value = true;
  draftAvailable.value = loadSessionDraft<ExchangeDraftPayload>(session.user?.id, draftRouteKey.value);
}

function openEdit(item: ExchangeGoodsItem) {
  editItem.value = item;
  resetPicker();
  Object.assign(form, {
    name: item.name,
    type: item.type === 'goods' ? 'goods' : 'coupon',
    points: String(item.points),
    couponTemplateId: item.coupon_template_id ? String(item.coupon_template_id) : '',
    status: item.status,
  });
  saveError.value = '';
  if (item.type === 'goods' && item.product_id) {
    selectedProduct.value = {
      id: item.product_id,
      name: item.product_name || '已选商品（暂不可用）',
      main_image_url: null,
      price_min_cents: null,
      price_max_cents: null,
      spec_summary: item.spec_text || undefined,
      status: 'on_sale',
      category_id: null,
      spu_code: null,
    };
    selectedSkuId.value = item.sku_id !== null ? String(item.sku_id) : '';
    initialBoundSkuId.value = item.sku_id;
  }
  editOpen.value = true;
  draftAvailable.value = loadSessionDraft<ExchangeDraftPayload>(session.user?.id, draftRouteKey.value);
  if (selectedProductId.value) void loadSkus(selectedProductId.value);
  if (item.sku_id !== null) void loadBoundSkuStock(item);
}

function selectType(target: 'goods' | 'coupon'): void {
  if (isEditLocked.value || saving.value) return;
  if (form.type === target) return;
  if (exchangeHasContent(currentFormState())) {
    typeSwitchTarget.value = target;
    return;
  }
  commitTypeSwitch(target);
}

function commitTypeSwitch(target: 'goods' | 'coupon'): void {
  const oldAutoName = form.type === 'goods' && selectedProduct.value ? autoNamePreview.value : '';
  const { state, cleared } = applyExchangeTypeSwitch(currentFormState(), target, oldAutoName);
  restoringDraft = true;
  form.type = state.type;
  form.name = state.name;
  selectedProduct.value = state.product;
  selectedSkuId.value = state.skuId;
  form.couponTemplateId = state.couponTemplateId;
  skuOptions.value = [];
  skuError.value = '';
  skuLoading.value = false;
  initialBoundSkuId.value = null;
  productPickerOpen.value = false;
  typeSwitchTarget.value = null;
  showTypeSwitchHint(exchangeSwitchHint(target, cleared));
  setTimeout(() => { restoringDraft = false; }, 0);
}

function cancelTypeSwitch(): void {
  typeSwitchTarget.value = null;
}

function confirmTypeSwitch(): void {
  if (!typeSwitchTarget.value) return;
  commitTypeSwitch(typeSwitchTarget.value);
}

function onExchangeProductPicked(picked: ProductSelectorOption[]): void {
  productPickerOpen.value = false;
  const item = picked[0];
  if (!item) return;
  selectedProduct.value = item;
  selectedSkuId.value = '';
  skuOptions.value = [];
  skuError.value = '';
  initialBoundSkuId.value = null;
  void loadSkus(item.id);
}

async function save() {
  if (saving.value) return;
  saveError.value = '';
  const input = {
    editing: Boolean(editItem.value),
    type: form.type,
    name: form.name,
    points: form.points,
    status: form.status,
    productId: selectedProductId.value,
    skuId: parsePositiveInt(selectedSkuId.value),
    couponTemplateId: parsePositiveInt(form.couponTemplateId),
    initialBoundSkuId: initialBoundSkuId.value,
  };
  const invalid = validateExchangeForm(input);
  if (invalid) { saveError.value = invalid; return; }
  const payload: ExchangeGoodsPayload = buildExchangePayload(input);
  const editing = editItem.value;
  saving.value = true;
  try {
    if (editing) {
      await marketingApi.updateExchangeGoods(editing.id, payload);
    } else {
      await marketingApi.createExchangeGoods(payload);
    }
    clearCurrentDraft();
    editOpen.value = false;
    showToast(editing ? '兑换商品已更新' : '兑换商品已创建');
    await loadList();
  } catch (err) {
    saveError.value = marketingErrorMessage(err, '保存兑换商品失败');
  } finally { saving.value = false; }
}

watch(
  () => [editOpen.value, form.name, form.type, form.points, form.status, form.couponTemplateId, selectedProduct.value?.id, selectedSkuId.value],
  () => scheduleDraftSave(),
);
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
                <template v-if="exchangeStockMode(item) === 'sku'">
                  <div class="cell-ellipsis" :title="`${item.product_name || '—'} / ${item.spec_text || '默认规格'}`">{{ item.product_name || '—' }} / {{ item.spec_text || '默认规格' }}</div>
                  <div class="hint cell-ellipsis" :title="`SKU 编码：${item.sku_code || item.sku_id}`">SKU 编码：{{ item.sku_code || item.sku_id }}</div>
                </template>
                <span v-else-if="exchangeStockMode(item) === 'coupon_template'" class="chip chip-blue">{{ exchangeGoodsBindingChip(item) }}</span>
                <span v-else class="chip chip-amber">{{ exchangeGoodsBindingChip(item) }}</span>
              </td>
              <td><div class="cell-ellipsis" :title="item.coupon_template_name || (item.coupon_template_id ? `#${item.coupon_template_id}` : '—')">{{ item.coupon_template_name || (item.coupon_template_id ? `#${item.coupon_template_id}` : '—') }}</div></td>
              <td class="num">{{ formatPoints(item.points) }} 分</td>
              <td class="num" :data-testid="`exchange-goods-stock-${item.id}`">
                {{ formatPoints(exchangeGoodsStockValue(item)) }}
                <div class="hint">{{ exchangeGoodsStockHint(item) }}</div>
              </td>
              <td>{{ item.exchangeable ? '可兑换' : exchangeGoodsStockValue(item) <= 0 ? '库存不足' : '不可兑换' }}</td>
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
      <div v-focus-trap="() => { if (!saving) editOpen = false; }" class="dialog" style="width:620px" role="dialog" aria-modal="true" aria-labelledby="exchange-goods-title">
        <div class="dialog-head">
          <div>
            <div id="exchange-goods-title" class="dialog-title">{{ editItem ? '编辑兑换商品' : '新建兑换商品' }}</div>
            <div class="dialog-sub">{{ editItem ? '兑换类型创建后不可修改；可修改名称、内容绑定、积分与状态' : '先选择兑换类型，再选择对应内容；保存后类型不可修改' }}</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="editOpen = false">×</button>
        </div>
        <div class="dialog-body">
          <DraftRecoveryBar
            v-if="draftAvailable"
            :saved-at="draftAvailable.savedAt"
            @restore="restoreDraft"
            @discard="discardDraft"
          />

          <div class="field">
            <label>兑换类型 <span class="req">*</span></label>
            <div v-if="isEditLocked" class="ex-type-locked" data-testid="goods-type-locked">
              <span class="chip chip-blue">{{ exchangeTypeLabel(form.type) }}</span>
              <span class="hint">{{ EXCHANGE_TYPE_LOCK_NOTE }}</span>
            </div>
            <div v-else class="ex-type-options" data-testid="goods-type-options">
              <button
                v-for="opt in EXCHANGE_TYPE_OPTIONS"
                :key="opt.value"
                type="button"
                class="ex-type-card"
                :class="{ 'is-active': form.type === opt.value }"
                :data-testid="`goods-type-${opt.value}`"
                :disabled="saving"
                @click="selectType(opt.value)"
              >
                <span class="ex-type-card-title">{{ opt.label }}</span>
                <span class="ex-type-card-desc">{{ opt.desc }}</span>
              </button>
            </div>
            <div v-if="typeSwitchHint" class="ex-switch-hint" data-testid="goods-type-switch-hint">{{ typeSwitchHint }}</div>
          </div>

          <div v-if="!form.type" class="ex-placeholder" data-testid="goods-type-placeholder">
            <div class="ex-placeholder-title">{{ EXCHANGE_TYPE_PLACEHOLDER_TITLE }}</div>
            <div class="hint">{{ EXCHANGE_TYPE_PLACEHOLDER_DESC }}</div>
          </div>

          <template v-else-if="form.type === 'goods'">
            <div v-if="editItem && editItem.sku_id !== null" class="mkt-note-bar" style="margin-top:0" data-testid="goods-bound-summary">
              <div>当前绑定：{{ editItem.product_name || '—' }} / {{ editItem.spec_text || '默认规格' }}（SKU 编码：{{ editItem.sku_code || editItem.sku_id }}）</div>
              <div>SKU 实时可售库存：{{ boundStockText }}</div>
            </div>
            <div v-if="editStockError" class="field-error" data-testid="goods-bound-stock-error">{{ editStockError }}</div>
            <div v-if="selectedSkuStock === 0" class="mkt-warn-box" data-testid="goods-sku-soldout-tip">该规格已售罄，兑换将不可用</div>

            <div class="field">
              <label>绑定商品 <span class="req">*</span></label>
              <div v-if="selectedProduct" class="ex-product-card" data-testid="goods-selected-product">
                <div class="ex-product-thumb">
                  <img v-if="selectedProduct.main_image_url" :src="selectedProduct.main_image_url" alt="" />
                  <span v-else>暂无图片</span>
                </div>
                <div class="ex-product-info">
                  <div class="ex-product-name" :title="selectedProduct.name">{{ selectedProduct.name }}</div>
                  <div class="hint">{{ formatPriceRange(selectedProduct.price_min_cents, selectedProduct.price_max_cents) }}<template v-if="selectedProduct.spec_summary"> · {{ selectedProduct.spec_summary }}</template></div>
                </div>
                <button type="button" class="btn btn-secondary btn-sm" data-testid="goods-change-product-btn" @click="productPickerOpen = true">更换商品</button>
              </div>
              <button v-else type="button" class="btn btn-secondary" data-testid="goods-select-product-btn" @click="productPickerOpen = true">选择商品</button>
            </div>

            <div class="field">
              <label>可售规格 <span class="req">*</span></label>
              <select v-model="selectedSkuId" class="select" data-testid="goods-sku-select" :disabled="!selectedProduct || skuLoading">
                <option value="">{{ selectedProduct ? '请选择可售规格' : '请先选择商品' }}</option>
                <option v-for="opt in skuSelectOptions" :key="opt.sku_id" :value="String(opt.sku_id)">{{ opt.label }}</option>
              </select>
              <div v-if="skuLoading" class="field-hint">规格加载中…</div>
              <div v-if="skuError" class="field-error" data-testid="exchange-sku-error">{{ skuError }}</div>
              <div v-if="selectedSkuId && selectedSkuStock !== null" class="field-hint" data-testid="goods-selected-sku-stock">
                所选 SKU 实时可售库存：{{ selectedSkuStock }} 件<template v-if="selectedSkuCode">；SKU 编码：{{ selectedSkuCode }}</template>
              </div>
            </div>
          </template>

          <template v-else>
            <div v-if="editItem" class="mkt-note-bar" style="margin-top:0" data-testid="goods-coupon-bound">
              <div>关联券模板：{{ editItem.coupon_template_name || '—' }}</div>
              <div class="hint">{{ exchangeStockMode(editItem) === 'coupon_template' ? '按券模板余量发放，无需绑定商品与规格' : '已绑定规格，兑换时同时占用 SKU 库存与券模板发放量' }}</div>
            </div>
            <div v-else class="field">
              <label>关联券模板 <span class="req">*</span></label>
              <select v-model="form.couponTemplateId" class="select" data-testid="goods-coupon-select" :disabled="!couponOptions.length">
                <option value="">{{ couponOptions.length ? '请选择券模板' : '暂无可用券模板，请先在优惠券模板中创建' }}</option>
                <option v-for="c in couponOptions" :key="c.id" :value="String(c.id)">{{ c.name }}（{{ c.status === 'enabled' ? '启用' : '停用' }}）</option>
              </select>
            </div>
          </template>

          <div class="field">
            <label>名称{{ editItem ? ' *' : '（选填）' }}</label>
            <input v-model="form.name" class="input" maxlength="60" :placeholder="editItem ? '请输入兑换商品名称' : namePlaceholder" data-testid="goods-name-input" />
            <div v-if="!editItem && form.type" class="field-hint" data-testid="goods-name-hint">{{ nameHint }}</div>
          </div>

          <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
            <div class="field"><label>所需积分 *</label><input v-model="form.points" class="input num" data-testid="goods-points-input" /></div>
            <div class="field">
              <label>库存来源</label>
              <div class="field-hint" data-testid="goods-stock-mode-hint">{{ form.type === 'coupon' ? '优惠券按券模板余量发放，无需维护库存' : '绑定项展示并扣减 SKU 实时可售库存，无需填写自管库存' }}</div>
            </div>
          </div>
          <div class="field"><label>状态</label><select v-model="form.status" class="select" data-testid="goods-status-select"><option value="enabled">上架（启用）</option><option value="disabled">下架（停用）</option></select></div>
          <div v-if="saveError" class="mkt-error-box" data-testid="goods-save-error">{{ saveError }}</div>
        </div>
        <div class="dialog-foot"><button type="button" class="btn btn-secondary" @click="editOpen = false">取消</button><button type="button" class="btn btn-primary" :disabled="saving" data-testid="goods-save-btn" @click="save">{{ saving ? '保存中…' : '保存' }}</button></div>
      </div>
    </div>

    <div v-if="typeSwitchTarget" class="modal-mask" data-testid="exchange-type-switch-confirm" @click.self="cancelTypeSwitch">
      <div v-focus-trap="cancelTypeSwitch" class="dialog" style="width:420px" role="dialog" aria-modal="true" aria-labelledby="exchange-type-switch-title">
        <div class="dialog-head">
          <div>
            <div id="exchange-type-switch-title" class="dialog-title">切换兑换类型？</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="cancelTypeSwitch">×</button>
        </div>
        <div class="dialog-body">
          <div class="hint">{{ exchangeSwitchConfirmBody(typeSwitchTarget) }}</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" data-testid="exchange-type-switch-cancel" @click="cancelTypeSwitch">取消</button>
          <button type="button" class="btn btn-primary" data-testid="exchange-type-switch-confirm-btn" @click="confirmTypeSwitch">确认切换</button>
        </div>
      </div>
    </div>

    <ProductSelectorDialog
      :open="productPickerOpen"
      mode="single"
      status="on_sale"
      only-sellable
      :selected-ids="selectedProductId ? [selectedProductId] : []"
      :selected-items="selectedProduct ? [selectedProduct] : []"
      title="选择绑定商品"
      subtitle="仅展示已上架且至少有一个可售规格的商品。"
      @close="productPickerOpen = false"
      @confirm="onExchangeProductPicked"
    />
  </section>
</template>

<style scoped>
.ex-type-options { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.ex-type-card { display: flex; flex-direction: column; gap: 4px; padding: 10px 12px; border: 1px solid var(--line-2); border-radius: 12px; background: #fff; text-align: left; cursor: pointer; }
.ex-type-card:hover { border-color: var(--blue); }
.ex-type-card.is-active { border-color: var(--blue); background: var(--blue-soft); }
.ex-type-card-title { font-size: 13px; font-weight: 600; color: var(--text); }
.ex-type-card-desc { font-size: 12px; color: var(--text-3); line-height: 1.5; }
.ex-type-locked { display: flex; align-items: center; gap: 8px; }
.ex-switch-hint { margin-top: 8px; font-size: 12px; color: var(--blue-deep); background: var(--blue-soft); border-radius: 8px; padding: 7px 10px; }
.ex-placeholder { border: 1px dashed var(--line-2); border-radius: 12px; padding: 18px; text-align: center; background: var(--surface-2); }
.ex-placeholder-title { font-size: 13px; font-weight: 600; margin-bottom: 4px; }
.ex-product-card { display: flex; align-items: center; gap: 10px; border: 1px solid var(--line); border-radius: 12px; padding: 10px 12px; background: var(--surface-2); }
.ex-product-thumb { width: 44px; height: 44px; border-radius: 10px; overflow: hidden; background: var(--gray-soft); display: grid; place-items: center; font-size: 10px; color: var(--text-3); flex: 0 0 auto; }
.ex-product-thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
.ex-product-info { flex: 1; min-width: 0; }
.ex-product-name { font-size: 13px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
