import { describe, expect, it } from 'vitest';
import {
  buildBlockViewModels,
  buildNavViewItems,
  resolveLinkAction,
  sanitizeMpHtml,
} from '../decoration';
import { buildAgreementVersionParam } from '../userFormat';
import { isTermsNotAcceptedError } from '../termsGate';

describe('06 小程序装修与条款纯逻辑', () => {
  it('区块视图模型渲染顺序、间隔与商品下架跳过（DEC-N-02 / E-14）', () => {
    const views = buildBlockViewModels([
      { key: 'n', type: 'notice', props: { text: '满 99 包邮', mode: 'scroll' } },
      {
        key: 'b',
        type: 'banner',
        props: { images: [{ asset_id: 1, url: 'https://oss/a.png' }, { asset_id: 2, url: 'https://oss/b.png' }], interval_seconds: 5, height: 180 },
      },
      {
        key: 'g',
        type: 'goods',
        props: {
          columns: 3,
          items: [
            { id: 11, name: '上架针织衫', price_min_cents: 39900, price_max_cents: 39900, status: 'on_sale' },
            { id: 12, name: '已下架商品', price_min_cents: 100, price_max_cents: 100, status: 'off_sale' },
          ],
        },
      },
      { key: 'c', type: 'coupon', props: { coupon_template_ids: [] } },
      { key: 'cp2', type: 'coupon', props: { coupon_template_ids: [1, 2, 3, 4, 5, 6, 7] } },
    ]);
    expect(views.map((v) => v.type)).toEqual(['notice', 'banner', 'goods', 'coupon']);
    expect(views[1].intervalMs).toBe(5000);
    expect(views[1].heightPx).toBe(180);
    expect(views[2].items?.map((g) => g.id)).toEqual([11]);
    expect(views[2].gridClass).toBe('is-three');
    // 空券隐藏（E-15），超过 6 张截断保护
    expect(views[3].coupons).toHaveLength(6);

    // 商品全部下架时整块不渲染空卡片
    const allOff = buildBlockViewModels([
      { type: 'goods', props: { items: [{ id: 1, name: '下架', price_min_cents: 100, status: 'off_sale' }] } },
    ]);
    expect(allOff).toHaveLength(0);
  });

  it('富文本渲染清洗脚本、事件属性与 javascript:（DEC-E-17）', () => {
    const clean = sanitizeMpHtml('<p onclick="x()">正文</p><script>window.evil=1</script><a href="javascript:alert(1)">a</a>');
    expect(clean).not.toContain('<script');
    expect(clean).not.toContain('onclick');
    expect(clean).not.toContain('javascript:');
    expect(clean).toContain('正文');
  });

  it('导航视图与跳转仅允许站内对象（DEC-NAV-02/05，X-32）', () => {
    const nav = buildNavViewItems({
      items: [
        { text: '首页很长超过六字的标题', icon_url: 'https://oss/icon1.png', link: { type: 'page', target_id: 3 } },
        { text: '我的', link: { type: 'mine', target_id: null } },
      ],
      fallback: false,
      hidden_count: 0,
      published_at: '2026-12-25T00:00:00Z',
    }, 3, true);
    expect(nav).toHaveLength(2);
    expect(nav[0].text).toBe('首页很长超过');
    expect(nav[0].iconUrl).toBe('https://oss/icon1.png');
    expect(nav[0].active).toBe(true);
    expect(nav[1].iconUrl).toBe('/assets/icons/user.svg');

    const fallback = buildNavViewItems({ items: [], fallback: true, hidden_count: 0, published_at: null }, 1, true);
    expect(fallback).toHaveLength(4);

    expect(resolveLinkAction('page', 9)).toEqual({ kind: 'reLaunch', url: '/pages/index/index?id=9' });
    expect(resolveLinkAction('product', 21)).toEqual({ kind: 'navigateTo', url: '/pages/product/detail?id=21' });
    expect(resolveLinkAction('category', 4)).toEqual({ kind: 'navigateTo', url: '/pages/product/list?category_id=4' });
    expect(resolveLinkAction('category', null).url).toBe('/pages/category/index');
    expect(resolveLinkAction('community', null)).toEqual({ kind: 'navigateTo', url: '/pages/community/index' });
    expect(resolveLinkAction('coupon', null)).toEqual({ kind: 'navigateTo', url: '/pages/coupons/center' });
    expect(resolveLinkAction('path', 'https://evil.com').kind).toBe('toast');
  });

  it('商品列表链接直达列表页且默认图标为商品袋', () => {
    expect(resolveLinkAction('product_list', null)).toEqual({ kind: 'navigateTo', url: '/pages/product/list' });
    const nav = buildNavViewItems({
      items: [
        { text: '首页', link: { type: 'page', target_id: 3 } },
        { text: '商品', link: { type: 'product_list', target_id: null } },
      ],
      fallback: false,
      hidden_count: 0,
      published_at: null,
    }, 3, true);
    expect(nav[1].iconUrl).toBe('/assets/icons/bag.svg');
  });

  it('优惠券区块使用服务端 props.coupons 渲染真实券卡（与后台预览同字段），无券不展示裸 ID', () => {
    const views = buildBlockViewModels([
      {
        key: 'cp',
        type: 'coupon',
        props: {
          coupon_template_ids: [101, 102, 104],
          coupons: [
            {
              template_id: 101, name: '满100减10', type: 'full_reduction', amount: 1000, threshold: 10000,
              valid_type: 'fixed', valid_from: '2026-12-01T00:00:00+08:00', valid_to: '2027-01-31T23:59:59+08:00',
              valid_days: null, status: 'enabled', state: 'upcoming',
            },
            {
              template_id: 102, name: '无门槛5元券', type: 'no_threshold', amount: 500, threshold: 0,
              valid_type: 'relative', valid_from: null, valid_to: null, valid_days: 7, status: 'enabled', state: 'active',
            },
            {
              template_id: 104, name: '停用券', type: 'no_threshold', amount: 200, threshold: 0,
              valid_type: 'relative', valid_from: null, valid_to: null, valid_days: 1, status: 'disabled', state: 'disabled',
            },
          ],
        },
      },
      // 旧缓存无 coupons 字段：回退占位卡，不展示「券模板 #ID」裸 ID
      { key: 'legacy', type: 'coupon', props: { coupon_template_ids: [201] } },
      // 新字段 coupons 为空数组（停用过滤后）：整块隐藏
      { key: 'empty', type: 'coupon', props: { coupon_template_ids: [], coupons: [] } },
    ]);
    expect(views.map((v) => v.key)).toEqual(['cp', 'legacy']);
    const cards = views[0].coupons || [];
    expect(cards).toHaveLength(2);
    expect(cards[0]).toMatchObject({
      id: 101,
      templateId: 101,
      name: '满100减10',
      amountText: '¥10',
      conditionText: '满 ¥100.00 可用',
      state: 'upcoming',
      stateLabel: '未开始',
    });
    expect(cards[0].validityText).toContain('2027-01-31 23:59:59');
    expect(cards[1]).toMatchObject({ id: 102, name: '无门槛5元券', amountText: '¥5', conditionText: '无门槛立减' });
    expect(cards[1].validityText).toBe('领取后 7 天内有效');
    const legacy = views[1].coupons || [];
    expect(legacy).toHaveLength(1);
    expect(legacy[0].name).toBe('优惠券');
    expect(JSON.stringify(legacy)).not.toContain('券模板 #');
  });

  it('登录版本参数与 403 TERMS_NOT_ACCEPTED 识别（DEC-E-09）', () => {
    expect(buildAgreementVersionParam('v4', 'v2')).toBe('terms-v4/privacy-v2');
    expect(buildAgreementVersionParam('', '')).toBe('terms-v3/privacy-v2');
    expect(isTermsNotAcceptedError({ statusCode: 403, code: 'TERMS_NOT_ACCEPTED' })).toBe(true);
    expect(isTermsNotAcceptedError({ statusCode: 403, code: 'ACCOUNT_DISABLED' })).toBe(false);
    expect(isTermsNotAcceptedError({ statusCode: 400, code: 'TERMS_NOT_ACCEPTED' })).toBe(false);
  });
});
