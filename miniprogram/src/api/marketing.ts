import { authApiRequest } from './user';

export interface MemberLevelBrief {
  id: number;
  name: string;
  threshold: number;
  discount_rate: number;
  discount_label: string;
}

export interface NextLevelBrief extends MemberLevelBrief {
  points_needed: number;
}

export interface MemberCenterData {
  user_id: number;
  level: MemberLevelBrief;
  growth_value: number;
  next_level: NextLevelBrief | null;
  points_balance: number;
}

export interface GrowthLedgerItem {
  id: number;
  user_id: number;
  change_value: number;
  balance_after: number;
  source: string;
  order_no: string | null;
  level_before: string | null;
  level_after: string | null;
  remark: string | null;
  created_at: string;
}

export interface GrowthLedgerData {
  items: GrowthLedgerItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
  growth_value: number;
  level_name: string;
}

export interface ExchangeGoodsItem {
  id: number;
  name: string;
  type: string;
  points: number;
  stock: number;
  coupon_template_id: number | null;
  coupon_template_name: string | null;
  status: string;
  exchangeable: boolean;
  created_at: string;
  updated_at: string;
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
  goods_id: number;
  goods_name: string;
  goods_type: string;
  points: number;
  status: string;
  coupon_instance_id: number | null;
  coupon: CouponBrief | null;
  created_at: string;
}

export interface ExchangeResultData {
  order: ExchangeOrderItem;
  points_spent: number;
  points_balance: number;
}

export interface ListData<T> {
  items: T[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
}

export interface CouponInstanceItem {
  id: number;
  template_id: number;
  template_name: string;
  user_id: number;
  type: string;
  amount: number;
  threshold: number;
  status: string;
  valid_from: string;
  valid_to: string;
  used_order_no: string | null;
  used_at: string | null;
  created_at: string;
}

export interface MyCouponData {
  items: CouponInstanceItem[];
  counts: { unused: number; used: number; expired: number; voided: number; total: number };
}

export interface CouponCenterItem {
  template_id: number;
  name: string;
  type: string;
  amount: number;
  threshold: number;
  valid_type: string;
  valid_from: string | null;
  valid_to: string | null;
  valid_days: number | null;
  total_qty: number;
  issued_qty: number;
  remaining_qty: number;
  sold_out: boolean;
  claimed_count: number;
  per_user_limit: number;
  limit_reached: boolean;
  claimable: boolean;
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
}

export interface CommunityImage {
  asset_id: number;
  url: string;
}

export interface AuthorBrief {
  user_id: number;
  user_no: string;
  nickname: string;
  avatar_url: string;
}

export interface CommunityTopicItem {
  id: number;
  user_id: number;
  author: AuthorBrief;
  title: string;
  content: string;
  images: CommunityImage[];
  asset_ids: number[];
  status: string;
  reject_reason: string | null;
  hit_words: string[];
  resubmit_of: number | null;
  reviewed_at: string | null;
  created_at: string;
  updated_at: string;
  comment_count: number;
  is_own: boolean;
}

export interface CommunityCommentItem {
  id: number;
  topic_id: number;
  user_id: number;
  author: AuthorBrief;
  content: string;
  status: string;
  reject_reason: string | null;
  hit_words: string[];
  created_at: string;
  is_own: boolean;
}

export interface CommunityTopicDetail extends CommunityTopicItem {
  comments: CommunityCommentItem[];
}

export function fetchMemberCenter(): Promise<MemberCenterData> {
  return authApiRequest<MemberCenterData>('/api/member/center');
}

export function fetchGrowthLedger(page: number, pageSize = 20): Promise<GrowthLedgerData> {
  return authApiRequest<GrowthLedgerData>('/api/member/growth-ledger', { query: { page, page_size: pageSize } });
}

export function fetchPointsGoods(params: { keyword?: string; type?: string; page: number; page_size?: number }): Promise<ListData<ExchangeGoodsItem>> {
  return authApiRequest<ListData<ExchangeGoodsItem>>('/api/points/goods', {
    query: { keyword: params.keyword?.trim() || undefined, type: params.type || undefined, page: params.page, page_size: params.page_size || 20 },
  });
}

export function createPointsExchange(goodsId: number, idempotencyKey: string): Promise<ExchangeResultData> {
  return authApiRequest<ExchangeResultData>('/api/points/exchanges', {
    method: 'POST',
    data: { goods_id: goodsId, idempotency_key: idempotencyKey },
  });
}

export function fetchPointsExchanges(page: number, status?: string): Promise<ListData<ExchangeOrderItem>> {
  return authApiRequest<ListData<ExchangeOrderItem>>('/api/points/exchanges', { query: { page, page_size: 20, status: status || undefined } });
}

export function fetchPointsExchange(exchangeNo: string): Promise<ExchangeOrderItem> {
  return authApiRequest<ExchangeOrderItem>(`/api/points/exchanges/${encodeURIComponent(exchangeNo)}`);
}

export function fetchCouponCenter(): Promise<{ items: CouponCenterItem[] }> {
  return authApiRequest<{ items: CouponCenterItem[] }>('/api/coupons/center');
}

export function claimCoupon(templateId: number): Promise<{ instance: CouponInstanceItem; remaining_qty: number }> {
  return authApiRequest(`/api/coupons/${templateId}/claim`, { method: 'POST' });
}

export function fetchMyCoupons(status?: string): Promise<MyCouponData> {
  return authApiRequest<MyCouponData>('/api/coupons/mine', { query: { status: status || undefined } });
}

export function fetchPopupAd(): Promise<{ ad: AdItem | null }> {
  return authApiRequest<{ ad: AdItem | null }>('/api/popup-ad');
}

export function closePopupAd(id: number): Promise<{ closed: boolean; ad_id: number }> {
  return authApiRequest(`/api/popup-ad/${id}/close`, { method: 'POST' });
}

export function fetchCommunityTopics(page: number, keyword = ''): Promise<ListData<CommunityTopicItem>> {
  return authApiRequest<ListData<CommunityTopicItem>>('/api/community/topics', { query: { page, page_size: 20, keyword: keyword.trim() || undefined } });
}

export function fetchMyCommunityTopics(page: number): Promise<ListData<CommunityTopicItem>> {
  return authApiRequest<ListData<CommunityTopicItem>>('/api/community/my/topics', { query: { page, page_size: 20 } });
}

export function fetchCommunityTopic(id: number): Promise<CommunityTopicDetail> {
  return authApiRequest<CommunityTopicDetail>(`/api/community/topics/${id}`);
}

export function createCommunityTopic(body: { title: string; content: string; asset_ids: number[] }): Promise<CommunityTopicItem> {
  return authApiRequest<CommunityTopicItem>('/api/community/topics', { method: 'POST', data: body as unknown as Record<string, unknown> });
}

export function resubmitCommunityTopic(id: number, body: { title: string; content: string; asset_ids: number[] }): Promise<CommunityTopicItem> {
  return authApiRequest<CommunityTopicItem>(`/api/community/topics/${id}/resubmit`, { method: 'POST', data: body as unknown as Record<string, unknown> });
}

export function createCommunityComment(topicId: number, content: string): Promise<{ comment: CommunityCommentItem }> {
  return authApiRequest<{ comment: CommunityCommentItem }>(`/api/community/topics/${topicId}/comments`, {
    method: 'POST',
    data: { content },
  });
}
