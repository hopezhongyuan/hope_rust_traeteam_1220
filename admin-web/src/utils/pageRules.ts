import { moduleForPath } from './navigation';

const PAGE_RULES: Record<string, string> = {
  "/admin/after-sale": "售后仅限已完成订单在完成后第 7 天 23:59（北京时间）前申请；同一订单同时仅一张进行中售后单。退货退款需确认收到退货后再退款。",
  "/admin/analytics/distributors": "分销员新增与累计、一级 / 二级佣金、已入账与待结算；退款回冲单列，待抵扣不重复计入；与 04 佣金余额口径一致。",
  "/admin/analytics/exports": "异步生成 CSV，文件 7 天有效；需 analytics:export，创建、重试、获取签名链接与下载均写审计日志；仅创建人可查看和下载。",
  "/admin/analytics/goods": "销量、销售额、退款额、维度退款率与下单转化；分类行可下钻到该分类商品，指标可与 03 订单明细对账。",
  "/admin/analytics/overview": "8 个核心指标、销售与订单趋势、环比与库存周转同屏；GMV 含运费、退款单列；金额以分计量，比率按万分比精确计算。",
  "/admin/analytics/scopes": "看板数据范围按角色固定为全部、指定分类或仅本人，服务端逐接口与逐范围校验；切换范围、导出与下载均写入审计日志。",
  "/admin/analytics/states": "实时读取 T+1 跑批批次、新鲜度、部分缺失、归档口径与 03/04/02 对账结果；下方边界工具直接向真实后端发起请求验证错误码。",
  "/admin/analytics/users": "新增用户、新老客构成、复购率与客单价拆分；新客指期内首次支付成功用户，复购按期内支付满 2 次统计，注册未支付不计入。",
  "/admin/assets": "单张 ≤5MB · 原图保留，不裁剪不压缩；单层分组，仅空分组可删。素材中心沿用 asset:read 权限，上传队列按 asset:upload 权限显示。",
  "/admin/assets/upload": "浏览器直传 OSS，服务端只做 MIME、字节数与宽高复核；校验通过即入库，失败不产生素材记录。",
  "/admin/category": "一二级同表展示，二级缩进显示归属；排序按同级生效，一级整组移动。分类图用于小程序一级导轨小图与二级宫格方图。",
  "/admin/decoration/consents": "按文档类型记录同意行为，含版本、时间、IP 与来源；同一用户同一文档版本仅一条（幂等）。记录永久保留，仅追加，不清理不过期。",
  "/admin/decoration/nav": "2–5 个 tab，配置文字、图标与跳转目标；保存后需发布生效，未发布沿用旧导航。跳转目标仅支持站内已发布对象。",
  "/admin/decoration": "页面上限 20 个（含首页）· 草稿与发布两态，每页保留最近 5 个版本；未发布页面在小程序返回 404 不可访问。",
  "/admin/decoration/preview": "预览当前草稿，标注未发布状态；发布后小程序按同一结构读取线上快照。",
  "/admin/decoration/shop": "名称、Logo、简介、客服电话与营业时间；保存后小程序即时读取，无需重新发布页面。",
  "/admin/decoration/states": "06 装修模块异常码、幂等、并发与权限口径速查与真实接口非破坏探测（对应需求 v0.3 §8.2 与 TECH §15.3–15.4）。",
  "/admin/decoration/terms": "两份独立富文本文档，各自版本号递增、当前版本唯一；发布后内容不可修改，旧版本只读保留。发布后用户需重新同意。",
  "/admin/decoration/theme": "单主色自动派生浅色（HSL 亮度 +8%）与深色（HSL 亮度 −8%），全站按钮、价格、标签与导航选中态统一取色；保存后即时生效。",
  "/admin/distribution/commissions": "佣金按支付快照生成，订单完成 T+7（上海自然日）每日 02:00 入账 02 余额；退款按比例向下取整回冲，余额不足转待抵扣，不写负余额。",
  "/admin/distribution": "仅两级关系，单上级、永久绑定。停用后不再产生新佣金；解绑只终止后续归属，历史佣金与日志保留。分销员身份在用户首次生成推广链接时开通。",
  "/admin/distribution/rules": "按商品设置一级 / 二级比例，万分比整数，两级合计不超过 100%；未配置默认 0。配置变更只影响之后的订单，已支付订单使用历史快照。",
  "/admin/distribution/states": "04 分销员模块异常码、幂等、冲突与四态口径速查（对应需求 v0.3 §8.2 与 TECH §14.3–14.5）。所有约束由服务端强制校验，前端提示不替代服务端裁决。",
  "/admin/distribution/withdrawals": "最低 1 元，同一分销员同一时间仅一笔待审核；提交即冻结，审核通过后由财务人工线下打款并回填凭证号，不做自动转账，打款失败不自动重试。",
  "/admin/inventory": "按 SKU 展示在库、锁定与可用；低库存阈值固定 10，零库存按可用为 0 判定。数量只统计实物，不含金额。",
  "/admin/inventory/ledger": "每次余额变动都写一条流水，记录类型、数量、变动前后在库与锁定、单据号与操作人；流水只追加，不提供编辑与删除。",
  "/admin/inventory/states": "库存模块各页面已内建加载骨架、空态清除筛选、失败重试与字段级报错；下方入口可直接进入真实接口驱动的异常流程。",
  "/admin/marketing/ads": "按北京时间自然日每人最多展示 1 次，展示即占用当天名额、关闭保底计次；按优先级降序选取当前时段内跳转目标有效的广告。",
  "/admin/marketing/community/detail": "正文、图片、敏感词命中与只追加审核日志；所有审核操作写入 audit_log。",
  "/admin/marketing/community": "主题与评论均先审后发；敏感词命中转人工复核（不自动拒绝），拒绝需填写理由，已通过内容可隐藏。",
  "/admin/marketing/coupon-grants": "覆盖领券中心主动领取（claim）、后台定向发放（grant）与积分兑换发券（exchange）三种渠道。",
  "/admin/marketing/coupons": "门槛按商品原价判定，优惠在会员折扣后扣减；一单一张，券后实付最低 1 分。本模块不提供模板复制与券作废入口。",
  "/admin/marketing/exchange-goods": "支持实物与优惠券；库存为积分商城自管库存（不占 01/08 库存），扣库存与扣积分同事务。",
  "/admin/marketing/exchanges": "兑换提交即 completed 终态，不可撤销；库存、积分或发券任一步失败整单回滚，不写入 failed 单。",
  "/admin/marketing/levels": "成长值按累计实付 1 元 = 1 点；阈值唯一且按升序决定等级，退款扣回后重算并允许降级。",
  "/admin/marketing/points": "返还积分 = 实付金额（元）× 返还比例向下取整；退款按比例扣回，积分长期有效、只兑换不抵现。",
  "/admin/marketing/states": "对应需求 v0.4 §8.2（23 条异常/边界）与 TECH §16.4 实现口径。前端提示不替代服务端裁决，所有权限由接口逐对象校验。",
  "/admin/order": "待支付订单 30 分钟自动取消并释放库存；发货后 10 天自动确认收货。后台取消仅限未发货订单，已支付取消仅原路退款。",
  "/admin/settings/platform": "小程序、微信支付与分享 3 组 9 字段集中配置。库内加密配置优先（db）、环境变量兜底（env）；库内密文解密失败直接报错（503），绝不回落环境变量。读取需 platform:read，写操作仅超管。",
  "/admin/product": "按名称或 SPU 编码、末级分类、状态与更新时间筛选；仅上架商品进入小程序。库存实时读取 08 台账可用库存。",
  "/admin/settings/account": "手机号在子账号内唯一，停用后手机号不释放。唯一超管不可停用、不可降级；角色调整后下一次请求即按新权限生效。",
  "/admin/settings/log": "记录登录成功 / 失败 / 锁定 / 解锁 / 退出与后台写操作。密码与密钥永不记录，手机号脱敏，历史日志展示操作时的角色名快照。",
  "/admin/settings/role": "权限树以 §5.4 权威清单为准：菜单为结构码（仅作层级展示与父子联动，标注不作鉴权），仅业务权限码参与服务端鉴权与保存。",
  "/admin/inventory/in": "提交后在同一事务内增加在库并写入正数流水；已提交单据只读，重复提交按幂等键返回原结果。",
  "/admin/inventory/out": "其他出库只校验可用库存：超可用整单拒绝，并发出库只有一笔成功；不使用锁定中的数量。",
  "/admin/inventory/stocktake": "保存即锁定时点快照；无快照差异时按「实盘 − 快照」生成盈亏流水，快照过期先重算。盘点不冻结交易。",
  "/admin/user": "一个手机号只对应一个主账号；同号换微信需显式换绑。禁用立即失效登录态，可随时启用，资产与流水保留。具备 tag:read 时可按标签多选筛选（任一/全部），标签列最多展示 2 个加 +N；具备 tag:assign 可勾选批量打手工标签（用户 1–500、标签 1–20）。",
  "/admin/user/tags": "四层标签：交易/行为/来源按白名单规则自动重算，手工层仅人工打标；上限 100、单用户 20、名称全局唯一；规则保存与重新启用即时重算，每日 03:00 全量兜底；同层合并不可撤销，被券引用禁止删除或作为合并源。",
  "/admin/overview": "概览固定位于一级菜单首位并作为有权限账号的登录默认落点；无概览权限时回退到第一个有权限的一级菜单。",
  "/admin/order/detail": "展示订单号、下单与支付时间；内部备注、发货、更正运单、取消订单与刷新按订单状态和权限展示，写操作幂等可审计。",
  "/admin/after-sale/detail": "支持拒绝申请、确认收到退货、同意退款/退货退款与刷新；审核和退款操作写审计并保证幂等。",
  "/admin/user/detail": "手机号默认脱敏；查看完整手机号需 user:phone:read，禁用/启用需 user:write；未同步或加载失败头像显示统一灰底人像占位。",
  "/admin/product/edit": "图片保存后同步 05 素材引用；初始库存仅草稿首次填写并生成 08 初始入库单，可用库存取服务端实时值；缺少 product:write 的角色表单只读。",
  "/admin/decoration/edit": "停止编辑 2 秒或切换区块自动保存草稿；保存草稿不改变线上版本，发布与回滚需 decoration:publish 权限。",
  "/admin/inventory/in/new": "提交后在同一事务内增加在库并写入正数流水；已提交单据只读，重复提交按幂等键返回原结果。",
  "/admin/inventory/out/new": "超可用库存整单拒绝，提交后扣减可用库存并写入流水；重复提交按幂等键返回原结果。",
  "/admin/distribution/detail": "分销员资料只读展示；解绑与启停需 distribution:manage 权限，解绑只终止后续归属，历史佣金与日志保留。"
};

const MODULE_RULES: Record<string, string> = {
  order: '手机号默认脱敏；发货、退款、售后与取消按专项权限控制，写操作幂等并记审计。',
  user: '手机号默认脱敏展示；未同步头像、空 URL 或加载失败统一使用灰底人像占位。',
  inventory: '单仓 · 默认仓；库存数量按实物计量，不含金额。',
  marketing: '先审后发 / 券不叠加 / 幂等防重；配置、券与社区操作按专项权限控制按钮。',
  distribution: '两级关系 · 自购不计佣；配置、管理与提现按专项权限控制。',
  decoration: '草稿与线上分离 · 保留 5 版；店铺信息保存后小程序与后台品牌即时同步。',
  analytics: 'T+1 02:30 跑批更新，口径可追溯；导出中心按 analytics:export 权限显示。',
  settings: '后台子账号真实会话；会话 8 小时到期、30 分钟闲置失效。',
};

export function rulesForRoute(path: string): string[] {
  const items: string[] = [];
  const exact = PAGE_RULES[path];
  if (exact) items.push(exact);
  else if (path.startsWith('/admin/inventory/stocktake/')) {
    items.push('保存即锁定时点快照；盘点差异按「实盘 − 快照」生成盈亏流水，快照过期先重算；已提交盘点只读。');
  }
  const mod = moduleForPath(path);
  if (mod && MODULE_RULES[mod.key]) items.push(MODULE_RULES[mod.key]);
  return items;
}
