<script setup lang="ts">
import { VBtn } from 'vuetify/components/VBtn'
import { VTextField } from 'vuetify/components/VTextField'
import { computed, ref } from 'vue'
import { mdiClose, mdiPlus } from '@mdi/js'
import BaseIcon from '../components/BaseIcon.vue'

const props = defineProps<{ employees: { id: string; name: string }[]; owner: string }>()
const selected = defineModel<string[]>({ required: true })
const search = ref('')
const picker = ref<HTMLDetailsElement>()
const input = ref<InstanceType<typeof VTextField>>()
const chosen = computed(() => props.employees.filter(employee => employee.id !== props.owner && selected.value.includes(employee.id)))
const matches = computed(() => props.employees.filter(employee =>
  (employee.id === props.owner || !selected.value.includes(employee.id))
  && employee.name.toLocaleLowerCase().includes(search.value.trim().toLocaleLowerCase()),
))
function add(id: string) {
  selected.value = [...selected.value, id]
  input.value?.$el.querySelector('input')?.focus()
}
</script>

<template>
  <div class="grid gap-2">
    <span class="form-label">Progress updaters</span>
    <p class="text-sm text-slate-600">The goal owner can always update progress.</p>
    <ul v-if="chosen.length" class="m-0 flex list-none flex-wrap gap-1.5 p-0">
      <li v-for="employee in chosen" :key="employee.id">
        <VBtn type="button" variant="tonal" color="primary" :aria-label="'Remove ' + employee.name" @click="selected = selected.filter(id => id !== employee.id)">
          {{ employee.name }} <BaseIcon :path="mdiClose" :size="14" />
        </VBtn>
      </li>
    </ul>
    <details ref="picker" @toggle="picker?.open && input?.$el.querySelector('input')?.focus()" @keydown.esc.stop="picker?.removeAttribute('open'); picker?.querySelector('summary')?.focus()">
      <VBtn tag="summary" variant="outlined" :prepend-icon="mdiPlus">Add people</VBtn>
      <div class="mt-2 rounded-lg border border-slate-200 bg-white p-2">
        <VTextField ref="input" v-model="search" type="search" label="Search employees" @keydown.enter.prevent variant="outlined" density="compact" hide-details />
        <ul class="m-0 mt-1 max-h-40 list-none overflow-y-auto p-0">
          <li v-for="employee in matches" :key="employee.id">
            <div v-if="employee.id === owner" class="flex flex-wrap items-center justify-between gap-2 px-2.5 py-2 text-sm">
              <span>{{ employee.name }}</span>
              <span class="status-label">Owner · already has access</span>
            </div>
            <VBtn v-else type="button" variant="text" block class="picker-option" @click="add(employee.id)">{{ employee.name }}</VBtn>
          </li>
        </ul>
        <p v-if="!matches.length" class="p-2 text-sm text-slate-600">No matching employees.</p>
      </div>
    </details>
  </div>
</template>
