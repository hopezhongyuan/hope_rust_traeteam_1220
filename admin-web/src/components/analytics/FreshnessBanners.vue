<script setup lang="ts">
import { computed } from 'vue';
import Icon from '../Icon.vue';
import type { FreshnessView, ReconciliationView } from '../../api/analytics';
import { formatBps, formatTimeLabel } from '../../utils/analytics';

const props = defineProps<{
  freshness?: FreshnessView | null;
  degraded?: boolean;
  degradationTip?: string | null;
  reconciliation?: ReconciliationView | null;
  scopeLabel?: string;
  scopeLocked?: boolean;
  scopeCategoryIds?: number[];
  categoryNameMap?: Record<number, string>;
}>();

const emit = defineEmits<{
  narrow: [];
}>();

const updatedLabel = computed(() => {
  if (!props.freshness) return '—';
  return props.freshness.data_updated_to_label || formatTimeLabel(props.freshness.data_updated_to);
});

const cacheLabel = computed(() => {
  const f = props.freshness;
  if (!f) return '';
  if (f.cache_mode === 'scoped_live') return '授权范围逐日实时聚合';
  if (f.cache_mode === 'live_cache' || f.status === 'today_cache') {
    return f.cache.hit ? `5 分钟缓存命中 · TTL ${f.cache.ttl_seconds}s` : `当日实时聚合 · 5 分钟缓存`;
  }
  if (f.batch_no) return `已汇总 · 批次 ${f.batch_no}`;
  return '按日汇总';
});

const versionText = computed(() => {
  if (!props.freshness) return '';
  const versions = props.freshness.cal_versions?.length ? props.freshness.cal_versions : [props.freshness.cal_version];
  return versions.map((v) => `口径 ${v}`).join(' / ');
});

const scopeCategoryText = computed(() => {
  const ids = props.scopeCategoryIds || [];
  if (!ids.length) return '';
  const names = ids.slice(0, 8).map((id) => props.categoryNameMap?.[id] || `分类 #${id}`);
  return names.join('、') + (ids.length > 8 ? ` 等 ${ids.length} 个` : '');
});

const reconAlerted = computed(() => Boolean(props.freshness?.reconciliation_alerted || props.reconciliation?.alerted));
const reconMessage = computed(() => props.reconciliation?.message || props.freshness?.reconciliation_message || '汇总数据与业务明细对账差异超过 0.5% 阈值，请核对口径与跑批状态。');
const reconDiffText = computed(() => {
  const r = props.reconciliation;
  if (!r) return '';
  return `最大差异 ${formatBps(r.max_diff_bps)}（阈值 ${formatBps(r.threshold_bps)}）`;
});
</script>

<template>
  <div class="an-freshness-block">
    <div v-if="freshness" class="an-fresh-bar" data-testid="an-fresh-bar">
      <div class="an-fresh-left">
        <span class="an-fresh-dot" :class="{ 'is-delayed': freshness.delayed, 'is-cache': !freshness.delayed }"></span>
        <span>数据更新至 <b class="num" data-testid="an-updated-label">{{ updatedLabel }}</b></span>
        <span class="chip" :class="freshness.delayed ? 'chip-amber' : 'chip-green'" data-testid="an-status-label">{{ freshness.status_label }}</span>
        <span class="an-fresh-sub">{{ cacheLabel }}</span>
      </div>
      <div class="an-fresh-right">
        <span class="tag" data-testid="an-cal-version">{{ versionText }}</span>
        <span v-if="freshness.legacy_cal_version" class="chip chip-amber" data-testid="an-legacy-cal">含历史旧口径 · 不自动重算</span>
      </div>
    </div>

    <div v-if="scopeLocked" class="an-banner an-banner-info" data-testid="an-scope-lock-bar">
      <Icon name="lock" :size="15" />
      <div>
        <b>当前数据范围：{{ scopeLabel || freshness?.status_label || '指定范围' }}（角色固定）</b>
        <div class="an-banner-sub">
          {{ scopeCategoryText ? `仅展示授权分类：${scopeCategoryText}。` : '仅统计与当前操作人发货或操作记录归属的订单。' }}
          非授权数据范围筛选已禁用，服务端逐接口校验；尝试越权范围将返回 403 且不返回部分数据。
        </div>
      </div>
    </div>

    <div v-if="freshness?.delayed" class="an-banner an-banner-warn" role="alert" data-testid="an-delay-banner">
      <Icon name="alert" :size="15" />
      <div>
        <b>数据延迟 · {{ freshness.delay_message || '保留上一版汇总数据' }}</b>
        <div class="an-banner-sub">
          跑批状态保留旧值展示，自动重试上限 3 次<template v-if="freshness.retry_count">（当前记录 {{ freshness.retry_count }} 次）</template>，失败已触发告警。
        </div>
      </div>
    </div>

    <div v-if="freshness?.partial_missing" class="an-banner an-banner-gray" role="status" data-testid="an-missing-banner">
      <Icon name="info" :size="15" />
      <div>
        <b>部分数据缺失</b>
        <div class="an-banner-sub">
          {{ freshness.missing_notice || `区间内缺失 ${freshness.missing_dates.length} 天汇总数据` }}
          <span class="an-missing-dates">缺失日期：{{ freshness.missing_dates.join('、') }}。其余日期正常展示，不以 0 补齐缺口。</span>
        </div>
      </div>
    </div>

    <div v-if="freshness?.archived" class="an-banner an-banner-gray" data-testid="an-archive-banner">
      <Icon name="box" :size="15" />
      <div>
        <b>归档数据标注</b>
        <div class="an-banner-sub">
          本区间包含 {{ freshness.archived_dates.length }} 个已归档自然日（{{ freshness.archived_dates[0] }}<template v-if="freshness.archived_dates.length > 1"> 至 {{ freshness.archived_dates[freshness.archived_dates.length - 1] }}</template>）。
          日汇总保留 3 年，到期归档后仍可查询并标注归档；文件保留 7 天。
        </div>
      </div>
    </div>

    <div v-if="degraded" class="an-banner an-banner-warn" role="alert" data-testid="an-degraded-banner">
      <Icon name="clock" :size="15" />
      <div style="flex:1">
        <b>查询已降级为简化结果</b>
        <div class="an-banner-sub">{{ degradationTip || '查询耗时超过服务端阈值，已返回简化数据；建议收窄时间范围后重新查询。' }}</div>
      </div>
      <button type="button" class="btn btn-sm btn-secondary" data-testid="an-degraded-narrow" @click="emit('narrow')">收窄至近 7 天</button>
    </div>

    <div v-if="reconAlerted" class="an-banner an-banner-danger" role="alert" data-testid="an-recon-banner">
      <Icon name="alert" :size="15" />
      <div>
        <b>对账差异告警 · 汇总与明细差异超过 0.5%</b>
        <div class="an-banner-sub">{{ reconMessage }} <span v-if="reconDiffText" class="num">{{ reconDiffText }}。</span></div>
      </div>
    </div>
  </div>
</template>
