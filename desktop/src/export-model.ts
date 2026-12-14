import { GLTFExporter } from "three/addons/exporters/GLTFExporter.js"
import { createModelMesh } from "./model-mesh"
import type { PreviewMesh } from "./preview-mesh"

export async function encodeGlb(mesh: PreviewMesh, fileDataId: number): Promise<ArrayBuffer> {
  const { model, dispose } = createModelMesh(mesh)
  model.name = `wow-model-${fileDataId}`
  try {
    // The shared mesh is untransformed; preview camera framing never affects the export.
    const output = await new GLTFExporter().parseAsync(model, { binary: true, maxTextureSize: 1024 })
    if (!(output instanceof ArrayBuffer)) throw "export_invalid"
    return output
  } finally {
    dispose()
  }
}
