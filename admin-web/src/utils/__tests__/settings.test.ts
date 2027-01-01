import { describe, expect, it } from 'vitest';
import type { PermissionNode } from '../../api/types';
import {
  AUTHORITATIVE_BUSINESS_CODES,
  AUTHORITATIVE_PERMISSION_NAMES,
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
  permissionChangeSummary,
  splitPermissionSelection,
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
  it('权威业务码为 35 个（含 platform:read 与用户标签三权限）且与后端名称逐项一致、无菜单结构码 / 清单外码', () => {
    expect(AUTHORITATIVE_BUSINESS_CODES).toHaveLength(35);
    expect(new Set(AUTHORITATIVE_BUSINESS_CODES).size).toBe(35);
    expect(AUTHORITATIVE_BUSINESS_CODES).toContain('platform:read');
    expect(AUTHORITATIVE_BUSINESS_CODES).toContain('user:phone:read');
    expect(AUTHORITATIVE_BUSINESS_CODES).toContain('role:write');
    expect(AUTHORITATIVE_BUSINESS_CODES).toContain('tag:read');
    expect(AUTHORITATIVE_BUSINESS_CODES).toContain('tag:manage');
    expect(AUTHORITATIVE_BUSINESS_CODES).toContain('tag:assign');
    expect(AUTHORITATIVE_PERMISSION_NAMES['tag:read']).toBe('查看标签');
    expect(AUTHORITATIVE_PERMISSION_NAMES['tag:manage']).toBe('管理标签');
    expect(AUTHORITATIVE_PERMISSION_NAMES['tag:assign']).toBe('用户打标');
    expect(Object.keys(AUTHORITATIVE_PERMISSION_NAMES).sort()).toEqual([...AUTHORITATIVE_BUSINESS_CODES].sort());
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
    const split = splitPermissionSelection([...checked, 'product:menu', 'order:export'], tree);
    expect(split.payload).toEqual(['order:read', 'product:schedule', 'product:write']);
    expect(split.unknown).toEqual(['order:export']);
  });

  it('勾选三项（含 tag:assign）→ payload 含三项 → 摘要与实际提交载荷一致', () => {
    const tagTree: PermissionNode[] = [
      ...tree,
      {
        code: 'user:menu',
        name: '用户管理',
        type: 'menu',
        module: 'user',
        children: [
          { code: 'tag:assign', name: '用户打标', type: 'button', module: 'user', children: [] },
          { code: 'tag:manage', name: '管理标签', type: 'button', module: 'user', children: [] },
        ],
      },
      {
        code: 'analytics:menu',
        name: '数据分析',
        type: 'menu',
        module: 'analytics',
        children: [
          { code: 'analytics:export', name: '导出数据', type: 'button', module: 'analytics', children: [] },
        ],
      },
    ];
    const selected = toggleNodeSelection(tagTree.find((n) => n.code === 'user:menu')!, true, []);
    const picked = toggleNodeSelection(tagTree.find((n) => n.code === 'analytics:menu')!, true, selected);
    const before = ['product:write'];
    const summary = permissionChangeSummary(picked, tagTree, before);
    expect(summary.payload).toEqual(['analytics:export', 'tag:assign', 'tag:manage']);
    expect(summary.payload).toHaveLength(3);
    expect(summary.unknown).toEqual([]);
    expect(summary.added).toEqual(['analytics:export', 'tag:assign', 'tag:manage']);
    expect(summary.removed).toEqual(['product:write']);
    expect(summary.added.length).toBe(3);
    expect(summary.added.length).toBe(summary.payload.length);
    expect(summary.added.every((code) => summary.payload.includes(code))).toBe(true);
    expect(buildPermissionPayload(picked, tagTree)).toEqual(summary.payload);
  });

  it('后端 35 个业务权限码的展示名、勾选结果与提交载荷逐项一致', () => {
    const fullTree: PermissionNode[] = [
      {
        code: 'all:menu',
        name: '全部业务权限',
        type: 'menu',
        module: 'all',
        children: Object.entries(AUTHORITATIVE_PERMISSION_NAMES).map(([code, name]) => ({
          code,
          name,
          type: 'button',
          module: 'all',
          children: [],
        })),
      },
    ];
    const selected = toggleNodeSelection(fullTree[0], true, []);
    expect(selected.sort()).toEqual([...AUTHORITATIVE_BUSINESS_CODES].sort());
    const split = splitPermissionSelection(selected, fullTree);
    expect(split.payload).toEqual([...AUTHORITATIVE_BUSINESS_CODES].sort());
    expect(split.unknown).toEqual([]);
    expect(allBusinessCodes(fullTree)).toEqual([...AUTHORITATIVE_BUSINESS_CODES].sort());
  });

  it('操作日志后端动作码补齐中文映射，未命中仍回退原码', () => {
    for (const code of [
      'tag.assign',
      'user.phone_view',
      'inventory.in.submit',
      'inventory.stocktake.recalculate',
      'asset_group.create',
      'ad.create',
      'coupon.grant',
      'level.recalc_finish',
      'exchange_goods.update',
      'community.hide',
      'analytics.role_scopes',
      'export.retry',
      'theme.save',
      'nav.publish',
      'terms.publish',
      'order.aftersale_return_confirm',
      'product.schedule_execute.off_sale',
      'category.move.up',
      'distribution.withdraw_reject',
      'shop.update',
    ]) {
      const label = actionLabel(code);
      expect(label).not.toBe(code);
      expect(label).toMatch(/[\u4e00-\u9fa5]/);
    }
    expect(actionLabel('brand_new.action')).toBe('brand_new.action');
  });

  it('遇到未知码不被静默丢弃：显式进入 unknown，且摘要按实际 payload 计算', () => {
    const exportTree: PermissionNode[] = [
      {
        code: 'analytics:menu',
        name: '数据分析',
        type: 'menu',
        module: 'analytics',
        children: [
          { code: 'analytics:export', name: '导出数据', type: 'button', module: 'analytics', children: [] },
        ],
      },
    ];
    const selected = ['tag:assign', 'future:unknown', 'analytics:export'];
    const summary = permissionChangeSummary(selected, exportTree, []);
    expect(summary.unknown).toEqual(['future:unknown', 'tag:assign']);
    expect(summary.payload).toEqual(['analytics:export']);
    expect(summary.added).toEqual(['analytics:export']);
    expect(summary.added).not.toContain('future:unknown');
    const split = splitPermissionSelection(selected, exportTree);
    expect(split.unknown).toContain('future:unknown');
    expect(split.unknown).toContain('tag:assign');
    expect(split.payload).not.toContain('future:unknown');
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
