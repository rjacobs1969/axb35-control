<script setup lang="ts">
import { computed } from 'vue'

const props = withDefaults(defineProps<{ values: number[]; min?: number; max?: number; capacity?: number }>(), {
  min: undefined,
  max: undefined,
  capacity: 120,
})

const points = computed(() => {
  const values = props.values
  if (values.length < 2) return ''
  const low = Math.min(props.min ?? Infinity, ...values)
  const high = Math.max(props.max ?? -Infinity, ...values)
  const span = high - low || 1
  const start = props.capacity - values.length
  return values
    .map((v, i) => `${(((start + i) / (props.capacity - 1)) * 100).toFixed(2)},${(23 - ((v - low) / span) * 22).toFixed(2)}`)
    .join(' ')
})
</script>

<template>
  <svg class="spark" viewBox="0 0 100 24" preserveAspectRatio="none" aria-hidden="true">
    <polyline :points="points" fill="none" stroke="currentColor" stroke-width="1.6" vector-effect="non-scaling-stroke" />
  </svg>
</template>
