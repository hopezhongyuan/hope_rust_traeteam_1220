// 将 shared/time.ts 同步到 miniprogram/src/utils/time.ts，保证小程序原生 tsc(rootDir=src) 与浏览器共用同一份实现。
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = dirname(fileURLToPath(import.meta.url));
const root = join(scriptDir, '..');
const sourcePath = join(root, 'shared', 'time.ts');
const targetPath = join(root, 'miniprogram', 'src', 'utils', 'time.ts');

export const GENERATED_HEADER =
  '// 本文件由 scripts/sync-shared-time.mjs 从 shared/time.ts 自动生成，请勿直接修改。\n';

export function syncSharedTime() {
  const source = readFileSync(sourcePath, 'utf8').replace(/\r\n/g, '\n');
  const next = GENERATED_HEADER + (source.endsWith('\n') ? source : `${source}\n`);
  let current = '';
  try {
    current = readFileSync(targetPath, 'utf8');
  } catch {
    // 首次生成
  }
  if (current !== next) {
    writeFileSync(targetPath, next, 'utf8');
    return true;
  }
  return false;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  syncSharedTime();
}
