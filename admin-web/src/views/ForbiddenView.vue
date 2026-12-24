<script setup lang="ts">
import Icon from '../components/Icon.vue';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';

function switchToOperator(): void {
  session.setRole('operator');
  showToast('已切换为商品运营（product:write / product:schedule）');
  navigate('list');
}
</script>

<template>
  <section class="page">
    <div class="forbidden-wrap">
      <div class="forbidden-card" data-testid="forbidden-card">
        <div class="empty-icon" style="background:var(--red-soft);color:var(--red)"><Icon name="lock" :size="28" /></div>
        <div class="forbidden-code">403</div>
        <div class="forbidden-title">无权限执行该操作</div>
        <p style="font-size:13px;color:var(--text-2);margin:0 0 18px;line-height:1.6">
          {{ route.query.message || '当前角色缺少所需权限点，服务端已拒绝本次写操作并记录鉴权日志。' }}
        </p>
        <div class="readonly-line" style="justify-content:space-between;margin-bottom:8px">
          <span>当前身份</span>
          <b>{{ session.role.name }} · {{ session.role.roleLabel }}（ID {{ session.role.operatorId }}）</b>
        </div>
        <div class="readonly-line" style="justify-content:space-between;margin-bottom:8px">
          <span>已授予权限</span>
          <b class="num">{{ session.role.permissions.length ? session.role.permissions.join(', ') : '无写权限（仅只读）' }}</b>
        </div>
        <div v-if="route.query.code" class="readonly-line" style="justify-content:space-between;margin-bottom:20px">
          <span>服务端错误码</span>
          <b class="num">{{ route.query.code }}</b>
        </div>
        <div style="display:flex;gap:10px;justify-content:center;margin-top:22px">
          <button class="btn btn-secondary" @click="navigate('list')">返回商品列表</button>
          <button class="btn btn-primary" data-testid="switch-operator-btn" @click="switchToOperator">切换为商品运营身份</button>
        </div>
        <p class="hint" style="margin-top:18px">说明：当前 09 会话未上线，权限由请求头 x-operator-id / x-permissions 注入；服务端逐接口执行 Principal.require 鉴权。</p>
      </div>
    </div>
  </section>
</template>
