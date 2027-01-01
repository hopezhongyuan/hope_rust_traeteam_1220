<script setup lang="ts">
import { ref, watch } from 'vue';
import { assetApi } from '../../api/assets';
import { ApiClientError } from '../../api/client';
import type { AssetDetail, AssetItem } from '../../api/types';
import Icon from '../Icon.vue';
import AssetThumb from './AssetThumb.vue';
import AssetReferenceList from './AssetReferenceList.vue';
import { formatBytes, formatDimension } from '../../utils/asset';

import { sanitizeMerchantMessage } from '../../utils/merchantError';
const props = defineProps<{
  open: boolean;
  asset: AssetItem | null;
}>();

const emit = defineEmits<{ close: [] }>();

const detail = ref<AssetDetail | null>(null);
const loading = ref(false);
const errorMessage = ref('');
const errorStatus = ref(0);
let requestSeq = 0;

async function load(): Promise<void> {
  if (!props.asset) return;
  const seq = ++requestSeq;
  loading.value = true;
  errorMessage.value = '';
  errorStatus.value = 0;
  try {
    const res = await assetApi.detail(props.asset.id);
    if (seq !== requestSeq) return;
    detail.value = res;
  } catch (err) {
    if (seq !== requestSeq) return;
    detail.value = null;
    errorMessage.value = err instanceof Error ? sanitizeMerchantMessage(err.message, '引用来源加载失败') : '引用来源加载失败';
    errorStatus.value = err instanceof ApiClientError ? err.status : 0;
  } finally {
    if (seq === requestSeq) loading.value = false;
  }
}

watch(
  () => [props.open, props.asset?.id] as const,
  ([open]) => {
    if (open) {
      detail.value = null;
      void load();
    }
  },
  { immediate: true },
);
</script>

<template>
  <div v-if="open && asset" class="as-drawer-mask" data-testid="reference-drawer" @click.self="emit('close')">
    <aside v-focus-trap="() => emit('close')" class="as-drawer" role="dialog" aria-modal="true" aria-label="引用来源">
      <div class="as-drawer-head">
        <div>
          <div class="dialog-title">引用来源</div>
          <div class="dialog-sub">{{ detail?.name || asset.name }} · 仅统计有效引用</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭引用抽屉" @click="emit('close')">
          <Icon name="close" :size="13" />
        </button>
      </div>
      <div class="as-drawer-body">
        <div class="as-drawer-asset">
          <AssetThumb :id="asset.id" class="as-drawer-thumb" :src="asset.url" :alt="asset.name" />
          <div>
            <div class="as-strong">{{ detail?.name || asset.name }}</div>
            <div class="cell-sub num">
              {{ formatDimension(asset.width, asset.height) }} · {{ formatBytes(asset.bytes) }} · #A-{{ asset.id }}
            </div>
            <div style="margin-top:6px">
              <span v-if="(detail?.ref_count ?? asset.ref_count) > 0" class="chip chip-amber">
                有效引用 {{ detail?.ref_count ?? asset.ref_count }} 处
              </span>
              <span v-else class="chip chip-green"><span class="dot"></span>引用数为 0 · 可删除</span>
            </div>
          </div>
        </div>

        <div v-if="loading" class="as-drawer-skeleton" data-testid="reference-drawer-loading">
          <div v-for="n in 3" :key="n" class="skeleton" style="height:72px;border-radius:10px"></div>
        </div>
        <div v-else-if="errorMessage" class="as-state-box" data-testid="reference-drawer-error">
          <div class="as-state-title">{{ errorStatus === 403 ? '无权限查看引用来源' : '引用来源加载失败' }}</div>
          <p class="as-state-desc">{{ errorMessage }}</p>
          <div style="display:flex;gap:8px;justify-content:center">
            <button type="button" class="btn btn-sm btn-secondary" @click="load">重试</button>
          </div>
        </div>
        <template v-else-if="detail">
          <div v-if="detail.references.length === 0" class="empty-state" style="padding:32px 16px">
            <div class="empty-icon"><Icon name="check" :size="28" /></div>
            <div class="empty-title">暂无有效引用</div>
            <div class="empty-desc">业务对象软删或解除引用后不计入引用数；当前素材可安全删除。</div>
          </div>
          <template v-else>
            <div class="notice notice-amber" style="margin-bottom:12px">
              <Icon name="link" :size="14" />
              <div>以下对象正在使用该素材，禁止直接删除。请进入对应业务对象替换或解除引用。</div>
            </div>
            <AssetReferenceList :items="detail.references" @jumped="emit('close')" />
          </template>
        </template>
      </div>
      <div class="dialog-foot" style="justify-content:space-between">
        <button type="button" class="btn-link" @click="load"><Icon name="refresh" :size="13" />刷新引用数</button>
        <button type="button" class="btn btn-secondary" @click="emit('close')">关闭</button>
      </div>
    </aside>
  </div>
</template>
