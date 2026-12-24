export interface MockNotifyOptions {
  outTradeNo: string;
  transactionId?: string;
  amountCents: number;
  tradeState?: string;
  forgedSignature?: boolean;
}

export function buildMockNotifyRequest(options: MockNotifyOptions): {
  transactionId: string;
  rawBody: string;
  headers: Record<string, string>;
};

export function postMockNotify(
  apiBase: string,
  options: MockNotifyOptions,
): Promise<{ status: number; body: Record<string, unknown>; transactionId: string }>;
