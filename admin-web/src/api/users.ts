import { apiRequest, type RequestOptions } from './client';
import type { UserTagBrief } from './tags';

export type { UserTagBrief } from './tags';

export interface PointAccountView {
  balance: number;
  total_earned: number;
  total_spent: number;
}

export interface BalanceAccountView {
  balance_cents: number;
  balance_yuan: string;
}

export interface AdminUserItem {
  id: number;
  user_no: string;
  nickname: string;
  avatar_url: string;
  avatar_is_default: boolean;
  phone_masked: string;
  level_value: number;
  level_name: string;
  status: number;
  points_balance: number;
  balance_cents: number;
  balance_yuan: string;
  wechat_bound: boolean;
  disabled_reason: string | null;
  registered_at: string;
  last_login_at: string | null;
  tags?: UserTagBrief[];
}

export interface AdminUserListResponse {
  items: AdminUserItem[];
  total: number;
  page: number;
  page_size: number;
}

export interface UserIdentityView {
  id: number;
  provider: string;
  openid_masked: string;
  unionid_masked: string | null;
  bound_at: string;
  unbound_at: string | null;
  active: boolean;
}

export interface UserStatusLogView {
  id: number;
  user_id: number;
  action: string;
  reason: string | null;
  operator_id: number | null;
  operator_name: string;
  before_status: number | null;
  after_status: number | null;
  created_at: string;
}

export interface AdminUserDetail extends AdminUserItem {
  phone_full: string | null;
  disabled_at: string | null;
  disabled_by: number | null;
  disabled_by_name: string | null;
  version: number;
  created_at: string;
  updated_at: string;
  profile_completed: boolean;
  identities: UserIdentityView[];
  points: PointAccountView;
  balance: BalanceAccountView;
  latest_status_log: UserStatusLogView | null;
  status_logs: UserStatusLogView[];
}

export interface PointLedgerItem {
  id: number;
  user_id: number;
  biz_type: string;
  change_amount: number;
  balance_after: number;
  biz_id: string;
  idempotency_key: string;
  remark: string | null;
  created_at: string;
}

export interface PointLedgerListResponse {
  items: PointLedgerItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
  account: PointAccountView;
}

export interface BalanceLedgerItem {
  id: number;
  user_id: number;
  biz_type: string;
  change_cents: number;
  balance_after_cents: number;
  biz_id: string;
  idempotency_key: string;
  remark: string | null;
  created_at: string;
}

export interface BalanceLedgerListResponse {
  items: BalanceLedgerItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
  account: BalanceAccountView;
}

export interface AdminUserListParams {
  keyword?: string;
  level_value?: number | '';
  status?: number | '';
  tag_ids?: number[];
  tag_match?: 'any' | 'all';
  page: number;
  page_size?: number;
}

function getOpts(extra?: Partial<RequestOptions>): RequestOptions {
  return { requiredPermission: 'user:read', ...extra };
}

export function listAdminUsers(params: AdminUserListParams): Promise<AdminUserListResponse> {
  return apiRequest<AdminUserListResponse>('/admin/users', {
    ...getOpts(),
    query: {
      keyword: params.keyword?.trim() || undefined,
      level_value: params.level_value === '' || params.level_value === undefined ? undefined : params.level_value,
      status: params.status === '' || params.status === undefined ? undefined : params.status,
      tag_ids: params.tag_ids?.length ? params.tag_ids.join(',') : undefined,
      tag_match: params.tag_ids?.length ? params.tag_match || 'any' : undefined,
      page: params.page,
      page_size: params.page_size ?? 20,
    },
  });
}

export function getAdminUserDetail(
  id: number,
  options: { includePhone?: boolean; skipForbiddenRedirect?: boolean } = {},
): Promise<AdminUserDetail> {
  return apiRequest<AdminUserDetail>(`/admin/users/${id}`, {
    ...getOpts({ skipForbiddenRedirect: options.skipForbiddenRedirect }),
    query: { include_phone: options.includePhone === undefined ? undefined : options.includePhone },
    requiredPermission: options.includePhone ? 'user:phone:read' : 'user:read',
  });
}

export function listAdminUserPoints(
  id: number,
  query: { page: number; page_size?: number; biz_type?: string },
): Promise<PointLedgerListResponse> {
  return apiRequest<PointLedgerListResponse>(`/admin/users/${id}/points/ledger`, {
    ...getOpts(),
    query,
  });
}

export function listAdminUserBalances(
  id: number,
  query: { page: number; page_size?: number; biz_type?: string },
): Promise<BalanceLedgerListResponse> {
  return apiRequest<BalanceLedgerListResponse>(`/admin/users/${id}/balance/ledger`, {
    ...getOpts(),
    query,
  });
}

export function disableAdminUser(id: number, body: { reason: string; note?: string }): Promise<AdminUserDetail> {
  return apiRequest<AdminUserDetail>(`/admin/users/${id}/disable`, {
    method: 'POST',
    body: { reason: body.reason, note: body.note?.trim() || undefined },
    requiredPermission: 'user:write',
    skipForbiddenRedirect: true,
  });
}

export function enableAdminUser(id: number): Promise<AdminUserDetail> {
  return apiRequest<AdminUserDetail>(`/admin/users/${id}/enable`, {
    method: 'POST',
    requiredPermission: 'user:write',
    skipForbiddenRedirect: true,
  });
}
