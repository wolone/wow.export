import { useEffect, useRef, useState } from "react"
import {
  BufferAttribute, BufferGeometry, ClampToEdgeWrapping, Color, DataTexture, DirectionalLight,
  DoubleSide, HemisphereLight, LinearFilter, LinearMipmapLinearFilter, Mesh, MeshBasicMaterial,
  MeshStandardMaterial, PerspectiveCamera, RepeatWrapping, Scene, SRGBColorSpace, Vector3, WebGLRenderer,
} from "three"
import { OrbitControls } from "three/addons/controls/OrbitControls.js"
import { Button } from "@/components/ui/button"
import type { PreviewMesh } from "./preview-mesh"

type Props = {
  mesh: PreviewMesh
  label: string
  instructions: string
  webglError: string
  resetLabel: string
}

export default function ModelPreview({ mesh, label, instructions, webglError, resetLabel }: Props) {
  const surface = useRef<HTMLDivElement>(null)
  const reset = useRef<() => void>(null)
  const [failed, setFailed] = useState(false)

  useEffect(() => {
    const host = surface.current
    if (!host) return
    setFailed(false)

    let renderer: WebGLRenderer
    try {
      renderer = new WebGLRenderer({ antialias: true })
    } catch {
      setFailed(true)
      return
    }
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2))
    const canvas = renderer.domElement
    canvas.className = "block rounded-md focus-visible:outline-2 focus-visible:outline-ring"
    canvas.tabIndex = 0
    host.append(canvas)

    const scene = new Scene()
    scene.background = new Color(0x141923)
    const geometry = new BufferGeometry()
    geometry.setAttribute("position", new BufferAttribute(mesh.positions, 3))
    geometry.setAttribute("normal", new BufferAttribute(mesh.normals, 3))
    geometry.setAttribute("uv", new BufferAttribute(mesh.uv, 2))
    geometry.setAttribute("uv1", new BufferAttribute(mesh.uv1, 2))
    geometry.setIndex(new BufferAttribute(mesh.indices, 1))
    geometry.computeBoundingSphere()

    const materials: (MeshStandardMaterial | MeshBasicMaterial)[] = [
      new MeshStandardMaterial({ color: 0xe0ab64, roughness: 0.8, side: DoubleSide }),
    ]
    const maps: DataTexture[] = []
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
    const center = geometry.boundingSphere!.center
    const radius = geometry.boundingSphere!.radius || 1
    model.scale.setScalar(1 / radius)
    model.position.copy(center).multiplyScalar(-1 / radius)
    scene.add(model)
    scene.add(new HemisphereLight(0xf2eaff, 0x54404e, 1.9))
    const key = new DirectionalLight(0xfff0dc, 2.4)
    key.position.set(2, 4, 3)
    scene.add(key)

    const camera = new PerspectiveCamera(40, 1, 0.01, 150)
    const controls = new OrbitControls(camera, canvas)
    controls.minDistance = 1.25
    controls.maxDistance = 25
    controls.listenToKeyEvents(canvas)
    const direction = new Vector3(1, 0.55, 1.25).normalize()
    const draw = () => renderer.render(scene, camera)

    reset.current = () => {
      controls.target.set(0, 0, 0)
      const halfVertical = camera.fov * Math.PI / 360
      const halfHorizontal = Math.atan(Math.tan(halfVertical) * camera.aspect)
      camera.position.copy(direction).multiplyScalar(1.12 / Math.sin(Math.min(halfVertical, halfHorizontal)))
      controls.update()
      draw()
    }
    let framed = false
    const resize = () => {
      const { clientWidth: width, clientHeight: height } = host
      if (!width || !height) return
      renderer.setSize(width, height)
      camera.aspect = width / height
      camera.updateProjectionMatrix()
      if (!framed) {
        framed = true
        reset.current?.()
      } else draw()
    }
    const lost = () => setFailed(true)
    controls.addEventListener("change", draw)
    canvas.addEventListener("webglcontextlost", lost)
    const observer = new ResizeObserver(resize)
    observer.observe(host)
    resize()

    return () => {
      observer.disconnect()
      reset.current = null
      canvas.removeEventListener("webglcontextlost", lost)
      controls.removeEventListener("change", draw)
      controls.dispose()
      geometry.dispose()
      materials.forEach((material) => material.dispose())
      maps.forEach((map) => map.dispose())
      renderer.dispose()
      renderer.forceContextLoss()
      canvas.remove()
    }
  }, [mesh])

  return <div className="mt-4">
    <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
      <span className="text-xs text-muted-foreground">{instructions}</span>
      <Button variant="outline" onClick={() => reset.current?.()} disabled={failed}>{resetLabel}</Button>
    </div>
    <div ref={surface} role="group" aria-label={label} className="h-72 w-full overflow-hidden rounded-md bg-background" hidden={failed} />
    {failed && <p role="alert" className="text-sm text-destructive">{webglError}</p>}
  </div>
}
