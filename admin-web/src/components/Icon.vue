<script setup lang="ts">
const props = withDefaults(defineProps<{ name: string; size?: number }>(), { size: 16 });

const paths: Record<string, string> = {
  plus: 'M12 5v14M5 12h14',
  chev: 'M9 5.5l6.5 6.5L9 18.5',
  back: 'M14.5 5.5L8 12l6.5 6.5',
  close: 'M6 6l12 12M18 6L6 18',
  check: 'M5 12.5l4.5 4.5L19 7.5',
  alert: 'M12 4.2l8.2 14.6H3.8zM12 9.6v4.2M12 16.8v.4',
  lock: 'M8.4 10.5V8a3.6 3.6 0 017.2 0v2.5M6.5 10.5h11a1 1 0 011 1v8a1 1 0 01-1 1h-11a1 1 0 01-1-1v-8a1 1 0 011-1z',
  clock: 'M12 7.4V12l3.2 2M12 20.2A8.2 8.2 0 1012 3.8a8.2 8.2 0 000 16.4z',
  search: 'M11 17.4A6.4 6.4 0 1011 4.6a6.4 6.4 0 000 12.8zM16 16l4.2 4.2',
  img: 'M6.5 4.5h11a3 3 0 013 3v9a3 3 0 01-3 3h-11a3 3 0 01-3-3v-9a3 3 0 013-3zM4.5 16.2l4.3-4.3 3.1 3.1 3-3 4.6 4.6M10.7 9.4a1.3 1.3 0 11-2.6 0 1.3 1.3 0 012.6 0z',
  up: 'M6 14.5L12 8.5l6 6',
  down: 'M6 9.5l6 6 6-6',
  home: 'M4 10.4L12 4l8 6.4V19a1.2 1.2 0 01-1.2 1.2h-4.3v-5.4H9.5v5.4H5.2A1.2 1.2 0 014 19z',
  grid: 'M5.8 4h4.4a1.8 1.8 0 011.8 1.8v4.4a1.8 1.8 0 01-1.8 1.8H5.8A1.8 1.8 0 014 10.2V5.8A1.8 1.8 0 015.8 4zM14.8 4h4.4a1.8 1.8 0 011.8 1.8v4.4a1.8 1.8 0 01-1.8 1.8h-4.4a1.8 1.8 0 01-1.8-1.8V5.8A1.8 1.8 0 0114.8 4zM5.8 13h4.4a1.8 1.8 0 011.8 1.8v4.4a1.8 1.8 0 01-1.8 1.8H5.8A1.8 1.8 0 014 19.2v-4.4A1.8 1.8 0 015.8 13zM14.8 13h4.4a1.8 1.8 0 011.8 1.8v4.4a1.8 1.8 0 01-1.8 1.8h-4.4a1.8 1.8 0 01-1.8-1.8v-4.4a1.8 1.8 0 011.8-1.8z',
  bag: 'M5.4 8.2h13.2l-1 11.6H6.4zM9 8.2V6.4a3 3 0 016 0v1.8',
  user: 'M12 11.9A3.5 3.5 0 1012 4.9a3.5 3.5 0 000 7zM5 20c1.3-3.6 4-5.4 7-5.4s5.7 1.8 7 5.4',
  more: 'M6.6 12a.6.6 0 11-1.2 0 .6.6 0 011.2 0zM12.6 12a.6.6 0 11-1.2 0 .6.6 0 011.2 0zM18.6 12a.6.6 0 11-1.2 0 .6.6 0 011.2 0z',
  tag: 'M4 5.5h7.6L20 14l-6 6-8.4-8.4zM9.4 9.4a1.2 1.2 0 11-2.4 0 1.2 1.2 0 012.4 0z',
  refresh: 'M19.5 12a7.5 7.5 0 11-2.2-5.3M19.8 4.5v4.2h-4.2',
  doc: 'M6 3.8h8l4 4v12.4H6zM14 3.8v4.2h4',
  shop: 'M4 9.5V20h16V9.5M3.4 9.5L5.6 4h12.8l2.2 5.5M9.6 20v-5.6h4.8V20',
  copy: 'M9 9h10v11H9zM15 9V4H5v11h4',
  box: 'M4 7.6L12 4l8 3.6v8.8L12 20l-8-3.6zM4 7.6l8 3.6 8-3.6M12 11.2V20',
  in: 'M12 4v11m-4.2-4.2L12 15l4.2-4.2M5 19.5h14',
  out: 'M12 19V8m-4.2 4.2L12 8l4.2 4.2M5 4.5h14',
  shield: 'M12 3.6l7 2.6v5.6c0 4.2-2.8 7-7 8.6-4.2-1.6-7-4.4-7-8.6V6.2zM9 12l2.2 2.2L15.4 10',
  trash: 'M4.5 7h15M9.5 7V5.2h5V7M6.5 7l.8 12.3h9.4L17.5 7',
};
void props;
</script>

<template>
  <svg
    class="i"
    :style="{ width: `${size}px`, height: `${size}px` }"
    viewBox="0 0 24 24"
    aria-hidden="true"
    focusable="false"
  >
    <path :d="paths[name] || paths.doc" />
  </svg>
</template>

<style scoped>
.i {
  flex: 0 0 auto;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}
</style>
