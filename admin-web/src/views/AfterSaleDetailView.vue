<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import ReviewRefundDialog from '../components/order/ReviewRefundDialog.vue';
import RejectAfterSaleDialog from '../components/order/RejectAfterSaleDialog.vue';
import { getAdminAfterSale, type AfterSaleDetail } from '../api/orders';
import { showToast } from '../stores/toast';
import { navigate, navigateFull, route } from '../router';
import { formatCents, formatFullTime } from '../utils/format';
import {
  afterSaleStatusChip,
  afterSaleStatusLabel,
  afterSaleTypeLabel,
  buildAfterSaleTimeline,
  orderStatusLabel,
  refundStatusChip,
  refundStatusLabel,
} from '../utils/order';

const detail = ref<AfterSaleDetail | null>(null);
const loading = ref(true);
const loadError = ref('');
const loadStatus = ref(0);
const modal = ref<'review' | 'reject' | null>(null);

const fromPath = computed(() => {
  const from = String(route.query.from || '');
  return from.startsWith('/admin/order') || from.startsWith('/admin/after-sale') ? from : '/admin/after-sale';
});

const timeline = computed(() => (detail.value ? buildAfterSaleTimeline(detail.value) : []));
const canReview = computed(() => detail.value?.status === 'pending');
const canConfirmReturn = computed(() => {
  const d = detail.value;
  return Boolean(d && d.type === 'return_refund' && (d.status === 'returning' || d.status === 'approved') && !d.refund);
});
const canReject = computed(() => {
  const d = detail.value;
  return Boolean(d && ['pending', 'approved', 'returning'].includes(d.status) && !d.refund);
});
const slaOver48 = computed(() => {
  const d = detail.value;
  if (!d || d.status !== 'pending') return false;
  return Date.now() - Date.parse(d.created_at) > 48 * 3600 * 1000;
});

onMounted(async () => {
  await loadDetail();
  const action = String(route.query.action || '');
  if (detail.value && (action === 'approve' || action === 'refund')) modal.value = 'review';
  if (detail.value && action === 'reject') modal.value = 'reject';
});

async function loadDetail(silent = false): Promise<void> {
  const id = String(route.query.id || '');
  if (!id) {
    loading.value = false;
    loadStatus.value = 400;
    loadError.value = '缺少售后单 ID 参数';
    return;
  }
  if (!silent || !detail.value) loading.value = true;
  loadError.value = '';
  loadStatus.value = 0;
  try {
    detail.value = await getAdminAfterSale(id);
  } catch (err) {
    loadError.value = err instanceof Error ? err.message : '售后详情加载失败';
    loadStatus.value = typeof (err as { status?: number })?.status === 'number' ? (err as { status: number }).status : 0;
  } finally {
    loading.value = false;
  }
}

function goBack(): void {
  navigateFull(fromPath.value);
}

function onUpdated(d: AfterSaleDetail, text: string): void {
  detail.value = d;
  showToast(text);
  void loadDetail(true);
}
</script>

<template>
  <section class="page" data-testid="after-sale-detail-page">
    <div class="back-link" data-testid="as-back-btn" @click="goBack">
      <Icon name="back" :size="13" />返回{{ fromPath.startsWith('/admin/order/detail') ? '订单详情' : '售后列表' }}
    </div>

    <div v-if="loading" class="card" style="margin-top:10px">
      <div class="card-body" data-testid="as-detail-loading">
        <div class="skeleton skeleton-bar" style="width:40%;height:26px;margin-bottom:16px"></div>
        <div class="skeleton skeleton-bar" style="width:92%;height:180px"></div>
      </div>
    </div>

    <div v-else-if="loadError || !detail" class="card" style="margin-top:10px">
      <div class="card-body">
        <div class="empty-state" data-testid="as-detail-error">
          <div class="empty-icon" style="background:var(--red-soft);color:var(--red)"><Icon name="alert" :size="26" /></div>
          <div class="empty-title">{{ loadStatus === 404 ? '售后单不存在' : '售后详情加载失败' }}</div>
          <div class="empty-desc">{{ loadError }}</div>
          <div style="display:flex;gap:10px">
            <button v-if="loadStatus !== 404" type="button" class="btn btn-primary" data-testid="as-detail-retry" @click="loadDetail()">重试</button>
            <button type="button" class="btn btn-secondary" @click="goBack">返回列表</button>
          </div>
        </div>
      </div>
    </div>

    <template v-else>
      <div class="o-detail-head">
        <div>
          <h2 class="page-title">售后详情</h2>
          <div class="o-doc-meta num">
            <span>售后单 <b>{{ detail.after_sale_no }}</b></span>
            <span>订单号 <b>{{ detail.order_no }}</b></span>
            <span>申请 {{ formatFullTime(detail.created_at) }}</span>
          </div>
        </div>
        <div class="page-actions">
          <button v-if="canReject" type="button" class="btn btn-danger" data-testid="open-as-reject-btn" @click="modal = 'reject'">拒绝申请</button>
          <button v-if="canConfirmReturn" type="button" class="btn btn-primary" data-testid="open-confirm-return-btn" @click="modal = 'review'">确认收到退货</button>
          <button v-if="canReview" type="button" class="btn btn-primary" data-testid="open-as-approve-btn" @click="modal = 'review'">
            {{ detail.type === 'refund_only' ? '同意并退款' : '同意退货退款' }}
          </button>
          <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="as-detail-refresh" @click="loadDetail()">刷新</button>
        </div>
      </div>

      <div class="o-status-hero">
        <div>
          <div class="o-hero-title" data-testid="as-detail-status">{{ afterSaleStatusLabel(detail.status) }}</div>
          <div class="o-hero-sub">
            买家申请{{ afterSaleTypeLabel(detail.type) }} {{ formatCents(detail.amount) }} ·
            <span v-if="detail.status === 'pending'">需在 48 小时内处理{{ slaOver48 ? '（已超过 48 小时，定时任务已提醒负责人，不会自动审核）' : '' }}</span>
            <span v-else-if="detail.status === 'returning'">等待收到退货后确认并退款</span>
            <span v-else>退款原路退回微信支付，1–3 个工作日到账</span>
          </div>
        </div>
        <div style="display:flex;gap:8px">
          <span class="chip" :class="afterSaleStatusChip(detail.status)">{{ afterSaleStatusLabel(detail.status) }}</span>
          <span class="chip chip-blue">{{ afterSaleTypeLabel(detail.type) }}</span>
        </div>
      </div>

      <div class="o-detail-grid">
        <div class="o-col-main">
          <div class="card">
            <div class="card-head"><div class="card-title">申请信息 <span class="card-sub">按订单明细行与数量分摊退款</span></div></div>
            <div class="tbl-wrap">
              <table class="tbl">
                <thead>
                  <tr>
                    <th>售后商品快照</th>
                    <th class="th-right" style="width:90px">退货数量</th>
                    <th class="th-right" style="width:120px">行实付</th>
                    <th class="th-right" style="width:120px">本次退款</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="item in detail.items" :key="item.id" data-testid="as-item-row">
                    <td>
                      <div class="cell-name" style="font-size:13px">{{ item.product_name }}</div>
                      <div class="cell-sub">{{ item.sku_spec }} · SKU {{ item.sku_id }} · 单价 {{ formatCents(item.unit_price) }}</div>
                    </td>
                    <td class="td-right num">{{ item.qty }}</td>
                    <td class="td-right num">{{ formatCents(item.item_paid_amount) }}</td>
                    <td class="td-right num"><b>{{ formatCents(item.refund_amount) }}</b></td>
                  </tr>
                </tbody>
              </table>
            </div>
            <div class="card-body kv-grid">
              <div class="kv"><div class="kv-label">售后类型</div><div class="kv-value">{{ afterSaleTypeLabel(detail.type) }}</div></div>
              <div class="kv"><div class="kv-label">申请原因</div><div class="kv-value" data-testid="as-reason">{{ detail.reason }}</div></div>
              <div class="kv" style="grid-column:1 / -1"><div class="kv-label">问题说明</div><div class="kv-value" style="white-space:normal;line-height:1.6">{{ detail.description || '无补充说明' }}</div></div>
              <div class="kv" style="grid-column:1 / -1">
                <div class="kv-label">售后凭证（选填，最多 3 张，共 {{ detail.evidence_urls.length }} 张）</div>
                <div v-if="detail.evidence_urls.length" class="o-evidence-list" data-testid="as-evidence-list">
                  <a v-for="(url, idx) in detail.evidence_urls" :key="url" :href="url" target="_blank" rel="noopener" class="o-evidence-card">
                    <img :src="url" alt="" />
                    <span>凭证 {{ idx + 1 }}</span>
                  </a>
                </div>
                <div v-else class="kv-value muted">未上传凭证</div>
              </div>
            </div>
          </div>

          <div class="card">
            <div class="card-head"><div class="card-title">处理记录 <span class="card-sub">售后状态与退款节点</span></div></div>
            <div class="card-body">
              <div class="o-timeline" data-testid="as-timeline">
                <div v-for="t in timeline" :key="t.key" class="o-tl-item" :data-tl-key="t.key">
                  <div class="o-tl-dot" :class="`is-${t.tone}`"></div>
                  <div style="flex:1;min-width:0">
                    <div class="o-tl-title"><b>{{ t.title }}</b></div>
                    <div class="o-tl-desc">{{ formatFullTime(t.time) }} · {{ t.desc }}</div>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>

        <div class="o-col-side">
          <div class="card">
            <div class="card-head">
              <div class="card-title">关联订单</div>
              <button type="button" class="btn-link" data-testid="goto-order-btn" @click="navigate('/admin/order/detail', { id: detail.order_id, from: `/admin/after-sale/detail?id=${detail.id}` })">查看订单</button>
            </div>
            <div class="card-body kv-grid">
              <div class="kv" style="grid-column:1 / -1"><div class="kv-label">订单号</div><div class="kv-value mono num">{{ detail.order_no }}</div></div>
              <div class="kv"><div class="kv-label">订单状态</div><div class="kv-value">{{ orderStatusLabel(detail.order_status) }}</div></div>
              <div class="kv"><div class="kv-label">订单实付</div><div class="kv-value num">{{ formatCents(detail.order_pay_amount) }}</div></div>
              <div class="kv"><div class="kv-label">累计已退款</div><div class="kv-value num">{{ formatCents(detail.order_refunded_amount) }}</div></div>
              <div class="kv"><div class="kv-label">售后窗口截止</div><div class="kv-value num">{{ detail.after_sale_deadline ? formatFullTime(detail.after_sale_deadline) : '—' }}</div></div>
            </div>
          </div>

          <div class="card">
            <div class="card-head"><div class="card-title">退款去向与幂等</div></div>
            <div class="card-body">
              <div class="kv-label">退款方式</div>
              <div class="kv-value">微信原路退回 · 预计 1–3 个工作日到账</div>
              <div class="kv-label" style="margin-top:12px">幂等键</div>
              <div class="kv-value mono num">refund:{{ detail.after_sale_no }}</div>
              <template v-if="detail.refund">
                <div class="kv-label" style="margin-top:12px">退款单</div>
                <div class="kv-value num" data-testid="as-refund-no">{{ detail.refund.refund_no }} · {{ formatCents(detail.refund.amount) }}</div>
                <div style="margin-top:8px"><span class="chip" :class="refundStatusChip(detail.refund.status)">{{ refundStatusLabel(detail.refund.status) }}</span></div>
                <div v-if="detail.refund.fail_reason" class="cell-error" style="margin-top:6px">{{ detail.refund.fail_reason }}</div>
              </template>
            </div>
          </div>

          <div class="card">
            <div class="card-head"><div class="card-title">申请人与售后单信息</div></div>
            <div class="card-body kv-grid">
              <div class="kv"><div class="kv-label">买家</div><div class="kv-value">{{ detail.user?.nickname || `用户 ${detail.user_id}` }}</div></div>
              <div class="kv"><div class="kv-label">用户编号</div><div class="kv-value num">{{ detail.user?.user_no || '—' }}</div></div>
              <div class="kv" style="grid-column:1 / -1"><div class="kv-label">买家手机号（脱敏）</div><div class="kv-value num">{{ detail.user?.phone_masked || '—' }}</div></div>
            </div>
            <div v-if="detail.reject_reason" class="card-body" style="padding-top:0">
              <div class="reason-box" data-testid="as-reject-reason">拒绝理由：{{ detail.reject_reason }}</div>
            </div>
          </div>
        </div>
      </div>

      <ReviewRefundDialog
        :open="modal === 'review'"
        :mode="canConfirmReturn ? 'confirm-return' : 'approve'"
        :detail="detail"
        @close="modal = null"
        @refresh="loadDetail(true)"
        @completed="(d) => onUpdated(d, d.status === 'completed' ? '退款成功，售后已完成' : '已同意，等待退货确认')"
      />
      <RejectAfterSaleDialog
        :open="modal === 'reject'"
        :detail="detail"
        @close="modal = null"
        @refresh="loadDetail(true)"
        @completed="(d) => onUpdated(d, '已拒绝该售后申请')"
      />
    </template>
  </section>
</template>
