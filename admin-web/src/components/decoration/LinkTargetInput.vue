<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { DecorationLink } from '../../api/decoration';
import { decorationApi } from '../../api/decoration';
import { api } from '../../api/endpoints';
import type { CategoryAdminItem, ProductAdminListItem } from '../../api/types';
import { NAV_TARGET_LABELS, describeLink, normalizeBlockLink } from '../../utils/decoration';

const props = withDefaults(
  defineProps<{
    modelValue: DecorationLink | null | undefined;
    allowedTypes?: string[];
    testId?: string;
  }>(),
  { allowedTypes: () => ['page', 'product', 'category', 'product_list', 'coupon'], testId: 'link-input' },
);

const emit = defineEmits<{ 'update:modelValue': [value: DecorationLink | null] }>();

const currentType = computed(() => props.modelValue?.type || '');
const currentTargetId = computed<number | null>(() => {
  const id = props.modelValue?.target_id;
  return id === undefined || id === null ? null : Number(id);
});

const pages = ref<Array<{ id: number; name: string; status: string }>>([]);
const products = ref<ProductAdminListItem[]>([]);
const categories = ref<CategoryAdminItem[]>([]);

watch(
  currentType,
  async (t) => {
    try {
      if (t === 'page' && !pages.value.length) {
        pages.value = (await decorationApi.listPages({ page_size: 100, status: 'published' })).items;
      } else if (t === 'product' && !products.value.length) {
        products.value = (await api.products({ status: 'on_sale', page: 1, page_size: 100 })).items;
      } else if (t === 'category' && !categories.value.length) {
        categories.value = (await api.categories()).items.filter((c) => c.status === 1);
      }
    } catch { /* target list failure does not block manual id input */ }
  },
  { immediate: true },
);

function onTypeChange(e: Event): void {
  const type = (e.target as HTMLSelectElement).value;
  if (!type) {
    emit('update:modelValue', null);
    return;
  }
  emit('update:modelValue', normalizeBlockLink(type, currentTargetId.value) || { type: type as DecorationLink['type'], target_id: ['community', 'mine', 'product_list'].includes(type) ? null : undefined });
}

function onTargetChange(e: Event): void {
  const raw = (e.target as HTMLInputElement).value;
  if (!props.modelValue) return;
  if (!raw) {
    emit('update:modelValue', { type: props.modelValue.type, target_id: undefined });
    return;
  }
  const id = Number(raw);
  emit('update:modelValue', { type: props.modelValue.type, target_id: Number.isFinite(id) && id > 0 ? id : undefined });
}
</script>

<template>
  <div class="dec-prop-grid" :data-testid="testId">
    <select class="select" :value="currentType" :data-testid="`${testId}-type`" @change="onTypeChange">
      <option value="">不跳转（无链接）</option>
      <option v-for="t in allowedTypes" :key="t" :value="t">{{ NAV_TARGET_LABELS[t] || t }}</option>
    </select>

    <template v-if="currentType">
      <select
        v-if="currentType === 'page' || currentType === 'product' || currentType === 'category'"
        class="select"
        :value="currentTargetId || ''"
        :data-testid="`${testId}-target-select`"
        @change="onTargetChange"
      >
        <option value="">请选择具体目标</option>
        <template v-if="currentType === 'page'">
          <option v-for="pg in pages" :key="pg.id" :value="pg.id">{{ pg.name }}（#{{ pg.id }}）</option>
        </template>
        <template v-else-if="currentType === 'product'">
          <option v-for="pr in products" :key="pr.id" :value="pr.id">{{ pr.name }}（#{{ pr.id }}）</option>
        </template>
        <template v-else-if="currentType === 'category'">
          <option v-for="c in categories" :key="c.id" :value="c.id">{{ c.name }}（#{{ c.id }}）</option>
        </template>
      </select>
      <div v-else-if="currentType === 'coupon'" style="display:flex;align-items:center;gap:8px">
        <input class="input num" type="number" min="1" placeholder="券模板 ID（如 101）" :value="currentTargetId || ''" :data-testid="`${testId}-coupon-id`" @input="onTargetChange" />
      </div>
      <div v-else class="field-hint">跳转站内{{ NAV_TARGET_LABELS[currentType] || currentType }}，仅作跳转不在装修模块渲染。</div>
      <div class="field-hint">当前目标：{{ describeLink(modelValue) }}（仅允许站内已发布对象）</div>
    </template>
  </div>
</template>
