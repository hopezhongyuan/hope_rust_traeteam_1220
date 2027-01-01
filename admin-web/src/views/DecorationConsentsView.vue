<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import {
  decorationApi,
  type ConsentItemView,
  type TermsAdminResponse,
} from '../api/decoration';
import { formatFullTime } from '../utils/format';
import { describeDecorationError } from '../utils/decoration';

const items = ref<ConsentItemView[]>([]);
const total = ref(0);
const page = ref(1);
const pageSize = 10;
const loading = ref(false);
const loadError = ref('');
const loadErrorCode = ref('');
const refreshError = ref('');

const docType = ref('');
const versionId = ref('');
const userKeyword = ref('');
const fromDate = ref('');
const toDate = ref('');

const terms = ref<TermsAdminResponse | null>(null);

const versionOptions = computed(() => {
  const all = terms.value?.items || [];
  const filtered = docType.value ? all.filter((v) => v.doc_type === docType.value) : all;
  return [...filtered].sort((a, b) => b.id - a.id);
});

const totalPages = computed(() => Math.max(1, Math.ceil(total.value / pageSize)));

function docLabel(t: string): string {
  return t === 'agreement' ? '用户协议' : t === 'privacy' ? '隐私政策' : t;
}

async function load(initial = false): Promise<void> {
  loading.value = true;
  loadError.value = '';
  loadErrorCode.value = '';
  refreshError.value = '';
  try {
    const res = await decorationApi.listConsents({
      doc_type: docType.value || undefined,
      version_id: versionId.value || undefined,
      user: userKeyword.value.trim() || undefined,
      from_date: fromDate.value || undefined,
      to_date: toDate.value || undefined,
      page: page.value,
      page_size: pageSize,
    });
    items.value = res.items;
    total.value = res.total;
    page.value = res.page;
  } catch (err) {
    const info = describeDecorationError(err, '同意记录加载失败');
    if (initial || !items.value.length) {
      loadError.value = info.banner;
      loadErrorCode.value = info.codeText;
    } else {
      refreshError.value = `刷新失败，已保留当前列表：${info.banner}`;
    }
  } finally {
    loading.value = false;
  }
}

function applyFilters(): void {
  page.value = 1;
  void load();
}

function resetFilters(): void {
  docType.value = '';
  versionId.value = '';
  userKeyword.value = '';
  fromDate.value = '';
  toDate.value = '';
  page.value = 1;
  void load();
}

onMounted(async () => {
  void load(true);
  terms.value = await decorationApi.listTerms().catch(() => null);
});
</script>

<template>
  <section class="page" data-testid="consents-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" disabled title="导出能力后续单独提供">导出（后续提供）</button>
        <button type="button" class="btn btn-primary" data-testid="consents-refresh-btn" :disabled="loading" @click="load()">刷新</button>
    </Teleport>

    <div class="card" style="margin-bottom:16px">
      <div class="card-body" style="display:flex;gap:24px;align-items:center;flex-wrap:wrap;padding:14px 20px;font-size:13px">
        <div>当前版本：协议 <b class="num">{{ terms?.current.agreement?.version_no || '—' }}</b> · 隐私 <b class="num">{{ terms?.current.privacy?.version_no || '—' }}</b></div>
        <span class="chip chip-green">永久保留 · 仅追加</span>
        <span class="chip chip-blue">共 {{ total }} 条匹配记录</span>
      </div>
    </div>

    <div class="card">
      <div class="card-head" style="flex-wrap:wrap;gap:10px">
        <div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">
          <select v-model="docType" class="select" style="width:130px" data-testid="consent-doc-filter" @change="versionId = ''; applyFilters()">
            <option value="">全部文档</option>
            <option value="agreement">用户协议</option>
            <option value="privacy">隐私政策</option>
          </select>
          <select v-model="versionId" class="select" style="width:170px" data-testid="consent-version-filter" @change="applyFilters">
            <option value="">全部版本</option>
            <option v-for="v in versionOptions" :key="v.id" :value="String(v.id)">{{ docLabel(v.doc_type) }} {{ v.version_no }}{{ v.status === 'current' ? '（当前）' : '' }}</option>
          </select>
          <input v-model="userKeyword" class="input" style="width:170px" placeholder="昵称 / 手机号 / 用户ID" data-testid="consent-user-input" @keyup.enter="applyFilters" />
          <input v-model="fromDate" type="date" class="input" style="width:138px" title="开始日期" data-testid="consent-from" />
          <span class="hint">至</span>
          <input v-model="toDate" type="date" class="input" style="width:138px" title="结束日期" data-testid="consent-to" />
          <button type="button" class="btn btn-sm btn-primary" data-testid="consent-search-btn" @click="applyFilters">筛选</button>
          <button type="button" class="btn btn-sm btn-secondary" data-testid="consent-reset-btn" @click="resetFilters">重置</button>
        </div>
      </div>

      <div v-if="refreshError" class="dec-alert dec-alert-warn" style="margin:12px 20px 0" data-testid="consents-refresh-error">
        <span style="flex:1">{{ refreshError }}</span>
        <button type="button" class="btn-link" @click="load()">重试</button>
      </div>

      <div v-if="loading" data-testid="consents-loading" style="padding:20px">
        <div v-for="i in 4" :key="i" class="skeleton" style="height:46px;margin-bottom:10px"></div>
      </div>

      <div v-else-if="loadError" class="empty-state" data-testid="consents-load-error">
        <div style="font-size:15px;font-weight:600;margin-bottom:8px">同意记录加载失败</div>
        <div class="hint" style="margin:0 auto 8px">{{ loadError }}</div>
        <button type="button" class="btn btn-primary" data-testid="consents-retry-btn" @click="load(true)">重新加载</button>
      </div>

      <div v-else-if="!items.length" class="empty-state" data-testid="consents-empty">
        <div style="font-size:15px;font-weight:600;margin-bottom:8px">暂无符合条件的同意记录</div>
        <div class="hint" style="margin-bottom:14px">可调整筛选条件；小程序用户勾选同意或重新同意后会实时写入，重复提交不会产生重复记录。</div>
        <button type="button" class="btn btn-secondary" @click="resetFilters">清除筛选</button>
      </div>

      <table v-else class="dec-table" data-testid="consents-table">
        <thead>
          <tr><th>用户</th><th>文档类型</th><th>文档版本</th><th>同意时间</th><th>IP</th><th>来源</th></tr>
        </thead>
        <tbody>
          <tr v-for="row in items" :key="row.id" :data-consent-id="row.id" data-testid="consent-row">
            <td>
              <div style="font-weight:600">{{ row.nickname || `用户 ${row.user_no || row.user_id}` }}</div>
              <div class="hint">{{ row.phone_masked || '—' }} · {{ row.user_no || `#${row.user_id}` }}</div>
            </td>
            <td><span class="chip" :class="row.doc_type === 'agreement' ? 'chip-blue' : 'chip-green'">{{ docLabel(row.doc_type) }}</span></td>
            <td class="num" style="font-weight:600" data-testid="consent-version-cell">{{ row.version_no }}</td>
            <td class="num" style="font-size:12px">{{ formatFullTime(row.agreed_at) }}</td>
            <td class="num">{{ row.ip }}</td>
            <td><span class="chip chip-gray" data-testid="consent-source-cell">{{ row.source }}</span></td>
          </tr>
        </tbody>
      </table>

      <div v-if="!loading && !loadError" class="dec-pager" data-testid="consents-pager">
        <span class="num" style="margin-right:auto">第 {{ page }} / {{ totalPages }} 页 · 每页 {{ pageSize }} 条</span>
        <button type="button" class="btn btn-sm btn-secondary" :disabled="page <= 1 || loading" data-testid="consent-prev" @click="page--; load()">上一页</button>
        <button type="button" class="btn btn-sm btn-secondary" :disabled="page >= totalPages || loading" data-testid="consent-next" @click="page++; load()">下一页</button>
      </div>
    </div>
  </section>
</template>
