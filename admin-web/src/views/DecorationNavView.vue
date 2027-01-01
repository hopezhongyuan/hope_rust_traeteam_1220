<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import AssetPickerDialog from '../components/assets/AssetPickerDialog.vue';
import LinkPicker from '../components/decoration/LinkPicker.vue';
import MiniProgramLink from '../components/decoration/MiniProgramLink.vue';
import type { PickerSelected } from '../api/types';
import { decorationApi, type DecorationLink, type NavAdminResponse } from '../api/decoration';
import { route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatBeijingDateTime } from '../utils/format';
import { vFocusTrap } from '../utils/dialogFocus';
import {
  MAX_NAV_ITEMS,
  describeDecorationError,
  moveItemInArray,
  navItemLink,
  validateNavClient,
  validateNavTextInput,
} from '../utils/decoration';

const loading = ref(true);
const loadError = ref('');
const loadErrorCode = ref('');
const saving = ref(false);
const savingMode = ref<'draft' | 'publish'>('draft');

const navInfo = ref<NavAdminResponse | null>(null);
const items = ref<Array<Record<string, any>>>([]);
const publishedItems = ref<Array<Record<string, any>>>([]);
const savedSig = ref('');
const warnings = ref<string[]>([]);
const errorBanner = ref('');
const errorCode = ref('');
const infoBanner = ref('');

const limitModalOpen = ref(route.query.openNavLimit === '1');
const publishModalOpen = ref(false);

const assetPickerOpen = ref(false);
const iconTargetIdx = ref<number | null>(null);

const canEdit = computed(() => session.hasPermission('decoration:edit'));
const canPublish = computed(() => session.hasPermission('decoration:publish'));

const localDirty = computed(() => JSON.stringify(items.value) !== savedSig.value);
const hasUnpublished = computed(() => Boolean(navInfo.value?.has_unpublished || localDirty.value));

const publishDraftCheck = computed(() => validateNavClient(items.value, 'publish'));

function navTextError(text: unknown): string {
  return validateNavTextInput(text);
}

async function load(): Promise<void> {
  loading.value = true;
  loadError.value = '';
  loadErrorCode.value = '';
  try {
    const res = await decorationApi.getNav();
    navInfo.value = res;
    items.value = res.items.map((it) => JSON.parse(JSON.stringify(it)));
    publishedItems.value = res.published_items || [];
    savedSig.value = JSON.stringify(items.value);
    warnings.value = res.warnings || [];
  } catch (err) {
    const info = describeDecorationError(err, '导航配置加载失败');
    loadError.value = info.banner;
    loadErrorCode.value = info.codeText;
  } finally {
    loading.value = false;
  }
}

function addTab(): void {
  errorBanner.value = '';
  errorCode.value = '';
  infoBanner.value = '';
  if (items.value.length >= MAX_NAV_ITEMS) {
    limitModalOpen.value = true;
    return;
  }
  items.value = [
    ...items.value,
    { text: `导航${items.value.length + 1}`, link: { type: 'mine', target_id: null } },
  ];
}

function removeTab(idx: number): void {
  items.value = items.value.filter((_, i) => i !== idx);
}

function moveTab(idx: number, delta: -1 | 1): void {
  const next = moveItemInArray(items.value, idx, delta);
  if (next) items.value = next;
}

function navLinkOf(item: Record<string, any>): DecorationLink | null {
  const link = navItemLink(item);
  if (!link.type) return null;
  return { type: link.type as DecorationLink['type'], target_id: link.target_id };
}

function onNavLinkChange(item: Record<string, any>, link: DecorationLink | null): void {
  if (!link || !link.type) {
    item.link = { type: '', target_id: null };
    item.link_type = '';
    item.target_id = null;
    return;
  }
  const targetId = link.target_id ?? null;
  item.link = { type: link.type, target_id: targetId };
  item.link_type = link.type;
  item.target_id = targetId;
}

function openIconPicker(idx: number): void {
  iconTargetIdx.value = idx;
  assetPickerOpen.value = true;
}

function onIconPicked(picked: PickerSelected[]): void {
  const a = picked[0];
  if (a && iconTargetIdx.value !== null) {
    const idx = iconTargetIdx.value;
    items.value[idx] = { ...items.value[idx], icon_asset_id: a.asset_id, icon_url: a.url };
  }
  assetPickerOpen.value = false;
}

async function saveDraft(): Promise<void> {
  if (saving.value || !canEdit.value) return;
  errorBanner.value = '';
  errorCode.value = '';
  infoBanner.value = '';
  const clientCheck = validateNavClient(items.value, 'draft');
  if (!clientCheck.ok) {
    errorBanner.value = clientCheck.message || '导航内容未通过校验，请修改后再保存';
    errorCode.value = clientCheck.code || '';
    return;
  }
  saving.value = true;
  try {
    const res = await decorationApi.saveNav(items.value.map((it) => JSON.parse(JSON.stringify(it))));
    items.value = res.items.map((it) => JSON.parse(JSON.stringify(it)));
    publishedItems.value = res.published_items || [];
    navInfo.value = res;
    savedSig.value = JSON.stringify(items.value);
    warnings.value = res.warnings || [];
    infoBanner.value = '导航草稿已保存，小程序仍沿用上一版已发布导航（需点击「发布导航」生效）。';
    showToast('导航草稿已保存（线上未变）');
  } catch (err) {
    const info = describeDecorationError(err, '导航保存失败');
    errorBanner.value = info.banner;
    errorCode.value = info.codeText;
  } finally {
    saving.value = false;
  }
}

async function confirmPublishNav(): Promise<void> {
  if (saving.value || !canPublish.value) return;
  if (!publishDraftCheck.value.ok) {
    errorBanner.value = publishDraftCheck.value.message || '导航内容未通过校验，请修改后再发布';
    errorCode.value = publishDraftCheck.value.code || '';
    publishModalOpen.value = false;
    return;
  }
  saving.value = true;
  savingMode.value = 'publish';
  errorBanner.value = '';
  errorCode.value = '';
  infoBanner.value = '';
  try {
    const res = await decorationApi.publishNav(items.value.map((it) => JSON.parse(JSON.stringify(it))));
    items.value = res.items.map((it) => JSON.parse(JSON.stringify(it)));
    publishedItems.value = res.published_items || [];
    navInfo.value = res;
    savedSig.value = JSON.stringify(items.value);
    warnings.value = res.warnings || [];
    publishModalOpen.value = false;
    infoBanner.value = `底部导航已发布生效（${res.items.length} 个 tab），小程序即时读取新导航。`;
    showToast('底部导航已发布，小程序即时生效');
  } catch (err) {
    const info = describeDecorationError(err, '导航发布失败');
    errorBanner.value = info.banner;
    errorCode.value = info.codeText;
    publishModalOpen.value = false;
    window.scrollTo({ top: 0, behavior: 'smooth' });
  } finally {
    saving.value = false;
  }
}

onMounted(() => {
  void load();
});
</script>

<template>
  <section class="page" data-testid="nav-page">
    <Teleport to="#admin-top-actions" defer>
      <span v-if="hasUnpublished" class="chip chip-amber" data-testid="nav-unpublished-chip">有未发布修改</span>
        <MiniProgramLink />
        <button type="button" class="btn btn-secondary" :disabled="saving || !canEdit" data-testid="nav-save-btn" @click="saveDraft">立即保存</button>
        <button type="button" class="btn btn-primary" :disabled="saving || !canPublish" data-testid="nav-publish-btn" @click="publishModalOpen = true; errorBanner = ''; errorCode = ''">发布导航</button>
    </Teleport>

    <div v-if="errorBanner" class="dec-alert dec-alert-error" data-testid="nav-error-banner">
      <Icon name="alert" :size="14" />
      <div style="flex:1">
        {{ errorBanner }}
      </div>
      <button v-if="(errorCode.includes('NAV_COUNT_INVALID') || errorBanner.includes('NAV_COUNT_INVALID')) && items.length < 2" type="button" class="btn btn-sm btn-secondary" style="margin-left:8px" data-testid="nav-error-add-tab" @click="addTab">添加页签至 2 个</button>
    </div>
    <div v-for="(w, i) in warnings" :key="i" class="dec-alert dec-alert-warn" data-testid="nav-warnings">{{ w }}</div>
    <div v-if="infoBanner" class="dec-alert dec-alert-success" data-testid="nav-info-banner">{{ infoBanner }}</div>
    <div v-if="!canPublish" class="dec-alert dec-alert-warn"><Icon name="lock" :size="14" /><div>当前账号无发布权限，发布按钮已禁用。</div></div>

    <div v-if="loading" class="card" style="padding:24px"><div class="skeleton" style="height:360px"></div></div>
    <div v-else-if="loadError" class="card empty-state" data-testid="nav-load-error">
      <div style="font-size:15px;font-weight:600;margin-bottom:8px">导航配置加载失败</div>
      <div class="hint" style="margin:0 auto 8px">{{ loadError }}</div>
      <button type="button" class="btn btn-primary" data-testid="nav-retry-load" @click="load">重试</button>
    </div>

    <div v-else style="display:grid;grid-template-columns:1fr 375px;gap:20px;align-items:start">
      <div class="card">
        <div class="card-head">
          <div class="card-title">导航项 · {{ items.length }} / {{ MAX_NAV_ITEMS }} <span class="card-sub">最少 2 个，最多 5 个</span></div>
          <span class="hint">上次发布：{{ navInfo?.published_at ? formatBeijingDateTime(navInfo.published_at) : '未发布（小程序使用默认导航）' }}</span>
        </div>
        <div class="card-body">
          <div v-for="(it, idx) in items" :key="idx" class="dec-cat-icon-row" style="align-items:flex-start;padding:13px;margin-bottom:10px" :data-nav-index="idx" data-testid="nav-item-row">
            <div style="width:62px;flex:0 0 62px;text-align:center">
              <div class="dec-cat-icon-thumb" style="margin:0 auto 6px">
                <img v-if="it.icon_url" :src="it.icon_url" alt="" />
                <Icon v-else name="img" :size="16" />
              </div>
              <button type="button" class="btn btn-sm btn-secondary" style="font-size:12px;padding:0 6px" :data-testid="`nav-icon-btn-${idx}`" @click="openIconPicker(idx)">{{ it.icon_asset_id || it.icon_url ? '换图标' : '选图标' }}</button>
            </div>

            <div style="flex:1;min-width:0;display:flex;flex-direction:column;gap:8px">
              <div style="display:flex;gap:8px;align-items:center">
                <div style="flex:1;min-width:0">
                  <input
                    v-model="it.text"
                    class="input"
                    :class="{ 'is-field-error': Boolean(navTextError(it.text)) }"
                    style="width:100%"
                    placeholder="导航文字（最多 6 个字）"
                    :data-testid="`nav-text-${idx}`"
                  />
                  <div v-if="navTextError(it.text)" class="dec-field-error" :data-testid="`nav-text-error-${idx}`">{{ navTextError(it.text) }}</div>
                </div>
                <span class="hint num" :style="{ width: '44px', textAlign: 'right', color: navTextError(it.text) ? 'var(--red)' : '' }">{{ Array.from(String(it.text || '')).length }}/6</span>
              </div>
              <div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">
                <LinkPicker
                  :model-value="navLinkOf(it)"
                  :coupon="false"
                  :community="true"
                  :mine="true"
                  :cart="true"
                  :allow-empty="false"
                  :inline="true"
                  :show-unpublished-pages="true"
                  :show-summary-hint="false"
                  :test-id="`nav-link-${idx}`"
                  :type-test-id="`nav-type-${idx}`"
                  :target-test-id="`nav-target-${idx}`"
                  hint-test-id="nav-link-hint"
                  @update:model-value="onNavLinkChange(it, $event)"
                />
              </div>
            </div>

            <div style="display:flex;flex-direction:column;gap:5px;flex:0 0 auto">
              <div style="display:flex;gap:4px">
                <button type="button" class="btn btn-sm btn-secondary" :disabled="idx === 0" :data-testid="`nav-up-${idx}`" @click="moveTab(idx, -1)">上移</button>
                <button type="button" class="btn btn-sm btn-secondary" :disabled="idx === items.length - 1" :data-testid="`nav-down-${idx}`" @click="moveTab(idx, 1)">下移</button>
              </div>
              <button type="button" class="btn btn-sm btn-secondary" style="color:var(--red)" :data-testid="`nav-del-${idx}`" @click="removeTab(idx)">删除</button>
            </div>
          </div>

          <button type="button" class="btn btn-secondary" style="width:100%" data-testid="nav-add-btn" @click="addTab">
            {{ items.length >= MAX_NAV_ITEMS ? `添加导航项（已达上限 ${MAX_NAV_ITEMS} 个）` : '添加导航项' }}
          </button>
          <div class="hint" style="margin-top:8px">导航项需为 2–5 个；草稿可暂不选图标，发布时每个导航项都需要图标；文字最多 6 个字，超出时会在输入框下方即时提示。</div>
        </div>
      </div>

      <div class="card">
        <div class="card-head"><div class="card-title">导航预览</div><span class="chip chip-blue">{{ items.length }} 个 tab</span></div>
        <div class="card-body" style="display:flex;flex-direction:column;align-items:center;gap:16px">
          <div class="dec-canvas-phone" style="height:360px;border-width:6px">
            <div class="dec-canvas-head" style="height:42px;font-size:13px">微页面内容区</div>
            <div class="dec-canvas-scroll" style="background:#f5f5f7;padding:12px">
              <div class="skeleton" style="height:80px;margin-bottom:10px"></div>
              <div class="skeleton" style="height:80px"></div>
              <div class="hint" style="text-align:center;margin-top:12px">草稿实时预览</div>
            </div>
            <div class="dec-canvas-foot" style="height:62px;flex:0 0 62px">
              <div class="dec-phone-nav" data-testid="nav-draft-preview-bar">
                <div v-for="(it, idx) in items" :key="idx" class="dec-phone-nav-item" :class="{ 'is-active': idx === 0 }" data-testid="nav-preview-tab">
                  <img v-if="it.icon_url" :src="it.icon_url" alt="" />
                  <Icon v-else name="grid" :size="21" />
                  <span>{{ it.text || '—' }}</span>
                </div>
              </div>
            </div>
          </div>

          <div style="width:100%;border-top:1px solid var(--line);padding-top:12px">
            <div style="font-size:12px;font-weight:600;margin-bottom:8px">小程序当前已生效导航（线上 published_items）</div>
            <div style="border:1px solid var(--line);border-radius:12px;padding:8px;background:#fff" data-testid="nav-published-preview-bar">
              <div v-if="publishedItems.length" class="dec-phone-nav" style="padding:4px 0">
                <div v-for="(it, idx) in publishedItems" :key="idx" class="dec-phone-nav-item" :class="{ 'is-active': idx === 0 }">
                  <img v-if="it.icon_url" :src="it.icon_url" alt="" />
                  <span>{{ it.text }}</span>
                </div>
              </div>
              <div v-else class="hint" style="text-align:center;padding:6px">未发布自定义导航 · 小程序当前回落本地默认四项（首页 / 分类 / 购物车 / 我的）</div>
            </div>
            <div class="hint" style="margin-top:8px">文字最多 6 个字；图标从素材库选择。目标失效时小程序会隐藏该页签，剩余不足 2 个时回退默认导航。</div>
          </div>
        </div>
      </div>
    </div>

    <!-- M6 导航数量拦截弹层 -->
    <div v-if="limitModalOpen" class="modal-mask" @click.self="limitModalOpen = false">
      <div v-focus-trap="() => (limitModalOpen = false)" class="dialog" role="dialog" aria-label="无法添加导航项" data-testid="nav-limit-modal">
        <div class="dialog-head">
          <div><div class="dialog-title">无法添加导航项</div><div class="dialog-sub">已达上限 {{ MAX_NAV_ITEMS }} 个</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="limitModalOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="dec-alert dec-alert-warn" style="margin:0" data-testid="nav-limit-message">底部导航支持 2–5 个页签，请先删除不用的导航项。</div>
          <div class="hint">本次未添加第 {{ MAX_NAV_ITEMS + 1 }} 个页签。</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-primary" data-testid="nav-limit-ok" @click="limitModalOpen = false">知道了</button>
        </div>
      </div>
    </div>

    <!-- M9 发布导航确认 -->
    <div v-if="publishModalOpen" class="modal-mask" @click.self="!saving && (publishModalOpen = false)">
      <div v-focus-trap="() => { if (!saving) publishModalOpen = false; }" class="dialog" role="dialog" aria-label="发布底部导航" data-testid="nav-publish-modal">
        <div class="dialog-head">
          <div><div class="dialog-title">发布底部导航</div><div class="dialog-sub">{{ items.length }} 个页签 · 保存并发布后小程序立即生效</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="publishModalOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="dec-alert" :class="publishDraftCheck.ok ? 'dec-alert-success' : 'dec-alert-warn'" style="margin:0" data-testid="nav-publish-precheck">
            {{ publishDraftCheck.ok ? `图标与跳转目标预检通过：${items.map((i) => i.text).join(' · ')}` : `请先修改：${publishDraftCheck.message}` }}
          </div>
          <div class="hint">发布后立即替换小程序底部导航；若图标缺失、数量不在 2–5 个或跳转目标不可用，服务端会拒绝发布且线上导航保持不变。</div>
          <div v-if="!publishDraftCheck.ok" class="hint dec-error-code" style="color:var(--red)" data-testid="nav-publish-blocked-hint">还有未通过项，请先关闭弹层修改后再发布。</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="saving" @click="publishModalOpen = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="saving || !canPublish || !publishDraftCheck.ok" data-testid="confirm-publish-nav-btn" @click="confirmPublishNav">{{ saving && savingMode === 'publish' ? '发布中…' : '确认发布导航' }}</button>
        </div>
      </div>
    </div>

    <AssetPickerDialog :open="assetPickerOpen" mode="single" :limit="1" :selected-ids="iconTargetIdx !== null && items[iconTargetIdx]?.icon_asset_id ? [items[iconTargetIdx].icon_asset_id] : []" title="选择导航图标" caller-label="底部导航" @close="assetPickerOpen = false" @confirm="onIconPicked" />
  </section>
</template>
