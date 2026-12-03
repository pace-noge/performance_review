<script setup lang="ts">
import { VTextarea } from 'vuetify/components/VTextarea'
import { VTextField } from 'vuetify/components/VTextField'
import { VBtn } from 'vuetify/components/VBtn'
import { VForm } from 'vuetify/components/VForm'
import { VAutocomplete } from 'vuetify/components/VAutocomplete'
import { VSelect } from 'vuetify/components/VSelect'
import { requiredField } from './goalFormRules'
import { computed, onMounted, ref, watch } from 'vue'
import ProgressUpdaterPicker from './ProgressUpdaterPicker.vue'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'
import GoalCategoryPicker from './GoalCategoryPicker.vue'
import GoalMeasurementFields from './GoalMeasurementFields.vue'
import { fromMeasurement, measurement, newResult, type ResultDraft } from './goalMeasurement'

type GoalType = components['schemas']['GoalTypeDto']
type Input = components['schemas']['GoalCreateInput']
type Options = components['schemas']['GoalCreateOptionsDto']

const props = defineProps<{ companyId: string; companyAdmin?: boolean }>()
const path = { company_id: props.companyId }
const options = ref<Options>()
const cycle = ref('')
const cycles = ref<components['schemas']['GoalCycleDto'][] >([])
onMounted(async () => {
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/goal-cycles', { params: { path } })
    cycles.value = data?.filter(cycle => !cycle.archived) ?? []
  } catch { /* Goals can still be created without a cycle. */ }
})
function suggestCycleDates(id: string) {
  const selected = cycles.value.find(item => item.id === id)
  if (selected) {
    start.value = selected.starts_on
    end.value = selected.ends_on
  }
}
const types: GoalType[] = ['individual', 'team', 'organization', 'company']
const goalTypes = types.map(type => ({ title: type[0]?.toUpperCase() + type.slice(1), value: type }))
const repeatOptions = [
  { title: 'Does not repeat', value: '' }, { title: 'Custom duration', value: 'custom' },
  { title: 'Daily', value: 'daily' }, { title: 'Monthly', value: 'monthly' },
  { title: 'Every six months', value: 'semiannual' }, { title: 'Yearly', value: 'yearly' },
] as const
const classification = ref<components['schemas']['GoalClassificationDto'] | null>(null)
const title = ref('')
const description = ref('')
const goalType = ref<GoalType>('individual')
const owner = ref('')
type BulkDraft = components['schemas']['BulkDraftDto']
const goalsPath = '/companies/' + props.companyId + '/goals'
const batchId = ref(props.companyAdmin ? new URLSearchParams(window.location.search).get('batch') ?? '' : '')
const revision = ref('')
const form = ref<InstanceType<typeof VForm>>()
const selectedOwners = ref<string[]>([])
const recipientSettings = ref<BulkDraft['recipients']>([])
const sharedReviewer = ref<string | null>(null)
const draftSaved = ref(false)
const multipleOwnerField = computed(() => !!props.companyAdmin && goalType.value === 'individual')
const bulk = computed(() => multipleOwnerField.value && (selectedOwners.value.length > 1 || !!batchId.value))
const people = computed(() => options.value?.employees ?? [])
function selectOwners(ids: string[]) {
  selectedOwners.value = ids
  owner.value = ids[0] ?? ''
  const previous = new Map(recipientSettings.value.map(row => [row.employee_id, row]))
  recipientSettings.value = ids.map(id => previous.get(id) ?? {
    employee_id: id, target_override: null, reviewer_override_id: null, updater_ids: null,
  })
}
function updaterIds(row: BulkDraft['recipients'][number]) {
  return row.updater_ids ?? [row.employee_id, ...standalone.value.updaters.filter(id => id !== row.employee_id)]
}
const start = ref('')
const end = ref('')
const parentId = ref('')
const parentResultId = ref('')
const repeat = ref<components['schemas']['GoalRepeatDto'] | ''>('')
const results = ref<ResultDraft[]>([])
const standalone = ref<ResultDraft>(newResult(0))
const resultEditors = computed(() => results.value.length ? results.value : [standalone.value])
const fixedDuration = computed(() => repeat.value !== '' && repeat.value !== 'custom')
const nextStart = computed(() => {
  if (!repeat.value || !start.value || (!fixedDuration.value && !end.value)) return ''
  const date = new Date((fixedDuration.value ? start.value : end.value) + 'T00:00:00Z')
  if (Number.isNaN(date.getTime())) return ''
  if (repeat.value === 'custom' || repeat.value === 'daily') date.setUTCDate(date.getUTCDate() + 1)
  else {
    const anchor = date.getUTCDate()
    const months = repeat.value === 'monthly' ? 1 : repeat.value === 'semiannual' ? 6 : 12
    date.setUTCDate(1)
    date.setUTCMonth(date.getUTCMonth() + months + 1, 0)
    date.setUTCDate(Math.min(anchor, date.getUTCDate()))
  }
  return date.toISOString().slice(0, 10)
})
watch([fixedDuration, nextStart], ([fixed, next]) => {
  if (fixed && next) {
    const boundary = new Date(next + 'T00:00:00Z')
    boundary.setUTCDate(boundary.getUTCDate() - 1)
    end.value = boundary.toISOString().slice(0, 10)
  }
})
const loading = ref(true)
const busy = ref(false)
const error = ref('')
const outcome = ref<components['schemas']['GoalCreateResponse']>()
let resultId = 0

const owners = computed(() => options.value?.employees.filter(employee => employee.can_be_owner) ?? [])
const parents = computed(() => (options.value?.parents ?? []).filter(parent =>
  types.indexOf(parent.goal_type) > types.indexOf(goalType.value)
  && start.value && end.value && parent.starts_on <= start.value && parent.ends_on >= end.value,
))
const parent = computed(() => parents.value.find(item => item.id === parentId.value))
watch(parents, items => {
  if (!items.some(item => item.id === parentId.value)) parentId.value = ''
})
watch(goalType, type => {
  if (type === 'individual' && owner.value !== selectedOwners.value[0]) selectOwners(owner.value ? [owner.value] : [])
})
watch(parentId, () => { parentResultId.value = '' }, { flush: 'sync' })

async function load() {
  loading.value = true
  error.value = ''
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/goals/creation-options', { params: { path } })
    if (!data) throw new Error()
    options.value = data
    if (owners.value.some(employee => employee.id === data.employee_id)) owner.value = data.employee_id ?? ''
    else if (owners.value.length === 1) owner.value = owners.value[0]?.id ?? ''
    selectOwners(owner.value ? [owner.value] : [])
    if (batchId.value) {
      const { data: saved } = await apiClient.GET('/api/companies/{company_id}/goals/assignments/{batch_id}', {
        params: { path: { ...path, batch_id: batchId.value } },
      })
      if (!saved) throw new Error('Could not load the assignment draft.')
      if (saved.submitted) {
        window.location.replace(goalsPath + '/assignments?batch=' + batchId.value)
        return
      }
      const draft = saved.draft
      revision.value = saved.version.revision
      title.value = draft.title
      description.value = draft.description
      start.value = draft.starts_on
      end.value = draft.ends_on
      cycle.value = draft.cycle_id ?? ''
      parentId.value = draft.alignment?.parent_goal_id ?? ''
      parentResultId.value = draft.alignment?.parent_result_id ?? ''
      standalone.value = fromMeasurement(0, draft.measurement)
      sharedReviewer.value = draft.reviewer_id ?? null
      selectOwners(draft.recipients.map(row => row.employee_id))
      recipientSettings.value = draft.recipients
    }
  } catch (cause) {
    options.value = undefined
    error.value = cause instanceof Error && cause.message ? cause.message : 'Could not load goal creation options.'
  } finally {
    loading.value = false
  }
}

function addResult() {
  results.value.push(newResult(++resultId))
}

const messages: Record<string, string> = {
  invalid_goal: 'Check the goal details and enter decimal numbers without separators.',
  invalid_category: 'Choose a category and subcategory that belong together.',
  invalid_alignment: 'Choose a higher-level goal whose dates contain this goal’s dates.',
  invalid_measurement_or_dates: 'Check the dates, measurement ranges, and whether targets match the selected direction.',
  outside_period: 'The end date must be today or later.',
  invalid_approval_policy: 'The approval policy has a stage without eligible approvers. Contact your administrator.',
  not_found: 'An employee or goal is no longer available. Reload the page and select it again.',
  forbidden: 'Your account cannot create this goal for the selected owner.',
}

async function saveBulk(body: Input, draftOnly: boolean) {
  if (body.measurement?.type !== 'numeric' || body.results.length || body.repeat || body.classification) {
    throw new Error('A Goal for multiple employees needs one numeric measurement. Clear any key results, recurrence, or category before submitting.')
  }
  const draft: BulkDraft = {
    title: body.title, description: body.description, starts_on: body.starts_on, ends_on: body.ends_on,
    cycle_id: body.cycle_id, alignment: body.alignment, measurement: body.measurement, reviewer_id: sharedReviewer.value,
    recipients: recipientSettings.value.map(row => ({
      ...row, target_override: row.target_override?.trim() || null, updater_ids: updaterIds(row),
    })),
  }
  const result = batchId.value
    ? await apiClient.PUT('/api/companies/{company_id}/goals/assignments/{batch_id}', {
      params: { path: { ...path, batch_id: batchId.value } }, body: { draft, expected_revision: revision.value },
    })
    : await apiClient.POST('/api/companies/{company_id}/goals/assignments', { params: { path }, body: draft })
  if (!result.data) throw new Error(bulkError(result.error?.code))
  batchId.value = result.data.id
  revision.value = result.data.revision
  window.history.replaceState(null, '', goalsPath + '/new?batch=' + batchId.value)
  if (draftOnly) {
    draftSaved.value = true
    return
  }
  const submission = await apiClient.POST('/api/companies/{company_id}/goals/assignments/{batch_id}/submit', {
    params: { path: { ...path, batch_id: batchId.value } }, body: { expected_revision: revision.value },
  })
  if (!submission.data) throw new Error(bulkError(submission.error?.code))
  window.location.assign(goalsPath + '/assignments?batch=' + batchId.value)
}

function bulkError(code?: string) {
  switch (code) {
    case 'assignment_conflict': return 'This draft changed. Reload it before trying again.'
    case 'missing_branch': return 'Every selected employee needs a current branch assignment.'
    case 'invalid_reviewer': return 'Reviewers need active employee records and linked accounts.'
    case 'invalid_target': return 'Check each target override against the measurement and baseline.'
    case 'invalid_cycle': return 'Choose an active Goal Cycle that covers the entire Goal period.'
    case 'invalid_approval_route': return 'An approval stage has no eligible approvers. Check the branch policy.'
    default: return messages[code ?? ''] ?? 'Could not save this Goal assignment. Check the form and try again.'
  }
}

async function submit(validation: PromiseLike<{ valid: boolean }>, draftOnly = false) {
  if (busy.value || outcome.value) return
  if (!(await validation).valid || busy.value || outcome.value) return
  error.value = ''
  draftSaved.value = false
  busy.value = true
  const body: Input = {
    cycle_id: cycle.value || null,
    measurement: results.value.length ? null : measurement(standalone.value),
    updater_employee_ids: results.value.length ? [] : standalone.value.updaters,
    repeat: repeat.value || null,
    title: title.value,
    classification: classification.value,
    description: description.value,
    goal_type: goalType.value,
    owner_id: owner.value,
    starts_on: start.value,
    ends_on: end.value,
    alignment: parent.value ? { parent_goal_id: parent.value.id, parent_result_id: parentResultId.value || null } : null,
    results: results.value.map(result => ({
      title: result.title,
      measurement: measurement(result),
      updater_employee_ids: result.kind === 'rollup' ? [] : result.updaters,
    })),
  }
  try {
    if (bulk.value) return await saveBulk(body, draftOnly)
    const { data, error: problem, response } = await apiClient.POST('/api/companies/{company_id}/goals', { params: { path }, body })
    if (data) outcome.value = data
    else error.value = messages[problem?.code ?? (response.status === 403 ? 'forbidden' : '')]
      ?? 'Could not submit the goal. Check the form and try again.'
  } catch (cause) {
    error.value = bulk.value && cause instanceof Error ? cause.message : 'Could not reach the server. Check your connection and try again.'
  } finally {
    busy.value = false
  }
}

function reset() {
  title.value = description.value = start.value = end.value = parentId.value = parentResultId.value = ''
  goalType.value = 'individual'
  classification.value = null
  repeat.value = ''
  standalone.value = newResult(0)
  results.value = []
  outcome.value = undefined
  void load()
}

onMounted(load)
</script>

<template>
  <a class="breadcrumb" :href="'/companies/' + companyId + '/goals'">← Goals</a>
  <div class="page-top"><h1 class="page-heading">Create goal</h1></div>
  <p v-if="draftSaved" role="status">Draft saved.</p>
  <p v-if="error" class="alert mb-4" role="alert">{{ error }}</p>
  <p v-if="loading" role="status">Loading goal options…</p>
  <section v-else-if="outcome" class="editor-panel">
    <p role="status">{{ outcome.status === 'created' ? 'Goal created.' : 'Goal submitted for approval.' }}</p>
    <VBtn v-if="outcome.status === 'pending_approval'" class="justify-self-start" :href="'/companies/' + companyId + '/goals/requests'" variant="outlined">View my requests</VBtn>
    <VBtn class="justify-self-start" type="button" @click="reset" variant="outlined">Create another goal</VBtn>
  </section>
  <VBtn v-else-if="!options" type="button" @click="load" variant="outlined">Retry</VBtn>
  <p v-else-if="!owners.length">There are no eligible goal owners for your account.</p>
  <VForm v-else ref="form" class="goal-editor max-w-4xl" :disabled="busy" validate-on="submit lazy" @submit.prevent="submit">
    <section class="form-section">
      <h2>Goal details</h2>
      <VTextField v-model="title" label="Goal name" variant="outlined" maxlength="120" :rules="[requiredField]" />
      <VTextarea v-model="description" label="Description" rows="3" maxlength="4000" variant="outlined" hide-details="auto" />
      <div class="grid gap-4 sm:grid-cols-2">
        <VSelect v-model="goalType" :disabled="!!batchId" label="Goal type" :items="goalTypes" variant="outlined" hide-details="auto" />
        <VAutocomplete v-if="multipleOwnerField" :model-value="selectedOwners" @update:model-value="selectOwners"
          label="Owner" :items="owners" item-title="name" item-value="id" multiple chips closable-chips
          variant="outlined" :rules="[ids => ids.length > 0 || 'Select at least one employee.']" />
        <VSelect v-else v-model="owner" label="Owner" :items="owners" item-title="name" item-value="id" variant="outlined" :rules="[requiredField]" />
        <GoalCategoryPicker v-if="options.categories?.length && (!bulk || classification)" v-model="classification" :categories="options.categories" />
      </div>
    </section>

    <section class="form-section schedule-section">
      <h2>Schedule and alignment</h2>
      <div class="grid items-start gap-4 sm:grid-cols-2">
        <VSelect v-if="cycles.length" v-model="cycle" label="Goal cycle" variant="outlined" hide-details="auto"
          :items="[{ title: 'No cycle', value: '' }, ...cycles.map(item => ({ title: item.name, value: item.id }))]"
          @update:model-value="suggestCycleDates" />
        <VTextField v-model="start" label="Start date" type="date" :max="end || undefined" variant="outlined" :rules="[requiredField]" />
        <VTextField v-model="end" label="End date" type="date" :min="start || undefined" :readonly="fixedDuration" variant="outlined"
          :rules="[requiredField, value => !start || value >= start || 'End date must be on or after the start date.']" />
        <VSelect v-if="!bulk || repeat" v-model="repeat" label="Repeat goal" :items="repeatOptions" variant="outlined" hide-details="auto" />
      </div>
      <p v-if="nextStart && start <= end" class="text-sm text-slate-600">Next period starts {{ nextStart }}.</p>
      <div v-if="goalType !== 'company' && start && end" class="grid gap-4 sm:grid-cols-2">
        <VSelect v-model="parentId" label="Align to a goal" variant="outlined" hide-details="auto" :disabled="!parents.length"
          :items="[{ title: parents.length ? 'No alignment' : 'No eligible goals for these dates', value: '' }, ...parents.map(item => ({ title: item.title + ' (' + item.goal_type + ')', value: item.id }))]" />
        <VSelect v-if="parent?.results.length" v-model="parentResultId" label="Align to a key result" variant="outlined" hide-details="auto"
          :items="[{ title: 'Align to the goal', value: '' }, ...parent.results.map(item => ({ title: item.title, value: item.id }))]" />
      </div>
    </section>

    <section class="form-section">
      <h2>{{ results.length ? 'Key results' : 'Goal measurement' }}</h2>
      <fieldset v-for="(result, index) in resultEditors" :key="result.id" class="result-editor">
        <legend v-if="results.length">Key result {{ index + 1 }}</legend>
        <VTextField v-if="results.length" v-model="result.title" label="Result name" maxlength="120" variant="outlined" :rules="[requiredField]" />
        <GoalMeasurementFields :result="result" :allow-rollup="results.length > 0" :numeric-only="bulk && !results.length" />
        <ProgressUpdaterPicker v-if="!bulk && result.kind !== 'rollup'" v-model="result.updaters" :employees="options.employees" :owner="owner" />
        <VBtn v-if="results.length" class="justify-self-start" type="button" :disabled="busy" @click="results.splice(index, 1)" variant="outlined">Remove key result</VBtn>
      </fieldset>
      <VBtn v-if="!bulk" class="justify-self-start" type="button" :disabled="busy || results.length >= 100" @click="addResult" variant="outlined">Add key result</VBtn>
    </section>
    <section v-if="bulk" class="form-section">
      <h2>Recipient overrides</h2>
      <VAutocomplete v-model="sharedReviewer" :items="people" item-title="name" item-value="id"
        label="Shared reviewer" clearable variant="outlined" />
      <div v-for="row in recipientSettings" :key="row.employee_id" class="grid gap-3 border-t border-[var(--line)] pt-4">
        <h3>{{ people.find(person => person.id === row.employee_id)?.name ?? row.employee_id }}</h3>
        <div class="grid gap-3 lg:grid-cols-3">
          <VTextField v-model.trim="row.target_override" label="Target override" :placeholder="standalone.target"
            inputmode="decimal" variant="outlined" />
          <VAutocomplete v-model="row.reviewer_override_id" :items="people" item-title="name" item-value="id"
            label="Reviewer override" clearable variant="outlined" />
          <VAutocomplete :model-value="updaterIds(row)" @update:model-value="row.updater_ids = $event" :items="people"
            item-title="name" item-value="id" label="Progress updaters" multiple chips closable-chips variant="outlined" />
        </div>
      </div>
    </section>
    <div class="form-actions">
      <VBtn :href="'/companies/' + companyId + '/goals'" variant="outlined">Cancel</VBtn>
      <VBtn v-if="bulk" type="button" variant="outlined" :disabled="busy"
        @click="form && submit(form.validate(), true)">Save draft</VBtn>
      <VBtn :loading="busy" type="submit" color="primary" variant="flat">Submit goal</VBtn>
    </div>
  </VForm>
</template>

<style scoped>
.schedule-section :deep(.v-field) { min-height: 58px; }
</style>
