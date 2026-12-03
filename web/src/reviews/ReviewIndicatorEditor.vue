<script setup lang="ts">
import { VBtn } from 'vuetify/components/VBtn'
import { VCheckbox } from 'vuetify/components/VCheckbox'
import { VSelect } from 'vuetify/components/VSelect'
import { VTextarea } from 'vuetify/components/VTextarea'
import { VTextField } from 'vuetify/components/VTextField'
import type { components } from '../api/schema'
import ReviewRatingLevels from './ReviewRatingLevels.vue'
import { newQuestion, type Indicator, type Question } from './reviewTemplates'

const props = defineProps<{ scales: components['schemas']['ScaleDto'][]; scoring: boolean }>()
const item = defineModel<Indicator>({ required: true })
const types: { title: string; value: Question['type'] }[] = [
  { title: 'Rating', value: 'rating' }, { title: 'Points', value: 'points' }, { title: 'Percentage', value: 'percentage' },
  { title: 'Yes/No', value: 'yes_no' }, { title: 'Long text', value: 'long_text' },
  { title: 'Single select', value: 'single_select' }, { title: 'Multi-select', value: 'multi_select' },
]
const evidenceOptions = [
  { title: 'Off', value: 'off' },
  { title: 'Optional', value: 'optional' },
  { title: 'Required', value: 'required' },
] as const
function changeType(type: Question['type']) {
  item.value.question = newQuestion(type)
  if (props.scoring && (type === 'points' || type === 'rating')) {
    item.value.scored = true
  }
  if (type === 'long_text' || type === 'single_select' || type === 'multi_select') {
    item.value.scored = false
    item.value.weight = null
  }
}
function setOptionScore(index: number, value: string | null) {
  const question = item.value.question
  if (question.type !== 'single_select') return
  question.scores = question.options.map((_, position) =>
    position === index ? (value || null) : question.scores?.[position] ?? null)
}
function setCredit(index: number, credited: boolean | null) {
  const question = item.value.question
  if (question.type !== 'multi_select') return
  const options = (question.credited_options ?? []).filter(option => option !== index)
  if (credited) options.push(index)
  question.credited_options = options.sort((a, b) => a - b)
}
function addOption() {
  const question = item.value.question
  if (question.type !== 'single_select' && question.type !== 'multi_select') return
  question.options.push('')
  if (question.type === 'single_select' && question.scores) question.scores.push(null)
}
function removeOption(index: number) {
  const question = item.value.question
  if (question.type !== 'single_select' && question.type !== 'multi_select') return
  question.options.splice(index, 1)
  if (question.type === 'single_select') question.scores?.splice(index, 1)
  else if (question.credited_options) {
    question.credited_options = question.credited_options
      .filter(option => option !== index).map(option => option > index ? option - 1 : option)
  }
}
</script>

<template>
  <div class="grid gap-3">
    <VTextField v-model="item.name" label="Indicator name" maxlength="120" variant="outlined" hide-details />
    <VTextarea v-model="item.prompt" label="Question reviewers will see (required)" rows="2" maxlength="4000" variant="outlined" hide-details />
    <VTextarea v-model="item.guidance" label="Guidance or examples" rows="2" maxlength="4000" variant="outlined" hide-details />
    <VSelect :model-value="item.question.type" label="Answer type" :items="types" variant="outlined" hide-details @update:model-value="changeType" />
    <template v-if="item.question.type === 'rating'">
      <VSelect v-if="scales.length" label="Copy a company rating scale" :items="scales" item-title="name" return-object
        variant="outlined" hide-details @update:model-value="scale => { if (scale && item.question.type === 'rating') item.question.levels = scale.levels.map(level => ({ ...level })) }" />
      <ReviewRatingLevels v-model="item.question.levels" />
    </template>
    <div v-if="item.question.type === 'points' || item.question.type === 'percentage'" class="grid gap-3 sm:grid-cols-2">
      <VTextField v-if="item.question.type === 'points'" v-model="item.question.maximum" label="Maximum points" type="number" step="any" variant="outlined" hide-details />
      <VTextField v-model="item.question.increment" label="Allowed increment" type="number" step="any" variant="outlined"
        :hint="item.question.type === 'points' ? 'Must divide the maximum points evenly.' : 'Must divide 100 evenly.'" persistent-hint />
    </div>
    <VSelect v-if="item.question.type === 'yes_no' && item.scored" v-model="item.question.expected" label="Expected answer"
      :items="[{ title: 'Yes', value: true }, { title: 'No', value: false }]" variant="outlined" hide-details />
    <template v-if="item.question.type === 'single_select' || item.question.type === 'multi_select'">
      <p v-if="item.scored && item.question.type === 'single_select'" class="text-sm text-slate-600">
        Assign a score from 0 to 100 to every answer option.
      </p>
      <p v-if="item.scored && item.question.type === 'multi_select'" class="text-sm text-slate-600">
        Mark the options that earn credit. The score is the percentage of those options the reviewer selected.
      </p>
      <div v-for="(_, index) in item.question.options" :key="index" class="grid items-start gap-2 sm:grid-cols-[minmax(0,1fr)_auto_auto]">
        <VTextField v-model="item.question.options[index]" :label="'Option ' + (index + 1)" maxlength="120" variant="outlined" hide-details />
        <VTextField v-if="item.scored && item.question.type === 'single_select'" :model-value="item.question.scores?.[index] ?? ''"
          :label="'Score for option ' + (index + 1)" type="number" min="0" max="100" step="any" variant="outlined" hide-details
          @update:model-value="value => setOptionScore(index, value)" />
        <VCheckbox v-else-if="item.scored && item.question.type === 'multi_select'" :model-value="item.question.credited_options?.includes(index) ?? false"
          label="Earns credit" :aria-label="'Option ' + (index + 1) + ' earns credit'" density="compact" hide-details
          @update:model-value="value => setCredit(index, value)" />
        <VBtn variant="text" :aria-label="'Remove option ' + (index + 1)" @click="removeOption(index)">Remove</VBtn>
      </div>
      <VBtn class="justify-self-start" variant="outlined" :disabled="item.question.options.length >= 50" @click="addOption">Add option</VBtn>
    </template>
    <div class="flex flex-wrap gap-x-3">
      <VCheckbox v-model="item.required" label="Answer required" density="compact" hide-details />
      <VCheckbox v-model="item.allow_not_observed" label="Allow Not observed" density="compact" hide-details />
      <VCheckbox v-model="item.require_comment" label="Require a comment" density="compact" hide-details />
      <VCheckbox v-if="scoring && item.question.type !== 'long_text'" v-model="item.scored"
        :label="item.question.type === 'multi_select' ? 'Score as a checklist' : 'Include in score'" density="compact" hide-details @update:model-value="value => { if (!value) item.weight = null }" />
    </div>
    <VSelect :model-value="item.evidence_link ?? 'off'" label="Evidence link" :items="evidenceOptions" variant="outlined"
      hint="Ask for a link to a work sample or document that supports the answer." persistent-hint
      @update:model-value="value => item.evidence_link = value" />
    <VTextField v-if="scoring && item.scored" v-model="item.weight" label="Indicator weight % (blank for equal weight)" type="number" min="0" max="100"
      step="any" variant="outlined" hide-details @update:model-value="value => { if (value === '') item.weight = null }" />
  </div>
</template>
