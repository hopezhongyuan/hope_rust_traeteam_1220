#!/usr/bin/env node
/**
 * 通过真实 /admin/* 接口写入 01 演示数据（可重复执行，按名称 / SPU 编码幂等跳过）。
 * 不写数据库、不绕过网关：分类图与商品图均使用 ImageInput.url 契约字段。
 */
import fs from 'node:fs';
import path from 'node:path';

const API = process.env.API_BASE_URL || 'http://127.0.0.1:8080';
const WEB_ORIGIN = process.env.WEB_ORIGIN || 'http://127.0.0.1:5173';
const ADMIN_PHONE = process.env.ADMIN_PHONE || process.env.E2E_ADMIN_PHONE || '13800000001';
const ADMIN_PASSWORD = process.env.ADMIN_PASSWORD || process.env.E2E_ADMIN_PASSWORD || 'AdminPass1';
let headers = { 'content-type': 'application/json' };

async function loginAdmin() {
  const res = await fetch(`${API}/admin/auth/login`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ phone: ADMIN_PHONE, password: ADMIN_PASSWORD }),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok || !data.token) {
    throw new Error(`管理员登录失败：${res.status} ${JSON.stringify(data)}`);
  }
  if (data.must_change_password) {
    throw new Error('种子超管仍处于首次登录强制改密状态，请先通过改密接口修改密码后再执行 seed-demo');
  }
  headers = { 'content-type': 'application/json', authorization: `Bearer ${data.token}` };
}

async function req(method, pathname, body) {
  const res = await fetch(`${API}${pathname}`, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    throw new Error(`${method} ${pathname} -> ${res.status} ${JSON.stringify(data)}`);
  }
  return data;
}

function seedImage(name) {
  const file = path.resolve('admin-web/public/seed', `${name}.png`);
  const sizeBytes = fs.statSync(file).size;
  return {
    url: `${WEB_ORIGIN}/seed/${name}.png`,
    width: 800,
    height: 800,
    size_bytes: sizeBytes,
    mime: 'image/png',
  };
}

async function main() {
  await loginAdmin();
  let catRes = await req('GET', '/admin/categories');
  const cats = catRes.items;

  const groups = [
    { name: '女装', sort_no: 10, img: 'cat-knit', subs: [
      { name: '连衣裙', sort_no: 10, img: 'cat-dress' },
      { name: '针织衫', sort_no: 20, img: 'cat-knit' },
      { name: '外套', sort_no: 30, img: 'cat-coat' },
      { name: '半身裙', sort_no: 40, img: 'cat-skirt' },
      { name: '衬衫', sort_no: 50, img: 'cat-shirt' },
    ] },
    { name: '男装', sort_no: 20, img: 'cat-men', subs: [
      { name: 'T 恤', sort_no: 10, img: 'cat-men' },
      { name: '裤装', sort_no: 20, img: 'cat-pants' },
    ] },
    { name: '鞋包', sort_no: 30, img: 'cat-bag', subs: [
      { name: '单鞋', sort_no: 10, img: 'cat-bag' },
      { name: '托特包', sort_no: 20, img: 'cat-bag' },
    ] },
    { name: '家居', sort_no: 40, img: 'cat-home', subs: [
      { name: '床品套件', sort_no: 10, img: 'cat-home' },
      { name: '靠枕', sort_no: 20, img: 'cat-home' },
    ] },
  ];

  for (const g of groups) {
    let parent = cats.find((c) => c.level === 1 && c.name === g.name);
    if (!parent) {
      parent = await req('POST', '/admin/categories', {
        parent_id: null,
        name: g.name,
        sort_no: g.sort_no,
        status: 1,
        image: seedImage(g.img, true),
      });
      cats.push(parent);
      console.log('created parent', parent.name, parent.id);
    }
    for (const sub of g.subs) {
      if (!cats.some((c) => c.level === 2 && c.parent_id === parent.id && c.name === sub.name)) {
        const created = await req('POST', '/admin/categories', {
          parent_id: parent.id,
          name: sub.name,
          sort_no: sub.sort_no,
          status: 1,
          image: seedImage(sub.img, true),
        });
        cats.push(created);
        console.log('created child', sub.name, created.id);
      }
    }
  }

  const freshCats = (await req('GET', '/admin/categories')).items;
  const catId = (parentName, subName) => {
    const p = freshCats.find((c) => c.level === 1 && c.name === parentName);
    const s = freshCats.find((c) => c.level === 2 && c.parent_id === p?.id && c.name === subName);
    if (!s) throw new Error(`missing category ${parentName}/${subName}`);
    return s.id;
  };

  const existing = await req('GET', '/admin/products?page_size=100');
  const existingSpu = new Set(existing.items.map((p) => p.spu_code).filter(Boolean));

  const colorSets = [
    { name: '颜色', values: ['云白', '曜石黑'] },
    { name: '尺码', values: ['S', 'M', 'L'] },
  ];
  const combos = (groups) => {
    if (!groups.length) return [[]];
    return groups.reduce((acc, g) => acc.flatMap((prev) => g.values.map((v) => [...prev, v])), [[]]);
  };

  const productSpecs = [
    {
      name: '云感圆领针织衫 柔软羊毛混纺',
      category: catId('女装', '针织衫'),
      spu: 'SPU-20261219-001',
      img: 'knit-1',
      car: ['knit-1', 'knit-2', 'knit-3'],
      groups: colorSets,
      prices: [89, 89, 99, 99, 129, 129],
      publish: true,
    },
    { name: '云朵针织开衫 慵懒落肩版型', category: catId('女装', '针织衫'), spu: 'SPU-20261219-005', img: 'knit-2', groups: colorSets, prices: [169, 169, 189, 189, 219, 219], publish: false, scheduleUp: true },
    { name: '羊毛混纺半身裙', category: catId('女装', '半身裙'), spu: 'SPU-20261219-004', img: 'dress-1', groups: [{ name: '尺码', values: ['S', 'M', 'L'] }], prices: [229, 239, 259], publish: true, off: true },
    { name: '高腰直筒牛仔裤', category: catId('男装', '裤装'), spu: 'SPU-20261219-003', img: 'pants-1', groups: [{ name: '尺码', values: ['28', '30', '32', '34'] }], prices: [159, 159, 169, 189], publish: true, off: true },
    { name: '轻盈羽绒短外套 90 白鸭绒', category: catId('女装', '外套'), spu: 'SPU-20261219-002', img: 'coat-1', groups: [{ name: '颜色', values: ['奶油白', '曜石黑'] }, { name: '尺码', values: ['M', 'L'] }], prices: [399, 399, 399, 399], publish: true, scheduleDown: true },
    { name: '轻薄防晒衬衫', category: catId('女装', '衬衫'), spu: 'SPU-20261219-006', img: 'shirt-1', groups: [{ name: '颜色', values: ['浅蓝', '本白'] }], prices: [99, 99], publish: false, deleteAfter: true },
  ];

  const extraNames = [
    ['法式方领连衣裙 收腰长裙', '女装', '连衣裙', 259, 'dress-2'],
    ['真丝醋酸吊带连衣裙', '女装', '连衣裙', 329, 'dress-1'],
    ['复古碎花茶歇连衣裙', '女装', '连衣裙', 289, 'dress-2'],
    ['通勤收腰衬衫连衣裙', '女装', '连衣裙', 299, 'dress-1'],
    ['赫本风黑色针织连衣裙', '女装', '连衣裙', 359, 'knit-3'],
    ['肌理感 Polo 领针织衫', '女装', '针织衫', 199, 'knit-4'],
    ['羊绒混纺高领打底衫', '女装', '针织衫', 269, 'knit-5'],
    ['日系粗棒针麻花毛衣', '女装', '针织衫', 239, 'knit-6'],
    ['小香风粗花呢短外套', '女装', '外套', 469, 'coat-2'],
    ['英伦风双排扣风衣', '女装', '外套', 599, 'coat-1'],
    ['廓形羊毛呢大衣', '女装', '外套', 899, 'coat-2'],
    ['纯棉牛津纺白衬衫', '男装', 'T 恤', 129, 'shirt-2'],
    ['重磅纯棉圆领 T 恤', '男装', 'T 恤', 79, 'shirt-1'],
    ['美式复古印花短袖', '男装', 'T 恤', 99, 'tote-1'],
    ['凉感速干运动 T 恤', '男装', 'T 恤', 89, 'shirt-2'],
    ['直筒阔腿西装裤', '男装', '裤装', 189, 'pants-1'],
    ['复古工装束脚长裤', '男装', '裤装', 219, 'pants-1'],
    ['头层牛皮乐福单鞋', '鞋包', '单鞋', 459, 'tote-1'],
    ['羊皮尖头浅口单鞋', '鞋包', '单鞋', 529, 'tote-1'],
    ['大容量帆布托特包', '鞋包', '托特包', 139, 'tote-1'],
    ['头层牛皮通勤托特包', '鞋包', '托特包', 399, 'tote-1'],
    ['60 支长绒棉四件套', '家居', '床品套件', 329, 'home-1'],
    ['水洗棉格纹床品套件', '家居', '床品套件', 269, 'home-2'],
    ['羽绒羽毛软靠枕芯', '家居', '靠枕', 69, 'home-2'],
    ['亚麻刺绣抱枕套', '家居', '靠枕', 59, 'home-1'],
  ];
  extraNames.forEach(([name, p, c, price, img], idx) => {
    productSpecs.push({
      name,
      category: catId(p, c),
      spu: `SPU-20261219-${String(idx + 10).padStart(3, '0')}`,
      img,
      groups: [{ name: '规格', values: ['标准', '加大'] }],
      prices: [price, Math.round(price * 1.15)],
      publish: true,
    });
  });

  let createdCount = 0;
  for (let i = 0; i < productSpecs.length; i++) {
    const spec = productSpecs[i];
    let detail;
    if (existingSpu.has(spec.spu)) {
      const found = (await req('GET', `/admin/products?spu_code=${encodeURIComponent(spec.spu)}`)).items[0];
      if (!found) continue;
      detail = await req('GET', `/admin/products/${found.id}`);
    } else {
      const valuesCombos = combos(spec.groups);
      const skus = valuesCombos.map((vals, k) => ({
        code: `P${String(i + 1000)}-${String(k + 1).padStart(2, '0')}`,
        price_cents: Math.round(spec.prices[k] * 100),
        spec_values: vals,
      }));
      const detailImg = `${WEB_ORIGIN}/seed/${spec.img}.png`;
      const body = {
        name: spec.name,
        spu_code: spec.spu,
        category_id: spec.category,
        main_image: seedImage(spec.img),
        images: (spec.car || [spec.img]).map((img) => seedImage(img)),
        detail_html: `<p><b>面料与版型</b><br>精选混纺面料，柔软亲肤；利落剪裁，内搭外穿皆可。</p><p>洗涤建议：30℃ 以下轻柔手洗，平铺晾干，避免暴晒。</p><p><img src="${detailImg}" alt="详情展示" style="max-width:100%" /></p>`,
        exclude_member_discount: i % 7 === 0,
        spec_groups: spec.groups,
        skus,
      };
      detail = await req('POST', '/admin/products', body);
      createdCount++;
    }

    if (spec.publish && detail.status !== 'on_sale') {
      await req('POST', `/admin/products/${detail.id}/publish`);
      detail = await req('GET', `/admin/products/${detail.id}`);
    }
    if (spec.off && detail.status === 'on_sale') {
      detail = await req('POST', `/admin/products/${detail.id}/off-sale`);
    }
    if (spec.scheduleDown && detail.status === 'on_sale' && !detail.scheduled_action) {
      const at = new Date(Date.now() + 26 * 3600_000).toISOString();
      await req('POST', `/admin/products/${detail.id}/schedule`, { action: 'off_sale', scheduled_at: at });
    }
    if (spec.scheduleUp && detail.status !== 'on_sale' && !detail.scheduled_action) {
      const at = new Date(Date.now() + 20 * 3600_000).toISOString();
      await req('POST', `/admin/products/${detail.id}/schedule`, { action: 'on_sale', scheduled_at: at });
    }
    if (spec.deleteAfter && detail.deleted_at === null) {
      await req('DELETE', `/admin/products/${detail.id}`);
      console.log('soft-deleted demo product', detail.spu_code);
    }
  }

  console.log(`seed complete: created ${createdCount} new products`);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
