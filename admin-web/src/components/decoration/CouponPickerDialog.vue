<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import { vFocusTrap } from '../../utils/dialogFocus';
import { marketingApi, type CouponTemplateItem } from '../../api/marketing';
import { marketingErrorMessage } from '../../utils/marketing';
import {
  MAX_COUPONS,
  couponAmountText,
  couponValidityLabel,
  type CouponLookupCard,
} from '../../utils/decoration';

const props = withDefaults(
  defineProps<{
    open: boolean;
    selectedIds?: number[];
    max?: number;
    lookup?: Record<number, CouponLookupCard | undefined>;
  }>(),
  { selectedIds: () => [], max: MAX_COUPONS, lookup: () => ({}) },
);

const emit = defineEmits<{
  close: [];
  confirm: [items: CouponTemplateItem[]];
}>();

const keyword = ref('');
const page = ref(1);
const pageSize = 8;
const total = ref(0);
const items = ref<CouponTemplateItem[]>([]);
const selectedMap = ref<Map<number, CouponTemplateItem>>(new Map());
const loading = ref(false);
const error = ref('');
const limitHint = ref('');

const totalPages = computed(() => Math.max(1, Math.ceil(total.value / pageSize)));
const selectedList = computed(() => [...selectedMap.value.values()]);
const isFull = computed(() => selectedMap.value.size >= props.max);

function placeholder(id: number): CouponTemplateItem {
  const card = props.lookup?.[id];
  return {
    id,
    name: card?.name || '',
    type: card?.type || '',
    amount: card?.amount || 0,
    threshold: card?.threshold || 0,
    valid_type: card?.valid_type || '',
    valid_from: card?.valid_from ?? null,
    valid_to: card?.valid_to ?? null,
    valid_days: card?.valid_days ?? null,
    total_qty: 0,
    issued_qty: 0,
    remaining_qty: 0,
    per_user_limit: 0,
    status: card?.status === 'missing' ? 'missing' : (card?.status || ''),
    state: card?.state || '',
    used_count: 0,
    unused_count: 0,
    expired_count: 0,
    created_at: '',
    updated_at: '',
  };
}

watch(
  () => props.open,
  (open) => {
    if (!open) return;
    keyword.value = '';
    page.value = 1;
    error.value = '';
    limitHint.value = '';
    const map = new Map<number, CouponTemplateItem>();
    for (const raw of props.selectedIds) {
      const id = Number(raw);
      if (!Number.isInteger(id) || id <= 0) continue;
      map.set(id, placeholder(id));
    }
    selectedMap.value = map;
    void load();
    void fillMissingSelected();
  },
);

async function fillMissingSelected(): Promise<void> {
  const missing = [...selectedMap.value.values()].filter((it) => !it.name);
  for (const item of missing) {
    try {
      const detail = await marketingApi.coupon(item.id);
      if (selectedMap.value.has(item.id)) {
        const next = new Map(selectedMap.value);
        next.set(item.id, detail);
        selectedMap.value = next;
      }
    } catch { /* 保留占位，保存时由服务端校验并定位 */ }
  }
}

async function load(): Promise<void> {
  loading.value = true;
  error.value = '';
  try {
    const res = await marketingApi.coupons({
      keyword: keyword.value.trim() || undefined,
      page: page.value,
      page_size: pageSize,
    });
    items.value = res.items;
    total.value = res.total;
    const next = new Map(selectedMap.value);
    for (const it of res.items) {
      if (next.has(it.id)) next.set(it.id, it);
    }
    selectedMap.value = next;
  } catch (err) {
    error.value = marketingErrorMessage(err, '优惠券列表加载失败');
  } finally {
    loading.value = false;
  }
}

function toggle(item: CouponTemplateItem): void {
  limitHint.value = '';
  const next = new Map(selectedMap.value);
  if (next.has(item.id)) {
    next.delete(item.id);
  } else {
    if (next.size >= props.max) {
      limitHint.value = `最多选择 ${props.max} 张券，第 ${props.max + 1} 张不可选（超出返回 400 COUPON_LIMIT）`;
      return;
    }
    next.set(item.id, item);
  }
  selectedMap.value = next;
}

function search(): void {
  page.value = 1;
  void load();
}

function statusLabel(item: CouponTemplateItem): string {
  if (item.status === 'disabled') return '停用';
  if (item.status === 'missing') return '不存在';
  return item.status === 'enabled' ? '启用' : item.status || '—';
}

function stateHint(item: CouponTemplateItem): string {
  if (item.status !== 'enabled') return '';
  if (item.state === 'upcoming') return '未开始';
  if (item.state === 'ended') return '已结束';
  return '';
}
</script>

<template>
  <div v-if="open" class="modal-mask" @click.self="emit('close')">
    <div v-focus-trap="() => emit('close')" class="dialog" style="width:720px" role="dialog" aria-label="选择优惠券" data-testid="coupon-picker-dialog">
      <div class="dialog-head">
        <div>
          <div class="dialog-title">选择优惠券（最多 {{ max }} 张）</div>
          <div class="dialog-sub">引用营销券模板；停用或未联通时小程序端隐藏。已选券以券名卡片回显在区块属性中。</div>
        </div>
        <button type="button" class="dialog-close" aria-label="关闭" @click="emit('close')"><Icon name="close" :size="12" /></button>
      </div>
      <div class="dialog-body">
        <div style="display:flex;gap:8px">
          <input v-model="keyword" class="input" style="flex:1" placeholder="按券名称搜索" data-testid="coupon-picker-keyword" @keyup.enter="search" />
          <button type="button" class="btn btn-secondary" data-testid="coupon-picker-search" @click="search">查询</button>
        </div>

        <div v-if="limitHint || isFull" class="dec-alert dec-alert-warn" style="margin:0" data-testid="coupon-picker-limit">
          {{ limitHint || `已选满 ${max} 张，其余券置灰不可选` }}
        </div>
        <div v-if="error" class="dec-alert dec-alert-error" style="margin:0" data-testid="coupon-picker-error">
          <span style="flex:1">{{ error }}</span>
          <button type="button" class="btn-link" @click="load">重试</button>
        </div>

        <div v-if="loading" class="dec-picker-list">
          <div v-for="i in 4" :key="i" style="padding:12px"><div class="skeleton" style="height:36px"></div></div>
        </div>
        <div v-else-if="!items.length" class="empty-state" data-testid="coupon-picker-empty">未找到符合条件的优惠券模板</div>
        <div v-else class="dec-picker-list" data-testid="coupon-picker-list">
          <div
            v-for="it in items"
            :key="it.id"
            class="dec-picker-row"
            :class="{ 'is-selected': selectedMap.has(it.id), 'is-disabled': !selectedMap.has(it.id) && isFull }"
            :data-coupon-id="it.id"
            :data-selectable="selectedMap.has(it.id) || !isFull ? 'true' : 'false'"
            data-testid="coupon-picker-row"
            @click="toggle(it)"
          >
            <span class="dec-checkbox-box" :class="{ 'is-on': selectedMap.has(it.id) }"><Icon v-if="selectedMap.has(it.id)" name="check" :size="11" /></span>
            <div style="flex:1;min-width:0">
              <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap">
                <span style="font-weight:600;font-size:13px" data-testid="coupon-picker-name">{{ it.name || (it.status === 'missing' ? '券模板已失效' : '未命名券') }}</span>
                <span class="chip" :class="it.status === 'enabled' ? 'chip-green' : 'chip-gray'" data-testid="coupon-picker-status">{{ statusLabel(it) }}</span>
                <span v-if="stateHint(it)" class="chip chip-amber">{{ stateHint(it) }}</span>
              </div>
              <div class="hint num" style="margin-top:3px">#{{ it.id }} · 面额 {{ couponAmountText(it.amount) }} · 门槛 {{ it.threshold > 0 ? `满 ${couponAmountText(it.threshold)} 可用` : '无门槛' }}</div>
              <div class="hint" style="margin-top:2px">有效期：{{ couponValidityLabel(it) }}</div>
            </div>
          </div>
        </div>

        <div style="display:flex;align-items:center;justify-content:space-between;font-size:12px;color:var(--text-2)">
          <span data-testid="coupon-picker-count">已选 {{ selectedList.length }} / {{ max }} 张</span>
          <div style="display:flex;align-items:center;gap:8px">
            <button type="button" class="btn btn-sm btn-secondary" :disabled="page <= 1 || loading" @click="page--; load()">上一页</button>
            <span class="num">{{ page }} / {{ totalPages }}</span>
            <button type="button" class="btn btn-sm btn-secondary" :disabled="page >= totalPages || loading" @click="page++; load()">下一页</button>
          </div>
        </div>
      </div>
      <div class="dialog-foot">
        <button type="button" class="btn btn-secondary" @click="emit('close')">取消</button>
        <button type="button" class="btn btn-primary" data-testid="coupon-picker-confirm" @click="emit('confirm', selectedList)">确认选择（{{ selectedList.length }}）</button>
      </div>
    </div>
  </div>
</template>
