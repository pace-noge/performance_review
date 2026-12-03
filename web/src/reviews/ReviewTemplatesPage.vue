<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { VBtn } from 'vuetify/components/VBtn'
import { VCheckbox } from 'vuetify/components/VCheckbox'
import { VSelect } from 'vuetify/components/VSelect'
import { VTextarea } from 'vuetify/components/VTextarea'
import { VTextField } from 'vuetify/components/VTextField'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'
import ReviewIndicatorEditor from './ReviewIndicatorEditor.vue'
import ReviewTemplatePreview from './ReviewTemplatePreview.vue'
import ReviewColorInput from './ReviewColorInput.vue'
import { convertLegacyTemplate, copy, duplicateIndicator, move, newCategory, newIndicator, newTemplate, purposes, roles, type Category, type Indicator, type Role, type Template } from './reviewTemplates'

const props = defineProps<{ companyId: string }>()
const path = { company_id: props.companyId }
const listPath = '/companies/' + props.companyId + '/reviews/templates'
const items = ref<components['schemas']['TemplateList']['items']>([])
const scales = ref<components['schemas']['ScaleDto'][]>([])
const current = ref<components['schemas']['TemplateDto']>()
const draft = ref<Template>()
const page = ref(0)
const hasMore = ref(false)
const previewing = ref(false)
const busy = ref(false)
const loading = ref(true)
const notice = ref('')
const error = ref('')
const issues = ref<components['schemas']['FieldIssue'][]>([])
const templateId = new URLSearchParams(window.location.search).get('template')
const readOnly = computed(() => Boolean(current.value && (!current.value.draft || current.value.archived)))
const customWeights = computed(() => draft.value?.categories.some(category => category.weight != null))
const totalWeight = computed(() => (draft.value?.categories ?? []).reduce((sum, category) => sum + Number(category.weight ?? 0), 0))
const legacyRole = ref<Role>('manager')
const legacyRoles = computed(() => roles.filter(role => draft.value?.categories.some(category => category.indicators.some(item => item.roles?.includes(role.value)))))
const converting = computed(() => Boolean(draft.value && draft.value.scoring_enabled == null && !readOnly.value))
const title = computed(() => current.value?.definition.name ?? 'New review template')
const recordPath = computed(() => ({ ...path, template_id: current.value!.id }))

function open(id: string) { window.location.href = listPath + '?template=' + encodeURIComponent(id) }

async function loadList() {
  loading.value = true
  error.value = ''
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/review-templates', { params: { path, query: { offset: page.value * 50 } } })
    if (!data) throw new Error()
    items.value = data.items
    hasMore.value = data.has_more
  } catch { error.value = 'Could not load review templates.' }
  finally { loading.value = false }
}

async function loadTemplate(id: string) {
  loading.value = true
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/review-templates/{template_id}', { params: { path: { ...path, template_id: id } } })
    if (!data) throw new Error()
    current.value = data
    draft.value = copy(data.definition)
    legacyRole.value = legacyRoles.value[0]?.value ?? 'manager'
  } catch { error.value = 'Could not load this review template.' }
  finally { loading.value = false }
}

function start(purpose?: Template['purpose']) {
  current.value = undefined
  draft.value = newTemplate(purpose)
  previewing.value = false
  issues.value = []
  error.value = ''
}

function problem(status: number, detail?: components['schemas']['FieldIssue'][]) {
  issues.value = detail ?? []
  error.value = status === 409 ? 'The template changed. Reload it before making more changes.'
    : issues.value.length ? 'Update the fields listed below.' : 'Could not save the template.'
}

async function save() {
  if (!draft.value || readOnly.value || busy.value) return
  busy.value = true
  error.value = notice.value = ''
  issues.value = []
  try {
    if (!current.value) {
      const { data, response, error: detail } = await apiClient.POST('/api/companies/{company_id}/review-templates', { params: { path }, body: { definition: draft.value } })
      if (data) open(data.id)
      else problem(response.status, detail)
    } else {
      const { response, error: detail } = await apiClient.PUT('/api/companies/{company_id}/review-templates/{template_id}', {
        params: { path: recordPath.value }, body: { revision: current.value.revision, definition: draft.value },
      })
      if (!response.ok) problem(response.status, detail)
      else {
        await loadTemplate(current.value.id)
        if (!error.value) notice.value = 'Draft saved.'
      }
    }
  } catch { error.value = 'Could not save the template.' }
  finally { busy.value = false }
}

async function action(action: components['schemas']['TemplateAction']) {
  if (!current.value || busy.value) return
  if (action === 'archive' && !window.confirm('Archive this template? Existing published versions remain available in history.')) return
  // Publish the saved draft that the server validated for this revision.
  if (action === 'publish' && JSON.stringify(draft.value) !== JSON.stringify(current.value.definition)) {
    error.value = 'Save your changes before publishing.'
    return
  }
  busy.value = true
  error.value = notice.value = ''
  issues.value = []
  try {
    const { response, error: detail } = await apiClient.POST('/api/companies/{company_id}/review-templates/{template_id}/actions', {
      params: { path: recordPath.value }, body: { revision: current.value.revision, action },
    })
    if (!response.ok) problem(response.status, detail)
    else {
      await loadTemplate(current.value.id)
      if (!error.value) notice.value = action === 'publish' ? 'Template published.' : action === 'archive' ? 'Template archived.' : 'New draft created.'
    }
  } catch { error.value = 'Could not update the template.' }
  finally { busy.value = false }
}

function qualifyTemplate(enabled: boolean | null) {
  const template = draft.value
  if (!template) return
  template.scoring_enabled = enabled === true
  if (template.scoring_enabled) {
    for (const category of template.categories) {
      for (const item of category.indicators) {
        if (item.question.type === 'points' || item.question.type === 'rating') item.scored = true
      }
    }
    return
  }
  for (const category of template.categories) {
    category.weight = null
    for (const item of category.indicators) {
      item.scored = false
      item.weight = null
    }
  }
}
function convertDraft() {
  if (!draft.value) return
  draft.value = convertLegacyTemplate(draft.value, legacyRole.value)
  error.value = ''
  notice.value = 'Review the converted questions and weights, then save the draft.'
}
function applyPointSettings(category: Category, indicator: Indicator) {
  const settings = indicator.question
  if (settings.type !== 'points') return
  const targets = category.indicators.filter(item => item.id !== indicator.id && item.question.type === 'points'
    && (item.question.maximum !== settings.maximum || item.question.increment !== settings.increment))
  if (!targets.length) return
  const label = targets.length === 1 ? 'indicator' : 'indicators'
  if (!window.confirm('Apply maximum ' + settings.maximum + ' and step ' + settings.increment + ' to ' + targets.length + ' other Points ' + label + ' in this category?')) return
  for (const target of targets) target.question = copy(settings)
}
function hasOtherPoints(category: Category, indicator: Indicator) {
  return indicator.question.type === 'points' && category.indicators.some(item => item.id !== indicator.id
    && item.question.type === 'points' && indicator.question.type === 'points'
    && (item.question.maximum !== indicator.question.maximum || item.question.increment !== indicator.question.increment))
}

function pageBy(change: number) {
  page.value += change
  void loadList()
}

function addBand() {
  draft.value?.legend.push({ minimum: '', label: '', description: '', color: '#E2E8F0' })
}

function issueLocation(field: string) {
  const parts = field.match(/^categories\.(\d+)(?:\.indicators\.(\d+))?/)
  if (!parts) return { label: field.charAt(0).toUpperCase() + field.slice(1) }
  const categoryIndex = Number(parts[1])
  const category = draft.value?.categories[categoryIndex]
  const label = category?.name || 'Category ' + (categoryIndex + 1)
  if (parts[2] == null) return { label }
  const indicatorIndex = Number(parts[2])
  const indicator = category?.indicators[indicatorIndex]
  return {
    label: label + ' / ' + (indicator?.name || 'Indicator ' + (indicatorIndex + 1)),
    id: indicator ? 'review-indicator-' + indicator.id : undefined,
  }
}

const displayedIssues = computed(() => issues.value.map(issue => ({
  ...issueLocation(issue.field),
  message: issue.message,
})))

function openIssue(id: string) {
  const target = document.getElementById(id)
  if (!(target instanceof HTMLDetailsElement)) return
  target.open = true
  target.querySelector('summary')?.focus({ preventScroll: true })
  target.scrollIntoView({ block: 'center' })
}

onMounted(() => {
  if (templateId) void loadTemplate(templateId)
  else void loadList()
  apiClient.GET('/api/companies/{company_id}/review-rating-scales', { params: { path } })
    .then(({ data }) => { scales.value = data ?? [] }).catch(() => {})
})
</script>

<template>
  <div class="page-top">
    <h1 class="page-heading">{{ draft ? title : 'Review templates' }}</h1>
    <VBtn v-if="draft" :href="listPath" variant="outlined">All templates</VBtn>
    <VBtn v-else-if="!templateId" color="primary" @click="start()">Create template</VBtn>
  </div>
  <p v-if="notice" role="status" class="mb-3">{{ notice }}</p>
  <div v-if="error" role="alert" class="alert mb-4">
    <p>{{ error }}</p>
    <ul v-if="issues.length" class="m-0 mt-2 pl-5">
      <li v-for="(issue, index) in displayedIssues" :key="index">
        <button v-if="issue.id" type="button" class="text-left font-medium underline" @click="openIssue(issue.id)">{{ issue.label }}</button>
        <span v-else>{{ issue.label }}</span>
        · {{ issue.message }}
      </li>
    </ul>
  </div>
  <p v-if="loading" role="status">Loading templates…</p>
  <template v-else-if="draft">
    <p class="mb-3 text-sm text-slate-600" v-if="current">Version {{ current.version }} · {{ current.archived ? 'Archived' : current.draft ? 'Draft' : 'Published' }}</p>
    <ReviewTemplatePreview v-if="previewing || readOnly" :company-id="companyId" :definition="draft" />
    <section v-else-if="converting" class="editor-panel">
      <h2>Convert this draft</h2>
      <p>This draft has questions assigned by reviewer role. Choose which role’s questions to keep. The review cycle will assign the resulting template.</p>
      <VSelect v-if="legacyRoles.length" v-model="legacyRole" label="Keep questions for" :items="legacyRoles" variant="outlined" hide-details />
      <VBtn class="justify-self-start" color="primary" @click="convertDraft">Convert draft</VBtn>
    </section>
    <form v-else id="review-template-builder" class="grid gap-4" @submit.prevent="save">
      <section class="editor-panel">
        <h2>Template details</h2>
        <VTextField v-model="draft.name" label="Template name" maxlength="120" required variant="outlined" hide-details />
        <VSelect v-model="draft.purpose" label="Review purpose" :items="purposes" variant="outlined" hide-details />
        <VTextarea v-model="draft.instructions" label="Reviewer instructions" maxlength="4000" rows="2" variant="outlined" hide-details />
        <VCheckbox :model-value="draft.scoring_enabled" label="Enable scoring" hide-details @update:model-value="qualifyTemplate" />
        <p v-if="draft.scoring_enabled" class="text-sm">
          {{ customWeights ? 'Custom category weights · ' + Number(totalWeight.toFixed(4)) + ' / 100%' : 'Scored categories are equally weighted.' }}
        </p>
      </section>
      <section v-for="(category, categoryIndex) in draft.categories" :key="category.id" class="editor-panel">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h2>{{ category.name || 'Category ' + (categoryIndex + 1) }}</h2>
          <div class="flex flex-wrap gap-1">
            <VBtn size="small" variant="text" :disabled="categoryIndex === 0" :aria-label="'Move category ' + (categoryIndex + 1) + ' up'" @click="move(draft.categories, categoryIndex, -1)">Move up</VBtn>
            <VBtn size="small" variant="text" :disabled="categoryIndex + 1 === draft.categories.length" :aria-label="'Move category ' + (categoryIndex + 1) + ' down'" @click="move(draft.categories, categoryIndex, 1)">Move down</VBtn>
            <VBtn size="small" variant="text" color="error" @click="draft.categories.splice(categoryIndex, 1)">Remove category</VBtn>
          </div>
        </div>
        <div class="grid gap-3 sm:grid-cols-2">
          <VTextField v-model="category.name" label="Category name" maxlength="120" variant="outlined" hide-details />
          <VTextField v-if="draft.scoring_enabled" v-model="category.weight" label="Category weight %" hint="Leave all category weights blank to weight scored categories equally." persistent-hint type="number" min="0" max="100" step="any" variant="outlined"
            @update:model-value="value => { if (value === '') category.weight = null }" />
        </div>
        <details v-for="(indicator, index) in category.indicators" :key="indicator.id" :id="'review-indicator-' + indicator.id" open class="policy-stage">
          <summary>{{ indicator.name || 'Indicator ' + (index + 1) }}</summary>
          <div class="grid gap-3 p-3">
            <ReviewIndicatorEditor :model-value="indicator" :scales="scales" :scoring="draft.scoring_enabled === true" @update:model-value="value => category.indicators[index] = value" />
            <div class="flex flex-wrap gap-1">
              <VBtn size="small" variant="text" :disabled="index === 0" :aria-label="'Move indicator ' + (index + 1) + ' up'" @click="move(category.indicators, index, -1)">Move up</VBtn>
              <VBtn size="small" variant="text" :disabled="index + 1 === category.indicators.length" :aria-label="'Move indicator ' + (index + 1) + ' down'" @click="move(category.indicators, index, 1)">Move down</VBtn>
              <VBtn size="small" variant="text" :disabled="category.indicators.length >= 100" @click="category.indicators.splice(index + 1, 0, duplicateIndicator(indicator))">Duplicate indicator</VBtn>
              <VBtn v-if="hasOtherPoints(category, indicator)" size="small" variant="text" @click="applyPointSettings(category, indicator)">Apply point settings to this category</VBtn>
              <VBtn size="small" variant="text" color="error" @click="category.indicators.splice(index, 1)">Remove indicator</VBtn>
            </div>
          </div>
        </details>
        <VBtn class="justify-self-start" variant="outlined" :disabled="category.indicators.length >= 100" @click="category.indicators.push(newIndicator(category.indicators.at(-1)))">Add indicator</VBtn>
      </section>
      <VBtn class="justify-self-start" variant="outlined" :disabled="draft.categories.length >= 30" @click="draft.categories.push(newCategory())">Add category</VBtn>
      <section v-if="draft.scoring_enabled" class="editor-panel">
        <h2>Final score legend</h2>
        <p class="text-sm">Each level applies from its minimum score up to the next cutoff.</p>
        <div v-for="(band, index) in draft.legend" :key="index" class="grid items-start gap-2 sm:grid-cols-2 lg:grid-cols-5">
          <VTextField v-model="band.minimum" label="Minimum score" type="number" min="0" max="100" step="0.01" variant="outlined" hide-details />
          <VTextField v-model="band.label" label="Displayed level" maxlength="100" variant="outlined" hide-details />
          <ReviewColorInput v-model="band.color" />
          <VTextField v-model="band.description" label="Description" maxlength="4000" variant="outlined" hide-details />
          <VBtn variant="text" @click="draft.legend.splice(index, 1)">Remove level</VBtn>
        </div>
        <VBtn class="justify-self-start" variant="outlined" :disabled="draft.legend.length >= 20" @click="addBand">Add score band</VBtn>
        <VCheckbox v-model="draft.show_numeric_score" label="Show score alongside the final level" hide-details />
      </section>
    </form>
    <div class="mt-4 flex flex-wrap gap-2">
      <VBtn v-if="!readOnly && !previewing && !converting" form="review-template-builder" type="submit" color="primary" :loading="busy">Save draft</VBtn>
      <VBtn v-if="!readOnly" variant="outlined" :disabled="busy" @click="previewing = !previewing">{{ previewing ? 'Back to editor' : 'Preview form' }}</VBtn>
      <VBtn v-if="current?.draft && !current.archived && !converting" variant="outlined" :disabled="busy" @click="action('publish')">Publish</VBtn>
      <VBtn v-if="current && !current.draft && !current.archived" color="primary" :disabled="busy" @click="action('new_draft')">Create new draft</VBtn>
      <VBtn v-if="current && !current.archived" variant="text" :disabled="busy" @click="action('archive')">Archive</VBtn>
    </div>
  </template>
  <template v-else-if="!templateId">
    <section class="editor-panel mb-4">
      <h2>Copy a starter template</h2>
      <div class="flex flex-wrap gap-2">
        <VBtn v-for="purpose in purposes" :key="purpose.value" variant="outlined" @click="start(purpose.value)">{{ purpose.title }}</VBtn>
      </div>
    </section>
    <section class="editor-panel">
      <h2>Company templates</h2>
      <p v-if="!items.length">No review templates yet.</p>
      <div v-for="item in items" :key="item.id" class="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--line)] pt-2">
        <div>
          <a class="font-semibold" :href="listPath + '?template=' + item.id">{{ item.name }}</a>
          <p class="text-sm text-slate-600">{{ purposes.find(purpose => purpose.value === item.purpose)?.title }} · Version {{ item.version }} · {{ item.archived ? 'Archived' : item.draft ? 'Draft' : 'Published' }}</p>
        </div>
        <VBtn variant="text" :href="listPath + '?template=' + item.id">Open template</VBtn>
      </div>
      <div v-if="page || hasMore" class="flex justify-end gap-2">
        <VBtn variant="outlined" :disabled="page === 0" @click="pageBy(-1)">Previous</VBtn>
        <VBtn variant="outlined" :disabled="!hasMore" @click="pageBy(1)">Next</VBtn>
      </div>
    </section>
  </template>
</template>
