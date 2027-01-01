import { reactive } from 'vue';
import { assetApi } from '../api/assets';
import { ApiClientError } from '../api/client';
import { sanitizeMerchantMessage } from '../utils/merchantError';
import type { AssetDetail, UploadCompleteRequest, UploadTicket, UploadTicketRequest } from '../api/types';
import {
  createIdempotencyKey,
  MAX_BATCH_COUNT,
  MAX_CONCURRENT_UPLOADS,
  validateBatchSize,
  validateUploadFile,
} from '../utils/asset';

export type UploadTaskStatus = 'queued' | 'reading' | 'uploading' | 'verifying' | 'success' | 'failed';

export interface UploadTask {
  id: string;
  idempotencyKey: string;
  file: File;
  filename: string;
  size: number;
  groupId: number | null;
  status: UploadTaskStatus;
  progress: number;
  width: number | null;
  height: number | null;
  sizeWarning: string;
  errorCode: string;
  httpStatus: number;
  errorMessage: string;
  retryable: boolean;
  objectKey: string;
  assetId: number | null;
  asset: AssetDetail | null;
  previewUrl: string;
  nextRetryAt: number;
  abortController: AbortController | null;
}

export interface BatchRejection {
  code: 'BATCH_LIMIT' | 'EMPTY_BATCH';
  status: number;
  message: string;
  count: number;
}

export interface UploadRuntime {
  requestTicket(body: UploadTicketRequest): Promise<UploadTicket>;
  completeUpload(body: UploadCompleteRequest): Promise<AssetDetail>;
  uploadToOss(
    ticket: UploadTicket,
    file: File,
    onProgress: (percent: number) => void,
    signal: AbortSignal,
  ): Promise<void>;
  readDimensions(file: File): Promise<{ width: number; height: number }>;
}

export function uploadToOssForm(
  ticket: UploadTicket,
  file: File,
  onProgress: (percent: number) => void,
  signal: AbortSignal,
): Promise<void> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    const method = (ticket.method || 'POST').toUpperCase();
    const formData = new FormData();
    if (method === 'POST') {
      for (const [key, value] of Object.entries(ticket.headers || {})) {
        formData.append(key, value);
      }
      formData.append('file', file, file.name);
    }

    xhr.open(method, ticket.upload_url);
    if (method !== 'POST') {
      for (const [key, value] of Object.entries(ticket.headers || {})) {
        if (key.toLowerCase() !== 'content-type') xhr.setRequestHeader(key, value);
      }
    }
    xhr.upload.onprogress = (event) => {
      if (event.lengthComputable && event.total > 0) {
        onProgress(Math.min(92, Math.round((event.loaded / event.total) * 92)));
      }
    };
    xhr.onload = () => {
      signal.removeEventListener('abort', onAbort);
      if (xhr.status >= 200 && xhr.status < 300) {
        onProgress(92);
        resolve();
      } else {
        reject(new ApiClientError(xhr.status, { code: 'OSS_UPLOAD_FAILED' }, '上传失败，请检查网络后重试'));
      }
    };
    xhr.onerror = () => {
      signal.removeEventListener('abort', onAbort);
      reject(new ApiClientError(0, { code: 'OSS_NETWORK_ERROR' }, '网络中断，OSS 直传未完成，可点击重试'));
    };
    xhr.onabort = () => {
      signal.removeEventListener('abort', onAbort);
      reject(new ApiClientError(0, { code: 'UPLOAD_CANCELLED' }, '已取消本次上传，未生成素材记录'));
    };
    const onAbort = () => xhr.abort();
    signal.addEventListener('abort', onAbort, { once: true });
    xhr.send(method === 'POST' ? formData : file);
  });
}

async function readImageDimensions(file: File): Promise<{ width: number; height: number }> {
  if (typeof createImageBitmap === 'function') {
    try {
      const bitmap = await createImageBitmap(file);
      const dims = { width: bitmap.width, height: bitmap.height };
      bitmap.close();
      if (dims.width > 0 && dims.height > 0) return dims;
    } catch {
      // fall through to HTMLImageElement
    }
  }
  return new Promise((resolve, reject) => {
    const url = URL.createObjectURL(file);
    const img = new Image();
    img.onload = () => {
      URL.revokeObjectURL(url);
      if (img.naturalWidth > 0 && img.naturalHeight > 0) {
        resolve({ width: img.naturalWidth, height: img.naturalHeight });
      } else {
        reject(new Error('无法读取图片宽高'));
      }
    };
    img.onerror = () => {
      URL.revokeObjectURL(url);
      reject(new Error('图片内容损坏，无法读取宽高'));
    };
    img.src = url;
  });
}

const defaultRuntime: UploadRuntime = {
  requestTicket: (body) => assetApi.uploadTicket(body),
  completeUpload: (body) => assetApi.completeUpload(body),
  uploadToOss: uploadToOssForm,
  readDimensions: readImageDimensions,
};

export interface EnqueueResult {
  accepted: boolean;
  taskIds: string[];
  rejection: BatchRejection | null;
}

type UploadSuccessListener = (asset: AssetDetail, task: UploadTask) => void;

export class AssetUploadManager {
  items: UploadTask[];
  lastBatchRejection: BatchRejection | null;
  ossConfigError: string;
  private activeIds: Set<string>;
  private abortMap: Map<string, AbortController>;
  private listeners: Set<UploadSuccessListener>;
  private retryTimers: Set<ReturnType<typeof setTimeout>>;
  private pumpScheduled: boolean;
  private idleResolvers: Array<() => void>;
  private sequence: number;
  private readonly runtime: UploadRuntime;
  private readonly maxConcurrent: number;
  private readonly concurrencyRetryMs: number;

  constructor(
    runtime: UploadRuntime = defaultRuntime,
    options: { maxConcurrent?: number; concurrencyRetryMs?: number } = {},
  ) {
    this.items = [];
    this.lastBatchRejection = null;
    this.ossConfigError = '';
    this.activeIds = new Set();
    this.abortMap = new Map();
    this.listeners = new Set();
    this.retryTimers = new Set();
    this.pumpScheduled = false;
    this.idleResolvers = [];
    this.sequence = 0;
    this.runtime = runtime;
    this.maxConcurrent = options.maxConcurrent || MAX_CONCURRENT_UPLOADS;
    this.concurrencyRetryMs = options.concurrencyRetryMs ?? 1200;
  }

  get activeCount(): number {
    return this.activeIds.size;
  }

  get summary(): { total: number; success: number; uploading: number; queued: number; failed: number } {
    let success = 0;
    let uploading = 0;
    let queued = 0;
    let failed = 0;
    for (const item of this.items) {
      if (item.status === 'success') success += 1;
      else if (item.status === 'failed') failed += 1;
      else if (item.status === 'queued') queued += 1;
      else uploading += 1;
    }
    return { total: this.items.length, success, uploading, queued, failed };
  }

  onSuccess(listener: UploadSuccessListener): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  clearBatchRejection(): void {
    this.lastBatchRejection = null;
  }

  clearCompleted(): void {
    this.items = this.items.filter((item) => item.status !== 'success');
  }

  enqueue(files: File[], groupId: number | null): EnqueueResult {
    const batchCheck = validateBatchSize(files.length);
    if (!batchCheck.ok) {
      const code = files.length === 0 ? 'EMPTY_BATCH' : 'BATCH_LIMIT';
      const rejection: BatchRejection = {
        code,
        status: files.length === 0 ? 400 : 400,
        message: batchCheck.message,
        count: files.length,
      };
      this.lastBatchRejection = rejection;
      if (files.length > MAX_BATCH_COUNT) {
        this.notifyIdleIfNeeded();
        return { accepted: false, taskIds: [], rejection };
      }
      return { accepted: false, taskIds: [], rejection };
    }
    this.lastBatchRejection = null;
    const taskIds: string[] = [];
    const created: UploadTask[] = [];
    for (const file of files) {
      this.sequence += 1;
      const id = `task-${Date.now()}-${this.sequence}`;
      taskIds.push(id);
      const localCheck = validateUploadFile(file);
      const task: UploadTask = {
        id,
        idempotencyKey: createIdempotencyKey(),
        file,
        filename: file.name,
        size: file.size,
        groupId,
        status: localCheck.ok ? 'queued' : 'failed',
        progress: 0,
        width: null,
        height: null,
        sizeWarning: '',
        errorCode: localCheck.ok ? '' : localCheck.code,
        httpStatus: localCheck.ok ? 0 : localCheck.status,
        errorMessage: localCheck.ok ? '' : localCheck.message,
        retryable: localCheck.ok ? true : false,
        objectKey: '',
        assetId: null,
        asset: null,
        previewUrl: typeof URL !== 'undefined' && URL.createObjectURL ? URL.createObjectURL(file) : '',
        nextRetryAt: 0,
        abortController: null,
      };
      created.push(task);
    }
    this.items = [...created, ...this.items];
    this.schedulePump();
    this.notifyIdleIfNeeded();
    return { accepted: true, taskIds, rejection: null };
  }

  retry(id: string): void {
    const task = this.items.find((item) => item.id === id);
    if (!task || task.status !== 'failed' || this.activeIds.has(id)) return;
    task.status = 'queued';
    task.progress = 0;
    task.errorCode = '';
    task.httpStatus = 0;
    task.errorMessage = '';
    task.retryable = true;
    task.nextRetryAt = 0;
    task.sizeWarning = '';
    this.schedulePump();
    this.notifyIdleIfNeeded();
  }

  get hasRetryableFailed(): boolean {
    return this.items.some((item) => item.status === 'failed' && item.retryable);
  }

  retryFailed(): void {
    const retryableTasks = this.items.filter((item) => item.status === 'failed' && item.retryable);
    if (retryableTasks.length === 0) return;
    for (const task of retryableTasks) {
      task.status = 'queued';
      task.progress = 0;
      task.errorCode = '';
      task.httpStatus = 0;
      task.errorMessage = '';
      task.retryable = true;
      task.nextRetryAt = 0;
      task.sizeWarning = '';
    }
    this.schedulePump();
    this.notifyIdleIfNeeded();
  }

  remove(id: string): void {
    const task = this.items.find((item) => item.id === id);
    if (!task) return;
    if (this.activeIds.has(id)) {
      this.abortMap.get(id)?.abort();
    }
    if (task.previewUrl) URL.revokeObjectURL(task.previewUrl);
    this.items = this.items.filter((item) => item.id !== id);
    this.activeIds.delete(id);
    this.abortMap.delete(id);
    this.pump();
    this.notifyIdleIfNeeded();
  }

  cancel(id: string): void {
    const task = this.items.find((item) => item.id === id);
    if (!task || !this.activeIds.has(id)) return;
    this.abortMap.get(id)?.abort();
  }

  whenIdle(): Promise<void> {
    if (this.isIdle()) return Promise.resolve();
    return new Promise((resolve) => this.idleResolvers.push(resolve));
  }

  private isIdle(): boolean {
    return (
      this.activeIds.size === 0 &&
      this.retryTimers.size === 0 &&
      !this.items.some((item) => item.status === 'queued')
    );
  }

  private notifyIdleIfNeeded(): void {
    if (!this.isIdle() || this.idleResolvers.length === 0) return;
    const resolvers = this.idleResolvers;
    this.idleResolvers = [];
    for (const resolve of resolvers) resolve();
  }

  private schedulePump(delay = 0): void {
    if (delay > 0) {
      const timer = setTimeout(() => {
        this.retryTimers.delete(timer);
        this.pump();
        this.notifyIdleIfNeeded();
      }, delay);
      this.retryTimers.add(timer);
      return;
    }
    if (this.pumpScheduled) return;
    this.pumpScheduled = true;
    queueMicrotask(() => {
      this.pumpScheduled = false;
      this.pump();
      this.notifyIdleIfNeeded();
    });
  }

  private pump(): void {
    const now = Date.now();
    while (this.activeIds.size < this.maxConcurrent) {
      const next = this.items.find((item) => item.status === 'queued' && item.nextRetryAt <= now);
      if (!next) break;
      next.status = 'reading';
      this.activeIds.add(next.id);
      void this.runTask(next);
    }
    const waitingAt = this.items
      .filter((item) => item.status === 'queued' && item.nextRetryAt > Date.now())
      .map((item) => item.nextRetryAt);
    if (waitingAt.length > 0 && this.retryTimers.size === 0) {
      this.schedulePump(Math.max(20, Math.min(...waitingAt) - Date.now()));
    }
  }

  private async runTask(task: UploadTask): Promise<void> {
    const controller = new AbortController();
    task.abortController = controller;
    this.abortMap.set(task.id, controller);
    try {
      const precheck = validateUploadFile(task.file);
      if (!precheck.ok) {
        this.failTask(task, precheck.code, precheck.status, precheck.message, false);
        return;
      }
      task.status = 'reading';
      const dims = await this.runtime.readDimensions(task.file);
      task.width = dims.width;
      task.height = dims.height;
      if (controller.signal.aborted) throw new ApiClientError(0, { code: 'UPLOAD_CANCELLED' }, '已取消上传');

      task.status = 'uploading';
      task.progress = Math.max(task.progress, 3);
      let ticket: UploadTicket;
      try {
        ticket = await this.runtime.requestTicket({
          filename: task.filename,
          size_bytes: task.size,
          mime: precheck.mime,
          idempotency_key: task.idempotencyKey,
        });
      } catch (err) {
        const apiErr = err instanceof ApiClientError ? err : new ApiClientError(0, { code: 'NETWORK_ERROR' }, '获取上传凭据失败');
        if (apiErr.status === 429 || apiErr.code === 'UPLOAD_CONCURRENCY_LIMIT') {
          task.status = 'queued';
          task.progress = 0;
          task.nextRetryAt = Date.now() + this.concurrencyRetryMs;
          task.errorMessage = '已有 3 个上传任务进行中，正在排队等待空位';
          this.schedulePump(this.concurrencyRetryMs);
          return;
        }
        if (apiErr.code === 'OSS_NOT_CONFIGURED') {
          this.ossConfigError = '素材存储暂不可用：文件未上传、未入库，请联系管理员完成存储配置后重试';
        }
        const notRetryable = apiErr.status === 400 || apiErr.status === 403 || apiErr.status === 413 || apiErr.status === 415 || apiErr.status === 503;
        this.failTask(task, apiErr.code, apiErr.status, sanitizeMerchantMessage(apiErr.message, '上传失败，请重试'), !notRetryable);
        return;
      }

      task.objectKey = ticket.object_key;
      task.progress = 5;
      await this.runtime.uploadToOss(
        ticket,
        task.file,
        (percent) => {
          task.progress = Math.max(task.progress, percent);
        },
        controller.signal,
      );
      if (controller.signal.aborted) throw new ApiClientError(0, { code: 'UPLOAD_CANCELLED' }, '已取消上传');

      task.status = 'verifying';
      task.progress = 96;
      const asset = await this.runtime.completeUpload({
        object_key: ticket.object_key,
        name: task.filename.slice(0, 60),
        group_id: task.groupId,
        width: dims.width,
        height: dims.height,
        idempotency_key: ticket.idempotency_key || task.idempotencyKey,
      });
      task.status = 'success';
      task.progress = 100;
      task.asset = asset;
      task.assetId = asset.id;
      task.sizeWarning = asset.size_warning || (Math.min(dims.width, dims.height) < 600 ? '最短边建议 ≥600px' : '');
      task.errorCode = '';
      task.errorMessage = '';
      for (const listener of this.listeners) listener(asset, task);
    } catch (err) {
      if (task.status === 'failed' && !task.retryable) return;
      const apiErr = err instanceof ApiClientError ? err : null;
      if (apiErr?.code === 'UPLOAD_CANCELLED' || controller.signal.aborted) {
        if (this.items.some((item) => item.id === task.id)) {
          this.failTask(task, 'UPLOAD_CANCELLED', 0, '已取消，未生成素材记录，可重试', true);
        }
        return;
      }
      const message = apiErr?.message || (err instanceof Error ? err.message : '上传失败，请重试');
      const code = apiErr?.code || 'UPLOAD_NETWORK_ERROR';
      if (code === 'OSS_NOT_CONFIGURED') {
        this.ossConfigError = '素材存储暂不可用：上传未完成，未生成素材记录';
      }
      const status = apiErr?.status ?? 0;
      const retryable = !(status === 400 || status === 403 || status === 413 || status === 415 || status === 503);
      this.failTask(task, code, status, sanitizeMerchantMessage(message, '上传失败，请重试'), retryable);
    } finally {
      task.abortController = null;
      this.abortMap.delete(task.id);
      this.activeIds.delete(task.id);
      this.pump();
      this.notifyIdleIfNeeded();
    }
  }

  private failTask(task: UploadTask, code: string, status: number, message: string, retryable: boolean): void {
    task.status = 'failed';
    task.errorCode = code;
    task.httpStatus = status;
    task.errorMessage = message;
    task.retryable = retryable;
  }
}

const manager = new AssetUploadManager();
export const uploadStore = reactive(manager) as AssetUploadManager;
