<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { VBtn } from 'vuetify/components/VBtn'
import { VAlert } from 'vuetify/components/VAlert'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'
import { roles } from './reviewTemplates'
import ReviewTemplatePreview from './ReviewTemplatePreview.vue'

type Summary = components['schemas']['TaskSummaryDto']
type Task = components['schemas']['TaskDetailDto']
const { companyId } = defineProps<{ companyId: string }>()
const path = { company_id: companyId }
const rows = ref<Summary[]>([])
const task = ref<Task>()
const offset = ref(0)
const busy = ref(false)
const notice = ref('')
const error = ref('')
const statuses: Record<string, string> = {
  available: 'Available', scheduled: 'Scheduled', blocked: 'Waiting for an earlier stage',
  submitted: 'Submitted', expired: 'Closed for submission', stage_expired: 'Window ended while waiting for an earlier stage',
  waived: 'Waived', closed: 'Closed',
}

async function load(page = offset.value) {
  busy.value = true
  error.value = ''
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/my-reviews', { params: { path, query: { offset: page } } })
    if (!data) throw new Error()
    rows.value = data
    offset.value = page
  } catch { error.value = 'Could not load your reviews.' }
  finally { busy.value = false }
}

async function open(id: string) {
  busy.value = true
  error.value = ''
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/my-reviews/{task_id}', { params: { path: { ...path, task_id: id } } })
    if (!data) throw new Error()
    task.value = data
  } catch { error.value = 'Could not open this review.' }
  finally { busy.value = false }
}
async function saved(submitted: boolean) {
  if (!task.value) return
  notice.value = submitted ? 'Review submitted.' : 'Private draft saved.'
  await open(task.value.summary.id)
}
function back() { task.value = undefined; notice.value = ''; void load() }
onMounted(() => load())
</script>

<template>
  <div class="page-top">
    <h1 class="page-heading">{{ task ? task.summary.employee + ' · ' + task.summary.period : 'My Reviews' }}</h1>
    <VBtn v-if="task" variant="outlined" :disabled="busy" @click="back">All my reviews</VBtn>
  </div>
  <VAlert v-if="notice" type="success" variant="tonal" class="mb-3">{{ notice }}</VAlert>
  <VAlert v-if="error" type="error" variant="tonal" class="mb-3">{{ error }}</VAlert>
  <section v-if="task?.goals.length" class="editor-panel mb-3">
    <h2>Goals at launch</h2>
    <ul>
      <li v-for="(goal, index) in task.goals" :key="index">
        {{ goal.title }} · {{ goal.outcome?.replaceAll('_', ' ') ?? 'No closeout' }}<span v-if="goal.progress != null"> · {{ goal.progress }}%</span>
      </li>
    </ul>
  </section>
  <ReviewTemplatePreview v-if="task" :key="task.summary.id + ':' + task.summary.revision" :company-id="companyId" :definition="task.template" :task="task" @saved="saved" />
  <section v-else class="editor-panel">
    <p v-if="busy" role="status">Loading reviews…</p>
    <p v-else-if="!rows.length">No review tasks assigned.</p>
    <article v-for="row in rows" :key="row.id" class="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--line)] pt-3">
      <div>
        <h2 class="text-base">{{ row.employee }} · {{ roles.find(role => role.value === row.role)?.title ?? row.role }}</h2>
        <p>{{ row.period }} · {{ statuses[row.availability] ?? row.availability }}</p>
        <p>Opens {{ row.opens_on }} · Due {{ row.due_on }}</p>
      </div>
      <VBtn v-if="['available', 'submitted', 'expired'].includes(row.availability)" variant="tonal" :disabled="busy" @click="open(row.id)">
        {{ row.availability === 'available' ? 'Open review' : 'View review' }}
      </VBtn>
    </article>
    <div v-if="offset || rows.length === 50" class="flex justify-end gap-2">
      <VBtn variant="outlined" :disabled="!offset || busy" @click="load(offset - 50)">Previous</VBtn>
      <VBtn variant="outlined" :disabled="rows.length < 50 || busy" @click="load(offset + 50)">Next</VBtn>
    </div>
  </section>
</template>
