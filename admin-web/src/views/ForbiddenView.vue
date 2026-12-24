<script setup lang="ts">
import { computed } from 'vue';
import Icon from '../components/Icon.vue';
import { navigate, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';

const isInventoryContext = computed(() =>
  Boolean(route.query.perm?.startsWith('inventory:') || route.query.from?.startsWith('/admin/inventory')),
);
const missingPermission = computed(() => route.query.perm || (isInventoryContext.value ? 'inventory:read' : 'product:write'));

function switchToOperator(): void {
  session.setRole('operator');
  showToast('已切换为商品运营（product:write / product:schedule）');
  navigate('list');
}

function switchToInventoryAdmin(): void {
  session.setRole('inventory_admin');
  showToast('已切换为库存管理员（inventory:read / in / out / stocktake）');
  const target = route.query.from;
  if (target && target.startsWith('/admin/inventory')) navigate(target, {}, { replace: true });
  else navigate('/admin/inventory', {}, { replace: true });
}

function backFromForbidden(): void {
  const target = route.query.from;
  if (target && target.startsWith('/admin/')) navigate(target, {}, { replace: true });
  else navigate('/admin/inventory', {}, { replace: true });
}
</script>

<template>
  <section class="page">
    <div class="forbidden-wrap">
      <div class="forbidden-card" data-testid="forbidden-card" :data-permission="missingPermission">
        <div class="empty-icon" style="background:var(--red-soft);color:var(--red)"><Icon name="lock" :size="28" /></div>
        <div class="forbidden-code">403</div>
        <div class="forbidden-title">无权限执行该操作</div>
        <p style="font-size:13px;color:var(--text-2);margin:0 0 18px;line-height:1.6">
          {{ route.query.message || '当前角色缺少所需权限点，服务端已拒绝本次操作。' }}
        </p>
        <div class="readonly-line" style="justify-content:space-between;margin-bottom:8px">
          <span>缺失权限码</span>
          <b class="mono" style="color:var(--red)" data-testid="forbidden-perm">{{ missingPermission }}</b>
        </div>
        <div class="readonly-line" style="justify-content:space-between;margin-bottom:8px">
          <span>当前身份</span>
          <b>{{ session.role.name }} · {{ session.role.roleLabel }}（ID {{ session.role.operatorId }}）</b>
        </div>
        <div class="readonly-line" style="justify-content:space-between;margin-bottom:8px">
          <span>已授予权限</span>
          <b class="num" style="max-width:360px;overflow:hidden;text-overflow:ellipsis" :title="session.role.permissions.join(', ')">{{ session.role.permissions.length ? session.role.permissions.join(', ') : '无权限' }}</b>
        </div>
        <div v-if="route.query.code" class="readonly-line" style="justify-content:space-between;margin-bottom:12px">
          <span>服务端错误码</span>
          <b class="num">{{ route.query.code }}</b>
        </div>
        <p v-if="isInventoryContext" class="hint" style="margin:0 0 4px">权限说明：inventory:read 用于台账、单据与流水查询；inventory:in / inventory:out / inventory:stocktake 分别控制入库、出库、盘点写操作。前端隐藏或禁用入口不替代服务端鉴权。</p>
        <div style="display:flex;gap:10px;justify-content:center;margin-top:22px;flex-wrap:wrap">
          <template v-if="isInventoryContext">
            <button class="btn btn-secondary" @click="navigate('/admin/inventory')">返回库存台账</button>
            <button class="btn btn-secondary" @click="backFromForbidden">返回来源页</button>
            <button class="btn btn-primary" data-testid="switch-inventory-admin-btn" @click="switchToInventoryAdmin">切换为库存管理员身份</button>
          </template>
          <template v-else>
            <button class="btn btn-secondary" @click="navigate('list')">返回商品列表</button>
            <button class="btn btn-primary" data-testid="switch-operator-btn" @click="switchToOperator">切换为商品运营身份</button>
          </template>
        </div>
        <p class="hint" style="margin-top:18px">说明：当前 09 会话未上线，权限由请求头 x-operator-id / x-permissions 注入；服务端逐接口执行 Principal.require 鉴权。</p>
      </div>
    </div>
  </section>
</template>
