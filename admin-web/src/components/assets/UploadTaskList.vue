<script setup lang="ts">
import { ref } from 'vue';
import Icon from '../Icon.vue';
import { uploadStore, type UploadTask } from '../../stores/assetUpload';
import { formatBytes, formatDimension } from '../../utils/asset';

defineProps<{
  tasks: UploadTask[];
  compact?: boolean;
  groupName?: (id: number | null) => string;
}>();

const brokenPreviews = ref<Set<string>>(new Set());

function onPreviewError(id: string): void {
  const next = new Set(brokenPreviews.value);
  next.add(id);
  brokenPreviews.value = next;
}
</script>

<template>
  <div class="as-file-list" :class="{ 'is-compact': compact }">
    <div
      v-for="task in tasks"
      :key="task.id"
      class="as-file-row"
      :class="{ 'is-fail': task.status === 'failed', 'is-success': task.status === 'success' }"
      :data-testid="`upload-task-${task.id}`"
    >
      <div class="as-file-preview">
        <Icon name="img" :size="18" />
        <img
          v-if="task.previewUrl && !brokenPreviews.has(task.id)"
          :src="task.previewUrl"
          :alt="task.filename"
          class="as-file-preview-img"
          @error="onPreviewError(task.id)"
        />
      </div>
      <div class="as-file-main">
        <div class="as-file-name">
          <b>{{ task.filename }}</b>
          <span v-if="task.width && task.height" class="num">
            {{ formatDimension(task.width, task.height) }} · {{ formatBytes(task.size) }}
          </span>
          <span v-else class="num">{{ formatBytes(task.size) }}</span>
          <span v-if="groupName" class="as-file-group">→ {{ groupName(task.groupId) }}</span>
        </div>

        <template v-if="task.status === 'failed'">
          <div class="as-file-error">
            {{ task.errorMessage }}；<b>未入库</b>
          </div>
          <div class="as-progress-bar is-bad"><i style="width:8%"></i></div>
        </template>
        <template v-else-if="task.status === 'success'">
          <div class="as-progress-bar is-ok"><i style="width:100%"></i></div>
          <div v-if="task.sizeWarning" class="as-file-warn">{{ task.sizeWarning }}（已允许入库，不阻断）</div>
          <div v-else class="as-file-ok-sub">已生成素材记录 #A-{{ task.assetId }}，原图未裁剪未压缩</div>
        </template>
        <template v-else>
          <div v-if="task.errorMessage && task.status === 'queued'" class="as-file-queue-hint">{{ task.errorMessage }}</div>
          <div class="as-progress-bar"><i :style="{ width: `${task.progress}%` }"></i></div>
        </template>
      </div>

      <div class="as-file-state">
        <span v-if="task.status === 'success'" class="chip chip-green"><span class="dot"></span>已入库</span>
        <template v-else-if="task.status === 'failed'">
          <span class="chip chip-red">{{ task.httpStatus ? `${task.httpStatus} ` : '' }}{{ task.errorCode }}</span>
          <button v-if="task.retryable" type="button" class="btn-link" @click="uploadStore.retry(task.id)">重试</button>
          <span v-else class="as-file-hint">调整后重新选择</span>
          <button type="button" class="btn-link muted-link" @click="uploadStore.remove(task.id)">移除</button>
        </template>
        <template v-else-if="task.status === 'queued'">
          <span class="chip chip-gray">排队中</span>
          <button type="button" class="btn-link muted-link" @click="uploadStore.remove(task.id)">移除</button>
        </template>
        <template v-else>
          <span class="num as-file-pct">{{ task.progress }}%</span>
          <button type="button" class="btn-link danger" @click="uploadStore.cancel(task.id)">取消</button>
        </template>
      </div>
    </div>
    <div v-if="tasks.length === 0" class="as-queue-empty">尚未选择文件；可将图片拖入上方区域或点击批量选择。</div>
  </div>
</template>
