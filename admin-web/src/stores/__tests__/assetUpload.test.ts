import { describe, expect, it, vi } from 'vitest';
import { ApiClientError } from '../../api/client';
import type { AssetDetail, UploadCompleteRequest, UploadTicket, UploadTicketRequest } from '../../api/types';
import { AssetUploadManager, type UploadRuntime } from '../assetUpload';

function makeTicket(filename: string, key: string): UploadTicket {
  return {
    idempotency_key: key,
    object_key: `assets/test/${filename}`,
    method: 'POST',
    upload_url: 'http://oss.local/',
    headers: { key: `assets/test/${filename}` },
    expires_at: new Date(Date.now() + 900_000).toISOString(),
    max_bytes: 5 * 1024 * 1024,
  };
}

function makeAsset(id: number, width = 1240, height = 1240, warning: string | null = null): AssetDetail {
  return {
    id,
    name: `asset-${id}.jpg`,
    group_id: 3,
    group_name: '商品主图',
    object_key: `assets/test/${id}.jpg`,
    url: `http://oss.local/assets/test/${id}.jpg`,
    mime: 'image/jpeg',
    ext: 'jpg',
    bytes: 422272,
    width,
    height,
    ref_count: 0,
    uploaded_by: 1001,
    status: 'active',
    size_warning: warning,
    created_at: '2026-12-24T00:00:00Z',
    updated_at: '2026-12-24T00:00:00Z',
    deleted_at: null,
    deleted_by: null,
    references: [],
  };
}

function makeRuntime(overrides: Partial<UploadRuntime> = {}) {
  let idSeq = 0;
  const tickets: UploadTicketRequest[] = [];
  const completes: UploadCompleteRequest[] = [];
  const runtime: UploadRuntime = {
    requestTicket: vi.fn(async (body: UploadTicketRequest) => {
      tickets.push(body);
      idSeq += 1;
      return makeTicket(body.filename, body.idempotency_key || `auto-${idSeq}`);
    }),
    completeUpload: vi.fn(async (body: UploadCompleteRequest) => {
      completes.push(body);
      return makeAsset(completes.length, body.width, body.height, Math.min(body.width, body.height) < 600 ? '最短边建议 ≥600px' : null);
    }),
    uploadToOss: vi.fn(async (_ticket, _file, onProgress) => {
      onProgress(50);
      onProgress(100);
    }),
    readDimensions: vi.fn(async () => ({ width: 1240, height: 1240 })),
    ...overrides,
  };
  return { runtime, tickets, completes };
}

describe('上传队列并发与批次规则（ASSET-AST-01、BR-UP-04/09、E-12）', () => {
  it('单批 21 张整批拒绝且不调用任何上传接口', async () => {
    const { runtime, tickets } = makeRuntime();
    const manager = new AssetUploadManager(runtime);
    const files = Array.from({ length: 21 }, (_, i) => new File(['x'], `f${i}.jpg`, { type: 'image/jpeg' }));
    const res = manager.enqueue(files, 3);
    expect(res.accepted).toBe(false);
    expect(res.rejection).toMatchObject({ code: 'BATCH_LIMIT', status: 400, count: 21 });
    expect(manager.items).toHaveLength(0);
    await manager.whenIdle();
    expect(tickets).toHaveLength(0);
  });

  it('同时最多 3 个 OSS 直传并发，20 张全部最终入库', async () => {
    let inFlight = 0;
    let maxInFlight = 0;
    const pendingReleases: Array<() => void> = [];
    const { runtime } = makeRuntime({
      uploadToOss: vi.fn(async (_ticket, _file, onProgress) => {
        inFlight += 1;
        maxInFlight = Math.max(maxInFlight, inFlight);
        onProgress(40);
        await new Promise<void>((resolve) => pendingReleases.push(resolve));
        inFlight -= 1;
        onProgress(100);
      }),
    });
    const manager = new AssetUploadManager(runtime, { maxConcurrent: 3 });
    const files = Array.from({ length: 20 }, (_, i) => new File(['data'], `p${i}.jpg`, { type: 'image/jpeg' }));
    expect(manager.enqueue(files, 3).accepted).toBe(true);

    while (pendingReleases.length < 3) {
      await new Promise((r) => setTimeout(r, 5));
    }
    expect(pendingReleases.length).toBe(3);
    const drain = manager.whenIdle();
    let released = 0;
    while (released < 20) {
      const batch = pendingReleases.splice(0);
      for (const release of batch) release();
      released += batch.length;
      await new Promise((r) => setTimeout(r, 5));
    }
    await drain;
    expect(maxInFlight).toBeLessThanOrEqual(3);
    expect(manager.summary).toMatchObject({ total: 20, success: 20, failed: 0 });
  });

  it('本地拒绝 gif 与 6.2MB 文件，不发放凭据也不伪造成功', async () => {
    const { runtime, tickets } = makeRuntime();
    const manager = new AssetUploadManager(runtime);
    manager.enqueue(
      [
        new File(['GIF89a'], 'a.gif', { type: 'image/gif' }),
        new File(['x'.repeat(10)], 'big.jpg', { type: 'image/jpeg' }),
        new File(['x'.repeat(6 * 1024 * 1024)], '6mb.jpg', { type: 'image/jpeg' }),
      ],
      null,
    );
    await manager.whenIdle();
    expect(manager.items.filter((t) => t.status === 'failed')).toHaveLength(2);
    expect(manager.items.map((t) => t.errorCode)).toContain('ASSET_TYPE_UNSUPPORTED');
    expect(manager.items.map((t) => t.errorCode)).toContain('ASSET_TOO_LARGE');
    expect(tickets).toHaveLength(1);
  });

  it('仅本地校验失败时不显示重试失败项入口，retryFailed 也不重新排队', async () => {
    const { runtime, tickets } = makeRuntime();
    const manager = new AssetUploadManager(runtime);
    manager.enqueue(
      [
        new File(['GIF89a'], 'anim.gif', { type: 'image/gif' }),
        new File(['x'.repeat(6 * 1024 * 1024)], 'oversize.jpg', { type: 'image/jpeg' }),
      ],
      null,
    );
    await manager.whenIdle();
    expect(manager.summary.failed).toBe(2);
    expect(manager.hasRetryableFailed).toBe(false);

    manager.retryFailed();
    await manager.whenIdle();
    expect(manager.items.every((t) => t.status === 'failed' && !t.retryable)).toBe(true);
    expect(tickets).toHaveLength(0);
  });

  it('混合失败时 retryFailed 只重试 retryable 项，保留本地校验失败原状', async () => {
    let failNetworkOnce = true;
    const { runtime, tickets } = makeRuntime({
      uploadToOss: vi.fn(async (_t, _f, onProgress) => {
        if (failNetworkOnce) {
          failNetworkOnce = false;
          throw new ApiClientError(0, { code: 'OSS_NETWORK_ERROR' }, '网络中断');
        }
        onProgress(100);
      }),
    });
    const manager = new AssetUploadManager(runtime);
    manager.enqueue(
      [
        new File(['GIF89a'], 'local.gif', { type: 'image/gif' }),
        new File(['ok'], 'network.jpg', { type: 'image/jpeg' }),
      ],
      null,
    );
    await manager.whenIdle();
    expect(manager.summary.failed).toBe(2);
    expect(manager.hasRetryableFailed).toBe(true);
    const localTask = manager.items.find((t) => t.filename === 'local.gif')!;
    const networkTask = manager.items.find((t) => t.filename === 'network.jpg')!;
    expect(localTask.retryable).toBe(false);
    expect(networkTask.retryable).toBe(true);

    manager.retryFailed();
    await manager.whenIdle();
    expect(networkTask.status).toBe('success');
    expect(localTask.status).toBe('failed');
    expect(localTask.retryable).toBe(false);
    expect(localTask.errorCode).toBe('ASSET_TYPE_UNSUPPORTED');
    expect(manager.summary.failed).toBe(1);
    expect(manager.hasRetryableFailed).toBe(false);
    expect(tickets).toHaveLength(2);
    expect(tickets.every((t) => t.filename === 'network.jpg')).toBe(true);
  });
});

describe('OSS 未配置、失败重试幂等、尺寸建议与 429 退避', () => {
  it('OSS 未配置 503 时明确失败，绝不显示成功', async () => {
    const { runtime } = makeRuntime({
      requestTicket: vi.fn(async () => {
        throw new ApiClientError(503, { code: 'OSS_NOT_CONFIGURED', message: 'OSS 未配置，无法完成素材上传' }, 'OSS 未配置');
      }),
    });
    const manager = new AssetUploadManager(runtime);
    manager.enqueue([new File(['x'], 'a.jpg', { type: 'image/jpeg' })], 1);
    await manager.whenIdle();
    expect(manager.items[0].status).toBe('failed');
    expect(manager.items[0].errorCode).toBe('OSS_NOT_CONFIGURED');
    expect(manager.items[0].assetId).toBeNull();
    expect(manager.ossConfigError).toContain('素材存储暂不可用');
    expect(manager.ossConfigError).not.toMatch(/503|OSS_NOT_CONFIGURED|HTTP/);
    expect(manager.items[0].errorMessage).not.toMatch(/503|HTTP/);
    expect(manager.summary.success).toBe(0);
  });

  it('网络中断重试沿用同一 idempotencyKey，成功后仅一条素材记录', async () => {
    let shouldFail = true;
    const seenKeys: string[] = [];
    const base = makeRuntime({
      uploadToOss: vi.fn(async (_t, _f, onProgress) => {
        if (shouldFail) {
          shouldFail = false;
          throw new ApiClientError(0, { code: 'OSS_NETWORK_ERROR' }, '网络中断');
        }
        onProgress(100);
      }),
    });
    base.runtime.requestTicket = vi.fn(async (body: UploadTicketRequest) => {
      seenKeys.push(body.idempotency_key || '');
      return makeTicket(body.filename, body.idempotency_key || 'k');
    });
    const manager = new AssetUploadManager(base.runtime);
    const okSpy = vi.fn();
    manager.onSuccess(okSpy);
    manager.enqueue([new File(['x'], 'retry.jpg', { type: 'image/jpeg' })], 1);
    await manager.whenIdle();
    const task = manager.items[0];
    expect(task.status).toBe('failed');
    expect(task.retryable).toBe(true);
    const firstKey = task.idempotencyKey;

    manager.retry(task.id);
    await manager.whenIdle();
    expect(task.status).toBe('success');
    expect(seenKeys[0]).toBe(firstKey);
    expect(seenKeys[1]).toBe(firstKey);
    expect(base.completes).toHaveLength(1);
    expect(base.completes[0].idempotency_key).toBe(firstKey);
    expect(okSpy).toHaveBeenCalledTimes(1);
  });

  it('400×400 最短边建议提示保留在成功任务中，不阻断入库', async () => {
    const { runtime } = makeRuntime({
      readDimensions: vi.fn(async () => ({ width: 400, height: 400 })),
    });
    const manager = new AssetUploadManager(runtime);
    manager.enqueue([new File(['x'], 'small.jpg', { type: 'image/jpeg' })], null);
    await manager.whenIdle();
    expect(manager.items[0].status).toBe('success');
    expect(manager.items[0].sizeWarning).toContain('≥600px');
  });

  it('服务端 429 并发上限时自动排队重试且不中断其他任务', async () => {
    let activeBackendPending = 0;
    const { runtime } = makeRuntime({
      requestTicket: vi.fn(async (body: UploadTicketRequest) => {
        if (activeBackendPending >= 3 && body.idempotency_key === 'will-retry' && activeBackendPending > 0) {
          throw new ApiClientError(429, { code: 'UPLOAD_CONCURRENCY_LIMIT', message: '并发上限 3' }, '并发上限');
        }
        activeBackendPending += 1;
        return makeTicket(body.filename, body.idempotency_key || 'auto');
      }),
      uploadToOss: vi.fn(async () => {
        await new Promise((r) => setTimeout(r, 30));
      }),
      completeUpload: vi.fn(async (body: UploadCompleteRequest) => {
        activeBackendPending = Math.max(0, activeBackendPending - 1);
        return makeAsset(1, body.width, body.height);
      }),
    });
    let throttleLeft = 3;
    runtime.requestTicket = vi.fn(async (body: UploadTicketRequest) => {
      if (throttleLeft > 0 && body.filename === 'fourth.jpg') {
        throttleLeft -= 1;
        throw new ApiClientError(429, { code: 'UPLOAD_CONCURRENCY_LIMIT', message: '第 4 个上传受限' }, '第 4 个上传受限');
      }
      return makeTicket(body.filename, body.idempotency_key || 'k');
    });
    const manager = new AssetUploadManager(runtime, { concurrencyRetryMs: 15 });
    manager.enqueue(
      Array.from({ length: 4 }, (_, i) => new File(['x'], i === 3 ? 'fourth.jpg' : `f${i}.jpg`, { type: 'image/jpeg' })),
      null,
    );
    await manager.whenIdle();
    expect(manager.summary.success).toBe(4);
    expect(manager.summary.failed).toBe(0);
  });
});
