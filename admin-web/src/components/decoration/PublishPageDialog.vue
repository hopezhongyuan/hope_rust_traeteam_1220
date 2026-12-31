<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import {
  decorationApi,
  type DecoBlock,
  type DecorationWarning,
  type PagePublishResponse,
  type PageSummary,
} from '../../api/decoration';
import { showToast } from '../../stores/toast';
import {
  buildCouponWarnings,
  buildPublishChecks,
  describeDecorationError,
  extractCouponIssue,
  makeIdempotencyKey,
  validateBlockLinks,
  type CouponLookupCard,
  type CouponValidationIssue,
} from '../../utils/decoration';

const props = withDefaults(
  defineProps<{
    open: boolean;
    page: PageSummary | null;
    blocks: DecoBlock[];
    canPublish: boolean;
    flushDraft?: () => Promise<void>;
    couponLookup?: Record<number, CouponLookupCard | undefined>;
    warnings?: DecorationWarning[];
  }>(),
  { flushDraft: undefined, couponLookup: undefined, warnings: () => [] },
);

const emit = defineEmits<{
  close: [];
  published: [result: PagePublishResponse, navPublished: boolean];
  summarySynced: [page: PageSummary];
  locate: [blockIndex: number, couponTemplateId?: number];
}>();

const confirming = ref(false);
const errorBanner = ref('');
const couponIssue = ref<CouponValidationIssue | null>(null);
const infoBanner = ref('');
const conflictMode = ref(false);
const idemKey = ref('');
const localBaseVersion = ref<number | null>(null);
const navHasUnpublished = ref(false);
const alsoPublishNav = ref(false);
const navItemsCount = ref<number | undefined>(undefined);

const checks = computed(() => buildPublishChecks(props.blocks, navItemsCount.value, props.couponLookup));
const passCount = computed(() => checks.value.filter((c) => c.ok).length);
const couponWarnings = computed<DecorationWarning[]>(() => {
  const out: DecorationWarning[] = [];
  const seen = new Set<string>();
  const push = (w: DecorationWarning) => {
    const key = `${w.code}|${w.block_index ?? ''}|${w.coupon_template_id ?? ''}`;
    if (seen.has(key)) return;
    seen.add(key);
    out.push(w);
  };
  for (const w of props.warnings || []) push(w);
  for (const w of buildCouponWarnings(props.blocks, props.couponLookup)) push(w);
  return out;
});
const nextVersionLabel = computed(() => `v${(localBaseVersion.value ?? props.page?.published_version_no ?? 0) + 1}`);
const baseVersionValue = computed(() => localBaseVersion.value ?? props.page?.published_version_no ?? 0);
const willTrim = computed(() => currentVersionCount.value >= 5 ? oldestVersionNo.value : null);
const currentVersionCount = ref(0);
const oldestVersionNo = ref<number | null>(null);

watch(
  () => props.open,
  async (open) => {
    if (!open || !props.page) return;
    confirming.value = false;
    errorBanner.value = '';
    couponIssue.value = null;
    infoBanner.value = '';
    conflictMode.value = false;
    alsoPublishNav.value = false;
    localBaseVersion.value = props.page.published_version_no ?? 0;
    idemKey.value = makeIdempotencyKey('publish');
    try {
      const [verRes, navRes] = await Promise.all([
        decorationApi.listVersions(props.page.id).catch(() => null),
        decorationApi.getNav().catch(() => null),
      ]);
      currentVersionCount.value = verRes?.versions.length ?? 0;
      const nums = (verRes?.versions || []).map((v) => v.version_no);
      oldestVersionNo.value = nums.length ? Math.min(...nums) : null;
      navHasUnpublished.value = Boolean(navRes?.has_unpublished);
      navItemsCount.value = navRes?.published_items?.length || navRes?.items?.length || undefined;
    } catch { /* 校验补充信息失败不阻断弹层展示 */ }
  },
);

async function refreshLatest(): Promise<void> {
  if (!props.page) return;
  errorBanner.value = '';
  try {
    const fresh = await decorationApi.getPage(props.page.id);
    const oldBase = baseVersionValue.value;
    localBaseVersion.value = fresh.published_version_no ?? 0;
    idemKey.value = makeIdempotencyKey('publish');
    conflictMode.value = false;
    emit('summarySynced', fresh);
    infoBanner.value = `已同步最新线上版本 v${localBaseVersion.value}（此前基准 v${oldBase}），并重新拉取了发布幂等键。请确认本地草稿后重新发布。`;
    if (props.page) {
      const verRes = await decorationApi.listVersions(props.page.id).catch(() => null);
      currentVersionCount.value = verRes?.versions.length ?? 0;
      const nums = (verRes?.versions || []).map((v) => v.version_no);
      oldestVersionNo.value = nums.length ? Math.min(...nums) : null;
    }
  } catch (err) {
    errorBanner.value = describeDecorationError(err).banner;
  }
}

async function runPublish(): Promise<void> {
  if (!props.page || confirming.value) return;
  if (!props.canPublish) {
    errorBanner.value = '403 FORBIDDEN：缺少 decoration:publish 权限，发布未执行（已写失败操作日志）';
    return;
  }
  const linkCheck = validateBlockLinks(props.blocks);
  if (!linkCheck.ok) {
    errorBanner.value = linkCheck.message;
    couponIssue.value = null;
    conflictMode.value = false;
    return;
  }
  confirming.value = true;
  errorBanner.value = '';
  couponIssue.value = null;
  infoBanner.value = '';
  try {
    // 直接发布以最新本地草稿为准：若有未落库草稿先自动保存（DEC-N-14）
    if (props.flushDraft) await props.flushDraft();

    let navPublished = false;
    if (alsoPublishNav.value && navHasUnpublished.value) {
      try {
        await decorationApi.publishNav();
        navPublished = true;
      } catch (err) {
        throw new Error(`导航发布未完成，页面发布已中止：${describeDecorationError(err).banner}`);
      }
    }

    const res = await decorationApi.publishPage(props.page.id, {
      base_version: baseVersionValue.value,
      idempotency_key: idemKey.value,
    });
    if (res.idempotent) {
      showToast(`内容无变化，幂等命中当前线上版本 v${res.version_no}（未生成新版本）`);
    }
    emit('published', res, navPublished);
    emit('close');
  } catch (err) {
    if (err instanceof Error && !(err as { status?: number }).status && err.message.startsWith('导航发布未完成')) {
      errorBanner.value = err.message;
    } else {
      const info = describeDecorationError(err, '发布失败');
      errorBanner.value = info.banner;
      conflictMode.value = info.isConflict;
      couponIssue.value = extractCouponIssue(err);
      if (info.isForbidden) conflictMode.value = false;
    }
  } finally {
    confirming.value = false;
  }
}

function locate(blockIndex?: number, couponTemplateId?: number): void {
  if (blockIndex === undefined || blockIndex < 0) return;
  emit('locate', blockIndex, couponTemplateId);
}
</script>

<template>
  <div v-if="open && page" class="modal-mask" @click.self="!confirming && emit('close')">
    <div class="dialog" style="width:560px" role="dialog" aria-label="发布确认" data-testid="publish-modal">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">发布「{{ page.name }}」</div>
          <div class="dialog-sub">发布后小程序立即读取新版本，旧版本保留最近 5 个</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" :disabled="confirming" @click="emit('close')"><Icon name="close" :size="12" /></button>
      </div>
      <div class="dialog-body">
        <div v-if="errorBanner" class="dec-alert" :class="conflictMode ? 'dec-alert-warn' : 'dec-alert-error'" style="margin:0" data-testid="publish-error">
          <Icon name="alert" :size="14" />
          <div style="flex:1">
            <div>{{ errorBanner }}</div>
            <div v-if="couponIssue && couponIssue.blockIndex >= 0" style="margin-top:8px;display:flex;align-items:center;gap:8px;flex-wrap:wrap">
              <span class="num" data-testid="publish-error-location">{{ couponIssue.location }}</span>
              <button type="button" class="btn btn-sm btn-secondary" data-testid="publish-error-locate" @click="locate(couponIssue.blockIndex, couponIssue.couponTemplateId)">定位到区块与券</button>
            </div>
            <div v-if="conflictMode" style="margin-top:8px;display:flex;gap:8px">
              <button type="button" class="btn btn-sm btn-secondary" data-testid="publish-conflict-refresh" @click="refreshLatest">同步最新线上状态</button>
            </div>
          </div>
        </div>
        <div v-if="infoBanner" class="dec-alert dec-alert-info" style="margin:0" data-testid="publish-info">{{ infoBanner }}</div>

        <div class="dec-alert dec-alert-info" style="margin:0">
          <Icon name="info" :size="14" />
          <div>
            将生成 <b class="num">{{ nextVersionLabel }}</b> · <b>{{ blocks.length }}</b> 个区块 · 基准版本 v{{ baseVersionValue }}
            <div v-if="willTrim !== null" class="hint" style="color:#0052b0;margin-top:3px" data-testid="publish-trim-hint">本次发布后将保留最近 5 个版本，最旧的 v{{ willTrim }} 将被清理</div>
          </div>
        </div>

        <div style="border:1px solid var(--line);border-radius:12px;padding:12px 14px">
          <div style="display:flex;justify-content:space-between;font-size:13px;font-weight:600;margin-bottom:8px">
            <span>发布校验</span>
            <span :style="{ color: passCount === checks.length ? 'var(--green)' : 'var(--amber)' }" data-testid="publish-check-summary">{{ passCount }} / {{ checks.length }} 通过</span>
          </div>
          <div v-for="c in checks" :key="c.key" style="display:flex;align-items:flex-start;justify-content:space-between;font-size:12px;padding:4px 0;gap:8px" :data-check-key="c.key">
            <span style="flex:1;min-width:0">{{ c.label }}</span>
            <span style="display:flex;align-items:center;gap:6px;flex:0 0 auto">
              <span class="chip" :class="c.ok ? 'chip-green' : 'chip-red'" :data-testid="c.key.startsWith('coupon') ? `publish-check-${c.key}` : undefined">{{ c.ok ? '通过' : '未通过' }} · {{ c.detail }}</span>
              <button
                v-if="c.blockIndex !== undefined"
                type="button"
                class="btn-link"
                :data-testid="`publish-check-locate-${c.key}`"
                @click="locate(c.blockIndex, c.couponTemplateId)"
              >定位</button>
            </span>
          </div>
        </div>

        <div v-if="couponWarnings.length" style="border:1px solid #f4e3c5;border-radius:12px;padding:10px 12px;background:var(--amber-soft)" data-testid="publish-warning-box">
          <div style="font-size:12px;font-weight:600;color:#7a4a00;margin-bottom:6px">警告（不阻断发布）</div>
          <div v-for="(w, idx) in couponWarnings" :key="`${w.code}-${w.block_index}-${w.coupon_template_id}-${idx}`" style="display:flex;align-items:center;justify-content:space-between;gap:8px;font-size:12px;color:#7a4a00;padding:3px 0" data-testid="publish-warning-item">
            <span>{{ w.message || w.location }}</span>
            <button
              v-if="w.block_index !== undefined"
              type="button"
              class="btn-link"
              data-testid="publish-warning-locate"
              @click="locate(w.block_index, w.coupon_template_id)"
            >
              定位
            </button>
          </div>
        </div>

        <label v-if="navHasUnpublished" style="display:flex;align-items:center;gap:8px;font-size:12px;color:var(--text-2);cursor:pointer">
          <input v-model="alsoPublishNav" type="checkbox" data-testid="publish-also-nav" />
          同时发布尚未生效的底部导航草稿（未勾选则小程序沿用旧导航）
        </label>

        <div class="hint">发布与回滚均写操作日志（含前后版本与操作人）；重复点击或网络重试携带同一幂等键（idempotency_key），不会重复生成版本。</div>
      </div>
      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" :disabled="confirming" @click="emit('close')">取消</button>
        <button type="button" class="btn btn-primary" :disabled="confirming || !canPublish" data-testid="confirm-publish-btn" @click="runPublish">
          {{ confirming ? '发布中…' : `确认发布 ${nextVersionLabel}` }}
        </button>
      </div>
    </div>
  </div>
</template>
