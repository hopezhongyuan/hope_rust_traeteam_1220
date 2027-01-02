<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue';
import {
  marketingApi,
  type CouponTagGrantBatchItem,
  type CouponTagGrantBatchView,
  type CouponTagGrantPreview,
  type CouponTemplateItem,
} from '../../api/marketing';
import { listAdminUsers, type AdminUserItem } from '../../api/users';
import { listTags, type TagDetail } from '../../api/tags';
import { marketingErrorMessage } from '../../utils/marketing';
import { parseUserIds } from '../../utils/marketing';
import { sanitizeMerchantMessage } from '../../utils/merchantError';
import {
  canRetryTagGrantBatch,
  canSubmitTagGrant,
  beginTagGrantAttempt,
  completeTagGrantAttempt,
  initialTagGrantState,
  isTagGrantTerminal,
  runTagGrantRetry,
  runTagGrantSubmission,
  selectGrantTag,
  switchGrantTarget,
  tagGrantBatchStatusChip,
  tagGrantBatchStatusLabel,
  tagGrantBatchSummary,
  tagGrantBlockReasonText,
  tagGrantDeltaView,
  tagGrantErrorMessage,
  tagGrantItemErrorText,
  tagGrantItemStatusText,
  tagGrantPreviewNotices,
  tagGrantProgressText,
  tagGrantBatchRouteQuery,
  TAG_GRANT_HISTORY_METRIC_LABEL,
  TAG_GRANT_HISTORY_RETRY_HINT,
  TAG_GRANT_HISTORY_TAB_HINT,
  type GrantTarget,
  type TagGrantBatchApi,
  type TagGrantSelectionState,
} from '../../utils/couponTagGrant';
import { session } from '../../stores/session';
import { navigate } from '../../router';

const props = defineProps<{ open: boolean; coupon: CouponTemplateItem | null }>();
const emit = defineEmits<{ close: []; granted: [] }>();

const selection = reactive<TagGrantSelectionState>(initialTagGrantState());
const target = computed<GrantTarget>({
  get: () => selection.target,
  set: (next) => { Object.assign(selection, switchGrantTarget(selection, next)); },
});
const tagId = computed<number | null>({
  get: () => selection.tagId,
  set: (next) => { Object.assign(selection, selectGrantTag(selection, next)); },
});

const userIdsRaw = ref('');
const remark = ref('');
const saving = ref(false);
const retrying = ref(false);
const error = ref('');
const successText = ref('');

const tags = ref<TagDetail[]>([]);
const tagsLoading = ref(false);
const tagsLoaded = ref(false);
const tagsError = ref('');
const preview = ref<CouponTagGrantPreview | null>(null);
const previewLoading = ref(false);
const previewError = ref('');
let previewToken = 0;

const batch = ref<CouponTagGrantBatchView | null>(null);
const failureItems = ref<CouponTagGrantBatchItem[]>([]);
let runToken = 0;

const flowBusy = computed(() => saving.value || retrying.value);
const canSubmit = computed(() => {
  if (!props.coupon || flowBusy.value) return false;
  if (target.value === 'tag') {
    if (tagId.value === null || previewLoading.value || previewError.value) return false;
    if (preview.value && !canSubmitTagGrant(preview.value)) return false;
    return true;
  }
  return true;
});
const previewNotices = computed(() => tagGrantPreviewNotices(preview.value));
const deltaView = computed(() => (batch.value ? tagGrantDeltaView(batch.value) : null));
const blockReason = computed(() => (batch.value ? tagGrantBlockReasonText(batch.value) : ''));
const canRetry = computed(() => Boolean(batch.value && canRetryTagGrantBatch(batch.value)) && !flowBusy.value);

const pickerKeyword = ref('');
const pickerLoading = ref(false);
const pickerError = ref('');
const pickerUsers = ref<AdminUserItem[]>([]);
const pickerSearched = ref(false);
const pickedIds = computed(() => {
  try {
    return new Set(parseUserIds(userIdsRaw.value).ids);
  } catch {
    return new Set<number>();
  }
});

async function searchUsers(): Promise<void> {
  if (pickerLoading.value) return;
  pickerLoading.value = true;
  pickerError.value = '';
  if (!session.hasPermission('user:read')) {
    pickerUsers.value = [];
    pickerError.value = '当前账号没有查看用户列表的权限，请直接填写用户编号。';
    pickerLoading.value = false;
    pickerSearched.value = true;
    return;
  }
  try {
    const res = await listAdminUsers({ keyword: pickerKeyword.value.trim(), page: 1, page_size: 10 });
    pickerUsers.value = res.items;
  } catch (err) {
    pickerUsers.value = [];
    pickerError.value = err instanceof Error
      ? sanitizeMerchantMessage(err.message, '用户列表加载失败，可直接填写用户编号')
      : '用户列表加载失败，可直接填写用户编号';
  } finally {
    pickerLoading.value = false;
    pickerSearched.value = true;
  }
}

function togglePickedUser(user: AdminUserItem): void {
  const ids = parseUserIds(userIdsRaw.value).ids;
  const next = new Set(ids);
  if (next.has(user.id)) next.delete(user.id);
  else next.add(user.id);
  userIdsRaw.value = Array.from(next).join(', ');
}

async function loadTags(): Promise<void> {
  if (tagsLoading.value) return;
  tagsLoading.value = true;
  tagsError.value = '';
  if (!session.hasPermission('tag:read')) {
    tags.value = [];
    tagsError.value = '当前账号没有「标签查看」权限，无法按用户标签选择发放对象；可改用指定用户 ID，或联系超级管理员开通标签查看权限。';
    tagsLoading.value = false;
    tagsLoaded.value = true;
    return;
  }
  try {
    const res = await listTags({ status: 'enabled', page: 1, page_size: 100 });
    tags.value = res.items;
    tagsLoaded.value = true;
  } catch (err) {
    tags.value = [];
    tagsError.value = tagGrantErrorMessage(err, '标签列表加载失败，请稍后重试。');
  } finally {
    tagsLoading.value = false;
  }
}

async function loadPreview(): Promise<void> {
  if (!props.coupon || target.value !== 'tag' || tagId.value === null) {
    preview.value = null;
    previewError.value = '';
    previewLoading.value = false;
    return;
  }
  const token = ++previewToken;
  previewLoading.value = true;
  previewError.value = '';
  preview.value = null;
  try {
    const res = await marketingApi.tagGrantPreview(props.coupon.id, tagId.value);
    if (token !== previewToken) return;
    preview.value = res;
  } catch (err) {
    if (token !== previewToken) return;
    previewError.value = tagGrantErrorMessage(err, '预计发放人数加载失败，请稍后重试。');
  } finally {
    if (token === previewToken) previewLoading.value = false;
  }
}

function resetFlowState(): void {
  preview.value = null;
  previewError.value = '';
  previewLoading.value = false;
  previewToken += 1;
  batch.value = null;
  failureItems.value = [];
  error.value = '';
  successText.value = '';
}

watch(() => props.open, (open) => {
  runToken += 1;
  saving.value = false;
  retrying.value = false;
  if (open) {
    Object.assign(selection, initialTagGrantState());
    userIdsRaw.value = '';
    remark.value = '';
    resetFlowState();
    pickerKeyword.value = '';
    pickerUsers.value = [];
    pickerError.value = '';
    pickerSearched.value = false;
    tags.value = [];
    tagsLoaded.value = false;
    tagsError.value = '';
    void searchUsers();
  } else {
    resetFlowState();
  }
});

watch(target, (next, prev) => {
  if (next === prev) return;
  runToken += 1;
  resetFlowState();
  if (next === 'tag' && !tagsLoaded.value && !tagsLoading.value) void loadTags();
});

watch(tagId, (next, prev) => {
  if (next === prev) return;
  runToken += 1;
  batch.value = null;
  failureItems.value = [];
  error.value = '';
  successText.value = '';
  if (target.value === 'tag' && next !== null) void loadPreview();
  else {
    preview.value = null;
    previewError.value = '';
    previewLoading.value = false;
    previewToken += 1;
  }
});

function tagGrantApi(): TagGrantBatchApi {
  return {
    createBatch: (templateId, body) => marketingApi.createTagGrantBatch(templateId, body),
    executeBatch: (templateId, batchId) => marketingApi.executeTagGrantBatch(templateId, batchId),
    getBatch: (templateId, batchId) => marketingApi.tagGrantBatch(templateId, batchId),
    retryBatch: (templateId, batchId) => marketingApi.retryTagGrantBatch(templateId, batchId),
  };
}

async function loadFailureItems(templateId: number, batchId: number, token: number): Promise<void> {
  try {
    const [failedRes, skippedRes] = await Promise.all([
      marketingApi.tagGrantBatchItems(templateId, batchId, { status: 'failed', page: 1, page_size: 10 }),
      marketingApi.tagGrantBatchItems(templateId, batchId, { status: 'skipped', page: 1, page_size: 10 }),
    ]);
    if (token !== runToken) return;
    failureItems.value = [...failedRes.items, ...skippedRes.items];
  } catch {
    // 明细加载失败不阻断结果展示，可通过批次详情查看
  }
}

async function submitTagGrant(): Promise<void> {
  if (!props.coupon) return;
  if (tagId.value === null) {
    error.value = '请先选择要发放的用户标签。';
    return;
  }
  if (previewError.value) {
    error.value = '预计发放人数尚未加载成功，请重新选择标签后再试。';
    return;
  }
  if (preview.value && !canSubmitTagGrant(preview.value)) {
    error.value = '当前标签不满足发放条件，请根据提示调整标签或券模板。';
    return;
  }
  const couponId = props.coupon.id;
  const selectedTagId = tagId.value;
  const remarkValue = remark.value.trim();
  const attempt = beginTagGrantAttempt(selection, {
    templateId: couponId,
    tagId: selectedTagId,
    remark: remarkValue,
  });
  selection.idempotency = attempt.state.idempotency;
  const token = ++runToken;
  saving.value = true;
  error.value = '';
  successText.value = '';
  batch.value = null;
  failureItems.value = [];
  try {
    const result = await runTagGrantSubmission(
      tagGrantApi(),
      { templateId: couponId, tagId: selectedTagId, idempotencyKey: attempt.key, remark: remarkValue || undefined },
      {
        pollIntervalMs: 1500,
        isCancelled: () => token !== runToken,
        onUpdate: (next) => {
          if (token !== runToken) return;
          batch.value = next;
        },
      },
    );
    if (token !== runToken) return;
    batch.value = result;
    if (isTagGrantTerminal(result.status)) {
      Object.assign(selection, completeTagGrantAttempt(selection, result.status));
      void loadPreview();
    }
    if (result.status === 'succeeded' || result.status === 'partial_failed') {
      successText.value = tagGrantBatchSummary(result);
      emit('granted');
    }
    if (result.status === 'partial_failed') await loadFailureItems(couponId, result.id, token);
  } catch (err) {
    if (token !== runToken) return;
    error.value = tagGrantErrorMessage(err, '发放失败，请稍后重试。');
  } finally {
    if (token === runToken) saving.value = false;
  }
}

async function retryTagGrant(): Promise<void> {
  if (!props.coupon || !batch.value || retrying.value || saving.value) return;
  const couponId = props.coupon.id;
  const batchId = batch.value.id;
  const token = ++runToken;
  retrying.value = true;
  error.value = '';
  successText.value = '';
  failureItems.value = [];
  try {
    const result = await runTagGrantRetry(
      tagGrantApi(),
      { templateId: couponId, batchId },
      {
        pollIntervalMs: 1500,
        isCancelled: () => token !== runToken,
        onUpdate: (next) => {
          if (token !== runToken) return;
          batch.value = next;
        },
      },
    );
    if (token !== runToken) return;
    batch.value = result;
    if (isTagGrantTerminal(result.status)) {
      Object.assign(selection, completeTagGrantAttempt(selection, result.status));
      void loadPreview();
    }
    if (result.status === 'succeeded' || result.status === 'partial_failed') {
      successText.value = tagGrantBatchSummary(result);
      emit('granted');
    }
    if (result.status === 'partial_failed') await loadFailureItems(couponId, result.id, token);
  } catch (err) {
    if (token !== runToken) return;
    error.value = tagGrantErrorMessage(err, '重试失败，请稍后重试。');
  } finally {
    if (token === runToken) retrying.value = false;
  }
}

function openBatchDetail(): void {
  if (!props.coupon || !batch.value) return;
  navigate('/admin/marketing/coupon-grants', tagGrantBatchRouteQuery(props.coupon.id, batch.value.id));
  emit('close');
}

function goHistoryBatches(): void {
  if (!props.coupon) return;
  navigate('/admin/marketing/coupon-grants', { template_id: String(props.coupon.id), tab: 'batches' });
  emit('close');
}

async function submit() {
  if (!props.coupon || flowBusy.value) return;
  error.value = '';
  successText.value = '';
  if (target.value === 'tag') {
    await submitTagGrant();
    return;
  }
  let ids: number[] | undefined;
  if (target.value === 'users') {
    const parsed = parseUserIds(userIdsRaw.value);
    if (parsed.error) {
      error.value = parsed.error;
      return;
    }
    ids = parsed.ids;
  }
  saving.value = true;
  try {
    const res = await marketingApi.grantCoupon(props.coupon.id, { target: target.value, user_ids: ids, remark: remark.value.trim() || undefined });
    successText.value = `发放完成：成功 ${res.granted} 张${res.skipped ? `，跳过已达限领 ${res.skipped} 人` : ''}`;
    emit('granted');
  } catch (err) {
    error.value = marketingErrorMessage(err, '发放失败');
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <div v-if="open && coupon" class="modal-mask" data-testid="grant-modal" @click.self="emit('close')">
    <div v-focus-trap="() => { if (!flowBusy) emit('close'); }" class="dialog" role="dialog" aria-modal="true" aria-labelledby="grant-dialog-title">
      <div class="dialog-head">
        <div>
          <div id="grant-dialog-title" class="dialog-title">发放优惠券 · {{ coupon.name }}</div>
          <div class="dialog-sub">面额 ¥{{ (coupon.amount / 100).toFixed(2) }} · 已发 {{ coupon.issued_qty }}/{{ coupon.total_qty }} · 每人限领 {{ coupon.per_user_limit }} 张</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" :disabled="flowBusy" @click="emit('close')">×</button>
      </div>
      <div class="dialog-body">
        <div class="field">
          <label>发放对象</label>
          <div class="mkt-radio-row">
            <label><input v-model="target" type="radio" value="users" data-testid="grant-target-users" />按用户 ID</label>
            <label><input v-model="target" type="radio" value="all" data-testid="grant-target-all" />全部启用用户（自动跳过已达限领者）</label>
            <label><input v-model="target" type="radio" value="tag" data-testid="grant-target-tag" />按用户标签（自动排除禁用与已持有用户）</label>
          </div>
          <div class="field-hint">可按用户 ID、全部启用用户或用户标签发放；已达每人限领数量的用户会自动跳过。</div>
        </div>
        <div v-if="target === 'users'" class="field">
          <label for="mkt-grant-user-ids">已选用户编号 *</label>
          <textarea id="mkt-grant-user-ids" v-model="userIdsRaw" class="textarea" rows="2" placeholder="从下方列表勾选，或直接输入用户编号（多个用逗号或空格分隔）" data-testid="grant-user-ids-input"></textarea>
          <div class="field-hint">可从用户列表勾选，也可直接填写用户编号。</div>
          <div class="grant-user-picker" data-testid="grant-user-picker">
            <div style="display:flex;gap:8px;align-items:center">
              <input
                v-model="pickerKeyword"
                class="input"
                style="flex:1"
                placeholder="搜索昵称、手机号或用户编号"
                data-testid="grant-user-search-input"
                @keyup.enter="searchUsers"
              />
              <button type="button" class="btn btn-secondary btn-sm" :disabled="pickerLoading" data-testid="grant-user-search-btn" @click="searchUsers">
                {{ pickerLoading ? '搜索中…' : '搜索用户' }}
              </button>
            </div>
            <div v-if="pickerError" class="field-error" data-testid="grant-user-picker-error">{{ pickerError }}</div>
            <div v-else-if="pickerUsers.length" class="grant-user-list">
              <label v-for="u in pickerUsers" :key="u.id" class="grant-user-row" :data-testid="`grant-user-option-${u.id}`">
                <input type="checkbox" class="checkbox" :checked="pickedIds.has(u.id)" @change="togglePickedUser(u)" />
                <span class="cell-ellipsis">{{ u.nickname || '未设置昵称' }}</span>
                <span class="hint num">{{ u.user_no }} · {{ u.phone_masked }}</span>
              </label>
            </div>
            <div v-else-if="pickerSearched && !pickerLoading" class="hint" data-testid="grant-user-empty">未找到匹配用户，请调整关键词或直接填写用户编号。</div>
          </div>
        </div>

        <div v-if="target === 'tag'" class="field" data-testid="grant-tag-panel">
          <label for="mkt-grant-tag-select">选择用户标签 *</label>
          <div v-if="tagsLoading" class="hint" data-testid="grant-tag-loading">正在加载标签列表…</div>
          <div v-else-if="tagsError" class="mkt-error-box" data-testid="grant-tag-error">{{ tagsError }}</div>
          <template v-else>
            <select id="mkt-grant-tag-select" v-model="tagId" class="select" data-testid="grant-tag-select">
              <option :value="null">请选择标签</option>
              <option v-for="t in tags" :key="t.id" :value="t.id">{{ t.name }}</option>
            </select>
            <div v-if="!tags.length" class="hint" data-testid="grant-tag-empty">暂无启用中的标签，请先在用户标签页创建或启用标签。</div>
            <div class="field-hint">仅显示启用中的标签；按执行时点的标签成员发放，已禁用、已持有该券的用户会被自动排除。</div>
          </template>

          <div v-if="tagId !== null && !tagsError" class="grant-tag-preview" data-testid="grant-tag-preview">
            <div v-if="previewLoading" class="hint" data-testid="grant-tag-preview-loading">正在计算预计发放人数…</div>
            <div v-else-if="previewError" class="mkt-error-box" data-testid="grant-tag-preview-error">{{ previewError }}</div>
            <template v-else-if="preview">
              <div class="grant-tag-preview-grid">
                <div class="grant-tag-metric"><span class="hint">标签成员总数</span><b class="num">{{ preview.total_member_count }}</b></div>
                <div class="grant-tag-metric"><span class="hint">去重后预计可发</span><b class="num" data-testid="grant-tag-eligible-count">{{ preview.eligible_count }}</b></div>
                <div class="grant-tag-metric"><span class="hint">已排除：禁用用户</span><b class="num">{{ preview.disabled_user_count }}</b></div>
                <div class="grant-tag-metric"><span class="hint">已排除：已持有该券</span><b class="num" data-testid="grant-tag-already-owned">{{ preview.already_owned_count }}</b></div>
                <div class="grant-tag-metric"><span class="hint">{{ TAG_GRANT_HISTORY_METRIC_LABEL }}</span><b class="num" data-testid="grant-tag-history-item-count">{{ preview.history_item_count }}</b></div>
                <div class="grant-tag-metric"><span class="hint">已排除：用户缺失</span><b class="num">{{ preview.missing_user_count }}</b></div>
                <div class="grant-tag-metric"><span class="hint">模板剩余发放量</span><b class="num">{{ preview.remaining_qty }}</b></div>
                <div class="grant-tag-metric"><span class="hint">单批上限</span><b class="num">{{ preview.batch_limit }}</b></div>
                <div class="grant-tag-metric"><span class="hint">剩余发放量是否足够</span><b :class="preview.budget_sufficient ? 'grant-ok' : 'grant-bad'">{{ preview.budget_sufficient ? '足够' : '不足' }}</b></div>
              </div>
              <div v-if="preview.sample_users && preview.sample_users.length" class="hint" data-testid="grant-tag-samples">
                示例用户：{{ preview.sample_users.map((u) => `${u.nickname || '未设置昵称'}（${u.user_no}）`).join('、') }}
              </div>
              <div v-for="(n, idx) in previewNotices" :key="idx" :class="n.level === 'error' ? 'mkt-error-box' : 'mkt-warn-box'" data-testid="grant-tag-preview-notice">{{ n.text }}</div>
            </template>
          </div>
        </div>

        <div class="field">
          <label for="mkt-grant-remark">备注（选填）</label>
          <input id="mkt-grant-remark" v-model="remark" class="input" maxlength="100" placeholder="发放说明" data-testid="grant-remark-input" />
        </div>

        <div v-if="target === 'tag' && batch" class="grant-tag-result" data-testid="grant-tag-result">
          <div class="grant-tag-result-head">
            <span class="chip" :class="tagGrantBatchStatusChip(batch.status)" data-testid="grant-tag-batch-status">{{ tagGrantBatchStatusLabel(batch.status) }}</span>
            <span class="num hint">批次 #{{ batch.id }} · {{ batch.tag_name }}</span>
          </div>
          <div class="grant-tag-summary" data-testid="grant-tag-result-summary">{{ tagGrantBatchSummary(batch) }}</div>
          <div class="hint num" data-testid="grant-tag-progress">{{ tagGrantProgressText(batch) }}</div>
          <div v-if="batch.status === 'blocked'" class="mkt-error-box" data-testid="grant-tag-block-reason">{{ blockReason }}</div>
          <div v-if="deltaView && deltaView.hasSnapshot" class="grant-tag-delta" data-testid="grant-tag-delta">
            <div class="grant-tag-delta-title">创建预览与执行快照差异</div>
            <div v-if="deltaView.lines.length" class="grant-tag-delta-lines">
              <div v-for="(line, idx) in deltaView.lines" :key="idx" class="hint" data-testid="grant-tag-delta-line">{{ line }}</div>
            </div>
            <div v-else class="hint">执行快照与创建预览一致。</div>
            <div v-if="deltaView.explanations.length" class="grant-tag-delta-reasons" data-testid="grant-tag-delta-reasons">差异原因：{{ deltaView.explanations.join('、') }}</div>
            <div v-if="deltaView.note" class="hint" data-testid="grant-tag-delta-note">{{ deltaView.note }}</div>
            <div class="hint">实际发放以执行快照人数为准，预览人数不作为最终发放人数。</div>
            <div v-if="deltaView.historyRetryRequired" class="mkt-warn-box" data-testid="grant-tag-history-retry-hint">
              <div>{{ TAG_GRANT_HISTORY_RETRY_HINT }}（{{ batch.snapshot.history_item_count }} 人已有历史发放记录、需回原批次重试）</div>
              <div class="hint">{{ TAG_GRANT_HISTORY_TAB_HINT }}</div>
              <button type="button" class="btn btn-secondary btn-sm" data-testid="grant-tag-history-retry-btn" @click="goHistoryBatches">前往按标签发券批次</button>
            </div>
          </div>
          <div v-if="batch.status === 'partial_failed' && failureItems.length" class="grant-tag-failures" data-testid="grant-tag-failure-list">
            <div class="grant-tag-delta-title">失败 / 跳过明细（最多展示 20 条）</div>
            <div v-for="item in failureItems" :key="item.id" class="grant-tag-failure-row">
              <span class="num">{{ item.user_no || `用户 ${item.user_id}` }}</span>
              <span>{{ item.nickname || '未设置昵称' }}</span>
              <span class="chip" :class="item.status === 'failed' ? 'chip-red' : 'chip-gray'">{{ tagGrantItemStatusText(item) }}</span>
              <span v-if="tagGrantItemErrorText(item)" class="hint">{{ tagGrantItemErrorText(item) }}</span>
            </div>
            <div class="hint">完整明细与导出可在「发放与领取」页的批次详情中查看。</div>
          </div>
          <div v-if="batch.status === 'partial_failed' && !failureItems.length && (batch.counters.failed > 0 || batch.counters.skipped > 0)" class="hint" data-testid="grant-tag-failure-hint">
            本批次有失败或跳过的用户，可在批次详情中查看完整明细并重试。
          </div>
          <div class="grant-tag-actions">
            <button v-if="canRetry" type="button" class="btn btn-primary btn-sm" :disabled="!canRetry" data-testid="grant-tag-retry-btn" @click="retryTagGrant">
              {{ retrying ? '重试中…' : '重试未完成部分' }}
            </button>
            <button type="button" class="btn btn-secondary btn-sm" data-testid="grant-tag-view-batches" @click="openBatchDetail">查看批次与明细</button>
          </div>
          <details v-if="session.isSuperAdmin" class="grant-tag-tech" data-testid="grant-tag-tech-details">
            <summary>技术详情</summary>
            <div class="hint num">批次状态：{{ batch.status }}</div>
            <div class="hint num">拦截原因码：{{ batch.block_reason_code || '—' }}</div>
            <div class="hint num">最近错误码：{{ batch.last_error_code || '—' }}</div>
            <div class="hint num">幂等键：{{ batch.idempotency_key }}</div>
            <div class="hint num">差异解释码：{{ batch.delta.explanation_codes.join('、') || '—' }}</div>
          </details>
        </div>

        <div v-if="error" class="mkt-error-box" data-testid="grant-error">{{ error }}</div>
        <div v-if="successText" class="mkt-success-box" data-testid="grant-success">{{ successText }}</div>
      </div>
      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" :disabled="flowBusy" @click="emit('close')">关闭</button>
        <button type="button" class="btn btn-primary" :disabled="!canSubmit" data-testid="grant-submit-btn" @click="submit">{{ flowBusy ? '发放中…' : '确认发放' }}</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.grant-user-picker {
  margin-top: 8px;
}
.grant-user-list {
  margin-top: 6px;
  max-height: 168px;
  overflow-y: auto;
  border: 1px solid var(--line);
  border-radius: 8px;
}
.grant-user-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 10px;
  font-size: 12px;
  cursor: pointer;
}
.grant-user-row + .grant-user-row {
  border-top: 1px solid var(--line);
}
.grant-user-row .cell-ellipsis {
  flex: 1;
  min-width: 0;
}
.grant-tag-preview {
  margin-top: 10px;
}
.grant-tag-preview-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 8px;
  margin-bottom: 8px;
}
.grant-tag-metric {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 8px 10px;
  border: 1px solid var(--line);
  border-radius: 8px;
  font-size: 12px;
}
.grant-tag-metric b {
  font-size: 14px;
}
.grant-ok {
  color: var(--green, #15803d);
}
.grant-bad {
  color: var(--red, #b91c1c);
}
.grant-tag-result {
  margin-top: 12px;
  padding: 12px;
  border: 1px solid var(--line);
  border-radius: 10px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.grant-tag-result-head {
  display: flex;
  align-items: center;
  gap: 8px;
}
.grant-tag-summary {
  font-size: 13px;
  font-weight: 600;
}
.grant-tag-delta {
  padding: 8px 10px;
  border: 1px dashed var(--line);
  border-radius: 8px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.grant-tag-delta-title {
  font-size: 12px;
  font-weight: 600;
}
.grant-tag-delta-lines {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.grant-tag-failures {
  padding: 8px 10px;
  border: 1px solid var(--line);
  border-radius: 8px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.grant-tag-failure-row {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  flex-wrap: wrap;
}
.grant-tag-actions {
  display: flex;
  gap: 8px;
  align-items: center;
}
.grant-tag-tech {
  font-size: 12px;
}
</style>
