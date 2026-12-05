import { WorkflowIcon } from "lucide-react"
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react"
import { useLocation, useSearch } from "wouter"

import type { CodeViewHandle } from "@/components/code-view"
import { DocFooter } from "@/components/doc-footer"
import { DocFrame, ItemHeading } from "@/components/doc-frame"
import { DraftDialogs, DraftNotices } from "@/components/draft-notices"
import { FileEditor, SaveControls } from "@/components/file-editor"
import { fileStatus, ProblemsCard, StatusCard } from "@/components/fact-cards"
import { useFileDraft } from "@/components/file-draft"
import { SavedStatus, UNKNOWN_FILE } from "@/components/file-page"
import { PageLoading, PageUnknown } from "@/components/page-states"
import { HistoryTab, useHistoryTab } from "@/components/history"
import { RowChip } from "@/components/list-kit"
import { PropertyCard, PropertyCards, PropertyList, PropertyRow } from "@/components/property-card"
import { usePanelOpen } from "@/components/record-panel"
import { StatusPill } from "@/components/status"
import { StepPicker } from "@/components/step-picker"
import { StepPrompt, StepPromptUses, useSaveKey } from "@/components/step-prompt"
import { CopyPath } from "@/components/title-block"
import { Button } from "@/components/ui/button"
import { type CanvasEdits, WorkflowCanvas } from "@/components/workflow-canvas"
import type { Write } from "@/components/workflow-fields"
import { WorkflowEditPanel } from "@/components/workflow-panel"
import { StepPanel, WorkflowPanel } from "@/components/workflow-read-panels"
import { StepEditPanel } from "@/components/workflow-step-panel"
import { useFile, useLabel, useProjects, usePrompts } from "@/data/queries"
import { alertLines } from "@/lib/alert-lines"
import { workflowCommand } from "@/lib/copy-targets"
import { appliesTo, type PromptRow } from "@/lib/files"
import { to } from "@/lib/routes"
import {
  type Drawing,
  findPrompt,
  sameSelection,
  type Selection,
  selectionOf,
  selectionFromSearch,
  selectionSearch,
  stepsRunOn,
} from "@/lib/workflow"
import { PageLoadError } from "@/shell/load-error"
import { StateBlock, StateNotice } from "@/shell/state"
import { type Crumb, PageBody, PageHeader } from "@/shell/top-bar"

/** The path above every workflow's page. */
const PARENTS: readonly Crumb[] = [{ label: "Workflows", href: to.workflows() }]

/** The step picker open in the panel: adding a step at `at`, or changing the prompt of step `index`. */
type Picker = { mode: "add"; at: number } | { mode: "change"; index: number }

/** The selection kept after the draft changed: a step that no longer exists is cleared, a gone on-fail card selects its step. */
function keptSelection(selection: Selection | null, drawing: Drawing | null): Selection | null {
  if (selection === null || selection.kind === "inputs" || drawing === null) return selection
  const step = drawing.steps[selection.index]
  if (step === undefined) return null
  if (selection.kind === "on-fail" && step.onFail === null) return { kind: "step", index: selection.index }
  return selection
}

/**
 * In place of the canvas when the Editor tab draws nothing: a file that cannot be drawn, with the reason, and a
 * workflow that points to a workflow of another repository, with its ref. The file is read and edited on the YAML tab.
 */
function NoCanvas({ title, children, openYaml }: { title: string; children: string; openYaml: () => void }) {
  return (
    <div className="min-h-0 flex-1">
      <StateBlock
        size="page"
        title={title}
        action={
          <Button variant="outline" size="sm" onClick={openYaml}>
            Open YAML
          </Button>
        }
      >
        <span className="font-mono text-xs break-all">{children}</span>
      </StateBlock>
    </div>
  )
}

/**
 * `#/workflows/global/<name>[/yaml|/history]` and `#/workflows/projects/<key>/<name>[/yaml|/history]`: the Editor
 * tab's canvas drawn from the draft, the YAML tab's editable code view, the history, and the panel of the workflow or
 * of the selected step.
 */
export function WorkflowPage({ project, name, tab }: { project: string | null; name: string; tab?: string }) {
  const projects = useProjects()
  const prompts = usePrompts()
  const file = useFile("workflows", project, name)
  const draft = useFileDraft({
    kind: "workflows",
    project,
    name,
    file: file.data,
    fetching: file.isFetching,
    error: file.error,
    language: "yaml",
    docName: `${name}.yaml`,
  })
  const label = useLabel()
  const [, setOpen] = usePanelOpen()
  const [location, navigate] = useLocation()
  const search = useSearch()
  // The selected card is in the address (`?step=`, `selectionSearch`), written in place, so a reload or a copied link
  // opens it selected; a view's tab drops it from the address, and it is written again.
  const [selection, setSelection] = useState<Selection | null>(() => selectionFromSearch(search))
  const selected = selectionSearch(selection)
  useEffect(() => {
    if (new URLSearchParams(search).toString() !== selected) navigate(`${location}?${selected}`, { replace: true })
  }, [selected, search, location, navigate])
  const code = useRef<CodeViewHandle>(null)
  const yamlTab = tab === "yaml"
  const history = tab === "history"
  const historyTab = useHistoryTab({ draft, kind: "workflows", project, name, language: "yaml", active: history })
  useSaveKey(() => {
    if (draft.savable) void draft.save(false)
  })

  const data = file.data
  const text = draft.text
  const errors = draft.errors
  // The server's view of the draft: its text's once checked, the last one checked until then.
  const view = draft.view
  const drawn: { drawing: Drawing } | { reason: string } | null =
    view === null ? null : view.drawing !== null ? { drawing: view.drawing } : { reason: view.reason ?? "" }
  const drawing = view?.drawing ?? null
  // From the text, not the drawing: a default file that cannot be drawn still carries its badge.
  const isDefault = view?.default ?? false

  // The Editor tab shows the draft's own view: a text typed on the YAML tab is checked at once when the tab opens.
  const { flush, recheck, current } = draft
  useEffect(() => {
    if (!yamlTab && !history && !current) flush()
  }, [yamlTab, history, current, flush])
  // The cards show the prompts' descriptions and models: a change of the prompts checks the draft again.
  const shownPrompts = useRef(prompts.data)
  useEffect(() => {
    if (prompts.data === undefined || prompts.data === shownPrompts.current) return
    const first = shownPrompts.current === undefined
    shownPrompts.current = prompts.data
    if (!first) recheck()
  }, [prompts.data, recheck])

  const [picker, setPicker] = useState<Picker | null>(null)
  const anchors = view?.anchors ?? false
  // The root `uses` of a workflow that points to a workflow of another repository: the steps, where they run and the
  // inputs are that workflow's, so the page draws no canvas and shows none of them; the file is edited on the YAML tab.
  const pointer = view?.uses ?? null
  // Only the Editor tab edits: the YAML tab keeps the read-only panel.
  const editable = drawing !== null && !anchors && pointer === null && !yamlTab && !history

  const select = useCallback(
    (next: Selection | null) => {
      setPicker(null)
      setSelection(next)
      if (next !== null) setOpen(true)
    },
    [setOpen, setPicker],
  )

  // After Undo, Redo, a YAML tab edit or any edit: a selected step that no longer exists is cleared, a gone on-fail
  // card selects its step.
  const kept = keptSelection(selection, drawing)
  if (!sameSelection(kept, selection)) setSelection(kept)

  // Any change of the draft other than the picker's own choice, and leaving the Editor tab, close the picker.
  const pickerText = useRef<string | null>(null)
  useEffect(() => {
    if (picker !== null && text !== pickerText.current) setPicker(null)
  }, [text, picker])
  const [shownTab, setShownTab] = useState(tab)
  if (tab !== shownTab) {
    setShownTab(tab)
    if (tab !== undefined) setPicker(null)
  }
  const openPicker = useCallback(
    (next: Picker) => {
      pickerText.current = text
      setPicker(next)
      setOpen(true)
    },
    [text, setOpen, setPicker],
  )

  const write: Write = draft.edit

  const lines = useMemo(
    () =>
      yamlTab
        ? alertLines(errors, (line) => () => code.current?.goToLine(line))
        : alertLines(errors, null, (e) => {
            const target = drawing === null ? null : selectionOf(e, drawing)
            return target === null ? null : () => select(target)
          }),
    [errors, yamlTab, drawing, select],
  )

  const unknownKey =
    project !== null && projects.data !== undefined && !projects.data.projects.some((p) => p.key === project)
  const fileFailed = file.isError && draft.store === null
  if (unknownKey || (fileFailed && UNKNOWN_FILE.includes(file.error.message))) {
    return (
      <PageUnknown
        title={name}
        mono
        icon={WorkflowIcon}
        parents={PARENTS}
        message={
          <>
            No workflow <code className="font-mono text-xs">{name}</code>
          </>
        }
        back={{ label: "Back to Workflows", href: to.workflows() }}
      />
    )
  }
  if (projects.isError || fileFailed || prompts.isError) {
    return (
      <>
        <PageHeader title={name} mono icon={WorkflowIcon} parents={PARENTS} />
        <PageBody>
          {projects.isError ? (
            <PageLoadError what="the projects" error={projects.error} retry={() => void projects.refetch()} />
          ) : fileFailed ? (
            <PageLoadError what="this workflow" error={file.error as Error} retry={() => void file.refetch()} />
          ) : (
            <PageLoadError what="the prompts" error={prompts.error as Error} retry={() => void prompts.refetch()} />
          )}
        </PageBody>
      </>
    )
  }
  if (
    data === undefined ||
    prompts.data === undefined ||
    projects.data === undefined ||
    drawn === null ||
    draft.store === null
  ) {
    return <PageLoading title={name} mono icon={WorkflowIcon} parents={PARENTS} />
  }

  const step = kept !== null && kept.kind !== "inputs" ? (drawing?.steps[kept.index] ?? null) : null
  // A step that uses a prompt of another repository: its panel is read-only, its card's menu still moves and removes it.
  const stepForm = step !== null ? view?.steps[step.index] : undefined
  const remoteStep = editable && stepForm?.valid === true && stepForm.remote
  const promptRows = prompts.data.prompts
  const lineTexts = errors.map((e) => e.text)
  const choose = (prompt: PromptRow) => {
    const p = picker
    if (p === null || text === null) return
    setPicker(null)
    const key = { name: prompt.name, project: prompt.project }
    if (p.mode === "add") {
      void write({ kind: "add-step", at: p.at, prompt: key }).then((done) => {
        if (!done) return
        setSelection({ kind: "step", index: p.at })
        setOpen(true)
      })
    } else void write({ kind: "step-prompt", index: p.index, prompt: key })
  }
  const edits: CanvasEdits | null = editable
    ? {
        placeholder: picker?.mode === "add" ? picker.at : null,
        onAdd: (at) => {
          setSelection(null)
          openPicker({ mode: "add", at })
        },
        onMove: (index, delta) => {
          void write({ kind: "move-step", index, delta }).then((done) => {
            if (done) select({ kind: "step", index: index + delta })
          })
        },
        onRemove: (index) => {
          void write({ kind: "remove-step", index }).then((done) => {
            if (!done) return
            setSelection((s) => {
              if (s === null || s.kind === "inputs") return s
              if (s.index === index) return null
              return s.index > index ? { ...s, index: s.index - 1 } : s
            })
          })
        },
      }
    : null
  const removeSelected = (index: number) => edits?.onRemove(index)

  const inspector: ReactNode =
    editable && picker !== null ? (
      <StepPicker
        title={picker.mode === "add" ? "Add a step" : "Change the prompt"}
        prompts={promptRows}
        project={project}
        onChoose={choose}
        onClose={() => setPicker(null)}
      />
    ) : editable && !remoteStep && step !== null && drawing !== null && view !== null ? (
      <StepEditPanel
        key={step.index}
        form={view.steps[step.index] ?? null}
        index={step.index}
        total={drawing.steps.length}
        lines={lineTexts}
        prompts={promptRows}
        project={project}
        workflowRunsOn={drawing.runsOn}
        onFailCard={kept?.kind === "on-fail"}
        write={write}
        onChange={() => openPicker({ mode: "change", index: step.index })}
        onRemove={() => removeSelected(step.index)}
      />
    ) : editable && !remoteStep && view?.form != null ? (
      <WorkflowEditPanel form={view.form} lines={lineTexts} write={write} />
    ) : step !== null && drawing !== null ? (
      <StepPanel
        step={step}
        total={drawing.steps.length}
        onFail={selection?.kind === "on-fail"}
        prompts={prompts.data.prompts}
        project={project}
      />
    ) : (
      <WorkflowPanel drawing={drawing} uses={pointer} />
    )

  const promptName =
    kept?.kind === "step" && step !== null && step.fields.uses !== null && "prompt" in step.fields.uses
      ? step.fields.uses.prompt
      : null
  const promptRow = promptName !== null ? findPrompt(promptRows, project, promptName) : null
  const details = (
    <PropertyCard title="Details">
      <PropertyList>
        <PropertyRow label="Applies to">{appliesTo(project, label)}</PropertyRow>
        {pointer === null ? (
          <>
            <PropertyRow label="Steps">
              <span className="tabular-nums">{drawing === null ? "–" : drawing.steps.length}</span>
            </PropertyRow>
            <PropertyRow label="Runs on">{(drawing === null ? null : stepsRunOn(drawing)) ?? "–"}</PropertyRow>
          </>
        ) : null}
        <PropertyRow label="File">
          <CopyPath value={data.path} what="the file path" />
        </PropertyRow>
      </PropertyList>
    </PropertyCard>
  )

  // The right column: the versions on History; else the problems, then the selected card's cards (the picker, the
  // step and its prompt and the workflows that use it) or the workflow's cards and its details.
  const shownStatus = fileStatus(errors.length)
  const panel = (
    <PropertyCards>
      <StatusCard {...shownStatus} action={isDefault ? <RowChip>default</RowChip> : undefined} />
      {history ? (
        historyTab.panel
      ) : (
        <>
          {errors.length > 0 ? <ProblemsCard lines={lines} /> : null}
          {inspector}
          {promptRow !== null && !(editable && picker !== null) ? (
            <>
              <StepPrompt key={`${promptRow.project ?? ""}/${promptRow.name}`} row={promptRow} />
              <StepPromptUses row={promptRow} current={{ workflow: name, project }} />
            </>
          ) : null}
          {step === null && !(editable && picker !== null) ? details : null}
        </>
      )}
    </PropertyCards>
  )

  const notices = (
    <>
      <DraftNotices draft={draft} lines={lines} history={history} />
      {!yamlTab && !history && drawing !== null && anchors ? (
        <StateNotice tone="info" title="This file uses YAML anchors">
          Edit it on the YAML tab.
        </StateNotice>
      ) : null}
      {remoteStep ? (
        <StateNotice tone="info" title="This step uses a prompt of another repository">
          Edit it on the YAML tab.
        </StateNotice>
      ) : null}
    </>
  )
  const status = <SavedStatus saved={draft.saved} />
  const fileName = `${name}.yaml`
  const openYaml = () => navigate(to.file("workflows", project, name, "yaml"))

  return (
    <>
      <DocFrame
        title={name}
        mono
        copy={{ value: name, what: "the workflow name" }}
        run={[workflowCommand(name)]}
        icon={WorkflowIcon}
        parents={PARENTS}
        label="Workflow views"
        value={history ? "history" : yamlTab ? "yaml" : "editor"}
        tabs={[
          {
            value: "editor",
            label: "Editor",
            href: to.file("workflows", project, name),
            dirty: draft.dirty && !yamlTab && !history,
          },
          {
            value: "yaml",
            label: "YAML",
            href: to.file("workflows", project, name, "yaml"),
            dirty: draft.dirty && yamlTab,
          },
          { value: "history", label: "History", href: to.file("workflows", project, name, "history") },
        ]}
        tabActions={
          history ? undefined : (
            <SaveControls
              dirty={draft.dirty}
              savable={draft.savable}
              discardable={draft.dirty || draft.deleted}
              saving={draft.saving}
              onSave={() => void draft.save(false)}
              onDiscard={draft.discard}
            />
          )
        }
        status={<StatusPill {...shownStatus} />}
        notices={notices}
        // The YAML view edits the whole file: no title over it, as over every file.
        heading={yamlTab ? null : <ItemHeading title={drawing?.description ?? null} />}
        panelName={
          history
            ? "Versions"
            : editable && picker !== null
              ? picker.mode === "add"
                ? "Add a step"
                : "Change the prompt"
              : step !== null
                ? `Step ${step.index + 1}`
                : "Workflow"
        }
        panel={panel}
      >
        {yamlTab ? (
          <FileEditor
            key={fileName}
            ref={code}
            store={draft.store}
            base={draft.loaded?.text ?? draft.text ?? ""}
            name={fileName}
            language="yaml"
            errors={errors}
            view="source"
            dirty={draft.dirty}
            saved={draft.saved}
          />
        ) : history ? (
          <HistoryTab main={historyTab.main} file={fileName} status={status} />
        ) : (
          <>
            {"reason" in drawn ? (
              <NoCanvas title="This file cannot be drawn" openYaml={openYaml}>
                {drawn.reason}
              </NoCanvas>
            ) : pointer !== null ? (
              <NoCanvas title="This workflow runs a workflow of another repository" openYaml={openYaml}>
                {pointer}
              </NoCanvas>
            ) : (
              <WorkflowCanvas
                key={`${project ?? "global"}/${name}`}
                drawing={drawn.drawing}
                selection={kept}
                onSelect={select}
                store={draft.store}
                edits={edits}
              />
            )}
            <DocFooter file={fileName} status={status} />
          </>
        )}
      </DocFrame>
      <DraftDialogs draft={draft} />
    </>
  )
}
