<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import AnalyticsSubNav from '../components/analytics/AnalyticsSubNav.vue';
import DateRangeFilter from '../components/analytics/DateRangeFilter.vue';
import FreshnessBanners from '../components/analytics/FreshnessBanners.vue';
import AsyncState from '../components/analytics/AsyncState.vue';
import ExportCreateModal from '../components/analytics/ExportCreateModal.vue';
import {
  analyticsApi,
  type CategoryItem,
  type CategoryListResponse,
  type GoodsItem,
  type GoodsListResponse,
  type AnalyticsSort,
  type SortOrder,
} from '../api/analytics';
import { ApiClientError } from '../api/client';
import type { CategoryAdminItem } from '../api/types';
import { navigate } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import {
  formatBps,
  formatInt,
  formatYuan,
  isPositiveId,
  presetRange,
  readHashQuery,
  replaceHashQuery,
  type RangePreset,
} from '../utils/analytics';
import { categoryNameMap, expandCategoryIds, loadAllCategories } from '../utils/analytics-categories';

type TabKind = 'goods' | 'category';
const q = readHashQuery();
const initialPreset = (['today', 'yesterday', '7d', '30d'].includes(q.preset) ? q.preset : '7d') as Exclude<RangePreset, 'custom'>;
const defaultRange = presetRange(initialPreset);
const tab = ref<TabKind>(q.tab === 'category' ? 'category' : 'goods');
const start = ref(q.start || defaultRange.start);
const end = ref(q.end || defaultRange.end);
const preset = ref<RangePreset>(q.start ? 'custom' : initialPreset);
const sort = ref<AnalyticsSort>((['sales_amount', 'sales_qty', 'refund_rate'].includes(q.sort || '') ? q.sort : 'sales_amount') as AnalyticsSort);
const order = ref<SortOrder>(q.order === 'asc' ? 'asc' : 'desc');
const page = ref(Math.max(1, Number(q.page) || 1));
const pageSize = ref([10, 20, 50].includes(Number(q.page_size)) ? Number(q.page_size) : 20);
const categoryId = ref<number | undefined>(isPositiveId(q.category_id));
const catLevel = ref(q.level === '2' ? 2 : 1);
const catParentId = ref<number | undefined>(isPositiveId(q.parent_id));
const keywordInput = ref(q.keyword || '');
const keyword = ref(q.keyword || '');
const requestedScope = ref(q.scope || '');

const allCategories = ref<CategoryAdminItem[]>([]);
const catMap = computed(() => categoryNameMap(allCategories.value));
const goodsData = ref<GoodsListResponse | null>(null);
const categoryData = ref<CategoryListResponse | null>(null);
const loading = ref(true);
const error = ref('');
const errorCode = ref('');
const errorStatus = ref(0);
const exportOpen = ref(false);
let seq = 0;

const allowedExpanded = computed(() => {
  const scopeIds = currentScopeIds.value;
  if (!currentScopeLocked.value || !scopeIds.length) return null;
  return expandCategoryIds(scopeIds, allCategories.value);
});

const currentScopeLocked = computed(() => (tab.value === 'goods' ? goodsData.value?.scope_locked : categoryData.value?.scope_locked) || false);
const currentScopeIds = computed(() => (tab.value === 'goods' ? goodsData.value?.scope_category_ids : categoryData.value?.scope_category_ids) || []);
const currentScopeLabel = computed(() => (tab.value === 'goods' ? goodsData.value?.scope_label : categoryData.value?.scope_label) || '按角色授权');

const drillCategoryName = computed(() => {
  if (!categoryId.value) return '';
  return catMap.value[categoryId.value] || goodsData.value?.items.find((i) => i.category_id === categoryId.value)?.category_name || `分类 #${categoryId.value}`;
});

const freshness = computed(() => (tab.value === 'goods' ? goodsData.value?.freshness : categoryData.value?.freshness) || null);
const degraded = computed(() => (tab.value === 'goods' ? goodsData.value?.degraded : categoryData.value?.degraded) || false);
const degradationTip = computed(() => (tab.value === 'goods' ? goodsData.value?.degradation_tip : categoryData.value?.degradation_tip) || null);
const noteText = computed(() => (tab.value === 'goods' ? goodsData.value?.note : categoryData.value?.note) || '');
const total = computed(() => (tab.value === 'goods' ? goodsData.value?.total : categoryData.value?.total) || 0);
const hasMore = computed(() => (tab.value === 'goods' ? goodsData.value?.has_more : categoryData.value?.has_more) || false);
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / pageSize.value)));
const isEmpty = computed(() => (tab.value === 'goods' ? goodsData.value?.empty : categoryData.value?.empty) || false);

function syncUrl() {
  replaceHashQuery('/admin/analytics/goods', {
    tab: tab.value === 'category' ? 'category' : undefined,
    level: tab.value === 'category' && catLevel.value === 2 ? 2 : undefined,
    parent_id: tab.value === 'category' && catLevel.value === 2 ? catParentId.value : undefined,
    preset: preset.value,
    start: start.value,
    end: end.value,
    category_id: categoryId.value,
    keyword: keyword.value || undefined,
    sort: sort.value,
    order: order.value,
    page: page.value > 1 ? page.value : undefined,
    page_size: pageSize.value !== 20 ? pageSize.value : undefined,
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
  const common = {
    start: start.value,
    end: end.value,
    sort: sort.value,
    order: order.value,
    page: page.value,
    page_size: pageSize.value,
    keyword: keyword.value || undefined,
    scope: requestedScope.value || undefined,
  };
  try {
    if (tab.value === 'goods') {
      const res = await analyticsApi.goods({ ...common, category_id: categoryId.value });
      if (current !== seq) return;
      goodsData.value = res;
      categoryData.value = null;
      start.value = res.range.start;
      end.value = res.range.end;
    } else {
      const res = await analyticsApi.category({
        ...common,
        level: catLevel.value,
        parent_id: catLevel.value === 2 ? catParentId.value : undefined,
      });
      if (current !== seq) return;
      categoryData.value = res;
      goodsData.value = null;
      start.value = res.range.start;
      end.value = res.range.end;
    }
    syncUrl();
  } catch (err) {
    if (current !== seq) return;
    if (err instanceof ApiClientError) {
      error.value = err.message;
      errorCode.value = err.code;
      errorStatus.value = err.status;
    } else {
      error.value = '加载商品与分类分析失败';
      errorCode.value = 'UNKNOWN_ERROR';
    }
  } finally {
    if (current === seq) loading.value = false;
  }
}

function switchTab(next: TabKind) {
  if (tab.value === next) return;
  tab.value = next;
  categoryId.value = undefined;
  catLevel.value = 1;
  catParentId.value = undefined;
  page.value = 1;
  load();
}

function setCategoryLevel(level: number, parentId?: number) {
  catLevel.value = level;
  catParentId.value = level === 2 ? parentId : undefined;
  page.value = 1;
  load();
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

function onCategoryFilterChange(value: string) {
  categoryId.value = value ? Number(value) : undefined;
  page.value = 1;
  if (value) tab.value = 'goods';
  load();
}

function applyKeyword() {
  keyword.value = keywordInput.value.trim();
  page.value = 1;
  load();
}

function setSort(field: AnalyticsSort) {
  if (sort.value === field) order.value = order.value === 'desc' ? 'asc' : 'desc';
  else {
    sort.value = field;
    order.value = 'desc';
  }
  page.value = 1;
  load();
}

function goPage(next: number) {
  if (next < 1 || next > totalPages.value || next === page.value) return;
  page.value = next;
  load();
}

function onCategoryRow(item: CategoryItem) {
  if (item.level === 1 && item.scope_limited) {
    setCategoryLevel(2, item.category_id);
    return;
  }
  drill(item);
}

function drill(item: CategoryItem) {
  tab.value = 'goods';
  categoryId.value = item.category_id;
  page.value = 1;
  keyword.value = '';
  keywordInput.value = '';
  load();
}

function backToCategory() {
  tab.value = 'category';
  categoryId.value = undefined;
  page.value = 1;
  load();
}

function clearDrill() {
  categoryId.value = undefined;
  page.value = 1;
  load();
}

function onExportCreated() {
  showToast('导出任务已创建，已进入导出中心');
  navigate('/admin/analytics/exports');
}

onMounted(async () => {
  load();
  try {
    allCategories.value = await loadAllCategories();
  } catch {
    // 分类名称映射失败不阻断真实分析接口数据展示
  }
});
</script>

<template>
  <section class="page an-page" data-testid="analytics-goods-page">
    <AnalyticsSubNav current="goods" />

    <div class="page-head">
      <div>
        <h1 class="page-title">商品与分类分析</h1>
        <p class="page-sub">销量、销售额、退款额、维度退款率与下单转化；分类行可下钻到该分类商品，指标可与 03 订单明细对账。</p>
      </div>
      <div class="page-actions">
        <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="goods-refresh" @click="load"><Icon name="refresh" :size="14" />刷新</button>
        <button
          type="button"
          class="btn btn-primary"
          :disabled="!session.canAnalyticsExport"
          :title="session.canAnalyticsExport ? '按当前筛选条件导出' : '缺少 analytics:export 权限'"
          data-testid="goods-export-btn"
          @click="exportOpen = true"
        >
导出
</button>
      </div>
    </div>

    <div class="an-toolbar-row an-banner-stack">
      <div class="an-seg an-subtabs" role="tablist" aria-label="商品或分类视图">
        <button type="button" role="tab" :aria-selected="tab === 'goods'" :class="{ 'is-active': tab === 'goods' }" data-testid="goods-tab-goods" @click="switchTab('goods')">商品</button>
        <button type="button" role="tab" :aria-selected="tab === 'category'" :class="{ 'is-active': tab === 'category' }" data-testid="goods-tab-category" @click="switchTab('category')">分类</button>
      </div>

      <div class="an-filter-inline">
        <label for="goods-category-select">分类筛选</label>
        <select
          id="goods-category-select"
          class="select"
          style="width:220px"
          :value="categoryId || ''"
          :disabled="tab === 'category'"
          :title="tab === 'category' ? '分类汇总页请直接点击分类行下钻' : '按分类筛选商品'"
          data-testid="goods-category-select"
          @change="onCategoryFilterChange(($event.target as HTMLSelectElement).value)"
        >
          <option value="">{{ currentScopeLocked ? '全部授权分类' : '全部分类' }}</option>
          <option
            v-for="c in allCategories"
            :key="c.id"
            :value="String(c.id)"
            :disabled="allowedExpanded ? !allowedExpanded.has(c.id) : false"
          >
            {{ c.level === 2 ? '- ' : '' }}{{ c.name }}{{ allowedExpanded && !allowedExpanded.has(c.id) ? '（未授权）' : '' }}
          </option>
        </select>
        <input v-model="keywordInput" class="input" style="width:200px" placeholder="搜索商品名 / SPU" data-testid="goods-keyword" @keyup.enter="applyKeyword" />
        <button type="button" class="btn btn-secondary btn-sm" data-testid="goods-search" @click="applyKeyword">查询</button>
      </div>
    </div>

    <div v-if="tab === 'category' && catLevel === 2" class="an-breadcrumb-bar" data-testid="category-level2-breadcrumb">
      <button type="button" class="btn-link" data-testid="category-parent-back" @click="setCategoryLevel(1)"><Icon name="back" :size="13" />返回一级分类</button>
      <template v-if="catParentId">
        <span class="muted">/</span>
        <b>{{ catMap[catParentId] || `分类 #${catParentId}` }}</b>
      </template>
      <span class="chip chip-blue">二级分类列表</span>
    </div>

    <div v-if="categoryId && tab === 'goods'" class="an-breadcrumb-bar" data-testid="goods-drill-breadcrumb">
      <button type="button" class="btn-link" data-testid="goods-back-category" @click="backToCategory"><Icon name="back" :size="13" />商品与分类</button>
      <span class="muted">/</span>
      <b>{{ drillCategoryName }}</b>
      <span class="chip chip-blue">已按分类下钻 · 仅展示该分类商品</span>
      <button type="button" class="btn-link" style="margin-left:auto" data-testid="goods-clear-drill" @click="clearDrill">查看全部商品</button>
    </div>

    <DateRangeFilter
      :start="start"
      :end="end"
      :preset="preset"
      :show-compare="false"
      :scope-label="currentScopeLabel"
      :scope-locked="currentScopeLocked"
      :scope-category-count="currentScopeIds.length"
      :loading="loading"
      @apply="onApply"
    />

    <div class="an-banner-stack">
      <FreshnessBanners
        :freshness="freshness"
        :degraded="degraded"
        :degradation-tip="degradationTip"
        :scope-label="currentScopeLabel"
        :scope-locked="currentScopeLocked"
        :scope-category-ids="currentScopeIds"
        :category-name-map="catMap"
        @narrow="narrowTo7d"
      />
    </div>

    <div class="card an-banner-stack">
      <div class="card-head an-table-toolbar">
        <div class="an-sort-group">
          <span class="muted" style="font-size:12px">排序：</span>
          <button type="button" class="an-sort-btn" :class="{ 'is-active': sort === 'sales_amount' }" :data-testid="`sort-sales_amount`" @click="setSort('sales_amount')">
            按销售额 <Icon v-if="sort === 'sales_amount'" :name="order === 'desc' ? 'down' : 'up'" :size="12" />
          </button>
          <button type="button" class="an-sort-btn" :class="{ 'is-active': sort === 'sales_qty' }" :data-testid="`sort-sales_qty`" @click="setSort('sales_qty')">
            按销量 <Icon v-if="sort === 'sales_qty'" :name="order === 'desc' ? 'down' : 'up'" :size="12" />
          </button>
          <button type="button" class="an-sort-btn" :class="{ 'is-active': sort === 'refund_rate' }" :data-testid="`sort-refund_rate`" @click="setSort('refund_rate')">
            按退款率 <Icon v-if="sort === 'refund_rate'" :name="order === 'desc' ? 'down' : 'up'" :size="12" />
          </button>
          <span class="tag">{{ order === 'desc' ? '降序' : '升序' }}</span>
        </div>
        <div v-if="tab === 'category'" class="an-filter-inline">
          <div class="an-seg">
            <button type="button" :class="{ 'is-active': catLevel === 1 }" data-testid="category-level-1" @click="setCategoryLevel(1)">一级分类</button>
            <button type="button" :class="{ 'is-active': catLevel === 2 }" data-testid="category-level-2" @click="setCategoryLevel(2)">二级分类</button>
          </div>
          <span class="hint">点击分类行下钻商品；部分授权分类先进入授权子分类</span>
        </div>
      </div>

      <div v-if="error && (goodsData || categoryData)" class="an-banner an-banner-danger" role="alert" style="margin:12px 20px 0">
        <Icon name="alert" :size="15" />
        <div style="flex:1">刷新失败，已保留上次列表：{{ error }}<template v-if="errorCode">（{{ errorCode }}）</template></div>
        <button type="button" class="btn btn-sm btn-secondary" @click="load">重试</button>
      </div>

      <AsyncState
        :loading="loading && !(goodsData || categoryData)"
        :error="error && !(goodsData || categoryData) ? error : ''"
        :error-code="errorCode"
        :error-status="errorStatus"
        :empty="isEmpty"
        :empty-title="categoryId && tab === 'goods' ? `「${drillCategoryName}」在该区间暂无商品成交数据` : tab === 'goods' ? '该区间暂无商品分析数据' : '暂无分类汇总数据'"
        empty-desc="无成交商品的指标不以 0 冒充；可调整时间区间、排序或分类筛选条件。"
        @retry="load"
      >
        <template #empty-action>
          <button type="button" class="btn btn-secondary btn-sm" @click="narrowTo7d">查看近 7 天</button>
        </template>

        <div class="tbl-wrap">
          <table v-if="tab === 'goods'" class="tbl an-table" data-testid="goods-table">
            <thead>
              <tr>
                <th style="width:28%">商品</th>
                <th class="th-right">销量</th>
                <th class="th-right">销售额</th>
                <th class="th-right">退款额</th>
                <th class="th-right">维度退款率</th>
                <th class="th-right">下单转化</th>
                <th>口径 / 版本</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="item in (goodsData?.items as GoodsItem[] || [])" :key="item.goods_id" :data-testid="`goods-row-${item.goods_id}`">
                <td>
                  <div class="cell-name" :title="item.name">{{ item.name }}</div>
                  <div class="an-cell-sub">{{ item.spu_code || `SPU-${item.goods_id}` }} · {{ item.category_name || '未分类' }}</div>
                </td>
                <td class="td-right num">{{ formatInt(item.sales_qty, !item.has_data) }}</td>
                <td class="td-right num">{{ formatYuan(item.sales_amount, !item.has_data) }}</td>
                <td class="td-right num">{{ formatYuan(item.refund_amount, !item.has_data) }}</td>
                <td class="td-right num" :data-testid="`goods-refund-rate-${item.goods_id}`">{{ item.has_data ? formatBps(item.refund_rate_bps) : '—' }}</td>
                <td class="td-right">
                  <div class="num">{{ item.has_data ? formatBps(item.conversion_rate_bps) : '—' }}</div>
                  <div class="an-cell-sub num">支付 {{ item.has_data ? item.paid_orders : '—' }} / 下单 {{ item.has_data ? item.order_users : '—' }}</div>
                </td>
                <td>
                  <div class="an-tag-row">
                    <span v-if="item.archived" class="chip chip-gray">归档</span>
                    <span v-for="v in item.cal_versions" :key="v" class="tag">口径 {{ v }}</span>
                    <span v-if="!item.has_data" class="chip chip-gray">无数据</span>
                  </div>
                </td>
              </tr>
            </tbody>
          </table>

          <table v-else class="tbl an-table" data-testid="category-table">
            <thead>
              <tr>
                <th style="width:28%">分类</th>
                <th class="th-right">销量</th>
                <th class="th-right">销售额</th>
                <th class="th-right">退款额</th>
                <th class="th-right">维度退款率</th>
                <th class="th-right">下单转化</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="item in (categoryData?.items as CategoryItem[] || [])"
                :key="item.category_id"
                class="an-click-row"
                :data-testid="`category-row-${item.category_id}`"
                @click="onCategoryRow(item)"
              >
                <td>
                  <div class="cell-name">{{ item.name }} <span v-if="item.scope_limited" class="chip chip-amber" style="margin-left:4px">部分授权</span></div>
                  <div class="an-cell-sub">{{ item.sub_category_count }} 个子分类 · {{ item.goods_count }} 个商品 · {{ item.level === 1 ? '一级汇总子树不重复' : '二级分类汇总' }}</div>
                </td>
                <td class="td-right num">{{ formatInt(item.sales_qty, !item.has_data) }}</td>
                <td class="td-right num">{{ formatYuan(item.sales_amount, !item.has_data) }}</td>
                <td class="td-right num">{{ formatYuan(item.refund_amount, !item.has_data) }}</td>
                <td class="td-right num">{{ item.has_data ? formatBps(item.refund_rate_bps) : '—' }}</td>
                <td class="td-right num">{{ item.has_data ? formatBps(item.conversion_rate_bps) : '—' }}</td>
                <td @click.stop>
                  <button type="button" class="btn-link" :data-testid="`category-drill-${item.category_id}`" @click="onCategoryRow(item)">{{ item.level === 1 && item.scope_limited ? '查看授权子分类' : '下钻商品' }}</button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>

        <div class="pager">
          <span>共 {{ formatInt(total) }} 个{{ tab === 'goods' ? '商品' : '分类' }} · 第 {{ page }} / {{ totalPages }} 页</span>
          <div class="an-pager-controls">
            <select v-model.number="pageSize" class="select an-page-size" aria-label="每页条数" @change="page = 1; load()">
              <option :value="10">10 条/页</option>
              <option :value="20">20 条/页</option>
              <option :value="50">50 条/页</option>
            </select>
            <button type="button" class="btn btn-secondary btn-sm" :disabled="page <= 1 || loading" data-testid="page-prev" @click="goPage(page - 1)">上一页</button>
            <button type="button" class="btn btn-secondary btn-sm" :disabled="!hasMore && page >= totalPages || loading" data-testid="page-next" @click="goPage(page + 1)">下一页</button>
          </div>
        </div>
      </AsyncState>

      <div class="an-card-footnote">
        <p style="margin:0 0 6px">{{ noteText }}</p>
        <p style="margin:0">口径说明（ANL-BR-CAL-11）：商品 / 分类退款率 = 维度退款额 ÷ 维度销售额；整体退款率另按退款额 ÷ GMV 计算，二者不可混用。下单转化 = 支付订单数 ÷ 下单用户数。与 03 明细对账差异 &gt;0.5% 触发告警。</p>
      </div>
    </div>

    <ExportCreateModal
      :open="exportOpen"
      :initial-data-scope="tab === 'goods' ? 'goods' : 'category'"
      :initial-start="start"
      :initial-end="end"
      :category-id="categoryId"
      :keyword="keyword"
      :sort="sort"
      :order="order"
      :scope-label="currentScopeLabel"
      :category-options="allCategories"
      @close="exportOpen = false"
      @created="onExportCreated"
    />
  </section>
</template>
