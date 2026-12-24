/**
 * 微信小程序请求后端地址（本地联调默认 127.0.0.1:8080）。
 * 微信开发者工具需在「本地设置」勾选不校验合法域名；真机须使用已备案 HTTPS 域名。
 * 浏览器 WXML 模拟预览会通过 wx.request 适配层将请求转到同源代理。
 */
export const API_BASE_URL = 'http://127.0.0.1:8080';
export const REQUEST_TIMEOUT = 10000;
