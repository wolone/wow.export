import {
  BufferAttribute, BufferGeometry, ClampToEdgeWrapping, DataTexture, DoubleSide,
  LinearFilter, LinearMipmapLinearFilter, Mesh, MeshBasicMaterial, MeshStandardMaterial,
  RepeatWrapping, SRGBColorSpace,
} from "three"
import type { PreviewMesh } from "./preview-mesh"

export function createModelMesh(mesh: PreviewMesh) {
  const geometry = new BufferGeometry()
  geometry.setAttribute("position", new BufferAttribute(mesh.positions, 3))
  geometry.setAttribute("normal", new BufferAttribute(mesh.normals, 3))
  geometry.setAttribute("uv", new BufferAttribute(mesh.uv, 2))
  geometry.setAttribute("uv1", new BufferAttribute(mesh.uv1, 2))
  geometry.setIndex(new BufferAttribute(mesh.indices, 1))

  const materials: (MeshStandardMaterial | MeshBasicMaterial)[] = [
    new MeshStandardMaterial({ color: 0xe0ab64, roughness: 0.8, side: DoubleSide }),
  ]
  const maps: DataTexture[] = []
  const sources = new Map<number, DataTexture["source"]>()
  const materialKeys = new Map<string, number>()
  for (const group of mesh.groups) {
    let index = 0
    if (group.texture !== null) {
      const key = `${group.texture}:${group.flags}`
      const existing = materialKeys.get(key)
      if (existing !== undefined) index = existing
      else {
        const texture = mesh.textures[group.texture]
        const map = new DataTexture(texture.rgba, texture.width, texture.height)
        const source = sources.get(group.texture)
        if (source) map.source = source
        else sources.set(group.texture, map.source)
        map.colorSpace = SRGBColorSpace
        map.wrapS = group.flags & 1 ? RepeatWrapping : ClampToEdgeWrapping
        map.wrapT = group.flags & 2 ? RepeatWrapping : ClampToEdgeWrapping
        map.channel = group.flags & 16 ? 1 : 0
        map.minFilter = LinearMipmapLinearFilter
        map.magFilter = LinearFilter
        map.generateMipmaps = true
        // Warcraft UVs start at the first decoded image row, as DataTexture does.
        map.flipY = false
        map.needsUpdate = true
        maps.push(map)
        const params = { map, alphaTest: group.flags & 4 ? 128 / 255 : 0, side: DoubleSide }
        index = materials.length
        materials.push(group.flags & 8 ? new MeshBasicMaterial(params)
          : new MeshStandardMaterial({ ...params, roughness: 0.8 }))
        materialKeys.set(key, index)
      }
    }
    geometry.addGroup(group.start, group.count, index)
  }
  const model = new Mesh(geometry, materials)
  return {
    model,
    dispose() {
      geometry.dispose()
      materials.forEach((material) => material.dispose())
      maps.forEach((map) => map.dispose())
    },
  }
}
