import { computed, reactive } from 'vue';

export interface RolePreset {
  key: string;
  operatorId: number;
  name: string;
  roleLabel: string;
  avatar: string;
  permissions: string[];
}

export const ROLE_PRESETS: RolePreset[] = [
  {
    key: 'operator',
    operatorId: 1001,
    name: '林一',
    roleLabel: '运营 · 商品/素材/库存',
    avatar: '林',
    permissions: [
      'product:write',
      'product:schedule',
      'inventory:read',
      'inventory:in',
      'inventory:out',
      'inventory:stocktake',
      'asset:read',
      'asset:upload',
      'asset:manage',
    ],
  },
  {
    key: 'asset_readonly',
    operatorId: 1004,
    name: '许知',
    roleLabel: '素材只读 · asset:read',
    avatar: '许',
    permissions: ['asset:read'],
  },
  {
    key: 'asset_uploader',
    operatorId: 1005,
    name: '陈屿',
    roleLabel: '素材上传 · read/upload',
    avatar: '陈',
    permissions: ['asset:read', 'asset:upload'],
  },
  {
    key: 'viewer',
    operatorId: 1002,
    name: '陈客服',
    roleLabel: '客服 · 无写权限',
    avatar: '陈',
    permissions: [],
  },
  {
    key: 'schedule_only',
    operatorId: 1003,
    name: '周排期',
    roleLabel: '排期专员',
    avatar: '周',
    permissions: ['product:schedule'],
  },
  {
    key: 'inventory_admin',
    operatorId: 1011,
    name: '赵库管',
    roleLabel: '库存管理员',
    avatar: '赵',
    permissions: ['inventory:read', 'inventory:in', 'inventory:out', 'inventory:stocktake'],
  },
  {
    key: 'inventory_readonly',
    operatorId: 1012,
    name: '钱审计',
    roleLabel: '库存只读',
    avatar: '钱',
    permissions: ['inventory:read'],
  },
  {
    key: 'inventory_out_only',
    operatorId: 1013,
    name: '孙出库',
    roleLabel: '出库专员',
    avatar: '孙',
    permissions: ['inventory:read', 'inventory:out'],
  },
];

const STORAGE_KEY = 'hope.admin.role';

function initialRoleKey(): string {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved && ROLE_PRESETS.some((r) => r.key === saved)) return saved;
  } catch {
    // ignore storage failures
  }
  return 'operator';
}

const baseState = reactive({
  roleKey: initialRoleKey(),
  role: ROLE_PRESETS.find((r) => r.key === initialRoleKey()) || ROLE_PRESETS[0],
});

export const session = Object.assign(baseState, {
  canWrite: computed(() => baseState.role.permissions.includes('product:write')),
  canSchedule: computed(() => baseState.role.permissions.includes('product:schedule')),
  canInventoryRead: computed(() => baseState.role.permissions.includes('inventory:read')),
  canInventoryIn: computed(() => baseState.role.permissions.includes('inventory:in')),
  canInventoryOut: computed(() => baseState.role.permissions.includes('inventory:out')),
  canInventoryStocktake: computed(() => baseState.role.permissions.includes('inventory:stocktake')),
  canAssetRead: computed(() => baseState.role.permissions.includes('asset:read')),
  canAssetUpload: computed(() => baseState.role.permissions.includes('asset:upload')),
  canAssetManage: computed(() => baseState.role.permissions.includes('asset:manage')),
  hasPermission(permission: string): boolean {
    return baseState.role.permissions.includes(permission);
  },
  setRole(key: string): void {
    const found = ROLE_PRESETS.find((r) => r.key === key);
    if (!found) return;
    baseState.roleKey = found.key;
    baseState.role = found;
    try {
      localStorage.setItem(STORAGE_KEY, found.key);
    } catch {
      // ignore storage failures
    }
  },
});

export function authHeaders(): Record<string, string> {
  return {
    'x-operator-id': String(session.role.operatorId),
    'x-permissions': session.role.permissions.join(','),
  };
}
