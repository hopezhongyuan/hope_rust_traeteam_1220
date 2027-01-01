<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import Icon from '../components/Icon.vue';
import {
  createRole,
  deleteRole,
  getPermissionTree,
  getRole,
  listRoles,
  saveRolePermissions,
  updateRole,
} from '../api/settings';
import { ApiClientError } from '../api/client';
import type { PermissionNode, RoleDetail, RoleItem } from '../api/types';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { navigate } from '../router';
import { formatFullTime } from '../utils/format';
import {
  allBusinessCodes,
  nodeCheckState,
  permissionChangeSummary,
  selectAllBusiness,
  toggleNodeSelection,
} from '../utils/settings';

import { sanitizeMerchantMessage } from '../utils/merchantError';
const roles = ref<RoleItem[]>([]);
const currentRole = ref<RoleDetail | null>(null);
const permTree = ref<PermissionNode[]>([]);
const treeTotal = ref(0);
const selectedCodes = ref<string[]>([]);

const listLoading = ref(false);
const detailLoading = ref(false);
const loadError = ref('');
const permKeyword = ref('');
const onlySelected = ref(false);
const collapsedGroups = ref<Set<string>>(new Set());
const savingPerm = ref(false);
const saveError = ref('');

const canRoleWrite = computed(() => session.canRoleWrite);
const isTreeLocked = computed(() => !canRoleWrite.value || !currentRole.value || currentRole.value.is_system);
const selectedSet = computed(() => new Set(selectedCodes.value));
const businessTotal = computed(() => allBusinessCodes(permTree.value).length);

const isDirty = computed(() => {
  if (!currentRole.value) return false;
  const a = [...selectedCodes.value].sort();
  const b = [...(currentRole.value.permission_codes || [])].sort();
  return JSON.stringify(a) !== JSON.stringify(b);
});

interface FilteredGroup {
  menu: PermissionNode;
  children: PermissionNode[];
}

const visibleGroups = computed<FilteredGroup[]>(() => {
  const kw = permKeyword.value.trim().toLowerCase();
  const groups: FilteredGroup[] = [];
  for (const node of permTree.value) {
    const menuMatches = Boolean(kw) && (node.name.toLowerCase().includes(kw) || node.code.toLowerCase().includes(kw));
    let children = (node.children || []).filter(
      (c) => !kw || menuMatches || c.name.toLowerCase().includes(kw) || c.code.toLowerCase().includes(kw),
    );
    if (onlySelected.value) children = children.filter((c) => selectedSet.value.has(c.code));
    if (onlySelected.value) {
      if (children.length > 0) groups.push({ menu: node, children });
      continue;
    }
    if (!kw || children.length > 0 || menuMatches) {
      groups.push({ menu: node, children });
    }
  }
  return groups;
});

function isGroupCollapsed(code: string): boolean {
  return !permKeyword.value.trim() && !onlySelected.value && collapsedGroups.value.has(code);
}

function toggleGroupCollapse(code: string): void {
  const next = new Set(collapsedGroups.value);
  if (next.has(code)) next.delete(code);
  else next.add(code);
  collapsedGroups.value = next;
}

function toggleGroupAll(group: FilteredGroup, checked: boolean): void {
  if (isTreeLocked.value) return;
  selectedCodes.value = toggleNodeSelection(group.menu, checked, selectedCodes.value);
}

function jumpToGroup(code: string): void {
  const next = new Set(collapsedGroups.value);
  next.delete(code);
  collapsedGroups.value = next;
  const el = document.querySelector(`[data-group-code="${code}"]`);
  if (el && typeof el.scrollIntoView === 'function') el.scrollIntoView({ behavior: 'smooth', block: 'start' });
}

function codeName(code: string): string {
  for (const node of permTree.value) {
    if (node.code === code) return node.name;
    const child = (node.children || []).find((c) => c.code === code);
    if (child) return child.name;
  }
  return code;
}

const selectionSummary = computed(() =>
  permissionChangeSummary(selectedCodes.value, permTree.value, currentRole.value?.permission_codes || []),
);
const unknownCodes = computed(() => selectionSummary.value.unknown);
const changeSummary = computed(() => ({
  added: selectionSummary.value.added.map(codeName),
  removed: selectionSummary.value.removed.map(codeName),
  unknown: selectionSummary.value.unknown,
  payload: selectionSummary.value.payload,
}));

onMounted(() => {
  void initPage();
});

async function initPage(): Promise<void> {
  listLoading.value = true;
  loadError.value = '';
  try {
    const [roleRes, treeRes] = await Promise.all([listRoles(), getPermissionTree()]);
    roles.value = roleRes.items;
    permTree.value = treeRes.items;
    treeTotal.value = treeRes.total;
    if (roleRes.items.length > 0) {
      const preferred = roleRes.items.find((r) => r.code === 'product_ops') || roleRes.items[0];
      await selectRole(preferred.id);
    }
  } catch (err) {
    loadError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '角色与权限加载失败') : '角色与权限加载失败';
  } finally {
    listLoading.value = false;
  }
}

async function reloadRolesOnly(): Promise<void> {
  const roleRes = await listRoles();
  roles.value = roleRes.items;
}

async function selectRole(id: number): Promise<void> {
  detailLoading.value = true;
  saveError.value = '';
  try {
    const detail = await getRole(id);
    currentRole.value = detail;
    selectedCodes.value = [...detail.permission_codes];
    permKeyword.value = '';
  } catch (err) {
    showToast(err instanceof Error ? sanitizeMerchantMessage(err.message, '加载角色详情失败') : '加载角色详情失败');
  } finally {
    detailLoading.value = false;
  }
}

async function onToggle(node: PermissionNode, checked: boolean): Promise<void> {
  if (isTreeLocked.value) return;
  selectedCodes.value = toggleNodeSelection(node, checked, selectedCodes.value);
}

function selectAll(): void {
  if (isTreeLocked.value) return;
  selectedCodes.value = selectAllBusiness(permTree.value);
}

function clearAll(): void {
  if (isTreeLocked.value) return;
  selectedCodes.value = [];
}

function resetSelected(): void {
  if (!currentRole.value || isTreeLocked.value) return;
  selectedCodes.value = [...currentRole.value.permission_codes];
  saveError.value = '';
}

async function onSavePermissions(): Promise<void> {
  if (!currentRole.value || isTreeLocked.value || savingPerm.value) return;
  saveError.value = '';
  if (unknownCodes.value.length > 0) {
    saveError.value = session.isSuperAdmin
      ? `存在未识别的权限码：${unknownCodes.value.join('、')}。这些权限项不在当前权限清单内，已阻止保存，请核对后再提交。`
      : '当前勾选包含系统未识别的权限项，已阻止保存，请联系超级管理员核对权限清单。';
    return;
  }
  savingPerm.value = true;
  const payload = selectionSummary.value.payload;
  try {
    const updated = await saveRolePermissions(currentRole.value.id, payload);
    currentRole.value = updated;
    selectedCodes.value = [...updated.permission_codes];
    await reloadRolesOnly();
    if (session.user && session.user.role_id === updated.id) {
      try {
        await session.fetchMe();
      } catch {
        // 会话若已被服务端新权限拒绝，401 拦截器会接管
      }
    }
    showToast(`已保存 ${updated.permission_codes.length} 个权限点`);
  } catch (err) {
    saveError.value = `${err instanceof Error ? sanitizeMerchantMessage(err.message, '保存失败') : '保存失败'}。已保留当前勾选状态，可点击重试。`;
  } finally {
    savingPerm.value = false;
  }
}

// ---------------- 新建 / 编辑角色 ----------------

const roleFormModal = reactive({
  open: false,
  mode: 'create' as 'create' | 'edit',
  submitting: false,
  banner: '',
});
const roleForm = reactive({ name: '', code: '', description: '' });
const roleFormErrors = reactive<Record<string, string>>({});

function openCreateRole(): void {
  if (!canRoleWrite.value) return;
  for (const k of Object.keys(roleFormErrors)) delete roleFormErrors[k];
  roleFormModal.mode = 'create';
  roleFormModal.open = true;
  roleFormModal.banner = '';
  roleForm.name = '';
  roleForm.code = '';
  roleForm.description = '';
}

function openEditRole(): void {
  if (!canRoleWrite.value || !currentRole.value || currentRole.value.is_system) return;
  for (const k of Object.keys(roleFormErrors)) delete roleFormErrors[k];
  roleFormModal.mode = 'edit';
  roleFormModal.open = true;
  roleFormModal.banner = '';
  roleForm.name = currentRole.value.name;
  roleForm.code = currentRole.value.code;
  roleForm.description = currentRole.value.description || '';
}

async function submitRoleForm(): Promise<void> {
  roleFormErrors.name = '';
  roleFormErrors.code = '';
  roleFormModal.banner = '';
  const len = [...roleForm.name.trim()].length;
  if (len < 2 || len > 12) roleFormErrors.name = '角色名称需为 2–12 个字';
  if (roleFormModal.mode === 'create' && roleForm.code.trim() && !/^[a-z][a-z0-9_]{1,31}$/.test(roleForm.code.trim())) {
    roleFormErrors.code = '编码需为 2–32 位小写字母、数字或下划线，且以字母开头';
  }
  if (roleFormErrors.name || roleFormErrors.code) return;

  roleFormModal.submitting = true;
  try {
    if (roleFormModal.mode === 'create') {
      const created = await createRole({
        name: roleForm.name.trim(),
        ...(roleForm.code.trim() ? { code: roleForm.code.trim() } : {}),
        description: roleForm.description.trim() || undefined,
      });
      roleFormModal.open = false;
      await reloadRolesOnly();
      await selectRole(created.id);
      showToast(`已新建角色「${created.name}」，可继续勾选权限后保存`);
    } else if (currentRole.value) {
      const updated = await updateRole(currentRole.value.id, {
        name: roleForm.name.trim(),
        description: roleForm.description.trim(),
      });
      roleFormModal.open = false;
      await reloadRolesOnly();
      currentRole.value = { ...updated, permission_codes: currentRole.value.permission_codes };
      if (session.user && session.user.role_id === updated.id) {
        try { await session.fetchMe(); } catch { /* ignore */ }
      }
      showToast('角色资料已更新');
    }
  } catch (err) {
    if (err instanceof ApiClientError && err.field && (err.field === 'name' || err.field === 'code')) {
      roleFormErrors[err.field] = sanitizeMerchantMessage(err.message);
    } else {
      roleFormModal.banner = err instanceof Error ? sanitizeMerchantMessage(err.message, '保存失败') : '保存失败';
    }
  } finally {
    roleFormModal.submitting = false;
  }
}

// ---------------- 删除角色与引用拦截 ----------------

interface BlockMember {
  id: number;
  name: string;
  phone_masked: string;
  status: number;
}

const deleteConfirm = reactive({ open: false, error: '', submitting: false });
const blockModal = reactive({
  open: false,
  memberCount: 0,
  members: [] as BlockMember[],
  errorCode: '',
});

function onDeleteClick(): void {
  if (!canRoleWrite.value || !currentRole.value) return;
  if (currentRole.value.is_preset) {
    showToast('预置角色不可删除');
    return;
  }
  deleteConfirm.error = '';
  if (currentRole.value.member_count > 0) {
    void runDelete();
  } else {
    deleteConfirm.open = true;
  }
}

async function runDelete(): Promise<void> {
  if (!currentRole.value) return;
  deleteConfirm.submitting = true;
  deleteConfirm.error = '';
  try {
    const id = currentRole.value.id;
    const name = currentRole.value.name;
    await deleteRole(id);
    deleteConfirm.open = false;
    blockModal.open = false;
    await reloadRolesOnly();
    currentRole.value = null;
    if (roles.value.length > 0) await selectRole(roles.value[0].id);
    showToast(`角色「${name}」已删除`);
  } catch (err) {
    if (err instanceof ApiClientError && err.code === 'ROLE_IN_USE') {
      deleteConfirm.open = false;
      blockModal.open = true;
      blockModal.memberCount = Number(err.details?.member_count || currentRole.value?.member_count || 0);
      blockModal.members = (Array.isArray(err.details?.members) ? err.details?.members : []) as BlockMember[];
      blockModal.errorCode = err.code;
    } else {
      const msg = err instanceof Error ? sanitizeMerchantMessage(err.message, '删除失败') : '删除失败';
      if (deleteConfirm.open) deleteConfirm.error = msg;
      else {
        blockModal.open = false;
        showToast(msg);
      }
    }
  } finally {
    deleteConfirm.submitting = false;
  }
}

function goReassign(): void {
  if (!currentRole.value) return;
  blockModal.open = false;
  navigate('/admin/settings/account', { role_id: currentRole.value.id });
}
</script>

<template>
  <section class="page" data-testid="settings-role-page">
<div v-if="loadError" class="card card-body" style="margin-bottom:16px">
      <div class="auth-error"><Icon name="alert" :size="14" /><span>{{ loadError }}</span></div>
      <div style="margin-top:12px"><button type="button" class="btn btn-secondary btn-sm" @click="initPage">重新加载</button></div>
    </div>

    <div v-if="!canRoleWrite" class="notice notice-amber" style="margin-bottom:16px" data-testid="role-readonly-notice">
      <Icon name="lock" :size="14" />
      <span>当前账号没有角色权限配置权限：权限可查看但不可勾选或保存，角色增删改按钮已禁用。如需调整请联系超级管理员开通。</span>
    </div>

    <div class="role-layout">
      <div class="card" data-testid="role-list-card">
        <div class="role-list-head">
          <div class="card-title" style="font-size:15px">角色列表<span class="tag">{{ roles.length }}</span></div>
          <button
            type="button"
            class="btn btn-sm btn-primary"
            :disabled="!canRoleWrite"
            data-testid="role-create-btn"
            @click="openCreateRole"
          >
            <Icon name="plus" :size="12" />新建角色
          </button>
        </div>
        <div v-if="listLoading" class="card-body">
          <div v-for="i in 5" :key="i" class="skeleton" style="height:52px;margin-bottom:8px"></div>
        </div>
        <div v-else class="role-list-scroll">
          <div
            v-for="r in roles"
            :key="r.id"
            class="role-item"
            :class="{ 'is-active': currentRole?.id === r.id }"
            :data-role-id="r.id"
            :data-role-code="r.code"
            role="button"
            tabindex="0"
            @click="selectRole(r.id)"
            @keydown.enter="selectRole(r.id)"
          >
            <div class="role-item-top">
              <span class="role-item-name">{{ r.name }}</span>
              <span class="chip" :class="r.is_system ? 'chip-blue' : r.is_preset ? 'chip-gray' : 'chip-green'">
                {{ r.is_system ? '系统内置' : r.is_preset ? '预置' : '自定义' }}
              </span>
            </div>
            <div class="role-item-meta num">
              <span>成员 {{ r.member_count }} · 权限 {{ r.permission_count }}</span>
              <span v-if="session.isSuperAdmin" class="mono">{{ r.code }}</span>
            </div>
          </div>
        </div>
      </div>

      <div class="card" data-testid="role-detail-card">
        <div v-if="!currentRole || detailLoading" class="card-body">
          <div class="skeleton" style="height:60px;margin-bottom:16px"></div>
          <div class="skeleton" style="height:320px"></div>
        </div>

        <template v-else>
          <div class="card-head" style="align-items:flex-start">
            <div>
              <div style="display:flex;align-items:center;gap:8px">
                <span class="card-title">{{ currentRole.name }}</span>
                <span class="chip" :class="currentRole.is_system ? 'chip-blue' : currentRole.is_preset ? 'chip-gray' : 'chip-green'">
                  {{ currentRole.is_system ? '系统内置' : currentRole.is_preset ? '预置角色' : '自定义角色' }}
                </span>
                <span v-if="isDirty && !isTreeLocked" class="chip chip-amber">未保存变更</span>
              </div>
              <div class="card-sub" style="margin-top:5px">
                成员 <b class="num">{{ currentRole.member_count }}</b> 人 · 已选权限 <b class="num">{{ selectedCodes.length }}</b> 项 · 更新于 {{ formatFullTime(currentRole.updated_at) }}
                <template v-if="session.isSuperAdmin"> · 编码 <b class="mono">{{ currentRole.code }}</b></template>
              </div>
              <div v-if="currentRole.description" style="font-size:12px;color:var(--text-2);margin-top:6px">{{ currentRole.description }}</div>
            </div>
            <div class="page-actions">
              <button
                type="button"
                class="btn btn-sm btn-secondary"
                :disabled="!canRoleWrite || currentRole.is_system"
                :title="currentRole.is_system ? '超级管理员角色不可编辑' : ''"
                data-testid="role-edit-btn"
                @click="openEditRole"
              >
                编辑资料
              </button>
              <span :title="currentRole.is_preset ? '预置角色不可删除' : ''" style="display:inline-flex">
                <button
                  type="button"
                  class="btn btn-sm btn-danger"
                  :disabled="!canRoleWrite || currentRole.is_preset"
                  data-testid="role-delete-btn"
                  @click="onDeleteClick"
                >
                  删除角色
                </button>
              </span>
            </div>
          </div>

          <div class="notice" :class="{ 'notice-amber': !canRoleWrite || currentRole.is_system }" style="margin:14px 20px 0">
            <Icon :name="currentRole.is_system ? 'shield' : 'info'" :size="14" />
            <span v-if="currentRole.is_system">超级管理员角色拥有全部权限，不可编辑权限、不可删除或修改编码。</span>
            <span v-else>「菜单可见项」仅影响页面是否显示，不控制操作；「实际操作权限」决定能否执行对应操作。勾选子项会自动带出所属菜单可见项，保存时只提交实际操作权限（共 {{ businessTotal }} 项），成员权限变更后立即生效。</span>
          </div>

          <div class="perm-toolbar">
            <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap">
              <input v-model="permKeyword" class="input" style="width:230px;height:32px" placeholder="搜索权限名称" data-testid="perm-tree-search" />
              <label class="hint" style="display:inline-flex;align-items:center;gap:5px;cursor:pointer">
                <input v-model="onlySelected" type="checkbox" class="checkbox" data-testid="perm-only-selected" />
                仅看已选
              </label>
              <span class="hint num">已选 {{ selectedCodes.length }} / {{ businessTotal }} 项操作权限</span>
            </div>
            <div style="display:flex;align-items:center;gap:8px">
              <button type="button" class="btn btn-sm btn-secondary" :disabled="isTreeLocked" data-testid="perm-select-all" @click="selectAll">全选</button>
              <button type="button" class="btn btn-sm btn-secondary" :disabled="isTreeLocked" data-testid="perm-clear" @click="clearAll">清空</button>
              <button type="button" class="btn btn-sm btn-secondary" :disabled="isTreeLocked || !isDirty" @click="resetSelected">还原</button>
              <button
                type="button"
                class="btn btn-sm btn-primary"
                :disabled="isTreeLocked || savingPerm"
                data-testid="role-save-permissions"
                @click="onSavePermissions"
              >
                {{ savingPerm ? '保存中…' : '保存权限' }}
              </button>
            </div>
          </div>

          <div v-if="isDirty && !isTreeLocked" class="notice" style="margin:0 20px 10px" data-testid="perm-change-summary">
            <Icon name="info" :size="14" />
            <span>
              保存前变更摘要（按实际提交 {{ changeSummary.payload.length }} 项计算）：新增 <b class="num">{{ changeSummary.added.length }}</b> 项，移除 <b class="num">{{ changeSummary.removed.length }}</b> 项。
              <template v-if="changeSummary.added.length">新增：{{ changeSummary.added.join('、') }}。</template>
              <template v-if="changeSummary.removed.length">移除：{{ changeSummary.removed.join('、') }}。</template>
              <template v-if="changeSummary.unknown.length">未识别权限码 {{ changeSummary.unknown.length }} 项，不会提交。</template>
            </span>
          </div>

          <div v-if="unknownCodes.length" class="alert-banner" data-testid="perm-unknown-codes">
            <Icon name="alert" :size="14" />
            <span v-if="session.isSuperAdmin">发现未识别的权限码：{{ unknownCodes.join('、') }}。这些权限码不在当前权限清单内，保存时会被阻止，请核对权限清单或联系研发处理。</span>
            <span v-else>当前勾选包含系统未识别的权限项，无法保存，请联系超级管理员核对权限清单。</span>
          </div>

          <details v-if="session.isSuperAdmin" class="section-fold" style="margin:0 20px 10px" data-testid="role-tech-details">
            <summary>技术详情</summary>
            <div class="section-fold-body">
              <div>实际提交权限码（{{ changeSummary.payload.length }} 项）：<span class="mono">{{ changeSummary.payload.join('、') || '—' }}</span></div>
              <div style="margin-top:6px">未识别的权限码（{{ unknownCodes.length }} 项）：<span class="mono" data-testid="perm-unknown-tech">{{ unknownCodes.join('、') || '无' }}</span></div>
            </div>
          </details>

          <div v-if="saveError" class="alert-banner" data-testid="role-perm-save-error">
            <Icon name="alert" :size="14" />
            <span>{{ saveError }}</span>
            <button v-if="!unknownCodes.length" type="button" class="btn-link" style="margin-left:auto" @click="onSavePermissions">重试</button>
          </div>

          <div class="perm-anchors" data-testid="perm-anchors">
            <button
              v-for="group in visibleGroups"
              :key="`anchor-${group.menu.code}`"
              type="button"
              class="btn-link"
              :data-testid="`perm-anchor-${group.menu.code}`"
              @click="jumpToGroup(group.menu.code)"
            >
              {{ group.menu.name }}
            </button>
          </div>

          <div class="perm-scroll" data-testid="permission-tree">
            <div v-for="group in visibleGroups" :key="group.menu.code" class="perm-group" :data-group-code="group.menu.code">
              <div class="perm-menu-row" :data-menu-code="group.menu.code">
                <div class="perm-left perm-indent-0">
                  <button
                    type="button"
                    class="btn-link perm-fold-toggle"
                    :aria-expanded="!isGroupCollapsed(group.menu.code)"
                    :aria-label="`${isGroupCollapsed(group.menu.code) ? '展开' : '折叠'}${group.menu.name}`"
                    :data-testid="`perm-group-toggle-${group.menu.code}`"
                    @click="toggleGroupCollapse(group.menu.code)"
                  >
                    {{ isGroupCollapsed(group.menu.code) ? '展开' : '折叠' }}
                  </button>
                  <button
                    type="button"
                    role="checkbox"
                    class="tree-check"
                    :class="{ 'is-checked': nodeCheckState(group.menu, selectedSet) === 'checked', 'is-indeterminate': nodeCheckState(group.menu, selectedSet) === 'indeterminate' }"
                    :aria-checked="nodeCheckState(group.menu, selectedSet) === 'indeterminate' ? 'mixed' : nodeCheckState(group.menu, selectedSet) === 'checked'"
                    :aria-label="group.menu.name"
                    :data-code="group.menu.code"
                    :data-state="nodeCheckState(group.menu, selectedSet)"
                    :disabled="isTreeLocked"
                    @click="onToggle(group.menu, nodeCheckState(group.menu, selectedSet) !== 'checked')"
                  >
                    <Icon v-if="nodeCheckState(group.menu, selectedSet) === 'checked'" name="check" :size="12" />
                  </button>
                  <span class="perm-menu-name">{{ group.menu.name }}</span>
                  <span v-if="session.isSuperAdmin" class="perm-code">{{ group.menu.code }}</span>
                </div>
                <div style="display:flex;align-items:center;gap:6px">
                  <button
                    type="button"
                    class="btn-link"
                    :disabled="isTreeLocked"
                    :data-testid="`perm-group-all-${group.menu.code}`"
                    @click="toggleGroupAll(group, nodeCheckState(group.menu, selectedSet) !== 'checked')"
                  >
                    {{ nodeCheckState(group.menu, selectedSet) === 'checked' ? '取消本组' : '全选本组' }}
                  </button>
                  <span class="tag" title="仅影响页面是否显示，不控制操作">菜单可见项</span>
                </div>
              </div>

              <div v-show="!isGroupCollapsed(group.menu.code)">
                <div v-for="child in group.children" :key="child.code" class="perm-child-row" :data-perm-code="child.code">
                  <div class="perm-left perm-indent-22">
                    <button
                      type="button"
                      role="checkbox"
                      class="tree-check"
                      :class="{ 'is-checked': selectedSet.has(child.code) }"
                      :aria-checked="selectedSet.has(child.code)"
                      :aria-label="child.name"
                      :data-code="child.code"
                      :data-state="selectedSet.has(child.code) ? 'checked' : 'unchecked'"
                      :disabled="isTreeLocked"
                      @click="onToggle(child, !selectedSet.has(child.code))"
                    >
                      <Icon v-if="selectedSet.has(child.code)" name="check" :size="12" />
                    </button>
                    <span class="perm-name">{{ child.name }}</span>
                    <span v-if="session.isSuperAdmin" class="perm-code">{{ child.code }}</span>
                  </div>
                  <div style="display:flex;align-items:center;gap:6px">
                    <span class="tag" :class="child.code === 'user:phone:read' ? 'chip-amber' : ''">实际操作权限</span>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </template>
      </div>
    </div>

    <!-- 新建 / 编辑角色资料 -->
    <div v-if="roleFormModal.open" class="modal-mask" data-testid="role-form-modal">
      <div v-focus-trap="() => { if (!roleFormModal.submitting) roleFormModal.open = false; }" class="dialog" role="dialog" aria-modal="true" :aria-label="roleFormModal.mode === 'create' ? '新建自定义角色' : '编辑角色资料'">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">{{ roleFormModal.mode === 'create' ? '新建自定义角色' : '编辑角色资料' }}</div>
            <div class="dialog-sub">名称需为 2–12 字且全局唯一；角色编码创建后不可修改。</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="roleFormModal.open = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div v-if="roleFormModal.banner" class="auth-error" data-testid="role-form-error"><span>{{ roleFormModal.banner }}</span></div>
          <div class="field">
            <label>角色名称<span class="req">*</span></label>
            <input v-model="roleForm.name" class="input" maxlength="12" placeholder="2–12 个字，如：售后专员" data-testid="role-name-input" />
            <div v-if="roleFormErrors.name" class="field-error" data-testid="role-name-error">{{ roleFormErrors.name }}</div>
          </div>
          <div class="field">
            <label>角色编码</label>
            <input
              v-model="roleForm.code"
              class="input mono"
              :disabled="roleFormModal.mode === 'edit'"
              maxlength="32"
              placeholder="留空自动生成 custom_xxxxxxxx"
              data-testid="role-code-input"
            />
            <div v-if="roleFormErrors.code" class="field-error">{{ roleFormErrors.code }}</div>
            <div v-else class="field-hint">角色编码创建后不可修改，且不能与系统预置编码重复。</div>
          </div>
          <div class="field">
            <label>角色说明</label>
            <input v-model="roleForm.description" class="input" maxlength="100" placeholder="选填，不超过 100 字" data-testid="role-desc-input" />
          </div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="roleFormModal.submitting" @click="roleFormModal.open = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="roleFormModal.submitting" data-testid="role-form-submit" @click="submitRoleForm">
            {{ roleFormModal.submitting ? '保存中…' : '确认保存' }}
          </button>
        </div>
      </div>
    </div>

    <!-- 删除二次确认 -->
    <div v-if="deleteConfirm.open" class="modal-mask" data-testid="role-delete-confirm">
      <div v-focus-trap="() => { if (!deleteConfirm.submitting) deleteConfirm.open = false; }" class="dialog" role="dialog" aria-modal="true" aria-label="确认删除角色">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">确认删除角色</div>
            <div class="dialog-sub">删除后不可恢复；历史操作日志中的角色名快照不受影响。</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="deleteConfirm.open = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="danger-box"><Icon name="trash" :size="14" /><span>即将删除自定义角色「{{ currentRole?.name }}」（{{ currentRole?.code }}），当前成员数 {{ currentRole?.member_count }}。请确认已无成员引用。</span></div>
          <div v-if="deleteConfirm.error" class="auth-error" data-testid="role-delete-error"><span>{{ deleteConfirm.error }}</span></div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="deleteConfirm.submitting" @click="deleteConfirm.open = false">取消</button>
          <button type="button" class="btn btn-danger" :disabled="deleteConfirm.submitting" data-testid="role-delete-confirm-btn" @click="runDelete">确认删除</button>
        </div>
      </div>
    </div>

    <!-- 角色引用拦截 -->
    <div v-if="blockModal.open" class="modal-mask" data-testid="role-block-modal">
      <div v-focus-trap="() => (blockModal.open = false)" class="dialog" role="dialog" aria-modal="true" aria-label="角色仍被引用，无法删除">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">角色仍被引用，无法删除</div>
            <div class="dialog-sub">请先将以下成员改派到其他角色后再删除。</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="blockModal.open = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="auth-error">
            <Icon name="alert" :size="14" />
            <span>当前引用人数：<b class="num">{{ blockModal.memberCount }}</b> 人（展示前 {{ blockModal.members.length }} 名成员）</span>
          </div>
          <table class="tbl">
            <thead><tr><th>成员姓名</th><th>脱敏手机号</th><th>状态</th></tr></thead>
            <tbody>
              <tr v-for="m in blockModal.members" :key="m.id">
                <td>{{ m.name }}</td>
                <td class="mono">{{ m.phone_masked }}</td>
                <td>{{ m.status === 1 ? '正常' : '停用' }}</td>
              </tr>
            </tbody>
          </table>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" @click="blockModal.open = false">关闭</button>
          <button type="button" class="btn btn-primary" data-testid="role-goto-reassign" @click="goReassign">去改派成员</button>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.perm-anchors {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 12px;
  padding: 0 20px 10px;
  font-size: 12px;
}
.perm-fold-toggle {
  font-size: 12px;
  white-space: nowrap;
}
</style>
