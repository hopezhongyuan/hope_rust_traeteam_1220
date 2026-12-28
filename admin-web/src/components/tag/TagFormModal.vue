<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import { apiRequest } from '../../api/client';
import { createTag, updateTag, type TagDetail } from '../../api/tags';
import {
  MAX_RULE_CONDITIONS,
  TAG_LAYER_OPTIONS,
  buildConditionFromField,
  buildRulePayload,
  conditionsFromRule,
  formatTagError,
  ruleFieldSpec,
  ruleFieldsForLayer,
  tagLayerLabel,
  validateTagDraft,
  type EditableCondition,
} from '../../utils/tag';

const props = defineProps<{
  open: boolean;
  tag: TagDetail | null;
}>();

const emit = defineEmits<{
  close: [];
  saved: [payload: { tag: TagDetail; ruleChanged: boolean; recalculated: boolean }];
}>();

interface TagFormState {
  name: string;
  layer: string;
  description: string;
  status: 'enabled' | 'disabled';
  conditions: EditableCondition[];
}

const form = reactive<TagFormState>({ name: '', layer: 'trade', description: '', status: 'enabled', conditions: [] });
const saving = ref(false);
const serverError = ref('');
const nameError = ref('');
const descriptionError = ref('');
const ruleError = ref('');
const conditionErrors = reactive<Record<number, string>>({});

const memberLevels = ref<Array<{ id: number; name: string }>>([]);
let levelsRequested = false;

const isEdit = computed(() => Boolean(props.tag));
const isManual = computed(() => form.layer === 'manual');
const fieldSpecs = computed(() => ruleFieldsForLayer(form.layer));

function loadMemberLevels(): void {
  if (levelsRequested) return;
  levelsRequested = true;
  apiRequest<{ items: Array<{ id: number; name: string }> }>('/admin/marketing/levels', {
    requiredPermission: 'marketing:read',
    skipForbiddenRedirect: true,
  })
    .then((res) => {
      memberLevels.value = (res.items || []).map((l) => ({ id: l.id, name: l.name }));
    })
    .catch(() => {
      memberLevels.value = [];
    });
}

onMounted(loadMemberLevels);

watch(
  () => [props.open, props.tag?.id],
  ([open]) => {
    if (!open) return;
    serverError.value = '';
    clearErrors();
    saving.value = false;
    loadMemberLevels();
    const t = props.tag;
    if (t) {
      form.name = t.name;
      form.layer = t.layer;
      form.description = t.description || '';
      form.status = t.status === 'disabled' ? 'disabled' : 'enabled';
      form.conditions = conditionsFromRule(t.rule || t.rule_json, t.layer);
    } else {
      form.name = '';
      form.layer = 'trade';
      form.description = '';
      form.status = 'enabled';
      form.conditions = [buildConditionFromField(ruleFieldsForLayer('trade')[0].field)];
    }
  },
  { immediate: true },
);

function clearErrors(): void {
  nameError.value = '';
  descriptionError.value = '';
  ruleError.value = '';
  for (const k of Object.keys(conditionErrors)) delete conditionErrors[Number(k)];
}

function onLayerChange(): void {
  clearErrors();
  serverError.value = '';
  if (form.layer === 'manual') {
    form.conditions = [];
  } else {
    form.conditions = [buildConditionFromField(ruleFieldsForLayer(form.layer)[0].field)];
  }
}

function availableFields(idx: number) {
  const used = new Set(form.conditions.map((c, i) => (i === idx ? '' : c.field)));
  return fieldSpecs.value.filter((f) => !used.has(f.field));
}

function onFieldChange(idx: number, field: string): void {
  form.conditions[idx] = buildConditionFromField(field);
  delete conditionErrors[idx];
  ruleError.value = '';
}

function addCondition(): void {
  if (form.conditions.length >= MAX_RULE_CONDITIONS) return;
  const used = new Set(form.conditions.map((c) => c.field));
  const next = fieldSpecs.value.find((f) => !used.has(f.field));
  if (!next) return;
  form.conditions.push(buildConditionFromField(next.field));
  ruleError.value = '';
}

function removeCondition(idx: number): void {
  if (form.conditions.length <= 1) return;
  form.conditions.splice(idx, 1);
  ruleError.value = '';
}

function toggleLevelId(cond: EditableCondition, levelId: number): void {
  const ids = String(cond.value || '')
    .split(',')
    .map((s) => Number(s.trim()))
    .filter((n) => Number.isSafeInteger(n) && n > 0);
  const next = ids.includes(levelId) ? ids.filter((n) => n !== levelId) : [...ids, levelId];
  cond.value = next.join(',');
}

function isLevelSelected(cond: EditableCondition, levelId: number): boolean {
  return String(cond.value || '').split(',').map((s) => Number(s.trim())).includes(levelId);
}

function opLabel(op: string): string {
  const map: Record<string, string> = { gte: '≥', eq: '=', lt: '<', within_days: '近 N 天内', before_days: '超过 N 天未下单', in: '属于' };
  return map[op] || op;
}

async function submit(): Promise<void> {
  if (saving.value) return;
  clearErrors();
  serverError.value = '';
  const check = validateTagDraft({
    name: form.name,
    layer: form.layer,
    description: form.description,
    conditions: form.conditions,
  });
  nameError.value = check.nameError;
  descriptionError.value = check.descriptionError;
  ruleError.value = check.ruleError;
  Object.assign(conditionErrors, check.conditionErrors);
  if (!check.valid) return;

  saving.value = true;
  const body: { name: string; layer?: string; description: string; status: 'enabled' | 'disabled'; rule?: ReturnType<typeof buildRulePayload> } = {
    name: form.name.trim(),
    description: form.description.trim(),
    status: form.status,
  };
  if (!isManual.value) body.rule = buildRulePayload(form.conditions);
  if (!props.tag) body.layer = form.layer;

  try {
    const before = props.tag;
    const saved = before
      ? await updateTag(before.id, { name: body.name, description: body.description, status: body.status, ...(body.rule ? { rule: body.rule } : {}) })
      : await createTag(body as Parameters<typeof createTag>[0]);
    const ruleChanged = !isManual.value && (!before || saved.rule_version !== before.rule_version);
    const recalculated = !isManual.value && (!before || ruleChanged || (before.status !== 'enabled' && saved.status === 'enabled'));
    emit('saved', { tag: saved, ruleChanged, recalculated });
  } catch (err) {
    serverError.value = formatTagError(err, '保存标签失败');
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <div v-if="open" class="modal-mask" @click.self="!saving && emit('close')">
    <div class="dialog tg-dialog-wide" role="dialog" aria-modal="true" :aria-label="isEdit ? '编辑标签' : '新建标签'" data-testid="tag-form-modal">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">{{ isEdit ? '编辑标签' : '新建标签' }} <span class="tag tg-layer-manual" style="margin-left:6px">{{ isManual ? '手工标签' : '自动规则' }}</span></div>
          <div class="dialog-sub">交易 / 行为 / 来源层按白名单规则自动打标；保存后即时触发重算成员。手工层不配置规则，仅人工打标。</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" :disabled="saving" data-testid="tag-form-close" @click="emit('close')">
          <Icon name="close" :size="12" />
        </button>
      </div>

      <div class="dialog-body">
        <div class="tg-form-grid">
          <div class="field">
            <label>标签名称 <span class="req">*</span></label>
            <input v-model="form.name" class="input" :class="{ 'is-error': nameError }" maxlength="16" placeholder="1–16 字，全局唯一" data-testid="tag-form-name" @input="nameError = ''" />
            <div v-if="nameError" class="field-error" data-testid="tag-form-name-error">{{ nameError }}</div>
            <div v-else class="field-hint">1–16 字，trim 后全局唯一（重名返回 409 TAG_NAME_DUPLICATE）</div>
          </div>
          <div class="field">
            <label>标签层 <span class="req">*</span></label>
            <select v-model="form.layer" class="select" :disabled="isEdit" data-testid="tag-form-layer" @change="onLayerChange">
              <option v-for="opt in TAG_LAYER_OPTIONS" :key="opt.value" :value="opt.value">{{ opt.label }} {{ opt.value }}{{ opt.value === 'manual' ? '（无规则）' : '' }}</option>
            </select>
            <div class="field-hint">{{ isEdit ? `创建后不可改层（当前：${tagLayerLabel(form.layer)}）` : '层决定可配置的规则字段白名单' }}</div>
          </div>
        </div>

        <div class="field">
          <label>描述</label>
          <input v-model="form.description" class="input" :class="{ 'is-error': descriptionError }" maxlength="200" placeholder="选填，说明标签业务用途（≤200 字）" data-testid="tag-form-description" />
          <div v-if="descriptionError" class="field-error">{{ descriptionError }}</div>
        </div>

        <div class="field">
          <label>状态</label>
          <div class="tg-radio-row">
            <label class="tg-radio-label"><input v-model="form.status" type="radio" value="enabled" data-testid="tag-form-status-enabled" /> 启用</label>
            <label class="tg-radio-label"><input v-model="form.status" type="radio" value="disabled" data-testid="tag-form-status-disabled" /> 停用</label>
            <span class="hint">停用后规则与成员保留、成员冻结，不再参与用户筛选与打标选择</span>
          </div>
        </div>

        <div v-if="!isManual" class="field" data-testid="tag-rule-builder">
          <label>自动规则条件 <span class="req">*</span> <span class="hint tg-label-right">条件之间为 AND · 最多 5 条 · 当前 {{ form.conditions.length }} 条</span></label>
          <div class="tg-rule-box">
            <template v-for="(cond, idx) in form.conditions" :key="idx">
              <div v-if="idx > 0" class="tg-rule-and">AND</div>
              <div class="tg-rule-row" :data-index="idx" data-testid="tag-condition-row">
                <select
                  class="select"
                  :value="cond.field"
                  :data-testid="`tag-cond-field-${idx}`"
                  aria-label="规则字段"
                  @change="onFieldChange(idx, ($event.target as HTMLSelectElement).value)"
                >
                  <option v-for="f in availableFields(idx)" :key="f.field" :value="f.field">{{ f.label }}</option>
                </select>
                <select v-model="cond.op" class="select" :data-testid="`tag-cond-op-${idx}`" aria-label="运算符">
                  <option v-for="op in ruleFieldSpec(cond.field)?.ops || []" :key="op" :value="op">{{ opLabel(op) }}</option>
                </select>
                <div class="tg-rule-value">
                  <select
                    v-if="ruleFieldSpec(cond.field)?.kind === 'bool'"
                    class="select"
                    :value="cond.value === true ? 'true' : 'false'"
                    :data-testid="`tag-cond-value-${idx}`"
                    aria-label="规则值"
                    @change="cond.value = ($event.target as HTMLSelectElement).value === 'true'"
                  >
                    <option value="true">是（true）</option>
                    <option value="false">否（false）</option>
                  </select>
                  <template v-else>
                    <input
                      v-model="cond.value"
                      class="input num"
                      :type="ruleFieldSpec(cond.field)?.kind === 'int' ? 'number' : 'text'"
                      :placeholder="ruleFieldSpec(cond.field)?.kind === 'intList' ? '等级 ID，逗号分隔' : `取值 ${ruleFieldSpec(cond.field)?.min}–${ruleFieldSpec(cond.field)?.max}`"
                      :data-testid="`tag-cond-value-${idx}`"
                      :aria-label="`规则值 ${idx + 1}`"
                    />
                    <span v-if="ruleFieldSpec(cond.field)?.unit" class="hint">{{ ruleFieldSpec(cond.field)?.unit }}</span>
                  </template>
                </div>
                <button
                  type="button"
                  class="btn btn-secondary btn-sm tg-icon-btn"
                  :disabled="form.conditions.length <= 1"
                  :title="form.conditions.length <= 1 ? '至少保留 1 条条件' : '删除条件'"
                  :aria-label="`删除条件 ${idx + 1}`"
                  :data-testid="`tag-cond-remove-${idx}`"
                  @click="removeCondition(idx)"
                >
                  <Icon name="close" :size="12" />
                </button>
              </div>
              <div v-if="ruleFieldSpec(cond.field)?.field === 'member_level_id' && memberLevels.length" class="tg-level-chips">
                <button
                  v-for="lv in memberLevels"
                  :key="lv.id"
                  type="button"
                  class="tg-level-chip"
                  :class="{ 'is-active': isLevelSelected(cond, lv.id) }"
                  :data-testid="`tag-cond-level-chip-${idx}-${lv.id}`"
                  @click="toggleLevelId(cond, lv.id)"
                >
                  {{ lv.name }}({{ lv.id }})
                </button>
              </div>
              <div v-if="conditionErrors[idx]" class="field-error" :data-testid="`tag-cond-error-${idx}`">{{ conditionErrors[idx] }}</div>
            </template>
            <div class="tg-rule-foot">
              <button type="button" class="btn btn-secondary btn-sm" :disabled="form.conditions.length >= MAX_RULE_CONDITIONS" data-testid="tag-condition-add" @click="addCondition">
                <Icon name="plus" :size="12" />添加条件
              </button>
              <span class="hint">字段仅限后端白名单；注册渠道本期不可用，同一字段不可重复</span>
            </div>
          </div>
          <div v-if="ruleError" class="field-error" style="margin-top:6px" data-testid="tag-form-rule-error">{{ ruleError }}</div>
        </div>

        <div class="tg-notice">
          <Icon name="info" :size="14" />
          <span v-if="isManual">手工标签仅可由具备 tag:assign 权限的账号人工打标与移除，不配置自动规则。</span>
          <span v-else>保存后服务端<b>即时全量重算</b>该标签成员，返回结果已包含最新人数与最近重算时间；规则变更会递增规则版本。</span>
        </div>

        <div v-if="serverError" class="alert-banner" style="margin:0" data-testid="tag-form-server-error">
          <Icon name="alert" :size="14" /><div>{{ serverError }}</div>
        </div>
      </div>

      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" :disabled="saving" data-testid="tag-form-cancel" @click="emit('close')">取消</button>
        <button type="button" class="btn btn-primary" :disabled="saving" data-testid="tag-form-submit" @click="submit">
          {{ saving ? '保存中…' : isManual ? '保存标签' : '保存并重算' }}
        </button>
      </div>
    </div>
  </div>
</template>
