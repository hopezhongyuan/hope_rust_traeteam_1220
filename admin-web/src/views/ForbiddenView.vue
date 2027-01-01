<script setup lang="ts">
import { computed } from 'vue';
import Icon from '../components/Icon.vue';
import { navigate, navigateFull, route } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';
import { resolveForbiddenHomeTarget, resolveForbiddenSourceTarget } from '../utils/analytics';

const isInventoryContext = computed(() =>
  Boolean(route.query.perm?.startsWith('inventory:') || route.query.from?.startsWith('/admin/inventory')),
);
const missingPermission = computed(() => route.query.perm || (isInventoryContext.value ? 'inventory:read' : 'product:write'));
const isAnalyticsContext = computed(() =>
  Boolean(route.query.perm?.startsWith('analytics:') || route.query.from?.startsWith('/admin/analytics') || route.query.api?.startsWith('/admin/analytics')),
);
const isExportDenied = computed(() => route.query.perm === 'analytics:export' && isAnalyticsContext.value);
const backHomeTarget = computed(() => resolveForbiddenHomeTarget({
  isAnalyticsContext: isAnalyticsContext.value,
  canAnalyticsRead: session.hasPermission('analytics:read'),
}));

const safeFrom = computed(() =>
  resolveForbiddenSourceTarget({
    from: route.query.from || '',
    isAnalyticsContext: isAnalyticsContext.value,
    canAnalyticsRead: session.hasPermission('analytics:read'),
    isExportDenied: isExportDenied.value,
  }),
);

async function switchAccountLogin(defaultTarget: string): Promise<void> {
  await session.logout();
  showToast('已退出当前会话，请登录具备所需权限的账号');
  navigate('/admin/login', { redirect: safeFrom.value || defaultTarget, switch: '1' }, { replace: true });
}

function backHome(): void {
  if (backHomeTarget.value) navigate(backHomeTarget.value, {}, { replace: true });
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
          {{ route.query.message || '当前账号没有执行该操作的权限。' }}
        </p>
        <div class="readonly-line" style="justify-content:space-between;margin-bottom:8px">
          <span>当前角色</span>
          <b>{{ session.user?.role_name || '未登录' }} · {{ session.user?.name || '—' }}</b>
        </div>
        <div class="readonly-line" style="justify-content:space-between;margin-bottom:8px">
          <span>脱敏手机号</span>
          <b class="mono">{{ session.user?.phone_masked || '—' }}</b>
        </div>
        <details v-if="session.isSuperAdmin" class="tech-details" style="text-align:left;margin-bottom:12px" data-testid="forbidden-tech-details">
          <summary>技术详情</summary>
          <div class="tech-details-body">
            <div class="readonly-line" style="justify-content:space-between">
              <span>缺失权限码</span>
              <b class="mono" style="color:var(--red)" data-testid="forbidden-perm">{{ missingPermission }}</b>
            </div>
            <div class="readonly-line" style="justify-content:space-between">
              <span>已授予权限</span>
              <b class="num" style="max-width:360px;overflow:hidden;text-overflow:ellipsis" :title="session.permissions.join(', ')">{{ session.permissions.length ? session.permissions.join(', ') : '无业务权限码' }}</b>
            </div>
            <div v-if="route.query.code" class="readonly-line" style="justify-content:space-between">
              <span>服务端错误码</span>
              <b class="num">{{ route.query.code }}</b>
            </div>
            <p v-if="route.query.api" class="hint" style="margin:0">被拒绝接口：<span class="mono">{{ route.query.api }}</span></p>
          </div>
        </details>
        <div v-if="route.query.perm?.startsWith('analytics:')" class="an-banner an-banner-info" style="margin:0 0 12px;text-align:left" data-testid="forbidden-apply-hint">
          <Icon name="info" :size="15" />
          <div v-if="isExportDenied">
            申请权限说明：导出中心的数据列表、创建任务与下载均需导出权限。请向超级管理员申请在「设置 → 角色与权限」为当前角色开通导出权限后重试。
          </div>
          <div v-else>申请权限说明：请向超级管理员申请在「设置 → 角色与权限」为当前角色开通数据分析查看权限后重试。</div>
        </div>
        <p class="hint" style="margin:0 0 4px">权限说明：如仍需访问该页面，请联系超级管理员调整角色权限后重试。</p>
        <div style="display:flex;gap:10px;justify-content:center;margin-top:22px;flex-wrap:wrap">
          <button v-if="backHomeTarget" type="button" class="btn btn-secondary" data-testid="forbidden-back-workbench" @click="backHome">{{ isAnalyticsContext ? '返回数据总览' : '返回工作台' }}</button>
          <button v-if="safeFrom" type="button" class="btn btn-secondary" data-testid="forbidden-back-source" @click="backSource">返回来源页</button>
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
            @click="switchAccountLogin(isAnalyticsContext ? '/admin/analytics/overview' : '/admin/product')"
          >
            切换账号登录
          </button>
        </div>
        <p class="hint" style="margin-top:18px">账号权限由超级管理员在「设置 → 角色与权限」中配置，调整后下一次操作即生效。</p>
      </div>
    </div>
  </section>
</template>
