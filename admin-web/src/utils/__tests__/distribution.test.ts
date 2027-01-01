import { describe, expect, it } from 'vitest';
import { inferRequiredPermission } from '../../api/client';
import { ApiClientError } from '../../api/client';
import {
  bindLogText,
  commissionStatusChip,
  commissionStatusLabel,
  distributorStatusLabel,
  distributionErrorMessage,
  formatBpsPercent,
  formatRateInput,
  parseRatePercentInput,
  isConflictOrNotFound,
  isNetworkFailure,
  levelLabel,
  validateRatePair,
  withdrawStatusChip,
  withdrawStatusLabel,
} from '../distribution';

describe('04 分销员后台工具与权限映射', () => {
  it('推断 04 各接口所需权限码：读、配置、管理、提现分离', () => {
    expect(inferRequiredPermission('GET', '/admin/distribution/rules')).toBe('distribution:read');
    expect(inferRequiredPermission('PUT', '/admin/distribution/rules/12')).toBe('distribution:config');
    expect(inferRequiredPermission('POST', '/admin/distribution/rules/batch-by-category')).toBe('distribution:config');
    expect(inferRequiredPermission('GET', '/admin/distribution/distributors')).toBe('distribution:read');
    expect(inferRequiredPermission('POST', '/admin/distribution/distributors/3/unbind')).toBe('distribution:manage');
    expect(inferRequiredPermission('POST', '/admin/distribution/distributors/3/disable')).toBe('distribution:manage');
    expect(inferRequiredPermission('POST', '/admin/distribution/withdrawals/5/approve')).toBe('distribution:withdraw');
    expect(inferRequiredPermission('POST', '/admin/distribution/withdrawals/5/payout')).toBe('distribution:withdraw');
    expect(inferRequiredPermission('GET', '/admin/distribution/withdrawals')).toBe('distribution:read');
    expect(inferRequiredPermission('GET', '/admin/distribution/settlements')).toBe('distribution:read');
  });

  it('百分比输入转换为底层 bps：两位小数精确转换，合计 100.00% 合法、超 100% 判超上限', () => {
    expect(validateRatePair('10.00%', '5%')).toMatchObject({ valid: true, l1: 1000, l2: 500, sum: 1500, sumPercentText: '15.00%' });
    expect(validateRatePair(50, '50.00%')).toMatchObject({ valid: true, l1: 5000, l2: 5000, sum: 10000 });
    const over = validateRatePair('60.00%', '50.00%');
    expect(over.valid).toBe(false);
    expect(over.code).toBe('RATE_SUM_EXCEEDS');
    expect(over.l1).toBe(6000);
    expect(over.l2).toBe(5000);
    expect(over.sum).toBe(11000);
    expect(over.message).toContain('合计 110.00%');
    expect(over.message).not.toMatch(/BP|10000|万分比|\/\s*10000/);
    expect(over.message).not.toMatch(/服务端|RATE_SUM_EXCEEDS|409/);
    expect(over.message).toContain('保留原值');
    expect(validateRatePair('8%', '4%').message).toBe('合计 12.00%，配置只影响之后的订单');
  });

  it('百分比输入范围：0.00%–100.00%、最多两位小数，拒绝负数、三位小数、超界与空白', () => {
    for (const [a, b] of [['-1%', '0%'], ['10.555%', '0%'], ['100.01%', '0%'], ['', '10%'], ['abc', '1%']]) {
      expect(validateRatePair(a, b).valid).toBe(false);
    }
    expect(validateRatePair('0%', '0%').valid).toBe(true);
    expect(validateRatePair('0.01%', '100%').l1).toBe(1);
    expect(parseRatePercentInput('12.34%')).toBe(1234);
    expect(parseRatePercentInput('100%')).toBe(10000);
    expect(parseRatePercentInput('100.01%')).toBeNull();
  });

  it('比例格式化：输入固定两位小数百分比，展示保留简洁百分比', () => {
    expect(formatRateInput(800)).toBe('8.00%');
    expect(formatRateInput(10000)).toBe('100.00%');
    expect(formatBpsPercent(1050)).toBe('10.5%');
    expect(formatBpsPercent(800, true)).toBe('8.00%');
    expect(formatBpsPercent(null)).toBe('0%');
  });

  it('流水与提现状态映射：待审核琥珀、待打款蓝、已完成绿、回冲红', () => {
    expect(commissionStatusLabel('pending')).toBe('待结算');
    expect(commissionStatusLabel('offset')).toBe('待抵扣');
    expect(commissionStatusChip('reversed')).toBe('chip-red');
    expect(withdrawStatusLabel('approved')).toBe('待打款');
    expect(withdrawStatusChip('approved')).toBe('chip-blue');
    expect(withdrawStatusChip('rejected')).toBe('chip-gray');
    expect(distributorStatusLabel('disabled')).toBe('停用');
    expect(levelLabel(2)).toBe('二级');
  });

  it('绑定日志格式化：区分解绑原因与绑定推广码/深度', () => {
    expect(bindLogText({ action: 'unbind', source: 'admin', operator: '周明', parent_id: 8, detail: { reason: '用户申请', note: null } }))
      .toContain('解除与上级');
    expect(bindLogText({ action: 'unbind', source: 'admin', operator: '周明', parent_id: 8, detail: { reason: '用户申请' } }))
      .toContain('用户申请');
    const b = bindLogText({ action: 'bind', source: 'link', operator: 'system', parent_id: 2, detail: { dist_code: 'D000001', depth: 2 } });
    expect(b).toContain('D000001');
    expect(b).toContain('2 级');
  });

  it('错误映射：409 比例超限/提现冲突/403 与网络异常给出明确口径且不含状态码/错误码', () => {
    const rate = distributionErrorMessage(new ApiClientError(409, { code: 'RATE_SUM_EXCEEDS' }, ''));
    expect(rate).toContain('两级比例合计');
    expect(rate).not.toMatch(/409|RATE_SUM_EXCEEDS|HTTP/);
    const forbidden = distributionErrorMessage(new ApiClientError(403, { code: 'FORBIDDEN' }, ''));
    expect(forbidden).toContain('当前角色没有该操作权限');
    expect(forbidden).not.toMatch(/403|FORBIDDEN|HTTP/);
    const pending = distributionErrorMessage(new ApiClientError(409, { code: 'WITHDRAW_NOT_PENDING' }, '已有待审核'));
    expect(pending).toContain('仅待审核');
    expect(pending).not.toMatch(/409|WITHDRAW_NOT_PENDING|HTTP/);
    const unknown = distributionErrorMessage(new ApiClientError(409, { code: 'WITHDRAW_PENDING', message: '已有待审核（409 WITHDRAW_PENDING）' }, ''));
    expect(unknown).toContain('已有待审核');
    expect(unknown).not.toMatch(/409|WITHDRAW_PENDING|HTTP/);
    const net = new ApiClientError(0, { code: 'NETWORK_ERROR' }, '');
    expect(isNetworkFailure(net)).toBe(true);
    expect(distributionErrorMessage(net)).toContain('查询');
    expect(isConflictOrNotFound(new ApiClientError(409, { code: 'WITHDRAW_NOT_PENDING' }, ''))).toBe(true);
    expect(isConflictOrNotFound(new ApiClientError(404, { code: 'RELATION_NOT_FOUND' }, ''))).toBe(true);
  });
});
