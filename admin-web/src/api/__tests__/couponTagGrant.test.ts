import { afterEach, describe, expect, it, vi } from 'vitest';
import { inferRequiredPermission } from '../client';
import { marketingApi, tagGrantBatchExportPath } from '../marketing';

interface CapturedCall {
  url: string;
  method: string;
  body: unknown;
}

function stubFetch(payload: unknown = { ok: true }): CapturedCall[] {
  const calls: CapturedCall[] = [];
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    calls.push({
      url: String(input),
      method: init?.method || 'GET',
      body: init?.body ? JSON.parse(String(init.body)) : undefined,
    });
    return new Response(JSON.stringify(payload), { status: 200, headers: { 'Content-Type': 'application/json' } });
  });
  vi.stubGlobal('fetch', fetchMock);
  return calls;
}

describe('按标签发券后台接口封装', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('预览接口按 tag_id 查询，走 GET 与营销只读权限映射', async () => {
    const calls = stubFetch({ eligible_count: 195 });
    await marketingApi.tagGrantPreview(12, 8);
    expect(calls).toHaveLength(1);
    expect(calls[0].url).toBe('/admin/marketing/coupons/12/tag-grant/preview?tag_id=8');
    expect(calls[0].method).toBe('GET');
    expect(inferRequiredPermission('GET', '/admin/marketing/coupons/12/tag-grant/preview')).toBe('marketing:read');
  });

  it('创建批次提交 tag_id 与 idempotency_key，执行与重试走 POST', async () => {
    const calls = stubFetch({ id: 31 });
    await marketingApi.createTagGrantBatch(12, { tag_id: 8, idempotency_key: 'coupon-tag:12:8:abc', remark: '元旦回馈' });
    await marketingApi.executeTagGrantBatch(12, 31);
    await marketingApi.retryTagGrantBatch(12, 31);
    expect(calls.map((c) => `${c.method} ${c.url}`)).toEqual([
      'POST /admin/marketing/coupons/12/tag-grant-batches',
      'POST /admin/marketing/coupons/12/tag-grant-batches/31/execute',
      'POST /admin/marketing/coupons/12/tag-grant-batches/31/retry',
    ]);
    expect(calls[0].body).toEqual({ tag_id: 8, idempotency_key: 'coupon-tag:12:8:abc', remark: '元旦回馈' });
    expect(calls[1].body).toEqual({});
    expect(calls[2].body).toEqual({});
    expect(inferRequiredPermission('POST', '/admin/marketing/coupons/12/tag-grant-batches')).toBe('marketing:coupon');
    expect(inferRequiredPermission('POST', '/admin/marketing/coupons/12/tag-grant-batches/31/execute')).toBe('marketing:coupon');
    expect(inferRequiredPermission('POST', '/admin/marketing/coupons/12/tag-grant-batches/31/retry')).toBe('marketing:coupon');
  });

  it('批次详情、列表与明细分页查询透传筛选参数', async () => {
    const calls = stubFetch({ items: [], total: 0, page: 1, page_size: 20, has_more: false });
    await marketingApi.tagGrantBatch(12, 31);
    await marketingApi.tagGrantBatches(12, { status: 'partial_failed', page: 2, page_size: 20 });
    await marketingApi.tagGrantBatchItems(12, 31, { status: 'failed', skip_reason: undefined, user_id: 1001, page: 1, page_size: 20 });
    expect(calls.map((c) => `${c.method} ${c.url}`)).toEqual([
      'GET /admin/marketing/coupons/12/tag-grant-batches/31',
      'GET /admin/marketing/coupons/12/tag-grant-batches?status=partial_failed&page=2&page_size=20',
      'GET /admin/marketing/coupons/12/tag-grant-batches/31/items?status=failed&user_id=1001&page=1&page_size=20',
    ]);
    expect(inferRequiredPermission('GET', '/admin/marketing/coupons/12/tag-grant-batches/31/items')).toBe('marketing:read');
  });

  it('明细导出路径带筛选条件且不携带幂等键或技术参数', () => {
    expect(tagGrantBatchExportPath(12, 31)).toBe('/admin/marketing/coupons/12/tag-grant-batches/31/items/export');
    expect(tagGrantBatchExportPath(12, 31, { status: 'failed', skip_reason: 'already_owned' }))
      .toBe('/admin/marketing/coupons/12/tag-grant-batches/31/items/export?status=failed&skip_reason=already_owned');
    expect(inferRequiredPermission('GET', '/admin/marketing/coupons/12/tag-grant-batches/31/items/export')).toBe('marketing:read');
  });
});
