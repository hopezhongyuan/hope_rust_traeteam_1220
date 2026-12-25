<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import {
  checkRange,
  presetRange,
  rangeDays,
  shanghaiToday,
  type RangeInputError,
  type RangePreset,
} from '../../utils/analytics';

const props = withDefaults(defineProps<{
  start: string;
  end: string;
  preset?: RangePreset;
  compare?: boolean;
  showCompare?: boolean;
  scopeLabel?: string;
  scopeLocked?: boolean;
  scopeCategoryCount?: number;
  loading?: boolean;
}>(), {
  preset: 'today',
  compare: true,
  showCompare: true,
  scopeLabel: '全部',
  scopeLocked: false,
  scopeCategoryCount: 0,
  loading: false,
});

const emit = defineEmits<{
  apply: [value: { start: string; end: string; preset: RangePreset; compare: boolean }];
}>();

const localStart = ref(props.start);
const localEnd = ref(props.end);
const localPreset = ref<RangePreset>(props.preset);
const localCompare = ref(props.compare);
const localError = ref<RangeInputError | null>(null);
const overLimitHint = ref<string>('');

watch(
  () => [props.start, props.end, props.preset, props.compare] as const,
  ([s, e, p, c]) => {
    localStart.value = s;
    localEnd.value = e;
    localPreset.value = p;
    localCompare.value = c;
  },
);

const days = computed(() => rangeDays(localStart.value, localEnd.value));

function applyRange(start: string, end: string, preset: RangePreset) {
  localError.value = null;
  overLimitHint.value = '';
  const check = checkRange(start, end);
  if (check.localError) {
    localError.value = check.localError;
    return;
  }
  localStart.value = start;
  localEnd.value = end;
  localPreset.value = preset;
  if (check.overLimit) overLimitHint.value = check.overLimit.message;
  emit('apply', { start, end, preset, compare: localCompare.value });
}

function choosePreset(preset: Exclude<RangePreset, 'custom'>) {
  const today = shanghaiToday();
  const r = presetRange(preset, today);
  applyRange(r.start, r.end, preset);
}

function onManualInput() {
  localPreset.value = 'custom';
  localError.value = null;
  overLimitHint.value = '';
}

function onSubmit() {
  applyRange(localStart.value, localEnd.value, localPreset.value === 'custom' ? 'custom' : localPreset.value);
}
</script>

<template>
  <section class="card an-filter-card" data-testid="analytics-range-filter">
    <div class="an-filter-main">
      <div class="an-seg" role="group" aria-label="时间范围快捷选项">
        <button type="button" :class="{ 'is-active': localPreset === 'today' }" data-testid="range-today" @click="choosePreset('today')">今日</button>
        <button type="button" :class="{ 'is-active': localPreset === 'yesterday' }" data-testid="range-yesterday" @click="choosePreset('yesterday')">昨日</button>
        <button type="button" :class="{ 'is-active': localPreset === '7d' }" data-testid="range-7d" @click="choosePreset('7d')">近 7 天</button>
        <button type="button" :class="{ 'is-active': localPreset === '30d' }" data-testid="range-30d" @click="choosePreset('30d')">近 30 天</button>
        <button type="button" :class="{ 'is-active': localPreset === 'custom' }" data-testid="range-custom-preset" @click="localPreset = 'custom'">自定义</button>
      </div>

      <div class="an-date-range">
        <input
          v-model="localStart"
          type="date"
          class="input an-date-input"
          :class="{ 'is-error': localError?.code === 'RANGE_INVALID' }"
          aria-label="开始日期"
          data-testid="range-start"
          @change="onManualInput"
          @input="onManualInput"
        />
        <span class="muted">至</span>
        <input
          v-model="localEnd"
          type="date"
          class="input an-date-input"
          :class="{ 'is-error': localError?.code === 'RANGE_INVALID' }"
          aria-label="结束日期"
          data-testid="range-end"
          @change="onManualInput"
          @input="onManualInput"
        />
      </div>

      <div v-if="showCompare" class="an-compare-select">
        <select v-model="localCompare" class="select" aria-label="环比对比方式" data-testid="range-compare" @change="onSubmit">
          <option :value="true">对比上一同长周期</option>
          <option :value="false">不对比</option>
        </select>
      </div>

      <button type="button" class="btn btn-primary btn-sm an-apply-btn" :disabled="loading" data-testid="range-apply" @click="onSubmit">
        应用筛选
      </button>
    </div>

    <div class="an-filter-meta">
      <div class="an-filter-meta-left">
        <span class="num">区间：{{ localStart || '—' }} 至 {{ localEnd || '—' }}<template v-if="days > 0">（{{ days }} 天）</template></span>
        <span class="sep-dot">·</span>
        <span>时区 Asia/Shanghai</span>
        <span v-if="overLimitHint" class="an-warn-text" data-testid="range-overlimit-hint">{{ overLimitHint }}</span>
      </div>
      <div class="an-filter-meta-right">
        <span class="chip" :class="scopeLocked ? 'chip-amber' : 'chip-blue'" data-testid="scope-badge">
          数据范围：{{ scopeLabel }}<template v-if="scopeCategoryCount">（{{ scopeCategoryCount }} 个分类）</template>
        </span>
        <span v-if="scopeLocked" class="an-lock-note">角色范围已锁定，非授权范围筛选已禁用</span>
      </div>
    </div>

    <div v-if="localError" class="an-inline-error" role="alert" data-testid="range-error">
      <b>{{ localError.code }}</b> · {{ localError.message }}；未发起查询请求。
    </div>
  </section>
</template>
