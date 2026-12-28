import { authApiRequest } from './user';

export interface AddressView {
  id: number;
  receiver: string;
  phone: string;
  phone_masked: string;
  province: string;
  city: string;
  district: string;
  detail: string;
  is_default: boolean;
  created_at: string;
  updated_at: string;
}

export interface AddressListResponse {
  items: AddressView[];
  total: number;
  limit: number;
}

export interface AddressPayload {
  receiver: string;
  phone: string;
  province: string;
  city: string;
  district: string;
  detail: string;
  is_default?: boolean;
}

export interface OrderItemBrief {
  product_name: string;
  sku_spec: string;
  image_url: string;
  qty: number;
  unit_price: number;
  item_amount: number;
}

export interface OrderItemView {
  id: number;
  spu_id: number;
  sku_id: number;
  sku_code?: string | null;
  product_name: string;
  sku_spec: string;
  image_url: string;
  unit_price: number;
  qty: number;
  item_amount: number;
  paid_amount: number;
  refunded_qty: number;
  refunded_amount: number;
  refundable_qty: number;
  refundable_amount: number;
}

export interface AddressSnapshotView {
  receiver: string;
  phone: string;
  phone_masked: string;
  province: string;
  city: string;
  district: string;
  detail: string;
}

export interface PaymentView {
  id: number;
  transaction_id: string;
  pay_amount: number;
  status: string;
  idempotency_key: string;
  paid_at: string;
}

export interface RefundView {
  id: number;
  refund_no: string;
  after_sale_id: number | null;
  amount: number;
  status: string;
  idempotency_key: string;
  refunded_at: string | null;
  fail_reason: string | null;
  created_at: string;
}

export interface ShipmentView {
  id: number;
  company: string;
  tracking_no: string;
  original_tracking_no: string | null;
  tracking_change_count: number;
  shipped_by: number;
  shipped_at: string;
  updated_at: string;
}

export interface OrderLogView {
  id: number;
  action: string;
  from_status: string | null;
  to_status: string | null;
  operator_type: string;
  operator_id: number | null;
  operator_name: string;
  detail: string | null;
  created_at: string;
}

export interface AfterSaleSummaryView {
  id: number;
  after_sale_no: string;
  type: string;
  amount: number;
  status: string;
  reject_reason: string | null;
  created_at: string;
  completed_at: string | null;
}

export interface OrderListItem {
  id: number;
  order_no: string;
  status: string;
  item_amount: number;
  member_discount_amount: number;
  coupon_discount_amount: number;
  discount_amount: number;
  shipping_fee: number;
  pay_amount: number;
  refunded_amount: number;
  item_count: number;
  total_qty: number;
  items: OrderItemBrief[];
  address?: AddressSnapshotView | null;
  has_after_sale: boolean;
  created_at: string;
  paid_at: string | null;
  shipped_at: string | null;
  completed_at: string | null;
  cancelled_at: string | null;
  close_reason: string | null;
  expires_at?: string | null;
  after_sale_deadline?: string | null;
  shipment?: ShipmentView | null;
}

export interface OrderListResponse {
  items: OrderListItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
}

export interface OrderDetail {
  id: number;
  order_no: string;
  user_id: number;
  status: string;
  item_amount: number;
  member_discount_amount: number;
  coupon_discount_amount: number;
  coupon_instance_id: number | null;
  discount_amount: number;
  shipping_fee: number;
  pay_amount: number;
  refunded_amount: number;
  distributor_id: number | null;
  l1_bps: number;
  l1_amount: number;
  l2_bps: number;
  l2_amount: number;
  point_awarded: number;
  remark: string | null;
  buyer_note: string | null;
  items: OrderItemView[];
  address: AddressSnapshotView | null;
  payment: PaymentView | null;
  refunds: RefundView[];
  shipment: ShipmentView | null;
  logs: OrderLogView[];
  after_sales: AfterSaleSummaryView[];
  created_at: string;
  paid_at: string | null;
  shipped_at: string | null;
  completed_at: string | null;
  cancelled_at: string | null;
  close_reason: string | null;
  expires_at: string | null;
  after_sale_deadline: string | null;
  after_sale_eligible: boolean;
}

export interface PrepayResponse {
  order_no: string;
  pay_amount: number;
  app_id: string;
  time_stamp: string;
  nonce_str: string;
  package: string;
  sign_type: string;
  pay_sign: string;
  prepay_id?: string | null;
  expires_at: string;
  adapter: string;
}

/** 主动查单接口 POST /mp/orders/{order_id}/query-payment 响应（TECH.md §26.3）。 */
export interface PaymentQueryResponse {
  code: string;
  result: string;
  message: string;
  paid: boolean;
  order_id?: number;
  order_no?: string;
  order_status?: string;
  pay_amount?: number;
  transaction_id?: string | null;
  trade_state?: string | null;
}

export interface AfterSaleItemView {
  id: number;
  order_item_id: number;
  sku_id: number;
  product_name: string;
  sku_spec: string;
  image_url: string;
  unit_price: number;
  item_paid_amount: number;
  qty: number;
  refund_amount: number;
}

export interface AfterSaleDetail {
  id: number;
  after_sale_no: string;
  order_id: number;
  order_no: string;
  type: string;
  reason: string;
  description: string;
  amount: number;
  status: string;
  reject_reason: string | null;
  evidence_urls: string[];
  item_count: number;
  items: AfterSaleItemView[];
  refund?: RefundView | null;
  order_status: string;
  order_pay_amount: number;
  order_refunded_amount: number;
  after_sale_deadline: string | null;
  approved_at: string | null;
  completed_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface AfterSaleListItem {
  id: number;
  after_sale_no: string;
  order_id: number;
  order_no: string;
  type: string;
  amount: number;
  status: string;
  reject_reason: string | null;
  item_count: number;
  created_at: string;
  completed_at: string | null;
}

export interface AfterSaleListResponse {
  items: AfterSaleListItem[];
  total: number;
  page: number;
  page_size: number;
  has_more: boolean;
}

export interface OrderCreatePayload {
  sku_id?: number;
  qty?: number;
  items?: Array<{ sku_id: number; qty: number }>;
  address_id: number;
  coupon_instance_id?: number;
  nonce: string;
  buyer_note?: string;
}

export interface AfterSaleItemPayload {
  order_item_id: number;
  qty: number;
  refund_amount?: number;
}

export interface AfterSaleCreatePayload {
  type: string;
  reason: string;
  description?: string;
  evidence_urls?: string[];
  amount?: number;
  items: AfterSaleItemPayload[];
}

function refPath(prefix: string, ref: string | number): string {
  return `${prefix}/${encodeURIComponent(String(ref))}`;
}

export function fetchMpAddresses(): Promise<AddressListResponse> {
  return authApiRequest<AddressListResponse>('/mp/addresses', { method: 'GET' });
}

export function createMpAddress(body: AddressPayload): Promise<AddressView> {
  return authApiRequest<AddressView>('/mp/addresses', { method: 'POST', data: body as unknown as Record<string, unknown> });
}

export function updateMpAddress(id: number, body: Partial<AddressPayload>): Promise<AddressView> {
  return authApiRequest<AddressView>(refPath('/mp/addresses', id), { method: 'PATCH', data: body as unknown as Record<string, unknown> });
}

export function deleteMpAddress(id: number): Promise<{ deleted: boolean; id: number }> {
  return authApiRequest<{ deleted: boolean; id: number }>(refPath('/mp/addresses', id), { method: 'DELETE' });
}

export function setMpDefaultAddress(id: number): Promise<AddressView> {
  return authApiRequest<AddressView>(`${refPath('/mp/addresses', id)}/default`, { method: 'POST' });
}

export function createMpOrder(body: OrderCreatePayload): Promise<OrderDetail> {
  return authApiRequest<OrderDetail>('/mp/orders', { method: 'POST', data: body as unknown as Record<string, unknown> });
}

export function fetchMpOrders(params: { status?: string; page: number; page_size?: number }): Promise<OrderListResponse> {
  return authApiRequest<OrderListResponse>('/mp/orders', {
    method: 'GET',
    query: { status: params.status || undefined, page: params.page, page_size: params.page_size ?? 10 },
  });
}

export function fetchMpOrder(ref: string | number): Promise<OrderDetail> {
  return authApiRequest<OrderDetail>(refPath('/mp/orders', ref), { method: 'GET' });
}

export function cancelMpOrder(ref: string | number): Promise<OrderDetail> {
  return authApiRequest<OrderDetail>(`${refPath('/mp/orders', ref)}/cancel`, { method: 'POST' });
}

export function confirmMpOrderReceipt(ref: string | number): Promise<OrderDetail> {
  return authApiRequest<OrderDetail>(`${refPath('/mp/orders', ref)}/confirm-receipt`, { method: 'POST' });
}

export function prepayMpOrder(ref: string | number): Promise<PrepayResponse> {
  return authApiRequest<PrepayResponse>(`${refPath('/mp/orders', ref)}/pay`, { method: 'POST' });
}

/** 主动向微信查单并幂等改单；order_id 支持数字 ID 或商户订单号 order_no。 */
export function queryMpOrderPayment(ref: string | number): Promise<PaymentQueryResponse> {
  return authApiRequest<PaymentQueryResponse>(`${refPath('/mp/orders', ref)}/query-payment`, { method: 'POST' });
}

export function createMpAfterSale(orderRef: string | number, body: AfterSaleCreatePayload): Promise<AfterSaleDetail> {
  return authApiRequest<AfterSaleDetail>(`${refPath('/mp/orders', orderRef)}/after-sales`, {
    method: 'POST',
    data: body as unknown as Record<string, unknown>,
  });
}

export function fetchMpAfterSales(params: { status?: string; page: number; page_size?: number; order_no?: string }): Promise<AfterSaleListResponse> {
  return authApiRequest<AfterSaleListResponse>('/mp/after-sales', {
    method: 'GET',
    query: { status: params.status || undefined, order_no: params.order_no || undefined, page: params.page, page_size: params.page_size ?? 10 },
  });
}

export function fetchMpAfterSale(ref: string | number): Promise<AfterSaleDetail> {
  return authApiRequest<AfterSaleDetail>(refPath('/mp/after-sales', ref), { method: 'GET' });
}

export function cancelMpAfterSale(ref: string | number): Promise<AfterSaleDetail> {
  return authApiRequest<AfterSaleDetail>(`${refPath('/mp/after-sales', ref)}/cancel`, { method: 'POST' });
}
