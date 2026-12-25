<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import AnalyticsSubNav from '../components/analytics/AnalyticsSubNav.vue';
import DateRangeFilter from '../components/analytics/DateRangeFilter.vue';
import FreshnessBanners from '../components/analytics/FreshnessBanners.vue';
import AsyncState from '../components/analytics/AsyncState.vue';
import BarChart from '../components/analytics/BarChart.vue';
import ExportCreateModal from '../components/analytics/ExportCreateModal.vue';
import { analyticsApi, type DistributorListResponse } from '../api/analytics';
import { ApiClientError } from '../api/client';
import { navigate } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import {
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
const page = ref(Math.max(1, Number(q.page) || 1));
const pageSize = ref(20);
const topLimit = ref([5, 10, 20].includes(Number(q.top_limit)) ? Number(q.top_limit) : 5);
const keywordInput = ref(q.keyword || '');
const keyword = ref(q.keyword || '');

const data = ref<DistributorListResponse | null>(null);
const loading = ref(true);
const error = ref('');
const errorCode = ref('');
const errorStatus = ref(0);
const exportOpen = ref(false);
let seq = 0;

function syncUrl() {
  replaceHashQuery('/admin/analytics/distributors', {
    preset: preset.value,
    start: start.value,
    end: end.value,
    top_limit: topLimit.value !== 5 ? topLimit.value : undefined,
    page: page.value > 1 ? page.value : undefined,
    keyword: keyword.value || undefined,
  });
}

async function load() {
  const current = ++seq;
  loading.value = true;
  error.value = '';
  errorCode.value = '';
  errorStatus.value = 0;
  syncUrl();
  try {
    const res = await analyticsApi.distributors({
      start: start.value,
      end: end.value,
      top_limit: topLimit.value,
      page: page.value,
      page_size: pageSize.value,
      keyword: keyword.value || undefined,
    });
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
      error.value = '加载分销分析失败';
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
  page.value = 1;
  load();
}

function narrowTo7d() {
  const r = presetRange('7d');
  start.value = r.start;
  end.value = r.end;
  preset.value = '7d';
  page.value = 1;
  load();
}

function applyKeyword() {
  keyword.value = keywordInput.value.trim();
  page.value = 1;
  load();
}

const totalPages = computed(() => Math.max(1, Math.ceil((data.value?.total || 0) / pageSize.value)));
const trendLabels = computed(() => (data.value?.trend || []).map((p) => p.date));
const trendSeries = computed(() => [
  { key: 'l1', name: '一级佣金', color: '#0071e3', values: (data.value?.trend || []).map((p) => (p.has_data ? p.commission_l1 : null)) },
  { key: 'l2', name: '二级佣金', color: '#34c759', values: (data.value?.trend || []).map((p) => (p.has_data ? p.commission_l2 : null)) },
]);

function onExportCreated() {
  showToast('分销导出任务已创建，已进入导出中心');
  navigate('/admin/analytics/exports');
}

onMounted(load);
</script>

<template>
  <section class="page an-page" data-testid="analytics-dist-page">
    <AnalyticsSubNav current="dist" />

    <div class="page-head">
      <div>
        <h1 class="page-title">分销分析</h1>
        <p class="page-sub">分销员新增与累计、一级 / 二级佣金、已入账与待结算；退款回冲单列，待抵扣不重复计入；与 04 佣金余额口径一致。</p>
      </div>
      <div class="page-actions">
        <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="dist-refresh" @click="load"><Icon name="refresh" :size="14" />刷新</button>
        <button type="button" class="btn btn-primary" :disabled="!session.canAnalyticsExport" :title="session.canAnalyticsExport ? '导出分销佣金数据' : '缺少 analytics:export 权限'" data-testid="dist-export-btn" @click="exportOpen = true">导出</button>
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
        <div class="an-metric-grid an-banner-stack" data-testid="dist-summary-grid">
          <div class="card an-metric-card an-static-card">
            <div class="an-metric-label">分销员数（累计）</div>
            <div class="an-metric-value num">{{ formatInt(data.summary.distributor_total) }}</div>
            <div class="an-metric-foot">本期新增 {{ formatInt(data.summary.distributor_new) }} 人</div>
          </div>
          <div class="card an-metric-card an-static-card">
            <div class="an-metric-label">一级佣金</div>
            <div class="an-metric-value num">{{ formatYuan(data.summary.commission_l1, data.empty) }}</div>
            <div class="an-metric-foot">一级关系佣金合计（含已入账与待结算）</div>
          </div>
          <div class="card an-metric-card an-static-card">
            <div class="an-metric-label">二级佣金</div>
            <div class="an-metric-value num">{{ formatYuan(data.summary.commission_l2, data.empty) }}</div>
            <div class="an-metric-foot">二级关系佣金合计（含已入账与待结算）</div>
          </div>
          <div class="card an-metric-card an-static-card">
            <div class="an-metric-label">佣金支出（一级 + 二级）</div>
            <div class="an-metric-value num" data-testid="dist-commission-total">{{ formatYuan(data.summary.commission_total, data.empty) }}</div>
            <div class="an-metric-foot">等于已入账 + 待结算，与 04 台账对账</div>
          </div>
          <div class="card an-metric-card an-static-card">
            <div class="an-metric-label">已入账</div>
            <div class="an-metric-value num" data-testid="dist-settled">{{ formatYuan(data.summary.settled_amount, data.empty) }}</div>
            <div class="an-metric-foot">对应 04 已入账佣金口径</div>
          </div>
          <div class="card an-metric-card an-static-card">
            <div class="an-metric-label">待结算</div>
            <div class="an-metric-value num" data-testid="dist-pending">{{ formatYuan(data.summary.pending_amount, data.empty) }}</div>
            <div class="an-metric-foot">待抵扣 {{ formatYuan(data.summary.pending_offset, data.empty) }} · 不重复计入</div>
          </div>
          <div class="card an-metric-card an-static-card">
            <div class="an-metric-label">退款回冲（单列）</div>
            <div class="an-metric-value num" data-testid="dist-reversal">{{ formatYuan(data.summary.reversal_amount, data.empty) }}</div>
            <div class="an-metric-foot">回冲单列扣减，不计入佣金支出加项</div>
          </div>
          <div class="card an-metric-card an-static-card">
            <div class="an-metric-label">分销订单数</div>
            <div class="an-metric-value num">{{ formatInt(data.summary.orders, data.empty) }}</div>
            <div class="an-metric-foot">与佣金台账口径一致</div>
          </div>
        </div>

        <div class="an-two-col an-banner-stack an-dist-charts">
          <div class="card an-chart-card">
            <div class="card-head">
              <div><div class="card-title">佣金支出趋势</div><div class="card-sub">按日拆分一级与二级佣金，单位：元</div></div>
            </div>
            <div class="card-body" style="padding-top:10px">
              <AsyncState :empty="!data.trend.some((p) => p.has_data)" empty-title="该区间暂无佣金趋势数据" empty-desc="无佣金入账或待结算的自然日不绘制虚假数值。" compact>
                <BarChart :labels="trendLabels" :series="trendSeries" value-kind="money" unit-label="单位：元（轴刻度万元）" />
              </AsyncState>
            </div>
          </div>

          <div class="card">
            <div class="card-head">
              <div><div class="card-title">Top 分销员</div><div class="card-sub">按佣金排序，含订单数与客单价</div></div>
              <select v-model.number="topLimit" class="select an-page-size" aria-label="Top 榜条数" data-testid="dist-top-limit" @change="load">
                <option :value="5">Top 5</option>
                <option :value="10">Top 10</option>
                <option :value="20">Top 20</option>
              </select>
            </div>
            <div class="an-top-list" data-testid="dist-top-list">
              <AsyncState :empty="!data.top.length" empty-title="暂无 Top 分销员数据" empty-desc="当前区间与关键字下没有分销佣金记录。" compact>
                <div v-for="t in data.top" :key="t.distributor_id" class="an-top-row" :data-testid="`dist-top-${t.distributor_id}`">
                  <span class="an-rank" :class="{ 'is-top': t.rank <= 3 }">{{ t.rank }}</span>
                  <div class="an-top-person">
                    <b>{{ t.name }}</b>
                    <span class="an-cell-sub">{{ t.phone_masked || '手机号未授权' }} · {{ t.dist_code || `D-${t.distributor_id}` }}</span>
                  </div>
                  <div class="an-top-meta">
                    <b class="num">{{ formatYuan(t.commission) }}</b>
                    <span class="an-cell-sub num">{{ t.orders }} 单 · 客单 {{ formatYuan(t.avg_order_amount) }}</span>
                  </div>
                </div>
              </AsyncState>
            </div>
          </div>
        </div>

        <div class="card an-banner-stack">
          <div class="card-head">
            <div class="card-title">分销员明细</div>
            <div class="an-filter-inline">
              <input v-model="keywordInput" class="input" style="width:210px;height:32px" placeholder="搜索姓名 / 编码" data-testid="dist-keyword" @keyup.enter="applyKeyword" />
              <button type="button" class="btn btn-secondary btn-sm" data-testid="dist-search" @click="applyKeyword">筛选</button>
            </div>
          </div>
          <div v-if="error && data" class="an-banner an-banner-danger" style="margin:12px 20px 0">
            <Icon name="alert" :size="15" /><div style="flex:1">刷新失败：{{ error }}</div><button type="button" class="btn btn-sm btn-secondary" @click="load">重试</button>
          </div>
          <div class="tbl-wrap">
            <table class="tbl an-table" data-testid="dist-table">
              <thead>
                <tr><th>分销员</th><th>关系层级</th><th class="th-right">订单数</th><th class="th-right">佣金</th><th class="th-right">已入账</th><th class="th-right">待结算</th><th class="th-right">待抵扣</th><th class="th-right">退款回冲</th></tr>
              </thead>
              <tbody>
                <tr v-for="item in data.items" :key="item.distributor_id" :data-testid="`dist-row-${item.distributor_id}`">
                  <td>
                    <div class="cell-name">{{ item.name }}</div>
                    <div class="an-cell-sub">{{ item.dist_code || `D-${item.distributor_id}` }} · {{ item.phone_masked || '—' }}</div>
                  </td>
                  <td><div class="an-tag-row"><span v-for="lv in item.levels" :key="lv" class="tag">{{ lv === 1 ? '一级' : '二级' }}</span></div></td>
                  <td class="td-right num">{{ item.has_data ? formatInt(item.orders) : '—' }}</td>
                  <td class="td-right num">{{ formatYuan(item.commission, !item.has_data) }}</td>
                  <td class="td-right num">{{ formatYuan(item.settled_amount, !item.has_data) }}</td>
                  <td class="td-right num">{{ formatYuan(item.pending_amount, !item.has_data) }}</td>
                  <td class="td-right num muted">{{ formatYuan(item.pending_offset, !item.has_data) }}</td>
                  <td class="td-right num">{{ formatYuan(item.reversal_amount, !item.has_data) }}</td>
                </tr>
              </tbody>
            </table>
          </div>
          <div class="pager">
            <span>共 {{ formatInt(data.total) }} 人 · 第 {{ page }} / {{ totalPages }} 页</span>
            <div class="an-pager-controls">
              <button type="button" class="btn btn-secondary btn-sm" :disabled="page <= 1 || loading" data-testid="dist-prev" @click="page -= 1; load()">上一页</button>
              <button type="button" class="btn btn-secondary btn-sm" :disabled="!data.has_more || loading" data-testid="dist-next" @click="page += 1; load()">下一页</button>
            </div>
          </div>
          <div class="an-card-footnote">{{ data.note }}</div>
        </div>
      </template>
    </AsyncState>

    <ExportCreateModal
      :open="exportOpen"
      initial-data-scope="distributor"
      :initial-start="start"
      :initial-end="end"
      :scope-label="data?.scope_label || '按角色授权'"
      @close="exportOpen = false"
      @created="onExportCreated"
    />
  </section>
</template>
