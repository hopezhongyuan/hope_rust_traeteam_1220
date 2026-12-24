import { fetchMpOrder, prepayMpOrder, type OrderDetail, type PrepayResponse } from '../api/order';
import { MOCK_NOTIFY_BRIDGE_URL } from '../config';
import { orderActionErrorText } from './order';

export interface PayFlowResult {
  outcome: 'paid' | 'cancel' | 'fail' | 'pending';
  order: OrderDetail | null;
  message: string;
  adapter: string;
}

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function invokeRequestPayment(prepay: PrepayResponse): Promise<'success' | 'cancel' | 'fail'> {
  return new Promise((resolve) => {
    if (typeof wx.requestPayment !== 'function') {
      resolve('fail');
      return;
    }
    wx.requestPayment({
      timeStamp: prepay.time_stamp,
      nonceStr: prepay.nonce_str,
      package: prepay.package,
      signType: (prepay.sign_type || 'RSA') as 'RSA',
      paySign: prepay.pay_sign,
      success: () => resolve('success'),
      fail: (err) => {
        const msg = String(err?.errMsg || '');
        resolve(msg.includes('cancel') ? 'cancel' : 'fail');
      },
    });
  });
}

/** 本地 mock 适配层：客户端调起“支付”成功后，触发带官方 v3 签名与加密的模拟回调桥，仍由后端验签入账。 */
function bridgeMockNotify(prepay: PrepayResponse): Promise<boolean> {
  return new Promise((resolve) => {
    try {
      wx.request({
        url: MOCK_NOTIFY_BRIDGE_URL,
        method: 'POST',
        timeout: 10000,
        header: { 'Content-Type': 'application/json', Accept: 'application/json' },
        data: { order_no: prepay.order_no, amount_cents: prepay.pay_amount },
        success: (res) => resolve(res.statusCode >= 200 && res.statusCode < 300),
        fail: () => resolve(false),
      });
    } catch {
      resolve(false);
    }
  });
}

async function pollOrderTerminal(orderRef: string | number, attempts = 8): Promise<OrderDetail | null> {
  let last: OrderDetail | null = null;
  for (let i = 0; i < attempts; i++) {
    try {
      const detail = await fetchMpOrder(orderRef);
      last = detail;
      if (detail.status !== 'pending_pay') return detail;
    } catch {
      // 弱网轮询继续尝试
    }
    await delay(380);
  }
  return last;
}

/**
 * 下单后或待支付订单再次发起支付。
 * 真实 JSAPI 参数全部来自后端 /pay 预支付；结果始终以服务端订单详情为准。
 */
export async function runOrderPayFlow(orderRef: string | number): Promise<PayFlowResult> {
  let prepay: PrepayResponse;
  try {
    prepay = await prepayMpOrder(orderRef);
  } catch (err) {
    let current: OrderDetail | null = null;
    try { current = await fetchMpOrder(orderRef); } catch { /* ignore */ }
    return { outcome: 'fail', order: current, message: orderActionErrorText(err, '预支付发起失败，请稍后重试'), adapter: '' };
  }

  const action = await invokeRequestPayment(prepay);
  if (action === 'cancel') {
    const current = await fetchMpOrder(orderRef).catch(() => null);
    return { outcome: 'cancel', order: current, message: '你已取消本次支付，订单保留 30 分钟，可重新支付或取消订单。', adapter: prepay.adapter };
  }
  if (action === 'fail') {
    const current = await fetchMpOrder(orderRef).catch(() => null);
    return { outcome: 'fail', order: current, message: '支付调起失败或未完成，订单仍保留在待支付状态，可重新发起支付。', adapter: prepay.adapter };
  }

  if (prepay.adapter === 'mock') {
    await bridgeMockNotify(prepay);
  }
  const settled = await pollOrderTerminal(orderRef, 8);
  if (settled && settled.status !== 'pending_pay' && settled.status !== 'cancelled') {
    return { outcome: 'paid', order: settled, message: '支付成功', adapter: prepay.adapter };
  }
  if (settled?.status === 'cancelled') {
    return { outcome: 'fail', order: settled, message: '订单已取消，如已扣款将由异常退款原路退回。', adapter: prepay.adapter };
  }
  return {
    outcome: 'pending',
    order: settled,
    message: '支付结果确认中：暂未收到支付成功回调，可稍后点击刷新或重新支付查询终态。',
    adapter: prepay.adapter,
  };
}
