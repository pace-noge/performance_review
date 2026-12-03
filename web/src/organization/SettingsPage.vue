<script setup lang="ts">
import FieldSelect from '../components/FieldSelect.vue'
import { computed, onMounted, ref } from 'vue'
import { VBtn } from 'vuetify/components/VBtn'
import { VCheckbox } from 'vuetify/components/VCheckbox'
import { VTextField } from 'vuetify/components/VTextField'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'
import type { SettingsSection } from './settingsSections'

type Profile = components['schemas']['ProfileDto']
type Settings = components['schemas']['SettingsDto']
type Directory = components['schemas']['DirectoryDto']
type Policy = components['schemas']['PolicyDto']
type Stage = components['schemas']['StageDto']
type Selector = components['schemas']['SelectorDto']
const props = defineProps<{ companyId: string; companyAdmin: boolean; section: SettingsSection }>()
const path = { company_id: props.companyId }
const categoryName = ref('')
const categoryParent = ref('')
const rootCategories = computed(() => settings.value?.goal_categories?.filter(item => !item.parent_id) ?? [])
const progressDates = ref<components['schemas']['ProgressDateSettingsDto']>()
const goalTypes = [
  { key: 'individual', label: 'Individual' }, { key: 'team', label: 'Team' },
  { key: 'organization', label: 'Organization' }, { key: 'company', label: 'Company' },
] as const
const settings = ref<Settings>()
const directory = ref<Directory>()
const profile = ref<Profile>()
const scope = ref('')
const workflow = ref<components['schemas']['WorkflowDto']>('goal_creation')
const goalWorkflow = computed(() => workflow.value !== 'kpi_creation' && workflow.value !== 'kpi_target_change')
const mode = ref<'inherit' | 'off' | 'custom'>('off')
const parallel = ref(false)
const stages = ref<Stage[]>([])
const busy = ref(false)
const error = ref('')
const notice = ref('')
const inherited = computed(() => settings.value?.policies.find(p => !p.branch_id && p.workflow === workflow.value))
const positionOptions = computed(() => directory.value?.positions.filter(item => !scope.value || item.branch_id === scope.value) ?? [])

function chooseScope() {
  const policy = settings.value?.policies.find(item => item.workflow === workflow.value && (item.branch_id ?? '') === scope.value)
  parallel.value = policy?.parallel ?? false
  mode.value = policy ? (policy.enabled ? 'custom' : 'off') : scope.value ? 'inherit' : 'off'
  stages.value = policy?.stages.map(stage => ({ ...stage, selectors: stage.selectors.map(selector => ({ ...selector })) })) ?? []
}
async function load() {
  try {
    const [config, org] = await Promise.all([
      apiClient.GET('/api/companies/{company_id}/settings', { params: { path } }),
      props.section.id === 'approval-policies'
        ? apiClient.GET('/api/companies/{company_id}/organization', { params: { path } })
        : undefined,
    ])
    if (!config.data || (props.section.id === 'approval-policies' && !org?.data)) throw new Error()
    settings.value = config.data
    if (props.section.id === 'goal-progress-dates') progressDates.value = { ...config.data.progress_dates }
    if (props.section.id === 'company-profile') profile.value = { ...config.data.profile }
    if (org?.data) {
      directory.value = org.data
      if (!props.companyAdmin && !scope.value) scope.value = org.data.branches[0]?.id ?? ''
      chooseScope()
    }
  } catch { error.value = 'Could not load company settings.' }
}
function addStage() {
  stages.value.push({ all_required: true, selectors: [{ kind: 'manager' }] })
}
function moveStage(index: number, offset: number) {
  const target = index + offset
  const first = stages.value[index]
  const second = stages.value[target]
  if (first && second) [stages.value[index], stages.value[target]] = [second, first]
}
function changeKind(stage: Stage, index: number, event: Event) {
  const kind = (event.target as HTMLSelectElement).value as Selector['kind']
  stage.selectors[index] = kind === 'manager' || kind === 'goal_owner' ? { kind } : { kind, id: '' }
}
async function addCategory() {
  if (!categoryName.value.trim() || busy.value) return
  busy.value = true
  error.value = notice.value = ''
  try {
    const { response } = await apiClient.POST('/api/companies/{company_id}/settings/goal-categories', {
      params: { path }, body: { name: categoryName.value, parent_id: categoryParent.value || null },
    })
    if (response.status === 422) { error.value = 'Enter a unique name for the selected parent category.'; return }
    if (!response.ok) throw new Error()
    categoryName.value = ''
    await load()
    notice.value = 'Goal category saved.'
  } catch {
    error.value = 'Could not save the goal category.'
  } finally {
    busy.value = false
  }
}
async function saveProgressDates() {
  if (!progressDates.value || busy.value) return
  busy.value = true
  error.value = notice.value = ''
  try {
    const { response } = await apiClient.PUT('/api/companies/{company_id}/settings/goal-progress-dates', {
      params: { path }, body: progressDates.value,
    })
    if (!response.ok) throw new Error()
    notice.value = 'Goal progress date settings saved.'
  } catch {
    error.value = 'Could not save goal progress date settings.'
  } finally {
    busy.value = false
  }
}
async function saveProfile() {
  if (!profile.value || busy.value) return
  busy.value = true
  error.value = notice.value = ''
  try {
    const { response } = await apiClient.PUT('/api/companies/{company_id}/settings', { params: { path }, body: profile.value })
    if (!response.ok) throw new Error()
    notice.value = 'Company profile saved.'
  } catch { error.value = 'Check the profile fields, unique code, and time zone.' }
  finally { busy.value = false }
}
async function savePolicy() {
  if (busy.value) return
  busy.value = true
  error.value = notice.value = ''
  const body: Policy = { workflow: workflow.value, parallel: mode.value === 'custom' ? stages.value.length > 1 && parallel.value : null, branch_id: scope.value || null, enabled: mode.value === 'inherit' ? null : mode.value === 'custom', stages: mode.value === 'custom' ? stages.value : [] }
  try {
    const { response } = await apiClient.PUT('/api/companies/{company_id}/settings/approvals', { params: { path }, body })
    if (!response.ok) throw new Error()
    notice.value = 'Approval policy saved.'
    await load()
  } catch { error.value = 'Could not save approval policy. Check that each stage has an approver and each selection is valid.' }
  finally { busy.value = false }
}
onMounted(load)
</script>

<template>
  <h1 class="page-heading">{{ section.title }}</h1>
  <p v-if="error" class="alert mb-4" role="alert">{{ error }}</p>
  <p v-if="notice" class="mb-4 text-emerald-800" role="status">{{ notice }}</p>
  <p v-if="!settings && !error" role="status">Loading settings…</p>
  <form v-if="section.id === 'company-profile' && profile" class="editor-panel mb-5" @submit.prevent="saveProfile">
    <VTextField v-model="profile.display_name" label="Display name" variant="outlined" density="compact" hide-details required maxlength="120" :disabled="busy" />
    <VTextField v-model="profile.legal_name" label="Legal name" variant="outlined" density="compact" hide-details required maxlength="120" :disabled="busy" />
    <VTextField v-model="profile.code" label="Company code" variant="outlined" density="compact" hide-details required maxlength="120" :disabled="busy" />
    <VTextField v-model="profile.time_zone" label="Time zone" variant="outlined" density="compact" hide-details required placeholder="Asia/Jakarta" :disabled="busy" />
    <VBtn type="submit" class="justify-self-start" color="primary" variant="flat" :loading="busy">Save profile</VBtn>
  </form>
  <form v-if="section.id === 'goal-categories' && settings" class="editor-panel mb-5" @submit.prevent="addCategory">
    <ul v-if="rootCategories.length" class="m-0 grid list-none gap-2 p-0">
      <li v-for="category in rootCategories" :key="category.id">
        <strong>{{ category.name }}</strong>
        <ul class="m-0 pl-5">
          <li v-for="child in settings.goal_categories.filter(item => item.parent_id === category.id)" :key="child.id">{{ child.name }}</li>
        </ul>
      </li>
    </ul>
    <div class="grid gap-4 sm:grid-cols-2">
      <label>Parent category
        <FieldSelect v-model="categoryParent" :disabled="busy">
          <option value="">None (top-level category)</option>
          <option v-for="item in rootCategories" :key="item.id" :value="item.id">{{ item.name }}</option>
        </FieldSelect>
      </label>
      <VTextField v-model="categoryName" :label="categoryParent ? 'Subcategory name' : 'Category name'"
        variant="outlined" density="compact" hide-details required maxlength="120" :disabled="busy" />
    </div>
    <VBtn type="submit" class="justify-self-start" color="primary" variant="flat" :loading="busy">{{ categoryParent ? 'Add subcategory' : 'Add category' }}</VBtn>
  </form>
  <form v-if="section.id === 'goal-progress-dates' && progressDates" class="editor-panel mb-5" @submit.prevent="saveProgressDates">
    <fieldset class="m-0 grid gap-2 border-0 p-0" :disabled="busy">
      <legend class="mb-2 text-sm text-slate-600">Require an effective date when updating progress</legend>
      <VCheckbox v-for="type in goalTypes" :key="type.key" v-model="progressDates[type.key]" :label="type.label" color="primary" density="compact" hide-details :disabled="busy" />
    </fieldset>
    <VBtn type="submit" class="justify-self-start" color="primary" variant="flat" :loading="busy">Save progress date settings</VBtn>
  </form>
  <p v-if="section.id === 'approval-policies' && directory && !companyAdmin && !directory.branches.length">You don’t manage any branches with approval policies.</p>
  <form v-if="section.id === 'approval-policies' && settings && directory && (companyAdmin || directory.branches.length)" class="editor-panel" @submit.prevent="savePolicy">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <span class="status-label">{{ mode === 'inherit' ? 'Inherits company policy' : scope ? 'Branch override' : 'Company default' }}</span>
    </div>
    <div class="grid gap-4 sm:grid-cols-2">
    <label>Workflow <FieldSelect v-model="workflow" :disabled="busy" @change="chooseScope">
      <option value="goal_creation">Single-owner Goal creation</option>
      <option value="kpi_creation">Multi-employee Goal creation</option>
      <option value="kpi_target_change">Assigned Goal target changes</option>
      <option value="goal_edit">Goal edits</option>
      <option value="goal_progress">Goal progress updates</option>
    </FieldSelect></label>
    <label>Policy scope <FieldSelect aria-label="Policy scope" v-model="scope" :disabled="busy" @change="chooseScope">
      <option v-if="companyAdmin" value="">Company default</option>
      <option v-for="branch in directory.branches" :key="branch.id" :value="branch.id">{{ branch.name }}</option>
    </FieldSelect></label>
    </div>
    <label>Approval <FieldSelect aria-label="Approval" v-model="mode" :disabled="busy" @change="mode === 'custom' && !stages.length && addStage()">
      <option v-if="scope" value="inherit">Inherit company policy</option>
      <option value="off">Approval off</option><option value="custom">Custom policy</option>
    </FieldSelect></label>
    <template v-if="mode === 'inherit'">
      <p>Company approval is {{ inherited?.enabled ? 'on' : 'off' }}.</p>
      <p v-if="inherited?.enabled && inherited.stages.length > 1">{{ inherited.parallel ? 'In parallel' : 'In order' }}</p>
      <ol v-if="inherited?.enabled" class="m-0 pl-5 text-sm">
        <li v-for="(stage, index) in inherited.stages" :key="index">
          Stage {{ index + 1 }} · {{ stage.all_required ? 'All approvers' : 'At least one approver' }} ·
          {{ stage.selectors.map(selector => {
            if (selector.kind === 'manager') return goalWorkflow ? 'Goal owner’s direct manager' : 'Direct managers'
            if (selector.kind === 'goal_owner') return 'Goal owner'
            const options = selector.kind === 'employee' ? settings?.employees : selector.kind === 'job' ? directory?.jobs : directory?.positions
            return options?.find(item => item.id === selector.id)?.name ?? selector.kind
          }).join(', ') }}
        </li>
      </ol>
    </template>
    <template v-if="mode === 'custom'">
      <label v-if="stages.length > 1">Approval order
        <FieldSelect v-model="parallel" :disabled="busy">
          <option :value="false">In order</option>
          <option :value="true">In parallel</option>
        </FieldSelect>
      </label>
      <details v-for="(stage, index) in stages" :key="index" class="policy-stage" @invalid.capture="($event.currentTarget as HTMLDetailsElement).open = true">
        <summary>Stage {{ index + 1 }} <span class="ml-2 text-sm font-normal text-slate-600">{{ stage.all_required ? 'All approvers' : 'At least one approver' }} · {{ stage.selectors.length }} {{ stage.selectors.length === 1 ? 'rule' : 'rules' }}</span></summary>
        <fieldset class="m-0 grid gap-3 border-0 p-4" :disabled="busy">
        <label>Completion rule <FieldSelect aria-label="Completion rule" v-model="stage.all_required">
          <option :value="true">All approvers</option><option :value="false">At least one approver</option>
        </FieldSelect></label>
        <div v-for="(selector, selectorIndex) in stage.selectors" :key="selectorIndex" class="flex flex-wrap items-end gap-2">
          <label>Approver type <FieldSelect aria-label="Approver type" :value="selector.kind" @change="changeKind(stage, selectorIndex, $event)">
            <option value="manager">{{ goalWorkflow ? 'Goal owner’s direct manager' : 'Direct managers of assigned employees' }}</option>
            <option v-if="goalWorkflow" value="goal_owner">Goal owner</option>
            <option value="employee">Named employee</option><option value="job">Job</option><option value="position">Position</option>
          </FieldSelect></label>
          <label v-if="selector.kind !== 'manager' && selector.kind !== 'goal_owner'">Selection <FieldSelect aria-label="Selection" v-model="selector.id" required>
            <option value="" disabled>Choose approver</option>
            <option v-for="item in selector.kind === 'employee' ? settings.employees : selector.kind === 'job' ? directory.jobs : positionOptions" :key="item.id" :value="item.id">{{ item.name }}</option>
          </FieldSelect></label>
          <VBtn type="button" variant="outlined" size="small" :disabled="stage.selectors.length <= 1" @click="stage.selectors.splice(selectorIndex, 1)">Remove approver</VBtn>
        </div>
        <div class="flex flex-wrap gap-2">
          <VBtn type="button" variant="outlined" size="small" :disabled="stage.selectors.length >= 50" @click="stage.selectors.push({ kind: 'manager' })">Add approver</VBtn>
          <VBtn type="button" variant="outlined" size="small" :disabled="index === 0" @click="moveStage(index, -1)">Move up</VBtn>
          <VBtn type="button" variant="outlined" size="small" :disabled="index === stages.length - 1" @click="moveStage(index, 1)">Move down</VBtn>
          <VBtn type="button" variant="outlined" size="small" :disabled="stages.length <= 1" @click="stages.splice(index, 1)">Remove stage</VBtn>
        </div>
        </fieldset>
      </details>
      <VBtn type="button" variant="outlined" size="small" class="justify-self-start" :disabled="stages.length >= 20" @click="addStage">Add stage</VBtn>
    </template>
    <VBtn type="submit" class="justify-self-start" color="primary" variant="flat" :loading="busy">Save approval policy</VBtn>
  </form>
</template>
