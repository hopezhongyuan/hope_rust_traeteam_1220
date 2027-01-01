import type { OperationLogDetail, PermissionNode } from '../api/types';
import { beijingTodayDateStr, formatBeijingDate } from './time';
import { formatFullTime } from './format';

const DAY_MS = 86_400_000;

/** 操作日志默认最近 7 天（含今日），按北京时间自然日计算，不受运行环境本地时区影响。 */
export function defaultLogDateRange(nowMs: number = Date.now()): { from: string; to: string } {
  return {
    from: formatBeijingDate(nowMs - 7 * DAY_MS, ''),
    to: beijingTodayDateStr(nowMs),
  };
}

export const ROLE_WRITE_PERMISSION = 'role:write';
export const PASSWORD_RULE_TEXT = '密码需为 8–20 位，且包含大小写字母与数字';
export const DISABLE_REASON_OPTIONS = ['离职', '岗位调整', '权限回收', '安全事件', '其他'];

/** §5.4 权威业务权限码（32 个，含平台参数只读码，不含 10 个菜单结构码）。 */
export const AUTHORITATIVE_BUSINESS_CODES: string[] = [
  'platform:read',
  'user:write',
  'user:phone:read',
  'user:read',
  'product:write',
  'product:schedule',
  'order:read',
  'order:ship',
  'order:refund',
  'order:aftersale',
  'distribution:read',
  'distribution:config',
  'distribution:manage',
  'distribution:withdraw',
  'asset:read',
  'asset:upload',
  'asset:manage',
  'decoration:read',
  'decoration:edit',
  'decoration:publish',
  'shop:manage',
  'analytics:read',
  'analytics:export',
  'inventory:read',
  'inventory:in',
  'inventory:out',
  'inventory:stocktake',
  'role:write',
  'marketing:read',
  'marketing:config',
  'marketing:coupon',
  'marketing:community',
];

const AUTHORITATIVE_SET = new Set(AUTHORITATIVE_BUSINESS_CODES);

export function isMenuNode(node: PermissionNode): boolean {
  return node.code !== 'platform:read' && (node.type === 'menu' || node.code.endsWith(':menu'));
}

export function passwordChecks(password: string): {
  lengthOk: boolean;
  lowerOk: boolean;
  upperOk: boolean;
  digitOk: boolean;
  valid: boolean;
} {
  const len = [...password].length;
  const lengthOk = len >= 8 && len <= 20;
  const lowerOk = /[a-z]/.test(password);
  const upperOk = /[A-Z]/.test(password);
  const digitOk = /\d/.test(password);
  return { lengthOk, lowerOk, upperOk, digitOk, valid: lengthOk && lowerOk && upperOk && digitOk };
}

export function isValidPhone(phone: string): boolean {
  return /^1[3-9]\d{9}$/.test(phone.trim());
}

/** 在浏览器本地生成满足强度要求的初始密码（提交前由操作人记录，后端不落明文日志）。 */
export function generateStrongPassword(length = 12): string {
  const size = Math.min(20, Math.max(8, length));
  const upper = 'ABCDEFGHJKLMNPQRSTUVWXYZ';
  const lower = 'abcdefghijkmnopqrstuvwxyz';
  const digits = '23456789';
  const all = upper + lower + digits;
  const pick = (pool: string) => {
    const arr = new Uint32Array(1);
    crypto.getRandomValues(arr);
    return pool[arr[0] % pool.length];
  };
  const chars = [pick(upper), pick(lower), pick(digits)];
  while (chars.length < size) chars.push(pick(all));
  for (let i = chars.length - 1; i > 0; i--) {
    const rnd = new Uint32Array(1);
    crypto.getRandomValues(rnd);
    const j = rnd[0] % (i + 1);
    [chars[i], chars[j]] = [chars[j], chars[i]];
  }
  return chars.join('');
}

export function validateAccountFields(
  input: { name: string; phone?: string; password?: string; remark?: string },
  options: { requirePhone: boolean },
): Record<string, string> {
  const errors: Record<string, string> = {};
  const nameLen = [...input.name.trim()].length;
  if (nameLen < 2 || nameLen > 20) errors.name = '姓名需为 2–20 个字';
  if (options.requirePhone && !isValidPhone(input.phone || '')) {
    errors.phone = '请输入 11 位有效手机号（1 开头，第二位 3–9）';
  }
  const remarkLen = [...(input.remark || '').trim()].length;
  if (remarkLen > 100) errors.remark = '备注不能超过 100 字';
  if (input.password !== undefined && input.password !== '' && !passwordChecks(input.password).valid) {
    errors.password = PASSWORD_RULE_TEXT;
  }
  return errors;
}

export function formatCountdown(totalSeconds: number): string {
  const safe = Math.max(0, Math.floor(totalSeconds));
  const mm = String(Math.floor(safe / 60)).padStart(2, '0');
  const ss = String(safe % 60).padStart(2, '0');
  return `${mm}:${ss}`;
}

export function lockRemainingSeconds(lockedUntil: string | null, nowMs = Date.now()): number {
  if (!lockedUntil) return 0;
  const ts = Date.parse(lockedUntil);
  if (Number.isNaN(ts)) return 0;
  return Math.max(0, Math.ceil((ts - nowMs) / 1000));
}

export function isAccountLocked(lockedUntil: string | null, nowMs = Date.now()): boolean {
  return lockRemainingSeconds(lockedUntil, nowMs) > 0;
}

function collectBusinessCodes(node: PermissionNode, out: string[]): void {
  if (!isMenuNode(node)) out.push(node.code);
  for (const child of node.children || []) collectBusinessCodes(child, out);
}

export function allBusinessCodes(tree: PermissionNode[]): string[] {
  const out: string[] = [];
  for (const node of tree) collectBusinessCodes(node, out);
  return [...new Set(out)].sort();
}

export type CheckState = 'checked' | 'indeterminate' | 'unchecked';

export function nodeCheckState(node: PermissionNode, selected: ReadonlySet<string>): CheckState {
  if (!isMenuNode(node)) return selected.has(node.code) ? 'checked' : 'unchecked';
  const codes: string[] = [];
  for (const child of node.children || []) collectBusinessCodes(child, codes);
  const unique = [...new Set(codes)];
  if (unique.length === 0) return 'unchecked';
  const count = unique.filter((code) => selected.has(code)).length;
  if (count === 0) return 'unchecked';
  if (count === unique.length) return 'checked';
  return 'indeterminate';
}

/** 父子联动：勾选菜单带出全部子业务码，取消菜单级联移除子项；菜单结构码不进入提交结果。 */
export function toggleNodeSelection(
  node: PermissionNode,
  checked: boolean,
  current: Iterable<string>,
): string[] {
  const next = new Set(current);
  const codes: string[] = [];
  collectBusinessCodes(node, codes);
  for (const code of codes) {
    if (checked) next.add(code);
    else next.delete(code);
  }
  return [...next].sort();
}

export function selectAllBusiness(tree: PermissionNode[]): string[] {
  return allBusinessCodes(tree);
}

/** 仅提交权限树中真实存在且非菜单结构码的业务权限码（防越权提交清单外码）。 */
export function buildPermissionPayload(selected: Iterable<string>, tree: PermissionNode[]): string[] {
  const valid = new Set(allBusinessCodes(tree));
  const out = new Set<string>();
  for (const code of selected) {
    if (valid.has(code) && AUTHORITATIVE_SET.has(code) && !code.endsWith(':menu')) out.add(code);
  }
  return [...out].sort();
}

export const LOG_MODULE_OPTIONS: Array<{ value: string; label: string }> = [
  { value: 'auth', label: '登录认证' },
  { value: 'settings', label: '系统设置' },
  { value: 'platform', label: '平台参数' },
  { value: 'product', label: '商品管理' },
  { value: 'inventory', label: '库存管理' },
  { value: 'asset', label: '素材中心' },
];

const MODULE_LABELS: Record<string, string> = {
  auth: '登录认证',
  platform: '平台参数',
  settings: '系统设置',
  setting: '设置权限',
  product: '商品',
  inventory: '库存',
  asset: '素材',
  order: '订单',
  user: '用户',
  role: '角色',
};

const ACTION_LABELS: Record<string, string> = {
  'auth.login_success': '登录成功',
  'auth.login_fail': '登录失败',
  'auth.lock': '锁定账号',
  'auth.unlock': '解锁账号',
  'auth.logout': '退出登录',
  'auth.password_change': '修改密码',
  'account.create': '新建子账号',
  'account.update': '编辑子账号',
  'account.disable': '停用子账号',
  'account.enable': '启用子账号',
  'account.reset_password': '重置密码',
  'account.unlock': '解锁账号',
  'account.delete': '删除子账号拦截',
  'role.create': '新建角色',
  'role.update': '编辑角色',
  'role.delete': '删除角色',
  'role.permissions_update': '保存角色权限',
  'platform.config_update': '平台参数保存',
  'platform.config_delete': '平台参数删除',
  config_save: '平台参数保存',
  self_check: '平台参数自检',
  'decoration/theme.save': '保存店铺装修',
  'decoration/theme.publish': '发布店铺装修',
  'decoration/theme.rollback': '回滚店铺装修',
  'decoration/page.save': '保存微页面',
  'decoration/page.delete': '删除微页面',
  'decoration/nav.save': '保存底部导航',
  'page.create': '新建微页面',
  'page.update': '编辑微页面',
  'page.delete': '删除微页面',
  'inventory.release': '释放锁定库存',
  'inventory.lock': '锁定库存',
  'product.create': '新建商品',
  'product.update': '编辑商品',
  'product.delete': '删除商品',
  'product.publish': '上架商品',
  'product.off_sale': '下架商品',
  'product.schedule': '设置定时上下架',
  'order.ship': '订单发货',
  'order.refund': '订单退款',
  'order.cancel': '取消订单',
  'order.remark': '添加订单备注',
  'aftersale.reject': '拒绝售后',
  'aftersale.approve': '同意售后',
  'user.disable': '禁用用户',
  'user.enable': '启用用户',
  'user.tag_assign': '用户打标',
  'tag.create': '新建标签',
  'tag.update': '编辑标签',
  'tag.delete': '删除标签',
  'tag.merge': '合并标签',
  'export.create': '新建导出',
  'export.download': '下载导出文件',
  'asset.upload': '上传素材',
  'asset.delete': '删除素材',
  'asset.rename': '重命名素材',
  'distribution.rule_update': '修改佣金配置',
  'distribution.unbind': '解绑分销关系',
  'distribution.withdraw_approve': '审核提现',
  'distribution.withdraw_payout': '记录提现打款',
  'marketing.coupon_save': '保存优惠券',
  'marketing.coupon_issue': '发放优惠券',
  'marketing.level_save': '保存会员等级',
  'marketing.points_rule_save': '保存积分规则',
  'marketing.exchange_review': '审核社区内容',
};

const FIELD_LABELS: Record<string, string> = {
  last_login_at: '最近登录时间',
  last_login_ip: '最近登录 IP',
  must_change_password: '需修改密码',
  role_name: '角色名称',
  status: '状态',
  remark: '备注',
  name: '名称',
  phone: '手机号',
  password: '密码',
  password_hash: '密码摘要',
  is_enabled: '是否启用',
  permissions: '权限项',
  config_value: '配置值',
  theme_name: '主题名称',
  published_version: '已发布版本',
  stock: '库存',
  price: '价格',
  rule_version: '规则版本',
};

export function moduleLabel(code: string): string {
  return MODULE_LABELS[code] || code || '—';
}

export function actionLabel(action: string): string {
  if (!action) return '—';
  // 未命中的动作码按 S-02 口径回退显示原码，不猜测业务含义。
  return ACTION_LABELS[action] || action;
}

const OBJECT_TYPE_LABELS: Record<string, string> = {
  admin_user: '管理员账号',
  account: '管理员账号',
  role: '角色',
  product: '商品',
  sku: '规格',
  category: '分类',
  order: '订单',
  after_sale: '售后单',
  aftersale: '售后单',
  user: '用户',
  tag: '标签',
  asset: '素材',
  inventory_doc: '库存单据',
  stock_in: '入库单',
  stock_out: '出库单',
  stocktake: '盘点单',
  coupon_template: '优惠券模板',
  coupon: '优惠券',
  level: '会员等级',
  decoration_page: '微页面',
  page: '微页面',
  platform_config: '平台参数',
  withdraw: '提现申请',
  export: '导出任务',
};

export function objectTypeLabel(type: string | null | undefined): string {
  const key = String(type || '').trim();
  if (!key) return '';
  return OBJECT_TYPE_LABELS[key] || '业务对象';
}

/** 操作对象展示：有名称时显示「名称（#ID）」，无名称时回退「对象类型中文名（#ID）」。 */
export function logObjectDisplay(item: {
  object_type?: string | null;
  object_label?: string | null;
  object_id?: string | number | null;
}): string {
  const label = String(item.object_label || '').trim();
  const rawId = item.object_id;
  const id = rawId === null || rawId === undefined || String(rawId).trim() === '' ? '' : String(rawId).trim();
  if (label) return id ? `${label}（#${id}）` : label;
  const typeLabel = objectTypeLabel(item.object_type);
  if (typeLabel) return id ? `${typeLabel}（#${id}）` : typeLabel;
  return '—';
}

export function logFieldLabel(key: string): string {
  return FIELD_LABELS[key] || key;
}

export interface LogDiffRow {
  key: string;
  label: string;
  beforeText: string;
  afterText: string;
  changed: boolean;
  hidden: boolean;
}

function isSensitiveKey(key: string): boolean {
  const lower = key.toLowerCase();
  return ['password', 'secret', 'token', 'hash', 'cipher'].some((word) => lower.includes(word));
}

function displayValue(value: unknown): string {
  if (value === undefined) return '—';
  if (value === null) return '—';
  if (typeof value === 'boolean') return value ? '是' : '否';
  if (typeof value === 'string') {
    if (/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}/.test(value)) {
      const formatted = formatFullTime(value);
      return formatted || value;
    }
    return value.length > 200 ? `${value.slice(0, 200)}…` : value;
  }
  return JSON.stringify(value);
}

function asRecord(value: OperationLogDetail['before_json']): Record<string, unknown> | null {
  if (value && typeof value === 'object' && !Array.isArray(value)) return value as Record<string, unknown>;
  return null;
}

export function logDiffRows(
  before: OperationLogDetail['before_json'],
  after: OperationLogDetail['after_json'],
): LogDiffRow[] {
  const b = asRecord(before);
  const a = asRecord(after);
  if (!b && !a) {
    if (before == null && after == null) return [];
    return [{
      key: 'value',
      label: '变更内容',
      beforeText: displayValue(before),
      afterText: displayValue(after),
      changed: JSON.stringify(before ?? null) !== JSON.stringify(after ?? null),
      hidden: false,
    }];
  }
  const keys = [...new Set([...Object.keys(b || {}), ...Object.keys(a || {})])].sort();
  return keys.map((key) => {
    const hidden = isSensitiveKey(key);
    const bv = b?.[key];
    const av = a?.[key];
    return {
      key,
      label: logFieldLabel(key),
      beforeText: hidden ? '已隐藏' : displayValue(bv),
      afterText: hidden ? '已隐藏' : displayValue(av),
      changed: !hidden && JSON.stringify(bv ?? null) !== JSON.stringify(av ?? null),
      hidden,
    };
  });
}
