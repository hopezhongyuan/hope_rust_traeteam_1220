import { afterEach, describe, expect, it, vi } from 'vitest';
import { fetchPublicBrand } from '../../api/brand';
import type { CategoryAdminItem, ProductAdminListItem } from '../../api/types';
import {
  LOGIN_BRAND_FALLBACK_LOGO,
  LOGIN_BRAND_FALLBACK_NAME,
  LOGIN_CARD_SUBTITLE,
  resolveLoginBrand,
} from '../loginBrand';
import {
  LOGIN_EXPIRED_NOTICE,
  LOGIN_INVALID_NOTICE,
  LOGIN_UNAUTHORIZED_NOTICE,
  SESSION_EXPIRED_TOAST,
  SESSION_INVALID_TOAST,
  classifyUnauthorized,
  loginExpiredNotice,
} from '../sessionExpiry';
import {
  DRAFT_TTL_MS,
  buildDraftKey,
  clearOtherUsersDrafts,
  clearSessionDraft,
  formatDraftSavedTime,
  loadSessionDraft,
  saveSessionDraft,
  stripSensitiveFields,
} from '../sessionDraft';
import { formatBeijingMinute } from '../format';
import { CATEGORY_ROW_HEIGHT_PX, CATEGORY_TABLE_COLUMNS, categoryRowView } from '../categoryView';
import {
  PRODUCT_TABLE_COLUMNS,
  PRODUCT_TABLE_FREEZE_FIRST_COL_WIDTH,
  PRODUCT_TABLE_MIN_WIDTH,
  productTableTotalWidth,
} from '../productList';
import {
  EXCHANGE_TYPE_LOCK_NOTE,
  EXCHANGE_TYPE_OPTIONS,
  applyExchangeTypeSwitch,
  buildExchangePayload,
  exchangeGoodsBindingChip,
  exchangeGoodsStockHint,
  exchangeGoodsStockValue,
  exchangeHasContent,
  exchangeRecordCouponName,
  exchangeRecordStockSource,
  exchangeStockMode,
  exchangeSwitchConfirmBody,
  exchangeSwitchHint,
  exchangeTypeLabel,
  isCouponExchangeRecord,
  validateExchangeForm,
  type ExchangeFormState,
} from '../exchangeGoods';
import {
  AD_PRODUCT_UNAVAILABLE_NAME,
  AD_PRODUCT_UNAVAILABLE_TIP,
  adJumpListText,
  adProductPreviewFromOption,
  adProductPreviewFromTarget,
  adProductTechDetails,
  validateAdJumpTarget,
} from '../ads';
import {
  SELECTOR_MAX_IDS_BATCH,
  buildCategoryGroups,
  buildInitialSelection,
  buildSelectorQuery,
  categoryTotalCount,
  fallbackPageWhenEmpty,
  idsBatchQuery,
  mergeResolvedItems,
  normalizeSelectedIds,
  orderedSelectionItems,
  placeholderOption,
  removeSelection,
  resolveSelectorStatus,
  selectorPageButtons,
  toggleSelection,
  totalPagesOf,
  type ProductSelectorOption,
} from '../productSelector';
import { validateJumpTarget } from '../marketing';
import { rulesForRoute } from '../pageRules';

const rawFiles = import.meta.glob(['../../views/*.vue', '../../components/**/*.vue', '../../stores/*.ts', '../../api/*.ts', '../../App.vue', '../../../index.html'], {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function src(fragment: string): string {
  const hit = Object.entries(rawFiles).find(([path]) => path.endsWith(fragment));
  if (!hit) throw new Error(`missing source: ${fragment}`);
  return hit[1];
}

class MemoryStorage implements Storage {
  private map = new Map<string, string>();
  get length(): number { return this.map.size; }
  clear(): void { this.map.clear(); }
  getItem(key: string): string | null { return this.map.has(key) ? this.map.get(key)! : null; }
  key(index: number): string | null { return [...this.map.keys()][index] ?? null; }
  removeItem(key: string): void { this.map.delete(key); }
  setItem(key: string, value: string): void { this.map.set(key, String(value)); }
}

function cat(partial: Partial<CategoryAdminItem> & Pick<CategoryAdminItem, 'id' | 'name' | 'level'>): CategoryAdminItem {
  return {
    parent_id: 0,
    image_url: null,
    image_placeholder: false,
    sort: 0,
    status: 1,
    product_count: 0,
    created_at: '2026-01-01T00:00:00+08:00',
    updated_at: '2026-12-31T16:30:45+00:00',
    ...partial,
  } as CategoryAdminItem;
}

function productItem(partial: Partial<ProductAdminListItem> & Pick<ProductAdminListItem, 'id' | 'name'>): ProductAdminListItem {
  return {
    spu_code: `SPU-${partial.id}`,
    main_image_url: null,
    category_id: 11,
    price_min_cents: 1000,
    price_max_cents: 2000,
    price_display: null,
    sku_count: 2,
    spec_summary: '2 个规格：S / M',
    stock_total: 10,
    purchase_limit: 0,
    status: 'on_sale',
    scheduled_action: null,
    scheduled_at: null,
    schedule_failed: false,
    created_at: '2026-01-01T00:00:00+08:00',
    updated_at: '2026-01-01T00:00:00+08:00',
    ...partial,
  } as ProductAdminListItem;
}

function option(id: number, name = `商品${id}`): ProductSelectorOption {
  return {
    id,
    name,
    main_image_url: null,
    price_min_cents: 1000,
    price_max_cents: 1000,
    spec_summary: '默认规格',
    status: 'on_sale',
    category_id: 11,
    spu_code: `SPU-${id}`,
  };
}

function baseExchangeState(): ExchangeFormState {
  return {
    type: 'goods',
    name: '',
    points: '120',
    status: 'enabled',
    product: option(9, '草莓礼盒'),
    skuId: '91',
    couponTemplateId: '',
  };
}

describe('UX8-1 登录页品牌读取与回退', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('公开品牌接口匿名调用且不携带 Authorization，失败与非 2xx 返回 null', async () => {
    const fetchMock = vi.fn(async () => new Response(JSON.stringify({ configured: true, name: '希望严选', logo_url: 'https://cdn/logo.png' }), { status: 200 }));
    vi.stubGlobal('fetch', fetchMock);
    expect(await fetchPublicBrand()).toEqual({ configured: true, name: '希望严选', logoUrl: 'https://cdn/logo.png' });
    expect(fetchMock).toHaveBeenCalledWith('/api/brand', expect.objectContaining({ method: 'GET' }));
    const init = (fetchMock.mock.calls[0] as unknown as [string, RequestInit])[1];
    const headers = init.headers as Record<string, string>;
    expect(headers.Authorization).toBeUndefined();
    expect(headers.authorization).toBeUndefined();

    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 503 })));
    expect(await fetchPublicBrand()).toBeNull();
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('offline'); }));
    expect(await fetchPublicBrand()).toBeNull();
  });

  it('未配置、名称为空或 Logo 加载失败均回退默认标记与 HOPE 商城，并保留已配置店名', () => {
    expect(resolveLoginBrand(null)).toEqual({
      name: LOGIN_BRAND_FALLBACK_NAME,
      logoUrl: LOGIN_BRAND_FALLBACK_LOGO,
      usingFallbackLogo: true,
    });
    expect(LOGIN_BRAND_FALLBACK_NAME).toBe('HOPE 商城');
    expect(LOGIN_BRAND_FALLBACK_LOGO).toBe('/brand/brand-mark-180.png');
    expect(resolveLoginBrand({ configured: false, name: '  ', logoUrl: '' })).toEqual({
      name: 'HOPE 商城',
      logoUrl: '/brand/brand-mark-180.png',
      usingFallbackLogo: true,
    });
    expect(resolveLoginBrand({ name: '希望严选', logoUrl: 'https://cdn/logo.png' })).toEqual({
      name: '希望严选',
      logoUrl: 'https://cdn/logo.png',
      usingFallbackLogo: false,
    });
    expect(resolveLoginBrand({ name: '希望严选', logoUrl: 'https://cdn/broken.png' }, { logoFailed: true })).toEqual({
      name: '希望严选',
      logoUrl: '/brand/brand-mark-180.png',
      usingFallbackLogo: true,
    });
  });

  it('登录页只展示品牌 logo 与店铺名，不显示账号头像/昵称，不出现 30 分钟或闲置表述', () => {
    const login = src('views/LoginView.vue');
    expect(login).toContain('fetchPublicBrand');
    expect(login).toContain('resolveLoginBrand');
    expect(login).toContain('data-testid="login-brand-logo"');
    expect(login).toContain('data-testid="login-brand-name"');
    expect(login).toContain('LOGIN_CARD_SUBTITLE');
    expect(login).not.toContain('30 分钟');
    expect(login).not.toContain('闲置');
    expect(login).not.toContain('role_name');
    expect(login).not.toContain('session.user.name');
    expect(login).not.toContain('>HP<');
    expect(LOGIN_CARD_SUBTITLE).toBe('登录状态最长 8 小时，到期需重新登录');
    expect(rulesForRoute('/admin/settings/account')).toContain('后台子账号真实登录；登录状态最长 8 小时，到期需重新登录。');
    expect(rulesForRoute('/admin/marketing/exchange-goods').join('')).not.toContain('库存为积分商城自管库存');
    expect(rulesForRoute('/admin/marketing/exchange-goods').join('')).toContain('库存取 SKU 实时可售');
  });

  it('index.html 接入品牌 favicon 多尺寸与 ico，品牌静态资源存在', () => {
    const html = src('../../../index.html');
    expect(html).toContain('href="/favicon.ico"');
    expect(html).toContain('href="/brand/white/brand-mark-32.png"');
    expect(html).toContain('href="/brand/white/brand-mark-16.png"');
    expect(html).toContain('href="/brand/white/brand-mark-180.png"');
    expect(html).not.toContain('>HP<');
  });
});

describe('UX8-2 登录到期文案区分与草稿恢复', () => {
  it('401 按 details.reason 区分到期与失效提示', () => {
    expect(classifyUnauthorized({ code: 'SESSION_EXPIRED', details: { reason: 'absolute_expired' } })).toEqual({
      routeReason: 'session_expired',
      toast: '登录状态已到期，请重新登录',
    });
    expect(classifyUnauthorized({ code: 'SESSION_EXPIRED', details: null }).routeReason).toBe('session_expired');
    expect(classifyUnauthorized({ code: 'SESSION_EXPIRED', details: { reason: 'revoked' } })).toEqual({
      routeReason: 'session_invalid',
      toast: '登录状态已失效，请重新登录',
    });
    expect(classifyUnauthorized({ code: 'SESSION_EXPIRED', details: { reason: 'account_disabled' } }).routeReason).toBe('session_invalid');
    expect(classifyUnauthorized({ code: 'UNAUTHORIZED', details: null })).toEqual({
      routeReason: 'unauthorized',
      toast: '登录状态已失效，请重新登录',
    });
    expect(loginExpiredNotice({ reason: 'session_expired' })).toBe(LOGIN_EXPIRED_NOTICE);
    expect(loginExpiredNotice({ reason: 'session_invalid' })).toBe(LOGIN_INVALID_NOTICE);
    expect(loginExpiredNotice({ reason: 'unauthorized' })).toBe(LOGIN_UNAUTHORIZED_NOTICE);
    expect(loginExpiredNotice({})).toBe('');
    // reason 优先于 code：失效原因携带 SESSION_EXPIRED 时仍提示已失效
    expect(loginExpiredNotice({ reason: 'session_invalid', code: 'SESSION_EXPIRED' })).toBe(LOGIN_INVALID_NOTICE);
    expect(loginExpiredNotice({ reason: 'absolute_expired', code: 'SESSION_EXPIRED' })).toBe(LOGIN_EXPIRED_NOTICE);
    expect(loginExpiredNotice({ reason: 'revoked', code: 'SESSION_EXPIRED' })).toBe(LOGIN_INVALID_NOTICE);
    expect(loginExpiredNotice({ reason: 'account_disabled', code: 'SESSION_EXPIRED' })).toBe(LOGIN_INVALID_NOTICE);
    expect(loginExpiredNotice({ code: 'SESSION_EXPIRED' })).toBe(LOGIN_EXPIRED_NOTICE);
    expect(loginExpiredNotice({ code: 'UNAUTHORIZED' })).toBe(LOGIN_UNAUTHORIZED_NOTICE);
    expect(LOGIN_EXPIRED_NOTICE).toContain('登录状态已到期');
    expect(LOGIN_INVALID_NOTICE).toContain('登录状态已失效');
    expect(LOGIN_EXPIRED_NOTICE.startsWith(SESSION_EXPIRED_TOAST)).toBe(true);
    expect(LOGIN_INVALID_NOTICE.startsWith(SESSION_INVALID_TOAST)).toBe(true);
    const app = src('App.vue');
    expect(app).toContain('classifyUnauthorized');
    expect(app).toContain('details');
    expect(app).not.toContain('闲置 30 分钟');
    const sessionStore = src('stores/session.ts');
    expect(sessionStore).toContain('resp.expires_at');
    expect(sessionStore).toContain('clearOtherUsersDrafts');
  });

  it('草稿按用户+路由隔离、剔除敏感字段、24 小时过期清理、切换账号清理他人草稿', () => {
    const storage = new MemoryStorage();
    const now = Date.parse('2027-01-02T10:00:00+08:00');
    expect(saveSessionDraft(7, 'product:new', {
      name: '草莓',
      password: 'secret',
      old_password: 'old',
      new_password: 'new',
      pay_private_key: 'pk',
      reauth_token: 'rt',
      verify_code: '123456',
      nested: { api_secret: 's', keep: 1 },
    }, { storage, now })).toBe(true);

    const loaded = loadSessionDraft<Record<string, unknown>>(7, 'product:new', { storage, now: now + 1000 });
    expect(loaded?.savedAt).toBe(now);
    expect(loaded?.payload).toEqual({ name: '草莓', nested: { keep: 1 } });
    expect(JSON.stringify(loaded)).not.toContain('secret');
    expect(JSON.stringify(loaded)).not.toContain('123456');

    // 不同账号互不可见
    expect(loadSessionDraft(8, 'product:new', { storage, now: now + 1000 })).toBeNull();
    expect(buildDraftKey(7, 'product:new')).toBe('hope.admin.draft:7:product:new');

    // 超过 24 小时视为过期并移除
    expect(loadSessionDraft(7, 'product:new', { storage, now: now + DRAFT_TTL_MS + 1 })).toBeNull();
    expect(storage.getItem(buildDraftKey(7, 'product:new'))).toBeNull();

    // 主动清除
    saveSessionDraft(7, 'ads:create', { title: '草稿' }, { storage, now });
    clearSessionDraft(7, 'ads:create', storage);
    expect(storage.getItem(buildDraftKey(7, 'ads:create'))).toBeNull();

    // 切换账号登录：清除其他账号草稿，保留当前账号
    saveSessionDraft(7, 'shop', { name: 'A' }, { storage, now });
    saveSessionDraft(8, 'shop', { name: 'B' }, { storage, now });
    saveSessionDraft(9, 'exchange:create', { points: '1' }, { storage, now });
    clearOtherUsersDrafts(8, storage);
    expect(storage.getItem(buildDraftKey(8, 'shop'))).not.toBeNull();
    expect(storage.getItem(buildDraftKey(7, 'shop'))).toBeNull();
    expect(storage.getItem(buildDraftKey(9, 'exchange:create'))).toBeNull();

    // 损坏数据与非法入参
    storage.setItem(buildDraftKey(8, 'broken'), '{bad json');
    expect(loadSessionDraft(8, 'broken', { storage, now })).toBeNull();
    expect(storage.getItem(buildDraftKey(8, 'broken'))).toBeNull();
    expect(saveSessionDraft(null, 'x', {}, { storage, now })).toBe(false);
    expect(saveSessionDraft(1, 'x', { ok: 1 }, { storage: null, now })).toBe(false);
    expect(stripSensitiveFields([{ token: 't', a: 1 }])).toEqual([{ a: 1 }]);
    expect(formatDraftSavedTime(Date.parse('2027-01-02T09:05:00+08:00'))).toBe('09:05');
  });

  it('四个 P0 表单接入草稿恢复条，恢复仅回填不自动提交', () => {
    for (const file of ['ProductEditView.vue', 'MarketingAdsView.vue', 'MarketingExchangeGoodsView.vue', 'DecorationShopView.vue']) {
      const source = src(`views/${file}`);
      expect(source).toContain('DraftRecoveryBar');
      expect(source).toContain('loadSessionDraft');
      expect(source).toContain('saveSessionDraft');
      expect(source).toContain('@restore="restoreDraft"');
      expect(source).toContain('@discard="discardDraft"');
      const restoreBlock = source.slice(source.indexOf('function restoreDraft'), source.indexOf('function discardDraft'));
      expect(restoreBlock).not.toContain('saveDraftCore');
      expect(restoreBlock).not.toContain('marketingApi.');
      expect(restoreBlock).not.toContain('decorationApi.');
      expect(restoreBlock).not.toContain('@click="save"');
    }
  });
});

describe('UX8-3/4 分类页与商品列表改版字段', () => {
  it('分类行仅输出单行展示字段与分钟级更新时间，不输出编号或复制入口', () => {
    const items = [
      cat({ id: 1, name: '水果', level: 1, product_count: 2 }),
      cat({ id: 11, name: '草莓', level: 2, parent_id: 1, product_count: 5 }),
      cat({ id: 12, name: '蓝莓', level: 2, parent_id: 1, product_count: 3 }),
    ];
    const row = categoryRowView(items[0], items);
    expect(row).toEqual({
      name: '水果',
      isLevel1: true,
      showLevelTag: true,
      showPlaceholderTag: false,
      productCount: 10,
      updatedText: '2027-01-01 00:30',
      updatedTitle: '2027-01-01 00:30:45',
    });
    expect(Object.keys(row)).not.toContain('id');
    expect(JSON.stringify(row)).not.toContain('复制编号');
    expect(JSON.stringify(row)).not.toContain('#1');
    expect(categoryRowView(items[1], items).productCount).toBe(5);
    expect(categoryRowView(items[1], items).isLevel1).toBe(false);
    expect(formatBeijingMinute('2027-01-01T00:30:59+08:00')).toBe('2027-01-01 00:30');
    expect(formatBeijingMinute(null)).toBe('—');
    expect(CATEGORY_ROW_HEIGHT_PX).toBe(46);
    expect(CATEGORY_TABLE_COLUMNS.map((c) => c.key)).toEqual(['sort', 'name', 'productCount', 'status', 'updatedAt', 'actions']);
    expect(CATEGORY_TABLE_COLUMNS[4].width).toBe(148);
    expect(CATEGORY_TABLE_COLUMNS[1].width).toBeNull();

    const view = src('views/CategoryView.vue');
    expect(view).not.toContain('复制编号');
    expect(view).not.toContain('copyCategoryId');
    expect(view).not.toContain('cell-sub');
    expect(view).not.toContain('分类编号');
    expect(view).toContain('categoryRowView');
    expect(view).toContain('CATEGORY_TABLE_COLUMNS');
    expect(view).toContain('CATEGORY_ROW_HEIGHT_PX');
    expect(view).toContain('white-space: nowrap');
    expect(view).toContain('cat-updated');
    expect(CATEGORY_ROW_HEIGHT_PX).toBeGreaterThanOrEqual(44);
    expect(CATEGORY_ROW_HEIGHT_PX).toBeLessThanOrEqual(48);
    const catStyle = view.slice(view.indexOf('<style scoped>'));
    expect(catStyle).toContain('.cat-tbl .cat-row { height: var(--cat-row-h, 46px); }');
    expect(catStyle).toContain('.cat-tbl .cat-row td { padding-top: 5px; padding-bottom: 5px;');
    expect(catStyle).toContain('.cat-tbl .sort-btn { height: 14px; }');
    expect(catStyle).toContain('.cat-tbl .cat-updated { white-space: nowrap;');
  });

  it('商品列表列宽合计 1140，删除编号列与复制编号，全选仅保留带 title 的复选框', () => {
    expect(productTableTotalWidth()).toBe(1140);
    expect(PRODUCT_TABLE_MIN_WIDTH).toBe(1140);
    expect(PRODUCT_TABLE_FREEZE_FIRST_COL_WIDTH).toBe(36);
    expect(PRODUCT_TABLE_COLUMNS[0]).toEqual({ key: 'select', label: '', width: 36, title: '全选本页' });
    expect(PRODUCT_TABLE_COLUMNS[1].width).toBe(210);
    expect(PRODUCT_TABLE_COLUMNS[3].width).toBe(136);
    expect(PRODUCT_TABLE_COLUMNS.map((c) => `${c.key}${c.label}`).join('')).not.toMatch(/编号|复制|copy|(^|[^a-z])id([^a-z]|$)/i);

    const view = src('views/ProductListView.vue');
    expect(view).not.toContain('复制编号');
    expect(view).not.toContain('copyProductId');
    expect(view).not.toContain('商品编号');
    expect(view).not.toContain('<span>全选本页</span>');
    expect(view).toContain('PRODUCT_TABLE_COLUMNS[0].title');
    expect(view).toContain(':aria-label="PRODUCT_TABLE_COLUMNS[0].title"');
    expect(view).toContain('PRODUCT_TABLE_MIN_WIDTH');
    expect(view).toContain('PRODUCT_TABLE_FREEZE_FIRST_COL_WIDTH');
    expect(view).toContain('padding-left: 10px');
    expect(view).toContain('padding-right: 10px');
  });
});

describe('UX8-6 兑换弹窗类型切换与校验', () => {
  it('先选类型：默认未选择，类型选项为实物商品/优惠券，编辑态锁定并提示', () => {
    expect(EXCHANGE_TYPE_OPTIONS.map((o) => o.value)).toEqual(['goods', 'coupon']);
    expect(EXCHANGE_TYPE_OPTIONS.map((o) => o.label)).toEqual(['实物商品', '优惠券']);
    expect(exchangeTypeLabel('')).toBe('未选择');
    expect(exchangeTypeLabel('goods')).toBe('实物商品');
    expect(exchangeTypeLabel('coupon')).toBe('优惠券');
    expect(EXCHANGE_TYPE_LOCK_NOTE).toBe('兑换类型创建后不可修改');
    const view = src('views/MarketingExchangeGoodsView.vue');
    expect(view).toContain('goods-type-options');
    expect(view).toContain('goods-type-locked');
    expect(view).toContain('goods-type-placeholder');
    expect(view).toContain('exchange-type-switch-confirm');
    expect(view).toContain('EXCHANGE_TYPE_LOCK_NOTE');
    expect(view).not.toContain('isLegacyEditUnbound');
    expect(view).not.toContain('goods-legacy-tip');
    expect(view).not.toContain('goods-stock-input');
    expect(view).not.toContain('parseNonNegativeInt');
    expect(view).toContain('ProductSelectorDialog');
    expect(view).toContain('only-sellable');
    expect(view).toContain('mode="single"');
    const selector = src('components/product/ProductSelectorDialog.vue');
    expect(selector).toContain('statusFilterLocked');
    expect(selector).toContain('v-if="allowStatusChange && !statusFilterLocked"');
    expect(selector).toContain('resolveSelectorStatus');
    expect(selector).toContain('resolveSelectorStatus(props.status, props.onlySellable)');
    expect(selector).toContain('if (statusFilterLocked.value)');
    expect(resolveSelectorStatus('', true)).toBe('on_sale');
    expect(resolveSelectorStatus('draft', true)).toBe('on_sale');
    expect(resolveSelectorStatus('draft', false)).toBe('draft');
  });

  it('切换类型清空已选内容并提示，保留积分与状态，自动命名等于旧值时清空名称', () => {
    const state = { ...baseExchangeState(), name: '草莓礼盒 大果', couponTemplateId: '' };
    expect(exchangeHasContent(state)).toBe(true);
    const switched = applyExchangeTypeSwitch(state, 'coupon', '草莓礼盒 大果');
    expect(switched.cleared).toBe(true);
    expect(switched.state.type).toBe('coupon');
    expect(switched.state.product).toBeNull();
    expect(switched.state.skuId).toBe('');
    expect(switched.state.couponTemplateId).toBe('');
    expect(switched.state.name).toBe('');
    expect(switched.state.points).toBe('120');
    expect(switched.state.status).toBe('enabled');
    expect(exchangeSwitchHint('coupon', true)).toBe('已切换为「优惠券」，原已选内容已清空。');
    expect(exchangeSwitchHint('goods', false)).toBe('已切换为「实物商品」。');
    expect(exchangeSwitchConfirmBody('coupon')).toContain('清空已选的商品与规格');
    expect(exchangeSwitchConfirmBody('goods')).toContain('清空已选的券模板');

    const customName = { ...baseExchangeState(), name: '自定义名称' };
    expect(applyExchangeTypeSwitch(customName, 'coupon', '草莓礼盒 大果').state.name).toBe('自定义名称');

    const couponState: ExchangeFormState = { ...baseExchangeState(), type: 'coupon', product: null, skuId: '', couponTemplateId: '5' };
    expect(exchangeHasContent(couponState)).toBe(true);
    expect(exchangeHasContent({ ...couponState, couponTemplateId: '' })).toBe(false);
  });

  it('保存校验与载荷：创建区分类型，编辑不发送 type，规格未变不重绑', () => {
    const base = { editing: false, type: 'goods' as const, name: '', points: '100', status: 'enabled', productId: 9, skuId: 91, couponTemplateId: null };
    expect(validateExchangeForm({ ...base, type: '' })).toBe('请先选择兑换类型');
    expect(validateExchangeForm({ ...base, points: '0' })).toBe('积分价须为大于 0 的正整数');
    expect(validateExchangeForm({ ...base, productId: null })).toBe('请选择绑定商品');
    expect(validateExchangeForm({ ...base, skuId: null })).toBe('请选择可售规格');
    expect(validateExchangeForm({ ...base, type: 'coupon', productId: null, skuId: null, couponTemplateId: null })).toBe('请选择关联券模板');
    expect(validateExchangeForm(base)).toBe('');
    expect(buildExchangePayload({ ...base, name: ' 草莓 ' })).toEqual({ name: '草莓', type: 'goods', points: 100, product_id: 9, sku_id: 91, status: 'enabled' });
    expect(buildExchangePayload({ ...base, type: 'coupon', productId: null, skuId: null, couponTemplateId: 5 })).toEqual({
      type: 'coupon', points: 100, coupon_template_id: 5, status: 'enabled',
    });
    expect(buildExchangePayload({ ...base, editing: true, name: '改名', initialBoundSkuId: 91 })).toEqual({ name: '改名', points: 100, status: 'enabled' });
    expect(buildExchangePayload({ ...base, editing: true, name: '改名', skuId: 92, initialBoundSkuId: 91 })).toEqual({
      name: '改名', points: 100, status: 'enabled', product_id: 9, sku_id: 92,
    });
  });
});

describe('UX8-P0 券类兑换商品与兑换记录展示口径', () => {
  const couponUnbound = { type: 'coupon', sku_id: null, legacy: true, stock: 7, sku_available_stock: null };
  const couponBound = { type: 'coupon', sku_id: 91, legacy: false, stock: 4, sku_available_stock: 4 };
  const goodsBound = { type: 'goods', sku_id: 91, legacy: false, stock: 4, sku_available_stock: 4 };
  const goodsLegacy = { type: 'goods', sku_id: null, legacy: true, stock: 6, sku_available_stock: null };

  it('未绑 SKU 券类按券模板发放与余量展示，商品类口径不变', () => {
    expect(exchangeStockMode(couponUnbound)).toBe('coupon_template');
    expect(exchangeStockMode(couponBound)).toBe('sku');
    expect(exchangeStockMode(goodsBound)).toBe('sku');
    expect(exchangeStockMode(goodsLegacy)).toBe('legacy_goods');

    expect(exchangeGoodsStockValue(couponUnbound)).toBe(7);
    expect(exchangeGoodsStockHint(couponUnbound)).toBe('券模板余量');
    expect(exchangeGoodsBindingChip(couponUnbound)).toBe('券模板发放');

    expect(exchangeGoodsStockValue(couponBound)).toBe(4);
    expect(exchangeGoodsStockHint(couponBound)).toBe('SKU 可售');
    expect(exchangeGoodsBindingChip(couponBound)).toBe('');

    expect(exchangeGoodsStockValue(goodsBound)).toBe(4);
    expect(exchangeGoodsStockHint(goodsBound)).toBe('SKU 可售');
    expect(exchangeGoodsBindingChip(goodsBound)).toBe('');
    expect(exchangeGoodsStockValue({ ...goodsBound, sku_available_stock: 0, stock: 9 })).toBe(0);

    expect(exchangeGoodsStockValue(goodsLegacy)).toBe(6);
    expect(exchangeGoodsStockHint(goodsLegacy)).toBe('自管库存');
    expect(exchangeGoodsBindingChip(goodsLegacy)).toBe('早期兑换商品');

    const view = src('views/MarketingExchangeGoodsView.vue');
    expect(view).toContain('exchangeStockMode');
    expect(view).toContain('exchangeGoodsBindingChip');
    expect(view).toContain('exchangeGoodsStockHint');
    expect(view).toContain('券模板余量');
    expect(view).not.toContain('isLegacyItem');
    expect(view).not.toContain('item.legacy');
  });

  it('兑换记录按 goods_type 区分券类，券类展示券名与券模板余量口径', () => {
    const couponRecord = { goods_type: 'coupon', goods_name: '积分兑换券', sku_id: null, legacy: true, coupon: { name: '满减券', instance_id: 12 } };
    const goodsLegacyRecord = { goods_type: 'goods', goods_name: '草莓', sku_id: null, legacy: true };
    const goodsBoundRecord = { goods_type: 'goods', goods_name: '草莓', sku_id: 9, legacy: false };
    expect(isCouponExchangeRecord(couponRecord)).toBe(true);
    expect(isCouponExchangeRecord(goodsBoundRecord)).toBe(false);
    expect(exchangeRecordCouponName(couponRecord)).toBe('满减券');
    expect(exchangeRecordCouponName({ ...couponRecord, coupon: null })).toBe('积分兑换券');
    expect(exchangeRecordStockSource(couponRecord)).toBe('按券模板余量发放');
    expect(exchangeRecordStockSource(goodsLegacyRecord)).toBe('自管库存');
    expect(exchangeRecordStockSource(goodsBoundRecord)).toBe('SKU 可售库存');

    const view = src('views/MarketingExchangesView.vue');
    expect(view).toContain('isCouponExchangeRecord');
    expect(view).toContain('exchangeRecordCouponName');
    expect(view).toContain('exchangeRecordStockSource');
    expect(view).not.toContain('早期兑换商品');
    expect(view).not.toContain('扣减 SKU 库存');
  });

  it('券类新建与编辑仅提交券模板口径字段，不补 SKU 兜底', () => {
    const base = { editing: false, type: 'coupon' as const, name: ' 积分兑换券 ', points: '300', status: 'enabled', productId: 9, skuId: 91, couponTemplateId: 5 };
    const created = buildExchangePayload(base);
    expect(created).toEqual({ name: '积分兑换券', type: 'coupon', points: 300, coupon_template_id: 5, status: 'enabled' });
    expect(created).not.toHaveProperty('sku_id');
    expect(created).not.toHaveProperty('product_id');
    expect(created).not.toHaveProperty('stock');

    const edited = buildExchangePayload({ ...base, editing: true, name: '改名', initialBoundSkuId: 91 });
    expect(edited).toEqual({ name: '改名', type: 'coupon', points: 300, coupon_template_id: 5, status: 'enabled' });
    expect(edited).not.toHaveProperty('sku_id');
    expect(edited).not.toHaveProperty('product_id');
    expect(edited).not.toHaveProperty('stock');

    const unnamed = buildExchangePayload({ ...base, name: '' });
    expect(unnamed).toEqual({ type: 'coupon', points: 300, coupon_template_id: 5, status: 'enabled' });
    expect(unnamed).not.toHaveProperty('name');
  });
});

describe('UX8-7 弹窗广告商品展示与分类选择', () => {
  it('商品摘要仅含名称/价格/规格，失效与缺失回退明确', () => {
    const ok = adProductPreviewFromTarget(9, { available: true, name: '草莓礼盒', price_min_cents: 1200, price_max_cents: 2400, spec_summary: '2 个规格：小 / 大' });
    expect(ok).toMatchObject({ id: 9, name: '草莓礼盒', price_min_cents: 1200, price_max_cents: 2400, spec_summary: '2 个规格：小 / 大', available: true });
    const missing = adProductPreviewFromTarget(9, null);
    expect(missing).toMatchObject({ id: 9, name: AD_PRODUCT_UNAVAILABLE_NAME, price_min_cents: null, price_max_cents: null, spec_summary: null, available: false });
    expect(adProductPreviewFromTarget(9, { available: false, name: '旧商品', price_min_cents: null, price_max_cents: null, spec_summary: null }).available).toBe(false);
    expect(adProductPreviewFromOption(option(3, '下架商品')).available).toBe(true);
    expect(adProductPreviewFromOption({ ...option(3, '下架商品'), status: 'off_sale' }).available).toBe(false);
    expect(AD_PRODUCT_UNAVAILABLE_TIP).toContain('该商品当前不可售');
  });

  it('列表跳转列与校验：商品显示名称，缺失显示已失效，不暴露内部编号；超管技术详情才含编号与 SPU', () => {
    const base = { jump_type: 'product', jump_target: '9' };
    expect(adJumpListText({ ...base, jump_target_product: { available: true, name: '草莓礼盒', price_min_cents: 100, price_max_cents: 200, spec_summary: '默认' } }, { isSuper: false })).toBe('商品 · 草莓礼盒');
    expect(adJumpListText({ ...base, jump_target_product: null }, { isSuper: false })).toBe('商品 · 已失效');
    expect(adJumpListText({ ...base, jump_target_product: null }, { isSuper: true })).not.toContain('9');
    expect(adJumpListText({ jump_type: 'category', jump_target: '11', jump_target_product: null }, { isSuper: false, categoryName: '水果' })).toBe('分类 · 水果');
    expect(adJumpListText({ jump_type: 'category', jump_target: '11', jump_target_product: null }, { isSuper: false })).toBe('分类 · 已失效');
    expect(adJumpListText({ jump_type: 'page', jump_target: 'home', jump_target_product: null }, { isSuper: false })).toBe('微页面 · home');

    expect(validateAdJumpTarget('product', '')).toBe('请选择跳转商品');
    expect(validateAdJumpTarget('product', '9')).toBe('');
    expect(validateAdJumpTarget('page', 'home')).toBe('');
    expect(validateAdJumpTarget('category', '11')).toBe(validateJumpTarget('category', '11'));
    const ok = adProductPreviewFromTarget(9, { available: true, name: '草莓礼盒', price_min_cents: 1200, price_max_cents: 2400, spec_summary: '2 个规格：小 / 大' });
    const tech = adProductTechDetails({ ...ok, spu_code: 'SPU-9' });
    expect(tech).toEqual([{ label: '商品编号', value: '#9' }, { label: 'SPU 编码', value: 'SPU-9' }]);
    expect(adProductTechDetails(null)).toEqual([]);

    const view = src('views/MarketingAdsView.vue');
    expect(view).toContain('ProductSelectorDialog');
    expect(view).toContain('CategoryPickerDialog');
    expect(view).toContain(':max="1"');
    expect(view).toContain('hide-ids');
    expect(view).toContain('isSuper && productPreview');
    expect(view).toContain("session.user?.is_super === true");
    expect(view).toContain('ad-product-summary');
    expect(view).toContain('ad-product-price');
    expect(view).toContain('ad-product-spec');
    expect(view).not.toContain('请填写数字编号');
    const productBranch = view.slice(view.indexOf('v-if="form.jumpType === \'product\'"'), view.indexOf('v-else-if="form.jumpType === \'category\'"'));
    expect(productBranch).not.toContain('复制编号');
    expect(productBranch).not.toContain('ad-jump-target');
    expect(productBranch).not.toContain('ad-jump-copy-btn');
    expect(productBranch).toContain('ad-product-select-btn');
    expect(productBranch).toContain('ad-tech-details');
    expect(productBranch).not.toContain('暂无图片');
    expect(productBranch).toContain('v-if="productPreviewImageUrl" class="ad-product-thumb"');
    expect(productBranch).not.toContain('<span v-else>');
    const pageBranch = view.slice(view.indexOf('data-testid="ad-jump-target"'));
    expect(pageBranch).toContain('ad-jump-copy-btn');
  });
});

describe('UX8-8 通用商品选择器：筛选、分页、跨页选择、上限与顺序', () => {
  const baseFilter = { keyword: '', status: 'on_sale' as const, categoryL1Id: null, categoryL2Id: null, onlySellable: false, page: 1, pageSize: 8 };

  it('筛选参数：一级传 parent_category_id，二级传 category_id，支持 only_sellable 与 ids 批量补齐', () => {
    expect(buildSelectorQuery(baseFilter)).toEqual({ page: 1, page_size: 8, status: 'on_sale' });
    expect(buildSelectorQuery({ ...baseFilter, keyword: ' 草莓 ', categoryL1Id: 1, onlySellable: true })).toEqual({
      page: 1, page_size: 8, status: 'on_sale', keyword: '草莓', parent_category_id: 1, only_sellable: true,
    });
    const l2 = buildSelectorQuery({ ...baseFilter, status: '', categoryL1Id: 1, categoryL2Id: 11, page: 2 });
    expect(l2.category_id).toBe(11);
    expect(l2.parent_category_id).toBeUndefined();
    expect(l2.status).toBeUndefined();
    expect(l2.only_sellable).toBeUndefined();
    expect(idsBatchQuery([5, 2, 9])).toEqual({ ids: '5,2,9' });
    const many = Array.from({ length: SELECTOR_MAX_IDS_BATCH + 10 }, (_, i) => i + 1);
    expect(idsBatchQuery(many).ids.split(',').length).toBe(SELECTOR_MAX_IDS_BATCH);
    expect(buildSelectorQuery({ ...baseFilter, page: 0 })).toMatchObject({ page: 1 });
    expect(buildSelectorQuery({ ...baseFilter, status: '', onlySellable: true })).toEqual({
      page: 1, page_size: 8, status: 'on_sale', only_sellable: true,
    });
    expect(buildSelectorQuery({ ...baseFilter, status: 'off_sale', onlySellable: true })).toEqual({
      page: 1, page_size: 8, status: 'on_sale', only_sellable: true,
    });
  });

  it('分页：总页数、页码按钮与筛选后空页回退', () => {
    expect(totalPagesOf(0, 8)).toBe(1);
    expect(totalPagesOf(17, 8)).toBe(3);
    expect(selectorPageButtons(1, 3)).toEqual([1, 2, 3]);
    expect(selectorPageButtons(1, 5)).toEqual([1, 2, 3, 4, 5]);
    expect(selectorPageButtons(1, 10)).toEqual([1, 2, 3, 4, '...', 10]);
    expect(selectorPageButtons(5, 10)).toEqual([1, '...', 4, 5, 6, '...', 10]);
    expect(selectorPageButtons(10, 10)).toEqual([1, '...', 7, 8, 9, 10]);
    expect(fallbackPageWhenEmpty(0, 17, 8, 4)).toBe(3);
    expect(fallbackPageWhenEmpty(0, 17, 8, 3)).toBeNull();
    expect(fallbackPageWhenEmpty(2, 17, 8, 4)).toBeNull();
    expect(fallbackPageWhenEmpty(0, 0, 8, 4)).toBeNull();
  });

  it('跨页选择、上限、顺序与占位补齐', () => {
    const p1 = productItem({ id: 5, name: '草莓' });
    const p2 = productItem({ id: 2, name: '蓝莓' });
    const { selection: init, truncated } = buildInitialSelection([9, 5, 9, 0, -1], [option(5, '草莓'), option(9, '车厘子')], 'multiple', 3);
    expect(truncated).toBe(false);
    expect(init.order).toEqual([9, 5]);
    expect(normalizeSelectedIds([3, 1, 3, 2], 'multiple', 2)).toEqual({ ids: [3, 1], truncated: true });
    expect(normalizeSelectedIds([3, 1, 2], 'single', 30)).toEqual({ ids: [3], truncated: true });

    // 从空开始跨页选择：先选第 1 页的 5，再选第 2 页的 2
    let sel = buildInitialSelection([], [], 'multiple', 2).selection;
    sel = toggleSelection(sel, { ...option(5, '草莓'), spec_summary: p1.spec_summary }, 'multiple', 2).selection;
    sel = toggleSelection(sel, { ...option(2, '蓝莓'), spec_summary: p2.spec_summary }, 'multiple', 2).selection;
    expect(sel.order).toEqual([5, 2]);
    // 超过上限不新增并提示
    const limited = toggleSelection(sel, option(9, '车厘子'), 'multiple', 2);
    expect(limited.selection.order).toEqual([5, 2]);
    expect(limited.limitHint).toBe('最多选择 2 个商品，请先取消部分已选商品');
    // 取消后重选排到末尾
    sel = removeSelection(sel, 5);
    expect(sel.order).toEqual([2]);
    sel = toggleSelection(sel, option(5, '草莓'), 'multiple', 2).selection;
    expect(sel.order).toEqual([2, 5]);
    expect(orderedSelectionItems(sel).map((i) => i.id)).toEqual([2, 5]);

    // 初始 ID 缺缓存时占位，批量 ids 补齐后保持原顺序
    const initial = buildInitialSelection([9, 5, 2], [option(5, '草莓')], 'multiple', 30).selection;
    expect(initial.map[9].name).toBe(AD_PRODUCT_UNAVAILABLE_NAME);
    expect(initial.map[5].name).toBe('草莓');
    const merged = mergeResolvedItems(initial, [option(2, '蓝莓'), option(9, '车厘子')]);
    expect(merged.order).toEqual([9, 5, 2]);
    expect(merged.map[9].name).toBe('车厘子');
    expect(merged.map[2].name).toBe('蓝莓');
    const stillMissing = mergeResolvedItems(buildInitialSelection([7], [], 'multiple', 30).selection, []);
    expect(orderedSelectionItems(stillMissing)[0].name).toBe(AD_PRODUCT_UNAVAILABLE_NAME);
    expect(placeholderOption(7).name).toBe(AD_PRODUCT_UNAVAILABLE_NAME);

    // 单选替换
    const single = toggleSelection({ order: [5], map: { 5: option(5) } }, option(9, '车厘子'), 'single', 30);
    expect(single.selection.order).toEqual([9]);
    expect(single.limitHint).toBe('');

    // 分类树分组与计数
    const cats = [
      cat({ id: 1, name: '水果', level: 1 }),
      cat({ id: 11, name: '草莓', level: 2, parent_id: 1, product_count: 4 }),
      cat({ id: 12, name: '蓝莓', level: 2, parent_id: 1, product_count: 6 }),
      cat({ id: 2, name: '蔬菜', level: 1 }),
    ];
    const groups = buildCategoryGroups(cats);
    expect(groups.map((g) => g.parent.id)).toEqual([1, 2]);
    expect(groups[0].children.map((c) => c.id)).toEqual([11, 12]);
    expect(categoryTotalCount(groups)).toBe(10);
  });

  it('选择器组件与 7 个接入点均替换为 ProductSelectorDialog，旧组件无残留', () => {
    const dialog = src('components/product/ProductSelectorDialog.vue');
    expect(dialog).toContain('api.products(currentQuery())');
    expect(dialog).toContain('buildSelectorQuery');
    expect(dialog).toContain('idsBatchQuery');
    expect(dialog).toContain('fallbackPageWhenEmpty');
    expect(dialog).toContain('selectorPageButtons');
    expect(dialog).toContain('data-testid="product-selector-dialog"');
    expect(dialog).toContain('data-testid="product-selector-list"');
    expect(dialog).toContain('data-testid="product-selector-selected"');
    expect(dialog).toContain('data-testid="product-selector-keyword"');
    expect(dialog).toContain('data-testid="product-selector-categories"');
    expect(dialog).toContain('data-testid="product-selector-empty"');
    expect(dialog).not.toContain('#{{');
    expect(dialog).not.toContain('商品编号');

    const editor = src('views/DecorationEditorView.vue');
    expect(editor).toContain('ProductSelectorDialog');
    expect(editor).toContain(':max="30"');
    expect(editor).not.toContain('ProductPickerDialog');
    expect(editor).not.toContain('#{{ pid }}');

    const linkPicker = src('components/decoration/LinkPicker.vue');
    expect(linkPicker).toContain('ProductSelectorDialog');
    expect(linkPicker).toContain('mode="single"');
    expect(linkPicker).not.toContain('api.products(');
    expect(linkPicker).not.toContain('商品 #');
    expect(linkPicker).not.toContain('target_id }}');

    const nav = src('views/DecorationNavView.vue');
    expect(nav).toContain('LinkPicker');

    const exchange = src('views/MarketingExchangeGoodsView.vue');
    const ads = src('views/MarketingAdsView.vue');
    expect(exchange).toContain('ProductSelectorDialog');
    expect(ads).toContain('ProductSelectorDialog');

    for (const [path, content] of Object.entries(rawFiles)) {
      if (path.includes('ux8Items.test.ts')) continue;
      expect(content, path).not.toContain('ProductPickerDialog');
    }
  });
});
