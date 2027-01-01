<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import InventoryPager from '../components/InventoryPager.vue';
import DateTime24Input from '../components/DateTime24Input.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import AssetPickerDialog from '../components/assets/AssetPickerDialog.vue';
import { marketingApi, type AdItem } from '../api/marketing';
import type { PickerSelected } from '../api/types';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { beijingInputToIso, formatBeijingDateTime, isoToBeijingInput } from '../utils/format';
import { marketingErrorMessage, marketingStatusChipClass, marketingStatusLabel, parseNonNegativeInt, validateJumpTarget } from '../utils/marketing';
import { copyText } from '../utils/clipboard';

const filters = reactive({ keyword: String(route.query.keyword || ''), status: String(route.query.status || '') });
const page = ref(Math.max(1, Number(route.query.page) || 1));
const pageSize = ref([10, 20, 50].includes(Number(route.query.page_size)) ? Number(route.query.page_size) : 20);
const items = ref<AdItem[]>([]);
const total = ref(0);
const loading = ref(true);
const loadError = ref('');
const busyId = ref(0);

const editOpen = ref(false);
const editItem = ref<AdItem | null>(null);
const saving = ref(false);
const saveError = ref('');
const pickerOpen = ref(false);
const previewImageUrl = ref('');
const form = reactive({
  title: '', assetId: '', jumpType: 'product', jumpTarget: '',
  startAt: '', endAt: '', priority: '0', status: 'enabled',
});

const hasFilters = computed(() => Boolean(filters.keyword.trim() || filters.status));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});
const jumpTypeLabel: Record<string, string> = { product: '商品', category: '分类', page: '微页面' };
const jumpTargetGuide = computed(() => {
  if (form.jumpType === 'product') return '获取方式：进入「商品管理」列表，点击对应商品右侧的「复制编号」，粘贴到此处。';
  if (form.jumpType === 'category') return '获取方式：进入「分类管理」列表，点击对应分类的「复制编号」，粘贴到此处。';
  return '首页填写 home；微页面请进入「店铺装修」的微页面列表，点击「复制编号」后粘贴到此处。';
});

async function copyJumpTarget(): Promise<void> {
  const value = form.jumpTarget.trim();
  if (!value) {
    showToast('请先填写或选择跳转目标编号');
    return;
  }
  const ok = await copyText(value);
  showToast(ok ? `已复制目标编号：${value}` : '复制失败，请手动复制');
}

function goJumpTargetList(): void {
  if (form.jumpType === 'product') navigate('/admin/product');
  else if (form.jumpType === 'category') navigate('/admin/category');
  else navigate('/admin/decoration');
}

onMounted(async () => {
  await loadList();
  if (route.query.editId) {
    const found = items.value.find((i) => i.id === Number(route.query.editId));
    if (found) openEdit(found);
  }
});

async function loadList() {
  loading.value = true;
  loadError.value = '';
  try {
    const res = await marketingApi.ads({ keyword: filters.keyword.trim(), status: filters.status, page: page.value, page_size: pageSize.value });
    items.value = res.items;
    total.value = res.total;
    navigate('/admin/marketing/ads', { keyword: filters.keyword.trim(), status: filters.status, page: page.value, page_size: pageSize.value }, { replace: true });
  } catch (err) {
    loadError.value = marketingErrorMessage(err, '广告列表加载失败');
  } finally {
    loading.value = false;
  }
}

function applyFilters() { page.value = 1; void loadList(); }
function resetFilters() { Object.assign(filters, { keyword: '', status: '' }); applyFilters(); }
function changePage(p: number, size: number) { page.value = p; pageSize.value = size; void loadList(); }

function openCreate() {
  editItem.value = null;
  Object.assign(form, { title: '', assetId: '', jumpType: 'product', jumpTarget: '', startAt: '', endAt: '', priority: '0', status: 'enabled' });
  previewImageUrl.value = '';
  saveError.value = '';
  editOpen.value = true;
}

function openEdit(item: AdItem) {
  editItem.value = item;
  Object.assign(form, {
    title: item.title, assetId: String(item.asset_id), jumpType: item.jump_type, jumpTarget: item.jump_target,
    startAt: isoToBeijingInput(item.start_at), endAt: isoToBeijingInput(item.end_at), priority: String(item.priority), status: item.status,
  });
  previewImageUrl.value = item.image_url;
  saveError.value = '';
  editOpen.value = true;
}

function onPicked(picked: PickerSelected[]) {
  const first = picked[0];
  if (first) {
    form.assetId = String(first.asset_id);
    previewImageUrl.value = first.url;
  }
  pickerOpen.value = false;
}

async function save() {
  if (saving.value) return;
  saveError.value = '';
  const assetId = parseNonNegativeInt(form.assetId);
  const priority = Number(form.priority);
  const jumpError = validateJumpTarget(form.jumpType, form.jumpTarget);
  if (!form.title.trim() || form.title.trim().length > 60) { saveError.value = '广告名称必填且不超过 60 字'; return; }
  if (!assetId) { saveError.value = '请选择广告图片'; return; }
  if (jumpError) { saveError.value = jumpError; return; }
  if (!Number.isInteger(priority) || Math.abs(priority) > 1_000_000) { saveError.value = '优先级须为 -1000000 至 1000000 的整数'; return; }
  const startIso = form.startAt ? beijingInputToIso(form.startAt) : undefined;
  const endIso = form.endAt ? beijingInputToIso(form.endAt) : undefined;
  if (form.startAt && !startIso || form.endAt && !endIso) { saveError.value = '展示起止时间格式无效'; return; }
  if (startIso && endIso && Date.parse(endIso) <= Date.parse(startIso)) { saveError.value = '展示结束时间必须晚于开始时间'; return; }
  saving.value = true;
  try {
    const payload: Record<string, unknown> = {
      title: form.title.trim(), asset_id: assetId, jump_type: form.jumpType, jump_target: form.jumpTarget.trim(),
      priority, status: form.status,
    };
    // 后端 PATCH 省略 start_at/end_at 时保留原值且不支持显式清空；仅在用户填写时传值。
    if (startIso) payload.start_at = startIso;
    if (endIso) payload.end_at = endIso;
    if (editItem.value) await marketingApi.updateAd(editItem.value.id, payload);
    else await marketingApi.createAd({ ...payload, start_at: startIso ?? null, end_at: endIso ?? null } as Parameters<typeof marketingApi.createAd>[0]);
    editOpen.value = false;
    showToast(editItem.value ? '弹窗广告已保存' : '弹窗广告已创建');
    await loadList();
  } catch (err) {
    saveError.value = marketingErrorMessage(err, '保存广告失败');
  } finally { saving.value = false; }
}

async function toggleStatus(item: AdItem) {
  if (busyId.value) return;
  busyId.value = item.id;
  try {
    await marketingApi.setAdEnabled(item.id, item.status !== 'enabled');
    showToast(item.status === 'enabled' ? '广告已停用，立即不再展示' : '广告已启用');
    await loadList();
  } catch (err) {
    loadError.value = marketingErrorMessage(err, '广告启停失败');
  } finally { busyId.value = 0; }
}
</script>

<template>
  <section class="page" data-testid="marketing-ads-page">
    <Teleport to="#admin-top-actions" defer>
      <button v-if="session.canMarketingConfig" type="button" class="btn btn-primary" data-testid="ad-create-btn" @click="openCreate">新建弹窗</button>
    </Teleport>

    <div class="card" style="margin-top:16px">
      <div class="card-body mkt-filter-bar">
        <input v-model="filters.keyword" class="input" style="width:240px" placeholder="搜索广告名称" data-testid="ad-keyword-input" @keyup.enter="applyFilters" />
        <select v-model="filters.status" class="select" style="width:140px"><option value="">全部状态</option><option value="enabled">启用</option><option value="disabled">停用</option></select>
        <button type="button" class="btn btn-primary" @click="applyFilters">查询</button>
        <button type="button" class="btn btn-secondary" @click="resetFilters">重置</button>
      </div>
      <div v-if="loadError && items.length" class="mkt-warn-box">刷新或操作提示：{{ loadError }} <button class="btn-link" @click="loadList">重试</button></div>
      <div class="tbl-wrap">
        <table class="tbl tbl-wide" style="min-width:984px" data-testid="ad-table">
          <thead><tr><th style="width:230px" class="sticky-col sticky-edge">图片 / 名称</th><th style="width:180px">跳转</th><th style="width:170px">展示时段（北京时间）</th><th style="width:82px">优先级</th><th style="width:100px">频次</th><th style="width:90px">状态</th><th style="width:132px" class="th-right">操作</th></tr></thead>
          <InventoryTableState v-if="tableMode !== 'success'" :mode="tableMode" :columns="7" :message="loadError" :has-filters="hasFilters" empty-text="暂无弹窗广告" empty-desc="点击右上角“新建弹窗”添加首条广告；停用或已到期的广告可切换筛选查看。" @retry="loadList" @reset="resetFilters" />
          <tbody v-else>
            <tr v-for="item in items" :key="item.id" :data-ad-id="item.id" :data-testid="`ad-row-${item.id}`">
              <td class="sticky-col sticky-edge"><div style="display:flex;align-items:center;gap:10px;min-width:0"><img v-if="item.image_url" :src="item.image_url" alt="" style="width:44px;height:44px;border-radius:10px;object-fit:cover;background:#f5f5f7;flex:0 0 auto" /><div style="min-width:0"><b class="cell-ellipsis" :title="item.title">{{ item.title }}</b><div class="hint num">素材编号 {{ item.asset_id }}</div></div></div></td>
              <td><div class="cell-ellipsis" :title="`${jumpTypeLabel[item.jump_type] || item.jump_type} · ${item.jump_target}`">{{ jumpTypeLabel[item.jump_type] || item.jump_type }} · <span class="num">{{ item.jump_target }}</span></div></td>
              <td class="num" style="font-size:12px">{{ item.start_at ? formatBeijingDateTime(item.start_at) : '不限开始' }}<br />至 {{ item.end_at ? formatBeijingDateTime(item.end_at) : '不限结束' }}</td>
              <td class="num"><b>{{ item.priority }}</b></td>
              <td>1 次 / 天</td>
              <td><span class="chip" :class="marketingStatusChipClass(item.status)">{{ marketingStatusLabel(item.status) }}</span></td>
              <td class="td-right"><div style="display:flex;gap:10px;justify-content:flex-end"><button v-if="session.canMarketingConfig" type="button" class="btn-link" :data-testid="`ad-edit-${item.id}`" @click="openEdit(item)">编辑</button><button v-if="session.canMarketingConfig" type="button" class="btn-link" :disabled="busyId === item.id" :data-testid="`ad-toggle-${item.id}`" @click="toggleStatus(item)">{{ item.status === 'enabled' ? '停用' : '启用' }}</button><span v-if="!session.canMarketingConfig" class="hint">只读</span></div></td>
            </tr>
          </tbody>
        </table>
      </div>
      <InventoryPager :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="changePage" />
    </div>

    <div class="mkt-note-bar">目标商品下架、分类停用或微页面未发布时，该广告会自动跳过并展示下一条。</div>

    <AssetPickerDialog :open="pickerOpen" mode="single" :limit="1" :selected-ids="form.assetId ? [Number(form.assetId)] : []" title="选择弹窗广告图片" caller-label="弹窗广告" @close="pickerOpen = false" @confirm="onPicked" />

    <div v-if="editOpen" class="modal-mask" data-testid="ad-modal" @click.self="editOpen = false">
      <div v-focus-trap="() => { if (!saving) editOpen = false; }" class="dialog" style="width:640px" role="dialog" aria-modal="true" aria-labelledby="ad-dialog-title">
        <div class="dialog-head"><div><div id="ad-dialog-title" class="dialog-title">{{ editItem ? '编辑弹窗广告' : '新建弹窗广告' }}</div><div class="dialog-sub">建议使用 1:1 正方形图片，大小不超过 5MB</div></div><button type="button" class="dialog-close" aria-label="关闭" @click="editOpen = false">×</button></div>
        <div class="dialog-body">
          <div class="field"><label>名称 *</label><input v-model="form.title" class="input" maxlength="60" data-testid="ad-title-input" /></div>
          <div class="field">
            <label>广告图片 *</label>
            <div style="display:flex;align-items:center;gap:14px">
              <img v-if="previewImageUrl" :src="previewImageUrl" alt="广告预览" style="width:76px;height:76px;border-radius:14px;object-fit:cover;background:#f5f5f7" />
              <div style="flex:1">
                <div style="display:flex;gap:8px;align-items:center">
                  <input
                    v-model="form.assetId"
                    class="input num"
                    placeholder="请从素材库选择"
                    style="width:140px"
                    readonly
                    data-testid="ad-asset-input"
                  />
                  <button type="button" class="btn btn-secondary" data-testid="ad-pick-image-btn" @click="pickerOpen = true">选择素材</button>
                </div>
                <div class="field-hint">请从素材库选择广告图片（已选素材编号 {{ form.assetId || '未选择' }}），系统会自动获取图片并登记引用。</div>
              </div>
            </div>
          </div>
          <div style="display:grid;grid-template-columns:160px 1fr;gap:12px">
            <div class="field"><label>跳转类型</label><select v-model="form.jumpType" class="select" data-testid="ad-jump-type"><option value="product">商品</option><option value="category">分类</option><option value="page">微页面</option></select></div>
            <div class="field">
              <label>跳转目标 *</label>
              <div style="display:flex;gap:8px;align-items:center">
                <input v-model="form.jumpTarget" class="input num" :placeholder="form.jumpType === 'page' ? '首页填 home，或填写微页面编号' : '请填写数字编号'" data-testid="ad-jump-target" />
                <button type="button" class="btn btn-secondary btn-sm" data-testid="ad-jump-copy-btn" @click="copyJumpTarget">复制编号</button>
                <button type="button" class="btn-link" data-testid="ad-jump-guide-btn" @click="goJumpTargetList">去获取编号</button>
              </div>
              <div class="field-hint" data-testid="ad-jump-guide">{{ jumpTargetGuide }}</div>
            </div>
          </div>
          <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
            <div class="field"><label>开始时间（北京时间，24 小时制）</label><DateTime24Input v-model="form.startAt" data-testid="ad-start-input" /><div class="field-hint">格式 YYYY-MM-DD HH:mm，到点自动展示</div></div>
            <div class="field"><label>结束时间（北京时间，24 小时制）</label><DateTime24Input v-model="form.endAt" data-testid="ad-end-input" /><div class="field-hint">留空表示长期展示</div></div>
          </div>
          <div v-if="editItem && (editItem.start_at || editItem.end_at)" class="field-hint">开始 / 结束时间留空将保留原设置；如需调整请填写新的起止时间。</div>
          <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
            <div class="field"><label>优先级（越大越优先）</label><input v-model="form.priority" class="input num" data-testid="ad-priority-input" /></div>
            <div class="field"><label>状态</label><select v-model="form.status" class="select"><option value="enabled">启用</option><option value="disabled">停用</option></select></div>
          </div>
          <div v-if="saveError" class="mkt-error-box" data-testid="ad-save-error">{{ saveError }}</div>
        </div>
        <div class="dialog-foot"><button type="button" class="btn btn-secondary" @click="editOpen = false">取消</button><button type="button" class="btn btn-primary" :disabled="saving" data-testid="ad-save-btn" @click="save">{{ saving ? '保存中…' : '保存' }}</button></div>
      </div>
    </div>
  </section>
</template>
