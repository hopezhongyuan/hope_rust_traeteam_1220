import { describe, expect, it } from 'vitest';
import type { PermissionNode } from '../../api/types';
import {
  AUTHORITATIVE_BUSINESS_CODES,
  actionLabel,
  allBusinessCodes,
  buildPermissionPayload,
  logObjectDisplay,
  formatCountdown,
  generateStrongPassword,
  isAccountLocked,
  isValidPhone,
  lockRemainingSeconds,
  logDiffRows,
  nodeCheckState,
  passwordChecks,
  toggleNodeSelection,
  validateAccountFields,
} from '../settings';

const tree: PermissionNode[] = [
  {
    code: 'product:menu',
    name: '商品管理',
    type: 'menu',
    module: 'product',
    children: [
      { code: 'product:write', name: '编辑商品与 SKU', type: 'button', module: 'product', children: [] },
      { code: 'product:schedule', name: '定时上下架', type: 'button', module: 'product', children: [] },
    ],
  },
  {
    code: 'order:menu',
    name: '订单管理',
    type: 'menu',
    module: 'order',
    children: [
      { code: 'order:read', name: '查看订单', type: 'button', module: 'order', children: [] },
    ],
  },
];

describe('09 权限与密码纯函数', () => {
  it('权威业务码为 32 个（含 platform:read）且无菜单结构码 / 清单外码', () => {
    expect(AUTHORITATIVE_BUSINESS_CODES).toHaveLength(32);
    expect(new Set(AUTHORITATIVE_BUSINESS_CODES).size).toBe(32);
    expect(AUTHORITATIVE_BUSINESS_CODES).toContain('platform:read');
    expect(AUTHORITATIVE_BUSINESS_CODES).toContain('user:phone:read');
    expect(AUTHORITATIVE_BUSINESS_CODES).toContain('role:write');
    expect(AUTHORITATIVE_BUSINESS_CODES).not.toContain('product:menu');
    expect(AUTHORITATIVE_BUSINESS_CODES).not.toContain('inventory:internal');
    expect(AUTHORITATIVE_BUSINESS_CODES).not.toContain('order:export');
  });

  it('密码强度：8–20 位且同时含大小写字母与数字', () => {
    expect(passwordChecks('12345678').valid).toBe(false);
    expect(passwordChecks('abcdefgh1').valid).toBe(false);
    expect(passwordChecks('ABCDEFGH1').valid).toBe(false);
    expect(passwordChecks('Ab1').valid).toBe(false);
    expect(passwordChecks('AdminPass1').valid).toBe(true);
    expect(passwordChecks('A'.repeat(19) + 'a1').valid).toBe(false);
    expect(passwordChecks('Ab1' + 'a'.repeat(17)).valid).toBe(true);
    for (let i = 0; i < 20; i++) {
      expect(passwordChecks(generateStrongPassword(12)).valid).toBe(true);
    }
  });

  it('手机号与账号字段校验', () => {
    expect(isValidPhone('13800001111')).toBe(true);
    expect(isValidPhone('12800001111')).toBe(false);
    expect(isValidPhone('1380000111')).toBe(false);
    const errs = validateAccountFields(
      { name: '王', phone: '123', password: '12345678', remark: 'x'.repeat(101) },
      { requirePhone: true },
    );
    expect(Object.keys(errs).sort()).toEqual(['name', 'password', 'phone', 'remark']);
  });

  it('权限树父子联动：菜单级联子业务码且不提交菜单结构码', () => {
    const menu = tree[0];
    const someSelected = new Set(['product:write']);
    expect(nodeCheckState(menu, someSelected)).toBe('indeterminate');
    expect(nodeCheckState(menu, new Set(['product:write', 'product:schedule']))).toBe('checked');
    expect(nodeCheckState(menu, new Set())).toBe('unchecked');

    const checked = toggleNodeSelection(menu, true, ['order:read']);
    expect(checked).toEqual(['order:read', 'product:schedule', 'product:write']);
    const unchecked = toggleNodeSelection(menu, false, checked);
    expect(unchecked).toEqual(['order:read']);

    const single = toggleNodeSelection(tree[1].children[0], false, checked);
    expect(single).toEqual(['product:schedule', 'product:write']);

    const payload = buildPermissionPayload([...checked, 'product:menu', 'order:export'], tree);
    expect(payload).toEqual(['order:read', 'product:schedule', 'product:write']);
    expect(allBusinessCodes(tree)).toEqual(['order:read', 'product:schedule', 'product:write']);
  });

  it('platform:read 虽为菜单型种子但参与子账号鉴权，可勾选与提交', () => {
    const platformNode: PermissionNode = { code: 'platform:read', name: '平台参数', type: 'menu', module: 'platform', children: [] };
    const settingMenu: PermissionNode = {
      code: 'setting:menu',
      name: '设置',
      type: 'menu',
      module: 'settings',
      children: [platformNode, tree[0].children[0]],
    };
    const checked = toggleNodeSelection(settingMenu, true, []);
    expect(checked).toContain('platform:read');
    expect(checked).toContain('product:write');
    expect(nodeCheckState(platformNode, new Set(['platform:read']))).toBe('checked');
    expect(allBusinessCodes([settingMenu])).toEqual(['platform:read', 'product:write']);
    expect(buildPermissionPayload(checked, [settingMenu])).toEqual(['platform:read', 'product:write']);
    expect(toggleNodeSelection(platformNode, false, checked)).toEqual(['product:write']);
  });

  it('锁定倒计时与只追加日志差异脱敏', () => {
    expect(formatCountdown(900)).toBe('15:00');
    expect(formatCountdown(65)).toBe('01:05');
    const now = Date.parse('2026-12-24T12:00:00Z');
    const future = new Date(now + 120_000).toISOString();
    expect(lockRemainingSeconds(future, now)).toBe(120);
    expect(isAccountLocked(future, now)).toBe(true);
    expect(isAccountLocked('2026-12-24T11:59:00Z', now)).toBe(false);

    const rows = logDiffRows({ role_name: '商品运营', password_hash: 'abc' }, { role_name: '只读审计', password_hash: 'def' });
    expect(rows.find((r) => r.key === 'password_hash')?.beforeText).toBe('已隐藏');
    expect(rows.find((r) => r.key === 'role_name')).toMatchObject({ beforeText: '商品运营', afterText: '只读审计', changed: true });
  });

  it('操作日志对象显示「名称（#ID）」，动作码未命中回退原码，不猜测业务含义', () => {
    expect(logObjectDisplay({ object_type: 'role', object_label: '商品运营', object_id: '3' })).toBe('商品运营（#3）');
    expect(logObjectDisplay({ object_type: 'role', object_label: null, object_id: 3 })).toBe('角色（#3）');
    expect(logObjectDisplay({ object_type: 'unknown_type', object_label: '', object_id: null })).toBe('业务对象');
    expect(actionLabel('role.permissions_update')).toBe('保存角色权限');
    expect(actionLabel('custom:unknown.action')).toBe('custom:unknown.action');
    expect(actionLabel('custom:unknown.action')).not.toMatch(/[\u4e00-\u9fa5]/);
  });
});
