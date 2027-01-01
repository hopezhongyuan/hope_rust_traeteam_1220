<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import { marketingApi, type AdminCommunityItem, type CommunitySummary } from '../api/marketing';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatBeijingDateTime } from '../utils/format';
import { highlightSegments, marketingErrorMessage, marketingStatusChipClass, marketingStatusLabel } from '../utils/marketing';

const filters = reactive({ status: String(route.query.status || 'pending'), type: String(route.query.type || ''), keyword: String(route.query.keyword || '') });
const page = ref(Math.max(1, Number(route.query.page) || 1));
const pageSize = ref([10, 20, 50].includes(Number(route.query.page_size)) ? Number(route.query.page_size) : 20);
const items = ref<AdminCommunityItem[]>([]);
const summary = ref<CommunitySummary>({ pending_count: 0, today_approved: 0, today_rejected: 0, hit_pending_count: 0 });
const total = ref(0);
const loading = ref(true);
const loadError = ref('');
const actionError = ref('');
const busyKey = ref('');

const rejectOpen = ref(false);
const rejectTarget = ref<AdminCommunityItem | null>(null);
const rejectReason = ref('');
const rejecting = ref(false);
const rejectError = ref('');

const hasFilters = computed(() => Boolean(filters.keyword.trim() || filters.type || (filters.status && filters.status !== 'pending')));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});

onMounted(() => void loadList());

async function loadList() {
  loading.value = true;
  loadError.value = '';
  try {
    const res = await marketingApi.communityItems({ status: filters.status, type: filters.type, keyword: filters.keyword.trim(), page: page.value, page_size: pageSize.value });
    items.value = res.items;
    total.value = res.total;
    summary.value = res.summary;
    navigate('/admin/marketing/community', { status: filters.status, type: filters.type, keyword: filters.keyword.trim(), page: page.value, page_size: pageSize.value }, { replace: true });
  } catch (err) {
    loadError.value = marketingErrorMessage(err, '审核列表加载失败');
  } finally {
    loading.value = false;
  }
}

function applyFilters() { page.value = 1; void loadList(); }
function setStatus(status: string) { filters.status = status; applyFilters(); }
function resetFilters() { Object.assign(filters, { status: '', type: '', keyword: '' }); applyFilters(); }
function changePage(p: number, size: number) { page.value = p; pageSize.value = size; void loadList(); }
function statusTabs(): Array<[string, string]> { return [['pending', '待审核'], ['approved', '已通过'], ['rejected', '已拒绝'], ['hidden', '已隐藏'], ['', '全部状态']]; }

function openDetail(item: AdminCommunityItem) {
  navigate('/admin/marketing/community/detail', { type: item.target_type, id: item.id });
}

async function review(item: AdminCommunityItem, action: 'approve' | 'hide') {
  if (busyKey.value) return;
  const key = `${item.target_type}-${item.id}`;
  busyKey.value = key;
  actionError.value = '';
  try {
    await marketingApi.reviewCommunity(item.target_type, item.id, action);
    showToast(action === 'approve' ? '已通过审核并公开' : '内容已隐藏，列表与详情不再公开可见');
    await loadList();
  } catch (err) {
    actionError.value = marketingErrorMessage(err, '审核操作失败');
    if ((err as { status?: number })?.status === 409) await loadList();
  } finally { busyKey.value = ''; }
}

function openReject(item: AdminCommunityItem) {
  rejectTarget.value = item;
  rejectReason.value = '';
  rejectError.value = '';
  rejectOpen.value = true;
}

async function submitReject() {
  if (!rejectTarget.value || rejecting.value) return;
  rejectError.value = '';
  if (!rejectReason.value.trim()) { rejectError.value = '请填写拒绝理由（服务端空理由返回 400）'; return; }
  if ([...rejectReason.value.trim()].length > 200) { rejectError.value = '拒绝理由不能超过 200 字'; return; }
  rejecting.value = true;
  try {
    await marketingApi.reviewCommunity(rejectTarget.value.target_type, rejectTarget.value.id, 'reject', rejectReason.value.trim());
    rejectOpen.value = false;
    showToast('已拒绝该内容，理由将展示给作者');
    await loadList();
  } catch (err) {
    rejectError.value = marketingErrorMessage(err, '拒绝操作失败');
  } finally { rejecting.value = false; }
}
</script>

<template>
  <section class="page" data-testid="marketing-community-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" :disabled="loading" @click="loadList">刷新</button>
    </Teleport>

    <div class="mkt-stat-grid" style="margin-top:16px">
      <div class="card mkt-stat"><div class="mkt-stat-label">待审核</div><div class="mkt-stat-value num">{{ summary.pending_count }}</div><div class="hint">主题与评论合计</div></div>
      <div class="card mkt-stat"><div class="mkt-stat-label">今日通过</div><div class="mkt-stat-value num">{{ summary.today_approved }}</div><div class="hint">按北京时间自然日</div></div>
      <div class="card mkt-stat"><div class="mkt-stat-label">今日拒绝</div><div class="mkt-stat-value num">{{ summary.today_rejected }}</div><div class="hint">按北京时间自然日</div></div>
      <div class="card mkt-stat"><div class="mkt-stat-label">敏感词待审命中</div><div class="mkt-stat-value num">{{ summary.hit_pending_count }}</div><div class="hint">标黄提示，须人工判断语境</div></div>
    </div>

    <div class="mkt-note-bar">敏感词命中仅作人工复核提示，不会自动拒绝内容。</div>

    <div class="card" style="margin-top:16px">
      <div class="mkt-status-tabs">
        <button v-for="[key, label] in statusTabs()" :key="key" type="button" class="mkt-status-tab" :class="{ 'is-active': filters.status === key }" :data-status-tab="key || 'all'" @click="setStatus(key)">{{ label }}</button>
      </div>
      <div class="card-body mkt-filter-bar" style="border-top:1px solid var(--line)">
        <input v-model="filters.keyword" class="input" style="width:240px" placeholder="搜索标题或正文关键词" data-testid="community-keyword-input" @keyup.enter="applyFilters" />
        <select v-model="filters.type" class="select" style="width:140px" data-testid="community-type-filter"><option value="">全部类型</option><option value="topic">主题</option><option value="comment">评论</option></select>
        <button type="button" class="btn btn-primary" @click="applyFilters">查询</button>
        <button type="button" class="btn btn-secondary" @click="resetFilters">重置</button>
      </div>
      <div v-if="actionError" class="mkt-error-box" style="margin:0 16px 12px" data-testid="community-action-error">{{ actionError }}</div>
      <div v-if="loadError && items.length" class="mkt-warn-box">刷新失败，已保留当前列表：{{ loadError }}</div>
      <div v-if="tableMode !== 'success'" class="tbl-wrap">
        <table class="tbl"><InventoryTableState :mode="tableMode" :columns="1" :message="loadError" :has-filters="hasFilters" :empty-text="filters.status === 'pending' ? '暂无待审核内容' : '暂无社区内容'" :empty-desc="filters.status === 'pending' ? '用户发布主题或评论后会进入审核队列，请稍后刷新。' : '用户发布主题或评论后会显示在这里，可调整筛选条件或稍后刷新。'" @retry="loadList" @reset="resetFilters" /></table>
      </div>
      <div v-else class="mkt-audit-list" data-testid="community-list">
        <article v-for="item in items" :key="`${item.target_type}-${item.id}`" class="mkt-audit-card" :data-audit-id="item.id" :data-audit-type="item.target_type" :data-testid="`audit-item-${item.target_type}-${item.id}`">
          <div class="mkt-audit-main">
            <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
              <span class="chip chip-gray">{{ item.target_type === 'topic' ? '主题' : '评论' }}</span>
              <b style="font-size:15px"><template v-for="(seg, idx) in highlightSegments(item.title, item.hit_words)" :key="idx"><mark v-if="seg.hit" class="mkt-hit-mark">{{ seg.text }}</mark><template v-else>{{ seg.text }}</template></template></b>
              <span class="chip" :class="marketingStatusChipClass(item.status)">{{ marketingStatusLabel(item.status) }}</span>
              <span v-if="item.hit_words.length" class="chip chip-amber" :data-testid="`audit-hit-${item.id}`">敏感词命中 {{ item.hit_words.length }}</span>
            </div>
            <p class="mkt-audit-content"><template v-for="(seg, idx) in highlightSegments(item.content, item.hit_words)" :key="idx"><mark v-if="seg.hit" class="mkt-hit-mark">{{ seg.text }}</mark><template v-else>{{ seg.text }}</template></template></p>
            <div v-if="item.hit_words.length" class="mkt-hit-line">命中：{{ item.hit_words.join('、') }}</div>
            <div v-if="item.reject_reason" class="mkt-reject-line">拒绝理由：{{ item.reject_reason }}</div>
            <div class="hint">{{ item.author.nickname }} · <span class="num">{{ item.author.user_no }}</span> · <span class="num">{{ formatBeijingDateTime(item.created_at) }}</span> · 图片 {{ item.images.length }} 张<span v-if="item.resubmit_of"> · 重提自 #{{ item.resubmit_of }}</span></div>
          </div>
          <div class="mkt-audit-actions">
            <button type="button" class="btn btn-sm btn-secondary" :data-testid="`audit-detail-btn-${item.id}`" @click="openDetail(item)">查看详情</button>
            <template v-if="session.canMarketingCommunity">
              <button v-if="item.status === 'pending'" type="button" class="btn btn-sm btn-primary" :disabled="Boolean(busyKey)" :data-testid="`audit-approve-${item.id}`" @click="review(item, 'approve')">通过</button>
              <button v-if="item.status === 'pending'" type="button" class="btn btn-sm btn-secondary" :disabled="Boolean(busyKey)" :data-testid="`audit-reject-${item.id}`" @click="openReject(item)">拒绝</button>
              <button v-if="item.status === 'approved'" type="button" class="btn btn-sm btn-secondary" :disabled="Boolean(busyKey)" :data-testid="`audit-hide-${item.id}`" @click="review(item, 'hide')">隐藏</button>
            </template>
          </div>
        </article>
      </div>
      <InventoryPager :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="changePage" />
    </div>

    <div v-if="rejectOpen" class="modal-mask" data-testid="community-reject-modal" @click.self="rejectOpen = false">
      <div v-focus-trap="() => { if (!rejecting) rejectOpen = false; }" class="dialog" role="dialog" aria-modal="true" aria-labelledby="community-reject-title">
        <div class="dialog-head"><div><div id="community-reject-title" class="dialog-title">拒绝内容</div><div class="dialog-sub">{{ rejectTarget?.title }}</div></div><button type="button" class="dialog-close" aria-label="关闭" @click="rejectOpen = false">×</button></div>
        <div class="dialog-body">
          <div class="field"><label for="reject-reason-input">拒绝理由 *</label><textarea id="reject-reason-input" v-model="rejectReason" class="textarea" rows="4" maxlength="200" placeholder="理由将展示给作者，不能为空" data-testid="reject-reason-input"></textarea><div class="field-hint">{{ [...rejectReason].length }} / 200 · 作者修改重提会生成新的待审记录，旧记录保留。</div></div>
          <div v-if="rejectError" class="mkt-error-box" data-testid="reject-error">{{ rejectError }}</div>
        </div>
        <div class="dialog-foot"><button type="button" class="btn btn-secondary" @click="rejectOpen = false">取消</button><button type="button" class="btn btn-primary" :disabled="rejecting" data-testid="reject-submit-btn" @click="submitReject">{{ rejecting ? '提交中…' : '确认拒绝' }}</button></div>
      </div>
    </div>
  </section>
</template>
