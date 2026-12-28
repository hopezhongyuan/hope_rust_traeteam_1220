import { queryMpOrderPayment, type PaymentQueryResponse } from '../api/order';
import { MpApiError } from '../api/request';
import { orderStatusLabel } from './order';

/** 主动查单结果归一化：HTTP 成功响应或错误（含 429/401/403/504/网络异常）。 */
export type PaymentQueryOutcome =
  | { kind: 'response'; data: PaymentQueryResponse }
  | { kind: 'error'; statusCode: number; code: string; message: string; retryAfterSec?: number };

export type PaymentUiState =
  | 'success'
  | 'not_paid'
  | 'not_paid_exhausted'
  | 'timeout'
  | 'manual_review'
  | 'anomaly_refund'
  | 'trade_not_success'
  | 'rate_limited'
  | 'auth_required'
  | 'error';

export interface PaymentViewState {
  state: PaymentUiState;
  viewKind: 'success' | 'pending' | 'fail';
  title: string;
  subtitle: string;
  canRetry: boolean;
  canPay: boolean;
  autoRetry: boolean;
  countdownSec: number;
  showService: boolean;
  showLogin: boolean;
  terminal: boolean;
  orderStatus: string;
  orderNo: string;
  payAmount: number | null;
}

export interface MapQueryOptions {
  /** 本地订单状态（用于决定交易未成功时是否允许再次发起支付）。 */
  orderStatus?: string;
  /** 已完成的自动重试次数（用于展示第几次自动重试）。 */
  autoRetryAttempt?: number;
}

/** 微信侧未确认时的自动重试间隔：2s、3s、5s，最多 3 次。 */
export const NOT_PAID_RETRY_DELAYS_MS = [2000, 3000, 5000] as const;
export const NOT_PAID_MAX_RETRIES = NOT_PAID_RETRY_DELAYS_MS.length;
export const RATE_LIMIT_FALLBACK_SEC = 60;
export const FOREGROUND_REQUERY_LIMIT = 3;

const FOREGROUND_REQUERY_STATES: PaymentUiState[] = ['not_paid', 'not_paid_exhausted', 'timeout', 'error'];

export interface NotPaidRetryPlan {
  shouldRetry: boolean;
  delayMs: number;
  nextAttempt: number;
  exhausted: boolean;
}

/** 根据已执行的自动重试次数计算下一次重试计划；次数用尽后返回 exhausted。 */
export function planNotPaidRetry(attemptsDone: number): NotPaidRetryPlan {
  const done = Number.isFinite(attemptsDone) ? Math.max(0, Math.floor(attemptsDone)) : 0;
  if (done < NOT_PAID_RETRY_DELAYS_MS.length) {
    return {
      shouldRetry: true,
      delayMs: NOT_PAID_RETRY_DELAYS_MS[done],
      nextAttempt: done + 1,
      exhausted: false,
    };
  }
  return { shouldRetry: false, delayMs: 0, nextAttempt: done, exhausted: true };
}

/** 429 倒计时秒数归一化：缺失或非法回落 60 秒，最大 300 秒。 */
export function normalizeRetryAfterSec(sec: number | null | undefined): number {
  if (sec === null || sec === undefined || !Number.isFinite(sec)) return RATE_LIMIT_FALLBACK_SEC;
  const n = Math.floor(sec);
  if (n <= 0) return RATE_LIMIT_FALLBACK_SEC;
  return Math.min(n, 300);
}

export function tickCountdown(sec: number): number {
  if (!Number.isFinite(sec)) return 0;
  return Math.max(0, Math.floor(sec) - 1);
}

export function rateLimitSubtitle(countdownSec: number): string {
  const sec = Math.max(0, Math.floor(countdownSec));
  if (sec > 0) return `查询过于频繁，请 ${sec} 秒后重试（倒计时期间暂不可重新查询）`;
  return '查询过于频繁，倒计时结束，可点击「重新查询」重试';
}

export function canForegroundRequery(input: {
  state: PaymentUiState | '';
  resumeCount: number;
  countdownSec: number;
  limit?: number;
}): boolean {
  const limit = input.limit ?? FOREGROUND_REQUERY_LIMIT;
  if (!input.state) return false;
  if (input.resumeCount >= limit) return false;
  if (input.countdownSec > 0) return false;
  return FOREGROUND_REQUERY_STATES.includes(input.state);
}

/** 只有「微信侧尚未确认」允许自动重试；凭证失效、人工核对、限流等均不自动重试。 */
export function shouldAutoRetryState(state: PaymentUiState): boolean {
  return state === 'not_paid';
}

export function isQueryPaidSuccess(data: PaymentQueryResponse): boolean {
  return (
    data.code === 'PAYMENT_QUERY_SUCCESS' &&
    data.paid === true &&
    (data.result === 'success' || data.result === 'idempotent_success')
  );
}

/** 查单响应是否已确认订单入账（含本地订单状态已为已支付的兜底，如 mock 适配器查单不记忆交易状态）。 */
export function isQueryConfirmedPaid(data: PaymentQueryResponse): boolean {
  if (isQueryPaidSuccess(data)) return true;
  return data.code === 'WECHAT_PAY_NOT_PAID' && ['paid', 'shipped', 'completed'].includes(data.order_status || '');
}

export function classifyPaymentQueryError(err: unknown): PaymentQueryOutcome {
  if (err instanceof MpApiError) {
    return {
      kind: 'error',
      statusCode: err.statusCode,
      code: err.code,
      message: err.message,
      retryAfterSec: err.retryAfterSec,
    };
  }
  const e = err as { statusCode?: number; code?: string; message?: string; retryAfterSec?: number } | null;
  if (e && typeof e === 'object') {
    return {
      kind: 'error',
      statusCode: typeof e.statusCode === 'number' ? e.statusCode : 0,
      code: e.code || (e.statusCode ? `HTTP_${e.statusCode}` : 'NETWORK_ERROR'),
      message: e.message || '支付结果查询失败，请稍后重试',
      retryAfterSec: typeof e.retryAfterSec === 'number' ? e.retryAfterSec : undefined,
    };
  }
  return { kind: 'error', statusCode: 0, code: 'NETWORK_ERROR', message: '网络异常，请检查网络后重试' };
}

export async function runPaymentQuery(orderRef: string | number): Promise<PaymentQueryOutcome> {
  try {
    const data = await queryMpOrderPayment(orderRef);
    return { kind: 'response', data };
  } catch (err) {
    return classifyPaymentQueryError(err);
  }
}

function baseView(state: PaymentUiState, patch: Partial<PaymentViewState> & Pick<PaymentViewState, 'viewKind' | 'title' | 'subtitle'>): PaymentViewState {
  return {
    state,
    viewKind: patch.viewKind,
    title: patch.title,
    subtitle: patch.subtitle,
    canRetry: patch.canRetry ?? false,
    canPay: patch.canPay ?? false,
    autoRetry: patch.autoRetry ?? false,
    countdownSec: patch.countdownSec ?? 0,
    showService: patch.showService ?? false,
    showLogin: patch.showLogin ?? false,
    terminal: patch.terminal ?? false,
    orderStatus: patch.orderStatus ?? '',
    orderNo: patch.orderNo ?? '',
    payAmount: patch.payAmount ?? null,
  };
}

function tradeNotSuccessView(tradeState: string, opts: MapQueryOptions, base: { orderStatus: string; orderNo: string; payAmount: number | null }): PaymentViewState {
  const canPayBase = opts.orderStatus === 'pending_pay';
  switch (tradeState) {
    case 'CLOSED':
      return baseView('trade_not_success', {
        ...base,
        viewKind: 'fail',
        title: '微信交易已关闭',
        subtitle: '微信侧交易已关闭，本次未完成扣款，不会产生扣款或退款；订单仍可重新支付或取消。',
        canRetry: true,
        canPay: canPayBase,
        showService: true,
        terminal: true,
      });
    case 'REVOKED':
      return baseView('trade_not_success', {
        ...base,
        viewKind: 'fail',
        title: '微信交易已撤销',
        subtitle: '微信侧交易已撤销，本次未扣款，不会产生退款；订单仍可重新支付或取消。',
        canRetry: true,
        canPay: canPayBase,
        showService: true,
        terminal: true,
      });
    case 'PAYERROR':
      return baseView('trade_not_success', {
        ...base,
        viewKind: 'fail',
        title: '微信支付失败',
        subtitle: '微信侧支付失败，本次未扣款，不会产生退款；可重新发起支付。',
        canRetry: true,
        canPay: canPayBase,
        showService: true,
        terminal: true,
      });
    case 'REFUND':
      return baseView('trade_not_success', {
        ...base,
        viewKind: 'fail',
        title: '微信交易已退款',
        subtitle: '微信侧交易已退款，款项将原路退回原支付账户；订单状态以订单详情为准。',
        canRetry: true,
        canPay: false,
        showService: true,
        terminal: true,
      });
    default:
      return baseView('trade_not_success', {
        ...base,
        viewKind: 'fail',
        title: '微信交易未成功',
        subtitle: `微信侧交易状态为 ${tradeState || '未知'}，本次未确认支付成功；如已扣款将原路退回，请稍后重新查询或联系客服。`,
        canRetry: true,
        canPay: false,
        showService: true,
        terminal: true,
      });
  }
}

/** 将主动查单响应/错误映射为支付结果页 UI 态。 */
export function mapPaymentQueryOutcome(outcome: PaymentQueryOutcome, opts: MapQueryOptions = {}): PaymentViewState {
  if (outcome.kind === 'response') {
    const data = outcome.data;
    const orderStatus = data.order_status || opts.orderStatus || '';
    const base = {
      orderStatus,
      orderNo: data.order_no || '',
      payAmount: typeof data.pay_amount === 'number' ? data.pay_amount : null,
    };

    if (data.code === 'PAYMENT_QUERY_SUCCESS') {
      if (isQueryPaidSuccess(data)) {
        const statusText = orderStatus ? orderStatusLabel(orderStatus) : '已支付';
        return baseView('success', {
          ...base,
          viewKind: 'success',
          title: '支付成功',
          subtitle: `微信支付已确认到账，订单状态：${statusText}`,
          terminal: true,
        });
      }
      if (data.result === 'anomaly_refund') {
        return baseView('anomaly_refund', {
          ...base,
          viewKind: 'fail',
          title: '订单已取消，支付款将原路退回',
          subtitle: '订单已取消后收到微信支付成功款，系统已自动发起异常退款，款项将原路退回原支付账户，无需重复支付，请留意退款到账。',
          canRetry: true,
          showService: true,
          terminal: true,
        });
      }
      // ignored 或 paid 与 result 不一致：不谎报成功，转人工核对
      return baseView('manual_review', {
        ...base,
        viewKind: 'fail',
        title: '支付结果需人工核对',
        subtitle: '支付结果存在异常，请勿重复支付，请点击「联系客服」由人工核实处理，款项以核实结果为准。',
        showService: true,
        terminal: true,
      });
    }

    if (data.code === 'WECHAT_PAY_NOT_PAID') {
      // 本地订单已由回调或前次查单确认为已支付（如 mock 适配器查单不记忆状态）时，以服务端订单状态为准展示成功。
      const localStatus = data.order_status || opts.orderStatus || '';
      if (localStatus === 'paid' || localStatus === 'shipped' || localStatus === 'completed') {
        return baseView('success', {
          ...base,
          orderStatus: localStatus,
          viewKind: 'success',
          title: '支付成功',
          subtitle: `微信支付已确认到账，订单状态：${orderStatusLabel(localStatus)}`,
          terminal: true,
        });
      }
      const attempt = Math.max(0, Math.floor(opts.autoRetryAttempt || 0));
      return baseView('not_paid', {
        ...base,
        viewKind: 'pending',
        title: '微信侧尚未确认',
        subtitle: attempt > 0
          ? `微信支付侧尚未确认到账，正在自动重试查询（第 ${attempt}/${NOT_PAID_MAX_RETRIES} 次）…`
          : '微信支付侧尚未确认到账，将自动重试查询（间隔 2s、3s、5s，最多 3 次）…',
        autoRetry: true,
        terminal: false,
      });
    }

    if (data.code === 'WECHAT_TRADE_NOT_SUCCESS') {
      return tradeNotSuccessView(data.trade_state || '', opts, base);
    }

    if (data.code === 'PAYMENT_AMOUNT_MISMATCH' || data.code === 'PAYMENT_QUERY_MISMATCH' || data.code === 'PAYMENT_SIGNATURE_INVALID') {
      return baseView('manual_review', {
        ...base,
        viewKind: 'fail',
        title: '支付结果需人工核对',
        subtitle: '支付结果存在异常，请勿重复支付，请点击「联系客服」由人工核实处理，款项以核实结果为准。',
        showService: true,
        terminal: true,
      });
    }

    if (data.code === 'PAYMENT_QUERY_TIMEOUT') {
      return baseView('timeout', {
        ...base,
        viewKind: 'pending',
        title: '查询超时，网络较慢',
        subtitle: '网络较慢，暂未获取到支付结果，请稍后点击「重新查询」。请勿重复支付，如已扣款不会重复扣费。',
        canRetry: true,
        terminal: false,
      });
    }

    if (data.code === 'PAYMENT_QUERY_RATE_LIMITED') {
      const countdownSec = normalizeRetryAfterSec(undefined);
      return baseView('rate_limited', {
        ...base,
        viewKind: 'pending',
        title: '查询过于频繁',
        subtitle: rateLimitSubtitle(countdownSec),
        canRetry: true,
        countdownSec,
        terminal: false,
      });
    }

    return baseView('error', {
      ...base,
      viewKind: 'fail',
      title: '查询失败',
      subtitle: data.message || '支付结果查询失败，请稍后重试。',
      canRetry: true,
      terminal: false,
    });
  }

  // HTTP 错误 / 网络错误
  const { statusCode, code, message, retryAfterSec } = outcome;
  const base = { orderStatus: opts.orderStatus || '', orderNo: '', payAmount: null };

  // 查单响应验签失败（HTTP 401 PAYMENT_SIGNATURE_INVALID）属于人工核对，不是登录失效。
  if (code === 'PAYMENT_AMOUNT_MISMATCH' || code === 'PAYMENT_SIGNATURE_INVALID' || code === 'PAYMENT_QUERY_MISMATCH') {
    return baseView('manual_review', {
      ...base,
      viewKind: 'fail',
      title: '支付结果需人工核对',
      subtitle: '支付结果存在异常，请勿重复支付，请点击「联系客服」由人工核实处理，款项以核实结果为准。',
      showService: true,
      terminal: true,
    });
  }

  if (statusCode === 401 || statusCode === 403) {
    return baseView('auth_required', {
      ...base,
      viewKind: 'fail',
      title: '请重新登录',
      subtitle: statusCode === 401
        ? '登录状态已失效，请重新登录后再查询支付结果。'
        : '无权查询该订单或登录状态已失效，请重新登录后再试。',
      showLogin: true,
      terminal: true,
    });
  }

  if (statusCode === 429 || code === 'PAYMENT_QUERY_RATE_LIMITED') {
    const countdownSec = normalizeRetryAfterSec(retryAfterSec);
    return baseView('rate_limited', {
      ...base,
      viewKind: 'pending',
      title: '查询过于频繁',
      subtitle: rateLimitSubtitle(countdownSec),
      canRetry: true,
      countdownSec,
      terminal: false,
    });
  }

  if (code === 'PAYMENT_QUERY_TIMEOUT' || statusCode === 504) {
    return baseView('timeout', {
      ...base,
      viewKind: 'pending',
      title: '查询超时，网络较慢',
      subtitle: '网络较慢，暂未获取到支付结果，请稍后点击「重新查询」。请勿重复支付，如已扣款不会重复扣费。',
      canRetry: true,
      terminal: false,
    });
  }

  if (statusCode === 404 || code === 'ORDER_NOT_FOUND') {
    return baseView('error', {
      ...base,
      viewKind: 'fail',
      title: '订单不存在',
      subtitle: '未找到该订单，无法查询支付结果，请返回订单列表确认。',
      terminal: false,
    });
  }

  if (statusCode === 0 || code === 'NETWORK_ERROR') {
    return baseView('error', {
      ...base,
      viewKind: 'fail',
      title: '网络异常',
      subtitle: '网络异常，暂未获取到支付结果，请检查网络后点击「重新查询」。',
      canRetry: true,
      terminal: false,
    });
  }

  return baseView('error', {
    ...base,
    viewKind: 'fail',
    title: '查询失败',
    subtitle: message || '支付结果查询失败，请稍后重试。',
    canRetry: true,
    terminal: false,
  });
}

/** 自动重试次数用尽后的页面态：保留「微信侧尚未确认」文案，提供重新查询与返回订单列表，不谎报成功。 */
export function markNotPaidExhausted(view: PaymentViewState): PaymentViewState {
  return {
    ...view,
    state: 'not_paid_exhausted',
    viewKind: 'pending',
    title: '微信侧尚未确认',
    subtitle: `已自动查询 ${NOT_PAID_MAX_RETRIES} 次仍未确认到账。如已扣款请勿重复支付，可点击「重新查询」或稍后在订单列表查看结果。`,
    canRetry: true,
    autoRetry: false,
    canPay: false,
    terminal: false,
  };
}
