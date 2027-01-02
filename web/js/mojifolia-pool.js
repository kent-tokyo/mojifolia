// Several Web Workers that share the work on one page. Each holds its own copy
// of the models, so memory grows with the number of workers.

// A module that only validates where relaxed SIMD is available.
const RELAXED = new Uint8Array([
  0, 97, 115, 109, 1, 0, 0, 0, 1, 5, 1, 96, 0, 1, 123, 3, 2, 1, 0, 10, 15, 1, 13, 0, 65, 1, 253, 15, 65, 2, 253, 15,
  253, 128, 2, 11,
])

/** The faster of the two WebAssembly files of this package that this browser runs. */
export function wasmFile() {
  return WebAssembly.validate(RELAXED) ? 'mojifolia_relaxed_bg.wasm' : 'mojifolia_bg.wasm'
}

class Member {
  constructor(url) {
    this.waiting = new Map()
    this.next = 0
    this.worker = url ? new Worker(url, { type: 'module' }) : new Worker(new URL('./mojifolia-pool-worker.js', import.meta.url), { type: 'module' })
    this.worker.onmessage = ({ data: { id, result, error } }) => {
      const [resolve, reject] = this.waiting.get(id)
      this.waiting.delete(id)
      if (error === undefined) resolve(result)
      else reject(new Error(error))
    }
    this.worker.onerror = (event) => this.fail(new Error(event.message || 'a worker failed'))
  }

  call(op, args) {
    if (this.broken) return Promise.reject(this.broken)
    return new Promise((resolve, reject) => {
      const id = (this.next += 1)
      this.waiting.set(id, [resolve, reject])
      this.worker.postMessage({ id, op, ...args })
    })
  }

  fail(error) {
    this.broken = error
    for (const [, reject] of this.waiting.values()) reject(error)
    this.waiting.clear()
  }

  stop() {
    this.worker.terminate()
    this.fail(new Error('the pool is closed'))
  }
}

/** Run `count` jobs, each member taking the next one when it is free. */
async function spread(members, count, job) {
  const results = new Array(count)
  let next = 0
  await Promise.all(
    members.map(async (member) => {
      while (next < count) {
        const i = next++
        results[i] = await job(member, i)
      }
    }),
  )
  return results
}

export class Pool {
  /**
   * `base` is where the files of this package are served. `workerUrl` is for
   * bundlers that move mojifolia-pool-worker.js.
   */
  static async create({ base, workers = Math.min(4, navigator.hardwareConcurrency || 1), workerUrl } = {}) {
    const get = async (path) => {
      const response = await fetch(`${base}/${path}`)
      if (!response.ok) throw new Error(`${path}: HTTP ${response.status}`)
      return response
    }
    const wasm = await WebAssembly.compileStreaming(get(wasmFile()))
    const manifest = await (await get('models/manifest.toml')).text()
    const paths = await (await get('models/files.json')).json()
    const files = await Promise.all(paths.map(async (p) => [p, new Uint8Array(await (await get(`models/${p}`)).arrayBuffer())]))
    const pool = new Pool()
    try {
      pool.members = Array.from({ length: Math.max(1, workers) }, () => new Member(workerUrl))
      await Promise.all(pool.members.map((m) => m.call('load', { wasm, manifest, files })))
    } catch (error) {
      pool.close()
      throw error
    }
    return pool
  }

  constructor() {
    this.members = []
    this.queue = Promise.resolve()
  }

  /** Like `Recognizer.recognize`, with the same result. Pages are read one after another. */
  recognize(width, height, rgba, language) {
    const result = this.queue.then(() => this.read(width, height, rgba, language))
    this.queue = result.catch(() => {})
    return result
  }

  async read(width, height, rgba, language) {
    const [first] = this.members
    if (!first) throw new Error('the pool is closed')
    const opened = await Promise.all(this.members.map((m) => m.call('open', { width, height, rgba, language })))
    let found = await spread(this.members, opened[0], (m, part) => m.call('detect', { part }))
    if (found.includes('null')) found = [await first.call('detect', {})]
    const quads = found.flatMap((json) => JSON.parse(json))
    // Small groups, so that a worker with long lines does not hold up the others.
    const size = Math.max(1, Math.ceil(quads.length / (this.members.length * 6)))
    const groups = await spread(this.members, Math.ceil(quads.length / size), (m, i) =>
      m.call('read', { quads: JSON.stringify(quads.slice(i * size, (i + 1) * size)) }),
    )
    const lines = groups.flatMap((json) => JSON.parse(json))
    return first.call('assemble', { lines: JSON.stringify(lines) })
  }

  /** Stop the workers and free their memory. */
  close() {
    for (const member of this.members) member.stop()
    this.members = []
  }
}
