import type { MpUserProfile } from '../types';

export const MP_TOKEN_KEY = 'hope.mp.token';
export const MP_EXPIRES_AT_KEY = 'hope.mp.expires_at';
export const MP_USER_KEY = 'hope.mp.user';

function storageGet(key: string): string {
  try {
    if (typeof wx === 'undefined' || typeof wx.getStorageSync !== 'function') return '';
    const val = wx.getStorageSync(key);
    return typeof val === 'string' ? val : val ? String(val) : '';
  } catch {
    return '';
  }
}

function storageSet(key: string, value: string): void {
  try {
    if (typeof wx === 'undefined' || typeof wx.setStorageSync !== 'function') return;
    wx.setStorageSync(key, value);
  } catch {
    // ignore storage quota / preview limitations
  }
}

function storageRemove(key: string): void {
  try {
    if (typeof wx === 'undefined' || typeof wx.removeStorageSync !== 'function') return;
    wx.removeStorageSync(key);
  } catch {
    // ignore
  }
}

export function getAccessToken(): string {
  return storageGet(MP_TOKEN_KEY);
}

export function getExpiresAt(): string {
  return storageGet(MP_EXPIRES_AT_KEY);
}

export function getCachedUser(): MpUserProfile | null {
  const raw = storageGet(MP_USER_KEY);
  if (!raw) return null;
  try {
    const parsed = JSON.parse(raw) as MpUserProfile;
    return parsed && parsed.user_no ? parsed : null;
  } catch {
    return null;
  }
}

export function saveSession(token: string, expiresAt: string, user: MpUserProfile): void {
  storageSet(MP_TOKEN_KEY, token);
  storageSet(MP_EXPIRES_AT_KEY, expiresAt || '');
  storageSet(MP_USER_KEY, JSON.stringify(user || null));
}

export function updateCachedUser(user: MpUserProfile): void {
  storageSet(MP_USER_KEY, JSON.stringify(user || null));
}

/** 仅清除令牌与缓存资料（如确认会话失效或退出登录）。 */
export function clearSession(): void {
  storageRemove(MP_TOKEN_KEY);
  storageRemove(MP_EXPIRES_AT_KEY);
  storageRemove(MP_USER_KEY);
}
