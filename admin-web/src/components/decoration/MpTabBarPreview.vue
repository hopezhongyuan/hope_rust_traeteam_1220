<script setup lang="ts">
import { computed } from 'vue';
import Icon from '../Icon.vue';
import { buildPreviewTabItems } from '../../utils/decoration';

const props = withDefaults(defineProps<{
  nav?: { items?: Record<string, any>[]; fallback?: boolean } | null;
  pageId?: number | null;
  isHome?: boolean;
  cartBadgeText?: string;
  testid?: string;
  itemTestid?: string;
}>(), {
  nav: null,
  pageId: null,
  isHome: true,
  cartBadgeText: '',
  testid: 'preview-tabbar',
  itemTestid: 'preview-tab-item',
});

const items = computed(() => buildPreviewTabItems(props.nav, props.pageId, props.isHome));
</script>

<template>
  <div class="mtab" :data-testid="testid">
    <div
      v-for="n in items"
      :key="n.key"
      class="mtab-item"
      :class="{ 'is-active': n.active }"
      :data-nav-type="n.navType"
      :data-active="n.active"
      :data-testid="itemTestid"
    >
      <div class="mtab-ico-wrap">
        <img v-if="n.iconUrl" class="mtab-icon" :src="n.iconUrl" alt="" />
        <Icon v-else :name="n.iconName" :size="21" class="mtab-icon" />
        <span v-if="n.navType === 'cart' && cartBadgeText" class="mtab-preview-badge">{{ cartBadgeText }}</span>
      </div>
      <span>{{ n.text }}</span>
    </div>
  </div>
</template>
