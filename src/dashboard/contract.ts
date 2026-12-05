/**
 * The bodies of the dashboard's HTTP API, which the binary's server answers: each body is a zod schema and its type is
 * inferred from it. The client parses every answer it reads with its schema. It imports only zod, so the client bundle
 * can import it.
 */
import { z } from "zod"

/** One task of a change. */
export type ChangeTask = { text: string; done: boolean }

/** One task of a change; its shape is `ChangeTask`. */
export const ChangeTaskSchema = z.object({ text: z.string(), done: z.boolean() }) satisfies z.ZodType<ChangeTask>

/** The status of an active change, or `archived`. */
export const StatusSchema = z.enum(["invalid", "in-progress", "not-started", "ready", "archived"])
export type Status = z.infer<typeof StatusSchema>

/** One active change of `GET /api/projects/:key/changes`. */
export const ActiveChangeSchema = z.object({
  id: z.string(),
  description: z.string().nullable(),
  status: StatusSchema.exclude(["archived"]),
  done: z.number(),
  total: z.number(),
  issues: z.array(z.string()),
  updated: z.string(),
})
export type ActiveChange = z.infer<typeof ActiveChangeSchema>

/**
 * One archived change of `GET /api/projects/:key/changes`: `date` from its folder's name, `updated` the modification
 * time of its `change.yaml` (when it was archived, for a change left untouched since), which orders one day's archives.
 */
export const ArchivedChangeSchema = z.object({ dir: z.string(), id: z.string(), date: z.string(), updated: z.string() })
export type ArchivedChange = z.infer<typeof ArchivedChangeSchema>

/** The body of `GET /api/projects/:key/changes`: active by ID, archived newest first (by date, then by `updated`). */
export const ChangeListSchema = z.object({
  active: z.array(ActiveChangeSchema),
  archived: z.array(ArchivedChangeSchema),
})
export type ChangeList = z.infer<typeof ChangeListSchema>

/** One ordinal of a series. `archived` is the archive reference of an archived member, opaque to the client. */
export const SeriesMemberSchema = z.object({
  ordinal: z.string(),
  /** The member's change ID; for an empty ordinal, the ID it would have. */
  id: z.string(),
  active: z.string().nullable(),
  archived: z.string().nullable(),
  status: StatusSchema.nullable(),
  done: z.number().nullable(),
  total: z.number().nullable(),
})
export type SeriesMember = z.infer<typeof SeriesMemberSchema>

/** The body of `GET /api/projects/:key/changes/:id` and `…/changes/archive/:dir`. */
export const ChangeDetailSchema = z.object({
  id: z.string(),
  /** The date of an archived change, `null` when active. */
  archived: z.string().nullable(),
  /** The archive reference of an archived change (its `…/changes/archive/:dir`), `null` when active. */
  ref: z.string().nullable(),
  description: z.string().nullable(),
  status: StatusSchema,
  done: z.number(),
  total: z.number(),
  issues: z.array(z.string()),
  tasks: z.array(ChangeTaskSchema),
  /** The modification time of `change.yaml`, or of the folder when the file is missing, as an ISO string. */
  updated: z.string(),
  folder: z.string(),
  /** Each file's `version` (the SHA-256 of its bytes) on an active change only. */
  files: z.array(z.object({ name: z.string(), text: z.string(), version: z.string().optional() })),
  /** On an active change only: its `change.yaml`, `null` when it has none. */
  /** The active change's `change.yaml`: its text, version and lines. */
  changeFile: z
    .object({ text: z.string(), version: z.string(), errors: z.array(z.lazy(() => FileErrorSchema)) })
    .nullable()
    .optional(),
  series: z.object({ id: z.string(), members: z.array(SeriesMemberSchema) }).nullable(),
})
export type ChangeDetail = z.infer<typeof ChangeDetailSchema>

/** One row of `GET /api/workflows`. */
export const WorkflowRowSchema = z.object({
  name: z.string(),
  project: z.string().nullable(),
  description: z.string().nullable(),
  default: z.boolean(),
  steps: z.number().nullable(),
  runsOn: z.enum(["agents", "session", "mixed"]).nullable(),
  errors: z.array(z.string()),
})
export type WorkflowRow = z.infer<typeof WorkflowRowSchema>

/** The body of `GET /api/workflows`. */
export const WorkflowListSchema = z.object({ folder: z.string(), workflows: z.array(WorkflowRowSchema) })
export type WorkflowList = z.infer<typeof WorkflowListSchema>

/** One use of a prompt by a workflow file, as written. */
export const UseSchema = z.object({
  workflow: z.string(),
  project: z.string().nullable(),
  step: z.number(),
  as: z.enum(["step", "on-fail", "value"]),
})
export type Use = z.infer<typeof UseSchema>

/** One input of a prompt's header, in the header's order. */
export const PromptInputRowSchema = z.object({
  name: z.string(),
  required: z.boolean(),
  default: z.string().nullable(),
  description: z.string(),
})
export type PromptInputRow = z.infer<typeof PromptInputRowSchema>

/** One row of `GET /api/prompts`. */
export const PromptRowSchema = z.object({
  name: z.string(),
  project: z.string().nullable(),
  description: z.string().nullable(),
  model: z.string().nullable(),
  header: z.boolean(),
  inputs: z.array(PromptInputRowSchema),
  errors: z.array(z.string()),
  usedBy: z.array(UseSchema),
})
export type PromptRow = z.infer<typeof PromptRowSchema>

/** What reading a workflow needs of a prompt: its name, project and header fields. */
export type PromptHeader = Pick<PromptRow, "name" | "project" | "description" | "model" | "inputs">

/** The body of `GET /api/prompts`. */
export const PromptListSchema = z.object({ folder: z.string(), prompts: z.array(PromptRowSchema) })
export type PromptList = z.infer<typeof PromptListSchema>

/** A check line of a file, with the line of the file it names (from 1), `null` when it names none. */
export const FileErrorSchema = z.object({ text: z.string(), line: z.number().nullable() })
export type FileError = z.infer<typeof FileErrorSchema>

/** The body of a file route. */
export const FileBodySchema = z.object({
  name: z.string(),
  project: z.string().nullable(),
  path: z.string(),
  text: z.string(),
  version: z.string(),
  errors: z.array(FileErrorSchema),
  usedBy: z.array(UseSchema).optional(),
  /** A workflow's view of its text. */
  view: z.lazy(() => WorkflowViewSchema).optional(),
})
export type FileBody = z.infer<typeof FileBodySchema>

/** The body of `POST /api/check`: the draft's lines, for a prompt its header fields, for a workflow its view. */
export const CheckBodySchema = z.object({
  errors: z.array(FileErrorSchema),
  view: z.lazy(() => WorkflowViewSchema).optional(),
  ...PromptRowSchema.pick({ header: true, description: true, model: true, inputs: true }).partial().shape,
})
export type CheckBody = z.infer<typeof CheckBodySchema>

// ---------------------------------------------------------------------------------------------------------------------
// A workflow as the server reads it from a text: the canvas's drawing, the panels' forms, and the edits the page sends.

/** A value as a panel shows it: a prompt reference (a link), or its YAML source text. */
export const ShownSchema = z.union([z.object({ prompt: z.string() }), z.object({ source: z.string() })])
export type Shown = z.infer<typeof ShownSchema>

/** A `with` as a card's panel lists it: one row per key with its source text, or the whole source text. */
const WithRowsSchema = z.union([
  z.array(z.object({ key: z.string(), value: z.string() })),
  z.object({ source: z.string() }),
])

/** The on-fail card of a step. */
export const OnFailCardSchema = z.object({
  /** The on-fail prompt's name, or the YAML source text naming the card. */
  name: z.string(),
  /** Whether `name` is YAML source text (shown in the code font). */
  code: z.boolean(),
  description: z.string().nullable(),
  badge: z.string().nullable(),
  errors: z.array(z.string()),
  uses: ShownSchema.nullable(),
  with: WithRowsSchema.nullable(),
  model: z.string().nullable(),
})
export type OnFailCard = z.infer<typeof OnFailCardSchema>

/** One step's card. */
export const StepCardSchema = z.object({
  /** 0-based, as `steps[N]` counts. */
  index: z.number(),
  /** `false` for a step that is not a map: "Invalid step". */
  valid: z.boolean(),
  name: z.string(),
  code: z.boolean(),
  description: z.string().nullable(),
  badge: z.string().nullable(),
  /**
   * Where the step runs: its `runs-on` when valid, the workflow's when absent; `null` for an invalid value, an invalid
   * step, or when neither names one.
   */
  target: z.enum(["session", "agents"]).nullable(),
  /** `matrix · N`, `matrix`, or `null` without one. */
  matrix: z.string().nullable(),
  errors: z.array(z.string()),
  onFail: OnFailCardSchema.nullable(),
  /** The `tries` as written, `null` when not set. */
  tries: z.string().nullable(),
  fields: z.object({
    uses: ShownSchema.nullable(),
    runsOn: z.string().nullable(),
    model: z.string().nullable(),
    with: WithRowsSchema.nullable(),
    matrix: z
      .union([z.object({ key: z.string(), values: z.array(z.string()) }), z.object({ source: z.string() })])
      .nullable(),
    onFail: ShownSchema.nullable(),
    tries: z.string().nullable(),
  }),
})
export type StepCard = z.infer<typeof StepCardSchema>

/** A workflow input as the Workflow panel lists it. */
const InputFieldSchema = z.object({
  name: z.string(),
  type: z.string(),
  required: z.boolean(),
  default: z.string().nullable(),
  description: z.string(),
})

/** A workflow file drawn: its Inputs card, its steps, and its workflow-level fields. */
export const DrawingSchema = z.object({
  /** The Inputs card's second row: the input names, `[]` for "No input". */
  inputs: z.array(z.string()),
  /** The workflow's own lines (neither `steps[` nor another file's prefix): the Inputs card's and the Workflow panel's. */
  errors: z.array(z.string()),
  steps: z.array(StepCardSchema),
  description: z.string().nullable(),
  runsOn: z.string().nullable(),
  default: z.boolean(),
  inputFields: z.array(InputFieldSchema),
})
export type Drawing = z.infer<typeof DrawingSchema>

/** A text control's value: its text, or `null` when the control cannot show it (disabled, written by nothing). */
const TextValueSchema = z.string().nullable()
export type TextValue = z.infer<typeof TextValueSchema>

/** The fields of a `with` map: each key's text value, in the map's order. */
export const WithFormSchema = z.union([
  /** No `with`, a null one, or a map. */
  z.object({ editable: z.literal(true), values: z.array(z.object({ key: z.string(), value: TextValueSchema })) }),
  /** A `with` that is neither a map nor null: its fields are disabled. */
  z.object({ editable: z.literal(false) }),
])
export type WithForm = z.infer<typeof WithFormSchema>

/** The `matrix` as the form shows it. */
export const MatrixFormSchema = z.union([
  z.object({ state: z.literal("off") }),
  z.object({ state: z.literal("edit"), key: z.string(), values: z.array(z.string()) }),
  z.object({ state: z.literal("other") }),
])
export type MatrixForm = z.infer<typeof MatrixFormSchema>

/** A prompt of the prompts list, by its name and project. */
const PromptKeySchema = z.object({ name: z.string(), project: z.string().nullable() })
export type PromptKey = z.infer<typeof PromptKeySchema>

/** The on-fail as the form shows it. */
const OnFailFormSchema = z.object({
  /** The prompt name its `uses` names, else the value as written (an invalid option), `""` for a map with no `uses`. */
  value: z.string(),
  /** The prompt it names, found in the workflow's context; `null` when none is. */
  prompt: PromptKeySchema.nullable(),
  /** Its `uses` names a prompt of another repository (`<owner>/<repo>/<path>.md@<ref>`), locked or not. */
  remote: z.boolean(),
  with: WithFormSchema,
  model: z.string().nullable(),
})

/** A step as the step panel shows it. */
export const StepFormSchema = z.union([
  z.object({ valid: z.literal(false) }),
  z.object({
    valid: z.literal(true),
    /** `uses` as written; `null` when missing. */
    uses: z.string().nullable(),
    /** The prompt its `uses` names, found in the workflow's context; `null` when none is. */
    prompt: PromptKeySchema.nullable(),
    /** Its `uses` names a prompt of another repository (`<owner>/<repo>/<path>.md@<ref>`), locked or not. */
    remote: z.boolean(),
    runsOn: z.string().nullable(),
    model: z.string().nullable(),
    with: WithFormSchema,
    matrix: MatrixFormSchema,
    onFail: OnFailFormSchema.nullable(),
    /**
     * `tries`: the number as written, in range or not (the field shows it, its error marks it); `null` when absent;
     * `"bad"` for a value that is not a finite number, which its control cannot show.
     */
    tries: z.union([z.number(), z.null(), z.literal("bad")]),
  }),
])
export type StepForm = z.infer<typeof StepFormSchema>

/** One input as the workflow panel shows it; a field `null` cannot be shown by its control. */
export const InputFormSchema = z.object({
  name: z.string(),
  /** False for a declaration that is neither a map nor null: its fields are disabled. */
  editable: z.boolean(),
  type: z.string().nullable(),
  description: TextValueSchema,
  required: z.boolean().nullable(),
  default: TextValueSchema,
})
export type InputForm = z.infer<typeof InputFormSchema>

/** The workflow's own keys as the workflow panel shows them. */
export const WorkflowFormSchema = z.object({
  description: TextValueSchema,
  runsOn: z.string().nullable(),
  /** `null`: a value the switch cannot show. */
  default: z.boolean().nullable(),
  /** False for an `inputs` that is neither a map nor null: its fields and Add input are disabled. */
  inputsEditable: z.boolean(),
  inputs: z.array(InputFormSchema),
})
export type WorkflowForm = z.infer<typeof WorkflowFormSchema>

/**
 * A workflow's text as its page shows it: the drawing, or the reason it cannot be drawn; whether it sets the default
 * (read from the text, so a default file that cannot be drawn still carries its badge); whether it holds an anchor or an
 * alias (the canvas then edits nothing); the Workflow panel's form (`null` when the root is not a map), each step's
 * form, in the order of `steps`, and the root `uses` of a workflow that points to a workflow of another repository.
 */
export const WorkflowViewSchema = z.object({
  drawing: DrawingSchema.nullable(),
  reason: z.string().nullable(),
  default: z.boolean(),
  anchors: z.boolean(),
  form: WorkflowFormSchema.nullable(),
  steps: z.array(StepFormSchema),
  /** The root `uses` as written when it names a workflow of another repository (`<owner>/<repo>/<path>.yaml@<ref>`), else `null`. */
  uses: z.string().nullable(),
})
export type WorkflowView = z.infer<typeof WorkflowViewSchema>

const index = z.number().int()

/** One edit the workflow page makes to a workflow's text; steps are named by their 0-based position. */
export const WorkflowEditSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("add-step"), at: index, prompt: PromptKeySchema }),
  z.object({ kind: z.literal("move-step"), index, delta: z.union([z.literal(-1), z.literal(1)]) }),
  z.object({ kind: z.literal("remove-step"), index }),
  z.object({ kind: z.literal("step-prompt"), index, prompt: PromptKeySchema }),
  z.object({ kind: z.literal("step-key"), index, key: z.enum(["runs-on", "model"]), value: z.string().nullable() }),
  z.object({ kind: z.literal("step-with"), index, name: z.string(), value: z.string(), required: z.boolean() }),
  z.object({ kind: z.literal("matrix"), index, on: z.boolean() }),
  z.object({ kind: z.literal("matrix-key"), index, name: z.string() }),
  z.object({ kind: z.literal("matrix-values"), index, values: z.array(z.string()) }),
  z.object({ kind: z.literal("on-fail"), index, prompt: PromptKeySchema.nullable() }),
  z.object({ kind: z.literal("on-fail-with"), index, name: z.string(), value: z.string(), required: z.boolean() }),
  z.object({ kind: z.literal("on-fail-model"), index, value: z.string().nullable() }),
  z.object({ kind: z.literal("tries"), index, tries: z.number().nullable() }),
  z.object({ kind: z.literal("workflow-key"), key: z.enum(["description", "runs-on"]), value: z.string() }),
  z.object({ kind: z.literal("default"), on: z.boolean() }),
  z.object({ kind: z.literal("add-input") }),
  z.object({ kind: z.literal("rename-input"), from: z.string(), to: z.string() }),
  z.object({ kind: z.literal("remove-input"), name: z.string() }),
  z.object({
    kind: z.literal("input-field"),
    name: z.string(),
    key: z.enum(["type", "description", "required", "default"]),
    value: z.union([z.string(), z.boolean()]),
  }),
])
export type WorkflowEdit = z.infer<typeof WorkflowEditSchema>

/** The body of `POST /api/workflows/edit`: the edited text, its lines and its view. */
export const WorkflowEditedSchema = z.object({
  text: z.string(),
  errors: z.array(FileErrorSchema),
  view: WorkflowViewSchema,
})
export type WorkflowEdited = z.infer<typeof WorkflowEditedSchema>

/** The body of `POST /api/new-file-text`: the text an Empty new file starts with. */
export const NewFileTextSchema = z.object({ text: z.string() })

/** The body of a change file's check: its lines. */
export const ChangeCheckSchema = z.object({ errors: z.array(FileErrorSchema) })

/** One project of `GET /api/projects`: its key, label, number of active changes and folder (`null` when not found). */
export const ProjectSchema = z.object({
  key: z.string(),
  label: z.string(),
  active: z.number(),
  path: z.string().nullable(),
})
export type Project = z.infer<typeof ProjectSchema>

/** The body of `GET /api/projects`. */
export const ProjectListSchema = z.object({ projects: z.array(ProjectSchema), start: z.string().nullable() })
export type ProjectList = z.infer<typeof ProjectListSchema>

/** One version of `GET …/history`. */
export const VersionSchema = z.object({ id: z.string(), at: z.string(), added: z.number(), removed: z.number() })
export type Version = z.infer<typeof VersionSchema>

/** The body of `GET …/history`: the versions, newest first. */
export const VersionListSchema = z.object({ versions: z.array(VersionSchema) })
export type VersionList = z.infer<typeof VersionListSchema>

/** The body of `GET …/history/:id`. */
export const VersionTextSchema = z.object({ text: z.string() })
export type VersionText = z.infer<typeof VersionTextSchema>

/** The body of a successful write or restore: the file's new version. */
export const SavedSchema = z.object({ version: z.string() })
export type Saved = z.infer<typeof SavedSchema>

/** The body of an error answer. */
export const ErrorBodySchema = z.object({ error: z.string() })
export type ErrorBody = z.infer<typeof ErrorBodySchema>

/** The body of a 409 write: why it was refused, and the file's version on disk (`null`: the file is absent). */
export const ConflictBodySchema = z.object({ error: z.string(), version: z.string().nullable() })
export type ConflictBody = z.infer<typeof ConflictBodySchema>

/** Whether a list holds no value twice. */
const distinct = (values: string[]): boolean => new Set(values).size === values.length

/** An entry of the sidebar's `pinned` and `recent`: `project:<key>` or `group:<id>`. */
const SidebarIdSchema = z.string().regex(/^(?:project:.+|group:.{1,80})$/)

/** A hand-made group of the sidebar: its id, its name (trimmed) and the keys of its projects. */
export const DashboardGroupSchema = z.strictObject({
  id: z.string().min(1).max(80),
  name: z.string().trim().min(1).max(80),
  projects: z.array(z.string().min(1)),
})
export type DashboardGroup = z.infer<typeof DashboardGroupSchema>

/**
 * The body of `GET` and `PUT /api/dashboard`, kept in `<home>/dashboard.json`: the sidebar's pinned entries, its groups
 * (a project key in one group at most), the recently opened entries, newest first, and the dismissed grouping
 * suggestions' keys.
 */
export const DashboardSettingsSchema = z.strictObject({
  pinned: z.array(SidebarIdSchema).max(50).refine(distinct, "duplicate id"),
  groups: z
    .array(DashboardGroupSchema)
    .max(50)
    .refine((groups) => distinct(groups.map((g) => g.id)), "duplicate group id")
    .refine((groups) => distinct(groups.flatMap((g) => g.projects)), "a project key is in more than one group"),
  recent: z.array(SidebarIdSchema).max(10).refine(distinct, "duplicate id"),
  dismissed: z.array(z.string()).max(200),
})
export type DashboardSettings = z.infer<typeof DashboardSettingsSchema>
