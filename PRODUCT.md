# HOPE 商城 · 产品文档总览

> 来源：共享目录 `review-20261219/` 的 23 份冻结文件，已原样入库至 `docs/product/`，内容未改动。
> 本页仅整理冻结文档中的事实与链接；不新增业务决定，不修改需求口径。

## 1. 冻结文档清单与统计

| 编号 | 模块 | 需求版本 | 已确认问题 | 断言（正常/异常/合计） | 需求文档 | 设计稿 |
| --- | --- | --- | --- | --- | --- | --- |
| 01 | 商品模块 | v0.5（一致性修订 r2） | Q-01..Q-10（10） | 27 / 25 / 52 | [product-01-requirements.md](docs/product/product-01-requirements.md) | [product-01-design.html](docs/product/product-01-design.html) |
| 02 | 用户模块 | v0.5（一致性修订 r2） | Q-01..Q-08（8） | 14 / 20 / 34 | [product-02-requirements.md](docs/product/product-02-requirements.md) | [product-02-design.html](docs/product/product-02-design.html) |
| 03 | 订单模块 | v0.4（一致性修订 r2） | Q-01..Q-08（8） | 18 / 23 / 41 | [product-03-requirements.md](docs/product/product-03-requirements.md) | [product-03-design.html](docs/product/product-03-design.html) |
| 04 | 分销员模块 | v0.4（一致性修订 r1） | Q-01..Q-08（8） | 17 / 20 / 37 | [product-04-requirements.md](docs/product/product-04-requirements.md) | [product-04-design.html](docs/product/product-04-design.html) |
| 05 | 素材模块 | v0.4（一致性修订 r1） | Q-01..Q-06（6） | 12 / 19 / 31 | [product-05-requirements.md](docs/product/product-05-requirements.md) | [product-05-design.html](docs/product/product-05-design.html) |
| 06 | 装修模块 | v0.4（一致性修订 r1） | Q-01..Q-06（6） | 18 / 21 / 39 | [product-06-requirements.md](docs/product/product-06-requirements.md) | [product-06-design.html](docs/product/product-06-design.html) |
| 07 | 数据分析模块 | v0.5（一致性修订 r2） | Q-01..Q-06（6） | 17 / 18 / 35 | [product-07-requirements.md](docs/product/product-07-requirements.md) | [product-07-design.html](docs/product/product-07-design.html) |
| 08 | 库存模块 | v0.4（一致性修订 r2） | Q-01..Q-08（8） | 15 / 21 / 36 | [product-08-requirements.md](docs/product/product-08-requirements.md) | [product-08-design.html](docs/product/product-08-design.html) |
| 09 | 设置模块 | v0.7（平台参数配置按负责人 2026-12-27 决策追加；v0.7 字段分组与 key 对齐 TECH §22） | Q-01..Q-08（8）+ 决策六条 | 31 / 48 / 79 | [product-09-requirements.md](docs/product/product-09-requirements.md) | [product-09-design.html](docs/product/product-09-design.html)、[平台参数 01](docs/design/09-平台参数-01-配置总览.html)、[02](docs/design/09-平台参数-02-编辑与自检.html)、[03](docs/design/09-平台参数-03-证书与审计.html) |
| 10 | 营销模块 | v0.5（一致性修订 r2） | Q-01..Q-08（8） | 16 / 23 / 39 | [product-10-requirements.md](docs/product/product-10-requirements.md) | [product-10-design.html](docs/product/product-10-design.html)、[product-10-coupon-design.html](docs/product/product-10-coupon-design.html)、[product-10-community-design.html](docs/product/product-10-community-design.html) |
| 合计 | 10 个模块 | — | 76 项已确认 + 平台参数 6 条决策 | 185 / 238 / 423 | 10 份 | 15 份 |

- 设计总览入口：[docs/product/design-index.html](docs/product/design-index.html)；平台参数三份设计稿入口：[docs/design/design-index.html](docs/design/design-index.html)（共 15 份设计稿 15 个 HTML 文件：10 模块 12 份 + 09 平台参数 3 份；营销模块含会员积分 / 券与广告 / 社区 3 份）。
- 冻结文档中的版本行均标注“未开发”；09 平台参数配置 v0.7 状态为“设计已确认，待开发”。

## 2. 模块范围摘要（摘自各需求文档 §0）

- **01 商品**：后台分类（一二级同表 + 分类图）/ 商品（含 SPU 编码）/ 规格 SKU；小程序分类、列表搜索与排序、详情选规格。
- **02 用户**：微信登录与手机号绑定、用户主档、个人中心、积分 / 余额账户与流水、后台用户管理与禁用。
- **03 订单**：小程序立即购买、微信 JSAPI 支付、订单、售后、地址簿；后台订单、发货、退款与售后。
- **04 分销员**：商品级佣金配置、两级分销关系、佣金流水与 T+7 结算、提现审核与人工打款；小程序分销中心与带参分享。
- **05 素材**：图片素材分组、直传 OSS 与校验、检索、预览编辑、引用管理与删除校验、统一素材选择器。
- **06 装修**：微页面与七类区块、底部导航、主题与店铺信息、条款与隐私版本及同意记录。
- **07 数据分析**：经营总览、商品与分类分析、分销分析、用户分析、异步导出；T+1 日汇总。
- **08 库存**：单仓库存台账、入库单、出库单、盘点单、库存流水；03 订单锁库 / 扣减 / 释放契约预留（本期不实现）。
- **09 设置**：后台登录、子账号、角色与权限树、操作日志；后台账号与小程序用户完全隔离；v0.7 平台参数配置（miniprogram / pay / share 3 组 9 字段，字段分组与 key 对齐 TECH §22；库内优先 + 环境变量兜底、读写分离且写仅超管、先保存后自检且整组原子回滚、自检不显示平台联通状态、解密失败不回落环境变量、平台证书 30 / 7 天预警且私钥无下载、审计只记字段名与来源）。
- **10 营销**：会员等级与成长值、积分规则与兑换、优惠券、弹窗广告、社区审核。

## 3. 跨模块口径（摘自冻结文档，未新增）

- 金额使用整数分、比例使用万分比整数，不使用浮点存储。
- 库存唯一源为 08 台账；03 发起锁库 / 扣减 / 释放，08 执行且不主动扫描。
- 03 只存 `distributor_id` 与两级佣金快照字段；佣金规则、流水、结算与退款回冲归 04。
- 后台采用权限码校验与操作日志；服务端逐对象鉴权，界面隐藏不等于放行。
- PC Web 管理后台固定 1440、不做响应式；微信小程序按 375 设计。

## 4. 当前状态

- 需求与设计稿已冻结入库，**未开发、未建表、未生成测试用例**；09 平台参数配置 v0.7 为设计已确认、待开发（仅文档与设计稿，不写代码）。
- 冻结文档中存在的口径差异或待确认事项，本轮不自行裁定；如进入开发需由负责人/产品确认后再实现。
