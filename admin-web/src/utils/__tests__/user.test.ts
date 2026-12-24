import { describe, expect, it } from 'vitest';
import {
  USER_DISABLE_REASONS,
  formatDisplayPhone,
  formatPoints,
  formatSignedPoints,
  formatSignedYuan,
  pointBizLabel,
  balanceBizLabel,
  registeredDaysText,
  statusActionLabel,
  validateDisableInput,
} from '../user';

describe('02 后台用户工具函数', () => {
  it('禁用原因必须四选一且补充说明不超过 100 字', () => {
    expect(USER_DISABLE_REASONS).toEqual(['违规', '异常交易', '账号安全', '其他']);
    expect(validateDisableInput('', '').valid).toBe(false);
    expect(validateDisableInput('违规内容', '').valid).toBe(false);
    expect(validateDisableInput('异常交易', '').valid).toBe(true);
    expect(validateDisableInput('其他', '  触发风控规则  ').valid).toBe(true);
    expect(validateDisableInput('其他', '长'.repeat(101)).noteError).toContain('100');
  });

  it('积分千分位与正负号、金额按分格式化', () => {
    expect(formatPoints(1320)).toBe('1,320');
    expect(formatPoints(0)).toBe('0');
    expect(formatSignedPoints(200)).toBe('+200');
    expect(formatSignedPoints(-100)).toBe('−100');
    expect(formatSignedYuan(1250)).toBe('+¥12.50');
    expect(formatSignedYuan(-500)).toBe('−¥5.00');
    expect(formatSignedYuan(0)).toBe('¥0.00');
  });

  it('业务类型与审计动作标签映射', () => {
    expect(pointBizLabel('payment_rebate')).toBe('支付返还');
    expect(pointBizLabel('refund_reversal')).toBe('退款扣回');
    expect(pointBizLabel('exchange_deduct')).toBe('积分兑换');
    expect(balanceBizLabel('commission')).toBe('佣金入账');
    expect(balanceBizLabel('commission_reversal')).toBe('佣金回冲');
    expect(statusActionLabel('disable')).toBe('禁用');
    expect(statusActionLabel('rebind')).toBe('换绑');
  });

  it('手机号仅在明确返回 phone_full 时展示全量，否则脱敏', () => {
    expect(formatDisplayPhone(null, '138****6621')).toBe('138****6621');
    expect(formatDisplayPhone(undefined, '138****6621')).toBe('138****6621');
    expect(formatDisplayPhone('13866218842', '138****6621')).toBe('13866218842');
  });

  it('注册天数文案计算', () => {
    const base = Date.parse('2026-12-25T12:00:00Z');
    expect(registeredDaysText('2026-12-25T10:00:00Z', base)).toBe('今日注册');
    expect(registeredDaysText('2026-12-20T12:00:00Z', base)).toBe('注册 5 天');
    expect(registeredDaysText('invalid', base)).toBe('');
  });
});
