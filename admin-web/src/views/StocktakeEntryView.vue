<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import InventoryModal from '../components/InventoryModal.vue';
import { api } from '../api/endpoints';
import { ApiClientError } from '../api/client';
import type { StocktakeItemDto, StocktakeOrderDetail } from '../api/types';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { internalToolsVisible } from '../stores/internalAccess';
import { formatFullTime } from '../utils/format';
import {
  creatorLabel,
  docStatusMeta,
  formatQty,
  formatSignedQty,
  parseIntegerInput,
  scopeLabel,
} from '../utils/inventory';
import { categoryDisplayName, loadCategories } from '../utils/inventory-data';
import type { CategoryAdminItem } from '../api/types';

import { sanitizeMerchantMessage } from '../utils/merchantError';
const LIST_PATH = '/admin/inventory/stocktake';
const orderId = Number.parseInt(route.path.split('/').pop() || '', 10) || 0;

const categories = ref<CategoryAdminItem[]>([]);
const detail = ref<StocktakeOrderDetail | null>(null);
const actuals = ref<Record<number, string>>({});
const remarks = ref<Record<number, string>>({});
const headerRemark = ref('');

const loading = ref(true);
const loadError = ref('');
const saving = ref(false);
const recalculating = ref(false);
const submitting = ref(false);
const actionError = ref('');
const actionErrorCode = ref('');
const recalcHint = ref('');

const confirmOpen = ref(false);
const confirmRemark = ref('');
const snapOpen = ref(false);
const snapRemark = ref('');
const modalError = ref('');
const dupOpen = ref(false);

const isReadonly = computed(() =>
  !detail.value || detail.value.status !== 'draft' || route.query.mode === 'view' || !session.canInventoryStocktake,
);
const internalToolsOn = computed(() => internalToolsVisible());
const scopeText = computed(() => {
  const d = detail.value;
  if (!d) return '—';
  const catName = d.category_id ? categoryDisplayName(categories.value, d.category_id) : '';
  return scopeLabel(d.scope, catName, d.item_count);
});

function parseActual(skuId: number): number | null {
  return parseIntegerInput(actuals.value[skuId] ?? '', 0, 2_000_000_000);
}
function actualInvalid(skuId: number): boolean {
  const raw = (actuals.value[skuId] ?? '').trim();
  return raw !== '' && parseActual(skuId) === null;
}
function diffOf(item: StocktakeItemDto): number | null {
  const actual = parseActual(item.sku_id);
  return actual === null ? null : actual - item.snapshot_qty;
}
function byCurrentDiff(item: StocktakeItemDto): number | null {
  const actual = parseActual(item.sku_id);
  return actual === null ? null : actual - item.current_on_hand;
}
function diffClass(n: number | null): string {
  if (n === null || n === 0) return 'zero';
  return n > 0 ? 'pos' : 'neg';
}

const staleItems = computed(() => (detail.value ? detail.value.items.filter((i) => i.current_on_hand !== i.snapshot_qty) : []));
const allActualsValid = computed(() => Boolean(detail.value?.items.length && detail.value.items.every((i) => parseActual(i.sku_id) !== null)));
const summaryStats = computed(() => {
  let gain = 0;
  let loss = 0;
  let diffCount = 0;
  for (const item of detail.value?.items || []) {
    const diff = diffOf(item);
    if (diff === null || diff === 0) continue;
    diffCount += 1;
    if (diff > 0) gain += diff;
    else loss += Math.abs(diff);
  }
  return { gain, loss, net: gain - loss, diffCount };
});

function applyDetail(d: StocktakeOrderDetail): void {
  detail.value = d;
  const nextActuals: Record<number, string> = {};
  const nextRemarks: Record<number, string> = {};
  for (const item of d.items) {
    nextActuals[item.sku_id] = item.actual_qty === null ? '' : String(item.actual_qty);
    nextRemarks[item.sku_id] = item.remark || '';
  }
  actuals.value = nextActuals;
  remarks.value = nextRemarks;
  headerRemark.value = d.remark || '';
}

async function loadDetail(): Promise<void> {
  if (!orderId) {
    loadError.value = '无效的盘点单 ID';
    loading.value = false;
    return;
  }
  loading.value = true;
  loadError.value = '';
  try {
    applyDetail(await api.stocktakeDetail(orderId));
  } catch (err) {
    if (err instanceof ApiClientError && err.status === 403) return;
    loadError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '加载失败') : '加载失败';
  } finally {
    loading.value = false;
  }
}

function itemsPayload(requireAll: boolean): Array<{ sku_id: number; actual_qty: number; remark?: string | null }> | null {
  const out: Array<{ sku_id: number; actual_qty: number; remark?: string | null }> = [];
  for (const item of detail.value?.items || []) {
    const qty = parseActual(item.sku_id);
    if (qty === null) {
      if (requireAll || (actuals.value[item.sku_id] ?? '').trim() !== '') return null;
      continue;
    }
    out.push({ sku_id: item.sku_id, actual_qty: qty, remark: (remarks.value[item.sku_id] || '').trim() || null });
  }
  return out;
}

async function persistDraft(requireAll: boolean, remark?: string): Promise<boolean> {
  if (!detail.value || detail.value.status !== 'draft') return false;
  const items = itemsPayload(requireAll);
  if (items === null) {
    actionError.value = requireAll ? '请录入全部实盘数（需为不小于 0 的整数）' : '实盘数需为不小于 0 的整数';
    return false;
  }
  const targetRemark = remark ?? headerRemark.value;
  const updated = await api.stocktakeUpdate(orderId, { remark: targetRemark, items: items.length ? items : undefined });
  applyDetail(updated);
  return true;
}

async function saveDraft(): Promise<void> {
  if (isReadonly.value || saving.value || submitting.value || recalculating.value) return;
  saving.value = true;
  actionError.value = '';
  actionErrorCode.value = '';
  try {
    if (await persistDraft(false)) showToast('实盘数与备注草稿已保存');
  } catch (err) {
    if (err instanceof ApiClientError && err.status === 403) return;
    if (err instanceof ApiClientError) actionErrorCode.value = err.code;
    actionError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '保存失败') : '保存失败';
  } finally {
    saving.value = false;
  }
}

async function recalculate(): Promise<void> {
  if (isReadonly.value || recalculating.value || submitting.value) return;
  recalculating.value = true;
  actionError.value = '';
  actionErrorCode.value = '';
  recalcHint.value = '';
  try {
    await persistDraft(false);
    const updated = await api.stocktakeRecalculate(orderId);
    applyDetail(updated);
    recalcHint.value = `已按当前在库重算：快照时间与差异已更新（${formatFullTime(updated.snapshot_at)}）。`;
    showToast('已按当前库存重算差异');
  } catch (err) {
    if (err instanceof ApiClientError && err.status === 403) return;
    if (err instanceof ApiClientError) actionErrorCode.value = err.code;
    actionError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '重算失败') : '重算失败';
  } finally {
    recalculating.value = false;
  }
}

function openSnapshotModal(errorMessage = ''): void {
  modalError.value = '';
  snapRemark.value = headerRemark.value || '按当前库存重算差异确认';
  if (errorMessage) modalError.value = '';
  snapModalNotice.value = errorMessage || '快照保存后部分 SKU 的在库数量发生变化。直接提交会提示库存已变化，请按当前库存重算并确认。';
  snapOpen.value = true;
}
const snapModalNotice = ref('');

function openSubmit(): void {
  actionError.value = '';
  if (!allActualsValid.value) {
    actionError.value = '请先录入全部 SKU 的实盘数（≥ 0 整数）后再提交';
    return;
  }
  modalError.value = '';
  if (staleItems.value.length) {
    openSnapshotModal();
    return;
  }
  confirmRemark.value = headerRemark.value || '';
  confirmOpen.value = true;
}

async function confirmSubmit(): Promise<void> {
  if (submitting.value || !detail.value) return;
  if (summaryStats.value.diffCount > 0 && !confirmRemark.value.trim()) {
    modalError.value = '本次盘点存在非 0 差异，请填写提交备注后再次确认';
    return;
  }
  submitting.value = true;
  modalError.value = '';
  try {
    await persistDraft(true, confirmRemark.value);
    headerRemark.value = confirmRemark.value;
    const d = await api.stocktakeSubmit(orderId, { recalculate: false, confirm: true, remark: confirmRemark.value });
    applyDetail(d);
    confirmOpen.value = false;
    showToast(`盘点单 ${d.doc_no} 已提交生效`);
  } catch (err) {
    if (err instanceof ApiClientError && err.status === 403) return;
    if (err instanceof ApiClientError && err.code === 'SNAPSHOT_STALE') {
      confirmOpen.value = false;
      try {
        applyDetail(await api.stocktakeDetail(orderId));
      } catch {
        // 保留当前明细
      }
      openSnapshotModal('提交时检测到快照与当前库存不一致，已为你刷新当前数量，请按当前重算并确认。');
    } else {
      modalError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '提交失败') : '提交失败';
    }
  } finally {
    submitting.value = false;
  }
}

async function confirmRecalcAndSubmit(): Promise<void> {
  if (submitting.value) return;
  submitting.value = true;
  modalError.value = '';
  try {
    await persistDraft(true, snapRemark.value);
    headerRemark.value = snapRemark.value;
    const d = await api.stocktakeSubmit(orderId, {
      recalculate: true,
      confirm: true,
      remark: snapRemark.value,
    });
    applyDetail(d);
    snapOpen.value = false;
    showToast(`已按当前库存重算并提交：${d.doc_no} 已生效`);
  } catch (err) {
    if (err instanceof ApiClientError && err.status === 403) return;
    modalError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '重算并提交失败') : '重算并提交失败';
    if (err instanceof ApiClientError && err.code === 'SNAPSHOT_STALE') {
      try {
        applyDetail(await api.stocktakeDetail(orderId));
      } catch {
        // 保留原明细
      }
    }
  } finally {
    submitting.value = false;
  }
}

async function repeatSubmit(): Promise<void> {
  if (submitting.value) return;
  submitting.value = true;
  actionError.value = '';
  try {
    await api.stocktakeSubmit(orderId, { confirm: true });
    dupOpen.value = true;
  } catch (err) {
    if (!(err instanceof ApiClientError && err.status === 403)) actionError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '重复提交校验失败') : '重复提交校验失败';
  } finally {
    submitting.value = false;
  }
}

function goLedger(): void {
  if (detail.value) navigate('/admin/inventory/ledger', { doc_no: detail.value.doc_no });
}

onMounted(() => {
  void loadDetail();
  void loadCategories().then((list) => { categories.value = list; }).catch(() => {});
});
</script>

<template>
  <section class="page" data-testid="stocktake-entry-page">
    <Teleport v-if="detail" to="#admin-top-actions" defer>
      <template v-if="!isReadonly">
          <button class="btn btn-secondary" :disabled="saving || submitting || recalculating" data-testid="save-stocktake-btn" @click="saveDraft">{{ saving ? '保存中…' : '保存草稿' }}</button>
          <button class="btn btn-primary" :disabled="!allActualsValid || saving || submitting || recalculating" data-testid="submit-stocktake-btn" @click="openSubmit">{{ submitting ? '提交中…' : '提交盘点' }}</button>
        </template>
        <template v-else>
          <button class="btn btn-secondary" @click="goLedger"><Icon name="doc" :size="14" />查看流水</button>
          <button v-if="internalToolsOn && detail.status === 'submitted' && session.canInventoryStocktake" class="btn btn-primary" :disabled="submitting" data-testid="repeat-stocktake-btn" @click="repeatSubmit">{{ submitting ? '校验中…' : '再次提交（幂等验证）' }}</button>
        </template>
    </Teleport>
    <div v-if="detail" class="doc-meta-strip">
      <button class="back-link" @click="navigate(LIST_PATH)"><Icon name="back" :size="13" />返回盘点单</button>
      <div v-if="detail" class="doc-meta">
          <span>单据号 <b class="mono">{{ detail.doc_no }}</b></span>
          <span>范围 <b>{{ scopeText }}</b></span>
          <span>快照时间 <b>{{ formatFullTime(detail.snapshot_at) }}</b></span>
          <span>明细 <b>{{ detail.item_count }} 行</b></span>
          <span>状态 <span class="doc-status" :class="docStatusMeta(detail.status).cls">{{ docStatusMeta(detail.status).label }}</span></span>
        </div>
    </div>
    

    <div v-if="loading" class="card form-load-box"><div class="skeleton" style="height:180px"></div></div>
    <div v-else-if="loadError" class="card empty-state" data-testid="doc-load-error">
      <div class="empty-title">盘点单加载失败</div><div class="empty-desc">{{ loadError }}</div>
      <button class="btn btn-primary" @click="loadDetail">重试</button>
    </div>

    <template v-else-if="detail">
      <div v-if="!isReadonly && staleItems.length" class="inv-banner is-amber" data-testid="snapshot-stale-banner">
        <Icon name="alert" :size="15" />
        <div><b>快照差异 {{ staleItems.length }} 项：</b>快照保存后部分 SKU 发生出入库（{{ staleItems.slice(0, 2).map((i) => `${i.sku_code} 快照 ${i.snapshot_qty} → 当前 ${i.current_on_hand}`).join('；') }}）。直接提交会提示库存已变化，请重算差异或点击下方提交进入重算确认。</div>
      </div>
      <div v-if="actionError" class="inv-banner is-red" data-testid="stocktake-action-error">
        <Icon name="alert" :size="15" />
        <div>
          <div>{{ actionError }}</div>
          <details v-if="session.isSuperAdmin && actionErrorCode" class="tech-details">
            <summary>技术详情</summary>
            <div class="tech-details-body"><span class="mono">错误码：{{ actionErrorCode }}</span></div>
          </details>
        </div>
      </div>
      <div v-else-if="recalcHint" class="inv-banner is-green"><Icon name="check" :size="15" /><div>{{ recalcHint }}</div></div>
      <div v-if="isReadonly" class="inv-banner is-blue"><Icon name="lock" :size="14" /><div>{{ detail.status === 'submitted' ? '已提交盘点单只读，不可再修改实盘数；差异为 0 的明细未写盈亏流水。' : '当前账号仅可查看盘点单，无法修改。' }}</div></div>

      <div class="doc-form">
        <div class="card line-card">
          <div class="card-head">
            <div class="card-title">盘点明细<span class="card-sub">实盘数 ≥ 0，快照差异 = 实盘 − 快照；提交按当前在库核算</span></div>
            <button v-if="!isReadonly" class="btn btn-secondary btn-sm" :disabled="recalculating || submitting || saving" data-testid="recalc-stocktake-btn" @click="recalculate"><Icon name="refresh" :size="13" />{{ recalculating ? '重算中…' : '重算差异' }}</button>
          </div>
          <table class="line-tbl" data-testid="stocktake-items-table">
            <colgroup><col style="width:204px" /><col style="width:64px" /><col style="width:64px" /><col style="width:88px" /><col style="width:66px" /><col /></colgroup>
            <thead>
              <tr><th>SKU / 商品</th><th class="th-right">快照</th><th class="th-right">当前</th><th class="th-right">实盘</th><th class="th-right">差异</th><th>备注</th></tr>
            </thead>
            <tbody>
              <tr v-for="item in detail.items" :key="item.id" :class="{ 'is-stale': item.current_on_hand !== item.snapshot_qty }" :data-sku-id="item.sku_id">
                <td>
                  <div class="cell-name mono ellipsis" style="font-size:12px" :title="item.sku_code || ''">{{ item.sku_code || `SKU-${item.sku_id}` }} <span v-if="item.current_on_hand !== item.snapshot_qty" class="tag" style="background:#fff2dd;color:#a05a00">快照差异</span></div>
                  <div class="cell-sub ellipsis" :title="`${item.product_name} · ${item.spec_text}`">{{ item.product_name }} · {{ item.spec_text }}</div>
                </td>
                <td class="qty">{{ formatQty(item.snapshot_qty) }}</td>
                <td class="qty"><span :class="{ low: item.current_on_hand !== item.snapshot_qty }"><b>{{ formatQty(item.current_on_hand) }}</b></span></td>
                <td>
                  <input v-model="actuals[item.sku_id]" class="input qty-input" :class="{ 'is-error': actualInvalid(item.sku_id) }" inputmode="numeric" placeholder="≥ 0" :disabled="isReadonly" :data-testid="`actual-${item.sku_id}`" />
                  <div v-if="actualInvalid(item.sku_id)" class="cell-error">非负整数</div>
                </td>
                <td class="qty"><span class="diff" :class="diffClass(diffOf(item))">{{ formatSignedQty(diffOf(item)) }}</span></td>
                <td><input v-model="remarks[item.sku_id]" class="input" maxlength="255" placeholder="选填" :disabled="isReadonly" /></td>
              </tr>
            </tbody>
          </table>
          <div class="line-foot">
            <span>盘点期间可正常出入库；快照差异未处理时无法直接提交，请先重算差异。</span>
            <span>按快照净差异 <b :style="{ color: summaryStats.net < 0 ? 'var(--red)' : summaryStats.net > 0 ? 'var(--green)' : 'var(--text)' }">{{ formatSignedQty(summaryStats.net) }}</b></span>
          </div>
        </div>

        <div class="card summary-card">
          <div class="card-head"><div class="card-title">盘点摘要</div></div>
          <div class="card-body" style="padding:14px 20px">
            <div class="row"><span class="k">快照明细</span><span class="v">{{ detail.item_count }} 行</span></div>
            <div class="row"><span class="k">盘盈（按快照）</span><span class="v plus">{{ formatSignedQty(summaryStats.gain) }}</span></div>
            <div class="row"><span class="k">盘亏（按快照）</span><span class="v minus">{{ formatSignedQty(-summaryStats.loss) }}</span></div>
            <div class="row"><span class="k">净差异</span><span class="v" :class="summaryStats.net >= 0 ? 'plus' : 'minus'">{{ formatSignedQty(summaryStats.net) }}</span></div>
            <div class="row"><span class="k">快照差异</span><span class="v" :class="{ minus: staleItems.length > 0 }">{{ staleItems.length }} 项</span></div>
            <div class="row"><span class="k">制单人</span><span class="v ellipsis">{{ creatorLabel(detail.created_by, session.role.operatorId, session.role.name) }}</span></div>
          </div>
          <div class="summary-foot">
            <div class="notice" :class="{ 'notice-amber': staleItems.length }"><Icon name="alert" :size="14" /><div>{{ staleItems.length ? '存在快照差异，需重算后二次确认才能提交；本期不设审核流，提交即生效。' : '差异 0 的明细只提交单据不写流水；非 0 差异提交需二次确认并留备注。' }}</div></div>
          </div>
        </div>
      </div>
    </template>

    <InventoryModal :open="confirmOpen" title="确认提交盘点单" :subtitle="detail ? `${detail.doc_no} · ${scopeText} · ${detail.item_count} 行明细` : ''" confirm-text="确认提交并生效" cancel-text="取消" :loading="submitting" :server-error="modalError" test-id="stocktake-confirm-modal" @close="confirmOpen = false" @confirm="confirmSubmit">
      <div class="notice"><Icon name="shield" :size="14" /><div>提交时按最新在库数量核算差异并更新库存；有差异会生成盘盈 / 盘亏流水，无差异不生成流水。提交后单据只读。</div></div>
      <div class="summary-card" style="border:1px solid var(--line);border-radius:12px;padding:4px 14px">
        <div class="row"><span class="k">盘盈合计</span><span class="v plus">{{ formatSignedQty(summaryStats.gain) }}</span></div>
        <div class="row"><span class="k">盘亏合计</span><span class="v minus">{{ formatSignedQty(-summaryStats.loss) }}</span></div>
        <div class="row"><span class="k">净差异</span><span class="v">{{ formatSignedQty(summaryStats.net) }}</span></div>
        <div class="row"><span class="k">预计生成流水</span><span class="v">{{ summaryStats.diffCount }} 条（以提交时重算为准）</span></div>
      </div>
      <div class="field"><label>提交备注 <span v-if="summaryStats.diffCount > 0" class="req">*（非 0 差异必填）</span></label><input v-model="confirmRemark" class="input" maxlength="255" placeholder="填写盘点差异原因以便审计" /></div>
    </InventoryModal>

    <InventoryModal :open="snapOpen" title="盘点快照已过期" :subtitle="detail ? `${detail.doc_no} · 快照 ${formatFullTime(detail.snapshot_at)} · ${staleItems.length} 项差异` : ''" confirm-text="按当前重算并提交" cancel-text="返回重新盘点" :loading="submitting" :server-error="modalError" wide test-id="snapshot-stale-modal" @close="snapOpen = false" @confirm="confirmRecalcAndSubmit">
      <div class="danger-box"><Icon name="alert" :size="14" /><div>{{ snapModalNotice }}</div></div>
      <div class="diff-box">
        <div class="diff-row head"><div>SKU / 实盘数</div><div>按快照差异</div><div>按当前差异</div></div>
        <div v-for="item in staleItems" :key="item.sku_id" class="diff-row">
          <div class="mono ellipsis" :title="item.sku_code || ''">{{ item.sku_code || item.sku_id }}（实盘 {{ actuals[item.sku_id] || '—' }}）</div>
          <div class="diff neg">{{ formatSignedQty(diffOf(item)) }}</div>
          <div class="diff pos">{{ formatSignedQty(byCurrentDiff(item)) }}</div>
        </div>
        <div v-if="!staleItems.length" style="padding:14px;color:var(--text-3);font-size:12px;text-align:center">当前已无快照差异</div>
      </div>
      <div class="field"><label>重算提交备注</label><input v-model="snapRemark" class="input" maxlength="255" /></div>
      <div class="notice notice-amber"><Icon name="alert" :size="14" /><div>重算只更新差异计算，不改实盘数；按当前在库数量计算差异并生成流水，提交后单据只读。</div></div>
    </InventoryModal>

    <InventoryModal :open="dupOpen" title="该盘点单已提交" :subtitle="detail ? `${detail.doc_no} · 提交即生效` : ''" test-id="stocktake-dup-modal" @close="dupOpen = false">
      <div class="notice"><Icon name="check" :size="14" /><div>重复提交直接返回原单据与原流水，不会重复调整库存。</div></div>
      <div class="summary-card" style="border:1px solid var(--line);border-radius:12px;padding:4px 14px">
        <div class="row"><span class="k">原单据状态</span><span class="v">已提交</span></div>
        <div class="row"><span class="k">原提交时间</span><span class="v">{{ formatFullTime(detail?.submitted_at) }}</span></div>
        <div class="row"><span class="k">本次变动</span><span class="v">0 件</span></div>
      </div>
      <template #footer><button class="btn btn-primary" @click="dupOpen = false">知道了</button></template>
    </InventoryModal>
  </section>
</template>
