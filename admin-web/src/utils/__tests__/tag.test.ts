import { describe, expect, it } from 'vitest';
import { ApiClientError } from '../../api/client';
import {
  buildConditionFromField,
  buildRulePayload,
  conditionsFromRule,
  couponReferencesFromError,
  formatTagError,
  parseLevelIds,
  ruleFieldsForLayer,
  validateBatchTagInput,
  validateTagDraft,
  type EditableCondition,
} from '../tag';

describe('用户标签规则与上限纯逻辑', () => {
  it('各层规则字段严格匹配后端白名单', () => {
    expect(ruleFieldsForLayer('trade').map((f) => f.field)).toEqual([
      'total_paid_amount', 'paid_order_count', 'last_paid_at', 'member_level_id',
    ]);
    expect(ruleFieldsForLayer('behavior').map((f) => f.field)).toEqual([
      'cart_item_count', 'unused_coupon_count', 'pending_pay_order_count', 'approved_topic_count', 'exchange_order_count',
    ]);
    expect(ruleFieldsForLayer('source').map((f) => f.field)).toEqual(['has_distributor_relation', 'registered_days']);
    expect(ruleFieldsForLayer('manual')).toEqual([]);
    expect(ruleFieldsForLayer('source').some((f) => f.field === 'register_channel')).toBe(false);
  });

  it('规则构建生成 {match:all, conditions} 并正确转换整数、布尔与等级数组', () => {
    const conds: EditableCondition[] = [
      { field: 'total_paid_amount', op: 'gte', value: '100' },
      { field: 'member_level_id', op: 'in', value: '2, 3' },
      { field: 'has_distributor_relation', op: 'eq', value: true },
    ];
    // 跨层字段校验拦截，仅同层合法
    const mixed = validateTagDraft({ name: '测试', layer: 'trade', description: '', conditions: conds });
    expect(mixed.valid).toBe(false);

    const okConds: EditableCondition[] = [
      { field: 'total_paid_amount', op: 'gte', value: '100' },
      { field: 'member_level_id', op: 'in', value: '2, 3' },
    ];
    expect(validateTagDraft({ name: ' 高价值 ', layer: 'trade', description: '', conditions: okConds }).valid).toBe(true);
    expect(buildRulePayload(okConds)).toEqual({
      match: 'all',
      conditions: [
        { field: 'total_paid_amount', op: 'gte', value: 100 },
        { field: 'member_level_id', op: 'in', value: [2, 3] },
      ],
    });
    expect(parseLevelIds('1,2,2，3 abc 0 -4')).toEqual([1, 2, 3]);
  });

  it('拦截 0/6 条条件、跨层字段、重复字段与越界阈值，手工层忽略规则', () => {
    const base = { name: '规则标签', layer: 'trade', description: '' };
    expect(validateTagDraft({ ...base, conditions: [] }).valid).toBe(false);
    expect(validateTagDraft({
      ...base,
      conditions: Array.from({ length: 6 }, (_, i) => ({ field: i === 0 ? 'total_paid_amount' : `f${i}`, op: 'gte', value: '1' })),
    }).valid).toBe(false);
    const dup = validateTagDraft({
      ...base,
      conditions: [
        { field: 'total_paid_amount', op: 'gte', value: '100' },
        { field: 'total_paid_amount', op: 'lt', value: '50' },
      ],
    });
    expect(dup.valid).toBe(false);
    expect(dup.conditionErrors[1]).toContain('重复');

    expect(validateTagDraft({
      ...base,
      conditions: [{ field: 'total_paid_amount', op: 'gte', value: '-1' }],
    }).valid).toBe(false);
    expect(validateTagDraft({
      layer: 'behavior',
      name: '规则标签',
      description: '',
      conditions: [{ field: 'cart_item_count', op: 'gte', value: '100' }],
    }).valid).toBe(false);
    expect(validateTagDraft({ name: '手工标签', layer: 'manual', description: '', conditions: [] }).valid).toBe(true);
  });

  it('名称 1–16 字与描述 200 字限制、rule 回填解析', () => {
    expect(validateTagDraft({ name: '   ', layer: 'manual', description: '', conditions: [] }).nameError).toBeTruthy();
    expect(validateTagDraft({ name: '标'.repeat(17), layer: 'manual', description: '', conditions: [] }).valid).toBe(false);
    expect(validateTagDraft({ name: '标签', layer: 'manual', description: '长'.repeat(201), conditions: [] }).descriptionError).toBeTruthy();

    const c = conditionsFromRule({ match: 'all', conditions: [{ field: 'member_level_id', op: 'in', value: [2, 3] }] }, 'trade');
    expect(c).toEqual([{ field: 'member_level_id', op: 'in', value: '2,3' }]);
    expect(conditionsFromRule(null, 'trade')).toEqual([buildConditionFromField('total_paid_amount')]);
  });

  it('批量打标用户 1–500 与标签 1–20 前端预检', () => {
    expect(validateBatchTagInput([], [1]).error).toContain('至少选择 1 位用户');
    expect(validateBatchTagInput(Array.from({ length: 501 }, (_, i) => i + 1), [1]).error).toContain('500');
    expect(validateBatchTagInput([1], Array.from({ length: 21 }, (_, i) => i + 1)).error).toContain('20');
    expect(validateBatchTagInput([1, 2, 2], [5, 5]).error).toBe('');
    expect(validateBatchTagInput([1, 2, 2], [5, 5]).userIds).toEqual([1, 2]);
  });

  it('403 与券引用错误格式化', () => {
    const e403 = new ApiClientError(403, { code: 'FORBIDDEN', message: '缺少权限 tag:manage' }, '');
    expect(formatTagError(e403)).toContain('标签管理权限');
    expect(formatTagError(e403)).toContain('联系管理员');
    expect(formatTagError(e403)).not.toMatch(/403|FORBIDDEN|tag:manage/);
    const inUse = new ApiClientError(409, {
      code: 'TAG_IN_USE',
      message: '标签被优惠券模板引用',
      details: { references: [{ template_id: 9, template_name: '双十二券' }] } as unknown as import('../../api/types').ApiErrorPayload['details'],
    }, '');
    expect(couponReferencesFromError(inUse)).toEqual([{ template_id: 9, template_name: '双十二券' }]);
    expect(formatTagError(inUse)).toContain('标签被优惠券模板引用');
    expect(formatTagError(inUse)).not.toContain('TAG_IN_USE');
  });
});
