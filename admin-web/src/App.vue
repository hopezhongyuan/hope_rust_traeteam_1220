<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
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
import SettingsSelfResetView from './views/SettingsSelfResetView.vue';
import UserListView from './views/UserListView.vue';
import UserDetailView from './views/UserDetailView.vue';
import UserTagListView from './views/UserTagListView.vue';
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
import PageTabs from './components/PageTabs.vue';
import RulePopover from './components/RulePopover.vue';
import OverviewView from './views/OverviewView.vue';
import ChangePasswordModal from './components/settings/ChangePasswordModal.vue';
import { navigate, route } from './router';
import { clearRestoreFailure, clearSessionLocal, getRestoreFailure, openChangePassword, session } from './stores/session';
import { classifyUnauthorized } from './utils/sessionExpiry';
import { showToast, toastState } from './stores/toast';
import { isInventoryPath, requiredInventoryPermission } from './utils/inventory';
import { onForbidden, onPasswordChangeRequired, onUnauthorized, type ApiClientError } from './api/client';
import { brandState, loadShopBrand, resetBrandState } from './stores/brand';
import {
  NAV_MODULES,
  OVERVIEW_PATH,
  OVERVIEW_PERMISSION,
  defaultLandingPath,
  internalNavTabs,
  isInternalPath,
  moduleForPath,
  tabMatchesPath,
  visibleModules,
  visibleTabsForModule,
  type NavModule,
} from './utils/navigation';
import { rulesForRoute } from './utils/pageRules';
import { isDecorationQaStatesEnabled } from './utils/decoration';
import {
  internalAccessState,
  resetInternalAccess,
  toggleInternalAccess,
} from './stores/internalAccess';

import { sanitizeMerchantMessage } from './utils/merchantError';
onForbidden((err: ApiClientError, apiPath: string, requiredPermission?: string) => {
  if (route.path === '/admin/403' || route.path === '/admin/login' || !session.isAuthenticated) return;
  const currentQs = window.location.hash.split('?')[1] || '';
  const latestFrom = currentQs ? `${route.path}?${currentQs}` : route.fullKey;
  navigate('/admin/403', {
    perm: requiredPermission || '',
    message: sanitizeMerchantMessage(err.message),
    code: err.code,
    api: apiPath,
    from: latestFrom,
  }, { replace: true });
});

onUnauthorized((err: ApiClientError) => {
  if (route.path === '/admin/login' || !session.token) return;
  const redirect = route.fullKey;
  const decision = classifyUnauthorized({ code: err.code, details: err.details as Record<string, unknown> | null });
  clearSessionLocal();
  navigate('/admin/login', {
    redirect,
    reason: decision.routeReason,
    code: err.code,
  }, { replace: true });
  showToast(decision.toast);
});

onPasswordChangeRequired(() => {
  if (!session.isAuthenticated) return;
  openChangePassword(true, route.path === '/admin/login' ? defaultLandingPath((code) => session.hasPermission(code)) : route.fullKey);
});

watch(
  () => `${route.fullKey}|${session.token ? '1' : '0'}`,
  () => {
    if (!session.isAuthenticated && route.path !== '/admin/login') {
      const failure = getRestoreFailure();
      const decision = classifyUnauthorized(failure);
      clearRestoreFailure();
      navigate('/admin/login', { redirect: route.fullKey, reason: decision.routeReason, code: failure?.code || 'UNAUTHORIZED' }, { replace: true });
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
  if (path === '/admin/user/tags' || path === '/admin/tags') return 'tag:read';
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
  if (path === '/admin/assets/upload') return 'asset:upload';
  if (path === '/admin/assets') return 'asset:read';
  return null;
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

const hasPerm = (code: string): boolean => session.hasPermission(code);

const activeModule = computed<NavModule | null>(() => {
  if (route.path === '/admin/403') {
    const fromPath = String(route.query.from || '').split('?')[0];
    const byFrom = fromPath ? moduleForPath(fromPath) : null;
    if (byFrom) return byFrom;
    const perm = String(route.query.perm || '');
    const apiPath = String(route.query.api || '');
    for (const mod of NAV_MODULES) {
      if (perm && mod.tabs.some((t) => t.permission === perm)) return mod;
      if (apiPath && mod.tabs.some((t) => apiPath.startsWith(t.path.replace('/admin/', '/admin/')) && t.key !== 'overview')) return mod;
    }
    return null;
  }
  return moduleForPath(route.path);
});

const sidebarEntries = computed(() => visibleModules(hasPerm));
const tabRowTabs = computed(() => (activeModule.value ? visibleTabsForModule(activeModule.value, hasPerm) : []));
const internalOn = computed(() => Boolean(session.isSuperAdmin) && internalAccessState.enabled);
const internalNavList = computed(() => (internalOn.value ? internalNavTabs(hasPerm) : []));

function specialPageLabel(path: string): string {
  if (path === '/admin/product/edit') return '商品编辑';
  if (path === '/admin/settings/self-reset') return '自助重置';
  if (path === '/admin/user/detail') return '用户详情';
  if (path === '/admin/order/detail') return '订单详情';
  if (path === '/admin/after-sale/detail') return '售后详情';
  if (path === '/admin/distribution/detail') return '分销员详情';
  if (path === '/admin/decoration/edit') return '微页面编辑器';
  if (path === '/admin/decoration/preview') return '页面预览';
  if (path === '/admin/marketing/community/detail') return route.query.type === 'comment' ? '评论审核详情' : '主题审核详情';
  if (path === '/admin/inventory/in/new') return route.query.id ? (route.query.mode === 'view' ? '入库单详情' : '编辑入库单') : '新建入库单';
  if (path === '/admin/inventory/out/new') return route.query.id ? (route.query.mode === 'view' ? '出库单详情' : '编辑出库单') : '新建出库单';
  if (path.startsWith('/admin/inventory/stocktake/') && path !== '/admin/inventory/stocktake') return '盘点录入';
  return '';
}

const pageLabel = computed(() => {
  if (route.path === '/admin/403') return '无权限';
  const special = specialPageLabel(route.path);
  if (special) return special;
  const mod = activeModule.value;
  const tab = mod?.tabs.find((t) => tabMatchesPath(t, route.path));
  if (tab) return tab.label;
  if (route.path === '/admin/assets') return '素材中心';
  if (route.path === '/admin/assets/upload') return '上传队列';
  return mod?.label || '管理后台';
});

// 面包屑与页签去重：多页签模块的面包屑显示模块名，当前页面由页签行高亮展示；详情与单页签页面显示页面名。
const crumb = computed(() => {
  if (route.path === '/admin/403') return '无权限';
  const special = specialPageLabel(route.path);
  if (special) return special;
  const mod = activeModule.value;
  if (mod && mod.tabs.filter((t) => !t.internal).length > 1) return mod.label;
  return pageLabel.value;
});

const sectionLabel = computed(() => activeModule.value?.label || '管理后台');
const ruleItems = computed(() => (route.path === '/admin/403' ? [] : rulesForRoute(route.path)));

watch(
  () => `${route.fullKey}|${session.roleKey}|${session.mustChangePassword}|${session.permissions.join(',')}`,
  () => {
    if (!session.isAuthenticated || session.mustChangePassword || route.path === '/admin/login') return;
    const internalRoute = isInternalPath(route.path) || route.path === '/admin/decoration/states';
    if (internalRoute && !(session.isSuperAdmin && internalAccessState.enabled)) {
      navigate('/admin/403', {
        message: session.isSuperAdmin
          ? '内部验收工具默认隐藏，请在侧边栏开启「内部验收」后进入。'
          : '该页面为内部验收工具，仅超级管理员可见。',
        from: route.fullKey,
      }, { replace: true });
      return;
    }
    const denied = routeDeniedPermission.value;
    if (denied && route.path !== '/admin/403') {
      navigate('/admin/403', {
        perm: denied,
        message: denied === 'tag:read'
          ? '当前账号没有查看用户标签的权限。'
          : route.path.startsWith('/admin/user')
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
                    : denied === 'asset:read'
                      ? `当前角色缺少 ${denied} 权限，无法访问素材中心页面。`
                      : denied === 'platform:read'
                        ? '当前账号没有查看平台参数的权限。'
                        : `当前角色缺少 ${denied} 权限，无法访问该库存页面。`,
        from: route.fullKey,
      }, { replace: true });
      return;
    }
    if (route.path === OVERVIEW_PATH && !session.hasPermission(OVERVIEW_PERMISSION)) {
      navigate(defaultLandingPath(hasPerm), {}, { replace: true });
    }
  },
  { immediate: true },
);

watch(
  () => [session.isAuthenticated, session.token],
  ([auth]) => {
    if (auth) void loadShopBrand(true);
    else resetBrandState();
  },
  { immediate: true },
);

watch(
  () => Boolean(session.isSuperAdmin),
  (superAdmin) => {
    if (!superAdmin) resetInternalAccess();
  },
  { immediate: true },
);

watch(
  () => [pageLabel.value, brandState.name, session.isAuthenticated, route.path],
  () => {
    if (!session.isAuthenticated || route.path === '/admin/login') return;
    const shop = brandState.name.trim();
    document.title = shop ? `${pageLabel.value} · ${shop} · 管理后台` : `${pageLabel.value} · 管理后台`;
  },
  { immediate: true },
);

onMounted(() => {
  if (session.isAuthenticated) void loadShopBrand(true);
});

onBeforeUnmount(() => {
  resetBrandState();
});

async function onLogout(): Promise<void> {
  await session.logout();
  resetBrandState();
  showToast('已退出登录，会话立即失效');
  navigate('/admin/login', {}, { replace: true });
}

function onSelectModule(mod: NavModule): void {
  const tabs = visibleTabsForModule(mod, hasPerm);
  if (tabs.length) navigate(tabs[0].path);
}

const brandLogoFailed = ref(false);
watch(() => brandState.logoUrl, () => { brandLogoFailed.value = false; });
const brandLogoOk = computed(() => Boolean(brandState.logoUrl) && !brandLogoFailed.value);
const brandDisplayName = computed(() => brandState.name.trim() || '管理后台');

const activeView = computed(() => {
  if (route.path === '/admin/403' || routeDeniedPermission.value) return ForbiddenView;
  if ((isInternalPath(route.path) || route.path === '/admin/decoration/states') && !internalOn.value) return ForbiddenView;
  if (route.path === '/admin/overview') return OverviewView;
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
  if (route.path === '/admin/settings/self-reset') return SettingsSelfResetView;
  if (route.path === '/admin/user/tags' || route.path === '/admin/tags') return UserTagListView;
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
  if (route.path === '/admin/decoration/states') return internalOn.value && isDecorationQaStatesEnabled(route.query) ? DecorationStatesView : DecorationPagesView;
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

</script>

<template>
  <LoginView v-if="route.path === '/admin/login' || !session.isAuthenticated" />

  <div v-else class="admin-layout">
    <aside class="sidebar" aria-label="一级菜单">
      <div class="brand" data-testid="sidebar-brand">
        <div class="brand-logo" :class="brandLogoOk ? 'actual' : 'fallback'" data-testid="brand-logo">
          <img v-if="brandLogoOk" :src="brandState.logoUrl" alt="" data-testid="brand-logo-img" @error="brandLogoFailed = true" />
          <Icon v-else name="shop" :size="18" />
        </div>
        <div class="brand-text">
          <div class="brand-name" :title="brandDisplayName" data-testid="brand-name">{{ brandDisplayName }}</div>
          <div class="brand-sub">管理后台</div>
        </div>
      </div>

      <nav class="side-nav side-nav-scroll" aria-label="主导航" data-testid="primary-nav">
        <button
          v-for="entry in sidebarEntries"
          :key="entry.module.key"
          type="button"
          class="nav-item"
          :class="{ 'is-active': activeModule?.key === entry.module.key }"
          :aria-current="activeModule?.key === entry.module.key ? 'page' : undefined"
          :data-testid="`nav-menu-${entry.module.key}`"
          :data-module="entry.module.key"
          @click="onSelectModule(entry.module)"
        >
          <Icon :name="entry.module.icon" :size="15" />
          <span>{{ entry.module.label }}</span>
        </button>

        <template v-if="session.isSuperAdmin">
          <div class="nav-internal-divider" aria-hidden="true"></div>
          <button
            type="button"
            class="nav-item nav-internal-toggle"
            :class="{ 'is-active': internalOn }"
            :aria-pressed="internalOn"
            data-testid="internal-access-toggle"
            @click="toggleInternalAccess"
          >
            <Icon name="shield" :size="15" />
            <span>内部验收</span>
            <span class="nav-internal-state">{{ internalOn ? '已开启' : '默认隐藏' }}</span>
          </button>
          <div v-if="internalOn" class="nav-internal-group" data-testid="internal-nav-group">
            <button
              v-for="tab in internalNavList"
              :key="tab.key"
              type="button"
              class="nav-subitem"
              :class="{ 'is-active': route.path === tab.path }"
              :data-testid="`nav-internal-${tab.key}`"
              @click="navigate(tab.path)"
            >
              <span>{{ tab.moduleLabel }} · {{ tab.label }}</span>
            </button>
          </div>
        </template>
      </nav>

      <div class="side-foot">
        <div class="side-profile">
          <div class="avatar">{{ session.role.avatar }}</div>
          <div style="min-width:0">
            <div class="side-name">{{ session.user?.name }}</div>
            <div class="side-role">{{ session.role.roleLabel }} · {{ session.user?.phone_masked }}</div>
          </div>
        </div>
        <div class="side-btns">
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
      <header class="admin-top" data-testid="admin-topbar">
        <div class="top-left">
          <div class="crumb" data-testid="breadcrumb" :title="sectionLabel">
            <b class="crumb-current">{{ crumb }}</b>
          </div>
          <RulePopover v-if="ruleItems.length" :key="route.fullKey" :items="ruleItems" :title="`${pageLabel} · 使用说明`" />
        </div>
        <div class="top-actions-wrap">
          <div id="admin-top-actions" class="top-actions" data-testid="top-actions"></div>
        </div>
      </header>

      <PageTabs
        v-if="activeModule && tabRowTabs.length"
        :key="activeModule.key"
        :module="activeModule"
        :tabs="tabRowTabs"
        :current-path="route.path"
      />

      <main class="admin-content">
        <component :is="activeView" :key="viewKey" />
      </main>
    </div>
  </div>

  <ChangePasswordModal />
  <div class="toast" :class="{ 'is-show': toastState.visible }" role="status" aria-live="polite">{{ toastState.message }}</div>
</template>
