import assert from "node:assert/strict"
import { test } from "node:test"
import { selectGeosets, unpackPreview } from "../src/preview-mesh.ts"

test("selects every section with the same geoset ID and compacts geometry", () => {
  const vertexCount = 4
  const groupStart = 20 + vertexCount * 40 + 9 * 2
  const bytes = new ArrayBuffer(groupStart + 3 * 20)
  const view = new DataView(bytes)
  view.setUint32(0, 0x574d5033)
  ;[vertexCount, 9, 3, 0].forEach((value, i) => view.setUint32(4 + i * 4, value, true))
  new Float32Array(bytes, 20, 12).set([0, 0, 0, 2, 0, 0, 0, 3, 0, 100, 0, 0])
  new Float32Array(bytes, 20 + vertexCount * 24, 8).set([0, 0, 1, 0, 0, 1, 1, 1])
  new Uint16Array(bytes, 20 + vertexCount * 40, 9).set([0, 1, 2, 1, 3, 2, 2, 1, 0])
  ;[101, 202, 101].forEach((id, i) => {
    const offset = groupStart + i * 20
    ;[i * 3, 3, 0xffffffff, 0, id].forEach((value, j) => view.setUint32(offset + j * 4, value, true))
  })

  const mesh = unpackPreview(bytes)
  assert.equal(selectGeosets(mesh, new Set()), mesh)
  const selected = selectGeosets(mesh, new Set([202]))
  assert.deepEqual(selected.groups.map(({ start, count, geosetId }) => [start, count, geosetId]),
    [[0, 3, 101], [3, 3, 101]])
  assert.deepEqual([...selected.indices], [0, 1, 2, 2, 1, 0])
  assert.deepEqual([...selected.positions], [0, 0, 0, 2, 0, 0, 0, 3, 0])
  assert.deepEqual([...selected.uv], [0, 0, 1, 0, 0, 1])
  assert.equal(mesh.indices.length, 9)
  view.setUint32(groupStart + 16, 0x10000, true)
  assert.throws(() => unpackPreview(bytes), (error) => error === "preview_bad_response")
})
