<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import ShipOrderDialog from '../components/order/ShipOrderDialog.vue';
import CancelOrderDialog from '../components/order/CancelOrderDialog.vue';
import RemarkOrderDialog from '../components/order/RemarkOrderDialog.vue';
import { getAdminOrder, type OrderDetail } from '../api/orders';
import { showToast } from '../stores/toast';
import { navigate, navigateFull, route } from '../router';
import { formatCents, formatFullTime } from '../utils/format';
import {
  canAdminCancelOrder,
  canShipOrder,
  closeReasonLabel,
  formatBps,
  formatLogDetail,
  logActionLabel,
  logCategory,
  orderStatusChip,
  orderStatusDesc,
  orderStatusLabel,
  refundStatusChip,
  refundStatusLabel,
  afterSaleStatusChip,
  afterSaleStatusLabel,
  afterSaleTypeLabel,
  snapshotPhone,
  fullAddress,
  trackingDeadlineText,
} from '../utils/order';

const order = ref<OrderDetail | null>(null);
const loading = ref(true);
const loadError = ref('');
const loadStatus = ref(0);
const activeModal = ref<'ship' | 'edit' | 'cancel' | 'remark' | null>(null);

const fromPath = computed(() => {
  const from = String(route.query.from || '');
  return from.startsWith('/admin/order') || from.startsWith('/admin/after-sale') ? from : '/admin/order';
});

const sortedLogs = computed(() => {
  if (!order.value) return [];
  return [...order.value.logs].sort((a, b) => Date.parse(b.created_at) - Date.parse(a.created_at) || b.id - a.id);
});

const latestAfterSale = computed(() => order.value?.after_sales?.[0] || null);

onMounted(async () => {
  await loadDetail();
  const action = String(route.query.action || '');
  if (!order.value || !action) return;
  if ((action === 'ship' || action === 'edit' || action === 'cancel' || action === 'remark')) {
    activeModal.value = action;
  }
});

async function loadDetail(silent = false): Promise<void> {
  const id = String(route.query.id || '');
  if (!id) {
    loading.value = false;
    loadStatus.value = 400;
    loadError.value = '缺少订单 ID 参数';
    return;
  }
  if (!silent || !order.value) loading.value = true;
  loadError.value = '';
  loadStatus.value = 0;
  try {
    order.value = await getAdminOrder(id);
  } catch (err) {
    loadError.value = err instanceof Error ? err.message : '订单详情加载失败';
    loadStatus.value = typeof (err as { status?: number })?.status === 'number' ? (err as { status: number }).status : 0;
  } finally {
    loading.value = false;
  }
}

function goBack(): void {
  navigateFull(fromPath.value);
}

function onUpdated(detail: OrderDetail, toastText: string): void {
  order.value = detail;
  showToast(toastText);
  void loadDetail(true);
}

function openModal(name: 'ship' | 'edit' | 'cancel' | 'remark'): void {
  if (!order.value) return;
  activeModal.value = name;
}
</script>

<template>
  <section class="page" data-testid="order-detail-page">
    <div class="back-link" data-testid="order-back-btn" @click="goBack">
      <Icon name="back" :size="13" />返回{{ fromPath.startsWith('/admin/after-sale') ? '上一页' : '订单列表' }}
    </div>

    <div v-if="loading" class="card" style="margin-top:10px">
      <div class="card-body" data-testid="order-detail-loading">
        <div class="skeleton skeleton-bar" style="width:42%;height:26px;margin-bottom:16px"></div>
        <div class="skeleton skeleton-bar" style="width:88%;height:64px;margin-bottom:14px"></div>
        <div class="skeleton skeleton-bar" style="width:96%;height:160px"></div>
      </div>
    </div>

    <div v-else-if="loadError || !order" class="card" style="margin-top:10px">
      <div class="card-body">
        <div class="empty-state" data-testid="order-detail-error">
          <div class="empty-icon" style="background:var(--red-soft);color:var(--red)"><Icon name="alert" :size="26" /></div>
          <div class="empty-title">{{ loadStatus === 404 ? '订单不存在或已被移除' : '订单详情加载失败' }}</div>
          <div class="empty-desc">{{ loadError }}</div>
          <div style="display:flex;gap:10px">
            <button v-if="loadStatus !== 404" type="button" class="btn btn-primary" data-testid="order-detail-retry" @click="loadDetail()">重试</button>
            <button type="button" class="btn btn-secondary" @click="goBack">返回列表</button>
          </div>
        </div>
      </div>
    </div>

    <template v-else>
      <div class="o-detail-head">
        <div>
          <h2 class="page-title">订单详情</h2>
          <div class="o-doc-meta num">
            <span>订单号 <b>{{ order.order_no }}</b></span>
            <span>下单 {{ formatFullTime(order.created_at) }}</span>
            <span v-if="order.paid_at">支付 {{ formatFullTime(order.paid_at) }}</span>
          </div>
        </div>
        <div class="page-actions">
          <button type="button" class="btn btn-secondary" data-testid="open-remark-btn" @click="openModal('remark')">内部备注</button>
          <button v-if="canShipOrder(order.status)" type="button" class="btn btn-primary" data-testid="open-ship-btn" @click="openModal('ship')">
            <Icon name="box" :size="14" />发货
          </button>
          <button
            v-if="order.shipment"
            type="button"
            class="btn btn-secondary"
            data-testid="open-shipment-edit-btn"
            @click="openModal('edit')"
          >
            更正运单
          </button>
          <button
            v-if="canAdminCancelOrder(order.status)"
            type="button"
            class="btn btn-danger"
            data-testid="open-cancel-btn"
            @click="openModal('cancel')"
          >
            取消订单
          </button>
          <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="order-detail-refresh" @click="loadDetail()">
            <Icon name="refresh" :size="13" />刷新
          </button>
        </div>
      </div>

      <div class="o-status-hero">
        <div>
          <div class="o-hero-title" data-testid="order-detail-status">{{ orderStatusLabel(order.status) }}</div>
          <div class="o-hero-sub">{{ orderStatusDesc(order.status) }}<span v-if="order.close_reason">（{{ closeReasonLabel(order.close_reason) }}）</span></div>
        </div>
        <div style="display:flex;align-items:center;gap:8px">
          <span class="chip" :class="orderStatusChip(order.status)">实付 {{ formatCents(order.pay_amount) }}</span>
          <span v-if="latestAfterSale" class="tag">有售后记录</span>
        </div>
      </div>

      <div class="o-detail-grid">
        <div class="o-col-main">
          <div class="card">
            <div class="card-head">
              <div class="card-title">商品明细 <span class="card-sub">下单时快照，不随商品改价变化</span></div>
            </div>
            <div class="tbl-wrap">
              <table class="tbl">
                <thead>
                  <tr>
                    <th>商品 / SKU</th>
                    <th class="th-right" style="width:96px">单价</th>
                    <th class="th-right" style="width:64px">数量</th>
                    <th class="th-right" style="width:106px">小计 / 实付</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-for="item in order.items" :key="item.id" data-testid="order-detail-item">
                    <td>
                      <div style="display:flex;align-items:center;gap:10px">
                        <div class="thumb">
                          <img v-if="item.image_url" :src="item.image_url" alt="" />
                          <span v-else>1:1</span>
                        </div>
                        <div style="min-width:0">
                          <div class="cell-name" style="font-size:13px">{{ item.product_name }}</div>
                          <div class="cell-sub">{{ item.sku_spec }}<span v-if="item.sku_code"> · {{ item.sku_code }}</span> · SKU {{ item.sku_id }}</div>
                          <div v-if="item.refunded_qty > 0" class="cell-sub num">已退 {{ item.refunded_qty }} 件 / {{ formatCents(item.refunded_amount) }}</div>
                        </div>
                      </div>
                    </td>
                    <td class="td-right num">{{ formatCents(item.unit_price) }}</td>
                    <td class="td-right num">{{ item.qty }}</td>
                    <td class="td-right">
                      <div class="num"><b>{{ formatCents(item.item_amount) }}</b></div>
                      <div v-if="item.paid_amount !== item.item_amount" class="cell-sub num">实付 {{ formatCents(item.paid_amount) }}</div>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
            <div class="o-money-panel">
              <div class="o-money-row"><span>商品金额</span><span class="num">{{ formatCents(order.item_amount) }}</span></div>
              <div class="o-money-row"><span>会员折扣</span><span class="num">−{{ formatCents(order.member_discount_amount) }}</span></div>
              <div class="o-money-row"><span>优惠券抵扣<span v-if="order.coupon_instance_id" class="muted">（券实例 #{{ order.coupon_instance_id }}）</span></span><span class="num">−{{ formatCents(order.coupon_discount_amount) }}</span></div>
              <div class="o-money-row"><span>运费（全场包邮）</span><span class="num">{{ formatCents(order.shipping_fee) }}</span></div>
              <div class="o-money-row total"><span>实付金额</span><b class="num" data-testid="detail-pay-amount">{{ formatCents(order.pay_amount) }}</b></div>
              <div v-if="order.refunded_amount > 0" class="o-money-row"><span>累计已退款</span><span class="num" style="color:var(--red)">{{ formatCents(order.refunded_amount) }}</span></div>
            </div>
          </div>

          <div class="card">
            <div class="card-head"><div class="card-title">支付与退款 <span class="card-sub">微信 JSAPI · 原路退回</span></div></div>
            <div class="card-body">
              <div class="kv-grid">
                <div class="kv"><div class="kv-label">支付方式</div><div class="kv-value">微信 JSAPI</div></div>
                <div class="kv"><div class="kv-label">支付状态</div><div class="kv-value">{{ order.payment ? '已支付' : order.status === 'pending_pay' ? '待支付' : '未发生有效支付' }}</div></div>
                <div class="kv"><div class="kv-label">微信交易号</div><div class="kv-value mono num">{{ order.payment?.transaction_id || '—' }}</div></div>
                <div class="kv"><div class="kv-label">支付时间</div><div class="kv-value num">{{ formatFullTime(order.paid_at || order.payment?.paid_at) }}</div></div>
              </div>
              <div v-if="order.refunds.length" class="o-refund-list" data-testid="order-refunds">
                <div v-for="r in order.refunds" :key="r.id" class="o-refund-item">
                  <div>
                    <div class="cell-name num">{{ r.refund_no }} · {{ formatCents(r.amount) }}</div>
                    <div class="cell-sub num">幂等键 {{ r.idempotency_key }} · {{ formatFullTime(r.refunded_at || r.created_at) }}</div>
                    <div v-if="r.fail_reason" class="cell-error">{{ r.fail_reason }}</div>
                  </div>
                  <span class="chip" :class="refundStatusChip(r.status)">{{ refundStatusLabel(r.status) }}</span>
                </div>
              </div>
            </div>
          </div>

          <div class="card">
            <div class="card-head">
              <div class="card-title">支付 / 发货 / 退款 / 售后时间线 <span class="card-sub">订单日志只追加</span></div>
            </div>
            <div class="card-body">
              <div v-if="!sortedLogs.length" class="hint">暂无日志</div>
              <div v-else class="o-timeline" data-testid="order-log-timeline">
                <div v-for="log in sortedLogs" :key="log.id" class="o-tl-item" :data-action="log.action">
                  <div class="o-tl-dot"></div>
                  <div style="flex:1;min-width:0">
                    <div class="o-tl-title">
                      <span class="tag">{{ logCategory(log) }}</span>
                      <b>{{ logActionLabel(log.action) }}</b>
                      <span v-if="log.from_status && log.to_status && log.from_status !== log.to_status" class="hint">
                        {{ orderStatusLabel(log.from_status) }} → {{ orderStatusLabel(log.to_status) }}
                      </span>
                    </div>
                    <div class="o-tl-desc">
                      {{ formatFullTime(log.created_at) }} · {{ log.operator_name }}（{{ log.operator_type === 'admin' ? '后台' : log.operator_type === 'user' ? '买家' : '系统' }}）
                      <span v-if="formatLogDetail(log.detail)"> · {{ formatLogDetail(log.detail) }}</span>
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>

        <div class="o-col-side">
          <div class="card">
            <div class="card-head"><div class="card-title">收货地址快照</div><span class="chip chip-gray">脱敏</span></div>
            <div class="card-body">
              <div class="o-receiver" data-testid="detail-receiver">{{ order.address?.receiver || '—' }} · <span class="num">{{ snapshotPhone(order.address) }}</span></div>
              <div class="o-addr-text" data-testid="detail-address">{{ fullAddress(order.address) }}</div>
              <div class="hint" style="margin-top:10px">下单时地址快照；已发货订单不可修改地址，后台修改地址簿不影响本单。</div>
            </div>
          </div>

          <div v-if="order.shipment" class="card">
            <div class="card-head">
              <div class="card-title">物流信息</div>
              <button type="button" class="btn-link" @click="openModal('edit')">更正</button>
            </div>
            <div class="card-body">
              <div class="kv-value" style="font-size:15px;font-weight:600" data-testid="detail-shipment">{{ order.shipment.company }} · {{ order.shipment.tracking_no }}</div>
              <div v-if="order.shipment.original_tracking_no" class="hint" style="margin-top:6px">原运单号：{{ order.shipment.original_tracking_no }}</div>
              <div class="hint" style="margin-top:6px">{{ trackingDeadlineText(order.shipment) }}</div>
            </div>
          </div>

          <div class="card">
            <div class="card-head">
              <div class="card-title">内部与买家备注</div>
              <button type="button" class="btn-link" data-testid="side-remark-btn" @click="openModal('remark')">编辑</button>
            </div>
            <div class="card-body">
              <div class="kv-label">内部备注（仅后台可见）</div>
              <div class="o-remark-box" data-testid="detail-internal-remark">{{ order.remark || '暂无内部备注' }}</div>
              <div class="kv-label" style="margin-top:12px">买家下单备注</div>
              <div class="kv-value">{{ order.buyer_note || '—' }}</div>
            </div>
          </div>

          <div class="card">
            <div class="card-head"><div class="card-title">订单与分销快照</div></div>
            <div class="card-body kv-grid">
              <div class="kv"><div class="kv-label">下单用户</div><div class="kv-value">{{ order.user?.nickname || `用户 ${order.user_id}` }}</div></div>
              <div class="kv"><div class="kv-label">用户编号</div><div class="kv-value num">{{ order.user?.user_no || '—' }}</div></div>
              <div class="kv"><div class="kv-label">用户手机号（脱敏）</div><div class="kv-value num">{{ order.user?.phone_masked || '—' }}</div></div>
              <div class="kv"><div class="kv-label">分销员 ID</div><div class="kv-value num">{{ order.distributor_id ?? '无分销归属' }}</div></div>
              <div class="kv"><div class="kv-label">一级佣金快照</div><div class="kv-value num">{{ formatBps(order.l1_bps) }} · {{ formatCents(order.l1_amount) }}</div></div>
              <div class="kv"><div class="kv-label">二级佣金快照</div><div class="kv-value num">{{ formatBps(order.l2_bps) }} · {{ formatCents(order.l2_amount) }}</div></div>
              <div class="kv"><div class="kv-label">支付返还积分</div><div class="kv-value num">{{ order.point_awarded }}</div></div>
              <div class="kv"><div class="kv-label">售后窗口截止</div><div class="kv-value num">{{ order.after_sale_deadline ? formatFullTime(order.after_sale_deadline) : '—' }}</div></div>
            </div>
            <div class="card-body" style="padding-top:0">
              <div class="hint">关键节点：发货 {{ formatFullTime(order.shipped_at) }} · 完成 {{ formatFullTime(order.completed_at) }} · 取消 {{ formatFullTime(order.cancelled_at) }}</div>
            </div>
          </div>

          <div v-if="order.after_sales.length" class="card" data-testid="order-after-sales-card">
            <div class="card-head"><div class="card-title">售后记录</div></div>
            <div class="card-body">
              <div v-for="as in order.after_sales" :key="as.id" class="o-as-mini">
                <div>
                  <div class="cell-name num">{{ as.after_sale_no }}</div>
                  <div class="cell-sub">{{ afterSaleTypeLabel(as.type) }} · {{ formatCents(as.amount) }} · {{ formatFullTime(as.created_at) }}</div>
                  <div v-if="as.reject_reason" class="cell-sub" style="color:var(--red)">拒绝理由：{{ as.reject_reason }}</div>
                </div>
                <div style="display:flex;flex-direction:column;align-items:flex-end;gap:6px">
                  <span class="chip" :class="afterSaleStatusChip(as.status)">{{ afterSaleStatusLabel(as.status) }}</span>
                  <button
                    type="button"
                    class="btn-link"
                    :data-testid="`open-after-sale-${as.id}`"
                    @click="navigate('/admin/after-sale/detail', { id: as.id, from: `/admin/order/detail?id=${order.id}` })"
                  >
                    处理售后
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <ShipOrderDialog :open="activeModal === 'ship'" mode="ship" :order="order" @close="activeModal = null" @refresh="loadDetail(true)" @completed="(d) => onUpdated(d, '发货成功，订单已转待收货')" />
      <ShipOrderDialog :open="activeModal === 'edit'" mode="edit" :order="order" @close="activeModal = null" @refresh="loadDetail(true)" @completed="(d) => onUpdated(d, '运单信息已更正并写入日志')" />
      <CancelOrderDialog :open="activeModal === 'cancel'" :order="order" @close="activeModal = null" @refresh="loadDetail(true)" @completed="(d) => onUpdated(d, d.status === 'cancelled' ? '订单已取消' : '操作完成')" />
      <RemarkOrderDialog :open="activeModal === 'remark'" :order="order" @close="activeModal = null" @refresh="loadDetail(true)" @completed="(d) => onUpdated(d, '内部备注已保存')" />
    </template>
  </section>
</template>
