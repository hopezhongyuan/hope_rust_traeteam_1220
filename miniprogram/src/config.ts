declare const __MINIPROGRAM_API_BASE_URL__: string | undefined;

/**
 * 小程序后端基础地址由构建期注入：
 * - 生产 dist 构建：scripts/build.mjs 读取并校验 MINIPROGRAM_API_BASE_URL 后替换占位标识，禁止回环地址；
 * - 浏览器预览：vite.preview.config.ts 通过 define 注入（默认本地联调地址），仅在内存编译生效；
 * - 单元测试未注入时回退空串，由测试自行 mock 请求层。
 */
const injectedApiBaseUrl =
  typeof __MINIPROGRAM_API_BASE_URL__ === 'string' ? __MINIPROGRAM_API_BASE_URL__ : '';

export const API_BASE_URL = injectedApiBaseUrl;
export const REQUEST_TIMEOUT = 10000;

/** 登录页可选纸纹开关：默认关闭，仅使用柔和渐变主背景；需要时改为 true 叠加极轻纸纹与柔光。 */
export const LOGIN_PAPER_TEXTURE = false;
