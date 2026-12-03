<script setup lang="ts">
import { computed } from 'vue'
import { VSelect } from 'vuetify/components/VSelect'
import type { components } from '../api/schema'

const props = defineProps<{ categories: components['schemas']['GoalCategoryDto'][] }>()
const selection = defineModel<components['schemas']['GoalClassificationDto'] | null>({ required: true })
const roots = computed(() => props.categories.filter(item => !item.parent_id))
const children = computed(() => props.categories.filter(item => item.parent_id && item.parent_id === selection.value?.category_id))

function selectCategory(id: string | null) {
  selection.value = id ? { category_id: id, subcategory_id: null } : null
}

function selectSubcategory(id: string | null) {
  if (selection.value) selection.value = { ...selection.value, subcategory_id: id || null }
}
</script>

<template>
  <VSelect label="Goal category" :model-value="selection?.category_id ?? ''"
    :items="[{ id: '', name: 'No category' }, ...roots]" item-title="name" item-value="id"
    variant="outlined" hide-details="auto" @update:model-value="selectCategory" />
  <VSelect v-if="children.length" label="Goal subcategory" :model-value="selection?.subcategory_id ?? ''"
    :items="[{ id: '', name: 'No subcategory' }, ...children]" item-title="name" item-value="id"
    variant="outlined" hide-details="auto" @update:model-value="selectSubcategory" />
</template>
