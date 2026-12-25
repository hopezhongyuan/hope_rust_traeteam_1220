import { describe, expect, it } from 'vitest';
import {
  bindNoticeFromResponse,
  buildMiniSharePagePath,
  commissionStatusLabel,
  distMpErrorMessage,
  extractDistFromQuery,
  formatRatePercent,
  formatYuan,
  normalizeDistCode,
  parseYuanToCents,
  shareAdapterNote,
  toCommissionRowView,
  toWithdrawRowView,
  validateWithdrawInput,
  withdrawStatusLabel,
} from '../distribution';

describe('04 小程序分销工具函数', () => {
  it('金额元转整数分：严格两位小数，拒绝浮点误差格式', () => {
    expect(parseYuanToCents('50')).toBe(5000);
    expect(parseYuanToCents('1.00')).toBe(100);
    expect(parseYuanToCents('1.2')).toBe(120);
    expect(parseYuanToCents('0.05')).toBe(5);
    expect(parseYuanToCents('1.234')).toBeNull();
    expect(parseYuanToCents('-10')).toBeNull();
    expect(parseYuanToCents('abc')).toBeNull();
    expect(parseYuanToCents('')).toBeNull();
  });

  it('提现校验：最低 1 元、超可提现与边界合法', () => {
    expect(validateWithdrawInput('0.50', 5000).code).toBe('WITHDRAW_BELOW_MIN');
    expect(validateWithdrawInput('0.50', 5000).cents).toBe(50);
    expect(validateWithdrawInput('60', 5000).code).toBe('WITHDRAW_EXCEEDS');
    expect(validateWithdrawInput('50.01', 5000).code).toBe('WITHDRAW_EXCEEDS');
    expect(validateWithdrawInput('50', 5000).ok).toBe(true);
    expect(validateWithdrawInput('1', 0).code).toBe('WITHDRAW_EXCEEDS');
  });

  it('dist 提取与规范化：支持 query.dist、scene 编码与大小写去空白', () => {
    expect(extractDistFromQuery({ dist: ' d000123 ' })).toBe('D000123');
    expect(extractDistFromQuery({ scene: encodeURIComponent('dist=D000888') })).toBe('D000888');
    expect(extractDistFromQuery({ scene: 'dist%3Dd000999%26x%3D1' })).toBe('D000999');
    expect(extractDistFromQuery({ dist: '' })).toBe('');
    expect(extractDistFromQuery({ scene: 'page=x' })).toBe('');
    expect(normalizeDistCode('ab12')).toBe('AB12');
  });

  it('原生分享路径指向真实商品详情页并带 dist', () => {
    expect(buildMiniSharePagePath(42, 'd000012')).toBe('/pages/product/detail?id=42&dist=D000012');
  });

  it('比例与金额格式化符合分转元口径', () => {
    expect(formatRatePercent(1000)).toBe('10%');
    expect(formatRatePercent(850)).toBe('8.5%');
    expect(formatYuan(19800)).toBe('¥198.00');
    expect(formatYuan(0)).toBe('¥0.00');
  });

  it('佣金行视图：回冲为负号，待抵扣单独状态标签，已入账加号', () => {
    const base = { id: 1, order_no: 'HP1', level: 1, base_amount: 19800, rate_bps: 1000, amount: 1980, reversed_amount: 0, pending_offset: 0, offset_amount: 0, credited_amount: 0, settled_at: null, created_at: '2026-12-19T06:42:00Z', note: '完成 T+7 入账' };
    const p = toCommissionRowView({ ...base, status: 'pending' });
    expect(p.amountText).toBe('+¥19.80');
    expect(p.statusLabel).toBe('待结算');
    const r = toCommissionRowView({ ...base, status: 'reversed' });
    expect(r.amountText).toBe('−¥19.80');
    const o = toCommissionRowView({ ...base, status: 'offset', pending_offset: 490 });
    expect(o.statusLabel).toBe('待抵扣');
    expect(o.noteText).toContain('4.90');
    expect(commissionStatusLabel('settled')).toBe('已入账');
  });

  it('提现记录行视图展示拒绝原因与打款失败原因', () => {
    const base = { id: 1, withdraw_no: 'WD1', amount: 5000, reviewed_at: null, paid_at: null, payout_ref: null, created_at: '2026-12-19T07:12:00Z' };
    expect(toWithdrawRowView({ ...base, status: 'rejected', reject_reason: '实名不符' }).hintText).toContain('实名不符');
    expect(toWithdrawRowView({ ...base, status: 'approved', fail_reason: '银行退回' }).hintText).toContain('银行退回');
    expect(withdrawStatusLabel('approved')).toBe('待打款');
  });

  it('绑定结果提示区分首次绑定、同上级幂等与其他上级不换绑', () => {
    expect(bindNoticeFromResponse({ bound: true, already_bound: false, reason: null, parent: { nickname: '苏禾' } }).kind).toBe('success');
    expect(bindNoticeFromResponse({ bound: false, already_bound: true, reason: 'already_bound', parent: null }).text).toContain('不会重复');
    expect(bindNoticeFromResponse({ bound: false, already_bound: true, reason: 'already_bound_to_other', parent: null }).text).toContain('不自动换绑');
  });

  it('异常码文案覆盖自绑/循环/超两级/停用/提现并发与超额', () => {
    for (const [code, part] of [
      ['SELF_BIND', '自己的推广链接'],
      ['CYCLE_BINDING', '循环'],
      ['DEPTH_EXCEEDED', '两级'],
      ['DISTRIBUTOR_DISABLED', '停用'],
      ['WITHDRAW_PENDING', '待审核'],
      ['WITHDRAW_EXCEEDS', '超过'],
      ['WITHDRAW_BELOW_MIN', '1 元'],
    ]) {
      expect(distMpErrorMessage({ code })).toContain(part);
    }
  });

  it('分享适配说明明确 mock 边界', () => {
    expect(shareAdapterNote({ adapter: 'mock' })).toContain('mock');
    expect(shareAdapterNote({ adapter: 'mock' })).toContain('未调用真实微信');
    expect(shareAdapterNote({ adapter: 'real' })).toContain('未联调');
  });
});
