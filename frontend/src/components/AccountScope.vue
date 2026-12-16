<script setup lang="ts">
import type { Account, Selection, Snapshot } from '@/api/modules/monitor'
import type { Row } from '@/composables/useMonitor'
import { ZAlert, ZButton, ZCard, ZSegmented, ZSelect } from '@codex-proxy/ui'
import { Check } from '@lucide/vue'
import { computed, shallowRef, watch } from 'vue'
import { saveScope } from '@/api/modules/monitor'
import { RequestError } from '@/api/request'

const props = defineProps<{
  selection: Selection
  catalog?: Account[]
  rows: Row[]
  catalogFailed: boolean
}>()
const emit = defineEmits<{
  saved: [snapshot: Snapshot]
  refresh: []
}>()
const modes = [
  { value: 'all', label: '全部账号' },
  { value: 'selected', label: '指定账号' },
]
const original = shallowRef(props.selection)
const mode = shallowRef<string>(original.value.scope.mode)
const ids = shallowRef<string[]>([])
const saving = shallowRef(false)
const error = shallowRef('')
const saved = shallowRef(false)
const conflict = computed(() => original.value.version !== props.selection.version)
const selected = computed(() => new Set(ids.value))
const dirty = computed(() => {
  const scope = original.value.scope
  if (mode.value !== scope.mode)
    return true
  return scope.mode === 'selected' && (scope.accountIds.length !== ids.value.length
    || scope.accountIds.some(id => !selected.value.has(id)))
})
const options = computed(() => {
  const accounts = props.catalog ?? []
  const known = new Set(accounts.map(a => a.id))
  return [
    ...accounts.map(a => ({
      value: a.id,
      label: (a.name || a.id) + (a.enabled ? '' : '（停用）'),
      description: `${a.provider} · ${a.id}`,
    })),
    ...ids.value.filter(id => !known.has(id)).map(id => ({
      value: id,
      label: props.catalog
        ? `未找到 · ${id}`
        : id,
    })),
  ]
})
const empty = computed(() => mode.value === 'selected' && ids.value.length === 0)
const releaseCount = computed(() => mode.value === 'all'
  ? 0
  : props.rows.reduce((sum, row) => sum + (selected.value.has(row.id)
      ? 0
      : row.waiting), 0))

function reset(value: Selection) {
  original.value = value
  mode.value = value.scope.mode
  ids.value = value.scope.mode === 'all'
    ? []
    : [...value.scope.accountIds]
  error.value = ''
  saved.value = false
}
reset(props.selection)
watch(() => props.selection.version, () => {
  if (conflict.value && !dirty.value && !saving.value)
    reset(props.selection)
})
watch([ids, mode], () => {
  error.value = ''
  saved.value = false
}, { flush: 'sync' })

async function save() {
  if (saving.value || empty.value || !dirty.value || conflict.value)
    return
  saving.value = true
  error.value = ''
  try {
    const data = await saveScope({
      version: original.value.version,
      scope: mode.value === 'all'
        ? { mode: 'all' }
        : { mode: 'selected', accountIds: ids.value },
    })
    reset(data.selection)
    emit('saved', data)
    saved.value = true
  }
  catch (reason) {
    error.value = reason instanceof RequestError
      ? reason.message
      : '无法确认保存结果，请刷新后核对适用账号'
    emit('refresh')
  }
  finally {
    saving.value = false
  }
}
</script>

<template>
  <ZCard padding="compact">
    <div class="grid min-w-0 gap-3">
      <div class="flex flex-wrap items-center gap-3">
        <strong class="text-z-sm">适用账号</strong>
        <ZSegmented v-model="mode" :options="modes" :disabled="saving" aria-label="适用账号" size="small" />
        <span v-if="mode === 'all'" class="text-z-sm text-z-text-secondary">包含以后新增的账号</span>
        <span v-else class="text-z-sm text-z-text-secondary">已选 {{ ids.length }} 个账号</span>
        <span v-if="empty" class="text-z-sm text-z-warning-text">请至少选择一个账号</span>
        <span v-else-if="mode === 'selected' && dirty" class="text-z-sm" :class="releaseCount ? 'text-z-warning-text' : 'text-z-text-secondary'">
          未选账号不限流，保存后立即放行其排队请求{{ releaseCount ? `（当前 ${releaseCount} 个）` : '' }}
        </span>
        <div class="ml-auto flex items-center gap-2">
          <span v-if="saved && !dirty" role="status" class="inline-flex items-center gap-1 text-z-sm text-z-success-text">
            <Check class="size-4" />已保存
          </span>
          <ZButton v-if="dirty || conflict" :disabled="saving" size="small" @click="reset(selection)">
            {{ conflict ? '加载最新范围' : '取消' }}
          </ZButton>
          <ZButton type="primary" size="small" :loading="saving" :disabled="!dirty || empty || conflict || (mode === 'selected' && (!catalog || catalogFailed))" @click="save">
            保存范围
          </ZButton>
        </div>
      </div>
      <ZSelect
        v-if="mode === 'selected'"
        v-model="ids"
        aria-label="选择适用账号"
        multiple
        filterable
        clearable
        collapse-tags
        collapse-tags-tooltip
        :max-collapse-tags="4"
        :loading="!catalog && !catalogFailed"
        :disabled="saving || catalogFailed"
        :options="options"
        placeholder="搜索名称、账号 ID 或平台，可多选"
        no-data-text="暂无账号"
        class="min-w-0 w-full"
      />
      <ZAlert v-if="conflict" type="warning" :closable="false" show-icon>
        其他页面已更改适用账号，请加载最新范围后再编辑
      </ZAlert>
      <ZAlert v-else-if="error" type="error" :closable="false" show-icon>
        {{ error }}
      </ZAlert>
    </div>
  </ZCard>
</template>
