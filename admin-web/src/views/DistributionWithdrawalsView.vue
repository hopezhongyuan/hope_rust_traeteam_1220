<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import Icon from '../components/Icon.vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import {
  actOnWithdrawal,
  listWithdrawals,
  type WithdrawAction,
  type WithdrawItem,
} from '../api/distribution';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatCents, formatBeijingDateTime } from '../utils/format';
import {
  WITHDRAW_STATUS_OPTIONS,
  distributionErrorMessage,
  isConflictOrNotFound,
  isNetworkFailure,
  withdrawStatusChip,
  withdrawStatusLabel,
} from '../utils/distribution';

type ModalMode = 'approve' | 'reject' | 'payout' | 'detail';

const filters = reactive({
  status: String(route.query.status || ''),
  keyword: String(route.query.keyword || ''),
  from: String(route.query.from || ''),
  to: String(route.query.to || ''),
});
const page = ref(Math.max(1, Number(route.query.page) || 1));
const pageSize = ref([10, 20, 50].includes(Number(route.query.page_size)) ? Number(route.query.page_size) : 20);
const items = ref<WithdrawItem[]>([]);
const total = ref(0);
const counts = reactive<{ pending: number | null; approved: number | null }>({ pending: null, approved: null });
const loading = ref(true);
const loadError = ref('');

const hasFilters = computed(() => Boolean(filters.status || filters.keyword.trim() || filters.from || filters.to));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});
const amountOnPage = computed(() => items.value.reduce((s, i) => s + i.amount, 0));

const modalMode = ref<ModalMode>('detail');
const modalOpen = ref(false);
const target = ref<WithdrawItem | null>(null);
const payoutMode = ref<'success' | 'fail'>('success');
const reason = ref('');
const payoutRef = ref('');
const payoutNote = ref('');
const submitting = ref(false);
const modalError = ref('');
const modalNotice = ref('');

const REJECT_PRESETS = ['收款信息与实名不一致', '存在异常交易', '用户申请撤回'];
const FAIL_PRESETS = ['收款账号信息有误，银行退回', '线下转账渠道维护中'];

onMounted(() => {
  void loadList();
  void loadCounts();
});

async function loadCounts(): Promise<void> {
  try {
    const [p, a] = await Promise.all([
      listWithdrawals({ status: 'pending', page: 1, page_size: 1 }),
      listWithdrawals({ status: 'approved', page: 1, page_size: 1 }),
    ]);
    counts.pending = p.total;
    counts.approved = a.total;
  } catch {
    // 计数卡失败不影响主列表
  }
}

function syncUrl(): void {
  navigate('/admin/distribution/withdrawals', {
    ...filters,
    page: page.value > 1 ? page.value : undefined,
    page_size: pageSize.value !== 20 ? pageSize.value : undefined,
  }, { replace: true });
}

let loadSeq = 0;
async function loadList(): Promise<void> {
  const seq = ++loadSeq;
  loading.value = true;
  loadError.value = '';
  try {
    const res = await listWithdrawals({
      status: filters.status || undefined,
      keyword: filters.keyword.trim() || undefined,
      from: filters.from || undefined,
      to: filters.to || undefined,
      page: page.value,
      page_size: pageSize.value,
    });
    if (seq !== loadSeq) return;
    items.value = res.items;
    total.value = res.total;
    if (!res.items.length && res.total > 0 && page.value > 1) {
      page.value = Math.max(1, Math.ceil(res.total / pageSize.value));
      syncUrl();
      await loadList();
    }
  } catch (err) {
    if (seq !== loadSeq) return;
    loadError.value = distributionErrorMessage(err);
  } finally {
    if (seq === loadSeq) loading.value = false;
  }
}

function applyFilters(): void {
  page.value = 1;
  syncUrl();
  void loadList();
}

function resetFilters(): void {
  filters.status = '';
  filters.keyword = '';
  filters.from = '';
  filters.to = '';
  page.value = 1;
  syncUrl();
  void loadList();
}

function onPageChange(nextPage: number, nextSize: number): void {
  page.value = nextPage;
  pageSize.value = nextSize;
  syncUrl();
  void loadList();
}

function applyUpdated(updated: WithdrawItem): void {
  const idx = items.value.findIndex((i) => i.id === updated.id);
  if (idx >= 0) items.value.splice(idx, 1, updated);
  if (target.value?.id === updated.id) target.value = updated;
  void loadCounts();
}

function openModal(item: WithdrawItem, mode: ModalMode): void {
  target.value = item;
  modalMode.value = mode;
  modalOpen.value = true;
  modalError.value = '';
  modalNotice.value = '';
  reason.value = '';
  payoutRef.value = item.payout_ref || '';
  payoutNote.value = item.payout_note || '';
  payoutMode.value = 'success';
  if (mode !== 'detail' && !session.canDistWithdraw) return;
}

async function reconcile(item: WithdrawItem): Promise<WithdrawItem | null> {
  try {
    const res = await listWithdrawals({ keyword: item.withdraw_no, page: 1, page_size: 20 });
    const found = res.items.find((i) => i.id === item.id || i.withdraw_no === item.withdraw_no);
    if (found) applyUpdated(found);
    return found || null;
  } catch {
    return null;
  }
}

async function runAction(action: WithdrawAction): Promise<void> {
  if (!target.value || submitting.value) return;
  if (!session.canDistWithdraw) {
    modalError.value = '当前账号没有提现审核与打款权限，无法执行该操作。';
    return;
  }
  const body: { reason?: string; payout_ref?: string; note?: string } | undefined =
    action === 'reject' || action === 'payout-fail'
      ? { reason: reason.value.trim() }
      : action === 'payout'
        ? { payout_ref: payoutRef.value.trim(), note: payoutNote.value.trim() || undefined }
        : undefined;

  if ((action === 'reject' || action === 'payout-fail') && !body?.reason) {
    modalError.value = action === 'reject' ? '拒绝原因必填' : '打款失败原因必填';
    return;
  }
  if (action === 'payout' && !body?.payout_ref) {
    modalError.value = '请填写打款单号（线下转账凭证号）';
    return;
  }

  submitting.value = true;
  modalError.value = '';
  modalNotice.value = '';
  const current = target.value;
  try {
    const updated = await actOnWithdrawal(current.id, action, body);
    applyUpdated(updated);
    showToast(`提现单 ${updated.withdraw_no} 已更新为「${withdrawStatusLabel(updated.status)}」`);
    if (modalMode.value !== 'detail') modalOpen.value = false;
  } catch (err) {
    if (isNetworkFailure(err) || isConflictOrNotFound(err)) {
      const latest = await reconcile(current);
      const latestText = latest ? `当前服务端状态为「${withdrawStatusLabel(latest.status)}」` : '状态查询未返回匹配单据，请手动刷新';
      modalNotice.value = isNetworkFailure(err)
        ? `网络异常，提交结果尚未确认，已先查询最新状态避免重复扣款：${latestText}。确认仍为待处理后可在弹层中重试。`
        : '';
      if (isNetworkFailure(err)) modalError.value = distributionErrorMessage(err);
      else modalError.value = `${distributionErrorMessage(err)}（已同步：${latestText}）`;
      if (latest && ((action === 'approve' && latest.status !== 'pending') || ((action === 'payout' || action === 'payout-fail') && latest.status === 'completed') || (action === 'reject' && latest.status === 'rejected'))) {
        modalNotice.value = `该请求已处理：${withdraw_noLine(latest)}，状态为「${withdrawStatusLabel(latest.status)}」，无需重复提交。`;
      }
    } else {
      modalError.value = distributionErrorMessage(err);
    }
  } finally {
    submitting.value = false;
  }
}

function withdraw_noLine(w: WithdrawItem): string {
  return w.withdraw_no;
}

function applyPendingCard(): void {
  filters.status = 'pending';
  applyFilters();
  showToast('已筛选「待审核」提现单：审核期间金额冻结，审核通过后进入待打款');
}

function applyApprovedCard(): void {
  filters.status = 'approved';
  applyFilters();
  showToast('已筛选「待打款」提现单：含人工重打中的失败单，打款完成后状态变为已打款');
}
</script>

<template>
  <section class="page" data-testid="withdrawals-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="withdrawals-refresh-btn" @click="loadList(); loadCounts()">
          <Icon name="refresh" :size="14" />刷新
        </button>
    </Teleport>

    <div class="d-stat-grid">
      <button
        type="button"
        class="d-stat-card"
        title="点击筛选待审核提现单：审核期间金额冻结，审核通过后进入待打款"
        data-testid="withdraw-stat-pending"
        @click="applyPendingCard"
      >
        <div class="d-stat-k">待审核（全部）</div>
        <div class="d-stat-v num" style="color:var(--amber)">{{ counts.pending ?? '—' }} <small style="font-size:13px;font-weight:400;color:var(--text-3)">笔</small></div>
        <div class="d-stat-sub">审核期间金额冻结 · 点击筛选待审核</div>
      </button>
      <button
        type="button"
        class="d-stat-card"
        title="点击筛选待打款提现单：含人工重打中的失败单，打款完成后状态变为已打款"
        data-testid="withdraw-stat-approved"
        @click="applyApprovedCard"
      >
        <div class="d-stat-k">待打款（全部）</div>
        <div class="d-stat-v num" style="color:var(--blue-deep)" data-testid="withdraw-count-approved">{{ counts.approved ?? '—' }} <small style="font-size:13px;font-weight:400;color:var(--text-3)">笔</small></div>
        <div class="d-stat-sub">含人工重打中的失败单 · 点击筛选待打款</div>
      </button>
      <div class="d-stat-card">
        <div class="d-stat-k">当前筛选总笔数</div>
        <div class="d-stat-v num">{{ total }}</div>
        <div class="d-stat-sub">本页金额合计 {{ formatCents(amountOnPage) }}</div>
      </div>
      <div class="d-stat-card">
        <div class="d-stat-k">操作权限</div>
        <div class="d-stat-v" style="font-size:17px">{{ session.canDistWithdraw ? '可审核与打款' : '只读（不可操作）' }}</div>
        <div class="d-stat-sub">{{ session.canDistWithdraw ? '当前账号可审核提现' : '当前账号仅可查看' }}</div>
      </div>
    </div>

    <div class="card">
      <div class="card-body">
        <form class="d-filter-grid-5" data-testid="withdrawals-filter-form" @submit.prevent="applyFilters">
          <div class="field">
            <label>提现单号 / 昵称 / 手机号 / 推广码 / ID</label>
            <input v-model="filters.keyword" class="input" placeholder="输入关键词或完整提现单号" data-testid="withdrawals-filter-keyword" />
          </div>
          <div class="field">
            <label>状态</label>
            <select v-model="filters.status" class="select" data-testid="withdrawals-filter-status">
              <option value="">全部状态</option>
              <option v-for="o in WITHDRAW_STATUS_OPTIONS" :key="o.value" :value="o.value">{{ o.label }}</option>
            </select>
          </div>
          <div class="field" style="grid-column:span 2">
            <label>申请日期（起 / 止）</label>
            <div style="display:flex;align-items:center;gap:6px">
              <input v-model="filters.from" type="date" class="input num" data-testid="withdrawals-filter-from" />
              <span class="hint">至</span>
              <input v-model="filters.to" type="date" class="input num" data-testid="withdrawals-filter-to" />
            </div>
          </div>
          <div class="d-filter-actions">
            <button type="submit" class="btn btn-primary" data-testid="withdrawals-filter-submit">查询</button>
            <button type="button" class="btn btn-secondary" data-testid="withdrawals-filter-reset" @click="resetFilters">重置</button>
          </div>
        </form>
      </div>

      <div v-if="loadError && items.length" class="d-error-bar" data-testid="withdrawals-refresh-error" @click="loadList">
        <span>刷新失败：{{ loadError }}（已保留当前列表）</span>
        <button type="button" class="btn-link" @click.stop="loadList">重试</button>
      </div>

      <div class="tbl-wrap">
        <table class="tbl" data-testid="withdrawals-table">
          <thead>
            <tr>
              <th style="width:175px">提现单号</th>
              <th style="width:180px">分销员</th>
              <th class="th-right" style="width:110px">金额</th>
              <th style="width:120px">状态</th>
              <th style="width:130px">申请时间</th>
              <th style="width:95px">处理人</th>
              <th style="width:150px">凭证 / 原因</th>
              <th class="th-right" style="width:175px">操作</th>
            </tr>
          </thead>
          <InventoryTableState
            v-if="tableMode !== 'success'"
            :mode="tableMode"
            :columns="8"
            :message="loadError"
            :has-filters="hasFilters"
            empty-text="暂无提现申请"
            empty-desc="分销员提交提现申请后会进入待审核列表，请稍后刷新。"
            @retry="loadList"
            @reset="resetFilters"
          />
          <tbody v-else>
            <tr v-for="item in items" :key="item.id" :data-withdraw-id="item.id" data-testid="withdraw-row">
              <td class="num" style="font-weight:500">{{ item.withdraw_no }}</td>
              <td>
                <button type="button" class="btn-link" @click="navigate('/admin/distribution/detail', { id: item.distributor_id, tab: 'withdraw' })">{{ item.distributor_name || '微信用户' }}</button>
                <div class="cell-sub num">{{ item.phone_masked || '' }} · D#{{ item.distributor_id }}</div>
              </td>
              <td class="td-right num" style="font-weight:600" data-testid="withdraw-amount">{{ formatCents(item.amount) }}</td>
              <td>
                <span class="chip" :class="withdrawStatusChip(item.status)" data-testid="withdraw-status-chip">{{ withdrawStatusLabel(item.status) }}</span>
                <div v-if="item.status === 'approved' && item.fail_reason" class="cell-error">有打款失败记录</div>
              </td>
              <td class="num" style="font-size:12px;color:var(--text-2)">{{ formatBeijingDateTime(item.created_at) }}</td>
              <td style="font-size:12px">{{ item.reviewer_name || '—' }}</td>
              <td style="font-size: 12px;color:var(--text-2);max-width:150px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap" :title="item.payout_ref || item.reject_reason || item.fail_reason || ''">
                {{ item.payout_ref ? `凭证：${item.payout_ref}` : item.reject_reason ? `拒绝：${item.reject_reason}` : item.fail_reason ? `失败：${item.fail_reason}` : '—' }}
              </td>
              <td class="td-right">
                <div class="row-actions" style="gap:9px">
                  <template v-if="item.status === 'pending'">
                    <button
                      type="button"
                      class="btn-link"
                      :data-testid="`withdraw-approve-btn-${item.id}`"
                      :disabled="!session.canDistWithdraw"
                      :title="session.canDistWithdraw ? '' : '当前账号无提现审核权限'"
                      @click="openModal(item, 'approve')"
                    >
审核
</button>
                    <button
                      type="button"
                      class="btn-link danger"
                      :data-testid="`withdraw-reject-btn-${item.id}`"
                      :disabled="!session.canDistWithdraw"
                      :title="session.canDistWithdraw ? '' : '当前账号无提现审核权限'"
                      @click="openModal(item, 'reject')"
                    >
拒绝
</button>
                  </template>
                  <button
                    v-else-if="item.status === 'approved'"
                    type="button"
                    class="btn-link"
                    :data-testid="`withdraw-payout-btn-${item.id}`"
                    :disabled="!session.canDistWithdraw"
                    :title="session.canDistWithdraw ? '' : '当前账号无提现审核权限'"
                    @click="openModal(item, 'payout')"
                  >
记录打款
</button>
                  <button type="button" class="btn-link" :data-testid="`withdraw-view-btn-${item.id}`" @click="openModal(item, 'detail')">查看</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <InventoryPager :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="onPageChange" />
    </div>

    <div v-if="modalOpen && target" class="modal-mask" @click.self="!submitting && (modalOpen = false)">
      <div v-focus-trap="() => { if (!submitting) modalOpen = false; }" class="dialog" role="dialog" aria-modal="true" :aria-label="modalMode === 'approve' ? '审核提现' : modalMode === 'reject' ? '拒绝提现' : modalMode === 'payout' ? '记录人工打款' : '提现详情'" data-testid="withdraw-modal" :data-mode="modalMode">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">
              {{ modalMode === 'approve' ? '审核提现' : modalMode === 'reject' ? '拒绝提现' : modalMode === 'payout' ? '记录人工打款' : '提现详情' }}
            </div>
            <div class="dialog-sub">{{ target.withdraw_no }} · {{ target.distributor_name || '微信用户' }} · {{ withdrawStatusLabel(target.status) }}</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" :disabled="submitting" @click="modalOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="d-kv-grid" style="grid-template-columns:repeat(3,1fr)">
            <div class="d-kv-item"><div class="d-kv-k">提现金额</div><div class="d-kv-v num">{{ formatCents(target.amount) }}</div></div>
            <div class="d-kv-item"><div class="d-kv-k">当前状态</div><div class="d-kv-v" style="font-size:13px">{{ withdrawStatusLabel(target.status) }}</div></div>
            <div class="d-kv-item"><div class="d-kv-k">申请时间</div><div class="d-kv-v num" style="font-size:12px">{{ formatBeijingDateTime(target.created_at) }}</div></div>
          </div>

          <template v-if="modalMode === 'detail'">
            <div class="d-kv-grid" style="grid-template-columns:1fr 1fr">
              <div class="d-kv-item"><div class="d-kv-k">处理人</div><div class="d-kv-v" style="font-size:13px">{{ target.reviewer_name || '—' }}</div></div>
              <div class="d-kv-item"><div class="d-kv-k">审核时间</div><div class="d-kv-v num" style="font-size:12px">{{ formatBeijingDateTime(target.reviewed_at) }}</div></div>
              <div class="d-kv-item"><div class="d-kv-k">打款时间</div><div class="d-kv-v num" style="font-size:12px">{{ formatBeijingDateTime(target.paid_at) }}</div></div>
              <div class="d-kv-item"><div class="d-kv-k">打款凭证号</div><div class="d-kv-v mono">{{ target.payout_ref || '—' }}</div></div>
            </div>
            <div v-if="target.payout_note" class="d-rate-box">打款备注：{{ target.payout_note }}</div>
            <div v-if="target.reject_reason" class="d-warn-inline">拒绝原因：{{ target.reject_reason }}</div>
            <div v-if="target.fail_reason" class="d-warn-inline" data-testid="withdraw-modal-fail-reason">最近打款失败原因：{{ target.fail_reason }}（状态保持待打款，不自动重试）</div>
          </template>

          <template v-else-if="modalMode === 'approve'">
            <div class="d-warn-inline">通过后进入「待打款」状态，金额继续保持冻结；需财务人工线下打款并回填打款单号，系统不做自动转账。</div>
          </template>

          <template v-else-if="modalMode === 'reject'">
            <div class="field">
              <label>拒绝原因 <span class="req">*</span>（拒绝后立即解冻，金额回到可提现）</label>
              <input v-model="reason" class="input" placeholder="请输入拒绝原因" data-testid="withdraw-reject-reason" />
              <div class="d-preset-row">
                <button v-for="p in REJECT_PRESETS" :key="p" type="button" class="btn btn-sm btn-secondary" @click="reason = p">{{ p }}</button>
              </div>
            </div>
          </template>

          <template v-else-if="modalMode === 'payout'">
            <div v-if="target.fail_reason" class="d-warn-inline" data-testid="payout-prev-fail">上次失败原因：{{ target.fail_reason }}。请核实后人工重打，打款成功只扣减一次冻结金额。</div>
            <div class="d-choice-row">
              <button type="button" class="d-choice" :class="{ 'is-active': payoutMode === 'success' }" data-testid="payout-mode-success" @click="payoutMode = 'success'; modalError = ''">
                <div style="font-weight:600;font-size:13px">打款成功（已完成）</div>
                <div class="hint" style="margin-top:4px">回填凭证号，扣减冻结并计已提现</div>
              </button>
              <button type="button" class="d-choice" :class="{ 'is-active': payoutMode === 'fail' }" data-testid="payout-mode-fail" @click="payoutMode = 'fail'; modalError = ''">
                <div style="font-weight:600;font-size:13px">打款失败（保持待打款）</div>
                <div class="hint" style="margin-top:4px">记录原因，不自动重试</div>
              </button>
            </div>
            <div v-if="payoutMode === 'success'" class="field">
              <label>打款单号 / 线下转账流水号 <span class="req">*</span></label>
              <input v-model="payoutRef" class="input" placeholder="如 BANK202612250001" data-testid="payout-ref-input" />
              <label style="margin-top:6px">打款备注（选填）</label>
              <input v-model="payoutNote" class="input" placeholder="选填备注" data-testid="payout-note-input" />
            </div>
            <div v-else class="field">
              <label>打款失败原因 <span class="req">*</span></label>
              <input v-model="reason" class="input" placeholder="填写失败原因，便于财务重打前核对" data-testid="payout-fail-reason-input" />
              <div class="d-preset-row">
                <button v-for="p in FAIL_PRESETS" :key="p" type="button" class="btn btn-sm btn-secondary" @click="reason = p">{{ p }}</button>
              </div>
            </div>
          </template>

          <div v-if="modalNotice" class="d-ok-inline" data-testid="withdraw-modal-notice">{{ modalNotice }}</div>
          <div v-if="modalError" class="d-err-inline" data-testid="withdraw-modal-error">{{ modalError }}</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="submitting" @click="modalOpen = false">{{ modalMode === 'detail' ? '关闭' : '取消' }}</button>
          <button
            v-if="modalMode === 'approve'"
            type="button"
            class="btn btn-primary"
            :disabled="submitting || !session.canDistWithdraw"
            data-testid="withdraw-approve-confirm"
            @click="runAction('approve')"
          >
{{ submitting ? '提交中…' : '通过审核' }}
</button>
          <button
            v-else-if="modalMode === 'reject'"
            type="button"
            class="btn btn-primary"
            :disabled="submitting || !session.canDistWithdraw"
            data-testid="withdraw-reject-confirm"
            @click="runAction('reject')"
          >
{{ submitting ? '提交中…' : '确认拒绝' }}
</button>
          <button
            v-else-if="modalMode === 'payout'"
            type="button"
            class="btn btn-primary"
            :disabled="submitting || !session.canDistWithdraw"
            data-testid="payout-submit-confirm"
            @click="runAction(payoutMode === 'success' ? 'payout' : 'payout-fail')"
          >
{{ submitting ? '提交中…' : payoutMode === 'success' ? '确认打款完成' : '确认标记失败' }}
</button>
        </div>
      </div>
    </div>
  </section>
</template>
