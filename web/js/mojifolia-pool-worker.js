// One worker of mojifolia-pool.js.
import init, { ModelFiles, PageImage, Recognizer } from './mojifolia.js'

let recognizer
let page

const operations = {
  async load({ wasm, manifest, files }) {
    await init({ module_or_path: wasm })
    const models = new ModelFiles()
    for (const [path, bytes] of files) models.add(path, bytes)
    recognizer = new Recognizer(manifest, models)
  },
  open({ width, height, rgba, language }) {
    page?.free()
    page = undefined
    page = new PageImage(width, height, rgba, language)
    return recognizer.detectionParts(page)
  },
  detect: ({ part }) => recognizer.detect(page, part),
  read: ({ quads }) => recognizer.readLines(page, quads),
  assemble: ({ lines }) => recognizer.assemble(page, lines),
}

onmessage = async ({ data: { id, op, ...args } }) => {
  try {
    postMessage({ id, result: await operations[op](args) })
  } catch (error) {
    postMessage({ id, error: String(error?.message ?? error) })
  }
}
