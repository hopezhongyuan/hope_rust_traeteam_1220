<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import Icon from '../Icon.vue';
import type { DecoCouponCard, DecoBlock } from '../../api/decoration';
import { formatPriceRange } from '../../utils/format';
import {
  couponAmountText,
  couponConditionText,
  couponStateChipClass,
  couponStateLabel,
  couponValidityLabel,
  sanitizeRichHtml,
  type CouponLookupCard,
} from '../../utils/decoration';

export interface GoodsDisplayItem {
  id: number;
  name: string;
  main_image_url?: string | null;
  price_min_cents?: number | null;
  price_max_cents?: number | null;
  status?: string;
}

const props = withDefaults(
  defineProps<{
    block: DecoBlock;
    themeColor?: string;
    themeLight?: string;
    themeDark?: string;
    goodsLookup?: Record<number, GoodsDisplayItem>;
    couponLookup?: Record<number, CouponLookupCard | undefined>;
    editorMode?: boolean;
  }>(),
  { themeColor: '#0071E3', themeLight: '#0D85FF', themeDark: '#005DBA', editorMode: false, goodsLookup: () => ({}), couponLookup: () => ({}) },
);

const bannerIndex = ref(0);
watch(
  () => (props.block.props.images || []).length,
  () => { bannerIndex.value = 0; },
);

const p = computed<Record<string, any>>(() => props.block.props || {});

const images = computed<Array<{ url?: string; asset_id?: number }>>(() =>
  Array.isArray(p.value.images) ? p.value.images : [],
);

const bannerHeight = computed(() => {
  const h = Number(p.value.height) || 172;
  return `${Math.min(320, Math.max(80, h))}px`;
});

const goodsItems = computed<GoodsDisplayItem[]>(() => {
  if (Array.isArray(p.value.items) && p.value.items.length) return p.value.items;
  const ids: number[] = Array.isArray(p.value.product_ids) ? p.value.product_ids : [];
  return ids.map((id) => props.goodsLookup[id]).filter((v): v is GoodsDisplayItem => Boolean(v));
});

const visibleGoods = computed(() =>
  goodsItems.value.filter((g) => !g.status || g.status === 'on_sale'),
);

const categoryItems = computed<Array<{ category_id?: number; name?: string; icon_url?: string }>>(() =>
  Array.isArray(p.value.items) ? p.value.items : [],
);

const couponIds = computed<number[]>(() =>
  Array.isArray(p.value.coupon_template_ids) ? p.value.coupon_template_ids : [],
);

// 预览/线上快照由后端 render_blocks 输出 props.coupons；编辑器草稿无 coupons 时用券模板查询缓存补齐券名
const rawCoupons = computed<DecoCouponCard[]>(() => {
  const raw = p.value.coupons;
  if (!Array.isArray(raw)) return [];
  return raw.filter((c): c is DecoCouponCard => Boolean(c && typeof c === 'object' && Number(c.template_id) > 0 && typeof c.name === 'string'));
});

const couponCards = computed<DecoCouponCard[]>(() => {
  if (rawCoupons.value.length) return rawCoupons.value;
  const out: DecoCouponCard[] = [];
  for (const rawId of couponIds.value) {
    const id = Number(rawId);
    const hit = props.couponLookup?.[id];
    if (hit && !hit.missing && hit.name) out.push(hit);
  }
  return out;
});

const unresolvedCouponIds = computed<number[]>(() => {
  if (rawCoupons.value.length) return [];
  const resolved = new Set(couponCards.value.map((c) => Number(c.template_id)));
  const missing = new Set<number>();
  for (const rawId of couponIds.value) {
    const id = Number(rawId);
    if (!resolved.has(id) && Number.isInteger(id) && id > 0) missing.add(id);
  }
  return [...missing];
});

const richHtml = computed(() => sanitizeRichHtml(p.value.html || ''));
const richExtraImages = computed<Array<{ url?: string }>>(() => {
  if (!Array.isArray(p.value.images)) return [];
  return p.value.images.filter((img: { url?: string }) => img?.url && !richHtml.value.includes(img.url));
});

const shouldRender = computed(() => {
  if (props.editorMode) return true;
  switch (props.block.type) {
    case 'banner':
    case 'image':
      return images.value.length > 0;
    case 'goods':
      return visibleGoods.value.length > 0 || (p.value.mode === 'manual' && (p.value.product_ids || []).length > 0);
    case 'category':
      return categoryItems.value.length > 0;
    case 'coupon':
      return couponCards.value.length > 0 || unresolvedCouponIds.value.length > 0;
    case 'notice':
      return String(p.value.text || '').trim().length > 0;
    default:
      return true;
  }
});
</script>

<template>
  <div v-if="shouldRender" class="dec-blk-card" :data-block-type="block.type">
    <!-- 轮播 -->
    <template v-if="block.type === 'banner'">
      <div v-if="images.length" class="dec-blk-banner" :style="{ height: bannerHeight }" data-testid="preview-banner">
        <img v-if="images[bannerIndex]?.url" class="dec-blk-banner-img" :src="images[bannerIndex]?.url" :style="{ height: bannerHeight }" alt="" />
        <div class="dec-blk-banner-bar">
          <span>轮播图 · {{ images.length }} 张 · 间隔 {{ p.interval_seconds || 4 }}s</span>
          <div v-if="images.length > 1" class="dec-blk-banner-dots" data-testid="preview-banner-dots">
            <button
              v-for="(_img, idx) in images"
              :key="idx"
              type="button"
              class="dec-blk-banner-dot"
              :class="{ 'is-active': idx === bannerIndex }"
              :data-active="idx === bannerIndex ? 'true' : 'false'"
              :aria-label="`第 ${idx + 1} 张轮播图`"
              data-testid="preview-banner-dot"
              @click.stop="bannerIndex = idx"
            ></button>
          </div>
        </div>
      </div>
      <div v-else class="dec-blk-placeholder">轮播图区块 · 请通过 05 素材选择器选图（发布至少 1 张）</div>
    </template>

    <!-- 图片 -->
    <template v-else-if="block.type === 'image'">
      <div v-if="images.length" :class="p.layout === 'double' ? 'dec-blk-img-double' : 'dec-blk-img-single'">
        <div v-for="(img, idx) in (p.layout === 'double' ? images.slice(0, 2) : images)" :key="idx" class="dec-blk-img-cell" style="min-height:96px">
          <img v-if="img.url" :src="img.url" alt="" style="max-height:260px" />
        </div>
      </div>
      <div v-else class="dec-blk-placeholder">图片区块（{{ p.layout === 'double' ? '双列' : '单图' }}）· 请选择素材</div>
    </template>

    <!-- 商品列表 -->
    <template v-else-if="block.type === 'goods'">
      <div v-if="visibleGoods.length" class="dec-goods-grid" :style="{ gridTemplateColumns: `repeat(${p.columns === 3 ? 3 : 2}, minmax(0, 1fr))` }" data-testid="preview-goods-grid">
        <div v-for="item in visibleGoods" :key="item.id" class="dec-goods-card" :data-goods-id="item.id">
          <div class="dec-goods-img">
            <img v-if="item.main_image_url" :src="item.main_image_url" alt="" />
            <span v-else>商品图</span>
          </div>
          <div class="dec-goods-body">
            <div class="dec-goods-name">{{ item.name }}</div>
            <div class="dec-goods-price num" :style="{ color: themeColor }">{{ formatPriceRange(item.price_min_cents, item.price_max_cents) }}</div>
          </div>
        </div>
      </div>
      <div v-else class="dec-blk-placeholder">商品列表 · {{ p.mode === 'category' ? `按分类 #${p.category_id || '未选'}` : `手动选品 ${(p.product_ids || []).length} 个` }}（下架商品渲染时跳过）</div>
    </template>

    <!-- 分类导航 -->
    <template v-else-if="block.type === 'category'">
      <div v-if="categoryItems.length" class="dec-cat-row" data-testid="preview-category-row">
        <div v-for="(it, idx) in categoryItems" :key="it.category_id || idx" class="dec-cat-item">
          <div class="dec-cat-ico" :style="{ background: themeLight ? `${themeLight}1A` : '#eaf1fd', color: themeColor }">
            <img v-if="it.icon_url" :src="it.icon_url" alt="" />
            <Icon v-else name="grid" :size="18" />
          </div>
          <span>{{ it.name || `分类 #${it.category_id}` }}</span>
        </div>
      </div>
      <div v-else class="dec-blk-placeholder">分类导航区块 · 请选择 2–10 个分类并配置图标</div>
    </template>

    <!-- 富文本 -->
    <template v-else-if="block.type === 'richtext'">
      <!-- eslint-disable-next-line vue/no-v-html -- 内容经客户端 sanitizeRichHtml 与服务端白名单双层清洗 -->
      <div class="dec-rich" data-testid="preview-richtext" v-html="richHtml"></div>
      <div v-if="richExtraImages.length" class="dec-blk-img-single">
        <img v-for="(img, i) in richExtraImages" :key="i" :src="img.url" alt="" style="width:100%;border-radius:8px;margin-bottom:6px" />
      </div>
    </template>

    <!-- 优惠券：与小程序领券中心券卡同字段同结构（props.coupons） -->
    <template v-else-if="block.type === 'coupon'">
      <div v-if="couponCards.length || unresolvedCouponIds.length" class="dec-coupon-list" data-testid="preview-coupon-list">
        <div
          v-for="card in couponCards"
          :key="card.template_id"
          class="dec-coupon-card"
          :data-coupon-id="card.template_id"
          data-testid="preview-coupon-card"
        >
          <div class="dec-coupon-left">
            <div class="dec-coupon-amt num" data-testid="preview-coupon-amount">{{ couponAmountText(card.amount) }}</div>
            <div class="dec-coupon-cond" data-testid="preview-coupon-condition">{{ couponConditionText(card.threshold) }}</div>
          </div>
          <div class="dec-coupon-main">
            <div class="dec-coupon-name-row">
              <span class="dec-coupon-name" data-testid="preview-coupon-name">{{ card.name || '未命名券' }}</span>
              <span
                v-if="card.state === 'upcoming' || card.state === 'ended'"
                class="chip"
                :class="couponStateChipClass(card.state)"
                data-testid="preview-coupon-state"
              >{{ couponStateLabel(card.state) }}</span>
            </div>
            <div class="dec-coupon-meta num" data-testid="preview-coupon-validity">{{ couponValidityLabel(card) }}</div>
            <div class="dec-coupon-foot">
              <span class="dec-coupon-type">{{ card.type === 'no_threshold' || Number(card.threshold) === 0 ? '无门槛券' : '满减券' }}</span>
              <span class="dec-coupon-btn">领券</span>
            </div>
          </div>
        </div>
        <div
          v-for="cid in unresolvedCouponIds"
          :key="`raw-${cid}`"
          class="dec-coupon-card is-fallback"
          :data-coupon-id="cid"
          data-testid="preview-coupon-card"
        >
          <div class="dec-coupon-left">
            <div class="dec-coupon-amt num">券</div>
            <div class="dec-coupon-cond">优惠券</div>
          </div>
          <div class="dec-coupon-main">
            <div class="dec-coupon-name-row">
              <span class="dec-coupon-name">优惠券</span>
            </div>
            <div class="dec-coupon-meta">引用营销券模板；停用或未联通时小程序端隐藏</div>
            <div class="dec-coupon-foot">
              <span class="dec-coupon-type">券面信息暂不可用</span>
              <span class="dec-coupon-btn">领券</span>
            </div>
          </div>
        </div>
      </div>
      <div v-else class="dec-blk-placeholder">优惠券区块 · 请选择优惠券（最多 6 张）；引用营销券模板；停用或未联通时小程序端隐藏</div>
    </template>

    <!-- 公告 -->
    <template v-else-if="block.type === 'notice'">
      <div v-if="p.text" class="dec-notice" data-testid="preview-notice">
        <Icon name="alert" :size="14" />
        <span class="dec-notice-text" :class="{ 'is-static': p.mode === 'static' }">{{ p.text }}</span>
      </div>
      <div v-else class="dec-blk-placeholder">公告区块 · 请输入公告文字（≤200 字）</div>
    </template>
  </div>
</template>
