<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue';
import Icon from '../components/Icon.vue';
import {
  createAccount,
  disableAccount,
  enableAccount,
  getAccount,
  listAccounts,
  resetAccountPassword,
  unlockAccount,
  updateAccount,
} from '../api/settings';
import { ApiClientError } from '../api/client';
import type { AdminAccountItem, RoleItem } from '../api/types';
import { listRoles } from '../api/settings';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { navigate, route } from '../router';
import { formatFullTime } from '../utils/format';
import { sanitizeMerchantMessage } from '../utils/merchantError';
import {
  DISABLE_REASON_OPTIONS,
  generateStrongPassword,
  isAccountLocked,
  isValidPhone,
  lockRemainingSeconds,
  passwordChecks,
  PASSWORD_RULE_TEXT,
  validateAccountFields,
} from '../utils/settings';

const roles = ref<RoleItem[]>([]);
const assignableRoles = computed(() => roles.value.filter((r) => !r.is_system));
const items = ref<AdminAccountItem[]>([]);
const total = ref(0);
const page = ref(1);
const pageSize = 10;
const loading = ref(false);
const loadError = ref('');
const nowMs = ref(Date.now());

const filters = reactive({
  keyword: String(route.query.keyword || ''),
  role_id: route.query.role_id ? String(route.query.role_id) : '',
  status: route.query.status !== undefined && route.query.status !== '' ? Number(route.query.status) : ('' as number | ''),
});

const totalPages = computed(() => Math.max(1, Math.ceil(total.value / pageSize)));
const canWrite = computed(() => session.canRoleWrite);
const isSuper = computed(() => Boolean(session.isSuperAdmin));

let clockTimer: ReturnType<typeof setInterval> | null = null;

onMounted(() => {
  clockTimer = setInterval(() => {
    nowMs.value = Date.now();
  }, 1000);
  void loadRoles();
  void loadList();
});

onBeforeUnmount(() => {
  if (clockTimer) clearInterval(clockTimer);
});

watch(
  () => route.fullKey,
  () => {
    if (route.path !== '/admin/settings/account') return;
    const nextRole = route.query.role_id ? String(route.query.role_id) : '';
    const nextKeyword = String(route.query.keyword || '');
    if (nextRole !== filters.role_id || nextKeyword !== filters.keyword) {
      filters.role_id = nextRole;
      filters.keyword = nextKeyword;
      page.value = 1;
      void loadList();
    }
  },
);

async function loadRoles(): Promise<void> {
  try {
    const res = await listRoles();
    roles.value = res.items;
  } catch {
    // 角色下拉加载失败时列表仍可浏览
  }
}

async function loadList(): Promise<void> {
  loading.value = true;
  loadError.value = '';
  try {
    const rawKeyword = filters.keyword.trim();
    // 后端 keyword 对 11 位纯数字同时叠加 phone_hash 与脱敏串 ILIKE；统一转为脱敏格式精确匹配
    const keywordParam = isValidPhone(rawKeyword)
      ? `${rawKeyword.slice(0, 3)}****${rawKeyword.slice(7)}`
      : rawKeyword || undefined;
    const res = await listAccounts({
      keyword: keywordParam,
      role_id: filters.role_id === '' ? '' : Number(filters.role_id),
      status: filters.status,
      page: page.value,
      page_size: pageSize,
    });
    items.value = res.items;
    total.value = res.total;
    if (res.items.length === 0 && page.value > 1) {
      page.value = Math.max(1, Math.ceil(res.total / pageSize));
      await loadList();
    }
  } catch (err) {
    loadError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '列表加载失败') : '列表加载失败';
  } finally {
    loading.value = false;
  }
}

function applyFilters(): void {
  page.value = 1;
  void loadList();
}

function resetFilters(): void {
  filters.keyword = '';
  filters.role_id = '';
  filters.status = '';
  applyFilters();
}

function goPage(next: number): void {
  if (next < 1 || next > totalPages.value || next === page.value) return;
  page.value = next;
  void loadList();
}

function accountStatus(item: AdminAccountItem): { label: string; cls: string } {
  if (item.status !== 1) return { label: '已停用', cls: 'chip-red' };
  if (isAccountLocked(item.locked_until, nowMs.value)) return { label: '锁定中', cls: 'chip-amber' };
  return { label: '正常', cls: 'chip-green' };
}

function lockCountdownLabel(item: AdminAccountItem): string {
  const sec = lockRemainingSeconds(item.locked_until, nowMs.value);
  const mm = String(Math.floor(sec / 60)).padStart(2, '0');
  const ss = String(sec % 60).padStart(2, '0');
  return `${mm}:${ss}`;
}

function disableBlockReason(item: AdminAccountItem): string {
  if (item.is_super) return '唯一超级管理员不可停用';
  if (item.id === session.user?.id) return '不可停用自己的账号';
  return '';
}

// ---------------- 新建 / 编辑弹层 ----------------

const formModal = reactive({
  open: false,
  mode: 'create' as 'create' | 'edit',
  targetId: 0,
  targetIsSuper: false,
  submitting: false,
  phoneExists: false,
  existingAccountId: 0 as number,
  existingAccountStatus: 1 as number,
  banner: '',
});
const form = reactive({ name: '', phone: '', role_id: 0, password: '', remark: '' });
const selectedRoleCode = computed(() => assignableRoles.value.find((r) => r.id === form.role_id)?.code || '');
const formErrors = reactive<Record<string, string>>({});
const showFormPassword = ref(false);

function clearFormErrors(): void {
  for (const k of Object.keys(formErrors)) delete formErrors[k];
  formModal.banner = '';
  formModal.phoneExists = false;
}

function openCreate(): void {
  if (!canWrite.value) return;
  clearFormErrors();
  formModal.open = true;
  formModal.mode = 'create';
  formModal.targetId = 0;
  formModal.targetIsSuper = false;
  form.name = '';
  form.phone = '';
  form.role_id = assignableRoles.value[0]?.id || 0;
  form.password = generateStrongPassword(12);
  form.remark = '';
  showFormPassword.value = false;
}

function openEdit(item: AdminAccountItem): void {
  if (!canWrite.value) return;
  clearFormErrors();
  formModal.open = true;
  formModal.mode = 'edit';
  formModal.targetId = item.id;
  formModal.targetIsSuper = item.is_super;
  form.name = item.name;
  form.phone = item.phone_masked;
  form.role_id = item.role_id;
  form.password = '';
  form.remark = item.remark || '';
}

async function submitForm(): Promise<void> {
  if (formModal.submitting) return;
  clearFormErrors();
  const local = validateAccountFields(
    {
      name: form.name,
      phone: form.phone,
      password: formModal.mode === 'create' ? form.password : '',
      remark: form.remark,
    },
    { requirePhone: formModal.mode === 'create' },
  );
  if (formModal.mode === 'create' && !form.password) local.password = '请设置初始密码或点击随机生成';
  if (formModal.mode === 'create' && !form.role_id) local.role_id = '请选择角色';
  Object.assign(formErrors, local);
  if (Object.keys(local).length > 0) return;

  formModal.submitting = true;
  try {
    if (formModal.mode === 'create') {
      await createAccount({
        name: form.name.trim(),
        phone: form.phone.trim(),
        role_id: form.role_id,
        password: form.password,
        remark: form.remark.trim() || undefined,
      });
      formModal.open = false;
      page.value = 1;
      showToast('子账号已创建，请线下告知初始密码，首次登录需修改密码');
    } else {
      await updateAccount(formModal.targetId, {
        name: form.name.trim(),
        ...(formModal.targetIsSuper ? {} : { role_id: form.role_id }),
        remark: form.remark.trim(),
      });
      formModal.open = false;
      showToast('子账号资料已保存；角色变更下一次请求即生效');
    }
    await loadList();
  } catch (err) {
    if (err instanceof ApiClientError) {
      if (err.code === 'PHONE_EXISTS') {
        formErrors.phone = '该手机号已存在（停用账号手机号亦不释放）';
        formModal.phoneExists = true;
        formModal.existingAccountId = Number(err.details?.existing_account_id || 0);
        formModal.existingAccountStatus = Number(err.details?.existing_status ?? 1);
      } else if (err.field) {
        formErrors[err.field] = sanitizeMerchantMessage(err.message, '字段校验未通过');
      } else {
        formModal.banner = sanitizeMerchantMessage(err.message, '提交失败，请稍后重试');
      }
    } else {
      formModal.banner = '提交失败，请检查网络后重试';
    }
  } finally {
    formModal.submitting = false;
  }
}

async function goEnableExisting(): Promise<void> {
  const id = formModal.existingAccountId;
  formModal.open = false;
  if (!id) {
    applyFilters();
    return;
  }
  try {
    const existing = await getAccount(id);
    filters.keyword = existing.phone_masked;
    filters.role_id = '';
    filters.status = '';
    page.value = 1;
    await loadList();
    if (existing.status !== 1) openEnable(existing);
    else showToast(`该账号「${existing.name}」当前为正常状态，已为你定位`);
  } catch {
    applyFilters();
  }
}

// ---------------- 停用 / 启用 / 重置 / 解锁 ----------------

const disableModal = reactive({ open: false, item: null as AdminAccountItem | null, reason: DISABLE_REASON_OPTIONS[0], note: '', error: '', submitting: false });
const enableModal = reactive({ open: false, item: null as AdminAccountItem | null, error: '', submitting: false });
const resetModal = reactive({ open: false, item: null as AdminAccountItem | null, password: '', error: '', showPwd: false, submitting: false });
const unlockModal = reactive({ open: false, item: null as AdminAccountItem | null, reason: '', error: '', submitting: false });

function openDisable(item: AdminAccountItem): void {
  if (!canWrite.value) return;
  if (disableBlockReason(item)) {
    showToast(disableBlockReason(item));
    return;
  }
  Object.assign(disableModal, { open: true, item, reason: DISABLE_REASON_OPTIONS[0], note: '', error: '', submitting: false });
}

function openEnable(item: AdminAccountItem): void {
  if (!canWrite.value) return;
  Object.assign(enableModal, { open: true, item, error: '', submitting: false });
}

function openReset(item: AdminAccountItem): void {
  if (!canWrite.value) return;
  Object.assign(resetModal, {
    open: true,
    item,
    password: generateStrongPassword(12),
    error: '',
    showPwd: false,
    submitting: false,
  });
}

function openUnlock(item: AdminAccountItem): void {
  if (!canWrite.value) return;
  Object.assign(unlockModal, { open: true, item, reason: '', error: '', submitting: false });
}

async function confirmDisable(): Promise<void> {
  if (!disableModal.item) return;
  if (!disableModal.reason.trim()) {
    disableModal.error = '请选择停用原因';
    return;
  }
  disableModal.submitting = true;
  disableModal.error = '';
  try {
    await disableAccount(disableModal.item.id, disableModal.reason, disableModal.note.trim() || undefined);
    disableModal.open = false;
    showToast('账号已停用，其全部会话已立即失效');
    await loadList();
  } catch (err) {
    disableModal.error = err instanceof Error ? sanitizeMerchantMessage(err.message, '停用失败') : '停用失败';
  } finally {
    disableModal.submitting = false;
  }
}

async function confirmEnable(): Promise<void> {
  if (!enableModal.item) return;
  enableModal.submitting = true;
  enableModal.error = '';
  try {
    await enableAccount(enableModal.item.id);
    enableModal.open = false;
    showToast('账号已启用，可重新登录');
    await loadList();
  } catch (err) {
    enableModal.error = err instanceof Error ? sanitizeMerchantMessage(err.message, '启用失败') : '启用失败';
  } finally {
    enableModal.submitting = false;
  }
}

async function confirmReset(): Promise<void> {
  if (!resetModal.item) return;
  if (!passwordChecks(resetModal.password).valid) {
    resetModal.error = PASSWORD_RULE_TEXT;
    return;
  }
  resetModal.submitting = true;
  resetModal.error = '';
  try {
    await resetAccountPassword(resetModal.item.id, resetModal.password);
    resetModal.open = false;
    resetModal.password = '';
    showToast('已重置，请线下告知本人；新密码首次登录需强制修改');
    await loadList();
  } catch (err) {
    resetModal.error = err instanceof Error ? sanitizeMerchantMessage(err.message, '重置失败') : '重置失败';
  } finally {
    resetModal.submitting = false;
  }
}

async function confirmUnlock(): Promise<void> {
  if (!unlockModal.item) return;
  if (!unlockModal.reason.trim()) {
    unlockModal.error = '请填写解锁原因（不超过 100 字）';
    return;
  }
  unlockModal.submitting = true;
  unlockModal.error = '';
  try {
    await unlockAccount(unlockModal.item.id, unlockModal.reason.trim());
    unlockModal.open = false;
    showToast('账号已解锁，失败计数已清零');
    await loadList();
  } catch (err) {
    unlockModal.error = err instanceof Error ? sanitizeMerchantMessage(err.message, '解锁失败') : '解锁失败';
  } finally {
    unlockModal.submitting = false;
  }
}
</script>

<template>
  <section class="page" data-testid="settings-account-page">
    <Teleport to="#admin-top-actions" defer>
      <button
        v-if="isSuper"
        type="button"
        class="btn btn-secondary"
        data-testid="self-reset-entry"
        @click="navigate('/admin/settings/self-reset')"
      >
        自助重置
      </button>
      <button
          type="button"
          class="btn btn-primary"
          :disabled="!canWrite"
          :title="canWrite ? '' : '当前账号无角色配置权限'"
          data-testid="account-create-btn"
          @click="openCreate"
        >
          <Icon name="plus" :size="14" />新建子账号
        </button>
    </Teleport>

    <div v-if="!canWrite" class="notice notice-amber" style="margin-bottom:16px" data-testid="account-readonly-notice">
      <Icon name="lock" :size="14" />
      <span>当前账号没有角色配置权限，仅可查看子账号列表，所有写操作按钮已禁用。</span>
    </div>

    <div class="card">
      <div class="filter-bar" style="border-bottom:1px solid var(--line)">
        <div class="field is-grow">
          <label>关键词</label>
          <input v-model="filters.keyword" class="input" placeholder="姓名 / 手机号 / 脱敏号" data-testid="account-keyword" @keyup.enter="applyFilters" />
        </div>
        <div class="field">
          <label>角色</label>
          <select :key="'role-filter-' + roles.length" v-model="filters.role_id" class="select" data-testid="account-filter-role">
            <option value="">全部角色</option>
            <option v-for="r in roles" :key="r.id" :value="String(r.id)">{{ r.name }}</option>
          </select>
        </div>
        <div class="field">
          <label>状态</label>
          <select v-model="filters.status" class="select" data-testid="account-filter-status">
            <option value="">全部状态</option>
            <option :value="1">正常</option>
            <option :value="0">停用</option>
          </select>
        </div>
        <div style="display:flex;gap:8px">
          <button type="button" class="btn btn-secondary" data-testid="account-filter-submit" @click="applyFilters">查询</button>
          <button type="button" class="btn btn-secondary" data-testid="account-filter-reset" @click="resetFilters">重置</button>
        </div>
      </div>

      <div v-if="loadError" class="alert-banner" data-testid="account-load-error">
        <Icon name="alert" :size="14" />
        <span>{{ loadError }}</span>
        <button type="button" class="btn-link" style="margin-left:auto" @click="loadList">重试</button>
      </div>

      <div v-if="loading" class="card-body" data-testid="account-loading">
        <div v-for="i in 5" :key="i" class="skeleton" style="height:44px;margin-bottom:10px"></div>
      </div>

      <div v-else-if="items.length === 0" class="empty-state" data-testid="account-empty">
        <div class="empty-icon"><Icon name="user" :size="28" /></div>
        <div class="empty-title">没有匹配的子账号</div>
        <div class="empty-desc">可清除筛选条件，或新建后台子账号</div>
        <div style="display:flex;gap:10px;justify-content:center">
          <button type="button" class="btn btn-secondary" @click="resetFilters">清除筛选</button>
          <button v-if="canWrite" type="button" class="btn btn-primary" @click="openCreate">新建子账号</button>
        </div>
      </div>

      <div v-else class="tbl-wrap">
        <table class="tbl" data-testid="account-table">
          <thead>
            <tr>
              <th style="width:166px">姓名 / 标识</th>
              <th style="width:132px">手机号（脱敏）</th>
              <th style="width:136px">角色</th>
              <th style="width:124px">状态</th>
              <th style="width:180px">最近登录</th>
              <th style="width:190px">备注</th>
              <th class="th-right" style="width:214px">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="item in items" :key="item.id" :data-account-id="item.id" :data-phone-masked="item.phone_masked">
              <td>
                <div style="display:flex;align-items:center;gap:6px">
                  <span class="cell-name-strong">{{ item.name }}</span>
                  <span v-if="item.is_super" class="chip chip-blue">超级管理员</span>
                </div>
                <div v-if="item.must_change_password" class="cell-sub">下次登录需改密</div>
              </td>
              <td class="mono num" style="font-size:12px">{{ item.phone_masked }}</td>
              <td>
                <div>{{ item.role_name }}</div>
                <div class="cell-sub mono">{{ item.role_code }}</div>
              </td>
              <td>
                <span class="chip" :class="accountStatus(item).cls"><span class="dot"></span>{{ accountStatus(item).label }}</span>
                <div v-if="accountStatus(item).label === '锁定中'" class="cell-sub num" :data-testid="`lock-remain-${item.id}`">
                  剩余 {{ lockCountdownLabel(item) }}
                </div>
                <div v-else-if="item.failed_count > 0 && item.status === 1" class="cell-sub num">连续失败 {{ item.failed_count }} 次</div>
              </td>
              <td>
                <div class="num">{{ formatFullTime(item.last_login_at) }}</div>
                <div class="cell-sub mono">{{ item.last_login_ip || '—' }}</div>
              </td>
              <td>
                <div class="ellipsis" style="max-width:180px" :title="item.remark || ''">{{ item.remark || '—' }}</div>
                <div v-if="item.status !== 1 && item.disabled_reason" class="cell-sub" :title="item.disabled_reason">
                  原因：{{ item.disabled_reason }}
                </div>
              </td>
              <td class="td-right">
                <div class="row-actions" style="justify-content:flex-end;flex-wrap:nowrap">
                  <button type="button" class="btn-link" :disabled="!canWrite" :data-action="'edit'" @click="openEdit(item)">编辑</button>
                  <span :title="disableBlockReason(item)" style="display:inline-flex">
                    <button
                      v-if="item.status === 1"
                      type="button"
                      class="btn-link danger"
                      data-action="disable"
                      :disabled="!canWrite || Boolean(disableBlockReason(item))"
                      @click="openDisable(item)"
                    >
                      停用
                    </button>
                    <button
                      v-else
                      type="button"
                      class="btn-link"
                      data-action="enable"
                      :disabled="!canWrite"
                      @click="openEnable(item)"
                    >
                      启用
                    </button>
                  </span>
                  <button type="button" class="btn-link" data-action="reset-password" :disabled="!canWrite" @click="openReset(item)">重置密码</button>
                  <button
                    v-if="isAccountLocked(item.locked_until, nowMs)"
                    type="button"
                    class="btn-link"
                    data-action="unlock"
                    :disabled="!canWrite"
                    @click="openUnlock(item)"
                  >
                    解锁
                  </button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div class="table-foot">
        <span>共 <b class="num">{{ total }}</b> 个账号 · 第 <b class="num">{{ page }}</b> / {{ totalPages }} 页</span>
        <div style="display:flex;gap:8px;align-items:center">
          <button type="button" class="btn btn-sm btn-secondary" :disabled="page <= 1 || loading" data-testid="account-prev-page" @click="goPage(page - 1)">上一页</button>
          <button type="button" class="btn btn-sm btn-secondary" :disabled="page >= totalPages || loading" data-testid="account-next-page" @click="goPage(page + 1)">下一页</button>
        </div>
      </div>
    </div>

    <!-- 新建 / 编辑子账号 -->
    <div v-if="formModal.open" class="modal-mask" data-testid="account-form-modal">
      <div v-focus-trap="() => { if (!formModal.submitting) formModal.open = false; }" class="dialog" role="dialog" aria-modal="true" :aria-label="formModal.mode === 'create' ? '新建子账号' : '编辑子账号'">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">{{ formModal.mode === 'create' ? '新建子账号' : '编辑子账号' }}</div>
            <div class="dialog-sub">{{ formModal.mode === 'create' ? '新账号首次登录需修改密码，仅可分配非超级管理员角色。' : '手机号不可修改；变更角色后下一次操作按新权限生效。' }}</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" :disabled="formModal.submitting" @click="formModal.open = false">
            <Icon name="close" :size="12" />
          </button>
        </div>
        <div class="dialog-body">
          <div v-if="formModal.banner" class="auth-error" data-testid="account-form-banner"><Icon name="alert" :size="14" /><span>{{ formModal.banner }}</span></div>

          <div class="field">
            <label>姓名<span class="req">*</span><span class="hint">2–20 个字</span></label>
            <input v-model="form.name" class="input" :class="{ 'is-error': formErrors.name }" maxlength="20" placeholder="请输入真实姓名" data-testid="account-name" />
            <div v-if="formErrors.name" class="field-error" data-testid="account-name-error">{{ formErrors.name }}</div>
          </div>

          <div class="field">
            <label>手机号<span class="req">*</span></label>
            <input
              v-if="formModal.mode === 'create'"
              v-model="form.phone"
              class="input mono"
              :class="{ 'is-error': formErrors.phone }"
              maxlength="11"
              placeholder="11 位手机号（用于登录）"
              data-testid="account-phone"
            />
            <div v-else class="readonly-line mono">{{ form.phone }}（手机号不可修改）</div>
            <div v-if="formErrors.phone" class="field-error" data-testid="account-phone-error">{{ formErrors.phone }}</div>
            <div v-if="formModal.phoneExists" style="margin-top:6px" data-testid="account-phone-exists-actions">
              <button type="button" class="btn btn-sm btn-secondary" data-testid="goto-enable-existing" @click="goEnableExisting">
                {{ formModal.existingAccountStatus !== 1 ? '去启用原账号' : '定位原账号' }}
              </button>
            </div>
          </div>

          <div class="field">
            <label>角色<span class="req">*</span></label>
            <select v-model="form.role_id" class="select" :disabled="formModal.targetIsSuper" :class="{ 'is-error': formErrors.role_id }" data-testid="account-role">
              <option :value="0" disabled>请选择角色</option>
              <option v-for="r in assignableRoles" :key="r.id" :value="r.id">{{ r.name }}</option>
            </select>
            <div v-if="selectedRoleCode && !formModal.targetIsSuper" class="field-hint">角色标识（仅用于权限配置）：{{ selectedRoleCode }}</div>
            <div v-if="formModal.targetIsSuper" class="field-hint">唯一超级管理员不可降级或改派角色。</div>
            <div v-if="formErrors.role_id" class="field-error">{{ formErrors.role_id }}</div>
          </div>

          <div v-if="formModal.mode === 'create'" class="field">
            <label>初始密码<span class="req">*</span></label>
            <div style="display:flex;gap:8px">
              <input
                v-model="form.password"
                :type="showFormPassword ? 'text' : 'password'"
                class="input mono"
                :class="{ 'is-error': formErrors.password }"
                placeholder="8–20 位，含大小写字母与数字"
                data-testid="account-password"
              />
              <button type="button" class="btn btn-sm btn-secondary" style="height:36px" data-testid="account-gen-password" @click="form.password = generateStrongPassword(12)">随机生成</button>
              <button type="button" class="btn btn-sm btn-secondary" style="height:36px" @click="showFormPassword = !showFormPassword">{{ showFormPassword ? '隐藏' : '显示' }}</button>
            </div>
            <div class="field-hint">初始密码仅本次显示，请线下告知本人并提醒首次登录修改。</div>
            <div v-if="formErrors.password" class="field-error" data-testid="account-password-error">{{ formErrors.password }}</div>
          </div>

          <div class="field">
            <label>备注<span class="counter">{{ form.remark.length }}/100</span></label>
            <input v-model="form.remark" class="input" maxlength="100" placeholder="选填，不超过 100 字" data-testid="account-remark" />
            <div v-if="formErrors.remark" class="field-error">{{ formErrors.remark }}</div>
          </div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="formModal.submitting" @click="formModal.open = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="formModal.submitting" data-testid="account-save" @click="submitForm">
            {{ formModal.submitting ? '提交中…' : '确认保存' }}
          </button>
        </div>
      </div>
    </div>

    <!-- 停用 -->
    <div v-if="disableModal.open && disableModal.item" class="modal-mask" data-testid="account-disable-modal">
      <div v-focus-trap="() => { if (!disableModal.submitting) disableModal.open = false; }" class="dialog" role="dialog" aria-modal="true" aria-label="停用子账号">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">停用子账号</div>
            <div class="dialog-sub">将停用「{{ disableModal.item.name }}」（{{ disableModal.item.phone_masked }}），其全部会话立即失效。</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="disableModal.open = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="field">
            <label>停用原因<span class="req">*</span></label>
            <select v-model="disableModal.reason" class="select" data-testid="disable-reason">
              <option v-for="r in DISABLE_REASON_OPTIONS" :key="r" :value="r">{{ r }}</option>
            </select>
          </div>
          <div class="field">
            <label>补充说明<span class="counter">{{ disableModal.note.length }}/100</span></label>
            <input v-model="disableModal.note" class="input" maxlength="100" placeholder="选填，说明将记录到操作日志" data-testid="disable-note" />
          </div>
          <div v-if="disableModal.error" class="auth-error" data-testid="disable-error"><Icon name="alert" :size="14" /><span>{{ disableModal.error }}</span></div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="disableModal.submitting" @click="disableModal.open = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="disableModal.submitting" data-testid="disable-submit" @click="confirmDisable">
            {{ disableModal.submitting ? '处理中…' : '确认停用' }}
          </button>
        </div>
      </div>
    </div>

    <!-- 启用 -->
    <div v-if="enableModal.open && enableModal.item" class="modal-mask" data-testid="account-enable-modal">
      <div v-focus-trap="() => { if (!enableModal.submitting) enableModal.open = false; }" class="dialog" role="dialog" aria-modal="true" aria-label="启用子账号">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">启用子账号</div>
            <div class="dialog-sub">启用「{{ enableModal.item.name }}」（{{ enableModal.item.phone_masked }}）后可重新登录，角色与历史日志不变。</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="enableModal.open = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="notice"><Icon name="info" :size="14" /><span>启用后将清除失败计数与锁定状态。账号原密码保持不变（除非已被重置）。</span></div>
          <div v-if="enableModal.error" class="auth-error" data-testid="enable-error"><span>{{ enableModal.error }}</span></div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="enableModal.submitting" @click="enableModal.open = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="enableModal.submitting" data-testid="enable-submit" @click="confirmEnable">确认启用</button>
        </div>
      </div>
    </div>

    <!-- 重置密码 -->
    <div v-if="resetModal.open && resetModal.item" class="modal-mask" data-testid="account-reset-modal">
      <div v-focus-trap="() => { if (!resetModal.submitting) resetModal.open = false; }" class="dialog" role="dialog" aria-modal="true" aria-label="重置密码">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">重置密码</div>
            <div class="dialog-sub">重置「{{ resetModal.item.name }}」（{{ resetModal.item.phone_masked }}）的登录密码</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="resetModal.open = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="field">
            <label>新初始密码<span class="req">*</span></label>
            <div style="display:flex;gap:8px">
              <input v-model="resetModal.password" :type="resetModal.showPwd ? 'text' : 'password'" class="input mono" data-testid="reset-password-input" />
              <button type="button" class="btn btn-sm btn-secondary" style="height:36px" @click="resetModal.password = generateStrongPassword(12)">随机生成</button>
              <button type="button" class="btn btn-sm btn-secondary" style="height:36px" @click="resetModal.showPwd = !resetModal.showPwd">{{ resetModal.showPwd ? '隐藏' : '显示' }}</button>
            </div>
            <div class="field-hint">8–20 位，需包含大小写字母和数字；重置后请线下告知本人，首次登录需修改密码。</div>
          </div>
          <div class="notice notice-amber"><Icon name="alert" :size="14" /><span>重置后该账号全部旧会话立即失效，下次登录必须修改密码。</span></div>
          <div v-if="resetModal.error" class="auth-error" data-testid="reset-password-error"><span>{{ resetModal.error }}</span></div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="resetModal.submitting" @click="resetModal.open = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="resetModal.submitting" data-testid="reset-password-submit" @click="confirmReset">确认重置</button>
        </div>
      </div>
    </div>

    <!-- 解锁 -->
    <div v-if="unlockModal.open && unlockModal.item" class="modal-mask" data-testid="account-unlock-modal">
      <div v-focus-trap="() => { if (!unlockModal.submitting) unlockModal.open = false; }" class="dialog" role="dialog" aria-modal="true" aria-label="解锁账号">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">解锁账号</div>
            <div class="dialog-sub">解锁「{{ unlockModal.item.name }}」（{{ unlockModal.item.phone_masked }}）并清零失败计数</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="unlockModal.open = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="field">
            <label>解锁原因<span class="req">*</span></label>
            <input v-model="unlockModal.reason" class="input" maxlength="100" placeholder="必填，例如：本人申请核实身份后解锁" data-testid="unlock-reason" />
          </div>
          <div v-if="unlockModal.error" class="auth-error" data-testid="unlock-error"><span>{{ unlockModal.error }}</span></div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="unlockModal.submitting" @click="unlockModal.open = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="unlockModal.submitting" data-testid="unlock-submit" @click="confirmUnlock">确认解锁</button>
        </div>
      </div>
    </div>
  </section>
</template>
