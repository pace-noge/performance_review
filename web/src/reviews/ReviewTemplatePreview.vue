<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { VBtn } from 'vuetify/components/VBtn'
import { VCheckbox } from 'vuetify/components/VCheckbox'
import { VSelect } from 'vuetify/components/VSelect'
import { VTextarea } from 'vuetify/components/VTextarea'
import { VTextField } from 'vuetify/components/VTextField'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'
import { legendColor, roles, type Indicator, type RatingLevel, type Role, type Template } from './reviewTemplates'

type ReviewTask = components['schemas']['TaskDetailDto']
const props = defineProps<{ companyId: string; definition: Template; task?: ReviewTask }>()
const emit = defineEmits<{ saved: [submitted: boolean] }>()
const readonly = computed(() => !!props.task && props.task.summary.availability !== 'available')
const legacy = computed(() => props.definition.scoring_enabled == null)
const roleOptions = computed(() => roles.filter(role => props.definition.categories.some(category => category.indicators.some(item => item.roles?.includes(role.value)))))
const role = ref<Role>((props.task?.summary.role as Role | undefined) ?? 'manager')
const categories = computed(() => props.definition.categories.map(category => ({
  ...category, indicators: category.indicators.filter(item => !legacy.value || item.roles?.includes(role.value)),
})).filter(category => category.indicators.length))
const ratingLegends = computed(() => {
  const scales = new Map<string, { levels: RatingLevel[]; questions: string[]; scored: boolean }>()
  for (const { indicators } of categories.value) {
    for (const item of indicators) {
      if (item.question.type !== 'rating') continue
      const key = JSON.stringify([item.question.levels, item.scored])
      const scale = scales.get(key)
      if (scale) scale.questions.push(item.name)
      else scales.set(key, { levels: item.question.levels, questions: [item.name], scored: item.scored })
    }
  }
  return [...scales.values()]
})
type Answer = components['schemas']['AnswerSchema']
type InputValue = string | number | boolean | number[]
const answers = ref<Record<string, InputValue>>({})
const comments = ref<Record<string, string>>({})
const evidence = ref<Record<string, string>>({})
const observed = ref<Record<string, boolean>>({})
const noneSelected = ref<Record<string, boolean>>({})
const result = ref<components['schemas']['PreviewDto']>()
const scoreSummary = computed(() => props.task?.submitted_score ?? result.value)
const errors = ref<components['schemas']['FieldIssue'][]>([])
const busy = ref(false)
const failed = ref(false)

watch(roleOptions, (options) => {
  if (!props.task && options[0] && !options.some(item => item.value === role.value)) role.value = options[0].value
}, { immediate: true })
watch(role, () => {
  answers.value = {}; comments.value = {}; evidence.value = {}; observed.value = {}; noneSelected.value = {}
})
watch([answers, comments, evidence, observed, noneSelected, role], () => { result.value = undefined; errors.value = []; failed.value = false }, { deep: true })

watch(() => props.task, task => {
  if (!task) return
  answers.value = {}; comments.value = {}; evidence.value = {}; observed.value = {}; noneSelected.value = {}
  for (const entry of task.answers) {
    const { indicator_id: id, answer } = entry
    comments.value[id] = entry.comment
    evidence.value[id] = entry.evidence_link ?? ''
    if (answer.type === 'not_observed') observed.value[id] = true
    else if (answer.type === 'multi_select' && !answer.value.length) noneSelected.value[id] = true
    else answers.value[id] = answer.value
  }
}, { immediate: true })

function payload() {
  return categories.value.flatMap(category => category.indicators.flatMap(item => {
    const answer = response(item)
    return answer ? [{
      indicator_id: item.id, answer, comment: comments.value[item.id] ?? '',
      evidence_link: answer.type === 'not_observed' ? undefined : evidence.value[item.id]?.trim() || undefined,
    }] : []
  }))
}

async function saveTask(submit: boolean) {
  if (!props.task || readonly.value || busy.value) return
  const { id, revision } = props.task.summary
  busy.value = true
  errors.value = []
  failed.value = false
  try {
    const { response, error } = await apiClient.PUT('/api/companies/{company_id}/my-reviews/{task_id}', {
      params: { path: { company_id: props.companyId, task_id: id } },
      body: { revision, submit, answers: payload() },
    })
    if (response.ok) emit('saved', submit)
    else if (error?.length) errors.value = error
    else failed.value = true
  } catch { failed.value = true }
  finally { busy.value = false }
}

function response(item: Indicator): Answer | undefined {
  if (observed.value[item.id]) return { type: 'not_observed' }
  if (item.scored && item.question.type === 'multi_select' && noneSelected.value[item.id]) {
    return { type: 'multi_select', value: [] }
  }
  const value = answers.value[item.id]
  if (value === '' || value == null || (Array.isArray(value) && !value.length)) return
  switch (item.question.type) {
    case 'rating': return { type: 'rating', value: Number(value) }
    case 'points': return { type: 'points', value: String(value) }
    case 'percentage': return { type: 'percentage', value: String(value) }
    case 'yes_no': return { type: 'yes_no', value: value === true }
    case 'long_text': return { type: 'long_text', value: String(value) }
    case 'single_select': return { type: 'single_select', value: Number(value) }
    case 'multi_select': return { type: 'multi_select', value: Array.isArray(value) ? value : [] }
  }
}

async function preview() {
  busy.value = true
  errors.value = []
  result.value = undefined
  failed.value = false
  try {
    const { data, error } = await apiClient.POST('/api/companies/{company_id}/review-templates/preview', {
      params: { path: { company_id: props.companyId } }, body: { definition: props.definition, role: legacy.value ? role.value : undefined, answers: payload() },
    })
    if (data) result.value = data
    else if (error?.length) errors.value = error
    else failed.value = true
  } catch {
    failed.value = true
  } finally { busy.value = false }
}

function fieldName(field: string) {
  return categories.value.flatMap(category => category.indicators).find(item => item.id === field)?.name ?? field
}
</script>

<template>
  <section class="editor-panel">
    <h2>{{ task ? definition.name : 'Reviewer preview' }}</h2>
    <div v-if="scoreSummary" class="sticky top-[calc(56px+0.5rem)] z-10 flex flex-wrap items-center gap-x-3 gap-y-1 rounded-lg border border-[var(--line)] bg-[var(--surface)] px-3 py-2 shadow-sm" role="status">
      <strong>{{ task ? 'Final score' : 'Score preview' }}</strong>
      <span v-if="scoreSummary.status === 'feedback_only'">Feedback only</span>
      <span v-else-if="scoreSummary.status === 'incomplete'">Incomplete</span>
      <template v-else>
        <span v-if="definition.show_numeric_score && scoreSummary.total != null">{{ scoreSummary.total }} / 100</span>
        <span class="inline-flex items-center gap-2">
          <span aria-hidden="true" class="inline-block size-2.5 rounded-full border border-[var(--line)]" :style="{ backgroundColor: legendColor(scoreSummary.band.color) }"></span>
          {{ scoreSummary.band.label }}
        </span>
      </template>
    </div>
    <p v-if="!categories.length">Add at least one question to preview the form.</p>
    <form v-else class="grid gap-5" @submit.prevent="task ? saveTask(true) : preview()">
      <VSelect v-if="legacy && !task" v-model="role" label="Preview as" :items="roleOptions" variant="outlined" hide-details :disabled="busy" />
      <p v-if="definition.instructions" class="whitespace-pre-wrap">{{ definition.instructions }}</p>
      <section v-for="category in categories" :key="category.id" class="grid gap-3 border-t border-[var(--line)] pt-3">
        <h3 class="m-0">{{ category.name }}<small v-if="category.weight != null"> · {{ category.weight }}%</small></h3>
        <fieldset v-for="item in category.indicators" :key="item.id" :disabled="busy || readonly" class="m-0 grid gap-2 rounded-lg border border-[var(--line)] p-3">
          <legend class="px-1 font-semibold">{{ item.name }}<span v-if="item.required"> · Required</span></legend>
          <p class="whitespace-pre-wrap">{{ item.prompt }}</p>
          <p v-if="item.guidance" class="whitespace-pre-wrap text-sm text-slate-600">{{ item.guidance }}</p>
          <VCheckbox v-if="item.allow_not_observed" v-model="observed[item.id]" label="Not observed" density="compact" hide-details />
          <template v-if="!observed[item.id]">
            <template v-if="item.question.type === 'rating'">
              <VSelect v-model="answers[item.id]" :label="'Rating for ' + item.name" :items="item.question.levels.map(level => ({ value: level.level, title: level.level + (level.label ? ' · ' + level.label : '') }))" variant="outlined" hide-details />
            </template>
            <VTextField v-else-if="item.question.type === 'points' || item.question.type === 'percentage'" v-model="answers[item.id]"
              :label="item.question.type === 'points' ? 'Points out of ' + item.question.maximum : 'Percentage (0–100)'" type="number" min="0"
              :max="item.question.type === 'points' ? item.question.maximum : '100'" :step="item.question.increment" variant="outlined" hide-details />
            <VSelect v-else-if="item.question.type === 'yes_no'" v-model="answers[item.id]" label="Answer"
              :items="[{ title: 'Yes', value: true }, { title: 'No', value: false }]" variant="outlined" hide-details />
            <VTextarea v-else-if="item.question.type === 'long_text'" v-model="answers[item.id]" label="Answer" rows="2" maxlength="4000" variant="outlined" hide-details />
            <template v-else>
              <VCheckbox v-if="item.scored && item.question.type === 'multi_select'" v-model="noneSelected[item.id]"
                label="None of these apply" density="compact" hide-details />
              <VSelect v-model="answers[item.id]" label="Answer" :multiple="item.question.type === 'multi_select'"
                :disabled="item.scored && item.question.type === 'multi_select' && noneSelected[item.id]"
                :items="item.question.options.map((title, value) => ({ title, value }))" variant="outlined" hide-details />
            </template>
          </template>
          <VTextarea v-if="item.require_comment" v-model="comments[item.id]" label="Supporting comment (required)" rows="2" maxlength="4000" variant="outlined" hide-details />
          <div v-if="!observed[item.id] && item.evidence_link && item.evidence_link !== 'off'">
            <VTextField v-model="evidence[item.id]" :label="item.evidence_link === 'required' ? 'Evidence link (required)' : 'Evidence link (optional)'"
              type="url" maxlength="2048" variant="outlined" hide-details />
          </div>
        </fieldset>
      </section>
      <div v-if="task && !readonly" class="flex flex-wrap gap-2">
        <VBtn type="submit" color="primary" :disabled="busy">Submit review</VBtn>
        <VBtn type="button" variant="outlined" :disabled="busy" @click="saveTask(false)">Save private draft</VBtn>
      </div>
      <VBtn v-else-if="!task" type="submit" color="primary" class="justify-self-start" :loading="busy">Try answers</VBtn>
      <p v-if="failed" role="alert">{{ task ? 'Could not save this review. Reload the task if its status has changed.' : 'Could not preview the template.' }}</p>
      <ul v-if="errors.length" role="alert" class="m-0 pl-5">
        <li v-for="(error, index) in errors" :key="index">{{ fieldName(error.field) }} · {{ error.message }}</li>
      </ul>
      <div v-if="result && result.status !== 'feedback_only'" class="grid gap-2">
        <p v-if="result.status === 'complete' && result.band.description">{{ result.band.description }}</p>
        <ul class="m-0 pl-5">
          <li v-for="row in result.categories" :key="row.category_id">
            {{ definition.categories.find(category => category.id === row.category_id)?.name }} · {{ row.score == null ? 'Unscored' : row.score + '/100' }}
          </li>
        </ul>
      </div>
    </form>
    <details v-if="ratingLegends.length" class="mt-4 border-t border-[var(--line)] pt-3">
      <summary class="cursor-pointer font-medium">Rating legend</summary>
      <section v-for="(scale, index) in ratingLegends" :key="index" class="grid gap-2 pt-3 text-sm">
        <h3 class="font-medium">{{ scale.questions.join(', ') }}</h3>
        <ul class="m-0 grid list-none gap-2 p-0">
          <li v-for="level in scale.levels" :key="level.level">
            <span aria-hidden="true" class="mr-2 inline-block size-2.5 rounded-full border border-[var(--line)]" :style="{ backgroundColor: legendColor(level.color) }"></span>
            <strong>{{ level.level }}{{ level.label ? ' · ' + level.label : '' }}</strong>
            <span v-if="level.description"> · {{ level.description }}</span>
            <span v-if="scale.scored && level.score != null"> · {{ level.score }}/100</span>
          </li>
        </ul>
      </section>
    </details>
  </section>
</template>
