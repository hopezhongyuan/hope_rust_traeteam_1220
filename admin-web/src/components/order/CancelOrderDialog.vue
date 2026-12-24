<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { cancelAdminOrder, type OrderDetail } from '../../api/orders';
import { formatCents } from '../../utils/format';
import { formatOrderActionError, orderStatusLabel } from '../../utils/order';
import OrderModalShell from './OrderModalShell.vue';

const props = withDefaults(
  defineProps<{
    open: boolean;
    order: { id: number; order_no: string; status: string; pay_amount: number; refunded_amount?: number } | null;
  }>(),
  { order: null },
);

const emit = defineEmits<{ close: []; completed: [detail: OrderDetail]; refresh: [] }>();

const presets = ['库存不足', '用户要求取消', '地址无法配送', '其他'];
const selectedPreset = ref('用户要求取消');
const note = ref('');
const loading = ref(false);
const serverError = ref('');

const isPaid = computed(() => props.order?.status === 'paid');
const refundCents = computed(() => (props.order ? Math.max(0, props.order.pay_amount - (props.order.refunded_amount || 0)) : 0));

watch(
  () => props.open,
  (open) => {
    if (open) {
      selectedPreset.value = '用户要求取消';
      note.value = '';
      serverError.value = '';
    }
  },
);

async function submit(): Promise<void> {
  if (!props.order || loading.value) return;
  const reason = (note.value.trim() ? `${selectedPreset.value}：${note.value.trim()}` : selectedPreset.value).slice(0, 200);
  loading.value = true;
  serverError.value = '';
  try {
    const updated = await cancelAdminOrder(props.order.id, { reason });
    emit('completed', updated);
    emit('close');
  } catch (err) {
    serverError.value = formatOrderActionError(err, 'order:refund');
    if (err && typeof (err as { status?: number }).status === 'number' && [0, 409].includes((err as { status: number }).status)) emit('refresh');
  } finally {
    loading.value = false;
  }
}
</script>

<template>
  <OrderModalShell
    :open="open"
    title="取消订单"
    :subtitle="order ? `${order.order_no} · ${orderStatusLabel(order.status)} · 实付 ${formatCents(order.pay_amount)}` : ''"
    confirm-text="确认取消订单"
    confirm-danger
    :loading="loading"
    :server-error="serverError"
    test-id="order-cancel-modal"
    @close="emit('close')"
    @confirm="submit"
  >
    <div class="danger-box">
      {{ isPaid
        ? `该订单已支付，取消后将原路退款 ${formatCents(refundCents)}，不调用 08 release、库存不回补。订单将转为已取消。`
        : '该订单尚未支付，取消后订单不可恢复，锁定库存将按 SKU 调用 08 release 释放，不产生退款。' }}
    </div>
    <div class="field">
      <label>取消原因 <span class="req">*</span>（需 order:refund 权限）</label>
      <div class="o-reason-options">
        <button
          v-for="item in presets"
          :key="item"
          type="button"
          class="o-reason-pill"
          :class="{ 'is-active': selectedPreset === item }"
          :data-reason="item"
          @click="selectedPreset = item"
        >
          {{ item }}
        </button>
      </div>
    </div>
    <div class="field">
      <label>补充说明（选填）</label>
      <input v-model="note" class="input" placeholder="最多补充 180 字" maxlength="180" data-testid="cancel-reason-note" />
    </div>
  </OrderModalShell>
</template>
