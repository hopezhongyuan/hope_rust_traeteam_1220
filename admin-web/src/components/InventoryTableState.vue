<script setup lang="ts">
import Icon from './Icon.vue';

withDefaults(
  defineProps<{
    mode: 'loading' | 'error' | 'empty';
    columns: number;
    message?: string;
    hasFilters?: boolean;
    emptyText?: string;
    emptyDesc?: string;
  }>(),
  { message: '', hasFilters: false, emptyText: '暂无数据', emptyDesc: '' },
);
const emit = defineEmits<{ retry: []; reset: [] }>();
</script>

<template>
  <tbody v-if="mode === 'loading'" aria-busy="true" data-testid="table-loading">
    <tr v-for="row in 7" :key="row" class="skeleton-row">
      <td v-for="col in columns" :key="col">
        <div class="skeleton skeleton-bar" :style="{ width: col === 1 ? '88%' : '64%' }"></div>
      </td>
    </tr>
  </tbody>
  <tbody v-else-if="mode === 'error'">
    <tr>
      <td :colspan="columns">
        <div class="empty-state" data-testid="table-error">
          <div class="empty-icon" style="background:var(--red-soft);color:var(--red)"><Icon name="alert" :size="26" /></div>
          <div class="empty-title">加载失败，点击重试</div>
          <div class="empty-desc">{{ message || '网络或服务异常，请稍后重试；当前筛选条件已保留。' }}</div>
          <button class="btn btn-primary" @click="emit('retry')"><Icon name="refresh" :size="13" />重试</button>
        </div>
      </td>
    </tr>
  </tbody>
  <tbody v-else>
    <tr>
      <td :colspan="columns">
        <div class="empty-state" data-testid="table-empty">
          <div class="empty-icon"><Icon name="box" :size="26" /></div>
          <div class="empty-title">{{ hasFilters ? '没有符合条件的数据' : emptyText }}</div>
          <div class="empty-desc">{{ hasFilters ? '当前筛选条件下没有匹配结果，可清除筛选后查看全部。' : (emptyDesc || '暂无数据，可稍后刷新，或按页面指引新建。') }}</div>
          <button v-if="hasFilters" class="btn btn-secondary" @click="emit('reset')">清除筛选</button>
          <slot name="empty-action" />
        </div>
      </td>
    </tr>
  </tbody>
</template>
