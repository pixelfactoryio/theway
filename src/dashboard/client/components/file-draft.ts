import { isolateHistory } from "@codemirror/commands"
import { useQueryClient } from "@tanstack/react-query"
import { useCallback, useEffect, useMemo, useRef } from "react"

import type { WorkflowEdit } from "../../contract"

import { type CodeLanguage, draftState } from "@/components/code-view"
import { failureOf, getJson } from "@/data/api"
import { apiPath, queryKeys, useWrites } from "@/data/queries"
import { type DraftSet, FILE_GONE, type Outcome } from "@/drafts/draft-set"
import { useDrafts } from "@/drafts/use-drafts"
import { type FileBody, FileBodySchema, headerOf } from "@/lib/files"
import { leavesFile } from "@/lib/routes"
import type { HistoryMode } from "@/components/workflow-fields"

/** The number of errors of `text`: the applied check's when it holds that text, else a new check's (0 when it fails). */
async function errorsOf(set: DraftSet, name: string, text: string): Promise<number> {
  const d = set.get(name)
  if (d !== undefined && d.result.text === text && d.checkFailure === null) return d.result.errors.length
  const outcome = await set.runCheck(name, text)
  return outcome.ok ? outcome.errors.length : 0
}

/**
 * A file page's draft: created when the page loads the file, then following a refetch while it equals the file, and
 * flagged deleted when a refetch answers that the file is gone. It checks the draft 400ms after the last edit, saves
 * it, discards it, reloads the file, compares it with the file on disk, writes it over that file (Keep mine), restores
 * a version, and guards leaving the page while the draft differs from the file.
 */
export function useFileDraft({
  kind,
  project,
  name,
  file,
  fetching,
  error,
  language,
  docName,
}: {
  kind: "workflows" | "prompts"
  project: string | null
  name: string
  file: FileBody | undefined
  fetching: boolean
  /** The file query's error: its last data is not taken while it stands. */
  error: Error | null
  language: CodeLanguage
  docName: string
}) {
  const queryClient = useQueryClient()
  const writes = useWrites()
  const path = apiPath.file(kind, project, name)
  // The file's route, once no refetch runs and while the last one did not fail.
  const failed = error !== null
  const files = useMemo(
    () =>
      file === undefined || fetching || failed
        ? []
        : [{ name, text: file.text, version: file.version, errors: file.errors, view: file.view }],
    [file, fetching, failed, name],
  )
  const drafts = useDrafts({
    files,
    stateOf: (_, text) => draftState(text, language, docName),
    put: (_, text, base) => writes.saveFile(kind, project, name, text, base),
    check: async (_, text): Promise<Outcome> => {
      const r = await writes.checkFile(kind, project, name, text)
      return r.status === 200 && r.body !== null
        ? {
            ok: true,
            errors: r.body.errors,
            header: kind === "prompts" ? headerOf(r.body) : null,
            view: r.body.view ?? null,
          }
        : { ok: false, error: failureOf(r) }
    },
    refetch: async () => {
      let fresh: FileBody
      try {
        fresh = await getJson(path, FileBodySchema)
      } catch (e) {
        return e instanceof Error ? e.message : String(e)
      }
      queryClient.setQueryData(queryKeys.file(path), fresh)
      return { text: fresh.text, version: fresh.version, errors: fresh.errors, view: fresh.view }
    },
    errorCount: (n, text) => errorsOf(drafts.set, n, text),
    leaves: (target) => leavesFile({ fileKind: kind, project, name }, target),
    order: [name],
  })
  const { set, save, discard, doDiscard, reload, doReload, keepMine, doKeepMine, openCompare } = drafts
  // A refetch that answers the file is gone keeps the draft, flagged deleted.
  const gone = error?.message === FILE_GONE
  const d = set.get(name)
  const held = d !== undefined
  useEffect(() => {
    if (gone && held) set.markDeleted(name)
  }, [gone, held, set, name])
  // A draft's text is always read with the state's line break: `sliceDoc()`.
  const text = set.text(name)

  /** Writes the version `id` as the file, then reloads it; true once written. */
  const restore = useCallback(
    async (id: string): Promise<boolean> => {
      const loaded = set.get(name)?.loaded
      if (loaded === undefined) return false
      set.update(name, { saveFailure: null })
      const res = await writes.restoreFile(kind, project, name, id, loaded.version)
      if (res.status === 200 && res.body !== null) {
        await doReload(name)
        return true
      }
      set.refused(name, res)
      return false
    },
    [set, writes, kind, project, name, doReload],
  )

  // A workflow's edits run one at a time, each on the text the draft holds when it starts.
  const queue = useRef<Promise<unknown>>(Promise.resolve())
  /**
   * Has the server apply `op` to the workflow's draft: the edited text replaces the draft as one change with its history
   * annotation, and its lines and view are applied with it. An edit the server cannot apply, or whose draft changed
   * while it ran (an Undo), changes nothing; a failed request shows its reason.
   */
  const edit = useCallback(
    (op: WorkflowEdit, mode: HistoryMode = "full"): Promise<boolean> => {
      const run = async (): Promise<boolean> => {
        const before = set.get(name)
        if (before === undefined) return false
        const text = before.store.state.sliceDoc()
        const res = await writes.editWorkflow(project, name, text, op)
        if (res.status !== 200 || res.body === null) {
          set.fail(name, failureOf(res))
          return false
        }
        const now = set.get(name)
        const next = res.body.text
        if (now === undefined || now.store.state.sliceDoc() !== text || next === text) return false
        now.store.dispatch({
          changes: { from: 0, to: now.store.state.doc.length, insert: next },
          annotations: mode === null ? [] : [isolateHistory.of(mode)],
        })
        set.known(name, now.store.state.sliceDoc(), {
          ok: true,
          errors: res.body.errors,
          header: null,
          view: res.body.view,
        })
        return true
      }
      const p = queue.current.then(run, run)
      queue.current = p
      return p
    },
    [set, writes, project, name],
  )

  /** Checks the draft now when no answer holds its text. */
  const flush = useCallback(() => set.flush(name), [set, name])
  /** Checks the draft's text again, as when the prompts it names changed. */
  const recheck = useCallback(() => {
    const now = set.text(name)
    if (now !== null) void set.runCheck(name, now)
  }, [set, name])

  return {
    store: d?.store ?? null,
    loaded: d?.loaded ?? null,
    text,
    dirty: set.isDirty(name),
    /** The lines shown: none after a failed check. */
    errors: d === undefined || d.checkFailure !== null ? [] : d.result.errors,
    /** A workflow's view of the last answer applied: its text's while it is checked, an older text's until then. */
    view: d?.result.view ?? null,
    /** Whether the answer applied holds the draft's text. */
    current: d !== undefined && d.result.text === text,
    edit,
    flush,
    recheck,
    checkFailure: d?.checkFailure ?? null,
    conflict: d?.conflict ?? false,
    /** Keep mine can write: a refused save reported the file's version on disk. */
    canKeepMine: d?.diskVersion != null,
    /** The file is gone from disk: Save writes it again. */
    deleted: d?.deleted ?? false,
    /** Save has something to write: the draft differs from the file, or the file is gone. */
    savable: set.needsSave(name),
    saveFailure: d?.saveFailure ?? null,
    details: d?.details ?? null,
    saved: set.isSaved(name),
    confirm: drafts.confirm,
    setConfirm: drafts.setConfirm,
    /** A save is running. */
    saving: d?.saving ?? false,
    save: (ask: boolean) => save(name, ask),
    discard: () => discard(name),
    doDiscard: () => doDiscard(name),
    reload: () => reload(name),
    doReload: () => doReload(name),
    keepMine: () => keepMine(name),
    doKeepMine: () => doKeepMine(name),
    compare: () => void openCompare(name),
    /** The Compare dialog's text on disk, while it is open. */
    compared: drafts.compare?.text ?? null,
    closeCompare: () => drafts.setCompare(null),
    language,
    docName,
    restore,
  }
}

export type FileDraft = ReturnType<typeof useFileDraft>
