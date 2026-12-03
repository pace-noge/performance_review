<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { mdiDownload } from '@mdi/js'
import { VBtn } from 'vuetify/components/VBtn'
import { VCheckbox } from 'vuetify/components/VCheckbox'
import { VSelect } from 'vuetify/components/VSelect'
import { VTable } from 'vuetify/components/VTable'
import { VTextField } from 'vuetify/components/VTextField'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

const props = defineProps<{ companyId: string }>()
const path = { company_id: props.companyId }
const base = '/companies/' + props.companyId + '/goals'
const report = ref<components['schemas']['GoalReportDto']>()
const cycles = ref<components['schemas']['GoalCycleDto'][]>([])
const view = ref<'progress' | 'outcomes'>('progress')
const blank = { cycle: '', goal_type: '', owner: '', category: '', branch: '', status: '', starts_from: '', ends_through: '' }
const draft = ref({ ...blank, cycle: new URLSearchParams(window.location.search).get('cycle') ?? '' })
const applied = ref({ ...draft.value })
const includeResults = ref(false)
const includeNotes = ref(false)
const page = ref(0)
const loading = ref(false)
const exporting = ref(false)
const error = ref('')
const exportError = ref('')
const filterError = ref('')
const total = computed(() => report.value?.total ?? 0)
const pageSize = 50
const healthKeys = ['on_track', 'at_risk', 'off_track', 'no_progress', 'no_check_in']
const outcomeKeys = ['achieved', 'partially_achieved', 'missed', 'dropped', 'needs_closeout']
const summaryKeys = computed(() => view.value === 'progress' ? healthKeys : outcomeKeys)
const statusOptions = ['', 'active', 'upcoming', 'closed', ...healthKeys, ...outcomeKeys]
  .map(value => ({ title: value ? label(value) : 'Any status', value }))
const cycleOptions = computed(() => [
  { title: 'All cycles', value: '' },
  { title: 'No cycle', value: 'none' },
  ...cycles.value.map(cycle => ({ title: cycle.name + (cycle.archived ? ' (archived)' : ''), value: cycle.id })),
])
const types = ['individual', 'team', 'organization', 'company'].map(value => ({ title: label(value), value }))
const query = computed(() => Object.fromEntries(
  Object.entries(applied.value).map(([key, value]) => [key, value.trim()]).filter(([, value]) => value),
))

function label(key: string | null | undefined) {
  if (!key) return '—'
  const title = key.replaceAll('_', ' ')
  return title.charAt(0).toUpperCase() + title.slice(1)
}
function percent(value: string | null | undefined) {
  return value == null ? '—' : Number(Number(value).toFixed(1)) + '%'
}
function dateTime(value: string | null | undefined) {
  return value ? new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(value)) : '—'
}
function count(key: string) {
  return report.value?.counts.find(row => row.key === key)?.count ?? 0
}
function displayHealth(row: NonNullable<typeof report.value>['rows'][number]) {
  if (row.health) return label(row.health)
  if (row.lifecycle !== 'active') return '—'
  return row.expected == null ? 'No check-in yet' : 'No progress reported'
}

async function load() {
  if (loading.value) return
  loading.value = true
  error.value = ''
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/goals/report', {
      params: { path, query: { ...query.value, offset: page.value * pageSize } },
    })
    if (!data) throw new Error()
    report.value = data
  } catch {
    error.value = 'Could not load the goal report.'
  } finally {
    loading.value = false
  }
}
function applyFilters() {
  if (loading.value) return
  const { starts_from, ends_through } = draft.value
  filterError.value = ''
  if (starts_from && ends_through && starts_from > ends_through) {
    filterError.value = 'The start date filter must be on or before the end date filter.'
    return
  }
  applied.value = { ...draft.value }
  page.value = 0
  exportError.value = ''
  void load()
}
function clearFilters() {
  draft.value = { ...blank }
  applyFilters()
}
function turnPage(change: number) {
  if (loading.value) return
  page.value += change
  void load()
}
async function download() {
  if (exporting.value || loading.value || error.value) return
  exporting.value = true
  exportError.value = ''
  try {
    const params = new URLSearchParams(query.value)
    if (includeResults.value) params.set('include_results', 'true')
    if (includeNotes.value) params.set('include_notes', 'true')
    const response = await fetch('/api' + base + '/report.xlsx?' + params)
    if (!response.ok) {
      exportError.value = response.status === 422 ? 'This workbook exceeds Excel’s row limit. Narrow the report filters.' : 'Could not download the goal report.'
      return
    }
    const url = URL.createObjectURL(await response.blob())
    const link = document.createElement('a')
    link.href = url
    link.download = 'goals-' + report.value?.as_of + '.xlsx'
    link.click()
    setTimeout(() => URL.revokeObjectURL(url), 1000)
  } catch {
    exportError.value = 'Could not download the goal report.'
  } finally {
    exporting.value = false
  }
}

onMounted(() => {
  void load()
  apiClient.GET('/api/companies/{company_id}/goal-cycles', { params: { path } })
    .then(({ data }) => { cycles.value = data ?? [] })
    .catch(() => {})
})
</script>

<template>
  <h1 class="page-heading">Goals report</h1>
  <form class="editor-panel mb-4" @submit.prevent="applyFilters">
    <div class="grid items-start gap-3 sm:grid-cols-2 lg:grid-cols-3">
      <VSelect v-model="draft.cycle" label="Goal cycle" :items="cycleOptions" variant="outlined" hide-details />
      <VSelect v-model="draft.goal_type" label="Goal type" :items="[{ title: 'All types', value: '' }, ...types]" variant="outlined" hide-details />
      <VSelect v-model="draft.status" label="Status" :items="statusOptions" variant="outlined" hide-details />
      <VTextField v-model="draft.owner" label="Owner name" maxlength="120" variant="outlined" hide-details />
      <VTextField v-model="draft.category" label="Category or subcategory" maxlength="120" variant="outlined" hide-details />
      <VTextField v-model="draft.branch" label="Owner’s branch" maxlength="120" variant="outlined" hide-details />
      <VTextField v-model="draft.starts_from" label="Starts on or after" type="date" :max="draft.ends_through || undefined" variant="outlined" hide-details />
      <VTextField v-model="draft.ends_through" label="Ends on or before" type="date" :min="draft.starts_from || undefined" variant="outlined" hide-details />
    </div>
    <p v-if="filterError" role="alert" class="text-sm text-red-700">{{ filterError }}</p>
    <div class="flex gap-2">
      <VBtn type="submit" color="primary" :disabled="loading">Apply filters</VBtn>
      <VBtn type="button" variant="text" :disabled="loading" @click="clearFilters">Clear filters</VBtn>
    </div>
  </form>

  <p v-if="error" role="alert" class="alert mb-4">{{ error }}</p>
  <VBtn v-if="error" variant="outlined" @click="load">Retry</VBtn>
  <p v-else-if="loading" role="status">Loading goals report…</p>
  <template v-else-if="report">
    <section class="editor-panel mb-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex flex-wrap gap-2" role="group" aria-label="Report views">
          <VBtn :variant="view === 'progress' ? 'tonal' : 'text'" :aria-pressed="view === 'progress'" @click="view = 'progress'">Progress and health</VBtn>
          <VBtn :variant="view === 'outcomes' ? 'tonal' : 'text'" :aria-pressed="view === 'outcomes'" @click="view = 'outcomes'">Cycle outcomes</VBtn>
        </div>
        <p class="text-sm text-slate-600">{{ total }} matching goals · As of {{ report.as_of }}</p>
      </div>
      <dl class="m-0 grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
        <div v-for="key in summaryKeys" :key="key" class="rounded-lg bg-slate-50 p-3">
          <dt class="text-sm">{{ label(key) }}</dt>
          <dd class="m-0 text-xl font-semibold tabular-nums">{{ count(key) }}</dd>
        </div>
      </dl>
      <div class="flex flex-wrap items-center gap-x-3">
        <VCheckbox v-model="includeResults" label="Include key results" density="compact" hide-details class="flex-none" />
        <VCheckbox v-model="includeNotes" label="Include check-in and closeout notes" density="compact" hide-details class="flex-none" />
        <VBtn :prepend-icon="mdiDownload" variant="outlined" :loading="exporting" @click="download">Download XLSX</VBtn>
      </div>
      <p v-if="exportError" class="text-sm text-red-700" role="alert">{{ exportError }}</p>
    </section>
    <div v-if="report.rows.length" class="table-panel">
      <VTable density="compact">
        <thead>
          <tr>
            <th scope="col">Goal</th><th scope="col">Owner</th><th scope="col">Cycle</th>
            <th scope="col">Due date</th><th scope="col">Approved progress</th>
            <template v-if="view === 'progress'">
              <th scope="col">Expected</th><th scope="col">Health</th><th scope="col">Last check-in</th>
            </template>
            <template v-else><th scope="col">Lifecycle</th><th scope="col">Outcome</th></template>
          </tr>
        </thead>
        <tbody>
          <tr v-for="row in report.rows" :key="row.id">
            <th scope="row">
              <a :href="base + '/' + row.id">{{ row.title }}</a>
              <span class="block text-xs font-normal text-slate-600">{{ label(row.goal_type) }}</span>
            </th>
            <td>{{ row.owner }}<span v-if="row.branch" class="block text-xs text-slate-600">{{ row.branch }}</span></td>
            <td>{{ row.cycle || 'No cycle' }}</td>
            <td class="whitespace-nowrap">{{ row.ends_on }}</td>
            <td>{{ percent(row.progress) }}</td>
            <template v-if="view === 'progress'">
              <td>{{ percent(row.expected) }}</td>
              <td>{{ displayHealth(row) }}<span v-if="row.health_source" class="block text-xs text-slate-600">{{ label(row.health_source) }}</span></td>
              <td class="whitespace-nowrap">{{ dateTime(row.check_in_at) }}</td>
            </template>
            <template v-else><td>{{ label(row.lifecycle) }}</td><td>{{ label(row.outcome) }}</td></template>
          </tr>
        </tbody>
      </VTable>
      <div v-if="page || report.has_more" class="flex justify-end gap-2 border-t border-[var(--line)] p-3">
        <VBtn variant="outlined" :disabled="page === 0" @click="turnPage(-1)">Previous</VBtn>
        <VBtn variant="outlined" :disabled="!report.has_more" @click="turnPage(1)">Next</VBtn>
      </div>
    </div>
    <p v-else role="status">No goals match these filters.</p>
  </template>
</template>
