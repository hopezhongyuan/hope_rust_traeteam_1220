<script setup lang="ts">
import Icon from '../components/Icon.vue';
import AssetUploadPanel from '../components/assets/AssetUploadPanel.vue';
import { navigate } from '../router';
</script>

<template>
  <section class="page" data-testid="asset-upload-page">
    <div class="page-head">
      <div>
        <h2 class="page-title">上传素材</h2>
        <p class="page-sub">浏览器直传 OSS，服务端只做 MIME、字节数与宽高复核；校验通过即入库，失败不产生素材记录。</p>
      </div>
      <div class="page-actions">
        <button type="button" class="btn btn-secondary" @click="navigate('/admin/assets')">
          <Icon name="img" :size="14" />返回素材中心
        </button>
      </div>
    </div>

    <div class="card">
      <div class="card-body">
        <AssetUploadPanel />
      </div>
    </div>
  </section>
</template>
