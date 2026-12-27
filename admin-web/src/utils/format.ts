const CODE_RE = /^[A-Za-z0-9_-]{4,32}$/;

export function formatCents(cents: number | null | undefined): string {
  if (cents === null || cents === undefined || !Number.isFinite(cents)) return '未定价';
  const neg = cents < 0;
  const abs = Math.abs(Math.trunc(cents));
  const yuan = Math.floor(abs / 100);
  const frac = abs % 100;
  const grouped = String(yuan).replace(/\B(?=(\d{3})+(?!\d))/g, ',');
  return `${neg ? '-' : ''}¥${grouped}.${String(frac).padStart(2, '0')}`;
}

export function formatPriceRange(
  min: number | null | undefined,
  max: number | null | undefined,
): string {
  if (min === null || min === undefined) return '未定价';
  if (max === null || max === undefined || min === max) return formatCents(min);
  return `${formatCents(min)}–${formatCents(max)}`;
}

/** 严格解析人民币元字符串为整数分，禁止浮点误差与多于两位小数。 */
export function yuanToCents(raw: string): number | null {
  const value = raw.trim();
  if (!/^\d{1,7}(\.\d{1,2})?$/.test(value)) return null;
  const [yuanPart, fracPart = ''] = value.split('.');
  const yuan = Number.parseInt(yuanPart, 10);
  if (yuan > 9_999_999) return null;
  const frac = Number.parseInt(fracPart.padEnd(2, '0') || '0', 10);
  const cents = yuan * 100 + frac;
  return cents >= 1 && cents <= 999_999_999 ? cents : null;
}

export function centsToYuanInput(cents: number | null | undefined): string {
  if (cents === null || cents === undefined) return '';
  return `${Math.floor(cents / 100)}.${String(cents % 100).padStart(2, '0')}`;
}

export function isValidBusinessCode(code: string): boolean {
  return CODE_RE.test(code.trim());
}

const dtfShort = new Intl.DateTimeFormat('zh-CN', {
  timeZone: 'Asia/Shanghai',
  month: '2-digit',
  day: '2-digit',
  hour: '2-digit',
  minute: '2-digit',
  hour12: false,
});

const dtfFull = new Intl.DateTimeFormat('zh-CN', {
  timeZone: 'Asia/Shanghai',
  year: 'numeric',
  month: '2-digit',
  day: '2-digit',
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
  hour12: false,
});

function partsToRecord(date: Date): Record<string, string> {
  const out: Record<string, string> = {};
  for (const part of dtfShort.formatToParts(date)) out[part.type] = part.value;
  return out;
}

export function formatShortTime(iso: string | null | undefined): string {
  if (!iso) return '—';
  const ts = Date.parse(iso);
  if (Number.isNaN(ts)) return '—';
  const parts = partsToRecord(new Date(ts));
  return `${parts.month}-${parts.day} ${parts.hour === '24' ? '00' : parts.hour}:${parts.minute}`;
}

export function formatFullTime(iso: string | null | undefined): string {
  if (!iso) return '—';
  const ts = Date.parse(iso);
  if (Number.isNaN(ts)) return '—';
  return dtfFull.format(new Date(ts)).replace(/\//g, '-');
}

export function isoToBeijingInput(iso: string | null | undefined): string {
  if (!iso) return '';
  const ts = Date.parse(iso);
  if (Number.isNaN(ts)) return '';
  return new Date(ts + 8 * 3600_000).toISOString().slice(0, 16);
}

/** 将北京时间 YYYY-MM-DDTHH:mm 转为 UTC ISO。 */
export function beijingInputToIso(local: string): string | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})$/.exec(local.trim());
  if (!m) return null;
  const [, y, mo, d, h, mi] = m.map(Number);
  if (mo < 1 || mo > 12 || h > 23 || mi > 59) return null;
  const utcMs = Date.UTC(y, mo - 1, d, h, mi) - 8 * 3600_000;
  const check = new Date(utcMs + 8 * 3600_000);
  if (
    check.getUTCFullYear() !== y ||
    check.getUTCMonth() !== mo - 1 ||
    check.getUTCDate() !== d ||
    check.getUTCHours() !== h
  ) {
    return null;
  }
  return new Date(utcMs).toISOString();
}

export function beijingInputAfterMinutes(minutes: number): string {
  return new Date(Date.now() + 8 * 3600_000 + minutes * 60_000).toISOString().slice(0, 16);
}

export function beijingTodayAt(hour: number, addDays = 0): string {
  const now = new Date(Date.now() + 8 * 3600_000 + addDays * 86_400_000);
  now.setUTCHours(hour, 0, 0, 0);
  return now.toISOString().slice(0, 16);
}

export function dayStartIso(dateStr: string): string | undefined {
  const ms = Date.parse(`${dateStr}T00:00:00+08:00`);
  return Number.isNaN(ms) ? undefined : new Date(ms).toISOString();
}

export function dayEndIso(dateStr: string): string | undefined {
  const ms = Date.parse(`${dateStr}T23:59:59.999+08:00`);
  return Number.isNaN(ms) ? undefined : new Date(ms).toISOString();
}

export function plainTextFromHtml(html: string): string {
  return html
    .replace(/<[^>]*>/g, ' ')
    .replace(/&nbsp;/gi, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

export function isRichHtmlEmpty(html: string): boolean {
  return !plainTextFromHtml(html) && !/<img\b/i.test(html);
}

/** 商品「每人限购」输入校验：0 表示不限，1–9999 为限购件数，仅接受整数。 */
export function parsePurchaseLimitInput(raw: string): { ok: boolean; value: number; error: string } {
  const value = String(raw || '').trim();
  if (!/^\d{1,4}$/.test(value)) {
    return { ok: false, value: 0, error: '每人限购需为 0–9999 的整数（0 表示不限）' };
  }
  const n = Number(value);
  if (!Number.isInteger(n) || n < 0 || n > 9999) {
    return { ok: false, value: 0, error: '每人限购需为 0–9999 的整数（0 表示不限）' };
  }
  return { ok: true, value: n, error: '' };
}
