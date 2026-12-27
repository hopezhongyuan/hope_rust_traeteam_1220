import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { assertCleanProductionDist, resolveProductionApiBaseUrl } from './scan-dist.mjs';

const tempDirs = [];
function makeDir() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mp-dist-scan-'));
  tempDirs.push(dir);
  return dir;
}

afterEach(() => {
  while (tempDirs.length) fs.rmSync(tempDirs.pop(), { recursive: true, force: true });
});

describe('小程序生产地址注入与 dist 扫描断言', () => {
  it('未提供或提供回环/非法生产地址时拒绝构建参数', () => {
    expect(() => resolveProductionApiBaseUrl({})).toThrow(/MINIPROGRAM_API_BASE_URL/);
    expect(() => resolveProductionApiBaseUrl({ MINIPROGRAM_API_BASE_URL: '   ' })).toThrow(/MINIPROGRAM_API_BASE_URL/);
    expect(() => resolveProductionApiBaseUrl({ MINIPROGRAM_API_BASE_URL: 'http://127.0.0.1:8080' })).toThrow(/回环地址/);
    expect(() => resolveProductionApiBaseUrl({ MINIPROGRAM_API_BASE_URL: 'http://localhost:8080' })).toThrow(/回环地址/);
    expect(() => resolveProductionApiBaseUrl({ MINIPROGRAM_API_BASE_URL: 'not-a-url' })).toThrow(/合法绝对 URL/);
    expect(() => resolveProductionApiBaseUrl({ MINIPROGRAM_API_BASE_URL: 'ftp://api.example.com' })).toThrow(/http\/https/);
  });

  it('接受非回环 http(s) 生产地址并去掉末尾斜杠', () => {
    expect(resolveProductionApiBaseUrl({ MINIPROGRAM_API_BASE_URL: 'https://api.example.com/' })).toBe('https://api.example.com');
    expect(resolveProductionApiBaseUrl({ MINIPROGRAM_API_BASE_URL: 'http://10.0.0.8:8080/mp/' })).toBe('http://10.0.0.8:8080/mp');
  });

  it('干净产物通过扫描，本机字面量、mock 桥、mock 开关与占位符残留均会被拦截', () => {
    const cleanDir = makeDir();
    fs.writeFileSync(path.join(cleanDir, 'config.js'), 'exports.API_BASE_URL = "https://api.example.com";\n');
    expect(assertCleanProductionDist(cleanDir)).toEqual({ filesScanned: 1, violations: 0 });

    const badCases = [
      ['url.js', 'const u = "http://127.0.0.1:8080";'],
      ['host.wxml', '<view>http://localhost:5174</view>'],
      ['bridge.js', 'fetch("/__local-mock/wechat-notify")'],
      ['switch.js', 'const ENABLE_MOCK = true;'],
      ['token.js', 'exports.API_BASE_URL = __MINIPROGRAM_API_BASE_URL__;'],
    ];
    for (const [name, content] of badCases) {
      const dir = makeDir();
      fs.writeFileSync(path.join(dir, 'app.js'), 'const ok = true;\n');
      fs.writeFileSync(path.join(dir, name), content);
      expect(() => assertCleanProductionDist(dir)).toThrow(new RegExp(name.replace('.', '\\.')));
    }
  });
});
