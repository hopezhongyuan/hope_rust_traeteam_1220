import { fetchMpShop } from '../api/decoration';

export const SERVICE_PHONE_EMPTY_TIP = '客服电话未配置，请到后台「装修 → 店铺信息」补充';
export const SERVICE_PHONE_READ_FAIL_TIP = '客服电话读取失败，请到后台「装修 → 店铺信息」补充';

/** 小程序统一客服入口：实时读取后台「装修 → 店铺信息」的客服电话，原样调起拨号。 */
export async function callShopServicePhone(): Promise<void> {
  let phone = '';
  let readFailed = false;
  try {
    const shop = await fetchMpShop();
    phone = typeof shop?.service_phone === 'string' ? shop.service_phone : '';
  } catch {
    readFailed = true;
  }
  if (phone.trim()) {
    wx.makePhoneCall({ phoneNumber: phone });
    return;
  }
  wx.showToast({
    title: readFailed ? SERVICE_PHONE_READ_FAIL_TIP : SERVICE_PHONE_EMPTY_TIP,
    icon: 'none',
    duration: 3000,
  });
}
