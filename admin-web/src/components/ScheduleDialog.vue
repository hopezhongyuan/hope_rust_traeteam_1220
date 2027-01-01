<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from './Icon.vue';
import DateTime24Input from './DateTime24Input.vue';
import type { ScheduleState } from '../api/types';
import { api } from '../api/endpoints';
import { ApiClientError } from '../api/client';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { beijingInputAfterMinutes, beijingInputToIso, beijingTodayAt, formatFullTime, isoToBeijingInput } from '../utils/format';
import { sanitizeMerchantMessage } from '../utils/merchantError';

export interface ScheduleTarget {
  id: number;
  name: string;
  status: string;
  scheduled_action: string | null;
  scheduled_at: string | null;
}

const props = defineProps<{ open: boolean; product: ScheduleTarget | null }>();
const emit = defineEmits<{ close: []; saved: [state: ScheduleState]; cancelled: [state: ScheduleState] }>();

const action = ref<'on_sale' | 'off_sale'>('on_sale');
const timeInput = ref('');
const error = ref('');
const saving = ref(false);
const cancelling = ref(false);

const statusText = computed(() => {
  const map: Record<string, string> = { draft: '草稿', on_sale: '已上架', off_sale: '已下架' };
  return props.product ? map[props.product.status] || props.product.status : '';
});

const canUp = computed(() => props.product?.status === 'draft' || props.product?.status === 'off_sale');
const canDown = computed(() => props.product?.status === 'on_sale');

watch(
  () => [props.open, props.product?.id] as const,
  () => {
    if (!props.open || !props.product) return;
    error.value = '';
    if (props.product.scheduled_action === 'on_sale' || props.product.scheduled_action === 'off_sale') {
      action.value = props.product.scheduled_action;
    } else {
      action.value = props.product.status === 'on_sale' ? 'off_sale' : 'on_sale';
    }
    timeInput.value = props.product.scheduled_at
      ? isoToBeijingInput(props.product.scheduled_at)
      : beijingInputAfterMinutes(60);
  },
  { immediate: true },
);

async function save(): Promise<void> {
  if (!props.product || saving.value) return;
  error.value = '';
  if ((action.value === 'on_sale' && !canUp.value) || (action.value === 'off_sale' && !canDown.value)) {
    error.value = action.value === 'on_sale' ? '当前商品已上架，不可设置定时上架' : '草稿或未上架商品不可设置定时下架';
    return;
  }
  const iso = beijingInputToIso(timeInput.value);
  if (!iso) {
    error.value = '请选择有效的执行时间';
    return;
  }
  if (Date.parse(iso) <= Date.now() + 5 * 60_000) {
    error.value = '定时时间需晚于当前时间 5 分钟以上';
    return;
  }
  saving.value = true;
  try {
    const state = await api.setSchedule(props.product.id, { action: action.value, scheduled_at: iso });
    showToast(`定时已设置：${action.value === 'on_sale' ? '上架' : '下架'} ${formatFullTime(state.scheduled_at)}`);
    emit('saved', state);
    emit('close');
  } catch (err) {
    if (err instanceof ApiClientError) {
      error.value = sanitizeMerchantMessage(err.message, '设置失败，请重试');
    } else {
      error.value = '设置失败，请重试';
    }
  } finally {
    saving.value = false;
  }
}

async function cancelSchedule(): Promise<void> {
  if (!props.product || cancelling.value) return;
  cancelling.value = true;
  error.value = '';
  try {
    const state = await api.cancelSchedule(props.product.id);
    showToast('已取消定时任务');
    emit('cancelled', state);
    emit('close');
  } catch (err) {
    error.value = err instanceof ApiClientError ? sanitizeMerchantMessage(err.message, '取消失败，请重试') : '取消失败，请重试';
  } finally {
    cancelling.value = false;
  }
}
</script>

<template>
  <div v-if="open && product" class="modal-mask" @click.self="emit('close')">
    <div v-focus-trap="() => { if (!saving && !cancelling) emit('close'); }" class="dialog" role="dialog" aria-modal="true" aria-label="定时上下架" data-testid="schedule-dialog">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">定时上下架</div>
          <div class="dialog-sub">{{ product.name }} · 当前状态：{{ statusText }}</div>
        </div>
        <button class="dialog-close" aria-label="关闭" @click="emit('close')"><Icon name="close" :size="12" /></button>
      </div>
      <div class="dialog-body">
        <div v-if="!session.canSchedule" class="notice notice-amber">
          <Icon name="lock" :size="14" />
          <div>当前账号没有定时上下架权限，无法提交；如需使用请联系超级管理员开通。</div>
        </div>
        <div class="field">
          <label>执行动作</label>
          <div class="opt-row">
            <button class="opt" :class="{ 'is-active': action === 'on_sale' }" :disabled="!canUp" data-sch-action="up" @click="action = 'on_sale'">
              <Icon name="up" :size="14" />定时上架
            </button>
            <button class="opt" :class="{ 'is-active': action === 'off_sale' }" :disabled="!canDown" data-sch-action="down" @click="action = 'off_sale'">
              <Icon name="down" :size="14" />定时下架
            </button>
          </div>
          <div class="field-hint">草稿 / 已下架仅可定时上架；已上架仅可定时下架。当前{{ canUp ? '可设置定时上架' : '仅可设置定时下架' }}。</div>
        </div>
        <div class="field">
          <label>执行时间（北京时间，24 小时制）<span class="req">*</span></label>
          <DateTime24Input v-model="timeInput" data-testid="schedule-time-input" />
          <div class="field-hint">格式 YYYY-MM-DD HH:mm，需晚于当前北京时间 5 分钟以上</div>
        </div>
        <div class="quick">
          <button type="button" @click="timeInput = beijingInputAfterMinutes(15)">15 分钟后</button>
          <button type="button" @click="timeInput = beijingInputAfterMinutes(60)">1 小时后</button>
          <button type="button" @click="timeInput = beijingTodayAt(20, 0)">今天 20:00</button>
          <button type="button" @click="timeInput = beijingTodayAt(10, 1)">明早 10:00</button>
        </div>
        <div class="notice">
          <Icon name="alert" :size="14" />
          <div>每商品最多 1 条待执行任务，重复设置覆盖旧值。到点执行失败时保持原状态、清空任务并在列表标记红色「定时失败」标签；站内消息通知网关当前未联通。</div>
        </div>
        <div v-if="error" class="alert-banner" style="margin:0" data-testid="schedule-error">
          <Icon name="alert" :size="14" /><div>{{ error }}</div>
        </div>
      </div>
      <div class="dialog-foot" style="justify-content:space-between">
        <div>
          <button
            v-if="product.scheduled_action"
            class="btn btn-danger"
            type="button"
            :disabled="cancelling"
            data-testid="cancel-schedule"
            @click="cancelSchedule"
          >
            {{ cancelling ? '取消中…' : '取消定时任务' }}
          </button>
        </div>
        <div style="display:flex;gap:9px">
          <button class="btn btn-secondary" type="button" @click="emit('close')">关闭</button>
          <button class="btn btn-primary" type="button" :disabled="saving" data-testid="schedule-submit" @click="save">
            {{ saving ? '提交中…' : '确定设置' }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
