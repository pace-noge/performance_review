<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { VAlert } from 'vuetify/components/VAlert'
import { VAutocomplete } from 'vuetify/components/VAutocomplete'
import { VBtn } from 'vuetify/components/VBtn'
import { VCard, VCardText, VCardTitle } from 'vuetify/components/VCard'
import { VSelect } from 'vuetify/components/VSelect'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

const props = defineProps<{ companyId: string; kpiId: string; revision: number; assignments: { id: string; label: string }[] }>()
const employee = ref<string | null>(null)
const configuration = ref<components['schemas']['KpiUpdaterConfigurationDto']>()
const selected = ref<string[]>([])
const busy = ref(false)
const error = ref('')
const notice = ref('')
const options = computed(() => {
  const options = configuration.value?.candidates.map(row => ({ id: row.id, label: row.name + ' · ' + row.company_employee_id })) ?? []
  for (const id of selected.value) {
    if (!options.some(option => option.id === id))
      options.push({ id, label: props.assignments.find(row => row.id === id)?.label ?? 'Unavailable employee' })
  }
  return options
})
function path(employeeId: string) {
  return { company_id: props.companyId, kpi_id: props.kpiId, employee_id: employeeId }
}
async function load(employeeId: string, signal?: AbortSignal) {
  const { data, error: failure } = await apiClient.GET('/api/companies/{company_id}/kpis/{kpi_id}/employees/{employee_id}/updaters', {
    params: { path: path(employeeId) }, signal,
  })
  if (signal?.aborted) return
  if (!data) throw new Error(failure?.message ?? 'Could not load progress updaters.')
  configuration.value = data
  selected.value = data.updater_ids.slice()
}
watch(() => [employee.value, props.revision] as const, ([id], _, cleanup) => {
  const controller = new AbortController()
  cleanup(() => controller.abort())
  error.value = ''
  notice.value = ''
  configuration.value = undefined
  if (!id) { busy.value = false; return }
  if (!props.assignments.some(row => row.id === id)) { employee.value = null; return }
  busy.value = true
  load(id, controller.signal)
    .catch(cause => { if (!controller.signal.aborted) error.value = cause.message })
    .finally(() => { if (!controller.signal.aborted) busy.value = false })
})
async function save() {
  const id = employee.value
  if (!id || !configuration.value || busy.value) return
  busy.value = true
  error.value = ''
  notice.value = ''
  try {
    const { response, error: failure } = await apiClient.PUT('/api/companies/{company_id}/kpis/{kpi_id}/employees/{employee_id}/updaters', {
      params: { path: path(id) }, body: { revision: configuration.value.revision, updater_ids: selected.value },
    })
    if (!response.ok) throw new Error(failure?.message ?? 'Could not save progress updaters.')
    await load(id)
    notice.value = 'Progress updaters saved.'
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : 'Could not save progress updaters.'
  } finally { busy.value = false }
}
</script>

<template>
  <VCard variant="outlined">
    <VCardTitle>Progress updaters</VCardTitle>
    <VCardText class="grid gap-3">
      <p v-if="!assignments.length">Save an assigned employee before configuring their updaters.</p>
      <VSelect v-else v-model="employee" :items="assignments" item-title="label" item-value="id" label="Assigned employee" variant="outlined" :disabled="busy" hide-details />
      <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
      <VAlert v-if="notice" type="success" variant="tonal">{{ notice }}</VAlert>
      <template v-if="configuration">
        <VAutocomplete v-model="selected" :items="options" item-title="label" item-value="id"
          label="Employees who can check in" multiple chips closable-chips clearable variant="outlined"
          :disabled="busy" hint="Every selected employee can check in after the assignment activates." persistent-hint />
        <div><VBtn color="primary" :loading="busy" @click="save">Save updaters</VBtn></div>
      </template>
    </VCardText>
  </VCard>
</template>
