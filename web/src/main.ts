import { createApp } from 'vue'
import 'vuetify/styles/core'
import { createVuetify } from 'vuetify'
import { aliases, mdi } from 'vuetify/iconsets/mdi-svg'
import App from './App.vue'
import './theme.css'
import './admin.css'

const vuetify = createVuetify({
  defaults: { VBtn: { size: 'small' } },
  icons: { defaultSet: 'mdi', aliases, sets: { mdi } },
  theme: {
    defaultTheme: 'workspace',
    themes: {
      workspace: {
        dark: false,
        colors: {
          primary: '#146458',
          'on-primary': '#ffffff',
          surface: '#ffffff',
          rail: '#f0f3f5',
          'on-surface': '#19272d',
          background: '#f8fafb',
          success: '#146458',
        },
      },
    },
  },
})

createApp(App).use(vuetify).mount('#app')
