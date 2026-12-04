import type { QueryClient } from "@tanstack/react-query"
import { useQueryClient } from "@tanstack/react-query"
import { useEffect, useState } from "react"

import { apiPath, queryKeys } from "@/data/queries"

/** How long the stream stays in error without reopening before the page says it is disconnected. */
export const DISCONNECTED_AFTER = 3000

/** What the client uses of an `EventSource`. */
export type EventStream = Pick<EventSource, "addEventListener" | "close">

/**
 * Refetches every query on screen but the settings: the dashboard is their only writer and edits them optimistically,
 * so a refetch landing mid-edit could put old settings back.
 */
export function refetchShown(client: QueryClient): Promise<void> {
  const settings = queryKeys.settings()[0]
  return client.invalidateQueries({ predicate: (query) => query.queryKey[0] !== settings })
}

/**
 * Follows the server's changes on `stream` (`GET /api/events`): each `changed`, and each reopen after an error, since
 * events may have been missed while closed, refetches the queries on screen (`refetchShown`); the first open refetches
 * nothing. `disconnected` gets true once the stream has been in error for `after` milliseconds without reopening, and
 * false on the next open. The returned function closes the stream.
 */
export function followChanges(
  client: QueryClient,
  stream: EventStream,
  disconnected: (down: boolean) => void,
  after = DISCONNECTED_AFTER,
): () => void {
  let failed = false
  let timer: ReturnType<typeof setTimeout> | null = null
  const refetch = () => void refetchShown(client)
  stream.addEventListener("changed", refetch)
  stream.addEventListener("open", () => {
    if (timer !== null) clearTimeout(timer)
    timer = null
    if (failed) refetch()
    failed = false
    disconnected(false)
  })
  stream.addEventListener("error", () => {
    failed = true
    timer ??= setTimeout(() => disconnected(true), after)
  })
  return () => {
    if (timer !== null) clearTimeout(timer)
    stream.close()
  }
}

/** Opens the app's one stream of the server's changes, as `followChanges` describes; whether it is disconnected. */
export function useServerChanges(): boolean {
  const client = useQueryClient()
  const [down, setDown] = useState(false)
  useEffect(() => followChanges(client, new EventSource(apiPath.events), setDown), [client])
  return down
}
