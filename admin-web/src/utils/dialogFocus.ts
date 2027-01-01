import type { Directive } from 'vue';

const FOCUSABLE_SELECTOR = [
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(',');

export interface ComputedStyleLike {
  display?: string;
  visibility?: string;
}

export interface FocusableElementLike {
  focus?: () => void;
  hasAttribute?: (name: string) => boolean;
  getAttribute?: (name: string) => string | null;
  hidden?: boolean;
  disabled?: boolean;
  tabIndex?: number;
  isConnected?: boolean;
  style?: { display?: string; visibility?: string };
  parentElement?: FocusableElementLike | null;
  getBoundingClientRect?: () => { width?: number; height?: number } | null;
  getClientRects?: () => ArrayLike<unknown> | null;
}

export interface FocusDocumentLike {
  activeElement?: FocusableElementLike | null;
  defaultView?: { getComputedStyle?: (el: FocusableElementLike) => ComputedStyleLike | null } | null;
  getComputedStyle?: (el: FocusableElementLike) => ComputedStyleLike | null;
}

export interface FocusRootLike extends FocusableElementLike {
  querySelectorAll?: (selector: string) => ArrayLike<FocusableElementLike>;
  setAttribute?: (name: string, value: string) => void;
}

export interface DialogKeyEventLike {
  key: string;
  shiftKey?: boolean;
  preventDefault?: () => void;
  stopPropagation?: () => void;
}

function defaultDocument(): FocusDocumentLike | undefined {
  return typeof document !== 'undefined' ? (document as unknown as FocusDocumentLike) : undefined;
}

function computedStyleOf(el: FocusableElementLike, doc?: FocusDocumentLike): ComputedStyleLike | null | undefined {
  const docGet = doc?.getComputedStyle;
  if (typeof docGet === 'function') return docGet(el);
  const viewGet = doc?.defaultView?.getComputedStyle;
  if (typeof viewGet === 'function') return viewGet(el);
  if (typeof getComputedStyle === 'function') {
    try {
      return getComputedStyle(el as unknown as Element) as unknown as ComputedStyleLike;
    } catch {
      return undefined;
    }
  }
  return undefined;
}

/**
 * 判断元素在真实页面中是否可聚焦：
 * 排除 disabled / tabindex<0 / type=hidden / aria-hidden 或 inert 祖先 /
 * display:none / visibility:hidden / 零尺寸 / 无布局盒子的元素。
 */
export function isElementFocusable(el: FocusableElementLike | null | undefined, doc?: FocusDocumentLike): boolean {
  if (!el) return false;
  if (el.hidden === true) return false;
  if (el.disabled === true) return false;
  if (el.hasAttribute?.('disabled')) return false;
  if (el.hasAttribute?.('hidden')) return false;
  if (el.hasAttribute?.('inert')) return false;
  if (el.getAttribute?.('aria-disabled') === 'true') return false;
  if (el.getAttribute?.('aria-hidden') === 'true') return false;
  if (el.getAttribute?.('type') === 'hidden') return false;
  const tabindex = el.getAttribute?.('tabindex');
  if (tabindex !== null && tabindex !== undefined && tabindex.trim() !== '') {
    if (Number(tabindex) < 0) return false;
  }
  if (typeof el.tabIndex === 'number' && el.tabIndex < 0) return false;

  // 自身与祖先的隐藏/不可见判定（aria-hidden、hidden、inert、display/visibility）
  let node: FocusableElementLike | null | undefined = el;
  let depth = 0;
  while (node && depth < 100) {
    if (node.hidden === true) return false;
    if (node.hasAttribute?.('hidden')) return false;
    if (node.hasAttribute?.('inert')) return false;
    if (node.getAttribute?.('aria-hidden') === 'true') return false;
    if (node.style?.display === 'none') return false;
    if (node.style?.visibility === 'hidden' || node.style?.visibility === 'collapse') return false;
    const cs = computedStyleOf(node, doc);
    if (cs && (cs.display === 'none' || cs.visibility === 'hidden' || cs.visibility === 'collapse')) return false;
    node = node.parentElement;
    depth += 1;
  }

  // 真实布局判定：零尺寸或没有 client rect 的元素（如 display:none 的 file input）不可聚焦
  if (typeof el.getClientRects === 'function') {
    const rects = el.getClientRects();
    if (rects && rects.length === 0) return false;
  }
  if (typeof el.getBoundingClientRect === 'function') {
    const rect = el.getBoundingClientRect();
    if (rect && ((rect.width ?? 0) <= 0 || (rect.height ?? 0) <= 0)) return false;
  }
  return true;
}

/** 过滤出真实可聚焦元素；可传入 doc 以便测试注入 activeElement/getComputedStyle。 */
export function getFocusableElements(root: FocusRootLike | null | undefined, doc?: FocusDocumentLike): FocusableElementLike[] {
  if (!root || typeof root.querySelectorAll !== 'function') return [];
  return Array.from(root.querySelectorAll(FOCUSABLE_SELECTOR)).filter((el) => isElementFocusable(el, doc));
}

export function nextFocusIndex(count: number, currentIndex: number, shiftKey: boolean): number {
  if (count <= 0) return -1;
  if (currentIndex < 0 || currentIndex >= count) return shiftKey ? count - 1 : 0;
  return shiftKey ? (currentIndex - 1 + count) % count : (currentIndex + 1) % count;
}

function tryFocus(el: FocusableElementLike, doc?: FocusDocumentLike): boolean {
  try {
    el.focus?.();
  } catch {
    return false;
  }
  if (!doc) return true;
  return doc.activeElement === el;
}

/**
 * 从当前焦点位置按方向寻找下一个真正能获得焦点的元素：
 * focus() 后校验 activeElement，未生效（隐藏/禁用/不可聚焦）则继续尝试下一个。
 */
export function focusNextFocusable(
  list: FocusableElementLike[],
  activeElement: FocusableElementLike | null | undefined,
  shiftKey: boolean,
  doc?: FocusDocumentLike,
): FocusableElementLike | null {
  const count = list.length;
  if (!count) return null;
  const currentIndex = activeElement ? list.indexOf(activeElement) : -1;
  let index = nextFocusIndex(count, currentIndex, shiftKey);
  for (let attempts = 0; attempts < count; attempts += 1) {
    const candidate = list[index];
    if (candidate && tryFocus(candidate, doc)) return candidate;
    index = nextFocusIndex(count, index, shiftKey);
  }
  return null;
}

/**
 * 菜单关闭 / 弹层关闭后的焦点归还：优先回到指定目标；目标已不可用（被移除、禁用或
 * 不可聚焦）时回退到容器内第一个可聚焦元素。
 */
export function restoreFocusTo(
  preferred: FocusableElementLike | null | undefined,
  fallbackRoot?: FocusRootLike | null,
  doc?: FocusDocumentLike,
): boolean {
  const d = doc ?? defaultDocument();
  if (preferred && preferred.isConnected !== false && isElementFocusable(preferred, d)) {
    if (tryFocus(preferred, d)) return true;
  }
  const list = getFocusableElements(fallbackRoot, d);
  for (const candidate of list) {
    if (tryFocus(candidate, d)) return true;
  }
  return false;
}

/** 弹层打开时把焦点移入第一个真正可聚焦的元素。 */
export function focusFirstFocusable(root: FocusRootLike | null | undefined, doc?: FocusDocumentLike): FocusableElementLike | null {
  const list = getFocusableElements(root, doc);
  for (const candidate of list) {
    if (tryFocus(candidate, doc)) return candidate;
  }
  return null;
}

/** 处理弹层键盘事件：Esc 关闭；Tab / Shift+Tab 在弹层内循环，跳过不可聚焦元素。 */
export function handleDialogKeydown(
  event: DialogKeyEventLike,
  root: FocusRootLike | null | undefined,
  activeElement: FocusableElementLike | null | undefined,
  onClose?: () => void,
  doc?: FocusDocumentLike,
): 'close' | 'trap' | 'none' {
  if (event.key === 'Escape') {
    event.preventDefault?.();
    event.stopPropagation?.();
    onClose?.();
    return 'close';
  }
  if (event.key !== 'Tab') return 'none';
  const list = getFocusableElements(root, doc);
  event.preventDefault?.();
  event.stopPropagation?.();
  if (!list.length) {
    root?.focus?.();
    return 'trap';
  }
  const focused = focusNextFocusable(list, activeElement, Boolean(event.shiftKey), doc);
  if (!focused) {
    root?.focus?.();
    return 'trap';
  }
  return 'trap';
}

export interface FocusTrapOptions {
  onClose?: () => void;
  /** 关闭后优先归还焦点的目标（如触发弹层的「更多」按钮）；返回 null 时退回打开前焦点元素。 */
  returnFocus?: () => HTMLElement | null;
}

export type FocusTrapBinding = (() => void) | FocusTrapOptions | undefined;

type FocusTrapElement = HTMLElement & {
  __focusTrapPrevious?: HTMLElement | null;
  __focusTrapKeydown?: (event: KeyboardEvent) => void;
  __focusTrapOnClose?: () => void;
  __focusTrapReturnFocus?: () => HTMLElement | null;
};

/** 当前已挂载的弹层栈：嵌套弹层时只有最上层响应 Esc / Tab，避免同时关闭多层。 */
const activeTrapStack: FocusTrapElement[] = [];

function removeFromTrapStack(el: FocusTrapElement): void {
  const index = activeTrapStack.indexOf(el);
  if (index >= 0) activeTrapStack.splice(index, 1);
}

function setTrapOptions(el: FocusTrapElement, value: FocusTrapBinding): void {
  if (typeof value === 'function') {
    el.__focusTrapOnClose = value;
    el.__focusTrapReturnFocus = undefined;
  } else if (value && typeof value === 'object') {
    el.__focusTrapOnClose = typeof value.onClose === 'function' ? value.onClose : undefined;
    el.__focusTrapReturnFocus = typeof value.returnFocus === 'function' ? value.returnFocus : undefined;
  } else {
    el.__focusTrapOnClose = undefined;
    el.__focusTrapReturnFocus = undefined;
  }
}

function focusFallbackRoot(): FocusRootLike | null {
  if (typeof document === 'undefined') return null;
  const main = document.querySelector('main, .main, .page, [data-testid$="-page"]') as HTMLElement | null;
  return (main || document.body) as unknown as FocusRootLike | null;
}

/** 弹层焦点管理指令：打开时焦点移入、Tab 困守、Esc 关闭、关闭后归还焦点（可指定归还目标与回退）。 */
export const vFocusTrap: Directive<FocusTrapElement, FocusTrapBinding> = {
  mounted(el, binding) {
    const doc = defaultDocument();
    el.__focusTrapPrevious = typeof document !== 'undefined' ? (document.activeElement as HTMLElement | null) : null;
    if (!el.hasAttribute('tabindex')) el.setAttribute('tabindex', '-1');
    if (!el.hasAttribute('aria-modal')) el.setAttribute('aria-modal', 'true');
    if (!el.hasAttribute('role')) el.setAttribute('role', 'dialog');
    setTrapOptions(el, binding.value);
    if (!focusFirstFocusable(el as unknown as FocusRootLike, doc)) el.focus?.();
    activeTrapStack.push(el);
    const onKeydown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      if (activeTrapStack[activeTrapStack.length - 1] !== el) return;
      handleDialogKeydown(
        event,
        el as unknown as FocusRootLike,
        document.activeElement as unknown as FocusableElementLike,
        () => {
          el.__focusTrapOnClose?.();
        },
        doc,
      );
    };
    el.__focusTrapKeydown = onKeydown;
    document.addEventListener('keydown', onKeydown, true);
  },
  updated(el, binding) {
    setTrapOptions(el, binding.value);
  },
  unmounted(el) {
    removeFromTrapStack(el);
    if (el.__focusTrapKeydown) {
      document.removeEventListener('keydown', el.__focusTrapKeydown, true);
      delete el.__focusTrapKeydown;
    }
    let preferred: HTMLElement | null = null;
    try {
      preferred = el.__focusTrapReturnFocus?.() ?? null;
    } catch {
      preferred = null;
    }
    if (!preferred) preferred = el.__focusTrapPrevious ?? null;
    const restore = (): boolean =>
      restoreFocusTo(
        preferred as unknown as FocusableElementLike | null,
        focusFallbackRoot(),
        defaultDocument(),
      );
    if (!restore()) {
      // 同一次 DOM patch 内回退目标可能稍后才稳定，下一微任务再试一次
      if (typeof Promise !== 'undefined') {
        void Promise.resolve().then(() => {
          restore();
        });
      }
    }
    delete el.__focusTrapPrevious;
    delete el.__focusTrapOnClose;
    delete el.__focusTrapReturnFocus;
  },
};
