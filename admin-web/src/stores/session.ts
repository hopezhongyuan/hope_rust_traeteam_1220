import { computed, reactive } from 'vue';
import type { AdminProfile, LoginResponse, MeResponse } from '../api/types';
import { clearOtherUsersDrafts } from '../utils/sessionDraft';

const TOKEN_KEY = 'hope.admin.token';
const PROFILE_KEY = 'hope.admin.profile';

interface StoredProfile {
  user: AdminProfile;
  permissions: string[];
  expiresAt: string;
  mustChangePassword: boolean;
}

function storageOf(kind: 'local' | 'session'): Storage | null {
  try {
    if (typeof window === 'undefined') return null;
    return kind === 'local' ? window.localStorage : window.sessionStorage;
  } catch {
    return null;
  }
}

function readStorage(key: string): string | null {
  for (const kind of ['local', 'session'] as const) {
    try {
      const value = storageOf(kind)?.getItem(key);
      if (value !== null && value !== undefined) return value;
    } catch {
      // ignore storage failures and continue with the other source
    }
  }
  return null;
}

function writeStorage(key: string, value: string): void {
  try {
    storageOf('local')?.setItem(key, value);
  } catch {
    // ignore storage failures
  }
  // localStorage 为唯一会话存储来源，写新值后清理旧 sessionStorage 遗留
  try {
    storageOf('session')?.removeItem(key);
  } catch {
    // ignore storage failures
  }
}

function removeStorage(key: string): void {
  for (const kind of ['local', 'session'] as const) {
    try {
      storageOf(kind)?.removeItem(key);
    } catch {
      // ignore storage failures
    }
  }
}

/** 一次性迁移旧版 sessionStorage 会话到 localStorage，并删除旧值。 */
function migrateLegacySessionStorage(): void {
  const local = storageOf('local');
  const legacy = storageOf('session');
  if (!local || !legacy) return;
  for (const key of [TOKEN_KEY, PROFILE_KEY]) {
    try {
      const legacyValue = legacy.getItem(key);
      if (legacyValue === null) continue;
      if (local.getItem(key) === null) local.setItem(key, legacyValue);
      legacy.removeItem(key);
    } catch {
      // ignore storage failures
    }
  }
}

function isExpiredAt(expiresAt: string): boolean {
  if (!expiresAt) return false;
  const ts = Date.parse(expiresAt);
  return Number.isFinite(ts) && ts <= Date.now();
}

function readStoredProfile(): StoredProfile | null {
  const raw = readStorage(PROFILE_KEY);
  if (!raw) return null;
  try {
    const parsed = JSON.parse(raw) as StoredProfile;
    if (parsed && parsed.user && Array.isArray(parsed.permissions)) return parsed;
  } catch {
    // ignore malformed cache
  }
  return null;
}

migrateLegacySessionStorage();
let cached = readStoredProfile();
if (cached && isExpiredAt(cached.expiresAt)) {
  removeStorage(PROFILE_KEY);
  removeStorage(TOKEN_KEY);
  cached = null;
}

const baseState = reactive({
  token: readStorage(TOKEN_KEY) || '',
  expiresAt: cached?.expiresAt || '',
  user: (cached?.user ?? null) as AdminProfile | null,
  permissions: (cached?.permissions ? [...cached.permissions] : []) as string[],
  mustChangePassword: cached?.mustChangePassword ?? false,
  roleKey: 'anon',
  role: {
    operatorId: 0,
    name: '未登录',
    roleLabel: '未登录',
    avatar: '—',
    permissions: [] as string[],
  },
});

function syncDerived(): void {
  const user = baseState.user;
  baseState.roleKey = user ? `${user.id}:${user.role_id}` : 'anon';
  baseState.role = {
    operatorId: user?.id || 0,
    name: user?.name || '未登录',
    roleLabel: user ? (user.is_super ? '超级管理员 · 全部权限' : user.role_name) : '未登录',
    avatar: user ? user.name.trim().slice(0, 1) || '管' : '—',
    permissions: [...baseState.permissions],
  };
  if (baseState.user) {
    writeStorage(PROFILE_KEY, JSON.stringify({
      user: baseState.user,
      permissions: baseState.permissions,
      expiresAt: baseState.expiresAt,
      mustChangePassword: baseState.mustChangePassword,
    } satisfies StoredProfile));
  } else {
    removeStorage(PROFILE_KEY);
  }
}

syncDerived();

export interface PasswordModalState {
  open: boolean;
  forced: boolean;
  redirectPath: string | null;
}

export const passwordModalState = reactive<PasswordModalState>({
  open: false,
  forced: false,
  redirectPath: null,
});

export function openChangePassword(forced = false, redirectPath: string | null = null): void {
  passwordModalState.open = true;
  passwordModalState.forced = forced || baseState.mustChangePassword;
  passwordModalState.redirectPath = redirectPath;
}

export function closeChangePassword(): void {
  if (passwordModalState.forced || baseState.mustChangePassword) return;
  passwordModalState.open = false;
}

function persistToken(token: string): void {
  baseState.token = token;
  if (token) writeStorage(TOKEN_KEY, token);
  else removeStorage(TOKEN_KEY);
}

export function clearSessionLocal(): void {
  persistToken('');
  baseState.expiresAt = '';
  baseState.user = null;
  baseState.permissions = [];
  baseState.mustChangePassword = false;
  passwordModalState.open = false;
  passwordModalState.forced = false;
  passwordModalState.redirectPath = null;
  syncDerived();
}

interface AuthErrorBody {
  code?: string;
  message?: string;
  field?: string | null;
  details?: Record<string, unknown> | null;
}

export class SessionApiError extends Error {
  status: number;
  code: string;
  field?: string | null;
  details?: AuthErrorBody['details'];

  constructor(status: number, body: AuthErrorBody) {
    super(body.message || '请求失败，请稍后重试');
    this.status = status;
    this.code = body.code || 'UNKNOWN_ERROR';
    this.field = body.field;
    this.details = body.details;
  }
}

async function authFetch<T>(path: string, method: string, body?: unknown, withAuth = true): Promise<T> {
  const headers: Record<string, string> = { 'Content-Type': 'application/json' };
  if (withAuth && baseState.token) headers.Authorization = `Bearer ${baseState.token}`;
  let res: Response;
  try {
    res = await fetch(path, {
      method,
      headers,
      body: body !== undefined ? JSON.stringify(body) : undefined,
    });
  } catch {
    throw new SessionApiError(0, { code: 'NETWORK_ERROR', message: '网络连接失败，请稍后重试' });
  }
  const data = (await res.json().catch(() => ({}))) as T & AuthErrorBody;
  if (!res.ok) throw new SessionApiError(res.status, data || {});
  return data;
}

function applyProfile(user: AdminProfile, permissions: string[], mustChange: boolean): void {
  baseState.user = user;
  baseState.permissions = [...permissions];
  baseState.mustChangePassword = mustChange || Boolean(user.must_change_password);
  syncDerived();
}

function hasPermissionCode(permission: string): boolean {
  if (!baseState.user || !baseState.token || isExpiredAt(baseState.expiresAt)) return false;
  if (baseState.user.is_super) return true;
  return baseState.permissions.includes(permission);
}

export const session = Object.assign(baseState, {
  isAuthenticated: computed<boolean>(() => Boolean(baseState.token && baseState.user) && !isExpiredAt(baseState.expiresAt)),
  isSuperAdmin: computed<boolean>(() => Boolean(baseState.user?.is_super)),
  canWrite: computed<boolean>(() => hasPermissionCode('product:write')),
  canSchedule: computed<boolean>(() => hasPermissionCode('product:schedule')),
  canRoleWrite: computed<boolean>(() => hasPermissionCode('role:write')),
  canPlatformRead: computed<boolean>(() => hasPermissionCode('platform:read')),
  canInventoryRead: computed<boolean>(() => hasPermissionCode('inventory:read')),
  canInventoryIn: computed<boolean>(() => hasPermissionCode('inventory:in')),
  canInventoryOut: computed<boolean>(() => hasPermissionCode('inventory:out')),
  canInventoryStocktake: computed<boolean>(() => hasPermissionCode('inventory:stocktake')),
  canAssetRead: computed<boolean>(() => hasPermissionCode('asset:read')),
  canAssetUpload: computed<boolean>(() => hasPermissionCode('asset:upload')),
  canAssetManage: computed<boolean>(() => hasPermissionCode('asset:manage')),
  canUserRead: computed<boolean>(() => hasPermissionCode('user:read')),
  canUserWrite: computed<boolean>(() => hasPermissionCode('user:write')),
  canUserPhoneRead: computed<boolean>(() => hasPermissionCode('user:phone:read')),
  canOrderRead: computed<boolean>(() => hasPermissionCode('order:read')),
  canOrderShip: computed<boolean>(() => hasPermissionCode('order:ship')),
  canOrderRefund: computed<boolean>(() => hasPermissionCode('order:refund')),
  canOrderAfterSale: computed<boolean>(() => hasPermissionCode('order:aftersale')),
  canDistRead: computed<boolean>(() => hasPermissionCode('distribution:read')),
  canDistConfig: computed<boolean>(() => hasPermissionCode('distribution:config')),
  canDistManage: computed<boolean>(() => hasPermissionCode('distribution:manage')),
  canDistWithdraw: computed<boolean>(() => hasPermissionCode('distribution:withdraw')),
  canDecorationRead: computed<boolean>(() => hasPermissionCode('decoration:read')),
  canDecorationEdit: computed<boolean>(() => hasPermissionCode('decoration:edit')),
  canDecorationPublish: computed<boolean>(() => hasPermissionCode('decoration:publish')),
  canShopManage: computed<boolean>(() => hasPermissionCode('shop:manage')),
  canMarketingRead: computed<boolean>(() => hasPermissionCode('marketing:read')),
  canMarketingConfig: computed<boolean>(() => hasPermissionCode('marketing:config')),
  canMarketingCoupon: computed<boolean>(() => hasPermissionCode('marketing:coupon')),
  canMarketingCommunity: computed<boolean>(() => hasPermissionCode('marketing:community')),
  canAnalyticsRead: computed<boolean>(() => hasPermissionCode('analytics:read')),
  canAnalyticsExport: computed<boolean>(() => hasPermissionCode('analytics:export')),
  hasPermission(permission: string): boolean {
    return hasPermissionCode(permission);
  },
  applyLogin(resp: LoginResponse): void {
    persistToken(resp.token);
    baseState.expiresAt = resp.expires_at;
    applyProfile(resp.user, resp.permissions, resp.must_change_password);
    // 切换账号登录时清除其他账号的到期草稿（键含 userId，当前账号草稿保留）
    try {
      const storage = typeof window !== 'undefined' ? window.sessionStorage : null;
      if (storage && resp.user?.id) clearOtherUsersDrafts(resp.user.id, storage);
    } catch {
      // ignore storage failures
    }
  },
  applyMe(resp: MeResponse): void {
    if (typeof resp.expires_at === 'string' && resp.expires_at.trim()) {
      baseState.expiresAt = resp.expires_at.trim();
    }
    applyProfile(resp.user, resp.permissions, resp.user.must_change_password);
  },
  async fetchMe(): Promise<void> {
    const me = await authFetch<MeResponse>('/admin/auth/me', 'GET', undefined, true);
    session.applyMe(me);
  },
  async login(phone: string, password: string): Promise<LoginResponse> {
    const resp = await authFetch<LoginResponse>('/admin/auth/login', 'POST', { phone, password }, false);
    session.applyLogin(resp);
    return resp;
  },
  async logout(): Promise<void> {
    const token = baseState.token;
    clearSessionLocal();
    if (token) {
      try {
        await fetch('/admin/auth/logout', {
          method: 'POST',
          headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
        });
      } catch {
        // local session already cleared; backend session expiry will clean up
      }
    }
  },
});

export function authHeaders(): Record<string, string> {
  if (!baseState.token) return {};
  return { Authorization: `Bearer ${baseState.token}` };
}

export interface RestoreFailure {
  code: string;
  details: Record<string, unknown> | null;
}

let lastRestoreFailure: RestoreFailure | null = null;

/** 启动恢复会话失败时的 code/details，供 App 首次跳转登录页时按 reason 展示到期或失效提示。 */
export function getRestoreFailure(): RestoreFailure | null {
  return lastRestoreFailure;
}

export function clearRestoreFailure(): void {
  lastRestoreFailure = null;
}

export async function restoreSession(): Promise<void> {
  if (!baseState.token) return;
  try {
    await session.fetchMe();
    lastRestoreFailure = null;
  } catch (err) {
    const code = err instanceof SessionApiError ? err.code : '';
    const status = err instanceof SessionApiError ? err.status : 0;
    if (code === 'PASSWORD_CHANGE_REQUIRED' && baseState.user) {
      baseState.mustChangePassword = true;
      syncDerived();
      return;
    }
    if (status === 401 || status === 403) {
      lastRestoreFailure = err instanceof SessionApiError
        ? { code: err.code, details: (err.details as Record<string, unknown> | null | undefined) ?? null }
        : { code: '', details: null };
      clearSessionLocal();
    }
  }
}
