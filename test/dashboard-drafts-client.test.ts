import { expect, test } from "bun:test"
import { history, isolateHistory, undo, undoDepth } from "@codemirror/commands"
import { EditorState } from "@codemirror/state"
import type { Sent } from "../src/dashboard/client/data/api"
import { DraftSet, followSpec, type Outcome } from "../src/dashboard/client/drafts/draft-set"
import { type FileError, lineSeparatorOf } from "../src/dashboard/client/lib/files"

/** A promise and the function that settles it. */
function deferred<T>(): { promise: Promise<T>; resolve: (value: T) => void } {
  let resolve: (value: T) => void = () => undefined
  const promise = new Promise<T>((r) => {
    resolve = r
  })
  return { promise, resolve }
}

type Put = { name: string; text: string; base: string | null }

/** A set whose `put` answers `answer` (or the next of `answers`) and records its calls, and whose check is `check`. */
function setOf(
  answer: (call: Put) => Promise<Sent<{ version: string }>> = async () => ({
    status: 200,
    body: { version: "v2" },
    error: "",
  }),
  check?: (name: string, text: string) => Promise<Outcome>,
): { set: DraftSet; puts: Put[] } {
  const puts: Put[] = []
  const set = new DraftSet({
    stateOf: (_, text) => EditorState.create({ doc: text, extensions: [history()] }),
    put: (name, text, base) => {
      const call = { name, text, base }
      puts.push(call)
      return answer(call)
    },
    check,
    checkDelay: 0,
  })
  return { set, puts }
}

/** Types `insert` at the end of the draft `name`. */
function type(set: DraftSet, name: string, insert: string): void {
  const store = set.get(name)!.store
  store.dispatch({ changes: { from: store.state.doc.length, insert } })
}

const tick = () => new Promise((r) => setTimeout(r, 0))

const line = (text: string): FileError => ({ line: 1, text })

test("sync adds a draft per new file, in order, equal to its file", () => {
  const { set } = setOf()
  let calls = 0
  set.subscribe(() => calls++)
  set.sync([
    { name: "spec.md", text: "# Spec\n", version: "a" },
    { name: "change.yaml", text: "tasks: []\n", version: "b" },
  ])
  expect(set.names()).toEqual(["spec.md", "change.yaml"])
  expect(set.text("spec.md")).toBe("# Spec\n")
  expect(set.get("change.yaml")!.loaded).toEqual({ text: "tasks: []\n", version: "b" })
  expect(set.get("spec.md")!.epoch).toBe(0)
  expect(set.anyDirty()).toBe(false)
  expect(calls).toBe(1)
  expect(set.text("missing")).toBeNull()
})

test("a dispatch makes the draft dirty, and only that draft", () => {
  const { set } = setOf()
  set.sync([
    { name: "a.md", text: "a", version: "1" },
    { name: "b.md", text: "b", version: "1" },
  ])
  type(set, "a.md", "!")
  expect(set.isDirty("a.md")).toBe(true)
  expect(set.isDirty("b.md")).toBe(false)
  expect(set.anyDirty()).toBe(true)
})

test("a clean draft follows a refetch, with its lines; a dirty one ignores it", () => {
  const { set } = setOf()
  set.sync([
    { name: "a.md", text: "a", version: "1" },
    { name: "b.md", text: "b", version: "1" },
  ])
  type(set, "b.md", "!")
  set.sync([
    { name: "a.md", text: "a2", version: "2", errors: [line("bad")] },
    { name: "b.md", text: "b2", version: "2" },
  ])
  expect(set.text("a.md")).toBe("a2")
  expect(set.get("a.md")!.loaded).toEqual({ text: "a2", version: "2" })
  expect(set.get("a.md")!.result).toEqual({ text: "a2", errors: [line("bad")], header: null, view: null })
  expect(set.isDirty("a.md")).toBe(false)
  expect(set.text("b.md")).toBe("b!")
  expect(set.get("b.md")!.loaded).toEqual({ text: "b", version: "1" })
})

test("save on 200 takes the saved text and version, and Saved shows until a further edit", async () => {
  const { set, puts } = setOf()
  set.sync([{ name: "a.md", text: "a", version: "1" }])
  type(set, "a.md", "!")
  expect(await set.save("a.md")).toBe(true)
  expect(puts).toEqual([{ name: "a.md", text: "a!", base: "1" }])
  const d = set.get("a.md")!
  expect(d.loaded).toEqual({ text: "a!", version: "v2" })
  expect([d.saving, d.conflict, d.saveFailure]).toEqual([false, false, null])
  expect(set.isDirty("a.md")).toBe(false)
  expect(set.isSaved("a.md")).toBe(true)
  type(set, "a.md", "?")
  expect(set.isSaved("a.md")).toBe(false)
})

test("save on 409 sets the conflict, and on 500 the failure, keeping the draft", async () => {
  const conflict = setOf(async () => ({ status: 409, body: null, error: "changed on disk" }))
  conflict.set.sync([{ name: "a.md", text: "a", version: "1" }])
  type(conflict.set, "a.md", "!")
  expect(await conflict.set.save("a.md")).toBe(false)
  expect(conflict.set.get("a.md")!.conflict).toBe(true)
  expect(conflict.set.get("a.md")!.saveFailure).toBeNull()
  expect(conflict.set.isDirty("a.md")).toBe(true)

  const failed = setOf(async () => ({ status: 500, body: null, error: "" }))
  failed.set.sync([{ name: "a.md", text: "a", version: "1" }])
  type(failed.set, "a.md", "!")
  expect(await failed.set.save("a.md")).toBe(false)
  expect(failed.set.get("a.md")!.conflict).toBe(false)
  expect(failed.set.get("a.md")!.saveFailure).toBe("500")
  expect(failed.set.get("a.md")!.loaded.version).toBe("1")
})

test("a second save while one runs answers false without a second put", async () => {
  const answer = deferred<Sent<{ version: string }>>()
  const { set, puts } = setOf(() => answer.promise)
  set.sync([{ name: "a.md", text: "a", version: "1" }])
  type(set, "a.md", "!")
  const first = set.save("a.md")
  expect(set.get("a.md")!.saving).toBe(true)
  expect(await set.save("a.md")).toBe(false)
  answer.resolve({ status: 200, body: { version: "2" }, error: "" })
  expect(await first).toBe(true)
  expect(puts.length).toBe(1)
  expect(set.get("a.md")!.saving).toBe(false)
})

test("discard and reload reset the text and the undo history, and bump the epoch", () => {
  const { set } = setOf()
  set.sync([{ name: "a.md", text: "a", version: "1" }])
  type(set, "a.md", "!")
  expect(undoDepth(set.get("a.md")!.store.state)).toBe(1)
  set.discard("a.md")
  expect(set.text("a.md")).toBe("a")
  expect(undoDepth(set.get("a.md")!.store.state)).toBe(0)
  expect(set.get("a.md")!.epoch).toBe(1)

  type(set, "a.md", "?")
  set.fail("a.md", "boom")
  set.update("a.md", { conflict: true })
  set.reload("a.md", { text: "fresh", version: "9", errors: [line("bad")] })
  const d = set.get("a.md")!
  expect(set.text("a.md")).toBe("fresh")
  expect(d.loaded).toEqual({ text: "fresh", version: "9" })
  expect(d.result.errors).toEqual([line("bad")])
  expect(undoDepth(d.store.state)).toBe(0)
  expect([d.epoch, d.conflict, d.saveFailure, d.savedDoc]).toEqual([2, false, null, null])
  expect(set.isDirty("a.md")).toBe(false)
})

test("isSaved is false after a discard", async () => {
  const { set } = setOf()
  set.sync([{ name: "a.md", text: "a", version: "1" }])
  type(set, "a.md", "!")
  await set.save("a.md")
  set.discard("a.md")
  expect(set.isSaved("a.md")).toBe(false)
})

test("checks in flight are deduped by text, and an answer for a text the draft no longer holds is dropped", async () => {
  const answers = new Map<string, ReturnType<typeof deferred<Outcome>>>()
  const checked: string[] = []
  const { set } = setOf(undefined, (_, text) => {
    checked.push(text)
    const d = deferred<Outcome>()
    answers.set(text, d)
    return d.promise
  })
  set.sync([{ name: "p.md", text: "x", version: "1" }])
  type(set, "p.md", "1")
  const a = set.runCheck("p.md", "x1")
  const b = set.runCheck("p.md", "x1")
  expect(a).toBe(b)
  expect(checked).toEqual(["x1"])

  // The draft moves on before the answer for "x1" arrives: that answer is dropped.
  type(set, "p.md", "2")
  answers.get("x1")!.resolve({ ok: true, errors: [line("stale")], header: null, view: null })
  await a
  await tick()
  expect(set.get("p.md")!.result.errors).toEqual([])

  // The answer for the text the draft holds is applied, with the header fields while it differs from the file.
  const header = { header: true, description: "d", model: "opus", inputs: [] }
  const c = set.runCheck("p.md", "x12")
  answers.get("x12")!.resolve({ ok: true, errors: [line("fresh")], header, view: null })
  await c
  await tick()
  const d = set.get("p.md")!
  expect(d.result).toEqual({ text: "x12", errors: [line("fresh")], header, view: null })
  expect(d.details).toEqual(header)

  // A failed check is kept apart from the lines.
  const e = set.runCheck("p.md", "x12")
  expect(checked).toEqual(["x1", "x12", "x12"])
  answers.get("x12")!.resolve({ ok: false, error: "no answer" })
  await e
  await tick()
  expect(set.get("p.md")!.checkFailure).toBe("no answer")
  expect(set.get("p.md")!.result.errors).toEqual([line("fresh")])
})

test("an edit is checked after the delay, and a save keeps the check's lines as the loaded lines", async () => {
  const checked: string[] = []
  const { set } = setOf(undefined, async (_, text) => {
    checked.push(text)
    return { ok: true, errors: text.includes("!") ? [line("bang")] : [], header: null, view: null }
  })
  set.sync([{ name: "p.md", text: "x", version: "1" }])
  set.edited("p.md")
  await tick()
  expect(checked).toEqual([])
  type(set, "p.md", "!")
  set.edited("p.md")
  set.edited("p.md")
  await tick()
  await tick()
  expect(checked).toEqual(["x!"])
  expect(set.get("p.md")!.result.errors).toEqual([line("bang")])
  expect(await set.save("p.md")).toBe(true)
  type(set, "p.md", "?")
  set.discard("p.md")
  expect(set.text("p.md")).toBe("x!")
  expect(set.get("p.md")!.result).toEqual({ text: "x!", errors: [line("bang")], header: null, view: null })
  set.dispose()
})

/** A set like `setOf`'s whose states hold the file's line separator, as the pages' states do. */
function separatedSetOf(): DraftSet {
  return new DraftSet({
    stateOf: (_, text) =>
      EditorState.create({ doc: text, extensions: [history(), EditorState.lineSeparator.of(lineSeparatorOf(text))] }),
    put: async () => ({ status: 200, body: { version: "v2" }, error: "" }),
    checkDelay: 0,
  })
}

/** Runs Undo on the draft `name`. */
function undoIn(set: DraftSet, name: string): void {
  const store = set.get(name)!.store
  undo({ state: store.state, dispatch: store.dispatch })
}

test("a clean draft follows its file's new text as one undoable edit, and Undo brings the old text back, unsaved", () => {
  const { set } = setOf()
  set.sync([{ name: "a.md", text: "one\ntwo\nthree\n", version: "1" }])
  const store = set.get("a.md")!.store
  set.sync([{ name: "a.md", text: "one\n2\nthree\nfour\n", version: "2" }])
  expect(set.get("a.md")!.store).toBe(store)
  expect(set.text("a.md")).toBe("one\n2\nthree\nfour\n")
  expect(set.get("a.md")!.loaded).toEqual({ text: "one\n2\nthree\nfour\n", version: "2" })
  expect(set.isDirty("a.md")).toBe(false)
  expect(undoDepth(store.state)).toBe(1)
  expect(store.generation).toBe(0)
  undoIn(set, "a.md")
  expect(set.text("a.md")).toBe("one\ntwo\nthree\n")
  expect(set.isDirty("a.md")).toBe(true)
})

test("the follow is an undo event of its own: typing right after it, then one Undo, takes back only the typing", () => {
  const { set } = setOf()
  set.sync([{ name: "a.md", text: "a\n", version: "1" }])
  set.sync([{ name: "a.md", text: "a\nb\n", version: "2" }])
  const store = set.get("a.md")!.store
  store.dispatch({ changes: { from: store.state.doc.length, insert: "c" }, userEvent: "input.type" })
  expect(set.text("a.md")).toBe("a\nb\nc")
  undoIn(set, "a.md")
  expect(set.text("a.md")).toBe("a\nb\n")
  expect(set.isDirty("a.md")).toBe(false)
  undoIn(set, "a.md")
  expect(set.text("a.md")).toBe("a\n")
})

test("followSpec maps the changes of a CRLF file to the right positions", () => {
  const before = "one\r\ntwo\r\nthree\r\n"
  const after = "one\r\nTWO\r\nthree\r\nfour\r\n"
  const state = EditorState.create({ doc: before, extensions: [EditorState.lineSeparator.of("\r\n")] })
  const spec = followSpec(state, after)
  expect(spec).not.toBeNull()
  expect(state.update(spec!).state.sliceDoc()).toBe(after)

  const set = separatedSetOf()
  set.sync([{ name: "w.yaml", text: before, version: "1" }])
  const store = set.get("w.yaml")!.store
  set.sync([{ name: "w.yaml", text: after, version: "2" }])
  expect(set.text("w.yaml")).toBe(after)
  expect(store.generation).toBe(0)
  expect(undoDepth(store.state)).toBe(1)
  expect(set.isDirty("w.yaml")).toBe(false)
})

test("a file whose line separator changes on disk is followed with a new state instead", () => {
  const set = separatedSetOf()
  set.sync([{ name: "w.yaml", text: "a\nb\n", version: "1" }])
  const store = set.get("w.yaml")!.store
  expect(followSpec(store.state, "a\r\nb\r\nc\r\n")).toBeNull()
  set.sync([{ name: "w.yaml", text: "a\r\nb\r\nc\r\n", version: "2" }])
  expect(set.text("w.yaml")).toBe("a\r\nb\r\nc\r\n")
  expect(store.generation).toBe(1)
  expect(undoDepth(store.state)).toBe(0)
  expect(set.isDirty("w.yaml")).toBe(false)
})

test("a 409 with a version on disk is a conflict that keeps it, and Keep mine saves over that version", async () => {
  const answers: Sent<{ version: string }>[] = [
    { status: 409, body: null, error: "changed on disk", diskVersion: "disk" },
    { status: 200, body: { version: "mine" }, error: "" },
  ]
  const { set, puts } = setOf(async () => answers.shift()!)
  set.sync([{ name: "a.md", text: "a", version: "1" }])
  type(set, "a.md", "!")
  expect(await set.save("a.md")).toBe(false)
  const d = set.get("a.md")!
  expect([d.conflict, d.diskVersion, d.deleted]).toEqual([true, "disk", false])
  expect(await set.saveOver("a.md")).toBe(true)
  expect(puts).toEqual([
    { name: "a.md", text: "a!", base: "1" },
    { name: "a.md", text: "a!", base: "disk" },
  ])
  expect([d.conflict, d.diskVersion, d.loaded.version]).toEqual([false, null, "mine"])
})

test("a 409 whose file is absent flags the draft deleted, and its next save sends no base, enabled without edits", async () => {
  const answers: Sent<{ version: string }>[] = [
    { status: 409, body: null, error: "changed on disk", diskVersion: null },
    { status: 200, body: { version: "v3" }, error: "" },
  ]
  const { set, puts } = setOf(async () => answers.shift()!)
  set.sync([{ name: "a.md", text: "a", version: "1" }])
  type(set, "a.md", "!")
  expect(await set.save("a.md")).toBe(false)
  expect([set.get("a.md")!.deleted, set.get("a.md")!.conflict]).toEqual([true, false])
  set.discard("a.md")
  // Discard of a deleted draft drops it whole.
  expect(set.get("a.md")).toBeUndefined()

  set.sync([{ name: "b.md", text: "b", version: "1" }])
  set.markDeleted("b.md")
  expect([set.isDirty("b.md"), set.needsSave("b.md")]).toEqual([false, true])
  expect(await set.save("b.md")).toBe(true)
  expect(puts.at(-1)).toEqual({ name: "b.md", text: "b", base: null })
  expect([set.get("b.md")!.deleted, set.needsSave("b.md")]).toEqual([false, false])
})

test("a 404 unknown file flags the draft deleted; another 404 is a save failure", async () => {
  const gone = setOf(async () => ({ status: 404, body: null, error: "unknown file" }))
  gone.set.sync([{ name: "a.md", text: "a", version: "1" }])
  type(gone.set, "a.md", "!")
  expect(await gone.set.save("a.md")).toBe(false)
  expect([gone.set.get("a.md")!.deleted, gone.set.get("a.md")!.saveFailure]).toEqual([true, null])

  const change = setOf(async () => ({ status: 404, body: null, error: "unknown change" }))
  change.set.sync([{ name: "a.md", text: "a", version: "1" }])
  type(change.set, "a.md", "!")
  expect(await change.set.save("a.md")).toBe(false)
  expect([change.set.get("a.md")!.deleted, change.set.get("a.md")!.saveFailure]).toEqual([false, "unknown change"])
})

test("a 409 file exists over something that is not a readable file is a save failure, not a delete", async () => {
  const { set, puts } = setOf(async () => ({ status: 409, body: null, error: "file exists", diskVersion: null }))
  set.sync([{ name: "a.md", text: "a", version: "1" }])
  set.markDeleted("a.md")
  expect(await set.save("a.md")).toBe(false)
  expect(puts).toEqual([{ name: "a.md", text: "a", base: null }])
  const d = set.get("a.md")!
  expect([d.saveFailure, d.conflict, d.diskVersion]).toEqual(["file exists", false, null])

  const clean = setOf(async () => ({ status: 409, body: null, error: "file exists", diskVersion: null }))
  clean.set.sync([{ name: "b.md", text: "b", version: "1" }])
  type(clean.set, "b.md", "!")
  expect(await clean.set.save("b.md")).toBe(false)
  expect([clean.set.get("b.md")!.deleted, clean.set.get("b.md")!.saveFailure]).toEqual([false, "file exists"])
})

test("a deleted draft listed again is no longer deleted, and follows the file while clean", () => {
  const { set } = setOf()
  set.sync([{ name: "a.md", text: "a", version: "1" }])
  set.markDeleted("a.md")
  set.sync([{ name: "a.md", text: "a2", version: "2" }])
  expect(set.get("a.md")!.deleted).toBe(false)
  expect(set.text("a.md")).toBe("a2")
})

test("order keeps each deleted draft the listing no longer holds at its place", () => {
  const { set } = setOf()
  set.sync([
    { name: "spec.md", text: "s", version: "1" },
    { name: "design.md", text: "d", version: "1" },
    { name: "notes.md", text: "n", version: "1" },
    { name: "change.yaml", text: "y", version: "1" },
  ])
  expect(set.order(["spec.md", "notes.md", "change.yaml"])).toEqual(["spec.md", "notes.md", "change.yaml"])
  set.markDeleted("design.md")
  set.markDeleted("spec.md")
  expect(set.order(["notes.md", "change.yaml"])).toEqual(["spec.md", "design.md", "notes.md", "change.yaml"])
  set.markDeleted("change.yaml")
  expect(set.order(["notes.md"])).toEqual(["spec.md", "design.md", "notes.md", "change.yaml"])
})

test("Discard after a refused save takes the file as it changed on disk, and leaves no conflict to keep over it", async () => {
  const { set, puts } = setOf(async () => ({ status: 409, body: null, error: "changed on disk", diskVersion: "2" }))
  set.sync([{ name: "a.md", text: "a\n", version: "1" }])
  type(set, "a.md", "mine")
  set.sync([{ name: "a.md", text: "a\nagent\n", version: "2", errors: [line("on disk")] }])
  expect(set.text("a.md")).toBe("a\nmine")
  expect(await set.save("a.md")).toBe(false)
  expect(set.get("a.md")!.conflict).toBe(true)
  set.discard("a.md")
  const d = set.get("a.md")!
  expect(set.text("a.md")).toBe("a\nagent\n")
  expect([d.loaded, d.result.errors, d.conflict, d.diskVersion, d.disk]).toEqual([
    { text: "a\nagent\n", version: "2" },
    [line("on disk")],
    false,
    null,
    null,
  ])
  expect(set.isDirty("a.md")).toBe(false)
  // Keep mine has nothing to write over the file.
  expect(await set.saveOver("a.md")).toBe(false)
  expect(puts.length).toBe(1)
})

test("Discard with no refetch held still drops the conflict", async () => {
  const { set } = setOf(async () => ({ status: 409, body: null, error: "changed on disk", diskVersion: "2" }))
  set.sync([{ name: "a.md", text: "a", version: "1" }])
  type(set, "a.md", "!")
  await set.save("a.md")
  set.discard("a.md")
  const d = set.get("a.md")!
  expect([set.text("a.md"), d.conflict, d.diskVersion]).toEqual(["a", false, null])
})

test("a draft whose edits are undone takes the file that changed on disk meanwhile, as one edit Undo takes back", async () => {
  const { set } = setOf()
  set.sync([{ name: "a.md", text: "one\n", version: "1" }])
  type(set, "a.md", "x")
  set.sync([{ name: "a.md", text: "one\ntwo\n", version: "2" }])
  expect(set.text("a.md")).toBe("one\nx")
  undoIn(set, "a.md")
  // Still the loaded text within the Undo's own transaction.
  expect(set.text("a.md")).toBe("one\n")
  await tick()
  expect(set.text("a.md")).toBe("one\ntwo\n")
  expect([set.get("a.md")!.loaded.version, set.isDirty("a.md"), set.get("a.md")!.disk]).toEqual(["2", false, null])
  undoIn(set, "a.md")
  expect(set.text("a.md")).toBe("one\n")
  expect(set.isDirty("a.md")).toBe(true)
})

test("a held refetch is dropped once the file is the loaded one again, and by a save", async () => {
  const { set } = setOf()
  set.sync([{ name: "a.md", text: "a", version: "1" }])
  type(set, "a.md", "!")
  set.sync([{ name: "a.md", text: "b", version: "2" }])
  set.sync([{ name: "a.md", text: "a", version: "1" }])
  expect(set.get("a.md")!.disk).toBeNull()
  set.sync([{ name: "a.md", text: "b", version: "2" }])
  expect(await set.save("a.md")).toBe(true)
  expect(set.get("a.md")!.disk).toBeNull()
  await tick()
  expect(set.text("a.md")).toBe("a!")
})

test("a CRLF file emptied on disk is followed as an edit, and Undo brings its text back", () => {
  const set = separatedSetOf()
  set.sync([{ name: "p.md", text: "a\r\nb\r\n", version: "1" }])
  const store = set.get("p.md")!.store
  set.sync([{ name: "p.md", text: "", version: "2" }])
  expect(set.text("p.md")).toBe("")
  expect(store.generation).toBe(0)
  undoIn(set, "p.md")
  expect(set.text("p.md")).toBe("a\r\nb\r\n")
  expect(set.isDirty("p.md")).toBe(true)
})

test("a clean draft that follows its file, or whose deleted file is back, no longer shows why its save failed", () => {
  const { set } = setOf()
  set.sync([
    { name: "a.md", text: "a", version: "1" },
    { name: "b.md", text: "b", version: "1" },
  ])
  set.fail("a.md", "file exists")
  set.sync([{ name: "a.md", text: "a2", version: "2" }])
  expect(set.get("a.md")!.saveFailure).toBeNull()
  set.markDeleted("b.md")
  set.fail("b.md", "file exists")
  set.sync([{ name: "b.md", text: "b", version: "1" }])
  expect([set.get("b.md")!.deleted, set.get("b.md")!.saveFailure]).toEqual([false, null])
})

test("a save of several files writes a file deleted on disk only from its own tab, with or without edits", () => {
  const { set } = setOf()
  set.sync([
    { name: "spec.md", text: "s", version: "1" },
    { name: "notes.md", text: "n", version: "1" },
  ])
  set.markDeleted("notes.md")
  type(set, "spec.md", "!")
  expect([set.due("spec.md", "spec.md"), set.due("notes.md", "spec.md")]).toEqual([true, false])
  expect([set.due("notes.md", "notes.md"), set.due("spec.md", "notes.md")]).toEqual([true, true])
  // Without edits, nothing of it is left unwritten.
  expect(set.held("notes.md", "spec.md")).toBe(false)
  type(set, "notes.md", "!")
  expect([set.due("notes.md", "spec.md"), set.held("notes.md", "spec.md")]).toEqual([false, true])
  expect([set.due("notes.md", "notes.md"), set.held("notes.md", "notes.md")]).toEqual([true, false])
  expect(set.held("spec.md", "notes.md")).toBe(false)
})

test("a refetch of the loaded text and version with other lines gives a clean draft the route's lines and view, its text and history untouched", () => {
  const { set } = setOf(undefined, async () => ({ ok: true, errors: [], header: null, view: null }))
  const view = { uses: "acme/tools/workflows/ship.yaml@v1" } as never
  set.sync([{ name: "w.yaml", text: "a\n", version: "1", errors: [line("not locked")], view: null as never }])
  const store = set.get("w.yaml")!.store
  let calls = 0
  set.subscribe(() => calls++)
  set.sync([{ name: "w.yaml", text: "a\n", version: "1", errors: [], view }])
  const d = set.get("w.yaml")!
  expect([d.result.errors, d.result.view, d.loadedResult.errors, d.loadedResult.view]).toEqual([[], view, [], view])
  expect([set.text("w.yaml"), set.isDirty("w.yaml"), d.store, undoDepth(store.state)]).toEqual(["a\n", false, store, 0])
  expect(calls).toBe(1)
})

test("a refetch of the loaded text and version with other lines checks a draft with edits again, its text untouched", async () => {
  const checked: string[] = []
  let errors = [line("not locked")]
  const { set } = setOf(undefined, async (_, text) => {
    checked.push(text)
    return { ok: true, errors, header: null, view: null }
  })
  set.sync([{ name: "w.yaml", text: "a\n", version: "1", errors: [line("not locked")] }])
  const store = set.get("w.yaml")!.store
  const typed = async (insert: string) => {
    store.dispatch({ changes: { from: store.state.doc.length, insert }, annotations: isolateHistory.of("full") })
    set.edited("w.yaml")
    await tick()
    await tick()
  }
  await typed("b\n")
  await typed("c\n")
  expect([checked, set.get("w.yaml")!.result.errors]).toEqual([["a\nb\n", "a\nb\nc\n"], [line("not locked")]])
  errors = []
  set.sync([{ name: "w.yaml", text: "a\n", version: "1", errors: [] }])
  await tick()
  const d = set.get("w.yaml")!
  expect(checked).toEqual(["a\nb\n", "a\nb\nc\n", "a\nb\nc\n"])
  expect([set.text("w.yaml"), d.result.errors, d.loadedResult.errors, d.disk]).toEqual(["a\nb\nc\n", [], [], null])
  // The answers kept by text were given before the lock changed: Undo checks the text it goes back to again.
  undo({ state: store.state, dispatch: (tr) => store.dispatch(tr) })
  set.edited("w.yaml")
  await tick()
  await tick()
  expect([set.text("w.yaml"), checked.at(-1), d.result.errors]).toEqual(["a\nb\n", "a\nb\n", []])
})

test("a refetch of the loaded text, version, lines and view changes nothing of a clean draft and checks nothing", async () => {
  const checked: string[] = []
  const { set } = setOf(undefined, async (_, text) => {
    checked.push(text)
    return { ok: true, errors: [], header: null, view: null }
  })
  const file = { name: "w.yaml", text: "a\n", version: "1", errors: [line("x")], view: null as never }
  set.sync([file])
  const before = set.get("w.yaml")!.result
  let calls = 0
  set.subscribe(() => calls++)
  set.sync([{ ...file, errors: [line("x")] }])
  await tick()
  expect([calls, checked, set.get("w.yaml")!.result, set.text("w.yaml")]).toEqual([0, [], before, "a\n"])
})

test("a refetch of the loaded text, version and lines checks a draft with edits again: only its edits name the repository just locked", async () => {
  const checked: string[] = []
  let errors = [line("acme/x@v1 is not locked; run theway lock acme/x@v1")]
  const { set } = setOf(undefined, async (_, text) => {
    checked.push(text)
    return { ok: true, errors: text === "a\n" ? [] : errors, header: null, view: null }
  })
  const file = { name: "w.yaml", text: "a\n", version: "1", errors: [], view: null as never }
  set.sync([file])
  const store = set.get("w.yaml")!.store
  const typed = async (insert: string) => {
    store.dispatch({ changes: { from: store.state.doc.length, insert }, annotations: isolateHistory.of("full") })
    set.edited("w.yaml")
    await tick()
    await tick()
  }
  await typed("uses: acme/x/prompts/p.md@v1\n")
  await typed("b\n")
  expect(set.get("w.yaml")!.result.errors).toEqual(errors)
  // `theway lock acme/x@v1`: the saved text names no remote ref, so the refetch brings the same lines.
  errors = []
  set.sync([{ ...file, errors: [] }])
  await tick()
  const d = set.get("w.yaml")!
  expect(checked.at(-1)).toBe("a\nuses: acme/x/prompts/p.md@v1\nb\n")
  expect([set.text("w.yaml"), d.result.errors, d.loadedResult.errors, d.disk]).toEqual([
    "a\nuses: acme/x/prompts/p.md@v1\nb\n",
    [],
    [],
    null,
  ])
  // The answer kept for the text before the last edit came under the old lock: Undo checks it again.
  const before = checked.length
  undo({ state: store.state, dispatch: (tr) => store.dispatch(tr) })
  set.edited("w.yaml")
  await tick()
  await tick()
  expect([set.text("w.yaml"), checked.length, checked.at(-1), d.result.errors]).toEqual([
    "a\nuses: acme/x/prompts/p.md@v1\n",
    before + 1,
    "a\nuses: acme/x/prompts/p.md@v1\n",
    [],
  ])
})
