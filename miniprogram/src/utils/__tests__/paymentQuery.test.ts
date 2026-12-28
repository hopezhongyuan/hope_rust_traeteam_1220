import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MpApiError, parseRetryAfterHeader, setRawRequest } from '../../api/request';
import { saveSession, clearSession } from '../session';
import { isAnomalyRefunding, paymentStatusLabel } from '../order';
import {
  FOREGROUND_REQUERY_LIMIT,
  NOT_PAID_MAX_RETRIES,
  NOT_PAID_RETRY_DELAYS_MS,
  canForegroundRequery,
  classifyPaymentQueryError,
  mapPaymentQueryOutcome,
  markNotPaidExhausted,
  normalizeRetryAfterSec,
  planNotPaidRetry,
  rateLimitSubtitle,
  runPaymentQuery,
  shouldAutoRetryState,
  tickCountdown,
  type PaymentQueryOutcome,
} from '../paymentQuery';

function okResponse(overrides: Record<string, unknown> = {}): PaymentQueryOutcome {
  return {
    kind: 'response',
    data: {
      code: 'PAYMENT_QUERY_SUCCESS',
      result: 'success',
      message: '查单确认支付成功',
      paid: true,
      order_id: 101,
      order_no: 'HP202612280000101',
      order_status: 'paid',
      pay_amount: 9900,
      transaction_id: '4200000001',
      trade_state: 'SUCCESS',
      ...overrides,
    },
  };
}

function httpError(statusCode: number, code: string, message = '请求失败', retryAfterSec?: number): PaymentQueryOutcome {
  return { kind: 'error', statusCode, code, message, retryAfterSec };
}

describe('支付结果页主动查单结果映射（8 类响应）', () => {
  it('1. PAYMENT_QUERY_SUCCESS + paid=true（success / idempotent_success）→ 支付成功', () => {
    const view = mapPaymentQueryOutcome(okResponse());
    expect(view.state).toBe('success');
    expect(view.viewKind).toBe('success');
    expect(view.title).toBe('支付成功');
    expect(view.subtitle).toContain('待发货');
    expect(view.canPay).toBe(false);
    expect(view.autoRetry).toBe(false);
    expect(view.terminal).toBe(true);

    const idem = mapPaymentQueryOutcome(okResponse({ result: 'idempotent_success' }));
    expect(idem.state).toBe('success');
    expect(idem.title).toBe('支付成功');
  });

  it('2. WECHAT_PAY_NOT_PAID → 微信侧尚未确认并进入自动重试态', () => {
    const view = mapPaymentQueryOutcome(okResponse({
      code: 'WECHAT_PAY_NOT_PAID',
      result: 'not_paid',
      paid: false,
      trade_state: 'NOTPAY',
      order_status: 'pending_pay',
      transaction_id: null,
    }));
    expect(view.state).toBe('not_paid');
    expect(view.viewKind).toBe('pending');
    expect(view.title).toBe('微信侧尚未确认');
    expect(view.autoRetry).toBe(true);
    expect(view.canRetry).toBe(false);
    expect(view.canPay).toBe(false);
    expect(view.title).not.toContain('支付成功');
    // 本地订单状态已为 paid（回调已入账，如 mock 适配器查单不记忆交易状态）时以订单状态为准展示成功
    const alreadyPaid = mapPaymentQueryOutcome(okResponse({
      code: 'WECHAT_PAY_NOT_PAID',
      result: 'not_paid',
      paid: false,
      order_status: 'paid',
    }));
    expect(alreadyPaid.state).toBe('success');
    expect(alreadyPaid.title).toBe('支付成功');
  });

  it('3. PAYMENT_QUERY_TIMEOUT → 提示网络慢且可重试，不提示重付', () => {
    const view = mapPaymentQueryOutcome(httpError(504, 'PAYMENT_QUERY_TIMEOUT', '查询微信支付结果超时'));
    expect(view.state).toBe('timeout');
    expect(view.title).toContain('超时');
    expect(view.subtitle).toContain('网络较慢');
    expect(view.canRetry).toBe(true);
    expect(view.canPay).toBe(false);
    expect(view.autoRetry).toBe(false);
    expect(view.title).not.toContain('支付成功');
  });

  it('4. PAYMENT_AMOUNT_MISMATCH / PAYMENT_SIGNATURE_INVALID / PAYMENT_QUERY_MISMATCH → 人工核对，不显示成功也不提示重付', () => {
    const cases = [
      httpError(400, 'PAYMENT_AMOUNT_MISMATCH'),
      httpError(401, 'PAYMENT_SIGNATURE_INVALID'),
      httpError(400, 'PAYMENT_QUERY_MISMATCH'),
    ];
    for (const outcome of cases) {
      const view = mapPaymentQueryOutcome(outcome);
      expect(view.state).toBe('manual_review');
      expect(view.viewKind).toBe('fail');
      expect(view.title).toBe('支付结果需人工核对');
      expect(view.subtitle).toContain('联系客服');
      expect(view.subtitle).toContain('请勿重复支付');
      expect(view.canPay).toBe(false);
      expect(view.canRetry).toBe(false);
      expect(view.autoRetry).toBe(false);
      expect(view.showService).toBe(true);
      expect(view.showLogin).toBe(false);
      expect(view.terminal).toBe(true);
    }
  });

  it('5. anomaly_refund → 已取消后到账自动原路退款，说明钱会退回且不提示重付', () => {
    const view = mapPaymentQueryOutcome(okResponse({
      result: 'anomaly_refund',
      paid: false,
      order_status: 'cancelled',
      message: '订单已取消后收到成功款，已进入异常退款流程',
    }));
    expect(view.state).toBe('anomaly_refund');
    expect(view.viewKind).toBe('fail');
    expect(view.title).toContain('原路退回');
    expect(view.subtitle).toContain('原路退回');
    expect(view.subtitle).toContain('无需重复支付');
    expect(view.canPay).toBe(false);
    expect(view.showService).toBe(true);
    expect(view.title).not.toContain('支付成功');
  });

  it('6. not_success（WECHAT_TRADE_NOT_SUCCESS）→ 按 trade_state 说明交易关闭/失败/已退款与钱款去向', () => {
    const closed = mapPaymentQueryOutcome(okResponse({
      code: 'WECHAT_TRADE_NOT_SUCCESS',
      result: 'not_success',
      paid: false,
      trade_state: 'CLOSED',
      order_status: 'pending_pay',
      transaction_id: null,
    }), { orderStatus: 'pending_pay' });
    expect(closed.state).toBe('trade_not_success');
    expect(closed.title).toBe('微信交易已关闭');
    expect(closed.subtitle).toContain('不会产生扣款或退款');
    expect(closed.canPay).toBe(true);
    expect(closed.canRetry).toBe(true);

    const refunded = mapPaymentQueryOutcome(okResponse({
      code: 'WECHAT_TRADE_NOT_SUCCESS',
      result: 'not_success',
      paid: false,
      trade_state: 'REFUND',
      order_status: 'pending_pay',
    }), { orderStatus: 'pending_pay' });
    expect(refunded.title).toBe('微信交易已退款');
    expect(refunded.subtitle).toContain('原路退回');
    expect(refunded.canPay).toBe(false);

    const payError = mapPaymentQueryOutcome(okResponse({
      code: 'WECHAT_TRADE_NOT_SUCCESS',
      result: 'not_success',
      paid: false,
      trade_state: 'PAYERROR',
      order_status: 'pending_pay',
    }), { orderStatus: 'pending_pay' });
    expect(payError.title).toBe('微信支付失败');
    expect(payError.subtitle).toContain('不会产生退款');

    const other = mapPaymentQueryOutcome(okResponse({
      code: 'WECHAT_TRADE_NOT_SUCCESS',
      result: 'not_success',
      paid: false,
      trade_state: 'USERPAYING',
      order_status: 'pending_pay',
    }), { orderStatus: 'pending_pay' });
    expect(other.state).toBe('trade_not_success');
    expect(other.subtitle).toContain('如已扣款将原路退回');
    expect(other.canPay).toBe(false);
  });

  it('7. 429 PAYMENT_QUERY_RATE_LIMITED → 显示 Retry-After 剩余秒数倒计时并禁用重试', () => {
    const view = mapPaymentQueryOutcome(httpError(429, 'PAYMENT_QUERY_RATE_LIMITED', '查询过于频繁', 60));
    expect(view.state).toBe('rate_limited');
    expect(view.title).toBe('查询过于频繁');
    expect(view.countdownSec).toBe(60);
    expect(view.subtitle).toContain('60 秒');
    expect(view.subtitle).toContain('暂不可重新查询');
    expect(view.canRetry).toBe(true);
    expect(view.autoRetry).toBe(false);
    expect(view.canPay).toBe(false);
    expect(view.title).not.toContain('支付成功');

    const fallback = mapPaymentQueryOutcome(httpError(429, 'PAYMENT_QUERY_RATE_LIMITED', '查询过于频繁'));
    expect(fallback.countdownSec).toBe(60);
    const short = mapPaymentQueryOutcome(httpError(429, 'PAYMENT_QUERY_RATE_LIMITED', '查询过于频繁', 12));
    expect(short.countdownSec).toBe(12);
    expect(short.subtitle).toContain('12 秒');
  });

  it('8. 401/403 凭证或归属失效 → 提示重新登录，不自动重试也不提供重试按钮', () => {
    for (const outcome of [httpError(401, 'UNAUTHORIZED', '未登录'), httpError(403, 'FORBIDDEN', '无权')]) {
      const view = mapPaymentQueryOutcome(outcome);
      expect(view.state).toBe('auth_required');
      expect(view.title).toBe('请重新登录');
      expect(view.subtitle).toContain('重新登录');
      expect(view.canRetry).toBe(false);
      expect(view.autoRetry).toBe(false);
      expect(view.canPay).toBe(false);
      expect(view.showLogin).toBe(true);
      expect(view.terminal).toBe(true);
      expect(shouldAutoRetryState(view.state)).toBe(false);
      expect(canForegroundRequery({ state: view.state, resumeCount: 0, countdownSec: 0 })).toBe(false);
    }
  });

  it('其它错误（503/网络异常/订单不存在）不谎报成功', () => {
    const upstream = mapPaymentQueryOutcome(httpError(503, 'PAYMENT_UPSTREAM_ERROR', '微信上游异常'));
    expect(upstream.state).toBe('error');
    expect(upstream.canRetry).toBe(true);
    expect(upstream.title).not.toContain('支付成功');

    const network = mapPaymentQueryOutcome(httpError(0, 'NETWORK_ERROR', '网络异常'));
    expect(network.state).toBe('error');
    expect(network.title).toBe('网络异常');
    expect(network.canRetry).toBe(true);

    const notFound = mapPaymentQueryOutcome(httpError(404, 'ORDER_NOT_FOUND', '订单不存在'));
    expect(notFound.title).toBe('订单不存在');
    expect(notFound.canRetry).toBe(false);
  });
});

describe('未支付自动重试间隔、次数上限与耗尽态', () => {
  it('间隔固定为 2s、3s、5s，最多 3 次，之后耗尽', () => {
    expect([...NOT_PAID_RETRY_DELAYS_MS]).toEqual([2000, 3000, 5000]);
    expect(NOT_PAID_MAX_RETRIES).toBe(3);
    expect(planNotPaidRetry(0)).toEqual({ shouldRetry: true, delayMs: 2000, nextAttempt: 1, exhausted: false });
    expect(planNotPaidRetry(1)).toEqual({ shouldRetry: true, delayMs: 3000, nextAttempt: 2, exhausted: false });
    expect(planNotPaidRetry(2)).toEqual({ shouldRetry: true, delayMs: 5000, nextAttempt: 3, exhausted: false });
    expect(planNotPaidRetry(3)).toEqual({ shouldRetry: false, delayMs: 0, nextAttempt: 3, exhausted: true });
    expect(planNotPaidRetry(9).exhausted).toBe(true);
  });

  it('重试耗尽后显示重新查询按钮、允许返回订单列表且不出现支付成功文案', () => {
    const view = mapPaymentQueryOutcome(okResponse({
      code: 'WECHAT_PAY_NOT_PAID',
      result: 'not_paid',
      paid: false,
      order_status: 'pending_pay',
    }));
    const exhausted = markNotPaidExhausted(view);
    expect(exhausted.state).toBe('not_paid_exhausted');
    expect(exhausted.title).toBe('微信侧尚未确认');
    expect(exhausted.subtitle).toContain('已自动查询 3 次');
    expect(exhausted.canRetry).toBe(true);
    expect(exhausted.autoRetry).toBe(false);
    expect(exhausted.canPay).toBe(false);
    expect(exhausted.title).not.toContain('支付成功');
    expect(exhausted.subtitle).not.toContain('支付成功');
  });

  it('第 N 次自动重试文案展示当前次数', () => {
    const view = mapPaymentQueryOutcome(okResponse({
      code: 'WECHAT_PAY_NOT_PAID',
      result: 'not_paid',
      paid: false,
      order_status: 'pending_pay',
    }), { autoRetryAttempt: 2 });
    expect(view.subtitle).toContain('第 2/3 次');
  });
});

describe('429 倒计时', () => {
  it('Retry-After 解析与归一化', () => {
    expect(parseRetryAfterHeader({ 'retry-after': '60' })).toBe(60);
    expect(parseRetryAfterHeader({ 'Retry-After': ' 7 ' })).toBe(7);
    expect(parseRetryAfterHeader({ 'retry-after': '9999' })).toBe(300);
    expect(parseRetryAfterHeader({ 'retry-after': 'abc' })).toBeUndefined();
    expect(parseRetryAfterHeader({})).toBeUndefined();
    expect(parseRetryAfterHeader(null)).toBeUndefined();
    expect(normalizeRetryAfterSec(60)).toBe(60);
    expect(normalizeRetryAfterSec(undefined)).toBe(60);
    expect(normalizeRetryAfterSec(0)).toBe(60);
    expect(normalizeRetryAfterSec(-3)).toBe(60);
    expect(normalizeRetryAfterSec(999)).toBe(300);
  });

  it('倒计时逐秒递减到 0，期间禁用重试，归零后可重新查询', () => {
    let sec = 3;
    expect(sec).toBe(3);
    sec = tickCountdown(sec);
    expect(sec).toBe(2);
    sec = tickCountdown(sec);
    expect(sec).toBe(1);
    sec = tickCountdown(sec);
    expect(sec).toBe(0);
    expect(tickCountdown(0)).toBe(0);
    expect(rateLimitSubtitle(60)).toContain('60 秒');
    expect(rateLimitSubtitle(60)).toContain('暂不可重新查询');
    expect(rateLimitSubtitle(0)).toContain('可点击「重新查询」');
  });

  it('429 倒计时期间前台恢复不触发查询', () => {
    expect(canForegroundRequery({ state: 'rate_limited', resumeCount: 0, countdownSec: 30 })).toBe(false);
    expect(canForegroundRequery({ state: 'rate_limited', resumeCount: 0, countdownSec: 0 })).toBe(false);
  });
});

describe('前台恢复再查与上限', () => {
  it('非终态页面在前台恢复时允许再查，受上限限制', () => {
    for (const state of ['not_paid', 'not_paid_exhausted', 'timeout', 'error'] as const) {
      expect(canForegroundRequery({ state, resumeCount: 0, countdownSec: 0 })).toBe(true);
      expect(canForegroundRequery({ state, resumeCount: FOREGROUND_REQUERY_LIMIT - 1, countdownSec: 0 })).toBe(true);
      expect(canForegroundRequery({ state, resumeCount: FOREGROUND_REQUERY_LIMIT, countdownSec: 0 })).toBe(false);
      expect(canForegroundRequery({ state, resumeCount: 99, countdownSec: 0 })).toBe(false);
    }
    expect(canForegroundRequery({ state: 'timeout', resumeCount: 0, countdownSec: 0, limit: 1 })).toBe(true);
    expect(canForegroundRequery({ state: 'timeout', resumeCount: 1, countdownSec: 0, limit: 1 })).toBe(false);
  });

  it('终态或凭证失效不触发前台恢复再查', () => {
    for (const state of ['success', 'manual_review', 'anomaly_refund', 'trade_not_success', 'auth_required'] as const) {
      expect(canForegroundRequery({ state, resumeCount: 0, countdownSec: 0 })).toBe(false);
    }
    expect(canForegroundRequery({ state: '', resumeCount: 0, countdownSec: 0 })).toBe(false);
  });
});

describe('凭证失效不自动重试（接口层实测）', () => {
  const store = new Map<string, string>();

  beforeEach(() => {
    store.clear();
    vi.stubGlobal('wx', {
      getStorageSync: (k: string) => store.get(k) || '',
      setStorageSync: (k: string, v: string) => store.set(k, String(v)),
      removeStorageSync: (k: string) => store.delete(k),
    });
    saveSession('token-valid', '2027-01-01T00:00:00Z', {
      id: 1,
      user_no: 'U100001',
      nickname: '测试用户',
      avatar_url: '',
      phone_masked: '138****0000',
      member_level: '普通会员',
      points: 0,
      balance: 0,
      created_at: '2026-12-28T00:00:00Z',
    } as never);
  });

  afterEach(() => {
    setRawRequest(null);
    clearSession();
    vi.unstubAllGlobals();
  });

  it('403 FORBIDDEN 只请求一次查单即返回重新登录态，不触发重试', async () => {
    let calls = 0;
    setRawRequest(async ({ url }) => {
      if (url.includes('/query-payment')) {
        calls += 1;
        return { statusCode: 403, data: { code: 'FORBIDDEN', message: '无权操作该订单' } };
      }
      return { statusCode: 404, data: {} };
    });
    const outcome = await runPaymentQuery(123);
    expect(calls).toBe(1);
    expect(outcome.kind).toBe('error');
    if (outcome.kind === 'error') {
      expect(outcome.statusCode).toBe(403);
      expect(outcome.code).toBe('FORBIDDEN');
    }
    const view = mapPaymentQueryOutcome(outcome);
    expect(view.state).toBe('auth_required');
    expect(view.autoRetry).toBe(false);
    expect(view.canRetry).toBe(false);
    expect(shouldAutoRetryState(view.state)).toBe(false);
    expect(calls).toBe(1);
  });

  it('401 UNAUTHORIZED 刷新失败后直接返回重新登录态，不再重试查单', async () => {
    let queryCalls = 0;
    setRawRequest(async ({ url }) => {
      if (url.includes('/query-payment')) {
        queryCalls += 1;
        return { statusCode: 401, data: { code: 'UNAUTHORIZED', message: '登录态已失效' } };
      }
      if (url.includes('/mp/auth/refresh')) {
        return { statusCode: 401, data: { code: 'UNAUTHORIZED', message: '刷新令牌已失效' } };
      }
      return { statusCode: 404, data: {} };
    });
    const outcome = await runPaymentQuery('HP202612280000101');
    expect(queryCalls).toBe(1);
    expect(outcome.kind).toBe('error');
    const view = mapPaymentQueryOutcome(outcome);
    expect(view.state).toBe('auth_required');
    expect(view.autoRetry).toBe(false);
    expect(view.canRetry).toBe(false);
    expect(canForegroundRequery({ state: view.state, resumeCount: 0, countdownSec: 0 })).toBe(false);
  });

  it('429 响应头 Retry-After 透传到错误对象并进入倒计时态', async () => {
    setRawRequest(async () => ({
      statusCode: 429,
      data: { code: 'PAYMENT_QUERY_RATE_LIMITED', message: '查询支付状态过于频繁，请稍后重试' },
      headers: { 'Retry-After': '60' },
    }));
    const outcome = await runPaymentQuery(123);
    expect(outcome.kind).toBe('error');
    if (outcome.kind === 'error') {
      expect(outcome.statusCode).toBe(429);
      expect(outcome.retryAfterSec).toBe(60);
    }
    const view = mapPaymentQueryOutcome(outcome);
    expect(view.state).toBe('rate_limited');
    expect(view.countdownSec).toBe(60);
    expect(view.canRetry).toBe(true);
  });

  it('MpApiError 归类为错误结果而非抛出异常', () => {
    const outcome = classifyPaymentQueryError(new MpApiError(504, 'PAYMENT_QUERY_TIMEOUT', '超时'));
    expect(outcome).toEqual({ kind: 'error', statusCode: 504, code: 'PAYMENT_QUERY_TIMEOUT', message: '超时', retryAfterSec: undefined });
  });
});

describe('支付状态文案与异常退款识别', () => {
  it('区分待支付、已支付、已取消、异常退款中', () => {
    expect(paymentStatusLabel('pending_pay')).toBe('待支付');
    expect(paymentStatusLabel('paid')).toBe('已支付');
    expect(paymentStatusLabel('shipped')).toBe('已支付');
    expect(paymentStatusLabel('completed')).toBe('已支付');
    expect(paymentStatusLabel('cancelled')).toBe('已取消');
    expect(paymentStatusLabel('cancelled', true)).toBe('异常退款中');
  });

  it('已取消订单存在未完成异常退款时识别为异常退款中', () => {
    expect(isAnomalyRefunding({
      status: 'cancelled',
      refunds: [{ after_sale_id: null, status: 'pending' }],
    })).toBe(true);
    expect(isAnomalyRefunding({
      status: 'cancelled',
      refunds: [{ after_sale_id: null, status: 'success' }],
    })).toBe(false);
    expect(isAnomalyRefunding({
      status: 'cancelled',
      refunds: [],
      logs: [{ action: 'payment_anomaly_refund' }],
    })).toBe(true);
    expect(isAnomalyRefunding({ status: 'paid', refunds: [{ after_sale_id: null, status: 'pending' }] })).toBe(false);
  });
});
