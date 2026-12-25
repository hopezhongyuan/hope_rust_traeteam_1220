<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import { analyticsApi, type ExportDataScope, type ExportTaskView } from '../../api/analytics';
import { ApiClientError } from '../../api/client';
import { navigate, route } from '../../router';
import { checkRange, presetRange } from '../../utils/analytics';

const props = withDefaults(defineProps<{
  open: boolean;
  initialDataScope?: ExportDataScope;
  initialStart?: string;
  initialEnd?: string;
  categoryId?: number;
  keyword?: string;
  sort?: string;
  order?: string;
  scopeLabel?: string;
  activeCount?: number;
  concurrencyLimit?: number;
  categoryOptions?: { id: number; name: string; level: number }[];
}>(), {
  initialDataScope: 'overview',
  initialStart: '',
  initialEnd: '',
  categoryId: undefined,
  keyword: '',
  sort: undefined,
  order: undefined,
  scopeLabel: '按角色固定范围',
  activeCount: 0,
  concurrencyLimit: 3,
  categoryOptions: () => [],
});

const emit = defineEmits<{
  close: [];
  created: [task: ExportTaskView];
  viewActive: [];
}>();

const form = reactive({
  data_scope: 'overview' as ExportDataScope,
  start: '',
  end: '',
  category_id: '' as string,
  keyword: '',
});

const submitting = ref(false);
const idempotencyKey = ref('');
const errorBox = ref<{ status: number; code: string; message: string; details: Record<string, unknown> } | null>(null);
const localRangeError = ref('');

function newKey(): string {
  try {
    return crypto.randomUUID();
  } catch {
    return `exp-${Date.now()}-${Math.random().toString(16).slice(2)}`;
  }
}

watch(
  () => props.open,
  (open) => {
    if (!open) return;
    form.data_scope = props.initialDataScope;
    form.start = props.initialStart;
    form.end = props.initialEnd;
    form.category_id = props.categoryId ? String(props.categoryId) : '';
    form.keyword = props.keyword || '';
    errorBox.value = null;
    localRangeError.value = '';
    submitting.value = false;
    idempotencyKey.value = newKey();
  },
);

watch(
  () => [form.data_scope, form.start, form.end, form.category_id, form.keyword] as const,
  () => {
    if (props.open) idempotencyKey.value = newKey();
  },
);

const isProductLike = computed(() => form.data_scope === 'goods' || form.data_scope === 'category');
const rowLimitDetails = computed(() => errorBox.value?.details || {});
const rowCountText = computed(() => {
  const n = Number(rowLimitDetails.value.row_count);
  return Number.isFinite(n) ? n.toLocaleString('zh-CN') : '超过上限';
});

function detailNumber(key: string): string {
  const n = Number(rowLimitDetails.value[key]);
  return Number.isFinite(n) ? String(n) : String(props.concurrencyLimit);
}

async function submit() {
  if (submitting.value) return;
  localRangeError.value = '';
  errorBox.value = null;
  const check = checkRange(form.start, form.end);
  if (check.localError) {
    localRangeError.value = `${check.localError.code}：${check.localError.message}，未发起导出请求。`;
    return;
  }

  submitting.value = true;
  try {
    const task = await analyticsApi.createExport({
      data_scope: form.data_scope,
      start: form.start,
      end: form.end,
      category_id: isProductLike.value && form.category_id ? Number(form.category_id) : undefined,
      keyword: isProductLike.value && form.keyword.trim() ? form.keyword.trim() : undefined,
      sort: isProductLike.value ? props.sort : undefined,
      order: isProductLike.value ? props.order : undefined,
      idempotency_key: idempotencyKey.value,
    });
    emit('created', task);
    emit('close');
  } catch (err) {
    if (err instanceof ApiClientError) {
      const details = (err.details && typeof err.details === 'object' ? err.details : {}) as Record<string, unknown>;
      errorBox.value = { status: err.status, code: err.code, message: err.message, details };
    } else {
      errorBox.value = { status: 0, code: 'UNKNOWN_ERROR', message: '创建导出失败，请稍后重试', details: {} };
    }
  } finally {
    submitting.value = false;
  }
}

function shortenTo7d() {
  const r = presetRange('7d');
  form.start = r.start;
  form.end = r.end;
  localRangeError.value = '';
  errorBox.value = null;
}

function shortenTo30d() {
  const r = presetRange('30d');
  form.start = r.start;
  form.end = r.end;
  localRangeError.value = '';
  errorBox.value = null;
}

function openForbiddenPage() {
  if (!errorBox.value) return;
  const err = errorBox.value;
  emit('close');
  navigate('/admin/403', {
    perm: 'analytics:export',
    message: err.message,
    code: err.code,
    api: '/admin/analytics/exports',
    from: route.fullKey,
  }, { replace: true });
}
</script>

<template>
  <div v-if="open && errorBox?.status === 429" class="modal-mask" data-testid="export-limit-modal">
    <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="export-limit-title">
      <div class="dialog-head">
        <div>
          <div id="export-limit-title" class="dialog-title">导出任务已达上限</div>
          <div class="dialog-sub">单账号同时进行中的任务最多 {{ props.concurrencyLimit }} 个</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" @click="emit('close')"><Icon name="close" :size="15" /></button>
      </div>
      <div class="dialog-body">
        <div class="an-limit-badge">429</div>
        <div class="an-reason-box">
          <b>EXPORT_CONCURRENCY_LIMIT</b>：{{ errorBox.message }}。请等待现有任务完成后再试。
        </div>
        <div class="an-kv-grid">
          <div><span class="an-k">当前进行中</span><b class="num">{{ detailNumber('active_count') }} / {{ detailNumber('limit') }} 个</b></div>
          <div><span class="an-k">列表返回并发</span><b class="num">{{ activeCount }} 个</b></div>
          <div><span class="an-k">文件有效期</span><b>7 天</b></div>
          <div><span class="an-k">签名链接</span><b>10 分钟</b></div>
        </div>
      </div>
      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" data-testid="export-limit-view-active" @click="emit('viewActive'); emit('close')">查看进行中任务</button>
        <button type="button" class="btn btn-primary" data-testid="export-limit-ok" @click="emit('close')">知道了</button>
      </div>
    </div>
  </div>

  <div v-else-if="open" class="modal-mask" data-testid="export-create-modal">
    <div class="dialog an-export-dialog" role="dialog" aria-modal="true" aria-labelledby="export-create-title">
      <div class="dialog-head">
        <div>
          <div id="export-create-title" class="dialog-title">新建导出</div>
          <div class="dialog-sub">异步生成 CSV，文件 7 天有效；需 analytics:export，创建与下载均写日志</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" :disabled="submitting" @click="emit('close')"><Icon name="close" :size="15" /></button>
      </div>

      <div class="dialog-body">
        <div class="field">
          <label for="export-data-scope">数据范围 <span class="req">*</span></label>
          <select id="export-data-scope" v-model="form.data_scope" class="select" data-testid="export-data-scope">
            <option value="overview">经营总览（8 指标与逐日汇总）</option>
            <option value="goods">商品明细</option>
            <option value="category">分类明细</option>
            <option value="distributor">分销员佣金</option>
            <option value="user">用户分析</option>
          </select>
        </div>

        <div class="an-form-grid-2">
          <div class="field">
            <label for="export-start">开始日期 <span class="req">*</span></label>
            <input id="export-start" v-model="form.start" type="date" class="input" data-testid="export-start" />
          </div>
          <div class="field">
            <label for="export-end">结束日期 <span class="req">*</span></label>
            <input id="export-end" v-model="form.end" type="date" class="input" data-testid="export-end" />
          </div>
        </div>

        <div v-if="isProductLike" class="an-form-grid-2">
          <div class="field">
            <label for="export-category">限定分类（可选）</label>
            <select id="export-category" v-model="form.category_id" class="select" data-testid="export-category">
              <option value="">全部授权分类</option>
              <option v-for="c in categoryOptions" :key="c.id" :value="String(c.id)">{{ c.level === 2 ? '↳ ' : '' }}{{ c.name }}</option>
            </select>
          </div>
          <div class="field">
            <label for="export-keyword">商品关键字（可选）</label>
            <input id="export-keyword" v-model="form.keyword" class="input" placeholder="按名称或编码筛选" maxlength="40" data-testid="export-keyword" />
          </div>
        </div>

        <div class="an-info-grid">
          <div><span class="an-k">权限范围</span><b>{{ scopeLabel }}</b></div>
          <div><span class="an-k">文件格式</span><b>CSV（UTF-8）</b></div>
          <div><span class="an-k">行数上限</span><b class="num">100,000 行</b></div>
          <div><span class="an-k">并发上限</span><b class="num">{{ concurrencyLimit }} 个</b></div>
        </div>

        <p class="an-note-text">跨度上限 366 天，单文件不超过 10 万行；超出会拒绝并提示收窄范围。导出记录写入操作日志（含范围、参数与时间），文件仅创建人本人可下载。</p>

        <div v-if="localRangeError" class="an-inline-error" role="alert" data-testid="export-range-error">{{ localRangeError }}</div>

        <div v-if="errorBox && errorBox.status !== 429" class="an-modal-error" role="alert" data-testid="export-create-error">
          <template v-if="errorBox.code === 'EXPORT_ROW_LIMIT'">
            <div class="an-modal-error-title">导出结果超过 10 万行上限（400 EXPORT_ROW_LIMIT）</div>
            <p>本次预计约 <b class="num">{{ rowCountText }}</b> 行（上限 100,000 行）：{{ errorBox.message }}。请缩小日期跨度或限定分类后重试。</p>
            <button type="button" class="btn btn-sm btn-secondary" data-testid="export-shorten-7d" @click="shortenTo7d">改为近 7 天</button>
          </template>
          <template v-else-if="errorBox.code === 'RANGE_TOO_LONG' || errorBox.code === 'RANGE_INVALID'">
            <div class="an-modal-error-title">时间区间不可用（400 {{ errorBox.code }}）</div>
            <p>{{ errorBox.message }}</p>
            <button type="button" class="btn btn-sm btn-secondary" @click="shortenTo30d">改为近 30 天</button>
          </template>
          <template v-else-if="errorBox.status === 403">
            <div class="an-modal-error-title">403 · 无导出权限或数据范围越权</div>
            <p>{{ errorBox.message }}（缺少或未通过 <b>analytics:export</b> 校验；服务端不创建任务并已写失败日志）。</p>
            <button type="button" class="btn btn-sm btn-secondary" data-testid="export-open-403-page" @click="openForbiddenPage">查看 403 详情页</button>
          </template>
          <template v-else>
            <div class="an-modal-error-title">创建导出失败{{ errorBox.status ? `（HTTP ${errorBox.status}）` : '' }}</div>
            <p><b class="num">{{ errorBox.code }}</b> · {{ errorBox.message }}</p>
          </template>
        </div>
      </div>

      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" :disabled="submitting" @click="emit('close')">取消</button>
        <button type="button" class="btn btn-primary" :disabled="submitting" data-testid="export-submit" @click="submit">
          {{ submitting ? '提交中…' : '创建任务' }}
        </button>
      </div>
    </div>
  </div>
</template>
