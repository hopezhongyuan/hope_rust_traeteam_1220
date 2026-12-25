import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';

const proxyTarget = process.env.API_PROXY_TARGET || 'http://127.0.0.1:8080';
const proxy = {
  '/admin': { target: proxyTarget, changeOrigin: true },
  '/mp': { target: proxyTarget, changeOrigin: true },
  '/api': { target: proxyTarget, changeOrigin: true },
  '/healthz': { target: proxyTarget, changeOrigin: true },
};

export default defineConfig({
  plugins: [vue()],
  server: {
    host: '0.0.0.0',
    port: 5173,
    strictPort: true,
    proxy,
  },
  preview: {
    host: '0.0.0.0',
    port: 4173,
    strictPort: true,
    proxy,
  },
});
