// @env browser
import type { Account, Snapshot, Usage } from '@/api/modules/monitor'
import { computed, onMounted, onUnmounted, shallowRef, watch } from 'vue'
import { fetchAccounts, fetchUsage } from '@/api/modules/monitor'

export interface Row extends Usage {
  id: string
  name: string
  provider: string
  limited: boolean
  percent: number
  status: 'excluded' | 'disabled' | 'waiting' | 'full' | 'active' | 'idle'
}

const empty: Usage = { used: 0, waiting: 0, nextReleaseMs: null }
const clock = new Intl.DateTimeFormat('zh-CN', {
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
  hour12: false,
})

export function useMonitor() {
  const snapshot = shallowRef<Snapshot>()
  const catalog = shallowRef<Account[]>()
  const auto = shallowRef(true)
  const refreshing = shallowRef(false)
  const failed = shallowRef(false)
  const catalogFailed = shallowRef(false)
  const updated = shallowRef('')
  const rows = computed<Row[]>(() => {
    const current = snapshot.value
    if (!current)
      return []
    const scope = current.selection.scope
    const selected = scope.mode === 'selected'
      ? new Set(scope.accountIds)
      : null
    const items = new Map(catalog.value?.map(item => [item.id, item]))
    const ids = new Set([
      ...items.keys(),
      ...Object.keys(current.accounts),
    ])
    return Array.from(ids, (id): Row => {
      const item = items.get(id)
      const usage = current.accounts[id] ?? empty
      const { used, waiting } = usage
      const limited = !selected || selected.has(id)
      const status = !limited
        ? 'excluded'
        : item?.enabled === false
          ? 'disabled'
          : waiting
            ? 'waiting'
            : used >= current.limits.rpm
              ? 'full'
              : used ? 'active' : 'idle'
      return {
        id,
        name: item?.name || id,
        provider: item?.provider ?? '',
        limited,
        ...usage,
        status,
        percent: used * 100 / current.limits.rpm,
      }
    })
  })
  let mounted = false
  let timer: number | undefined
  let usagePending: Promise<void> | undefined
  let catalogPending: Promise<void> | undefined
  let catalogAt = 0

  function acceptSnapshot(value: Snapshot) {
    // 保存前发起的轮询可能晚于保存结果返回
    if (!mounted || (value.selection.version ?? 0) < (snapshot.value?.selection.version ?? 0))
      return
    snapshot.value = value
    failed.value = false
    updated.value = clock.format(new Date())
  }

  function updateUsage() {
    usagePending ??= fetchUsage().then(acceptSnapshot).catch(() => {
      if (mounted)
        failed.value = true
    }).finally(() => { usagePending = undefined })
    return usagePending
  }

  function updateCatalog() {
    catalogPending ??= fetchAccounts().then((value) => {
      if (!mounted)
        return
      catalog.value = value
      catalogFailed.value = false
    }).catch(() => {
      if (mounted)
        catalogFailed.value = true
    }).finally(() => {
      catalogAt = Date.now()
      catalogPending = undefined
    })
    return catalogPending
  }

  async function refresh() {
    refreshing.value = true
    await Promise.all([
      updateUsage(),
      updateCatalog(),
    ])
    refreshing.value = false
  }

  function syncTimer() {
    window.clearInterval(timer)
    if (!mounted || document.hidden || !auto.value)
      return
    void updateUsage()
    void updateCatalog()
    timer = window.setInterval(() => {
      void updateUsage()
      if (Date.now() - catalogAt >= 60_000)
        void updateCatalog()
    }, 2000)
  }

  watch(auto, syncTimer)
  onMounted(() => {
    mounted = true
    document.addEventListener('visibilitychange', syncTimer)
    syncTimer()
  })
  onUnmounted(() => {
    mounted = false
    window.clearInterval(timer)
    document.removeEventListener('visibilitychange', syncTimer)
  })
  return {
    snapshot,
    acceptSnapshot,
    rows,
    auto,
    refreshing,
    refresh,
    failed,
    catalogFailed,
    updated,
    catalog,
  }
}
