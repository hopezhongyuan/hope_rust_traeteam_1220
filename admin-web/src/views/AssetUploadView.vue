<script setup lang="ts">
import Icon from '../components/Icon.vue';
import AssetUploadPanel from '../components/assets/AssetUploadPanel.vue';
import { navigate } from '../router';
</script>

<template>
  <section class="page" data-testid="asset-upload-page">
    <Teleport to="#admin-top-actions" defer>
      <button type="button" class="btn btn-secondary" @click="navigate('/admin/assets')">
          <Icon name="img" :size="14" />返回素材中心
        </button>
    </Teleport>

    <div class="card">
      <div class="card-body">
        <AssetUploadPanel />
      </div>
    </div>
  </section>
</template>
