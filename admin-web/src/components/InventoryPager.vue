<script setup lang="ts">
import { computed } from 'vue';
import Icon from './Icon.vue';
import { formatQty } from '../utils/inventory';

const props = withDefaults(
  defineProps<{ total: number; page: number; pageSize: number; loading?: boolean }>(),
  { loading: false },
);
const emit = defineEmits<{ change: [page: number, pageSize: number] }>();

const totalPages = computed(() => Math.max(1, Math.ceil(props.total / props.pageSize)));
const pageNumbers = computed(() => {
  const pages: number[] = [];
  const start = Math.max(1, Math.min(props.page - 2, totalPages.value - 4));
  const end = Math.min(totalPages.value, start + 4);
  for (let i = start; i <= end; i++) pages.push(i);
  return pages;
});

function go(target: number): void {
  const next = Math.max(1, Math.min(totalPages.value, target));
  if (next !== props.page && !props.loading) emit('change', next, props.pageSize);
}

function changeSize(event: Event): void {
  const size = Number.parseInt((event.target as HTMLSelectElement).value, 10);
  if (size && size !== props.pageSize) emit('change', 1, size);
}
</script>

<template>
  <div class="pager">
    <div style="display:flex;align-items:center;gap:12px">
      <span>共 <b class="num">{{ formatQty(total) }}</b> 条 · 第 {{ page }} / {{ totalPages }} 页</span>
      <select class="select" style="width:112px;height:30px;font-size:12px" aria-label="每页条数" :value="pageSize" @change="changeSize">
        <option :value="10">每页 10 条</option>
        <option :value="20">每页 20 条</option>
        <option :value="50">每页 50 条</option>
      </select>
    </div>
    <div class="pager-pages">
      <button class="pg" aria-label="上一页" :disabled="loading || page <= 1" :style="page <= 1 ? 'opacity:.4;cursor:not-allowed' : ''" @click="go(page - 1)">
        <Icon name="back" :size="13" />
      </button>
      <button v-for="n in pageNumbers" :key="n" class="pg num" :class="{ 'is-active': n === page }" :disabled="loading" @click="go(n)">{{ n }}</button>
      <button class="pg" aria-label="下一页" :disabled="loading || page >= totalPages" :style="page >= totalPages ? 'opacity:.4;cursor:not-allowed' : ''" @click="go(page + 1)">
        <Icon name="chev" :size="13" />
      </button>
    </div>
  </div>
</template>
