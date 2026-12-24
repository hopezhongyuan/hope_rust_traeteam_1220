import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const srcDir = path.join(root, 'src');
const distDir = path.join(root, 'dist');

fs.rmSync(distDir, { recursive: true, force: true });

const require = createRequire(import.meta.url);
const tscPath = require.resolve('typescript/bin/tsc');
const tsc = spawnSync(process.execPath, [tscPath, '-p', path.join(root, 'tsconfig.build.json')], {
  stdio: 'inherit',
});
if (tsc.status !== 0) process.exit(tsc.status || 1);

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

copyStatic(srcDir, distDir);

// 支持直接导入 dist 目录的 project.config.json
const projectConfig = JSON.parse(fs.readFileSync(path.join(root, 'project.config.json'), 'utf8'));
projectConfig.miniprogramRoot = './';
fs.writeFileSync(path.join(distDir, 'project.config.json'), JSON.stringify(projectConfig, null, 2));

console.log('miniprogram build done ->', distDir);
