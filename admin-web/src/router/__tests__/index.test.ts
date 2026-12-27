import { beforeEach, describe, expect, it, vi } from 'vitest';

const fakeWindow = {
  location: { hash: '', pathname: '/', search: '' },
  addEventListener: vi.fn(),
  scrollTo: vi.fn(),
};

vi.stubGlobal('window', fakeWindow);
vi.stubGlobal('location', fakeWindow.location);
vi.stubGlobal('history', {
  pushState: (_state: unknown, _title: string, url: string) => {
    fakeWindow.location.hash = `#${url.split('#')[1] || ''}`;
  },
  replaceState: (_state: unknown, _title: string, url: string) => {
    fakeWindow.location.hash = `#${url.split('#')[1] || ''}`;
  },
});

const { navigate, route, syncRoute } = await import('../index');

describe('hash 路由 fullKey 拼接', () => {
  beforeEach(() => {
    fakeWindow.location.hash = '';
  });

  it('无查询串时 fullKey 不带尾随 ?', () => {
    fakeWindow.location.hash = '#/admin/user';
    syncRoute();
    expect(route.path).toBe('/admin/user');
    expect(route.query).toEqual({});
    expect(route.fullKey).toBe('/admin/user');
    expect(route.fullKey.endsWith('?')).toBe(false);
  });

  it('有查询串时保留 ? 与参数', () => {
    fakeWindow.location.hash = '#/admin/user?keyword=%E5%BC%A0&status=active';
    syncRoute();
    expect(route.fullKey).toBe('/admin/user?keyword=%E5%BC%A0&status=active');
  });

  it('navigate 无查询串后登录回跳使用的 fullKey 不以 ? 结尾', () => {
    navigate('/admin/product', {}, { replace: true });
    expect(route.fullKey).toBe('/admin/product');
    navigate('/admin/product', { keyword: '针织' }, { replace: true });
    expect(route.fullKey).toBe('/admin/product?keyword=%E9%92%88%E7%BB%87');
  });
});
