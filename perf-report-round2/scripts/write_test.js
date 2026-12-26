// Write-path load test: create order (locks real stock) -> mock WeChat pay notify (signature
// produced by a local mock-platform sidecar) -> server deducts stock & runs paid side effects.
// Closed model: constant VUs; each VU owns a dedicated C-end token/user and unique nonces.
import http from 'k6/http';
import exec from 'k6/execution';
import { Counter, Rate, Trend } from 'k6/metrics';
import { sleep } from 'k6';
import { SharedArray } from 'k6/data';

const catalog = JSON.parse(open('/tmp/perf-work2/catalog.json'));
const tokens = new SharedArray('tokens', () => JSON.parse(open('/tmp/perf-work2/tokens.json')));
const API = __ENV.API_BASE || 'http://127.0.0.1:18510';
const SIGN_PORTS = (__ENV.SIGN_PORTS || '18511,18512,18513').split(',').map((s) => Number(s.trim()));
const THINK_MS = Number(__ENV.THINK_MS || 200);
const HOT_RATIO = Number(__ENV.HOT_RATIO || 0.7);
const RUN_TAG = __ENV.RUN_TAG || 'w';
const ABORT = __ENV.ABORT === '1';
const SUMMARY_OUT = __ENV.SUMMARY_OUT || '/tmp/perf-work2/write_summary.json';
const BUCKETS = 20;
const STAGGER_MS = Number(__ENV.STAGGER_MS || 3000);
const VUS_ENV = Number(__ENV.VUS || 10);
const START_MS = Date.now();

const iters = new Counter('write_iterations');
const okCount = new Counter('write_success');
const failCount = new Counter('write_fail');
const failOrder4xx = new Counter('fail_order_4xx');
const failOrder5xx = new Counter('fail_order_5xx');
const failOrderNet = new Counter('fail_order_network');
const failOrderBody = new Counter('fail_order_body');
const failSign = new Counter('fail_sign_sidecar');
const failNotify4xx = new Counter('fail_notify_4xx');
const failNotify5xx = new Counter('fail_notify_5xx');
const failNotifyNet = new Counter('fail_notify_network');
const failNotifyBody = new Counter('fail_notify_body');
const anomalies = new Counter('notify_anomaly');
const errorRate = new Rate('write_error_rate');
const orderDur = new Trend('write_order_ms', true);
const signDur = new Trend('write_sign_ms', true);
const notifyDur = new Trend('write_notify_ms', true);
const chainDur = new Trend('write_chain_ms', true);
const sutDur = new Trend('write_sut_ms', true);

const bTotal = [];
const bErr = [];
const bDur = [];
for (let i = 0; i < BUCKETS; i++) {
  const p = `w_${String(i).padStart(2, '0')}`;
  bTotal.push(new Counter(`${p}_total`));
  bErr.push(new Counter(`${p}_error`));
  bDur.push(new Trend(`${p}_ms`, true));
}

export const options = {
  vus: Number(__ENV.VUS || 10),
  duration: __ENV.DURATION || '180s',
  summaryTrendStats: ['avg', 'min', 'med', 'max', 'p(90)', 'p(95)', 'p(99)'],
  thresholds: ABORT
    ? {
        write_error_rate: [{ threshold: 'rate<0.05', abortOnFail: true, delayAbortEval: '10s' }],
        write_chain_ms: [{ threshold: 'p(95)<5000', abortOnFail: true, delayAbortEval: '10s' }],
        write_order_ms: [{ threshold: 'p(95)<5000', abortOnFail: true, delayAbortEval: '10s' }],
        write_notify_ms: [{ threshold: 'p(95)<5000', abortOnFail: true, delayAbortEval: '10s' }],
      }
    : {},
};

function vuId() {
  try { return exec.vu.idInTest; } catch (e) { return __VU || 1; }
}
function iterId() {
  try { return exec.vu.iterationInInstance; } catch (e) { return __ITER || 0; }
}

export default function () {
  const vu = vuId();
  const iter = iterId();
  if (iter === 0 && STAGGER_MS > 0) {
    sleep((((vu - 1) % VUS_ENV) / Math.max(1, VUS_ENV)) * (STAGGER_MS / 1000));
  }
  // Warmup and steady use distinct RUN_TAG values, so the composite key is globally unique.
  const nonce = `${RUN_TAG}-${vu}-${iter}`.slice(0, 64);
  const txnId = `T${RUN_TAG}${vu}x${iter}`.slice(0, 60);
  const user = tokens[(vu - 1) % tokens.length];

  const r = Math.random();
  let skuId;
  if (r < HOT_RATIO) {
    skuId = catalog.hot_sku_ids[Math.floor(Math.random() * catalog.hot_sku_ids.length)];
  } else {
    skuId = catalog.all_sku_ids[Math.floor(Math.random() * catalog.all_sku_ids.length)];
  }

  const t0 = Date.now();
  let failed = false;
  let sutMs = 0;
  let orderOk = false;

  // 1) create order
  const orderBody = JSON.stringify({ sku_id: skuId, qty: 1, address_id: user.address_id, nonce });
  let orderRes = null;
  let orderNetErr = false;
  try {
    orderRes = http.post(`${API}/mp/orders`, orderBody, {
      timeout: '20s',
      headers: { 'content-type': 'application/json', authorization: `Bearer ${user.token}` },
      tags: { step: 'order' },
    });
  } catch (e) {
    orderNetErr = true;
  }
  const orderMs = orderRes && orderRes.timings ? orderRes.timings.duration : 0;
  sutMs += orderMs;
  orderDur.add(orderMs);

  let orderNo = null;
  let payAmount = 0;
  if (orderNetErr || !orderRes || orderRes.status === 0) {
    failOrderNet.add(1);
    failed = true;
  } else if (orderRes.status >= 400 && orderRes.status < 500) {
    failOrder4xx.add(1);
    failed = true;
  } else if (orderRes.status >= 500) {
    failOrder5xx.add(1);
    failed = true;
  } else if (orderRes.status !== 200) {
    failOrder5xx.add(1);
    failed = true;
  } else {
    try {
      const ob = orderRes.json();
      if (ob.order_no && /^HP[0-9]{16}$/.test(ob.order_no) && ob.pay_amount > 0 && ob.status === 'pending_pay') {
        orderNo = ob.order_no;
        payAmount = ob.pay_amount;
        orderOk = true;
      } else {
        failOrderBody.add(1);
        failed = true;
      }
    } catch (e) {
      failOrderBody.add(1);
      failed = true;
    }
  }

  // 2) + 3) sign with mock platform and post real notify endpoint
  if (orderOk) {
    const signPort = SIGN_PORTS[(vu - 1) % SIGN_PORTS.length];
    const signReq = JSON.stringify({ outTradeNo: orderNo, transactionId: txnId, amountCents: payAmount });
    let signRes = null;
    let signNetErr = false;
    const st0 = Date.now();
    try {
      signRes = http.post(`http://127.0.0.1:${signPort}/sign`, signReq, {
        timeout: '15s',
        headers: { 'content-type': 'application/json' },
        tags: { step: 'sign' },
      });
    } catch (e) {
      signNetErr = true;
    }
    const signMs = Date.now() - st0;
    signDur.add(signMs);

    let signed = null;
    if (!signNetErr && signRes && signRes.status === 200) {
      try { signed = signRes.json(); } catch (e) { signed = null; }
    }
    if (!signed || !signed.rawBody || !signed.headers) {
      failSign.add(1);
      failed = true;
    } else {
      let notifyRes = null;
      let notifyNetErr = false;
      try {
        notifyRes = http.post(`${API}/mp/payments/wechat/notify`, signed.rawBody, {
          timeout: '20s',
          headers: {
            'content-type': 'application/json',
            'Wechatpay-Timestamp': signed.headers['Wechatpay-Timestamp'],
            'Wechatpay-Nonce': signed.headers['Wechatpay-Nonce'],
            'Wechatpay-Signature': signed.headers['Wechatpay-Signature'],
            'Wechatpay-Serial': signed.headers['Wechatpay-Serial'],
          },
          tags: { step: 'notify' },
        });
      } catch (e) {
        notifyNetErr = true;
      }
      const notifyMs = notifyRes && notifyRes.timings ? notifyRes.timings.duration : 0;
      sutMs += notifyMs;
      notifyDur.add(notifyMs);
      if (notifyNetErr || !notifyRes || notifyRes.status === 0) {
        failNotifyNet.add(1);
        failed = true;
      } else if (notifyRes.status >= 400 && notifyRes.status < 500) {
        failNotify4xx.add(1);
        failed = true;
      } else if (notifyRes.status >= 500) {
        failNotify5xx.add(1);
        failed = true;
      } else if (notifyRes.status !== 200) {
        failNotify5xx.add(1);
        failed = true;
      } else {
        try {
          const nb = notifyRes.json();
          if (nb.result !== 'success' || nb.order_status !== 'paid') {
            failNotifyBody.add(1);
            failed = true;
          } else if (nb.anomaly) {
            anomalies.add(1);
            failed = true;
          }
        } catch (e) {
          failNotifyBody.add(1);
          failed = true;
        }
      }
    }
  }

  const chainMs = Date.now() - t0;
  chainDur.add(chainMs);
  sutDur.add(sutMs);
  iters.add(1);
  if (failed) failCount.add(1);
  else okCount.add(1);
  errorRate.add(failed);

  const b = Math.max(0, Math.min(BUCKETS - 1, Math.floor((Date.now() - START_MS) / 10000)));
  bTotal[b].add(1);
  bDur[b].add(chainMs);
  if (failed) bErr[b].add(1);

  if (THINK_MS > 0) sleep(THINK_MS / 1000);
}

export function handleSummary(data) {
  const m = data.metrics;
  const v = (name, stat) => (m[name] && m[name].values ? m[name].values[stat] : undefined);
  const out = JSON.stringify(data, null, 2);
  const line = [
    `write summary: iters=${v('write_iterations', 'count')}`,
    `ok=${v('write_success', 'count')}`,
    `errRate=${v('write_error_rate', 'rate')}`,
    `chainP95=${v('write_chain_ms', 'p(95)')}ms`,
    `chainP99=${v('write_chain_ms', 'p(99)')}ms`,
    `orderP95=${v('write_order_ms', 'p(95)')}ms`,
    `notifyP95=${v('write_notify_ms', 'p(95)')}ms`,
  ].join(' ');
  return {
    [SUMMARY_OUT]: out,
    stdout: line + '\n',
  };
}
