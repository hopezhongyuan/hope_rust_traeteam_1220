/// <reference types="node" />
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  buildLocateQuery,
  buildPreviewUrl,
  buildPublishChecks,
  canConfirmPublish,
  createDefaultBlock,
  currentVersionLabel,
  imagePickerConfig,
  missingCouponCard,
  previewBackTarget,
  resolvePreviewBadge,
  toCouponCard,
  trimImagesForLayout,
  type CouponLookupCard,
} from '../decoration';
import { restoreFocusTo, type FocusDocumentLike, type FocusRootLike, type FocusableElementLike } from '../dialogFocus';

type DecoBlock = ReturnType<typeof createDefaultBlock>;

const decorationCss = readFileSync(new URL('../../styles/decoration.css', import.meta.url), 'utf8');

const rawFiles = import.meta.glob(
  [
    '../../views/Decoration*.vue',
    '../../components/decoration/*.vue',
    '../../components/assets/AssetPickerDialog.vue',
    '../dialogFocus.ts',
  ],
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

function couponBlock(ids: number[]): DecoBlock {
  const block = createDefaultBlock('coupon');
  block.props = { ...block.props, coupon_template_ids: ids };
  return block;
}

function lookup(): Record<number, CouponLookupCard> {
  return {
    101: toCouponCard({ id: 101, name: '满100减5', type: 'full_reduction', amount: 500, threshold: 10000, status: 'enabled', state: 'active' }),
    102: missingCouponCard(102),
    103: toCouponCard({ id: 103, name: '停用券', type: 'cash', amount: 300, threshold: 0, status: 'disabled', state: 'disabled' }),
  };
}

describe('店铺装修 P2 · 术语与操作文案', () => {
  it('统一「微页面」、立即保存、发布…、发布页面/发布导航', () => {
    const editor = readSrc('DecorationEditorView.vue');
    const pages = readSrc('DecorationPagesView.vue');
    const nav = readSrc('DecorationNavView.vue');
    expect(editor).toContain('>立即保存<');
    expect(editor).toContain('>发布…<');
    expect(editor).not.toContain('>保存草稿<');
    expect(editor).not.toContain('直接发布');
    expect(editor).toContain('草稿已自动保存');
    expect(editor).toContain('微页面结构');
    expect(pages).toContain('>新建微页面<');
    expect(pages).toContain("'发布页面'");
    expect(pages).not.toContain('>重新发布<');
    expect(nav).toContain('>立即保存<');
    expect(nav).toContain('发布导航');
    // 商户可见文案不混用裸「页面」（「微页面」除外）
    for (const rel of ['DecorationEditorView.vue', 'DecorationPagesView.vue', 'DecorationNavView.vue', 'DecorationShopView.vue', 'DecorationThemeView.vue']) {
      const visible = stripNonMerchantText(readSrc(rel));
      expect(visible, rel).not.toMatch(/(?<!微)(?<!发布)页面/);
    }
  });
});

describe('店铺装修 P2 · 编号 1 基展示与 0 基定位参数', () => {
  it('左栏/画布/预览 1 基，右侧第 N 个与校验文案 1 基', () => {
    const editor = readSrc('DecorationEditorView.vue');
    const preview = readSrc('DecorationPreviewView.vue');
    expect(editor).toContain('{{ idx + 1 }} · {{ blockTypeLabel(b.type) }}');
    expect(editor).toContain('{{ idx + 1 }} {{ blockTypeLabel(b.type) }}');
    expect(editor).toContain('第 {{ selectedIndex + 1 }} 个');
    expect(preview).toContain('第 {{ i + 1 }} 个 · {{ blockTypeLabel(b.type) }}');
  });

  it('定位参数仍为 0 基且校验文案为 1 基', () => {
    expect(buildLocateQuery(0)).toEqual({ block: 0 });
    expect(buildLocateQuery(2, 88, 'title')).toEqual({ block: 2, coupon: 88, field: 'title' });
    const checks = buildPublishChecks([couponBlock([103])], undefined, lookup());
    const couponCheck = checks.find((c) => c.couponTemplateId === 103);
    expect(couponCheck?.blockIndex).toBe(0);
    expect(couponCheck?.label).toContain('第 1 个区块');
    expect(couponCheck?.location).toContain('第 1 个区块');
  });
});

describe('店铺装修 P2 · 列表与编辑器发布校验一致', () => {
  it('券按张拆开、每条带定位，无列表侧合并版「优惠券引用存在且启用」', () => {
    const checks = buildPublishChecks([couponBlock([101, 102, 103])], 4, lookup());
    const couponChecks = checks.filter((c) => c.couponTemplateId !== undefined);
    expect(couponChecks.map((c) => c.key)).toEqual(['coupon-0-101', 'coupon-0-102', 'coupon-0-103']);
    expect(couponChecks.find((c) => c.couponTemplateId === 101)?.ok).toBe(true);
    expect(couponChecks.find((c) => c.couponTemplateId === 102)?.ok).toBe(false);
    expect(couponChecks.find((c) => c.couponTemplateId === 103)?.ok).toBe(false);
    for (const c of couponChecks) {
      expect(c.label).toContain('第 1 个区块');
      expect(c.location).toContain('第 1 个区块');
    }
    expect(checks.some((c) => c.label.includes('优惠券引用存在且启用'))).toBe(false);
    expect(checks[0].label).toContain('微页面区块数量');
    for (const rel of ['PublishPageDialog.vue', 'DecorationPagesView.vue', 'DecorationEditorView.vue', 'DecorationPreviewView.vue']) {
      expect(readSrc(rel), rel).not.toContain('优惠券引用存在且启用');
    }
  });

  it('列表与编辑器复用同一发布弹层组件与同一组检查项，确认发布可用状态一致', () => {
    const pages = readSrc('DecorationPagesView.vue');
    const editor = readSrc('DecorationEditorView.vue');
    expect(pages).toContain('<PublishPageDialog');
    expect(editor).toContain('<PublishPageDialog');
    expect(pages).toContain(':coupon-lookup="publishCouponLookup"');
    expect(editor).toContain(':coupon-lookup="couponLookup"');
    expect(pages).toContain(':can-publish="canPublish"');
    expect(editor).toContain(':can-publish="canPublish"');
    // 列表页不再自行拼装检查项
    expect(pages).not.toContain('buildPublishChecks');
    const failedCount = buildPublishChecks([couponBlock([102])], 4, lookup()).filter((c) => !c.ok).length;
    expect(failedCount).toBeGreaterThan(0);
    expect(canConfirmPublish({ confirming: false, canPublish: true, failedCount })).toBe(false);
    expect(canConfirmPublish({ confirming: false, canPublish: true, failedCount: 0 })).toBe(true);
    expect(canConfirmPublish({ confirming: true, canPublish: true, failedCount: 0 })).toBe(false);
    expect(canConfirmPublish({ confirming: false, canPublish: false, failedCount: 0 })).toBe(false);
  });
});

describe('店铺装修 P2 · 单图单选与双列多选', () => {
  it('单图打开单选选择器只回填 1 张，双列才多选 10 张', () => {
    expect(imagePickerConfig('single')).toEqual({ mode: 'single', limit: 1, title: '选择图片（单图）' });
    expect(imagePickerConfig(undefined)).toEqual({ mode: 'single', limit: 1, title: '选择图片（单图）' });
    expect(imagePickerConfig('double')).toEqual({ mode: 'multiple', limit: 10, title: '选择图片（双列，最多 10 张）' });
    const editor = readSrc('DecorationEditorView.vue');
    expect(editor).toContain('imagePickerConfig(selectedBlock.value?.props.layout)');
    expect(editor).toContain("selectedBlock.props.layout === 'double' ? 10 : 1");
    expect(editor).toContain("assetPicker.mode === 'single' ? 1 : assetPicker.limit");
    expect(editor).toContain("setImageLayout('single')");
    expect(editor).toContain("setImageLayout('double')");
    const picker = readSrc('AssetPickerDialog.vue');
    expect(picker).toContain("effectiveMode === 'multiple' && currentSelectedIds.includes(item.id)");
    expect(picker).toContain("v-if=\"effectiveMode === 'multiple'\" class=\"as-mini-order num\"");
    expect(picker).toContain("effectiveMode === 'single'\">已选 <b class=\"num\">{{ selected.length }}</b> / 1 张");
    expect(trimImagesForLayout([1, 2, 3], 'single')).toEqual([1]);
    expect(trimImagesForLayout([1, 2, 3], 'double')).toEqual([1, 2, 3]);
  });
});

describe('店铺装修 P2 · 预览来源 from 与返回', () => {
  it('列表 from=pages、编辑器 from=editor 带当前区块（0 基）', () => {
    expect(buildPreviewUrl(5, { from: 'pages' })).toContain('#dec-preview?id=5&from=pages');
    expect(buildPreviewUrl(5, { from: 'editor', block: 2 })).toContain('#dec-preview?id=5&from=editor&block=2');
    expect(buildPreviewUrl(5, { from: 'editor', block: 0 })).toContain('from=editor&block=0');
    expect(readSrc('DecorationPagesView.vue')).toContain("buildPreviewUrl(row.id, { from: 'pages' })");
    expect(readSrc('DecorationEditorView.vue')).toContain("buildPreviewUrl(detail.id, { from: 'editor', block: selectedIndex })");
  });

  it('预览页按来源显示「返回列表」/「返回编辑」并跳对目标', () => {
    expect(previewBackTarget('pages', 5)).toEqual({ label: '返回列表', path: '/admin/decoration', query: {} });
    expect(previewBackTarget('editor', 5, 2)).toEqual({ label: '返回编辑', path: '/admin/decoration/edit', query: { id: 5, block: 2 } });
    expect(previewBackTarget(undefined, 5)).toEqual({ label: '返回编辑', path: '/admin/decoration/edit', query: { id: 5 } });
    const preview = readSrc('DecorationPreviewView.vue');
    expect(preview).toContain('previewBackTarget(route.query.from, detail.value?.id || 0, route.query.block)');
    expect(preview).toContain("{{ backTarget.label }}");
  });
});

describe('店铺装修 P2 · 预览未发布与版本 v0 映射', () => {
  it('未发布徽标简化为「未发布」，空状态文案简化且错误码收进技术详情', () => {
    expect(resolvePreviewBadge('草稿预览', true)).toBe('未发布');
    expect(resolvePreviewBadge('线上快照', false)).toBe('线上快照 · 与线上一致');
    const preview = readSrc('DecorationPreviewView.vue');
    expect(preview).toContain('该微页面尚未发布');
    expect(preview).toContain('该微页面已下线');
    expect(preview).toContain("detail.value?.status === 'offline'");
    expect(preview).toContain('发布后，这里会显示小程序线上效果。当前草稿仅后台可见。');
    expect(preview).toContain('<summary>技术详情</summary>');
    expect(preview).not.toContain('未发布修改或未上线');
    expect(preview).not.toContain('该页面尚未发布');
    expect(preview).not.toContain('DEC-E-01');
    expect(preview).not.toContain('DEC-E-02');
    const visible = stripNonMerchantText(preview);
    expect(visible).not.toContain('PAGE_NOT_PUBLISHED');
    expect(visible).not.toContain('404');
    expect(visible).not.toMatch(/(?<!微)页面/);
  });

  it('版本历史 current_version 为 0/空显示「尚未发布」，有版本显示「当前线上 vN」', () => {
    expect(currentVersionLabel(0)).toBe('尚未发布');
    expect(currentVersionLabel(null)).toBe('尚未发布');
    expect(currentVersionLabel(undefined)).toBe('尚未发布');
    expect(currentVersionLabel('')).toBe('尚未发布');
    expect(currentVersionLabel(3)).toBe('当前线上 v3');
    expect(readSrc('VersionsDialog.vue')).toContain('currentVersionLabel(currentVersionNo)');
  });
});

describe('店铺装修 P2 · 更多菜单收纳后操作仍可达', () => {
  it('左栏常驻拖拽手柄 + 更多菜单包含上移/下移/下方插入/复制/删除', () => {
    const editor = readSrc('DecorationEditorView.vue');
    expect(editor).toContain('class="dec-struct-drag"');
    expect(editor).toContain('`block-more-${idx}`');
    expect(editor).toContain('`block-more-menu-${idx}`');
    expect(editor).toContain('`block-up-${idx}`');
    expect(editor).toContain('`block-down-${idx}`');
    expect(editor).toContain('`block-insert-after-${idx}`');
    expect(editor).toContain('`block-copy-${idx}`');
    expect(editor).toContain('`block-remove-${idx}`');
    expect(editor).toContain("runBlockMenuAction(idx, 'up')");
    expect(editor).toContain("runBlockMenuAction(idx, 'down')");
    expect(editor).toContain("runBlockMenuAction(idx, 'insert')");
    expect(editor).toContain("runBlockMenuAction(idx, 'copy')");
    expect(editor).toContain("runBlockMenuAction(idx, 'delete')");
  });

  it('右侧属性面板保留唯一一套操作且删除前有分隔', () => {
    const editor = readSrc('DecorationEditorView.vue');
    expect(editor).toContain('data-testid="prop-move-up"');
    expect(editor).toContain('data-testid="prop-move-down"');
    expect(editor).toContain('data-testid="prop-copy-block"');
    expect(editor).toContain('data-testid="prop-ops-sep"');
    expect(editor).toContain('data-testid="prop-delete-block"');
    expect(editor.indexOf('prop-ops-sep')).toBeLessThan(editor.indexOf('prop-delete-block'));
  });

  it('列表页下线/删除收进更多菜单并保留二次确认弹层', () => {
    const pages = readSrc('DecorationPagesView.vue');
    expect(pages).toContain('`page-more-btn-${row.id}`');
    expect(pages).toContain('`page-more-menu-${row.id}`');
    expect(pages).toContain('data-testid="page-offline-btn"');
    expect(pages).toContain('data-testid="page-delete-btn"');
    expect(pages).toContain('data-testid="offline-modal"');
    expect(pages).toContain('data-testid="delete-page-modal"');
    expect(pages).toContain('data-testid="page-publish-btn"');
    expect(pages.indexOf('page-more-menu-${row.id}')).toBeLessThan(pages.indexOf('data-testid="page-offline-btn"'));
  });

  it('样式：无 11px 与浅灰 #8e8e93，统一 12/13/14 节奏', () => {
    const css = decorationCss;
    expect(css).not.toMatch(/font-size:\s*11px/);
    expect(css.toLowerCase()).not.toContain('#8e8e93');
    expect(css.toLowerCase()).toContain('#6e6e73');
    expect(css).toContain('--text-3: #6e6e73');
  });
});

describe('店铺装修 P2 复验整改 D1-D3 · 菜单与弹层焦点归还、长列表菜单可见', () => {
  function makeDoc(): FocusDocumentLike {
    return {
      activeElement: null,
      getComputedStyle: () => ({ display: 'block', visibility: 'visible' }),
    };
  }

  function makeButton(doc: FocusDocumentLike, opts: { disabled?: boolean; connected?: boolean } = {}): FocusableElementLike {
    const el: FocusableElementLike = {
      disabled: Boolean(opts.disabled),
      isConnected: opts.connected !== false,
      hasAttribute: () => false,
      getAttribute: () => null,
      style: {},
      parentElement: null,
      focus() {
        if (!el.disabled) doc.activeElement = el;
      },
      getClientRects: () => [{}],
      getBoundingClientRect: () => ({ width: 12, height: 12 }),
    };
    return el;
  }

  it('restoreFocusTo：优先目标，目标不可用（禁用/断开）时回退容器内可聚焦元素', () => {
    const doc = makeDoc();
    const target = makeButton(doc);
    const fallback = makeButton(doc);
    const root = { querySelectorAll: () => [fallback] } as unknown as FocusRootLike;
    expect(restoreFocusTo(target, root, doc)).toBe(true);
    expect(doc.activeElement).toBe(target);

    const disabled = makeButton(doc, { disabled: true });
    doc.activeElement = null;
    expect(restoreFocusTo(disabled, root, doc)).toBe(true);
    expect(doc.activeElement).toBe(fallback);

    const detached = makeButton(doc, { connected: false });
    doc.activeElement = null;
    expect(restoreFocusTo(detached, root, doc)).toBe(true);
    expect(doc.activeElement).toBe(fallback);
  });

  it('D1 菜单 Esc/点外部/动作后焦点归还「更多」按钮（编辑器与列表）', () => {
    const editor = readSrc('DecorationEditorView.vue');
    expect(editor).toContain('restoreFocusTo(');
    expect(editor).toContain('`block-more-${idx}`');
    expect(editor).toContain(':ref="(el) => setBlockMoreRef(idx, el)"');
    expect(editor).toContain('focusBlockMenuReturn(idx - 1)');
    expect(editor).toContain('focusBlockMenuReturn(idx + 1)');
    expect(editor).toContain("closeBlockMenu({ restoreFocus: true })");
    expect(editor).toContain('onBlockMenuDocumentClick');
    expect(editor).toContain('blockMoreButtonNear');

    const pages = readSrc('DecorationPagesView.vue');
    expect(pages).toContain('restoreFocusTo(');
    expect(pages).toContain(':ref="(el) => setPageMoreRef(row.id, el)"');
    expect(pages).toContain('focusPageMenuReturn(id)');
    expect(pages).toContain("closePageMenu({ restoreFocus: true })");
    expect(pages).toContain('onPageMenuDocumentClick');
    expect(pages).toContain('pageMoreButtonNear');
  });

  it('D2 菜单触发的弹层关闭后焦点回到「更多」按钮（删除区块/下方插入/列表下线删除）', () => {
    const editor = readSrc('DecorationEditorView.vue');
    expect(editor).toContain('returnFocus: blockLibReturnFocus');
    expect(editor).toContain('returnFocus: deleteBlockReturnFocus');
    expect(editor).toContain('blockLibFromMenu.value = true');
    expect(editor).toContain('openBlockLib(idx + 1)');
    expect(editor).toContain('openDeleteBlock(idx, true)');
    expect(editor).toContain('blockLibFromMenu');
    expect(editor).toContain('deleteBlockFromMenu');

    const pages = readSrc('DecorationPagesView.vue');
    expect(pages).toContain('returnFocus: offlineReturnFocus');
    expect(pages).toContain('returnFocus: deleteReturnFocus');
    expect(pages).toContain('openOfflineConfirm(row, true)');
    expect(pages).toContain('openDeleteConfirm(row, true)');

    const focus = readSrc('dialogFocus.ts');
    expect(focus).toContain('returnFocus?: () => HTMLElement | null');
    expect(focus).toContain('__focusTrapReturnFocus');
    expect(focus).toContain('export function restoreFocusTo');
  });

  it('D3 菜单展开自动滚入可视区且不被滚动容器裁剪', () => {
    const editor = readSrc('DecorationEditorView.vue');
    expect(editor).toContain("menu.scrollIntoView({ block: 'nearest', inline: 'nearest' })");
    expect(editor).toContain('void nextTick(() => scrollBlockMenuIntoView(index))');
    expect(editor).toContain(':ref="(el) => setBlockMenuRef(idx, el)"');

    const pages = readSrc('DecorationPagesView.vue');
    expect(pages).toContain("menu.scrollIntoView({ block: 'nearest', inline: 'nearest' })");
    expect(pages).toContain('void nextTick(() => scrollPageMenuIntoView(id))');
    expect(pages).toContain(':ref="(el) => setPageMenuRef(row.id, el)"');

    const css = decorationCss;
    // 左栏菜单内联展开在滚动列表项内，避免被 overflow-y:auto 容器裁剪
    expect(css).toContain('.dec-struct-item .dec-more-menu { position: static;');
  });
});
