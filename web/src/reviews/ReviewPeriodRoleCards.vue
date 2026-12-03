<script setup lang="ts">
import { computed } from 'vue'
import { VBtn } from 'vuetify/components/VBtn'
import { VCheckbox } from 'vuetify/components/VCheckbox'
import { VSelect } from 'vuetify/components/VSelect'
import { VTextField } from 'vuetify/components/VTextField'
import type { components } from '../api/schema'
import ReviewColorInput from './ReviewColorInput.vue'
import { newTemplate, roles, type Role } from './reviewTemplates'

const props = defineProps<{ options: components['schemas']['CycleOptionsDto'] }>()
const config = defineModel<components['schemas']['PeriodConfigDto']>({ required: true })
const settings = computed(() => config.value.role_settings ?? [])
const goalModes = [{ title: 'Off', value: 'off' }, { title: 'Show as context', value: 'context' }, { title: 'Include in score', value: 'score' }] as const
const total = computed(() => settings.value.reduce((sum, row) => sum + Number(row.role_weight ?? 0), 0))
const templateChoices = computed(() => props.options.templates.map(item => ({
  title: item.name + ' · v' + item.version, value: item.id + ':' + item.version,
})))
const goalChoices = computed(() => props.options.goal_cycles ?? [])

function roleSettings(role: Role) { return settings.value.find(row => row.role === role) }
function templateKey(role: Role) {
  const row = config.value.roles.find(choice => choice.role === role)
  return row ? row.template_id + ':' + row.version : ''
}
function toggleRole(role: Role, enabled: boolean | null) {
  config.value.role_settings = enabled
    ? [...settings.value, { role, opens_on: '', due_on: '', goal_mode: 'off', goal_cycle_id: null, goal_weight: null, role_weight: null }]
    : settings.value.filter(row => row.role !== role)
  if (!enabled && role === 'peer') config.value.peer_nomination = null
  if (!enabled) config.value.roles = config.value.roles.filter(row => row.role !== role)
}
function chooseTemplate(role: Role, value: string) {
  const selected = props.options.templates.find(item => item.id + ':' + item.version === value)
  if (!selected) return
  config.value.roles = [...config.value.roles.filter(row => row.role !== role), {
    role, template_id: selected.id, version: selected.version,
  }]
}
function toggleCombined(enabled: boolean | null) {
  config.value.final_legend = enabled ? newTemplate().legend : null
  if (!enabled) {
    for (const row of settings.value) {
      row.role_weight = row.goal_weight = null
      if (row.goal_mode === 'score') row.goal_mode = 'context'
    }
  }
}
</script>

<template>
  <section class="grid gap-3" aria-label="Reviewer role settings">
    <h3 class="m-0">Reviewer roles</h3>
    <VCheckbox :model-value="config.final_legend != null" label="Enable combined period scoring" hide-details
      @update:model-value="toggleCombined" />
    <div v-for="role in roles" :key="role.value" class="rounded-lg border border-[var(--line)] px-3 pb-2">
      <VCheckbox :label="'Enable ' + role.title" :model-value="!!roleSettings(role.value)" hide-details
        @update:model-value="value => toggleRole(role.value, value)" />
      <template v-for="row in settings.filter(setting => setting.role === role.value)" :key="row.role">
        <div class="grid gap-3 pb-2 sm:grid-cols-2">
          <VSelect :model-value="templateKey(row.role)" :items="templateChoices"
            :label="role.title + ' template'" variant="outlined" hide-details @update:model-value="value => chooseTemplate(row.role, value)" />
          <VSelect v-model="row.goal_mode" label="Goals" :items="goalModes.filter(mode => mode.value !== 'score' || config.final_legend)"
            variant="outlined" hide-details @update:model-value="mode => {
              if (mode !== 'score') row.goal_weight = null
              if (mode === 'off') row.goal_cycle_id = null
            }" />
          <VSelect v-if="row.goal_mode !== 'off'" v-model="row.goal_cycle_id" :label="role.title + ' goal cycle'"
            :items="goalChoices" item-title="name" item-value="id" variant="outlined" hide-details class="sm:col-span-2" />
          <VTextField v-model="row.opens_on" :label="role.title + ' opens on'" required type="date" variant="outlined" hide-details />
          <VTextField v-model="row.due_on" :label="role.title + ' due on'" required type="date" :min="row.opens_on || undefined" variant="outlined" hide-details />
          <VTextField v-if="config.final_legend" v-model="row.role_weight" label="Overall role weight %" type="number" min="0" max="100" step="any"
            hint="Leave blank for feedback only." persistent-hint variant="outlined" @update:model-value="value => { if (value === '') row.role_weight = null }" />
          <VTextField v-if="row.goal_mode === 'score'" v-model="row.goal_weight" label="Goal weight within this role %" type="number"
            min="0" max="100" step="any" hint="The questionnaire uses the remaining weight." persistent-hint variant="outlined" />
        </div>
        <template v-if="row.role === 'peer'">
          <VCheckbox :model-value="!!config.peer_nomination" label="Let employees nominate peers" hide-details
            @update:model-value="enabled => { config.peer_nomination = enabled ? { opens_on: '', closes_on: '', approve_by: '', min_peers: 1, max_peers: 3 } : null }" />
          <div v-if="config.peer_nomination" class="grid gap-3 pb-2 sm:grid-cols-2">
            <VTextField v-model="config.peer_nomination.opens_on" label="Nominations open on" required type="date" variant="outlined" hide-details />
            <VTextField v-model="config.peer_nomination.closes_on" label="Nominations close on" required type="date" :min="config.peer_nomination.opens_on || undefined" variant="outlined" hide-details />
            <VTextField v-model="config.peer_nomination.approve_by" label="Approve nominations by" required type="date"
              :min="config.peer_nomination.closes_on || undefined" :max="row.opens_on || undefined" variant="outlined" hide-details />
            <VTextField :model-value="config.peer_nomination.min_peers" label="Minimum peers" required type="number" min="1" max="20" variant="outlined" hide-details
              @update:model-value="value => { if (config.peer_nomination) config.peer_nomination.min_peers = Number(value) }" />
            <VTextField :model-value="config.peer_nomination.max_peers" label="Maximum peers" required type="number" :min="config.peer_nomination.min_peers" max="20" variant="outlined" hide-details
              @update:model-value="value => { if (config.peer_nomination) config.peer_nomination.max_peers = Number(value) }" />
          </div>
        </template>
      </template>
    </div>
    <section v-if="config.final_legend" class="grid gap-2">
      <h3 class="m-0">Final score legend</h3>
      <p class="text-sm">Overall role weights · {{ Number(total.toFixed(4)) }} / 100%</p>
      <div v-for="(band, index) in config.final_legend" :key="index" class="grid gap-2 sm:grid-cols-2 lg:grid-cols-5">
        <VTextField v-model="band.minimum" label="Minimum score" type="number" min="0" max="100" step="0.01" variant="outlined" hide-details />
        <VTextField v-model="band.label" label="Displayed level" maxlength="100" variant="outlined" hide-details />
        <ReviewColorInput v-model="band.color" />
        <VTextField v-model="band.description" label="Description" maxlength="4000" variant="outlined" hide-details />
        <VBtn variant="text" @click="config.final_legend.splice(index, 1)">Remove level</VBtn>
      </div>
      <VBtn class="justify-self-start" variant="outlined" @click="config.final_legend.push({ minimum: '', label: '', description: '', color: '#E2E8F0' })">Add score band</VBtn>
    </section>
  </section>
</template>
