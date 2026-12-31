<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { DecorationLink } from '../../api/decoration';
import { decorationApi } from '../../api/decoration';
import { api } from '../../api/endpoints';
import type { CategoryAdminItem, ProductAdminListItem } from '../../api/types';
import { NAV_TARGET_LABELS, describeLink, linkRequiresTarget, linkTypesForCapabilities } from '../../utils/decoration';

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
const productCache: { items?: ProductAdminListItem[] } = {};
const categoryCache: { items?: CategoryAdminItem[] } = {};

const currentType = computed(() => props.modelValue?.type || '');
const currentTargetId = computed<number | null>(() => {
  const id = Number(props.modelValue?.target_id);
  return Number.isFinite(id) && id > 0 ? id : null;
});
const linkTypes = computed(() => linkTypesForCapabilities({ coupon: props.coupon, community: props.community, mine: props.mine, cart: props.cart }));
const isOptionalTarget = computed(() => Boolean(currentType.value) && currentType.value !== 'path' && !linkRequiresTarget(currentType.value));
const isTargetSelect = computed(() => currentType.value === 'page' || currentType.value === 'product' || currentType.value === 'category');

const pages = ref<PageOption[]>([]);
const products = ref<ProductAdminListItem[]>([]);
const categories = ref<CategoryAdminItem[]>([]);

async function loadPages(): Promise<PageOption[]> {
  if (props.showUnpublishedPages) {
    if (!pageCache.all) pageCache.all = (await decorationApi.listPages({ page_size: 100 })).items;
    return pageCache.all;
  }
  if (!pageCache.published) pageCache.published = (await decorationApi.listPages({ page_size: 100, status: 'published' })).items;
  return pageCache.published;
}

async function loadProducts(): Promise<ProductAdminListItem[]> {
  if (!productCache.items) productCache.items = (await api.products({ status: 'on_sale', page: 1, page_size: 100 })).items;
  return productCache.items;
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
      else if (t === 'product') products.value = await loadProducts();
      else if (t === 'category') categories.value = await loadCategories();
    } catch { /* target list failure does not block manual id input */ }
  },
  { immediate: true },
);

const pageOptions = computed(() => {
  if (!props.showUnpublishedPages) return pages.value;
  return pages.value.filter((p) => p.status === 'published' || p.id === currentTargetId.value);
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
      <select
        v-if="isTargetSelect"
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
        <template v-else-if="currentType === 'product'">
          <option v-for="pr in products" :key="pr.id" :value="pr.id">{{ pr.name }}（#{{ pr.id }}）</option>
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
        当前目标：{{ describeLink(modelValue) }}（仅允许站内已发布对象）
      </div>
    </template>
  </div>
</template>
