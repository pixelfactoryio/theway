/** The text an Empty new workflow or prompt starts with. Pure: no `node:` import. */
import { stringify } from "yaml"
import { VERSION } from "../core/language-schema"

/** A text value as the `yaml` package's `stringify` writes it alone with `lineWidth: 0`, without its final line break. */
export const yamlValue = (value: string): string => stringify(value, { lineWidth: 0 }).replace(/\n$/, "")

/** `POST /api/new-file-text`: the text an Empty new file of `kind` starts with, holding `description`. */
export function emptyText(kind: "workflows" | "prompts", description: string): string {
  const d = yamlValue(description)
  if (kind === "workflows") return `version: ${VERSION}\ndescription: ${d}\nruns-on: agents\nsteps: []\n`
  return `---\ndescription: ${d}\nmodel: opus\n---\n`
}
