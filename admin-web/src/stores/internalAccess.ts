import { reactive } from 'vue';
import { session } from './session';

/**
 * 内部验收入口（走查 G-01 / A-02 / I-01）：
 * 默认关闭，仅超级管理员可在侧边栏显式开启；不持久化，刷新页面或退出登录后回到默认隐藏。
 */
export const internalAccessState = reactive({
  enabled: false,
});

export function isSuperAdminNow(): boolean {
  return Boolean(session.isSuperAdmin);
}

export function setInternalAccess(enabled: boolean): void {
  internalAccessState.enabled = Boolean(enabled) && isSuperAdminNow();
}

export function toggleInternalAccess(): void {
  setInternalAccess(!internalAccessState.enabled);
}

export function resetInternalAccess(): void {
  internalAccessState.enabled = false;
}

/** 内部验收工具（验收页、探测/越权/幂等验证按钮）是否可见：仅超级管理员且显式开启。 */
export function internalToolsVisible(): boolean {
  return isSuperAdminNow() && internalAccessState.enabled;
}
