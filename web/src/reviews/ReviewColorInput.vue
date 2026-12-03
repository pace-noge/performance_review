<script setup lang="ts">
import { mdiEyedropper } from '@mdi/js'
import { ref, watch } from 'vue'
import { VColorInput } from 'vuetify/components/VColorInput'
import { legendColor } from './reviewTemplates'

const color = defineModel<string>({ required: true })
const input = ref(legendColor(color.value))
const validHex = /^#[\da-f]{6}$/i
watch(color, value => { input.value = legendColor(value) })

function select(value: unknown) {
  if (typeof value !== 'string') return
  input.value = value
  if (validHex.test(value)) color.value = value
}
</script>

<template>
  <VColorInput :model-value="input" @update:model-value="select" label="Color" mode="hex" :modes="['hex']"
    variant="outlined" :pip-icon="mdiEyedropper" pip-location="prepend-inner" color-pip
    required pattern="#[0-9a-fA-F]{6}" title="Enter a six-digit hex color such as #2563EB"
    :error-messages="validHex.test(input) ? [] : ['Enter a six-digit hex color.']" hide-details="auto" />
</template>
