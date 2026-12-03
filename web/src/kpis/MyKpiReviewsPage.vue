<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { VAlert } from 'vuetify/components/VAlert'
import { VBtn } from 'vuetify/components/VBtn'
import { VCard, VCardText } from 'vuetify/components/VCard'
import { VTable } from 'vuetify/components/VTable'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

const { companyId } = defineProps<{ companyId: string }>()
const page = ref<components['schemas']['KpiReviewPageDto']>()
const offset = ref(0)
const error = ref('')
const busy = ref(false)
async function load(next: number) {
  busy.value = true
  error.value = ''
  try {
    const { data, error: failure } = await apiClient.GET('/api/companies/{company_id}/my-kpi-reviews', {
      params: { path: { company_id: companyId }, query: { offset: next } },
    })
    if (!data) throw new Error(failure?.message ?? 'Could not load KPI reviews.')
    page.value = data
    offset.value = next
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : 'Could not load KPI reviews.'
  } finally { busy.value = false }
}
onMounted(() => load(0))
</script>

<template>
  <div class="grid gap-5">
    <h1 class="company-title">KPIs to review</h1>
    <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
    <p v-if="busy && !page" role="status">Loading KPI reviews…</p>
    <VCard v-if="page" variant="outlined">
      <VTable>
        <thead><tr><th>KPI</th><th>Employee</th><th>Target</th><th>Measurement period</th></tr></thead>
        <tbody>
          <tr v-for="row in page.items" :key="row.kpi_id + '/' + row.employee.id">
            <td><a class="text-primary" :href="'/companies/' + companyId + '/kpi-progress?kpi=' + row.kpi_id + '&employee=' + row.employee.id">{{ row.name }}</a></td>
            <td>{{ row.employee.name }} · {{ row.employee.company_employee_id }}</td>
            <td>{{ row.effective_target }} {{ row.unit }}</td>
            <td>{{ row.starts_on }} to {{ row.ends_on }}</td>
          </tr>
          <tr v-if="!page.items.length"><td colspan="4">You have no active KPI review assignments.</td></tr>
        </tbody>
      </VTable>
      <VCardText v-if="offset || page.has_more" class="flex gap-2">
        <VBtn variant="text" :disabled="busy || !offset" @click="load(offset - 50)">Previous</VBtn>
        <VBtn variant="text" :disabled="busy || !page.has_more" @click="load(offset + 50)">Next</VBtn>
      </VCardText>
    </VCard>
  </div>
</template>
