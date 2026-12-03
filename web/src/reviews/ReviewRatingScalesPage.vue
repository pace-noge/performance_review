<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { VBtn } from 'vuetify/components/VBtn'
import { VTextField } from 'vuetify/components/VTextField'
import { apiClient } from '../api/client'
import type { components } from '../api/schema'
import ReviewRatingLevels from './ReviewRatingLevels.vue'
import { starterLevels } from './reviewTemplates'

const props = defineProps<{ companyId: string }>()
const path = { company_id: props.companyId }
const scales = ref<components['schemas']['ScaleDto'][]>([])
const editing = ref(false)
const current = ref<components['schemas']['ScaleDto']>()
const name = ref('')
const levels = ref(starterLevels())
const error = ref('')
const busy = ref(false)

async function load() {
  error.value = ''
  try {
    const { data } = await apiClient.GET('/api/companies/{company_id}/review-rating-scales', { params: { path } })
    if (!data) throw new Error()
    scales.value = data
  } catch { error.value = 'Could not load rating scales.' }
}
function edit(scale?: components['schemas']['ScaleDto']) {
  current.value = scale
  name.value = scale?.name ?? ''
  levels.value = scale?.levels.map(level => ({ ...level })) ?? starterLevels()
  editing.value = true
  error.value = ''
}
async function save() {
  busy.value = true
  error.value = ''
  try {
    const body = { name: name.value.trim(), levels: levels.value, revision: current.value?.revision }
    const { response, error: problem } = current.value
      ? await apiClient.PUT('/api/companies/{company_id}/review-rating-scales/{scale_id}', { params: { path: { ...path, scale_id: current.value.id } }, body })
      : await apiClient.POST('/api/companies/{company_id}/review-rating-scales', { params: { path }, body })
    if (!response.ok) {
      error.value = problem?.[0]?.message ?? (response.status === 409 ? 'The scale changed or its name is already in use.' : 'Could not save the rating scale.')
      return
    }
    editing.value = false
    await load()
  } catch { error.value = 'Could not save the rating scale.' }
  finally { busy.value = false }
}
onMounted(load)
</script>

<template>
  <div class="page-top">
    <h1 class="page-heading">Review rating scales</h1>
    <VBtn color="primary" @click="edit()">Create scale</VBtn>
  </div>
  <p v-if="error" class="alert mb-4" role="alert">{{ error }}</p>
  <form v-if="editing" class="editor-panel mb-4" @submit.prevent="save">
    <h2>{{ current ? 'Edit rating scale' : 'New rating scale' }}</h2>
    <VTextField v-model="name" label="Scale name" maxlength="120" required variant="outlined" hide-details />
    <ReviewRatingLevels v-model="levels" />
    <div class="flex gap-2">
      <VBtn type="submit" color="primary" :loading="busy">Save scale</VBtn>
      <VBtn type="button" variant="text" :disabled="busy" @click="editing = false">Cancel</VBtn>
    </div>
  </form>
  <section class="editor-panel">
    <p v-if="!scales.length">No company rating scales yet.</p>
    <div v-for="scale in scales" :key="scale.id" class="flex items-center justify-between gap-3 border-b border-[var(--line)] pb-2">
      <div><p class="font-semibold">{{ scale.name }}</p><p class="text-sm text-slate-600">{{ scale.levels.length }} levels</p></div>
      <VBtn variant="text" @click="edit(scale)">Edit scale</VBtn>
    </div>
  </section>
</template>
