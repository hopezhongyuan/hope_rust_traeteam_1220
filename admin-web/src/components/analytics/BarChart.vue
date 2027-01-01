<script setup lang="ts">
import { computed } from 'vue';

interface BarSeries {
  key: string;
  name: string;
  color: string;
  values: (number | null)[];
}

const props = withDefaults(defineProps<{
  labels: string[];
  series: BarSeries[];
  valueKind?: 'money' | 'number';
  unitLabel?: string;
}>(), {
  valueKind: 'number',
  unitLabel: '',
});

const W = 720;
const H = 250;
const padLeft = 62;
const padRight = 18;
const padTop = 18;
const padBottom = 38;
const plotW = W - padLeft - padRight;
const plotH = H - padTop - padBottom;

const maxValue = computed(() => {
  let max = 0;
  for (const s of props.series) for (const v of s.values) if (v !== null && v > max) max = v;
  return max > 0 ? max : 1;
});

const ticks = computed(() => [0, 0.5, 1].map((r) => ({ y: padTop + plotH - r * plotH, value: maxValue.value * r })));

function axisLabel(v: number): string {
  if (props.valueKind === 'money') {
    const yuan = v / 100;
    return yuan >= 10_000 ? `${(yuan / 10_000).toFixed(1)}万` : String(Math.round(yuan));
  }
  return v >= 10_000 ? `${(v / 10_000).toFixed(1)}万` : String(Math.round(v));
}

const step = computed(() => (props.labels.length ? plotW / props.labels.length : plotW));
const groupBarW = computed(() => Math.max(2, Math.min(18, (step.value * 0.68) / Math.max(1, props.series.length))));

const labelIndices = computed(() => {
  const n = props.labels.length;
  const out: number[] = [];
  const maxTicks = 8;
  const stride = Math.max(1, Math.ceil(n / maxTicks));
  for (let i = 0; i < n; i += stride) out.push(i);
  return out;
});

function barTitle(s: BarSeries, i: number, v: number | null): string {
  const label = props.labels[i] || '';
  if (v === null) return `${label} ${s.name}：无数据`;
  const text = props.valueKind === 'money' ? `¥${(v / 100).toLocaleString('zh-CN', { minimumFractionDigits: 2 })}` : `${v}`;
  return `${label} ${s.name}：${text}`;
}
</script>

<template>
  <div class="an-chart">
    <div class="an-chart-head">
      <div class="an-legend">
        <span v-for="s in series" :key="s.key" class="an-legend-static">
          <span class="an-legend-dot" :style="{ background: s.color }"></span>{{ s.name }}
        </span>
      </div>
      <span class="an-chart-unit">{{ unitLabel }}</span>
    </div>
    <svg :viewBox="`0 0 ${W} ${H}`" class="an-svg-chart" role="img" aria-label="柱状统计图" style="font-size: 12px" data-testid="an-bar-chart">
      <line v-for="t in ticks" :key="t.y" :x1="padLeft" :x2="W - padRight" :y1="t.y" :y2="t.y" stroke="#ebebf0" />
      <text v-for="t in ticks" :key="`t-${t.y}`" :x="padLeft - 8" :y="t.y + 4" text-anchor="end" fill="#6e6e73" font-size="11">{{ axisLabel(t.value) }}</text>
      <g v-for="(label, i) in labels" :key="label">
        <template v-for="(s, si) in series" :key="s.key">
          <rect
            v-if="s.values[i] !== null"
            :x="padLeft + i * step + step * 0.16 + si * groupBarW"
            :y="padTop + plotH - ((s.values[i] || 0) / maxValue) * plotH"
            :width="groupBarW"
            :height="((s.values[i] || 0) / maxValue) * plotH"
            :fill="s.color"
            rx="2"
          >
            <title>{{ barTitle(s, i, s.values[i]) }}</title>
          </rect>
        </template>
      </g>
      <text
        v-for="i in labelIndices"
        :key="`l-${i}`"
        :x="padLeft + i * step + step / 2"
        :y="H - 12"
        text-anchor="middle"
        fill="#6e6e73"
        font-size="11"
      >{{ (labels[i] || '').slice(5) }}</text>
    </svg>
  </div>
</template>
