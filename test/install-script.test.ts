import { afterAll, expect, test } from "bun:test"
import { spawnSync } from "node:child_process"
import { createHash } from "node:crypto"
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"

const SCRIPT = readFileSync(join(import.meta.dirname, "..", "scripts", "install.sh"), "utf-8")
const LATEST = "https://github.com/pixelfactoryio/theway/releases/latest/download"
const ROOT = mkdtempSync(join(tmpdir(), "theway-install-script-"))
afterAll(() => rmSync(ROOT, { recursive: true, force: true }))

/** A stub `ldd` as musl ships it: `ldd --version` names musl on stderr and exits 1. */
const MUSL_LDD = 'echo "musl libc (x86_64)" >&2\nexit 1'

/**
 * The supported `uname -s`/`uname -m` pairs, with the body of a stub `ldd` (none when undefined), and the target each
 * one downloads.
 */
const PLATFORMS: [string, string, string | undefined, string][] = [
  ["Darwin", "arm64", undefined, "aarch64-apple-darwin"],
  ["Darwin", "x86_64", undefined, "x86_64-apple-darwin"],
  ["Linux", "x86_64", undefined, "x86_64-unknown-linux-gnu"],
  ["Linux", "aarch64", undefined, "aarch64-unknown-linux-gnu"],
  ["Linux", "x86_64", MUSL_LDD, "x86_64-unknown-linux-musl"],
  ["Linux", "aarch64", MUSL_LDD, "aarch64-unknown-linux-musl"],
]

/** The path of a command on the test machine, or undefined; always undefined where there is no `/bin/sh`. */
const which = (cmd: string): string | undefined =>
  (spawnSync("/bin/sh", ["-c", `command -v ${cmd}`], { encoding: "utf-8" }).stdout ?? "").trim() || undefined

/** The commands the script calls besides `uname` and `curl`; `gzip` is the one GNU tar runs for `-z`. */
const TOOLS = ["tar", "gzip", "mktemp", "rm", "awk", "sha256sum", "shasum"].flatMap((cmd) => {
  const path = which(cmd)
  return path ? [[cmd, path] as const] : []
})
const CAT = which("cat") as string

let runs = 0

/** Writes an executable `#!/bin/sh` script. */
function script(path: string, body: string): void {
  writeFileSync(path, `#!/bin/sh\n${body}\n`, { mode: 0o755 })
}

type Options = {
  os?: string
  arch?: string
  /** The body of a stub `ldd` on `PATH`; no `ldd` when undefined. */
  ldd?: string
  args?: string[]
  env?: Record<string, string>
  /** Whether `PATH` holds the `curl` stub. */
  curl?: boolean
  /** Whether the fixture folder holds the archives. */
  archives?: boolean
  /** Rewrites the fixture `SHA256SUMS`. */
  sums?: (text: string) => string
  /** The stub `theway`'s exit code. */
  code?: number
}

/**
 * Runs `install.sh` from stdin, as `curl … | sh -s -- <args>` does, with stub `uname`, `curl`, `ldd` and `theway`, and
 * a `PATH` that holds only the stubs and the tools the script calls.
 */
function run(opts: Options = {}) {
  const dir = join(ROOT, String(runs++))
  const [bin, fixtures, build, tmp] = ["bin", "fixtures", "build", "tmp"].map((d) => join(dir, d))
  for (const d of [bin, fixtures, build, tmp]) mkdirSync(d, { recursive: true })
  const log = join(dir, "urls")
  writeFileSync(log, "")

  script(join(build, "theway"), `echo "theway $*"\nexit ${opts.code ?? 0}`)
  const sums = PLATFORMS.map(([, , , target]) => {
    const archive = `theway-${target}.tar.gz`
    const path = join(opts.archives === false ? build : fixtures, archive)
    const tar = spawnSync("tar", ["-czf", path, "-C", build, "theway"])
    if (tar.status !== 0) throw new Error(`tar failed: ${tar.stderr}`)
    return `${createHash("sha256").update(readFileSync(path)).digest("hex")}  ${archive}`
  }).join("\n")
  writeFileSync(join(fixtures, "SHA256SUMS"), (opts.sums ?? ((t) => t))(`${sums}\n`))

  script(
    join(bin, "uname"),
    `case "$1" in -s) echo "${opts.os ?? "Linux"}" ;; -m) echo "${opts.arch ?? "x86_64"}" ;; esac`,
  )
  if (opts.ldd !== undefined) script(join(bin, "ldd"), opts.ldd)
  if (opts.curl !== false) {
    script(
      join(bin, "curl"),
      [
        "out=",
        "url=",
        "while [ $# -gt 0 ]; do",
        '  case "$1" in -o) out="$2"; shift 2 ;; -*) shift ;; *) url="$1"; shift ;; esac',
        "done",
        `echo "$url" >> "${log}"`,
        `[ -f "${fixtures}/\${url##*/}" ] || exit 22`,
        `exec "${CAT}" "${fixtures}/\${url##*/}" > "$out"`,
      ].join("\n"),
    )
  }
  for (const [cmd, path] of TOOLS) symlinkSync(path, join(bin, cmd))

  const result = spawnSync("/bin/sh", ["-s", "--", ...(opts.args ?? [])], {
    input: SCRIPT,
    encoding: "utf-8",
    env: { PATH: bin, TMPDIR: tmp, ...opts.env },
  })
  const urls = readFileSync(log, "utf-8").split("\n").filter(Boolean)
  return { status: result.status, stdout: result.stdout, stderr: result.stderr, urls, tmp }
}

const unix = test.skipIf(process.platform === "win32")

unix("each supported platform downloads its target's archive and installs", () => {
  for (const [os, arch, ldd, target] of PLATFORMS) {
    const r = run({ os, arch, ldd })
    expect({ os, arch, ldd, status: r.status, stderr: r.stderr, stdout: r.stdout }).toEqual({
      os,
      arch,
      ldd,
      status: 0,
      stderr: "",
      stdout: "theway install\n",
    })
    expect(r.urls).toEqual([`${LATEST}/theway-${target}.tar.gz`, `${LATEST}/SHA256SUMS`])
  }
})

unix("a glibc ldd picks the glibc target", () => {
  const r = run({ ldd: 'echo "ldd (GNU libc) 2.17"' })
  expect([r.status, r.stderr]).toEqual([0, ""])
  expect(r.urls).toEqual([`${LATEST}/theway-x86_64-unknown-linux-gnu.tar.gz`, `${LATEST}/SHA256SUMS`])
})

unix("an unsupported platform has no binary", () => {
  const r = run({ os: "FreeBSD", arch: "amd64" })
  expect([r.status, r.stderr]).toEqual([1, "theway: no binary for FreeBSD amd64\n"])
  expect(r.urls).toEqual([])
})

unix("a missing tool is named", () => {
  const r = run({ curl: false })
  expect([r.status, r.stderr]).toEqual([1, "theway: curl is required\n"])
})

unix("a missing asset says a release may be publishing", () => {
  const r = run({ archives: false })
  expect([r.status, r.stderr]).toEqual([
    1,
    `theway: ${LATEST}/theway-x86_64-unknown-linux-gnu.tar.gz was not found; a release may be publishing, try again in a few minutes\n`,
  ])
})

unix("an archive that does not match SHA256SUMS is refused", () => {
  const wrong = run({
    sums: (t) => t.replace(/^[0-9a-f]{64}(?= {2}theway-x86_64-unknown-linux-gnu)/m, "0".repeat(64)),
  })
  expect([wrong.status, wrong.stderr, wrong.stdout]).toEqual([
    1,
    "theway: checksum mismatch for theway-x86_64-unknown-linux-gnu.tar.gz\n",
    "",
  ])
  const missing = run({ sums: (t) => t.replace(/^.*theway-x86_64-unknown-linux-gnu.*\n/m, "") })
  expect([missing.status, missing.stderr]).toEqual([
    1,
    "theway: checksum mismatch for theway-x86_64-unknown-linux-gnu.tar.gz\n",
  ])
})

unix("arguments reach theway install, its exit code is the script's, and the download folder is removed", () => {
  const r = run({ args: ["--home", "/x"], code: 7 })
  expect([r.status, r.stdout, r.stderr]).toEqual([7, "theway install --home /x\n", ""])
  expect(readdirSync(r.tmp)).toEqual([])
})

unix("THEWAY_VERSION pins the release", () => {
  const pinned = run({ env: { THEWAY_VERSION: "1.2.3" } })
  expect(pinned.status).toBe(0)
  expect(pinned.urls).toEqual([
    "https://github.com/pixelfactoryio/theway/releases/download/v1.2.3/theway-x86_64-unknown-linux-gnu.tar.gz",
    "https://github.com/pixelfactoryio/theway/releases/download/v1.2.3/SHA256SUMS",
  ])
  expect(run().urls.every((u) => u.startsWith(`${LATEST}/`))).toBe(true)
})
