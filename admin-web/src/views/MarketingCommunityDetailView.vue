<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import MarketingSubNav from '../components/marketing/MarketingSubNav.vue';
import { marketingApi, normalizeCommunityDetail, type AdminCommunityItem, type NormalizedCommunityDetail } from '../api/marketing';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatFullTime } from '../utils/format';
import { highlightSegments, marketingErrorMessage, marketingStatusChipClass, marketingStatusLabel } from '../utils/marketing';

const kind = computed(() => (route.query.type === 'comment' ? 'comment' : 'topic'));
const targetId = computed(() => Number(route.query.id || 0));
const detail = ref<NormalizedCommunityDetail | null>(null);
const loading = ref(true);
const loadError = ref('');
const notFound = ref(false);
const actionError = ref('');
const busy = ref(false);
const rejectOpen = ref(false);
const rejectReason = ref('');
const rejectError = ref('');

const reviewTarget = computed<AdminCommunityItem | null>(() => detail.value?.item || null);

onMounted(() => void loadDetail());

async function loadDetail() {
  loading.value = true;
  loadError.value = '';
  notFound.value = false;
  if (!Number.isInteger(targetId.value) || targetId.value <= 0) {
    loading.value = false;
    loadError.value = '缺少有效的审核对象 ID';
    return;
  }
  try {
    const raw = kind.value === 'comment' ? await marketingApi.communityComment(targetId.value) : await marketingApi.communityTopic(targetId.value);
    detail.value = normalizeCommunityDetail(raw, kind.value);
  } catch (err) {
    const status = (err as { status?: number })?.status;
    notFound.value = status === 404;
    loadError.value = marketingErrorMessage(err, '审核详情加载失败');
  } finally {
    loading.value = false;
  }
}

async function review(action: 'approve' | 'reject' | 'hide', reason?: string) {
  const target = reviewTarget.value;
  if (!target || busy.value) return;
  busy.value = true;
  actionError.value = '';
  try {
    await marketingApi.reviewCommunity(target.target_type, target.id, action, reason);
    showToast(action === 'approve' ? '已通过审核' : action === 'hide' ? '已隐藏内容' : '已拒绝并通知作者可见理由');
    await loadDetail();
  } catch (err) {
    actionError.value = marketingErrorMessage(err, '审核失败');
    if ((err as { status?: number })?.status === 409) await loadDetail();
  } finally { busy.value = false; }
}

async function submitReject() {
  if (!rejectReason.value.trim()) { rejectError.value = '拒绝理由不能为空'; return; }
  if ([...rejectReason.value.trim()].length > 200) { rejectError.value = '拒绝理由不能超过 200 字'; return; }
  rejectError.value = '';
  await review('reject', rejectReason.value.trim());
  if (!actionError.value) rejectOpen.value = false;
}
</script>

<template>
  <section class="page" data-testid="marketing-community-detail-page">
    <div class="page-head">
      <div><h2 class="page-title">{{ kind === 'comment' ? '评论审核详情' : '主题审核详情' }}</h2><p class="page-sub">正文、图片、敏感词命中与只追加审核日志；所有审核操作写入 audit_log。</p></div>
      <div class="page-actions">
        <button type="button" class="btn btn-secondary" data-testid="detail-back-list" @click="navigate('/admin/marketing/community')">返回审核列表</button>
        <template v-if="session.canMarketingCommunity && reviewTarget">
          <button v-if="reviewTarget.status === 'approved'" type="button" class="btn btn-secondary" :disabled="busy" data-testid="detail-hide-btn" @click="review('hide')">隐藏</button>
          <button v-if="reviewTarget.status === 'pending'" type="button" class="btn btn-secondary" :disabled="busy" data-testid="detail-reject-btn" @click="rejectReason = ''; rejectError = ''; rejectOpen = true">拒绝</button>
          <button v-if="reviewTarget.status === 'pending'" type="button" class="btn btn-primary" :disabled="busy" data-testid="detail-approve-btn" @click="review('approve')">通过并发布</button>
        </template>
      </div>
    </div>
    <MarketingSubNav />

    <div v-if="loading" class="card" style="margin-top:16px;padding:28px"><div class="skeleton" style="height:360px"></div></div>
    <div v-else-if="loadError" class="card empty-state" style="margin-top:16px" data-testid="community-detail-error">
      <div class="empty-title">{{ notFound ? '内容不存在或已不可访问（404）' : '审核详情加载失败' }}</div>
      <div class="empty-desc">{{ loadError }}</div>
      <button type="button" class="btn btn-primary" data-testid="community-detail-retry" @click="loadDetail">重试</button>
    </div>

    <template v-else-if="detail">
      <div v-if="actionError" class="mkt-error-box" style="margin-top:16px" data-testid="detail-action-error">{{ actionError }}</div>
      <div class="mkt-detail-grid" style="margin-top:16px">
        <div>
          <div v-if="detail.topic" class="card" style="margin-bottom:16px">
            <div class="card-head"><div class="card-title">所属主题</div><span class="chip" :class="marketingStatusChipClass(detail.topic.status)">{{ marketingStatusLabel(detail.topic.status) }}</span></div>
            <div class="card-body"><div style="font-weight:600;margin-bottom:8px">{{ detail.topic.title }}</div><div class="muted">{{ detail.topic.content }}</div></div>
          </div>

          <div class="card" data-testid="detail-main-card">
            <div class="card-head">
              <div class="card-title">{{ detail.item.title || '评论内容' }} <span class="card-sub">{{ detail.item.target_type === 'comment' ? '评论' : '主题' }}</span></div>
              <span class="chip" :class="marketingStatusChipClass(detail.item.status)">{{ marketingStatusLabel(detail.item.status) }}</span>
            </div>
            <div class="card-body">
              <div class="muted" style="margin-bottom:14px">作者 {{ detail.item.author.nickname }} · <span class="num">{{ detail.item.author.user_no }}</span> · 提交 <span class="num">{{ formatFullTime(detail.item.created_at) }}</span></div>
              <div class="mkt-detail-text"><template v-for="(seg, idx) in highlightSegments(detail.item.content, detail.item.hit_words)" :key="idx"><mark v-if="seg.hit" class="mkt-hit-mark">{{ seg.text }}</mark><template v-else>{{ seg.text }}</template></template></div>
              <div v-if="detail.item.images.length" class="mkt-image-grid">
                <img v-for="img in detail.item.images" :key="img.asset_id" :src="img.url" alt="主题配图" />
              </div>
              <div v-if="detail.item.reject_reason" class="mkt-reject-line" style="margin-top:12px">拒绝理由：{{ detail.item.reject_reason }}</div>
              <div v-if="detail.item.resubmit_of" class="mkt-note-bar">本记录为拒绝后重新提交，原主题 #{{ detail.item.resubmit_of }} 仍为已拒绝且保留原理由。</div>
            </div>
          </div>

          <div v-if="kind === 'topic'" class="card" style="margin-top:16px">
            <div class="card-head"><div class="card-title">评论（{{ detail.comments.length }}）<span class="card-sub">含各审核状态评论供后台复核</span></div></div>
            <div v-if="!detail.comments.length" class="empty-state"><div class="empty-title">暂无评论</div></div>
            <div v-else class="mkt-comment-list">
              <div v-for="c in detail.comments" :key="c.id" class="mkt-comment-row" :data-comment-id="c.id">
                <div style="flex:1;min-width:0">
                  <div style="display:flex;gap:8px;align-items:center"><b>{{ c.author.nickname }}</b><span class="chip" :class="marketingStatusChipClass(c.status)">{{ marketingStatusLabel(c.status) }}</span><span v-if="c.hit_words.length" class="chip chip-amber">命中 {{ c.hit_words.join('、') }}</span></div>
                  <div style="margin-top:6px"><template v-for="(seg, idx) in highlightSegments(c.content, c.hit_words)" :key="idx"><mark v-if="seg.hit" class="mkt-hit-mark">{{ seg.text }}</mark><template v-else>{{ seg.text }}</template></template></div>
                  <div v-if="c.reject_reason" class="mkt-reject-line">拒绝理由：{{ c.reject_reason }}</div>
                </div>
                <div style="display:flex;flex-direction:column;gap:6px;align-items:flex-end">
                  <span class="hint num">{{ formatFullTime(c.created_at) }}</span>
                  <button type="button" class="btn-link" :data-testid="`view-comment-${c.id}`" @click="navigate('/admin/marketing/community/detail', { type: 'comment', id: c.id })">审核此评论</button>
                </div>
              </div>
            </div>
          </div>
        </div>

        <div>
          <div class="card">
            <div class="card-head"><div class="card-title">敏感词检测</div></div>
            <div class="card-body">
              <template v-if="detail.item.hit_words.length">
                <div class="mkt-warn-box" style="margin-top:0" data-testid="detail-hit-box">命中 {{ detail.item.hit_words.length }} 个词：<b>{{ detail.item.hit_words.join('、') }}</b></div>
                <div class="field-hint">命中后仅转人工复核，不自动拒绝；请结合语境决定通过或填写理由拒绝。</div>
              </template>
              <div v-else class="mkt-note-bar" style="margin-top:0">未命中内置敏感词。内容仍需按审核规则人工把关。</div>
              <div class="mkt-kv"><span>素材 asset_ids</span><span class="num">{{ detail.item.asset_ids.join(', ') || '无' }}</span></div>
              <div class="mkt-kv"><span>最近审核时间</span><span class="num">{{ formatFullTime(detail.item.reviewed_at) }}</span></div>
            </div>
          </div>

          <div class="card" style="margin-top:16px">
            <div class="card-head"><div class="card-title">审核日志（{{ detail.auditLogs.length }}）</div></div>
            <div v-if="!detail.auditLogs.length" class="empty-state"><div class="empty-desc">暂无审核日志</div></div>
            <div v-else class="mkt-log-list" data-testid="audit-log-list">
              <div v-for="log in detail.auditLogs" :key="log.id" class="mkt-log-item">
                <div><b>{{ log.action }}</b> · {{ log.from_status || '—' }} → {{ log.to_status }}</div>
                <div class="hint">{{ log.operator }} · {{ formatFullTime(log.created_at) }}</div>
                <div v-if="log.reason" class="mkt-reject-line">理由：{{ log.reason }}</div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </template>

    <div v-if="rejectOpen" class="modal-mask" data-testid="detail-reject-modal" @click.self="rejectOpen = false">
      <div class="dialog">
        <div class="dialog-head"><div><div class="dialog-title">填写拒绝理由</div><div class="dialog-sub">作者可见该理由；修改后重提会生成新的待审记录。</div></div><button type="button" class="dialog-close" @click="rejectOpen = false">×</button></div>
        <div class="dialog-body">
          <textarea v-model="rejectReason" class="textarea" rows="4" maxlength="200" data-testid="detail-reject-input" placeholder="请输入 1–200 字拒绝理由"></textarea>
          <div v-if="rejectError" class="mkt-error-box" data-testid="detail-reject-error">{{ rejectError }}</div>
        </div>
        <div class="dialog-foot"><button type="button" class="btn btn-secondary" @click="rejectOpen = false">取消</button><button type="button" class="btn btn-primary" :disabled="busy" data-testid="detail-reject-submit" @click="submitReject">确认拒绝</button></div>
      </div>
    </div>
  </section>
</template>
