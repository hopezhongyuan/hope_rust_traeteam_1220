import { defineConfig } from 'vite';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const dir = path.dirname(fileURLToPath(import.meta.url));
const assetsRoot = path.join(dir, 'src/assets');
const proxyTarget = process.env.API_PROXY_TARGET || 'http://127.0.0.1:8080';

export default defineConfig({
  root: path.join(dir, 'preview'),
  publicDir: false,
  server: {
    host: '0.0.0.0',
    port: 5174,
    strictPort: true,
    proxy: {
      '/admin': { target: proxyTarget, changeOrigin: true },
      '/mp': { target: proxyTarget, changeOrigin: true },
      '/healthz': { target: proxyTarget, changeOrigin: true },
    },
  },
  plugins: [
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
          res.setHeader('Content-Type', 'image/svg+xml');
          res.end(fs.readFileSync(file));
        });
      },
    },
  ],
});
