<script setup lang="ts">
import { ZAlert, ZButton, ZConfigProvider, ZEmpty, ZSwitch } from '@codex-proxy/ui'
import { zhHans } from '@codex-proxy/ui/locale'
import { RefreshCw } from '@lucide/vue'
import AccountList from './components/AccountList.vue'
import AccountScope from './components/AccountScope.vue'
import Overview from './components/Overview.vue'
import { useMonitor } from './composables/useMonitor'

const { snapshot, acceptSnapshot, rows, auto, refreshing, refresh, failed, catalogFailed, updated, catalog } = useMonitor()
</script>

<template>
  <ZConfigProvider :locale="zhHans">
    <main class="grid min-w-0 gap-4 font-sans text-z-text">
      <div class="flex flex-wrap items-center justify-between gap-3 text-z-sm text-z-text-secondary">
        <div v-if="snapshot" class="flex flex-wrap gap-x-4 gap-y-1">
          <span>每账号上限 <b class="text-z-text">{{ snapshot.limits.rpm }} RPM</b></span>
          <template v-if="snapshot.limits.maxWaiting">
            <span>最多排队 {{ snapshot.limits.maxWaiting }} 个</span>
            <span>最长等待 {{ snapshot.limits.queueTimeoutSeconds }} 秒</span>
          </template>
          <span v-else>排队已关闭</span>
        </div>
        <div class="flex flex-wrap items-center gap-3">
          <span v-if="updated" class="tabular-nums">{{ updated }} 更新</span>
          <span class="inline-flex items-center gap-2">
            <ZSwitch v-model="auto" size="small" aria-label="每 2 秒自动刷新" />
            {{ auto ? '每 2 秒刷新' : '已暂停' }}
          </span>
          <ZButton :icon="RefreshCw" :loading="refreshing" size="small" @click="refresh">
            刷新
          </ZButton>
        </div>
      </div>
      <ZAlert v-if="failed" type="error" :closable="false" show-icon>
        {{ snapshot ? '刷新失败，当前显示上次成功读取的数据' : '无法读取 RPM 数据，请检查插件运行状态后刷新' }}
      </ZAlert>
      <ZAlert v-if="catalogFailed" type="warning" :closable="false" show-icon>
        账号目录更新失败，未识别的账号以 ID 显示
      </ZAlert>
      <template v-if="snapshot">
        <AccountScope :selection="snapshot.selection" :catalog="catalog" :rows="rows" :catalog-failed="catalogFailed" @saved="acceptSnapshot" @refresh="refresh" />
        <Overview :snapshot="snapshot" :rows="rows" :catalog-ready="!!catalog" />
        <AccountList :rows="rows" :limits="snapshot.limits" :loading="!catalog && !catalogFailed" />
      </template>
      <ZEmpty v-else-if="!failed" description="正在读取账号用量" />
    </main>
  </ZConfigProvider>
</template>
