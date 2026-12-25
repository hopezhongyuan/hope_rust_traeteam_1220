import { createCommunityTopic, fetchCommunityTopic, resubmitCommunityTopic } from '../../api/marketing';
import { fetchMpDecoPage, fetchMpShop } from '../../api/decoration';
import { getAccessToken } from '../../utils/session';
import { getStatusBarHeight } from '../../utils/userFormat';
import { collectPublic05Assets, marketingMpErrorText, validateTopicDraft } from '../../utils/marketing';

interface AssetOption { asset_id: number; url: string }

Page({
  data: {
    statusBarHeight: 20, resubmitId: 0, loading: true, loadError: '',
    title: '', content: '', selected: [] as AssetOption[], assetIds: [] as number[],
    candidates: [] as AssetOption[], pickerOpen: false, assetIdInput: '', pickerError: '', submitting: false, submitError: '',
  },
  onLoad(query: Record<string, string | undefined>) {
    const resubmitId = Number(query?.resubmitId || 0);
    this.setData({ statusBarHeight: getStatusBarHeight(), resubmitId });
    void this.loadInit();
  },
  async loadInit() {
    this.setData({ loading: true, loadError: '' });
    try {
      const [shop, home] = await Promise.all([
        fetchMpShop().catch(() => null),
        fetchMpDecoPage('home').catch(() => null),
      ]);
      const candidates = collectPublic05Assets([shop, home]);
      let selected: AssetOption[] = [];
      let title = '';
      let content = '';
      if (this.data.resubmitId > 0) {
        const old = await fetchCommunityTopic(this.data.resubmitId);
        if (!old.is_own || old.status !== 'rejected') throw new Error('仅本人已拒绝的主题可修改重发');
        title = old.title;
        content = old.content;
        selected = old.images.map((img) => ({ asset_id: img.asset_id, url: img.url }));
      }
      for (const s of selected) if (!candidates.some((c) => c.asset_id === s.asset_id)) candidates.push(s);
      this.setData({ loading: false, title, content, selected, assetIds: selected.map((s) => s.asset_id), candidates });
    } catch (err) {
      this.setData({ loading: false, loadError: err instanceof Error && err.message === '仅本人已拒绝的主题可修改重发' ? err.message : marketingMpErrorText(err, '发布页初始化失败') });
    }
  },
  onRetry() { void this.loadInit(); },
  onBack() { if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 }); else wx.reLaunch({ url: '/pages/community/index' }); },
  onTitleInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) { this.setData({ title: e.detail.value }); },
  onContentInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) { this.setData({ content: e.detail.value }); },
  openPicker() { this.setData({ pickerOpen: true, pickerError: '' }); },
  closePicker() { this.setData({ pickerOpen: false, pickerError: '' }); },
  noop() {},
  onAssetIdInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) { this.setData({ assetIdInput: e.detail.value }); },

  applySelection(selected: AssetOption[]) {
    this.setData({ selected, assetIds: selected.map((s) => s.asset_id) });
  },
  onToggleCandidate(e: { currentTarget?: { dataset?: { id?: number } } }) {
    const id = Number(e?.currentTarget?.dataset?.id || 0);
    const existing = this.data.selected.find((s) => s.asset_id === id);
    if (existing) {
      this.applySelection(this.data.selected.filter((s) => s.asset_id !== id));
      return;
    }
    if (this.data.selected.length >= 9) { this.setData({ pickerError: '最多选择 9 张图片' }); return; }
    const found = this.data.candidates.find((c) => c.asset_id === id);
    if (found) { this.applySelection([...this.data.selected, found]); this.setData({ pickerError: '' }); }
  },
  onAddAssetId() {
    const id = Number(this.data.assetIdInput.trim());
    if (!Number.isInteger(id) || id <= 0) { this.setData({ pickerError: '素材 asset_id 须为正整数' }); return; }
    if (this.data.selected.some((s) => s.asset_id === id)) { this.setData({ pickerError: '该素材已选择，不能重复添加' }); return; }
    if (this.data.selected.length >= 9) { this.setData({ pickerError: '最多选择 9 张图片' }); return; }
    const found = this.data.candidates.find((c) => c.asset_id === id);
    this.applySelection([...this.data.selected, found || { asset_id: id, url: '' }]);
    this.setData({ assetIdInput: '', pickerError: '' });
  },
  onRemoveSelected(e: { currentTarget?: { dataset?: { id?: number } } }) {
    const id = Number(e?.currentTarget?.dataset?.id || 0);
    this.applySelection(this.data.selected.filter((s) => s.asset_id !== id));
  },

  async onSubmit() {
    if (this.data.submitting) return;
    const errText = validateTopicDraft(this.data.title, this.data.content, this.data.assetIds);
    if (errText) { this.setData({ submitError: errText }); return; }
    if (!getAccessToken()) { this.setData({ submitError: '请先登录后再发布主题' }); return; }
    this.setData({ submitting: true, submitError: '' });
    const body = { title: this.data.title.trim(), content: this.data.content.trim(), asset_ids: [...this.data.assetIds] };
    try {
      const created = this.data.resubmitId > 0 ? await resubmitCommunityTopic(this.data.resubmitId, body) : await createCommunityTopic(body);
      wx.redirectTo({ url: `/pages/community/detail?id=${created.id}` });
    } catch (err) {
      this.setData({ submitting: false, submitError: marketingMpErrorText(err, '提交审核失败') });
    }
  },
});
