<script setup lang="ts">
import { computed } from 'vue';
import Icon from './Icon.vue';
import { formatFullTime } from '../utils/format';
import { batchResultSummary, type BatchResultView } from '../utils/productBatch';

const props = defineProps<{ open: boolean; result: BatchResultView | null }>();
const emit = defineEmits<{ close: [] }>();

const summary = computed(() => (props.result ? batchResultSummary(props.result) : ''));
</script>

<template>
  <div v-if="open && result" class="modal-mask" @click.self="emit('close')">
    <div v-focus-trap="() => emit('close')" class="dialog batch-result-dialog" role="dialog" aria-modal="true" aria-label="批量操作结果" data-testid="batch-result-dialog">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">{{ result.label }}结果</div>
          <div class="dialog-sub" data-testid="batch-result-summary">{{ summary }}</div>
        </div>
        <button class="dialog-close" aria-label="关闭" @click="emit('close')"><Icon name="close" :size="12" /></button>
      </div>
      <div class="dialog-body">
        <div class="batch-result-stats" data-testid="batch-result-counts">
          <span class="chip chip-green">成功 {{ result.success_count }} 个</span>
          <span class="chip" :class="result.failure_count > 0 ? 'chip-red' : 'chip-gray'">失败 {{ result.failure_count }} 个</span>
          <span class="muted" style="font-size:12px">共 {{ result.total }} 个商品</span>
        </div>
        <div v-if="result.scheduled_at" class="notice" data-testid="batch-result-scheduled-at">
          <Icon name="clock" :size="14" />
          <div>定时执行时间：{{ formatFullTime(result.scheduled_at) }}（北京时间）</div>
        </div>
        <div class="batch-result-list" data-testid="batch-result-items">
          <div
            v-for="item in result.items"
            :key="item.product_id"
            class="batch-result-row"
            :class="{ 'is-failed': !item.success }"
            :data-result-id="item.product_id"
            :data-success="item.success ? 'true' : 'false'"
          >
            <div class="batch-result-name" :title="item.product_name">{{ item.product_name }}</div>
            <div class="batch-result-side">
              <span class="chip" :class="item.success ? 'chip-green' : 'chip-red'">{{ item.success ? '成功' : '失败' }}</span>
              <span v-if="!item.success" class="batch-result-reason" data-testid="batch-result-reason">{{ item.reason }}</span>
            </div>
          </div>
        </div>
      </div>
      <div class="dialog-foot">
        <button class="btn btn-primary" type="button" data-testid="batch-result-close" @click="emit('close')">知道了</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.batch-result-dialog { width: 640px; }
.batch-result-stats { display: flex; align-items: center; gap: 8px; }
.batch-result-list { display: flex; flex-direction: column; gap: 6px; max-height: 320px; overflow: auto; padding-right: 2px; }
.batch-result-row { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; padding: 9px 11px; border: 1px solid var(--line); border-radius: 10px; background: #fff; }
.batch-result-row.is-failed { border-color: #f3c6cc; background: #fff8f8; }
.batch-result-name { font-size: 12px; color: var(--text); line-height: 1.5; word-break: break-all; }
.batch-result-side { display: flex; flex-direction: column; align-items: flex-end; gap: 4px; flex: 0 0 auto; max-width: 58%; }
.batch-result-reason { font-size: 11px; color: var(--red); line-height: 1.45; text-align: right; word-break: break-all; }
</style>
