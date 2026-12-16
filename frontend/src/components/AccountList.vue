<script setup lang="ts">
import type { TableColumn } from '@codex-proxy/ui'
import type { Snapshot } from '@/api/modules/monitor'
import type { Row } from '@/composables/useMonitor'
import { ZCard, ZEmpty, ZInput, ZPagination, ZProgress, ZSelect, ZTable, ZTag } from '@codex-proxy/ui'
import { Search } from '@lucide/vue'
import { computed, shallowRef, watch } from 'vue'

const props = defineProps<{ rows: Row[], limits: Snapshot['limits'], loading: boolean }>()
const labels = {
  excluded: { label: '未限流', type: 'info' },
  disabled: { label: '已停用', type: 'info' },
  waiting: { label: '排队中', type: 'warning' },
  full: { label: '已满额', type: 'danger' },
  active: { label: '使用中', type: 'success' },
  idle: { label: '空闲', type: 'info' },
} as const
const statuses = [
  { label: '全部状态', value: 'all' },
  { label: '已满额', value: 'full' },
  { label: '未限流', value: 'excluded' },
  { label: '排队中', value: 'waiting' },
  { label: '使用中', value: 'active' },
  { label: '空闲', value: 'idle' },
  { label: '已停用', value: 'disabled' },
]
const order = [
  { label: '使用率从高到低', value: 'usage' },
  { label: '排队数从高到低', value: 'queue' },
  { label: '账号名称排序', value: 'name' },
]
const columns: TableColumn<Row>[] = [
  {
    key: 'account',
    label: '账号',
    kind: 'identity',
    minWidth: 180,
  },
  {
    key: 'rpm',
    label: '已用 / 上限',
    kind: 'numeric',
    width: 116,
    align: 'right',
  },
  {
    key: 'percent',
    label: '使用率',
    kind: 'custom',
    minWidth: 155,
  },
  {
    key: 'left',
    label: '剩余次数',
    kind: 'numeric',
    width: 92,
    align: 'right',
  },
  {
    key: 'queue',
    label: '排队数',
    kind: 'numeric',
    width: 85,
    align: 'right',
  },
  {
    key: 'release',
    label: '下次释放',
    kind: 'custom',
    width: 105,
    align: 'right',
  },
  {
    key: 'status',
    label: '状态',
    kind: 'status',
    width: 95,
    align: 'center',
  },
]
const query = shallowRef('')
const status = shallowRef('all')
const sort = shallowRef('usage')
const page = shallowRef(1)
const size = shallowRef(20)
const filtered = computed(() => {
  const search = query.value.trim().toLowerCase()
  return props.rows.filter((item) => {
    if (status.value === 'full'
      ? item.used < props.limits.rpm
      : status.value !== 'all' && item.status !== status.value) {
      return false
    }
    return !search || [item.name, item.id, item.provider].some(s => s.toLowerCase().includes(search))
  }).sort((a, b) => {
    if (sort.value === 'name')
      return a.name.localeCompare(b.name, 'zh-CN')
    return sort.value === 'queue'
      ? b.waiting - a.waiting || b.used - a.used
      : b.used - a.used || b.waiting - a.waiting
  })
})
watch([query, status, sort, size], () => {
  page.value = 1
})
watch(() => filtered.value.length, (total) => {
  page.value = Math.min(page.value, Math.max(1, Math.ceil(total / size.value)))
})
const items = computed(() => filtered.value.slice((page.value - 1) * size.value, page.value * size.value))
const empty = computed(() => !props.rows.length
  ? '暂无账号'
  : '没有符合条件的账号')
function release(ms: number | null) {
  return ms === null
    ? '—'
    : `${Math.max(1, Math.ceil(ms / 1000))} 秒`
}
function rate(value: number) {
  return value > 0 && value < 1
    ? '<1%'
    : `${Math.floor(value)}%`
}
function tone(value: number) {
  return value >= 100
    ? 'exception'
    : value >= 80
      ? 'warning'
      : ''
}
</script>

<template>
  <ZCard header="账号用量">
    <div class="grid min-w-0 gap-4">
      <div class="flex min-w-0 flex-wrap items-center gap-2.5">
        <ZInput v-model="query" :prefix-icon="Search" aria-label="搜索账号" placeholder="搜索名称、账号 ID 或平台" clearable class="min-w-0 grow basis-56" />
        <ZSelect v-model="status" aria-label="筛选状态" :options="statuses" class="min-w-0 grow basis-28 sm:grow-0" />
        <ZSelect v-model="sort" aria-label="排序方式" :options="order" class="min-w-0 grow basis-40 sm:grow-0" />
      </div>
      <ZEmpty v-if="!items.length" :title="loading ? '正在加载账号' : empty" surface="none" />
      <div v-else class="hidden min-w-0 lg:block">
        <ZTable :data="items" :columns="columns" row-key="id">
          <template #account="{ row }">
            <div class="break-all font-emphasis">
              {{ row.name }}
            </div>
            <div class="break-all text-z-xs text-z-text-secondary">
              {{ row.provider ? `${row.provider} · ${row.id}` : '目录待更新' }}
            </div>
          </template>
          <template #rpm="{ row }">
            <span v-if="row.limited" class="font-mono tabular-nums">{{ row.used }} / {{ limits.rpm }}</span>
            <span v-else>—</span>
          </template>
          <template #percent="{ row }">
            <div v-if="row.limited" class="flex items-center gap-3">
              <ZProgress :aria-label="`${row.name} 使用率`" :percentage="row.percent" :status="tone(row.percent)" :show-text="false" :stroke-width="7" class="min-w-0 flex-1" />
              <span class="w-11 text-right font-mono tabular-nums">{{ rate(row.percent) }}</span>
            </div>
            <span v-else>—</span>
          </template>
          <template #left="{ row }">
            {{ row.limited ? limits.rpm - row.used : '—' }}
          </template>
          <template #queue="{ row }">
            {{ row.limited ? row.waiting : '—' }}
          </template>
          <template #release="{ row }">
            {{ release(row.nextReleaseMs) }}
          </template>
          <template #status="{ row }">
            <ZTag :type="labels[row.status].type" size="small">
              {{ labels[row.status].label }}
            </ZTag>
          </template>
        </ZTable>
      </div>
      <div v-if="items.length" class="grid min-w-0 gap-2 md:grid-cols-2 lg:hidden">
        <article v-for="item in items" :key="item.id" class="grid min-w-0 gap-2 rounded-z bg-z-fill-quaternary p-3 text-z-sm">
          <div class="flex items-start justify-between gap-2">
            <div class="min-w-0 break-all">
              <strong>{{ item.name }}</strong>
              <div class="text-z-xs text-z-text-secondary">
                {{ item.provider ? `${item.provider} · ${item.id}` : '目录待更新' }}
              </div>
            </div>
            <ZTag size="small" :type="labels[item.status].type" class="shrink-0">
              {{ labels[item.status].label }}
            </ZTag>
          </div>
          <template v-if="item.limited">
            <div class="flex justify-between font-mono tabular-nums">
              <span>{{ item.used }} / {{ limits.rpm }} RPM</span>
              <span>{{ rate(item.percent) }}</span>
            </div>
            <ZProgress :aria-label="`${item.name} 使用率`" :percentage="item.percent" :status="tone(item.percent)" :show-text="false" :stroke-width="7" />
            <div class="flex flex-wrap justify-between gap-2 text-z-xs text-z-text-secondary">
              <span>剩余 {{ limits.rpm - item.used }} 次</span>
              <span>排队 {{ item.waiting }}</span>
              <span>下次释放 {{ release(item.nextReleaseMs) }}</span>
            </div>
          </template>
        </article>
      </div>
      <ZPagination v-if="filtered.length > 10" v-model:page-size="size" :current-page="page" :page-sizes="[10, 20, 50, 100]" :total="filtered.length" @current-change="page = $event" />
    </div>
  </ZCard>
</template>
