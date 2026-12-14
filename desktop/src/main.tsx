import { StrictMode, useEffect, useState } from "react"
import { createRoot } from "react-dom/client"
import { invoke, isTauri } from "@tauri-apps/api/core"
import { open } from "@tauri-apps/plugin-dialog"
import { Button } from "@/components/ui/button"
import { getLocale, languageLabels, strings, type ErrorCode, type Locale } from "./i18n"
import "./style.css"

type Result = { directory: string; versions: string[] }

function App() {
  const [locale, setLocale] = useState<Locale>(() => getLocale(localStorage.getItem("locale")))
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<Result>()
  const [error, setError] = useState<ErrorCode>()
  const t = strings[locale]
  const desktop = isTauri()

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
      setError(undefined)
      const versions = await invoke<string[]>("inspect_installation", { directory })
      setResult({ directory, versions })
    } catch (failure) {
      setResult(undefined)
      setError(typeof failure === "string" && Object.hasOwn(t.errors, failure)
        ? failure as ErrorCode : "unexpected")
    } finally {
      setBusy(false)
    }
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
          <Button onClick={chooseFolder} disabled={!desktop || busy}>{busy ? t.busy : t.select}</Button>
          <div aria-live="polite">
            {error && <p className="mt-4 text-sm text-destructive">{t.errors[error]}</p>}
            {result && <div className="mt-5 rounded-md border border-border p-4 text-sm">
              <p className="font-medium">{t.valid}: {result.versions.join(", ")}</p>
              <p className="mt-1 break-all text-muted-foreground">{result.directory}</p>
            </div>}
          </div>
          <p className="mt-5 text-xs text-muted-foreground">{t.next}</p>
        </section>
      </div>
    </main>
  )
}

createRoot(document.getElementById("root")!).render(<StrictMode><App /></StrictMode>)
