<script setup lang="ts">
import { VTextarea } from 'vuetify/components/VTextarea'
import { VTextField } from 'vuetify/components/VTextField'
import { VBtn } from 'vuetify/components/VBtn'
import FieldSelect from '../components/FieldSelect.vue'
import { computed, onMounted, ref } from 'vue'
import GoalHealthPanel from './GoalHealthPanel.vue'
import GoalCategoryPicker from './GoalCategoryPicker.vue'
import GoalMeasurementFields from './GoalMeasurementFields.vue'
import ProgressUpdaterPicker from './ProgressUpdaterPicker.vue'
import { fromMeasurement, measurement, newResult, type ResultDraft } from './goalMeasurement'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

type Detail = components['schemas']['GoalDetailDto']
type Options = components['schemas']['GoalCreateOptionsDto']
type Measurement = components['schemas']['MeasurementDto']
type Value = components['schemas']['ProgressValueDto']
const props = defineProps<{ companyId: string; goalId: string }>()
const path = { company_id: props.companyId, goal_id: props.goalId }
const base = '/companies/' + props.companyId + '/goals'
const url = base + '/' + props.goalId
const editing = new URLSearchParams(window.location.search).has('edit')
const detail = ref<Detail>()
const options = ref<Options>()
const loading = ref(true)
const saving = ref(false)
const error = ref('')
const pending = ref(false)
const classification = ref<components['schemas']['GoalClassificationDto'] | null>(null)
const closeOutcome = ref<components['schemas']['GoalOutcomeDto']>('achieved')
const closeNote = ref('')
const closing = ref(false)
const closeError = ref('')
const outcomes = {
  achieved: 'Achieved', partially_achieved: 'Partially achieved', missed: 'Missed', dropped: 'Dropped',
}
const cycle = ref('')
const cycles = ref<components['schemas']['GoalCycleDto'][] >([])
const title = ref('')

async function closeGoal() {
  if (saving.value) return
  saving.value = true
  closeError.value = ''
  try {
    const { response } = await apiClient.POST('/api/companies/{company_id}/goals/{goal_id}/closeout', {
      params: { path }, body: { outcome: closeOutcome.value, note: closeNote.value },
    })
    if (response.status === 409) closeError.value = 'Resolve pending changes before closing this goal, or reload if it was already closed.'
    else if (!response.ok) closeError.value = 'Could not close this goal.'
    else { closing.value = false; await load() }
  } catch {
    closeError.value = 'Could not close this goal.'
  } finally { saving.value = false }
}
const description = ref('')
const owner = ref('')
const start = ref('')
const end = ref('')
const parent = ref('')
const result = ref('')
type EditRow = ResultDraft & { savedId?: string; standalone: boolean; inUse: boolean }
const resultRows = ref<EditRow[]>([])
let rowSequence = 0
let originalResults = ''

function serializeResults() {
  return resultRows.value.map(row => ({
    id: row.savedId ?? null, title: row.standalone ? '' : row.title,
    standalone: row.standalone, measurement: measurement(row),
    updater_employee_ids: row.kind === 'rollup' ? [] : row.updaters,
  }))
}

function addResult() {
  const first = resultRows.value[0]
  if (first?.standalone) {
    first.standalone = false
    first.title = first.title || title.value
    return
  }
  resultRows.value.push({ ...newResult(++rowSequence), standalone: false, inUse: false })
}

function useStandalone() {
  const first = resultRows.value[0]
  if (resultRows.value.length === 1 && first && first.kind !== 'rollup') first.standalone = true
  else if (resultRows.value.every(row => !row.inUse)) {
    resultRows.value = [{ ...newResult(++rowSequence), standalone: true, inUse: false }]
  }
}

const types = ['individual', 'team', 'organization', 'company']

const owners = computed(() => options.value?.employees.filter(item => item.can_be_owner || item.id === detail.value?.owner_id) ?? [])
const parents = computed(() => {
  const item = detail.value
  if (!item) return []
  return options.value?.parents.filter(p => types.indexOf(p.goal_type) > types.indexOf(item.goal_type)
    && p.starts_on <= start.value && p.ends_on >= end.value) ?? []
})
const selectedParent = computed(() => parents.value.find(p => p.id === parent.value))

async function load() {
  loading.value = true
  error.value = ''
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/goals/{goal_id}', { params: { path } })
    if (!data) throw new Error()
    detail.value = data
    cycle.value = data.cycle_id ?? ''
    apiClient.GET('/api/companies/{company_id}/goal-cycles', { params: { path } })
      .then(({ data }) => { cycles.value = data ?? [] }).catch(() => {})
    if (editing && data.can_edit) {
      title.value = data.title
      classification.value = data.classification ?? null
      description.value = data.description
      owner.value = data.owner_id
      start.value = data.starts_on
      end.value = data.ends_on
      parent.value = data.alignment?.parent_goal_id ?? ''
      result.value = data.alignment?.parent_result_id ?? ''
      resultRows.value = data.results.map(row => ({
        ...fromMeasurement(++rowSequence, row.measurement), savedId: row.id, title: row.title,
        updaters: [...row.updater_employee_ids], standalone: row.standalone, inUse: row.in_use,
      }))
      originalResults = JSON.stringify(serializeResults())
      const response = await apiClient.GET('/api/companies/{company_id}/goals/creation-options', { params: { path: { company_id: props.companyId } } })
      if (!response.data) throw new Error()
      options.value = response.data
    }
  } catch {
    error.value = 'Could not load this goal. It may be unavailable for your account.'
  } finally { loading.value = false }
}

async function save() {
  const goal = detail.value
  if (!goal || saving.value) return
  saving.value = true
  error.value = ''
  try {
    const results = serializeResults()
    const { data, response, error: problem } = await apiClient.PUT('/api/companies/{company_id}/goals/{goal_id}', {
      params: { path },
      body: {
        results: JSON.stringify(results) === originalResults ? undefined : results,
        cycle_id: cycle.value || null,
        expected_version: goal.version, classification: classification.value, title: title.value, description: description.value,
        owner_id: owner.value, starts_on: start.value, ends_on: end.value,
        alignment: parent.value ? { parent_goal_id: parent.value, parent_result_id: result.value || null } : null,
      },
    })
    if (data?.status === 'updated') window.location.assign(url)
    else if (data?.status === 'pending_approval') pending.value = true
    else if (response.status === 409) error.value = 'This goal has changed. Reload the latest version before editing again.'
    else if (problem?.code === 'invalid_approval_policy') error.value = 'The approval policy has a stage without eligible approvers.'
    else if (problem?.code === 'invalid_category') error.value = 'Choose a category and subcategory that belong together.'
    else if (problem?.code === 'invalid_alignment') error.value = 'The dates must contain linked goals and recorded updates, and fit within the parent goal’s dates.'
    else if (problem?.code === 'result_in_use') error.value = 'A measurement with recorded progress must keep a compatible definition, and a result with history or linked goals cannot be removed.'
    else if (problem?.code === 'outside_period') error.value = 'The schedule or alignment cannot be changed after the goal ends.'
    else error.value = 'Could not save the goal. Check the details and your access.'
  } catch {
    error.value = 'Could not reach the server.'
  } finally { saving.value = false }
}

function target(measurement: Measurement | null | undefined) {
  if (!measurement) return 'Calculated rollup'
  if (measurement.type === 'date') return (measurement.direction === 'on_or_before' ? 'On or before ' : 'On or after ') + measurement.target
  if (measurement.type === 'boolean') return measurement.target ? 'Target: Yes' : 'Target: No'
  const suffix = measurement.kind.type === 'currency' ? ' ' + measurement.kind.code : measurement.kind.type === 'percentage' ? '%' : ''
  return measurement.baseline + ' → ' + measurement.target + suffix + (measurement.update_method === 'add_change' ? ' · Add change' : '')
}

function display(value: Value) {
  if (value.type === 'boolean') return value.value ? 'Yes' : 'No'
  if (value.type === 'money') return value.value + ' ' + value.currency
  return value.value
}

function percent(value: string | null | undefined) {
  return value == null ? '—' : Number(Number(value).toFixed(1)) + '%'
}

onMounted(load)
</script>

<template>
  <a class="breadcrumb" :href="editing ? url : base">← {{ editing ? 'Goal details' : 'Goals' }}</a>
  <p v-if="loading" role="status">Loading goal…</p>
  <p v-if="error" role="alert" class="alert mb-4">{{ error }}</p>
  <template v-if="detail && !loading">
    <div class="page-top">
      <h1 class="page-heading">{{ editing ? 'Edit goal' : detail.title }}</h1>
      <VBtn v-if="!editing && detail.can_edit" :href="url + '?edit'" color="primary" variant="flat">Edit goal</VBtn>
    </div>
    <template v-if="editing">
      <section v-if="pending" class="editor-panel">
        <p role="status">Goal changes submitted for approval.</p>
        <VBtn class="justify-self-start" :href="base + '/requests'" variant="outlined">View my requests</VBtn>
      </section>
      <p v-else-if="!detail.can_edit" role="alert">You don’t have access to edit this goal.</p>
      <form v-else-if="options" class="editor-panel max-w-3xl" @submit.prevent="save">
        <fieldset class="m-0 grid gap-4 border-0 p-0" :disabled="saving">
          <label>Goal name <VTextField v-model="title" required maxlength="120" variant="outlined" density="compact" hide-details /></label>
          <label>Description <VTextarea v-model="description" maxlength="4000" rows="3" variant="outlined" density="compact" hide-details /></label>
          <div class="grid gap-4 sm:grid-cols-2">
            <label>Owner
              <FieldSelect aria-label="Owner" v-model="owner" required>
                <option v-if="!owners.some(item => item.id === detail?.owner_id)" :value="detail.owner_id">{{ detail.owner_name }}</option>
                <option v-for="item in owners" :key="item.id" :value="item.id">{{ item.name }}</option>
              </FieldSelect>
            </label>
            <GoalCategoryPicker v-if="options.categories?.length" v-model="classification" :categories="options.categories" />
            <label>Goal cycle
              <FieldSelect v-model="cycle" aria-label="Goal cycle">
                <option value="">No cycle</option>
                <option v-if="cycle && !cycles.some(item => item.id === cycle)" :value="cycle">Current cycle</option>
                <option v-for="item in cycles.filter(item => !item.archived || item.id === detail?.cycle_id)" :key="item.id" :value="item.id">{{ item.name }}</option>
              </FieldSelect>
            </label>
            <label>Start date <VTextField v-model="start" type="date" required :readonly="detail.repeats" :max="end" variant="outlined" density="compact" hide-details /></label>
            <label>End date <VTextField v-model="end" type="date" required :readonly="detail.repeats" :min="start" variant="outlined" density="compact" hide-details /></label>
            <label v-if="detail.goal_type !== 'company'">Align to a goal
              <FieldSelect v-model="parent" @change="result = ''">
                <option value="">No alignment</option>
                <option v-if="parent && !selectedParent" :value="parent">{{ detail.parent_title || 'Current alignment' }}</option>
                <option v-for="item in parents" :key="item.id" :value="item.id">{{ item.title }}</option>
              </FieldSelect>
            </label>
            <label v-if="selectedParent?.results.length">Align to a key result
              <FieldSelect v-model="result">
                <option value="">Align to the goal</option>
                <option v-for="item in selectedParent.results" :key="item.id" :value="item.id">{{ item.title }}</option>
              </FieldSelect>
            </label>
          </div>
          <p v-if="detail.repeats" class="text-sm text-slate-600">Dates are set by the repeat schedule.</p>
          <section v-if="detail.can_edit_measurements" class="form-section">
            <h2>{{ resultRows[0]?.standalone ? 'Goal measurement' : 'Key results' }}</h2>
            <fieldset v-for="(row, index) in resultRows" :key="row.id" class="result-editor">
              <legend v-if="!row.standalone">Key result {{ index + 1 }}</legend>
              <label v-if="!row.standalone">Result name <VTextField v-model="row.title" required maxlength="120" variant="outlined" density="compact" hide-details /></label>
              <GoalMeasurementFields :result="row" :allow-rollup="!row.standalone" :lock-kind="row.inUse" />
              <ProgressUpdaterPicker v-if="row.kind !== 'rollup'" v-model="row.updaters" :employees="options.employees" :owner="owner" />
              <VBtn v-if="!row.standalone && !row.inUse && resultRows.length > 1" class="justify-self-start" type="button" @click="resultRows.splice(index, 1)" variant="outlined">Remove key result</VBtn>
              <p v-if="row.inUse" class="text-sm text-slate-600">The measurement type is fixed because this result has progress history or linked goals.</p>
            </fieldset>
            <div class="flex flex-wrap gap-2">
              <VBtn type="button" :disabled="resultRows.length >= 100" @click="addResult" variant="outlined">{{ resultRows[0]?.standalone ? 'Use key results' : 'Add key result' }}</VBtn>
              <VBtn v-if="!resultRows[0]?.standalone && (resultRows.every(row => !row.inUse) || (resultRows.length === 1 && resultRows[0]?.kind !== 'rollup'))" type="button" @click="useStandalone" variant="outlined">Use a single goal measurement</VBtn>
            </div>
          </section>
        </fieldset>
        <div class="form-actions">
          <VBtn :href="url" variant="outlined">Cancel</VBtn>
          <VBtn :disabled="saving" type="submit" color="primary" variant="flat">{{ saving ? 'Saving…' : 'Save changes' }}</VBtn>
        </div>
      </form>
    </template>
    <template v-else>
      <section v-if="detail.closeout" class="editor-panel mb-4">
        <h2>Goal outcome</h2>
        <p>{{ outcomes[detail.closeout.outcome as keyof typeof outcomes] }} · {{ detail.closeout.closed_at.slice(0, 10) }}</p>
        <p v-if="detail.closeout.note" class="whitespace-pre-wrap">{{ detail.closeout.note }}</p>
      </section>
      <section v-else-if="detail.can_edit" class="editor-panel mb-4">
        <VBtn v-if="!closing" class="justify-self-start" variant="outlined" @click="closing = true">Close goal</VBtn>
        <form v-else class="grid gap-3" @submit.prevent="closeGoal">
          <h2>Close goal</h2>
          <label>Outcome
            <FieldSelect v-model="closeOutcome" aria-label="Outcome">
              <option v-for="(label, key) in outcomes" :key="key" :value="key">{{ label }}</option>
            </FieldSelect>
          </label>
          <VTextarea v-model="closeNote" label="Closing note" :required="closeOutcome === 'dropped'" maxlength="4000" rows="2" variant="outlined" hide-details />
          <p v-if="closeError" role="alert">{{ closeError }}</p>
          <div class="flex gap-2">
            <VBtn type="submit" color="primary" :loading="saving">Record outcome</VBtn>
            <VBtn variant="text" :disabled="saving" @click="closing = false">Cancel</VBtn>
          </div>
        </form>
      </section>
      <section class="editor-panel mb-4">
        <dl class="m-0 grid gap-4 text-sm sm:grid-cols-3">
          <div><dt class="text-slate-600">Owner</dt><dd class="m-0 font-semibold">{{ detail.owner_name }}</dd></div>
          <div><dt class="text-slate-600">Goal type</dt><dd class="m-0 font-semibold capitalize">{{ detail.goal_type }}</dd></div>
          <div><dt class="text-slate-600">Approved progress</dt><dd class="m-0 font-semibold">{{ percent(detail.progress) }}</dd></div>
          <div><dt class="text-slate-600">Period</dt><dd class="m-0">{{ detail.starts_on }} to {{ detail.ends_on }}</dd></div>
          <div v-if="cycles.some(item => item.id === detail?.cycle_id)"><dt class="text-slate-600">Goal cycle</dt><dd class="m-0">{{ cycles.find(item => item.id === detail?.cycle_id)?.name }}</dd></div>
          <div v-if="detail.category_name"><dt class="text-slate-600">Category</dt><dd class="m-0">{{ detail.category_name }}<span v-if="detail.subcategory_name"> › {{ detail.subcategory_name }}</span></dd></div>
          <div v-if="detail.alignment"><dt class="text-slate-600">Alignment</dt><dd class="m-0"><a :href="base + '/' + detail.alignment.parent_goal_id">{{ detail.parent_title }}</a><span v-if="detail.parent_result_title"> › {{ detail.parent_result_title }}</span></dd></div>
        </dl>
        <p v-if="detail.description" class="whitespace-pre-wrap">{{ detail.description }}</p>
      </section>
      <section v-if="detail.legacy_measurement" class="editor-panel mb-4">
        <h2>Imported measurement</h2>
        <dl class="m-0 grid gap-3 sm:grid-cols-2">
          <div><dt>Approved target</dt><dd>{{ detail.legacy_measurement.target }} {{ detail.legacy_measurement.unit }}</dd></div>
          <div><dt>Last actual</dt><dd>{{ detail.legacy_measurement.actual == null ? 'No check-ins' : detail.legacy_measurement.actual + ' ' + detail.legacy_measurement.unit }}</dd></div>
        </dl>
        <p v-if="!detail.results.some(result => result.measurement)">Scoring requires a baseline and direction.</p>
      </section>
      <GoalHealthPanel :detail="detail" :company-id="companyId" :goal-id="goalId" @saved="load" />
      <section v-if="detail.results.length && (!detail.legacy_measurement || detail.results.some(result => result.measurement))" class="editor-panel mb-4">
        <h2>{{ detail.results.some(result => result.standalone) ? 'Goal measurement' : 'Key results' }}</h2>
        <ul class="m-0 list-none p-0">
          <li v-for="(result, index) in detail.results" :key="index" class="flex flex-wrap justify-between gap-2 border-t border-[var(--line)] py-2 text-sm">
            <div><p v-if="!result.standalone" class="font-semibold">{{ result.title }}</p><p class="text-slate-600">{{ result.from_children ? 'Calculated from aligned goals' : target(result.measurement) }}</p></div>
            <span class="font-semibold">{{ result.measurement?.type === 'boolean' && !result.from_children && Number(result.progress) === 100
              ? 'Target met' : percent(result.progress) }}</span>
          </li>
        </ul>
      </section>
      <section class="editor-panel">
        <h2>Recent progress updates</h2>
        <p v-if="!detail.history.length" class="text-sm text-slate-600">No progress updates yet.</p>
        <ul v-else class="m-0 list-none p-0">
          <li v-for="(item, index) in detail.history" :key="index" class="border-t border-[var(--line)] py-2 text-sm">
            <p><strong>{{ item.title }}</strong> · {{ display(item.value) }}<span v-if="item.change"> (change {{ display(item.change) }})</span> · {{ item.effective_date }}</p>
            <p v-if="item.note" class="whitespace-pre-wrap text-slate-600">{{ item.note }}</p>
          </li>
        </ul>
      </section>
    </template>
  </template>
</template>
