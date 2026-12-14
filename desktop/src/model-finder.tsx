import { useState, type FormEvent } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button } from "@/components/ui/button"
import { strings, type ErrorCode, type Locale } from "./i18n"

type ListInfo = { fileName: string; modelCount: number }
type SearchPage = {
  models: { fileDataId: number; path: string }[]
  hasMore: boolean
}
type Props = {
  locale: Locale
  disabled: boolean
  canRead: boolean
  onSelect: (fileDataId: number) => void
}

export default function ModelFinder({ locale, disabled, canRead, onSelect }: Props) {
  const [list, setList] = useState<ListInfo>()
  const [query, setQuery] = useState("")
  const [page, setPage] = useState<SearchPage>()
  const [error, setError] = useState<ErrorCode>()
  const [pending, setPending] = useState<"import" | "search">()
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
      const selected = await invoke<ListInfo | null>("choose_model_listfile", { dialogTitle: t.listImport })
      if (selected) {
        setList(selected)
        setQuery("")
        setPage(undefined)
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
    try {
      setPage(await invoke<SearchPage>("search_model_listfile", { query }))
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
          {t.listLoaded}: {list.fileName} · {list.modelCount.toLocaleString(locale)} {t.listModels}
        </p>
        <fieldset className="mt-3 flex flex-wrap items-end gap-3" disabled={disabled || !!pending}>
          <label className="grid min-w-0 flex-1 gap-1 text-sm">
            {t.listQuery}
            <input className="h-10 rounded-md border border-border bg-background px-2" value={query}
              maxLength={160} onChange={(event) => {
                setQuery(event.target.value)
                setPage(undefined)
                setError(undefined)
              }} />
          </label>
          <Button type="submit">{pending === "search" ? t.listSearching : t.listSearch}</Button>
        </fieldset>
      </form>}
      <div aria-live="polite" className="mt-3 text-sm">
        {error && <p className="text-destructive">{t.errors[error]}</p>}
        {page && !page.models.length && <p className="text-muted-foreground">{t.listNone}</p>}
        {page && page.models.length > 0 && <>
          {!canRead && <p className="mb-2 text-xs text-muted-foreground">{t.listNeedsClient}</p>}
          <ul className="max-h-52 overflow-auto rounded-md border border-border">
            {page.models.map(({ path, fileDataId }) => <li key={fileDataId}>
              <button type="button" disabled={disabled || !canRead || !!pending}
                className="w-full border-b border-border px-3 py-2 text-left break-all hover:bg-muted focus-visible:bg-muted disabled:opacity-60"
                onClick={() => onSelect(fileDataId)}>
                {path} <span className="text-xs text-muted-foreground">#{fileDataId}</span>
              </button>
            </li>)}
          </ul>
          {page.hasMore && <p className="mt-2 text-xs text-muted-foreground">{t.listMore}</p>}
        </>}
      </div>
    </section>
  )
}
