import { MpApiError, rawApiRequest } from './request';
import { clearSession, getAccessToken, saveSession } from '../utils/session';
import type {
  AvatarTicketResponse,
  BalanceLedgerListResponse,
  MpLoginRequestBody,
  MpLoginResponse,
  MpRefreshResponse,
  MpUserProfile,
  PointLedgerListResponse,
} from '../types';

let refreshInflight: Promise<string> | null = null;

/** 单飞刷新令牌：轮换后旧令牌立即失效，避免并发请求各自刷新互相顶掉。 */
export function refreshSessionToken(): Promise<string> {
  if (!refreshInflight) {
    refreshInflight = (async () => {
      const current = getAccessToken();
      if (!current) throw new MpApiError(401, 'UNAUTHORIZED', '未登录或缺少会话令牌');
      try {
        const res = await rawApiRequest<MpRefreshResponse>('/mp/auth/refresh', {
          method: 'POST',
          token: current,
        });
        saveSession(res.token, res.expires_at, res.user);
        return res.token;
      } catch (err) {
        // 仅在服务端明确拒绝（401/403）时清除本地登录态；弱网/超时不清除，允许稍后重试。
        if (err instanceof MpApiError && (err.statusCode === 401 || err.statusCode === 403)) {
          clearSession();
        }
        throw err;
      }
    })().finally(() => {
      refreshInflight = null;
    });
  }
  return refreshInflight;
}

export async function authApiRequest<T>(
  path: string,
  options: {
    method?: 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';
    query?: Record<string, string | number | boolean | undefined>;
    data?: Record<string, unknown>;
  } = {},
  canRetry = true,
): Promise<T> {
  const token = getAccessToken();
  if (!token) throw new MpApiError(401, 'UNAUTHORIZED', '未登录，请先登录');
  try {
    return await rawApiRequest<T>(path, { ...options, token });
  } catch (err) {
    if (err instanceof MpApiError) {
      if (err.code === 'ACCOUNT_DISABLED') {
        clearSession();
        throw err;
      }
      if (err.statusCode === 401 && canRetry) {
        try {
          await refreshSessionToken();
        } catch (refreshErr) {
          if (refreshErr instanceof MpApiError && refreshErr.code === 'ACCOUNT_DISABLED') throw refreshErr;
          if (refreshErr instanceof MpApiError && refreshErr.statusCode === 401) throw refreshErr;
          // 刷新遇到网络错误：保留本地 token，向上抛可重试错误
          throw refreshErr;
        }
        return authApiRequest<T>(path, options, false);
      }
      if (err.statusCode === 401) clearSession();
    }
    throw err;
  }
}

export function mpLogin(body: MpLoginRequestBody): Promise<MpLoginResponse> {
  return rawApiRequest<MpLoginResponse>('/mp/auth/login', {
    method: 'POST',
    data: body as unknown as Record<string, unknown>,
  });
}

export function mpLogout(): Promise<{ logged_out: boolean }> {
  const token = getAccessToken();
  if (!token) {
    clearSession();
    return Promise.resolve({ logged_out: true });
  }
  return rawApiRequest<{ logged_out: boolean }>('/mp/auth/logout', { method: 'POST', token })
    .catch(() => ({ logged_out: true }))
    .finally(() => clearSession());
}

export function fetchMpMe(): Promise<MpUserProfile> {
  return authApiRequest<MpUserProfile>('/mp/me', { method: 'GET' });
}

export function updateMpProfile(body: {
  nickname?: string;
  avatar_object_key?: string;
  version?: number;
}): Promise<MpUserProfile> {
  return authApiRequest<MpUserProfile>('/mp/me/profile', {
    method: 'PUT',
    data: body as unknown as Record<string, unknown>,
  });
}

export function createAvatarTicket(body: {
  filename: string;
  size_bytes: number;
  mime?: string;
}): Promise<AvatarTicketResponse> {
  return authApiRequest<AvatarTicketResponse>('/mp/me/avatar-ticket', {
    method: 'POST',
    data: body as unknown as Record<string, unknown>,
  });
}

/** OSS PostObject 直传：headers 为 PostObject 表单字段，文件字段名固定 file。 */
export function uploadAvatarToOss(ticket: AvatarTicketResponse, filePath: string): Promise<void> {
  return new Promise<void>((resolve, reject) => {
    wx.uploadFile({
      url: ticket.upload_url,
      filePath,
      name: 'file',
      formData: ticket.headers as unknown as Record<string, string>,
      success: (res) => {
        if (res.statusCode >= 200 && res.statusCode < 300) resolve();
        else reject(new MpApiError(res.statusCode || 502, 'AVATAR_UPLOAD_FAILED', '头像直传 OSS 失败，请重试或更换头像'));
      },
      fail: () => reject(new MpApiError(0, 'NETWORK_ERROR', '头像上传网络异常，请检查网络后重试')),
    });
  });
}

export function fetchMpPointLedger(query: {
  page: number;
  page_size?: number;
  biz_type?: string;
}): Promise<PointLedgerListResponse> {
  return authApiRequest<PointLedgerListResponse>('/mp/me/points/ledger', {
    method: 'GET',
    query: { page: query.page, page_size: query.page_size ?? 20, biz_type: query.biz_type || undefined },
  });
}

export function fetchMpBalanceLedger(query: {
  page: number;
  page_size?: number;
  biz_type?: string;
}): Promise<BalanceLedgerListResponse> {
  return authApiRequest<BalanceLedgerListResponse>('/mp/me/balance/ledger', {
    method: 'GET',
    query: { page: query.page, page_size: query.page_size ?? 20, biz_type: query.biz_type || undefined },
  });
}

export function requestWxLoginCode(): Promise<string> {
  return new Promise<string>((resolve, reject) => {
    wx.login({
      timeout: 10000,
      success: (res) => {
        if (res.code) resolve(res.code);
        else reject(new MpApiError(401, 'CODE_INVALID', '未获取到微信登录凭证，请重试'));
      },
      fail: () => reject(new MpApiError(0, 'NETWORK_ERROR', '微信登录凭证获取失败，请检查网络后重试')),
    });
  });
}

export interface LocalFileMeta {
  size: number;
  filename: string;
}

export function getLocalFileInfo(
  filePath: string,
  hint?: { fileName?: string; fileType?: string },
): Promise<LocalFileMeta> {
  const fallbackName = (() => {
    if (hint?.fileName && hint.fileName.includes('.')) return hint.fileName;
    const seg = filePath.split('?')[0].split('/').pop() || '';
    if (/\.(jpe?g|png|webp)$/i.test(seg)) return seg;
    const byMime: Record<string, string> = { 'image/png': 'png', 'image/webp': 'webp', 'image/jpeg': 'jpg' };
    const ext = (hint?.fileType && byMime[hint.fileType]) || 'jpg';
    return `${seg || 'avatar'}.${ext}`;
  })();
  return new Promise<LocalFileMeta>((resolve) => {
    try {
      const fs = wx.getFileSystemManager();
      if (fs && typeof fs.getFileInfo === 'function') {
        fs.getFileInfo({
          filePath,
          success: (res: { size: number }) => resolve({ size: res.size, filename: fallbackName }),
          fail: () => resolve({ size: 0, filename: fallbackName }),
        });
        return;
      }
    } catch {
      // fallback below
    }
    resolve({ size: 0, filename: fallbackName });
  });
}
