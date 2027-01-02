<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import { vFocusTrap } from '../../utils/dialogFocus';
import { api } from '../../api/endpoints';
import type { CategoryAdminItem } from '../../api/types';

import { sanitizeMerchantMessage } from '../../utils/merchantError';
const props = withDefaults(
  defineProps<{
    open: boolean;
    selectedIds?: number[];
    max?: number;
    minCount?: number;
    title?: string;
    subtitle?: string;
    hideIds?: boolean;
  }>(),
  { selectedIds: () => [], max: 10, minCount: 2, title: '', subtitle: '', hideIds: false },
);

const dialogTitle = computed(() => props.title || `选择分类（${props.minCount}–${props.max} 个）`);
const dialogSubtitle = computed(() => props.subtitle || '仅可选择启用中的分类；图标请在属性面板中从素材库逐个配置。');

const emit = defineEmits<{
  close: [];
  confirm: [items: CategoryAdminItem[]];
}>();

const all = ref<CategoryAdminItem[]>([]);
const keyword = ref('');
const selectedIdsLocal = ref<number[]>([]);
const loading = ref(false);
const error = ref('');

const filtered = computed(() => {
  const kw = keyword.value.trim().toLowerCase();
  return all.value.filter((c) => !kw || c.name.toLowerCase().includes(kw));
});

watch(
  () => props.open,
  (open) => {
    if (!open) return;
    selectedIdsLocal.value = [...props.selectedIds];
    keyword.value = '';
    void load();
  },
);

async function load(): Promise<void> {
  loading.value = true;
  error.value = '';
  try {
    all.value = (await api.categories()).items.filter((c) => c.status === 1);
  } catch (err) {
    error.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '分类加载失败') : '分类加载失败';
  } finally {
    loading.value = false;
  }
}

function toggle(id: number): void {
  if (selectedIdsLocal.value.includes(id)) {
    selectedIdsLocal.value = selectedIdsLocal.value.filter((v) => v !== id);
  } else if (selectedIdsLocal.value.length < props.max) {
    selectedIdsLocal.value = [...selectedIdsLocal.value, id];
  }
}

function confirm(): void {
  const map = new Map(all.value.map((c) => [c.id, c]));
  emit('confirm', selectedIdsLocal.value.map((id) => map.get(id)).filter((c): c is CategoryAdminItem => Boolean(c)));
}
</script>

<template>
  <div v-if="open" class="modal-mask" @click.self="emit('close')">
    <div v-focus-trap="() => emit('close')" class="dialog" style="width:560px" role="dialog" aria-label="选择分类" data-testid="category-picker-dialog">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">{{ dialogTitle }}</div>
          <div class="dialog-sub">{{ dialogSubtitle }}</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" @click="emit('close')"><Icon name="close" :size="12" /></button>
      </div>
      <div class="dialog-body">
        <input v-model="keyword" class="input" placeholder="搜索分类名称" data-testid="category-picker-keyword" />
        <div v-if="error" class="dec-alert dec-alert-error" style="margin:0">{{ error }}</div>
        <div v-if="loading" style="padding:20px"><div class="skeleton" style="height:100px"></div></div>
        <div v-else class="dec-picker-list" style="max-height:360px" data-testid="category-picker-list">
          <div v-for="c in filtered" :key="c.id" class="dec-picker-row" :class="{ 'is-selected': selectedIdsLocal.includes(c.id) }" :data-category-id="c.id" @click="toggle(c.id)">
            <span class="dec-checkbox-box" :class="{ 'is-on': selectedIdsLocal.includes(c.id) }"><Icon v-if="selectedIdsLocal.includes(c.id)" name="check" :size="11" /></span>
            <span style="font-size:13px"><span :style="{ paddingLeft: `${(c.level - 1) * 12}px` }"></span>{{ c.name }}</span>
            <span class="hint" style="margin-left:auto">{{ hideIds ? '' : `#${c.id} · ` }}商品 {{ c.product_count }}</span>
          </div>
        </div>
        <div style="font-size:12px;color:var(--text-2)" data-testid="category-picker-count">已选 {{ selectedIdsLocal.length }} / {{ max }} 个</div>
      </div>
      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" @click="emit('close')">取消</button>
        <button type="button" class="btn btn-primary" data-testid="category-picker-confirm" @click="confirm">确认选择（{{ selectedIdsLocal.length }}）</button>
      </div>
    </div>
  </div>
</template>
