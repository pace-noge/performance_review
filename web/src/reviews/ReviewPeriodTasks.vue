<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { VAlert } from 'vuetify/components/VAlert'
import { VAutocomplete } from 'vuetify/components/VAutocomplete'
import { VBtn } from 'vuetify/components/VBtn'
import { VSelect } from 'vuetify/components/VSelect'
import { VTextField } from 'vuetify/components/VTextField'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'
import { roles } from './reviewTemplates'

type Task = components['schemas']['TaskSummaryDto']
type Correction = components['schemas']['CorrectionInput']['change']
const props = defineProps<{ companyId: string; periodId: string; employees: { id: string; name: string }[] }>()
const path = { company_id: props.companyId, period_id: props.periodId }
const rows = ref<Task[]>([])
const editing = ref<Task>()
const offset = ref(0)
const action = ref<Correction['type']>('waive')
const due = ref('')
const reviewer = ref<string | null>(null)
const reason = ref('')
const busy = ref(false)
const error = ref('')
const notice = ref('')
const states: Record<string, string> = { stage_expired: 'Deadline passed while blocked', blocked: 'Waiting for an earlier stage' }

async function load(page = offset.value) {
  busy.value = true
  error.value = ''
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/review-periods/{period_id}/tasks', { params: { path, query: { offset: page } } })
    if (!data) throw new Error()
    rows.value = data
    offset.value = page
    editing.value = undefined
  } catch { error.value = 'Could not load the review tasks.' }
  finally { busy.value = false }
}
function edit(row: Task) {
  editing.value = row
  action.value = row.availability === 'submitted' ? 'reopen' : 'waive'
  due.value = ''
  reviewer.value = null
  reason.value = ''
  error.value = notice.value = ''
}
async function save() {
  const task = editing.value
  if (!task || busy.value || !reason.value.trim()) return
  let change: Correction = { type: 'waive' }
  if (action.value === 'reopen') {
    change = { type: 'reopen', value: { due_on: due.value || null } }
  } else if (action.value === 'extend') {
    if (!due.value) return
    change = { type: 'extend', value: due.value }
  } else if (action.value === 'reassign') {
    if (!reviewer.value) return
    change = { type: 'reassign', value: reviewer.value }
  }
  busy.value = true
  error.value = ''
  try {
    const { response, error: detail } = await apiClient.POST('/api/companies/{company_id}/review-tasks/{task_id}/correction', {
      params: { path: { company_id: props.companyId, task_id: task.id } },
      body: { revision: task.revision, reason: reason.value.trim(), change },
    })
    if (!response.ok) {
      error.value = detail?.map(issue => issue.message).join(' ') || 'Could not update the task. Its status may have changed.'
      return
    }
    notice.value = action.value === 'reopen' ? 'Submission reopened.' : 'Review task updated.'
    await load()
  } catch { error.value = 'Could not update the task.' }
  finally { busy.value = false }
}
onMounted(() => load())
</script>

<template>
  <section class="grid w-full gap-3 rounded-lg border border-[var(--line)] p-4" aria-label="Review tasks">
    <h3>Review tasks</h3>
    <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
    <VAlert v-if="notice" type="success" variant="tonal">{{ notice }}</VAlert>
    <p v-if="busy" role="status">Loading tasks…</p>
    <p v-else-if="!rows.length">No review tasks on this page.</p>
    <article v-for="row in rows" :key="row.id" class="grid gap-2 border-t border-[var(--line)] pt-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <strong>{{ row.employee }} · {{ roles.find(role => role.value === row.role)?.title ?? row.role }}</strong>
        <VBtn v-if="row.can_reopen" variant="text" :disabled="busy" @click="edit(row)">Reopen submission</VBtn>
        <VBtn v-else-if="!['submitted', 'waived', 'replaced'].includes(row.availability)" variant="text" :disabled="busy" @click="edit(row)">Manage task</VBtn>
      </div>
      <p>{{ row.reviewer }} · {{ row.required ? 'Required' : 'Optional' }} · {{ states[row.availability] ?? row.availability }} · Due {{ row.due_on }}</p>
      <form v-if="editing?.id === row.id" class="grid gap-2" @submit.prevent="save">
        <p v-if="action === 'reopen'">The original reviewer can edit and resubmit their answers. Later stages may wait for this review again.</p>
        <VSelect v-else v-model="action" label="Action" :items="[
          { title: 'Waive task', value: 'waive' }, { title: 'Extend deadline', value: 'extend' },
          ...(row.role === 'self_review' ? [] : [{ title: 'Reassign reviewer', value: 'reassign' }]),
        ]" variant="outlined" hide-details />
        <VTextField v-if="action === 'reopen'" v-model="due" label="New deadline (optional)" type="date" :min="row.due_on" variant="outlined"
          hint="Set a new deadline if the current deadline has passed." persistent-hint />
        <VTextField v-else-if="action === 'extend'" v-model="due" label="New due date" type="date" :min="row.due_on" required variant="outlined" hide-details />
        <VAutocomplete v-if="action === 'reassign'" v-model="reviewer" :items="employees" item-title="name" item-value="id" label="Replacement reviewer" variant="outlined" hide-details />
        <VTextField v-model="reason" label="Audit reason" required maxlength="2000" variant="outlined" hide-details />
        <div class="flex gap-2">
          <VBtn type="submit" color="primary" :loading="busy">{{ action === 'reopen' ? 'Reopen submission' : 'Save change' }}</VBtn>
          <VBtn type="button" variant="text" :disabled="busy" @click="editing = undefined">Cancel</VBtn>
        </div>
      </form>
    </article>
    <div v-if="offset || rows.length === 50" class="flex justify-end gap-2">
      <VBtn variant="outlined" :disabled="!offset || busy" @click="load(offset - 50)">Previous</VBtn>
      <VBtn variant="outlined" :disabled="rows.length < 50 || busy" @click="load(offset + 50)">Next</VBtn>
    </div>
  </section>
</template>
