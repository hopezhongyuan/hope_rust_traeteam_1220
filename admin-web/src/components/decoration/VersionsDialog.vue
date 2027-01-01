<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import {
  decorationApi,
  type PagePublishResponse,
  type PageVersionListResponse,
  type PageVersionView,
} from '../../api/decoration';
import { formatFullTime } from '../../utils/format';
import { blockSummary, currentVersionLabel, describeDecorationError, makeIdempotencyKey } from '../../utils/decoration';
import type { DecoBlock } from '../../api/decoration';
import { vFocusTrap } from '../../utils/dialogFocus';

const props = defineProps<{
  open: boolean;
  pageId: number | null;
  canPublish: boolean;
}>();

const emit = defineEmits<{
  close: [];
  rolledback: [result: PagePublishResponse];
}>();

const loading = ref(false);
const loadError = ref('');
const loadErrorCode = ref('');
const data = ref<PageVersionListResponse | null>(null);
const mode = ref<'list' | 'confirm'>('list');
const target = ref<PageVersionView | null>(null);
const rollingBack = ref(false);
const rollbackError = ref('');
const rollbackErrorCode = ref('');
const rollbackNotFound = ref(false);
const idemKey = ref('');

const currentVersionNo = computed(() => data.value?.current_version_no ?? 0);
const nextVersionLabel = computed(() => {
  const nums = (data.value?.versions || []).map((v) => v.version_no);
  return `v${Math.max(currentVersionNo.value, ...(nums.length ? nums : [0])) + 1}`;
});
const oldestVersionNo = computed(() => {
  const nums = (data.value?.versions || []).map((v) => v.version_no);
  return nums.length >= 5 ? Math.min(...nums) : null;
});

function versionSummaryBlocks(v: PageVersionView): string[] {
  const raw = (v.snapshot as { blocks?: DecoBlock[] })?.blocks;
  if (!Array.isArray(raw) || !raw.length) return ['空白微页面（0 区块）'];
  return raw.slice(0, 6).map((b) => blockSummary(b).split(' · ')[0]);
}

async function loadVersions(): Promise<void> {
  if (!props.pageId) return;
  loading.value = true;
  loadError.value = '';
  loadErrorCode.value = '';
  try {
    data.value = await decorationApi.listVersions(props.pageId);
  } catch (err) {
    const info = describeDecorationError(err, '读取版本历史失败');
    loadError.value = info.banner;
    loadErrorCode.value = info.codeText;
  } finally {
    loading.value = false;
  }
}

watch(
  () => [props.open, props.pageId] as const,
  ([open]) => {
    if (!open || !props.pageId) return;
    mode.value = 'list';
    target.value = null;
    rollbackError.value = '';
    rollbackErrorCode.value = '';
    rollbackNotFound.value = false;
    idemKey.value = makeIdempotencyKey('rollback');
    void loadVersions();
  },
  { immediate: true },
);

function openRollback(v: PageVersionView): void {
  target.value = v;
  mode.value = 'confirm';
  rollbackError.value = '';
  rollbackErrorCode.value = '';
  rollbackNotFound.value = false;
  idemKey.value = makeIdempotencyKey('rollback');
}

async function confirmRollback(): Promise<void> {
  if (!props.pageId || !target.value || rollingBack.value) return;
  rollingBack.value = true;
  rollbackError.value = '';
  rollbackErrorCode.value = '';
  rollbackNotFound.value = false;
  try {
    const res = await decorationApi.rollbackPage(props.pageId, {
      version_no: target.value.version_no,
      version_id: target.value.id,
      base_version: currentVersionNo.value,
      idempotency_key: idemKey.value,
    });
    emit('rolledback', res);
    emit('close');
  } catch (err) {
    const info = describeDecorationError(err, '回滚失败');
    rollbackError.value = info.banner;
    rollbackErrorCode.value = info.codeText;
    rollbackNotFound.value = info.status === 404;
    // 目标已被清理或版本变化时自动刷新列表供用户重新选择
    if (info.status === 404 || info.isConflict) void loadVersions();
  } finally {
    rollingBack.value = false;
  }
}
</script>

<template>
  <div v-if="open" class="modal-mask" @click.self="!rollingBack && emit('close')">
    <div v-focus-trap="() => { if (!rollingBack) emit('close'); }" class="dialog" style="width:620px" role="dialog" aria-label="版本历史与回滚" data-testid="versions-modal">
      <template v-if="mode === 'list'">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">版本历史</div>
            <div class="dialog-sub">仅保留最近 5 个发布版本，草稿不进入列表；{{ currentVersionLabel(currentVersionNo) }}</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" @click="emit('close')"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div v-if="loadError" class="dec-alert dec-alert-error" style="margin:0" data-testid="versions-error">
            <span style="flex:1">{{ loadError }}<span v-if="loadErrorCode" class="hint dec-error-code" style="display:block" data-testid="versions-error-code">错误码：{{ loadErrorCode }}</span></span>
            <button type="button" class="btn-link" data-testid="versions-retry" @click="loadVersions">重试</button>
          </div>
          <div v-if="loading" style="padding:16px 0">
            <div v-for="i in 3" :key="i" class="skeleton" style="height:58px;margin-bottom:10px"></div>
          </div>
          <div v-else-if="!data?.versions.length && !loadError" class="empty-state" data-testid="versions-empty">暂无发布版本（草稿不会出现在版本列表）</div>
          <template v-else>
            <div v-for="v in data?.versions || []" :key="v.id" class="dec-version-item" :class="{ 'is-current': v.is_current }" :data-version-no="v.version_no" data-testid="version-item">
              <div style="flex:1;min-width:0">
                <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
                  <b class="num" style="font-size:15px">v{{ v.version_no }}</b>
                  <span v-if="v.is_current" class="chip chip-green">当前线上</span>
                  <span v-else class="chip chip-gray">历史发布</span>
                  <span class="hint">{{ v.block_count }} 个区块</span>
                </div>
                <div class="hint" style="margin-top:5px">{{ formatFullTime(v.published_at) }} · {{ v.published_by_name || '系统' }}</div>
                <div class="dec-version-blocks">
                  <span v-for="(t, i) in versionSummaryBlocks(v)" :key="i" class="chip chip-gray">{{ t }}</span>
                </div>
              </div>
              <button
                v-if="!v.is_current"
                type="button"
                class="btn btn-sm btn-secondary"
                data-testid="rollback-version-btn"
                :data-version-no="v.version_no"
                :disabled="!canPublish"
                @click="openRollback(v)"
              >
回滚
</button>
              <button v-else type="button" class="btn btn-sm btn-secondary" disabled title="当前版本已是线上版本，无需回滚">当前版本</button>
            </div>
            <div class="hint">再次发布后最旧的版本会被清理；回滚会立即覆盖线上内容并生成新版本，不写草稿进版本列表。</div>
          </template>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" data-testid="versions-close-btn" @click="emit('close')">关闭</button>
        </div>
      </template>

      <template v-else-if="target">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">回滚到 v{{ target.version_no }}</div>
            <div class="dialog-sub">将用 v{{ target.version_no }} 快照覆盖线上内容并生成新版本</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" :disabled="rollingBack" @click="emit('close')"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div v-if="rollbackError" class="dec-alert dec-alert-error" style="margin:0" data-testid="rollback-error">
            <div style="flex:1">
              {{ rollbackError }}
              <div v-if="rollbackErrorCode" class="hint dec-error-code" data-testid="rollback-error-code">错误码：{{ rollbackErrorCode }}</div>
              <div v-if="rollbackNotFound" style="margin-top:6px">
                <button type="button" class="btn btn-sm btn-secondary" data-testid="rollback-refresh-list" @click="loadVersions(); mode = 'list'">刷新版本列表</button>
              </div>
            </div>
          </div>
          <div class="dec-alert dec-alert-info" style="margin:0">
            <Icon name="info" :size="14" />
            <div>目标版本 <b class="num">v{{ target.version_no }} · {{ target.block_count }} 个区块</b> · {{ formatFullTime(target.published_at) }}</div>
          </div>
          <div style="display:flex;flex-wrap:wrap;gap:6px">
            <span v-for="(t, i) in versionSummaryBlocks(target)" :key="i" class="chip chip-gray">{{ t }}</span>
          </div>
          <div class="dec-alert dec-alert-warn" style="margin:0">
            <Icon name="alert" :size="14" />
            <div>
              回滚立即生效，{{ currentVersionNo > 0 ? `当前线上 v${currentVersionNo} 的内容将被替换；v${currentVersionNo} 仍保留在版本历史中，可再次回滚` : '当前尚未发布线上版本，回滚将直接生成线上版本' }}。
              本次将生成新版本 <b class="num">{{ nextVersionLabel }}</b>{{ oldestVersionNo !== null ? `，并清理最旧版本 v${oldestVersionNo}` : '' }}。
            </div>
          </div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" data-testid="rollback-back-btn" :disabled="rollingBack" @click="mode = 'list'; rollbackError = ''; rollbackErrorCode = ''">返回列表</button>
          <button type="button" class="btn btn-primary" :disabled="rollingBack || !canPublish" data-testid="confirm-rollback-btn" @click="confirmRollback">
            {{ rollingBack ? '回滚中…' : `确认回滚到 v${target.version_no}` }}
          </button>
        </div>
      </template>
    </div>
  </div>
</template>
