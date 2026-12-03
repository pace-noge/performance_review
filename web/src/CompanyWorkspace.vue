<script setup lang="ts">
import {
  mdiAccountGroupOutline, mdiChartBoxOutline, mdiChevronDown, mdiCogOutline, mdiDomain,
  mdiFileTreeOutline, mdiShieldAccountOutline, mdiViewDashboardOutline,
} from '@mdi/js'
import { computed, defineAsyncComponent, ref, watch } from 'vue'
import { VBtn } from 'vuetify/components/VBtn'
import { VList, VListItem, VListSubheader } from 'vuetify/components/VList'
import { VSelect } from 'vuetify/components/VSelect'
import BaseIcon from './components/BaseIcon.vue'
import OverviewPage from './organization/OverviewPage.vue'
import { settingsSections } from './organization/settingsSections'
import { goalSections } from './goals/goalSections'
import AdminShell from './layouts/AdminShell.vue'
import type { components } from './api/schema'

const OrganizationPage = defineAsyncComponent(() => import('./organization/OrganizationPage.vue'))
const EmployeesPage = defineAsyncComponent(() => import('./organization/EmployeesPage.vue'))
const SettingsPage = defineAsyncComponent(() => import('./organization/SettingsPage.vue'))
const UsersPage = defineAsyncComponent(() => import('./organization/UsersPage.vue'))
const BranchesPage = defineAsyncComponent(() => import('./organization/BranchesPage.vue'))
const UpdateProgressPage = defineAsyncComponent(() => import('./goals/UpdateProgressPage.vue'))
const GoalHealthSettingsPage = defineAsyncComponent(() => import('./goals/GoalHealthSettingsPage.vue'))
const GoalCyclesPage = defineAsyncComponent(() => import('./goals/GoalCyclesPage.vue'))
const GoalDetailPage = defineAsyncComponent(() => import('./goals/GoalDetailPage.vue'))
const CreateGoalPage = defineAsyncComponent(() => import('./goals/CreateGoalPage.vue'))
const LegacyKpiMigrationPage = defineAsyncComponent(() => import('./goals/LegacyKpiMigrationPage.vue'))
const GoalReportsPage = defineAsyncComponent(() => import('./goals/GoalReportsPage.vue'))
const ReviewResults = defineAsyncComponent(() => import('./reviews/ReviewResults.vue'))
const MyReviewsPage = defineAsyncComponent(() => import('./reviews/MyReviewsPage.vue'))
const PeerNominationsPage = defineAsyncComponent(() => import('./reviews/PeerNominationsPage.vue'))
const ReviewCyclesPage = defineAsyncComponent(() => import('./reviews/ReviewCyclesPage.vue'))
const ReviewTemplatesPage = defineAsyncComponent(() => import('./reviews/ReviewTemplatesPage.vue'))
const ReviewRatingScalesPage = defineAsyncComponent(() => import('./reviews/ReviewRatingScalesPage.vue'))
const KpiProgressPage = defineAsyncComponent(() => import('./kpis/KpiProgressPage.vue'))
const MyKpiReviewsPage = defineAsyncComponent(() => import('./kpis/MyKpiReviewsPage.vue'))
const KpiAdminPage = defineAsyncComponent(() => import('./kpis/KpiAdminPage.vue'))
const KpiPersonalPage = defineAsyncComponent(() => import('./kpis/KpiPersonalPage.vue'))
const GoalRequestsPage = defineAsyncComponent(() => import('./goals/GoalRequestsPage.vue'))
const BulkGoalApprovalInbox = defineAsyncComponent(() => import('./goals/BulkGoalApprovalInbox.vue'))
const BulkGoalAssignmentsPage = defineAsyncComponent(() => import('./goals/BulkGoalAssignmentsPage.vue'))
const GoalsPage = defineAsyncComponent(() => import('./goals/GoalsPage.vue'))

type Company = components['schemas']['CompanyDto']
type Workspace = components['schemas']['CompanyWorkspaceDto']

const props = defineProps<{
  company: Workspace
  companies: Company[]
  page: string
  record: string
  error: string
}>()
const emit = defineEmits<{ signOut: [] }>()

const goalsOpen = ref(props.page === 'goals')
watch(() => props.page, page => { if (page === 'goals') goalsOpen.value = true })
const activeGoalSection = computed(() => props.page === 'goals' ? goalSections.find(section => section.id === props.record) : undefined)
const goalsPath = computed(() => '/companies/' + props.company.company_id + '/goals/')

const reviewsOpen = ref(props.page === 'reviews')
const reviewsPath = computed(() => '/companies/' + props.company.company_id + '/reviews/')
const settingsOpen = ref(props.page === 'settings')
watch(() => props.page, page => { if (page === 'settings') settingsOpen.value = true })
const settingsLinks = computed(() => props.company.can_manage_any_branch
  ? settingsSections.filter(section => !section.companyOnly || props.company.can_manage_company)
  : [])
const activeSettings = computed(() => props.page === 'settings'
  ? props.record ? settingsLinks.value.find(section => section.id === props.record) : settingsLinks.value[0]
  : undefined)
const settingsPath = computed(() => '/companies/' + props.company.company_id + '/settings/')

const sections = computed(() => {
  const { can_manage_company, can_manage_any_branch, has_employee_access } = props.company
  return [
    { label: 'Workspace', items: [
      { label: 'Overview', icon: mdiViewDashboardOutline, show: can_manage_any_branch, page: 'overview' },
      { label: 'Goals', icon: mdiChartBoxOutline, show: has_employee_access || can_manage_any_branch, page: 'goals' },
      { label: 'Reviews', icon: mdiChartBoxOutline, show: can_manage_company || has_employee_access, page: 'reviews' },
      { label: 'Approvals', icon: mdiShieldAccountOutline, show: true, page: 'approvals' },
    ] },
    {
      label: 'Administration',
      items: [
        { label: 'Employees', icon: mdiAccountGroupOutline, show: can_manage_any_branch, page: 'employees' },
        { label: 'Organization', icon: mdiFileTreeOutline, show: can_manage_any_branch, page: 'organization' },
        { label: 'Branches', icon: mdiDomain, show: can_manage_company, page: 'branches' },
        { label: 'Users and access', icon: mdiShieldAccountOutline, show: can_manage_company, page: 'users' },
        { label: 'Settings', icon: mdiCogOutline, show: can_manage_any_branch, page: 'settings' },
      ],
    },
  ].map(section => ({ ...section, items: section.items.filter(item => item.show) }))
    .filter(section => section.items.length)
})

function switchCompany(companyId: string | null) {
  if (companyId && companyId !== props.company.company_id) window.location.assign('/companies/' + companyId)
}
</script>

<template>
  <AdminShell>
    <template #header>
      <div class="company-control">
        <VSelect
          v-if="companies.length > 1"
          :model-value="company.company_id"
          :items="companies"
          item-title="display_name"
          item-value="company_id"
          label="Active company"
          variant="outlined"
          density="compact"
          hide-details
          @update:model-value="switchCompany"
        />
        <span v-else>{{ company.display_name }}</span>
      </div>
      <VBtn class="ml-auto shrink-0" variant="outlined" size="small" @click="emit('signOut')">Sign out</VBtn>
    </template>

    <template #navigation>
      <nav v-if="sections.length" aria-label="Company workspace">
        <VList v-for="section in sections" :key="section.label" density="compact" bg-color="transparent" class="mb-3" nav>
          <VListSubheader>{{ section.label }}</VListSubheader>
          <template v-for="item in section.items" :key="item.label">
            <template v-if="'page' in item && item.page === 'settings'">
              <VBtn
                type="button" variant="text" block
                class="navigation-toggle"
                :prepend-icon="item.icon"
                :aria-expanded="settingsOpen"
                aria-controls="settings-navigation"
                @click="settingsOpen = !settingsOpen"
              >
                {{ item.label }}
                <BaseIcon :path="mdiChevronDown" :size="16" :class="['ml-auto', { 'rotate-180': settingsOpen }]" />
              </VBtn>
              <div v-show="settingsOpen" id="settings-navigation" class="ml-4 border-l border-[var(--line)] pl-2">
                <VListItem v-for="link in settingsLinks" :key="link.id"
                  :title="link.title" :href="settingsPath + link.id"
                  :active="activeSettings?.id === link.id" color="primary"
                  :aria-current="activeSettings?.id === link.id ? 'page' : undefined"
                />
              </div>
            </template>
            <template v-else-if="'page' in item && item.page === 'goals'">
              <VBtn
                type="button" variant="text" block
                class="navigation-toggle"
                :prepend-icon="item.icon"
                :aria-expanded="goalsOpen"
                aria-controls="goals-navigation"
                @click="goalsOpen = !goalsOpen"
              >
                {{ item.label }}
                <BaseIcon :path="mdiChevronDown" :size="16" :class="['ml-auto', { 'rotate-180': goalsOpen }]" />
              </VBtn>
              <div v-show="goalsOpen" id="goals-navigation" class="ml-4 border-l border-[var(--line)] pl-2">
                <VListItem title="All Goals" :href="goalsPath.slice(0, -1)"
                  :active="page === 'goals' && !record" color="primary"
                  :aria-current="page === 'goals' && !record ? 'page' : undefined" />
                <VListItem v-for="link in goalSections" :key="link.id"
                  :title="link.title" :href="goalsPath + link.id"
                  :active="activeGoalSection?.id === link.id" color="primary"
                  :aria-current="activeGoalSection?.id === link.id ? 'page' : undefined"
                />
                <VListItem title="Reports" :href="goalsPath + 'reports'"
                  :active="page === 'goals' && record === 'reports'" color="primary"
                  :aria-current="page === 'goals' && record === 'reports' ? 'page' : undefined" />
              </div>
            </template>
            <template v-else-if="'page' in item && item.page === 'reviews'">
              <VBtn block variant="text" class="navigation-toggle" :prepend-icon="item.icon"
                :aria-expanded="reviewsOpen" aria-controls="reviews-navigation" @click="reviewsOpen = !reviewsOpen">
                Reviews
                <BaseIcon :path="mdiChevronDown" :size="16" :class="['ml-auto', { 'rotate-180': reviewsOpen }]" />
              </VBtn>
              <div v-show="reviewsOpen" id="reviews-navigation" class="ml-4 border-l border-[var(--line)] pl-2">
                <VListItem v-if="company.can_manage_company" title="Cycles" :href="reviewsPath + 'cycles'" :active="page === 'reviews' && record === 'cycles'" color="primary"
                  :aria-current="page === 'reviews' && record === 'cycles' ? 'page' : undefined" />
                <VListItem v-if="company.can_manage_company" title="Templates" :href="reviewsPath + 'templates'" :active="page === 'reviews' && (!record || record === 'templates')" color="primary"
                  :aria-current="page === 'reviews' && (!record || record === 'templates') ? 'page' : undefined" />
                <VListItem v-if="company.can_manage_company" title="Rating Scales" :href="reviewsPath + 'rating-scales'" :active="page === 'reviews' && record === 'rating-scales'" color="primary"
                  :aria-current="page === 'reviews' && record === 'rating-scales' ? 'page' : undefined" />
                <VListItem v-if="company.has_employee_access" title="My Reviews" :href="reviewsPath + 'my-reviews'"
                  :active="page === 'reviews' && record === 'my-reviews'" color="primary"
                  :aria-current="page === 'reviews' && record === 'my-reviews' ? 'page' : undefined" />
                <VListItem v-if="company.has_employee_access" title="My Review Results" :href="reviewsPath + 'my-results'"
                  :active="page === 'reviews' && record === 'my-results'" color="primary"
                  :aria-current="page === 'reviews' && record === 'my-results' ? 'page' : undefined" />
                <VListItem v-if="company.has_employee_access" title="Peer nominations" :href="reviewsPath + 'peer-nominations'"
                  :active="page === 'reviews' && record === 'peer-nominations'" color="primary"
                  :aria-current="page === 'reviews' && record === 'peer-nominations' ? 'page' : undefined" />
              </div>
            </template>
            <VListItem
              v-else-if="'page' in item && item.page"
              :title="item.label"
              :prepend-icon="item.icon"
              :href="'/companies/' + company.company_id + '/' + item.page"
              :active="page === item.page"
              color="primary"
              :aria-current="page === item.page ? 'page' : undefined"
            />
            <VListItem v-else :title="item.label" :prepend-icon="item.icon" disabled>
              <template #append><small>Coming soon</small></template>
            </VListItem>
          </template>
        </VList>
      </nav>
    </template>

    <p v-if="error" class="alert mb-4" role="alert">{{ error }}</p>
    <OverviewPage v-if="page === 'overview' && company.can_manage_any_branch" :company-id="company.company_id" :company-admin="company.can_manage_company" />
    <CreateGoalPage v-else-if="page === 'goals' && record === 'new' && (company.has_employee_access || company.can_manage_any_branch)" :company-id="company.company_id" :company-admin="company.can_manage_company" />
    <UpdateProgressPage v-else-if="page === 'goals' && record === 'progress' && (company.has_employee_access || company.can_manage_any_branch)" :company-id="company.company_id" />
    <GoalReportsPage v-else-if="page === 'goals' && record === 'reports' && (company.has_employee_access || company.can_manage_any_branch)" :company-id="company.company_id" />
    <GoalsPage v-else-if="page === 'goals' && (!record || activeGoalSection || record === 'requests') && (company.has_employee_access || company.can_manage_any_branch)" :company-id="company.company_id" :section="activeGoalSection" :company-admin="company.can_manage_company" />
    <LegacyKpiMigrationPage v-else-if="page === 'goals' && record === 'kpi-migration' && company.can_manage_company" :company-id="company.company_id" />
    <BulkGoalAssignmentsPage v-else-if="page === 'goals' && record === 'assignments' && company.can_manage_company" :company-id="company.company_id" />
    <div v-else-if="page === 'approvals' || (page === 'goals' && record === 'approvals')" class="grid gap-5">
      <h1 class="company-title">Approvals</h1>
      <section aria-labelledby="goal-request-approval-heading" class="grid gap-3">
        <h2 id="goal-request-approval-heading">Goal requests</h2>
        <GoalRequestsPage :company-id="company.company_id" for-approval />
      </section>
      <BulkGoalApprovalInbox :company-id="company.company_id" />
    </div>
    <GoalDetailPage v-else-if="page === 'goals' && record && record !== 'kpi-migration' && record !== 'assignments' && (company.has_employee_access || company.can_manage_any_branch)" :company-id="company.company_id" :goal-id="record" />
    <KpiProgressPage v-else-if="page === 'kpi-progress'" :company-id="company.company_id" />
    <MyKpiReviewsPage v-else-if="page === 'my-kpi-reviews'" :company-id="company.company_id" />
    <KpiAdminPage v-else-if="page === 'kpis' && company.can_manage_company" :key="record" :company-id="company.company_id" :record="record" />
    <KpiPersonalPage v-else-if="page === 'my-kpis' && company.has_employee_access" :key="page" :company-id="company.company_id" :inbox="false" />
    <KpiPersonalPage v-else-if="page === 'kpi-approvals'" :key="page" :company-id="company.company_id" :inbox="true" />
    <BranchesPage v-else-if="page === 'branches' && company.can_manage_company" :company-id="company.company_id" />
    <OrganizationPage v-else-if="page === 'organization' && company.can_manage_any_branch" :company-id="company.company_id" :company-admin="company.can_manage_company" />
    <EmployeesPage v-else-if="page === 'employees' && company.can_manage_any_branch" :company-id="company.company_id" :company-admin="company.can_manage_company" :employee-id="record" />
    <UsersPage v-else-if="page === 'users' && company.can_manage_company" :company-id="company.company_id" />
    <ReviewResults v-else-if="page === 'reviews' && record === 'my-results' && company.has_employee_access" :company-id="company.company_id" />
    <MyReviewsPage v-else-if="page === 'reviews' && record === 'my-reviews' && company.has_employee_access" :company-id="company.company_id" />
    <PeerNominationsPage v-else-if="page === 'reviews' && record === 'peer-nominations' && company.has_employee_access" :company-id="company.company_id" />
    <ReviewCyclesPage v-else-if="page === 'reviews' && record === 'cycles' && company.can_manage_company" :company-id="company.company_id" />
    <ReviewRatingScalesPage v-else-if="page === 'reviews' && record === 'rating-scales' && company.can_manage_company" :company-id="company.company_id" />
    <ReviewTemplatesPage v-else-if="page === 'reviews' && (!record || record === 'templates') && company.can_manage_company" :company-id="company.company_id" />
    <GoalHealthSettingsPage v-else-if="activeSettings?.id === 'goal-health'" :company-id="company.company_id" />
    <GoalCyclesPage v-else-if="activeSettings?.id === 'goal-cycles'" :company-id="company.company_id" />
    <SettingsPage v-else-if="activeSettings" :key="company.company_id + '/' + activeSettings.id" :section="activeSettings" :company-id="company.company_id" :company-admin="company.can_manage_company" />
    <template v-else>
      <h1 class="company-title">{{ company.display_name }}</h1>
      <p v-if="page" class="mt-2 text-slate-600">This page is unavailable for your account.</p>
      <p v-else-if="!sections.length" class="mt-2 text-slate-600">You’re signed in. No workspace sections are available for this account yet.</p>
    </template>
  </AdminShell>
</template>

<style scoped>
.company-control {
  min-width: 0;
  max-width: 26rem;
  font-weight: 650;
  overflow-wrap: anywhere;
}
.company-control:has(.v-select) { width: min(16rem, 48vw); }
.navigation-toggle :deep(.v-btn__content) { width: 100%; justify-content: flex-start; }
.company-title { font-size: clamp(1.9rem, 4vw, 2.65rem); overflow-wrap: anywhere; }
</style>
