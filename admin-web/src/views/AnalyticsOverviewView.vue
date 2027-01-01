<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import DateRangeFilter from '../components/analytics/DateRangeFilter.vue';
import FreshnessBanners from '../components/analytics/FreshnessBanners.vue';
import AsyncState from '../components/analytics/AsyncState.vue';
import LineChart from '../components/analytics/LineChart.vue';
import ExportCreateModal from '../components/analytics/ExportCreateModal.vue';
import { analyticsApi, type OverviewResponse, type MetricCompare } from '../api/analytics';
import { ApiClientError } from '../api/client';
import { navigate } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import {
  formatBps,
  formatCardMoney,
  formatInt,
  formatPpChange,
  formatSignedBps,
  formatTurnoverDays,
  formatYuan,
  presetRange,
  readHashQuery,
  replaceHashQuery,
  sanitizeAnalyticsCopy,
  type RangePreset,
} from '../utils/analytics';
import { sanitizeMerchantMessage } from '../utils/merchantError';

const q = readHashQuery();
const initialPreset = (['today', 'yesterday', '7d', '30d', 'custom'].includes(q.preset) ? q.preset : 'today') as RangePreset;
const fallbackRange = presetRange(initialPreset === 'custom' ? 'today' : initialPreset);
const start = ref(q.start || fallbackRange.start);
const end = ref(q.end || fallbackRange.end);
const preset = ref<RangePreset>(q.start ? 'custom' : initialPreset);
const compareEnabled = ref(q.compare !== 'none' && q.compare !== '0');
const requestedScope = ref(q.scope || '');

const data = ref<OverviewResponse | null>(null);
const loading = ref(true);
const error = ref('');
const errorCode = ref('');
const errorStatus = ref(0);
const exportOpen = ref(false);
const defsOpen = ref(false);
let seq = 0;

const turnoverDisplay = computed(() => {
  const t = data.value?.stock_turnover;
  if (!t || !t.available) return '—';
  if (!t.begin_stock || t.begin_stock <= 0) return '—';
  return formatTurnoverDays(t.turnover_days_bps);
});

function syncUrl() {
  replaceHashQuery('/admin/analytics/overview', {
    preset: preset.value,
    start: start.value,
    end: end.value,
    compare: compareEnabled.value ? undefined : 'none',
    scope: requestedScope.value || undefined,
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
    const res = await analyticsApi.overview({
      start: start.value,
      end: end.value,
      compare: compareEnabled.value ? '1' : 'none',
      scope: requestedScope.value || undefined,
    });
    if (current !== seq) return;
    data.value = res;
    // 服务端返回的规范化区间回写筛选显示。
    start.value = res.range.start;
    end.value = res.range.end;
    syncUrl();
  } catch (err) {
    if (current !== seq) return;
    if (err instanceof ApiClientError) {
      error.value = sanitizeMerchantMessage(err.message, '加载经营总览失败，请稍后重试');
      errorCode.value = err.code;
      errorStatus.value = err.status;
    } else {
      error.value = '加载经营总览失败，请稍后重试';
      errorCode.value = 'UNKNOWN_ERROR';
    }
  } finally {
    if (current === seq) loading.value = false;
  }
}

function onApply(v: { start: string; end: string; preset: RangePreset; compare: boolean }) {
  start.value = v.start;
  end.value = v.end;
  preset.value = v.preset;
  compareEnabled.value = v.compare;
  load();
}

function applyPresetQuick(p: '7d' | '30d') {
  const r = presetRange(p);
  start.value = r.start;
  end.value = r.end;
  preset.value = p;
  compareEnabled.value = true;
  load();
}

function narrowTo7d() {
  applyPresetQuick('7d');
}

interface MetricCard {
  key: string;
  label: string;
  value: string;
  exactTitle: string;
  compare?: MetricCompare;
  compareText: string;
  direction: string | null;
  foot: string;
  target: string;
}

const cards = computed<MetricCard[]>(() => {
  const d = data.value;
  if (!d) return [];
  const m = d.metrics;
  const c = d.comparison;
  const empty = d.empty;
  const cmpText = (item: MetricCompare | undefined, isRate = false): string => {
    if (!item) return '未开启环比';
    if (isRate) {
      const pp = formatPpChange(item.change_pp_bps);
      return pp === '—' ? '环比：—' : `环比 ${pp}`;
    }
    return item.change_rate_bps === null ? `环比 ${formatPpChange(item.delta)}` : `环比 ${formatSignedBps(item.change_rate_bps)}`;
  };
  return [
    {
      key: 'gmv', label: 'GMV', value: formatCardMoney(m.gmv, empty), exactTitle: formatYuan(m.gmv, empty),
      compare: c?.gmv, compareText: cmpText(c?.gmv), direction: c?.gmv.direction || null, foot: '含运费 · 未支付与未支付取消不计', target: '/admin/analytics/goods',
    },
    {
      key: 'paid_orders', label: '支付订单数', value: formatInt(m.paid_orders, empty), exactTitle: formatInt(m.paid_orders, empty),
      compare: c?.paid_orders, compareText: cmpText(c?.paid_orders), direction: c?.paid_orders.direction || null, foot: '支付成功订单按子单计数', target: '/admin/analytics/goods',
    },
    {
      key: 'avg_order_amount', label: '客单价', value: formatYuan(m.avg_order_amount, empty), exactTitle: formatYuan(m.avg_order_amount, empty),
      compare: c?.avg_order_amount, compareText: cmpText(c?.avg_order_amount), direction: c?.avg_order_amount.direction || null, foot: 'GMV ÷ 支付订单数，分母 0 为 —', target: '/admin/analytics/goods',
    },
    {
      key: 'refund_amount', label: '退款额', value: formatCardMoney(m.refund_amount, empty), exactTitle: formatYuan(m.refund_amount, empty),
      compare: c?.refund_amount, compareText: cmpText(c?.refund_amount), direction: c?.refund_amount.direction || null, foot: `净 GMV ${formatCardMoney(m.net_gmv, empty)}`, target: '/admin/analytics/goods',
    },
    {
      key: 'refund_rate', label: '退款率', value: formatBps(m.refund_rate_bps), exactTitle: formatBps(m.refund_rate_bps),
      compare: c?.refund_rate, compareText: cmpText(c?.refund_rate, true), direction: c?.refund_rate.direction || null, foot: '退款额 ÷ 成交总额（GMV）', target: '/admin/analytics/goods',
    },
    {
      key: 'new_users', label: '新增用户', value: formatInt(m.new_users, empty), exactTitle: formatInt(m.new_users, empty),
      compare: c?.new_users, compareText: cmpText(c?.new_users), direction: c?.new_users.direction || null, foot: '当日首次注册', target: '/admin/analytics/users',
    },
    {
      key: 'conversion_rate', label: '下单转化', value: formatBps(m.conversion_rate_bps), exactTitle: formatBps(m.conversion_rate_bps),
      compare: c?.conversion_rate, compareText: cmpText(c?.conversion_rate, true), direction: c?.conversion_rate.direction || null, foot: `支付单 ÷ 下单用户（${formatInt(m.order_users, empty)} 人下单）`, target: '/admin/analytics/goods',
    },
    {
      key: 'commission_total', label: '佣金支出', value: formatYuan(m.commission_total, empty), exactTitle: formatYuan(m.commission_total, empty),
      compare: c?.commission_total, compareText: cmpText(c?.commission_total), direction: c?.commission_total.direction || null, foot: `已入账 ${formatYuan(m.commission_settled, empty)} + 待结算 ${formatYuan(m.commission_pending, empty)}`, target: '/admin/analytics/distributors',
    },
  ];
});

const trendSeries = computed(() => {
  const t = data.value?.trend || [];
  return [
    { key: 'gmv', name: 'GMV', color: '#0071e3', values: t.map((p) => (p.has_data ? p.gmv : null)) },
    { key: 'net_gmv', name: '净 GMV', color: '#1a7f45', values: t.map((p) => (p.has_data ? p.net_gmv : null)) },
    { key: 'refund', name: '退款额', color: '#c8102e', values: t.map((p) => (p.has_data ? p.refund_amount : null)) },
  ];
});

const compareRows = computed(() => {
  const d = data.value;
  if (!d?.comparison) return [];
  const c = d.comparison;
  const moneyDelta = (v: number | null | undefined) => (v === null || v === undefined ? '—' : `${v > 0 ? '+' : ''}${formatYuan(v)}`);
  const intDelta = (v: number | null | undefined) => (v === null || v === undefined ? '—' : `${v > 0 ? '+' : ''}${formatInt(v)}`);
  const rateDelta = (item: MetricCompare) => formatPpChange(item.change_pp_bps);
  return [
    { label: 'GMV', cur: formatYuan(d.metrics.gmv), prev: formatYuan(c.gmv.previous), delta: moneyDelta(c.gmv.delta), rate: formatSignedBps(c.gmv.change_rate_bps), dir: c.gmv.direction },
    { label: '支付订单数', cur: formatInt(d.metrics.paid_orders), prev: formatInt(c.paid_orders.previous), delta: intDelta(c.paid_orders.delta), rate: formatSignedBps(c.paid_orders.change_rate_bps), dir: c.paid_orders.direction },
    { label: '客单价', cur: formatYuan(d.metrics.avg_order_amount), prev: formatYuan(c.avg_order_amount.previous), delta: moneyDelta(c.avg_order_amount.delta), rate: formatSignedBps(c.avg_order_amount.change_rate_bps), dir: c.avg_order_amount.direction },
    { label: '净 GMV', cur: formatYuan(d.metrics.net_gmv), prev: formatYuan(c.net_gmv.previous), delta: moneyDelta(c.net_gmv.delta), rate: formatSignedBps(c.net_gmv.change_rate_bps), dir: c.net_gmv.direction },
    { label: '退款额', cur: formatYuan(d.metrics.refund_amount), prev: formatYuan(c.refund_amount.previous), delta: moneyDelta(c.refund_amount.delta), rate: formatSignedBps(c.refund_amount.change_rate_bps), dir: c.refund_amount.direction },
    { label: '退款率', cur: formatBps(d.metrics.refund_rate_bps), prev: formatBps(c.refund_rate.previous), delta: rateDelta(c.refund_rate), rate: formatSignedBps(c.refund_rate.change_rate_bps), dir: c.refund_rate.direction },
    { label: '新增用户', cur: formatInt(d.metrics.new_users), prev: formatInt(c.new_users.previous), delta: intDelta(c.new_users.delta), rate: formatSignedBps(c.new_users.change_rate_bps), dir: c.new_users.direction },
    { label: '下单转化', cur: formatBps(d.metrics.conversion_rate_bps), prev: formatBps(c.conversion_rate.previous), delta: rateDelta(c.conversion_rate), rate: formatSignedBps(c.conversion_rate.change_rate_bps), dir: c.conversion_rate.direction },
    { label: '佣金支出', cur: formatYuan(d.metrics.commission_total), prev: formatYuan(c.commission_total.previous), delta: moneyDelta(c.commission_total.delta), rate: formatSignedBps(c.commission_total.change_rate_bps), dir: c.commission_total.direction },
  ];
});

const hasTrendData = computed(() => Boolean(data.value?.trend.some((p) => p.has_data)));

function goCard(target: string) {
  navigate(target, { start: start.value, end: end.value, preset: preset.value });
}

function onExportCreated() {
  showToast('导出任务已创建，已进入导出中心跟踪状态');
  navigate('/admin/analytics/exports');
}

function scrollToSection(id: string, expand = false): void {
  const el = document.getElementById(id);
  if (!el) return;
  if (expand && el instanceof HTMLDetailsElement) el.open = true;
  el.scrollIntoView({ behavior: 'smooth', block: 'start' });
}

onMounted(load);
</script>

<template>
  <section class="page an-page" data-testid="analytics-overview-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="analytics-refresh" @click="load"><Icon name="refresh" :size="14" />刷新</button>
        <button
          type="button"
          class="btn btn-primary"
          :disabled="!session.canAnalyticsExport"
          :title="session.canAnalyticsExport ? '新建导出任务' : '当前账号无导出权限，导出已禁用'"
          data-testid="overview-export-btn"
          @click="exportOpen = true"
        >
导出
</button>
        <button v-if="!session.canAnalyticsExport" type="button" class="btn-link" data-testid="overview-no-export-tip" @click="navigate('/admin/analytics/exports')">无导出权限说明</button>
    </Teleport>


    <DateRangeFilter
      :start="start"
      :end="end"
      :preset="preset"
      :compare="compareEnabled"
      :scope-label="data?.scope_label || '按角色授权'"
      :scope-locked="data?.scope_locked || false"
      :scope-category-count="data?.scope_category_ids.length || 0"
      :loading="loading"
      @apply="onApply"
    />

    <div class="an-banner-stack">
      <FreshnessBanners
        :freshness="data?.freshness"
        :degraded="data?.degraded"
        :degradation-tip="data?.degradation_tip"
        :reconciliation="data?.reconciliation"
        :scope-label="data?.scope_label"
        :scope-locked="data?.scope_locked"
        :scope-category-ids="data?.scope_category_ids"
        @narrow="narrowTo7d"
      />
    </div>

    <div v-if="error && data" class="an-banner an-banner-danger an-banner-stack" role="alert" data-testid="an-refresh-error">
      <Icon name="alert" :size="15" />
      <div style="flex:1"><b>刷新失败，已保留上次成功结果</b><div class="an-banner-sub">{{ error }}</div></div>
      <button type="button" class="btn btn-sm btn-secondary" @click="load">重试</button>
    </div>

    <AsyncState
      :loading="loading && !data"
      :error="error && !data ? error : ''"
      :error-code="errorCode"
      :error-status="errorStatus"
      @retry="load"
    >
      <template v-if="data">
        <div v-if="data.legacy_cal_version" class="an-banner an-banner-warn an-banner-stack" data-testid="overview-legacy-banner">
          <Icon name="clock" :size="15" />
          <div><b>历史口径版本标注</b><div class="an-banner-sub">本区间部分数据按历史口径统计（版本 {{ data.cal_versions.join('、') }}）。口径变更只对新数据生效，历史数据不会自动重算。</div></div>
        </div>

        <AsyncState v-if="data.empty" :empty="true" empty-title="该区间暂无经营统计数据" empty-desc="区间内没有可统计的支付、退款或用户行为汇总，指标卡以「—」展示而非补 0；可切换至近 7 天或近 30 天查看。" compact>
          <template #empty-action>
            <div style="display:flex;gap:8px;justify-content:center">
              <button type="button" class="btn btn-secondary btn-sm" data-testid="empty-switch-7d" @click="applyPresetQuick('7d')">查看近 7 天</button>
              <button type="button" class="btn btn-secondary btn-sm" data-testid="empty-switch-30d" @click="applyPresetQuick('30d')">查看近 30 天</button>
            </div>
          </template>
        </AsyncState>

        <nav class="anchor-nav" aria-label="页内导航">
          <button type="button" @click="scrollToSection('an-overview-metrics')">核心指标</button>
          <button type="button" @click="scrollToSection('an-stock-turnover')">库存周转</button>
          <button type="button" @click="scrollToSection('an-trend')">趋势与环比</button>
          <button type="button" @click="scrollToSection('an-compare-detail', true)">明细对比</button>
          <button type="button" data-testid="overview-definitions-btn" @click="defsOpen = true">口径说明</button>
        </nav>

        <div id="an-overview-metrics" class="an-metric-grid" data-testid="overview-metric-grid">
          <button
            v-for="card in cards"
            :key="card.key"
            type="button"
            class="card an-metric-card"
            :title="`精确值：${card.exactTitle}`"
            :data-testid="`metric-${card.key}`"
            @click="goCard(card.target)"
          >
            <div class="an-metric-label">{{ card.label }}</div>
            <div class="an-metric-value num">{{ card.value }}</div>
            <div class="an-metric-compare" :class="{ up: card.direction === 'up', down: card.direction === 'down' }">
              <Icon v-if="card.direction === 'up'" name="up" :size="12" />
              <Icon v-else-if="card.direction === 'down'" name="down" :size="12" />
              <span>{{ card.compareText }}</span>
            </div>
            <div class="an-metric-foot">{{ card.foot }}</div>
          </button>
        </div>

        <div id="an-stock-turnover" class="card an-turnover-card" data-testid="stock-turnover-card">
          <div class="an-turnover-main">
            <div class="an-metric-label">库存周转 · {{ data.stock_turnover.label }}</div>
            <div class="an-metric-value num">{{ turnoverDisplay }}</div>
            <div class="an-metric-foot">
              <template v-if="data.stock_turnover.available && data.stock_turnover.begin_stock > 0">周转率 {{ formatBps(data.stock_turnover.turnover_ratio_bps) }} · 周期 {{ data.stock_turnover.start }} 至 {{ data.stock_turnover.end }}（{{ data.stock_turnover.period_days }} 天）</template>
              <template v-else-if="data.stock_turnover.available">期初库存为 0，暂不计算周转天数</template>
              <template v-else>当前「仅本人」数据范围不开放全仓库存周转指标</template>
            </div>
          </div>
          <div class="an-turnover-stats">
            <div><span>期初库存</span><b class="num">{{ data.stock_turnover.available ? formatInt(data.stock_turnover.begin_stock) : '—' }}</b></div>
            <div><span>期末库存</span><b class="num">{{ data.stock_turnover.available ? formatInt(data.stock_turnover.end_stock) : '—' }}</b></div>
            <div><span>平均库存</span><b class="num">{{ data.stock_turnover.available ? formatInt(data.stock_turnover.avg_stock) : '—' }}</b></div>
            <div><span>出库数量</span><b class="num">{{ data.stock_turnover.available ? formatInt(data.stock_turnover.out_qty) : '—' }}</b></div>
            <div><span>数据来源</span><b style="font-size:12px">{{ data.stock_turnover.source === 'stat_daily' ? '每日库存快照' : data.stock_turnover.source === 'inventory_ledger' ? '库存出入库台账' : '暂不可用' }}</b></div>
          </div>
        </div>

        <div id="an-trend" class="an-two-col an-banner-stack">
          <div class="card an-chart-card">
            <div class="card-head">
              <div>
                <div class="card-title">GMV 与退款额趋势</div>
                <div class="card-sub">逐日粒度 · 蓝线 GMV、绿线净 GMV（GMV − 退款额）、红线退款额；缺口与无数据日不连线</div>
              </div>
              <span class="tag">{{ data.range.days }} 天</span>
            </div>
            <div class="card-body" style="padding-top:12px">
              <AsyncState :empty="!hasTrendData" empty-title="该区间暂无可绘制趋势" empty-desc="无成交日期不绘制零值假曲线。可点击上方「近 7 天」或「近 30 天」切换区间。" compact>
                <LineChart
                  :labels="data.trend.map((p) => p.date)"
                  :series="trendSeries"
                  :missing-flags="data.trend.map((p) => p.missing || !p.has_data)"
                  value-kind="money"
                />
              </AsyncState>
            </div>
          </div>

          <div class="card an-compare-card">
            <div class="card-head">
              <div>
                <div class="card-title">环比对比</div>
                <div v-if="data.compare_range" class="card-sub">较上一周期 {{ data.compare_range.start.slice(5) }} 至 {{ data.compare_range.end.slice(5) }}（{{ data.compare_range.days }} 天）</div>
              </div>
            </div>
            <div class="card-body" style="padding:12px 16px">
              <template v-if="data.comparison">
                <div class="an-compare-mini-list">
                  <div v-for="row in compareRows" :key="row.label" class="an-compare-mini-row">
                    <span class="an-compare-name">{{ row.label }}</span>
                    <b class="num">{{ row.cur }}</b>
                    <span class="an-compare-delta num" :class="{ up: row.dir === 'up', down: row.dir === 'down' }">{{ row.rate }}</span>
                  </div>
                </div>
              </template>
              <div v-else class="an-empty-inline">
                当前已选择「不对比」。
                <button type="button" class="btn-link" @click="compareEnabled = true; load()">开启上一周期对比</button>
              </div>
            </div>
          </div>
        </div>

        <details id="an-compare-detail" class="section-fold" data-testid="an-compare-detail">
          <summary>销售与订单明细对比 <span class="hint" style="font-weight:400">上升绿 · 下降红 · 中性灰；比率差以百分点（pt）展示</span></summary>
          <div class="section-fold-body tbl-wrap" style="border:0">
            <table class="tbl an-table">
              <thead><tr><th>指标</th><th class="th-right">本期</th><th class="th-right">上一周期</th><th class="th-right">增减</th><th class="th-right">变化比例</th><th>方向</th></tr></thead>
              <tbody>
                <tr v-for="row in compareRows" :key="`full-${row.label}`">
                  <td class="cell-name">{{ row.label }}</td>
                  <td class="td-right num">{{ row.cur }}</td>
                  <td class="td-right num muted">{{ row.prev }}</td>
                  <td class="td-right num">{{ row.delta }}</td>
                  <td class="td-right num" :class="{ 'an-up': row.dir === 'up', 'an-down': row.dir === 'down' }">{{ row.rate }}</td>
                  <td>
                    <span class="an-dir-text" :class="{ 'an-up': row.dir === 'up', 'an-down': row.dir === 'down' }">
                      <Icon v-if="row.dir === 'up'" name="up" :size="12" />
                      <Icon v-else-if="row.dir === 'down'" name="down" :size="12" />
                      {{ row.dir === 'up' ? '上升' : row.dir === 'down' ? '下降' : row.dir ? '持平' : '—' }}
                    </span>
                  </td>
                </tr>
                <tr v-if="!compareRows.length"><td colspan="6" class="muted" style="text-align:center;padding:24px">未开启环比对比，暂无可展示的上一周期数据</td></tr>
              </tbody>
            </table>
          </div>
        </details>

      </template>
    </AsyncState>

    <div v-if="defsOpen && data" class="modal-mask" data-testid="overview-definitions-modal" @click.self="defsOpen = false">
      <div v-focus-trap="() => (defsOpen = false)" class="dialog" style="width:680px" role="dialog" aria-modal="true" aria-labelledby="overview-defs-title">
        <div class="dialog-head">
          <div>
            <div id="overview-defs-title" class="dialog-title">指标口径说明 <span class="tag" style="font-weight:400">当前口径 {{ data.cal_version }}</span></div>
            <div class="dialog-sub">口径变更只对新数据生效，历史数据不会自动重算。</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="defsOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body an-def-grid">
          <div v-for="def in data.definitions" :key="def.code" class="an-def-item">
            <b>{{ sanitizeAnalyticsCopy(def.name) }}</b>
            <p>{{ sanitizeAnalyticsCopy(def.definition) }}</p>
          </div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" @click="defsOpen = false">关闭</button>
        </div>
      </div>
    </div>

    <ExportCreateModal
      :open="exportOpen"
      initial-data-scope="overview"
      :initial-start="start"
      :initial-end="end"
      :scope-label="data?.scope_label || '按角色授权'"
      @close="exportOpen = false"
      @created="onExportCreated"
    />
  </section>
</template>
