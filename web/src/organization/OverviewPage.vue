<script setup lang="ts">
import { VBtn } from 'vuetify/components/VBtn'
import { computed, onMounted, ref } from 'vue'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

const props = defineProps<{ companyId: string; companyAdmin: boolean }>()
const directory = ref<components['schemas']['DirectoryDto']>()
const workforce = ref<components['schemas']['WorkforceDto']>()
const error = ref(false)
const path = { company_id: props.companyId }
const base = '/companies/' + props.companyId
const activeEmployees = computed(() => workforce.value?.employees.filter(employee => employee.active) ?? [])
const currentAssignments = computed(() => {
  const today = workforce.value?.today
  if (!today) return []
  return workforce.value?.assignments.filter(a => a.starts_on <= today && (!a.ends_on || a.ends_on > today)) ?? []
})
const metrics = computed(() => [
  { name: 'Active employees', value: activeEmployees.value.length, href: base + '/employees' },
  { name: 'Active positions', value: directory.value?.positions.filter(position => position.active).length ?? 0, href: base + '/organization' },
  ...(props.companyAdmin ? [{
    name: 'Employees without an assignment',
    value: activeEmployees.value.filter(employee => !currentAssignments.value.some(a => a.employee_id === employee.id)).length,
    href: base + '/employees',
  }] : []),
])
const branchRows = computed(() => {
  const active = new Set(activeEmployees.value.map(employee => employee.id))
  const counts = new Map<string, number>()
  for (const assignment of currentAssignments.value) {
    if (active.has(assignment.employee_id)) {
      counts.set(assignment.branch_id, (counts.get(assignment.branch_id) ?? 0) + 1)
    }
  }
  return directory.value?.branches.map(branch => ({ ...branch, count: counts.get(branch.id) ?? 0 })) ?? []
})
async function load() {
  error.value = false
  try {
    const [org, people] = await Promise.all([
      apiClient.GET('/api/companies/{company_id}/organization', { params: { path } }),
      apiClient.GET('/api/companies/{company_id}/employees', { params: { path } }),
    ])
    if (!org.data || !people.data) throw new Error()
    directory.value = org.data
    workforce.value = people.data
  } catch { error.value = true }
}
onMounted(load)
</script>

<template>
  <h1 class="page-heading">Overview</h1>
  <template v-if="error">
    <p class="alert mb-4" role="alert">Could not load the workforce overview.</p>
    <VBtn type="button" @click="load" variant="outlined">Retry</VBtn>
  </template>
  <p v-else-if="!directory || !workforce" role="status">Loading overview…</p>
  <template v-else>
    <dl class="m-0 mb-6 grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
      <div v-for="card in metrics" :key="card.name" class="rounded-xl border border-solid border-slate-200 bg-white p-5">
        <dt><a :href="card.href" class="text-sm font-semibold">{{ card.name }}</a></dt>
        <dd class="m-0 mt-1 text-3xl font-semibold tabular-nums">{{ card.value }}</dd>
      </div>
    </dl>
    <h2 class="mb-3 text-xl">Active employees by branch</h2>
    <div class="table-panel">
      <table class="data-table">
        <thead><tr><th scope="col">Branch</th><th scope="col">Employees</th></tr></thead>
        <tbody>
          <tr v-for="branch in branchRows" :key="branch.id"><th scope="row">{{ branch.name }}</th><td>{{ branch.count }}</td></tr>
          <tr v-if="!branchRows.length"><td colspan="2">No branches yet.</td></tr>
        </tbody>
      </table>
    </div>
  </template>
</template>
