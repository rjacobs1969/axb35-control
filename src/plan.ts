import { ref, watch } from 'vue'
import { api, type Settings } from './api'

/** The helper's steps for settings as they are edited, or why the helper would refuse them. */
export function usePlan(settings: () => Settings) {
  const steps = ref<string[]>([])
  const error = ref<string | null>(null)
  let latest = 0
  watch(
    settings,
    async (value) => {
      const call = ++latest
      try {
        const result = await api.plan(value)
        if (call === latest) {
          steps.value = result
          error.value = null
        }
      } catch (e) {
        if (call === latest) {
          steps.value = []
          error.value = String(e)
        }
      }
    },
    { immediate: true, deep: true },
  )
  return { steps, error }
}
