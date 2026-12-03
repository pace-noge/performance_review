<script setup lang="ts">
import { mdiChevronDown, mdiChevronRight } from '@mdi/js'
import { VBtn } from 'vuetify/components/VBtn'
import { VChip } from 'vuetify/components/VChip'
import { VListItem } from 'vuetify/components/VList'
import { VProgressLinear } from 'vuetify/components/VProgressLinear'
import { healthColors, healthLabel } from './goalHealth'
import RowActions from '../components/RowActions.vue'
import type { components } from '../api/schema'

defineProps<{
  goal: components['schemas']['GoalListItemDto']
  base: string
  child?: boolean
  expanded?: boolean
}>()
defineEmits<{ toggle: [] }>()

function displayDate(value: string) {
  return new Intl.DateTimeFormat(undefined, {
    year: 'numeric', month: 'short', day: 'numeric', timeZone: 'UTC',
  }).format(new Date(value + 'T00:00:00Z'))
}
</script>

<template>
  <tr :class="{ 'aligned-child': child }">
    <th scope="row">
      <div class="flex items-center gap-2">
        <VBtn v-if="!child && goal.has_children"
          :icon="expanded ? mdiChevronDown : mdiChevronRight" variant="text" size="x-small"
          :aria-label="(expanded ? 'Hide' : 'Show') + ' aligned goals for ' + goal.title"
          :aria-expanded="!!expanded"
          :aria-controls="expanded ? 'aligned-' + goal.id : undefined"
          @click="$emit('toggle')"
        />
        <span v-else class="inline-block w-7 shrink-0" aria-hidden="true"></span>
        <div :class="{ 'pl-4': child }">
          <a :href="base + '/' + goal.id">{{ goal.title }}</a>
          <span class="block text-xs font-normal text-slate-600 capitalize">{{ goal.goal_type }}</span>
        </div>
      </div>
    </th>
    <td>{{ goal.owner }}</td>
    <td>
      <div v-if="goal.progress != null" class="flex items-center gap-2">
        <VProgressLinear class="goals-progress" :model-value="Number(goal.progress)" color="primary" rounded :height="5" :aria-label="goal.title + ' progress'" />
        <span class="tabular-nums">{{ Number(Number(goal.progress).toFixed(1)) }}%</span>
      </div>
      <span v-else class="text-slate-600">—</span>
    </td>
    <td class="whitespace-nowrap">{{ displayDate(goal.ends_on) }}</td>
    <td>
      <div v-if="goal.health" class="whitespace-nowrap">
        <VChip size="small" variant="tonal" :color="healthColors[goal.health.owner_status ?? goal.health.system_status!]">
          {{ healthLabel(goal.health) }}
        </VChip>
        <span v-if="goal.health.owner_status" class="block text-xs text-slate-600">Manual check-in</span>
      </div>
      <VChip v-else size="small" variant="tonal">{{ goal.status }}</VChip>
    </td>
    <td>
      <RowActions :label="'Actions for ' + goal.title">
        <VListItem v-if="goal.can_update" :href="base + '/progress?goal=' + goal.id" title="Update progress" />
        <VListItem v-if="goal.can_edit" :href="base + '/' + goal.id + '?edit'" title="Edit goal" />
        <VListItem :href="base + '/' + goal.id" title="View goal details" />
      </RowActions>
    </td>
  </tr>
</template>

<style scoped>
.aligned-child { background: var(--canvas); }
.goals-progress { width: 4rem; }
</style>
