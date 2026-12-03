<script setup lang="ts">
import { VTextField } from 'vuetify/components/VTextField'
import { VCheckbox } from 'vuetify/components/VCheckbox'
import { VBtn } from 'vuetify/components/VBtn'
import FieldSelect from '../components/FieldSelect.vue'
import { onMounted, ref } from 'vue'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'

type Member = components['schemas']['MemberDto']
const props = defineProps<{ companyId: string }>()
const path = { company_id: props.companyId }
const members = ref<Member[]>()
const employees = ref<components['schemas']['EmployeeDto'][]>([])
const branches = ref<components['schemas']['BranchDto'][]>([])
const edit = ref<Member>()
const inviteOpen = ref(false)
const email = ref('')
const inviteAdmin = ref(false)
const invitations = ref<components['schemas']['CompanyInviteDto'][]>([])
const inviteNotice = ref('')
const error = ref('')
const busy = ref(false)

async function load() {
  try {
    const [users, workers, offices, invites] = await Promise.all([
      apiClient.GET('/api/companies/{company_id}/members', { params: { path } }),
      apiClient.GET('/api/companies/{company_id}/employees', { params: { path } }),
      apiClient.GET('/api/companies/{company_id}/branches', { params: { path } }),
      apiClient.GET('/api/companies/{company_id}/invitations', { params: { path } }),
    ])
    if (!users.data || !workers.data || !offices.data || !invites.data) throw new Error()
    members.value = users.data
    employees.value = workers.data.employees
    branches.value = offices.data
    invitations.value = invites.data
  } catch { error.value = 'Could not load users and access.' }
}

async function invite() {
  if (busy.value) return
  error.value = ''
  inviteNotice.value = ''
  busy.value = true
  try {
    const { data, response } = await apiClient.POST('/api/companies/{company_id}/invitations', {
      params: { path }, body: { email: email.value.trim(), company_admin: inviteAdmin.value },
    })
    if (!data) {
      error.value = response.status === 503 ? 'Invitation email is unavailable. Ask your operator to configure onboarding.' :
        response.status === 409 ? 'An invitation is already pending for this email. Resend or revoke it below.' :
        'Could not create the invitation. Check the email address.'
      return
    }
    inviteNotice.value = data.sent ? 'Invitation email sent.' : 'Invitation saved. Delivery failed. You can resend it below.'
    inviteOpen.value = false
    email.value = ''
    inviteAdmin.value = false
    await load()
  } catch { error.value = 'Could not create the invitation. Check the email address.' }
  finally { busy.value = false }
}

async function changeInvitation(id: string, action: 'resend' | 'revoke') {
  if (busy.value) return
  busy.value = true
  error.value = inviteNotice.value = ''
  try {
    const params = { path: { ...path, invitation_id: id } }
    if (action === 'resend') {
      const { data } = await apiClient.POST('/api/companies/{company_id}/invitations/{invitation_id}/resend', { params })
      if (!data) throw new Error()
      inviteNotice.value = data.sent ? 'Invitation email sent.' : 'Delivery failed. You can retry.'
    } else {
      const { response } = await apiClient.DELETE('/api/companies/{company_id}/invitations/{invitation_id}', { params })
      if (!response.ok) throw new Error()
      inviteNotice.value = 'Invitation revoked.'
    }
    await load()
  } catch { error.value = 'Could not update this invitation. Refresh and try again.' }
  finally { busy.value = false }
}

async function save() {
  if (!edit.value || busy.value) return
  busy.value = true
  error.value = ''
  try {
    const { response } = await apiClient.PUT('/api/companies/{company_id}/members', { params: { path }, body: edit.value })
    if (!response.ok) {
      error.value = response.status === 422 ? 'The company must keep an active admin, and an employee can only be linked to one user.' : 'Could not update access.'
      return
    }
    edit.value = undefined
    await load()
  } catch { error.value = 'Could not update access.' }
  finally { busy.value = false }
}
onMounted(load)
</script>

<template>
  <div class="flex flex-wrap items-start justify-between gap-3">
    <h1 class="page-heading">Users and access</h1>
    <VBtn type="button" :disabled="!members || inviteOpen || !!edit" @click="inviteOpen = true" color="primary" variant="flat">Invite user</VBtn>
  </div>
  <p v-if="error" class="alert mb-4" role="alert">{{ error }}</p>
  <p v-if="inviteNotice" class="mb-4" role="status">{{ inviteNotice }}</p>
  <form v-if="inviteOpen" class="editor-panel mb-4" @submit.prevent="invite">
    <h2>Invite user</h2>
    <label>Verified sign-in email <VTextField v-model="email" type="email" required maxlength="254" variant="outlined" density="compact" hide-details /></label>
    <VCheckbox v-model="inviteAdmin" label="Invite as company admin" density="compact" hide-details color="primary" />
    <div class="flex gap-2"><VBtn :disabled="busy" type="submit" color="primary" variant="flat">Send invitation</VBtn>
      <VBtn type="button" :disabled="busy" @click="inviteOpen = false" variant="outlined">Cancel</VBtn></div>
  </form>
  <form v-if="edit" class="editor-panel mb-4" @submit.prevent="save">
    <h2>Edit access</h2>
    <p>{{ edit.email ?? 'User ' + edit.id }}</p>
    <label>Employee record <FieldSelect aria-label="Employee record" v-model="edit.employee_id">
      <option :value="null">No linked employee</option>
      <option v-for="employee in employees" :key="employee.id" :value="employee.id">{{ employee.name }} · {{ employee.company_employee_id }}</option>
    </FieldSelect></label>
    <VCheckbox v-model="edit.active" label="Active membership" density="compact" hide-details color="primary" />
    <VCheckbox v-model="edit.company_admin" label="Company admin" density="compact" hide-details color="primary" />
    <VCheckbox v-model="edit.employee_access" label="Employee access" density="compact" hide-details color="primary" />
    <fieldset class="m-0 rounded-lg border border-solid border-slate-200 p-3">
      <legend>Branch administration</legend>
      <VCheckbox v-for="branch in branches" :key="branch.id" v-model="edit.branch_ids" :value="branch.id" :label="branch.name" density="compact" hide-details color="primary" />
      <p v-if="!branches.length">No branches yet.</p>
    </fieldset>
    <div class="flex gap-2"><VBtn :disabled="busy" type="submit" color="primary" variant="flat">Save access</VBtn>
      <VBtn type="button" :disabled="busy" @click="edit = undefined" variant="outlined">Cancel</VBtn></div>
  </form>
  <p v-if="!members && !error" role="status">Loading users…</p>
  <div v-if="members" class="table-panel">
    <table class="data-table">
      <thead><tr><th scope="col">Account</th><th scope="col">Employee</th><th scope="col">Roles</th><th scope="col">Status</th><th scope="col"><span class="sr-only">Actions</span></th></tr></thead>
      <tbody>
        <tr v-for="member in members" :key="member.id">
          <th scope="row">{{ member.email ?? 'User ' + member.id }}</th>
          <td>{{ employees.find(item => item.id === member.employee_id)?.name ?? '—' }}</td>
          <td>{{ [member.company_admin ? 'Company admin' : '', member.employee_access ? 'Employee' : '', member.branch_ids.length ? 'Branch admin' : ''].filter(Boolean).join(', ') || 'No roles' }}</td>
          <td>{{ member.active ? 'Active' : 'Inactive' }}</td>
          <td><VBtn type="button" :disabled="inviteOpen || !!edit" @click="edit = { ...member, branch_ids: [...member.branch_ids] }" variant="outlined">Edit access</VBtn></td>
        </tr>
      </tbody>
    </table>
  </div>
  <section v-if="members" class="mt-6">
    <h2 class="mb-3 text-xl">Invitations</h2>
    <div class="table-panel">
      <table class="data-table">
        <thead><tr><th scope="col">Email</th><th scope="col">Role</th><th scope="col">Status</th><th scope="col">Expires</th><th scope="col"><span class="sr-only">Actions</span></th></tr></thead>
        <tbody>
          <tr v-for="invitation in invitations" :key="invitation.id">
            <th scope="row">{{ invitation.email }}</th><td>{{ invitation.role === 'company_admin' ? 'Company admin' : 'Employee' }}</td>
            <td class="capitalize">{{ invitation.status }}</td><td>{{ new Date(invitation.expires_at).toLocaleString() }}</td>
            <td>
              <div v-if="!['accepted', 'revoked'].includes(invitation.status)" class="flex flex-wrap gap-2">
                <VBtn type="button" :disabled="busy || invitation.status === 'sending'" @click="changeInvitation(invitation.id, 'resend')" variant="outlined">Resend</VBtn>
                <VBtn type="button" :disabled="busy" @click="changeInvitation(invitation.id, 'revoke')" variant="outlined">Revoke</VBtn>
              </div>
            </td>
          </tr>
          <tr v-if="!invitations.length"><td colspan="5">No email invitations yet.</td></tr>
        </tbody>
      </table>
    </div>
  </section>
</template>
