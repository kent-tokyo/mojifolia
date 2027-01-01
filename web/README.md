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
- A browser with WebAssembly SIMD is needed.
- Download: about 27 MB compressed. Memory: 300 to 360 MB per worker.
- Time on one desktop core: 17 to 30 s for a dense A4 page at 200 dpi.

Korean and the correction of turned pages are left out to keep the download small.
To use them, pass your own manifest and files.

License: MIT OR Apache-2.0; the models are Apache-2.0. See `NOTICE`.
