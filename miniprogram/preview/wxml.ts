export interface WNode {
  tag: string;
  attrs: Record<string, string>;
  children: WNode[];
  text?: string;
}

interface OpenTag {
  tag: string;
  attrs: Record<string, string>;
  selfClose: boolean;
}

function parseOpenTag(raw: string): OpenTag {
  const m = /^<\s*([a-zA-Z0-9-]+)([\s\S]*?)\/?\s*>$/.exec(raw.trim());
  if (!m) throw new Error(`Invalid tag: ${raw}`);
  const tag = m[1];
  const rest = m[2] || '';
  const selfClose = /\/\s*>$/.test(raw);
  const attrs: Record<string, string> = {};
  const attrRe = /([:@a-zA-Z0-9_-]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>/]+)))?/g;
  let am: RegExpExecArray | null;
  while ((am = attrRe.exec(rest))) {
    const key = am[1];
    if (!key || key === '/') continue;
    attrs[key] = am[2] ?? am[3] ?? am[4] ?? key;
  }
  return { tag, attrs, selfClose };
}

export function parseWxml(xml: string): WNode[] {
  const root: WNode = { tag: '#root', attrs: {}, children: [] };
  const stack: WNode[] = [root];
  const tokenRe = /<!--[\s\S]*?-->|<\/[a-zA-Z0-9-]+\s*>|<[a-zA-Z0-9-]+(?:"[^"]*"|'[^']*'|[^>"'])*>|[^<]+/g;
  let match: RegExpExecArray | null;
  while ((match = tokenRe.exec(xml))) {
    const token = match[0];
    if (token.startsWith('<!--')) continue;
    if (token.startsWith('</')) {
      stack.pop();
      continue;
    }
    if (token.startsWith('<')) {
      const parsed = parseOpenTag(token);
      const node: WNode = { tag: parsed.tag, attrs: parsed.attrs, children: [] };
      stack[stack.length - 1].children.push(node);
      if (!parsed.selfClose) stack.push(node);
    } else if (token.trim()) {
      stack[stack.length - 1].children.push({ tag: '#text', attrs: {}, children: [], text: token });
    }
  }
  return root.children;
}

type Scope = Record<string, unknown>;

function evalExpr(expr: string, scope: Scope): unknown {
  const fn = new Function('__scope', `with (__scope) { return (${expr}); }`) as (s: Scope) => unknown;
  return fn(scope);
}

export function evalTemplate(template: string, scope: Scope): unknown {
  // 仅当整段文本是单个插值时才按单表达式求值；多插值文本（如 "{{a}} · {{b}}"）走全局 replace，
  // 避免正则在两个插值之间跨段匹配导致 SyntaxError。
  const single = /^\s*\{\{([^{}]+)\}\}\s*$/.exec(template);
  if (single) return evalExpr(single[1], scope);
  return template.replace(/\{\{([\s\S]+?)\}\}/g, (_all, expr: string) => {
    const v = evalExpr(expr, scope);
    return v === null || v === undefined ? '' : String(v);
  });
}

function toCamel(s: string): string {
  return s.replace(/-([a-z])/g, (_, c: string) => c.toUpperCase());
}

function sanitizeHtml(html: string): string {
  return html
    .replace(/<\s*script[\s\S]*?<\s*\/\s*script\s*>/gi, '')
    .replace(/\son[a-z]+\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)/gi, '')
    .replace(/javascript\s*:/gi, '');
}

export interface PreviewPlatformHooks {
  getPhoneAuthResult?: () => { code?: string; errMsg: string };
  pickAvatar?: (done: (detail: { avatarUrl?: string; errMsg: string; fileName?: string; fileType?: string }) => void) => void;
}

export interface RenderContext {
  page: Record<string, any>;
  onRerender: () => void;
  platform?: PreviewPlatformHooks;
}

function triggerHandler(page: Record<string, any>, handler: string, event: Record<string, unknown>) {
  const fn = page[handler];
  if (typeof fn === 'function') fn.call(page, event);
}

export function renderWxmlToFragment(
  nodes: WNode[],
  scope: Scope,
  ctx: RenderContext,
  pathPrefix: string,
): DocumentFragment {
  const frag = document.createDocumentFragment();

  let i = 0;
  while (i < nodes.length) {
    const node = nodes[i];
    if (node.attrs['wx:if'] !== undefined) {
      const chain: WNode[] = [node];
      let j = i + 1;
      while (j < nodes.length && (nodes[j].attrs['wx:elif'] !== undefined || nodes[j].attrs['wx:else'] !== undefined)) {
        chain.push(nodes[j]);
        j++;
      }
      let chosen: WNode | null = null;
      for (const c of chain) {
        if (c.attrs['wx:else'] !== undefined) {
          chosen = c;
          break;
        }
        const expr = (c.attrs['wx:if'] ?? c.attrs['wx:elif']) as string;
        if (evalTemplate(expr, scope)) {
          chosen = c;
          break;
        }
      }
      if (chosen) {
        const idxInOriginal = chain.indexOf(chosen);
        renderNode(chosen, scope, ctx, `${pathPrefix}-${i}-${idxInOriginal}`, frag);
      }
      i = j;
      continue;
    }
    if (node.attrs['wx:elif'] !== undefined || node.attrs['wx:else'] !== undefined) {
      i++;
      continue;
    }
    renderNode(node, scope, ctx, `${pathPrefix}-${i}`, frag);
    i++;
  }
  return frag;
}

function renderNode(node: WNode, scope: Scope, ctx: RenderContext, pathId: string, parent: Node): void {
  if (node.tag === '#text') {
    const text = String(evalTemplate(node.text || '', scope));
    parent.appendChild(document.createTextNode(text));
    return;
  }

  if (node.attrs['wx:for'] !== undefined) {
    const list = (evalTemplate(node.attrs['wx:for'], scope) as unknown[]) || [];
    const itemVar = node.attrs['wx:for-item'] || 'item';
    const indexVar = node.attrs['wx:for-index'] || 'index';
    list.forEach((item, index) => {
      const childScope: Scope = Object.create(scope);
      childScope[itemVar] = item;
      childScope[indexVar] = index;
      const frag = document.createDocumentFragment();
      renderElementBody(node, childScope, ctx, `${pathId}-${index}`, frag);
      parent.appendChild(frag);
    });
    return;
  }

  renderElementBody(node, scope, ctx, pathId, parent);
}

function renderElementBody(node: WNode, scope: Scope, ctx: RenderContext, pathId: string, parent: Node): void {
  if (node.tag === 'block') {
    const frag = renderWxmlToFragment(node.children, scope, ctx, pathId);
    parent.appendChild(frag);
    return;
  }

  const tagMap: Record<string, string> = {
    view: 'div',
    text: 'span',
    image: 'img',
    'scroll-view': 'div',
    swiper: 'div',
    'swiper-item': 'div',
    'rich-text': 'div',
    button: 'button',
    input: 'input',
    textarea: 'textarea',
  };
  const htmlTag = tagMap[node.tag] || 'div';
  const el = document.createElement(htmlTag);
  el.setAttribute('data-wxml-tag', node.tag);
  el.setAttribute('data-wx-key', pathId);

  const dataset: Record<string, unknown> = {};
  let mode = '';

  for (const [rawKey, rawVal] of Object.entries(node.attrs)) {
    if (rawKey.startsWith('wx:') || rawKey.startsWith('bind') || rawKey.startsWith('catch')) continue;
    const val = evalTemplate(rawVal, scope);
    if (rawKey.startsWith('data-')) {
      dataset[toCamel(rawKey.slice(5))] = val;
      el.setAttribute(rawKey, val === undefined || val === null ? '' : String(val));
      continue;
    }
    if (rawKey === 'mode') {
      mode = String(val);
      continue;
    }
    if (rawKey === 'placeholder-class' || rawKey === 'confirm-type' || rawKey === 'indicator-dots' || rawKey === 'autoplay' || rawKey === 'lower-threshold') {
      continue;
    }
    if (rawKey === 'disabled') {
      (el as HTMLButtonElement).disabled = Boolean(val);
      continue;
    }
    if (rawKey === 'type' && val === 'nickname') {
      el.setAttribute('type', 'text');
      continue;
    }
    if (rawKey === 'value' && (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement)) {
      el.value = val === undefined || val === null ? '' : String(val);
      continue;
    }
    if (rawKey === 'scroll-y' || rawKey === 'scroll-x' || rawKey === 'scroll-into-view') continue;
    if (val !== false && val !== undefined && val !== null) {
      el.setAttribute(rawKey, String(val));
    }
  }

  if (node.tag === 'image') {
    (el as HTMLImageElement).alt = '';
    el.style.objectFit = mode === 'aspectFit' ? 'contain' : 'cover';
    el.style.display = 'block';
  }
  if (node.tag === 'scroll-view') {
    if ('scroll-y' in node.attrs) {
      el.style.overflowY = 'auto';
      el.style.overflowX = 'hidden';
      el.style.height = el.style.height || '';
      el.style.flex = el.style.flex || '';
      if (!getComputedStyleLaterHasFlex(node)) el.style.flex = '1 1 auto';
    } else if ('scroll-x' in node.attrs) {
      el.style.overflowX = 'auto';
      el.style.overflowY = 'hidden';
    }
  }

  // rich-text
  if (node.tag === 'rich-text') {
    const html = evalTemplate(node.attrs.nodes || '', scope);
    el.innerHTML = sanitizeHtml(String(html || ''));
  } else {
    const frag = renderWxmlToFragment(node.children, scope, ctx, pathId);
    el.appendChild(frag);
  }

  // swiper display state
  if (node.tag === 'swiper') {
    const items = Array.from(el.children).filter((c) => c.getAttribute('data-wxml-tag') === 'swiper-item') as HTMLElement[];
    let current = 0;
    const paint = () => {
      items.forEach((it, idx) => {
        it.style.display = idx === current ? 'block' : 'none';
        it.style.width = '100%';
        it.style.height = '100%';
      });
    };
    paint();
    el.addEventListener('click', () => {
      current = (current + 1) % Math.max(1, items.length);
      paint();
      const changeFn = node.attrs.bindchange || node.attrs['bind:change'];
      if (changeFn) triggerHandler(ctx.page, changeFn, { detail: { current }, currentTarget: { dataset } });
    });
  }
  if (node.tag === 'swiper-item') {
    el.style.width = '100%';
    el.style.height = '100%';
  }

  // Events
  const bind = (name: string) => node.attrs[name] || node.attrs[name.replace(/^bind/, 'bind:')];

  const tapHandler = bind('bindtap') || node.attrs.catchtap || node.attrs['catch:tap'];
  if (tapHandler) {
    el.addEventListener('click', (ev) => {
      ev.stopPropagation();
      triggerHandler(ctx.page, tapHandler, { type: 'tap', currentTarget: { dataset }, target: { dataset }, detail: {} });
    });
  }
  const touchStart = node.attrs.bindtouchstart || node.attrs['bind:touchstart'];
  const touchMove = node.attrs.bindtouchmove || node.attrs['bind:touchmove'];
  const touchEnd = node.attrs.bindtouchend || node.attrs['bind:touchend'];
  const fireTouch = (handler: string, ev: Event, type: string) => {
    const te = ev as TouchEvent;
    const raw = (te.touches && te.touches.length ? te.touches : te.changedTouches) || [];
    const points = Array.from(raw as ArrayLike<{ clientX?: number; clientY?: number }>).map((t) => ({
      clientX: Number(t.clientX || 0),
      clientY: Number(t.clientY || 0),
    }));
    triggerHandler(ctx.page, handler, { type, touches: points, changedTouches: points, currentTarget: { dataset }, detail: {} });
  };
  if (touchStart) el.addEventListener('touchstart', (ev) => fireTouch(touchStart, ev, 'touchstart'), { passive: true });
  if (touchMove) el.addEventListener('touchmove', (ev) => fireTouch(touchMove, ev, 'touchmove'), { passive: true });
  if (touchEnd) el.addEventListener('touchend', (ev) => fireTouch(touchEnd, ev, 'touchend'), { passive: true });

  const inputHandler = bind('bindinput');
  if (inputHandler && (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement)) {
    el.addEventListener('input', () => {
      triggerHandler(ctx.page, inputHandler, {
        type: 'input',
        currentTarget: { dataset },
        detail: { value: el.value },
      });
    });
  }
  const confirmHandler = bind('bindconfirm');
  if (confirmHandler && el instanceof HTMLInputElement) {
    el.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        triggerHandler(ctx.page, confirmHandler, {
          type: 'confirm',
          currentTarget: { dataset },
          detail: { value: el.value },
        });
      }
    });
  }
  const phoneNumberHandler = bind('bindgetphonenumber');
  if (phoneNumberHandler) {
    el.addEventListener('click', (ev) => {
      ev.stopPropagation();
      const phoneRes = ctx.platform?.getPhoneAuthResult
        ? ctx.platform.getPhoneAuthResult()
        : { errMsg: 'getPhoneNumber:fail no-mock-configured' };
      triggerHandler(ctx.page, phoneNumberHandler, {
        type: 'getphonenumber',
        detail: phoneRes,
        currentTarget: { dataset },
      });
    });
  }
  const chooseAvatarHandler = bind('bindchooseavatar');
  if (chooseAvatarHandler) {
    el.addEventListener('click', (ev) => {
      ev.stopPropagation();
      if (!ctx.platform?.pickAvatar) return;
      ctx.platform.pickAvatar((detail) => {
        triggerHandler(ctx.page, chooseAvatarHandler, {
          type: 'chooseavatar',
          detail,
          currentTarget: { dataset },
        });
      });
    });
  }
  const blurHandler = bind('bindblur');
  if (blurHandler && el instanceof HTMLInputElement) {
    el.addEventListener('blur', () => {
      triggerHandler(ctx.page, blurHandler, {
        type: 'blur',
        currentTarget: { dataset },
        detail: { value: el.value },
      });
    });
  }
  const scrollToLower = bind('bindscrolltolower');
  if (scrollToLower) {
    el.addEventListener('scroll', () => {
      if (el.scrollHeight - el.scrollTop - el.clientHeight < 80) {
        triggerHandler(ctx.page, scrollToLower, { type: 'scrolltolower', currentTarget: { dataset }, detail: {} });
      }
    });
  }

  parent.appendChild(el);

  if (node.tag === 'scroll-view' && node.attrs['scroll-into-view'] !== undefined) {
    const intoId = String(evalTemplate(node.attrs['scroll-into-view'], scope) || '');
    if (intoId) {
      queueMicrotask(() => {
        if (!el.isConnected) return;
        const target = el.querySelector(`#${CSS.escape(intoId)}`) as HTMLElement | null;
        if (!target) return;
        const er = el.getBoundingClientRect();
        const tr = target.getBoundingClientRect();
        if ('scroll-x' in node.attrs) {
          if (tr.left < er.left) el.scrollLeft -= er.left - tr.left + 8;
          else if (tr.right > er.right) el.scrollLeft += tr.right - er.right + 8;
        } else if ('scroll-y' in node.attrs) {
          if (tr.top < er.top) el.scrollTop -= er.top - tr.top + 6;
          else if (tr.bottom > er.bottom) el.scrollTop += tr.bottom - er.bottom + 6;
        }
      });
    }
  }
}

function getComputedStyleLaterHasFlex(node: WNode): boolean {
  return Boolean(node.attrs.class && /list-scroll|mcat|panel|rail|msheet-body|mbody/.test(node.attrs.class));
}
