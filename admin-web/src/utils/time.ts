import { beijingTodayDateStr } from '../../../shared/time';

export * from '../../../shared/time';

/** 北京时间今天加减指定天数后的自然日 `YYYY-MM-DD`（用于快捷区间）。 */
export function beijingDateOffset(days: number, nowMs: number = Date.now()): string {
  return beijingTodayDateStr(nowMs + days * 86_400_000);
}
