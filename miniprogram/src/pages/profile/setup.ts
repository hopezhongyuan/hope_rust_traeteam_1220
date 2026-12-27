import {
  createAvatarTicket,
  fetchMpMe,
  getLocalFileInfo,
  updateMpProfile,
  uploadAvatarToOss,
} from '../../api/user';
import { MpApiError } from '../../api/request';
import { getAccessToken, updateCachedUser } from '../../utils/session';
import {
  getStatusBarHeight,
  mpUserErrorMessage,
  PROFILE_VERSION_CONFLICT_MESSAGE,
  validateAvatarMeta,
  validateNicknameInput,
} from '../../utils/userFormat';

Page({
  data: {
    statusBarHeight: 20,
    loading: true,
    loadError: '',
    saving: false,
    uploadingAvatar: false,
    nickname: '',
    nicknameError: '',
    saveError: '',
    avatarError: '',
    phoneMasked: '',
    avatarPreview: '',
    avatarIsDefault: true,
    avatarObjectKey: '',
    hasNewAvatar: false,
  },

  fromMine: false,
  profileVersion: undefined as number | undefined,

  onLoad(query: Record<string, string | undefined>) {
    this.fromMine = Boolean(query && query.from === 'mine');
    this.setData({ statusBarHeight: getStatusBarHeight() });
    if (!getAccessToken()) {
      wx.reLaunch({ url: '/pages/login/index' });
      return;
    }
    void this.loadProfile();
  },

  async loadProfile() {
    this.setData({ loading: true, loadError: '' });
    try {
      const me = await fetchMpMe();
      this.profileVersion = typeof me.version === 'number' ? me.version : undefined;
      this.setData({
        loading: false,
        nickname: me.nickname || '',
        phoneMasked: me.phone_masked,
        avatarPreview: me.avatar_is_default ? '' : me.avatar_url,
        avatarIsDefault: me.avatar_is_default,
        avatarObjectKey: '',
        hasNewAvatar: false,
      });
    } catch (err) {
      if (err instanceof MpApiError && err.statusCode === 401) {
        wx.reLaunch({ url: '/pages/login/index' });
        return;
      }
      this.setData({ loading: false, loadError: mpUserErrorMessage(err) });
    }
  },

  onBack() {
    try {
      if (getCurrentPages().length > 1) {
        wx.navigateBack({ delta: 1 });
        return;
      }
    } catch {
      // ignore
    }
    wx.reLaunch({ url: '/pages/mine/index' });
  },

  onRetry() {
    void this.loadProfile();
  },

  async onChooseAvatar(e: { detail?: { avatarUrl?: string; fileName?: string; fileType?: string } }) {
    const filePath = e && e.detail ? e.detail.avatarUrl : '';
    if (!filePath || this.data.uploadingAvatar || this.data.saving) return;
    this.setData({ uploadingAvatar: true, avatarError: '' });
    try {
      const meta = await getLocalFileInfo(filePath, { fileName: e.detail?.fileName, fileType: e.detail?.fileType });
      const check = validateAvatarMeta(meta.filename, meta.size);
      if (!check.valid) {
        // 校验失败保留原头像，不清空原预览、不提交后端
        this.setData({ avatarError: check.error });
        return;
      }
      const ticket = await createAvatarTicket({
        filename: meta.filename,
        size_bytes: meta.size,
        mime: check.mime,
      });
      await uploadAvatarToOss(ticket, filePath);
      this.setData({
        avatarObjectKey: ticket.object_key,
        hasNewAvatar: true,
        avatarPreview: filePath,
        avatarIsDefault: false,
        avatarError: '',
      });
    } catch (err) {
      this.setData({
        avatarError: mpUserErrorMessage(err),
        avatarObjectKey: '',
        hasNewAvatar: false,
      });
    } finally {
      this.setData({ uploadingAvatar: false });
    }
  },

  onNicknameInput(e: { detail?: { value?: string } }) {
    const value = (e && e.detail && typeof e.detail.value === 'string') ? e.detail.value : '';
    this.setData({ nickname: value, nicknameError: '', saveError: '' });
  },

  onUseWxNickname() {
    wx.showToast({ title: '请在昵称输入框使用键盘上方微信昵称填入', icon: 'none', duration: 2200 });
  },

  async onSave() {
    if (this.data.saving || this.data.uploadingAvatar) return;
    const check = validateNicknameInput(this.data.nickname);
    if (!check.valid) {
      this.setData({ nicknameError: check.error, saveError: '' });
      return;
    }
    if (this.data.hasNewAvatar && !this.data.avatarObjectKey) {
      this.setData({ saveError: '头像尚未上传完成，请稍候或重新选择头像' });
      return;
    }
    this.setData({ saving: true, nicknameError: '', saveError: '' });
    try {
      const body: { nickname: string; avatar_object_key?: string; version?: number } = { nickname: check.value };
      if (this.data.avatarObjectKey) body.avatar_object_key = this.data.avatarObjectKey;
      if (typeof this.profileVersion === 'number') body.version = this.profileVersion;
      const updated = await updateMpProfile(body);
      this.profileVersion = updated.version;
      updateCachedUser(updated);
      wx.showToast({ title: '资料已保存', icon: 'success', duration: 1200 });
      wx.reLaunch({ url: '/pages/mine/index' });
    } catch (err) {
      const code = err instanceof MpApiError ? err.code : '';
      if (err instanceof MpApiError && err.statusCode === 409) {
        await this.loadProfile();
        if (getAccessToken()) {
          this.setData({ saveError: PROFILE_VERSION_CONFLICT_MESSAGE });
          wx.showToast({ title: PROFILE_VERSION_CONFLICT_MESSAGE, icon: 'none', duration: 2600 });
        }
      } else if (err instanceof MpApiError && err.field === 'nickname') {
        this.setData({ nicknameError: mpUserErrorMessage(err) });
      } else if (code.startsWith('AVATAR_') || code === 'OSS_NOT_CONFIGURED') {
        this.setData({ avatarError: mpUserErrorMessage(err), avatarObjectKey: '', hasNewAvatar: false });
      } else if (err instanceof MpApiError && err.statusCode === 401) {
        wx.reLaunch({ url: '/pages/login/index' });
      } else {
        this.setData({ saveError: mpUserErrorMessage(err) });
      }
    } finally {
      this.setData({ saving: false });
    }
  },

  onSkip() {
    if (this.data.saving) return;
    wx.reLaunch({ url: '/pages/mine/index' });
  },
});
