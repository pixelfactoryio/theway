import { expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"
import {
  appliesTo,
  GLOBAL,
  lineCount,
  lineSeparatorOf,
  previewText,
  PROMPT_FIELDS,
  promptReading,
  type PromptRow,
  promptsByWorkflow,
  promptValues,
  describeUse,
  WORKFLOW_FIELDS,
  type WorkflowRow,
  workflowCount,
  workflowValues,
} from "../src/dashboard/client/lib/files"
import type { RunsOn } from "../src/core/language-schema"
import { NONE } from "../src/dashboard/client/lib/list-filter"
import {
  type Drawing,
  findPrompt,
  keyLabel,
  type Selection,
  selectionFromSearch,
  selectionOf,
  selectionSearch,
  stepsRunOn,
} from "../src/dashboard/client/lib/workflow"

const prompt = (
  name: string,
  project: string | null,
  description: string | null,
  model: string | null = null,
): PromptRow => ({
  name,
  project,
  description,
  model,
  header: true,
  inputs: [],
  errors: [],
  usedBy: [],
})

const PROMPTS = [
  prompt("implement", null, "Implement it", "opus"),
  prompt("review", null, "Review it"),
  prompt("review", "-p", "Own review", "sonnet"),
  prompt("fix", null, "Fix it", "haiku"),
]

const used = (p: PromptRow, ...uses: [string, string | null][]): PromptRow => ({
  ...p,
  usedBy: uses.map(([workflow, project]) => ({ workflow, project, step: 1, as: "step" as const })),
})

const workflow = (name: string, project: string | null, rest: Partial<WorkflowRow> = {}): WorkflowRow => ({
  name,
  project,
  description: null,
  default: false,
  steps: 2,
  runsOn: "agents",
  errors: [],
  ...rest,
})

test("a prompt's filter values: kind, applies to, model, the workflows using it, status; none as (none)", () => {
  const p = used(prompt("review", "-p", "Own review", "sonnet"), ["agents", null], ["agents", null], ["ship", "-p"])
  expect(PROMPT_FIELDS.map((f) => promptValues(p, f))).toEqual([
    ["step"],
    ["-p"],
    ["sonnet"],
    ["agents", "ship~-p"],
    ["valid"],
  ])
  const bare = { ...prompt("notes", null, null), header: false, errors: ["bad"] }
  expect(PROMPT_FIELDS.map((f) => promptValues(bare, f))).toEqual([["reference"], [GLOBAL], [NONE], [NONE], ["error"]])
})

test("a workflow's filter values read the prompts it uses from the prompts' uses", () => {
  const uses = promptsByWorkflow([
    used(prompt("implement", null, null), ["agents", null]),
    used(prompt("review", "-p", null), ["agents", null], ["ship", "-p"]),
  ])
  expect(uses.get("agents")).toEqual(["implement", "review~-p"])
  expect(uses.get("ship~-p")).toEqual(["review~-p"])
  expect(WORKFLOW_FIELDS.map((f) => workflowValues(workflow("agents", null, { default: true }), f, uses))).toEqual([
    [GLOBAL],
    ["agents"],
    ["yes"],
    ["implement", "review~-p"],
    ["valid"],
  ])
  const empty = workflow("draft", "-p", { runsOn: null, steps: null, errors: ["e"] })
  expect(WORKFLOW_FIELDS.map((f) => workflowValues(empty, f, uses))).toEqual([
    ["-p"],
    [NONE],
    ["no"],
    [NONE],
    ["error"],
  ])
})

test("labels and uses read as the tables and panels write them", () => {
  const label = (k: string) => (k === "-p" ? "tower" : k)
  expect([appliesTo(null, label), appliesTo("-p", label)]).toEqual(["All projects", "tower only"])
  expect(describeUse({ workflow: "agents", project: null, step: 2, as: "step" }, label)).toBe("agents · step 2")
  expect(describeUse({ workflow: "agents", project: "-p", step: 1, as: "on-fail" }, label)).toBe(
    "agents · tower · on-fail of step 1",
  )
  expect(describeUse({ workflow: "w", project: null, step: 3, as: "value" }, label)).toBe("w · value in step 3")
})

test("the panel reads a step prompt's header as fields and renders its body without the YAML; a reference file has no fields", () => {
  const text = "---\ndescription: Review it\nmodel: opus\ninputs:\n  change:\n    required: true\n---\n\n# Review\n"
  const row: PromptRow = {
    ...prompt("review", null, "Review it", "opus"),
    inputs: [{ name: "change", required: true, default: null, description: "The change ID" }],
  }
  expect(promptReading(text, row)).toEqual({
    fields: {
      description: "Review it",
      model: "opus",
      inputs: [{ name: "change", required: true, default: null, description: "The change ID" }],
    },
    body: "# Review\n",
  })
  expect(promptReading("# Notes\n", { ...prompt("notes", null, null), header: false })).toEqual({
    fields: null,
    body: "# Notes\n",
  })
})

test("the preview is the text after the header, without a BOM or CRLF; the separator follows the first line break", () => {
  expect(previewText("﻿---\r\ndescription: x\r\n---\r\n\r\n\r\n# Body\r\n", true)).toBe("# Body\n")
  expect(previewText("---\ndescription: x\n---\nBody", false)).toBe("---\ndescription: x\n---\nBody")
  expect([lineSeparatorOf("a\r\nb\nc"), lineSeparatorOf("a\nb\r\n"), lineSeparatorOf("one")]).toEqual([
    "\r\n",
    "\n",
    "\n",
  ])
})

/** The drawing of steps a, b (with an on-fail) and c, from `test/fixtures/workflow-drawings.json`. */
const DRAWING = Object.values(
  JSON.parse(readFileSync(join(import.meta.dirname, "fixtures", "workflow-drawings.json"), "utf-8")) as Record<
    string,
    Drawing
  >,
).find((d) => d.steps.length === 3) as Drawing

/** `DRAWING` with each step running where `targets` says. */
const runningOn = (...targets: (RunsOn | null)[]): Drawing => ({
  ...DRAWING,
  steps: DRAWING.steps.map((s, i) => ({ ...s, target: targets[i] ?? null })),
})

test("Details says where the steps run as the list does: one place, mixed, or none without steps", () => {
  expect(stepsRunOn(runningOn("agents", "session", "agents"))).toBe("mixed")
  expect(stepsRunOn(runningOn("agents", "agents", "agents"))).toBe("agents")
  expect(stepsRunOn(runningOn("session", "session", "session"))).toBe("session")
  expect(stepsRunOn({ ...DRAWING, steps: [] })).toBeNull()
  expect(stepsRunOn(runningOn("agents", null, "agents"))).toBeNull()
})

test("a steps[N] line selects step N's card, its on-fail card for steps[N].on-fail; a placed workflow line the Inputs card", () => {
  expect(selectionOf({ text: "steps[1].on-fail.with: x", line: null }, DRAWING)).toEqual({ kind: "on-fail", index: 1 })
  expect(selectionOf({ text: "steps[0].uses: x", line: null }, DRAWING)).toEqual({ kind: "step", index: 0 })
  expect(selectionOf({ text: "steps[9].uses: x", line: null }, DRAWING)).toBeNull()
  expect(selectionOf({ text: "inputs.change: x", line: 6 }, DRAWING)).toEqual({ kind: "inputs" })
  expect(selectionOf({ text: "description: x", line: null }, DRAWING)).toBeNull()
  expect(selectionOf({ text: "prompts/review.md: model: x", line: null }, DRAWING)).toBeNull()
})

test("the prompt of a step is its project's own, else the global one", () => {
  expect(findPrompt(PROMPTS, "-p", "review")?.description).toBe("Own review")
  expect(findPrompt(PROMPTS, "-q", "review")?.description).toBe("Review it")
  expect(findPrompt(PROMPTS, null, "nope")).toBeNull()
})

test("a YAML key's label turns every - and . into a space and upper-cases its first letter", () => {
  expect(["runs-on", "on-fail.model", "uses", "description"].map(keyLabel)).toEqual([
    "Runs on",
    "On fail model",
    "Uses",
    "Description",
  ])
})

test("workflowCount counts each workflow once, however many of its steps use the prompt", () => {
  expect(
    workflowCount([
      { workflow: "review", project: null, step: 3, as: "step" },
      { workflow: "review", project: null, step: 5, as: "on-fail" },
    ]),
  ).toBe(1)
  expect(
    workflowCount([
      { workflow: "review", project: null, step: 3, as: "step" },
      { workflow: "review", project: "-acme", step: 1, as: "step" },
      { workflow: "ship", project: null, step: 2, as: "value" },
    ]),
  ).toBe(3)
  expect(workflowCount([])).toBe(0)
})

test("the Workflows and Prompts lists have no tooltip, keep each row to one line, stick their head and resize their columns", () => {
  const client = join(import.meta.dirname, "..", "src", "dashboard", "client")
  const read = (...path: string[]) => readFileSync(join(client, ...path), "utf-8")
  const pages = ["pages/files/workflows.tsx", "pages/files/prompts.tsx"]
  for (const file of [...pages, "components/file-list.tsx", "components/files-table.tsx"]) {
    const text = read(file)
    expect([file, /Tooltip|OneLine/.test(text)]).toEqual([file, false])
  }
  // A file's row reads as a list's row: its description first, then its name as the kit's grey mono ID, on one line;
  // a file with no description leads with its name in the ink; the lead is the row's walkable link.
  const cell = read("components", "files-table.tsx")
  expect([
    cell.includes("<RowId>{name}</RowId>"),
    cell.includes("<IdName>{name}</IdName>"),
    cell.includes('data-nav-item=""'),
  ]).toEqual([true, true, true])
  // The Prompts page keeps every cell to one line: nothing takes the grid's wrapping back.
  expect(read("pages", "files", "prompts.tsx")).not.toMatch(/\bWRAP\b|<Wrapped/)
  // The errors badge of their Status column is the badge alone.
  expect(read("components", "status.tsx")).not.toContain("Tooltip")
  // Both pages render the shared list page, which holds the resizable grid, its column titles sticking at the top over
  // 36px rows with a light rule under each, and no column line drawn at rest.
  const list = read("components", "file-list.tsx")
  expect([
    list.includes("columnsResizable: true"),
    list.includes("headerSticky: true"),
    list.includes("<DataGridScrollArea"),
  ]).toEqual([true, true, true])
  // 40px rows with no rule between them, a 32px head.
  const grid = read("components", "list-grid.tsx")
  expect([grid.includes("[&_td]:h-10"), grid.includes("[&_th]:h-8"), list.includes("rowBorder: false")]).toEqual([
    true,
    true,
    true,
  ])
  for (const page of pages) expect([page, read(page).includes("<FileListPage")]).toEqual([page, true])
})

test("a prompt's page is the item frame: its name once in the header, no title over its file, a column of cards", () => {
  const client = join(import.meta.dirname, "..", "src", "dashboard", "client")
  const page = readFileSync(join(client, "pages", "prompt", "page.tsx"), "utf-8")
  // The frame carries the path, the mono name and the pill views; no title over the file, the description in Details.
  expect(page).toContain("<DocFrame")
  expect(page).toContain('const PARENTS = [{ label: "Prompts", href: to.prompts() }]')
  expect(page).toContain("heading={null}")
  expect(page).toContain('<PropertyRow label="Description">')
  // The panel is one stack of the shared cards, the status first.
  for (const card of [
    "<PropertyCards>",
    "<StatusCard",
    '<PropertyCard title="Details">',
    "<InputsCard",
    "<UsedByCard",
    "<ProblemsCard",
  ])
    expect([card, page.includes(card)]).toEqual([card, true])
  // The prompt is edited whole in the file editor, as a change's files are; Preview is a view of it, not a tab.
  expect(page).toContain("<FileEditor")
  expect(page).toContain("onViewChange={setFileView}")
  expect(page).not.toContain("<LiveMarkdown")
  expect(page).not.toContain('"preview"')
})

test("a file's line count is its line breaks, and one more when it does not end with one", () => {
  expect(["", "a", "a\n", "a\nb", "a\nb\n", "a\r\nb\r\n", "\n"].map(lineCount)).toEqual([0, 1, 1, 2, 2, 2, 1])
})

test("every file a page edits is the one file editor, which alone mounts the code view and its status bar", () => {
  const client = join(import.meta.dirname, "..", "src", "dashboard", "client")
  const read = (file: string) => readFileSync(join(client, file), "utf-8")
  for (const page of ["pages/workflow/page.tsx", "pages/change/active.tsx", "pages/prompt/page.tsx"]) {
    expect([page, read(page).includes("<FileEditor")]).toEqual([page, true])
    expect([page, read(page).includes("<SaveControls")]).toEqual([page, true])
    expect([page, /EditableCodeView|<LiveMarkdown|<DraftStatus/.test(read(page))]).toEqual([page, false])
  }
})

test("every item page passes its title once to the shared frame, and History is one tab", () => {
  const client = join(import.meta.dirname, "..", "src", "dashboard", "client")
  const read = (file: string) => readFileSync(join(client, file), "utf-8")
  // No page pads a title of its own: its `ItemHeading` or `ChangeHeading` is the frame's `heading`, above every view.
  for (const page of [
    "pages/workflow/page.tsx",
    "pages/prompt/page.tsx",
    "pages/change/active.tsx",
    "pages/change/archived.tsx",
  ]) {
    const text = read(page)
    expect([page, /PROSE_COLUMN\}>\{(title|heading)\}|pt-4 pb-3|pt-5 pb-3|pt-10/.test(text)]).toEqual([page, false])
    for (const match of text.matchAll(/<(ItemHeading|ChangeHeading)\b/g)) {
      const before = text.slice(0, match.index).trimEnd()
      expect([page, match[0], /\bheading=\{[^{}]*$/.test(before)]).toEqual([page, match[0], true])
    }
  }
  for (const page of ["pages/workflow/page.tsx", "pages/prompt/page.tsx"])
    expect([page, read(page).includes("<HistoryTab")]).toEqual([page, true])
})

test("a workflow page's selected card is in its address, steps counted from 1, and read back", () => {
  const cases: [Selection | null, string][] = [
    [null, ""],
    [{ kind: "inputs" }, "step=inputs"],
    [{ kind: "step", index: 0 }, "step=1"],
    [{ kind: "on-fail", index: 2 }, "step=3-on-fail"],
  ]
  for (const [selection, search] of cases) {
    expect(selectionSearch(selection)).toBe(search)
    expect(selectionFromSearch(search)).toEqual(selection)
  }
  for (const unread of ["step=0", "step=x", "step=1-fail", "other=1"]) expect(selectionFromSearch(unread)).toBeNull()
})

test("files are edited whole; the workflow canvas's Markdown values use the one Markdown field", () => {
  const client = join(import.meta.dirname, "..", "src", "dashboard", "client")
  const read = (file: string) => readFileSync(join(client, file), "utf-8")
  // The shared field edits the workflow's Markdown values on its canvas.
  expect(read("components/markdown-field.tsx")).toContain("<LiveMarkdown")
  expect(read("components/workflow-fields.tsx")).toContain("<MarkdownField")
  // A change's tasks and description have no field of their own: they are edited in change.yaml.
  for (const file of ["components/task-list.tsx", "components/change-header.tsx"])
    expect([file, read(file).includes("<MarkdownField")]).toEqual([file, false])
  expect(read("components/workflow-panel.tsx").match(/<DraftMarkdown\b/g)?.length).toBe(2)
  for (const file of ["components/task-list.tsx", "components/change-header.tsx"])
    expect([file, /\bApply\b|<Textarea|<Input\b/.test(read(file))]).toEqual([file, false])
})
