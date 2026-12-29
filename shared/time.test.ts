import { readFileSync, readdirSync, statSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, describe, expect, it } from 'vitest';

import {
  beijingInputToIso,
  beijingTodayDateStr,
  dayEndIso,
  dayStartIso,
  formatBeijingDateTime,
  formatBeijingIso8601,
  isoToBeijingInput,
} from './time';
import { formatFullTime } from '../admin-web/src/utils/format';
import { formatTimeLabel } from '../admin-web/src/utils/analytics';
import { formatDateTimeZh } from '../admin-web/src/utils/platform';
import { formatBeijingDateTime as formatMpLayerTime } from '../miniprogram/src/utils/time';
import { couponValidityText } from '../miniprogram/src/utils/marketing';
import { scheduleStatusLabel, batchResultSummary } from '../admin-web/src/utils/productBatch';
import { defaultLogDateRange } from '../admin-web/src/utils/settings';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');

const originalTz = process.env.TZ;
afterEach(() => {
  if (originalTz === undefined) delete process.env.TZ;
  else process.env.TZ = originalTz;
});

function walk(dir: string, exts: string[]): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    const st = statSync(full);
    if (st.isDirectory()) {
      if (entry === '__tests__' || entry === 'node_modules') continue;
      out.push(...walk(full, exts));
    } else if (exts.some((ext) => full.endsWith(ext))) {
      out.push(full);
    }
  }
  return out;
}

describe('口径 A 共享时间层：formatBeijingDateTime / formatBeijingIso8601', () => {
  it('负责人举证场景：商品更新时间 2026-12-29T03:01:05Z 输出北京时间到秒', () => {
    expect(formatBeijingDateTime('2026-12-29T03:01:05Z')).toBe('2026-12-29 11:01:05');
    expect(formatBeijingDateTime('2026-12-29T03:01:05.123456Z')).toBe('2026-12-29 11:01:05');
  });

  it('后端新 +08:00 ISO8601 输入与旧 Z 输入产生相同北京时间', () => {
    expect(formatBeijingDateTime('2026-12-29T11:01:05+08:00')).toBe('2026-12-29 11:01:05');
    expect(formatBeijingIso8601('2026-12-29T03:01:05Z')).toBe('2026-12-29T11:01:05+08:00');
    expect(formatBeijingIso8601('2026-12-29T11:01:05+08:00')).toBe('2026-12-29T11:01:05+08:00');
  });

  it('跨日、月末、跨年、闰年与非闰年边界精确，午夜不出现 24 点', () => {
    const cases: Array<[string, string]> = [
      ['2026-12-28T15:59:59Z', '2026-12-28 23:59:59'],
      ['2026-12-28T16:00:00Z', '2026-12-29 00:00:00'],
      ['2026-12-28T16:05:00Z', '2026-12-29 00:05:00'],
      ['2026-01-31T16:00:00Z', '2026-02-01 00:00:00'],
      ['2026-12-31T16:00:00Z', '2027-01-01 00:00:00'],
      ['2028-02-28T16:00:00Z', '2028-02-29 00:00:00'],
      ['2027-02-28T16:00:00Z', '2027-03-01 00:00:00'],
      ['2026-12-31T15:59:59Z', '2026-12-31 23:59:59'],
    ];
    for (const [iso, expected] of cases) {
      expect(formatBeijingDateTime(iso), iso).toBe(expected);
    }
  });

  it('不带时区的历史字符串按北京时间解释，非法与空值统一兜底', () => {
    process.env.TZ = 'UTC';
    expect(formatBeijingDateTime('2026-12-29 11:01:05')).toBe('2026-12-29 11:01:05');
    expect(formatBeijingDateTime('2026-12-29T11:01:05')).toBe('2026-12-29 11:01:05');
    expect(formatBeijingDateTime('2026-12-29')).toBe('2026-12-29 00:00:00');
    expect(formatBeijingDateTime('')).toBe('—');
    expect(formatBeijingDateTime(null)).toBe('—');
    expect(formatBeijingDateTime(undefined)).toBe('—');
    expect(formatBeijingDateTime('not-a-time')).toBe('—');
    expect(formatBeijingDateTime('not-a-time', '未知')).toBe('未知');
  });

  it('与运行环境本地时区无关（UTC、纽约、东京均输出同一北京时间）', () => {
    for (const tz of ['UTC', 'America/New_York', 'Pacific/Kiritimati', 'Asia/Tokyo']) {
      process.env.TZ = tz;
      expect(formatBeijingDateTime('2026-12-29T03:01:05Z')).toBe('2026-12-29 11:01:05');
      expect(formatDateTimeZh('2026-12-29T03:01:05Z')).toBe('2026-12-29 11:01:05');
            expect(formatFullTime('2026-12-29T03:01:05Z')).toBe('2026-12-29 11:01:05');
      expect(formatTimeLabel('2026-12-29T03:01:05Z')).toBe('2026-12-29 11:01:05');
    }
  });

  it('非东八区（UTC-11）下操作日志默认日期区间仍取北京日期', () => {
    process.env.TZ = 'Pacific/Pago_Pago';
    // 北京时间 2026-12-29 10:30:00，对应 UTC-11 本地 2026-12-28 15:30:00
    const now = Date.parse('2026-12-29T02:30:00Z');
    expect(new Date(now).getDate()).toBe(28);
    expect(defaultLogDateRange(now)).toEqual({ from: '2026-12-22', to: '2026-12-29' });
  });

  it('共享筛选/控件转换保持原有契约并统一口径', () => {
    expect(beijingInputToIso('2026-12-20T10:00')).toBe('2026-12-20T02:00:00.000Z');
    expect(beijingInputToIso('2026-02-30T10:00')).toBeNull();
    expect(isoToBeijingInput('2026-12-20T02:00:00.000Z')).toBe('2026-12-20T10:00');
    expect(dayStartIso('2026-12-29')).toBe('2026-12-28T16:00:00.000Z');
    expect(dayEndIso('2026-12-31')).toBe('2026-12-31T15:59:59.999Z');
    // 2026-12-31 16:00 UTC = 2027-01-01 00:00 北京时间
    expect(beijingTodayDateStr(Date.UTC(2026, 11, 31, 16, 0, 0))).toBe('2027-01-01');
    expect(beijingTodayDateStr(Date.UTC(2026, 11, 31, 15, 59, 59))).toBe('2026-12-31');
  });
});

describe('口径 A 薄封装统一：admin-web 与 miniprogram 不得保留各自格式', () => {
  it('admin-web 所有时间展示函数均输出 YYYY-MM-DD HH:mm:ss', () => {
    for (const fn of [formatBeijingDateTime, formatFullTime, formatTimeLabel, formatDateTimeZh]) {
      expect(fn('2026-12-29T03:01:05Z')).toBe('2026-12-29 11:01:05');
      expect(fn('2026-12-28T16:00:00Z')).toBe('2026-12-29 00:00:00');
    }
    expect(formatTimeLabel('invalid')).toBe('—');
    expect(formatTimeLabel(null)).toBe('—');
  });

  it('admin-web 批量/定时商品文案同样带年月日时分秒', () => {
    expect(scheduleStatusLabel({ scheduled_action: 'on_sale', scheduled_at: '2026-12-29T03:01:05Z' })).toBe(
      '定时上架 2026-12-29 11:01:05',
    );
    expect(
      batchResultSummary({
        action: 'on_sale',
        label: '批量上架',
        total: 1,
        success_count: 1,
        failure_count: 0,
        scheduled_at: '2026-12-29T03:01:05Z',
      }),
    ).toBe('批量上架已设置：共 1 个，成功 1 个，失败 0 个；执行时间 2026-12-29 11:01:05');
  });

  it('miniprogram 共享时间层镜像输出完整北京时间到秒，且旧分散格式函数已全部移除', () => {
    expect(formatMpLayerTime('2026-12-29T03:01:05Z')).toBe('2026-12-29 11:01:05');
    expect(formatMpLayerTime('2026-12-28T16:00:00Z')).toBe('2026-12-29 00:00:00');
    const legacyCallers: string[] = [];
    for (const dir of ['miniprogram/src/pages', 'miniprogram/src/utils']) {
      for (const file of walk(join(ROOT, dir), ['.ts'])) {
        const text = readFileSync(file, 'utf8');
        for (const name of ['formatMinuteBj', 'formatBjMinute', 'formatMpTime', 'shortBjDate']) {
          if (new RegExp('\\b' + name + '\\b').test(text)) legacyCallers.push(`${relative(ROOT, file)}:${name}`);
        }
      }
    }
    expect(legacyCallers).toEqual([]);
  });

  it('miniprogram 券有效期展示精确到秒，不再截断成纯日期', () => {
    expect(couponValidityText({ valid_type: 'fixed', valid_to: '2026-12-31T15:59:59Z' })).toBe(
      '有效期至 2026-12-31 23:59:59',
    );
    expect(couponValidityText({ valid_type: 'relative', valid_days: 7 })).toBe('领取后 7 天内有效');
  });
});

describe('口径 A 防回归约束：单一事实源、同步镜像与禁止自拼格式', () => {
  it('miniprogram 时间镜像由 shared/time.ts 生成且内容一致', () => {
    const source = readFileSync(join(ROOT, 'shared/time.ts'), 'utf8');
    const mirror = readFileSync(join(ROOT, 'miniprogram/src/utils/time.ts'), 'utf8');
    const header = '// 本文件由 scripts/sync-shared-time.mjs 从 shared/time.ts 自动生成，请勿直接修改。\n';
    expect(mirror.startsWith(header)).toBe(true);
    expect(mirror.slice(header.length)).toBe(source);
  });

  it('模板中不得直接渲染 *_at / valid_to / *_time 原始时间字段', () => {
    const files = [
      ...walk(join(ROOT, 'admin-web/src'), ['.vue']),
      ...walk(join(ROOT, 'miniprogram/src'), ['.wxml']),
    ];
    const offenders: string[] = [];
    for (const file of files) {
      const content = readFileSync(file, 'utf8');
      for (const m of content.matchAll(/\{\{([^}]+)\}\}/g)) {
        const expr = m[1].trim();
        // 直接以字段访问结尾且无格式化器、无 Text/Label 后缀的情况（排除日期维度与长度/布尔判断）
        if (
          /(_at|valid_to|valid_from|not_after|not_before)\s*(?:\|\||\}\}|$)/.test(expr) &&
          !expr.includes('format')
        ) {
          offenders.push(`${relative(ROOT, file)}: ${expr}`);
        }
      }
    }
    expect(offenders).toEqual([]);
  });

  it('页面不得自行拼接 UTC+8 算术或截断券时间', () => {
    const pages = walk(join(ROOT, 'miniprogram/src/pages'), ['.ts']);
    for (const file of pages) {
      const content = readFileSync(file, 'utf8');
      expect(content.includes('3600_000'), `${file} 不得自行做时区毫秒偏移`).toBe(false);
      expect(content.includes('slice(0, 10)'), `${file} 不得截断时间展示`).toBe(false);
    }
  });
});
