<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from './components/Icon.vue';
import CategoryView from './views/CategoryView.vue';
import ProductListView from './views/ProductListView.vue';
import ProductEditView from './views/ProductEditView.vue';
import ForbiddenView from './views/ForbiddenView.vue';
import InventoryBalanceView from './views/InventoryBalanceView.vue';
import StockInListView from './views/StockInListView.vue';
import StockInEditView from './views/StockInEditView.vue';
import StockOutListView from './views/StockOutListView.vue';
import StockOutEditView from './views/StockOutEditView.vue';
import StocktakeListView from './views/StocktakeListView.vue';
import StocktakeEntryView from './views/StocktakeEntryView.vue';
import InventoryLedgerView from './views/InventoryLedgerView.vue';
import InventoryStatesView from './views/InventoryStatesView.vue';
import AssetCenterView from './views/AssetCenterView.vue';
import AssetUploadView from './views/AssetUploadView.vue';
import LoginView from './views/LoginView.vue';
import SettingsAccountView from './views/SettingsAccountView.vue';
import SettingsRoleView from './views/SettingsRoleView.vue';
import SettingsLogView from './views/SettingsLogView.vue';
import PlatformSettingsView from './views/PlatformSettingsView.vue';
import UserListView from './views/UserListView.vue';
import UserDetailView from './views/UserDetailView.vue';
import OrderListView from './views/OrderListView.vue';
import OrderDetailView from './views/OrderDetailView.vue';
import AfterSaleListView from './views/AfterSaleListView.vue';
import AfterSaleDetailView from './views/AfterSaleDetailView.vue';
import DistributionRulesView from './views/DistributionRulesView.vue';
import DistributionDistributorsView from './views/DistributionDistributorsView.vue';
import DistributionDetailView from './views/DistributionDetailView.vue';
import DistributionCommissionsView from './views/DistributionCommissionsView.vue';
import DistributionWithdrawalsView from './views/DistributionWithdrawalsView.vue';
import DistributionStatesView from './views/DistributionStatesView.vue';
import DecorationPagesView from './views/DecorationPagesView.vue';
import DecorationEditorView from './views/DecorationEditorView.vue';
import DecorationPreviewView from './views/DecorationPreviewView.vue';
import DecorationNavView from './views/DecorationNavView.vue';
import DecorationThemeView from './views/DecorationThemeView.vue';
import DecorationShopView from './views/DecorationShopView.vue';
import DecorationTermsView from './views/DecorationTermsView.vue';
import DecorationConsentsView from './views/DecorationConsentsView.vue';
import DecorationStatesView from './views/DecorationStatesView.vue';
import MarketingLevelsView from './views/MarketingLevelsView.vue';
import MarketingPointsRuleView from './views/MarketingPointsRuleView.vue';
import MarketingExchangeGoodsView from './views/MarketingExchangeGoodsView.vue';
import MarketingExchangesView from './views/MarketingExchangesView.vue';
import MarketingCouponsView from './views/MarketingCouponsView.vue';
import MarketingCouponGrantsView from './views/MarketingCouponGrantsView.vue';
import MarketingAdsView from './views/MarketingAdsView.vue';
import MarketingCommunityListView from './views/MarketingCommunityListView.vue';
import MarketingCommunityDetailView from './views/MarketingCommunityDetailView.vue';
import MarketingStatesView from './views/MarketingStatesView.vue';
import AnalyticsOverviewView from './views/AnalyticsOverviewView.vue';
import AnalyticsGoodsView from './views/AnalyticsGoodsView.vue';
import AnalyticsDistributorsView from './views/AnalyticsDistributorsView.vue';
import AnalyticsUsersView from './views/AnalyticsUsersView.vue';
import AnalyticsExportsView from './views/AnalyticsExportsView.vue';
import AnalyticsScopesView from './views/AnalyticsScopesView.vue';
import AnalyticsStatesView from './views/AnalyticsStatesView.vue';
import ChangePasswordModal from './components/settings/ChangePasswordModal.vue';
import { navigate, route } from './router';
import { clearSessionLocal, openChangePassword, session } from './stores/session';
import { showToast, toastState } from './stores/toast';
import { formatShortTime } from './utils/format';
import { isInventoryPath, requiredInventoryPermission } from './utils/inventory';
import { onForbidden, onPasswordChangeRequired, onUnauthorized, type ApiClientError } from './api/client';

const nowLabel = ref(formatShortTime(new Date().toISOString()));
setInterval(() => {
  nowLabel.value = formatShortTime(new Date().toISOString());
}, 30000);

onForbidden((err: ApiClientError, apiPath: string, requiredPermission?: string) => {
  if (route.path === '/admin/403' || route.path === '/admin/login' || !session.isAuthenticated) return;
  const currentQs = window.location.hash.split('?')[1] || '';
  const latestFrom = currentQs ? `${route.path}?${currentQs}` : route.fullKey;
  navigate('/admin/403', {
    perm: requiredPermission || '',
    message: err.message,
    code: err.code,
    api: apiPath,
    from: latestFrom,
  }, { replace: true });
});

onUnauthorized((err: ApiClientError) => {
  if (route.path === '/admin/login' || !session.token) return;
  const redirect = route.fullKey;
  clearSessionLocal();
  navigate('/admin/login', {
    redirect,
    reason: err.code === 'SESSION_EXPIRED' ? 'session_expired' : 'unauthorized',
    code: err.code,
  }, { replace: true });
  showToast(err.code === 'SESSION_EXPIRED' ? '会话已过期（8 小时到期或闲置 30 分钟），请重新登录' : '登录状态已失效，请重新登录');
});

onPasswordChangeRequired(() => {
  if (!session.isAuthenticated) return;
  openChangePassword(true, route.path === '/admin/login' ? '/admin/product' : route.fullKey);
});

watch(
  () => `${route.fullKey}|${session.token ? '1' : '0'}`,
  () => {
    if (!session.isAuthenticated && route.path !== '/admin/login') {
      navigate('/admin/login', { redirect: route.fullKey, code: 'UNAUTHORIZED' }, { replace: true });
    }
  },
  { immediate: true },
);

const viewKey = computed(() => {
  if (isInventoryPath(route.path)) {
    return `${route.path}|${route.query.id || ''}|${route.query.mode || ''}|${session.roleKey}`;
  }
  if (route.path.startsWith('/admin/user')) {
    return `${route.path}|${route.query.id || ''}|${session.roleKey}`;
  }
  if (route.path.startsWith('/admin/order') || route.path.startsWith('/admin/after-sale')) {
    return `${route.path}|${route.query.id || ''}|${session.roleKey}`;
  }
  if (route.path.startsWith('/admin/distribution')) {
    return `${route.path}|${route.query.id || route.query.code || ''}|${route.query.tab || ''}|${session.roleKey}`;
  }
  if (route.path.startsWith('/admin/decoration')) {
    return `${route.path}|${route.query.id || ''}|${session.roleKey}`;
  }
  if (route.path.startsWith('/admin/marketing')) {
    return `${route.path}|${route.query.id || ''}|${route.query.type || ''}|${session.roleKey}`;
  }
  return `${route.path}|${session.roleKey}`;
});

function requiredUserPermission(path: string): string | null {
  if (path === '/admin/user' || path.startsWith('/admin/user/')) return 'user:read';
  return null;
}

function requiredOrderPermission(path: string): string | null {
  if (path === '/admin/order' || path.startsWith('/admin/order/') || path === '/admin/after-sale' || path.startsWith('/admin/after-sale/')) {
    return 'order:read';
  }
  return null;
}

function requiredDistributionPermission(path: string): string | null {
  return path === '/admin/distribution' || path.startsWith('/admin/distribution/') ? 'distribution:read' : null;
}

function requiredDecorationPermission(path: string): string | null {
  return path === '/admin/decoration' || path.startsWith('/admin/decoration/') ? 'decoration:read' : null;
}

function requiredMarketingPermission(path: string): string | null {
  return path === '/admin/marketing' || path.startsWith('/admin/marketing/') ? 'marketing:read' : null;
}

function requiredAssetPermission(path: string): string | null {
  return path === '/admin/assets/upload' ? 'asset:upload' : null;
}

function requiredPlatformPermission(path: string): string | null {
  return path === '/admin/settings/platform' ? 'platform:read' : null;
}

const routeDeniedPermission = computed(() => {
  if (!session.isAuthenticated || session.mustChangePassword) return null;
  const perm = requiredInventoryPermission(route.path, route.query) || requiredUserPermission(route.path) || requiredOrderPermission(route.path) || requiredDistributionPermission(route.path) || requiredDecorationPermission(route.path) || requiredMarketingPermission(route.path) || requiredAssetPermission(route.path) || requiredPlatformPermission(route.path);
  if (!perm || route.path === '/admin/403') return null;
  return session.hasPermission(perm) ? null : perm;
});

watch(
  () => `${route.fullKey}|${session.roleKey}|${session.mustChangePassword}`,
  () => {
    const denied = routeDeniedPermission.value;
    if (denied && route.path !== '/admin/403') {
      navigate('/admin/403', {
        perm: denied,
        message: route.path.startsWith('/admin/user')
          ? `当前角色缺少 ${denied} 权限，无法访问用户管理页面。`
          : route.path.startsWith('/admin/order') || route.path.startsWith('/admin/after-sale')
            ? `当前角色缺少 ${denied} 权限，无法访问订单与售后页面。`
            : route.path.startsWith('/admin/distribution')
              ? `当前角色缺少 ${denied} 权限，无法访问分销管理页面。`
              : route.path.startsWith('/admin/decoration')
                ? `当前角色缺少 ${denied} 权限，无法访问店铺装修页面。`
                : route.path.startsWith('/admin/marketing')
                  ? `当前角色缺少 ${denied} 权限，无法访问营销管理页面。`
                  : denied === 'asset:upload'
                    ? `当前角色缺少 ${denied} 权限，无法访问素材上传页面。`
                    : denied === 'platform:read'
                      ? '当前角色缺少 platform:read 权限，无法访问平台参数配置页面。'
                      : `当前角色缺少 ${denied} 权限，无法访问该库存页面。`,
        from: route.fullKey,
      }, { replace: true });
    }
  },
  { immediate: true },
);

const activeView = computed(() => {
  if (route.path === '/admin/403' || routeDeniedPermission.value) return ForbiddenView;
  if (route.path === '/admin/category') return CategoryView;
  if (route.path === '/admin/product') return ProductListView;
  if (route.path === '/admin/product/edit') return ProductEditView;
  if (route.path === '/admin/inventory') return InventoryBalanceView;
  if (route.path === '/admin/inventory/in') return StockInListView;
  if (route.path === '/admin/inventory/in/new') return StockInEditView;
  if (route.path === '/admin/inventory/out') return StockOutListView;
  if (route.path === '/admin/inventory/out/new') return StockOutEditView;
  if (route.path === '/admin/inventory/stocktake') return StocktakeListView;
  if (route.path.startsWith('/admin/inventory/stocktake/')) return StocktakeEntryView;
  if (route.path === '/admin/inventory/ledger') return InventoryLedgerView;
  if (route.path === '/admin/inventory/states') return InventoryStatesView;
  if (route.path === '/admin/assets') return AssetCenterView;
  if (route.path === '/admin/assets/upload') return AssetUploadView;
  if (route.path === '/admin/settings/account') return SettingsAccountView;
  if (route.path === '/admin/settings/role') return SettingsRoleView;
  if (route.path === '/admin/settings/log') return SettingsLogView;
  if (route.path === '/admin/settings/platform') return PlatformSettingsView;
  if (route.path === '/admin/user') return UserListView;
  if (route.path === '/admin/user/detail') return UserDetailView;
  if (route.path === '/admin/order') return OrderListView;
  if (route.path === '/admin/order/detail') return OrderDetailView;
  if (route.path === '/admin/after-sale') return AfterSaleListView;
  if (route.path === '/admin/after-sale/detail') return AfterSaleDetailView;
  if (route.path === '/admin/distribution/rules') return DistributionRulesView;
  if (route.path === '/admin/distribution') return DistributionDistributorsView;
  if (route.path === '/admin/distribution/detail') return DistributionDetailView;
  if (route.path === '/admin/distribution/commissions') return DistributionCommissionsView;
  if (route.path === '/admin/distribution/withdrawals') return DistributionWithdrawalsView;
  if (route.path === '/admin/distribution/states') return DistributionStatesView;
  if (route.path === '/admin/decoration') return DecorationPagesView;
  if (route.path === '/admin/decoration/edit') return DecorationEditorView;
  if (route.path === '/admin/decoration/preview') return DecorationPreviewView;
  if (route.path === '/admin/decoration/nav') return DecorationNavView;
  if (route.path === '/admin/decoration/theme') return DecorationThemeView;
  if (route.path === '/admin/decoration/shop') return DecorationShopView;
  if (route.path === '/admin/decoration/terms') return DecorationTermsView;
  if (route.path === '/admin/decoration/consents') return DecorationConsentsView;
  if (route.path === '/admin/decoration/states') return DecorationStatesView;
  if (route.path === '/admin/marketing/levels') return MarketingLevelsView;
  if (route.path === '/admin/marketing/points') return MarketingPointsRuleView;
  if (route.path === '/admin/marketing/exchange-goods') return MarketingExchangeGoodsView;
  if (route.path === '/admin/marketing/exchanges') return MarketingExchangesView;
  if (route.path === '/admin/marketing/coupons') return MarketingCouponsView;
  if (route.path === '/admin/marketing/coupon-grants') return MarketingCouponGrantsView;
  if (route.path === '/admin/marketing/ads') return MarketingAdsView;
  if (route.path === '/admin/marketing/community') return MarketingCommunityListView;
  if (route.path === '/admin/marketing/community/detail') return MarketingCommunityDetailView;
  if (route.path === '/admin/marketing/states') return MarketingStatesView;
  if (route.path === '/admin/analytics' || route.path === '/admin/analytics/overview') return AnalyticsOverviewView;
  if (route.path === '/admin/analytics/goods') return AnalyticsGoodsView;
  if (route.path === '/admin/analytics/distributors') return AnalyticsDistributorsView;
  if (route.path === '/admin/analytics/users') return AnalyticsUsersView;
  if (route.path === '/admin/analytics/exports') return AnalyticsExportsView;
  if (route.path === '/admin/analytics/scopes') return AnalyticsScopesView;
  if (route.path === '/admin/analytics/states') return AnalyticsStatesView;
  return ProductListView;
});

const inInventory = computed(() =>
  isInventoryPath(route.path) ||
  (route.path === '/admin/403' && Boolean(route.query.perm?.startsWith('inventory:') || route.query.from?.startsWith('/admin/inventory'))),
);

const inUser = computed(() => route.path.startsWith('/admin/user'));
const inOrder = computed(() =>
  route.path.startsWith('/admin/order') ||
  route.path.startsWith('/admin/after-sale') ||
  (route.path === '/admin/403' && (route.query.perm?.startsWith('order:') || route.query.from?.startsWith('/admin/order') || route.query.from?.startsWith('/admin/after-sale'))),
);

const inDist = computed(() =>
  route.path.startsWith('/admin/distribution') ||
  (route.path === '/admin/403' && (route.query.perm?.startsWith('distribution:') || route.query.from?.startsWith('/admin/distribution'))),
);

const inDeco = computed(() =>
  route.path.startsWith('/admin/decoration') ||
  (route.path === '/admin/403' && (route.query.perm?.startsWith('decoration:') || route.query.perm === 'shop:manage' || route.query.from?.startsWith('/admin/decoration'))),
);

const inMarketing = computed(() =>
  route.path.startsWith('/admin/marketing') ||
  (route.path === '/admin/403' && (route.query.perm?.startsWith('marketing:') || route.query.from?.startsWith('/admin/marketing'))),
);

const inAnalytics = computed(() =>
  route.path.startsWith('/admin/analytics') ||
  (route.path === '/admin/403' && (route.query.perm?.startsWith('analytics:') || route.query.from?.startsWith('/admin/analytics') || route.query.api?.startsWith('/admin/analytics'))),
);

const sectionLabel = computed(() => {
  if (inAnalytics.value) return '数据分析';
  if (inMarketing.value) return '营销';
  if (inDeco.value) return '装修';
  if (inDist.value) return '分销';
  if (inOrder.value) return '订单';
  if (inUser.value) return '用户';
  if (inInventory.value) return '库存';
  if (route.path.startsWith('/admin/assets')) return '素材';
  if (route.path.startsWith('/admin/settings') || route.path === '/admin/403' && route.query.perm === 'role:write') return '设置';
  return '商品';
});

const crumb = computed(() => {
  if (route.path === '/admin/403' && route.query.from?.startsWith('/admin/analytics')) return '无权限';
  if (route.path === '/admin/analytics' || route.path === '/admin/analytics/overview') return '经营总览';
  if (route.path === '/admin/analytics/goods') return '商品与分类分析';
  if (route.path === '/admin/analytics/distributors') return '分销分析';
  if (route.path === '/admin/analytics/users') return '用户分析';
  if (route.path === '/admin/analytics/exports') return '导出中心';
  if (route.path === '/admin/analytics/scopes') return '数据范围设置';
  if (route.path === '/admin/analytics/states') return '批次状态与对账';
  if (route.path === '/admin/category') return '分类管理';
  if (route.path === '/admin/product/edit') return '商品编辑';
  if (route.path === '/admin/403') return '无权限';
  if (route.path === '/admin/inventory') return '库存台账';
  if (route.path === '/admin/inventory/in') return '入库单';
  if (route.path === '/admin/inventory/in/new') return '新建 / 编辑入库单';
  if (route.path === '/admin/inventory/out') return '出库单';
  if (route.path === '/admin/inventory/out/new') return '新建 / 编辑出库单';
  if (route.path === '/admin/inventory/stocktake') return '盘点单';
  if (route.path.startsWith('/admin/inventory/stocktake/')) return '盘点录入';
  if (route.path === '/admin/inventory/ledger') return '库存流水';
  if (route.path === '/admin/inventory/states') return '异常与边界态';
  if (route.path === '/admin/assets') return route.query.view === 'list' ? '素材列表' : '素材中心';
  if (route.path === '/admin/assets/upload') return '上传素材';
  if (route.path === '/admin/settings/account') return '子账号';
  if (route.path === '/admin/settings/role') return '角色与权限';
  if (route.path === '/admin/settings/log') return '操作日志';
  if (route.path === '/admin/settings/platform') return '平台参数';
  if (route.path === '/admin/user') return '用户列表';
  if (route.path === '/admin/user/detail') return '用户详情';
  if (route.path === '/admin/order') return '订单列表';
  if (route.path === '/admin/order/detail') return '订单详情';
  if (route.path === '/admin/after-sale') return '售后列表';
  if (route.path === '/admin/after-sale/detail') return '售后详情';
  if (route.path === '/admin/distribution/rules') return '佣金配置';
  if (route.path === '/admin/distribution') return '分销员';
  if (route.path === '/admin/distribution/detail') return '分销员详情';
  if (route.path === '/admin/distribution/commissions') return route.query.tab === 'settlements' ? '结算记录' : '佣金流水';
  if (route.path === '/admin/distribution/withdrawals') return '提现审核';
  if (route.path === '/admin/distribution/states') return '异常与冲突处理';
  if (route.path === '/admin/decoration') return '微页面';
  if (route.path === '/admin/decoration/edit') return '微页面编辑器';
  if (route.path === '/admin/decoration/preview') return '页面预览';
  if (route.path === '/admin/decoration/nav') return '底部导航';
  if (route.path === '/admin/decoration/theme') return '主题';
  if (route.path === '/admin/decoration/shop') return '店铺信息';
  if (route.path === '/admin/decoration/terms') return '条款与隐私';
  if (route.path === '/admin/decoration/consents') return '同意记录';
  if (route.path === '/admin/decoration/states') return '异常与边界态';
  if (route.path === '/admin/marketing/levels') return '会员等级';
  if (route.path === '/admin/marketing/points') return '积分规则';
  if (route.path === '/admin/marketing/exchange-goods') return '兑换商品';
  if (route.path === '/admin/marketing/exchanges') return '兑换记录';
  if (route.path === '/admin/marketing/coupons') return '优惠券模板';
  if (route.path === '/admin/marketing/coupon-grants') return '发放与领取';
  if (route.path === '/admin/marketing/ads') return '弹窗广告';
  if (route.path === '/admin/marketing/community') return '社区审核';
  if (route.path === '/admin/marketing/community/detail') return route.query.type === 'comment' ? '评论审核详情' : '主题审核详情';
  if (route.path === '/admin/marketing/states') return '营销边界说明';
  return '商品列表';
});

async function onLogout(): Promise<void> {
  await session.logout();
  showToast('已退出登录，会话立即失效');
  navigate('/admin/login', {}, { replace: true });
}

function activeInventoryTab(path: string): boolean {
  if (path === '/admin/inventory') return route.path === path;
  return route.path === path || route.path.startsWith(`${path}/`);
}

const inSettings = computed(() => route.path.startsWith('/admin/settings/'));
const marketingMenuOpen = ref(inMarketing.value);
watch(
  () => route.path,
  (path) => { if (path.startsWith('/admin/marketing')) marketingMenuOpen.value = true; },
);
</script>

<template>
  <LoginView v-if="route.path === '/admin/login' || !session.isAuthenticated" />

  <div v-else class="admin-layout">
    <aside class="sidebar">
      <div class="brand">
        <div class="brand-mark">HP</div>
        <div>
          <div class="brand-name">HOPE 商城</div>
          <div class="brand-sub">管理后台 · {{ sectionLabel }}</div>
        </div>
      </div>

      <div class="side-nav-scroll">
      <div class="nav-label">数据分析（07）</div>
      <button type="button" class="nav-item is-sub" :class="{ 'is-active': route.path.startsWith('/admin/analytics') && route.path !== '/admin/analytics/exports' }" data-testid="nav-analytics" @click="navigate('/admin/analytics/overview')">
        <Icon name="grid" :size="15" />数据分析看板
      </button>
      <button type="button" class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/analytics/exports' }" data-testid="nav-analytics-exports" @click="navigate('/admin/analytics/exports')">
        <Icon name="upload" :size="15" />导出中心
      </button>

      <template v-if="session.canMarketingRead || inMarketing">
        <div class="nav-label">营销（10）</div>
        <button type="button" class="nav-item is-sub" :class="{ 'is-active': inMarketing && !marketingMenuOpen }" data-testid="nav-marketing-toggle" @click="marketingMenuOpen = !marketingMenuOpen">
          <Icon name="tag" :size="15" />营销管理<span class="nav-tail">{{ marketingMenuOpen ? '收起' : '展开' }}</span>
        </button>
        <template v-if="marketingMenuOpen">
          <button type="button" class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/marketing/levels' }" data-testid="nav-mkt-levels" @click="navigate('/admin/marketing/levels')"><Icon name="user" :size="15" />会员等级</button>
          <button type="button" class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/marketing/points' }" data-testid="nav-mkt-points" @click="navigate('/admin/marketing/points')"><Icon name="wallet" :size="15" />积分规则</button>
          <button type="button" class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/marketing/exchange-goods' }" data-testid="nav-mkt-goods" @click="navigate('/admin/marketing/exchange-goods')"><Icon name="bag" :size="15" />兑换商品</button>
          <button type="button" class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/marketing/exchanges' }" data-testid="nav-mkt-exorders" @click="navigate('/admin/marketing/exchanges')"><Icon name="list" :size="15" />兑换记录</button>
          <button type="button" class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/marketing/coupons' || route.path === '/admin/marketing/coupon-grants' }" data-testid="nav-mkt-coupons" @click="navigate('/admin/marketing/coupons')"><Icon name="tag" :size="15" />优惠券与发放</button>
          <button type="button" class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/marketing/ads' }" data-testid="nav-mkt-ads" @click="navigate('/admin/marketing/ads')"><Icon name="img" :size="15" />弹窗广告</button>
          <button type="button" class="nav-item is-sub" :class="{ 'is-active': route.path.startsWith('/admin/marketing/community') }" data-testid="nav-mkt-community" @click="navigate('/admin/marketing/community')"><Icon name="shield" :size="15" />社区审核</button>
          <button type="button" class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/marketing/states' }" data-testid="nav-mkt-states" @click="navigate('/admin/marketing/states')"><Icon name="alert" :size="15" />异常与未开放说明</button>
        </template>
      </template>

      <template v-if="session.canInventoryRead">
        <div class="nav-label">库存（08）</div>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/inventory' }" data-testid="nav-balance" @click="navigate('/admin/inventory')">
          <Icon name="box" :size="15" />库存台账
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': activeInventoryTab('/admin/inventory/in') }" data-testid="nav-stock-in" @click="navigate('/admin/inventory/in')">
          <Icon name="in" :size="15" />入库单
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': activeInventoryTab('/admin/inventory/out') }" data-testid="nav-stock-out" @click="navigate('/admin/inventory/out')">
          <Icon name="out" :size="15" />出库单
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': activeInventoryTab('/admin/inventory/stocktake') }" data-testid="nav-stocktake" @click="navigate('/admin/inventory/stocktake')">
          <Icon name="doc" :size="15" />盘点单
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/inventory/ledger' }" data-testid="nav-ledger" @click="navigate('/admin/inventory/ledger')">
          <Icon name="clock" :size="15" />库存流水
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/inventory/states' }" @click="navigate('/admin/inventory/states')">
          <Icon name="alert" :size="15" />异常与边界态
        </button>
      </template>

      <div class="nav-label">商品</div>
      <button
        class="nav-item is-sub"
        :class="{ 'is-active': route.path === '/admin/product' || route.path === '/admin/product/edit' }"
        @click="navigate('list')"
      >
        <Icon name="bag" :size="15" />商品列表
      </button>
      <button
        class="nav-item is-sub"
        :class="{ 'is-active': route.path === '/admin/category' }"
        @click="navigate('cat')"
      >
        <Icon name="grid" :size="15" />分类管理
      </button>

      <template v-if="session.canAssetRead">
        <div class="nav-label">素材（05）</div>
        <button
          class="nav-item"
          :class="{ 'is-active': route.path === '/admin/assets' || route.path === '/admin/assets/upload' }"
          data-testid="nav-assets"
          @click="navigate('/admin/assets')"
        >
          <Icon name="img" :size="15" />素材中心
        </button>
        <button
          v-if="session.canAssetUpload"
          class="nav-item is-sub"
          :class="{ 'is-active': route.path === '/admin/assets/upload' }"
          data-testid="nav-asset-upload"
          @click="navigate('/admin/assets/upload')"
        >
          <Icon name="upload" :size="15" />上传队列
        </button>
      </template>

      <template v-if="session.canUserRead">
        <div class="nav-label">用户（02）</div>
        <button
          class="nav-item is-sub"
          :class="{ 'is-active': route.path.startsWith('/admin/user') }"
          data-testid="nav-users"
          @click="navigate('/admin/user')"
        >
          <Icon name="user" :size="15" />用户列表
        </button>
      </template>

      <div class="nav-label">设置（09）</div>
      <button
        class="nav-item is-sub"
        :class="{ 'is-active': route.path === '/admin/settings/account' }"
        data-testid="nav-settings-account"
        @click="navigate('/admin/settings/account')"
      >
        <Icon name="user" :size="15" />子账号
      </button>
      <button
        class="nav-item is-sub"
        :class="{ 'is-active': route.path === '/admin/settings/role' }"
        data-testid="nav-settings-role"
        @click="navigate('/admin/settings/role')"
      >
        <Icon name="shield" :size="15" />角色与权限
      </button>
      <button
        class="nav-item is-sub"
        :class="{ 'is-active': route.path === '/admin/settings/log' }"
        data-testid="nav-settings-log"
        @click="navigate('/admin/settings/log')"
      >
        <Icon name="list" :size="15" />操作日志
      </button>
      <button
        v-if="session.canPlatformRead"
        class="nav-item is-sub"
        :class="{ 'is-active': route.path === '/admin/settings/platform' }"
        data-testid="nav-settings-platform"
        @click="navigate('/admin/settings/platform')"
      >
        <Icon name="shield" :size="15" />平台参数
      </button>

      <template v-if="session.canOrderRead">
        <div class="nav-label">订单（03）</div>
        <button
          class="nav-item is-sub"
          :class="{ 'is-active': route.path === '/admin/order' || route.path === '/admin/order/detail' }"
          data-testid="nav-orders"
          @click="navigate('/admin/order')"
        >
          <Icon name="doc" :size="15" />订单列表
        </button>
        <button
          class="nav-item is-sub"
          :class="{ 'is-active': route.path === '/admin/after-sale' || route.path === '/admin/after-sale/detail' }"
          data-testid="nav-after-sales"
          @click="navigate('/admin/after-sale')"
        >
          <Icon name="refresh" :size="15" />售后管理
        </button>
      </template>

      <template v-if="session.canDistRead">
        <div class="nav-label">分销（04）</div>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/distribution/rules' }" data-testid="nav-dist-rules" @click="navigate('/admin/distribution/rules')">
          <Icon name="tag" :size="15" />佣金配置
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/distribution' || route.path === '/admin/distribution/detail' }" data-testid="nav-distributors" @click="navigate('/admin/distribution')">
          <Icon name="user" :size="15" />分销员
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/distribution/commissions' }" data-testid="nav-dist-commissions" @click="navigate('/admin/distribution/commissions')">
          <Icon name="wallet" :size="15" />佣金与结算
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/distribution/withdrawals' }" data-testid="nav-dist-withdrawals" @click="navigate('/admin/distribution/withdrawals')">
          <Icon name="doc" :size="15" />提现审核
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/distribution/states' }" data-testid="nav-dist-states" @click="navigate('/admin/distribution/states')">
          <Icon name="shield" :size="15" />异常与冲突处理
        </button>
      </template>

      <template v-if="session.canDecorationRead">
        <div class="nav-label">装修（06）</div>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/decoration' || route.path === '/admin/decoration/edit' || route.path === '/admin/decoration/preview' }" data-testid="nav-dec-pages" @click="navigate('/admin/decoration')">
          <Icon name="home" :size="15" />微页面
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/decoration/nav' }" data-testid="nav-dec-nav" @click="navigate('/admin/decoration/nav')">
          <Icon name="grid" :size="15" />底部导航
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/decoration/theme' }" data-testid="nav-dec-theme" @click="navigate('/admin/decoration/theme')">
          <Icon name="tag" :size="15" />主题
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/decoration/shop' }" data-testid="nav-dec-shop" @click="navigate('/admin/decoration/shop')">
          <Icon name="shop" :size="15" />店铺信息
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/decoration/terms' }" data-testid="nav-dec-terms" @click="navigate('/admin/decoration/terms')">
          <Icon name="doc" :size="15" />条款与隐私
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/decoration/consents' }" data-testid="nav-dec-consents" @click="navigate('/admin/decoration/consents')">
          <Icon name="list" :size="15" />同意记录
        </button>
        <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/decoration/states' }" data-testid="nav-dec-states" @click="navigate('/admin/decoration/states')">
          <Icon name="shield" :size="15" />异常与边界态
        </button>
      </template>
      </div>

      <div class="side-foot">
        <div class="side-profile" style="display:flex;align-items:center;gap:8px">
          <div class="avatar">{{ session.role.avatar }}</div>
          <div>
            <div class="side-name">{{ session.user?.name }}</div>
            <div class="side-role">{{ session.role.roleLabel }} · {{ session.user?.phone_masked }}</div>
          </div>
        </div>
        <div style="display:flex;gap:6px;margin-top:10px">
          <button type="button" class="btn btn-sm btn-secondary" style="flex:1" data-testid="open-change-password" @click="openChangePassword(false)">
            修改密码
          </button>
          <button type="button" class="btn btn-sm btn-secondary" style="flex:1" data-testid="logout-btn" @click="onLogout">
            退出登录
          </button>
        </div>
      </div>
    </aside>

    <div class="admin-main">
      <header class="admin-top">
        <div class="crumb"><span>{{ sectionLabel }}</span><span class="sep">/</span><b>{{ crumb }}</b></div>
        <div class="top-right">
          <span v-if="inAnalytics" class="chip chip-blue">07 数据分析 · T+1 02:30 · 口径可追溯</span>
          <span v-else-if="inMarketing" class="chip chip-blue">10 营销 · 先审后发 / 券不叠加 / 幂等防重</span>
          <span v-else-if="inDeco" class="chip chip-blue">06 装修 · 草稿与线上分离 · 保留 5 版</span>
          <span v-else-if="inDist" class="chip chip-blue">04 分销 · 两级关系 · 自购不计佣</span>
          <span v-else-if="inOrder" class="chip chip-blue">03 订单 · 手机号脱敏</span>
          <span v-else-if="inUser" class="chip chip-blue">手机号默认脱敏</span>
          <span v-else-if="inInventory" class="chip chip-green">单仓 · 默认仓</span>
          <span v-else-if="inSettings" class="chip chip-blue">09 设置 · 真实会话</span>
          <span v-else class="chip chip-blue">09 会话已联通</span>
          <a class="top-chip" href="http://localhost:5174/" target="_blank" rel="noopener" title="打开小程序 375 模拟预览">
            <Icon name="shop" :size="12" />小程序预览（5174）
          </a>
          <span class="top-chip"><Icon name="clock" :size="12" />8 小时会话 · 30 分钟闲置失效</span>
          <span class="num">{{ nowLabel }}</span>
          <div class="avatar">{{ session.role.avatar }}</div>
        </div>
      </header>

      <main style="flex:1">
        <component :is="activeView" :key="viewKey" />
      </main>
    </div>
  </div>

  <ChangePasswordModal />
  <div class="toast" :class="{ 'is-show': toastState.visible }" role="status" aria-live="polite">{{ toastState.message }}</div>
</template>
