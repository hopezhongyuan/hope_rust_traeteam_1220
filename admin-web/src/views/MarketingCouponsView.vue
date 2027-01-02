<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import InventoryPager from '../components/InventoryPager.vue';
import DateTime24Input from '../components/DateTime24Input.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import CouponGrantDialog from '../components/marketing/CouponGrantDialog.vue';
import { marketingApi, type CouponTemplateItem } from '../api/marketing';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { beijingInputToIso, centsToYuanInput, formatBeijingDateTime, isoToBeijingInput, yuanToCents } from '../utils/format';
import { couponValidityText, formatMoney, formatPoints, marketingErrorMessage, marketingStatusChipClass, marketingStatusLabel, nonNegativeYuanToCents, parsePositiveInt } from '../utils/marketing';

const filters = reactive({
  keyword: String(route.query.keyword || ''),
  type: String(route.query.type || ''),
  status: String(route.query.status || ''),
  state: String(route.query.state || ''),
});
const page = ref(Math.max(1, Number(route.query.page) || 1));
const pageSize = ref([10, 20, 50].includes(Number(route.query.page_size)) ? Number(route.query.page_size) : 20);
const items = ref<CouponTemplateItem[]>([]);
const total = ref(0);
const loading = ref(true);
const loadError = ref('');
const busyId = ref(0);
const grantTarget = ref<CouponTemplateItem | null>(null);

const editOpen = ref(false);
const editItem = ref<CouponTemplateItem | null>(null);
const saving = ref(false);
const saveError = ref('');
const form = reactive({
  name: '', kind: 'full_reduction', amountYuan: '', thresholdYuan: '0',
  validType: 'relative', validFrom: '', validTo: '', validDays: '7',
  totalQty: '100', perUserLimit: '1', status: 'enabled',
});

const hasFilters = computed(() => Boolean(filters.keyword.trim() || filters.type || filters.status || filters.state));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});
const pageSummary = computed(() => ({
  active: items.value.filter((i) => i.state === 'active').length,
  issued: items.value.reduce((s, i) => s + i.issued_qty, 0),
  used: items.value.reduce((s, i) => s + i.used_count, 0),
}));

onMounted(() => {
  void loadList();
  if (route.query.open === 'create' && session.canMarketingCoupon) openCreate();
});

async function loadList() {
  loading.value = true;
  loadError.value = '';
  try {
    const res = await marketingApi.coupons({ keyword: filters.keyword.trim(), type: filters.type, status: filters.status, state: filters.state, page: page.value, page_size: pageSize.value });
    items.value = res.items;
    total.value = res.total;
    navigate('/admin/marketing/coupons', { keyword: filters.keyword.trim(), type: filters.type, status: filters.status, state: filters.state, page: page.value, page_size: pageSize.value }, { replace: true });
  } catch (err) {
    loadError.value = marketingErrorMessage(err, '优惠券列表加载失败');
  } finally {
    loading.value = false;
  }
}

function applyFilters() { page.value = 1; void loadList(); }
function resetFilters() { Object.assign(filters, { keyword: '', type: '', status: '', state: '' }); applyFilters(); }
function changePage(p: number, size: number) { page.value = p; pageSize.value = size; void loadList(); }

function openCreate() {
  editItem.value = null;
  Object.assign(form, { name: '', kind: 'full_reduction', amountYuan: '10', thresholdYuan: '100', validType: 'relative', validFrom: '', validTo: '', validDays: '7', totalQty: '100', perUserLimit: '1', status: 'enabled' });
  saveError.value = '';
  editOpen.value = true;
}

function openEdit(item: CouponTemplateItem) {
  editItem.value = item;
  Object.assign(form, {
    name: item.name, kind: item.type, amountYuan: centsToYuanInput(item.amount), thresholdYuan: centsToYuanInput(item.threshold),
    validType: item.valid_type, validFrom: isoToBeijingInput(item.valid_from), validTo: isoToBeijingInput(item.valid_to), validDays: String(item.valid_days || 7),
    totalQty: String(item.total_qty), perUserLimit: String(item.per_user_limit), status: item.status,
  });
  saveError.value = '';
  editOpen.value = true;
}

function onKindChange() {
  if (form.kind === 'no_threshold') form.thresholdYuan = '0';
  else if (nonNegativeYuanToCents(form.thresholdYuan) === 0) form.thresholdYuan = '100';
}

function localValidity(value: string, endOfDay = false): string | null {
  if (!value) return null;
  const withTime = value.length === 10 ? `${value}T${endOfDay ? '23:59' : '00:00'}` : value;
  return beijingInputToIso(withTime);
}

async function save() {
  if (saving.value) return;
  saveError.value = '';
  const amount = yuanToCents(form.amountYuan);
  const threshold = nonNegativeYuanToCents(form.thresholdYuan);
  const totalQty = parsePositiveInt(form.totalQty);
  const limit = parsePositiveInt(form.perUserLimit);
  if (!form.name.trim() || form.name.trim().length > 60) { saveError.value = '券名称必填且不超过 60 字'; return; }
  if (!amount) { saveError.value = '面额须大于 0，最多两位小数（元）'; return; }
  if (threshold === null || (threshold > 0 && form.kind !== 'full_reduction')) {
    if (threshold !== null && threshold > 0) form.kind = 'full_reduction';
    else { saveError.value = '门槛须为不小于 0 的金额（元）'; return; }
  }
  if (!totalQty || !limit || limit > 100 || limit > 1_000_000_000) { saveError.value = '发放上限须为正整数；每人限领须为 1–100 的整数'; return; }
  const body: Record<string, unknown> = {
    name: form.name.trim(), amount, threshold, type: threshold === 0 ? 'no_threshold' : 'full_reduction',
    total_qty: totalQty, per_user_limit: limit, status: form.status,
  };
  if (form.validType === 'fixed') {
    const from = localValidity(form.validFrom, false);
    const to = localValidity(form.validTo, true);
    if (!from || !to || Date.parse(to) <= Date.parse(from)) { saveError.value = '请选择有效的固定起止日期（结束须晚于开始）'; return; }
    body.valid_type = 'fixed';
    body.valid_from = from;
    body.valid_to = to;
    body.valid_days = null;
  } else {
    const days = parsePositiveInt(form.validDays);
    if (!days || days > 365) { saveError.value = '领取后有效天数须为 1–365 的整数'; return; }
    body.valid_type = 'relative';
    body.valid_from = null;
    body.valid_to = null;
    body.valid_days = days;
  }
  saving.value = true;
  try {
    if (editItem.value) await marketingApi.updateCoupon(editItem.value.id, body);
    else await marketingApi.createCoupon(body);
    editOpen.value = false;
    showToast(editItem.value ? '优惠券模板已更新' : '优惠券模板已创建');
    await loadList();
  } catch (err) {
    saveError.value = marketingErrorMessage(err, '保存优惠券失败');
  } finally { saving.value = false; }
}

async function copyCouponId(id: number): Promise<void> {
  const text = String(id);
  try {
    await navigator.clipboard.writeText(text);
    showToast(`已复制模板 ID：#${id}`);
  } catch {
    const ta = document.createElement('textarea');
    ta.value = text;
    document.body.appendChild(ta);
    ta.select();
    document.execCommand('copy');
    ta.remove();
    showToast(`已复制模板 ID：#${id}`);
  }
}

async function toggleStatus(item: CouponTemplateItem) {
  if (busyId.value) return;
  busyId.value = item.id;
  try {
    await marketingApi.setCouponEnabled(item.id, item.status !== 'enabled');
    showToast(item.status === 'enabled' ? '优惠券已停用；已领取的券仍可使用' : '优惠券已启用');
    await loadList();
  } catch (err) {
    loadError.value = marketingErrorMessage(err, '状态变更失败');
  } finally { busyId.value = 0; }
}
</script>

<template>
  <section class="page" data-testid="marketing-coupons-page">
    <Teleport to="#admin-top-actions" defer>
      <button v-if="session.canMarketingCoupon" type="button" class="btn btn-primary" data-testid="coupon-create-btn" @click="openCreate">新建优惠券</button>
    </Teleport>

    <div class="mkt-stat-grid" style="margin-top:16px">
      <div class="card mkt-stat"><div class="mkt-stat-label">当前页进行中模板</div><div class="mkt-stat-value num">{{ pageSummary.active }}</div><div class="hint">基于当前页 {{ items.length }} 条模板 · 当前筛选共 {{ formatPoints(total) }} 个</div></div>
      <div class="card mkt-stat"><div class="mkt-stat-label">当前页已发放</div><div class="mkt-stat-value num">{{ formatPoints(pageSummary.issued) }}</div><div class="hint">基于当前页 {{ items.length }} 条模板</div></div>
      <div class="card mkt-stat"><div class="mkt-stat-label">当前页已核销</div><div class="mkt-stat-value num">{{ formatPoints(pageSummary.used) }}</div><div class="hint">基于当前页 {{ items.length }} 条模板</div></div>
      <div class="card mkt-stat"><div class="mkt-stat-label">当前页核销率</div><div class="mkt-stat-value num">{{ pageSummary.issued ? ((pageSummary.used / pageSummary.issued) * 100).toFixed(1) : '0.0' }}%</div><div class="hint">基于当前页：已核销 / 已发放</div></div>
    </div>

    <div class="card" style="margin-top:16px">
      <div class="card-body mkt-filter-bar">
        <input v-model="filters.keyword" class="input" style="width:220px" placeholder="搜索券名称" data-testid="coupon-keyword-input" @keyup.enter="applyFilters" />
        <select v-model="filters.type" class="select" style="width:130px"><option value="">全部类型</option><option value="full_reduction">满减券</option><option value="no_threshold">无门槛券</option></select>
        <select v-model="filters.state" class="select" style="width:130px" data-testid="coupon-state-filter"><option value="">全部阶段</option><option value="active">进行中</option><option value="upcoming">未开始</option><option value="ended">已结束</option><option value="disabled">已停用</option></select>
        <select v-model="filters.status" class="select" style="width:120px"><option value="">全部启停</option><option value="enabled">启用</option><option value="disabled">停用</option></select>
        <button type="button" class="btn btn-primary" @click="applyFilters">查询</button>
        <button type="button" class="btn btn-secondary" @click="resetFilters">重置</button>
      </div>
      <div v-if="loadError && items.length" class="mkt-warn-box" data-testid="coupon-refresh-error">操作或刷新提示：{{ loadError }} <button class="btn-link" @click="loadList">重试</button></div>
      <div class="tbl-wrap">
        <table class="tbl tbl-wide" style="min-width:1080px" data-testid="coupon-table">
          <thead><tr><th style="width:164px" class="sticky-col sticky-edge">券名称</th><th style="width:92px">模板 ID</th><th style="width:72px">类型</th><th style="width:102px">面额 / 门槛</th><th style="width:162px">有效期</th><th style="width:144px">已发 / 上限（剩余）</th><th style="width:124px">未用 / 已用 / 过期</th><th style="width:80px">状态</th><th style="width:140px" class="th-right sticky-right sticky-right-edge">操作</th></tr></thead>
          <InventoryTableState v-if="tableMode !== 'success'" :mode="tableMode" :columns="9" :message="loadError" :has-filters="hasFilters" empty-text="暂无优惠券模板" @retry="loadList" @reset="resetFilters" />
          <tbody v-else>
            <tr v-for="item in items" :key="item.id" :data-coupon-id="item.id" :data-testid="`coupon-row-${item.id}`">
              <td class="sticky-col sticky-edge"><b class="cell-ellipsis" :title="item.name">{{ item.name }}</b><div class="hint">每人限领 {{ item.per_user_limit }} 张</div></td>
              <td><div style="display:flex;align-items:center;gap:8px"><span class="num" :data-testid="`coupon-id-${item.id}`">#{{ item.id }}</span><button type="button" class="btn-link" :data-testid="`coupon-copy-id-${item.id}`" @click="copyCouponId(item.id)">复制</button></div></td>
              <td>{{ item.type === 'no_threshold' || item.threshold === 0 ? '无门槛' : '满减券' }}</td>
              <td><span class="num">{{ formatMoney(item.amount) }}</span><div class="hint num">门槛 {{ formatMoney(item.threshold) }}</div></td>
              <td><div class="num cell-ellipsis" style="font-size:12px" :title="couponValidityText(item, formatBeijingDateTime)">{{ couponValidityText(item, formatBeijingDateTime) }}</div></td>
              <td class="num">{{ formatPoints(item.issued_qty) }} / {{ formatPoints(item.total_qty) }}（{{ formatPoints(item.remaining_qty) }}）</td>
              <td class="num">{{ item.unused_count }} / {{ item.used_count }} / {{ item.expired_count }}</td>
              <td><span class="chip" :class="item.status === 'disabled' ? 'chip-gray' : marketingStatusChipClass(item.state)">{{ item.status === 'disabled' ? '已停用' : marketingStatusLabel(item.state) }}</span></td>
              <td class="td-right sticky-right sticky-right-edge">
                <div style="display:flex;gap:8px;justify-content:flex-end">
                  <button v-if="session.canMarketingCoupon" type="button" class="btn-link" :data-testid="`coupon-grant-btn-${item.id}`" @click="grantTarget = item">发放</button>
                  <button type="button" class="btn-link" :data-testid="`coupon-batches-${item.id}`" @click="navigate('/admin/marketing/coupon-grants', { template_id: String(item.id), tab: 'batches' })">发放批次</button>
                  <button v-if="session.canMarketingCoupon" type="button" class="btn-link" :data-testid="`coupon-edit-${item.id}`" @click="openEdit(item)">编辑</button>
                  <button v-if="session.canMarketingCoupon" type="button" class="btn-link" :disabled="busyId === item.id" :data-testid="`coupon-toggle-${item.id}`" @click="toggleStatus(item)">{{ item.status === 'enabled' ? '停用' : '启用' }}</button>
                  <span v-if="!session.canMarketingCoupon" class="hint">只读</span>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <InventoryPager :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="changePage" />
    </div>

    <CouponGrantDialog :open="Boolean(grantTarget)" :coupon="grantTarget" @close="grantTarget = null" @granted="loadList" />

    <div v-if="editOpen" class="modal-mask" data-testid="coupon-modal" @click.self="editOpen = false">
      <div v-focus-trap="() => { if (!saving) editOpen = false; }" class="dialog" style="width:620px" role="dialog" aria-modal="true" aria-labelledby="coupon-dialog-title">
        <div class="dialog-head"><div><div id="coupon-dialog-title" class="dialog-title">{{ editItem ? '编辑优惠券' : '新建优惠券' }}</div><div class="dialog-sub">门槛为 0 自动归为无门槛券；高于 0 归为满减券。</div></div><button type="button" class="dialog-close" aria-label="关闭" @click="editOpen = false">×</button></div>
        <div class="dialog-body">
          <div class="field">
            <label>模板编号</label>
            <div style="display:flex;align-items:center;gap:8px" data-testid="coupon-edit-id-row">
              <span class="num" data-testid="coupon-edit-id">{{ editItem ? `#${editItem.id}` : '保存后自动生成' }}</span>
              <button v-if="editItem" type="button" class="btn-link" data-testid="coupon-edit-copy-id" @click="copyCouponId(editItem.id)">复制</button>
            </div>
          </div>
          <div class="field"><label>券名称 *</label><input v-model="form.name" class="input" maxlength="60" data-testid="coupon-name-input" /></div>
          <div style="display:grid;grid-template-columns:1fr 1fr 1fr;gap:12px">
            <div class="field"><label>类型</label><select v-model="form.kind" class="select" data-testid="coupon-type-select" @change="onKindChange"><option value="full_reduction">满减券</option><option value="no_threshold">无门槛券</option></select></div>
            <div class="field"><label>面额（元）*</label><input v-model="form.amountYuan" class="input num" data-testid="coupon-amount-input" /></div>
            <div class="field"><label>门槛（元）</label><input v-model="form.thresholdYuan" class="input num" data-testid="coupon-threshold-input" /></div>
          </div>
          <div class="field">
            <label>有效期类型</label>
            <div class="mkt-radio-row"><label><input v-model="form.validType" type="radio" value="relative" />领取后 N 天</label><label><input v-model="form.validType" type="radio" value="fixed" />固定日期</label></div>
          </div>
          <div v-if="form.validType === 'relative'" class="field"><label>领取后有效天数（1–365）*</label><input v-model="form.validDays" class="input num" data-testid="coupon-days-input" /></div>
          <div v-else style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
            <div class="field"><label>开始时间（北京时间，24 小时制）*</label><DateTime24Input v-model="form.validFrom" data-testid="coupon-from-input" /><div class="field-hint">格式 YYYY-MM-DD HH:mm</div></div>
            <div class="field"><label>结束时间（北京时间，24 小时制）*</label><DateTime24Input v-model="form.validTo" data-testid="coupon-to-input" /><div class="field-hint">格式 YYYY-MM-DD HH:mm</div></div>
          </div>
          <div style="display:grid;grid-template-columns:1fr 1fr 1fr;gap:12px">
            <div class="field"><label>发放上限 *</label><input v-model="form.totalQty" class="input num" data-testid="coupon-total-input" /></div>
            <div class="field"><label>每人限领（1–100）</label><input v-model="form.perUserLimit" class="input num" data-testid="coupon-limit-input" /></div>
            <div class="field"><label>模板状态</label><select v-model="form.status" class="select"><option value="enabled">启用</option><option value="disabled">停用</option></select></div>
          </div>
          <div v-if="editItem" class="field-hint">已发放 {{ editItem.issued_qty }} 张，发放总量不可低于已发数量。</div>
          <div v-if="saveError" class="mkt-error-box" data-testid="coupon-save-error">{{ saveError }}</div>
        </div>
        <div class="dialog-foot"><button type="button" class="btn btn-secondary" @click="editOpen = false">取消</button><button type="button" class="btn btn-primary" :disabled="saving" data-testid="coupon-save-btn" @click="save">{{ saving ? '保存中…' : editItem ? '保存修改' : '创建' }}</button></div>
      </div>
    </div>
  </section>
</template>
