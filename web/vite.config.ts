import tailwindcss from '@tailwindcss/vite'
import vue from '@vitejs/plugin-vue'
import { defineConfig, loadEnv } from 'vite'

export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, process.cwd(), 'DEV_')
  const target = env.DEV_API_TARGET || 'http://127.0.0.1:3000'
  return {
    plugins: [
      vue(),
      tailwindcss(),
      {
        name: 'local-canonical-origin',
        configureServer(server) {
          server.middlewares.use((request, response, next) => {
            const host = request.headers.host
            const path = request.url
            if (request.method !== 'GET' || !host || !/^localhost(?::[0-9]+)?$/i.test(host) || !path?.startsWith('/')) {
              next()
              return
            }
            response.writeHead(302, { Location: `http://${host.replace(/^localhost/i, '127.0.0.1')}${path}` })
            response.end()
          })
        },
      },
    ],
    server: {
      host: '127.0.0.1',
      proxy: {
        '/api': target,
        '/auth': target,
      },
    },
  }
})
