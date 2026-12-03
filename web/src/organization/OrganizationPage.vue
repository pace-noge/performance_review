<script setup lang="ts">
import { VTextField } from 'vuetify/components/VTextField'
import { VCheckbox } from 'vuetify/components/VCheckbox'
import { VBtn } from 'vuetify/components/VBtn'
import FieldSelect from '../components/FieldSelect.vue'
import { computed, onMounted, ref } from 'vue'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

type Directory = components['schemas']['DirectoryDto']
type Input = components['schemas']['OrganizationInput']
type Tab = 'unit' | 'job' | 'position'
const props = defineProps<{ companyId: string; companyAdmin: boolean }>()
const path = { company_id: props.companyId }
const directory = ref<Directory>()
const tab = ref<Tab>(props.companyAdmin ? 'unit' : 'position')
const draft = ref<Input>()
const error = ref('')
const busy = ref(false)
const collapsed = ref(new Set<string>())
const label = computed(() => ({ unit: 'Unit', job: 'Job', position: 'Position' })[tab.value])
const tabs: { id: Tab; label: string }[] = [
  { id: 'unit', label: 'Units' }, { id: 'job', label: 'Jobs' }, { id: 'position', label: 'Positions' },
]
const tree = computed(() => {
  const units = directory.value?.units ?? []
  const byParent = new Map<string | null, typeof units>()
  for (const unit of units) {
    const parent = unit.parent_id ?? null
    const siblings = byParent.get(parent) ?? []
    siblings.push(unit)
    byParent.set(parent, siblings)
  }
  const rows: { id: string; name: string; parent_id?: string | null; depth: number; hasChildren: boolean }[] = []
  function visit(parent: string | null, depth: number) {
    for (const unit of byParent.get(parent) ?? []) {
      rows.push({ ...unit, depth, hasChildren: byParent.has(unit.id) })
      if (!collapsed.value.has(unit.id)) visit(unit.id, depth + 1)
    }
  }
  visit(null, 0)
  return rows
})

function toggleUnit(id: string) {
  if (collapsed.value.has(id)) collapsed.value.delete(id)
  else collapsed.value.add(id)
}

async function load() {
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/organization', { params: { path } })
    if (!data) throw new Error()
    directory.value = data
  } catch {
    error.value = 'Could not load the organization.'
  }
}
function changeTab(value: Tab) {
  tab.value = value
  draft.value = undefined
  error.value = ''
}
function add() {
  error.value = ''
  if (tab.value === 'unit') draft.value = { kind: 'unit', name: '', parent_id: null }
  if (tab.value === 'job') draft.value = { kind: 'job', name: '' }
  if (tab.value === 'position') draft.value = { kind: 'position', name: '', branch_id: '', unit_id: '', job_id: '', active: true }
}
async function save() {
  if (!draft.value || busy.value) return
  busy.value = true
  error.value = ''
  try {
    const { response } = await apiClient.POST('/api/companies/{company_id}/organization', { params: { path }, body: draft.value })
    if (!response.ok) {
      error.value = response.status === 422 ? 'Check the name and linked records. A unit cannot be its own ancestor.' : 'Could not save this record.'
      return
    }
    draft.value = undefined
    await load()
  } catch {
    error.value = 'Could not save this record.'
  } finally {
    busy.value = false
  }
}
onMounted(load)
</script>

<template>
  <h1 class="page-heading">Organization</h1>
  <div class="mb-5 flex flex-wrap gap-2" aria-label="Organization views">
    <VBtn v-for="item in tabs" :key="item.id" type="button" :variant="tab === item.id ? 'flat' : 'outlined'" :color="tab === item.id ? 'primary' : undefined"
      :aria-pressed="tab === item.id" :disabled="busy" @click="changeTab(item.id)">{{ item.label }}</VBtn>
  </div>
  <p v-if="error" class="alert mb-4" role="alert">{{ error }}</p>
  <p v-if="!directory && !error" role="status">Loading organization…</p>
  <template v-if="directory">
    <div v-if="companyAdmin || tab === 'position'" class="mb-4">
      <VBtn type="button" :disabled="!!draft" @click="add" color="primary" variant="flat">Add {{ label.toLowerCase() }}</VBtn>
    </div>

    <form v-if="draft" class="editor-panel mb-4" @submit.prevent="save">
      <h2>{{ draft.id ? 'Edit' : 'Add' }} {{ label.toLowerCase() }}</h2>
      <label>Name <VTextField v-model="draft.name" required maxlength="120" variant="outlined" density="compact" hide-details /></label>
      <label v-if="draft.kind === 'unit'">Parent unit
        <FieldSelect aria-label="Parent unit" v-model="draft.parent_id">
          <option :value="null">No parent</option>
          <option v-for="unit in directory.units.filter(item => item.id !== draft?.id)" :key="unit.id" :value="unit.id">{{ unit.name }}</option>
        </FieldSelect>
      </label>
      <template v-if="draft.kind === 'position'">
        <label>Branch <FieldSelect aria-label="Branch" v-model="draft.branch_id" required>
          <option value="" disabled>Select branch</option>
          <option v-for="item in directory.branches" :key="item.id" :value="item.id">{{ item.name }}</option>
        </FieldSelect></label>
        <label>Organizational unit <FieldSelect aria-label="Organizational unit" v-model="draft.unit_id" required>
          <option value="" disabled>Select unit</option>
          <option v-for="item in directory.units" :key="item.id" :value="item.id">{{ item.name }}</option>
        </FieldSelect></label>
        <label>Job <FieldSelect aria-label="Job" v-model="draft.job_id" required>
          <option value="" disabled>Select job</option>
          <option v-for="item in directory.jobs" :key="item.id" :value="item.id">{{ item.name }}</option>
        </FieldSelect></label>
        <VCheckbox v-model="draft.active" label="Active" density="compact" hide-details color="primary" />
      </template>
      <div class="flex gap-2">
        <VBtn type="submit" :disabled="busy" color="primary" variant="flat">Save</VBtn>
        <VBtn type="button" :disabled="busy" @click="draft = undefined" variant="outlined">Cancel</VBtn>
      </div>
    </form>

    <div v-if="tab === 'unit'" class="table-panel">
      <table class="data-table">
        <thead><tr><th scope="col">Unit hierarchy</th><th v-if="companyAdmin" scope="col"><span class="sr-only">Actions</span></th></tr></thead>
        <tbody>
          <tr v-for="item in tree" :key="item.id">
            <th scope="row"><span :style="{ paddingInlineStart: Math.min(item.depth, 10) + 'rem' }">
              <VBtn v-if="item.hasChildren" type="button" class="mr-2" :aria-expanded="!collapsed.has(item.id)" :aria-label="(collapsed.has(item.id) ? 'Expand ' : 'Collapse ') + item.name" @click="toggleUnit(item.id)" variant="outlined">{{ collapsed.has(item.id) ? '+' : '−' }}</VBtn>
              {{ item.name }}
            </span></th>
            <td v-if="companyAdmin"><VBtn type="button" @click="draft = { kind: 'unit', id: item.id, name: item.name, parent_id: item.parent_id }" variant="outlined">Edit</VBtn></td>
          </tr>
          <tr v-if="!tree.length"><td :colspan="companyAdmin ? 2 : 1">No units yet.</td></tr>
        </tbody>
      </table>
    </div>
    <div v-else-if="tab === 'job'" class="table-panel">
      <table class="data-table">
        <thead><tr><th scope="col">Job</th><th v-if="companyAdmin" scope="col"><span class="sr-only">Actions</span></th></tr></thead>
        <tbody>
          <tr v-for="item in directory.jobs" :key="item.id"><th scope="row">{{ item.name }}</th><td v-if="companyAdmin">
            <VBtn type="button" @click="draft = { kind: 'job', ...item }" variant="outlined">Edit</VBtn>
          </td></tr>
          <tr v-if="!directory.jobs.length"><td :colspan="companyAdmin ? 2 : 1">No jobs yet.</td></tr>
        </tbody>
      </table>
    </div>
    <div v-else class="table-panel">
      <table class="data-table">
        <thead><tr><th scope="col">Position</th><th scope="col">Branch</th><th scope="col">Unit</th><th scope="col">Job</th><th scope="col">Status</th><th scope="col"><span class="sr-only">Actions</span></th></tr></thead>
        <tbody>
          <tr v-for="item in directory.positions" :key="item.id">
            <th scope="row">{{ item.name }}</th>
            <td>{{ directory.branches.find(r => r.id === item.branch_id)?.name }}</td>
            <td>{{ directory.units.find(r => r.id === item.unit_id)?.name }}</td>
            <td>{{ directory.jobs.find(r => r.id === item.job_id)?.name }}</td>
            <td>{{ item.active ? 'Active' : 'Inactive' }}</td>
            <td><VBtn type="button" @click="draft = { kind: 'position', ...item }" variant="outlined">Edit</VBtn></td>
          </tr>
          <tr v-if="!directory.positions.length"><td colspan="6">No positions yet. A position needs a branch, unit, and job.</td></tr>
        </tbody>
      </table>
    </div>
  </template>
</template>
