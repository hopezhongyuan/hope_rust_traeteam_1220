<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import MiniProgramLink from '../components/decoration/MiniProgramLink.vue';
import { decorationApi, type ThemeView } from '../api/decoration';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import {
  THEME_PRESETS,
  contrastRatioWithWhite,
  deriveThemeColors,
  describeDecorationError,
  isValidHex6,
} from '../utils/decoration';

const savedTheme = ref<ThemeView | null>(null);
const hexInput = ref('#0071E3');
const loading = ref(true);
const loadError = ref('');
const loadErrorCode = ref('');
const saving = ref(false);
const saveError = ref('');
const saveErrorCode = ref('');
const saveSuccess = ref('');

const canEdit = computed(() => session.hasPermission('decoration:edit'));

const hexValid = computed(() => isValidHex6(hexInput.value));
const derived = computed(() => (hexValid.value ? deriveThemeColors(hexInput.value) : { light: savedTheme.value?.light_color || '#0D85FF', dark: savedTheme.value?.dark_color || '#005DBA' }));
const previewPrimary = computed(() => (hexValid.value ? hexInput.value.trim().toUpperCase() : savedTheme.value?.primary_color || '#0071E3'));
const contrast = computed(() => contrastRatioWithWhite(previewPrimary.value));
const localContrastWarning = computed(() => hexValid.value && contrast.value < 3);

function pickPreset(color: string): void {
  hexInput.value = color;
  saveError.value = '';
}

function onColorPicker(ev: Event): void {
  hexInput.value = (ev.target as HTMLInputElement).value.toUpperCase();
}

async function load(): Promise<void> {
  loading.value = true;
  loadError.value = '';
  loadErrorCode.value = '';
  try {
    savedTheme.value = await decorationApi.getTheme();
    hexInput.value = savedTheme.value.primary_color;
  } catch (err) {
    const info = describeDecorationError(err, '主题加载失败');
    loadError.value = info.banner;
    loadErrorCode.value = info.codeText;
  } finally {
    loading.value = false;
  }
}

async function save(): Promise<void> {
  if (saving.value || !canEdit.value) return;
  saving.value = true;
  saveError.value = '';
  saveErrorCode.value = '';
  saveSuccess.value = '';
  try {
    const res = await decorationApi.saveTheme(hexInput.value.trim());
    savedTheme.value = res;
    hexInput.value = res.primary_color;
    saveSuccess.value = `已保存主色 ${res.primary_color}（浅色 ${res.light_color} / 深色 ${res.dark_color}），小程序全站按钮、价格、标签与选中态即时生效，无需重新发布微页面。`;
    showToast(`主题已保存并全站生效：${res.primary_color}`);
  } catch (err) {
    const info = describeDecorationError(err, '主题保存失败');
    saveError.value = `${info.banner}${savedTheme.value ? `。当前已生效主色仍为 ${savedTheme.value.primary_color}` : ''}`;
    saveErrorCode.value = info.codeText;
  } finally {
    saving.value = false;
  }
}

onMounted(() => { void load(); });
</script>

<template>
  <section class="page" data-testid="theme-page">
    <Teleport to="#admin-top-actions" defer>
      <MiniProgramLink />
        <button type="button" class="btn btn-primary" :disabled="saving || !canEdit" data-testid="theme-save-btn" @click="save">{{ saving ? '保存中…' : '保存主题' }}</button>
    </Teleport>

    <div v-if="!canEdit" class="dec-alert dec-alert-warn"><Icon name="lock" :size="14" /><div>当前账号只有查看权限，无法保存主题。</div></div>
    <div v-if="saveError" class="dec-alert dec-alert-error" data-testid="theme-save-error">
      <Icon name="alert" :size="14" />
      <div style="flex:1">
        {{ saveError }}
        <div v-if="saveErrorCode" class="hint dec-error-code" data-testid="theme-save-error-code">错误码：{{ saveErrorCode }}</div>
      </div>
    </div>
    <div v-if="saveSuccess" class="dec-alert dec-alert-success" data-testid="theme-save-success"><Icon name="check" :size="14" /><div>{{ saveSuccess }}</div></div>

    <div v-if="loading" class="card" style="padding:24px"><div class="skeleton" style="height:380px"></div></div>
    <div v-else-if="loadError" class="card empty-state" data-testid="theme-load-error">
      <div>{{ loadError }}</div>
      <div v-if="loadErrorCode" class="hint dec-error-code" style="margin-top:6px" data-testid="theme-load-error-code">错误码：{{ loadErrorCode }}</div>
      <button type="button" class="btn btn-primary" style="margin-top:14px" data-testid="theme-retry-load" @click="load">重试</button>
    </div>

    <div v-else style="display:grid;grid-template-columns:1fr 440px;gap:20px;align-items:start">
      <div class="card">
        <div class="card-head"><div class="card-title">主色</div><span class="card-sub">预设或自定义颜色</span></div>
        <div class="card-body" style="display:flex;flex-direction:column;gap:18px">
          <div class="field">
            <label>预设色板</label>
            <div class="dec-swatches">
              <button
                v-for="p in THEME_PRESETS"
                :key="p.color"
                type="button"
                class="dec-swatch"
                :class="{ 'is-active': hexInput.toUpperCase() === p.color }"
                :style="{ background: p.color }"
                :title="`${p.name} ${p.color}`"
                :aria-label="p.name"
                :data-testid="`theme-preset-${p.color}`"
                @click="pickPreset(p.color)"
              ></button>
            </div>
          </div>

          <div class="field">
            <label>自定义颜色（6 位，带 #）</label>
            <div class="dec-color-input-row">
              <input type="color" class="dec-color-picker" :value="hexValid ? hexInput : '#0071E3'" data-testid="theme-color-picker" @input="onColorPicker" />
              <input v-model="hexInput" class="input num" style="width:180px;font-size:15px" placeholder="#0071E3" data-testid="theme-hex-input" />
              <span class="chip" :class="hexValid ? 'chip-green' : 'chip-red'">{{ hexValid ? '格式有效' : '格式无效' }}</span>
            </div>
            <div class="field-hint">必须为 6 位颜色代码，如 #0071E3；格式无效时无法保存，并保留原主色。</div>
          </div>

          <div v-if="localContrastWarning || savedTheme?.contrast_warning" class="dec-alert dec-alert-warn" style="margin:0" data-testid="contrast-warning">
            <Icon name="alert" :size="14" />
            <div>当前主色与白色对比度为 <b class="num">{{ contrast.toFixed(2) }}:1</b>，低于 3:1 可读性阈值，浅色文字可能不够清晰（仅警告，不阻断保存）。</div>
          </div>

          <div class="field">
            <label>派生色（自动生成，不可单独编辑）</label>
            <div class="dec-preview-palette">
              <div class="dec-palette-card">
                <div class="dec-palette-color" :style="{ background: previewPrimary, color: '#fff' }"></div>
                <div style="padding:8px"><div class="hint">主色</div><b class="num" style="font-size:13px" data-testid="derived-primary">{{ previewPrimary }}</b></div>
              </div>
              <div class="dec-palette-card">
                <div class="dec-palette-color" :style="{ background: derived.light, color: '#1d1d1f' }"></div>
                <div style="padding:8px"><div class="hint">浅色 · +8%</div><b class="num" style="font-size:13px" data-testid="derived-light">{{ derived.light }}</b></div>
              </div>
              <div class="dec-palette-card">
                <div class="dec-palette-color" :style="{ background: derived.dark, color: '#fff' }"></div>
                <div style="padding:8px"><div class="hint">深色 · −8%</div><b class="num" style="font-size:13px" data-testid="derived-dark">{{ derived.dark }}</b></div>
              </div>
              <div class="dec-palette-card">
                <div class="dec-palette-color" :style="{ background: `${previewPrimary}14`, color: previewPrimary }"></div>
                <div style="padding:8px"><div class="hint">浅底 · 背景</div><b class="num" style="font-size:13px">{{ previewPrimary }}14</b></div>
              </div>
            </div>
          </div>
          <div class="hint">已生效主题：{{ savedTheme?.primary_color }}（服务端计算派生 {{ savedTheme?.light_color }} / {{ savedTheme?.dark_color }}，对比度 {{ savedTheme?.contrast_ratio.toFixed(2) }}）</div>
        </div>
      </div>

      <div class="card">
        <div class="card-head"><div class="card-title">效果预览</div><span class="chip chip-blue">实时</span></div>
        <div class="card-body" style="display:flex;flex-direction:column;gap:16px">
          <div style="border-radius:14px;padding:18px;background:var(--surface-2);border:1px solid var(--line)" data-testid="theme-preview-box">
            <div class="hint">主题按钮、价格、标签与链接</div>
            <div style="display:flex;align-items:center;gap:10px;margin-top:12px;flex-wrap:wrap">
              <span class="btn-pill" :style="{ background: previewPrimary, color: '#fff', borderRadius: '999px', padding: '0 18px', height: '36px', display: 'inline-flex', alignItems: 'center', fontSize: '13px' }" data-testid="preview-buy-btn">立即购买</span>
              <span class="num" :style="{ color: previewPrimary, fontSize: '22px', fontWeight: '600' }" data-testid="preview-price">¥699.00</span>
            </div>
            <div style="display:flex;align-items:center;gap:10px;margin-top:14px">
              <span class="chip" :style="{ background: derived.light, color: '#fff' }" data-testid="preview-tag">会员 9 折</span>
              <span class="chip" :style="{ background: `${previewPrimary}1A`, color: previewPrimary }">满 200 减 30</span>
              <span :style="{ color: previewPrimary, fontSize: '12px' }">查看全部 ›</span>
            </div>
            <div style="margin-top:16px;display:flex;gap:8px;align-items:center">
              <span class="btn" :style="{ background: derived.dark, color: '#fff' }">深色按下态示例</span>
              <span class="hint">浅色用于标签背景，深色用于按下态</span>
            </div>
          </div>

          <div style="border:1px solid var(--line);border-radius:14px;padding:12px" data-testid="theme-nav-preview">
            <div class="hint" style="margin-bottom:8px">底部导航选中态</div>
            <div class="dec-phone-nav" style="border-top:1px solid var(--line);padding-top:10px">
              <div class="dec-phone-nav-item is-active" :style="{ color: previewPrimary }" data-testid="preview-nav-active"><Icon name="home" :size="18" /><span>首页</span></div>
              <div class="dec-phone-nav-item"><Icon name="grid" :size="18" /><span>分类</span></div>
              <div class="dec-phone-nav-item"><Icon name="user" :size="18" /><span>我的</span></div>
            </div>
          </div>
          <div class="hint">按钮、价格、链接、导航选中态共用主色；保存后无需重新发布微页面即全站生效。</div>
        </div>
      </div>
    </div>
  </section>
</template>
