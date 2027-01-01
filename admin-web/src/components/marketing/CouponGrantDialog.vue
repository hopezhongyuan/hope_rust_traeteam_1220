<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { marketingApi, type CouponTemplateItem } from '../../api/marketing';
import { marketingErrorMessage } from '../../utils/marketing';
import { parseUserIds } from '../../utils/marketing';

const props = defineProps<{ open: boolean; coupon: CouponTemplateItem | null }>();
const emit = defineEmits<{ close: []; granted: [] }>();

const target = ref<'users' | 'all'>('users');
const userIdsRaw = ref('');
const remark = ref('');
const saving = ref(false);
const error = ref('');
const successText = ref('');

const canSubmit = computed(() => Boolean(props.coupon) && !saving.value);

watch(() => props.open, (open) => {
  if (open) {
    target.value = 'users';
    userIdsRaw.value = '';
    remark.value = '';
    error.value = '';
    successText.value = '';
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
          <label for="mkt-grant-user-ids">用户 ID 列表 *</label>
          <textarea id="mkt-grant-user-ids" v-model="userIdsRaw" class="textarea" rows="3" placeholder="例如：1001, 1002（多个 ID 用逗号或空格分隔）" data-testid="grant-user-ids-input"></textarea>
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
