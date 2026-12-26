# Hope Rust 商城主链路压测报告 · Round 2（修复后复跑）

- 被测版本：`main` / commit `41acea0732f5585829e912b6b7ab7b73abc49b55`（fix(order,infra): 消除连接池重入并保证支付-库存-营销最终一致）
- 构建：**release** profile（源码由 `git archive 41acea0` 导出，二进制 SHA-256 `67d3d03190f547ae7de4b67806b52e4b30070f56840bfb9693adb5ae65be97e4`，27113992 字节）
- 数据库：全新隔离集群 `hope_perf2`（PG 17.12，127.0.0.1:55433，14 个迁移，`perf2_migrator`/`perf2_app` 分离）
- 连接池：**默认配置**（未设置 DATABASE_MAX_*；`DEFAULT_MAX_CONNECTIONS=10`、`acquire_timeout=3s`、`connect_timeout=5s`、上限 64）
- Redis：本地 Redis 8.0.2（127.0.0.1:16379），已接入 `REDIS_URL=redis://127.0.0.1:16379/0` 并验证缓存命中（首页 keys=1；读 100 稳态约 186.6 hits/s、miss≈0.05/s；读 300/500 约 408–419 hits/s）
- 压测模型：与 Round 1 同一套脚本（读 1:3:6/50ms、写 300ms、70% 热点 SKU、3s 错峰、预热 30s + 稳态 180s、停止线不变）
- 执行顺序：READ 100 → WRITE 100（对照）→ READ 300 → WRITE 300 → READ 500 → WRITE 500
- 生成时间：2026-12-26 22:45 CST
- **单机沙箱声明**：4 vCPU 配额 / 约 9 GiB；k6、模拟签名侧车、shop-api、PG、Redis 同机；结论仅作容量参考，不代表生产。

## 结论摘要

- **总体判定：全部档位通过停止线与专项核对**。100 并发对照档（READ 100 / WRITE 100）达标；READ 300/500、WRITE 300/500 通过停止线但受单机环境限制（READ 300/500 CPU 配额饱和、吞吐平台约 4.26k QPS；WRITE 300/500 受默认池 10 + PG CPU 排队，WRITE 500 链路 P95 4.09s 接近停止线）；中止档位：无。
- READ 100 对照：100 并发：稳定阶段（180.1s），QPS 1,898.7，P50/P95/P99 1.40/3.29/6.16 ms，错误率 0.00%，判定：通过停止线（Round1：QPS 1,883.8、P95 4.33 ms、错误率 0.00%；QPS 变化 0.8%）
- WRITE 100 对照：100 并发：稳定阶段（180.4s），订单链/s 252.4（成功 252.4），下单 P95 74.3 ms，回调 P95 99.4 ms，链路 P50/P95/P99 89.0/172.0/221.0 ms，错误率 0.00%，判定：通过停止线（Round1：279.1 链/s、链路 P95 101.0 ms、错误率 0.00%；链/s 变化 -9.6%）
- READ 300：300 并发：稳定阶段（180.1s），QPS 4,258.5，P50/P95/P99 17.16/38.19/52.22 ms，错误率 0.00%，判定：通过停止线
- WRITE 300：300 并发：稳定阶段（181.8s），订单链/s 185.7（成功 185.7），下单 P95 854.8 ms，回调 P95 1,005.9 ms，链路 P50/P95/P99 1,143.0/1,881.0/2,118.5 ms，错误率 0.00%，判定：通过停止线
- READ 500：500 并发：稳定阶段（180.1s），QPS 4,257.4，P50/P95/P99 64.33/105.03/130.94 ms，错误率 0.00%，判定：通过停止线
- WRITE 500：500 并发：稳定阶段（182.2s），订单链/s 125.2（成功 125.2），下单 P95 2,007.1 ms，回调 P95 2,284.4 ms，链路 P50/P95/P99 3,650.0/4,091.0/4,279.0 ms，错误率 0.00%，判定：通过停止线
- 专项核对：已支付未扣减 **0**、无主锁定流水 **0**、已支付缺营销入账 **0**、异常单 **0**、pool timed out **0** 次（压测档内 0；分档 read_100 0，read_300 0，read_500 0，write_100 0，write_300 0，write_500 0）。
- 全量 SQL 核对：30/30 通过（违例：无）；功能核对：取消 5/5、退款 2/2。

## 1. 结果总表（Round 2 实测）

| 场景 | 并发 | 测量阶段 | 时长(s) | 样本量 | QPS / 链/s | P50 / P95 / P99 (ms) | 错误率 | 4xx / 5xx / 网络 | 判定 | 停止线命中 |
|---|---|---|---|---|---|---|---|---|---|---|
| READ | 100 | 稳定阶段（180.1s） | 180.1 | 341,858 请求 | 1,898.7 | 1.40 / 3.29 / 6.16 | 0.00% | 0 / 0 / 0 | 通过停止线 | — |
| READ | 300 | 稳定阶段（180.1s） | 180.1 | 766,858 请求 | 4,258.5 | 17.16 / 38.19 / 52.22 | 0.00% | 0 / 0 / 0 | 通过停止线 | — |
| READ | 500 | 稳定阶段（180.1s） | 180.1 | 766,808 请求 | 4,257.4 | 64.33 / 105.03 / 130.94 | 0.00% | 0 / 0 / 0 | 通过停止线 | — |
| WRITE | 100 | 稳定阶段（180.4s） | 180.4 | 45,524 链（成功 45,524） | 252.4 链/s | 89.00 / 172.00 / 221.00 | 0.00% | 0 / 0 / 0 | 通过停止线 | — |
| WRITE | 300 | 稳定阶段（181.8s） | 181.8 | 33,749 链（成功 33,749） | 185.7 链/s | 1,143.00 / 1,881.00 / 2,118.52 | 0.00% | 0 / 0 / 0 | 通过停止线 | — |
| WRITE | 500 | 稳定阶段（182.2s） | 182.2 | 22,808 链（成功 22,808） | 125.2 链/s | 3,650.00 / 4,091.00 / 4,279.00 | 0.00% | 0 / 0 / 0 | 通过停止线 | — |

### 1.1 读场景分端点

| 并发 | 阶段 | 端点 | 请求数 | QPS | P50 / P95 / P99 (ms) | 错误数 |
|---|---|---|---|---|---|---|
| 100 | 稳定阶段（180.1s） | 首页装修 /api/page/home | 34,183 | 189.8 | 0.78 / 1.81 / 3.29 | 0 |
| 100 | 稳定阶段（180.1s） | 分类商品列表 /mp/products | 102,554 | 569.6 | 1.44 / 3.22 / 6.22 | 0 |
| 100 | 稳定阶段（180.1s） | 商品详情 /mp/products/{id} | 205,121 | 1,139.2 | 1.49 / 3.45 / 6.46 | 0 |
| 300 | 稳定阶段（180.1s） | 首页装修 /api/page/home | 76,649 | 425.6 | 1.85 / 15.11 / 29.63 | 0 |
| 300 | 稳定阶段（180.1s） | 分类商品列表 /mp/products | 230,054 | 1,277.5 | 18.81 / 38.98 / 53.41 | 0 |
| 300 | 稳定阶段（180.1s） | 商品详情 /mp/products/{id} | 460,155 | 2,555.3 | 18.29 / 39.31 / 52.77 | 0 |
| 500 | 稳定阶段（180.1s） | 首页装修 /api/page/home | 76,666 | 425.7 | 2.23 / 30.33 / 55.83 | 0 |
| 500 | 稳定阶段（180.1s） | 分类商品列表 /mp/products | 229,958 | 1,276.8 | 66.71 / 108.07 / 132.85 | 0 |
| 500 | 稳定阶段（180.1s） | 商品详情 /mp/products/{id} | 460,184 | 2,555.0 | 65.29 / 106.49 / 131.70 | 0 |

### 1.2 写场景链路步骤

| 并发 | 阶段 | 迭代数 | 成功 | 失败 | 下单 P50/P95/P99 | 回调 P50/P95/P99 | 链路 P50/P95/P99 | 失败分类 |
|---|---|---|---|---|---|---|---|---|
| 100 | 稳定阶段（180.4s） | 45,524 | 45,524 | 0 | 33.1 / 74.3 / 98.1 | 51.8 / 99.4 / 128.6 | 89.0 / 172.0 / 221.0 | 下单 4xx/5xx/网络/体校验=0/0/0/0；签名侧车=0；回调 4xx/5xx/网络/体校验=0/0/0/0；异常标记=0 |
| 300 | 稳定阶段（181.8s） | 33,749 | 33,749 | 0 | 495.0 / 854.8 / 997.8 | 628.6 / 1,005.9 / 1,177.6 | 1,143.0 / 1,881.0 / 2,118.5 | 下单 4xx/5xx/网络/体校验=0/0/0/0；签名侧车=0；回调 4xx/5xx/网络/体校验=0/0/0/0；异常标记=0 |
| 500 | 稳定阶段（182.2s） | 22,808 | 22,808 | 0 | 1,687.1 / 2,007.1 / 2,205.6 | 1,934.5 / 2,284.4 / 2,500.2 | 3,650.0 / 4,091.0 / 4,279.0 | 下单 4xx/5xx/网络/体校验=0/0/0/0；签名侧车=0；回调 4xx/5xx/网络/体校验=0/0/0/0；异常标记=0 |

## 2. 与 Round 1 对照

| 档位 | Round 1（c6e1cfa，池=100，无 Redis） | Round 2（41acea0，池默认 10，Redis 8.0.2） |
|---|---|---|
| READ 100 | QPS 1,883.8，P95 4.33 ms，错误率 0.00%，通过 | QPS 1,898.7，P95 3.29 ms，错误率 0.00%，通过 |
| READ 300 | QPS 228.9，P95 10,005.26 ms，错误率 5.15%，中止(预热) | QPS 4,258.5，P95 38.19 ms，错误率 0.00%，通过 |
| READ 500 | QPS 305.6，P95 10,013.69 ms，错误率 9.46%，中止(预热) | QPS 4,257.4，P95 105.03 ms，错误率 0.00%，通过 |
| WRITE 100 | 279.1 链/s，链路 P95 101.0 ms，错误率 0.00%，通过 | 252.4 链/s，链路 P95 172.0 ms，错误率 0.00%，通过 |
| WRITE 300 | 123.3 链/s，链路 P95 10,215.4 ms，错误率 6.34%，中止(预热) | 185.7 链/s，链路 P95 1,881.0 ms，错误率 0.00%，通过 |
| WRITE 500 | 32.2 链/s，链路 P95 12,405.6 ms，错误率 97.44%，中止(预热) | 125.2 链/s，链路 P95 4,091.0 ms，错误率 0.00%，通过 |

## 3. 专项核对清单

| 核对项 | 结果 | 说明 |
|---|---|---|
| 已支付未扣减 | 0 | 已支付订单缺 deduct 流水 |
| 无主锁定流水 | 0 | 无对应订单的 order 类流水 |
| 已支付缺营销入账 | 0 | 已支付订单缺 growth_ledger |
| 异常单 | 0 | `[]` |
| pool timed out 次数 | 0 | 应用日志全量；压测档内 0（read_100 0，read_300 0，read_500 0，write_100 0，write_300 0，write_500 0） |
| 副作用任务 | pending 0 / 缺任务 0 | `[["commission_snapshot", "completed", 122564, 123480, 0], ["marketing_paid", "completed", 122564, 122984, 0]]` |
| 取消 / 退款释放 | 5/5、2/2 | 真实接口功能核对 |

副作用任务共 245,128 条（2 类 × 122,564 已支付订单）全部 `completed`、无 `last_error`；其中 1,336 条 `attempts=2`（首轮失败后由补偿 worker 重试成功），其余 243,792 条 `attempts=1`，验证了持久任务 + 补偿机制在本轮实际生效。

## 4. 压测器自身 CPU 占用与同机争抢（实测/推断）

| 档位 | app CPU avg/max(%) | PG CPU avg/max(%) | Redis CPU avg(%) | k6 CPU avg/max(%) | 侧车 CPU avg/max(%) | SUT 合计 avg | 压测器合计 avg | 总计 avg | k6 RSS max(MB) | 压测器占比 |
|---|---|---|---|---|---|---|---|---|---|---|
| READ 100 | 64.3 / 69.5 | 55.3 / 59.0 | 1.8 | 80.3 / 93.0 | 0.0 / 0.0 | 121.4 | 80.3 | 201.7 | 686.1 | 39.82% |
| READ 300 | 128.9 / 150.5 | 107.0 / 120.4 | 3.3 | 150.2 / 166.5 | 0.0 / 0.0 | 239.2 | 150.2 | 389.4 | 2,024.2 | 38.56% |
| READ 500 | 126.8 / 149.4 | 106.3 / 123.5 | 3.2 | 153.9 / 382.0 | 0.0 / 0.0 | 236.3 | 153.9 | 390.2 | 3,390.5 | 39.45% |
| WRITE 100 | 77.7 / 94.0 | 224.6 / 291.3 | 0.2 | 27.8 / 41.0 | 22.7 / 30.5 | 302.5 | 50.4 | 353.0 | 618.7 | 14.29% |
| WRITE 300 | 55.8 / 73.0 | 254.5 / 313.0 | 0.2 | 17.5 / 123.0 | 14.4 / 23.0 | 310.4 | 32.0 | 342.4 | 1,525.8 | 9.34% |
| WRITE 500 | 39.4 / 57.5 | 227.8 / 255.0 | 0.2 | 12.8 / 105.0 | 10.2 / 17.5 | 267.4 | 23.0 | 290.4 | 2,704.9 | 7.92% |

**实测：** 读场景 k6 平均 CPU 80.3%（100）→ 150.2%（300）→ 153.9%（500），峰值 382%（≈3.8 核），k6 RSS 最高 3.39 GB；读 300/500 的 app+PG+Redis+k6 合计约 3.89–3.90 核，已贴近 4 核配额上限，导致读 300→500 吞吐停在约 4.26k QPS、P95 从 38 ms 升至 105 ms。写场景 k6 平均 12.8–27.8%、侧车 10.2–22.7%，PG CPU 平均 224.6–254.5%。Redis 自身 CPU 仅 1.8–3.3% 单核。

**推断：** 同机 4 核配额被 SUT（app/PG/Redis）与压测器（k6+签名侧车）共享；读 300/500 容量受限主要是 CPU 配额与同机 k6 争抢；写 300/500 吞吐下降与延迟升高主要受默认连接池 10 与 PostgreSQL CPU 排队影响（写 500 链路 P95 4.09s 已接近停止线）。因此单机数值只作容量参考，生产容量需把压测器/侧车迁出并按生产规格复测。

## 5. 档位达标判定

| 档位 | 判定 | 实测证据 |
|---|---|---|
| READ 100 | 达标 | QPS 1,898.7、P95 3.29 ms、错误率 0.00% |
| WRITE 100 | 达标 | 252.4 链/s、下单 P95 74.3 ms、回调 P95 99.4 ms、链路 P95 172.0 ms、错误率 0.00% |
| READ 300 | 通过停止线（受环境限制：4 核 CPU 配额饱和 + 同机 k6 争抢，吞吐平台约 4.26k QPS） | QPS 4,258.5、P95 38.19 ms、错误率 0.00%；停止线：无 |
| WRITE 300 | 通过停止线（受环境限制：默认池 10 + PG CPU 排队，吞吐下降/延迟升高） | 185.7 链/s、下单 P95 854.8 ms、回调 P95 1,005.9 ms、链路 P95 1,881.0 ms、错误率 0.00%；停止线：无 |
| READ 500 | 通过停止线（受环境限制：4 核 CPU 配额饱和 + 同机 k6 争抢，吞吐平台约 4.26k QPS） | QPS 4,257.4、P95 105.03 ms、错误率 0.00%；停止线：无 |
| WRITE 500 | 通过停止线（受环境限制：默认池 10 + PG CPU 排队；链路 P95 4.09s，接近 5s 停止线） | 125.2 链/s、下单 P95 2,007.1 ms、回调 P95 2,284.4 ms、链路 P95 4,091.0 ms、错误率 0.00%；停止线：无 |

## 6. 全量一致性核对（reconcile.py）

- SQL 核对：30/30 通过；违例：无
- 功能核对：取消 5/5、退款 2/2

| 核对项 | 值 | 结果 |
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
| paid_orders_missing_deduct | 0 | PASS |
| paid_orders_missing_marketing_side_effect | 0 | PASS |
| paid_orders_with_unlock | 0 | PASS |
| pending_orders_lock_deduct_anomaly | 0 | PASS |
| cancelled_orders_release_anomaly | 0 | PASS |
| order_ledger_docs_without_order | 0 | PASS |
| deduct_ledger_without_success_payment | 0 | PASS |
| paid_qty_vs_deduct_qty_mismatch_per_sku | 0 | PASS |
| refunded_amount_vs_success_refund_sum_mismatch | 0 | PASS |
| refunded_orders_not_fully_refunded | 0 | PASS |
| refund_without_order_or_after_sale_bad | 0 | PASS |
| inventory_release_failed_anomalies | 0 | PASS |
| open_anomalies_total | 0 | PASS |
| side_effect_task_pending | 0 | PASS |
| paid_orders_missing_side_effect_tasks | 0 | PASS |

### 数据事实

| 指标 | 值 |
|---|---|
| 订单按状态 | <code>[[&quot;cancelled&quot;, 5], [&quot;paid&quot;, 122562], [&quot;refunded&quot;, 2]]</code> |
| 支付记录按状态 | <code>[[&quot;success&quot;, 122564]]</code> |
| 库存流水按 biz_type（笔数 / 数量合计） | <code>[[&quot;deduct&quot;, 122564, -122564], [&quot;in&quot;, 2000, 198002000], [&quot;initial&quot;, 2000, 1998000], [&quot;lock&quot;, 122569, 122569], [&quot;unlock&quot;, 5, -5]]</code> |
| 订单类库存流水（笔数 / 数量合计） | <code>[[&quot;deduct&quot;, 122564, -122564], [&quot;lock&quot;, 122569, 122569], [&quot;unlock&quot;, 5, -5]]</code> |
| 退款按状态（笔数 / 金额分） | <code>[[&quot;success&quot;, 2, 28730]]</code> |
| 售后按状态（笔数 / 金额分） | <code>[[&quot;completed&quot;, 2, 28730]]</code> |
| 订单异常按类型 | <code>[]</code> |
| 库存余额合计（行数 / on_hand / locked / min-on_hand / max-on_hand / min-locked / max-locked） | <code>[[2000, 199877436, 0, 98852, 99992, 0, 0]]</code> |
| 待支付订单数 / 锁定件数 | <code>[[0, 0]]</code> |
| 已支付未扣减订单数 / 锁定件数 | <code>[[0, 0]]</code> |
| 无主锁定流水笔数 / 锁定件数 | <code>[[0, 0]]</code> |
| pre_abort_window_paid_missing_deduct | <code>[[0]]</code> |
| pre_abort_window_paid_missing_growth | <code>[[0]]</code> |
| pre_abort_window_orphan_locks | <code>[[0]]</code> |
| 已扣减总件数 | <code>[[122564]]</code> |
| 已支付订单总件数 | <code>[[122564]]</code> |
| C 端用户数 | <code>[[1000]]</code> |
| 在售商品数 | <code>[[500]]</code> |
| 副作用任务按类型/状态（数量 / 累计attempts / 有last_error数） | <code>[[&quot;commission_snapshot&quot;, &quot;completed&quot;, 122564, 123480, 0], [&quot;marketing_paid&quot;, &quot;completed&quot;, 122564, 122984, 0]]</code> |
| 副作用任务 attempts 分布 | <code>[[1, 243792], [2, 1336]]</code> |
| 订单异常按类型/状态 | <code>[]</code> |
| marketing_order 行数 | <code>[[122564]]</code> |
| growth_ledger 行数 | <code>[[122566]]</code> |

## 7. 建议与局限

- **达标档位：** READ 100、WRITE 100（对照档，稳定 3 分钟、零错误、通过停止线）。
- **通过停止线但仍受单机环境限制：** READ 300/500（4 核 CPU 配额饱和 + 同机 k6 争抢，吞吐平台约 4.26k QPS）；WRITE 300/500（默认池 10 + PG CPU 排队，吞吐降至 185.7 / 125.2 链/s，链路 P95 1.88s / 4.09s，写 500 已接近 5s 停止线）。
- **专项核对：** 已支付未扣减 / 无主锁定流水 / 已支付缺营销入账 / 异常单 / pool timed out 全部为 0；SQL 30/30 通过；副作用任务 0 pending、0 缺任务。
- 下一步：在独立负载机（迁出 k6 与签名侧车）、按生产规格连接池（当前默认 10、硬上限 64）与 PG 参数复测 300/500，补充长稳与混合读写后再评估生产容量。
- 单机沙箱（4 vCPU 配额、9 GiB）、压测器与 SUT 同机、PG 本地默认参数、mock 登录/支付/佣金、OSS 不参与读路径；结论仅作容量参考。
- 边界：仅本机 127.0.0.1 隔离环境；未改产品代码/迁移/文档，未提交/推送/发布，未开通付费资源。

## 8. 交付物

`report.html`、`report.md`、`charts/*.png`、`raw/read_100`、`raw/write_100`、`raw/read_300`、`raw/write_300`、`raw/read_500`、`raw/write_500`、`raw/reconciliation.json`、`raw/functional_checks.json`、`raw/baseline.json`、`raw/seed_meta.json`、`raw/report_data.json`、`raw/evidence/`、`scripts/`。
