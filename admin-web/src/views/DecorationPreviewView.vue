<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import BlockPreviewCard from '../components/decoration/BlockPreviewCard.vue';
import PublishPageDialog from '../components/decoration/PublishPageDialog.vue';
import VersionsDialog from '../components/decoration/VersionsDialog.vue';
import {
  decorationApi,
  type MpPublishedPage,
  type PageDetail,
  type PagePreviewResponse,
  type PagePublishResponse,
  type ThemeView,
} from '../api/decoration';
import { ApiClientError } from '../api/client';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { formatFullTime, formatShortTime } from '../utils/format';
import { buildPublishChecks } from '../utils/decoration';

const pageId = computed(() => Number(route.query.id));
const detail = ref<PageDetail | null>(null);
const preview = ref<PagePreviewResponse | null>(null);
const theme = ref<ThemeView | null>(null);
const navPublishedItems = ref<Array<Record<string, any>>>([]);
const navCount = ref<number>(4);
const loading = ref(true);
const loadError = ref('');

const mode = ref<'draft' | 'online'>('draft');
const onlineData = ref<MpPublishedPage | null>(null);
const onlineError = ref('');
const onlineLoading = ref(false);

const publishOpen = ref(false);
const versionsOpen = ref(false);
const canPublish = computed(() => session.hasPermission('decoration:publish'));

const checks = computed(() => buildPublishChecks(detail.value?.blocks || [], navCount.value));
const passCount = computed(() => checks.value.filter((c) => c.ok).length);

async function loadAll(): Promise<void> {
  if (!Number.isFinite(pageId.value) || pageId.value <= 0) {
    loadError.value = '缺少页面 ID';
    loading.value = false;
    return;
  }
  loading.value = true;
  loadError.value = '';
  try {
    const [d, p] = await Promise.all([decorationApi.getPage(pageId.value), decorationApi.previewPage(pageId.value)]);
    detail.value = d;
    preview.value = p;
    const [t, n] = await Promise.all([decorationApi.getTheme().catch(() => null), decorationApi.getNav().catch(() => null)]);
    theme.value = t;
    if (n) {
      navPublishedItems.value = n.published_items || [];
      navCount.value = n.published_items?.length || n.items?.length || 4;
    }
  } catch (err) {
    loadError.value = err instanceof Error ? err.message : '预览加载失败';
  } finally {
    loading.value = false;
  }
}

async function loadOnline(): Promise<void> {
  onlineLoading.value = true;
  onlineError.value = '';
  onlineData.value = null;
  try {
    onlineData.value = await decorationApi.getOnlinePage(pageId.value);
  } catch (err) {
    if (err instanceof ApiClientError) {
      onlineError.value = `${err.status} ${err.code}：${err.message}`;
    } else {
      onlineError.value = err instanceof Error ? err.message : '读取线上版本失败';
    }
  } finally {
    onlineLoading.value = false;
  }
}

function switchMode(next: 'draft' | 'online'): void {
  mode.value = next;
  if (next === 'online') void loadOnline();
}

function onPublished(res: PagePublishResponse): void {
  showToast(res.idempotent ? `内容无变化，线上仍为 v${res.version_no}` : `已发布 v${res.version_no}，小程序立即生效`);
  void loadAll();
  if (mode.value === 'online') void loadOnline();
}

function onRolledback(res: PagePublishResponse): void {
  showToast(`已回滚并生成新版本 v${res.version_no}，立即生效`);
  void loadAll();
  if (mode.value === 'online') void loadOnline();
}

onMounted(() => { void loadAll(); });
</script>

<template>
  <section class="page" data-testid="preview-page">
    <div v-if="loading" class="card" style="padding:24px"><div class="skeleton" style="height:500px"></div></div>
    <div v-else-if="loadError || !preview || !detail" class="card empty-state" data-testid="preview-load-error">
      <div style="font-size:15px;font-weight:600;margin-bottom:8px">页面预览加载失败</div>
      <div class="page-sub" style="margin:0 auto 16px">{{ loadError || '页面不存在' }}</div>
      <div style="display:flex;gap:8px;justify-content:center">
        <button type="button" class="btn btn-secondary" @click="navigate('/admin/decoration')">返回列表</button>
        <button type="button" class="btn btn-primary" data-testid="preview-retry-load" @click="loadAll">重试</button>
      </div>
    </div>

    <template v-else>
      <div class="page-head">
        <div>
          <h2 class="page-title">预览 · {{ preview.name }}</h2>
          <p class="page-sub">预览当前草稿，标注未发布状态；发布后小程序按同一结构读取线上快照。</p>
        </div>
        <div class="page-actions">
          <span class="chip" :class="preview.unpublished ? 'chip-amber' : 'chip-green'" style="height:28px;font-size:12px" data-testid="preview-badge">{{ preview.badge }} · {{ preview.unpublished ? '未发布修改或未上线' : '与线上一致' }}</span>
          <button type="button" class="btn btn-secondary" data-testid="preview-back-edit" @click="navigate('/admin/decoration/edit', { id: detail.id })">返回编辑</button>
          <button type="button" class="btn btn-secondary" @click="versionsOpen = true">版本历史</button>
          <button type="button" class="btn btn-primary" :disabled="!canPublish" data-testid="preview-publish-btn" @click="publishOpen = true">发布</button>
        </div>
      </div>

      <div style="display:grid;grid-template-columns:1fr 425px;gap:20px;align-items:start">
        <div>
          <div class="card">
            <div class="card-head">
              <div class="card-title">预览模式</div>
              <div class="dec-seg">
                <button type="button" :class="{ 'is-active': mode === 'draft' }" data-testid="preview-mode-draft" @click="switchMode('draft')">草稿预览（后台可见）</button>
                <button type="button" :class="{ 'is-active': mode === 'online' }" data-testid="preview-mode-online" @click="switchMode('online')">线上已发布版本（小程序同源）</button>
              </div>
            </div>
            <div class="card-body">
              <template v-if="mode === 'draft'">
                <div class="dec-alert dec-alert-info">
                  <Icon name="info" :size="14" />
                  <div>预览使用草稿数据；小程序线上仍是 {{ detail.published_version_no ? `v${detail.published_version_no}` : '未发布' }}，直到点击发布。草稿仅后台可见（小程序直接访问未发布页返回 404）。</div>
                </div>
                <div v-if="preview.degraded" class="dec-alert dec-alert-warn">部分引用（商品下架 / 分类停用 / 券停用）已按降级规则隐藏或跳过，不影响其它区块渲染。</div>
                <div class="dec-version-blocks">
                  <span v-for="(b, i) in preview.blocks" :key="i" class="chip chip-gray">{{ i }} · {{ b.type }}</span>
                </div>
              </template>
              <template v-else>
                <div v-if="onlineLoading" style="padding:30px"><div class="skeleton" style="height:120px"></div></div>
                <div v-else-if="onlineError" class="dec-alert dec-alert-error" data-testid="online-unavailable">
                  <Icon name="alert" :size="14" />
                  <div style="flex:1">
                    <b>小程序不可访问该页面</b>
                    <div style="margin-top:4px" data-testid="online-error-text">{{ onlineError }}</div>
                    <div class="hint" style="margin-top:4px">草稿内容不会在小程序端出现（DEC-E-01 / E-02）。</div>
                  </div>
                </div>
                <div v-else-if="onlineData" class="dec-alert dec-alert-success">
                  <Icon name="check" :size="14" />
                  <div>小程序线上快照 v{{ onlineData.version_no }} · 发布于 {{ formatFullTime(onlineData.published_at) }} · {{ onlineData.blocks.length }} 个区块</div>
                </div>
              </template>
            </div>
          </div>

          <div class="card">
            <div class="card-head"><div class="card-title">页面信息</div></div>
            <div class="card-body">
              <table class="dec-table">
                <tbody>
                  <tr><td class="muted">页面编号</td><td class="num">#P-{{ detail.id }}</td></tr>
                  <tr><td class="muted">页面名称</td><td>{{ detail.name }}</td></tr>
                  <tr><td class="muted">线上版本</td><td class="num">{{ detail.published_version_no ? `v${detail.published_version_no} · ${detail.published_at ? formatShortTime(detail.published_at) : ''}` : '未发布' }}</td></tr>
                  <tr><td class="muted">区块数量</td><td class="num">{{ preview.blocks.length }}</td></tr>
                  <tr><td class="muted">小程序路径</td><td class="num">pages/index/index{{ detail.is_home ? '' : `?id=${detail.id}` }}</td></tr>
                  <tr><td class="muted">最近发布人</td><td>{{ detail.published_by_name || '系统 / 未发布' }}</td></tr>
                </tbody>
              </table>
            </div>
          </div>

          <div class="card">
            <div class="card-head"><div class="card-title">发布校验</div><span class="chip" :class="passCount === checks.length ? 'chip-green' : 'chip-amber'" data-testid="preview-check-count">{{ passCount }} / {{ checks.length }} 通过</span></div>
            <div class="card-body">
              <div v-for="c in checks" :key="c.key" style="display:flex;align-items:center;justify-content:space-between;padding:7px 0;border-bottom:1px solid var(--line);font-size:12px">
                <span>{{ c.label }}</span>
                <span class="chip" :class="c.ok ? 'chip-green' : 'chip-red'">{{ c.ok ? '通过' : '未通过' }} · {{ c.detail }}</span>
              </div>
            </div>
          </div>
        </div>

        <div class="dec-canvas-wrap">
          <div class="dec-canvas-label">375 × 812 {{ mode === 'draft' ? '草稿预览' : '线上快照预览' }}</div>
          <div class="dec-canvas-phone">
            <div class="dec-canvas-head">{{ preview.name }}</div>
            <div class="dec-canvas-scroll" data-testid="preview-canvas">
              <template v-if="mode === 'draft'">
                <BlockPreviewCard v-for="(b, i) in preview.blocks" :key="i" :block="b" :theme-color="theme?.primary_color || '#0071E3'" :theme-light="theme?.light_color || '#0D85FF'" />
                <div v-if="!preview.blocks.length" class="empty-state" data-testid="preview-canvas-empty">当前草稿为 0 个区块；发布后小程序显示空装修降级提示。</div>
              </template>
              <template v-else>
                <template v-if="onlineData">
                  <BlockPreviewCard v-for="(b, i) in onlineData.blocks" :key="i" :block="b" :theme-color="onlineData.theme.primary_color" :theme-light="onlineData.theme.light_color" />
                  <div v-if="!onlineData.blocks.length" class="empty-state">线上版本为 0 个区块（空装修降级）。</div>
                </template>
              </template>
            </div>
            <div class="dec-canvas-foot">
              <div class="dec-phone-nav">
                <div v-for="(n, i) in (navPublishedItems.length >= 2 ? navPublishedItems : [{ text: '首页' }, { text: '分类' }, { text: '社区' }, { text: '我的' }])" :key="i" class="dec-phone-nav-item" :class="{ 'is-active': i === 0 }" :style="i === 0 ? { color: theme?.primary_color || '#0071E3' } : {}">
                  <img v-if="n.icon_url" :src="n.icon_url" alt="" />
                  <span>{{ n.text }}</span>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </template>

    <PublishPageDialog :open="publishOpen" :page="detail" :blocks="detail?.blocks || []" :can-publish="canPublish" @close="publishOpen = false" @published="onPublished" />
    <VersionsDialog :open="versionsOpen" :page-id="detail?.id || null" :can-publish="canPublish" @close="versionsOpen = false" @rolledback="onRolledback" />
  </section>
</template>
