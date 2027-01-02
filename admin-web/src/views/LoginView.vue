<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import { SessionApiError, openChangePassword, session } from '../stores/session';
import { navigateFull, route } from '../router';
import { formatCountdown, isValidPhone } from '../utils/settings';
import { defaultLandingPath } from '../utils/navigation';

import { sanitizeMerchantMessage } from '../utils/merchantError';
import { fetchPublicBrand, type ShopBrandProfile } from '../api/brand';
import {
  LOGIN_BRAND_SUBTITLE,
  LOGIN_CARD_SUBTITLE,
  LOGIN_OLD_SESSION_NOTICE,
  resolveLoginBrand,
} from '../utils/loginBrand';
import { loginExpiredNotice } from '../utils/sessionExpiry';

const phone = ref('');
const password = ref('');
const submitting = ref(false);
const phoneError = ref('');
const passwordError = ref('');
const loginError = ref('');
const loginErrorCode = ref('');
const lockRemaining = ref(0);
const publicBrand = ref<ShopBrandProfile | null>(null);
const brandLogoFailed = ref(false);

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
  // 登录页匿名读取公开品牌；未配置/失败/超时均回退默认标记与「HOPE 商城」，不阻塞登录
  void fetchPublicBrand().then((profile) => {
    if (profile) publicBrand.value = profile;
  });
});

onBeforeUnmount(() => {
  if (timer) clearInterval(timer);
});

const brandView = computed(() => resolveLoginBrand(publicBrand.value, { logoFailed: brandLogoFailed.value }));
const brandSubtitle = LOGIN_BRAND_SUBTITLE;
const cardSubtitle = LOGIN_CARD_SUBTITLE;

const expiredNotice = computed(() => loginExpiredNotice(route.query as Record<string, unknown>));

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
    <div class="auth-brand-head" data-testid="login-brand">
      <div class="auth-brand-mark" data-testid="login-brand-mark">
        <img
          :src="brandView.logoUrl"
          alt=""
          data-testid="login-brand-logo"
          @error="brandLogoFailed = true"
        />
      </div>
      <div>
        <div class="auth-brand-name" data-testid="login-brand-name">{{ brandView.name }}</div>
        <div class="auth-brand-sub">{{ brandSubtitle }}</div>
      </div>
    </div>

    <div class="auth-card">
      <h1 class="auth-card-title">账号密码登录</h1>
      <p class="auth-card-sub" data-testid="login-card-sub">{{ cardSubtitle }}</p>

      <div v-if="expiredNotice" class="auth-expired" style="margin-bottom:16px" data-testid="login-expired-notice">
        {{ expiredNotice }}
      </div>

      <div v-if="session.user && session.token" class="notice" style="margin-bottom:16px" data-testid="login-current-session">
        <Icon name="lock" :size="14" />
        <span>{{ LOGIN_OLD_SESSION_NOTICE }}</span>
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
