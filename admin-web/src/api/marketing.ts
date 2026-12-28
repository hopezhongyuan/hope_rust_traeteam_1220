import { apiRequest } from './client';

export interface MemberLevelItem {
  id: number;
  name: string;
  threshold: number;
  discount_rate: number;
  discount_label: string;
  status: string;
  member_count: number;
  created_at: string;
  updated_at: string;
}

export interface LevelPayload {
  name?: string;
  threshold?: number;
  discount_rate?: number;
  status?: string;
}

export interface PointRuleView {
  id: number;
  ratio: number;
  ratio_tenths: number;
  status: string;
  updated_by: number | null;
  updated_at: string;
}

export interface ExchangeGoodsItem {
  id: number;
  name: string;
  type: 'goods' | 'coupon' | string;
  points: number;
  stock: number;
  coupon_template_id: number | null;
  coupon_template_name: string | null;
  product_id: number | null;
  sku_id: number | null;
  product_name: string | null;
  spec_text: string | null;
  sku_code: string | null;
  sku_available_stock: number | null;
  legacy: boolean;
  status: string;
  exchangeable: boolean;
  created_at: string;
  updated_at: string;
}

export interface ExchangeProductOption {
  product_id: number;
  name: string;
  spu_code: string | null;
  main_image_url: string | null;
}

export interface ExchangeSkuOption {
  sku_id: number;
  product_id: number;
  spec_text: string;
  sku_code: string;
  available_stock: number;
}

export interface PageResult<T> {
  items: T[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
}

export interface CouponBrief {
  instance_id: number;
  template_id: number;
  name: string;
  type: string;
  amount: number;
  threshold: number;
  status: string;
  valid_from: string;
  valid_to: string;
}

export interface ExchangeOrderItem {
  id: number;
  exchange_no: string;
  user_id: number;
  user_no: string | null;
  nickname: string | null;
  goods_id: number;
  goods_name: string;
  goods_type: string;
  points: number;
  status: string;
  idempotency_key: string;
  coupon_instance_id: number | null;
  coupon: CouponBrief | null;
  created_at: string;
}

export interface ExchangeGoodsPayload {
  name?: string;
  type?: string;
  points?: number;
  stock?: number;
  coupon_template_id?: number | null;
  product_id?: number | null;
  sku_id?: number | null;
  status?: string;
}

export interface CouponTemplateItem {
  id: number;
  name: string;
  type: string;
  amount: number;
  threshold: number;
  valid_type: 'fixed' | 'relative' | string;
  valid_from: string | null;
  valid_to: string | null;
  valid_days: number | null;
  total_qty: number;
  issued_qty: number;
  remaining_qty: number;
  per_user_limit: number;
  status: string;
  state: string;
  used_count: number;
  unused_count: number;
  expired_count: number;
  created_at: string;
  updated_at: string;
}

export interface CouponPayload {
  name?: string;
  type?: string;
  amount?: number;
  threshold?: number;
  valid_type?: string;
  valid_from?: string | null;
  valid_to?: string | null;
  valid_days?: number | null;
  total_qty?: number;
  per_user_limit?: number;
  status?: string;
}

export interface CouponGrantResult {
  template_id: number;
  granted: number;
  skipped: number;
  instance_ids: number[];
}

export interface AdminCouponGrantItem {
  id: number;
  template_id: number;
  template_name: string;
  user_id: number;
  user_no: string;
  nickname: string;
  instance_id: number;
  channel: string;
  operator: string;
  status: string;
  valid_from: string;
  valid_to: string;
  used_order_no: string | null;
  used_at: string | null;
  created_at: string;
}

export interface AdItem {
  id: number;
  title: string;
  image_url: string;
  asset_id: number;
  jump_type: string;
  jump_target: string;
  start_at: string | null;
  end_at: string | null;
  priority: number;
  status: string;
  created_at: string;
  updated_at: string;
}

export interface AdPayload {
  title?: string;
  asset_id?: number;
  jump_type?: string;
  jump_target?: string;
  start_at?: string | null;
  end_at?: string | null;
  priority?: number;
  status?: string;
}

export interface AuthorBrief {
  user_id: number;
  user_no: string;
  nickname: string;
  avatar_url: string;
}

export interface CommunityImage {
  asset_id: number;
  url: string;
}

export interface AdminCommunityItem {
  target_type: 'topic' | 'comment' | string;
  id: number;
  topic_id: number | null;
  title: string;
  content: string;
  images: CommunityImage[];
  asset_ids: number[];
  author: AuthorBrief;
  status: string;
  hit_words: string[];
  reject_reason: string | null;
  resubmit_of: number | null;
  reviewed_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface CommunitySummary {
  pending_count: number;
  today_approved: number;
  today_rejected: number;
  hit_pending_count: number;
}

export interface AdminCommunityListResponse extends PageResult<AdminCommunityItem> {
  summary: CommunitySummary;
}

export interface AuditLogItem {
  id: number;
  target_type: string;
  target_id: number;
  action: string;
  from_status: string | null;
  to_status: string;
  operator: string;
  operator_id: number | null;
  reason: string | null;
  created_at: string;
}

export interface NormalizedCommunityDetail {
  item: AdminCommunityItem;
  topic: AdminCommunityItem | null;
  comments: AdminCommunityItem[];
  auditLogs: AuditLogItem[];
}

export function normalizeCommunityDetail(raw: Record<string, unknown>, kind: string): NormalizedCommunityDetail {
  if (kind === 'comment' && raw.comment) {
    const item = raw.comment as AdminCommunityItem;
    return {
      item: { ...item, target_type: item.target_type || 'comment' },
      topic: (raw.topic as AdminCommunityItem) || null,
      comments: [],
      auditLogs: (raw.audit_logs as AuditLogItem[]) || [],
    };
  }
  const { comments, audit_logs: auditLogs, ...rest } = raw;
  const item = rest as unknown as AdminCommunityItem;
  return {
    item: { ...item, target_type: item.target_type || 'topic' },
    topic: null,
    comments: (comments as AdminCommunityItem[]) || [],
    auditLogs: (auditLogs as AuditLogItem[]) || [],
  };
}

type Query = Record<string, string | number | null | undefined>;

export const marketingApi = {
  levels: () => apiRequest<{ items: MemberLevelItem[] }>('/admin/marketing/levels'),
  createLevel: (body: LevelPayload) => apiRequest<MemberLevelItem>('/admin/marketing/levels', { method: 'POST', body }),
  updateLevel: (id: number, body: LevelPayload) => apiRequest<MemberLevelItem>(`/admin/marketing/levels/${id}`, { method: 'PATCH', body }),

  pointRule: () => apiRequest<PointRuleView>('/admin/marketing/points/rule'),
  savePointRule: (ratio: number) => apiRequest<PointRuleView>('/admin/marketing/points/rule', { method: 'PUT', body: { ratio } }),

  exchangeGoods: (query: Query) => apiRequest<PageResult<ExchangeGoodsItem>>('/admin/marketing/exchange-goods', { query }),
  createExchangeGoods: (body: ExchangeGoodsPayload) => apiRequest<ExchangeGoodsItem>('/admin/marketing/exchange-goods', { method: 'POST', body }),
  updateExchangeGoods: (id: number, body: ExchangeGoodsPayload) => apiRequest<ExchangeGoodsItem>(`/admin/marketing/exchange-goods/${id}`, { method: 'PATCH', body }),
  exchangeGoodsProducts: (query: Query) => apiRequest<PageResult<ExchangeProductOption>>('/admin/marketing/exchange-goods/products', { query }),
  exchangeGoodsSkus: (productId: number) => apiRequest<{ items: ExchangeSkuOption[]; total: number }>(`/admin/marketing/exchange-goods/products/${productId}/skus`),
  exchanges: (query: Query) => apiRequest<PageResult<ExchangeOrderItem>>('/admin/marketing/exchanges', { query }),

  coupons: (query: Query) => apiRequest<PageResult<CouponTemplateItem>>('/admin/marketing/coupons', { query }),
  coupon: (id: number) => apiRequest<CouponTemplateItem>(`/admin/marketing/coupons/${id}`),
  createCoupon: (body: CouponPayload) => apiRequest<CouponTemplateItem>('/admin/marketing/coupons', { method: 'POST', body }),
  updateCoupon: (id: number, body: CouponPayload) => apiRequest<CouponTemplateItem>(`/admin/marketing/coupons/${id}`, { method: 'PATCH', body }),
  setCouponEnabled: (id: number, enabled: boolean) => apiRequest<CouponTemplateItem>(`/admin/marketing/coupons/${id}/${enabled ? 'enable' : 'disable'}`, { method: 'POST' }),
  grantCoupon: (id: number, body: { target: 'users' | 'all'; user_ids?: number[]; remark?: string }) =>
    apiRequest<CouponGrantResult>(`/admin/marketing/coupons/${id}/grant`, { method: 'POST', body }),
  couponGrants: (query: Query) => apiRequest<PageResult<AdminCouponGrantItem>>('/admin/marketing/coupon-grants', { query }),

  ads: (query: Query) => apiRequest<PageResult<AdItem>>('/admin/marketing/ads', { query }),
  createAd: (body: AdPayload) => apiRequest<AdItem>('/admin/marketing/ads', { method: 'POST', body }),
  updateAd: (id: number, body: AdPayload) => apiRequest<AdItem>(`/admin/marketing/ads/${id}`, { method: 'PATCH', body }),
  setAdEnabled: (id: number, enabled: boolean) => apiRequest<AdItem>(`/admin/marketing/ads/${id}/${enabled ? 'enable' : 'disable'}`, { method: 'POST' }),

  communityItems: (query: Query) => apiRequest<AdminCommunityListResponse>('/admin/marketing/community/items', { query }),
  communityTopic: (id: number) => apiRequest<Record<string, unknown>>(`/admin/marketing/community/topics/${id}`),
  communityComment: (id: number) => apiRequest<Record<string, unknown>>(`/admin/marketing/community/comments/${id}`),
  reviewCommunity: (targetType: string, id: number, action: 'approve' | 'reject' | 'hide', reason?: string) =>
    apiRequest<AdminCommunityItem>(
      `/admin/marketing/community/${targetType === 'comment' ? 'comments' : 'topics'}/${id}/${action}`,
      { method: 'POST', body: action === 'reject' ? { reason: reason ?? '' } : {} },
    ),
};
