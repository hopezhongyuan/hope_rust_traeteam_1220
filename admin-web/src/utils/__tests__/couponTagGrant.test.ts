import { describe, expect, it, vi } from 'vitest';
import type {
  CouponTagGrantBatchItem,
  CouponTagGrantBatchView,
  CouponTagGrantPreview,
} from '../../api/marketing';
import {
  beginTagGrantAttempt,
  buildTagGrantIdempotencyKey,
  canRetryTagGrantBatch,
  canSubmitTagGrant,
  completeTagGrantAttempt,
  initialTagGrantState,
  isTagGrantTerminal,
  resolveTagGrantIdempotency,
  runTagGrantRetry,
  runTagGrantSubmission,
  selectGrantTag,
  switchGrantTarget,
  tagGrantBatchRouteQuery,
  tagGrantBatchStatusChip,
  tagGrantBatchStatusLabel,
  tagGrantBatchSummary,
  tagGrantBlockReasonText,
  tagGrantDeltaView,
  tagGrantErrorMessage,
  tagGrantExplanationLabels,
  tagGrantExportSuccessText,
  tagGrantHistoryRetryRequired,
  tagGrantItemErrorText,
  tagGrantItemStatusText,
  tagGrantPreviewNotices,
  tagGrantProgressText,
  TAG_GRANT_EXPORT_AUDIT_NOTICE,
  TAG_GRANT_HISTORY_METRIC_LABEL,
  TAG_GRANT_HISTORY_RETRY_HINT,
  TAG_GRANT_HISTORY_TAB_HINT,
  type TagGrantBatchApi,
  type TagGrantSelectionState,
} from '../couponTagGrant';

const FORBIDDEN_MERCHANT_PATTERN = /(?:[A-Z]{2,}_[A-Z0-9_]+|\b[45]\d{2}\b|[a-z]+:[a-z]+|幂等键|idempotency|block_reason|error_code|skip_reason|user_id|tag_id)/i;

function makePreview(overrides: Partial<CouponTagGrantPreview> = {}): CouponTagGrantPreview {
  return {
    template_id: 12,
    template_name: '新客立减 10 元',
    template_status: 'enabled',
    template_state: 'active',
    remaining_qty: 500,
    tag_id: 8,
    tag_name: '高意向客户',
    tag_layer: 'manual',
    tag_status: 'enabled',
    total_member_count: 200,
    disabled_user_count: 5,
    missing_user_count: 0,
    already_owned_count: 0,
    history_item_count: 0,
    eligible_count: 195,
    batch_limit: 50000,
    within_batch_limit: true,
    budget_sufficient: true,
    sample_users: [],
    generated_at: '2027-01-02T12:00:00+08:00',
    ...overrides,
  };
}

function makeBatch(overrides: Partial<CouponTagGrantBatchView> = {}): CouponTagGrantBatchView {
  const base: CouponTagGrantBatchView = {
    id: 31,
    template_id: 12,
    template_name: '新客立减 10 元',
    tag_id: 8,
    tag_name: '高意向客户',
    status: 'pending',
    idempotency_key: 'coupon-tag:12:8:abc',
    remark: '元旦回馈',
    preview: {
      member_count: 200,
      disabled_count: 5,
      missing_user_count: 0,
      already_owned_count: 0,
      history_item_count: 0,
      eligible_count: 195,
      remaining_qty: 500,
      captured_at: '2027-01-02T12:00:00+08:00',
    },
    snapshot: {
      captured_at: null,
      member_count: 0,
      disabled_count: 0,
      missing_user_count: 0,
      already_owned_count: 0,
      history_item_count: 0,
      eligible_count: 0,
      remaining_qty: 0,
      budget_required: 0,
      budget_reserved: 0,
    },
    delta: {
      member_count: 0,
      disabled_count: 0,
      missing_user_count: 0,
      already_owned_count: 0,
      history_item_count: 0,
      eligible_count: 0,
      remaining_qty: 0,
      explanation_codes: [],
      note: null,
    },
    counters: { total: 0, processed: 0, pending: 0, granted: 0, failed: 0, skipped: 0 },
    block_reason_code: null,
    block_reason_message: null,
    last_error_code: null,
    last_error_message: null,
    retry_count: 0,
    created_by: 9001,
    created_by_name: '林若溪',
    created_at: '2027-01-02T12:00:00+08:00',
    started_at: null,
    finished_at: null,
    updated_at: '2027-01-02T12:00:00+08:00',
    idempotent: false,
  };
  return { ...base, ...overrides };
}

function makeItem(overrides: Partial<CouponTagGrantBatchItem> = {}): CouponTagGrantBatchItem {
  return {
    id: 5001,
    batch_id: 31,
    user_id: 1001,
    user_no: 'U100001',
    nickname: '周予涵',
    status: 'granted',
    skip_reason: null,
    error_code: null,
    error_message: null,
    attempts: 1,
    instance_id: 88001,
    grant_id: 77001,
    created_at: '2027-01-02T12:00:05+08:00',
    processed_at: '2027-01-02T12:00:06+08:00',
    updated_at: '2027-01-02T12:00:06+08:00',
    ...overrides,
  };
}

describe('按标签发券：目标人群切换与选择状态', () => {
  it('初始为按用户 ID，切换目标清空标签与幂等状态，重复选择同一目标保持原状态', () => {
    const initial = initialTagGrantState();
    expect(initial).toEqual({ target: 'users', tagId: null, idempotency: null });

    const toTag = switchGrantTarget(initial, 'tag');
    expect(toTag).toEqual({ target: 'tag', tagId: null, idempotency: null });
    expect(switchGrantTarget(toTag, 'tag')).toBe(toTag);

    const picked = selectGrantTag(toTag, 8);
    expect(picked.tagId).toBe(8);
    expect(picked.idempotency).toBeNull();

    const withIdem = { ...picked, idempotency: { key: 'coupon-tag:12:8:abc', signature: '12:8:' } };
    // 重复选择同一标签不重置幂等状态
    expect(selectGrantTag(withIdem, 8)).toBe(withIdem);

    // 换标签重置幂等状态
    const changed = selectGrantTag(withIdem, 9);
    expect(changed.tagId).toBe(9);
    expect(changed.idempotency).toBeNull();

    // 切回全部启用用户时清空标签与幂等状态
    const back = switchGrantTarget(withIdem, 'all');
    expect(back).toEqual({ target: 'all', tagId: null, idempotency: null });
  });

  it('批量生成幂等键格式正确、互不重复且不超过 64 字符', () => {
    const keys = new Set<string>();
    for (let i = 0; i < 200; i += 1) {
      const key = buildTagGrantIdempotencyKey(12, 8);
      expect(key.startsWith('coupon-tag:12:8:')).toBe(true);
      expect(key.length).toBeLessThanOrEqual(64);
      expect(key.length).toBeGreaterThan('coupon-tag:12:8:'.length);
      keys.add(key);
    }
    expect(keys.size).toBe(200);

    const huge = buildTagGrantIdempotencyKey(9007199254740991, 9007199254740991, 'abcdef0123456789');
    expect(huge.length).toBeLessThanOrEqual(64);
    expect(huge.startsWith('coupon-tag:9007199254740991:9007199254740991:')).toBe(true);
  });

  it('同一次提交复用幂等键，换标签或改备注重新生成', () => {
    const first = resolveTagGrantIdempotency(null, { templateId: 12, tagId: 8, remark: ' 元旦回馈 ' }, 'aaaa1111');
    expect(first.reused).toBe(false);
    expect(first.key).toBe('coupon-tag:12:8:aaaa1111');
    expect(first.signature).toBe('12:8:元旦回馈');

    const retrySame = resolveTagGrantIdempotency(first, { templateId: 12, tagId: 8, remark: '元旦回馈' }, 'bbbb2222');
    expect(retrySame.reused).toBe(true);
    expect(retrySame.key).toBe(first.key);

    const otherTag = resolveTagGrantIdempotency(first, { templateId: 12, tagId: 9, remark: '元旦回馈' }, 'cccc3333');
    expect(otherTag.reused).toBe(false);
    expect(otherTag.key).toBe('coupon-tag:12:9:cccc3333');

    const otherRemark = resolveTagGrantIdempotency(first, { templateId: 12, tagId: 8, remark: '新年回馈' }, 'dddd4444');
    expect(otherRemark.reused).toBe(false);
    expect(otherRemark.key).not.toBe(first.key);
  });
});

describe('按标签发券：圈人预览与差异展示', () => {
  it('预览展示命中/去重后可发/已排除/剩余量，并对预算不足与超上限给出提示', () => {
    expect(tagGrantPreviewNotices(makePreview())).toEqual([]);
    expect(canSubmitTagGrant(makePreview())).toBe(true);

    const noBudget = tagGrantPreviewNotices(makePreview({ eligible_count: 195, remaining_qty: 100, budget_sufficient: false }));
    expect(noBudget).toHaveLength(1);
    expect(noBudget[0].level).toBe('warn');
    expect(noBudget[0].text).toContain('整批将被拦截');
    expect(noBudget[0].text).toContain('195');
    expect(noBudget[0].text).toContain('100');
    // 预算不足允许提交，由执行闸门整批拦截
    expect(canSubmitTagGrant(makePreview({ remaining_qty: 100, budget_sufficient: false }))).toBe(true);

    const empty = tagGrantPreviewNotices(makePreview({ eligible_count: 0 }));
    expect(empty.some((n) => n.level === 'error' && n.text.includes('没有可发放用户'))).toBe(true);
    expect(canSubmitTagGrant(makePreview({ eligible_count: 0 }))).toBe(false);

    const overLimit = tagGrantPreviewNotices(makePreview({ eligible_count: 50001, within_batch_limit: false }));
    expect(overLimit.some((n) => n.level === 'error' && n.text.includes('50000'))).toBe(true);
    expect(canSubmitTagGrant(makePreview({ eligible_count: 50001, within_batch_limit: false }))).toBe(false);

    const offShelf = tagGrantPreviewNotices(makePreview({ template_status: 'disabled', template_state: 'disabled' }));
    expect(offShelf.some((n) => n.level === 'warn' && n.text.includes('不是启用且可发放状态'))).toBe(true);

    const disabledTag = tagGrantPreviewNotices(makePreview({ tag_status: 'disabled' }));
    expect(disabledTag.some((n) => n.level === 'error' && n.text.includes('已停用或已合并'))).toBe(true);
    expect(canSubmitTagGrant(makePreview({ tag_status: 'disabled' }))).toBe(false);

    for (const notice of [...noBudget, ...empty, ...overLimit, ...offShelf, ...disabledTag]) {
      expect(notice.text).not.toMatch(FORBIDDEN_MERCHANT_PATTERN);
    }
  });

  it('未执行时无快照差异；执行后按预览→快照给出中文差异、原因与说明', () => {
    const pending = makeBatch();
    const before = tagGrantDeltaView(pending);
    expect(before.hasSnapshot).toBe(false);
    expect(before.lines).toEqual([]);
    expect(before.explanations).toEqual([]);

    const executed = makeBatch({
      status: 'running',
      snapshot: {
        captured_at: '2027-01-02T12:00:05+08:00',
        member_count: 203,
        disabled_count: 6,
        missing_user_count: 0,
        already_owned_count: 2,
        history_item_count: 0,
        eligible_count: 195,
        remaining_qty: 500,
        budget_required: 195,
        budget_reserved: 195,
      },
      delta: {
        member_count: 3,
        disabled_count: 1,
        missing_user_count: 0,
        already_owned_count: 2,
        history_item_count: 0,
        eligible_count: 0,
        remaining_qty: 0,
        explanation_codes: ['TAG_MEMBERS_CHANGED', 'TAG_DISABLED_COUNT_CHANGED', 'TAG_ALREADY_OWNED_CHANGED'],
        note: '执行快照较创建预览：成员 +3（禁用 +1、已持有 +2），可发人数 195 → 195',
      },
    });
    const view = tagGrantDeltaView(executed);
    expect(view.hasSnapshot).toBe(true);
    expect(view.consistent).toBe(false);
    expect(view.lines).toEqual([
      '标签成员总数：200 → 203（+3）',
      '禁用用户排除数：5 → 6（+1）',
      '已持有用户排除数：0 → 2（+2）',
    ]);
    expect(view.explanations).toEqual(['标签成员总数变化', '禁用用户排除数变化', '已持有用户排除数变化']);
    expect(view.note).toContain('成员 +3');
    expect(view.note).not.toContain('TAG_MEMBERS_CHANGED');

    const same = tagGrantDeltaView(makeBatch({
      snapshot: { ...executed.snapshot, captured_at: '2027-01-02T12:00:05+08:00', member_count: 200, disabled_count: 5, already_owned_count: 0 },
      delta: { ...executed.delta, member_count: 0, disabled_count: 0, already_owned_count: 0, explanation_codes: [], note: null },
    }));
    expect(same.lines).toEqual([]);
    expect(same.consistent).toBe(true);
    expect(same.explanations).toEqual([]);
  });

  it('差异解释码只展示中文标签，未知码不外露', () => {
    expect(tagGrantExplanationLabels(['TAG_BUDGET_CHANGED', 'TAG_MISSING_USER_CHANGED'])).toEqual(['模板剩余发放量变化', '用户缺失数变化']);
    expect(tagGrantExplanationLabels(['UNKNOWN_INTERNAL_CODE'])).toEqual([]);
    expect(tagGrantExplanationLabels(null)).toEqual([]);
  });

  it('历史记录排除数在预览与批次详情按「已有历史发放记录、需回原批次重试」口径展示，不写成已持有', () => {
    expect(TAG_GRANT_HISTORY_METRIC_LABEL).toContain('已有历史发放记录');
    expect(TAG_GRANT_HISTORY_METRIC_LABEL).toContain('原批次重试');
    expect(TAG_GRANT_HISTORY_METRIC_LABEL).not.toContain('已持有');
    expect(TAG_GRANT_HISTORY_RETRY_HINT).toBe('已有历史发放记录，请在原批次重试。');
    expect(TAG_GRANT_HISTORY_TAB_HINT).toContain('按标签发券批次');

    const previewWithHistory = makePreview({
      total_member_count: 200,
      disabled_user_count: 5,
      already_owned_count: 2,
      history_item_count: 3,
      eligible_count: 190,
    });
    const notices = tagGrantPreviewNotices(previewWithHistory);
    const historyNotice = notices.find((n) => n.text.includes('已有历史发放记录'));
    expect(historyNotice).toBeTruthy();
    expect(historyNotice?.text).toContain('已有历史发放记录，请在原批次重试');
    expect(historyNotice?.text).toContain('3 人');
    expect(historyNotice?.text).toContain('按标签发券批次');
    expect(historyNotice?.text).not.toContain('已持有');
    expect(historyNotice?.text).not.toMatch(FORBIDDEN_MERCHANT_PATTERN);
    // 历史记录排除不影响提交（可发人数仍大于 0）
    expect(canSubmitTagGrant(previewWithHistory)).toBe(true);
    // 历史人数为 0 时不出提示
    expect(tagGrantPreviewNotices(makePreview()).some((n) => n.text.includes('历史发放记录'))).toBe(false);
  });

  it('历史发放记录差异码展示中文原因并提示回原批次重试', () => {
    const batch = makeBatch({
      status: 'running',
      preview: { ...makeBatch().preview, history_item_count: 0 },
      snapshot: {
        captured_at: '2027-01-02T12:00:05+08:00',
        member_count: 200,
        disabled_count: 5,
        missing_user_count: 0,
        already_owned_count: 0,
        history_item_count: 1,
        eligible_count: 194,
        remaining_qty: 500,
        budget_required: 194,
        budget_reserved: 194,
      },
      delta: {
        member_count: 0,
        disabled_count: 0,
        missing_user_count: 0,
        already_owned_count: 0,
        history_item_count: 1,
        eligible_count: -1,
        remaining_qty: 0,
        explanation_codes: ['TAG_HISTORY_ITEM_CHANGED'],
        note: '执行快照较创建预览：成员 0（历史明细 +1），可发人数 195 → 194；1 人已有历史发放记录，请在原批次重试',
      },
    });
    const view = tagGrantDeltaView(batch);
    expect(view.lines).toContain('历史记录排除数：0 → 1（+1）');
    expect(view.explanations).toEqual(['历史发放记录排除数变化']);
    expect(view.explanations.join('、')).not.toContain('TAG_HISTORY_ITEM_CHANGED');
    expect(view.historyRetryRequired).toBe(true);
    expect(view.note).toContain('已有历史发放记录，请在原批次重试');

    expect(tagGrantHistoryRetryRequired(batch)).toBe(true);
    // 差值为 0 但快照仍有历史人数时也需提示
    expect(tagGrantHistoryRetryRequired(makeBatch({
      snapshot: { ...batch.snapshot, history_item_count: 2 },
      delta: { ...batch.delta, history_item_count: 0, explanation_codes: [] },
    }))).toBe(true);
    expect(tagGrantHistoryRetryRequired(makeBatch())).toBe(false);
  });

  it('明细导出成功提示包含已记录审计日志文案', () => {
    expect(TAG_GRANT_EXPORT_AUDIT_NOTICE).toBe('本次导出已记录审计日志');
    const text = tagGrantExportSuccessText('coupon-tag-grant-31.csv');
    expect(text).toContain('coupon-tag-grant-31.csv');
    expect(text).toContain('本次导出已记录审计日志');
    expect(text).not.toMatch(FORBIDDEN_MERCHANT_PATTERN);
  });
});

describe('按标签发券：状态文案、拦截原因与错误清洗', () => {
  it('批次/明细状态与拦截原因使用中文业务文案且不含技术码', () => {
    expect(tagGrantBatchStatusLabel('pending')).toBe('待执行');
    expect(tagGrantBatchStatusLabel('running')).toBe('执行中');
    expect(tagGrantBatchStatusLabel('succeeded')).toBe('发放成功');
    expect(tagGrantBatchStatusLabel('partial_failed')).toBe('部分失败');
    expect(tagGrantBatchStatusLabel('blocked')).toBe('整批拦截');
    expect(tagGrantBatchStatusLabel('weird')).toBe('处理中');
    expect(tagGrantBatchStatusChip('succeeded')).toBe('chip-green');
    expect(tagGrantBatchStatusChip('blocked')).toBe('chip-red');

    expect(tagGrantItemStatusText(makeItem({ status: 'skipped', skip_reason: 'already_owned' }))).toBe('已持有该券');
    expect(tagGrantItemStatusText(makeItem({ status: 'skipped', skip_reason: 'limit_reached' }))).toBe('已达每人限领');
    expect(tagGrantItemStatusText(makeItem({ status: 'skipped', skip_reason: 'user_missing' }))).toBe('用户已不存在');
    expect(tagGrantItemStatusText(makeItem({ status: 'failed' }))).toBe('发放失败');
    expect(tagGrantItemErrorText(makeItem({ status: 'failed', error_message: '409 COUPON_TAG_GRANT_ITEM_FAILED：发券明细写入失败' })))
      .not.toMatch(FORBIDDEN_MERCHANT_PATTERN);
    expect(tagGrantItemErrorText(makeItem({ status: 'failed', error_message: 'COUPON_TAG_GRANT_ITEM_FAILED' }))).toBe('发券明细写入失败，可重试。');
    expect(tagGrantItemErrorText(makeItem({ status: 'granted' }))).toBe('');

    const blocked = makeBatch({
      status: 'blocked',
      block_reason_code: 'COUPON_TAG_BUDGET_INSUFFICIENT',
      block_reason_message: '剩余发放量不足：需要 195 张，剩余 100 张',
      counters: { total: 0, processed: 0, pending: 0, granted: 0, failed: 0, skipped: 0 },
    });
    const reason = tagGrantBlockReasonText(blocked);
    expect(reason).toContain('整批已拦截');
    expect(reason).toContain('195');
    expect(reason).not.toContain('COUPON_TAG_BUDGET_INSUFFICIENT');

    const unknown = tagGrantBlockReasonText(makeBatch({
      status: 'blocked',
      block_reason_code: 'SOME_NEW_CODE',
      block_reason_message: 'HTTP 409 SOME_NEW_CODE：模板异常',
    }));
    expect(unknown).not.toMatch(FORBIDDEN_MERCHANT_PATTERN);
    expect(unknown).not.toBe('');

    expect(tagGrantBlockReasonText(makeBatch({ status: 'succeeded' }))).toBe('');

    const summaries = [
      tagGrantBatchSummary(makeBatch({ status: 'succeeded', counters: { total: 195, processed: 195, pending: 0, granted: 195, failed: 0, skipped: 0 } })),
      tagGrantBatchSummary(makeBatch({ status: 'partial_failed', counters: { total: 195, processed: 80, pending: 115, granted: 78, failed: 2, skipped: 0 } })),
      tagGrantBatchSummary(blocked),
      tagGrantBatchSummary(makeBatch({ status: 'running', counters: { total: 195, processed: 80, pending: 115, granted: 80, failed: 0, skipped: 0 } })),
      tagGrantProgressText(makeBatch({ counters: { total: 195, processed: 80, pending: 115, granted: 80, failed: 0, skipped: 0 } })),
    ];
    for (const text of summaries) {
      expect(text).not.toMatch(FORBIDDEN_MERCHANT_PATTERN);
      expect(text).not.toMatch(/[\u{1F300}-\u{1FAFF}\u{2600}-\u{27BF}]/u);
    }
    expect(tagGrantBatchSummary(blocked)).toBe('整批已拦截，未发放任何券。');
    expect(tagGrantBatchSummary(makeBatch({ status: 'partial_failed', counters: { total: 195, processed: 80, pending: 115, granted: 78, failed: 2, skipped: 0 } })))
      .toContain('可重试继续发放');
  });

  it('错误清洗映射中文业务语，去除状态码、英文码、权限码与幂等键', () => {
    const cases: Array<[unknown, string]> = [
      [{ code: 'COUPON_TAG_BATCH_LIMIT_EXCEEDED' }, '50000'],
      [{ code: 'COUPON_TAG_NO_ELIGIBLE_USER' }, '没有可发放用户'],
      [{ code: 'COUPON_TAG_BUDGET_INSUFFICIENT' }, '整批已拦截'],
      [{ code: 'COUPON_TAG_BATCH_NOT_RETRYABLE' }, '不可重试'],
      [{ code: 'COUPON_TAG_BATCH_NOT_FOUND' }, '批次不存在'],
      [{ code: 'IDEMPOTENCY_CONFLICT' }, '重新发起发放'],
      [{ code: 'TAG_DISABLED' }, '已停用或已合并'],
      [{ code: 'TAG_NOT_FOUND' }, '标签不存在'],
      [{ code: 'TAG_IN_USE' }, '已被优惠券引用'],
      [{ code: 'COUPON_OFF_SHELF' }, '已停用'],
      [{ code: 'COUPON_EXPIRED' }, '已过期'],
    ];
    for (const [err, expected] of cases) {
      const msg = tagGrantErrorMessage(err);
      expect(msg).toContain(expected);
      expect(msg).not.toMatch(FORBIDDEN_MERCHANT_PATTERN);
    }

    expect(tagGrantErrorMessage({ status: 403, code: 'FORBIDDEN', message: '无权限 marketing:coupon' })).toBe('当前账号没有该操作权限，请联系超级管理员。');
    expect(tagGrantErrorMessage({ status: 409, code: 'IDEMPOTENCY_CONFLICT', message: '幂等键已用于不同的发放请求：coupon-tag:12:8:abc' }))
      .not.toContain('coupon-tag:12:8:abc');
    expect(tagGrantErrorMessage({ status: 400, code: 'VALIDATION_ERROR', message: '409 VALIDATION_ERROR：tag_id 参数无效' }))
      .not.toMatch(FORBIDDEN_MERCHANT_PATTERN);
    expect(tagGrantErrorMessage({ status: 500, message: '' }, '发放失败，请稍后重试。')).toBe('发放失败，请稍后重试。');
    expect(tagGrantErrorMessage(new Error('HTTP 500 INTERNAL_ERROR：服务异常'), '发放失败，请稍后重试。')).not.toMatch(FORBIDDEN_MERCHANT_PATTERN);
  });
});

describe('按标签发券：串行流程、终态与重试', () => {
  it('创建 → 执行 → 轮询直到成功，串行调用且轮询到终态停止', async () => {
    const calls: string[] = [];
    const running = makeBatch({
      status: 'running',
      counters: { total: 195, processed: 80, pending: 115, granted: 80, failed: 0, skipped: 0 },
    });
    const done = makeBatch({
      status: 'succeeded',
      counters: { total: 195, processed: 195, pending: 0, granted: 195, failed: 0, skipped: 0 },
    });
    const api: TagGrantBatchApi = {
      createBatch: vi.fn(async () => { calls.push('create'); return makeBatch({ status: 'pending' }); }),
      executeBatch: vi.fn(async () => { calls.push('execute'); return running; }),
      getBatch: vi.fn(async () => { calls.push('get'); return done; }),
      retryBatch: vi.fn(async () => { throw new Error('unexpected retry'); }),
    };
    const updates: string[] = [];
    const result = await runTagGrantSubmission(
      api,
      { templateId: 12, tagId: 8, idempotencyKey: 'coupon-tag:12:8:key', remark: ' 元旦回馈 ' },
      { pollIntervalMs: 0, sleep: async () => {}, onUpdate: (b) => updates.push(b.status) },
    );
    expect(result.status).toBe('succeeded');
    expect(calls).toEqual(['create', 'execute', 'get']);
    expect(api.createBatch).toHaveBeenCalledWith(12, { tag_id: 8, idempotency_key: 'coupon-tag:12:8:key', remark: '元旦回馈' });
    expect(updates).toEqual(['pending', 'running', 'running', 'succeeded']);
    expect(isTagGrantTerminal(result.status)).toBe(true);
  });

  it('执行即被拦截时直接返回 blocked，不再轮询', async () => {
    const calls: string[] = [];
    const blocked = makeBatch({
      status: 'blocked',
      block_reason_code: 'COUPON_TAG_BUDGET_INSUFFICIENT',
      block_reason_message: '剩余发放量不足',
    });
    const api: TagGrantBatchApi = {
      createBatch: vi.fn(async () => { calls.push('create'); return makeBatch({ status: 'pending' }); }),
      executeBatch: vi.fn(async () => { calls.push('execute'); return blocked; }),
      getBatch: vi.fn(async () => { calls.push('get'); return blocked; }),
      retryBatch: vi.fn(async () => { throw new Error('unexpected retry'); }),
    };
    const result = await runTagGrantSubmission(
      api,
      { templateId: 12, tagId: 8, idempotencyKey: 'coupon-tag:12:8:key' },
      { pollIntervalMs: 0, sleep: async () => {} },
    );
    expect(result.status).toBe('blocked');
    expect(calls).toEqual(['create', 'execute']);
    expect(canRetryTagGrantBatch(result)).toBe(true);
    expect(canRetryTagGrantBatch(makeBatch({ status: 'pending' }))).toBe(false);
    expect(canRetryTagGrantBatch(makeBatch({ status: 'succeeded' }))).toBe(false);
  });

  it('轮询到 partial_failed 停止，重试后继续轮询直至成功', async () => {
    const partial = makeBatch({
      status: 'partial_failed',
      counters: { total: 195, processed: 80, pending: 113, granted: 80, failed: 2, skipped: 0 },
      last_error_code: 'COUPON_TAG_GRANT_ITEM_FAILED',
      last_error_message: '发券明细写入失败，可重试',
    });
    const running = makeBatch({
      status: 'running',
      counters: { total: 195, processed: 80, pending: 113, granted: 80, failed: 2, skipped: 0 },
    });
    const done = makeBatch({
      status: 'succeeded',
      counters: { total: 195, processed: 195, pending: 0, granted: 195, failed: 0, skipped: 0 },
      retry_count: 1,
    });
    const calls: string[] = [];
    const api: TagGrantBatchApi = {
      createBatch: vi.fn(async () => makeBatch({ status: 'pending' })),
      executeBatch: vi.fn(async () => { calls.push('execute'); return partial; }),
      getBatch: vi.fn(async () => { calls.push('get'); return done; }),
      retryBatch: vi.fn(async () => { calls.push('retry'); return running; }),
    };
    const first = await runTagGrantSubmission(
      api,
      { templateId: 12, tagId: 8, idempotencyKey: 'coupon-tag:12:8:key' },
      { pollIntervalMs: 0, sleep: async () => {} },
    );
    expect(first.status).toBe('partial_failed');
    expect(calls).toEqual(['execute']);

    const retried = await runTagGrantRetry(
      api,
      { templateId: 12, batchId: first.id },
      { pollIntervalMs: 0, sleep: async () => {} },
    );
    expect(retried.status).toBe('succeeded');
    expect(calls).toEqual(['execute', 'retry', 'get']);
    expect(api.retryBatch).toHaveBeenCalledWith(12, 31);
    expect(api.getBatch).toHaveBeenCalledWith(12, 31);
  });

  it('blocked 重试后仍被拦截时保持 blocked；重试接口直接返回终态时不再轮询', async () => {
    const blocked = makeBatch({
      status: 'blocked',
      block_reason_code: 'COUPON_TAG_BUDGET_INSUFFICIENT',
      retry_count: 1,
    });
    const api = {
      getBatch: vi.fn(async () => blocked),
      retryBatch: vi.fn(async () => blocked),
    };
    const result = await runTagGrantRetry(api, { templateId: 12, batchId: 31 }, { pollIntervalMs: 0, sleep: async () => {} });
    expect(result.status).toBe('blocked');
    expect(api.getBatch).not.toHaveBeenCalled();

    const succeeded = makeBatch({ status: 'succeeded', idempotent: true });
    const api2 = {
      getBatch: vi.fn(async () => succeeded),
      retryBatch: vi.fn(async () => succeeded),
    };
    const second = await runTagGrantRetry(api2, { templateId: 12, batchId: 31 }, { pollIntervalMs: 0, sleep: async () => {} });
    expect(second.status).toBe('succeeded');
    expect(api2.getBatch).not.toHaveBeenCalled();
  });

  it('创建返回已存在运行中批次时跳过执行直接轮询；取消后停止轮询', async () => {
    const running = makeBatch({ status: 'running' });
    const api: TagGrantBatchApi = {
      createBatch: vi.fn(async () => running),
      executeBatch: vi.fn(async () => { throw new Error('unexpected execute'); }),
      getBatch: vi.fn(async () => makeBatch({ status: 'succeeded' })),
      retryBatch: vi.fn(async () => { throw new Error('unexpected retry'); }),
    };
    const result = await runTagGrantSubmission(
      api,
      { templateId: 12, tagId: 8, idempotencyKey: 'coupon-tag:12:8:key' },
      { pollIntervalMs: 0, sleep: async () => {} },
    );
    expect(result.status).toBe('succeeded');
    expect(api.executeBatch).not.toHaveBeenCalled();
    expect(api.getBatch).toHaveBeenCalledTimes(1);

    const cancelledApi: TagGrantBatchApi = {
      createBatch: vi.fn(async () => makeBatch({ status: 'pending' })),
      executeBatch: vi.fn(async () => running),
      getBatch: vi.fn(async () => makeBatch({ status: 'succeeded' })),
      retryBatch: vi.fn(async () => running),
    };
    const stopped = await runTagGrantSubmission(
      cancelledApi,
      { templateId: 12, tagId: 8, idempotencyKey: 'coupon-tag:12:8:key' },
      { pollIntervalMs: 10, isCancelled: () => true },
    );
    expect(stopped.status).toBe('running');
    expect(cancelledApi.getBatch).not.toHaveBeenCalled();
  });

  it('批次详情跳转参数包含模板、批次与批次页签', () => {
    expect(tagGrantBatchRouteQuery(12, 31)).toEqual({ template_id: '12', tab: 'batches', batch_id: '31' });
  });

  it('在途重复提交仍复用同一幂等键；终态后再次提交生成新键并创建新批次', async () => {
    const input = { templateId: 12, tagId: 8, remark: '元旦回馈' };
    const baseState: TagGrantSelectionState = { target: 'tag', tagId: 8, idempotency: null };

    // 在途第一次提交生成键
    const first = beginTagGrantAttempt(baseState, input, 'uuidA');
    expect(first.reused).toBe(false);
    expect(first.key).toBe('coupon-tag:12:8:uuidA');

    // 未进入终态（在途/失败重试）再次提交复用同一键
    const duplicate = beginTagGrantAttempt(first.state, input, 'uuidB');
    expect(duplicate.reused).toBe(true);
    expect(duplicate.key).toBe(first.key);

    // 非终态不重置幂等状态
    expect(completeTagGrantAttempt(first.state, 'pending')).toBe(first.state);
    expect(completeTagGrantAttempt(first.state, 'running')).toBe(first.state);

    // 模拟完整两次提交：第一次终态后重置，第二次生成新键并创建新批次
    const createCalls: Array<{ tag_id: number; idempotency_key: string }> = [];
    let seq = 0;
    const api: TagGrantBatchApi = {
      createBatch: vi.fn(async (_templateId, body) => {
        createCalls.push({ tag_id: body.tag_id, idempotency_key: body.idempotency_key });
        seq += 1;
        return makeBatch({ id: seq, status: 'pending' });
      }),
      executeBatch: vi.fn(async (_templateId, batchId) => makeBatch({
        id: batchId,
        status: 'succeeded',
        counters: { total: 1, processed: 1, pending: 0, granted: 1, failed: 0, skipped: 0 },
      })),
      getBatch: vi.fn(async () => { throw new Error('unexpected poll'); }),
      retryBatch: vi.fn(async () => { throw new Error('unexpected retry'); }),
    };

    const runOnce = async (state: TagGrantSelectionState, uuid: string) => {
      const attempt = beginTagGrantAttempt(state, input, uuid);
      const result = await runTagGrantSubmission(
        api,
        { ...input, idempotencyKey: attempt.key },
        { pollIntervalMs: 0, sleep: async () => {} },
      );
      const nextState = completeTagGrantAttempt(attempt.state, result.status);
      return { result, nextState, key: attempt.key };
    };

    const run1 = await runOnce(baseState, 'uuidA');
    expect(run1.result.status).toBe('succeeded');
    expect(run1.nextState.idempotency).toBeNull();

    const run2 = await runOnce(run1.nextState, 'uuidC');
    expect(run2.key).not.toBe(run1.key);
    expect(run2.key).toBe('coupon-tag:12:8:uuidC');
    expect(run2.result.id).toBe(2);
    expect(createCalls).toEqual([
      { tag_id: 8, idempotency_key: 'coupon-tag:12:8:uuidA' },
      { tag_id: 8, idempotency_key: 'coupon-tag:12:8:uuidC' },
    ]);
    expect(api.executeBatch).toHaveBeenCalledTimes(2);

    // partial_failed / blocked 同样视为终态并重置幂等状态
    for (const status of ['partial_failed', 'blocked'] as const) {
      const attempt = beginTagGrantAttempt(baseState, input, `uuid-${status}`);
      const reset = completeTagGrantAttempt(attempt.state, status);
      expect(reset.idempotency).toBeNull();
      const next = beginTagGrantAttempt(reset, input, `uuid-next-${status}`);
      expect(next.reused).toBe(false);
      expect(next.key).not.toBe(attempt.key);
    }

    // 创建阶段网络失败（未终态）保留幂等状态，重试仍复用同键
    const failingApi: TagGrantBatchApi = {
      createBatch: vi.fn(async () => { throw new Error('network down'); }),
      executeBatch: vi.fn(async () => makeBatch()),
      getBatch: vi.fn(async () => makeBatch()),
      retryBatch: vi.fn(async () => makeBatch()),
    };
    const attempt = beginTagGrantAttempt(baseState, input, 'uuidFail');
    await expect(runTagGrantSubmission(
      failingApi,
      { ...input, idempotencyKey: attempt.key },
      { pollIntervalMs: 0, sleep: async () => {} },
    )).rejects.toThrow('network down');
    const retryAttempt = beginTagGrantAttempt(attempt.state, input, 'uuidOther');
    expect(retryAttempt.reused).toBe(true);
    expect(retryAttempt.key).toBe('coupon-tag:12:8:uuidFail');
  });
});
