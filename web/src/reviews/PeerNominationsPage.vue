<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { VAlert } from 'vuetify/components/VAlert'
import { VAutocomplete } from 'vuetify/components/VAutocomplete'
import { VBtn } from 'vuetify/components/VBtn'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

type Task = components['schemas']['NominationTaskDto']
type Candidate = components['schemas']['CandidateDto']
type Approval = components['schemas']['PendingNominationDto']
const { companyId } = defineProps<{ companyId: string }>()
const path = { company_id: companyId }
const tasks = ref<Task[]>([])
const approvals = ref<Approval[]>([])
const approvalOffset = ref(0)
const editing = ref<Task>()
const peers = ref<string[]>([])
const search = ref('')
const pickerOpen = ref(false)
const candidates = ref<Candidate[]>([])
const remembered = ref<Candidate[]>([])
const items = computed(() => [
  ...remembered.value.filter(item => !candidates.value.some(candidate => candidate.id === item.id)),
  ...candidates.value,
])
const searching = ref(false)
const busy = ref(false)
const error = ref('')
const searchError = ref('')
const notice = ref('')

async function load(offset = approvalOffset.value) {
  busy.value = true
  error.value = ''
  try {
    const [nominations, pending] = await Promise.all([
      apiClient.GET('/api/companies/{company_id}/review-peer-nominations', { params: { path } }),
      apiClient.GET('/api/companies/{company_id}/review-peer-nomination-approvals', { params: { path, query: { offset } } }),
    ])
    if (!nominations.data || !pending.data) throw new Error()
    tasks.value = nominations.data
    approvals.value = pending.data
    approvalOffset.value = offset
  } catch { error.value = 'Could not load peer nominations.' }
  finally { busy.value = false }
}
function edit(task: Task) {
  peers.value = task.choices.map(choice => choice.reviewer_id)
  remembered.value = task.choices.map(choice => ({ id: choice.reviewer_id, name: choice.name }))
  candidates.value = []
  search.value = ''
  editing.value = task
  notice.value = ''
}
watch([editing, search], ([task, q], _, onCleanup) => {
  if (!task) return
  const controller = new AbortController()
  searching.value = true
  searchError.value = ''
  const timer = window.setTimeout(async () => {
    try {
      const { data } = await apiClient.GET('/api/companies/{company_id}/review-periods/{period_id}/peer-candidates', {
        params: { path: { ...path, period_id: task.period_id }, query: { q } }, signal: controller.signal,
      })
      if (!data) throw new Error()
      if (!controller.signal.aborted) candidates.value = data
    } catch { if (!controller.signal.aborted) searchError.value = 'Could not search for colleagues.' }
    finally { if (!controller.signal.aborted) searching.value = false }
  }, 200)
  onCleanup(() => { window.clearTimeout(timer); controller.abort(); searching.value = false })
})
function choose(ids: string[]) {
  remembered.value = items.value.filter(item => ids.includes(item.id))
  peers.value = ids
  pickerOpen.value = false
}
async function save() {
  if (!editing.value || busy.value) return
  busy.value = true
  error.value = ''
  try {
    const { response } = await apiClient.PUT('/api/companies/{company_id}/review-periods/{period_id}/peer-nominations', {
      params: { path: { ...path, period_id: editing.value.period_id } }, body: { peers: peers.value },
    })
    if (!response.ok) throw new Error()
    editing.value = undefined
    notice.value = 'Peer nominations submitted.'
    await load()
  } catch { error.value = 'Could not submit these nominations. Check the limits and whether nominations are still open.' }
  finally { busy.value = false }
}
async function decide(row: Approval, approve: boolean) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  notice.value = ''
  try {
    const { response } = await apiClient.PUT('/api/companies/{company_id}/review-periods/{period_id}/peer-nominations/{employee_id}/{peer_id}', {
      params: { path: { ...path, period_id: row.period_id, employee_id: row.employee_id, peer_id: row.peer_id } },
      body: { approve },
    })
    if (!response.ok) throw new Error()
    notice.value = approve ? 'Nomination approved.' : 'Nomination declined.'
    await load()
  } catch { error.value = 'Could not save the decision. Refresh and try again.' }
  finally { busy.value = false }
}
onMounted(() => load())
</script>

<template>
  <section class="grid gap-4" :aria-busy="busy">
    <h1 class="page-heading">Peer nominations</h1>
    <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
    <VAlert v-if="notice" type="success" variant="tonal">{{ notice }}</VAlert>
    <p v-if="busy" role="status">Loading…</p>
    <section class="editor-panel">
      <h2>My nominations</h2>
      <p v-if="!busy && !tasks.length">No nomination requests.</p>
      <article v-for="task in tasks" :key="task.period_id" class="grid gap-2 border-t border-[var(--line)] py-3">
        <h3>{{ task.period }}</h3>
        <p>Nomination window · {{ task.opens_on }} to {{ task.closes_on }} · {{ task.min_peers }} to {{ task.max_peers }} peers</p>
        <ul v-if="task.choices.length">
          <li v-for="choice in task.choices" :key="choice.reviewer_id">{{ choice.name }} · {{ choice.status }}</li>
        </ul>
        <p v-else-if="!task.can_edit">No peers were nominated.</p>
        <VBtn v-if="task.can_edit && editing?.period_id !== task.period_id" class="justify-self-start" color="primary" variant="tonal" :disabled="busy"
          @click="edit(task)">{{ task.choices.length ? 'Edit nominations' : 'Nominate peers' }}</VBtn>
        <form v-if="editing?.period_id === task.period_id" class="grid gap-2" @submit.prevent="save">
          <VAutocomplete :model-value="peers" v-model:search="search" v-model:menu="pickerOpen" :items="items" item-title="name" item-value="id" label="Search colleagues"
            multiple chips closable-chips hide-selected no-filter variant="outlined" :loading="searching" :error-messages="searchError ? [searchError] : []" @update:model-value="choose" />
          <div class="flex gap-2">
            <VBtn type="submit" color="primary" :loading="busy" :disabled="peers.length < task.min_peers || peers.length > task.max_peers">Submit nominations</VBtn>
            <VBtn variant="text" :disabled="busy" @click="editing = undefined">Cancel</VBtn>
          </div>
        </form>
      </article>
    </section>
    <section v-if="approvals.length || approvalOffset" class="editor-panel">
      <h2>Pending approvals</h2>
      <article v-for="row in approvals" :key="[row.period_id,row.employee_id,row.peer_id].join(':')" class="grid gap-2 border-t border-[var(--line)] py-3">
        <p><strong>{{ row.employee }}</strong> nominated {{ row.peer }} for {{ row.period }}.</p>
        <p>Approve by {{ row.approve_by }}</p>
        <div class="flex gap-2">
          <VBtn size="small" color="primary" variant="tonal" :disabled="busy" @click="decide(row, true)">Approve</VBtn>
          <VBtn size="small" variant="text" :disabled="busy" @click="decide(row, false)">Decline</VBtn>
        </div>
      </article>
      <div v-if="approvalOffset || approvals.length === 50" class="flex justify-end gap-2">
        <VBtn variant="outlined" :disabled="!approvalOffset || busy" @click="load(approvalOffset - 50)">Previous</VBtn>
        <VBtn variant="outlined" :disabled="approvals.length < 50 || busy" @click="load(approvalOffset + 50)">Next</VBtn>
      </div>
    </section>
  </section>
</template>
