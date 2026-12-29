import { describe, expect, it } from 'vitest';
import { ApiClientError } from '../../api/client';
import type { AssetReferenceView } from '../../api/types';
import {
  blockedGroupsFromError,
  codePointLength,
  dimensionQuery,
  formatBytes,
  formatDimension,
  MAX_ASSET_BYTES,
  normalizeImageExt,
  normalizeInitialSelectedIds,
  referencePresentation,
  sizeAdvice,
  toggleOrderedSelection,
  validateAssetNameInput,
  validateBatchSize,
  assetThumbSrc,
  validateGroupNameInput,
  validateUploadFile,
} from '../asset';

describe('05 素材格式、大小与批量预检（ASSET-AST-01/02、BR-UP-01..04）', () => {
  it('jpeg 归一 jpg，gif 拒绝 415，超 5MB 拒绝 413', () => {
    expect(normalizeImageExt('a.JPEG')).toBe('jpg');
    expect(validateUploadFile({ name: 'ok.jpeg', size: 1024, type: 'image/jpeg' })).toEqual({
      ok: true,
      ext: 'jpg',
      mime: 'image/jpeg',
    });
    const gif = validateUploadFile({ name: 'a.gif', size: 100, type: 'image/gif' });
    expect(gif).toMatchObject({ ok: false, status: 415, code: 'ASSET_TYPE_UNSUPPORTED' });
    const large = validateUploadFile({ name: 'a.png', size: MAX_ASSET_BYTES + 1, type: 'image/png' });
    expect(large).toMatchObject({ ok: false, status: 413, code: 'ASSET_TOO_LARGE' });
    expect(MAX_ASSET_BYTES).toBe(5 * 1024 * 1024);
  });

  it('伪造扩展名导致 MIME 不一致时本地拦截 415', () => {
    const fake = validateUploadFile({ name: 'a.jpg', size: 200, type: 'image/png' });
    expect(fake).toMatchObject({ ok: false, status: 415, code: 'ASSET_MIME_MISMATCH' });
  });

  it('单批 >20 整批拒绝，20 张通过，空批拒绝', () => {
    expect(validateBatchSize(20).ok).toBe(true);
    expect(validateBatchSize(21)).toMatchObject({ ok: false, message: expect.stringContaining('整批拒绝') });
    expect(validateBatchSize(0).ok).toBe(false);
  });

  it('列表缩略图优先 thumbnail_url，缺省回退 url 且不改写原图地址', () => {
    const original = 'https://test3.aition.xin/oss-file/assets/2026/12/old.png';
    const thumb = 'https://bucket.oss-cn-beijing.aliyuncs.com/assets/v2/abc.png?x-oss-process=image/auto-orient,1';
    expect(assetThumbSrc({ url: original })).toBe(original);
    expect(assetThumbSrc({ url: original, thumbnail_url: null })).toBe(original);
    expect(assetThumbSrc({ url: original, thumbnail_url: '' })).toBe(original);
    expect(assetThumbSrc({ url: original, thumbnail_url: thumb })).toBe(thumb);
  });

  it('分组 ≤20 字、素材 ≤60 字按字符数校验，尺寸提示不阻断', () => {
    expect(validateGroupNameInput('字'.repeat(20))).toBe('');
    expect(validateGroupNameInput('字'.repeat(21))).toContain('20');
    expect(validateGroupNameInput('   ')).not.toBe('');
    expect(validateAssetNameInput('名'.repeat(60))).toBe('');
    expect(validateAssetNameInput('名'.repeat(61))).toContain('60');
    expect(codePointLength('😀😀')).toBe(2);
    expect(sizeAdvice(400, 400)).toBe('最短边建议 ≥600px');
    expect(sizeAdvice(600, 800)).toBe('');
  });
});

describe('展示格式与引用来源跳转/409 数据解析', () => {
  it('字节数 KB/MB 两位小数与宽高格式', () => {
    expect(formatBytes(422272)).toBe('412.38 KB');
    expect(formatBytes(1.5 * 1024 * 1024)).toBe('1.50 MB');
    expect(formatDimension(1200, 600)).toBe('1200 × 600');
    expect(dimensionQuery('1200x600')).toEqual({ width: 1200, height: 600 });
    expect(dimensionQuery('bad')).toEqual({});
  });

  const productRef: AssetReferenceView = {
    id: 1,
    asset_id: 10,
    module: 'product',
    target_type: 'spu',
    target_id: 42,
    target_no: 'SPU-1042',
    field: 'main_image',
    created_at: '2026-12-24T00:00:00Z',
  };

  it('商品引用展示模块/对象/位置并可跳转到商品编辑', () => {
    const view = referencePresentation(productRef);
    expect(view.canNavigate).toBe(true);
    expect(view.path).toBe('/admin/product/edit');
    expect(view.query).toEqual({ id: 42 });
    expect(view.title).toContain('SPU-1042');
    expect(view.positionLabel).toBe('主图');
  });

  it('已上线装修模块引用可跳转到页面编辑器/导航/店铺', () => {
    const deco = referencePresentation({ ...productRef, module: 'decoration', target_type: 'page', target_id: 7, target_no: '首页', field: 'b0.img1' });
    expect(deco.canNavigate).toBe(true);
    expect(deco.path).toBe('/admin/decoration/edit');
    expect(deco.query).toEqual({ id: 7 });
    expect(deco.positionLabel).toContain('区块 1');
    const nav = referencePresentation({ ...productRef, module: 'decoration', target_type: 'nav', target_id: 1, field: 't0' });
    expect(nav.path).toBe('/admin/decoration/nav');
    const shop = referencePresentation({ ...productRef, module: 'decoration', target_type: 'shop', target_id: 1, field: 'logo' });
    expect(shop.path).toBe('/admin/decoration/shop');
  });

  it('同时解析单删 details.references 与批删 details.assets', () => {
    const single = new ApiClientError(409, {
      code: 'ASSET_IN_USE',
      message: '素材已被引用',
      details: { references: [productRef], ref_count: 1 },
    }, '素材已被引用');
    expect(blockedGroupsFromError(single)).toHaveLength(1);
    expect(blockedGroupsFromError(single)[0].refs[0].target_no).toBe('SPU-1042');

    const batch = new ApiClientError(409, {
      code: 'ASSET_IN_USE',
      message: '部分素材已被引用',
      details: { assets: [{ asset_id: 10, name: 'a.jpg', references: [productRef] }] },
    }, '部分素材已被引用');
    expect(blockedGroupsFromError(batch)[0].assetName).toBe('a.jpg');
  });
});

describe('选择器按选择顺序与上限置灰（BR-PCK-01..05）', () => {
  const a = { asset_id: 1, url: 'https://cdn/a.jpg', name: 'a', ext: 'jpg', width: 1200, height: 600 };
  const b = { asset_id: 2, url: 'https://cdn/b.png', name: 'b', ext: 'png', width: 800, height: 800 };
  const c = { asset_id: 3, url: 'https://cdn/c.webp', name: 'c', ext: 'webp', width: 600, height: 600 };

  it('多选保持点击顺序、再次点击取消、满上限拒绝并给原因', () => {
    const r1 = toggleOrderedSelection([], b, 2);
    const r2 = toggleOrderedSelection(r1.next, a, 2);
    expect(r2.next.map((x) => x.asset_id)).toEqual([2, 1]);
    const r3 = toggleOrderedSelection(r2.next, c, 2);
    expect(r3.changed).toBe(false);
    expect(r3.reason).toContain('上限');
    expect(r3.next.map((x) => x.asset_id)).toEqual([2, 1]);
    const r4 = toggleOrderedSelection(r2.next, b, 2);
    expect(r4.next.map((x) => x.asset_id)).toEqual([1]);
  });

  it('初始已选 ID 去重并按上限截断，供编辑页回显已选 asset_id', () => {
    expect(normalizeInitialSelectedIds([3, 1, 3, 2, -1], 3)).toEqual({ ids: [3, 1, 2], truncated: false });
    expect(normalizeInitialSelectedIds([5, 6, 7], 2)).toEqual({ ids: [5, 6], truncated: true });
  });
});
