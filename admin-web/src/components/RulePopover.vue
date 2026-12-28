<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import Icon from './Icon.vue';

const props = defineProps<{ items: string[]; title?: string }>();

const rootRef = ref<HTMLElement | null>(null);
const isHover = ref(false);
const isPinned = ref(false);
const mutedUntilLeave = ref(false);

const open = computed(() => isPinned.value || (isHover.value && !mutedUntilLeave.value));

function onPointerEnter(): void {
  mutedUntilLeave.value = false;
  isHover.value = true;
}

function onPointerLeave(): void {
  isHover.value = false;
  mutedUntilLeave.value = false;
}

function onFocusIn(): void {
  if (!mutedUntilLeave.value) isHover.value = true;
}

function onFocusOut(event: FocusEvent): void {
  const next = event.relatedTarget as Node | null;
  if (!next || !rootRef.value?.contains(next)) {
    isHover.value = false;
    mutedUntilLeave.value = false;
  }
}

function togglePin(event: MouseEvent): void {
  event.stopPropagation();
  const next = !isPinned.value;
  isPinned.value = next;
  mutedUntilLeave.value = !next;
  if (!next) isHover.value = false;
}

function onDocumentPointerDown(event: MouseEvent): void {
  if (isPinned.value && rootRef.value && !rootRef.value.contains(event.target as Node)) {
    isPinned.value = false;
  }
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape' && (isPinned.value || isHover.value)) {
    isPinned.value = false;
    isHover.value = false;
    mutedUntilLeave.value = true;
  }
}

onMounted(() => {
  document.addEventListener('mousedown', onDocumentPointerDown);
  document.addEventListener('keydown', onKeydown);
});

onBeforeUnmount(() => {
  document.removeEventListener('mousedown', onDocumentPointerDown);
  document.removeEventListener('keydown', onKeydown);
});
</script>

<template>
  <div
    ref="rootRef"
    class="rule-wrap"
    :class="{ 'is-pinned': isPinned, 'is-hover': isHover && !mutedUntilLeave }"
    data-testid="rule-wrap"
    @pointerenter="onPointerEnter"
    @pointerleave="onPointerLeave"
    @focusin="onFocusIn"
    @focusout="onFocusOut"
  >
    <button
      type="button"
      class="rule-btn"
      aria-label="查看页面口径"
      :aria-expanded="open"
      data-testid="rule-btn"
      @click="togglePin"
    >
?
</button>
    <div class="rule-pop" role="dialog" :aria-label="props.title || '业务口径说明'" data-testid="rule-pop">
      <div class="rule-title"><Icon name="info" :size="14" />{{ props.title || '业务口径说明' }}</div>
      <ul class="rule-list">
        <li v-for="(item, idx) in props.items" :key="idx">{{ item }}</li>
      </ul>
      <div class="rule-foot">业务口径说明 · 悬停、焦点或点击查看，点击外部或按 Esc 关闭</div>
    </div>
  </div>
</template>
