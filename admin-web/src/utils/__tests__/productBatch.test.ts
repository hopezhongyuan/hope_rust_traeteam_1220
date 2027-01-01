import { describe, expect, it } from 'vitest';
import { ApiClientError } from '../../api/client';
import {
  BATCH_PRODUCT_LIMIT,
  batchActionLabel,
  batchFailureReason,
  batchResultSummary,
  buildBatchResultView,
  checkBatchScheduleTime,
  checkBatchSelection,
  formatBatchRequestError,
  scheduleStatusLabel,
  visibleBatchActions,
} from '../productBatch';

describe('25 商品批量上下架与批量定时工具', () => {
  it('空选与超过 100 个上限在前端先拦截', () => {
    const empty = checkBatchSelection([]);
    expect(empty.ok).toBe(false);
    expect(empty.error).toContain('请先选择');
    expect(empty.ids).toEqual([]);

    const hundred = checkBatchSelection(Array.from({ length: BATCH_PRODUCT_LIMIT }, (_, i) => i + 1));
    expect(hundred.ok).toBe(true);
    expect(hundred.error).toBe('');
    expect(hundred.ids).toHaveLength(100);

    const over = checkBatchSelection(Array.from({ length: 101 }, (_, i) => i + 1));
    expect(over.ok).toBe(false);
    expect(over.error).toContain('100');
    expect(over.error).toContain('101');
    expect(over.ids).toHaveLength(101);

    // 重复 ID 去重后再判断上限
    const dedup = checkBatchSelection([...Array.from({ length: 100 }, (_, i) => i + 1), 1]);
    expect(dedup.ok).toBe(true);
    expect(dedup.ids).toHaveLength(100);
  });

  it('按权限码隐藏批量动作：无 product:write 不显示上下架，无 product:schedule 不显示定时与取消定时', () => {
    expect(visibleBatchActions({ canWrite: true, canSchedule: true })).toEqual([
      'publish',
      'off_sale',
      'schedule',
      'cancel_schedule',
    ]);
    expect(visibleBatchActions({ canWrite: true, canSchedule: false })).toEqual(['publish', 'off_sale']);
    expect(visibleBatchActions({ canWrite: false, canSchedule: true })).toEqual(['schedule', 'cancel_schedule']);
    expect(visibleBatchActions({ canWrite: false, canSchedule: false })).toEqual([]);
  });

  it('结果摘要文案展示总数、成功、失败与执行时间，失败原因复用后端 code/message 中文口径', () => {
    const names = new Map<number, string>([
      [1, '云白针织衫'],
      [2, '曜石黑卫衣'],
      [3, '缺失商品'],
    ]);
    const publishView = buildBatchResultView(
      {
        action: 'publish',
        total: 3,
        success_count: 1,
        failure_count: 2,
        items: [
          { product_id: 1, success: true },
          { product_id: 2, success: false, code: 'PRODUCT_ALREADY_ON_SALE', message: '商品已上架' },
          { product_id: 3, success: false, code: 'PRODUCT_NOT_FOUND' },
        ],
      },
      names,
    );
    expect(publishView.label).toBe('批量上架');
    expect(publishView.items[0]).toMatchObject({ product_name: '云白针织衫', success: true, reason: '' });
    expect(publishView.items[1]).toMatchObject({ product_name: '曜石黑卫衣', success: false, reason: '商品已上架' });
    expect(publishView.items[1].reason).not.toContain('PRODUCT_ALREADY_ON_SALE');
    expect(publishView.items[2]).toMatchObject({ product_name: '缺失商品', success: false, reason: '商品不存在' });
    expect(batchResultSummary(publishView)).toBe('批量上架完成：共 3 个，成功 1 个，失败 2 个');

    const scheduleView = buildBatchResultView(
      {
        action: 'off_sale',
        total: 2,
        success_count: 1,
        failure_count: 1,
        scheduled_at: '2026-12-28T13:30:00Z',
        items: [
          { product_id: 1, success: true },
          { product_id: 2, success: false, code: 'SCHEDULE_ACTION_NOT_ALLOWED', message: '当前未上架，不能设置定时下架' },
        ],
      },
      { 1: '云白针织衫', 2: '曜石黑卫衣' },
    );
    expect(scheduleView.label).toBe('批量定时下架');
    expect(scheduleView.items[1].reason).toBe('当前未上架，不能设置定时下架');
    expect(scheduleView.items[1].reason).not.toContain('SCHEDULE_ACTION_NOT_ALLOWED');
    const summary = batchResultSummary(scheduleView);
    expect(summary).toContain('批量定时下架已设置');
    expect(summary).toContain('成功 1 个');
    expect(summary).toContain('失败 1 个');
    expect(summary).toContain('执行时间');
    expect(summary).toContain('21:30:00');

    const cancelView = buildBatchResultView(
      { action: 'cancel', total: 1, success_count: 1, failure_count: 0, items: [{ product_id: 1, success: true }] },
      names,
    );
    expect(batchResultSummary(cancelView)).toBe('批量取消定时完成：共 1 个，成功 1 个，失败 0 个');

    // 未命中的商品 ID 回退展示 #ID，空原因给出兜底
    const fallback = buildBatchResultView(
      { action: 'publish', total: 1, success_count: 0, failure_count: 1, items: [{ product_id: 99, success: false }] },
      {},
    );
    expect(fallback.items[0].product_name).toBe('商品 #99');
    expect(fallback.items[0].reason).toBe('操作失败（未返回原因）');
    expect(batchFailureReason({ code: 'PUBLISH_VALIDATION_FAILED', message: '上架校验未通过：缺少主图' }))
      .toBe('上架校验未通过：缺少主图');
    expect(batchFailureReason({ code: 'PUBLISH_VALIDATION_FAILED', message: '上架校验未通过：缺少主图' }))
      .not.toContain('PUBLISH_VALIDATION_FAILED');
    expect(batchActionLabel('on_sale')).toBe('批量定时上架');
    expect(batchActionLabel('cancel')).toBe('批量取消定时');
  });

  it('批量定时时间必须晚于当前 5 分钟以上', () => {
    const now = Date.parse('2026-12-28T12:00:00Z');
    expect(checkBatchScheduleTime(null, now).ok).toBe(false);
    expect(checkBatchScheduleTime('not-a-date', now).ok).toBe(false);
    expect(checkBatchScheduleTime('2026-12-28T12:04:59Z', now)).toEqual({
      ok: false,
      error: '定时时间需晚于当前时间 5 分钟以上',
    });
    expect(checkBatchScheduleTime('2026-12-28T12:05:00Z', now).ok).toBe(false);
    expect(checkBatchScheduleTime('2026-12-28T12:05:01Z', now)).toEqual({ ok: true, error: '' });
  });

  it('定时状态文案显示动作与执行时间，无定时返回空串', () => {
    expect(scheduleStatusLabel({ scheduled_action: 'on_sale', scheduled_at: '2026-12-28T13:30:00Z' }))
      .toBe('定时上架 2026-12-28 21:30:00');
    expect(scheduleStatusLabel({ scheduled_action: 'off_sale', scheduled_at: '2026-12-29T02:05:00Z' }))
      .toBe('定时下架 2026-12-29 10:05:00');
    expect(scheduleStatusLabel({ scheduled_action: null, scheduled_at: null })).toBe('');
    expect(scheduleStatusLabel({ scheduled_action: 'on_sale', scheduled_at: null })).toBe('');
  });

  it('请求级错误：403 提示所需操作权限，BATCH_LIMIT 明确提示上限，正文不含权限码与错误码', () => {
    const forbidden = new ApiClientError(403, { code: 'FORBIDDEN', message: '无权限执行该操作' }, '请求失败');
    const forbiddenText = formatBatchRequestError(forbidden, 'product:schedule');
    expect(forbiddenText).toContain('商品定时');
    expect(forbiddenText).toContain('联系管理员');
    expect(forbiddenText).not.toMatch(/403|FORBIDDEN|product:schedule/);

    const limit = new ApiClientError(
      400,
      { code: 'BATCH_LIMIT', message: '单批最多 100 个商品，整批不处理', details: { limit: 100, count: 101 } },
      '请求失败',
    );
    const limitText = formatBatchRequestError(limit, 'product:write');
    expect(limitText).toContain('100');
    expect(limitText).toContain('101');
    expect(limitText).toContain('整批未处理');

    const validation = new ApiClientError(400, { code: 'SCHEDULE_TIME_TOO_SOON', message: '定时时间需晚于当前时间 5 分钟以上' }, '请求失败');
    expect(formatBatchRequestError(validation, 'product:schedule')).toContain('5 分钟');
    expect(formatBatchRequestError(new Error('网络异常'), 'product:write')).toBe('网络异常');
  });
});
