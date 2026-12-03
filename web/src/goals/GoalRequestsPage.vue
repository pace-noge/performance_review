<script setup lang="ts">
import { VBtn } from 'vuetify/components/VBtn'
import { ref, watch } from 'vue'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

type RequestItem = components['schemas']['GoalRequestDto']
type Measurement = components['schemas']['MeasurementDto']

const props = defineProps<{ companyId: string; forApproval: boolean }>()
const path = { company_id: props.companyId }
const results = ref<components['schemas']['GoalRequestsDto']>()
const page = ref(0)
const loading = ref(false)
const saving = ref(false)
const notice = ref('')
const error = ref('')
let loadId = 0

async function load() {
  const id = ++loadId
  loading.value = true
  results.value = undefined
  error.value = ''
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/goals/requests', {
      params: { path, query: { for_approval: props.forApproval, offset: page.value * 50 } },
    })
    if (!data) throw new Error()
    if (id === loadId) results.value = data
  } catch {
    if (id === loadId) error.value = 'Could not load goal requests.'
  } finally {
    if (id === loadId) loading.value = false
  }
}

async function decide(item: RequestItem, approve: boolean) {
  if (saving.value || item.stage == null) return
  saving.value = true
  error.value = notice.value = ''
  try {
    const { data, response } = await apiClient.POST('/api/companies/{company_id}/goals/requests/{request_id}/decision', {
      params: { path: { ...path, request_id: item.id } },
      body: { stage: item.stage, approve },
    })
    if (!data) {
      if (response.status === 409) {
        await load()
        error.value = 'This request changed or the proposed value is out of date. Review the latest requests before trying again.'
        return
      }
      throw new Error()
    }
    await load()
    if (!results.value?.items.length && page.value > 0) page.value--
    notice.value = data.status === 'approved' ? 'Request approved.' : data.status === 'rejected' ? 'Request rejected.' : 'Decision recorded. The request is still pending.'
  } catch {
    error.value = 'Could not record your decision.'
  } finally {
    saving.value = false
  }
}

function target(measurement: Measurement | null | undefined) {
  if (!measurement) return 'Rollup'
  if (measurement.type === 'boolean') return measurement.target ? 'Target: Yes' : 'Target: No'
  if (measurement.type === 'date') return (measurement.direction === 'on_or_before' ? 'On or before ' : 'On or after ') + measurement.target
  const suffix = measurement.kind.type === 'currency' ? ' ' + measurement.kind.code : measurement.kind.type === 'percentage' ? '%' : ''
  return measurement.baseline + ' → ' + measurement.target + suffix + (measurement.update_method === 'add_change' ? ' · Add change' : '')
}

function value(item: components['schemas']['ProgressValueDto']) {
  if (item.type === 'boolean') return item.value ? 'Yes' : 'No'
  if (item.type === 'money') return item.value + ' ' + item.currency
  return item.value
}

watch(() => props.forApproval, () => { page.value = 0; notice.value = '' }, { flush: 'sync' })
watch([() => props.forApproval, page], load, { immediate: true })
</script>

<template>
  <section class="editor-panel" :aria-label="forApproval ? 'Needs my approval' : 'My requests'">
    <p v-if="notice" class="text-sm text-emerald-800" role="status">{{ notice }}</p>
    <p v-if="error" class="alert" role="alert">{{ error }}</p>
    <p v-if="loading" role="status">Loading requests…</p>
    <VBtn v-else-if="!results && error" class="justify-self-start" type="button" @click="load" variant="outlined">Retry</VBtn>
    <template v-else-if="results?.items.length">
      <details v-for="item in results.items" :key="item.id + ':' + item.stage" class="policy-stage">
        <summary>
          {{ item.title }}<span v-if="item.result_title"> › {{ item.result_title }}</span>
          <span class="status-label ml-2">{{ item.change.type === 'creation' ? 'Goal creation' : item.change.type === 'edit' ? 'Goal edit' : 'Progress update' }}</span>
          <span class="status-label ml-1 capitalize">{{ item.status === 'pending' ? 'Pending approval' : item.status }}</span>
          <span v-if="item.stage != null" class="ml-2 text-sm font-normal text-slate-600">Stage {{ item.stage + 1 }}</span>
        </summary>
        <div class="grid gap-3 p-4 text-sm">
          <p v-if="item.owner_name" class="text-slate-600">Goal owner · {{ item.owner_name }}</p>
          <template v-if="item.change.type === 'creation'">
            <p class="capitalize">{{ item.change.goal_type }} · {{ item.change.starts_on }} to {{ item.change.ends_on }}</p>
            <p v-if="item.change.cycle_name">Goal cycle · {{ item.change.cycle_name }}</p>
            <p v-if="item.change.description" class="whitespace-pre-wrap">{{ item.change.description }}</p>
            <p v-if="item.change.direct_measurement">Goal measurement · {{ target(item.change.direct_measurement) }}</p>
            <ul v-if="item.change.results.length" class="m-0 pl-5">
              <li v-for="(result, index) in item.change.results" :key="index">{{ result.title }} · {{ target(result.measurement) }}</li>
            </ul>
          </template>
          <template v-else-if="item.change.type === 'edit'">
            <p>Proposed name <strong>{{ item.change.title }}</strong></p>
            <p>Proposed alignment · {{ item.change.parent_title || 'No alignment' }}<span v-if="item.change.parent_result_title"> › {{ item.change.parent_result_title }}</span></p>
            <p>{{ item.change.starts_on }} to {{ item.change.ends_on }}</p>
            <p v-if="item.change.cycle_name">Goal cycle · {{ item.change.cycle_name }}</p>
            <p v-if="item.change.description" class="whitespace-pre-wrap">{{ item.change.description }}</p>
            <ul v-if="item.change.results" class="m-0 pl-5">
              <li v-for="(result, index) in item.change.results" :key="index">{{ result.standalone ? 'Goal measurement' : result.title }} · {{ target(result.measurement) }}</li>
            </ul>
          </template>
          <template v-else>
            <ul class="m-0 grid list-none gap-2 p-0">
              <li v-for="(change, index) in item.change.updates" :key="index" class="border-b border-[var(--line)] pb-2">
                <p>{{ change.result_title || 'Goal measurement' }} · {{ change.update_method === 'add_change' ? 'Proposed change (+/−)' : 'Proposed value' }} <strong>{{ value(change.value) }}</strong></p>
                <p v-if="change.effective_date" class="text-slate-600">Effective {{ change.effective_date }}</p>
                <p v-if="change.note" class="whitespace-pre-wrap">{{ change.note }}</p>
              </li>
            </ul>
          </template>
          <div v-if="forApproval && item.stage != null" class="flex gap-2">
            <VBtn type="button" :disabled="saving" @click="decide(item, true)" color="primary" variant="flat">Approve</VBtn>
            <VBtn type="button" :disabled="saving" @click="decide(item, false)" variant="outlined">Reject</VBtn>
          </div>
        </div>
      </details>
    </template>
    <p v-else-if="results" role="status">{{ forApproval ? 'No requests need your approval.' : 'You have not submitted any goal requests.' }}</p>
    <div v-if="!loading && (results?.has_more || page > 0)" class="flex justify-end gap-2">
      <VBtn type="button" :disabled="page === 0 || saving" @click="page--" variant="outlined">Previous</VBtn>
      <VBtn type="button" :disabled="!results?.has_more || saving" @click="page++" variant="outlined">Next</VBtn>
    </div>
  </section>
</template>
