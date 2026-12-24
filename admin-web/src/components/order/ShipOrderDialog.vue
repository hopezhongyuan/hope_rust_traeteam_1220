<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { shipAdminOrder, updateAdminShipment, type OrderDetail } from '../../api/orders';
import { formatCents } from '../../utils/format';
import { SHIPPING_COMPANIES, formatOrderActionError, isValidCompany, isValidTrackingNo, orderStatusLabel } from '../../utils/order';
import OrderModalShell from './OrderModalShell.vue';

const props = withDefaults(
  defineProps<{
    open: boolean;
    order: { id: number; order_no: string; pay_amount: number; status: string; shipment?: OrderDetail['shipment']; address?: OrderDetail['address']; user?: OrderDetail['user'] } | null;
    mode?: 'ship' | 'edit';
  }>(),
  { mode: 'ship' },
);

const emit = defineEmits<{ close: []; completed: [detail: OrderDetail]; refresh: [] }>();

const company = ref('顺丰速运');
const customCompany = ref('');
const trackingNo = ref('');
const reason = ref('');
const loading = ref(false);
const serverError = ref('');
const fieldErrors = ref<{ company?: string; tracking_no?: string }>({});

const effectiveCompany = computed(() => (company.value === '__custom' ? customCompany.value.trim() : company.value));

watch(
  [() => props.open, () => props.order?.id],
  () => {
    if (!props.open || !props.order) return;
    serverError.value = '';
    fieldErrors.value = {};
    reason.value = '';
    const current = props.order.shipment;
    if (props.mode === 'edit' && current) {
      if (SHIPPING_COMPANIES.includes(current.company)) {
        company.value = current.company;
        customCompany.value = '';
      } else {
        company.value = '__custom';
        customCompany.value = current.company;
      }
      trackingNo.value = current.tracking_no;
    } else {
      company.value = '顺丰速运';
      customCompany.value = '';
      trackingNo.value = '';
    }
  },
);

async function submit(): Promise<void> {
  if (!props.order || loading.value) return;
  const errors: { company?: string; tracking_no?: string } = {};
  if (!isValidCompany(effectiveCompany.value)) errors.company = '请选择或填写快递公司（不超过 32 字）';
  if (!isValidTrackingNo(trackingNo.value)) errors.tracking_no = '运单号仅支持字母与数字，长度 6–32 位';
  fieldErrors.value = errors;
  if (errors.company || errors.tracking_no) return;

  loading.value = true;
  serverError.value = '';
  try {
    const updated =
      props.mode === 'edit'
        ? await updateAdminShipment(props.order.id, {
            company: effectiveCompany.value,
            tracking_no: trackingNo.value.trim(),
            reason: reason.value.trim() || undefined,
          })
        : await shipAdminOrder(props.order.id, {
            company: effectiveCompany.value,
            tracking_no: trackingNo.value.trim(),
          });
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
    :title="mode === 'edit' ? '更正运单信息' : '订单发货'"
    :subtitle="order ? `${order.order_no} · 实付 ${formatCents(order.pay_amount)} · 当前 ${orderStatusLabel(order.status)}` : ''"
    :confirm-text="mode === 'edit' ? '保存更正' : '确认发货'"
    :loading="loading"
    :server-error="serverError"
    :test-id="mode === 'edit' ? 'shipment-edit-modal' : 'order-ship-modal'"
    @close="emit('close')"
    @confirm="submit"
  >
    <div class="notice">
      {{ mode === 'edit'
        ? '仅可在发货后 24 小时内更正一次，更正后不可再次修改，并记录订单日志。'
        : '发货后订单转待收货，10 天后自动确认收货；地址快照不可修改。' }}
    </div>
    <div class="field">
      <label>快递公司 <span class="req">*</span></label>
      <select v-model="company" class="select" :class="{ 'is-error': fieldErrors.company }" data-testid="ship-company">
        <option v-for="c in SHIPPING_COMPANIES" :key="c" :value="c">{{ c }}</option>
        <option value="__custom">其他快递公司（手动填写）</option>
      </select>
      <input
        v-if="company === '__custom'"
        v-model="customCompany"
        class="input"
        style="margin-top:8px"
        placeholder="输入快递公司名称"
        maxlength="32"
        data-testid="ship-company-custom"
      />
      <div v-if="fieldErrors.company" class="field-error" data-testid="ship-company-error">{{ fieldErrors.company }}</div>
    </div>
    <div class="field">
      <label>运单号 <span class="req">*</span></label>
      <input
        v-model="trackingNo"
        class="input"
        :class="{ 'is-error': fieldErrors.tracking_no }"
        placeholder="仅支持字母与数字，6–32 位"
        maxlength="32"
        data-testid="ship-tracking-no"
      />
      <div v-if="fieldErrors.tracking_no" class="field-error" data-testid="ship-tracking-error">{{ fieldErrors.tracking_no }}</div>
    </div>
    <div v-if="mode === 'edit'" class="field">
      <label>更正说明（写入订单日志）</label>
      <input v-model="reason" class="input" placeholder="选填，例如用户反馈原单号填写有误" maxlength="200" data-testid="ship-edit-reason" />
    </div>
    <div v-if="mode === 'ship'" class="field-hint">重复发货将被服务端拒绝（409 ALREADY_SHIPPED）；连点提交只会生效一次。</div>
  </OrderModalShell>
</template>
