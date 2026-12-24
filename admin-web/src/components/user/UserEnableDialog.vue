<script setup lang="ts">
import Icon from '../Icon.vue';
import type { AdminUserItem } from '../../api/users';
import { formatPoints } from '../../utils/user';

withDefaults(
  defineProps<{
    open: boolean;
    user: AdminUserItem | null;
    loading?: boolean;
    serverError?: string;
  }>(),
  { loading: false, serverError: '' },
);

const emit = defineEmits<{ close: []; confirm: [] }>();
</script>

<template>
  <div v-if="open && user" class="modal-mask" @click.self="!loading && emit('close')">
    <div class="dialog" role="dialog" aria-modal="true" aria-label="启用账号" data-testid="user-enable-modal">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">启用账号</div>
          <div class="dialog-sub">{{ user.nickname }} · {{ user.user_no }} · 当前禁用</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" :disabled="loading" @click="emit('close')">
          <Icon name="close" :size="12" />
        </button>
      </div>

      <div class="dialog-body">
        <div class="notice" style="margin:0">
          <Icon name="check" :size="14" />
          <div>
            启用后用户可重新登录，积分 {{ formatPoints(user.points_balance) }} 分、余额 ¥{{ user.balance_yuan }} 与历史流水保持不变。该操作会写入审计日志。
          </div>
        </div>
        <div class="field">
          <label>操作人</label>
          <div class="readonly-line">当前登录管理员确认执行 · 恢复登录态需用户重新登录</div>
        </div>
        <div v-if="serverError" class="alert-banner" style="margin:0" data-testid="user-enable-error">
          <Icon name="alert" :size="14" /><div>{{ serverError }}</div>
        </div>
      </div>

      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="user-enable-cancel" @click="emit('close')">取消</button>
        <button type="button" class="btn btn-primary" :disabled="loading" data-testid="user-enable-submit" @click="emit('confirm')">
          {{ loading ? '启用中…' : '确认启用' }}
        </button>
      </div>
    </div>
  </div>
</template>
