import { useState, type FormEvent } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button } from "@/components/ui/button"
import { strings, type ErrorCode, type Locale } from "./i18n"

type AssetKind = "model" | "texture"
type ListInfo = { fileName: string; modelCount: number; textureCount: number }
type SearchPage = {
  assets: { fileDataId: number; path: string }[]
  hasMore: boolean
}
type Availability = "indexed" | "not_local" | "not_in_root"
type AvailabilityRow = { fileDataId: number; status: Availability }
type Props = {
  locale: Locale
  disabled: boolean
  directory?: string
  gameLocale: string
  onSelect: (kind: AssetKind, fileDataId: number) => void
}

export default function AssetFinder({ locale, disabled, directory, gameLocale, onSelect }: Props) {
  const [list, setList] = useState<ListInfo>()
  const [kind, setKind] = useState<AssetKind>("model")
  const [query, setQuery] = useState("")
  const [page, setPage] = useState<SearchPage>()
  const [error, setError] = useState<ErrorCode>()
  const [pending, setPending] = useState<"import" | "search" | "availability">()
  const [checked, setChecked] = useState<{
    directory: string
    gameLocale: string
    statuses: Map<number, Availability>
  }>()
  const currentStatuses = checked?.directory === directory && checked?.gameLocale === gameLocale
    ? checked?.statuses : undefined
  const t = strings[locale]

  function fail(reason: unknown) {
    setError(typeof reason === "string" && Object.hasOwn(t.errors, reason)
      ? reason as ErrorCode : "unexpected")
  }

  async function importList() {
    if (disabled || pending) return
    setPending("import")
    setError(undefined)
    try {
      const selected = await invoke<ListInfo | null>("choose_asset_listfile", { dialogTitle: t.listImport })
      if (selected) {
        setList(selected)
        setKind(selected.modelCount ? "model" : "texture")
        setQuery("")
        setPage(undefined)
        setChecked(undefined)
      }
    } catch (failure) {
      fail(failure)
    } finally {
      setPending(undefined)
    }
  }

  async function search(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!list || disabled || pending) return
    setPending("search")
    setError(undefined)
    setPage(undefined)
    setChecked(undefined)
    try {
      setPage(await invoke<SearchPage>("search_asset_listfile", { query, kind }))
    } catch (failure) {
      fail(failure)
    } finally {
      setPending(undefined)
    }
  }

  async function checkLocal() {
    if (!directory || !page?.assets.length || disabled || pending) return
    setPending("availability")
    setError(undefined)
    setChecked(undefined)
    try {
      const rows = await invoke<AvailabilityRow[]>("check_model_availability", {
        directory, gameLocale, fileDataIds: page.assets.map(({ fileDataId }) => fileDataId),
      })
      setChecked({ directory, gameLocale, statuses: new Map(rows.map(row => [row.fileDataId, row.status])) })
    } catch (failure) {
      fail(failure)
    } finally {
      setPending(undefined)
    }
  }

  return (
    <section className="mt-7 border-t border-border pt-5" aria-labelledby="listfile-title">
      <h2 id="listfile-title" className="text-lg font-semibold">{t.listTitle}</h2>
      <p className="my-3 text-sm text-muted-foreground">{t.listHint}</p>
      <Button variant="outline" disabled={disabled || !!pending} onClick={importList}>
        {pending === "import" ? t.listLoading : t.listImport}
      </Button>
      {list && <form onSubmit={search} className="mt-3">
        <p className="break-all text-xs text-muted-foreground">
          {t.listLoaded}: {list.fileName} · {list.modelCount.toLocaleString(locale)} {t.listModels} · {list.textureCount.toLocaleString(locale)} {t.listTextures}
        </p>
        <fieldset className="mt-3 flex flex-wrap items-end gap-3" disabled={disabled || !!pending}>
          <label className="grid gap-1 text-sm">
            {t.listKind}
            <select className="h-10 rounded-md border border-border bg-background px-2" value={kind}
              onChange={(event) => {
                setKind(event.target.value === "texture" ? "texture" : "model")
                setPage(undefined)
                setChecked(undefined)
                setError(undefined)
              }}>
              <option value="model">{t.listKindModel}</option>
              <option value="texture">{t.listKindTexture}</option>
            </select>
          </label>
          <label className="grid min-w-0 flex-1 gap-1 text-sm">
            {t.listQuery}
            <input className="h-10 rounded-md border border-border bg-background px-2" value={query}
              maxLength={160} onChange={(event) => {
                setQuery(event.target.value)
                setPage(undefined)
                setChecked(undefined)
                setError(undefined)
              }} />
          </label>
          <Button type="submit">{pending === "search" ? t.listSearching : t.listSearch}</Button>
        </fieldset>
      </form>}
      <div aria-live="polite" className="mt-3 text-sm">
        {error && <p className="text-destructive">{t.errors[error]}</p>}
        {page && !page.assets.length && <p className="text-muted-foreground">{t.listNone}</p>}
        {page && page.assets.length > 0 && <>
          {directory ? <div className="mb-3 flex flex-wrap items-center gap-2">
            <Button variant="outline" disabled={disabled || !!pending} onClick={checkLocal}>
              {pending === "availability" ? t.listCheckingLocal : t.listCheckLocal}
            </Button>
            <p className="text-xs text-muted-foreground">{t.listLocalHint}</p>
          </div> : <p className="mb-2 text-xs text-muted-foreground">{t.listNeedsClient}</p>}
          <ul className="max-h-52 overflow-auto rounded-md border border-border">
            {page.assets.map(({ path, fileDataId }) => {
              const state = currentStatuses?.get(fileDataId)
              const label = state === "indexed" ? t.listIndexed : state === "not_local" ? t.listNotLocal
                : state === "not_in_root" ? t.listNotInRoot : undefined
              return <li key={fileDataId}>
                <button type="button" disabled={disabled || !directory || !!pending}
                  className="w-full border-b border-border px-3 py-2 text-left break-all hover:bg-muted focus-visible:bg-muted disabled:opacity-60"
                  onClick={() => onSelect(kind, fileDataId)}>
                  {path} <span className="text-xs text-muted-foreground">#{fileDataId}</span>
                  {label && <span className="ml-2 rounded-sm border border-border bg-muted px-1.5 py-0.5 text-xs">
                    {label}
                  </span>}
                </button>
              </li>
            })}
          </ul>
          {page.hasMore && <p className="mt-2 text-xs text-muted-foreground">{t.listMore}</p>}
        </>}
      </div>
    </section>
  )
}
