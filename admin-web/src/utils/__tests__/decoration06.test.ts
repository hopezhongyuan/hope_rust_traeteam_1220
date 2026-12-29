import { describe, expect, it } from 'vitest';
import { ApiClientError } from '../../api/client';
import type { DecoBlock, DecorationLink } from '../../api/decoration';
import {
  NAV_TARGET_LABELS,
  buildPublishChecks,
  contrastRatioWithWhite,
  createDefaultBlock,
  deriveThemeColors,
  describeDecorationError,
  describeLink,
  insertBlockAtEnd,
  isValidHex6,
  makeIdempotencyKey,
  moveItemInArray,
  nextTermsVersionLabel,
  normalizeBlockLink,
  removeAtIndex,
  sanitizeRichHtml,
  validateNavClient,
  validateShopClient,
} from '../decoration';

describe('06 装修后台纯逻辑', () => {
  it('区块增删排序与 20 个上限（DEC-BLK-08/09/10，N-10/N-11）', () => {
    let blocks: DecoBlock[] = [
      { key: 'a', type: 'banner', props: {} },
      { key: 'b', type: 'image', props: {} },
      { key: 'c', type: 'goods', props: {} },
    ];
    const moved = moveItemInArray(blocks, 2, -1);
    expect(moved?.map((b) => b.type)).toEqual(['banner', 'goods', 'image']);
    expect(moveItemInArray(blocks, 0, -1)).toBeNull();
    expect(moveItemInArray(blocks, 2, 1)).toBeNull();

    // 删除第 3 个（index=1）后序号连续，其它区块内容不变
    const removed = removeAtIndex(moved || [], 1);
    expect(removed.map((b) => b.type)).toEqual(['banner', 'image']);
    expect(removed[0].key).toBe('a');
    expect(removed[1].key).toBe('b');

    blocks = [];
    for (let i = 0; i < 20; i++) {
      const r = insertBlockAtEnd(blocks, 'notice');
      expect(r.ok).toBe(true);
      if (r.ok) blocks = r.blocks;
    }
    const over = insertBlockAtEnd(blocks, 'notice');
    expect(over.ok).toBe(false);
    if (!over.ok) expect(over.code).toBe('BLOCK_LIMIT');
  });

  it('富文本客户端清洗 script、事件属性与 javascript:（DEC-E-17）', () => {
    const raw = '<p onclick="evil()">正常段落</p><script>alert(1)</script><a href="javascript:alert(2)">链接</a><img src="https://oss.example.com/a.png" onerror="x()" /><iframe src="https://evil.com"></iframe>';
    const clean = sanitizeRichHtml(raw);
    expect(clean).not.toContain('<script');
    expect(clean).not.toContain('alert(1)');
    expect(clean).not.toContain('onclick');
    expect(clean).not.toContain('onerror');
    expect(clean).not.toContain('javascript:');
    expect(clean).not.toContain('<iframe');
    expect(clean).toContain('<p>正常段落</p>');
    expect(clean).toContain('src="https://oss.example.com/a.png"');
  });

  it('主题派生色 HSL ±8% 与对比度警告口径（DEC-THM-01/02/04）', () => {
    expect(deriveThemeColors('#0071E3')).toEqual({ light: '#0D85FF', dark: '#005DBA' });
    expect(isValidHex6('#GGGGGG')).toBe(false);
    expect(isValidHex6('#C8102E')).toBe(true);
    expect(contrastRatioWithWhite('#FFF59D')).toBeLessThan(3);
    expect(contrastRatioWithWhite('#0071E3')).toBeGreaterThan(3);
  });

  it('导航 2–5 个、图标必填与跳转目标校验（DEC-NAV-01/02/04，E-05/06/07）', () => {
    const one = validateNavClient([{ text: '首页', link: { type: 'mine', target_id: null } }], 'draft');
    expect(one).toMatchObject({ ok: false, code: 'NAV_COUNT_INVALID' });
    const four = [1, 2, 3, 4].map((i) => ({ text: `tab${i}`, icon_asset_id: 10 + i, link: { type: 'mine', target_id: null } }));
    expect(validateNavClient(four, 'publish').ok).toBe(true);
    const noIcon = validateNavClient(four.map((it, i) => (i === 0 ? { ...it, icon_asset_id: undefined } : it)), 'publish');
    expect(noIcon.code).toBe('ICON_REQUIRED');
    expect(validateNavClient(four.map((it, i) => (i === 0 ? { ...it, icon_asset_id: undefined } : it)), 'draft').ok).toBe(true);
    const six = [...four, ...four.slice(0, 2)];
    expect(validateNavClient(six, 'draft').code).toBe('NAV_COUNT_INVALID');
  });

  it('底部导航支持购物车类型且不要求目标 ID（B 方案）', () => {
    const link: DecorationLink = { type: 'cart', target_id: null };
    expect(NAV_TARGET_LABELS.cart).toBe('购物车');
    expect(normalizeBlockLink('cart')).toEqual(link);
    expect(describeLink(link)).toBe('购物车');
    const items = [
      { text: '首页', icon_asset_id: 11, link: { type: 'page', target_id: 1 } },
      { text: '分类', icon_asset_id: 12, link: { type: 'category', target_id: 2 } },
      { text: '购物车', icon_asset_id: 13, link: link as unknown as Record<string, unknown> },
      { text: '我的', icon_asset_id: 14, link: { type: 'mine', target_id: null } },
    ];
    expect(validateNavClient(items, 'draft')).toEqual({ ok: true });
    expect(validateNavClient(items, 'publish')).toEqual({ ok: true });
    const badLink = items.map((it, i) => (i === 2 ? { ...it, link: { type: 'unknown', target_id: null } } : it));
    expect(validateNavClient(badLink, 'publish').code).toBe('LINK_INVALID');
  });

  it('商品列表类型可与分类并列用于导航与装修链接且不要求目标 ID', () => {
    expect(NAV_TARGET_LABELS.product_list).toBe('商品列表');
    expect(normalizeBlockLink('product_list')).toEqual({ type: 'product_list', target_id: null });
    expect(describeLink({ type: 'product_list', target_id: null })).toBe('商品列表');
    const items = [
      { text: '商品', icon_asset_id: 11, link: { type: 'product_list', target_id: null } },
      { text: '分类', icon_asset_id: 12, link: { type: 'category', target_id: 2 } },
    ];
    expect(validateNavClient(items, 'draft')).toEqual({ ok: true });
    expect(validateNavClient(items, 'publish')).toEqual({ ok: true });
    expect(Object.keys(NAV_TARGET_LABELS).indexOf('product_list')).toBe(Object.keys(NAV_TARGET_LABELS).indexOf('category') + 1);
  });

  it('店铺电话与营业时间校验（DEC-SHOP-03）', () => {
    const base = { name: 'HOPE 严选', intro: '简介', service_phone: '400-820-1188', business_hours: '09:00-22:00' };
    expect(validateShopClient(base)).toBeNull();
    expect(validateShopClient({ ...base, business_hours: '22:00-09:00' })?.field).toBe('business_hours');
    expect(validateShopClient({ ...base, service_phone: 'abc' })?.field).toBe('service_phone');
    expect(validateShopClient({ ...base, name: '' })?.field).toBe('name');
  });

  it('发布校验汇总与错误提示映射（409 / 403 / 404）', () => {
    const checks = buildPublishChecks([createDefaultBlock('banner'), createDefaultBlock('goods')]);
    const bannerCheck = checks.find((c) => c.key === 'banner');
    const goodsCheck = checks.find((c) => c.key === 'goods');
    expect(bannerCheck?.ok).toBe(false);
    expect(goodsCheck?.ok).toBe(false);

    const conflict = describeDecorationError(new ApiClientError(409, { code: 'PUBLISH_CONFLICT', message: '并发冲突' }, 'fail'));
    expect(conflict.isConflict).toBe(true);
    expect(conflict.banner).toContain('409 PUBLISH_CONFLICT');

    const assetInUse = describeDecorationError(new ApiClientError(409, { code: 'ASSET_IN_USE', message: '被引用' }, 'fail'));
    expect(assetInUse.banner).toContain('409 ASSET_IN_USE');
    expect(assetInUse.message).toContain('解除引用');

    const forbidden = describeDecorationError(new ApiClientError(403, { code: 'FORBIDDEN', message: '无权限' }, 'fail'));
    expect(forbidden.isForbidden).toBe(true);
    expect(forbidden.banner).toContain('403 FORBIDDEN');

    const notPub = describeDecorationError(new ApiClientError(404, { code: 'PAGE_NOT_PUBLISHED', message: '未发布' }, 'fail'));
    expect(notPub.banner).toContain('404 PAGE_NOT_PUBLISHED');
  });

  it('条款下一版本号与幂等键格式（≤64 字符）', () => {
    const versions = [
      { id: 1, doc_type: 'agreement', version_no: 'v3' },
      { id: 2, doc_type: 'privacy', version_no: 'v5' },
      { id: 3, doc_type: 'agreement', version_no: 'v2' },
    ] as never;
    expect(nextTermsVersionLabel(versions, 'agreement')).toBe('v4');
    expect(nextTermsVersionLabel(versions, 'privacy')).toBe('v6');
    expect(nextTermsVersionLabel([], 'agreement')).toBe('v1');
    const k1 = makeIdempotencyKey('publish');
    const k2 = makeIdempotencyKey('publish');
    expect(k1).not.toBe(k2);
    expect(k1.length).toBeLessThanOrEqual(64);
  });
});
