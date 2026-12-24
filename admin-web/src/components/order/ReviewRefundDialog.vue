<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { approveAdminAfterSale, confirmReturnAdminAfterSale, type AfterSaleDetail } from '../../api/orders';
import { formatCents } from '../../utils/format';
import { afterSaleTypeLabel, formatOrderActionError } from '../../utils/order';
import OrderModalShell from './OrderModalShell.vue';

const props = withDefaults(
  defineProps<{
    open: boolean;
    mode: 'approve' | 'confirm-return';
    detail: AfterSaleDetail | null;
  }>(),
  { detail: null },
);

const emit = defineEmits<{ close: []; completed: [detail: AfterSaleDetail]; refresh: [] }>();

const loading = ref(false);
const serverError = ref('');

const isReturnConfirm = computed(() => props.mode === 'confirm-return');
const isRefundOnly = computed(() => props.detail?.type === 'refund_only');

watch(
  () => props.open,
  (open) => {
    if (open) serverError.value = '';
  },
);

async function submit(): Promise<void> {
  if (!props.detail || loading.value) return;
  loading.value = true;
  serverError.value = '';
  try {
    const updated = isReturnConfirm.value
      ? await confirmReturnAdminAfterSale(props.detail.id)
      : await approveAdminAfterSale(props.detail.id);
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
    :title="isReturnConfirm ? '确认收到退货并退款' : '退款审核 · 同意申请'"
    :subtitle="detail ? `${detail.after_sale_no} · ${afterSaleTypeLabel(detail.type)} · 申请 ${formatCents(detail.amount)}` : ''"
    :confirm-text="isReturnConfirm ? '确认退货并发起退款' : isRefundOnly ? '同意并发起退款' : '同意并进入退货流程'"
    :loading="loading"
    :server-error="serverError"
    test-id="refund-review-modal"
    @close="emit('close')"
    @confirm="submit"
  >
    <template v-if="detail">
      <div class="o-summary-grid">
        <div><span>订单实付</span><b class="num">{{ formatCents(detail.order_pay_amount) }}</b></div>
        <div><span>订单已退</span><b class="num">{{ formatCents(detail.order_refunded_amount) }}</b></div>
        <div><span>本次退款金额</span><b class="num o-money-strong">{{ formatCents(detail.amount) }}</b></div>
      </div>
      <div class="field">
        <label>退款金额（按申请明细行分摊快照）</label>
        <div class="readonly-line num" data-testid="review-refund-amount">{{ formatCents(detail.amount) }} · 原路退回微信支付</div>
        <div class="field-hint">
          退款金额不得超过所选明细行可退金额，申请阶段已完成服务端校验（超限返回 409 REFUND_EXCEEDS_PAID）。审核接口按售后单快照金额执行，不支持审核时改额。
        </div>
      </div>
      <div class="notice">
        <span v-if="isReturnConfirm">确认已收到退货后立即发起原路退款；并发确认只有一笔进入退款（另一笔返回 409 AFTER_SALE_ALREADY_PROCESSED）。</span>
        <span v-else-if="isRefundOnly">同意后立即按 {{ formatCents(detail.amount) }} 发起微信原路退款；并发审核只有一笔成功，重复点击幂等不重复退款。</span>
        <span v-else>同意后进入退货流程，等待买家寄回商品；需点击「确认收到退货」后才会发起原路退款。</span>
      </div>
      <div class="field-hint num">幂等键：refund:{{ detail.after_sale_no }} · 退款 1–3 个工作日到账，失败转人工不自动重试</div>
    </template>
  </OrderModalShell>
</template>
