<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { marketingApi, type PointRuleView } from '../api/marketing';
import { navigate } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatFullTime } from '../utils/format';
import { formatPointRatio, marketingErrorMessage, parsePointRatioInput, pointRuleExamplePoints } from '../utils/marketing';

const rule = ref<PointRuleView | null>(null);
const ratioInput = ref('1');
const loading = ref(true);
const saving = ref(false);
const loadError = ref('');
const saveError = ref('');

const ratioParsed = computed(() => parsePointRatioInput(ratioInput.value));
const ratioError = computed(() => ratioParsed.value.error);
const currentRatioText = computed(() => formatPointRatio(rule.value?.ratio));
const examplePoints = computed(() => pointRuleExamplePoints(ratioParsed.value.ratio ?? rule.value?.ratio ?? 0));

onMounted(() => void loadRule());

async function loadRule() {
  loading.value = true;
  loadError.value = '';
  try {
    rule.value = await marketingApi.pointRule();
    ratioInput.value = formatPointRatio(rule.value.ratio);
  } catch (err) {
    loadError.value = marketingErrorMessage(err, '积分规则加载失败');
  } finally {
    loading.value = false;
  }
}

async function save() {
  const parsed = parsePointRatioInput(ratioInput.value);
  if (saving.value || parsed.ratio === null) return;
  saving.value = true;
  saveError.value = '';
  try {
    rule.value = await marketingApi.savePointRule(parsed.ratio);
    ratioInput.value = formatPointRatio(rule.value.ratio);
    showToast('积分规则已保存');
  } catch (err) {
    saveError.value = marketingErrorMessage(err, '保存积分规则失败');
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <section class="page" data-testid="marketing-points-page">
    <Teleport to="#admin-top-actions" defer>
      <button class="btn btn-secondary" type="button" @click="navigate('/admin/marketing/exchange-goods')">去配置兑换商品</button>
    </Teleport>

    <div v-if="loading" class="card" style="padding:28px"><div class="skeleton" style="height:180px"></div></div>
    <div v-else-if="loadError" class="card empty-state" data-testid="point-rule-error"><div class="empty-title">积分规则加载失败</div><div class="empty-desc">{{ loadError }}</div><button class="btn btn-primary" data-testid="point-rule-retry" @click="loadRule">重试</button></div>
    <div v-else class="mkt-points-layout">
      <div class="card">
        <div class="card-head"><div class="card-title">当前积分规则</div><span class="chip chip-green">当前生效</span></div>
        <div class="card-body">
          <h2 class="point-rule-sentence" data-testid="point-rule-current">每消费 1 元返 {{ currentRatioText }} 积分</h2>
          <div class="mkt-note-bar" data-testid="point-rule-example">示例：实付 80 元得 {{ examplePoints }} 积分。</div>
          <div class="mkt-kv" style="margin-top:12px"><span>有效期</span><span>长期有效（不清零、不过期）</span></div>
          <div class="mkt-kv"><span>退款处理</span><span>按累计退款占实付比例扣回，扣至 0 为止</span></div>
          <div class="mkt-kv"><span>积分用途</span><span>仅兑换商品与优惠券；不抵现、不转赠</span></div>
          <div class="mkt-kv"><span>最后更新</span><span class="num">{{ formatFullTime(rule?.updated_at) }}</span></div>
          <details v-if="session.isSuperAdmin" class="point-rule-advanced" data-testid="point-rule-advanced">
            <summary>高级</summary>
            <div class="point-rule-advanced-body">
              <div class="mkt-kv"><span>接口比例</span><span class="num">ratio = {{ rule?.ratio }}</span></div>
              <div class="mkt-kv"><span>存储十分位值</span><span class="num">ratio_tenths = {{ rule?.ratio_tenths }}</span></div>
              <div class="field-hint">底层按十分位整数保存，每 0.1 积分对应 10；实付金额按该精度换算并向下取整。</div>
            </div>
          </details>
        </div>
      </div>

      <div class="card">
        <div class="card-head"><div class="card-title">修改积分规则</div></div>
        <div class="card-body">
          <div class="field">
            <label for="point-ratio">积分返还比例（积分/元）*</label>
            <div class="input-with-suffix">
              <input
                id="point-ratio"
                v-model="ratioInput"
                type="number"
                min="0"
                max="10"
                step="0.1"
                class="input num"
                inputmode="decimal"
                :disabled="!session.canMarketingConfig"
                data-testid="point-ratio-input"
              />
              <span class="input-suffix" data-testid="point-ratio-suffix">积分/元</span>
            </div>
            <div class="field-hint">每消费 1 元返还的积分数量；范围 0–10，步进 0.1，0 表示不返还。</div>
            <div v-if="ratioError" class="field-error" data-testid="point-ratio-local-error">{{ ratioError }}</div>
          </div>
          <div v-if="!session.canMarketingConfig" class="mkt-warn-box" data-testid="point-rule-readonly">当前账号无积分规则配置权限，仅可查看。</div>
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

<style scoped>
.input-with-suffix {
  display: flex;
  align-items: center;
  gap: 8px;
}
.input-with-suffix .input {
  flex: 1;
}
.input-suffix {
  flex: 0 0 auto;
  font-size: 12px;
  color: var(--text-2);
  white-space: nowrap;
}
</style>
