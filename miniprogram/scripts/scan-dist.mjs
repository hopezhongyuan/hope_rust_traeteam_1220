import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const API_BASE_URL_TOKEN = '__MINIPROGRAM_API_BASE_URL__';

const FORBIDDEN_RULES = [
  { label: '127.0.0.1 字面量', re: /127\.0\.0\.1/ },
  { label: 'localhost 字面量', re: /localhost/i },
  { label: '本地 mock 支付回调桥路由 __local-mock', re: /__local-mock/ },
  {
    label: '本地 mock 支付回调桥标识',
    re: /bridgeMockNotify|MOCK_NOTIFY_BRIDGE|mockNotifyBridge|local-mock-wechat-notify|mock-wechat-notify/,
  },
  {
    label: 'mock 开关标识',
    re: /MINIPROGRAM_ENABLE_MOCK|ENABLE_MOCK|USE_MOCK|MOCK_PAY_ENABLED|VITE_MOCK|__MOCK_ENABLED__/,
  },
  { label: '未替换的 API_BASE_URL 占位标识', re: new RegExp(API_BASE_URL_TOKEN) },
];

export function listFilesRecursive(dir) {
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...listFilesRecursive(full));
    else if (entry.isFile()) out.push(full);
  }
  return out;
}

export function resolveProductionApiBaseUrl(env = process.env) {
  const raw = String(env.MINIPROGRAM_API_BASE_URL || '').trim().replace(/\/+$/, '');
  if (!raw) {
    throw new Error(
      '生产构建必须提供环境变量 MINIPROGRAM_API_BASE_URL（例如 https://api.example.com）；开发预览请使用 npm run dev:mp-preview',
    );
  }
  let url;
  try {
    url = new URL(raw);
  } catch {
    throw new Error(`MINIPROGRAM_API_BASE_URL 不是合法绝对 URL：${raw}`);
  }
  if (url.protocol !== 'https:' && url.protocol !== 'http:') {
    throw new Error(`MINIPROGRAM_API_BASE_URL 协议必须为 http/https：${raw}`);
  }
  const host = url.hostname.toLowerCase();
  if (
    host === 'localhost' ||
    host.endsWith('.localhost') ||
    host.startsWith('127.') ||
    host === '::1' ||
    host === '[::1]'
  ) {
    throw new Error(`生产 MINIPROGRAM_API_BASE_URL 不得使用回环地址（127.x/localhost/::1）：${raw}`);
  }
  if (url.search || url.hash || url.pathname.includes('__local-mock')) {
    throw new Error(`生产 MINIPROGRAM_API_BASE_URL 不得带 query/hash 或本地 mock 桥路径：${raw}`);
  }
  return raw;
}

export function assertCleanProductionDist(distDir) {
  if (!fs.existsSync(distDir) || !fs.statSync(distDir).isDirectory()) {
    throw new Error(`生产产物目录不存在：${distDir}`);
  }
  const files = listFilesRecursive(distDir);
  if (!files.length) throw new Error(`生产产物目录为空：${distDir}`);

  const violations = [];
  for (const file of files) {
    // latin1 保证二进制与文本中的 ASCII 禁止片段都能按字节命中，不漏检图片/字体内的嵌入字面量
    const text = fs.readFileSync(file).toString('latin1');
    for (const rule of FORBIDDEN_RULES) {
      if (rule.re.test(text)) {
        violations.push(`${path.relative(distDir, file)}: ${rule.label}`);
      }
    }
  }
  if (violations.length) {
    throw new Error(
      `小程序生产产物扫描断言失败（dist/ 命中 ${violations.length} 处禁止内容）：\n  - ${violations.slice(0, 20).join('\n  - ')}`,
    );
  }
  return { filesScanned: files.length, violations: 0 };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
    const result = assertCleanProductionDist(path.join(root, 'dist'));
    console.log(`scan-dist PASS: files=${result.filesScanned}, violations=${result.violations}`);
  } catch (err) {
    console.error(err instanceof Error ? err.message : String(err));
    process.exitCode = 1;
  }
}
