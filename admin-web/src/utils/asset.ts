import type { ApiClientError } from '../api/client';
import type { AssetReferenceView, PickerSelected } from '../api/types';

export const MAX_ASSET_BYTES = 5 * 1024 * 1024;
export const MAX_BATCH_COUNT = 20;
export const MAX_CONCURRENT_UPLOADS = 3;
export const MIN_RECOMMENDED_SIDE = 600;
export const MAX_ASSET_NAME_LENGTH = 60;
export const MAX_GROUP_NAME_LENGTH = 20;

export const DIMENSION_PRESETS = [
  { label: '1200 × 600', width: 1200, height: 600 },
  { label: '1240 × 1240', width: 1240, height: 1240 },
  { label: '1080 × 1440', width: 1080, height: 1440 },
  { label: '800 × 800', width: 800, height: 800 },
  { label: '600 × 600', width: 600, height: 600 },
  { label: '900 × 900', width: 900, height: 900 },
] as const;

const EXT_MIME: Record<string, string> = {
  jpg: 'image/jpeg',
  png: 'image/png',
  webp: 'image/webp',
};

export function normalizeImageExt(filenameOrExt: string): string | null {
  const clean = filenameOrExt.trim().toLowerCase();
  const raw = clean.includes('.') ? clean.slice(clean.lastIndexOf('.') + 1) : clean;
  if (raw === 'jpg' || raw === 'jpeg') return 'jpg';
  if (raw === 'png') return 'png';
  if (raw === 'webp') return 'webp';
  return null;
}

export interface FileValidationError {
  ok: false;
  code: 'ASSET_TYPE_UNSUPPORTED' | 'ASSET_TOO_LARGE' | 'ASSET_MIME_MISMATCH' | 'VALIDATION_ERROR';
  status: number;
  message: string;
  retryable: false;
}

export type FileValidationResult =
  | { ok: true; ext: string; mime: string }
  | FileValidationError;

export function validateUploadFile(file: { name: string; size: number; type?: string }): FileValidationResult {
  const ext = normalizeImageExt(file.name);
  if (!ext) {
    return {
      ok: false,
      code: 'ASSET_TYPE_UNSUPPORTED',
      status: 415,
      message: '仅支持 jpg / png / webp 格式的静态图片',
      retryable: false,
    };
  }
  if (file.size <= 0) {
    return {
      ok: false,
      code: 'VALIDATION_ERROR',
      status: 400,
      message: '文件为空，请选择有效图片',
      retryable: false,
    };
  }
  if (file.size > MAX_ASSET_BYTES) {
    return {
      ok: false,
      code: 'ASSET_TOO_LARGE',
      status: 413,
      message: '超过单张 5MB 上限，请压缩后重新上传',
      retryable: false,
    };
  }
  const expectedMime = EXT_MIME[ext];
  const mime = (file.type || '').split(';')[0].trim().toLowerCase();
  if (mime === 'image/gif' || (mime && mime.startsWith('image/') && mime !== expectedMime)) {
    return {
      ok: false,
      code: mime === 'image/gif' && file.name.toLowerCase().endsWith('.gif') ? 'ASSET_TYPE_UNSUPPORTED' : 'ASSET_MIME_MISMATCH',
      status: 415,
      message: mime === 'image/gif' ? '仅支持 jpg / png / webp，不支持 GIF 动图' : `文件 MIME（${mime}）与扩展名 ${ext} 不一致`,
      retryable: false,
    };
  }
  return { ok: true, ext, mime: expectedMime };
}

export function validateBatchSize(count: number): { ok: boolean; message: string } {
  if (count <= 0) return { ok: false, message: '请至少选择 1 张图片' };
  if (count > MAX_BATCH_COUNT) {
    return {
      ok: false,
      message: `单批最多上传 ${MAX_BATCH_COUNT} 张，本次选择了 ${count} 张，已整批拒绝且未处理任何文件`,
    };
  }
  return { ok: true, message: '' };
}

export function codePointLength(value: string): number {
  return [...value].length;
}

export function validateGroupNameInput(raw: string): string {
  const name = raw.trim();
  if (!name) return '请输入分组名称';
  if (codePointLength(name) > MAX_GROUP_NAME_LENGTH) return '分组名称不能超过 20 字';
  return '';
}

export function validateAssetNameInput(raw: string): string {
  const name = raw.trim();
  if (!name) return '请输入素材名称';
  if (codePointLength(name) > MAX_ASSET_NAME_LENGTH) return '素材名称不能超过 60 字';
  return '';
}

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes)) return '—';
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(2)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function formatDimension(width: number, height: number): string {
  return `${width} × ${height}`;
}

export function assetThumbSrc(item: { url: string; thumbnail_url?: string | null }): string {
  return item.thumbnail_url || item.url;
}

export function sizeAdvice(width: number, height: number): string {
  return Math.min(width, height) < MIN_RECOMMENDED_SIDE ? '最短边建议 ≥600px' : '';
}

export function dimensionQuery(dim: string): { width?: number; height?: number } {
  const match = /^(\d+)x(\d+)$/.exec(dim);
  if (!match) return {};
  return { width: Number(match[1]), height: Number(match[2]) };
}

const MODULE_LABELS: Record<string, string> = {
  product: '商品',
  category: '分类',
  decoration: '装修',
  marketing: '营销',
  community: '社区',
};

const TARGET_TYPE_LABELS: Record<string, string> = {
  spu: '商品',
  product: '商品',
  category: '分类',
  page: '页面',
  ad: '广告',
  topic: '话题',
};

const FIELD_LABELS: Record<string, string> = {
  main_image: '主图',
  detail_image: '详情图',
  images: '轮播图',
  carousel: '轮播图',
  banner: 'Banner 图',
  popup: '弹窗广告图',
  image: '配图',
  icon: '导航图标',
  avatar: '头像',
  cover: '封面图',
};

export interface ReferencePresentation {
  moduleLabel: string;
  positionLabel: string;
  objectLabel: string;
  title: string;
  subtitle: string;
  canNavigate: boolean;
  path?: string;
  query?: Record<string, string | number>;
  unavailableReason?: string;
}

export function referencePresentation(ref: AssetReferenceView): ReferencePresentation {
  const moduleLabel = MODULE_LABELS[ref.module] || ref.module;
  const targetLabel = TARGET_TYPE_LABELS[ref.target_type] || ref.target_type;
  const carouselMatch = /^image_(\d+)$/.exec(ref.field);
  const decoFieldMatch = /^b(\d+)\.(img|icon|rich)(\d+)$/.exec(ref.field || '');
  const decoKindLabel: Record<string, string> = { img: '图片', icon: '图标', rich: '富文本插图' };
  const decoFieldLabel = decoFieldMatch
    ? `区块 ${Number(decoFieldMatch[1]) + 1} · ${decoKindLabel[decoFieldMatch[2]] || '配图'} 第 ${Number(decoFieldMatch[3]) + 1} 张`
    : /^t(\d+)$/.test(ref.field || '')
      ? `底部导航图标 第 ${Number(ref.field.slice(1)) + 1} 个 tab`
      : ref.field === 'logo' ? '店铺 Logo' : null;
  const positionLabel = decoFieldLabel
    || (carouselMatch ? `轮播图 第 ${Number(carouselMatch[1]) + 1} 张` : FIELD_LABELS[ref.field] || ref.field);
  const objectNo = ref.target_no || `${targetLabel} #${ref.target_id}`;
  const objectLabel = `${moduleLabel} · ${objectNo}`;
  if (ref.module === 'product') {
    return {
      moduleLabel,
      positionLabel,
      objectLabel,
      title: `${moduleLabel} ${objectNo}`,
      subtitle: `${positionLabel} · 对象 ID ${ref.target_id}`,
      canNavigate: true,
      path: '/admin/product/edit',
      query: { id: ref.target_id },
    };
  }
  if (ref.module === 'category') {
    return {
      moduleLabel,
      positionLabel,
      objectLabel,
      title: `${moduleLabel} ${objectNo}`,
      subtitle: `${positionLabel} · 分类 ID ${ref.target_id}`,
      canNavigate: true,
      path: '/admin/category',
      query: {},
    };
  }
  if (ref.module === 'decoration') {
    if (ref.target_type === 'page') {
      return {
        moduleLabel: '装修',
        positionLabel,
        objectLabel,
        title: `06 装修 · ${objectNo}`,
        subtitle: `${positionLabel} · 微页面 ID ${ref.target_id}`,
        canNavigate: true,
        path: '/admin/decoration/edit',
        query: { id: ref.target_id },
      };
    }
    if (ref.target_type === 'nav') {
      return {
        moduleLabel: '装修',
        positionLabel,
        objectLabel: '装修 · 底部导航',
        title: '06 装修 · 底部导航',
        subtitle: `${positionLabel} · 导航项`,
        canNavigate: true,
        path: '/admin/decoration/nav',
        query: {},
      };
    }
    if (ref.target_type === 'shop') {
      return {
        moduleLabel: '装修',
        positionLabel,
        objectLabel: `装修 · ${ref.target_no || '店铺 Logo'}`,
        title: '06 装修 · 店铺信息',
        subtitle: `${positionLabel} · 店铺 Logo`,
        canNavigate: true,
        path: '/admin/decoration/shop',
        query: {},
      };
    }
  }
  const moduleCode = ref.module === 'decoration' ? '06 装修' : '10 营销/社区';
  return {
    moduleLabel,
    positionLabel,
    objectLabel,
    title: objectLabel,
    subtitle: `${positionLabel} · ${targetLabel} ID ${ref.target_id}`,
    canNavigate: false,
    unavailableReason: `${moduleCode} 前端模块尚未上线，暂不能跳转到对象编辑页`,
  };
}

export interface BlockedReferenceGroup {
  assetId: number | null;
  assetName: string | null;
  refs: AssetReferenceView[];
}

export function blockedGroupsFromError(err: ApiClientError): BlockedReferenceGroup[] {
  const details = err.details;
  if (!details) return [];
  const groups: BlockedReferenceGroup[] = [];
  if (Array.isArray(details.references) && details.references.length > 0) {
    groups.push({ assetId: null, assetName: null, refs: details.references });
  }
  if (Array.isArray(details.assets)) {
    for (const entry of details.assets) {
      if (Array.isArray(entry.references)) {
        groups.push({
          assetId: entry.asset_id,
          assetName: entry.name,
          refs: entry.references,
        });
      }
    }
  }
  return groups;
}

export function toggleOrderedSelection(
  current: PickerSelected[],
  candidate: { asset_id: number; url: string; name: string; ext: string; width: number; height: number },
  limit: number,
): { next: PickerSelected[]; changed: boolean; reason: string | null } {
  const index = current.findIndex((item) => item.asset_id === candidate.asset_id);
  if (index >= 0) {
    return { next: current.filter((_, i) => i !== index), changed: true, reason: null };
  }
  if (current.length >= limit) {
    return {
      next: current,
      changed: false,
      reason: `已达选择上限（最多 ${limit} 张），请先取消已选素材`,
    };
  }
  return { next: [...current, candidate], changed: true, reason: null };
}

export function normalizeInitialSelectedIds(rawIds: number[], limit: number): { ids: number[]; truncated: boolean } {
  const safeLimit = Math.max(1, limit);
  const unique = [...new Set(rawIds.filter((id) => Number.isInteger(id) && id > 0))];
  return { ids: unique.slice(0, safeLimit), truncated: unique.length > safeLimit };
}

export function createIdempotencyKey(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return `upl-${crypto.randomUUID()}`;
  }
  return `upl-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 12)}`;
}
