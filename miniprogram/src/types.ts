export interface MpCategoryChild {
  id: number;
  name: string;
  image_url: string | null;
  image_placeholder: boolean;
  sort_no: number;
}

export interface MpCategoryNode {
  id: number;
  name: string;
  image_url: string | null;
  image_placeholder: boolean;
  sort_no: number;
  children: MpCategoryChild[];
}

export interface MpCategoryTreeResponse {
  items: MpCategoryNode[];
}

export interface SpecValueDto {
  id: number;
  value: string;
  sort_no: number;
  sold_out: boolean | null;
}

export interface SpecGroupDto {
  id: number;
  name: string;
  sort_no: number;
  values: SpecValueDto[];
}

export interface MpProductCard {
  id: number;
  name: string;
  category_id: number;
  main_image_url: string | null;
  price_min_cents: number | null;
  price_max_cents: number | null;
  price_display: string | null;
  sku_count: number;
  stock_total: number | null;
  inventory_connected: boolean;
  sold_out: boolean | null;
  published_at: string | null;
  sales_30d: number;
  sales_pending: boolean;
}

export interface MpProductListResponse {
  items: MpProductCard[];
  page: number;
  page_size: number;
  total: number;
  has_more: boolean;
  sales_pending: boolean;
  inventory_connected: boolean;
}

export type MpSort = 'comprehensive' | 'price_asc' | 'price_desc' | 'sales';

export interface MpSkuDto {
  id: number;
  price_cents: number;
  price_display: string;
  spec_text: string;
  spec_value_ids: number[];
  available_stock: number | null;
  sellable: boolean | null;
  sold_out: boolean | null;
}

export interface MpProductDetail {
  id: number;
  name: string;
  category_id: number;
  status: string;
  main_image_url: string | null;
  image_urls: string[];
  detail_html: string;
  price_min_cents: number | null;
  price_max_cents: number | null;
  price_display: string | null;
  sku_count: number;
  stock_total: number | null;
  inventory_connected: boolean;
  sold_out: boolean | null;
  all_sold_out: boolean | null;
  purchasable: boolean | null;
  published_at: string | null;
  exclude_member_discount: boolean;
  sales_30d: number;
  sales_pending: boolean;
  spec_groups: SpecGroupDto[];
  skus: MpSkuDto[];
}
