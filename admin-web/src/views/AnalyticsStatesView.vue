<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import AnalyticsSubNav from '../components/analytics/AnalyticsSubNav.vue';
import DateRangeFilter from '../components/analytics/DateRangeFilter.vue';
import FreshnessBanners from '../components/analytics/FreshnessBanners.vue';
import AsyncState from '../components/analytics/AsyncState.vue';
import { analyticsApi, type FreshnessView, type MetaResponse, type OverviewResponse } from '../api/analytics';
import { ApiClientError } from '../api/client';
import { navigate } from '../router';
import { session } from '../stores/session';
import {
  batchStatusLabel,
  checkRange,
  formatBps,
  formatTimeLabel,
  presetRange,
  readHashQuery,
  reconcileMetricLabel,
  replaceHashQuery,
  type RangePreset,
} from '../utils/analytics';

const q = readHashQuery();
const initialPreset = (['today', 'yesterday', '7d', '30d'].includes(q.preset) ? q.preset : '7d') as Exclude<RangePreset, 'custom'>;
const defaultRange = presetRange(initialPreset);
const start = ref(q.start || defaultRange.start);
const end = ref(q.end || defaultRange.end);
const preset = ref<RangePreset>(q.start ? 'custom' : initialPreset);

const meta = ref<MetaResponse | null>(null);
const loading = ref(true);
const error = ref('');
const errorCode = ref('');
const errorStatus = ref(0);

const probeStart = ref('2025-01-01');
const probeEnd = ref('2026-12-31');
const probeLoading = ref(false);
const probeResult = ref<{ ok: boolean; title: string; status: number; code: string; message: string; extra?: string } | null>(null);

const probeScopeValue = ref('all');
const probeScopeLoading = ref(false);
const scopeProbeResult = ref<{ title: string; status: number; code: string; message: string } | null>(null);

const degradedChecking = ref(false);
const degradedProbeResult = ref<{ degraded: boolean; tip: string } | null>(null);

const degradedFreshness = computed<FreshnessView | null>(() => {
  if (!meta.value) return null;
  const m = meta.value;
  return {
    status: m.batch_status,
    status_label: m.status_label,
    cache_mode: m.scope_locked ? 'scoped_live' : 'summary',
    data_updated_to: m.data_updated_to,
    data_updated_to_label: m.data_updated_to_label,
    batch_no: m.last_batch_no,
    batch_date: m.last_batch_date,
    delayed: m.delayed,
    retry_count: m.retry_count,
    delay_message: m.delay_message,
    partial_missing: m.partial_missing,
    missing_dates: m.missing_dates,
    missing_notice: m.partial_missing ? `部分数据缺失：共缺失 ${m.missing_dates.length} 个自然日汇总` : null,
    archived: m.archived_dates.length > 0,
    archived_dates: m.archived_dates,
    cal_version: m.cal_version,
    cal_versions: m.cal_versions,
    legacy_cal_version: m.legacy_cal_version,
    cache: m.cache,
    reconciliation_alerted: m.reconciliation.alerted,
    reconciliation_message: m.reconciliation.message,
    message: null,
  };
});

const retention = computed(() => meta.value?.retention || {});
const probeRangeCheck = computed(() => checkRange(probeStart.value, probeEnd.value));

function syncUrl() {
  replaceHashQuery('/admin/analytics/states', { preset: preset.value, start: start.value, end: end.value });
}

async function load() {
  loading.value = true;
  error.value = '';
  errorCode.value = '';
  errorStatus.value = 0;
  syncUrl();
  try {
    meta.value = await analyticsApi.meta({ start: start.value, end: end.value });
    start.value = meta.value.range.start;
    end.value = meta.value.range.end;
    syncUrl();
  } catch (err) {
    if (err instanceof ApiClientError) {
      error.value = err.message;
      errorCode.value = err.code;
      errorStatus.value = err.status;
    } else {
      error.value = '加载批次与对账状态失败';
      errorCode.value = 'UNKNOWN_ERROR';
    }
  } finally {
    loading.value = false;
  }
}

function onApply(v: { start: string; end: string; preset: RangePreset }) {
  start.value = v.start;
  end.value = v.end;
  preset.value = v.preset;
  load();
}

function narrowTo7d() {
  const r = presetRange('7d');
  start.value = r.start;
  end.value = r.end;
  preset.value = '7d';
  load();
}

function setProbePreset(kind: '365' | '366' | '367' | 'reverse') {
  if (kind === '365') { probeStart.value = '2026-01-01'; probeEnd.value = '2026-12-31'; }
  if (kind === '366') { probeStart.value = '2024-01-01'; probeEnd.value = '2024-12-31'; }
  if (kind === '367') { probeStart.value = '2024-01-01'; probeEnd.value = '2025-01-01'; }
  if (kind === 'reverse') { probeStart.value = '2026-12-31'; probeEnd.value = '2026-01-01'; }
}

async function runRangeProbe() {
  probeLoading.value = true;
  probeResult.value = null;
  try {
    const res = await analyticsApi.overview(
      { start: probeStart.value, end: probeEnd.value, compare: 'none' },
      { skipForbiddenRedirect: true },
    );
    probeResult.value = {
      ok: true,
      title: `服务端校验通过 · 实际返回区间 ${res.range.days} 天`,
      status: 200,
      code: 'OK',
      message: `${res.range.start} 至 ${res.range.end}（${res.range.days} 天），degraded=${res.degraded}，指标 GMV=${res.metrics.gmv === null ? '—（空值）' : res.metrics.gmv}`,
      extra: `cal_version=${res.cal_version}，batch=${res.freshness.batch_no || '—'}`,
    };
  } catch (err) {
    if (err instanceof ApiClientError) {
      const details = err.details && typeof err.details === 'object' ? JSON.stringify(err.details) : '';
      probeResult.value = { ok: false, title: `服务端拒绝区间请求（HTTP ${err.status}）`, status: err.status, code: err.code, message: err.message, extra: details || undefined };
    } else {
      probeResult.value = { ok: false, title: '网络异常', status: 0, code: 'NETWORK_ERROR', message: '请求未到达服务端' };
    }
  } finally {
    probeLoading.value = false;
  }
}

async function runScopeProbe() {
  probeScopeLoading.value = true;
  scopeProbeResult.value = null;
  try {
    const res = await analyticsApi.overview({ scope: probeScopeValue.value, compare: 'none' }, { skipForbiddenRedirect: false });
    scopeProbeResult.value = { title: '该范围与角色固定范围一致，请求被允许', status: 200, code: 'OK', message: `返回 scope=${res.scope}，未发生越权` };
  } catch (err) {
    if (err instanceof ApiClientError) {
      scopeProbeResult.value = { title: '服务端拒绝越权范围', status: err.status, code: err.code, message: err.message };
      // skipForbiddenRedirect=false 时全局 onForbidden 已携带真实 403 上下文跳转 403 页面。
    }
  } finally {
    probeScopeLoading.value = false;
  }
}

async function checkDegradation() {
  degradedChecking.value = true;
  degradedProbeResult.value = null;
  try {
    const res: OverviewResponse = await analyticsApi.overview({ start: start.value, end: end.value, compare: 'none' }, { skipForbiddenRedirect: true });
    degradedProbeResult.value = { degraded: res.degraded, tip: res.degradation_tip || '本次查询未触发超时降级' };
  } catch (err) {
    degradedProbeResult.value = { degraded: false, tip: err instanceof ApiClientError ? `${err.code}: ${err.message}` : '检查失败' };
  } finally {
    degradedChecking.value = false;
  }
}

onMounted(load);
</script>

<template>
  <section class="page an-page" data-testid="analytics-states-page">
    <AnalyticsSubNav current="states" />

    <div class="page-head">
      <div>
        <h1 class="page-title">批次状态、对账与异常边界</h1>
        <p class="page-sub">实时读取 T+1 跑批批次、新鲜度、部分缺失、归档口径与 03/04/02 对账结果；下方边界工具直接向真实后端发起请求验证错误码。</p>
      </div>
      <div class="page-actions">
        <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="states-refresh" @click="load"><Icon name="refresh" :size="14" />刷新批次状态</button>
      </div>
    </div>

    <DateRangeFilter
      :start="start"
      :end="end"
      :preset="preset"
      :show-compare="false"
      :scope-label="meta?.scope_label || '按角色授权'"
      :scope-locked="meta?.scope_locked || false"
      :loading="loading"
      @apply="onApply"
    />

    <div class="an-banner-stack">
      <FreshnessBanners
        :freshness="degradedFreshness"
        :degraded="degradedProbeResult?.degraded"
        :degradation-tip="degradedProbeResult?.tip"
        :reconciliation="meta?.reconciliation"
        @narrow="narrowTo7d"
      />
    </div>

    <AsyncState
      :loading="loading && !meta"
      :error="error && !meta ? error : ''"
      :error-code="errorCode"
      :error-status="errorStatus"
      @retry="load"
    >
      <template v-if="meta">
        <div class="an-two-col an-banner-stack an-states-grid">
          <div class="card" data-testid="batch-status-card">
            <div class="card-head"><div><div class="card-title">T+1 跑批与新鲜度状态</div><div class="card-sub">每日 02:30（Asia/Shanghai）汇总前一日；失败自动重试 3 次并告警</div></div><span class="chip" :class="meta.delayed || meta.batch_status === 'failed' ? 'chip-amber' : 'chip-green'" data-testid="meta-batch-status-chip">{{ meta.status_label }}</span></div>
            <div class="card-body an-kv-stack">
              <div class="an-kv-row"><span>批次状态</span><b data-testid="meta-batch-status">{{ batchStatusLabel(meta.batch_status) }}（{{ meta.batch_status }}）</b></div>
              <div class="an-kv-row"><span>最近成功批次号</span><b class="num" data-testid="meta-batch-no">{{ meta.last_batch_no || '—' }}</b></div>
              <div class="an-kv-row"><span>最近成功批次日期</span><b class="num">{{ meta.last_batch_date || '—' }}</b></div>
              <div class="an-kv-row"><span>数据更新至</span><b class="num" data-testid="meta-updated-label">{{ meta.data_updated_to_label || formatTimeLabel(meta.data_updated_to) }}</b></div>
              <div class="an-kv-row"><span>重试计数</span><b class="num">{{ meta.retry_count }} / 3</b></div>
              <div v-if="meta.batch_error" class="an-kv-row"><span>批次错误</span><b class="an-down">{{ meta.batch_error }}</b></div>
              <div class="an-kv-row"><span>缓存 TTL / 命中</span><b class="num">{{ meta.cache.ttl_seconds }}s / {{ meta.cache.hit ? '命中' : '未命中' }}</b></div>
            </div>
          </div>

          <div class="card" data-testid="retention-caliber-card">
            <div class="card-head"><div><div class="card-title">保留策略与口径版本</div><div class="card-sub">参数来自服务端 meta.retention，不在前端硬编码推算</div></div><span class="tag">口径 {{ meta.cal_version }}</span></div>
            <div class="card-body an-kv-stack">
              <div class="an-kv-row"><span>日汇总在线 / 归档保留</span><b class="num">{{ retention.stat_days || '—' }} 天（归档截止 {{ meta.archive_cutoff_date }}）</b></div>
              <div class="an-kv-row"><span>导出文件保留</span><b class="num">{{ retention.export_days || '—' }} 天</b></div>
              <div class="an-kv-row"><span>查询跨度上限</span><b class="num">{{ retention.max_range_days || 366 }} 天</b></div>
              <div class="an-kv-row"><span>导出行数 / 并发上限</span><b class="num">{{ retention.max_export_rows || '—' }} 行 / {{ retention.max_concurrent_exports || 3 }} 个</b></div>
              <div class="an-kv-row"><span>签名 URL 有效期</span><b class="num">{{ retention.download_url_seconds || 600 }} 秒</b></div>
              <div class="an-kv-row"><span>返回口径版本集合</span><b>{{ meta.cal_versions.map((v) => `口径 ${v}`).join('、') }}<template v-if="meta.legacy_cal_version">（含历史旧口径）</template></b></div>
            </div>
          </div>
        </div>

        <div class="card an-banner-stack" data-testid="reconciliation-card">
          <div class="card-head">
            <div><div class="card-title">对账状态与差异明细</div><div class="card-sub">对比汇总表与业务实时明细 7 项指标；严格大于 50 bps（0.5%）触发告警</div></div>
            <span class="chip" :class="meta.reconciliation.alerted ? 'chip-red' : 'chip-green'" data-testid="recon-alert-chip">{{ meta.reconciliation.alerted ? `差异告警 · 最大 ${formatBps(meta.reconciliation.max_diff_bps)}` : `未超阈值 · 最大差异 ${formatBps(meta.reconciliation.max_diff_bps)}` }}</span>
          </div>
          <div class="card-body" style="padding-bottom:0">
            <div v-if="meta.reconciliation.alerted" class="an-banner an-banner-danger" data-testid="recon-detail-alert">
              <Icon name="alert" :size="15" />
              <div><b>对账差异告警（超过 {{ formatBps(meta.reconciliation.threshold_bps) }} 阈值）</b><div class="an-banner-sub">{{ meta.reconciliation.message || '已记录对账告警并触发告警通知，请核对批次重跑状态与口径版本。' }} 对账日期：{{ meta.reconciliation.stat_date || '区间内' }}</div></div>
            </div>
            <p v-else class="an-note-text">当前区间未记录超阈值对账差异；阈值 {{ formatBps(meta.reconciliation.threshold_bps) }}（50 bps，等于 0.5% 不告警，60 bps = 0.6% 触发告警）。</p>
          </div>
          <div class="tbl-wrap">
            <table class="tbl an-table" data-testid="recon-items-table">
              <thead><tr><th>指标</th><th class="th-right">汇总表值</th><th class="th-right">实时明细值</th><th class="th-right">差异（bps）</th><th class="th-right">是否超阈值</th></tr></thead>
              <tbody>
                <tr v-for="it in meta.reconciliation.items" :key="it.metric" :data-testid="`recon-item-${it.metric}`">
                  <td class="cell-name">{{ reconcileMetricLabel(it.metric) }} <span class="an-cell-sub" style="display:inline;margin-left:4px">{{ it.metric }}</span></td>
                  <td class="td-right num">{{ it.stat_value.toLocaleString('zh-CN') }}</td>
                  <td class="td-right num">{{ it.live_value.toLocaleString('zh-CN') }}</td>
                  <td class="td-right num">{{ it.diff_bps }} bps（{{ formatBps(it.diff_bps) }}）</td>
                  <td class="td-right"><span class="chip" :class="it.exceeded ? 'chip-red' : 'chip-gray'">{{ it.exceeded ? '超阈值' : '正常' }}</span></td>
                </tr>
                <tr v-if="!meta.reconciliation.items.length"><td colspan="5" class="muted" style="text-align:center;padding:22px">当前区间暂无对账明细记录（跑批完成后生成对账项）</td></tr>
              </tbody>
            </table>
          </div>
          <div v-if="meta.notes.length" class="an-card-footnote">
            <div class="an-note-list"><div v-for="(n, i) in meta.notes" :key="i">· {{ n }}</div></div>
          </div>
        </div>

        <div class="an-two-col an-banner-stack an-states-grid">
          <div class="card" data-testid="range-probe-card">
            <div class="card-head"><div><div class="card-title">时间跨度与区间边界验证</div><div class="card-sub">365 / 366 天允许，367 天返回 RANGE_TOO_LONG；反向区间由服务端返回 RANGE_INVALID</div></div></div>
            <div class="card-body">
              <div style="display:flex;gap:6px;flex-wrap:wrap;margin-bottom:12px">
                <button type="button" class="btn btn-secondary btn-sm" data-testid="probe-fill-365" @click="setProbePreset('365')">365 天</button>
                <button type="button" class="btn btn-secondary btn-sm" data-testid="probe-fill-366" @click="setProbePreset('366')">366 天</button>
                <button type="button" class="btn btn-secondary btn-sm" data-testid="probe-fill-367" @click="setProbePreset('367')">367 天超限</button>
                <button type="button" class="btn btn-secondary btn-sm" data-testid="probe-fill-reverse" @click="setProbePreset('reverse')">反向区间</button>
                <button type="button" class="btn btn-secondary btn-sm" @click="probeStart = '2025-01-01'; probeEnd = '2026-12-31'">跨 2 年 730 天</button>
              </div>
              <div class="an-form-grid-2">
                <input v-model="probeStart" type="date" class="input" aria-label="验证开始日期" data-testid="probe-start" />
                <input v-model="probeEnd" type="date" class="input" aria-label="验证结束日期" data-testid="probe-end" />
              </div>
              <div class="an-note-text" style="margin:8px 0 12px">当前输入计算跨度：<b class="num">{{ probeRangeCheck.days || '—' }} 天</b><span v-if="probeRangeCheck.localError" class="an-down">（前端提示：{{ probeRangeCheck.localError.code }}；下方按钮可直接请求服务端核对 400 响应）</span></div>
              <button type="button" class="btn btn-primary btn-sm" :disabled="probeLoading" data-testid="states-range-probe" @click="runRangeProbe">{{ probeLoading ? '请求中…' : '请求 overview 验证区间' }}</button>

              <div v-if="probeResult" class="an-modal-error" :class="{ 'is-ok': probeResult.ok }" style="margin-top:12px" role="status" data-testid="states-probe-result" :data-code="probeResult.code" :data-status="probeResult.status">
                <div class="an-modal-error-title">{{ probeResult.title }}</div>
                <p><b class="num">{{ probeResult.code }}</b> · {{ probeResult.message }}</p>
                <p v-if="probeResult.extra" class="an-cell-sub num" style="word-break:break-all">{{ probeResult.extra }}</p>
              </div>
            </div>
          </div>

          <div class="card" data-testid="scope-and-degrade-probe-card">
            <div class="card-head"><div><div class="card-title">越权范围与超时降级验证</div><div class="card-sub">越权请求触发全局 403 页面；超时降级读取真实 degraded 标记</div></div></div>
            <div class="card-body">
              <div class="field" style="margin-bottom:10px">
                <label for="states-scope-select">尝试请求的数据范围 scope（角色固定范围：{{ meta.scope }}）</label>
                <div style="display:flex;gap:8px">
                  <select id="states-scope-select" v-model="probeScopeValue" class="select" style="flex:1" data-testid="states-scope-select">
                    <option value="all">全部（all）<template v-if="meta.scope !== 'all'"> · 非当前授权</template></option>
                    <option value="category">指定分类（category）<template v-if="meta.scope !== 'category'"> · 非当前授权</template></option>
                    <option value="self">仅本人（self）<template v-if="meta.scope !== 'self'"> · 非当前授权</template></option>
                  </select>
                  <button type="button" class="btn btn-secondary btn-sm" :disabled="probeScopeLoading" data-testid="states-scope-probe" @click="runScopeProbe">发送越权请求</button>
                </div>
              </div>
              <div v-if="scopeProbeResult" class="an-modal-error is-ok" data-testid="states-scope-probe-result"><p>{{ scopeProbeResult.code }} · {{ scopeProbeResult.message }}</p></div>

              <div style="border-top:1px solid var(--line);padding-top:12px;margin-top:12px">
                <p class="an-note-text" style="margin:0 0 10px">查询超过服务端超时阈值（默认 8000ms，环境变量 ANALYTICS_QUERY_TIMEOUT_MS 可调）时返回 HTTP 200 简化结果，页面显示黄色「查询已降级为简化结果」横幅并提供收窄时间入口。</p>
                <button type="button" class="btn btn-secondary btn-sm" :disabled="degradedChecking" data-testid="states-degrade-check" @click="checkDegradation">查询并检查降级标记</button>
                <div v-if="degradedProbeResult" class="an-note-text" style="margin-top:8px" data-testid="states-degrade-result">degraded = {{ String(degradedProbeResult.degraded) }} · {{ degradedProbeResult.tip }}</div>
              </div>

              <div style="border-top:1px solid var(--line);padding-top:12px;margin-top:12px;display:flex;align-items:center;justify-content:space-between;gap:12px">
                <span class="hint">当前账号 analytics:read：{{ session.canAnalyticsRead ? '已授予' : '未授予' }} · analytics:export：{{ session.canAnalyticsExport ? '已授予' : '未授予' }}</span>
                <button v-if="!session.canAnalyticsExport" type="button" class="btn-link" @click="navigate('/admin/analytics/exports')">查看导出权限 403 状态</button>
              </div>
            </div>
          </div>
        </div>
      </template>
    </AsyncState>
  </section>
</template>
