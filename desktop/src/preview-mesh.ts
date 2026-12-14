// WMP2 is the bounded binary response of the Rust M2 + SKIN + BLP2 reader.
type Texture = { width: number; height: number; rgba: Uint8Array<ArrayBuffer> }
type Group = { start: number; count: number; texture: number | null; flags: number }
export type PreviewMesh = {
  positions: Float32Array
  normals: Float32Array
  uv: Float32Array
  uv1: Float32Array
  indices: Uint16Array
  groups: Group[]
  textures: Texture[]
}

export function unpackPreview(buffer: ArrayBuffer): PreviewMesh {
  const fail = (): never => { throw "preview_bad_response" }
  const view = new DataView(buffer)
  if (view.byteLength < 20 || view.getUint32(0) !== 0x574d5032) fail()

  const vertices = view.getUint32(4, true)
  const indices = view.getUint32(8, true)
  const groups = view.getUint32(12, true)
  const textures = view.getUint32(16, true)
  const groupStart = 20 + vertices * 40 + indices * 2
  let cursor = groupStart + groups * 16
  if (!vertices || vertices > 65536 || !indices || indices > 3_000_000 || indices % 3 !== 0
    || !groups || groups > 65536 || textures > 32 || cursor > buffer.byteLength
    || buffer.byteLength - cursor > 32 * 1024 * 1024 + textures * 8) fail()

  let covered = 0
  const parsedGroups: Group[] = []
  for (let row = groupStart; row < cursor; row += 16) {
    const start = view.getUint32(row, true)
    const count = view.getUint32(row + 4, true)
    const texture = view.getUint32(row + 8, true)
    const flags = view.getUint32(row + 12, true)
    if (start !== covered || !count || count % 3 !== 0 || start + count > indices
      || (texture !== 0xffffffff && texture >= textures) || flags > 31) fail()
    covered += count
    parsedGroups.push({ start, count, texture: texture === 0xffffffff ? null : texture, flags })
  }
  if (covered !== indices) fail()

  const parsedTextures: Texture[] = []
  for (let i = 0; i < textures; i++) {
    if (cursor + 8 > buffer.byteLength) fail()
    const width = view.getUint32(cursor, true)
    const height = view.getUint32(cursor + 4, true)
    const length = width * height * 4
    cursor += 8
    if (!width || !height || width > 1024 || height > 1024 || cursor + length > buffer.byteLength) fail()
    parsedTextures.push({ width, height, rgba: new Uint8Array(buffer, cursor, length) })
    cursor += length
  }
  if (cursor !== buffer.byteLength) fail()

  return {
    positions: new Float32Array(buffer, 20, vertices * 3),
    normals: new Float32Array(buffer, 20 + vertices * 12, vertices * 3),
    uv: new Float32Array(buffer, 20 + vertices * 24, vertices * 2),
    uv1: new Float32Array(buffer, 20 + vertices * 32, vertices * 2),
    indices: new Uint16Array(buffer, 20 + vertices * 40, indices),
    groups: parsedGroups,
    textures: parsedTextures,
  }
}
