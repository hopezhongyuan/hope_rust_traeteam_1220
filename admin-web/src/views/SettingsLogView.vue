<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import Icon from '../components/Icon.vue';
import { getLog, listLogs } from '../api/settings';
import type { OperationLogDetail, OperationLogItem } from '../api/types';
import { formatFullTime } from '../utils/format';
import { route } from '../router';
import { session } from '../stores/session';
import {
  actionLabel,
  defaultLogDateRange,
  LOG_MODULE_OPTIONS,
  logDiffRows,
  logFieldLabel,
  logObjectDisplay,
  moduleLabel,
} from '../utils/settings';

import { sanitizeMerchantMessage } from '../utils/merchantError';
const initialDateRange = defaultLogDateRange();

const filters = reactive({
  actor: '',
  module: route.query.module || '',
  result: '',
  from: initialDateRange.from,
  to: initialDateRange.to,
});

const items = ref<OperationLogItem[]>([]);
const total = ref(0);
const page = ref(1);
const pageSize = 20;
const loading = ref(false);
const loadError = ref('');
const retentionNotice = ref('');

const drawerOpen = ref(false);
const detailLoading = ref(false);
const detailError = ref('');
const detail = ref<OperationLogDetail | null>(null);
const detailRawCreatedAt = computed(() => detail.value?.created_at || '—');

const totalPages = computed(() => Math.max(1, Math.ceil(total.value / pageSize)));
const diffRows = computed(() => (detail.value ? logDiffRows(detail.value.before_json, detail.value.after_json) : []));

onMounted(() => {
  void loadList();
});

async function loadList(): Promise<void> {
  loading.value = true;
  loadError.value = '';
  try {
    const res = await listLogs({
      actor: filters.actor.trim() || undefined,
      module: filters.module || undefined,
      result: filters.result || undefined,
      from: filters.from || undefined,
      to: filters.to || undefined,
      page: page.value,
      page_size: pageSize,
    });
    items.value = res.items;
    total.value = res.total;
    retentionNotice.value = res.retention_notice || '';
  } catch (err) {
    loadError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '日志加载失败') : '日志加载失败';
  } finally {
    loading.value = false;
  }
}

function applyFilters(): void {
  page.value = 1;
  void loadList();
}

function resetFilters(): void {
  filters.actor = '';
  filters.module = '';
  filters.result = '';
  const range = defaultLogDateRange();
  filters.from = range.from;
  filters.to = range.to;
  applyFilters();
}

function goPage(next: number): void {
  if (next < 1 || next > totalPages.value || next === page.value) return;
  page.value = next;
  void loadList();
}

async function openDetail(id: number): Promise<void> {
  drawerOpen.value = true;
  detailLoading.value = true;
  detailError.value = '';
  detail.value = null;
  try {
    detail.value = await getLog(id);
  } catch (err) {
    detailError.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '详情加载失败') : '详情加载失败';
  } finally {
    detailLoading.value = false;
  }
}

function closeDrawer(): void {
  drawerOpen.value = false;
}
</script>

<template>
  <section class="page" data-testid="settings-log-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="log-refresh-btn" @click="loadList()">
        <Icon name="refresh" :size="14" />刷新
      </button>
    </Teleport>
<div v-if="filters.module === 'platform'" class="chip chip-blue" style="margin-top:6px" data-testid="log-module-platform-chip">当前模块筛选：平台参数</div>
    <div class="notice" style="margin-bottom:16px" data-testid="log-append-only-notice">
      <Icon name="lock" :size="14" />
      <span>日志不可修改删除，保留 1 年。</span>
    </div>

    <div class="card">
      <div class="filter-bar" style="border-bottom:1px solid var(--line)">
        <div class="field is-grow">
          <label>操作人</label>
          <input v-model="filters.actor" class="input" placeholder="姓名 / 角色名" data-testid="log-filter-actor" @keyup.enter="applyFilters" />
        </div>
        <div class="field">
          <label>模块</label>
          <select v-model="filters.module" class="select" data-testid="log-filter-module">
            <option value="">全部模块</option>
            <option v-for="opt in LOG_MODULE_OPTIONS" :key="opt.value" :value="opt.value">{{ opt.label }}</option>
          </select>
        </div>
        <div class="field">
          <label>结果</label>
          <select v-model="filters.result" class="select" data-testid="log-filter-result">
            <option value="">全部结果</option>
            <option value="1">成功</option>
            <option value="0">失败</option>
          </select>
        </div>
        <div class="field">
          <label>开始日期</label>
          <input v-model="filters.from" type="date" class="input" data-testid="log-filter-from" />
        </div>
        <div class="field">
          <label>结束日期</label>
          <input v-model="filters.to" type="date" class="input" data-testid="log-filter-to" />
        </div>
        <div style="display:flex;gap:8px">
          <button type="button" class="btn btn-primary" data-testid="log-filter-submit" @click="applyFilters">查询</button>
          <button type="button" class="btn btn-secondary" data-testid="log-filter-reset" @click="resetFilters">重置</button>
        </div>
      </div>

      <div v-if="retentionNotice" class="notice notice-amber" style="margin:14px 20px 0" data-testid="log-retention-notice">
        <Icon name="clock" :size="14" /><span>{{ retentionNotice }}（操作日志仅在线保留近 1 年）</span>
      </div>

      <div v-if="loadError" class="alert-banner" data-testid="log-load-error">
        <Icon name="alert" :size="14" /><span>{{ loadError }}</span>
        <button type="button" class="btn-link" style="margin-left:auto" @click="loadList">重试</button>
      </div>

      <div v-if="loading" class="card-body" data-testid="log-loading">
        <div v-for="i in 8" :key="i" class="skeleton" style="height:38px;margin-bottom:8px"></div>
      </div>

      <div v-else-if="items.length === 0" class="empty-state" data-testid="log-empty">
        <div class="empty-icon"><Icon name="doc" :size="28" /></div>
        <div class="empty-title">该时间范围内暂无操作日志</div>
        <div class="empty-desc">日志在线保留近 1 年，更早的记录无法查询</div>
        <button type="button" class="btn btn-secondary" @click="resetFilters">恢复近 7 天查询</button>
      </div>

      <div v-else class="tbl-wrap">
        <table class="tbl" data-testid="log-table">
          <thead>
            <tr>
              <th style="width:150px">时间</th>
              <th style="width:160px">操作人</th>
              <th style="width:110px">模块</th>
              <th style="width:160px">动作</th>
              <th>操作对象</th>
              <th style="width:130px">结果</th>
              <th style="width:110px">IP</th>
              <th style="width:64px" class="sticky-right sticky-right-edge">详情</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="item in items" :key="item.id" :data-log-id="item.id">
              <td class="num" style="font-size:12px">{{ formatFullTime(item.created_at) }}</td>
              <td>
                <div>{{ item.actor_name || '系统' }}</div>
                <div class="cell-sub">{{ item.actor_role || '—' }}</div>
              </td>
              <td>
                <div>{{ moduleLabel(item.module) }}</div>
              </td>
              <td>
                <div>{{ actionLabel(item.action) }}</div>
              </td>
              <td>
                <div>{{ logObjectDisplay(item) }}</div>
              </td>
              <td>
                <span class="chip" :class="item.result === 1 ? 'chip-green' : 'chip-red'">
                  {{ item.result === 1 ? '成功' : '失败' }}
                </span>
              </td>
              <td class="mono" style="font-size:12px">{{ item.ip || '—' }}</td>
              <td class="sticky-right sticky-right-edge">
                <button type="button" class="btn-link log-detail-btn" data-action="detail" :data-log-id="item.id" @click="openDetail(item.id)">详情</button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div class="table-foot">
        <span>共 <b class="num">{{ total }}</b> 条日志 · 默认近 7 天倒序 · 第 <b class="num">{{ page }}</b> / {{ totalPages }} 页</span>
        <div style="display:flex;gap:8px">
          <button type="button" class="btn btn-sm btn-secondary" :disabled="page <= 1 || loading" data-testid="log-prev-page" @click="goPage(page - 1)">上一页</button>
          <button type="button" class="btn btn-sm btn-secondary" :disabled="page >= totalPages || loading" data-testid="log-next-page" @click="goPage(page + 1)">下一页</button>
        </div>
      </div>
    </div>

    <!-- 只读详情抽屉 -->
    <template v-if="drawerOpen">
      <div class="drawer-mask" data-testid="log-drawer-mask" @click="closeDrawer"></div>
      <aside v-focus-trap="closeDrawer" class="drawer" role="dialog" aria-modal="true" aria-label="操作日志只读详情" data-readonly="true" data-testid="log-detail-drawer">
        <div class="drawer-head">
          <div>
            <div class="dialog-title">操作日志详情</div>
            <div class="dialog-sub">只读视图，日志不可修改或删除</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭详情" data-testid="log-drawer-close" @click="closeDrawer">
            <Icon name="close" :size="12" />
          </button>
        </div>
        <div class="drawer-body">
          <div v-if="detailLoading" class="skeleton" style="height:280px"></div>
          <div v-else-if="detailError" class="auth-error" data-testid="log-detail-error"><Icon name="alert" :size="14" /><span>{{ detailError }}</span></div>
          <template v-else-if="detail">
            <div class="drawer-section">
              <div class="drawer-section-title">基本信息</div>
              <div class="kv-grid">
                <span class="kv-key">结果</span>
                <span class="kv-val">
                  <span class="chip" :class="detail.result === 1 ? 'chip-green' : 'chip-red'">{{ detail.result === 1 ? '成功' : '失败' }}</span>
                </span>
                <span class="kv-key">操作人</span>
                <span class="kv-val">{{ detail.actor_name || '系统' }}</span>
                <span class="kv-key">操作人角色</span><span class="kv-val" data-testid="log-detail-role-snapshot">{{ detail.actor_role || '—' }}</span>
                <span class="kv-key">模块 / 动作</span><span class="kv-val">{{ moduleLabel(detail.module) }} · {{ actionLabel(detail.action) }}</span>
                <span class="kv-key">操作对象</span>
                <span class="kv-val">{{ logObjectDisplay(detail) }}</span>
                <span class="kv-key">来源 IP</span><span class="kv-val mono">{{ detail.ip || '—' }}</span>
                <span class="kv-key">发生时间</span><span class="kv-val num">{{ formatFullTime(detail.created_at) }}</span>
              </div>
              <details v-if="session.isSuperAdmin" class="tech-details">
                <summary>技术详情</summary>
                <div class="tech-details-body">
                  <div class="kv-grid">
                    <span class="kv-key">日志 ID</span><span class="kv-val num">#{{ detail.id }}</span>
                    <span class="kv-key">错误码</span><span class="kv-val mono">{{ detail.error_code || '—' }}</span>
                    <span class="kv-key">操作人 ID</span><span class="kv-val num">{{ detail.actor_id ?? '—' }}</span>
                    <span class="kv-key">原始模块 / 动作</span><span class="kv-val mono">{{ detail.module }} / {{ detail.action }}</span>
                    <span class="kv-key">对象类型 / ID</span><span class="kv-val mono">{{ detail.object_type }} / {{ detail.object_id ?? '—' }}</span>
                    <span class="kv-key">发生时间（原始）</span><span class="kv-val mono">{{ detailRawCreatedAt }}</span>
                    <span class="kv-key">变更字段名</span><span class="kv-val mono">{{ diffRows.map((row) => row.key).join('、') || '—' }}</span>
                    <span class="kv-key">请求 ID</span><span class="kv-val mono" data-testid="log-detail-request-id">{{ detail.request_id || '—' }}</span>
                    <span class="kv-key">User-Agent</span><span class="kv-val">{{ detail.user_agent || '—' }}</span>
                  </div>
                </div>
              </details>
            </div>

            <div class="drawer-section">
              <div class="drawer-section-title">前后值差异摘要（仅变更字段）</div>
              <table v-if="diffRows.length > 0" class="diff-table" data-testid="log-diff-table">
                <thead>
                  <tr><th style="width:28%">字段</th><th style="width:36%">变更前</th><th style="width:36%">变更后</th></tr>
                </thead>
                <tbody>
                  <tr v-for="row in diffRows" :key="row.key">
                    <td>{{ logFieldLabel(row.key) }}</td>
                    <td class="diff-cell-before num" :class="{ 'is-changed': row.changed }">{{ row.beforeText }}</td>
                    <td class="diff-cell-after num" :class="{ 'is-changed': row.changed }">{{ row.afterText }}</td>
                  </tr>
                </tbody>
              </table>
              <div v-else class="readonly-line" data-testid="log-diff-empty">本条记录没有字段变更摘要（如登录失败或退出等事件）。</div>
              <p class="hint" style="margin:8px 0 0">红底为变更前旧值，绿底为变更后新值；密码、密钥、哈希与密文永不记录（敏感字段仅显示「已隐藏」）。</p>
            </div>
          </template>
        </div>
        <div class="dialog-foot" style="justify-content:space-between">
          <span class="hint">只读记录，不可编辑或删除</span>
          <button type="button" class="btn btn-secondary" data-testid="log-drawer-ok" @click="closeDrawer">关闭</button>
        </div>
      </aside>
    </template>
  </section>
</template>
