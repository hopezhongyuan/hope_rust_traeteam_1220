<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue';
import Icon from '../components/Icon.vue';
import AssetPickerDialog from '../components/assets/AssetPickerDialog.vue';
import BlockPreviewCard, { type GoodsDisplayItem } from '../components/decoration/BlockPreviewCard.vue';
import MpTabBarPreview from '../components/decoration/MpTabBarPreview.vue';
import CategoryPickerDialog from '../components/decoration/CategoryPickerDialog.vue';
import CouponPickerDialog from '../components/decoration/CouponPickerDialog.vue';
import LinkPicker from '../components/decoration/LinkPicker.vue';
import ProductPickerDialog from '../components/decoration/ProductPickerDialog.vue';
import PublishPageDialog from '../components/decoration/PublishPageDialog.vue';
import VersionsDialog from '../components/decoration/VersionsDialog.vue';
import { api } from '../api/endpoints';
import { marketingApi, type CouponTemplateItem } from '../api/marketing';
import type { CategoryAdminItem, PickerSelected, ProductAdminListItem } from '../api/types';
import {
  decorationApi,
  type BlockType,
  type DecoBlock,
  type DecorationLink,
  type DecorationWarning,
  type PageDetail,
  type PagePublishResponse,
  type PageSummary,
  type ThemeView,
} from '../api/decoration';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatBeijingDateTime } from '../utils/format';
import { restoreFocusTo, vFocusTrap, type FocusRootLike, type FocusableElementLike } from '../utils/dialogFocus';
import {
  BLOCK_TYPE_META,
  MAX_BANNER_IMAGES,
  MAX_BLOCKS,
  MAX_CATEGORY_ITEMS,
  MAX_COUPONS,
  blockSummary,
  blockTypeLabel,
  buildPreviewUrl,
  canvasScrollTopForBlock,
  cloneBlocks,
  couponAmountText,
  couponConditionText,
  couponStateChipClass,
  couponStateLabel,
  couponValidityLabel,
  buildPublishChecks,
  describeDecorationError,
  extractCouponIssue,
  imagePickerConfig,
  insertBlockAt,
  missingCouponCard,
  moveBlockTo,
  moveItemInArray,
  pageStatusChipClass,
  pageStatusLabel,
  removeAtIndex,
  sanitizeRichHtml,
  toCouponCard,
  trimImagesForLayout,
  validateBlockLinks,
  type CouponLookupCard,
  type CouponValidationIssue,
} from '../utils/decoration';

const pageId = computed(() => Number(route.query.id));
const detail = ref<PageDetail | null>(null);
const pageName = ref('');
const blocks = ref<DecoBlock[]>([]);
const selectedIndex = ref(0);
const loading = ref(true);
const loadError = ref('');
const loadErrorCode = ref('');
const canvasScrollRef = ref<HTMLElement | null>(null);
const locatedBlockIndex = ref<number | null>(null);
const highlightField = ref('');
const touchedFields = reactive(new Set<string>());

const theme = ref<ThemeView | null>(null);
const shopName = ref('HOPE 严选');
const onlineNav = ref<{ items: Record<string, any>[]; fallback?: boolean } | null>(null);

const goodsLookup = reactive<Record<number, GoodsDisplayItem>>({});
const couponLookup = reactive<Record<number, CouponLookupCard>>({});
const categoryGoodsCache = reactive<Record<number, GoodsDisplayItem[]>>({});

// 券校验提示：阻断项（保存/发布错误定位）、黄色警告（未开始/已结束）、定位高亮
const saveIssue = ref<CouponValidationIssue | null>(null);
const couponWarnings = ref<DecorationWarning[]>([]);
const couponHighlight = ref<{ blockIndex: number; couponId: number } | null>(null);

const selectedBlock = computed<DecoBlock | null>(() => blocks.value[selectedIndex.value] || null);
const canEdit = computed(() => session.hasPermission('decoration:edit'));
const canPublish = computed(() => session.hasPermission('decoration:publish'));

// ---------------- 自动保存与未保存本地恢复 ----------------

type SaveState = 'idle' | 'dirty' | 'saving' | 'saved' | 'error';
const saveState = ref<SaveState>('idle');
const saveError = ref('');
const saveErrorCode = ref('');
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
  if (couponHighlight.value && couponHighlight.value.blockIndex !== selectedIndex.value) couponHighlight.value = null;
  if (locatedBlockIndex.value !== null && locatedBlockIndex.value !== selectedIndex.value) {
    locatedBlockIndex.value = null;
    highlightField.value = '';
  }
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
    saveError.value = '当前账号缺少编辑权限，无法保存';
    saveErrorCode.value = 'FORBIDDEN · HTTP 403 · decoration:edit';
    throw new Error(saveError.value);
  }
  const name = pageName.value.trim();
  if (!name || Array.from(name).length > 30) {
    saveState.value = 'error';
    saveError.value = '微页面名称必填且不能超过 30 字，草稿未保存';
    saveErrorCode.value = '';
    throw new Error(saveError.value);
  }
  const linkCheck = validateBlockLinks(blocks.value);
  if (!linkCheck.ok) {
    saveState.value = 'error';
    saveError.value = `${linkCheck.message}，草稿未保存`;
    saveErrorCode.value = 'LINK_INVALID';
    saveIssue.value = null;
    localDirty.value = true;
    writeLocalBackup();
    throw new Error(saveError.value);
  }

  saveState.value = 'saving';
  saveError.value = '';
  saveErrorCode.value = '';
  saveIssue.value = null;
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
      saveErrorCode.value = '';
      recoveredLocal.value = false;
      clearLocalBackup();
    } else {
      saveState.value = 'dirty';
      scheduleAutosave();
    }
    couponWarnings.value = Array.isArray(res.warnings) ? res.warnings : [];
    saveIssue.value = null;
    detail.value = { ...detail.value, name: res.name, status: res.status, has_unpublished: res.has_unpublished, published_version_no: res.published_version_no, updated_at: res.updated_at, warnings: couponWarnings.value };
    lastSavedAt.value = formatBeijingDateTime(new Date().toISOString());
    void resolveMissingGoods();
    void resolveMissingCoupons();
  } catch (err) {
    saveState.value = 'error';
    localDirty.value = true;
    const view = describeDecorationError(err, '草稿保存失败');
    saveError.value = view.banner;
    saveErrorCode.value = view.codeText;
    saveIssue.value = extractCouponIssue(err);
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
    loadError.value = '缺少有效的微页面 ID 参数（?id=微页面ID）';
    loading.value = false;
    return;
  }
  if (initial) loading.value = true;
  loadError.value = '';
  loadErrorCode.value = '';
  try {
    const res = await decorationApi.getPage(pageId.value);
    detail.value = res;
    pageName.value = res.name;
    blocks.value = cloneBlocks(res.blocks || res.draft_json || []);
    lastSavedSignature = currentSignature();
    saveState.value = 'saved';
    saveError.value = '';
    localDirty.value = false;
    lastSavedAt.value = formatBeijingDateTime(res.updated_at);
    selectedIndex.value = Math.min(selectedIndex.value, Math.max(0, blocks.value.length - 1));
    recoveredLocal.value = false;
    saveIssue.value = null;
    couponWarnings.value = Array.isArray(res.warnings) ? res.warnings : [];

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
    void resolveMissingCoupons();
  } catch (err) {
    const view = describeDecorationError(err, '加载微页面详情失败');
    loadError.value = view.banner;
    loadErrorCode.value = view.codeText;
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
  saveErrorCode.value = '';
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
    onlineNav.value = await decorationApi.getOnlineNav();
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

/** 补齐草稿券区块引用的券模板信息（券名/面额/门槛/有效期/启停），用于编辑回显与发布预检。 */
async function resolveMissingCoupons(): Promise<void> {
  const ids = new Set<number>();
  for (const b of blocks.value) {
    if (b.type !== 'coupon') continue;
    for (const raw of b.props.coupon_template_ids || []) {
      const id = Number(raw);
      if (Number.isInteger(id) && id > 0 && !couponLookup[id]) ids.add(id);
    }
  }
  for (const id of [...ids].slice(0, 30)) {
    try {
      const item = await marketingApi.coupon(id);
      couponLookup[id] = toCouponCard(item);
    } catch (err) {
      if ((err as { status?: number })?.status === 404) couponLookup[id] = missingCouponCard(id);
      // 403（缺少 marketing:read）或网络异常：不标记为缺失，保存/发布仍由服务端校验
    }
  }
}

function blockForCanvas(b: DecoBlock): DecoBlock {
  if (b.type === 'goods' && b.props.mode === 'category' && !b.props.items) {
    return { ...b, props: { ...b.props, items: categoryGoodsCache[Number(b.props.category_id)] || [] } };
  }
  return b;
}

// ---------------- 区块操作 ----------------

const blockLibOpen = ref(false);
const libSelectedType = ref<BlockType>('banner');
const blockLibError = ref('');
const insertIndex = ref(0);

function openBlockLib(atIndex?: number, fromMenu?: boolean): void {
  blockLibError.value = '';
  libSelectedType.value = 'banner';
  insertIndex.value = typeof atIndex === 'number' ? Math.max(0, Math.min(blocks.value.length, atIndex)) : blocks.value.length;
  if (typeof fromMenu === 'boolean') blockLibFromMenu.value = fromMenu;
  else if (atIndex === undefined) blockLibFromMenu.value = false;
  blockLibOpen.value = true;
}

function confirmAddBlock(): void {
  const res = insertBlockAt(blocks.value, libSelectedType.value, insertIndex.value);
  if (!res.ok) {
    blockLibError.value = res.message;
    return;
  }
  clearCouponIssue();
  blocks.value = res.blocks;
  blockLibOpen.value = false;
  locateBlock(res.index);
}

function clearCouponIssue(): void {
  saveIssue.value = null;
  couponHighlight.value = null;
}

function selectBlock(index: number, scroll = true): void {
  if (index < 0 || index >= blocks.value.length) return;
  selectedIndex.value = index;
  if (scroll) locateBlock(index);
}

function moveBlock(index: number, delta: -1 | 1): void {
  const target = index + delta;
  const next = moveBlockTo(blocks.value, index, target);
  if (!next) return;
  clearCouponIssue();
  blocks.value = next;
  selectedIndex.value = target;
  locatedBlockIndex.value = target;
  highlightField.value = '';
  void nextTick(() => scrollCanvasToBlock(target));
}

function duplicateBlock(index: number): void {
  if (blocks.value.length >= MAX_BLOCKS) {
    showToast(`单页最多 ${MAX_BLOCKS} 个区块，请先删除不需要的区块`);
    return;
  }
  const src = blocks.value[index];
  const copy: DecoBlock = { ...JSON.parse(JSON.stringify(src)), key: `${src.key || 'blk'}_copy_${Date.now().toString(36)}` };
  clearCouponIssue();
  const next = [...blocks.value];
  next.splice(index + 1, 0, copy);
  blocks.value = next;
  locateBlock(index + 1);
}

const dragFromIndex = ref<number | null>(null);
const dragOverIndex = ref<number | null>(null);

function onBlockDragStart(index: number, event: DragEvent): void {
  if (!canEdit.value) {
    event.preventDefault();
    return;
  }
  dragFromIndex.value = index;
  dragOverIndex.value = index;
  if (event.dataTransfer) {
    event.dataTransfer.effectAllowed = 'move';
    event.dataTransfer.setData('text/plain', String(index));
  }
}

function onBlockDragOver(index: number, event: DragEvent): void {
  if (dragFromIndex.value === null) return;
  event.preventDefault();
  dragOverIndex.value = index;
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'move';
}

function onBlockDrop(index: number): void {
  const from = dragFromIndex.value;
  dragFromIndex.value = null;
  dragOverIndex.value = null;
  if (from === null || from === index) return;
  const next = moveBlockTo(blocks.value, from, index);
  if (!next) return;
  clearCouponIssue();
  blocks.value = next;
  selectedIndex.value = index;
  locatedBlockIndex.value = index;
  highlightField.value = '';
  void nextTick(() => scrollCanvasToBlock(index));
}

function onBlockDragEnd(): void {
  dragFromIndex.value = null;
  dragOverIndex.value = null;
}

// 左栏结构项「更多」菜单：上移/下移/下方插入/复制/删除收纳于此，操作仍可达
const openBlockMenu = ref<number | null>(null);
const structureListRef = ref<HTMLElement | null>(null);
const blockMoreButtons = new Map<number, HTMLButtonElement>();
const blockMenuEls = new Map<number, HTMLElement>();

function setBlockMoreRef(index: number, el: unknown): void {
  if (el && typeof (el as HTMLElement).focus === 'function') blockMoreButtons.set(index, el as HTMLButtonElement);
  else blockMoreButtons.delete(index);
}

function setBlockMenuRef(index: number, el: unknown): void {
  if (el && typeof (el as HTMLElement).scrollIntoView === 'function') blockMenuEls.set(index, el as HTMLElement);
  else blockMenuEls.delete(index);
}

function blockMoreButtonNear(index: number): HTMLButtonElement | null {
  const count = blocks.value.length;
  if (!count) return null;
  const start = Math.max(0, Math.min(index, count - 1));
  for (let d = 0; d < count; d += 1) {
    const before = blockMoreButtons.get(start - d);
    if (before) return before;
    const after = blockMoreButtons.get(start + d);
    if (after) return after;
  }
  return null;
}

function addBlockButtonEl(): HTMLElement | null {
  return typeof document !== 'undefined' ? (document.querySelector('[data-testid="add-block-btn"]') as HTMLElement | null) : null;
}

/** 菜单关闭/动作后把焦点交还对应「更多」按钮；目标已变（如删除）则回退到就近可聚焦元素。 */
function focusBlockMenuReturn(index: number): void {
  void nextTick(() => {
    const preferred = blockMoreButtonNear(index) || addBlockButtonEl();
    restoreFocusTo(
      preferred as unknown as FocusableElementLike | null,
      (structureListRef.value || null) as unknown as FocusRootLike | null,
    );
  });
}

/** 菜单展开后自动滚入可视区，避免长列表底部菜单落在容器可视区外。 */
function scrollBlockMenuIntoView(index: number): void {
  const menu = blockMenuEls.get(index);
  if (!menu) return;
  try {
    menu.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  } catch {
    /* 测试/旧环境不支持 scrollIntoView 时忽略 */
  }
}

function toggleBlockMenu(index: number): void {
  if (openBlockMenu.value === index) {
    openBlockMenu.value = null;
    focusBlockMenuReturn(index);
    return;
  }
  openBlockMenu.value = index;
  void nextTick(() => scrollBlockMenuIntoView(index));
}

function closeBlockMenu(options: { restoreFocus?: boolean; focusIndex?: number } = {}): void {
  const index = openBlockMenu.value;
  if (index === null) return;
  openBlockMenu.value = null;
  if (options.restoreFocus !== false) focusBlockMenuReturn(options.focusIndex ?? index);
}

function onBlockMenuDocumentClick(): void {
  if (openBlockMenu.value === null) return;
  const index = openBlockMenu.value;
  const active = typeof document !== 'undefined' ? (document.activeElement as HTMLElement | null) : null;
  const menuEl = blockMenuEls.get(index);
  // 焦点在菜单内或落在空白处时归还「更多」按钮；若用户点了其它可聚焦控件则不抢焦点
  const shouldRestore = !active || active === document.body || Boolean(menuEl && menuEl.contains(active));
  closeBlockMenu({ restoreFocus: shouldRestore });
}

const deleteBlockIndex = ref<number | null>(null);
const deleteBlockOriginIndex = ref(0);
const deleteBlockFromMenu = ref(false);
const blockLibFromMenu = ref(false);

function openDeleteBlock(index: number, fromMenu = false): void {
  deleteBlockOriginIndex.value = index;
  deleteBlockFromMenu.value = fromMenu;
  deleteBlockIndex.value = index;
}

function blockLibReturnFocus(): HTMLElement | null {
  if (!blockLibFromMenu.value) return null;
  return blockMoreButtonNear(insertIndex.value) || addBlockButtonEl();
}

function deleteBlockReturnFocus(): HTMLElement | null {
  if (!deleteBlockFromMenu.value) return null;
  return blockMoreButtonNear(deleteBlockOriginIndex.value) || addBlockButtonEl();
}

function runBlockMenuAction(idx: number, action: 'up' | 'down' | 'insert' | 'copy' | 'delete'): void {
  openBlockMenu.value = null;
  if (action === 'up') {
    moveBlock(idx, -1);
    focusBlockMenuReturn(idx - 1);
  } else if (action === 'down') {
    moveBlock(idx, 1);
    focusBlockMenuReturn(idx + 1);
  } else if (action === 'insert') {
    blockLibFromMenu.value = true;
    openBlockLib(idx + 1);
  } else if (action === 'copy') {
    duplicateBlock(idx);
    focusBlockMenuReturn(idx + 1);
  } else {
    openDeleteBlock(idx, true);
  }
}

const deleteBlockTarget = computed(() => (deleteBlockIndex.value !== null ? blocks.value[deleteBlockIndex.value] : null));

function confirmDeleteBlock(): void {
  const idx = deleteBlockIndex.value;
  if (idx === null) return;
  clearCouponIssue();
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
  markTouched('product_ids');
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
  markTouched('items');
  categoryPickerOpen.value = false;
}

function applyGoodsCategoryFilter(): void {
  const cid = Number(goodsCategorySelectId.value);
  if (!selectedBlock.value || selectedBlock.value.type !== 'goods' || !cid) return;
  selectedBlock.value.props = { ...selectedBlock.value.props, mode: 'category', category_id: cid };
  goodsCategorySelectId.value = '';
  markTouched('category_id');
}

function removeCategoryItem(idx: number): void {
  if (!selectedBlock.value) return;
  const items = (selectedBlock.value.props.items || []).filter((_: unknown, i: number) => i !== idx);
  selectedBlock.value.props = { ...selectedBlock.value.props, items };
  markTouched('items');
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
  markTouched(`category-name-${idx}`);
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
  assetPicker.title = '选择轮播图（1–10 张）';
  assetPicker.open = true;
}

function openImagePicker(): void {
  // 单图模式打开单选选择器（只回填 1 张）；双列模式才允许多选最多 10 张
  const cfg = imagePickerConfig(selectedBlock.value?.props.layout);
  assetPicker.mode = cfg.mode;
  assetPicker.limit = cfg.limit;
  assetPicker.selectedIds = (selectedBlock.value?.props.images || []).map((i: Record<string, any>) => i.asset_id).filter(Boolean);
  assetPicker.target = 'image';
  assetPicker.title = cfg.title;
  assetPicker.open = true;
}

function setImageLayout(layout: 'single' | 'double'): void {
  if (!selectedBlock.value) return;
  const images = trimImagesForLayout(selectedBlock.value.props.images || [], layout);
  selectedBlock.value.props = { ...selectedBlock.value.props, layout, images };
  markTouched('images');
}

function openCategoryIconPicker(idx: number): void {
  const item = selectedBlock.value?.props.items?.[idx];
  assetPicker.mode = 'single';
  assetPicker.limit = 1;
  assetPicker.selectedIds = item?.icon_asset_id ? [item.icon_asset_id] : [];
  assetPicker.target = 'catIcon';
  assetPicker.catIdx = idx;
  assetPicker.title = '选择分类图标';
  assetPicker.open = true;
}

function openRichImagePicker(): void {
  assetPicker.mode = 'multiple';
  assetPicker.limit = 5;
  assetPicker.selectedIds = [];
  assetPicker.target = 'richImg';
  assetPicker.title = '插入正文图片';
  assetPicker.open = true;
}

function onAssetsPicked(picked: PickerSelected[]): void {
  const b = selectedBlock.value;
  if (!b) return;
  if (assetPicker.target === 'banner' || assetPicker.target === 'image') {
    const prev = Array.isArray(b.props.images) ? b.props.images : [];
    const prevMap = new Map(prev.map((it: Record<string, any>) => [it.asset_id, it]));
    const limit = assetPicker.target === 'image' && assetPicker.mode === 'single' ? 1 : assetPicker.limit;
    b.props = {
      ...b.props,
      images: picked.slice(0, limit).map((a) => ({ ...(prevMap.get(a.asset_id) || {}), asset_id: a.asset_id, url: a.url })),
    };
    markTouched('images');
  } else if (assetPicker.target === 'catIcon') {
    const a = picked[0];
    if (a) {
      const items = (b.props.items || []).map((it: Record<string, any>, i: number) =>
        i === assetPicker.catIdx ? { ...it, icon_asset_id: a.asset_id, icon_url: a.url } : it,
      );
      b.props = { ...b.props, items };
      markTouched(`category-icon-${assetPicker.catIdx}`);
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
  markTouched('images');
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

// ---------------- 优惠券选择器（按名称搜索，最多 6 张） ----------------

const couponPickerOpen = ref(false);

const selectedCouponIds = computed<number[]>(() => {
  const raw = selectedBlock.value?.type === 'coupon' ? selectedBlock.value.props.coupon_template_ids : [];
  return Array.isArray(raw)
    ? raw.map((v: unknown) => Number(v)).filter((n: number, i: number, arr: number[]) => Number.isInteger(n) && n > 0 && arr.indexOf(n) === i)
    : [];
});

function couponDisplayName(id: number): string {
  const card = couponLookup[id];
  if (!card) return '优惠券（券信息加载中…）';
  if (card.missing) return `已失效券模板 #${id}`;
  return card.name || '未命名券';
}

function couponDisplayMeta(id: number): string {
  const card = couponLookup[id];
  if (!card) return '正在读取券面信息…';
  if (card.missing) return '券模板不存在或已删除，请移除后再保存/发布';
  return `面额 ${couponAmountText(card.amount)} · 门槛 ${couponConditionText(card.threshold)} · 有效期 ${couponValidityLabel(card)}`;
}

function couponDisplayState(id: number): string {
  const card = couponLookup[id];
  if (!card) return '';
  if (card.missing) return 'missing';
  if (card.status === 'disabled') return 'disabled';
  return card.state || '';
}

function isCouponHighlighted(id: number): boolean {
  if (couponHighlight.value && couponHighlight.value.blockIndex === selectedIndex.value && couponHighlight.value.couponId === id) return true;
  return Boolean(saveIssue.value && saveIssue.value.blockIndex === selectedIndex.value && saveIssue.value.couponTemplateId === id);
}

function onCouponsPicked(items: CouponTemplateItem[]): void {
  if (!selectedBlock.value || selectedBlock.value.type !== 'coupon') return;
  const ids: number[] = [];
  for (const it of items) {
    const id = Number(it?.id);
    if (!Number.isInteger(id) || id <= 0 || ids.includes(id)) continue;
    if (ids.length >= MAX_COUPONS) break;
    ids.push(id);
    if (it.name) couponLookup[id] = toCouponCard(it);
  }
  clearCouponIssue();
  selectedBlock.value.props = { ...selectedBlock.value.props, coupon_template_ids: ids };
  markTouched('coupon_template_ids');
  couponPickerOpen.value = false;
  void resolveMissingCoupons();
}

function removeCoupon(id: number): void {
  if (!selectedBlock.value) return;
  clearCouponIssue();
  selectedBlock.value.props = {
    ...selectedBlock.value.props,
    coupon_template_ids: (selectedBlock.value.props.coupon_template_ids || []).filter((v: number) => Number(v) !== id),
  };
  markTouched('coupon_template_ids');
}

function fieldKey(blockIndex: number, field: string, couponId?: number): string {
  return `${blockIndex}:${field}${couponId ? `:${couponId}` : ''}`;
}

function markTouched(field: string, blockIndex = selectedIndex.value, couponId?: number): void {
  touchedFields.add(fieldKey(blockIndex, field, couponId));
}

const fieldChecks = computed(() => buildPublishChecks(blocks.value, undefined, couponLookup));

function fieldError(blockIndex: number, field: string, couponId?: number): string {
  const highlighted = highlightField.value === field && selectedIndex.value === blockIndex;
  const couponHighlighted = Boolean(couponId && isCouponHighlighted(couponId));
  const touched = touchedFields.has(fieldKey(blockIndex, field, couponId)) || Boolean(couponId && touchedFields.has(fieldKey(blockIndex, 'coupon_template_ids')));
  if (!touched && !highlighted && !couponHighlighted) return '';
  const issue = fieldChecks.value.find((c) =>
    !c.ok && c.blockIndex === blockIndex && c.field === field && (couponId ? c.couponTemplateId === couponId : true),
  );
  return issue ? (issue.reason || issue.detail) : '';
}

function hasFieldError(blockIndex: number, field: string, couponId?: number): boolean {
  return Boolean(fieldError(blockIndex, field, couponId));
}

/** 滚动中间画布到指定区块（按画布滚动容器居中，不依赖页面整体滚动）。 */
function scrollCanvasToBlock(blockIndex: number): void {
  const container = canvasScrollRef.value;
  if (!container) return;
  const el = container.querySelector(`[data-canvas-index="${blockIndex}"]`) as HTMLElement | null;
  if (!el) return;
  if (typeof el.scrollIntoView === 'function') {
    el.scrollIntoView({ block: 'center', behavior: 'smooth' });
    return;
  }
  container.scrollTop = canvasScrollTopForBlock(container.clientHeight, el.offsetTop, el.offsetHeight);
}

/** 定位到指定区块/字段/券：画布滚动并高亮区块，属性面板滚动并高亮字段。 */
function locateBlock(blockIndex: number, options: { couponId?: number; field?: string; key?: string } = {}): void {
  if (!Number.isInteger(blockIndex) || blockIndex < 0 || blockIndex >= blocks.value.length) return;
  selectedIndex.value = blockIndex;
  locatedBlockIndex.value = blockIndex;
  highlightField.value = options.field || '';
  if (options.couponId && options.couponId > 0) {
    couponHighlight.value = { blockIndex, couponId: options.couponId };
    touchedFields.add(fieldKey(blockIndex, `coupon-${options.couponId}`, options.couponId));
  } else {
    couponHighlight.value = null;
  }
  if (options.field) touchedFields.add(fieldKey(blockIndex, options.field, options.couponId));
  void nextTick(() => {
    scrollCanvasToBlock(blockIndex);
    if (typeof document === 'undefined') return;
    let selector = '';
    if (options.couponId && options.couponId > 0) selector = `[data-testid="coupon-picked-${options.couponId}"]`;
    else if (options.field) selector = `[data-field="${options.field}"]`;
    const target = (selector ? document.querySelector(selector) : null) || document.querySelector('[data-testid="prop-panel"]');
    if (target && typeof (target as HTMLElement).scrollIntoView === 'function') {
      (target as HTMLElement).scrollIntoView({ block: 'nearest' });
    }
    if (options.field && target) {
      const targetEl = target as HTMLElement;
      const focusEl = (targetEl.matches?.('input, textarea, select, button')
        ? targetEl
        : targetEl.querySelector?.('input, textarea, select, button')) as HTMLElement | null;
      focusEl?.focus?.();
    }
  });
}

/** 兼容旧调用：定位到区块与券。 */
function locateCoupon(blockIndex: number, couponId?: number): void {
  locateBlock(blockIndex, {
    couponId: couponId && couponId > 0 ? couponId : undefined,
    field: couponId && couponId > 0 ? `coupon-${couponId}` : undefined,
  });
}

function onPublishLocate(blockIndex: number, couponTemplateId?: number, field?: string): void {
  publishOpen.value = false;
  locateBlock(blockIndex, {
    couponId: couponTemplateId && couponTemplateId > 0 ? couponTemplateId : undefined,
    field: field || (couponTemplateId && couponTemplateId > 0 ? `coupon-${couponTemplateId}` : undefined),
  });
}

function blockHasWarning(idx: number): boolean {
  return couponWarnings.value.some((w) => w.block_index === idx);
}

function updateNoticeLink(link: DecorationLink | null): void {
  if (!selectedBlock.value) return;
  const props = { ...selectedBlock.value.props };
  if (link) props.link = link;
  else delete props.link;
  selectedBlock.value.props = props;
  markTouched('link');
}

function updateSimpleLink(link: DecorationLink | null): void {
  updateNoticeLink(link);
}

function onNumberPropInput(key: string, event: Event, field?: string): void {
  if (!selectedBlock.value) return;
  const value = Number((event.target as HTMLInputElement).value);
  selectedBlock.value.props = { ...selectedBlock.value.props, [key]: value };
  if (field) markTouched(field);
}

function setGoodsMode(mode: 'manual' | 'category'): void {
  if (!selectedBlock.value) return;
  selectedBlock.value.props = { ...selectedBlock.value.props, mode };
  markTouched(mode === 'category' ? 'category_id' : 'product_ids');
}

function setGoodsColumns(columns: 2 | 3): void {
  if (!selectedBlock.value) return;
  selectedBlock.value.props = { ...selectedBlock.value.props, columns };
  markTouched('columns');
}

function removeGoodsProduct(pid: number): void {
  if (!selectedBlock.value) return;
  selectedBlock.value.props = {
    ...selectedBlock.value.props,
    product_ids: (selectedBlock.value.props.product_ids || []).filter((v: number) => v !== pid),
  };
  markTouched('product_ids');
}

// ---------------- 版本 / 发布 / 导航联动 ----------------

const versionsOpen = ref(false);
const publishOpen = ref(false);

function onPublished(res: PagePublishResponse, navPublished: boolean): void {
  showToast(res.idempotent ? `内容无变化，线上仍为 v${res.version_no}` : `已发布 v${res.version_no}${navPublished ? '，底部导航同步生效' : ''}，小程序立即生效`);
  couponWarnings.value = Array.isArray(res.warnings) ? res.warnings : [];
  clearCouponIssue();
  void loadDetail(false);
  void loadAuxiliary();
}

function onRolledback(res: PagePublishResponse): void {
  showToast(`已回滚并生成新版本 v${res.version_no}，立即生效`);
  clearLocalBackup();
  clearCouponIssue();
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
  // 从预览/发布校验定位跳转：?id=..&block=区块0基下标&coupon=券ID
  const blockParam = Number(route.query.block);
  if (Number.isInteger(blockParam) && blockParam >= 0 && blockParam < blocks.value.length) {
    const couponParam = Number(route.query.coupon);
    const fieldParam = typeof route.query.field === 'string' ? route.query.field : '';
    locateBlock(blockParam, {
      couponId: Number.isInteger(couponParam) && couponParam > 0 ? couponParam : undefined,
      field: fieldParam || (Number.isInteger(couponParam) && couponParam > 0 ? `coupon-${couponParam}` : undefined),
    });
  }
});

function onDocumentKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') closeBlockMenu({ restoreFocus: true });
}

onMounted(() => {
  document.addEventListener('click', onBlockMenuDocumentClick);
  document.addEventListener('keydown', onDocumentKeydown);
});

onBeforeUnmount(() => {
  clearSaveTimer();
  document.removeEventListener('click', onBlockMenuDocumentClick);
  document.removeEventListener('keydown', onDocumentKeydown);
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
      <div class="hint" style="margin:0 auto 8px">{{ loadError }}</div>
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
      </div>
      <Teleport to="#admin-top-actions" defer>
        <a class="btn btn-secondary" :href="buildPreviewUrl(detail.id, { from: 'editor', block: selectedIndex })" target="_blank" rel="noopener" data-testid="editor-preview-btn">预览</a>
          <button type="button" class="btn btn-secondary" data-testid="open-versions-btn" @click="versionsOpen = true">版本历史</button>
          <button type="button" class="btn btn-secondary" :disabled="!canEdit || saveState === 'saving'" data-testid="save-draft-btn" @click="manualSave">立即保存</button>
          <button type="button" class="btn btn-primary" :disabled="!canPublish" data-testid="publish-btn" @click="publishOpen = true">发布…</button>
      </Teleport>

      <!-- 自动保存状态条 -->
      <div style="display:flex;align-items:center;gap:10px;margin-bottom:12px;flex-wrap:wrap">
        <span
          class="chip"
          :class="saveState === 'error' ? 'chip-red' : saveState === 'saving' || saveState === 'dirty' ? 'chip-amber' : 'chip-green'"
          data-testid="autosave-status"
        >
          {{ saveState === 'saving' ? '草稿保存中…' : saveState === 'dirty' ? '待自动保存（停止编辑 2 秒或切换区块）' : saveState === 'error' ? '草稿未保存' : `草稿已自动保存 ${lastSavedAt}` }}
        </span>
        <span class="hint">停止编辑 2 秒或切换区块自动保存草稿；立即保存不改变线上版本。</span>
        <span v-if="!canEdit" class="chip chip-red">当前账号只有查看权限</span>
        <span v-if="!canPublish" class="chip chip-amber" data-testid="publish-perm-hint">当前账号无发布权限</span>
      </div>

      <div v-if="saveState === 'error' || recoveredLocal" class="dec-alert" :class="saveErrorCode.includes('403') ? 'dec-alert-error' : 'dec-alert-warn'" data-testid="autosave-error-banner">
        <Icon name="alert" :size="14" />
        <div style="flex:1">
          <b>草稿未保存</b>：{{ saveError }}。本地修改已保留在当前编辑器与本地缓存中，线上版本未变化。
          <div v-if="saveIssue && saveIssue.blockIndex >= 0" style="margin-top:8px;display:flex;align-items:center;gap:8px;flex-wrap:wrap" data-testid="save-error-issue">
            <span class="num" data-testid="save-error-location">{{ saveIssue.location }}</span>
            <button type="button" class="btn btn-sm btn-secondary" data-testid="save-error-locate" @click="locateCoupon(saveIssue.blockIndex, saveIssue.couponTemplateId)">定位到区块与券</button>
          </div>
          <div style="margin-top:8px;display:flex;gap:8px">
            <button type="button" class="btn btn-sm btn-secondary" data-testid="autosave-retry-btn" @click="manualSave">重试保存</button>
            <button v-if="recoveredLocal" type="button" class="btn btn-sm btn-secondary" @click="discardLocalRecovered">放弃本地未同步修改</button>
          </div>
        </div>
      </div>

      <div v-if="couponWarnings.length" class="dec-alert dec-alert-warn" data-testid="coupon-warning-banner">
        <Icon name="alert" :size="14" />
        <div style="flex:1">
          <b>优惠券提示（不阻断保存/发布）</b>
          <div
            v-for="(w, idx) in couponWarnings"
            :key="`${w.code}-${w.block_index}-${w.coupon_template_id}-${idx}`"
            style="margin-top:6px;display:flex;align-items:center;gap:8px;flex-wrap:wrap"
            data-testid="coupon-warning-item"
          >
            <span>{{ w.message || w.location }}</span>
            <button
              v-if="w.block_index !== undefined"
              type="button"
              class="btn-link"
              data-testid="coupon-warning-locate"
              @click="locateCoupon(w.block_index, w.coupon_template_id)"
            >
              定位到区块与券
            </button>
          </div>
        </div>
      </div>

      <div class="dec-editor-grid">
        <!-- 左：微页面结构 -->
        <div class="card">
          <div class="card-head" style="padding:12px 14px">
            <div class="card-title" style="font-size:14px">微页面结构 · {{ blocks.length }} <span class="card-sub">上限 {{ MAX_BLOCKS }}</span></div>
          </div>
          <div class="card-body" style="padding:12px">
            <div ref="structureListRef" class="dec-struct-list" data-testid="structure-list">
              <div
                v-for="(b, idx) in blocks"
                :key="b.key || idx"
                class="dec-struct-item"
                :class="{
                  'is-active': selectedIndex === idx,
                  'is-warning': blockHasWarning(idx),
                  'is-error': Boolean(saveIssue && saveIssue.blockIndex === idx),
                  'is-located': locatedBlockIndex === idx,
                  'is-dragging': dragFromIndex === idx,
                  'is-drag-over': dragOverIndex === idx && dragFromIndex !== idx,
                  'is-menu-open': openBlockMenu === idx,
                }"
                :data-block-index="idx"
                :data-block-type="b.type"
                :draggable="canEdit"
                data-testid="structure-item"
                @click="selectBlock(idx)"
                @dragstart="onBlockDragStart(idx, $event)"
                @dragover="onBlockDragOver(idx, $event)"
                @drop.prevent="onBlockDrop(idx)"
                @dragend="onBlockDragEnd"
              >
                <div class="dec-struct-top">
                  <span class="dec-struct-drag" title="拖拽调整顺序" aria-hidden="true">⋮⋮</span>
                  <span class="dec-struct-title">{{ idx + 1 }} · {{ blockTypeLabel(b.type) }}</span>
                  <button
                    :ref="(el) => setBlockMoreRef(idx, el)"
                    type="button"
                    class="dec-struct-more"
                    :aria-expanded="openBlockMenu === idx"
                    aria-haspopup="menu"
                    :data-testid="`block-more-${idx}`"
                    title="更多操作"
                    @click.stop="toggleBlockMenu(idx)"
                  >
更多
</button>
                </div>
                <div class="dec-struct-sub" :title="blockSummary(b)">{{ blockSummary(b) }}</div>
                <div
                  v-if="openBlockMenu === idx"
                  :ref="(el) => setBlockMenuRef(idx, el)"
                  class="dec-more-menu"
                  role="menu"
                  :data-testid="`block-more-menu-${idx}`"
                  @click.stop
                >
                  <button type="button" role="menuitem" class="dec-more-item" :data-testid="`block-up-${idx}`" :disabled="idx === 0 || !canEdit" title="上移" @click="runBlockMenuAction(idx, 'up')">上移</button>
                  <button type="button" role="menuitem" class="dec-more-item" :data-testid="`block-down-${idx}`" :disabled="idx === blocks.length - 1 || !canEdit" title="下移" @click="runBlockMenuAction(idx, 'down')">下移</button>
                  <button type="button" role="menuitem" class="dec-more-item" :data-testid="`block-insert-after-${idx}`" :disabled="!canEdit || blocks.length >= MAX_BLOCKS" title="在此区块下方插入新区块" @click="runBlockMenuAction(idx, 'insert')">下方插入</button>
                  <button type="button" role="menuitem" class="dec-more-item" :data-testid="`block-copy-${idx}`" :disabled="!canEdit" title="复制区块" @click="runBlockMenuAction(idx, 'copy')">复制</button>
                  <button type="button" role="menuitem" class="dec-more-item is-danger" :data-testid="`block-remove-${idx}`" :disabled="!canEdit" title="删除区块" @click="runBlockMenuAction(idx, 'delete')">删除</button>
                </div>
              </div>
            </div>
            <div v-if="!blocks.length" class="hint" style="text-align:center;padding:14px 0">空白草稿 · 点击下方添加区块</div>
            <button type="button" class="btn btn-secondary" style="width:100%;margin-top:10px" :disabled="!canEdit || blocks.length >= MAX_BLOCKS" data-testid="add-block-btn" @click="openBlockLib()">
              {{ blocks.length >= MAX_BLOCKS ? `已达上限 ${blocks.length} / ${MAX_BLOCKS}` : '添加区块' }}
            </button>
            <div class="hint" style="margin-top:8px">可拖拽区块调整顺序，或通过「更多」菜单上移/下移/复制/删除；顺序保存后即生效。</div>
          </div>
        </div>

        <!-- 中：375 草稿预览画布 -->
        <div>
          <div class="dec-canvas-wrap">
            <div class="dec-canvas-label">375 × 812 草稿预览 · 线上仍为 {{ detail.published_version_no ? `v${detail.published_version_no}` : '未发布' }}</div>
            <div class="dec-canvas-phone has-preview-mtab">
              <div class="dec-canvas-head">{{ shopName }}</div>
              <div ref="canvasScrollRef" class="dec-canvas-scroll" data-testid="editor-canvas">
                <div
                  v-for="(b, idx) in blocks"
                  :key="b.key || idx"
                  class="dec-canvas-block"
                  :class="{ 'is-selected': selectedIndex === idx, 'is-located': locatedBlockIndex === idx }"
                  :data-canvas-index="idx"
                  data-testid="canvas-block"
                  :data-block-type="b.type"
                  @click="selectBlock(idx, false)"
                >
                  <span class="dec-canvas-index">{{ idx + 1 }} {{ blockTypeLabel(b.type) }}</span>
                  <BlockPreviewCard :block="blockForCanvas(b)" :theme-color="theme?.primary_color || '#0071E3'" :theme-light="theme?.light_color || '#0D85FF'" :goods-lookup="goodsLookup" :coupon-lookup="couponLookup" :editor-mode="true" />
                </div>
                <div v-if="!blocks.length" class="state-block" style="padding:60px 20px">
                  <div style="font-size:13px;font-weight:600">空白微页面</div>
                  <div class="hint" style="margin-top:6px">添加区块后按顺序纵向渲染；空微页面发布后小程序降级为空态提示。</div>
                </div>
              </div>
              <MpTabBarPreview :nav="onlineNav" :page-id="detail?.id" :is-home="detail?.is_home !== false" />
            </div>
          </div>
        </div>

        <!-- 右：区块属性面板 -->
        <div class="card" data-testid="prop-panel">
          <div class="card-head" style="padding:13px 16px">
            <div class="card-title" style="font-size:14px">
              区块属性
              <span v-if="selectedBlock" class="card-sub">· {{ blockTypeLabel(selectedBlock.type) }}</span>
            </div>
            <span v-if="selectedBlock" class="chip chip-gray">第 {{ selectedIndex + 1 }} 个</span>
          </div>
          <div class="card-body" style="padding:15px 16px">
            <div v-if="!selectedBlock" class="empty-state" style="padding:32px 8px" data-testid="prop-empty">请在左侧选择或添加一个区块进行配置</div>

            <div v-else class="dec-prop-grid">
              <!-- 轮播 -->
              <template v-if="selectedBlock.type === 'banner'">
                <div class="field" :class="{ 'is-field-error': hasFieldError(selectedIndex, 'images') }" data-field="images">
                  <label>图片 · {{ (selectedBlock.props.images || []).length }} / {{ MAX_BANNER_IMAGES }}</label>
                  <div class="dec-thumb-row">
                    <div v-for="(img, i) in selectedBlock.props.images || []" :key="i" class="dec-thumb-box">
                      <img :src="img.url" alt="" />
                      <button type="button" class="dec-thumb-del" title="移除该图" @click="removeBlockImage(i)">×</button>
                    </div>
                    <button type="button" class="btn btn-secondary btn-sm" style="height:66px" data-testid="banner-pick-images" @click="openBannerPicker">选图</button>
                  </div>
                  <div class="field-hint">从素材库选择图片，最多 10 张；发布时至少需要 1 张图片。</div>
                  <div v-if="fieldError(selectedIndex, 'images')" class="dec-field-error" data-testid="field-error-images">{{ fieldError(selectedIndex, 'images') }}</div>
                </div>
                <div class="field" :class="{ 'is-field-error': hasFieldError(selectedIndex, 'interval_seconds') }" data-field="interval_seconds">
                  <label>自动播放间隔（秒，2–8）</label>
                  <input
                    :value="selectedBlock.props.interval_seconds"
                    class="input num"
                    type="number"
                    min="2"
                    max="8"
                    data-testid="banner-interval"
                    @input="onNumberPropInput('interval_seconds', $event, 'interval_seconds')"
                    @blur="markTouched('interval_seconds')"
                  />
                  <div v-if="fieldError(selectedIndex, 'interval_seconds')" class="dec-field-error" data-testid="field-error-interval_seconds">{{ fieldError(selectedIndex, 'interval_seconds') }}</div>
                </div>
                <div class="field" :class="{ 'is-field-error': hasFieldError(selectedIndex, 'height') }" data-field="height">
                  <label>轮播高度（80–600 px）</label>
                  <input
                    :value="selectedBlock.props.height"
                    class="input num"
                    type="number"
                    min="80"
                    max="600"
                    data-testid="banner-height"
                    @input="onNumberPropInput('height', $event, 'height')"
                    @blur="markTouched('height')"
                  />
                  <div v-if="fieldError(selectedIndex, 'height')" class="dec-field-error" data-testid="field-error-height">{{ fieldError(selectedIndex, 'height') }}</div>
                </div>
                <div class="field" :class="{ 'is-field-error': hasFieldError(selectedIndex, 'link') }" data-field="link">
                  <label>点击跳转（可选）</label>
                  <LinkPicker :model-value="selectedBlock.props.link || null" :coupon="true" test-id="banner-link" @update:model-value="updateSimpleLink" />
                  <div v-if="fieldError(selectedIndex, 'link')" class="dec-field-error" data-testid="field-error-link">{{ fieldError(selectedIndex, 'link') }}</div>
                </div>
              </template>

              <!-- 图片 -->
              <template v-else-if="selectedBlock.type === 'image'">
                <div class="field">
                  <label>排版方式</label>
                  <div class="dec-radio-row">
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': selectedBlock.props.layout !== 'double' }" data-testid="image-layout-single" @click="setImageLayout('single')">单图</button>
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': selectedBlock.props.layout === 'double' }" data-testid="image-layout-double" @click="setImageLayout('double')">双列</button>
                  </div>
                </div>
                <div class="field" :class="{ 'is-field-error': hasFieldError(selectedIndex, 'images') }" data-field="images">
                  <label>图片 · {{ (selectedBlock.props.images || []).length }} / {{ selectedBlock.props.layout === 'double' ? 10 : 1 }}</label>
                  <div class="dec-thumb-row">
                    <div v-for="(img, i) in selectedBlock.props.images || []" :key="i" class="dec-thumb-box">
                      <img :src="img.url" alt="" />
                      <button type="button" class="dec-thumb-del" title="移除该图" @click="removeBlockImage(i)">×</button>
                    </div>
                    <button type="button" class="btn btn-secondary btn-sm" style="height:66px" data-testid="image-pick-btn" @click="openImagePicker">选图</button>
                  </div>
                  <div class="field-hint">{{ selectedBlock.props.layout === 'double' ? '双列模式最多可选 10 张，按选择顺序展示。' : '单图模式只选 1 张；切换到双列后可多选最多 10 张。' }}</div>
                  <div v-if="fieldError(selectedIndex, 'images')" class="dec-field-error" data-testid="field-error-images">{{ fieldError(selectedIndex, 'images') }}</div>
                </div>
                <div class="field" :class="{ 'is-field-error': hasFieldError(selectedIndex, 'link') }" data-field="link">
                  <label>点击跳转（可选）</label>
                  <LinkPicker :model-value="selectedBlock.props.link || null" :coupon="true" test-id="image-link" @update:model-value="updateSimpleLink" />
                  <div v-if="fieldError(selectedIndex, 'link')" class="dec-field-error" data-testid="field-error-link">{{ fieldError(selectedIndex, 'link') }}</div>
                </div>
              </template>

              <!-- 商品列表 -->
              <template v-else-if="selectedBlock.type === 'goods'">
                <div class="field">
                  <label>选品方式</label>
                  <div class="dec-radio-row">
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': selectedBlock.props.mode !== 'category' }" data-testid="goods-mode-manual" @click="setGoodsMode('manual')">手动选品</button>
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': selectedBlock.props.mode === 'category' }" data-testid="goods-mode-category" @click="setGoodsMode('category')">按分类展示</button>
                  </div>
                </div>
                <div class="field" :class="{ 'is-field-error': hasFieldError(selectedIndex, 'columns') }" data-field="columns">
                  <label>列数</label>
                  <div class="dec-radio-row">
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': (selectedBlock.props.columns || 2) === 2 }" data-testid="goods-cols-2" @click="setGoodsColumns(2)">2 列</button>
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': selectedBlock.props.columns === 3 }" data-testid="goods-cols-3" @click="setGoodsColumns(3)">3 列</button>
                  </div>
                  <div v-if="fieldError(selectedIndex, 'columns')" class="dec-field-error" data-testid="field-error-columns">{{ fieldError(selectedIndex, 'columns') }}</div>
                </div>
                <template v-if="selectedBlock.props.mode !== 'category'">
                  <div class="field" :class="{ 'is-field-error': hasFieldError(selectedIndex, 'product_ids') }" data-field="product_ids">
                    <button type="button" class="btn btn-secondary" data-testid="goods-open-picker" @click="productPickerOpen = true">选择商品（已选 {{ (selectedBlock.props.product_ids || []).length }} 个）</button>
                    <div class="dec-chip-list" data-testid="goods-selected-list">
                      <div v-for="pid in selectedBlock.props.product_ids || []" :key="pid" class="dec-chip-row" :data-goods-id="pid">
                        <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">{{ goodsLookup[pid]?.name || `商品 #${pid}` }} <span class="hint">#{{ pid }}</span></span>
                        <button type="button" class="btn-link" style="color:var(--red)" @click="removeGoodsProduct(pid)">移除</button>
                      </div>
                    </div>
                    <div class="field-hint">最多 30 个商品；已下架商品在小程序展示时会自动跳过。</div>
                    <div v-if="fieldError(selectedIndex, 'product_ids')" class="dec-field-error" data-testid="field-error-product_ids">{{ fieldError(selectedIndex, 'product_ids') }}</div>
                  </div>
                </template>
                <div v-else class="field" :class="{ 'is-field-error': hasFieldError(selectedIndex, 'category_id') }" data-field="category_id">
                  <label>选择分类</label>
                  <select v-model="goodsCategorySelectId" class="select" data-testid="goods-category-select" @change="applyGoodsCategoryFilter">
                    <option value="">请选择启用分类</option>
                    <option v-for="c in categoryOptions" :key="c.id" :value="c.id">{{ c.name }}</option>
                  </select>
                  <div class="field-hint">当前分类：{{ selectedBlock.props.category_id ? `已选择（#${selectedBlock.props.category_id}）` : '未选择' }}（含二级子分类上架商品，最多 30 个）</div>
                  <div v-if="fieldError(selectedIndex, 'category_id')" class="dec-field-error" data-testid="field-error-category_id">{{ fieldError(selectedIndex, 'category_id') }}</div>
                </div>
              </template>

              <!-- 分类导航 -->
              <template v-else-if="selectedBlock.type === 'category'">
                <div class="field" :class="{ 'is-field-error': hasFieldError(selectedIndex, 'items') }" data-field="items">
                  <label>分类项 · {{ (selectedBlock.props.items || []).length }} / {{ MAX_CATEGORY_ITEMS }}</label>
                  <button type="button" class="btn btn-secondary" data-testid="category-open-picker" @click="categoryPickerOpen = true">选择分类（发布需 2–10 个）</button>
                  <div v-if="fieldError(selectedIndex, 'items')" class="dec-field-error" data-testid="field-error-items">{{ fieldError(selectedIndex, 'items') }}</div>
                </div>
                <div>
                  <div
                    v-for="(it, idx) in selectedBlock.props.items || []"
                    :key="`${it.category_id}-${idx}`"
                    class="dec-cat-icon-row"
                    :class="{ 'is-field-error': hasFieldError(selectedIndex, `category-icon-${idx}`) || hasFieldError(selectedIndex, `category-name-${idx}`) }"
                    :data-category-id="it.category_id"
                    :data-field="`category-icon-${idx}`"
                    data-testid="category-item-row"
                  >
                    <div class="dec-cat-icon-thumb">
                      <img v-if="it.icon_url" :src="it.icon_url" alt="" />
                      <Icon v-else name="img" :size="16" />
                    </div>
                    <div style="flex:1;min-width:0">
                      <input
                        class="input"
                        style="height:28px;font-size:12px"
                        :value="it.name || ''"
                        placeholder="分类显示名"
                        :data-field="`category-name-${idx}`"
                        :data-testid="`category-name-${idx}`"
                        @input="setCategoryName(idx, ($event.target as HTMLInputElement).value)"
                        @blur="markTouched(`category-name-${idx}`)"
                      />
                      <div style="display:flex;gap:6px;margin-top:4px">
                        <button type="button" class="btn btn-sm btn-secondary" :data-testid="`category-icon-btn-${idx}`" @click="openCategoryIconPicker(idx)">{{ it.icon_asset_id ? '更换图标' : '选图标（必填）' }}</button>
                        <button type="button" class="btn btn-sm btn-secondary" :disabled="idx === 0" @click="moveCategoryItem(idx, -1)">上移</button>
                        <button type="button" class="btn btn-sm btn-secondary" :disabled="idx >= (selectedBlock.props.items || []).length - 1" @click="moveCategoryItem(idx, 1)">下移</button>
                        <button type="button" class="btn btn-sm btn-secondary" style="color:var(--red)" @click="removeCategoryItem(idx)">删除</button>
                      </div>
                      <div v-if="fieldError(selectedIndex, `category-icon-${idx}`)" class="dec-field-error" :data-testid="`field-error-category-icon-${idx}`">{{ fieldError(selectedIndex, `category-icon-${idx}`) }}</div>
                      <div v-if="fieldError(selectedIndex, `category-name-${idx}`)" class="dec-field-error" :data-testid="`field-error-category-name-${idx}`">{{ fieldError(selectedIndex, `category-name-${idx}`) }}</div>
                    </div>
                  </div>
                  <div class="field-hint">图标从素材库选择；发布时每个分类项都需要配置图标，停用的分类在小程序展示时会自动隐藏。</div>
                </div>
              </template>

              <!-- 富文本 -->
              <template v-else-if="selectedBlock.type === 'richtext'">
                <div class="field">
                  <label>富文本内容</label>
                  <div class="dec-richtext-bar">
                    <button type="button" class="btn btn-secondary" @click="insertRichTag('strong')"><b>B</b> 加粗</button>
                    <button type="button" class="btn btn-secondary" @click="insertRichTag('h3')">H 小标题</button>
                    <button type="button" class="btn btn-secondary" @click="insertRichTag('ul')">列表</button>
                    <button type="button" class="btn btn-secondary" data-testid="richtext-insert-img" @click="openRichImagePicker">插入图片</button>
                  </div>
                  <textarea ref="richTextareaRef" v-model="selectedBlock.props.html" class="dec-textarea" rows="7" data-testid="richtext-html"></textarea>
                  <div class="field-hint">含脚本、事件属性或危险链接的内容会被自动过滤，不会执行。</div>
                </div>
                <div class="field">
                  <label>实时安全预览</label>
                  <!-- eslint-disable-next-line vue/no-v-html -- 内容经客户端 sanitizeRichHtml 与服务端白名单双层清洗 -->
                  <div class="dec-rich" style="border:1px solid var(--line);border-radius:10px" v-html="sanitizeRichHtml(String(selectedBlock.props.html || ''))"></div>
                </div>
              </template>

              <!-- 优惠券 -->
              <template v-else-if="selectedBlock.type === 'coupon'">
                <div class="field" :class="{ 'is-field-error': hasFieldError(selectedIndex, 'coupon_template_ids') }" data-field="coupon_template_ids">
                  <label>优惠券（最多 {{ MAX_COUPONS }} 张，已选 {{ selectedCouponIds.length }} 张）</label>
                  <button type="button" class="btn btn-secondary" data-testid="coupon-open-picker" :disabled="!canEdit" @click="couponPickerOpen = true">选择优惠券（按名称搜索）</button>
                  <div class="dec-chip-list" data-testid="coupon-selected-list">
                    <div
                      v-for="cid in selectedCouponIds"
                      :key="cid"
                      class="dec-coupon-picked"
                      :class="{ 'is-error': isCouponHighlighted(cid) || hasFieldError(selectedIndex, `coupon-${cid}`, cid) }"
                      :data-coupon-id="cid"
                      :data-testid="`coupon-picked-${cid}`"
                    >
                      <div class="dec-coupon-picked-main">
                        <div class="dec-coupon-picked-name" data-testid="coupon-picked-name">{{ couponDisplayName(cid) }}</div>
                        <div class="dec-coupon-picked-meta">{{ couponDisplayMeta(cid) }}</div>
                        <div v-if="fieldError(selectedIndex, `coupon-${cid}`, cid)" class="dec-field-error" :data-testid="`coupon-error-${cid}`">{{ fieldError(selectedIndex, `coupon-${cid}`, cid) }}</div>
                      </div>
                      <span v-if="couponDisplayState(cid)" class="chip" :class="couponStateChipClass(couponDisplayState(cid))" data-testid="coupon-picked-state">{{ couponStateLabel(couponDisplayState(cid)) }}</span>
                      <button type="button" class="btn-link" style="color:var(--red)" :disabled="!canEdit" :data-testid="`coupon-remove-${cid}`" @click="removeCoupon(cid)">移除</button>
                    </div>
                  </div>
                  <div v-if="fieldError(selectedIndex, 'coupon_template_ids')" class="dec-field-error" data-testid="field-error-coupon_template_ids">{{ fieldError(selectedIndex, 'coupon_template_ids') }}</div>
                  <div class="field-hint">引用营销券模板；停用或未联通时小程序端隐藏。</div>
                  <details class="dec-tech-details" data-testid="coupon-tech-details">
                    <summary>技术详情</summary>
                    <div class="dec-tech-details-body">
                      DEC-E-15：优惠券区块引用 10 营销券模板；停用的券不展示，过滤后为空时小程序端整块隐藏并 degraded=true，不影响其它区块。保存/发布时引用不存在（404 COUPON_TEMPLATE_NOT_FOUND）或已停用（400 COUPON_DISABLED）会按「第 N 个区块 · 优惠券 → #ID」阻断并可定位；未开始/已结束仅黄色警告不阻断。
                    </div>
                  </details>
                </div>
              </template>

              <!-- 公告 -->
              <template v-else-if="selectedBlock.type === 'notice'">
                <div class="field" :class="{ 'is-field-error': hasFieldError(selectedIndex, 'text') }" data-field="text">
                  <label>公告文字 <span class="hint" style="margin-left:auto">{{ Array.from(String(selectedBlock.props.text || '')).length }} / 200</span></label>
                  <textarea v-model="selectedBlock.props.text" class="dec-textarea" rows="3" placeholder="输入公告文字，发布时不能为空" data-testid="notice-text" @input="markTouched('text')" @blur="markTouched('text')"></textarea>
                  <div v-if="fieldError(selectedIndex, 'text')" class="dec-field-error" data-testid="field-error-text">{{ fieldError(selectedIndex, 'text') }}</div>
                </div>
                <div class="field">
                  <label>展示模式</label>
                  <div class="dec-radio-row">
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': selectedBlock.props.mode !== 'static' }" data-testid="notice-mode-scroll" @click="selectedBlock.props = { ...selectedBlock.props, mode: 'scroll' }">单行滚动</button>
                    <button type="button" class="dec-radio-btn" :class="{ 'is-active': selectedBlock.props.mode === 'static' }" data-testid="notice-mode-static" @click="selectedBlock.props = { ...selectedBlock.props, mode: 'static' }">两行静态</button>
                  </div>
                </div>
                <div class="field" :class="{ 'is-field-error': hasFieldError(selectedIndex, 'link') }" data-field="link">
                  <label>点击跳转（可选）</label>
                  <LinkPicker :model-value="selectedBlock.props.link || null" :coupon="true" :community="true" :mine="true" test-id="notice-link" @update:model-value="updateNoticeLink" />
                  <div v-if="fieldError(selectedIndex, 'link')" class="dec-field-error" data-testid="field-error-link">{{ fieldError(selectedIndex, 'link') }}</div>
                </div>
              </template>

              <div class="dec-prop-ops" style="border-top:1px solid var(--line);padding-top:12px;display:flex;gap:8px;flex-wrap:wrap;align-items:center">
                <button type="button" class="btn btn-sm btn-secondary" :disabled="selectedIndex === 0" data-testid="prop-move-up" @click="moveBlock(selectedIndex, -1)">上移区块</button>
                <button type="button" class="btn btn-sm btn-secondary" :disabled="selectedIndex >= blocks.length - 1" data-testid="prop-move-down" @click="moveBlock(selectedIndex, 1)">下移区块</button>
                <button type="button" class="btn btn-sm btn-secondary" data-testid="prop-copy-block" @click="duplicateBlock(selectedIndex)">复制区块</button>
                <span class="dec-prop-ops-sep" aria-hidden="true" data-testid="prop-ops-sep"></span>
                <button type="button" class="btn btn-sm btn-danger" :disabled="!canEdit" data-testid="prop-delete-block" @click="openDeleteBlock(selectedIndex, false)">删除区块</button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </template>

    <!-- M2 区块库 -->
    <div v-if="blockLibOpen" class="modal-mask" @click.self="blockLibOpen = false">
      <div v-focus-trap="{ onClose: () => (blockLibOpen = false), returnFocus: blockLibReturnFocus }" class="dialog" style="width:600px" role="dialog" aria-label="添加区块" data-testid="block-lib-modal">
        <div class="dialog-head">
          <div><div class="dialog-title">添加区块</div><div class="dialog-sub">可选择插入位置，添加后可拖拽或上移/下移调整顺序</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="blockLibOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div v-if="blockLibError || blocks.length >= MAX_BLOCKS" class="dec-alert dec-alert-warn" style="margin:0" data-testid="block-limit-alert">
            {{ blockLibError || `已达单页上限 ${MAX_BLOCKS} 个区块，请先删除现有区块。` }}
          </div>
          <div class="field" style="margin-bottom:10px">
            <label>插入位置</label>
            <select v-model.number="insertIndex" class="select" data-testid="block-insert-position">
              <option :value="blocks.length">微页面末尾</option>
              <option v-for="(b, idx) in blocks" :key="b.key || idx" :value="idx">第 {{ idx + 1 }} 个区块之前（{{ blockTypeLabel(b.type) }}）</option>
            </select>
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
          <div class="hint">当前 {{ blocks.length }} / {{ MAX_BLOCKS }} 个区块；图片与图标在属性面板中从素材库选择。</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" @click="blockLibOpen = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="blocks.length >= MAX_BLOCKS" data-testid="block-lib-confirm" @click="confirmAddBlock">添加所选区块</button>
        </div>
      </div>
    </div>

    <!-- M8 删除区块 -->
    <div v-if="deleteBlockTarget" class="modal-mask" @click.self="deleteBlockIndex = null">
      <div v-focus-trap="{ onClose: () => (deleteBlockIndex = null), returnFocus: deleteBlockReturnFocus }" class="dialog" role="dialog" aria-label="删除区块确认" data-testid="delete-block-modal">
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
      caller-label="店铺装修"
      @close="assetPicker.open = false"
      @confirm="onAssetsPicked"
    />
    <ProductPickerDialog :open="productPickerOpen" :selected-ids="selectedBlock?.type === 'goods' ? (selectedBlock.props.product_ids || []) : []" :max="30" @close="productPickerOpen = false" @confirm="onProductsPicked" />
    <CategoryPickerDialog :open="categoryPickerOpen" :selected-ids="selectedBlock?.type === 'category' ? (selectedBlock.props.items || []).map((it: Record<string, any>) => Number(it.category_id)) : []" :max="MAX_CATEGORY_ITEMS" @close="categoryPickerOpen = false" @confirm="onCategoriesPicked" />
    <CouponPickerDialog
      :open="couponPickerOpen"
      :selected-ids="selectedBlock?.type === 'coupon' ? selectedCouponIds : []"
      :max="MAX_COUPONS"
      :lookup="couponLookup"
      @close="couponPickerOpen = false"
      @confirm="onCouponsPicked"
    />
    <VersionsDialog :open="versionsOpen" :page-id="detail?.id || null" :can-publish="canPublish" @close="versionsOpen = false" @rolledback="onRolledback" />
    <PublishPageDialog
      :open="publishOpen"
      :page="detail"
      :blocks="blocks"
      :can-publish="canPublish"
      :flush-draft="flushDraftForPublish"
      :coupon-lookup="couponLookup"
      :warnings="couponWarnings"
      @close="publishOpen = false"
      @published="onPublished"
      @summary-synced="onSummarySynced"
      @locate="onPublishLocate"
    />
  </section>
</template>
