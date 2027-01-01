<script setup lang="ts">
import { computed } from 'vue';
import { miniProgramPreviewUrl } from '../../utils/decoration';

const url = computed(() => miniProgramPreviewUrl());
</script>

<template>
  <a
    v-if="url"
    class="btn btn-secondary"
    :href="url"
    target="_blank"
    rel="noopener"
    data-testid="mp-preview-link"
  >看小程序</a>
  <button
    v-else
    type="button"
    class="btn btn-secondary"
    disabled
    title="未配置小程序预览地址，请联系管理员配置"
    data-testid="mp-preview-placeholder"
  >
    看小程序（未配置地址）
  </button>
</template>
