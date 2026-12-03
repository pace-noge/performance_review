<script setup lang="ts">
import { VBtn } from 'vuetify/components/VBtn'
import { VTextField } from 'vuetify/components/VTextField'
import ReviewColorInput from './ReviewColorInput.vue'
import type { RatingLevel } from './reviewTemplates'

const levels = defineModel<RatingLevel[]>({ required: true })
function add() {
  levels.value.push({ level: (levels.value.at(-1)?.level ?? 0) + 1, label: '', description: '', color: '#E2E8F0', score: null })
}
</script>

<template>
  <div class="grid gap-2">
    <div v-for="(row, index) in levels" :key="index" class="grid items-start gap-2 rounded-lg border border-[var(--line)] p-3 sm:grid-cols-2 xl:grid-cols-4">
      <VTextField v-model.number="row.level" label="Level" type="number" min="1" max="65535" density="compact" variant="outlined" hide-details />
      <VTextField v-model="row.label" label="Label" maxlength="100" density="compact" variant="outlined" hide-details />
      <VTextField v-model="row.score" label="Score out of 100" type="number" min="0" max="100" step="any" density="compact" variant="outlined" hide-details
        @update:model-value="value => { if (value === '') row.score = null }" />
      <ReviewColorInput v-model="row.color" density="compact" />
      <VTextField v-model="row.description" label="What this level means" maxlength="4000" density="compact" variant="outlined" hide-details class="sm:col-span-2 xl:col-span-3" />
      <VBtn variant="text" size="small" @click="levels.splice(index, 1)">Remove level {{ row.level }}</VBtn>
    </div>
    <VBtn class="justify-self-start" variant="outlined" size="small" :disabled="levels.length >= 20" @click="add">Add rating level</VBtn>
  </div>
</template>
