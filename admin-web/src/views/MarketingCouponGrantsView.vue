<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import CouponGrantDialog from '../components/marketing/CouponGrantDialog.vue';
import { marketingApi, type AdminCouponGrantItem, type CouponTemplateItem } from '../api/marketing';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { formatBeijingDateTime } from '../utils/format';
import { channelLabel, marketingErrorMessage, marketingStatusChipClass, marketingStatusLabel, operatorLabel, parsePositiveInt } from '../utils/marketing';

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

onMounted(() => {
  void loadList();
  void loadTemplates();
});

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
  </section>
</template>
