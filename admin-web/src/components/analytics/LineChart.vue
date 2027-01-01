<script setup lang="ts">
import { computed, ref } from 'vue';

interface SeriesDef {
  key: string;
  name: string;
  color: string;
  values: (number | null)[];
}

const props = withDefaults(defineProps<{
  labels: string[];
  series: SeriesDef[];
  valueKind?: 'money' | 'number';
  missingFlags?: boolean[];
  unitLabel?: string;
}>(), {
  valueKind: 'money',
  missingFlags: undefined,
  unitLabel: '',
});

const W = 1040;
const H = 268;
const padLeft = 76;
const padRight = 22;
const padTop = 20;
const padBottom = 38;
const plotW = W - padLeft - padRight;
const plotH = H - padTop - padBottom;

const hidden = ref<string[]>([]);

function toggleSeries(key: string) {
  hidden.value = hidden.value.includes(key) ? hidden.value.filter((k) => k !== key) : [...hidden.value, key];
}

const visibleSeries = computed(() => props.series.filter((s) => !hidden.value.includes(s.key)));

const maxValue = computed(() => {
  let max = 0;
  for (const s of visibleSeries.value) {
    for (const v of s.values) if (v !== null && Number.isFinite(v) && v > max) max = v;
  }
  return max > 0 ? max : 1;
});

const ticks = computed(() => [0, 0.25, 0.5, 0.75, 1].map((r) => ({
  ratio: r,
  y: padTop + plotH - r * plotH,
  value: maxValue.value * r,
})));

function formatTick(v: number): string {
  if (props.valueKind === 'money') {
    const yuan = v / 100;
    if (yuan >= 10_000) return `${(yuan / 10_000).toFixed(yuan >= 100_000 ? 0 : 1)}万`;
    return `${Math.round(yuan).toLocaleString('zh-CN')}`;
  }
  return v >= 10_000 ? `${(v / 10_000).toFixed(1)}万` : String(Math.round(v).toLocaleString('zh-CN'));
}

function xAt(i: number): number {
  if (props.labels.length <= 1) return padLeft + plotW / 2;
  return padLeft + (i / (props.labels.length - 1)) * plotW;
}

function yAt(v: number): number {
  return padTop + plotH - (v / maxValue.value) * plotH;
}

function segments(values: (number | null)[]): { d: string; pts: { x: number; y: number; index: number; value: number }[] } {
  let d = '';
  const pts: { x: number; y: number; index: number; value: number }[] = [];
  let open = false;
  values.forEach((v, i) => {
    if (v === null || !Number.isFinite(v)) {
      open = false;
      return;
    }
    const x = xAt(i);
    const y = yAt(v);
    d += `${open ? 'L' : 'M'}${x.toFixed(1)},${y.toFixed(1)} `;
    open = true;
    pts.push({ x, y, index: i, value: v });
  });
  return { d, pts };
}

const renderedSeries = computed(() => visibleSeries.value.map((s) => ({ ...s, ...segments(s.values) })));

const labelIndices = computed(() => {
  const n = props.labels.length;
  if (!n) return [];
  const maxTicks = 10;
  const step = Math.max(1, Math.ceil(n / maxTicks));
  const out: number[] = [];
  for (let i = 0; i < n; i += step) out.push(i);
  if (out[out.length - 1] !== n - 1) out.push(n - 1);
  return out;
});

function shortDate(d: string): string {
  return d.length >= 10 ? d.slice(5) : d;
}

function pointTip(s: SeriesDef, index: number, value: number): string {
  const date = props.labels[index] || '';
  const missing = props.missingFlags?.[index] ? '（数据缺失）' : '';
  const text = props.valueKind === 'money' ? `¥${(value / 100).toLocaleString('zh-CN', { minimumFractionDigits: 2 })}` : String(value);
  return `${date} ${s.name}：${text}${missing}`;
}
</script>

<template>
  <div class="an-chart">
    <div class="an-chart-head">
      <div class="an-legend">
        <button
          v-for="s in series"
          :key="s.key"
          type="button"
          class="an-legend-btn"
          :class="{ 'is-muted': hidden.includes(s.key) }"
          :data-testid="`legend-${s.key}`"
          @click="toggleSeries(s.key)"
        >
          <span class="an-legend-dot" :style="{ background: s.color }"></span>{{ s.name }}
        </button>
      </div>
      <span class="an-chart-unit">{{ unitLabel || (valueKind === 'money' ? '单位：万元 / 元（按轴刻度）' : '单位：人 / 笔') }}</span>
    </div>

    <svg :viewBox="`0 0 ${W} ${H}`" class="an-svg-chart" role="img" aria-label="趋势折线图" style="font-size: 12px" data-testid="an-line-chart">
      <line
        v-for="t in ticks"
        :key="t.ratio"
        :x1="padLeft"
        :x2="W - padRight"
        :y1="t.y"
        :y2="t.y"
        stroke="#ebebf0"
        stroke-width="1"
      />
      <text
        v-for="t in ticks"
        :key="`label-${t.ratio}`"
        :x="padLeft - 10"
        :y="t.y + 4"
        text-anchor="end"
        fill="#6e6e73"
        font-size="11"
      >{{ formatTick(t.value) }}</text>

      <g v-for="s in renderedSeries" :key="s.key">
        <path :d="s.d" fill="none" :stroke="s.color" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" />
        <circle v-for="p in s.pts" :key="p.index" :cx="p.x" :cy="p.y" r="3" :fill="s.color" stroke="#fff" stroke-width="1.5">
          <title>{{ pointTip(s, p.index, p.value) }}</title>
        </circle>
      </g>

      <g v-for="i in labelIndices" :key="i">
        <text :x="xAt(i)" :y="H - 12" text-anchor="middle" fill="#6e6e73" font-size="11">{{ shortDate(labels[i]) }}</text>
        <circle
          v-if="missingFlags?.[i]"
          :cx="xAt(i)"
          :cy="H - 30"
          r="3"
          fill="none"
          stroke="#a05a00"
          stroke-width="1.2"
        >
          <title>{{ labels[i] }} 部分数据缺失</title>
        </circle>
      </g>
    </svg>
  </div>
</template>
