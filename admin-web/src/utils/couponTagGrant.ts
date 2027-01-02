import type {
  CouponTagGrantBatchItem,
  CouponTagGrantBatchView,
  CouponTagGrantPreview,
} from '../api/marketing';
import { sanitizeMerchantMessage } from './merchantError';
import { marketingErrorMessage } from './marketing';

export type GrantTarget = 'users' | 'all' | 'tag';

export interface TagGrantIdempotencyState {
  key: string;
  signature: string;
}

export interface TagGrantSelectionState {
  target: GrantTarget;
  tagId: number | null;
  idempotency: TagGrantIdempotencyState | null;
}

export function initialTagGrantState(): TagGrantSelectionState {
  return { target: 'users', tagId: null, idempotency: null };
}

/** 切换发放对象：清空标签选择与幂等状态，避免把上一目标的键带到新目标。 */
export function switchGrantTarget(state: TagGrantSelectionState, next: GrantTarget): TagGrantSelectionState {
  if (state.target === next) return state;
  return { target: next, tagId: null, idempotency: null };
}

/** 选择/更换标签：标签变化时重置幂等状态；重复选择同一标签保持不变。 */
export function selectGrantTag(state: TagGrantSelectionState, tagId: number | null): TagGrantSelectionState {
  if (state.tagId === tagId) return state;
  return { ...state, tagId, idempotency: null };
}

export function generateUuid(): string {
  try {
    if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
      return crypto.randomUUID().replace(/-/g, '');
    }
  } catch {
    // 忽略不可用的加密实现，回退到时间戳 + 随机串
  }
  return `${Date.now().toString(16)}${Math.random().toString(16).slice(2, 12)}`;
}

/** 幂等键格式 coupon-tag:{template_id}:{tag_id}:{uuid}，总长不超过 64 字符。 */
export function buildTagGrantIdempotencyKey(templateId: number, tagId: number, uuid: string = generateUuid()): string {
  const suffix = String(uuid || '').replace(/[^A-Za-z0-9]/g, '');
  const prefix = `coupon-tag:${templateId}:${tagId}:`;
  if (prefix.length >= 64) return prefix.slice(0, 64);
  const room = 64 - prefix.length;
  const tail = (suffix || generateUuid().replace(/[^A-Za-z0-9]/g, '')).slice(0, room);
  return `${prefix}${tail}`;
}

/** 同一提交（模板 + 标签 + 备注一致）网络重试复用原键；任一变化重新生成。 */
export function resolveTagGrantIdempotency(
  current: TagGrantIdempotencyState | null,
  input: { templateId: number; tagId: number; remark: string },
  uuid: string = generateUuid(),
): TagGrantIdempotencyState & { reused: boolean } {
  const signature = `${input.templateId}:${input.tagId}:${input.remark.trim()}`;
  if (current && current.key && current.signature === signature) {
    return { key: current.key, signature, reused: true };
  }
  return { key: buildTagGrantIdempotencyKey(input.templateId, input.tagId, uuid), signature, reused: false };
}

/** 发起一次提交：同一提交（模板 + 标签 + 备注一致）在途重试复用原幂等键。 */
export function beginTagGrantAttempt(
  state: TagGrantSelectionState,
  input: { templateId: number; tagId: number; remark: string },
  uuid: string = generateUuid(),
): { state: TagGrantSelectionState; key: string; reused: boolean } {
  const idem = resolveTagGrantIdempotency(state.idempotency, input, uuid);
  return {
    state: { ...state, idempotency: { key: idem.key, signature: idem.signature } },
    key: idem.key,
    reused: idem.reused,
  };
}

/** 进入终态（成功/部分失败/整批拦截）后重置幂等状态，下一次确认生成新键并创建新批次。 */
export function completeTagGrantAttempt(
  state: TagGrantSelectionState,
  status: string | null | undefined,
): TagGrantSelectionState {
  if (!isTagGrantTerminal(status)) return state;
  return state.idempotency ? { ...state, idempotency: null } : state;
}

export const TAG_GRANT_BATCH_STATUS_LABEL: Record<string, string> = {
  pending: '待执行',
  running: '执行中',
  succeeded: '发放成功',
  partial_failed: '部分失败',
  blocked: '整批拦截',
};

export function tagGrantBatchStatusLabel(status: string | null | undefined): string {
  return status ? TAG_GRANT_BATCH_STATUS_LABEL[status] || '处理中' : '—';
}

export function tagGrantBatchStatusChip(status: string | null | undefined): string {
  switch (status) {
    case 'succeeded':
      return 'chip-green';
    case 'running':
      return 'chip-blue';
    case 'pending':
    case 'partial_failed':
      return 'chip-amber';
    case 'blocked':
      return 'chip-red';
    default:
      return 'chip-gray';
  }
}

export const TAG_GRANT_ITEM_STATUS_LABEL: Record<string, string> = {
  pending: '待处理',
  granted: '已发放',
  failed: '发放失败',
  skipped: '已跳过',
};

export const TAG_GRANT_SKIP_REASON_LABEL: Record<string, string> = {
  already_owned: '已持有该券',
  limit_reached: '已达每人限领',
  user_missing: '用户已不存在',
};

export function tagGrantItemStatusText(item: Pick<CouponTagGrantBatchItem, 'status' | 'skip_reason'>): string {
  if (item.status === 'skipped') {
    return (item.skip_reason && TAG_GRANT_SKIP_REASON_LABEL[item.skip_reason]) || '已跳过';
  }
  return TAG_GRANT_ITEM_STATUS_LABEL[item.status] || '处理中';
}

export function tagGrantItemErrorText(item: Pick<CouponTagGrantBatchItem, 'status' | 'error_message'>): string {
  if (item.status !== 'failed') return '';
  return sanitizeMerchantMessage(item.error_message, '发券明细写入失败，可重试。');
}

export const TAG_GRANT_EXPLANATION_LABEL: Record<string, string> = {
  TAG_MEMBERS_CHANGED: '标签成员总数变化',
  TAG_DISABLED_COUNT_CHANGED: '禁用用户排除数变化',
  TAG_MISSING_USER_CHANGED: '用户缺失数变化',
  TAG_ALREADY_OWNED_CHANGED: '已持有用户排除数变化',
  TAG_HISTORY_ITEM_CHANGED: '历史发放记录排除数变化',
  TAG_BUDGET_CHANGED: '模板剩余发放量变化',
};

/** 历史记录排除数口径：已有历史发放记录、需回原批次重试的人（不是已持有）。 */
export const TAG_GRANT_HISTORY_METRIC_LABEL = '历史记录排除数（已有历史发放记录、需回原批次重试）';
export const TAG_GRANT_HISTORY_RETRY_HINT = '已有历史发放记录，请在原批次重试。';
export const TAG_GRANT_HISTORY_TAB_HINT = '请前往「发放与领取」页的「按标签发券批次」页签查找原批次并重试。';
export const TAG_GRANT_EXPORT_AUDIT_NOTICE = '本次导出已记录审计日志';

export function tagGrantExportSuccessText(filename: string): string {
  return `已导出 ${filename}，${TAG_GRANT_EXPORT_AUDIT_NOTICE}。`;
}

/** 是否需要提示回原批次重试：差异码出现，或快照中仍有历史发放记录排除人数。 */
export function tagGrantHistoryRetryRequired(
  batch: Pick<CouponTagGrantBatchView, 'delta' | 'snapshot'>,
): boolean {
  const codes = batch?.delta?.explanation_codes || [];
  if (codes.includes('TAG_HISTORY_ITEM_CHANGED')) return true;
  return (batch?.snapshot?.history_item_count ?? 0) > 0;
}

export function tagGrantExplanationLabels(codes: string[] | null | undefined): string[] {
  const out: string[] = [];
  for (const code of codes || []) {
    const label = TAG_GRANT_EXPLANATION_LABEL[code];
    if (label && !out.includes(label)) out.push(label);
  }
  return out;
}

function signed(value: number): string {
  return value > 0 ? `+${value}` : String(value);
}

export interface TagGrantDeltaView {
  hasSnapshot: boolean;
  lines: string[];
  explanations: string[];
  note: string;
  consistent: boolean;
  historyRetryRequired: boolean;
}

/** 创建预览 → 执行快照差异（展示用中文文案，不暴露解释码原文）。 */
export function tagGrantDeltaView(
  batch: Pick<CouponTagGrantBatchView, 'preview' | 'snapshot' | 'delta'>,
): TagGrantDeltaView {
  const snapshot = batch?.snapshot;
  if (!snapshot || !snapshot.captured_at) {
    return { hasSnapshot: false, lines: [], explanations: [], note: '', consistent: true, historyRetryRequired: false };
  }
  const preview = batch.preview;
  const delta = batch.delta;
  const metrics: Array<{ label: string; from: number; to: number; diff: number }> = [
    { label: '标签成员总数', from: preview?.member_count ?? 0, to: snapshot.member_count ?? 0, diff: delta?.member_count ?? 0 },
    { label: '禁用用户排除数', from: preview?.disabled_count ?? 0, to: snapshot.disabled_count ?? 0, diff: delta?.disabled_count ?? 0 },
    { label: '已持有用户排除数', from: preview?.already_owned_count ?? 0, to: snapshot.already_owned_count ?? 0, diff: delta?.already_owned_count ?? 0 },
    { label: '历史记录排除数', from: preview?.history_item_count ?? 0, to: snapshot.history_item_count ?? 0, diff: delta?.history_item_count ?? 0 },
    { label: '用户缺失数', from: preview?.missing_user_count ?? 0, to: snapshot.missing_user_count ?? 0, diff: delta?.missing_user_count ?? 0 },
    { label: '可发人数', from: preview?.eligible_count ?? 0, to: snapshot.eligible_count ?? 0, diff: delta?.eligible_count ?? 0 },
    { label: '模板剩余发放量', from: preview?.remaining_qty ?? 0, to: snapshot.remaining_qty ?? 0, diff: delta?.remaining_qty ?? 0 },
  ];
  const lines = metrics
    .filter((m) => m.diff !== 0 || m.from !== m.to)
    .map((m) => `${m.label}：${m.from} → ${m.to}（${signed(m.to - m.from)}）`);
  const explanations = tagGrantExplanationLabels(delta?.explanation_codes);
  const note = sanitizeMerchantMessage(delta?.note, '');
  return {
    hasSnapshot: true,
    lines,
    explanations,
    note,
    consistent: lines.length === 0,
    historyRetryRequired: tagGrantHistoryRetryRequired(batch),
  };
}

const BLOCK_REASON_TEXT: Record<string, string> = {
  COUPON_TAG_BUDGET_INSUFFICIENT: '优惠券模板剩余发放量不足，整批已拦截，未发放任何券。请补充发放量后重试。',
  COUPON_TAG_BATCH_LIMIT_EXCEEDED: '单批发放人数超过 50000 人上限，整批已拦截。请缩小标签范围后重试。',
  COUPON_TAG_NO_ELIGIBLE_USER: '标签下没有可发放用户（已排除禁用与已持有用户），整批已拦截。',
  COUPON_OFF_SHELF: '优惠券模板已停用，不能发放，整批已拦截。',
  COUPON_EXPIRED: '优惠券模板已过期，不能发放，整批已拦截。',
  TAG_DISABLED: '标签已停用或已合并，不能作为发放对象，整批已拦截。',
  TAG_NOT_FOUND: '标签不存在或已删除，整批已拦截。',
};

export function tagGrantBlockReasonText(
  batch: Pick<CouponTagGrantBatchView, 'status' | 'block_reason_code' | 'block_reason_message'>,
): string {
  if (batch?.status !== 'blocked') return '';
  const mapped = batch.block_reason_code ? BLOCK_REASON_TEXT[batch.block_reason_code] : '';
  const detail = sanitizeMerchantMessage(batch.block_reason_message, '');
  if (mapped) {
    return detail && detail !== mapped ? `${mapped}（${detail}）` : mapped;
  }
  return detail || '该批次已被整批拦截，未发放任何券。请检查模板、标签与剩余发放量后重试。';
}

const TAG_GRANT_ERROR_TEXT: Record<string, string> = {
  COUPON_TAG_BATCH_LIMIT_EXCEEDED: '单批发放人数不能超过 50000 人，请缩小标签范围后重试。',
  COUPON_TAG_NO_ELIGIBLE_USER: '该标签下没有可发放用户（已排除禁用与已持有用户），请调整标签或改用其他发放对象。',
  COUPON_TAG_BUDGET_INSUFFICIENT: '优惠券模板剩余发放量不足，整批已拦截，未发放任何券。请补充发放量后重试。',
  COUPON_TAG_BATCH_NOT_RETRYABLE: '当前批次状态不可重试，请刷新后查看最新状态。',
  COUPON_TAG_BATCH_NOT_FOUND: '发券批次不存在或已失效，请刷新批次列表。',
  COUPON_TAG_GRANT_ITEM_FAILED: '发券明细写入失败，可稍后重试。',
  IDEMPOTENCY_CONFLICT: '本次提交内容与之前的请求不一致，请关闭弹层后重新发起发放。',
  TAG_NOT_FOUND: '所选标签不存在或已删除，请重新选择标签。',
  TAG_DISABLED: '所选标签已停用或已合并，不能作为发放对象，请重新选择标签。',
  TAG_IN_USE: '标签已被优惠券引用，不能删除或合并。',
  COUPON_TEMPLATE_NOT_FOUND: '优惠券模板不存在或已删除，请刷新后重试。',
  COUPON_OFF_SHELF: '优惠券模板已停用，不能发放。',
  COUPON_EXPIRED: '优惠券模板已过期，不能发放。',
  VALIDATION_ERROR: '提交内容格式不正确，请检查后重试。',
};

function stripFieldNames(text: string): string {
  return text
    .replace(/\b[a-z][a-z0-9]*(?:_[a-z0-9]+)+\b/g, '')
    .replace(/\s{2,}/g, ' ')
    .replace(/^[\s·:：,，。-]+|[\s·:：,，-]+$/g, '')
    .trim();
}

/** 按标签发券错误清洗：稳定码映射为中文业务语，禁止在正文泄露状态码、英文码、权限码、字段名与幂等键。 */
export function tagGrantErrorMessage(err: unknown, fallback = '操作失败，请稍后重试'): string {
  const e = err as { code?: string; status?: number; message?: string } | null;
  const code = e?.code || '';
  if (TAG_GRANT_ERROR_TEXT[code]) return TAG_GRANT_ERROR_TEXT[code];
  if (e?.status === 403) return '当前账号没有该操作权限，请联系超级管理员。';
  const cleaned = stripFieldNames(sanitizeMerchantMessage(e?.message, ''));
  if (cleaned) return cleaned;
  const mapped = marketingErrorMessage(err, '');
  return stripFieldNames(sanitizeMerchantMessage(mapped, fallback)) || fallback;
}

export interface TagGrantPreviewNotice {
  level: 'error' | 'warn' | 'info';
  text: string;
}

export function tagGrantPreviewNotices(preview: CouponTagGrantPreview | null | undefined): TagGrantPreviewNotice[] {
  if (!preview) return [];
  const notices: TagGrantPreviewNotice[] = [];
  if (preview.template_status !== 'enabled' || (preview.template_state && preview.template_state !== 'active')) {
    notices.push({ level: 'warn', text: '优惠券模板当前不是启用且可发放状态，提交后可能被拦截。' });
  }
  if (preview.tag_status && preview.tag_status !== 'enabled') {
    notices.push({ level: 'error', text: '所选标签已停用或已合并，不能作为发放对象。' });
  }
  if (preview.eligible_count <= 0) {
    notices.push({ level: 'error', text: '该标签下没有可发放用户（已排除禁用与已持有用户），无法创建发放批次。' });
  }
  if (!preview.within_batch_limit) {
    notices.push({ level: 'error', text: '单批发放人数不能超过 50000 人，请缩小标签范围。' });
  }
  if (!preview.budget_sufficient && preview.eligible_count > 0) {
    notices.push({
      level: 'warn',
      text: `优惠券模板剩余发放量不足（预计可发 ${preview.eligible_count} 人，剩余 ${preview.remaining_qty} 张），提交后整批将被拦截，不会发放任何券。`,
    });
  }
  if ((preview.history_item_count ?? 0) > 0) {
    notices.push({
      level: 'warn',
      text: `${TAG_GRANT_HISTORY_RETRY_HINT}${preview.history_item_count} 人已有历史发放记录、需回原批次重试，已从本次可发人数中排除；${TAG_GRANT_HISTORY_TAB_HINT}`,
    });
  }
  return notices;
}

export function canSubmitTagGrant(preview: CouponTagGrantPreview | null | undefined): boolean {
  if (!preview) return false;
  if (preview.eligible_count <= 0) return false;
  if (!preview.within_batch_limit) return false;
  if (preview.tag_status && preview.tag_status !== 'enabled') return false;
  return true;
}

export const TAG_GRANT_TERMINAL_STATUSES = ['succeeded', 'partial_failed', 'blocked'] as const;

export function isTagGrantTerminal(status: string | null | undefined): boolean {
  return status === 'succeeded' || status === 'partial_failed' || status === 'blocked';
}

export function canRetryTagGrantBatch(batch: Pick<CouponTagGrantBatchView, 'status'> | null | undefined): boolean {
  return batch?.status === 'partial_failed' || batch?.status === 'blocked';
}

export function tagGrantBatchSummary(batch: CouponTagGrantBatchView): string {
  const c = batch.counters;
  switch (batch.status) {
    case 'succeeded':
      return `发放完成：共 ${c.total} 人，成功 ${c.granted} 张${c.skipped ? `，跳过 ${c.skipped} 人` : ''}。`;
    case 'partial_failed':
      return `部分完成：共 ${c.total} 人，已发 ${c.granted} 张，失败 ${c.failed} 人，跳过 ${c.skipped} 人，待处理 ${c.pending} 人。可重试继续发放。`;
    case 'blocked':
      return '整批已拦截，未发放任何券。';
    case 'running':
      return `执行中：已处理 ${c.processed}/${c.total} 人，成功 ${c.granted} 张，失败 ${c.failed} 人，跳过 ${c.skipped} 人。`;
    case 'pending':
      return '批次已创建，等待执行。';
    default:
      return '批次状态处理中，请稍后刷新。';
  }
}

export function tagGrantProgressText(batch: CouponTagGrantBatchView): string {
  const c = batch.counters;
  const total = Math.max(0, c.total);
  const processed = Math.max(0, c.processed);
  return `已处理 ${processed}/${total} · 成功 ${c.granted} · 失败 ${c.failed} · 跳过 ${c.skipped} · 待处理 ${c.pending}`;
}

export interface TagGrantBatchApi {
  createBatch: (
    templateId: number,
    body: { tag_id: number; idempotency_key: string; remark?: string },
  ) => Promise<CouponTagGrantBatchView>;
  executeBatch: (templateId: number, batchId: number) => Promise<CouponTagGrantBatchView>;
  getBatch: (templateId: number, batchId: number) => Promise<CouponTagGrantBatchView>;
  retryBatch: (templateId: number, batchId: number) => Promise<CouponTagGrantBatchView>;
}

export interface TagGrantFlowOptions {
  pollIntervalMs?: number;
  maxPolls?: number;
  sleep?: (ms: number) => Promise<void>;
  onUpdate?: (batch: CouponTagGrantBatchView) => void;
  isCancelled?: () => boolean;
}

function defaultSleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function pollUntilTerminal(
  api: TagGrantBatchApi,
  templateId: number,
  initial: CouponTagGrantBatchView,
  options: TagGrantFlowOptions,
): Promise<CouponTagGrantBatchView> {
  const interval = options.pollIntervalMs ?? 1500;
  const maxPolls = options.maxPolls ?? 1200;
  const sleep = options.sleep ?? defaultSleep;
  let current = initial;
  options.onUpdate?.(current);
  let polls = 0;
  while (current.status === 'running' && polls < maxPolls) {
    if (options.isCancelled?.()) return current;
    if (interval > 0) await sleep(interval);
    if (options.isCancelled?.()) return current;
    current = await api.getBatch(templateId, current.id);
    options.onUpdate?.(current);
    polls += 1;
  }
  return current;
}

/** 串行提交：创建批次 → 执行 → 轮询进度直到终态（成功/部分失败/整批拦截）。 */
export async function runTagGrantSubmission(
  api: TagGrantBatchApi,
  input: { templateId: number; tagId: number; idempotencyKey: string; remark?: string },
  options: TagGrantFlowOptions = {},
): Promise<CouponTagGrantBatchView> {
  let batch = await api.createBatch(input.templateId, {
    tag_id: input.tagId,
    idempotency_key: input.idempotencyKey,
    remark: input.remark?.trim() || undefined,
  });
  options.onUpdate?.(batch);
  if (batch.status === 'pending') {
    batch = await api.executeBatch(input.templateId, batch.id);
    options.onUpdate?.(batch);
  }
  if (batch.status === 'running') {
    batch = await pollUntilTerminal(api, input.templateId, batch, options);
  }
  return batch;
}

/** 重试：调用重试接口后，若批次进入执行中则继续轮询直到终态。 */
export async function runTagGrantRetry(
  api: Pick<TagGrantBatchApi, 'getBatch' | 'retryBatch'>,
  input: { templateId: number; batchId: number },
  options: TagGrantFlowOptions = {},
): Promise<CouponTagGrantBatchView> {
  let batch = await api.retryBatch(input.templateId, input.batchId);
  options.onUpdate?.(batch);
  if (batch.status === 'running') {
    batch = await pollUntilTerminal(
      {
        createBatch: () => Promise.reject(new Error('unused')),
        executeBatch: () => Promise.reject(new Error('unused')),
        getBatch: api.getBatch,
        retryBatch: api.retryBatch,
      },
      input.templateId,
      batch,
      options,
    );
  }
  return batch;
}

export function tagGrantBatchRouteQuery(templateId: number, batchId: number): Record<string, string> {
  return { template_id: String(templateId), tab: 'batches', batch_id: String(batchId) };
}
