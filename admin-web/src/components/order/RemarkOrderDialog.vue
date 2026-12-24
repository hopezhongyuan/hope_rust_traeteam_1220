<script setup lang="ts">
import { ref, watch } from 'vue';
import { remarkAdminOrder, type OrderDetail } from '../../api/orders';
import { session } from '../../stores/session';
import { formatOrderActionError } from '../../utils/order';
import OrderModalShell from './OrderModalShell.vue';

const props = withDefaults(
  defineProps<{
    open: boolean;
    order: { id: number; order_no: string; remark?: string | null } | null;
  }>(),
  { order: null },
);

const emit = defineEmits<{ close: []; completed: [detail: OrderDetail]; refresh: [] }>();

const remark = ref('');
const loading = ref(false);
const serverError = ref('');
const fieldError = ref('');

watch(
  () => props.open,
  (open) => {
    if (!open) return;
    remark.value = props.order?.remark || '';
    serverError.value = '';
    fieldError.value = '';
  },
);

async function submit(): Promise<void> {
  if (!props.order || loading.value) return;
  const value = remark.value.trim();
  const len = [...value].length;
  if (!value) {
    fieldError.value = '备注内容不能为空';
    return;
  }
  if (len > 200) {
    fieldError.value = `备注最多 200 个字（当前 ${len} 字）`;
    return;
  }
  fieldError.value = '';
  loading.value = true;
  serverError.value = '';
  try {
    const updated = await remarkAdminOrder(props.order.id, { remark: value });
    emit('completed', updated);
    emit('close');
  } catch (err) {
    serverError.value = formatOrderActionError(err, 'order:ship');
    if (err && typeof (err as { status?: number }).status === 'number' && [0, 409].includes((err as { status: number }).status)) emit('refresh');
  } finally {
    loading.value = false;
  }
}
</script>

<template>
  <OrderModalShell
    :open="open"
    title="订单内部备注"
    :subtitle="order ? `${order.order_no} · 操作人 ${session.user?.name || ''}` : ''"
    confirm-text="保存备注"
    :loading="loading"
    :server-error="serverError"
    test-id="order-remark-modal"
    @close="emit('close')"
    @confirm="submit"
  >
    <div class="field">
      <label>内部备注内容 <span class="req">*</span> <span class="counter">{{ [...remark].length }} / 200</span></label>
      <textarea
        v-model="remark"
        class="input o-textarea"
        :class="{ 'is-error': fieldError }"
        rows="4"
        maxlength="260"
        placeholder="填写仅后台可见的内部处理备注，不通知用户"
        data-testid="remark-input"
      />
      <div v-if="fieldError" class="field-error" data-testid="remark-error">{{ fieldError }}</div>
      <div class="field-hint">最多 200 字，仅后台可见，不通知买家。保存后写入订单日志与 09 操作日志（含修改前后值），历史备注可在日志时间线查看。</div>
    </div>
  </OrderModalShell>
</template>
