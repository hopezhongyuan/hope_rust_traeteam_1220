<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import { deletePlatformField, type PlatformFieldView, type PlatformSettingsResponse } from '../../api/platform';
import { ApiClientError } from '../../api/client';
import { session } from '../../stores/session';
import { DELETE_CONFIRM_WORD, fieldSpecOf, serverFormErrorMessage, sourceText } from '../../utils/platform';

const props = defineProps<{
  field: PlatformFieldView | null;
}>();

const emit = defineEmits<{
  close: [];
  deleted: [payload: { source: string; fieldLabel: string; settings: PlatformSettingsResponse }];
  error: [code: string];
}>();

const confirmInput = ref('');
const deleting = ref(false);
const errorText = ref('');
const errorCode = ref('');

const canConfirm = computed(() => Boolean(props.field) && confirmInput.value === DELETE_CONFIRM_WORD && !deleting.value);

const spec = computed(() => (props.field ? fieldSpecOf(props.field.field) : undefined));

watch(
  () => props.field?.field,
  () => {
    confirmInput.value = '';
    deleting.value = false;
    errorText.value = '';
    errorCode.value = '';
  },
);

function close(): void {
  if (deleting.value) return;
  emit('close');
}

async function submitDelete(): Promise<void> {
  if (!props.field || !canConfirm.value) return;
  deleting.value = true;
  errorText.value = '';
  errorCode.value = '';
  try {
    const res = await deletePlatformField(props.field.field);
    emit('deleted', { source: res.source, fieldLabel: props.field.label, settings: res.settings });
  } catch (err) {
    const apiErr = err instanceof ApiClientError ? err : null;
    const code = apiErr?.code || 'UNKNOWN_ERROR';
    errorCode.value = code;
    errorText.value = code === 'PLATFORM_CONFIG_NOT_FOUND'
      ? serverFormErrorMessage({ status: apiErr?.status || 404, code })
      : serverFormErrorMessage({ status: apiErr?.status || 0, code, message: apiErr?.message });
    if (code !== 'NETWORK_ERROR') emit('error', code);
  } finally {
    deleting.value = false;
  }
}
</script>

<template>
  <div v-if="field" class="modal-mask" data-testid="platform-delete-modal" @click.self="close">
    <div v-focus-trap="close" class="dialog" role="dialog" aria-modal="true" aria-label="移除库内覆盖值">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">移除库内覆盖值：{{ field.label }}</div>
          <div class="dialog-sub">当前来源 {{ sourceText(field.source) }}</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" :disabled="deleting" data-testid="platform-delete-close" @click="close">
          <Icon name="close" :size="12" />
        </button>
      </div>

      <form class="dialog-body" @submit.prevent="submitDelete">
        <div class="danger-box" data-testid="platform-delete-warning">
          <Icon name="alert" :size="14" />
          <div>
            <b>请确认：</b>将移除库内保存的该项覆盖值。<br />
            移除后回退到环境变量配置：若环境变量中已配置该项，将自动改用环境变量；若环境变量也未配置，该项将变为「未配置」。环境变量本身不会被删除。
          </div>
        </div>

        <div v-if="field.field === 'wechat_pay_private_key'" class="plt-banner plt-banner-gray">
          商户 API 私钥移除后不会展示任何历史私钥内容；如需恢复只能重新上传或由环境变量提供。
        </div>

        <div v-if="errorText" class="auth-error" data-testid="platform-delete-error" role="alert">
          <Icon name="alert" :size="14" />
          <div>
            <div>{{ errorText }}</div>
            <details v-if="errorCode && session.isSuperAdmin" style="font-size: 12px;margin-top:4px">
              <summary>高级信息</summary>
              <div class="mono">{{ errorCode }}</div>
            </details>
          </div>
        </div>

        <div class="field">
          <label for="platform-delete-confirm-input">
            请输入确认词「<b>{{ DELETE_CONFIRM_WORD }}</b>」以确认移除
          </label>
          <input
            id="platform-delete-confirm-input"
            v-model="confirmInput"
            type="text"
            class="input"
            placeholder="请输入确认词"
            autocomplete="off"
            :disabled="deleting"
            data-testid="platform-delete-confirm-input"
          />
          <div v-if="spec" class="field-hint">移除后回退到环境变量配置，且不可撤销，并写入操作日志（仅字段名与来源）</div>
        </div>
      </form>

      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" :disabled="deleting" data-testid="platform-delete-cancel" @click="close">取消</button>
        <button type="button" class="btn btn-danger" :disabled="!canConfirm" data-testid="platform-delete-submit" @click="submitDelete">
          {{ deleting ? '移除中…' : '确认移除库内覆盖值' }}
        </button>
      </div>
    </div>
  </div>
</template>
