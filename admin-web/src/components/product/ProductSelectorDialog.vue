<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import { api } from '../../api/endpoints';
import type { CategoryAdminItem } from '../../api/types';
import { formatPriceRange } from '../../utils/format';
import { sanitizeMerchantMessage } from '../../utils/merchantError';
import {
  SELECTOR_DEFAULT_MAX,
  SELECTOR_PAGE_SIZE,
  buildCategoryGroups,
  buildInitialSelection,
  buildSelectorQuery,
  categoryTotalCount,
  fallbackPageWhenEmpty,
  idsBatchQuery,
  mergeResolvedItems,
  orderedSelectionItems,
  productToSelectorOption,
  removeSelection,
  resolveSelectorStatus,
  selectorPageButtons,
  toggleSelection,
  totalPagesOf,
  type ProductSelectorMode,
  type ProductSelectorOption,
  type ProductSelectorStatus,
  type SelectorSelection,
} from '../../utils/productSelector';

const props = withDefaults(
  defineProps<{
    open: boolean;
    mode?: ProductSelectorMode;
    max?: number;
    selectedIds?: number[];
    selectedItems?: ProductSelectorOption[];
    status?: ProductSelectorStatus;
    allowStatusChange?: boolean;
    onlySellable?: boolean;
    pageSize?: number;
    title?: string;
    subtitle?: string;
    confirmText?: string;
    categoryIds?: number[];
  }>(),
  {
    mode: 'multiple',
    max: SELECTOR_DEFAULT_MAX,
    selectedIds: () => [],
    selectedItems: () => [],
    status: 'on_sale',
    allowStatusChange: true,
    onlySellable: false,
    pageSize: SELECTOR_PAGE_SIZE,
    title: '选择商品',
    subtitle: '',
    confirmText: '',
    categoryIds: () => [],
  },
);

const emit = defineEmits<{
  close: [];
  confirm: [items: ProductSelectorOption[]];
  'selection-change': [items: ProductSelectorOption[]];
}>();

const keywordInput = ref('');
const keyword = ref('');
const statusFilter = ref<ProductSelectorStatus>('on_sale');
const categoryL1Id = ref<number | null>(null);
const categoryL2Id = ref<number | null>(null);
const expandedL1 = ref<number[]>([]);
const page = ref(1);
const total = ref(0);
const items = ref<ProductSelectorOption[]>([]);
const loading = ref(false);
const error = ref('');
const categories = ref<CategoryAdminItem[]>([]);
const categoryLoading = ref(false);
const categoryError = ref('');
const selection = ref<SelectorSelection>({ order: [], map: {} });
const limitHint = ref('');
const initialResolving = ref(false);
let requestSeq = 0;
let categoryLoaded = false;

const statusFilterLocked = computed(() => props.onlySellable);
const effectivePageSize = computed(() => Math.max(1, Math.floor(props.pageSize || SELECTOR_PAGE_SIZE)));
const effectiveMax = computed(() => Math.max(1, Math.floor(props.max || 1)));
const totalPages = computed(() => totalPagesOf(total.value, effectivePageSize.value));
const pageButtons = computed(() => selectorPageButtons(page.value, totalPages.value));
const selectedItemsOrdered = computed(() => orderedSelectionItems(selection.value));
const selectedCount = computed(() => selection.value.order.length);
const atLimit = computed(() => props.mode === 'multiple' && selectedCount.value >= effectiveMax.value);
const categoryGroups = computed(() => buildCategoryGroups(categories.value));
const totalCategoryCount = computed(() => categoryTotalCount(categoryGroups.value));

const dialogSubtitle = computed(() => {
  if (props.subtitle) return props.subtitle;
  if (props.mode === 'multiple') return `可多选，最多 ${effectiveMax.value} 个；已选 ${selectedCount.value} 个`;
  return '单选；支持分类、关键词与分页查找';
});

const confirmLabel = computed(() => {
  if (props.confirmText) return props.confirmText;
  return `确认选择（${selectedCount.value}）`;
});

const confirmDisabled = computed(() => {
  if (props.mode === 'single') return selectedCount.value === 0;
  return false;
});

function resetState(): void {
  keywordInput.value = '';
  keyword.value = '';
  statusFilter.value = resolveSelectorStatus(props.status, props.onlySellable);
  categoryL1Id.value = null;
  categoryL2Id.value = null;
  page.value = 1;
  total.value = 0;
  items.value = [];
  error.value = '';
  limitHint.value = '';
  const { selection: next, truncated } = buildInitialSelection(props.selectedIds, props.selectedItems, props.mode, effectiveMax.value);
  selection.value = next;
  if (truncated && props.mode === 'multiple') {
    limitHint.value = `已保留前 ${effectiveMax.value} 个已选商品，超出上限的部分未载入`;
  }
  expandedL1.value = categoryGroups.value.length ? [categoryGroups.value[0].parent.id] : [];
}

async function loadCategories(): Promise<void> {
  if (categoryLoaded && categories.value.length) return;
  categoryLoading.value = true;
  categoryError.value = '';
  try {
    const res = await api.categories();
    categories.value = res.items || [];
    categoryLoaded = true;
    if (!expandedL1.value.length && categoryGroups.value.length) expandedL1.value = [categoryGroups.value[0].parent.id];
  } catch (err) {
    categoryError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '分类加载失败') : '分类加载失败';
  } finally {
    categoryLoading.value = false;
  }
}

function currentQuery() {
  return buildSelectorQuery({
    keyword: keyword.value,
    status: statusFilter.value,
    categoryL1Id: categoryL1Id.value,
    categoryL2Id: categoryL2Id.value,
    onlySellable: props.onlySellable,
    page: page.value,
    pageSize: effectivePageSize.value,
  });
}

async function loadList(): Promise<void> {
  const seq = ++requestSeq;
  loading.value = true;
  error.value = '';
  try {
    const res = await api.products(currentQuery());
    if (seq !== requestSeq) return;
    items.value = (res.items || []).map(productToSelectorOption);
    total.value = res.total || 0;
    page.value = res.page || page.value;
    const fallback = fallbackPageWhenEmpty(items.value.length, total.value, effectivePageSize.value, page.value);
    if (fallback !== null) {
      page.value = fallback;
      await loadList();
    }
  } catch (err) {
    if (seq !== requestSeq) return;
    items.value = [];
    total.value = 0;
    error.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '商品加载失败') : '商品加载失败';
  } finally {
    if (seq === requestSeq) loading.value = false;
  }
}

async function resolveMissingSelected(): Promise<void> {
  const missingIds = selection.value.order.filter((id) => !props.selectedItems.some((it) => it.id === id));
  if (!missingIds.length) return;
  initialResolving.value = true;
  try {
    const res = await api.products(idsBatchQuery(missingIds));
    const resolved = (res.items || []).map(productToSelectorOption);
    selection.value = mergeResolvedItems(selection.value, resolved);
  } catch {
    // 补齐失败保留「已选商品（暂不可用）」占位，允许移除，确认时仍按原顺序返回
    selection.value = mergeResolvedItems(selection.value, []);
  } finally {
    initialResolving.value = false;
  }
}

watch(
  () => props.open,
  (open) => {
    if (!open) return;
    resetState();
    void loadCategories();
    void resolveMissingSelected();
    void loadList();
  },
  { immediate: true },
);

function emitSelectionChange(): void {
  emit('selection-change', orderedSelectionItems(selection.value));
}

function applySearch(): void {
  keyword.value = keywordInput.value.trim();
  page.value = 1;
  limitHint.value = '';
  void loadList();
}

function clearKeyword(): void {
  keywordInput.value = '';
  keyword.value = '';
  page.value = 1;
  void loadList();
}

function clearFilters(): void {
  keywordInput.value = '';
  keyword.value = '';
  categoryL1Id.value = null;
  categoryL2Id.value = null;
  statusFilter.value = resolveSelectorStatus(props.status, props.onlySellable);
  page.value = 1;
  limitHint.value = '';
  void loadList();
}

function selectRootCategory(): void {
  categoryL1Id.value = null;
  categoryL2Id.value = null;
  page.value = 1;
  void loadList();
}

function toggleExpand(id: number): void {
  const next = new Set(expandedL1.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  expandedL1.value = [...next];
}

function selectL1(id: number): void {
  categoryL1Id.value = id;
  categoryL2Id.value = null;
  if (!expandedL1.value.includes(id)) expandedL1.value = [...expandedL1.value, id];
  page.value = 1;
  void loadList();
}

function selectL2(parentId: number, id: number): void {
  categoryL1Id.value = parentId;
  categoryL2Id.value = id;
  if (!expandedL1.value.includes(parentId)) expandedL1.value = [...expandedL1.value, parentId];
  page.value = 1;
  void loadList();
}

function goPage(target: number): void {
  const next = Math.min(totalPages.value, Math.max(1, target));
  if (next === page.value || loading.value) return;
  page.value = next;
  void loadList();
}

function onStatusChange(): void {
  if (statusFilterLocked.value) {
    statusFilter.value = resolveSelectorStatus(statusFilter.value, true);
    return;
  }
  page.value = 1;
  void loadList();
}

function isSelected(id: number): boolean {
  return selection.value.order.includes(id);
}

function toggleRow(item: ProductSelectorOption): void {
  limitHint.value = '';
  const result = toggleSelection(selection.value, item, props.mode, effectiveMax.value);
  selection.value = result.selection;
  if (result.limitHint) limitHint.value = result.limitHint;
  emitSelectionChange();
}

function removeSelected(id: number): void {
  selection.value = removeSelection(selection.value, id);
  limitHint.value = '';
  emitSelectionChange();
}

function confirm(): void {
  if (confirmDisabled.value) return;
  emit('confirm', orderedSelectionItems(selection.value));
}

function statusLabel(status: string): string {
  if (status === 'on_sale') return '上架中';
  if (status === 'off_sale') return '已下架';
  if (status === 'draft') return '草稿';
  return status || '—';
}

function rowSpec(item: ProductSelectorOption): string {
  return (item.spec_summary || '').trim() || '—';
}

function showStatusChip(item: ProductSelectorOption): boolean {
  return statusFilter.value !== 'on_sale' || item.status !== 'on_sale';
}

function categoryLabel(cat: CategoryAdminItem): string {
  return cat.name || '未命名分类';
}
</script>

<template>
  <div v-if="open" class="modal-mask ps-mask" data-testid="product-selector-dialog" @click.self="emit('close')">
    <div v-focus-trap="() => emit('close')" class="dialog ps-dialog" role="dialog" aria-modal="true" :aria-label="title">
      <div class="dialog-head ps-head">
        <div style="min-width:0">
          <div class="dialog-title">{{ title }}</div>
          <div class="dialog-sub">{{ dialogSubtitle }}</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" data-testid="product-selector-close" @click="emit('close')"><Icon name="close" :size="12" /></button>
      </div>

      <div class="ps-body">
        <aside class="ps-tree" data-testid="product-selector-categories">
          <div class="ps-tree-title">商品分类</div>
          <button
            type="button"
            class="ps-cat ps-cat-root"
            :class="{ 'is-active': categoryL1Id === null && categoryL2Id === null }"
            data-testid="product-selector-cat-all"
            @click="selectRootCategory"
          >
            <span class="ps-cat-name">全部商品</span>
            <span class="ps-cat-count num">{{ totalCategoryCount }}</span>
          </button>
          <div v-if="categoryLoading" class="ps-tree-hint">分类加载中…</div>
          <div v-else-if="categoryError" class="ps-tree-hint is-error" data-testid="product-selector-category-error">
            <span>分类加载失败</span>
            <button type="button" class="btn-link" @click="loadCategories">重试</button>
          </div>
          <template v-else>
            <div v-for="group in categoryGroups" :key="group.parent.id" class="ps-cat-group">
              <div class="ps-cat-l1-row">
                <button type="button" class="ps-cat-arrow" :aria-label="`展开或收起-${group.parent.name}`" @click="toggleExpand(group.parent.id)">
                  <Icon :name="expandedL1.includes(group.parent.id) ? 'down' : 'chev'" :size="10" />
                </button>
                <button
                  type="button"
                  class="ps-cat ps-cat-l1"
                  :class="{ 'is-active': categoryL1Id === group.parent.id && categoryL2Id === null, 'is-parent': categoryL1Id === group.parent.id && categoryL2Id !== null }"
                  :data-testid="`product-selector-cat-l1-${group.parent.id}`"
                  @click="selectL1(group.parent.id)"
                >
                  <span class="ps-cat-name" :title="group.parent.name">{{ categoryLabel(group.parent) }}</span>
                  <span v-if="group.parent.status !== 1" class="ps-cat-off">停用</span>
                  <span class="ps-cat-count num">{{ group.children.reduce((s, c) => s + (c.product_count || 0), 0) }}</span>
                </button>
              </div>
              <template v-if="expandedL1.includes(group.parent.id)">
                <button
                  v-for="child in group.children"
                  :key="child.id"
                  type="button"
                  class="ps-cat ps-cat-l2"
                  :class="{ 'is-active': categoryL2Id === child.id }"
                  :data-testid="`product-selector-cat-l2-${child.id}`"
                  @click="selectL2(group.parent.id, child.id)"
                >
                  <span class="ps-cat-name" :title="child.name">{{ categoryLabel(child) }}</span>
                  <span v-if="child.status !== 1" class="ps-cat-off">停用</span>
                  <span class="ps-cat-count num">{{ child.product_count }}</span>
                </button>
              </template>
            </div>
          </template>
        </aside>

        <section class="ps-main">
          <div class="ps-toolbar">
            <div class="ps-search">
              <input
                v-model="keywordInput"
                class="input"
                placeholder="搜索商品名称 / SPU 编码"
                data-testid="product-selector-keyword"
                @keyup.enter="applySearch"
              />
              <button v-if="keywordInput" type="button" class="ps-search-clear" aria-label="清空关键词" @click="clearKeyword"><Icon name="close" :size="10" /></button>
            </div>
            <select
              v-if="allowStatusChange && !statusFilterLocked"
              v-model="statusFilter"
              class="select ps-status"
              data-testid="product-selector-status"
              @change="onStatusChange"
            >
              <option value="on_sale">上架中</option>
              <option value="">全部状态</option>
              <option value="off_sale">已下架</option>
              <option value="draft">草稿</option>
            </select>
            <button type="button" class="btn btn-secondary" data-testid="product-selector-search" @click="applySearch">查询</button>
          </div>

          <div v-if="limitHint" class="ps-hint ps-hint-amber" data-testid="product-selector-limit-hint">{{ limitHint }}</div>
          <div v-if="initialResolving" class="ps-hint">正在补齐已选商品信息…</div>
          <div v-if="error" class="ps-hint ps-hint-error" data-testid="product-selector-error">
            <span style="flex:1">商品加载失败</span>
            <button type="button" class="btn-link" @click="loadList">重试</button>
          </div>

          <div v-if="loading" class="ps-list" data-testid="product-selector-loading">
            <div v-for="i in 5" :key="i" class="ps-row ps-row-skeleton"><div class="skeleton" style="width:16px;height:16px"></div><div class="skeleton" style="width:48px;height:48px;border-radius:10px"></div><div class="skeleton" style="flex:1;height:16px"></div></div>
          </div>
          <div v-else-if="error" class="ps-empty">
            <div class="ps-empty-title">商品加载失败</div>
            <button type="button" class="btn btn-secondary btn-sm" @click="loadList">重试</button>
          </div>
          <div v-else-if="!items.length" class="ps-empty" data-testid="product-selector-empty">
            <div class="ps-empty-title">没有找到符合条件的商品</div>
            <div class="ps-empty-desc">可尝试更换关键词、切换分类或状态</div>
            <button type="button" class="btn btn-secondary btn-sm" data-testid="product-selector-clear-filters" @click="clearFilters">清除筛选</button>
          </div>
          <div v-else class="ps-list" data-testid="product-selector-list">
            <button
              v-for="it in items"
              :key="it.id"
              type="button"
              class="ps-row"
              :class="{ 'is-selected': isSelected(it.id) }"
              :data-product-id="it.id"
              :data-testid="`product-selector-row-${it.id}`"
              @click="toggleRow(it)"
            >
              <span class="ps-check" :class="{ 'is-on': isSelected(it.id) }">
                <Icon v-if="isSelected(it.id)" name="check" :size="11" />
              </span>
              <span class="ps-thumb">
                <img v-if="it.main_image_url" :src="it.main_image_url" alt="" loading="lazy" @error="($event.target as HTMLImageElement).style.display = 'none'" />
                <span v-else>暂无图片</span>
              </span>
              <span class="ps-info">
                <span class="ps-name" :title="it.name">{{ it.name }}</span>
                <span class="ps-spec" :title="rowSpec(it)">{{ rowSpec(it) }}</span>
              </span>
              <span class="ps-price num">{{ formatPriceRange(it.price_min_cents, it.price_max_cents) }}</span>
              <span v-if="showStatusChip(it)" class="chip" :class="it.status === 'on_sale' ? 'chip-green' : 'chip-gray'">{{ statusLabel(it.status) }}</span>
            </button>
          </div>

          <div class="ps-pager">
            <span class="ps-pager-info">共 <b class="num">{{ total }}</b> 个商品 · 第 <span class="num">{{ page }}</span> / <span class="num">{{ totalPages }}</span> 页</span>
            <div class="ps-pager-btns">
              <button type="button" class="pg" aria-label="上一页" :disabled="page <= 1 || loading" @click="goPage(page - 1)"><Icon name="back" :size="12" /></button>
              <template v-for="(p, idx) in pageButtons" :key="`${p}-${idx}`">
                <span v-if="p === '...'" class="ps-pager-gap">…</span>
                <button v-else type="button" class="pg num" :class="{ 'is-active': p === page }" :disabled="loading" @click="goPage(Number(p))">{{ p }}</button>
              </template>
              <button type="button" class="pg" aria-label="下一页" :disabled="page >= totalPages || loading" @click="goPage(page + 1)"><Icon name="chev" :size="12" /></button>
            </div>
          </div>
        </section>
      </div>

      <div v-if="mode === 'multiple'" class="ps-selected" data-testid="product-selector-selected">
        <div class="ps-selected-head">
          <span>已选 <b class="num" :style="atLimit ? 'color:var(--amber)' : undefined">{{ selectedCount }} / {{ effectiveMax }}</b></span>
          <span v-if="!selectedCount" class="hint">跨分类、跨页选择会保持选择顺序</span>
        </div>
        <div v-if="selectedCount" class="ps-selected-strip">
          <div v-for="(it, idx) in selectedItemsOrdered" :key="it.id" class="ps-chip" :data-testid="`product-selector-selected-${it.id}`">
            <span class="ps-chip-index num">{{ idx + 1 }}</span>
            <span class="ps-chip-thumb">
              <img v-if="it.main_image_url" :src="it.main_image_url" alt="" loading="lazy" />
            </span>
            <span class="ps-chip-name" :title="it.name">{{ it.name }}</span>
            <button type="button" class="ps-chip-remove" :aria-label="`移除-${it.name}`" :data-testid="`product-selector-remove-${it.id}`" @click.stop="removeSelected(it.id)"><Icon name="close" :size="9" /></button>
          </div>
        </div>
      </div>
      <div v-else class="ps-selected ps-selected-single" data-testid="product-selector-selected-single">
        <span v-if="selectedCount">已选：{{ selectedItemsOrdered[0]?.name }}</span>
        <span v-else class="hint">请选择 1 个商品</span>
      </div>

      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" data-testid="product-selector-cancel" @click="emit('close')">取消</button>
        <button type="button" class="btn btn-primary" :disabled="confirmDisabled" data-testid="product-selector-confirm" @click="confirm">{{ confirmLabel }}</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.ps-dialog { width: min(960px, calc(100vw - 96px)); max-width: 960px; height: min(680px, calc(100vh - 80px)); max-height: 680px; display: flex; flex-direction: column; padding: 0; overflow: hidden; }
.ps-head { padding: 18px 20px 14px; border-bottom: 1px solid var(--line); flex: 0 0 auto; }
.ps-body { display: grid; grid-template-columns: 208px minmax(0, 1fr); flex: 1 1 auto; min-height: 0; }
.ps-tree { border-right: 1px solid var(--line); padding: 12px 8px; overflow-y: auto; }
.ps-tree-title { font-size: 12px; font-weight: 600; color: var(--text-2); padding: 0 8px 8px; }
.ps-tree-hint { font-size: 12px; color: var(--text-3); padding: 8px; display: flex; gap: 6px; align-items: center; }
.ps-tree-hint.is-error { color: var(--red); }
.ps-cat-group { margin-top: 2px; }
.ps-cat-l1-row { display: flex; align-items: center; gap: 2px; }
.ps-cat-arrow { width: 20px; height: 28px; flex: 0 0 auto; display: grid; place-items: center; border: none; background: transparent; color: var(--text-3); border-radius: 6px; }
.ps-cat-arrow:hover { background: var(--gray-soft); }
.ps-cat { display: flex; align-items: center; gap: 6px; width: 100%; min-height: 30px; padding: 0 8px; border: none; background: transparent; border-radius: 8px; font-size: 12px; color: var(--text); text-align: left; cursor: pointer; }
.ps-cat:hover { background: var(--gray-soft); }
.ps-cat.is-active { background: var(--blue-soft); color: var(--blue-deep); font-weight: 600; }
.ps-cat.is-parent { color: var(--blue-deep); }
.ps-cat-root { margin-bottom: 4px; }
.ps-cat-l2 { padding-left: 26px; }
.ps-cat-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ps-cat-count { font-size: 11px; color: var(--text-3); flex: 0 0 auto; }
.ps-cat-off { font-size: 10px; color: var(--text-3); background: var(--gray-soft); border-radius: 4px; padding: 0 4px; flex: 0 0 auto; }
.ps-main { display: flex; flex-direction: column; min-width: 0; min-height: 0; padding: 14px 16px 10px; }
.ps-toolbar { display: flex; gap: 8px; align-items: center; margin-bottom: 10px; }
.ps-search { position: relative; flex: 1; min-width: 0; }
.ps-search .input { width: 100%; padding-right: 30px; }
.ps-search-clear { position: absolute; right: 8px; top: 50%; transform: translateY(-50%); width: 18px; height: 18px; border-radius: 99px; border: none; background: var(--gray-soft); color: var(--text-2); display: grid; place-items: center; cursor: pointer; }
.ps-status { width: 120px; flex: 0 0 auto; }
.ps-hint { display: flex; align-items: center; gap: 8px; font-size: 12px; padding: 7px 10px; border-radius: 8px; background: var(--blue-soft); color: #28527f; margin-bottom: 8px; }
.ps-hint-amber { background: var(--amber-soft); color: var(--amber); }
.ps-hint-error { background: var(--red-soft); color: var(--red); }
.ps-list { flex: 1 1 auto; min-height: 0; overflow-y: auto; border-top: 1px solid #f2f2f5; }
.ps-row { display: flex; align-items: center; gap: 10px; width: 100%; min-height: 64px; padding: 8px 10px; border: none; border-bottom: 1px solid #f2f2f5; background: transparent; text-align: left; cursor: pointer; color: var(--text); position: relative; }
.ps-row:hover { background: #fcfcfe; }
.ps-row.is-selected { background: var(--blue-soft); box-shadow: inset 2px 0 0 var(--blue); }
.ps-row-skeleton { cursor: default; }
.ps-check { width: 16px; height: 16px; border-radius: 5px; border: 1px solid var(--line-2); background: #fff; display: grid; place-items: center; flex: 0 0 auto; color: #fff; }
.ps-check.is-on { background: var(--blue); border-color: var(--blue); }
.ps-thumb { width: 48px; height: 48px; border-radius: 10px; background: var(--gray-soft); display: grid; place-items: center; overflow: hidden; flex: 0 0 auto; font-size: 10px; color: var(--text-3); }
.ps-thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
.ps-info { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 4px; }
.ps-name { font-size: 13px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ps-spec { font-size: 12px; color: var(--text-3); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ps-price { font-size: 13px; font-weight: 600; white-space: nowrap; flex: 0 0 auto; }
.ps-empty { flex: 1 1 auto; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; padding: 24px; }
.ps-empty-title { font-size: 13px; font-weight: 600; }
.ps-empty-desc { font-size: 12px; color: var(--text-3); }
.ps-pager { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding-top: 10px; font-size: 12px; color: var(--text-2); flex: 0 0 auto; }
.ps-pager-btns { display: flex; align-items: center; gap: 4px; }
.ps-pager-gap { color: var(--text-3); padding: 0 2px; }
.ps-selected { flex: 0 0 auto; border-top: 1px solid var(--line); padding: 10px 16px; background: var(--surface-2); }
.ps-selected-head { display: flex; align-items: center; gap: 10px; font-size: 12px; color: var(--text-2); margin-bottom: 8px; }
.ps-selected-strip { display: flex; gap: 8px; overflow-x: auto; padding-bottom: 2px; }
.ps-chip { display: inline-flex; align-items: center; gap: 6px; padding: 4px 6px; border: 1px solid var(--line); border-radius: 10px; background: #fff; flex: 0 0 auto; max-width: 220px; }
.ps-chip-index { width: 16px; height: 16px; border-radius: 99px; background: var(--blue-soft); color: var(--blue-deep); font-size: 10px; display: grid; place-items: center; flex: 0 0 auto; }
.ps-chip-thumb { width: 24px; height: 24px; border-radius: 6px; overflow: hidden; background: var(--gray-soft); flex: 0 0 auto; }
.ps-chip-thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
.ps-chip-name { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ps-chip-remove { width: 18px; height: 18px; border-radius: 99px; border: none; background: var(--gray-soft); color: var(--text-2); display: grid; place-items: center; cursor: pointer; flex: 0 0 auto; }
.ps-selected-single { font-size: 12px; color: var(--text-2); }
.ps-dialog .dialog-foot { flex: 0 0 auto; padding: 12px 16px; border-top: 1px solid var(--line); }
</style>
