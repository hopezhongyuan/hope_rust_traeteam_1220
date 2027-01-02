import fs from 'node:fs';
import path from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fetchMpShop } from '../../api/decoration';
import { callShopServicePhone, SERVICE_PHONE_EMPTY_TIP, SERVICE_PHONE_READ_FAIL_TIP } from '../customerService';
import type { MpShopData } from '../../api/decoration';

vi.mock('../../api/decoration', () => ({
  fetchMpShop: vi.fn(),
}));

const MP_SRC = path.resolve(__dirname, '../..');
const ROOT = path.resolve(MP_SRC, '../..');

async function loadPageBlueprint(load: () => Promise<unknown>): Promise<Record<string, any>> {
  let blueprint: Record<string, any> | undefined;
  vi.stubGlobal('Page', (opts: Record<string, any>) => { blueprint = opts; });
  vi.resetModules();
  await load();
  if (!blueprint) throw new Error('Page 未注册');
  return blueprint;
}

function shopFixture(servicePhone: string): MpShopData {
  return {
    name: 'HOPE 严选',
    logo_asset_id: null,
    logo_url: null,
    intro: '',
    service_phone: servicePhone,
    business_hours: '09:00-22:00',
  };
}

const makePhoneCall = vi.fn();
const showToast = vi.fn();

beforeEach(() => {
  vi.clearAllMocks();
  vi.stubGlobal('wx', { makePhoneCall, showToast });
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('小程序统一客服拨号：读取店铺电话、降级提示与多入口复用', () => {
  it('有电话时调用 wx.makePhoneCall 且号码原样传入（保留连字符，不做二次加工）', async () => {
    vi.mocked(fetchMpShop).mockResolvedValueOnce(shopFixture('400-820-1188'));
    await callShopServicePhone();
    expect(fetchMpShop).toHaveBeenCalledTimes(1);
    expect(makePhoneCall).toHaveBeenCalledTimes(1);
    expect(makePhoneCall).toHaveBeenCalledWith({ phoneNumber: '400-820-1188' });
    expect(showToast).not.toHaveBeenCalled();

    vi.mocked(fetchMpShop).mockResolvedValueOnce(shopFixture('0571-88001234'));
    await callShopServicePhone();
    expect(makePhoneCall).toHaveBeenLastCalledWith({ phoneNumber: '0571-88001234' });
  });

  it('未配置电话或电话为空白时不拨号，提示引导去后台「装修 → 店铺信息」补电话且不提未开发', async () => {
    for (const emptyPhone of ['', '   ']) {
      vi.mocked(fetchMpShop).mockResolvedValueOnce(shopFixture(emptyPhone));
      await callShopServicePhone();
    }
    expect(makePhoneCall).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledTimes(2);
    for (const call of showToast.mock.calls) {
      expect(call[0].icon).toBe('none');
      expect(call[0].title).toContain('装修 → 店铺信息');
      expect(call[0].title).toContain('客服电话');
      expect(call[0].title).not.toContain('未开发');
    }
    expect(showToast).toHaveBeenCalledWith(expect.objectContaining({ title: SERVICE_PHONE_EMPTY_TIP }));
  });

  it('接口不可用或读取失败时不拨号，降级提示明确引导去后台补电话', async () => {
    vi.mocked(fetchMpShop).mockRejectedValueOnce(new Error('network unavailable'));
    await callShopServicePhone();
    vi.mocked(fetchMpShop).mockRejectedValueOnce({ statusCode: 503, code: 'SERVICE_UNAVAILABLE' });
    await callShopServicePhone();

    expect(makePhoneCall).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledTimes(2);
    expect(showToast).toHaveBeenCalledWith(expect.objectContaining({ title: SERVICE_PHONE_READ_FAIL_TIP }));
    for (const call of showToast.mock.calls) {
      expect(call[0].title).toContain('装修 → 店铺信息');
      expect(call[0].title).not.toContain('未开发');
    }
  });

  it('商品详情、店铺页（拨号与联系客服）、个人中心与登录页客服入口统一复用同一拨号逻辑', async () => {
    const shop = await loadPageBlueprint(() => import('../../pages/shop/index'));
    const mine = await loadPageBlueprint(() => import('../../pages/mine/index'));
    const login = await loadPageBlueprint(() => import('../../pages/login/index'));
    const detail = await loadPageBlueprint(() => import('../../pages/product/detail'));
    expect(detail.onContactService).toBeUndefined();

    const handlers = [
      () => shop.onCall.call({}),
      () => mine.onContactService.call({}),
      () => login.onContactService.call({}),
    ];

    for (const trigger of handlers) {
      vi.mocked(fetchMpShop).mockResolvedValueOnce(shopFixture('400-820-1188'));
      await trigger();
    }
    expect(makePhoneCall).toHaveBeenCalledTimes(3);
    for (const call of makePhoneCall.mock.calls) expect(call[0]).toEqual({ phoneNumber: '400-820-1188' });

    makePhoneCall.mockClear();
    showToast.mockClear();
    for (const trigger of handlers) {
      vi.mocked(fetchMpShop).mockRejectedValueOnce(new Error('api down'));
      await trigger();
    }
    expect(makePhoneCall).not.toHaveBeenCalled();
    expect(showToast).toHaveBeenCalledTimes(3);
    for (const call of showToast.mock.calls) expect(call[0].title).toContain('装修 → 店铺信息');
  });

  it('各入口 WXML 绑定统一客服方法且无残留 open-type=contact 或「未开发」桩', () => {
    const detailWxml = fs.readFileSync(path.join(MP_SRC, 'pages/product/detail.wxml'), 'utf8');
    const detailTs = fs.readFileSync(path.join(MP_SRC, 'pages/product/detail.ts'), 'utf8');
    // v2 详情页精简：底部三图标（含客服入口）已移除，客服仍由店铺页 / 个人中心 / 登录禁用面板可达
    expect(detailWxml).not.toContain('detail-contact-service');
    expect(detailTs).not.toContain('onContactService');
    expect(detailTs).not.toContain('onStubService');
    expect(detailTs).not.toContain('在线客服模块未开发');

    const shopWxml = fs.readFileSync(path.join(MP_SRC, 'pages/shop/index.wxml'), 'utf8');
    for (const id of ['shop-call-btn', 'shop-contact-btn']) {
      const tag = shopWxml.split('\n').find((l) => l.includes(`data-testid="${id}"`)) || '';
      expect(tag).toContain('bindtap="onCall"');
      expect(tag).not.toContain('open-type="contact"');
    }

    for (const [page, id] of [['mine', 'mine-contact-service'], ['login', 'login-contact-service']] as const) {
      const wxml = fs.readFileSync(path.join(MP_SRC, `pages/${page}/index.wxml`), 'utf8');
      const tag = wxml.split('\n').find((l) => l.includes(`data-testid="${id}"`)) || '';
      expect(tag).toContain('bindtap="onContactService"');
      expect(tag).not.toContain('open-type="contact"');
    }

    const adminView = fs.readFileSync(path.join(ROOT, 'admin-web/src/views/DecorationShopView.vue'), 'utf8');
    expect(adminView).toContain('展示在小程序商品详情与店铺页，点击直接拨号');
  });
});
