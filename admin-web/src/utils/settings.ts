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

/** 后端权威业务权限码（35 个，含平台参数只读码，不含 10 个菜单结构码），与 crates/domain/src/settings.rs PERMISSION_CATALOG 逐项一致。 */
export const AUTHORITATIVE_BUSINESS_CODES: string[] = [
  'platform:read',
  'user:write',
  'user:phone:read',
  'user:read',
  'tag:read',
  'tag:manage',
  'tag:assign',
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

/** 权威业务权限码中文名，与后端 PERMISSION_CATALOG 的 name 字段一致（仅用于校验/技术详情，不覆盖接口返回名称）。 */
export const AUTHORITATIVE_PERMISSION_NAMES: Record<string, string> = {
  'platform:read': '平台参数',
  'user:write': '禁用 / 启用用户',
  'user:phone:read': '查看完整手机号',
  'user:read': '查看用户',
  'tag:read': '查看标签',
  'tag:manage': '管理标签',
  'tag:assign': '用户打标',
  'product:write': '编辑商品与 SKU',
  'product:schedule': '定时上下架',
  'order:read': '查看订单',
  'order:ship': '订单发货',
  'order:refund': '订单退款',
  'order:aftersale': '售后处理',
  'distribution:read': '查看分销',
  'distribution:config': '分销配置',
  'distribution:manage': '分销员管理',
  'distribution:withdraw': '提现审核',
  'asset:read': '查看素材',
  'asset:upload': '上传素材',
  'asset:manage': '管理素材',
  'decoration:read': '查看装修',
  'decoration:edit': '编辑草稿',
  'decoration:publish': '发布与回滚',
  'shop:manage': '店铺信息与条款',
  'analytics:read': '查看数据',
  'analytics:export': '导出数据',
  'inventory:read': '查看库存',
  'inventory:in': '入库管理',
  'inventory:out': '出库管理',
  'inventory:stocktake': '盘点',
  'role:write': '角色与权限',
  'marketing:read': '查看营销',
  'marketing:config': '营销配置',
  'marketing:coupon': '优惠券管理',
  'marketing:community': '社群营销',
};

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

export interface PermissionSelectionSplit {
  /** 实际会提交给后端的业务权限码（权限树存在且在权威清单内）。 */
  payload: string[];
  /** 清单外或权限树中不存在的未识别权限码（显式暴露，不静默丢弃）。 */
  unknown: string[];
}

function collectMenuCodes(nodes: PermissionNode[], out: Set<string>): void {
  for (const node of nodes) {
    if (isMenuNode(node)) out.add(node.code);
    if (node.children?.length) collectMenuCodes(node.children, out);
  }
}

/** 拆分勾选结果：菜单结构码忽略；合法业务码进入 payload；其余进入 unknown 显式暴露。 */
export function splitPermissionSelection(
  selected: Iterable<string>,
  tree: PermissionNode[],
): PermissionSelectionSplit {
  const valid = new Set(allBusinessCodes(tree));
  const menuCodes = new Set<string>();
  collectMenuCodes(tree, menuCodes);
  const payload = new Set<string>();
  const unknown = new Set<string>();
  for (const code of selected) {
    if (!code) continue;
    if (menuCodes.has(code) || (code.endsWith(':menu') && code !== 'platform:read')) continue;
    if (valid.has(code) && AUTHORITATIVE_SET.has(code)) payload.add(code);
    else unknown.add(code);
  }
  return { payload: [...payload].sort(), unknown: [...unknown].sort() };
}

/** 仅提交权限树中真实存在且非菜单结构码的业务权限码（防越权提交清单外码）。 */
export function buildPermissionPayload(selected: Iterable<string>, tree: PermissionNode[]): string[] {
  return splitPermissionSelection(selected, tree).payload;
}

export interface PermissionChangeSummary {
  /** 实际提交载荷，摘要新增/移除均按该载荷计算。 */
  payload: string[];
  added: string[];
  removed: string[];
  unknown: string[];
}

/** 按实际提交载荷计算变更摘要；未知权限码单列，确保摘要与请求体一致。 */
export function permissionChangeSummary(
  selected: Iterable<string>,
  tree: PermissionNode[],
  beforeCodes: Iterable<string>,
): PermissionChangeSummary {
  const { payload, unknown } = splitPermissionSelection(selected, tree);
  const before = new Set(beforeCodes);
  const now = new Set(payload);
  return {
    payload,
    added: payload.filter((code) => !before.has(code)),
    removed: [...before].filter((code) => !now.has(code)).sort(),
    unknown,
  };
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
  // 登录认证与系统设置
  'auth.login_success': '登录成功',
  'auth.login_fail': '登录失败',
  'auth.lock': '锁定账号',
  'auth.unlock': '解锁账号',
  'auth.logout': '退出登录',
  'auth.password_change': '修改密码',
  'auth.self_reset': '自助重置密码',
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
  'platform.config_update': '保存平台参数',
  'platform.config_delete': '移除库内覆盖值',
  // 店铺装修与条款
  'theme.save': '保存店铺装修',
  'page.create': '新建微页面',
  'page.update': '编辑微页面',
  'page.delete': '删除微页面',
  'page.offline': '下线微页面',
  'page.publish': '发布微页面',
  'page.rollback': '回滚微页面',
  'nav.save': '保存底部导航',
  'nav.publish': '发布底部导航',
  'shop.update': '更新店铺信息',
  'terms.publish': '发布服务条款',
  // 用户与标签
  'user.disable': '禁用用户',
  'user.enable': '启用用户',
  'user.phone_view': '查看完整手机号',
  'tag.create': '新建标签',
  'tag.read': '查看标签',
  'tag.update': '编辑标签',
  'tag.disable': '停用标签',
  'tag.enable': '启用标签',
  'tag.delete': '删除标签',
  'tag.merge': '合并标签',
  'tag.assign': '用户打标',
  'tag.revoke': '撤销用户标签',
  'tag.recalculate': '重算标签人数',
  // 商品与分类
  'product.create': '新建商品',
  'product.update': '编辑商品',
  'product.delete': '删除商品',
  'product.publish': '上架商品',
  'product.off_sale': '下架商品',
  'product.update_purchase_limit': '修改限购数量',
  'product.generate_sku_codes': '生成规格编码',
  'product.batch_publish': '批量上架商品',
  'product.batch_off_sale': '批量下架商品',
  'product.batch_schedule.on_sale': '批量设置定时上架',
  'product.batch_schedule.off_sale': '批量设置定时下架',
  'product.batch_schedule.cancel': '批量取消定时上下架',
  'product.schedule.on_sale': '设置定时上架',
  'product.schedule.off_sale': '设置定时下架',
  'product.schedule.cancel': '取消定时上下架',
  'product.schedule_execute.on_sale': '执行定时上架',
  'product.schedule_execute.off_sale': '执行定时下架',
  'product.schedule_failed.on_sale': '定时上架失败',
  'product.schedule_failed.off_sale': '定时下架失败',
  'category.create': '新建分类',
  'category.update': '编辑分类',
  'category.delete': '删除分类',
  'category.move.up': '分类上移',
  'category.move.down': '分类下移',
  // 订单与售后
  'order.ship': '订单发货',
  'order.tracking_update': '更新物流单号',
  'order.remark': '添加订单备注',
  'order.cancel': '取消订单',
  'order.aftersale_approve': '同意售后',
  'order.aftersale_reject': '拒绝售后',
  'order.aftersale_return_confirm': '确认退货收货',
  // 库存
  'inventory.in.create': '新建入库单',
  'inventory.in.update': '编辑入库单',
  'inventory.in.delete': '删除入库单',
  'inventory.in.submit': '提交入库单',
  'inventory.out.create': '新建出库单',
  'inventory.out.update': '编辑出库单',
  'inventory.out.delete': '删除出库单',
  'inventory.out.submit': '提交出库单',
  'inventory.stocktake.create': '新建盘点单',
  'inventory.stocktake.update': '编辑盘点单',
  'inventory.stocktake.recalculate': '重算盘点差异',
  'inventory.stocktake.submit': '提交盘点单',
  'inventory.stocktake.delete': '删除盘点单',
  'inventory.lock': '锁定库存',
  'inventory.deduct': '扣减库存',
  'inventory.release': '释放锁定库存',
  'inventory.initial_stock': '初始化期初库存',
  // 素材
  'asset_group.create': '新建素材分组',
  'asset_group.update': '编辑素材分组',
  'asset_group.delete': '删除素材分组',
  'asset.upload': '上传素材',
  'asset.update': '编辑素材',
  'asset.move': '移动素材',
  'asset.delete': '删除素材',
  'asset.restore': '恢复素材',
  'asset.purge': '彻底清理素材',
  // 分销
  'distribution.rule_update': '修改佣金配置',
  'distribution.rule_batch_update': '批量修改佣金配置',
  'distribution.distributor_enable': '启用分销员',
  'distribution.distributor_disable': '停用分销员',
  'distribution.distributor_unbind': '解绑分销关系',
  'distribution.withdraw_apply': '提交提现申请',
  'distribution.withdraw_approve': '审核通过提现',
  'distribution.withdraw_reject': '拒绝提现',
  'distribution.withdraw_payout': '记录提现打款',
  'distribution.withdraw_payout_fail': '记录提现打款失败',
  // 营销
  'ad.create': '新建广告',
  'ad.update': '编辑广告',
  'ad.enable': '启用广告',
  'ad.disable': '停用广告',
  'ad.list': '查看广告列表',
  'coupon.create': '新建优惠券',
  'coupon.update': '编辑优惠券',
  'coupon.enable': '启用优惠券',
  'coupon.disable': '停用优惠券',
  'coupon.grant': '发放优惠券',
  'coupon.list': '查看优惠券列表',
  'coupon.read': '查看优惠券详情',
  'coupon_grant.list': '查看发券记录',
  'level.create': '新建会员等级',
  'level.update': '编辑会员等级',
  'level.list': '查看会员等级列表',
  'level.recalc_trigger': '触发成长值重算',
  'level.recalc_finish': '成长值重算完成',
  'level.recalc_read': '查看成长值重算进度',
  'level.recalc_retry': '重试成长值重算',
  'point_rule.read': '查看积分规则',
  'point_rule.update': '保存积分规则',
  'exchange_goods.create': '新建兑换商品',
  'exchange_goods.update': '编辑兑换商品',
  'exchange_goods.list': '查看兑换商品列表',
  'exchange_goods.products': '查看可兑换商品',
  'exchange_goods.skus': '查看可兑换规格',
  'exchange_order.list': '查看兑换记录',
  'community.list': '查看社区内容列表',
  'community.read': '查看社区内容详情',
  'community.approve': '通过社区内容审核',
  'community.reject': '拒绝社区内容审核',
  'community.hide': '隐藏社区内容',
  // 数据分析与导出
  'analytics.overview': '查看经营总览',
  'analytics.meta': '查看指标口径',
  'analytics.goods': '查看商品分析',
  'analytics.category': '查看分类分析',
  'analytics.distributors': '查看分销分析',
  'analytics.users': '查看用户分析',
  'analytics.exports': '查看导出任务',
  'analytics.export.create': '创建导出任务',
  'analytics.export.retry': '重试导出任务',
  'analytics.export.download': '下载导出文件',
  'analytics.role_scopes': '查看角色数据范围',
  'analytics.scope_change': '修改角色数据范围',
  'export.create': '新建导出任务',
  'export.retry': '重试导出任务',
  'export.download': '下载导出文件',
  'export.download_url': '获取导出下载链接',
  // 兼容历史别名
  'platform.config_save': '保存平台参数',
  'order.refund': '订单退款',
  'aftersale.reject': '拒绝售后',
  'aftersale.approve': '同意售后',
  'asset.rename': '重命名素材',
  'distribution.unbind': '解绑分销关系',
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
