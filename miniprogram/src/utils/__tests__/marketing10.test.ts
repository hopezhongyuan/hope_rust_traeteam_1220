import { describe, expect, it } from 'vitest';
import {
  collectPublic05Assets,
  couponConditionText,
  growthProgress,
  marketingMpErrorText,
  resolveAdJumpUrl,
  validateTopicDraft,
} from '../marketing';
import { orderActionErrorText } from '../order';
import { pointBizLabel } from '../userFormat';

describe('10 营销小程序工具函数', () => {
  it('成长值进度按当前与下一等级阈值计算并封顶', () => {
    expect(growthProgress(480, 0, { threshold: 500, points_needed: 20 }).percent).toBe(96);
    expect(growthProgress(500, 500, null).percent).toBe(100);
    expect(couponConditionText(0)).toBe('无门槛立减');
  });

  it('积分与券错误码映射为明确业务文案', () => {
    expect(marketingMpErrorText({ statusCode: 409, code: 'POINTS_INSUFFICIENT' })).toContain('积分余额不足');
    expect(marketingMpErrorText({ statusCode: 409, code: 'EXCHANGE_FINAL' })).toContain('不可撤销');
    expect(orderActionErrorText({ statusCode: 409, code: 'COUPON_THRESHOLD', message: '未满门槛' })).toContain('优惠券');
    expect(orderActionErrorText({ statusCode: 409, code: 'COUPON_USED', message: '已使用' })).toContain('409');
  });

  it('10 积分 biz_type 展示为中文业务名', () => {
    expect(pointBizLabel('order_award')).toBe('支付返积分');
    expect(pointBizLabel('exchange')).toBe('积分兑换');
    expect(pointBizLabel('refund_reversal')).toBe('退款扣回');
  });

  it('弹窗广告跳转仅允许合法站内目标', () => {
    expect(resolveAdJumpUrl({ jump_type: 'product', jump_target: '8' })).toBe('/pages/product/detail?id=8');
    expect(resolveAdJumpUrl({ jump_type: 'page', jump_target: 'home' })).toBe('/pages/index/index');
    expect(resolveAdJumpUrl({ jump_type: 'page', jump_target: 'https://x.test' })).toBeNull();
  });

  it('公开 05 素材提取去重并保留真实 URL', () => {
    const out = collectPublic05Assets([
      { logo_asset_id: 3, logo_url: 'https://oss.test/3.png' },
      { blocks: [{ props: { images: [{ asset_id: 3, url: 'https://oss.test/3.png' }, { asset_id: 4, url: 'https://oss.test/4.png' }] } }] },
    ]);
    expect(out).toEqual([{ asset_id: 3, url: 'https://oss.test/3.png' }, { asset_id: 4, url: 'https://oss.test/4.png' }]);
  });

  it('主题草稿长度、图片数量与重复校验', () => {
    expect(validateTopicDraft('标题', '正文', [1, 2])).toBe('');
    expect(validateTopicDraft('', '正文', [])).toContain('标题');
    expect(validateTopicDraft('标题', '正文', [2, 2])).toContain('重复');
    expect(validateTopicDraft('标题', '正文', [1,2,3,4,5,6,7,8,9,10])).toContain('9');
  });
});
