<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import { marketingApi, type MemberLevelItem } from '../api/marketing';
import { route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatBeijingDateTime } from '../utils/format';
import { discountRateLabel, formatPoints, marketingErrorMessage, marketingStatusChipClass, marketingStatusLabel, percentInputToBps, parseNonNegativeInt } from '../utils/marketing';

const items = ref<MemberLevelItem[]>([]);
const loading = ref(true);
const loadError = ref('');
const editOpen = ref(false);
const editId = ref<number | null>(null);
const saving = ref(false);
const saveError = ref('');
const form = reactive({ name: '', threshold: '', discountPercent: '100', status: 'enabled' });

const sortedItems = computed(() => [...items.value].sort((a, b) => a.threshold - b.threshold));
const totalMembers = computed(() => items.value.reduce((sum, item) => sum + item.member_count, 0));
const enabledCount = computed(() => items.value.filter((i) => i.status === 'enabled').length);
const discountCheck = computed(() => percentInputToBps(form.discountPercent));

onMounted(async () => {
  await loadList();
  if (route.query.open === 'create') openCreate();
  else if (route.query.editId) {
    const found = items.value.find((i) => i.id === Number(route.query.editId));
    if (found) openEdit(found);
  }
});

async function loadList() {
  loading.value = true;
  loadError.value = '';
  try {
    items.value = (await marketingApi.levels()).items;
  } catch (err) {
    loadError.value = marketingErrorMessage(err, '等级列表加载失败');
  } finally {
    loading.value = false;
  }
}

function openCreate() {
  editId.value = null;
  const nextThreshold = sortedItems.value.length ? Math.max(...sortedItems.value.map((i) => i.threshold)) + 1000 : 0;
  Object.assign(form, { name: '', threshold: String(nextThreshold), discountPercent: '100', status: 'enabled' });
  saveError.value = '';
  editOpen.value = true;
}

function openEdit(item: MemberLevelItem) {
  editId.value = item.id;
  Object.assign(form, {
    name: item.name,
    threshold: String(item.threshold),
    discountPercent: (item.discount_rate / 100).toFixed(2).replace(/\.00$/, ''),
    status: item.status,
  });
  saveError.value = '';
  editOpen.value = true;
}

async function save() {
  if (saving.value) return;
  saveError.value = '';
  const threshold = parseNonNegativeInt(form.threshold);
  if (!form.name.trim() || form.name.trim().length > 20) {
    saveError.value = '等级名称必填且不超过 20 个字符';
    return;
  }
  if (threshold === null) {
    saveError.value = '成长值阈值需为非负整数';
    return;
  }
  if (discountCheck.value.bps === null) {
    saveError.value = discountCheck.value.error;
    return;
  }
  saving.value = true;
  try {
    const payload = { name: form.name.trim(), threshold, discount_rate: discountCheck.value.bps, status: form.status };
    if (editId.value) await marketingApi.updateLevel(editId.value, payload);
    else await marketingApi.createLevel(payload);
    editOpen.value = false;
    showToast(editId.value ? '等级已更新，后续订单按新规则计算' : '等级已创建');
    await loadList();
  } catch (err) {
    saveError.value = marketingErrorMessage(err, '保存等级失败');
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <section class="page" data-testid="marketing-levels-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" :disabled="loading" @click="loadList">刷新</button>
        <button v-if="session.canMarketingConfig" type="button" class="btn btn-primary" data-testid="level-create-btn" @click="openCreate">新增等级</button>
    </Teleport>


    <div class="mkt-stat-grid" style="grid-template-columns:repeat(3,1fr)">
      <div class="card mkt-stat">
        <div class="mkt-stat-label">会员数合计（按当前等级归属）</div>
        <div class="mkt-stat-value num">{{ formatPoints(totalMembers) }}</div>
        <div class="hint">按各等级会员数汇总</div>
        <details v-if="session.isSuperAdmin" class="tech-details">
          <summary>技术详情</summary>
          <div class="tech-details-body"><span class="mono">member_count</span>：各等级会员数</div>
        </details>
      </div>
      <div class="card mkt-stat"><div class="mkt-stat-label">等级配置</div><div class="mkt-stat-value num">{{ items.length }} 级</div><div class="hint">启用 {{ enabledCount }} 级 · 停用等级不参与重算</div></div>
      <div class="card mkt-stat"><div class="mkt-stat-label">计算顺序</div><div class="mkt-stat-value" style="font-size:17px">商品价 → 会员折扣 → 优惠券 → 实付</div><div class="hint">商品「不参与会员折扣」按原价计算</div></div>
    </div>

    <div v-if="loadError && items.length" class="mkt-warn-box" data-testid="levels-refresh-error">{{ loadError }} <button class="btn-link" @click="loadList">重试</button></div>

    <div class="card" style="margin-top:16px">
      <div class="card-head">
        <div class="card-title">等级配置 <span class="card-sub">阈值不可重复 · 折扣率如 90 表示 9 折</span></div>
      </div>
      <div class="tbl-wrap">
        <table class="tbl tbl-wide" style="min-width:1002px" data-testid="level-table">
          <thead><tr><th style="width:140px" class="sticky-col sticky-edge">等级</th><th style="width:120px">成长值阈值</th><th style="width:150px">折扣率</th><th style="width:160px">折扣文案</th><th style="width:96px">会员数</th><th style="width:96px">状态</th><th style="width:120px">更新时间</th><th style="width:120px" class="th-right">操作</th></tr></thead>
          <tbody v-if="loading && !items.length">
            <tr v-for="n in 4" :key="n"><td colspan="8"><div class="skeleton skeleton-bar" style="height:20px;margin:4px 0"></div></td></tr>
          </tbody>
          <tbody v-else-if="loadError && !items.length">
            <tr><td colspan="8"><div class="empty-state" data-testid="level-load-error"><div class="empty-title">等级加载失败</div><div class="empty-desc">{{ loadError }}</div><button class="btn btn-primary" data-testid="level-retry-btn" @click="loadList">重试</button></div></td></tr>
          </tbody>
          <tbody v-else-if="!items.length">
            <tr><td colspan="8"><div class="empty-state" data-testid="level-empty"><div class="empty-title">暂无会员等级</div><div class="empty-desc">可新增一个门槛为 0 的基础会员等级。</div></div></td></tr>
          </tbody>
          <tbody v-else>
            <tr v-for="item in sortedItems" :key="item.id" :data-level-id="item.id" :data-testid="`level-row-${item.id}`">
              <td class="sticky-col sticky-edge"><b class="cell-ellipsis" :title="item.name">{{ item.name }}</b></td>
              <td class="num">{{ formatPoints(item.threshold) }}</td>
              <td class="num">{{ discountRateLabel(item.discount_rate) }}</td>
              <td>{{ discountRateLabel(item.discount_rate) }}</td>
              <td class="num">{{ formatPoints(item.member_count) }}</td>
              <td><span class="chip" :class="marketingStatusChipClass(item.status)">{{ marketingStatusLabel(item.status) }}</span></td>
              <td class="muted num">{{ formatBeijingDateTime(item.updated_at) }}</td>
              <td class="td-right"><button v-if="session.canMarketingConfig" type="button" class="btn-link" :data-testid="`level-edit-${item.id}`" @click="openEdit(item)">编辑</button><span v-else class="hint">只读</span></td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>

    <div class="mkt-note-bar">成长值随支付与退款自动变动，会员可在小程序会员中心查看自己的成长值记录。</div>

    <div v-if="editOpen" class="modal-mask" data-testid="level-modal" @click.self="editOpen = false">
      <div v-focus-trap="() => { if (!saving) editOpen = false; }" class="dialog" role="dialog" aria-modal="true" aria-labelledby="level-dialog-title">
        <div class="dialog-head">
          <div><div id="level-dialog-title" class="dialog-title">{{ editId ? '编辑会员等级' : '新增会员等级' }}</div><div class="dialog-sub">修改折扣只影响之后的订单，已支付订单按下单时折扣结算。</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="editOpen = false">×</button>
        </div>
        <div class="dialog-body">
          <div class="field"><label for="level-name">等级名称 *</label><input id="level-name" v-model="form.name" class="input" maxlength="20" data-testid="level-name-input" /></div>
          <div class="field"><label for="level-threshold">成长值阈值 *</label><input id="level-threshold" v-model="form.threshold" class="input num" inputmode="numeric" data-testid="level-threshold-input" /><div class="field-hint">非负整数，各等级不可重复。</div></div>
          <div class="field"><label for="level-discount">折扣率（%）*</label><div class="input-with-suffix"><input id="level-discount" v-model="form.discountPercent" type="number" min="0" max="100" step="0.01" class="input num" data-testid="level-discount-input" /><span class="input-suffix">%</span></div><div class="field-hint">0–100，最多两位小数；例如 90 表示 9 折。</div></div>
          <div class="field"><label for="level-status">状态</label><select id="level-status" v-model="form.status" class="select"><option value="enabled">启用</option><option value="disabled">停用</option></select></div>
          <div v-if="saveError" class="mkt-error-box" data-testid="level-save-error">{{ saveError }}</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" @click="editOpen = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="saving" data-testid="level-save-btn" @click="save">{{ saving ? '保存中…' : '保存' }}</button>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.input-with-suffix {
  display: flex;
  align-items: center;
  gap: 8px;
}
.input-with-suffix .input {
  flex: 1;
}
.input-suffix {
  flex: 0 0 auto;
  font-size: 12px;
  color: var(--text-2);
}
</style>
