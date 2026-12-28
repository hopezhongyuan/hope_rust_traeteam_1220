#!/usr/bin/env node
/**
 * 定向独立运行 cart11 / marketing10 / payquery 套件（与 e2e/verify.mjs 传入的 ctx 一致）。
 * 用法：node e2e/targeted-verify.mjs cart11 | marketing10 | payquery（可传多个，默认依次运行三者）
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';
import { runCart11E2e } from './cart11-verify.mjs';
import { runMarketing10E2e } from './marketing10-verify.mjs';
import { runPayQueryE2e } from './payquery-verify.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const SHOTS = path.join(ROOT, 'artifacts/screenshots');
fs.mkdirSync(SHOTS, { recursive: true });

const API = process.env.API_BASE_URL || 'http://127.0.0.1:8080';
const ADMIN = process.env.ADMIN_URL || 'http://127.0.0.1:5173';
const MP_PREVIEW = process.env.MP_PREVIEW_URL || 'http://127.0.0.1:5174';
const CHROME_BIN = process.env.CHROME_BIN || '/opt/google/chrome/chrome';
const ADMIN_PHONE = process.env.E2E_ADMIN_PHONE || '13800000001';
const ADMIN_PASSWORD = process.env.E2E_ADMIN_PASSWORD || 'AdminPass1';

const SUITES = {
  cart11: runCart11E2e,
  marketing10: runMarketing10E2e,
  payquery: runPayQueryE2e,
};

const requested = process.argv.slice(2).filter(Boolean);
const names = requested.length ? requested : Object.keys(SUITES);
for (const n of names) {
  if (!SUITES[n]) throw new Error(`未知套件 ${n}，可选：${Object.keys(SUITES).join(', ')}`);
}

let adminToken = '';
function assert(cond, msg) {
  if (!cond) throw new Error(`断言失败: ${msg}`);
}

async function rawLogin(phone, password) {
  const res = await fetch(`${API}/admin/auth/login`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ phone, password }),
  });
  return { status: res.status, body: await res.json().catch(() => ({})) };
}

async function refreshAdminToken() {
  const { status, body } = await rawLogin(ADMIN_PHONE, ADMIN_PASSWORD);
  assert(status === 200 && body.token && !body.must_change_password, `超管登录失败：${status} ${JSON.stringify(body)}`);
  adminToken = body.token;
}

async function apiFetch(pathname, method = 'GET', body = undefined, token = adminToken) {
  const headers = { 'content-type': 'application/json' };
  if (token) headers.authorization = `Bearer ${token}`;
  const res = await fetch(`${API}${pathname}`, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  return { status: res.status, body: await res.json().catch(() => ({})) };
}

async function apiJson(pathname, method = 'GET', body = undefined) {
  let out = await apiFetch(pathname, method, body);
  if (out.status === 401) {
    await refreshAdminToken();
    out = await apiFetch(pathname, method, body);
  }
  return out.body;
}

async function uiLoginOnCurrentPage(page, phone, password) {
  await page.waitForSelector('[data-testid="login-phone"]');
  await page.fill('[data-testid="login-phone"]', phone);
  await page.fill('[data-testid="login-password"]', password);
  await page.click('[data-testid="login-submit"]');
  await page.waitForFunction(
    () => !document.querySelector('[data-testid="login-page"]') || Boolean(document.querySelector('[data-testid="change-password-modal"]')),
    undefined,
    { timeout: 15000 },
  );
}

function uniquePhone(prefix = '139') {
  const n = 10_000_000 + Math.floor(Math.random() * 89_999_999);
  return `${prefix}${n}`;
}

async function createReadyAccount({ name, phone, roleId, password }) {
  const created = await apiFetch('/admin/settings/accounts', 'POST', { name, phone, role_id: roleId, password });
  assert(created.status === 200 && created.body.account?.id, `创建测试账号失败：${JSON.stringify(created.body)}`);
  const login1 = await rawLogin(phone, password);
  assert(login1.status === 200 && login1.body.token, `测试账号首次登录失败：${JSON.stringify(login1.body)}`);
  const finalPassword = `${password.slice(0, -2)}X9`;
  const changed = await apiFetch('/admin/auth/change-password', 'POST', { old_password: password, new_password: finalPassword }, login1.body.token);
  assert(changed.status === 200 && changed.body.changed, `测试账号预改密失败：${JSON.stringify(changed.body)}`);
  return { id: created.body.account.id, phone, name, password: finalPassword };
}

async function auditVisual(page, label, rootSelector = 'body') {
  const report = await page.evaluate(({ sel, allowed }) => {
    const allowedSet = new Set(allowed);
    const badFonts = [];
    const root = document.querySelector(sel) || document;
    const els = [...root.querySelectorAll('*')];
    const fontSet = new Set();
    for (const el of els) {
      const tag = el.tagName.toLowerCase();
      if (['svg', 'path', 'script', 'style', 'meta', 'link'].includes(tag)) continue;
      const cs = getComputedStyle(el);
      if (cs.display === 'none' || cs.visibility === 'hidden') continue;
      const rect = el.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) continue;
      fontSet.add(cs.fontSize);
      if (!allowedSet.has(cs.fontSize)) {
        const directText = [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent.trim()).join('');
        badFonts.push({ tag, cls: String(el.className).slice(0, 50), size: cs.fontSize, text: directText.slice(0, 20) });
      }
    }
    const textContent = (root.innerText || '');
    const hasEmoji = /\p{Extended_Pictographic}/u.test(textContent);
    return { badFonts: badFonts.slice(0, 20), fontSet: [...fontSet].sort(), hasEmoji };
  }, { sel: rootSelector, allowed: ['34px', '28px', '22px', '17px', '15px', '13px', '12px', '11px', '9.5px', '9px'] });
  if (report.badFonts.length || report.hasEmoji) {
    throw new Error(`视觉规范违规 [${label}]: ${JSON.stringify(report)}`);
  }
  assert(!report.hasEmoji, `${label} 不得包含 emoji`);
}

async function waitToastGone(page) {
  await page.waitForFunction(() => !document.querySelector('.toast')?.classList.contains('is-show'), undefined, { timeout: 6000 }).catch(() => {});
  await page.waitForTimeout(150);
}

async function shootAdmin(page, file) {
  await waitToastGone(page);
  await page.screenshot({ path: path.join(SHOTS, file), fullPage: false });
}

async function shootPhone(page, file) {
  const loc = page.locator('#preview-phone');
  const box = await loc.boundingBox();
  assert(Math.round(box.width) === 375 && Math.round(box.height) === 812, `手机画布应为 375×812，实测 ${box.width}×${box.height}`);
  await loc.screenshot({ path: path.join(SHOTS, file) });
}

const browser = await chromium.launch({ executablePath: CHROME_BIN, headless: true, args: ['--no-sandbox', '--no-proxy-server'] });
try {
  for (const name of names) {
    await refreshAdminToken();
    if (name === 'marketing10') {
      // 独立运行时补齐全量 verify.mjs 前序 06 检查写入的店铺公开素材（社区发布页候选素材来源），已存在则不覆盖
      const shop = await apiJson('/admin/shop');
      if (!shop.logo_asset_id) {
        const assets = (await apiJson('/admin/assets?status=active&page=1&size=20')).items || [];
        assert(assets.length > 0, 'marketing10 独立运行需要至少 1 个可用 05 素材');
        await apiJson('/admin/shop', 'PATCH', { logo_asset_id: assets[0].id });
      }
    }
    const results = [];
    const pass = (label, detail = '') => {
      results.push({ name: label, ok: true, detail });
      console.log(`PASS  ${label}${detail ? ` — ${detail}` : ''}`);
    };
    await SUITES[name]({
      browser,
      API,
      ADMIN,
      MP_PREVIEW,
      pass,
      assert,
      apiFetch,
      apiJson,
      rawLogin,
      refreshAdminToken,
      uiLoginOnCurrentPage,
      createReadyAccount,
      uniquePhone,
      auditVisual,
      shootAdmin,
      shootPhone,
      ADMIN_PHONE,
      ADMIN_PASSWORD,
    });
    console.log(`\nSUITE ${name} PASSED: ${results.length} checks`);
    fs.writeFileSync(path.join(ROOT, `artifacts/e2e-targeted-${name}-results.json`), JSON.stringify({ passed: results.length, results, generatedAt: new Date().toISOString() }, null, 2));
  }
} finally {
  await browser.close().catch(() => {});
}
