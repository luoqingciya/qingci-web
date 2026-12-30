<script setup lang="ts">
import { onMounted } from 'vue'
import ContentPage from '../../components/ContentPage.vue'
import ChatPanel from '../../components/ai/ChatPanel.vue'
import { setPageMeta } from '../../composables/usePageMeta'

onMounted(() => setPageMeta({ title: 'AI 对话' }))
</script>

<template>
  <ContentPage area="home">
    <h1 class="title">AI 对话</h1>
    <ChatPanel />
  </ContentPage>
</template>
