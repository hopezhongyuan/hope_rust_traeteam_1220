<script setup lang="ts">
import { computed, ref } from 'vue';
import Icon from '../components/Icon.vue';
import { navigate } from '../router';
import { internalToolsVisible } from '../stores/internalAccess';
import { DIST_STATES_GUIDE, formatRateInput, validateRatePair } from '../utils/distribution';

const internalToolsOn = computed(() => internalToolsVisible());

const demoL1 = ref('60.00%');
const demoL2 = ref('50.00%');
function formatDemoInput(key: 'l1' | 'l2') {
  const parsed = key === 'l1' ? validateRatePair(demoL1.value, '0%') : validateRatePair('0%', demoL2.value);
  const bps = key === 'l1' ? parsed.l1 : parsed.l2;
  if (bps !== null) {
    if (key === 'l1') demoL1.value = formatRateInput(bps);
    else demoL2.value = formatRateInput(bps);
  }
}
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
<div v-if="internalToolsOn" class="card" style="margin-bottom:16px">
      <div class="card-head">
        <div class="card-title">比例规则本地预检 <span class="card-sub">纯前端试算，不调用接口、不写入数据；真实保存冲突请在佣金配置弹层验证</span></div>
      </div>
      <div class="card-body" style="display:flex;align-items:flex-end;gap:14px">
        <div class="field" style="width:200px">
          <label>一级比例</label>
          <input v-model="demoL1" class="input num" inputmode="decimal" placeholder="0.00%" data-testid="states-demo-l1" @blur="formatDemoInput('l1')" />
        </div>
        <div class="field" style="width:200px">
          <label>二级比例</label>
          <input v-model="demoL2" class="input num" inputmode="decimal" placeholder="0.00%" data-testid="states-demo-l2" @blur="formatDemoInput('l2')" />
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
