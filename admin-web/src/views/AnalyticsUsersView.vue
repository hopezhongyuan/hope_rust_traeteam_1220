<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import AnalyticsSubNav from '../components/analytics/AnalyticsSubNav.vue';
import DateRangeFilter from '../components/analytics/DateRangeFilter.vue';
import FreshnessBanners from '../components/analytics/FreshnessBanners.vue';
import AsyncState from '../components/analytics/AsyncState.vue';
import BarChart from '../components/analytics/BarChart.vue';
import ExportCreateModal from '../components/analytics/ExportCreateModal.vue';
import { analyticsApi, type UserAnalyticsResponse } from '../api/analytics';
import { ApiClientError } from '../api/client';
import { navigate } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import {
  formatBps,
  formatInt,
  formatYuan,
  presetRange,
  readHashQuery,
  replaceHashQuery,
  type RangePreset,
} from '../utils/analytics';

const q = readHashQuery();
const initialPreset = (['today', 'yesterday', '7d', '30d'].includes(q.preset) ? q.preset : '7d') as Exclude<RangePreset, 'custom'>;
const defaultRange = presetRange(initialPreset);
const start = ref(q.start || defaultRange.start);
const end = ref(q.end || defaultRange.end);
const preset = ref<RangePreset>(q.start ? 'custom' : initialPreset);

const data = ref<UserAnalyticsResponse | null>(null);
const loading = ref(true);
const error = ref('');
const errorCode = ref('');
const errorStatus = ref(0);
const exportOpen = ref(false);
let seq = 0;

function syncUrl() {
  replaceHashQuery('/admin/analytics/users', { preset: preset.value, start: start.value, end: end.value });
}

async function load() {
  const current = ++seq;
  loading.value = true;
  error.value = '';
  errorCode.value = '';
  errorStatus.value = 0;
  syncUrl();
  try {
    const res = await analyticsApi.users({ start: start.value, end: end.value });
    if (current !== seq) return;
    data.value = res;
    start.value = res.range.start;
    end.value = res.range.end;
    syncUrl();
  } catch (err) {
    if (current !== seq) return;
    if (err instanceof ApiClientError) {
      error.value = err.message;
      errorCode.value = err.code;
      errorStatus.value = err.status;
    } else {
      error.value = '加载用户分析失败';
      errorCode.value = 'UNKNOWN_ERROR';
    }
  } finally {
    if (current === seq) loading.value = false;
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

const noPeriodData = computed(() => {
  const d = data.value;
  if (!d) return true;
  return d.summary.paying_users === 0 && d.summary.new_users === 0 && d.new_users_trend.every((p) => !p.has_data);
});

const trendLabels = computed(() => (data.value?.new_users_trend || []).map((p) => p.date));
const trendSeries = computed(() => [{
  key: 'new_users',
  name: '新增用户',
  color: '#0071e3',
  values: (data.value?.new_users_trend || []).map((p) => (p.has_data ? p.new_users : null)),
}]);

const newRatio = computed(() => data.value?.composition.new_ratio_bps ?? data.value?.summary.new_gmv_ratio_bps ?? null);
const oldRatio = computed(() => data.value?.composition.old_ratio_bps ?? data.value?.summary.old_gmv_ratio_bps ?? null);

const circumference = 2 * Math.PI * 52;
const donutDash = computed(() => {
  if (newRatio.value === null || oldRatio.value === null) return null;
  const newLen = (newRatio.value / 10_000) * circumference;
  return { newLen, oldLen: Math.max(0, circumference - newLen) };
});

const segmentRows = computed(() => {
  const d = data.value;
  if (!d) return [];
  const rows = d.segments.filter((s) => s.segment !== 'total');
  rows.push({
    segment: 'total',
    label: '合计',
    definition: '期内全部支付成功用户（与总览 GMV 同口径）',
    paying_users: d.summary.paying_users,
    paid_orders: d.summary.paid_orders,
    repeat_users: d.summary.repeat_users,
    repeat_rate_bps: d.summary.repeat_rate_bps,
    gmv: d.summary.gmv,
    avg_order_amount: d.summary.avg_order_amount,
  });
  return rows;
});

function onExportCreated() {
  showToast('用户分析导出任务已创建，已进入导出中心');
  navigate('/admin/analytics/exports');
}

onMounted(load);
</script>

<template>
  <section class="page an-page" data-testid="analytics-users-page">
    <AnalyticsSubNav current="users" />

    <div class="page-head">
      <div>
        <h1 class="page-title">用户分析</h1>
        <p class="page-sub">新增用户、新老客构成、复购率与客单价拆分；新客指期内首次支付成功用户，复购按期内支付满 2 次统计，注册未支付不计入。</p>
      </div>
      <div class="page-actions">
        <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="users-refresh" @click="load"><Icon name="refresh" :size="14" />刷新</button>
        <button type="button" class="btn btn-primary" :disabled="!session.canAnalyticsExport" :title="session.canAnalyticsExport ? '导出用户分析数据' : '缺少 analytics:export 权限'" data-testid="users-export-btn" @click="exportOpen = true">导出</button>
      </div>
    </div>

    <DateRangeFilter
      :start="start"
      :end="end"
      :preset="preset"
      :show-compare="false"
      :scope-label="data?.scope_label || '按角色授权'"
      :scope-locked="data?.scope_locked || false"
      :loading="loading"
      @apply="onApply"
    />

    <div class="an-banner-stack">
      <FreshnessBanners
        :freshness="data?.freshness"
        :degraded="data?.degraded"
        :degradation-tip="data?.degradation_tip"
        :scope-label="data?.scope_label"
        :scope-locked="data?.scope_locked"
        @narrow="narrowTo7d"
      />
    </div>

    <AsyncState
      :loading="loading && !data"
      :error="error && !data ? error : ''"
      :error-code="errorCode"
      :error-status="errorStatus"
      @retry="load"
    >
      <template v-if="data">
        <div class="an-banner an-banner-stack" :class="data.reconciliation_with_user_table ? 'an-banner-green' : 'an-banner-warn'" data-testid="user-reconcile-status">
          <Icon :name="data.reconciliation_with_user_table ? 'check' : 'alert'" :size="15" />
          <div>
            <b>{{ data.reconciliation_with_user_table ? '新增用户已与 02 用户表完成对账' : '新增用户与 02 用户表对账未确认' }}</b>
            <div class="an-banner-sub">本期新增用户 <b class="num">{{ formatInt(data.summary.new_users, noPeriodData) }}</b> 人 · 期内支付用户 <b class="num">{{ formatInt(data.summary.paying_users, noPeriodData) }}</b> 人</div>
          </div>
        </div>

        <div class="an-metric-grid an-banner-stack" data-testid="user-summary-grid">
          <div class="card an-metric-card an-static-card">
            <div class="an-metric-label">新增用户（注册口径）</div>
            <div class="an-metric-value num" data-testid="user-new-users">{{ formatInt(data.summary.new_users, noPeriodData) }}</div>
            <div class="an-metric-foot">新客（首次支付）{{ formatInt(data.summary.new_customers, noPeriodData) }} 人 · 注册未支付不计入新客</div>
          </div>
          <div class="card an-metric-card an-static-card">
            <div class="an-metric-label">复购率</div>
            <div class="an-metric-value num" data-testid="user-repeat-rate">{{ formatBps(data.summary.repeat_rate_bps) }}</div>
            <div class="an-metric-foot">复购用户 {{ formatInt(data.summary.repeat_users, noPeriodData) }} 人 ÷ 支付用户 {{ formatInt(data.summary.paying_users, noPeriodData) }} 人</div>
          </div>
          <div class="card an-metric-card an-static-card">
            <div class="an-metric-label">客单价</div>
            <div class="an-metric-value num" data-testid="user-avg-order">{{ formatYuan(data.summary.avg_order_amount) }}</div>
            <div class="an-metric-foot">GMV {{ formatYuan(data.summary.gmv, noPeriodData) }} ÷ 支付 {{ formatInt(data.summary.paid_orders, noPeriodData) }} 单</div>
          </div>
          <div class="card an-metric-card an-static-card">
            <div class="an-metric-label">老客 GMV 占比</div>
            <div class="an-metric-value num" data-testid="user-old-ratio">{{ formatBps(oldRatio) }}</div>
            <div class="an-metric-foot">老客 {{ formatYuan(data.summary.old_gmv, noPeriodData) }} · 新客 {{ formatYuan(data.summary.new_gmv, noPeriodData) }}</div>
          </div>
        </div>

        <div class="an-two-col an-banner-stack">
          <div class="card an-chart-card">
            <div class="card-head"><div><div class="card-title">新增用户趋势</div><div class="card-sub">按自然日注册统计，与 02 用户表口径一致 · 单位：人</div></div></div>
            <div class="card-body" style="padding-top:10px">
              <AsyncState :empty="data.new_users_trend.every((p) => !p.has_data)" empty-title="该区间暂无新增用户数据" empty-desc="无统计数据的日期不以 0 冒充新增人数，可切换时间范围。" compact>
                <BarChart :labels="trendLabels" :series="trendSeries" value-kind="number" unit-label="单位：人" />
              </AsyncState>
            </div>
          </div>

          <div class="card">
            <div class="card-head"><div><div class="card-title">新老客构成</div><div class="card-sub">按支付 GMV 构成 · 新客 / 老客金额与占比</div></div></div>
            <div class="an-donut-wrap" data-testid="user-composition">
              <svg viewBox="0 0 160 160" class="an-donut-svg" aria-label="新老客构成环形图" style="font-size:11px">
                <circle cx="80" cy="80" r="52" fill="none" stroke="#f0f0f3" stroke-width="18" />
                <template v-if="donutDash">
                  <circle cx="80" cy="80" r="52" fill="none" stroke="#0071e3" stroke-width="18" :stroke-dasharray="`${donutDash.oldLen} ${circumference}`" transform="rotate(-90 80 80)" />
                  <circle cx="80" cy="80" r="52" fill="none" stroke="#34c759" stroke-width="18" :stroke-dasharray="`${donutDash.newLen} ${circumference}`" :stroke-dashoffset="-donutDash.oldLen" transform="rotate(-90 80 80)" />
                </template>
                <text x="80" y="78" text-anchor="middle" fill="#1d1d1f" font-size="15" font-weight="600">{{ formatBps(oldRatio) }}</text>
                <text x="80" y="96" text-anchor="middle" fill="#8e8e93" font-size="11">老客 GMV 占比</text>
              </svg>
              <div class="an-donut-legend">
                <div class="an-donut-item"><span class="an-legend-dot" style="background:#0071e3"></span><div><b>老客 · {{ formatBps(oldRatio) }}</b><p class="an-cell-sub" style="margin:3px 0 0">GMV {{ formatYuan(data.composition.old_gmv, noPeriodData) }} · 支付用户 {{ formatInt(data.summary.old_customers, noPeriodData) }}</p></div></div>
                <div class="an-donut-item"><span class="an-legend-dot" style="background:#34c759"></span><div><b>新客 · {{ formatBps(newRatio) }}</b><p class="an-cell-sub" style="margin:3px 0 0">GMV {{ formatYuan(data.composition.new_gmv, noPeriodData) }} · 新客 {{ formatInt(data.summary.new_customers, noPeriodData) }}</p></div></div>
                <p class="an-note-text" style="margin-top:10px">分母为 0 时占比显示「—」，不绘制虚假 100% 圆环。</p>
              </div>
            </div>
          </div>
        </div>

        <div class="card an-banner-stack">
          <div class="card-head"><div class="card-title">新老客对比</div><span class="hint">{{ data.range.start }} 至 {{ data.range.end }}</span></div>
          <div class="tbl-wrap">
            <table class="tbl an-table" data-testid="user-segment-table">
              <thead><tr><th style="width:24%">分组</th><th class="th-right">支付用户</th><th class="th-right">支付订单</th><th class="th-right">客单价</th><th class="th-right">GMV</th><th class="th-right">复购用户</th><th class="th-right">复购率</th></tr></thead>
              <tbody>
                <tr v-for="seg in segmentRows" :key="seg.segment" :class="{ 'an-total-row': seg.segment === 'total' }" :data-testid="`segment-${seg.segment}`">
                  <td>
                    <div class="cell-name">{{ seg.label }}</div>
                    <div class="an-cell-sub" style="max-width:290px">{{ seg.definition }}</div>
                  </td>
                  <td class="td-right num">{{ formatInt(seg.paying_users, noPeriodData) }}</td>
                  <td class="td-right num">{{ formatInt(seg.paid_orders, noPeriodData) }}</td>
                  <td class="td-right num">{{ formatYuan(seg.avg_order_amount) }}</td>
                  <td class="td-right num">{{ formatYuan(seg.gmv, noPeriodData) }}</td>
                  <td class="td-right num">{{ formatInt(seg.repeat_users, noPeriodData) }}</td>
                  <td class="td-right num">{{ formatBps(seg.repeat_rate_bps) }}</td>
                </tr>
              </tbody>
            </table>
          </div>
          <div class="an-card-footnote">{{ data.note }}</div>
        </div>
      </template>
    </AsyncState>

    <ExportCreateModal
      :open="exportOpen"
      initial-data-scope="user"
      :initial-start="start"
      :initial-end="end"
      :scope-label="data?.scope_label || '按角色授权'"
      @close="exportOpen = false"
      @created="onExportCreated"
    />
  </section>
</template>
