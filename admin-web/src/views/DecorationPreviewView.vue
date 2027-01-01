<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import BlockPreviewCard from '../components/decoration/BlockPreviewCard.vue';
import MpTabBarPreview from '../components/decoration/MpTabBarPreview.vue';
import PublishPageDialog from '../components/decoration/PublishPageDialog.vue';
import VersionsDialog from '../components/decoration/VersionsDialog.vue';
import {
  decorationApi,
  type DecoCouponCard,
  type DecorationWarning,
  type MpPublishedPage,
  type PageDetail,
  type PagePreviewResponse,
  type PagePublishResponse,
  type ThemeView,
} from '../api/decoration';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatFullTime, formatBeijingDateTime } from '../utils/format';
import { blockTypeLabel, buildLocateQuery, buildPublishChecks, describeDecorationError, previewBackTarget, resolvePreviewBadge, toCouponCard, type CouponLookupCard } from '../utils/decoration';

const pageId = computed(() => Number(route.query.id));
const detail = ref<PageDetail | null>(null);
const preview = ref<PagePreviewResponse | null>(null);
const theme = ref<ThemeView | null>(null);
const onlineNav = ref<{ items: Record<string, any>[]; fallback?: boolean } | null>(null);
const navCount = ref<number>(4);
const loading = ref(true);
const loadError = ref('');
const loadErrorCode = ref('');

const mode = ref<'draft' | 'online'>('draft');
const onlineData = ref<MpPublishedPage | null>(null);
const onlineError = ref('');
const onlineErrorCode = ref('');
const onlineLoading = ref(false);

const publishOpen = ref(false);
const versionsOpen = ref(false);
const canPublish = computed(() => session.hasPermission('decoration:publish'));

// 预览草稿 props.coupons 作为券查询缓存（预览页无独立券详情查询，发布阻断由服务端返回定位）
const couponLookup = computed<Record<number, CouponLookupCard | undefined>>(() => {
  const out: Record<number, CouponLookupCard> = {};
  for (const b of preview.value?.blocks || []) {
    if (b?.type !== 'coupon') continue;
    const coupons = Array.isArray(b.props?.coupons) ? (b.props.coupons as DecoCouponCard[]) : [];
    for (const c of coupons) {
      if (c && Number(c.template_id) > 0) out[Number(c.template_id)] = toCouponCard(c);
    }
  }
  return out;
});
const publishWarnings = ref<DecorationWarning[]>([]);
const allWarnings = computed<DecorationWarning[]>(() => {
  const out: DecorationWarning[] = [];
  const seen = new Set<string>();
  const push = (w: DecorationWarning) => {
    const key = `${w.code}|${w.block_index ?? ''}|${w.coupon_template_id ?? ''}`;
    if (seen.has(key)) return;
    seen.add(key);
    out.push(w);
  };
  for (const w of preview.value?.warnings || detail.value?.warnings || []) push(w);
  for (const w of publishWarnings.value) push(w);
  return out;
});

const checks = computed(() => buildPublishChecks(detail.value?.blocks || [], navCount.value, couponLookup.value));
const failedChecks = computed(() => checks.value.filter((c) => !c.ok));
const passCount = computed(() => checks.value.filter((c) => c.ok).length);
const backTarget = computed(() => previewBackTarget(route.query.from, detail.value?.id || 0, route.query.block));
const badgeText = computed(() => resolvePreviewBadge(preview.value?.badge, Boolean(preview.value?.unpublished)));
// 未发布（从未发布过或已下线）时线上版本区域展示简化空状态
const onlineUnpublished = computed(() => {
  const code = String(onlineErrorCode.value || '');
  return !detail.value?.published_version_no || code.includes('PAGE_NOT_PUBLISHED');
});
// 空态按页面状态区分：已下线 / 尚未发布
const onlineEmptyTitle = computed(() => (detail.value?.status === 'offline' ? '该微页面已下线' : '该微页面尚未发布'));
const onlineEmptyDesc = computed(() =>
  detail.value?.status === 'offline'
    ? '该微页面已下线，小程序暂不可访问。重新发布后，这里会显示小程序线上效果。'
    : '发布后，这里会显示小程序线上效果。当前草稿仅后台可见。',
);

function locateInEditor(blockIndex: number, couponTemplateId?: number, field?: string): void {
  if (!detail.value || blockIndex < 0) return;
  navigate('/admin/decoration/edit', {
    id: detail.value.id,
    ...buildLocateQuery(blockIndex, couponTemplateId, field),
  });
}

async function loadAll(): Promise<void> {
  if (!Number.isFinite(pageId.value) || pageId.value <= 0) {
    loadError.value = '缺少微页面 ID';
    loading.value = false;
    return;
  }
  loading.value = true;
  loadError.value = '';
  loadErrorCode.value = '';
  publishWarnings.value = [];
  try {
    const [d, p] = await Promise.all([decorationApi.getPage(pageId.value), decorationApi.previewPage(pageId.value)]);
    detail.value = d;
    preview.value = p;
    // 默认模式由有无未发布修改决定：无修改默认线上快照，有未发布修改保持草稿预览
    mode.value = p.unpublished ? 'draft' : 'online';
    if (mode.value === 'online') void loadOnline();
    const [t, n] = await Promise.all([decorationApi.getTheme().catch(() => null), decorationApi.getOnlineNav().catch(() => null)]);
    theme.value = t;
    onlineNav.value = n;
    navCount.value = n ? (n.fallback ? 4 : (n.items?.length || 4)) : 4;
  } catch (err) {
    const info = describeDecorationError(err, '预览加载失败');
    loadError.value = info.banner;
    loadErrorCode.value = info.codeText;
  } finally {
    loading.value = false;
  }
}

async function loadOnline(): Promise<void> {
  onlineLoading.value = true;
  onlineError.value = '';
  onlineErrorCode.value = '';
  onlineData.value = null;
  try {
    onlineData.value = await decorationApi.getOnlinePage(pageId.value);
  } catch (err) {
    const info = describeDecorationError(err, '读取线上版本失败');
    onlineError.value = info.banner;
    onlineErrorCode.value = info.codeText;
  } finally {
    onlineLoading.value = false;
  }
}

function switchMode(next: 'draft' | 'online'): void {
  mode.value = next;
  if (next === 'online') void loadOnline();
}

function onPublished(res: PagePublishResponse): void {
  showToast(res.idempotent ? `内容无变化，线上仍为 v${res.version_no}` : `已发布 v${res.version_no}，小程序立即生效`);
  publishWarnings.value = Array.isArray(res.warnings) ? res.warnings : [];
  void loadAll();
}

function onRolledback(res: PagePublishResponse): void {
  showToast(`已回滚并生成新版本 v${res.version_no}，立即生效`);
  publishWarnings.value = [];
  void loadAll();
}

onMounted(() => { void loadAll(); });
</script>

<template>
  <section class="page" data-testid="preview-page">
    <div v-if="loading" class="card" style="padding:24px"><div class="skeleton" style="height:500px"></div></div>
    <div v-else-if="loadError || !preview || !detail" class="card empty-state" data-testid="preview-load-error">
      <div style="font-size:15px;font-weight:600;margin-bottom:8px">微页面预览加载失败</div>
      <div class="hint" style="margin:0 auto 8px">{{ loadError || '微页面不存在' }}</div>
      <div style="display:flex;gap:8px;justify-content:center">
        <button type="button" class="btn btn-secondary" @click="navigate('/admin/decoration')">返回列表</button>
        <button type="button" class="btn btn-primary" data-testid="preview-retry-load" @click="loadAll">重试</button>
      </div>
    </div>

    <template v-else>
      <Teleport to="#admin-top-actions" defer>
      <span class="chip" :class="preview.unpublished ? 'chip-amber' : 'chip-green'" style="height:28px;font-size:12px" data-testid="preview-badge">{{ badgeText }}</span>
          <button type="button" class="btn btn-secondary" :data-testid="backTarget.label === '返回列表' ? 'preview-back-list' : 'preview-back-edit'" @click="navigate(backTarget.path, backTarget.query)">{{ backTarget.label }}</button>
          <button type="button" class="btn btn-secondary" @click="versionsOpen = true">版本历史</button>
          <button type="button" class="btn btn-primary" :disabled="!canPublish || !preview.unpublished" :title="!preview.unpublished ? '草稿与线上一致，无需发布' : !canPublish ? '当前账号无发布权限' : ''" data-testid="preview-publish-btn" @click="publishOpen = true">发布…</button>
    </Teleport>

      <div style="display:grid;grid-template-columns:1fr 425px;gap:20px;align-items:start">
        <div>
          <div class="card">
            <div class="card-head">
              <div class="card-title">预览模式</div>
              <div class="dec-seg">
                <button type="button" :class="{ 'is-active': mode === 'draft' }" data-testid="preview-mode-draft" @click="switchMode('draft')">草稿预览（后台可见）</button>
                <button type="button" :class="{ 'is-active': mode === 'online' }" data-testid="preview-mode-online" @click="switchMode('online')">线上已发布版本（小程序同源）</button>
              </div>
            </div>
            <div class="card-body">
              <template v-if="mode === 'draft'">
                <div v-if="preview.unpublished" class="dec-alert dec-alert-info" data-testid="preview-draft-banner">
                  <Icon name="info" :size="14" />
                  <div>预览使用草稿数据；小程序线上仍是 {{ detail.published_version_no ? `v${detail.published_version_no}` : '未发布' }}，直到点击发布。草稿仅后台可见，未发布微页面在小程序端暂不可访问。</div>
                </div>
                <div v-else class="dec-alert dec-alert-success">
                  <Icon name="check" :size="14" />
                  <div>当前草稿与线上版本一致，无未发布修改。</div>
                </div>
                <div v-if="preview.degraded" class="dec-alert dec-alert-warn">部分引用（商品下架 / 分类停用 / 券停用）已按降级规则隐藏或跳过，不影响其它区块渲染。</div>
                <div class="dec-version-blocks">
                  <span v-for="(b, i) in preview.blocks" :key="i" class="chip chip-gray">第 {{ i + 1 }} 个 · {{ blockTypeLabel(b.type) }}</span>
                </div>
              </template>
              <template v-else>
                <div v-if="onlineLoading" style="padding:30px"><div class="skeleton" style="height:120px"></div></div>
                <div v-else-if="onlineError" class="dec-alert dec-alert-error" data-testid="online-unavailable">
                  <Icon name="alert" :size="14" />
                  <div style="flex:1">
                    <template v-if="onlineUnpublished">
                      <b data-testid="online-empty-title">{{ onlineEmptyTitle }}</b>
                      <div style="margin-top:4px" data-testid="online-empty-desc">{{ onlineEmptyDesc }}</div>
                    </template>
                    <template v-else>
                      <b>小程序暂不可访问该微页面</b>
                      <div style="margin-top:4px" data-testid="online-error-text">{{ onlineError }}</div>
                    </template>
                    <details v-if="onlineErrorCode && session.isSuperAdmin" class="dec-tech-details" data-testid="online-error-tech-details">
                      <summary>技术详情</summary>
                      <div class="dec-tech-details-body" data-testid="online-error-code">错误码：{{ onlineErrorCode }}</div>
                    </details>
                  </div>
                </div>
                <div v-else-if="onlineData" class="dec-alert dec-alert-success">
                  <Icon name="check" :size="14" />
                  <div>小程序线上快照 v{{ onlineData.version_no }} · 发布于 {{ formatFullTime(onlineData.published_at) }} · {{ onlineData.blocks.length }} 个区块</div>
                </div>
              </template>
            </div>
          </div>

          <div class="card">
            <div class="card-head"><div class="card-title">微页面信息</div></div>
            <div class="card-body">
              <table class="dec-table">
                <tbody>
                  <tr><td class="muted">微页面编号</td><td class="num">#P-{{ detail.id }}</td></tr>
                  <tr><td class="muted">微页面名称</td><td>{{ detail.name }}</td></tr>
                  <tr><td class="muted">线上版本</td><td class="num">{{ detail.published_version_no ? `v${detail.published_version_no} · ${detail.published_at ? formatBeijingDateTime(detail.published_at) : ''}` : '未发布' }}</td></tr>
                  <tr><td class="muted">区块数量</td><td class="num">{{ preview.blocks.length }}</td></tr>
                  <tr><td class="muted">小程序路径</td><td class="num">pages/index/index{{ detail.is_home ? '' : `?id=${detail.id}` }}</td></tr>
                  <tr><td class="muted">最近发布人</td><td>{{ detail.published_by_name || '系统 / 未发布' }}</td></tr>
                </tbody>
              </table>
            </div>
          </div>

          <div class="card">
            <div class="card-head"><div class="card-title">发布校验</div><span class="chip" :class="failedChecks.length === 0 ? 'chip-green' : 'chip-amber'" data-testid="preview-check-count">{{ passCount }} / {{ checks.length }} 通过</span></div>
            <div class="card-body">
              <div v-if="failedChecks.length" data-testid="preview-failed-list" style="margin-bottom:8px">
                <div style="font-size:12px;font-weight:600;color:var(--red);margin-bottom:4px">未通过项（{{ failedChecks.length }}）</div>
                <div
                  v-for="c in failedChecks"
                  :key="`preview-failed-${c.key}`"
                  data-testid="preview-failed-item"
                  style="display:flex;align-items:center;justify-content:space-between;gap:8px;padding:6px 0;border-bottom:1px dashed var(--line);font-size:12px"
                >
                  <span style="flex:1;min-width:0" data-testid="preview-failed-text">{{ c.label }}</span>
                  <button
                    v-if="c.blockIndex !== undefined"
                    type="button"
                    class="btn btn-sm btn-secondary"
                    :data-testid="`preview-failed-locate-${c.key}`"
                    @click="locateInEditor(c.blockIndex, c.couponTemplateId, c.field)"
                  >
                    定位
                  </button>
                </div>
              </div>
              <div v-for="c in checks" :key="c.key" style="display:flex;align-items:center;justify-content:space-between;gap:8px;padding:7px 0;border-bottom:1px solid var(--line);font-size:12px">
                <span style="flex:1;min-width:0">{{ c.label }}</span>
                <span style="display:flex;align-items:center;gap:6px;flex:0 0 auto">
                  <span class="chip" :class="c.ok ? 'chip-green' : 'chip-red'">{{ c.ok ? '通过' : '未通过' }} · {{ c.detail }}</span>
                  <button
                    v-if="c.blockIndex !== undefined"
                    type="button"
                    class="btn-link"
                    :data-testid="`preview-check-locate-${c.key}`"
                    @click="locateInEditor(c.blockIndex, c.couponTemplateId, c.field)"
                  >定位</button>
                </span>
              </div>
              <div v-if="allWarnings.length" style="margin-top:10px;padding:9px 11px;border-radius:10px;background:var(--amber-soft);color:#7a4a00" data-testid="preview-warning-box">
                <div style="font-size:12px;font-weight:600;margin-bottom:4px">警告（不阻断发布）</div>
                <div v-for="(w, idx) in allWarnings" :key="`${w.code}-${w.block_index}-${w.coupon_template_id}-${idx}`" style="display:flex;align-items:center;justify-content:space-between;gap:8px;font-size:12px;padding:2px 0" data-testid="preview-warning-item">
                  <span>{{ w.message || w.location }}</span>
                  <button v-if="w.block_index !== undefined" type="button" class="btn-link" @click="locateInEditor(w.block_index, w.coupon_template_id, w.coupon_template_id ? `coupon-${w.coupon_template_id}` : undefined)">定位到区块与券</button>
                </div>
              </div>
            </div>
          </div>
        </div>

        <div class="dec-canvas-wrap">
          <div class="dec-canvas-label">375 × 812 {{ mode === 'draft' ? '草稿预览' : '线上快照预览' }}</div>
          <div class="dec-canvas-phone has-preview-mtab">
            <div class="dec-canvas-head">{{ preview.name }}</div>
            <div class="dec-canvas-scroll" data-testid="preview-canvas">
              <template v-if="mode === 'draft'">
                <BlockPreviewCard v-for="(b, i) in preview.blocks" :key="i" :block="b" :theme-color="theme?.primary_color || '#0071E3'" :theme-light="theme?.light_color || '#0D85FF'" />
                <div v-if="!preview.blocks.length" class="empty-state" data-testid="preview-canvas-empty">当前草稿为 0 个区块；发布后小程序显示空装修降级提示。</div>
              </template>
              <template v-else>
                <template v-if="onlineData">
                  <BlockPreviewCard v-for="(b, i) in onlineData.blocks" :key="i" :block="b" :theme-color="onlineData.theme.primary_color" :theme-light="onlineData.theme.light_color" />
                  <div v-if="!onlineData.blocks.length" class="empty-state">线上版本为 0 个区块（空装修降级）。</div>
                </template>
              </template>
            </div>
            <MpTabBarPreview :nav="onlineNav" :page-id="detail.id" :is-home="detail.is_home" />
          </div>
        </div>
      </div>
    </template>

    <PublishPageDialog :open="publishOpen" :page="detail" :blocks="detail?.blocks || []" :can-publish="canPublish" :coupon-lookup="couponLookup" :warnings="allWarnings" @close="publishOpen = false" @published="onPublished" @locate="locateInEditor" />
    <VersionsDialog :open="versionsOpen" :page-id="detail?.id || null" :can-publish="canPublish" @close="versionsOpen = false" @rolledback="onRolledback" />
  </section>
</template>
