<script setup lang="ts">
import { ref } from 'vue'
import { VBtn } from 'vuetify/components/VBtn'
import { VChip } from 'vuetify/components/VChip'
import { VSelect } from 'vuetify/components/VSelect'
import { VTextarea } from 'vuetify/components/VTextarea'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'
import { healthColors, healthLabel, healthLabels, type HealthStatus } from './goalHealth'

const props = defineProps<{ companyId: string; goalId: string; detail: components['schemas']['GoalDetailDto'] }>()
const emit = defineEmits<{ saved: [] }>()
const statuses = (Object.keys(healthLabels) as HealthStatus[]).map(value => ({ value, title: healthLabels[value] }))
const editing = ref(false)
const selected = ref<HealthStatus>('on_track')
const note = ref('')
const saving = ref(false)
const error = ref('')

function startCheckIn() {
  selected.value = props.detail.health?.owner_status ?? props.detail.health?.system_status ?? 'on_track'
  note.value = ''
  error.value = ''
  editing.value = true
}

async function save(status: HealthStatus | null) {
  if (saving.value || (status && !note.value.trim())) return
  saving.value = true
  error.value = ''
  try {
    const { response } = await apiClient.POST('/api/companies/{company_id}/goals/{goal_id}/health-check-ins', {
      params: { path: { company_id: props.companyId, goal_id: props.goalId } },
      body: { status, note: status ? note.value.trim() : '' },
    })
    if (!response.ok) {
      error.value = 'Could not save the check-in. Check that the goal is still active.'
      return
    }
    editing.value = false
    emit('saved')
  } catch {
    error.value = 'Could not reach the server.'
  } finally {
    saving.value = false
  }
}

function formatTime(value: string) {
  return new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(value))
}
</script>

<template>
  <section v-if="detail.can_check_in !== undefined && (!detail.closeout || detail.health_history?.length)" class="editor-panel mb-4">
    <h2>Goal health</h2>
    <template v-if="detail.health">
      <div class="flex flex-wrap items-center gap-2 text-sm">
        <VChip size="small" variant="tonal" :color="healthColors[detail.health.owner_status ?? detail.health.system_status!]">
          {{ healthLabel(detail.health) }}
        </VChip>
        <span v-if="detail.health.owner_status">Manual check-in</span>
        <span v-else-if="detail.health.system_status">Automatic</span>
      </div>
      <p v-if="detail.health.owner_status && detail.health.system_status && detail.health.system_status !== detail.health.owner_status" class="text-sm">
        System estimate · {{ healthLabels[detail.health.system_status] }}
      </p>
      <p v-if="detail.health.expected_progress != null" class="text-sm text-slate-600">
        Expected progress today · {{ Number(Number(detail.health.expected_progress).toFixed(1)) }}%
      </p>
    </template>
    <div v-if="detail.can_check_in && !editing" class="flex flex-wrap gap-2">
      <VBtn variant="outlined" :disabled="saving" @click="startCheckIn">Check in</VBtn>
      <VBtn v-if="detail.health?.owner_status" variant="text" :disabled="saving" @click="save(null)">
        {{ detail.health.manual_only ? 'Clear current status' : 'Return to automatic' }}
      </VBtn>
    </div>
    <p v-if="!detail.closeout && !detail.health" class="text-sm text-slate-600">
      Check-ins are available between the goal’s start and end dates.
    </p>
    <p v-else-if="detail.health && !detail.can_check_in" class="text-sm text-slate-600">
      The goal owner or an authorized admin can update this status.
    </p>
    <form v-if="editing" class="grid gap-3" @submit.prevent="save(selected)">
      <VSelect v-model="selected" label="Health status" :items="statuses" variant="outlined" hide-details />
      <VTextarea v-model="note" label="Check-in note" required maxlength="4000" rows="2" variant="outlined" hide-details />
      <div class="flex gap-2">
        <VBtn type="submit" color="primary" :loading="saving" :disabled="!note.trim()">Save check-in</VBtn>
        <VBtn type="button" variant="text" :disabled="saving" @click="editing = false">Cancel</VBtn>
      </div>
    </form>
    <p v-if="error" role="alert" class="text-red-700">{{ error }}</p>
    <details v-if="detail.health_history?.length">
      <summary class="cursor-pointer font-semibold">Recent health check-ins</summary>
      <ul class="m-0 list-none p-0">
        <li v-for="(item, index) in detail.health_history" :key="index" class="border-t border-[var(--line)] py-2 text-sm">
          <strong>{{ item.status ? healthLabels[item.status] : 'Manual status cleared' }}</strong>
          <span class="text-slate-600"> · {{ formatTime(item.recorded_at) }}</span>
          <p v-if="item.note" class="whitespace-pre-wrap">{{ item.note }}</p>
        </li>
      </ul>
    </details>
  </section>
</template>
