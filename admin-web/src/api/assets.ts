import { apiRequest } from './client';
import type {
  AssetDeleteResponse,
  AssetDetail,
  AssetGroupItem,
  AssetGroupListResponse,
  AssetListQuery,
  AssetListResponse,
  AssetMoveResponse,
  AssetPickerQuery,
  AssetUpdateRequest,
  BatchDeleteResponse,
  PickerResponse,
  UploadCompleteRequest,
  UploadTicket,
  UploadTicketRequest,
} from './types';

const noRedirect = { skipForbiddenRedirect: true } as const;

export const assetApi = {
  groups: () => apiRequest<AssetGroupListResponse>('/admin/assets/groups', { ...noRedirect }),
  createGroup: (body: { name: string; sort?: number }) =>
    apiRequest<AssetGroupItem>('/admin/assets/groups', { method: 'POST', body, ...noRedirect }),
  updateGroup: (id: number, body: { name?: string; sort?: number }) =>
    apiRequest<AssetGroupItem>(`/admin/assets/groups/${id}`, { method: 'PATCH', body, ...noRedirect }),
  deleteGroup: (id: number) =>
    apiRequest<{ id: number; deleted: boolean }>(`/admin/assets/groups/${id}`, {
      method: 'DELETE',
      ...noRedirect,
    }),

  list: (query: AssetListQuery) =>
    apiRequest<AssetListResponse>('/admin/assets', { query: { ...query }, ...noRedirect }),
  detail: (id: number) => apiRequest<AssetDetail>(`/admin/assets/${id}`, { ...noRedirect }),
  update: (id: number, body: AssetUpdateRequest) =>
    apiRequest<AssetDetail>(`/admin/assets/${id}`, { method: 'PATCH', body, ...noRedirect }),
  move: (ids: number[], groupId: number | null) =>
    apiRequest<AssetMoveResponse>('/admin/assets/move', {
      method: 'POST',
      body: { ids, group_id: groupId },
      ...noRedirect,
    }),
  remove: (id: number) =>
    apiRequest<AssetDeleteResponse>(`/admin/assets/${id}`, { method: 'DELETE', ...noRedirect }),
  batchRemove: (ids: number[]) =>
    apiRequest<BatchDeleteResponse>('/admin/assets/batch-delete', {
      method: 'POST',
      body: { ids },
      ...noRedirect,
    }),

  uploadTicket: (body: UploadTicketRequest) =>
    apiRequest<UploadTicket>('/admin/assets/upload-ticket', { method: 'POST', body, ...noRedirect }),
  completeUpload: (body: UploadCompleteRequest) =>
    apiRequest<AssetDetail>('/admin/assets', { method: 'POST', body, ...noRedirect }),

  picker: (query: AssetPickerQuery) =>
    apiRequest<PickerResponse>('/admin/assets/picker', { query: { ...query }, ...noRedirect }),
};
