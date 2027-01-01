# @kent-tokyo/mojifolia

[mojifolia](https://github.com/kent-tokyo/mojifolia) as WebAssembly: local OCR for
printed Japanese and Chinese documents, with Latin text. The PP-OCRv6 small models
are in the package. Nothing is fetched from elsewhere and no page leaves the device.

```js
import init, { ModelFiles, Recognizer } from '@kent-tokyo/mojifolia'

// `base` is where you serve the files of this package.
await init({ module_or_path: `${base}/mojifolia_bg.wasm` })
const get = (path) => fetch(`${base}/models/${path}`)
const files = new ModelFiles()
for (const path of await (await get('files.json')).json()) {
  files.add(path, new Uint8Array(await (await get(path)).arrayBuffer()))
}
const recognizer = new Recognizer(await (await get('manifest.toml')).text(), files)

const { width, height, data } = context.getImageData(0, 0, canvas.width, canvas.height)
const page = JSON.parse(recognizer.recognize(width, height, data, 'ja'))
```

- The result is described in the
  [JSON reference](https://github.com/kent-tokyo/mojifolia/blob/HEAD/docs/json.md).
- `recognize` blocks, so call it in a Web Worker. It uses one thread. To read
  several pages at once, start several workers.
- A browser with WebAssembly SIMD is needed. Where relaxed SIMD is available,
  `mojifolia_relaxed_bg.wasm` is a little faster, and `wasmFile()` of
  `mojifolia-pool.js` names the file to load.

## One page on several workers

```js
import { Pool } from '@kent-tokyo/mojifolia/mojifolia-pool.js'

const pool = await Pool.create({ base, workers: 4 })
const page = JSON.parse(await pool.recognize(width, height, data, 'ja'))
pool.close()
```

The pool starts its own module workers, which detect parts of the page and read
its lines side by side. Each worker holds its own copy of the models, so memory
grows with the number of workers. No special HTTP headers are needed.

## Size, memory and time

Measured on dense A4 safety data sheets at 200 dpi, Chromium on a 4 core
machine.

- Download: about 14 MB compressed.
- Memory per worker: about 150 MB. A few pages cannot be detected in parts, for
  example long vertical lines; on those a worker takes about 350 MB, and
  WebAssembly memory is not given back until the worker stops.
- Time for one page: 13 to 23 s with one worker, 4 to 7 s with four.

The model weights are stored as float16 and text is detected in bands of the page,
so a few characters can differ from the native tool.

Korean and the correction of turned pages are left out to keep the download small.
To use them, pass your own manifest and files.

License: MIT OR Apache-2.0; the models are Apache-2.0. See `NOTICE`.
