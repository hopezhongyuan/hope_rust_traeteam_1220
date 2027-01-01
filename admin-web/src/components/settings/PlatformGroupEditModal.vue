<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import {
  getPlatformSettings,
  updatePlatformGroup,
  type PlatformFieldView,
  type PlatformGroupCode,
  type PlatformSelfCheckReport,
  type PlatformSettingsResponse,
} from '../../api/platform';
import { ApiClientError } from '../../api/client';
import {
  buildGroupSubmitValues,
  canonicalPlatformFieldKey,
  certExpiryBadge,
  extractServerFieldErrors,
  fieldSpecOf,
  formatDateTimeZh,
  isHighRiskField,
  PLATFORM_FIELD_SPECS,
  selfCheckItemBadge,
  selfCheckOverallLabel,
  serverFormErrorMessage,
  sourceChipClass,
  sourceText,
  validateFieldInput,
  validateFileSelection,
  validateGroupInputs,
  type FieldValidationResult,
} from '../../utils/platform';

const props = defineProps<{
  open: boolean;
  group: PlatformGroupCode;
  settings: PlatformSettingsResponse | null;
  isSuper: boolean;
}>();

const emit = defineEmits<{
  close: [];
  applied: [payload: { settings: PlatformSettingsResponse; message: string }];
  reconciled: [payload: { settings: PlatformSettingsResponse; message: string }];
}>();

interface BannerState {
  kind: 'blue' | 'green' | 'red' | 'amber' | 'gray';
  title: string;
  detail?: string;
  state: 'idle' | 'local_invalid' | 'saving' | 'saved' | 'rolled_back' | 'unknown';
  code?: string;
}

const formValues = reactive<Record<string, string>>({});
const fieldErrors = reactive<Record<string, string>>({});
const fileMeta = reactive<Record<string, { name: string; bytes: number; info?: FieldValidationResult['info'] }>>({});
const banner = ref<BannerState | null>(null);
const pendingValues = ref<Record<string, string> | null>(null);
const lastReport = ref<PlatformSelfCheckReport | null>(null);
const lastUpdatedFields = ref<string[]>([]);
const reconciling = ref(false);
const saveState = ref<'idle' | 'saving' | 'saved' | 'rolled_back' | 'unknown'>('idle');

const isSaving = computed(() => saveState.value === 'saving');
const canEdit = computed(() => props.isSuper && !isSaving.value);

const groupMeta = computed(() => PLATFORM_FIELD_SPECS.filter((spec) => spec.group === props.group));
const groupTitle = computed(() => {
  if (props.group === 'miniprogram') return '微信小程序';
  if (props.group === 'pay') return '微信支付';
  return '分享链接';
});

const highRiskList = computed(() => {
  const values = pendingValues.value || {};
  return Object.keys(values).filter((key) => isHighRiskField(key));
});

const highRiskLabels = computed(() => highRiskList.value.map(fieldLabel));

function fieldLabel(key: string): string {
  return fieldSpecOf(key)?.label || '其他字段';
}

function resetModal(): void {
  for (const key of Object.keys(formValues)) delete formValues[key];
  for (const key of Object.keys(fieldErrors)) delete fieldErrors[key];
  for (const key of Object.keys(fileMeta)) delete fileMeta[key];
  banner.value = null;
  pendingValues.value = null;
  lastReport.value = null;
  lastUpdatedFields.value = [];
  saveState.value = 'idle';
  reconciling.value = false;
}

watch(
  () => [props.open, props.group] as const,
  ([open]) => {
    if (open) resetModal();
  },
);

function currentField(key: string): PlatformFieldView | undefined {
  for (const g of props.settings?.groups || []) {
    const found = g.fields.find((f) => canonicalPlatformFieldKey(f.field) === key);
    if (found) return found;
  }
  return undefined;
}

function onInput(key: string): void {
  if (fieldErrors[key]) delete fieldErrors[key];
}

function runLocalValidation(values: Record<string, string>): boolean {
  const nextErrors = validateGroupInputs(groupMeta.value, values);
  for (const key of Object.keys(fieldErrors)) delete fieldErrors[key];
  Object.assign(fieldErrors, nextErrors);
  return Object.keys(nextErrors).length === 0;
}

async function onSubmitClick(): Promise<void> {
  if (!props.isSuper) {
    banner.value = { kind: 'red', title: '无写权限：写操作仅超级管理员可执行', state: 'rolled_back', code: 'SUPER_ADMIN_ONLY' };
    return;
  }
  if (isSaving.value) return;
  const values = buildGroupSubmitValues(formValues);
  if (!runLocalValidation(values)) {
    banner.value = {
      kind: 'red',
      title: '本地格式校验未通过，未发送保存请求',
      detail: '请修正标红字段；本次尚未提交，已保存的配置保持不变。',
      state: 'local_invalid',
      code: 'LOCAL_VALIDATION_FAILED',
    };
    return;
  }
  if (Object.keys(values).length === 0) {
    banner.value = {
      kind: 'amber',
      title: '本组输入均为空，留空表示保持原值',
      detail: '敏感字段与普通字段留空都不会清空现有值；如需移除库内配置请使用列表中的「移除库内配置」。',
      state: 'idle',
    };
    return;
  }
  if (Object.keys(values).some((k) => isHighRiskField(k))) {
    pendingValues.value = values;
    return;
  }
  await doSave(values);
}

async function confirmHighRiskSave(): Promise<void> {
  const values = pendingValues.value;
  if (!values || isSaving.value) return;
  pendingValues.value = null;
  await doSave(values);
}

function cancelHighRisk(): void {
  if (isSaving.value) return;
  pendingValues.value = null;
}

async function doSave(values: Record<string, string>): Promise<void> {
  saveState.value = 'saving';
  banner.value = {
    kind: 'blue',
    title: '保存中：正在保存整组配置并自检…',
    detail: `提交字段：${Object.keys(values).map(fieldLabel).join('、')}。提交期间按钮已禁用，请勿重复点击。`,
    state: 'saving',
  };
  try {
    const res = await updatePlatformGroup(props.group, values);
    saveState.value = 'saved';
    lastReport.value = res.self_check;
    lastUpdatedFields.value = res.updated_fields;
    for (const key of Object.keys(formValues)) delete formValues[key];
    for (const key of Object.keys(fileMeta)) delete fileMeta[key];
    banner.value = {
      kind: res.self_check.overall === 'fail' ? 'amber' : 'green',
      title: `保存成功并已生效 · 自检：${selfCheckOverallLabel(res.self_check.overall)}`,
      detail: `更新字段：${res.updated_fields.map(fieldLabel).join('、')}。已切换为后台保存的配置，无需重启。${res.self_check.overall === 'fail' ? '本次保存已生效；自动自检结果仅作参考，不会回滚已保存的配置。' : ''}`,
      state: 'saved',
    };
    emit('applied', {
      settings: res.settings,
      message: `已保存 ${res.updated_fields.length} 个字段并热生效，本地自检：${selfCheckOverallLabel(res.self_check.overall)}`,
    });
  } catch (err) {
    const apiErr = err instanceof ApiClientError ? err : null;
    const code = apiErr?.code || 'UNKNOWN_ERROR';
    const status = apiErr?.status ?? 0;
    const fieldErrorsFromServer = extractServerFieldErrors(apiErr || {});
    for (const [k, msg] of Object.entries(fieldErrorsFromServer)) fieldErrors[k] = msg;

    if (status === 0 || code === 'NETWORK_ERROR' || status === 502 || status === 504) {
      saveState.value = 'unknown';
      banner.value = {
        kind: 'amber',
        title: '保存结果待确认：网络中断或响应超时',
        detail: '服务端可能已提交或仍在处理中，请勿直接重复提交。请先点击「读取最新配置核对」确认版本与来源后再决定是否重试。',
        state: 'unknown',
        code,
      };
      return;
    }

    saveState.value = 'rolled_back';
    banner.value = {
      kind: 'red',
      title: '保存失败，已回滚（未产生任何部分字段写入）',
      detail: `${serverFormErrorMessage({ status, code, message: apiErr?.message })}。已重新核对服务端配置；用户已填输入已保留供修正。`,
      state: 'rolled_back',
      code,
    };
    try {
      const fresh = await getPlatformSettings();
      emit('reconciled', { settings: fresh, message: `保存被拒绝（${code}），已同步服务端保存前配置` });
    } catch {
      // 原配置仍保留在列表中，错误横幅已明确说明未生效
    }
  }
}

async function reconcileUnknown(): Promise<void> {
  if (reconciling.value || isSaving.value) return;
  reconciling.value = true;
  try {
    const fresh = await getPlatformSettings();
    saveState.value = 'idle';
    banner.value = {
      kind: 'gray',
      title: '已重新读取服务端最新配置（核对结果见下方与列表）',
      detail: '请核对本组各字段最新来源与掩码值；若与本次提交一致则无需重试，若未变更可重新点击保存。',
      state: 'idle',
    };
    emit('reconciled', { settings: fresh, message: '已读取最新平台参数配置用于结果核对' });
  } catch (err) {
    const apiErr = err instanceof ApiClientError ? err : null;
    banner.value = {
      kind: apiErr?.code === 'PLATFORM_SECRET_DECRYPT_FAILED' ? 'red' : 'amber',
      title: apiErr?.code === 'PLATFORM_SECRET_DECRYPT_FAILED' ? '读取失败：已保存的加密配置无法解密' : '核对读取失败，请稍后重试',
      detail: apiErr?.code === 'PLATFORM_SECRET_DECRYPT_FAILED' ? '配置无法解密期间不展示任何字段值。' : '仍无法确认上次提交结果，请确认网络恢复后再次读取核对。',
      state: saveState.value === 'unknown' ? 'unknown' : 'idle',
      code: apiErr?.code,
    };
  } finally {
    reconciling.value = false;
  }
}

async function onFileChange(key: string, event: Event): Promise<void> {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file) return;
  try {
    const preError = validateFileSelection(key, file.name, file.size);
    if (preError) {
      fieldErrors[key] = preError;
      delete fileMeta[key];
      return;
    }
    const text = await file.text();
    formValues[key] = text;
    const res = validateFieldInput(key, text);
    delete fileMeta[key];
    if (!res.valid) {
      fieldErrors[key] = res.error;
      return;
    }
    if (fieldErrors[key]) delete fieldErrors[key];
    fileMeta[key] = { name: file.name, bytes: file.size, info: res.info };
  } catch {
    fieldErrors[key] = '文件读取失败或编码非 UTF-8 文本，请重新选择 PEM 文件';
  } finally {
    input.value = '';
  }
}

function clearPickedFile(key: string): void {
  delete formValues[key];
  delete fileMeta[key];
  if (fieldErrors[key]) delete fieldErrors[key];
}

function placeholderFor(key: string): string {
  const f = currentField(key);
  if (!f || !f.configured) return '未配置 · 请输入新值';
  if (f.sensitive) return `当前已配置（${sourceText(f.source)}），留空保持原值`;
  return `当前掩码：${f.masked || '已配置'}（输入完整新值替换，留空保持）`;
}

function closeModal(): void {
  if (isSaving.value) return;
  for (const key of Object.keys(formValues)) delete formValues[key];
  emit('close');
}

function expiryText(info?: FieldValidationResult['info']): string {
  if (!info || !info.expiryStatus) return '';
  if (info.expiryStatus === 'warn_30d') return `30 天预警：剩余 ${info.daysRemaining ?? '—'} 天（≤30 天，可保存生效，建议尽快更换）`;
  if (info.expiryStatus === 'warn_7d') return `7 天预警：剩余 ${info.daysRemaining ?? '—'} 天（≤7 天，可保存生效，请立即更换）`;
  if (info.expiryStatus === 'expired') return '证书已过期：禁止保存';
  if (info.expiryStatus === 'no_expiry') return '公钥 PEM：无有效期限制';
  return `证书有效期正常：剩余 ${info.daysRemaining ?? '—'} 天`;
}

function badgeForCertMeta(field?: PlatformFieldView): string {
  return certExpiryBadge(field?.metadata).chipClass;
}
</script>

<template>
  <div v-if="open" class="modal-mask" data-testid="platform-edit-modal" :data-group="group" @click.self="closeModal">
    <div v-focus-trap="() => { if (!isSaving) closeModal(); }" class="dialog plt-dialog" role="dialog" aria-modal="true" :aria-label="`编辑${groupTitle}参数`">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">编辑整组：{{ groupTitle }}</div>
          <div class="dialog-sub">留空保持原值；敏感字段与私钥不回填、不回显。校验通过后整组一起保存并立即生效。</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" :disabled="isSaving" data-testid="platform-edit-close" @click="closeModal">
          <Icon name="close" :size="12" />
        </button>
      </div>

      <div class="dialog-body">
        <div class="plt-steps">
          <span class="plt-step" :class="{ 'is-active': saveState === 'saving', 'is-ok': saveState === 'saved' }">1 本地校验</span>
          <span class="plt-step-arrow">→</span>
          <span class="plt-step" :class="{ 'is-active': saveState === 'saving' }">2 按组保存</span>
          <span class="plt-step-arrow">→</span>
          <span class="plt-step" :class="{ 'is-active': saveState === 'saving', 'is-ok': saveState === 'saved', 'is-fail': saveState === 'rolled_back' }">3 本地自检</span>
          <span class="plt-step-arrow">→</span>
          <span class="plt-step" :class="{ 'is-ok': saveState === 'saved', 'is-fail': saveState === 'rolled_back' }">4 生效 / 未写入</span>
          <span class="chip chip-blue" style="margin-left:auto">仅超级管理员可保存</span>
        </div>

        <div
          v-if="banner"
          class="plt-banner"
          :class="`plt-banner-${banner.kind}`"
          :data-state="banner.state"
          data-testid="platform-save-banner"
          role="status"
        >
          <div class="plt-banner-title">
            <Icon :name="banner.kind === 'green' ? 'check' : banner.kind === 'blue' ? 'clock' : 'alert'" :size="14" />
            <strong>{{ banner.title }}</strong>
          </div>
          <div v-if="banner.detail" class="plt-banner-detail">{{ banner.detail }}</div>
          <details v-if="banner.code && isSuper" class="plt-banner-detail" data-testid="platform-error-code">
            <summary>技术详情</summary>
            <div class="mono">{{ banner.code }}</div>
          </details>
          <div v-if="banner.state === 'unknown'" class="plt-banner-actions">
            <button type="button" class="btn btn-sm btn-secondary" :disabled="reconciling" data-testid="platform-reconcile-btn" @click="reconcileUnknown">
              {{ reconciling ? '正在读取…' : '读取最新配置核对' }}
            </button>
          </div>
        </div>

        <!-- 二次确认：高危变更 -->
        <div v-if="pendingValues" class="plt-high-risk" data-testid="platform-high-risk-confirm" role="alertdialog" aria-label="高危变更二次确认">
          <div class="plt-high-risk-title">
            <Icon name="shield" :size="15" />高危变更二次确认
          </div>
          <p class="plt-p">本次将替换 <b>{{ highRiskList.length }}</b> 个敏感凭据 / 证书字段：<span>{{ highRiskLabels.join('、') }}</span>。</p>
          <ul class="plt-risk-list">
            <li>保存成功后立即生效并覆盖原配置，不保留历史版本；</li>
            <li>若任一字段未通过校验，整组不保存，原配置继续生效；</li>
            <li>操作日志仅记录变更字段名与来源变化，绝不记录字段值。</li>
          </ul>
          <div class="plt-high-risk-actions">
            <button type="button" class="btn btn-secondary btn-sm" :disabled="isSaving" data-testid="platform-high-risk-cancel" @click="cancelHighRisk">返回修改</button>
            <button type="button" class="btn btn-primary btn-sm" :disabled="isSaving" data-testid="platform-high-risk-confirm-btn" @click="confirmHighRiskSave">
              确认提交高危变更并自检
            </button>
          </div>
        </div>

        <form class="plt-form" @submit.prevent="onSubmitClick">
          <div
            v-for="spec in groupMeta"
            :key="spec.key"
            class="plt-field-block"
            :data-field="spec.key"
          >
            <div class="plt-field-label-row">
              <label :for="`plt-input-${spec.key}`" class="plt-field-label">{{ spec.label }}</label>
              <span v-if="currentField(spec.key)" class="chip" :class="sourceChipClass(currentField(spec.key)?.source)">
                当前：{{ sourceText(currentField(spec.key)?.source) }}
              </span>
              <span v-if="isHighRiskField(spec.key)" class="chip chip-gray">高危</span>
            </div>
            <div v-if="isSuper" class="plt-field-key mono">{{ spec.dotKey }} · {{ spec.key }} · env {{ spec.envName }}</div>

            <div v-if="currentField(spec.key)" class="plt-current-line">
              <span>当前生效值（掩码）：</span>
              <b class="mono" :data-testid="`platform-current-masked-${spec.key}`">
                {{ spec.inputKind === 'private_key' ? (currentField(spec.key)?.configured ? '已上传 · 不回显 PEM' : '未配置') : (currentField(spec.key)?.masked || '未配置') }}
              </b>
              <span v-if="spec.inputKind === 'cert'" class="chip" :class="badgeForCertMeta(currentField(spec.key))" style="margin-left:6px">
                {{ certExpiryBadge(currentField(spec.key)?.metadata).label }}
              </span>
            </div>

            <!-- 私钥：仅文件选择与替换，不提供任何查看 / 复制 / 下载入口 -->
            <template v-if="spec.inputKind === 'private_key'">
              <div class="plt-upload-box" :class="{ 'is-error': fieldErrors[spec.key] }">
                <input
                  :id="`plt-input-${spec.key}`"
                  type="file"
                  accept=".pem,.key"
                  class="platform-file-input"
                  :disabled="!canEdit || isSaving"
                  :data-testid="`platform-file-${spec.key}`"
                  @change="onFileChange(spec.key, $event)"
                />
                <div class="plt-upload-meta">仅 .pem / .key，UTF-8，≤8KB；读取后随本组配置一并保存。</div>
                <div v-if="fileMeta[spec.key]" class="plt-pem-summary" :data-testid="`platform-file-info-${spec.key}`">
                  <span class="chip chip-green">已读取文本</span>
                  <span>{{ fileMeta[spec.key].name }}（{{ fileMeta[spec.key].bytes }} 字节）</span>
                  <span v-if="fileMeta[spec.key]?.info?.rsaBits" class="chip chip-blue" :data-testid="`platform-rsa-bits-${spec.key}`">RSA {{ fileMeta[spec.key]?.info?.rsaBits }} 位</span>
                  <button type="button" class="btn-link danger" :disabled="isSaving" @click="clearPickedFile(spec.key)">移除本次选择</button>
                </div>
                <div class="plt-field-hint">私钥不可查看、不可复制、不可下载、不可导出；替换后旧私钥不保留。</div>
              </div>
            </template>

            <!-- 平台证书 / 公钥：文件选择 + 解析元数据预览 -->
            <template v-else-if="spec.inputKind === 'cert'">
              <div class="plt-upload-box" :class="{ 'is-error': fieldErrors[spec.key] }">
                <input
                  :id="`plt-input-${spec.key}`"
                  type="file"
                  accept=".pem,.cer"
                  class="platform-file-input"
                  :disabled="!canEdit || isSaving"
                  :data-testid="`platform-file-${spec.key}`"
                  @change="onFileChange(spec.key, $event)"
                />
                <div class="plt-upload-meta">仅 .pem / .cer，UTF-8，≤16KB；支持 X.509 证书或 RSA 公钥 PEM，本地读取后随本组提交。</div>
                <div v-if="fileMeta[spec.key]" class="plt-pem-summary" :data-testid="`platform-file-info-${spec.key}`">
                  <span class="chip chip-green">本地解析通过</span>
                  <span>{{ fileMeta[spec.key].name }}（{{ fileMeta[spec.key].bytes }} 字节）</span>
                  <span v-if="fileMeta[spec.key]?.info?.rsaBits" class="chip chip-blue" :data-testid="`platform-rsa-bits-${spec.key}`">RSA {{ fileMeta[spec.key]?.info?.rsaBits }} 位</span>
                  <div v-if="fileMeta[spec.key]?.info?.serialNo" class="plt-kv-line">序列号：<span class="mono" data-testid="platform-cert-serial">{{ fileMeta[spec.key]?.info?.serialNo }}</span></div>
                  <div v-if="fileMeta[spec.key]?.info?.notAfter" class="plt-kv-line">
                    有效期：{{ formatDateTimeZh(fileMeta[spec.key]?.info?.notBefore) }} 至 {{ formatDateTimeZh(fileMeta[spec.key]?.info?.notAfter) }}
                  </div>
                  <div v-if="expiryText(fileMeta[spec.key]?.info)" class="chip" :class="fileMeta[spec.key]?.info?.expiryStatus === 'warn_7d' ? 'chip-red' : fileMeta[spec.key]?.info?.expiryStatus === 'warn_30d' ? 'chip-amber' : 'chip-green'" data-testid="platform-cert-expiry-badge">
                    {{ expiryText(fileMeta[spec.key]?.info) }}
                  </div>
                  <button type="button" class="btn-link danger" :disabled="isSaving" @click="clearPickedFile(spec.key)">移除本次选择</button>
                </div>
                <div class="plt-field-hint">仅展示解析结果，不回显原文、不提供下载；过期证书无法保存。</div>
              </div>
            </template>

            <template v-else>
              <input
                :id="`plt-input-${spec.key}`"
                v-model="formValues[spec.key]"
                :type="spec.inputKind === 'password' ? 'password' : 'text'"
                class="input"
                :class="{ 'is-error': fieldErrors[spec.key] }"
                :placeholder="placeholderFor(spec.key)"
                :autocomplete="spec.inputKind === 'password' ? 'new-password' : 'off'"
                :disabled="!canEdit || isSaving"
                :aria-invalid="fieldErrors[spec.key] ? 'true' : 'false'"
                :data-testid="`platform-input-${spec.key}`"
                @input="onInput(spec.key)"
                @blur="() => { if (formValues[spec.key]) { const r = validateFieldInput(spec.key, formValues[spec.key]); if (!r.valid) fieldErrors[spec.key] = r.error; } }"
              />
            </template>

            <div class="plt-field-hint">{{ spec.ruleText }}</div>
            <div v-if="fieldErrors[spec.key]" class="plt-field-error" :data-testid="`platform-error-${spec.key}`" role="alert">
              {{ fieldErrors[spec.key] }}
            </div>
          </div>
        </form>

        <div v-if="lastReport" class="plt-modal-check" data-testid="platform-modal-self-check">
          <div class="plt-modal-check-head">
            <b>本次保存后本地自检结果</b>
            <span class="chip" :class="lastReport.overall === 'fail' ? 'chip-red' : lastReport.overall === 'warn' ? 'chip-amber' : 'chip-green'">
              {{ selfCheckOverallLabel(lastReport.overall) }}
            </span>
            <span class="plt-muted">{{ formatDateTimeZh(lastReport.checked_at) }}</span>
          </div>
          <div class="plt-check-mini-list">
            <div v-for="item in lastReport.items" :key="item.code" class="plt-check-mini-item" :data-status="item.status">
              <span class="chip" :class="selfCheckItemBadge(item.status).chipClass">{{ selfCheckItemBadge(item.status).text }}</span>
              <span>{{ item.name }}：{{ item.message }}</span>
            </div>
          </div>
          <div class="plt-unverified-block">
            <div v-for="u in lastReport.unverified" :key="u.code" class="plt-check-mini-item" data-status="unverified">
              <span class="chip chip-gray">未验证</span>
              <span>{{ u.name }}：{{ u.message }}</span>
            </div>
          </div>
          <div class="plt-field-hint">更新字段：{{ lastUpdatedFields.join('、') }}。自动自检结果仅作参考，不会回滚已保存的配置。</div>
        </div>
      </div>

      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" :disabled="isSaving" data-testid="platform-edit-cancel" @click="closeModal">
          {{ saveState === 'saved' ? '完成' : '取消' }}
        </button>
        <button
          type="button"
          class="btn btn-primary"
          :disabled="!isSuper || isSaving || Boolean(pendingValues)"
          data-testid="platform-save-submit"
          @click="onSubmitClick"
        >
          {{ isSaving ? '保存中…' : saveState === 'saved' ? '再次保存并自检' : '保存并自检' }}
        </button>
      </div>
    </div>
  </div>
</template>
