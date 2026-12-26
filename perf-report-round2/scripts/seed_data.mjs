#!/usr/bin/env node
// Seeds an isolated perf environment via real HTTP APIs (no direct writes except none).
// Creates: 500 published products / 2000 SKUs (initial stock 100000 each),
// home decoration page with blocks, and 1000 C-end users with tokens + addresses.
import fs from 'node:fs';

const API = process.env.API_BASE || 'http://127.0.0.1:18510';
const ADMIN_PHONE = process.env.E2E_ADMIN_PHONE || '13800000001';
const ADMIN_PASSWORD = process.env.E2E_ADMIN_PASSWORD || 'AdminPass1';
const OUT_DIR = '/tmp/perf-work2';
const RUN_TAG = process.env.SEED_TAG || `p${Date.now().toString(36)}`;

const PRODUCT_COUNT = Number(process.env.SEED_PRODUCTS || 500);
const SKUS_PER_PRODUCT = 4;
const USER_COUNT = Number(process.env.SEED_USERS || 1000);
const INITIAL_STOCK = Number(process.env.SEED_STOCK || 100000);
const CHILD_CATEGORIES = 10;

let adminToken = '';
function adminHeaders() {
  return { 'content-type': 'application/json', authorization: `Bearer ${adminToken}` };
}

async function api(method, pathname, body, token, timeoutMs = 30000) {
  const ctl = new AbortController();
  const timer = setTimeout(() => ctl.abort(), timeoutMs);
  try {
    const res = await fetch(`${API}${pathname}`, {
      method,
      headers: {
        'content-type': 'application/json',
        ...(token ? { authorization: `Bearer ${token}` } : {}),
      },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: ctl.signal,
    });
    const text = await res.text();
    let data = {};
    try { data = text ? JSON.parse(text) : {}; } catch { data = { raw: text }; }
    return { status: res.status, body: data };
  } finally {
    clearTimeout(timer);
  }
}

async function adminApi(method, pathname, body) {
  return api(method, pathname, body, adminToken);
}

async function mustAdmin(method, pathname, body) {
  const r = await adminApi(method, pathname, body);
  if (r.status < 200 || r.status >= 300) {
    throw new Error(`${method} ${pathname} -> ${r.status} ${JSON.stringify(r.body).slice(0, 500)}`);
  }
  return r.body;
}

async function pool(items, concurrency, worker, label) {
  let next = 0;
  let done = 0;
  const total = items.length;
  const t0 = Date.now();
  async function run() {
    for (;;) {
      const idx = next++;
      if (idx >= total) return;
      await worker(items[idx], idx);
      done++;
      if (done % 50 === 0 || done === total) {
        console.log(`[${label}] ${done}/${total} (${((Date.now() - t0) / 1000).toFixed(1)}s)`);
      }
    }
  }
  await Promise.all(Array.from({ length: concurrency }, run));
}

function imageInput() {
  return {
    url: 'http://127.0.0.1:18510/static/perf-placeholder.png',
    width: 800,
    height: 800,
    size_bytes: 9002,
    mime: 'image/png',
  };
}

async function main() {
  const login = await api('POST', '/admin/auth/login', { phone: ADMIN_PHONE, password: ADMIN_PASSWORD });
  if (login.status !== 200 || !login.body.token) {
    throw new Error(`admin login failed: ${login.status} ${JSON.stringify(login.body)}`);
  }
  if (login.body.must_change_password) throw new Error('admin must change password');
  adminToken = login.body.token;

  // 1) categories
  const catRes = await mustAdmin('GET', '/admin/categories');
  let allCats = catRes.items || [];
  const parentName = '性能测试分类';
  let parent = allCats.find((c) => c.level === 1 && c.name === parentName);
  if (!parent) {
    parent = await mustAdmin('POST', '/admin/categories', {
      parent_id: null, name: parentName, sort_no: 90, status: 1, image: imageInput(),
    });
    allCats.push(parent);
  }
  const childCats = [];
  for (let i = 0; i < CHILD_CATEGORIES; i++) {
    const name = `分类${String(i + 1).padStart(2, '0')}`;
    let child = allCats.find((c) => c.level === 2 && c.parent_id === parent.id && c.name === name);
    if (!child) {
      child = await mustAdmin('POST', '/admin/categories', {
        parent_id: parent.id, name, sort_no: (i + 1) * 10, status: 1, image: imageInput(),
      });
      allCats.push(child);
    }
    childCats.push(child);
  }
  console.log(`categories ready: parent=${parent.id}, children=${childCats.map((c) => c.id).join(',')}`);

  // 2) products (resume by spu_code)
  const existing = await mustAdmin('GET', '/admin/products?page=1&page_size=1');
  console.log(`existing products total=${existing.total}`);

  const specs = [];
  for (let i = 0; i < PRODUCT_COUNT; i++) {
    const cat = childCats[i % childCats.length];
    const basePrice = 9900 + (i % 20) * 500;
    specs.push({
      index: i,
      spu: `PERF-${String(i + 1).padStart(4, '0')}`,
      name: `性能测试商品${String(i + 1).padStart(4, '0')} 精选基础款`,
      category_id: cat.id,
      basePrice,
    });
  }

  const products = new Array(PRODUCT_COUNT).fill(null);
  // Preload any existing created products in this namespace.
  const existingList = await mustAdmin('GET', `/admin/products?keyword=${encodeURIComponent('性能测试商品')}&page=1&page_size=100`);
  const existingBySpu = new Map((existingList.items || []).map((p) => [p.spu_code, p]));
  let page = 2;
  for (;;) {
    const res = await mustAdmin('GET', `/admin/products?keyword=${encodeURIComponent('性能测试商品')}&page=${page}&page_size=100`);
    if (!res.items || res.items.length === 0) break;
    for (const p of res.items) existingBySpu.set(p.spu_code, p);
    if (!res.has_more) break;
    page++;
  }

  await pool(specs, 8, async (spec) => {
    let prodId;
    const pre = existingBySpu.get(spec.spu);
    if (pre) {
      prodId = pre.id;
      if (pre.status !== 'on_sale') {
        await mustAdmin('POST', `/admin/products/${prodId}/publish`);
      }
    } else {
      const skus = [];
      let k = 0;
      for (const color of ['经典黑', '云朵白']) {
        for (const size of ['M', 'L']) {
          skus.push({
            code: `PF${String(spec.index + 1).padStart(4, '0')}-${k + 1}`,
            price_cents: spec.basePrice + k * 500,
            // Product create API caps initial_stock at 999; the rest is topped up
            // via the real stock-in document API right after publishing.
            initial_stock: 999,
            spec_values: [color, size],
          });
          k++;
        }
      }
      const created = await mustAdmin('POST', '/admin/products', {
        name: spec.name,
        spu_code: spec.spu,
        category_id: spec.category_id,
        main_image: imageInput(),
        images: [imageInput()],
        detail_html: `<p>性能压测隔离数据 ${spec.spu}</p>`,
        spec_groups: [
          { name: '颜色', values: ['经典黑', '云朵白'] },
          { name: '尺码', values: ['M', 'L'] },
        ],
        skus,
      });
      prodId = created.id;
      const pub = await mustAdmin('POST', `/admin/products/${prodId}/publish`);
      if (pub.status !== 'on_sale') throw new Error(`publish failed for ${spec.spu}: ${JSON.stringify(pub).slice(0, 200)}`);
    }
    let detail = await mustAdmin('GET', `/admin/products/${prodId}`);
    let skuList = (detail.skus || []).map((s) => ({ id: s.id, price_cents: s.price_cents, code: s.code }));
    if (skuList.length !== SKUS_PER_PRODUCT) {
      throw new Error(`product ${spec.spu} sku count=${skuList.length}`);
    }
    const topUp = INITIAL_STOCK - 999;
    if (topUp > 0 && (detail.stock_total ?? 0) < INITIAL_STOCK) {
      const doc = await mustAdmin('POST', '/admin/inventory/in', {
        remark: `perf topup ${spec.spu}`,
        items: skuList.map((s) => ({ sku_id: s.id, qty: topUp })),
      });
      await mustAdmin('POST', `/admin/inventory/in/${doc.id}/submit`, {});
      detail = await mustAdmin('GET', `/admin/products/${prodId}`);
      skuList = (detail.skus || []).map((s) => ({ id: s.id, price_cents: s.price_cents, code: s.code }));
    }
    if ((detail.stock_total ?? 0) !== INITIAL_STOCK * SKUS_PER_PRODUCT) {
      throw new Error(`product ${spec.spu} stock_total=${detail.stock_total}`);
    }
    products[spec.index] = {
      id: prodId,
      category_id: spec.category_id,
      sku_ids: skuList.map((s) => s.id),
      skus: skuList,
    };
  }, 'products');

  const catalog = {
    run_tag: RUN_TAG,
    parent_category_id: parent.id,
    categories: childCats.map((c) => ({ id: c.id, name: c.name })),
    products,
    hot_sku_ids: products.slice(0, 20).flatMap((p) => p.sku_ids),
    all_sku_ids: products.flatMap((p) => p.sku_ids),
    product_ids: products.map((p) => p.id),
  };
  fs.writeFileSync(`${OUT_DIR}/catalog.json`, JSON.stringify(catalog));
  console.log(`catalog saved: products=${products.length} skus=${catalog.all_sku_ids.length}`);

  // 3) home decoration page
  const pagesRes = await mustAdmin('GET', '/admin/pages');
  const pageItems = pagesRes.items || pagesRes.pages || [];
  const home = pageItems.find((p) => p.is_home) || pageItems[0];
  if (!home) throw new Error(`no micro_page found: ${JSON.stringify(pagesRes).slice(0, 300)}`);
  const blocks = [
    { type: 'notice', props: { text: 'HOPE 严选 · 性能压测专用首页 · 满 99 包邮', mode: 'scroll' } },
    { type: 'goods', props: { mode: 'manual', columns: 2, product_ids: products.slice(0, 6).map((p) => p.id) } },
    { type: 'goods', props: { mode: 'category', columns: 2, category_id: childCats[0].id } },
    { type: 'goods', props: { mode: 'category', columns: 2, category_id: childCats[1].id } },
  ];
  const cur = await mustAdmin('GET', `/admin/pages/${home.id}`);
  const patch = await mustAdmin('PATCH', `/admin/pages/${home.id}`, { blocks, autosave: false });
  const baseVersion = cur.published_version_no ?? 0;
  const pubRes = await adminApi('POST', `/admin/pages/${home.id}/publish`, {
    base_version: baseVersion,
    idempotency_key: `perf_home_${RUN_TAG}`.slice(0, 60),
  });
  if (pubRes.status !== 200) {
    throw new Error(`publish home failed: ${pubRes.status} ${JSON.stringify(pubRes.body).slice(0, 400)}`);
  }
  const mpHome = await api('GET', '/api/page/home');
  if (mpHome.status !== 200 || !Array.isArray(mpHome.body.blocks) || mpHome.body.blocks.length < 4) {
    throw new Error(`mp home invalid: ${mpHome.status} ${JSON.stringify(mpHome.body).slice(0, 300)}`);
  }
  console.log(`home page ready: id=${home.id} version=${mpHome.body.version_no} blocks=${mpHome.body.blocks.length} bytes=${JSON.stringify(mpHome.body).length}`);

  // 4) C-end users + tokens + addresses
  const users = new Array(USER_COUNT).fill(null);
  await pool(Array.from({ length: USER_COUNT }, (_, i) => i), 12, async (i) => {
    const openid = `perf_${RUN_TAG}_${i}`;
    const phone = `139${String(i + 1).padStart(8, '0')}`;
    const nowSec = Math.floor(Date.now() / 1000);
    const nonce = `${RUN_TAG}_${i}_${Date.now().toString(36)}`;
    const r = await api('POST', '/mp/auth/login', {
      code: `mock-login:${nowSec}:${openid}:${nonce}`,
      phone_code: `mock-phone:${nowSec}:${phone}:${nonce}`,
      agreed_terms: true,
      agreed_privacy: true,
    });
    if (r.status !== 200 || !r.body.token) {
      throw new Error(`mp login ${i} failed: ${r.status} ${JSON.stringify(r.body).slice(0, 300)}`);
    }
    const token = r.body.token;
    const addr = await api('POST', '/mp/addresses', {
      receiver: `测试用户${String(i + 1).padStart(3, '0')}`,
      phone: `138${String(i + 1).padStart(8, '0')}`,
      province: '浙江省',
      city: '杭州市',
      district: '西湖区',
      detail: '文三路 90 号 3 幢 502 室',
      is_default: true,
    }, token);
    if (addr.status !== 200 || !addr.body.id) {
      throw new Error(`create address ${i} failed: ${addr.status} ${JSON.stringify(addr.body).slice(0, 300)}`);
    }
    users[i] = {
      token,
      user_id: r.body.user?.id,
      user_no: r.body.user?.user_no,
      address_id: addr.body.id,
      openid,
    };
  }, 'users');

  fs.writeFileSync(`${OUT_DIR}/tokens.json`, JSON.stringify(users));
  console.log(`tokens saved: users=${users.length}`);
  fs.writeFileSync(`${OUT_DIR}/seed_meta.json`, JSON.stringify({
    run_tag: RUN_TAG,
    products: products.length,
    skus: catalog.all_sku_ids.length,
    users: users.length,
    home_page_id: home.id,
    home_version: mpHome.body.version_no,
    initial_stock: INITIAL_STOCK,
    seeded_at: new Date().toISOString(),
  }, null, 2));
}

main().catch((err) => {
  console.error('SEED FAILED:', err);
  process.exit(1);
});
