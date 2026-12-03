<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { VAlert } from 'vuetify/components/VAlert'
import { VBtn } from 'vuetify/components/VBtn'
import { VCard, VCardText, VCardTitle } from 'vuetify/components/VCard'
import { VForm } from 'vuetify/components/VForm'
import { VTable } from 'vuetify/components/VTable'
import { VTextarea } from 'vuetify/components/VTextarea'
import { VTextField } from 'vuetify/components/VTextField'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

type Schema = components['schemas']
const { companyId } = defineProps<{ companyId: string }>()
const base = '/companies/' + companyId + '/kpi-progress'
const query = new URLSearchParams(window.location.search)
const kpi = query.get('kpi')
const employee = query.get('employee')
const assignment = kpi && employee ? { company_id: companyId, kpi_id: kpi, employee_id: employee } : undefined
const list = ref<Schema['KpiUpdaterWorkPageDto']>()
const history = ref<Schema['KpiCheckInHistoryDto']>()
const offset = ref(0)
const actual = ref('')
const effectiveOn = ref('')
const note = ref('')
const evidence = ref('')
const busy = ref(false)
const error = ref('')
const notice = ref('')
const hasMore = computed(() => history.value?.has_more ?? list.value?.has_more ?? false)
const latestDate = computed(() => history.value ? [history.value.ends_on, history.value.today].sort()[0] : undefined)
const canEnter = computed(() => history.value?.can_submit && history.value.starts_on <= history.value.today)

async function fetchPage(next: number) {
  if (assignment) {
    const { data, error: failure } = await apiClient.GET('/api/companies/{company_id}/kpis/{kpi_id}/employees/{employee_id}/check-ins', {
      params: { path: assignment, query: { offset: next } },
    })
    if (!data) throw new Error(failure?.message ?? 'Could not load this KPI assignment.')
    history.value = data
    if (!effectiveOn.value && data.starts_on <= data.today && data.today <= data.ends_on)
      effectiveOn.value = data.today
  } else {
    const { data, error: failure } = await apiClient.GET('/api/companies/{company_id}/kpi-progress-updates', {
      params: { path: { company_id: companyId }, query: { offset: next } },
    })
    if (!data) throw new Error(failure?.message ?? 'Could not load KPI assignments.')
    list.value = data
  }
  offset.value = next
}
async function run(action: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try { await action() }
  catch (cause) { error.value = cause instanceof Error ? cause.message : 'Could not connect to the KPI service.' }
  finally { busy.value = false }
}
function go(next: number) { return run(() => fetchPage(next)) }
onMounted(() => go(0))

async function save() {
  if (!assignment || !history.value) return
  await run(async () => {
    notice.value = ''
    const value = actual.value.trim()
    const date = effectiveOn.value
    if (!/^[+-]?(?:\d+(?:\.\d+)?|\.\d+)$/.test(value)) throw new Error('Enter a number using a decimal point.')
    if (!date || date < history.value!.starts_on || date > (latestDate.value ?? ''))
      throw new Error('Choose a date within the KPI period that is today or earlier.')
    const { response, error: failure } = await apiClient.POST('/api/companies/{company_id}/kpis/{kpi_id}/employees/{employee_id}/check-ins', {
      params: { path: assignment },
      body: { actual: value, effective_on: date, note: note.value.trim() || null, evidence_url: evidence.value.trim() || null },
    })
    if (!response.ok) throw new Error(failure?.message ?? 'Could not save the check-in.')
    actual.value = ''
    note.value = ''
    evidence.value = ''
    notice.value = 'Check-in saved.'
    await fetchPage(0)
  })
}
function assignmentLink(kpiId: string, employeeId: string) {
  return base + '?' + new URLSearchParams({ kpi: kpiId, employee: employeeId }).toString()
}
</script>

<template>
  <div class="grid gap-5">
    <div>
      <a v-if="assignment" :href="base" class="text-primary">KPI progress</a>
      <h1 class="company-title">{{ history?.name ?? (assignment ? 'KPI check-ins' : 'KPI progress') }}</h1>
    </div>
    <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
    <VAlert v-if="notice" type="success" variant="tonal">{{ notice }}</VAlert>
    <p v-if="busy && !history && !list" role="status">Loading KPI progress…</p>
    <VCard v-if="list" variant="outlined">
      <VTable>
        <thead><tr><th>KPI</th><th>Employee</th><th>Action</th></tr></thead>
        <tbody>
          <tr v-for="row in list.items" :key="row.kpi_id + '/' + row.employee.id">
            <td>{{ row.name }}</td><td>{{ row.employee.name }} · {{ row.employee.company_employee_id }}</td>
            <td><VBtn variant="text" color="primary" :href="assignmentLink(row.kpi_id, row.employee.id)">Open check-ins</VBtn></td>
          </tr>
          <tr v-if="!list.items.length"><td colspan="3">You have no active KPI assignments to update.</td></tr>
        </tbody>
      </VTable>
    </VCard>
    <template v-if="history">
      <VAlert v-if="history.linked_goal_id" type="info" variant="tonal" class="mb-4">
        This KPI’s original check-ins are available below. Open the Goal for current progress.
        <VBtn :href="'/companies/' + companyId + '/goals/' + history.linked_goal_id" variant="text">Open Goal</VBtn>
      </VAlert>
      <VCard variant="outlined">
        <VCardText>
          <dl class="grid gap-3 sm:grid-cols-3">
            <div><dt>Approved target</dt><dd class="font-semibold">{{ history.target }} {{ history.unit }}</dd></div>
            <div><dt>Current actual</dt><dd class="font-semibold">{{ history.current_actual == null ? 'No check-ins' : history.current_actual + ' ' + history.unit }}</dd></div>
            <div><dt>Measurement period</dt><dd>{{ history.starts_on }} to {{ history.ends_on }}</dd></div>
          </dl>
        </VCardText>
      </VCard>
      <VCard v-if="canEnter" variant="outlined">
        <VCardTitle>Record check-in</VCardTitle>
        <VCardText>
          <VForm class="grid gap-3" @submit.prevent="save">
            <div class="grid gap-3 sm:grid-cols-2">
              <VTextField v-model="actual" :label="history.mode === 'accumulate' ? 'Change to add' : 'Actual value'" inputmode="decimal" variant="outlined" hide-details />
              <VTextField v-model="effectiveOn" type="date" label="Effective date" :min="history.starts_on" :max="latestDate" persistent-placeholder variant="outlined" hide-details />
            </div>
            <VTextarea v-model="note" label="Note (optional)" rows="2" variant="outlined" hide-details />
            <VTextField v-model="evidence" label="Evidence link (optional)" type="url" variant="outlined" hide-details />
            <div><VBtn type="submit" color="primary" :loading="busy">Save check-in</VBtn></div>
          </VForm>
        </VCardText>
      </VCard>
      <VAlert v-else-if="history.can_submit" type="info" variant="tonal">Check-ins open on {{ history.starts_on }}.</VAlert>
      <VCard variant="outlined">
        <VCardTitle>Check-in history</VCardTitle>
        <VTable>
          <thead><tr><th>Effective date</th><th>{{ history.mode === 'accumulate' ? 'Change' : 'Actual' }}</th><th>Target at entry</th><th>Submitted by</th><th>Notes and evidence</th></tr></thead>
          <tbody>
            <tr v-for="entry in history.entries" :key="entry.id">
              <td>{{ entry.effective_on }}</td><td>{{ entry.actual }} {{ history.unit }}</td><td>{{ entry.target }} {{ history.unit }}</td>
              <td>{{ entry.author.name }} · {{ entry.author.company_employee_id }}</td>
              <td>
                <p v-if="entry.note" class="whitespace-pre-wrap">{{ entry.note }}</p>
                <a v-if="entry.evidence_url" :href="entry.evidence_url" class="text-primary" target="_blank" rel="noopener noreferrer">Open evidence</a>
              </td>
            </tr>
            <tr v-if="!history.entries.length"><td colspan="5">No check-ins yet.</td></tr>
          </tbody>
        </VTable>
      </VCard>
    </template>
    <div v-if="offset || hasMore" class="flex gap-2">
      <VBtn variant="text" :disabled="busy || !offset" @click="go(offset - 50)">Previous</VBtn>
      <VBtn variant="text" :disabled="busy || !hasMore" @click="go(offset + 50)">Next</VBtn>
    </div>
  </div>
</template>
