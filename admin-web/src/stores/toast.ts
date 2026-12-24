import { reactive } from 'vue';

export const toastState = reactive({
  message: '',
  visible: false,
  timer: undefined as ReturnType<typeof setTimeout> | undefined,
});

export function showToast(message: string, duration = 3000): void {
  toastState.message = message;
  toastState.visible = true;
  if (toastState.timer) clearTimeout(toastState.timer);
  toastState.timer = setTimeout(() => {
    toastState.visible = false;
  }, duration);
}
