<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { VAlert } from 'vuetify/components/VAlert'
import { VBtn } from 'vuetify/components/VBtn'
import { VCard, VCardText } from 'vuetify/components/VCard'
import { VDialog } from 'vuetify/components/VDialog'
import { VTable } from 'vuetify/components/VTable'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

type Schema = components['schemas']
type Inbox = Schema['KpiInboxItemDto']
type Review = { item: Inbox; stage: number } & (
  | { kind: 'branch'; detail: Schema['KpiBranchApprovalDto'] }
  | { kind: 'target_revision'; detail: Schema['KpiTargetApprovalDto'] }
)
const { companyId, inbox } = defineProps<{ companyId: string; inbox: boolean }>()
const path = { company_id: companyId }
const approvals = ref<Inbox[]>([])
const assignments = ref<Schema['EmployeeKpiDto'][]>([])
const review = ref<Review>()
const hasMore = ref(false)
const offset = ref(0)
const busy = ref(false)
const loaded = ref(false)
const error = ref('')
const notice = ref('')
async function perform(action: () => Promise<void>) {
  busy.value = true
  error.value = ''
  try { await action() }
  catch (cause) { error.value = cause instanceof Error ? cause.message : 'Could not connect to the KPI service.' }
  finally { busy.value = false }
}
async function load(next: number) {
  if (inbox) {
    const { data, error } = await apiClient.GET('/api/companies/{company_id}/kpi-approval-inbox', { params: { path, query: { offset: next } } })
    if (!data) throw new Error(error?.message ?? 'Could not load KPI approvals.')
    approvals.value = data.items
    hasMore.value = data.has_more
  } else {
    const { data, error } = await apiClient.GET('/api/companies/{company_id}/my-kpis', { params: { path, query: { offset: next } } })
    if (!data) throw new Error(error?.message ?? 'Could not load your KPIs.')
    assignments.value = data.items
    hasMore.value = data.has_more
  }
  offset.value = next
  loaded.value = true
}
function go(next: number) { return perform(() => load(next)) }
onMounted(() => go(0))
async function open(item: Inbox, stage: number) {
  await perform(async () => {
    notice.value = ''
    const request = item.request
    if (request.kind === 'branch') {
      const { data, error } = await apiClient.GET('/api/companies/{company_id}/kpis/{kpi_id}/branches/{branch_id}/approval', {
        params: { path: { ...path, kpi_id: request.kpi_id, branch_id: request.branch_id } },
      })
      if (!data) throw new Error(error?.message ?? 'Could not load this branch request.')
      review.value = { item, stage, kind: request.kind, detail: data }
    } else {
      const { data, error } = await apiClient.GET('/api/companies/{company_id}/kpi-target-revisions/{revision_id}', {
        params: { path: { ...path, revision_id: request.revision_id } },
      })
      if (!data) throw new Error(error?.message ?? 'Could not load this target request.')
      review.value = { item, stage, kind: request.kind, detail: data }
    }
  })
}
async function vote(decision: Schema['KpiVoteDto']) {
  const current = review.value
  if (!current) return
  await perform(async () => {
    const request = current.item.request
    const body = { stage: current.stage, decision }
    const result = request.kind === 'branch'
      ? await apiClient.POST('/api/companies/{company_id}/kpis/{kpi_id}/branches/{branch_id}/approval', {
        params: { path: { ...path, kpi_id: request.kpi_id, branch_id: request.branch_id } }, body,
      })
      : await apiClient.POST('/api/companies/{company_id}/kpi-target-revisions/{revision_id}', {
        params: { path: { ...path, revision_id: request.revision_id } }, body,
      })
    if (result.error) throw new Error(result.error.message)
    review.value = undefined
    notice.value = 'Decision recorded.'
    await load(0)
  })
}
function inboxKey(item: Inbox) {
  const request = item.request
  return request.kind === 'branch' ? request.kpi_id + '/' + request.branch_id : request.revision_id
}
</script>

<template>
  <div class="grid gap-5">
    <h1 class="company-title">{{ inbox ? 'Legacy KPI approvals' : 'My KPIs' }}</h1>
    <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
    <VAlert v-if="notice" type="success" variant="tonal">{{ notice }}</VAlert>
    <p v-if="!loaded && busy" role="status">Loading KPIs…</p>
    <VCard v-if="loaded" variant="outlined">
      <VTable v-if="inbox">
        <thead><tr><th>KPI</th><th>Branch</th><th>Request</th><th>Stage</th></tr></thead>
        <tbody>
          <tr v-for="item in approvals" :key="inboxKey(item)">
            <td>{{ item.name }}</td><td>{{ item.branch_name }}</td>
            <td>{{ item.request.kind === 'branch' ? 'KPI creation' : 'Target change' }}</td>
            <td><VBtn v-for="stage in item.stages" :key="stage" size="small" variant="text" color="primary" :disabled="busy" @click="open(item, stage)">Review stage {{ stage + 1 }}</VBtn></td>
          </tr>
          <tr v-if="!approvals.length"><td colspan="4">You have no pending KPI approvals.</td></tr>
        </tbody>
      </VTable>
      <VTable v-else>
        <thead><tr><th>KPI</th><th>Target</th><th>Measurement period</th></tr></thead>
        <tbody>
          <tr v-for="item in assignments" :key="item.id">
            <td><a class="text-primary" :href="'/companies/' + companyId + '/kpi-progress?kpi=' + item.id + '&employee=' + item.employee_id">{{ item.name }}</a></td><td>{{ item.effective_target }} {{ item.unit }}</td>
            <td>{{ item.starts_on }} to {{ item.ends_on }}</td>
          </tr>
          <tr v-if="!assignments.length"><td colspan="3">You have no active KPI assignments.</td></tr>
        </tbody>
      </VTable>
      <VCardText v-if="offset || hasMore" class="flex gap-2">
        <VBtn variant="text" :disabled="busy || !offset" @click="go(offset - 50)">Previous</VBtn>
        <VBtn variant="text" :disabled="busy || !hasMore" @click="go(offset + 50)">Next</VBtn>
      </VCardText>
    </VCard>
    <VDialog :model-value="!!review" max-width="620" @update:model-value="!$event && (review = undefined)">
      <VCard v-if="review" :title="review.item.name" :subtitle="review.item.branch_name + ' · Stage ' + (review.stage + 1)">
        <VCardText class="grid gap-4">
          <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
          <VTable v-if="review.kind === 'branch'" density="compact">
            <thead><tr><th>Employee</th><th>Submitted target</th></tr></thead>
            <tbody><tr v-for="target in review.detail.targets" :key="target.employee_id"><td>{{ target.employee_name }} · {{ target.company_employee_id }}</td><td>{{ target.target }}</td></tr></tbody>
          </VTable>
          <template v-else>
            <p>{{ review.detail.employee_name }} · {{ review.detail.company_employee_id }}</p>
            <p>Approved target {{ review.detail.previous_target }}</p>
            <p>Proposed target {{ review.detail.proposed_target }}</p>
          </template>
          <div class="flex flex-wrap justify-end gap-2">
            <VBtn variant="text" :disabled="busy" @click="review = undefined">Close</VBtn>
            <template v-if="review.detail.eligible_stages.includes(review.stage)">
              <VBtn color="error" variant="outlined" :disabled="busy" @click="vote('reject')">Reject</VBtn>
              <VBtn color="primary" :loading="busy" @click="vote('approve')">Approve</VBtn>
            </template>
          </div>
        </VCardText>
      </VCard>
    </VDialog>
  </div>
</template>
