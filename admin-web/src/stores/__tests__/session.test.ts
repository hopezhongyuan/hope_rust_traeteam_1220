import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { authHeaders, clearSessionLocal, session } from '../session';
import { apiRequest, onForbidden, onPasswordChangeRequired, onUnauthorized } from '../../api/client';

const jsonResponse = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

describe('真实会话 store 与 API 客户端', () => {
  beforeEach(() => {
    clearSessionLocal();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    clearSessionLocal();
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
});
