import { formatCents } from './format';

export function formatPoints(n: number | null | undefined): string {
  return Math.trunc(Number(n || 0)).toLocaleString('en-US');
}

export function formatSigned(n: number): string {
  if (n > 0) return `+${formatPoints(n)}`;
  if (n < 0) return `−${formatPoints(Math.abs(n))}`;
  return '0';
}

export function money(cents: number | null | undefined): string {
  return formatCents(cents ?? 0);
}

export function formatBjMinute(iso?: string | null): string {
  const ts = Date.parse(String(iso || ''));
  if (!Number.isFinite(ts)) return '—';
  const d = new Date(ts + 8 * 3600_000);
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getUTCFullYear()}-${p(d.getUTCMonth() + 1)}-${p(d.getUTCDate())} ${p(d.getUTCHours())}:${p(d.getUTCMinutes())}`;
}

export function shortBjDate(iso?: string | null): string {
  const ts = Date.parse(String(iso || ''));
  if (!Number.isFinite(ts)) return '—';
  const d = new Date(ts + 8 * 3600_000);
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getUTCFullYear()}-${p(d.getUTCMonth() + 1)}-${p(d.getUTCDate())}`;
}

export const COMMUNITY_STATUS_TEXT: Record<string, string> = {
  pending: '待审核',
  approved: '已通过',
  rejected: '已拒绝',
  hidden: '已隐藏',
};

export function communityStatusText(status: string): string {
  return COMMUNITY_STATUS_TEXT[status] || status;
}

export function communityStatusTone(status: string): string {
  if (status === 'pending') return 'mk-badge-amber';
  if (status === 'approved') return 'mk-badge-green';
  if (status === 'rejected') return 'mk-badge-red';
  return 'mk-badge-gray';
}

export function sourceLabel(source: string): string {
  return ({ order: '消费成长', refund: '退款扣回', manual: '人工调整' } as Record<string, string>)[source] || source;
}

export function makeMarketingKey(prefix = 'mk'): string {
  const rand = Math.random().toString(36).slice(2, 10);
  return `${prefix}:${Date.now().toString(36)}:${rand}`.slice(0, 64);
}

export function growthProgress(growth: number, currentThreshold: number, next?: { threshold: number; points_needed: number } | null): { percent: number; hint: string } {
  if (!next) return { percent: 100, hint: '已达最高会员等级' };
  const span = Math.max(1, next.threshold - currentThreshold);
  const pos = Math.max(0, Math.min(span, growth - currentThreshold));
  const percent = Math.max(0, Math.min(100, Math.round((pos / span) * 100)));
  return { percent, hint: `再获得 ${formatPoints(next.points_needed)} 成长值可升级` };
}

export function couponConditionText(threshold: number): string {
  return threshold > 0 ? `满 ${money(threshold)} 可用` : '无门槛立减';
}

export function couponValidityText(item: { valid_type: string; valid_to?: string | null; valid_days?: number | null }): string {
  if (item.valid_type === 'relative') return `领取后 ${item.valid_days ?? 0} 天内有效`;
  return `有效期至 ${shortBjDate(item.valid_to)}`;
}

export function marketingMpErrorText(err: unknown, fallback = '操作失败，请稍后重试'): string {
  const e = (err || {}) as { code?: string; statusCode?: number; message?: string };
  const map: Record<string, string> = {
    POINTS_INSUFFICIENT: '积分余额不足（409），本次兑换未扣积分、未生成订单',
    EXCHANGE_STOCK_INSUFFICIENT: '兑换商品库存不足（409），本次兑换未扣积分',
    EXCHANGE_GOODS_UNAVAILABLE: '兑换商品已下架或不可兑换（409）',
    EXCHANGE_GOODS_NOT_FOUND: '兑换商品不存在（404）',
    EXCHANGE_FINAL: '兑换提交后不可撤销（409 EXCHANGE_FINAL），积分与库存保持不变',
    COUPON_OFF_SHELF: '优惠券已停用（409），请刷新领券中心',
    COUPON_EXPIRED: '优惠券已过期（409），不可领取或使用',
    COUPON_LIMIT_EXCEEDED: '已达到每人限领张数（409）',
    COUPON_SOLD_OUT: '优惠券已领完（409），已领取的券不受影响',
    COUPON_TEMPLATE_UNAVAILABLE: '券类兑换关联模板当前不可用（409）',
    TOPIC_NOT_APPROVED: '主题尚未审核通过，暂不能发表评论（409）',
    TOPIC_NOT_REJECTED: '仅已拒绝的主题可修改重提（409）',
    TOPIC_NOT_FOUND: '主题不存在、未公开或已被隐藏（404）',
    UNAUTHORIZED: '请先登录微信账号后再操作（401）',
    ACCOUNT_DISABLED: '账号已被禁用，请联系客服',
    NETWORK_ERROR: '网络连接异常，请稍后重试；已提交操作请勿连续重复点击',
  };
  if (map[e.code || '']) return map[e.code || ''];
  const status = e.statusCode ? `（${e.statusCode}${e.code ? ` · ${e.code}` : ''}）` : '';
  return `${e.message || fallback}${status}`;
}

export function orderCouponErrorText(code: string, message: string): string {
  const labels: Record<string, string> = {
    COUPON_UNAVAILABLE: '优惠券不可用',
    COUPON_NOT_FOUND: '优惠券不存在或不属于当前账号',
    COUPON_USED: '优惠券已使用',
    COUPON_EXPIRED: '优惠券已过期',
    COUPON_VOIDED: '优惠券已作废',
    COUPON_NOT_STARTED: '优惠券尚未到生效时间',
    COUPON_THRESHOLD: '优惠券未达到使用门槛',
    COUPON_STACK_FORBIDDEN: '一单仅可使用一张优惠券，不可叠加',
    COUPON_OFF_SHELF: '优惠券模板已停用',
    COUPON_UNAVAILABLE_STOCK: '优惠券暂不可用',
  };
  const label = labels[code];
  return label ? `${label}（409），订单未创建：${message}` : '';
}

export function resolveAdJumpUrl(ad: { jump_type: string; jump_target: string }): string | null {
  const t = ad.jump_target.trim();
  if (ad.jump_type === 'product') return /^[1-9]\d*$/.test(t) ? `/pages/product/detail?id=${t}` : null;
  if (ad.jump_type === 'category') return /^[1-9]\d*$/.test(t) ? `/pages/product/list?category_id=${t}` : null;
  if (ad.jump_type === 'page') {
    if (t === 'home') return '/pages/index/index';
    return /^[1-9]\d*$/.test(t) ? `/pages/index/index?id=${t}` : null;
  }
  return null;
}

/** 05 当前没有 C 端独立上传/全库选择接口；收集已公开页面与店铺返回中真实携带的 05 asset_id 供作者选图。 */
export function collectPublic05Assets(roots: unknown[]): Array<{ asset_id: number; url: string }> {
  const found = new Map<number, { asset_id: number; url: string }>();
  const visit = (value: unknown, depth: number) => {
    if (depth > 10 || !value || typeof value !== 'object') return;
    if (Array.isArray(value)) {
      for (const item of value) visit(item, depth + 1);
      return;
    }
    const obj = value as Record<string, unknown>;
    const pairs: Array<[unknown, unknown]> = [
      [obj.asset_id, obj.url],
      [obj.main_image_asset_id, obj.main_image_url],
      [obj.logo_asset_id, obj.logo_url],
      [obj.icon_asset_id, obj.icon_url],
    ];
    for (const [idRaw, urlRaw] of pairs) {
      const id = Number(idRaw);
      const url = typeof urlRaw === 'string' ? urlRaw : '';
      if (Number.isInteger(id) && id > 0 && url && !found.has(id)) found.set(id, { asset_id: id, url });
    }
    for (const v of Object.values(obj)) visit(v, depth + 1);
  };
  for (const root of roots) visit(root, 0);
  return [...found.values()];
}

export function validateTopicDraft(title: string, content: string, assetIds: number[]): string {
  const tLen = Array.from(title.trim()).length;
  const cLen = Array.from(content.trim()).length;
  if (!tLen || tLen > 60) return '标题必填且不超过 60 个字';
  if (!cLen || cLen > 5000) return '正文必填且不超过 5000 个字';
  if (assetIds.length > 9) return '配图最多选择 9 张';
  if (new Set(assetIds).size !== assetIds.length || assetIds.some((id) => !Number.isInteger(id) || id <= 0)) return '图片素材 ID 无效或重复';
  return '';
}
