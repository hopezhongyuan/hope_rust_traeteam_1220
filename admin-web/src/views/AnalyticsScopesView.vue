<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import Icon from '../components/Icon.vue';
import AnalyticsSubNav from '../components/analytics/AnalyticsSubNav.vue';
import AsyncState from '../components/analytics/AsyncState.vue';
import { analyticsApi, type MetaResponse, type RoleScopeListResponse, type RoleScopeView } from '../api/analytics';
import { ApiClientError } from '../api/client';
import type { CategoryAdminItem } from '../api/types';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatTimeLabel, scopeKindLabel } from '../utils/analytics';
import { categoryNameMap, loadAllCategories } from '../utils/analytics-categories';

const scopes = ref<RoleScopeListResponse | null>(null);
const meta = ref<MetaResponse | null>(null);
const categories = ref<CategoryAdminItem[]>([]);
const loading = ref(true);
const error = ref('');
const errorCode = ref('');
const errorStatus = ref(0);
let loadSeq = 0;

const catMap = computed(() => categoryNameMap(categories.value));

const editOpen = ref(false);
const editing = ref<RoleScopeView | null>(null);
const form = reactive({ data_scope: 'all', reason: '', category_ids: [] as number[] });
const saving = ref(false);
const modalError = ref<{ status: number; code: string; message: string } | null>(null);
const boundaryResult = ref<{ title: string; status: number; code: string; message: string } | null>(null);

async function load() {
  const seq = ++loadSeq;
  loading.value = true;
  error.value = '';
  errorCode.value = '';
  errorStatus.value = 0;
  try {
    const res = await analyticsApi.scopes({ skipForbiddenRedirect: true, requiredPermission: 'analytics:read' });
    if (seq !== loadSeq) return;
    scopes.value = res;
  } catch (err) {
    if (seq !== loadSeq) return;
    if (err instanceof ApiClientError) {
      error.value = err.message;
      errorCode.value = err.code;
      errorStatus.value = err.status;
    } else error.value = '加载角色数据范围失败';
  } finally {
    if (seq === loadSeq) loading.value = false;
  }

  loadAllCategories().then((items) => { categories.value = items; }).catch(() => {});
  if (session.canAnalyticsRead) {
    analyticsApi.meta({}, { skipForbiddenRedirect: true }).then((m) => { meta.value = m; }).catch(() => { meta.value = null; });
  }
}

function categorySummary(item: RoleScopeView): string {
  if (item.data_scope === 'self') return '仅本人（按发货或订单操作日志归属）';
  if (item.data_scope === 'category') {
    const names = item.category_ids.map((id) => catMap.value[id] || `#${id}`);
    const head = names.slice(0, 4).join('、');
    return `指定分类：${head}${names.length > 4 ? ` 等 ${names.length} 项` : ''}（含子分类）`;
  }
  return item.role_code === 'super_admin' ? '全部（超管固定）' : '全部';
}

function openEdit(item: RoleScopeView) {
  if (item.role_code === 'super_admin') return;
  editing.value = item;
  form.data_scope = item.data_scope;
  form.reason = '';
  form.category_ids = [...item.category_ids];
  modalError.value = null;
  editOpen.value = true;
}

function toggleCategory(id: number, checked: boolean) {
  if (checked) {
    if (!form.category_ids.includes(id)) form.category_ids.push(id);
  } else {
    form.category_ids = form.category_ids.filter((x) => x !== id);
  }
}

async function saveScope() {
  if (!editing.value || saving.value) return;
  modalError.value = null;
  if (form.data_scope === 'category' && form.category_ids.length === 0) {
    modalError.value = { status: 0, code: 'SCOPE_CATEGORY_REQUIRED', message: '选择「指定分类」时至少勾选一个分类' };
    return;
  }
  saving.value = true;
  try {
    const res = await analyticsApi.updateRoleScope(
      editing.value.role_id,
      {
        data_scope: form.data_scope,
        category_ids: form.data_scope === 'category' ? form.category_ids : [],
        reason: form.reason.trim() || '通过 07 数据范围设置页调整',
      },
      { skipForbiddenRedirect: true },
    );
    showToast(res.changed ? `已更新「${res.role.role_name}」数据范围并写入审计日志` : '数据范围未发生变化');
    editOpen.value = false;
    await load();
  } catch (err) {
    if (err instanceof ApiClientError) modalError.value = { status: err.status, code: err.code, message: err.message };
    else modalError.value = { status: 0, code: 'UNKNOWN_ERROR', message: '保存数据范围失败，请稍后重试' };
  } finally {
    saving.value = false;
  }
}

async function testRowLevelDenied() {
  boundaryResult.value = null;
  const target = scopes.value?.items.find((i) => i.role_code !== 'super_admin') || scopes.value?.items[0];
  if (!target) return;
  try {
    const rowBody = { data_scope: 'row', category_ids: [], user_ids: [session.user?.id || 1] };
    await analyticsApi.updateRoleScope(target.role_id, rowBody, { skipForbiddenRedirect: true });
    boundaryResult.value = { title: '请求未被拒绝（请检查后端）', status: 200, code: 'OK', message: '意外成功' };
  } catch (err) {
    if (err instanceof ApiClientError) boundaryResult.value = { title: '行级自定义范围已被拒绝', status: err.status, code: err.code, message: err.message };
    else boundaryResult.value = { title: '请求异常', status: 0, code: 'NETWORK_ERROR', message: '网络异常' };
  }
}

async function testRoleWritePermission() {
  boundaryResult.value = null;
  const target = scopes.value?.items.find((i) => i.role_code !== 'super_admin');
  if (!target) return;
  try {
    await analyticsApi.updateRoleScope(
      target.role_id,
      { data_scope: target.data_scope, category_ids: target.category_ids, reason: '权限校验探测（不修改有效配置）' },
      { skipForbiddenRedirect: true },
    );
    boundaryResult.value = { title: '当前账号具备 role:write', status: 200, code: 'ALLOWED', message: '服务端已接受相同范围配置（未变更范围内容）' };
  } catch (err) {
    if (err instanceof ApiClientError) boundaryResult.value = { title: '角色范围配置权限校验结果', status: err.status, code: err.code, message: err.message };
  }
}

function openScope403Page() {
  const e = modalError.value || boundaryResult.value;
  navigate('/admin/403', {
    perm: 'role:write',
    message: e?.message || '缺少 role:write 权限',
    code: e?.code || 'FORBIDDEN',
    api: '/admin/analytics/roles/{id}/scope',
    from: route.fullKey,
  }, { replace: true });
}

onMounted(load);
</script>

<template>
  <section class="page an-page" data-testid="analytics-scopes-page">
    <AnalyticsSubNav current="scopes" />

    <div class="page-head">
      <div>
        <h1 class="page-title">数据范围设置</h1>
        <p class="page-sub">看板数据范围按角色固定为全部、指定分类或仅本人，服务端逐接口与逐范围校验；切换范围、导出与下载均写入审计日志。</p>
      </div>
      <div class="page-actions">
        <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="scopes-refresh" @click="load"><Icon name="refresh" :size="14" />刷新</button>
        <button type="button" class="btn btn-secondary" data-testid="scopes-test-row-level" @click="testRowLevelDenied">验证行级范围拒绝（400）</button>
      </div>
    </div>

    <div class="an-banner an-banner-info an-banner-stack">
      <Icon name="shield" :size="15" />
      <div>
        <b>权限要求：查看范围列表需 analytics:read 或 role:write；修改角色范围需 role:write</b>
        <div class="an-banner-sub">当前角色：{{ session.role.roleLabel }} · role:write：{{ session.canRoleWrite ? '已授予' : '未授予（保存按钮已禁用）' }} · 超管角色固定为全部范围，不可修改。</div>
      </div>
    </div>

    <AsyncState
      :loading="loading"
      :error="error"
      :error-code="errorCode"
      :error-status="errorStatus"
      @retry="load"
    >
      <div class="card">
        <div class="card-head">
          <div><div class="card-title">角色与数据范围矩阵</div><div class="card-sub">实时读取 analytics_role_scope 配置；未配置角色默认使用「全部」范围</div></div>
          <span class="chip" :class="session.canRoleWrite ? 'chip-green' : 'chip-gray'">{{ session.canRoleWrite ? '可配置' : '只读' }}</span>
        </div>
        <div class="tbl-wrap">
          <table class="tbl an-table" data-testid="role-scope-table">
            <thead>
              <tr><th>角色</th><th>数据范围</th><th>范围构成</th><th>查看 / 导出能力</th><th>最近变更</th><th>操作</th></tr>
            </thead>
            <tbody>
              <tr v-for="item in scopes?.items || []" :key="item.role_id" :data-testid="`scope-role-${item.role_id}`">
                <td>
                  <div class="cell-name">{{ item.role_name }}</div>
                  <div class="an-cell-sub">{{ item.role_code }} · ID {{ item.role_id }}</div>
                </td>
                <td>
                  <span class="chip" :class="item.data_scope === 'all' ? 'chip-blue' : item.data_scope === 'category' ? 'chip-amber' : 'chip-gray'">{{ scopeKindLabel(item.data_scope) }}</span>
                  <span v-if="item.locked" class="an-cell-sub" style="margin-top:4px">筛选器锁定</span>
                </td>
                <td style="max-width:290px"><span style="font-size:12px">{{ categorySummary(item) }}</span></td>
                <td>
                  <div class="an-perm-pair">
                    <span class="an-perm-ok"><Icon name="check" :size="12" />角色需 analytics:read</span>
                    <span class="an-perm-sub">导出另需 analytics:export</span>
                  </div>
                </td>
                <td class="num" style="font-size:12px">{{ item.configured ? formatTimeLabel(item.updated_at) : '默认未配置' }}</td>
                <td>
                  <button
                    v-if="item.role_code !== 'super_admin'"
                    type="button"
                    class="btn-link"
                    :disabled="!session.canRoleWrite"
                    :title="session.canRoleWrite ? '修改该角色数据范围' : '缺少 role:write 权限，按钮已禁用'"
                    :data-testid="`scope-edit-${item.role_id}`"
                    @click="openEdit(item)"
                  >
配置范围
</button>
                  <span v-else class="tag" data-testid="super-scope-locked">超管固定全部</span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
        <div v-if="!session.canRoleWrite" class="an-card-footnote" style="display:flex;align-items:center;justify-content:space-between;gap:12px">
          <span>当前账号缺少 role:write，配置按钮已禁用；服务端对越权修改返回真实 403 并写失败日志。</span>
          <button type="button" class="btn-link" data-testid="scope-probe-role-write" @click="testRoleWritePermission">验证接口 403</button>
        </div>
      </div>

      <div class="an-two-col an-banner-stack">
        <div class="card">
          <div class="card-head"><div class="card-title">审计日志与越权规则</div><span class="chip chip-green">只追加</span></div>
          <div class="card-body an-rule-list">
            <div><b>切换数据范围</b><p>动作 analytics.scope_change，记录变更前后 data_scope、category_ids、原因与操作时间。</p></div>
            <div><b>创建导出 / 重试</b><p>动作 export.create / export.retry，记录数据范围、时间区间、参数哈希与幂等结果。</p></div>
            <div><b>签名 URL 与下载</b><p>动作 export.download_url / export.download，记录任务号、文件名、字节数、范围与时间。</p></div>
            <div><b>越权与无权限访问</b><p>返回 HTTP 403（code=FORBIDDEN），不返回任何指标字段，并记录 scope_denied / category_scope_denied / export_owner_only 原因。</p></div>
            <ul v-if="scopes?.notes.length" class="an-note-list">
              <li v-for="(n, i) in scopes?.notes" :key="i">{{ n }}</li>
            </ul>
          </div>
        </div>

        <div class="card">
          <div class="card-head"><div class="card-title">权限与行级自定义边界验证</div><span class="tag">真实接口返回</span></div>
          <div class="card-body">
            <p class="an-note-text" style="margin-top:0">数据范围仅按角色固定，不支持 user_ids、order_ids 或 row/custom 等行级字段（ANL-E-18）。点击右上「验证行级范围拒绝」或下方按钮，向真实服务端发送探测请求并展示返回码。</p>
            <div style="display:flex;gap:8px;flex-wrap:wrap;margin-bottom:12px">
              <button type="button" class="btn btn-secondary btn-sm" @click="testRowLevelDenied">发送 row + user_ids 探测</button>
              <button v-if="!session.canRoleWrite" type="button" class="btn btn-secondary btn-sm" @click="testRoleWritePermission">发送无 role:write 修改探测</button>
            </div>
            <div v-if="boundaryResult" class="an-modal-error" :class="{ 'is-ok': boundaryResult.status === 200 }" data-testid="scope-boundary-result">
              <div class="an-modal-error-title">{{ boundaryResult.title }} · HTTP {{ boundaryResult.status }}</div>
              <p><b class="num">{{ boundaryResult.code }}</b> · {{ boundaryResult.message }}</p>
              <button v-if="boundaryResult.status === 403" type="button" class="btn btn-sm btn-secondary" @click="openScope403Page">查看 403 详情页</button>
            </div>
          </div>
        </div>
      </div>

      <div v-if="meta?.definitions.length" class="card an-banner-stack">
        <div class="card-head"><div class="card-title">统一指标口径（当前版本 {{ meta.cal_version }}）</div><span class="tag">全页面同源返回</span></div>
        <div class="card-body an-def-grid">
          <div v-for="def in meta.definitions" :key="def.code" class="an-def-item"><b>{{ def.name }}</b><p>{{ def.definition }}</p></div>
        </div>
      </div>
    </AsyncState>

    <div v-if="editOpen && editing" class="modal-mask" data-testid="scope-edit-modal">
      <div class="dialog an-scope-dialog" role="dialog" aria-modal="true" aria-labelledby="scope-edit-title">
        <div class="dialog-head">
          <div><div id="scope-edit-title" class="dialog-title">配置角色数据范围 · {{ editing.role_name }}</div><div class="dialog-sub">仅支持角色级固定范围，不支持行级自定义；保存后对该角色下次查询即时生效</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" :disabled="saving" @click="editOpen = false"><Icon name="close" :size="15" /></button>
        </div>
        <div class="dialog-body">
          <div class="field">
            <label>数据范围类型</label>
            <div class="an-radio-cards">
              <label v-for="opt in [{ v: 'all', t: '全部', d: '全部业务数据' }, { v: 'category', t: '指定分类', d: '仅授权分类及子分类' }, { v: 'self', t: '仅本人', d: '本人发货或操作归属订单' }]" :key="opt.v" class="an-radio-card" :class="{ 'is-on': form.data_scope === opt.v }">
                <input v-model="form.data_scope" type="radio" :value="opt.v" :data-testid="`scope-type-${opt.v}`" />
                <span><b>{{ opt.t }}</b><small>{{ opt.d }}</small></span>
              </label>
            </div>
          </div>

          <div v-if="form.data_scope === 'category'" class="field">
            <label>授权分类（已选 <span class="num" data-testid="scope-selected-count">{{ form.category_ids.length }}</span> 项，父分类自动包含子分类） <span class="req">*</span></label>
            <div class="an-cat-check-list" data-testid="scope-category-checks">
              <label v-for="c in categories" :key="c.id" class="an-cat-check" :class="{ 'is-child': c.level === 2 }">
                <input type="checkbox" :checked="form.category_ids.includes(c.id)" :value="c.id" @change="toggleCategory(c.id, ($event.target as HTMLInputElement).checked)" />
                <span>{{ c.name }}</span>
                <small class="muted">（{{ c.level }} 级）</small>
              </label>
            </div>
          </div>

          <div class="field">
            <label for="scope-reason">变更原因（写入审计日志）</label>
            <input id="scope-reason" v-model="form.reason" class="input" maxlength="120" placeholder="例如：仅负责外套与裤装类目运营" data-testid="scope-reason" />
          </div>

          <div v-if="modalError" class="an-modal-error" role="alert" data-testid="scope-save-error">
            <div class="an-modal-error-title">{{ modalError.status === 403 ? '403 · 无角色范围配置权限' : `保存失败（${modalError.code}）` }}</div>
            <p>{{ modalError.message }}</p>
            <button v-if="modalError.status === 403" type="button" class="btn btn-sm btn-secondary" @click="openScope403Page">打开 403 详情页</button>
          </div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="saving" @click="editOpen = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="saving" data-testid="scope-save-btn" @click="saveScope">{{ saving ? '保存中…' : '保存配置' }}</button>
        </div>
      </div>
    </div>
  </section>
</template>
