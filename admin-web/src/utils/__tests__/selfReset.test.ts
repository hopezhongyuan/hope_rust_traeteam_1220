import { describe, expect, it } from 'vitest';
import {
  buildSelfResetPayload,
  canSubmitSelfReset,
  mapSelfResetError,
  validateSelfResetForm,
} from '../selfReset';
import { PASSWORD_RULE_TEXT } from '../settings';

const base = {
  currentPassword: 'AdminPass1',
  newPhone: '',
  newPassword: '',
  confirmPassword: '',
};

describe('超管自助重置表单校验与错误映射', () => {
  it('当前密码必填，新手机号与新密码至少填写一项', () => {
    expect(validateSelfResetForm({ ...base, currentPassword: '' }).current_password).toBeTruthy();
    const empty = validateSelfResetForm(base);
    expect(empty.new_phone).toBeTruthy();
    expect(validateSelfResetForm({ ...base, newPhone: '   ' }).new_phone).toBeTruthy();
    expect(validateSelfResetForm({ ...base, newPhone: '13800002222' })).toEqual({});
  });

  it('新手机号格式、新密码强度与确认密码一致性沿用现有规则', () => {
    expect(validateSelfResetForm({ ...base, newPhone: '123456' }).new_phone).toContain('11 位');
    expect(validateSelfResetForm({ ...base, newPassword: 'weak', confirmPassword: 'weak' }).new_password).toBe(PASSWORD_RULE_TEXT);
    expect(validateSelfResetForm({ ...base, newPassword: 'NewPass9A', confirmPassword: 'NewPass8A' }).confirm_password).toContain('不一致');
    expect(validateSelfResetForm({ ...base, newPassword: '', confirmPassword: 'NewPass9A' }).confirm_password).toBeTruthy();
    expect(validateSelfResetForm({ ...base, newPassword: 'NewPass9A', confirmPassword: 'NewPass9A' })).toEqual({});
  });

  it('留空新内容或当前密码、提交中时禁用提交按钮', () => {
    expect(canSubmitSelfReset(base, false)).toBe(false);
    expect(canSubmitSelfReset({ ...base, currentPassword: '' }, false)).toBe(false);
    expect(canSubmitSelfReset(base, true)).toBe(false);
    expect(canSubmitSelfReset({ ...base, newPhone: '13800002222' }, false)).toBe(true);
    expect(canSubmitSelfReset({ ...base, newPassword: 'NewPass9A' }, false)).toBe(true);
  });

  it('请求体仅携带非空可选字段，不携带确认密码', () => {
    expect(buildSelfResetPayload({ currentPassword: 'AdminPass1', newPhone: ' 13800002222 ', newPassword: '', confirmPassword: '' })).toEqual({
      current_password: 'AdminPass1',
      new_phone: '13800002222',
    });
    expect(buildSelfResetPayload({ currentPassword: 'AdminPass1', newPhone: '', newPassword: 'NewPass9A', confirmPassword: 'NewPass9A' })).toEqual({
      current_password: 'AdminPass1',
      new_password: 'NewPass9A',
    });
  });

  it('后端错误码映射为明确中文并定位到对应字段', () => {
    expect(mapSelfResetError({ status: 400, code: 'INVALID_OLD_PASSWORD', field: 'current_password' })).toEqual({
      field: 'current_password',
      message: '当前密码错误',
    });
    expect(mapSelfResetError({ status: 409, code: 'PHONE_EXISTS', field: 'new_phone' })).toEqual({
      field: 'new_phone',
      message: '该手机号已被占用',
    });
    expect(mapSelfResetError({ status: 400, code: 'WEAK_PASSWORD', field: 'new_password' }).field).toBe('new_password');
    expect(mapSelfResetError({ status: 400, code: 'WEAK_PASSWORD', field: 'new_password' }).message).toContain('大小写');
    expect(mapSelfResetError({ status: 400, code: 'PASSWORD_REUSED', field: 'new_password' }).message).toContain('不能与最近密码相同');
    expect(mapSelfResetError({ status: 400, code: 'VALIDATION_ERROR', field: 'new_phone' })).toEqual({
      field: 'new_phone',
      message: '请输入 11 位有效手机号',
    });
    expect(mapSelfResetError({ status: 400, code: 'VALIDATION_ERROR' }).field).toBeNull();
    expect(mapSelfResetError({ status: 400, code: 'VALIDATION_ERROR' }).message).toBeTruthy();
    expect(mapSelfResetError({ status: 400, code: 'VALIDATION_ERROR', field: 'old_password' }).field).toBe('current_password');
  });

  it('403、401 与网络异常给出明确中文提示且不包含密码内容', () => {
    const secret = 'SuperSecretPass9';
    const forbidden = mapSelfResetError({ status: 403, code: 'FORBIDDEN', message: `rejected ${secret}` });
    expect(forbidden.field).toBeNull();
    expect(forbidden.message).toContain('超级管理员');
    expect(forbidden.message).not.toContain('403');
    expect(forbidden.message).not.toContain('FORBIDDEN');
    expect(forbidden.message).not.toContain(secret);
    expect(mapSelfResetError({ status: 401, code: 'SESSION_EXPIRED' }).message).toContain('重新登录');
    expect(mapSelfResetError({ status: 0, code: 'NETWORK_ERROR' }).message).toContain('网络');
  });
});
