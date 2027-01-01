<script setup lang="ts">
import { ref, watch } from 'vue';
import InventoryModal from './InventoryModal.vue';
import Icon from './Icon.vue';
import { api } from '../api/endpoints';
import { ApiClientError } from '../api/client';
import type { InventoryBalanceItem } from '../api/types';
import { formatQty, MAX_STOCKTAKE_SKUS, stockStatusMeta } from '../utils/inventory';

import { sanitizeMerchantMessage } from '../utils/merchantError';
const props = withDefaults(
  defineProps<{
    open: boolean;
    multiple?: boolean;
    selectedIds?: number[];
    selectedItems?: InventoryBalanceItem[];
    max?: number;
    initialKeyword?: string;
  }>(),
  { multiple: false, selectedIds: () => [], selectedItems: () => [], max: MAX_STOCKTAKE_SKUS, initialKeyword: '' },
);
const emit = defineEmits<{
  close: [];
  pick: [item: InventoryBalanceItem];
  confirm: [items: InventoryBalanceItem[]];
}>();

const keyword = ref('');
const items = ref<InventoryBalanceItem[]>([]);
const page = ref(1);
const pageSize = 8;
const total = ref(0);
const loading = ref(false);
const error = ref('');
const maxHint = ref('');
const picked = ref<Map<number, InventoryBalanceItem>>(new Map());
let requestSeq = 0;

watch(
  () => props.open,
  (open) => {
    if (!open) return;
    keyword.value = props.initialKeyword;
    page.value = 1;
    error.value = '';
    maxHint.value = '';
    picked.value = new Map(props.selectedItems.map((item) => [item.sku_id, item]));
    void load();
  },
);

async function load(): Promise<void> {
  const seq = ++requestSeq;
  loading.value = true;
  error.value = '';
  try {
    const res = await api.inventoryBalances({
      keyword: keyword.value.trim() || undefined,
      page: page.value,
      page_size: pageSize,
    });
    if (seq !== requestSeq) return;
    items.value = res.items;
    total.value = res.total;
    for (const item of res.items) {
      if (picked.value.has(item.sku_id)) picked.value.set(item.sku_id, item);
    }
  } catch (err) {
    if (seq !== requestSeq) return;
    if (err instanceof ApiClientError && err.status === 403) return;
    error.value = err instanceof Error ? sanitizeMerchantMessage(err.message, 'SKU 加载失败') : 'SKU 加载失败';
  } finally {
    if (seq === requestSeq) loading.value = false;
  }
}

function search(): void {
  page.value = 1;
  void load();
}

function toggle(item: InventoryBalanceItem): void {
  if (!props.multiple) {
    emit('pick', item);
    emit('close');
    return;
  }
  maxHint.value = '';
  const next = new Map(picked.value);
  if (next.has(item.sku_id)) next.delete(item.sku_id);
  else if (next.size >= props.max) maxHint.value = `最多选择 ${props.max} 个 SKU`;
  else next.set(item.sku_id, item);
  picked.value = next;
}

function removePicked(id: number): void {
  const next = new Map(picked.value);
  next.delete(id);
  picked.value = next;
}

function confirmMulti(): void {
  emit('confirm', Array.from(picked.value.values()));
  emit('close');
}
</script>

<template>
  <InventoryModal
    :open="open"
    title="选择 SKU"
    :subtitle="multiple ? `可多选，最多 ${max} 个；按商品名、SPU 或 SKU 编码搜索` : '选择 1 个 SKU 加入单据明细'"
    :wide="true"
    :confirm-text="multiple ? '确定选择' : '关闭'"
    :cancel-text="multiple ? '取消' : ''"
    :hide-confirm="!multiple"
    @close="emit('close')"
    @confirm="confirmMulti"
  >
    <template v-if="!multiple" #footer>
      <button class="btn btn-secondary" @click="emit('close')">关闭</button>
    </template>
    <form class="date-range" @submit.prevent="search">
      <input v-model="keyword" class="input" placeholder="商品名 / SPU 编码 / SKU 编码" aria-label="搜索 SKU" />
      <button type="submit" class="btn btn-secondary">搜索</button>
    </form>

    <div v-if="maxHint" class="field-error">{{ maxHint }}</div>
    <div v-if="error" class="alert-banner" style="margin:0">
      <Icon name="alert" :size="14" /><div>{{ error }} <button class="btn-link" @click="load">重试</button></div>
    </div>
    <div v-else class="sku-option-list" aria-live="polite">
      <div v-if="loading" style="padding:28px;text-align:center;color:var(--text-3);font-size:12px">正在加载 SKU…</div>
      <div v-else-if="!items.length" style="padding:28px;text-align:center;color:var(--text-3);font-size:12px">未找到匹配 SKU，请更换关键词</div>
      <div
        v-for="item in items"
        v-else
        :key="item.sku_id"
        class="sku-option"
        :class="{ 'is-picked': picked.has(item.sku_id) }"
        @click="toggle(item)"
      >
        <div class="sku-option-main">
          <div class="cell-name mono ellipsis">{{ item.sku_code || `SKU-${item.sku_id}` }}</div>
          <div class="sku-option-meta ellipsis">{{ item.product_name }} · {{ item.spec_text }} · {{ item.spu_code || '无 SPU' }}</div>
        </div>
        <div style="text-align:right;flex:0 0 auto">
          <div class="num" style="font-size:12px">可用 <b>{{ formatQty(item.available) }}</b></div>
          <span class="chip" :class="stockStatusMeta(item.stock_status).chip" style="margin-top:3px">{{ stockStatusMeta(item.stock_status).label }}</span>
        </div>
      </div>
    </div>

    <div style="display:flex;align-items:center;justify-content:space-between;font-size:12px;color:var(--text-2)">
      <span>共 {{ formatQty(total) }} 个 SKU · 第 {{ page }} 页</span>
      <div style="display:flex;gap:6px">
        <button class="btn btn-secondary btn-sm" :disabled="page <= 1 || loading" @click="page -= 1; load()">上一页</button>
        <button class="btn btn-secondary btn-sm" :disabled="items.length < pageSize || loading" @click="page += 1; load()">下一页</button>
      </div>
    </div>

    <div v-if="multiple && picked.size" class="field">
      <label>已选 {{ picked.size }} / {{ max }} 个</label>
      <div class="sku-chips">
        <span v-for="[id, item] in picked" :key="id" class="sku-chip mono">
          {{ item.sku_code || `#${id}` }}
          <button type="button" aria-label="移除" @click="removePicked(id)"><Icon name="close" :size="11" /></button>
        </span>
      </div>
    </div>
  </InventoryModal>
</template>
