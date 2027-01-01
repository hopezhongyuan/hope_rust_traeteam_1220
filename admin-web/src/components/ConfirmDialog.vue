<script setup lang="ts">
import Icon from './Icon.vue';

withDefaults(
  defineProps<{
    open: boolean;
    title: string;
    subtitle?: string;
    body: string;
    confirmText?: string;
    loading?: boolean;
    serverError?: string;
    preBlockedReason?: string;
  }>(),
  { confirmText: '确认删除', subtitle: '', loading: false, serverError: '', preBlockedReason: '' },
);

const emit = defineEmits<{ confirm: []; close: [] }>();
</script>

<template>
  <div v-if="open" class="modal-mask" @click.self="emit('close')">
    <div v-focus-trap="() => { if (!loading) emit('close'); }" class="dialog" role="dialog" aria-modal="true" :aria-label="title">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">{{ title }}</div>
          <div class="dialog-sub">{{ subtitle }}</div>
        </div>
        <button class="dialog-close" aria-label="关闭" @click="emit('close')"><Icon name="close" :size="12" /></button>
      </div>
      <div class="dialog-body">
        <div v-if="preBlockedReason" class="danger-box">
          <Icon name="alert" :size="14" /><div><b>占用提示：</b>{{ preBlockedReason }}</div>
        </div>
        <div class="danger-box" :style="!preBlockedReason ? '' : 'background:var(--gray-soft);color:var(--text-2)'">
          <Icon name="alert" :size="14" /><div>{{ body }}</div>
        </div>
        <div v-if="serverError" class="alert-banner" style="margin:0" data-testid="confirm-server-error">
          <Icon name="alert" :size="14" /><div>{{ serverError }}</div>
        </div>
      </div>
      <div class="dialog-foot">
        <button class="btn btn-secondary" :disabled="loading" @click="emit('close')">取消</button>
        <button class="btn btn-danger" :disabled="loading" data-testid="confirm-delete" @click="emit('confirm')">
          {{ loading ? '删除中…' : confirmText }}
        </button>
      </div>
    </div>
  </div>
</template>
