<script setup lang="ts">
import { VTextarea } from 'vuetify/components/VTextarea'
import { VTextField } from 'vuetify/components/VTextField'
import { VCheckbox } from 'vuetify/components/VCheckbox'
import { VBtn } from 'vuetify/components/VBtn'
import FieldSelect from '../components/FieldSelect.vue'
import { computed, nextTick, onMounted, ref } from 'vue'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'
import countryCodes from '../data/country-codes.json'

type Branch = components['schemas']['BranchDto']
type BranchInput = components['schemas']['BranchInput']
const regionNames = new Intl.DisplayNames([navigator.language], { type: 'region', fallback: 'code' })
const countryName = (code: string) => regionNames.of(code) ?? code
const countries = countryCodes.map(code => ({ code, name: countryName(code) }))
  .sort((a, b) => a.name.localeCompare(b.name))
const props = defineProps<{ companyId: string }>()
const branches = ref<Branch[]>([])
const loading = ref(true)
const saving = ref(false)
const loadError = ref('')
const editError = ref('')
const notice = ref('')
const editor = ref<BranchInput & { id?: string }>()
const countrySearch = ref('')
const filteredCountries = computed(() => {
  const search = countrySearch.value.trim().toLocaleLowerCase()
  return countries.filter(({ code, name }) => code === editor.value?.country_code ||
    name.toLocaleLowerCase().includes(search) || code.toLowerCase().includes(search))
})
const branchNames = computed(() => new Map(branches.value.map(branch => [branch.id, branch.name])))
const parentOptions = computed(() => {
  const editingId = editor.value?.id
  if (!editingId) return branches.value
  const children = new Map<string, string[]>()
  for (const branch of branches.value) {
    if (!branch.parent_id) continue
    const siblings = children.get(branch.parent_id) ?? []
    siblings.push(branch.id)
    children.set(branch.parent_id, siblings)
  }
  const excluded = new Set([editingId])
  const queue = [editingId]
  for (const parent of queue) {
    for (const child of children.get(parent) ?? []) {
      if (excluded.has(child)) continue
      excluded.add(child)
      queue.push(child)
    }
  }
  return branches.value.filter(branch => !excluded.has(branch.id))
})
const nameField = ref<InstanceType<typeof VTextField>>()
const addButton = ref<InstanceType<typeof VBtn>>()
const path = { company_id: props.companyId }

function failure(status: number): string {
  switch (status) {
    case 401: return 'Your session expired. Sign in again to manage branches.'
    case 403: return 'You don’t have permission to manage branches.'
    case 404: return 'The company or branch is unavailable.'
    case 409: return 'A branch already uses that code in this company.'
    case 422: return 'Check the name, code, country or territory, and parent branch.'
    default: return 'The branch request failed. Please try again.'
  }
}

async function load() {
  loading.value = true
  loadError.value = ''
  try {
    const { data, response } = await apiClient.GET('/api/companies/{company_id}/branches', { params: { path } })
    if (data) branches.value = data
    else loadError.value = failure(response.status)
  } catch {
    loadError.value = failure(0)
  } finally {
    loading.value = false
  }
}

async function edit(branch?: Branch) {
  editor.value = branch
    ? { ...branch, code: branch.code ?? '', country_code: branch.country_code ?? '' }
    : { name: '', code: '', country_code: '', parent_id: null, active: true }
  countrySearch.value = ''
  editError.value = notice.value = ''
  await nextTick()
  nameField.value?.$el.querySelector('input')?.focus()
}

async function closeEditor() {
  editor.value = undefined
  editError.value = ''
  await nextTick()
  addButton.value?.$el.focus()
}

async function save() {
  const draft = editor.value
  if (!draft || saving.value) return
  const { id, ...details } = draft
  const body = { ...details, name: details.name.trim(), code: details.code.trim() }
  if (!body.name || !body.code || !body.country_code) {
    editError.value = failure(422)
    return
  }
  editError.value = ''
  saving.value = true
  try {
    const result = id
      ? await apiClient.PUT('/api/companies/{company_id}/branches/{branch_id}', {
          params: { path: { ...path, branch_id: id } }, body,
        })
      : await apiClient.POST('/api/companies/{company_id}/branches', { params: { path }, body })
    if (!result.data) {
      editError.value = failure(result.response.status)
      return
    }
    const saved = result.data
    branches.value = [...branches.value.filter(branch => branch.id !== saved.id), saved]
      .sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }) || a.id.localeCompare(b.id))
    notice.value = id ? 'Branch updated.' : 'Branch added.'
    await closeEditor()
  } catch {
    editError.value = failure(0)
  } finally {
    saving.value = false
  }
}

onMounted(load)
</script>

<template>
  <div class="mb-6 flex flex-wrap items-center justify-between gap-3">
    <h1 class="page-title">Branches</h1>
    <VBtn ref="addButton" type="button" :disabled="loading || !!loadError || !!editor" @click="edit()" color="primary" variant="flat">
      Add branch
    </VBtn>
  </div>

  <p v-if="notice" class="mb-4 text-sm text-emerald-800" role="status">{{ notice }}</p>

  <form v-if="editor" class="mb-5 rounded-xl border border-solid border-slate-200 bg-white p-5" @submit.prevent="save">
    <h2 class="mb-4 text-lg font-semibold">{{ editor.id ? 'Edit branch' : 'Add branch' }}</h2>
    <p v-if="editError" class="alert mb-3" role="alert">{{ editError }}</p>
    <div class="branch-fields">
      <label>Branch name
        <VTextField ref="nameField" v-model="editor.name" required maxlength="120" :disabled="saving" variant="outlined" density="compact" hide-details />
      </label>
      <label>Branch code
        <VTextField v-model="editor.code" required maxlength="120" :disabled="saving" variant="outlined" density="compact" hide-details />
      </label>
      <label>Parent branch
        <FieldSelect v-model="editor.parent_id" aria-label="Parent branch" :disabled="saving">
          <option :value="null">No parent (root branch)</option>
          <option v-for="branch in parentOptions" :key="branch.id" :value="branch.id">{{ branch.name }}</option>
        </FieldSelect>
      </label>
      <label>Phone number
        <VTextField v-model="editor.phone_number" type="tel" maxlength="80" :disabled="saving" variant="outlined" density="compact" hide-details />
      </label>
    </div>
    <fieldset class="location">
      <legend>Location</legend>
      <div class="branch-fields">
        <label>Search countries or territories
          <VTextField v-model="countrySearch" type="search" :disabled="saving" variant="outlined" density="compact" hide-details />
        </label>
        <label>Country or territory
          <FieldSelect v-model="editor.country_code" aria-label="Country or territory" required :disabled="saving">
            <option value="" disabled>Select country or territory</option>
            <option v-for="country in filteredCountries" :key="country.code" :value="country.code">
              {{ country.name }} ({{ country.code }})
            </option>
          </FieldSelect>
        </label>
        <label class="address-line">Street address
          <VTextarea v-model="editor.address" rows="2" maxlength="1000" :disabled="saving" variant="outlined" density="compact" hide-details />
        </label>
        <label>City or locality
          <VTextField v-model="editor.locality" maxlength="200" :disabled="saving" variant="outlined" density="compact" hide-details />
        </label>
        <label>State, province, or region
          <VTextField v-model="editor.region" maxlength="200" :disabled="saving" variant="outlined" density="compact" hide-details />
        </label>
        <label>Postal code
          <VTextField v-model="editor.postal_code" maxlength="40" :disabled="saving" variant="outlined" density="compact" hide-details />
        </label>
      </div>
    </fieldset>
    <VCheckbox class="my-4 flex items-center gap-2 text-sm" v-model="editor.active" :disabled="saving" label="Active" density="compact" hide-details color="primary" />
    <div class="flex flex-wrap gap-2">
      <VBtn type="submit" :disabled="saving" color="primary" variant="flat">{{ saving ? 'Saving…' : 'Save branch' }}</VBtn>
      <VBtn type="button" :disabled="saving" @click="closeEditor" variant="outlined">Cancel</VBtn>
    </div>
  </form>

  <p v-if="loading" role="status">Loading branches…</p>
  <div v-else-if="loadError">
    <p class="alert mb-3" role="alert">{{ loadError }}</p>
    <VBtn type="button" @click="load" variant="outlined">Retry</VBtn>
  </div>
  <p v-else-if="!branches.length" class="rounded-xl border border-solid border-slate-200 bg-white p-5 text-slate-600">No branches yet.</p>
  <div v-else class="overflow-x-auto rounded-xl border border-solid border-slate-200 bg-white">
    <table class="branch-table w-full text-left text-sm">
      <thead class="bg-slate-50 text-slate-700">
        <tr>
          <th scope="col">Branch name</th>
          <th scope="col">Code</th>
          <th scope="col">Parent branch</th>
          <th scope="col">Country or territory</th>
          <th scope="col">Status</th>
          <th scope="col"><span class="sr-only">Actions</span></th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="branch in branches" :key="branch.id" class="border-t border-slate-200">
          <th scope="row" class="font-semibold">{{ branch.name }}</th>
          <td>{{ branch.code ?? 'Not set' }}</td>
          <td>{{ branch.parent_id ? branchNames.get(branch.parent_id) : 'Root branch' }}</td>
          <td>{{ branch.country_code ? countryName(branch.country_code) : 'Not set' }}</td>
          <td><span class="rounded-full px-2 py-1 text-xs font-semibold" :class="branch.active ? 'bg-emerald-50 text-emerald-800' : 'bg-slate-100 text-slate-700'">{{ branch.active ? 'Active' : 'Inactive' }}</span></td>
          <td class="text-right">
            <VBtn type="button" :aria-label="'Edit ' + branch.name" :disabled="!!editor" @click="edit(branch)" variant="outlined">Edit</VBtn>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>

<style scoped>
.page-title { font-size: clamp(1.9rem, 4vw, 2.65rem); }
.branch-table { border-collapse: collapse; }
.branch-table th, .branch-table td { padding: .75rem clamp(.6rem, 2vw, 1.15rem); }
.branch-table th:first-child { overflow-wrap: anywhere; }
.branch-table tr + tr { border-top: 1px solid var(--line); }
.branch-fields { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: .85rem 1rem; }
.branch-fields label:not(.v-label) { display: grid; gap: .25rem; align-content: start; font-size: .9rem; font-weight: 600; }
.branch-fields textarea { font: inherit; font-weight: 400; resize: vertical; }
.branch-fields input, .branch-fields select { font-weight: 400; }
.address-line { grid-column: 1 / -1; }
.location { min-width: 0; margin: 1rem 0 0; padding: .8rem 0 0; border: 0; }
.location legend { font-weight: 700; padding: 0; }
@media (max-width: 600px) {
  .branch-fields { grid-template-columns: minmax(0, 1fr); }
}
button:disabled { opacity: .55; cursor: not-allowed; }
</style>
