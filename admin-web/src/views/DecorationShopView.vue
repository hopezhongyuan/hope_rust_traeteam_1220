<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import Icon from '../components/Icon.vue';
import AssetPickerDialog from '../components/assets/AssetPickerDialog.vue';
import DraftRecoveryBar from '../components/DraftRecoveryBar.vue';
import MiniProgramLink from '../components/decoration/MiniProgramLink.vue';
import type { PickerSelected } from '../api/types';
import { decorationApi, type ShopView } from '../api/decoration';
import { session } from '../stores/session';
import { applySavedShopBrand } from '../stores/brand';
import { showToast } from '../stores/toast';
import { describeDecorationError, validateShopClient } from '../utils/decoration';
import { clearSessionDraft, loadSessionDraft, saveSessionDraft, type SessionDraft } from '../utils/sessionDraft';

const SHOP_DRAFT_ROUTE_KEY = 'shop';

interface ShopDraftPayload {
  name: string;
  logo_asset_id: number | null;
  logo_url: string | null;
  intro: string;
  service_phone: string;
  business_hours: string;
}

const draftAvailable = ref<SessionDraft<ShopDraftPayload> | null>(null);
let draftTimer: ReturnType<typeof setTimeout> | null = null;
let restoringDraft = false;

const savedShop = ref<ShopView | null>(null);
const form = reactive({
  name: '',
  logo_asset_id: null as number | null,
  logo_url: null as string | null,
  intro: '',
  service_phone: '',
  business_hours: '',
});

const loading = ref(true);
const loadError = ref('');
const loadErrorCode = ref('');
const saving = ref(false);
const formError = ref('');
const formErrorCode = ref('');
const fieldError = ref('');
const successMsg = ref('');
const logoPickerOpen = ref(false);

const canManage = computed(() => session.hasPermission('shop:manage'));

async function load(): Promise<void> {
  loading.value = true;
  loadError.value = '';
  loadErrorCode.value = '';
  try {
    const res = await decorationApi.getShop();
    savedShop.value = res;
    form.name = res.name;
    form.logo_asset_id = res.logo_asset_id;
    form.logo_url = res.logo_url;
    form.intro = res.intro;
    form.service_phone = res.service_phone;
    form.business_hours = res.business_hours;
    draftAvailable.value = canManage.value ? loadSessionDraft<ShopDraftPayload>(session.user?.id, SHOP_DRAFT_ROUTE_KEY) : null;
  } catch (err) {
    const info = describeDecorationError(err, '店铺信息加载失败');
    loadError.value = info.banner;
    loadErrorCode.value = info.codeText;
  } finally {
    loading.value = false;
  }
}

function draftPayload(): ShopDraftPayload {
  return {
    name: form.name,
    logo_asset_id: form.logo_asset_id,
    logo_url: form.logo_url,
    intro: form.intro,
    service_phone: form.service_phone,
    business_hours: form.business_hours,
  };
}

function clearCurrentDraft(): void {
  clearSessionDraft(session.user?.id, SHOP_DRAFT_ROUTE_KEY);
  draftAvailable.value = null;
}

function restoreDraft(): void {
  const draft = draftAvailable.value;
  if (!draft) return;
  restoringDraft = true;
  Object.assign(form, draft.payload);
  draftAvailable.value = null;
  setTimeout(() => { restoringDraft = false; }, 0);
}

function discardDraft(): void {
  clearCurrentDraft();
}

watch(
  () => [form.name, form.logo_asset_id, form.logo_url, form.intro, form.service_phone, form.business_hours],
  () => {
    if (loading.value || loadError.value || !canManage.value || restoringDraft || !session.user?.id) return;
    if (draftTimer) clearTimeout(draftTimer);
    draftTimer = setTimeout(() => {
      draftTimer = null;
      if (loading.value || loadError.value || !canManage.value) return;
      saveSessionDraft(session.user?.id, SHOP_DRAFT_ROUTE_KEY, draftPayload());
    }, 800);
  },
);

function onLogoPicked(items: PickerSelected[]): void {
  const a = items[0];
  if (a) {
    form.logo_asset_id = a.asset_id;
    form.logo_url = a.url;
  }
  logoPickerOpen.value = false;
}

async function save(): Promise<void> {
  if (saving.value || !canManage.value) return;
  formError.value = '';
  formErrorCode.value = '';
  fieldError.value = '';
  successMsg.value = '';
  const invalid = validateShopClient(form);
  if (invalid) {
    formError.value = invalid.message;
    fieldError.value = invalid.field;
    return;
  }
  saving.value = true;
  try {
    const res = await decorationApi.updateShop({
      name: form.name.trim(),
      logo_asset_id: form.logo_asset_id,
      logo_url: form.logo_url || undefined,
      intro: form.intro.trim(),
      service_phone: form.service_phone.trim(),
      business_hours: form.business_hours.trim(),
    });
    savedShop.value = res;
    form.name = res.name;
    form.logo_asset_id = res.logo_asset_id;
    form.logo_url = res.logo_url;
    form.intro = res.intro;
    form.service_phone = res.service_phone;
    form.business_hours = res.business_hours;
    applySavedShopBrand(res.name, res.logo_url);
    clearCurrentDraft();
    successMsg.value = '店铺信息已保存，小程序「店铺信息」页与首页头部即时读取最新内容（无需重新发布微页面）。';
    showToast('店铺信息已保存并即时生效');
  } catch (err) {
    const info = describeDecorationError(err, '店铺信息保存失败');
    formError.value = info.banner;
    formErrorCode.value = info.codeText;
    fieldError.value = (err as { field?: string | null }).field || '';
  } finally {
    saving.value = false;
  }
}

onMounted(() => { void load(); });
</script>

<template>
  <section class="page" data-testid="shop-page">
    <Teleport to="#admin-top-actions" defer>
      <MiniProgramLink />
        <button type="button" class="btn btn-primary" :disabled="saving || !canManage || loading" data-testid="shop-save-btn" @click="save">{{ saving ? '保存中…' : '保存' }}</button>
    </Teleport>

    <div v-if="!canManage" class="dec-alert dec-alert-warn" data-testid="shop-perm-banner"><Icon name="lock" :size="14" /><div>当前账号只有查看权限，无法修改店铺信息。</div></div>
    <div v-if="formError" class="dec-alert dec-alert-error" data-testid="shop-error">
      <Icon name="alert" :size="14" />
      <div style="flex:1">
        {{ formError }}
      </div>
    </div>
    <div v-if="successMsg" class="dec-alert dec-alert-success" data-testid="shop-save-success"><Icon name="check" :size="14" /><div>{{ successMsg }}</div></div>

    <div v-if="loading" class="card" style="padding:24px"><div class="skeleton" style="height:360px"></div></div>
    <div v-else-if="loadError" class="card empty-state" data-testid="shop-load-error">
      <div>{{ loadError }}</div>
      <button type="button" class="btn btn-primary" style="margin-top:14px" data-testid="shop-retry-load" @click="load">重试</button>
    </div>

    <div v-else class="dec-shop-grid">
      <DraftRecoveryBar v-if="draftAvailable" style="grid-column:1 / -1" :saved-at="draftAvailable.savedAt" @restore="restoreDraft" @discard="discardDraft" />
      <div class="card">
        <div class="card-body" style="display:flex;flex-direction:column;gap:16px;padding:22px">
          <div class="field">
            <label>店铺名称 * <span class="hint" style="margin-left:auto">{{ Array.from(form.name).length }} / 20 字</span></label>
            <input v-model="form.name" class="input" :class="{ 'is-error': fieldError === 'name' }" :disabled="!canManage" placeholder="如 HOPE 严选（≤20 字）" data-testid="shop-name-input" />
            <div class="field-hint">展示在小程序店铺页与分享标题；店铺名称不能为空。</div>
          </div>

          <div class="field">
            <label>店铺 Logo</label>
            <div style="display:flex;align-items:center;gap:14px">
              <div class="dec-logo-preview">
                <img v-if="form.logo_url" :src="form.logo_url" alt="" data-testid="shop-logo-img" />
                <Icon v-else name="shop" :size="28" />
              </div>
              <div style="flex:1">
                <button type="button" class="btn btn-secondary" :disabled="!canManage" data-testid="shop-logo-pick" @click="logoPickerOpen = true">更换 Logo</button>
                <div class="field-hint" style="margin-top:6px" data-testid="shop-logo-meta">{{ form.logo_asset_id ? '已设置自定义 Logo（更换时自动更新引用）' : '未设置自定义 Logo（小程序展示默认图标）' }}</div>
              </div>
            </div>
          </div>

          <div class="field">
            <label>简介 <span class="hint" style="margin-left:auto">{{ Array.from(form.intro).length }} / 100 字</span></label>
            <textarea v-model="form.intro" class="dec-textarea" rows="3" maxlength="100" :class="{ 'is-error': fieldError === 'intro' }" :disabled="!canManage" placeholder="店铺简介（≤100 字）" data-testid="shop-intro-input"></textarea>
          </div>

          <div class="field">
            <label>客服电话 *</label>
            <input v-model="form.service_phone" class="input num" :class="{ 'is-error': fieldError === 'service_phone' }" :disabled="!canManage" placeholder="5–20 位数字，可带区号与连字符，如 400-820-1188" data-testid="shop-phone-input" />
            <div class="field-hint" data-testid="shop-phone-hint">展示在小程序商品详情与店铺页，点击直接拨号</div>
          </div>

          <div class="field">
            <label>营业时间 *</label>
            <input v-model="form.business_hours" class="input num" :class="{ 'is-error': fieldError === 'business_hours' }" :disabled="!canManage" placeholder="24 小时制，如 09:00-22:00（结束需晚于开始）" data-testid="shop-hours-input" />
            <div class="field-hint">结束时间需晚于开始时间（支持 09:00-22:00 或 09:00–22:00，服务端统一存为 HH:MM-HH:MM）。</div>
          </div>

          <div class="hint">客服电话展示在小程序店铺页与「联系客服」，点击可直接拨号；修改记录前后值与操作日志。</div>
        </div>
      </div>

      <div class="card">
        <div class="card-head"><div class="card-title">小程序展示</div><span class="chip chip-blue">375 实时预览</span></div>
        <div class="card-body" style="display:flex;justify-content:center">
          <div class="dec-canvas-phone" style="height:600px;border-width:6px" data-testid="shop-preview-card">
            <div class="dec-canvas-head">店铺信息</div>
            <div class="dec-canvas-scroll" style="padding:16px 14px">
              <div style="background:#fff;border-radius:16px;padding:20px 16px;text-align:center">
                <div class="dec-logo-preview" style="width:64px;height:64px;margin:0 auto 12px">
                  <img v-if="form.logo_url" :src="form.logo_url" alt="" />
                  <Icon v-else name="shop" :size="26" />
                </div>
                <div style="font-size:22px;font-weight:600" data-testid="shop-preview-name">{{ form.name || '—' }}</div>
                <div class="muted" style="font-size:12px;margin-top:8px;line-height:1.6" data-testid="shop-preview-intro">{{ form.intro || '暂无简介' }}</div>
              </div>

              <div style="background:#fff;border-radius:14px;padding:4px 14px;margin-top:12px;font-size:13px">
                <div style="display:flex;align-items:center;justify-content:space-between;padding:12px 0;border-bottom:1px solid var(--line)">
                  <span class="muted">客服电话</span>
                  <span class="num" style="font-weight:600">{{ form.service_phone }}</span>
                </div>
                <div style="display:flex;align-items:center;justify-content:space-between;padding:12px 0">
                  <span class="muted">营业时间</span>
                  <span class="num">{{ form.business_hours }}</span>
                </div>
              </div>
              <div class="hint" style="margin-top:12px;text-align:center">信息来自后台「店铺信息」，保存后即时更新</div>
            </div>
            <div class="dec-canvas-foot"><div style="width:100%;text-align:center;font-size:12px;color:var(--text-3)">联系客服</div></div>
          </div>
        </div>
      </div>
    </div>

    <AssetPickerDialog :open="logoPickerOpen" mode="single" :limit="1" :selected-ids="form.logo_asset_id ? [form.logo_asset_id] : []" title="选择店铺 Logo" caller-label="店铺信息" @close="logoPickerOpen = false" @confirm="onLogoPicked" />
  </section>
</template>
