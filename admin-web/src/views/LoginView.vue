<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import { SessionApiError, openChangePassword, session } from '../stores/session';
import { navigateFull, route } from '../router';
import { formatCountdown, isValidPhone } from '../utils/settings';
import { defaultLandingPath } from '../utils/navigation';

import { sanitizeMerchantMessage } from '../utils/merchantError';
const phone = ref('');
const password = ref('');
const submitting = ref(false);
const phoneError = ref('');
const passwordError = ref('');
const loginError = ref('');
const loginErrorCode = ref('');
const lockRemaining = ref(0);

let timer: ReturnType<typeof setInterval> | null = null;

onMounted(() => {
  timer = setInterval(() => {
    if (lockRemaining.value > 0) {
      lockRemaining.value -= 1;
      if (lockRemaining.value === 0) {
        loginError.value = '';
        loginErrorCode.value = '';
      }
    }
  }, 1000);
});

onBeforeUnmount(() => {
  if (timer) clearInterval(timer);
});

const expiredNotice = computed(() => {
  if (route.query.reason === 'session_expired' || route.query.reason === 'unauthorized' || route.query.code === 'SESSION_EXPIRED') {
    return '登录状态已失效（8 小时到期或闲置 30 分钟超时），请重新登录。登录成功后将返回原页面。';
  }
  if (route.query.code === 'UNAUTHORIZED') {
    return '请先使用后台子账号登录。';
  }
  return '';
});

const redirectTarget = computed(() => {
  const raw = route.query.redirect || '';
  if (raw.startsWith('/admin') && !raw.startsWith('/admin/login')) return raw;
  return defaultLandingPath((code) => session.hasPermission(code));
});

const lockText = computed(() => formatCountdown(lockRemaining.value));

function clearErrors(): void {
  phoneError.value = '';
  passwordError.value = '';
  loginError.value = '';
  loginErrorCode.value = '';
}

async function submit(): Promise<void> {
  if (submitting.value || lockRemaining.value > 0) return;
  clearErrors();
  if (!isValidPhone(phone.value)) {
    phoneError.value = '请输入 11 位有效手机号';
    return;
  }
  if (!password.value) {
    passwordError.value = '请输入密码';
    return;
  }

  submitting.value = true;
  try {
    const resp = await session.login(phone.value.trim(), password.value);
    password.value = '';
    if (resp.must_change_password || session.mustChangePassword) {
      openChangePassword(true, redirectTarget.value);
      return;
    }
    navigateFull(redirectTarget.value, { replace: true });
  } catch (err) {
    if (err instanceof SessionApiError) {
      loginErrorCode.value = err.code;
      if (err.code === 'ACCOUNT_LOCKED') {
        const seconds = Number(err.details?.remaining_seconds || 15 * 60);
        lockRemaining.value = Number.isFinite(seconds) && seconds > 0 ? Math.ceil(seconds) : 15 * 60;
        loginError.value = '连续 5 次密码错误，账号已锁定 15 分钟';
      } else if (err.code === 'ACCOUNT_DISABLED') {
        loginError.value = '账号已停用，请联系超级管理员启用后再登录';
      } else if (err.status === 0) {
        loginError.value = sanitizeMerchantMessage(err.message);
      } else {
        // 账号不存在与密码错误统一提示，不暴露账号存在性，也不提示剩余次数
        loginError.value = '手机号或密码错误';
      }
    } else {
      loginError.value = '登录请求失败，请稍后重试';
    }
  } finally {
    submitting.value = false;
  }
}
</script>

<template>
  <div class="auth-page" data-testid="login-page">
    <div class="auth-brand-head">
      <div class="auth-brand-mark">HP</div>
      <div>
        <div class="auth-brand-name">HOPE 商城管理后台</div>
        <div class="auth-brand-sub">内部员工专属入口 · 与小程序用户体系完全隔离</div>
      </div>
    </div>

    <div class="auth-card">
      <h1 class="auth-card-title">账号密码登录</h1>
      <p class="auth-card-sub">会话 8 小时绝对到期，连续 30 分钟无操作将自动失效</p>

      <div v-if="expiredNotice" class="auth-expired" style="margin-bottom:16px" data-testid="login-expired-notice">
        {{ expiredNotice }}
      </div>

      <div v-if="session.user && session.token" class="notice" style="margin-bottom:16px" data-testid="login-current-session">
        <Icon name="user" :size="14" />
        <span>当前会话：{{ session.user.name }}（{{ session.user.role_name }}），登录新账号将替换当前会话。</span>
      </div>

      <form class="auth-form" @submit.prevent="submit">
        <div class="field">
          <label for="login-phone">手机号<span class="req">*</span></label>
          <input
            id="login-phone"
            v-model="phone"
            class="input"
            :class="{ 'is-error': phoneError }"
            type="tel"
            maxlength="11"
            autocomplete="username"
            placeholder="请输入 11 位手机号"
            data-testid="login-phone"
          />
          <div v-if="phoneError" class="field-error" data-testid="login-phone-error">{{ phoneError }}</div>
        </div>

        <div class="field">
          <label for="login-password">密码<span class="req">*</span></label>
          <input
            id="login-password"
            v-model="password"
            class="input"
            :class="{ 'is-error': passwordError }"
            type="password"
            autocomplete="current-password"
            placeholder="请输入登录密码"
            data-testid="login-password"
          />
          <div v-if="passwordError" class="field-error" data-testid="login-password-error">{{ passwordError }}</div>
        </div>

        <div
          v-if="lockRemaining > 0"
          class="auth-lock-box"
          data-testid="login-lock"
        >
          <div style="display:flex;justify-content:space-between;align-items:center;gap:12px">
            <div>
              <b>账号已锁定</b>
              <div>{{ loginError }}。锁定期间正确密码同样无法登录，请联系超级管理员解锁或等待到期。</div>
            </div>
            <div class="auth-lock-time num" data-testid="lock-countdown">{{ lockText }}</div>
          </div>
        </div>
        <div v-else-if="loginError" class="auth-error" :data-code="loginErrorCode" data-testid="login-error">
          <Icon :name="loginErrorCode === 'ACCOUNT_DISABLED' ? 'lock' : 'alert'" :size="14" />
          <span>{{ loginError }}</span>
        </div>

        <button
          type="submit"
          class="btn btn-primary auth-submit"
          :disabled="submitting || lockRemaining > 0"
          data-testid="login-submit"
        >
          {{ submitting ? '登录中…' : lockRemaining > 0 ? `已锁定（${lockText}）` : '登录' }}
        </button>
      </form>

      <div class="auth-security">
        <div class="auth-security-row"><Icon name="lock" :size="12" /><span>连续输错 5 次密码将锁定 15 分钟</span></div>
        <div class="auth-security-row"><Icon name="shield" :size="12" /><span>停用账号请联系超级管理员启用</span></div>
        <div class="auth-security-row"><Icon name="doc" :size="12" /><span>登录记录会写入操作日志</span></div>
      </div>
    </div>
  </div>
</template>
