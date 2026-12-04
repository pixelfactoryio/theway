import { EditorState } from "@codemirror/state"
import { useQueryClient } from "@tanstack/react-query"
import { FileCodeIcon } from "lucide-react"
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react"
import { useLocation } from "wouter"

import { CHANGE_FILE } from "../../../../core/change-names"
import { ChangeDialogs } from "@/components/change-dialogs"
import { ChangeDescription, ChangeHeading, UNREADABLE } from "@/components/change-header"
import { ChangePanel, ChangeStatus } from "@/components/change-panel"
import { type CodeLanguage, type CodeViewHandle, editableExtensions } from "@/components/code-view"
import { DocFrame } from "@/components/doc-frame"
import {
  ChangeGoneNotice,
  CompareDialog,
  ConflictNotice,
  DeletedNotice,
  SaveFailureNotice,
} from "@/components/draft-notices"
import { ErrorStrip, LinesAlert } from "@/components/file-page"
import { FileEditor, type FileView, SaveControls } from "@/components/file-editor"
import { formattingKeymap } from "@/components/markdown-editor"
import { useSaveKey } from "@/components/step-prompt"
import { TaskList } from "@/components/task-list"
import { Button } from "@/components/ui/button"
import { failureOf, getJson } from "@/data/api"
import { apiPath, queryKeys, useLabel, useWrites } from "@/data/queries"
import type { SyncedFile } from "@/drafts/draft-set"
import type { Outcome } from "@/drafts/draft-set"
import { useDrafts } from "@/drafts/use-drafts"
import { alertLines } from "@/lib/alert-lines"
import { changeCommands } from "@/lib/copy-targets"
import { type ChangeDetail, ChangeDetailSchema, type ChangeTab, changeTabs, shownTab } from "@/lib/changes"
import { type FileError, lineSeparatorOf } from "@/lib/files"
import { leavesChange, to } from "@/lib/routes"
import { ProjectMark } from "@/shell/project-mark"

/** The files a change page holds a draft of: its Markdown files, then its `change.yaml` when it has one. */
function loadedFiles(data: ChangeDetail): SyncedFile[] {
  const files = data.files.map((f) => ({ name: f.name, text: f.text, version: f.version ?? "" }))
  return data.changeFile ? [...files, { name: CHANGE_FILE, ...data.changeFile }] : files
}

/** A Markdown file's marks: none, one array, so the editor's marks are not set again on every render. */
const NO_ERRORS: readonly FileError[] = []

/** A file's language: YAML for `change.yaml`, Markdown for the others. */
const languageOf = (name: string): CodeLanguage => (name === CHANGE_FILE ? "yaml" : "markdown")

/**
 * A new state of `text` for the file `name`, with an empty undo history and the file's line separator; a Markdown
 * file's state also holds the formatting keys.
 */
function stateOf(name: string, text: string): EditorState {
  return EditorState.create({
    doc: text,
    extensions: [
      ...editableExtensions({ language: languageOf(name), name, separator: lineSeparatorOf(text) }),
      ...(languageOf(name) === "markdown" ? [formattingKeymap] : []),
    ],
  })
}

/**
 * The tasks in the panel, read-only (they change in `change.yaml`): the saved list, or the reasons the change cannot
 * be read with a way to its `change.yaml`.
 */
function PanelTasks({ change, openYaml }: { change: ChangeDetail; openYaml: (() => void) | null }) {
  if (change.issues.length === 0) return <TaskList markNext rows={change.tasks} />
  return (
    <div className="flex flex-col">
      <LinesAlert lines={change.issues} title={UNREADABLE} place="card" />
      {openYaml !== null ? (
        <Button variant="outline" size="sm" className="m-3 self-start" onClick={openYaml}>
          <FileCodeIcon aria-hidden="true" />
          Open change.yaml
        </Button>
      ) : null}
    </div>
  )
}

/**
 * The page of an active change: each of its files edited whole in the file editor, on a draft per file written only
 * by Save; the panel at the right shows the change as saved, read-only. A file the change no longer lists keeps its
 * draft, flagged deleted, with its tab. With `gone` (the change was archived or deleted), its last data stays on
 * screen under one strip, with a link to its archived copy when there is one, and nothing can be saved.
 */
export function ActiveChange({
  projectKey,
  data,
  tab,
  gone = null,
}: {
  projectKey: string
  data: ChangeDetail
  tab?: string
  gone?: { archivedHref: string | null } | null
}) {
  const queryClient = useQueryClient()
  const writes = useWrites()
  const project = useLabel()(projectKey)
  const [, navigate] = useLocation()
  const files = useMemo(() => loadedFiles(data), [data])
  /** Every file the change lists, in tab order: the Markdown files, then `change.yaml`. */
  const listed = useMemo(() => files.map((f) => f.name), [files])
  const {
    set: drafts,
    confirm,
    setConfirm,
    compare,
    setCompare,
    save,
    discard,
    doDiscard,
    reload,
    doReload,
    keepMine,
    doKeepMine,
    openCompare,
    saveAll,
  } = useDrafts({
    files,
    stateOf,
    put: (file, text, base) => writes.saveChangeFile(projectKey, data.id, file, text, base),
    /** Loads the change again and picks that file. */
    refetch: async (file) => {
      const path = apiPath.change(projectKey, data.id)
      let fresh: ChangeDetail
      try {
        fresh = await getJson(path, ChangeDetailSchema)
      } catch (e) {
        return e instanceof Error ? e.message : String(e)
      }
      const loaded = loadedFiles(fresh).find((f) => f.name === file)
      if (loaded === undefined) return "unknown file"
      queryClient.setQueryData(queryKeys.change(path), fresh)
      return loaded
    },
    // `change.yaml` is checked by the server; the Markdown files have no lines.
    check: async (file, text): Promise<Outcome> => {
      if (file !== CHANGE_FILE) return { ok: true, errors: [], header: null, view: null }
      const r = await writes.checkChange(text)
      return r.status === 200 && r.body !== null
        ? { ok: true, errors: r.body.errors, header: null, view: null }
        : { ok: false, error: failureOf(r) }
    },
    errorCount: async (file, text) => {
      if (file !== CHANGE_FILE) return 0
      const d = drafts.get(file)
      if (d !== undefined && d.result.text === text && d.checkFailure === null) return d.result.errors.length
      const outcome = await drafts.runCheck(file, text)
      return outcome.ok ? outcome.errors.length : 0
    },
    leaves: (target) => leavesChange({ key: projectKey, id: data.id }, target),
    order: listed,
  })

  // A file the change's refetch no longer lists is gone from disk: its draft stays, flagged deleted.
  useEffect(() => {
    for (const file of drafts.names()) if (!listed.includes(file)) drafts.markDeleted(file)
  }, [drafts, listed])
  /** Every file Save writes, in tab order: the listed ones, and each draft flagged deleted at its place. */
  const order = drafts.order(listed)

  // The `change.yaml` draft's errors, marked on its lines: the last check's, made 400ms after the last keystroke.
  const errors = useSyncExternalStore(drafts.subscribe, () => {
    const d = drafts.get(CHANGE_FILE)
    return d === undefined || d.checkFailure !== null ? NO_ERRORS : d.result.errors
  })
  const code = useRef<CodeViewHandle>(null)
  const [view, setView] = useState<FileView>("source")

  const tabs = changeTabs(order.filter((file) => file !== CHANGE_FILE).map((file) => ({ name: file })))
  const current = shownTab(tabs, tab)
  const name = current.file ?? CHANGE_FILE
  const draft = drafts.get(name) ?? null
  const language = languageOf(name)
  const tabOf = (file: string): ChangeTab | undefined => tabs.find((t) => (t.file ?? CHANGE_FILE) === file)

  /**
   * The leave dialog's Save: every dirty draft written in tab order. The first one not written (a failed save, or
   * edits to a file deleted on disk that is not the one shown) is shown instead of leaving.
   */
  const saveAndLeave = async (proceed: () => void) => {
    setConfirm(null)
    const failed = await saveAll(name)
    if (failed === null) {
      proceed()
      return
    }
    const t = tabOf(failed)
    if (t !== undefined) navigate(to.change(projectKey, data.id, t.slug))
  }

  const lines = useMemo(() => alertLines(errors, (line) => () => code.current?.goToLine(line)), [errors])

  /** Whether Save writes `file`: it has unsaved edits, or, when it is gone from disk, it is the file shown. */
  const due = (file: string): boolean => drafts.due(file, name)

  /** Save and ⌘S / Ctrl+S: writes every file `due`, in tab order; nothing once the change is no longer here. */
  const saveDirty = async () => {
    if (gone !== null) return
    for (const file of order) {
      if (due(file) && !(await save(file, true))) return
    }
  }
  const saveRef = useRef(saveDirty)
  useLayoutEffect(() => {
    saveRef.current = saveDirty
  })
  useSaveKey(useCallback(() => void saveRef.current(), []))

  const notices = (
    <>
      {gone !== null ? <ChangeGoneNotice archivedHref={gone.archivedHref} /> : null}
      {draft?.conflict && gone === null ? (
        <ConflictNotice
          onReload={() => reload(name)}
          onCompare={() => void openCompare(name)}
          onKeepMine={() => keepMine(name)}
          canKeepMine={draft.diskVersion !== null}
        />
      ) : null}
      {draft?.deleted && gone === null ? <DeletedNotice /> : null}
      {draft !== null && draft.saveFailure !== null ? <SaveFailureNotice message={draft.saveFailure} /> : null}
      {language === "yaml" ? <ErrorStrip lines={lines} /> : null}
    </>
  )

  const dirty = drafts.isDirty(name)
  const saveControls = (
    <SaveControls
      dirty={order.some((file) => due(file) && drafts.isDirty(file))}
      savable={gone === null && order.some(due)}
      discardable={dirty || draft?.deleted === true}
      saving={order.some((file) => drafts.get(file)?.saving === true)}
      onSave={() => void saveRef.current()}
      onDiscard={() => discard(name)}
    />
  )

  return (
    <>
      <DocFrame
        title={data.id}
        mono
        copy={{ value: data.id, what: "the change ID" }}
        run={changeCommands(data.id)}
        icon={<ProjectMark label={project} className="size-4" />}
        parents={[{ label: project, href: to.project(projectKey) }]}
        label="Change files"
        value={current.slug}
        tabs={tabs.map((tab) => ({
          value: tab.slug,
          label: tab.file ?? CHANGE_FILE,
          href: to.change(projectKey, data.id, tab.slug),
          dirty: drafts.isDirty(tab.file ?? CHANGE_FILE),
          deleted: gone === null && drafts.get(tab.file ?? CHANGE_FILE)?.deleted === true,
        }))}
        tabActions={draft !== null ? saveControls : undefined}
        status={<ChangeStatus change={data} />}
        notices={notices}
        heading={<ChangeHeading change={data} />}
        panelName="Change"
        panel={
          <ChangePanel
            projectKey={projectKey}
            change={data}
            tasks={
              <PanelTasks
                change={data}
                openYaml={
                  drafts.get(CHANGE_FILE) !== undefined && name !== CHANGE_FILE
                    ? () => navigate(to.change(projectKey, data.id, "tasks"))
                    : null
                }
              />
            }
            description={<ChangeDescription change={data} />}
          />
        }
      >
        {draft !== null ? (
          <FileEditor
            key={name}
            ref={code}
            store={draft.store}
            base={draft.loaded.text}
            name={name}
            language={language}
            errors={language === "yaml" ? errors : NO_ERRORS}
            view={view}
            onViewChange={setView}
            dirty={dirty}
            saved={drafts.isSaved(name)}
          />
        ) : null}
      </DocFrame>
      <ChangeDialogs
        confirm={confirm}
        setConfirm={setConfirm}
        onDiscard={doDiscard}
        onReload={(file) => void doReload(file)}
        onKeepMine={(file) => void doKeepMine(file)}
        onLeaveSave={(proceed) => void saveAndLeave(proceed)}
        canSave={gone === null}
      />
      <CompareDialog
        name={compare?.name ?? name}
        disk={compare?.text ?? null}
        draft={compare !== null ? (drafts.text(compare.name) ?? "") : ""}
        language={languageOf(compare?.name ?? name)}
        onClose={() => setCompare(null)}
        onReload={() => {
          if (compare === null) return
          setCompare(null)
          reload(compare.name)
        }}
        onKeepMine={() => {
          if (compare === null) return
          setCompare(null)
          keepMine(compare.name)
        }}
        canKeepMine={compare !== null && drafts.get(compare.name)?.diskVersion != null && gone === null}
      />
    </>
  )
}
