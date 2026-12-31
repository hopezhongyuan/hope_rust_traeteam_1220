import type { Directive } from 'vue';

const FOCUSABLE_SELECTOR = [
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(',');

export interface FocusableElementLike {
  focus?: () => void;
  hasAttribute?: (name: string) => boolean;
  getAttribute?: (name: string) => string | null;
  hidden?: boolean;
}

export interface FocusRootLike {
  querySelectorAll?: (selector: string) => ArrayLike<FocusableElementLike>;
  focus?: () => void;
  setAttribute?: (name: string, value: string) => void;
  hasAttribute?: (name: string) => boolean;
}

export interface DialogKeyEventLike {
  key: string;
  shiftKey?: boolean;
  preventDefault?: () => void;
  stopPropagation?: () => void;
}

export function getFocusableElements(root: FocusRootLike | null | undefined): FocusableElementLike[] {
  if (!root || typeof root.querySelectorAll !== 'function') return [];
  return Array.from(root.querySelectorAll(FOCUSABLE_SELECTOR)).filter((el) => {
    if (el.hidden === true) return false;
    if (typeof el.hasAttribute === 'function' && el.hasAttribute('disabled')) return false;
    if (typeof el.getAttribute === 'function' && el.getAttribute('aria-hidden') === 'true') return false;
    return true;
  });
}

export function nextFocusIndex(count: number, currentIndex: number, shiftKey: boolean): number {
  if (count <= 0) return -1;
  if (currentIndex < 0 || currentIndex >= count) return shiftKey ? count - 1 : 0;
  return shiftKey ? (currentIndex - 1 + count) % count : (currentIndex + 1) % count;
}

/** 处理弹层键盘事件：Esc 关闭；Tab / Shift+Tab 在弹层内循环。 */
export function handleDialogKeydown(
  event: DialogKeyEventLike,
  root: FocusRootLike | null | undefined,
  activeElement: FocusableElementLike | null | undefined,
  onClose?: () => void,
): 'close' | 'trap' | 'none' {
  if (event.key === 'Escape') {
    event.preventDefault?.();
    event.stopPropagation?.();
    onClose?.();
    return 'close';
  }
  if (event.key !== 'Tab') return 'none';
  const list = getFocusableElements(root);
  event.preventDefault?.();
  event.stopPropagation?.();
  if (!list.length) {
    root?.focus?.();
    return 'trap';
  }
  const currentIndex = activeElement ? list.indexOf(activeElement) : -1;
  const target = list[nextFocusIndex(list.length, currentIndex, Boolean(event.shiftKey))];
  target?.focus?.();
  return 'trap';
}

type FocusTrapElement = HTMLElement & {
  __focusTrapPrevious?: HTMLElement | null;
  __focusTrapKeydown?: (event: KeyboardEvent) => void;
  __focusTrapOnClose?: () => void;
};

function setCloseHandler(el: FocusTrapElement, value: unknown): void {
  el.__focusTrapOnClose = typeof value === 'function' ? (value as () => void) : undefined;
}

/** 弹层焦点管理指令：打开时焦点移入、Tab 困守、Esc 关闭、关闭后归还焦点。 */
export const vFocusTrap: Directive<FocusTrapElement, (() => void) | undefined> = {
  mounted(el, binding) {
    el.__focusTrapPrevious = typeof document !== 'undefined' ? (document.activeElement as HTMLElement | null) : null;
    if (!el.hasAttribute('tabindex')) el.setAttribute('tabindex', '-1');
    if (!el.hasAttribute('aria-modal')) el.setAttribute('aria-modal', 'true');
    setCloseHandler(el, binding.value);
    const list = getFocusableElements(el);
    const target = list[0] || el;
    target.focus?.();
    const onKeydown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      handleDialogKeydown(event, el, document.activeElement as unknown as FocusableElementLike, () => {
        el.__focusTrapOnClose?.();
      });
    };
    el.__focusTrapKeydown = onKeydown;
    document.addEventListener('keydown', onKeydown, true);
  },
  updated(el, binding) {
    setCloseHandler(el, binding.value);
  },
  unmounted(el) {
    if (el.__focusTrapKeydown) {
      document.removeEventListener('keydown', el.__focusTrapKeydown, true);
      delete el.__focusTrapKeydown;
    }
    const previous = el.__focusTrapPrevious;
    if (previous && typeof previous.focus === 'function' && previous.isConnected !== false) previous.focus();
    delete el.__focusTrapPrevious;
    delete el.__focusTrapOnClose;
  },
};
