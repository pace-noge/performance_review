<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import { mdiMagnify, mdiPlus } from '@mdi/js'
import { VBtn } from 'vuetify/components/VBtn'
import { VTable } from 'vuetify/components/VTable'
import { VTextField } from 'vuetify/components/VTextField'
import { apiClient } from '../api/client'
import GoalRequestsPage from './GoalRequestsPage.vue'
import GoalListRow from './GoalListRow.vue'
import FieldSelect from '../components/FieldSelect.vue'
import type { goalSections } from './goalSections'
import type { components } from '../api/schema'

const props = defineProps<{ companyId: string; companyAdmin?: boolean; section?: typeof goalSections[number] }>()
const path = { company_id: props.companyId }
const base = '/companies/' + props.companyId + '/goals'
const tabs = [{ label: 'Goals', href: base }, { label: 'My requests', href: base + '/requests' }]
const tab = tabs.find(item => item.href === window.location.pathname.replace(/\/$/, '')) ?? tabs[0]
const showGoals = tab?.href === base
const views = ['All goals', 'My responsibilities', 'Needs update', 'Needs closeout'] as const
const view = ref<typeof views[number]>('All goals')
const search = ref('')
const cycle = ref(new URLSearchParams(window.location.search).get('cycle') ?? '')
const initialView = new URLSearchParams(window.location.search).get('view')
if (initialView === 'responsibilities') view.value = 'My responsibilities'
if (initialView === 'closeout') view.value = 'Needs closeout'
const cycles = ref<components['schemas']['GoalCycleDto'][] >([])
onMounted(async () => {
  if (!showGoals) return
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/goal-cycles', { params: { path } })
    cycles.value = data ?? []
  } catch { /* The goal list is still available without cycle options. */ }
})
const page = ref(0)
const list = ref<components['schemas']['GoalListDto']>()
const loading = ref(true)
const error = ref(false)
type GoalRow = components['schemas']['GoalListItemDto']
type ChildState = { open: boolean; loading: boolean; error: boolean; rows: GoalRow[]; hasMore: boolean }
const children = ref<Record<string, ChildState>>({})
let request = 0

async function load() {
  const token = ++request
  loading.value = true
  error.value = false
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/goals', {
      params: { path, query: { q: search.value.trim(), responsibilities: view.value === 'My responsibilities',
        needs_update: view.value === 'Needs update', needs_closeout: view.value === 'Needs closeout', cycle_id: cycle.value || undefined, goal_type: props.section?.id, offset: page.value * 50 } },
    })
    if (!data) throw new Error()
    if (token === request) list.value = data
  } catch {
    if (token === request) error.value = true
  } finally {
    if (token === request) loading.value = false
  }
}

watch([view, search, cycle], () => { page.value = 0 }, { flush: 'sync' })
watch([view, search, cycle, page], (_, __, cleanup) => {
  if (!showGoals) return
  ++request
  children.value = {}
  loading.value = true
  const timer = window.setTimeout(load, 180)
  cleanup(() => window.clearTimeout(timer))
}, { immediate: true })

async function loadChildren(id: string) {
  const state = children.value[id]
  if (!state || state.loading) return
  state.loading = true
  state.error = false
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/goals', {
      params: { path, query: { parent_goal_id: id, offset: state.rows.length } },
    })
    if (!data) throw new Error()
    state.rows.push(...data.items)
    state.hasMore = data.has_more
  } catch {
    state.error = true
  } finally {
    state.loading = false
  }
}

function toggleChildren(id: string) {
  const state = children.value[id]
  if (state) {
    state.open = !state.open
    return
  }
  children.value[id] = { open: true, loading: false, error: false, rows: [], hasMore: false }
  void loadChildren(id)
}
</script>

<template>
  <div class="page-top">
    <h1 class="page-heading">{{ section?.title ?? 'Goals' }}</h1>
    <div class="flex flex-wrap justify-end gap-2">
      <VBtn :href="base + '/progress'" variant="outlined" size="small">Update progress</VBtn>
      <VBtn :href="base + '/new'" color="primary" variant="flat" size="small" :prepend-icon="mdiPlus">Create goal</VBtn>
    </div>
  </div>
  <nav class="view-switch mb-4" aria-label="Goals sections">
    <VBtn v-for="item in tabs" :key="item.href" :href="item.href" size="small" :color="tab === item && !section ? 'primary' : undefined" :variant="tab === item && !section ? 'tonal' : 'text'" :aria-current="tab === item && !section ? 'page' : undefined">{{ item.label }}</VBtn>
    <VBtn v-if="companyAdmin" :href="base + '/assignments'" size="small" variant="text">Bulk assignments</VBtn>
  </nav>
  <GoalRequestsPage v-if="!showGoals" :company-id="companyId" :for-approval="false" />
  <section v-else class="table-panel" aria-label="Goals list">
    <div class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200 p-3">
      <div class="flex flex-wrap gap-1" role="group" aria-label="Goal views">
        <VBtn v-for="item in views" :key="item" size="small" :variant="view === item ? 'tonal' : 'text'" :color="view === item ? 'primary' : undefined" :aria-pressed="view === item" @click="view = item">{{ item }}</VBtn>
      </div>
      <FieldSelect v-if="cycles.length" v-model="cycle" aria-label="Filter by goal cycle">
        <option value="">All cycles</option>
        <option v-for="item in cycles" :key="item.id" :value="item.id">{{ item.name }}{{ item.archived ? ' (archived)' : '' }}</option>
      </FieldSelect>
      <VTextField
        v-model="search"
        class="goals-search"
        type="search"
        label="Search goals by name or owner"
        :prepend-inner-icon="mdiMagnify"
        variant="outlined"
        density="compact"
        hide-details
        maxlength="120"
      />
    </div>
    <p v-if="view === 'Needs update'" class="px-4 pt-3 text-sm text-slate-600">Active goals with a measurement you can update and no progress recorded in the past seven days.</p>
    <p v-if="loading" class="p-5 text-sm text-slate-600" role="status">Loading goals…</p>
    <div v-else-if="error" class="p-5">
      <p role="alert">Could not load goals.</p>
      <VBtn class="mt-3" variant="outlined" size="small" @click="load">Try again</VBtn>
    </div>
    <VTable v-else-if="list?.items.length" class="goals-table" density="compact">
        <thead><tr><th scope="col">Goal</th><th scope="col">Owner</th><th scope="col">Progress</th><th scope="col">Due date</th><th scope="col">Status</th><th scope="col" aria-label="Actions"></th></tr></thead>
        <template v-for="goal in list.items" :key="goal.id">
          <tbody>
            <GoalListRow :goal="goal" :base="base" :expanded="children[goal.id]?.open" @toggle="toggleChildren(goal.id)" />
          </tbody>
          <tbody v-if="children[goal.id]?.open" :id="'aligned-' + goal.id" :aria-label="'Aligned goals for ' + goal.title">
            <GoalListRow v-for="child in children[goal.id]?.rows" :key="child.id" :goal="child" :base="base" child />
            <tr v-if="children[goal.id]?.loading || children[goal.id]?.error || children[goal.id]?.hasMore || !children[goal.id]?.rows.length">
              <td colspan="6" class="text-sm">
                <p v-if="children[goal.id]?.loading" role="status">Loading aligned goals…</p>
                <template v-else-if="children[goal.id]?.error">
                  <p role="alert">Could not load aligned goals.</p>
                  <VBtn variant="text" @click="loadChildren(goal.id)">Try again</VBtn>
                </template>
                <VBtn v-else-if="children[goal.id]?.hasMore" variant="text" @click="loadChildren(goal.id)">Load more aligned goals</VBtn>
                <p v-else>No aligned goals to show.</p>
              </td>
            </tr>
          </tbody>
        </template>
    </VTable>
    <p v-else class="p-6 text-sm text-slate-600" role="status">{{ search ? 'No goals match your search.' : view === 'Needs update' ? 'No goals need an update.' : view === 'Needs closeout' ? 'No goals need closeout.' : view === 'My responsibilities' ? 'No Goals to own, review, or update.' : 'No approved goals to show yet.' }}</p>
    <div v-if="!loading && !error && (page > 0 || list?.has_more)" class="flex justify-end gap-2 border-t border-slate-200 p-3">
      <VBtn variant="outlined" size="small" :disabled="page === 0" @click="page--">Previous</VBtn>
      <VBtn variant="outlined" size="small" :disabled="!list?.has_more" @click="page++">Next</VBtn>
    </div>
  </section>
</template>

<style scoped>
.goals-search { flex: 0 1 16rem; min-width: 11rem; }
.goals-table :deep(.v-table__wrapper) { position: relative; }
.goals-table :deep(th) { text-align: start; }
.goals-table :deep(tbody + tbody tr:first-child > *) { border-top: 1px solid var(--line); }
.goals-table :deep(tbody tr:hover) { background: #f7faf9; }
</style>
