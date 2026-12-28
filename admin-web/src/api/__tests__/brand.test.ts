import { afterEach, describe, expect, it, vi } from 'vitest';
import { fetchShopBrand, normalizeBrandPayload } from '../brand';

describe('03 店铺品牌只读接口契约解析与兜底', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('解析 /admin/brand 的 { configured, name, logo_url } 及兼容字段', () => {
    expect(normalizeBrandPayload({ configured: true, name: ' HOPE 严选 ', logo_url: ' https://cdn/x.png ' })).toEqual({
      configured: true,
      name: 'HOPE 严选',
      logoUrl: 'https://cdn/x.png',
    });
    expect(normalizeBrandPayload({ configured: false, name: null, logo_url: null })).toEqual({
      configured: false,
      name: '',
      logoUrl: '',
    });
    expect(normalizeBrandPayload({ name: null, logo_url: null })).toEqual({ configured: false, name: '', logoUrl: '' });
    expect(normalizeBrandPayload(null)).toBeNull();
  });

  it('携带 Bearer 读取；HTTP 非 2xx 与网络异常均返回 null 而不抛出', async () => {
    const fetchMock = vi.fn(async () => new Response(JSON.stringify({ configured: true, name: '真实店名', logo_url: null }), { status: 200 }));
    vi.stubGlobal('fetch', fetchMock);
    expect(await fetchShopBrand()).toEqual({ configured: true, name: '真实店名', logoUrl: '' });

    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 503 })));
    expect(await fetchShopBrand()).toBeNull();

    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('network down'); }));
    expect(await fetchShopBrand()).toBeNull();
  });
});
