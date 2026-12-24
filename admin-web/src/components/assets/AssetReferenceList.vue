<script setup lang="ts">
import Icon from '../Icon.vue';
import type { AssetReferenceView } from '../../api/types';
import { referencePresentation } from '../../utils/asset';
import { navigate } from '../../router';
import { showToast } from '../../stores/toast';

const props = withDefaults(
  defineProps<{
    items: AssetReferenceView[];
    compact?: boolean;
  }>(),
  { compact: false },
);

const emit = defineEmits<{ jumped: [] }>();

function openReference(ref: AssetReferenceView): void {
  const view = referencePresentation(ref);
  if (view.canNavigate && view.path) {
    navigate(view.path, view.query || {});
    emit('jumped');
    return;
  }
  showToast(view.unavailableReason || '该模块前端尚未上线，暂无法跳转', 4200);
}

void props;
</script>

<template>
  <div class="as-ref-list" :class="{ 'is-compact': compact }">
    <div v-for="refItem in items" :key="refItem.id" class="as-ref-item" :data-testid="`ref-item-${refItem.id}`">
      <span class="as-ref-icon">
        <Icon :name="refItem.module === 'product' ? 'bag' : refItem.module === 'category' ? 'grid' : 'layers'" :size="15" />
      </span>
      <div class="as-ref-main">
        <div class="as-ref-title">{{ referencePresentation(refItem).title }}</div>
        <div class="as-ref-sub">
          <span class="as-ref-module">模块：{{ referencePresentation(refItem).moduleLabel }}</span>
          <span>位置：{{ referencePresentation(refItem).positionLabel }}</span>
          <span v-if="!compact">对象 ID：{{ refItem.target_id }}</span>
        </div>
      </div>
      <button
        v-if="referencePresentation(refItem).canNavigate"
        type="button"
        class="btn-link as-ref-jump"
        :data-testid="`ref-jump-${refItem.id}`"
        @click="openReference(refItem)"
      >
        {{ refItem.module === 'product' ? '去商品' : '去分类' }}<Icon name="chev" :size="12" />
      </button>
      <button
        v-else
        type="button"
        class="btn-link as-ref-jump as-ref-unavailable"
        :title="referencePresentation(refItem).unavailableReason"
        @click="openReference(refItem)"
      >
        未上线模块
      </button>
    </div>
  </div>
</template>
