/**
 * 会话失效口径（TECH §43.2）：后端 401 SESSION_EXPIRED 通过 details.reason 区分：
 * - absolute_expired：登录状态最长 8 小时到期；
 * - revoked / account_disabled：会话已失效（退出登录、改密踢出、停用等）。
 * 前端仅按 reason 选择文案与登录页提示，不再出现「30 分钟」「闲置」表述。
 */

export type UnauthorizedRouteReason = 'session_expired' | 'session_invalid' | 'unauthorized';

export interface UnauthorizedLike {
  code?: string | null;
  details?: Record<string, unknown> | null;
}

export interface UnauthorizedDecision {
  routeReason: UnauthorizedRouteReason;
  toast: string;
}

export const SESSION_EXPIRED_TOAST = '登录状态已到期，请重新登录';
export const SESSION_INVALID_TOAST = '登录状态已失效，请重新登录';

export const LOGIN_EXPIRED_NOTICE = '登录状态已到期，请重新登录。登录成功后将返回原页面。';
export const LOGIN_INVALID_NOTICE = '登录状态已失效，请重新登录。登录成功后将返回原页面。';
export const LOGIN_UNAUTHORIZED_NOTICE = '请先使用后台子账号登录。';

export function sessionExpiredReasonOf(details: Record<string, unknown> | null | undefined): string {
  const reason = details?.reason;
  return typeof reason === 'string' ? reason.trim() : '';
}

export function isSessionInvalidReason(reason: string): boolean {
  return reason === 'revoked' || reason === 'account_disabled';
}

/** 将接口 401 错误归类为登录页 reason 与全局 toast 文案。 */
export function classifyUnauthorized(err: UnauthorizedLike | null | undefined): UnauthorizedDecision {
  const code = err?.code || '';
  if (code === 'SESSION_EXPIRED') {
    const reason = sessionExpiredReasonOf(err?.details);
    if (isSessionInvalidReason(reason)) {
      return { routeReason: 'session_invalid', toast: SESSION_INVALID_TOAST };
    }
    return { routeReason: 'session_expired', toast: SESSION_EXPIRED_TOAST };
  }
  return { routeReason: 'unauthorized', toast: SESSION_INVALID_TOAST };
}

/** 登录页按 query.reason（优先，含 details.reason 原始值）再按 code 回退计算顶部提示文案。 */
export function loginExpiredNotice(query: Record<string, unknown>): string {
  const reason = String(query.reason || '').trim();
  const code = String(query.code || '').trim();
  if (reason === 'session_expired' || reason === 'absolute_expired') return LOGIN_EXPIRED_NOTICE;
  if (reason === 'session_invalid' || isSessionInvalidReason(reason)) return LOGIN_INVALID_NOTICE;
  if (reason === 'unauthorized') return LOGIN_UNAUTHORIZED_NOTICE;
  if (code === 'SESSION_EXPIRED') return LOGIN_EXPIRED_NOTICE;
  if (code === 'UNAUTHORIZED') return LOGIN_UNAUTHORIZED_NOTICE;
  return '';
}
