import { expect, test } from "bun:test"
import { QueryClient, type QueryKey } from "@tanstack/react-query"
import { type EventStream, followChanges } from "../src/dashboard/client/data/events"
import { apiPath, NO_SETTINGS, queryKeys } from "../src/dashboard/client/data/queries"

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

/** A real query client holding the projects, the workflows, a file and the settings; none of them invalidated. */
function seeded(): QueryClient {
  const client = new QueryClient()
  client.setQueryData(queryKeys.projects(), { projects: [], start: null })
  client.setQueryData(queryKeys.workflows(), { workflows: [] })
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
  queryKeys.workflows(),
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
