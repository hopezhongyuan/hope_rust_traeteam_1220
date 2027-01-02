import { formatBeijingDateTime, parseTimeMs } from './time';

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

export {
  isoToBeijingInput,
  beijingInputToIso,
  beijingInputAfterMinutes,
  beijingTodayAt,
  dayStartIso,
  dayEndIso,
  formatBeijingDateTime,
} from './time';

/** 统一展示格式：北京时间 YYYY-MM-DD HH:mm:ss。 */
export function formatFullTime(iso: string | null | undefined): string {
  return formatBeijingDateTime(iso);
}

/** 列表单行展示：北京时间 `YYYY-MM-DD HH:mm`（分钟精度，无效/空时间返回 `—`）。 */
export function formatBeijingMinute(input: string | number | Date | null | undefined, placeholder = '—'): string {
  const ms = parseTimeMs(input);
  if (ms === null) return placeholder;
  const d = new Date(ms + 8 * 3600 * 1000);
  const pad = (n: number) => (n < 10 ? `0${n}` : String(n));
  return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())} ${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}`;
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
