<script setup lang="ts">
import { computed } from 'vue'
import { VSelect } from 'vuetify/components/VSelect'
import { VTextField } from 'vuetify/components/VTextField'
import currencyCodes from '../data/currency-codes.json'
import { kinds, type ResultDraft } from './goalMeasurement'
import { decimalField, requiredField } from './goalFormRules'

const props = defineProps<{ result: ResultDraft; allowRollup: boolean; lockKind?: boolean; numericOnly?: boolean }>()
const supportsChange = computed(() => props.result.kind === 'number' || props.result.kind === 'currency')
const resultKinds = computed(() => kinds.filter(kind => {
  if (props.numericOnly) return kind.value !== 'rollup' && kind.value !== 'boolean' && kind.value !== 'date'
  return props.allowRollup || kind.value !== 'rollup'
}))
const updateMethods = [
  { title: 'Set current value', value: 'set_current_value' },
  { title: 'Add change', value: 'add_change' },
] as const
const dateRules = [
  { title: 'On or before', value: 'on_or_before' },
  { title: 'On or after', value: 'on_or_after' },
] as const
const booleanTargets = [{ title: 'Yes', value: true }, { title: 'No', value: false }]
const directions = [{ title: 'Increase', value: 'increase' }, { title: 'Decrease', value: 'decrease' }] as const
</script>

<template>
  <div class="grid gap-4 sm:grid-cols-2">
    <VSelect v-model="result.kind" label="Measurement" :items="resultKinds" item-title="label" variant="outlined" hide-details="auto" :disabled="lockKind" />
    <VSelect v-if="supportsChange" v-model="result.updateMethod" label="Progress update method" :items="updateMethods" variant="outlined" hide-details="auto" />
    <VTextField v-else-if="result.kind !== 'rollup'" model-value="Set current value" label="Progress update method" readonly variant="outlined" hide-details="auto" />

    <template v-if="result.kind === 'date'">
      <VTextField v-model="result.date" label="Date target" type="date" required variant="outlined" :rules="[requiredField]" />
      <VSelect v-model="result.dateDirection" label="Due date rule" :items="dateRules" variant="outlined" hide-details="auto" />
    </template>
    <VSelect v-else-if="result.kind === 'boolean'" v-model="result.boolean" label="Target" :items="booleanTargets" variant="outlined" hide-details="auto" />
    <template v-else-if="result.kind !== 'rollup'">
      <VSelect v-model="result.direction" label="Direction" :items="directions" variant="outlined" hide-details="auto" />
      <VSelect v-if="result.kind === 'currency'" v-model="result.currency" label="Currency" :items="currencyCodes" variant="outlined" :rules="[requiredField]" />
      <VTextField v-if="result.kind === 'rating'" v-model.trim="result.min" label="Minimum rating" inputmode="decimal" required variant="outlined" :rules="[decimalField]" />
      <VTextField v-if="result.kind === 'rating'" v-model.trim="result.max" label="Maximum rating" inputmode="decimal" required variant="outlined" :rules="[decimalField]" />
      <VTextField v-model.trim="result.baseline" label="Baseline" inputmode="decimal" required variant="outlined" :rules="[decimalField]" />
      <VTextField v-model.trim="result.target" label="Target" inputmode="decimal" required variant="outlined" :rules="[decimalField]" />
    </template>
  </div>
</template>
