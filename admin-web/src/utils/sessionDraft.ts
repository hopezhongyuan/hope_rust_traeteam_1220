/**
 * 登录到期未保存草稿（交互稿 2.2.1 / TECH §43.2.7）：
 * - 仅存 sessionStorage，键 `hope.admin.draft:{userId}:{routeKey}`，随标签页关闭清理；
 * - 密码、原密码、新密码、支付密钥/私钥/证书、reauth 令牌、验证码等敏感字段一律不写入；
 * - 草稿超过 24 小时、保存成功、用户点击「丢弃」、切换账号登录时清除；
 * - 恢复只回填表单，绝不自动重放保存/支付/退款等写请求。
 */

export const DRAFT_PREFIX = 'hope.admin.draft:';
export const DRAFT_TTL_MS = 24 * 3600 * 1000;
export const DRAFT_SAVE_DEBOUNCE_MS = 800;

const SENSITIVE_KEY_RE =
  /(password|passwd|pwd|secret|private[_-]?key|certificate|cert|reauth|verify[_-]?code|captcha|token|old[_-]?password|new[_-]?password|原密码|旧密码|新密码|密码|密钥|私钥|证书|验证码|令牌)/i;

export interface SessionDraft<T = unknown> {
  savedAt: number;
  payload: T;
}

export function buildDraftKey(userId: number | string, routeKey: string): string {
  return `${DRAFT_PREFIX}${userId}:${routeKey}`;
}

function isSensitiveKey(key: string): boolean {
  return SENSITIVE_KEY_RE.test(key);
}

/** 递归剔除敏感字段（对象/数组），不修改入参。 */
export function stripSensitiveFields<T>(value: T): T {
  if (Array.isArray(value)) {
    return value.map((item) => stripSensitiveFields(item)) as unknown as T;
  }
  if (value && typeof value === 'object') {
    const out: Record<string, unknown> = {};
    for (const [key, raw] of Object.entries(value as Record<string, unknown>)) {
      if (isSensitiveKey(key)) continue;
      out[key] = stripSensitiveFields(raw);
    }
    return out as T;
  }
  return value;
}

function resolveStorage(storage?: Storage | null): Storage | null {
  if (storage !== undefined) return storage;
  try {
    return typeof window !== 'undefined' ? window.sessionStorage : null;
  } catch {
    return null;
  }
}

export function saveSessionDraft(
  userId: number | string | null | undefined,
  routeKey: string,
  payload: unknown,
  options: { storage?: Storage | null; now?: number } = {},
): boolean {
  const storage = resolveStorage(options.storage);
  if (!storage || !userId || !routeKey) return false;
  try {
    const record: SessionDraft = {
      savedAt: options.now ?? Date.now(),
      payload: stripSensitiveFields(payload),
    };
    storage.setItem(buildDraftKey(userId, routeKey), JSON.stringify(record));
    return true;
  } catch {
    return false;
  }
}

export function loadSessionDraft<T = unknown>(
  userId: number | string | null | undefined,
  routeKey: string,
  options: { storage?: Storage | null; now?: number } = {},
): SessionDraft<T> | null {
  const storage = resolveStorage(options.storage);
  if (!storage || !userId || !routeKey) return null;
  const key = buildDraftKey(userId, routeKey);
  try {
    const raw = storage.getItem(key);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as SessionDraft<T>;
    if (!parsed || typeof parsed.savedAt !== 'number' || !Number.isFinite(parsed.savedAt)) {
      storage.removeItem(key);
      return null;
    }
    const now = options.now ?? Date.now();
    if (now - parsed.savedAt > DRAFT_TTL_MS) {
      storage.removeItem(key);
      return null;
    }
    return parsed;
  } catch {
    try {
      storage.removeItem(key);
    } catch {
      // ignore storage failures
    }
    return null;
  }
}

export function clearSessionDraft(
  userId: number | string | null | undefined,
  routeKey: string,
  storage?: Storage | null,
): void {
  const store = resolveStorage(storage);
  if (!store || !userId || !routeKey) return;
  try {
    store.removeItem(buildDraftKey(userId, routeKey));
  } catch {
    // ignore storage failures
  }
}

/** 切换账号登录时清除其他账号的草稿，保留当前登录账号草稿。 */
export function clearOtherUsersDrafts(
  currentUserId: number | string | null | undefined,
  storage?: Storage | null,
): void {
  const store = resolveStorage(storage);
  if (!store) return;
  try {
    const keepPrefix = currentUserId ? `${DRAFT_PREFIX}${currentUserId}:` : '';
    const keys: string[] = [];
    for (let i = 0; i < store.length; i += 1) {
      const key = store.key(i);
      if (key && key.startsWith(DRAFT_PREFIX) && !key.startsWith(keepPrefix)) keys.push(key);
    }
    for (const key of keys) store.removeItem(key);
  } catch {
    // ignore storage failures
  }
}

/** 草稿保存时刻展示为北京时间 HH:mm。 */
export function formatDraftSavedTime(savedAt: number): string {
  if (!Number.isFinite(savedAt)) return '—';
  const d = new Date(savedAt + 8 * 3600 * 1000);
  const pad = (n: number) => (n < 10 ? `0${n}` : String(n));
  return `${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}`;
}
