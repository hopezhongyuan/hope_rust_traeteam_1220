<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import {
  assignUserTags,
  batchAssignTags,
  listTags,
  type TagBatchAssignResponse,
  type TagDetail,
  type UserTagMutationResponse,
} from '../../api/tags';
import { formatTagError, parsePositiveIds, validateBatchTagInput } from '../../utils/tag';

const props = withDefaults(
  defineProps<{
    open: boolean;
    userIds: number[];
    excludeTagIds?: number[];
    isBatch?: boolean;
    title?: string;
    subtitle?: string;
  }>(),
  { excludeTagIds: () => [], isBatch: false, title: '', subtitle: '' },
);

const emit = defineEmits<{
  close: [];
  done: [result: UserTagMutationResponse | TagBatchAssignResponse];
}>();

const manualTags = ref<TagDetail[]>([]);
const loadingTags = ref(false);
const tagsLoadError = ref('');
const selectedTagIds = ref<number[]>([]);
const extraUsersText = ref('');
const reason = ref('');
const validationError = ref('');
const serverError = ref('');
const submitting = ref(false);

const excludedSet = computed(() => new Set(props.excludeTagIds));
const allUserIds = computed(() => Array.from(new Set([...props.userIds, ...parsePositiveIds(extraUsersText.value)])));

watch(
  () => props.open,
  (open) => {
    if (!open) return;
    selectedTagIds.value = [];
    extraUsersText.value = '';
    reason.value = '';
    validationError.value = '';
    serverError.value = '';
    tagsLoadError.value = '';
    void loadManualTags();
  },
  { immediate: true },
);

async function loadManualTags(): Promise<void> {
  loadingTags.value = true;
  tagsLoadError.value = '';
  try {
    const res = await listTags({ layer: 'manual', status: 'enabled', page: 1, page_size: 100 });
    manualTags.value = (res.items || []).filter((t) => t.layer === 'manual' && t.status === 'enabled');
  } catch (err) {
    manualTags.value = [];
    tagsLoadError.value = formatTagError(err, '加载手工标签失败');
  } finally {
    loadingTags.value = false;
  }
}

function isExcluded(id: number): boolean {
  return excludedSet.value.has(id);
}

async function submit(): Promise<void> {
  if (submitting.value) return;
  validationError.value = '';
  serverError.value = '';

  const check = validateBatchTagInput(allUserIds.value, selectedTagIds.value);
  if (check.error) {
    validationError.value = check.error;
    return;
  }
  const trimmedReason = reason.value.trim();
  if (Array.from(trimmedReason).length > 100) {
    validationError.value = '打标原因不能超过 100 字';
    return;
  }

  submitting.value = true;
  try {
    const result = !props.isBatch
      ? await assignUserTags(check.userIds[0], check.tagIds, trimmedReason)
      : await batchAssignTags(check.userIds, check.tagIds, trimmedReason);
    emit('done', result);
  } catch (err) {
    serverError.value = formatTagError(err, props.isBatch ? '批量打标失败' : '打标失败');
  } finally {
    submitting.value = false;
  }
}
</script>

<template>
  <Teleport to="body">
    <div v-if="open" class="modal-mask" style="z-index:90" @click.self="!submitting && emit('close')">
      <div v-focus-trap="() => { if (!submitting) emit('close'); }" class="dialog" style="width:580px" role="dialog" aria-modal="true" aria-label="添加手工标签" data-testid="tag-assign-modal">
        <div class="dialog-head">
          <div>
            <div class="dialog-title">{{ title || (isBatch ? `批量打手工标签（已选 ${userIds.length} 位用户）` : '添加手工标签') }}</div>
            <div class="dialog-sub">{{ subtitle || '仅可选择启用中的手工标签；自动规则标签不可手动添加。' }}</div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭" :disabled="submitting" data-testid="tag-assign-close" @click="emit('close')">
            <Icon name="close" :size="12" />
          </button>
        </div>

        <div class="dialog-body">
          <div class="tg-notice" data-testid="tag-assign-summary">
            <Icon name="tag" :size="14" />
            <span>目标用户 <b>{{ allUserIds.length }}</b> 位 · 已选标签 <b>{{ selectedTagIds.length }}</b> 个 · 上限：用户 1–500、标签 1–20</span>
          </div>

          <div class="field">
            <label>选择手工标签 <span class="req">*</span></label>
            <div v-if="loadingTags" class="skeleton" style="height:90px;width:100%"></div>
            <div v-else-if="tagsLoadError" class="alert-banner" style="margin:0" data-testid="tag-assign-load-error">
              <Icon name="alert" :size="14" /><div>{{ tagsLoadError }}</div>
            </div>
            <div v-else class="tg-check-list" data-testid="tag-assign-options">
              <label
                v-for="t in manualTags"
                :key="t.id"
                class="tg-check-row"
                :class="{ 'is-checked': selectedTagIds.includes(t.id), 'is-disabled': isExcluded(t.id) }"
              >
                <input
                  v-model="selectedTagIds"
                  type="checkbox"
                  :value="t.id"
                  :disabled="isExcluded(t.id) || submitting"
                  :data-testid="`tag-assign-check-${t.id}`"
                />
                <span class="tg-check-name">{{ t.name }}</span>
                <span class="hint">{{ isExcluded(t.id) ? '已添加 · 不可重复' : `手工 · 已有 ${t.member_count} 人` }}</span>
              </label>
              <div v-if="!manualTags.length" class="empty-state" style="padding:20px"><div class="empty-desc">暂无启用的手工标签，请先在「用户标签」页创建手工标签。</div></div>
            </div>
          </div>

          <div v-if="isBatch" class="field">
            <label>追加用户 ID（选填）</label>
            <input v-model="extraUsersText" class="input" placeholder="可补充勾选之外的数字用户 ID，逗号分隔" data-testid="tag-assign-extra-users" />
            <div class="field-hint">与上方勾选用户合并去重后提交，总数须为 1–500。</div>
          </div>

          <div class="field">
            <label>原因（选填，≤100 字）</label>
            <input v-model="reason" class="input" maxlength="100" placeholder="例如：线下活动留资、客服回访标记" data-testid="tag-assign-reason" />
            <div class="field-hint">打标与移除会记录到操作日志；移除手工标签时原因必填。</div>
          </div>

          <div v-if="validationError" class="alert-banner" style="margin:0;background:var(--amber-soft);color:#7a4a00" data-testid="tag-assign-validation-error">
            <Icon name="alert" :size="14" /><div>{{ validationError }}</div>
          </div>
          <div v-if="serverError" class="alert-banner" style="margin:0" data-testid="tag-assign-server-error">
            <Icon name="alert" :size="14" /><div>{{ serverError }}</div>
          </div>
        </div>

        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="submitting" data-testid="tag-assign-cancel" @click="emit('close')">取消</button>
          <button type="button" class="btn btn-primary" :disabled="submitting" data-testid="tag-assign-submit" @click="submit">
            {{ submitting ? '提交中…' : isBatch ? '确认批量打标' : '确认添加' }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
