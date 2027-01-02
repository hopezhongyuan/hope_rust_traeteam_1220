<script setup lang="ts">
import { computed, nextTick, onMounted, reactive, ref, watch } from 'vue';
import Icon from '../components/Icon.vue';
import AssetPickerDialog from '../components/assets/AssetPickerDialog.vue';
import DraftRecoveryBar from '../components/DraftRecoveryBar.vue';
import ScheduleDialog from '../components/ScheduleDialog.vue';
import { api } from '../api/endpoints';
import { ApiClientError } from '../api/client';
import type {
  CategoryAdminItem,
  ImageInput,
  ProductAdminDetail,
  ProductCreateRequest,
  ProductUpdateRequest,
  ScheduleState,
  PickerSelected,
} from '../api/types';
import { navigate, route, syncRoute } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { sanitizeMerchantMessage } from '../utils/merchantError';
import {
  formatPriceRange,
  formatFullTime,
  isRichHtmlEmpty,
  isValidBusinessCode,
  yuanToCents,
  parsePurchaseLimitInput,
} from '../utils/format';
import { clearSessionDraft, loadSessionDraft, saveSessionDraft, type SessionDraft } from '../utils/sessionDraft';
import {
  MAX_SKU_COUNT,
  MAX_SPEC_GROUPS,
  MAX_SPEC_VALUES,
  cartesianCount,
  reconcileSkuDrafts,
  buildSkuInputs,
  validateSkuRow,
  type SkuDraft,
  type SpecGroupDraft,
} from '../utils/sku';

const categories = ref<CategoryAdminItem[]>([]);
const detail = ref<ProductAdminDetail | null>(null);
const productId = ref<number | null>(null);
const pageLoading = ref(false);
const loadError = ref('');
const dirty = ref(false);
const saving = ref(false);
const spuGenerating = ref(false);
const skuCodeSaving = ref(false);

const name = ref('');
const spuCode = ref('');
const level1Id = ref('');
const categoryId = ref('');
const excludeMemberDiscount = ref(false);
const purchaseLimitInput = ref('0');
const mainImage = ref<ImageInput | null>(null);
const images = ref<ImageInput[]>([]);
const detailHtml = ref('');
const richSourceMode = ref(false);
const richBodyRef = ref<HTMLElement | null>(null);

const specGroups = ref<SpecGroupDraft[]>([]);
const skuRows = ref<SkuDraft[]>([]);
const newValueDrafts = reactive<Record<string, string>>({});
const groupErrors = reactive<Record<string, string>>({});
let groupSeq = 0;

const fieldErrors = reactive<Record<string, string>>({});
const serverBanner = ref('');
const skuCodeBanner = ref('');
const attemptedPublish = ref(false);
const showEmptySkuHints = ref(false);
const versionConflict = ref(false);
let hydrating = false;
let loadedRouteId = '';

interface ProductDraftPayload {
  name: string;
  spuCode: string;
  level1Id: string;
  categoryId: string;
  excludeMemberDiscount: boolean;
  purchaseLimitInput: string;
  mainImage: ImageInput | null;
  images: ImageInput[];
  detailHtml: string;
  specGroups: SpecGroupDraft[];
  skuRows: SkuDraft[];
}

const draftAvailable = ref<SessionDraft<ProductDraftPayload> | null>(null);
let draftTimer: ReturnType<typeof setTimeout> | null = null;
let restoringDraft = false;

function draftRouteKey(): string {
  return `product:${productId.value ?? 'new'}`;
}

function productDraftPayload(): ProductDraftPayload {
  return {
    name: name.value,
    spuCode: spuCode.value,
    level1Id: level1Id.value,
    categoryId: categoryId.value,
    excludeMemberDiscount: excludeMemberDiscount.value,
    purchaseLimitInput: purchaseLimitInput.value,
    mainImage: mainImage.value,
    images: images.value,
    detailHtml: detailHtml.value,
    specGroups: specGroups.value,
    skuRows: skuRows.value,
  };
}

function refreshDraftAvailability(): void {
  draftAvailable.value = session.canWrite ? loadSessionDraft<ProductDraftPayload>(session.user?.id, draftRouteKey()) : null;
}

function clearCurrentDraft(): void {
  clearSessionDraft(session.user?.id, draftRouteKey());
  draftAvailable.value = null;
}

function restoreDraft(): void {
  const draft = draftAvailable.value;
  if (!draft) return;
  const p = draft.payload;
  restoringDraft = true;
  name.value = p.name || '';
  spuCode.value = p.spuCode || '';
  level1Id.value = p.level1Id || '';
  categoryId.value = p.categoryId || '';
  excludeMemberDiscount.value = Boolean(p.excludeMemberDiscount);
  purchaseLimitInput.value = p.purchaseLimitInput ?? '0';
  mainImage.value = p.mainImage ?? null;
  images.value = Array.isArray(p.images) ? p.images.map((i) => ({ ...i })) : [];
  detailHtml.value = p.detailHtml || '';
  specGroups.value = Array.isArray(p.specGroups) ? p.specGroups.map((g) => ({ ...g, values: [...(g.values || [])] })) : [];
  skuRows.value = Array.isArray(p.skuRows) ? p.skuRows.map((r) => ({ ...r })) : reconcileSkuDrafts(specGroups.value, [], []);
  draftAvailable.value = null;
  dirty.value = true;
  nextTick(() => {
    syncRichDom();
    restoringDraft = false;
  });
}

function discardDraft(): void {
  clearCurrentDraft();
}

// 05 真实素材选择器
const assetDialogOpen = ref(false);
const assetDialogMode = ref<'main' | 'carousel' | 'detail'>('main');
const assetPickerMode = computed<'single' | 'multiple'>(() => (assetDialogMode.value === 'main' ? 'single' : 'multiple'));
const assetPickerLimit = computed(() => (assetDialogMode.value === 'main' ? 1 : 9));
const assetPickerSelectedIds = computed<number[]>(() => {
  if (assetDialogMode.value === 'main') {
    return mainImage.value?.asset_id ? [mainImage.value.asset_id] : [];
  }
  if (assetDialogMode.value === 'carousel') {
    return images.value.map((item) => item.asset_id).filter((id): id is number => Boolean(id));
  }
  return [];
});
const assetPickerTitle = computed(() => {
  if (assetDialogMode.value === 'main') return '选择商品主图';
  if (assetDialogMode.value === 'carousel') return '选择轮播图（按选择顺序回填）';
  return '选择详情插图';
});
const assetPickerCaller = computed(() => {
  if (assetDialogMode.value === 'main') return '商品主图（需 1:1、≥800×800、≤5MB）';
  if (assetDialogMode.value === 'carousel') return '商品轮播图（需 1:1、≥800×800、≤5MB，确认后整体按顺序回填）';
  return '商品详情插图（原图插入富文本）';
});

const level1Options = computed(() => categories.value.filter((c) => c.level === 1));
const level2Options = computed(() => {
  const parentId = Number(level1Id.value);
  const list = categories.value.filter((c) => c.level === 2 && c.parent_id === parentId);
  return list;
});
const selectedCategory = computed(() => categories.value.find((c) => c.id === Number(categoryId.value)));
const categoryPathLabel = computed(() => {
  if (!selectedCategory.value) return '未选择';
  const p = level1Options.value.find((item) => item.id === selectedCategory.value!.parent_id);
  return p ? `${p.name} / ${selectedCategory.value.name}` : selectedCategory.value.name;
});

const statusValue = computed(() => detail.value?.status || 'draft');
const spuReadonly = computed(() => detail.value?.spu_code_readonly || statusValue.value === 'on_sale');
const specsReadonly = computed(() => detail.value?.specs_readonly || statusValue.value === 'on_sale');
const inventoryConnected = computed(() => detail.value?.inventory_connected ?? false);

const rowErrors = computed(() =>
  skuRows.value.map((row) =>
    validateSkuRow(row, skuRows.value, {
      forPublish: attemptedPublish.value,
      showEmptyHints: showEmptySkuHints.value,
    }),
  ),
);

const skuDuplicateCount = computed(() => {
  const seen = new Map<string, number>();
  for (const r of skuRows.value) {
    const c = r.code.trim();
    if (c) seen.set(c, (seen.get(c) || 0) + 1);
  }
  return [...seen.values()].filter((n) => n > 1).length;
});

const localPriceRange = computed(() => {
  const cents = skuRows.value.map((r) => yuanToCents(r.priceInput)).filter((v): v is number => v !== null);
  if (!cents.length) return '未定价';
  return formatPriceRange(Math.min(...cents), Math.max(...cents));
});

const specGroupsValid = computed(() => {
  const names = new Set<string>();
  for (const g of specGroups.value) {
    const n = g.name.trim();
    if (n.length < 1 || n.length > 6 || names.has(n)) return false;
    names.add(n);
    if (g.values.length < 1 || g.values.length > MAX_SPEC_VALUES) return false;
    const vals = new Set<string>();
    for (const v of g.values) {
      const t = v.trim();
      if (!t || t.length > 12 || vals.has(t)) return false;
      vals.add(t);
    }
  }
  return cartesianCount(specGroups.value) <= MAX_SKU_COUNT;
});

interface CheckItem {
  key: string;
  ok: boolean;
  title: string;
  sub: string;
}

const checklist = computed<CheckItem[]>(() => {
  const nameOk = name.value.trim().length >= 2 && name.value.trim().length <= 60;
  const spuOk = isValidBusinessCode(spuCode.value) && !fieldErrors.spu_code;
  const catOk = Boolean(selectedCategory.value && selectedCategory.value.level === 2 && selectedCategory.value.status === 1);
  const mainOk = Boolean(mainImage.value?.url || mainImage.value?.asset_id) && images.value.length <= 9;
  const detailOk = !isRichHtmlEmpty(detailHtml.value);
  const codeErrs = skuRows.value.map((row, i) => {
    const code = row.code.trim();
    if (!code || !isValidBusinessCode(code)) return true;
    return skuRows.value.some((other, j) => j !== i && other.code.trim() === code);
  });
  const codesOk = skuRows.value.length >= 1 && !codeErrs.some(Boolean);
  const pricesOk = skuRows.value.length >= 1 && skuRows.value.every((r) => yuanToCents(r.priceInput) !== null);

  return [
    {
      key: 'name',
      ok: nameOk,
      title: nameOk ? `商品名称：${name.value.trim()}（${name.value.trim().length} 字）` : '商品名称需为 2–60 个字符',
      sub: '去首尾空格后 2–60 字，禁止纯空格',
    },
    {
      key: 'spu',
      ok: spuOk,
      title: spuOk ? `SPU 编码：${spuCode.value.trim()}` : spuCode.value.trim() ? 'SPU 编码格式不合法' : 'SPU 编码未填写',
      sub: spuReadonly.value ? '上架后只读 · 全局唯一 · 软删后仍占用' : '4–32 位字母/数字/-/_，可手填或生成',
    },
    {
      key: 'category',
      ok: catOk,
      title: catOk ? `末级分类：${categoryPathLabel.value}` : '未选择有效的已启用二级分类',
      sub: '只能挂二级分类，一级分类仅分组',
    },
    {
      key: 'images',
      ok: mainOk,
      title: `主图 ${mainImage.value ? '1' : '0'} 张 · 轮播 ${images.value.length} 张`,
      sub: '主图 1:1 ≥800×800 ≤5MB；轮播最多 9 张（上架前至少 1 张主图）',
    },
    {
      key: 'detail',
      ok: detailOk,
      title: detailOk ? '商品详情已填写' : '商品详情未填写',
      sub: '保存后在商品详情页展示',
    },
    {
      key: 'skus',
      ok: codesOk,
      title: codesOk ? `SKU ${skuRows.value.length} 个，编码唯一且格式合法` : `SKU ${skuRows.value.length} 个，存在未填、格式错误、重复或组合超限`,
      sub: skuGroupsErrorText.value || '编码 4–32 位字母/数字/-/_，全局唯一不复用',
    },
    {
      key: 'prices',
      ok: pricesOk,
      title: pricesOk ? `价格区间 ${localPriceRange.value}，均为有效正整数分` : '存在未填写或超出 ¥0.01–¥9,999,999.99 的 SKU 价格',
      sub: inventoryConnected.value
        ? `可用库存合计 ${detail.value?.stock_total ?? 0} 件`
        : '保存商品后自动计算可用库存',
    },
  ];
});

const skuGroupsErrorText = computed(() => {
  if (cartesianCount(specGroups.value) > MAX_SKU_COUNT) return `当前组合 ${cartesianCount(specGroups.value)} 个，超过上限 200`;
  if (!specGroupsValid.value) return '规格项名需 1–6 字且不重复、每项 1–20 个值（1–12 字）';
  return '';
});

function statusChipClass(status: string): string {
  return status === 'on_sale' ? 'chip-green' : 'chip-gray';
}
function statusText(status: string): string {
  return status === 'on_sale' ? '已上架' : status === 'off_sale' ? '已下架' : '草稿';
}

function markDirty(): void {
  if (!hydrating) dirty.value = true;
}

watch([name, spuCode, level1Id, categoryId, excludeMemberDiscount, purchaseLimitInput, mainImage, images, detailHtml, specGroups, skuRows], markDirty, { deep: true });

function syncRichDom(): void {
  if (richBodyRef.value && richBodyRef.value.innerHTML !== detailHtml.value) {
    richBodyRef.value.innerHTML = detailHtml.value || '';
  }
}

function onRichInput(): void {
  if (richBodyRef.value) detailHtml.value = richBodyRef.value.innerHTML;
}

function execRich(command: string, arg?: string): void {
  if (!richBodyRef.value) return;
  richBodyRef.value.focus();
  document.execCommand(command, false, arg);
  onRichInput();
}

watch(richSourceMode, async () => {
  await nextTick();
  syncRichDom();
});

function hydrateFromDetail(d: ProductAdminDetail): void {
  hydrating = true;
  detail.value = d;
  productId.value = d.id;
  name.value = d.name;
  spuCode.value = d.spu_code || '';
  const cat = categories.value.find((c) => c.id === d.category_id);
  level1Id.value = cat?.parent_id ? String(cat.parent_id) : '';
  categoryId.value = d.category_id ? String(d.category_id) : '';
  excludeMemberDiscount.value = d.exclude_member_discount;
  purchaseLimitInput.value = String(d.purchase_limit ?? 0);
  mainImage.value = d.main_image_url ? { url: d.main_image_url, asset_id: d.main_image_asset_id || undefined } : null;
  images.value = (d.image_urls || []).map((u, i) => ({ url: u, asset_id: d.image_asset_ids?.[i] || undefined }));
  detailHtml.value = d.detail_html || '';
  specGroups.value = d.spec_groups.map((g) => ({ key: `sg-${++groupSeq}`, name: g.name, values: g.values.map((v) => v.value) }));
  skuRows.value = reconcileSkuDrafts(specGroups.value, [], d.skus);
  for (const k of Object.keys(fieldErrors)) delete fieldErrors[k];
  for (const k of Object.keys(groupErrors)) delete groupErrors[k];
  serverBanner.value = '';
  skuCodeBanner.value = '';
  versionConflict.value = false;
  attemptedPublish.value = false;
  dirty.value = false;
  nextTick(() => {
    syncRichDom();
    hydrating = false;
    dirty.value = false;
    refreshDraftAvailability();
  });
}

async function loadCategories(): Promise<void> {
  const res = await api.categories();
  categories.value = res.items;
}

async function loadProduct(id: number): Promise<void> {
  pageLoading.value = true;
  loadError.value = '';
  try {
    const d = await api.productDetail(id);
    hydrateFromDetail(d);
  } catch (err) {
    if (err instanceof ApiClientError && err.status === 403) return;
    loadError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '商品加载失败') : '商品加载失败';
  } finally {
    pageLoading.value = false;
  }
}

async function initFromRoute(): Promise<void> {
  const idStr = route.query.id || '';
  loadedRouteId = idStr;
  if (idStr) {
    await Promise.all([loadCategories(), loadProduct(Number(idStr))]);
  } else {
    pageLoading.value = true;
    try {
      if (!categories.value.length) await loadCategories();
    } finally {
      pageLoading.value = false;
    }
    resetEmptyForm();
  }
}

function resetEmptyForm(): void {
  hydrating = true;
  detail.value = null;
  productId.value = null;
  name.value = '';
  spuCode.value = '';
  level1Id.value = '';
  categoryId.value = '';
  excludeMemberDiscount.value = false;
  purchaseLimitInput.value = '0';
  mainImage.value = null;
  images.value = [];
  detailHtml.value = '';
  specGroups.value = [];
  skuRows.value = reconcileSkuDrafts([], []);
  dirty.value = false;
  attemptedPublish.value = false;
  showEmptySkuHints.value = false;
  nextTick(() => {
    syncRichDom();
    hydrating = false;
    dirty.value = false;
    refreshDraftAvailability();
  });
}

watch(
  () => route.fullKey,
  () => {
    if (route.path !== '/admin/product/edit') return;
    const idStr = route.query.id || '';
    if (idStr === loadedRouteId) return;
    loadedRouteId = idStr;
    void initFromRoute();
  },
);

onMounted(initFromRoute);

watch(
  () => JSON.stringify(productDraftPayload()),
  () => {
    if (pageLoading.value || hydrating || restoringDraft || !dirty.value || !session.canWrite || !session.user?.id) return;
    if (draftTimer) clearTimeout(draftTimer);
    draftTimer = setTimeout(() => {
      draftTimer = null;
      if (!dirty.value || hydrating) return;
      saveSessionDraft(session.user?.id, draftRouteKey(), productDraftPayload());
    }, 800);
  },
);

function onLevel1Change(): void {
  const options = level2Options.value.filter((c) => c.status === 1);
  if (!options.some((c) => String(c.id) === categoryId.value)) {
    categoryId.value = options[0] ? String(options[0].id) : '';
  }
}

async function generateSpu(): Promise<void> {
  if (spuReadonly.value || spuGenerating.value) return;
  spuGenerating.value = true;
  fieldErrors.spu_code = '';
  try {
    const res = await api.generateSpuCode();
    spuCode.value = res.spu_code;
    showToast(`已生成 ${res.spu_code}（保存后占用序号，再次点击前请先保存）`);
  } catch (err) {
    if (!(err instanceof ApiClientError && err.status === 403)) {
      fieldErrors.spu_code = err instanceof Error ? sanitizeMerchantMessage(err.message, '生成失败') : '生成失败';
    }
  } finally {
    spuGenerating.value = false;
  }
}

// 图片录入
function openAssetDialog(mode: 'main' | 'carousel' | 'detail'): void {
  assetDialogMode.value = mode;
  assetDialogOpen.value = true;
}

function toImageInput(item: PickerSelected): ImageInput {
  return { asset_id: item.asset_id, url: item.url };
}

function onAssetConfirm(picked: PickerSelected[]): void {
  if (!picked.length) {
    assetDialogOpen.value = false;
    return;
  }
  if (assetDialogMode.value === 'main') {
    mainImage.value = toImageInput(picked[0]);
    showToast('已选择主图，保存商品后生效');
  } else if (assetDialogMode.value === 'carousel') {
    if (picked.length > 9) {
      showToast('轮播图最多 9 张');
      return;
    }
    images.value = picked.map(toImageInput);
    showToast(`已按选择顺序回填 ${picked.length} 张轮播图，保存商品后同步引用`);
  } else {
    const tags = picked
      .map((item) => `<p><img src="${item.url.replace(/"/g, '&quot;')}" data-asset-id="${item.asset_id}" alt="详情图" style="max-width:100%;height:auto" /></p>`)
      .join('');
    detailHtml.value = `${detailHtml.value}${tags}`;
    nextTick(() => {
      syncRichDom();
      dirty.value = true;
    });
    showToast(`已插入 ${picked.length} 张素材原图到详情`);
  }
  assetDialogOpen.value = false;
}

// 规格维护
function reconcileLocalSkus(): void {
  skuRows.value = reconcileSkuDrafts(specGroups.value, skuRows.value);
}

function uniqueSpecName(): string {
  const candidates = ['颜色', '尺码', '版型', '材质', '规格项'];
  for (const c of candidates) {
    if (!specGroups.value.some((g) => g.name.trim() === c)) return c;
  }
  return `规格${specGroups.value.length + 1}`.slice(0, 6);
}

function addSpecGroup(): void {
  if (specsReadonly.value) return;
  if (specGroups.value.length >= MAX_SPEC_GROUPS) {
    showToast('规格项最多 3 个');
    return;
  }
  const nextGroups = [...specGroups.value, { key: `sg-${++groupSeq}`, name: uniqueSpecName(), values: ['选项1'] }];
  if (cartesianCount(nextGroups) > MAX_SKU_COUNT) {
    groupErrors[specGroups.value[0].key] = `当前组合超过上限 ${MAX_SKU_COUNT}`;
    showToast(`当前组合超过上限 ${MAX_SKU_COUNT}`);
    return;
  }
  specGroups.value = nextGroups;
  reconcileLocalSkus();
  dirty.value = true;
}

function removeSpecGroup(index: number): void {
  if (specsReadonly.value) return;
  const nextGroups = specGroups.value.filter((_, i) => i !== index);
  if (!warnIfStockBlocked(nextGroups)) return;
  specGroups.value = nextGroups;
  reconcileLocalSkus();
  dirty.value = true;
}

function warnIfStockBlocked(nextGroups: SpecGroupDraft[]): boolean {
  const nextKeys = new Set<string>();
  reconcileSkuDrafts(nextGroups, []).forEach((r) => nextKeys.add(r.key));
  const removed = skuRows.value.filter((r) => !nextKeys.has(r.key));
  const withStock = removed.find((r) => (r.availableStock ?? 0) > 0);
  if (withStock) {
    showToast(`规格下有 ${withStock.availableStock} 件库存，暂不能移除`);
    serverBanner.value = `SKU「${withStock.specText}」可用库存 ${withStock.availableStock} 件，无法移除该规格值；请先处理库存后再移除。`;
    return false;
  }
  return true;
}

function addSpecValue(g: SpecGroupDraft): void {
  if (specsReadonly.value) return;
  groupErrors[g.key] = '';
  const raw = (newValueDrafts[g.key] || '').trim();
  if (!raw || raw.length > 12) {
    groupErrors[g.key] = '规格值需为 1–12 个字符';
    return;
  }
  if (g.values.includes(raw)) {
    groupErrors[g.key] = `规格值「${raw}」已存在`;
    return;
  }
  if (g.values.length >= MAX_SPEC_VALUES) {
    groupErrors[g.key] = `每个规格项最多 ${MAX_SPEC_VALUES} 个规格值`;
    return;
  }
  const nextGroups = specGroups.value.map((item) => (item.key === g.key ? { ...item, values: [...item.values, raw] } : item));
  const count = cartesianCount(nextGroups);
  if (count > MAX_SKU_COUNT) {
    groupErrors[g.key] = `当前组合 ${count} 个，超过上限 ${MAX_SKU_COUNT}`;
    return;
  }
  specGroups.value = nextGroups;
  newValueDrafts[g.key] = '';
  reconcileLocalSkus();
  dirty.value = true;
}

function removeSpecValue(g: SpecGroupDraft, value: string): void {
  if (specsReadonly.value) return;
  if (g.values.length <= 1) {
    groupErrors[g.key] = '每个规格项至少保留 1 个规格值；如无需该规格项请移除整个规格';
    return;
  }
  const nextGroups = specGroups.value.map((item) =>
    item.key === g.key ? { ...item, values: item.values.filter((v) => v !== value) } : item,
  );
  if (!warnIfStockBlocked(nextGroups)) return;
  const beforeCount = skuRows.value.length;
  specGroups.value = nextGroups;
  reconcileLocalSkus();
  const removedCount = beforeCount - skuRows.value.length;
  if (removedCount > 0) {
    showToast(`已移除规格值「${value}」，联动移除 ${removedCount} 条 SKU（保存后生效，编码仍占用）`, 4000);
  }
  dirty.value = true;
}

// 编码生成与保存
async function generateSkuCodesBatch(): Promise<void> {
  if (specsReadonly.value) {
    showToast('上架后 SKU 编码只读，请先下架');
    return;
  }
  if (!specGroupsValid.value) {
    serverBanner.value = skuGroupsErrorText.value || '规格配置不合法，无法保存生成编码';
    return;
  }
  skuCodeSaving.value = true;
  try {
    const saved = await saveDraftCore(true);
    if (!saved) return;
    await api.generateSkuCodes(saved.id);
    const fresh = await api.productDetail(saved.id);
    hydrateFromDetail(fresh);
    showEmptySkuHints.value = true;
    showToast(`已为缺失编码的 SKU 生成编码，请逐行补全价格（空价格已标红提示）`, 3600);
  } catch (err) {
    if (!(err instanceof ApiClientError && err.status === 403)) {
      serverBanner.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '批量生成编码失败') : '批量生成编码失败';
    }
  } finally {
    skuCodeSaving.value = false;
  }
}

function validateDraftClient(): string {
  const trimmedName = name.value.trim();
  if (trimmedName.length < 2 || trimmedName.length > 60) {
    fieldErrors.name = '商品名称需为 2–60 个字符';
    return fieldErrors.name;
  }
  delete fieldErrors.name;
  if (spuCode.value.trim() && !isValidBusinessCode(spuCode.value)) {
    fieldErrors.spu_code = 'SPU 编码需为 4–32 位字母、数字、- 或 _';
    return fieldErrors.spu_code;
  }
  delete fieldErrors.spu_code;
  const pl = parsePurchaseLimitInput(purchaseLimitInput.value);
  if (!pl.ok) {
    fieldErrors.purchase_limit = pl.error;
    return pl.error;
  }
  delete fieldErrors.purchase_limit;
  if (!specGroupsValid.value) return skuGroupsErrorText.value || '规格配置不合法';

  for (let i = 0; i < skuRows.value.length; i++) {
    const errs = validateSkuRow(skuRows.value[i], skuRows.value, { forPublish: false, showEmptyHints: false });
    if (errs.code || errs.price || errs.initialStock) {
      return `SKU「${skuRows.value[i].specText}」：${errs.code || errs.price || errs.initialStock}`;
    }
  }
  const built = buildSkuInputs(skuRows.value, { specsReadonly: specsReadonly.value });
  if (built.blockers.length) return built.blockers[0];
  return '';
}

async function saveDraftCore(silentToast = false): Promise<ProductAdminDetail | null> {
  serverBanner.value = '';
  const validationError = validateDraftClient();
  if (validationError) {
    serverBanner.value = `保存校验未通过：${validationError}`;
    showToast(serverBanner.value);
    return null;
  }

  const specPayload = specGroups.value.map((g) => ({ name: g.name.trim(), values: g.values.map((v) => v.trim()) }));
  const { inputs: skusPayload } = buildSkuInputs(skuRows.value, { specsReadonly: specsReadonly.value });
  const mainPayload: ImageInput | null =
    mainImage.value && (mainImage.value.asset_id || mainImage.value.url)
      ? { asset_id: mainImage.value.asset_id ?? undefined, url: mainImage.value.url || undefined }
      : null;
  const imagesPayload: ImageInput[] = images.value
    .filter((i) => i.asset_id || i.url)
    .map((i) => ({ asset_id: i.asset_id ?? undefined, url: i.url || undefined }));

  try {
    let saved: ProductAdminDetail;
    if (productId.value === null) {
      const body: ProductCreateRequest = {
        name: name.value.trim(),
        spu_code: spuCode.value.trim() || null,
        category_id: categoryId.value ? Number(categoryId.value) : null,
        main_image: mainPayload,
        images: imagesPayload,
        detail_html: detailHtml.value,
        exclude_member_discount: excludeMemberDiscount.value,
        purchase_limit: parsePurchaseLimitInput(purchaseLimitInput.value).value,
        spec_groups: specPayload,
        skus: skusPayload,
      };
      saved = await api.createProduct(body);
      loadedRouteId = String(saved.id);
      history.replaceState(null, '', `${location.pathname}${location.search}#edit?id=${saved.id}`);
      syncRoute();
    } else {
      const body: ProductUpdateRequest = {
        version: detail.value?.version,
        name: name.value.trim(),
        spu_code: spuCode.value.trim(),
        category_id: categoryId.value ? Number(categoryId.value) : undefined,
        main_image: mainPayload || undefined,
        images: imagesPayload,
        detail_html: detailHtml.value,
        exclude_member_discount: excludeMemberDiscount.value,
        purchase_limit: parsePurchaseLimitInput(purchaseLimitInput.value).value,
        spec_groups: specsReadonly.value ? undefined : specPayload,
        skus: skusPayload,
      };
      saved = await api.updateProduct(productId.value, body);
    }
    clearSessionDraft(session.user?.id, draftRouteKey());
    hydrateFromDetail(saved);
    clearSessionDraft(session.user?.id, draftRouteKey());
    draftAvailable.value = null;
    if (!silentToast) showToast(`草稿已保存 · 版本 v${saved.version}`);
    return saved;
  } catch (err) {
    if (err instanceof ApiClientError) {
      if (err.status === 403) return null;
      serverBanner.value = sanitizeMerchantMessage(err.message, '保存失败，请稍后重试');
      if (err.code === 'VERSION_CONFLICT') versionConflict.value = true;
      if (err.field) fieldErrors[err.field] = sanitizeMerchantMessage(err.message, '字段校验未通过');
      if (err.field === 'code' || err.code === 'SKU_CODE_TAKEN') skuCodeBanner.value = sanitizeMerchantMessage(err.message, '商品编码不可用，请修改后重试');
      if (err.code === 'PUBLISH_VALIDATION_FAILED' && err.details?.errors?.length) {
        serverBanner.value = `${sanitizeMerchantMessage(err.message, '上架校验未通过')}：${err.details.errors.map((e) => sanitizeMerchantMessage(e, '校验未通过')).join('；')}`;
      }
    } else {
      serverBanner.value = '保存失败，请检查网络后重试';
    }
    return null;
  }
}

async function saveDraft(): Promise<void> {
  if (saving.value) return;
  saving.value = true;
  try {
    await saveDraftCore(false);
  } finally {
    saving.value = false;
  }
}

async function saveAndPublish(): Promise<void> {
  if (saving.value) return;
  attemptedPublish.value = true;
  showEmptySkuHints.value = true;
  const failed = checklist.value.find((c) => !c.ok);
  if (failed) {
    serverBanner.value = `上架校验未通过：${failed.title}`;
    showToast(serverBanner.value, 4000);
    await nextTick();
    const anchor = document.querySelector(`[data-field-anchor="${failed.key}"]`);
    anchor?.scrollIntoView({ behavior: 'smooth', block: 'center' });
    return;
  }
  saving.value = true;
  try {
    const saved = await saveDraftCore(true);
    if (!saved) return;
    try {
      const published = await api.publishProduct(saved.id);
      hydrateFromDetail(published);
      showToast('上架成功：状态已变更为已上架，小程序可实时读取');
    } catch (err) {
      if (err instanceof ApiClientError && err.code === 'PRODUCT_ALREADY_ON_SALE') {
        showToast('商品已上架');
        const fresh = await api.productDetail(saved.id);
        hydrateFromDetail(fresh);
      } else if (err instanceof ApiClientError) {
        serverBanner.value = `${sanitizeMerchantMessage(err.message, '上架失败，请稍后重试')}${err.details?.errors?.length ? `：${err.details.errors.map((e) => sanitizeMerchantMessage(e, '校验未通过')).join('；')}` : ''}`;
      }
    }
  } finally {
    saving.value = false;
  }
}

async function reloadLatest(): Promise<void> {
  if (productId.value) await loadProduct(productId.value);
}

function goBackToList(): void {
  const saved = sessionStorage.getItem('hope.admin.listReturn');
  if (saved && saved.startsWith('#')) {
    const target = saved.replace(/^#/, '');
    window.history.pushState(null, '', `${location.pathname}${location.search}#${target}`);
    window.dispatchEvent(new PopStateEvent('popstate'));
  } else {
    navigate('list');
  }
}

function scrollToSkuRow(index: number): void {
  const el = document.querySelector(`[data-sku-row-index="${index}"]`);
  el?.scrollIntoView({ behavior: 'smooth', block: 'center' });
}

function focusCheckItem(key: string): void {
  const anchor = document.querySelector(`[data-field-anchor="${key}"]`);
  anchor?.scrollIntoView({ behavior: 'smooth', block: 'center' });
  if (key === 'skus' || key === 'prices') {
    const idx = rowErrors.value.findIndex((e) => e.code || e.price);
    if (idx >= 0) scrollToSkuRow(idx);
  }
}

// 定时弹层
const scheduleOpen = ref(false);
function openScheduleModal(): void {
  if (!productId.value) {
    showToast('请先保存草稿获得商品 ID 后再设置定时');
    return;
  }
  scheduleOpen.value = true;
}
function onScheduleSaved(state: ScheduleState): void {
  if (detail.value) {
    detail.value = {
      ...detail.value,
      scheduled_action: state.scheduled_action,
      scheduled_at: state.scheduled_at,
      schedule_failed: state.schedule_failed,
      schedule_fail_reason: state.schedule_fail_reason,
    };
  }
}

function openMpPreview(): void {
  if (!productId.value) {
    showToast('请先保存草稿后再预览小程序商品');
    return;
  }
  window.open(`http://localhost:5174/#/pages/product/detail?id=${productId.value}`, '_blank', 'noopener');
}

const scheduleSummary = computed(() => {
  if (!detail.value?.scheduled_action || !detail.value.scheduled_at) return '未设置';
  return `${detail.value.scheduled_action === 'on_sale' ? '上架' : '下架'} ${formatFullTime(detail.value.scheduled_at)}`;
});
</script>

<template>
  <section class="page" data-page="edit">
    <Teleport to="#admin-top-actions" defer>
      <button class="btn btn-secondary" @click="openMpPreview">预览小程序</button>
        <button class="btn btn-secondary" :disabled="saving" data-testid="top-save-draft" @click="saveDraft">{{ saving ? '处理中…' : '保存草稿' }}</button>
        <button class="btn btn-primary" :disabled="saving || statusValue === 'on_sale'" data-testid="top-save-publish" @click="saveAndPublish">{{ statusValue === 'on_sale' ? '已上架' : '保存并上架' }}</button>
    </Teleport>
    <div class="edit-head">
      <div style="min-width:0">
        <div class="back-link" @click="goBackToList"><Icon name="back" :size="13" />返回商品列表</div>
        <div class="edit-title-line">
          <div class="edit-title" data-testid="edit-title">{{ name || '新建商品' }}</div>
          <span class="chip" :class="statusChipClass(statusValue)"><span class="dot"></span>{{ statusText(statusValue) }}</span>
          <span v-if="detail?.schedule_failed" class="chip chip-red" :title="detail.schedule_fail_reason || ''">定时失败</span>
          <span class="chip chip-blue"><Icon name="clock" :size="10" />{{ scheduleSummary === '未设置' ? '未设置定时' : scheduleSummary }}</span>
          <span v-if="!session.canWrite" class="chip chip-gray"><Icon name="lock" :size="10" />当前角色只读</span>
        </div>
        <div class="edit-sub">
          <span class="num">{{ spuCode || 'SPU 待填写' }}</span>
          <span v-if="detail">最后保存 {{ formatFullTime(detail.updated_at) }}</span>
          <span v-if="detail" class="num">版本 v{{ detail.version }}</span>
          <span v-else>新商品 · 尚未入库</span>
        </div>
      </div>
</div>

    <DraftRecoveryBar v-if="draftAvailable" :saved-at="draftAvailable.savedAt" @restore="restoreDraft" @discard="discardDraft" />

    <div class="notice" style="margin-bottom:16px">
      <Icon name="info" :size="14" /><span>图片保存后会登记素材引用；初始库存仅草稿首次填写，提交后自动生成初始入库单，可用库存以实时数据为准。</span>
    </div>

    <div v-if="!session.canWrite" class="notice notice-amber" style="margin-bottom:16px">
      <Icon name="lock" :size="14" />
      <div>当前账号仅可查看商品，无法保存、上架或删除。如需操作请联系超级管理员开通商品编辑权限。</div>
    </div>

    <div v-if="pageLoading" class="card"><div class="card-body"><div class="skeleton" style="height:24px;width:40%;margin-bottom:20px"></div><div class="skeleton" style="height:220px;width:100%"></div></div></div>

    <template v-else>
      <div v-if="loadError" class="alert-banner" style="margin:0 0 16px"><Icon name="alert" :size="14" /><div style="flex:1">{{ loadError }}</div><button class="btn-link" @click="reloadLatest">重试</button></div>

      <div v-if="serverBanner" class="card" style="margin-bottom:16px;border-color:#f3cbd2" data-testid="edit-server-banner">
        <div class="card-body" style="padding:14px 18px">
          <div style="display:flex;gap:10px;align-items:flex-start;color:var(--red);font-size:13px">
            <Icon name="alert" :size="15" />
            <div style="flex:1">
              <div style="font-weight:600">{{ serverBanner }}</div>
              <div v-if="skuDuplicateCount" class="field-error" style="margin-top:4px">当前表内存在编码重复，请修改重复行。</div>
            </div>
            <button v-if="versionConflict" class="btn btn-sm btn-secondary" @click="reloadLatest">刷新最新版本</button>
            <button v-else class="dialog-close" aria-label="关闭提示" @click="serverBanner = ''"><Icon name="close" :size="11" /></button>
          </div>
        </div>
      </div>

      <div v-if="detail?.deleted_at" class="notice notice-amber" style="margin-bottom:16px">
        <Icon name="alert" :size="14" /><div>该商品已删除（{{ formatFullTime(detail.deleted_at) }}），列表不再展示，原 SPU 与 SKU 编码不可复用。</div>
      </div>

      <!-- 01 基本信息 -->
      <div class="card">
        <div class="card-head">
          <div class="card-title"><span class="sec-index">01</span>基本信息</div>
          <span class="hint">草稿保存只校验名称、编码格式与分类层级，其余可在上架前补齐</span>
        </div>
        <div class="card-body">
          <div class="form-grid">
            <div class="field" data-field-anchor="name">
              <label>商品名称 <span class="req">*</span></label>
              <input v-model="name" class="input" :class="{ 'is-error': fieldErrors.name }" maxlength="60" placeholder="2–60 字" data-testid="product-name-input" />
              <div class="field-hint" style="display:flex;justify-content:space-between"><span>2–60 字</span><span class="counter">{{ name.trim().length }} / 60</span></div>
              <div v-if="fieldErrors.name" class="field-error" data-testid="name-error">{{ fieldErrors.name }}</div>
            </div>

            <div class="field" data-field-anchor="spu">
              <label>SPU 编码 <span class="req">*</span></label>
              <div style="display:flex;gap:8px">
                <input v-model="spuCode" class="input num" :class="{ 'is-error': fieldErrors.spu_code }" maxlength="32" :disabled="spuReadonly" placeholder="SPU-YYYYMMDD-NNN 或 4–32 位编码" data-testid="spu-input" />
                <button class="btn btn-secondary" style="flex:0 0 auto" :disabled="spuReadonly || spuGenerating" data-testid="gen-spu-btn" @click="generateSpu">{{ spuGenerating ? '生成中…' : '生成' }}</button>
              </div>
              <div class="field-hint">{{ spuReadonly ? '已上架（含历史上架）商品 SPU 编码只读' : '必填 · 全局唯一 · 上架后只读 · 软删后仍占用；生成结果保存后占用序号' }}</div>
              <div v-if="fieldErrors.spu_code" class="field-error" data-testid="spu-error">{{ fieldErrors.spu_code }}</div>
            </div>

            <div class="field" data-field-anchor="category">
              <label>末级分类 <span class="req">*</span></label>
              <div style="display:flex;gap:8px">
                <select v-model="level1Id" class="select" aria-label="一级分类" @change="onLevel1Change">
                  <option value="">选择一级分类</option>
                  <option v-for="p in level1Options" :key="p.id" :value="String(p.id)">{{ p.name }}</option>
                </select>
                <select v-model="categoryId" class="select" aria-label="二级分类" data-testid="category-select">
                  <option value="">选择二级分类</option>
                  <option v-for="c in level2Options" :key="c.id" :value="String(c.id)" :disabled="c.status !== 1">{{ c.name }}{{ c.status !== 1 ? '（已停用）' : '' }}</option>
                </select>
              </div>
              <div class="field-hint">只能挂在已启用的二级分类；一级分类仅用于分组，不参与商品归属</div>
            </div>

            <div class="field">
              <label>当前状态</label>
              <div class="readonly-line">
                <span class="chip" :class="statusChipClass(statusValue)" style="height:20px">{{ statusText(statusValue) }}</span>
                由保存 / 上架 / 下架 / 定时任务驱动，不可直接编辑
              </div>
              <div class="field-hint">上架前会校验主图、详情、SKU 价格与编码</div>
            </div>

            <div class="field">
              <label>会员折扣</label>
              <label class="readonly-line" style="cursor:pointer">
                <input v-model="excludeMemberDiscount" type="checkbox" class="checkbox" aria-label="不参与会员折扣" data-testid="exclude-discount" />
                不参与会员折扣（默认参与）
              </label>
              <div class="field-hint">勾选后该商品不参与会员折扣；草稿与编辑页可修改</div>
            </div>

            <div class="field" data-field-anchor="purchase_limit">
              <label for="purchase-limit-field">每人限购</label>
              <input id="purchase-limit-field" v-model="purchaseLimitInput" class="input num" :class="{ 'is-error': fieldErrors.purchase_limit }" inputmode="numeric" maxlength="4" placeholder="0 表示不限" data-testid="purchase-limit-input" />
              <div class="field-hint">0 表示不限；1–9999 为每人限购件数（按商品跨规格累计占用，退款成功后释放额度）</div>
              <div v-if="fieldErrors.purchase_limit" class="field-error" data-testid="purchase-limit-error">{{ fieldErrors.purchase_limit }}</div>
            </div>
          </div>
        </div>
      </div>

      <!-- 02 图片与详情 -->
      <div class="card">
        <div class="card-head">
          <div class="card-title"><span class="sec-index">02</span>图片与详情</div>
          <span class="hint">从素材中心选择图片，保存后生效</span>
        </div>
        <div class="card-body">
          <div class="form-grid">
            <div class="field" data-field-anchor="images">
              <label>主图 <span class="req">*</span></label>
              <div class="upload-row">
                <div class="upload-fill is-main" :data-asset-id="mainImage?.asset_id || ''" data-testid="main-image-slot">
                  <span class="fill-tag">主图</span>
                  <img v-if="mainImage?.url" :src="mainImage.url" alt="主图" />
                  <span v-else style="font-size: 12px">未设置</span>
                  <button v-if="mainImage" class="fill-del" aria-label="移除主图" @click="mainImage = null"><Icon name="close" :size="10" /></button>
                </div>
                <button class="upload-tile" type="button" data-testid="main-image-btn" @click="openAssetDialog('main')">
                  <Icon :name="mainImage ? 'img' : 'plus'" :size="17" /><span>{{ mainImage ? '更换主图' : '选择主图' }}</span>
                </button>
              </div>
              <div class="field-hint">1 张，1:1，≥ 800×800，≤ 5MB；列表与详情首图使用</div>
            </div>

            <div class="field">
              <label>轮播图</label>
              <div class="upload-row">
                <div v-for="(img, idx) in images" :key="`${img.url}-${idx}`" class="upload-fill" :data-asset-id="img.asset_id || ''" data-testid="carousel-slot">
                  <span class="fill-tag">{{ idx + 1 }}</span>
                  <img :src="img.url || ''" alt="轮播图" />
                  <button class="fill-del" aria-label="移除轮播图" @click="images.splice(idx, 1)"><Icon name="close" :size="10" /></button>
                </div>
                <button class="upload-tile" type="button" data-testid="carousel-add-btn" @click="openAssetDialog('carousel')">
                  <Icon name="plus" :size="17" /><span>选择轮播 {{ images.length }}/9</span>
                </button>
              </div>
              <div class="field-hint">最多 9 张；上架前需至少设置 1 张主图</div>
            </div>

            <div class="field span-2" data-field-anchor="detail">
              <label>商品详情 <span class="req">*</span></label>
              <div class="rich">
                <div class="rich-bar">
                  <button class="rich-tool" type="button" style="font-weight:700" @click="execRich('bold')">B</button>
                  <button class="rich-tool" type="button" style="font-style:italic" @click="execRich('italic')">I</button>
                  <button class="rich-tool" type="button" style="text-decoration:underline" @click="execRich('underline')">U</button>
                  <button class="rich-tool" type="button" @click="execRich('formatBlock', 'h2')">标题</button>
                  <button class="rich-tool" type="button" @click="execRich('insertUnorderedList')">列表</button>
                  <button class="rich-tool" type="button" data-testid="detail-image-btn" @click="openAssetDialog('detail')"><Icon name="img" :size="13" />素材插图</button>
                  <span style="flex:1"></span>
                  <button class="rich-tool" type="button" data-testid="toggle-html-source" @click="richSourceMode = !richSourceMode">{{ richSourceMode ? '返回可视化' : 'HTML 源码' }}</button>
                </div>
                <div
                  v-show="!richSourceMode"
                  ref="richBodyRef"
                  class="rich-body"
                  contenteditable="true"
                  data-testid="rich-editor"
                  @input="onRichInput"
                ></div>
                <textarea v-if="richSourceMode" v-model="detailHtml" class="rich-src" data-testid="rich-source"></textarea>
              </div>
              <div class="field-hint">点击「素材插图」可从素材中心选择图片并按顺序插入详情。</div>
            </div>
          </div>
        </div>
      </div>

      <!-- 03 规格与 SKU -->
      <div class="card">
        <div class="card-head">
          <div class="card-title"><span class="sec-index">03</span>规格与 SKU</div>
          <div style="display:flex;align-items:center;gap:10px">
            <span v-if="specsReadonly" class="chip chip-amber">已上架只读 · 下架后可编辑规格</span>
            <button class="btn btn-secondary btn-sm" :disabled="specsReadonly || skuCodeSaving || saving" data-testid="gen-sku-codes-btn" @click="generateSkuCodesBatch">
              <Icon name="refresh" :size="12" />{{ skuCodeSaving ? '生成中…' : '批量生成缺失编码' }}
            </button>
            <span class="hint">≤ 3 个规格 · 组合 ≤ 200</span>
          </div>
        </div>
        <div class="card-body" style="padding-bottom:0" data-field-anchor="skus">
          <div v-if="specsReadonly" class="notice notice-amber" style="margin-bottom:14px">
            <Icon name="lock" :size="14" /><div>当前商品已上架，规格项、规格值与 SKU 编码只读。如需修改规格请先下架商品。</div>
          </div>

          <div v-if="specGroups.length" class="spec-groups">
            <div v-for="(g, gi) in specGroups" :key="g.key" class="spec-box">
              <div class="spec-head">
                <span class="tag">规格 {{ gi + 1 }}</span>
                <input v-model="g.name" class="spec-name-input" maxlength="6" :disabled="specsReadonly" :aria-label="`规格名称${gi + 1}`" />
                <span class="hint" style="margin-left:auto">{{ g.values.length }} 个值</span>
                <button class="btn-link danger" :disabled="specsReadonly" aria-label="移除规格" @click="removeSpecGroup(gi)">移除</button>
              </div>
              <div class="value-chips">
                <div v-for="v in g.values" :key="v" class="value-chip">
                  <span>{{ v }}</span>
                  <button class="x" type="button" :disabled="specsReadonly" :aria-label="`移除规格值-${v}`" @click="removeSpecValue(g, v)"><Icon name="close" :size="9" /></button>
                </div>
                <div v-if="!specsReadonly" style="display:inline-flex;gap:4px;align-items:center">
                  <input
                    v-model="newValueDrafts[g.key]"
                    class="input"
                    style="height:28px;width:96px;font-size:12px;padding:0 7px"
                    maxlength="12"
                    placeholder="添加值"
                    :aria-label="`新规格值-${gi}`"
                    @keyup.enter="addSpecValue(g)"
                  />
                  <button class="value-add" type="button" @click="addSpecValue(g)"><Icon name="plus" :size="11" />添加</button>
                </div>
              </div>
              <div v-if="groupErrors[g.key]" class="cell-error" data-testid="spec-group-error">{{ groupErrors[g.key] }}</div>
            </div>
          </div>
          <button class="add-spec" :disabled="specsReadonly || specGroups.length >= MAX_SPEC_GROUPS" @click="addSpecGroup">
            <Icon name="plus" :size="12" />{{ specGroups.length >= MAX_SPEC_GROUPS ? '已达 3 个规格上限' : `添加规格（${specGroups.length}/3）` }}
          </button>
          <div class="field-hint" style="margin:9px 0 14px">无规格商品对应 1 个默认 SKU（编码与价格上架必填）；取消规格值会同时移除对应 SKU，仍有库存时不可移除。</div>
        </div>

        <div v-if="skuCodeBanner" class="alert-banner" data-testid="sku-code-banner">
          <Icon name="alert" :size="14" /><div style="flex:1">{{ skuCodeBanner }}</div>
          <button class="btn-link" @click="skuCodeBanner = ''">知道了</button>
        </div>
        <div v-if="skuDuplicateCount" class="alert-banner">
          <Icon name="alert" :size="14" /><div><b>编码重复：</b>存在 {{ skuDuplicateCount }} 组重复编码。SKU 编码全局唯一且软删后不可复用，请修改后再保存。</div>
        </div>

        <div class="tbl-wrap">
          <table class="tbl sku-table" style="width:100%;table-layout:fixed" data-testid="sku-table">
            <thead>
              <tr>
                <th style="width:168px">规格组合</th>
                <th style="width:268px">SKU 编码 <span class="hint">唯一 · 不复用</span></th>
                <th style="width:168px">价格（元）</th>
                <th style="width:160px">初始库存 <span class="hint">草稿可填</span></th>
                <th style="width:180px">可用库存 / 可售</th>
                <th class="th-right">状态</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="(row, idx) in skuRows" :key="row.key" :data-sku-row-index="idx">
                <td><div class="sku-combo"><span>{{ row.specText }}</span></div></td>
                <td>
                  <input
                    v-model="row.code"
                    class="input num"
                    :class="{ 'is-error': rowErrors[idx].code }"
                    maxlength="32"
                    :disabled="specsReadonly"
                    placeholder="手填或批量生成"
                    :data-sku-code-index="idx"
                    aria-label="SKU 编码"
                  />
                  <div v-if="rowErrors[idx].code" class="cell-error">{{ rowErrors[idx].code }}</div>
                </td>
                <td>
                  <div class="price-input">
                    <span class="cur">¥</span>
                    <input v-model="row.priceInput" class="input" :class="{ 'is-error': rowErrors[idx].price }" placeholder="0.00" :data-sku-price-index="idx" aria-label="价格" />
                  </div>
                  <div v-if="rowErrors[idx].price" class="cell-error">{{ rowErrors[idx].price }}</div>
                </td>
                <td>
                  <div class="stock-input">
                    <input v-model="row.initialStockInput" class="input" :class="{ 'is-error': rowErrors[idx].initialStock }" :disabled="statusValue !== 'draft' || row.initialStockSaved !== null" placeholder="0–999" aria-label="初始库存" />
                    <span class="unit">件</span>
                  </div>
                  <div v-if="row.initialStockSaved !== null" class="cell-sub" style="margin-top:3px">已提交初始入库</div>
                  <div v-else-if="rowErrors[idx].initialStock" class="cell-error">{{ rowErrors[idx].initialStock }}</div>
                </td>
                <td>
                  <span class="num" style="font-size:12px" data-testid="sku-available-stock" :data-sku-id="row.id || ''">{{ inventoryConnected ? row.availableStock ?? 0 : '—' }}</span>
                  <div class="price-sub">{{ inventoryConnected ? '可用库存' : '保存后读取可用库存' }}</div>
                </td>
                <td class="td-right">
                  <span v-if="!inventoryConnected" class="chip chip-gray">待保存</span>
                  <span v-else class="chip" :class="row.soldOut ? 'chip-gray' : 'chip-green'">{{ row.soldOut ? '售罄' : '可售' }}</span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>

        <div class="sku-summary">
          <div class="sku-summary-left">
            <span>SKU <b>{{ skuRows.length }}</b> / 200</span>
            <span>本地价格区间 <b data-testid="local-price-range">{{ localPriceRange }}</b></span>
            <span>总可用库存 <b data-testid="total-available-stock">{{ inventoryConnected ? detail?.stock_total ?? 0 : '—（保存后读取）' }}</b></span>
          </div>
          <span class="hint">初始库存仅草稿态首次填写，提交后自动生成初始入库单</span>
        </div>
      </div>

      <!-- 04 上架校验与定时 -->
      <div class="card">
        <div class="card-head">
          <div class="card-title"><span class="sec-index">04</span>上架校验与定时</div>
          <span class="hint">实时预检与点击「上架」时一致，最终以上架时校验结果为准</span>
        </div>
        <div class="card-body" style="display:grid;grid-template-columns:1.25fr 0.75fr;gap:26px">
          <div class="check-list" data-testid="publish-checklist">
            <div v-for="item in checklist" :key="item.key" class="check-item clickable" @click="focusCheckItem(item.key)">
              <span class="check-ico" :class="item.ok ? 'check-ok' : 'check-warn'"><Icon :name="item.ok ? 'check' : 'alert'" :size="10" /></span>
              <div>
                <div class="ci-title">{{ item.title }}</div>
                <div class="ci-sub">{{ item.sub }}</div>
              </div>
            </div>
          </div>
          <div>
            <div class="schedule-box">
              <div>
                <div class="sb-label">定时任务</div>
                <div class="sb-value">{{ scheduleSummary }}</div>
              </div>
              <button class="btn btn-secondary btn-sm" data-testid="edit-schedule-btn" @click="openScheduleModal"><Icon name="clock" :size="12" />设置</button>
            </div>
            <div v-if="detail?.schedule_failed" class="cell-error" style="white-space:normal;margin-top:8px">上次定时失败原因：{{ detail.schedule_fail_reason || '暂无原因' }}</div>
            <div class="field-hint" style="margin-top:10px">已上架仅可定时下架，草稿 / 已下架仅可定时上架；每商品最多 1 条待执行任务，重复设置覆盖旧值。</div>
            <div class="notice" style="margin-top:12px">
              <Icon name="info" :size="14" /><div>库存为 0 不阻止上架；上架后若全部 SKU 可用库存为 0，小程序会标记「已售罄」。初始库存提交时生成初始入库单。</div>
            </div>
          </div>
        </div>
      </div>

      <div class="edit-actions">
        <div class="hint" style="display:flex;align-items:center;gap:6px">
          <Icon name="lock" :size="12" />
          <span>{{ dirty ? '有未保存修改' : detail ? `已是最新版本 v${detail.version}` : '新商品尚未保存' }} · 上架预检 {{ checklist.filter((c) => c.ok).length }}/{{ checklist.length }} 项通过</span>
        </div>
        <div class="ea-btns">
          <button class="btn btn-secondary" @click="goBackToList">取消</button>
          <button class="btn btn-secondary" @click="openScheduleModal"><Icon name="clock" :size="13" />定时上下架</button>
          <button class="btn btn-secondary" :disabled="saving" data-testid="bottom-save-draft" @click="saveDraft">{{ saving ? '保存中…' : '保存草稿' }}</button>
          <button class="btn btn-primary" :disabled="saving || statusValue === 'on_sale'" data-testid="bottom-save-publish" @click="saveAndPublish">保存并上架</button>
        </div>
      </div>
    </template>

    <AssetPickerDialog
      :open="assetDialogOpen"
      :mode="assetPickerMode"
      :limit="assetPickerLimit"
      :selected-ids="assetPickerSelectedIds"
      :title="assetPickerTitle"
      :caller-label="assetPickerCaller"
      confirm-text="确认回填"
      @confirm="onAssetConfirm"
      @close="assetDialogOpen = false"
    />

    <ScheduleDialog
      :open="scheduleOpen"
      :product="productId ? { id: productId, name: name, status: statusValue, scheduled_action: detail?.scheduled_action || null, scheduled_at: detail?.scheduled_at || null } : null"
      @close="scheduleOpen = false"
      @saved="onScheduleSaved"
      @cancelled="onScheduleSaved"
    />
  </section>
</template>
