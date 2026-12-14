// WMP1 is the bounded binary response of the Rust M2 + SKIN reader.
export type PreviewMesh = {
  positions: Float32Array
  normals: Float32Array
  indices: Uint16Array
}

export function unpackPreview(buffer: ArrayBuffer): PreviewMesh {
  const view = new DataView(buffer)
  if (view.byteLength < 12 || view.getUint32(0) !== 0x574d5031) {
    throw "preview_bad_response"
  }
  const vertices = view.getUint32(4, true)
  const indices = view.getUint32(8, true)
  if (!vertices || vertices > 65536 || !indices || indices > 3_000_000 || indices % 3 !== 0
    || buffer.byteLength !== 12 + vertices * 24 + indices * 2) {
    throw "preview_bad_response"
  }
  return {
    positions: new Float32Array(buffer, 12, vertices * 3),
    normals: new Float32Array(buffer, 12 + vertices * 12, vertices * 3),
    indices: new Uint16Array(buffer, 12 + vertices * 24, indices),
  }
}
