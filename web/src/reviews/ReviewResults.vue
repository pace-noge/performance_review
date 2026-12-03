<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { VAlert } from 'vuetify/components/VAlert'
import { VBtn } from 'vuetify/components/VBtn'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'
import { legendColor, roles } from './reviewTemplates'

type Entry = components['schemas']['ResultEntryDto']
type Details = components['schemas']['ResultPreviewDto']
type Response = components['schemas']['ResponseSchema']
type Question = components['schemas']['QuestionSchema']
const props = defineProps<{ companyId: string; periodId?: string }>()
const company = { company_id: props.companyId }
const rows = ref<Entry[]>([])
const selected = ref<Entry>()
const result = ref<Details>()
const offset = ref(0)
const busy = ref(false)
const confirming = ref(false)
const error = ref('')
const notice = ref('')

function roleName(role: string) { return roles.find(item => item.value === role)?.title ?? role }
function releaseDate(value: string) { return new Date(value).toLocaleDateString() }
function showAnswer(response: Response, question: Question) {
  const entry = response.answer
  switch (entry.type) {
    case 'not_observed': return 'Not observed'
    case 'yes_no': return entry.value ? 'Yes' : 'No'
    case 'percentage': return entry.value + '%'
    case 'rating': return question.type === 'rating'
      ? question.levels.find(level => level.level === entry.value)?.label || String(entry.value) : String(entry.value)
    case 'single_select': return 'options' in question ? question.options[entry.value] : undefined
    case 'multi_select': return 'options' in question
      ? entry.value.map(index => question.options[index]).join(', ') || 'None of these apply' : undefined
    default: return entry.value
  }
}

async function load(page = offset.value) {
  busy.value = true
  error.value = ''
  try {
    const { data } = props.periodId
      ? await apiClient.GET('/api/companies/{company_id}/review-periods/{period_id}/results', {
        params: { path: { ...company, period_id: props.periodId }, query: { offset: page } },
      })
      : await apiClient.GET('/api/companies/{company_id}/my-review-results', { params: { path: company, query: { offset: page } } })
    if (!data) throw new Error()
    rows.value = data
    offset.value = page
  } catch { error.value = 'Could not load review results.' }
  finally { busy.value = false }
}
async function open(entry: Entry) {
  busy.value = true
  error.value = ''
  confirming.value = false
  try {
    const { data, response } = props.periodId
      ? await apiClient.GET('/api/companies/{company_id}/review-periods/{period_id}/results/{employee_id}', {
        params: { path: { ...company, period_id: props.periodId, employee_id: entry.id } },
      })
      : await apiClient.GET('/api/companies/{company_id}/my-review-results/{period_id}', {
        params: { path: { ...company, period_id: entry.id } },
      })
    if (!data) {
      error.value = response.status === 403 && props.periodId
        ? 'This result requires another company admin to preview and release it.' : 'Could not open this result.'
      return
    }
    selected.value = entry
    result.value = data
  } catch { error.value = 'Could not open this result.' }
  finally { busy.value = false }
}
async function release() {
  if (!props.periodId || !selected.value || busy.value) return
  const entry = selected.value
  busy.value = true
  error.value = ''
  try {
    const { response, error: detail } = await apiClient.POST('/api/companies/{company_id}/review-periods/{period_id}/results/{employee_id}/release', {
      params: { path: { ...company, period_id: props.periodId, employee_id: entry.id } },
    })
    if (!response.ok) {
      error.value = detail?.map(issue => issue.message).join(' ') || 'Could not release this result.'
      return
    }
    notice.value = 'Result released.'
    await open(entry)
  } catch { error.value = 'Could not release this result.' }
  finally { busy.value = false }
}
function back() { result.value = undefined; selected.value = undefined; notice.value = ''; void load() }
onMounted(() => load())
</script>

<template>
  <section :class="periodId ? 'grid w-full gap-3 rounded-lg border border-[var(--line)] p-4' : 'editor-panel'" :aria-busy="busy">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <component :is="periodId ? 'h3' : 'h1'" :class="!periodId ? 'page-heading' : ''">{{ periodId ? 'Review results' : 'My Review Results' }}</component>
      <VBtn v-if="result" variant="outlined" :disabled="busy" @click="back">All results</VBtn>
    </div>
    <VAlert v-if="error" type="error" variant="tonal">{{ error }}</VAlert>
    <VAlert v-if="notice" type="success" variant="tonal">{{ notice }}</VAlert>
    <p v-if="busy" role="status">Loading…</p>
    <template v-if="result">
      <div>
        <h2>{{ result.employee }} · {{ result.period }}</h2>
        <p v-if="result.released_at">Released {{ releaseDate(result.released_at) }}</p>
        <p v-else>{{ result.submitted }} submitted · {{ result.required_remaining }} required tasks remaining</p>
        <p v-if="result.score.status === 'off'">Combined scoring is off.</p>
        <p v-else-if="result.score.status === 'incomplete'">Combined score incomplete</p>
        <p v-else>
          <strong>{{ result.score.total }} / 100</strong>
          <span aria-hidden="true" class="mx-2 inline-block size-2.5 rounded-full border border-[var(--line)]" :style="{ backgroundColor: legendColor(result.score.band.color) }"></span>
          <span>{{ result.score.band.label }}</span>
          <span v-if="result.score.band.description"> · {{ result.score.band.description }}</span>
        </p>
      </div>
      <div v-if="result.roles.length" class="grid gap-2 sm:grid-cols-2">
        <article v-for="row in result.roles" :key="row.role" class="grid gap-1 rounded border border-[var(--line)] p-3">
          <h3>{{ roleName(row.role) }}</h3>
          <p>{{ row.weight != null ? row.weight + '% of overall score' : 'Feedback only' }}</p>
          <p v-if="row.weight != null">{{ row.questionnaire_average ?? 'No' }} questionnaire average · {{ row.questionnaires }} scored</p>
          <p v-if="row.goal_weight != null">Goals {{ row.goal_average ?? 'unavailable' }} · {{ row.goal_weight }}% of role score</p>
          <p v-if="row.weight != null && row.score != null">Role score {{ row.score }} / 100</p>
          <p v-if="row.missing.length">Missing {{ row.missing.join(', ').toLowerCase() }}</p>
        </article>
      </div>
      <section v-if="result.feedback.length" class="grid gap-3" aria-label="Released feedback">
        <h2>Released feedback</h2>
        <details v-for="(feedback, index) in result.feedback" :key="index" class="rounded border border-[var(--line)] p-3">
          <summary>{{ roleName(feedback.role) }} · {{ feedback.template.name }}</summary>
          <section v-for="category in feedback.template.categories" :key="category.id" class="grid gap-2 py-2">
            <h3>{{ category.name }}</h3>
            <template v-for="item in category.indicators" :key="item.id">
              <article v-for="answer in feedback.answers.filter(row => row.indicator_id === item.id)" :key="answer.indicator_id">
                <strong>{{ item.name }}</strong>
                <p>{{ item.prompt }}</p>
                <p class="whitespace-pre-wrap">{{ showAnswer(answer, item.question) }}</p>
                <p v-if="answer.comment" class="whitespace-pre-wrap">{{ answer.comment }}</p>
                <p v-if="answer.evidence_link"><a :href="answer.evidence_link" target="_blank" rel="noopener noreferrer">View evidence</a></p>
              </article>
            </template>
          </section>
        </details>
      </section>
      <div v-if="periodId && !result.released_at">
        <VBtn v-if="!confirming" color="primary" :disabled="busy || result.required_remaining > 0 || result.submitted === 0" @click="confirming = true">Release to employee</VBtn>
        <div v-else class="grid gap-2">
          <p>This publishes the current result to {{ result.employee }}. Reviews submitted later will be excluded from this release.</p>
          <div class="flex gap-2">
            <VBtn color="primary" :loading="busy" @click="release">Confirm release</VBtn>
            <VBtn variant="text" :disabled="busy" @click="confirming = false">Cancel</VBtn>
          </div>
        </div>
      </div>
      <details v-if="result.legend.length" class="mt-2 border-t border-[var(--line)] pt-3">
        <summary class="cursor-pointer font-medium">Score legend</summary>
        <ul class="m-0 grid list-none gap-2 px-0 py-2 text-sm">
          <li v-for="band in result.legend" :key="band.minimum">
            <span aria-hidden="true" class="mr-2 inline-block size-2.5 rounded-full border border-[var(--line)]" :style="{ backgroundColor: legendColor(band.color) }"></span>
            <strong>{{ band.label }}</strong>
            {{ band.minimum }}+ <span v-if="band.description"> · {{ band.description }}</span>
          </li>
        </ul>
      </details>
    </template>
    <template v-else>
      <p v-if="!busy && !rows.length">{{ periodId ? 'No participant results.' : 'No results have been released to you.' }}</p>
      <article v-for="row in rows" :key="row.id" class="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--line)] py-2">
        <div><strong>{{ row.name }}</strong><p>{{ row.released_at ? 'Released ' + releaseDate(row.released_at) : 'Unreleased' }}</p></div>
        <VBtn variant="tonal" :disabled="busy" @click="open(row)">{{ row.released_at ? 'View result' : 'Preview result' }}</VBtn>
      </article>
      <div v-if="offset || rows.length === 50" class="flex justify-end gap-2">
        <VBtn variant="outlined" :disabled="!offset || busy" @click="load(offset - 50)">Previous</VBtn>
        <VBtn variant="outlined" :disabled="rows.length < 50 || busy" @click="load(offset + 50)">Next</VBtn>
      </div>
    </template>
  </section>
</template>
