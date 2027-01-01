import type { BlockType, DecoCouponCard, DecorationLink, DecorationWarning, DecoBlock, TermsVersionView } from '../api/decoration';
import { ApiClientError } from '../api/client';
import { formatBeijingDateTime } from './format';
import { formatMoney } from './marketing';

export const MAX_BLOCKS = 20;
export const MAX_PAGES = 20;
export const MAX_BANNER_IMAGES = 10;
export const MAX_GOODS = 30;
export const MAX_CATEGORY_ITEMS = 10;
export const MIN_CATEGORY_ITEMS = 2;
export const MAX_COUPONS = 6;
export const MAX_NAV_ITEMS = 5;
export const MIN_NAV_ITEMS = 2;
export const MAX_NAV_TEXT = 6;

export const BLOCK_TYPE_META: Record<BlockType, { label: string; desc: string; short: string }> = {
  banner: { label: '轮播图', desc: '1–10 张图，可设跳转、高度与间隔', short: '轮播' },
  image: { label: '图片', desc: '单图或双列排版，支持跳转', short: '图片' },
  goods: { label: '商品列表', desc: '手动选品或按分类，2 / 3 列，最多 30 个', short: '商品' },
  category: { label: '分类导航', desc: '2–10 个分类，图标 + 名称', short: '分类' },
  richtext: { label: '富文本', desc: '标题、段落、加粗、列表与图片', short: '富文本' },
  coupon: { label: '优惠券', desc: '引用营销券模板，最多 6 张', short: '优惠券' },
  notice: { label: '公告', desc: '单行滚动或两行静态，可设跳转', short: '公告' },
};

export function blockTypeLabel(type: string): string {
  return BLOCK_TYPE_META[type as BlockType]?.label || type || '未知区块';
}

let blockKeySeq = 0;
export function nextBlockKey(): string {
  blockKeySeq += 1;
  return `blk_${Date.now().toString(36)}_${blockKeySeq}_${Math.random().toString(36).slice(2, 6)}`;
}

export function createDefaultBlock(type: BlockType): DecoBlock {
  const key = nextBlockKey();
  switch (type) {
    case 'banner':
      return { key, type, props: { images: [], interval_seconds: 4, height: 172 } };
    case 'image':
      return { key, type, props: { layout: 'single', images: [] } };
    case 'goods':
      return { key, type, props: { mode: 'manual', columns: 2, product_ids: [] } };
    case 'category':
      return { key, type, props: { items: [] } };
    case 'richtext':
      return { key, type, props: { html: '<p>在这里输入富文本内容</p>' } };
    case 'coupon':
      return { key, type, props: { coupon_template_ids: [] } };
    case 'notice':
      return { key, type, props: { text: '', mode: 'scroll' } };
  }
}

export function cloneBlocks(blocks: DecoBlock[]): DecoBlock[] {
  return JSON.parse(JSON.stringify(Array.isArray(blocks) ? blocks : [])) as DecoBlock[];
}

export function blockSummary(block: DecoBlock): string {
  const p = block?.props || {};
  switch (block?.type) {
    case 'banner':
      return `${blockTypeLabel(block.type)} · ${(p.images || []).length} 张图片`;
    case 'image':
      return `${blockTypeLabel(block.type)} · ${p.layout === 'double' ? '双列' : '单图'} ${(p.images || []).length} 张`;
    case 'goods': {
      const mode = p.mode === 'category' ? `分类 #${p.category_id ?? '—'}` : `手动 ${(p.product_ids || []).length} 个`;
      return `商品列表 · ${mode} · ${p.columns || 2} 列`;
    }
    case 'category':
      return `分类导航 · ${(p.items || []).length} 个分类`;
    case 'richtext':
      return `富文本 · ${plainTextFromHtml(p.html || '').length} 字`;
    case 'coupon':
      return `优惠券 · ${(p.coupon_template_ids || []).length} 张券`;
    case 'notice':
      return `公告 · ${String(p.text || '').slice(0, 14) || '未填写'}${String(p.text || '').length > 14 ? '…' : ''}`;
    default:
      return blockTypeLabel(block?.type || '');
  }
}

/** 上移 / 下移返回新数组；越界返回 null 表示不变。 */
export function moveItemInArray<T>(list: readonly T[], index: number, delta: -1 | 1): T[] | null {
  const target = index + delta;
  if (index < 0 || index >= list.length || target < 0 || target >= list.length) return null;
  const next = [...list];
  const [item] = next.splice(index, 1);
  next.splice(target, 0, item);
  return next;
}

export function removeAtIndex<T>(list: readonly T[], index: number): T[] {
  return list.filter((_, i) => i !== index);
}

export function insertBlockAt(
  list: readonly DecoBlock[],
  type: BlockType,
  insertIndex: number,
): { ok: true; blocks: DecoBlock[]; index: number } | { ok: false; code: 'BLOCK_LIMIT'; message: string } {
  if (list.length >= MAX_BLOCKS) {
    return { ok: false, code: 'BLOCK_LIMIT', message: `单页最多 ${MAX_BLOCKS} 个区块，请先删除不需要的区块` };
  }
  const raw = Number.isFinite(insertIndex) ? Math.trunc(insertIndex) : list.length;
  const index = Math.max(0, Math.min(list.length, raw));
  const next = [...list];
  next.splice(index, 0, createDefaultBlock(type));
  return { ok: true, blocks: next, index };
}

export function insertBlockAtEnd(list: readonly DecoBlock[], type: BlockType): { ok: true; blocks: DecoBlock[]; index: number } | { ok: false; code: 'BLOCK_LIMIT'; message: string } {
  return insertBlockAt(list, type, list.length);
}

/** 拖拽排序：把 from 位置区块移动到 to 位置；越界或位置相同返回 null。 */
export function moveBlockTo(list: readonly DecoBlock[], from: number, to: number): DecoBlock[] | null {
  if (!Number.isInteger(from) || !Number.isInteger(to)) return null;
  if (from < 0 || from >= list.length || to < 0 || to >= list.length || from === to) return null;
  const next = [...list];
  const [item] = next.splice(from, 1);
  next.splice(to, 0, item);
  return next;
}

const SAFE_URL_PREFIXES = ['http://', 'https://', '/', '#'];

function isSafeAssetUrl(url: string): boolean {
  const t = url.trim().toLowerCase();
  if (!t || t.startsWith('//') || t.startsWith('javascript:') || t.startsWith('vbscript:') || t.startsWith('data:')) return false;
  return SAFE_URL_PREFIXES.some((p) => t.startsWith(p));
}

const RICH_ALLOWED_TAGS = new Set([
  'p', 'br', 'hr', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'strong', 'b', 'em', 'i', 'u', 's',
  'ul', 'ol', 'li', 'blockquote', 'a', 'img', 'span', 'div', 'pre',
]);

function stripTagBlocks(input: string, tag: string): string {
  const re = new RegExp(`<\\s*${tag}(?=[\\s>/])[^>]*>[\\s\\S]*?<\\s*/\\s*${tag}\\s*>`, 'gi');
  let out = input.replace(re, '');
  // 未闭合危险块兜底：移除开标签起剩余内容
  const openRe = new RegExp(`<\\s*${tag}(?=[\\s>])[^>]*>`, 'i');
  const m = openRe.exec(out);
  if (m) out = out.slice(0, m.index);
  return out;
}

/** 富文本客户端清洗（与后端 sanitize_html 同向白名单口径；用于实时预览与本地预检，入库服务端仍再清洗）。 */
export function sanitizeRichHtml(input: string): string {
  let s = String(input || '');
  for (const tag of ['script', 'style', 'iframe', 'object', 'embed', 'svg', 'math']) {
    s = stripTagBlocks(s, tag);
  }
  s = s.replace(/<!--[\s\S]*?-->/g, '');
  return s.replace(/<\/?[^>]+>/g, (rawTag) => {
    const m = /^<(\s*)(\/)?([a-zA-Z0-9]+)([\s\S]*?)(\/?)\s*>$/.exec(rawTag);
    if (!m) return '';
    const tag = m[3].toLowerCase();
    if (!RICH_ALLOWED_TAGS.has(tag)) return '';
    if (m[2]) return `</${tag}>`;
    const attrsRaw = m[4] || '';
    let attrs = '';
    const attrRe = /([a-zA-Z0-9-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/g;
    let am: RegExpExecArray | null;
    while ((am = attrRe.exec(attrsRaw))) {
      const name = am[1].toLowerCase();
      const val = am[2] ?? am[3] ?? '';
      if (name.startsWith('on')) continue;
      if (tag === 'a' && name === 'href' && (isSafeAssetUrl(val) || val.startsWith('pages/'))) {
        attrs += ` href="${val.replace(/"/g, '&quot;')}"`;
      } else if (tag === 'img' && name === 'src' && isSafeAssetUrl(val)) {
        attrs += ` src="${val.replace(/"/g, '&quot;')}"`;
      } else if (tag === 'img' && name === 'alt') {
        attrs += ` alt="${val.replace(/"/g, '&quot;')}"`;
      }
    }
    const selfClose = tag === 'br' || tag === 'hr' || tag === 'img';
    return `<${tag}${attrs}${selfClose ? '/' : ''}>`;
  });
}

export function plainTextFromHtml(html: string): string {
  return sanitizeRichHtml(html)
    .replace(/<[^>]+>/g, ' ')
    .replace(/&nbsp;/gi, ' ')
    .replace(/&lt;/gi, '<')
    .replace(/&gt;/gi, '>')
    .replace(/&quot;/gi, '"')
    .replace(/&amp;/gi, '&')
    .replace(/\s+/g, ' ')
    .trim();
}

// ---------------- 优惠券区块（TECH §31 券链路） ----------------

/** 客户端券查询缓存项：券卡字段 + missing（404 标记，用于发布前定位阻断）。 */
export interface CouponLookupCard extends DecoCouponCard {
  missing?: boolean;
}

export const COUPON_BLOCK_DESC = '引用营销券模板；停用或未联通时小程序端隐藏';
export const COUPON_BLOCK_CODES = ['COUPON_TEMPLATE_NOT_FOUND', 'COUPON_DISABLED'] as const;

export function isCouponBlockErrorCode(code: string | null | undefined): boolean {
  return Boolean(code) && (COUPON_BLOCK_CODES as readonly string[]).includes(String(code));
}

/** 由券模板接口字段转为预览/小程序同源券卡字段（金额分、时间原样 RFC3339）。 */
export function toCouponCard(item: {
  id?: number;
  template_id?: number;
  name?: string;
  type?: string;
  amount?: number;
  threshold?: number;
  valid_type?: string;
  valid_from?: string | null;
  valid_to?: string | null;
  valid_days?: number | null;
  status?: string;
  state?: string;
}): CouponLookupCard {
  return {
    template_id: Number(item.template_id ?? item.id ?? 0),
    name: String(item.name || ''),
    type: String(item.type || ''),
    amount: Number(item.amount || 0),
    threshold: Number(item.threshold || 0),
    valid_type: String(item.valid_type || ''),
    valid_from: item.valid_from ?? null,
    valid_to: item.valid_to ?? null,
    valid_days: item.valid_days ?? null,
    status: String(item.status || ''),
    state: String(item.state || ''),
  };
}

export function missingCouponCard(id: number): CouponLookupCard {
  return {
    template_id: id,
    name: '',
    type: '',
    amount: 0,
    threshold: 0,
    valid_type: '',
    valid_from: null,
    valid_to: null,
    valid_days: null,
    status: 'missing',
    state: 'missing',
    missing: true,
  };
}

/** 面额文案：与小程序领券中心一致（整数元省去 .00）。 */
export function couponAmountText(cents: number | null | undefined): string {
  return formatMoney(cents).replace(/\.00$/, '');
}

export function couponConditionText(threshold: number | null | undefined): string {
  const value = Number(threshold || 0);
  return value > 0 ? `满 ${formatMoney(value)} 可用` : '无门槛立减';
}

/** 有效期文案：fixed 取 valid_to（北京时间），relative 取领取后 N 天。 */
export function couponValidityLabel(card: { valid_type?: string; valid_from?: string | null; valid_to?: string | null; valid_days?: number | null }): string {
  if (card.valid_type === 'relative') return `领取后 ${card.valid_days ?? 0} 天内有效`;
  return `有效期至 ${formatBeijingDateTime(card.valid_to)}`;
}

export function couponStateLabel(state: string | null | undefined): string {
  switch (state) {
    case 'active':
      return '进行中';
    case 'upcoming':
      return '未开始';
    case 'ended':
      return '已结束';
    case 'disabled':
      return '已停用';
    case 'missing':
      return '不存在';
    default:
      return '启用';
  }
}

export function couponStateChipClass(state: string | null | undefined): string {
  switch (state) {
    case 'active':
      return 'chip-green';
    case 'upcoming':
    case 'ended':
      return 'chip-amber';
    case 'disabled':
    case 'missing':
      return 'chip-gray';
    default:
      return 'chip-blue';
  }
}

export interface CouponValidationIssue {
  code: string;
  message: string;
  location: string;
  blockIndex: number;
  couponTemplateId: number;
  stage: string;
  field: string;
}

/** 解析后端券校验阻断错误（404 COUPON_TEMPLATE_NOT_FOUND / 400 COUPON_DISABLED）中的区块与券定位。 */
export function extractCouponIssue(err: unknown): CouponValidationIssue | null {
  if (!(err instanceof ApiClientError)) return null;
  if (!isCouponBlockErrorCode(err.code)) return null;
  const details = (err.details || {}) as Record<string, unknown>;
  let blockIndex = Number(details.block_index);
  if (!Number.isInteger(blockIndex) || blockIndex < 0) {
    const m = /^blocks\[(\d+)\]/.exec(String(err.field || ''));
    blockIndex = m ? Number(m[1]) : -1;
  }
  const couponTemplateId = Number(details.coupon_template_id) || 0;
  const fallbackLocation = blockIndex >= 0 && couponTemplateId
    ? `第 ${blockIndex + 1} 个区块 · 优惠券 → #${couponTemplateId}`
    : '';
  const location = String(details.location || fallbackLocation);
  return {
    code: err.code,
    message: err.message || location,
    location,
    blockIndex,
    couponTemplateId,
    stage: String(details.stage || ''),
    field: String(err.field || ''),
  };
}

/** 客户端在发布前预检未开始/已结束券（与后端 warnings 同口径，不阻断）。 */
export function buildCouponWarnings(blocks: DecoBlock[], couponLookup?: Record<number, CouponLookupCard | undefined>): DecorationWarning[] {
  if (!couponLookup) return [];
  const out: DecorationWarning[] = [];
  blocks.forEach((b, idx) => {
    if (!b || b.type !== 'coupon') return;
    const ids: number[] = Array.isArray(b.props?.coupon_template_ids)
      ? b.props.coupon_template_ids.map((v: unknown) => Number(v)).filter((n: number) => Number.isInteger(n) && n > 0)
      : [];
    for (const id of ids) {
      const card = couponLookup[id];
      if (!card || card.missing) continue;
      if (card.status !== 'enabled') continue;
      if (card.state !== 'upcoming' && card.state !== 'ended') continue;
      const location = `第 ${idx + 1} 个区块 · 优惠券 → #${id}`;
      out.push({
        code: card.state === 'upcoming' ? 'COUPON_NOT_STARTED' : 'COUPON_ENDED',
        message: card.state === 'upcoming' ? `${location} 尚未开始（未到生效时间）` : `${location} 已结束（已过失效时间）`,
        block_index: idx,
        block_no: idx + 1,
        block_type: 'coupon',
        ...(b.key ? { block_key: String(b.key) } : {}),
        coupon_template_id: id,
        location,
      });
    }
  });
  return out;
}

export interface PublishCheckItem {
  key: string;
  /** 面向商户的完整描述；未通过时为「第 N 个区块 · 类型 · 具体对象 · 原因」。 */
  label: string;
  ok: boolean;
  detail: string;
  /** 兼容旧定位文案。 */
  location?: string;
  blockIndex?: number;
  blockNo?: number;
  blockType?: string;
  blockTypeLabel?: string;
  target?: string;
  reason?: string;
  field?: string;
  itemIndex?: number;
  couponTemplateId?: number;
  code?: string;
}

export function blockIssueLabel(blockIndex: number, blockType: string, target: string, reason: string): string {
  return `第 ${blockIndex + 1} 个区块 · ${blockTypeLabel(blockType)} · ${target} · ${reason}`;
}

export function buildPublishChecks(blocks: DecoBlock[], navCount?: number, couponLookup?: Record<number, CouponLookupCard | undefined>): PublishCheckItem[] {
  const checks: PublishCheckItem[] = [];
  const pushBlockCheck = (
    blockIndex: number,
    blockType: string,
    field: string,
    target: string,
    ok: boolean,
    reason: string,
    detail: string,
    extra: Partial<PublishCheckItem> = {},
  ): void => {
    const typeLabel = blockTypeLabel(blockType);
    const keyPrefix = blockType === 'coupon' && extra.couponTemplateId ? `coupon-${blockIndex}-${extra.couponTemplateId}` : `${blockType}-${blockIndex}-${field}`;
    checks.push({
      key: extra.key || keyPrefix,
      label: ok
        ? `第 ${blockIndex + 1} 个区块 · ${typeLabel} · ${target} · ${detail}`
        : blockIssueLabel(blockIndex, blockType, target, reason),
      ok,
      detail,
      location: `第 ${blockIndex + 1} 个区块 · ${typeLabel} → ${target}`,
      blockIndex,
      blockNo: blockIndex + 1,
      blockType,
      blockTypeLabel: typeLabel,
      target,
      reason: ok ? '' : reason,
      field,
      ...extra,
    });
  };

  checks.push({
    key: 'count',
    label: blocks.length <= MAX_BLOCKS ? `微页面区块数量 · 当前 ${blocks.length} 个` : `微页面区块数量 · 最多 ${MAX_BLOCKS} 个（当前 ${blocks.length} 个）`,
    ok: blocks.length <= MAX_BLOCKS,
    detail: `当前 ${blocks.length} 个区块`,
  });

  blocks.forEach((b, idx) => {
    if (!b) return;
    const p = b.props || {};
    const type = String(b.type || '');
    if (type === 'banner') {
      const imgs = Array.isArray(p.images) ? p.images : [];
      if (imgs.length === 0) {
        pushBlockCheck(idx, type, 'images', '图片', false, '至少上传 1 张图片', '未上传图片');
      } else if (imgs.length > MAX_BANNER_IMAGES) {
        pushBlockCheck(idx, type, 'images', '图片', false, `最多上传 ${MAX_BANNER_IMAGES} 张图片（当前 ${imgs.length} 张）`, `当前 ${imgs.length} 张`);
      } else {
        pushBlockCheck(idx, type, 'images', '图片', true, '', `已上传 ${imgs.length} 张`);
      }
      const interval = Number(p.interval_seconds ?? 4);
      if (!Number.isFinite(interval) || interval < 2 || interval > 8) {
        pushBlockCheck(idx, type, 'interval_seconds', '自动播放间隔', false, `需为 2–8 秒（当前 ${Number.isFinite(interval) ? interval : '未填写'}）`, `当前 ${Number.isFinite(interval) ? interval : '未填写'}`);
      } else {
        pushBlockCheck(idx, type, 'interval_seconds', '自动播放间隔', true, '', `${interval} 秒`);
      }
      const height = Number(p.height ?? 172);
      if (!Number.isFinite(height) || height < 80 || height > 600) {
        pushBlockCheck(idx, type, 'height', '轮播高度', false, `需在 80–600 像素之间（当前 ${Number.isFinite(height) ? height : '未填写'}）`, `当前 ${Number.isFinite(height) ? height : '未填写'}`);
      } else {
        pushBlockCheck(idx, type, 'height', '轮播高度', true, '', `${height} 像素`);
      }
    } else if (type === 'image') {
      const imgs = Array.isArray(p.images) ? p.images : [];
      if (imgs.length === 0) {
        pushBlockCheck(idx, type, 'images', '图片', false, '至少上传 1 张图片', '未上传图片');
      } else if (imgs.length > 10) {
        pushBlockCheck(idx, type, 'images', '图片', false, `最多上传 10 张图片（当前 ${imgs.length} 张）`, `当前 ${imgs.length} 张`);
      } else {
        pushBlockCheck(idx, type, 'images', '图片', true, '', `已上传 ${imgs.length} 张`);
      }
    } else if (type === 'goods') {
      const columns = Number(p.columns ?? 2);
      if (columns !== 2 && columns !== 3) {
        pushBlockCheck(idx, type, 'columns', '列数', false, '仅支持 2 列或 3 列', `当前 ${p.columns}`);
      } else {
        pushBlockCheck(idx, type, 'columns', '列数', true, '', `${columns} 列`);
      }
      if (p.mode === 'category') {
        const cid = Number(p.category_id);
        if (!Number.isFinite(cid) || cid <= 0) {
          pushBlockCheck(idx, type, 'category_id', '分类', false, '请选择要展示的分类', '未选择分类');
        } else {
          pushBlockCheck(idx, type, 'category_id', '分类', true, '', `分类 #${cid}`);
        }
      } else {
        const ids = Array.isArray(p.product_ids) ? p.product_ids : [];
        if (ids.length === 0) {
          pushBlockCheck(idx, type, 'product_ids', '商品', false, '至少选择 1 个商品', '未选择商品');
        } else if (ids.length > MAX_GOODS) {
          pushBlockCheck(idx, type, 'product_ids', '商品', false, `最多选择 ${MAX_GOODS} 个商品（当前 ${ids.length} 个）`, `当前 ${ids.length} 个`);
        } else {
          pushBlockCheck(idx, type, 'product_ids', '商品', true, '', `已选 ${ids.length} 个`);
        }
      }
    } else if (type === 'category') {
      const items = Array.isArray(p.items) ? p.items : [];
      if (items.length < MIN_CATEGORY_ITEMS) {
        pushBlockCheck(idx, type, 'items', '分类项', false, `至少选择 ${MIN_CATEGORY_ITEMS} 个分类（当前 ${items.length} 个）`, `当前 ${items.length} 个`);
      } else if (items.length > MAX_CATEGORY_ITEMS) {
        pushBlockCheck(idx, type, 'items', '分类项', false, `最多选择 ${MAX_CATEGORY_ITEMS} 个分类（当前 ${items.length} 个）`, `当前 ${items.length} 个`);
      } else {
        pushBlockCheck(idx, type, 'items', '分类项', true, '', `${items.length} 个`);
      }
      items.forEach((it: any, itemIndex: number) => {
        const name = String(it?.name || `第 ${itemIndex + 1} 个分类`);
        const target = `分类项「${name}」`;
        const hasIcon = Boolean(it?.icon_asset_id || it?.icon_url);
        if (!hasIcon) {
          pushBlockCheck(idx, type, `category-icon-${itemIndex}`, target, false, '缺少图标', '未配置图标', { itemIndex });
        } else {
          pushBlockCheck(idx, type, `category-icon-${itemIndex}`, target, true, '', '图标已配置', { itemIndex });
        }
        if (Array.from(String(it?.name || '')).length > 20) {
          pushBlockCheck(idx, type, `category-name-${itemIndex}`, target, false, '分类名称不能超过 20 字', `当前 ${Array.from(String(it?.name || '')).length} 字`, { itemIndex });
        }
      });
    } else if (type === 'notice') {
      const text = String(p.text || '');
      const charLen = Array.from(text).length;
      if (!text.trim()) {
        pushBlockCheck(idx, type, 'text', '公告文字', false, '公告内容不能为空', '未填写');
      } else if (charLen > 200) {
        pushBlockCheck(idx, type, 'text', '公告文字', false, `不能超过 200 字（当前 ${charLen} 字）`, `当前 ${charLen} 字`);
      } else {
        pushBlockCheck(idx, type, 'text', '公告文字', true, '', `${charLen} 字`);
      }
    } else if (type === 'coupon') {
      const ids: number[] = Array.isArray(p.coupon_template_ids)
        ? p.coupon_template_ids.map((v: unknown) => Number(v)).filter((n: number) => Number.isInteger(n) && n > 0)
        : [];
      if (ids.length > MAX_COUPONS) {
        pushBlockCheck(idx, type, 'coupon_template_ids', '优惠券', false, `最多选择 ${MAX_COUPONS} 张（当前 ${ids.length} 张）`, `当前 ${ids.length} 张`, { key: `coupon-limit-${idx}`, code: 'COUPON_LIMIT' });
      }
      if (!ids.length) {
        pushBlockCheck(idx, type, 'coupon_template_ids', '优惠券', true, '', '未选择券', { key: `coupon-${idx}` });
        return;
      }
      for (const id of ids) {
        const card = couponLookup?.[id];
        const cardName = card && !card.missing && card.name ? card.name : '';
        const target = cardName ? `券「${cardName}」#${id}` : `券 #${id}`;
        const location = `第 ${idx + 1} 个区块 · 优惠券 → #${id}`;
        if (!couponLookup || !card) {
          pushBlockCheck(idx, type, `coupon-${id}`, target, true, '', '券信息未加载，发布时由服务端校验', { key: `coupon-${idx}-${id}`, couponTemplateId: id, location });
          continue;
        }
        if (card.missing) {
          pushBlockCheck(idx, type, `coupon-${id}`, target, false, '不存在或已删除', '不存在或已删除', { key: `coupon-${idx}-${id}`, couponTemplateId: id, location, code: 'COUPON_TEMPLATE_NOT_FOUND' });
          continue;
        }
        if (card.status === 'disabled' || card.state === 'disabled') {
          pushBlockCheck(idx, type, `coupon-${id}`, target, false, '已停用', '已停用', { key: `coupon-${idx}-${id}`, couponTemplateId: id, location, code: 'COUPON_DISABLED' });
          continue;
        }
        if (card.state === 'upcoming' || card.state === 'ended') {
          pushBlockCheck(idx, type, `coupon-${id}`, target, true, '', card.state === 'upcoming' ? '未开始（不阻断，发布后提示）' : '已结束（不阻断，发布后提示）', { key: `coupon-${idx}-${id}`, couponTemplateId: id, location, code: card.state === 'upcoming' ? 'COUPON_NOT_STARTED' : 'COUPON_ENDED' });
          continue;
        }
        pushBlockCheck(idx, type, `coupon-${id}`, target, true, '', '引用有效', { key: `coupon-${idx}-${id}`, couponTemplateId: id, location });
      }
    }
  });

  const linkIssues = findInvalidBlockLinks(blocks);
  linkIssues.forEach((issue, i) => {
    const typeLabel = blockTypeLabel(issue.blockType);
    checks.push({
      key: `link-${issue.blockIndex}-${i}`,
      label: blockIssueLabel(issue.blockIndex, issue.blockType, '点击跳转', issue.reason),
      ok: false,
      detail: issue.reason,
      location: `第 ${issue.blockIndex + 1} 个区块 · ${typeLabel} → 点击跳转`,
      blockIndex: issue.blockIndex,
      blockNo: issue.blockIndex + 1,
      blockType: issue.blockType,
      blockTypeLabel: typeLabel,
      target: '点击跳转',
      reason: issue.reason,
      field: 'link',
      code: 'LINK_INVALID',
    });
  });

  if (navCount !== undefined) {
    checks.push({
      key: 'nav',
      label: navCount >= MIN_NAV_ITEMS && navCount <= MAX_NAV_ITEMS ? `底部导航 · ${navCount} 个页签` : `底部导航 · 需为 ${MIN_NAV_ITEMS}–${MAX_NAV_ITEMS} 个页签（当前 ${navCount} 个）`,
      ok: navCount >= MIN_NAV_ITEMS && navCount <= MAX_NAV_ITEMS,
      detail: `${navCount} 个页签`,
      target: '底部导航',
      reason: navCount >= MIN_NAV_ITEMS && navCount <= MAX_NAV_ITEMS ? '' : `需为 ${MIN_NAV_ITEMS}–${MAX_NAV_ITEMS} 个页签（当前 ${navCount} 个）`,
      code: 'NAV_COUNT_INVALID',
    });
  }
  return checks;
}

export const NAV_TARGET_LABELS: Record<string, string> = {
  page: '微页面',
  product: '商品',
  category: '分类',
  product_list: '商品列表',
  coupon: '优惠券',
  community: '社区',
  mine: '我的',
  cart: '购物车',
};

/** 跳转类型集合按能力配置：基础类型 + 各入口按能力开启（底导不开启 coupon）。 */
export const BASE_LINK_TYPES = ['page', 'product', 'category', 'product_list'] as const;

/** 底部导航后端运行时白名单支持的跳转类型（不含 coupon）。 */
export const NAV_LINK_TYPES = ['page', 'product', 'category', 'product_list', 'community', 'mine', 'cart'] as const;

export interface LinkPickerCapabilities {
  coupon?: boolean;
  community?: boolean;
  mine?: boolean;
  cart?: boolean;
}

export function linkTypesForCapabilities(capabilities: LinkPickerCapabilities = {}): string[] {
  const types: string[] = [...BASE_LINK_TYPES];
  if (capabilities.coupon) types.push('coupon');
  if (capabilities.community) types.push('community');
  if (capabilities.mine) types.push('mine');
  if (capabilities.cart) types.push('cart');
  return types;
}

/** 需要具体目标 ID 的跳转类型；其余类型为站内固定入口（target_id 为 null）。 */
export const LINK_TYPES_REQUIRING_TARGET = ['page', 'product', 'category', 'coupon'] as const;

export function linkRequiresTarget(type: string): boolean {
  return (LINK_TYPES_REQUIRING_TARGET as readonly string[]).includes(String(type || ''));
}

export function normalizeBlockLink(type: string, targetId?: number | null): DecorationLink | null {
  if (!type) return null;
  if (!linkRequiresTarget(type)) return { type: type as DecorationLink['type'], target_id: null };
  const id = Number(targetId);
  if (!Number.isFinite(id) || id <= 0) return null;
  return { type: type as DecorationLink['type'], target_id: id };
}

export function describeLink(link: unknown): string {
  if (!link || typeof link !== 'object') return '不跳转';
  const l = link as Record<string, any>;
  if (l.type === 'path') return `路径 ${l.path || ''}`;
  const label = NAV_TARGET_LABELS[String(l.type)] || String(l.type || '未知');
  const id = Number(l.target_id);
  return Number.isFinite(id) && id > 0 ? `${label} #${id}` : label;
}

export interface BlockLinkIssue {
  blockIndex: number;
  blockType: string;
  type: string;
  reason: string;
  message: string;
}

/** 校验区块跳转：类型非空时必须选择有效目标（page / product / category / coupon）。 */
export function findInvalidBlockLinks(blocks: DecoBlock[]): BlockLinkIssue[] {
  const issues: BlockLinkIssue[] = [];
  (blocks || []).forEach((b, idx) => {
    const link = b?.props?.link;
    if (!link || typeof link !== 'object') return;
    const type = String((link as Record<string, any>).type || '').trim();
    if (!type) return;
    const blockType = String(b?.type || '');
    const typeLabel = NAV_TARGET_LABELS[type];
    if (!typeLabel) {
      const reason = '跳转类型无效，请重新选择跳转目标';
      issues.push({
        blockIndex: idx,
        blockType,
        type,
        reason,
        message: blockIssueLabel(idx, blockType, '点击跳转', reason),
      });
      return;
    }
    if (linkRequiresTarget(type)) {
      const id = Number((link as Record<string, any>).target_id);
      if (!Number.isFinite(id) || id <= 0) {
        const reason = `选择「${typeLabel}」后还需选择具体目标`;
        issues.push({
          blockIndex: idx,
          blockType,
          type,
          reason,
          message: blockIssueLabel(idx, blockType, '点击跳转', reason),
        });
      }
    }
  });
  return issues;
}

export function validateBlockLinks(blocks: DecoBlock[]): { ok: true } | { ok: false; blockIndex: number; message: string } {
  const issues = findInvalidBlockLinks(blocks);
  if (!issues.length) return { ok: true };
  return { ok: false, blockIndex: issues[0].blockIndex, message: issues[0].message };
}

/** 预览来源：列表入口 from=pages，编辑器入口 from=editor。 */
export type PreviewSource = 'pages' | 'editor';

export interface PreviewUrlOptions {
  from?: PreviewSource;
  /** 编辑器入口携带当前选中区块（内部 0 基，仅用于返回编辑器时恢复定位）。 */
  block?: number;
}

/** 预览页新标签页地址（hash 路由，保留当前站点前缀）。 */
export function buildPreviewUrl(pageId: number, options: PreviewUrlOptions = {}): string {
  const base = typeof window !== 'undefined' ? `${window.location.pathname}${window.location.search}` : '/';
  const parts = [`id=${pageId}`];
  if (options.from) parts.push(`from=${options.from}`);
  if (options.from === 'editor' && Number.isInteger(options.block) && (options.block as number) >= 0) parts.push(`block=${options.block}`);
  return `${base}#dec-preview?${parts.join('&')}`;
}

/** 预览页返回按钮：按来源显示「返回列表」/「返回编辑」并给出目标路由。 */
export function previewBackTarget(source: unknown, pageId: number, block?: unknown): { label: '返回列表' | '返回编辑'; path: string; query: Record<string, string | number> } {
  if (String(source ?? '') === 'pages') return { label: '返回列表', path: '/admin/decoration', query: {} };
  const query: Record<string, string | number> = { id: pageId };
  const b = Number(block);
  if (Number.isInteger(b) && b >= 0) query.block = b;
  return { label: '返回编辑', path: '/admin/decoration/edit', query };
}

/** 预览徽标：未发布简化为「未发布」，与线上一致时保留后端徽标。 */
export function resolvePreviewBadge(badge: unknown, unpublished: boolean): string {
  if (unpublished) return '未发布';
  const text = String(badge ?? '').trim();
  return text ? `${text} · 与线上一致` : '与线上一致';
}

/** 版本历史当前线上文案：版本号为空或 0 显示「尚未发布」，否则「当前线上 vN」。 */
export function currentVersionLabel(versionNo: unknown): string {
  const n = Number(versionNo);
  if (!Number.isFinite(n) || n <= 0) return '尚未发布';
  return `当前线上 v${n}`;
}

/** 图片区块选图配置：单图单选 1 张，双列多选最多 10 张。 */
export function imagePickerConfig(layout: unknown): { mode: 'single' | 'multiple'; limit: number; title: string } {
  if (layout === 'double') return { mode: 'multiple', limit: 10, title: '选择图片（双列，最多 10 张）' };
  return { mode: 'single', limit: 1, title: '选择图片（单图）' };
}

/** 图片区块切换排版时收敛张数：单图只保留首张，双列原样保留。 */
export function trimImagesForLayout<T>(images: readonly T[], layout: unknown): T[] {
  const list = Array.isArray(images) ? [...images] : [];
  return layout === 'double' ? list : list.slice(0, 1);
}

/** 画布定位：把目标区块滚动到画布可视区域中部（顶部不越界）。 */
export function canvasScrollTopForBlock(containerHeight: number, blockTop: number, blockHeight: number): number {
  const centered = blockTop - containerHeight / 2 + blockHeight / 2;
  return Math.max(0, Number.isFinite(centered) ? centered : 0);
}

/** 预览页「定位」跳转编辑器的查询参数。 */
export function buildLocateQuery(blockIndex: number, couponTemplateId?: number, field?: string): Record<string, string | number> {
  const query: Record<string, string | number> = { block: blockIndex };
  if (couponTemplateId && couponTemplateId > 0) query.coupon = couponTemplateId;
  if (field) query.field = field;
  return query;
}

/** 发布确认按钮是否可用：存在未通过项或缺少权限/正在提交时禁用。 */
export function canConfirmPublish(opts: { confirming: boolean; canPublish: boolean; failedCount: number }): boolean {
  return !opts.confirming && opts.canPublish && opts.failedCount === 0;
}

export function navItemLink(item: Record<string, any>): { type: string; target_id?: number | null } {
  const link = item?.link && typeof item.link === 'object' ? item.link : {};
  const type = link.type || item.link_type || item.target_type || '';
  const rawId = link.target_id ?? item.target_id;
  const target_id = rawId === undefined || rawId === null || rawId === '' ? null : Number(rawId);
  return { type, target_id };
}

export function navTextLength(text: unknown): number {
  return Array.from(String(text ?? '')).length;
}

/** 底部导航文字即时校验：返回空串表示通过，否则返回可直接展示的商户提示。 */
export function validateNavTextInput(text: unknown): string {
  const len = navTextLength(text);
  if (len > MAX_NAV_TEXT) return `最多 ${MAX_NAV_TEXT} 个字（当前 ${len} 字），请删减`;
  return '';
}

export function validateNavClient(items: Record<string, any>[], stage: 'draft' | 'publish'): { ok: boolean; code?: string; message?: string } {
  if (!Array.isArray(items) || items.length < MIN_NAV_ITEMS || items.length > MAX_NAV_ITEMS) {
    return {
      ok: false,
      code: 'NAV_COUNT_INVALID',
      message: `底部导航需为 ${MIN_NAV_ITEMS}–${MAX_NAV_ITEMS} 个 tab（当前 ${items?.length ?? 0} 个）`,
    };
  }
  for (let i = 0; i < items.length; i++) {
    const it = items[i] || {};
    if (!String(it.text || '').trim()) return { ok: false, code: 'VALIDATION_ERROR', message: `第 ${i + 1} 个导航文字必填` };
    if (navTextLength(it.text) > MAX_NAV_TEXT) {
      return {
        ok: false,
        code: 'NAV_TEXT_TOO_LONG',
        message: `第 ${i + 1} 个导航文字最多 ${MAX_NAV_TEXT} 个字（当前 ${navTextLength(it.text)} 字），请删减后再保存`,
      };
    }
    if (stage === 'publish' && !it.icon_asset_id && !it.icon_url) {
      return { ok: false, code: 'ICON_REQUIRED', message: `第 ${i + 1} 个导航「${it.text}」未选择图标（发布必填）` };
    }
    const link = navItemLink(it);
    if (!(NAV_LINK_TYPES as readonly string[]).includes(link.type)) {
      return { ok: false, code: 'LINK_INVALID', message: `第 ${i + 1} 个导航跳转类型无效` };
    }
    if (linkRequiresTarget(link.type) && !(Number(link.target_id) > 0)) {
      return { ok: false, code: 'LINK_INVALID', message: `第 ${i + 1} 个导航「${it.text}」请选择具体跳转目标` };
    }
  }
  return { ok: true };
}

export function isValidHex6(raw: string): boolean {
  return /^#[0-9a-fA-F]{6}$/.test(String(raw || '').trim());
}

function hexToRgb(hex: string): [number, number, number] {
  const h = hex.replace('#', '');
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
}

function rgbToHex(r: number, g: number, b: number): string {
  const clamp = (v: number) => Math.max(0, Math.min(255, Math.round(v)));
  return `#${[clamp(r), clamp(g), clamp(b)].map((v) => v.toString(16).toUpperCase().padStart(2, '0')).join('')}`;
}

export function deriveThemeColors(primary: string): { light: string; dark: string } {
  if (!isValidHex6(primary)) return { light: '#0D85FF', dark: '#005DBA' };
  const [r, g, b] = hexToRgb(primary).map((v) => v / 255);
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  let h = 0;
  let s = 0;
  if (Math.abs(max - min) > 1e-9) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    if (max === r) h = (g - b) / d + (g < b ? 6 : 0);
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
    h /= 6;
  }
  const toRgb = (lightness: number): string => {
    if (s < 1e-9) return rgbToHex(lightness * 255, lightness * 255, lightness * 255);
    const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
    // use clamped lightness for q as backend does lightness clamp before computing p/q
    const lAdj = Math.max(0, Math.min(1, lightness));
    const qAdj = lAdj < 0.5 ? lAdj * (1 + s) : lAdj + s - lAdj * s;
    const p = 2 * lAdj - qAdj;
    void q;
    const hue = (t: number) => {
      if (t < 0) t += 1;
      if (t > 1) t -= 1;
      if (t < 1 / 6) return p + (qAdj - p) * 6 * t;
      if (t < 1 / 2) return qAdj;
      if (t < 2 / 3) return p + (qAdj - p) * (2 / 3 - t) * 6;
      return p;
    };
    return rgbToHex(hue(h + 1 / 3) * 255, hue(h) * 255, hue(h - 1 / 3) * 255);
  };
  return { light: toRgb(Math.min(1, l + 0.08)), dark: toRgb(Math.max(0, l - 0.08)) };
}

function linearChannel(c: number): number {
  const v = c / 255;
  return v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
}

export function contrastRatioWithWhite(hex: string): number {
  if (!isValidHex6(hex)) return 1;
  const [r, g, b] = hexToRgb(hex);
  const lum = 0.2126 * linearChannel(r) + 0.7152 * linearChannel(g) + 0.0722 * linearChannel(b);
  return 1.05 / (lum + 0.05);
}

export const THEME_PRESETS = [
  { name: '经典蓝', color: '#0071E3' },
  { name: '中国红', color: '#C8102E' },
  { name: '森林绿', color: '#1A7F45' },
  { name: '星云紫', color: '#6E3FF3' },
  { name: '曜石黑', color: '#1D1D1F' },
  { name: '暖橙', color: '#D96B00' },
  { name: '青碧', color: '#0F8B8D' },
  { name: '玫瑰粉', color: '#D6336C' },
];

export function validateShopClient(form: { name: string; intro: string; service_phone: string; business_hours: string }): { field: string; message: string } | null {
  const name = form.name.trim();
  if (!name) return { field: 'name', message: '店铺名称必填' };
  if (Array.from(name).length > 20) return { field: 'name', message: '店铺名称不能超过 20 字' };
  if (Array.from(form.intro.trim()).length > 100) return { field: 'intro', message: '店铺简介不能超过 100 字' };
  const phone = form.service_phone.trim();
  const digits = phone.replace(/\D/g, '').length;
  if (!phone || Array.from(phone).length > 20 || !/^[0-9+\-() ]+$/.test(phone) || digits < 5 || digits > 20) {
    return { field: 'service_phone', message: '客服电话需为 5–20 位数字，可带区号与连字符' };
  }
  const normalized = form.business_hours.trim().replace(/[–—~－]/g, '-');
  const parts = normalized.split('-').map((s) => s.trim()).filter(Boolean);
  if (parts.length !== 2) return { field: 'business_hours', message: '营业时间格式应为 24 小时制起止时间，如 09:00-22:00' };
  const parse = (s: string) => /^([01]\d|2[0-3]):[0-5]\d$/.test(s) ? Number(s.slice(0, 2)) * 60 + Number(s.slice(3, 5)) : null;
  const start = parse(parts[0]);
  const end = parse(parts[1]);
  if (start === null || end === null) return { field: 'business_hours', message: '营业时间格式应为 HH:MM（如 09:00-22:00）' };
  if (end <= start) return { field: 'business_hours', message: '营业时间结束时间需晚于开始时间' };
  return null;
}

export function nextTermsVersionLabel(versions: TermsVersionView[], docType: string): string {
  let max = 0;
  for (const v of versions) {
    if (v.doc_type !== docType) continue;
    const n = Number(String(v.version_no || '').replace(/^[vV]/, ''));
    if (Number.isFinite(n) && n > max) max = n;
  }
  return `v${max + 1}`;
}

export function makeIdempotencyKey(prefix = 'dec06'): string {
  try {
    if (typeof crypto !== 'undefined' && crypto.randomUUID) return `${prefix}_${crypto.randomUUID().replace(/-/g, '').slice(0, 28)}`;
  } catch { /* fallback */ }
  return `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 14)}`.slice(0, 60);
}

export const DECO_ERROR_EXPLAIN: Record<string, string> = {
  FORBIDDEN: '没有权限执行该操作，请联系管理员检查账号权限',
  PAGE_LIMIT: '微页面数量已达上限 20 个（含内置首页），请先删除不需要的微页面',
  BLOCK_LIMIT: '单页区块数量已达上限 20 个，请先删除不需要的区块',
  BLOCK_TYPE_INVALID: '该区块类型暂不支持',
  BANNER_LIMIT: '轮播图片最多上传 10 张',
  BANNER_IMAGES_REQUIRED: '轮播区块至少需要 1 张图片',
  IMAGE_LIMIT: '图片区块最多上传 10 张图',
  IMAGE_REQUIRED: '图片区块至少需要 1 张图片',
  GOODS_LIMIT: '商品区块最多选择 30 个商品',
  GOODS_EMPTY: '商品区块至少需要 1 个上架商品',
  CATEGORY_LIMIT: '分类导航需为 2–10 个分类',
  COUPON_LIMIT: '优惠券区块最多选择 6 张券',
  COUPON_TEMPLATE_NOT_FOUND: '引用的优惠券不存在或已删除',
  COUPON_DISABLED: '引用的优惠券已停用',
  NOTICE_EMPTY: '公告内容不能为空',
  LINK_INVALID: '跳转目标不可用，请选择站内已发布的对象',
  NAV_COUNT_INVALID: '底部导航需为 2–5 个页签',
  ICON_REQUIRED: '每个导航项选择图标后才能发布',
  COLOR_INVALID: '主色需为 6 位颜色值（如 #0071E3），原主色未变更',
  TERMS_EMPTY: '条款内容不能为空，未生成新版本',
  TERMS_VERSION_INVALID: '条款版本号无效或不是当前最新版本，请刷新后重试',
  TERMS_VERSION_EXISTS: '该条款版本号已存在，请使用下一个版本号',
  TERMS_NOT_PUBLISHED: '该文档尚未发布当前版本',
  TERMS_NOT_ACCEPTED: '请先阅读并同意当前版本的用户协议与隐私政策',
  HOME_PAGE_PROTECTED: '首页为系统内置微页面，不可删除或下线',
  VERSION_IS_CURRENT: '目标版本已是当前线上版本，无需重复回滚',
  VERSION_NOT_FOUND: '目标版本不存在或已超过保留期限被清理，线上内容未变',
  PUBLISH_CONFLICT: '其他操作已先完成发布或修改了版本状态，请刷新最新草稿后重试',
  PAGE_NOT_FOUND: '微页面不存在或已删除',
  PAGE_NOT_PUBLISHED: '微页面尚未发布或已下线，小程序暂不可访问',
  ASSET_NOT_FOUND: '引用的图片素材不存在或已移除，请重新选图',
  ASSET_DELETED: '引用的图片素材已被删除，请重新选图后再保存',
  ASSET_IN_USE: '素材正被装修微页面、导航或店铺 Logo 使用，请先替换或解除引用',
  PRODUCT_NOT_FOUND: '引用的商品不存在或已删除',
  CATEGORY_NOT_FOUND: '引用的分类不存在或已删除',
  VALIDATION_ERROR: '部分内容未通过校验，请检查标红字段',
};

/** 去掉错误文本中的错误码/字段名等技术细节，只保留商户能看懂的说明。 */
export function merchantFriendlyMessage(raw: unknown): string {
  return String(raw ?? '')
    .replace(/[（(][^）)]*(?:DEC-[A-Z]+-\d+|[A-Z][A-Z0-9]*_[A-Z0-9_]+)[^）)]*[）)]/g, '')
    .replace(/\b(?:HTTP\s*)?[45]\d{2}\s+[A-Z][A-Z0-9_]*\b/g, '')
    .replace(/\bDEC-[A-Z]+-\d+\b/g, '')
    .replace(/\b[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+\b/g, '')
    .replace(/0[1-9]\s*(素材|分类|商品|优惠券|订单|营销|装修|店铺|导航|条款)/g, '$1')
    .replace(/\s{2,}/g, ' ')
    .trim();
}

export interface DecoErrorView {
  status: number;
  code: string;
  message: string;
  banner: string;
  /** 次级展示的技术信息（错误码 / 字段 / HTTP 状态）。 */
  codeText: string;
  isForbidden: boolean;
  isConflict: boolean;
  isNotFound: boolean;
  isNetwork: boolean;
}

export function describeDecorationError(err: unknown, fallback = '操作失败，请稍后重试'): DecoErrorView {
  if (err instanceof ApiClientError) {
    const couponBlock = isCouponBlockErrorCode(err.code);
    // 券阻断错误 message 已含「第 N 个区块 · 优惠券 → #ID」定位，优先保留；同时清理可能混入的错误码
    const explain = couponBlock
      ? (merchantFriendlyMessage(err.message) || DECO_ERROR_EXPLAIN[err.code] || fallback)
      : (DECO_ERROR_EXPLAIN[err.code] || merchantFriendlyMessage(err.message) || fallback);
    const baseMsg = explain || err.message || fallback;
    const codeParts = [err.code];
    if (!couponBlock && err.field) codeParts.push(err.field);
    if (err.status > 0) codeParts.push(`HTTP ${err.status}`);
    return {
      status: err.status,
      code: err.code,
      message: baseMsg,
      banner: baseMsg,
      codeText: codeParts.filter(Boolean).join(' · '),
      isForbidden: err.status === 403 || err.code === 'FORBIDDEN',
      isConflict: err.status === 409,
      isNotFound: err.status === 404,
      isNetwork: err.status === 0 || err.code === 'NETWORK_ERROR',
    };
  }
  const msg = merchantFriendlyMessage(err instanceof Error ? err.message : '') || fallback;
  return {
    status: 0,
    code: 'UNKNOWN_ERROR',
    message: msg,
    banner: msg,
    codeText: 'UNKNOWN_ERROR',
    isForbidden: false,
    isConflict: false,
    isNotFound: false,
    isNetwork: true,
  };
}

/** 解析可配置的小程序预览地址；空值、非法协议或 localhost 均视为未配置。 */
export function resolveMiniProgramPreviewUrl(raw?: string | null): string {
  const value = String(raw ?? '').trim();
  if (!value || !/^https?:\/\//i.test(value)) return '';
  try {
    const parsed = new URL(value);
    if (/^(localhost|127\.0\.0\.1|\[::1\]|::1)$/i.test(parsed.hostname)) return '';
    return value;
  } catch {
    return '';
  }
}

export function miniProgramPreviewUrl(): string {
  try {
    const env = (import.meta as unknown as { env?: Record<string, unknown> }).env || {};
    return resolveMiniProgramPreviewUrl(String(env.VITE_MP_PREVIEW_URL || ''));
  } catch {
    return '';
  }
}

/** QA 探测页需显式开关（环境变量或 ?qa=1）才可见，不进入商户正常导航。 */
export function isDecorationQaStatesEnabled(query: Record<string, unknown> = {}): boolean {
  if (String(query.qa ?? '') === '1') return true;
  try {
    const env = (import.meta as unknown as { env?: Record<string, unknown> }).env || {};
    return String(env.VITE_SHOW_DECORATION_STATES || '') === '1';
  } catch {
    return false;
  }
}

export function pageStatusLabel(status: string): string {
  return status === 'published' ? '已发布' : status === 'offline' ? '已下线' : '草稿';
}

export function pageStatusChipClass(status: string): string {
  return status === 'published' ? 'chip-green' : status === 'offline' ? 'chip-gray' : 'chip-amber';
}

export interface PreviewTabItemView {
  key: string;
  text: string;
  iconUrl: string;
  iconName: string;
  navType: string;
  navTarget: string | number | '';
  active: boolean;
}

const PREVIEW_DEFAULT_TABS: Array<Record<string, any>> = [
  { text: '首页', link: { type: 'page', target_id: null } },
  { text: '分类', link: { type: 'category', target_id: null } },
  { text: '购物车', link: { type: 'cart', target_id: null } },
  { text: '我的', link: { type: 'mine', target_id: null } },
];

const PREVIEW_ICON_NAMES: Record<string, string> = {
  page: 'home',
  category: 'grid',
  cart: 'bag',
  mine: 'user',
  product: 'bag',
  product_list: 'bag',
  community: 'tag',
};

/** 后台 375 画布底栏视图模型：与小程序 buildSharedTabBar 同一数据源口径与默认四项回退。 */
export function buildPreviewTabItems(
  nav: { items?: Record<string, any>[]; fallback?: boolean } | null | undefined,
  pageId?: number | null,
  isHome = true,
): PreviewTabItemView[] {
  const published = Array.isArray(nav?.items) && nav.fallback !== true && nav.items.length >= 2 ? nav.items : null;
  const source = published || PREVIEW_DEFAULT_TABS;
  let assigned = false;
  return source.map((it, idx) => {
    const link = it?.link && typeof it.link === 'object' ? it.link : {};
    const navType = String(link.type || it.link_type || '');
    const navTarget = link.target_id === undefined || link.target_id === null ? '' : link.target_id;
    const hasTarget = navTarget !== '' && navTarget !== null && navTarget !== undefined;
    const hasPageId = pageId !== undefined && pageId !== null && Number(pageId) > 0;
    const isActive = navType === 'page' && (hasPageId
      ? (hasTarget ? Number(navTarget) === Number(pageId) : isHome)
      : !hasTarget);
    const active = !assigned && isActive;
    if (active) assigned = true;
    return {
      key: `nav_${idx}_${navType}`,
      text: String(it.text || '').slice(0, 6),
      iconUrl: it.icon_url ? String(it.icon_url) : '',
      iconName: PREVIEW_ICON_NAMES[navType] || 'grid',
      navType,
      navTarget,
      active,
    };
  });
}
