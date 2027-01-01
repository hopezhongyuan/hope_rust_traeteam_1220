import { describe, expect, it } from 'vitest';
import {
  addDays,
  batchStatusLabel,
  checkRange,
  exportStatusChipClass,
  formatBps,
  formatCardMoney,
  formatInt,
  formatPpChange,
  formatSignedBps,
  formatTurnoverDays,
  formatYuan,
  presetRange,
  rangeDays,
  resolveForbiddenHomeTarget,
  resolveForbiddenSourceTarget,
  sanitizeAnalyticsCopy,
  scopeFilterLabel,
  scopeKindLabel,
  shanghaiToday,
} from '../analytics';

describe('OBS-07-06 403 返回落地页权限判断', () => {
  it('analytics 有读权限回总览，无读权限不提供总览按钮目标，非 analytics 回工作台', () => {
    expect(resolveForbiddenHomeTarget({ isAnalyticsContext: true, canAnalyticsRead: true })).toBe('/admin/analytics/overview');
    expect(resolveForbiddenHomeTarget({ isAnalyticsContext: true, canAnalyticsRead: false })).toBeNull();
    expect(resolveForbiddenHomeTarget({ isAnalyticsContext: false, canAnalyticsRead: false })).toBe('/admin/product');
  });

  it('OBS-07-06 返回来源页：无 analytics:read 不指回 overview，仅导出被拒不循环回导出页', () => {
    expect(resolveForbiddenSourceTarget({
      from: '/admin/analytics/overview',
      isAnalyticsContext: true,
      canAnalyticsRead: false,
      isExportDenied: false,
    })).toBe('');
    expect(resolveForbiddenSourceTarget({
      from: '/admin/analytics/overview?range=7d',
      isAnalyticsContext: true,
      canAnalyticsRead: false,
      isExportDenied: false,
    })).toBe('');
    expect(resolveForbiddenSourceTarget({
      from: '/admin/analytics/overview',
      isAnalyticsContext: true,
      canAnalyticsRead: true,
      isExportDenied: false,
    })).toBe('/admin/analytics/overview');
    expect(resolveForbiddenSourceTarget({
      from: '/admin/analytics/exports',
      isAnalyticsContext: true,
      canAnalyticsRead: false,
      isExportDenied: true,
    })).toBe('');
    expect(resolveForbiddenSourceTarget({
      from: '/admin/product',
      isAnalyticsContext: false,
      canAnalyticsRead: false,
      isExportDenied: false,
    })).toBe('/admin/product');
  });
});

describe('07 数据分析日期范围与边界', () => {
  it('固定 Asia/Shanghai 自然日，不受 UTC 跨日影响', () => {
    expect(shanghaiToday(new Date('2026-12-24T16:30:00Z'))).toBe('2026-12-25');
    expect(shanghaiToday(new Date('2026-12-25T15:59:59Z'))).toBe('2026-12-25');
    expect(shanghaiToday(new Date('2026-12-25T16:00:00Z'))).toBe('2026-12-26');
  });

  it('快捷区间计算正确', () => {
    expect(presetRange('today', '2026-12-25')).toEqual({ start: '2026-12-25', end: '2026-12-25' });
    expect(presetRange('yesterday', '2026-01-01')).toEqual({ start: '2025-12-31', end: '2025-12-31' });
    expect(presetRange('7d', '2026-12-25')).toEqual({ start: '2026-12-19', end: '2026-12-25' });
    expect(presetRange('30d', '2026-12-25')).toEqual({ start: '2026-11-26', end: '2026-12-25' });
    expect(addDays('2024-02-28', 1)).toBe('2024-02-29');
  });

  it('365 天与闰年 366 天允许，367 天超限，反向区间本地拦截', () => {
    const r365 = checkRange('2026-01-01', '2026-12-31');
    expect(r365.days).toBe(365);
    expect(r365.localError).toBeNull();
    expect(r365.overLimit).toBeNull();

    const r366 = checkRange('2024-01-01', '2024-12-31');
    expect(r366.days).toBe(366);
    expect(r366.localError).toBeNull();
    expect(r366.overLimit).toBeNull();

    const r367 = checkRange('2024-01-01', '2025-01-01');
    expect(r367.days).toBe(367);
    expect(r367.localError).toBeNull();
    expect(r367.overLimit?.code).toBe('RANGE_TOO_LONG');

    const rev = checkRange('2026-12-31', '2026-01-01');
    expect(rev.localError?.code).toBe('RANGE_INVALID');
    expect(rangeDays('invalid', '2026-01-01')).toBe(0);
    expect(checkRange('', '2026-01-01').localError?.code).toBe('RANGE_INVALID');
  });
});

describe('07 金额、比率与空值展示（零分母不显示 0/NaN）', () => {
  it('分转元与万元缩写精确，空值显示 —', () => {
    expect(formatYuan(100_000_000)).toBe('¥1,000,000.00');
    expect(formatYuan(125_000)).toBe('¥1,250.00');
    expect(formatCardMoney(100_000_000)).toBe('¥100.00 万');
    expect(formatCardMoney(9_400_000)).toBe('¥9.40 万');
    expect(formatCardMoney(12_340)).toBe('¥123.40');
    expect(formatCardMoney(1_234_500_000_000)).toBe('¥123.45 亿');
    expect(formatCardMoney(1_234_500_000_000)).not.toContain('万');
    expect(formatYuan(null)).toBe('—');
    expect(formatCardMoney(undefined)).toBe('—');
    expect(formatYuan(Number.NaN)).toBe('—');
  });

  it('区分真实 0 比率与分母为 0 的 null', () => {
    expect(formatBps(600)).toBe('6.00%');
    expect(formatBps(0)).toBe('0.00%');
    expect(formatBps(null)).toBe('—');
    expect(formatBps(undefined)).toBe('—');
    expect(formatTurnoverDays(513_333)).toBe('51.33 天');
    expect(formatTurnoverDays(null)).toBe('—');
    expect(formatInt(0)).toBe('0');
    expect(formatInt(0, true)).toBe('—');
  });

  it('环比百分比与百分点差格式化', () => {
    expect(formatSignedBps(1820)).toBe('+18.20%');
    expect(formatSignedBps(-190)).toBe('-1.90%');
    expect(formatSignedBps(null)).toBe('—');
    expect(formatPpChange(-42)).toBe('-0.42pt');
    expect(formatPpChange(0)).toBe('0.00pt');
    expect(formatPpChange(null)).toBe('—');
  });

  it('范围与状态标签稳定', () => {
    expect(scopeKindLabel('self')).toBe('仅本人');
    expect(scopeKindLabel('category')).toBe('指定分类');
    expect(scopeFilterLabel({ kind: 'category', category_ids: [1, 2] })).toBe('指定分类（2 个）');
    expect(batchStatusLabel('failed')).toBe('跑批失败');
    expect(exportStatusChipClass('expired')).toBe('chip-gray');
  });

  it('商户口径文案清洗：去掉内部模块编号、文档条款、错误码编号与字段名', () => {
    expect(sanitizeAnalyticsCopy('退款先扣 02 余额至 0，差额记 04 佣金')).toBe('退款先扣余额至 0，差额记佣金');
    expect(sanitizeAnalyticsCopy('口径依据 TECH §12.3 与 ANL-E-04')).toBe('口径依据 与');
    expect(sanitizeAnalyticsCopy('退款先扣 02 余额至 0')).not.toMatch(/0[2-9]\s|TECH|ANL-E|BR-/);
    expect(sanitizeAnalyticsCopy('用户按 user_id、商品按 goods_id、分类按 category_id、分销员按 distributor_id + level 归集')).toBe(
      '用户按用户编号、商品按商品编号、分类按分类编号、分销员按分销员编号 + 层级归集',
    );
    expect(sanitizeAnalyticsCopy('用户按 user_id、商品按 goods_id、分类按 category_id、分销员按 distributor_id + level 归集')).not.toMatch(
      /user_id|goods_id|category_id|distributor_id|\blevel\b/,
    );
    expect(sanitizeAnalyticsCopy('支付成功订单实付金额合计（分）')).toBe('支付成功订单实付金额合计（元）');
  });
});
