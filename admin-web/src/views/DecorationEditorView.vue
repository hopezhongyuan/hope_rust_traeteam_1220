<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue';
import Icon from '../components/Icon.vue';
import AssetPickerDialog from '../components/assets/AssetPickerDialog.vue';
import BlockPreviewCard, { type GoodsDisplayItem } from '../components/decoration/BlockPreviewCard.vue';
import CategoryPickerDialog from '../components/decoration/CategoryPickerDialog.vue';
import LinkTargetInput from '../components/decoration/LinkTargetInput.vue';
import ProductPickerDialog from '../components/decoration/ProductPickerDialog.vue';
import PublishPageDialog from '../components/decoration/PublishPageDialog.vue';
import VersionsDialog from '../components/decoration/VersionsDialog.vue';
import { api } from '../api/endpoints';
import type { CategoryAdminItem, PickerSelected, ProductAdminListItem } from '../api/types';
import {
  decorationApi,
  type BlockType,
  type DecoBlock,
  type DecorationLink,
  type PageDetail,
  type PagePublishResponse,
  type PageSummary,
  type ThemeView,
} from '../api/decoration';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatShortTime } from '../utils/format';
import {
  BLOCK_TYPE_META,
  MAX_BANNER_IMAGES,
  MAX_BLOCKS,
  MAX_CATEGORY_ITEMS,
  MAX_COUPONS,
  blockSummary,
  blockTypeLabel,
  cloneBlocks,
  describeDecorationError,
  insertBlockAtEnd,
  moveItemInArray,
  pageStatusChipClass,
  pageStatusLabel,
  removeAtIndex,
  sanitizeRichHtml,
} from '../utils/decoration';

const pageId = computed(() => Number(route.query.id));
const detail = ref<PageDetail | null>(null);
const pageName = ref('');
const blocks = ref<DecoBlock[]>([]);
const selectedIndex = ref(0);
const loading = ref(true);
const loadError = ref('');

const theme = ref<ThemeView | null>(null);
const shopName = ref('HOPE 严选');
const publishedNavItems = ref<Array<Record<string, any>>>([]);

const goodsLookup = reactive<Record<number, GoodsDisplayItem>>({});
const categoryGoodsCache = reactive<Record<number, GoodsDisplayItem[]>>({});

const selectedBlock = computed<DecoBlock | null>(() => blocks.value[selectedIndex.value] || null);
const canEdit = computed(() => session.hasPermission('decoration:edit'));
const canPublish = computed(() => session.hasPermission('decoration:publish'));

// ---------------- 自动保存与未保存本地恢复 ----------------

type SaveState = 'idle' | 'dirty' | 'saving' | 'saved' | 'error';
const saveState = ref<SaveState>('idle');
const saveError = ref('');
const lastSavedAt = ref('');
const localDirty = ref(false);
let lastSavedSignature = '';
let saveTimer: ReturnType<typeof setTimeout> | null = null;
let saveChain: Promise<void> = Promise.resolve();
const recoveredLocal = ref(false);

const backupKey = computed(() => `hope.deco.unsaved.${pageId.value}`);

function currentSignature(): string {
  return JSON.stringify({ name: pageName.value.trim(), blocks: blocks.value });
}

function writeLocalBackup(): void {
  try {
    window.localStorage.setItem(backupKey.value, JSON.stringify({ name: pageName.value, blocks: blocks.value, savedAt: Date.now() }));
  } catch { /* storage quota */ }
}

function clearLocalBackup(): void {
  try { window.localStorage.removeItem(backupKey.value); } catch { /* ignore */ }
}

function clearSaveTimer(): void {
  if (saveTimer !== null) {
    clearTimeout(saveTimer);
    saveTimer = null;
  }
}

function scheduleAutosave(): void {
  if (!detail.value) return;
  localDirty.value = true;
  if (saveState.value !== 'saving') saveState.value = 'dirty';
  writeLocalBackup();
  clearSaveTimer();
  saveTimer = setTimeout(() => {
    saveTimer = null;
    void enqueueSave(true).catch(() => {});
  }, 2000);
}

watch([pageName, blocks], () => {
  if (!detail.value) return;
  if (currentSignature() === lastSavedSignature) {
    localDirty.value = false;
    if (saveState.value !== 'saving') saveState.value = 'saved';
    return;
  }
  scheduleAutosave();
}, { deep: true });
watch(selectedIndex, () => {
  // 切换区块触发立即自动保存（DEC-PAGE-10）
  if (localDirty.value) {
    clearSaveTimer();
    void enqueueSave(true).catch(() => {});
  }
});

function enqueueSave(fromAuto: boolean): Promise<void> {
  // 捕获前序保存失败，避免一次断网/失败后链式 Promise 永远跳过下一次保存
  saveChain = saveChain.catch(() => {}).then(() => performSave(fromAuto));
  return saveChain;
}

async function performSave(fromAuto: boolean): Promise<void> {
  if (!detail.value) return;
  const sig = currentSignature();
  if (sig === lastSavedSignature && !localDirty.value) return;
  if (!canEdit.value) {
    saveState.value = 'error';
    saveError.value = '403 FORBIDDEN：当前角色缺少 decoration:edit 权限，无法保存草稿';
    throw new Error(saveError.value);
  }
  const name = pageName.value.trim();
  if (!name || Array.from(name).length > 30) {
    saveState.value = 'error';
    saveError.value = '页面名称必填且不能超过 30 字，草稿未保存';
    throw new Error(saveError.value);
  }

  saveState.value = 'saving';
  saveError.value = '';
  const snapshotBlocks = cloneBlocks(blocks.value);
  try {
    const res = await decorationApi.updatePage(pageId.value, {
      name,
      blocks: snapshotBlocks,
      autosave: fromAuto,
    });
    // 若飞行期间用户继续编辑，保留本地最新修改并继续标脏，下一轮再保存
    if (currentSignature() === sig) {
      blocks.value = cloneBlocks(res.blocks || snapshotBlocks);
      pageName.value = res.name;
      lastSavedSignature = currentSignature();
      localDirty.value = false;
      saveState.value = 'saved';
      saveError.value = '';
      recoveredLocal.value = false;
      clearLocalBackup();
    } else {
      saveState.value = 'dirty';
      scheduleAutosave();
    }
    detail.value = { ...detail.value, name: res.name, status: res.status, has_unpublished: res.has_unpublished, published_version_no: res.published_version_no, updated_at: res.updated_at };
    lastSavedAt.value = formatShortTime(new Date().toISOString());
    void resolveMissingGoods();
  } catch (err) {
    saveState.value = 'error';
    localDirty.value = true;
    saveError.value = describeDecorationError(err, '草稿保存失败').banner;
    writeLocalBackup();
    throw err;
  }
}

async function manualSave(): Promise<void> {
  clearSaveTimer();
  try {
    await enqueueSave(false);
    if (saveState.value === 'saved') showToast('草稿已保存，线上已发布内容未变');
  } catch {
    showToast(`草稿未保存：${saveError.value}`);
  }
}

async function flushDraftForPublish(): Promise<void> {
  clearSaveTimer();
  await enqueueSave(false);
  if (localDirty.value || saveState.value === 'error') {
    throw new Error(`草稿未保存（${saveError.value || '存在同步失败修改'}），已中止发布`);
  }
}

async function loadDetail(initial = true): Promise<void> {
  if (!Number.isFinite(pageId.value) || pageId.value <= 0) {
    loadError.value = '缺少有效的页面 ID 参数（?id=页面ID）';
    loading.value = false;
    return;
  }
  if (initial) loading.value = true;
  loadError.value = '';
  try {
    const res = await decorationApi.getPage(pageId.value);
    detail.value = res;
    pageName.value = res.name;
    blocks.value = cloneBlocks(res.blocks || res.draft_json || []);
    lastSavedSignature = currentSignature();
    saveState.value = 'saved';
    saveError.value = '';
    localDirty.value = false;
    lastSavedAt.value = formatShortTime(res.updated_at);
    selectedIndex.value = Math.min(selectedIndex.value, Math.max(0, blocks.value.length - 1));
    recoveredLocal.value = false;

    // 检查上次断网/失败遗留的本地未保存备份（DEC-E-21）
    try {
      const raw = window.localStorage.getItem(backupKey.value);
      if (raw) {
        const parsed = JSON.parse(raw) as { name?: string; blocks?: DecoBlock[] };
        if (Array.isArray(parsed.blocks) && JSON.stringify({ name: String(parsed.name || '').trim(), blocks: parsed.blocks }) !== lastSavedSignature) {
          pageName.value = String(parsed.name || res.name);
          blocks.value = cloneBlocks(parsed.blocks);
          localDirty.value = true;
          saveState.value = 'error';
          saveError.value = '上次网络异常 / 自动保存失败遗留的本地修改尚未同步到服务端（线上仍为原版本）';
          recoveredLocal.value = true;
        } else {
          clearLocalBackup();
        }
      }
    } catch { /* ignore malformed backup */ }

    void resolveMissingGoods();
  } catch (err) {
    loadError.value = describeDecorationError(err, '加载页面详情失败').banner;
  } finally {
    loading.value = false;
  }
}

function discardLocalRecovered(): void {
  if (!detail.value) return;
  clearLocalBackup();
  recoveredLocal.value = false;
  pageName.value = detail.value.name;
  blocks.value = cloneBlocks(detail.value.blocks || detail.value.draft_json || []);
  lastSavedSignature = currentSignature();
  localDirty.value = false;
  saveState.value = 'saved';
  saveError.value = '';
}

async function loadAuxiliary(): Promise<void> {
  try {
    theme.value = await decorationApi.getTheme();
  } catch { /* fallback default color */ }
  try {
    const shop = await decorationApi.getShop();
    shopName.value = shop.name;
  } catch { /* ignore */ }
  try {
    const nav = await decorationApi.getNav();
    publishedNavItems.value = nav.published_items?.length ? nav.published_items : nav.items;
  } catch { /* ignore */ }
}

async function resolveMissingGoods(): Promise<void> {
  const ids = new Set<number>();
  for (const b of blocks.value) {
    if (b.type === 'goods') {
      for (const id of b.props.product_ids || []) {
        if (!goodsLookup[Number(id)]) ids.add(Number(id));
      }
      if (b.props.mode === 'category' && b.props.category_id && !categoryGoodsCache[Number(b.props.category_id)]) {
        const cid = Number(b.props.category_id);
        categoryGoodsCache[cid] = [];
        api.products({ category_id: cid, status: 'on_sale', page: 1, page_size: 30 })
          .then((r) => { categoryGoodsCache[cid] = r.items; })
          .catch(() => {});
      }
    }
  }
  for (const id of [...ids].slice(0, 30)) {
    api.productDetail(id)
      .then((p) => { goodsLookup[id] = p; })
      .catch(() => {});
  }
}

function blockForCanvas(b: DecoBlock): DecoBlock {
  if (b.type === 'goods' && b.props.mode === 'category' && !b.props.items) {
    return { ...b, props: { ...b.props, items: categoryGoodsCache[Number(b.props.category_id)] || [] } };
  }
  return b;
}

const canvasNavItems = computed(() => {
  if (publishedNavItems.value.length >= 2) return publishedNavItems.value;
  return [
    { text: '首页' }, { text: '分类' }, { text: '社区' }, { text: '我的' },
  ];
});

// ---------------- 区块操作 ----------------

const blockLibOpen = ref(false);
const libSelectedType = ref<BlockType>('banner');
const blockLibError = ref('');

function openBlockLib(): void {
  blockLibError.value = '';
  libSelectedType.value = 'banner';
  blockLibOpen.value = true;
}

function confirmAddBlock(): void {
  const res = insertBlockAtEnd(blocks.value, libSelectedType.value);
  if (!res.ok) {
    blockLibError.value = res.message;
    return;
  }
  blocks.value = res.blocks;
  selectedIndex.value = res.index;
  blockLibOpen.value = false;
}

function moveBlock(index: number, delta: -1 | 1): void {
  const next = moveItemInArray(blocks.value, index, delta);
  if (!next) return;
  blocks.value = next;
  selectedIndex.value = index + delta;
}

function duplicateBlock(index: number): void {
  if (blocks.value.length >= MAX_BLOCKS) {
    showToast(`单页最多 ${MAX_BLOCKS} 个区块（400 BLOCK_LIMIT）`);
    return;
  }
  const src = blocks.value[index];
  const copy: DecoBlock = { ...JSON.parse(JSON.stringify(src)), key: `${src.key || 'blk'}_copy_${Date.now().toString(36)}` };
  const next = [...blocks.value];
  next.splice(index + 1, 0, copy);
  blocks.value = next;
  selectedIndex.value = index + 1;
}

const deleteBlockIndex = ref<number | null>(null);
const deleteBlockTarget = computed(() => (deleteBlockIndex.value !== null ? blocks.value[deleteBlockIndex.value] : null));

function confirmDeleteBlock(): void {
  const idx = deleteBlockIndex.value;
  if (idx === null) return;
  blocks.value = removeAtIndex(blocks.value, idx);
  selectedIndex.value = Math.max(0, Math.min(idx, blocks.value.length - 1));
  deleteBlockIndex.value = null;
  showToast('已从当前草稿移除区块，其它区块序号前移（自动保存草稿中，线上暂不变）');
}

// ---------------- 商品 / 分类 / 素材选择器 ----------------

const productPickerOpen = ref(false);
const categoryPickerOpen = ref(false);
const goodsCategorySelectId = ref<number | string>('');

function onProductsPicked(items: ProductAdminListItem[]): void {
  if (!selectedBlock.value || selectedBlock.value.type !== 'goods') return;
  const props = { ...selectedBlock.value.props };
  props.mode = 'manual';
  props.product_ids = items.map((i) => i.id).slice(0, 30);
  for (const it of items) goodsLookup[it.id] = it;
  selectedBlock.value.props = props;
  productPickerOpen.value = false;
}

function onCategoriesPicked(cats: CategoryAdminItem[]): void {
  if (!selectedBlock.value) return;
  const existing = Array.isArray(selectedBlock.value.props.items) ? selectedBlock.value.props.items : [];
  const prevMap = new Map(existing.map((it: Record<string, any>) => [Number(it.category_id), it]));
  const merged = cats.slice(0, MAX_CATEGORY_ITEMS).map((c) => {
    const prev = prevMap.get(c.id) as Record<string, any> | undefined;
    return {
      category_id: c.id,
      name: prev?.name || c.name,
      ...(prev?.icon_asset_id ? { icon_asset_id: prev.icon_asset_id } : {}),
      ...(prev?.icon_url ? { icon_url: prev.icon_url } : {}),
    };
  });
  selectedBlock.value.props = { ...selectedBlock.value.props, items: merged };
  categoryPickerOpen.value = false;
}

function applyGoodsCategoryFilter(): void {
  const cid = Number(goodsCategorySelectId.value);
  if (!selectedBlock.value || selectedBlock.value.type !== 'goods' || !cid) return;
  selectedBlock.value.props = { ...selectedBlock.value.props, mode: 'category', category_id: cid };
  goodsCategorySelectId.value = '';
}

function removeCategoryItem(idx: number): void {
  if (!selectedBlock.value) return;
  const items = (selectedBlock.value.props.items || []).filter((_: unknown, i: number) => i !== idx);
  selectedBlock.value.props = { ...selectedBlock.value.props, items };
}

function moveCategoryItem(idx: number, delta: -1 | 1): void {
  if (!selectedBlock.value) return;
  const next = moveItemInArray(selectedBlock.value.props.items || [], idx, delta);
  if (next) selectedBlock.value.props = { ...selectedBlock.value.props, items: next };
}

function setCategoryName(idx: number, val: string): void {
  if (!selectedBlock.value) return;
  const items = (selectedBlock.value.props.items || []).map((it: Record<string, any>, i: number) => (i === idx ? { ...it, name: val } : it));
  selectedBlock.value.props = { ...selectedBlock.value.props, items };
}

const assetPicker = reactive({
  open: false,
  mode: 'multiple' as 'single' | 'multiple',
  limit: 10,
  selectedIds: [] as number[],
  target: 'banner' as 'banner' | 'image' | 'catIcon' | 'richImg',
  catIdx: 0,
  title: '选择素材',
});

function openBannerPicker(): void {
  assetPicker.mode = 'multiple';
  assetPicker.limit = MAX_BANNER_IMAGES;
  assetPicker.selectedIds = (selectedBlock.value?.props.images || []).map((i: Record<string, any>) => i.asset_id).filter(Boolean);
  assetPicker.target = 'banner';
  assetPicker.title = '选择轮播图（05 素材，1–10 张）';
  assetPicker.open = true;
}

function openImagePicker(): void {
  assetPicker.mode = 'multiple';
  assetPicker.limit = 10;
  assetPicker.selectedIds = (selectedBlock.value?.props.images || []).map((i: Record<string, any>) => i.asset_id).filter(Boolean);
  assetPicker.target = 'image';
  assetPicker.title = '选择图片区块素材（05 素材）';
  assetPicker.open = true;
}

function openCategoryIconPicker(idx: number): void {
  const item = selectedBlock.value?.props.items?.[idx];
  assetPicker.mode = 'single';
  assetPicker.limit = 1;
  assetPicker.selectedIds = item?.icon_asset_id ? [item.icon_asset_id] : [];
  assetPicker.target = 'catIcon';
  assetPicker.catIdx = idx;
  assetPicker.title = '选择分类图标（05 素材）';
  assetPicker.open = true;
}

function openRichImagePicker(): void {
  assetPicker.mode = 'multiple';
  assetPicker.limit = 5;
  assetPicker.selectedIds = [];
  assetPicker.target = 'richImg';
  assetPicker.title = '插入富文本图片（05 素材）';
  assetPicker.open = true;
}

function onAssetsPicked(picked: PickerSelected[]): void {
  const b = selectedBlock.value;
  if (!b) return;
  if (assetPicker.target === 'banner' || assetPicker.target === 'image') {
    const prev = Array.isArray(b.props.images) ? b.props.images : [];
    const prevMap = new Map(prev.map((it: Record<string, any>) => [it.asset_id, it]));
    b.props = {
      ...b.props,
      images: picked.map((a) => ({ ...(prevMap.get(a.asset_id) || {}), asset_id: a.asset_id, url: a.url })),
    };
  } else if (assetPicker.target === 'catIcon') {
    const a = picked[0];
    if (a) {
      const items = (b.props.items || []).map((it: Record<string, any>, i: number) =>
        i === assetPicker.catIdx ? { ...it, icon_asset_id: a.asset_id, icon_url: a.url } : it,
      );
      b.props = { ...b.props, items };
    }
  } else if (assetPicker.target === 'richImg') {
    const imgs = [...(b.props.images || [])];
    let html = String(b.props.html || '');
    for (const a of picked) {
      if (!imgs.some((it: Record<string, any>) => it.asset_id === a.asset_id)) imgs.push({ asset_id: a.asset_id, url: a.url });
      html += `<p><img src="${a.url}" alt="${a.name}" /></p>`;
    }
    b.props = { ...b.props, html, images: imgs };
  }
  assetPicker.open = false;
}

function removeBlockImage(idx: number): void {
  if (!selectedBlock.value) return;
  const images = (selectedBlock.value.props.images || []).filter((_: unknown, i: number) => i !== idx);
  selectedBlock.value.props = { ...selectedBlock.value.props, images };
}

// ---------------- 富文本工具 ----------------

const richTextareaRef = ref<HTMLTextAreaElement | null>(null);

function insertRichTag(tag: 'strong' | 'h3' | 'ul'): void {
  if (!selectedBlock.value) return;
  const el = richTextareaRef.value;
  const html = String(selectedBlock.value.props.html || '');
  const wrap = tag === 'strong' ? '<strong>重点文字</strong>' : tag === 'h3' ? '<h3>小标题</h3>' : '<ul><li>列表项</li></ul>';
  if (el && el.selectionStart !== undefined && el.selectionEnd !== undefined && el.selectionEnd > el.selectionStart) {
    const s = el.selectionStart;
    const e = el.selectionEnd;
    const inner = html.slice(s, e);
    const tagName = tag === 'ul' ? null : tag;
    const replacement = tagName ? `<${tagName}>${inner}</${tagName}>` : `<ul><li>${inner}</li></ul>`;
    selectedBlock.value.props = { ...selectedBlock.value.props, html: html.slice(0, s) + replacement + html.slice(e) };
  } else {
    selectedBlock.value.props = { ...selectedBlock.value.props, html: `${html}<p>${wrap}</p>` };
  }
}

// ---------------- 优惠券 ID 编辑 ----------------

const couponIdInput = ref('');
const couponError = ref('');

function addCouponIds(): void {
  if (!selectedBlock.value) return;
  couponError.value = '';
  const parts = couponIdInput.value.split(/[,，\s]+/).map((s) => Number(s.trim())).filter((n) => Number.isInteger(n) && n > 0);
  const next = [...(selectedBlock.value.props.coupon_template_ids || [])];
  for (const id of parts) if (!next.includes(id)) next.push(id);
  if (next.length > MAX_COUPONS) {
    couponError.value = `优惠券区块最多 ${MAX_COUPONS} 张（400 COUPON_LIMIT），未添加超出部分`;
    return;
  }
  selectedBlock.value.props = { ...selectedBlock.value.props, coupon_template_ids: next };
  couponIdInput.value = '';
}

function removeCouponId(id: number): void {
  if (!selectedBlock.value) return;
  selectedBlock.value.props = {
    ...selectedBlock.value.props,
    coupon_template_ids: (selectedBlock.value.props.coupon_template_ids || []).filter((v: number) => v !== id),
  };
}

function updateNoticeLink(link: DecorationLink | null): void {
  if (!selectedBlock.value) return;
  const props = { ...selectedBlock.value.props };
  if (link) props.link = link;
  else delete props.link;
  selectedBlock.value.props = props;
}

function updateSimpleLink(link: DecorationLink | null): void {
  updateNoticeLink(link);
}

// ---------------- 版本 / 发布 / 导航联动 ----------------

const versionsOpen = ref(false);
const publishOpen = ref(false);

function onPublished(res: PagePublishResponse, navPublished: boolean): void {
  showToast(res.idempotent ? `内容无变化，线上仍为 v${res.version_no}` : `已直接发布 v${res.version_no}${navPublished ? '，底部导航同步生效' : ''}，小程序立即生效`);
  void loadDetail(false);
}

function onRolledback(res: PagePublishResponse): void {
  showToast(`已回滚并生成新版本 v${res.version_no}，立即生效`);
  clearLocalBackup();
  void loadDetail(false);
}

function onSummarySynced(fresh: PageSummary): void {
  if (detail.value && detail.value.id === fresh.id) {
    detail.value = { ...detail.value, published_version_no: fresh.published_version_no, published_at: fresh.published_at, has_unpublished: fresh.has_unpublished };
  }
}

const categoryOptions = ref<CategoryAdminItem[]>([]);

onMounted(async () => {
  await Promise.all([
    loadDetail(true),
    loadAuxiliary(),
    api.categories().then((r) => { categoryOptions.value = r.items.filter((c) => c.status === 1); }).catch(() => {}),
    api.products({ status: 'on_sale', page: 1, page_size: 100 }).then((r) => {
      for (const p of r.items) goodsLookup[p.id] = p;
    }).catch(() => {}),
  ]);
});

onBeforeUnmount(() => {
  clearSaveTimer();
});
</script>

<template>
  <section class="page" data-testid="editor-page">
    <div v-if="loading" class="card" style="padding:24px">
      <div class="skeleton" style="height:42px;margin-bottom:14px"></div>
      <div class="skeleton" style="height:480px"></div>
    </div>

    <div v-else-if="loadError" class="card empty-state" data-testid="editor-load-error">
      <div style="font-size:15px;font-weight:600;margin-bottom:8px">编辑器加载失败</div>
      <div class="page-sub" style="margin:0 auto 16px">{{ loadError }}</div>
      <div style="display:flex;gap:8px;justify-content:center">
        <button type="button" class="btn btn-secondary" @click="navigate('/admin/decoration')">返回列表</button>
        <button type="button" class="btn btn-primary" data-testid="editor-retry-load" @click="loadDetail(true)">重新加载</button>
      </div>
    </div>

    <template v-else-if="detail">
      <!-- 顶部工具栏 -->
      <div class="dec-editor-bar">
        <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap">
          <button type="button" class="btn btn-secondary btn-sm" data-testid="editor-back-btn" @click="navigate('/admin/decoration')">返回列表</button>
          <input v-model="pageName" class="input" style="width:210px;height:34px;font-weight:600" :disabled="!canEdit" data-testid="editor-page-name" />
          <span class="chip" :class="pageStatusChipClass(detail.status)">{{ pageStatusLabel(detail.status) }}{{ detail.published_version_no ? ` v${detail.published_version_no}` : '' }}</span>
          <span v-if="detail.is_home" class="chip chip-blue">内置首页</span>
          <span v-if="detail.has_unpublished || localDirty" class="chip chip-amber" data-testid="editor-has-unpublished">有未发布修改</span>
        </div>
        <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
          <button type="button" class="btn btn-secondary" data-testid="editor-preview-btn" @click="navigate('/admin/decoration/preview', { id: detail.id })">预览</button>
          <button type="button" class="btn btn-secondary" data-testid="open-versions-btn" @click="versionsOpen = true">版本历史</button>
          <button type="button" class="btn btn-secondary" :disabled="!canEdit || saveState === 'saving'" data-testid="save-draft-btn" @click="manualSave">保存草稿</button>
          <button type="button" class="btn btn-primary" :disabled="!canPublish" data-testid="publish-btn" @click="publishOpen = true">直接发布</button>
        </div>
      </div>

      <!-- 自动保存状态条 -->
      <div style="display:flex;align-items:center;gap:10px;margin-bottom:12px;flex-wrap:wrap">
        <span
          class="chip"
          :class="saveState === 'error' ? 'chip-red' : saveState === 'saving' || saveState === 'dirty' ? 'chip-amber' : 'chip-green'"
          data-testid="autosave-status"
        >
          {{ saveState === 'saving' ? '草稿保存中…' : saveState === 'dirty' ? '待自动保存（停止编辑 2 秒或切换区块）' : saveState === 'error' ? '草稿未保存' : `草稿已自动保存 ${lastSavedAt}` }}
        </span>
        <span class="hint">停止编辑 2 秒或切换区块自动保存草稿；保存草稿不改变线上版本。</span>
        <span v-if="!canEdit" class="chip chip-red">无 decoration:edit（只读）</span>
        <span v-if="!canPublish" class="chip chip-amber" data-testid="publish-perm-hint">发布需 decoration:publish 权限</span>
      </div>

      <div v-if="saveState === 'error' || recoveredLocal" class="dec-alert" :class="saveError.includes('403') ? 'dec-alert-error' : 'dec-alert-warn'" data-testid="autosave-error-banner">
        <Icon name="alert" :size="14" />
        <div style="flex:1">
          <b>草稿未保存</b>：{{ saveError }}。本地修改已保留在当前编辑器与本地缓存中，线上版本未变化。
          <div style="margin-top:8px;display:flex;gap:8px">
            <button type="button" class="btn btn-sm btn-secondary" data-testid="autosave-retry-btn" @click="manualSave">重试保存草稿</button>
            <button v-if="recoveredLocal" type="button" class="btn btn-sm btn-secondary" @click="discardLocalRecovered">放弃本地未同步修改</button>
          </div>
        </div>
      </div>

      <div class="dec-editor-grid">
        <!-- 左：页面结构 -->
        <div class="card">
          <div class="card-head" style="padding:12px 14px">
            <div class="card-title" style="font-size:13px">页面结构 · {{ blocks.length }} <span class="card-sub">上限 {{ MAX_BLOCKS }}</span></div>
          </div>
          <div class="card-body" style="padding:12px">
            <div class="dec-struct-list" data-testid="structure-list">
              <div
                v-for="(b, idx) in blocks"
                :key="b.key || idx"
                class="dec-struct-item"
                :class="{ 'is-active': selectedIndex === idx }"
                :data-block-index="idx"
                :data-block-type="b.type"
                data-testid="structure-item"
                @click="selectedIndex = idx"
              >
                <div class="dec-struct-top">
                  <span class="dec-struct-title">{{ idx }} · {{ blockTypeLabel(b.type) }}</span>
                </div>
                <div class="dec-struct-sub" :title="blockSummary(b)">{{ blockSummary(b) }}</div>
                <div class="dec-struct-ops">
                  <button type="button" class="btn btn-secondary" :data-testid="`block-up-${idx}`" :disabled="idx === 0 || !canEdit" title="上移" @click.stop="moveBlock(idx, -1)">上移</button>
                  <button type="button" class="btn btn-secondary" :data-testid="`block-down-${idx}`" :disabled="idx === blocks.length - 1 || !canEdit" title="下移" @click.stop="moveBlock(idx, 1)">下移</button>
                  <button type="button" class="btn btn-secondary" :data-testid="`block-remove-${idx}`" :disabled="!canEdit" style="color:var(--red)" @click.stop="deleteBlockIndex = idx">删除</button>
                </div>
              </div>
            </div>
            <div v-if="!blocks.length" class="hint" style="text-align:center;padding:14px 0">空白草稿 · 点击下方添加区块</div>
            <button type="button" class="btn btn-secondary" style="width:100%;margin-top:10px" :disabled="!canEdit || blocks.length >= MAX_BLOCKS" data-testid="add-block-btn" @click="openBlockLib">
              {{ blocks.length >= MAX_BLOCKS ? `已达上限 ${blocks.length} / ${MAX_BLOCKS}` : '添加区块' }}
            </button>
          </div>
        </div>

        <!-- 中：375 草稿预览画布 -->
        <div>
          <div class="dec-canvas-wrap">
            <div class="dec-canvas-label">375 × 812 草稿预览 · 线上仍为 {{ detail.published_version_no ? `v${detail.published_version_no}` : '未发布' }}</div>
            <div class="dec-canvas-phone">
              <div class="dec-canvas-head">{{ shopName }}</div>
              <div class="dec-canvas-scroll" data-testid="editor-canvas">
                <div
                  v-for="(b, idx) in blocks"
                  :key="b.key || idx"
                  class="dec-canvas-block"
                  :class="{ 'is-selected': selectedIndex === idx }"
                  :data-canvas-index="idx"
                  data-testid="canvas-block"
                  :data-block-type="b.type"
                  @click="selectedIndex = idx"
                >
                  <span class="dec-canvas-index">{{ idx }} {{ blockTypeLabel(b.type) }}</span>
                  <BlockPreviewCard :block="blockForCanvas(b)" :theme-color="theme?.primary_color || '#0071E3'" :theme-light="theme?.light_color || '#0D85FF'" :goods-lookup="goodsLookup" :editor-mode="true" />
                </div>
                <div v-if="!blocks.length" class="state-block" style="padding:60px 20px">
                  <div style="font-size:13px;font-weight:600">空白微页面</div>
                  <div class="hint" style="margin-top:6px">添加区块后按顺序纵向渲染；空页面发布后小程序降级为空态提示。</div>
                </div>
              </div>
              <div class="dec-canvas-foot">
                <div class="dec-phone-nav">
                  <div v-for="(n, i) in canvasNavItems" :key="i" class="dec-phone-nav-item" :class="{ 'is-active': i === 0 }" :style="i === 0 ? { color: theme?.primary_color || '#0071E3' } : {}">
                    <img v-if="n.icon_url" :src="n.icon_url" alt="" />
                    <span>{{ n.text }}</span>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- 右：区块属性面板 -->
        <div class="card" data-testid="prop-panel">
          <div class="card-head" style="padding:13px 16px">
            <div class="card-title" style="font-size:15px">
              区块属性
              <span v-if="selectedBlock" class="card-sub">· {{ blockTypeLabel(selectedBlock.type) }} {{ selectedBlock.type }}</span>
            </div>
            <span v-if="selectedBlock" class="chip chip-gray">第 {{ selectedIndex + 1 }} 个</span>
          </div>
          <div class="card-body" style="padding:15px 16px">
            <div v-if="!selectedBlock" class="empty-state" style="padding:32px 8px" data-testid="prop-empty">请在左侧选择或添加一个区块进行配置</div>

            <div v-else class="dec-prop-grid">
              <!-- 轮播 -->
              <template v-if="selectedBlock.type === 'banner'">
                <div class="field">
                  <label>图片 · {{ (selectedBlock.props.images || []).length }} / {{ MAX_BANNER_IMAGES }}</label>
                  <div class="dec-thumb-row">
                    <div v-for="(img, i) in selectedBlock.props.images || []" :key="i" class="dec-thumb-box">
                      <img :src="img.url" alt="" />
                      <button type="button" class="dec-thumb-del" title="移除该图" @click="removeBlockImage(i)">×</button>
                    </div>
                    <button type="button" class="btn btn-secondary btn-sm" style="height:66px" data-testid="banner-pick-images" @click="openBannerPicker">选图</button>
                  </div>
                  <div class="field-hint">图片走 05 素材选择器，存 asset_id 与原图 URL；发布时至少 1 张，缺图返回 BANNER_IMAGES_REQUIRED。</div>
                </div>
                <div class="field">
                  <label>自动播放间隔（秒，2–8）</label>
                  <input
                    :value="selectedBlock.props.interval_seconds"
                    class="input num"
                    type="number"
                    min="2"
                    max="8"
                    data-testid="banner-interval"
                    @input="selectedBlock && (selectedBlock.props = { ...selectedBlock.props, interval_seconds: Number(($event.target as HTMLInputElement).value) })"
                  />
                </div>
                <div class="field">
                  <label>轮播高度（80–600 px）</label>
                  <input
                    :value="selectedBlock.props.height"
                    class="input num"
                    type="number"
                    min="80"
                    max="600"
                    data-testid="banner-height"
                    @input="selectedBlock && (selectedBlock.props = { ...selectedBlock.props, height: Number(($event.target as HTMLInputElement).value) })"
                  />
                </div>
                <div class="field">
                  <label>点击跳转（可选）</label>
                  <LinkTargetInput :model-value="selectedBlock.props.link || null" :allowed-types="['page', 'product', 'category', 'coupon']" test-id="banner-link" @update:model-value="updateSimpleLink" />
                </div>
              </template>

              <!-- 图片 -->
              <template v-else-if="selectedBlock.type === 'image'">
                <div class="field">
                  <label>排版方式</label>
                  <div class="dec-radio-row">
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': selectedBlock.props.layout !== 'double' }" data-testid="image-layout-single" @click="selectedBlock.props = { ...selectedBlock.props, layout: 'single' }">单图</button>
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': selectedBlock.props.layout === 'double' }" data-testid="image-layout-double" @click="selectedBlock.props = { ...selectedBlock.props, layout: 'double' }">双列</button>
                  </div>
                </div>
                <div class="field">
                  <label>图片 · {{ (selectedBlock.props.images || []).length }} / 10</label>
                  <div class="dec-thumb-row">
                    <div v-for="(img, i) in selectedBlock.props.images || []" :key="i" class="dec-thumb-box">
                      <img :src="img.url" alt="" />
                      <button type="button" class="dec-thumb-del" title="移除该图" @click="removeBlockImage(i)">×</button>
                    </div>
                    <button type="button" class="btn btn-secondary btn-sm" style="height:66px" data-testid="image-pick-btn" @click="openImagePicker">选图</button>
                  </div>
                </div>
                <div class="field">
                  <label>点击跳转（可选）</label>
                  <LinkTargetInput :model-value="selectedBlock.props.link || null" :allowed-types="['page', 'product', 'category', 'coupon']" test-id="image-link" @update:model-value="updateSimpleLink" />
                </div>
              </template>

              <!-- 商品列表 -->
              <template v-else-if="selectedBlock.type === 'goods'">
                <div class="field">
                  <label>选品方式</label>
                  <div class="dec-radio-row">
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': selectedBlock.props.mode !== 'category' }" data-testid="goods-mode-manual" @click="selectedBlock.props = { ...selectedBlock.props, mode: 'manual' }">手动选品</button>
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': selectedBlock.props.mode === 'category' }" data-testid="goods-mode-category" @click="selectedBlock.props = { ...selectedBlock.props, mode: 'category' }">按分类展示</button>
                  </div>
                </div>
                <div class="field">
                  <label>列数</label>
                  <div class="dec-radio-row">
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': (selectedBlock.props.columns || 2) === 2 }" data-testid="goods-cols-2" @click="selectedBlock.props = { ...selectedBlock.props, columns: 2 }">2 列</button>
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': selectedBlock.props.columns === 3 }" data-testid="goods-cols-3" @click="selectedBlock.props = { ...selectedBlock.props, columns: 3 }">3 列</button>
                  </div>
                </div>
                <template v-if="selectedBlock.props.mode !== 'category'">
                  <button type="button" class="btn btn-secondary" data-testid="goods-open-picker" @click="productPickerOpen = true">选择 01 商品（已选 {{ (selectedBlock.props.product_ids || []).length }} 个）</button>
                  <div class="dec-chip-list" data-testid="goods-selected-list">
                    <div v-for="pid in selectedBlock.props.product_ids || []" :key="pid" class="dec-chip-row" :data-goods-id="pid">
                      <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">{{ goodsLookup[pid]?.name || `商品 #${pid}` }} <span class="hint">#{{ pid }}</span></span>
                      <button type="button" class="btn-link" style="color:var(--red)" @click="selectedBlock && (selectedBlock.props = { ...selectedBlock.props, product_ids: (selectedBlock.props.product_ids || []).filter((v: number) => v !== pid) })">移除</button>
                    </div>
                  </div>
                  <div class="field-hint">最多 30 个商品；已下架商品在小程序渲染时自动跳过（DEC-E-14）。</div>
                </template>
                <div v-else class="field">
                  <label>选择分类（01）</label>
                  <select v-model="goodsCategorySelectId" class="select" data-testid="goods-category-select" @change="applyGoodsCategoryFilter">
                    <option value="">请选择启用分类</option>
                    <option v-for="c in categoryOptions" :key="c.id" :value="c.id">{{ c.name }}（#{{ c.id }}）</option>
                  </select>
                  <div class="field-hint">当前分类：#{{ selectedBlock.props.category_id || '未选' }}（含二级子分类上架商品，最多 30 个）</div>
                </div>
              </template>

              <!-- 分类导航 -->
              <template v-else-if="selectedBlock.type === 'category'">
                <div class="field">
                  <label>分类项 · {{ (selectedBlock.props.items || []).length }} / {{ MAX_CATEGORY_ITEMS }}</label>
                  <button type="button" class="btn btn-secondary" data-testid="category-open-picker" @click="categoryPickerOpen = true">选择 01 分类（发布需 2–10 个）</button>
                </div>
                <div>
                  <div v-for="(it, idx) in selectedBlock.props.items || []" :key="`${it.category_id}-${idx}`" class="dec-cat-icon-row" :data-category-id="it.category_id" data-testid="category-item-row">
                    <div class="dec-cat-icon-thumb">
                      <img v-if="it.icon_url" :src="it.icon_url" alt="" />
                      <Icon v-else name="img" :size="16" />
                    </div>
                    <div style="flex:1;min-width:0">
                      <input class="input" style="height:28px;font-size:12px" :value="it.name || ''" placeholder="分类显示名" :data-testid="`category-name-${idx}`" @input="setCategoryName(idx, ($event.target as HTMLInputElement).value)" />
                      <div style="display:flex;gap:6px;margin-top:4px">
                        <button type="button" class="btn btn-sm btn-secondary" :data-testid="`category-icon-btn-${idx}`" @click="openCategoryIconPicker(idx)">{{ it.icon_asset_id ? '更换图标' : '选图标（必填）' }}</button>
                        <button type="button" class="btn btn-sm btn-secondary" :disabled="idx === 0" @click="moveCategoryItem(idx, -1)">上移</button>
                        <button type="button" class="btn btn-sm btn-secondary" :disabled="idx >= (selectedBlock.props.items || []).length - 1" @click="moveCategoryItem(idx, 1)">下移</button>
                        <button type="button" class="btn btn-sm btn-secondary" style="color:var(--red)" @click="removeCategoryItem(idx)">删除</button>
                      </div>
                    </div>
                  </div>
                  <div class="field-hint">图标走 05 素材选择器；发布时缺少图标返回 400，分类停用后渲染隐藏。</div>
                </div>
              </template>

              <!-- 富文本 -->
              <template v-else-if="selectedBlock.type === 'richtext'">
                <div class="field">
                  <label>富文本内容（HTML，入库服务端白名单清洗）</label>
                  <div class="dec-richtext-bar">
                    <button type="button" class="btn btn-secondary" @click="insertRichTag('strong')"><b>B</b> 加粗</button>
                    <button type="button" class="btn btn-secondary" @click="insertRichTag('h3')">H 小标题</button>
                    <button type="button" class="btn btn-secondary" @click="insertRichTag('ul')">列表</button>
                    <button type="button" class="btn btn-secondary" data-testid="richtext-insert-img" @click="openRichImagePicker">插入 05 图片</button>
                  </div>
                  <textarea ref="richTextareaRef" v-model="selectedBlock.props.html" class="dec-textarea" rows="7" data-testid="richtext-html"></textarea>
                  <div class="field-hint">含 &lt;script&gt;、on* 事件属性或 javascript: 链接会被自动过滤，不会执行（DEC-E-17）。</div>
                </div>
                <div class="field">
                  <label>实时安全预览</label>
                  <!-- eslint-disable-next-line vue/no-v-html -- 内容经客户端 sanitizeRichHtml 与服务端白名单双层清洗 -->
                  <div class="dec-rich" style="border:1px solid var(--line);border-radius:10px" v-html="sanitizeRichHtml(String(selectedBlock.props.html || ''))"></div>
                </div>
              </template>

              <!-- 优惠券 -->
              <template v-else-if="selectedBlock.type === 'coupon'">
                <div class="field">
                  <label>券模板 ID（最多 {{ MAX_COUPONS }} 张，当前 {{ (selectedBlock.props.coupon_template_ids || []).length }} 张）</label>
                  <div style="display:flex;gap:6px">
                    <input v-model="couponIdInput" class="input num" placeholder="多个 ID 用逗号分隔，如 101, 102" data-testid="coupon-add-input" @keyup.enter="addCouponIds" />
                    <button type="button" class="btn btn-secondary" data-testid="coupon-add-btn" @click="addCouponIds">添加</button>
                  </div>
                  <div v-if="couponError" class="field-error" data-testid="coupon-error">{{ couponError }}</div>
                  <div class="dec-chip-list">
                    <div v-for="cid in selectedBlock.props.coupon_template_ids || []" :key="cid" class="dec-chip-row">
                      <span>券模板 #{{ cid }}</span>
                      <button type="button" class="btn-link" style="color:var(--red)" @click="removeCouponId(cid)">移除</button>
                    </div>
                  </div>
                  <div class="field-hint">仅引用 10 已启用券模板；券停用或 10 未联通时小程序端整块隐藏（DEC-E-15），不影响其它区块。</div>
                </div>
              </template>

              <!-- 公告 -->
              <template v-else-if="selectedBlock.type === 'notice'">
                <div class="field">
                  <label>公告文字 <span class="hint" style="margin-left:auto">{{ String(selectedBlock.props.text || '').length }} / 200</span></label>
                  <textarea v-model="selectedBlock.props.text" class="dec-textarea" rows="3" placeholder="输入公告文字，发布时不能为空" data-testid="notice-text"></textarea>
                </div>
                <div class="field">
                  <label>展示模式</label>
                  <div class="dec-radio-row">
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': selectedBlock.props.mode !== 'static' }" data-testid="notice-mode-scroll" @click="selectedBlock.props = { ...selectedBlock.props, mode: 'scroll' }">单行滚动</button>
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': selectedBlock.props.mode === 'static' }" data-testid="notice-mode-static" @click="selectedBlock.props = { ...selectedBlock.props, mode: 'static' }">两行静态</button>
                  </div>
                </div>
                <div class="field">
                  <label>点击跳转（可选）</label>
                  <LinkTargetInput :model-value="selectedBlock.props.link || null" :allowed-types="['page', 'product', 'category', 'coupon', 'community', 'mine']" test-id="notice-link" @update:model-value="updateNoticeLink" />
                </div>
              </template>

              <div style="border-top:1px solid var(--line);padding-top:12px;display:flex;gap:8px;flex-wrap:wrap">
                <button type="button" class="btn btn-sm btn-secondary" :disabled="selectedIndex === 0" data-testid="prop-move-up" @click="moveBlock(selectedIndex, -1)">上移区块</button>
                <button type="button" class="btn btn-sm btn-secondary" :disabled="selectedIndex >= blocks.length - 1" data-testid="prop-move-down" @click="moveBlock(selectedIndex, 1)">下移区块</button>
                <button type="button" class="btn btn-sm btn-secondary" data-testid="prop-copy-block" @click="duplicateBlock(selectedIndex)">复制区块</button>
                <button type="button" class="btn btn-sm btn-danger" :disabled="!canEdit" data-testid="prop-delete-block" @click="deleteBlockIndex = selectedIndex">删除区块</button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </template>

    <!-- M2 区块库 -->
    <div v-if="blockLibOpen" class="modal-mask" @click.self="blockLibOpen = false">
      <div class="dialog" style="width:600px" role="dialog" aria-label="添加区块" data-testid="block-lib-modal">
        <div class="dialog-head">
          <div><div class="dialog-title">添加区块</div><div class="dialog-sub">插入到页面末尾，按顺序渲染，不支持自由拖拽定位</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="blockLibOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div v-if="blockLibError || blocks.length >= MAX_BLOCKS" class="dec-alert dec-alert-warn" style="margin:0" data-testid="block-limit-alert">
            {{ blockLibError || `已达单页上限 ${MAX_BLOCKS} 个区块，再添加将被 400 BLOCK_LIMIT 拒绝，请先删除现有区块。` }}
          </div>
          <div style="display:grid;grid-template-columns:1fr 1fr;gap:10px">
            <button
              v-for="(meta, type) in BLOCK_TYPE_META"
              :key="type"
              type="button"
              class="dec-terms-item"
              :class="{ 'is-active': libSelectedType === type }"
              style="text-align:left;margin:0;padding:12px"
              :data-testid="`block-lib-${type}`"
              @click="libSelectedType = type as BlockType"
            >
              <div style="font-weight:600;font-size:13px">{{ meta.label }}</div>
              <div class="hint" style="margin-top:4px">{{ meta.desc }}</div>
            </button>
          </div>
          <div class="hint">当前 {{ blocks.length }} / {{ MAX_BLOCKS }} 个区块；图片与图标在属性面板通过 05 素材选择器选择。</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" @click="blockLibOpen = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="blocks.length >= MAX_BLOCKS" data-testid="block-lib-confirm" @click="confirmAddBlock">添加所选区块</button>
        </div>
      </div>
    </div>

    <!-- M8 删除区块 -->
    <div v-if="deleteBlockTarget" class="modal-mask" @click.self="deleteBlockIndex = null">
      <div class="dialog" role="dialog" aria-label="删除区块确认" data-testid="delete-block-modal">
        <div class="dialog-head">
          <div><div class="dialog-title">删除区块 · {{ blockTypeLabel(deleteBlockTarget.type) }}</div><div class="dialog-sub">{{ blockSummary(deleteBlockTarget) }}</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="deleteBlockIndex = null"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="danger-box">仅从当前草稿移除，其它区块序号前移；线上版本不受影响，直到再次发布。图片素材引用在保存后同步核减（若线上仍引用则保留引用计数）。</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" @click="deleteBlockIndex = null">取消</button>
          <button type="button" class="btn btn-danger" data-testid="confirm-delete-block" @click="confirmDeleteBlock">确认删除</button>
        </div>
      </div>
    </div>

    <AssetPickerDialog
      :open="assetPicker.open"
      :mode="assetPicker.mode"
      :limit="assetPicker.limit"
      :selected-ids="assetPicker.selectedIds"
      :title="assetPicker.title"
      caller-label="06 店铺装修"
      @close="assetPicker.open = false"
      @confirm="onAssetsPicked"
    />
    <ProductPickerDialog :open="productPickerOpen" :selected-ids="selectedBlock?.type === 'goods' ? (selectedBlock.props.product_ids || []) : []" :max="30" @close="productPickerOpen = false" @confirm="onProductsPicked" />
    <CategoryPickerDialog :open="categoryPickerOpen" :selected-ids="selectedBlock?.type === 'category' ? (selectedBlock.props.items || []).map((it: Record<string, any>) => Number(it.category_id)) : []" :max="MAX_CATEGORY_ITEMS" @close="categoryPickerOpen = false" @confirm="onCategoriesPicked" />
    <VersionsDialog :open="versionsOpen" :page-id="detail?.id || null" :can-publish="canPublish" @close="versionsOpen = false" @rolledback="onRolledback" />
    <PublishPageDialog
      :open="publishOpen"
      :page="detail"
      :blocks="blocks"
      :can-publish="canPublish"
      :flush-draft="flushDraftForPublish"
      @close="publishOpen = false"
      @published="onPublished"
      @summary-synced="onSummarySynced"
    />
  </section>
</template>
