<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import Icon from './Icon.vue';
import { navigate } from '../router';
import { tabMatchesPath, type NavModule, type NavTab } from '../utils/navigation';

const props = defineProps<{
  module: NavModule;
  tabs: NavTab[];
  currentPath: string;
}>();

const stageRef = ref<HTMLElement | null>(null);
const railRef = ref<HTMLElement | null>(null);
const viewportRef = ref<HTMLElement | null>(null);
const trackRef = ref<HTMLElement | null>(null);
const moreWrapRef = ref<HTMLElement | null>(null);

const overflowing = ref(false);
const canPrev = ref(false);
const canNext = ref(false);
const moreOpen = ref(false);

let resizeObserver: ResizeObserver | null = null;
let frame = 0;

function updateOverflow(): void {
  const viewport = viewportRef.value;
  const track = trackRef.value;
  if (!viewport || !track) return;
  const maxScroll = Math.max(0, track.scrollWidth - viewport.clientWidth);
  overflowing.value = maxScroll > 2;
  canPrev.value = overflowing.value && viewport.scrollLeft > 2;
  canNext.value = overflowing.value && viewport.scrollLeft < maxScroll - 2;
}

function scheduleMeasure(): void {
  if (frame) cancelAnimationFrame(frame);
  frame = requestAnimationFrame(() => {
    frame = 0;
    updateOverflow();
  });
}

function centerTab(path: string, smooth = true): void {
  const viewport = viewportRef.value;
  const track = trackRef.value;
  if (!viewport || !track) return;
  const buttons = Array.from(track.querySelectorAll<HTMLElement>('[data-tab-path]'));
  const targetEl = buttons.find((el) => el.getAttribute('data-tab-path') === path);
  if (!targetEl) return;
  const max = Math.max(0, track.scrollWidth - viewport.clientWidth);
  // offsetLeft 以 .tabs-stage 为基准，需扣除 viewport 自身偏移（含步进箭头宽度），否则窄容器下会多滚导致激活项左侧被裁
  const tabLeft = targetEl.offsetLeft - viewport.offsetLeft;
  const target = Math.max(0, Math.min(max, tabLeft - (viewport.clientWidth - targetEl.offsetWidth) / 2));
  viewport.scrollTo({ left: target, behavior: smooth ? 'smooth' : 'auto' });
}

function step(direction: -1 | 1): void {
  viewportRef.value?.scrollBy({ left: direction * 200, behavior: 'smooth' });
}

function onTabClick(tab: NavTab): void {
  navigate(tab.path);
}

function closeMore(): void {
  moreOpen.value = false;
}

function toggleMore(event: MouseEvent): void {
  event.stopPropagation();
  moreOpen.value = !moreOpen.value;
}

function pickFromMore(tab: NavTab): void {
  closeMore();
  navigate(tab.path);
  void nextTick(() => {
    centerTab(tab.path);
    scheduleMeasure();
  });
}

function onWheel(event: WheelEvent): void {
  if (!overflowing.value) return;
  const delta = event.shiftKey ? event.deltaY : Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : 0;
  if (!delta) return;
  const viewport = viewportRef.value;
  if (!viewport) return;
  const max = viewport.scrollWidth - viewport.clientWidth;
  const next = viewport.scrollLeft + delta;
  if ((next < 0 && viewport.scrollLeft <= 0) || (next > max && viewport.scrollLeft >= max - 1)) return;
  event.preventDefault();
  viewport.scrollLeft = Math.max(0, Math.min(max, next));
}

function onDocumentClick(event: MouseEvent): void {
  if (moreOpen.value && moreWrapRef.value && !moreWrapRef.value.contains(event.target as Node)) {
    moreOpen.value = false;
  }
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') moreOpen.value = false;
}

watch(
  () => [props.currentPath, props.module.key, props.tabs.length],
  () => {
    moreOpen.value = false;
    void nextTick(() => {
      scheduleMeasure();
      const active = props.tabs.find((t) => tabMatchesPath(t, props.currentPath));
      if (active) centerTab(active.path, false);
    });
  },
  { immediate: true },
);

onMounted(() => {
  updateOverflow();
  if (typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(() => scheduleMeasure());
    if (stageRef.value) resizeObserver.observe(stageRef.value);
    if (railRef.value) resizeObserver.observe(railRef.value);
    if (viewportRef.value) resizeObserver.observe(viewportRef.value);
    if (trackRef.value) resizeObserver.observe(trackRef.value);
  }
  window.addEventListener('resize', scheduleMeasure);
  document.addEventListener('mousedown', onDocumentClick);
  document.addEventListener('keydown', onKeydown);
});

onBeforeUnmount(() => {
  if (frame) cancelAnimationFrame(frame);
  resizeObserver?.disconnect();
  window.removeEventListener('resize', scheduleMeasure);
  document.removeEventListener('mousedown', onDocumentClick);
  document.removeEventListener('keydown', onKeydown);
});
</script>

<template>
  <div class="page-tabs" data-testid="page-tabs" :data-module="props.module.key">
    <div ref="stageRef" class="tabs-stage" :class="{ 'has-overflow': overflowing }">
      <button
        v-if="overflowing"
        type="button"
        class="ov-arrow prev"
        aria-label="向前查看页签"
        data-testid="tabs-prev"
        :disabled="!canPrev"
        @click="step(-1)"
      >
        <Icon name="back" :size="14" />
      </button>

      <div ref="railRef" class="tabs-rail" :class="{ 'is-scrolling': overflowing }">
        <div
          ref="viewportRef"
          class="tabs-viewport"
          data-testid="tabs-viewport"
          @scroll.passive="updateOverflow"
          @wheel="onWheel"
        >
          <div ref="trackRef" class="tabs-track">
            <button
              v-for="tab in props.tabs"
              :key="tab.key"
              type="button"
              class="tab"
              :class="{ 'is-active': tabMatchesPath(tab, props.currentPath) }"
              :aria-current="tabMatchesPath(tab, props.currentPath) ? 'page' : undefined"
              :data-testid="tab.testid"
              :data-tab-key="tab.key"
              :data-tab-path="tab.path"
              @click="onTabClick(tab)"
            >
              {{ tab.label }}
            </button>
          </div>
        </div>
      </div>

      <button
        v-if="overflowing"
        type="button"
        class="ov-arrow next"
        aria-label="向后查看页签"
        data-testid="tabs-next"
        :disabled="!canNext"
        @click="step(1)"
      >
        <Icon name="chev" :size="14" />
      </button>

      <div v-if="overflowing" ref="moreWrapRef" class="more-wrap" :class="{ 'is-open': moreOpen }">
        <button
          type="button"
          class="more-btn"
          :aria-expanded="moreOpen"
          data-testid="tabs-more"
          @click="toggleMore"
        >
          更多<Icon name="down" :size="12" />
        </button>
        <div
          v-if="moreOpen"
          class="more-pop"
          role="menu"
          :aria-label="`${props.module.label}全部页签`"
          data-testid="tabs-more-menu"
        >
          <div class="more-pop-title">全部页签 · {{ props.tabs.length }}</div>
          <button
            v-for="tab in props.tabs"
            :key="tab.key"
            type="button"
            class="more-item"
            :class="{ 'is-active': tabMatchesPath(tab, props.currentPath) }"
            role="menuitem"
            :data-tab-path="tab.path"
            @click="pickFromMore(tab)"
          >
            <span>{{ tab.label }}</span>
            <Icon v-if="tabMatchesPath(tab, props.currentPath)" name="check" :size="13" />
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
