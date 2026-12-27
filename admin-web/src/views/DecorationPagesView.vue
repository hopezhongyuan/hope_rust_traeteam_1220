<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import DecoSectionNav from '../components/decoration/DecoSectionNav.vue';
import PublishPageDialog from '../components/decoration/PublishPageDialog.vue';
import VersionsDialog from '../components/decoration/VersionsDialog.vue';
import {
  decorationApi,
  type DecoBlock,
  type PagePublishResponse,
  type PageSummary,
} from '../api/decoration';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatShortTime } from '../utils/format';
import {
  MAX_PAGES,
  cloneBlocks,
  describeDecorationError,
  pageStatusChipClass,
  pageStatusLabel,
} from '../utils/decoration';

const items = ref<PageSummary[]>([]);
const total = ref(0);
const page = ref(1);
const pageSize = 20;
const statusFilter = ref(String(route.query.status || ''));
const keyword = ref('');
const loading = ref(false);
const refreshing = ref(false);
const loadError = ref('');
const refreshError = ref('');
const actionError = ref('');
const actionInfo = ref('');

const showCreate = ref(route.query.openCreate === '1');
const newName = ref('');
const initialMode = ref<'blank' | 'copy_home'>('blank');
const creating = ref(false);
const createError = ref('');

const publishOpen = ref(false);
const publishPage = ref<PageSummary | null>(null);
const publishBlocks = ref<DecoBlock[]>([]);
const publishLoadingId = ref<number | null>(null);

const versionsOpen = ref(false);
const versionsPageId = ref<number | null>(null);

const offlineTarget = ref<PageSummary | null>(null);
const offlineLoading = ref(false);
const offlineError = ref('');

const deleteTarget = ref<PageSummary | null>(null);
const deleteLoading = ref(false);
const deleteError = ref('');

const canEdit = computed(() => session.hasPermission('decoration:edit'));
const canPublish = computed(() => session.hasPermission('decoration:publish'));
const atPageLimit = computed(() => total.value >= MAX_PAGES);

async function load(initial = false): Promise<void> {
  if (initial) loading.value = true;
  else refreshing.value = true;
  loadError.value = '';
  refreshError.value = '';
  try {
    const res = await decorationApi.listPages({
      status: statusFilter.value || undefined,
      keyword: keyword.value.trim() || undefined,
      page: page.value,
      page_size: pageSize,
    });
    items.value = res.items;
    total.value = res.total;
    page.value = res.page;
  } catch (err) {
    const info = describeDecorationError(err, '页面列表加载失败');
    if (initial || !items.value.length) loadError.value = info.banner;
    else refreshError.value = `刷新失败，已保留当前列表：${info.banner}`;
  } finally {
    loading.value = false;
    refreshing.value = false;
  }
}

function setStatus(s: string): void {
  statusFilter.value = s;
  page.value = 1;
  void load();
}

function openCreate(): void {
  newName.value = '';
  initialMode.value = 'blank';
  createError.value = '';
  showCreate.value = true;
}

async function submitCreate(): Promise<void> {
  if (creating.value) return;
  createError.value = '';
  const name = newName.value.trim();
  if (!name) {
    createError.value = '页面名称必填';
    return;
  }
  if (Array.from(name).length > 30) {
    createError.value = '页面名称不能超过 30 字';
    return;
  }
  creating.value = true;
  try {
    const created = await decorationApi.createPage(name);
    if (initialMode.value === 'copy_home') {
      try {
        const list = await decorationApi.listPages({ page_size: 50 });
        const home = list.items.find((it) => it.is_home);
        if (home) {
          const homeDetail = await decorationApi.getPage(home.id);
          await decorationApi.updatePage(created.id, { blocks: cloneBlocks(homeDetail.blocks), autosave: false });
        }
      } catch (err) {
        showToast(`已创建空白页，但复制首页结构失败：${describeDecorationError(err).message}`);
      }
    }
    showCreate.value = false;
    showToast(`已创建草稿「${created.name}」，发布后小程序才可访问`);
    navigate('/admin/decoration/edit', { id: created.id });
  } catch (err) {
    createError.value = describeDecorationError(err, '新建页面失败').banner;
  } finally {
    creating.value = false;
  }
}

async function openPublish(row: PageSummary): Promise<void> {
  actionError.value = '';
  actionInfo.value = '';
  publishLoadingId.value = row.id;
  try {
    const detail = await decorationApi.getPage(row.id);
    publishPage.value = detail;
    publishBlocks.value = cloneBlocks(detail.blocks);
    publishOpen.value = true;
  } catch (err) {
    actionError.value = describeDecorationError(err).banner;
  } finally {
    publishLoadingId.value = null;
  }
}

function openVersions(row: PageSummary): void {
  versionsPageId.value = row.id;
  versionsOpen.value = true;
}

function onPublished(res: PagePublishResponse): void {
  if (!res.idempotent) showToast(`已发布 v${res.version_no}（${res.block_count} 个区块），小程序立即生效`);
  void load();
}

function onRolledback(res: PagePublishResponse): void {
  showToast(`回滚完成：已生成新版本 v${res.version_no} 并立即上线`);
  void load();
}

async function confirmOffline(): Promise<void> {
  if (!offlineTarget.value || offlineLoading.value) return;
  offlineLoading.value = true;
  offlineError.value = '';
  try {
    await decorationApi.offlinePage(offlineTarget.value.id);
    showToast(`「${offlineTarget.value.name}」已下线，小程序不可访问，历史版本保留`);
    offlineTarget.value = null;
    void load();
  } catch (err) {
    offlineError.value = describeDecorationError(err).banner;
  } finally {
    offlineLoading.value = false;
  }
}

async function confirmDelete(): Promise<void> {
  if (!deleteTarget.value || deleteLoading.value) return;
  deleteLoading.value = true;
  deleteError.value = '';
  try {
    await decorationApi.deletePage(deleteTarget.value.id);
    showToast(`已删除「${deleteTarget.value.name}」并解除其素材引用`);
    deleteTarget.value = null;
    void load();
  } catch (err) {
    deleteError.value = describeDecorationError(err).banner;
  } finally {
    deleteLoading.value = false;
  }
}

function publishedTimeText(row: PageSummary): string {
  const iso = row.published_at || row.last_published_at;
  return iso ? `v${row.published_version_no ?? '—'} · ${formatShortTime(iso)}` : '未发布';
}

onMounted(() => {
  void load(true);
});
</script>

<template>
  <section class="page" data-testid="pages-page">
    <div class="page-head">
      <div>
        <h2 class="page-title">微页面</h2>
        <p class="page-sub">共 {{ total }} 个页面（上限 20 含首页）· 草稿与发布两态，每页保留最近 5 个版本；未发布页面在小程序返回 404 不可访问。</p>
      </div>
      <div class="page-actions">
        <a class="btn btn-secondary" href="http://localhost:5174/#dec1" target="_blank" rel="noopener">看小程序</a>
        <button type="button" class="btn btn-primary" :disabled="!canEdit" data-testid="create-page-btn" @click="openCreate">新建页面</button>
      </div>
    </div>

    <DecoSectionNav />

    <div v-if="!canEdit" class="dec-alert dec-alert-warn">
      <Icon name="lock" :size="14" /><div>当前角色无 <b>decoration:edit</b> 权限，新建 / 删除草稿入口已禁用。</div>
    </div>

    <div v-if="actionError" class="dec-alert dec-alert-error" style="margin-bottom:14px" data-testid="pages-action-error">
      <Icon name="alert" :size="14" /><div style="flex:1">{{ actionError }}</div>
    </div>
    <div v-if="actionInfo" class="dec-alert dec-alert-success" style="margin-bottom:14px">{{ actionInfo }}</div>

    <div class="card">
      <div class="card-head" style="flex-wrap:wrap">
        <div class="dec-seg" data-testid="pages-status-filter">
          <button type="button" :class="{ 'is-active': statusFilter === '' }" data-status="" @click="setStatus('')">全部 {{ statusFilter === '' ? total : '' }}</button>
          <button type="button" :class="{ 'is-active': statusFilter === 'draft' }" data-status="draft" @click="setStatus('draft')">草稿</button>
          <button type="button" :class="{ 'is-active': statusFilter === 'published' }" data-status="published" @click="setStatus('published')">已发布</button>
          <button type="button" :class="{ 'is-active': statusFilter === 'offline' }" data-status="offline" @click="setStatus('offline')">已下线</button>
        </div>
        <div style="display:flex;align-items:center;gap:8px">
          <input v-model="keyword" class="input" style="width:200px;height:32px" placeholder="搜索页面名称" data-testid="page-keyword-input" @keyup.enter="page = 1; load()" />
          <button type="button" class="btn btn-sm btn-secondary" data-testid="page-search-btn" @click="page = 1; load()">查询</button>
          <button type="button" class="btn btn-sm btn-secondary" data-testid="pages-refresh-btn" :disabled="refreshing" @click="load()">{{ refreshing ? '刷新中…' : '刷新' }}</button>
        </div>
      </div>

      <div v-if="refreshError" class="dec-alert dec-alert-warn" style="margin:12px 20px 0" data-testid="pages-refresh-error">
        <span style="flex:1">{{ refreshError }}</span>
        <button type="button" class="btn-link" @click="load()">重试</button>
      </div>

      <div v-if="loading" data-testid="pages-loading" style="padding:20px">
        <div v-for="i in 4" :key="i" class="skeleton" style="height:52px;margin-bottom:10px"></div>
      </div>

      <div v-else-if="loadError" class="empty-state" data-testid="pages-load-error">
        <div style="font-size:15px;font-weight:600;margin-bottom:8px">页面列表加载失败</div>
        <div class="page-sub" style="margin:0 auto 16px;max-width:520px">{{ loadError }}</div>
        <button type="button" class="btn btn-primary" data-testid="pages-retry-btn" @click="load(true)">重新加载</button>
      </div>

      <div v-else-if="!items.length" class="empty-state" data-testid="pages-empty">
        <div style="font-size:15px;font-weight:600;margin-bottom:8px">暂无符合条件的微页面</div>
        <div class="hint" style="margin-bottom:14px">可切换状态筛选，或新建一个草稿微页面（新建后在小程序不可见，发布后才生效）。</div>
        <button type="button" class="btn btn-primary" :disabled="!canEdit || atPageLimit" @click="openCreate">新建微页面</button>
      </div>

      <table v-else class="dec-table" data-testid="pages-table">
        <thead>
          <tr><th>页面</th><th>状态</th><th>区块</th><th>最近发布</th><th>更新时间</th><th style="width:330px">操作</th></tr>
        </thead>
        <tbody>
          <tr v-for="row in items" :key="row.id" :data-page-id="row.id" data-testid="page-row">
            <td>
              <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap">
                <b style="font-weight:600">{{ row.name }}</b>
                <span v-if="row.is_home" class="chip chip-blue" data-testid="builtin-chip">内置 · 首页</span>
              </div>
              <div class="hint" style="margin-top:3px">#P-{{ row.id }} · {{ row.is_home ? '小程序启动页' : '微页面' }}</div>
            </td>
            <td>
              <div style="display:flex;flex-direction:column;align-items:flex-start;gap:4px">
                <span class="chip" :class="pageStatusChipClass(row.status)" data-testid="page-status-chip">{{ pageStatusLabel(row.status) }}</span>
                <span v-if="row.has_unpublished" class="chip chip-amber" data-testid="has-unpublished-chip">有未发布修改</span>
              </div>
            </td>
            <td class="num" data-testid="block-count">{{ row.block_count }}</td>
            <td class="num muted" style="font-size:12px">{{ publishedTimeText(row) }}</td>
            <td class="num muted" style="font-size:12px">{{ formatShortTime(row.updated_at) }}</td>
            <td>
              <div class="ops">
                <button type="button" class="btn-link" data-testid="page-edit-btn" @click="navigate('/admin/decoration/edit', { id: row.id })">编辑</button>
                <button type="button" class="btn-link" data-testid="page-preview-btn" @click="navigate('/admin/decoration/preview', { id: row.id })">预览</button>
                <button type="button" class="btn-link" data-testid="page-versions-btn" @click="openVersions(row)">版本</button>
                <button
                  v-if="canPublish || !row.is_home"
                  type="button"
                  class="btn-link"
                  data-testid="page-publish-btn"
                  :disabled="!canPublish || publishLoadingId === row.id"
                  :title="!canPublish ? '缺少 decoration:publish 权限' : ''"
                  @click="openPublish(row)"
                >
{{ publishLoadingId === row.id ? '准备中…' : row.status === 'offline' ? '重新发布' : '发布' }}
</button>
                <button
                  type="button"
                  class="btn-link"
                  style="color:var(--amber)"
                  data-testid="page-offline-btn"
                  :disabled="row.is_home || row.status !== 'published' || !canPublish"
                  :title="row.is_home ? '首页内置不可下线（400 HOME_PAGE_PROTECTED）' : row.status !== 'published' ? '仅已发布页面可下线' : !canPublish ? '缺少 decoration:publish 权限' : ''"
                  @click="offlineTarget = row; offlineError = ''"
                >
下线
</button>
                <button
                  type="button"
                  class="btn-link"
                  style="color:var(--red)"
                  data-testid="page-delete-btn"
                  :disabled="row.is_home || !canEdit"
                  :title="row.is_home ? '首页内置不可删除（400 HOME_PAGE_PROTECTED）' : !canEdit ? '缺少 decoration:edit 权限' : ''"
                  @click="deleteTarget = row; deleteError = ''"
                >
删除
</button>
              </div>
            </td>
          </tr>
        </tbody>
      </table>

      <div v-if="total > pageSize" class="dec-pager">
        <button type="button" class="btn btn-sm btn-secondary" :disabled="page <= 1 || loading" @click="page--; load()">上一页</button>
        <span class="num">第 {{ page }} 页 · 每页 {{ pageSize }} 条</span>
        <button type="button" class="btn btn-sm btn-secondary" :disabled="items.length < pageSize" @click="page++; load()">下一页</button>
      </div>
    </div>

    <!-- M1 新建微页面 -->
    <div v-if="showCreate" class="modal-mask" @click.self="!creating && (showCreate = false)">
      <div class="dialog" role="dialog" aria-label="新建微页面" data-testid="create-page-modal">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">新建微页面</div>
            <div class="dialog-sub">新建后为草稿，发布后小程序才可访问</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="showCreate = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div v-if="createError" class="dec-alert dec-alert-error" style="margin:0" data-testid="new-page-error">{{ createError }}</div>
          <div class="field">
            <label>页面名称 * <span class="hint" style="margin-left:auto">{{ Array.from(newName).length }} / 30</span></label>
            <input v-model="newName" class="input" placeholder="如：双十二活动页（≤30 字，允许重名）" data-testid="new-page-name" @keyup.enter="submitCreate" />
            <div class="field-hint">允许重名，以页面 ID 区分；页面总数上限 20（含内置首页），超出返回 400 PAGE_LIMIT。</div>
          </div>
          <div class="field">
            <label>初始内容</label>
            <div class="dec-radio-row">
              <button type="button" class="dec-radio-btn" :class="{ 'is-active': initialMode === 'blank' }" data-testid="create-mode-blank" @click="initialMode = 'blank'">空白页面（0 区块）</button>
              <button type="button" class="dec-radio-btn" :class="{ 'is-active': initialMode === 'copy_home' }" data-testid="create-mode-copy" @click="initialMode = 'copy_home'">复制首页当前草稿结构</button>
            </div>
          </div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="creating" @click="showCreate = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="creating" data-testid="confirm-create-page" @click="submitCreate">{{ creating ? '创建中…' : '创建并编辑' }}</button>
        </div>
      </div>
    </div>

    <!-- 下线确认 -->
    <div v-if="offlineTarget" class="modal-mask" @click.self="!offlineLoading && (offlineTarget = null)">
      <div class="dialog" role="dialog" data-testid="offline-modal">
        <div class="dialog-head">
          <div><div class="dialog-title">下线「{{ offlineTarget.name }}」</div><div class="dialog-sub">下线后小程序立即不可访问（404），版本记录保留</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="offlineTarget = null"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div v-if="offlineError" class="dec-alert dec-alert-error" style="margin:0" data-testid="offline-error">{{ offlineError }}</div>
          <div class="hint">内置首页不可下线（400 HOME_PAGE_PROTECTED）。下线后可在版本历史中查看历史版本，或随时重新发布。</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" @click="offlineTarget = null">取消</button>
          <button type="button" class="btn btn-danger" :disabled="offlineLoading" data-testid="confirm-offline-btn" @click="confirmOffline">{{ offlineLoading ? '处理中…' : '确认下线' }}</button>
        </div>
      </div>
    </div>

    <!-- 删除页面确认 -->
    <div v-if="deleteTarget" class="modal-mask" @click.self="!deleteLoading && (deleteTarget = null)">
      <div class="dialog" role="dialog" data-testid="delete-page-modal">
        <div class="dialog-head">
          <div><div class="dialog-title">删除「{{ deleteTarget.name }}」</div><div class="dialog-sub">软删除页面并解除其全部 05 素材引用</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="deleteTarget = null"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div v-if="deleteError" class="dec-alert dec-alert-error" style="margin:0" data-testid="delete-page-error">{{ deleteError }}</div>
          <div class="danger-box">删除后小程序不可访问该页面；若页面被底部导航引用，服务端将隐藏该 tab（剩余不足 2 个回退默认导航）。</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" @click="deleteTarget = null">取消</button>
          <button type="button" class="btn btn-danger" :disabled="deleteLoading" data-testid="confirm-delete-page-btn" @click="confirmDelete">{{ deleteLoading ? '删除中…' : '确认删除' }}</button>
        </div>
      </div>
    </div>

    <PublishPageDialog
      :open="publishOpen"
      :page="publishPage"
      :blocks="publishBlocks"
      :can-publish="canPublish"
      @close="publishOpen = false"
      @published="onPublished"
    />
    <VersionsDialog
      :open="versionsOpen"
      :page-id="versionsPageId"
      :can-publish="canPublish"
      @close="versionsOpen = false"
      @rolledback="onRolledback"
    />
  </section>
</template>
