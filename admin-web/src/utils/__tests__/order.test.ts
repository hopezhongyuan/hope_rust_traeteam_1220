import { describe, expect, it } from 'vitest';
import type { AfterSaleDetail, OrderLogView } from '../../api/orders';
import { ApiClientError } from '../../api/client';
import {
  afterSaleStatusLabel,
  afterSaleTypeLabel,
  buildAfterSaleTimeline,
  canAdminCancelOrder,
  canEditShipment,
  canShipOrder,
  closeReasonLabel,
  defaultRecentRange,
  formatBps,
  formatLogDetail,
  formatOrderActionError,
  isValidTrackingNo,
  logCategory,
  maskPhone,
  orderStatusChip,
  orderStatusLabel,
  snapshotPhone,
  trackingDeadlineText,
} from '../order';

function makeAs(overrides: Partial<AfterSaleDetail> = {}): AfterSaleDetail {
  return {
    id: 9,
    after_sale_no: 'AS20261225000009',
    order_id: 3,
    user_id: 11,
    order_no: 'HP2026122500000003',
    type: 'refund_only',
    reason: '商品与描述不符',
    description: '',
    amount: 9900,
    status: 'pending',
    reject_reason: null,
    evidence_urls: [],
    item_count: 1,
    items: [],
    refund: null,
    order_status: 'completed',
    order_pay_amount: 9900,
    order_refunded_amount: 0,
    after_sale_deadline: null,
    approved_at: null,
    completed_at: null,
    created_at: '2026-12-25T02:00:00Z',
    updated_at: '2026-12-25T02:00:00Z',
    ...overrides,
  };
}

describe('03 后台订单展示与校验工具', () => {
  it('订单与售后状态文案/颜色映射符合规范', () => {
    expect(orderStatusLabel('pending_pay')).toBe('待支付');
    expect(orderStatusChip('pending_pay')).toBe('chip-amber');
    expect(orderStatusLabel('paid')).toBe('待发货');
    expect(orderStatusLabel('shipped')).toBe('待收货');
    expect(orderStatusChip('shipped')).toBe('chip-blue');
    expect(orderStatusLabel('completed')).toBe('已完成');
    expect(orderStatusChip('refunded')).toBe('chip-red');
    expect(orderStatusLabel('cancelled')).toBe('已取消');
    expect(afterSaleStatusLabel('returning')).toBe('退货中');
    expect(afterSaleTypeLabel('refund_only')).toBe('仅退款');
    expect(afterSaleTypeLabel('return_refund')).toBe('退货退款');
    expect(closeReasonLabel('timeout')).toContain('超时');
    expect(formatBps(1000)).toBe('10.00%');
    expect(formatBps(500)).toBe('5.00%');
  });

  it('后台地址手机号始终脱敏，不泄露完整 11 位号码', () => {
    expect(maskPhone('13866218842')).toBe('138****8842');
    expect(snapshotPhone({ receiver: '林小满', phone: '13866218842', phone_masked: '138****8842', province: '浙江省', city: '杭州市', district: '西湖区', detail: '文三路90号' })).toBe('138****8842');
  });

  it('运单号格式、状态可操作性与 24 小时一次更正限制', () => {
    expect(isValidTrackingNo('SF1234567890')).toBe(true);
    expect(isValidTrackingNo('abc123')).toBe(true);
    expect(isValidTrackingNo('12345')).toBe(false);
    expect(isValidTrackingNo('SF1234-999')).toBe(false);
    expect(isValidTrackingNo('A'.repeat(33))).toBe(false);
    expect(canShipOrder('paid')).toBe(true);
    expect(canShipOrder('pending_pay')).toBe(false);
    expect(canAdminCancelOrder('pending_pay')).toBe(true);
    expect(canAdminCancelOrder('paid')).toBe(true);
    expect(canAdminCancelOrder('shipped')).toBe(false);

    const recent = {
      id: 1, company: '顺丰速运', tracking_no: 'SF1234567890', original_tracking_no: null,
      tracking_change_count: 0, shipped_by: 1,
      shipped_at: new Date(Date.now() - 3600_000).toISOString(), updated_at: new Date().toISOString(),
    };
    expect(canEditShipment(recent, 'shipped')).toBe(true);
    expect(canEditShipment({ ...recent, tracking_change_count: 1 }, 'shipped')).toBe(false);
    expect(trackingDeadlineText({ ...recent, tracking_change_count: 1 })).toContain('已达上限');
    const old = { ...recent, shipped_at: new Date(Date.now() - 25 * 3600_000).toISOString() };
    expect(canEditShipment(old, 'shipped')).toBe(false);
    expect(trackingDeadlineText(old)).toContain('24 小时');
  });

  it('日志分类与 JSON detail 摘要可解析并展示金额/运单/原因', () => {
    const log: OrderLogView = {
      id: 1, action: 'cancel', from_status: 'paid', to_status: 'cancelled', operator_type: 'admin',
      operator_id: 1, operator_name: '系统超管',
      detail: JSON.stringify({ reason: '库存不足', refund_no: 'RF20261225000001', refund_amount: 19800, release_required: false }),
      created_at: '2026-12-25T02:00:00Z',
    };
    expect(logCategory(log)).toBe('退款');
    const text = formatLogDetail(log.detail);
    expect(text).toContain('RF20261225000001');
    expect(text).toContain('198.00');
    expect(text).toContain('不调用');
    expect(logCategory({ ...log, action: 'after_sale_apply' })).toBe('售后');
    expect(logCategory({ ...log, action: 'tracking_update' })).toBe('发货');
  });

  it('售后处理时间线覆盖待处理、拒绝、退货退款与退款成功节点', () => {
    expect(buildAfterSaleTimeline(makeAs()).map((x) => x.key)).toEqual(['apply', 'pending']);
    const rejected = buildAfterSaleTimeline(makeAs({ status: 'rejected', reject_reason: '商品完好', updated_at: '2026-12-25T03:00:00Z' }));
    expect(rejected.some((x) => x.title.includes('拒绝') && x.desc.includes('商品完好'))).toBe(true);
    const done = buildAfterSaleTimeline(makeAs({
      status: 'completed',
      approved_at: '2026-12-25T02:10:00Z',
      completed_at: '2026-12-25T02:20:00Z',
      refund: {
        id: 1, refund_no: 'AS20261225000009', after_sale_id: 9, amount: 9900, status: 'success',
        idempotency_key: 'refund:AS20261225000009', refunded_at: '2026-12-25T02:20:00Z', fail_reason: null,
        created_at: '2026-12-25T02:11:00Z',
      },
    }));
    expect(done.map((x) => x.key)).toEqual(['apply', 'approve', 'refund', 'complete']);
    const refundNode = done.find((x) => x.key === 'refund');
    expect(refundNode?.desc).toContain('AS20261225000009');
    expect(refundNode?.desc).not.toContain('幂等键');
    expect(refundNode?.desc).not.toContain('refund:AS20261225000009');
  });

  it('403/409/弱网错误提示使用商户文案且不含权限码、状态码与冲突码', () => {
    const f403 = formatOrderActionError(new ApiClientError(403, { code: 'FORBIDDEN', message: '无权限' }, ''), 'order:refund');
    expect(f403).toContain('退款/取消订单');
    expect(f403).toContain('联系管理员');
    expect(f403).not.toMatch(/403|FORBIDDEN|order:refund/);
    const f403Ship = formatOrderActionError(new ApiClientError(403, { code: 'FORBIDDEN', message: '缺少 order:ship 权限' }, ''), 'order:ship');
    expect(f403Ship).toContain('发货');
    expect(f403Ship).toContain('联系管理员');
    expect(f403Ship).not.toMatch(/403|FORBIDDEN|order:ship/);
    const f409 = formatOrderActionError(new ApiClientError(409, { code: 'AFTER_SALE_ALREADY_PROCESSED', message: '已处理' }, ''), 'order:refund');
    expect(f409).toContain('订单状态已变化');
    expect(f409).toContain('请刷新后重试');
    expect(f409).not.toMatch(/409|AFTER_SALE_ALREADY_PROCESSED|HTTP/);
    const net = formatOrderActionError(new ApiClientError(0, { code: 'NETWORK_ERROR', message: '连接失败' }, ''), 'order:ship');
    expect(net).toContain('结果未知');
    expect(net).toContain('最新订单状态');
    expect(net).not.toMatch(/NETWORK_ERROR|HTTP/);
  });

  it('订单与售后默认近 30 天（含今日，北京时间自然日），可一键切回全部时间', () => {
    const range = defaultRecentRange(30, Date.parse('2027-01-02T04:00:00Z'));
    expect(range).toEqual({ from: '2026-12-04', to: '2027-01-02' });
    expect(defaultRecentRange(7, Date.parse('2027-01-02T04:00:00Z'))).toEqual({ from: '2026-12-27', to: '2027-01-02' });
    expect(range.from <= range.to).toBe(true);
  });
});
