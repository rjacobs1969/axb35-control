<script setup lang="ts">
import { computed } from 'vue'
import type { FanSetting, Status } from '../api'
import { usePlan } from '../plan'
import FanGroup from './FanGroup.vue'
import PlanView from './PlanView.vue'

const props = defineProps<{ status: Status | null; busy: boolean }>()
const emit = defineEmits<{ apply: [] }>()
const cpu = defineModel<FanSetting>('cpu', { required: true })
const system = defineModel<FanSetting>('system', { required: true })

const fans = computed(() => props.status?.ec?.fans ?? [])
const temp = computed(() => props.status?.ec?.temp_c)

const { steps, error } = usePlan(() => ({ limits: null, power_mode: null, cpu_fans: cpu.value, system_fan: system.value }))
</script>

<template>
  <section class="card">
    <header class="card-head">
      <h2>Fans</h2>
      <span class="muted">
        Board temperature {{ temp ?? '–' }} °C. A curve is run by the driver and lasts until the driver is unloaded.
      </span>
    </header>

    <p v-if="!status?.ec" class="msg warn">The board's EC driver (ec_su_axb35) is not loaded: the fans cannot be read or set.</p>

    <div class="fan-groups">
      <FanGroup v-model="cpu" title="CPU fans" :fans="fans.filter((f) => f.id <= 2)" :temp="temp" :cpu="true" />
      <FanGroup v-model="system" title="System fan" :fans="fans.filter((f) => f.id === 3)" :temp="temp" :cpu="false" />
    </div>

    <PlanView :steps="steps" :error="error" />
    <div class="actions">
      <button type="button" class="primary" :disabled="busy || !!error || !status?.ec" @click="emit('apply')">Apply fans</button>
    </div>
  </section>
</template>
