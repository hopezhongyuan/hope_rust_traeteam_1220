<script setup lang="ts">
import { ref, watch } from 'vue';
import { rejectAdminAfterSale, type AfterSaleDetail } from '../../api/orders';
import { formatCents } from '../../utils/format';
import { afterSaleTypeLabel, formatOrderActionError } from '../../utils/order';
import OrderModalShell from './OrderModalShell.vue';

const props = withDefaults(
  defineProps<{
    open: boolean;
    detail: AfterSaleDetail | null;
  }>(),
  { detail: null },
);

const emit = defineEmits<{ close: []; completed: [detail: AfterSaleDetail]; refresh: [] }>();

const reason = ref('');
const loading = ref(false);
const serverError = ref('');
const fieldError = ref('');

watch(
  () => props.open,
  (open) => {
    if (open) {
      reason.value = '';
      serverError.value = '';
      fieldError.value = '';
    }
  },
);

async function submit(): Promise<void> {
  if (!props.detail || loading.value) return;
  const value = reason.value.trim();
  if (!value) {
    fieldError.value = '拒绝理由不能为空，且将展示给买家';
    return;
  }
  if ([...value].length > 200) {
    fieldError.value = '拒绝理由不能超过 200 字';
    return;
  }
  fieldError.value = '';
  loading.value = true;
  serverError.value = '';
  try {
    const updated = await rejectAdminAfterSale(props.detail.id, { reason: value });
    emit('completed', updated);
    emit('close');
  } catch (err) {
    serverError.value = formatOrderActionError(err, 'order:aftersale');
    if (err && typeof (err as { status?: number }).status === 'number' && [0, 409].includes((err as { status: number }).status)) emit('refresh');
  } finally {
    loading.value = false;
  }
}
</script>

<template>
  <OrderModalShell
    :open="open"
    title="拒绝售后申请"
    :subtitle="detail ? `${detail.after_sale_no} · ${afterSaleTypeLabel(detail.type)} · 申请 ${formatCents(detail.amount)}` : ''"
    confirm-text="确认拒绝"
    confirm-danger
    :loading="loading"
    :server-error="serverError"
    test-id="reject-after-sale-modal"
    @close="emit('close')"
    @confirm="submit"
  >
    <div class="field">
      <label>拒绝理由 <span class="req">*</span> <span class="counter">{{ [...reason].length }} / 200</span></label>
      <textarea
        v-model="reason"
        class="input o-textarea"
        :class="{ 'is-error': fieldError }"
        rows="4"
        placeholder="理由将展示给买家，不能为空（需 order:aftersale 权限）"
        data-testid="reject-reason-input"
      />
      <div v-if="fieldError" class="field-error" data-testid="reject-reason-error">{{ fieldError }}</div>
      <div class="field-hint">拒绝后售后单转为已拒绝，不产生退款；买家在订单完成 7 天窗口内可重新发起申请。</div>
    </div>
  </OrderModalShell>
</template>
