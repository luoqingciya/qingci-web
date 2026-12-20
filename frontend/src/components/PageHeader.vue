<script setup lang="ts">
defineProps<{ title: string }>()
</script>

<template>
  <header class="head">
    <h1 class="title">{{ title }}</h1>
    <slot />
  </header>
</template>
