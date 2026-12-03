<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { VBtn } from 'vuetify/components/VBtn'
import { VTextField } from 'vuetify/components/VTextField'
import { VCheckbox } from 'vuetify/components/VCheckbox'
import CycleTemplateHelp from './CycleTemplateHelp.vue'
import FieldSelect from '../components/FieldSelect.vue'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

const props = defineProps<{ companyId: string }>()
const path = { company_id: props.companyId }
const base = '/companies/' + props.companyId + '/goals'
const cycles = ref<components['schemas']['GoalCycleDto'][] >([])
const name = ref('')
const start = ref('')
const end = ref('')
const busy = ref(false)
const error = ref('')
const loading = ref(true)

type Series = components['schemas']['CycleSeriesDto']
type Preview = components['schemas']['CyclePreviewDto']
const repeating = ref(false)
const cadence = ref('3')
const intervalDays = ref<number>()
const template = ref('Q{start_quarter} {start_year}')
const series = ref<Series[]>([])
const preview = ref<Preview[]>()
const previewError = ref('')
const editing = ref('')
const editTemplate = ref('')
const presets = {
  '1': '{start_month} {start_year} Goals',
  '3': 'Q{start_quarter} {start_year}',
  '6': 'H{start_half} {start_year}',
  '12': 'Annual Goals {start_year}',
  '0': '{start_date} to {end_date}',
}
const recurrence = computed(() => ({
  starts_on: start.value, ends_on: end.value, name_template: template.value.trim(),
  months: Number(cadence.value), interval_days: cadence.value === '0' ? Number(intervalDays.value || 0) : 0,
}))
function usePreset() {
  template.value = presets[cadence.value as keyof typeof presets]
}
watch([recurrence, repeating], ([body, enabled], _, onCleanup) => {
  preview.value = undefined
  previewError.value = ''
  if (!enabled || !body.starts_on || !body.ends_on || !body.name_template || (body.months === 0 && !body.interval_days)) return
  const request = new AbortController()
  const timer = setTimeout(async () => {
    try {
      const { data, response } = await apiClient.POST('/api/companies/{company_id}/goal-cycle-series/preview', {
        params: { path }, body, signal: request.signal,
      })
      if (request.signal.aborted) return
      if (data) preview.value = data
      else previewError.value = response.status === 422
        ? 'Check that the dates fit the repeat interval and the template uses supported tokens and produces distinct names.'
        : 'Could not preview the cycles.'
    } catch {
      if (!request.signal.aborted) previewError.value = 'Could not preview the cycles.'
    }
  }, 250)
  onCleanup(() => { clearTimeout(timer); request.abort() })
})

async function updateSeries(row: Series, paused: boolean, nameTemplate = row.name_template) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    const { response } = await apiClient.PUT('/api/companies/{company_id}/goal-cycle-series/{series_id}', {
      params: { path: { ...path, series_id: row.id } }, body: { name_template: nameTemplate, paused },
    })
    if (!response.ok) throw new Error()
    editing.value = ''
    await load()
  } catch {
    error.value = 'Could not update the series. Check that the name template produces distinct names.'
  } finally { busy.value = false }
}

async function load() {
  loading.value = true
  try {
    const [cycleResult, seriesResult] = await Promise.all([
      apiClient.GET('/api/companies/{company_id}/goal-cycles', { params: { path } }),
      apiClient.GET('/api/companies/{company_id}/goal-cycle-series', { params: { path } }),
    ])
    if (!cycleResult.data || !seriesResult.data) throw new Error()
    cycles.value = cycleResult.data
    series.value = seriesResult.data
  } catch {
    error.value = 'Could not load goal cycles.'
  } finally { loading.value = false }
}
async function create() {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    const { response } = repeating.value
      ? await apiClient.POST('/api/companies/{company_id}/goal-cycle-series', { params: { path }, body: recurrence.value })
      : await apiClient.POST('/api/companies/{company_id}/goal-cycles', {
        params: { path }, body: { name: name.value.trim(), starts_on: start.value, ends_on: end.value },
      })
    if (!response.ok) throw new Error()
    name.value = start.value = end.value = ''
    await load()
  } catch {
    error.value = 'Could not create the cycle. Check its dates and use a unique name.'
  } finally { busy.value = false }
}
async function archive(id: string) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    const { response } = await apiClient.DELETE('/api/companies/{company_id}/goal-cycles/{cycle_id}', {
      params: { path: { ...path, cycle_id: id } },
    })
    if (!response.ok) throw new Error()
    await load()
  } catch {
    error.value = 'Could not archive the cycle.'
  } finally { busy.value = false }
}
onMounted(load)
</script>

<template>
  <h1 class="page-heading">Goal cycles</h1>
  <form class="editor-panel mb-4" @submit.prevent="create">
    <h2>Create a cycle</h2>
    <VCheckbox v-model="repeating" label="Repeat cycle" hide-details />
    <VTextField v-if="!repeating" v-model="name" label="Cycle name" required maxlength="120" variant="outlined" hide-details />
    <div class="grid gap-3 sm:grid-cols-2">
      <VTextField v-model="start" type="date" label="Start date" required :max="end || undefined" variant="outlined" hide-details />
      <VTextField v-model="end" type="date" label="End date" required :min="start || undefined" variant="outlined" hide-details />
    </div>
    <template v-if="repeating">
      <label>Repeat every
        <FieldSelect v-model="cadence" aria-label="Repeat every" @change="usePreset">
          <option value="1">Month</option>
          <option value="3">Quarter</option>
          <option value="6">Six months</option>
          <option value="12">Year</option>
          <option value="0">Custom interval</option>
        </FieldSelect>
      </label>
      <VTextField v-if="cadence === '0'" v-model.number="intervalDays" label="Interval in days" type="number" min="1" max="3650" required variant="outlined" hide-details />
      <div>
        <div class="flex items-center gap-1">
          <label for="cycle-name-template">Cycle name template</label>
          <CycleTemplateHelp />
        </div>
        <VTextField id="cycle-name-template" v-model="template" aria-label="Cycle name template" required maxlength="240" variant="outlined" hide-details />
      </div>
      <p v-if="previewError" role="alert" class="text-red-700">{{ previewError }}</p>
      <div v-if="preview?.length" aria-live="polite">
        <p>First cycle · {{ preview[0]?.name }}</p>
        <h2 class="mt-2">Next three cycles</h2>
        <ul class="m-0 pl-5">
          <li v-for="cycle in preview.slice(1)" :key="cycle.starts_on">
            {{ cycle.name }} · {{ cycle.starts_on }} to {{ cycle.ends_on }}
          </li>
        </ul>
      </div>
    </template>
    <VBtn type="submit" color="primary" class="justify-self-start" :loading="busy" :disabled="repeating && !preview?.length">
      {{ repeating ? 'Create recurring cycle' : 'Create cycle' }}
    </VBtn>
  </form>
  <p v-if="error" role="alert" class="alert mb-4">{{ error }}</p>
  <section v-if="series.length" class="editor-panel mb-4">
    <h2>Recurring cycles</h2>
    <article v-for="row in series" :key="row.id" class="grid gap-2 border-t border-[var(--line)] py-3">
      <p><strong>{{ row.name_template }}</strong> · {{ row.paused ? 'Paused' : 'Scheduled' }}</p>
      <p class="text-sm">Next start · {{ row.next_start }}</p>
      <p v-if="row.error" class="text-sm text-red-700">{{ row.error }}</p>
      <form v-if="editing === row.id" class="grid gap-2" @submit.prevent="updateSeries(row, row.paused, editTemplate)">
        <div class="flex items-center gap-1">
          <label :for="'cycle-template-' + row.id">Cycle name template</label>
          <CycleTemplateHelp />
        </div>
        <VTextField :id="'cycle-template-' + row.id" v-model="editTemplate" required maxlength="240" variant="outlined" hide-details />
        <div class="flex gap-2">
          <VBtn type="submit" color="primary" :disabled="busy">Save template</VBtn>
          <VBtn variant="text" @click="editing = ''">Cancel</VBtn>
        </div>
      </form>
      <div v-else class="flex gap-2">
        <VBtn variant="outlined" :disabled="busy" @click="updateSeries(row, !row.paused)">{{ row.paused ? 'Resume' : 'Pause' }}</VBtn>
        <VBtn variant="text" @click="editing = row.id; editTemplate = row.name_template">Edit template</VBtn>
      </div>
    </article>
  </section>
  <section class="editor-panel">
    <h2>Company cycles</h2>
    <p v-if="loading" role="status">Loading cycles…</p>
    <p v-else-if="!cycles.length && !error">No goal cycles yet.</p>
    <ul v-else class="m-0 list-none p-0">
      <li v-for="cycle in cycles" :key="cycle.id" class="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--line)] py-3">
        <div>
          <p class="font-semibold">{{ cycle.name }}<span v-if="cycle.archived" class="text-slate-600"> · Archived</span></p>
          <p class="text-sm text-slate-600">{{ cycle.starts_on }} to {{ cycle.ends_on }}</p>
        </div>
        <div class="flex flex-wrap gap-1">
          <VBtn :href="base + '?cycle=' + cycle.id" variant="text">View goals</VBtn>
          <VBtn :href="base + '?cycle=' + cycle.id + '&view=closeout'" variant="text">Needs closeout</VBtn>
          <VBtn v-if="!cycle.archived" variant="outlined" :disabled="busy" @click="archive(cycle.id)">Archive</VBtn>
        </div>
      </li>
    </ul>
  </section>
</template>
