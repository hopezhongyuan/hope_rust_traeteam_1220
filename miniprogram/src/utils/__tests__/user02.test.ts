import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { formatCount, formatSignedPointsText, formatSignedYuanText, formatYuanText, mpUserErrorMessage, validateAvatarMeta, validateNicknameInput } from '../userFormat';
import { fetchPointViewPage } from '../ledgerPage';
import { MpApiError, setRawRequest } from '../../api/request';
import { clearSession, getAccessToken, saveSession } from '../session';
import { readFileSync } from 'node:fs';
import { fetchMpMe, refreshSessionToken, updateMpProfile } from '../../api/user';
import { PROFILE_VERSION_CONFLICT_MESSAGE } from '../userFormat';
import type { MpUserProfile, PointLedgerListResponse } from '../../types';
import { formatBeijingDateTime } from '../time';

function makeProfile(userNo = 'U100001', nickname = '小满'): MpUserProfile {
  return {
    version: 1,
    user_no: userNo,
    nickname,
    avatar_url: '/assets/default-avatar.png',
    avatar_is_default: true,
    phone_masked: '138****6621',
    level_value: 1,
    level_name: '普通会员',
    status: 1,
    points: { balance: 0, total_earned: 0, total_spent: 0 },
    balance: { balance_cents: 0, balance_yuan: '0.00' },
    profile_completed: false,
    need_profile: true,
    registered_at: '2026-12-25T00:00:00Z',
    last_login_at: null,
  };
}

describe('02 小程序校验与格式化', () => {
  it('昵称 trim 后 2–20 字，按 Unicode 字符数计算', () => {
    expect(validateNicknameInput('小').valid).toBe(false);
    expect(validateNicknameInput('  小满  ').valid).toBe(true);
    expect(validateNicknameInput('  小满  ').value).toBe('小满');
    expect(validateNicknameInput('字'.repeat(20)).valid).toBe(true);
    expect(validateNicknameInput('字'.repeat(21)).valid).toBe(false);
    expect(validateNicknameInput('🌱🌱').valid).toBe(true);
  });

  it('头像类型与 2MB 上限校验', () => {
    expect(validateAvatarMeta('a.png', 1024).valid).toBe(true);
    expect(validateAvatarMeta('a.jpeg', 2 * 1024 * 1024).valid).toBe(true);
    expect(validateAvatarMeta('a.webp', 100).valid).toBe(true);
    expect(validateAvatarMeta('a.gif', 100).valid).toBe(false);
    expect(validateAvatarMeta('a.txt', 100).valid).toBe(false);
    expect(validateAvatarMeta('a.png', 3 * 1024 * 1024).error).toContain('2MB');
    expect(validateAvatarMeta('a.png', 0).valid).toBe(false);
  });

  it('金额、积分与时间格式化', () => {
    expect(formatCount(1320)).toBe('1,320');
    expect(formatYuanText(8640)).toBe('¥86.40');
    expect(formatSignedYuanText(1250)).toBe('+¥12.50');
    expect(formatSignedYuanText(-1250)).toBe('−¥12.50');
    expect(formatSignedPointsText(-40)).toBe('−40');
    expect(formatBeijingDateTime('2026-12-18T12:14:00Z')).toBe('2026-12-18 20:14:00');
  });

  it('登录与资料错误码映射为可读文案且不暴露内部细节', () => {
    expect(mpUserErrorMessage(new MpApiError(401, 'CODE_INVALID', 'x'))).toContain('重新');
    expect(mpUserErrorMessage(new MpApiError(400, 'PHONE_AUTH_FAILED', 'x'))).toContain('手机号授权');
    expect(mpUserErrorMessage(new MpApiError(403, 'ACCOUNT_DISABLED', 'x'))).toContain('联系客服');
    expect(mpUserErrorMessage(new MpApiError(409, 'PHONE_BOUND_OTHER', 'x'))).toContain('换绑');
    expect(mpUserErrorMessage(new MpApiError(409, 'VERSION_CONFLICT', 'x'))).toBe(PROFILE_VERSION_CONFLICT_MESSAGE);
    expect(mpUserErrorMessage(new MpApiError(0, 'NETWORK_ERROR', 'x'))).toContain('网络');
  });
});

describe('积分流水筛选与分页（每页 20）', () => {
  function pageOf(all: PointLedgerListResponse['items'], page: number, hasMoreCount = false) {
    const slice = all.slice((page - 1) * 20, page * 20);
    const total = hasMoreCount ? all.length : all.length;
    return Promise.resolve({
      items: slice,
      total,
      page,
      page_size: 20,
      has_more: (page - 1) * 20 + slice.length < total,
      account: { balance: 1280, total_earned: 1500, total_spent: 220 },
    });
  }

  it('25 条流水首屏 20 条，下一页 5 条且无更多', async () => {
    const all = Array.from({ length: 25 }, (_, i) => ({
      id: 25 - i,
      user_id: 1,
      biz_type: 'payment_rebate',
      change_amount: 10,
      balance_after: 250 - i * 10,
      biz_id: `B-${25 - i}`,
      idempotency_key: `k-${25 - i}`,
      remark: null,
      created_at: '2026-12-18T12:14:00Z',
    }));
    const p1 = await fetchPointViewPage((p) => pageOf(all, p), 'all', 1);
    expect(p1.items).toHaveLength(20);
    expect(p1.hasMore).toBe(true);
    const p2 = await fetchPointViewPage((p) => pageOf(all, p), 'all', 2);
    expect(p2.items).toHaveLength(5);
    expect(p2.hasMore).toBe(false);
  });

  it('获得/消耗筛选跨后端页凑满 20 条且保持顺序', async () => {
    const all = Array.from({ length: 50 }, (_, i) => ({
      id: 50 - i,
      user_id: 1,
      biz_type: 'payment_rebate',
      change_amount: i % 2 === 0 ? 50 : -20,
      balance_after: 1000 - i * 10,
      biz_id: `B-${i}`,
      idempotency_key: `k-${i}`,
      remark: null,
      created_at: '2026-12-18T12:14:00Z',
    }));
    const earn1 = await fetchPointViewPage((p) => pageOf(all, p), 'earn', 1);
    expect(earn1.items).toHaveLength(20);
    expect(earn1.items.every((i) => i.change_amount > 0)).toBe(true);
    expect(earn1.hasMore).toBe(true);
    const earn2 = await fetchPointViewPage((p) => pageOf(all, p), 'earn', 2);
    expect(earn2.items).toHaveLength(5);
    expect(earn2.hasMore).toBe(false);
    const spend1 = await fetchPointViewPage((p) => pageOf(all, p), 'spend', 1);
    expect(spend1.items.every((i) => i.change_amount < 0)).toBe(true);
  });
});

describe('O-02-04 默认头像静态资源', () => {
  it('Web 与小程序静态目录存在同一张 96x96 小体积 PNG（无文字/emoji 块）', () => {
    const mpPng = readFileSync(new URL('../../assets/default-avatar.png', import.meta.url));
    const webPng = readFileSync(new URL('../../../../admin-web/public/assets/default-avatar.png', import.meta.url));
    expect(mpPng.subarray(0, 8)).toEqual(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]));
    expect(mpPng.readUInt32BE(16)).toBe(96);
    expect(mpPng.readUInt32BE(20)).toBe(96);
    expect(mpPng.length).toBeLessThan(5 * 1024);
    expect(webPng.equals(mpPng)).toBe(true);
    // 仅包含 IHDR / IDAT / IEND，不内嵌文本或 emoji 元数据。
    let offset = 8;
    const chunkTypes: string[] = [];
    while (offset < mpPng.length) {
      const length = mpPng.readUInt32BE(offset);
      chunkTypes.push(mpPng.subarray(offset + 4, offset + 8).toString('ascii'));
      offset += 12 + length;
    }
    expect(chunkTypes).toEqual(['IHDR', 'IDAT', 'IEND']);
  });
});

describe('C 端令牌存储、单飞刷新与禁用清理', () => {
  const store = new Map<string, string>();

  beforeEach(() => {
    store.clear();
    vi.stubGlobal('wx', {
      getStorageSync: (k: string) => store.get(k) || '',
      setStorageSync: (k: string, v: string) => store.set(k, String(v)),
      removeStorageSync: (k: string) => store.delete(k),
    });
    saveSession('token-old', '2027-01-01T00:00:00Z', makeProfile());
  });

  afterEach(() => {
    setRawRequest(null);
    vi.unstubAllGlobals();
  });

  it('401 触发单飞 refresh 轮换 token 并用新 token 重试原请求', async () => {
    let refreshCalls = 0;
    setRawRequest(async ({ url, method, header }) => {
      const auth = header?.Authorization || '';
      if (url.includes('/mp/auth/refresh')) {
        refreshCalls += 1;
        await new Promise((r) => setTimeout(r, 20));
        expect(auth).toBe('Bearer token-old');
        return { statusCode: 200, data: { token: 'token-new', expires_at: '2027-01-02T00:00:00Z', user: makeProfile('U100001', '新昵称') } };
      }
      if (url.includes('/mp/me') && method === 'GET') {
        if (auth === 'Bearer token-new') return { statusCode: 200, data: makeProfile('U100001', '新昵称') };
        return { statusCode: 401, data: { code: 'SESSION_EXPIRED', message: '登录态已失效' } };
      }
      return { statusCode: 404, data: {} };
    });

    const [a, b] = await Promise.all([fetchMpMe(), fetchMpMe()]);
    expect(a.nickname).toBe('新昵称');
    expect(b.nickname).toBe('新昵称');
    expect(refreshCalls).toBe(1);
    expect(getAccessToken()).toBe('token-new');
  });

  it('资料保存透传可选 version 乐观锁字段', async () => {
    const requests: Array<{ method: string; data?: Record<string, unknown> }> = [];
    setRawRequest(async ({ url, method, data }) => {
      if (url.includes('/mp/me/profile') && method === 'PUT') {
        requests.push({ method, data });
        return { statusCode: 200, data: { ...makeProfile('U100001', '新昵称'), version: 5 } };
      }
      return { statusCode: 404, data: {} };
    });
    const updated = await updateMpProfile({ nickname: '新昵称', version: 4 });
    expect(updated.version).toBe(5);
    expect(requests).toEqual([{ method: 'PUT', data: { nickname: '新昵称', version: 4 } }]);
  });

  it('禁用用户返回 ACCOUNT_DISABLED 时清除本地 token 且不返回业务数据', async () => {
    setRawRequest(async ({ url }) => {
      if (url.includes('/mp/auth/refresh')) {
        return { statusCode: 403, data: { code: 'ACCOUNT_DISABLED', message: '账号已被禁用' } };
      }
      return { statusCode: 403, data: { code: 'ACCOUNT_DISABLED', message: '账号已被禁用' } };
    });
    await expect(fetchMpMe()).rejects.toMatchObject({ statusCode: 403, code: 'ACCOUNT_DISABLED' });
    expect(getAccessToken()).toBe('');
  });

  it('刷新遇到网络异常（statusCode 0）时保留本地 token 供弱网重试', async () => {
    setRawRequest(async ({ url }) => {
      if (url.includes('/mp/auth/refresh')) {
        return { statusCode: 0, data: {} };
      }
      return { statusCode: 401, data: { code: 'UNAUTHORIZED', message: '未登录' } };
    });
    await expect(refreshSessionToken()).rejects.toBeTruthy();
    expect(getAccessToken()).toBe('token-old');
    clearSession();
  });
});
