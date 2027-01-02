<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue';
import Icon from '../components/Icon.vue';
import ConfirmDialog from '../components/ConfirmDialog.vue';
import AssetPickerDialog from '../components/assets/AssetPickerDialog.vue';
import { api } from '../api/endpoints';
import { ApiClientError } from '../api/client';
import type { CategoryAdminItem, ImageInput, PickerSelected } from '../api/types';
import { route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { sanitizeMerchantMessage } from '../utils/merchantError';
import { CATEGORY_ROW_HEIGHT_PX, CATEGORY_TABLE_COLUMNS, categoryRowView } from '../utils/categoryView';

const items = ref<CategoryAdminItem[]>([]);
const loading = ref(true);
const loadError = ref('');
const sortDrafts = ref<Record<number, string>>({});
const pendingIds = ref<Set<number>>(new Set());
const queryFromRoute = computed(() => route.query.openModal);

const level1List = computed(() => items.value.filter((i) => i.level === 1));
const level2Count = computed(() => items.value.filter((i) => i.level === 2).length);
const totalProductCount = computed(() =>
  items.value.filter((i) => i.level === 2).reduce((acc, i) => acc + i.product_count, 0),
);

function childrenOf(parentId: number): CategoryAdminItem[] {
  return items.value.filter((c) => c.parent_id === parentId);
}

function parentName(item: CategoryAdminItem): string {
  const parent = items.value.find((p) => p.id === item.parent_id);
  return parent ? parent.name : '—';
}

function isFirstLevel1(item: CategoryAdminItem): boolean {
  return items.value.find((i) => i.level === 1)?.id === item.id;
}

async function load(): Promise<void> {
  loading.value = true;
  loadError.value = '';
  try {
    const res = await api.categories();
    items.value = res.items;
    const drafts: Record<number, string> = {};
    for (const item of res.items) drafts[item.id] = String(item.sort_no);
    sortDrafts.value = drafts;
  } catch (err) {
    if (err instanceof ApiClientError && err.status === 403) return;
    loadError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '加载失败') : '加载失败';
  } finally {
    loading.value = false;
  }
}

function markPending(id: number, value: boolean): void {
  const next = new Set(pendingIds.value);
  if (value) next.add(id);
  else next.delete(id);
  pendingIds.value = next;
}

async function saveSort(item: CategoryAdminItem): Promise<void> {
  const nextNo = Number.parseInt(sortDrafts.value[item.id] ?? '', 10);
  if (!Number.isInteger(nextNo) || nextNo === item.sort_no) {
    sortDrafts.value[item.id] = String(item.sort_no);
    return;
  }
  markPending(item.id, true);
  try {
    await api.updateCategory(item.id, { sort_no: nextNo });
    showToast(`排序已更新：${item.name} → ${nextNo}`);
    await load();
  } catch (err) {
    sortDrafts.value[item.id] = String(item.sort_no);
    showToast(err instanceof Error ? sanitizeMerchantMessage(err.message, '排序保存失败') : '排序保存失败');
  } finally {
    markPending(item.id, false);
  }
}

async function move(item: CategoryAdminItem, direction: 'up' | 'down'): Promise<void> {
  if (pendingIds.value.has(item.id)) return;
  markPending(item.id, true);
  try {
    const res = await api.moveCategory(item.id, direction);
    items.value = res.items;
    for (const row of res.items) sortDrafts.value[row.id] = String(row.sort_no);
  } catch (err) {
    showToast(err instanceof Error ? sanitizeMerchantMessage(err.message, '移动失败') : '移动失败');
  } finally {
    markPending(item.id, false);
  }
}

async function toggleStatus(item: CategoryAdminItem): Promise<void> {
  if (pendingIds.value.has(item.id)) return;
  markPending(item.id, true);
  try {
    await api.updateCategory(item.id, { status: item.status === 1 ? 0 : 1 });
    showToast(item.status === 1 ? `已停用「${item.name}」，小程序分类入口隐藏` : `已启用「${item.name}」`);
    await load();
  } catch (err) {
    showToast(err instanceof Error ? sanitizeMerchantMessage(err.message, '状态更新失败') : '状态更新失败');
  } finally {
    markPending(item.id, false);
  }
}

// 分类弹层
const catModalOpen = ref(false);
const catMode = ref<'create-l1' | 'create-l2' | 'edit'>('create-l1');
const editingId = ref<number | null>(null);
const formParentId = ref<number | null>(null);
const formName = ref('');
const formSort = ref('100');
const formStatus = ref(true);
const formImage = ref<ImageInput | null>(null);
const formSaving = ref(false);
const formError = ref('');
const formFieldError = ref('');
const pickerOpen = ref(false);

function openCreateL1(): void {
  catMode.value = 'create-l1';
  editingId.value = null;
  formParentId.value = null;
  formName.value = '';
  formSort.value = String((level1List.value.length + 1) * 10);
  formStatus.value = true;
  formImage.value = null;
  formError.value = '';
  formFieldError.value = '';
  catModalOpen.value = true;
}

function openCreateSub(parent: CategoryAdminItem): void {
  catMode.value = 'create-l2';
  editingId.value = null;
  formParentId.value = parent.id;
  formName.value = '';
  const subs = childrenOf(parent.id);
  formSort.value = String(((subs.length + 1) * 10));
  formStatus.value = true;
  formImage.value = null;
  formError.value = '';
  formFieldError.value = '';
  catModalOpen.value = true;
}

function openEdit(item: CategoryAdminItem): void {
  catMode.value = 'edit';
  editingId.value = item.id;
  formParentId.value = item.parent_id;
  formName.value = item.name;
  formSort.value = String(item.sort_no);
  formStatus.value = item.status === 1;
  formImage.value = item.image_url ? { url: item.image_url, asset_id: item.image_asset_id || undefined } : null;
  formError.value = '';
  formFieldError.value = '';
  catModalOpen.value = true;
}

function onImagePicked(picked: PickerSelected[]): void {
  const first = picked[0];
  if (first) {
    formImage.value = { asset_id: first.asset_id, url: first.url };
    showToast('已选择分类图，保存分类后生效');
  }
  pickerOpen.value = false;
}

async function submitCategory(): Promise<void> {
  if (formSaving.value) return;
  formError.value = '';
  formFieldError.value = '';
  const name = formName.value.trim();
  if (!name || name.length > 20) {
    formFieldError.value = '分类名称需为 1–20 个字符';
    return;
  }
  const sortNo = Number.parseInt(formSort.value, 10);
  if (!Number.isInteger(sortNo)) {
    formFieldError.value = '排序值需为整数';
    return;
  }
  if (catMode.value !== 'edit' && !formImage.value?.url && !formImage.value?.asset_id) {
    formFieldError.value = '新建分类需从素材中心选择 1:1 分类图';
    return;
  }
  formSaving.value = true;
  try {
    const imagePayload = formImage.value || undefined;
    if (catMode.value === 'edit' && editingId.value !== null) {
      await api.updateCategory(editingId.value, {
        name,
        sort_no: sortNo,
        status: formStatus.value ? 1 : 0,
        image: imagePayload,
      });
      showToast(`分类「${name}」已保存`);
    } else {
      await api.createCategory({
        parent_id: formParentId.value,
        name,
        sort_no: sortNo,
        status: formStatus.value ? 1 : 0,
        image: imagePayload,
      });
      showToast(`已新建分类「${name}」`);
    }
    catModalOpen.value = false;
    await load();
  } catch (err) {
    if (err instanceof ApiClientError) {
      if (err.field === 'name' || err.code === 'CATEGORY_NAME_TAKEN') formFieldError.value = sanitizeMerchantMessage(err.message, '分类名称不可用，请修改后重试');
      else formError.value = sanitizeMerchantMessage(err.message, '保存失败，请稍后重试');
    } else {
      formError.value = '保存失败，请稍后重试';
    }
  } finally {
    formSaving.value = false;
  }
}

// 删除二次确认
const confirmOpen = ref(false);
const deletingItem = ref<CategoryAdminItem | null>(null);
const deletingLoading = ref(false);
const deleteError = ref('');
const preBlocked = computed(() => {
  const item = deletingItem.value;
  if (!item) return '';
  if (item.level === 1) {
    const count = childrenOf(item.id).length;
    return count > 0 ? `「${item.name}」下还有 ${count} 个二级分类，请先删除或迁移二级分类` : '';
  }
  return item.product_count > 0 ? `「${item.name}」下还有 ${item.product_count} 个商品，请先迁移或删除商品` : '';
});

function openDelete(item: CategoryAdminItem): void {
  deletingItem.value = item;
  deleteError.value = '';
  confirmOpen.value = true;
}

async function confirmDelete(): Promise<void> {
  if (!deletingItem.value || deletingLoading.value) return;
  deletingLoading.value = true;
  deleteError.value = '';
  try {
    await api.deleteCategory(deletingItem.value.id);
    showToast(`已删除分类「${deletingItem.value.name}」`);
    confirmOpen.value = false;
    await load();
  } catch (err) {
    deleteError.value = err instanceof ApiClientError ? sanitizeMerchantMessage(err.message, '删除失败，请重试') : '删除失败，请重试';
  } finally {
    deletingLoading.value = false;
  }
}

onMounted(async () => {
  await load();
  if (queryFromRoute.value === 'create' && session.canWrite) openCreateL1();
});

watch(() => session.roleKey, () => load());
</script>

<template>
  <section class="page" data-page="cat">
    <Teleport to="#admin-top-actions" defer>
      <span v-if="!session.canWrite" class="chip chip-gray">只读身份</span>
        <button class="btn btn-primary" data-testid="create-cat-btn" @click="openCreateL1">
          <Icon name="plus" :size="14" />新建一级分类
        </button>
    </Teleport>

    <div class="card">
      <div class="card-head">
        <div>
          <div class="card-title">分类列表</div>
          <div class="card-sub" data-testid="cat-summary">
            一级 {{ level1List.length }} 个 · 二级 {{ level2Count }} 个 · 二级商品合计 {{ totalProductCount }} 件
          </div>
        </div>
        <span class="hint">排序值越小越靠前</span>
      </div>

      <div v-if="loadError" class="alert-banner" style="margin:16px 20px 0" data-testid="cat-load-error">
        <Icon name="alert" :size="14" />
        <div style="flex:1">分类加载失败：{{ loadError }}</div>
        <button class="btn-link" @click="load">重新加载</button>
      </div>

      <div class="tbl-wrap">
        <table class="tbl cat-tbl" data-testid="cat-table" :style="{ '--cat-row-h': `${CATEGORY_ROW_HEIGHT_PX}px` }">
          <thead>
            <tr>
              <th v-for="col in CATEGORY_TABLE_COLUMNS" :key="col.key" :style="col.width ? { width: `${col.width}px` } : undefined" :class="{ 'th-right': col.key === 'actions' }">{{ col.label }}</th>
            </tr>
          </thead>
          <tbody v-if="loading">
            <tr v-for="n in 6" :key="n" class="cat-row">
              <td><div class="skeleton" style="width:64px;height:22px"></div></td>
              <td><div style="display:flex;gap:10px;align-items:center"><div class="skeleton" style="width:32px;height:32px;border-radius:8px"></div><div class="skeleton" style="width:180px;height:16px"></div></div></td>
              <td><div class="skeleton" style="width:26px;height:14px"></div></td>
              <td><div class="skeleton" style="width:34px;height:20px;border-radius:99px"></div></td>
              <td><div class="skeleton" style="width:108px;height:14px"></div></td>
              <td><div class="skeleton" style="width:110px;height:14px;margin-left:auto"></div></td>
            </tr>
          </tbody>
          <tbody v-else-if="items.length">
            <template v-for="item in items" :key="item.id">
              <tr class="cat-row" :class="[item.level === 1 ? 'cat-lv1' : 'cat-lv2', { 'first-group': isFirstLevel1(item) }]">
                <td>
                  <div class="sort-cell">
                    <input
                      v-model="sortDrafts[item.id]"
                      class="sort-input"
                      :aria-label="`排序值-${item.name}`"
                      :disabled="pendingIds.has(item.id)"
                      @keyup.enter="saveSort(item)"
                      @blur="saveSort(item)"
                    />
                    <div class="sort-btns">
                      <button class="sort-btn" :aria-label="`上移-${item.name}`" :disabled="pendingIds.has(item.id)" @click="move(item, 'up')"><Icon name="up" :size="10" /></button>
                      <button class="sort-btn" :aria-label="`下移-${item.name}`" :disabled="pendingIds.has(item.id)" @click="move(item, 'down')"><Icon name="down" :size="10" /></button>
                    </div>
                  </div>
                </td>
                <td>
                  <div class="cat-name-cell" :class="{ 'cat-child': item.level === 2 }">
                    <div class="thumb cat-thumb">
                      <img v-if="item.image_url" :src="item.image_url" :alt="item.name" />
                      <span v-else>无图</span>
                    </div>
                    <div class="cat-name-main">
                      <div class="cat-name-line">
                        <span class="cat-name-text" :title="categoryRowView(item, items).name">{{ categoryRowView(item, items).name }}</span>
                        <span v-if="categoryRowView(item, items).showLevelTag" class="level-tag">一级</span>
                        <span v-if="categoryRowView(item, items).showPlaceholderTag" class="tag" style="height:18px;font-size: 11px">待补分类图</span>
                      </div>
                    </div>
                  </div>
                </td>
                <td class="num" data-testid="cat-product-count">{{ categoryRowView(item, items).productCount }}</td>
                <td>
                  <div
                    class="switch sm"
                    :class="{ 'is-on': item.status === 1, 'is-disabled': pendingIds.has(item.id) }"
                    :title="session.canWrite ? '点击切换启停' : '当前账号仅可查看'"
                    role="switch"
                    :aria-checked="item.status === 1"
                    :aria-label="`启停-${item.name}`"
                    tabindex="0"
                    @click="toggleStatus(item)"
                    @keyup.enter="toggleStatus(item)"
                  ></div>
                </td>
                <td class="muted num cat-updated" :title="categoryRowView(item, items).updatedTitle" data-testid="cat-updated-at">{{ categoryRowView(item, items).updatedText }}</td>
                <td class="td-right">
                  <div class="row-actions">
                    <button v-if="item.level === 1" class="btn-link" @click="openCreateSub(item)">添加二级</button>
                    <button class="btn-link" :data-cat-edit="item.id" @click="openEdit(item)">编辑</button>
                    <button class="btn-link danger" :data-cat-delete="item.id" @click="openDelete(item)">删除</button>
                  </div>
                </td>
              </tr>
            </template>
          </tbody>
        </table>

        <div v-if="!loading && !items.length && !loadError" class="empty-state">
          <div class="empty-icon"><Icon name="grid" :size="26" /></div>
          <div class="empty-title">暂无分类</div>
          <div class="empty-desc">新建一级分类后，可在其下继续维护二级分类。</div>
          <button class="btn btn-primary" @click="openCreateL1"><Icon name="plus" :size="14" />新建一级分类</button>
        </div>
      </div>
    </div>

    <!-- 分类编辑/新建弹层 -->
    <div v-if="catModalOpen" class="modal-mask" @click.self="catModalOpen = false">
      <div v-focus-trap="() => { if (!formSaving) catModalOpen = false; }" class="dialog" role="dialog" aria-modal="true" :aria-label="catMode === 'edit' ? '编辑分类' : '新建分类'" data-testid="cat-modal">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">
              {{ catMode === 'edit' ? `编辑${formParentId === null ? '一级' : '二级'}分类` : catMode === 'create-l2' ? '新建二级分类' : '新建一级分类' }}
            </div>
            <div class="dialog-sub">
              <template v-if="catMode === 'create-l1'">上级：无 · 同级名称不可重复</template>
              <template v-else-if="catMode === 'create-l2'">上级：{{ items.find((i) => i.id === formParentId)?.name }} · 二级分类将出现在小程序分类页</template>
              <template v-else>{{ formParentId !== null ? `${parentName({ parent_id: formParentId } as CategoryAdminItem)} / ` : '' }}{{ formName }}</template>
            </div>
          </div>
          <button class="dialog-close" aria-label="关闭" @click="catModalOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="field">
            <label>上级分类</label>
            <select v-if="catMode === 'create-l2'" v-model="formParentId" class="select">
              <option v-for="p in level1List" :key="p.id" :value="p.id">{{ p.name }}</option>
            </select>
            <div v-else class="readonly-line">{{ formParentId === null ? '无（一级分类）' : items.find((i) => i.id === formParentId)?.name }}</div>
            <div class="field-hint">固定两级：二级分类不可再创建下级；已有分类归属不可跨级修改</div>
          </div>
          <div class="field">
            <label>分类图 <span class="req">*</span><span class="chip chip-blue" style="margin-left:6px">从素材库选择</span></label>
            <div class="upload-row">
              <div class="upload-fill is-main" :data-asset-id="formImage?.asset_id || ''" data-testid="cat-image-slot">
                <span class="fill-tag">1:1</span>
                <img v-if="formImage?.url" :src="formImage.url" alt="分类图预览" />
                <span v-else style="font-size: 12px">未选择</span>
              </div>
              <button class="upload-tile" type="button" data-testid="cat-pick-image" @click="pickerOpen = true">
                <Icon name="img" :size="17" /><span>{{ formImage ? '更换' : '选择分类图' }}</span>
              </button>
            </div>
            <div class="field-hint">建议 1:1 正方形图，≥600×600，≤2MB；从素材库选择，保存后生效</div>
          </div>
          <div class="field">
            <label>分类名称 <span class="req">*</span></label>
            <input v-model="formName" class="input" :class="{ 'is-error': formFieldError }" maxlength="20" placeholder="如：连衣裙" data-testid="cat-name-input" />
            <div class="field-hint" style="display:flex;justify-content:space-between"><span>1–20 字；同一父级下不可重名</span><span class="counter">{{ formName.trim().length }} / 20</span></div>
            <div v-if="formFieldError" class="field-error" data-testid="cat-field-error">{{ formFieldError }}</div>
          </div>
          <div class="form-grid cols-2">
            <div class="field">
              <label>排序值</label>
              <input v-model="formSort" class="input num" />
              <div class="field-hint">越小越靠前，建议步长 10</div>
            </div>
            <div class="field">
              <label>状态</label>
              <div class="readonly-line" style="justify-content:space-between">
                <span>{{ formStatus ? '启用中' : '已停用' }}</span>
                <div class="switch sm" :class="{ 'is-on': formStatus }" role="switch" :aria-checked="formStatus" tabindex="0" @click="formStatus = !formStatus" @keyup.enter="formStatus = !formStatus"></div>
              </div>
              <div class="field-hint">停用仅隐藏小程序分类入口</div>
            </div>
          </div>
          <div class="notice"><Icon name="alert" :size="14" /><div>停用或删除分类不会改变已上架商品的状态，商品是否可见只由商品自身状态决定。</div></div>
          <div v-if="formError" class="alert-banner" style="margin:0" data-testid="cat-save-error"><Icon name="alert" :size="14" /><div>{{ formError }}</div></div>
        </div>
        <div class="dialog-foot">
          <button class="btn btn-secondary" @click="catModalOpen = false">取消</button>
          <button class="btn btn-primary" :disabled="formSaving" data-testid="cat-save-btn" @click="submitCategory">{{ formSaving ? '保存中…' : '保存' }}</button>
        </div>
      </div>
    </div>

    <AssetPickerDialog
      :open="pickerOpen"
      mode="single"
      :limit="1"
      :selected-ids="formImage?.asset_id ? [formImage.asset_id] : []"
      title="选择分类图"
      caller-label="分类图（需 1:1、≥600×600、≤2MB）"
      confirm-text="使用此分类图"
      @confirm="onImagePicked"
      @close="pickerOpen = false"
    />

    <ConfirmDialog
      :open="confirmOpen"
      :title="`删除分类「${deletingItem?.name || ''}」？`"
      subtitle="软删后不再出现在后台选择器与小程序分类树"
      body="删除后历史记录保留；同级名称在删除后可再次使用。"
      :pre-blocked-reason="preBlocked"
      :server-error="deleteError"
      :loading="deletingLoading"
      @confirm="confirmDelete"
      @close="confirmOpen = false"
    />
  </section>
</template>

<style scoped>
.cat-tbl .cat-row { height: var(--cat-row-h, 46px); }
.cat-tbl .cat-row td { padding-top: 5px; padding-bottom: 5px; vertical-align: middle; white-space: nowrap; }
.cat-tbl .sort-btn { height: 14px; }
.cat-tbl .thumb.cat-thumb,
.cat-tbl .cat-child .thumb.cat-thumb { width: 32px; height: 32px; border-radius: 8px; font-size: 11px; }
.cat-tbl .cat-name-text { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 420px; }
.cat-tbl .cat-updated { white-space: nowrap; font-size: 12px; }
.cat-tbl .row-actions { gap: 10px; }
</style>
