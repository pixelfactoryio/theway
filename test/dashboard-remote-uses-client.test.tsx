import { expect, test } from "bun:test"
import { readFileSync } from "node:fs"
import { join } from "node:path"
import { renderToStaticMarkup } from "react-dom/server"
import { Router } from "wouter"
import type { Drawing, StepCard, StepForm } from "../src/dashboard/contract"
import { StepPanel, WorkflowPanel } from "../src/dashboard/client/components/workflow-read-panels"
import { StepEditPanel } from "../src/dashboard/client/components/workflow-step-panel"

const client = join(import.meta.dirname, "..", "src", "dashboard", "client")
const read = (file: string) => readFileSync(join(client, file), "utf-8")

const text = (html: string) =>
  html
    .replace(/<[^>]+>/g, " ")
    .replace(/&quot;/g, '"')
    .replace(/\s+/g, " ")
    .trim()

const FIX = "acme/tools/prompts/fix.md@v1"
const REVIEW = "acme/tools/prompts/review.md@v1"

/** A local step `prompts/implement.md` on agents whose fix is `onFail`. */
const localStep = (onFail: Extract<StepForm, { valid: true }>["onFail"]) =>
  ({
    valid: true,
    uses: "prompts/implement.md",
    prompt: null,
    remote: false,
    runsOn: "agents",
    model: null,
    with: { editable: true, values: [] },
    matrix: { state: "off" },
    onFail,
    tries: 2,
  }) satisfies StepForm

const panel = (form: StepForm) =>
  renderToStaticMarkup(
    <Router ssrPath="/">
      <StepEditPanel
        form={form}
        index={0}
        total={1}
        lines={[]}
        prompts={[]}
        project={null}
        workflowRunsOn="agents"
        onFailCard={false}
        write={() => Promise.resolve(true)}
        onChange={() => {}}
        onRemove={() => {}}
      />
    </Router>,
  )

test("a remote fix shows its ref in a disabled On fail select with no invalid suffix, the YAML note, no with or model; Tries stays", () => {
  const html = panel(
    localStep({ value: FIX, prompt: null, remote: true, with: { editable: true, values: [] }, model: "haiku" }),
  )
  const onFail = html.slice(html.indexOf(">On fail<"))
  expect(onFail).toMatch(new RegExp(`<button[^>]*data-disabled[^>]*>.*${FIX.replaceAll(".", "\\.")}`, "s"))
  expect(html).not.toContain("(invalid)")
  expect(text(onFail)).toContain("Edit this value on the YAML tab.")
  // No `On fail with` group and no `On fail model` row; Tries keeps its control.
  expect(text(html)).not.toContain("On fail with")
  expect(html).not.toContain("on-fail-model")
  expect(html).toContain('aria-disabled="false" aria-label="Increase tries"')
})

test("a local fix the prompts list lacks still shows as invalid, enabled, with no YAML note", () => {
  const html = panel(
    localStep({ value: "gone", prompt: null, remote: false, with: { editable: true, values: [] }, model: null }),
  )
  expect(html).toContain("gone (invalid)")
  expect(text(html.slice(html.indexOf(">On fail<"), html.indexOf(">Tries<")))).not.toContain(
    "Edit this value on the YAML tab.",
  )
})

const card: StepCard = {
  index: 0,
  valid: true,
  name: REVIEW,
  code: true,
  description: "Review it",
  badge: "agents · sonnet",
  target: "agents",
  matrix: null,
  errors: [],
  onFail: null,
  tries: null,
  fields: {
    uses: { source: REVIEW },
    runsOn: null,
    model: null,
    with: null,
    matrix: null,
    onFail: null,
    tries: null,
  },
}

test("the read-only Step card of a remote step shows its ref as its name and its Uses row, with no Change prompt", () => {
  const html = renderToStaticMarkup(
    <Router ssrPath="/">
      <StepPanel step={card} total={1} onFail={false} prompts={[]} project={null} />
    </Router>,
  )
  expect(text(html)).toBe(`Step 1 of 1 ${REVIEW} Uses ${REVIEW}`)
  expect(html).not.toContain("Change prompt")
})

const pointer: Drawing = {
  inputs: [],
  errors: [],
  steps: [],
  description: "Ship a change",
  runsOn: null,
  default: false,
  inputFields: [],
}

test("the read-only Workflow card of a pointer has a Uses row with its ref and no Runs on or Inputs row", () => {
  const ref = "acme/tools/workflows/ship.yaml@v1"
  expect(text(renderToStaticMarkup(<WorkflowPanel drawing={pointer} uses={ref} />))).toBe(
    `Workflow Description Ship a change Uses ${ref} Default No`,
  )
  expect(renderToStaticMarkup(<WorkflowPanel drawing={pointer} uses={ref} />)).toContain(
    `<code class="font-mono text-xs break-all">${ref}</code>`,
  )
  expect(text(renderToStaticMarkup(<WorkflowPanel drawing={pointer} />))).toBe(
    "Workflow Description Ship a change Runs on – Default No Inputs –",
  )
})

test("the page edits no pointer, reads a remote step in the Editor tab with its notice, and keeps the step's menu", () => {
  const page = read("pages/workflow/page.tsx")
  expect(page).toContain("const editable = drawing !== null && !anchors && pointer === null && !yamlTab && !history")
  // A pointer draws no canvas: its ref stands in its place, with the way to the YAML tab, and its details show
  // neither Steps nor Runs on, which are the other workflow's.
  expect(page).toMatch(
    /\) : pointer !== null \? \(\s*<NoCanvas title="This workflow runs a workflow of another repository" openYaml=\{openYaml\}>\s*\{pointer\}\s*<\/NoCanvas>/,
  )
  expect(page).toMatch(/\{pointer === null \? \(\s*<>\s*<PropertyRow label="Steps">/)
  expect(page).toMatch(
    /\{remoteStep \? \(\s*<StateNotice tone="info" title="This step uses a prompt of another repository">\s*Edit it on the YAML tab\.\s*<\/StateNotice>/,
  )
  // A remote step's panel is the read-only StepPanel: neither edit panel is shown for it.
  expect(page).toContain("editable && !remoteStep && step !== null && drawing !== null && view !== null ? (")
  expect(page).toContain("editable && !remoteStep && view?.form != null ? (")
  // The canvas's edits stay while the page is editable: a remote step is still moved and removed from its menu.
  expect(page).toMatch(/const edits: CanvasEdits \| null = editable\s*\?/)
  expect(page).toContain("<WorkflowPanel drawing={drawing} uses={pointer} />")
})
