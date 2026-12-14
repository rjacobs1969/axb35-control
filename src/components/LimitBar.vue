<script setup lang="ts">
const props = withDefaults(defineProps<{ label: string; now: number; limit: number; scale?: number }>(), { scale: 140 })

const percent = (watts: number) => `${Math.min(100, Math.max(0, (watts / props.scale) * 100)).toFixed(1)}%`
</script>

<template>
  <div class="limit">
    <div class="limit-head">
      <span>{{ label }}</span>
      <span class="mono">{{ now.toFixed(1) }} / {{ limit.toFixed(0) }} W</span>
    </div>
    <div class="bar">
      <div class="bar-fill" :class="{ near: now >= limit * 0.95 }" :style="{ width: percent(now) }" />
      <div class="bar-limit" :style="{ left: percent(limit) }" />
    </div>
  </div>
</template>
