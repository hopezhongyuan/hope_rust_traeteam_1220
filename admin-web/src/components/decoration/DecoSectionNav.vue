<script setup lang="ts">
import { navigate, route } from '../../router';

const tabs = [
  { label: '微页面', path: '/admin/decoration', match: (p: string) => p === '/admin/decoration' || p === '/admin/decoration/edit' || p === '/admin/decoration/preview' },
  { label: '底部导航', path: '/admin/decoration/nav', match: (p: string) => p === '/admin/decoration/nav' },
  { label: '主题', path: '/admin/decoration/theme', match: (p: string) => p === '/admin/decoration/theme' },
  { label: '店铺信息', path: '/admin/decoration/shop', match: (p: string) => p === '/admin/decoration/shop' },
  { label: '条款与隐私', path: '/admin/decoration/terms', match: (p: string) => p === '/admin/decoration/terms' },
  { label: '同意记录', path: '/admin/decoration/consents', match: (p: string) => p === '/admin/decoration/consents' },
  { label: '异常与边界态', path: '/admin/decoration/states', match: (p: string) => p === '/admin/decoration/states' },
];
</script>

<template>
  <nav class="dec-subnav" aria-label="店铺装修子导航">
    <button
      v-for="t in tabs"
      :key="t.path"
      type="button"
      class="btn-link"
      :class="{ 'is-active': t.match(route.path) }"
      :data-testid="`dec-tab-${t.path.split('/').pop() || 'pages'}`"
      @click="navigate(t.path)"
    >
{{ t.label }}
</button>
  </nav>
</template>
