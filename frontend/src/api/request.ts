// @env browser
interface PluginHost {
  version: number
  request: (options: { path: string, method: 'GET' }) => Promise<{
    status: number
    contentType: string
    body: ArrayBuffer
  }>
}

declare global {
  interface Window { readonly codexProxyPlugin?: PluginHost }
}

export default async function request<T>(path: string): Promise<T> {
  const host = window.codexProxyPlugin
  if (host?.version !== 2)
    throw new Error('请从 CPR 插件页面打开')
  const response = await host.request({ path, method: 'GET' })
  if (response.status !== 200 || response.contentType.split(';')[0]?.trim() !== 'application/json')
    throw new Error('无法读取插件数据')
  return JSON.parse(new TextDecoder().decode(response.body)) as T
}
