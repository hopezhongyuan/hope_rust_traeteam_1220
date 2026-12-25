<script setup lang="ts">
import { ref } from 'vue';
import DecoSectionNav from '../components/decoration/DecoSectionNav.vue';
import { decorationApi } from '../api/decoration';
import { navigate } from '../router';
import { session } from '../stores/session';
import { describeDecorationError } from '../utils/decoration';

const probeRunning = ref('');
const probeResult = ref('');

async function runProbe(kind: 'color' | 'terms' | 'home' | 'version' | 'draft404'): Promise<void> {
  probeRunning.value = kind;
  probeResult.value = `正在请求真实接口（${kind}）…`;
  try {
    if (kind === 'color') {
      await decorationApi.saveTheme('#GGGGGG');
      probeResult.value = '未按预期拒绝：主题保存竟然成功，请立即检查服务端校验';
      return;
    }
    if (kind === 'terms') {
      await decorationApi.publishTerms({ doc_type: 'agreement', content: '   <scr' + 'ipt>alert(1)</scr' + 'ipt>   ' });
      probeResult.value = '未按预期拒绝：空条款竟然发布成功，请立即检查服务端 TERMS_EMPTY 校验';
      return;
    }
    const list = await decorationApi.listPages({ page_size: 50 });
    if (kind === 'home') {
      const home = list.items.find((p) => p.is_home);
      if (!home) { probeResult.value = '未找到内置首页种子'; return; }
      await decorationApi.offlinePage(home.id);
      probeResult.value = '未按预期拒绝：首页被下线，请检查 HOME_PAGE_PROTECTED';
      return;
    }
    if (kind === 'version') {
      const home = list.items.find((p) => p.is_home);
      if (!home) { probeResult.value = '未找到内置首页'; return; }
      await decorationApi.rollbackPage(home.id, { version_no: 999999 });
      probeResult.value = '未按预期拒绝：回滚到不存在版本竟然成功';
      return;
    }
    if (kind === 'draft404') {
      const draft = list.items.find((p) => p.status === 'draft' || p.status === 'offline');
      if (!draft) {
        probeResult.value = '当前列表没有草稿或已下线页面；可在「微页面」新建草稿后再探测 404 PAGE_NOT_PUBLISHED。';
        return;
      }
      const mp = await decorationApi.getOnlinePage(draft.id);
      probeResult.value = `异常：未发布页面 #${draft.id} 在小程序接口返回了内容（v${mp.version_no}）`;
      return;
    }
  } catch (err) {
    const status = (err as { status?: number }).status ?? 0;
    const code = (err as { code?: string }).code ?? 'UNKNOWN_ERROR';
    probeResult.value = `真实接口返回：HTTP ${status} · ${code} — ${describeDecorationError(err).message}${kind === 'home' ? '（内置首页保持在线，未受影响）' : ''}`;
    probeRunning.value = '';
    return;
  }
  probeRunning.value = '';
}

const guides = [
  { badge: 'DEC-E-01 / 02', title: '草稿与已下线页面小程序 404', desc: '未发布（draft）或已下线（offline）页面访问 /api/page/{id} 返回 404 PAGE_NOT_PUBLISHED，小程序只展示不可见提示、不渲染任何草稿区块。', actionLabel: '去微页面列表验证', path: '/admin/decoration', query: { status: 'draft' } },
  { badge: 'DEC-E-03 / 04', title: '回滚目标不存在或已是当前版本', desc: '回滚已超 5 个保留期的版本返回 404 VERSION_NOT_FOUND；回滚当前线上版本返回 400 VERSION_IS_CURRENT，均不生成新版本、线上不变。', actionLabel: '打开首页版本历史', path: '/admin/decoration', query: {} },
  { badge: 'DEC-E-05 / 06 / 07', title: '导航数量越界与缺图标', desc: 'tab 少于 2 个或多于 5 个保存返回 400 NAV_COUNT_INVALID；缺图标发布返回 400 ICON_REQUIRED，线上 published_items 保持旧值。', actionLabel: '去底部导航验证', path: '/admin/decoration/nav', query: {} },
  { badge: 'DEC-E-08', title: '无效 hex 保留原主色', desc: '输入 #GGGGGG 保存主题返回 400 COLOR_INVALID；前端预览回退展示已生效主色，服务端保存值不变。', actionLabel: '去主题设置验证', path: '/admin/decoration/theme', query: {} },
  { badge: 'DEC-E-09 / N-17', title: '未勾选条款 403 与分别同意', desc: '小程序未勾选协议或隐私调用登录返回 403 TERMS_NOT_ACCEPTED，不建立会话；只同意协议未同意隐私仍被门禁拦截。', actionLabel: '去条款管理', path: '/admin/decoration/terms', query: {} },
  { badge: 'DEC-E-10', title: '空条款发布返回 TERMS_EMPTY', desc: '富文本为空或仅含被清洗脚本时发布返回 400 TERMS_EMPTY，不生成新版本号，当前版本不变。', actionLabel: '去条款管理', path: '/admin/decoration/terms', query: {} },
  { badge: 'DEC-E-11', title: '无 decoration:publish 返回 403', desc: '只读 / 编辑角色无发布与回滚权限：页面发布按钮禁用；直接调用接口返回 403 FORBIDDEN 并写失败操作日志，页面仍为草稿。', actionLabel: '去微页面列表', path: '/admin/decoration', query: {} },
  { badge: 'DEC-E-12', title: '无 shop:manage 修改店铺返回 403', desc: '无 shop:manage 账号保存店铺信息或发布条款按钮禁用；直接调用接口返回 403 FORBIDDEN，店铺信息与条款均不变。', actionLabel: '去店铺信息页', path: '/admin/decoration/shop', query: {} },
  { badge: 'DEC-E-13 / N-11', title: '单页 20 区块上限与删除确认', desc: '第 21 个区块保存返回 400 BLOCK_LIMIT；编辑器删除区块弹 M8 二次确认，仅影响当前草稿且其余区块序号连续前移。', actionLabel: '新建草稿体验编辑器', path: '/admin/decoration', query: { openCreate: '1' } },
  { badge: 'DEC-E-14 / E-15', title: '下架商品与停用券渲染降级', desc: '商品区块含已下架商品时小程序自动跳过；优惠券引用全部停用（或 10 未联通）时整块隐藏，其余区块正常渲染。', actionLabel: '去微页面列表', path: '/admin/decoration', query: {} },
  { badge: 'DEC-E-16 / N-14', title: '发布并发 409 与幂等键', desc: '并发或 base_version 不一致返回 409 PUBLISH_CONFLICT，弹层提示同步最新线上状态后重试；相同 idempotency_key 重复提交返回同一版本。', actionLabel: '去微页面列表', path: '/admin/decoration', query: {} },
  { badge: 'DEC-E-17', title: '富文本脚本与事件清洗', desc: '粘贴含 script 标签、onload、javascript: 的富文本，客户端预览与服务端入库双层白名单过滤，渲染不执行脚本。', actionLabel: '去首页编辑器', path: '/admin/decoration/edit', query: { id: 1 } },
  { badge: 'DEC-E-18 / N-13', title: '同意上报幂等与来源审计', desc: '连续点击同意仅写 1 条（UNIQUE(user_id, version_id)）；首次登录同意 source=login，版本更新同意 source=version_update。', actionLabel: '查看同意记录', path: '/admin/decoration/consents', query: {} },
  { badge: 'DEC-E-19 / E-20', title: '20 页上限与首页保护', desc: '页面总数达 20 新建返回 400 PAGE_LIMIT；首页列表「内置」标记，删除/下线按钮禁用，接口调用返回 400 HOME_PAGE_PROTECTED。', actionLabel: '去页面列表查看首页', path: '/admin/decoration', query: {} },
  { badge: 'DEC-E-21 / N-15', title: '自动保存断网保留本地草稿', desc: '网络中断时顶部提示「草稿未保存」并写入本地缓存；恢复网络后点击「重试保存」落库，或刷新重进自动恢复本地未同步修改。', actionLabel: '去首页编辑器', path: '/admin/decoration/edit', query: { id: 1 } },
];
</script>

<template>
  <section class="page" data-testid="states-page">
    <DecoSectionNav />
    <div class="page-head">
      <div>
        <h2 class="page-title">异常与边界态</h2>
        <p class="page-sub">06 装修模块异常码、幂等、并发与权限口径速查与真实接口非破坏探测（对应需求 v0.3 §8.2 与 TECH §15.3–15.4）。</p>
      </div>
      <div class="page-actions"><span class="chip chip-blue">当前角色：{{ session.role.roleLabel }}</span></div>
    </div>

    <div class="card" style="margin-bottom:16px">
      <div class="card-head"><div class="card-title">真实接口非破坏探测 <span class="card-sub">以下请求均被服务端拒绝、不会修改线上配置；结果实时展示</span></div></div>
      <div class="card-body">
        <div style="display:flex;flex-wrap:wrap;gap:8px">
          <button type="button" class="btn btn-secondary btn-sm" data-testid="probe-color-invalid" @click="runProbe('color')">主题 #GGGGGG（COLOR_INVALID）</button>
          <button type="button" class="btn btn-secondary btn-sm" data-testid="probe-terms-empty" @click="runProbe('terms')">空条款发布（TERMS_EMPTY）</button>
          <button type="button" class="btn btn-secondary btn-sm" data-testid="probe-home-protected" @click="runProbe('home')">首页下线（HOME_PAGE_PROTECTED）</button>
          <button type="button" class="btn btn-secondary btn-sm" data-testid="probe-version-not-found" @click="runProbe('version')">回滚 v999999（VERSION_NOT_FOUND）</button>
          <button type="button" class="btn btn-secondary btn-sm" data-testid="probe-draft-404" @click="runProbe('draft404')">探测未发布页线上读取</button>
        </div>
        <div v-if="probeResult" class="dec-alert dec-alert-info" style="margin-top:12px;margin-bottom:0" data-testid="probe-result">{{ probeResult }}</div>
      </div>
    </div>

    <div class="dec-states-grid">
      <div v-for="g in guides" :key="g.badge" class="dec-state-card" :data-badge="g.badge" data-testid="states-guide-card">
        <div><span class="chip chip-amber">{{ g.badge }}</span></div>
        <div class="dec-state-title">{{ g.title }}</div>
        <div class="dec-state-desc">{{ g.desc }}</div>
        <div><button type="button" class="btn-link" @click="navigate(g.path, g.query)">{{ g.actionLabel }} ›</button></div>
      </div>
    </div>
  </section>
</template>
