<script setup lang="ts">
import { onMounted, ref } from 'vue';
import Icon from '../components/Icon.vue';
import { api } from '../api/endpoints';
import { navigate } from '../router';
import { session } from '../stores/session';
import { showToast } from '../stores/toast';

const staleDraftId = ref<number | null>(null);
const submittedInId = ref<number | null>(null);

onMounted(async () => {
  try {
    const [drafts, submitted] = await Promise.all([
      api.stocktakeList({ status: 'draft', page: 1, page_size: 50 }),
      api.stockInList({ status: 'submitted', page: 1, page_size: 1 }),
    ]);
    staleDraftId.value = drafts.items.find((d) => d.snapshot_stale)?.id ?? null;
    submittedInId.value = submitted.items[0]?.id ?? null;
  } catch {
    // 卡片按钮会引导至对应真实页面
  }
});

function openForbidPage(): void {
  navigate('/admin/403', {
    perm: 'inventory:out',
    code: 'FORBIDDEN',
    message: '缺少权限码 inventory:out，服务端返回 403 FORBIDDEN，不读取或写入库存数据。',
    from: '/admin/inventory/out/new',
  });
}

function verifyReadonlyRedirect(): void {
  if (!session.canInventoryOut) {
    navigate('/admin/inventory/out/new');
    return;
  }
  showToast('当前账号具备 inventory:out 权限；请使用「切换账号登录」换只读账号实测拦截', 4200);
}
</script>

<template>
  <section class="page" data-testid="inventory-states-page">
    <div class="page-head">
      <div>
        <h2 class="page-title">异常与边界态</h2>
        <p class="page-sub">库存模块各页面已内建加载骨架、空态清除筛选、失败重试与字段级报错；下方入口可直接进入真实接口驱动的异常流程。</p>
      </div>
    </div>

    <div class="state-wall">
      <div class="state-card">
        <div class="state-kicker">LOADING / EMPTY</div>
        <div class="state-title">加载骨架与筛选空态</div>
        <div class="state-desc">列表加载时展示 7 行骨架，提交按钮 loading 并禁止重复点击；筛选无结果时展示空态与「清除筛选」。</div>
        <div class="state-action">
          <button class="btn btn-secondary btn-sm" @click="navigate('/admin/inventory/ledger', { doc_no: '__NO_MATCH_DOC_000__' })">触发真实空态</button>
          <button class="btn btn-secondary btn-sm" @click="navigate('/admin/inventory')">进入台账刷新</button>
        </div>
      </div>

      <div class="state-card">
        <div class="state-kicker">ERROR / RETRY</div>
        <div class="state-title">加载失败与提交失败</div>
        <div class="state-desc">网络或服务异常时展示「加载失败，点击重试」并保留筛选；单据提交失败保留明细、数量与备注，不整页清空。</div>
        <div class="state-action"><button class="btn btn-secondary btn-sm" @click="navigate('/admin/inventory/in/new')">进入入库新建</button></div>
      </div>

      <div class="state-card">
        <div class="state-kicker">409 INSUFFICIENT_STOCK</div>
        <div class="state-title">出库超可用拦截</div>
        <div class="state-desc">申请数量大于可用时顶部红条提示、数量框标红、提交按钮禁用；点击「查看拦截说明」查看可用 / 申请与超出量。服务端 409 亦自动弹出。</div>
        <div class="state-action"><button class="btn btn-primary btn-sm" @click="navigate('/admin/inventory/out/new')">进入出库单验证</button></div>
      </div>

      <div class="state-card">
        <div class="state-kicker">409 SNAPSHOT_STALE</div>
        <div class="state-title">盘点快照差异</div>
        <div class="state-desc">盘点期间发生出入库时顶部琥珀横幅提示；提交进入「按当前重算」弹层，也可先点「重算差异」刷新快照后再二次确认。</div>
        <div class="state-action">
          <button v-if="staleDraftId" class="btn btn-primary btn-sm" @click="navigate(`/admin/inventory/stocktake/${staleDraftId}`)">打开真实快照差异草稿</button>
          <button v-else class="btn btn-secondary btn-sm" @click="navigate('/admin/inventory/stocktake')">进入盘点单列表</button>
        </div>
      </div>

      <div class="state-card">
        <div class="state-kicker">IDEMPOTENT SUBMIT</div>
        <div class="state-title">重复提交只生效一次</div>
        <div class="state-desc">已提交单据重复提交返回原单据与原流水，不重复入库或扣减。已提交详情页提供「再次提交（幂等验证）」按钮并弹出结果说明。</div>
        <div class="state-action">
          <button v-if="submittedInId" class="btn btn-primary btn-sm" @click="navigate('/admin/inventory/in/new', { id: submittedInId, mode: 'view' })">打开已提交入库单</button>
          <button v-else class="btn btn-secondary btn-sm" @click="navigate('/admin/inventory/in')">进入入库单列表</button>
        </div>
      </div>

      <div class="state-card">
        <div class="state-kicker">403 FORBIDDEN</div>
        <div class="state-title">权限点区分与 403 页</div>
        <div class="state-desc">读接口要求 inventory:read；入库、出库、盘点写操作分别要求 inventory:in / out / stocktake。缺权限时跳转 403 页并显示缺失权限码。</div>
        <div class="state-action">
          <button class="btn btn-primary btn-sm" @click="openForbidPage">查看库存 403 页</button>
          <button class="btn btn-secondary btn-sm" @click="verifyReadonlyRedirect">验证出库权限拦截</button>
        </div>
      </div>

      <div class="state-card">
        <div class="state-kicker">409 STOCKTAKE_DRAFT_EXISTS</div>
        <div class="state-title">盘点草稿范围冲突</div>
        <div class="state-desc">同一 SKU 同时只允许一张草稿盘点单；全盘、分类与指定 SKU 冲突时弹层保留已选范围并提示先处理已有草稿。</div>
        <div class="state-action"><button class="btn btn-secondary btn-sm" @click="navigate('/admin/inventory/stocktake', { new: '1' })">打开新建盘点弹层</button></div>
      </div>

      <div class="state-card">
        <div class="state-kicker">VALIDATION / 30 DAYS</div>
        <div class="state-title">字段校验与草稿保留</div>
        <div class="state-desc">入出库数量须为 1–99,999 正整数；实盘数须为 ≥ 0 整数；非 0 盘点差异需备注。草稿保留 30 天，超期由后端返回 404 DOC_EXPIRED。</div>
        <div class="state-action"><button class="btn btn-secondary btn-sm" @click="navigate('/admin/inventory/out/new')">测试数量校验</button></div>
      </div>

      <div class="state-card">
        <div class="state-kicker">RETENTION 2 YEARS</div>
        <div class="state-title">流水与单据保留 2 年</div>
        <div class="state-desc">流水只追加不可改删；时间筛选早于 730 天保留期时，服务端返回「仅保留近 2 年」提示且仅返回保留期内数据。</div>
        <div class="state-action"><button class="btn btn-secondary btn-sm" @click="navigate('/admin/inventory/ledger')">进入库存流水</button></div>
      </div>
    </div>

    <div class="card" style="margin-top:16px">
      <div class="card-body" style="display:flex;align-items:center;gap:12px">
        <Icon name="shield" :size="18" />
        <div style="font-size:12px;color:var(--text-2)">说明：本页只提供真实功能入口与规则说明，不伪造库存余额、单据号或服务端响应；所有业务结果以服务端返回为准。</div>
      </div>
    </div>
  </section>
</template>
