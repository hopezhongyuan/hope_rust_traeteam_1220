<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { marketingApi, type CouponTemplateItem } from '../../api/marketing';
import { listAdminUsers, type AdminUserItem } from '../../api/users';
import { marketingErrorMessage } from '../../utils/marketing';
import { parseUserIds } from '../../utils/marketing';
import { sanitizeMerchantMessage } from '../../utils/merchantError';
import { session } from '../../stores/session';

const props = defineProps<{ open: boolean; coupon: CouponTemplateItem | null }>();
const emit = defineEmits<{ close: []; granted: [] }>();

const target = ref<'users' | 'all'>('users');
const userIdsRaw = ref('');
const remark = ref('');
const saving = ref(false);
const error = ref('');
const successText = ref('');

const canSubmit = computed(() => Boolean(props.coupon) && !saving.value);

const pickerKeyword = ref('');
const pickerLoading = ref(false);
const pickerError = ref('');
const pickerUsers = ref<AdminUserItem[]>([]);
const pickerSearched = ref(false);
const pickedIds = computed(() => {
  try {
    return new Set(parseUserIds(userIdsRaw.value).ids);
  } catch {
    return new Set<number>();
  }
});

async function searchUsers(): Promise<void> {
  if (pickerLoading.value) return;
  pickerLoading.value = true;
  pickerError.value = '';
  if (!session.hasPermission('user:read')) {
    pickerUsers.value = [];
    pickerError.value = '当前账号没有查看用户列表的权限，请直接填写用户编号。';
    pickerLoading.value = false;
    pickerSearched.value = true;
    return;
  }
  try {
    const res = await listAdminUsers({ keyword: pickerKeyword.value.trim(), page: 1, page_size: 10 });
    pickerUsers.value = res.items;
  } catch (err) {
    pickerUsers.value = [];
    pickerError.value = err instanceof Error
      ? sanitizeMerchantMessage(err.message, '用户列表加载失败，可直接填写用户编号')
      : '用户列表加载失败，可直接填写用户编号';
  } finally {
    pickerLoading.value = false;
    pickerSearched.value = true;
  }
}

function togglePickedUser(user: AdminUserItem): void {
  const ids = parseUserIds(userIdsRaw.value).ids;
  const next = new Set(ids);
  if (next.has(user.id)) next.delete(user.id);
  else next.add(user.id);
  userIdsRaw.value = Array.from(next).join(', ');
}

watch(() => props.open, (open) => {
  if (open) {
    target.value = 'users';
    userIdsRaw.value = '';
    remark.value = '';
    error.value = '';
    successText.value = '';
    pickerKeyword.value = '';
    pickerUsers.value = [];
    pickerError.value = '';
    pickerSearched.value = false;
    void searchUsers();
  }
});

async function submit() {
  if (!props.coupon || saving.value) return;
  error.value = '';
  successText.value = '';
  let ids: number[] | undefined;
  if (target.value === 'users') {
    const parsed = parseUserIds(userIdsRaw.value);
    if (parsed.error) {
      error.value = parsed.error;
      return;
    }
    ids = parsed.ids;
  }
  saving.value = true;
  try {
    const res = await marketingApi.grantCoupon(props.coupon.id, { target: target.value, user_ids: ids, remark: remark.value.trim() || undefined });
    successText.value = `发放完成：成功 ${res.granted} 张${res.skipped ? `，跳过已达限领 ${res.skipped} 人` : ''}`;
    emit('granted');
  } catch (err) {
    error.value = marketingErrorMessage(err, '发放失败');
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <div v-if="open && coupon" class="modal-mask" data-testid="grant-modal" @click.self="emit('close')">
    <div v-focus-trap="() => { if (!saving) emit('close'); }" class="dialog" role="dialog" aria-modal="true" aria-labelledby="grant-dialog-title">
      <div class="dialog-head">
        <div>
          <div id="grant-dialog-title" class="dialog-title">定向发放 · {{ coupon.name }}</div>
          <div class="dialog-sub">面额 ¥{{ (coupon.amount / 100).toFixed(2) }} · 已发 {{ coupon.issued_qty }}/{{ coupon.total_qty }} · 每人限领 {{ coupon.per_user_limit }} 张</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" @click="emit('close')">×</button>
      </div>
      <div class="dialog-body">
        <div class="field">
          <label>发放对象</label>
          <div class="mkt-radio-row">
            <label><input v-model="target" type="radio" value="users" data-testid="grant-target-users" />指定用户 ID</label>
            <label><input v-model="target" type="radio" value="all" data-testid="grant-target-all" />全部启用用户（自动跳过已达限领者）</label>
          </div>
          <div class="field-hint">可选择指定用户或全部启用用户；已达每人限领数量的用户会自动跳过。</div>
        </div>
        <div v-if="target === 'users'" class="field">
          <label for="mkt-grant-user-ids">已选用户编号 *</label>
          <textarea id="mkt-grant-user-ids" v-model="userIdsRaw" class="textarea" rows="2" placeholder="从下方列表勾选，或直接输入用户编号（多个用逗号或空格分隔）" data-testid="grant-user-ids-input"></textarea>
          <div class="field-hint">可从用户列表勾选，也可直接填写用户编号；按标签或等级圈选用户为二期能力。</div>
          <div class="grant-user-picker" data-testid="grant-user-picker">
            <div style="display:flex;gap:8px;align-items:center">
              <input
                v-model="pickerKeyword"
                class="input"
                style="flex:1"
                placeholder="搜索昵称、手机号或用户编号"
                data-testid="grant-user-search-input"
                @keyup.enter="searchUsers"
              />
              <button type="button" class="btn btn-secondary btn-sm" :disabled="pickerLoading" data-testid="grant-user-search-btn" @click="searchUsers">
                {{ pickerLoading ? '搜索中…' : '搜索用户' }}
              </button>
            </div>
            <div v-if="pickerError" class="field-error" data-testid="grant-user-picker-error">{{ pickerError }}</div>
            <div v-else-if="pickerUsers.length" class="grant-user-list">
              <label v-for="u in pickerUsers" :key="u.id" class="grant-user-row" :data-testid="`grant-user-option-${u.id}`">
                <input type="checkbox" class="checkbox" :checked="pickedIds.has(u.id)" @change="togglePickedUser(u)" />
                <span class="cell-ellipsis">{{ u.nickname || '未设置昵称' }}</span>
                <span class="hint num">{{ u.user_no }} · {{ u.phone_masked }}</span>
              </label>
            </div>
            <div v-else-if="pickerSearched && !pickerLoading" class="hint" data-testid="grant-user-empty">未找到匹配用户，请调整关键词或直接填写用户编号。</div>
          </div>
        </div>
        <div class="field">
          <label for="mkt-grant-remark">备注（选填）</label>
          <input id="mkt-grant-remark" v-model="remark" class="input" maxlength="100" placeholder="发放说明" data-testid="grant-remark-input" />
        </div>
        <div v-if="error" class="mkt-error-box" data-testid="grant-error">{{ error }}</div>
        <div v-if="successText" class="mkt-success-box" data-testid="grant-success">{{ successText }}</div>
      </div>
      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" @click="emit('close')">关闭</button>
        <button type="button" class="btn btn-primary" :disabled="!canSubmit" data-testid="grant-submit-btn" @click="submit">{{ saving ? '发放中…' : '确认发放' }}</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.grant-user-picker {
  margin-top: 8px;
}
.grant-user-list {
  margin-top: 6px;
  max-height: 168px;
  overflow-y: auto;
  border: 1px solid var(--line);
  border-radius: 8px;
}
.grant-user-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 10px;
  font-size: 12px;
  cursor: pointer;
}
.grant-user-row + .grant-user-row {
  border-top: 1px solid var(--line);
}
.grant-user-row .cell-ellipsis {
  flex: 1;
  min-width: 0;
}
</style>
