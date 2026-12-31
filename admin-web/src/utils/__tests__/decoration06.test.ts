import { describe, expect, it } from 'vitest';
import { ApiClientError } from '../../api/client';
import type { DecoBlock, DecorationLink } from '../../api/decoration';
import {
  NAV_TARGET_LABELS,
  buildCouponWarnings,
  buildPublishChecks,
  contrastRatioWithWhite,
  couponAmountText,
  couponConditionText,
  couponStateLabel,
  couponValidityLabel,
  createDefaultBlock,
  deriveThemeColors,
  describeDecorationError,
  describeLink,
  extractCouponIssue,
  findInvalidBlockLinks,
  insertBlockAtEnd,
  isValidHex6,
  linkTypesForCapabilities,
  makeIdempotencyKey,
  missingCouponCard,
  moveItemInArray,
  nextTermsVersionLabel,
  normalizeBlockLink,
  removeAtIndex,
  sanitizeRichHtml,
  toCouponCard,
  validateBlockLinks,
  validateNavClient,
  validateShopClient,
  type CouponLookupCard,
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

  it('跳转类型按能力配置且中文标签一致（coupon 显示优惠券，底导不含 coupon）', () => {
    expect(NAV_TARGET_LABELS.coupon).toBe('优惠券');
    const base = linkTypesForCapabilities();
    expect(base).toEqual(['page', 'product', 'category', 'product_list']);
    const block = linkTypesForCapabilities({ coupon: true });
    expect(block).toEqual(['page', 'product', 'category', 'product_list', 'coupon']);
    expect(block.map((t) => NAV_TARGET_LABELS[t])).toEqual(['微页面', '商品', '分类', '商品列表', '优惠券']);
    const notice = linkTypesForCapabilities({ coupon: true, community: true, mine: true });
    expect(notice).toContain('coupon');
    expect(notice).toContain('community');
    expect(notice).toContain('mine');
    expect(notice).not.toContain('cart');
    const nav = linkTypesForCapabilities({ community: true, mine: true, cart: true });
    expect(nav).toEqual(['page', 'product', 'category', 'product_list', 'community', 'mine', 'cart']);
    expect(nav).not.toContain('coupon');
    expect(nav).toContain('cart');
    expect(nav.map((t) => NAV_TARGET_LABELS[t]).every((label) => Boolean(label) && /^[\u4e00-\u9fa5]+$/.test(label))).toBe(true);
    expect(describeLink({ type: 'coupon', target_id: 5039 })).toBe('优惠券 #5039');
    expect(describeLink({ type: 'coupon', target_id: undefined })).toBe('优惠券');
    const navWithCoupon = [
      { text: '首页', icon_asset_id: 11, link: { type: 'page', target_id: 1 } },
      { text: '优惠券', icon_asset_id: 12, link: { type: 'coupon', target_id: null } },
    ];
    expect(validateNavClient(navWithCoupon, 'draft')).toMatchObject({ ok: false, code: 'LINK_INVALID' });
  });

  it('区块跳转目标校验：类型非空但目标为空阻断，清掉空目标无旧目标残留', () => {
    expect(validateBlockLinks([{ key: 'i1', type: 'image', props: { link: { type: 'coupon' } } }])).toMatchObject({ ok: false, blockIndex: 0 });
    const missing = findInvalidBlockLinks([{ key: 'i1', type: 'image', props: { link: { type: 'coupon', target_id: undefined } } }]);
    expect(missing).toHaveLength(1);
    expect(missing[0].message).toContain('优惠券');
    expect(missing[0].message).toContain('选择具体目标');
    expect(missing[0].message).not.toContain('5039');
    expect(missing[0].message).not.toContain('LINK_INVALID');
    expect(validateBlockLinks([{ key: 'i1', type: 'image', props: { link: { type: 'coupon', target_id: 101 } } }]).ok).toBe(true);
    expect(validateBlockLinks([{ key: 'i1', type: 'image', props: { link: { type: 'product_list', target_id: null } } }]).ok).toBe(true);
    expect(validateBlockLinks([{ key: 'n1', type: 'notice', props: { link: { type: 'mine', target_id: null } } }]).ok).toBe(true);

    const checks = buildPublishChecks([{ key: 'i1', type: 'image', props: { link: { type: 'coupon' } } }]);
    const linkCheck = checks.find((c) => c.code === 'LINK_INVALID');
    expect(linkCheck).toMatchObject({ ok: false, code: 'LINK_INVALID', blockIndex: 0, field: 'link' });
    expect(linkCheck?.label).toMatch(/^第 1 个区块 · 图片 · 点击跳转 · /);
    expect(linkCheck?.detail).toContain('优惠券');
    const okCheck = buildPublishChecks([{ key: 'i1', type: 'image', props: { link: { type: 'coupon', target_id: 101 } } }]).find((c) => c.code === 'LINK_INVALID');
    expect(okCheck).toBeUndefined();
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

  it('发布校验逐项文案与错误提示映射（错误码放次级信息）', () => {
    const checks = buildPublishChecks([createDefaultBlock('banner'), createDefaultBlock('goods')]);
    const bannerIssue = checks.find((c) => c.blockType === 'banner' && c.field === 'images');
    const goodsIssue = checks.find((c) => c.blockType === 'goods' && c.field === 'product_ids');
    expect(bannerIssue).toMatchObject({ ok: false, blockIndex: 0, field: 'images' });
    expect(goodsIssue).toMatchObject({ ok: false, blockIndex: 1, field: 'product_ids' });
    expect(bannerIssue?.label).toBe('第 1 个区块 · 轮播图 · 图片 · 至少上传 1 张图片');
    expect(goodsIssue?.label).toBe('第 2 个区块 · 商品列表 · 商品 · 至少选择 1 个商品');

    const conflict = describeDecorationError(new ApiClientError(409, { code: 'PUBLISH_CONFLICT', message: '并发冲突' }, 'fail'));
    expect(conflict.isConflict).toBe(true);
    expect(conflict.banner).not.toContain('PUBLISH_CONFLICT');
    expect(conflict.banner).not.toContain('409');
    expect(conflict.codeText).toContain('PUBLISH_CONFLICT');
    expect(conflict.codeText).toContain('HTTP 409');

    const assetInUse = describeDecorationError(new ApiClientError(409, { code: 'ASSET_IN_USE', message: '被引用' }, 'fail'));
    expect(assetInUse.banner).not.toContain('ASSET_IN_USE');
    expect(assetInUse.codeText).toContain('ASSET_IN_USE');
    expect(assetInUse.message).toContain('解除引用');

    const forbidden = describeDecorationError(new ApiClientError(403, { code: 'FORBIDDEN', message: '无权限' }, 'fail'));
    expect(forbidden.isForbidden).toBe(true);
    expect(forbidden.banner).not.toContain('FORBIDDEN');
    expect(forbidden.codeText).toContain('HTTP 403');

    const notPub = describeDecorationError(new ApiClientError(404, { code: 'PAGE_NOT_PUBLISHED', message: '未发布' }, 'fail'));
    expect(notPub.banner).not.toContain('PAGE_NOT_PUBLISHED');
    expect(notPub.codeText).toContain('PAGE_NOT_PUBLISHED');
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

  it('券卡字段格式化与标签（与小程序领券中心同口径）', () => {
    expect(couponAmountText(1000)).toBe('¥10');
    expect(couponAmountText(1050)).toBe('¥10.50');
    expect(couponConditionText(10000)).toBe('满 ¥100.00 可用');
    expect(couponConditionText(0)).toBe('无门槛立减');
    expect(couponValidityLabel({ valid_type: 'relative', valid_days: 7 })).toBe('领取后 7 天内有效');
    expect(couponValidityLabel({ valid_type: 'fixed', valid_to: '2027-01-31T23:59:59+08:00' })).toContain('2027-01-31 23:59:59');
    expect(couponStateLabel('upcoming')).toBe('未开始');
    expect(couponStateLabel('ended')).toBe('已结束');
    expect(couponStateLabel('disabled')).toBe('已停用');
    const card = toCouponCard({
      id: 101, name: '满100减10', type: 'full_reduction', amount: 1000, threshold: 10000,
      valid_type: 'fixed', valid_from: '2026-12-01T00:00:00+08:00', valid_to: '2027-01-31T23:59:59+08:00', valid_days: null,
      status: 'enabled', state: 'active',
    });
    expect(card.template_id).toBe(101);
    expect(card.name).toBe('满100减10');
    expect(card.state).toBe('active');
  });

  it('券校验阻断错误解析定位（404 COUPON_TEMPLATE_NOT_FOUND / 400 COUPON_DISABLED）', () => {
    const disabled = new ApiClientError(400, {
      code: 'COUPON_DISABLED',
      message: '第 2 个区块 · 优惠券 → #104 已停用',
      field: 'blocks[1].props.coupon_template_ids',
      details: {
        block_index: 1, block_no: 2, block_type: 'coupon', block_key: 'blk_x',
        coupon_template_id: 104, location: '第 2 个区块 · 优惠券 → #104', stage: 'save',
      },
    }, 'fail');
    const issue = extractCouponIssue(disabled);
    expect(issue).toMatchObject({
      code: 'COUPON_DISABLED',
      blockIndex: 1,
      couponTemplateId: 104,
      location: '第 2 个区块 · 优惠券 → #104',
      stage: 'save',
    });
    const view = describeDecorationError(disabled);
    expect(view.banner).not.toContain('COUPON_DISABLED');
    expect(view.banner).toContain('第 2 个区块 · 优惠券 → #104');
    expect(view.banner).not.toContain('字段 blocks');
    expect(view.codeText).toContain('COUPON_DISABLED');
    expect(view.codeText).toContain('HTTP 400');

    const missing = new ApiClientError(404, {
      code: 'COUPON_TEMPLATE_NOT_FOUND',
      message: '第 1 个区块 · 优惠券 → #999999 不存在或已删除',
      field: 'blocks[0].props.coupon_template_ids',
      details: { block_index: 0, coupon_template_id: 999999, location: '第 1 个区块 · 优惠券 → #999999', stage: 'publish' },
    }, 'fail');
    expect(extractCouponIssue(missing)).toMatchObject({ blockIndex: 0, couponTemplateId: 999999, stage: 'publish' });
    expect(extractCouponIssue(new ApiClientError(404, { code: 'PAGE_NOT_FOUND', message: 'x' }, 'fail'))).toBeNull();
  });

  it('发布校验含券：有效/未开始/已结束/停用/不存在与超 6 张定位', () => {
    const lookup: Record<number, CouponLookupCard> = {
      101: toCouponCard({ id: 101, name: '满100减10', amount: 1000, threshold: 10000, valid_type: 'relative', valid_days: 7, status: 'enabled', state: 'active' }),
      102: toCouponCard({ id: 102, name: '未开始券', amount: 500, threshold: 0, valid_type: 'relative', valid_days: 3, status: 'enabled', state: 'upcoming' }),
      103: toCouponCard({ id: 103, name: '已结束券', amount: 300, threshold: 0, valid_type: 'fixed', valid_to: '2026-01-01T00:00:00+08:00', status: 'enabled', state: 'ended' }),
      104: toCouponCard({ id: 104, name: '停用券', amount: 200, threshold: 0, valid_type: 'relative', valid_days: 1, status: 'disabled', state: 'disabled' }),
      999: missingCouponCard(999),
    };
    const blocks: DecoBlock[] = [
      { key: 'b0', type: 'notice', props: { text: '公告' } },
      { key: 'b1', type: 'coupon', props: { coupon_template_ids: [101, 102, 103] } },
      { key: 'b2', type: 'coupon', props: { coupon_template_ids: [104, 999] } },
    ];
    const checks = buildPublishChecks(blocks, undefined, lookup);
    const ok101 = checks.find((c) => c.key === 'coupon-1-101');
    expect(ok101).toMatchObject({ ok: true, blockIndex: 1, couponTemplateId: 101 });
    const start102 = checks.find((c) => c.key === 'coupon-1-102');
    expect(start102?.ok).toBe(true);
    expect(start102?.detail).toContain('未开始');
    const end103 = checks.find((c) => c.key === 'coupon-1-103');
    expect(end103?.ok).toBe(true);
    expect(end103?.detail).toContain('已结束');
    const disabled104 = checks.find((c) => c.key === 'coupon-2-104');
    expect(disabled104).toMatchObject({ ok: false, blockIndex: 2, couponTemplateId: 104, code: 'COUPON_DISABLED' });
    expect(disabled104?.location).toBe('第 3 个区块 · 优惠券 → #104');
    const missing999 = checks.find((c) => c.key === 'coupon-2-999');
    expect(missing999).toMatchObject({ ok: false, blockIndex: 2, couponTemplateId: 999, code: 'COUPON_TEMPLATE_NOT_FOUND' });
    expect(missing999?.location).toBe('第 3 个区块 · 优惠券 → #999');

    const warnings = buildCouponWarnings(blocks, lookup);
    expect(warnings.map((w) => w.code)).toEqual(['COUPON_NOT_STARTED', 'COUPON_ENDED']);
    expect(warnings[0].location).toBe('第 2 个区块 · 优惠券 → #102');
    expect(warnings[0].message).toContain('尚未开始');

    const over: DecoBlock[] = [{ key: 'b0', type: 'coupon', props: { coupon_template_ids: [1, 2, 3, 4, 5, 6, 7] } }];
    const overChecks = buildPublishChecks(over, undefined, lookup);
    const limit = overChecks.find((c) => c.code === 'COUPON_LIMIT');
    expect(limit).toMatchObject({ ok: false, blockIndex: 0 });
    expect(limit?.label).toContain('第 1 个区块 · 优惠券');
  });
});
