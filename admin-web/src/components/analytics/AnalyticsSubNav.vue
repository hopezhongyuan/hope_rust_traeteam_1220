<script setup lang="ts">
import { navigate } from '../../router';

defineProps<{ current: string }>();

const tabs = [
  { key: 'overview', label: '经营总览', path: '/admin/analytics/overview', test: 'an-tab-overview' },
  { key: 'goods', label: '商品与分类', path: '/admin/analytics/goods', test: 'an-tab-goods' },
  { key: 'dist', label: '分销分析', path: '/admin/analytics/distributors', test: 'an-tab-dist' },
  { key: 'users', label: '用户分析', path: '/admin/analytics/users', test: 'an-tab-users' },
  { key: 'exports', label: '导出中心', path: '/admin/analytics/exports', test: 'an-tab-exports' },
  { key: 'scopes', label: '数据范围', path: '/admin/analytics/scopes', test: 'an-tab-scopes' },
  { key: 'states', label: '批次与对账', path: '/admin/analytics/states', test: 'an-tab-states' },
];
</script>

<template>
  <nav class="an-subnav" aria-label="数据分析页面导航">
    <button
      v-for="tab in tabs"
      :key="tab.key"
      type="button"
      class="an-subnav-item"
      :class="{ 'is-active': current === tab.key }"
      :data-testid="tab.test"
      @click="navigate(tab.path)"
    >
      {{ tab.label }}
    </button>
  </nav>
</template>
