// 本文件由 scripts/sync-shared-time.mjs 从 shared/time.ts 自动生成，请勿直接修改。
/**
 * 口径 A（TIME-A）统一时间层（admin-web 与 miniprogram 共用同一套规则）。
 * - 时间点解析后按固定 +08:00 换算，不使用运行环境本地时区，也不依赖 Intl 时区数据；
 * - 展示格式统一为北京时间 `YYYY-MM-DD HH:mm:ss`（空值/非法值默认 `—`）；
 * - 接口 ISO 格式为 `YYYY-MM-DDTHH:mm:ss+08:00`；
 * - 输入控件与筛选日界转换（`YYYY-MM-DDTHH:mm` / 自然日 `YYYY-MM-DD`）同样收口在此。
 * 仅使用 ES2020 基础能力，兼容微信小程序原生运行时与浏览器。
 */

export const BEIJING_OFFSET_MS = 8 * 3600 * 1000;

export type TimeInput = string | number | Date | null | undefined;

function pad2(n: number): string {
  return n < 10 ? `0${n}` : String(n);
}

/**
 * 解析时间点为 Unix 毫秒（number 入参按毫秒处理）。
 * - 带 `Z` 或 `±HH:mm` 偏移的字符串按 RFC3339 解析；
 * - 无时区后缀的 `YYYY-MM-DD HH:mm[:ss]` / `YYYY-MM-DDTHH:mm[:ss]` 按北京时间（+08:00）解释，
 *   避免被 `Date.parse` 当作运行环境本地时区；
 * - 纯日期 `YYYY-MM-DD` 按北京时间当日零点处理。
 */
export function parseTimeMs(input: TimeInput): number | null {
  if (input === null || input === undefined) return null;
  if (input instanceof Date) {
    const ms = input.getTime();
    return Number.isNaN(ms) ? null : ms;
  }
  if (typeof input === 'number') {
    return Number.isFinite(input) ? input : null;
  }
  const raw = input.trim();
  if (!raw) return null;
  // 统一将日期与时间之间的空格转为标准 T 分隔（兼容 Safari / 微信 JSCore）
  const normalized = raw.replace(/^(\d{4}-\d{2}-\d{2}) (\d{2}:)/, '$1T$2');
  if (/^\d{4}-\d{2}-\d{2}$/.test(normalized)) {
    const ms = Date.parse(`${normalized}T00:00:00+08:00`);
    return Number.isNaN(ms) ? null : ms;
  }
  if (/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?$/.test(normalized)) {
    const ms = Date.parse(`${normalized}+08:00`);
    return Number.isNaN(ms) ? null : ms;
  }
  const ms = Date.parse(normalized);
  return Number.isNaN(ms) ? null : ms;
}

/** 格式化时间点为北京时间 `YYYY-MM-DD HH:mm:ss`。 */
export function formatBeijingDateTime(input: TimeInput, placeholder = '—'): string {
  const ms = parseTimeMs(input);
  if (ms === null) return placeholder;
  const d = new Date(ms + BEIJING_OFFSET_MS);
  return (
    `${d.getUTCFullYear()}-${pad2(d.getUTCMonth() + 1)}-${pad2(d.getUTCDate())} ` +
    `${pad2(d.getUTCHours())}:${pad2(d.getUTCMinutes())}:${pad2(d.getUTCSeconds())}`
  );
}

/** 格式化时间点为固定秒精度的北京时间 ISO8601（`YYYY-MM-DDTHH:mm:ss+08:00`）。 */
export function formatBeijingIso8601(input: TimeInput, placeholder = '—'): string {
  const ms = parseTimeMs(input);
  if (ms === null) return placeholder;
  const d = new Date(ms + BEIJING_OFFSET_MS);
  return (
    `${d.getUTCFullYear()}-${pad2(d.getUTCMonth() + 1)}-${pad2(d.getUTCDate())}` +
    `T${pad2(d.getUTCHours())}:${pad2(d.getUTCMinutes())}:${pad2(d.getUTCSeconds())}+08:00`
  );
}

/** 北京时间自然日 `YYYY-MM-DD`（纯日历日期标签，非时刻展示）。 */
export function formatBeijingDate(input: TimeInput, placeholder = ''): string {
  const ms = parseTimeMs(input);
  if (ms === null) return placeholder;
  const d = new Date(ms + BEIJING_OFFSET_MS);
  return `${d.getUTCFullYear()}-${pad2(d.getUTCMonth() + 1)}-${pad2(d.getUTCDate())}`;
}

/** 指定时刻（默认当前时刻）对应的北京自然日 `YYYY-MM-DD`。 */
export function beijingTodayDateStr(nowMs: number = Date.now()): string {
  return formatBeijingDate(nowMs, '');
}

/** UTC ISO 转北京时间 `datetime-local` 输入值 `YYYY-MM-DDTHH:mm`。 */
export function isoToBeijingInput(iso: string | null | undefined): string {
  if (!iso) return '';
  const ms = parseTimeMs(iso);
  return ms === null ? '' : toInputString(ms);
}

function toInputString(ms: number): string {
  return new Date(ms + BEIJING_OFFSET_MS).toISOString().slice(0, 16);
}

/** 北京时间 `YYYY-MM-DDTHH:mm` 转 UTC ISO；非法日历日期返回 null。 */
export function beijingInputToIso(local: string): string | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})$/.exec(local.trim());
  if (!m) return null;
  const y = Number(m[1]);
  const mo = Number(m[2]);
  const d = Number(m[3]);
  const h = Number(m[4]);
  const mi = Number(m[5]);
  if (mo < 1 || mo > 12 || d < 1 || d > 31 || h > 23 || mi > 59) return null;
  const utcMs = Date.UTC(y, mo - 1, d, h, mi) - BEIJING_OFFSET_MS;
  const check = new Date(utcMs + BEIJING_OFFSET_MS);
  if (
    check.getUTCFullYear() !== y ||
    check.getUTCMonth() !== mo - 1 ||
    check.getUTCDate() !== d ||
    check.getUTCHours() !== h ||
    check.getUTCMinutes() !== mi
  ) {
    return null;
  }
  return new Date(utcMs).toISOString();
}

/** 当前北京时间加指定分钟后的 `datetime-local` 值。 */
export function beijingInputAfterMinutes(minutes: number): string {
  return toInputString(Date.now() + minutes * 60_000);
}

/** 北京时间今天（加 addDays 天）指定小时的 `datetime-local` 值。 */
export function beijingTodayAt(hour: number, addDays = 0): string {
  const shifted = new Date(Date.now() + BEIJING_OFFSET_MS + addDays * 86_400_000);
  shifted.setUTCHours(hour, 0, 0, 0);
  return toInputString(shifted.getTime() - BEIJING_OFFSET_MS);
}

/** 北京自然日起点 `00:00:00.000` 对应的 UTC ISO（用于列表筛选入参）。 */
export function dayStartIso(dateStr: string): string | undefined {
  const ms = Date.parse(`${dateStr}T00:00:00+08:00`);
  return Number.isNaN(ms) ? undefined : new Date(ms).toISOString();
}

/** 北京自然日终点 `23:59:59.999` 对应的 UTC ISO（用于列表筛选入参）。 */
export function dayEndIso(dateStr: string): string | undefined {
  const ms = Date.parse(`${dateStr}T23:59:59.999+08:00`);
  return Number.isNaN(ms) ? undefined : new Date(ms).toISOString();
}
