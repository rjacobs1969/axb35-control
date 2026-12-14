<script setup lang="ts" generic="T extends string | number | null">
defineProps<{ options: { value: T; label: string }[]; disabled?: boolean }>()
const model = defineModel<T>({ required: true })
</script>

<template>
  <div class="seg" role="radiogroup">
    <button
      v-for="option in options"
      :key="String(option.value)"
      type="button"
      role="radio"
      :aria-checked="option.value === model"
      :class="{ on: option.value === model }"
      :disabled="disabled"
      @click="model = option.value"
    >
      {{ option.label }}
    </button>
  </div>
</template>
