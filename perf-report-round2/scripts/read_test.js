// Read-path load test: mini-program home decoration : category product list : product detail = 1:3:6.
// Closed model: constant VUs, one request per iteration + fixed think time.
// Warmup and steady-state are separate k6 invocations (warmup results discarded; steady is measured).
import http from 'k6/http';
import exec from 'k6/execution';
import { Counter, Rate, Trend } from 'k6/metrics';
import { sleep } from 'k6';

const catalog = JSON.parse(open('/tmp/perf-work2/catalog.json'));
const API = __ENV.API_BASE || 'http://127.0.0.1:18510';
const THINK_MS = Number(__ENV.THINK_MS || 100);
const ABORT = __ENV.ABORT === '1';
const SUMMARY_OUT = __ENV.SUMMARY_OUT || '/tmp/perf-work2/read_summary.json';
const BUCKETS = 20;
const STAGGER_MS = Number(__ENV.STAGGER_MS || 3000);
const VUS_ENV = Number(__ENV.VUS || 10);
const START_MS = Date.now();

const reqs = new Counter('req_total');
const errs = new Counter('err_total');
const netErrs = new Counter('err_network');
const bodyErrs = new Counter('err_body_invalid');
const status4xx = new Counter('status_4xx');
const status5xx = new Counter('status_5xx');
const status2xx = new Counter('status_2xx');
const errorRate = new Rate('read_error_rate');
const reqHome = new Counter('req_home');
const reqList = new Counter('req_list');
const reqDetail = new Counter('req_detail');
const errHome = new Counter('err_home');
const errList = new Counter('err_list');
const errDetail = new Counter('err_detail');
const durAll = new Trend('dur_all', true);
const durHome = new Trend('dur_home', true);
const durList = new Trend('dur_list', true);
const durDetail = new Trend('dur_detail', true);

const bTotal = [];
const bErr = [];
const bDur = [];
for (let i = 0; i < BUCKETS; i++) {
  const p = `b_${String(i).padStart(2, '0')}`;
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
        read_error_rate: [{ threshold: 'rate<0.05', abortOnFail: true, delayAbortEval: '10s' }],
        dur_all: [{ threshold: 'p(95)<5000', abortOnFail: true, delayAbortEval: '10s' }],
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
  const slot = (vu * 7 + iter) % 10;
  let kind;
  let url;
  if (slot === 0) {
    kind = 'home';
    url = `${API}/api/page/home`;
  } else if (slot < 4) {
    kind = 'list';
    const cat = catalog.categories[(vu + iter) % catalog.categories.length];
    const page = 1 + ((vu + iter) % 3);
    url = `${API}/mp/products?category_id=${cat.id}&page=${page}&page_size=20&sort=comprehensive`;
  } else {
    kind = 'detail';
    const pid = catalog.product_ids[(vu * 13 + iter * 17) % catalog.product_ids.length];
    url = `${API}/mp/products/${pid}`;
  }

  const params = { timeout: '15s', tags: { ep: kind } };
  let res = null;
  let netError = false;
  try {
    res = http.get(url, params);
  } catch (e) {
    netError = true;
  }
  const duration = res && res.timings ? res.timings.duration : 0;
  let ok = false;
  let bodyInvalid = false;
  const status = res ? res.status : 0;

  if (!netError && res && status === 200) {
    try {
      const body = res.json();
      if (kind === 'home') ok = Array.isArray(body.blocks) && body.page_id > 0;
      else if (kind === 'list') ok = Array.isArray(body.items) && body.items.length > 0 && body.inventory_connected === true;
      else ok = body.id > 0 && Array.isArray(body.skus) && body.skus.length > 0 && body.inventory_connected === true;
    } catch (e) {
      ok = false;
    }
    if (!ok) bodyInvalid = true;
  }

  reqs.add(1);
  if (kind === 'home') reqHome.add(1);
  else if (kind === 'list') reqList.add(1);
  else reqDetail.add(1);

  durAll.add(duration);
  if (kind === 'home') durHome.add(duration);
  else if (kind === 'list') durList.add(duration);
  else durDetail.add(duration);

  if (status > 0) {
    if (status >= 200 && status < 300) status2xx.add(1);
    else if (status >= 400 && status < 500) status4xx.add(1);
    else if (status >= 500) status5xx.add(1);
  }
  if (netError || status === 0) netErrs.add(1);
  if (bodyInvalid) bodyErrs.add(1);
  const failed = !(status === 200 && ok);
  if (failed) {
    errs.add(1);
    if (kind === 'home') errHome.add(1);
    else if (kind === 'list') errList.add(1);
    else errDetail.add(1);
  }
  errorRate.add(failed);

  const b = Math.max(0, Math.min(BUCKETS - 1, Math.floor((Date.now() - START_MS) / 10000)));
  bTotal[b].add(1);
  bDur[b].add(duration);
  if (failed) bErr[b].add(1);

  if (THINK_MS > 0) sleep(THINK_MS / 1000);
}

export function handleSummary(data) {
  const m = data.metrics;
  const v = (name, stat) => (m[name] && m[name].values ? m[name].values[stat] : undefined);
  const out = {
    summary: JSON.stringify(data, null, 2),
  };
  const line = [
    `read summary: req=${v('req_total', 'count')}`,
    `errRate=${v('read_error_rate', 'rate')}`,
    `p95=${v('dur_all', 'p(95)')}ms`,
    `p99=${v('dur_all', 'p(99)')}ms`,
  ].join(' ');
  out.stdout = line + '\n';
  return {
    [SUMMARY_OUT]: out.summary,
    stdout: out.stdout,
  };
}
