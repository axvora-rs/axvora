// Generated from AXVORA named-resource-v1 service declarations.
export const resources = @RESOURCES@ as const
export type Resource = typeof resources[number]
export type Input = { name: string }
export type Item = Input & { id: number }

export function client(base: string, resource: Resource, send: typeof fetch = fetch) {
  const root = new URL('/' + encodeURIComponent(resource), base)
  function path(id: number) {
    if (!Number.isSafeInteger(id)) throw new RangeError('Unsafe resource ID')
    return new URL(root.pathname + '/' + id, root)
  }
  async function request(url: URL, method: string, status: number, body?: Input): Promise<unknown> {
    const response = await send(url, {
      method, redirect: 'error',
      headers: body && { 'Content-Type': 'application/json' },
      body: body && JSON.stringify(body),
    })
    if (response.status !== status) throw new Error(method + ' HTTP ' + response.status)
    if (status !== 204) return response.json()
  }
  function item(value: unknown): Item {
    if (!value || typeof value !== 'object' || !('id' in value) ||
        typeof value.id !== 'number' || !Number.isSafeInteger(value.id) ||
        !('name' in value) || typeof value.name !== 'string')
      throw new TypeError('Invalid resource response')
    return { id: value.id, name: value.name }
  }
  return {
    async list() {
      const result = await request(root, 'GET', 200)
      if (!Array.isArray(result)) throw new TypeError('Expected array')
      return result.map(item)
    },
    async create(input: Input) { return item(await request(root, 'POST', 201, input)) },
    async read(id: number) { return item(await request(path(id), 'GET', 200)) },
    async update(id: number, input: Input) { return item(await request(path(id), 'PUT', 200, input)) },
    async remove(id: number) { await request(path(id), 'DELETE', 204) },
  }
}
