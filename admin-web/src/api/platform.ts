import { apiRequest } from './client';

export type PlatformGroupCode = 'miniprogram' | 'pay' | 'share';
export type PlatformSource = 'db' | 'env' | 'missing';

export type PlatformFieldKey =
  | 'wechat_app_id'
  | 'wechat_app_secret'
  | 'wechat_pay_mch_id'
  | 'wechat_pay_mch_serial_no'
  | 'wechat_pay_private_key'
  | 'wechat_pay_api_v3_key'
  | 'wechat_pay_platform_public_key'
  | 'wechat_pay_notify_url'
  | 'share_link_base';

export type PlatformExpiryStatus = 'valid' | 'warn_30d' | 'warn_7d' | 'expired' | 'no_expiry';

export interface PlatformFieldMetadata {
  pem_type?: string;
  rsa_bits?: number;
  serial_no?: string;
  not_before?: string;
  not_after?: string;
  expiry_status?: PlatformExpiryStatus;
  days_remaining?: number;
}

export interface PlatformFieldView {
  field: string;
  label: string;
  group: string;
  sensitive: boolean;
  configured: boolean;
  masked: string | null;
  source: PlatformSource | string;
  metadata?: PlatformFieldMetadata | null;
  version?: number;
  updated_by_name?: string;
  updated_at?: string;
}

export interface PlatformGroupView {
  group: string;
  label: string;
  fields: PlatformFieldView[];
}

export interface PlatformSelfCheckItem {
  code: string;
  name: string;
  field?: string | null;
  status: 'pass' | 'warn' | 'fail' | string;
  message: string;
  warning_level?: string;
}

export interface PlatformUnverifiedItem {
  code: string;
  name: string;
  status: 'unverified' | string;
  message: string;
}

export interface PlatformSelfCheckReport {
  checked_at: string;
  overall: 'pass' | 'warn' | 'fail' | string;
  items: PlatformSelfCheckItem[];
  unverified: PlatformUnverifiedItem[];
}

export interface PlatformSettingsResponse {
  groups: PlatformGroupView[];
  last_self_check: PlatformSelfCheckReport;
}

export interface PlatformUpdateResponse {
  saved: boolean;
  group: string;
  updated_fields: string[];
  sources: Record<string, PlatformSource | string>;
  self_check: PlatformSelfCheckReport;
  settings: PlatformSettingsResponse;
}

export interface PlatformDeleteResponse {
  deleted: boolean;
  field: string;
  source: PlatformSource | string;
  self_check: PlatformSelfCheckReport;
  settings: PlatformSettingsResponse;
}

export const PLATFORM_READ_PERMISSION = 'platform:read';

export function getPlatformSettings(): Promise<PlatformSettingsResponse> {
  return apiRequest<PlatformSettingsResponse>('/admin/settings/platform', {
    method: 'GET',
    requiredPermission: PLATFORM_READ_PERMISSION,
    skipForbiddenRedirect: true,
  });
}

export function updatePlatformGroup(
  group: PlatformGroupCode,
  values: Record<string, string>,
): Promise<PlatformUpdateResponse> {
  return apiRequest<PlatformUpdateResponse>('/admin/settings/platform', {
    method: 'PUT',
    body: { group, values },
    requiredPermission: PLATFORM_READ_PERMISSION,
    skipForbiddenRedirect: true,
  });
}

export function runPlatformSelfCheck(): Promise<PlatformSelfCheckReport> {
  return apiRequest<PlatformSelfCheckReport>('/admin/settings/platform/self-check', {
    method: 'POST',
    requiredPermission: PLATFORM_READ_PERMISSION,
    skipForbiddenRedirect: true,
  });
}

export function deletePlatformField(field: string): Promise<PlatformDeleteResponse> {
  return apiRequest<PlatformDeleteResponse>(`/admin/settings/platform/${encodeURIComponent(field)}`, {
    method: 'DELETE',
    query: { confirm: true },
    requiredPermission: PLATFORM_READ_PERMISSION,
    skipForbiddenRedirect: true,
  });
}
