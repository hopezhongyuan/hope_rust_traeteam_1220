<script setup lang="ts">
import Icon from '../Icon.vue';

withDefaults(defineProps<{
  loading?: boolean;
  error?: string;
  errorCode?: string;
  errorStatus?: number;
  empty?: boolean;
  emptyTitle?: string;
  emptyDesc?: string;
  compact?: boolean;
}>(), {
  loading: false,
  error: '',
  errorCode: '',
  errorStatus: 0,
  empty: false,
  emptyTitle: '该区间暂无统计数据',
  emptyDesc: '当前区间没有可汇总的数据，指标不以 0 冒充。可切换时间范围后重试。',
  compact: false,
});

const emit = defineEmits<{ retry: [] }>();
</script>

<template>
  <div v-if="loading" class="an-skeleton-box" :class="{ 'is-compact': compact }" data-testid="an-skeleton" aria-busy="true" aria-label="数据加载中">
    <div class="skeleton an-sk-line w40"></div>
    <div class="an-sk-grid">
      <div class="skeleton an-sk-card"></div>
      <div class="skeleton an-sk-card"></div>
      <div class="skeleton an-sk-card"></div>
      <div class="skeleton an-sk-card"></div>
    </div>
    <div class="skeleton an-sk-block"></div>
  </div>

  <div v-else-if="error" class="an-error-state" :class="{ 'is-compact': compact }" role="alert" data-testid="an-error-state">
    <div class="empty-icon" style="background:var(--red-soft);color:var(--red)"><Icon name="alert" :size="28" /></div>
    <div class="empty-title">{{ errorStatus ? `请求失败（HTTP ${errorStatus}）` : '数据加载失败' }}</div>
    <p class="empty-desc">{{ error }}</p>
    <div v-if="errorCode" class="an-error-code">错误码：<span class="num" data-testid="an-error-code">{{ errorCode }}</span></div>
    <button type="button" class="btn btn-primary btn-sm" data-testid="an-retry-btn" @click="emit('retry')">重试</button>
  </div>

  <div v-else-if="empty" class="empty-state" :class="{ 'is-compact': compact }" data-testid="an-empty-state">
    <div class="empty-icon"><Icon name="doc" :size="28" /></div>
    <div class="empty-title">{{ emptyTitle }}</div>
    <p class="empty-desc">{{ emptyDesc }}</p>
    <slot name="empty-action" />
  </div>

  <slot v-else />
</template>
