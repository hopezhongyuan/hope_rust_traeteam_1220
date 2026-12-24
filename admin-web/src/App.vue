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
import { navigate, route } from './router';
import { ROLE_PRESETS, session } from './stores/session';
import { showToast, toastState } from './stores/toast';
import { formatShortTime } from './utils/format';
import { isInventoryPath, requiredInventoryPermission } from './utils/inventory';
import { onForbidden, type ApiClientError } from './api/client';

const nowLabel = ref(formatShortTime(new Date().toISOString()));
setInterval(() => {
  nowLabel.value = formatShortTime(new Date().toISOString());
}, 30000);

onForbidden((err: ApiClientError, apiPath: string, requiredPermission?: string) => {
  if (route.path === '/admin/403') return;
  navigate('/admin/403', {
    perm: requiredPermission || '',
    message: err.message,
    code: err.code,
    api: apiPath,
    from: route.path,
  }, { replace: true });
});

const viewKey = computed(() => {
  if (isInventoryPath(route.path)) {
    return `${route.path}|${route.query.id || ''}|${route.query.mode || ''}|${session.roleKey}`;
  }
  // 商品编辑自保存后会 replace 路由 id（内部已用 loadedRouteId 去重），不可因 key 变化重挂载表单。
  return `${route.path}|${session.roleKey}`;
});

const routeDeniedPermission = computed(() => {
  const perm = requiredInventoryPermission(route.path, route.query);
  if (!perm || route.path === '/admin/403') return null;
  return session.hasPermission(perm) ? null : perm;
});

watch(
  () => `${route.fullKey}|${session.roleKey}`,
  () => {
    const denied = routeDeniedPermission.value;
    if (denied && route.path !== '/admin/403') {
      navigate('/admin/403', {
        perm: denied,
        message: `当前角色缺少 ${denied} 权限，无法访问该库存页面。`,
        from: route.path,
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
  return ProductListView;
});

const inInventory = computed(() =>
  isInventoryPath(route.path) ||
  (route.path === '/admin/403' && Boolean(route.query.perm?.startsWith('inventory:') || route.query.from?.startsWith('/admin/inventory'))),
);

const crumb = computed(() => {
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
  return '商品列表';
});

const currentRoleLabel = computed(() => session.role.roleLabel);

watch(
  () => session.roleKey,
  () => {
    showToast(`已切换身份：${session.role.name}（${currentRoleLabel.value}）`);
  },
);

function pendingModule(label: string, code: string): void {
  showToast(`${label}属模块 ${code}，本期前端页面未联通，入口仅作占位`);
}

function activeInventoryTab(path: string): boolean {
  if (path === '/admin/inventory') return route.path === path;
  return route.path === path || route.path.startsWith(`${path}/`);
}
</script>

<template>
  <div class="admin-layout">
    <aside class="sidebar">
      <div class="brand">
        <div class="brand-mark">HP</div>
        <div>
          <div class="brand-name">HOPE 商城</div>
          <div class="brand-sub">管理后台 · {{ inInventory ? '库存' : route.path.startsWith('/admin/assets') ? '素材' : '商品' }}</div>
        </div>
      </div>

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
      <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/403' }" @click="navigate('/admin/403', { perm: 'inventory:out', from: '/admin/inventory/out/new' })">
        <Icon name="lock" :size="15" />无权限页（403）
      </button>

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
        class="nav-item is-sub"
        :class="{ 'is-active': route.path === '/admin/assets/upload' }"
        data-testid="nav-asset-upload"
        @click="navigate('/admin/assets/upload')"
      >
        <Icon name="upload" :size="15" />上传队列
      </button>

      <div class="nav-label">经营（其他模块）</div>
      <button class="nav-item nav-pending" @click="pendingModule('工作台', '06')">
        <Icon name="home" :size="15" />工作台<span class="nav-tail">06</span>
      </button>
      <button class="nav-item nav-pending" @click="pendingModule('订单', '03')"><Icon name="doc" :size="15" />订单<span class="nav-tail">03</span></button>
      <button class="nav-item nav-pending" @click="pendingModule('售后', '02+')"><Icon name="refresh" :size="15" />售后<span class="nav-tail">02+</span></button>
      <button class="nav-item nav-pending" @click="pendingModule('分销', '04')"><Icon name="user" :size="15" />分销<span class="nav-tail">04</span></button>

      <div class="side-foot">
        <div class="side-profile">
          <div class="avatar">{{ session.role.avatar }}</div>
          <div>
            <div class="side-name">{{ session.role.name }}</div>
            <div class="side-role">{{ session.role.roleLabel }}</div>
          </div>
        </div>
        <select class="role-select" aria-label="切换本地适配角色" :value="session.roleKey" @change="session.setRole(($event.target as HTMLSelectElement).value)">
          <option v-for="r in ROLE_PRESETS" :key="r.key" :value="r.key">{{ r.name }} · {{ r.roleLabel }}</option>
        </select>
        <div class="field-hint" style="margin-top:6px">本地鉴权头适配（09 未上线）</div>
      </div>
    </aside>

    <div class="admin-main">
      <header class="admin-top">
        <div class="crumb"><span>{{ inInventory ? '库存' : route.path.startsWith('/admin/assets') ? '素材' : '商品' }}</span><span class="sep">/</span><b>{{ crumb }}</b></div>
        <div class="top-right">
          <span v-if="inInventory" class="chip chip-green">单仓 · 默认仓</span>
          <span v-else class="chip chip-blue">05 素材 / 08 库存已联通</span>
          <a class="top-chip" href="http://localhost:5174/" target="_blank" rel="noopener" title="打开小程序 375 模拟预览">
            <Icon name="shop" :size="12" />小程序预览（5174）
          </a>
          <span class="top-chip"><Icon name="clock" :size="12" />定时上下架</span>
          <span class="num">{{ nowLabel }}</span>
          <div class="avatar">{{ session.role.avatar }}</div>
        </div>
      </header>

      <main style="flex:1">
        <component :is="activeView" :key="viewKey" />
      </main>
    </div>

    <div class="toast" :class="{ 'is-show': toastState.visible }" role="status" aria-live="polite">{{ toastState.message }}</div>
  </div>
</template>
