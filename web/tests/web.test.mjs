// Reads a fixture page with the built package: scripts/build-web.sh, then
// node --test web/tests/web.test.mjs
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { inflateSync } from 'node:zlib'
import init, { ModelFiles, PageImage, Recognizer } from '../pkg/mojifolia.js'

const pkg = new URL('../pkg/', import.meta.url)
const pages = new URL('../../tests/fixtures/pages/', import.meta.url)

/** The pixels of an 8-bit RGB PNG without interlacing, as a canvas gives them. */
function rgba(png) {
  const [width, height] = [png.readUInt32BE(16), png.readUInt32BE(20)]
  const parts = []
  for (let at = 8; at < png.length; at += 12 + png.readUInt32BE(at)) {
    if (png.toString('latin1', at + 4, at + 8) === 'IDAT') parts.push(png.subarray(at + 8, at + 8 + png.readUInt32BE(at)))
  }
  const raw = inflateSync(Buffer.concat(parts))
  const stride = width * 3
  const rows = Buffer.alloc(stride * height)
  for (let y = 0; y < height; y += 1) {
    const filter = raw[y * (stride + 1)]
    for (let x = 0; x < stride; x += 1) {
      const left = x >= 3 ? rows[y * stride + x - 3] : 0
      const up = y > 0 ? rows[(y - 1) * stride + x] : 0
      const corner = x >= 3 && y > 0 ? rows[(y - 1) * stride + x - 3] : 0
      const [a, b, c] = [Math.abs(up - corner), Math.abs(left - corner), Math.abs(left + up - 2 * corner)]
      const paeth = a <= b && a <= c ? left : b <= c ? up : corner
      const guess = [0, left, up, (left + up) >> 1, paeth][filter]
      rows[y * stride + x] = raw[y * (stride + 1) + 1 + x] + guess
    }
  }
  const data = new Uint8Array(width * height * 4).fill(255)
  for (let i = 0; i < width * height; i += 1) data.set(rows.subarray(i * 3, i * 3 + 3), i * 4)
  return { width, height, data }
}

const read = (path) => readFileSync(new URL(path, pkg))
await init({ module_or_path: read('mojifolia_bg.wasm') })

function load() {
  const files = new ModelFiles()
  for (const path of JSON.parse(read('models/files.json'))) files.add(path, read(`models/${path}`))
  return new Recognizer(read('models/manifest.toml').toString(), files)
}

test('the package reads a page with the models it carries', () => {
  const recognizer = load()
  const { width, height, data } = rgba(readFileSync(new URL('ja.png', pages)))
  const page = JSON.parse(recognizer.recognize(width, height, data, 'ja'))
  assert.equal(page.status, 'ok')
  const lines = page.lines.map((l) => l.text)
  assert.equal(lines.length, 6)
  // Lines without characters that the model confuses.
  for (const text of ['取り扱い説明書', '型番 AB-012 濃度 0.05 %', 'ちょっと待ってください']) assert.ok(lines.includes(text), lines.join('\n'))
  assert.throws(() => recognizer.recognize(width, height, data, 'xx'))
  assert.throws(() => recognizer.recognize(width, height + 1, data, 'ja'))
})

test('a page read in parts is the same page', () => {
  const recognizer = load()
  const { width, height, data } = rgba(readFileSync(new URL('ja.png', pages)))
  const page = new PageImage(width, height, data, 'ja')
  const parts = recognizer.detectionParts(page)
  let found = Array.from({ length: parts }, (_, i) => recognizer.detect(page, i))
  if (found.includes('null')) found = [recognizer.detect(page)]
  const quads = found.flatMap((json) => JSON.parse(json))
  // Two groups, as two workers would read them.
  const lines = [quads.slice(0, 3), quads.slice(3)].flatMap((q) => JSON.parse(recognizer.readLines(page, JSON.stringify(q))))
  assert.equal(recognizer.assemble(page, JSON.stringify(lines)), recognizer.recognize(width, height, data, 'ja'))
})

test('a missing model file is an error', () => {
  assert.throws(() => new Recognizer(read('models/manifest.toml').toString(), new ModelFiles()), /model/i)
})
