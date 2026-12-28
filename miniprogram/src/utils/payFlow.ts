import { fetchMpOrder, prepayMpOrder, type OrderDetail, type PrepayResponse } from '../api/order';
import { orderActionErrorText } from './order';

export interface PayFlowResult {
  /**
   * query：微信支付调起成功，但订单是否已支付必须以服务端主动查单结果为准，
   * 由支付结果页调用 POST /mp/orders/{id}/query-payment 后再决定页面态。
   */
  outcome: 'query' | 'cancel' | 'fail';
  order: OrderDetail | null;
  message: string;
  adapter: string;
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

/**
 * 下单后或待支付订单再次发起支付。
 * 真实 JSAPI 参数全部来自后端 /pay 预支付；wx.requestPayment 成功只代表微信收银台完成，
 * 不代表订单已入账，绝不直接判定「支付成功」，必须由结果页调用主动查单接口确认。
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

  return {
    outcome: 'query',
    order: null,
    message: '微信收银台已完成，正在向微信查询支付结果…',
    adapter: prepay.adapter,
  };
}
