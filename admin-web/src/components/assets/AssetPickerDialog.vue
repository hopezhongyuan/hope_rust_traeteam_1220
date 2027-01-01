<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { assetApi } from '../../api/assets';
import { ApiClientError } from '../../api/client';
import type { AssetDetail, AssetGroupItem, PickerItem, PickerSelected } from '../../api/types';
import { uploadStore, type UploadTask } from '../../stores/assetUpload';
import { session } from '../../stores/session';
import Icon from '../Icon.vue';
import { vFocusTrap } from '../../utils/dialogFocus';
import { sanitizeMerchantMessage } from '../../utils/merchantError';
import AssetThumb from './AssetThumb.vue';
import UploadTaskList from './UploadTaskList.vue';
import {
  assetThumbSrc,
  formatBytes,
  formatDimension,
  MAX_ASSET_BYTES,
  normalizeImageExt,
  normalizeInitialSelectedIds,
  toggleOrderedSelection,
} from '../../utils/asset';

const props = withDefaults(
  defineProps<{
    open: boolean;
    mode?: 'single' | 'multiple';
    limit?: number;
    ext?: string;
    groupId?: string;
    selectedIds?: number[];
    title?: string;
    callerLabel?: string;
    confirmText?: string;
  }>(),
  {
    mode: 'multiple',
    limit: 9,
    ext: '',
    groupId: 'all',
    selectedIds: () => [],
    title: '选择素材',
    callerLabel: '',
    confirmText: '',
  },
);

const emit = defineEmits<{
  confirm: [items: PickerSelected[]];
  close: [];
}>();

const effectiveMode = computed<'single' | 'multiple'>(() => (props.mode === 'single' ? 'single' : 'multiple'));
const effectiveLimit = computed(() => (effectiveMode.value === 'single' ? 1 : Math.min(50, Math.max(1, props.limit || 9))));

const keyword = ref('');
const extFilter = ref('');
const groupFilter = ref('all');
const page = ref(1);
const pageSize = 10;
const groups = ref<AssetGroupItem[]>([]);
const items = ref<PickerItem[]>([]);
const selected = ref<PickerSelected[]>([]);
const pendingInitialIds = ref<number[]>([]);
const total = ref(0);
const loading = ref(false);
const refreshing = ref(false);
const loadError = ref('');
const forbidden = ref(false);
const notice = ref('');
const confirming = ref(false);
const uploadNotice = ref('');
const uploadGroupId = ref<number | null>(null);
const fileInputRef = ref<HTMLInputElement | null>(null);

let requestSeq = 0;
let unsubscribeUpload: (() => void) | null = null;
const ownedTaskIds = new Set<string>();

const currentSelectedIds = computed(() => selected.value.map((item) => item.asset_id));
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / pageSize)));
const limitReached = computed(() => selected.value.length >= effectiveLimit.value);

const ownedTasks = computed(() => uploadStore.items.filter((task) => ownedTaskIds.has(task.id)).slice(0, 5));

async function loadGroups(): Promise<void> {
  try {
    const res = await assetApi.groups();
    groups.value = res.items;
  } catch {
    // list errors are surfaced by loadPicker
  }
}


async function loadPicker(showSkeleton = true): Promise<void> {
  const seq = ++requestSeq;
  if (showSkeleton) loading.value = true;
  else refreshing.value = true;
  loadError.value = '';
  forbidden.value = false;
  try {
    let workingIds = pendingInitialIds.value.length ? [...pendingInitialIds.value] : [...currentSelectedIds.value];
    let removedDeleted = 0;
    for (let attempt = 0; attempt <= 20; attempt++) {
      try {
        const res = await assetApi.picker({
          mode: effectiveMode.value,
          limit: effectiveLimit.value,
          group_id: groupFilter.value !== 'all' ? groupFilter.value : undefined,
          ext: extFilter.value || undefined,
          keyword: keyword.value.trim() || undefined,
          selected_ids: workingIds.length ? workingIds.join(',') : undefined,
          page: page.value,
          size: pageSize,
          compact: true,
        });
        if (seq !== requestSeq) return;
        items.value = res.items;
        total.value = res.total;
        page.value = res.page;
        selected.value = res.selected;
        pendingInitialIds.value = [];
        if (removedDeleted > 0) {
          notice.value = `有 ${removedDeleted} 个已选素材已被删除，已自动取消选中且不可再选`;
        }
        return;
      } catch (err) {
        if (
          err instanceof ApiClientError &&
          err.status === 409 &&
          err.code === 'ASSET_DELETED' &&
          workingIds.length > 0
        ) {
          const match = /素材\s+(\d+)\s+已删除/.exec(err.message);
          const removed = match ? Number(match[1]) : workingIds[0];
          const before = workingIds.length;
          workingIds = workingIds.filter((id) => id !== removed);
          if (workingIds.length === before) workingIds = workingIds.slice(1);
          removedDeleted += 1;
          if (seq === requestSeq) {
            selected.value = selected.value.filter((item) => workingIds.includes(item.asset_id));
          }
          continue;
        }
        throw err;
      }
    }
  } catch (err) {
    if (seq !== requestSeq) return;
    loadError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '素材加载失败') : '素材加载失败';
    forbidden.value = err instanceof ApiClientError && err.status === 403;
  } finally {
    if (seq === requestSeq) {
      loading.value = false;
      refreshing.value = false;
    }
  }
}

function applyOpenState(): void {
  keyword.value = '';
  extFilter.value = props.ext || '';
  groupFilter.value = props.groupId || 'all';
  page.value = 1;
  notice.value = '';
  uploadNotice.value = '';
  forbidden.value = false;
  ownedTaskIds.clear();
  uploadGroupId.value = groupFilter.value && !['all', 'ungrouped'].includes(groupFilter.value)
    ? Number(groupFilter.value)
    : null;
  const initial = normalizeInitialSelectedIds(props.selectedIds || [], effectiveLimit.value);
  pendingInitialIds.value = initial.ids;
  selected.value = [];
  items.value = [];
  total.value = 0;
  loading.value = true;
  if (initial.truncated) {
    notice.value = `初始已选素材超过上限 ${effectiveLimit.value} 张，已回显前 ${effectiveLimit.value} 个；可清空后重新选择`;
  }
  void loadPicker(true);
  void loadGroups();
}

function onSelectGroup(value: string): void {
  groupFilter.value = value;
  page.value = 1;
  void loadPicker(true);
}

function onFilterChange(): void {
  page.value = 1;
  void loadPicker(true);
}

let keywordTimer: ReturnType<typeof setTimeout> | undefined;
function onKeywordInput(): void {
  if (keywordTimer) clearTimeout(keywordTimer);
  keywordTimer = setTimeout(() => onFilterChange(), 300);
}

function clearFilters(): void {
  keyword.value = '';
  extFilter.value = props.ext || '';
  groupFilter.value = 'all';
  page.value = 1;
  void loadPicker(true);
}

function syncLocalSelectable(): void {
  const selectedSet = new Set(currentSelectedIds.value);
  const full = selected.value.length >= effectiveLimit.value;
  items.value = items.value.map((entry) => {
    const isSel = selectedSet.has(entry.id);
    const selectable = isSel || !full;
    return {
      ...entry,
      selected: isSel,
      selectable,
      unselectable_reason: selectable ? null : '已达上限',
    };
  });
}

function onToggleItem(item: PickerItem): void {
  if (item.status !== 'active') {
    notice.value = '该素材已删除，不可选择';
    return;
  }
  if (currentSelectedIds.value.includes(item.id)) {
    selected.value = selected.value.filter((entry) => entry.asset_id !== item.id);
    notice.value = '';
    syncLocalSelectable();
    return;
  }
  if (!item.selectable || limitReached.value) {
    notice.value = `已达选择上限（最多 ${effectiveLimit.value} 张），其余素材已置灰不可选；再次点击已选素材可取消`;
    return;
  }
  if (item.bytes > MAX_ASSET_BYTES) {
    notice.value = '该素材超过 5MB 大小限制，不可选择';
    return;
  }
  if (props.ext) {
    const candidateExt = normalizeImageExt(item.ext || item.name);
    const allowedExts = props.ext.split(',').map((part) => normalizeImageExt(part)).filter(Boolean);
    if (allowedExts.length && !allowedExts.includes(candidateExt)) {
      notice.value = `当前仅支持选择 ${props.ext} 格式，${item.ext} 格式不可选`;
      return;
    }
  }
  notice.value = '';
  selected.value = [
    ...selected.value,
    { asset_id: item.id, url: item.url, name: item.name, ext: item.ext, width: item.width, height: item.height },
  ];
  syncLocalSelectable();
}

function orderBadge(itemId: number): number {
  return currentSelectedIds.value.indexOf(itemId) + 1;
}

function pickerUploadGroupName(id: number | null): string {
  if (!id) return '未分组';
  return groups.value.find((group) => group.id === id)?.name || `分组 #${id}`;
}

function onUploadFiles(event: Event): void {
  const input = event.target as HTMLInputElement;
  const files = Array.from(input.files || []);
  input.value = '';
  if (!files.length) return;
  uploadNotice.value = '';
  notice.value = '';
  const res = uploadStore.enqueue(files, uploadGroupId.value);
  if (res.accepted) {
    for (const id of res.taskIds) ownedTaskIds.add(id);
    uploadNotice.value = `已加入 ${res.taskIds.length} 个文件，上传成功即入库并自动选中（最多并发 3 个）`;
  } else {
    uploadNotice.value = res.rejection?.message || '上传批次被拒绝';
  }
}

function handleUploaded(asset: AssetDetail, task: UploadTask): void {
  if (!props.open || !ownedTaskIds.has(task.id)) return;
  if (asset.status !== 'active') return;
  if (currentSelectedIds.value.includes(asset.id)) return;
  const result = toggleOrderedSelection(
    selected.value,
    { asset_id: asset.id, url: asset.url, name: asset.name, ext: asset.ext, width: asset.width, height: asset.height },
    effectiveLimit.value,
  );
  uploadNotice.value = result.changed
    ? `「${asset.name}」上传成功已入库并自动选中${asset.size_warning ? `（${asset.size_warning}）` : ''}`
    : `「${asset.name}」已上传入库，但已达选择上限 ${effectiveLimit.value} 张，未自动选中`;
  if (result.changed) {
    selected.value = result.next;
    keyword.value = '';
    groupFilter.value = task.groupId ? String(task.groupId) : 'ungrouped';
    page.value = 1;
  }
  void loadPicker(false);
}

async function confirmSelection(): Promise<void> {
  if (confirming.value || selected.value.length === 0) return;
  confirming.value = true;
  notice.value = '';
  try {
    const res = await assetApi.picker({
      mode: effectiveMode.value,
      limit: effectiveLimit.value,
      selected_ids: currentSelectedIds.value.join(','),
      page: 1,
      size: 1,
      compact: true,
    });
    emit('confirm', res.selected);
  } catch (err) {
    if (err instanceof ApiClientError && err.code === 'ASSET_DELETED') {
      notice.value = '素材已被删除，请移除后重新选择。';
      void loadPicker(false);
    } else if (err instanceof ApiClientError && err.status === 403) {
      forbidden.value = true;
      notice.value = '当前账号没有查看素材的权限，本次选择未生效。';
    } else {
      notice.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '确认选择失败') : '确认选择失败';
    }
  } finally {
    confirming.value = false;
  }
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape' && props.open) emit('close');
}

watch(
  () => [props.open, props.mode, props.limit] as const,
  ([open]) => {
    if (open) {
      applyOpenState();
      unsubscribeUpload = uploadStore.onSuccess(handleUploaded);
      window.addEventListener('keydown', onKeydown);
    } else {
      requestSeq += 1;
      if (keywordTimer) clearTimeout(keywordTimer);
      unsubscribeUpload?.();
      unsubscribeUpload = null;
      window.removeEventListener('keydown', onKeydown);
    }
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  unsubscribeUpload?.();
  if (keywordTimer) clearTimeout(keywordTimer);
  window.removeEventListener('keydown', onKeydown);
});
</script>

<template>
  <div v-if="open" class="modal-mask as-picker-mask" data-testid="asset-picker-modal" @click.self="emit('close')">
    <div v-focus-trap="() => emit('close')" class="as-picker" role="dialog" aria-modal="true" :aria-label="title">
      <div class="as-picker-head">
        <div>
          <div class="as-picker-title">
            {{ title }}
            <span v-if="effectiveMode === 'single'" class="chip chip-gray">单选</span>
            <span v-else class="chip chip-amber">多选 · 最多 {{ effectiveLimit }} 张</span>
          </div>
          <div class="as-picker-sub">
            <span v-if="callerLabel">{{ callerLabel }} · </span>
            <template v-if="effectiveMode === 'single'">已选 <b class="num">{{ selected.length }}</b> / 1 张；再次点击已选素材可取消</template>
            <template v-else>已选 <b class="num">{{ selected.length }}</b> / {{ effectiveLimit }} 张；再次点击已选素材可取消，确认顺序即回填顺序</template>
          </div>
        </div>
        <div class="as-picker-head-actions">
          <label v-if="session.canAssetUpload" class="as-picker-upload-group" title="弹窗内新上传素材归入的分组">
            <span>上传至</span>
            <select v-model="uploadGroupId" class="select">
              <option :value="null">未分组</option>
              <option v-for="group in groups" :key="group.id" :value="group.id">{{ group.name }}</option>
            </select>
          </label>
          <button
            v-if="session.canAssetUpload"
            type="button"
            class="btn btn-sm btn-secondary"
            data-testid="picker-upload-btn"
            @click="fileInputRef?.click()"
          >
            <Icon name="upload" :size="13" />上传新素材
          </button>
          <input
            ref="fileInputRef"
            type="file"
            multiple
            accept=".jpg,.jpeg,.png,.webp,image/jpeg,image/png,image/webp"
            style="display:none"
            aria-hidden="true"
            tabindex="-1"
            data-testid="picker-upload-input"
            @change="onUploadFiles"
          />
          <button type="button" class="dialog-close" aria-label="关闭选择器" data-testid="picker-close-btn" @click="emit('close')">
            <Icon name="close" :size="13" />
          </button>
        </div>
      </div>

      <div class="as-picker-tools">
        <div class="as-search">
          <Icon name="search" :size="14" />
          <input v-model="keyword" class="input" placeholder="搜索素材名称" data-testid="picker-keyword" @input="onKeywordInput" />
        </div>
        <select
          v-model="extFilter"
          class="select"
          :disabled="Boolean(props.ext)"
          title="按格式筛选"
          data-testid="picker-ext"
          @change="onFilterChange"
        >
          <option value="">全部格式</option>
          <option value="jpg">jpg</option>
          <option value="png">png</option>
          <option value="webp">webp</option>
        </select>
        <span class="hint" style="margin-left:auto">共 {{ total }} 个有效素材</span>
      </div>

      <div v-if="notice" class="as-picker-banner" data-testid="picker-notice">
        <Icon name="info" :size="14" /><span>{{ notice }}</span>
        <button type="button" class="btn-link" style="margin-left:auto" @click="notice = ''">关闭</button>
      </div>

      <div v-if="ownedTasks.length > 0 || uploadNotice" class="as-picker-upload-strip" data-testid="picker-upload-strip">
        <div v-if="uploadNotice" class="as-picker-upload-note">{{ uploadNotice }}</div>
        <UploadTaskList v-if="ownedTasks.length" :tasks="ownedTasks" compact :group-name="pickerUploadGroupName" />
      </div>

      <div v-if="forbidden" class="as-picker-forbidden" data-testid="picker-forbidden">
        <div class="empty-icon"><Icon name="lock" :size="28" /></div>
        <div class="empty-title">无权限查看素材</div>
        <div class="empty-desc">当前角色「{{ session.role.roleLabel }}」无法浏览素材，请联系管理员开通素材查看权限。</div>
      </div>

      <div v-else class="as-picker-body">
        <aside class="as-picker-rail">
          <div class="as-rail-title">分组</div>
          <button type="button" class="as-group-item" :class="{ 'is-active': groupFilter === 'all' }" @click="onSelectGroup('all')">
            <Icon name="grid" :size="14" /><span class="as-group-name">全部素材</span>
          </button>
          <button
            v-for="group in groups"
            :key="group.id"
            type="button"
            class="as-group-item"
            :class="{ 'is-active': groupFilter === String(group.id) }"
            @click="onSelectGroup(String(group.id))"
          >
            <Icon name="folder" :size="14" /><span class="as-group-name">{{ group.name }}</span>
            <span class="as-group-count">{{ group.asset_count }}</span>
          </button>
          <button type="button" class="as-group-item" :class="{ 'is-active': groupFilter === 'ungrouped' }" @click="onSelectGroup('ungrouped')">
            <Icon name="folder" :size="14" /><span class="as-group-name">未分组</span>
          </button>
        </aside>

        <div class="as-picker-content">
          <div v-if="loading" class="as-picker-grid" data-testid="picker-skeleton">
            <div v-for="n in 10" :key="n" class="as-card-skeleton">
              <div class="skeleton" style="aspect-ratio:1;border-radius:0"></div>
              <div class="skeleton" style="height:12px;margin:9px 9px 0"></div>
            </div>
          </div>

          <div v-else-if="loadError" class="as-state-box" data-testid="picker-error">
            <div class="empty-icon"><Icon name="alert" :size="24" /></div>
            <div class="as-state-title">素材加载失败</div>
            <p class="as-state-desc">{{ loadError }}</p>
            <button type="button" class="btn btn-sm btn-primary" @click="loadPicker(true)">重试</button>
          </div>

          <div v-else-if="items.length === 0" class="empty-state" data-testid="picker-empty">
            <div class="empty-icon"><Icon name="img" :size="28" /></div>
            <div class="empty-title">{{ keyword || extFilter || groupFilter !== 'all' ? '没有符合筛选条件的素材' : '该分组还没有素材' }}</div>
            <div class="empty-desc">换个关键词或清除筛选，或点击右上角「上传新素材」直接上传。</div>
            <button type="button" class="btn btn-sm btn-secondary" @click="clearFilters">清除筛选</button>
          </div>

          <div v-else class="as-picker-grid" :class="{ 'is-refreshing': refreshing }" data-testid="picker-grid">
            <div
              v-for="item in items"
              :key="item.id"
              role="button"
              tabindex="0"
              class="as-card"
              :class="{
                'is-sel': currentSelectedIds.includes(item.id),
                'is-disabled': !item.selected && (!item.selectable || limitReached),
              }"
              :aria-disabled="!item.selectable && !item.selected"
              :title="!item.selectable && !item.selected ? item.unselectable_reason || '已达上限' : item.name"
              :data-testid="`picker-item-${item.id}`"
              @click="onToggleItem(item)"
              @keydown.enter.prevent="onToggleItem(item)"
            >
              <AssetThumb :id="item.id" :src="assetThumbSrc(item)" :alt="item.name" :width="item.width" :height="item.height" :show-dim="true">
                <span v-if="currentSelectedIds.includes(item.id)" class="as-seldot"><Icon name="check" :size="11" /></span>
                <span v-if="effectiveMode === 'multiple' && currentSelectedIds.includes(item.id)" class="as-order-badge num">{{ orderBadge(item.id) }}</span>
              </AssetThumb>
              <div class="as-card-body">
                <div class="as-card-name">{{ item.name }}</div>
                <div class="as-card-meta">
                  <span>{{ formatBytes(item.bytes) }}</span>
                  <template v-if="!item.selected && (!item.selectable || limitReached)">
                    <span class="as-limit-label">已达上限</span>
                  </template>
                  <span v-else class="as-ext-label">{{ item.ext }}</span>
                </div>
              </div>
            </div>
          </div>

          <div class="as-picker-pager">
            <button type="button" class="pg" :disabled="page <= 1" @click="page -= 1; loadPicker(true)">上一页</button>
            <span class="hint num">第 {{ page }} / {{ totalPages }} 页</span>
            <button type="button" class="pg" :disabled="page >= totalPages" @click="page += 1; loadPicker(true)">下一页</button>
          </div>
        </div>
      </div>

      <div class="as-picker-foot">
        <div class="as-picker-sel-info">
          <div class="as-mini-stack">
            <div v-for="item in selected.slice(0, 5)" :key="item.asset_id" class="as-mini-thumb" :title="item.name">
              <img :src="assetThumbSrc(item)" :alt="item.name" />
              <span v-if="effectiveMode === 'multiple'" class="as-mini-order num">{{ currentSelectedIds.indexOf(item.asset_id) + 1 }}</span>
            </div>
            <div v-if="selected.length > 5" class="as-mini-more num">+{{ selected.length - 5 }}</div>
          </div>
          <span>
            已选 <b>{{ selected.length }}</b> / {{ effectiveLimit }} 张
            <template v-if="selected[0] && effectiveMode === 'single'"> · {{ formatDimension(selected[0].width, selected[0].height) }}</template>
          </span>
          <button v-if="selected.length" type="button" class="btn-link muted-link" @click="selected = []; syncLocalSelectable()">清空已选</button>
        </div>
        <div class="as-picker-foot-actions">
          <button type="button" class="btn btn-sm btn-secondary" @click="emit('close')">取消</button>
          <button
            type="button"
            class="btn btn-sm btn-primary"
            :disabled="selected.length === 0 || confirming"
            data-testid="picker-confirm-btn"
            @click="confirmSelection"
          >
{{ confirming ? '校验中…' : confirmText || (effectiveMode === 'single' ? '使用该图片' : '确认选择') }}
</button>
        </div>
      </div>
    </div>
  </div>
</template>
