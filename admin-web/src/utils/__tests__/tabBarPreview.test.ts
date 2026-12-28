import { describe, expect, it } from 'vitest';
import { buildPreviewTabItems } from '../decoration';

describe('后台装修预览底栏与小程序口径一致', () => {
  it('读取已发布导航并在未发布/服务端 fallback 时回退默认四项（含购物车）', () => {
    const fallback = buildPreviewTabItems({ items: [], fallback: true }, 9, true);
    expect(fallback.map((n) => n.text)).toEqual(['首页', '分类', '购物车', '我的']);
    expect(fallback.map((n) => n.active)).toEqual([true, false, false, false]);

    const pub = buildPreviewTabItems({
      fallback: false,
      items: [
        { text: '商城首页', link: { type: 'page', target_id: 9 } },
        { text: '我的', link: { type: 'mine', target_id: null } },
      ],
    }, 9, true);
    expect(pub.map((n) => n.text)).toEqual(['商城首页', '我的']);
    expect(pub[0].active).toBe(true);
    expect(pub[1].active).toBe(false);
  });
});
