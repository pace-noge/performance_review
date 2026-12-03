<script setup lang="ts">
import { mdiDotsHorizontal } from '@mdi/js'
import { VBtn } from 'vuetify/components/VBtn'
import { VList } from 'vuetify/components/VList'
import { VMenu } from 'vuetify/components/VMenu'

defineProps<{ label: string }>()
</script>

<template>
  <VMenu location="bottom end" :offset="6" scroll-strategy="close">
    <template #activator="{ props }">
      <VBtn v-bind="props" :aria-label="label" :icon="mdiDotsHorizontal" variant="text" size="small" />
    </template>
    <VList density="compact" rounded="lg" min-width="176">
      <slot />
    </VList>
  </VMenu>
</template>
