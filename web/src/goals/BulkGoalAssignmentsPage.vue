<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { VAlert } from 'vuetify/components/VAlert'
import { VAutocomplete } from 'vuetify/components/VAutocomplete'
import { VBtn } from 'vuetify/components/VBtn'
import { VCard, VCardActions, VCardText, VCardTitle } from 'vuetify/components/VCard'
import { VDialog } from 'vuetify/components/VDialog'
import { VTable } from 'vuetify/components/VTable'
import { VTextField } from 'vuetify/components/VTextField'
import { fromMeasurement, newResult } from './goalMeasurement'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

type Schema = components['schemas']
type Outcome = Schema['BulkRecipientOutcomeDto']

const props = defineProps<{ companyId: string }>()
const path = { company_id: props.companyId }
const goalsPath = '/companies/' + props.companyId + '/goals/'
const workspace = goalsPath + 'assignments'
const record = new URLSearchParams(window.location.search).get('batch')
const batch = ref(record ?? '')
const editing = !!record
const submitted = ref(false)
const title = ref('')
const description = ref('')
const startsOn = ref('')
const endsOn = ref('')
const cycleId = ref<string | null>(null)
const parentId = ref<string | null>(null)
const parentResultId = ref<string | null>(null)
const availableParents = ref<Schema['GoalCreateOptionsDto']['parents']>([])
const parent = computed(() => availableParents.value.find(goal => goal.id === parentId.value))
const cycles = ref<Schema['GoalCycleDto'][]>([])
const measure = ref(newResult(0))
const workforce = ref<Schema['WorkforceDto']>()
const list = ref<Schema['BulkBatchPageDto']>()
const outcomes = ref<Outcome[]>([])
const offset = ref(0)
const busy = ref(false)
const ready = ref(false)
const error = ref('')
const notice = ref('')
const cycleRecipient = ref<Outcome>()
const recipientCycle = ref<string | null>(null)
const recipientCycleOptions = computed(() => cycles.value
  .filter(cycle => !cycle.archived && cycle.starts_on <= startsOn.value && cycle.ends_on >= endsOn.value)
  .map(cycle => ({ title: cycle.name + ' · ' + cycle.starts_on + ' to ' + cycle.ends_on, value: cycle.id })))
const target = ref<Outcome>()
const targetValue = ref('')

const selectedCycle = computed(() => cycles.value.find(cycle => cycle.id === cycleId.value))

const people = computed(() => (workforce.value?.employees ?? []).map(person => ({
  id: person.id, label: person.name + ' · ' + person.company_employee_id, active: person.active,
})))
const names = computed(() => new Map(people.value.map(person => [person.id, person.label])))
const branches = computed(() => {
  const groups = new Map<string, { name: string; status: Outcome['status']; rows: Outcome[] }>()
  for (const row of outcomes.value) {
    if (!groups.has(row.branch_id)) groups.set(row.branch_id, { name: row.branch_name, status: row.status, rows: [] })
    groups.get(row.branch_id)!.rows.push(row)
  }
  return [...groups]
})
const statuses = { active: 'Active', pending: 'Pending approval', rejected: 'Rejected' }

function label(id: string) { return names.value.get(id) ?? id }
function explain(code?: string) {
  switch (code) {
    case 'assignment_conflict': return 'This assignment changed. Reload it before trying again.'
    case 'invalid_target': return 'Check the target against the measurement direction and baseline.'
    case 'invalid_measurement': return 'Check the shared measurement and target.'
    case 'invalid_alignment': return 'Choose a higher-level Goal whose dates cover the assignment, and a key result that belongs to it.'
    case 'invalid_cycle': return 'Choose an active Goal Cycle that covers the entire assignment period.'
    case 'invalid_period': return 'Choose a valid start and end date.'
    case 'outside_period': return 'The assignment period has already ended.'
    case 'invalid_title': return 'Use a Goal title of up to 120 characters.'
    case 'invalid_employee': return 'Check that selected employees are active and belong to this company.'
    case 'invalid_reviewer': return 'Reviewers must be active employees with a linked account.'
    case 'invalid_approval_route': return 'An approval stage has no eligible approvers. Check the branch policy.'
    case 'missing_branch': return 'Every assignee needs a current branch.'
    case 'no_recipients': return 'Select at least one employee before submitting.'
    default: return 'Could not save the assignment.'
  }
}

async function perform(action: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try { await action() }
  catch (cause) { error.value = cause instanceof Error ? cause.message : 'Could not connect to the server.' }
  finally { busy.value = false }
}

async function loadList(next: number) {
  const { data } = await apiClient.GET('/api/companies/{company_id}/goals/assignments', { params: { path, query: { offset: next } } })
  if (!data) throw new Error('Could not load bulk assignments.')
  list.value = data
  offset.value = next
}

async function loadOutcomes() {
  const { data } = await apiClient.GET('/api/companies/{company_id}/goals/assignments/{batch_id}/outcomes', {
    params: { path: { ...path, batch_id: batch.value } },
  })
  if (!data) throw new Error('Could not load branch outcomes.')
  outcomes.value = data
}

async function load() {
  if (!editing) return loadList(0)
  const [employees, goalCycles, goalOptions] = await Promise.all([
    apiClient.GET('/api/companies/{company_id}/employees', { params: { path } }),
    apiClient.GET('/api/companies/{company_id}/goal-cycles', { params: { path } }),
    apiClient.GET('/api/companies/{company_id}/goals/creation-options', { params: { path } }),
  ])
  if (!employees.data) throw new Error('Could not load company employees.')
  if (!goalCycles.data) throw new Error('Could not load Goal Cycles.')
  if (!goalOptions.data) throw new Error('Could not load alignment options.')
  availableParents.value = goalOptions.data.parents
  cycles.value = goalCycles.data
  workforce.value = employees.data
  if (batch.value) {
    const { data: record } = await apiClient.GET('/api/companies/{company_id}/goals/assignments/{batch_id}', {
      params: { path: { ...path, batch_id: batch.value } },
    })
    if (!record) throw new Error('Could not load this assignment.')
    if (!record.submitted) {
      window.location.replace(goalsPath + 'new?batch=' + batch.value)
      return
    }
    const draft = record.draft
    submitted.value = record.submitted
    title.value = draft.title
    description.value = draft.description
    startsOn.value = draft.starts_on
    endsOn.value = draft.ends_on
    cycleId.value = draft.cycle_id ?? null
    parentId.value = draft.alignment?.parent_goal_id ?? null
    parentResultId.value = draft.alignment?.parent_result_id ?? null
    measure.value = fromMeasurement(0, draft.measurement)
  }
  if (submitted.value) await loadOutcomes()
  ready.value = true
}

function openCycle(row: Outcome) {
  error.value = notice.value = ''
  cycleRecipient.value = row
  recipientCycle.value = null
}

function assignCycle() {
  const row = cycleRecipient.value
  const cycle = recipientCycle.value
  if (!row || !cycle) return
  return perform(async () => {
    const { response, error: issue } = await apiClient.PUT('/api/companies/{company_id}/goals/assignments/{batch_id}/recipients/{employee_id}/cycle', {
      params: { path: { ...path, batch_id: batch.value, employee_id: row.employee_id } },
      body: { cycle_id: cycle },
    })
    if (!response.ok) throw new Error(issue?.code === 'assignment_conflict'
      ? 'This Goal is closed or has a pending target change.' : explain(issue?.code))
    cycleRecipient.value = undefined
    notice.value = 'Goal Cycle assigned.'
    await loadOutcomes()
  })
}

function openTarget(row: Outcome) {
  error.value = notice.value = ''
  target.value = row
  targetValue.value = row.effective_target
}

function changeTarget(reset: boolean) {
  const row = target.value
  const next = targetValue.value.trim()
  const expectedVersion = row?.goal_version
  if (!row || !expectedVersion || (!reset && !next)) return
  return perform(async () => {
    const { data, error: issue } = await apiClient.POST('/api/companies/{company_id}/goals/assignments/{batch_id}/recipients/{employee_id}/target', {
      params: { path: { ...path, batch_id: batch.value, employee_id: row.employee_id } },
      body: { expected_version: expectedVersion, target_override: reset ? null : next },
    })
    if (!data) throw new Error(explain(issue?.code))
    target.value = undefined
    notice.value = data.status === 'pending' ? 'Target change submitted for approval.' : 'Target updated.'
    await loadOutcomes()
  })
}

onMounted(() => perform(load))
</script>

<template>
  <div class="grid gap-5">
    <a v-if="editing" class="breadcrumb" :href="workspace">← Goal assignments</a>
    <div class="page-top">
      <h1 class="page-heading">{{ editing && submitted ? title : 'Bulk assignments' }}</h1>
      <VBtn v-if="!editing" :href="goalsPath + 'new'" color="primary" variant="flat">Create goal</VBtn>
      <VBtn v-else-if="submitted" :disabled="busy" variant="outlined" @click="perform(loadOutcomes)">Refresh outcomes</VBtn>
    </div>
    <VAlert v-if="error && !target && !cycleRecipient" type="error" variant="tonal">{{ error }}</VAlert>
    <VAlert v-if="notice" role="status" type="success" variant="tonal">{{ notice }}</VAlert>
    <p v-if="busy && !list && !ready" role="status">Loading assignments…</p>
    <VCard v-if="!editing && list" variant="outlined">
      <VTable>
        <thead><tr><th scope="col">Goal</th><th scope="col">Period</th><th scope="col">Recipients</th><th scope="col">Status</th></tr></thead>
        <tbody>
          <tr v-for="row in list.items" :key="row.version.id">
            <td><a :href="(row.submitted ? workspace + '?batch=' : goalsPath + 'new?batch=') + row.version.id">{{ row.title }}</a></td>
            <td>{{ row.starts_on }} to {{ row.ends_on }}</td>
            <td>{{ row.recipient_count }}</td><td>{{ row.submitted ? 'Submitted' : 'Draft' }}</td>
          </tr>
          <tr v-if="!list.items.length"><td colspan="4">No bulk assignments yet.</td></tr>
        </tbody>
      </VTable>
      <VCardActions v-if="offset || list.has_more">
        <VBtn :disabled="busy || !offset" @click="perform(() => loadList(offset - 50))">Previous</VBtn>
        <VBtn :disabled="busy || !list.has_more" @click="perform(() => loadList(offset + 50))">Next</VBtn>
      </VCardActions>
    </VCard>

    <template v-else-if="submitted">
      <p v-if="description" class="whitespace-pre-wrap">{{ description }}</p>
      <p>{{ startsOn }} to {{ endsOn }} · Shared target {{ measure.target }}</p>
      <p v-if="parent">Aligned to {{ parent.title }}<span v-if="parentResultId"> › {{ parent.results.find(result => result.id === parentResultId)?.title }}</span></p>
      <p v-if="selectedCycle">Goal Cycle {{ selectedCycle.name }}</p>
      <VCard v-for="[id, group] in branches" :key="id" variant="outlined">
        <VCardTitle>{{ group.name }} · {{ statuses[group.status] }}</VCardTitle>
        <VTable>
          <thead><tr><th scope="col">Employee</th><th scope="col">Target</th><th scope="col">Actions</th></tr></thead>
          <tbody>
            <tr v-for="row in group.rows" :key="row.employee_id">
              <td>{{ label(row.employee_id) }}</td><td>{{ row.effective_target }}</td>
              <td>
                <VBtn v-if="row.goal_id" :href="goalsPath + row.goal_id" variant="text" size="small">View Goal</VBtn>
                <span v-if="row.pending_target_revision_id">Target change pending</span>
                <template v-else-if="row.goal_version">
                  <VBtn variant="text" size="small" :disabled="busy" @click="openTarget(row)">Change target</VBtn>
                  <VBtn variant="text" size="small" :disabled="busy" @click="openCycle(row)">Assign cycle</VBtn>
                </template>
              </td>
            </tr>
          </tbody>
        </VTable>
      </VCard>
    </template>

    <VDialog :model-value="!!cycleRecipient" max-width="500" :persistent="busy"
      aria-labelledby="bulk-cycle-title" @update:model-value="!$event && (cycleRecipient = undefined)">
      <VCard v-if="cycleRecipient">
        <VCardTitle id="bulk-cycle-title">Assign Goal Cycle</VCardTitle>
        <form @submit.prevent="assignCycle">
          <VCardText class="grid gap-3">
            <p>{{ label(cycleRecipient.employee_id) }}</p>
            <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
            <VAutocomplete v-if="recipientCycleOptions.length" v-model="recipientCycle" :items="recipientCycleOptions"
              label="Goal Cycle" variant="outlined" />
            <p v-else>No active Goal Cycle covers this Goal’s period.</p>
          </VCardText>
          <VCardActions class="justify-end">
            <VBtn variant="text" :disabled="busy" @click="cycleRecipient = undefined">Cancel</VBtn>
            <VBtn type="submit" color="primary" variant="flat" :disabled="!recipientCycle" :loading="busy">Assign cycle</VBtn>
          </VCardActions>
        </form>
      </VCard>
    </VDialog>

    <VDialog :model-value="!!target" max-width="500" :persistent="busy"
      aria-labelledby="bulk-target-title" @update:model-value="!$event && (target = undefined)">
      <VCard v-if="target">
        <VCardTitle id="bulk-target-title">Change target</VCardTitle>
        <form @submit.prevent="changeTarget(false)">
          <VCardText class="grid gap-3">
            <p>{{ label(target.employee_id) }} · Approved target {{ target.effective_target }}</p>
            <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
            <VTextField v-model.trim="targetValue" label="New target" inputmode="decimal" required variant="outlined" />
          </VCardText>
          <VCardActions class="flex-wrap justify-end">
            <VBtn variant="text" :disabled="busy" @click="target = undefined">Cancel</VBtn>
            <VBtn type="button" variant="outlined" :disabled="busy" @click="changeTarget(true)">Restore shared target</VBtn>
            <VBtn type="submit" color="primary" variant="flat" :loading="busy">Submit change</VBtn>
          </VCardActions>
        </form>
      </VCard>
    </VDialog>
  </div>
</template>
