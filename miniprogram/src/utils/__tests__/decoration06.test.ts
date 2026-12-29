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

  it('登录版本参数与 403 TERMS_NOT_ACCEPTED 识别（DEC-E-09）', () => {
    expect(buildAgreementVersionParam('v4', 'v2')).toBe('terms-v4/privacy-v2');
    expect(buildAgreementVersionParam('', '')).toBe('terms-v3/privacy-v2');
    expect(isTermsNotAcceptedError({ statusCode: 403, code: 'TERMS_NOT_ACCEPTED' })).toBe(true);
    expect(isTermsNotAcceptedError({ statusCode: 403, code: 'ACCOUNT_DISABLED' })).toBe(false);
    expect(isTermsNotAcceptedError({ statusCode: 400, code: 'TERMS_NOT_ACCEPTED' })).toBe(false);
  });
});
