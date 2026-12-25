<script setup lang="ts">
import { navigate, route } from '../../router';
import { session } from '../../stores/session';

const tabs = [
  { label: '会员等级', path: '/admin/marketing/levels', perm: '' },
  { label: '积分规则', path: '/admin/marketing/points', perm: '' },
  { label: '兑换商品', path: '/admin/marketing/exchange-goods', perm: '' },
  { label: '兑换记录', path: '/admin/marketing/exchanges', perm: '' },
  { label: '优惠券', path: '/admin/marketing/coupons', perm: '' },
  { label: '发放与领取', path: '/admin/marketing/coupon-grants', perm: '' },
  { label: '弹窗广告', path: '/admin/marketing/ads', perm: '' },
  { label: '社区审核', path: '/admin/marketing/community', perm: '' },
  { label: '边界说明', path: '/admin/marketing/states', perm: '' },
];
</script>

<template>
  <div class="mkt-subnav" data-testid="marketing-subnav">
    <button
      v-for="t in tabs"
      :key="t.path"
      type="button"
      class="mkt-subtab"
      :class="{ 'is-active': route.path === t.path || (t.path === '/admin/marketing/community' && route.path === '/admin/marketing/community/detail') }"
      :data-mkt-tab="t.path"
      @click="navigate(t.path)"
    >
      {{ t.label }}
    </button>
    <span class="mkt-subnav-perm">当前角色：{{ session.role.roleLabel }}</span>
  </div>
</template>
