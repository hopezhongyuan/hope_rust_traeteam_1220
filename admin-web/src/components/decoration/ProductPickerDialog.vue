<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import { vFocusTrap } from '../../utils/dialogFocus';
import { api } from '../../api/endpoints';
import type { ProductAdminListItem } from '../../api/types';
import { formatPriceRange } from '../../utils/format';

import { sanitizeMerchantMessage } from '../../utils/merchantError';
const props = withDefaults(
  defineProps<{
    open: boolean;
    selectedIds?: number[];
    max?: number;
  }>(),
  { selectedIds: () => [], max: 30 },
);

const emit = defineEmits<{
  close: [];
  confirm: [items: ProductAdminListItem[]];
}>();

const keyword = ref('');
const statusFilter = ref('on_sale');
const page = ref(1);
const pageSize = 8;
const total = ref(0);
const items = ref<ProductAdminListItem[]>([]);
const selectedMap = ref<Map<number, ProductAdminListItem>>(new Map());
const loading = ref(false);
const error = ref('');
const limitHint = ref('');

const totalPages = computed(() => Math.max(1, Math.ceil(total.value / pageSize)));
const selectedList = computed(() => [...selectedMap.value.values()]);

watch(
  () => props.open,
  (open) => {
    if (!open) return;
    keyword.value = '';
    page.value = 1;
    error.value = '';
    limitHint.value = '';
    // 预置已选：保留外部传入 id（若当前页不含则先建占位，加载后由详情补齐名称）
    const map = new Map<number, ProductAdminListItem>();
    for (const id of props.selectedIds) {
      map.set(id, { id, name: `商品 #${id}`, main_image_url: null, price_min_cents: null, price_max_cents: null, status: '' } as ProductAdminListItem);
    }
    selectedMap.value = map;
    void load();
  },
);

async function load(): Promise<void> {
  loading.value = true;
  error.value = '';
  try {
    const res = await api.products({
      keyword: keyword.value.trim() || undefined,
      status: statusFilter.value || undefined,
      page: page.value,
      page_size: pageSize,
    });
    items.value = res.items;
    total.value = res.total;
    // 用真实商品数据补齐已选项名称与价格
    const next = new Map(selectedMap.value);
    for (const it of res.items) {
      if (next.has(it.id)) next.set(it.id, it);
    }
    // 对不在当前页的占位项通过详情补齐（最多前 30 个）
    const missing = [...next.values()].filter((it) => it.name === `商品 #${it.id}`);
    for (const m of missing.slice(0, 30)) {
      try {
        const detail = await api.productDetail(m.id);
        if (next.has(detail.id)) next.set(detail.id, detail);
      } catch { /* keep placeholder */ }
    }
    selectedMap.value = next;
  } catch (err) {
    error.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '商品加载失败') : '商品加载失败';
  } finally {
    loading.value = false;
  }
}

function toggle(item: ProductAdminListItem): void {
  limitHint.value = '';
  const next = new Map(selectedMap.value);
  if (next.has(item.id)) next.delete(item.id);
  else {
    if (next.size >= props.max) {
      limitHint.value = `最多选择 ${props.max} 个商品，请先取消部分已选商品`;
      return;
    }
    next.set(item.id, item);
  }
  selectedMap.value = next;
}

function search(): void {
  page.value = 1;
  void load();
}
</script>

<template>
  <div v-if="open" class="modal-mask" @click.self="emit('close')">
    <div v-focus-trap="() => emit('close')" class="dialog" style="width:680px" role="dialog" aria-label="选择商品" data-testid="product-picker-dialog">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">选择商品（最多 {{ max }} 个）</div>
          <div class="dialog-sub">仅引用商品库中已有商品，不会新建商品；已下架商品在小程序展示时会自动跳过。</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" @click="emit('close')"><Icon name="close" :size="12" /></button>
      </div>
      <div class="dialog-body">
        <div style="display:flex;gap:8px">
          <input v-model="keyword" class="input" style="flex:1" placeholder="搜索商品名称或 SPU 编码" data-testid="product-picker-keyword" @keyup.enter="search" />
          <select v-model="statusFilter" class="select" style="width:120px" data-testid="product-picker-status" @change="search">
            <option value="on_sale">上架中</option>
            <option value="">全部状态</option>
            <option value="off_sale">已下架</option>
            <option value="draft">草稿</option>
          </select>
          <button type="button" class="btn btn-secondary" data-testid="product-picker-search" @click="search">查询</button>
        </div>

        <div v-if="limitHint" class="dec-alert dec-alert-warn" style="margin:0">{{ limitHint }}</div>
        <div v-if="error" class="dec-alert dec-alert-error" style="margin:0">
          <span style="flex:1">{{ error }}</span>
          <button type="button" class="btn-link" @click="load">重试</button>
        </div>

        <div v-if="loading" class="dec-picker-list">
          <div v-for="i in 4" :key="i" style="padding:12px"><div class="skeleton" style="height:32px"></div></div>
        </div>
        <div v-else-if="!items.length" class="empty-state" data-testid="product-picker-empty">未找到符合条件的商品</div>
        <div v-else class="dec-picker-list" data-testid="product-picker-list">
          <div v-for="it in items" :key="it.id" class="dec-picker-row" :class="{ 'is-selected': selectedMap.has(it.id) }" :data-product-id="it.id" @click="toggle(it)">
            <span class="dec-checkbox-box" :class="{ 'is-on': selectedMap.has(it.id) }"><Icon v-if="selectedMap.has(it.id)" name="check" :size="11" /></span>
            <img v-if="it.main_image_url" :src="it.main_image_url" class="dec-picker-thumb" alt="" />
            <div v-else class="dec-picker-thumb"></div>
            <div style="flex:1;min-width:0">
              <div style="font-weight:600;font-size:13px">{{ it.name }}</div>
              <div class="hint">#{{ it.id }} · {{ it.spu_code || '—' }} · {{ it.status === 'on_sale' ? '上架中' : it.status }}</div>
            </div>
            <span class="num" style="font-size:12px;font-weight:600">{{ formatPriceRange(it.price_min_cents, it.price_max_cents) }}</span>
          </div>
        </div>

        <div style="display:flex;align-items:center;justify-content:space-between;font-size:12px;color:var(--text-2)">
          <span data-testid="product-picker-count">已选 {{ selectedList.length }} / {{ max }} 个</span>
          <div style="display:flex;align-items:center;gap:8px">
            <button type="button" class="btn btn-sm btn-secondary" :disabled="page <= 1 || loading" @click="page--; load()">上一页</button>
            <span class="num">{{ page }} / {{ totalPages }}</span>
            <button type="button" class="btn btn-sm btn-secondary" :disabled="page >= totalPages || loading" @click="page++; load()">下一页</button>
          </div>
        </div>
      </div>
      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" @click="emit('close')">取消</button>
        <button type="button" class="btn btn-primary" data-testid="product-picker-confirm" @click="emit('confirm', selectedList)">确认选择（{{ selectedList.length }}）</button>
      </div>
    </div>
  </div>
</template>
