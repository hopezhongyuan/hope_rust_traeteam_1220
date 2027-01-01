<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from './Icon.vue';
import DateTime24Input from './DateTime24Input.vue';
import type { BatchOperationResponse } from '../api/types';
import { api } from '../api/endpoints';
import {
  beijingInputAfterMinutes,
  beijingInputToIso,
  beijingTodayAt,
  isoToBeijingInput,
} from '../utils/format';
import {
  BATCH_PRODUCT_LIMIT,
  checkBatchScheduleTime,
  checkBatchSelection,
  formatBatchRequestError,
} from '../utils/productBatch';

const props = defineProps<{
  open: boolean;
  productIds: number[];
  defaultScheduledAt?: string | null;
}>();
const emit = defineEmits<{ close: []; done: [response: BatchOperationResponse, scheduledAt: string] }>();

const action = ref<'on_sale' | 'off_sale'>('on_sale');
const timeInput = ref('');
const error = ref('');
const saving = ref(false);

const selectedCount = computed(() => new Set(props.productIds).size);

watch(
  () => props.open,
  (open) => {
    if (!open) return;
    error.value = '';
    action.value = 'on_sale';
    timeInput.value = props.defaultScheduledAt
      ? isoToBeijingInput(props.defaultScheduledAt)
      : beijingInputAfterMinutes(60);
  },
  { immediate: true },
);

async function submit(): Promise<void> {
  if (saving.value) return;
  error.value = '';
  const selection = checkBatchSelection(props.productIds);
  if (!selection.ok) {
    error.value = selection.error;
    return;
  }
  const iso = beijingInputToIso(timeInput.value);
  const timeCheck = checkBatchScheduleTime(iso);
  if (!timeCheck.ok) {
    error.value = timeCheck.error;
    return;
  }
  saving.value = true;
  try {
    const response = await api.batchScheduleProducts({
      product_ids: selection.ids,
      action: action.value,
      scheduled_at: iso as string,
    });
    emit('done', response, iso as string);
  } catch (err) {
    error.value = formatBatchRequestError(err, 'product:schedule');
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <div v-if="open" class="modal-mask" @click.self="emit('close')">
    <div v-focus-trap="() => { if (!saving) emit('close'); }" class="dialog" role="dialog" aria-modal="true" aria-label="批量定时上下架" data-testid="batch-schedule-dialog">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">批量定时上下架</div>
          <div class="dialog-sub">已选 {{ selectedCount }} 件商品 · 一次最多 {{ BATCH_PRODUCT_LIMIT }} 个</div>
        </div>
        <button class="dialog-close" aria-label="关闭" @click="emit('close')"><Icon name="close" :size="12" /></button>
      </div>
      <div class="dialog-body">
        <div class="field">
          <label>执行动作</label>
          <div class="opt-row">
            <button
              class="opt"
              :class="{ 'is-active': action === 'on_sale' }"
              :disabled="saving"
              type="button"
              data-batch-sch-action="on_sale"
              @click="action = 'on_sale'"
            >
              <Icon name="up" :size="14" />定时上架
            </button>
            <button
              class="opt"
              :class="{ 'is-active': action === 'off_sale' }"
              :disabled="saving"
              type="button"
              data-batch-sch-action="off_sale"
              @click="action = 'off_sale'"
            >
              <Icon name="down" :size="14" />定时下架
            </button>
          </div>
          <div class="field-hint">定时上架仅对草稿 / 已下架商品生效；定时下架仅对已上架商品生效；不合法商品逐条返回原因，不影响其他商品。</div>
        </div>
        <div class="field">
          <label>执行时间（北京时间，24 小时制）<span class="req">*</span></label>
          <DateTime24Input v-model="timeInput" data-testid="batch-schedule-time-input" />
          <div class="field-hint">格式 YYYY-MM-DD HH:mm，必须晚于当前北京时间 5 分钟以上</div>
        </div>
        <div class="quick">
          <button type="button" @click="timeInput = beijingInputAfterMinutes(15)">15 分钟后</button>
          <button type="button" @click="timeInput = beijingInputAfterMinutes(60)">1 小时后</button>
          <button type="button" @click="timeInput = beijingTodayAt(20, 0)">今天 20:00</button>
          <button type="button" @click="timeInput = beijingTodayAt(10, 1)">明早 10:00</button>
        </div>
        <div class="notice">
          <Icon name="alert" :size="14" />
          <div>每商品最多 1 条待执行任务，重复设置会覆盖旧时间；到点执行失败时保持原状态并标记「定时失败」。可在列表「定时状态」列查看或批量取消。</div>
        </div>
        <div v-if="error" class="alert-banner" style="margin:0" data-testid="batch-schedule-error">
          <Icon name="alert" :size="14" /><div>{{ error }}</div>
        </div>
      </div>
      <div class="dialog-foot">
        <button class="btn btn-secondary" type="button" :disabled="saving" @click="emit('close')">取消</button>
        <button class="btn btn-primary" type="button" :disabled="saving" data-testid="batch-schedule-submit" @click="submit">
          {{ saving ? '提交中…' : '确定设置定时' }}
        </button>
      </div>
    </div>
  </div>
</template>
