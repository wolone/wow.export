// WMP3 is the bounded binary response of the Rust M2 + SKIN + BLP2 reader.
type Texture = { width: number; height: number; rgba: Uint8Array<ArrayBuffer> }
type Group = { start: number; count: number; texture: number | null; flags: number; geosetId: number }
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
  if (view.byteLength < 20 || view.getUint32(0) !== 0x574d5033) fail()

  const vertices = view.getUint32(4, true)
  const indices = view.getUint32(8, true)
  const groups = view.getUint32(12, true)
  const textures = view.getUint32(16, true)
  const groupStart = 20 + vertices * 40 + indices * 2
  let cursor = groupStart + groups * 20
  if (!vertices || vertices > 65536 || !indices || indices > 3_000_000 || indices % 3 !== 0
    || !groups || groups > 65536 || textures > 32 || cursor > buffer.byteLength
    || buffer.byteLength - cursor > 32 * 1024 * 1024 + textures * 8) fail()

  let covered = 0
  const parsedGroups: Group[] = []
  for (let row = groupStart; row < cursor; row += 20) {
    const start = view.getUint32(row, true)
    const count = view.getUint32(row + 4, true)
    const texture = view.getUint32(row + 8, true)
    const flags = view.getUint32(row + 12, true)
    const geosetId = view.getUint32(row + 16, true)
    if (start !== covered || !count || count % 3 !== 0 || start + count > indices
      || (texture !== 0xffffffff && texture >= textures) || flags > 31 || geosetId > 0xffff) fail()
    covered += count
    parsedGroups.push({ start, count, texture: texture === 0xffffffff ? null : texture, flags, geosetId })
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

  const parsedIndices = new Uint16Array(buffer, 20 + vertices * 40, indices)
  if (parsedIndices.some((index) => index >= vertices)) fail()
  return {
    positions: new Float32Array(buffer, 20, vertices * 3),
    normals: new Float32Array(buffer, 20 + vertices * 12, vertices * 3),
    uv: new Float32Array(buffer, 20 + vertices * 24, vertices * 2),
    uv1: new Float32Array(buffer, 20 + vertices * 32, vertices * 2),
    indices: parsedIndices,
    groups: parsedGroups,
    textures: parsedTextures,
  }
}

// Compact the selected vertex data so preview framing and exported bounds omit hidden parts.
export function selectGeosets(mesh: PreviewMesh, hidden: ReadonlySet<number>): PreviewMesh {
  if (!hidden.size) return mesh
  const visible = mesh.groups.filter((group) => !hidden.has(group.geosetId))
  if (visible.length === mesh.groups.length) return mesh

  const remap = new Int32Array(mesh.positions.length / 3).fill(-1)
  const indices = new Uint16Array(visible.reduce((total, group) => total + group.count, 0))
  const vertices: number[] = []
  let cursor = 0
  const groups = visible.map((group) => {
    const start = cursor
    for (let offset = group.start; offset < group.start + group.count; offset++) {
      const vertex = mesh.indices[offset]
      if (remap[vertex] === -1) {
        remap[vertex] = vertices.length
        vertices.push(vertex)
      }
      indices[cursor++] = remap[vertex]
    }
    return { ...group, start }
  })
  const compact = (source: Float32Array, width: number) => {
    const result = new Float32Array(vertices.length * width)
    vertices.forEach((vertex, i) => {
      for (let offset = 0; offset < width; offset++) result[i * width + offset] = source[vertex * width + offset]
    })
    return result
  }
  return {
    positions: compact(mesh.positions, 3), normals: compact(mesh.normals, 3),
    uv: compact(mesh.uv, 2), uv1: compact(mesh.uv1, 2),
    indices, groups, textures: mesh.textures,
  }
}
