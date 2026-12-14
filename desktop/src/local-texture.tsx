import { useCallback, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button } from "@/components/ui/button"
import { strings, type ErrorCode, type Locale } from "./i18n"

type Props = {
  directory: string
  gameLocale: string
  locale: Locale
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

export default function LocalTexture({ directory, gameLocale, locale, disabled, loading, onLoadingChange }: Props) {
  const [fileId, setFileId] = useState("")
  const [image, setImage] = useState<ImageData>()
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
    setImage(undefined)
    const fileDataId = Number(fileId)
    if (!/^[0-9]+$/.test(fileId) || fileDataId < 1 || fileDataId > 0xffffffff) {
      setError("casc_invalid_id")
      return
    }
    setError(undefined)
    onLoadingChange(true)
    try {
      const packet = await invoke<ArrayBuffer>("preview_local_texture", { directory, fileDataId, gameLocale })
      setImage(unpackTexture(packet))
    } catch (failure) {
      setError(typeof failure === "string" && Object.hasOwn(t.errors, failure) ? failure as ErrorCode : "unexpected")
    } finally {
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
          value={fileId} inputMode="numeric" maxLength={10}
          onChange={(event) => { setFileId(event.target.value); setImage(undefined); setError(undefined) }} />
      </label>
      <Button type="submit">{loading ? t.textureLoading : t.readTexture}</Button>
    </fieldset>
    <div aria-live="polite">
      {error && <p className="mt-3 text-sm text-destructive">{t.errors[error]}</p>}
      {image && <figure className="mt-4">
        <canvas ref={draw} width={image.width} height={image.height} role="img" aria-label={t.texturePreviewLabel}
          className="texture-checkerboard block h-auto max-w-full rounded-md" />
        <figcaption className="mt-1 text-sm text-muted-foreground">#{Number(fileId)} · {image.width} × {image.height}</figcaption>
      </figure>}
    </div>
  </form>
}
