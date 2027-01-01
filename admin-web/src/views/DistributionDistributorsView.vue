<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import Icon from '../components/Icon.vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import {
  listDistributors,
  listWithdrawals,
  setDistributorStatus,
  type DistributorListItem,
} from '../api/distribution';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { internalToolsVisible } from '../stores/internalAccess';
import { showToast } from '../stores/toast';
import { formatCents, formatBeijingDateTime } from '../utils/format';
import {
  distributorStatusChip,
  distributorStatusLabel,
  distributionErrorMessage,
  isConflictOrNotFound,
  isNetworkFailure,
} from '../utils/distribution';

const filters = reactive({
  keyword: String(route.query.keyword || ''),
  status: String(route.query.status || ''),
  team_size: String(route.query.team_size || ''),
});
const page = ref(Math.max(1, Number(route.query.page) || 1));
const pageSize = ref([10, 20, 50].includes(Number(route.query.page_size)) ? Number(route.query.page_size) : 20);
const items = ref<DistributorListItem[]>([]);
const total = ref(0);
const pendingWithdrawCount = ref<number | null>(null);
const loading = ref(true);
const loadError = ref('');

const hasFilters = computed(() => Boolean(filters.keyword.trim() || filters.status || filters.team_size));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});
const internalToolsOn = computed(() => internalToolsVisible());
const activeOnPage = computed(() => items.value.filter((i) => i.status === 'active').length);
const withdrawableOnPage = computed(() => items.value.reduce((s, i) => s + i.withdrawable_amount, 0));

const statusModalOpen = ref(false);
const statusTarget = ref<DistributorListItem | null>(null);
const statusAction = ref<'enable' | 'disable'>('disable');
const statusReason = ref('');
const statusNote = ref('');
const statusSaving = ref(false);
const statusError = ref('');

onMounted(() => {
  void loadList();
  void loadPendingCount();
});

async function loadPendingCount(): Promise<void> {
  try {
    const res = await listWithdrawals({ status: 'pending', page: 1, page_size: 1 });
    pendingWithdrawCount.value = res.total;
  } catch {
    pendingWithdrawCount.value = null;
  }
}

function listFromKey(): string {
  const qs = new URLSearchParams({
    ...(filters.keyword.trim() ? { keyword: filters.keyword.trim() } : {}),
    ...(filters.status ? { status: filters.status } : {}),
    ...(filters.team_size ? { team_size: filters.team_size } : {}),
    ...(page.value > 1 ? { page: String(page.value) } : {}),
    ...(pageSize.value !== 20 ? { page_size: String(pageSize.value) } : {}),
  }).toString();
  return `/admin/distribution${qs ? `?${qs}` : ''}`;
}

function syncUrl(): void {
  navigate('/admin/distribution', {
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
    const res = await listDistributors({
      keyword: filters.keyword.trim() || undefined,
      status: filters.status || undefined,
      team_size: filters.team_size || undefined,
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
  filters.keyword = '';
  filters.status = '';
  filters.team_size = '';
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

function openPendingWithdrawals(): void {
  showToast('正在进入待审核提现列表：审核期间金额冻结，审核通过后进入待打款');
  navigate('/admin/distribution/withdrawals', { status: 'pending' });
}

function openDetail(item: DistributorListItem): void {
  navigate('/admin/distribution/detail', { id: item.id, from: listFromKey() });
}

function openStatusModal(item: DistributorListItem, action: 'enable' | 'disable'): void {
  if (!session.canDistManage) return;
  statusTarget.value = item;
  statusAction.value = action;
  statusReason.value = '';
  statusNote.value = '';
  statusError.value = '';
  statusModalOpen.value = true;
}

async function submitStatus(): Promise<void> {
  if (statusSaving.value || !statusTarget.value) return;
  statusSaving.value = true;
  statusError.value = '';
  const targetId = statusTarget.value.id;
  try {
    const updated = await setDistributorStatus(targetId, statusAction.value, {
      reason: statusReason.value.trim() || undefined,
      note: statusNote.value.trim() || undefined,
    });
    const idx = items.value.findIndex((i) => i.id === targetId);
    if (idx >= 0) items.value.splice(idx, 1, { ...items.value[idx], status: updated.status });
    statusModalOpen.value = false;
    showToast(updated.status === 'active' ? '已启用分销员，新订单可正常计佣' : '已停用分销员，历史佣金照常结算');
  } catch (err) {
    if (isNetworkFailure(err) || isConflictOrNotFound(err)) {
      await loadList();
      statusError.value = `${distributionErrorMessage(err)}（已刷新列表最新状态）`;
    } else {
      statusError.value = distributionErrorMessage(err);
    }
  } finally {
    statusSaving.value = false;
  }
}
</script>

<template>
  <section class="page" data-testid="distributors-page">
    <Teleport to="#admin-top-actions" defer>
      <button v-if="internalToolsOn" type="button" class="btn btn-secondary" data-testid="distributors-states-link" @click="navigate('/admin/distribution/states')">异常与冲突说明</button>
        <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="distributors-refresh-btn" @click="loadList(); loadPendingCount()">
          <Icon name="refresh" :size="14" />刷新
        </button>
    </Teleport>

    <div class="d-stat-grid">
      <div class="d-stat-card">
        <div class="d-stat-k">当前筛选分销员</div>
        <div class="d-stat-v num" data-testid="distributors-stat-total">{{ total }}</div>
        <div class="d-stat-sub">自购订单不产生佣金</div>
      </div>
      <div class="d-stat-card">
        <div class="d-stat-k">本页启用</div>
        <div class="d-stat-v num">{{ activeOnPage }}</div>
        <div class="d-stat-sub">停用只影响新佣金与新绑定</div>
      </div>
      <div class="d-stat-card">
        <div class="d-stat-k">本页可提现合计</div>
        <div class="d-stat-v num" style="font-size:22px">{{ formatCents(withdrawableOnPage) }}</div>
        <div class="d-stat-sub">可提现 = 已入账 − 冻结 − 已提现</div>
      </div>
      <button
        type="button"
        class="d-stat-card"
        title="点击进入待审核提现列表：审核期间金额冻结，审核通过后进入待打款"
        data-testid="distributors-pending-withdraw-card"
        @click="openPendingWithdrawals"
      >
        <div class="d-stat-k">待审核提现（全部）</div>
        <div class="d-stat-v num">{{ pendingWithdrawCount ?? '—' }} <small style="font-size:13px;font-weight:400;color:var(--text-3)">笔</small></div>
        <div class="d-stat-sub">人工审核与线下打款，点击进入待审核列表</div>
      </button>
    </div>

    <div class="card">
      <div class="card-body">
        <form class="d-filter-grid" data-testid="distributors-filter-form" @submit.prevent="applyFilters">
          <div class="field">
            <label>昵称 / 手机号 / ID / 用户号 / 推广码</label>
            <input v-model="filters.keyword" class="input" placeholder="支持完整手机号精确匹配" data-testid="distributors-filter-keyword" />
          </div>
          <div class="field">
            <label>状态</label>
            <select v-model="filters.status" class="select" data-testid="distributors-filter-status">
              <option value="">全部状态</option>
              <option value="active">启用</option>
              <option value="disabled">停用</option>
            </select>
          </div>
          <div class="field">
            <label>团队规模</label>
            <select v-model="filters.team_size" class="select" data-testid="distributors-filter-team-size">
              <option value="">全部</option>
              <option value="none">无下级</option>
              <option value="1-10">1–10 人</option>
              <option value="11+">11 人以上</option>
            </select>
          </div>
          <div class="d-filter-actions">
            <button type="submit" class="btn btn-primary" data-testid="distributors-filter-submit">查询</button>
            <button type="button" class="btn btn-secondary" data-testid="distributors-filter-reset" @click="resetFilters">重置</button>
          </div>
        </form>
      </div>

      <div v-if="loadError && items.length" class="d-error-bar" data-testid="distributors-refresh-error" @click="loadList">
        <span>刷新失败：{{ loadError }}（已保留当前列表）</span>
        <button type="button" class="btn-link" @click.stop="loadList">重试</button>
      </div>

      <div class="tbl-wrap">
        <table class="tbl" data-testid="distributors-table">
          <thead>
            <tr>
              <th style="width:230px">分销员</th>
              <th style="width:130px">上级</th>
              <th style="width:130px">团队人数</th>
              <th class="th-right" style="width:115px">累计佣金</th>
              <th class="th-right" style="width:110px">可提现</th>
              <th style="width:80px">状态</th>
              <th style="width:135px">加入时间</th>
              <th class="th-right" style="width:135px">操作</th>
            </tr>
          </thead>
          <InventoryTableState
            v-if="tableMode !== 'success'"
            :mode="tableMode"
            :columns="8"
            :message="loadError"
            :has-filters="hasFilters"
            empty-text="暂无符合条件的分销员"
            @retry="loadList"
            @reset="resetFilters"
          />
          <tbody v-else>
            <tr v-for="item in items" :key="item.id" :data-distributor-id="item.id" data-testid="distributor-row">
              <td>
                <div style="display:flex;align-items:center;gap:10px">
                  <div class="d-avatar-sm">{{ (item.nickname || '微').slice(0, 1) }}</div>
                  <div style="min-width:0">
                    <div class="cell-name">{{ item.nickname || '微信用户' }}</div>
                    <div class="cell-sub num">{{ item.phone_masked || item.user_no || `U${item.user_id}` }} · {{ item.dist_code }}</div>
                  </div>
                </div>
              </td>
              <td>
                <button v-if="item.parent_id" type="button" class="btn-link" @click="navigate('/admin/distribution/detail', { id: item.parent_id })">{{ item.parent_nickname || `#${item.parent_id}` }}</button>
                <span v-else class="muted">—</span>
              </td>
              <td>
                <div class="num" style="font-weight:600">{{ item.team_count }} 人</div>
                <div class="cell-sub num">直属 {{ item.direct_count }} · 二级 {{ item.second_level_count }}</div>
              </td>
              <td class="td-right num">{{ formatCents(item.total_commission) }}</td>
              <td class="td-right num" style="font-weight:600">{{ formatCents(item.withdrawable_amount) }}</td>
              <td><span class="chip" :class="distributorStatusChip(item.status)">{{ distributorStatusLabel(item.status) }}</span></td>
              <td class="num" style="font-size:12px;color:var(--text-2)">{{ formatBeijingDateTime(item.bound_at) }}</td>
              <td class="td-right">
                <div class="row-actions">
                  <button type="button" class="btn-link" :data-testid="`distributor-detail-btn-${item.id}`" @click="openDetail(item)">详情</button>
                  <button
                    type="button"
                    class="btn-link"
                    :class="{ danger: item.status === 'active' }"
                    :data-testid="`distributor-toggle-btn-${item.id}`"
                    :disabled="!session.canDistManage"
                    :title="session.canDistManage ? '' : '当前账号无分销员管理权限'"
                    @click="openStatusModal(item, item.status === 'active' ? 'disable' : 'enable')"
                  >
{{ item.status === 'active' ? '停用' : '启用' }}
</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <InventoryPager :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="onPageChange" />
    </div>

    <div v-if="statusModalOpen && statusTarget" class="modal-mask" @click.self="!statusSaving && (statusModalOpen = false)">
      <div v-focus-trap="() => { if (!statusSaving) statusModalOpen = false; }" class="dialog" role="dialog" aria-modal="true" :aria-label="statusAction === 'disable' ? '停用分销员' : '启用分销员'" data-testid="distributor-status-modal">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">{{ statusAction === 'disable' ? '停用分销员' : '启用分销员' }}</div>
            <div class="dialog-sub">{{ statusTarget.nickname || '微信用户' }} · {{ statusTarget.user_no || statusTarget.user_id }} · {{ statusTarget.dist_code }}</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" :disabled="statusSaving" @click="statusModalOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="d-warn-inline">
            {{ statusAction === 'disable' ? '停用后该分销员不再产生新佣金，推广链接不再建立新绑定；历史佣金、待结算 T+7 入账与提现记录仍可查看。' : '启用后恢复新佣金资格与推广链接绑定能力，既有上下级关系保持不变。' }}
          </div>
          <div class="field">
            <label>原因（选填，记录到操作日志）</label>
            <input v-model="statusReason" class="input" :placeholder="statusAction === 'disable' ? '如：违规推广 / 用户申请 / 账号异常' : '如：整改完成 / 用户申请恢复'" data-testid="distributor-status-reason" />
          </div>
          <div class="field">
            <label>补充说明（选填）</label>
            <input v-model="statusNote" class="input" placeholder="补充处理背景" data-testid="distributor-status-note" />
          </div>
          <div v-if="statusError" class="d-err-inline" data-testid="distributor-status-error">{{ statusError }}</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="statusSaving" @click="statusModalOpen = false">取消</button>
          <button type="button" class="btn" :class="statusAction === 'disable' ? 'btn-primary' : 'btn-primary'" :disabled="statusSaving" data-testid="distributor-status-submit" @click="submitStatus">
            {{ statusSaving ? '提交中…' : statusAction === 'disable' ? '确认停用' : '确认启用' }}
          </button>
        </div>
      </div>
    </div>
  </section>
</template>
