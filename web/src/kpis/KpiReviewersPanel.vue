<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { VAlert } from 'vuetify/components/VAlert'
import { VAutocomplete } from 'vuetify/components/VAutocomplete'
import { VBtn } from 'vuetify/components/VBtn'
import { VCard, VCardText, VCardTitle } from 'vuetify/components/VCard'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

type Schema = components['schemas']
const props = defineProps<{ companyId: string; kpiId: string; draftRevision: number }>()
const path = computed(() => ({ company_id: props.companyId, kpi_id: props.kpiId }))
const configuration = ref<Schema['KpiReviewerConfigurationDto']>()
const shared = ref<string | null>(null)
const overrides = ref<Record<string, string | null>>({})
const busy = ref(false)
const error = ref('')
const notice = ref('')
const candidates = computed(() => configuration.value?.candidates.map(row => ({
  id: row.id, label: row.name + ' · ' + row.company_employee_id,
})) ?? [])
const labels = computed(() => new Map(candidates.value.map(row => [row.id, row.label])))
function label(id?: string | null) {
  return id ? labels.value.get(id) ?? 'Reviewer unavailable' : 'Unassigned'
}
function options(current?: string | null) {
  return current && !labels.value.has(current)
    ? [...candidates.value, { id: current, label: 'Reviewer unavailable' }]
    : candidates.value
}
async function load(signal?: AbortSignal) {
  const { data, error: failure } = await apiClient.GET('/api/companies/{company_id}/kpis/{kpi_id}/reviewers', {
    params: { path: path.value }, signal,
  })
  if (!data) throw new Error(failure?.message ?? 'Could not load KPI reviewers.')
  configuration.value = data
  shared.value = data.shared_reviewer_id ?? null
  overrides.value = Object.fromEntries(data.assignments.map(row => [row.employee.id, row.override_id ?? null]))
}
watch(() => [props.companyId, props.kpiId, props.draftRevision], (_, __, cleanup) => {
  const controller = new AbortController()
  cleanup(() => controller.abort())
  busy.value = true
  error.value = ''
  notice.value = ''
  load(controller.signal)
    .catch(cause => { if (!controller.signal.aborted) error.value = cause.message })
    .finally(() => { if (!controller.signal.aborted) busy.value = false })
}, { immediate: true })
async function save() {
  if (!configuration.value || busy.value) return
  busy.value = true
  notice.value = ''
  error.value = ''
  try {
    const { error: failure } = await apiClient.PUT('/api/companies/{company_id}/kpis/{kpi_id}/reviewers', {
      params: { path: path.value },
      body: {
        revision: configuration.value.revision,
        shared_reviewer_id: shared.value,
        overrides: Object.entries(overrides.value).flatMap(([employee_id, reviewer_id]) =>
          reviewer_id ? [{ employee_id, reviewer_id }] : []),
      },
    })
    if (failure) throw new Error(failure.message)
    await load()
    notice.value = 'Reviewers saved.'
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : 'Could not save reviewers.'
  } finally { busy.value = false }
}
</script>

<template>
  <VCard variant="outlined">
    <VCardTitle>Reviewers</VCardTitle>
    <VCardText class="grid gap-4">
      <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
      <VAlert v-if="notice" type="success" variant="tonal">{{ notice }}</VAlert>
      <p v-if="busy && !configuration" role="status">Loading reviewers…</p>
      <template v-if="configuration">
        <VAutocomplete v-model="shared" :items="options(shared)" item-title="label" item-value="id"
          label="Shared reviewer" variant="outlined" clearable :disabled="busy"
          hint="Applies to employees without an override." persistent-hint />
        <div v-for="row in configuration.assignments" :key="row.employee.id" class="grid gap-2 rounded border border-[var(--line)] p-3 sm:grid-cols-2 sm:items-center">
          <div>
            <p class="font-medium">{{ row.employee.name }} · {{ row.employee.company_employee_id }}</p>
            <p>{{ overrides[row.employee.id] ? 'Override' : 'Inherits' }} · {{ label(overrides[row.employee.id] ?? shared) }}</p>
          </div>
          <VAutocomplete v-model="overrides[row.employee.id]" :items="options(overrides[row.employee.id])"
            item-title="label" item-value="id" :label="'Reviewer override for ' + row.employee.name"
            variant="outlined" density="compact" clearable hide-details :disabled="busy" />
        </div>
        <div class="flex gap-2">
          <VBtn color="primary" :loading="busy" @click="save">Save reviewers</VBtn>
          <VBtn v-if="error" variant="text" :disabled="busy" @click="load().catch(cause => error = cause.message)">Reload</VBtn>
        </div>
      </template>
    </VCardText>
  </VCard>
</template>
