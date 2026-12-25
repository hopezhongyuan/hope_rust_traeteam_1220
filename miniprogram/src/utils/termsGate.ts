import { fetchMpTermsCurrent, submitMpTermsConsent, type MpTermsItem } from '../api/decoration';
import { MpApiError } from '../api/request';
import { getAccessToken } from './session';
import { stripHtmlText } from './decoration';

export interface TermsDocRow {
  docType: 'agreement' | 'privacy';
  title: string;
  versionNo: string;
  versionId: number;
  accepted: boolean;
  checked: boolean;
  isPending: boolean;
}

export interface TermsModalHost {
  data: Record<string, any>;
  setData: (patch: Record<string, any>) => void;
}

export function isTermsNotAcceptedError(err: unknown): boolean {
  const e = err as { statusCode?: number; code?: string } | null | undefined;
  return Boolean(e && e.statusCode === 403 && e.code === 'TERMS_NOT_ACCEPTED');
}

function buildDocRows(agreement: MpTermsItem | null, privacy: MpTermsItem | null): TermsDocRow[] {
  const rows: TermsDocRow[] = [];
  for (const item of [agreement, privacy]) {
    if (!item) continue;
    const accepted = item.accepted === true;
    rows.push({
      docType: item.doc_type === 'privacy' ? 'privacy' : 'agreement',
      title: item.title || (item.doc_type === 'privacy' ? '隐私政策' : '用户协议'),
      versionNo: item.version_no,
      versionId: item.id,
      accepted,
      // 已同意当前版本的文档默认视为已确认，仅未同意文档需要显式勾选
      checked: accepted,
      isPending: !accepted,
    });
  }
  return rows;
}

function canSubmitRows(rows: TermsDocRow[]): boolean {
  const pending = rows.filter((r) => !r.accepted);
  return pending.length > 0 && pending.every((r) => r.checked);
}

export interface TermsModalDataShape {
  termsModalVisible: boolean;
  termsModalMode: string;
  termsModalTitle: string;
  termsModalDesc: string;
  termsModalSummary: string;
  termsModalDocs: TermsDocRow[];
  termsModalCanSubmit: boolean;
  termsModalSubmitting: boolean;
  termsModalError: string;
  termsRequired: boolean;
  termsPendingCount: number;
}

export function initialTermsModalData(): TermsModalDataShape {
  return {
    termsModalVisible: false,
    termsModalMode: 'version_update',
    termsModalTitle: '条款与隐私已更新',
    termsModalDesc: '',
    termsModalSummary: '',
    termsModalDocs: [] as TermsDocRow[],
    termsModalCanSubmit: false,
    termsModalSubmitting: false,
    termsModalError: '',
    termsRequired: false,
    termsPendingCount: 0,
  };
}

/**
 * 拉取当前登录用户的条款同意状态：
 * - 未登录或已全部同意当前版本 → 返回 false（浏览不受限）
 * - 存在未同意当前版本 → 设置弹窗数据并返回 true（source 区分 version_update / 门禁触发）
 */
export async function syncTermsGateModal(
  host: TermsModalHost,
  mode: 'version_update' | 'gate' = 'version_update',
  forceOpen = false,
): Promise<boolean> {
  const token = getAccessToken();
  if (!token) return false;
  const res = await fetchMpTermsCurrent(token);
  const rows = buildDocRows(res.agreement, res.privacy);
  const pendingRows = rows.filter((r) => r.isPending);

  if (!res.terms_required || pendingRows.length === 0) {
    host.setData({ termsRequired: false, termsPendingCount: 0 });
    if (host.data.termsModalVisible) {
      host.setData({ termsModalVisible: false, termsModalSubmitting: false });
    }
    return false;
  }

  const alreadyOpen = Boolean(host.data.termsModalVisible);
  const versionSummary = pendingRows
    .map((r) => `${r.title}更新至 ${r.versionNo}`)
    .join('、');
  const patch: Record<string, any> = {
    termsRequired: true,
    termsPendingCount: pendingRows.length,
  };
  if (!alreadyOpen || forceOpen) {
    const contentPreview = pendingRows
      .map((r) => {
        const src = r.docType === 'agreement' ? res.agreement?.content : res.privacy?.content;
        const text = stripHtmlText(src || '', 90);
        return text ? `${r.title}：${text}` : '';
      })
      .filter(Boolean)
      .slice(0, 2)
      .join('\n');
    Object.assign(patch, {
      termsModalVisible: true,
      termsModalMode: mode,
      termsModalTitle: mode === 'gate' ? '同意条款后方可继续操作' : '条款与隐私已更新',
      termsModalDesc: `${versionSummary}。协议与隐私需分别同意；未同意前限制下单与领券，浏览不受限。`,
      termsModalSummary: contentPreview || `${versionSummary}，请分别阅读并勾选确认。`,
      termsModalDocs: rows,
      termsModalCanSubmit: canSubmitRows(rows),
      termsModalError: '',
    });
  }
  host.setData(patch);
  return true;
}

/** 仅查询状态并返回是否允许核心操作；若被拦截则弹出同意引导窗。 */
export async function ensureTermsBeforeCoreAction(host: TermsModalHost): Promise<boolean> {
  const token = getAccessToken();
  if (!token) return true;
  try {
    const blocked = await syncTermsGateModal(host, 'gate', false);
    if (blocked) return false;
    return true;
  } catch {
    // 状态查询网络失败时不误伤；真正的服务端门禁仍会在下单/领券时裁决并返回 403
    return true;
  }
}

export function onTermsModalViewDoc(e: { currentTarget?: { dataset?: Record<string, unknown> } }): void {
  const docType = String(e?.currentTarget?.dataset?.docType || 'agreement');
  wx.navigateTo({ url: `/pages/terms/index?doc_type=${docType === 'privacy' ? 'privacy' : 'agreement'}` });
}

export function onTermsModalToggleDoc(host: TermsModalHost, e: { currentTarget?: { dataset?: Record<string, unknown> } }): void {
  const ds = e?.currentTarget?.dataset || {};
  const docType = String(ds.docType || '');
  const rows: TermsDocRow[] = Array.isArray(host.data.termsModalDocs) ? host.data.termsModalDocs : [];
  const next = rows.map((r) => {
    if (r.docType !== docType || r.accepted) return r;
    return { ...r, checked: !r.checked };
  });
  host.setData({ termsModalDocs: next, termsModalCanSubmit: canSubmitRows(next), termsModalError: '' });
}

export function onTermsModalClose(host: TermsModalHost): void {
  if (host.data.termsModalSubmitting) return;
  host.setData({ termsModalVisible: false, termsModalError: '' });
}

export async function submitTermsModalConsents(
  host: TermsModalHost,
  source = 'version_update',
): Promise<boolean> {
  if (host.data.termsModalSubmitting || !host.data.termsModalCanSubmit) return false;
  const rows: TermsDocRow[] = Array.isArray(host.data.termsModalDocs) ? host.data.termsModalDocs : [];
  host.setData({ termsModalSubmitting: true, termsModalError: '' });

  try {
    for (const row of rows) {
      if (row.accepted) continue;
      await submitMpTermsConsent({
        doc_type: row.docType,
        version_no: row.versionNo,
        version_id: row.versionId,
        source,
      });
      row.accepted = true;
      row.checked = true;
      row.isPending = false;
      host.setData({ termsModalDocs: [...rows] });
    }
    const latest = await fetchMpTermsCurrent(getAccessToken()).catch(() => null);
    if (latest && latest.terms_required) {
      // 存在本次未列出但服务端仍判定待同意的文档（极端并发），刷新弹窗内容
      const nextRows = buildDocRows(latest.agreement, latest.privacy);
      host.setData({
        termsModalSubmitting: false,
        termsModalDocs: nextRows,
        termsModalCanSubmit: canSubmitRows(nextRows),
        termsModalError: '仍有条款文档未同意，请继续勾选确认。',
      });
      return false;
    }
    host.setData({
      termsModalSubmitting: false,
      termsModalVisible: false,
      termsRequired: false,
      termsPendingCount: 0,
      termsModalError: '',
    });
    wx.showToast({ title: '已同意最新条款', icon: 'success' } as Parameters<typeof wx.showToast>[0]);
    return true;
  } catch (err) {
    const info = err as MpApiError;
    let msg = info?.message || '网络异常，请稍后重试';
    if (info?.code === 'TERMS_VERSION_INVALID') {
      msg = `条款版本已变化（${info.message}），请重新勾选当前最新版本后确认。`;
      try {
        const latest = await fetchMpTermsCurrent(getAccessToken());
        const nextRows = buildDocRows(latest.agreement, latest.privacy);
        host.setData({ termsModalDocs: nextRows, termsModalCanSubmit: canSubmitRows(nextRows) });
      } catch { /* keep previous rows */ }
    } else if (info?.statusCode === 401) {
      msg = '登录状态已失效，请重新登录后再同意条款。';
    }
    host.setData({ termsModalSubmitting: false, termsModalError: `同意上报未完成：${msg}（已成功提交的文档不会重复记录，可直接重试）` });
    return false;
  }
}
