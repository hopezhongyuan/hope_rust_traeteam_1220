<script setup lang="ts">
import { ref, watch } from 'vue';
import Icon from '../Icon.vue';
import { session } from '../../stores/session';
import type { AdminUserItem } from '../../api/users';
import { USER_DISABLE_REASONS, validateDisableInput } from '../../utils/user';

const props = withDefaults(
  defineProps<{
    open: boolean;
    user: AdminUserItem | null;
    loading?: boolean;
    serverError?: string;
  }>(),
  { loading: false, serverError: '' },
);

const emit = defineEmits<{
  close: [];
  submit: [payload: { reason: string; note: string }];
}>();

const reason = ref('');
const note = ref('');
const reasonError = ref('');
const noteError = ref('');

watch(
  () => props.open,
  (open) => {
    if (open) {
      reason.value = '';
      note.value = '';
      reasonError.value = '';
      noteError.value = '';
    }
  },
);

function onSubmit(): void {
  if (props.loading) return;
  const result = validateDisableInput(reason.value, note.value);
  reasonError.value = result.reasonError;
  noteError.value = result.noteError;
  if (!result.valid) return;
  emit('submit', { reason: reason.value, note: note.value.trim() });
}
</script>

<template>
  <div v-if="open && user" class="modal-mask" @click.self="!loading && emit('close')">
    <div class="dialog" role="dialog" aria-modal="true" aria-label="禁用账号" data-testid="user-disable-modal">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">禁用账号</div>
          <div class="dialog-sub">{{ user.nickname }} · {{ user.user_no }} · {{ user.phone_masked }}</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" :disabled="loading" @click="emit('close')">
          <Icon name="close" :size="12" />
        </button>
      </div>

      <div class="dialog-body">
        <div class="danger-box">
          <Icon name="alert" :size="14" />
          <div>禁用后立即失效登录态，小程序请求返回 403。用户资产、积分、余额与流水全部保留，可随时启用。</div>
        </div>

        <div class="field">
          <label>禁用原因<span class="req">*</span></label>
          <select
            class="select"
            :class="{ 'is-error': reasonError }"
            :value="reason"
            data-testid="user-disable-reason"
            @change="reason = ($event.target as HTMLSelectElement).value; reasonError = ''"
          >
            <option value="">请选择原因</option>
            <option v-for="r in USER_DISABLE_REASONS" :key="r" :value="r">{{ r }}</option>
          </select>
          <div v-if="reasonError" class="field-error" data-testid="user-disable-reason-error">{{ reasonError }}</div>
          <div v-else class="field-hint">原因会写入审计日志，并在用户详情展示</div>
        </div>

        <div class="field">
          <label>补充说明</label>
          <textarea
            v-model="note"
            class="input"
            rows="3"
            maxlength="120"
            placeholder="选填，补充禁用背景说明（最多 100 字）"
            style="height:auto;padding:10px 12px;resize:vertical;font-size:13px;line-height:1.5"
            data-testid="user-disable-note"
          ></textarea>
          <div class="field-hint">
            <span v-if="noteError" class="u-err-text" data-testid="user-disable-note-error">{{ noteError }}</span>
            <span v-else>仅管理员可见</span>
            <span class="counter">{{ Array.from(note).length }} / 100</span>
          </div>
        </div>

        <div class="field">
          <label>操作人</label>
          <div class="readonly-line">{{ session.user?.name }} · {{ session.user?.role_name }}</div>
        </div>

        <div v-if="serverError" class="alert-banner" style="margin:0" data-testid="user-disable-error">
          <Icon name="alert" :size="14" /><div>{{ serverError }}</div>
        </div>
      </div>

      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="user-disable-cancel" @click="emit('close')">取消</button>
        <button type="button" class="btn btn-danger" :disabled="loading" data-testid="user-disable-submit" @click="onSubmit">
          {{ loading ? '禁用中…' : '确认禁用' }}
        </button>
      </div>
    </div>
  </div>
</template>
