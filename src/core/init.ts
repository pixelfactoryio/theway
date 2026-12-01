import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { join } from "node:path"
import { writeAtomic } from "./io"
import { parsePromptFile } from "./language"
import { VERSION } from "./language-schema"
import { sha256 } from "./store/files"
import { parseYaml } from "./yaml-text"

/**
 * The folders install ships, relative to the source and the home, with the extension of their files and, for a folder
 * shared with the user's own files, the noun a kept file becomes one of.
 */
const SHIPPED_DIRS: { dir: string; ext: string; shared?: string }[] = [
  { dir: "standards", ext: ".md", shared: "standards" },
  { dir: "templates", ext: ".md" },
  { dir: "workflows", ext: ".yaml", shared: "workflows" },
  { dir: "prompts", ext: ".md", shared: "prompts" },
]
const MANIFEST = ".shipped.json"

type Manifest = Record<string, string>

/** The manifest of the previous install, or undefined when it is missing, unreadable or not valid JSON. */
export function readManifest(home: string): Manifest | undefined {
  try {
    const parsed: unknown = JSON.parse(readFileSync(join(home, MANIFEST), "utf-8"))
    if (parsed === null || typeof parsed !== "object" || Array.isArray(parsed)) return undefined
    return parsed as Manifest
  } catch {
    return undefined
  }
}

function writeManifest(home: string, manifest: Manifest): void {
  writeAtomic(join(home, MANIFEST), `${JSON.stringify(manifest, null, 2)}\n`)
}

/** `<rel>.bak` when it is free or already holds `current`, else the first free `<rel>.bak.<n>`. */
function backupPath(home: string, rel: string, current: Buffer): string {
  const bak = `${rel}.bak`
  if (!existsSync(join(home, bak)) || readFileSync(join(home, bak)).equals(current)) return bak
  for (let n = 1; ; n++) {
    if (!existsSync(join(home, `${bak}.${n}`))) return `${bak}.${n}`
  }
}

/**
 * Retires the files the previous manifest lists under `<dir>/`, except the names `skip` holds: a file that is gone is
 * passed over, an unedited one is removed, an edited one is kept with `Kept your edited <rel>: <why>`.
 */
function retireListed(
  home: string,
  previous: Manifest | undefined,
  dir: string,
  why: (name: string) => string,
  out: string[],
  skip: (name: string) => boolean = () => false,
): void {
  for (const [rel, hash] of Object.entries(previous ?? {})) {
    if (!rel.startsWith(`${dir}/`)) continue
    const name = rel.slice(dir.length + 1)
    if (skip(name)) continue
    const path = join(home, rel)
    if (!existsSync(path)) continue
    if (sha256(readFileSync(path)) === hash) {
      rmSync(path)
      out.push(`Removed ${rel}: theway no longer ships it\n`)
    } else {
      out.push(`Kept your edited ${rel}: ${why(name)}\n`)
    }
  }
}

/** The `version` of a workflow file's text, or undefined when it does not parse as a map. */
function versionOf(text: string): unknown {
  const parsed = parseYaml(text)
  return "root" in parsed && parsed.root instanceof Map ? parsed.root.get("version") : undefined
}

/**
 * The line that follows "Kept your edited <dir>/<name>" when the kept file will no longer work: a workflow that is not
 * the current version, or a prompt with no header whose shipped version has one; else null.
 */
function staleKept(dir: string, name: string, current: Buffer, shipped: Buffer): string | null {
  if (dir === "workflows" && versionOf(current.toString("utf-8")) !== VERSION) {
    const stem = name.slice(0, -".yaml".length)
    return `workflows/${name} is not a ${VERSION} file, so theway does not read it: rewrite it from workflows/${stem}.default.yaml`
  }
  if (
    dir === "prompts" &&
    parsePromptFile(current.toString("utf-8")).header === null &&
    parsePromptFile(shipped.toString("utf-8")).header !== null
  ) {
    const stem = name.slice(0, -".md".length)
    return `prompts/${name} has no header, so the workflows that use it fail: merge your edits into prompts/${stem}.default.md and replace it`
  }
  return null
}

/**
 * Writes the shipped standards, templates, workflows and prompts into `home`: a file the user has not edited is updated,
 * an edited one is kept and the shipped version goes next to it as `<stem>.default.<ext>`.
 * `standards/`, `workflows/` and `prompts/` are shared with the user's own files: a user file with a shipped name is
 * kept, a file theway stops shipping is removed when unedited, and an orphan `.default.<ext>` copy is removed.
 */
function copyShipped(src: string, home: string, out: string[]): void {
  const previous = readManifest(home)
  const manifest: Manifest = {}
  for (const { dir, ext, shared } of SHIPPED_DIRS) {
    const isShared = shared !== undefined
    const stemOf = (name: string) => name.slice(0, -ext.length)
    const defaultExt = `.default${ext}`
    mkdirSync(join(home, dir), { recursive: true })
    const names = readdirSync(join(src, dir), { withFileTypes: true })
      .filter((e) => e.isFile() && e.name.endsWith(ext))
      .map((e) => e.name)
      .sort()
    for (const name of names) {
      const rel = `${dir}/${name}`
      const dst = join(home, rel)
      const shipped = readFileSync(join(src, rel))
      const old = previous?.[rel]
      const sibling = `${dir}/${stemOf(name)}${defaultExt}`
      let removeSibling = true
      let record = true
      if (!existsSync(dst)) {
        writeAtomic(dst, shipped)
      } else {
        const current = readFileSync(dst)
        if (!current.equals(shipped)) {
          if (typeof old === "string" && sha256(current) === old) {
            writeAtomic(dst, shipped)
          } else if (
            typeof old === "string" ||
            (isShared && previous === undefined && rel !== "standards/authority.md")
          ) {
            // Without a manifest, an `authority.md` is the user's own: theway first shipped it long after `.shipped.json`.
            removeSibling = false
            writeAtomic(join(home, sibling), shipped)
            out.push(`Kept your edited ${rel} (shipped version: ${sibling})\n`)
            const stale = staleKept(dir, name, current, shipped)
            if (stale !== null) out.push(`${stale}\n`)
            if ((dir === "standards" || dir === "prompts") && current.toString("utf-8").includes("tasks.md")) {
              out.push(
                `${rel} still names tasks.md: theway now keeps tasks in change.yaml; compare it with ${sibling}\n`,
              )
            }
          } else if (isShared) {
            removeSibling = false
            record = false
            writeAtomic(join(home, sibling), shipped)
            out.push(`Kept your ${rel}: theway now ships a file with that name (its version: ${sibling})\n`)
          } else {
            removeSibling = false
            const bak = backupPath(home, rel, current)
            copyFileSync(dst, join(home, bak))
            writeAtomic(dst, shipped)
            out.push(`Replaced ${rel}; your previous version is in ${bak}\n`)
          }
        }
      }
      if (removeSibling) rmSync(join(home, sibling), { force: true })
      if (record) manifest[rel] = sha256(shipped)
    }
    if (isShared) {
      const why = () => `theway no longer ships it, so it is now one of your ${shared}`
      retireListed(home, previous, dir, why, out, (name) => names.includes(name))
      for (const entry of readdirSync(join(home, dir), { withFileTypes: true })) {
        const file = entry.name
        if (!entry.isFile() || !file.endsWith(defaultExt)) continue
        if (!names.includes(`${file.slice(0, -defaultExt.length)}${ext}`))
          rmSync(join(home, dir, file), { force: true })
      }
    }
  }
  writeManifest(home, manifest)
}

/** The shipped config text with the `    enabled: false` line directly after `  <key>:` turned on for each key in `enabled`. */
function enableStandards(text: string, enabled: readonly string[]): string {
  const lines = text.split("\n")
  for (let i = 0; i < lines.length - 1; i++) {
    if (lines[i + 1] !== "    enabled: false") continue
    if (enabled.some((key) => lines[i] === `  ${key}:`)) lines[i + 1] = "    enabled: true"
  }
  return lines.join("\n")
}

/**
 * Copies the shipped config, standards, templates, workflows and prompts into `home`; a new `config.yaml` has the
 * `enabled` standards on. Returns the progress lines, each with its newline, and the message of the error that stopped
 * it, after the lines written before it.
 */
export function init(
  src: string,
  home: string,
  enabled: readonly string[] = [],
): { lines: string[]; error: string | null } {
  const lines: string[] = []
  try {
    mkdirSync(home, { recursive: true })
    copyFileSync(join(src, "config.yaml"), join(home, "config.default.yaml"))
    if (existsSync(join(home, "config.yaml"))) {
      lines.push("Kept existing config.yaml (shipped defaults: config.default.yaml)\n")
    } else if (enabled.length === 0) {
      copyFileSync(join(src, "config.yaml"), join(home, "config.yaml"))
    } else {
      writeFileSync(
        join(home, "config.yaml"),
        enableStandards(readFileSync(join(src, "config.yaml"), "utf-8"), enabled),
      )
    }
    copyShipped(src, home, lines)
  } catch (e) {
    return { lines, error: (e as Error).message }
  }
  lines.push(`Initialized ${home}\n`)
  return { lines, error: null }
}
