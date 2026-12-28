import { apiRequest } from './client';
import type {
  AccountCreateRequest,
  AccountCreateResponse,
  AccountListResponse,
  AccountUpdateRequest,
  AdminAccountItem,
  ChangePasswordResponse,
  LoginResponse,
  LogoutResponse,
  MeResponse,
  OperationLogDetail,
  OperationLogListResponse,
  PermissionTreeResponse,
  ResetPasswordResponse,
  RoleDetail,
  SelfResetRequest,
  SelfResetResponse,
  RoleListResponse,
} from './types';

export function apiLogin(phone: string, password: string): Promise<LoginResponse> {
  return apiRequest<LoginResponse>('/admin/auth/login', {
    method: 'POST',
    body: { phone, password },
    skipAuthRedirect: true,
    skipForbiddenRedirect: true,
  });
}

export function apiLogout(): Promise<LogoutResponse> {
  return apiRequest<LogoutResponse>('/admin/auth/logout', {
    method: 'POST',
    skipAuthRedirect: true,
    skipForbiddenRedirect: true,
  });
}

export function apiMe(): Promise<MeResponse> {
  return apiRequest<MeResponse>('/admin/auth/me', {
    skipAuthRedirect: true,
    skipForbiddenRedirect: true,
  });
}

export function apiChangePassword(oldPassword: string, newPassword: string): Promise<ChangePasswordResponse> {
  return apiRequest<ChangePasswordResponse>('/admin/auth/change-password', {
    method: 'POST',
    body: { old_password: oldPassword, new_password: newPassword },
    skipAuthRedirect: true,
    skipForbiddenRedirect: true,
  });
}

export function apiSelfReset(body: SelfResetRequest): Promise<SelfResetResponse> {
  return apiRequest<SelfResetResponse>('/admin/auth/self-reset', {
    method: 'POST',
    body,
    skipForbiddenRedirect: true,
  });
}

export function listAccounts(query: {
  keyword?: string;
  role_id?: number | '';
  status?: number | '';
  page?: number;
  page_size?: number;
}): Promise<AccountListResponse> {
  return apiRequest<AccountListResponse>('/admin/settings/accounts', { query });
}

export function getAccount(id: number): Promise<AdminAccountItem> {
  return apiRequest<AdminAccountItem>(`/admin/settings/accounts/${id}`);
}

export function createAccount(body: AccountCreateRequest): Promise<AccountCreateResponse> {
  return apiRequest<AccountCreateResponse>('/admin/settings/accounts', {
    method: 'POST',
    body,
    requiredPermission: 'role:write',
    skipForbiddenRedirect: true,
  });
}

export function updateAccount(id: number, body: AccountUpdateRequest): Promise<AdminAccountItem> {
  return apiRequest<AdminAccountItem>(`/admin/settings/accounts/${id}`, {
    method: 'PATCH',
    body,
    requiredPermission: 'role:write',
    skipForbiddenRedirect: true,
  });
}

export function disableAccount(id: number, reason: string, note?: string): Promise<AdminAccountItem> {
  return apiRequest<AdminAccountItem>(`/admin/settings/accounts/${id}/disable`, {
    method: 'POST',
    body: { reason, ...(note ? { note } : {}) },
    requiredPermission: 'role:write',
    skipForbiddenRedirect: true,
  });
}

export function enableAccount(id: number): Promise<AdminAccountItem> {
  return apiRequest<AdminAccountItem>(`/admin/settings/accounts/${id}/enable`, {
    method: 'POST',
    body: {},
    requiredPermission: 'role:write',
    skipForbiddenRedirect: true,
  });
}

export function resetAccountPassword(id: number, newPassword: string): Promise<ResetPasswordResponse> {
  return apiRequest<ResetPasswordResponse>(`/admin/settings/accounts/${id}/reset-password`, {
    method: 'POST',
    body: { new_password: newPassword },
    requiredPermission: 'role:write',
    skipForbiddenRedirect: true,
  });
}

export function unlockAccount(id: number, reason: string): Promise<AdminAccountItem> {
  return apiRequest<AdminAccountItem>(`/admin/settings/accounts/${id}/unlock`, {
    method: 'POST',
    body: { reason },
    requiredPermission: 'role:write',
    skipForbiddenRedirect: true,
  });
}

export function listRoles(): Promise<RoleListResponse> {
  return apiRequest<RoleListResponse>('/admin/settings/roles');
}

export function getRole(id: number): Promise<RoleDetail> {
  return apiRequest<RoleDetail>(`/admin/settings/roles/${id}`);
}

export function createRole(body: {
  name: string;
  code?: string;
  description?: string;
  permission_codes?: string[];
}): Promise<RoleDetail> {
  return apiRequest<RoleDetail>('/admin/settings/roles', {
    method: 'POST',
    body,
    requiredPermission: 'role:write',
    skipForbiddenRedirect: true,
  });
}

export function updateRole(id: number, body: { name?: string; description?: string }): Promise<RoleDetail> {
  return apiRequest<RoleDetail>(`/admin/settings/roles/${id}`, {
    method: 'PATCH',
    body,
    requiredPermission: 'role:write',
    skipForbiddenRedirect: true,
  });
}

export function deleteRole(id: number): Promise<{ id: number; deleted: boolean }> {
  return apiRequest<{ id: number; deleted: boolean }>(`/admin/settings/roles/${id}`, {
    method: 'DELETE',
    requiredPermission: 'role:write',
    skipForbiddenRedirect: true,
  });
}

export function saveRolePermissions(id: number, permissionCodes: string[]): Promise<RoleDetail> {
  return apiRequest<RoleDetail>(`/admin/settings/roles/${id}/permissions`, {
    method: 'PUT',
    body: { permission_codes: permissionCodes },
    requiredPermission: 'role:write',
    skipForbiddenRedirect: true,
  });
}

export function getPermissionTree(): Promise<PermissionTreeResponse> {
  return apiRequest<PermissionTreeResponse>('/admin/settings/permissions');
}

export function listLogs(query: {
  actor?: string;
  module?: string;
  action?: string;
  result?: string;
  from?: string;
  to?: string;
  page?: number;
  page_size?: number;
}): Promise<OperationLogListResponse> {
  return apiRequest<OperationLogListResponse>('/admin/settings/logs', { query });
}

export function getLog(id: number): Promise<OperationLogDetail> {
  return apiRequest<OperationLogDetail>(`/admin/settings/logs/${id}`);
}
