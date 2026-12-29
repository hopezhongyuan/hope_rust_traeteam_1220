<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import Icon from '../components/Icon.vue';
import TagFormModal from '../components/tag/TagFormModal.vue';
import TagMembersDrawer from '../components/tag/TagMembersDrawer.vue';
import TagMergeModal from '../components/tag/TagMergeModal.vue';
import TagDeleteModal from '../components/tag/TagDeleteModal.vue';
import { listTags, recalculateTag, type TagDetail, type TagListStats, type TagMergeResponse } from '../api/tags';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatBeijingDateTime } from '../utils/format';
import {
  TAG_LAYER_OPTIONS,
  TAG_STATUS_OPTIONS,
  TAG_TOTAL_LIMIT,
  formatTagError,
  tagLayerClass,
  tagLayerLabel,
  tagStatusChipClass,
  tagStatusLabel,
} from '../utils/tag';

const pageSize = 20;
const filters = reactive({ keyword: '', layer: '', status: '' });
const appliedFilters = reactive({ keyword: '', layer: '', status: '' });
const page = ref(1);
const total = ref(0);
const items = ref<TagDetail[]>([]);
const stats = ref<TagListStats>({ total: 0, enabled: 0, auto: 0, manual: 0, covered_users: 0 });
const loading = ref(true);
const loadError = ref('');

const formOpen = ref(false);
const editingTag = ref<TagDetail | null>(null);
const membersTag = ref<TagDetail | null>(null);
const mergeSource = ref<TagDetail | null>(null);
const deleteTarget = ref<TagDetail | null>(null);
const recalculatingId = ref<number | null>(null);

const notice = reactive({ text: '', kind: 'green' as 'green' | 'blue' });

const canManage = computed(() => session.hasPermission('tag:manage'));
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / pageSize)));
const tableState = computed(() => {
  if (loading.value && !items.value.length) return 'loading';
  if (!items.value.length && loadError.value) return 'error';
  if (!items.value.length) return 'empty';
  return 'success';
});
const pageNumbers = computed(() => {
  const pages: number[] = [];
  for (let i = 1; i <= totalPages.value && i <= 7; i++) pages.push(i);
  return pages;
});

onMounted(() => {
  void loadList();
});

async function loadList(): Promise<void> {
  loading.value = true;
  loadError.value = '';
  try {
    const res = await listTags({
      keyword: appliedFilters.keyword,
      layer: appliedFilters.layer,
      status: appliedFilters.status,
      page: page.value,
      page_size: pageSize,
    });
    items.value = res.items;
    total.value = res.total;
    stats.value = res.stats;
  } catch (err) {
    loadError.value = formatTagError(err, '标签列表加载失败');
  } finally {
    loading.value = false;
  }
}

function applyFilters(): void {
  appliedFilters.keyword = filters.keyword;
  appliedFilters.layer = filters.layer;
  appliedFilters.status = filters.status;
  page.value = 1;
  void loadList();
}

function resetFilters(): void {
  filters.keyword = '';
  filters.layer = '';
  filters.status = '';
  applyFilters();
}

function goPage(target: number): void {
  if (loading.value || target < 1 || target > totalPages.value || target === page.value) return;
  page.value = target;
  void loadList();
}

function openCreate(): void {
  if (!canManage.value) return;
  editingTag.value = null;
  formOpen.value = true;
}

function openEdit(row: TagDetail): void {
  if (!canManage.value || row.status === 'merged') return;
  editingTag.value = row;
  formOpen.value = true;
}

function onSaved(payload: { tag: TagDetail; ruleChanged: boolean; recalculated: boolean }): void {
  formOpen.value = false;
  const { tag, ruleChanged, recalculated } = payload;
  if (recalculated) {
    notice.kind = 'blue';
    notice.text = `已保存「${tag.name}」${ruleChanged ? '（规则已更新）' : ''}并已即时重算，当前人数 ${tag.member_count} 人，规则版本 v${tag.rule_version}。`;
    showToast(`已保存「${tag.name}」并已即时重算`);
  } else {
    notice.kind = 'green';
    notice.text = `已保存标签「${tag.name}」并刷新列表（当前 ${tag.member_count} 人，状态：${tagStatusLabel(tag.status)}）。`;
    showToast(`已保存「${tag.name}」`);
  }
  void loadList();
}

function openMembers(row: TagDetail): void {
  membersTag.value = row;
}

function openMerge(row: TagDetail): void {
  if (!canManage.value) return;
  mergeSource.value = row;
}

function onMerged(result: TagMergeResponse): void {
  mergeSource.value = null;
  notice.kind = 'blue';
  notice.text = `合并完成：源标签 #${result.source_tag_id} 已置为已合并，实际新增 ${result.added_count} 人并入目标 #${result.target_tag_id}，目标现共 ${result.target_member_count_after} 人。`;
  showToast('标签合并完成，源标签已置为只读');
  void loadList();
}

function onDeleted(deleted: TagDetail): void {
  deleteTarget.value = null;
  notice.kind = 'green';
  notice.text = `标签「${deleted.name}」已软删除，名称可再次使用，成员与审计日志保留。`;
  showToast(`已删除标签「${deleted.name}」`);
  void loadList();
}

async function runRecalculate(row: TagDetail): Promise<void> {
  if (!canManage.value || recalculatingId.value) return;
  recalculatingId.value = row.id;
  try {
    const updated = await recalculateTag(row.id);
    notice.kind = updated.last_run_status === 'failed' ? 'green' : 'blue';
    notice.text = updated.last_run_status === 'failed'
      ? `「${row.name}」重算失败：${updated.last_run_error || '未知原因'}，成员保持上次成功结果。`
      : `已手动重算「${row.name}」，当前人数 ${updated.member_count} 人。`;
    await loadList();
  } catch (err) {
    loadError.value = formatTagError(err, '手动重算失败');
  } finally {
    recalculatingId.value = null;
  }
}
</script>

<template>
  <section class="page" data-testid="user-tag-list-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="tag-refresh-btn" @click="loadList">
        <Icon name="refresh" :size="14" />刷新
      </button>
      <button v-if="canManage" type="button" class="btn btn-primary" data-testid="tag-create-btn" @click="openCreate">
        <Icon name="plus" :size="14" />新建标签
      </button>
    </Teleport>

    <div class="tg-stat-grid" data-testid="tag-stats">
      <div class="u-stat">
        <div class="u-stat-label">标签总数</div>
        <div class="u-stat-value" data-testid="tag-stat-total">{{ stats.total.toLocaleString('en-US') }}<small>/ {{ TAG_TOTAL_LIMIT }}</small></div>
        <div class="u-stat-sub">全局上限 {{ TAG_TOTAL_LIMIT }} 个（含停用与已合并，不含已删除）</div>
      </div>
      <div class="u-stat">
        <div class="u-stat-label">启用</div>
        <div class="u-stat-value" data-testid="tag-stat-enabled">{{ stats.enabled.toLocaleString('en-US') }}<small>个</small></div>
        <div class="u-stat-sub">启用的标签参与筛选与重算</div>
      </div>
      <div class="u-stat">
        <div class="u-stat-label">自动</div>
        <div class="u-stat-value" data-testid="tag-stat-auto">{{ stats.auto.toLocaleString('en-US') }}<small>个</small></div>
        <div class="u-stat-sub">手工标签 {{ stats.manual }} 个（仅人工打标）</div>
      </div>
      <div class="u-stat">
        <div class="u-stat-label">覆盖人数</div>
        <div class="u-stat-value" data-testid="tag-stat-covered">{{ stats.covered_users.toLocaleString('en-US') }}<small>人</small></div>
        <div class="u-stat-sub">未软删且未合并标签覆盖的去重用户数</div>
      </div>
    </div>

    <div class="card" style="margin-bottom:14px">
      <div class="card-body" style="padding:14px 20px">
        <form class="tg-filter" data-testid="tag-filter-form" @submit.prevent="applyFilters">
          <div class="field">
            <label>关键词</label>
            <div class="u-input-affix">
              <Icon name="search" :size="15" />
              <input v-model="filters.keyword" class="input" placeholder="按标签名称模糊搜索" data-testid="tag-filter-keyword" />
            </div>
          </div>
          <div class="field">
            <label>层级</label>
            <select v-model="filters.layer" class="select" data-testid="tag-filter-layer">
              <option value="">全部层</option>
              <option v-for="l in TAG_LAYER_OPTIONS" :key="l.value" :value="l.value">{{ l.label }}</option>
            </select>
          </div>
          <div class="field">
            <label>状态</label>
            <select v-model="filters.status" class="select" data-testid="tag-filter-status">
              <option value="">全部状态</option>
              <option v-for="s in TAG_STATUS_OPTIONS" :key="s.value" :value="s.value">{{ s.label }}</option>
            </select>
          </div>
          <div style="display:flex;gap:8px">
            <button type="submit" class="btn btn-primary" data-testid="tag-filter-submit">查询</button>
            <button type="button" class="btn btn-secondary" data-testid="tag-filter-reset" @click="resetFilters">重置</button>
          </div>
        </form>
      </div>
    </div>

    <div v-if="notice.text" class="tg-save-banner" :class="`is-${notice.kind}`" data-testid="tag-save-notice" role="status">
      <Icon name="check" :size="14" />
      <span>{{ notice.text }}</span>
      <button type="button" class="btn-link" style="margin-left:auto" aria-label="关闭提示" @click="notice.text = ''">关闭</button>
    </div>

    <div v-if="canManage && items.length" class="tg-perm-hint">当前具备 tag:manage 权限，可管理标签与规则；成员移除需 tag:assign 权限。</div>
    <div v-else class="tg-perm-hint">当前仅查看标签列表（{{ canManage ? '具备管理权限' : '未授予 tag:manage，不渲染编辑/合并/删除按钮' }}）。</div>

    <div class="card">
      <div class="u-list-toolbar">
        <div class="u-list-count" data-testid="tag-list-count">共 <b>{{ total.toLocaleString('en-US') }}</b> 个标签</div>
        <span class="hint">上限 100 / 单用户 20 / 名称全局唯一 · 被优惠券引用禁止删除或作为合并源</span>
      </div>

      <div v-if="loadError && items.length" class="u-ledger-error-bar" data-testid="tag-list-refresh-error" @click="loadList">
        <span>刷新失败：{{ loadError }}（已保留当前列表，点击重试）</span>
        <Icon name="refresh" :size="13" />
      </div>

      <div v-if="tableState === 'loading'" class="tbl-wrap" data-state="loading" data-testid="tag-list-loading">
        <table class="tbl">
          <thead><tr><th>名称</th><th>层级</th><th>产生方式</th><th>规则摘要</th><th>当前人数</th><th>最近重算</th><th>状态</th><th>操作</th></tr></thead>
          <tbody>
            <tr v-for="i in 6" :key="i"><td colspan="8"><div class="skeleton" style="height:24px;width:100%"></div></td></tr>
          </tbody>
        </table>
      </div>

      <div v-else-if="tableState === 'error'" class="empty-state" data-state="error" data-testid="tag-list-error">
        <div class="empty-icon" style="color:var(--red);background:var(--red-soft)"><Icon name="lock" :size="28" /></div>
        <div class="empty-title">标签列表加载失败</div>
        <div class="empty-desc" style="max-width:680px">{{ loadError }}</div>
        <button type="button" class="btn btn-primary" data-testid="tag-list-retry-btn" @click="loadList">重新加载</button>
      </div>

      <div v-else-if="tableState === 'empty'" class="empty-state" data-state="empty" data-testid="tag-list-empty">
        <div class="empty-icon"><Icon name="tag" :size="28" /></div>
        <div class="empty-title">{{ appliedFilters.keyword || appliedFilters.layer || appliedFilters.status ? '未找到匹配的标签' : '暂无用户标签' }}</div>
        <div class="empty-desc">可调整层级、状态或关键词筛选；手工层标签用于运营人工打标。</div>
        <div style="display:flex;gap:8px;justify-content:center">
          <button type="button" class="btn btn-secondary" @click="resetFilters">重置筛选</button>
          <button v-if="canManage" type="button" class="btn btn-primary" data-testid="tag-empty-create-btn" @click="openCreate">新建标签</button>
        </div>
      </div>

      <div v-else class="tbl-wrap" data-state="success">
        <table class="tbl" data-testid="tag-table">
          <thead>
            <tr>
              <th style="width:180px">名称</th>
              <th style="width:76px">层级</th>
              <th style="width:90px">产生方式</th>
              <th>规则摘要</th>
              <th class="th-right" style="width:86px">当前人数</th>
              <th style="width:120px">最近重算</th>
              <th style="width:88px">状态</th>
              <th class="th-right" style="width:230px">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="row in items" :key="row.id" :data-tag-id="row.id" :data-status="row.status" :data-layer="row.layer" :data-testid="`tag-row-${row.id}`">
              <td>
                <div class="cell-name" data-testid="tag-row-name">{{ row.name }}</div>
                <div v-if="row.description" class="cell-sub" :title="row.description">{{ row.description }}</div>
                <div v-else-if="row.status === 'merged' && row.merged_into" class="cell-sub">已并入目标 #{{ row.merged_into }}</div>
              </td>
              <td><span class="tg-layer-chip" :class="tagLayerClass(row.layer)" data-testid="tag-row-layer">{{ tagLayerLabel(row.layer) }}</span></td>
              <td style="font-size:12px">{{ row.layer === 'manual' ? '手动' : '自动规则' }}</td>
              <td>
                <div class="tg-summary-cell" :title="row.rule_summary || ''">
                  {{ row.rule_summary || (row.layer === 'manual' ? '—（人工打标 / 移除）' : '—') }}
                </div>
                <div v-if="row.last_run_status === 'failed'" class="tg-fail-text" :title="row.last_run_error || ''">重算失败：{{ row.last_run_error || '服务端未返回原因' }}</div>
              </td>
              <td class="td-right num" style="font-weight:600" data-testid="tag-row-count">{{ row.member_count.toLocaleString('en-US') }}</td>
              <td class="muted num" style="font-size:12px" data-testid="tag-row-last-run">{{ formatBeijingDateTime(row.last_run_at) }}</td>
              <td>
                <span :class="tagStatusChipClass(row.status)" data-testid="tag-row-status"><span class="dot"></span>{{ tagStatusLabel(row.status) }}</span>
              </td>
              <td class="td-right">
                <div class="row-actions" style="justify-content:flex-end;flex-wrap:wrap">
                  <button type="button" class="btn-link" :data-testid="`tag-members-btn-${row.id}`" @click="openMembers(row)">成员</button>
                  <template v-if="canManage && row.status !== 'merged'">
                    <button type="button" class="btn-link" :data-testid="`tag-edit-btn-${row.id}`" @click="openEdit(row)">编辑</button>
                    <button
                      v-if="row.status === 'enabled'"
                      type="button"
                      class="btn-link"
                      :data-testid="`tag-merge-btn-${row.id}`"
                      @click="openMerge(row)"
                    >
                      合并
                    </button>
                    <button type="button" class="btn-link danger" :data-testid="`tag-delete-btn-${row.id}`" @click="deleteTarget = row">删除</button>
                    <button
                      v-if="row.layer !== 'manual' && row.last_run_status === 'failed'"
                      type="button"
                      class="btn-link"
                      :disabled="recalculatingId === row.id"
                      :data-testid="`tag-recalc-btn-${row.id}`"
                      @click="runRecalculate(row)"
                    >
                      重新重算
                    </button>
                  </template>
                  <span v-else-if="row.status === 'merged'" class="hint">只读</span>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div v-if="tableState === 'success'" class="pager">
        <span>共 {{ total.toLocaleString('en-US') }} 条 · 每页 {{ pageSize }} 条</span>
        <div class="pager-pages">
          <button type="button" class="pg" aria-label="上一页" :disabled="loading || page <= 1" @click="goPage(page - 1)"><Icon name="back" :size="12" /></button>
          <button
            v-for="p in pageNumbers"
            :key="p"
            type="button"
            class="pg num"
            :class="{ 'is-active': p === page }"
            :disabled="loading"
            @click="goPage(p)"
          >
            {{ p }}
          </button>
          <button type="button" class="pg" aria-label="下一页" :disabled="loading || page >= totalPages" @click="goPage(page + 1)"><Icon name="chev" :size="12" /></button>
        </div>
      </div>
      <div class="u-card-foot">上限 100（含停用，不含已删）/ 单用户 20 / 名称 trim 后全局唯一；规则保存与重新启用自动标签即时重算，每日 03:00（北京时间）全量兜底。注册渠道字段本期不可用。</div>
    </div>

    <TagFormModal :open="formOpen" :tag="editingTag" @close="formOpen = false" @saved="onSaved" />
    <TagMembersDrawer :open="Boolean(membersTag)" :tag="membersTag" @close="membersTag = null" @changed="loadList" />
    <TagMergeModal :open="Boolean(mergeSource)" :source="mergeSource" @close="mergeSource = null" @merged="onMerged" />
    <TagDeleteModal :open="Boolean(deleteTarget)" :tag="deleteTarget" @close="deleteTarget = null" @deleted="onDeleted" />
  </section>
</template>
