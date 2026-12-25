<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import MarketingSubNav from '../components/marketing/MarketingSubNav.vue';
import { marketingApi, type PointRuleView } from '../api/marketing';
import { navigate } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatFullTime } from '../utils/format';
import { marketingErrorMessage } from '../utils/marketing';

const rule = ref<PointRuleView | null>(null);
const ratioInput = ref('1.0');
const loading = ref(true);
const saving = ref(false);
const loadError = ref('');
const saveError = ref('');

const ratioError = computed(() => {
  const raw = ratioInput.value.trim();
  if (!/^\d{1,2}(\.\d)?$/.test(raw)) return '返还比例需为 0–10 的数值，最多 1 位小数';
  const n = Number(raw);
  return n >= 0 && n <= 10 ? '' : '返还比例须在 0–10 之间';
});

onMounted(() => void loadRule());

async function loadRule() {
  loading.value = true;
  loadError.value = '';
  try {
    rule.value = await marketingApi.pointRule();
    ratioInput.value = Number(rule.value.ratio).toFixed(1);
  } catch (err) {
    loadError.value = marketingErrorMessage(err, '积分规则加载失败');
  } finally {
    loading.value = false;
  }
}

async function save() {
  if (saving.value || ratioError.value) return;
  saving.value = true;
  saveError.value = '';
  try {
    rule.value = await marketingApi.savePointRule(Number(ratioInput.value));
    ratioInput.value = Number(rule.value.ratio).toFixed(1);
    showToast('积分返还比例已保存');
  } catch (err) {
    saveError.value = marketingErrorMessage(err, '保存积分规则失败');
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <section class="page" data-testid="marketing-points-page">
    <div class="page-head">
      <div><h2 class="page-title">积分规则</h2><p class="page-sub">返还积分 = 实付金额（元）× 返还比例向下取整；退款按比例扣回，积分长期有效、只兑换不抵现。</p></div>
      <div class="page-actions"><button class="btn btn-secondary" type="button" @click="navigate('/admin/marketing/exchange-goods')">去配置兑换商品</button></div>
    </div>
    <MarketingSubNav />

    <div v-if="loading" class="card" style="padding:28px"><div class="skeleton" style="height:180px"></div></div>
    <div v-else-if="loadError" class="card empty-state" data-testid="point-rule-error"><div class="empty-title">积分规则加载失败</div><div class="empty-desc">{{ loadError }}</div><button class="btn btn-primary" data-testid="point-rule-retry" @click="loadRule">重试</button></div>
    <div v-else class="mkt-points-layout">
      <div class="card">
        <div class="card-head"><div class="card-title">返还与有效期</div><span class="chip chip-green">当前生效</span></div>
        <div class="card-body">
          <div class="mkt-kv"><span>当前返还比例</span><b class="num" data-testid="point-rule-current">{{ rule?.ratio }} 分 / 元</b></div>
          <div class="mkt-kv"><span>存储十分位值</span><span class="num">ratio_tenths = {{ rule?.ratio_tenths }}</span></div>
          <div class="mkt-kv"><span>有效期</span><span>长期有效（不清零、不过期）</span></div>
          <div class="mkt-kv"><span>退款处理</span><span>按累计退款占实付比例扣回，扣至 0 为止</span></div>
          <div class="mkt-kv"><span>积分用途</span><span>仅兑换商品与优惠券；不抵现、不转赠</span></div>
          <div class="mkt-kv"><span>最后更新</span><span class="num">{{ formatFullTime(rule?.updated_at) }}</span></div>
          <div class="mkt-note-bar" style="margin-top:16px">实付 80.00 元、比例 1.0 → 返 80 积分；积分账户与流水沿用 02，由 10 以幂等键 <code>point:订单号</code> 发起增减。</div>
        </div>
      </div>

      <div class="card">
        <div class="card-head"><div class="card-title">修改返还比例</div></div>
        <div class="card-body">
          <div class="field">
            <label for="point-ratio">返还比例（积分 / 元）*</label>
            <input id="point-ratio" v-model="ratioInput" class="input num" :disabled="!session.canMarketingConfig" data-testid="point-ratio-input" />
            <div class="field-hint">取值 0–10，最多 1 位小数；0 表示不返还积分。对应 ratio_tenths 为 0–100。</div>
            <div v-if="ratioError" class="field-error" data-testid="point-ratio-local-error">{{ ratioError }}</div>
          </div>
          <div v-if="!session.canMarketingConfig" class="mkt-warn-box" data-testid="point-rule-readonly">当前角色缺少 marketing:config，仅可只读查看。</div>
          <div v-if="saveError" class="mkt-error-box" data-testid="point-rule-save-error">{{ saveError }}</div>
          <div style="margin-top:18px;display:flex;gap:10px">
            <button v-if="session.canMarketingConfig" type="button" class="btn btn-primary" :disabled="saving || Boolean(ratioError)" data-testid="point-ratio-save" @click="save">{{ saving ? '保存中…' : '保存规则' }}</button>
            <button type="button" class="btn btn-secondary" @click="navigate('/admin/marketing/exchanges')">查看兑换记录</button>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>
