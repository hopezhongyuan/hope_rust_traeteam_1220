<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import InventoryModal from '../components/InventoryModal.vue';
import SkuPickerDialog from '../components/SkuPickerDialog.vue';
import { api } from '../api/endpoints';
import { ApiClientError } from '../api/client';
import type { InventoryBalanceItem, StockOutOrderDetail } from '../api/types';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { internalToolsVisible } from '../stores/internalAccess';
import { formatFullTime } from '../utils/format';
import {
  creatorLabel,
  formatQty,
  idemKeyLabel,
  insufficientRowsFromError,
  MAX_LINE_QTY,
  outReasonLabel,
  parseIntegerInput,
  type OverLineInfo,
} from '../utils/inventory';
import { fetchBalanceMap } from '../utils/inventory-data';

import { sanitizeMerchantMessage } from '../utils/merchantError';
interface EditLine {
  key: number;
  sku_id: number | null;
  sku_code: string | null;
  product_name: string;
  spec_text: string;
  qtyText: string;
  remark: string;
}

const LIST_PATH = '/admin/inventory/out';
let nextLineKey = 1;
function blankLine(): EditLine {
  return { key: nextLineKey++, sku_id: null, sku_code: null, product_name: '', spec_text: '', qtyText: '', remark: '' };
}

const initialId = Number.parseInt(route.query.id || '', 10) || null;
const orderId = ref<number | null>(initialId);
const docNo = ref('');
const status = ref('draft');
const reason = ref('other');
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
const overOpen = ref(false);
const serverOverRows = ref<OverLineInfo[]>([]);
const overFromServer = ref(false);
const dupOpen = ref(false);

const isReadonly = computed(() => status.value === 'submitted' || route.query.mode === 'view');
const internalToolsOn = computed(() => internalToolsVisible());
const reasonText = computed(() => outReasonLabel(reason.value));

function rowQty(row: EditLine): number | null {
  return parseIntegerInput(row.qtyText, 1, MAX_LINE_QTY);
}
function availableOf(skuId: number | null): number | null {
  if (skuId === null) return null;
  return balanceMap.value.get(skuId)?.available ?? null;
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

const overLines = computed(() => lines.value.filter((row) => {
  const avail = availableOf(row.sku_id);
  const qty = rowQty(row);
  return avail !== null && qty !== null && qty > avail;
}));
const overExcessTotal = computed(() => overLines.value.reduce((sum, row) => sum + ((rowQty(row) || 0) - (availableOf(row.sku_id) || 0)), 0));
const totalQty = computed(() => lines.value.reduce((sum, row) => sum + (rowQty(row) || 0), 0));
const validLineCount = computed(() => lines.value.filter((row) => row.sku_id !== null && rowQty(row) !== null).length);

function qtyInvalid(row: EditLine): boolean {
  return row.qtyText.trim() !== '' && rowQty(row) === null;
}
function isOverRow(row: EditLine): boolean {
  const avail = availableOf(row.sku_id);
  const qty = rowQty(row);
  return avail !== null && qty !== null && qty > avail;
}

const submitDisabled = computed(() =>
  isReadonly.value ||
  saving.value ||
  submitting.value ||
  loading.value ||
  !reason.value ||
  !lines.value.length ||
  overLines.value.length > 0 ||
  lines.value.some((row) => row.sku_id === null || rowQty(row) === null) ||
  duplicateIds.value.size > 0,
);

function localOverRows(): OverLineInfo[] {
  return overLines.value.map((row) => ({
    sku_id: row.sku_id as number,
    sku_label: row.sku_code || `SKU-${row.sku_id}`,
    available: availableOf(row.sku_id) || 0,
    requested: rowQty(row) || 0,
  }));
}
const modalOverRows = computed(() => (overFromServer.value ? serverOverRows.value : localOverRows()));

function validateForm(): boolean {
  validationTouched.value = true;
  if (!reason.value) {
    actionError.value = '请选择出库原因';
    return false;
  }
  if (!lines.value.length || lines.value.some((row) => row.sku_id === null)) {
    actionError.value = '请至少添加 1 行明细并为每行选择 SKU';
    return false;
  }
  if (lines.value.some((row) => rowQty(row) === null)) {
    actionError.value = `数量需为 1–${MAX_LINE_QTY.toLocaleString('en-US')} 的正整数`;
    return false;
  }
  if (duplicateIds.value.size) {
    actionError.value = '同一出库单内 SKU 不可重复';
    return false;
  }
  if (overLines.value.length) {
    openOverModal(false);
    return false;
  }
  actionError.value = '';
  return true;
}

function applyDetail(d: StockOutOrderDetail, balances?: Map<number, InventoryBalanceItem>): void {
  docNo.value = d.doc_no;
  status.value = d.status;
  reason.value = d.reason || 'other';
  createdAt.value = d.created_at;
  submittedAt.value = d.submitted_at;
  createdBy.value = d.created_by;
  formRemark.value = d.remark || '';
  lines.value = d.items.map((item) => ({
    key: nextLineKey++,
    sku_id: item.sku_id,
    sku_code: item.sku_code,
    product_name: item.product_name || '—',
    spec_text: item.spec_text || '',
    qtyText: String(item.qty),
    remark: item.remark || '',
  }));
  if (balances) balanceMap.value = balances;
}

async function refreshBalances(): Promise<void> {
  balanceMap.value = await fetchBalanceMap(lines.value.filter((r) => r.sku_id !== null).map((r) => ({ sku_id: r.sku_id as number, sku_code: r.sku_code })));
}

async function loadDetail(id: number): Promise<void> {
  loading.value = true;
  loadError.value = '';
  try {
    const d = await api.stockOutDetail(id);
    applyDetail(d);
    try {
      await refreshBalances();
    } catch {
      // 可用量未返回时保留提示
    }
  } catch (err) {
    if (err instanceof ApiClientError && err.status === 403) return;
    loadError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '加载失败') : '加载失败';
  } finally {
    loading.value = false;
  }
}

function syncDraftUrl(id: number): void {
  history.replaceState(null, '', `${location.pathname}${location.search}#/admin/inventory/out/new?id=${id}`);
}

async function saveDraft(silent = false): Promise<boolean> {
  if (isReadonly.value || saving.value || submitting.value) return false;
  if (!lines.value.length || lines.value.some((row) => row.sku_id === null || rowQty(row) === null) || duplicateIds.value.size) {
    if (!silent) validateForm();
    return false;
  }
  saving.value = true;
  actionError.value = '';
  actionErrorCode.value = '';
  const items = lines.value.map((row) => ({ sku_id: row.sku_id as number, qty: rowQty(row) as number, remark: row.remark.trim() || null }));
  try {
    const d = orderId.value
      ? await api.stockOutUpdate(orderId.value, { reason: reason.value, remark: formRemark.value, items })
      : await api.stockOutCreate({ reason: reason.value, remark: formRemark.value, items });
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
    } else actionError.value = '保存草稿失败，请稍后重试';
    return false;
  } finally {
    saving.value = false;
  }
}

function openOverModal(fromServer: boolean): void {
  overFromServer.value = fromServer;
  overOpen.value = true;
}

async function submitOut(): Promise<void> {
  if (submitDisabled.value) return;
  if (!validateForm()) return;
  if (!(await saveDraft(true))) return;
  submitting.value = true;
  actionError.value = '';
  actionErrorCode.value = '';
  try {
    const d = await api.stockOutSubmit(orderId.value as number);
    applyDetail(d, balanceMap.value);
    await refreshBalances().catch(() => {});
    showToast(`已提交：扣减在库 ${formatQty(d.total_qty)} 件，单据 ${d.doc_no} 已生效`);
  } catch (err) {
    if (err instanceof ApiClientError) {
      if (err.status === 403) return;
      actionErrorCode.value = err.code;
      actionError.value = sanitizeMerchantMessage(err.message);
      const skuLabels: Record<number, string> = {};
      for (const row of lines.value) if (row.sku_id !== null) skuLabels[row.sku_id] = row.sku_code || `SKU-${row.sku_id}`;
      if (err.code === 'INSUFFICIENT_STOCK') {
        serverOverRows.value = insufficientRowsFromError(err.details, skuLabels);
        const detail = err.details as { sku_id?: number; available?: number } | null | undefined;
        if (detail?.sku_id && typeof detail.available === 'number') {
          const next = new Map(balanceMap.value);
          const existing = next.get(detail.sku_id);
          if (existing) next.set(detail.sku_id, { ...existing, available: detail.available, on_hand: existing.locked + detail.available });
          balanceMap.value = next;
        }
        openOverModal(true);
      } else if (err.code === 'CONCURRENT_STOCK_CHANGED' || err.status === 409) {
        await refreshBalances().catch(() => {});
      }
    } else actionError.value = '提交失败，请检查网络后重试';
  } finally {
    submitting.value = false;
  }
}

async function repeatSubmit(): Promise<void> {
  if (!orderId.value || submitting.value) return;
  submitting.value = true;
  try {
    const d = await api.stockOutSubmit(orderId.value);
    applyDetail(d, balanceMap.value);
    dupOpen.value = true;
  } catch (err) {
    if (!(err instanceof ApiClientError && err.status === 403)) actionError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '提交失败') : '提交失败';
  } finally {
    submitting.value = false;
  }
}

function onSkuPicked(item: InventoryBalanceItem): void {
  if (pickerIndex.value === null) return;
  const row = lines.value[pickerIndex.value];
  if (!row) return;
  row.sku_id = item.sku_id;
  row.sku_code = item.sku_code;
  row.product_name = item.product_name;
  row.spec_text = item.spec_text;
  const next = new Map(balanceMap.value);
  next.set(item.sku_id, item);
  balanceMap.value = next;
  actionError.value = '';
}

function goLedger(): void {
  if (docNo.value) navigate('/admin/inventory/ledger', { doc_no: docNo.value });
}

onMounted(() => { if (initialId) void loadDetail(initialId); });
</script>

<template>
  <section class="page" data-testid="stock-out-edit-page">
    <Teleport to="#admin-top-actions" defer>
      <template v-if="!isReadonly">
          <button class="btn btn-secondary" :disabled="saving || submitting || loading" @click="saveDraft(false)">{{ saving ? '保存中…' : '保存草稿' }}</button>
          <button class="btn btn-primary" :disabled="submitDisabled" data-testid="submit-out-btn" @click="submitOut">{{ submitting ? '提交中…' : '提交出库' }}</button>
        </template>
        <template v-else>
          <button class="btn btn-secondary" @click="goLedger"><Icon name="doc" :size="14" />查看流水</button>
          <button v-if="internalToolsOn && status === 'submitted' && session.canInventoryOut" class="btn btn-primary" :disabled="submitting" data-testid="repeat-out-btn" @click="repeatSubmit">{{ submitting ? '校验中…' : '再次提交（幂等验证）' }}</button>
        </template>
    </Teleport>

    <div class="doc-meta-strip">
      <button class="back-link" @click="navigate(LIST_PATH)"><Icon name="back" :size="13" />返回出库单</button>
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
      <div v-if="overLines.length" class="inv-banner is-red" data-testid="over-stock-banner">
        <Icon name="alert" :size="15" />
        <div><b>{{ overLines.length }} 行超出可用库存：</b><span v-for="(row, i) in overLines" :key="row.key">{{ i > 0 ? '；' : '' }}{{ row.sku_code }} 可用 {{ availableOf(row.sku_id) }} 件，申请 {{ rowQty(row) }} 件</span>。整单不会落库，请调整数量或先入库。</div>
      </div>
      <div v-else-if="actionError" class="inv-banner is-red" data-testid="out-action-error">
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
        <Icon name="check" :size="15" /><div>出库单已提交并生效，内容只读。同一单据不会重复扣减库存。</div>
      </div>

      <div class="doc-form">
        <div class="card line-card">
          <div class="card-head">
            <div class="card-title">出库明细<span class="card-sub">数量为正整数，逐行校验可用</span></div>
            <button v-if="!isReadonly" class="btn btn-secondary btn-sm" data-testid="add-out-line-btn" @click="lines.push(blankLine())"><Icon name="plus" :size="13" />添加明细</button>
          </div>
          <div v-if="!isReadonly" class="card-body" style="padding:14px 20px 6px">
            <div class="field" style="max-width:320px">
              <label>出库原因 <span class="req">*</span></label>
              <select v-model="reason" class="select" data-testid="out-reason-select">
                <option value="other">其他出库</option><option value="sample">样品</option><option value="damage">报损</option><option value="internal_use">内部领用</option>
              </select>
              <div class="field-hint">原因会写入单据；可用 = 在库 − 锁定，锁定数量不可出库</div>
            </div>
          </div>
          <table class="line-tbl" data-testid="out-lines-table">
            <colgroup><col style="width:176px" /><col style="width:160px" /><col style="width:68px" /><col style="width:96px" /><col /><col style="width:42px" /></colgroup>
            <thead><tr><th>SKU</th><th>商品</th><th class="th-right">可用</th><th class="th-right">数量</th><th>行备注</th><th style="text-align:center">操作</th></tr></thead>
            <tbody v-if="lines.length">
              <tr v-for="(row, idx) in lines" :key="row.key" :class="{ 'is-over': isOverRow(row) }">
                <td>
                  <template v-if="isReadonly"><div class="mono ellipsis" style="font-weight:500">{{ row.sku_code }}</div></template>
                  <button v-else type="button" class="sku-pick-btn" :class="{ 'is-placeholder': !row.sku_id }" @click="!isReadonly && (pickerIndex = idx)">
                    <template v-if="row.sku_id"><span class="sku-pick-code mono">{{ row.sku_code }}</span><span class="sku-pick-sub">点击更换</span></template>
                    <template v-else><span>选择 SKU</span><Icon name="chev" :size="12" /></template>
                  </button>
                </td>
                <td>
                  <div class="ellipsis" style="font-weight:500">{{ row.sku_id ? row.product_name : '待选择' }}</div>
                  <div class="cell-sub ellipsis" :style="isOverRow(row) ? 'color:var(--red)' : ''">
                    <template v-if="isOverRow(row)">可用 {{ availableOf(row.sku_id) }} · 申请 {{ rowQty(row) }}</template>
                    <template v-else-if="row.sku_id">{{ row.spec_text }}</template>
                    <template v-else>选择后展示可用量</template>
                  </div>
                </td>
                <td class="qty"><b>{{ availableOf(row.sku_id) === null ? '—' : formatQty(availableOf(row.sku_id)) }}</b></td>
                <td><input v-model="row.qtyText" class="input qty-input" :class="{ 'is-error': isOverRow(row) || qtyInvalid(row) }" inputmode="numeric" placeholder="正整数" :disabled="isReadonly" :data-testid="`out-qty-${idx}`" /></td>
                <td><input v-model="row.remark" class="input" maxlength="255" placeholder="选填" :disabled="isReadonly" /></td>
                <td style="text-align:center"><button v-if="!isReadonly" type="button" class="row-del" aria-label="删除明细行" @click="lines.splice(idx, 1)"><Icon name="trash" :size="14" /></button></td>
              </tr>
            </tbody>
            <tbody v-else><tr><td colspan="6" style="text-align:center;color:var(--text-3);padding:24px">明细为空，请点击「添加明细」选择 SKU</td></tr></tbody>
          </table>
          <div class="line-foot">
            <span>整单提交：任一行超可用则全部不落库。 <button v-if="overLines.length || serverOverRows.length" type="button" class="btn-link" data-testid="open-over-modal-btn" @click="openOverModal(false)">查看拦截说明</button></span>
            <span>已选 <b>{{ validLineCount }}</b> 行 · 合计 <b>{{ formatQty(totalQty) }}</b> 件</span>
          </div>
        </div>

        <div class="card summary-card">
          <div class="card-head"><div class="card-title">单据摘要</div></div>
          <div class="card-body" style="padding:14px 20px">
            <div class="row"><span class="k">单据类型</span><span class="v ellipsis" :title="reasonText">{{ reasonText }}</span></div>
            <div class="row"><span class="k">明细行数</span><span class="v">{{ lines.length }} 行</span></div>
            <div class="row"><span class="k">合计数量</span><span class="v">{{ formatQty(totalQty) }} 件</span></div>
            <div class="row"><span class="k">影响在库</span><span class="v minus">−{{ formatQty(totalQty) }}</span></div>
            <div class="row"><span class="k">超出可用</span><span class="v" :class="{ minus: overExcessTotal > 0 }">{{ overExcessTotal ? `${formatQty(overExcessTotal)} 件` : '0 件' }}</span></div>
          </div>
          <div class="summary-foot">
            <div v-if="overLines.length" class="danger-box"><Icon name="alert" :size="14" /><div>当前不可提交：存在超可用行。调整数量后按钮恢复，可用量以服务端实时校验为准。</div></div>
            <div v-else class="notice"><Icon name="shield" :size="14" /><div>库存不足时整单不会提交；同一单据不会重复扣减库存。</div></div>
            <details v-if="session.isSuperAdmin" class="tech-details">
              <summary>技术详情</summary>
              <div class="tech-details-body">
                <div class="row"><span class="k">幂等键</span><span class="v mono ellipsis" :title="idemKeyLabel('out', docNo)">{{ idemKeyLabel('out', docNo) }}</span></div>
              </div>
            </details>
          </div>
        </div>
      </div>
    </template>

    <InventoryModal :open="overOpen" title="可用库存不足，无法出库" :subtitle="`${docNo || '出库草稿'} · ${reasonText} · 整单不落库`" cancel-text="取消" confirm-text="返回修改数量" test-id="over-stock-modal" @close="overOpen = false" @confirm="overOpen = false">
      <div class="danger-box"><Icon name="alert" :size="14" /><div>可用库存不足，整单未提交。可用 = 在库 − 锁定，锁定中的数量不可出库；请调整数量或先完成入库。</div></div>
      <div class="diff-box">
        <div class="diff-row head"><div>SKU</div><div>可用 / 申请</div><div>结果</div></div>
        <div v-for="row in modalOverRows" :key="row.sku_id" class="diff-row" :data-over-sku="row.sku_id">
          <div class="mono ellipsis" :title="row.sku_label">{{ row.sku_label }}</div>
          <div class="num">{{ row.available }} / {{ row.requested }}</div>
          <div class="num" style="color:var(--red);font-weight:600">超出 {{ formatQty(row.requested - row.available) }}</div>
        </div>
        <div v-if="!modalOverRows.length" style="padding:16px;text-align:center;color:var(--text-3);font-size:12px">当前无超可用行</div>
      </div>
      <div class="field-hint">库存不足不会生成任何流水，也不会占用可用量。</div>
    </InventoryModal>

    <InventoryModal :open="dupOpen" title="该单据已提交" :subtitle="`${docNo} · 同一单据不会重复扣减库存`" test-id="out-dup-modal" @close="dupOpen = false">
      <div class="notice"><Icon name="check" :size="14" /><div>该单据已提交生效，系统已返回原结果，不会重复扣减库存或新增出库流水。</div></div>
      <div class="summary-card" style="border:1px solid var(--line);border-radius:12px;padding:4px 14px">
        <div class="row"><span class="k">原单据状态</span><span class="v">已提交</span></div>
        <div class="row"><span class="k">原提交时间</span><span class="v">{{ formatFullTime(submittedAt) }}</span></div>
        <div class="row"><span class="k">本次变动</span><span class="v">0 件</span></div>
        <div v-if="internalToolsOn" class="row"><span class="k">幂等键</span><span class="v mono">{{ idemKeyLabel('out', docNo) }}</span></div>
      </div>
      <template #footer><button class="btn btn-primary" @click="dupOpen = false">知道了</button></template>
    </InventoryModal>

    <SkuPickerDialog :open="pickerIndex !== null" @close="pickerIndex = null" @pick="onSkuPicked" />
  </section>
</template>
