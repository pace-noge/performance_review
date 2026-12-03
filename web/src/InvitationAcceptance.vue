<script setup lang="ts">
import { VBtn } from 'vuetify/components/VBtn'
import { onMounted, ref } from 'vue'
import { apiClient } from './api/client'
import type { components } from './api/schema'

type Invitation = components['schemas']['MatchingInviteDto']
const invitations = ref<Invitation[]>()
const needsSignIn = ref(false)
const busy = ref('')
const error = ref('')
const accepted = ref<{ companyId: string; companyName: string }>()

async function load() {
  try {
    const { data, response } = await apiClient.GET('/api/invitations')
    if (response.status === 401) { needsSignIn.value = true; return }
    if (!data) throw new Error()
    invitations.value = data
  } catch {
    error.value = 'Could not load invitations. Try signing in again.'
  }
}
async function accept(invitation: Invitation) {
  if (busy.value) return
  busy.value = invitation.id
  error.value = ''
  try {
    const { data, response } = await apiClient.POST('/api/invitations/{invitation_id}/accept', {
      params: { path: { invitation_id: invitation.id } },
    })
    if (!data) {
      error.value = response.status === 404 ? 'This invitation is no longer available.' : 'Could not accept the invitation.'
      return
    }
    accepted.value = { companyId: data.company_id, companyName: invitation.company_name }
    await load()
  } catch {
    error.value = 'Could not accept the invitation.'
  } finally {
    busy.value = ''
  }
}
onMounted(load)
</script>

<template>
  <main class="acceptance">
    <div class="brand mb-6"><span class="brand-mark" aria-hidden="true"></span>Employee performance</div>
    <h1 class="mb-4 text-2xl">Company invitations</h1>
    <p v-if="error" role="alert" class="alert mb-4">{{ error }}</p>
    <form v-if="needsSignIn" action="/api/auth/login" method="post">
      <p class="mb-3">Sign in with the email address that received the invitation.</p>
      <VBtn type="submit" color="primary" variant="flat">Sign in</VBtn>
    </form>
    <template v-else-if="invitations">
      <p v-if="accepted" class="mb-4" role="status">You joined {{ accepted.companyName }}.
        <a :href="'/companies/' + accepted.companyId">Open company</a>
      </p>
      <p v-if="!invitations.length && !accepted" class="mb-4">You have no pending invitations.</p>
      <ul v-if="invitations.length" class="m-0 grid list-none gap-3 p-0">
        <li v-for="invitation in invitations" :key="invitation.id" class="invitation">
          <div>
            <p class="font-semibold">{{ invitation.company_name }}</p>
            <p class="text-sm text-slate-600">{{ invitation.role === 'company_admin' ? 'Company admin' : 'Employee' }}</p>
          </div>
          <VBtn type="button" :disabled="!!busy" @click="accept(invitation)" color="primary" variant="flat">
            {{ busy === invitation.id ? 'Accepting…' : 'Accept invitation' }}
          </VBtn>
        </li>
      </ul>
    </template>
    <p v-else-if="!error" role="status">Loading invitations…</p>
    <p class="mt-5"><a href="/">Back to workspace</a></p>
  </main>
</template>

<style scoped>
.acceptance { width: min(36rem, calc(100% - 2rem)); margin: 8vh auto; padding: clamp(1rem, 4vw, 2rem); border: 1px solid var(--line); border-radius: 1rem; background: var(--surface); }
.invitation { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: .75rem; padding: .8rem; border: 1px solid var(--line); border-radius: var(--radius); }
</style>
