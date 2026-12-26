# Hope Rust 商城主链路压测报告（本地隔离环境）

- 被测版本：`main` / commit `c6e1cfa3e623985f8f37e53b1c678efb0cd0fc2a`（分支 `trae/agent-4f3db1be4e065af3`；未改产品代码、未提交/推送/发布）
- shop-api release 二进制 SHA-256：`30cfd48b76cb6c2522a66c925c4863a1f5fc8093c38ea7bc1e388c3ba1e66347`
- 生成时间：2026-12-26 21:14 CST
- **单机沙箱声明**：4 vCPU 配额 / 约 9 GiB；k6、模拟支付签名侧车、shop-api、PostgreSQL 同机；未部署 Redis；本地 mock 登录/支付；**结论仅作容量参考，不代表生产**。

## 结论摘要

- **总体判定：不通过**（读/写 300、500 档触发停止线中止；订单级对账存在 4 项违例；仅 100 并发档完成稳定窗口且无错误）。
- 读 100 并发（稳定 3 分钟）：100 并发：稳定阶段（180.1s），QPS 1,883.8，P50/P95/P99 1.66/4.33/7.91 ms，错误率 0.00%，判定：通过停止线
- 读 300 并发：300 并发：预热阶段（实测 12.5s；稳定阶段未执行），QPS 228.9，P50/P95/P99 2.42/10,005.26/10,033.36 ms，错误率 5.15%，判定：中止；命中：错误率 5.15% > 5%；P95 10.01s > 5s；应用日志数据库错误/连接池超时（2026-12-26T12:57:53.276732Z ERROR shop_infra::product::service: database error error=pool ）
- 读 500 并发：500 并发：预热阶段（实测 13.5s；稳定阶段未执行），QPS 305.6，P50/P95/P99 3.03/10,013.69/10,049.42 ms，错误率 9.46%，判定：中止；命中：错误率 9.46% > 5%；P95 10.01s > 5s；应用日志数据库错误/连接池超时（2026-12-26T12:58:10.873201Z ERROR shop_infra::product::service: database error error=pool ）
- 写 100 并发：100 并发：稳定阶段（180.3s），订单链/s 279.1（成功 279.1），链路 P50/P95/P99 51.0/101.0/137.0 ms，错误率 0.00%，判定：通过停止线（50,330 条链路全部成功；下单 P95 46.9 ms，回调 P95 52.8 ms）
- 写 300 并发：300 并发：预热阶段（实测 16.5s；稳定阶段未执行），订单链/s 123.3（成功 115.5），链路 P50/P95/P99 509.0/10,215.4/10,643.7 ms，错误率 6.34%，判定：中止；命中：错误率 6.34% > 5%；链路 P95 10.22s > 5s；应用日志数据库错误/连接池超时（2026-12-26T13:06:36.990877Z ERROR shop_infra::order::service: order database error error=p）
- 写 500 并发：500 并发：预热阶段（实测 13.3s；稳定阶段未执行），订单链/s 32.2（成功 0.8），链路 P50/P95/P99 11,149.0/12,405.6/12,853.1 ms，错误率 97.44%，判定：中止；命中：错误率 97.44% > 5%；链路 P95 12.41s > 5s；应用日志数据库错误/连接池超时（2026-12-26T13:06:55.921508Z ERROR shop_infra::order::service: order database error error=p）
- 一致性核对：SQL 24/28 项通过、4 项违例（已支付未扣减 55 单、无主锁定流水 17 笔、已支付缺营销入账 81 单、SKU 扣减数量不一致 45 个；全部位于 300/500 中止窗口，100 稳定窗口内 0 违例）；硬约束（无负库存/超卖/订单号重复/锁定超限/流水断裂）全部通过；取消释放 5/5、退款核对 2/2 通过。

## 1. 环境与造数（实测）

- 主机："Debian GNU/Linux 13 (trixie)"，内核 6.18.5，nproc 5，cgroup CPU 配额 `400000 100000`（4 核），内存约 9 GiB。
- 数据库：postgres (PostgreSQL) 17.12 (Debian 17.12-0+deb13u1)；全新隔离库 `hope_perf`（127.0.0.1:55432）；`perf_migrator`（DDL）与 `perf_app`（仅 DML，已验证不能 CREATE TABLE）分离；全量 13 个迁移成功（98 张表/视图）。
- PostgreSQL：`max_connections=400`、`shared_buffers=2GB`、`effective_cache_size=4GB`、`work_mem=16MB`、`maintenance_work_mem=512MB`、`max_wal_size=8GB`、`checkpoint_timeout=15min`、`synchronous_commit=on`。
- shop-api：release 二进制（rustc rustc 1.96.0 (ac68faa20 2026-05-25)），单实例 127.0.0.1:18500；`DATABASE_MAX_CONNECTIONS=100`（代码默认 10）、`DATABASE_ACQUIRE_TIMEOUT_SECS=10`。
- 适配器：`WECHAT_ADAPTER=mock`、`WECHAT_PAY_ADAPTER=mock`、`MARKETING_ADAPTER=internal`、`COMMISSION_ADAPTER=mock`（04 未实现，避免外网）、`DISTRIBUTION_WECHAT_ADAPTER=mock`；`REDIS_URL` 未设置（NoopCache 直读 DB）；OSS 占位不可达、读路径不访问。
- 压测：k6 v2.4.0 (commit/dd9395906d, go1.26.11, linux/amd64)；Node v22.23.4 运行 3 个本地签名侧车（仅用内置 mock 测试密钥）。
- 造数：500 在售商品 / 2,000 SKU / 每 SKU 库存 100,000（创建接口初始库存上限 999，其余经真实入库单接口补齐）；10 个二级分类；1,000 个 C 端用户与可用令牌及默认地址（mock 登录接口）；首页装修 v2（公告 + 3 个商品货架，约 14 KB）；种子超管按 e2e README SQL 写入并真实登录验证。

## 2. 负载模型

- 读：闭合常量 VU；首页装修 : 分类列表 : 商品详情 = 1 : 3 : 6；思考时间 50 ms；100/300/500 VU；预热 30s（独立、丢弃）+ 稳定 180s（独立、结果）；单档护栏 285s。
- 写：闭合常量 VU；真实接口下单（锁库存）→ 本地模拟微信支付平台签名 → 真实 `/mp/payments/wechat/notify`（验签/解密/状态机/扣减与支付后副作用）；70% 下单落在 20 个热 SKU、30% 均匀 2,000 SKU；qty=1；每 VU 独立用户+令牌、唯一 nonce 与 transaction_id；思考时间 300 ms；阶段同读。
- 错峰：每 VU 首次请求 3 秒内均匀错峰，避免同步尖峰；稳定窗口含该启动期（QPS 偏保守约 1%）。
- 停止线：错误率 >5%、P95 >5s、数据库报错或连接耗尽、库存负值/超卖/订单号重复、单档 >5 分钟。k6 阈值 `abortOnFail` + 外部看门狗（每 2s 检查 PG/应用日志、连接池 active、库存约束），触发即 SIGINT 中止并记录。

## 3. 结果总表（实测）

| 场景 | 并发 | 测量阶段 | 时长(s) | 样本量 | QPS / 链/s | P50 / P95 / P99 (ms) | 错误率 | 4xx / 5xx / 网络 | 判定 | 停止线命中 |
|---|---|---|---|---|---|---|---|---|---|---|
| READ | 100 | 稳定阶段（180.1s） | 180.1 | 339,188 请求 | 1,883.8 | 1.66 / 4.33 / 7.91 | 0.00% | 0 / 0 / 0 | 通过停止线 | — |
| READ | 300 | 预热阶段（实测 12.5s；稳定阶段未执行） | 12.5 | 2,856 请求 | 228.9 | 2.42 / 10,005.26 / 10,033.36 | 5.15% | 0 / 50 / 0 | 中止 | 错误率 5.15% > 5%；P95 10.01s > 5s；应用日志数据库错误/连接池超时（2026-12-26T12:57:53.276732Z ERROR shop_infra::product::service: database error error=pool ） |
| READ | 500 | 预热阶段（实测 13.5s；稳定阶段未执行） | 13.5 | 4,122 请求 | 305.6 | 3.03 / 10,013.69 / 10,049.42 | 9.46% | 0 / 290 / 0 | 中止 | 错误率 9.46% > 5%；P95 10.01s > 5s；应用日志数据库错误/连接池超时（2026-12-26T12:58:10.873201Z ERROR shop_infra::product::service: database error error=pool ） |
| WRITE | 100 | 稳定阶段（180.3s） | 180.3 | 50,330 链（成功 50,330） | 279.1 链/s | 51.00 / 101.00 / 137.00 | 0.00% | 0 / 0 / 0 | 通过停止线 | — |
| WRITE | 300 | 预热阶段（实测 16.5s；稳定阶段未执行） | 16.5 | 2,034 链（成功 1,905） | 123.3 链/s | 509.00 / 10,215.35 / 10,643.67 | 6.34% | 0 / 111 / 0 | 中止 | 错误率 6.34% > 5%；链路 P95 10.22s > 5s；应用日志数据库错误/连接池超时（2026-12-26T13:06:36.990877Z ERROR shop_infra::order::service: order database error error=p） |
| WRITE | 500 | 预热阶段（实测 13.3s；稳定阶段未执行） | 13.3 | 429 链（成功 11） | 32.2 链/s | 11,149.00 / 12,405.60 / 12,853.12 | 97.44% | 0 / 418 / 0 | 中止 | 错误率 97.44% > 5%；链路 P95 12.41s > 5s；应用日志数据库错误/连接池超时（2026-12-26T13:06:55.921508Z ERROR shop_infra::order::service: order database error error=p） |

### 3.1 读场景分端点

| 并发 | 阶段 | 端点 | 请求数 | QPS | P50 / P95 / P99 (ms) | 错误数 |
|---|---|---|---|---|---|---|
| 100 | 稳定阶段（180.1s） | 首页装修 /api/page/home | 33,918 | 188.4 | 2.80 / 6.28 / 10.83 | 0 |
| 100 | 稳定阶段（180.1s） | 分类商品列表 /mp/products | 101,756 | 565.1 | 1.64 / 3.84 / 7.07 | 0 |
| 100 | 稳定阶段（180.1s） | 商品详情 /mp/products/{id} | 203,514 | 1,130.3 | 1.52 / 3.95 / 7.56 | 0 |
| 300 | 预热阶段（实测 12.5s；稳定阶段未执行） | 首页装修 /api/page/home | 286 | 22.9 | 3.71 / 10,012.64 / 10,038.21 | 18 |
| 300 | 预热阶段（实测 12.5s；稳定阶段未执行） | 分类商品列表 /mp/products | 849 | 68.0 | 2.29 / 37.70 / 10,029.41 | 35 |
| 300 | 预热阶段（实测 12.5s；稳定阶段未执行） | 商品详情 /mp/products/{id} | 1,721 | 137.9 | 2.25 / 10,007.25 / 10,033.91 | 94 |
| 500 | 预热阶段（实测 13.5s；稳定阶段未执行） | 首页装修 /api/page/home | 416 | 30.8 | 4.94 / 10,021.28 / 10,056.19 | 45 |
| 500 | 预热阶段（实测 13.5s；稳定阶段未执行） | 分类商品列表 /mp/products | 1,226 | 90.9 | 2.73 / 10,008.19 / 10,047.23 | 111 |
| 500 | 预热阶段（实测 13.5s；稳定阶段未执行） | 商品详情 /mp/products/{id} | 2,480 | 183.8 | 2.87 / 10,015.88 / 10,047.93 | 234 |

### 3.2 写场景链路步骤

| 并发 | 阶段 | 迭代数 | 成功 | 失败 | 下单 P50/P95/P99 | 回调 P50/P95/P99 | 链路 P50/P95/P99 | 失败分类 |
|---|---|---|---|---|---|---|---|---|
| 100 | 稳定阶段（180.3s） | 50,330 | 50,330 | 0 | 21.5 / 46.9 / 67.4 | 24.5 / 52.8 / 73.1 | 51.0 / 101.0 / 137.0 | 下单 4xx/5xx/网络/体校验=0/0/0/0；签名侧车=0；回调 4xx/5xx/网络/体校验=0/0/0/0；异常=0 |
| 300 | 预热阶段（实测 16.5s；稳定阶段未执行） | 2,034 | 1,905 | 129 | 282.1 / 10,148.9 / 10,563.5 | 211.1 / 283.1 / 581.9 | 509.0 / 10,215.4 / 10,643.7 | 下单 4xx/5xx/网络/体校验=0/111/0/0；签名侧车=0；回调 4xx/5xx/网络/体校验=0/0/0/0；异常=18 |
| 500 | 预热阶段（实测 13.3s；稳定阶段未执行） | 429 | 11 | 418 | 10,857.1 / 12,249.1 / 12,374.2 | 10,008.7 / 11,862.3 / 11,917.9 | 11,149.0 / 12,405.6 / 12,853.1 | 下单 4xx/5xx/网络/体校验=0/396/0/0；签名侧车=0；回调 4xx/5xx/网络/体校验=0/22/0/0；异常=0 |

### 3.3 停止线触发记录

| 档位 | 退出码/阶段 | 触发原因 | 证据 | 触发时间(UTC) |
|---|---|---|---|---|
| READ 300 | [105] | 应用日志数据库错误/连接池超时 | <code>2026-12-26T12:57:53.276732Z ERROR shop_infra::product::service: database error error=pool timed out while waiting for an open connection</code> | 2026-12-26T12:57:53.984953+00:00 |
| READ 500 | [105] | 应用日志数据库错误/连接池超时 | <code>2026-12-26T12:58:10.873201Z ERROR shop_infra::product::service: database error error=pool timed out while waiting for an open connection</code> | 2026-12-26T12:58:12.721819+00:00 |
| WRITE 300 | [105] | 应用日志数据库错误/连接池超时 | <code>2026-12-26T13:06:36.990877Z ERROR shop_infra::order::service: order database error error=pool timed out while waiting for an open connection</code> | 2026-12-26T13:06:37.077711+00:00 |
| WRITE 500 | [105] | 应用日志数据库错误/连接池超时 | <code>2026-12-26T13:06:55.921508Z ERROR shop_infra::order::service: order database error error=pool timed out while waiting for an open connection</code> | 2026-12-26T13:06:56.736405+00:00 |

## 4. 图表

![读场景吞吐与延迟](charts/fig_read_qps_latency.png)

![读场景趋势](charts/fig_read_trend.png)

![写场景吞吐与延迟](charts/fig_write_qps_latency.png)

![写场景趋势](charts/fig_write_trend.png)

![写场景步骤延迟](charts/fig_write_steps.png)

![资源观测](charts/fig_resources.png)

![结果分布](charts/fig_status_distribution.png)

## 5. 资源观测（实测）

| 档位 | 窗口 | app CPU avg/max(%) | app RSS max(MB) | PG CPU avg/max(%) | k6 CPU avg/max(%) | 侧车 CPU max(%) | app 连接/active/lock_wait max | xact_commit/s | tup_inserted/s | 可用内存 min(MB) |
|---|---|---|---|---|---|---|---|---|---|---|
| READ 100 | steady | 82.1 / 90.4 | 31.6 | 77.9 / 90.0 | 75.4 / 85.0 | 0.0 | 81 / 4 / 0 | 11,327.2 | 0.0 | 7,882 |
| READ 300 | warmup | 9.2 / 60.0 | 58.3 | 8.1 / 56.5 | 11.2 / 83.0 | 0.0 | 100 / 0 / 0 | 1,233.1 | 0.0 | 7,082 |
| READ 500 | warmup | 11.8 / 75.5 | 83.9 | 9.8 / 70.5 | 27.9 / 204.5 | 0.0 | 100 / 2 / 0 | 1,658.4 | 0.0 | 6,381 |
| WRITE 100 | steady | 85.4 / 98.0 | 40.3 | 159.3 / 226.0 | 30.3 / 43.5 | 35.0 | 100 / 30 / 1 | 7,457.4 | 4,135.9 | 7,281 |
| WRITE 300 | warmup | 30.3 / 104.0 | 70.5 | 59.2 / 206.0 | 10.4 / 35.2 | 38.0 | 100 / 6 / 0 | 2,989.2 | 1,641.8 | 6,566 |
| WRITE 500 | warmup | 3.6 / 15.0 | 97.0 | 10.4 / 63.5 | 18.9 / 135.0 | 3.5 | 100 / 30 / 0 | 127.5 | 20.0 | 5,838 |

## 6. 瓶颈判断

**实测事实**

- 读 100 稳定：100 并发：稳定阶段（180.1s），QPS 1,883.8，P50/P95/P99 1.66/4.33/7.91 ms，错误率 0.00%，判定：通过停止线（app/PG/k6 平均约 0.8 核各；lock_wait=0）。
- 读 300：300 并发：预热阶段（实测 12.5s；稳定阶段未执行），QPS 228.9，P50/P95/P99 2.42/10,005.26/10,033.36 ms，错误率 5.15%，判定：中止；应用日志出现 `pool timed out while waiting for an open connection`，看门狗中止，稳定阶段未执行；5xx 50 次 + 响应体业务校验失败 97 次（库存降级/连接异常）。
- 读 500：500 并发：预热阶段（实测 13.5s；稳定阶段未执行），QPS 305.6，P50/P95/P99 3.03/10,013.69/10,049.42 ms，错误率 9.46%，判定：中止；同样因连接池超时中止；5xx 290 次 + 响应体校验失败 100 次。
- 写 100：100 并发：稳定阶段（180.3s），订单链/s 279.1（成功 279.1），链路 P50/P95/P99 51.0/101.0/137.0 ms，错误率 0.00%，判定：通过停止线；PG CPU 平均 159%/峰值 226%、app 85%/98%、k6 30%、侧车 31%；xact_commit 7,457/s、tup_inserted 4,136/s、lock_wait 峰值 1、LWLock 等待峰值 24。
- 写 300：300 并发：预热阶段（实测 16.5s；稳定阶段未执行），订单链/s 123.3（成功 115.5），链路 P50/P95/P99 509.0/10,215.4/10,643.7 ms，错误率 6.34%，判定：中止；失败=下单 5xx 111 + 回调异常标记 18（side_effect_failed）；日志 `order database error ... pool timed out`。
- 写 500：500 并发：预热阶段（实测 13.3s；稳定阶段未执行），订单链/s 32.2（成功 0.8），链路 P50/P95/P99 11,149.0/12,405.6/12,853.1 ms，错误率 97.44%，判定：中止；失败=下单 5xx 396 + 回调 5xx 22；大量在途请求被中止。
- 运行期 PG 日志无 ERROR/FATAL/PANIC；硬约束无负库存/超卖/锁定超限/订单号重复/流水断裂；取消/退款功能核对通过。
- 订单级对账违例 4 项：已支付未扣减 55 单（45 SKU）、无主锁定流水 17 笔、已支付缺营销入账 81 单、SKU 扣减数量不一致 45；全部在 21:06:20–21:06:57 中止窗口，此前（含 100 稳定窗口）均为 0。另有 55 笔 pending_pay 遗留锁定 55 件（超时任务未等待）。

**推断**

- 主因推断为“持连接再取连接”导致连接池饥饿：读路径 `list_products_mp` / `get_product_mp_detail` 持有连接期间调用 `fetch_stock` → `SqlInventoryGateway::available_stock` 再从池取第二条连接；下单在事务连接持有期间调用分销解析、营销报价、库存锁等再取连接。当瞬时需要第二连接的请求数达到池上限 100 时，全部连接被第一连接占住 → 10s acquire timeout → 批量 500，与 300/500 预热 10s 后集中出现 5xx、P95≈10s 的现象一致。
- 订单级违例推断源于取消/异常路径非原子：支付回调提交 paid 后再在事务外执行扣减/营销/佣金副作用，取连接失败直接返回 `side_effect_failed` 且不写 `order_anomaly`，客户端断开时 handler future 被丢弃也会跳过副作用；下单锁库存为独立事务先提交，外层回滚/取消时补偿未执行 → 无主 lock 流水。与违例全部集中于中止窗口吻合。
- 次级因素：单机 4 核配额下 k6/侧车与 SUT 争抢 CPU（读 100 稳定约 2.4 核、写 100 稳定约 3.1 核；500 档 k6 RSS 1.2–2.0GB），放大延迟；因此即使修复池饥饿，本次数值也不能作为服务端纯净容量。
- 未部署 Redis 导致首页装修每次直查 DB 多次；开启缓存预计可降低 DB 压力（需复测确认）。

## 7. 一致性与对账

- SQL 核对：24/28 通过，4 项违例（`paid_orders_missing_deduct`, `paid_orders_missing_marketing_side_effect`, `order_ledger_docs_without_order`, `paid_qty_vs_deduct_qty_mismatch_per_sku`）；硬约束（无负库存/超卖/订单号重复/锁定超限/流水断裂/退款金额一致）全部通过；违例仅订单级对账且全部位于 300/500 中止窗口（窗口前 0 违例）。
- 功能核对：待支付取消 5/5 通过；已支付→发货→确认收货→售后退款 2/2 通过（退款不回补库存、不产生 unlock，退款金额与实付一致）。
- 集中度与客户端超时重试：55 笔已支付未扣减、17 笔无主锁定、81 笔缺营销入账全部集中在 2026-12-26 21:06:20–21:06:57 +08（约 37 秒，写 300 中止于 21:06:37、写 500 中止于 21:06:56），此前（含 100 并发稳定窗口）为 0。本次 k6 无重试逻辑、写场景客户端超时 20s 而预热在 13–17s 内已被看门狗中止、网络失败计数为 0、nonce/transaction_id 无重复，因此本次数据不支持“客户端超时重试导致”；时间上与停止线 SIGINT 取消在途请求 + 连接池超时吻合。真实客户端/网关超时重试路径本次未覆盖，标注为**待 03 排查**。

| 核对项 | 违例数 | 结果 |
|---|---|---|
| inventory_on_hand_negative | 0 | PASS |
| inventory_locked_negative | 0 | PASS |
| inventory_locked_gt_on_hand | 0 | PASS |
| ledger_continuity_breaks | 0 | PASS |
| balance_vs_latest_ledger_mismatch | 0 | PASS |
| on_hand_vs_seed_and_deduct_mismatch | 0 | PASS |
| locked_vs_order_ledger_mismatch | 0 | PASS |
| order_no_duplicates | 0 | PASS |
| create_idem_duplicates | 0 | PASS |
| payment_txn_duplicates | 0 | PASS |
| orders_non_conforming_order_no | 0 | PASS |
| paid_orders_without_success_payment | 0 | PASS |
| payment_amount_mismatch | 0 | PASS |
| payment_without_order | 0 | PASS |
| paid_orders_missing_lock | 0 | PASS |
| paid_orders_missing_deduct | 55 | FAIL |
| paid_orders_missing_marketing_side_effect | 81 | FAIL |
| paid_orders_with_unlock | 0 | PASS |
| pending_orders_lock_deduct_anomaly | 0 | PASS |
| cancelled_orders_release_anomaly | 0 | PASS |
| order_ledger_docs_without_order | 17 | FAIL |
| deduct_ledger_without_success_payment | 0 | PASS |
| paid_qty_vs_deduct_qty_mismatch_per_sku | 45 | FAIL |
| refunded_amount_vs_success_refund_sum_mismatch | 0 | PASS |
| refunded_orders_not_fully_refunded | 0 | PASS |
| refund_without_order_or_after_sale_bad | 0 | PASS |
| inventory_release_failed_anomalies | 0 | PASS |
| open_anomalies_total | 0 | PASS |

| 数据事实 | 值 |
|---|---|
| 订单按状态 | <code>[[&quot;cancelled&quot;, 5], [&quot;paid&quot;, 62214], [&quot;pending_pay&quot;, 55], [&quot;refunded&quot;, 2]]</code> |
| 支付记录按状态 | <code>[[&quot;success&quot;, 62216]]</code> |
| 库存流水按 biz_type（笔数 / 数量合计） | <code>[[&quot;deduct&quot;, 62161, -62161], [&quot;in&quot;, 2000, 198002000], [&quot;initial&quot;, 2000, 1998000], [&quot;lock&quot;, 62293, 62293], [&quot;unlock&quot;, 5, -5]]</code> |
| 订单类库存流水（笔数 / 数量合计） | <code>[[&quot;deduct&quot;, 62161, -62161], [&quot;lock&quot;, 62293, 62293], [&quot;unlock&quot;, 5, -5]]</code> |
| 退款按状态（笔数 / 金额分） | <code>[[&quot;success&quot;, 2, 28730]]</code> |
| 售后按状态（笔数 / 金额分） | <code>[[&quot;completed&quot;, 2, 28730]]</code> |
| 订单异常按类型 | <code>[]</code> |
| 库存余额合计（行数 / on_hand / locked / min-on_hand / max-on_hand / min-locked / max-locked） | <code>[[2000, 199937839, 127, 99388, 99999, 0, 5]]</code> |
| 待支付订单数 / 锁定件数 | <code>[[55, 55]]</code> |
| 已支付未扣减订单数 / 锁定件数 | <code>[[55, 55]]</code> |
| 无主锁定流水笔数 / 锁定件数 | <code>[[17, 17]]</code> |
| 中止窗口前已支付未扣减订单数 | <code>[[0]]</code> |
| 中止窗口前已支付缺营销入账订单数 | <code>[[0]]</code> |
| 中止窗口前无主锁定流水笔数 | <code>[[0]]</code> |
| 已扣减总件数 | <code>[[62161]]</code> |
| 已支付订单总件数 | <code>[[62216]]</code> |
| C 端用户数 | <code>[[1000]]</code> |
| 在售商品数 | <code>[[500]]</code> |

## 8. 下一步建议

1. **P0** 消除读路径与下单事务内“持连接再取连接”的嵌套获取，避免池饥饿与 10s 超时（池=100 时瞬时二次取连接达到上限即可复现）。
2. **P0** 支付后副作用与锁库存补偿改为事务内或 outbox/可靠任务，确保请求取消/断连/取连接失败后可恢复；所有失败必须写 `order_anomaly` 并告警；清理孤儿锁定与前缀遗留。
3. **P0** 按生产规格明确 `DATABASE_MAX_CONNECTIONS`（默认仅 10）与 PG `max_connections`、acquire timeout，并增加快速失败/降级。
4. **P1** 启用 Redis 缓存首页装修读；评估后台 analytics export worker 对连接池的占用隔离。
5. **P1** 将 k6 与模拟支付签名侧车迁出 SUT 主机后复测；补充 ramp/混合读写/长稳/热点 SKU/断连取消故障注入，再确定生产容量。
6. 发布前需完成上述修复与独立复测，并另行取得发布授权。

## 9. 局限与未验证

- 单机沙箱（4 vCPU 配额、9 GiB），压测器/侧车/SUT 同机，非生产规格；数值仅作容量参考。
- 未部署 Redis；OSS 用不可达占位但读路径不访问；微信登录/支付/回调签名与佣金均为本地 mock（非真实微信平台/商户）。
- 只覆盖首页装修/分类列表/商品详情读与下单→回调→扣减写链路；未覆盖后台、优惠券/积分/分销分享、售后高并发、搜索、导出、混合读写、长稳与故障注入。
- 读/写 300、500 档在预热阶段触发停止线中止，未取得其稳定阶段容量数据。
- 第 4/5/7 节数值与证据为实测；第 6 节根因解释与第 8 节建议为基于代码与观测的推断，需修复后复测验证。

## 10. 交付物

- `report.html`、`report.md`、`charts/*.png`、`raw/<scenario>_<vus>/*`（summary/warmup_summary/meta/samples/logs）、`raw/reconciliation.json`、`raw/functional_checks.json`、`raw/baseline.json`、`raw/report_data.json`、`raw/evidence/`、`scripts/`。
- 边界：仅本机隔离环境 127.0.0.1；未对生产或他人环境施压；未改产品代码/迁移/文档；未提交/推送/发布；未开通付费资源。
