<script setup lang="ts">
import { computed } from 'vue'
import { CURVES, LEVEL_PERCENT, type Fan, type FanSetting } from '../api'
import CurveEditor from './CurveEditor.vue'
import Segmented from './Segmented.vue'

const props = defineProps<{ title: string; fans: Fan[]; temp: number | null | undefined; cpu: boolean }>()
const model = defineModel<FanSetting>({ required: true })

const kinds = [
  { value: 'auto' as const, label: 'Board' },
  { value: 'fixed' as const, label: 'Fixed' },
  { value: 'curve' as const, label: 'Curve' },
]

const kind = computed({
  get: () => model.value.kind,
  set: (next: FanSetting['kind']) => {
    if (next === model.value.kind) return
    const first = props.fans[0]
    if (next === 'auto') model.value = { kind: 'auto' }
    else if (next === 'fixed') model.value = { kind: 'fixed', level: first?.level ?? 3 }
    else {
      // The curve the driver holds now, if there is one; otherwise the gaming curve.
      const held = first?.up?.length === 5 && first?.down?.length === 5 && first.up.some((t) => t > 0)
      const gaming = CURVES[0]!
      model.value = { kind: 'curve', up: held ? [...first!.up!] : [...gaming.up], down: held ? [...first!.down!] : [...gaming.down] }
    }
  },
})

const level = computed({
  get: () => (model.value.kind === 'fixed' ? model.value.level : 0),
  set: (value: number) => (model.value = { kind: 'fixed', level: value }),
})

const up = computed({
  get: () => (model.value.kind === 'curve' ? model.value.up : []),
  set: (value: number[]) => model.value.kind === 'curve' && (model.value = { ...model.value, up: value }),
})
const down = computed({
  get: () => (model.value.kind === 'curve' ? model.value.down : []),
  set: (value: number[]) => model.value.kind === 'curve' && (model.value = { ...model.value, down: value }),
})

const modeText = (fan: Fan) => {
  if (fan.mode === 'auto') return 'board'
  if (fan.level == null) return fan.mode ?? '–'
  return `${fan.mode} ${LEVEL_PERCENT[fan.level] ?? '?'} %`
}
</script>

<template>
  <div class="fan-group">
    <div class="fan-head">
      <h3>{{ title }}</h3>
      <div class="fan-readings">
        <span v-for="fan in fans" :key="fan.id" class="reading">
          <span class="muted">{{ fan.label }}</span>
          <b class="mono">{{ fan.rpm ?? '–' }}</b> rpm
          <span class="muted">· {{ modeText(fan) }}</span>
        </span>
      </div>
    </div>

    <Segmented v-model="kind" :options="kinds" />

    <p v-if="model.kind === 'auto'" class="muted small">
      The board's own control. On a Bosgame M5 it stops the fans below about 40 °C and lets the chip pass 90 °C under long full load.
    </p>

    <label v-else-if="model.kind === 'fixed'" class="slider">
      <span class="field-label">Speed</span>
      <input v-model.number="level" type="range" min="0" max="5" step="1" />
      <output class="mono">{{ LEVEL_PERCENT[level] }} %</output>
    </label>

    <CurveEditor v-else v-model:up="up" v-model:down="down" :temp="temp" :level="fans[0]?.mode === 'curve' ? fans[0]?.level : null" />

    <p v-if="cpu && model.kind === 'fixed' && model.level === 0" class="msg hot">
      CPU fans off: nothing moves air over the chip. Only for an idle machine you are watching.
    </p>
  </div>
</template>
