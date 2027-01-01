<script setup lang="ts">
import Icon from './Icon.vue';

defineProps<{
  open: boolean;
  count: number;
  loading?: boolean;
  serverError?: string;
}>();
const emit = defineEmits<{ confirm: []; close: [] }>();
</script>

<template>
  <div v-if="open" class="modal-mask" @click.self="emit('close')">
    <div v-focus-trap="() => { if (!loading) emit('close'); }" class="dialog" role="dialog" aria-modal="true" aria-label="取消定时任务" data-testid="batch-cancel-schedule-dialog">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">取消批量定时任务？</div>
          <div class="dialog-sub">已选 {{ count }} 件商品 · 取消后到点不再自动执行</div>
        </div>
        <button class="dialog-close" aria-label="关闭" @click="emit('close')"><Icon name="close" :size="12" /></button>
      </div>
      <div class="dialog-body">
        <div class="danger-box">
          <Icon name="alert" :size="14" />
          <div>将清空所选商品已挂起的定时任务，商品当前上下架状态保持不变；到点后不会再自动执行。无挂起任务或不存在 / 已删除商品会逐条返回结果。</div>
        </div>
        <div v-if="serverError" class="alert-banner" style="margin:0" data-testid="batch-cancel-schedule-error">
          <Icon name="alert" :size="14" /><div>{{ serverError }}</div>
        </div>
      </div>
      <div class="dialog-foot">
        <button class="btn btn-secondary" type="button" :disabled="loading" @click="emit('close')">暂不取消</button>
        <button class="btn btn-danger" type="button" :disabled="loading" data-testid="batch-cancel-schedule-confirm" @click="emit('confirm')">
          {{ loading ? '取消中…' : '确认取消定时' }}
        </button>
      </div>
    </div>
  </div>
</template>
