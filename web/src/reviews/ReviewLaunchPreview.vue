<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { VAlert } from 'vuetify/components/VAlert'
import { VAutocomplete } from 'vuetify/components/VAutocomplete'
import { VBtn } from 'vuetify/components/VBtn'
import { VCheckbox } from 'vuetify/components/VCheckbox'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'
import { roles, type Role } from './reviewTemplates'

type PreviewRole = components['schemas']['PreviewRoleDto']
type Employee = components['schemas']['PreviewEmployeeDto']
const props = defineProps<{ companyId: string; periodId: string; employees: { id: string; name: string }[] }>()
const emit = defineEmits<{ launched: [] }>()
const acknowledge = ref(false)
const path = { company_id: props.companyId, period_id: props.periodId }
const preview = ref<components['schemas']['LaunchPreviewDto']>()
const editing = ref<{ employee: string; role: Role }>()
const ids = ref<string[]>([])
const optional = ref<string[]>([])
const offset = ref(0)
const busy = ref(false)
const error = ref('')
const notice = ref('')

function roleTitle(role: string) {
  return roles.find(item => item.value === role)?.title ?? role
}
function edit(employee: Employee, role: PreviewRole) {
  editing.value = { employee: employee.id, role: role.role as Role }
  const current = role.reviewers.filter(item => ['direct', 'approved'].includes(item.status))
  ids.value = current.map(item => item.reviewer_id)
  optional.value = current.filter(item => !item.required).map(item => item.reviewer_id)
  error.value = ''
  notice.value = ''
}
async function load(nextOffset = offset.value) {
  busy.value = true
  error.value = ''
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/review-periods/{period_id}/launch-preview', {
      params: { path, query: { offset: nextOffset } },
    })
    if (!data) throw new Error()
    preview.value = data
    offset.value = nextOffset
    editing.value = undefined
  } catch { error.value = 'Could not load the launch preview.' }
  finally { busy.value = false }
}
async function save() {
  if (!editing.value || busy.value) return
  busy.value = true
  error.value = ''
  try {
    const { response } = await apiClient.PUT('/api/companies/{company_id}/review-periods/{period_id}/reviewers/{employee_id}', {
      params: { path: { ...path, employee_id: editing.value.employee } },
      body: { role: editing.value.role, reviewers: ids.value.map(id => ({ id, required: !optional.value.includes(id) })) },
    })
    if (!response.ok) throw new Error()
    notice.value = 'Reviewer assignments saved.'
    await load()
  } catch { error.value = 'Could not save the assignments. Check the reviewer limits and refresh the draft.' }
  finally { busy.value = false }
}
async function decide(employee: string, peer: string, approve: boolean) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    const { response } = await apiClient.PUT('/api/companies/{company_id}/review-periods/{period_id}/peer-nominations/{employee_id}/{peer_id}', {
      params: { path: { ...path, employee_id: employee, peer_id: peer } }, body: { approve },
    })
    if (!response.ok) throw new Error()
    notice.value = approve ? 'Nomination approved.' : 'Nomination declined.'
    await load()
  } catch { error.value = 'Could not save the decision. Refresh the preview and try again.' }
  finally { busy.value = false }
}
async function launch() {
  if (busy.value || !preview.value) return
  busy.value = true
  error.value = ''
  try {
    const { response, error: detail } = await apiClient.POST('/api/companies/{company_id}/review-periods/{period_id}/launch', {
      params: { path }, body: { allow_missing_scores: acknowledge.value },
    })
    if (!response.ok) {
      error.value = detail?.map(issue => issue.message).join(' ') || 'Could not launch the period.'
      return
    }
    emit('launched')
  } catch { error.value = 'Could not launch the period.' }
  finally { busy.value = false }
}
onMounted(() => load())
</script>

<template>
  <section class="grid w-full gap-3 rounded-lg border border-[var(--line)] p-4" aria-label="Reviewers and launch preview" :aria-busy="busy">
    <h3 class="m-0">Reviewers and launch preview</h3>
    <p v-if="busy" role="status">Loading…</p>
    <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
    <VAlert v-if="notice" type="success" variant="tonal">{{ notice }}</VAlert>
    <VAlert v-for="blocker in preview?.blockers" :key="blocker" type="warning" variant="tonal">{{ blocker }}</VAlert>
    <div v-if="preview" class="grid gap-2">
      <div class="flex flex-wrap items-center gap-2">
        <VBtn color="primary" :disabled="busy || !!preview.blockers.length || !!editing" @click="launch">Launch period</VBtn>
        <VCheckbox v-model="acknowledge" label="Allow launch with missing goal scores" density="compact" hide-details />
      </div>
      <p>Launch locks the roster and templates and creates reviewer tasks for the configured dates.</p>
    </div>
    <article v-for="employee in preview?.employees" :key="employee.id" class="grid gap-3 border-t border-[var(--line)] pt-3">
      <h4 class="m-0">{{ employee.name }}</h4>
      <p v-if="!employee.active" class="text-error">This employee record is inactive. Remove the employee from the roster or reactivate their record.</p>
      <p v-else-if="!employee.available && employee.roles.some(role => role.role === 'self_review')" class="text-error">
        Self-review requires a linked, active user with Employee access.
      </p>
      <div class="grid gap-3 lg:grid-cols-2">
        <section v-for="role in employee.roles" :key="role.role" class="grid gap-2 rounded-lg border border-[var(--line)] p-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <strong>{{ roleTitle(role.role) }}</strong>
            <VBtn v-if="role.role !== 'self_review' && !(editing?.employee === employee.id && editing.role === role.role)" size="small" variant="text" :disabled="busy" @click="edit(employee, role)">Assign reviewers</VBtn>
          </div>
          <p>{{ role.template ? role.template + ' · v' + role.version : 'Template unavailable' }} · {{ role.opens_on ?? 'No opening date' }} to {{ role.due_on ?? 'No due date' }}</p>
          <p v-if="role.needs_reviewers" class="text-error">Reviewer setup needs attention.</p>
          <p v-if="role.goals_eligible != null">{{ role.goals_eligible }} eligible closed goals · {{ role.goals_needing_closeout }} awaiting closeout · {{ role.goals_excluded }} dropped or without final progress</p>
          <p v-if="role.score_input_missing" class="text-error">No eligible goal score.</p>
          <ul v-if="role.reviewers.length" class="grid gap-2">
            <li v-for="reviewer in role.reviewers" :key="reviewer.reviewer_id" class="flex flex-wrap items-center gap-2">
              <span>{{ reviewer.name }} · {{ reviewer.status }} · {{ reviewer.required ? 'Required' : 'Optional' }}{{ reviewer.available ? '' : ' · Needs an active employee record and linked user with Employee access' }}</span>
              <template v-if="reviewer.status === 'pending'">
                <VBtn size="small" variant="tonal" color="primary" :disabled="busy" @click="decide(employee.id, reviewer.reviewer_id, true)">Approve</VBtn>
                <VBtn size="small" variant="text" :disabled="busy" @click="decide(employee.id, reviewer.reviewer_id, false)">Decline</VBtn>
              </template>
            </li>
          </ul>
          <form v-if="editing?.employee === employee.id && editing.role === role.role" class="grid gap-2" @submit.prevent="save">
            <VAutocomplete v-if="role.role === 'manager'" :model-value="ids[0] ?? null" @update:model-value="value => { ids = value ? [value] : [] }"
              :items="employees.filter(item => item.id !== employee.id)" item-title="name" item-value="id" label="Manager override" variant="outlined" clearable
              hint="Clear the override to use the employee’s current direct manager." persistent-hint />
            <template v-else>
              <VAutocomplete v-model="ids" :items="employees.filter(item => item.id !== employee.id)" item-title="name" item-value="id" label="Reviewers" variant="outlined" multiple chips hide-details />
              <VCheckbox v-for="id in ids" :key="id" v-model="optional" :value="id" :label="'Make ' + (employees.find(item => item.id === id)?.name ?? id) + ' optional'" hide-details />
              <p v-if="role.role === 'peer' && role.reviewers.some(item => item.status !== 'direct')">Saving a direct peer list replaces the existing nominations.</p>
            </template>
            <div class="flex gap-2">
              <VBtn type="submit" size="small" color="primary" :loading="busy">Save assignments</VBtn>
              <VBtn variant="text" size="small" :disabled="busy" @click="editing = undefined">Cancel</VBtn>
            </div>
          </form>
        </section>
      </div>
    </article>
    <div v-if="offset || preview?.has_more" class="flex justify-end gap-2">
      <VBtn variant="outlined" :disabled="!offset || busy" @click="load(offset - 50)">Previous</VBtn>
      <VBtn variant="outlined" :disabled="!preview?.has_more || busy" @click="load(offset + 50)">Next</VBtn>
    </div>
  </section>
</template>
