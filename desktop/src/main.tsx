import { StrictMode, Suspense, lazy, useEffect, useMemo, useState } from "react"
import { createRoot } from "react-dom/client"
import { invoke, isTauri } from "@tauri-apps/api/core"
import { open } from "@tauri-apps/plugin-dialog"
import { Button } from "@/components/ui/button"
import { getLocale, languageLabels, strings, type ErrorCode, type Locale } from "./i18n"
import AssetFinder from "./asset-finder"
import LocalTexture from "./local-texture"
import { selectGeosets, unpackPreview, type PreviewMesh } from "./preview-mesh"
import "./style.css"

const ModelPreview = lazy(() => import("./model-preview"))

type Result = { directory: string; versions: string[] }
type Asset = { fileDataId: number; byteLength: number; md5: string }
type ModelProbe = {
  model: Asset
  texture: Asset | null
  textureFileDataId: number | null
  textureError: ErrorCode | null
}

function App() {
  const [locale, setLocale] = useState<Locale>(() => getLocale(localStorage.getItem("locale")))
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<Result>()
  const [error, setError] = useState<ErrorCode>()
  const [fileId, setFileId] = useState("")
  const [gameLocale, setGameLocale] = useState("enUS")
  const [textureChoice, setTextureChoice] = useState<{ fileDataId: number; revision: number }>()
  const [textureBusy, setTextureBusy] = useState(false)
  const [probing, setProbing] = useState(false)
  const [model, setModel] = useState<ModelProbe>()
  const [probeError, setProbeError] = useState<ErrorCode>()
  const [preview, setPreview] = useState<PreviewMesh>()
  const [hiddenGeosets, setHiddenGeosets] = useState<ReadonlySet<number>>(() => new Set())
  const [previewError, setPreviewError] = useState<ErrorCode>()
  const [previewBusy, setPreviewBusy] = useState(false)
  const [exportBusy, setExportBusy] = useState(false)
  const [exportError, setExportError] = useState<ErrorCode>()
  const [exportPath, setExportPath] = useState<string>()
  const t = strings[locale]
  const desktop = isTauri()
  const working = busy || probing || previewBusy || exportBusy || textureBusy
  const geosets = useMemo(() => [...new Set(preview?.groups.map((group) => group.geosetId))]
    .sort((a, b) => a - b), [preview])
  const visibleMesh = useMemo(() => preview && selectGeosets(preview, hiddenGeosets), [preview, hiddenGeosets])
  const textured = visibleMesh?.groups.filter((group) => group.texture !== null).length ?? 0

  useEffect(() => {
    document.documentElement.lang = locale
    localStorage.setItem("locale", locale)
  }, [locale])

  async function chooseFolder() {
    setBusy(true)
    try {
      const directory = await open({ directory: true, multiple: false, title: t.select })
      if (!directory) return
      setResult(undefined)
      setTextureChoice(undefined)
      setError(undefined)
      clearProbe()
      const versions = await invoke<string[]>("inspect_installation", { directory })
      setResult({ directory, versions })
    } catch (failure) {
      setResult(undefined)
      setError(asErrorCode(failure))
    } finally {
      setBusy(false)
    }
  }


  function asErrorCode(failure: unknown): ErrorCode {
    return typeof failure === "string" && Object.hasOwn(t.errors, failure)
      ? failure as ErrorCode : "unexpected"
  }

  function clearProbe() {
    setModel(undefined)
    setProbeError(undefined)
    setPreview(undefined)
    setHiddenGeosets(new Set())
    setPreviewError(undefined)
    setExportError(undefined)
    setExportPath(undefined)
  }

  function readModel(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!result || working) return
    const id = Number(fileId)
    if (!/^[0-9]+$/.test(fileId) || id < 1 || id > 0xffffffff) {
      clearProbe()
      setProbeError("casc_invalid_id")
      return
    }
    void inspectModel(id)
  }

  async function inspectModel(fileDataId: number) {
    if (!result || working) return
    setFileId(String(fileDataId))
    clearProbe()
    setProbing(true)
    try {
      setModel(await invoke<ModelProbe>("inspect_local_model", {
        directory: result.directory, fileDataId, gameLocale,
      }))
    } catch (failure) {
      setProbeError(asErrorCode(failure))
    } finally {
      setProbing(false)
    }
  }

  async function loadPreview() {
    if (!result || !model || working) return
    setPreview(undefined)
    setPreviewError(undefined)
    setPreviewBusy(true)
    try {
      setPreview(unpackPreview(await invoke<ArrayBuffer>("preview_local_model", {
        directory: result.directory, fileDataId: model.model.fileDataId, gameLocale,
      })))
    } catch (failure) {
      setPreviewError(asErrorCode(failure))
    } finally {
      setPreviewBusy(false)
    }
  }

  function changeGeosets(hidden: ReadonlySet<number>) {
    setHiddenGeosets(hidden)
    setExportPath(undefined)
    setExportError(undefined)
  }

  async function exportModel() {
    if (!visibleMesh || !model || working) return
    setExportPath(undefined)
    setExportError(undefined)
    setExportBusy(true)
    try {
      const { encodeGlb } = await import("./export-model")
      const fileDataId = model.model.fileDataId
      const bytes = await encodeGlb(visibleMesh, fileDataId)
      const path = await invoke<string | null>("save_model_glb", bytes, {
        headers: { "x-wow-file-data-id": String(fileDataId) },
      })
      if (path) setExportPath(path)
    } catch (failure) {
      const code = asErrorCode(failure)
      setExportError(code === "unexpected" ? "export_failed" : code)
    } finally {
      setExportBusy(false)
    }
  }

  function asset(label: string, value: Asset) {
    return <p className="mt-2 break-all">
      <strong>{label} #{value.fileDataId}</strong>: {value.byteLength.toLocaleString(locale)} {t.bytes}, MD5 <code>{value.md5}</code>
    </p>
  }

  return (
    <main className="min-h-screen bg-background px-5 py-10 text-foreground sm:px-10">
      <div className="mx-auto max-w-3xl">
        <header className="mb-10 flex items-center justify-between gap-3 border-b border-border pb-5">
          <span className="text-xl font-semibold tracking-tight">wow.export <span className="ml-2 text-xs font-normal text-muted-foreground">PREVIEW</span></span>
          <select
            aria-label={t.language}
            className="h-10 rounded-md border border-border bg-background px-2 text-sm focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
            value={locale}
            onChange={(event) => setLocale(getLocale(event.target.value))}
          >
            {Object.entries(languageLabels).map(([key, label]) => <option key={key} value={key} lang={key}>{label}</option>)}
          </select>
        </header>
        <section className="rounded-xl border border-border bg-card p-6 sm:p-8">
          <h1 className="text-2xl font-semibold">{t.title}</h1>
          <p className="my-4 text-sm text-muted-foreground">{t.intro}</p>
          <Button onClick={chooseFolder} disabled={!desktop || working}>{busy ? t.busy : t.select}</Button>
          <div aria-live="polite">
            {error && <p className="mt-4 text-sm text-destructive">{t.errors[error]}</p>}
            {result && <div className="mt-5 rounded-md border border-border p-4 text-sm">
              <p className="font-medium">{t.valid}: {result.versions.join(", ")}</p>
              <p className="mt-1 break-all text-muted-foreground">{result.directory}</p>
            </div>}
          </div>
          {result && <label className="mt-4 grid w-fit gap-1 text-sm">
            {t.gameLocale}
            <select className="h-10 rounded-md border border-border bg-background px-2"
              disabled={working} value={gameLocale}
              onChange={(event) => { setGameLocale(event.target.value); setTextureChoice(undefined); clearProbe() }}>
              <option value="enUS" lang="en">English (enUS)</option>
              <option value="zhCN" lang="zh-CN">简体中文 (zhCN)</option>
            </select>
          </label>}
          <AssetFinder locale={locale} disabled={!desktop || working}
            directory={result?.directory} gameLocale={gameLocale}
            onSelect={(kind, fileDataId) => {
              if (kind === "model") void inspectModel(fileDataId)
              else setTextureChoice((previous) => ({ fileDataId, revision: (previous?.revision ?? 0) + 1 }))
            }} />
          {result && <form className="mt-7 border-t border-border pt-5" onSubmit={readModel}>
            <h2 className="text-lg font-semibold">{t.probeTitle}</h2>
            <p className="my-3 text-sm text-muted-foreground">{t.probeHint}</p>
            <fieldset className="flex flex-wrap items-end gap-3" disabled={working}>
              <label className="grid gap-1 text-sm">
                {t.fileId}
                <input className="h-10 w-36 rounded-md border border-border bg-background px-2"
                  value={fileId} inputMode="numeric" maxLength={10}
                  onChange={(event) => { setFileId(event.target.value); clearProbe() }} />
              </label>
              <Button type="submit">{probing ? t.probing : t.probe}</Button>
            </fieldset>
            <div aria-live="polite" className="text-sm">
              {probeError && <p className="mt-3 text-destructive">{t.errors[probeError]}</p>}
              {model && <div className="mt-3 rounded-md border border-border p-3">
                {asset(t.model, model.model)}
                {model.texture ? asset(t.texture, model.texture)
                  : model.textureError
                    ? <p className="mt-2 text-destructive">{t.textureUnavailable} #{model.textureFileDataId}: {t.errors[model.textureError]}</p>
                    : <p className="mt-2 text-muted-foreground">{t.noTexture}</p>}
                <div className="mt-3">
                  <Button variant="outline" onClick={loadPreview} disabled={working || !!preview}>
                    {previewBusy ? t.previewLoading : t.showPreview}
                  </Button>
                  {preview && <Button className="ml-2" onClick={exportModel} disabled={working}>
                    {exportBusy ? t.exporting : t.exportGlb}
                  </Button>}
                  {exportError && <p className="mt-2 text-destructive">{t.errors[exportError]}</p>}
                  {exportPath && <p className="mt-2 break-all text-muted-foreground">{t.exportSaved}: {exportPath}</p>}
                  {previewError && <p className="mt-2 text-destructive">{t.errors[previewError]}</p>}
                </div>
              </div>}
            </div>
          </form>}
          {geosets.length > 1 && <details className="mt-4 rounded-md border border-border p-3 text-sm">
            <summary className="cursor-pointer">{t.geosets} ({geosets.length - hiddenGeosets.size}/{geosets.length})</summary>
            <p className="mt-2 text-xs text-muted-foreground">{t.geosetsHelp}</p>
            <fieldset className="mt-2 max-h-44 overflow-y-auto" disabled={exportBusy} aria-label={t.geosets}>
              {geosets.map((id) => {
                const shown = !hiddenGeosets.has(id)
                return <label key={id} className="flex items-center gap-2 py-0.5">
                  <input type="checkbox" checked={shown}
                    disabled={shown && geosets.length - hiddenGeosets.size === 1}
                    onChange={() => {
                      const next = new Set(hiddenGeosets)
                      if (shown) next.add(id)
                      else next.delete(id)
                      changeGeosets(next)
                    }} />
                  {t.geoset} #{id}
                </label>
              })}
            </fieldset>
            <Button className="mt-2" variant="outline" disabled={exportBusy || !hiddenGeosets.size}
              onClick={() => changeGeosets(new Set())}>{t.showAllGeosets}</Button>
          </details>}
          {visibleMesh && <p className="mt-3 text-xs text-muted-foreground">
            {t.texturedSections}: {textured} · {t.fallbackSections}: {visibleMesh.groups.length - textured}
          </p>}
          {visibleMesh && <Suspense fallback={<p className="mt-3 text-sm">{t.previewLoading}</p>}>
            <ModelPreview mesh={visibleMesh} label={t.previewLabel} instructions={t.previewHelp}
              webglError={t.previewWebgl} resetLabel={t.previewReset} />
          </Suspense>}
          {result && <LocalTexture key={JSON.stringify([result.directory, gameLocale, textureChoice?.revision])}
            initialFileId={textureChoice?.fileDataId}
            directory={result.directory} gameLocale={gameLocale} locale={locale}
            disabled={working} loading={textureBusy} onLoadingChange={setTextureBusy} />}
          <p className="mt-5 text-xs text-muted-foreground">{t.next}</p>
        </section>
      </div>
    </main>
  )
}

createRoot(document.getElementById("root")!).render(<StrictMode><App /></StrictMode>)
