<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import AssetPickerDialog from '../components/assets/AssetPickerDialog.vue';
import type { PickerSelected } from '../api/types';
import {
  decorationApi,
  type TermsAdminResponse,
  type TermsVersionView,
} from '../api/decoration';
import { navigate } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatFullTime } from '../utils/format';
import { vFocusTrap } from '../utils/dialogFocus';
import {
  describeDecorationError,
  nextTermsVersionLabel,
  plainTextFromHtml,
  sanitizeRichHtml,
} from '../utils/decoration';

const activeDoc = ref<'agreement' | 'privacy'>('agreement');
const termsData = ref<TermsAdminResponse | null>(null);
const loading = ref(true);
const loadError = ref('');
const loadErrorCode = ref('');
const selectedVersionId = ref<number | null>(null);

const editorTitle = ref('');
const editorContent = ref('');
const editorDirtyLocal = ref(false);

const publishModalOpen = ref(false);
const publishing = ref(false);
const publishModalError = ref('');
const publishModalErrorCode = ref('');
const publishLocalWarn = ref('');
const publishSuccess = ref('');
const affectedUsers = ref<number | null>(null);

const agreementConsentCount = ref<number | null>(null);
const privacyConsentCount = ref<number | null>(null);
const assetPickerOpen = ref(false);
const richEditorRef = ref<HTMLTextAreaElement | null>(null);

const canManage = computed(() => session.hasPermission('shop:manage'));

const docVersions = computed<TermsVersionView[]>(() => {
  const all = (termsData.value?.items || []).filter((v) => v.doc_type === activeDoc.value);
  return [...all].sort((a, b) => Number(String(b.version_no).replace(/^[vV]/, '')) - Number(String(a.version_no).replace(/^[vV]/, '')));
});

const currentDoc = computed<TermsVersionView | null>(() => termsData.value?.current[activeDoc.value] || null);

function currentDocOf(doc: 'agreement' | 'privacy'): TermsVersionView | null {
  return termsData.value?.current[doc] || null;
}

function navigateConsents(): void {
  navigate('/admin/decoration/consents');
}

const viewingVersion = computed<TermsVersionView | null>(() => {
  if (selectedVersionId.value !== null) {
    const found = docVersions.value.find((v) => v.id === selectedVersionId.value);
    if (found) return found;
  }
  return currentDoc.value;
});

const nextVersionLabel = computed(() => nextTermsVersionLabel(termsData.value?.items || [], activeDoc.value));

const charCount = computed(() => plainTextFromHtml(editorContent.value).length);

function localDraftKey(doc: string): string {
  return `hope.dec06.terms.draft.${doc}`;
}

function saveLocalDraft(): void {
  try {
    window.localStorage.setItem(localDraftKey(activeDoc.value), JSON.stringify({ title: editorTitle.value, content: editorContent.value }));
    editorDirtyLocal.value = true;
  } catch { /* ignore */ }
}

function switchDoc(doc: 'agreement' | 'privacy'): void {
  if (doc === activeDoc.value) return;
  // 暂存当前未发布本地草稿
  saveLocalDraft();
  activeDoc.value = doc;
  selectedVersionId.value = null;
  publishSuccess.value = '';
  loadEditorForDoc(doc);
}

function loadEditorForDoc(doc: 'agreement' | 'privacy'): void {
  let restored = false;
  try {
    const raw = window.localStorage.getItem(localDraftKey(doc));
    if (raw) {
      const p = JSON.parse(raw) as { title?: string; content?: string };
      if (typeof p.content === 'string' && (p.content !== currentDoc.value?.content || (p.title || '') !== (currentDoc.value?.title || ''))) {
        editorTitle.value = p.title || (doc === 'privacy' ? '隐私政策' : '用户协议');
        editorContent.value = p.content;
        editorDirtyLocal.value = true;
        restored = true;
      }
    }
  } catch { /* ignore */ }
  if (!restored) {
    editorTitle.value = currentDoc.value?.title || (doc === 'privacy' ? '隐私政策' : '用户协议');
    editorContent.value = currentDoc.value?.content || `<h3>第一章 总则</h3><p>请在此输入${doc === 'privacy' ? '隐私政策' : '用户协议'}正文，富文本支持标题、段落、加粗、列表与图片。</p>`;
    editorDirtyLocal.value = false;
  }
}

function clearLocalDraft(doc: string): void {
  try { window.localStorage.removeItem(localDraftKey(doc)); } catch { /* ignore */ }
  editorDirtyLocal.value = false;
}

async function loadAll(): Promise<void> {
  loading.value = true;
  loadError.value = '';
  loadErrorCode.value = '';
  try {
    termsData.value = await decorationApi.listTerms();
    selectedVersionId.value = currentDoc.value?.id ?? null;
    loadEditorForDoc(activeDoc.value);
    void refreshConsentCounts();
  } catch (err) {
    const info = describeDecorationError(err, '条款加载失败');
    loadError.value = info.banner;
    loadErrorCode.value = info.codeText;
  } finally {
    loading.value = false;
  }
}

async function refreshConsentCounts(): Promise<void> {
  const curA = termsData.value?.current.agreement;
  const curP = termsData.value?.current.privacy;
  agreementConsentCount.value = curA
    ? (await decorationApi.listConsents({ version_id: curA.id, page: 1, page_size: 1 }).then((r) => r.total).catch(() => null))
    : null;
  privacyConsentCount.value = curP
    ? (await decorationApi.listConsents({ version_id: curP.id, page: 1, page_size: 1 }).then((r) => r.total).catch(() => null))
    : null;
}

function selectVersion(v: TermsVersionView): void {
  selectedVersionId.value = v.id;
}

function copyVersionToDraft(v: TermsVersionView): void {
  selectedVersionId.value = currentDoc.value?.id ?? null;
  editorTitle.value = v.title;
  editorContent.value = v.content;
  saveLocalDraft();
  showToast(`已将 ${v.version_no} 内容载入下一版本编辑器（未修改历史版本）`);
}

function wrapTag(tag: 'strong' | 'em' | 'u' | 'h3' | 'ul'): void {
  const el = richEditorRef.value;
  const html = editorContent.value;
  const sample = tag === 'strong' ? '加粗文字' : tag === 'em' ? '强调文字' : tag === 'u' ? '下划线文字' : tag === 'h3' ? '小标题' : '<li>列表项</li>';
  const snippet = tag === 'ul' ? `<ul>${sample}</ul>` : `<${tag}>${sample}</${tag}>`;
  if (el && el.selectionEnd > el.selectionStart) {
    const s = el.selectionStart;
    const e = el.selectionEnd;
    const inner = html.slice(s, e);
    editorContent.value = html.slice(0, s) + (tag === 'ul' ? `<ul><li>${inner}</li></ul>` : `<${tag}>${inner}</${tag}>`) + html.slice(e);
  } else {
    editorContent.value = `${html}<p>${snippet}</p>`;
  }
  saveLocalDraft();
}

function onRichImagesPicked(picked: PickerSelected[]): void {
  const html = editorContent.value + picked.map((a) => `<p><img src="${a.url}" alt="${a.name}" /></p>`).join('');
  editorContent.value = html;
  assetPickerOpen.value = false;
  saveLocalDraft();
}

async function openPublishModal(): Promise<void> {
  publishModalError.value = '';
  publishModalErrorCode.value = '';
  publishLocalWarn.value = plainTextFromHtml(editorContent.value).length ? '' : '条款内容为空，无法发布；请填写正文后再发布。';
  affectedUsers.value = null;
  publishModalOpen.value = true;
  const cur = currentDoc.value;
  if (cur) {
    try {
      const res = await decorationApi.listConsents({ doc_type: activeDoc.value, version_id: cur.id, page: 1, page_size: 1 });
      affectedUsers.value = res.total;
    } catch {
      affectedUsers.value = null;
    }
  }
}

async function confirmPublish(): Promise<void> {
  if (publishing.value || !canManage.value) return;
  publishing.value = true;
  publishModalError.value = '';
  publishModalErrorCode.value = '';
  try {
    const res = await decorationApi.publishTerms({
      doc_type: activeDoc.value,
      title: editorTitle.value.trim() || undefined,
      content: editorContent.value,
    });
    const publishedDoc = activeDoc.value;
    publishModalOpen.value = false;
    clearLocalDraft(publishedDoc);
    await loadAll();
    selectedVersionId.value = res.version.id;
    editorTitle.value = res.version.title;
    editorContent.value = res.version.content;
    publishSuccess.value = `已发布「${res.version.title}」${res.version.version_no}（原为 ${res.previous_version_no || '无'}，旧版本已转历史只读）；${res.reconsent_users} 位历史同意用户需重新同意，同意记录永久保留。`;
    showToast(`已发布 ${res.version.version_no}，小程序端将提示重新同意`);
  } catch (err) {
    const info = describeDecorationError(err, '条款发布失败');
    publishModalError.value = info.banner;
    publishModalErrorCode.value = info.codeText;
  } finally {
    publishing.value = false;
  }
}

onMounted(() => { void loadAll(); });
</script>

<template>
  <section class="page" data-testid="terms-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" @click="navigateConsents()">查看同意记录</button>
        <button type="button" class="btn btn-primary" :disabled="!canManage || loading" data-testid="terms-publish-btn" @click="openPublishModal">发布新版本</button>
    </Teleport>

    <div v-if="!canManage" class="dec-alert dec-alert-warn" data-testid="terms-perm-banner"><Icon name="lock" :size="14" /><div>当前账号只有查看权限，条款发布按钮已禁用。</div></div>
    <div v-if="publishSuccess" class="dec-alert dec-alert-success" data-testid="terms-publish-success"><Icon name="check" :size="14" /><div>{{ publishSuccess }}</div></div>

    <div class="card" style="margin-bottom:16px">
      <div class="card-body" style="display:flex;gap:28px;align-items:center;flex-wrap:wrap;padding:14px 20px">
        <div>用户协议当前：<b class="num" data-testid="current-agreement-version">{{ currentDocOf('agreement')?.version_no || '未发布' }}</b> <span class="hint">当前版本已同意 {{ agreementConsentCount ?? '—' }} 人</span></div>
        <div>隐私政策当前：<b class="num" data-testid="current-privacy-version">{{ currentDocOf('privacy')?.version_no || '未发布' }}</b> <span class="hint">当前版本已同意 {{ privacyConsentCount ?? '—' }} 人</span></div>
        <span class="chip chip-blue">两份文档分别同意、分别记录</span>
      </div>
    </div>

    <div class="dec-seg" style="margin-bottom:14px">
      <button type="button" :class="{ 'is-active': activeDoc === 'agreement' }" data-testid="terms-tab-agreement" @click="switchDoc('agreement')">用户协议 {{ currentDocOf('agreement')?.version_no || '' }}</button>
      <button type="button" :class="{ 'is-active': activeDoc === 'privacy' }" data-testid="terms-tab-privacy" @click="switchDoc('privacy')">隐私政策 {{ currentDocOf('privacy')?.version_no || '' }}</button>
    </div>

    <div v-if="loading" class="card" style="padding:24px"><div class="skeleton" style="height:420px"></div></div>
    <div v-else-if="loadError" class="card empty-state" data-testid="terms-load-error">
      <div>{{ loadError }}</div>
      <button type="button" class="btn btn-primary" style="margin-top:14px" data-testid="terms-retry-load" @click="loadAll">重试</button>
    </div>

    <div v-else class="dec-terms-grid">
      <!-- 左：版本列表 -->
      <div class="card">
        <div class="card-head" style="padding:13px 15px"><div class="card-title" style="font-size:15px">版本历史</div><span class="chip chip-gray">{{ docVersions.length }} 版</span></div>
        <div class="card-body" style="padding:12px" data-testid="terms-version-list">
          <div v-if="!docVersions.length" class="hint" style="padding:14px 4px">尚未发布版本；首次发布将生成 v1。</div>
          <div
            v-for="v in docVersions"
            :key="v.id"
            class="dec-terms-item"
            :class="{ 'is-active': viewingVersion?.id === v.id }"
            :data-version-id="v.id"
            :data-version-no="v.version_no"
            data-testid="terms-version-item"
            @click="selectVersion(v)"
          >
            <div style="display:flex;align-items:center;justify-content:space-between;gap:6px">
              <b class="num" style="font-size:15px">{{ v.version_no }}</b>
              <span class="chip" :class="v.status === 'current' ? 'chip-green' : 'chip-gray'">{{ v.status === 'current' ? '当前' : '历史只读' }}</span>
            </div>
            <div class="hint" style="margin-top:5px">{{ v.published_at ? formatFullTime(v.published_at) : '' }}</div>
            <div class="hint">{{ v.published_by_name || '系统' }} · {{ v.title }}</div>
          </div>
          <div class="hint" style="margin-top:6px">协议与隐私各自版本序列（如协议 v4 与隐私 v2 并存）；点击历史版本可查阅只读内容。</div>
        </div>
      </div>

      <!-- 右：编辑器 + 当前查看版本 -->
      <div>
        <div v-if="viewingVersion && viewingVersion.status !== 'current'" class="card" style="margin-bottom:16px" data-testid="terms-history-viewer">
          <div class="card-head">
            <div class="card-title">查阅 {{ viewingVersion.version_no }} <span class="card-sub">历史版本只读 · 不可编辑</span></div>
            <button type="button" class="btn btn-sm btn-secondary" data-testid="copy-history-to-draft" @click="copyVersionToDraft(viewingVersion)">以此版本内容起草新版本</button>
          </div>
          <div class="card-body">
            <div style="font-weight:600;font-size:15px;margin-bottom:10px">{{ viewingVersion.title }}</div>
            <!-- eslint-disable-next-line vue/no-v-html -- 内容经客户端 sanitizeRichHtml 与服务端白名单双层清洗 -->
            <div class="dec-rich" style="border:1px solid var(--line);border-radius:12px;max-height:260px;overflow-y:auto" v-html="sanitizeRichHtml(viewingVersion.content)"></div>
          </div>
        </div>

        <div class="card">
          <div class="card-head">
            <div class="card-title">起草下一版本 {{ nextVersionLabel }} <span class="card-sub">发布后立即生效并生成新版本</span></div>
            <span class="chip" :class="editorDirtyLocal ? 'chip-amber' : 'chip-gray'">{{ editorDirtyLocal ? '本地草稿未发布' : '未修改' }}</span>
          </div>
          <div class="card-body" style="display:flex;flex-direction:column;gap:12px">
            <div class="field">
              <label>文档标题</label>
              <input v-model="editorTitle" class="input" maxlength="60" placeholder="用户协议 / 隐私政策" data-testid="terms-title-input" @input="saveLocalDraft" />
            </div>
            <div class="field">
              <label>富文本正文</label>
              <div class="dec-richtext-bar">
                <button type="button" class="btn btn-secondary" @click="wrapTag('strong')"><b>B</b></button>
                <button type="button" class="btn btn-secondary" @click="wrapTag('em')"><i>I</i></button>
                <button type="button" class="btn btn-secondary" @click="wrapTag('u')"><u>U</u></button>
                <button type="button" class="btn btn-secondary" @click="wrapTag('h3')">H</button>
                <button type="button" class="btn btn-secondary" @click="wrapTag('ul')">列表</button>
                <button type="button" class="btn btn-secondary" data-testid="terms-insert-img" @click="assetPickerOpen = true">插入图片</button>
              </div>
              <textarea ref="richEditorRef" v-model="editorContent" class="dec-textarea" rows="9" data-testid="terms-content-input" @input="saveLocalDraft"></textarea>
              <div class="field-hint">字数（纯文本） {{ charCount }} · 版本发布后内容不可修改。未单独保存服务端草稿，编辑内容会暂存在本机浏览器中，防止刷新丢失。</div>
            </div>
            <div class="field">
              <label>实时预览</label>
              <!-- eslint-disable-next-line vue/no-v-html -- 内容经客户端 sanitizeRichHtml 与服务端白名单双层清洗 -->
              <div class="dec-rich" style="border:1px solid var(--line);border-radius:12px;max-height:280px;overflow-y:auto" data-testid="terms-editor-preview" v-html="sanitizeRichHtml(editorContent)"></div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- M10 发布条款 -->
    <div v-if="publishModalOpen" class="modal-mask" @click.self="!publishing && (publishModalOpen = false)">
      <div v-focus-trap="() => { if (!publishing) publishModalOpen = false; }" class="dialog" role="dialog" aria-label="发布条款新版本" data-testid="terms-publish-modal">
        <div class="dialog-head">
          <div><div class="dialog-title">发布{{ activeDoc === 'agreement' ? '用户协议' : '隐私政策' }} {{ nextVersionLabel }}</div><div class="dialog-sub">发布后当前版本唯一，用户需重新同意</div></div>
          <button type="button" class="dialog-close" aria-label="关闭" :disabled="publishing" @click="publishModalOpen = false"><Icon name="close" :size="12" /></button>
        </div>
        <div class="dialog-body">
          <div v-if="publishModalError" class="dec-alert dec-alert-error" style="margin:0" data-testid="terms-publish-error">
            {{ publishModalError }}
          </div>
          <div v-if="publishLocalWarn" class="dec-alert dec-alert-warn" style="margin:0" data-testid="terms-publish-prewarn">{{ publishLocalWarn }}</div>
          <div class="dec-alert dec-alert-warn" style="margin:0">
            {{ affectedUsers !== null && currentDoc ? `已同意当前版本 ${currentDoc.version_no} 的 ${affectedUsers} 位用户` : '已同意旧版本的用户' }}将在下次进入或登录时看到更新弹窗，未同意前无法下单与领券（浏览不受限）。
          </div>
          <div class="card" style="padding:12px 14px">
            <div style="font-weight:600;font-size:13px">{{ editorTitle }} · {{ nextVersionLabel }}（正文 {{ charCount }} 字）</div>
            <div class="hint" style="margin-top:6px">旧版本 {{ currentDoc?.version_no || '（首版）' }} 转为历史版本，仅可查阅、不可修改；同意记录永久保留。</div>
          </div>
        </div>
        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" :disabled="publishing" @click="publishModalOpen = false">取消</button>
          <button type="button" class="btn btn-primary" :disabled="publishing || !canManage" data-testid="confirm-publish-terms-btn" @click="confirmPublish">{{ publishing ? '发布中…' : `确认发布 ${nextVersionLabel}` }}</button>
        </div>
      </div>
    </div>

    <AssetPickerDialog :open="assetPickerOpen" mode="multiple" :limit="5" title="插入条款配图" caller-label="条款与隐私" @close="assetPickerOpen = false" @confirm="onRichImagesPicked" />
  </section>
</template>
