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

  it('比例边界：10000 合计合法，11000 判超上限且不影响其他商品', () => {
    expect(validateRatePair('1000', '500').valid).toBe(true);
    expect(validateRatePair(5000, 5000).sum).toBe(10000);
    expect(validateRatePair(5000, 5000).valid).toBe(true);
    const over = validateRatePair('6000', '5000');
    expect(over.valid).toBe(false);
    expect(over.code).toBe('RATE_SUM_EXCEEDS');
    expect(over.sum).toBe(11000);
  });

  it('比例范围：拒绝负数、小数、超 10000 与空白输入', () => {
    for (const [a, b] of [['-1', '0'], ['10.5', '0'], ['10001', '0'], ['', '100'], ['abc', '1']]) {
      expect(validateRatePair(a, b).valid).toBe(false);
    }
    expect(validateRatePair('0', '0').valid).toBe(true);
  });

  it('BP 百分比格式化：整数去尾零、两位小数与千分金额兼容', () => {
    expect(formatBpsPercent(1000)).toBe('10%');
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

  it('错误映射：409 比例超限/提现冲突/403 与网络异常给出明确口径', () => {
    expect(distributionErrorMessage(new ApiClientError(409, { code: 'RATE_SUM_EXCEEDS' }, ''))).toContain('409');
    expect(distributionErrorMessage(new ApiClientError(403, { code: 'FORBIDDEN' }, ''))).toContain('FORBIDDEN');
    expect(distributionErrorMessage(new ApiClientError(409, { code: 'WITHDRAW_PENDING' }, '已有待审核'))).toContain('409');
    const net = new ApiClientError(0, { code: 'NETWORK_ERROR' }, '');
    expect(isNetworkFailure(net)).toBe(true);
    expect(distributionErrorMessage(net)).toContain('查询');
    expect(isConflictOrNotFound(new ApiClientError(409, { code: 'WITHDRAW_NOT_PENDING' }, ''))).toBe(true);
    expect(isConflictOrNotFound(new ApiClientError(404, { code: 'RELATION_NOT_FOUND' }, ''))).toBe(true);
  });
});
