<script setup lang="ts">
import { computed, ref } from 'vue';
import Icon from '../components/Icon.vue';
import { navigate } from '../router';
import { session } from '../stores/session';
import { DIST_STATES_GUIDE, validateRatePair } from '../utils/distribution';

const demoL1 = ref('6000');
const demoL2 = ref('5000');
const result = computed(() => validateRatePair(demoL1.value, demoL2.value));

const actions: Record<string, { label: string; path: string; perm?: string }> = {
  RATE_SUM_EXCEEDS: { label: '去佣金配置页验证', path: '/admin/distribution/rules' },
  PAYOUT_IDEMPOTENT: { label: '去提现审核页', path: '/admin/distribution/withdrawals' },
  WITHDRAW_LIMITS: { label: '去提现审核页', path: '/admin/distribution/withdrawals' },
  DISABLED: { label: '去分销员列表', path: '/admin/distribution' },
  OFFSET: { label: '看待抵扣流水', path: '/admin/distribution/commissions' },
};
</script>

<template>
  <section class="page" data-testid="dist-states-page">
    <div class="page-head">
      <div>
        <h2 class="page-title">异常与冲突处理</h2>
        <p class="page-sub">04 分销员模块异常码、幂等、冲突与四态口径速查（对应需求 v0.3 §8.2 与 TECH §14.3–14.5）。所有约束由服务端强制校验，前端提示不替代服务端裁决。</p>
      </div>
      <div class="page-actions">
        <span class="chip chip-blue">当前角色：{{ session.role.roleLabel }}</span>
      </div>
    </div>

    <div class="card" style="margin-bottom:16px">
      <div class="card-head">
        <div class="card-title">比例规则本地预检 <span class="card-sub">纯前端试算，不调用接口、不写入数据；真实保存冲突请在佣金配置弹层验证</span></div>
      </div>
      <div class="card-body" style="display:flex;align-items:flex-end;gap:14px">
        <div class="field" style="width:200px">
          <label>一级比例（BP）</label>
          <input v-model="demoL1" class="input num" data-testid="states-demo-l1" />
        </div>
        <div class="field" style="width:200px">
          <label>二级比例（BP）</label>
          <input v-model="demoL2" class="input num" data-testid="states-demo-l2" />
        </div>
        <div class="d-rate-box" :class="{ 'is-error': !result.valid }" style="flex:1;margin:0" data-testid="states-demo-result">{{ result.message }}</div>
        <button type="button" class="btn btn-secondary" data-testid="states-go-rules" @click="navigate('/admin/distribution/rules')">去真实配置</button>
      </div>
    </div>

    <div class="d-guide-grid">
      <div v-for="s in DIST_STATES_GUIDE" :key="s.key" class="d-guide-card" :data-guide-key="s.key" data-testid="dist-guide-card">
        <div><span class="chip" :class="s.chip">{{ s.badge }}</span></div>
        <div class="d-guide-title">{{ s.title }}</div>
        <div class="d-guide-desc">{{ s.desc }}</div>
        <div v-if="actions[s.key]">
          <button type="button" class="btn-link" @click="navigate(actions[s.key].path)">{{ actions[s.key].label }}<Icon name="chev" :size="12" /></button>
        </div>
      </div>
    </div>
  </section>
</template>
