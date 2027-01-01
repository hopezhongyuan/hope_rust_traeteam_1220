<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import InventoryModal from './InventoryModal.vue';
import SkuPickerDialog from './SkuPickerDialog.vue';
import Icon from './Icon.vue';
import { api } from '../api/endpoints';
import { ApiClientError } from '../api/client';
import type { CategoryAdminItem, InventoryBalanceItem, StocktakeOrderDetail } from '../api/types';
import { session } from '../stores/session';
import { MAX_STOCKTAKE_SKUS } from '../utils/inventory';
import { categoryFilterOptions } from '../utils/inventory-data';
import { sanitizeMerchantMessage } from '../utils/merchantError';

const props = defineProps<{ open: boolean; categories: CategoryAdminItem[] }>();
const emit = defineEmits<{ close: []; created: [detail: StocktakeOrderDetail] }>();

const scope = ref<'all' | 'category' | 'sku'>('all');
const categoryId = ref('');
const selectedSkus = ref<InventoryBalanceItem[]>([]);
const remark = ref('');
const pickerOpen = ref(false);
const loading = ref(false);
const error = ref('');
const errorCode = ref('');
const categoryOptions = computed(() => categoryFilterOptions(props.categories));

watch(
  () => props.open,
  (open) => {
    if (!open) return;
    scope.value = 'all';
    categoryId.value = '';
    selectedSkus.value = [];
    remark.value = '';
    error.value = '';
    errorCode.value = '';
  },
);

function validate(): boolean {
  if (scope.value === 'category' && !categoryId.value) {
    error.value = '请选择要盘点的分类';
    errorCode.value = '';
    return false;
  }
  if (scope.value === 'sku' && !selectedSkus.value.length) {
    error.value = '请至少选择 1 个 SKU 进行抽盘';
    errorCode.value = '';
    return false;
  }
  return true;
}

async function submit(): Promise<void> {
  if (loading.value || !validate()) return;
  loading.value = true;
  error.value = '';
  errorCode.value = '';
  try {
    const detail = await api.stocktakeCreate({
      scope: scope.value,
      category_id: scope.value === 'category' ? Number(categoryId.value) : null,
      sku_ids: scope.value === 'sku' ? selectedSkus.value.map((s) => s.sku_id) : [],
      remark: remark.value.trim() || undefined,
    });
    emit('created', detail);
    emit('close');
  } catch (err) {
    if (err instanceof ApiClientError) {
      if (err.status === 403) return;
      errorCode.value = err.code;
      error.value =
        err.code === 'STOCKTAKE_DRAFT_EXISTS'
          ? `${sanitizeMerchantMessage(err.message, '该 SKU 已有草稿盘点单')}。同一 SKU 同时只允许一张草稿盘点单，请先在列表中继续录入或删除已有草稿。`
          : sanitizeMerchantMessage(err.message, '创建盘点单失败，请稍后重试');
    } else {
      error.value = '创建盘点单失败，请稍后重试';
    }
  } finally {
    loading.value = false;
  }
}
</script>

<template>
  <InventoryModal
    :open="open"
    title="新建盘点单"
    subtitle="保存后即生成时点快照，快照数量不可直接修改"
    confirm-text="生成快照并进入录入"
    cancel-text="取消"
    :loading="loading"
    :server-error="error"
    test-id="new-stocktake-modal"
    @close="emit('close')"
    @confirm="submit"
  >
    <div class="field">
      <label>盘点范围 <span class="req">*</span></label>
      <div class="scope-options">
        <label class="checkline"><input v-model="scope" type="radio" value="all" class="checkbox" />全盘 · 全部有效 SKU</label>
        <label class="checkline"><input v-model="scope" type="radio" value="category" class="checkbox" />按分类 · 选择一个分类下的 SKU（含下级分类）</label>
        <label class="checkline"><input v-model="scope" type="radio" value="sku" class="checkbox" />按 SKU · 指定 1–{{ MAX_STOCKTAKE_SKUS }} 个 SKU 抽盘</label>
      </div>
    </div>

    <div v-if="scope === 'category'" class="field">
      <label>盘点分类 <span class="req">*</span></label>
      <select v-model="categoryId" class="select">
        <option value="">请选择分类</option>
        <option v-for="c in categoryOptions" :key="c.id" :value="String(c.id)">
          {{ c.label }}
        </option>
      </select>
      <div class="field-hint">保存时记录该分类当前在库数量作为快照。</div>
    </div>

    <div v-if="scope === 'sku'" class="field">
      <label>抽盘 SKU <span class="req">*</span></label>
      <button type="button" class="btn btn-secondary" @click="pickerOpen = true">
        <Icon name="plus" :size="13" />选择 SKU（已选 {{ selectedSkus.length }}）
      </button>
      <div v-if="selectedSkus.length" class="sku-chips">
        <span v-for="s in selectedSkus" :key="s.sku_id" class="sku-chip mono">
          {{ s.sku_code || `#${s.sku_id}` }}
          <button type="button" aria-label="移除" @click="selectedSkus = selectedSkus.filter((x) => x.sku_id !== s.sku_id)">
            <Icon name="close" :size="11" />
          </button>
        </span>
      </div>
    </div>

    <div class="field">
      <label>盘点备注</label>
      <input v-model="remark" class="input" maxlength="255" placeholder="选填，例如盘点事由" />
    </div>

    <details v-if="errorCode && session.isSuperAdmin" class="tech-details">
      <summary>技术详情</summary>
      <div class="tech-details-body"><span class="mono">错误码：{{ errorCode }}</span></div>
    </details>
    <div class="notice">
      <Icon name="clock" :size="14" />
      <div>保存快照后仍可正常出入库；提交时会校验快照差异并要求重算后再确认。同一 SKU 同时仅允许一张草稿盘点单。</div>
    </div>

    <SkuPickerDialog
      :open="pickerOpen"
      :multiple="true"
      :selected-items="selectedSkus"
      :max="MAX_STOCKTAKE_SKUS"
      @close="pickerOpen = false"
      @confirm="selectedSkus = $event"
    />
  </InventoryModal>
</template>
