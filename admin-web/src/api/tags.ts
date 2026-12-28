import { apiRequest } from './client';

export type TagLayer = 'trade' | 'behavior' | 'source' | 'manual';
export type TagStatus = 'enabled' | 'disabled' | 'merged';
export type TagMemberSource = 'auto' | 'manual' | 'merge';

export interface TagCondition {
  field: string;
  op: string;
  value: unknown;
}

export interface TagRule {
  match: 'all';
  conditions: TagCondition[];
}

export interface UserTagBrief {
  id: number;
  name: string;
  layer: string;
  source: string;
  status: string;
  matched_at: string;
}

export interface TagDetail {
  id: number;
  name: string;
  layer: TagLayer | string;
  description: string;
  rule: TagRule | TagCondition[] | null;
  rule_json?: TagRule | TagCondition[] | null;
  rule_summary: string | null;
  rule_version: number;
  status: TagStatus | string;
  merged_into: number | null;
  member_count: number;
  last_run_at: string | null;
  last_run_status: string | null;
  last_run_error: string | null;
  created_by: number | null;
  updated_by: number | null;
  created_at: string;
  updated_at: string;
  deleted_at: string | null;
}

export interface TagListStats {
  total: number;
  enabled: number;
  auto: number;
  manual: number;
  covered_users: number;
}

export interface TagListResponse {
  items: TagDetail[];
  total: number;
  page: number;
  page_size: number;
  stats: TagListStats;
}

export interface TagMemberItem {
  user_id: number;
  tag_id: number;
  user_no: string;
  nickname: string;
  avatar_url: string;
  phone_masked: string;
  user_status: number;
  source: TagMemberSource | string;
  matched_at: string;
  rule_version: number | null;
  operator_id: number | null;
  reason: string | null;
  created_at: string;
  updated_at: string;
}

export interface TagMemberListResponse {
  items: TagMemberItem[];
  total: number;
  page: number;
  page_size: number;
}

export interface TagMergeResponse {
  source_tag_id: number;
  target_tag_id: number;
  source_member_count: number;
  target_member_count: number;
  overlap_count: number;
  expected_new_count: number;
  added_count: number;
  target_member_count_after: number;
  requires_confirmation: boolean;
  merged: boolean;
}

export interface TagCouponReference {
  template_id: number;
  template_name: string;
}

export interface UserTagMutationResponse {
  tags: UserTagBrief[];
  added_count: number;
  removed_count: number;
  tag_count: number;
}

export interface TagBatchAssignResponse {
  requested_user_count: number;
  requested_tag_count: number;
  affected_user_count: number;
  added_count: number;
  skipped_count: number;
}

export interface TagListParams {
  layer?: string;
  status?: string;
  keyword?: string;
  page?: number;
  page_size?: number;
}

export interface TagSavePayload {
  name: string;
  layer?: TagLayer | string;
  description?: string;
  status?: 'enabled' | 'disabled';
  rule?: TagRule;
}

function readOpts(permission: string) {
  return { requiredPermission: permission, skipForbiddenRedirect: true } as const;
}

export function listTags(params: TagListParams = {}): Promise<TagListResponse> {
  return apiRequest<TagListResponse>('/admin/tags', {
    ...readOpts('tag:read'),
    query: {
      layer: params.layer || undefined,
      status: params.status || undefined,
      keyword: params.keyword?.trim() || undefined,
      page: params.page ?? 1,
      page_size: params.page_size ?? 20,
    },
  });
}

export function getTag(id: number): Promise<TagDetail> {
  return apiRequest<TagDetail>(`/admin/tags/${id}`, readOpts('tag:read'));
}

export function createTag(body: TagSavePayload): Promise<TagDetail> {
  return apiRequest<TagDetail>('/admin/tags', {
    ...readOpts('tag:manage'),
    method: 'POST',
    body,
  });
}

export function updateTag(id: number, body: Partial<TagSavePayload>): Promise<TagDetail> {
  return apiRequest<TagDetail>(`/admin/tags/${id}`, {
    ...readOpts('tag:manage'),
    method: 'PATCH',
    body,
  });
}

export function deleteTag(id: number): Promise<TagDetail> {
  return apiRequest<TagDetail>(`/admin/tags/${id}`, {
    ...readOpts('tag:manage'),
    method: 'DELETE',
  });
}

export function recalculateTag(id: number): Promise<TagDetail> {
  return apiRequest<TagDetail>(`/admin/tags/${id}/recalculate`, {
    ...readOpts('tag:manage'),
    method: 'POST',
    body: {},
  });
}

export function listTagMembers(
  id: number,
  params: { page?: number; page_size?: number; keyword?: string; source?: string } = {},
): Promise<TagMemberListResponse> {
  return apiRequest<TagMemberListResponse>(`/admin/tags/${id}/members`, {
    ...readOpts('tag:read'),
    query: {
      page: params.page ?? 1,
      page_size: params.page_size ?? 20,
      keyword: params.keyword?.trim() || undefined,
      source: params.source || undefined,
    },
  });
}

export function removeTagMember(id: number, userId: number, reason: string): Promise<UserTagMutationResponse> {
  return apiRequest<UserTagMutationResponse>(`/admin/tags/${id}/members/${userId}`, {
    ...readOpts('tag:assign'),
    method: 'DELETE',
    body: { reason: reason.trim() },
  });
}

export function getTagMergePreview(sourceId: number, targetTagId: number): Promise<TagMergeResponse> {
  return apiRequest<TagMergeResponse>(`/admin/tags/${sourceId}/merge-preview`, {
    ...readOpts('tag:manage'),
    query: { target_tag_id: targetTagId },
  });
}

export function mergeTags(sourceId: number, targetTagId: number, confirm: boolean): Promise<TagMergeResponse> {
  return apiRequest<TagMergeResponse>(`/admin/tags/${sourceId}/merge`, {
    ...readOpts('tag:manage'),
    method: 'POST',
    body: { target_tag_id: targetTagId, confirm },
  });
}

export function assignUserTags(userId: number, tagIds: number[], reason?: string): Promise<UserTagMutationResponse> {
  return apiRequest<UserTagMutationResponse>(`/admin/users/${userId}/tags`, {
    ...readOpts('tag:assign'),
    method: 'POST',
    body: { tag_ids: tagIds, reason: reason?.trim() || undefined },
  });
}

export function revokeUserTags(userId: number, tagIds: number[], reason: string): Promise<UserTagMutationResponse> {
  return apiRequest<UserTagMutationResponse>(`/admin/users/${userId}/tags`, {
    ...readOpts('tag:assign'),
    method: 'DELETE',
    body: { tag_ids: tagIds, reason: reason.trim() },
  });
}

export function batchAssignTags(
  userIds: number[],
  tagIds: number[],
  reason?: string,
): Promise<TagBatchAssignResponse> {
  return apiRequest<TagBatchAssignResponse>('/admin/users/tags/batch', {
    ...readOpts('tag:assign'),
    method: 'POST',
    body: { user_ids: userIds, tag_ids: tagIds, reason: reason?.trim() || undefined },
  });
}
