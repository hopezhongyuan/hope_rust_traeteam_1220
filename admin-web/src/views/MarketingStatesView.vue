<script setup lang="ts">
import MarketingSubNav from '../components/marketing/MarketingSubNav.vue';
import { navigate } from '../router';
import { session } from '../stores/session';
import { MARKETING_STATES_GUIDE, UNOPENED_MARKETING_ITEMS } from '../utils/marketing';
</script>

<template>
  <section class="page" data-testid="marketing-states-page">
    <div class="page-head">
      <div><h2 class="page-title">异常、权限与范围边界</h2><p class="page-sub">对应需求 v0.4 §8.2（23 条异常/边界）与 TECH §16.4 实现口径。前端提示不替代服务端裁决，所有权限由接口逐对象校验。</p></div>
      <div class="page-actions"><span class="chip chip-blue">{{ session.role.roleLabel }}</span></div>
    </div>
    <MarketingSubNav />

    <div class="mkt-guide-grid" style="margin-top:16px">
      <div v-for="s in MARKETING_STATES_GUIDE" :key="s.key" class="card mkt-guide-card" :data-guide-key="s.key" data-testid="marketing-guide-card">
        <span class="chip" :class="s.chip">{{ s.badge }}</span>
        <div class="mkt-guide-title">{{ s.title }}</div>
        <div class="mkt-guide-desc">{{ s.desc }}</div>
      </div>
    </div>

    <div class="card" style="margin-top:20px">
      <div class="card-head"><div class="card-title">文档未实现能力（不伪造入口）<span class="card-sub">依据 TECH §16.4 第 1、14、15 条</span></div></div>
      <div class="tbl-wrap">
        <table class="tbl" data-testid="unopened-table">
          <thead><tr><th>能力项</th><th>开放状态</th><th>本端处理口径</th></tr></thead>
          <tbody><tr v-for="item in UNOPENED_MARKETING_ITEMS" :key="item.name" :data-unopened="item.name"><td><b>{{ item.name }}</b></td><td><span class="chip chip-gray">未开放</span></td><td class="muted">{{ item.reason }}</td></tr></tbody>
        </table>
      </div>
    </div>

    <div class="card" style="margin-top:16px">
      <div class="card-body" style="display:flex;align-items:center;justify-content:space-between;gap:16px">
        <div><b>去真实页面验证权限、409 与四态</b><div class="hint">子账号权限配置请在「设置 → 角色与权限」调整 marketing:read / config / coupon / community。</div></div>
        <div style="display:flex;gap:10px">
          <button type="button" class="btn btn-secondary" data-testid="states-go-levels" @click="navigate('/admin/marketing/levels')">会员等级</button>
          <button type="button" class="btn btn-secondary" @click="navigate('/admin/marketing/coupons')">优惠券</button>
          <button type="button" class="btn btn-primary" @click="navigate('/admin/marketing/community')">社区审核</button>
        </div>
      </div>
    </div>
  </section>
</template>
