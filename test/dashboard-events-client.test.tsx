import { afterEach, expect, mock, test } from "bun:test"
import { join } from "node:path"
import { QueryClient, QueryClientProvider, type QueryKey } from "@tanstack/react-query"
import { renderToStaticMarkup } from "react-dom/server"
import { Router } from "wouter"
import type { ChangeDetail } from "../src/dashboard/contract"
import { SidebarProvider } from "../src/dashboard/client/components/ui/sidebar"
import { type EventStream, followChanges } from "../src/dashboard/client/data/events"
import { apiPath, NO_SETTINGS, queryKeys } from "../src/dashboard/client/data/queries"

const realFetch = globalThis.fetch

afterEach(() => {
  globalThis.fetch = realFetch
})

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms))

/** A stubbed `EventSource`: `emit` calls the listeners of an event, `closed` says whether it was closed. */
function stream(): EventStream & { emit: (type: string) => void; closed: boolean } {
  const listeners = new Map<string, (() => void)[]>()
  const s = {
    closed: false,
    addEventListener: (type: string, listener: () => void) => {
      listeners.set(type, [...(listeners.get(type) ?? []), listener])
    },
    close: () => {
      s.closed = true
    },
    emit: (type: string) => {
      for (const l of listeners.get(type) ?? []) l()
    },
  }
  return s as unknown as EventStream & { emit: (type: string) => void; closed: boolean }
}

const CHANGE = apiPath.change("-p", "add-a")

/** A real query client holding the projects, a change, a file and the settings; none of them invalidated. */
function seeded(): QueryClient {
  const client = new QueryClient()
  client.setQueryData(queryKeys.projects(), { projects: [], start: null })
  client.setQueryData(queryKeys.change(CHANGE), { id: "add-a" })
  client.setQueryData(queryKeys.file(apiPath.file("prompts", null, "review")), { text: "" })
  client.setQueryData(queryKeys.settings(), NO_SETTINGS)
  return client
}

/** The keys of the queries `client` holds that are invalidated. */
const invalidated = (client: QueryClient): QueryKey[] =>
  client
    .getQueryCache()
    .getAll()
    .filter((q) => q.state.isInvalidated)
    .map((q) => q.queryKey)

const ALL_BUT_SETTINGS = [
  queryKeys.projects(),
  queryKeys.change(CHANGE),
  queryKeys.file(apiPath.file("prompts", null, "review")),
]

test("the first open refetches nothing; changed refetches every query but the settings", () => {
  const client = seeded()
  const s = stream()
  followChanges(client, s, () => undefined)
  s.emit("open")
  expect(invalidated(client)).toEqual([])
  s.emit("changed")
  expect(invalidated(client)).toEqual(ALL_BUT_SETTINGS)
})

test("a reopen after an error refetches every query but the settings; the returned function closes the stream", () => {
  const client = seeded()
  const s = stream()
  const stop = followChanges(client, s, () => undefined)
  s.emit("open")
  s.emit("error")
  expect(invalidated(client)).toEqual([])
  s.emit("open")
  expect(invalidated(client)).toEqual(ALL_BUT_SETTINGS)
  stop()
  expect(s.closed).toBe(true)
})

test("disconnected once in error past the delay without reopening, and no longer on the next open", async () => {
  const s = stream()
  const states: boolean[] = []
  followChanges(new QueryClient(), s, (down) => states.push(down), 20)
  s.emit("open")
  s.emit("error")
  s.emit("error")
  expect(states).toEqual([false])
  await sleep(40)
  expect(states).toEqual([false, true])
  s.emit("open")
  expect(states).toEqual([false, true, false])
  // An error reopened within the delay never says disconnected.
  s.emit("error")
  s.emit("open")
  await sleep(40)
  expect(states).toEqual([false, true, false, false])
})

/** An active change with one Markdown file. */
const DETAIL: ChangeDetail = {
  id: "add-a",
  archived: null,
  ref: null,
  description: "Add a",
  status: "not-started",
  done: 0,
  total: 1,
  issues: [],
  tasks: [{ text: "Write it", done: false }],
  updated: "2026-01-01T00:00:00.000Z",
  folder: "~/.theway/projects/-p/changes/add-a",
  files: [{ name: "spec.md", text: "# Spec of add-a\n", version: "v1" }],
  changeFile: null,
  series: null,
}

// The active change's page stands in as its data: the page itself needs a browser. The same element at the same place
// keeps its state across renders, its drafts included.
mock.module(join(import.meta.dirname, "..", "src", "dashboard", "client", "pages", "change", "active.tsx"), () => ({
  ActiveChange: ({ data }: { data: ChangeDetail }) => <p data-active="">{data.files[0]?.text}</p>,
}))

/** The change page of `-p`'s `add-a`, rendered from `client`'s cache. */
async function changePage(client: QueryClient): Promise<string> {
  const { ChangePage } = await import("../src/dashboard/client/pages/change/change")
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <Router ssrPath="/">
        <SidebarProvider>
          <ChangePage projectKey="-p" id="add-a" />
        </SidebarProvider>
      </Router>
    </QueryClientProvider>,
  )
}

/** Makes every `fetch` answer a 404 `unknown change`. */
function gone(): void {
  globalThis.fetch = (async () =>
    new Response(JSON.stringify({ error: "unknown change" }), {
      status: 404,
      headers: { "Content-Type": "application/json" },
    })) as unknown as typeof fetch
}

test("a loaded change page keeps its data and drafts on screen when a refetch answers 404", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  client.setQueryData(queryKeys.projects(), { projects: [], start: null })
  client.setQueryData(queryKeys.change(CHANGE), DETAIL)
  expect(await changePage(client)).toContain('<p data-active=""># Spec of add-a\n</p>')
  gone()
  await client.refetchQueries({ queryKey: queryKeys.change(CHANGE) })
  const state = client.getQueryState(queryKeys.change(CHANGE))
  expect([state?.status, state?.data]).toEqual(["error", DETAIL])
  expect(await changePage(client)).toContain('<p data-active=""># Spec of add-a\n</p>')
})

test("a change that fails its first load shows the unknown page", async () => {
  // A page mounted on an errored query would fetch again first; the page here was on screen when it failed.
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, retryOnMount: false } } })
  client.setQueryData(queryKeys.projects(), { projects: [], start: null })
  await client.prefetchQuery({
    queryKey: queryKeys.change(CHANGE),
    queryFn: () => Promise.reject(new Error("unknown change")),
  })
  const html = await changePage(client)
  expect(html).not.toContain("data-active")
  expect(html).toContain("No change")
})
