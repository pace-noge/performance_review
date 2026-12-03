<script setup lang="ts">
import { mdiInformationOutline } from '@mdi/js'
import { VBtn } from 'vuetify/components/VBtn'
import { VMenu } from 'vuetify/components/VMenu'

const fields = [
  { token: 'date', example: '2027-01-01' },
  { token: 'month', example: 'January' },
  { token: 'year', example: '2027' },
  { token: 'quarter', example: '1' },
  { token: 'half', example: '1' },
]
</script>

<template>
  <VMenu open-on-hover open-on-focus open-on-click :close-on-content-click="false" location="bottom start" max-width="340">
    <template #activator="{ props }">
      <VBtn v-bind="props" type="button" size="small" :icon="mdiInformationOutline" variant="text" aria-label="Cycle name template help" />
    </template>
    <div class="rounded-lg bg-white p-4 text-sm shadow-lg">
      <p>Use tokens in braces to insert values from each cycle. Combine tokens with any text.</p>
      <p class="mt-2"><code v-text="'Q{start_quarter} {start_year}'" /> becomes <strong>Q1 2027</strong>.</p>
      <p class="mt-2">Use <code>start_</code> for the first day or <code>end_</code> for the last day. Quarters and half-years follow the calendar year.</p>
      <ul class="m-0 mt-2 list-none p-0">
        <li v-for="field in fields" :key="field.token">
          <code>{{ '{start_' + field.token + '}' }}</code> or <code>{{ '{end_' + field.token + '}' }}</code>
          <span class="text-slate-600"> · {{ field.example }}</span>
        </li>
      </ul>
    </div>
  </VMenu>
</template>
