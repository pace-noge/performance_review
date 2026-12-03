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
type Item = Schema['BulkInboxItemDto']
type BranchDetail = Schema['BulkBranchApprovalDto']

const props = defineProps<{ companyId: string }>()
const path = { company_id: props.companyId }
const page = ref<Schema['BulkInboxPageDto']>()
const offset = ref(0)
const busy = ref(false)
const error = ref('')
const notice = ref('')
const review = ref<{ item: Item; stage: number; detail?: BranchDetail }>()

async function load(next = offset.value) {
  const { data } = await apiClient.GET('/api/companies/{company_id}/goals/assignment-approvals', {
    params: { path, query: { offset: next } },
  })
  if (!data) throw new Error('Could not load Goal approvals.')
  page.value = data
  offset.value = next
}

async function perform(action: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    await action()
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : 'Could not connect to the server.'
  } finally {
    busy.value = false
  }
}

function open(item: Item, stage: number) {
  return perform(async () => {
    notice.value = ''
    if (item.request.kind === 'target') {
      review.value = { item, stage }
      return
    }
    const { data } = await apiClient.GET('/api/companies/{company_id}/goals/assignments/{batch_id}/branches/{branch_id}/approval', {
      params: { path: { ...path, batch_id: item.batch_id, branch_id: item.branch_id } },
    })
    if (!data) throw new Error('Could not load this branch request. Refresh the inbox to check its status.')
    review.value = { item, stage, detail: data }
  })
}

function vote(decision: Schema['BulkVoteDto']) {
  const selected = review.value
  if (!selected) return
  return perform(async () => {
    const { item, stage } = selected
    const body = { stage, decision }
    const request = item.request
    const result = request.kind === 'branch'
      ? await apiClient.POST('/api/companies/{company_id}/goals/assignments/{batch_id}/branches/{branch_id}/decision', {
        params: { path: { ...path, batch_id: item.batch_id, branch_id: item.branch_id } }, body,
      })
      : await apiClient.POST('/api/companies/{company_id}/goals/assignment-target-revisions/{revision_id}/decision', {
        params: { path: { ...path, revision_id: request.revision_id } }, body,
      })
    if (!result.response.ok) throw new Error('Could not record this decision. Refresh the inbox to check the current stage.')
    review.value = undefined
    notice.value = 'Decision recorded.'
    await load(0)
  })
}

function key(item: Item) {
  return item.request.kind === 'target' ? item.request.revision_id : item.batch_id + '/' + item.branch_id
}

onMounted(() => perform(() => load(0)))
</script>

<template>
  <section aria-labelledby="bulk-approval-heading" class="grid gap-3">
    <div class="flex items-center justify-between gap-3">
      <h2 id="bulk-approval-heading">Goal assignment approvals</h2>
      <VBtn variant="text" :disabled="busy" @click="perform(() => load())">Refresh</VBtn>
    </div>
    <VAlert v-if="error && !review" type="error" variant="tonal">{{ error }}</VAlert>
    <VAlert v-if="notice" type="success" variant="tonal">{{ notice }}</VAlert>
    <p v-if="busy && !page" role="status">Loading Goal approvals…</p>
    <VCard v-if="page" variant="outlined">
      <VTable>
        <thead><tr><th scope="col">Goal</th><th scope="col">Branch</th><th scope="col">Request</th><th scope="col">Stage</th></tr></thead>
        <tbody>
          <tr v-for="item in page.items" :key="key(item)">
            <td>{{ item.title }}</td><td>{{ item.branch_name }}</td>
            <td>{{ item.request.kind === 'branch' ? 'Goal assignment' : 'Target change' }}</td>
            <td><VBtn v-for="stage in item.stages" :key="stage" size="small" variant="text" color="primary"
              :disabled="busy" @click="open(item, stage)">Review stage {{ stage + 1 }}</VBtn></td>
          </tr>
          <tr v-if="!page.items.length"><td colspan="4">You have no pending Goal assignment approvals.</td></tr>
        </tbody>
      </VTable>
      <VCardText v-if="offset || page.has_more" class="flex gap-2">
        <VBtn variant="text" :disabled="busy || !offset" @click="perform(() => load(offset - 50))">Previous</VBtn>
        <VBtn variant="text" :disabled="busy || !page.has_more" @click="perform(() => load(offset + 50))">Next</VBtn>
      </VCardText>
    </VCard>

    <VDialog :model-value="!!review" :persistent="busy" max-width="680"
      aria-labelledby="bulk-approval-title" @update:model-value="!$event && (review = undefined)">
      <VCard v-if="review">
        <VCardText class="grid gap-3">
          <h3 id="bulk-approval-title">{{ review.item.title }}</h3>
          <p>{{ review.item.branch_name }} · Stage {{ review.stage + 1 }}</p>
          <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
          <template v-if="review.detail">
            <p>{{ review.detail.starts_on }} to {{ review.detail.ends_on }}</p>
            <p v-if="review.detail.description" class="whitespace-pre-wrap">{{ review.detail.description }}</p>
            <p v-if="review.detail.measurement.type === 'numeric'">
              Baseline {{ review.detail.measurement.baseline }} ·
              {{ review.detail.measurement.direction === 'increase' ? 'Higher is better' : 'Lower is better' }}
            </p>
            <VTable density="compact">
              <thead><tr><th scope="col">Employee</th><th scope="col">Target</th></tr></thead>
              <tbody><tr v-for="row in review.detail.recipients" :key="row.employee_id">
                <td>{{ row.employee_name }} · {{ row.company_employee_id }}</td><td>{{ row.target }}</td>
              </tr></tbody>
            </VTable>
          </template>
          <template v-else-if="review.item.request.kind === 'target'">
            <p>{{ review.item.request.employee_name }}</p>
            <p>Approved target {{ review.item.request.previous_target }}</p>
            <p>Proposed target {{ review.item.request.proposed_target }}</p>
          </template>
          <div class="flex flex-wrap justify-end gap-2">
            <VBtn variant="text" :disabled="busy" @click="review = undefined">Close</VBtn>
            <VBtn color="error" variant="outlined" :disabled="busy" @click="vote('reject')">Reject</VBtn>
            <VBtn color="primary" :loading="busy" @click="vote('approve')">Approve</VBtn>
          </div>
        </VCardText>
      </VCard>
    </VDialog>
  </section>
</template>
