import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { fetchMpMe, updateMpProfile } from '../../api/user';
import { updateCachedUser } from '../session';
import { MpApiError } from '../../api/request';
import type { MpUserProfile } from '../../types';
import { PROFILE_VERSION_CONFLICT_MESSAGE } from '../userFormat';

vi.mock('../../api/user', () => ({
  createAvatarTicket: vi.fn(),
  fetchMpMe: vi.fn(),
  getLocalFileInfo: vi.fn(),
  updateMpProfile: vi.fn(),
  uploadAvatarToOss: vi.fn(),
}));

vi.mock('../session', () => ({
  getAccessToken: vi.fn(() => 'token-1'),
  updateCachedUser: vi.fn(),
}));

type SetupContext = {
  data: Record<string, any>;
  profileVersion?: number;
  setData: (patch: Record<string, unknown>) => void;
  loadProfile: () => Promise<void>;
  onNicknameInput: (e: { detail?: { value?: string } }) => void;
  onSave: () => Promise<void>;
  [key: string]: any;
};

let pageDefinition: Record<string, any> | null = null;

function makeProfile(version: number, nickname: string): MpUserProfile {
  return {
    version,
    user_no: 'U100001',
    nickname,
    avatar_url: '/assets/default-avatar.png',
    avatar_is_default: true,
    phone_masked: '138****6621',
    level_value: 1,
    level_name: '普通会员',
    status: 1,
    points: { balance: 0, total_earned: 0, total_spent: 0 },
    balance: { balance_cents: 0, balance_yuan: '0.00' },
    profile_completed: false,
    need_profile: true,
    registered_at: '2026-12-25T00:00:00Z',
    last_login_at: null,
  };
}

beforeAll(async () => {
  vi.stubGlobal('Page', (definition: Record<string, unknown>) => {
    pageDefinition = definition;
  });
  await import('../../pages/profile/setup');
});

beforeEach(() => {
  vi.mocked(fetchMpMe).mockReset();
  vi.mocked(updateMpProfile).mockReset();
  vi.mocked(updateCachedUser).mockReset();
  vi.stubGlobal('wx', {
    showToast: vi.fn(),
    reLaunch: vi.fn(),
    navigateBack: vi.fn(),
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
});

function instantiatePage(): SetupContext {
  const definition = pageDefinition!;
  const ctx = {
    ...definition,
    data: structuredClone(definition.data),
    setData(this: SetupContext, patch: Record<string, unknown>) {
      Object.assign(this.data, patch);
    },
  } as SetupContext;
  return ctx;
}

describe('D-02-02 完善资料乐观锁版本与 409 刷新', () => {
  it('加载后保存回传当前 version，成功后更新版本缓存并进入个人中心', async () => {
    vi.mocked(fetchMpMe).mockResolvedValueOnce(makeProfile(7, '小满'));
    vi.mocked(updateMpProfile).mockResolvedValueOnce({ ...makeProfile(8, '新昵称'), profile_completed: false });
    const page = instantiatePage();
    await page.loadProfile();
    page.onNicknameInput({ detail: { value: '新昵称' } });
    await page.onSave();

    expect(updateMpProfile).toHaveBeenCalledWith({ nickname: '新昵称', version: 7 });
    expect(page.profileVersion).toBe(8);
    expect(updateCachedUser).toHaveBeenCalledWith(expect.objectContaining({ version: 8, nickname: '新昵称' }));
    expect(wx.reLaunch).toHaveBeenCalledWith({ url: '/pages/mine/index' });
  });

  it('保存收到 409 时提示固定文案、重新拉取资料并回填最新版本与昵称，不跳转', async () => {
    vi.mocked(fetchMpMe)
      .mockResolvedValueOnce(makeProfile(3, '旧昵称'))
      .mockResolvedValueOnce(makeProfile(4, '他端最新昵称'));
    vi.mocked(updateMpProfile).mockRejectedValueOnce(new MpApiError(409, 'VERSION_CONFLICT', 'version mismatch'));
    const page = instantiatePage();
    await page.loadProfile();
    page.setData({ hasNewAvatar: true, avatarObjectKey: 'user-avatar/1/stale.png' });
    page.onNicknameInput({ detail: { value: '本端未保存昵称' } });
    await page.onSave();

    expect(updateMpProfile).toHaveBeenCalledWith({
      nickname: '本端未保存昵称',
      avatar_object_key: 'user-avatar/1/stale.png',
      version: 3,
    });
    expect(fetchMpMe).toHaveBeenCalledTimes(2);
    expect(page.profileVersion).toBe(4);
    expect(page.data.nickname).toBe('他端最新昵称');
    expect(page.data.hasNewAvatar).toBe(false);
    expect(page.data.avatarObjectKey).toBe('');
    expect(page.data.saveError).toBe(PROFILE_VERSION_CONFLICT_MESSAGE);
    expect(page.data.saving).toBe(false);
    expect(wx.showToast).toHaveBeenCalledWith({ title: PROFILE_VERSION_CONFLICT_MESSAGE, icon: 'none', duration: 2600 });
    expect(wx.reLaunch).not.toHaveBeenCalled();
  });
});
