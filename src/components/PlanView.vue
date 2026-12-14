<script setup lang="ts">
defineProps<{ steps: string[]; error: string | null }>()
</script>

<template>
  <p v-if="error" class="msg error">{{ error }}</p>
  <details v-else-if="steps.length" class="plan">
    <summary>What the helper will do ({{ steps.length }} {{ steps.length === 1 ? 'step' : 'steps' }})</summary>
    <ol>
      <li v-for="step in steps" :key="step" class="mono">{{ step }}</li>
    </ol>
  </details>
</template>
