<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { VBtn } from 'vuetify/components/VBtn'
import { VTextField } from 'vuetify/components/VTextField'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

const props = defineProps<{ companyId: string }>()
const path = { company_id: props.companyId }
const settings = ref<components['schemas']['GoalHealthSettingsDto']>()
const busy = ref(false)
const error = ref('')
const notice = ref('')

async function load() {
  error.value = ''
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/settings/goal-health', { params: { path } })
    if (!data) throw new Error()
    settings.value = data
  } catch {
    error.value = 'Could not load goal health settings.'
  }
}

async function save() {
  const form = settings.value
  if (!form || busy.value) return
  error.value = notice.value = ''
  const { on_track_gap, at_risk_gap } = form
  if (!Number.isInteger(on_track_gap) || !Number.isInteger(at_risk_gap) ||
    on_track_gap < 0 || at_risk_gap > 100 || at_risk_gap <= on_track_gap) {
    error.value = 'Enter whole numbers from 0 to 100. The At risk limit must be higher than the On track limit.'
    return
  }
  busy.value = true
  try {
    const { response } = await apiClient.PUT('/api/companies/{company_id}/settings/goal-health', {
      params: { path }, body: { on_track_gap, at_risk_gap },
    })
    if (!response.ok) throw new Error()
    notice.value = 'Goal health settings saved.'
  } catch {
    error.value = 'Could not save goal health settings.'
  } finally {
    busy.value = false
  }
}

onMounted(load)
</script>

<template>
  <h1 class="page-heading">Goal health</h1>
  <p v-if="error" role="alert" class="alert mb-4">{{ error }}</p>
  <VBtn v-if="!settings && error" @click="load">Retry</VBtn>
  <p v-else-if="!settings" role="status">Loading goal health settings…</p>
  <form v-else class="editor-panel max-w-2xl" @submit.prevent="save">
    <p>Set how far approved progress can fall behind expected progress, measured in percentage points. Gaps above the At risk limit are Off track.</p>
    <VTextField v-model.number="settings.on_track_gap" label="On track limit" type="number" min="0" max="99" required variant="outlined" hide-details />
    <VTextField v-model.number="settings.at_risk_gap" label="At risk limit" type="number" min="1" max="100" required variant="outlined" hide-details />
    <VBtn type="submit" color="primary" class="justify-self-start" :loading="busy">Save settings</VBtn>
    <p v-if="notice" role="status">{{ notice }}</p>
  </form>
</template>
