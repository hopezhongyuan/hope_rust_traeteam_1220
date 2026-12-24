<script setup lang="ts">
import { ref, watch } from 'vue';
import { assetApi } from '../../api/assets';
import type { AssetDetail, AssetItem } from '../../api/types';
import Icon from '../Icon.vue';
import AssetReferenceList from './AssetReferenceList.vue';
import { formatBytes, formatDimension, sizeAdvice } from '../../utils/asset';
import { formatFullTime } from '../../utils/format';
import { showToast } from '../../stores/toast';

const props = defineProps<{
  open: boolean;
  asset: AssetItem | null;
  canManage: boolean;
}>();

const emit = defineEmits<{
  close: [];
  rename: [asset: AssetItem];
  move: [assets: AssetItem[]];
  remove: [asset: AssetItem];
}>();

const detail = ref<AssetDetail | null>(null);
const loading = ref(false);
const loadError = ref('');
const imgFailed = ref(false);
const imgRetryKey = ref(0);
const replaceNotice = ref(false);
let requestSeq = 0;

async function load(): Promise<void> {
  if (!props.asset) return;
  const seq = ++requestSeq;
  loading.value = true;
  loadError.value = '';
  try {
    const res = await assetApi.detail(props.asset.id);
    if (seq === requestSeq) detail.value = res;
  } catch (err) {
    if (seq === requestSeq) loadError.value = err instanceof Error ? err.message : '详情加载失败';
  } finally {
    if (seq === requestSeq) loading.value = false;
  }
}

watch(
  () => [props.open, props.asset?.id] as const,
  ([open]) => {
    if (open && props.asset) {
      detail.value = null;
      imgFailed.value = false;
      replaceNotice.value = false;
      void load();
    }
  },
  { immediate: true },
);

async function copyUrl(): Promise<void> {
  if (!props.asset) return;
  try {
    await navigator.clipboard.writeText(props.asset.url);
    showToast('原图 URL 已复制');
  } catch {
    const ta = document.createElement('textarea');
    ta.value = props.asset.url;
    document.body.appendChild(ta);
    ta.select();
    document.execCommand('copy');
    ta.remove();
    showToast('原图 URL 已复制');
  }
}
</script>

<template>
  <div v-if="open && asset" class="modal-mask" data-testid="asset-preview-modal" @click.self="emit('close')">
    <div class="dialog as-dialog-wide" role="dialog" aria-modal="true" :aria-label="asset.name">
      <div class="as-dialog-head">
        <div>
          <div class="dialog-title">{{ detail?.name || asset.name }}</div>
          <div class="dialog-sub">
            #A-{{ asset.id }} · {{ asset.group_name || '未分组' }} · 上传于 {{ formatFullTime(asset.created_at) }}
          </div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭预览" @click="emit('close')">
          <Icon name="close" :size="13" />
        </button>
      </div>

      <div class="as-dialog-body">
        <div v-if="asset.status === 'deleted'" class="notice notice-amber">
          <Icon name="clock" :size="14" />
          <div>该素材已于 {{ formatFullTime(asset.deleted_at) }} 软删，软删记录保留 30 天；本期不提供恢复或清理入口。</div>
        </div>

        <div class="as-preview-frame" :class="`tone-${['a', 'b', 'c', 'd', 'e', 'f'][Math.abs(asset.id) % 6]}`">
          <img
            v-if="!imgFailed"
            :key="imgRetryKey"
            :src="asset.url"
            :alt="asset.name"
            @error="imgFailed = true"
          />
          <div v-else class="as-preview-fail">
            <Icon name="alert" :size="22" />
            <div>原图预览加载失败</div>
            <button
              type="button"
              class="btn btn-sm btn-secondary"
              @click="imgFailed = false; imgRetryKey += 1"
            >
重试加载
</button>
          </div>
          <span class="as-preview-dim num">{{ formatDimension(asset.width, asset.height) }} · 原图</span>
          <a
            class="as-preview-open"
            :href="asset.url"
            target="_blank"
            rel="noopener"
            title="在新窗口打开原图 URL"
          >打开原图</a>
        </div>

        <div class="as-meta-grid">
          <div class="as-meta-row">
            <span class="as-meta-k">格式 / MIME</span>
            <span class="as-meta-v">{{ asset.ext }} · {{ asset.mime }}</span>
          </div>
          <div class="as-meta-row">
            <span class="as-meta-k">字节数</span>
            <span class="as-meta-v num">{{ formatBytes(asset.bytes) }} · {{ asset.bytes.toLocaleString() }} B</span>
          </div>
          <div class="as-meta-row">
            <span class="as-meta-k">尺寸</span>
            <span class="as-meta-v num">{{ formatDimension(asset.width, asset.height) }}</span>
          </div>
          <div class="as-meta-row">
            <span class="as-meta-k">分组</span>
            <span class="as-meta-v">{{ asset.group_name || '未分组' }}</span>
          </div>
          <div class="as-meta-row">
            <span class="as-meta-k">上传人 ID</span>
            <span class="as-meta-v num">#{{ asset.uploaded_by }}</span>
          </div>
          <div class="as-meta-row">
            <span class="as-meta-k">对象 Key</span>
            <span class="as-meta-v as-code-sm">{{ asset.object_key }}</span>
          </div>
          <div class="as-meta-row" style="grid-column:span 2">
            <span class="as-meta-k">原图 URL</span>
            <span class="as-meta-url">{{ asset.url }}</span>
          </div>
        </div>

        <div v-if="sizeAdvice(asset.width, asset.height)" class="notice notice-amber">
          <Icon name="info" :size="14" /><div>{{ sizeAdvice(asset.width, asset.height) }}，仅提示不阻断上传。</div>
        </div>

        <div v-if="replaceNotice" class="notice notice-amber" data-testid="replace-unsupported-notice">
          <Icon name="alert" :size="14" />
          <div>
            <b>不支持替换原图（ASSET_REPLACE_UNSUPPORTED）。</b>换图须由商品、分类、装修或营销模块重新通过选择器选择新素材并保存，系统将解除旧引用、建立新引用；本接口不会替换既有 URL 或 object_key。
          </div>
        </div>

        <div class="as-preview-refs">
          <div class="as-row-between" style="margin-bottom:8px">
            <span class="card-title" style="font-size:13px">引用来源</span>
            <span :class="['chip', (detail?.ref_count ?? asset.ref_count) > 0 ? 'chip-amber' : 'chip-gray']">
              {{ loading ? '…' : (detail?.ref_count ?? asset.ref_count) }} 处有效引用
            </span>
          </div>
          <div v-if="loadError" class="alert-banner" style="margin:0">
            <Icon name="alert" :size="14" />
            <div>{{ loadError }} <button type="button" class="btn-link" @click="load">重试</button></div>
          </div>
          <div v-else-if="detail && detail.references.length > 0">
            <AssetReferenceList :items="detail.references" compact @jumped="emit('close')" />
          </div>
          <div v-else-if="detail" class="cell-sub">暂无有效引用，当前素材未被业务对象使用。</div>
        </div>
      </div>

      <div class="dialog-foot as-preview-foot">
        <button type="button" class="btn btn-sm btn-secondary" data-testid="copy-asset-url" @click="copyUrl">
          <Icon name="copy" :size="13" />复制 URL
        </button>
        <button
          v-if="asset.status !== 'deleted'"
          type="button"
          class="btn btn-sm btn-secondary"
          title="素材不支持直接替换原图"
          data-testid="replace-asset-btn"
          @click="replaceNotice = true"
        >
替换原图
</button>
        <template v-if="canManage && asset.status !== 'deleted'">
          <button type="button" class="btn btn-sm btn-secondary" @click="emit('move', [asset])">移动到分组</button>
          <button type="button" class="btn btn-sm btn-secondary" @click="emit('rename', asset)">重命名</button>
          <button type="button" class="btn btn-sm btn-danger" @click="emit('remove', asset)">删除</button>
        </template>
        <button type="button" class="btn btn-sm btn-primary" style="margin-left:auto" @click="emit('close')">关闭</button>
      </div>
    </div>
  </div>
</template>
