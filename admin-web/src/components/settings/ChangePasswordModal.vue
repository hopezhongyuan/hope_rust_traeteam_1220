<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import { apiChangePassword } from '../../api/settings';
import { ApiClientError } from '../../api/client';
import { closeChangePassword, passwordModalState, session } from '../../stores/session';
import { navigate, navigateFull, route } from '../../router';
import { showToast } from '../../stores/toast';
import { passwordChecks, PASSWORD_RULE_TEXT } from '../../utils/settings';

import { sanitizeMerchantMessage } from '../../utils/merchantError';
const oldPassword = ref('');
const newPassword = ref('');
const confirmPassword = ref('');
const submitting = ref(false);
const bannerError = ref('');
const errors = reactive<Record<string, string>>({});

watch(
  () => passwordModalState.open,
  (open) => {
    if (!open) return;
    oldPassword.value = '';
    newPassword.value = '';
    confirmPassword.value = '';
    bannerError.value = '';
    for (const k of Object.keys(errors)) delete errors[k];
  },
);

const strength = computed(() => passwordChecks(newPassword.value));

async function submit(): Promise<void> {
  bannerError.value = '';
  errors.old_password = '';
  errors.new_password = '';
  errors.confirm = '';
  if (!oldPassword.value) errors.old_password = '请输入原密码';
  if (!strength.value.valid) errors.new_password = PASSWORD_RULE_TEXT;
  if (confirmPassword.value !== newPassword.value) errors.confirm = '两次输入的新密码不一致';
  if (errors.old_password || errors.new_password || errors.confirm) return;

  submitting.value = true;
  try {
    await apiChangePassword(oldPassword.value, newPassword.value);
    session.mustChangePassword = false;
    if (session.user) session.user.must_change_password = false;
    try {
      await session.fetchMe();
    } catch {
      // /auth/me 已恢复可用；若网络波动，当前 user/permissions 已足够继续使用
    }
    const redirectPath = passwordModalState.redirectPath;
    passwordModalState.open = false;
    passwordModalState.forced = false;
    passwordModalState.redirectPath = null;
    showToast('密码已修改，本次会话保持有效，其他设备会话已失效');
    if (redirectPath && redirectPath.startsWith('/admin') && !redirectPath.startsWith('/admin/login')) {
      navigateFull(redirectPath, { replace: true });
    } else if (route.path === '/admin/login') {
      navigate('/admin/product', {}, { replace: true });
    }
  } catch (err) {
    if (err instanceof ApiClientError) {
      if (err.code === 'INVALID_OLD_PASSWORD') errors.old_password = sanitizeMerchantMessage(err.message);
      else if (err.code === 'WEAK_PASSWORD' || err.code === 'PASSWORD_REUSED') errors.new_password = sanitizeMerchantMessage(err.message);
      else if (err.status === 401) bannerError.value = '会话已失效，请退出后重新登录';
      else bannerError.value = sanitizeMerchantMessage(err.message);
    } else {
      bannerError.value = '网络异常，请稍后重试';
    }
  } finally {
    submitting.value = false;
  }
}

async function abandonAndLogout(): Promise<void> {
  await session.logout();
  passwordModalState.open = false;
  passwordModalState.forced = false;
  navigate('/admin/login', {}, { replace: true });
}
</script>

<template>
  <div v-if="passwordModalState.open" class="modal-mask" data-testid="change-password-modal">
    <div v-focus-trap="() => { if (!submitting) closeChangePassword(); }" class="dialog" role="dialog" aria-modal="true" :aria-label="passwordModalState.forced ? '首次登录请修改密码' : '修改密码'">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">{{ passwordModalState.forced ? '首次登录请先修改密码' : '修改密码' }}</div>
          <div class="dialog-sub">
            {{ passwordModalState.forced
              ? '为保障账号安全，请先修改初始密码后再使用后台。修改后当前登录保持有效。'
              : '修改成功后，其他设备上的登录会话将立即失效。' }}
          </div>
        </div>
        <button
          v-if="!passwordModalState.forced"
          type="button"
          class="dialog-close"
          aria-label="关闭"
          data-testid="pwd-close"
          @click="closeChangePassword"
        >
          <Icon name="close" :size="12" />
        </button>
      </div>

      <form class="dialog-body" @submit.prevent="submit">
        <div v-if="bannerError" class="auth-error" data-testid="pwd-banner-error">
          <Icon name="alert" :size="14" /><span>{{ bannerError }}</span>
        </div>

        <div class="field">
          <label for="pwd-old">原密码<span class="req">*</span></label>
          <input
            id="pwd-old"
            v-model="oldPassword"
            type="password"
            class="input"
            :class="{ 'is-error': errors.old_password }"
            autocomplete="current-password"
            placeholder="请输入当前密码"
            data-testid="pwd-old"
          />
          <div v-if="errors.old_password" class="field-error" data-testid="pwd-old-error">{{ errors.old_password }}</div>
        </div>

        <div class="field">
          <label for="pwd-new">新密码<span class="req">*</span></label>
          <input
            id="pwd-new"
            v-model="newPassword"
            type="password"
            class="input"
            :class="{ 'is-error': errors.new_password }"
            autocomplete="new-password"
            placeholder="8–20 位，含大小写字母与数字"
            data-testid="pwd-new"
          />
          <div class="pwd-rules">
            <span class="pwd-rule" :class="{ 'is-ok': strength.lengthOk }">8–20 位</span>
            <span class="pwd-rule" :class="{ 'is-ok': strength.lowerOk }">小写字母</span>
            <span class="pwd-rule" :class="{ 'is-ok': strength.upperOk }">大写字母</span>
            <span class="pwd-rule" :class="{ 'is-ok': strength.digitOk }">数字</span>
          </div>
          <div v-if="errors.new_password" class="field-error" data-testid="pwd-new-error">{{ errors.new_password }}</div>
        </div>

        <div class="field">
          <label for="pwd-confirm">确认新密码<span class="req">*</span></label>
          <input
            id="pwd-confirm"
            v-model="confirmPassword"
            type="password"
            class="input"
            :class="{ 'is-error': errors.confirm }"
            autocomplete="new-password"
            placeholder="再次输入新密码"
            data-testid="pwd-confirm"
          />
          <div v-if="errors.confirm" class="field-error" data-testid="pwd-confirm-error">{{ errors.confirm }}</div>
        </div>

        <div class="notice">
          <Icon name="lock" :size="14" />
          <span>新密码不能与当前密码或最近 3 次相同；修改成功后其他设备需重新登录。</span>
        </div>
      </form>

      <div class="dialog-foot" style="justify-content:space-between">
        <div>
          <button
            v-if="passwordModalState.forced"
            type="button"
            class="btn btn-secondary"
            :disabled="submitting"
            data-testid="pwd-abort-logout"
            @click="abandonAndLogout"
          >
            退出并返回登录
          </button>
        </div>
        <div style="display:flex;gap:9px">
          <button
            v-if="!passwordModalState.forced"
            type="button"
            class="btn btn-secondary"
            :disabled="submitting"
            @click="closeChangePassword"
          >
            取消
          </button>
          <button type="button" class="btn btn-primary" :disabled="submitting" data-testid="pwd-submit" @click="submit">
            {{ submitting ? '提交中…' : '确认修改' }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
