/**
 * A workflow's text as its page shows it (`workflowView`), and the page's edits as the server reads them from a request
 * body (`workflowEditOf`). Pure: no `node:` import.
 */
import type { PromptHeader, WorkflowEdit, WorkflowView } from "../contract"
import { drawWorkflow, isDefaultText } from "./draw"
import { hasAnchors } from "./edit"
import { stepForm, workflowForm } from "./form"

/**
 * The view of a workflow's text: `lines` are its check lines (each without its own file's prefix), `prompts` the
 * prompts of every scope, `project` the workflow's project (`null` for a global one).
 */
export function workflowView(
  text: string,
  lines: readonly string[],
  prompts: readonly PromptHeader[],
  project: string | null,
): WorkflowView {
  const drawn = drawWorkflow(text, lines, prompts, project)
  const drawing = "drawing" in drawn ? drawn.drawing : null
  return {
    drawing,
    reason: "reason" in drawn ? drawn.reason : null,
    default: isDefaultText(text),
    anchors: hasAnchors(text),
    form: workflowForm(text),
    steps: (drawing?.steps ?? []).map((s) => stepForm(text, s.index, prompts, project) ?? { valid: false }),
  }
}

/** The type of one field of an edit. */
type Field =
  | "int"
  | "number?"
  | "string"
  | "string?"
  | "bool"
  | "strings"
  | "delta"
  | "prompt"
  | "prompt?"
  | "string|bool"
  | readonly string[]

/** The fields of each edit, besides its `kind`. */
const EDITS: Record<WorkflowEdit["kind"], Record<string, Field>> = {
  "add-step": { at: "int", prompt: "prompt" },
  "move-step": { index: "int", delta: "delta" },
  "remove-step": { index: "int" },
  "step-prompt": { index: "int", prompt: "prompt" },
  "step-key": { index: "int", key: ["runs-on", "model"], value: "string?" },
  "step-with": { index: "int", name: "string", value: "string", required: "bool" },
  matrix: { index: "int", on: "bool" },
  "matrix-key": { index: "int", name: "string" },
  "matrix-values": { index: "int", values: "strings" },
  "on-fail": { index: "int", prompt: "prompt?" },
  "on-fail-with": { index: "int", name: "string", value: "string", required: "bool" },
  "on-fail-model": { index: "int", value: "string?" },
  tries: { index: "int", tries: "number?" },
  "workflow-key": { key: ["description", "runs-on"], value: "string" },
  default: { on: "bool" },
  "add-input": {},
  "rename-input": { from: "string", to: "string" },
  "remove-input": { name: "string" },
  "input-field": { name: "string", key: ["type", "description", "required", "default"], value: "string|bool" },
}

const isPrompt = (v: unknown): boolean =>
  typeof v === "object" &&
  v !== null &&
  typeof (v as { name?: unknown }).name === "string" &&
  ((v as { project?: unknown }).project === null || typeof (v as { project?: unknown }).project === "string")

/** Whether `v` is of the type `field`. */
function fits(v: unknown, field: Field): boolean {
  if (typeof field !== "string") return typeof v === "string" && field.includes(v)
  switch (field) {
    case "int":
      return Number.isInteger(v)
    case "number?":
      return v === null || (typeof v === "number" && Number.isFinite(v))
    case "string":
      return typeof v === "string"
    case "string?":
      return v === null || typeof v === "string"
    case "bool":
      return typeof v === "boolean"
    case "strings":
      return Array.isArray(v) && v.every((s) => typeof s === "string")
    case "delta":
      return v === -1 || v === 1
    case "prompt":
      return isPrompt(v)
    case "prompt?":
      return v === null || isPrompt(v)
    case "string|bool":
      return typeof v === "string" || typeof v === "boolean"
  }
}

/** The edit a request body holds: its `kind` and that kind's fields, each of its type; `null` for any other value. */
export function workflowEditOf(body: unknown): WorkflowEdit | null {
  if (typeof body !== "object" || body === null || Array.isArray(body)) return null
  const kind = (body as { kind?: unknown }).kind
  if (typeof kind !== "string" || !Object.hasOwn(EDITS, kind)) return null
  const spec = EDITS[kind as WorkflowEdit["kind"]]
  const out: Record<string, unknown> = { kind }
  for (const [key, field] of Object.entries(spec)) {
    const v = (body as Record<string, unknown>)[key]
    if (!fits(v, field)) return null
    out[key] =
      field === "prompt" || (field === "prompt?" && v !== null)
        ? { name: (v as { name: string }).name, project: (v as { project: string | null }).project }
        : v
  }
  return out as WorkflowEdit
}
