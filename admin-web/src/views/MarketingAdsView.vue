<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import InventoryPager from '../components/InventoryPager.vue';
import DateTime24Input from '../components/DateTime24Input.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import AssetPickerDialog from '../components/assets/AssetPickerDialog.vue';
import DraftRecoveryBar from '../components/DraftRecoveryBar.vue';
import CategoryPickerDialog from '../components/decoration/CategoryPickerDialog.vue';
import ProductSelectorDialog from '../components/product/ProductSelectorDialog.vue';
import { marketingApi, type AdItem } from '../api/marketing';
import { api } from '../api/endpoints';
import type { CategoryAdminItem, PickerSelected, ProductAdminListItem } from '../api/types';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { beijingInputToIso, formatBeijingDateTime, formatPriceRange, isoToBeijingInput } from '../utils/format';
import { marketingErrorMessage, marketingStatusChipClass, marketingStatusLabel, parseNonNegativeInt } from '../utils/marketing';
import {
  AD_PRODUCT_UNAVAILABLE_TIP,
  adJumpListText,
  adProductPreviewFromOption,
  adProductPreviewFromTarget,
  adProductTechDetails,
  validateAdJumpTarget,
  type AdProductPreview,
} from '../utils/ads';
import { productToSelectorOption, type ProductSelectorOption } from '../utils/productSelector';
import { clearSessionDraft, loadSessionDraft, saveSessionDraft, type SessionDraft } from '../utils/sessionDraft';
import { copyText } from '../utils/clipboard';

interface AdDraftPayload {
  title: string;
  assetId: string;
  jumpType: string;
  jumpTarget: string;
  startAt: string;
  endAt: string;
  priority: string;
  status: string;
  productPreview: AdProductPreview | null;
}

const filters = reactive({ keyword: String(route.query.keyword || ''), status: String(route.query.status || '') });
const page = ref(Math.max(1, Number(route.query.page) || 1));
const pageSize = ref([10, 20, 50].includes(Number(route.query.page_size)) ? Number(route.query.page_size) : 20);
const items = ref<AdItem[]>([]);
const total = ref(0);
const loading = ref(true);
const loadError = ref('');
const busyId = ref(0);
const categories = ref<CategoryAdminItem[]>([]);

const editOpen = ref(false);
const editItem = ref<AdItem | null>(null);
const saving = ref(false);
const saveError = ref('');
const pickerOpen = ref(false);
const previewImageUrl = ref('');
const form = reactive({
  title: '', assetId: '', jumpType: 'product', jumpTarget: '',
  startAt: '', endAt: '', priority: '0', status: 'enabled',
});

const productPickerOpen = ref(false);
const categoryPickerOpen = ref(false);
const productPreview = ref<AdProductPreview | null>(null);
const productResolving = ref(false);
let productResolveSeq = 0;

const draftAvailable = ref<SessionDraft<AdDraftPayload> | null>(null);
let draftTimer: ReturnType<typeof setTimeout> | null = null;
let restoringDraft = false;

const isSuper = computed(() => session.user?.is_super === true);
const hasFilters = computed(() => Boolean(filters.keyword.trim() || filters.status));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});
const categoryMap = computed(() => new Map(categories.value.map((c) => [c.id, c])));
const jumpTargetGuide = '首页填写 home；微页面请进入「店铺装修」的微页面列表，点击「复制编号」后粘贴到此处。';

const selectedCategoryId = computed<number | null>(() => {
  if (form.jumpType !== 'category') return null;
  const id = Number(form.jumpTarget);
  return Number.isFinite(id) && id > 0 ? id : null;
});
const selectedCategory = computed<CategoryAdminItem | null>(() => {
  const id = selectedCategoryId.value;
  return id ? categoryMap.value.get(id) || null : null;
});
const draftRouteKey = computed(() => (editItem.value ? `ads:edit:${editItem.value.id}` : 'ads:create'));
const selectedProductIds = computed(() => {
  const id = Number(form.jumpTarget);
  return form.jumpType === 'product' && Number.isFinite(id) && id > 0 ? [id] : [];
});
const selectedProductOptions = computed<ProductSelectorOption[]>(() => {
  const preview = productPreview.value;
  if (!preview) return [];
  return [{
    id: preview.id,
    name: preview.name,
    main_image_url: null,
    price_min_cents: preview.price_min_cents,
    price_max_cents: preview.price_max_cents,
    spec_summary: preview.spec_summary ?? undefined,
    status: preview.available ? 'on_sale' : 'off_sale',
    category_id: null,
    spu_code: preview.spu_code ?? null,
  }];
});
const productPreviewImageUrl = computed(() => selectedProductOptions.value[0]?.main_image_url || '');
const techDetails = computed(() => adProductTechDetails(productPreview.value));

async function copyJumpTarget(): Promise<void> {
  const value = form.jumpTarget.trim();
  if (!value) {
    showToast('请先填写微页面目标');
    return;
  }
  const ok = await copyText(value);
  showToast(ok ? `已复制目标编号：${value}` : '复制失败，请手动复制');
}

function goJumpTargetList(): void {
  navigate('/admin/decoration');
}

async function loadCategories(): Promise<void> {
  try {
    categories.value = (await api.categories()).items || [];
  } catch {
    categories.value = [];
  }
}

onMounted(async () => {
  void loadCategories();
  await loadList();
  if (route.query.editId) {
    const found = items.value.find((i) => i.id === Number(route.query.editId));
    if (found) openEdit(found);
  }
});

async function loadList() {
  loading.value = true;
  loadError.value = '';
  try {
    const res = await marketingApi.ads({ keyword: filters.keyword.trim(), status: filters.status, page: page.value, page_size: pageSize.value });
    items.value = res.items;
    total.value = res.total;
    navigate('/admin/marketing/ads', { keyword: filters.keyword.trim(), status: filters.status, page: page.value, page_size: pageSize.value }, { replace: true });
  } catch (err) {
    loadError.value = marketingErrorMessage(err, '广告列表加载失败');
  } finally {
    loading.value = false;
  }
}

function applyFilters() { page.value = 1; void loadList(); }
function resetFilters() { Object.assign(filters, { keyword: '', status: '' }); applyFilters(); }
function changePage(p: number, size: number) { page.value = p; pageSize.value = size; void loadList(); }

function draftPayload(): AdDraftPayload {
  return {
    title: form.title,
    assetId: form.assetId,
    jumpType: form.jumpType,
    jumpTarget: form.jumpTarget,
    startAt: form.startAt,
    endAt: form.endAt,
    priority: form.priority,
    status: form.status,
    productPreview: productPreview.value,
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

function restoreDraft(): void {
  const draft = draftAvailable.value;
  if (!draft) return;
  const p = draft.payload;
  restoringDraft = true;
  form.title = p.title || '';
  form.assetId = p.assetId || '';
  form.jumpType = p.jumpType || 'product';
  form.jumpTarget = p.jumpTarget || '';
  form.startAt = p.startAt || '';
  form.endAt = p.endAt || '';
  form.priority = p.priority ?? '0';
  form.status = p.status || 'enabled';
  productPreview.value = p.productPreview || null;
  draftAvailable.value = null;
  if (form.jumpType === 'product' && form.jumpTarget && !productPreview.value) void resolveProductPreview(Number(form.jumpTarget));
  setTimeout(() => { restoringDraft = false; }, 0);
}

function discardDraft(): void {
  clearCurrentDraft();
  draftAvailable.value = null;
}

function openCreate() {
  editItem.value = null;
  Object.assign(form, { title: '', assetId: '', jumpType: 'product', jumpTarget: '', startAt: '', endAt: '', priority: '0', status: 'enabled' });
  previewImageUrl.value = '';
  productPreview.value = null;
  saveError.value = '';
  productResolveSeq += 1;
  editOpen.value = true;
  draftAvailable.value = loadSessionDraft<AdDraftPayload>(session.user?.id, draftRouteKey.value);
}

function openEdit(item: AdItem) {
  editItem.value = item;
  Object.assign(form, {
    title: item.title, assetId: String(item.asset_id), jumpType: item.jump_type, jumpTarget: item.jump_target,
    startAt: isoToBeijingInput(item.start_at), endAt: isoToBeijingInput(item.end_at), priority: String(item.priority), status: item.status,
  });
  previewImageUrl.value = item.image_url;
  saveError.value = '';
  productPreview.value = null;
  productResolveSeq += 1;
  editOpen.value = true;
  draftAvailable.value = loadSessionDraft<AdDraftPayload>(session.user?.id, draftRouteKey.value);
  if (form.jumpType === 'product' && form.jumpTarget) {
    const id = Number(form.jumpTarget);
    if (Number.isFinite(id) && id > 0) {
      if (item.jump_target_product) {
        productPreview.value = adProductPreviewFromTarget(id, item.jump_target_product);
      } else {
        void resolveProductPreview(id);
      }
    }
  }
}

async function resolveProductPreview(id: number): Promise<void> {
  const seq = ++productResolveSeq;
  productResolving.value = true;
  try {
    const detail = await api.productDetail(id);
    if (seq !== productResolveSeq) return;
    productPreview.value = adProductPreviewFromOption(productToSelectorOption(detail as unknown as ProductAdminListItem));
  } catch {
    if (seq !== productResolveSeq) return;
    productPreview.value = adProductPreviewFromTarget(id, null);
  } finally {
    if (seq === productResolveSeq) productResolving.value = false;
  }
}

function onJumpTypeChange(): void {
  form.jumpTarget = '';
  productPreview.value = null;
  productResolveSeq += 1;
}

function onProductPicked(items: ProductSelectorOption[]): void {
  productPickerOpen.value = false;
  const first = items[0];
  if (!first) return;
  productPreview.value = adProductPreviewFromOption(first);
  form.jumpTarget = String(first.id);
}

function onCategoryPicked(items: CategoryAdminItem[]): void {
  categoryPickerOpen.value = false;
  const first = items[0];
  if (!first) return;
  form.jumpTarget = String(first.id);
  if (!categoryMap.value.has(first.id)) {
    categories.value = [...categories.value, first];
  }
}

function onPicked(picked: PickerSelected[]) {
  const first = picked[0];
  if (first) {
    form.assetId = String(first.asset_id);
    previewImageUrl.value = first.url;
  }
  pickerOpen.value = false;
}

async function save() {
  if (saving.value) return;
  saveError.value = '';
  const assetId = parseNonNegativeInt(form.assetId);
  const priority = Number(form.priority);
  const jumpError = form.jumpType === 'category'
    ? (selectedCategoryId.value ? '' : '请选择跳转分类')
    : validateAdJumpTarget(form.jumpType, form.jumpTarget);
  if (!form.title.trim() || form.title.trim().length > 60) { saveError.value = '广告名称必填且不超过 60 字'; return; }
  if (!assetId) { saveError.value = '请选择广告图片'; return; }
  if (jumpError) { saveError.value = jumpError; return; }
  if (!Number.isInteger(priority) || Math.abs(priority) > 1_000_000) { saveError.value = '优先级须为 -1000000 至 1000000 的整数'; return; }
  const startIso = form.startAt ? beijingInputToIso(form.startAt) : undefined;
  const endIso = form.endAt ? beijingInputToIso(form.endAt) : undefined;
  if (form.startAt && !startIso || form.endAt && !endIso) { saveError.value = '展示起止时间格式无效'; return; }
  if (startIso && endIso && Date.parse(endIso) <= Date.parse(startIso)) { saveError.value = '展示结束时间必须晚于开始时间'; return; }
  saving.value = true;
  try {
    const payload: Record<string, unknown> = {
      title: form.title.trim(), asset_id: assetId, jump_type: form.jumpType, jump_target: form.jumpTarget.trim(),
      priority, status: form.status,
    };
    // 后端 PATCH 省略 start_at/end_at 时保留原值且不支持显式清空；仅在用户填写时传值。
    if (startIso) payload.start_at = startIso;
    if (endIso) payload.end_at = endIso;
    if (editItem.value) await marketingApi.updateAd(editItem.value.id, payload);
    else await marketingApi.createAd({ ...payload, start_at: startIso ?? null, end_at: endIso ?? null } as Parameters<typeof marketingApi.createAd>[0]);
    clearCurrentDraft();
    editOpen.value = false;
    showToast(editItem.value ? '弹窗广告已保存' : '弹窗广告已创建');
    await loadList();
  } catch (err) {
    saveError.value = marketingErrorMessage(err, '保存广告失败');
  } finally { saving.value = false; }
}

async function toggleStatus(item: AdItem) {
  if (busyId.value) return;
  busyId.value = item.id;
  try {
    await marketingApi.setAdEnabled(item.id, item.status !== 'enabled');
    showToast(item.status === 'enabled' ? '广告已停用，立即不再展示' : '广告已启用');
    await loadList();
  } catch (err) {
    loadError.value = marketingErrorMessage(err, '广告启停失败');
  } finally { busyId.value = 0; }
}

watch(
  () => [editOpen.value, form.title, form.assetId, form.jumpType, form.jumpTarget, form.startAt, form.endAt, form.priority, form.status, productPreview.value?.id],
  () => scheduleDraftSave(),
);
</script>

<template>
  <section class="page" data-testid="marketing-ads-page">
    <Teleport to="#admin-top-actions" defer>
      <button v-if="session.canMarketingConfig" type="button" class="btn btn-primary" data-testid="ad-create-btn" @click="openCreate">新建弹窗</button>
    </Teleport>

    <div class="card" style="margin-top:16px">
      <div class="card-body mkt-filter-bar">
        <input v-model="filters.keyword" class="input" style="width:240px" placeholder="搜索广告名称" data-testid="ad-keyword-input" @keyup.enter="applyFilters" />
        <select v-model="filters.status" class="select" style="width:140px"><option value="">全部状态</option><option value="enabled">启用</option><option value="disabled">停用</option></select>
        <button type="button" class="btn btn-primary" @click="applyFilters">查询</button>
        <button type="button" class="btn btn-secondary" @click="resetFilters">重置</button>
      </div>
      <div v-if="loadError && items.length" class="mkt-warn-box">刷新或操作提示：{{ loadError }} <button class="btn-link" @click="loadList">重试</button></div>
      <div class="tbl-wrap">
        <table class="tbl tbl-wide" style="min-width:984px" data-testid="ad-table">
          <thead><tr><th style="width:230px" class="sticky-col sticky-edge">图片 / 名称</th><th style="width:180px">跳转</th><th style="width:170px">展示时段（北京时间）</th><th style="width:82px">优先级</th><th style="width:100px">频次</th><th style="width:90px">状态</th><th style="width:132px" class="th-right">操作</th></tr></thead>
          <InventoryTableState v-if="tableMode !== 'success'" :mode="tableMode" :columns="7" :message="loadError" :has-filters="hasFilters" empty-text="暂无弹窗广告" empty-desc="点击右上角“新建弹窗”添加首条广告；停用或已到期的广告可切换筛选查看。" @retry="loadList" @reset="resetFilters" />
          <tbody v-else>
            <tr v-for="item in items" :key="item.id" :data-ad-id="item.id" :data-testid="`ad-row-${item.id}`">
              <td class="sticky-col sticky-edge"><div style="display:flex;align-items:center;gap:10px;min-width:0"><img v-if="item.image_url" :src="item.image_url" alt="" style="width:44px;height:44px;border-radius:10px;object-fit:cover;background:#f5f5f7;flex:0 0 auto" /><div style="min-width:0"><b class="cell-ellipsis" :title="item.title">{{ item.title }}</b><div class="hint num">素材编号 {{ item.asset_id }}</div></div></div></td>
              <td data-testid="ad-jump-cell"><div class="cell-ellipsis" :title="adJumpListText(item, { isSuper, categoryName: item.jump_type === 'category' ? (categoryMap.get(Number(item.jump_target))?.name || null) : null })">{{ adJumpListText(item, { isSuper, categoryName: item.jump_type === 'category' ? (categoryMap.get(Number(item.jump_target))?.name || null) : null }) }}</div></td>
              <td class="num" style="font-size:12px">{{ item.start_at ? formatBeijingDateTime(item.start_at) : '不限开始' }}<br />至 {{ item.end_at ? formatBeijingDateTime(item.end_at) : '不限结束' }}</td>
              <td class="num"><b>{{ item.priority }}</b></td>
              <td>1 次 / 天</td>
              <td><span class="chip" :class="marketingStatusChipClass(item.status)">{{ marketingStatusLabel(item.status) }}</span></td>
              <td class="td-right"><div style="display:flex;gap:10px;justify-content:flex-end"><button v-if="session.canMarketingConfig" type="button" class="btn-link" :data-testid="`ad-edit-${item.id}`" @click="openEdit(item)">编辑</button><button v-if="session.canMarketingConfig" type="button" class="btn-link" :disabled="busyId === item.id" :data-testid="`ad-toggle-${item.id}`" @click="toggleStatus(item)">{{ item.status === 'enabled' ? '停用' : '启用' }}</button><span v-if="!session.canMarketingConfig" class="hint">只读</span></div></td>
            </tr>
          </tbody>
        </table>
      </div>
      <InventoryPager :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="changePage" />
    </div>

    <div class="mkt-note-bar">目标商品下架、分类停用或微页面未发布时，该广告会自动跳过并展示下一条。</div>

    <AssetPickerDialog :open="pickerOpen" mode="single" :limit="1" :selected-ids="form.assetId ? [Number(form.assetId)] : []" title="选择弹窗广告图片" caller-label="弹窗广告" @close="pickerOpen = false" @confirm="onPicked" />

    <div v-if="editOpen" class="modal-mask" data-testid="ad-modal" @click.self="editOpen = false">
      <div v-focus-trap="() => { if (!saving) editOpen = false; }" class="dialog" style="width:640px" role="dialog" aria-modal="true" aria-labelledby="ad-dialog-title">
        <div class="dialog-head"><div><div id="ad-dialog-title" class="dialog-title">{{ editItem ? '编辑弹窗广告' : '新建弹窗广告' }}</div><div class="dialog-sub">建议使用 1:1 正方形图片，大小不超过 5MB</div></div><button type="button" class="dialog-close" aria-label="关闭" @click="editOpen = false">×</button></div>
        <div class="dialog-body">
          <DraftRecoveryBar
            v-if="draftAvailable"
            :saved-at="draftAvailable.savedAt"
            @restore="restoreDraft"
            @discard="discardDraft"
          />
          <div class="field"><label>名称 *</label><input v-model="form.title" class="input" maxlength="60" data-testid="ad-title-input" /></div>
          <div class="field">
            <label>广告图片 *</label>
            <div style="display:flex;align-items:center;gap:14px">
              <img v-if="previewImageUrl" :src="previewImageUrl" alt="广告预览" style="width:76px;height:76px;border-radius:14px;object-fit:cover;background:#f5f5f7" />
              <div style="flex:1">
                <div style="display:flex;gap:8px;align-items:center">
                  <input
                    v-model="form.assetId"
                    class="input num"
                    placeholder="请从素材库选择"
                    style="width:140px"
                    readonly
                    data-testid="ad-asset-input"
                  />
                  <button type="button" class="btn btn-secondary" data-testid="ad-pick-image-btn" @click="pickerOpen = true">选择素材</button>
                </div>
                <div class="field-hint">请从素材库选择广告图片（已选素材编号 {{ form.assetId || '未选择' }}），系统会自动获取图片并登记引用。</div>
              </div>
            </div>
          </div>
          <div style="display:grid;grid-template-columns:160px 1fr;gap:12px">
            <div class="field"><label>跳转类型</label><select v-model="form.jumpType" class="select" data-testid="ad-jump-type" @change="onJumpTypeChange"><option value="product">商品</option><option value="category">分类</option><option value="page">微页面</option></select></div>
            <div class="field">
              <label>跳转目标 *</label>

              <div v-if="form.jumpType === 'product'" data-testid="ad-jump-product">
                <div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">
                  <button type="button" class="btn btn-secondary btn-sm" data-testid="ad-product-select-btn" @click="productPickerOpen = true">{{ productPreview ? '更换商品' : '选择商品' }}</button>
                  <span v-if="productResolving" class="hint">商品信息加载中…</span>
                </div>
                <div v-if="productPreview" class="ad-product-summary" data-testid="ad-product-summary">
                  <div v-if="productPreviewImageUrl" class="ad-product-thumb">
                    <img :src="productPreviewImageUrl" alt="" />
                  </div>
                  <div class="ad-product-info">
                    <div class="ad-product-name" :title="productPreview.name">{{ productPreview.name }}</div>
                    <div class="ad-product-meta">
                      <span class="num" data-testid="ad-product-price">{{ formatPriceRange(productPreview.price_min_cents, productPreview.price_max_cents) }}</span>
                      <span data-testid="ad-product-spec">{{ productPreview.spec_summary || '—' }}</span>
                    </div>
                  </div>
                </div>
                <div v-if="productPreview && !productPreview.available" class="mkt-warn-box" data-testid="ad-product-unavailable-tip">{{ AD_PRODUCT_UNAVAILABLE_TIP }}</div>
                <details v-if="isSuper && productPreview" class="tech-details" data-testid="ad-tech-details">
                  <summary>技术详情</summary>
                  <div v-for="row in techDetails" :key="row.label" class="tech-details-row">
                    <span>{{ row.label }}</span>
                    <span class="num">{{ row.value }}</span>
                  </div>
                </details>
              </div>

              <div v-else-if="form.jumpType === 'category'" data-testid="ad-jump-category">
                <div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">
                  <button type="button" class="btn btn-secondary btn-sm" data-testid="ad-category-select-btn" @click="categoryPickerOpen = true">{{ selectedCategoryId ? '更换分类' : '选择分类' }}</button>
                </div>
                <div v-if="selectedCategoryId" class="ad-category-summary" data-testid="ad-category-summary">
                  <span class="chip chip-blue">{{ selectedCategory ? selectedCategory.name : '已选分类（暂不可用）' }}</span>
                  <span v-if="selectedCategory && selectedCategory.status !== 1" class="chip chip-amber">已停用</span>
                </div>
              </div>

              <template v-else>
                <div style="display:flex;gap:8px;align-items:center">
                  <input v-model="form.jumpTarget" class="input num" placeholder="首页填 home，或填写微页面编号" data-testid="ad-jump-target" />
                  <button type="button" class="btn btn-secondary btn-sm" data-testid="ad-jump-copy-btn" @click="copyJumpTarget">复制编号</button>
                  <button type="button" class="btn-link" data-testid="ad-jump-guide-btn" @click="goJumpTargetList">去获取编号</button>
                </div>
                <div class="field-hint" data-testid="ad-jump-guide">{{ jumpTargetGuide }}</div>
              </template>
            </div>
          </div>
          <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
            <div class="field"><label>开始时间（北京时间，24 小时制）</label><DateTime24Input v-model="form.startAt" data-testid="ad-start-input" /><div class="field-hint">格式 YYYY-MM-DD HH:mm，到点自动展示</div></div>
            <div class="field"><label>结束时间（北京时间，24 小时制）</label><DateTime24Input v-model="form.endAt" data-testid="ad-end-input" /><div class="field-hint">留空表示长期展示</div></div>
          </div>
          <div v-if="editItem && (editItem.start_at || editItem.end_at)" class="field-hint">开始 / 结束时间留空将保留原设置；如需调整请填写新的起止时间。</div>
          <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
            <div class="field"><label>优先级（越大越优先）</label><input v-model="form.priority" class="input num" data-testid="ad-priority-input" /></div>
            <div class="field"><label>状态</label><select v-model="form.status" class="select"><option value="enabled">启用</option><option value="disabled">停用</option></select></div>
          </div>
          <div v-if="saveError" class="mkt-error-box" data-testid="ad-save-error">{{ saveError }}</div>
        </div>
        <div class="dialog-foot"><button type="button" class="btn btn-secondary" @click="editOpen = false">取消</button><button type="button" class="btn btn-primary" :disabled="saving" data-testid="ad-save-btn" @click="save">{{ saving ? '保存中…' : '保存' }}</button></div>
      </div>
    </div>

    <ProductSelectorDialog
      :open="productPickerOpen"
      mode="single"
      status="on_sale"
      :selected-ids="selectedProductIds"
      :selected-items="selectedProductOptions"
      title="选择跳转商品"
      @close="productPickerOpen = false"
      @confirm="onProductPicked"
    />

    <CategoryPickerDialog
      :open="categoryPickerOpen"
      :selected-ids="selectedCategoryId ? [selectedCategoryId] : []"
      :max="1"
      :min-count="1"
      title="选择跳转分类"
      subtitle="仅可选择启用中的分类；停用分类不会生效。"
      hide-ids
      @close="categoryPickerOpen = false"
      @confirm="onCategoryPicked"
    />
  </section>
</template>

<style scoped>
.ad-product-summary { display: flex; align-items: center; gap: 10px; margin-top: 8px; padding: 8px 10px; border: 1px solid var(--line); border-radius: 10px; background: var(--surface-2); }
.ad-product-thumb { width: 40px; height: 40px; border-radius: 8px; overflow: hidden; background: var(--gray-soft); display: grid; place-items: center; font-size: 10px; color: var(--text-3); flex: 0 0 auto; }
.ad-product-thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
.ad-product-info { min-width: 0; flex: 1; }
.ad-product-name { font-size: 13px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ad-product-meta { display: flex; gap: 10px; font-size: 12px; color: var(--text-2); margin-top: 2px; }
.ad-category-summary { display: flex; align-items: center; gap: 6px; margin-top: 8px; flex-wrap: wrap; }
.tech-details { margin-top: 8px; font-size: 12px; color: var(--text-2); }
.tech-details summary { cursor: pointer; user-select: none; }
.tech-details-row { display: flex; justify-content: space-between; gap: 12px; padding: 4px 0; border-bottom: 1px dashed var(--line); }
</style>
