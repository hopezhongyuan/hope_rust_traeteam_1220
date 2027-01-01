<script setup lang="ts">
import { ref, watch } from 'vue';
import Icon from '../Icon.vue';

const props = withDefaults(
  defineProps<{
    src: string;
    alt: string;
    id: number;
    width?: number;
    height?: number;
    showDim?: boolean;
    dead?: boolean;
    eager?: boolean;
  }>(),
  { width: 0, height: 0, showDim: false, dead: false, eager: false },
);

const failed = ref(false);
const retryKey = ref(0);

watch(
  () => props.src,
  () => {
    failed.value = false;
  },
);

function retryLoad(): void {
  failed.value = false;
  retryKey.value += 1;
}
</script>

<template>
  <div
    class="as-thumb-box"
    :class="[`tone-${['a', 'b', 'c', 'd', 'e', 'f'][Math.abs(id) % 6]}`, { 'is-dead': dead }]"
  >
    <img
      v-if="!failed"
      :key="`${src}-${retryKey}`"
      :src="src"
      :alt="alt"
      :loading="eager ? 'eager' : 'lazy'"
      :fetchpriority="eager ? 'high' : 'auto'"
      decoding="async"
      @error="failed = true"
    />
    <div v-else class="as-thumb-fail" title="缩略图加载失败，点击图标重试">
      <button type="button" class="as-thumb-retry" aria-label="重试加载缩略图" @click.stop="retryLoad">
        <Icon name="alert" :size="20" />
      </button>
    </div>
    <span v-if="showDim && width && height" class="as-thumb-dim num">{{ width }}×{{ height }}</span>
    <div v-if="dead" class="as-dead-mask">已软删</div>
    <slot />
  </div>
</template>
