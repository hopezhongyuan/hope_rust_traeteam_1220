<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue';
import InventoryPager from '../InventoryPager.vue';
import {
  marketingApi,
  tagGrantBatchExportPath,
  type CouponTagGrantBatchItem,
  type CouponTagGrantBatchView,
  type CouponTagGrantItemSummary,
} from '../../api/marketing';
import { fetchExportDownload, saveBlobFile } from '../../api/analytics';
import { session } from '../../stores/session';
import { formatBeijingDateTime } from '../../utils/format';
import { navigate } from '../../router';
import {
  canRetryTagGrantBatch,
  runTagGrantRetry,
  tagGrantBatchStatusChip,
  tagGrantBatchStatusLabel,
  tagGrantBatchSummary,
  tagGrantBlockReasonText,
  tagGrantDeltaView,
  tagGrantErrorMessage,
  tagGrantExportSuccessText,
  tagGrantItemErrorText,
  tagGrantItemStatusText,
  tagGrantProgressText,
  TAG_GRANT_HISTORY_METRIC_LABEL,
  TAG_GRANT_HISTORY_RETRY_HINT,
  TAG_GRANT_HISTORY_TAB_HINT,
  type TagGrantBatchApi,
} from '../../utils/couponTagGrant';

const props = defineProps<{ open: boolean; templateId: number | null; batchId: number | null }>();
const emit = defineEmits<{ close: []; changed: [] }>();

const detail = ref<CouponTagGrantBatchView | null>(null);
const detailLoading = ref(false);
const detailError = ref('');
const items = ref<CouponTagGrantBatchItem[]>([]);
const itemsTotal = ref(0);
const itemsSummary = ref<CouponTagGrantItemSummary | null>(null);
const itemsLoading = ref(false);
const itemsError = ref('');
const itemsPage = ref(1);
const itemsPageSize = ref(20);
const itemFilters = reactive({ status: '', skipReason: '', userId: '' });
const exporting = ref(false);
const exportError = ref('');
const exportNotice = ref('');
const retrying = ref(false);
let pollToken = 0;

const busy = computed(() => retrying.value);
const deltaView = computed(() => (detail.value ? tagGrantDeltaView(detail.value) : null));
const blockReason = computed(() => (detail.value ? tagGrantBlockReasonText(detail.value) : ''));
const lastErrorText = computed(() => {
  const b = detail.value;
  if (!b || !b.last_error_code) return '';
  return tagGrantErrorMessage({ code: b.last_error_code, message: b.last_error_message || '' }, '发券处理出现异常，可重试。');
});
const canRetry = computed(() => Boolean(detail.value && canRetryTagGrantBatch(detail.value)) && Boolean(session.canMarketingCoupon) && !busy.value);

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function loadDetail(token: number): Promise<CouponTagGrantBatchView | null> {
  if (props.templateId === null || props.batchId === null) return null;
  detailLoading.value = true;
  detailError.value = '';
  try {
    const res = await marketingApi.tagGrantBatch(props.templateId, props.batchId);
    if (token !== pollToken) return null;
    detail.value = res;
    return res;
  } catch (err) {
    if (token !== pollToken) return null;
    detailError.value = tagGrantErrorMessage(err, '批次详情加载失败，请稍后重试。');
    return null;
  } finally {
    if (token === pollToken) detailLoading.value = false;
  }
}

async function pollWhileRunning(token: number): Promise<void> {
  let current = detail.value;
  let polls = 0;
  while (current && current.status === 'running' && token === pollToken && props.open && polls < 1200) {
    await sleep(1500);
    if (token !== pollToken || !props.open) return;
    current = await loadDetail(token);
    polls += 1;
  }
  if (token !== pollToken) return;
  if (current && current.status !== 'running') {
    await loadItems(token);
    emit('changed');
  }
}

async function loadItems(token = pollToken): Promise<void> {
  if (props.templateId === null || props.batchId === null) return;
  const userIdRaw = itemFilters.userId.trim();
  if (userIdRaw && !/^[1-9]\d*$/.test(userIdRaw)) {
    itemsError.value = '用户 ID 须为正整数。';
    return;
  }
  itemsLoading.value = true;
  itemsError.value = '';
  try {
    const res = await marketingApi.tagGrantBatchItems(props.templateId, props.batchId, {
      status: itemFilters.status || undefined,
      skip_reason: itemFilters.skipReason || undefined,
      user_id: userIdRaw || undefined,
      page: itemsPage.value,
      page_size: itemsPageSize.value,
    });
    if (token !== pollToken) return;
    items.value = res.items;
    itemsTotal.value = res.total;
    itemsSummary.value = res.summary || null;
  } catch (err) {
    if (token !== pollToken) return;
    items.value = [];
    itemsTotal.value = 0;
    itemsError.value = tagGrantErrorMessage(err, '批次明细加载失败，请稍后重试。');
  } finally {
    if (token === pollToken) itemsLoading.value = false;
  }
}

async function openAndLoad(): Promise<void> {
  const token = ++pollToken;
  detail.value = null;
  detailError.value = '';
  items.value = [];
  itemsTotal.value = 0;
  itemsSummary.value = null;
  itemsError.value = '';
  exportError.value = '';
  exportNotice.value = '';
  itemsPage.value = 1;
  Object.assign(itemFilters, { status: '', skipReason: '', userId: '' });
  if (props.templateId === null || props.batchId === null) return;
  const loaded = await loadDetail(token);
  await loadItems(token);
  if (loaded && loaded.status === 'running') void pollWhileRunning(token);
}

watch(
  () => [props.open, props.templateId, props.batchId] as const,
  ([open]) => {
    if (open && props.templateId !== null && props.batchId !== null) {
      void openAndLoad();
    } else {
      pollToken += 1;
    }
  },
  { immediate: true },
);

function applyItemFilters(): void {
  itemsPage.value = 1;
  void loadItems();
}

function resetItemFilters(): void {
  Object.assign(itemFilters, { status: '', skipReason: '', userId: '' });
  itemsPage.value = 1;
  void loadItems();
}

function changeItemsPage(p: number, size: number): void {
  itemsPage.value = p;
  itemsPageSize.value = size;
  void loadItems();
}

async function exportCsv(): Promise<void> {
  if (exporting.value || props.templateId === null || props.batchId === null) return;
  exporting.value = true;
  exportError.value = '';
  exportNotice.value = '';
  try {
    const path = tagGrantBatchExportPath(props.templateId, props.batchId, {
      status: itemFilters.status || undefined,
      skip_reason: itemFilters.skipReason || undefined,
    });
    const filename = `coupon-tag-grant-${props.batchId}.csv`;
    const blob = await fetchExportDownload(path);
    saveBlobFile(blob, filename);
    exportNotice.value = tagGrantExportSuccessText(filename);
  } catch (err) {
    exportError.value = tagGrantErrorMessage(err, '明细导出失败，请稍后重试。');
  } finally {
    exporting.value = false;
  }
}

function goHistoryBatches(): void {
  if (props.templateId === null) return;
  navigate('/admin/marketing/coupon-grants', { template_id: String(props.templateId), tab: 'batches' });
  emit('close');
}

function api(): TagGrantBatchApi {
  return {
    createBatch: (templateId, body) => marketingApi.createTagGrantBatch(templateId, body),
    executeBatch: (templateId, batchId) => marketingApi.executeTagGrantBatch(templateId, batchId),
    getBatch: (templateId, batchId) => marketingApi.tagGrantBatch(templateId, batchId),
    retryBatch: (templateId, batchId) => marketingApi.retryTagGrantBatch(templateId, batchId),
  };
}

async function retryBatch(): Promise<void> {
  if (props.templateId === null || props.batchId === null || !canRetry.value) return;
  const token = ++pollToken;
  retrying.value = true;
  detailError.value = '';
  try {
    const result = await runTagGrantRetry(
      api(),
      { templateId: props.templateId, batchId: props.batchId },
      {
        pollIntervalMs: 1500,
        isCancelled: () => token !== pollToken || !props.open,
        onUpdate: (next) => {
          if (token !== pollToken) return;
          detail.value = next;
        },
      },
    );
    if (token !== pollToken) return;
    detail.value = result;
    await loadItems(token);
    emit('changed');
  } catch (err) {
    if (token !== pollToken) return;
    detailError.value = tagGrantErrorMessage(err, '重试失败，请稍后重试。');
  } finally {
    if (token === pollToken) retrying.value = false;
  }
}

function close(): void {
  if (busy.value) return;
  pollToken += 1;
  emit('close');
}
</script>

<template>
  <div v-if="open && templateId !== null && batchId !== null" class="modal-mask" data-testid="tag-batch-detail-modal" @click.self="close">
    <div v-focus-trap="() => { if (!busy) close(); }" class="dialog" style="width:920px;max-height:88vh" role="dialog" aria-modal="true" aria-labelledby="tag-batch-detail-title">
      <div class="dialog-head">
        <div>
          <div id="tag-batch-detail-title" class="dialog-title">按标签发券批次 #{{ batchId }}</div>
          <div class="dialog-sub">{{ detail ? `${detail.template_name} · 标签：${detail.tag_name}` : '加载中…' }}</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" :disabled="busy" @click="close">×</button>
      </div>
      <div class="dialog-body" style="overflow-y:auto">
        <div v-if="detailLoading && !detail" class="hint" data-testid="tag-batch-detail-loading">正在加载批次详情…</div>
        <div v-else-if="detailError && !detail" class="mkt-error-box" data-testid="tag-batch-detail-error">
          {{ detailError }} <button type="button" class="btn-link" @click="openAndLoad">重试</button>
        </div>
        <template v-else-if="detail">
          <div class="tag-batch-head">
            <span class="chip" :class="tagGrantBatchStatusChip(detail.status)" data-testid="tag-batch-detail-status">{{ tagGrantBatchStatusLabel(detail.status) }}</span>
            <span class="tag-batch-summary" data-testid="tag-batch-detail-summary">{{ tagGrantBatchSummary(detail) }}</span>
            <button
              v-if="canRetry"
              type="button"
              class="btn btn-primary btn-sm"
              :disabled="retrying"
              data-testid="tag-batch-retry-btn"
              @click="retryBatch"
            >
              {{ retrying ? '重试中…' : '重试未完成部分' }}
            </button>
          </div>
          <div class="hint num" data-testid="tag-batch-detail-progress">{{ tagGrantProgressText(detail) }}</div>
          <div v-if="detail.status === 'blocked'" class="mkt-error-box" data-testid="tag-batch-block-reason">{{ blockReason }}</div>
          <div v-if="lastErrorText" class="mkt-warn-box" data-testid="tag-batch-last-error">{{ lastErrorText }}</div>
          <div v-if="detailError" class="mkt-error-box">{{ detailError }}</div>

          <div class="tag-batch-grid">
            <div><span class="hint">创建人</span><b>{{ detail.created_by_name || '—' }}</b></div>
            <div><span class="hint">创建时间</span><b class="num">{{ formatBeijingDateTime(detail.created_at) }}</b></div>
            <div><span class="hint">开始时间</span><b class="num">{{ detail.started_at ? formatBeijingDateTime(detail.started_at) : '—' }}</b></div>
            <div><span class="hint">完成时间</span><b class="num">{{ detail.finished_at ? formatBeijingDateTime(detail.finished_at) : '—' }}</b></div>
            <div><span class="hint">重试次数</span><b class="num">{{ detail.retry_count }}</b></div>
            <div><span class="hint">备注</span><b>{{ detail.remark || '—' }}</b></div>
          </div>

          <div class="tag-batch-counters">
            <div><span class="hint">应发总数</span><b class="num">{{ detail.counters.total }}</b></div>
            <div><span class="hint">已处理</span><b class="num">{{ detail.counters.processed }}</b></div>
            <div><span class="hint">待处理</span><b class="num">{{ detail.counters.pending }}</b></div>
            <div><span class="hint">已发放</span><b class="num">{{ detail.counters.granted }}</b></div>
            <div><span class="hint">失败</span><b class="num">{{ detail.counters.failed }}</b></div>
            <div><span class="hint">已跳过</span><b class="num">{{ detail.counters.skipped }}</b></div>
          </div>

          <div class="tag-batch-section" data-testid="tag-batch-snapshot-delta">
            <div class="tag-batch-section-title">创建预览与执行快照</div>
            <div class="tag-batch-grid">
              <div><span class="hint">预览可发人数</span><b class="num">{{ detail.preview.eligible_count }}</b></div>
              <div><span class="hint">执行快照可发人数</span><b class="num">{{ detail.snapshot.captured_at ? detail.snapshot.eligible_count : '未执行' }}</b></div>
              <div><span class="hint">预览剩余发放量</span><b class="num">{{ detail.preview.remaining_qty }}</b></div>
              <div><span class="hint">已预留预算</span><b class="num">{{ detail.snapshot.budget_reserved }}</b></div>
              <div><span class="hint">{{ TAG_GRANT_HISTORY_METRIC_LABEL }}</span><b class="num" data-testid="tag-batch-preview-history-count">{{ detail.preview.history_item_count }}</b></div>
              <div><span class="hint">{{ TAG_GRANT_HISTORY_METRIC_LABEL }}</span><b class="num" data-testid="tag-batch-snapshot-history-count">{{ detail.snapshot.captured_at ? detail.snapshot.history_item_count : '未执行' }}</b></div>
            </div>
            <template v-if="deltaView && deltaView.hasSnapshot">
              <div v-if="deltaView.lines.length" class="tag-batch-delta-lines">
                <div v-for="(line, idx) in deltaView.lines" :key="idx" class="hint" data-testid="tag-batch-delta-line">{{ line }}</div>
              </div>
              <div v-else class="hint">执行快照与创建预览一致。</div>
              <div v-if="deltaView.explanations.length" class="hint" data-testid="tag-batch-delta-reasons">差异原因：{{ deltaView.explanations.join('、') }}</div>
              <div v-if="deltaView.note" class="hint">{{ deltaView.note }}</div>
              <div class="hint">实际发放以执行快照人数为准，预览人数不作为最终发放人数。</div>
              <div v-if="deltaView.historyRetryRequired" class="mkt-warn-box" data-testid="tag-batch-history-retry-hint">
                <div>{{ TAG_GRANT_HISTORY_RETRY_HINT }}（{{ detail.snapshot.history_item_count }} 人已有历史发放记录、需回原批次重试）</div>
                <div class="hint">{{ TAG_GRANT_HISTORY_TAB_HINT }}</div>
                <button type="button" class="btn btn-secondary btn-sm" data-testid="tag-batch-history-retry-btn" @click="goHistoryBatches">前往按标签发券批次</button>
              </div>
            </template>
            <div v-else class="hint">批次尚未执行，暂无执行快照。</div>
          </div>

          <div class="tag-batch-section">
            <div class="tag-batch-section-title">批次明细</div>
            <div class="mkt-filter-bar" style="padding:0;border:none;background:transparent">
              <select v-model="itemFilters.status" class="select" style="width:130px" data-testid="tag-batch-item-status-filter">
                <option value="">全部状态</option>
                <option value="pending">待处理</option>
                <option value="granted">已发放</option>
                <option value="failed">发放失败</option>
                <option value="skipped">已跳过</option>
              </select>
              <select v-model="itemFilters.skipReason" class="select" style="width:150px" data-testid="tag-batch-item-skip-filter">
                <option value="">全部跳过原因</option>
                <option value="already_owned">已持有该券</option>
                <option value="limit_reached">已达每人限领</option>
                <option value="user_missing">用户已不存在</option>
              </select>
              <input v-model="itemFilters.userId" class="input num" style="width:130px" placeholder="用户 ID" data-testid="tag-batch-item-user-input" @keyup.enter="applyItemFilters" />
              <button type="button" class="btn btn-primary btn-sm" @click="applyItemFilters">筛选</button>
              <button type="button" class="btn btn-secondary btn-sm" @click="resetItemFilters">重置</button>
              <button type="button" class="btn btn-secondary btn-sm" :disabled="exporting" data-testid="tag-batch-export-btn" @click="exportCsv">
                {{ exporting ? '导出中…' : '导出明细 CSV' }}
              </button>
            </div>
            <div v-if="exportError" class="mkt-error-box" data-testid="tag-batch-export-error">{{ exportError }}</div>
            <div v-if="exportNotice" class="mkt-success-box" data-testid="tag-batch-export-success">{{ exportNotice }}</div>
            <div v-if="itemsSummary" class="hint num" data-testid="tag-batch-items-summary">
              本批共 {{ itemsSummary.total }} 人 · 待处理 {{ itemsSummary.pending }} · 已发放 {{ itemsSummary.granted }} · 失败 {{ itemsSummary.failed }} · 已跳过 {{ itemsSummary.skipped }}
            </div>
            <div v-if="itemsError" class="mkt-error-box" data-testid="tag-batch-items-error">
              {{ itemsError }} <button type="button" class="btn-link" @click="loadItems()">重试</button>
            </div>
            <div class="tbl-wrap">
              <table class="tbl" style="min-width:760px" data-testid="tag-batch-items-table">
                <thead>
                  <tr>
                    <th style="width:150px">用户</th>
                    <th style="width:80px">用户 ID</th>
                    <th style="width:110px">发放状态</th>
                    <th>跳过 / 失败原因</th>
                    <th style="width:70px">尝试次数</th>
                    <th style="width:150px">处理时间</th>
                  </tr>
                </thead>
                <tbody>
                  <tr v-if="itemsLoading && !items.length"><td colspan="6" class="hint">正在加载明细…</td></tr>
                  <tr v-else-if="!items.length"><td colspan="6" class="hint">暂无符合条件的批次明细。</td></tr>
                  <tr v-for="item in items" v-else :key="item.id" :data-testid="`tag-batch-item-${item.user_id}`">
                    <td><div class="cell-ellipsis" :title="item.nickname || '—'">{{ item.nickname || '未设置昵称' }}</div><div class="hint num">{{ item.user_no || '—' }}</div></td>
                    <td class="num">{{ item.user_id }}</td>
                    <td><span class="chip" :class="item.status === 'failed' ? 'chip-red' : item.status === 'granted' ? 'chip-green' : item.status === 'skipped' ? 'chip-gray' : 'chip-blue'">{{ tagGrantItemStatusText(item) }}</span></td>
                    <td>{{ item.status === 'failed' ? tagGrantItemErrorText(item) : item.status === 'skipped' ? tagGrantItemStatusText(item) : '—' }}</td>
                    <td class="num">{{ item.attempts }}</td>
                    <td class="num muted">{{ item.processed_at ? formatBeijingDateTime(item.processed_at) : '—' }}</td>
                  </tr>
                </tbody>
              </table>
            </div>
            <InventoryPager :total="itemsTotal" :page="itemsPage" :page-size="itemsPageSize" :loading="itemsLoading" @change="changeItemsPage" />
          </div>

          <details v-if="session.isSuperAdmin" class="tag-batch-tech" data-testid="tag-batch-tech-details">
            <summary>技术详情</summary>
            <div class="hint num">批次状态：{{ detail.status }}</div>
            <div class="hint num">拦截原因码：{{ detail.block_reason_code || '—' }}</div>
            <div class="hint num">最近错误码：{{ detail.last_error_code || '—' }}</div>
            <div class="hint num">幂等键：{{ detail.idempotency_key }}</div>
            <div class="hint num">差异解释码：{{ detail.delta.explanation_codes.join('、') || '—' }}</div>
          </details>
        </template>
      </div>
      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" :disabled="busy" @click="close">关闭</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.tag-batch-head {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  margin-bottom: 6px;
}
.tag-batch-summary {
  font-size: 13px;
  font-weight: 600;
  flex: 1;
  min-width: 0;
}
.tag-batch-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
  margin-top: 10px;
}
.tag-batch-grid > div,
.tag-batch-counters > div {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 8px 10px;
  border: 1px solid var(--line);
  border-radius: 8px;
  font-size: 12px;
}
.tag-batch-counters {
  display: grid;
  grid-template-columns: repeat(6, minmax(0, 1fr));
  gap: 8px;
  margin-top: 10px;
}
.tag-batch-section {
  margin-top: 14px;
  padding-top: 12px;
  border-top: 1px solid var(--line);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.tag-batch-section-title {
  font-size: 13px;
  font-weight: 600;
}
.tag-batch-delta-lines {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.tag-batch-tech {
  margin-top: 12px;
  font-size: 12px;
}
</style>
