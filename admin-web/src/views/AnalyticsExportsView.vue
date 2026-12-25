<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import AnalyticsSubNav from '../components/analytics/AnalyticsSubNav.vue';
import AsyncState from '../components/analytics/AsyncState.vue';
import ExportCreateModal from '../components/analytics/ExportCreateModal.vue';
import {
  analyticsApi,
  fetchExportDownload,
  saveBlobFile,
  type ExportDataScope,
  type ExportListResponse,
  type ExportTaskView,
} from '../api/analytics';
import { ApiClientError } from '../api/client';
import type { CategoryAdminItem } from '../api/types';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { exportStatusChipClass, formatInt, formatTimeLabel, readHashQuery, replaceHashQuery, scopeFilterLabel } from '../utils/analytics';
import { loadAllCategories } from '../utils/analytics-categories';

const q = readHashQuery();
const validStatuses = ['', 'queued', 'running', 'success', 'failed', 'expired'];
const statusFilter = ref(validStatuses.includes(q.status || '') ? q.status || '' : '');
const scopeFilter = ref(q.data_scope || '');
const keywordInput = ref(q.keyword || '');
const keyword = ref(q.keyword || '');
const page = ref(Math.max(1, Number(q.page) || 1));
const pageSize = ref(10);

const data = ref<ExportListResponse | null>(null);
const loading = ref(true);
const error = ref('');
const errorCode = ref('');
const errorStatus = ref(0);
const forbiddenBox = ref<{ status: number; code: string; message: string } | null>(null);

const exportOpen = ref(false);
const modalDefaults = ref<{ data_scope: ExportDataScope; start: string; end: string }>({ data_scope: 'overview', start: '', end: '' });
const downloadingId = ref<number | null>(null);
const retryingId = ref<number | null>(null);
const rowError = ref<{ id: number; status: number; code: string; message: string } | null>(null);
const downloadNotice = ref<{ taskNo: string; filename: string; expiresAt: string; signedUrl: string } | null>(null);
const categories = ref<CategoryAdminItem[]>([]);

let timer: ReturnType<typeof setInterval> | null = null;
let seq = 0;

const totalPages = computed(() => Math.max(1, Math.ceil((data.value?.total || 0) / pageSize.value)));

function syncUrl() {
  replaceHashQuery('/admin/analytics/exports', {
    status: statusFilter.value || undefined,
    data_scope: scopeFilter.value || undefined,
    keyword: keyword.value || undefined,
    page: page.value > 1 ? page.value : undefined,
  });
}

function stopPolling() {
  if (timer) {
    clearInterval(timer);
    timer = null;
  }
}

function syncPolling() {
  const hasActive = Boolean(data.value?.items.some((i) => i.status === 'queued' || i.status === 'running'));
  if (hasActive && !timer) {
    timer = setInterval(() => { load(true); }, 2000);
  } else if (!hasActive && timer) stopPolling();
}

async function load(silent = false) {
  const current = ++seq;
  if (!silent) loading.value = true;
  error.value = '';
  errorCode.value = '';
  errorStatus.value = 0;
  forbiddenBox.value = null;
  syncUrl();
  // 后端列表接口按 analytics:read 放行，创建/下载按 analytics:export 校验；
  // 缺少导出权限时主动请求一次创建接口以展示真实服务端 403（后端 require_export 先于入库执行，不会建任务）。
  if (!session.canAnalyticsExport) {
    try {
      await analyticsApi.createExport({ data_scope: 'overview', start: defaultToday(), end: defaultToday() });
      forbiddenBox.value = { status: 403, code: 'FORBIDDEN', message: '当前账号缺少 analytics:export 权限' };
    } catch (err) {
      if (err instanceof ApiClientError) {
        forbiddenBox.value = { status: err.status || 403, code: err.code, message: err.message };
      } else {
        forbiddenBox.value = { status: 403, code: 'FORBIDDEN', message: '缺少 analytics:export 权限' };
      }
    }
    data.value = null;
    loading.value = false;
    stopPolling();
    return;
  }
  try {
    const res = await analyticsApi.listExports({
      status: statusFilter.value || undefined,
      data_scope: scopeFilter.value || undefined,
      keyword: keyword.value || undefined,
      page: page.value,
      page_size: pageSize.value,
    });
    if (current !== seq) return;
    data.value = res;
    syncPolling();
  } catch (err) {
    if (current !== seq) return;
    if (err instanceof ApiClientError) {
      if (err.status === 403) {
        forbiddenBox.value = { status: err.status, code: err.code, message: err.message };
        data.value = null;
        stopPolling();
      } else {
        error.value = err.message;
        errorCode.value = err.code;
        errorStatus.value = err.status;
      }
    } else {
      error.value = '加载导出任务失败';
      errorCode.value = 'UNKNOWN_ERROR';
    }
  } finally {
    if (current === seq && !silent) loading.value = false;
  }
}

function openCreate(defaults?: Partial<{ data_scope: ExportDataScope; start: string; end: string }>) {
  modalDefaults.value = {
    data_scope: defaults?.data_scope || 'overview',
    start: defaults?.start || data.value?.items[0]?.range_start || defaultToday(),
    end: defaults?.end || data.value?.items[0]?.range_end || defaultToday(),
  };
  exportOpen.value = true;
}

function defaultToday(): string {
  return new Intl.DateTimeFormat('en-CA', { timeZone: 'Asia/Shanghai', year: 'numeric', month: '2-digit', day: '2-digit' }).format(new Date());
}

function onCreated(task: ExportTaskView) {
  rowError.value = null;
  showToast(task.idempotent ? '请求已幂等去重，返回 30 秒内相同导出任务' : `导出任务 ${task.task_no} 已创建，正在排队`);
  if (statusFilter.value && statusFilter.value !== 'queued') statusFilter.value = '';
  load(false).then(() => {
    setTimeout(() => load(true), 1200);
  });
}

function viewActiveTasks() {
  statusFilter.value = (data.value?.counts?.queued || 0) > 0 ? 'queued' : 'running';
  page.value = 1;
  load();
}

function setStatus(status: string) {
  statusFilter.value = status;
  page.value = 1;
  load();
}

function applyFilters() {
  keyword.value = keywordInput.value.trim();
  page.value = 1;
  load();
}

async function download(item: ExportTaskView, retried = false) {
  if (downloadingId.value) return;
  rowError.value = null;
  downloadingId.value = item.id;
  try {
    const signed = await analyticsApi.exportUrl(item.id);
    const blob = await fetchExportDownload(signed.url);
    saveBlobFile(blob, signed.filename);
    downloadNotice.value = {
      taskNo: item.task_no,
      filename: signed.filename,
      expiresAt: signed.expires_at,
      signedUrl: signed.url,
    };
    showToast('已通过 10 分钟签名 URL 下载 CSV');
  } catch (err) {
    if (err instanceof ApiClientError) {
      if (err.code === 'EXPORT_URL_EXPIRED' && !retried) {
        downloadingId.value = null;
        return download(item, true);
      }
      rowError.value = { id: item.id, status: err.status, code: err.code, message: err.message };
      if (err.status === 410) load(true);
    } else {
      rowError.value = { id: item.id, status: 0, code: 'UNKNOWN_ERROR', message: '下载失败，请稍后重试' };
    }
  } finally {
    downloadingId.value = null;
  }
}

async function retry(item: ExportTaskView) {
  if (retryingId.value) return;
  rowError.value = null;
  retryingId.value = item.id;
  try {
    const task = await analyticsApi.retryExport(item.id);
    showToast(`已创建重试任务 ${task.task_no}，原失败记录保留`);
    statusFilter.value = '';
    page.value = 1;
    await load();
  } catch (err) {
    if (err instanceof ApiClientError) rowError.value = { id: item.id, status: err.status, code: err.code, message: err.message };
  } finally {
    retryingId.value = null;
  }
}

function reExport(item: ExportTaskView) {
  openCreate({ data_scope: item.data_scope, start: item.range_start, end: item.range_end });
}

function openForbiddenPage() {
  const f = forbiddenBox.value;
  navigate('/admin/403', {
    perm: 'analytics:export',
    message: f?.message || '缺少 analytics:export 权限',
    code: f?.code || 'FORBIDDEN',
    api: '/admin/analytics/exports',
    from: route.fullKey,
  }, { replace: true });
}

onMounted(() => {
  load();
  loadAllCategories().then((items) => { categories.value = items; }).catch(() => {});
  if (q.open === 'create' && session.canAnalyticsExport) openCreate();
});

onBeforeUnmount(stopPolling);
</script>

<template>
  <section class="page an-page" data-testid="analytics-exports-page">
    <AnalyticsSubNav current="exports" />

    <div class="page-head">
      <div>
        <h1 class="page-title">导出中心</h1>
        <p class="page-sub">异步生成 CSV，文件 7 天有效；需 analytics:export，创建、重试、获取签名链接与下载均写审计日志；仅创建人可查看和下载。</p>
      </div>
      <div class="page-actions">
        <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="exports-refresh" @click="load()"><Icon name="refresh" :size="14" />刷新</button>
        <button
          type="button"
          class="btn btn-primary"
          :disabled="!session.canAnalyticsExport"
          :title="session.canAnalyticsExport ? '新建导出任务（并发超限时由服务端返回 429）' : '缺少 analytics:export 权限，创建按钮已禁用'"
          data-testid="export-create-btn"
          @click="openCreate()"
        >
新建导出
</button>
      </div>
    </div>

    <div v-if="forbiddenBox" class="card an-forbidden-panel" data-testid="export-forbidden">
      <div class="empty-icon" style="background:var(--red-soft);color:var(--red)"><Icon name="lock" :size="28" /></div>
      <div class="forbidden-code" style="font-size:34px">403</div>
      <div class="empty-title">无导出权限 · HTTP 403</div>
      <p class="empty-desc">{{ forbiddenBox.message }}。缺少 <b class="num">analytics:export</b>，接口错误码 <b class="num">{{ forbiddenBox.code }}</b>；服务端不返回任务列表，「新建导出」按钮已禁用。</p>
      <div style="display:flex;gap:10px;justify-content:center">
        <button type="button" class="btn btn-secondary btn-sm" data-testid="export-forbidden-retry" @click="load()">重新请求列表</button>
        <button type="button" class="btn btn-primary btn-sm" data-testid="export-forbidden-page" @click="openForbiddenPage">查看完整 403 页面</button>
      </div>
    </div>

    <AsyncState
      v-else
      :loading="loading && !data"
      :error="error && !data ? error : ''"
      :error-code="errorCode"
      :error-status="errorStatus"
      @retry="load()"
    >
      <template v-if="data">
        <div class="an-export-overview an-banner-stack">
          <div class="an-status-tabs">
            <button type="button" class="an-status-tab" :class="{ 'is-active': statusFilter === '' }" data-testid="export-status-all" @click="setStatus('')">全部 <span class="num">{{ data.total }}</span></button>
            <button type="button" class="an-status-tab" :class="{ 'is-active': statusFilter === 'queued' }" data-testid="export-status-queued" @click="setStatus('queued')">排队中 <span class="num">{{ data.counts.queued || 0 }}</span></button>
            <button type="button" class="an-status-tab" :class="{ 'is-active': statusFilter === 'running' }" data-testid="export-status-running" @click="setStatus('running')">生成中 <span class="num">{{ data.counts.running || 0 }}</span></button>
            <button type="button" class="an-status-tab" :class="{ 'is-active': statusFilter === 'success' }" data-testid="export-status-success" @click="setStatus('success')">成功 <span class="num">{{ data.counts.success || 0 }}</span></button>
            <button type="button" class="an-status-tab" :class="{ 'is-active': statusFilter === 'failed' }" data-testid="export-status-failed" @click="setStatus('failed')">失败 <span class="num">{{ data.counts.failed || 0 }}</span></button>
            <button type="button" class="an-status-tab" :class="{ 'is-active': statusFilter === 'expired' }" data-testid="export-status-expired" @click="setStatus('expired')">已过期 <span class="num">{{ data.counts.expired || 0 }}</span></button>
          </div>

          <div class="card an-concurrency-card" data-testid="export-concurrency-card">
            <div class="an-concurrency-left">
              <span class="an-metric-label">当前账号并发</span>
              <b class="num" data-testid="export-active-count">{{ data.active_count }} / {{ data.concurrency_limit }}</b>
              <div class="an-concurrency-dots">
                <span v-for="n in data.concurrency_limit" :key="n" :class="{ 'is-on': n <= data.active_count }"></span>
              </div>
            </div>
            <div class="an-concurrency-rules">
              <span>单文件 ≤ {{ formatInt(data.row_limit) }} 行</span>
              <span>文件保留 {{ data.file_ttl_days }} 天</span>
              <span>签名链接 {{ data.download_url_ttl_seconds / 60 }} 分钟有效</span>
              <span v-if="data.active_count >= data.concurrency_limit" class="chip chip-amber">并发已满，继续创建将由服务端返回 429</span>
            </div>
          </div>
        </div>

        <div v-if="data.active_count >= data.concurrency_limit" class="an-banner an-banner-warn an-banner-stack" data-testid="export-concurrency-full-banner">
          <Icon name="info" :size="15" />
          <div>已有 {{ data.active_count }} 个排队或生成中的任务。点击「新建导出」提交第 4 个不同参数的任务将触发真实 429 EXPORT_CONCURRENCY_LIMIT 弹层。</div>
        </div>

        <div v-if="downloadNotice" class="an-banner an-banner-green an-banner-stack" data-testid="export-download-success">
          <Icon name="check" :size="15" />
          <div style="flex:1">
            <b>已下载 {{ downloadNotice.filename }}</b>
            <div class="an-banner-sub">本次通过 10 分钟 HMAC-SHA256 签名 URL 获取，链接有效至 {{ formatTimeLabel(downloadNotice.expiresAt) }}；下载已写审计日志。签名链接需配合本人 Bearer 登录态使用，他人直接访问返回 403。</div>
          </div>
          <button type="button" class="btn-link" @click="downloadNotice = null">收起</button>
        </div>

        <div v-if="rowError" class="an-banner an-banner-danger an-banner-stack" role="alert" data-testid="export-row-error">
          <Icon name="alert" :size="15" />
          <div style="flex:1">
            <b>{{ rowError.status === 410 ? '文件已过期（410）' : rowError.status === 403 ? '无权限或签名失效（403）' : `操作失败（HTTP ${rowError.status}）` }}</b>
            <div class="an-banner-sub"><b class="num">{{ rowError.code }}</b> · {{ rowError.message }}<template v-if="rowError.status === 410">。请点击「重新导出」创建新任务。</template><template v-if="rowError.code === 'EXPORT_URL_EXPIRED'">。再次点击「下载」将自动重新获取 10 分钟签名链接。</template></div>
          </div>
          <button type="button" class="btn-link" @click="rowError = null">关闭</button>
        </div>

        <div v-if="error && data" class="an-banner an-banner-danger" style="margin:12px 20px 0">
          <Icon name="alert" :size="15" /><div style="flex:1">刷新列表失败：{{ error }}</div><button type="button" class="btn btn-sm btn-secondary" @click="load()">重试</button>
        </div>

        <div class="card an-banner-stack">
          <div class="card-head an-table-toolbar">
            <div class="an-filter-inline">
              <select v-model="scopeFilter" class="select" style="width:150px;height:32px" aria-label="导出数据范围筛选" data-testid="export-filter-scope" @change="applyFilters">
                <option value="">全部导出类型</option>
                <option value="overview">经营总览</option>
                <option value="goods">商品</option>
                <option value="category">分类</option>
                <option value="distributor">分销</option>
                <option value="user">用户</option>
              </select>
              <input v-model="keywordInput" class="input" style="width:200px;height:32px" placeholder="按任务号搜索" data-testid="export-filter-keyword" @keyup.enter="applyFilters" />
              <button type="button" class="btn btn-secondary btn-sm" data-testid="export-filter-search" @click="applyFilters">筛选</button>
            </div>
            <span class="hint">仅显示当前账号创建的任务，他人任务不可见</span>
          </div>

          <AsyncState
            :empty="data.items.length === 0"
            empty-title="暂无符合条件的导出任务"
            empty-desc="当前筛选条件下没有本人创建的导出任务，可点击「新建导出」创建第一个任务。"
            compact
          >
            <div class="tbl-wrap">
              <table class="tbl an-table an-export-table" data-testid="export-table">
                <thead>
                  <tr><th style="width:21%">任务</th><th style="width:11%">类型 / 范围</th><th style="width:15%">时间区间</th><th style="width:12%">状态</th><th class="th-right" style="width:8%">行数</th><th style="width:12%">有效期至</th><th style="width:21%">操作</th></tr>
                </thead>
                <tbody>
                  <tr v-for="item in data.items" :key="item.id" :data-testid="`export-row-${item.id}`" :data-status="item.status">
                    <td>
                      <div class="cell-name num">{{ item.task_no }}</div>
                      <div class="an-cell-sub">{{ item.user_name }} · {{ formatTimeLabel(item.created_at) }} 创建</div>
                      <div v-if="item.idempotent" class="an-cell-sub">幂等命中返回</div>
                    </td>
                    <td>
                      <div style="font-size:13px">{{ item.data_scope_label }}</div>
                      <div class="an-cell-sub">{{ scopeFilterLabel(item.scope_filter) }}</div>
                    </td>
                    <td class="num" style="font-size:12px">{{ item.range_start }}<br />至 {{ item.range_end }}</td>
                    <td>
                      <span class="chip" :class="exportStatusChipClass(item.status)" :data-testid="`export-status-label-${item.id}`">{{ item.status_label }}</span>
                      <div v-if="item.error_message" class="an-err-cell" :title="item.error_message" :data-testid="`export-error-msg-${item.id}`">{{ item.error_message }}</div>
                    </td>
                    <td class="td-right num">{{ item.status === 'success' || item.status === 'expired' ? formatInt(item.row_count) : '—' }}</td>
                    <td class="num" style="font-size:12px">{{ formatTimeLabel(item.expire_at) }}</td>
                    <td>
                      <div class="an-row-actions">
                        <button
                          v-if="item.downloadable && !item.expired"
                          type="button"
                          class="btn-link"
                          :disabled="downloadingId === item.id"
                          :data-testid="`export-download-${item.id}`"
                          @click="download(item)"
                        >
{{ downloadingId === item.id ? '下载中…' : '下载' }}
</button>
                        <button
                          v-if="item.status === 'failed'"
                          type="button"
                          class="btn-link"
                          :disabled="retryingId === item.id"
                          :data-testid="`export-retry-${item.id}`"
                          @click="retry(item)"
                        >
{{ retryingId === item.id ? '提交中…' : '重试' }}
</button>
                        <template v-if="item.expired || item.status === 'expired'">
                          <span class="tag">已过期</span>
                          <button type="button" class="btn-link" :data-testid="`export-reexport-${item.id}`" @click="reExport(item)">重新导出</button>
                        </template>
                        <span v-if="item.status === 'queued' || item.status === 'running'" class="hint">异步处理中</span>
                      </div>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
          </AsyncState>

          <div class="pager">
            <span>第 {{ data.page }} / {{ totalPages }} 页 · 共 {{ data.total }} 个任务</span>
            <div class="an-pager-controls">
              <button type="button" class="btn btn-secondary btn-sm" :disabled="page <= 1 || loading" data-testid="export-page-prev" @click="page -= 1; load()">上一页</button>
              <button type="button" class="btn btn-secondary btn-sm" :disabled="!data.has_more || loading" data-testid="export-page-next" @click="page += 1; load()">下一页</button>
            </div>
          </div>
          <div class="an-card-footnote">文件 7 天有效（第 8 天返回 410 EXPORT_EXPIRED）；下载签名 URL 10 分钟有效（过期返回 403 EXPORT_URL_EXPIRED，再次点击「下载」自动重新获取）；单文件上限 10 万行（超出返回 400 EXPORT_ROW_LIMIT）；同一账号排队 + 生成中最多 3 个（超出返回 429）。</div>
        </div>
      </template>
    </AsyncState>

    <ExportCreateModal
      :open="exportOpen"
      :initial-data-scope="modalDefaults.data_scope"
      :initial-start="modalDefaults.start"
      :initial-end="modalDefaults.end"
      scope-label="按角色固定范围自动应用"
      :active-count="data?.active_count || 0"
      :concurrency-limit="data?.concurrency_limit || 3"
      :category-options="categories"
      @close="exportOpen = false"
      @created="onCreated"
      @view-active="viewActiveTasks"
    />
  </section>
</template>
