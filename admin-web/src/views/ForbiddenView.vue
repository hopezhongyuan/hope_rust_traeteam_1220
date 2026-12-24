<script setup lang="ts">
import { computed } from 'vue';
import Icon from '../components/Icon.vue';
import { navigate, navigateFull, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';

const isInventoryContext = computed(() =>
  Boolean(route.query.perm?.startsWith('inventory:') || route.query.from?.startsWith('/admin/inventory')),
);
const missingPermission = computed(() => route.query.perm || (isInventoryContext.value ? 'inventory:read' : 'product:write'));

const safeFrom = computed(() => {
  const from = route.query.from || '';
  return from.startsWith('/admin/') && !from.startsWith('/admin/403') && from !== '/admin/login' ? from : '';
});

async function switchAccountLogin(defaultTarget: string): Promise<void> {
  await session.logout();
  showToast('已退出当前会话，请登录具备所需权限的账号');
  navigate('/admin/login', { redirect: safeFrom.value || defaultTarget, switch: '1' }, { replace: true });
}

function backHome(): void {
  navigate('/admin/product', {}, { replace: true });
}

function backSource(): void {
  if (safeFrom.value) navigateFull(safeFrom.value, { replace: true });
  else backHome();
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
          {{ route.query.message || '当前角色缺少所需权限码，服务端已拒绝本次操作。' }}
        </p>
        <div class="readonly-line" style="justify-content:space-between;margin-bottom:8px">
          <span>缺失权限码</span>
          <b class="mono" style="color:var(--red)" data-testid="forbidden-perm">{{ missingPermission }}</b>
        </div>
        <div class="readonly-line" style="justify-content:space-between;margin-bottom:8px">
          <span>当前角色</span>
          <b>{{ session.user?.role_name || '未登录' }} · {{ session.user?.name || '—' }}</b>
        </div>
        <div class="readonly-line" style="justify-content:space-between;margin-bottom:8px">
          <span>脱敏手机号</span>
          <b class="mono">{{ session.user?.phone_masked || '—' }}</b>
        </div>
        <div class="readonly-line" style="justify-content:space-between;margin-bottom:8px">
          <span>已授予权限</span>
          <b class="num" style="max-width:360px;overflow:hidden;text-overflow:ellipsis" :title="session.permissions.join(', ')">{{ session.permissions.length ? session.permissions.join(', ') : '无业务权限码' }}</b>
        </div>
        <div v-if="route.query.code" class="readonly-line" style="justify-content:space-between;margin-bottom:12px">
          <span>服务端错误码</span>
          <b class="num">{{ route.query.code }}</b>
        </div>
        <p v-if="route.query.api" class="hint" style="margin:0 0 6px">被拒绝接口：<span class="mono">{{ route.query.api }}</span></p>
        <p class="hint" style="margin:0 0 4px">权限说明：服务端按会话角色实时校验业务权限码（前端隐藏或禁用入口不替代服务端鉴权）；如需该权限，请联系超管调整角色权限后重试。</p>
        <div style="display:flex;gap:10px;justify-content:center;margin-top:22px;flex-wrap:wrap">
          <button type="button" class="btn btn-secondary" data-testid="forbidden-back-workbench" @click="backHome">返回工作台</button>
          <button v-if="safeFrom" type="button" class="btn btn-secondary" @click="backSource">返回来源页</button>
          <button
            v-if="isInventoryContext"
            type="button"
            class="btn btn-primary"
            data-testid="switch-inventory-admin-btn"
            @click="switchAccountLogin('/admin/inventory')"
          >
            切换有权限账号登录
          </button>
          <button
            v-else
            type="button"
            class="btn btn-primary"
            data-testid="switch-operator-btn"
            @click="switchAccountLogin('/admin/product')"
          >
            切换账号登录
          </button>
        </div>
        <p class="hint" style="margin-top:18px">已启用 09 真实会话鉴权：全部后台接口携带 Bearer 令牌，服务端逐接口校验权限码与角色实时变更。</p>
      </div>
    </div>
  </section>
</template>
