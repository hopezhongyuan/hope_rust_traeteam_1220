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
  product_id: number | null;
  sku_id: number | null;
  legacy: boolean;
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

export interface TagGrantPreviewSampleUser {
  user_id: number;
  user_no: string;
  nickname: string;
}

export interface CouponTagGrantPreview {
  template_id: number;
  template_name: string;
  template_status: string;
  template_state: string;
  remaining_qty: number;
  tag_id: number;
  tag_name: string;
  tag_layer: string;
  tag_status: string;
  total_member_count: number;
  disabled_user_count: number;
  missing_user_count: number;
  already_owned_count: number;
  history_item_count: number;
  eligible_count: number;
  batch_limit: number;
  within_batch_limit: boolean;
  budget_sufficient: boolean;
  sample_users: TagGrantPreviewSampleUser[];
  generated_at: string;
}

export interface CouponTagGrantBatchPreview {
  member_count: number;
  disabled_count: number;
  missing_user_count: number;
  already_owned_count: number;
  history_item_count: number;
  eligible_count: number;
  remaining_qty: number;
  captured_at: string | null;
}

export interface CouponTagGrantBatchSnapshot extends CouponTagGrantBatchPreview {
  budget_required: number;
  budget_reserved: number;
}

export interface CouponTagGrantBatchDelta {
  member_count: number;
  disabled_count: number;
  missing_user_count: number;
  already_owned_count: number;
  history_item_count: number;
  eligible_count: number;
  remaining_qty: number;
  explanation_codes: string[];
  note: string | null;
}

export interface CouponTagGrantBatchCounters {
  total: number;
  processed: number;
  pending: number;
  granted: number;
  failed: number;
  skipped: number;
}

export interface CouponTagGrantBatchView {
  id: number;
  template_id: number;
  template_name: string;
  tag_id: number;
  tag_name: string;
  status: 'pending' | 'running' | 'succeeded' | 'partial_failed' | 'blocked' | string;
  idempotency_key: string;
  remark: string | null;
  preview: CouponTagGrantBatchPreview;
  snapshot: CouponTagGrantBatchSnapshot;
  delta: CouponTagGrantBatchDelta;
  counters: CouponTagGrantBatchCounters;
  block_reason_code: string | null;
  block_reason_message: string | null;
  last_error_code: string | null;
  last_error_message: string | null;
  retry_count: number;
  created_by: number;
  created_by_name: string;
  created_at: string;
  started_at: string | null;
  finished_at: string | null;
  updated_at: string;
  idempotent?: boolean;
}

export interface CouponTagGrantBatchItem {
  id: number;
  batch_id: number;
  user_id: number;
  user_no: string;
  nickname: string;
  status: string;
  skip_reason: string | null;
  error_code: string | null;
  error_message: string | null;
  attempts: number;
  instance_id: number | null;
  grant_id: number | null;
  created_at: string;
  processed_at: string | null;
  updated_at: string;
}

export interface CouponTagGrantItemSummary {
  total: number;
  pending: number;
  granted: number;
  failed: number;
  skipped: number;
}

export interface CouponTagGrantItemListResponse extends PageResult<CouponTagGrantBatchItem> {
  summary: CouponTagGrantItemSummary;
}

export interface CouponTagGrantBatchCreatePayload {
  tag_id: number;
  idempotency_key: string;
  remark?: string;
}

export interface AdItem {
  id: number;
  title: string;
  image_url: string;
  asset_id: number;
  jump_type: string;
  jump_target: string;
  /** TECH §43.4.3：product 跳转的展示摘要（名称/价格/规格）；未返回时列表按「已失效」兜底。 */
  jump_target_product?: AdJumpTargetProduct | null;
  start_at: string | null;
  end_at: string | null;
  priority: number;
  status: string;
  created_at: string;
  updated_at: string;
}

export interface AdJumpTargetProduct {
  available: boolean;
  name: string | null;
  price_min_cents: number | null;
  price_max_cents: number | null;
  spec_summary: string | null;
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

  tagGrantPreview: (templateId: number, tagId: number) =>
    apiRequest<CouponTagGrantPreview>(`/admin/marketing/coupons/${templateId}/tag-grant/preview`, { query: { tag_id: tagId } }),
  createTagGrantBatch: (templateId: number, body: CouponTagGrantBatchCreatePayload) =>
    apiRequest<CouponTagGrantBatchView>(`/admin/marketing/coupons/${templateId}/tag-grant-batches`, { method: 'POST', body }),
  executeTagGrantBatch: (templateId: number, batchId: number) =>
    apiRequest<CouponTagGrantBatchView>(`/admin/marketing/coupons/${templateId}/tag-grant-batches/${batchId}/execute`, { method: 'POST', body: {} }),
  tagGrantBatch: (templateId: number, batchId: number) =>
    apiRequest<CouponTagGrantBatchView>(`/admin/marketing/coupons/${templateId}/tag-grant-batches/${batchId}`),
  tagGrantBatches: (templateId: number, query: Query) =>
    apiRequest<PageResult<CouponTagGrantBatchView>>(`/admin/marketing/coupons/${templateId}/tag-grant-batches`, { query }),
  retryTagGrantBatch: (templateId: number, batchId: number) =>
    apiRequest<CouponTagGrantBatchView>(`/admin/marketing/coupons/${templateId}/tag-grant-batches/${batchId}/retry`, { method: 'POST', body: {} }),
  tagGrantBatchItems: (templateId: number, batchId: number, query: Query) =>
    apiRequest<CouponTagGrantItemListResponse>(`/admin/marketing/coupons/${templateId}/tag-grant-batches/${batchId}/items`, { query }),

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

/** 按标签发券批次明细导出路径；下载复用 analytics 的鉴权 fetch + Blob 保存方式。 */
export function tagGrantBatchExportPath(
  templateId: number,
  batchId: number,
  query: { status?: string; skip_reason?: string } = {},
): string {
  const params = new URLSearchParams();
  if (query.status) params.set('status', query.status);
  if (query.skip_reason) params.set('skip_reason', query.skip_reason);
  const qs = params.toString();
  return `/admin/marketing/coupons/${templateId}/tag-grant-batches/${batchId}/items/export${qs ? `?${qs}` : ''}`;
}
