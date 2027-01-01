<script setup lang="ts">
import { onBeforeUnmount, onMounted } from 'vue';
import Icon from './Icon.vue';

const props = withDefaults(
  defineProps<{
    open: boolean;
    title: string;
    subtitle?: string;
    confirmText?: string;
    cancelText?: string;
    loading?: boolean;
    confirmDisabled?: boolean;
    confirmDanger?: boolean;
    hideConfirm?: boolean;
    wide?: boolean;
    serverError?: string;
    testId?: string;
  }>(),
  {
    subtitle: '',
    confirmText: '确认',
    cancelText: '取消',
    loading: false,
    confirmDisabled: false,
    confirmDanger: false,
    hideConfirm: false,
    wide: false,
    serverError: '',
    testId: '',
  },
);

const emit = defineEmits<{ confirm: []; close: [] }>();

function close(): void {
  if (!props.loading) emit('close');
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape' && props.open) close();
}

onMounted(() => window.addEventListener('keydown', onKeydown));
onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown));
</script>

<template>
  <div v-if="open" class="modal-mask" @click.self="close">
    <div
      v-focus-trap="close"
      class="dialog"
      :style="{ width: wide ? '640px' : '560px' }"
      role="dialog"
      aria-modal="true"
      :aria-label="title"
      :data-testid="testId || undefined"
    >
      <div class="dialog-head">
        <div style="min-width:0">
          <div class="dialog-title">{{ title }}</div>
          <div v-if="subtitle" class="dialog-sub ellipsis">{{ subtitle }}</div>
        </div>
        <button class="dialog-close" aria-label="关闭" :disabled="loading" @click="close">
          <Icon name="close" :size="12" />
        </button>
      </div>
      <div class="dialog-body">
        <slot />
        <div v-if="serverError" class="alert-banner" style="margin:0" data-testid="inv-modal-error">
          <Icon name="alert" :size="14" /><div>{{ serverError }}</div>
        </div>
      </div>
      <div class="dialog-foot">
        <slot name="footer">
          <button class="btn btn-secondary" :disabled="loading" @click="close">{{ cancelText }}</button>
          <button
            v-if="!hideConfirm"
            class="btn"
            :class="confirmDanger ? 'btn-danger' : 'btn-primary'"
            :disabled="loading || confirmDisabled"
            @click="emit('confirm')"
          >
            {{ loading ? '处理中…' : confirmText }}
          </button>
        </slot>
      </div>
    </div>
  </div>
</template>
