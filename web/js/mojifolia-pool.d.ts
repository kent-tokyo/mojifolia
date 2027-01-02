/** The faster of the two WebAssembly files of this package that this browser runs. */
export function wasmFile(): string

/** Several Web Workers that share the work on one page. */
export class Pool {
  /**
   * `base` is where the files of this package are served. `workers` defaults
   * to the number of cores, at most 4. `workerUrl` is for bundlers that move
   * mojifolia-pool-worker.js.
   */
  static create(options: { base: string; workers?: number; workerUrl?: string | URL }): Promise<Pool>
  /** Like `Recognizer.recognize`, with the same result. */
  recognize(width: number, height: number, rgba: Uint8Array | Uint8ClampedArray, language: string): Promise<string>
  /** Stop the workers and free their memory. */
  close(): void
}
