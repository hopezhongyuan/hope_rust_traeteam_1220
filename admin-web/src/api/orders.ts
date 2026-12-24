import { apiRequest, type RequestOptions } from './client';

export interface OrderUserView {
  id: number;
  user_no: string;
  nickname: string;
  phone_masked: string;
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

export interface OrderItemBrief {
  product_name: string;
  sku_spec: string;
  image_url: string;
  qty: number;
  unit_price: number;
  item_amount: number;
}

export interface OrderItemView extends OrderItemBrief {
  id: number;
  spu_id: number;
  sku_id: number;
  sku_code?: string | null;
  paid_amount: number;
  refunded_qty: number;
  refunded_amount: number;
  refundable_qty: number;
  refundable_amount: number;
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
  user_id: number;
  user?: OrderUserView;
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
  user?: OrderUserView;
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
  user_id: number;
  user?: OrderUserView;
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
  user_id: number;
  user?: OrderUserView;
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

export interface AdminOrderListParams {
  order_no?: string;
  keyword?: string;
  phone?: string;
  receiver?: string;
  status?: string;
  from?: string;
  to?: string;
  page: number;
  page_size?: number;
}

export interface AfterSaleListParams {
  status?: string;
  type?: string;
  order_no?: string;
  from?: string;
  to?: string;
  page: number;
  page_size?: number;
}

export function listAdminOrders(params: AdminOrderListParams): Promise<OrderListResponse> {
  return apiRequest<OrderListResponse>('/admin/orders', {
    method: 'GET',
    requiredPermission: 'order:read',
    query: {
      order_no: params.order_no,
      keyword: params.keyword,
      phone: params.phone,
      receiver: params.receiver,
      status: params.status,
      from: params.from,
      to: params.to,
      page: params.page,
      page_size: params.page_size ?? 20,
    },
  });
}

export function getAdminOrder(id: number | string): Promise<OrderDetail> {
  return apiRequest<OrderDetail>(`/admin/orders/${encodeURIComponent(String(id))}`, {
    method: 'GET',
    requiredPermission: 'order:read',
  });
}

function writeOrderRequest<T>(path: string, method: RequestOptions['method'], body: unknown, perm: string): Promise<T> {
  return apiRequest<T>(path, {
    method,
    body: body === undefined ? undefined : body,
    requiredPermission: perm,
    skipForbiddenRedirect: true,
  });
}

export function shipAdminOrder(id: number | string, body: { company: string; tracking_no: string }): Promise<OrderDetail> {
  return writeOrderRequest(`/admin/orders/${id}/ship`, 'POST', body, 'order:ship');
}

export function updateAdminShipment(
  id: number | string,
  body: { company?: string; tracking_no?: string; reason?: string },
): Promise<OrderDetail> {
  return writeOrderRequest(`/admin/orders/${id}/shipment`, 'PATCH', body, 'order:ship');
}

export function remarkAdminOrder(id: number | string, body: { remark: string }): Promise<OrderDetail> {
  return writeOrderRequest(`/admin/orders/${id}/remark`, 'POST', body, 'order:ship');
}

export function cancelAdminOrder(id: number | string, body: { reason?: string }): Promise<OrderDetail> {
  return writeOrderRequest(`/admin/orders/${id}/cancel`, 'POST', body, 'order:refund');
}

export function listAdminAfterSales(params: AfterSaleListParams): Promise<AfterSaleListResponse> {
  return apiRequest<AfterSaleListResponse>('/admin/after-sales', {
    method: 'GET',
    requiredPermission: 'order:read',
    query: {
      status: params.status,
      type: params.type,
      order_no: params.order_no,
      from: params.from,
      to: params.to,
      page: params.page,
      page_size: params.page_size ?? 20,
    },
  });
}

export function getAdminAfterSale(id: number | string): Promise<AfterSaleDetail> {
  return apiRequest<AfterSaleDetail>(`/admin/after-sales/${encodeURIComponent(String(id))}`, {
    method: 'GET',
    requiredPermission: 'order:read',
  });
}

export function approveAdminAfterSale(id: number | string): Promise<AfterSaleDetail> {
  return writeOrderRequest(`/admin/after-sales/${id}/approve`, 'POST', undefined, 'order:refund');
}

export function rejectAdminAfterSale(id: number | string, body: { reason: string }): Promise<AfterSaleDetail> {
  return writeOrderRequest(`/admin/after-sales/${id}/reject`, 'POST', body, 'order:aftersale');
}

export function confirmReturnAdminAfterSale(id: number | string): Promise<AfterSaleDetail> {
  return writeOrderRequest(`/admin/after-sales/${id}/confirm-return`, 'POST', undefined, 'order:refund');
}
