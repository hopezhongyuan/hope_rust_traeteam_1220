<script setup lang="ts">
import { ref, watch } from 'vue';

const props = withDefaults(defineProps<{ modelValue: string; placeholder?: string }>(), {
  placeholder: '例如 2027-01-01 20:00',
});
const emit = defineEmits<{ (e: 'update:modelValue', v: string): void }>();

function toDisplay(v: string): string {
  return (v || '').replace('T', ' ');
}

const text = ref(toDisplay(props.modelValue));
watch(
  () => props.modelValue,
  (v) => {
    const next = toDisplay(v);
    if (next !== text.value) text.value = next;
  },
);

function onInput(e: Event) {
  const raw = (e.target as HTMLInputElement).value.trim();
  text.value = raw;
  emit('update:modelValue', raw.replace(' ', 'T'));
}
</script>

<template>
  <input
    class="input num dt24-input"
    type="text"
    inputmode="numeric"
    maxlength="16"
    autocomplete="off"
    :placeholder="placeholder"
    :value="text"
    @input="onInput"
  />
</template>
