/**
 * 商户可见错误文案清洗：去掉 HTTP 状态码、英文错误码、权限码、字段名与幂等键等技术信息。
 * 仅用于界面正文；原始 err.code / status 仍保留在对象上供内部判断与超管技术详情使用。
 */
const PERMISSION_LABELS: Record<string, string> = {
  'order:ship': '发货',
  'order:refund': '退款/取消订单',
  'order:aftersale': '售后处理',
  'product:write': '商品编辑/上下架',
  'product:schedule': '商品定时',
  'tag:read': '标签查看',
  'tag:manage': '标签管理',
  'tag:assign': '标签分配',
  'marketing:read': '营销查看',
  'marketing:config': '营销配置',
  'marketing:coupon': '优惠券操作',
  'marketing:community': '社区审核',
  'inventory:read': '库存查看',
  'inventory:in': '入库操作',
  'inventory:out': '出库操作',
  'inventory:stocktake': '盘点操作',
};

export function permissionLabel(code: string): string {
  return PERMISSION_LABELS[code] || '对应';
}

/** 清洗单条错误提示中的内部码、状态码与字段信息。 */
export function sanitizeMerchantMessage(raw: unknown, fallback = '操作失败，请稍后重试'): string {
  const text = String(raw ?? '')
    // 括号内的错误码 / 权限码 / HTTP 状态 / 字段名
    .replace(/[（(][^）)]*(?:[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+|[a-z][a-z0-9_]*:[a-z][a-z0-9_]*|\b[45]\d{2}\b|字段[^）)]*)[^）)]*[）)]/g, '')
    // 前缀 HTTP 4xx/5xx（可带 · CODE / CODE：）
    .replace(/\bHTTP\s*[45]\d{2}\b(?:\s*[·:：-]\s*[A-Z][A-Z0-9_]*)?\s*[：:]?/gi, '')
    // 403 FORBIDDEN： / 409 ORDER_ALREADY_SHIPPED： / 500 等前缀
    .replace(/\b[45]\d{2}\s+[A-Z][A-Z0-9_]*\s*[：:]\s*/g, '')
    .replace(/^\s*[45]\d{2}\s*[·:：-]\s*/g, '')
    // 独立大写错误码（保留常见业务词如 SKU）
    .replace(/\b[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+\b/g, '')
    // 权限码 module:action
    .replace(/\b[a-z][a-z0-9_]*:[a-z][a-z0-9_]*\b/g, '')
    // 幂等键字面值
    .replace(/幂等键\s*[:：]?\s*[A-Za-z0-9:_-]+/g, '')
    .replace(/\s{2,}/g, ' ')
    .replace(/^[\s·:：,，。-]+|[\s·:：,，-]+$/g, '')
    .trim();
  return text || fallback;
}
