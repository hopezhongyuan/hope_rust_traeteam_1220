<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import {
  getDistributorDetail,
  setDistributorStatus,
  unbindDistributor,
  type DistributorDetail,
} from '../api/distribution';
import { navigate, navigateFull, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatCents, formatBeijingDateTime } from '../utils/format';
import {
  bindLogText,
  commissionStatusChip,
  commissionStatusLabel,
  distributorStatusChip,
  distributorStatusLabel,
  distributionErrorMessage,
  isConflictOrNotFound,
  isNetworkFailure,
  levelLabel,
  withdrawStatusChip,
  withdrawStatusLabel,
} from '../utils/distribution';

type TabKey = 'ledger' | 'withdraw' | 'settlement' | 'bindlog';
const tab = ref<TabKey>((['ledger', 'withdraw', 'settlement', 'bindlog'].includes(String(route.query.tab)) ? String(route.query.tab) : 'ledger') as TabKey);
const detail = ref<DistributorDetail | null>(null);
const loading = ref(true);
const loadError = ref('');
const actionError = ref('');

const unbindOpen = ref(false);
const unbindReason = ref('');
const unbindNote = ref('');
const statusOpen = ref(false);
const statusReason = ref('');
const statusAction = ref<'enable' | 'disable'>('disable');
const submitting = ref(false);

const refId = computed(() => String(route.query.id || route.query.code || '').trim());
const canManage = computed(() => session.canDistManage);

onMounted(() => {
  void loadDetail();
});

async function loadDetail(): Promise<void> {
  if (!refId.value) {
    loading.value = false;
    loadError.value = '缺少分销员 ID 或推广码参数';
    return;
  }
  loading.value = true;
  loadError.value = '';
  try {
    detail.value = await getDistributorDetail(refId.value);
  } catch (err) {
    loadError.value = distributionErrorMessage(err);
  } finally {
    loading.value = false;
  }
}

function switchTab(next: TabKey): void {
  tab.value = next;
}

function goBack(): void {
  const from = String(route.query.from || '');
  if (from.startsWith('/admin/distribution') && !from.startsWith('/admin/distribution/detail')) navigateFull(from);
  else navigate('/admin/distribution');
}

function openStatus(action: 'enable' | 'disable'): void {
  statusAction.value = action;
  statusReason.value = '';
  actionError.value = '';
  statusOpen.value = true;
}

function openUnbind(): void {
  if (!detail.value?.parent) return;
  unbindReason.value = '';
  unbindNote.value = '';
  actionError.value = '';
  unbindOpen.value = true;
}

async function submitStatus(): Promise<void> {
  if (!detail.value || submitting.value) return;
  submitting.value = true;
  actionError.value = '';
  try {
    detail.value = await setDistributorStatus(detail.value.id, statusAction.value, {
      reason: statusReason.value.trim() || undefined,
    });
    statusOpen.value = false;
    showToast(detail.value.status === 'active' ? '已启用分销员' : '已停用分销员，历史待结算照常入账');
  } catch (err) {
    await reconcileAfterError(err);
  } finally {
    submitting.value = false;
  }
}

async function submitUnbind(): Promise<void> {
  if (!detail.value || submitting.value) return;
  if (!unbindReason.value.trim()) {
    actionError.value = '请填写解绑原因（将记录到操作日志）';
    return;
  }
  submitting.value = true;
  actionError.value = '';
  try {
    detail.value = await unbindDistributor(detail.value.id, {
      reason: unbindReason.value.trim(),
      note: unbindNote.value.trim() || undefined,
    });
    unbindOpen.value = false;
    showToast('已解绑与上级的关系，历史佣金与待结算保留');
  } catch (err) {
    await reconcileAfterError(err);
  } finally {
    submitting.value = false;
  }
}

async function reconcileAfterError(err: unknown): Promise<void> {
  if (isNetworkFailure(err) || isConflictOrNotFound(err)) {
    try {
      detail.value = await getDistributorDetail(refId.value);
    } catch {
      // 保留原详情
    }
  }
  actionError.value = distributionErrorMessage(err);
  if (isNetworkFailure(err)) statusOpen.value = false;
}
</script>

<template>
  <section class="page" data-testid="dist-detail-page">
    <Teleport to="#admin-top-actions" defer>
      <template v-if="detail">
<button type="button" class="btn btn-secondary" :disabled="loading" @click="loadDetail"><Icon name="refresh" :size="14" />刷新</button>
        <span class="danger-group" aria-label="危险操作">
          <button
            type="button"
            class="btn btn-danger-outline"
            :disabled="!canManage || !detail.parent"
            :title="!canManage ? '当前账号无分销员管理权限' : !detail.parent ? '当前无上级关系' : '解绑与上级关系'"
            data-testid="detail-unbind-btn"
            @click="openUnbind"
          >
解绑关系
</button>
          <button
            type="button"
            class="btn"
            :class="detail.status === 'active' ? 'btn-danger' : 'btn-primary'"
            :disabled="!canManage"
            :title="canManage ? '' : '当前账号无分销员管理权限'"
            data-testid="detail-toggle-status-btn"
            @click="openStatus(detail.status === 'active' ? 'disable' : 'enable')"
          >
{{ detail.status === 'active' ? '停用分销员' : '启用分销员' }}
</button>
        </span>
      </template>
    </Teleport>


    

    <div v-if="loading && !detail" class="card" data-state="loading" data-testid="dist-detail-loading">
      <div class="card-body">
        <div class="skeleton" style="height:72px;border-radius:14px;margin-bottom:14px"></div>
        <div class="skeleton" style="height:180px;border-radius:14px"></div>
      </div>
    </div>

    <div v-else-if="loadError && !detail" class="card empty-state" data-state="error" data-testid="dist-detail-error">
      <div class="empty-title">分销员详情加载失败</div>
      <div class="empty-desc" style="margin:10px 0 16px">{{ loadError }}</div>
      <button type="button" class="btn btn-primary" data-testid="dist-detail-retry" @click="loadDetail">重试</button>
    </div>

    <template v-else-if="detail">
      <div style="margin-bottom:12px"><button type="button" class="btn-link" style="margin-bottom:8px" data-testid="dist-detail-back" @click="goBack"><Icon name="back" :size="12" />返回分销员列表</button></div>
      <div v-if="actionError && !unbindOpen && !statusOpen" class="d-err-inline" style="margin-bottom:14px" data-testid="detail-action-error">
        {{ actionError }}
      </div>

      <div class="d-hero">
        <div style="display:flex;align-items:center;gap:14px">
          <div class="d-avatar-lg">{{ (detail.nickname || '微').slice(0, 1) }}</div>
          <div>
            <div style="display:flex;align-items:center;gap:8px">
              <span style="font-size:22px;font-weight:600">{{ detail.nickname || '微信用户' }}</span>
              <span class="chip" :class="distributorStatusChip(detail.status)" data-testid="detail-status-chip">{{ distributorStatusLabel(detail.status) }}</span>
            </div>
            <div class="muted num" style="font-size:12px;margin-top:6px">
              {{ detail.user_no || `U${detail.user_id}` }} · {{ detail.phone_masked || '手机号未绑定' }} · 推广码 <b class="mono" data-testid="detail-dist-code">{{ detail.dist_code }}</b> · {{ formatBeijingDateTime(detail.bound_at) }} 加入
            </div>
          </div>
        </div>
        <div style="text-align:right">
          <div class="hint">可提现（元）</div>
          <div class="num" style="font-size:34px;font-weight:600;letter-spacing:-0.03em" data-testid="detail-withdrawable">{{ formatCents(detail.summary.withdrawable_amount) }}</div>
          <div class="hint num">累计佣金 {{ formatCents(detail.summary.total_commission) }}</div>
        </div>
      </div>

      <div v-if="detail.status === 'disabled'" class="d-warn-inline" style="margin-bottom:16px" data-testid="detail-disabled-banner">
        该分销员已停用：新订单不再产生新佣金、推广链接不再建立新绑定；停用前已产生的待结算佣金仍按 T+7 入账，历史记录完整保留。
      </div>

      <div class="card" style="margin-bottom:16px">
        <div class="card-head">
          <div class="card-title">上下级关系 <span class="card-sub">单上级 · 最多两级 · 解绑只影响新订单归属</span></div>
          <span class="chip chip-blue num">直属 {{ detail.direct_count }} · 二级 {{ detail.second_level_count }} · 团队 {{ detail.team_count }} 人</span>
        </div>
        <div class="card-body">
          <div class="d-chain" data-testid="detail-relation-chain">
            <div class="d-chain-node">
              <div class="hint">直属上级</div>
              <template v-if="detail.parent">
                <div style="font-weight:600;margin-top:5px">{{ detail.parent.nickname || `用户 ${detail.parent.user_id}` }}</div>
                <div class="cell-sub num">推广码 {{ detail.parent.dist_code }} · {{ formatBeijingDateTime(detail.parent.bound_at) }}</div>
              </template>
              <div v-else style="font-weight:600;margin-top:5px;color:var(--text-3)">暂无上级</div>
            </div>
            <Icon name="chev" :size="16" />
            <div class="d-chain-node is-current">
              <div class="hint">当前分销员</div>
              <div style="font-weight:600;margin-top:5px">{{ detail.nickname || '微信用户' }}</div>
              <div class="cell-sub num">{{ detail.dist_code }}</div>
            </div>
            <Icon name="chev" :size="16" />
            <div class="d-chain-node">
              <div class="hint">团队下级</div>
              <div style="font-weight:600;margin-top:5px" class="num">{{ detail.direct_count }} 名直属下级</div>
              <div class="cell-sub num">二级下级共 {{ detail.second_level_count }} 名</div>
            </div>
          </div>

          <div v-if="detail.direct_downlines.length" style="margin-top:16px">
            <div style="font-size:12px;font-weight:600;margin-bottom:8px">直属下级（最多展示最近 100 名，普通买家未开通分销员身份时无分销员 ID）</div>
            <div class="tbl-wrap">
              <table class="tbl">
                <thead><tr><th>下级昵称</th><th>用户 ID</th><th>层级</th><th>绑定时间</th><th class="th-right">操作</th></tr></thead>
                <tbody>
                  <tr v-for="d in detail.direct_downlines" :key="d.user_id" data-testid="detail-downline-row">
                    <td>{{ d.nickname || '微信用户' }}</td>
                    <td class="num">{{ d.user_id }}</td>
                    <td>{{ levelLabel(d.depth) }}</td>
                    <td class="num" style="font-size:12px">{{ formatBeijingDateTime(d.bound_at) }}</td>
                    <td class="td-right">
                      <button v-if="d.distributor_id" type="button" class="btn-link" @click="navigate('/admin/distribution/detail', { id: d.distributor_id })">查看分销员</button>
                      <span v-else class="tag">未开通推广</span>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
          </div>
        </div>
      </div>

      <div class="d-detail-layout">
        <div class="card">
          <div class="card-head" style="padding:12px 16px">
            <div class="d-tabs" role="tablist">
              <button type="button" class="d-tab" :class="{ 'is-active': tab === 'ledger' }" data-testid="detail-tab-ledger" @click="switchTab('ledger')">佣金流水（{{ detail.ledger_items.length }}）</button>
              <button type="button" class="d-tab" :class="{ 'is-active': tab === 'withdraw' }" data-testid="detail-tab-withdraw" @click="switchTab('withdraw')">提现记录（{{ detail.withdrawals.length }}）</button>
              <button type="button" class="d-tab" :class="{ 'is-active': tab === 'settlement' }" data-testid="detail-tab-settlement" @click="switchTab('settlement')">结算批次</button>
              <button type="button" class="d-tab" :class="{ 'is-active': tab === 'bindlog' }" data-testid="detail-tab-bindlog" @click="switchTab('bindlog')">绑定日志（{{ detail.bind_logs.length }}）</button>
            </div>
            <button
              v-if="tab === 'ledger'"
              type="button"
              class="btn-link"
              data-testid="detail-more-ledger"
              @click="navigate('/admin/distribution/commissions', { distributor_id: detail.id })"
            >
全部流水
</button>
            <button
              v-else-if="tab === 'withdraw'"
              type="button"
              class="btn-link"
              @click="navigate('/admin/distribution/withdrawals', { keyword: detail.dist_code })"
            >
提现管理
</button>
          </div>

          <div v-if="tab === 'ledger'" class="tbl-wrap" data-testid="detail-ledger-panel">
            <table v-if="detail.ledger_items.length" class="tbl">
              <thead><tr><th>时间 / 订单号</th><th>层级</th><th class="th-right">基数</th><th class="th-right">佣金</th><th>状态</th></tr></thead>
              <tbody>
                <tr v-for="l in detail.ledger_items" :key="l.id" data-testid="detail-ledger-row">
                  <td>
                    <div class="num" style="font-size:12px">{{ formatBeijingDateTime(l.created_at) }}</div>
                    <div class="cell-sub num">{{ l.order_no }}</div>
                  </td>
                  <td>{{ levelLabel(l.level) }} <span class="hint num">({{ l.rate_bps / 100 }}%)</span></td>
                  <td class="td-right num">{{ formatCents(l.base_amount) }}</td>
                  <td class="td-right num" style="font-weight:600">{{ formatCents(l.amount) }}</td>
                  <td><span class="chip" :class="commissionStatusChip(l.status)">{{ commissionStatusLabel(l.status) }}</span></td>
                </tr>
              </tbody>
            </table>
            <div v-else class="empty-state" style="padding:34px 20px" data-testid="detail-ledger-empty">
              <div class="empty-title">暂无佣金流水</div>
              <div class="empty-desc">未配置比例、自购或停用期间订单均不生成流水。</div>
            </div>
          </div>

          <div v-else-if="tab === 'withdraw'" class="tbl-wrap" data-testid="detail-withdraw-panel">
            <table v-if="detail.withdrawals.length" class="tbl">
              <thead><tr><th>提现单号</th><th class="th-right">金额</th><th>状态</th><th>申请时间</th><th>处理人</th></tr></thead>
              <tbody>
                <tr v-for="w in detail.withdrawals" :key="w.id" data-testid="detail-withdraw-row">
                  <td class="num">{{ w.withdraw_no }}<div v-if="w.fail_reason" class="cell-error">上次失败：{{ w.fail_reason }}</div></td>
                  <td class="td-right num">{{ formatCents(w.amount) }}</td>
                  <td><span class="chip" :class="withdrawStatusChip(w.status)">{{ withdrawStatusLabel(w.status) }}</span></td>
                  <td class="num" style="font-size:12px">{{ formatBeijingDateTime(w.created_at) }}</td>
                  <td>{{ w.reviewer_name || '—' }}</td>
                </tr>
              </tbody>
            </table>
            <div v-else class="empty-state" style="padding:34px 20px" data-testid="detail-withdraw-empty">
              <div class="empty-title">暂无提现记录</div>
              <div class="empty-desc">分销员发起提现后会出现在这里。</div>
            </div>
          </div>

          <div v-else-if="tab === 'settlement'" class="tbl-wrap" data-testid="detail-settlement-panel">
            <table v-if="detail.settlements.length" class="tbl">
              <thead><tr><th>结算周期</th><th class="th-right">金额</th><th>入账时间</th><th>状态</th></tr></thead>
              <tbody>
                <tr v-for="s in detail.settlements" :key="s.id">
                  <td class="num">{{ s.period }}</td>
                  <td class="td-right num">{{ formatCents(s.amount) }}</td>
                  <td class="num" style="font-size:12px">{{ formatBeijingDateTime(s.settled_at) }}</td>
                  <td><span class="chip chip-green">已结算</span></td>
                </tr>
              </tbody>
            </table>
            <div v-else class="empty-state" style="padding:34px 20px" data-testid="detail-settlement-empty">
              <div class="empty-title">暂无结算批次</div>
              <div class="empty-desc">订单完成满 7 天后，每日 02:00（北京时间）自动入账生成结算记录。</div>
            </div>
          </div>

          <div v-else data-testid="detail-bindlog-panel">
            <div v-if="detail.bind_logs.length" class="d-log-list">
              <div v-for="log in detail.bind_logs" :key="log.id" class="d-log-row" data-testid="detail-bindlog-row">
                <div class="d-log-dot" :style="log.action === 'unbind' ? 'background:var(--red)' : ''"></div>
                <div style="flex:1">
                  <div style="font-size:13px;font-weight:500">{{ bindLogText(log) }}</div>
                  <div class="cell-sub num">{{ formatBeijingDateTime(log.created_at) }} · 操作人 {{ log.operator && log.operator !== 'system' ? log.operator : '系统' }}</div>
                </div>
                <span class="chip" :class="log.action === 'unbind' ? 'chip-red' : 'chip-green'">{{ log.action === 'unbind' ? '解绑' : '绑定' }}</span>
              </div>
            </div>
            <div v-else class="empty-state" style="padding:34px 20px" data-testid="detail-bindlog-empty">
              <div class="empty-title">暂无绑定日志</div>
              <div class="empty-desc">记录上级绑定与解绑历史，按时间倒序展示。</div>
            </div>
          </div>
        </div>

        <div class="card">
          <div class="card-head"><div class="card-title">佣金概览</div></div>
          <div class="card-body">
            <div class="d-kv-grid" data-testid="detail-summary-grid">
              <div class="d-kv-item"><div class="d-kv-k">累计佣金</div><div class="d-kv-v num">{{ formatCents(detail.summary.total_commission) }}</div></div>
              <div class="d-kv-item"><div class="d-kv-k">已入账净额</div><div class="d-kv-v num">{{ formatCents(detail.summary.settled_commission) }}</div></div>
              <div class="d-kv-item"><div class="d-kv-k">待结算</div><div class="d-kv-v num" style="color:var(--amber)">{{ formatCents(detail.summary.pending_commission) }}</div></div>
              <div class="d-kv-item"><div class="d-kv-k">已回冲</div><div class="d-kv-v num" style="color:var(--red)">{{ formatCents(detail.summary.reversed_commission) }}</div></div>
              <div class="d-kv-item"><div class="d-kv-k">待抵扣</div><div class="d-kv-v num">{{ formatCents(detail.summary.offset_amount) }}</div></div>
              <div class="d-kv-item"><div class="d-kv-k">已提现</div><div class="d-kv-v num">{{ formatCents(detail.summary.withdrawn_amount) }}</div></div>
              <div class="d-kv-item"><div class="d-kv-k">冻结（待审/待打款）</div><div class="d-kv-v num">{{ formatCents(detail.summary.frozen_amount) }}</div></div>
              <div class="d-kv-item" style="background:var(--blue-soft)"><div class="d-kv-k">可提现</div><div class="d-kv-v num" style="color:var(--blue-deep)">{{ formatCents(detail.summary.withdrawable_amount) }}</div></div>
            </div>
            <p class="hint" style="margin:12px 0 0;line-height:1.6">可提现金额为已入账金额减去冻结与已提现金额，最低提现 ¥1.00；提交提现后金额即冻结，由管理员人工打款并登记凭证，系统不自动转账。</p>
          </div>
        </div>
      </div>
    </template>

    <!-- 解绑弹层 -->
    <div v-if="unbindOpen && detail" class="modal-mask" @click.self="!submitting && (unbindOpen = false)">
      <div v-focus-trap="() => { if (!submitting) unbindOpen = false; }" class="dialog" role="dialog" aria-modal="true" aria-label="解绑分销关系" data-testid="detail-unbind-modal">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">解绑分销关系</div>
            <div class="dialog-sub">{{ detail.nickname || '微信用户' }} · 直属上级 {{ detail.parent?.nickname || '—' }}</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" :disabled="submitting" @click="unbindOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="d-warn-inline">解绑后新订单不再归属原上级（二级归属同步终止）；该分销员自己的下级关系保留。已产生的佣金、待结算与提现记录保留，解绑日志不可撤销删除。</div>
          <div class="field">
            <label>解绑原因 <span class="req">*</span></label>
            <input v-model="unbindReason" class="input" placeholder="如：用户申请 / 关系异常 / 合规要求" data-testid="unbind-reason-input" />
          </div>
          <div class="field">
            <label>补充说明</label>
            <input v-model="unbindNote" class="input" placeholder="选填，会记录到操作日志" data-testid="unbind-note-input" />
          </div>
          <div v-if="actionError" class="d-err-inline" data-testid="unbind-error">{{ actionError }}</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="submitting" @click="unbindOpen = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="submitting" data-testid="unbind-submit-btn" @click="submitUnbind">{{ submitting ? '解绑中…' : '确认解绑' }}</button>
        </div>
      </div>
    </div>

    <!-- 启停弹层 -->
    <div v-if="statusOpen && detail" class="modal-mask" @click.self="!submitting && (statusOpen = false)">
      <div v-focus-trap="() => { if (!submitting) statusOpen = false; }" class="dialog" role="dialog" aria-modal="true" aria-label="变更分销员状态" data-testid="detail-status-modal">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">{{ statusAction === 'disable' ? '停用分销员' : '启用分销员' }}</div>
            <div class="dialog-sub">{{ detail.nickname || '微信用户' }} · {{ detail.dist_code }}</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" :disabled="submitting" @click="statusOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="d-warn-inline">停用只停止新佣金与新绑定，不影响停用前已产生的待结算 T+7 入账与历史数据读取。重复操作不会产生额外影响。</div>
          <div class="field">
            <label>原因（选填）</label>
            <input v-model="statusReason" class="input" data-testid="detail-status-reason" placeholder="填写原因便于操作审计追溯" />
          </div>
          <div v-if="actionError" class="d-err-inline" data-testid="detail-status-error">{{ actionError }}</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="submitting" @click="statusOpen = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="submitting" data-testid="detail-status-submit" @click="submitStatus">{{ submitting ? '处理中…' : '确认' }}</button>
        </div>
      </div>
    </div>
  </section>
</template>
