<script setup lang="ts">
import Sparkline from './Sparkline.vue'

defineProps<{
  label: string
  value: number | null | undefined
  unit: string
  digits?: number
  sub?: string
  spark?: number[]
  sparkMin?: number
  sparkMax?: number
  tone?: 'warn' | 'hot' | null
}>()
</script>

<template>
  <div class="tile" :class="tone ?? ''">
    <div class="tile-label">{{ label }}</div>
    <div class="tile-value">
      <template v-if="value != null">{{ value.toFixed(digits ?? 0) }}<span class="unit">{{ unit }}</span></template>
      <template v-else>–</template>
    </div>
    <div class="tile-sub">{{ sub || ' ' }}</div>
    <Sparkline v-if="spark" :values="spark" :min="sparkMin" :max="sparkMax" />
  </div>
</template>
