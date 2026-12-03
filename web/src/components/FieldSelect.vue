<script setup lang="ts" generic="T">
import { mergeProps, ref } from 'vue'
import { VField } from 'vuetify/components/VField'

defineOptions({ inheritAttrs: false })
defineProps<{ value?: T; disabled?: boolean }>()
const model = defineModel<T>()
const focused = ref(false)
</script>

<template>
  <VField variant="outlined" density="compact" :disabled="disabled" :focused="focused" class="choice-field" :class="$attrs.class">
    <template #default="{ props }">
      <select v-if="value !== undefined" v-bind="mergeProps(props, $attrs)"
        :value="value" :disabled="disabled" @focus="focused = true" @blur="focused = false">
        <slot />
      </select>
      <select v-else v-bind="mergeProps(props, $attrs)" v-model="model"
        :disabled="disabled" @focus="focused = true" @blur="focused = false">
        <slot />
      </select>
    </template>
  </VField>
</template>

<style scoped>
.choice-field { grid-area: auto; }
.choice-field select {
  appearance: auto;
  width: 100%;
  min-width: 0;
  border: 0;
  background: transparent;
  color: inherit;
  padding: .35rem .6rem;
}
</style>
