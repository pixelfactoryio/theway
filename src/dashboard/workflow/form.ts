/** What the workflow page's panels read from a workflow's text. Pure: no `node:` import. */
import { isMap, isScalar, isSeq, type Pair, parseDocument, type YAMLMap } from "yaml"
import { promptRef } from "../../core/language-schema"
import type {
  InputForm,
  MatrixForm,
  PromptHeader,
  PromptKey,
  StepForm,
  TextValue,
  WithForm,
  WorkflowForm,
} from "../contract"
import { findPrompt } from "../find-prompt"
import { isNull, keyOf, node, sourceOf } from "./yaml-nodes"

/** A select's value: `null` when absent, else the value as written (a scalar's text, or the node's source). */
function selectValue(text: string, node: unknown, present: boolean): string | null {
  if (!present) return null
  if (isScalar(node)) return node.value === null ? sourceOf(text, node) : String(node.value)
  return sourceOf(text, node)
}

/** A text field's value: a scalar's text (`""` for null), `null` for a map or a list. */
function textValue(node: unknown): TextValue {
  if (node === undefined || isNull(node)) return ""
  if (isScalar(node)) return String(node.value)
  return null
}

function withForm(map: YAMLMap): WithForm {
  const w = node(map, "with")
  if (map.has("with") && !isMap(w) && !isNull(w)) return { editable: false }
  const values = isMap(w) ? w.items.map((p) => ({ key: keyOf(p), value: textValue(p.value) })) : []
  return { editable: true, values }
}

function matrixForm(step: YAMLMap): MatrixForm {
  if (!step.has("matrix")) return { state: "off" }
  const m = node(step, "matrix")
  if (!isMap(m) || m.items.length !== 1) return { state: "other" }
  const pair = m.items[0] as Pair
  if (!isScalar(pair.key)) return { state: "other" }
  const key = String(pair.key.value)
  if (isNull(pair.value)) return { state: "edit", key, values: [] }
  if (isSeq(pair.value) && pair.value.items.every((v) => isScalar(v) && typeof v.value === "string")) {
    return { state: "edit", key, values: pair.value.items.map((v) => String((v as { value: unknown }).value)) }
  }
  return { state: "other" }
}

/** Step `index` of a workflow's text as the step panel shows it; `null` when the text has no such step. */
export function stepForm(
  text: string,
  index: number,
  prompts: readonly PromptHeader[],
  project: string | null,
): StepForm | null {
  const doc = parseDocument(text, { logLevel: "silent" })
  const root = doc.contents
  if (!isMap(root)) return null
  const seq = node(root, "steps")
  if (!isSeq(seq) || index < 0 || index >= seq.items.length) return null
  const step = seq.items[index]
  if (!isMap(step)) return { valid: false }
  const find = (v: unknown): PromptKey | null => {
    const name = promptRef(v)
    const row = name === null ? null : findPrompt(prompts, project, name)
    return row === null ? null : { name: row.name, project: row.project }
  }
  const usesNode = node(step, "uses")
  const uses = step.has("uses")
    ? isScalar(usesNode) && usesNode.value !== null
      ? String(usesNode.value)
      : sourceOf(text, usesNode)
    : null

  let onFail: Extract<StepForm, { valid: true }>["onFail"] = null
  if (step.has("on-fail")) {
    const of = node(step, "on-fail")
    if (isMap(of)) {
      const u = node(of, "uses")
      const raw = isScalar(u) ? u.value : undefined
      const name = promptRef(raw)
      onFail = {
        value: !of.has("uses") ? "" : (name ?? selectValue(text, u, true) ?? ""),
        prompt: find(raw),
        with: withForm(of),
        model: selectValue(text, node(of, "model"), of.has("model")),
      }
    } else {
      const raw = isScalar(of) ? of.value : undefined
      const name = promptRef(raw)
      onFail = {
        value: name ?? selectValue(text, of, true) ?? "",
        prompt: find(raw),
        with: { editable: true, values: [] },
        model: null,
      }
    }
  }
  const triesNode = node(step, "tries")
  const t = isScalar(triesNode) ? triesNode.value : undefined
  const tries = !step.has("tries") ? null : typeof t === "number" && Number.isFinite(t) ? t : "bad"
  return {
    valid: true,
    uses,
    prompt: find(isScalar(usesNode) ? usesNode.value : undefined),
    runsOn: selectValue(text, node(step, "runs-on"), step.has("runs-on")),
    model: selectValue(text, node(step, "model"), step.has("model")),
    with: withForm(step),
    matrix: matrixForm(step),
    onFail,
    tries,
  }
}

/** A workflow's text as the workflow panel shows it; `null` when its root is not a map. */
export function workflowForm(text: string): WorkflowForm | null {
  const doc = parseDocument(text, { logLevel: "silent" })
  const root = doc.contents
  if (!isMap(root)) return null
  const def = node(root, "default")
  const defValue = isScalar(def) ? def.value : undefined
  const inputs = node(root, "inputs")
  const inputsEditable = !root.has("inputs") || isMap(inputs) || isNull(inputs)
  const list: InputForm[] = isMap(inputs)
    ? inputs.items.map((p): InputForm => {
        const d = p.value
        const name = keyOf(p)
        if (!isMap(d)) {
          const editable = isNull(d)
          return {
            name,
            editable,
            type: "text",
            description: editable ? "" : null,
            required: editable ? false : null,
            default: editable ? "" : null,
          }
        }
        const req = node(d, "required")
        const reqValue = !d.has("required") ? false : isScalar(req) && typeof req.value === "boolean" ? req.value : null
        return {
          name,
          editable: true,
          type: d.has("type") ? selectValue(text, node(d, "type"), true) : "text",
          description: textValue(node(d, "description")),
          required: reqValue,
          default: textValue(node(d, "default")),
        }
      })
    : []
  return {
    description: textValue(node(root, "description")),
    runsOn: selectValue(text, node(root, "runs-on"), root.has("runs-on")),
    default: !root.has("default") ? false : typeof defValue === "boolean" ? defValue : null,
    inputsEditable,
    inputs: list,
  }
}
