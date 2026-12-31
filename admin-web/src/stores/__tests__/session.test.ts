import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { authHeaders, clearSessionLocal, session } from '../session';
import { apiRequest, onForbidden, onPasswordChangeRequired, onUnauthorized } from '../../api/client';

const jsonResponse = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

const TOKEN_KEY = 'hope.admin.token';
const PROFILE_KEY = 'hope.admin.profile';

function makeStorage(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear: () => map.clear(),
    getItem: (key: string) => (map.has(key) ? map.get(key) ?? null : null),
    key: (index: number) => Array.from(map.keys())[index] ?? null,
    removeItem: (key: string) => {
      map.delete(key);
    },
    setItem: (key: string, value: string) => {
      map.set(key, String(value));
    },
  };
}

function makeProfile(expiresInMs: number): Record<string, unknown> {
  return {
    user: {
      id: 9,
      name: '预览用户',
      phone_masked: '139****2222',
      role_id: 3,
      role_code: 'decoration_ops',
      role_name: '装修运营',
      is_super: false,
      status: 1,
      must_change_password: false,
      last_login_at: null,
      last_login_ip: null,
    },
    permissions: ['decoration:read', 'decoration:edit'],
    expiresAt: new Date(Date.now() + expiresInMs).toISOString(),
    mustChangePassword: false,
  };
}

function installStorages(local = makeStorage(), sessionStore = makeStorage()): { local: Storage; sessionStore: Storage } {
  vi.stubGlobal('window', { localStorage: local, sessionStorage: sessionStore });
  return { local, sessionStore };
}

describe('真实会话 store 与 API 客户端', () => {
  beforeEach(() => {
    clearSessionLocal();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    clearSessionLocal();
    vi.resetModules();
    onForbidden(null);
    onUnauthorized(null);
    onPasswordChangeRequired(null);
  });

  it('登录保存 Bearer 令牌并用于请求头，彻底移除伪造头', async () => {
    const fetchMock = vi.fn(async () =>
      jsonResponse(200, {
        token: 'real-session-token',
        expires_at: new Date(Date.now() + 8 * 3600_000).toISOString(),
        must_change_password: false,
        user: {
          id: 7,
          name: '林一',
          phone_masked: '139****1111',
          role_id: 2,
          role_code: 'product_ops',
          role_name: '商品运营',
          is_super: false,
          status: 1,
          must_change_password: false,
          last_login_at: null,
          last_login_ip: null,
        },
        permissions: ['product:write', 'asset:read'],
      }),
    );
    vi.stubGlobal('fetch', fetchMock);

    await session.login('13800000002', 'ProductOps1');
    expect(session.isAuthenticated).toBe(true);
    expect(session.hasPermission('product:write')).toBe(true);
    expect(session.hasPermission('role:write')).toBe(false);
    expect(session.canRoleWrite).toBe(false);

    const headers = authHeaders();
    expect(headers).toEqual({ Authorization: 'Bearer real-session-token' });
    expect(headers).not.toHaveProperty('x-operator-id');
    expect(headers).not.toHaveProperty('x-permissions');

    fetchMock.mockResolvedValueOnce(jsonResponse(200, { logged_out: true }));
    await session.logout();
    expect(session.isAuthenticated).toBe(false);
    expect(authHeaders()).toEqual({});
    const calls = fetchMock.mock.calls as unknown as Array<[string, RequestInit?]>;
    const logoutInit = calls[calls.length - 1]?.[1];
    expect(logoutInit?.headers).toMatchObject({ Authorization: 'Bearer real-session-token' });
  });

  it('401 触发统一未登录回调，403 区分强制改密与无权限跳转', async () => {
    session.applyLogin({
      token: 't-401',
      expires_at: new Date(Date.now() + 3600_000).toISOString(),
      must_change_password: false,
      user: {
        id: 8,
        name: '许知',
        phone_masked: '137****0000',
        role_id: 5,
        role_code: 'audit_readonly',
        role_name: '只读审计',
        is_super: false,
        status: 1,
        must_change_password: false,
        last_login_at: null,
        last_login_ip: null,
      },
      permissions: [],
    });

    const on401 = vi.fn();
    const on403 = vi.fn();
    const onPwd = vi.fn();
    onUnauthorized(on401);
    onForbidden(on403);
    onPasswordChangeRequired(onPwd);

    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(jsonResponse(401, { code: 'SESSION_EXPIRED', message: '会话已过期，请重新登录' }))
      .mockResolvedValueOnce(jsonResponse(403, { code: 'PASSWORD_CHANGE_REQUIRED', message: '首次登录需先修改密码' }))
      .mockResolvedValueOnce(jsonResponse(403, { code: 'FORBIDDEN', message: '无权限执行该操作' }));
    vi.stubGlobal('fetch', fetchMock);

    await expect(apiRequest('/admin/products/1')).rejects.toMatchObject({ status: 401 });
    expect(on401).toHaveBeenCalledTimes(1);

    await expect(apiRequest('/admin/products')).rejects.toMatchObject({ code: 'PASSWORD_CHANGE_REQUIRED' });
    expect(onPwd).toHaveBeenCalledTimes(1);
    expect(on403).not.toHaveBeenCalled();

    await expect(apiRequest('/admin/products', { method: 'POST' })).rejects.toMatchObject({ status: 403 });
    expect(on403).toHaveBeenCalledWith(expect.objectContaining({ code: 'FORBIDDEN' }), '/admin/products', 'product:write');
    expect(session.hasPermission('product:write')).toBe(false);
  });

  it('会话迁移到 localStorage：旧 sessionStorage 一次性迁移删除，新标签页与刷新均可读取', async () => {
    vi.resetModules();
    const { local, sessionStore } = installStorages();
    sessionStore.setItem(TOKEN_KEY, 'legacy-tab-token');
    sessionStore.setItem(PROFILE_KEY, JSON.stringify(makeProfile(3600_000)));

    const first = await import('../session');
    expect(first.session.isAuthenticated).toBe(true);
    expect(first.authHeaders()).toEqual({ Authorization: 'Bearer legacy-tab-token' });
    expect(local.getItem(TOKEN_KEY)).toBe('legacy-tab-token');
    expect(local.getItem(PROFILE_KEY)).toContain('预览用户');
    expect(sessionStore.getItem(TOKEN_KEY)).toBeNull();
    expect(sessionStore.getItem(PROFILE_KEY)).toBeNull();

    // 新标签页 / 刷新：仅共享 localStorage，新的 sessionStorage 为空
    vi.resetModules();
    const nextTabSession = makeStorage();
    vi.stubGlobal('window', { localStorage: local, sessionStorage: nextTabSession });
    const second = await import('../session');
    expect(second.session.isAuthenticated).toBe(true);
    expect(second.session.token).toBe('legacy-tab-token');
    expect(second.session.user?.name).toBe('预览用户');
    expect(second.session.hasPermission('decoration:edit')).toBe(true);
    expect(second.session.hasPermission('decoration:publish')).toBe(false);
    expect(nextTabSession.getItem(TOKEN_KEY)).toBeNull();
  });

  it('登录写入 localStorage 并清理旧 sessionStorage，退出后两种存储彻底清空', async () => {
    vi.resetModules();
    const { local, sessionStore } = installStorages();
    const mod = await import('../session');
    sessionStore.setItem(TOKEN_KEY, 'old-session-token');
    sessionStore.setItem(PROFILE_KEY, JSON.stringify(makeProfile(3600_000)));
    mod.session.applyLogin({
      token: 'new-local-token',
      expires_at: new Date(Date.now() + 3600_000).toISOString(),
      must_change_password: false,
      user: {
        id: 9,
        name: '预览用户',
        phone_masked: '139****2222',
        role_id: 3,
        role_code: 'decoration_ops',
        role_name: '装修运营',
        is_super: false,
        status: 1,
        must_change_password: false,
        last_login_at: null,
        last_login_ip: null,
      },
      permissions: ['decoration:read'],
    });
    expect(local.getItem(TOKEN_KEY)).toBe('new-local-token');
    expect(sessionStore.getItem(TOKEN_KEY)).toBeNull();
    expect(sessionStore.getItem(PROFILE_KEY)).toBeNull();

    sessionStore.setItem(TOKEN_KEY, 'legacy-residue');
    sessionStore.setItem(PROFILE_KEY, JSON.stringify(makeProfile(-1000)));
    const fetchMock = vi.fn(async () => jsonResponse(200, { logged_out: true }));
    vi.stubGlobal('fetch', fetchMock);
    await mod.session.logout();
    expect(mod.session.isAuthenticated).toBe(false);
    expect(mod.authHeaders()).toEqual({});
    for (const key of [TOKEN_KEY, PROFILE_KEY]) {
      expect(local.getItem(key)).toBeNull();
      expect(sessionStore.getItem(key)).toBeNull();
    }
  });

  it('过期会话在两处存储来源均清理，401/恢复失败同样清空两种来源', async () => {
    vi.resetModules();
    const { local, sessionStore } = installStorages();
    local.setItem(TOKEN_KEY, 'expired-local-token');
    local.setItem(PROFILE_KEY, JSON.stringify(makeProfile(-1000)));
    sessionStore.setItem(TOKEN_KEY, 'expired-legacy-token');
    sessionStore.setItem(PROFILE_KEY, JSON.stringify(makeProfile(3600_000)));
    const expiredMod = await import('../session');
    expect(expiredMod.session.isAuthenticated).toBe(false);
    expect(expiredMod.authHeaders()).toEqual({});
    for (const key of [TOKEN_KEY, PROFILE_KEY]) {
      expect(local.getItem(key)).toBeNull();
      expect(sessionStore.getItem(key)).toBeNull();
    }

    // 过期值仅存在于旧 sessionStorage 时，迁移后亦被判定过期并清空两种来源
    vi.resetModules();
    const second = installStorages();
    second.sessionStore.setItem(TOKEN_KEY, 'expired-session-token');
    second.sessionStore.setItem(PROFILE_KEY, JSON.stringify(makeProfile(-1000)));
    const expiredLegacy = await import('../session');
    expect(expiredLegacy.session.isAuthenticated).toBe(false);
    for (const key of [TOKEN_KEY, PROFILE_KEY]) {
      expect(second.local.getItem(key)).toBeNull();
      expect(second.sessionStore.getItem(key)).toBeNull();
    }

    // 恢复阶段 401：清空 localStorage 与 sessionStorage
    vi.resetModules();
    const third = installStorages();
    const mod = await import('../session');
    mod.session.applyLogin({
      token: 'will-401-token',
      expires_at: new Date(Date.now() + 3600_000).toISOString(),
      must_change_password: false,
      user: {
        id: 9,
        name: '预览用户',
        phone_masked: '139****2222',
        role_id: 3,
        role_code: 'decoration_ops',
        role_name: '装修运营',
        is_super: false,
        status: 1,
        must_change_password: false,
        last_login_at: null,
        last_login_ip: null,
      },
      permissions: [],
    });
    third.sessionStore.setItem(TOKEN_KEY, 'legacy-residue');
    vi.stubGlobal('fetch', vi.fn(async () => jsonResponse(401, { code: 'SESSION_EXPIRED', message: '会话已过期' })));
    await mod.restoreSession();
    expect(mod.session.isAuthenticated).toBe(false);
    for (const key of [TOKEN_KEY, PROFILE_KEY]) {
      expect(third.local.getItem(key)).toBeNull();
      expect(third.sessionStore.getItem(key)).toBeNull();
    }
  });
});
