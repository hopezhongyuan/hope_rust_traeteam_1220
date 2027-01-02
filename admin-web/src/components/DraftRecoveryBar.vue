<script setup lang="ts">
import Icon from './Icon.vue';
import { formatDraftSavedTime } from '../utils/sessionDraft';

const props = defineProps<{
  savedAt: number;
  testId?: string;
}>();

const emit = defineEmits<{
  restore: [];
  discard: [];
}>();
</script>

<template>
  <div class="draft-recovery-bar" role="status" data-testid="draft-recovery-bar">
    <Icon name="doc" :size="14" />
    <div class="draft-recovery-text">
      检测到登录到期前未保存的草稿（保存于 {{ formatDraftSavedTime(props.savedAt) }}），是否恢复？
    </div>
    <div class="draft-recovery-actions">
      <button type="button" class="btn btn-primary btn-sm" data-testid="draft-restore-btn" @click="emit('restore')">恢复草稿</button>
      <button type="button" class="btn btn-secondary btn-sm" data-testid="draft-discard-btn" @click="emit('discard')">丢弃</button>
    </div>
  </div>
</template>

<style scoped>
.draft-recovery-bar {
  display: flex; align-items: center; gap: 10px; flex-wrap: wrap;
  padding: 10px 14px; margin-bottom: 14px;
  border: 1px solid #cfe0f8; border-radius: 12px; background: var(--blue-soft);
  color: #28527f; font-size: 12px; line-height: 1.5;
}
.draft-recovery-text { flex: 1; min-width: 200px; }
.draft-recovery-actions { display: flex; align-items: center; gap: 8px; }
</style>
