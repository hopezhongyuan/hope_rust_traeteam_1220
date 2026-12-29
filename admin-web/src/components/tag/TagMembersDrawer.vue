<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import TagRemoveReasonModal from './TagRemoveReasonModal.vue';
import { listTagMembers, removeTagMember, type TagDetail, type TagMemberItem } from '../../api/tags';
import { formatFullTime, formatBeijingDateTime } from '../../utils/format';
import { formatTagError, tagLayerClass, tagLayerLabel, tagMemberSourceClass, tagMemberSourceLabel } from '../../utils/tag';
import { session } from '../../stores/session';
import { showToast } from '../../stores/toast';

const props = defineProps<{
  open: boolean;
  tag: TagDetail | null;
}>();

const emit = defineEmits<{
  close: [];
  changed: [];
}>();

const pageSize = 20;
const page = ref(1);
const total = ref(0);
const items = ref<TagMemberItem[]>([]);
const loading = ref(false);
const loadError = ref('');
const keyword = ref('');
const source = ref('');

const removeTarget = ref<TagMemberItem | null>(null);
const removeLoading = ref(false);
const removeError = ref('');

const canAssign = computed(() => session.hasPermission('tag:assign'));
const totalPages = computed(() => Math.max(1, Math.ceil(total.value / pageSize)));
const isManualTag = computed(() => props.tag?.layer === 'manual');
let loadSeq = 0;

watch(
  () => [props.open, props.tag?.id],
  ([open]) => {
    if (!open) return;
    page.value = 1;
    keyword.value = '';
    source.value = '';
    removeTarget.value = null;
    removeError.value = '';
    void loadMembers();
  },
  { immediate: true },
);

async function loadMembers(): Promise<void> {
  if (!props.tag) return;
  const seq = ++loadSeq;
  loading.value = true;
  loadError.value = '';
  try {
    const res = await listTagMembers(props.tag.id, {
      page: page.value,
      page_size: pageSize,
      keyword: keyword.value,
      source: source.value,
    });
    if (seq !== loadSeq) return;
    items.value = res.items;
    total.value = res.total;
  } catch (err) {
    if (seq !== loadSeq) return;
    loadError.value = formatTagError(err, '成员列表加载失败');
  } finally {
    if (seq === loadSeq) loading.value = false;
  }
}

function applySearch(): void {
  page.value = 1;
  void loadMembers();
}

function goPage(next: number): void {
  if (loading.value || next < 1 || next > totalPages.value || next === page.value) return;
  page.value = next;
  void loadMembers();
}

function openRemove(m: TagMemberItem): void {
  if (!canAssign.value || !isManualTag.value) return;
  removeError.value = '';
  removeTarget.value = m;
}

async function confirmRemove(reason: string): Promise<void> {
  if (!props.tag || !removeTarget.value || removeLoading.value) return;
  removeLoading.value = true;
  removeError.value = '';
  try {
    await removeTagMember(props.tag.id, removeTarget.value.user_id, reason);
    showToast(`已移除成员 ${removeTarget.value.nickname} 的「${props.tag.name}」标签并记录原因`);
    removeTarget.value = null;
    await loadMembers();
    emit('changed');
  } catch (err) {
    removeError.value = formatTagError(err, '移除成员失败');
  } finally {
    removeLoading.value = false;
  }
}
</script>

<template>
  <Teleport to="body">
    <div v-if="open && tag" class="tg-drawer-mask" data-testid="tag-members-drawer" @click.self="emit('close')">
      <aside class="tg-drawer" role="dialog" aria-modal="true" :aria-label="`标签成员 ${tag.name}`">
        <div class="dialog-head" style="padding:18px 22px 14px;border-bottom:1px solid var(--line)">
          <div>
            <div class="dialog-title">标签成员 · {{ tag.name }} <span class="tg-layer-chip" :class="tagLayerClass(tag.layer)">{{ tagLayerLabel(tag.layer) }}</span></div>
            <div class="dialog-sub">
              当前 {{ total.toLocaleString('en-US') }} 人 · 最近重算 {{ formatBeijingDateTime(tag.last_run_at) }}<span v-if="tag.rule_version"> · 规则版本 v{{ tag.rule_version }}</span> · 手机号仅展示脱敏值
            </div>
          </div>
          <button type="button" class="dialog-close" aria-label="关闭成员抽屉" data-testid="tag-members-close" @click="emit('close')">
            <Icon name="close" :size="12" />
          </button>
        </div>

        <div class="tg-drawer-body">
          <form class="tg-members-filter" @submit.prevent="applySearch">
            <div class="field">
              <label>搜索成员</label>
              <input v-model="keyword" class="input" placeholder="昵称 / 用户 ID（user_no）" data-testid="tag-members-keyword" />
            </div>
            <div class="field">
              <label>来源</label>
              <select v-model="source" class="select" data-testid="tag-members-source">
                <option value="">全部来源</option>
                <option value="auto">自动 auto</option>
                <option value="manual">手动 manual</option>
                <option value="merge">合并 merge</option>
              </select>
            </div>
            <button type="submit" class="btn btn-primary" data-testid="tag-members-search">查询</button>
          </form>

          <div v-if="loadError" class="alert-banner" style="margin:0" data-testid="tag-members-error">
            <Icon name="alert" :size="14" /><div>{{ loadError }}</div>
          </div>

          <div class="card" style="box-shadow:none">
            <div v-if="loading && !items.length" class="card-body" data-testid="tag-members-loading">
              <div v-for="i in 5" :key="i" class="skeleton" style="height:28px;margin-bottom:10px"></div>
            </div>
            <div v-else-if="!items.length && !loadError" class="empty-state" style="padding:32px" data-testid="tag-members-empty">
              <div class="empty-title">暂无匹配成员</div>
              <div class="empty-desc">自动标签由规则重算命中生成；手工标签可由具备 tag:assign 权限的账号打标。</div>
            </div>
            <div v-else class="tbl-wrap">
              <table class="tbl" data-testid="tag-members-table">
                <thead>
                  <tr><th>用户</th><th>脱敏手机号</th><th style="width:100px">来源</th><th style="width:170px">命中时间</th><th style="width:150px">操作</th></tr>
                </thead>
                <tbody>
                  <tr v-for="m in items" :key="m.user_id" :data-user-id="m.user_id" :data-testid="`tag-member-row-${m.user_id}`">
                    <td>
                      <div class="cell-name">{{ m.nickname }}</div>
                      <div class="cell-sub num">{{ m.user_no }}</div>
                    </td>
                    <td class="num" data-testid="tag-member-phone">{{ m.phone_masked }}</td>
                    <td><span :class="tagMemberSourceClass(m.source)" :data-source="m.source">{{ tagMemberSourceLabel(m.source) }}</span></td>
                    <td class="num muted">{{ formatFullTime(m.matched_at) }}</td>
                    <td>
                      <button
                        v-if="canAssign && isManualTag && m.source === 'manual'"
                        type="button"
                        class="btn-link danger"
                        :data-testid="`tag-member-remove-${m.user_id}`"
                        @click="openRemove(m)"
                      >
                        移除
                      </button>
                      <span v-else class="hint">{{ m.source === 'auto' ? '只读（自动）' : m.source === 'merge' ? '只读（合并）' : '无移除权限' }}</span>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
            <div class="u-ledger-foot">
              <span>共 {{ total.toLocaleString('en-US') }} 条 · 第 {{ page }} / {{ totalPages }} 页 · 每页 {{ pageSize }} 条</span>
              <div class="pager-pages">
                <button type="button" class="pg" :disabled="loading || page <= 1" data-testid="tag-members-prev" @click="goPage(page - 1)">‹</button>
                <button type="button" class="pg" :disabled="loading || page >= totalPages" data-testid="tag-members-next" @click="goPage(page + 1)">›</button>
              </div>
            </div>
          </div>
          <div class="field-hint">自动标签成员由规则维护不可人工移除；手工层中手动来源成员可在填写原因后移除。</div>
        </div>

        <div class="dialog-foot">
          <button type="button" class="btn btn-secondary" data-testid="tag-members-footer-close" @click="emit('close')">关闭</button>
        </div>
      </aside>
    </div>
  </Teleport>

  <TagRemoveReasonModal
    :open="Boolean(removeTarget)"
    :target-label="removeTarget ? `${removeTarget.nickname}（${removeTarget.user_no} · ${removeTarget.phone_masked}）移除「${tag?.name || ''}」` : ''"
    :loading="removeLoading"
    :server-error="removeError"
    @close="!removeLoading && (removeTarget = null)"
    @submit="confirmRemove"
  />
</template>
