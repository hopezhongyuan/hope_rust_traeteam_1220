/**
 * 微信小程序请求后端地址（本地联调默认 127.0.0.1:8080）。
 * 微信开发者工具需在「本地设置」勾选不校验合法域名；真机须使用已备案 HTTPS 域名。
 * 浏览器 WXML 模拟预览会通过 wx.request 适配层将请求转到同源代理。
 */
export const API_BASE_URL = 'http://127.0.0.1:8080';
export const REQUEST_TIMEOUT = 10000;

/** 本地 Vite 预览的 mock 支付回调桥（仅 WECHAT_PAY_ADAPTER=mock 时调用；原生开发工具无此服务时自动回退轮询订单终态）。 */
export const MOCK_NOTIFY_BRIDGE_URL = 'http://127.0.0.1:5174/__local-mock/wechat-notify';
