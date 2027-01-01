<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import Icon from '../components/Icon.vue';
import InventoryPager from '../components/InventoryPager.vue';
import InventoryTableState from '../components/InventoryTableState.vue';
import { listRules, saveRule, batchRulesByCategory, type RuleItem } from '../api/distribution';
import { api } from '../api/endpoints';
import type { CategoryAdminItem } from '../api/types';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatBeijingDateTime } from '../utils/format';
import { distributionErrorMessage, formatBpsPercent, formatRateInput, validateRatePair } from '../utils/distribution';

const filters = reactive({
  keyword: String(route.query.keyword || ''),
  category_id: String(route.query.category_id || ''),
  configured: String(route.query.configured || ''),
});
const page = ref(Math.max(1, Number(route.query.page) || 1));
const pageSize = ref([10, 20, 50].includes(Number(route.query.page_size)) ? Number(route.query.page_size) : 20);
const items = ref<RuleItem[]>([]);
const total = ref(0);
const loading = ref(true);
const loadError = ref('');
const categories = ref<CategoryAdminItem[]>([]);

const hasFilters = computed(() => Boolean(filters.keyword.trim() || filters.category_id || filters.configured));
const tableMode = computed<'loading' | 'error' | 'empty' | 'success'>(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});

const configuredOnPage = computed(() => items.value.filter((i) => i.configured).length);
const avgL1 = computed(() => (items.value.length ? Math.round(items.value.reduce((s, i) => s + i.level1_bps, 0) / items.value.length) : 0));
const avgL2 = computed(() => (items.value.length ? Math.round(items.value.reduce((s, i) => s + i.level2_bps, 0) / items.value.length) : 0));

const categoryOptions = computed(() => {
  const byId = new Map(categories.value.map((c) => [c.id, c]));
  const seen = new Set<string>();
  const options: Array<{ id: number; label: string; level: number }> = [];
  for (const c of categories.value.filter((item) => item.status === 1)) {
    const parent = c.parent_id ? byId.get(c.parent_id) : undefined;
    const label = parent ? (parent.name === c.name ? c.name : `${parent.name} / ${c.name}`) : c.name;
    if (seen.has(label)) continue;
    seen.add(label);
    options.push({ id: c.id, label, level: c.level });
  }
  return options;
});

const editOpen = ref(false);
const editItem = ref<RuleItem | null>(null);
const editL1 = ref('0.00%');
const editL2 = ref('0.00%');
const saving = ref(false);
const saveError = ref('');
const editValidation = computed(() => validateRatePair(editL1.value, editL2.value));

const batchOpen = ref(false);
const batchCategoryId = ref('');
const batchL1 = ref('8.00%');
const batchL2 = ref('4.00%');
const batchConfirmed = ref(false);
const batchSaving = ref(false);
const batchError = ref('');
const batchSuccess = ref('');
const batchValidation = computed(() => validateRatePair(batchL1.value, batchL2.value));
const batchTargetCategory = computed(() => categoryOptions.value.find((c) => String(c.id) === batchCategoryId.value));

onMounted(() => {
  void loadList();
  void loadCategories();
});

async function loadCategories(): Promise<void> {
  try {
    const res = await api.categories();
    categories.value = res.items;
  } catch {
    // 分类下拉失败不阻塞规则列表；批量弹层内可重试
  }
}

function listQueryParams(): Record<string, string | number | undefined> {
  return {
    keyword: filters.keyword.trim() || undefined,
    category_id: filters.category_id ? Number(filters.category_id) : undefined,
    configured: filters.configured || undefined,
    page: page.value,
    page_size: pageSize.value,
  };
}

function syncUrl(): void {
  navigate('/admin/distribution/rules', {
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
    const res = await listRules(listQueryParams());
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
  filters.category_id = '';
  filters.configured = '';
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

function openEdit(item: RuleItem): void {
  if (!session.canDistConfig) return;
  editItem.value = item;
  editL1.value = formatRateInput(item.level1_bps);
  editL2.value = formatRateInput(item.level2_bps);
  saveError.value = '';
  editOpen.value = true;
}

async function submitEdit(): Promise<void> {
  if (saving.value || !editItem.value) return;
  const v = editValidation.value;
  if (v.l1 === null || v.l2 === null) {
    saveError.value = v.message;
    return;
  }
  saving.value = true;
  saveError.value = '';
  try {
    const updated = await saveRule(editItem.value.product_id, v.l1, v.l2);
    const idx = items.value.findIndex((i) => i.product_id === updated.product_id);
    if (idx >= 0) items.value.splice(idx, 1, updated);
    editOpen.value = false;
    showToast(`已保存「${updated.name}」佣金比例，只影响后续订单`);
  } catch (err) {
    saveError.value = distributionErrorMessage(err);
  } finally {
    saving.value = false;
  }
}

function normalizeRateInput(scope: 'edit' | 'batch', level: 1 | 2): void {
  const raw = scope === 'edit' ? (level === 1 ? editL1.value : editL2.value) : (level === 1 ? batchL1.value : batchL2.value);
  const parsed = validateRatePair(level === 1 ? raw : '0%', level === 2 ? raw : '0%');
  const bps = level === 1 ? parsed.l1 : parsed.l2;
  if (bps === null) return;
  if (scope === 'edit') {
    if (level === 1) editL1.value = formatRateInput(bps);
    else editL2.value = formatRateInput(bps);
  } else if (level === 1) batchL1.value = formatRateInput(bps);
  else batchL2.value = formatRateInput(bps);
}

function openBatch(): void {
  if (!session.canDistConfig) return;
  batchCategoryId.value = filters.category_id || (categoryOptions.value[0] ? String(categoryOptions.value[0].id) : '');
  batchL1.value = '8.00%';
  batchL2.value = '4.00%';
  batchConfirmed.value = false;
  batchError.value = '';
  batchSuccess.value = '';
  batchOpen.value = true;
}

async function submitBatch(): Promise<void> {
  if (batchSaving.value) return;
  batchError.value = '';
  batchSuccess.value = '';
  const v = batchValidation.value;
  if (!batchCategoryId.value) {
    batchError.value = '请选择要批量设置的分类';
    return;
  }
  if (v.l1 === null || v.l2 === null) {
    batchError.value = v.message;
    return;
  }
  if (v.sum > 10000) {
    batchError.value = v.message;
    return;
  }
  if (!batchConfirmed.value) {
    batchError.value = '请勾选二次确认后再覆盖该分类下全部商品比例';
    return;
  }
  batchSaving.value = true;
  try {
    const res = await batchRulesByCategory({
      category_id: Number(batchCategoryId.value),
      level1_bps: v.l1,
      level2_bps: v.l2,
      confirm: true,
    });
    batchSuccess.value = `已批量更新「${res.category_name}」${res.updated_count} 个商品（一级 ${formatBpsPercent(res.level1_bps)}，二级 ${formatBpsPercent(res.level2_bps)}），已记录操作日志。`;
    showToast(`批量设置完成：${res.updated_count} 个商品`);
    await loadList();
  } catch (err) {
    batchError.value = distributionErrorMessage(err);
  } finally {
    batchSaving.value = false;
  }
}
</script>

<template>
  <section class="page" data-testid="dist-rules-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="rule-refresh-btn" @click="loadList">
          <Icon name="refresh" :size="14" />刷新
        </button>
        <button type="button" class="btn btn-primary" :disabled="!session.canDistConfig" :title="session.canDistConfig ? '' : '当前账号无佣金配置权限'" data-testid="rule-batch-open-btn" @click="openBatch">
          按分类批量
        </button>
    </Teleport>

    <div class="d-stat-grid">
      <div class="d-stat-card">
        <div class="d-stat-k">当前筛选商品</div>
        <div class="d-stat-v num" data-testid="rule-stat-total">{{ total }}</div>
        <div class="d-stat-sub">含在售、下架与草稿（未删除）商品</div>
      </div>
      <div class="d-stat-card">
        <div class="d-stat-k">本页已配置</div>
        <div class="d-stat-v num">{{ configuredOnPage }} <small style="font-size:13px;font-weight:400;color:var(--text-3)">/ {{ items.length }}</small></div>
        <div class="d-stat-sub">未配置商品按 0% 计，不产生佣金</div>
      </div>
      <div class="d-stat-card">
        <div class="d-stat-k">本页一级平均比例</div>
        <div class="d-stat-v num">{{ formatBpsPercent(avgL1) }}</div>
        <div class="d-stat-sub">基于当前页 {{ items.length }} 条配置（未配置按 0% 计）</div>
      </div>
      <div class="d-stat-card">
        <div class="d-stat-k">本页二级平均比例</div>
        <div class="d-stat-v num">{{ formatBpsPercent(avgL2) }}</div>
        <div class="d-stat-sub">基于当前页 {{ items.length }} 条配置（未配置按 0% 计）</div>
      </div>
    </div>

    <div class="card">
      <div class="card-body">
        <form class="d-filter-grid" data-testid="rule-filter-form" @submit.prevent="applyFilters">
          <div class="field">
            <label>商品名 / SPU / SKU</label>
            <input v-model="filters.keyword" class="input" placeholder="输入商品名称或编码关键词" data-testid="rule-filter-keyword" />
          </div>
          <div class="field">
            <label>分类</label>
            <select v-model="filters.category_id" class="select" data-testid="rule-filter-category">
              <option value="">全部分类</option>
              <option v-for="c in categoryOptions" :key="c.id" :value="String(c.id)">{{ c.label }}</option>
            </select>
          </div>
          <div class="field">
            <label>配置状态</label>
            <select v-model="filters.configured" class="select" data-testid="rule-filter-configured">
              <option value="">全部状态</option>
              <option value="true">已配置</option>
              <option value="false">未配置</option>
            </select>
          </div>
          <div class="d-filter-actions">
            <button type="submit" class="btn btn-primary" data-testid="rule-filter-submit">查询</button>
            <button type="button" class="btn btn-secondary" data-testid="rule-filter-reset" @click="resetFilters">重置</button>
          </div>
        </form>
      </div>

      <div class="d-toolbar" style="border-top:1px solid var(--line);border-bottom:none">
        <span style="font-size:12px;color:var(--text-2)" data-testid="rule-list-count">共 <b class="num">{{ total }}</b> 个商品 · 未配置按 0 计，不产生佣金</span>
        <span class="hint">两级合计不能超过 100%，超出时无法保存并保留原值</span>
      </div>

      <div v-if="loadError && items.length" class="d-error-bar" data-testid="rule-refresh-error" @click="loadList">
        <span>刷新失败：{{ loadError }}（已保留当前列表）</span>
        <button type="button" class="btn-link" @click.stop="loadList">重试</button>
      </div>

      <div class="tbl-wrap">
        <table class="tbl" data-testid="rule-table">
          <thead>
            <tr>
              <th style="width:260px">商品</th>
              <th style="width:140px">分类</th>
              <th style="width:110px">一级比例</th>
              <th style="width:110px">二级比例</th>
              <th style="width:90px">合计</th>
              <th style="width:95px">状态</th>
              <th style="width:150px">更新人</th>
              <th class="th-right" style="width:90px">操作</th>
            </tr>
          </thead>
          <InventoryTableState
            v-if="tableMode !== 'success'"
            :mode="tableMode"
            :columns="8"
            :message="loadError"
            :has-filters="hasFilters"
            empty-text="暂无符合条件的商品规则"
            @retry="loadList"
            @reset="resetFilters"
          />
          <tbody v-else>
            <tr v-for="item in items" :key="item.product_id" :data-product-id="item.product_id" data-testid="rule-row">
              <td>
                <div class="cell-name">{{ item.name }}</div>
                <div class="cell-sub num">{{ item.spu_code || `ID ${item.product_id}` }}</div>
              </td>
              <td style="font-size:12px;color:var(--text-2)">{{ item.category_name || '—' }}</td>
              <td>
                <div class="num" style="font-weight:600">{{ formatBpsPercent(item.level1_bps, true) }}</div>
              </td>
              <td>
                <div class="num" style="font-weight:600">{{ formatBpsPercent(item.level2_bps, true) }}</div>
              </td>
              <td class="num">{{ formatBpsPercent(item.level1_bps + item.level2_bps, true) }}</td>
              <td>
                <span class="chip" :class="item.configured ? 'chip-green' : 'chip-gray'">{{ item.configured ? '已配置' : '未配置' }}</span>
              </td>
              <td>
                <div style="font-size:12px">{{ item.updated_by_name || '—' }}</div>
                <div class="cell-sub num">{{ formatBeijingDateTime(item.updated_at) }}</div>
              </td>
              <td class="td-right">
                <button
                  type="button"
                  class="btn-link"
                  :data-testid="`rule-edit-btn-${item.product_id}`"
                  :disabled="!session.canDistConfig"
                  :title="session.canDistConfig ? '编辑比例' : '当前账号无佣金配置权限'"
                  @click="openEdit(item)"
                >
{{ item.configured ? '编辑' : '配置' }}
</button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <InventoryPager :total="total" :page="page" :page-size="pageSize" :loading="loading" @change="onPageChange" />
    </div>

    <!-- 编辑单品比例 -->
    <div v-if="editOpen && editItem" class="modal-mask" @click.self="!saving && (editOpen = false)">
      <div v-focus-trap="() => { if (!saving) editOpen = false; }" class="dialog" role="dialog" aria-modal="true" aria-label="编辑佣金比例" data-testid="rule-edit-modal">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">编辑佣金比例</div>
            <div class="dialog-sub">{{ editItem.name }} · {{ editItem.spu_code || editItem.product_id }}</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" :disabled="saving" @click="editOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="d-kv-grid" style="grid-template-columns:1fr 1fr">
            <div class="d-kv-item">
              <div class="d-kv-k">当前线上值（原值）</div>
              <div class="d-kv-v num">一级 {{ formatRateInput(editItem.level1_bps) }} / 二级 {{ formatRateInput(editItem.level2_bps) }}</div>
            </div>
            <div class="d-kv-k" style="display:flex;flex-direction:column;justify-content:center;background:var(--surface-2);border-radius:12px;padding:11px 13px">
              <div>生效范围</div>
              <div style="font-size:12px;color:var(--text);margin-top:4px">只影响之后的订单快照</div>
            </div>
          </div>
          <div class="d-choice-row">
            <div class="field">
              <label>一级比例（%）<span class="req">*</span></label>
              <input v-model="editL1" class="input num" inputmode="decimal" placeholder="0.00%" data-testid="rule-edit-l1" @blur="normalizeRateInput('edit', 1)" />
              <div class="field-hint">0.00%–100.00%，最多两位小数</div>
            </div>
            <div class="field">
              <label>二级比例（%）<span class="req">*</span></label>
              <input v-model="editL2" class="input num" inputmode="decimal" placeholder="0.00%" data-testid="rule-edit-l2" @blur="normalizeRateInput('edit', 2)" />
              <div class="field-hint">0.00%–100.00%，最多两位小数</div>
            </div>
          </div>
          <div class="d-rate-box" :class="{ 'is-error': !editValidation.valid }" data-testid="rule-rate-preview">{{ editValidation.message }}</div>
          <div v-if="saveError" class="d-err-inline" data-testid="rule-server-error">{{ saveError }}</div>
          <p class="hint" style="margin:0">保存后立即生效并记录操作日志。若遇网络异常，可用相同比例重试，不会重复叠加。</p>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="saving" @click="editOpen = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="saving || editValidation.l1 === null || editValidation.l2 === null" data-testid="rule-edit-submit" @click="submitEdit">
            {{ saving ? '保存中…' : '保存配置' }}
          </button>
        </div>
      </div>
    </div>

    <!-- 分类批量设置 -->
    <div v-if="batchOpen" class="modal-mask" @click.self="!batchSaving && (batchOpen = false)">
      <div v-focus-trap="() => { if (!batchSaving) batchOpen = false; }" class="dialog" role="dialog" aria-modal="true" aria-label="按分类批量设置" data-testid="rule-batch-modal">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">按分类批量设置</div>
            <div class="dialog-sub">一级分类会覆盖其未删除子分类下全部未删除商品</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" :disabled="batchSaving" @click="batchOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="field">
            <label>目标分类 <span class="req">*</span></label>
            <select v-model="batchCategoryId" class="select" data-testid="rule-batch-category">
              <option value="" disabled>请选择分类</option>
              <option v-for="c in categoryOptions" :key="c.id" :value="String(c.id)">{{ c.level === 1 ? `[一级] ${c.label}` : c.label }}</option>
            </select>
            <div v-if="batchTargetCategory" class="field-hint">将批量设置分类「{{ batchTargetCategory.label }}」下的全部商品。</div>
          </div>
          <div class="d-choice-row">
            <div class="field">
              <label>一级比例（%）</label>
              <input v-model="batchL1" class="input num" inputmode="decimal" placeholder="0.00%" data-testid="rule-batch-l1" @blur="normalizeRateInput('batch', 1)" />
              <div class="field-hint">0.00%–100.00%，最多两位小数</div>
            </div>
            <div class="field">
              <label>二级比例（%）</label>
              <input v-model="batchL2" class="input num" inputmode="decimal" placeholder="0.00%" data-testid="rule-batch-l2" @blur="normalizeRateInput('batch', 2)" />
              <div class="field-hint">0.00%–100.00%，最多两位小数</div>
            </div>
          </div>
          <div class="d-rate-box" :class="{ 'is-error': !batchValidation.valid }">{{ batchValidation.message }}</div>
          <label class="readonly-line" style="display:flex;align-items:center;gap:8px;cursor:pointer;font-size:12px">
            <input v-model="batchConfirmed" type="checkbox" data-testid="rule-batch-confirm-check" />
            <span>我已确认覆盖该分类下全部商品现有比例（只影响之后订单，不回算已支付快照）</span>
          </label>
          <div v-if="batchError" class="d-err-inline" data-testid="rule-batch-error">{{ batchError }}</div>
          <div v-if="batchSuccess" class="d-ok-inline" data-testid="rule-batch-success">{{ batchSuccess }}</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="batchSaving" @click="batchOpen = false">关闭</button>
          <button type="button" class="btn btn-primary" :disabled="batchSaving" data-testid="rule-batch-submit" @click="submitBatch">
            {{ batchSaving ? '覆盖中…' : '确认覆盖' }}
          </button>
        </div>
      </div>
    </div>
  </section>
</template>
