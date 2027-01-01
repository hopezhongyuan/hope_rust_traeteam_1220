<script setup lang="ts">
import { computed } from 'vue';
import Icon from '../components/Icon.vue';
import { navigate } from '../router';
import { session } from '../stores/session';
import { brandState, loadShopBrand } from '../stores/brand';
import { visibleModules } from '../utils/navigation';

const entries = computed(() =>
  visibleModules((code) => session.hasPermission(code))
    .filter(({ module }) => module.key !== 'overview')
    .map(({ module, tabs }) => ({
      key: module.key,
      label: module.label,
      icon: module.icon,
      path: tabs[0].path,
      count: tabs.length,
    })),
);
</script>

<template>
  <section class="page" data-testid="overview-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" data-testid="overview-refresh-btn" title="重新获取店铺名称与品牌信息" @click="loadShopBrand(true)">同步品牌信息</button>
    </Teleport>
    <div class="card" style="padding:22px 24px;margin-bottom:20px">
      <div style="display:flex;align-items:center;justify-content:space-between;gap:20px">
        <div>
          <div style="font-size:17px;font-weight:600;color:var(--text)">{{ session.user?.name }}，欢迎使用{{ brandState.name || '管理后台' }}</div>
          <p class="muted" style="margin:8px 0 0;font-size:13px">以下入口按当前账号权限展示，点击模块即可进入对应功能。</p>
          <p class="muted" style="margin:6px 0 0;font-size:12px">右上「同步品牌信息」会重新读取店铺名称与 Logo 并更新页面展示，不会修改店铺资料。</p>
        </div>
        <span class="chip chip-blue">{{ session.role.roleLabel }}</span>
      </div>
    </div>

    <div class="card" data-testid="overview-quick-nav">
      <div class="card-head">
        <div class="card-title">功能入口 <span class="card-sub">共 {{ entries.length }} 个一级模块</span></div>
      </div>
      <div style="display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:16px;padding:20px">
        <button
          v-for="entry in entries"
          :key="entry.key"
          type="button"
          class="ov-entry-card"
          :data-testid="`overview-entry-${entry.key}`"
          @click="navigate(entry.path)"
        >
          <span class="ov-entry-icon"><Icon :name="entry.icon" :size="18" /></span>
          <span style="flex:1;min-width:0;text-align:left">
            <span style="display:block;font-size:15px;font-weight:600;color:var(--text)">{{ entry.label }}</span>
            <span class="hint" style="display:block;margin-top:4px">共 {{ entry.count }} 个功能</span>
          </span>
          <Icon name="chev" :size="14" class="muted" />
        </button>
      </div>
    </div>
  </section>
</template>

<style scoped>
.ov-entry-card {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 16px 18px;
  border-radius: 14px;
  border: 1px solid var(--line);
  background: var(--surface-2);
  transition: 0.16s var(--ease);
}
.ov-entry-card:hover { border-color: var(--line-2); background: #fff; box-shadow: 0 6px 18px -14px rgba(0, 0, 0, 0.22); }
.ov-entry-icon { width: 36px; height: 36px; border-radius: 10px; background: var(--blue-soft); color: var(--blue-deep); display: grid; place-items: center; flex: 0 0 36px; }
</style>
