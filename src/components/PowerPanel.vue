<script setup lang="ts">
import { computed } from 'vue'
import { FAST_RANGE, POWER_MODES, POWER_STEPS, SUSTAINED_RANGE, clone, type PowerMode, type Status, type WattLimits } from '../api'
import { usePlan } from '../plan'
import PlanView from './PlanView.vue'
import Segmented from './Segmented.vue'

const props = defineProps<{ status: Status | null; busy: boolean }>()
const emit = defineEmits<{ apply: [] }>()
const limits = defineModel<WattLimits>('limits', { required: true })
const mode = defineModel<PowerMode | null>('mode', { required: true })

const modeOptions = [
  { value: null, label: 'Unchanged' },
  ...POWER_MODES.map((m) => ({ value: m, label: m[0]!.toUpperCase() + m.slice(1) })),
]

const { steps, error } = usePlan(() => ({ limits: limits.value, power_mode: mode.value, cpu_fans: null, system_fan: null }))

const number = (e: Event) => Number((e.target as HTMLInputElement).value)

function setSustained(watts: number) {
  limits.value = { ...limits.value, stapm: watts, slow: watts, fast: Math.max(limits.value.fast, watts) }
}
function setFast(watts: number) {
  limits.value = { ...limits.value, fast: watts }
}
function setApu(watts: number) {
  limits.value = { ...limits.value, apu: watts }
}

const stepOn = (step: WattLimits) =>
  step.stapm === limits.value.stapm && step.fast === limits.value.fast && step.apu === limits.value.apu && step.slow === limits.value.slow

// Measured on a Bosgame M5: at 85 W on the board's own fan control the chip reached 91-98 °C.
const boardFans = computed(() => props.status?.ec?.fans.some((f) => f.id <= 2 && f.mode === 'auto') ?? false)
const hot = computed(() => limits.value.stapm > 85 && boardFans.value)
</script>

<template>
  <section class="card">
    <header class="card-head">
      <h2>Power</h2>
      <span class="muted">One limit for CPU and GPU together; the chip forgets it on a reboot, and may on sleep.</span>
    </header>

    <div class="row">
      <span class="field-label">Steps</span>
      <div class="chips">
        <button
          v-for="step in POWER_STEPS"
          :key="step.label"
          type="button"
          class="chip"
          :class="{ on: stepOn(step.limits) }"
          @click="limits = clone(step.limits)"
        >
          {{ step.label }}
        </button>
      </div>
    </div>

    <label class="slider">
      <span class="field-label">Sustained <small>STAPM and slow</small></span>
      <input type="range" :min="SUSTAINED_RANGE[0]" :max="SUSTAINED_RANGE[1]" :value="limits.stapm" @input="setSustained(number($event))" />
      <output class="mono">{{ limits.stapm }} W</output>
    </label>
    <label class="slider">
      <span class="field-label">Fast <small>bursts of a few seconds</small></span>
      <input type="range" :min="FAST_RANGE[0]" :max="FAST_RANGE[1]" :value="limits.fast" @input="setFast(number($event))" />
      <output class="mono">{{ limits.fast }} W</output>
    </label>
    <label class="slider">
      <span class="field-label">APU <small>slow limit of the APU</small></span>
      <input type="range" :min="SUSTAINED_RANGE[0]" :max="SUSTAINED_RANGE[1]" :value="limits.apu" @input="setApu(number($event))" />
      <output class="mono">{{ limits.apu }} W</output>
    </label>

    <div class="row">
      <span class="field-label">Board power mode</span>
      <Segmented v-model="mode" :options="modeOptions" />
      <span class="muted small">now {{ status?.ec?.power_mode ?? '–' }}; the board may set its own limits with it, so the limits above are applied after it</span>
    </div>

    <p v-if="hot" class="msg warn">
      Above 85 W, put the CPU fans on a curve first: on the board's own fan control this chip reached 91–98 °C at 85 W.
    </p>

    <PlanView :steps="steps" :error="error" />
    <div class="actions">
      <button type="button" class="primary" :disabled="busy || !!error" @click="emit('apply')">Apply power</button>
    </div>
  </section>
</template>
