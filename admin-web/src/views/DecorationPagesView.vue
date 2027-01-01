<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref } from 'vue';
import Icon from '../components/Icon.vue';
import MiniProgramLink from '../components/decoration/MiniProgramLink.vue';
import PublishPageDialog from '../components/decoration/PublishPageDialog.vue';
import VersionsDialog from '../components/decoration/VersionsDialog.vue';
import {
  decorationApi,
  type DecoBlock,
  type PagePublishResponse,
  type PageSummary,
} from '../api/decoration';
import { marketingApi } from '../api/marketing';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatBeijingDateTime } from '../utils/format';
import { restoreFocusTo, vFocusTrap, type FocusRootLike, type FocusableElementLike } from '../utils/dialogFocus';
import {
  MAX_PAGES,
  buildLocateQuery,
  buildPreviewUrl,
  cloneBlocks,
  describeDecorationError,
  missingCouponCard,
  pageStatusChipClass,
  pageStatusLabel,
  toCouponCard,
  type CouponLookupCard,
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
const loadErrorCode = ref('');
const refreshError = ref('');
const actionError = ref('');
const actionErrorCode = ref('');
const actionInfo = ref('');

const showCreate = ref(route.query.openCreate === '1');
const newName = ref('');
const initialMode = ref<'blank' | 'copy_home'>('blank');
const creating = ref(false);
const createError = ref('');
const createErrorCode = ref('');

const publishOpen = ref(false);
const publishCouponLookup = reactive<Record<number, CouponLookupCard>>({});
const publishPage = ref<PageSummary | null>(null);
const publishBlocks = ref<DecoBlock[]>([]);
const publishLoadingId = ref<number | null>(null);

const versionsOpen = ref(false);
const versionsPageId = ref<number | null>(null);

const offlineTarget = ref<PageSummary | null>(null);
const offlineLoading = ref(false);
const offlineError = ref('');
const offlineErrorCode = ref('');

const deleteTarget = ref<PageSummary | null>(null);
const deleteLoading = ref(false);
const deleteError = ref('');
const deleteErrorCode = ref('');

// 行内「更多」菜单：下线/删除收进菜单，保留二次确认弹层
const openPageMenuId = ref<number | null>(null);
const pagesTableRef = ref<HTMLElement | null>(null);
const pageMoreButtons = new Map<number, HTMLElement>();
const pageMenuEls = new Map<number, HTMLElement>();
const offlineOriginId = ref(0);
const offlineFromMenu = ref(false);
const deleteOriginId = ref(0);
const deleteFromMenu = ref(false);

function setPageMoreRef(id: number, el: unknown): void {
  if (el && typeof (el as HTMLElement).focus === 'function') pageMoreButtons.set(id, el as HTMLElement);
  else pageMoreButtons.delete(id);
}

function setPageMenuRef(id: number, el: unknown): void {
  if (el && typeof (el as HTMLElement).scrollIntoView === 'function') pageMenuEls.set(id, el as HTMLElement);
  else pageMenuEls.delete(id);
}

function pageMoreButtonNear(id: number): HTMLElement | null {
  const direct = pageMoreButtons.get(id);
  if (direct) return direct;
  const list = items.value;
  if (list.length) {
    const start = Math.max(0, Math.min(list.findIndex((r) => r.id === id) < 0 ? list.length - 1 : list.findIndex((r) => r.id === id), list.length - 1));
    for (let d = 0; d < list.length; d += 1) {
      const before = pageMoreButtons.get(list[start - d]?.id);
      if (before) return before;
      const after = pageMoreButtons.get(list[start + d]?.id);
      if (after) return after;
    }
  }
  for (const el of pageMoreButtons.values()) return el;
  return typeof document !== 'undefined' ? (document.querySelector('[data-testid="create-page-btn"]') as HTMLElement | null) : null;
}

function focusPageMenuReturn(id: number): void {
  void nextTick(() => {
    restoreFocusTo(
      pageMoreButtonNear(id) as unknown as FocusableElementLike | null,
      (pagesTableRef.value || null) as unknown as FocusRootLike | null,
    );
  });
}

function scrollPageMenuIntoView(id: number): void {
  const menu = pageMenuEls.get(id);
  if (!menu) return;
  try {
    menu.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  } catch {
    /* 测试/旧环境不支持 scrollIntoView 时忽略 */
  }
}

function togglePageMenu(id: number): void {
  if (openPageMenuId.value === id) {
    openPageMenuId.value = null;
    focusPageMenuReturn(id);
    return;
  }
  openPageMenuId.value = id;
  void nextTick(() => scrollPageMenuIntoView(id));
}

function closePageMenu(options: { restoreFocus?: boolean; focusId?: number } = {}): void {
  const id = openPageMenuId.value;
  if (id === null) return;
  openPageMenuId.value = null;
  if (options.restoreFocus !== false) focusPageMenuReturn(options.focusId ?? id);
}

function onPageMenuDocumentClick(): void {
  if (openPageMenuId.value === null) return;
  const id = openPageMenuId.value;
  const active = typeof document !== 'undefined' ? (document.activeElement as HTMLElement | null) : null;
  const menuEl = pageMenuEls.get(id);
  const shouldRestore = !active || active === document.body || Boolean(menuEl && menuEl.contains(active));
  closePageMenu({ restoreFocus: shouldRestore });
}

function onPageMenuKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') closePageMenu({ restoreFocus: true });
}

function openOfflineConfirm(row: PageSummary, fromMenu = false): void {
  openPageMenuId.value = null;
  offlineOriginId.value = row.id;
  offlineFromMenu.value = fromMenu;
  offlineError.value = '';
  offlineTarget.value = row;
}

function openDeleteConfirm(row: PageSummary, fromMenu = false): void {
  openPageMenuId.value = null;
  deleteOriginId.value = row.id;
  deleteFromMenu.value = fromMenu;
  deleteError.value = '';
  deleteTarget.value = row;
}

function offlineReturnFocus(): HTMLElement | null {
  if (!offlineFromMenu.value) return null;
  return pageMoreButtonNear(offlineOriginId.value);
}

function deleteReturnFocus(): HTMLElement | null {
  if (!deleteFromMenu.value) return null;
  return pageMoreButtonNear(deleteOriginId.value);
}

const canEdit = computed(() => session.hasPermission('decoration:edit'));
const canPublish = computed(() => session.hasPermission('decoration:publish'));
const atPageLimit = computed(() => total.value >= MAX_PAGES);

async function load(initial = false): Promise<void> {
  if (initial) loading.value = true;
  else refreshing.value = true;
  loadError.value = '';
  loadErrorCode.value = '';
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
    const info = describeDecorationError(err, '微页面列表加载失败');
    if (initial || !items.value.length) {
      loadError.value = info.banner;
      loadErrorCode.value = info.codeText;
    } else {
      refreshError.value = `刷新失败，已保留当前列表：${info.banner}`;
    }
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
  createErrorCode.value = '';
  showCreate.value = true;
}

async function submitCreate(): Promise<void> {
  if (creating.value) return;
  createError.value = '';
  createErrorCode.value = '';
  const name = newName.value.trim();
  if (!name) {
    createError.value = '微页面名称必填';
    return;
  }
  if (Array.from(name).length > 30) {
    createError.value = '微页面名称不能超过 30 字';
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
    const info = describeDecorationError(err, '新建微页面失败');
    createError.value = info.banner;
    createErrorCode.value = info.codeText;
  } finally {
    creating.value = false;
  }
}

async function openPublish(row: PageSummary): Promise<void> {
  actionError.value = '';
  actionErrorCode.value = '';
  actionInfo.value = '';
  publishLoadingId.value = row.id;
  try {
    const detail = await decorationApi.getPage(row.id);
    publishPage.value = detail;
    publishBlocks.value = cloneBlocks(detail.blocks);
    publishOpen.value = true;
    const couponIds = new Set<number>();
    for (const b of detail.blocks || []) {
      if (b.type !== 'coupon') continue;
      for (const raw of b.props?.coupon_template_ids || []) {
        const id = Number(raw);
        if (Number.isInteger(id) && id > 0) couponIds.add(id);
      }
    }
    // 每次打开都按当前券状态刷新本页引用券，避免沿用旧缓存导致与编辑器校验结论不一致
    for (const id of [...couponIds].slice(0, 30)) {
      delete publishCouponLookup[id];
      try {
        publishCouponLookup[id] = toCouponCard(await marketingApi.coupon(id));
      } catch (err) {
        if ((err as { status?: number })?.status === 404) publishCouponLookup[id] = missingCouponCard(id);
      }
    }
  } catch (err) {
    const info = describeDecorationError(err);
    actionError.value = info.banner;
    actionErrorCode.value = info.codeText;
  } finally {
    publishLoadingId.value = null;
  }
}

function locateFromPublish(blockIndex: number, couponTemplateId?: number, field?: string): void {
  if (!publishPage.value || blockIndex < 0) return;
  publishOpen.value = false;
  navigate('/admin/decoration/edit', {
    id: publishPage.value.id,
    ...buildLocateQuery(blockIndex, couponTemplateId, field),
  });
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
  offlineErrorCode.value = '';
  try {
    await decorationApi.offlinePage(offlineTarget.value.id);
    showToast(`「${offlineTarget.value.name}」已下线，小程序不可访问，历史版本保留`);
    offlineTarget.value = null;
    void load();
  } catch (err) {
    const info = describeDecorationError(err);
    offlineError.value = info.banner;
    offlineErrorCode.value = info.codeText;
  } finally {
    offlineLoading.value = false;
  }
}

async function confirmDelete(): Promise<void> {
  if (!deleteTarget.value || deleteLoading.value) return;
  deleteLoading.value = true;
  deleteError.value = '';
  deleteErrorCode.value = '';
  try {
    await decorationApi.deletePage(deleteTarget.value.id);
    showToast(`已删除「${deleteTarget.value.name}」并解除其素材引用`);
    deleteTarget.value = null;
    void load();
  } catch (err) {
    const info = describeDecorationError(err);
    deleteError.value = info.banner;
    deleteErrorCode.value = info.codeText;
  } finally {
    deleteLoading.value = false;
  }
}

function publishedTimeText(row: PageSummary): string {
  const iso = row.published_at || row.last_published_at;
  return iso ? `v${row.published_version_no ?? '—'} · ${formatBeijingDateTime(iso)}` : '未发布';
}

onMounted(() => {
  document.addEventListener('click', onPageMenuDocumentClick);
  document.addEventListener('keydown', onPageMenuKeydown);
  void load(true);
});

onBeforeUnmount(() => {
  document.removeEventListener('click', onPageMenuDocumentClick);
  document.removeEventListener('keydown', onPageMenuKeydown);
});
</script>

<template>
  <section class="page" data-testid="pages-page">
    <Teleport to="#admin-top-actions" defer>
      <MiniProgramLink />
        <button type="button" class="btn btn-primary" :disabled="!canEdit" data-testid="create-page-btn" @click="openCreate">新建微页面</button>
    </Teleport>


    <div v-if="!canEdit" class="dec-alert dec-alert-warn">
      <Icon name="lock" :size="14" /><div>当前账号只有查看权限，新建、编辑和删除草稿入口已禁用。</div>
    </div>

    <div v-if="actionError" class="dec-alert dec-alert-error" style="margin-bottom:14px" data-testid="pages-action-error">
      <Icon name="alert" :size="14" />
      <div style="flex:1">
        {{ actionError }}
        <div v-if="actionErrorCode" class="hint dec-error-code" data-testid="pages-action-error-code">错误码：{{ actionErrorCode }}</div>
      </div>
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
          <input v-model="keyword" class="input" style="width:200px;height:32px" placeholder="搜索微页面名称" data-testid="page-keyword-input" @keyup.enter="page = 1; load()" />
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
        <div style="font-size:15px;font-weight:600;margin-bottom:8px">微页面列表加载失败</div>
        <div class="hint" style="margin:0 auto 8px;max-width:520px">{{ loadError }}</div>
        <div v-if="loadErrorCode" class="hint dec-error-code" style="margin:0 auto 12px" data-testid="pages-load-error-code">错误码：{{ loadErrorCode }}</div>
        <button type="button" class="btn btn-primary" data-testid="pages-retry-btn" @click="load(true)">重新加载</button>
      </div>

      <div v-else-if="!items.length" class="empty-state" data-testid="pages-empty">
        <div style="font-size:15px;font-weight:600;margin-bottom:8px">暂无符合条件的微页面</div>
        <div class="hint" style="margin-bottom:14px">可切换状态筛选，或新建一个草稿微页面（新建后在小程序不可见，发布后才生效）。</div>
        <button type="button" class="btn btn-primary" :disabled="!canEdit || atPageLimit" @click="openCreate">新建微页面</button>
      </div>

      <table v-else ref="pagesTableRef" class="dec-table" data-testid="pages-table">
        <thead>
          <tr><th>微页面</th><th>状态</th><th>区块</th><th>最近发布</th><th>更新时间</th><th style="width:330px">操作</th></tr>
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
            <td class="num muted" style="font-size:12px">{{ formatBeijingDateTime(row.updated_at) }}</td>
            <td>
              <div class="ops dec-page-ops">
                <button type="button" class="btn-link" data-testid="page-edit-btn" @click="navigate('/admin/decoration/edit', { id: row.id })">编辑</button>
                <a class="btn-link" :href="buildPreviewUrl(row.id, { from: 'pages' })" target="_blank" rel="noopener" data-testid="page-preview-btn">预览</a>
                <button type="button" class="btn-link" data-testid="page-versions-btn" @click="openVersions(row)">版本</button>
                <button
                  v-if="canPublish || !row.is_home"
                  type="button"
                  class="btn-link"
                  data-testid="page-publish-btn"
                  :disabled="!canPublish || publishLoadingId === row.id"
                  :title="!canPublish ? '当前账号无发布权限' : ''"
                  @click="openPublish(row)"
                >
{{ publishLoadingId === row.id ? '准备中…' : '发布页面' }}
</button>
                <span class="dec-page-ops-sep" aria-hidden="true"></span>
                <div class="dec-page-more-wrap">
                  <button
                    :ref="(el) => setPageMoreRef(row.id, el)"
                    type="button"
                    class="btn-link dec-page-more-btn"
                    :aria-expanded="openPageMenuId === row.id"
                    aria-haspopup="menu"
                    :data-testid="`page-more-btn-${row.id}`"
                    title="更多操作"
                    @click.stop="togglePageMenu(row.id)"
                  >
更多
</button>
                  <div v-if="openPageMenuId === row.id" :ref="(el) => setPageMenuRef(row.id, el)" class="dec-more-menu dec-page-more-menu" role="menu" :data-testid="`page-more-menu-${row.id}`" @click.stop>
                    <button
                      type="button"
                      role="menuitem"
                      class="dec-more-item"
                      :style="{ color: 'var(--amber)' }"
                      data-testid="page-offline-btn"
                      :disabled="row.is_home || row.status !== 'published' || !canPublish"
                      :title="row.is_home ? '内置首页不可下线' : row.status !== 'published' ? '仅已发布微页面可下线' : !canPublish ? '当前账号无发布权限' : ''"
                      @click="openOfflineConfirm(row, true)"
                    >
下线
</button>
                    <button
                      type="button"
                      role="menuitem"
                      class="dec-more-item is-danger"
                      data-testid="page-delete-btn"
                      :disabled="row.is_home || !canEdit"
                      :title="row.is_home ? '内置首页不可删除' : !canEdit ? '当前账号只有查看权限' : ''"
                      @click="openDeleteConfirm(row, true)"
                    >
删除
</button>
                  </div>
                </div>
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
      <div v-focus-trap="() => { if (!creating) showCreate = false; }" class="dialog" role="dialog" aria-label="新建微页面" data-testid="create-page-modal">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">新建微页面</div>
            <div class="dialog-sub">新建后为草稿，发布后小程序才可访问</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="showCreate = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div v-if="createError" class="dec-alert dec-alert-error" style="margin:0" data-testid="new-page-error">
            {{ createError }}
            <span v-if="createErrorCode" class="hint dec-error-code" style="display:block" data-testid="new-page-error-code">错误码：{{ createErrorCode }}</span>
          </div>
          <div class="field">
            <label>微页面名称 * <span class="hint" style="margin-left:auto">{{ Array.from(newName).length }} / 30</span></label>
            <input v-model="newName" class="input" placeholder="如：双十二活动微页面（≤30 字，允许重名）" data-testid="new-page-name" @keyup.enter="submitCreate" />
            <div class="field-hint">允许重名，以微页面编号区分；微页面总数上限 20 个（含内置首页）。</div>
          </div>
          <div class="field">
            <label>初始内容</label>
            <div class="dec-radio-row">
              <button type="button" class="dec-radio-btn" :class="{ 'is-active': initialMode === 'blank' }" data-testid="create-mode-blank" @click="initialMode = 'blank'">空白微页面（0 区块）</button>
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
      <div v-focus-trap="{ onClose: () => { if (!offlineLoading) offlineTarget = null; }, returnFocus: offlineReturnFocus }" class="dialog" role="dialog" data-testid="offline-modal">
        <div class="dialog-head">
          <div><div class="dialog-title">下线「{{ offlineTarget.name }}」</div><div class="dialog-sub">下线后小程序立即不可访问，版本记录保留</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="offlineTarget = null"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div v-if="offlineError" class="dec-alert dec-alert-error" style="margin:0" data-testid="offline-error">
            {{ offlineError }}
            <span v-if="offlineErrorCode" class="hint dec-error-code" style="display:block" data-testid="offline-error-code">错误码：{{ offlineErrorCode }}</span>
          </div>
          <div class="hint">内置首页不可下线。下线后可在版本历史中查看历史版本，或随时重新发布。</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" @click="offlineTarget = null">取消</button>
          <button type="button" class="btn btn-danger" :disabled="offlineLoading" data-testid="confirm-offline-btn" @click="confirmOffline">{{ offlineLoading ? '处理中…' : '确认下线' }}</button>
        </div>
      </div>
    </div>

    <!-- 删除微页面确认 -->
    <div v-if="deleteTarget" class="modal-mask" @click.self="!deleteLoading && (deleteTarget = null)">
      <div v-focus-trap="{ onClose: () => { if (!deleteLoading) deleteTarget = null; }, returnFocus: deleteReturnFocus }" class="dialog" role="dialog" data-testid="delete-page-modal">
        <div class="dialog-head">
          <div><div class="dialog-title">删除「{{ deleteTarget.name }}」</div><div class="dialog-sub">软删除微页面并解除其全部图片素材引用</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="deleteTarget = null"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div v-if="deleteError" class="dec-alert dec-alert-error" style="margin:0" data-testid="delete-page-error">
            {{ deleteError }}
            <span v-if="deleteErrorCode" class="hint dec-error-code" style="display:block" data-testid="delete-page-error-code">错误码：{{ deleteErrorCode }}</span>
          </div>
          <div class="danger-box">删除后小程序不可访问该微页面；若微页面被底部导航引用，服务端将隐藏该 tab（剩余不足 2 个回退默认导航）。</div>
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
      :coupon-lookup="publishCouponLookup"
      @close="publishOpen = false"
      @published="onPublished"
      @locate="locateFromPublish"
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
