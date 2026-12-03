<script setup lang="ts">
import { VTextarea } from 'vuetify/components/VTextarea'
import { VTextField } from 'vuetify/components/VTextField'
import { VBtn } from 'vuetify/components/VBtn'
import FieldSelect from '../components/FieldSelect.vue'
import { computed, onMounted, ref, watch } from 'vue'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

type Row = components['schemas']['EditableMeasurementDto']
type Measurement = components['schemas']['MeasurementDto']
type Value = components['schemas']['ProgressValueDto']

const props = defineProps<{ companyId: string }>()
const path = { company_id: props.companyId }
const goalsUrl = '/companies/' + props.companyId + '/goals'
const rowGoal = new URLSearchParams(window.location.search).get('goal') ?? ''
const selectedGoal = ref(rowGoal)
const options = ref<Row[]>([])
const goals = computed(() => [...new Map(options.value.map(item => [item.goal_id, item.goal_title]))])
const rows = computed(() => options.value.filter(item => item.goal_id === selectedGoal.value))
const effectiveDate = ref('')
const datePolicy = computed(() => rows.value.find(row => row.requires_effective_date))
const actual = ref<Record<string, string>>({})
const note = ref('')
const loading = ref(true)
const loadError = ref(false)
const saving = ref(false)
const message = ref('')
const pending = ref(false)
const error = ref('')
const editableRows = computed(() => rows.value.filter(row => row.measurement || row.legacy_measurement))
const changed = computed(() => editableRows.value.filter(row => actual.value[row.result_id]?.trim()))

function display(value: Value): string {
  if (value.type === 'boolean') return value.value ? 'Yes' : 'No'
  if (value.type === 'money') return value.value + ' ' + value.currency
  return value.value
}

function updateMethod(row: Row) {
  if (row.legacy_measurement?.mode === 'accumulate') return 'add_change'
  const item = row.measurement
  return item?.type === 'numeric' ? item.update_method ?? 'set_current_value' : 'set_current_value'
}

function currentValue(row: Row) {
  if (row.current) return [display(row.current), row.legacy_measurement?.unit].filter(Boolean).join(' ')
  if (row.measurement?.type === 'numeric' && updateMethod(row) === 'add_change') {
    const suffix = row.measurement.kind.type === 'currency' ? ' ' + row.measurement.kind.code : ''
    return row.measurement.baseline + suffix + ' (baseline)'
  }
  return 'No update yet'
}

function target(item: Measurement): string {
  if (item.type === 'boolean') return item.target ? 'Yes' : 'No'
  if (item.type === 'date') return (item.direction === 'on_or_before' ? 'On or before ' : 'On or after ') + item.target
  const suffix = item.kind.type === 'currency' ? ' ' + item.kind.code : item.kind.type === 'percentage' ? '%' : ''
  return item.target + suffix
}

watch(selectedGoal, () => {
  actual.value = {}
  note.value = message.value = error.value = effectiveDate.value = ''
  pending.value = false
})

async function load() {
  loading.value = true
  loadError.value = false
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/goals/progress', {
      params: { path, query: { goal_id: rowGoal || undefined } },
    })
    if (!data) throw new Error()
    options.value = data
    if (!rowGoal && !goals.value.some(([id]) => id === selectedGoal.value)) {
      selectedGoal.value = goals.value.length === 1 ? goals.value[0]?.[0] ?? '' : ''
    }
  } catch {
    loadError.value = true
  } finally {
    loading.value = false
  }
}

function inputValue(item: Row['measurement'], value: string): Value {
  if (item?.type === 'boolean') return { type: 'boolean', value: value === 'yes' }
  if (item?.type === 'date') return { type: 'date', value }
  if (item?.type === 'numeric' && item.kind.type === 'currency') return { type: 'money', value, currency: item.kind.code }
  return { type: 'decimal', value }
}

async function submit() {
  if (!changed.value.length || saving.value) return
  const updates = changed.value.map(row => ({
    result_id: row.result_id,
    update_method: updateMethod(row),
    expected_revision: row.revision,
    value: inputValue(row.measurement, actual.value[row.result_id]?.trim() ?? ''),
    note: note.value,
  }))
  saving.value = true
  error.value = message.value = ''
  pending.value = false
  try {
    const { data, error: problem, response } = await apiClient.POST('/api/companies/{company_id}/goals/progress/batch', {
      params: { path },
      body: { goal_id: selectedGoal.value, updates, effective_date: datePolicy.value ? effectiveDate.value : null },
    })
    if (data?.status === 'pending_approval') {
      pending.value = true
      message.value = 'Progress submitted for approval as one request.'
    } else if (data?.status === 'updated') {
      await load()
      message.value = data.updated_count === 1 ? 'Progress updated.' : 'Progress updated for ' + data.updated_count + ' measurements.'
    } else if (response.status === 409) {
      await load()
      error.value = problem?.code === 'progress_from_children'
        ? 'Aligned goals now calculate this progress. Review the latest measurements.'
        : 'A measurement changed since you opened this page. Review the latest values before submitting again.'
      return
    } else {
      error.value = problem?.code === 'effective_date_required' || problem?.code === 'invalid_effective_date'
        ? 'Enter an effective date within the goal period and no later than today.'
        : problem?.code === 'invalid_approval_policy'
        ? 'The approval policy has a stage without eligible approvers. Contact your administrator.'
        : problem?.code === 'outside_period'
          ? 'Progress can be updated during the goal’s active period.'
          : response.status === 403
            ? 'You don’t have access to update one of these measurements.'
            : 'Could not submit progress. Check the measurement values and try again.'
      return
    }
    actual.value = {}
    note.value = ''
  } catch {
    error.value = 'Could not reach the server. Try again.'
  } finally {
    saving.value = false
  }
}

onMounted(load)
</script>

<template>
  <a class="breadcrumb" :href="goalsUrl">← Goals</a>
  <div class="page-top"><h1 class="page-heading">Update progress</h1></div>
  <p v-if="loading" role="status" class="mb-4 text-slate-600">Loading measurements…</p>
  <p v-if="message" role="status" class="mb-4 text-emerald-800">{{ message }}</p>
  <a v-if="pending" class="breadcrumb" :href="goalsUrl + '/requests'">View my requests</a>
  <p v-if="error" role="alert" class="alert mb-4">{{ error }}</p>
  <div v-if="loadError" class="editor-panel max-w-2xl">
    <p role="alert">Could not load measurements.</p>
    <VBtn class="justify-self-start" type="button" @click="load" variant="outlined">Try again</VBtn>
  </div>
  <p v-else-if="!loading && !options.length">There are no active measurements you can update{{ rowGoal ? ' for this goal' : '' }}.</p>
  <form v-else-if="options.length" class="editor-panel max-w-4xl" @submit.prevent="submit">
    <fieldset class="m-0 grid min-w-0 gap-4 border-0 p-0" :disabled="saving || loading">
      <h2 v-if="rowGoal">{{ rows[0]?.goal_title }}</h2>
      <label v-else>Goal
        <FieldSelect v-model="selectedGoal" required>
          <option value="" disabled>Choose a goal</option>
          <option v-for="[id, title] in goals" :key="id" :value="id">{{ title }}</option>
        </FieldSelect>
      </label>
      <p v-if="editableRows.length" class="text-sm text-slate-600">Fill in the measurements you want to update.<span v-if="rows.some(row => updateMethod(row) === 'add_change')"> Use a negative amount to subtract.</span></p>
      <section v-for="row in rows" :key="row.result_id" class="grid gap-3 border-t border-[var(--line)] py-3">
        <h3 class="m-0 text-sm font-semibold">{{ row.result_title || 'Goal measurement' }}</h3>
        <div v-if="row.measurement || row.legacy_measurement" class="grid gap-3 sm:grid-cols-[1fr_1fr_1fr_1.4fr]">
          <dl class="contents text-sm">
            <div><dt class="text-slate-600">Current value</dt><dd class="m-0 font-semibold">{{ currentValue(row) }}</dd></div>
            <div><dt class="text-slate-600">Target</dt><dd class="m-0 font-semibold">{{ row.measurement ? target(row.measurement) : [row.legacy_measurement?.target, row.legacy_measurement?.unit].filter(Boolean).join(' ') }}</dd></div>
            <div><dt class="text-slate-600">Approved progress</dt><dd class="m-0 font-semibold">{{ row.legacy_measurement ? 'Not scored' : row.progress == null ? 'No progress yet' : Number(Number(row.progress).toFixed(1)) + '%' }}</dd></div>
          </dl>
          <label><span>{{ updateMethod(row) === 'add_change' ? 'Change (+/−)' : 'New value' }}<span class="sr-only"> for {{ row.result_title || 'goal measurement' }}</span></span>
            <FieldSelect v-if="row.measurement?.type === 'boolean'" v-model="actual[row.result_id]">
              <option value="">No change</option><option value="yes">Yes</option><option value="no">No</option>
            </FieldSelect>
            <VTextField v-else-if="row.measurement?.type === 'date'" v-model="actual[row.result_id]" type="date" variant="outlined" density="compact" hide-details />
            <VTextField v-else v-model.trim="actual[row.result_id]" inputmode="decimal"
              :placeholder="row.measurement?.type === 'numeric' ? (row.measurement.kind.type === 'currency' ? row.measurement.kind.code : row.measurement.kind.type === 'percentage' ? '%' : undefined) : row.legacy_measurement?.unit" variant="outlined" density="compact" hide-details />
          </label>
        </div>
        <p v-else class="text-sm text-slate-600">Calculated rollup · {{ row.progress == null ? 'No progress yet' : Number(Number(row.progress).toFixed(1)) + '%' }}</p>
      </section>
      <label v-if="datePolicy && editableRows.length">Effective date
        <VTextField v-model="effectiveDate" type="date" :min="datePolicy.starts_on" :max="datePolicy.today" required variant="outlined" density="compact" hide-details />
      </label>
      <label v-if="editableRows.length"><span>Note <span class="font-normal text-slate-600">(optional)</span></span>
        <VTextarea v-model="note" rows="3" maxlength="4000" variant="outlined" density="compact" hide-details />
      </label>
    </fieldset>
    <div class="form-actions">
      <VBtn :href="goalsUrl" variant="outlined">Back to goals</VBtn>
      <VBtn :disabled="!changed.length || saving || loading" type="submit" color="primary" variant="flat">{{ saving ? 'Submitting…' : 'Submit progress' }}</VBtn>
    </div>
  </form>
</template>
