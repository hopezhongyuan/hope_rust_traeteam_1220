<script setup lang="ts">
import { computed, reactive, ref } from 'vue';
import Icon from '../components/Icon.vue';
import { apiSelfReset } from '../api/settings';
import { ApiClientError } from '../api/client';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { navigate } from '../router';
import { passwordChecks, PASSWORD_RULE_TEXT } from '../utils/settings';
import {
  buildSelfResetPayload,
  canSubmitSelfReset,
  mapSelfResetError,
  validateSelfResetForm,
  type SelfResetField,
} from '../utils/selfReset';

const currentPassword = ref('');
const newPhone = ref('');
const newPassword = ref('');
const confirmPassword = ref('');
const submitting = ref(false);
const bannerError = ref('');
const successMessage = ref('');
const errors = reactive<Partial<Record<SelfResetField, string>>>({});

const strength = computed(() => passwordChecks(newPassword.value));
const canSubmit = computed(() =>
  canSubmitSelfReset(
    { currentPassword: currentPassword.value, newPhone: newPhone.value, newPassword: newPassword.value },
    submitting.value,
  ),
);

function clearErrors(): void {
  bannerError.value = '';
  for (const key of Object.keys(errors) as SelfResetField[]) delete errors[key];
}

async function submit(): Promise<void> {
  if (submitting.value) return;
  clearErrors();
  successMessage.value = '';
  const input = {
    currentPassword: currentPassword.value,
    newPhone: newPhone.value,
    newPassword: newPassword.value,
    confirmPassword: confirmPassword.value,
  };
  Object.assign(errors, validateSelfResetForm(input));
  if (Object.keys(errors).length > 0 || !canSubmit.value) return;

  submitting.value = true;
  try {
    await apiSelfReset(buildSelfResetPayload(input));
    currentPassword.value = '';
    newPhone.value = '';
    newPassword.value = '';
    confirmPassword.value = '';
    session.mustChangePassword = false;
    if (session.user) session.user.must_change_password = false;
    try {
      await session.fetchMe();
    } catch {
      // 当前会话在服务端仍保留；网络波动时保留现有会话信息继续使用
    }
    successMessage.value = '已保存，其他设备已退出登录';
    showToast('已保存，其他设备已退出登录', 4000);
  } catch (err) {
    if (err instanceof ApiClientError) {
      const mapped = mapSelfResetError(err);
      if (mapped.field) errors[mapped.field] = mapped.message;
      else bannerError.value = mapped.message;
    } else {
      bannerError.value = '网络异常，请稍后重试';
    }
  } finally {
    submitting.value = false;
  }
}
</script>

<template>
  <section class="page" data-testid="self-reset-page">
    <Teleport to="#admin-top-actions" defer>
      <button
        type="button"
        class="btn btn-secondary"
        data-testid="self-reset-back"
        @click="navigate('/admin/settings/account')"
      >
        返回子账号
      </button>
    </Teleport>

    <div class="card" style="max-width:680px">
      <div class="card-head">
        <div>
          <div class="card-title">超级管理员账号维护</div>
          <div class="card-sub">修改当前登录的超级管理员账号手机号或密码，留空项保持不变。</div>
        </div>
      </div>

      <form class="card-body" @submit.prevent="submit">
        <div v-if="bannerError" class="notice notice-amber" role="alert" style="margin-bottom:16px" data-testid="self-reset-banner-error">
          <Icon name="alert" :size="14" /><span>{{ bannerError }}</span>
        </div>
        <div v-if="successMessage" class="notice" role="status" style="margin-bottom:16px" data-testid="self-reset-success">
          <Icon name="lock" :size="14" /><span>{{ successMessage }}</span>
        </div>

        <div class="field" style="margin-bottom:16px">
          <label for="self-reset-current-password">当前密码<span class="req">*</span></label>
          <input
            id="self-reset-current-password"
            v-model="currentPassword"
            type="password"
            class="input"
            :class="{ 'is-error': errors.current_password }"
            autocomplete="current-password"
            placeholder="请输入当前密码以验证本人身份"
            data-testid="self-reset-current-password"
          />
          <div v-if="errors.current_password" class="field-error" data-testid="self-reset-current-password-error">{{ errors.current_password }}</div>
        </div>

        <div class="field" style="margin-bottom:16px">
          <label for="self-reset-new-phone">新手机号</label>
          <input
            id="self-reset-new-phone"
            v-model="newPhone"
            type="text"
            inputmode="numeric"
            maxlength="11"
            class="input"
            :class="{ 'is-error': errors.new_phone }"
            autocomplete="tel"
            placeholder="留空则不修改手机号"
            data-testid="self-reset-new-phone"
          />
          <div class="field-hint">当前脱敏手机号：{{ session.user?.phone_masked || '—' }}；留空表示不修改手机号。</div>
          <div v-if="errors.new_phone" class="field-error" data-testid="self-reset-new-phone-error">{{ errors.new_phone }}</div>
        </div>

        <div class="field" style="margin-bottom:16px">
          <label for="self-reset-new-password">新密码</label>
          <input
            id="self-reset-new-password"
            v-model="newPassword"
            type="password"
            class="input"
            :class="{ 'is-error': errors.new_password }"
            autocomplete="new-password"
            placeholder="留空则不修改密码（8–20 位，含大小写字母与数字）"
            data-testid="self-reset-new-password"
          />
          <div class="pwd-rules">
            <span class="pwd-rule" :class="{ 'is-ok': strength.lengthOk }">8–20 位</span>
            <span class="pwd-rule" :class="{ 'is-ok': strength.lowerOk }">小写字母</span>
            <span class="pwd-rule" :class="{ 'is-ok': strength.upperOk }">大写字母</span>
            <span class="pwd-rule" :class="{ 'is-ok': strength.digitOk }">数字</span>
          </div>
          <div class="field-hint">{{ PASSWORD_RULE_TEXT }}；新密码不能与当前或最近 3 次历史密码重复。</div>
          <div v-if="errors.new_password" class="field-error" data-testid="self-reset-new-password-error">{{ errors.new_password }}</div>
        </div>

        <div class="field" style="margin-bottom:16px">
          <label for="self-reset-confirm-password">确认新密码</label>
          <input
            id="self-reset-confirm-password"
            v-model="confirmPassword"
            type="password"
            class="input"
            :class="{ 'is-error': errors.confirm_password }"
            autocomplete="new-password"
            placeholder="再次输入新密码（不修改密码可留空）"
            data-testid="self-reset-confirm-password"
          />
          <div v-if="errors.confirm_password" class="field-error" data-testid="self-reset-confirm-password-error">{{ errors.confirm_password }}</div>
        </div>

        <div class="notice" style="margin-bottom:16px">
          <Icon name="lock" :size="14" />
          <span>仅超级管理员可执行；修改密码成功后当前登录保持有效，其他设备上的登录会话立即失效；仅修改手机号不会退出任何登录。密码不会明文回显，也不会记录到操作日志。</span>
        </div>

        <div style="display:flex;justify-content:flex-end;gap:9px">
          <button type="submit" class="btn btn-primary" :disabled="!canSubmit" data-testid="self-reset-submit">
            {{ submitting ? '提交中…' : '保存修改' }}
          </button>
        </div>
      </form>
    </div>
  </section>
</template>
