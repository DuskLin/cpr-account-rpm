import request from '../request'

export interface Account {
  id: string
  name: string
  provider: string
  enabled: boolean
}

export interface Usage {
  used: number
  waiting: number
  nextReleaseMs: number | null
}

export interface Snapshot {
  selection: Selection
  limits: { rpm: number, maxWaiting: number, queueTimeoutSeconds: number }
  accounts: Record<string, Usage>
  totals: {
    admitted: number
    queued: number
    admittedAfterWait: number
    timedOut: number
    queueFull: number
    cancelled: number
    released: number
    waitMs: number
  }
}

export function fetchAccounts() {
  return request<Account[]>('api/accounts')
}

export function fetchUsage() {
  return request<Snapshot>('api/usage')
}

export type Scope = { mode: 'all' } | { mode: 'selected', accountIds: string[] }

export interface Selection {
  version: number | null
  scope: Scope
}

export function saveScope(selection: Selection) {
  return request<Snapshot>('api/scope', selection)
}
