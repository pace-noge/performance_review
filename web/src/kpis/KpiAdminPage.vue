<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { VAlert } from 'vuetify/components/VAlert'
import { VAutocomplete } from 'vuetify/components/VAutocomplete'
import { VBtn } from 'vuetify/components/VBtn'
import { VCard, VCardText, VCardTitle } from 'vuetify/components/VCard'
import { VChip } from 'vuetify/components/VChip'
import { VDialog } from 'vuetify/components/VDialog'
import { VForm } from 'vuetify/components/VForm'
import { VSelect } from 'vuetify/components/VSelect'
import { VTable } from 'vuetify/components/VTable'
import { VTextarea } from 'vuetify/components/VTextarea'
import { VTextField } from 'vuetify/components/VTextField'
import KpiUpdatersPanel from './KpiUpdatersPanel.vue'
import KpiReviewersPanel from './KpiReviewersPanel.vue'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

type Schema = components['schemas']
type Draft = Schema['KpiDraftDto']
type Target = Schema['AssignmentTargetDto']
const { companyId, record } = defineProps<{ companyId: string; record: string }>()
const path = { company_id: companyId }
const base = '/companies/' + companyId + '/kpis'
const detailPath = { ...path, kpi_id: record }
const creating = record === 'new'
const list = ref<Schema['KpiListDto']>()
const detail = ref<Schema['KpiDetailDto']>()
const outcomes = ref<Schema['BranchOutcomeDto'][]>([])
const people = ref<Schema['WorkforceDto']>()
const branches = ref<Schema['BranchDto'][]>([])
const draft = ref<Draft>({ name: '', description: '', unit: '', default_target: '', starts_on: '', ends_on: '', progress_mode: 'latest_value', assignments: [] })
const busy = ref(false)
const error = ref('')
const notice = ref('')
const offset = ref(0)
const branchFilter = ref<string | null>(null)
const change = ref<{ row: Target; value: string }>()
const revision = ref<Schema['KpiTargetApprovalDto']>()
const branchNames = computed(() => new Map(branches.value.map(branch => [branch.id, branch.name])))
const employeeNames = computed(() => new Map(people.value?.employees.map(person => [person.id, person.name + ' · ' + person.company_employee_id])))
const employeeOptions = computed(() => {
  const workforce = people.value
  if (!workforce) return []
  const current = new Map(workforce.assignments
    .filter(row => row.starts_on <= workforce.today && (!row.ends_on || workforce.today < row.ends_on))
    .map(row => [row.employee_id, row.branch_id]))
  return workforce.employees
    .filter(person => person.active && current.has(person.id))
    .map(person => ({
      id: person.id, branch: current.get(person.id),
      label: employeeNames.value.get(person.id) + ' · ' + (branchNames.value.get(current.get(person.id) ?? '') ?? ''),
    }))
    .filter(person => !branchFilter.value || person.branch === branchFilter.value)
})
const savedAssignments = ref<string[]>([])
const updaterAssignments = computed(() => savedAssignments.value.map(id => ({ id, label: employeeNames.value.get(id) ?? id })))
const progressModes = [{ title: 'Latest value', value: 'latest_value' }, { title: 'Accumulate', value: 'accumulate' }]
const selected = computed(() => draft.value.assignments.map(row => row.employee_id))
const selectedOptions = computed(() => {
  const byId = new Map(employeeOptions.value.map(item => [item.id, item]))
  for (const id of selected.value) {
    if (!byId.has(id)) byId.set(id, { id, branch: undefined, label: employeeNames.value.get(id) ?? id })
  }
  return Array.from(byId.values())
})
function setEmployees(ids: string[]) {
  const existing = new Map(draft.value.assignments.map(row => [row.employee_id, row]))
  draft.value.assignments = ids.map(id => existing.get(id) ?? { employee_id: id, target_override: null })
}
function issueMessage(issue?: Schema['KpiIssue']) {
  if (!issue) return 'Could not complete the KPI request.'
  const context = [
    issue.branch_id ? branchNames.value.get(issue.branch_id) : '',
    issue.employee_id ? employeeNames.value.get(issue.employee_id) : '',
    issue.stage == null ? '' : 'Stage ' + (issue.stage + 1),
    issue.selector == null ? '' : 'Selector ' + (issue.selector + 1),
  ].filter(Boolean).join(' · ')
  return context ? context + '. ' + issue.message : issue.message
}
async function run(action: () => Promise<void>) {
  busy.value = true
  error.value = ''
  try { await action() }
  catch (cause) { error.value = cause instanceof Error ? cause.message : 'Could not connect to the KPI service.' }
  finally { busy.value = false }
}
async function loadList(next = 0) {
  await run(async () => {
    const { data, error } = await apiClient.GET('/api/companies/{company_id}/kpis', { params: { path, query: { offset: next } } })
    if (!data) throw new Error(issueMessage(error))
    list.value = data
    offset.value = next
  })
}
async function loadOutcomes() {
  const { data, error } = await apiClient.GET('/api/companies/{company_id}/kpis/{kpi_id}/branches', { params: { path: detailPath } })
  if (!data) throw new Error(issueMessage(error))
  outcomes.value = data
}
async function loadDetail() {
  const { data, error } = await apiClient.GET('/api/companies/{company_id}/kpis/{kpi_id}', { params: { path: detailPath } })
  if (!data) throw new Error(issueMessage(error))
  detail.value = data
  savedAssignments.value = data.draft.assignments.map(row => row.employee_id)
  draft.value = data.draft
  if (data.submitted) await loadOutcomes()
}
onMounted(async () => {
  if (!record) return loadList()
  await run(async () => {
    const [employees, locations] = await Promise.all([
      apiClient.GET('/api/companies/{company_id}/employees', { params: { path } }),
      apiClient.GET('/api/companies/{company_id}/branches', { params: { path } }),
    ])
    if (!employees.data || !locations.data) throw new Error('Could not load employees and branches.')
    people.value = employees.data
    branches.value = locations.data
    if (!creating) await loadDetail()
  })
})
function draftBody(): Draft {
  return {
    ...draft.value, default_target: draft.value.default_target.trim(),
    assignments: draft.value.assignments.map(row => ({
      employee_id: row.employee_id, target_override: row.target_override?.trim() || null,
    })),
  }
}
function validDecimal(value: string) {
  return /^-?(?:\d+(?:\.\d+)?|\.\d+)$/.test(value)
}
async function save(submit: boolean) {
  await run(async () => {
    const body = draftBody()
    if (!body.name.trim() || !body.unit.trim() || !body.starts_on || !body.ends_on)
      throw new Error('Enter a name, unit, and measurement dates.')
    if (body.ends_on < body.starts_on) throw new Error('End date must be on or after start date.')
    if (!validDecimal(body.default_target) || body.assignments.some(row => row.target_override != null && !validDecimal(row.target_override)))
      throw new Error('Enter numeric targets using a decimal point.')
    if (submit && !body.assignments.length) throw new Error('Select at least one employee before submitting.')
    let targetPath = detailPath
    let expected = 1
    if (creating) {
      const { data, error } = await apiClient.POST('/api/companies/{company_id}/kpis', { params: { path }, body })
      if (!data) throw new Error(issueMessage(error))
      targetPath = { ...path, kpi_id: data.id }
    } else {
      if (!detail.value) return
      const { error } = await apiClient.PUT('/api/companies/{company_id}/kpis/{kpi_id}', {
        params: { path: detailPath }, body: { revision: detail.value.revision, draft: body },
      })
      if (error) throw new Error(issueMessage(error))
      expected = detail.value.revision + 1
      detail.value.revision = expected
    }
    if (submit) {
      const { error } = await apiClient.POST('/api/companies/{company_id}/kpis/{kpi_id}/submit', {
        params: { path: targetPath }, body: { revision: expected },
      })
      if (error && creating) {
        window.location.assign(base + '/' + targetPath.kpi_id + '?submission_failed=1')
        return
      }
      if (error) throw new Error(issueMessage(error))
    }
    if (creating) window.location.assign(base + '/' + targetPath.kpi_id)
    else {
      await loadDetail()
      notice.value = submit ? 'KPI submitted.' : 'Draft saved.'
    }
  })
}
if (new URLSearchParams(window.location.search).has('submission_failed'))
  notice.value = 'The draft was saved. Submit it again to see the routing issue.'

async function saveTarget() {
  const input = change.value
  if (!input) return
  const target_override = input.value.trim() || null
  await run(async () => {
    if (target_override !== null && !validDecimal(target_override)) throw new Error('Enter a numeric target.')
    const { data, error } = await apiClient.POST('/api/companies/{company_id}/kpis/{kpi_id}/employees/{employee_id}/target', {
      params: { path: { ...detailPath, employee_id: input.row.employee_id } },
      body: { revision: input.row.target_revision, target_override },
    })
    if (!data) throw new Error(issueMessage(error))
    change.value = undefined
    await loadDetail()
    notice.value = data.pending ? 'Target change sent for approval.' : 'Target updated.'
  })
}
async function readRevision(id: string) {
  await run(async () => {
    const { data, error } = await apiClient.GET('/api/companies/{company_id}/kpi-target-revisions/{revision_id}', {
      params: { path: { ...path, revision_id: id } },
    })
    if (!data) throw new Error(issueMessage(error))
    revision.value = data
  })
}
const labels = { pending: 'Pending approval', active: 'Active', rejected: 'Rejected' }
</script>

<template>
  <div class="grid gap-5">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <a v-if="record" :href="base" class="text-primary">All KPIs</a>
        <h1 class="company-title">{{ !record ? 'KPIs' : creating ? 'Create KPI' : detail?.draft.name ?? 'KPI details' }}</h1>
      </div>
      <VBtn v-if="!record" color="primary" :href="base + '/new'">Create KPI</VBtn>
    </div>
    <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
    <VAlert v-if="notice" type="info" variant="tonal">{{ notice }}</VAlert>
    <VCard v-if="!record && list" variant="outlined">
      <VTable>
        <thead><tr><th>KPI</th><th>Status</th></tr></thead>
        <tbody>
          <tr v-for="row in list.items" :key="row.id">
            <td><a :href="base + '/' + row.id" class="text-primary">{{ row.name }}</a></td>
            <td><VChip size="small" variant="tonal">{{ row.submitted ? 'Submitted' : 'Draft' }}</VChip></td>
          </tr>
          <tr v-if="!list.items.length"><td colspan="2">No KPIs yet.</td></tr>
        </tbody>
      </VTable>
      <VCardText v-if="offset || list.has_more" class="flex gap-2">
        <VBtn variant="text" :disabled="busy || !offset" @click="loadList(offset - 50)">Previous</VBtn>
        <VBtn variant="text" :disabled="busy || !list.has_more" @click="loadList(offset + 50)">Next</VBtn>
      </VCardText>
    </VCard>
    <VForm v-else-if="creating || (detail && !detail.submitted)" class="grid gap-5" @submit.prevent="save(false)">
      <VCard variant="outlined">
        <VCardTitle>KPI details</VCardTitle>
        <VCardText class="grid gap-4">
          <VTextField v-model="draft.name" label="KPI name" variant="outlined" hide-details />
          <VSelect v-model="draft.progress_mode" :items="progressModes" label="Progress mode" variant="outlined" hide-details />
          <VTextarea v-model="draft.description" label="Description" variant="outlined" rows="2" hide-details />
          <div class="grid gap-4 sm:grid-cols-2">
            <VTextField v-model="draft.unit" label="Measurement unit" variant="outlined" hide-details />
            <VTextField v-model="draft.default_target" label="Default target" inputmode="decimal" variant="outlined" hide-details />
            <VTextField v-model="draft.starts_on" label="Start date" type="date" persistent-placeholder variant="outlined" hide-details />
            <VTextField v-model="draft.ends_on" label="End date" type="date" persistent-placeholder variant="outlined" hide-details />
          </div>
        </VCardText>
      </VCard>
      <VCard variant="outlined">
        <VCardTitle>Assigned employees</VCardTitle>
        <VCardText class="grid gap-4">
          <VSelect v-model="branchFilter" :items="branches" item-title="name" item-value="id" label="Filter by branch" clearable variant="outlined" hide-details />
          <VAutocomplete :model-value="selected" :items="selectedOptions" item-title="label" item-value="id" label="Select employees" multiple chips closable-chips variant="outlined" hide-details @update:model-value="setEmployees" />
          <VTextField v-for="row in draft.assignments" :key="row.employee_id" v-model="row.target_override"
            :label="'Target override for ' + (employeeNames.get(row.employee_id) ?? row.employee_id)"
            :placeholder="draft.default_target || 'Uses default target'" inputmode="decimal"
            variant="outlined" density="compact" hide-details />
        </VCardText>
      </VCard>
      <div class="flex flex-wrap gap-2">
        <VBtn type="submit" variant="outlined" :disabled="busy">Save draft</VBtn>
        <VBtn v-if="!creating" color="primary" :loading="busy" @click="save(true)">Submit for approval</VBtn>
      </div>
    </VForm>
    <template v-else-if="detail?.submitted">
      <p>{{ detail.draft.description }}</p>
      <p>Default target {{ detail.draft.default_target }} {{ detail.draft.unit }} · {{ detail.draft.starts_on }} to {{ detail.draft.ends_on }}</p>
      <VCard v-for="branch in outcomes" :key="branch.branch_id" variant="outlined">
        <VCardTitle class="flex flex-wrap items-center justify-between gap-2">
          {{ branch.branch_name }}
          <VChip size="small" :color="branch.status === 'active' ? 'success' : branch.status === 'rejected' ? 'error' : undefined" variant="tonal">{{ labels[branch.status] }}</VChip>
        </VCardTitle>
        <VTable>
          <thead><tr><th>Employee</th><th>Target</th><th>Action</th></tr></thead>
          <tbody>
            <tr v-for="row in branch.assignments" :key="row.employee_id">
              <td>{{ employeeNames.get(row.employee_id) ?? row.employee_id }}</td>
              <td>{{ row.effective_target }} {{ detail.draft.unit }}</td>
              <td>
                <VBtn v-if="row.pending_revision_id" variant="text" size="small" @click="readRevision(row.pending_revision_id)">View pending change</VBtn>
                <VBtn v-else-if="branch.status === 'active'" variant="text" size="small" @click="change = { row, value: draft.assignments.find(item => item.employee_id === row.employee_id)?.target_override ?? '' }">Change target</VBtn>
              </td>
            </tr>
          </tbody>
        </VTable>
      </VCard>
    </template>
    <p v-else-if="busy" role="status">Loading KPIs…</p>
    <KpiUpdatersPanel v-if="detail" :company-id="companyId" :kpi-id="detail.id" :revision="detail.revision" :assignments="updaterAssignments" />
    <KpiReviewersPanel v-if="detail" :company-id="companyId" :kpi-id="detail.id" :draft-revision="detail.revision" />
    <VDialog :model-value="!!change" max-width="480" @update:model-value="!$event && (change = undefined)">
      <VCard v-if="change" title="Change target">
        <VCardText class="grid gap-4">
          <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
          <p>Current target {{ change.row.effective_target }} {{ draft.unit }}</p>
          <VTextField v-model="change.value" label="Target override" hint="Leave blank to restore the default target." persistent-hint variant="outlined" />
          <div class="flex justify-end gap-2">
            <VBtn variant="text" @click="change = undefined">Cancel</VBtn>
            <VBtn color="primary" :loading="busy" @click="saveTarget">Save target change</VBtn>
          </div>
        </VCardText>
      </VCard>
    </VDialog>
    <VDialog :model-value="!!revision" max-width="480" @update:model-value="!$event && (revision = undefined)">
      <VCard v-if="revision" title="Pending target change">
        <VCardText class="grid gap-3">
          <p>Approved target {{ revision.previous_target }} {{ draft.unit }}</p>
          <p>Proposed target {{ revision.proposed_target }} {{ draft.unit }}</p>
          <VBtn variant="text" @click="revision = undefined">Close</VBtn>
        </VCardText>
      </VCard>
    </VDialog>
  </div>
</template>
