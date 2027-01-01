<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import InventoryModal from '../components/InventoryModal.vue';
import SkuPickerDialog from '../components/SkuPickerDialog.vue';
import { api } from '../api/endpoints';
import { ApiClientError } from '../api/client';
import type { InventoryBalanceItem, StockInOrderDetail } from '../api/types';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { internalToolsVisible } from '../stores/internalAccess';
import { formatFullTime } from '../utils/format';
import { creatorLabel, formatQty, idemKeyLabel, MAX_LINE_QTY, parseIntegerInput } from '../utils/inventory';
import { fetchBalanceMap } from '../utils/inventory-data';

import { sanitizeMerchantMessage } from '../utils/merchantError';
interface EditLine {
  key: number;
  sku_id: number | null;
  sku_code: string | null;
  product_name: string;
  spec_text: string;
  spu_code: string | null;
  qtyText: string;
  remark: string;
}

const LIST_PATH = '/admin/inventory/in';
let nextLineKey = 1;
function blankLine(): EditLine {
  return { key: nextLineKey++, sku_id: null, sku_code: null, product_name: '', spec_text: '', spu_code: null, qtyText: '', remark: '' };
}

const initialId = Number.parseInt(route.query.id || '', 10) || null;
const orderId = ref<number | null>(initialId);
const detail = ref<StockInOrderDetail | null>(null);
const docNo = ref('');
const status = ref('draft');
const sourceType = ref('manual');
const createdAt = ref('');
const submittedAt = ref<string | null>(null);
const createdBy = ref<number | null>(null);
const formRemark = ref('');
const lines = ref<EditLine[]>([blankLine()]);
const balanceMap = ref<Map<number, InventoryBalanceItem>>(new Map());

const loading = ref(Boolean(initialId));
const loadError = ref('');
const saving = ref(false);
const submitting = ref(false);
const validationTouched = ref(false);
const actionError = ref('');
const actionErrorCode = ref('');

const pickerIndex = ref<number | null>(null);
const confirmOpen = ref(false);
const confirmRemark = ref('');
const modalError = ref('');
const dupOpen = ref(false);

const isReadonly = computed(() => status.value === 'submitted' || route.query.mode === 'view');
const internalToolsOn = computed(() => internalToolsVisible());

function rowQty(row: EditLine): number | null {
  return parseIntegerInput(row.qtyText, 1, MAX_LINE_QTY);
}

const duplicateIds = computed(() => {
  const seen = new Set<number>();
  const dup = new Set<number>();
  for (const row of lines.value) {
    if (row.sku_id === null) continue;
    if (seen.has(row.sku_id)) dup.add(row.sku_id);
    seen.add(row.sku_id);
  }
  return dup;
});

const totalQty = computed(() => lines.value.reduce((sum, row) => sum + (rowQty(row) || 0), 0));
const validLineCount = computed(() => lines.value.filter((row) => row.sku_id !== null && rowQty(row) !== null).length);

function qtyInvalid(row: EditLine): boolean {
  return row.qtyText.trim() !== '' && rowQty(row) === null;
}

function validateForm(): boolean {
  validationTouched.value = true;
  if (!lines.value.length) {
    actionError.value = '请至少添加 1 行 SKU 明细';
    return false;
  }
  const missing = lines.value.some((row) => row.sku_id === null);
  const badQty = lines.value.some((row) => rowQty(row) === null);
  if (missing || badQty) {
    actionError.value = missing ? '请为每一行选择 SKU' : `数量需为 1–${MAX_LINE_QTY.toLocaleString('en-US')} 的正整数`;
    return false;
  }
  if (duplicateIds.value.size) {
    actionError.value = '同一入库单内 SKU 不可重复，请合并或删除重复行';
    return false;
  }
  actionError.value = '';
  return true;
}

function applyDetail(d: StockInOrderDetail, balances?: Map<number, InventoryBalanceItem>): void {
  detail.value = d;
  docNo.value = d.doc_no;
  status.value = d.status;
  sourceType.value = d.source_type;
  createdAt.value = d.created_at;
  submittedAt.value = d.submitted_at;
  createdBy.value = d.created_by;
  formRemark.value = d.remark || '';
  lines.value = d.items.map((item) => {
    const bal = balances?.get(item.sku_id);
    return {
      key: nextLineKey++,
      sku_id: item.sku_id,
      sku_code: item.sku_code,
      product_name: item.product_name || '—',
      spec_text: item.spec_text || '',
      spu_code: bal?.spu_code || null,
      qtyText: String(item.qty),
      remark: item.remark || '',
    };
  });
}

async function loadDetail(id: number): Promise<void> {
  loading.value = true;
  loadError.value = '';
  try {
    const d = await api.stockInDetail(id);
    let balances: Map<number, InventoryBalanceItem> | undefined;
    try {
      balances = await fetchBalanceMap(d.items);
      balanceMap.value = balances;
    } catch {
      balances = undefined;
    }
    applyDetail(d, balances);
  } catch (err) {
    if (err instanceof ApiClientError && err.status === 403) return;
    loadError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '加载失败') : '加载失败';
  } finally {
    loading.value = false;
  }
}

function syncDraftUrl(id: number): void {
  const hash = `#/admin/inventory/in/new?id=${id}`;
  history.replaceState(null, '', `${location.pathname}${location.search}${hash}`);
}

async function saveDraft(silent = false): Promise<boolean> {
  if (isReadonly.value || saving.value || submitting.value) return false;
  if (!validateForm()) return false;
  saving.value = true;
  actionError.value = '';
  actionErrorCode.value = '';
  const items = lines.value.map((row) => ({ sku_id: row.sku_id as number, qty: rowQty(row) as number, remark: row.remark.trim() || null }));
  try {
    const d = orderId.value
      ? await api.stockInUpdate(orderId.value, { remark: formRemark.value, items })
      : await api.stockInCreate({ remark: formRemark.value, items });
    applyDetail(d, balanceMap.value);
    if (!orderId.value) orderId.value = d.id;
    syncDraftUrl(d.id);
    if (!silent) showToast(`草稿已保存：${d.doc_no}`);
    return true;
  } catch (err) {
    if (err instanceof ApiClientError) {
      if (err.status === 403) return false;
      actionErrorCode.value = err.code;
      actionError.value = sanitizeMerchantMessage(err.message);
    } else {
      actionError.value = '保存草稿失败，请稍后重试';
    }
    return false;
  } finally {
    saving.value = false;
  }
}

async function openSubmitConfirm(): Promise<void> {
  if (isReadonly.value) return;
  if (await saveDraft(true)) {
    confirmRemark.value = formRemark.value;
    modalError.value = '';
    confirmOpen.value = true;
  }
}

function buildPayloadItems(): Array<{ sku_id: number; qty: number; remark: string | null }> {
  return lines.value.map((row) => ({ sku_id: row.sku_id as number, qty: rowQty(row) as number, remark: row.remark.trim() || null }));
}

async function confirmSubmit(): Promise<void> {
  if (!orderId.value || submitting.value) return;
  submitting.value = true;
  modalError.value = '';
  try {
    const remark = confirmRemark.value;
    formRemark.value = remark;
    await api.stockInUpdate(orderId.value, { remark, items: buildPayloadItems() });
    const d = await api.stockInSubmit(orderId.value);
    applyDetail(d, balanceMap.value);
    confirmOpen.value = false;
    showToast(`已提交：在库增加 ${formatQty(d.total_qty)} 件，单据 ${d.doc_no} 已生效`);
  } catch (err) {
    if (err instanceof ApiClientError && err.status === 403) return;
    modalError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '提交失败，请稍后重试') : '提交失败，请稍后重试';
  } finally {
    submitting.value = false;
  }
}

async function repeatSubmit(): Promise<void> {
  if (!orderId.value || submitting.value) return;
  submitting.value = true;
  actionError.value = '';
  try {
    const d = await api.stockInSubmit(orderId.value);
    const wasSubmitted = status.value === 'submitted';
    applyDetail(d, balanceMap.value);
    if (wasSubmitted) dupOpen.value = true;
    else showToast(`入库单 ${d.doc_no} 已提交`);
  } catch (err) {
    if (!(err instanceof ApiClientError && err.status === 403)) {
      actionError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '提交失败') : '提交失败';
    }
  } finally {
    submitting.value = false;
  }
}

function openPicker(index: number): void {
  if (!isReadonly.value) pickerIndex.value = index;
}

function onSkuPicked(item: InventoryBalanceItem): void {
  if (pickerIndex.value === null) return;
  const row = lines.value[pickerIndex.value];
  if (!row) return;
  row.sku_id = item.sku_id;
  row.sku_code = item.sku_code;
  row.product_name = item.product_name;
  row.spec_text = item.spec_text;
  row.spu_code = item.spu_code;
  const next = new Map(balanceMap.value);
  next.set(item.sku_id, item);
  balanceMap.value = next;
  validationTouched.value = false;
  actionError.value = '';
}

function goLedger(): void {
  if (docNo.value) navigate('/admin/inventory/ledger', { doc_no: docNo.value });
}

onMounted(() => {
  if (initialId) void loadDetail(initialId);
});
</script>

<template>
  <section class="page" data-testid="stock-in-edit-page">
    <Teleport to="#admin-top-actions" defer>
      <template v-if="!isReadonly">
          <button class="btn btn-secondary" :disabled="saving || submitting || loading" data-testid="save-in-draft-btn" @click="saveDraft(false)">{{ saving ? '保存中…' : '保存草稿' }}</button>
          <button class="btn btn-primary" :disabled="saving || submitting || loading" data-testid="submit-in-btn" @click="openSubmitConfirm">{{ submitting ? '提交中…' : '提交入库' }}</button>
        </template>
        <template v-else>
          <button class="btn btn-secondary" :disabled="submitting" @click="goLedger"><Icon name="doc" :size="14" />查看流水</button>
          <button v-if="internalToolsOn && status === 'submitted' && session.canInventoryIn" class="btn btn-primary" :disabled="submitting" data-testid="repeat-in-btn" @click="repeatSubmit">{{ submitting ? '校验中…' : '再次提交（幂等验证）' }}</button>
        </template>
    </Teleport>

    <div class="doc-meta-strip">
      <button class="back-link" @click="navigate(LIST_PATH)"><Icon name="back" :size="13" />返回入库单</button>
      <div class="doc-meta">
          <span>单据号 <b class="mono">{{ docNo || '保存草稿后自动生成' }}</b></span>
          <span>制单人 <b>{{ creatorLabel(createdBy || session.role.operatorId, session.role.operatorId, session.role.name) }}</b></span>
          <span>创建时间 <b>{{ formatFullTime(createdAt || null) }}</b></span>
          <span>状态 <span class="doc-status" :class="status === 'submitted' ? 'done' : 'draft'">{{ status === 'submitted' ? '已提交' : '草稿' }}</span></span>
        </div>
    </div>

    <div v-if="loading" class="card form-load-box"><div class="skeleton" style="height:120px"></div></div>
    <div v-else-if="loadError" class="card empty-state" data-testid="doc-load-error">
      <div class="empty-title">单据加载失败</div><div class="empty-desc">{{ loadError }}</div>
      <button class="btn btn-primary" @click="orderId && loadDetail(orderId)">重试</button>
    </div>

    <template v-else>
      <div v-if="actionError" class="inv-banner is-red" data-testid="in-action-error">
        <Icon name="alert" :size="15" />
        <div>
          <div>{{ actionError }}</div>
          <details v-if="session.isSuperAdmin && actionErrorCode" class="tech-details">
            <summary>技术详情</summary>
            <div class="tech-details-body"><span class="mono">错误码：{{ actionErrorCode }}</span></div>
          </details>
        </div>
      </div>
      <div v-else-if="status === 'submitted'" class="inv-banner is-green">
        <Icon name="check" :size="15" /><div>单据已提交并生效，内容只读。<template v-if="internalToolsOn">可点击「再次提交（幂等验证）」验证重复提交只返回原结果。</template></div>
      </div>
      <div v-else-if="route.query.mode === 'view'" class="inv-banner is-blue">
        <Icon name="lock" :size="14" /><div>当前为只读查看模式。</div>
      </div>

      <div class="doc-form">
        <div class="card line-card">
          <div class="card-head">
            <div class="card-title">SKU 明细<span class="card-sub">数量为正整数，单行上限 {{ formatQty(MAX_LINE_QTY) }}</span></div>
            <button v-if="!isReadonly" class="btn btn-secondary btn-sm" data-testid="add-in-line-btn" @click="lines.push(blankLine())"><Icon name="plus" :size="13" />添加明细</button>
          </div>
          <table class="line-tbl">
            <colgroup><col style="width:180px" /><col style="width:180px" /><col style="width:96px" /><col /><col style="width:42px" /></colgroup>
            <thead><tr><th>SKU</th><th>商品 / 当前库存</th><th class="th-right">数量</th><th>行备注</th><th style="text-align:center">操作</th></tr></thead>
            <tbody v-if="lines.length">
              <tr v-for="(row, idx) in lines" :key="row.key">
                <td>
                  <template v-if="isReadonly"><div class="mono ellipsis" style="font-weight:500">{{ row.sku_code || `SKU-${row.sku_id}` }}</div></template>
                  <button v-else type="button" class="sku-pick-btn" :class="{ 'is-placeholder': !row.sku_id }" @click="openPicker(idx)">
                    <template v-if="row.sku_id">
                      <span class="sku-pick-code mono">{{ row.sku_code || `#${row.sku_id}` }}</span>
                      <span class="sku-pick-sub">点击更换 SKU</span>
                    </template>
                    <template v-else><span>选择 SKU</span><Icon name="chev" :size="12" /></template>
                  </button>
                </td>
                <td>
                  <div class="ellipsis" style="font-weight:500" :title="row.product_name">{{ row.sku_id ? row.product_name : '待选择' }}</div>
                  <div class="cell-sub ellipsis">
                    <template v-if="row.sku_id && balanceMap.get(row.sku_id)">在库 {{ formatQty(balanceMap.get(row.sku_id)?.on_hand) }} · 可用 {{ formatQty(balanceMap.get(row.sku_id)?.available) }}</template>
                    <template v-else>{{ row.spec_text || (row.spu_code ? `SPU ${row.spu_code}` : '选择后展示库存') }}</template>
                  </div>
                </td>
                <td><input v-model="row.qtyText" class="input qty-input" :class="{ 'is-error': qtyInvalid(row) }" inputmode="numeric" placeholder="正整数" :disabled="isReadonly" /></td>
                <td><input v-model="row.remark" class="input" maxlength="255" placeholder="选填" :disabled="isReadonly" /></td>
                <td style="text-align:center">
                  <button v-if="!isReadonly" type="button" class="row-del" aria-label="删除明细行" @click="lines.splice(idx, 1)"><Icon name="trash" :size="14" /></button>
                </td>
              </tr>
            </tbody>
            <tbody v-else><tr><td colspan="5" style="text-align:center;color:var(--text-3);padding:24px">明细为空，请点击「添加明细」选择 SKU</td></tr></tbody>
          </table>
          <div class="line-foot">
            <span>支持同单多 SKU；提交后立即生效且不可修改，任一行失败则整单不会提交。<span v-if="duplicateIds.size" style="color:var(--red)">存在重复 SKU。</span><span v-else-if="validationTouched && actionError" style="color:var(--red)">{{ actionError }}</span></span>
            <span>已选 <b>{{ validLineCount }}</b> 行 · 合计 <b>{{ formatQty(totalQty) }}</b> 件</span>
          </div>
        </div>

        <div class="card summary-card">
          <div class="card-head"><div class="card-title">单据摘要</div></div>
          <div class="card-body" style="padding:14px 20px">
            <div class="row"><span class="k">单据类型</span><span class="v">{{ sourceType === 'initial' ? '初始入库' : '手工入库' }}</span></div>
            <div class="row"><span class="k">明细行数</span><span class="v">{{ lines.length }} 行</span></div>
            <div class="row"><span class="k">合计数量</span><span class="v">{{ formatQty(totalQty) }} 件</span></div>
            <div class="row"><span class="k">影响在库</span><span class="v plus">+{{ formatQty(totalQty) }}</span></div>
            <div class="row"><span class="k">影响可用</span><span class="v plus">+{{ formatQty(totalQty) }}</span></div>
          </div>
          <div class="summary-foot">
            <div class="notice"><Icon name="shield" :size="14" /><div>提交后立即生效且不可修改，并生成对应库存流水。</div></div>
            <details v-if="session.isSuperAdmin" class="tech-details">
              <summary>技术详情</summary>
              <div class="tech-details-body">
                <div class="row"><span class="k">幂等键</span><span class="v mono ellipsis" :title="idemKeyLabel('in', docNo)">{{ idemKeyLabel('in', docNo) }}</span></div>
              </div>
            </details>
          </div>
        </div>
      </div>
    </template>

    <InventoryModal :open="confirmOpen" title="确认提交入库单" :subtitle="`${docNo} · ${validLineCount} 行明细 · 合计 ${formatQty(totalQty)} 件`" confirm-text="确认提交" cancel-text="取消" :loading="submitting" :server-error="modalError" test-id="in-submit-modal" @close="confirmOpen = false" @confirm="confirmSubmit">
      <div class="notice"><Icon name="shield" :size="14" /><div>提交后在单事务内增加在库并写入 {{ validLineCount }} 条正数流水；任一明细失败则整单回滚。提交后单据只读。</div></div>
      <div class="modal-scroll">
        <div v-for="row in lines" :key="row.key" class="modal-mini-row">
          <span class="ellipsis"><b class="mono">{{ row.sku_code }}</b> · {{ row.product_name }}</span>
          <span class="num diff pos">+{{ formatQty(rowQty(row)) }}</span>
        </div>
      </div>
      <div class="summary-card" style="border:1px solid var(--line);border-radius:12px;padding:4px 14px">
        <div class="row"><span class="k">影响在库</span><span class="v plus">+{{ formatQty(totalQty) }}</span></div>
        <div class="row"><span class="k">影响可用</span><span class="v plus">+{{ formatQty(totalQty) }}</span></div>
        <div class="row"><span class="k">新增流水</span><span class="v">{{ validLineCount }} 条</span></div>
        <div v-if="internalToolsOn" class="row"><span class="k">幂等键</span><span class="v mono">{{ idemKeyLabel('in', docNo) }}</span></div>
      </div>
      <div class="field"><label>提交备注</label><input v-model="confirmRemark" class="input" maxlength="255" placeholder="选填，最多 255 字" /></div>
    </InventoryModal>

    <InventoryModal :open="dupOpen" title="该单据已提交" :subtitle="`${docNo} · 同一单据不会重复记账`" test-id="in-dup-modal" @close="dupOpen = false">
      <div class="notice"><Icon name="check" :size="14" /><div>该单据已提交生效，系统已返回原单据与原流水，不会重复入库或重复记账。</div></div>
      <div class="summary-card" style="border:1px solid var(--line);border-radius:12px;padding:4px 14px">
        <div class="row"><span class="k">原单据状态</span><span class="v">已提交</span></div>
        <div class="row"><span class="k">原提交时间</span><span class="v">{{ formatFullTime(submittedAt) }}</span></div>
        <div class="row"><span class="k">本次变动</span><span class="v">0 件</span></div>
        <div v-if="internalToolsOn" class="row"><span class="k">幂等键</span><span class="v mono">{{ idemKeyLabel('in', docNo) }}</span></div>
      </div>
      <template #footer><button class="btn btn-primary" @click="dupOpen = false">知道了</button></template>
    </InventoryModal>

    <SkuPickerDialog :open="pickerIndex !== null" @close="pickerIndex = null" @pick="onSkuPicked" />
  </section>
</template>
