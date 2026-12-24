<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { assetApi } from '../../api/assets';
import type { AssetGroupItem } from '../../api/types';
import Icon from '../Icon.vue';
import { uploadStore } from '../../stores/assetUpload';
import { session } from '../../stores/session';
import { showToast } from '../../stores/toast';
import UploadTaskList from './UploadTaskList.vue';

const props = withDefaults(defineProps<{ initialGroupId?: number | null }>(), { initialGroupId: null });

const groups = ref<AssetGroupItem[]>([]);
const targetGroup = ref<string>(props.initialGroupId ? String(props.initialGroupId) : '');
const fileInputRef = ref<HTMLInputElement | null>(null);
const dragging = ref(false);

const groupOptions = computed(() => [
  { label: '未分组', value: '' },
  ...groups.value.map((g) => ({ label: `${g.name}（${g.asset_count}）`, value: String(g.id) })),
]);

function groupName(id: number | null): string {
  if (!id) return '未分组';
  return groups.value.find((g) => g.id === id)?.name || `分组 #${id}`;
}

function handleFiles(fileList: FileList | File[] | null): void {
  if (!fileList) return;
  const files = Array.from(fileList);
  if (files.length === 0) return;
  const groupId = targetGroup.value ? Number(targetGroup.value) : null;
  const res = uploadStore.enqueue(files, groupId);
  if (res.accepted) {
    const invalidCount = res.taskIds.length - uploadStore.items.slice(0, res.taskIds.length).filter((t) => t.status === 'queued').length;
    showToast(
      invalidCount > 0
        ? `已接收 ${res.taskIds.length} 个文件，其中 ${invalidCount} 个未通过格式/大小预检，未上传`
        : `已加入 ${res.taskIds.length} 个上传任务（最多同时 3 个）`,
    );
  }
}

function onInputChange(event: Event): void {
  const input = event.target as HTMLInputElement;
  handleFiles(input.files);
  input.value = '';
}

function onDrop(event: DragEvent): void {
  event.preventDefault();
  dragging.value = false;
  if (!session.canAssetUpload) return;
  handleFiles(event.dataTransfer?.files || null);
}

onMounted(async () => {
  try {
    const res = await assetApi.groups();
    groups.value = res.items;
  } catch {
    // group select falls back to ungrouped; permission errors are handled by page
  }
});

defineExpose({
  openFilePicker: () => fileInputRef.value?.click(),
});
</script>

<template>
  <div class="as-upload-panel">
    <div v-if="!session.canAssetUpload" class="as-forbidden-inline" data-testid="upload-forbidden-state">
      <div class="empty-icon"><Icon name="lock" :size="28" /></div>
      <div class="empty-title">缺少 asset:upload 权限</div>
      <div class="empty-desc">当前角色「{{ session.role.roleLabel }}」无上传权限，上传按钮与拖拽上传已停用。直接调用接口服务端亦会返回 403。</div>
    </div>

    <template v-else>
      <div class="as-upload-target-row">
        <div class="field" style="max-width:280px">
          <label>上传到分组</label>
          <select v-model="targetGroup" class="select" data-testid="upload-group-select">
            <option v-for="opt in groupOptions" :key="opt.value" :value="opt.value">{{ opt.label }}</option>
          </select>
        </div>
        <div class="as-concurrency-hint">
          <span class="chip chip-blue">并发上限 3</span>
          <span class="chip chip-gray">单批 ≤20 张</span>
          <span class="hint">第 4 个任务自动排队；若服务端返回 429 将等待重试</span>
        </div>
      </div>

      <div
        class="as-dropzone"
        :class="{ 'is-drag': dragging }"
        data-testid="asset-dropzone"
        @click="fileInputRef?.click()"
        @dragover.prevent="dragging = true"
        @dragleave.prevent="dragging = false"
        @drop="onDrop"
      >
        <div class="as-dz-icon"><Icon name="upload" :size="22" /></div>
        <div class="as-dz-title">拖拽图片到这里，或点击选择文件</div>
        <div class="as-dz-sub">松开即加入上传队列，单批最多 20 张，超出整批拒绝</div>
        <div class="as-dz-rules">
          <span>jpg / jpeg / png / webp</span><span>单张 ≤ 5MB</span><span>最短边建议 ≥ 600px（不阻断）</span><span>原图保留 · 不裁剪不压缩</span>
        </div>
        <input
          ref="fileInputRef"
          type="file"
          multiple
          accept=".jpg,.jpeg,.png,.webp,image/jpeg,image/png,image/webp"
          style="display:none"
          data-testid="upload-file-input"
          @change="onInputChange"
        />
      </div>

      <div v-if="uploadStore.lastBatchRejection" class="alert-banner" style="margin:0" data-testid="batch-limit-banner">
        <Icon name="alert" :size="14" />
        <div>
          <b>{{ uploadStore.lastBatchRejection.status }} {{ uploadStore.lastBatchRejection.code }}：</b>
          {{ uploadStore.lastBatchRejection.message }}
        </div>
        <button type="button" class="btn-link" style="margin-left:auto" @click="uploadStore.clearBatchRejection()">知道了</button>
      </div>

      <div v-if="uploadStore.ossConfigError" class="alert-banner as-oss-banner" style="margin:0" data-testid="oss-config-error">
        <Icon name="alert" :size="14" />
        <div>
          <b>503 OSS_NOT_CONFIGURED：</b>{{ uploadStore.ossConfigError }}。请联系 SRE 配置 OSS_ENDPOINT / OSS_BUCKET / 密钥后再重试，失败任务不会生成素材记录。
        </div>
        <button type="button" class="btn-link" style="margin-left:auto" @click="uploadStore.ossConfigError = ''">关闭</button>
      </div>

      <div class="as-queue-section">
        <div class="as-row-between" style="margin-bottom:10px">
          <span class="card-title" style="font-size:15px">上传队列 · {{ uploadStore.summary.total }} 张</span>
          <div class="as-queue-actions">
            <span class="hint num">
              成功 {{ uploadStore.summary.success }} · 进行中 {{ uploadStore.summary.uploading }} · 排队 {{ uploadStore.summary.queued }} · 失败 {{ uploadStore.summary.failed }}
            </span>
            <button v-if="uploadStore.summary.failed > 0" type="button" class="btn btn-sm btn-secondary" data-testid="retry-failed-btn" @click="uploadStore.retryFailed()">
              <Icon name="refresh" :size="12" />重试失败项
            </button>
            <button v-if="uploadStore.summary.success > 0" type="button" class="btn btn-sm btn-secondary" @click="uploadStore.clearCompleted()">清除成功记录</button>
          </div>
        </div>
        <UploadTaskList :tasks="uploadStore.items" :group-name="groupName" />
      </div>

      <div class="notice">
        <Icon name="info" :size="14" />
        <div>失败任务保留在队列中，重试沿用同一幂等键，成功后仅生成 1 条素材记录；OSS 未配置或网络失败时不会显示成功。</div>
      </div>
    </template>
  </div>
</template>
