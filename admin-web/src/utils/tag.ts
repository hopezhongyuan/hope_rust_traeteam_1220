import { ApiClientError } from '../api/client';
import type { TagCondition, TagLayer } from '../api/tags';
import { sanitizeMerchantMessage } from './merchantError';

export const TAG_TOTAL_LIMIT = 100;
export const USER_TAG_LIMIT = 20;
export const BATCH_USER_LIMIT = 500;
export const BATCH_TAG_LIMIT = 20;
export const MAX_RULE_CONDITIONS = 5;

export const TAG_LAYER_OPTIONS: Array<{ value: TagLayer; label: string }> = [
  { value: 'trade', label: '交易' },
  { value: 'behavior', label: '行为' },
  { value: 'source', label: '来源' },
  { value: 'manual', label: '手工' },
];

export const TAG_STATUS_OPTIONS = [
  { value: 'enabled', label: '启用' },
  { value: 'disabled', label: '停用' },
  { value: 'merged', label: '已合并' },
] as const;

export type RuleValueKind = 'int' | 'bool' | 'intList';

export interface TagRuleFieldSpec {
  field: string;
  layer: TagLayer;
  label: string;
  ops: string[];
  kind: RuleValueKind;
  min?: number;
  max?: number;
  unit?: string;
}

export const TAG_RULE_FIELD_SPECS: TagRuleFieldSpec[] = [
  { field: 'total_paid_amount', layer: 'trade', label: '累计实付金额', ops: ['gte', 'lt'], kind: 'int', min: 0, max: 1_000_000_000, unit: '元' },
  { field: 'paid_order_count', layer: 'trade', label: '已支付订单数', ops: ['gte', 'eq', 'lt'], kind: 'int', min: 0, max: 1_000_000_000, unit: '单' },
  { field: 'last_paid_at', layer: 'trade', label: '最近下单时间', ops: ['within_days', 'before_days'], kind: 'int', min: 1, max: 365, unit: '天' },
  { field: 'member_level_id', layer: 'trade', label: '会员等级', ops: ['in'], kind: 'intList' },
  { field: 'cart_item_count', layer: 'behavior', label: '加购商品数', ops: ['gte'], kind: 'int', min: 1, max: 99, unit: '件' },
  { field: 'unused_coupon_count', layer: 'behavior', label: '未使用券张数', ops: ['gte'], kind: 'int', min: 1, max: 99, unit: '张' },
  { field: 'pending_pay_order_count', layer: 'behavior', label: '未支付订单数', ops: ['gte'], kind: 'int', min: 1, max: 99, unit: '单' },
  { field: 'approved_topic_count', layer: 'behavior', label: '已发布主题数', ops: ['gte'], kind: 'int', min: 1, max: 99, unit: '个' },
  { field: 'exchange_order_count', layer: 'behavior', label: '积分兑换成功单数', ops: ['gte'], kind: 'int', min: 1, max: 99, unit: '单' },
  { field: 'has_distributor_relation', layer: 'source', label: '分销绑定', ops: ['eq'], kind: 'bool' },
  { field: 'registered_days', layer: 'source', label: '注册天数', ops: ['gte', 'lt'], kind: 'int', min: 1, max: 3650, unit: '天' },
];

export const TAG_OP_LABELS: Record<string, string> = {
  gte: '≥',
  eq: '=',
  lt: '<',
  within_days: '近 N 天内',
  before_days: '超过 N 天未下单',
  in: '属于',
};

export function ruleFieldsForLayer(layer: string): TagRuleFieldSpec[] {
  return TAG_RULE_FIELD_SPECS.filter((f) => f.layer === layer);
}

export function ruleFieldSpec(field: string): TagRuleFieldSpec | undefined {
  return TAG_RULE_FIELD_SPECS.find((f) => f.field === field);
}

export function tagLayerLabel(layer: string): string {
  return TAG_LAYER_OPTIONS.find((o) => o.value === layer)?.label || layer;
}

export function tagLayerClass(layer: string): string {
  if (layer === 'trade') return 'tg-layer-trade';
  if (layer === 'behavior') return 'tg-layer-behavior';
  if (layer === 'source') return 'tg-layer-source';
  if (layer === 'manual') return 'tg-layer-manual';
  return 'tg-layer-manual';
}

export function tagStatusLabel(status: string): string {
  if (status === 'enabled') return '启用';
  if (status === 'disabled') return '停用';
  if (status === 'merged') return '已合并';
  return status || '—';
}

export function tagStatusChipClass(status: string): string {
  if (status === 'enabled') return 'chip chip-green';
  if (status === 'disabled') return 'chip chip-gray';
  return 'chip chip-gray';
}

export function tagMemberSourceLabel(source: string): string {
  if (source === 'auto') return '自动';
  if (source === 'manual') return '手动';
  if (source === 'merge') return '合并';
  return source || '—';
}

export function tagMemberSourceClass(source: string): string {
  if (source === 'manual') return 'chip chip-blue';
  if (source === 'merge') return 'chip chip-green';
  return 'chip chip-gray';
}

export function defaultValueTextForField(spec: TagRuleFieldSpec): string | boolean {
  if (spec.kind === 'bool') return true;
  if (spec.kind === 'intList') return '';
  return String(spec.min ?? 1);
}

export function buildConditionFromField(field: string): { field: string; op: string; value: string | boolean } {
  const spec = ruleFieldSpec(field) || TAG_RULE_FIELD_SPECS[0];
  return { field: spec.field, op: spec.ops[0], value: defaultValueTextForField(spec) };
}

export function parsePositiveIds(raw: string): number[] {
  return Array.from(
    new Set(
      raw
        .split(/[,，\s]+/)
        .map((s) => s.trim())
        .filter(Boolean)
        .map((s) => Number(s))
        .filter((n) => Number.isSafeInteger(n) && n > 0),
    ),
  );
}

export function parseLevelIds(raw: string): number[] {
  return parsePositiveIds(raw);
}

export interface EditableCondition {
  field: string;
  op: string;
  value: string | boolean;
}

export function conditionsFromRule(rule: unknown, layer: string): EditableCondition[] {
  const rawConditions: TagCondition[] = Array.isArray(rule)
    ? rule
    : rule && typeof rule === 'object' && Array.isArray((rule as { conditions?: TagCondition[] }).conditions)
      ? (rule as { conditions: TagCondition[] }).conditions
      : [];
  const mapped = rawConditions.map((c) => {
    const spec = ruleFieldSpec(c.field);
    if (spec?.kind === 'bool') return { field: c.field, op: c.op, value: Boolean(c.value) };
    if (spec?.kind === 'intList') {
      const list = Array.isArray(c.value) ? c.value.map(Number).filter((n) => n > 0) : [];
      return { field: c.field, op: c.op, value: list.join(',') };
    }
    return { field: c.field, op: c.op, value: c.value === undefined || c.value === null ? '' : String(c.value) };
  });
  if (layer !== 'manual' && mapped.length === 0) {
    const first = ruleFieldsForLayer(layer)[0];
    return [buildConditionFromField(first.field)];
  }
  return mapped;
}

export function buildRulePayload(conditions: EditableCondition[]): { match: 'all'; conditions: TagCondition[] } {
  return {
    match: 'all',
    conditions: conditions.map((c) => {
      const spec = ruleFieldSpec(c.field);
      let value: unknown = c.value;
      if (spec?.kind === 'bool') value = Boolean(c.value);
      else if (spec?.kind === 'intList') value = parseLevelIds(String(c.value));
      else value = Number(String(c.value).trim());
      return { field: c.field, op: c.op, value };
    }),
  };
}

export interface TagDraftInput {
  name: string;
  layer: string;
  description: string;
  conditions: EditableCondition[];
}

export interface TagDraftErrors {
  nameError: string;
  descriptionError: string;
  ruleError: string;
  conditionErrors: Record<number, string>;
  valid: boolean;
}

export function validateTagDraft(input: TagDraftInput): TagDraftErrors {
  const nameTrim = input.name.trim();
  const nameLen = Array.from(nameTrim).length;
  const nameError = nameLen < 1 || nameLen > 16 ? '标签名称须为 1–16 字（去首尾空格后）' : '';
  const descriptionError = Array.from(input.description.trim()).length > 200 ? '描述不能超过 200 字' : '';
  let ruleError = '';
  const conditionErrors: Record<number, string> = {};

  if (input.layer !== 'manual') {
    const conds = input.conditions;
    if (conds.length < 1 || conds.length > MAX_RULE_CONDITIONS) {
      ruleError = `规则条件须为 1–${MAX_RULE_CONDITIONS} 条（当前 ${conds.length} 条）`;
    }
    const seen = new Set<string>();
    conds.forEach((c, idx) => {
      const spec = ruleFieldSpec(c.field);
      if (!spec || spec.layer !== input.layer) {
        conditionErrors[idx] = '当前标签类型不支持该规则字段';
        return;
      }
      if (seen.has(c.field)) {
        conditionErrors[idx] = `字段「${spec.label}」重复，同一字段只能配置一次`;
      }
      seen.add(c.field);
      if (!spec.ops.includes(c.op)) {
        conditionErrors[idx] = '运算符不受支持';
        return;
      }
      if (conditionErrors[idx]) return;
      if (spec.kind === 'int') {
        const raw = String(c.value).trim();
        if (!/^-?\d+$/.test(raw)) {
          conditionErrors[idx] = '请输入整数';
          return;
        }
        const n = Number(raw);
        if (n < (spec.min ?? 0) || n > (spec.max ?? 1_000_000_000)) {
          conditionErrors[idx] = `取值范围须为 ${spec.min}–${spec.max}${spec.unit || ''}`;
        }
      } else if (spec.kind === 'intList') {
        const rawParts = String(c.value).split(/[,，\s]+/).map((s) => s.trim()).filter(Boolean);
        const ids = parseLevelIds(String(c.value));
        if (ids.length < 1 || ids.length > 50 || ids.length !== rawParts.length || rawParts.some((p) => !/^\d+$/.test(p))) {
          conditionErrors[idx] = '会员等级须选择或填写 1–50 个正整数 ID';
        }
      }
    });
    if (!ruleError && Object.keys(conditionErrors).length > 0) {
      ruleError = '请修正规则条件中的无效项后再保存';
    }
  }

  return {
    nameError,
    descriptionError,
    ruleError,
    conditionErrors,
    valid: !nameError && !descriptionError && !ruleError,
  };
}

export function validateBatchTagInput(
  rawUserIds: number[],
  rawTagIds: number[],
): { userIds: number[]; tagIds: number[]; error: string } {
  const userIds = Array.from(new Set(rawUserIds.filter((n) => Number.isSafeInteger(n) && n > 0)));
  const tagIds = Array.from(new Set(rawTagIds.filter((n) => Number.isSafeInteger(n) && n > 0)));
  let error = '';
  if (userIds.length < 1) error = '请至少选择 1 位用户后再批量打标';
  else if (userIds.length > BATCH_USER_LIMIT) error = `批量打标用户数超限：最多 ${BATCH_USER_LIMIT} 位（当前 ${userIds.length} 位），请减少后重试`;
  else if (tagIds.length < 1) error = '请至少选择 1 个启用的手工标签';
  else if (tagIds.length > BATCH_TAG_LIMIT) error = `批量打标标签数超限：最多 ${BATCH_TAG_LIMIT} 个（当前已选 ${tagIds.length} 个），请减少后重试`;
  return { userIds, tagIds, error };
}

export function formatTagError(err: unknown, fallback = '操作失败，请稍后重试'): string {
  if (err instanceof ApiClientError) {
    if (err.status === 403) {
      return '当前角色没有标签管理权限，请联系管理员。';
    }
    return sanitizeMerchantMessage(err.message, fallback);
  }
  return err instanceof Error ? sanitizeMerchantMessage(err.message, fallback) : fallback;
}

export function couponReferencesFromError(err: unknown): Array<{ template_id: number; template_name: string }> {
  if (err instanceof ApiClientError && err.code === 'TAG_IN_USE' && Array.isArray(err.details?.references)) {
    const refs = err.details.references as unknown as Array<{ template_id?: number; template_name?: string }>;
    return refs.map((r, i) => ({
      template_id: Number(r.template_id) || i,
      template_name: String(r.template_name || `模板 #${r.template_id ?? i}`),
    }));
  }
  return [];
}
