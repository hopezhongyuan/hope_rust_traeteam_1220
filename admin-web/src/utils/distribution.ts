import { ApiClientError } from '../api/client';

export interface RateValidation {
  valid: boolean;
  l1: number | null;
  l2: number | null;
  sum: number;
  sumPercentText: string;
  code: string;
  message: string;
}

export function formatBpsPercent(bps: number | null | undefined, twoDecimals = false): string {
  const n = Number.isFinite(bps) ? Number(bps) : 0;
  if (twoDecimals) return `${(n / 100).toFixed(2)}%`;
  const text = (n / 100).toFixed(2).replace(/\.00$/, '').replace(/(\.\d)0$/, '$1');
  return `${text}%`;
}

export function formatRateInput(bps: number | null | undefined): string {
  return formatBpsPercent(Number.isFinite(bps) ? Number(bps) : 0, true);
}

export function parseRatePercentInput(raw: string | number): number | null {
  const s = String(raw).trim().replace(/%$/, '').trim();
  if (!/^\d{1,3}(\.\d{1,2})?$/.test(s)) return null;
  const pct = Number(s);
  if (!Number.isFinite(pct) || pct < 0 || pct > 100) return null;
  return Math.round(pct * 100);
}

export function validateRatePair(level1Raw: string | number, level2Raw: string | number): RateValidation {
  const l1 = parseRatePercentInput(level1Raw);
  const l2 = parseRatePercentInput(level2Raw);
  const sum = (l1 ?? 0) + (l2 ?? 0);
  const sumPercentText = `${(sum / 100).toFixed(2)}%`;
  if (l1 === null || l2 === null) {
    return {
      valid: false,
      l1,
      l2,
      sum,
      sumPercentText,
      code: 'RATE_RANGE',
      message: '单级比例须为 0.00%–100.00%，最多两位小数',
    };
  }
  if (sum > 10000) {
    return {
      valid: false,
      l1,
      l2,
      sum,
      sumPercentText,
      code: 'RATE_SUM_EXCEEDS',
      message: `两级合计 ${sumPercentText}，超过 100%，服务端将拒绝保存`,
    };
  }
  return {
    valid: true,
    l1,
    l2,
    sum,
    sumPercentText,
    code: '',
    message: `合计 ${sumPercentText}，配置只影响之后的订单`,
  };
}

export const COMMISSION_STATUS_OPTIONS = [
  { value: 'pending', label: '待结算' },
  { value: 'settled', label: '已入账' },
  { value: 'reversed', label: '已回冲' },
  { value: 'offset', label: '待抵扣' },
];

export function commissionStatusLabel(status: string): string {
  return COMMISSION_STATUS_OPTIONS.find((o) => o.value === status)?.label || status || '—';
}

export function commissionStatusChip(status: string): string {
  switch (status) {
    case 'settled': return 'chip-green';
    case 'pending': return 'chip-amber';
    case 'reversed': return 'chip-red';
    case 'offset': return 'chip-red';
    default: return 'chip-gray';
  }
}

export const WITHDRAW_STATUS_OPTIONS = [
  { value: 'pending', label: '待审核' },
  { value: 'approved', label: '待打款' },
  { value: 'completed', label: '已完成' },
  { value: 'rejected', label: '已拒绝' },
];

export function withdrawStatusLabel(status: string): string {
  return WITHDRAW_STATUS_OPTIONS.find((o) => o.value === status)?.label || status || '—';
}

export function withdrawStatusChip(status: string): string {
  switch (status) {
    case 'pending': return 'chip-amber';
    case 'approved': return 'chip-blue';
    case 'completed': return 'chip-green';
    default: return 'chip-gray';
  }
}

export function distributorStatusLabel(status: string): string {
  return status === 'active' ? '启用' : status === 'disabled' ? '停用' : status || '—';
}

export function distributorStatusChip(status: string): string {
  return status === 'active' ? 'chip-green' : 'chip-gray';
}

export function levelLabel(level: number): string {
  return level === 1 ? '一级' : level === 2 ? '二级' : `${level} 级`;
}

export function bindLogText(log: { action: string; source: string; operator: string; parent_id: number | null; detail: unknown }): string {
  const d = (log.detail && typeof log.detail === 'object' ? log.detail : {}) as Record<string, unknown>;
  if (log.action === 'unbind') {
    const reason = d.reason ? `，原因：${String(d.reason)}` : '';
    const note = d.note ? `（${String(d.note)}）` : '';
    return `解除与上级分销员（#${log.parent_id ?? '—'}）的绑定关系${reason}${note}，来源 ${log.source}`;
  }
  const code = d.dist_code ? `推广码 ${String(d.dist_code)}，` : '';
  const depth = d.depth ? `关系层级 ${String(d.depth)} 级，` : '';
  return `经分享建立绑定关系，上级分销员 #${log.parent_id ?? '—'}，${code}${depth}来源 ${log.source}`;
}

const DIST_ERROR_MAP: Record<string, string> = {
  FORBIDDEN: '无权限执行该操作（403 FORBIDDEN），服务端未修改数据并已记录失败操作日志',
  RATE_SUM_EXCEEDS: '两级比例合计超过 100%，本次未保存，原规则保持不变',
  RATE_OUT_OF_RANGE: '比例超出允许范围（0.00%–100.00%，最多两位小数）',
  CONFIRM_REQUIRED: '按分类批量覆盖需要二次确认（confirm=true）',
  RELATION_NOT_FOUND: '该分销员当前没有上级关系，无需解绑',
  DISTRIBUTOR_NOT_FOUND: '分销员不存在或已被移除',
  PRODUCT_NOT_FOUND: '商品不存在或已删除',
  CATEGORY_NOT_FOUND: '所选分类不存在或已删除',
  WITHDRAW_NOT_FOUND: '提现单不存在',
  WITHDRAW_NOT_PENDING: '仅待审核状态的提现单可执行该操作，已为你同步最新状态',
  WITHDRAW_NOT_APPROVED: '仅待打款状态的提现单可执行该操作，已为你同步最新状态',
  WITHDRAW_ALREADY_COMPLETED: '该提现已完成打款，不能重复标记失败',
  VALIDATION_ERROR: '必填项缺失或格式不正确，请检查输入',
  NETWORK_ERROR: '网络连接失败，结果未确认；请勿盲目重复提交，先查询服务端最新状态',
};

export function distributionErrorMessage(err: unknown): string {
  if (err instanceof ApiClientError || (err && typeof err === 'object' && 'code' in err)) {
    const e = err as { code?: string; status?: number; message?: string };
    const base = (e.code && DIST_ERROR_MAP[e.code]) || e.message || '';
    const tag = e.status ? `[HTTP ${e.status}${e.code ? ` ${e.code}` : ''}] ` : '';
    if (e.code === 'NETWORK_ERROR') return DIST_ERROR_MAP.NETWORK_ERROR;
    if (e.code === 'VALIDATION_ERROR') return `${base || DIST_ERROR_MAP.VALIDATION_ERROR}${tag}`;
    if (e.status === 403) return `${DIST_ERROR_MAP.FORBIDDEN}${tag}`;
    if (e.status === 409) return `${base || '操作冲突，数据可能已被其他人处理'}${tag}`;
    return `${base || '操作失败'}${tag}`;
  }
  return err instanceof Error ? err.message : '操作失败，请稍后重试';
}

export function isConflictOrNotFound(err: unknown): boolean {
  const status = (err as { status?: number })?.status;
  return status === 409 || status === 404;
}

export function isNetworkFailure(err: unknown): boolean {
  const status = (err as { status?: number })?.status;
  const code = (err as { code?: string })?.code;
  return status === 0 || code === 'NETWORK_ERROR';
}

export const DIST_STATES_GUIDE = [
  {
    key: 'SELF_PURCHASE',
    badge: '自购不计佣',
    chip: 'chip-gray',
    title: '买家本人是分销员时，两级均不计佣',
    desc: '买家只要存在分销员记录（无论启用或停用），该单一级与二级均不产生佣金流水；上级也不因自购获得佣金。普通绑定买家（未生成推广链接）仍属非分销员，上级正常计佣。',
    perm: '',
  },
  {
    key: 'RATE_SUM_EXCEEDS',
    badge: '409 RATE_SUM_EXCEEDS',
    chip: 'chip-red',
    title: '两级比例合计超 100% 拦截',
    desc: '例如一级 60.00% + 二级 50.00% = 110.00%：服务端拒绝保存并保留原值，配置弹层内联提示且不回写表格。仅影响当前商品，其他商品配置不受影响。',
    perm: 'distribution:config',
  },
  {
    key: 'IDEMPOTENT_BIND',
    badge: '绑定幂等 / 不换绑',
    chip: 'chip-blue',
    title: '重复进入与多链接访问不重复建关系',
    desc: '同一用户多次进入同一推广链接只保留首条关系与 1 条绑定日志；已绑定 A 后打开 B 链接返回 already_bound_to_other，不自动换绑。自绑 400 SELF_BIND、循环（祖先或下级）400 CYCLE_BINDING、超两级 409 DEPTH_EXCEEDED。',
    perm: '',
  },
  {
    key: 'WITHDRAW_LIMITS',
    badge: '提现并发与限额',
    chip: 'chip-amber',
    title: '同一分销员同时仅一笔待审核提现',
    desc: '最低 1 元（100 分）；超可提现返回 409 WITHDRAW_EXCEEDS；已有待审单再申请或并发申请返回 409 WITHDRAW_PENDING（不返回原单）；提交即冻结，拒绝立即解冻。',
    perm: 'distribution:withdraw',
  },
  {
    key: 'PAYOUT_IDEMPOTENT',
    badge: '打款幂等 / 失败不自动重试',
    chip: 'chip-blue',
    title: '人工打款凭证必填，重复提交只扣一次',
    desc: '待打款单记录 payout_ref 后转已完成并扣减冻结；重复点击打款幂等返回原单。打款失败保持「待打款」并记 fail_reason，相同原因重复触发只保留 1 条失败日志，由人工重打。',
    perm: 'distribution:withdraw',
  },
  {
    key: 'DISABLED',
    badge: '停用口径 Q-02',
    chip: 'chip-gray',
    title: '停用只停新佣金与新绑定，历史照常结算',
    desc: '停用后新订单该级不计佣、推广链接不再建立新绑定（409 DISTRIBUTOR_DISABLED），但历史佣金、待结算 T+7 入账与提现记录仍可查看。',
    perm: 'distribution:manage',
  },
  {
    key: 'OFFSET',
    badge: '待抵扣 OFFSET',
    chip: 'chip-red',
    title: '退款回冲余额不足不写负余额',
    desc: '已入账后退款先扣 02 余额至 0，差额记 pending_offset 并转「待抵扣」；后续佣金入账按 FIFO 优先抵扣，抵扣完转已回冲。前端金额按分转元展示，不做本地负余额推算。',
    perm: '',
  },
  {
    key: 'FORBIDDEN',
    badge: '403 FORBIDDEN',
    chip: 'chip-amber',
    title: '四权限码分离，服务端逐接口鉴权',
    desc: 'distribution:read 只读、config 改比例、manage 启停/解绑、withdraw 审核打款。缺权限写接口返回 403 并写失败 operation_log；前端按钮禁用不替代服务端校验。',
    perm: '',
  },
  {
    key: 'STATES',
    badge: '加载 / 空态 / 失败',
    chip: 'chip-gray',
    title: '四态完整且刷新失败保留已加载列表',
    desc: '首屏加载展示 7 行骨架；空结果给说明与清除筛选；首屏失败给重试；刷新或翻页失败保留原列表并在顶部提示重试。',
    perm: '',
  },
];
