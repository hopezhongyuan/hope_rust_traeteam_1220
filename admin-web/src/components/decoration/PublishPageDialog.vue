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
  canConfirmPublish,
  describeDecorationError,
  extractCouponIssue,
  makeIdempotencyKey,
  type CouponLookupCard,
  type CouponValidationIssue,
} from '../../utils/decoration';
import { vFocusTrap } from '../../utils/dialogFocus';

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
  locate: [blockIndex: number, couponTemplateId?: number, field?: string];
}>();

const confirming = ref(false);
const errorBanner = ref('');
const errorCode = ref('');
const couponIssue = ref<CouponValidationIssue | null>(null);
const infoBanner = ref('');
const conflictMode = ref(false);
const idemKey = ref('');
const localBaseVersion = ref<number | null>(null);
const navHasUnpublished = ref(false);
const alsoPublishNav = ref(false);
const navItemsCount = ref<number | undefined>(undefined);

const checks = computed(() => buildPublishChecks(props.blocks, navItemsCount.value, props.couponLookup));
const failedChecks = computed(() => checks.value.filter((c) => !c.ok));
const confirmDisabled = computed(() => !canConfirmPublish({ confirming: confirming.value, canPublish: props.canPublish, failedCount: failedChecks.value.length }));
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
    errorCode.value = '';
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
  errorCode.value = '';
  try {
    const fresh = await decorationApi.getPage(props.page.id);
    const oldBase = baseVersionValue.value;
    localBaseVersion.value = fresh.published_version_no ?? 0;
    idemKey.value = makeIdempotencyKey('publish');
    conflictMode.value = false;
    emit('summarySynced', fresh);
    infoBanner.value = `已同步最新线上版本 v${localBaseVersion.value}（此前基准 v${oldBase}），发布状态已刷新。请确认本地草稿后重新发布。`;
    if (props.page) {
      const verRes = await decorationApi.listVersions(props.page.id).catch(() => null);
      currentVersionCount.value = verRes?.versions.length ?? 0;
      const nums = (verRes?.versions || []).map((v) => v.version_no);
      oldestVersionNo.value = nums.length ? Math.min(...nums) : null;
    }
  } catch (err) {
    const info = describeDecorationError(err);
    errorBanner.value = info.banner;
    errorCode.value = info.codeText;
  }
}

async function runPublish(): Promise<void> {
  if (!props.page || confirming.value) return;
  if (!props.canPublish) {
    errorBanner.value = '当前账号没有发布权限，发布未执行';
    errorCode.value = 'FORBIDDEN · HTTP 403 · decoration:publish';
    return;
  }
  if (failedChecks.value.length > 0) {
    errorBanner.value = `还有 ${failedChecks.value.length} 项未通过校验，请按上方逐项定位修改后再发布`;
    errorCode.value = '';
    couponIssue.value = null;
    conflictMode.value = false;
    return;
  }
  confirming.value = true;
  errorBanner.value = '';
  errorCode.value = '';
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
        throw new Error(`导航发布未完成，微页面发布已中止：${describeDecorationError(err).banner}`);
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
      errorCode.value = info.codeText;
      conflictMode.value = info.isConflict;
      couponIssue.value = extractCouponIssue(err);
      if (info.isForbidden) conflictMode.value = false;
    }
  } finally {
    confirming.value = false;
  }
}

function locate(blockIndex?: number, couponTemplateId?: number, field?: string): void {
  if (blockIndex === undefined || blockIndex < 0) return;
  emit('locate', blockIndex, couponTemplateId, field);
}
</script>

<template>
  <div v-if="open && page" class="modal-mask" @click.self="!confirming && emit('close')">
    <div v-focus-trap="() => { if (!confirming) emit('close'); }" class="dialog" style="width:560px" role="dialog" aria-label="发布确认" data-testid="publish-modal">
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
              <button type="button" class="btn btn-sm btn-secondary" data-testid="publish-error-locate" @click="locate(couponIssue.blockIndex, couponIssue.couponTemplateId, `coupon-${couponIssue.couponTemplateId}`)">定位到区块与券</button>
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
            <span :style="{ color: failedChecks.length === 0 ? 'var(--green)' : 'var(--amber)' }" data-testid="publish-check-summary">{{ passCount }} / {{ checks.length }} 通过</span>
          </div>
          <div v-if="failedChecks.length" data-testid="publish-failed-list" style="margin-bottom:8px">
            <div style="font-size:12px;font-weight:600;color:var(--red);margin-bottom:4px">未通过项（{{ failedChecks.length }}）</div>
            <div
              v-for="c in failedChecks"
              :key="`failed-${c.key}`"
              data-testid="publish-failed-item"
              style="display:flex;align-items:flex-start;justify-content:space-between;gap:8px;font-size:12px;padding:5px 0;border-bottom:1px dashed var(--line)"
            >
              <span style="flex:1;min-width:0" data-testid="publish-failed-text">{{ c.label }}</span>
              <button
                v-if="c.blockIndex !== undefined"
                type="button"
                class="btn btn-sm btn-secondary"
                :data-testid="`publish-failed-locate-${c.key}`"
                @click="locate(c.blockIndex, c.couponTemplateId, c.field)"
              >
                定位
              </button>
            </div>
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
                @click="locate(c.blockIndex, c.couponTemplateId, c.field)"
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

        <div class="hint">发布与回滚都会记录操作日志；重复点击或网络重试不会重复生成版本。</div>
        <details class="dec-tech-details" data-testid="publish-tech-details">
          <summary>技术详情</summary>
          <div class="dec-tech-details-body">
            发布请求携带幂等键（idempotency_key）与基准版本 base_version；发布与回滚写入操作日志（含前后版本与操作人）。
          </div>
        </details>
        <div v-if="failedChecks.length" class="hint dec-error-code" style="color:var(--red)" data-testid="publish-blocked-hint">
          还有 {{ failedChecks.length }} 项未通过校验，请按上方逐项定位修改后再发布。
        </div>

        <div v-else-if="!canPublish" class="hint dec-error-code" data-testid="publish-perm-blocked-hint">
          当前账号没有发布权限，无法发布。
        </div>
      </div>
      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" :disabled="confirming" @click="emit('close')">取消</button>
        <button type="button" class="btn btn-primary" :disabled="confirmDisabled" data-testid="confirm-publish-btn" @click="runPublish">
          {{ confirming ? '发布中…' : `确认发布 ${nextVersionLabel}` }}
        </button>
      </div>
    </div>
  </div>
</template>
