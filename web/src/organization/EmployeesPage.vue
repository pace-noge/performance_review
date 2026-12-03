<script setup lang="ts">
import { VTextField } from 'vuetify/components/VTextField'
import { VCheckbox } from 'vuetify/components/VCheckbox'
import { VBtn } from 'vuetify/components/VBtn'
import FieldSelect from '../components/FieldSelect.vue'
import { computed, onMounted, ref } from 'vue'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

type Directory = components['schemas']['DirectoryDto']
type Workforce = components['schemas']['WorkforceDto']
type EmployeeInput = components['schemas']['EmployeeInput']
type Assignment = components['schemas']['AssignmentDto']
type AssignmentInput = components['schemas']['AssignmentInput']
const props = defineProps<{ companyId: string; companyAdmin: boolean; employeeId: string }>()
const path = { company_id: props.companyId }
const base = '/companies/' + props.companyId + '/employees'
const directory = ref<Directory>()
const workforce = ref<Workforce>()
const identity = ref<EmployeeInput>()
const assignment = ref<AssignmentInput>()
const error = ref('')
const notice = ref('')
const busy = ref(false)
const search = ref('')
const filterBy = ref('')
const filterId = ref('')
const employee = computed(() => workforce.value?.employees.find(item => item.id === props.employeeId))
const now = computed(() => workforce.value?.today ?? '')
const history = computed(() => workforce.value?.assignments.filter(item => item.employee_id === props.employeeId) ?? [])
const current = computed(() => {
  const assignments = workforce.value?.assignments ?? []
  return new Map(assignments.filter(item => item.starts_on <= now.value && (!item.ends_on || item.ends_on > now.value))
    .map(item => [item.employee_id, item]))
})
const positions = computed(() => directory.value?.positions.filter(item => item.branch_id === assignment.value?.branch_id) ?? [])
const filterOptions = computed(() => {
  switch (filterBy.value) {
    case 'branch': return directory.value?.branches ?? []
    case 'unit': return directory.value?.units ?? []
    case 'job': return directory.value?.jobs ?? []
    case 'position': return directory.value?.positions ?? []
    case 'manager': return workforce.value?.employees ?? []
    default: return []
  }
})
const visible = computed(() => (workforce.value?.employees ?? []).filter(item => {
  const query = search.value.trim().toLocaleLowerCase()
  if (query && ![item.name, item.company_employee_id].some(value => value.toLocaleLowerCase().includes(query))) return false
  if (!filterId.value) return true
  const work = current.value.get(item.id)
  const position = directory.value?.positions.find(p => p.id === work?.position_id)
  return ({ branch: work?.branch_id, unit: position?.unit_id, job: position?.job_id, position: work?.position_id, manager: work?.manager_id } as Record<string, string | null | undefined>)[filterBy.value] === filterId.value
}))
function branchName(work?: Assignment) {
  return directory.value?.branches.find(r => r.id === work?.branch_id)?.name ?? '—'
}
function positionName(work?: Assignment) {
  return directory.value?.positions.find(r => r.id === work?.position_id)?.name ?? '—'
}
function managerName(work?: Assignment) {
  return workforce.value?.employees.find(r => r.id === work?.manager_id)?.name ?? '—'
}
async function load() {
  try {
    const [org, people] = await Promise.all([
      apiClient.GET('/api/companies/{company_id}/organization', { params: { path } }),
      apiClient.GET('/api/companies/{company_id}/employees', { params: { path } }),
    ])
    if (!org.data || !people.data) throw new Error()
    directory.value = org.data
    workforce.value = people.data
    if (props.employeeId === 'new' && props.companyAdmin) identity.value = { name: '', company_employee_id: '', active: true }
  } catch {
    error.value = 'Could not load employee records.'
  }
}
function beginAssignment() {
  const last = history.value[0]
  assignment.value = { branch_id: last?.branch_id ?? '', position_id: last?.position_id ?? null, manager_id: last?.manager_id ?? null, starts_on: now.value, ends_on: null }
}
async function saveIdentity() {
  const draft = identity.value
  if (!draft || busy.value) return
  busy.value = true
  error.value = ''
  try {
    const { response, data } = await apiClient.POST('/api/companies/{company_id}/employees', { params: { path }, body: draft })
    if (!data) {
      error.value = response.status === 422 ? 'Enter a valid name and a unique company employee ID.' : 'Could not save the employee.'
      return
    }
    if (props.employeeId === 'new') {
      window.location.assign(base + '/' + data.id)
      return
    }
    identity.value = undefined
    notice.value = 'Employee saved.'
    await load()
  } catch { error.value = 'Could not save the employee.' }
  finally { busy.value = false }
}
async function saveAssignment() {
  if (!assignment.value || !employee.value || busy.value) return
  busy.value = true
  error.value = ''
  try {
    const { response } = await apiClient.POST('/api/companies/{company_id}/employees/{employee_id}/assignments', {
      params: { path: { ...path, employee_id: employee.value.id } },
      body: { ...assignment.value, ends_on: assignment.value.ends_on || null },
    })
    if (!response.ok) {
      error.value = response.status === 422 ? 'Check the selected records and dates. A replacement must start after the previous assignment starts.' : 'Could not save this assignment.'
      return
    }
    assignment.value = undefined
    notice.value = 'Work assignment saved.'
    await load()
  } catch { error.value = 'Could not save this assignment.' }
  finally { busy.value = false }
}
onMounted(load)
</script>

<template>
  <a v-if="employeeId" :href="base" class="mb-3 inline-block text-sm">Back to Employees</a>
  <div class="mb-4 flex flex-wrap items-start justify-between gap-3">
    <h1 class="page-heading">{{ employeeId === 'new' ? 'Add employee' : employee?.name ?? 'Employees' }}</h1>
    <VBtn v-if="!employeeId && companyAdmin" class="no-underline" :href="base + '/new'" color="primary" variant="flat">Add employee</VBtn>
  </div>
  <p v-if="error" class="alert mb-4" role="alert">{{ error }}</p>
  <p v-if="notice" class="mb-4 text-emerald-800" role="status">{{ notice }}</p>
  <p v-if="!workforce && !error" role="status">Loading employees…</p>
  <template v-if="workforce && directory">
    <template v-if="!employeeId">
      <div class="mb-4 flex flex-wrap gap-3">
        <VTextField v-model="search" class="max-w-sm" type="search" aria-label="Search employees by name or ID" placeholder="Search name or employee ID" variant="outlined" density="compact" hide-details />
        <FieldSelect v-model="filterBy" class="max-w-40" aria-label="Filter by" @change="filterId = ''">
          <option value="">Filter by</option><option value="branch">Branch</option><option value="unit">Unit</option>
          <option value="job">Job</option><option value="position">Position</option><option value="manager">Manager</option>
        </FieldSelect>
        <FieldSelect v-if="filterBy" v-model="filterId" class="max-w-52" :aria-label="'Select ' + filterBy">
          <option value="">All</option><option v-for="item in filterOptions" :key="item.id" :value="item.id">{{ item.name }}</option>
        </FieldSelect>
      </div>
      <div class="table-panel">
        <table class="data-table">
          <thead><tr><th scope="col">Employee</th><th scope="col">Employee ID</th><th scope="col">Branch</th><th scope="col">Position</th><th scope="col">Manager</th><th scope="col">Status</th></tr></thead>
          <tbody>
            <tr v-for="item in visible" :key="item.id">
              <th scope="row"><a :href="base + '/' + item.id">{{ item.name }}</a></th>
              <td>{{ item.company_employee_id }}</td><td>{{ branchName(current.get(item.id)) }}</td>
              <td>{{ positionName(current.get(item.id)) }}</td><td>{{ managerName(current.get(item.id)) }}</td>
              <td>{{ item.active ? 'Active' : 'Inactive' }}</td>
            </tr>
            <tr v-if="!visible.length"><td colspan="6">{{ search || filterId ? 'No employees match your filters.' : 'No employees yet.' }}</td></tr>
          </tbody>
        </table>
      </div>
    </template>
    <template v-else-if="employee || (employeeId === 'new' && companyAdmin)">
      <form v-if="identity" class="editor-panel mb-5" @submit.prevent="saveIdentity">
        <label>Name <VTextField v-model="identity.name" required maxlength="120" variant="outlined" density="compact" hide-details /></label>
        <label>Company-issued employee ID <VTextField v-model="identity.company_employee_id" required maxlength="120" variant="outlined" density="compact" hide-details /></label>
        <VCheckbox v-model="identity.active" label="Active" density="compact" hide-details color="primary" />
        <div class="flex gap-2"><VBtn :disabled="busy" type="submit" color="primary" variant="flat">Save employee</VBtn>
          <VBtn v-if="employee" type="button" :disabled="busy" @click="identity = undefined" variant="outlined">Cancel</VBtn></div>
      </form>
      <template v-if="employee">
        <div v-if="!identity" class="editor-panel mb-5">
          <h2>Employee details</h2>
          <p>Employee ID {{ employee.company_employee_id }} · {{ employee.active ? 'Active' : 'Inactive' }}</p>
          <VBtn v-if="companyAdmin" class="justify-self-start" type="button" @click="identity = { ...employee }" variant="outlined">Edit employee</VBtn>
        </div>
        <div class="mb-4 flex flex-wrap items-center justify-between gap-2">
          <h2 class="text-xl">Work assignments</h2>
          <VBtn v-if="!assignment" type="button" @click="beginAssignment" color="primary" variant="flat">{{ history.length ? 'New assignment' : 'Add assignment' }}</VBtn>
        </div>
        <form v-if="assignment" class="editor-panel mb-4" @submit.prevent="saveAssignment">
          <label>Branch <FieldSelect aria-label="Branch" v-model="assignment.branch_id" required @change="assignment.position_id = null">
            <option value="" disabled>Select branch</option><option v-for="item in directory.branches" :key="item.id" :value="item.id">{{ item.name }}</option>
          </FieldSelect></label>
          <label>Position <FieldSelect aria-label="Position" v-model="assignment.position_id">
            <option :value="null">No position</option><option v-for="item in positions" :key="item.id" :value="item.id">{{ item.name }}</option>
          </FieldSelect></label>
          <label>Direct manager <FieldSelect aria-label="Direct manager" v-model="assignment.manager_id">
            <option :value="null">No direct manager</option><option v-for="item in workforce.employees.filter(r => r.id !== employee?.id)" :key="item.id" :value="item.id">{{ item.name }}</option>
            <option v-if="assignment.manager_id && !workforce.employees.some(r => r.id === assignment?.manager_id)" :value="assignment.manager_id">Current manager outside your scope</option>
          </FieldSelect></label>
          <label>Effective start <VTextField v-model="assignment.starts_on" type="date" required variant="outlined" density="compact" hide-details /></label>
          <label>Effective end (exclusive) <VTextField v-model="assignment.ends_on" type="date" variant="outlined" density="compact" hide-details /></label>
          <div class="flex gap-2"><VBtn :disabled="busy" type="submit" color="primary" variant="flat">Save assignment</VBtn>
            <VBtn type="button" :disabled="busy" @click="assignment = undefined" variant="outlined">Cancel</VBtn></div>
        </form>
        <div class="table-panel">
          <table class="data-table">
            <thead><tr><th scope="col">Branch</th><th scope="col">Position</th><th scope="col">Manager</th><th scope="col">Effective dates</th><th scope="col">Status</th></tr></thead>
            <tbody>
              <tr v-for="item in history" :key="item.id">
                <th scope="row">{{ branchName(item) }}</th><td>{{ positionName(item) }}</td><td>{{ managerName(item) }}</td>
                <td>{{ item.starts_on }} → {{ item.ends_on ?? 'Open ended' }}</td>
                <td>{{ current.get(employee.id)?.id === item.id ? 'Current' : item.starts_on > now ? 'Scheduled' : 'Past' }}</td>
              </tr>
              <tr v-if="!history.length"><td colspan="5">No work assignments yet.</td></tr>
            </tbody>
          </table>
        </div>
      </template>
    </template>
    <p v-else>This employee record is unavailable.</p>
  </template>
</template>
