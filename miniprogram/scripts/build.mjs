import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import {
  API_BASE_URL_TOKEN,
  assertCleanProductionDist,
  listFilesRecursive,
  resolveProductionApiBaseUrl,
} from './scan-dist.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const srcDir = path.join(root, 'src');
const distDir = path.join(root, 'dist');

const STATIC_EXT = new Set(['.wxml', '.wxss', '.json', '.svg', '.png', '.jpg', '.jpeg', '.webp']);

function copyStatic(from, to) {
  for (const entry of fs.readdirSync(from, { withFileTypes: true })) {
    const srcPath = path.join(from, entry.name);
    const destPath = path.join(to, entry.name);
    if (entry.isDirectory()) {
      fs.mkdirSync(destPath, { recursive: true });
      copyStatic(srcPath, destPath);
    } else if (STATIC_EXT.has(path.extname(entry.name).toLowerCase())) {
      fs.mkdirSync(path.dirname(destPath), { recursive: true });
      fs.copyFileSync(srcPath, destPath);
    }
  }
}

function build() {
  fs.rmSync(distDir, { recursive: true, force: true });
  try {
    const apiBaseUrl = resolveProductionApiBaseUrl(process.env);
    const require = createRequire(import.meta.url);
    const sync = spawnSync(process.execPath, [path.join(root, '..', 'scripts', 'sync-shared-time.mjs')], {
      stdio: 'inherit',
    });
    if (sync.error) throw sync.error;
    if (sync.status !== 0) throw new Error(`共享时间层同步失败（exit ${sync.status}）`);

    const tscPath = require.resolve('typescript/bin/tsc');
    const tsc = spawnSync(process.execPath, [tscPath, '-p', path.join(root, 'tsconfig.build.json')], {
      stdio: 'inherit',
    });
    if (tsc.error) throw tsc.error;
    if (tsc.status !== 0) throw new Error(`TypeScript 编译失败（tsc exit ${tsc.status}）`);

    const serializedApiBaseUrl = JSON.stringify(apiBaseUrl);
    for (const file of listFilesRecursive(distDir)) {
      if (!file.endsWith('.js')) continue;
      const content = fs.readFileSync(file, 'utf8');
      if (!content.includes(API_BASE_URL_TOKEN)) continue;
      fs.writeFileSync(file, content.split(API_BASE_URL_TOKEN).join(serializedApiBaseUrl), 'utf8');
    }

    copyStatic(srcDir, distDir);

    // 支持直接导入 dist 目录的 project.config.json
    const projectConfig = JSON.parse(fs.readFileSync(path.join(root, 'project.config.json'), 'utf8'));
    projectConfig.miniprogramRoot = './';
    fs.writeFileSync(path.join(distDir, 'project.config.json'), JSON.stringify(projectConfig, null, 2));

    const scan = assertCleanProductionDist(distDir);
    console.log(
      `miniprogram production build done -> ${distDir} (API_BASE_URL=${apiBaseUrl}; scanned ${scan.filesScanned} files, violations=${scan.violations})`,
    );
  } catch (err) {
    fs.rmSync(distDir, { recursive: true, force: true });
    throw err;
  }
}

try {
  build();
} catch (err) {
  console.error(`[miniprogram build failed] ${err instanceof Error ? err.message : String(err)}`);
  process.exitCode = 1;
}
