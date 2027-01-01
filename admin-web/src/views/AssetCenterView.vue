<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { assetApi } from '../api/assets';
import { ApiClientError } from '../api/client';
import type { AssetGroupItem, AssetItem, PickerSelected } from '../api/types';
import Icon from '../components/Icon.vue';
import AssetThumb from '../components/assets/AssetThumb.vue';
import AssetPreviewModal from '../components/assets/AssetPreviewModal.vue';
import AssetReferencesDrawer from '../components/assets/AssetReferencesDrawer.vue';
import AssetReferenceList from '../components/assets/AssetReferenceList.vue';
import AssetPickerDialog from '../components/assets/AssetPickerDialog.vue';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { internalToolsVisible } from '../stores/internalAccess';
import {
  assetThumbSrc,
  blockedGroupsFromError,
  DIMENSION_PRESETS,
  dimensionQuery,
  formatBytes,
  formatDimension,
  MAX_GROUP_NAME_LENGTH,
  validateAssetNameInput,
  validateGroupNameInput,
  type BlockedReferenceGroup,
} from '../utils/asset';
import { formatFullTime, formatBeijingDateTime } from '../utils/format';
import { sanitizeMerchantMessage } from '../utils/merchantError';

const groups = ref<AssetGroupItem[]>([]);
const internalToolsOn = computed(() => internalToolsVisible());
const totalActiveCount = ref(0);
const ungroupedCount = ref(0);
const items = ref<AssetItem[]>([]);
const total = ref(0);
const page = ref(1);
const pageSize = ref(24);
const loading = ref(true);
const loadError = ref('');
const loadErrorStatus = ref(0);
const groupsError = ref('');
const selected = ref<Set<number>>(new Set());

const view = ref<'grid' | 'list'>('grid');
const groupId = ref('all');
const keyword = ref('');
const ext = ref('');
const dim = ref('');
const status = ref<'active' | 'deleted' | 'all'>('active');

const previewTarget = ref<AssetItem | null>(null);
const previewOpen = ref(false);
const drawerTarget = ref<AssetItem | null>(null);

const renameTarget = ref<AssetItem | null>(null);
const renameValue = ref('');
const renameError = ref('');
const renameSaving = ref(false);

const moveTargets = ref<AssetItem[]>([]);
const moveGroupValue = ref('');
const moveError = ref('');
const moveSaving = ref(false);

const groupFormOpen = ref(false);
const groupFormMode = ref<'create' | 'rename'>('create');
const groupFormTarget = ref<AssetGroupItem | null>(null);
const groupFormName = ref('');
const groupFormError = ref('');
const groupFormSaving = ref(false);

interface GroupDeleteDialogState {
  group: AssetGroupItem;
  mode: 'confirm' | 'blocked';
  message: string;
  assetCount: number;
}
const groupDeleteDialog = ref<GroupDeleteDialogState | null>(null);
const groupDeleteSaving = ref(false);

const deleteConfirmTargets = ref<AssetItem[]>([]);
const deleteConfirmChecked = ref(true);
const deleteError = ref('');
const deleteSaving = ref(false);

interface InUseDialogState {
  title: string;
  subtitle: string;
  code: string;
  message: string;
  groups: BlockedReferenceGroup[];
}
const inUseDialog = ref<InUseDialogState | null>(null);

const forbidDialog = ref<{ open: boolean; required: string; message: string; code: string }>({
  open: false,
  required: 'asset:manage',
  message: '',
  code: 'FORBIDDEN',
});

const pickerOpen = ref(false);
const pickerMode = ref<'single' | 'multiple'>('multiple');
const pickerLimit = ref(5);
const pickerSelectedIds = ref<number[]>([]);
const lastPickerResult = ref<PickerSelected[]>([]);

let lastAppliedKey = '';
let keywordTimer: ReturnType<typeof setTimeout> | undefined;
let listSeq = 0;

const canUpload = computed(() => session.role.permissions.includes('asset:upload'));
const canManage = computed(() => session.role.permissions.includes('asset:manage'));
const isReadOnlyView = computed(() => status.value === 'deleted');
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / pageSize.value)));
const pageNumbers = computed(() => {
  const pages: number[] = [];
  const start = Math.max(1, Math.min(page.value - 2, totalPages.value - 4));
  const end = Math.min(totalPages.value, start + 4);
  for (let i = start; i <= end; i++) pages.push(i);
  return pages;
});
const hasActiveFilters = computed(() => Boolean(keyword.value.trim() || ext.value || dim.value || groupId.value !== 'all'));
const selectedActiveItems = computed(() => items.value.filter((item) => selected.value.has(item.id)));

function readRouteToState(): void {
  view.value = route.query.view === 'list' ? 'list' : 'grid';
  groupId.value = route.query.group_id || 'all';
  keyword.value = route.query.keyword || '';
  ext.value = route.query.ext || '';
  dim.value = route.query.dim || '';
  status.value = route.query.status === 'deleted' ? 'deleted' : route.query.status === 'all' ? 'all' : 'active';
  page.value = Math.max(1, Number.parseInt(route.query.page || '1', 10) || 1);
  pageSize.value = Number(route.query.size) === 48 ? 48 : 24;
}

function buildRouteQuery(): Record<string, string | number | undefined> {
  return {
    view: view.value === 'list' ? 'list' : undefined,
    group_id: groupId.value !== 'all' ? groupId.value : undefined,
    keyword: keyword.value.trim() || undefined,
    ext: ext.value || undefined,
    dim: dim.value || undefined,
    status: status.value !== 'active' ? status.value : undefined,
    page: page.value > 1 ? page.value : undefined,
    size: pageSize.value !== 24 ? pageSize.value : undefined,
  };
}

function apiListQuery() {
  return {
    group_id: groupId.value,
    keyword: keyword.value.trim() || undefined,
    ext: ext.value || undefined,
    ...dimensionQuery(dim.value),
    status: status.value,
    page: page.value,
    size: pageSize.value,
  };
}

async function loadList(): Promise<void> {
  const seq = ++listSeq;
  loading.value = true;
  loadError.value = '';
  loadErrorStatus.value = 0;
  try {
    const res = await assetApi.list(apiListQuery());
    if (seq !== listSeq) return;
    items.value = res.items;
    total.value = res.total;
    page.value = res.page;
    selected.value = new Set();
    if (page.value > Math.max(1, Math.ceil(res.total / pageSize.value)) && res.total > 0) {
      page.value = 1;
      await loadList();
      return;
    }
  } catch (err) {
    if (seq !== listSeq) return;
    loadError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '素材列表加载失败') : '素材列表加载失败';
    loadErrorStatus.value = err instanceof ApiClientError ? err.status : 0;
    items.value = [];
    total.value = 0;
  } finally {
    if (seq === listSeq) loading.value = false;
  }
}

async function loadGroups(): Promise<void> {
  groupsError.value = '';
  try {
    const [groupRes, allRes, ungroupedRes] = await Promise.all([
      assetApi.groups(),
      assetApi.list({ group_id: 'all', status: 'active', page: 1, size: 1 }),
      assetApi.list({ group_id: 'ungrouped', status: 'active', page: 1, size: 1 }),
    ]);
    groups.value = groupRes.items;
    totalActiveCount.value = allRes.total;
    ungroupedCount.value = ungroupedRes.total;
  } catch (err) {
    groups.value = [];
    totalActiveCount.value = 0;
    ungroupedCount.value = 0;
    groupsError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '分组加载失败') : '分组加载失败';
  }
}

function pushQueryAndLoad(): void {
  page.value = Math.max(1, page.value);
  navigate('/admin/assets', buildRouteQuery(), { replace: true });
  lastAppliedKey = route.fullKey;
  void loadList();
}

function applyFilters(): void {
  page.value = 1;
  selected.value = new Set();
  pushQueryAndLoad();
}

function onKeywordInput(): void {
  if (keywordTimer) clearTimeout(keywordTimer);
  keywordTimer = setTimeout(() => applyFilters(), 320);
}

function resetFilters(): void {
  groupId.value = 'all';
  keyword.value = '';
  ext.value = '';
  dim.value = '';
  status.value = 'active';
  applyFilters();
}

function selectGroup(value: string): void {
  groupId.value = value;
  applyFilters();
}

function switchView(next: 'grid' | 'list'): void {
  if (view.value === next) return;
  view.value = next;
  pushQueryAndLoad();
}

function goPage(next: number): void {
  const target = Math.min(totalPages.value, Math.max(1, next));
  if (target === page.value) return;
  page.value = target;
  pushQueryAndLoad();
  window.scrollTo({ top: 0, behavior: 'smooth' });
}

function toggleCard(item: AssetItem): void {
  if (item.status !== 'active') return;
  const next = new Set(selected.value);
  if (next.has(item.id)) next.delete(item.id);
  else next.add(item.id);
  selected.value = next;
}

function toggleSelectPage(): void {
  const selectableIds = items.value.filter((item) => item.status === 'active').map((item) => item.id);
  const allSelected = selectableIds.length > 0 && selectableIds.every((id) => selected.value.has(id));
  const next = new Set(selected.value);
  for (const id of selectableIds) {
    if (allSelected) next.delete(id);
    else next.add(id);
  }
  selected.value = next;
}

function showForbidden(required: string, err?: ApiClientError): void {
  forbidDialog.value = {
    open: true,
    required,
    code: err?.code || 'FORBIDDEN',
    message: sanitizeMerchantMessage(err?.message, '当前账号没有执行该操作的权限。'),
  };
}

function handleActionError(err: unknown, required: string, fallback: string): string {
  if (err instanceof ApiClientError) {
    if (err.status === 403) {
      showForbidden(required, err);
      return '';
    }
    return sanitizeMerchantMessage(err.message, fallback);
  }
  return fallback;
}

function openPreview(item: AssetItem): void {
  previewTarget.value = item;
  previewOpen.value = true;
}

function openDrawer(item: AssetItem): void {
  drawerTarget.value = item;
}

function openRename(item: AssetItem): void {
  previewOpen.value = false;
  renameTarget.value = item;
  renameValue.value = item.name;
  renameError.value = '';
  renameSaving.value = false;
}

async function submitRename(): Promise<void> {
  if (!renameTarget.value || renameSaving.value) return;
  const localErr = validateAssetNameInput(renameValue.value);
  if (localErr) {
    renameError.value = localErr;
    return;
  }
  renameSaving.value = true;
  renameError.value = '';
  try {
    const updated = await assetApi.update(renameTarget.value.id, { name: renameValue.value.trim() });
    renameTarget.value = null;
    items.value = items.value.map((item) => (item.id === updated.id ? { ...item, ...updated } : item));
    showToast(`已重命名为「${updated.name}」`);
  } catch (err) {
    renameError.value = handleActionError(err, 'asset:manage', '重命名失败，请稍后重试');
    if (!renameError.value && renameTarget.value) renameTarget.value = null;
  } finally {
    renameSaving.value = false;
  }
}

function openMove(targets: AssetItem[]): void {
  previewOpen.value = false;
  const activeTargets = targets.filter((item) => item.status === 'active');
  if (activeTargets.length === 0) return;
  moveTargets.value = activeTargets;
  const firstGroup = activeTargets[0].group_id;
  moveGroupValue.value = firstGroup ? String(firstGroup) : '';
  moveError.value = '';
  moveSaving.value = false;
}

async function submitMove(): Promise<void> {
  if (moveTargets.value.length === 0 || moveSaving.value) return;
  moveSaving.value = true;
  moveError.value = '';
  const groupIdValue = moveGroupValue.value ? Number(moveGroupValue.value) : null;
  try {
    if (moveTargets.value.length === 1) {
      await assetApi.update(moveTargets.value[0].id, { group_id: groupIdValue });
    } else {
      await assetApi.move(moveTargets.value.map((item) => item.id), groupIdValue);
    }
    const count = moveTargets.value.length;
    moveTargets.value = [];
    selected.value = new Set();
    showToast(`已移动 ${count} 个素材，引用关系保持不变`);
    await Promise.all([loadList(), loadGroups()]);
  } catch (err) {
    moveError.value = handleActionError(err, 'asset:manage', '移动分组失败');
    if (!moveError.value) moveTargets.value = [];
  } finally {
    moveSaving.value = false;
  }
}

function openGroupCreate(): void {
  groupFormMode.value = 'create';
  groupFormTarget.value = null;
  groupFormName.value = '';
  groupFormError.value = '';
  groupFormOpen.value = true;
}

function openGroupRename(group: AssetGroupItem): void {
  groupFormMode.value = 'rename';
  groupFormTarget.value = group;
  groupFormName.value = group.name;
  groupFormError.value = '';
  groupFormOpen.value = true;
}

async function submitGroupForm(): Promise<void> {
  if (groupFormSaving.value) return;
  const localErr = validateGroupNameInput(groupFormName.value);
  if (localErr) {
    groupFormError.value = localErr;
    return;
  }
  groupFormSaving.value = true;
  groupFormError.value = '';
  try {
    const name = groupFormName.value.trim();
    if (groupFormMode.value === 'create') {
      const created = await assetApi.createGroup({ name });
      groupFormOpen.value = false;
      await loadGroups();
      showToast(`已新建分组「${created.name}」`);
    } else if (groupFormTarget.value) {
      const updated = await assetApi.updateGroup(groupFormTarget.value.id, { name });
      groupFormOpen.value = false;
      await Promise.all([loadGroups(), loadList()]);
      showToast(`分组已重命名为「${updated.name}」`);
    }
  } catch (err) {
    if (err instanceof ApiClientError && err.code === 'GROUP_NAME_DUPLICATE') {
      groupFormError.value = '该分组名称已存在，请换一个。';
    } else if (err instanceof ApiClientError && err.code === 'GROUP_NAME_INVALID') {
      groupFormError.value = sanitizeMerchantMessage(err.message, '分组名称不符合要求，请修改后重试。');
    } else {
      groupFormError.value = handleActionError(err, 'asset:manage', '保存分组失败');
      if (!groupFormError.value) groupFormOpen.value = false;
    }
  } finally {
    groupFormSaving.value = false;
  }
}

function openGroupDelete(group: AssetGroupItem): void {
  groupDeleteDialog.value = {
    group,
    mode: 'confirm',
    message: `确定删除空分组「${group.name}」？分组删除为硬删且不可恢复，删除后同名可再次使用。`,
    assetCount: group.asset_count,
  };
}

async function submitGroupDelete(): Promise<void> {
  const current = groupDeleteDialog.value;
  if (!current || groupDeleteSaving.value) return;
  groupDeleteSaving.value = true;
  try {
    await assetApi.deleteGroup(current.group.id);
    groupDeleteDialog.value = null;
    if (groupId.value === String(current.group.id)) groupId.value = 'all';
    await loadGroups();
    pushQueryAndLoad();
    showToast(`已删除分组「${current.group.name}」`);
  } catch (err) {
    if (err instanceof ApiClientError && err.status === 409 && err.code === 'GROUP_NOT_EMPTY') {
      current.mode = 'blocked';
      current.assetCount = err.details?.asset_count ?? current.group.asset_count;
      current.message = sanitizeMerchantMessage(err.message, '分组内仍有素材，请先移出后再删除。');
    } else {
      const msg = handleActionError(err, 'asset:manage', '删除分组失败');
      if (msg) {
        current.message = msg;
      } else {
        groupDeleteDialog.value = null;
      }
    }
  } finally {
    groupDeleteSaving.value = false;
  }
}

function goMoveGroupAssets(group: AssetGroupItem): void {
  groupDeleteDialog.value = null;
  groupId.value = String(group.id);
  view.value = 'grid';
  status.value = 'active';
  applyFilters();
  showToast(`已筛选「${group.name}」的 ${group.asset_count} 个素材，可多选后移动分组`);
}

function requestRemove(targets: AssetItem[]): void {
  const activeTargets = targets.filter((item) => item.status === 'active');
  if (activeTargets.length === 0) return;
  previewOpen.value = false;
  deleteError.value = '';
  if (activeTargets.length === 1 && activeTargets[0].ref_count > 0) {
    void runSingleDelete(activeTargets[0]);
    return;
  }
  deleteConfirmTargets.value = activeTargets;
  deleteConfirmChecked.value = true;
}

async function runSingleDelete(item: AssetItem): Promise<void> {
  try {
    await assetApi.remove(item.id);
    showToast(`已软删素材「${item.name}」，默认列表与选择器不再显示`);
    await Promise.all([loadList(), loadGroups()]);
  } catch (err) {
    await handleDeleteError(err, [item]);
  }
}

async function confirmBatchDelete(): Promise<void> {
  if (deleteConfirmTargets.value.length === 0 || deleteSaving.value) return;
  deleteSaving.value = true;
  deleteError.value = '';
  const targets = [...deleteConfirmTargets.value];
  try {
    if (targets.length === 1) await assetApi.remove(targets[0].id);
    else await assetApi.batchRemove(targets.map((item) => item.id));
    deleteConfirmTargets.value = [];
    selected.value = new Set();
    showToast(`已软删 ${targets.length} 个素材，30 天内保留原记录`);
    await Promise.all([loadList(), loadGroups()]);
  } catch (err) {
    await handleDeleteError(err, targets, true);
  } finally {
    deleteSaving.value = false;
  }
}

async function handleDeleteError(err: unknown, targets: AssetItem[], fromConfirm = false): Promise<void> {
  if (err instanceof ApiClientError && err.status === 409 && err.code === 'ASSET_IN_USE') {
    let groupsData = blockedGroupsFromError(err);
    if (groupsData.length === 0 && targets.length === 1) {
      try {
        const detail = await assetApi.detail(targets[0].id);
        groupsData = [{ assetId: detail.id, assetName: detail.name, refs: detail.references }];
      } catch {
        // keep server message even if reference fetch fails
      }
    }
    const totalRefs = groupsData.reduce((sum, group) => sum + group.refs.length, 0);
    inUseDialog.value = {
      title: targets.length > 1 ? '无法删除：部分素材被引用' : '无法删除：素材被引用',
      subtitle: `${targets.length === 1 ? targets[0].name : `批量删除 ${targets.length} 个素材`} · 共 ${totalRefs || err.details?.ref_count || targets[0].ref_count} 处有效引用`,
      code: err.code,
      message: sanitizeMerchantMessage(err.message, '素材正被引用，无法删除。'),
      groups: groupsData,
    };
    deleteConfirmTargets.value = [];
    void loadList();
    return;
  }
  const msg = handleActionError(err, 'asset:manage', '删除失败，请稍后重试');
  if (fromConfirm) {
    deleteError.value = msg;
    if (!msg) deleteConfirmTargets.value = [];
  } else if (msg) {
    showToast(msg, 4500);
  }
}

function openPickerDemo(mode: 'single' | 'multiple', customLimit?: number): void {
  pickerMode.value = mode;
  pickerLimit.value = mode === 'single' ? 1 : Math.min(50, Math.max(1, customLimit || 5));
  pickerSelectedIds.value = [];
  pickerOpen.value = true;
}

function openPickerFromRoute(): void {
  const mode = route.query.picker === 'single' ? 'single' : 'multiple';
  const queryLimit = Number.parseInt(route.query.limit || '', 10);
  openPickerDemo(mode, Number.isFinite(queryLimit) ? queryLimit : 5);
}

function onPickerConfirm(itemsValue: PickerSelected[]): void {
  lastPickerResult.value = itemsValue;
  pickerOpen.value = false;
  void loadList();
  showToast(`已回填 ${itemsValue.length} 个素材（素材编号与原图链接，按选择顺序）`);
}

function closePicker(): void {
  pickerOpen.value = false;
  if (route.query.picker) {
    const rest = { ...route.query };
    delete rest.picker;
    delete rest.limit;
    navigate('/admin/assets', rest, { replace: true });
    lastAppliedKey = route.fullKey;
  }
}

function pickerConfirmAndClose(itemsValue: PickerSelected[]): void {
  onPickerConfirm(itemsValue);
  if (route.query.picker) {
    const rest = { ...route.query };
    delete rest.picker;
    delete rest.limit;
    navigate('/admin/assets', rest, { replace: true });
    lastAppliedKey = route.fullKey;
  }
}

async function copyPickerResult(): Promise<void> {
  const payload = JSON.stringify(
    lastPickerResult.value.map((item) => ({ asset_id: item.asset_id, url: item.url })),
    null,
    2,
  );
  try {
    await navigator.clipboard.writeText(payload);
    showToast('已复制回填内容');
  } catch {
    showToast('复制失败，请手动复制');
  }
}

function switchToFullAccess(): void {
  void session.logout().then(() => {
    navigate('/admin/login', { redirect: '/admin/assets', switch: '1' }, { replace: true });
  });
}

watch(
  () => session.roleKey,
  () => {
    selected.value = new Set();
    void loadGroups();
    void loadList();
  },
);

watch(
  () => route.fullKey,
  () => {
    if (route.path !== '/admin/assets') return;
    const pickerParam = route.query.picker;
    if (pickerParam === 'single' || pickerParam === 'multiple') {
      const nextLimit = pickerParam === 'single' ? 1 : Math.min(50, Math.max(1, Number.parseInt(route.query.limit || '5', 10) || 5));
      if (!pickerOpen.value || pickerMode.value !== pickerParam || pickerLimit.value !== nextLimit) {
        openPickerFromRoute();
      }
      lastAppliedKey = route.fullKey;
      return;
    }
    if (route.fullKey !== lastAppliedKey) {
      readRouteToState();
      lastAppliedKey = route.fullKey;
      void loadList();
    }
  },
);

onMounted(() => {
  readRouteToState();
  lastAppliedKey = route.fullKey;
  // 首屏优先请求素材列表并渲染首屏卡片，分组与计数在列表返回后再加载，避免首屏请求竞争。
  void loadList().finally(() => {
    void loadGroups();
  });
  if (route.query.picker === 'single' || route.query.picker === 'multiple') {
    openPickerFromRoute();
  }
});

onBeforeUnmount(() => {
  if (keywordTimer) clearTimeout(keywordTimer);
});
</script>

<template>
  <section class="page" data-testid="asset-center-page">
    <Teleport to="#admin-top-actions" defer>
      <template v-if="internalToolsOn">
        <button type="button" class="btn btn-secondary" data-testid="open-picker-single" @click="openPickerDemo('single')">单选选择器</button>
        <button type="button" class="btn btn-secondary" data-testid="open-picker-multi" @click="openPickerDemo('multiple')">多选选择器</button>
      </template>
      <button v-if="canManage" type="button" class="btn btn-secondary" data-testid="group-create-btn" @click="openGroupCreate">
          <Icon name="folder-plus" :size="14" />新建分组
        </button>
        <button v-if="canUpload" type="button" class="btn btn-primary" data-testid="go-upload-btn" @click="navigate('/admin/assets/upload')">
          <Icon name="upload" :size="14" />上传素材
        </button>
    </Teleport>

    <div v-if="lastPickerResult.length > 0" class="card as-result-card" data-testid="picker-result-card">
      <div class="card-head" style="padding:11px 16px">
        <div class="card-title" style="font-size:13px">
          选择器回填结果（{{ lastPickerResult.length }} 项，按选择顺序）
          <span class="chip chip-green">已回填素材编号与链接</span>
        </div>
        <div style="display:flex;gap:10px">
          <button type="button" class="btn-link" @click="copyPickerResult"><Icon name="copy" :size="12" />复制回填内容</button>
          <button type="button" class="btn-link muted-link" @click="lastPickerResult = []">收起</button>
        </div>
      </div>
      <div class="as-result-list">
        <div v-for="(entry, index) in lastPickerResult" :key="entry.asset_id" class="as-result-item">
          <span class="chip chip-blue num">{{ index + 1 }}</span>
          <b class="num">素材编号：{{ entry.asset_id }}</b>
          <span class="as-result-url">{{ entry.url }}</span>
        </div>
      </div>
    </div>

    <!-- Grid view: group rail + card grid per design A1 -->
    <div v-if="view === 'grid'" class="as-split" :class="{ 'as-split-single': loadErrorStatus === 403 }">
      <div v-if="loadErrorStatus !== 403" class="card as-group-panel" data-testid="asset-group-panel">
        <div class="card-head" style="padding:13px 15px">
          <span class="card-title" style="font-size:13px">分组</span>
          <span class="hint num">{{ groups.length }} 个</span>
        </div>
        <div class="as-group-body">
          <button type="button" class="as-group-row" :class="{ 'is-active': groupId === 'all' }" @click="selectGroup('all')">
            <Icon name="grid" :size="14" /><span class="as-group-label">全部素材</span><span class="as-group-num">{{ totalActiveCount }}</span>
          </button>
          <div
            v-for="group in groups"
            :key="group.id"
            role="button"
            tabindex="0"
            class="as-group-row as-group-real"
            :class="{ 'is-active': groupId === String(group.id) }"
            :data-testid="`group-item-${group.id}`"
            @click="selectGroup(String(group.id))"
            @keydown.enter.self="selectGroup(String(group.id))"
          >
            <Icon name="folder" :size="14" />
            <span class="as-group-label" :title="group.name">{{ group.name }}</span>
            <span v-if="canManage" class="as-group-inline-actions">
              <button type="button" class="as-mini-act" title="重命名分组" :aria-label="`重命名分组 ${group.name}`" @click.stop="openGroupRename(group)">
                <Icon name="edit" :size="12" />
              </button>
              <button type="button" class="as-mini-act is-danger" title="删除分组（仅空分组可删）" :aria-label="`删除分组 ${group.name}`" @click.stop="openGroupDelete(group)">
                <Icon name="trash" :size="12" />
              </button>
            </span>
            <span class="as-group-num">{{ group.asset_count }}</span>
          </div>
          <button type="button" class="as-group-row" :class="{ 'is-active': groupId === 'ungrouped' }" @click="selectGroup('ungrouped')">
            <Icon name="folder" :size="14" /><span class="as-group-label">未分组</span><span class="as-group-num">{{ ungroupedCount }}</span>
          </button>
          <button v-if="canManage" type="button" class="as-group-add" data-testid="group-add-rail-btn" @click="openGroupCreate">
            <Icon name="plus" :size="13" />新建分组
          </button>
          <div v-if="groupsError" class="as-group-error">
            <div>分组加载失败</div>
            <button type="button" class="btn-link" @click="loadGroups">重试</button>
          </div>
          <div class="as-group-foot-hint">
            <div>仅空分组可删除；非空分组无法删除。</div>
            <div v-if="!canManage" style="margin-top:6px;color:var(--amber)">当前账号无素材管理权限，分组维护已隐藏。</div>
            <div v-if="groupId !== 'all' && groupId !== 'ungrouped'" class="as-group-foot-tools">
              <button
                v-if="canManage && groups.find((g) => String(g.id) === groupId)"
                type="button"
                class="btn-link"
                data-testid="group-rename-active"
                @click="openGroupRename(groups.find((g) => String(g.id) === groupId)!)"
              >
重命名当前分组
</button>
              <button
                v-if="canManage && groups.find((g) => String(g.id) === groupId)"
                type="button"
                class="btn-link danger"
                data-testid="group-delete-active"
                @click="openGroupDelete(groups.find((g) => String(g.id) === groupId)!)"
              >
删除当前分组
</button>
            </div>
          </div>
        </div>
      </div>

      <div class="card as-list-panel">
        <div class="as-toolbar">
          <div class="as-search">
            <Icon name="search" :size="14" />
            <input v-model="keyword" class="input" placeholder="搜索素材名称，如 banner" data-testid="asset-keyword" @input="onKeywordInput" />
          </div>
          <select v-model="ext" class="select" data-testid="asset-ext-filter" @change="applyFilters">
            <option value="">全部格式</option>
            <option value="jpg">jpg</option>
            <option value="png">png</option>
            <option value="webp">webp</option>
          </select>
          <select v-model="dim" class="select" style="min-width:132px" data-testid="asset-dim-filter" @change="applyFilters">
            <option value="">全部尺寸</option>
            <option v-for="preset in DIMENSION_PRESETS" :key="`${preset.width}x${preset.height}`" :value="`${preset.width}x${preset.height}`">{{ preset.label }}</option>
          </select>
          <select v-model="status" class="select" style="min-width:108px" data-testid="asset-status-filter" @change="applyFilters">
            <option value="active">有效素材</option>
            <option value="deleted">已删除</option>
            <option value="all">含软删全部</option>
          </select>
          <div class="as-view-toggle" style="margin-left:auto">
            <button type="button" class="is-on" aria-label="网格视图"><Icon name="grid" :size="14" /></button>
            <button type="button" aria-label="列表视图" data-testid="switch-list-view" @click="switchView('list')"><Icon name="list" :size="14" /></button>
          </div>
        </div>

        <div v-if="selectedActiveItems.length > 0" class="as-selbar" data-testid="asset-selection-bar">
          <label style="display:flex;align-items:center;gap:6px;cursor:pointer">
            <input type="checkbox" class="checkbox" :checked="selectedActiveItems.length === items.length" @change="toggleSelectPage" />
            <b>已选 {{ selected.size }} 项</b>
          </label>
          <span>· 移动分组后引用关系不变</span>
          <span class="as-selbar-actions">
            <template v-if="canManage && !isReadOnlyView">
              <button type="button" class="btn btn-sm btn-secondary" data-testid="batch-move-btn" @click="openMove(selectedActiveItems)">
                <Icon name="move" :size="13" />移动分组
              </button>
              <button type="button" class="btn btn-sm btn-danger" data-testid="batch-delete-btn" @click="requestRemove(selectedActiveItems)">
                <Icon name="trash" :size="13" />删除
              </button>
            </template>
            <button type="button" class="btn-link" @click="selected = new Set()">取消选择</button>
          </span>
        </div>

        <div v-if="loading" class="as-grid" data-testid="asset-skeleton">
          <div v-for="n in 12" :key="n" class="as-card">
            <div class="skeleton" style="aspect-ratio:1;border-radius:0"></div>
            <div class="as-card-body"><div class="skeleton" style="height:12px;width:85%"></div><div class="skeleton" style="height:10px;width:60%;margin-top:7px"></div></div>
          </div>
        </div>

        <div v-else-if="loadErrorStatus === 403" class="as-page-state" data-testid="asset-403-state">
          <div class="empty-icon"><Icon name="lock" :size="28" /></div>
          <div class="empty-title">无权限查看素材</div>
          <div class="empty-desc">当前角色「{{ session.role.roleLabel }}」没有查看素材的权限，请联系管理员开通。</div>
          <div style="display:flex;gap:8px;align-items:center;justify-content:center;margin-bottom:14px">
            <span class="chip chip-gray">当前角色：{{ session.role.roleLabel }}</span>
          </div>
          <div style="display:flex;gap:10px;justify-content:center">
            <button type="button" class="btn btn-sm btn-secondary" @click="loadList">重试</button>
            <button type="button" class="btn btn-sm btn-primary" data-testid="switch-asset-admin-btn" @click="switchToFullAccess">切换账号登录</button>
          </div>
        </div>

        <div v-else-if="loadError" class="as-page-state" data-testid="asset-load-error">
          <div class="empty-icon" style="color:var(--red);background:var(--red-soft)"><Icon name="alert" :size="26" /></div>
          <div class="empty-title">素材列表加载失败</div>
          <div class="empty-desc">{{ loadError }}</div>
          <button type="button" class="btn btn-sm btn-primary" data-testid="asset-retry-btn" @click="loadList">失败重试</button>
        </div>

        <div v-else-if="items.length === 0" class="empty-state" data-testid="asset-empty-state">
          <div class="empty-icon"><Icon :name="status === 'deleted' ? 'trash' : 'img'" :size="28" /></div>
          <div class="empty-title">
            {{ status === 'deleted' ? '暂无已删除素材' : hasActiveFilters && groupId === 'all' ? '未找到匹配的素材' : '该分组还没有素材' }}
          </div>
          <div class="empty-desc">
            {{ status === 'deleted' ? '已删除的素材保留 30 天后清理。' : hasActiveFilters ? '换个关键词或清除筛选条件后重试。' : '上传图片后会出现在这里。' }}
          </div>
          <div style="display:flex;gap:10px;justify-content:center">
            <button v-if="hasActiveFilters" type="button" class="btn btn-sm btn-secondary" data-testid="asset-clear-filters" @click="resetFilters">清除筛选</button>
            <button v-if="canUpload && status !== 'deleted'" type="button" class="btn btn-sm btn-primary" @click="navigate('/admin/assets/upload')">上传素材</button>
          </div>
        </div>

        <div v-else class="as-grid" data-testid="asset-grid">
          <div
            v-for="(item, index) in items"
            :key="item.id"
            class="as-card"
            :class="{ 'is-sel': selected.has(item.id), 'is-dead': item.status === 'deleted' }"
            :data-testid="`asset-card-${item.id}`"
            @click="openPreview(item)"
          >
            <AssetThumb :id="item.id" :src="assetThumbSrc(item)" :alt="item.name" :width="item.width" :height="item.height" :show-dim="true" :dead="item.status === 'deleted'" :eager="index < 12">
              <button
                v-if="item.status === 'active'"
                type="button"
                class="as-select-dot"
                :class="{ 'is-checked': selected.has(item.id) }"
                :aria-label="selected.has(item.id) ? `取消选择 ${item.name}` : `选择 ${item.name}`"
                :data-testid="`asset-select-${item.id}`"
                @click.stop="toggleCard(item)"
              >
                <Icon v-if="selected.has(item.id)" name="check" :size="11" />
              </button>
            </AssetThumb>
            <div class="as-card-body">
              <div class="as-card-name" :title="item.name">{{ item.name }}</div>
              <div class="as-card-meta">
                <span class="num">{{ formatBytes(item.bytes) }}</span>
                <button
                  type="button"
                  class="as-ref-inline"
                  :class="{ 'has-ref': item.ref_count > 0 }"
                  :data-testid="`asset-ref-${item.id}`"
                  :title="`查看 ${item.ref_count} 处引用来源`"
                  @click.stop="openDrawer(item)"
                >
引用 {{ item.ref_count }}
</button>
              </div>
              <div class="as-card-actions" @click.stop>
                <button type="button" class="btn-link" @click="openPreview(item)">预览</button>
                <template v-if="canManage && item.status === 'active'">
                  <button type="button" class="btn-link" :data-testid="`asset-rename-${item.id}`" @click="openRename(item)">改名</button>
                  <button type="button" class="btn-link" :data-testid="`asset-move-${item.id}`" @click="openMove([item])">移动</button>
                  <button type="button" class="btn-link danger" :data-testid="`asset-delete-${item.id}`" @click="requestRemove([item])">删除</button>
                </template>
              </div>
            </div>
          </div>
        </div>

        <div v-if="!loading && !loadError && items.length > 0" class="pager" style="padding:11px 14px">
          <div style="display:flex;align-items:center;gap:10px">
            <span class="num">共 {{ total }} 个 · 第 {{ page }} / {{ totalPages }} 页</span>
            <select v-model="pageSize" class="select as-size-select" aria-label="每页条数" data-testid="asset-page-size" @change="page = 1; pushQueryAndLoad()">
              <option :value="24">24 / 页</option>
              <option :value="48">48 / 页</option>
            </select>
          </div>
          <div class="pager-pages">
            <button type="button" class="pg" :disabled="page <= 1" data-testid="asset-prev-page" @click="goPage(page - 1)">上一页</button>
            <button v-for="p in pageNumbers" :key="p" type="button" class="pg" :class="{ 'is-active': p === page }" @click="goPage(p)">{{ p }}</button>
            <button type="button" class="pg" :disabled="page >= totalPages" data-testid="asset-next-page" @click="goPage(page + 1)">下一页</button>
          </div>
        </div>
      </div>
    </div>

    <!-- List view per design A2 -->
    <div v-else class="card" data-testid="asset-list-view">
      <div class="as-toolbar">
        <div class="as-search" style="max-width:240px">
          <Icon name="search" :size="14" />
          <input v-model="keyword" class="input" placeholder="搜索素材名称" data-testid="asset-list-keyword" @input="onKeywordInput" />
        </div>
        <select v-model="groupId" class="select" style="min-width:130px" data-testid="asset-list-group" @change="applyFilters">
          <option value="all">全部分组</option>
          <option v-for="group in groups" :key="group.id" :value="String(group.id)">{{ group.name }}</option>
          <option value="ungrouped">未分组</option>
        </select>
        <select v-model="ext" class="select" data-testid="asset-list-ext" @change="applyFilters">
          <option value="">全部格式</option>
          <option value="jpg">jpg</option>
          <option value="png">png</option>
          <option value="webp">webp</option>
        </select>
        <select v-model="dim" class="select" style="min-width:132px" @change="applyFilters">
          <option value="">全部尺寸</option>
          <option v-for="preset in DIMENSION_PRESETS" :key="`${preset.width}x${preset.height}`" :value="`${preset.width}x${preset.height}`">{{ preset.label }}</option>
        </select>
        <select v-model="status" class="select" style="min-width:108px" @change="applyFilters">
          <option value="active">有效素材</option>
          <option value="deleted">已删除</option>
          <option value="all">含软删全部</option>
        </select>
        <div class="as-view-toggle" style="margin-left:auto">
          <button type="button" aria-label="网格视图" data-testid="switch-grid-view" @click="switchView('grid')"><Icon name="grid" :size="14" /></button>
          <button type="button" class="is-on" aria-label="列表视图"><Icon name="list" :size="14" /></button>
        </div>
      </div>

      <div v-if="selectedActiveItems.length > 0" class="as-selbar">
        <b>已选 {{ selected.size }} 项</b><span>· 引用关系不因移动而改变</span>
        <span class="as-selbar-actions">
          <template v-if="canManage && !isReadOnlyView">
            <button type="button" class="btn btn-sm btn-secondary" @click="openMove(selectedActiveItems)">移动分组</button>
            <button type="button" class="btn btn-sm btn-danger" @click="requestRemove(selectedActiveItems)">删除</button>
          </template>
          <button type="button" class="btn-link" @click="selected = new Set()">取消</button>
        </span>
      </div>

      <div class="tbl-wrap">
        <table class="tbl as-table tbl-wide" style="min-width:1006px;--freeze-col1-w:40px" data-testid="asset-table">
          <thead>
            <tr>
              <th style="width:40px" class="sticky-col"><input type="checkbox" class="checkbox" aria-label="全选本页" @change="toggleSelectPage" /></th>
              <th style="width:260px" class="sticky-col-2 sticky-edge">素材</th>
              <th style="width:110px">尺寸</th>
              <th style="width:92px">大小</th>
              <th style="width:68px">格式</th>
              <th style="width:84px">引用</th>
              <th style="width:84px">上传人</th>
              <th style="width:104px">上传时间</th>
              <th style="width:164px" class="th-right">操作</th>
            </tr>
          </thead>
          <tbody v-if="loading">
            <tr v-for="n in 8" :key="n"><td colspan="9"><div class="skeleton" style="height:24px"></div></td></tr>
          </tbody>
          <tbody v-else-if="items.length > 0 && !loadError">
            <tr v-for="(item, index) in items" :key="item.id" :data-testid="`asset-row-${item.id}`">
              <td class="sticky-col"><input v-if="item.status === 'active'" type="checkbox" class="checkbox" :checked="selected.has(item.id)" :aria-label="`选择 ${item.name}`" @change="toggleCard(item)" /></td>
              <td class="sticky-col-2 sticky-edge">
                <div class="as-table-asset">
                  <AssetThumb :id="item.id" class="as-table-thumb" :src="assetThumbSrc(item)" :alt="item.name" :dead="item.status === 'deleted'" :eager="index < 8" />
                  <div style="min-width:0">
                    <div class="cell-name" style="max-width:100%" :title="item.name">{{ item.name }}</div>
                    <div class="cell-sub">#A-{{ item.id }} · {{ item.group_name || '未分组' }}</div>
                  </div>
                </div>
              </td>
              <td class="num">{{ formatDimension(item.width, item.height) }}</td>
              <td class="num">{{ formatBytes(item.bytes) }}</td>
              <td><span class="tag">{{ item.ext }}</span></td>
              <td>
                <button type="button" class="as-ref-pill-btn" @click="openDrawer(item)">
                  <span :class="['chip', item.ref_count > 0 ? 'chip-amber' : 'chip-gray']">{{ item.ref_count }} 处</span>
                </button>
              </td>
              <td class="num">#{{ item.uploaded_by }}</td>
              <td class="num" :title="formatFullTime(item.created_at)">{{ formatBeijingDateTime(item.created_at) }}</td>
              <td>
                <div class="row-actions" style="gap:4px">
                  <button type="button" class="btn-link" @click="openPreview(item)">预览</button>
                  <template v-if="canManage && item.status === 'active'">
                    <button type="button" class="btn-link" :data-testid="`row-rename-${item.id}`" @click="openRename(item)">改名</button>
                    <button type="button" class="btn-link" @click="openMove([item])">移动</button>
                    <button type="button" class="btn-link danger" :data-testid="`row-delete-${item.id}`" @click="requestRemove([item])">删除</button>
                  </template>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div v-if="!loading && loadErrorStatus === 403" class="as-page-state" data-testid="asset-list-403">
        <div class="empty-title">无权限查看素材</div>
        <div class="empty-desc">{{ loadError }}</div>
        <button type="button" class="btn btn-sm btn-primary" @click="switchToFullAccess">切换账号登录</button>
      </div>
      <div v-else-if="!loading && loadError" class="as-page-state">
        <div class="empty-title">列表加载失败</div>
        <div class="empty-desc">{{ loadError }}</div>
        <button type="button" class="btn btn-sm btn-primary" @click="loadList">重试</button>
      </div>
      <div v-else-if="!loading && items.length === 0" class="empty-state">
        <div class="empty-title">{{ status === 'deleted' ? '暂无已删除素材' : '没有匹配的素材' }}</div>
        <div class="empty-desc">可调整分组、格式、尺寸筛选或名称关键词。</div>
        <button type="button" class="btn btn-sm btn-secondary" @click="resetFilters">清除筛选</button>
      </div>

      <div v-if="!loading && !loadError && items.length > 0" class="pager">
        <div style="display:flex;align-items:center;gap:10px">
          <span class="num">共 {{ total }} 个 · 第 {{ page }} / {{ totalPages }} 页</span>
          <select v-model="pageSize" class="select as-size-select" aria-label="每页条数" @change="page = 1; pushQueryAndLoad()">
            <option :value="24">24 / 页</option>
            <option :value="48">48 / 页</option>
          </select>
        </div>
        <div class="pager-pages">
          <button type="button" class="pg" :disabled="page <= 1" @click="goPage(page - 1)">上一页</button>
          <button v-for="p in pageNumbers" :key="p" type="button" class="pg" :class="{ 'is-active': p === page }" @click="goPage(p)">{{ p }}</button>
          <button type="button" class="pg" :disabled="page >= totalPages" @click="goPage(page + 1)">下一页</button>
        </div>
      </div>
    </div>

    <!-- Preview & reference drawer -->
    <AssetPreviewModal
      :open="previewOpen"
      :asset="previewTarget"
      :can-manage="canManage"
      @close="previewOpen = false"
      @rename="openRename"
      @move="openMove"
      @remove="(asset: AssetItem) => requestRemove([asset])"
    />
    <AssetReferencesDrawer :open="Boolean(drawerTarget)" :asset="drawerTarget" @close="drawerTarget = null" />

    <!-- Rename dialog M2 -->
    <div v-if="renameTarget" class="modal-mask" @click.self="renameTarget = null">
      <div v-focus-trap="() => { if (!renameSaving) renameTarget = null; }" class="dialog" role="dialog" aria-modal="true" aria-label="重命名素材" data-testid="rename-dialog">
        <div class="as-dialog-head">
          <div><div class="dialog-title">重命名素材</div><div class="dialog-sub">仅修改展示名称，原图与引用关系不变</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="renameTarget = null"><Icon name="close" :size="13" /></button>
        </div>
        <div class="as-dialog-body">
          <div class="field">
            <label>素材名称 <span class="req">*</span></label>
            <input v-model="renameValue" class="input" maxlength="120" data-testid="rename-input" @keydown.enter="submitRename" />
            <div class="field-hint">≤60 字，允许同名（以素材编号区分）；不支持替换原图或文件内容</div>
          </div>
          <div v-if="renameError" class="alert-banner" style="margin:0" data-testid="rename-error"><Icon name="alert" :size="14" /><div>{{ renameError }}</div></div>
          <div class="notice"><Icon name="info" :size="14" /><div>改名不会改变素材 ID（#A-{{ renameTarget.id }}），已引用该素材的商品与装修页仍指向原记录。</div></div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" @click="renameTarget = null">取消</button>
          <button type="button" class="btn btn-primary" :disabled="renameSaving" data-testid="rename-submit" @click="submitRename">{{ renameSaving ? '保存中…' : '保存' }}</button>
        </div>
      </div>
    </div>

    <!-- Move dialog M3 -->
    <div v-if="moveTargets.length > 0" class="modal-mask" @click.self="moveTargets = []">
      <div v-focus-trap="() => { if (!moveSaving) moveTargets = []; }" class="dialog" role="dialog" aria-modal="true" aria-label="移动分组" data-testid="move-dialog">
        <div class="as-dialog-head">
          <div><div class="dialog-title">移动分组</div><div class="dialog-sub">将移动 {{ moveTargets.length }} 个素材，引用关系保持不变</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="moveTargets = []"><Icon name="close" :size="13" /></button>
        </div>
        <div class="as-dialog-body">
          <div class="field">
            <label>目标分组 <span class="req">*</span></label>
            <select v-model="moveGroupValue" class="select" data-testid="move-group-select">
              <option value="">未分组</option>
              <option v-for="group in groups" :key="group.id" :value="String(group.id)">{{ group.name }}（{{ group.asset_count }}）</option>
            </select>
            <div class="field-hint">分组只影响浏览与筛选，不影响商品与装修页的显示；二次确认后提交。</div>
          </div>
          <div class="as-move-preview-strip">
            <div v-for="item in moveTargets.slice(0, 8)" :key="item.id" class="as-move-preview-item">
              <AssetThumb :id="item.id" :src="assetThumbSrc(item)" :alt="item.name" />
              <span class="as-move-preview-name">{{ item.name }}</span>
            </div>
          </div>
          <div v-if="moveError" class="alert-banner" style="margin:0" data-testid="move-error"><Icon name="alert" :size="14" /><div>{{ moveError }}</div></div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" @click="moveTargets = []">取消</button>
          <button type="button" class="btn btn-primary" :disabled="moveSaving" data-testid="move-submit" @click="submitMove">{{ moveSaving ? '移动中…' : '确认移动' }}</button>
        </div>
      </div>
    </div>

    <!-- Group create/rename M5 -->
    <div v-if="groupFormOpen" class="modal-mask" @click.self="groupFormOpen = false">
      <div v-focus-trap="() => { if (!groupFormSaving) groupFormOpen = false; }" class="dialog" role="dialog" aria-modal="true" aria-label="分组编辑" data-testid="group-form-dialog">
        <div class="as-dialog-head">
          <div><div class="dialog-title">{{ groupFormMode === 'create' ? '新建分组' : '重命名分组' }}</div><div class="dialog-sub">分组为单层结构，仅用于浏览与筛选</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="groupFormOpen = false"><Icon name="close" :size="13" /></button>
        </div>
        <div class="as-dialog-body">
          <div class="field">
            <label>分组名称 <span class="req">*</span></label>
            <input v-model="groupFormName" class="input" :placeholder="`如：详情长图（≤${MAX_GROUP_NAME_LENGTH} 字）`" data-testid="group-name-input" @keydown.enter="submitGroupForm" />
            <div class="field-hint">≤20 字，不可与现有分组重名；「全部素材」「未分组」为筛选视图不可占用</div>
          </div>
          <div v-if="groupFormError" class="alert-banner" style="margin:0" data-testid="group-form-error"><Icon name="alert" :size="14" /><div>{{ groupFormError }}</div></div>
          <div class="notice"><Icon name="info" :size="14" /><div>新建后为空分组，可直接删除；放入素材后不可删除。</div></div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" @click="groupFormOpen = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="groupFormSaving" data-testid="group-form-submit" @click="submitGroupForm">保存</button>
        </div>
      </div>
    </div>

    <!-- Group delete confirm / non-empty 409 M6 -->
    <div v-if="groupDeleteDialog" class="modal-mask" @click.self="groupDeleteDialog = null">
      <div v-focus-trap="() => { if (!groupDeleteSaving) groupDeleteDialog = null; }" class="dialog" role="dialog" aria-modal="true" aria-label="删除分组" data-testid="group-delete-dialog">
        <div class="as-dialog-head">
          <div>
            <div class="dialog-title">{{ groupDeleteDialog.mode === 'blocked' ? '无法删除：分组非空' : '删除分组' }}</div>
            <div class="dialog-sub">分组「{{ groupDeleteDialog.group.name }}」· {{ groupDeleteDialog.assetCount }} 个有效素材</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="groupDeleteDialog = null"><Icon name="close" :size="13" /></button>
        </div>
        <div class="as-dialog-body">
          <div :class="groupDeleteDialog.mode === 'blocked' ? 'danger-box' : 'notice notice-amber'">
            <Icon name="alert" :size="14" />
            <div>
              <template v-if="groupDeleteDialog.mode === 'blocked'">
                <b>无法删除：</b>{{ groupDeleteDialog.message }}。请先移动或删除该分组内的素材，或先进入分组筛选。
              </template>
              <template v-else>{{ groupDeleteDialog.message }}</template>
            </div>
          </div>
          <div v-if="groupDeleteDialog.mode === 'confirm'" class="field-hint">点击确认后系统会校验分组是否为空，非空分组无法删除。</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" @click="groupDeleteDialog = null">{{ groupDeleteDialog.mode === 'blocked' ? '关闭' : '取消' }}</button>
          <button
            v-if="groupDeleteDialog.mode === 'blocked'"
            type="button"
            class="btn btn-primary"
            data-testid="group-goto-move"
            @click="goMoveGroupAssets(groupDeleteDialog.group)"
          >
去移动素材
</button>
          <button v-else type="button" class="btn btn-danger" :disabled="groupDeleteSaving" data-testid="group-delete-confirm" @click="submitGroupDelete">确认删除分组</button>
        </div>
      </div>
    </div>

    <!-- Asset delete confirm M8 -->
    <div v-if="deleteConfirmTargets.length > 0" class="modal-mask" @click.self="deleteConfirmTargets = []">
      <div v-focus-trap="() => { if (!deleteSaving) deleteConfirmTargets = []; }" class="dialog" role="dialog" aria-modal="true" aria-label="删除素材" data-testid="asset-delete-confirm-dialog">
        <div class="as-dialog-head">
          <div>
            <div class="dialog-title">删除素材</div>
            <div class="dialog-sub">将软删 {{ deleteConfirmTargets.length }} 个素材（{{ deleteConfirmTargets.map((i) => i.name).slice(0, 3).join('、') }}{{ deleteConfirmTargets.length > 3 ? ' 等' : '' }}）</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="deleteConfirmTargets = []"><Icon name="close" :size="13" /></button>
        </div>
        <div class="as-dialog-body">
          <div class="notice notice-amber"><Icon name="alert" :size="14" /><div>删除后素材不再出现在列表与选择器中，原图与记录保留 30 天后清理。</div></div>
          <div v-if="deleteConfirmTargets.some((i) => i.ref_count > 0)" class="danger-box">
            <Icon name="alert" :size="14" /><div>所选素材中有 {{ deleteConfirmTargets.filter((i) => i.ref_count > 0).length }} 个正在被引用，删除会整批取消。</div>
          </div>
          <label class="check-item clickable" style="cursor:pointer">
            <input v-model="deleteConfirmChecked" type="checkbox" class="checkbox" data-testid="delete-ack-checkbox" />
            <span class="ci-title">我确认已核对上述素材的引用情况，执行软删除</span>
          </label>
          <div v-if="deleteError" class="alert-banner" style="margin:0" data-testid="delete-server-error"><Icon name="alert" :size="14" /><div>{{ deleteError }}</div></div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" @click="deleteConfirmTargets = []">取消</button>
          <button type="button" class="btn btn-danger" :disabled="deleteSaving || !deleteConfirmChecked" data-testid="asset-delete-confirm-btn" @click="confirmBatchDelete">
            {{ deleteSaving ? '删除中…' : '确认删除' }}
          </button>
        </div>
      </div>
    </div>

    <!-- Asset 409 ASSET_IN_USE dialog M4 -->
    <div v-if="inUseDialog" class="modal-mask" @click.self="inUseDialog = null">
      <div v-focus-trap="() => (inUseDialog = null)" class="dialog as-dialog-wide" role="dialog" aria-modal="true" :aria-label="inUseDialog.title" data-testid="asset-in-use-dialog">
        <div class="as-dialog-head">
          <div><div class="dialog-title">{{ inUseDialog.title }}</div><div class="dialog-sub">{{ inUseDialog.subtitle }}</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="inUseDialog = null"><Icon name="close" :size="13" /></button>
        </div>
        <div class="as-dialog-body">
          <div class="danger-box"><Icon name="alert" :size="14" /><div>{{ inUseDialog.message }}。请先替换或解除以下引用，再删除该素材。</div></div>
          <div v-if="inUseDialog.groups.length === 0" class="field-hint">暂无来源明细，可稍后点击「引用来源」刷新。</div>
          <template v-for="(group, index) in inUseDialog.groups" :key="index">
            <div v-if="group.assetName" class="as-block-asset-name">素材：{{ group.assetName }}（#A-{{ group.assetId }}）</div>
            <AssetReferenceList v-if="group.refs.length" :items="group.refs" @jumped="inUseDialog = null" />
          </template>
          <div class="field-hint">替换引用后引用数会实时减少；引用数减至 0 时才允许删除（软删）。</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-primary" @click="inUseDialog = null">知道了</button>
        </div>
      </div>
    </div>

    <!-- 403 write permission M7 -->
    <div v-if="forbidDialog.open" class="modal-mask" @click.self="forbidDialog.open = false">
      <div v-focus-trap="() => (forbidDialog.open = false)" class="dialog" role="dialog" aria-modal="true" aria-label="无操作权限" data-testid="asset-forbid-dialog">
        <div class="as-dialog-head">
          <div><div class="dialog-title">无操作权限</div><div class="dialog-sub">当前账号不可执行该操作</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="forbidDialog.open = false"><Icon name="close" :size="13" /></button>
        </div>
        <div class="as-dialog-body">
          <div class="empty-state" style="padding:8px 6px 2px">
            <div class="empty-icon" style="color:var(--red);background:var(--red-soft)"><Icon name="lock" :size="28" /></div>
            <div class="empty-title">缺少操作权限</div>
            <div class="empty-desc" style="margin-bottom:0">{{ forbidDialog.message }}</div>
          </div>
          <div class="notice"><Icon name="info" :size="14" /><div>请联系超级管理员在角色权限中调整；本次操作未执行并已记录失败日志。</div></div>
        </div>
        <div class="dialog-foot"><button type="button" class="btn btn-primary" @click="forbidDialog.open = false">知道了</button></div>
      </div>
    </div>

    <AssetPickerDialog
      :open="pickerOpen"
      :mode="pickerMode"
      :limit="pickerLimit"
      :selected-ids="pickerSelectedIds"
      title="选择素材"
      :caller-label="pickerMode === 'single' ? '商品主图' : '店铺装修轮播'"
      @close="closePicker"
      @confirm="pickerConfirmAndClose"
    />
  </section>
</template>
