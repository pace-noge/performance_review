<script setup lang="ts">
defineProps<{ path: string; size?: number }>()
</script>

<template>
  <svg
    viewBox="0 0 24 24"
    :width="size ?? 18"
    :height="size ?? 18"
    class="shrink-0"
    aria-hidden="true"
    focusable="false"
  >
    <path fill="currentColor" :d="path" />
  </svg>
</template>
