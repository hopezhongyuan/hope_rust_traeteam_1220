import { apiRequest } from './client';

export interface RuleItem {
  product_id: number;
  name: string;
  spu_code: string | null;
  category_id: number | null;
  category_name: string | null;
  level1_bps: number;
  level2_bps: number;
  configured: boolean;
  updated_by: number | null;
  updated_by_name: string | null;
  updated_at: string | null;
}

export interface RuleListResponse {
  items: RuleItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
}

export interface BatchRuleResponse {
  category_id: number;
  category_name: string;
  level1_bps: number;
  level2_bps: number;
  updated_count: number;
}

export interface DistributorListItem {
  id: number;
  user_id: number;
  user_no: string | null;
  nickname: string | null;
  phone_masked: string | null;
  dist_code: string;
  status: string;
  parent_id: number | null;
  parent_nickname: string | null;
  direct_count: number;
  second_level_count: number;
  team_count: number;
  total_commission: number;
  settled_commission: number;
  withdrawn_amount: number;
  frozen_amount: number;
  withdrawable_amount: number;
  bound_at: string;
  created_at: string;
  updated_at: string;
}

export interface DistributorListResponse {
  items: DistributorListItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
}

export interface CommissionSummary {
  total_commission: number;
  settled_commission: number;
  pending_commission: number;
  reversed_commission: number;
  offset_amount: number;
  withdrawn_amount: number;
  frozen_amount: number;
  withdrawable_amount: number;
}

export interface ParentView {
  id: number;
  user_id: number;
  user_no: string | null;
  nickname: string | null;
  dist_code: string;
  status: string;
  bound_at: string;
  depth: number;
}

export interface DownlineItem {
  user_id: number;
  distributor_id: number | null;
  nickname: string | null;
  avatar_url: string | null;
  bound_at: string;
  depth: number;
}

export interface BindLogItem {
  id: number;
  user_id: number;
  parent_id: number | null;
  action: string;
  source: string;
  operator: string;
  detail: Record<string, unknown> | unknown;
  created_at: string;
}

export interface AdminCommissionItem {
  id: number;
  order_no: string;
  distributor_id: number;
  distributor_name: string | null;
  user_id: number;
  level: number;
  base_amount: number;
  rate_bps: number;
  amount: number;
  status: string;
  reversed_amount: number;
  pending_offset: number;
  offset_amount: number;
  credited_amount: number;
  idempotency_key: string;
  settled_at: string | null;
  created_at: string;
  updated_at: string;
  note: string;
}

export interface SettlementItem {
  id: number;
  distributor_id: number;
  distributor_name: string | null;
  period: string;
  amount: number;
  status: string;
  settled_at: string;
}

export interface WithdrawItem {
  id: number;
  withdraw_no: string;
  distributor_id: number;
  user_id: number;
  distributor_name: string | null;
  phone_masked: string | null;
  amount: number;
  status: string;
  reject_reason: string | null;
  fail_reason: string | null;
  reviewed_by: number | null;
  reviewer_name: string | null;
  reviewed_at: string | null;
  paid_at: string | null;
  payout_ref: string | null;
  payout_note: string | null;
  created_at: string;
  updated_at: string;
}

export interface DistributorDetail {
  id: number;
  user_id: number;
  user_no: string | null;
  nickname: string | null;
  avatar_url: string | null;
  phone_masked: string | null;
  dist_code: string;
  status: string;
  bound_at: string;
  created_at: string;
  updated_at: string;
  parent: ParentView | null;
  direct_downlines: DownlineItem[];
  direct_count: number;
  second_level_count: number;
  team_count: number;
  summary: CommissionSummary;
  ledger_items: AdminCommissionItem[];
  withdrawals: WithdrawItem[];
  bind_logs: BindLogItem[];
  settlements: SettlementItem[];
}

export interface CommissionListSummary {
  pending_count: number;
  pending_amount: number;
  settled_count: number;
  settled_amount: number;
  reversed_amount: number;
  offset_count: number;
  offset_amount: number;
}

export interface CommissionListResponse {
  items: AdminCommissionItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
  summary: CommissionListSummary;
}

export interface SettlementListResponse {
  items: SettlementItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
}

export interface WithdrawListResponse {
  items: WithdrawItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
}

export interface ListQuery {
  page?: number;
  page_size?: number;
  keyword?: string;
  status?: string;
  configured?: string;
  category_id?: number;
  team_size?: string;
  level?: number;
  distributor_id?: number;
  order_no?: string;
  period?: string;
  from?: string;
  to?: string;
}

export const DIST_PERM = {
  read: 'distribution:read',
  config: 'distribution:config',
  manage: 'distribution:manage',
  withdraw: 'distribution:withdraw',
} as const;

export function listRules(query: ListQuery): Promise<RuleListResponse> {
  return apiRequest<RuleListResponse>('/admin/distribution/rules', {
    query: { ...query },
    requiredPermission: DIST_PERM.read,
  });
}

export function saveRule(productId: number, level1Bps: number, level2Bps: number): Promise<RuleItem> {
  return apiRequest<RuleItem>(`/admin/distribution/rules/${productId}`, {
    method: 'PUT',
    body: { level1_bps: level1Bps, level2_bps: level2Bps },
    requiredPermission: DIST_PERM.config,
    skipForbiddenRedirect: true,
  });
}

export function batchRulesByCategory(body: {
  category_id: number;
  level1_bps: number;
  level2_bps: number;
  confirm: boolean;
}): Promise<BatchRuleResponse> {
  return apiRequest<BatchRuleResponse>('/admin/distribution/rules/batch-by-category', {
    method: 'POST',
    body,
    requiredPermission: DIST_PERM.config,
    skipForbiddenRedirect: true,
  });
}

export function listDistributors(query: ListQuery): Promise<DistributorListResponse> {
  return apiRequest<DistributorListResponse>('/admin/distribution/distributors', {
    query: { ...query },
    requiredPermission: DIST_PERM.read,
  });
}

export function getDistributorDetail(idOrCode: number | string): Promise<DistributorDetail> {
  return apiRequest<DistributorDetail>(`/admin/distribution/distributors/${encodeURIComponent(String(idOrCode))}`, {
    requiredPermission: DIST_PERM.read,
  });
}

export function setDistributorStatus(
  id: number,
  action: 'enable' | 'disable',
  body: { reason?: string; note?: string } = {},
): Promise<DistributorDetail> {
  return apiRequest<DistributorDetail>(`/admin/distribution/distributors/${id}/${action}`, {
    method: 'POST',
    body,
    requiredPermission: DIST_PERM.manage,
    skipForbiddenRedirect: true,
  });
}

export function unbindDistributor(id: number, body: { reason?: string; note?: string }): Promise<DistributorDetail> {
  return apiRequest<DistributorDetail>(`/admin/distribution/distributors/${id}/unbind`, {
    method: 'POST',
    body,
    requiredPermission: DIST_PERM.manage,
    skipForbiddenRedirect: true,
  });
}

export function listCommissions(query: ListQuery): Promise<CommissionListResponse> {
  return apiRequest<CommissionListResponse>('/admin/distribution/commissions', {
    query: { ...query },
    requiredPermission: DIST_PERM.read,
  });
}

export function listSettlements(query: ListQuery): Promise<SettlementListResponse> {
  return apiRequest<SettlementListResponse>('/admin/distribution/settlements', {
    query: { ...query },
    requiredPermission: DIST_PERM.read,
  });
}

export function listWithdrawals(query: ListQuery): Promise<WithdrawListResponse> {
  return apiRequest<WithdrawListResponse>('/admin/distribution/withdrawals', {
    query: { ...query },
    requiredPermission: DIST_PERM.read,
  });
}

export type WithdrawAction = 'approve' | 'reject' | 'payout' | 'payout-fail';

export function actOnWithdrawal(
  id: number,
  action: WithdrawAction,
  body?: { reason?: string; payout_ref?: string; note?: string },
): Promise<WithdrawItem> {
  return apiRequest<WithdrawItem>(`/admin/distribution/withdrawals/${id}/${action}`, {
    method: 'POST',
    body,
    requiredPermission: DIST_PERM.withdraw,
    skipForbiddenRedirect: true,
  });
}
