import { authApiRequest } from './user';
import type { MpProductCard } from '../types';
import { fetchMpProducts } from './request';

export interface BindResponse {
  bound: boolean;
  already_bound: boolean;
  reason: string | null;
  parent: ParentBrief | null;
  distributor: DistributorBrief | null;
  depth: number | null;
}

export interface ParentBrief {
  id: number;
  user_id: number;
  nickname: string | null;
  dist_code: string;
  bound_at: string;
  depth: number;
}

export interface DistributorBrief {
  id: number;
  user_id: number;
  dist_code: string;
  status: string;
  bound_at: string;
}

export interface MpCommissionItem {
  id: number;
  order_no: string;
  level: number;
  base_amount: number;
  rate_bps: number;
  amount: number;
  status: string;
  reversed_amount: number;
  pending_offset: number;
  offset_amount: number;
  credited_amount: number;
  settled_at: string | null;
  created_at: string;
  note: string;
}

export interface MpCenterResponse {
  is_distributor: boolean;
  distributor_id: number | null;
  dist_code: string | null;
  status: string | null;
  bound_at: string | null;
  total_commission: number;
  settled_commission: number;
  pending_commission: number;
  reversed_amount: number;
  withdrawn_amount: number;
  frozen_amount: number;
  withdrawable_amount: number;
  direct_count: number;
  second_level_count: number;
  team_count: number;
  parent: ParentBrief | null;
  recent_commissions: MpCommissionItem[];
}

export interface MpDownlineItem {
  user_id: number;
  distributor_id: number | null;
  nickname: string | null;
  avatar_url: string | null;
  bound_at: string;
  depth: number;
  total_commission: number;
}

export interface MpTeamResponse {
  parent: ParentBrief | null;
  direct_downlines: MpDownlineItem[];
  second_level_downlines: MpDownlineItem[];
  direct_count: number;
  second_level_count: number;
  team_count: number;
}

export interface MpCommissionListResponse {
  items: MpCommissionItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
}

export interface MpWithdrawItem {
  id: number;
  withdraw_no: string;
  amount: number;
  status: string;
  reject_reason: string | null;
  fail_reason: string | null;
  reviewed_at: string | null;
  paid_at: string | null;
  payout_ref: string | null;
  created_at: string;
}

export interface MpWithdrawListResponse {
  items: MpWithdrawItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
  withdrawable_amount: number;
  frozen_amount: number;
}

export interface MpShareResponse {
  dist_code: string;
  product_id: number;
  spu_code: string | null;
  product_name: string;
  title: string;
  path: string;
  query: string;
  link: string;
  app_id: string | null;
  adapter: string;
  l1_bps: number;
  l2_bps: number;
}

export function bindDistribution(dist: string): Promise<BindResponse> {
  return authApiRequest<BindResponse>('/mp/distribution/bind', {
    method: 'POST',
    data: { dist },
  });
}

export function fetchMpDistCenter(): Promise<MpCenterResponse> {
  return authApiRequest<MpCenterResponse>('/mp/distribution/center', { method: 'GET' });
}

export function fetchMpDistTeam(): Promise<MpTeamResponse> {
  return authApiRequest<MpTeamResponse>('/mp/distribution/team', { method: 'GET' });
}

export function fetchMpDistCommissions(params: {
  status?: string;
  level?: number;
  page: number;
  page_size?: number;
}): Promise<MpCommissionListResponse> {
  return authApiRequest<MpCommissionListResponse>('/mp/distribution/commissions', {
    method: 'GET',
    query: {
      status: params.status || undefined,
      level: params.level || undefined,
      page: params.page,
      page_size: params.page_size ?? 20,
    },
  });
}

export function fetchMpWithdrawals(params: {
  status?: string;
  page: number;
  page_size?: number;
}): Promise<MpWithdrawListResponse> {
  return authApiRequest<MpWithdrawListResponse>('/mp/distribution/withdrawals', {
    method: 'GET',
    query: {
      status: params.status || undefined,
      page: params.page,
      page_size: params.page_size ?? 20,
    },
  });
}

export function applyMpWithdrawal(amountCents: number): Promise<MpWithdrawItem> {
  return authApiRequest<MpWithdrawItem>('/mp/distribution/withdrawals', {
    method: 'POST',
    data: { amount: Math.trunc(amountCents) },
  });
}

export function fetchMpDistShare(productId: number): Promise<MpShareResponse> {
  return authApiRequest<MpShareResponse>('/mp/distribution/share', {
    method: 'GET',
    query: { product_id: productId },
  });
}

export function fetchShareProductCandidates(keyword?: string): Promise<{ items: MpProductCard[] }> {
  return fetchMpProducts({
    page: 1,
    page_size: 20,
    sort: 'comprehensive',
    keyword: keyword && keyword.trim() ? keyword.trim() : undefined,
  });
}
