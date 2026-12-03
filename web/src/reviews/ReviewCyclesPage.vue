<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { VCheckbox } from 'vuetify/components/VCheckbox'
import CycleTemplateHelp from '../goals/CycleTemplateHelp.vue'
import { VBtn } from 'vuetify/components/VBtn'
import { VSelect } from 'vuetify/components/VSelect'
import { VTextField } from 'vuetify/components/VTextField'
import type { components } from '../api/schema'
import { apiClient } from '../api/client'
import ReviewResults from './ReviewResults.vue'
import ReviewPeriodTasks from './ReviewPeriodTasks.vue'
import ReviewLaunchPreview from './ReviewLaunchPreview.vue'
import ReviewPeriodRoleCards from './ReviewPeriodRoleCards.vue'
import { copy, move, roles } from './reviewTemplates'

type Cycle = components['schemas']['CycleRowDto']
type Period = components['schemas']['PeriodRowDto']
type Stage = components['schemas']['ReviewStageDto']
type Repeat = components['schemas']['PeriodRepeatDto']
type Series = components['schemas']['ReviewPeriodSeriesDto']
const props = defineProps<{ companyId: string }>()
const path = { company_id: props.companyId }
const options = ref<components['schemas']['CycleOptionsDto']>()
const cycles = ref<Cycle[]>([])
const periods = ref<Period[]>([])
const selected = ref<Cycle>()
const previewPeriod = ref('')
const taskPeriod = ref('')
const resultPeriod = ref('')
const cycle = ref<Cycle>()
const period = ref<Period>()
const busy = ref(false)
const loading = ref(false)
const error = ref('')
const notice = ref('')
const cyclePage = ref(0)
const periodPage = ref(0)
const moreCycles = ref(false)
const morePeriods = ref(false)
const repeatPeriod = ref(false)
const repeatMonths = ref(3)
const days = ref('90')
const lead = ref('1')
const nameTemplate = ref('Q{start_quarter} {start_year} Review')
const preview = ref<components['schemas']['ReviewPeriodPreviewDto'][]>([])
const series = ref<Series[]>([])
const editingSeries = ref('')
const seriesName = ref('')
const cadences = [
  { title: 'Monthly', value: 1 }, { title: 'Quarterly', value: 3 },
  { title: 'Every six months', value: 6 }, { title: 'Yearly', value: 12 }, { title: 'Custom interval', value: 0 },
]
const repeat = computed<Repeat | undefined>(() => repeatPeriod.value ? {
  months: repeatMonths.value, interval_days: repeatMonths.value === 0 ? Number(days.value) : 0,
  name_template: nameTemplate.value.trim(), lead_days: Number(lead.value),
} : undefined)
watch([period, repeat], () => { preview.value = [] }, { deep: true })
const stageRoles = computed(() => roles.filter(role => period.value?.data.config.roles.some(choice => choice.role === role.value)))
const orders = [{ title: 'Parallel', value: 'parallel' }, { title: 'In order', value: 'in_order' }] as const
const emptyStage = (): Stage => ({ opens_on: '', due_on: '', roles: [] })

function failure(status: number, issues?: components['schemas']['FieldIssue'][]) {
  error.value = issues?.map(issue => issue.message).join(' ') ||
    (status === 409 ? 'This name is in use or the record has changed. Reload and try again.' : 'Could not save the changes.')
}
async function loadCycles() {
  loading.value = true
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/review-cycles', {
      params: { path, query: { offset: cyclePage.value * 50 } },
    })
    if (!data) throw new Error()
    cycles.value = data.items
    moreCycles.value = data.has_more
  } catch { error.value = 'Could not load review cycles.' }
  finally { loading.value = false }
}
async function loadPeriods() {
  if (!selected.value) return
  loading.value = true
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/review-cycles/{cycle_id}/periods', {
      params: { path: { ...path, cycle_id: selected.value.id }, query: { offset: periodPage.value * 50 } },
    })
    if (!data) throw new Error()
    periods.value = data.items
    morePeriods.value = data.has_more
  } catch { error.value = 'Could not load review periods.' }
  finally { loading.value = false }
}
function openCycle(row: Cycle) {
  selected.value = row
  cycle.value = undefined
  period.value = undefined
  periodPage.value = 0
  notice.value = error.value = ''
  series.value = []
  void loadPeriods()
  void loadSeries(row.id)
}
function editCycle(row?: Cycle) {
  cycle.value = row ? copy(row) : { id: '', revision: 0, data: { name: '', defaults: { employees: [] } } }
  period.value = undefined
  error.value = notice.value = ''
}
function editPeriod(row?: Period, duplicate = false) {
  const active = selected.value
  if (!active) return
  cycle.value = undefined
  repeatPeriod.value = false
  repeatMonths.value = 3
  lead.value = '1'
  days.value = '90'
  nameTemplate.value = 'Q{start_quarter} {start_year} Review'
  period.value = row ? copy(row) : {
    id: '', revision: 0, state: 'draft',
    data: { name: '', evaluation_start: '', evaluation_end: '', config: { employees: [...active.data.defaults.employees], roles: [], order: 'parallel', stages: [emptyStage()] } },
  }
  const config = period.value.data.config
  config.role_settings ??= config.roles.map(choice => {
    const stage = config.stages.find(item => item.roles.includes(choice.role))
    return { role: choice.role, opens_on: stage?.opens_on ?? '', due_on: stage?.due_on ?? '',
      goal_mode: 'off', goal_cycle_id: null, goal_weight: null, role_weight: null }
  })
  for (const row of config.role_settings) {
    if (row.goal_mode !== 'off') row.goal_cycle_id ??= config.goal_cycle_id
  }
  config.goal_cycle_id = null
  if (duplicate) {
    period.value.id = ''
    period.value.revision = 0
    period.value.state = 'draft'
    period.value.data.name = ''
  }
  error.value = notice.value = ''
}
function changeOrder(order: Period['data']['config']['order']) {
  if (!period.value) return
  const config = period.value.data.config
  config.order = order
  if (order === 'parallel' && config.stages.length !== 1) {
    config.stages = [config.stages[0] ?? emptyStage()]
  }
}
async function saveCycle() {
  if (!cycle.value || busy.value) return
  const record = cycle.value
  busy.value = true
  error.value = notice.value = ''
  try {
    const body = { data: record.data, revision: record.revision || undefined }
    const { response, error: detail } = record.id
      ? await apiClient.PUT('/api/companies/{company_id}/review-cycles/{cycle_id}', { params: { path: { ...path, cycle_id: record.id } }, body })
      : await apiClient.POST('/api/companies/{company_id}/review-cycles', { params: { path }, body })
    if (!response.ok) { failure(response.status, detail); return }
    cycle.value = undefined
    if (selected.value?.id === record.id) selected.value = { ...record, revision: record.revision + 1 }
    await loadCycles()
    notice.value = 'Cycle saved.'
  } catch { error.value = 'Could not save the review cycle.' }
  finally { busy.value = false }
}
function periodBody(record: Period) {
  const config = record.data.config
  const enabled = config.roles.map(choice => choice.role)
  const windows = config.role_settings ?? []
  const groups = config.order === 'parallel' ? (enabled.length ? [enabled] : [])
    : config.stages.map(stage => stage.roles.filter(role => enabled.includes(role)))
  const stages = groups.map(roles => {
    const selected = windows.filter(row => roles.includes(row.role))
    const opens_on = selected.map(row => row.opens_on).sort()[0] ?? ''
    const due_on = selected.map(row => row.due_on).sort().at(-1) ?? ''
    return { roles, opens_on, due_on }
  })
  return { data: { ...copy(record.data), config: { ...copy(config), stages } },
    revision: record.revision || undefined, repeat: record.id ? undefined : repeat.value }
}
async function previewRepeat() {
  if (!period.value || !repeat.value || busy.value) return
  const body = periodBody(period.value)
  busy.value = true
  error.value = ''
  try {
    const { data, response, error: detail } = await apiClient.POST('/api/companies/{company_id}/review-cycles/repeat-preview', { params: { path }, body })
    if (data && period.value && JSON.stringify(body) === JSON.stringify(periodBody(period.value))) preview.value = data
    else if (!data) failure(response.status, detail)
  } catch { error.value = 'Could not preview the repeat schedule.' }
  finally { busy.value = false }
}
async function loadSeries(cycleId: string) {
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/review-cycles/{cycle_id}/period-series', {
      params: { path: { ...path, cycle_id: cycleId } },
    })
    if (selected.value?.id !== cycleId) return
    if (!data) throw new Error()
    series.value = data
  } catch { error.value = 'Could not load repeat schedules.' }
}
async function updateSeries(row: Series, paused: boolean, template = row.repeat.name_template) {
  if (!selected.value || busy.value) return
  const cycleId = selected.value.id
  busy.value = true
  error.value = notice.value = ''
  try {
    const { response, error: detail } = await apiClient.PUT('/api/companies/{company_id}/review-cycles/{cycle_id}/period-series/{series_id}', {
      params: { path: { ...path, cycle_id: cycleId, series_id: row.id } },
      body: { paused, name_template: template },
    })
    if (!response.ok) { failure(response.status, detail); return }
    editingSeries.value = ''
    await loadSeries(cycleId)
    notice.value = 'Repeat schedule updated.'
  } catch { error.value = 'Could not update the repeat schedule.' }
  finally { busy.value = false }
}
function setCadence(months: number) {
  repeatMonths.value = months
  nameTemplate.value = months === 1 ? '{start_month} {start_year} Review'
    : months === 3 ? 'Q{start_quarter} {start_year} Review'
      : months === 6 ? 'H{start_half} {start_year} Review'
        : months === 12 ? '{start_year} Annual Review' : '{start_date} to {end_date} Review'
}
async function savePeriod() {
  if (!selected.value || !period.value || busy.value) return
  const record = period.value
  const body = periodBody(record)
  const cyclePath = { ...path, cycle_id: selected.value.id }
  busy.value = true
  error.value = notice.value = ''
  try {
    const { response, error: detail } = record.id
      ? await apiClient.PUT('/api/companies/{company_id}/review-cycles/{cycle_id}/periods/{period_id}', {
        params: { path: { ...cyclePath, period_id: record.id } }, body,
      })
      : await apiClient.POST('/api/companies/{company_id}/review-cycles/{cycle_id}/periods', { params: { path: cyclePath }, body })
    if (!response.ok) { failure(response.status, detail); return }
    period.value = undefined
    await Promise.all([loadPeriods(), loadSeries(cyclePath.cycle_id)])
    notice.value = 'Period draft saved.'
  } catch { error.value = 'Could not save the review period.' }
  finally { busy.value = false }
}
async function periodLaunched(id: string) {
  previewPeriod.value = ''
  taskPeriod.value = id
  await loadPeriods()
  notice.value = 'Review period launched.'
}
onMounted(async () => {
  await Promise.all([loadCycles(), apiClient.GET('/api/companies/{company_id}/review-cycles/options', { params: { path } })
    .then(({ data }) => { if (!data) throw new Error(); options.value = data })
    .catch(() => { error.value = 'Could not load employees and published templates.' })])
})
</script>

<template>
  <div class="page-top">
    <h1 class="page-heading">{{ selected?.data.name ?? 'Review cycles' }}</h1>
    <VBtn v-if="selected" variant="outlined" @click="selected = undefined; cycle = undefined; period = undefined">All cycles</VBtn>
    <VBtn v-else color="primary" :disabled="!options || !!cycle" @click="editCycle()">Create cycle</VBtn>
  </div>
  <p v-if="error" class="alert mb-4" role="alert">{{ error }}</p>
  <p v-if="notice" class="mb-3" role="status">{{ notice }}</p>
  <form v-if="cycle && options" class="editor-panel mb-4" @submit.prevent="saveCycle">
    <h2>{{ cycle.id ? 'Edit cycle defaults' : 'New review cycle' }}</h2>
    <VTextField v-model="cycle.data.name" label="Cycle name" required maxlength="120" variant="outlined" hide-details />
    <VSelect v-model="cycle.data.defaults.employees" label="Default employee roster" :items="options.employees" item-title="name" item-value="id"
      multiple chips closable-chips variant="outlined" hide-details />
    <div class="flex gap-2">
      <VBtn type="submit" color="primary" :loading="busy">Save cycle</VBtn>
      <VBtn variant="text" :disabled="busy" @click="cycle = undefined">Cancel</VBtn>
    </div>
  </form>
  <template v-if="selected">
    <div v-if="!cycle && !period" class="mb-4 flex flex-wrap gap-2">
      <VBtn color="primary" :disabled="!options" @click="editPeriod()">Create period</VBtn>
      <VBtn variant="outlined" :disabled="!options" @click="editCycle(selected)">Edit cycle defaults</VBtn>
    </div>
    <form v-if="period && options" class="editor-panel mb-4" @submit.prevent="savePeriod">
      <h2>{{ period.id ? 'Edit period draft' : 'New review period' }}</h2>
      <VCheckbox v-if="!period.id" v-model="repeatPeriod" label="Repeat period" hide-details />
      <VTextField v-if="!repeatPeriod" v-model="period.data.name" label="Period name" required maxlength="120" variant="outlined" hide-details />
      <div class="grid gap-3 sm:grid-cols-2">
        <VTextField v-model="period.data.evaluation_start" label="Evaluation start" type="date" required variant="outlined" hide-details />
        <VTextField v-model="period.data.evaluation_end" label="Evaluation end" type="date" required :min="period.data.evaluation_start || undefined" variant="outlined" hide-details />
      </div>
      <VSelect v-model="period.data.config.employees" label="Employees being reviewed" :items="options.employees" item-title="name" item-value="id"
        multiple chips closable-chips variant="outlined" hide-details />
      <ReviewPeriodRoleCards v-model="period.data.config" :options="options" />
      <VSelect :model-value="period.data.config.order" label="Submission order" :items="orders" variant="outlined" hide-details @update:model-value="changeOrder" />
      <section v-if="stageRoles.length && period.data.config.order === 'in_order'" class="grid gap-3" aria-label="Submission stages">
        <article v-for="(stage,index) in period.data.config.stages" :key="index" class="grid gap-3 rounded-lg border border-[var(--line)] p-3">
          <h3 class="m-0">Stage {{ index + 1 }}</h3>
          <VSelect v-model="stage.roles" label="Roles in this stage" :items="stageRoles" multiple chips variant="outlined" hide-details />
          <div class="flex flex-wrap gap-2">
            <VBtn variant="text" size="small" :disabled="index === 0" @click="move(period.data.config.stages,index,-1)">Move up</VBtn>
            <VBtn variant="text" size="small" :disabled="index === period.data.config.stages.length - 1" @click="move(period.data.config.stages,index,1)">Move down</VBtn>
            <VBtn variant="text" size="small" @click="period.data.config.stages.splice(index,1)">Remove stage</VBtn>
          </div>
        </article>
        <VBtn variant="outlined" class="justify-self-start"
          :disabled="period.data.config.stages.length >= 4" @click="period.data.config.stages.push(emptyStage())">Add stage</VBtn>
      </section>
      <section v-if="repeatPeriod" class="grid gap-3 rounded-lg border border-[var(--line)] p-3">
        <h3 class="m-0">Repeat schedule</h3>
        <div class="grid gap-3 sm:grid-cols-2">
          <VSelect :model-value="repeatMonths" label="Repeat every" :items="cadences" variant="outlined" hide-details @update:model-value="setCadence" />
          <VTextField v-if="repeatMonths === 0" v-model="days" label="Interval in days" type="number" min="1" max="3650" required variant="outlined" hide-details />
          <VTextField v-model="lead" label="Days before the first activity to create the draft" type="number" min="0" max="365" required variant="outlined" hide-details />
        </div>
        <div>
          <div class="flex items-center gap-1"><label for="period-name-template">Period name template</label><CycleTemplateHelp /></div>
          <VTextField id="period-name-template" v-model="nameTemplate" aria-label="Period name template" required maxlength="240" variant="outlined" hide-details />
        </div>
        <VBtn type="button" class="justify-self-start" variant="outlined" :disabled="busy" @click="previewRepeat">Preview schedule</VBtn>
        <ol v-if="preview.length" class="m-0 grid gap-2 pl-5" aria-label="First period and next three occurrences">
          <li v-for="(row, index) in preview" :key="row.period.evaluation_start">
            <strong>{{ row.period.name }}</strong> · {{ row.period.evaluation_start }} to {{ row.period.evaluation_end }}
            <p class="text-sm">{{ index === 0 ? 'First draft saved now' : 'Draft generated on ' + row.generate_on }}</p>
            <p v-if="row.period.config.peer_nomination" class="text-sm">
              Peer nominations · {{ row.period.config.peer_nomination.opens_on }} to {{ row.period.config.peer_nomination.closes_on }}
              · Approve by {{ row.period.config.peer_nomination.approve_by }}
            </p>
            <p v-for="window in row.period.config.role_settings" :key="window.role" class="text-sm">
              {{ roles.find(role => role.value === window.role)?.title }} · {{ window.opens_on }} to {{ window.due_on }}
            </p>
          </li>
        </ol>
      </section>
      <div class="flex gap-2">
        <VBtn type="submit" color="primary" :loading="busy">Save period draft</VBtn>
        <VBtn variant="text" :disabled="busy" @click="period = undefined">Cancel</VBtn>
      </div>
    </form>
    <section v-if="series.length" class="editor-panel mb-4">
      <h2>Repeat schedules</h2>
      <article v-for="row in series" :key="row.id" class="grid gap-2 border-t border-[var(--line)] py-2">
        <p><strong>{{ row.repeat.name_template }}</strong> · {{ row.paused ? 'Paused' : 'Scheduled' }}</p>
        <p class="text-sm">Next draft · {{ row.next_generation }}</p>
        <p v-if="row.error" class="text-sm text-red-700">{{ row.error }}</p>
        <form v-if="editingSeries === row.id" class="grid gap-2" @submit.prevent="updateSeries(row, row.paused, seriesName)">
          <VTextField v-model="seriesName" label="Period name template" maxlength="240" required variant="outlined" hide-details />
          <div class="flex gap-2">
            <VBtn type="submit" color="primary" :disabled="busy">Save template</VBtn>
            <VBtn variant="text" @click="editingSeries = ''">Cancel</VBtn>
          </div>
        </form>
        <div v-else class="flex gap-2">
          <VBtn variant="outlined" :disabled="busy" @click="updateSeries(row, !row.paused)">{{ row.paused ? 'Resume' : 'Pause' }}</VBtn>
          <VBtn variant="text" @click="editingSeries = row.id; seriesName = row.repeat.name_template">Edit name template</VBtn>
        </div>
      </article>
    </section>
    <section class="editor-panel">
      <h2>Review periods</h2>
      <p v-if="loading" role="status">Loading periods…</p>
      <p v-else-if="!periods.length">No review periods yet.</p>
      <div v-for="row in periods" :key="row.id" class="flex flex-wrap items-center justify-between gap-3 border-t border-[var(--line)] pt-2">
        <div><p class="font-semibold">{{ row.data.name }}</p><p class="text-sm text-slate-600">{{ row.data.evaluation_start }} to {{ row.data.evaluation_end }} · {{ row.state }}</p></div>
        <div class="flex gap-2">
          <VBtn v-if="row.state === 'draft' && options" variant="outlined" :aria-expanded="previewPeriod === row.id"
            @click="previewPeriod = previewPeriod === row.id ? '' : row.id">Reviewers and preview</VBtn>
          <VBtn v-if="row.state === 'open' && options" variant="outlined" :aria-expanded="taskPeriod === row.id"
            @click="taskPeriod = taskPeriod === row.id ? '' : row.id">Review tasks</VBtn>
          <VBtn v-if="row.state !== 'draft'" variant="outlined" :aria-expanded="resultPeriod === row.id"
            @click="resultPeriod = resultPeriod === row.id ? '' : row.id">Review results</VBtn>
          <VBtn v-if="row.state === 'draft'" variant="text" @click="editPeriod(row)">Edit draft</VBtn>
          <VBtn variant="text" @click="editPeriod(row, true)">Copy setup</VBtn>
        </div>
        <ReviewLaunchPreview v-if="previewPeriod === row.id && options && row.state === 'draft'" :key="row.id + ':' + row.revision"
          :company-id="companyId" :period-id="row.id" :employees="options.employees" @launched="periodLaunched(row.id)" />
        <ReviewResults v-if="resultPeriod === row.id && row.state !== 'draft'" :key="row.id + ':results'"
          :company-id="companyId" :period-id="row.id" />
        <ReviewPeriodTasks v-if="taskPeriod === row.id && options && row.state === 'open'" :key="row.id"
          :company-id="companyId" :period-id="row.id" :employees="options.employees" />
      </div>
      <div v-if="periodPage || morePeriods" class="flex justify-end gap-2">
        <VBtn variant="outlined" :disabled="!periodPage || loading" @click="periodPage--; loadPeriods()">Previous</VBtn>
        <VBtn variant="outlined" :disabled="!morePeriods || loading" @click="periodPage++; loadPeriods()">Next</VBtn>
      </div>
    </section>
  </template>
  <section v-else class="editor-panel">
    <p v-if="loading" role="status">Loading cycles…</p>
    <p v-else-if="!cycles.length">No review cycles yet.</p>
    <div v-for="row in cycles" :key="row.id" class="flex flex-wrap items-center justify-between gap-3 border-t border-[var(--line)] pt-2">
      <div><p class="font-semibold">{{ row.data.name }}</p><p class="text-sm text-slate-600">{{ row.data.defaults.employees.length }} employees in default roster</p></div>
      <VBtn variant="text" @click="openCycle(row)">Open cycle</VBtn>
    </div>
    <div v-if="cyclePage || moreCycles" class="flex justify-end gap-2">
      <VBtn variant="outlined" :disabled="!cyclePage || loading" @click="cyclePage--; loadCycles()">Previous</VBtn>
      <VBtn variant="outlined" :disabled="!moreCycles || loading" @click="cyclePage++; loadCycles()">Next</VBtn>
    </div>
  </section>
</template>
