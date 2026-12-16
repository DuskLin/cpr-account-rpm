// @env browser
interface PluginHost {
  version: number
  request: (options: { path: string, method: 'GET' | 'POST', contentType?: string, body?: string }) => Promise<{
    status: number
    contentType: string
    body: ArrayBuffer
  }>
}

declare global {
  interface Window { readonly codexProxyPlugin?: PluginHost }
}

export class RequestError extends Error {
  constructor(readonly status: number, message: string) {
    super(message)
  }
}

export default async function request<T>(path: string, data?: unknown): Promise<T> {
  const host = window.codexProxyPlugin
  if (host?.version !== 2)
    throw new Error('请从 CPR 插件页面打开')
  const response = await host.request(data === undefined
    ? { path, method: 'GET' }
    : {
        path,
        method: 'POST',
        contentType: 'application/json',
        body: JSON.stringify(data),
      })
  if (response.contentType.split(';')[0]?.trim() !== 'application/json')
    throw new Error('无法读取插件数据')
  const value = JSON.parse(new TextDecoder().decode(response.body))
  if (response.status !== 200) {
    throw new RequestError(response.status, typeof value?.message === 'string'
      ? value.message
      : '插件请求失败')
  }
  return value as T
}
