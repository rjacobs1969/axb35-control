<script setup lang="ts">
import { computed } from 'vue'
import { CURVES, LEVEL_PERCENT, same } from '../api'

const props = defineProps<{ temp: number | null | undefined; level: number | null | undefined }>()
const up = defineModel<number[]>('up', { required: true })
const down = defineModel<number[]>('down', { required: true })

// The chart: board temperature 20-100 °C across, level 0-5 up.
const W = 320
const H = 150
const PAD = { left: 34, right: 16, top: 8, bottom: 22 }
const x = (celsius: number) => PAD.left + ((Math.min(100, Math.max(20, celsius)) - 20) / 80) * (W - PAD.left - PAD.right)
const y = (level: number) => H - PAD.bottom - (level / 5) * (H - PAD.top - PAD.bottom)

const upPath = computed(() => {
  let d = `M${x(20)},${y(0)}`
  up.value.forEach((t, i) => (d += ` H${x(t)} V${y(i + 1)}`))
  return d + ` H${x(100)}`
})
const downPath = computed(() => {
  let d = `M${x(100)},${y(5)}`
  for (let i = 4; i >= 0; i--) d += ` H${x(down.value[i] ?? 0)} V${y(i)}`
  return d + ` H${x(20)}`
})

function set(which: 'up' | 'down', index: number, event: Event) {
  const value = Math.round(Number((event.target as HTMLInputElement).value))
  if (!Number.isFinite(value)) return
  const list = [...(which === 'up' ? up.value : down.value)]
  list[index] = value
  if (which === 'up') up.value = list
  else down.value = list
}

function use(preset: { up: number[]; down: number[] }) {
  up.value = [...preset.up]
  down.value = [...preset.down]
}

const presetOn = (preset: { up: number[]; down: number[] }) => same(preset.up, up.value) && same(preset.down, down.value)
const stops = computed(() => (up.value[0] ?? 0) > 0)
const ticks = [20, 40, 60, 80, 100]
</script>

<template>
  <div class="curve">
    <div class="curve-side">
      <div class="chips">
        <button
          v-for="preset in CURVES"
          :key="preset.label"
          type="button"
          class="chip"
          :class="{ on: presetOn(preset) }"
          :title="preset.note"
          @click="use(preset)"
        >
          {{ preset.label }}
        </button>
      </div>
      <table class="curve-table">
        <thead>
          <tr><th>Level</th><th>Up at</th><th>Down at</th></tr>
        </thead>
        <tbody>
          <tr v-for="i in 5" :key="i" :class="{ current: level === i }">
            <td class="mono">{{ LEVEL_PERCENT[i] }} %</td>
            <td><input type="number" min="0" max="100" :value="up[i - 1]" @change="set('up', i - 1, $event)" /> °C</td>
            <td><input type="number" min="0" max="100" :value="down[i - 1]" @change="set('down', i - 1, $event)" /> °C</td>
          </tr>
        </tbody>
      </table>
      <p class="muted small">
        Once a second the driver moves one level: up when the board is at or above “up at”, down when it is at or
        below “down at”. 0 and 0 on the first level keeps the fans from stopping.
      </p>
      <p v-if="stops" class="muted small">With this curve the fans stop below {{ up[0] }} °C.</p>
    </div>

    <svg class="curve-chart" :viewBox="`0 0 ${W} ${H}`" role="img" aria-label="Fan curve">
      <g class="grid">
        <line v-for="t in ticks" :key="'x' + t" :x1="x(t)" :x2="x(t)" :y1="y(0)" :y2="y(5)" />
        <line v-for="l in 6" :key="'y' + l" :x1="x(20)" :x2="x(100)" :y1="y(l - 1)" :y2="y(l - 1)" />
      </g>
      <g class="axis">
        <text v-for="t in ticks" :key="'tx' + t" :x="x(t)" :y="H - 6" text-anchor="middle">{{ t }}°</text>
        <text v-for="l in [0, 1, 3, 5]" :key="'ty' + l" :x="PAD.left - 5" :y="y(l) + 3" text-anchor="end">{{ LEVEL_PERCENT[l] }}%</text>
      </g>
      <path class="down" :d="downPath" />
      <path class="up" :d="upPath" />
      <g v-if="temp != null">
        <line class="now" :x1="x(temp)" :x2="x(temp)" :y1="y(0)" :y2="y(5)" />
        <circle v-if="level != null" class="now-dot" :cx="x(temp)" :cy="y(level)" r="4" />
      </g>
    </svg>
  </div>
</template>
