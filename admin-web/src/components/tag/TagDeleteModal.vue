<script setup lang="ts">
import { ref, watch } from 'vue';
import Icon from '../Icon.vue';
import { deleteTag, type TagDetail } from '../../api/tags';
import { couponReferencesFromError, formatTagError } from '../../utils/tag';

const props = defineProps<{
  open: boolean;
  tag: TagDetail | null;
}>();

const emit = defineEmits<{
  close: [];
  deleted: [tag: TagDetail];
}>();

const loading = ref(false);
const blocked = ref(false);
const errorText = ref('');
const references = ref<Array<{ template_id: number; template_name: string }>>([]);

watch(
  () => [props.open, props.tag?.id],
  ([open]) => {
    if (!open) return;
    loading.value = false;
    blocked.value = false;
    errorText.value = '';
    references.value = [];
  },
  { immediate: true },
);

async function confirmDelete(): Promise<void> {
  if (!props.tag || loading.value || blocked.value) return;
  loading.value = true;
  errorText.value = '';
  try {
    const deleted = await deleteTag(props.tag.id);
    emit('deleted', deleted);
  } catch (err) {
    errorText.value = formatTagError(err, '删除标签失败');
    references.value = couponReferencesFromError(err);
    if (references.value.length || (err && typeof err === 'object' && 'code' in err && err.code === 'TAG_IN_USE')) {
      blocked.value = true;
    }
  } finally {
    loading.value = false;
  }
}
</script>

<template>
  <div v-if="open && tag" class="modal-mask" @click.self="!loading && emit('close')">
    <div v-focus-trap="() => { if (!loading) emit('close'); }" class="dialog" role="dialog" aria-modal="true" :aria-label="blocked ? '无法删除标签' : '删除标签'" data-testid="tag-delete-modal">
      <div class="dialog-head">
        <div>
          <div class="dialog-title" :style="blocked ? 'color:var(--red)' : ''">{{ blocked ? `无法删除「${tag.name}」` : `删除标签「${tag.name}」` }}</div>
          <div class="dialog-sub">
            {{ blocked ? '该标签正被优惠券模板引用，需先解除引用后再删除。' : '删除后不再参与筛选与打标，历史成员与操作日志保留，名称可重新使用；自动标签删除同时停用规则。' }}
          </div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" :disabled="loading" @click="emit('close')"><Icon name="close" :size="12" /></button>
      </div>

      <div class="dialog-body">
        <div v-if="blocked" class="card" style="box-shadow:none;margin:0" data-testid="tag-delete-references">
          <div class="card-head" style="padding:10px 14px"><div class="card-title" style="font-size:13px">引用该标签的优惠券模板（{{ references.length }} 个）</div></div>
          <div class="card-body" style="padding-top:4px;display:flex;flex-direction:column;gap:8px">
            <div v-for="r in references" :key="r.template_id" class="tg-ref-row" data-testid="tag-delete-ref-item">
              <b class="tag-delete-ref-name">{{ r.template_name }}</b>
              <span class="hint">模板 ID #{{ r.template_id }}</span>
            </div>
            <div v-if="!references.length" class="field-hint">存在优惠券模板引用，请先在营销模块解除引用后重试。</div>
          </div>
        </div>
        <div v-else class="danger-box">
          <Icon name="alert" :size="14" />
          <div>确认软删除标签「{{ tag.name }}」（当前 {{ tag.member_count }} 人）？删除后不可用于筛选与发券，历史成员与操作日志仍可追溯。</div>
        </div>

        <div v-if="errorText" class="alert-banner" style="margin:0" data-testid="tag-delete-error">
          <Icon name="alert" :size="14" /><div>{{ errorText }}</div>
        </div>
      </div>

      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" :disabled="loading" data-testid="tag-delete-cancel" @click="emit('close')">
          {{ blocked ? '知道了' : '取消' }}
        </button>
        <button v-if="!blocked" type="button" class="btn btn-danger" :disabled="loading" data-testid="tag-delete-confirm" @click="confirmDelete">
          {{ loading ? '删除中…' : '确认删除' }}
        </button>
      </div>
    </div>
  </div>
</template>
