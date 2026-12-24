<script setup lang="ts">
import { ref, watch } from 'vue';
import Icon from './Icon.vue';
import type { ImageInput } from '../api/types';

const props = withDefaults(
  defineProps<{
    open: boolean;
    title?: string;
    categoryImage?: boolean;
  }>(),
  { title: '选择图片素材', categoryImage: false },
);

const emit = defineEmits<{ confirm: [value: ImageInput]; close: [] }>();

const url = ref('');
const width = ref('');
const height = ref('');
const sizeKb = ref('');
const mime = ref('image/png');
const error = ref('');
const stubResult = ref('');
const localFileInfo = ref('');
const fileInputRef = ref<HTMLInputElement | null>(null);

watch(
  () => props.open,
  (open) => {
    if (open) {
      url.value = '';
      width.value = '';
      height.value = '';
      sizeKb.value = '';
      mime.value = 'image/png';
      error.value = '';
      stubResult.value = '';
      localFileInfo.value = '';
    }
  },
);

function openAssetStub(): void {
  // 05 AssetGateway 为 UnconnectedAssetGateway，未提供选择器与 OSS 上传接口。
  stubResult.value =
    '05 素材选择器未联通（ASSET_SERVICE_NOT_CONNECTED）：AssetGateway.resolve 为本地未联通桩，不返回素材列表、不生成 asset_id，也不会伪造选图成功。';
}

function onPickLocalFile(ev: Event): void {
  const file = (ev.target as HTMLInputElement).files?.[0];
  if (!file) return;
  localFileInfo.value = '';
  error.value = '';
  const minSide = props.categoryImage ? 600 : 800;
  const maxBytes = (props.categoryImage ? 2 : 5) * 1024 * 1024;
  const allowed = ['image/jpeg', 'image/jpg', 'image/png', 'image/webp'];
  if (!allowed.includes(file.type)) {
    error.value = '仅支持 jpg/png/webp 格式';
    return;
  }
  if (file.size > maxBytes) {
    error.value = props.categoryImage ? '需 1:1、≥600×600、≤2MB' : '需 1:1、≥800×800、≤5MB';
    return;
  }
  const objectUrl = URL.createObjectURL(file);
  const img = new Image();
  img.onload = () => {
    URL.revokeObjectURL(objectUrl);
    if (img.width !== img.height || img.width < minSide) {
      error.value = props.categoryImage ? '需 1:1、≥600×600、≤2MB' : '需 1:1、≥800×800、≤5MB';
      return;
    }
    localFileInfo.value = `本地文件校验通过（${img.width}×${img.height}，${(file.size / 1024).toFixed(0)}KB，${file.type}），但 OSS 直传与 05 素材未联通，无法上传到 OSS 生成入库 URL。请填写已上传图片的可访问 URL。`;
    width.value = String(img.width);
    height.value = String(img.height);
    sizeKb.value = (file.size / 1024).toFixed(1);
    mime.value = file.type === 'image/jpg' ? 'image/jpeg' : file.type;
  };
  img.onerror = () => {
    URL.revokeObjectURL(objectUrl);
    error.value = '无法读取该图片的尺寸信息';
  };
  img.src = objectUrl;
}

function submitUrl(): void {
  error.value = '';
  const trimmedUrl = url.value.trim();
  if (!trimmedUrl) {
    error.value = '请填写图片 URL（或改用 05 素材 asset_id 契约）';
    return;
  }
  if (!/^https?:\/\//i.test(trimmedUrl) && !trimmedUrl.startsWith('/')) {
    error.value = '图片 URL 需为 http(s):// 地址或同源路径';
    return;
  }
  const minSide = props.categoryImage ? 600 : 800;
  const maxBytes = (props.categoryImage ? 2 : 5) * 1024 * 1024;
  const payload: ImageInput = { url: trimmedUrl };
  if (width.value || height.value || sizeKb.value) {
    const w = Number(width.value);
    const h = Number(height.value);
    const sizeBytes = Math.round(Number(sizeKb.value) * 1024);
    if (!Number.isFinite(w) || !Number.isFinite(h) || w <= 0 || h <= 0 || !Number.isFinite(sizeBytes) || sizeBytes <= 0) {
      error.value = '如填写尺寸元数据，宽度、高度、大小需同时填写且为有效正数';
      return;
    }
    if (w !== h || w < minSide || sizeBytes > maxBytes) {
      error.value = props.categoryImage ? '需 1:1、≥600×600、≤2MB' : '需 1:1、≥800×800、≤5MB';
      return;
    }
    payload.width = w;
    payload.height = h;
    payload.size_bytes = sizeBytes;
    payload.mime = mime.value;
  }
  emit('confirm', payload);
}
</script>

<template>
  <div v-if="open" class="modal-mask" @click.self="emit('close')">
    <div class="dialog" role="dialog" aria-modal="true" :aria-label="title" style="width:560px" data-testid="asset-dialog">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">{{ title }}</div>
          <div class="dialog-sub">ImageInput 契约：asset_id（05 返回）或 url；05 接入后统一登记素材引用</div>
        </div>
        <button class="dialog-close" aria-label="关闭" @click="emit('close')"><Icon name="close" :size="12" /></button>
      </div>
      <div class="dialog-body">
        <div class="notice notice-amber">
          <Icon name="alert" :size="14" />
          <div><b>05 素材选择器 / OSS 直传未联通。</b>本弹层显式预留 05 入口，并提供契约允许的 URL 录入通道；不伪造 asset_id、不伪造上传成功。</div>
        </div>

        <div class="field">
          <label>方式一：05 素材中心选择器</label>
          <div style="display:flex;gap:8px;align-items:center">
            <button class="btn btn-secondary" type="button" data-testid="open-05-selector" @click="openAssetStub">
              <Icon name="img" :size="14" />打开素材选择器
            </button>
            <span class="chip chip-amber">未联通</span>
          </div>
          <div v-if="stubResult" class="danger-box" data-testid="stub-05-result">
            <Icon name="alert" :size="14" /><div>{{ stubResult }}</div>
          </div>
        </div>

        <div class="field">
          <label>方式二：本地图片校验（OSS 直传未联通）</label>
          <div style="display:flex;gap:8px;align-items:center">
            <button class="btn btn-secondary btn-sm" type="button" @click="fileInputRef?.click()">选择本地文件校验</button>
            <input ref="fileInputRef" type="file" accept="image/png,image/jpeg,image/webp" style="display:none" @change="onPickLocalFile" />
            <span class="chip chip-amber">OSS 未联通</span>
          </div>
          <div v-if="localFileInfo" class="field-hint">{{ localFileInfo }}</div>
        </div>

        <div class="field">
          <label>方式三：图片 URL 录入（写入 url 字段）<span class="req">*</span></label>
          <input v-model="url" class="input" placeholder="https://.../image.png 或 /seed/knit-1.png" data-testid="asset-url-input" />
        </div>
        <div class="form-grid cols-2">
          <div class="field"><label>宽度 px（选填）</label><input v-model="width" class="input num" placeholder="1200" /></div>
          <div class="field"><label>高度 px（选填）</label><input v-model="height" class="input num" placeholder="1200" /></div>
          <div class="field"><label>文件大小 KB（选填）</label><input v-model="sizeKb" class="input num" placeholder="300" /></div>
          <div class="field">
            <label>格式 mime</label>
            <select v-model="mime" class="select">
              <option value="image/png">image/png</option>
              <option value="image/jpeg">image/jpeg</option>
              <option value="image/webp">image/webp</option>
            </select>
          </div>
        </div>
        <div class="field-hint">{{ categoryImage ? '需 1:1、≥600×600、≤2MB；不填尺寸时由服务端或后续校验处理' : '需 1:1、≥800×800、≤5MB；填写尺寸元数据时服务端会复核' }}</div>
        <div v-if="error" class="alert-banner" style="margin:0" data-testid="asset-error"><Icon name="alert" :size="14" /><div>{{ error }}</div></div>
      </div>
      <div class="dialog-foot">
        <button class="btn btn-secondary" type="button" @click="emit('close')">取消</button>
        <button class="btn btn-primary" type="button" data-testid="asset-confirm" @click="submitUrl">使用此 URL</button>
      </div>
    </div>
  </div>
</template>
