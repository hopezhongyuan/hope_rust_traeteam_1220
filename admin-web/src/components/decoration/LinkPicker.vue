<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { DecorationLink } from '../../api/decoration';
import { decorationApi } from '../../api/decoration';
import { api } from '../../api/endpoints';
import type { CategoryAdminItem, ProductAdminListItem } from '../../api/types';
import { NAV_TARGET_LABELS, describeLink, linkRequiresTarget, linkTypesForCapabilities } from '../../utils/decoration';
import ProductSelectorDialog from '../product/ProductSelectorDialog.vue';
import { placeholderOption, productToSelectorOption, type ProductSelectorOption } from '../../utils/productSelector';

const props = withDefaults(
  defineProps<{
    modelValue: DecorationLink | null | undefined;
    testId?: string;
    typeTestId?: string;
    targetTestId?: string;
    hintTestId?: string;
    coupon?: boolean;
    community?: boolean;
    mine?: boolean;
    cart?: boolean;
    allowEmpty?: boolean;
    inline?: boolean;
    showUnpublishedPages?: boolean;
    showSummaryHint?: boolean;
  }>(),
  {
    testId: 'link-picker',
    typeTestId: '',
    targetTestId: '',
    hintTestId: '',
    coupon: false,
    community: false,
    mine: false,
    cart: false,
    allowEmpty: true,
    inline: false,
    showUnpublishedPages: false,
    showSummaryHint: true,
  },
);

const emit = defineEmits<{ 'update:modelValue': [value: DecorationLink | null] }>();

interface PageOption {
  id: number;
  name: string;
  status: string;
}

const pageCache: { published?: PageOption[]; all?: PageOption[] } = {};
const productNameCache: Record<number, string> = {};
const categoryCache: { items?: CategoryAdminItem[] } = {};

const currentType = computed(() => props.modelValue?.type || '');
const currentTargetId = computed<number | null>(() => {
  const id = Number(props.modelValue?.target_id);
  return Number.isFinite(id) && id > 0 ? id : null;
});
const linkTypes = computed(() => linkTypesForCapabilities({ coupon: props.coupon, community: props.community, mine: props.mine, cart: props.cart }));
const isOptionalTarget = computed(() => Boolean(currentType.value) && currentType.value !== 'path' && !linkRequiresTarget(currentType.value));
const isTargetSelect = computed(() => currentType.value === 'page' || currentType.value === 'category');

const pages = ref<PageOption[]>([]);
const categories = ref<CategoryAdminItem[]>([]);
const productPickerOpen = ref(false);
const selectedProduct = ref<ProductSelectorOption | null>(null);
let productResolveSeq = 0;

async function loadPages(): Promise<PageOption[]> {
  if (props.showUnpublishedPages) {
    if (!pageCache.all) pageCache.all = (await decorationApi.listPages({ page_size: 100 })).items;
    return pageCache.all;
  }
  if (!pageCache.published) pageCache.published = (await decorationApi.listPages({ page_size: 100, status: 'published' })).items;
  return pageCache.published;
}

async function loadCategories(): Promise<CategoryAdminItem[]> {
  if (!categoryCache.items) categoryCache.items = (await api.categories()).items.filter((c) => c.status === 1);
  return categoryCache.items;
}

watch(
  currentType,
  async (t) => {
    try {
      if (t === 'page') pages.value = await loadPages();
      else if (t === 'category') categories.value = await loadCategories();
    } catch { /* target list failure does not block manual id input */ }
  },
  { immediate: true },
);

// 商品目标：初始 target_id 存在时用缓存或详情补名称，失败显示「已选商品（暂不可用）」，不暴露内部编号
watch(
  [currentType, currentTargetId],
  async ([t, id]) => {
    if (t !== 'product' || !id) {
      if (t !== 'product') selectedProduct.value = null;
      return;
    }
    if (selectedProduct.value?.id === id && selectedProduct.value.name && selectedProduct.value.name !== placeholderOption(id).name) return;
    const seq = ++productResolveSeq;
    const cachedName = productNameCache[id];
    if (cachedName) {
      selectedProduct.value = { ...placeholderOption(id), name: cachedName };
      return;
    }
    try {
      const detail = await api.productDetail(id);
      if (seq !== productResolveSeq) return;
      const option = productToSelectorOption(detail as unknown as ProductAdminListItem);
      productNameCache[id] = option.name;
      selectedProduct.value = option;
    } catch {
      if (seq !== productResolveSeq) return;
      selectedProduct.value = placeholderOption(id);
    }
  },
  { immediate: true },
);

const pageOptions = computed(() => {
  if (!props.showUnpublishedPages) return pages.value;
  return pages.value.filter((p) => p.status === 'published' || p.id === currentTargetId.value);
});

const summaryText = computed(() => {
  if (currentType.value === 'product') {
    if (selectedProduct.value) return `商品 ${selectedProduct.value.name}`;
    return '商品';
  }
  return describeLink(props.modelValue);
});

function onTypeChange(e: Event): void {
  const type = (e.target as HTMLSelectElement).value;
  if (!type) {
    emit('update:modelValue', null);
    return;
  }
  // 切换类型时清空旧目标，避免把上一类型的 target_id 残留到新类型（如 page #5039 → coupon）
  emit('update:modelValue', {
    type: type as DecorationLink['type'],
    target_id: linkRequiresTarget(type) ? undefined : null,
  });
}

function onTargetChange(e: Event): void {
  if (!props.modelValue) return;
  const raw = String((e.target as HTMLInputElement | HTMLSelectElement).value ?? '').trim();
  const id = Number(raw);
  const nextId = raw && Number.isFinite(id) && id > 0 ? id : undefined;
  emit('update:modelValue', {
    type: props.modelValue.type,
    target_id: linkRequiresTarget(props.modelValue.type) ? nextId : null,
  });
}

function onProductPicked(items: ProductSelectorOption[]): void {
  const first = items[0];
  productPickerOpen.value = false;
  if (!first) return;
  selectedProduct.value = first;
  productNameCache[first.id] = first.name;
  emit('update:modelValue', { type: 'product', target_id: first.id });
}

function clearProduct(): void {
  selectedProduct.value = null;
  emit('update:modelValue', { type: 'product', target_id: undefined });
}
</script>

<template>
  <div :class="inline ? 'dec-link-picker-inline' : 'dec-prop-grid'" :data-testid="testId">
    <select
      class="select"
      :style="inline ? 'width:128px' : undefined"
      :value="currentType"
      :data-testid="typeTestId || `${testId}-type`"
      @change="onTypeChange"
    >
      <option v-if="allowEmpty" value="">不跳转（无链接）</option>
      <option v-for="t in linkTypes" :key="t" :value="t">{{ NAV_TARGET_LABELS[t] || t }}</option>
    </select>

    <template v-if="currentType">
      <div
        v-if="currentType === 'product'"
        class="lp-product"
        :class="{ 'is-inline': inline }"
        :data-testid="targetTestId || `${testId}-product`"
      >
        <template v-if="selectedProduct && currentTargetId">
          <span class="lp-product-name" :title="selectedProduct.name">{{ selectedProduct.name }}</span>
          <button type="button" class="btn btn-secondary btn-sm" :data-testid="`${testId}-product-change`" @click="productPickerOpen = true">更换</button>
          <button type="button" class="btn-link" :data-testid="`${testId}-product-clear`" @click="clearProduct">清除</button>
        </template>
        <button v-else type="button" class="btn btn-secondary btn-sm" :data-testid="`${testId}-product-select`" @click="productPickerOpen = true">选择商品</button>
      </div>
      <select
        v-else-if="isTargetSelect"
        class="select"
        :style="inline ? 'flex:1;min-width:160px' : undefined"
        :value="currentTargetId || ''"
        :data-testid="targetTestId || `${testId}-target-select`"
        @change="onTargetChange"
      >
        <option value="">请选择具体目标</option>
        <template v-if="currentType === 'page'">
          <option v-for="pg in pageOptions" :key="pg.id" :value="pg.id">{{ pg.name }}（#{{ pg.id }}{{ pg.status === 'published' ? '' : '，未上线不可发布' }}）</option>
        </template>
        <template v-else-if="currentType === 'category'">
          <option v-for="c in categories" :key="c.id" :value="c.id">{{ c.name }}（#{{ c.id }}）</option>
        </template>
      </select>
      <input
        v-else-if="currentType === 'coupon'"
        class="input num"
        :style="inline ? 'width:160px' : undefined"
        type="number"
        min="1"
        placeholder="券模板 ID（如 101）"
        :value="currentTargetId || ''"
        :data-testid="targetTestId || `${testId}-coupon-id`"
        @input="onTargetChange"
      />
      <div v-else-if="isOptionalTarget" class="field-hint" :data-testid="hintTestId || undefined">
        跳转站内{{ NAV_TARGET_LABELS[currentType] || currentType }}<template v-if="currentType !== 'cart'">（仅跳转，不渲染其内容）</template>
      </div>
      <div v-if="showSummaryHint" class="field-hint" :data-testid="`${testId}-summary`">
        当前目标：{{ summaryText }}（仅允许站内已发布对象）
      </div>
    </template>

    <ProductSelectorDialog
      :open="productPickerOpen"
      mode="single"
      status="on_sale"
      :selected-ids="currentTargetId ? [currentTargetId] : []"
      :selected-items="selectedProduct ? [selectedProduct] : []"
      title="选择跳转商品"
      @close="productPickerOpen = false"
      @confirm="onProductPicked"
    />
  </div>
</template>

<style scoped>
.lp-product { display: flex; align-items: center; gap: 8px; min-width: 0; }
.lp-product.is-inline { flex: 1; min-width: 160px; }
.lp-product-name { flex: 1; min-width: 0; font-size: 12px; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.lp-product.is-inline .btn { flex: 0 0 auto; }
</style>
