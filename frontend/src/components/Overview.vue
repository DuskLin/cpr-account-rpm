<script setup lang="ts">
import type { Snapshot } from '@/api/modules/monitor'
import type { Row } from '@/composables/useMonitor'
import { ZCard } from '@codex-proxy/ui'
import { Activity, CircleGauge, Clock3, Users } from '@lucide/vue'
import { computed } from 'vue'

const props = defineProps<{ snapshot: Snapshot, rows: Row[], catalogReady: boolean }>()
const metrics = computed(() => {
  const { rows, snapshot } = props
  const used = rows.reduce((sum, item) => sum + item.used, 0)
  const waiting = rows.reduce((sum, item) => sum + item.waiting, 0)
  return [
    {
      label: '适用账号 / 总数',
      value: props.catalogReady
        ? `${rows.filter(row => row.limited).length} / ${rows.length}`
        : '—',
      icon: Users,
      color: 'bg-z-blue-container text-z-blue-on-container',
    },
    {
      label: '当前总 RPM',
      value: used,
      icon: Activity,
      color: 'bg-z-cyan-container text-z-cyan-on-container',
    },
    {
      label: '已满额账号',
      value: rows.filter(row => row.used >= snapshot.limits.rpm).length,
      icon: CircleGauge,
      color: 'bg-z-orange-container text-z-orange-on-container',
    },
    {
      label: '排队请求',
      value: waiting,
      icon: Clock3,
      color: 'bg-z-purple-container text-z-purple-on-container',
    },
  ]
})
const stats = computed(() => {
  const data = props.snapshot.totals
  const avg = data.admittedAfterWait
    ? data.waitMs / data.admittedAfterWait
    : null
  return [
    ['放行', data.admitted],
    ['排队', data.queued],
    ['排队后放行', data.admittedAfterWait],
    ['等待超时', data.timedOut],
    ['队满拒绝', data.queueFull],
    ['取消等待', data.cancelled],
    ['移出范围放行', data.released],
    [
      '排队后放行平均等待',
      avg === null
        ? '—'
        : avg < 1000
          ? `${Math.round(avg)} ms`
          : `${(avg / 1000).toFixed(1)} 秒`,
    ],
  ]
})
</script>

<template>
  <section aria-label="实时概览" class="grid min-w-0 grid-cols-2 gap-3 lg:grid-cols-4">
    <ZCard v-for="metric in metrics" :key="metric.label" padding="compact">
      <div class="flex flex-wrap items-center gap-3">
        <span class="inline-flex size-9 items-center justify-center rounded-z" :class="metric.color">
          <component :is="metric.icon" class="size-5" aria-hidden="true" />
        </span>
        <div>
          <div class="text-z-sm text-z-text-secondary">
            {{ metric.label }}
          </div>
          <strong class="font-mono text-2xl font-heavy tabular-nums">{{ metric.value.toLocaleString() }}</strong>
        </div>
      </div>
    </ZCard>
  </section>
  <ZCard padding="compact">
    <div class="flex flex-wrap items-center gap-x-5 gap-y-2 text-z-sm">
      <strong>本次启动以来</strong>
      <span v-for="[label, value] in stats" :key="label" class="inline-flex items-center gap-2 text-z-text-secondary">
        {{ label }} <b class="font-mono text-z-text tabular-nums">{{ value?.toLocaleString() }}</b>
      </span>
    </div>
  </ZCard>
</template>
