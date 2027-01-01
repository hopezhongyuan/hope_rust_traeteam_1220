<script setup lang="ts">
import { ref, watch } from 'vue';
import Icon from '../Icon.vue';

const props = withDefaults(
  defineProps<{
    open: boolean;
    targetLabel: string;
    loading?: boolean;
    serverError?: string;
  }>(),
  { loading: false, serverError: '' },
);

const emit = defineEmits<{
  close: [];
  submit: [reason: string];
}>();

const reason = ref('');
const reasonError = ref('');

watch(
  () => props.open,
  (open) => {
    if (open) {
      reason.value = '';
      reasonError.value = '';
    }
  },
);

function onSubmit(): void {
  if (props.loading) return;
  const trimmed = reason.value.trim();
  if (!trimmed) {
    reasonError.value = '移除手工标签必须填写原因';
    return;
  }
  if (Array.from(trimmed).length > 100) {
    reasonError.value = '移除原因不能超过 100 字';
    return;
  }
  reasonError.value = '';
  emit('submit', trimmed);
}
</script>

<template>
  <Teleport to="body">
    <div v-if="open" class="modal-mask" style="z-index:95" @click.self="!loading && emit('close')">
      <div v-focus-trap="() => { if (!loading) emit('close'); }" class="dialog" role="dialog" aria-modal="true" aria-label="移除手工标签" data-testid="tag-remove-reason-modal">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">移除手工标签</div>
            <div class="dialog-sub">{{ targetLabel }}</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" :disabled="loading" @click="emit('close')">
            <Icon name="close" :size="12" />
          </button>
        </div>
        <div class="dialog-body">
          <div class="danger-box">
            <Icon name="alert" :size="14" />
            <div>移除后该用户不再拥有此手工标签，操作人与原因会写入成员变更日志与操作审计，原因必填。</div>
          </div>
          <div class="field">
            <label>移除原因<span class="req">*</span></label>
            <textarea
              v-model="reason"
              class="input"
              :class="{ 'is-error': reasonError }"
              rows="3"
              maxlength="100"
              style="height:auto;padding:10px 12px;resize:vertical;font-size:13px;line-height:1.5"
              placeholder="请填写移除原因（必填，最多 100 字）"
              data-testid="tag-remove-reason-input"
              @input="reasonError = ''"
            ></textarea>
            <div v-if="reasonError" class="field-error" data-testid="tag-remove-reason-error">{{ reasonError }}</div>
            <div v-else class="field-hint">原因将同步记录到成员日志（≤100 字）</div>
          </div>
          <div v-if="serverError" class="alert-banner" style="margin:0" data-testid="tag-remove-server-error">
            <Icon name="alert" :size="14" /><div>{{ serverError }}</div>
          </div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="tag-remove-reason-cancel" @click="emit('close')">取消</button>
          <button type="button" class="btn btn-danger" :disabled="loading" data-testid="tag-remove-reason-submit" @click="onSubmit">
            {{ loading ? '移除中…' : '确认移除' }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
