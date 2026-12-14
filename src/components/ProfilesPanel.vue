<script setup lang="ts">
import { computed, ref } from 'vue'
import { api, clone, describe, type Profile, type Settings, type Status } from '../api'

const props = defineProps<{ status: Status | null; busy: boolean; draft: Settings }>()
const emit = defineEmits<{ apply: [profile: Profile]; load: [profile: Profile] }>()
const profiles = defineModel<Profile[]>({ required: true })

const name = ref('')
const error = ref<string | null>(null)
const armed = ref<number | null>(null)
let disarm: ReturnType<typeof setTimeout> | undefined

const existing = computed(() => profiles.value.findIndex((p) => p.name.trim().toLowerCase() === name.value.trim().toLowerCase()))
const active = (p: Profile) => props.status?.last_applied?.name === p.name && !props.status.limits_reset

async function save(list: Profile[]) {
  try {
    await api.saveProfiles(list)
    profiles.value = list
    error.value = null
    return true
  } catch (e) {
    error.value = String(e)
    return false
  }
}

async function saveDraft() {
  const list = clone(profiles.value)
  const profile: Profile = { name: name.value.trim(), settings: clone(props.draft) }
  if (existing.value >= 0) list[existing.value] = profile
  else list.push(profile)
  if (await save(list)) name.value = ''
}

async function remove(index: number) {
  if (armed.value !== index) {
    armed.value = index
    clearTimeout(disarm)
    disarm = setTimeout(() => (armed.value = null), 3000)
    return
  }
  armed.value = null
  await save(profiles.value.filter((_, i) => i !== index))
}
</script>

<template>
  <section class="card">
    <header class="card-head">
      <h2>Profiles</h2>
      <span class="muted">Also in the tray menu.</span>
    </header>

    <ul class="profiles">
      <li v-for="(profile, index) in profiles" :key="profile.name" :class="{ active: active(profile) }">
        <div class="profile-text">
          <b>{{ profile.name }}</b>
          <span class="muted small">{{ describe(profile.settings) }}</span>
        </div>
        <div class="profile-buttons">
          <button type="button" class="primary small" :disabled="busy" @click="emit('apply', profile)">Apply</button>
          <button type="button" class="ghost small" title="Put this profile's settings in the cards below" @click="emit('load', profile)">
            Edit
          </button>
          <button type="button" class="ghost small danger" :title="armed === index ? 'Click again to delete' : 'Delete'" @click="remove(index)">
            {{ armed === index ? 'Delete?' : '✕' }}
          </button>
        </div>
      </li>
    </ul>

    <form class="save-row" @submit.prevent="saveDraft">
      <input v-model="name" type="text" maxlength="40" placeholder="Name" aria-label="Profile name" />
      <button type="submit" :disabled="!name.trim()">{{ existing >= 0 ? 'Replace with the cards below' : 'Save the cards below as a profile' }}</button>
    </form>
    <p v-if="error" class="msg error">{{ error }}</p>
  </section>
</template>
