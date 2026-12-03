<script setup lang="ts">
import { VTextField } from 'vuetify/components/VTextField'
import { onMounted, ref } from 'vue'
import { VBtn } from 'vuetify/components/VBtn'
import InvitationAcceptance from './InvitationAcceptance.vue'
import CompanyWorkspace from './CompanyWorkspace.vue'
import { apiClient } from './api/client'
import type { components } from './api/schema'

type Company = components['schemas']['CompanyDto']
const companies = ref<Company[]>([])
const current = ref<components['schemas']['CompanyWorkspaceDto']>()
const screen = ref<'loading' | 'sign-in' | 'companies' | 'company' | 'error'>('loading')
const acceptancePage = window.location.pathname === '/invitations'
const query = new URLSearchParams(window.location.search)
const signInFailed = query.get('sign_in') === 'failed'
const usingInvitation = query.get('invite') === '1'
const actionError = ref('')
const selectedPage = ref('')
const selectedRecord = ref('')

async function load() {
  screen.value = 'loading'
  try {
    const { data, response } = await apiClient.GET('/api/companies')
    if (response.status === 401) {
      screen.value = 'sign-in'
      return
    }
    if (!data) {
      screen.value = 'error'
      return
    }
    companies.value = data
    const route = /^\/companies\/([^/]+)(?:\/([^/]+)(?:\/([^/]+))?)?\/?$/.exec(window.location.pathname)
    const selected = route?.[1]
    if (selected) {
      const { data: company } = await apiClient.GET('/api/companies/{company_id}', {
        params: { path: { company_id: selected } },
      })
      if (company) {
        if (!route?.[2] && company.can_manage_any_branch) {
          window.location.replace('/companies/' + company.company_id + '/overview')
          return
        }
        selectedPage.value = route?.[2] ?? ''
        selectedRecord.value = route?.[3] ?? ''
        current.value = company
        screen.value = 'company'
        return
      }
      actionError.value = 'That company is unavailable.'
    } else if (window.location.pathname === '/' && data.length === 1 && data[0]) {
      window.location.replace('/companies/' + data[0].company_id)
      return
    }
    screen.value = 'companies'
  } catch {
    screen.value = 'error'
  }
}

async function logout() {
  actionError.value = ''
  try {
    const { response } = await apiClient.POST('/api/auth/logout')
    if (response.ok) {
      window.location.replace('/')
      return
    }
  } catch {
    // The current session remains visible if the network request fails.
  }
  actionError.value = 'Could not sign out. Please try again.'
}

onMounted(() => { if (!acceptancePage) void load() })
</script>

<template>
  <InvitationAcceptance v-if="acceptancePage" />
  <CompanyWorkspace v-else-if="screen === 'company' && current" :company="current" :companies="companies" :page="selectedPage" :record="selectedRecord" :error="actionError" @sign-out="logout" />
  <main v-else class="entry">
    <header>
      <div class="brand"><span class="brand-mark" aria-hidden="true"></span>Employee performance</div>
      <VBtn v-if="screen === 'companies'" variant="outlined" size="small" @click="logout">
        Sign out
      </VBtn>
    </header>
    <p v-if="actionError" class="alert" role="alert">{{ actionError }}</p>

    <p v-if="screen === 'loading'" role="status">Loading…</p>
    <section v-else-if="screen === 'sign-in'">
      <h1>{{ usingInvitation ? 'Accept invitation' : 'Sign in' }}</h1>
      <p v-if="signInFailed" class="alert" role="alert">Sign-in failed. Check your account or try your invitation again.</p>
      <form action="/api/auth/login" method="post">
        <template v-if="usingInvitation">
          <label for="invitation">Invitation token</label>
          <VTextField id="invitation" name="invitation" type="password" minlength="64" maxlength="64" autocomplete="off" required variant="outlined" density="compact" hide-details />
        </template>
        <VBtn type="submit" color="primary" variant="flat">{{ usingInvitation ? 'Continue to sign in' : 'Sign in' }}</VBtn>
      </form>
      <p class="sign-in-option">
        <a v-if="usingInvitation" href="/">Back to sign in</a>
        <a v-else href="/?invite=1">Use an invitation</a>
      </p>
    </section>
    <section v-else-if="screen === 'companies'">
      <h1>Choose a company</h1>
      <p v-if="!companies.length">You have no active company memberships.</p>
      <ul v-else class="company-list">
        <li v-for="company in companies" :key="company.company_id">
          <a :href="'/companies/' + company.company_id"><span>{{ company.display_name }}</span><span aria-hidden="true">→</span></a>
        </li>
      </ul>
    </section>
    <section v-else>
      <p role="alert">The API is unavailable.</p>
      <VBtn type="button" @click="load" variant="outlined">Retry connection</VBtn>
    </section>
  </main>
</template>

<style scoped>
.entry {
  width: min(28rem, calc(100% - 2rem));
  margin: clamp(2rem, 13vh, 8rem) auto;
  padding: clamp(1.25rem, 5vw, 2rem);
  border: 1px solid var(--line);
  border-radius: 1.25rem;
  background: var(--surface);
  box-shadow: 0 18px 55px #2330520e, 0 2px 5px #23305208;
}
.entry header { display: flex; align-items: center; justify-content: space-between; gap: .75rem; }
.entry section, .entry > p { margin-top: 1.6rem; }
.entry h1 { font-size: clamp(1.65rem, 5vw, 2.15rem); }
.entry section > p { margin-top: .85rem; }
form { display: grid; gap: .75rem; margin-top: 1.4rem; }
form label:not(.v-label) { font-weight: 600; }
.sign-in-option { font-size: .9rem; text-align: center; }
form button { margin-top: .35rem; }
section > button { margin-top: .75rem; }
.company-list { display: grid; gap: .5rem; margin: 1.15rem 0 0; padding: 0; list-style: none; }
.company-list a {
  display: flex;
  justify-content: space-between;
  gap: .75rem;
  padding: .7rem .8rem;
  border: 1px solid var(--line);
  border-radius: var(--radius);
  color: inherit;
  text-decoration: none;
  font-weight: 600;
  overflow-wrap: anywhere;
}
.company-list a:hover { border-color: var(--accent); background: var(--accent-soft); }
.company-list a span:last-child { color: var(--accent); }
</style>
