<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import { getTagMergePreview, listTags, mergeTags, type TagDetail, type TagMergeResponse } from '../../api/tags';
import { couponReferencesFromError, formatTagError, tagLayerClass, tagLayerLabel, tagStatusLabel } from '../../utils/tag';

const props = defineProps<{
  open: boolean;
  source: TagDetail | null;
}>();

const emit = defineEmits<{
  close: [];
  merged: [result: TagMergeResponse];
}>();

const step = ref<'preview' | 'confirm'>('preview');
const candidates = ref<TagDetail[]>([]);
const targetId = ref('');
const preview = ref<TagMergeResponse | null>(null);
const loadingTargets = ref(false);
const previewLoading = ref(false);
const merging = ref(false);
const errorText = ref('');
const references = ref<Array<{ template_id: number; template_name: string }>>([]);

let previewSeq = 0;

const selectedTarget = computed(() => candidates.value.find((t) => String(t.id) === targetId.value) || null);

watch(
  () => [props.open, props.source?.id],
  ([open]) => {
    if (!open || !props.source) return;
    step.value = 'preview';
    preview.value = null;
    targetId.value = '';
    errorText.value = '';
    references.value = [];
    merging.value = false;
    void loadCandidates(props.source);
  },
  { immediate: true },
);

async function loadCandidates(source: TagDetail): Promise<void> {
  loadingTargets.value = true;
  try {
    const res = await listTags({ layer: source.layer, status: 'enabled', page: 1, page_size: 100 });
    if (!props.open || props.source?.id !== source.id) return;
    candidates.value = (res.items || []).filter((t) => t.id !== source.id && t.status === 'enabled');
    if (candidates.value.length === 1) targetId.value = String(candidates.value[0].id);
  } catch (err) {
    if (!props.open || props.source?.id !== source.id) return;
    candidates.value = [];
    errorText.value = formatTagError(err, '加载可合并目标标签失败');
  } finally {
    loadingTargets.value = false;
  }
}

watch(targetId, () => {
  if (!props.open) return;
  void loadPreview();
});

async function loadPreview(): Promise<void> {
  preview.value = null;
  errorText.value = '';
  references.value = [];
  if (!props.source || !targetId.value) return;
  const targetNum = Number(targetId.value);
  const seq = ++previewSeq;
  previewLoading.value = true;
  try {
    const res = await getTagMergePreview(props.source.id, targetNum);
    if (seq !== previewSeq) return;
    preview.value = res;
  } catch (err) {
    if (seq !== previewSeq) return;
    errorText.value = formatTagError(err, '获取合并预览失败');
    references.value = couponReferencesFromError(err);
  } finally {
    if (seq === previewSeq) previewLoading.value = false;
  }
}

async function executeMerge(): Promise<void> {
  if (!props.source || !targetId.value || merging.value) return;
  merging.value = true;
  errorText.value = '';
  references.value = [];
  try {
    const result = await mergeTags(props.source.id, Number(targetId.value), true);
    emit('merged', result);
  } catch (err) {
    errorText.value = formatTagError(err, '合并执行失败');
    references.value = couponReferencesFromError(err);
  } finally {
    merging.value = false;
  }
}
</script>

<template>
  <div v-if="open && source" class="modal-mask" @click.self="!merging && emit('close')">
    <div v-focus-trap="() => { if (!merging) emit('close'); }" class="dialog" style="width:640px" role="dialog" aria-modal="true" aria-label="合并标签" data-testid="tag-merge-modal">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">合并标签</div>
          <div class="dialog-sub">仅同层可合并；源标签合并后置「已合并」只读；合并不可撤销。</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" :disabled="merging" @click="emit('close')"><Icon name="close" :size="12" /></button>
      </div>

      <div class="dialog-body">
        <div class="field">
          <label>源标签（合并后只读）</label>
          <div class="input tg-source-box" data-testid="tag-merge-source">
            <span class="tg-layer-chip" :class="tagLayerClass(source.layer)">{{ tagLayerLabel(source.layer) }}</span>
            <b>{{ source.name }}</b>
            <span class="hint" style="margin-left:auto">{{ source.member_count }} 人 · {{ tagStatusLabel(source.status) }}</span>
          </div>
        </div>

        <div class="field">
          <label>目标标签（保留） <span class="req">*</span></label>
          <select v-model="targetId" class="select" :disabled="merging || loadingTargets || step === 'confirm'" data-testid="tag-merge-target">
            <option value="">{{ loadingTargets ? '加载中…' : candidates.length ? '请选择同层启用目标标签' : '暂无同层启用目标标签' }}</option>
            <option v-for="t in candidates" :key="t.id" :value="String(t.id)">{{ t.name }}（{{ tagLayerLabel(t.layer) }} · {{ t.member_count }} 人）</option>
          </select>
          <div class="field-hint">仅列出同类型、启用且未合并的标签。</div>
        </div>

        <div v-if="previewLoading" class="tg-notice" data-testid="tag-merge-preview-loading">正在获取合并预览…</div>

        <template v-if="preview">
          <div class="tg-merge-grid" data-testid="tag-merge-preview">
            <div class="tg-pv"><div class="k">源标签人数</div><div class="v" data-testid="tag-merge-source-count">{{ preview.source_member_count }}<small>人</small></div></div>
            <div class="tg-pv"><div class="k">目标标签人数</div><div class="v" data-testid="tag-merge-target-count">{{ preview.target_member_count }}<small>人</small></div></div>
            <div class="tg-pv"><div class="k">重叠人数</div><div class="v" data-testid="tag-merge-overlap-count">{{ preview.overlap_count }}<small>人</small></div></div>
            <div class="tg-pv"><div class="k">预计新增</div><div class="v" style="color:var(--green)" data-testid="tag-merge-expected-new">{{ preview.expected_new_count }}<small>人</small></div></div>
          </div>
          <div class="tg-notice">
            <Icon name="info" :size="14" />
            <span>合并后目标标签预计共 <b>{{ preview.target_member_count_after }}</b> 人；源标签成员并入目标（已有成员不重复），源标签置「已合并」。</span>
          </div>
        </template>

        <div v-if="step === 'confirm'" class="danger-box" data-testid="tag-merge-confirm-step">
          <Icon name="alert" :size="14" />
          <div>
            <b>二次确认（不可撤销）：</b>确认将「{{ source.name }}」并入「{{ selectedTarget?.name || targetId }}」？预计新增 {{ preview?.expected_new_count ?? '—' }} 人，合并后源标签不可恢复、不可再编辑或打标。
          </div>
        </div>

        <div v-if="errorText" class="alert-banner" style="margin:0" data-testid="tag-merge-error">
          <Icon name="alert" :size="14" />
          <div>
            <div>{{ errorText }}</div>
            <ul v-if="references.length" class="tg-ref-list" data-testid="tag-merge-ref-list">
              <li v-for="r in references" :key="r.template_id">{{ r.template_name }}</li>
            </ul>
          </div>
        </div>
      </div>

      <div class="dialog-foot">
        <button v-if="step === 'confirm'" type="button" class="btn btn-secondary" :disabled="merging" data-testid="tag-merge-back" @click="step = 'preview'">返回预览</button>
        <button v-else type="button" class="btn btn-secondary" :disabled="merging" data-testid="tag-merge-cancel" @click="emit('close')">取消</button>
        <button
          v-if="step === 'preview'"
          type="button"
          class="btn btn-primary"
          :disabled="!preview || previewLoading || !targetId"
          data-testid="tag-merge-submit"
          @click="step = 'confirm'"
        >
          确认合并（下一步二次确认）
        </button>
        <button v-else type="button" class="btn btn-danger" :disabled="merging || !targetId" data-testid="tag-merge-confirm" @click="executeMerge">
          {{ merging ? '合并中…' : '确认执行合并（不可撤销）' }}
        </button>
      </div>
    </div>
  </div>
</template>
