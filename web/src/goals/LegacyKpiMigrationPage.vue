<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { VBtn } from 'vuetify/components/VBtn'
import { VCard, VCardActions, VCardText, VCardTitle } from 'vuetify/components/VCard'
import { VCheckbox } from 'vuetify/components/VCheckbox'
import { VDialog } from 'vuetify/components/VDialog'
import { VSelect } from 'vuetify/components/VSelect'
import { VTable } from 'vuetify/components/VTable'
import { VTextField } from 'vuetify/components/VTextField'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

type Preview = components['schemas']['LegacyKpiMigrationPreviewDto']
type Assignment = Preview['items'][number]
type ImportInput = components['schemas']['ImportLegacyKpiDto']
type Scoring = components['schemas']['LegacyKpiScoringDto']

const props = defineProps<{ companyId: string }>()
const path = { company_id: props.companyId }
const goals = '/companies/' + props.companyId + '/goals/'
const preview = ref<Preview>()
const offset = ref(0)
const loading = ref(false)
const pageError = ref('')
const message = ref('')
const selected = ref<Assignment>()
const destination = ref('new')
const confirmed = ref(false)
const includeScoring = ref(false)
const direction = ref<Scoring['direction'] | null>(null)
const baseline = ref('')
const saving = ref(false)
const checkingGoal = ref(false)
const scoreUnavailable = ref('')
const error = ref('')

const cycleTarget = ref<Assignment>()
const cycleId = ref<string | null>(null)
const cycleChoices = ref<{ title: string; value: string }[]>([])
const loadingCycles = ref(false)
const savingCycle = ref(false)
const cycleError = ref('')

async function openCycle(row: Assignment) {
  cycleTarget.value = row
  cycleId.value = null
  cycleChoices.value = []
  cycleError.value = ''
  loadingCycles.value = true
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/goal-cycles', { params: { path } })
    if (!data) throw new Error()
    cycleChoices.value = data.filter(cycle => !cycle.archived && cycle.starts_on <= row.starts_on && cycle.ends_on >= row.ends_on)
      .map(cycle => ({ title: cycle.name + ' · ' + cycle.starts_on + ' to ' + cycle.ends_on, value: cycle.id }))
  } catch {
    cycleError.value = 'Could not load Goal Cycles.'
  } finally {
    loadingCycles.value = false
  }
}

function closeCycle() {
  if (!savingCycle.value && !loadingCycles.value) cycleTarget.value = undefined
}

async function saveCycle() {
  const goalId = cycleTarget.value?.linked_goal_id
  if (!goalId || !cycleId.value || savingCycle.value) return
  savingCycle.value = true
  cycleError.value = message.value = ''
  try {
    const { response, error: issue } = await apiClient.PUT('/api/companies/{company_id}/goals/legacy-kpi-migration/{goal_id}/cycle', {
      params: { path: { ...path, goal_id: goalId } }, body: { cycle_id: cycleId.value },
    })
    if (!response.ok) {
      cycleError.value = issue?.code === 'invalid_cycle'
        ? 'Select an active cycle that covers the entire Goal period.'
        : issue?.code === 'migration_blocked' ? 'Closed Goals cannot change cycles.' : 'Could not assign the Goal Cycle.'
      return
    }
    cycleTarget.value = undefined
    message.value = 'Goal Cycle assigned.'
  } catch {
    cycleError.value = 'Could not reach the server. Try again.'
  } finally {
    savingCycle.value = false
  }
}

const labels: Record<Assignment['status'], string> = {
  cleared: 'Cleared',
  draft: 'Draft',
  pending_approval: 'Pending approval',
  rejected: 'Rejected',
}
const directions = [
  { title: 'Higher is better', value: 'increase' },
  { title: 'Lower is better', value: 'decrease' },
]
const choices = computed(() => [
  { title: 'Create a new Goal', value: 'new' },
  ...(selected.value?.overlaps ?? []).map(goal => ({
    title: goal.title + ' · ' + goal.starts_on + ' to ' + goal.ends_on,
    value: goal.goal_id,
  })),
])
const overlapConfirmationNeeded = computed(() => destination.value === 'new' && !!selected.value?.overlaps.length)
const showScoring = computed(() => !!selected.value?.linked_goal_id || (destination.value === 'new' && includeScoring.value))

async function load(nextOffset = offset.value) {
  loading.value = true
  pageError.value = ''
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/goals/legacy-kpi-migration/preview', {
      params: { path, query: { offset: nextOffset } },
    })
    if (!data) throw new Error()
    preview.value = data
    offset.value = nextOffset
  } catch {
    pageError.value = 'Could not load KPI assignments.'
  } finally {
    loading.value = false
  }
}

async function open(row: Assignment) {
  selected.value = row
  destination.value = 'new'
  confirmed.value = includeScoring.value = false
  direction.value = null
  baseline.value = ''
  error.value = scoreUnavailable.value = ''
  if (!row.linked_goal_id) return

  checkingGoal.value = true
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/goals/{goal_id}', {
      params: { path: { ...path, goal_id: row.linked_goal_id } },
    })
    if (!data) throw new Error()
    if (data.closeout) scoreUnavailable.value = 'This Goal is closed.'
    else if (data.results.some(result => result.measurement)) scoreUnavailable.value = 'Scoring is already configured for this Goal.'
  } catch {
    scoreUnavailable.value = 'Could not load the Goal’s scoring status.'
  } finally {
    checkingGoal.value = false
  }
}

function close() {
  if (!saving.value && !checkingGoal.value) selected.value = undefined
}

function explain(code?: string): string {
  switch (code) {
    case 'access_denied': return 'Company administrator access is required.'
    case 'migration_blocked': return 'Check for pending approvals or a Goal closeout.'
    case 'confirm_overlap': return 'A similar Goal exists. Refresh the preview to review the overlap.'
    case 'history_conflict': return 'The selected Goal already has progress. Choose another destination.'
    case 'incompatible_goal': return 'The selected Goal does not match the assignment’s period, measurement, or updater permissions.'
    case 'invalid_scoring': return 'Check that the direction and baseline fit the target and recorded values.'
    case 'migration_conflict': return 'This assignment or Goal changed. Refresh the preview before trying again.'
    default: return 'Could not save the KPI migration changes.'
  }
}

async function save() {
  const row = selected.value
  if (!row || saving.value || checkingGoal.value || scoreUnavailable.value) return
  if (showScoring.value && !direction.value) return
  const scoring: Scoring | undefined = showScoring.value && direction.value
    ? { direction: direction.value, baseline: row.mode === 'accumulate' ? '0' : baseline.value.trim() }
    : undefined
  if (scoring && !scoring.baseline) return
  if (overlapConfirmationNeeded.value && !confirmed.value && !row.linked_goal_id) return

  saving.value = true
  error.value = message.value = ''
  try {
    if (row.linked_goal_id && scoring) {
      const result = await apiClient.PUT('/api/companies/{company_id}/goals/legacy-kpi-migration/{goal_id}/scoring', {
        params: { path: { ...path, goal_id: row.linked_goal_id } }, body: scoring,
      })
      if (!result.response.ok) {
        error.value = explain(result.error?.code)
        return
      }
      message.value = 'Scoring enabled.'
    } else if (row.employee_id) {
      const body: ImportInput = {
        kpi_id: row.kpi_id, employee_id: row.employee_id,
        destination: destination.value === 'new'
          ? { type: 'new_goal', confirm_overlap: confirmed.value, scoring }
          : { type: 'existing_goal', goal_id: destination.value },
      }
      const result = await apiClient.POST('/api/companies/{company_id}/goals/legacy-kpi-migration/import', {
        params: { path }, body,
      })
      if (!result.data) {
        error.value = explain(result.error?.code)
        return
      }
      message.value = 'Assignment imported.'
    }
    selected.value = undefined
    await load()
  } catch {
    error.value = 'Could not reach the server. Try again.'
  } finally {
    saving.value = false
  }
}

onMounted(() => load())
</script>

<template>
  <div class="page-top">
    <h1 class="page-heading">KPI migration</h1>
    <VBtn variant="outlined" :disabled="loading" @click="load()">Refresh</VBtn>
  </div>
  <p v-if="message" role="status" class="mb-4">{{ message }}</p>
  <p v-if="pageError" role="alert" class="alert mb-4">{{ pageError }}</p>
  <p v-if="loading" role="status">Loading KPI assignments…</p>
  <div v-else-if="preview?.items.length" class="editor-panel">
    <VTable>
      <thead><tr>
        <th scope="col">KPI</th><th scope="col">Employee</th><th scope="col">Period</th>
        <th scope="col">Actual / Target</th><th scope="col">Status</th><th scope="col">Actions</th>
      </tr></thead>
      <tbody>
        <tr v-for="row in preview.items" :key="row.kpi_id + ':' + row.employee_id">
          <td>{{ row.name }}</td>
          <td>{{ row.employee_name ?? 'Unassigned' }}<div v-if="row.branch_name" class="text-sm text-slate-600">{{ row.branch_name }}</div></td>
          <td>{{ row.starts_on }} to {{ row.ends_on }}</td>
          <td>{{ row.actual ?? '—' }} / {{ row.target }} {{ row.unit }}</td>
          <td>{{ row.linked_goal_id ? 'Imported' : labels[row.status] }}
            <div v-if="row.pending_target_revision_id" class="text-sm text-slate-600">Target change pending</div>
          </td>
          <td class="whitespace-nowrap">
            <template v-if="row.linked_goal_id">
              <VBtn :href="goals + row.linked_goal_id" variant="text" size="small">View Goal</VBtn>
              <VBtn type="button" variant="text" size="small" @click="open(row)">Scoring</VBtn>
              <VBtn type="button" variant="text" size="small" @click="openCycle(row)">Assign cycle</VBtn>
            </template>
            <VBtn v-else-if="row.status === 'cleared' && row.employee_id && !row.pending_target_revision_id"
              type="button" variant="text" size="small" @click="open(row)">Import</VBtn>
          </td>
        </tr>
      </tbody>
    </VTable>
    <div v-if="offset || preview.has_more" class="form-actions">
      <VBtn variant="outlined" :disabled="!offset" @click="load(Math.max(0, offset - 50))">Previous</VBtn>
      <VBtn variant="outlined" :disabled="!preview.has_more" @click="load(offset + 50)">Next</VBtn>
    </div>
  </div>
  <p v-else-if="preview">No KPI assignments found.</p>

  <VDialog :model-value="!!selected" max-width="580" :persistent="saving || checkingGoal"
    aria-labelledby="kpi-migration-dialog-title" @update:model-value="!$event && close()">
    <VCard v-if="selected">
      <VCardTitle id="kpi-migration-dialog-title">{{ selected.linked_goal_id ? 'Goal scoring' : 'Import KPI assignment' }}</VCardTitle>
      <form @submit.prevent="save">
        <VCardText class="grid gap-4">
          <p>{{ selected.name }} · {{ selected.employee_name }}</p>
          <p v-if="checkingGoal" role="status">Checking scoring settings…</p>
          <p v-else-if="scoreUnavailable">{{ scoreUnavailable }}</p>
          <template v-else>
            <template v-if="!selected.linked_goal_id">
              <VSelect v-model="destination" :items="choices" label="Destination" variant="outlined" hide-details />
              <VCheckbox v-if="overlapConfirmationNeeded" v-model="confirmed" label="Create a new Goal despite the suggested overlap" hide-details />
              <VCheckbox v-if="destination === 'new'" v-model="includeScoring" label="Enable scoring now" hide-details />
            </template>
            <template v-if="showScoring">
              <p>Approved target: {{ selected.target }} {{ selected.unit }}</p>
              <VSelect v-model="direction" :items="directions" label="Scoring direction" variant="outlined" hide-details />
              <p v-if="selected.mode === 'accumulate'">Accumulated actuals start from a baseline of zero.</p>
              <VTextField v-else v-model="baseline" label="Baseline" inputmode="decimal" required variant="outlined" hide-details />
            </template>
          </template>
          <p v-if="error" role="alert" class="alert">{{ error }}</p>
        </VCardText>
        <VCardActions class="justify-end">
          <VBtn type="button" variant="text" :disabled="saving || checkingGoal" @click="close">{{ scoreUnavailable ? 'Close' : 'Cancel' }}</VBtn>
          <VBtn v-if="!scoreUnavailable && !checkingGoal" type="submit" variant="flat" color="primary" :loading="saving"
            :disabled="(showScoring && !direction) || (!selected.linked_goal_id && overlapConfirmationNeeded && !confirmed)">
            {{ selected.linked_goal_id ? 'Enable scoring' : 'Import assignment' }}
          </VBtn>
        </VCardActions>
      </form>
    </VCard>
  </VDialog>
  <VDialog :model-value="!!cycleTarget" max-width="580" :persistent="savingCycle || loadingCycles"
    aria-labelledby="kpi-cycle-dialog-title" @update:model-value="!$event && closeCycle()">
    <VCard v-if="cycleTarget">
      <VCardTitle id="kpi-cycle-dialog-title">Assign Goal Cycle</VCardTitle>
      <form @submit.prevent="saveCycle">
        <VCardText class="grid gap-4">
          <p>{{ cycleTarget.name }} · {{ cycleTarget.employee_name }}</p>
          <p v-if="loadingCycles" role="status">Loading Goal Cycles…</p>
          <p v-if="cycleError" role="alert" class="alert">{{ cycleError }}</p>
          <VSelect v-if="cycleChoices.length" v-model="cycleId" :items="cycleChoices"
            label="Goal Cycle" variant="outlined" hide-details />
          <p v-else-if="!loadingCycles && !cycleError">No active Goal Cycle covers this Goal’s period.</p>
        </VCardText>
        <VCardActions class="justify-end">
          <VBtn type="button" variant="text" :disabled="savingCycle || loadingCycles" @click="closeCycle">Close</VBtn>
          <VBtn type="submit" color="primary" variant="flat" :disabled="!cycleId" :loading="savingCycle">Assign cycle</VBtn>
        </VCardActions>
      </form>
    </VCard>
  </VDialog>
</template>
