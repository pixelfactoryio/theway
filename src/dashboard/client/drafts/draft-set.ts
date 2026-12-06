import { isolateHistory } from "@codemirror/commands"
import { diff } from "@codemirror/merge"
import { type EditorState, Text, type TransactionSpec } from "@codemirror/state"

import { failureOf, type Sent } from "@/data/api"
import { DraftStore } from "@/drafts/draft-store"
import { type CheckResult, type FileError, type HeaderFields, lineSeparatorOf, type WorkflowView } from "@/lib/files"

/**
 * A check's answer: the lines of the text, for a prompt its header fields, for a workflow its view; or why the check
 * could not run.
 */
export type Outcome =
  | { ok: true; errors: FileError[]; header: HeaderFields | null; view: WorkflowView | null }
  | { ok: false; error: string }

/** A file as the page loaded it, or last saved it. */
export type Loaded = { text: string; version: string }

/** A file of the route as `sync` takes it: its text, its version and, when the route checks it, its lines and view. */
export type SyncedFile = Loaded & { name: string; errors?: FileError[]; view?: WorkflowView }

/** One file's draft: its state, what was loaded, its save's outcome and, when the set checks, its check's. */
export type Draft = {
  name: string
  store: DraftStore
  loaded: Loaded
  /** The lines of the loaded text: shown again by Discard. */
  loadedResult: CheckResult
  /** A save was refused as a change on disk. */
  conflict: boolean
  /** The file's version on disk from the last refused save, the base Keep mine saves against. */
  diskVersion: string | null
  /** The file is gone from disk: Save writes it again, with no base. */
  deleted: boolean
  /** The file as the route last gave it while the draft had edits: taken once the draft has none. */
  disk: SyncedFile | null
  /** Why the last save or reload failed, other than a conflict. */
  saveFailure: string | null
  /** The document as last saved: "Saved" shows while the draft still holds it. */
  savedDoc: Text | null
  saving: boolean
  /** Counts the states taken by Discard and Reload, after which the task rows get new ids. */
  epoch: number
  /** The last check answer applied: the text it checked and its lines. */
  result: CheckResult
  /** Why the last check could not run. */
  checkFailure: string | null
  /** A prompt's header fields from the last applied check, while the draft differs from the file. */
  details: HeaderFields | null
}

export type DraftSetOptions = {
  /** A new state of `text` for the file `name`, with an empty undo history. */
  stateOf: (name: string, text: string) => EditorState
  /** Writes the file `name` against its version `base` (`null`: the file is absent, and is created). */
  put: (name: string, text: string, base: string | null) => Promise<Sent<{ version: string }>>
  /** Checks a text of the file `name`; without it, the set checks nothing. */
  check?: (name: string, text: string) => Promise<Outcome>
  /** How long after the last edit a draft is checked, in milliseconds. */
  checkDelay?: number
}

const linesOf = (text: string, errors: FileError[] = [], view: WorkflowView | null = null): CheckResult => ({
  text,
  errors,
  header: null,
  view,
})

/** Whether two answers give the same lines and view. */
const sameResult = (a: CheckResult, b: CheckResult): boolean =>
  JSON.stringify([a.errors, a.view]) === JSON.stringify([b.errors, b.view])

/** How many answers each draft keeps by text, so Undo and Redo show a text's answer without a new check. */
const KEPT = 100

/** The user event of a clean draft following its file's new text on disk: not an input, so no edit joins it. */
export const FOLLOW_EVENT = "follow.disk"

/** The error of a write or read of a file that is gone. */
export const FILE_GONE = "unknown file"

/** The error of a write refused because the file is not the version it was based on. */
const FILE_CHANGED = "changed on disk"

/**
 * The transaction that takes a draft's state to `text`, the file's new text on disk, as the changes between the two
 * (`diff` of `@codemirror/merge`), one undo event of its own; `null` when it cannot be one: the line separator of
 * `text` is not the state's (fixed when the state is made), or the changes would not give `text` back. A text with no
 * line break (an emptied file) has no separator of its own, and keeps the state's.
 */
export function followSpec(state: EditorState, text: string): TransactionSpec | null {
  if (text.includes("\n") && lineSeparatorOf(text) !== state.lineBreak) return null
  // A line break is one position whatever the separator: both sides are diffed with "\n" breaks, the draft's read in
  // those positions, not as its text (`sliceDoc()`).
  const next = text.replaceAll("\r\n", "\n")
  const spec: TransactionSpec = {
    changes: diff(state.doc.sliceString(0, state.doc.length, "\n"), next).map((c) => ({
      from: c.fromA,
      to: c.toA,
      insert: Text.of(next.slice(c.fromB, c.toB).split("\n")),
    })),
    userEvent: FOLLOW_EVENT,
    annotations: isolateHistory.of("full"),
  }
  return state.update(spec).state.sliceDoc() === text ? spec : null
}

/**
 * The drafts of a page, one per file, each a CodeMirror state kept while the page is open. A draft is replaced only by
 * its own Discard or Reload; a refetch while it equals its file moves it to the new text as one edit Undo takes back,
 * and a refetch that came while it had edits is taken once it has none (Undo, Discard).
 * With `check`, a draft is checked `checkDelay` ms after its last edit, and only an answer for the text it still holds
 * is applied.
 */
export class DraftSet {
  private readonly drafts = new Map<string, Draft>()
  /** Bumped on every change, for `useSyncExternalStore`. */
  private version = 0
  private readonly listeners = new Set<() => void>()
  private readonly checkDelay: number
  /** The pending check of each draft, with the text it will check. */
  private readonly timers = new Map<string, { text: string; id: ReturnType<typeof setTimeout> }>()
  /** The checks in flight, by draft, then by text. */
  private readonly inFlight = new Map<string, Map<string, Promise<Outcome>>>()
  /** The text each draft held when `edited` last saw it. */
  private readonly seen = new Map<string, string>()
  /** The answers of each draft's recent texts, oldest first. */
  private readonly answers = new Map<string, Map<string, Outcome>>()

  constructor(private readonly options: DraftSetOptions) {
    this.checkDelay = options.checkDelay ?? 400
  }

  subscribe = (l: () => void): (() => void) => {
    this.listeners.add(l)
    return () => this.listeners.delete(l)
  }

  getVersion = (): number => this.version

  private emit(): void {
    this.version += 1
    for (const l of this.listeners) l()
  }

  /**
   * Takes the route's files: a new draft for a file not held, and a refetched text, version and lines for a draft that
   * equals its file, its text followed as one undoable edit (`follow`). A draft that differs from its file ignores the
   * refetch, which is held (`disk`) until the draft has no edits. A refetch of the loaded text and version is taken as
   * `refresh` says. A draft flagged deleted whose file is listed again is no longer deleted, and no
   * longer shows why its save failed.
   */
  sync(files: readonly SyncedFile[]): void {
    let changed = false
    for (const f of files) {
      const d = this.drafts.get(f.name)
      if (d === undefined) {
        const store = new DraftStore(this.options.stateOf(f.name, f.text))
        store.subscribe(() => this.changed(f.name))
        const lines = linesOf(f.text, f.errors, f.view)
        this.drafts.set(f.name, {
          name: f.name,
          store,
          loaded: { text: f.text, version: f.version },
          loadedResult: lines,
          conflict: false,
          diskVersion: null,
          deleted: false,
          disk: null,
          saveFailure: null,
          savedDoc: null,
          saving: false,
          epoch: 0,
          result: lines,
          checkFailure: null,
          details: null,
        })
        changed = true
      } else {
        if (d.deleted) {
          d.deleted = false
          d.saveFailure = null
          changed = true
        }
        if (d.loaded.text === f.text && d.loaded.version === f.version) {
          d.disk = null
          if (this.refresh(d, f)) changed = true
        } else if (this.isDirty(f.name)) d.disk = f
        else {
          this.take(d, f)
          changed = true
        }
      }
    }
    if (changed) this.emit()
  }

  /**
   * Takes a refetch of the loaded text and version, which follows a change on disk that may be the lock file's: the
   * answers kept by text are dropped, a draft with edits is checked again, its text untouched, whether or not the
   * loaded lines changed (its edits may name a repository the saved text does not), and a draft with no edits takes
   * the route's lines and view when they differ from the loaded ones. True when the loaded lines or view changed.
   */
  private refresh(d: Draft, f: SyncedFile): boolean {
    if (f.errors === undefined) return false
    this.answers.delete(d.name)
    if (this.isDirty(d.name) && this.options.check !== undefined) void this.runCheck(d.name, d.store.state.sliceDoc())
    const lines = linesOf(f.text, f.errors, f.view)
    if (sameResult(d.loadedResult, lines)) return false
    d.loadedResult = lines
    if (!this.isDirty(d.name)) {
      d.result = lines
      d.checkFailure = null
    }
    return true
  }

  /**
   * Moves a draft with no edits to its file as the route gave it: the loaded text, version and lines, the text followed
   * as one undoable edit. Nothing of an earlier refused save is left to show.
   */
  private take(d: Draft, f: SyncedFile): void {
    const lines = linesOf(f.text, f.errors, f.view)
    d.loaded = { text: f.text, version: f.version }
    d.loadedResult = lines
    d.result = lines
    d.checkFailure = null
    d.details = null
    d.disk = null
    d.conflict = false
    d.diskVersion = null
    d.saveFailure = null
    this.follow(d, f.text)
  }

  /**
   * A draft's state changed. One that has no edits left (an Undo) takes the file it held back, after the transaction
   * that brought it there: a view cannot be dispatched to while it updates.
   */
  private changed(name: string): void {
    this.emit()
    const d = this.drafts.get(name)
    if (d === undefined || d.disk === null || this.isDirty(name)) return
    queueMicrotask(() => {
      const now = this.drafts.get(name)
      if (now === undefined || now.disk === null || this.isDirty(name)) return
      this.take(now, now.disk)
      this.emit()
    })
  }

  /**
   * Moves a clean draft to its file's new `text`: one transaction of the changes, isolated in the undo history, through
   * the mounted view when there is one; a new state instead when the line separator changed.
   */
  private follow(d: Draft, text: string): void {
    const state = d.store.state
    if (state.sliceDoc() === text) return
    const spec = followSpec(state, text)
    if (spec === null) d.store.replace(this.options.stateOf(d.name, text))
    else d.store.dispatch(spec)
  }

  /** Flags the draft `name` as gone from disk: its file was deleted or renamed. */
  markDeleted(name: string): void {
    const d = this.drafts.get(name)
    if (d === undefined || d.deleted) return
    d.deleted = true
    d.conflict = false
    d.diskVersion = null
    d.disk = null
    this.emit()
  }

  get(name: string): Draft | undefined {
    return this.drafts.get(name)
  }

  /** The names of the drafts, in the order they were added. */
  names(): string[] {
    return [...this.drafts.keys()]
  }

  /**
   * The route's file names `listed`, with every draft flagged deleted that it no longer lists put back at its place:
   * after the nearest draft added before it that the result holds, else first.
   */
  order(listed: readonly string[]): string[] {
    const out = [...listed]
    const all = this.names()
    all.forEach((name, i) => {
      if (out.includes(name) || this.drafts.get(name)?.deleted !== true) return
      let at = 0
      for (let j = i - 1; j >= 0; j--) {
        const k = out.indexOf(all[j] as string)
        if (k >= 0) {
          at = k + 1
          break
        }
      }
      out.splice(at, 0, name)
    })
    return out
  }

  /** The draft's text: `state.sliceDoc()`, the text with the file's line endings. */
  text(name: string): string | null {
    return this.drafts.get(name)?.store.state.sliceDoc() ?? null
  }

  isDirty(name: string): boolean {
    const d = this.drafts.get(name)
    return d !== undefined && d.store.state.sliceDoc() !== d.loaded.text
  }

  anyDirty(): boolean {
    return this.names().some((n) => this.isDirty(n))
  }

  /** Whether Save has something to write: the draft differs from its file, or its file is gone from disk. */
  needsSave(name: string): boolean {
    return this.isDirty(name) || this.drafts.get(name)?.deleted === true
  }

  /**
   * Whether a Save of several files writes `name` while the file `shown` is on screen: it has unsaved edits, or, when
   * it is gone from disk, it is the one shown. A file deleted on disk is written again only from its own tab, where its
   * strip says so, with or without edits.
   */
  due(name: string, shown: string): boolean {
    return this.drafts.get(name)?.deleted === true ? name === shown : this.isDirty(name)
  }

  /** Whether the draft holds edits that a save from the file `shown` leaves unwritten: its file is gone from disk. */
  held(name: string, shown: string): boolean {
    return this.isDirty(name) && !this.due(name, shown)
  }

  /** "Saved": the draft holds the document of its last save. */
  isSaved(name: string): boolean {
    const d = this.drafts.get(name)
    return d !== undefined && d.savedDoc !== null && d.store.state.doc === d.savedDoc
  }

  /** Sets fields of a draft and tells the listeners. */
  update(name: string, patch: Partial<Pick<Draft, "conflict" | "saveFailure">>): void {
    const d = this.drafts.get(name)
    if (d === undefined) return
    Object.assign(d, patch)
    this.emit()
  }

  /** The current check of the draft holds its text, and ran. */
  private checked(d: Draft, text: string): boolean {
    return d.result.text === text && d.checkFailure === null
  }

  private clearTimer(name: string): void {
    const t = this.timers.get(name)
    if (t === undefined) return
    clearTimeout(t.id)
    this.timers.delete(name)
  }

  /**
   * Takes the draft's current text: a draft equal to its file drops the check's header fields, and a text not yet
   * checked is checked `checkDelay` ms after its last edit. The page calls it on every change of the draft.
   */
  edited(name: string): void {
    const d = this.drafts.get(name)
    if (d === undefined || this.options.check === undefined) return
    const text = d.store.state.sliceDoc()
    if (this.seen.get(name) === text) return
    this.seen.set(name, text)
    if (text === d.loaded.text && d.details !== null) {
      d.details = null
      this.emit()
    }
    this.clearTimer(name)
    if (this.checked(d, text)) return
    const kept = this.answers.get(name)?.get(text)
    if (kept !== undefined) {
      this.apply(name, text, kept)
      return
    }
    const id = setTimeout(() => {
      this.timers.delete(name)
      const now = this.drafts.get(name)
      if (now !== undefined && !this.checked(now, text)) void this.runCheck(name, text)
    }, this.checkDelay)
    this.timers.set(name, { text, id })
  }

  /** The check of `text` for the draft `name`: the one in flight for that text, else a new one. */
  runCheck(name: string, text: string): Promise<Outcome> {
    const check = this.options.check
    if (check === undefined) return Promise.resolve({ ok: true, errors: [], header: null, view: null })
    let running = this.inFlight.get(name)
    if (running === undefined) {
      running = new Map()
      this.inFlight.set(name, running)
    }
    const known = running.get(text)
    if (known !== undefined) return known
    const p = check(name, text).catch((e: unknown): Outcome => ({ ok: false, error: String(e) }))
    running.set(text, p)
    void p.then((outcome) => {
      running.delete(text)
      this.keep(name, text, outcome)
      this.apply(name, text, outcome)
    })
    return p
  }

  /** Keeps a text's answer, dropping the oldest past `KEPT`; a failed check is not kept. */
  private keep(name: string, text: string, outcome: Outcome): void {
    if (!outcome.ok) return
    let kept = this.answers.get(name)
    if (kept === undefined) {
      kept = new Map()
      this.answers.set(name, kept)
    }
    kept.delete(text)
    kept.set(text, outcome)
    if (kept.size > KEPT) kept.delete(kept.keys().next().value as string)
  }

  /**
   * Takes an answer for `text` that the server gave without a check (an edit's): kept, and applied while the draft
   * holds `text`.
   */
  known(name: string, text: string, outcome: Outcome): void {
    this.keep(name, text, outcome)
    this.apply(name, text, outcome)
  }

  /** Checks the draft's text now when no answer holds it, instead of after the delay. */
  flush(name: string): void {
    const d = this.drafts.get(name)
    if (d === undefined || this.options.check === undefined) return
    const text = d.store.state.sliceDoc()
    if (this.checked(d, text)) return
    this.clearTimer(name)
    void this.runCheck(name, text)
  }

  /** Applies a check answer only while the draft still holds the text it checked. */
  private apply(name: string, checked: string, outcome: Outcome): void {
    const d = this.drafts.get(name)
    if (d === undefined || d.store.state.sliceDoc() !== checked) return
    if (!outcome.ok) d.checkFailure = outcome.error
    else {
      d.result = { text: checked, errors: outcome.errors, header: outcome.header, view: outcome.view }
      d.checkFailure = null
      d.details = checked !== d.loaded.text ? outcome.header : null
    }
    this.emit()
  }

  /**
   * Writes the draft against its loaded version, or with no base when its file is gone from disk, one save at a time;
   * true once written.
   */
  save(name: string): Promise<boolean> {
    const d = this.drafts.get(name)
    if (d === undefined) return Promise.resolve(false)
    return this.write(d, d.deleted ? null : d.loaded.version)
  }

  /** Keep mine: writes the draft over the file's version on disk that the refused save reported. */
  saveOver(name: string): Promise<boolean> {
    const d = this.drafts.get(name)
    if (d === undefined || d.diskVersion === null) return Promise.resolve(false)
    return this.write(d, d.diskVersion)
  }

  /**
   * Writes the draft against `base`, one save at a time; true once written. The loaded lines become the check's for the
   * saved text when it is known, else none. A refusal is taken as `refused` says.
   */
  private async write(d: Draft, base: string | null): Promise<boolean> {
    if (d.saving) return false
    const state = d.store.state
    const text = state.sliceDoc()
    d.saving = true
    d.saveFailure = null
    this.emit()
    const res = await this.options.put(d.name, text, base)
    d.saving = false
    if (res.status === 200 && res.body !== null) {
      d.loaded = { text, version: res.body.version }
      d.loadedResult = this.checked(d, text) ? d.result : linesOf(text)
      d.conflict = false
      d.diskVersion = null
      d.deleted = false
      d.disk = null
      d.savedDoc = state.doc
      if (d.store.state.sliceDoc() === text) d.details = null
      this.emit()
      return true
    }
    this.refused(d.name, res)
    return false
  }

  /**
   * Takes a refused write of the file `name`: a 409 with the file's version is a conflict, keeping that version; a 409
   * `changed on disk` whose file is absent, or a 404 `unknown file`, flags the draft deleted; any other answer, such as
   * a 409 `file exists` over something that cannot be read as a file, is a save failure.
   */
  refused(name: string, res: Sent<unknown>): void {
    const d = this.drafts.get(name)
    if (d === undefined) return
    const absent = res.status === 409 && res.error === FILE_CHANGED && res.diskVersion === null
    if (absent || (res.status === 404 && res.error === FILE_GONE)) {
      d.deleted = true
      d.conflict = false
      d.diskVersion = null
    } else if (res.status === 409 && res.diskVersion !== null) {
      d.conflict = true
      d.diskVersion = res.diskVersion ?? null
    } else d.saveFailure = failureOf(res)
    this.emit()
  }

  /** Puts a new state of `text` in the draft: an empty undo history, and the loaded lines shown again. */
  private reset(d: Draft, text: string): void {
    this.clearTimer(d.name)
    d.epoch += 1
    d.savedDoc = null
    d.result = d.loadedResult
    d.checkFailure = null
    d.details = null
    d.store.replace(this.options.stateOf(d.name, text))
  }

  /**
   * Drops the draft's edits, with an empty undo history: the file as the route last gave it when it changed while the
   * draft had edits, else the loaded text. No conflict is left: there is no edit to keep. A draft whose file is gone
   * from disk is removed whole: nothing is left to show.
   */
  discard(name: string): void {
    const d = this.drafts.get(name)
    if (d === undefined) return
    if (d.deleted) {
      this.clearTimer(name)
      this.drafts.delete(name)
      this.seen.delete(name)
      this.answers.delete(name)
      this.emit()
      return
    }
    if (d.disk !== null) {
      d.loaded = { text: d.disk.text, version: d.disk.version }
      d.loadedResult = linesOf(d.disk.text, d.disk.errors, d.disk.view)
      d.disk = null
    }
    d.conflict = false
    d.diskVersion = null
    this.reset(d, d.loaded.text)
    this.emit()
  }

  /** Takes the file as loaded again and drops its draft; the other drafts are left as they are. */
  reload(name: string, fresh: Loaded & { errors?: FileError[]; view?: WorkflowView }): void {
    const d = this.drafts.get(name)
    if (d === undefined) return
    d.loaded = { text: fresh.text, version: fresh.version }
    d.loadedResult = linesOf(fresh.text, fresh.errors, fresh.view)
    d.conflict = false
    d.diskVersion = null
    d.deleted = false
    d.disk = null
    d.saveFailure = null
    this.reset(d, fresh.text)
    this.emit()
  }

  /** Shows why a write or a reload of the file failed. */
  fail(name: string, reason: string): void {
    this.update(name, { saveFailure: reason })
  }

  /** Stops the pending checks. */
  dispose(): void {
    for (const name of [...this.timers.keys()]) this.clearTimer(name)
  }
}
