<script setup lang="ts">
import { mdiClose, mdiMenu } from '@mdi/js'
import { computed, nextTick, ref } from 'vue'
import { useDisplay } from 'vuetify'
import { VAppBar } from 'vuetify/components/VAppBar'
import { VBtn } from 'vuetify/components/VBtn'
import { VLayout } from 'vuetify/components/VLayout'
import { VMain } from 'vuetify/components/VMain'
import { VNavigationDrawer } from 'vuetify/components/VNavigationDrawer'

const { width } = useDisplay()
const mobile = computed(() => width.value < 1024)
const menuOpen = ref(false)
const menuToggle = ref<HTMLElement>()
const menuClose = ref<HTMLElement>()

async function setMenu(open: boolean) {
  if (!mobile.value || menuOpen.value === open) return
  menuOpen.value = open
  await nextTick()
  const target = open ? menuClose.value : menuToggle.value
  target?.querySelector('button')?.focus()
}
</script>

<template>
  <VLayout class="workspace-layout" @keydown.esc="setMenu(false)">
    <a class="skip-link" href="#workspace-content">Skip to content</a>

    <VNavigationDrawer
      id="company-navigation"
      :model-value="!mobile || menuOpen"
      :mobile="mobile"
      :permanent="!mobile"
      :temporary="mobile"
      :width="240"
      color="rail"
      @update:model-value="setMenu"
    >
      <div class="workspace-brand flex items-center justify-between gap-2 px-4">
        <div class="brand"><span class="brand-mark" aria-hidden="true"></span>Employee performance</div>
        <div v-if="mobile" ref="menuClose">
          <VBtn :icon="mdiClose" variant="text" size="small" aria-label="Close navigation" @click="setMenu(false)" />
        </div>
      </div>
      <div class="px-3 py-4">
        <slot name="navigation" />
      </div>
    </VNavigationDrawer>

    <VAppBar :height="56" color="surface" flat class="workspace-header">
      <div class="flex w-full min-w-0 items-center gap-3 px-4 sm:px-6">
        <div v-if="mobile" ref="menuToggle">
          <VBtn
            :prepend-icon="mdiMenu"
            variant="text"
            size="small"
            aria-controls="company-navigation"
            :aria-expanded="menuOpen"
            @click="setMenu(!menuOpen)"
          >Menu</VBtn>
        </div>
        <slot name="header" />
      </div>
    </VAppBar>

    <VMain>
      <main id="workspace-content" class="mx-auto max-w-7xl px-4 py-8 sm:px-6 lg:px-8" tabindex="-1">
        <slot />
      </main>
    </VMain>
  </VLayout>
</template>

<style scoped>
.workspace-layout { min-height: 100dvh; background: var(--canvas); }
.workspace-brand { min-height: 56px; border-bottom: 1px solid var(--line); }
.workspace-header { border-bottom: 1px solid var(--line); }
.skip-link { position: fixed; left: .5rem; top: .5rem; z-index: 1100; transform: translateY(-150%); }
.skip-link:focus { transform: none; padding: .5rem; background: var(--surface); }
</style>
