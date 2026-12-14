import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// Port 1421, beside the usual Tauri 1420.
export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: {
    port: 1421,
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**', '**/helper/**'] },
  },
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  build: { target: 'es2022', outDir: 'dist', emptyOutDir: true },
})
