import { useCallback, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button } from "@/components/ui/button"
import { strings, type ErrorCode, type Locale } from "./i18n"

type Props = {
  directory: string
  gameLocale: string
  locale: Locale
  initialFileId?: number
  disabled: boolean
  loading: boolean
  onLoadingChange: (loading: boolean) => void
}

function unpackTexture(packet: ArrayBuffer): ImageData {
  if (packet.byteLength < 8) throw "texture_bad_response"
  const view = new DataView(packet)
  const width = view.getUint32(0, true)
  const height = view.getUint32(4, true)
  if (width < 1 || height < 1 || width > 1024 || height > 1024 || packet.byteLength !== 8 + width * height * 4) {
    throw "texture_bad_response"
  }
  return new ImageData(new Uint8ClampedArray(packet, 8), width, height)
}

export default function LocalTexture({ directory, gameLocale, locale, initialFileId, disabled, loading, onLoadingChange }: Props) {
  const [fileId, setFileId] = useState(initialFileId?.toString() ?? "")
  const [preview, setPreview] = useState<{ packet: ArrayBuffer; image: ImageData }>()
  const [saving, setSaving] = useState(false)
  const [savedPath, setSavedPath] = useState<string>()
  const image = preview?.image
  const [error, setError] = useState<ErrorCode>()
  const t = strings[locale]

  const draw = useCallback((canvas: HTMLCanvasElement | null) => {
    if (!canvas || !image) return
    const context = canvas.getContext("2d")
    if (context) context.putImageData(image, 0, 0)
    else setError("texture_canvas")
  }, [image])

  async function load(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (disabled) return
    setPreview(undefined)
    setSavedPath(undefined)
    const fileDataId = Number(fileId)
    if (!/^[0-9]+$/.test(fileId) || fileDataId < 1 || fileDataId > 0xffffffff) {
      setError("casc_invalid_id")
      return
    }
    setError(undefined)
    onLoadingChange(true)
    try {
      const packet = await invoke<ArrayBuffer>("preview_local_texture", { directory, fileDataId, gameLocale })
      setPreview({ packet, image: unpackTexture(packet) })
    } catch (failure) {
      showError(failure)
    } finally {
      onLoadingChange(false)
    }
  }

  function showError(failure: unknown) {
    setError(typeof failure === "string" && Object.hasOwn(t.errors, failure) ? failure as ErrorCode : "unexpected")
  }

  async function savePng() {
    if (disabled || !preview) return
    setSavedPath(undefined)
    setError(undefined)
    setSaving(true)
    onLoadingChange(true)
    try {
      const path = await invoke<string | null>("save_texture_png", preview.packet, {
        headers: { "x-wow-file-data-id": String(Number(fileId)) },
      })
      if (path) setSavedPath(path)
    } catch (failure) {
      showError(failure)
    } finally {
      setSaving(false)
      onLoadingChange(false)
    }
  }

  return <form className="mt-7 border-t border-border pt-5" onSubmit={load}>
    <h2 className="text-lg font-semibold">{t.textureTitle}</h2>
    <p className="my-3 text-sm text-muted-foreground">{t.textureHint}</p>
    <fieldset className="flex flex-wrap items-end gap-3" disabled={disabled}>
      <label className="grid gap-1 text-sm">
        {t.textureId}
        <input className="h-10 w-36 rounded-md border border-border bg-background px-2"
          value={fileId} inputMode="numeric" maxLength={10} autoFocus={initialFileId !== undefined}
          onChange={(event) => { setFileId(event.target.value); setPreview(undefined); setError(undefined); setSavedPath(undefined) }} />
      </label>
      <Button type="submit">{loading && !saving ? t.textureLoading : t.readTexture}</Button>
      {preview && <Button type="button" variant="outline" onClick={savePng}>
        {saving ? t.textureSaving : t.saveTexturePng}
      </Button>}
    </fieldset>
    <div aria-live="polite">
      {error && <p className="mt-3 text-sm text-destructive">{t.errors[error]}</p>}
      {savedPath && <p className="mt-2 break-all text-sm text-muted-foreground">{t.textureSaved}: {savedPath}</p>}
      {image && <figure className="mt-4">
        <canvas ref={draw} width={image.width} height={image.height} role="img" aria-label={t.texturePreviewLabel}
          className="texture-checkerboard block h-auto max-w-full rounded-md" />
        <figcaption className="mt-1 text-sm text-muted-foreground">#{Number(fileId)} · {image.width} × {image.height}</figcaption>
      </figure>}
    </div>
  </form>
}
