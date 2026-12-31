import { describe, expect, it } from 'vitest';
import { ApiClientError } from '../../api/client';
import {
  DECO_ERROR_EXPLAIN,
  MAX_BLOCKS,
  MAX_NAV_TEXT,
  buildLocateQuery,
  buildPublishChecks,
  canConfirmPublish,
  canvasScrollTopForBlock,
  createDefaultBlock,
  describeDecorationError,
  insertBlockAt,
  insertBlockAtEnd,
  isDecorationQaStatesEnabled,
  merchantFriendlyMessage,
  moveBlockTo,
  resolveMiniProgramPreviewUrl,
  validateNavClient,
  validateNavTextInput,
} from '../decoration';
import { getFocusableElements, handleDialogKeydown, nextFocusIndex } from '../dialogFocus';
import { NAV_MODULES } from '../navigation';

const rawFiles = import.meta.glob(
  ['../../views/Decoration*.vue', '../../components/decoration/*.vue'],
  { query: '?raw', import: 'default', eager: true },
) as Record<string, string>;

function readSrc(rel: string): string {
  const key = Object.keys(rawFiles).find((k) => k.endsWith(rel));
  if (!key) throw new Error(`missing source: ${rel}`);
  return rawFiles[key];
}

function stripNonMerchantText(source: string): string {
  return source
    .replace(/<script[\s\S]*?<\/script>/g, '')
    .replace(/<details[\s\S]*?<\/details>/g, '')
    .replace(/<!--[\s\S]*?-->/g, '');
}

function makeFocusable(name: string, disabled = false) {
  return {
    name,
    focused: false,
    hidden: false,
    focus() {
      this.focused = true;
    },
    hasAttribute(attr: string) {
      return disabled && attr === 'disabled';
    },
    getAttribute() {
      return null;
    },
  };
}

describe('装修 P1 体验整改', () => {
  it('定位：画布滚动位置居中且不越界，预览定位参数完整', () => {
    expect(canvasScrollTopForBlock(400, 1000, 200)).toBe(900);
    expect(canvasScrollTopForBlock(400, 0, 120)).toBe(0);
    expect(canvasScrollTopForBlock(400, 300, 100)).toBe(150);
    expect(canvasScrollTopForBlock(Number.NaN, 100, 20)).toBe(0);

    expect(buildLocateQuery(2)).toEqual({ block: 2 });
    expect(buildLocateQuery(2, 101)).toEqual({ block: 2, coupon: 101 });
    expect(buildLocateQuery(2, 101, 'coupon-101')).toEqual({ block: 2, coupon: 101, field: 'coupon-101' });

    const editor = readSrc('views/DecorationEditorView.vue');
    expect(editor).toContain('ref="canvasScrollRef"');
    expect(editor).toContain('scrollCanvasToBlock');
    expect(editor).toContain('canvasScrollTopForBlock');
    expect(editor).toContain('data-canvas-index');
    expect(editor).toContain('is-located');
    expect(editor).toContain('@click="selectBlock(idx)"');
    expect(editor).toContain("route.query.block");
    expect(editor).toContain("route.query.coupon");
    const preview = readSrc('views/DecorationPreviewView.vue');
    expect(preview).toContain('buildLocateQuery');
    expect(preview).toContain('locateInEditor(c.blockIndex, c.couponTemplateId, c.field)');
  });

  it('排序：拖拽移动区块与任意位置插入新区块', () => {
    const blocks = [createDefaultBlock('banner'), createDefaultBlock('image'), createDefaultBlock('notice')];
    const moved = moveBlockTo(blocks, 0, 2);
    expect(moved?.map((b) => b.type)).toEqual(['image', 'notice', 'banner']);
    expect(blocks.map((b) => b.type)).toEqual(['banner', 'image', 'notice']);
    expect(moveBlockTo(blocks, 1, 1)).toBeNull();
    expect(moveBlockTo(blocks, -1, 0)).toBeNull();
    expect(moveBlockTo(blocks, 0, 3)).toBeNull();

    const inserted = insertBlockAt(blocks, 'coupon', 1);
    expect(inserted.ok).toBe(true);
    if (inserted.ok) {
      expect(inserted.index).toBe(1);
      expect(inserted.blocks.map((b) => b.type)).toEqual(['banner', 'coupon', 'image', 'notice']);
    }
    const insertedFirst = insertBlockAt(blocks, 'category', 0);
    expect(insertedFirst.ok && insertedFirst.blocks.map((b) => b.type)).toEqual(['category', 'banner', 'image', 'notice']);
    const insertedEnd = insertBlockAtEnd(blocks, 'richtext');
    expect(insertedEnd.ok && insertedEnd.blocks.map((b) => b.type)).toEqual(['banner', 'image', 'notice', 'richtext']);
    const clamped = insertBlockAt(blocks, 'notice', 99);
    expect(clamped.ok && clamped.index).toBe(3);

    const full = Array.from({ length: MAX_BLOCKS }, () => createDefaultBlock('notice'));
    const over = insertBlockAt(full, 'banner', 0);
    expect(over.ok).toBe(false);
    if (!over.ok) {
      expect(over.code).toBe('BLOCK_LIMIT');
      expect(over.message).not.toContain('400');
    }

    const editor = readSrc('views/DecorationEditorView.vue');
    expect(editor).toContain(':draggable="canEdit"');
    expect(editor).toContain('@dragstart="onBlockDragStart(idx, $event)"');
    expect(editor).toContain('@drop.prevent="onBlockDrop(idx)"');
    expect(editor).toContain('data-testid="block-insert-position"');
    expect(editor).toContain('openBlockLib(idx + 1)');
    expect(editor).toContain('moveBlockTo(blocks.value, from, index)');
  });

  it('发布校验：逐项列出「第 N 个区块 · 类型 · 具体对象 · 原因」，有未通过项时禁用确认发布', () => {
    const blocks = [
      createDefaultBlock('banner'),
      createDefaultBlock('notice'),
      createDefaultBlock('goods'),
      createDefaultBlock('category'),
      createDefaultBlock('image'),
    ];
    const checks = buildPublishChecks(blocks);
    const failed = checks.filter((c) => !c.ok);
    expect(failed.length).toBe(5);
    for (const item of failed) {
      expect(item.label).toMatch(/^第 \d+ 个区块 · [^·]+ · [^·]+ · .+$/);
      expect(item.blockIndex).toBeTypeOf('number');
      expect(item.field).toBeTruthy();
      expect(item.reason).toBeTruthy();
    }
    expect(failed.some((c) => c.label === '第 1 个区块 · 轮播图 · 图片 · 至少上传 1 张图片' && c.field === 'images')).toBe(true);
    expect(failed.some((c) => c.label === '第 1 个区块 · 轮播图 · 自动播放间隔 · 需为 2–8 秒（当前 4）' && c.field === 'interval_seconds')).toBe(false);
    expect(failed.some((c) => c.label === '第 2 个区块 · 公告 · 公告文字 · 公告内容不能为空' && c.field === 'text')).toBe(true);
    expect(failed.some((c) => c.label === '第 3 个区块 · 商品列表 · 商品 · 至少选择 1 个商品' && c.field === 'product_ids')).toBe(true);
    expect(failed.some((c) => c.label === '第 4 个区块 · 分类导航 · 分类项 · 至少选择 2 个分类（当前 0 个）' && c.field === 'items')).toBe(true);
    expect(failed.some((c) => c.label === '第 5 个区块 · 图片 · 图片 · 至少上传 1 张图片' && c.field === 'images')).toBe(true);

    expect(canConfirmPublish({ confirming: false, canPublish: true, failedCount: 0 })).toBe(true);
    expect(canConfirmPublish({ confirming: false, canPublish: true, failedCount: 1 })).toBe(false);
    expect(canConfirmPublish({ confirming: false, canPublish: false, failedCount: 0 })).toBe(false);
    expect(canConfirmPublish({ confirming: true, canPublish: true, failedCount: 0 })).toBe(false);

    const dialog = readSrc('components/decoration/PublishPageDialog.vue');
    expect(dialog).toContain('data-testid="publish-failed-list"');
    expect(dialog).toContain('data-testid="publish-failed-item"');
    expect(dialog).toContain('data-testid="publish-failed-text"');
    expect(dialog).toContain('publish-failed-locate-');
    expect(dialog).toContain('canConfirmPublish');
    expect(dialog).toContain(':disabled="confirmDisabled"');
    expect(dialog).toContain('data-testid="publish-blocked-hint"');

    const editor = readSrc('views/DecorationEditorView.vue');
    expect(editor).toContain('data-testid="field-error-images"');
    expect(editor).toContain('data-testid="field-error-text"');
    expect(editor).toContain('data-field="interval_seconds"');
    expect(editor).toContain('@blur="markTouched(\'interval_seconds\')"');
    expect(editor).toContain('highlightField');
  });

  it('弹层焦点：打开时移入首个可聚焦元素，Tab 循环，Esc 关闭', () => {
    const a = makeFocusable('a');
    const b = makeFocusable('b');
    const disabled = makeFocusable('disabled', true);
    const root = {
      querySelectorAll: () => [a, b, disabled],
      focus() {},
    };
    const list = getFocusableElements(root);
    expect(list).toEqual([a, b]);
    expect(nextFocusIndex(2, 0, false)).toBe(1);
    expect(nextFocusIndex(2, 1, false)).toBe(0);
    expect(nextFocusIndex(2, 0, true)).toBe(1);
    expect(nextFocusIndex(0, -1, false)).toBe(-1);

    let closed = 0;
    const tabEvent = { key: 'Tab', shiftKey: false, prevented: false, preventDefault() { this.prevented = true; } };
    expect(handleDialogKeydown(tabEvent, root, a, () => { closed += 1; })).toBe('trap');
    expect(a.focused).toBe(false);
    expect(b.focused).toBe(true);
    expect(tabEvent.prevented).toBe(true);

    const escEvent = { key: 'Escape', prevented: false, preventDefault() { this.prevented = true; } };
    expect(handleDialogKeydown(escEvent, root, b, () => { closed += 1; })).toBe('close');
    expect(closed).toBe(1);
    expect(escEvent.prevented).toBe(true);

    const dialog = readSrc('components/decoration/PublishPageDialog.vue');
    expect(dialog).toContain('v-focus-trap');
    const picker = readSrc('components/decoration/CouponPickerDialog.vue');
    expect(picker).toContain('v-focus-trap');
    const editor = readSrc('views/DecorationEditorView.vue');
    expect(editor).toContain('v-focus-trap');
  });

  it('底部导航文字：输入时即时提示上限并阻断保存', () => {
    expect(MAX_NAV_TEXT).toBe(6);
    expect(validateNavTextInput('一二三四五六')).toBe('');
    expect(validateNavTextInput('一二三四五六七')).toBe('最多 6 个字（当前 7 字），请删减');
    expect(validateNavTextInput('')).toBe('');

    const items = [
      { text: '首页', link: { type: 'page', target_id: 1 } },
      { text: '一二三四五六七', link: { type: 'category', target_id: 1 } },
    ];
    const draft = validateNavClient(items, 'draft');
    expect(draft).toMatchObject({ ok: false, code: 'NAV_TEXT_TOO_LONG' });
    expect(draft.message).toContain('最多 6 个字');
    expect(draft.message).not.toContain('NAV_TEXT_TOO_LONG');

    const nav = readSrc('views/DecorationNavView.vue');
    expect(nav).toContain('validateNavTextInput');
    expect(nav).toContain('nav-text-error-');
    expect(nav).toContain('最多 6 个字');
    expect(nav).not.toContain('超出截断');
    expect(nav).toContain('data-testid="nav-publish-blocked-hint"');
  });

  it('商户界面黑话清理：错误文案友好、技术细节折叠、调试入口移除、看小程序不指向 localhost', () => {
    const jargon = /05 素材|01 分类|01 商品|06 店铺|06 底部|06 条款|DEC-E-|BANNER_IMAGES_REQUIRED|idempotency_key|点击看拦截提示|localhost/;
    for (const [code, text] of Object.entries(DECO_ERROR_EXPLAIN)) {
      expect(text, `DECO_ERROR_EXPLAIN.${code}`).not.toMatch(jargon);
      expect(text).not.toMatch(/\b(?:400|403|404|409)\b/);
    }

    const friendly = describeDecorationError(
      new ApiClientError(400, { code: 'BANNER_IMAGES_REQUIRED', message: '轮播区块缺少图片（BANNER_IMAGES_REQUIRED）' }, 'fail'),
    );
    expect(friendly.banner).toBe('轮播区块至少需要 1 张图片');
    expect(friendly.banner).not.toMatch(jargon);
    expect(friendly.codeText).toContain('BANNER_IMAGES_REQUIRED');
    expect(friendly.codeText).toContain('HTTP 400');
    expect(merchantFriendlyMessage('引用 05 素材不存在（404 ASSET_NOT_FOUND）')).toBe('引用 素材不存在');

    expect(resolveMiniProgramPreviewUrl('http://localhost:5174/#dec1')).toBe('');
    expect(resolveMiniProgramPreviewUrl('http://127.0.0.1:5174/#dec1')).toBe('');
    expect(resolveMiniProgramPreviewUrl('https://mp.example.com/preview')).toBe('https://mp.example.com/preview');
    expect(resolveMiniProgramPreviewUrl('')).toBe('');

    const merchantFiles = [
      'views/DecorationEditorView.vue',
      'views/DecorationPreviewView.vue',
      'views/DecorationPagesView.vue',
      'views/DecorationNavView.vue',
      'views/DecorationShopView.vue',
      'views/DecorationThemeView.vue',
      'views/DecorationTermsView.vue',
      'views/DecorationConsentsView.vue',
      'components/decoration/PublishPageDialog.vue',
      'components/decoration/VersionsDialog.vue',
      'components/decoration/CouponPickerDialog.vue',
      'components/decoration/CategoryPickerDialog.vue',
      'components/decoration/ProductPickerDialog.vue',
      'components/decoration/LinkPicker.vue',
      'components/decoration/BlockPreviewCard.vue',
      'components/decoration/MpTabBarPreview.vue',
      'components/decoration/MiniProgramLink.vue',
    ];
    for (const file of merchantFiles) {
      const visible = stripNonMerchantText(readSrc(file));
      expect(visible, `${file} 存在商户可见黑话`).not.toMatch(jargon);
    }

    const editor = readSrc('views/DecorationEditorView.vue');
    expect(editor).toContain('<summary>技术详情</summary>');
    expect(editor).toContain('dec-tech-details');
    const publish = readSrc('components/decoration/PublishPageDialog.vue');
    expect(publish).toContain('<summary>技术详情</summary>');
    expect(publish).toContain('idempotency_key');

    const decModule = NAV_MODULES.find((m) => m.key === 'decoration');
    expect(decModule?.tabs.some((t) => t.key === 'dec-states')).toBe(false);
    expect(decModule?.tabs.some((t) => t.label.includes('异常与边界态'))).toBe(false);
    expect(decModule?.tabs.some((t) => t.path === '/admin/decoration/states')).toBe(false);
    expect(Object.keys(rawFiles).some((k) => k.endsWith('views/DecorationStatesView.vue'))).toBe(true);
    expect(isDecorationQaStatesEnabled({})).toBe(false);
    expect(isDecorationQaStatesEnabled({ qa: '1' })).toBe(true);
  });
});
