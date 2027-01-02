<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import CouponGrantDialog from '../components/marketing/CouponGrantDialog.vue';
import CouponTagGrantBatchDetailDialog from '../components/marketing/CouponTagGrantBatchDetailDialog.vue';
import { marketingApi, type AdminCouponGrantItem, type CouponTagGrantBatchView, type CouponTemplateItem } from '../api/marketing';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { formatBeijingDateTime } from '../utils/format';
import { channelLabel, marketingErrorMessage, marketingStatusChipClass, marketingStatusLabel, operatorLabel, parsePositiveInt } from '../utils/marketing';
import {
  canRetryTagGrantBatch,
  runTagGrantRetry,
  tagGrantBatchStatusChip,
  tagGrantBatchStatusLabel,
  tagGrantBatchSummary,
  tagGrantErrorMessage,
  tagGrantProgressText,
} from '../utils/couponTagGrant';

const filters = reactive({
  templateId: String(route.query.template_id || ''),
  userId: String(route.query.user_id || ''),
  channel: String(route.query.channel || ''),
});
const page = ref(Math.max(1, Number(route.query.page) || 1));
const pageSize = ref([10, 20, 50].includes(Number(route.query.page_size)) ? Number(route.query.page_size) : 20);
const items = ref<AdminCouponGrantItem[]>([]);
const total = ref(0);
const loading = ref(true);
const loadError = ref('');
const templates = ref<CouponTemplateItem[]>([]);
const grantModalOpen = ref(false);
const pickerTemplateId = ref('');
const grantTemplateId = ref('');

function confirmGrantTemplate() {
  if (!pickerTemplateId.value) return;
  grantTemplateId.value = pickerTemplateId.value;
  grantModalOpen.value = false;
}

const hasFilters = computed(() => Boolean(filters.templateId || filters.userId || filters.channel));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});
const selectedGrantTemplate = computed(() => templates.value.find((t) => String(t.id) === grantTemplateId.value) || null);

const activeTab = ref<'records' | 'batches'>(route.query.tab === 'batches' ? 'batches' : 'records');
const batchFilters = reactive({
  templateId: String(route.query.template_id || ''),
  status: '',
});
const batchPage = ref(1);
const batchPageSize = ref(20);
const batches = ref<CouponTagGrantBatchView[]>([]);
const batchTotal = ref(0);
const batchLoading = ref(false);
const batchError = ref('');
const batchRetryingId = ref(0);
const detailOpen = ref(false);
const detailTemplateId = ref<number | null>(null);
const detailBatchId = ref<number | null>(null);

onMounted(() => {
  void loadList();
  void loadTemplates();
  if (activeTab.value === 'batches') {
    if (batchFilters.templateId.trim()) void loadBatches();
    const batchId = parsePositiveInt(String(route.query.batch_id || ''));
    const templateId = parsePositiveInt(batchFilters.templateId);
    if (batchId && templateId) {
      detailTemplateId.value = templateId;
      detailBatchId.value = batchId;
      detailOpen.value = true;
    }
  }
});

watch(
  () => [route.query.tab, route.query.template_id, route.query.batch_id] as const,
  ([tab, templateIdRaw, batchIdRaw]) => {
    if (tab !== 'batches') return;
    activeTab.value = 'batches';
    if (templateIdRaw) batchFilters.templateId = String(templateIdRaw);
    const tid = parsePositiveInt(String(templateIdRaw || ''));
    const bid = parsePositiveInt(String(batchIdRaw || ''));
    if (tid && bid) {
      detailTemplateId.value = tid;
      detailBatchId.value = bid;
      detailOpen.value = true;
    }
  },
);

function switchTab(tab: 'records' | 'batches') {
  activeTab.value = tab;
  navigate('/admin/marketing/coupon-grants', {
    template_id: tab === 'batches' ? batchFilters.templateId.trim() : filters.templateId.trim(),
    user_id: tab === 'records' ? filters.userId.trim() : undefined,
    channel: tab === 'records' ? filters.channel : undefined,
    tab: tab === 'batches' ? 'batches' : undefined,
    page: tab === 'records' ? page.value : batchPage.value,
    page_size: tab === 'records' ? pageSize.value : batchPageSize.value,
  }, { replace: true });
  if (tab === 'batches' && batchFilters.templateId.trim()) void loadBatches();
}

async function loadBatches() {
  batchError.value = '';
  const tid = batchFilters.templateId.trim() ? parsePositiveInt(batchFilters.templateId) : null;
  if (batchFilters.templateId.trim() && !tid) {
    batchError.value = '券模板 ID 须为正整数';
    batches.value = [];
    batchTotal.value = 0;
    return;
  }
  if (!tid) {
    batches.value = [];
    batchTotal.value = 0;
    return;
  }
  batchLoading.value = true;
  try {
    const res = await marketingApi.tagGrantBatches(tid, {
      status: batchFilters.status || undefined,
      page: batchPage.value,
      page_size: batchPageSize.value,
    });
    batches.value = res.items;
    batchTotal.value = res.total;
  } catch (err) {
    batchError.value = tagGrantErrorMessage(err, '发券批次列表加载失败，请稍后重试。');
  } finally {
    batchLoading.value = false;
  }
}

function applyBatchFilters() { batchPage.value = 1; void loadBatches(); }
function resetBatchFilters() { Object.assign(batchFilters, { templateId: '', status: '' }); applyBatchFilters(); }
function changeBatchPage(p: number, size: number) { batchPage.value = p; batchPageSize.value = size; void loadBatches(); }

function openBatchDetail(batch: CouponTagGrantBatchView) {
  detailTemplateId.value = batch.template_id;
  detailBatchId.value = batch.id;
  detailOpen.value = true;
}

function closeBatchDetail() {
  detailOpen.value = false;
}

function onBatchChanged() {
  if (batchFilters.templateId.trim()) void loadBatches();
  void loadList();
}

async function retryBatchFromList(batch: CouponTagGrantBatchView) {
  if (batchRetryingId.value) return;
  batchRetryingId.value = batch.id;
  batchError.value = '';
  try {
    const result = await runTagGrantRetry(
      {
        getBatch: (tid, bid) => marketingApi.tagGrantBatch(tid, bid),
        retryBatch: (tid, bid) => marketingApi.retryTagGrantBatch(tid, bid),
      },
      { templateId: batch.template_id, batchId: batch.id },
      { pollIntervalMs: 1500 },
    );
    const idx = batches.value.findIndex((b) => b.id === batch.id);
    if (idx >= 0) batches.value.splice(idx, 1, result);
    onBatchChanged();
  } catch (err) {
    batchError.value = tagGrantErrorMessage(err, '重试失败，请稍后重试。');
  } finally {
    batchRetryingId.value = 0;
  }
}

async function loadTemplates() {
  try { templates.value = (await marketingApi.coupons({ page: 1, page_size: 100 })).items; } catch { templates.value = []; }
}

async function loadList() {
  loading.value = true;
  loadError.value = '';
  try {
    const tid = filters.templateId.trim() ? parsePositiveInt(filters.templateId) : undefined;
    const uid = filters.userId.trim() ? parsePositiveInt(filters.userId) : undefined;
    if (filters.templateId.trim() && !tid) { loadError.value = '券模板 ID 须为正整数'; loading.value = false; return; }
    if (filters.userId.trim() && !uid) { loadError.value = '用户 ID 须为正整数'; loading.value = false; return; }
    const res = await marketingApi.couponGrants({ template_id: tid, user_id: uid, channel: filters.channel, page: page.value, page_size: pageSize.value });
    items.value = res.items;
    total.value = res.total;
    navigate('/admin/marketing/coupon-grants', { template_id: filters.templateId.trim(), user_id: filters.userId.trim(), channel: filters.channel, page: page.value, page_size: pageSize.value }, { replace: true });
  } catch (err) {
    loadError.value = marketingErrorMessage(err, '发放与领取记录加载失败');
  } finally {
    loading.value = false;
  }
}

function applyFilters() { page.value = 1; void loadList(); }
function resetFilters() { Object.assign(filters, { templateId: '', userId: '', channel: '' }); applyFilters(); }
function changePage(p: number, size: number) { page.value = p; pageSize.value = size; void loadList(); }
</script>

<template>
  <section class="page" data-testid="marketing-coupon-grants-page">
    <Teleport to="#admin-top-actions" defer>
      <button v-if="session.canMarketingCoupon" type="button" class="btn btn-primary" data-testid="grants-open-grant-btn" @click="pickerTemplateId = ''; grantModalOpen = true">定向发放</button>
    </Teleport>

    <div class="card" style="margin-top:16px">
      <div class="card-body" style="display:flex;gap:8px;align-items:center">
        <button type="button" class="btn" :class="activeTab === 'records' ? 'btn-primary' : 'btn-secondary'" data-testid="grants-tab-records" @click="switchTab('records')">发放与领取记录</button>
        <button type="button" class="btn" :class="activeTab === 'batches' ? 'btn-primary' : 'btn-secondary'" data-testid="grants-tab-batches" @click="switchTab('batches')">按标签发券批次</button>
      </div>
    </div>

    <div v-if="activeTab === 'records'" class="card" style="margin-top:16px">
      <div class="card-body mkt-filter-bar">
        <select v-model="filters.templateId" class="select" style="width:230px" data-testid="grant-template-filter"><option value="">全部券模板</option><option v-for="t in templates" :key="t.id" :value="String(t.id)">{{ t.name }}</option></select>
        <input v-model="filters.userId" class="input num" style="width:150px" placeholder="用户 ID" @keyup.enter="applyFilters" />
        <select v-model="filters.channel" class="select" style="width:150px" data-testid="grant-channel-filter"><option value="">全部渠道</option><option value="claim">领券中心</option><option value="grant">定向发放</option><option value="exchange">积分兑换</option></select>
        <button type="button" class="btn btn-primary" @click="applyFilters">查询</button>
        <button type="button" class="btn btn-secondary" @click="resetFilters">重置</button>
      </div>
      <div v-if="loadError && items.length" class="mkt-warn-box">刷新失败：{{ loadError }} <button class="btn-link" @click="loadList">重试</button></div>
      <div class="tbl-wrap">
        <table class="tbl tbl-wide" style="min-width:996px" data-testid="coupon-grants-table">
          <thead><tr><th style="width:132px" class="sticky-col sticky-edge">用户</th><th style="width:136px">券</th><th style="width:96px">渠道</th><th style="width:96px">操作人</th><th style="width:86px">券状态</th><th style="width:170px">有效期</th><th style="width:120px">领取 / 发放时间</th><th style="width:160px">使用订单</th></tr></thead>
          <InventoryTableState v-if="tableMode !== 'success'" :mode="tableMode" :columns="8" :message="loadError" :has-filters="hasFilters" empty-text="暂无发放或领取记录" empty-desc="发放优惠券或用户领取后，记录会显示在这里。" @retry="loadList" @reset="resetFilters" />
          <tbody v-else>
            <tr v-for="item in items" :key="item.id" :data-grant-id="item.id">
              <td class="sticky-col sticky-edge"><div class="cell-ellipsis" :title="item.nickname || '—'">{{ item.nickname || '—' }}</div><div class="hint num">{{ item.user_no }}</div></td>
              <td><b class="cell-ellipsis" :title="item.template_name">{{ item.template_name }}</b><div class="hint num">实例 #{{ item.instance_id }}</div></td>
              <td><span class="chip chip-blue">{{ channelLabel(item.channel) }}</span></td>
              <td><div class="cell-ellipsis" :title="operatorLabel(item.operator)">{{ operatorLabel(item.operator) }}</div></td>
              <td><span class="chip" :class="marketingStatusChipClass(item.status)">{{ marketingStatusLabel(item.status) }}</span></td>
              <td class="num" style="font-size:12px">{{ formatBeijingDateTime(item.valid_from) }}<br />至 {{ formatBeijingDateTime(item.valid_to) }}</td>
              <td class="num muted">{{ formatBeijingDateTime(item.created_at) }}</td>
              <td class="num"><div class="cell-ellipsis" :title="item.used_order_no || '—'">{{ item.used_order_no || '—' }}</div></td>
            </tr>
          </tbody>
        </table>
      </div>
      <InventoryPager :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="changePage" />
    </div>

    <div v-else class="card" style="margin-top:16px" data-testid="tag-batch-list-card">
      <div class="card-body mkt-filter-bar">
        <select v-model="batchFilters.templateId" class="select" style="width:230px" data-testid="tag-batch-template-filter">
          <option value="">全部券模板</option>
          <option v-for="t in templates" :key="t.id" :value="String(t.id)">{{ t.name }}</option>
        </select>
        <select v-model="batchFilters.status" class="select" style="width:150px" data-testid="tag-batch-status-filter">
          <option value="">全部状态</option>
          <option value="pending">待执行</option>
          <option value="running">执行中</option>
          <option value="succeeded">发放成功</option>
          <option value="partial_failed">部分失败</option>
          <option value="blocked">整批拦截</option>
        </select>
        <button type="button" class="btn btn-primary" data-testid="tag-batch-search-btn" @click="applyBatchFilters">查询</button>
        <button type="button" class="btn btn-secondary" @click="resetBatchFilters">重置</button>
      </div>
      <div v-if="!batchFilters.templateId.trim()" class="hint" style="padding:0 16px 12px" data-testid="tag-batch-pick-template-hint">请先选择券模板，查询该模板的按标签发券批次。</div>
      <div v-if="batchError" class="mkt-error-box" style="margin:0 16px 12px" data-testid="tag-batch-list-error">
        {{ batchError }} <button type="button" class="btn-link" @click="loadBatches">重试</button>
      </div>
      <div class="tbl-wrap">
        <table class="tbl tbl-wide" style="min-width:1080px" data-testid="tag-batch-table">
          <thead>
            <tr>
              <th style="width:86px">批次号</th>
              <th style="width:170px">券模板</th>
              <th style="width:140px">用户标签</th>
              <th style="width:96px">状态</th>
              <th style="width:270px">进度</th>
              <th style="width:96px">创建人</th>
              <th style="width:150px">创建时间</th>
              <th style="width:150px" class="th-right">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-if="batchLoading && !batches.length"><td colspan="8" class="hint">正在加载批次…</td></tr>
            <tr v-else-if="!batches.length"><td colspan="8" class="hint">暂无按标签发券批次。</td></tr>
            <tr v-for="b in batches" v-else :key="b.id" :data-testid="`tag-batch-row-${b.id}`">
              <td class="num">#{{ b.id }}</td>
              <td><div class="cell-ellipsis" :title="b.template_name">{{ b.template_name }}</div></td>
              <td><div class="cell-ellipsis" :title="b.tag_name">{{ b.tag_name }}</div></td>
              <td><span class="chip" :class="tagGrantBatchStatusChip(b.status)">{{ tagGrantBatchStatusLabel(b.status) }}</span></td>
              <td>
                <div class="cell-ellipsis" :title="tagGrantBatchSummary(b)">{{ tagGrantBatchSummary(b) }}</div>
                <div class="hint num">{{ tagGrantProgressText(b) }}</div>
              </td>
              <td>{{ b.created_by_name || '—' }}</td>
              <td class="num muted">{{ formatBeijingDateTime(b.created_at) }}</td>
              <td class="td-right">
                <div style="display:flex;gap:8px;justify-content:flex-end">
                  <button type="button" class="btn-link" :data-testid="`tag-batch-detail-btn-${b.id}`" @click="openBatchDetail(b)">查看明细</button>
                  <button
                    v-if="canRetryTagGrantBatch(b) && session.canMarketingCoupon"
                    type="button"
                    class="btn-link"
                    :disabled="batchRetryingId === b.id"
                    :data-testid="`tag-batch-retry-${b.id}`"
                    @click="retryBatchFromList(b)"
                  >
                    {{ batchRetryingId === b.id ? '重试中…' : '重试' }}
                  </button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <InventoryPager :total="batchTotal" :page="batchPage" :page-size="batchPageSize" :loading="batchLoading" @change="changeBatchPage" />
    </div>

    <div v-if="grantModalOpen" class="modal-mask" @click.self="grantModalOpen = false">
      <div v-focus-trap="() => (grantModalOpen = false)" class="dialog" style="z-index:1;width:680px" role="dialog" aria-modal="true" aria-labelledby="grant-pick-title">
        <div class="dialog-head"><div><div id="grant-pick-title" class="dialog-title">选择要发放的券模板</div><div class="dialog-sub">确认模板后填写发放对象</div></div><button type="button" class="dialog-close" aria-label="关闭" @click="grantModalOpen = false">×</button></div>
        <div class="dialog-body">
          <div class="field"><label>券模板 *</label><select v-model="pickerTemplateId" class="select" data-testid="grant-select-template"><option value="">请选择</option><option v-for="t in templates.filter((x) => x.status === 'enabled')" :key="t.id" :value="String(t.id)">{{ t.name }}（剩 {{ t.remaining_qty }}）</option></select></div>
        </div>
        <div class="dialog-foot"><button type="button" class="btn btn-secondary" @click="grantModalOpen = false">取消</button><button type="button" class="btn btn-primary" :disabled="!pickerTemplateId" data-testid="grant-next-btn" @click="confirmGrantTemplate">下一步</button></div>
      </div>
    </div>
    <CouponGrantDialog v-if="grantTemplateId && !grantModalOpen" :open="Boolean(grantTemplateId)" :coupon="selectedGrantTemplate" @close="grantTemplateId = ''" @granted="loadList" />

    <CouponTagGrantBatchDetailDialog
      :open="detailOpen"
      :template-id="detailTemplateId"
      :batch-id="detailBatchId"
      @close="closeBatchDetail"
      @changed="onBatchChanged"
    />
  </section>
</template>
