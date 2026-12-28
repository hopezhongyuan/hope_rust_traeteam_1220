import type { SelfResetRequest } from '../api/types';
import { isValidPhone, PASSWORD_RULE_TEXT, passwordChecks } from './settings';

export type SelfResetField = 'current_password' | 'new_phone' | 'new_password' | 'confirm_password';

export interface SelfResetFormInput {
  currentPassword: string;
  newPhone: string;
  newPassword: string;
  confirmPassword: string;
}

export interface SelfResetErrorLike {
  status: number;
  code: string;
  field?: string | null;
  message?: string;
}

export function hasSelfResetTarget(input: Pick<SelfResetFormInput, 'newPhone' | 'newPassword'>): boolean {
  return input.newPhone.trim().length > 0 || input.newPassword.length > 0;
}

export function canSubmitSelfReset(
  input: Pick<SelfResetFormInput, 'currentPassword' | 'newPhone' | 'newPassword'>,
  submitting: boolean,
): boolean {
  return !submitting && input.currentPassword.length > 0 && hasSelfResetTarget(input);
}

export function validateSelfResetForm(input: SelfResetFormInput): Partial<Record<SelfResetField, string>> {
  const errors: Partial<Record<SelfResetField, string>> = {};
  const phone = input.newPhone.trim();
  if (!input.currentPassword) errors.current_password = '请输入当前密码';
  if (!phone && !input.newPassword) {
    errors.new_phone = '请至少填写新手机号或新密码一项';
  } else if (phone && !isValidPhone(phone)) {
    errors.new_phone = '请输入 11 位有效手机号（1 开头，第二位 3–9）';
  }
  if (input.newPassword) {
    if (!passwordChecks(input.newPassword).valid) errors.new_password = PASSWORD_RULE_TEXT;
    if (input.confirmPassword !== input.newPassword) errors.confirm_password = '两次输入的新密码不一致';
  } else if (input.confirmPassword) {
    errors.confirm_password = '请先填写新密码再输入确认密码';
  }
  return errors;
}

export function buildSelfResetPayload(input: SelfResetFormInput): SelfResetRequest {
  const phone = input.newPhone.trim();
  return {
    current_password: input.currentPassword,
    ...(phone ? { new_phone: phone } : {}),
    ...(input.newPassword ? { new_password: input.newPassword } : {}),
  };
}

export function mapSelfResetError(err: SelfResetErrorLike): { field: SelfResetField | null; message: string } {
  if (err.status === 403 || err.code === 'FORBIDDEN') {
    return { field: null, message: '无权限（403 FORBIDDEN）：仅超级管理员可使用自助重置，服务端已拒绝本次操作' };
  }
  if (err.status === 401 || err.code === 'UNAUTHORIZED' || err.code === 'SESSION_EXPIRED') {
    return { field: null, message: '登录状态已失效，请重新登录后再操作' };
  }
  if (err.status === 0 || err.code === 'NETWORK_ERROR') {
    return { field: null, message: '网络异常，请检查连接后重试' };
  }
  switch (err.code) {
    case 'INVALID_OLD_PASSWORD':
      return { field: 'current_password', message: '当前密码错误' };
    case 'PHONE_EXISTS':
      return { field: 'new_phone', message: '该手机号已被占用' };
    case 'WEAK_PASSWORD':
      return { field: 'new_password', message: `新密码强度不足：${PASSWORD_RULE_TEXT}` };
    case 'PASSWORD_REUSED':
      return { field: 'new_password', message: '新密码不能与最近密码相同（不得与当前或最近 3 次历史密码重复）' };
    case 'VALIDATION_ERROR':
      if (err.field === 'new_phone') return { field: 'new_phone', message: '请输入 11 位有效手机号' };
      if (err.field === 'new_password') return { field: 'new_password', message: PASSWORD_RULE_TEXT };
      if (err.field === 'current_password' || err.field === 'old_password') {
        return { field: 'current_password', message: '请填写当前密码后再提交' };
      }
      return { field: null, message: '提交内容校验未通过：请至少填写一项新内容，并检查手机号与密码格式' };
    default:
      return { field: null, message: '保存失败，请稍后重试' };
  }
}
