import { defineConfig } from 'vite';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { buildMockNotifyRequest } from '../e2e/mock-wechat-notify.mjs';

const dir = path.dirname(fileURLToPath(import.meta.url));
const assetsRoot = path.join(dir, 'src/assets');
const proxyTarget = process.env.API_PROXY_TARGET || 'http://127.0.0.1:8080';
const previewApiBaseUrl = process.env.MINIPROGRAM_API_BASE_URL || proxyTarget;

export default defineConfig({
  root: path.join(dir, 'preview'),
  publicDir: false,
  define: {
    __MINIPROGRAM_API_BASE_URL__: JSON.stringify(previewApiBaseUrl),
  },
  server: {
    host: '0.0.0.0',
    port: 5174,
    strictPort: true,
    proxy: {
      '/admin': { target: proxyTarget, changeOrigin: true },
      '/mp': { target: proxyTarget, changeOrigin: true },
      '/api': { target: proxyTarget, changeOrigin: true },
      '/healthz': { target: proxyTarget, changeOrigin: true },
    },
  },
  plugins: [
    {
      name: 'local-mock-wechat-notify-bridge',
      configureServer(server) {
        // 仅本地 Vite 预览服务的模拟支付回调桥：把 Mock 预支付结果转换为符合 v3 协议的真实回调报文，
        // 再 POST 到后端 /mp/payments/wechat/notify 验签入账；不直接改库、不伪造订单状态，不进入小程序构建产物。
        server.middlewares.use('/__local-mock/wechat-notify', (req, res) => {
          res.setHeader('Content-Type', 'application/json');
          if (req.method !== 'POST') {
            res.statusCode = 405;
            res.end(JSON.stringify({ code: 'METHOD_NOT_ALLOWED', message: '仅支持 POST' }));
            return;
          }
          let raw = '';
          req.on('data', (chunk) => { raw += chunk.toString('utf8'); });
          req.on('end', async () => {
            try {
              const payload = JSON.parse(raw || '{}') as { order_no?: string; amount_cents?: number; transaction_id?: string };
              if (!payload.order_no || !Number.isInteger(payload.amount_cents)) {
                res.statusCode = 400;
                res.end(JSON.stringify({ code: 'VALIDATION_ERROR', message: '需要 order_no 与整数分 amount_cents' }));
                return;
              }
              const notify = buildMockNotifyRequest({
                outTradeNo: payload.order_no,
                transactionId: payload.transaction_id || undefined,
                amountCents: payload.amount_cents,
              });
              const upstream = await fetch(`${proxyTarget}/mp/payments/wechat/notify`, {
                method: 'POST',
                headers: { 'content-type': 'application/json', ...notify.headers },
                body: notify.rawBody,
              });
              const text = await upstream.text();
              res.statusCode = upstream.status;
              res.end(text);
            } catch (err) {
              res.statusCode = 502;
              res.end(JSON.stringify({ code: 'MOCK_NOTIFY_BRIDGE_ERROR', message: err instanceof Error ? err.message : '模拟回调桥失败' }));
            }
          });
        });
      },
    },
    {
      name: 'serve-mp-local-assets',
      configureServer(server) {
        server.middlewares.use('/assets', (req, res, next) => {
          const rel = decodeURIComponent((req.url || '/').split('?')[0]).replace(/^\/+/, '');
          const file = path.resolve(assetsRoot, rel);
          if (!file.startsWith(assetsRoot) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) {
            next();
            return;
          }
          res.setHeader('Content-Type', path.extname(file).toLowerCase() === '.png' ? 'image/png' : 'image/svg+xml');
          res.end(fs.readFileSync(file));
        });
      },
    },
  ],
});
