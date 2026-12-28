<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import AssetPickerDialog from '../components/assets/AssetPickerDialog.vue';
import DecoSectionNav from '../components/decoration/DecoSectionNav.vue';
import type { PickerSelected, ProductAdminListItem, CategoryAdminItem } from '../api/types';
import { decorationApi, type NavAdminResponse } from '../api/decoration';
import { api } from '../api/endpoints';
import { route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatShortTime } from '../utils/format';
import {
  MAX_NAV_ITEMS,
  NAV_TARGET_LABELS,
  describeDecorationError,
  moveItemInArray,
  navItemLink,
  validateNavClient,
} from '../utils/decoration';

const loading = ref(true);
const loadError = ref('');
const saving = ref(false);
const savingMode = ref<'draft' | 'publish'>('draft');

const navInfo = ref<NavAdminResponse | null>(null);
const items = ref<Array<Record<string, any>>>([]);
const publishedItems = ref<Array<Record<string, any>>>([]);
const savedSig = ref('');
const warnings = ref<string[]>([]);
const errorBanner = ref('');
const infoBanner = ref('');

const limitModalOpen = ref(route.query.openNavLimit === '1');
const publishModalOpen = ref(false);

const assetPickerOpen = ref(false);
const iconTargetIdx = ref<number | null>(null);

const canEdit = computed(() => session.hasPermission('decoration:edit'));
const canPublish = computed(() => session.hasPermission('decoration:publish'));

const localDirty = computed(() => JSON.stringify(items.value) !== savedSig.value);
const hasUnpublished = computed(() => Boolean(navInfo.value?.has_unpublished || localDirty.value));

const pages = ref<Array<{ id: number; name: string; status: string }>>([]);
const products = ref<ProductAdminListItem[]>([]);
const categories = ref<CategoryAdminItem[]>([]);
const themePrimary = ref('#0071E3');

const publishDraftCheck = computed(() => validateNavClient(items.value, 'publish'));

async function load(): Promise<void> {
  loading.value = true;
  loadError.value = '';
  try {
    const res = await decorationApi.getNav();
    navInfo.value = res;
    items.value = res.items.map((it) => JSON.parse(JSON.stringify(it)));
    publishedItems.value = res.published_items || [];
    savedSig.value = JSON.stringify(items.value);
    warnings.value = res.warnings || [];
  } catch (err) {
    loadError.value = describeDecorationError(err).banner;
  } finally {
    loading.value = false;
  }
}

async function loadTargets(): Promise<void> {
  const [pg, pr, ct, th] = await Promise.all([
    decorationApi.listPages({ page_size: 100 }).catch(() => ({ items: [], total: 0, page: 1, page_size: 100 })),
    api.products({ status: 'on_sale', page: 1, page_size: 100 }).catch(() => ({ items: [] as ProductAdminListItem[], total: 0, page: 1, page_size: 100 })),
    api.categories().catch(() => ({ items: [] as CategoryAdminItem[] })),
    decorationApi.getTheme().catch(() => null),
  ]);
  pages.value = pg.items;
  products.value = pr.items;
  categories.value = ct.items.filter((c) => c.status === 1);
  if (th) themePrimary.value = th.primary_color;
}

function addTab(): void {
  errorBanner.value = '';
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

function onTabTypeChange(item: Record<string, any>, ev: Event): void {
  const type = (ev.target as HTMLSelectElement).value;
  item.link = { type, target_id: null };
  item.link_type = type;
  item.target_id = null;
}

function onTabTargetChange(item: Record<string, any>, ev: Event): void {
  const raw = (ev.target as HTMLSelectElement).value;
  const id = raw ? Number(raw) : null;
  const type = navItemLink(item).type;
  item.link = { type, target_id: id };
  item.target_id = id;
}

function targetOptions(item: Record<string, any>): Array<{ value: number; label: string }> {
  const link = navItemLink(item);
  const cur = link.target_id;
  if (link.type === 'page') {
    const list = pages.value.filter((p) => p.status === 'published' || p.id === cur).map((p) => ({ value: p.id, label: `${p.name}（#${p.id}${p.status === 'published' ? '' : '，未上线不可发布'}）` }));
    return list;
  }
  if (link.type === 'product') {
    return products.value.map((p) => ({ value: p.id, label: `${p.name}（#${p.id}）` }));
  }
  if (link.type === 'category') {
    return categories.value.map((c) => ({ value: c.id, label: `${c.name}（#${c.id}）` }));
  }
  return [];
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
  saving.value = true;
  errorBanner.value = '';
  infoBanner.value = '';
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
    errorBanner.value = describeDecorationError(err, '导航保存失败').banner;
  } finally {
    saving.value = false;
  }
}

async function confirmPublishNav(): Promise<void> {
  if (saving.value || !canPublish.value) return;
  saving.value = true;
  savingMode.value = 'publish';
  errorBanner.value = '';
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
    publishModalOpen.value = false;
    window.scrollTo({ top: 0, behavior: 'smooth' });
  } finally {
    saving.value = false;
  }
}

onMounted(() => {
  void load();
  void loadTargets();
});
</script>

<template>
  <section class="page" data-testid="nav-page">
    <DecoSectionNav />
    <div class="page-head">
      <div>
        <h2 class="page-title">底部导航</h2>
        <p class="page-sub">2–5 个 tab，配置文字、图标与跳转目标；保存后需发布生效，未发布沿用旧导航。跳转目标仅支持站内已发布对象。</p>
      </div>
      <div class="page-actions">
        <span v-if="hasUnpublished" class="chip chip-amber" data-testid="nav-unpublished-chip">有未发布修改</span>
        <a class="btn btn-secondary" href="http://localhost:5174/#dec1" target="_blank" rel="noopener">看小程序</a>
        <button type="button" class="btn btn-secondary" :disabled="saving || !canEdit" data-testid="nav-save-btn" @click="saveDraft">保存草稿</button>
        <button type="button" class="btn btn-primary" :disabled="saving || !canPublish" data-testid="nav-publish-btn" @click="publishModalOpen = true; errorBanner = ''">发布导航</button>
      </div>
    </div>

    <div v-if="errorBanner" class="dec-alert dec-alert-error" data-testid="nav-error-banner">
      <Icon name="alert" :size="14" />
      <div style="flex:1">{{ errorBanner }}</div>
      <button v-if="errorBanner.includes('NAV_COUNT_INVALID') && items.length < 2" type="button" class="btn btn-sm btn-secondary" style="margin-left:8px" data-testid="nav-error-add-tab" @click="addTab">添加 tab 至 2 个</button>
    </div>
    <div v-for="(w, i) in warnings" :key="i" class="dec-alert dec-alert-warn" data-testid="nav-warnings">{{ w }}</div>
    <div v-if="infoBanner" class="dec-alert dec-alert-success" data-testid="nav-info-banner">{{ infoBanner }}</div>
    <div v-if="!canPublish" class="dec-alert dec-alert-warn"><Icon name="lock" :size="14" /><div>当前角色缺少 <b>decoration:publish</b>，发布按钮已禁用（服务端仍会拦截直接调用返回 403）。</div></div>

    <div v-if="loading" class="card" style="padding:24px"><div class="skeleton" style="height:360px"></div></div>
    <div v-else-if="loadError" class="card empty-state" data-testid="nav-load-error">
      <div style="font-size:15px;font-weight:600;margin-bottom:8px">导航配置加载失败</div>
      <div class="page-sub" style="margin:0 auto 16px">{{ loadError }}</div>
      <button type="button" class="btn btn-primary" data-testid="nav-retry-load" @click="load">重试</button>
    </div>

    <div v-else style="display:grid;grid-template-columns:1fr 375px;gap:20px;align-items:start">
      <div class="card">
        <div class="card-head">
          <div class="card-title">导航项 · {{ items.length }} / {{ MAX_NAV_ITEMS }} <span class="card-sub">最少 2 个，最多 5 个</span></div>
          <span class="hint">上次发布：{{ navInfo?.published_at ? formatShortTime(navInfo.published_at) : '未发布（小程序使用默认导航）' }}</span>
        </div>
        <div class="card-body">
          <div v-for="(it, idx) in items" :key="idx" class="dec-cat-icon-row" style="align-items:flex-start;padding:13px;margin-bottom:10px" :data-nav-index="idx" data-testid="nav-item-row">
            <div style="width:62px;flex:0 0 62px;text-align:center">
              <div class="dec-cat-icon-thumb" style="margin:0 auto 6px">
                <img v-if="it.icon_url" :src="it.icon_url" alt="" />
                <Icon v-else name="img" :size="16" />
              </div>
              <button type="button" class="btn btn-sm btn-secondary" style="font-size:11px;padding:0 6px" :data-testid="`nav-icon-btn-${idx}`" @click="openIconPicker(idx)">{{ it.icon_asset_id || it.icon_url ? '换图标' : '选图标' }}</button>
            </div>

            <div style="flex:1;min-width:0;display:flex;flex-direction:column;gap:8px">
              <div style="display:flex;gap:8px;align-items:center">
                <input v-model="it.text" class="input" style="flex:1" placeholder="导航文字（≤6 字，超出截断）" :data-testid="`nav-text-${idx}`" />
                <span class="hint num" style="width:44px;text-align:right">{{ Array.from(String(it.text || '')).length }}/6</span>
              </div>
              <div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">
                <select class="select" style="width:128px" :value="navItemLink(it).type" :data-testid="`nav-type-${idx}`" @change="onTabTypeChange(it, $event)">
                  <option v-for="(label, key) in NAV_TARGET_LABELS" :key="key" :value="key">{{ label }}</option>
                </select>
                <select
                  v-if="['page', 'product', 'category'].includes(navItemLink(it).type)"
                  class="select"
                  style="flex:1;min-width:160px"
                  :value="navItemLink(it).target_id || ''"
                  :data-testid="`nav-target-${idx}`"
                  @change="onTabTargetChange(it, $event)"
                >
                  <option value="">请选择具体目标</option>
                  <option v-for="opt in targetOptions(it)" :key="opt.value" :value="opt.value">{{ opt.label }}</option>
                </select>
                <span v-else class="hint" data-testid="nav-link-hint">跳转站内{{ NAV_TARGET_LABELS[navItemLink(it).type] }}<template v-if="navItemLink(it).type !== 'cart'">（仅跳转，不渲染其内容）</template></span>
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
            {{ items.length >= MAX_NAV_ITEMS ? `添加导航项（已达上限 ${MAX_NAV_ITEMS}，点击看拦截提示）` : '添加导航项' }}
          </button>
          <div class="hint" style="margin-top:8px">少于 2 个或多于 5 个均不可保存（400 NAV_COUNT_INVALID）；草稿允许暂不选图标，但发布时缺图标返回 400 ICON_REQUIRED；文字超过 6 字保存时由服务端截断并返回 warnings。</div>
        </div>
      </div>

      <div class="card">
        <div class="card-head"><div class="card-title">导航预览</div><span class="chip chip-blue">{{ items.length }} 个 tab</span></div>
        <div class="card-body" style="display:flex;flex-direction:column;align-items:center;gap:16px">
          <div class="dec-canvas-phone" style="height:360px;border-width:6px">
            <div class="dec-canvas-head" style="height:42px;font-size:13px">页面内容区</div>
            <div class="dec-canvas-scroll" style="background:#f5f5f7;padding:12px">
              <div class="skeleton" style="height:80px;margin-bottom:10px"></div>
              <div class="skeleton" style="height:80px"></div>
              <div class="hint" style="text-align:center;margin-top:12px">草稿实时预览</div>
            </div>
            <div class="dec-canvas-foot" style="height:52px">
              <div class="dec-phone-nav" data-testid="nav-draft-preview-bar">
                <div v-for="(it, idx) in items" :key="idx" class="dec-phone-nav-item" :class="{ 'is-active': idx === 0 }" :style="idx === 0 ? { color: themePrimary } : {}" data-testid="nav-preview-tab">
                  <img v-if="it.icon_url" :src="it.icon_url" alt="" />
                  <Icon v-else name="grid" :size="16" />
                  <span>{{ it.text || '—' }}</span>
                </div>
              </div>
            </div>
          </div>

          <div style="width:100%;border-top:1px solid var(--line);padding-top:12px">
            <div style="font-size:12px;font-weight:600;margin-bottom:8px">小程序当前已生效导航（线上 published_items）</div>
            <div style="border:1px solid var(--line);border-radius:12px;padding:8px;background:#fff" data-testid="nav-published-preview-bar">
              <div v-if="publishedItems.length" class="dec-phone-nav" style="padding:4px 0">
                <div v-for="(it, idx) in publishedItems" :key="idx" class="dec-phone-nav-item" :class="{ 'is-active': idx === 0 }" :style="idx === 0 ? { color: themePrimary } : {}">
                  <img v-if="it.icon_url" :src="it.icon_url" alt="" />
                  <span>{{ it.text }}</span>
                </div>
              </div>
              <div v-else class="hint" style="text-align:center;padding:6px">未发布自定义导航 · 小程序当前展示默认导航（首页 / 分类 / 社区 / 我的，fallback=true）</div>
            </div>
            <div class="hint" style="margin-top:8px">文字 ≤6 字，超出截断并提示；图标来自 05 素材。目标失效时运行时隐藏该 tab，剩余不足 2 个回退默认导航。</div>
          </div>
        </div>
      </div>
    </div>

    <!-- M6 导航数量拦截弹层 -->
    <div v-if="limitModalOpen" class="modal-mask" @click.self="limitModalOpen = false">
      <div class="dialog" role="dialog" aria-label="无法添加导航项" data-testid="nav-limit-modal">
        <div class="dialog-head">
          <div><div class="dialog-title">无法添加导航项</div><div class="dialog-sub">已达上限 {{ MAX_NAV_ITEMS }} 个</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="limitModalOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="dec-alert dec-alert-warn" style="margin:0" data-testid="nav-limit-message">400 NAV_COUNT_INVALID：底部导航支持 2–5 个 tab，请先删除不用的导航项。</div>
          <div class="hint">本次未向本地或服务端插入第 6 个 tab；下方直接调服务端接口也可验证越界拒绝（不会写入）。</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-primary" data-testid="nav-limit-ok" @click="limitModalOpen = false">知道了</button>
        </div>
      </div>
    </div>

    <!-- M9 发布导航确认 -->
    <div v-if="publishModalOpen" class="modal-mask" @click.self="!saving && (publishModalOpen = false)">
      <div class="dialog" role="dialog" aria-label="发布底部导航" data-testid="nav-publish-modal">
        <div class="dialog-head">
          <div><div class="dialog-title">发布底部导航</div><div class="dialog-sub">{{ items.length }} 个 tab · 保存并发布后小程序立即生效</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="publishModalOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div class="dec-alert" :class="publishDraftCheck.ok ? 'dec-alert-success' : 'dec-alert-warn'" style="margin:0" data-testid="nav-publish-precheck">
            {{ publishDraftCheck.ok ? `图标与跳转目标本地预检通过：${items.map((i) => i.text).join(' · ')}` : `本地预检提示：${publishDraftCheck.message}（点击确认后由服务端最终裁决）` }}
          </div>
          <div class="hint">发布后立即替换小程序底部导航；若图标缺失（ICON_REQUIRED）、数量越界（NAV_COUNT_INVALID）或目标非已发布对象，服务端将拒绝且线上导航保持不变。</div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="saving" @click="publishModalOpen = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="saving || !canPublish" data-testid="confirm-publish-nav-btn" @click="confirmPublishNav">{{ saving && savingMode === 'publish' ? '发布中…' : '确认发布导航' }}</button>
        </div>
      </div>
    </div>

    <AssetPickerDialog :open="assetPickerOpen" mode="single" :limit="1" :selected-ids="iconTargetIdx !== null && items[iconTargetIdx]?.icon_asset_id ? [items[iconTargetIdx].icon_asset_id] : []" title="选择导航图标（05 素材）" caller-label="06 底部导航" @close="assetPickerOpen = false" @confirm="onIconPicked" />
  </section>
</template>
