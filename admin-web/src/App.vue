<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from './components/Icon.vue';
import CategoryView from './views/CategoryView.vue';
import ProductListView from './views/ProductListView.vue';
import ProductEditView from './views/ProductEditView.vue';
import ForbiddenView from './views/ForbiddenView.vue';
import AssetCenterView from './views/AssetCenterView.vue';
import AssetUploadView from './views/AssetUploadView.vue';
import { navigate, route } from './router';
import { ROLE_PRESETS, session } from './stores/session';
import { showToast, toastState } from './stores/toast';
import { formatShortTime } from './utils/format';
import { onForbidden, type ApiClientError } from './api/client';

const scheduledCountHint = ref<string>('定时上下架');
const nowLabel = ref(formatShortTime(new Date().toISOString()));

setInterval(() => {
  nowLabel.value = formatShortTime(new Date().toISOString());
}, 30000);

onForbidden((err: ApiClientError, apiPath: string) => {
  navigate('/admin/403', {
    message: err.message,
    code: err.code,
    api: apiPath,
    from: route.path,
  });
});

const activeView = computed(() => {
  if (route.path === '/admin/category') return CategoryView;
  if (route.path === '/admin/product') return ProductListView;
  if (route.path === '/admin/product/edit') return ProductEditView;
  if (route.path === '/admin/403') return ForbiddenView;
  if (route.path === '/admin/assets') return AssetCenterView;
  if (route.path === '/admin/assets/upload') return AssetUploadView;
  return ProductListView;
});

const crumb = computed(() => {
  if (route.path === '/admin/category') return '分类管理';
  if (route.path === '/admin/product/edit') return '商品编辑';
  if (route.path === '/admin/403') return '无权限';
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
  showToast(`${label}属模块 ${code}，本期未开发或未联通，入口仅作占位`);
}
</script>

<template>
  <div class="admin-layout">
    <aside class="sidebar">
      <div class="brand">
        <div class="brand-mark">HP</div>
        <div>
          <div class="brand-name">HOPE 商城</div>
          <div class="brand-sub">管理后台</div>
        </div>
      </div>

      <div class="nav-label">概览</div>
      <button class="nav-item nav-pending" @click="pendingModule('工作台', '06')">
        <Icon name="home" :size="15" />工作台<span class="nav-tail">06</span>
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
      <button class="nav-item is-sub" :class="{ 'is-active': route.path === '/admin/403' }" @click="navigate('403')">
        <Icon name="lock" :size="15" />无权限页（403）
      </button>

      <div class="nav-label">素材</div>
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

      <div class="nav-label">经营</div>
      <button class="nav-item nav-pending" @click="pendingModule('订单', '03')"><Icon name="doc" :size="15" />订单<span class="nav-tail">03</span></button>
      <button class="nav-item nav-pending" @click="pendingModule('售后', '02+')"><Icon name="refresh" :size="15" />售后<span class="nav-tail">02+</span></button>
      <button class="nav-item nav-pending" @click="pendingModule('库存（08 未联通）', '08')"><Icon name="tag" :size="15" />库存<span class="nav-tail">08</span></button>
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
        <div class="crumb"><span>{{ route.path.startsWith('/admin/assets') ? '素材' : '商品' }}</span><span class="sep">/</span><b>{{ crumb }}</b></div>
        <div class="top-right">
          <span v-if="route.path.startsWith('/admin/assets')" class="chip chip-blue">05 素材 · /admin/assets</span>
          <span v-else class="chip chip-amber">08 库存未联通 · 05 素材已联通</span>
          <a class="top-chip" href="http://localhost:5174/" target="_blank" rel="noopener" title="打开小程序 375 模拟预览">
            <Icon name="shop" :size="12" />小程序预览（5174）
          </a>
          <span class="top-chip"><Icon name="clock" :size="12" />{{ scheduledCountHint }}</span>
          <span class="num">{{ nowLabel }}</span>
          <div class="avatar">{{ session.role.avatar }}</div>
        </div>
      </header>

      <main style="flex:1">
        <component :is="activeView" />
      </main>
    </div>

    <div class="toast" :class="{ 'is-show': toastState.visible }" role="status" aria-live="polite">{{ toastState.message }}</div>
  </div>
</template>
