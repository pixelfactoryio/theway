/**
 * Writes `dist/licenses/THIRD-PARTY-NOTICES.txt`: the licence of every package bundled into the dashboard client and
 * the CLI (read from the build's bun metafiles) and of the packages `globals.css` imports, then of every crate the
 * binary ships (read from `cargo metadata`). Run last in `build`.
 */
import { spawnSync } from "node:child_process"
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs"
import { dirname, join } from "node:path"

const ROOT = join(import.meta.dirname, "..")
const METAFILES = ["src/dashboard/generated/app.meta.json", "src/dashboard/generated/cli.meta.json"]
const GLOBALS_CSS = join(ROOT, "src", "dashboard", "client", "styles", "globals.css")
const NOTICES = join(ROOT, "dist", "licenses", "THIRD-PARTY-NOTICES.txt")
const NO_LICENCE_FILE = "No licence file is included in the package."
const SEPARATOR = "-".repeat(80)

/** A failure the script reports as `third-party-notices: <name>: <reason>`. */
class NoticeError extends Error {
  constructor(name: string, reason: string) {
    super(`third-party-notices: ${name}: ${reason}`)
  }
}

/** The package a path or specifier names: the segment after its last `node_modules/`, two when scoped. */
function packageName(path: string): string {
  const at = path.lastIndexOf("node_modules/")
  const parts = (at === -1 ? path : path.slice(at + "node_modules/".length)).split("/")
  return parts[0].startsWith("@") ? `${parts[0]}/${parts[1]}` : parts[0]
}

/** The sorted names of the packages of both bundles and of the `@import`/`@plugin` specifiers of `globals.css`. */
export function collectPackages(): string[] {
  const names = new Set<string>()
  for (const file of METAFILES) {
    const path = join(ROOT, file)
    if (!existsSync(path)) throw new NoticeError(file, "metafile not found, run the build first")
    const meta = JSON.parse(readFileSync(path, "utf-8")) as { inputs: Record<string, unknown> }
    for (const input of Object.keys(meta.inputs)) {
      if (input.includes("node_modules/")) names.add(packageName(input))
    }
  }
  const css = readFileSync(GLOBALS_CSS, "utf-8")
  for (const m of css.matchAll(/^@(?:import|plugin)\s+["']([^"']+)["']/gm)) names.add(packageName(m[1]))
  return [...names].sort()
}

/** The sorted names of the regular files of a folder that look like a licence. */
function licenceFiles(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true })
    .filter((e) => e.isFile())
    .map((e) => e.name)
    .filter((n) => {
      const lower = n.toLowerCase()
      return ["license", "licence", "copying"].some((p) => lower.startsWith(p)) || lower.endsWith("license.txt")
    })
    .sort()
}

/** A crate the binary ships: its name, version, `license` field as written and manifest folder. */
export type Crate = { name: string; version: string; license: string | null; dir: string }

type Metadata = {
  packages: { id: string; name: string; version: string; license: string | null; manifest_path: string }[]
  resolve: { root: string; nodes: { id: string; deps: { pkg: string; dep_kinds: { kind: string | null }[] }[] }[] }
}

/**
 * The crates reachable from `theway` through normal dependencies, on every platform, without dev or build
 * dependencies, sorted by name then version.
 */
export function collectCrates(): Crate[] {
  const args = ["metadata", "--format-version", "1", "--locked", "--manifest-path", join(ROOT, "cli", "Cargo.toml")]
  const cargo = spawnSync("cargo", args, { cwd: ROOT, encoding: "utf-8", maxBuffer: 1 << 30 })
  if (cargo.error) throw new NoticeError("cargo metadata", cargo.error.message)
  if (cargo.status !== 0) throw new NoticeError("cargo metadata", cargo.stderr.trim())
  const meta = JSON.parse(cargo.stdout) as Metadata
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]))
  const reached = new Set<string>()
  const queue = [meta.resolve.root]
  while (queue.length > 0) {
    for (const dep of nodes.get(queue.pop() as string)?.deps ?? []) {
      if (!dep.dep_kinds.some((k) => k.kind === null) || reached.has(dep.pkg)) continue
      reached.add(dep.pkg)
      queue.push(dep.pkg)
    }
  }
  reached.delete(meta.resolve.root)
  return meta.packages
    .filter((p) => reached.has(p.id))
    .map((p) => ({ name: p.name, version: p.version, license: p.license, dir: dirname(p.manifest_path) }))
    .sort((a, b) => a.name.localeCompare(b.name, "en") || a.version.localeCompare(b.version, "en", { numeric: true }))
}

/** The notice block of one crate: its header line, a blank line, then its licence texts. */
function crateBlock(crate: Crate): string {
  const files = licenceFiles(crate.dir)
  const text =
    files.length > 0
      ? files.map((f) => readFileSync(join(crate.dir, f), "utf-8").trimEnd()).join("\n\n")
      : NO_LICENCE_FILE
  return `${crate.name}@${crate.version} — ${crate.license}\n\n${text}`
}

/** The notice block of one package: its header line, a blank line, then its licence text. */
function block(name: string): string {
  const dir = join(ROOT, "node_modules", name)
  const manifest = join(dir, "package.json")
  if (!existsSync(manifest)) throw new NoticeError(name, "package.json not found")
  const pkg = JSON.parse(readFileSync(manifest, "utf-8")) as { version: string; license?: string }
  const file = licenceFiles(dir)[0]
  const text = file ? readFileSync(join(dir, file), "utf-8").trimEnd() : NO_LICENCE_FILE
  return `${name}@${pkg.version} — ${pkg.license}\n\n${text}`
}

if (import.meta.main) {
  try {
    const notices = [...collectPackages().map(block), ...collectCrates().map(crateBlock)].join(`\n\n${SEPARATOR}\n\n`)
    mkdirSync(join(ROOT, "dist", "licenses"), { recursive: true })
    writeFileSync(NOTICES, `${notices}\n`, "utf-8")
  } catch (err) {
    if (!(err instanceof NoticeError)) throw err
    console.error(err.message)
    process.exit(1)
  }
}
