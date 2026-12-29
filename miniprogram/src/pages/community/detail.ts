import { createCommunityComment, fetchCommunityTopic, type CommunityCommentItem, type CommunityTopicDetail } from '../../api/marketing';
import { getAccessToken } from '../../utils/session';
import { getStatusBarHeight } from '../../utils/userFormat';
import { communityStatusText, communityStatusTone, marketingMpErrorText } from '../../utils/marketing';
import { formatBeijingDateTime } from '../../utils/time';

interface CommentView extends CommunityCommentItem {
  statusLabel: string;
  statusClass: string;
  timeText: string;
}

function commentView(c: CommunityCommentItem): CommentView {
  return { ...c, statusLabel: communityStatusText(c.status), statusClass: communityStatusTone(c.status), timeText: formatBeijingDateTime(c.created_at) };
}

Page({
  data: {
    statusBarHeight: 20, topicId: 0, loading: true, loadError: '', notFound: false, unauthorized: false,
    topic: null as (CommunityTopicDetail & { statusLabel: string; statusClass: string; timeText: string; canComment: boolean; hitWordsText: string }) | null,
    comments: [] as CommentView[], notice: '',
    commentSheetOpen: false, commentDraft: '', commentCount: 0, submittingComment: false, commentError: '',
  },
  pendingOpenComment: false,
  onLoad(query: Record<string, string | undefined>) {
    const id = Number(query?.id || 0);
    this.pendingOpenComment = query?.comment === '1';
    this.setData({ statusBarHeight: getStatusBarHeight(), topicId: id });
    void this.loadDetail();
  },
  onBack() { if (getCurrentPages().length > 1) wx.navigateBack({ delta: 1 }); else wx.reLaunch({ url: '/pages/community/index' }); },
  onRetry() { void this.loadDetail(); },
  goLogin() { wx.reLaunch({ url: '/pages/login/index' }); },

  async loadDetail() {
    if (!getAccessToken()) { this.setData({ loading: false, unauthorized: true }); return; }
    if (!this.data.topicId) { this.setData({ loading: false, loadError: '缺少主题 ID' }); return; }
    this.setData({ loading: true, loadError: '' });
    try {
      const t = await fetchCommunityTopic(this.data.topicId);
      this.setData({
        loading: false,
        topic: { ...t, statusLabel: communityStatusText(t.status), statusClass: communityStatusTone(t.status), timeText: formatBeijingDateTime(t.created_at), canComment: t.status === 'approved', hitWordsText: t.hit_words.join('、') },
        comments: t.comments.map(commentView),
      });
      if (this.pendingOpenComment && t.status === 'approved') {
        this.pendingOpenComment = false;
        this.setData({ commentSheetOpen: true });
      }
    } catch (err) {
      const status = (err as { statusCode?: number })?.statusCode;
      this.setData({ loading: false, notFound: status === 404, unauthorized: status === 401, loadError: marketingMpErrorText(err, '主题加载失败') });
    }
  },

  openCommentSheet() {
    if (!this.data.topic?.canComment) { this.setData({ notice: '主题尚未审核通过，暂不可评论。' }); return; }
    this.setData({ commentSheetOpen: true, commentDraft: '', commentCount: 0, commentError: '' });
  },
  closeCommentSheet() { if (!this.data.submittingComment) this.setData({ commentSheetOpen: false, commentError: '' }); },
  noop() {},
  onCommentInput(e: WechatMiniprogram.CustomEvent<{ value: string }>) {
    const value = String(e.detail.value || '').slice(0, 200);
    this.setData({ commentDraft: value, commentCount: Array.from(value).length });
  },
  async submitComment() {
    if (this.data.submittingComment) return;
    const content = this.data.commentDraft.trim();
    if (!content) { this.setData({ commentError: '请输入评论内容（1–200 字）' }); return; }
    if (Array.from(content).length > 200) { this.setData({ commentError: '评论不能超过 200 字' }); return; }
    this.setData({ submittingComment: true, commentError: '' });
    try {
      const res = await createCommunityComment(this.data.topicId, content);
      this.setData({
        submittingComment: false, commentSheetOpen: false, commentDraft: '', commentCount: 0,
        notice: `评论已提交（${communityStatusText(res.comment.status)}）：审核通过后对其他人可见，你可在下方看到本人待审评论。`,
      });
      await this.loadDetail();
    } catch (err) {
      this.setData({ submittingComment: false, commentError: marketingMpErrorText(err, '评论提交失败') });
      if ((err as { code?: string })?.code === 'TOPIC_NOT_APPROVED') await this.loadDetail();
    }
  },
  onResubmit() {
    if (this.data.topic) wx.navigateTo({ url: `/pages/community/edit?resubmitId=${this.data.topic.id}` });
  },
});
