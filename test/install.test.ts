import { afterEach, expect, test } from "bun:test"
import { spawn, spawnSync } from "node:child_process"
import { createHash } from "node:crypto"
import {
  accessSync,
  chmodSync,
  constants,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  lstatSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs"
import { homedir, tmpdir } from "node:os"
import { basename, delimiter, dirname, join, parse, resolve } from "node:path"
import { OPT_IN_KEYS } from "../src/core/config"
import { expandHome, OPT_IN_HINTS, rulePath } from "../src/install"
import { escapeRegExp, put, THEWAY_BIN } from "./helpers"

const REPO = join(import.meta.dirname, "..")
const CLI = join(REPO, "dist", "theway.js")
const SHIPPED = join(REPO, "plugin", "home")
const SHIPPED_CONFIG = join(SHIPPED, "config.yaml")
const SHIPPED_FILES = (
  [
    ["standards", ".md"],
    ["templates", ".md"],
    ["workflows", ".yaml"],
    ["prompts", ".md"],
  ] as const
).flatMap(([d, ext]) =>
  readdirSync(join(SHIPPED, d))
    .filter((n) => n.endsWith(ext))
    .map((n) => `${d}/${n}`),
)
const WINDOWS = process.platform === "win32"
const BASE_PATH = WINDOWS ? "C:\\Windows\\System32" : ["/usr/bin", "/bin"].join(delimiter)
const MARKER = "theway-cli-binary:pixelfactoryio/theway"

type Env = {
  root: string
  home: string
  claude: string
  theway: string
  /** THEWAY_HOME, unset when undefined. */
  thewayHome?: string
  installDir?: string
  path: string
}
const roots: string[] = []

function setup({ defaultHome = false }: { defaultHome?: boolean } = {}): Env {
  const root = mkdtempSync(join(tmpdir(), "theway-test-"))
  roots.push(root)
  const home = join(root, "home")
  mkdirSync(home, { recursive: true })
  const theway = defaultHome ? join(home, ".theway") : join(root, "theway")
  return {
    root,
    home,
    claude: join(root, "claude"),
    theway,
    thewayHome: defaultHome ? undefined : theway,
    path: BASE_PATH,
  }
}

const bin = (env: Env) => join(env.installDir ?? join(env.home, ".local", "bin"), WINDOWS ? "theway.exe" : "theway")
/** The shim a Node-era install wrote beside its copy on Windows. */
const shim = (env: Env) => join(dirname(bin(env)), "theway.cmd")
const pointer = (env: Env) => join(env.home, ".config", "theway", "home")

function vars(env: Env, home = env.home): Record<string, string> {
  return {
    HOME: home,
    // os.homedir() reads USERPROFILE on Windows.
    USERPROFILE: home,
    CLAUDE_CONFIG_DIR: env.claude,
    PATH: env.path,
    ...(env.thewayHome !== undefined ? { THEWAY_HOME: env.thewayHome } : {}),
    ...(env.installDir !== undefined ? { THEWAY_INSTALL_DIR: env.installDir } : {}),
  }
}

function run(env: Env, ...args: string[]) {
  return spawnSync(THEWAY_BIN, args, { encoding: "utf-8", env: vars(env) })
}

/** Runs the installed binary itself, from `env.root`, without THEWAY_HOME. */
function runInstalled(env: Env, ...args: string[]) {
  const rest = vars(env)
  delete rest.THEWAY_HOME
  return spawnSync(bin(env), args, { encoding: "utf-8", env: rest, cwd: env.root })
}

function allow(env: Env): unknown[] {
  return JSON.parse(readFileSync(join(env.claude, "settings.json"), "utf-8")).permissions.allow
}

const mode = (path: string) => statSync(path).mode & 0o777

afterEach(() => {
  for (const r of roots.splice(0)) rmSync(r, { recursive: true, force: true })
})

test("install copies the plugin into CLAUDE_CONFIG_DIR/skills/theway and initializes the home", () => {
  const env = setup()
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(existsSync(join(env.claude, "skills", "theway", ".claude-plugin", "plugin.json"))).toBe(true)
  expect(existsSync(join(env.claude, "skills", "theway", "commands", "engineering.md"))).toBe(true)
  expect(readFileSync(join(env.claude, "skills", "theway", "workflows", "run-pipeline.js"), "utf-8")).toBe(
    readFileSync(join(REPO, "plugin", "workflows", "run-pipeline.js"), "utf-8"),
  )
  expect(existsSync(join(env.theway, "config.yaml"))).toBe(true)
  for (const dir of ["steps", "schemas"]) expect(existsSync(join(env.theway, dir))).toBe(false)
  const old = join(env.claude, "skills", "theway", "commands", "develop-workflow.md")
  expect(existsSync(old)).toBe(false)
  put(old, "# an earlier version's command\n")
  expect(run(env, "install").status).toBe(0)
  expect(existsSync(old)).toBe(false)
  expect(existsSync(join(env.claude, "skills", "theway", "commands", "workflow.md"))).toBe(true)
  expect(existsSync(join(env.theway, "bin"))).toBe(false)
  const installed = join(env.claude, "skills", "theway")
  const source = join(REPO, "plugin")
  const files = [".claude-plugin", "commands", "workflows"].flatMap((d) => walk(source, d)).sort()
  expect(walk(installed).sort()).toEqual(files)
  for (const rel of files) expect(readFileSync(join(installed, rel)).equals(readFileSync(join(source, rel)))).toBe(true)
})

test("install with the default home writes no pointer, the binary in ~/.local/bin and the two rules", () => {
  const env = setup({ defaultHome: true })
  expect(run(env, "install").status).toBe(0)
  expect(existsSync(pointer(env))).toBe(false)
  accessSync(bin(env), constants.X_OK)
  expect(existsSync(join(env.theway, "config.yaml"))).toBe(true)
  expect(existsSync(join(env.theway, "bin"))).toBe(false)
  expect(allow(env)).toEqual(["Bash(theway:*)", "Read(~/.theway/**)"])
  const res = runInstalled(env, "path", "--verbose")
  expect(res.status).toBe(0)
  expect(res.stdout).toBe(`${env.theway}\n`)
  expect(res.stderr).toBe(`theway: home ${env.theway} (from default)\n`)
})

test("install with a custom home writes the pointer, leaves no ~/.theway and names the absolute home in the rules", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  expect(readFileSync(pointer(env), "utf-8")).toBe(`${env.theway}\n`)
  expect(existsSync(join(env.home, ".theway"))).toBe(false)
  expect(allow(env)).toEqual(["Bash(theway:*)", `Read(${rulePath(env.theway)}/**)`])

  put(
    join(env.theway, "projects", "proj", "changes", "add-x", "change.yaml"),
    "version: theway.change/v1beta1\ndescription: d\ntasks:\n  - text: a\n    done: true\n  - text: b\n",
  )
  const path = runInstalled(env, "path", "--verbose")
  expect(path.stdout).toBe(`${env.theway}\n`)
  expect(path.stderr).toBe(`theway: home ${env.theway} (from pointer)\n`)
  expect(runInstalled(env, "path", "--project", "proj", "add-x").stdout).toBe(
    `${join(env.theway, "projects", "proj", "changes", "add-x")}\n`,
  )
  expect(runInstalled(env, "list", "--project", "proj").stdout).toContain(
    "add-x                1 files   1/2 tasks done",
  )
  expect(existsSync(join(env.home, ".theway"))).toBe(false)
})

test("install with THEWAY_HOME set to ~/.theway removes a pointer left by a custom home", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  expect(existsSync(pointer(env))).toBe(true)
  env.thewayHome = join(env.home, ".theway")
  expect(run(env, "install").status).toBe(0)
  expect(existsSync(pointer(env))).toBe(false)
})

test("install without THEWAY_HOME keeps the home the pointer names, as a reinstall runs it", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  env.thewayHome = undefined
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).not.toContain(join(env.home, ".theway"))
  expect(readFileSync(pointer(env), "utf-8")).toBe(`${env.theway}\n`)
  expect(existsSync(join(env.home, ".theway"))).toBe(false)
  expect(allow(env)).toEqual(["Bash(theway:*)", `Read(${rulePath(env.theway)}/**)`])
  const path = runInstalled(env, "path", "--verbose")
  expect(path.stdout).toBe(`${env.theway}\n`)
  expect(path.stderr).toBe(`theway: home ${env.theway} (from pointer)\n`)
})

test("install with a new THEWAY_HOME drops the Read rule of the previous home", () => {
  const env = setup()
  put(join(env.claude, "settings.json"), JSON.stringify({ permissions: { allow: ["Bash(ls:*)"] } }))
  const first = env.theway
  expect(run(env, "install").status).toBe(0)
  env.thewayHome = join(env.root, "other")
  expect(run(env, "install").status).toBe(0)
  expect(readFileSync(pointer(env), "utf-8")).toBe(`${env.thewayHome}\n`)
  expect(allow(env)).toEqual(["Bash(ls:*)", "Bash(theway:*)", `Read(${rulePath(env.thewayHome)}/**)`])
  expect(existsSync(join(first, "config.yaml"))).toBe(true)
})

test("install from the default home to a custom one drops the ~/.theway rules", () => {
  const env = setup({ defaultHome: true })
  expect(run(env, "install").status).toBe(0)
  env.thewayHome = join(env.root, "custom")
  expect(run(env, "install").status).toBe(0)
  expect(allow(env)).toEqual(["Bash(theway:*)", `Read(${rulePath(env.thewayHome)}/**)`])
})

test("install refuses to replace a theway in the install dir that it did not write, and changes nothing", () => {
  const env = setup({ defaultHome: true })
  put(bin(env), "#!/bin/sh\necho another tool\n")
  chmodSync(bin(env), 0o755)
  const res = run(env, "install")
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(
    `theway: ${bin(env)} exists and is not a theway binary; nothing was changed. Remove it, or set THEWAY_INSTALL_DIR to another folder\n`,
  )
  expect(readFileSync(bin(env), "utf-8")).toBe("#!/bin/sh\necho another tool\n")
  expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
  expect(existsSync(join(env.claude, "settings.json"))).toBe(false)
  expect(existsSync(env.theway)).toBe(false)
})

test("install replaces the theway binary a previous install wrote", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  writeFileSync(bin(env), Buffer.concat([readFileSync(bin(env)), Buffer.from("older copy")]))
  expect(run(env, "install").status).toBe(0)
  expect(readFileSync(bin(env))).toEqual(readFileSync(THEWAY_BIN))
})

test("install writes the binary to THEWAY_INSTALL_DIR", () => {
  const env = setup()
  env.installDir = join(env.root, "tools")
  expect(run(env, "install").status).toBe(0)
  accessSync(bin(env), constants.X_OK)
  expect(existsSync(join(env.home, ".local", "bin", basename(bin(env))))).toBe(false)
})

test("install prints the export PATH line and exits 0 when the install dir is not on PATH", () => {
  const env = setup()
  const res = run(env, "install")
  expect(res.status).toBe(0)
  const dir = dirname(bin(env))
  expect(res.stdout).toContain(
    process.platform === "win32"
      ? `Add ${dir} to your PATH, e.g.: $env:Path = "${dir};$env:Path"\n`
      : `Add ${dir} to your PATH, e.g.: export PATH="${dir}:$PATH"\n`,
  )
  expect(res.stderr).toBe("")

  env.path = [dir, BASE_PATH].join(delimiter)
  const again = run(env, "install")
  expect(again.status).toBe(0)
  expect(again.stdout).not.toContain("to your PATH")
  expect(again.stderr).toBe("")
})

test("install warns naming another theway that comes first on PATH", () => {
  const env = setup()
  const windows = process.platform === "win32"
  const other = join(env.root, "other", windows ? "theway.cmd" : "theway")
  put(other, windows ? "@echo other\r\n" : "#!/bin/sh\necho other\n")
  chmodSync(other, 0o755)
  env.path = [dirname(other), dirname(bin(env)), BASE_PATH].join(delimiter)
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stderr).toContain(`theway: warning: ${other} comes before ${bin(env)} on PATH`)
})

test("install keeps an existing config.yaml and writes config.default.yaml", () => {
  const env = setup()
  put(join(env.theway, "config.yaml"), "# sentinel: keep me\n")
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(readFileSync(join(env.theway, "config.yaml"), "utf-8")).toContain("# sentinel: keep me")
  expect(readFileSync(join(env.theway, "config.default.yaml"), "utf-8")).toBe(readFileSync(SHIPPED_CONFIG, "utf-8"))
})

test("install merges the rules once and keeps existing settings", () => {
  const env = setup({ defaultHome: true })
  put(join(env.claude, "settings.json"), JSON.stringify({ model: "x", permissions: { allow: ["Bash(ls:*)"] } }))
  expect(run(env, "install").status).toBe(0)
  expect(run(env, "install").status).toBe(0)
  const settings = JSON.parse(readFileSync(join(env.claude, "settings.json"), "utf-8"))
  expect(settings.model).toBe("x")
  expect(allow(env)).toEqual(["Bash(ls:*)", "Bash(theway:*)", "Read(~/.theway/**)"])
})

test("install writes ~/.theway rules when HOME has a trailing slash", () => {
  const env = setup({ defaultHome: true })
  const res = spawnSync(THEWAY_BIN, ["install"], { encoding: "utf-8", env: vars(env, `${env.home}/`) })
  expect(res.status).toBe(0)
  expect(allow(env)).toEqual(["Bash(theway:*)", "Read(~/.theway/**)"])
  expect(existsSync(pointer(env))).toBe(false)
})

test("install run from the installed copy succeeds and leaves the binary untouched", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const other = join(env.root, "other", WINDOWS ? "theway.cmd" : "theway")
  put(other, WINDOWS ? "@echo other\r\n" : "#!/bin/sh\necho other\n")
  chmodSync(other, 0o755)
  env.path = [dirname(bin(env)), dirname(other), BASE_PATH].join(delimiter)
  const before = statSync(bin(env))
  const res = runInstalled(env, "install")
  expect(res.status).toBe(0)
  expect(res.stderr).toBe("")
  const after = statSync(bin(env))
  expect(after.mtimeMs).toBe(before.mtimeMs)
  expect(after.ino).toBe(before.ino)
  expect(readFileSync(bin(env))).toEqual(readFileSync(THEWAY_BIN))
})

test("the theway binary carries its marker", () => {
  expect(readFileSync(THEWAY_BIN).includes(MARKER)).toBe(true)
})

test("install replaces a Node-era copy", () => {
  const env = setup()
  const dir = dirname(bin(env))
  const nodeEra = join(dir, "theway")
  put(nodeEra, `#!/usr/bin/env node\n// ${MARKER}\n`)
  chmodSync(nodeEra, 0o755)
  if (WINDOWS) put(shim(env), SHIM_TEXT)
  expect(run(env, "install").status).toBe(0)
  if (WINDOWS) {
    expect(existsSync(nodeEra)).toBe(false)
    expect(existsSync(shim(env))).toBe(false)
    expect(existsSync(bin(env))).toBe(true)
  } else {
    expect(readFileSync(bin(env))).toEqual(readFileSync(THEWAY_BIN))
  }
})

test("uninstall removes the plugin, the binary, the pointer and the rules, and keeps the home", () => {
  const env = setup()
  put(join(env.claude, "settings.json"), JSON.stringify({ permissions: { allow: ["Bash(ls:*)"] } }))
  expect(run(env, "install").status).toBe(0)
  // THEWAY_HOME unset: uninstall finds the custom home through the pointer.
  env.thewayHome = undefined
  const res = run(env, "uninstall")
  expect(res.status).toBe(0)
  expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
  expect(existsSync(bin(env))).toBe(false)
  expect(existsSync(pointer(env))).toBe(false)
  expect(allow(env)).toEqual(["Bash(ls:*)"])
  expect(existsSync(join(env.theway, "config.yaml"))).toBe(true)
})

test("uninstall keeps a theway in the install dir that install did not write", () => {
  const env = setup({ defaultHome: true })
  expect(run(env, "install").status).toBe(0)
  writeFileSync(bin(env), "#!/bin/sh\necho another tool\n")
  expect(run(env, "uninstall").status).toBe(0)
  expect(readFileSync(bin(env), "utf-8")).toBe("#!/bin/sh\necho another tool\n")
  expect(allow(env)).toEqual([])
  expect(existsSync(join(env.theway, "config.yaml"))).toBe(true)
})

test("uninstall drops the rules of the pointer's home and ~/.theway as well as THEWAY_HOME's", () => {
  const env = setup()
  put(
    join(env.claude, "settings.json"),
    JSON.stringify({ permissions: { allow: ["Bash(ls:*)", "Read(~/.theway/**)"] } }),
  )
  expect(run(env, "install").status).toBe(0)
  env.thewayHome = join(env.root, "elsewhere")
  const res = run(env, "uninstall")
  expect(res.status).toBe(0)
  expect(existsSync(pointer(env))).toBe(false)
  expect(allow(env)).toEqual(["Bash(ls:*)"])
})

// Needs POSIX file modes.
test.skipIf(process.platform === "win32")("install and uninstall keep a 640 settings.json at 640", () => {
  const env = setup()
  const settings = join(env.claude, "settings.json")
  put(settings, JSON.stringify({ env: { TOKEN: "x" } }))
  chmodSync(settings, 0o640)
  expect(run(env, "install").status).toBe(0)
  expect(mode(settings)).toBe(0o640)
  expect(run(env, "uninstall").status).toBe(0)
  expect(mode(settings)).toBe(0o640)
  expect(allow(env)).toEqual([])
})

// Needs POSIX file modes.
test.skipIf(process.platform === "win32")("install writes a new settings.json with mode 600", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  expect(mode(join(env.claude, "settings.json"))).toBe(0o600)
})

test("install and uninstall write through a symlinked settings.json", () => {
  const env = setup()
  const target = join(env.root, "dotfiles", "settings.json")
  put(target, JSON.stringify({ permissions: { allow: ["Bash(ls:*)"] } }))
  const link = join(env.claude, "settings.json")
  mkdirSync(env.claude, { recursive: true })
  symlinkSync(target, link)
  expect(run(env, "install").status).toBe(0)
  expect(lstatSync(link).isSymbolicLink()).toBe(true)
  expect(JSON.parse(readFileSync(target, "utf-8")).permissions.allow).toEqual([
    "Bash(ls:*)",
    "Bash(theway:*)",
    `Read(${rulePath(env.theway)}/**)`,
  ])
  expect(run(env, "uninstall").status).toBe(0)
  expect(lstatSync(link).isSymbolicLink()).toBe(true)
  expect(JSON.parse(readFileSync(target, "utf-8")).permissions.allow).toEqual(["Bash(ls:*)"])
})

// Needs POSIX file modes.
test.skipIf(process.platform === "win32")(
  "install creates the target of a dangling settings.json symlink with mode 600",
  () => {
    const env = setup()
    const target = join(env.root, "dotfiles", "claude", "settings.json")
    const link = join(env.claude, "settings.json")
    mkdirSync(env.claude, { recursive: true })
    symlinkSync(target, link)
    expect(run(env, "install").status).toBe(0)
    expect(lstatSync(link).isSymbolicLink()).toBe(true)
    expect(mode(target)).toBe(0o600)
    expect(JSON.parse(readFileSync(target, "utf-8")).permissions.allow).toEqual([
      "Bash(theway:*)",
      `Read(${rulePath(env.theway)}/**)`,
    ])
  },
)

// Needs a chmod-based permission error.
test.skipIf(process.platform === "win32")(
  "install and uninstall refuse a settings.json symlinked into a read-only folder, and change nothing",
  () => {
    const env = setup()
    const dir = join(env.root, "ro")
    const target = join(dir, "settings.json")
    const link = join(env.claude, "settings.json")
    put(target, JSON.stringify({ permissions: { allow: ["Bash(ls:*)"] } }))
    mkdirSync(env.claude, { recursive: true })
    symlinkSync(target, link)
    const line = `theway: cannot write ${link}: ${dir} is not writable; nothing was changed\n`
    chmodSync(target, 0o444)
    chmodSync(dir, 0o555)
    try {
      const res = run(env, "install")
      expect(res.status).toBe(1)
      expect(res.stderr).toBe(line)
      expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
      expect(existsSync(bin(env))).toBe(false)
      expect(existsSync(pointer(env))).toBe(false)
      expect(existsSync(join(env.theway, "config.yaml"))).toBe(false)
    } finally {
      chmodSync(dir, 0o755)
      chmodSync(target, 0o644)
    }

    expect(run(env, "install").status).toBe(0)
    chmodSync(target, 0o444)
    chmodSync(dir, 0o555)
    try {
      const res = run(env, "uninstall")
      expect(res.status).toBe(1)
      expect(res.stderr).toBe(line)
      expect(existsSync(join(env.claude, "skills", "theway"))).toBe(true)
      expect(existsSync(bin(env))).toBe(true)
      expect(existsSync(pointer(env))).toBe(true)
    } finally {
      chmodSync(dir, 0o755)
      chmodSync(target, 0o644)
    }
  },
)

// Needs POSIX file modes.
test.skipIf(process.platform === "win32")(
  "install follows a multi-hop dangling settings.json symlink chain to its end",
  () => {
    const env = setup()
    const mid = join(env.root, "mid")
    const final = join(env.root, "dot", "final.json")
    mkdirSync(env.claude, { recursive: true })
    symlinkSync(mid, join(env.claude, "settings.json"))
    symlinkSync(final, mid)
    expect(run(env, "install").status).toBe(0)
    expect(lstatSync(mid).isSymbolicLink()).toBe(true)
    expect(mode(final)).toBe(0o600)
    expect(JSON.parse(readFileSync(final, "utf-8")).permissions.allow).toEqual([
      "Bash(theway:*)",
      `Read(${rulePath(env.theway)}/**)`,
    ])
  },
)

test("install refuses a settings.json symlink loop and changes nothing", () => {
  const env = setup()
  const link = join(env.claude, "settings.json")
  const b = join(env.root, "b")
  mkdirSync(env.claude, { recursive: true })
  symlinkSync(b, link)
  symlinkSync(link, b)
  const res = run(env, "install")
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(`theway: cannot write ${link}: it is a symlink loop; nothing was changed\n`)
  expect(lstatSync(b).isSymbolicLink()).toBe(true)
  expect(lstatSync(link).isSymbolicLink()).toBe(true)
  expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
  expect(existsSync(bin(env))).toBe(false)
  expect(existsSync(pointer(env))).toBe(false)
  expect(existsSync(join(env.theway, "config.yaml"))).toBe(false)
})

test("install refuses a data home that is HOME, a parent of HOME, or holds a glob character", () => {
  for (const pick of [
    (e: Env) => e.home,
    (e: Env) => e.root,
    (e: Env) => join(e.root, "a*b"),
    (e: Env) => join(e.root, "a[b"),
  ]) {
    const env = setup()
    const home = pick(env)
    env.thewayHome = home
    const settings = join(env.claude, "settings.json")
    const before = `${JSON.stringify({ permissions: { allow: ["Bash(ls:*)"] } })}\n`
    put(settings, before)
    const res = run(env, "install")
    expect(res.status).toBe(1)
    expect(res.stderr).toBe(
      `theway: refusing data home ${resolve(home)}: ${
        home === env.home || home === env.root
          ? "it is your home folder or one of its parents"
          : "it contains a glob character or a line break"
      }; set THEWAY_HOME or --home to a dedicated folder\n`,
    )
    expect(readFileSync(settings, "utf-8")).toBe(before)
    expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
    expect(existsSync(bin(env))).toBe(false)
    expect(existsSync(pointer(env))).toBe(false)
    expect(existsSync(join(home, "config.yaml"))).toBe(false)
  }
})

test("install accepts a data home inside HOME", () => {
  const env = setup()
  env.theway = join(env.home, "data")
  env.thewayHome = env.theway
  expect(run(env, "install").status).toBe(0)
  expect(existsSync(join(env.theway, "config.yaml"))).toBe(true)
})

const sha256 = (text: string | Buffer) => createHash("sha256").update(text).digest("hex")
const shipped = (rel: string) => readFileSync(join(SHIPPED, rel), "utf-8")
const manifest = (env: Env): Record<string, string> =>
  JSON.parse(readFileSync(join(env.theway, ".shipped.json"), "utf-8"))
const STD = "standards/develop.md"
const STD_DEFAULT = "standards/develop.default.md"
const TPL = "templates/tech-stack-template.md"

/** Every file under `dir`, relative to it. */
function walk(dir: string, prefix = ""): string[] {
  return readdirSync(join(dir, prefix), { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? walk(dir, join(prefix, e.name)) : [join(prefix, e.name)],
  )
}

test("install into a fresh home writes every shipped file and a manifest of their hashes", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  for (const rel of SHIPPED_FILES) expect(readFileSync(join(env.theway, rel), "utf-8")).toBe(shipped(rel))
  expect(manifest(env)).toEqual(Object.fromEntries(SHIPPED_FILES.map((rel) => [rel, sha256(shipped(rel))])))
  expect(SHIPPED_FILES).not.toContain("prompts/tasks-template.md")
  expect(walk(env.theway).filter((f) => /\/[^/]+\.default\.(md|yaml)$/.test(f) || f.endsWith(".bak"))).toEqual([])
})

test("install writes commits.md and git-host.md, keeps an edited one with its .default.md, and theway workflow resolves", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const workflow = () =>
    spawnSync(THEWAY_BIN, ["workflow", "--project", "theway", "agents"], { encoding: "utf-8", env: vars(env) })
  expect(workflow().status).toBe(0)
  for (const f of ["commits.md", "git-host.md"])
    expect(readFileSync(join(env.theway, "standards", f), "utf-8")).toBe(shipped(`standards/${f}`))
  put(join(env.theway, "standards", "git-host.md"), "# GitLab\n")
  const res = run(env, "install")
  expect(res.stdout).toContain(
    "Kept your edited standards/git-host.md (shipped version: standards/git-host.default.md)\n",
  )
  expect(readFileSync(join(env.theway, "standards", "git-host.md"), "utf-8")).toBe("# GitLab\n")
  expect(readFileSync(join(env.theway, "standards", "git-host.default.md"), "utf-8")).toBe(
    shipped("standards/git-host.md"),
  )
  expect(workflow().status).toBe(0)
})

test("install removes an unedited prompts/tasks-template.md and keeps an edited one", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const rel = "prompts/tasks-template.md"
  put(join(env.theway, ".shipped.json"), JSON.stringify({ ...manifest(env), [rel]: sha256("# old\n") }))
  put(join(env.theway, rel), "# old\n")
  const removed = run(env, "install")
  expect(removed.stdout).toContain(`Removed ${rel}: theway no longer ships it\n`)
  expect(existsSync(join(env.theway, rel))).toBe(false)
  put(join(env.theway, ".shipped.json"), JSON.stringify({ ...manifest(env), [rel]: sha256("# old\n") }))
  put(join(env.theway, rel), "# mine\n")
  const kept = run(env, "install")
  expect(kept.stdout).toContain(
    `Kept your edited ${rel}: theway no longer ships it, so it is now one of your prompts\n`,
  )
})

test("install keeps a user's own authority.md unrecorded, and theway authority prints the shipped one", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const manifestPath = join(env.theway, ".shipped.json")
  const file = join(env.theway, "standards", "authority.md")
  const own = "---\napplies_to: [engineering]\n---\n# My own rules\n"
  const kept =
    "Kept your standards/authority.md: theway now ships a file with that name (its version: standards/authority.default.md)\n"
  const text = shipped("standards/authority.md")

  const manifest = JSON.parse(readFileSync(manifestPath, "utf-8"))
  delete manifest["standards/authority.md"]
  writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`)
  put(file, own)
  const upgrade = run(env, "install")
  expect(upgrade.stdout).toContain(kept)
  expect(run(env, "authority").stdout).toBe(text)
  expect(run(env, "standards", "engineering", "--project", "p").stdout).toContain(`${file}\n`)

  rmSync(manifestPath)
  put(file, own)
  const bare = run(env, "install")
  expect(bare.status).toBe(0)
  expect(bare.stdout).toContain(kept)
  expect(bare.stdout).not.toContain("Kept your edited standards/authority.md")
  const after = JSON.parse(readFileSync(manifestPath, "utf-8"))
  expect(Object.hasOwn(after, "standards/authority.md")).toBe(false)
  for (const rel of SHIPPED_FILES.filter((r) => r !== "standards/authority.md"))
    expect(Object.hasOwn(after, rel)).toBe(true)
  expect(readFileSync(file, "utf-8")).toBe(own)
  expect(readFileSync(join(env.theway, "standards", "authority.default.md"), "utf-8")).toBe(text)
  expect(run(env, "authority").stdout).toBe(text)
})

test("install names a kept edited standard or prompt that still names tasks.md", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const develop = join(env.theway, "standards", "develop.md")
  const implement = join(env.theway, "prompts", "implement.md")
  const review = join(env.theway, "prompts", "review.md")
  put(develop, "# Mine\n\nTick `- [x] N.` in tasks.md.\n")
  put(implement, `${shipped("prompts/implement.md")}\nTick tasks.md.\n`)
  put(review, `${shipped("prompts/review.md")}\nMine.\n`)
  const res = run(env, "install")
  expect(res.stdout).toContain(
    "Kept your edited standards/develop.md (shipped version: standards/develop.default.md)\nstandards/develop.md still names tasks.md: theway now keeps tasks in change.yaml; compare it with standards/develop.default.md\n",
  )
  expect(res.stdout).toContain(
    "Kept your edited prompts/implement.md (shipped version: prompts/implement.default.md)\nprompts/implement.md still names tasks.md: theway now keeps tasks in change.yaml; compare it with prompts/implement.default.md\n",
  )
  expect(res.stdout).not.toContain("prompts/review.md still names")

  const manifestPath = join(env.theway, ".shipped.json")
  const manifest = JSON.parse(readFileSync(manifestPath, "utf-8"))
  delete manifest["standards/quality.md"]
  writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`)
  put(join(env.theway, "standards", "quality.md"), "# Mine\n\nSee tasks.md.\n")
  const own = run(env, "install")
  expect(own.stdout).toContain("Kept your standards/quality.md: theway now ships a file with that name")
  expect(own.stdout).not.toContain("standards/quality.md still names")
})

const WF = "workflows/develop.yaml"
const WF_DEFAULT = "workflows/develop.default.yaml"

test("install keeps an edited develop.yaml with develop.default.yaml next to it, and updates it once reverted", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const edited = "steps:\n  - implement:\n  - pr:\n"
  put(join(env.theway, WF), edited)
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).toContain(`Kept your edited ${WF} (shipped version: ${WF_DEFAULT})\n`)
  expect(readFileSync(join(env.theway, WF), "utf-8")).toBe(edited)
  expect(readFileSync(join(env.theway, WF_DEFAULT), "utf-8")).toBe(shipped(WF))
  expect(manifest(env)[WF]).toBe(sha256(shipped(WF)))
  writeFileSync(join(env.theway, WF), shipped(WF))
  expect(run(env, "install").status).toBe(0)
  expect(existsSync(join(env.theway, WF_DEFAULT))).toBe(false)
})

test("install keeps an edited workflow of another version and says it is not the current version", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const edited = shipped(WF).replace("version: theway.workflow/v1beta1", "version: theway.workflow/v1beta")
  put(join(env.theway, WF), edited)
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).toContain(
    `Kept your edited ${WF} (shipped version: ${WF_DEFAULT})\n` +
      `${WF} is not a theway.workflow/v1beta1 file, so theway does not read it: rewrite it from ${WF_DEFAULT}\n`,
  )
  expect(readFileSync(join(env.theway, WF), "utf-8")).toBe(edited)
})

test("install keeps a user workflow and prompt with a shipped name, and removes an unedited one theway stops shipping", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const LENS = "prompts/correctness.md"
  const GONE = "prompts/old.md"
  const EDITED = "workflows/old.yaml"
  const rest = manifest(env)
  delete rest[LENS]
  delete rest[WF]
  put(
    join(env.theway, ".shipped.json"),
    JSON.stringify({ ...rest, [GONE]: sha256("# old\n"), [EDITED]: sha256("steps: []\n") }),
  )
  put(join(env.theway, LENS), "# my correctness\n")
  put(join(env.theway, WF), "steps:\n  - implement:\n")
  put(join(env.theway, GONE), "# old\n")
  put(join(env.theway, EDITED), "steps:\n  - implement:\n")
  put(join(env.theway, "prompts", "orphan.default.md"), "x\n")
  put(join(env.theway, "workflows", "orphan.default.yaml"), "x\n")
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).toContain(
    `Kept your ${LENS}: theway now ships a file with that name (its version: prompts/correctness.default.md)\n`,
  )
  expect(res.stdout).toContain(`Kept your ${WF}: theway now ships a file with that name (its version: ${WF_DEFAULT})\n`)
  expect(res.stdout).toContain(`Removed ${GONE}: theway no longer ships it\n`)
  expect(res.stdout).toContain(
    `Kept your edited ${EDITED}: theway no longer ships it, so it is now one of your workflows\n`,
  )
  expect(readFileSync(join(env.theway, LENS), "utf-8")).toBe("# my correctness\n")
  expect(existsSync(join(env.theway, GONE))).toBe(false)
  expect(existsSync(join(env.theway, "prompts", "orphan.default.md"))).toBe(false)
  expect(existsSync(join(env.theway, "workflows", "orphan.default.yaml"))).toBe(false)
  expect(manifest(env)[LENS]).toBeUndefined()
})

const V1_AGENTS =
  "version: theway.workflow/v1\ndescription: Implement, review and open the PR through agents\ninput: changes\nsteps:\n  - implement:\n  - review:\n  - pr:\n"

test("install keeps an edited v1 agents workflow with the v1beta1 one next to it", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const edited = `${V1_AGENTS}  - mine:\n`
  put(join(env.theway, "workflows", "agents.yaml"), edited)
  const res = run(env, "install")
  expect(res.stdout).toContain(
    "Kept your edited workflows/agents.yaml (shipped version: workflows/agents.default.yaml)\n" +
      "workflows/agents.yaml is not a theway.workflow/v1beta1 file, so theway does not read it: rewrite it from workflows/agents.default.yaml\n",
  )
  expect(readFileSync(join(env.theway, "workflows", "agents.yaml"), "utf-8")).toBe(edited)
  expect(readFileSync(join(env.theway, "workflows", "agents.default.yaml"), "utf-8")).toBe(
    shipped("workflows/agents.yaml"),
  )
})

test("install says when a kept edited prompt has no header while the shipped one has", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  // An edited v1 prompt still shipped under its name, and an edited v1beta1 workflow and prompt that still work.
  const v1Triage = "# Triage\n\nJudge the findings.\n"
  put(join(env.theway, "prompts", "triage.md"), v1Triage)
  put(join(env.theway, "prompts", "ci.md"), `${shipped("prompts/ci.md")}\nMine.\n`)
  put(join(env.theway, "workflows", "develop.yaml"), `${shipped("workflows/develop.yaml")}# mine\n`)
  put(
    join(env.theway, ".shipped.json"),
    JSON.stringify({ ...manifest(env), "prompts/triage.md": sha256(v1Triage.replace("Judge", "Check")) }),
  )
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).toContain(
    "Kept your edited prompts/triage.md (shipped version: prompts/triage.default.md)\n" +
      "prompts/triage.md has no header, so the workflows that use it fail: merge your edits into prompts/triage.default.md and replace it\n",
  )
  expect(res.stdout).toContain("Kept your edited prompts/ci.md (shipped version: prompts/ci.default.md)\n")
  expect(res.stdout).toContain(
    "Kept your edited workflows/develop.yaml (shipped version: workflows/develop.default.yaml)\n",
  )
  expect(res.stdout).not.toContain("prompts/ci.md has no header")
  expect(res.stdout).not.toContain("workflows/develop.yaml is not a theway.workflow/v1beta1 file")
})

test("install removes an unedited standard no longer shipped, keeps an edited one, and keeps the user's config.yaml", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const GONE = "standards/architecture-principles.md"
  const EDITED = "standards/old-rules.md"
  const ORPHAN = "standards/old-rules.default.md"
  const config = "# my config\nstandards:\n  architecture:\n    enabled: true\n"
  put(join(env.theway, GONE), "# architecture principles\n")
  put(join(env.theway, EDITED), "# my old rules\n")
  put(join(env.theway, ORPHAN), "# old rules\n")
  put(
    join(env.theway, ".shipped.json"),
    JSON.stringify({
      ...manifest(env),
      [GONE]: sha256("# architecture principles\n"),
      [EDITED]: sha256("# old rules\n"),
    }),
  )
  put(join(env.theway, "config.yaml"), config)
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).toContain(`Removed ${GONE}: theway no longer ships it\n`)
  expect(res.stdout).toContain(
    `Kept your edited ${EDITED}: theway no longer ships it, so it is now one of your standards\n`,
  )
  expect(existsSync(join(env.theway, GONE))).toBe(false)
  expect(readFileSync(join(env.theway, EDITED), "utf-8")).toBe("# my old rules\n")
  expect(existsSync(join(env.theway, ORPHAN))).toBe(false)
  expect(manifest(env)[GONE]).toBeUndefined()
  expect(manifest(env)[EDITED]).toBeUndefined()
  expect(readFileSync(join(env.theway, "config.yaml"), "utf-8")).toBe(config)
  expect(readFileSync(join(env.theway, "config.default.yaml"), "utf-8")).toBe(readFileSync(SHIPPED_CONFIG, "utf-8"))
  const again = run(env, "install")
  expect(again.status).toBe(0)
  expect(again.stdout).not.toContain("no longer ships")
})

test("install leaves a template no longer shipped untouched", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const OLD = "templates/old-template.md"
  put(join(env.theway, OLD), "# old template\n")
  put(join(env.theway, ".shipped.json"), JSON.stringify({ ...manifest(env), [OLD]: sha256("# old template\n") }))
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).not.toContain("no longer ships")
  expect(readFileSync(join(env.theway, OLD), "utf-8")).toBe("# old template\n")
  expect(manifest(env)[OLD]).toBeUndefined()
})

test("install updates an unedited file whose shipped version changed", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  // Simulate an older shipped version: the file and its manifest hash both hold the old content.
  put(join(env.theway, STD), "# old shipped develop\n")
  put(join(env.theway, ".shipped.json"), JSON.stringify({ ...manifest(env), [STD]: sha256("# old shipped develop\n") }))
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).not.toContain("Kept your edited")
  expect(res.stdout).not.toContain("Replaced")
  expect(readFileSync(join(env.theway, STD), "utf-8")).toBe(shipped(STD))
  expect(existsSync(join(env.theway, STD_DEFAULT))).toBe(false)
  expect(manifest(env)[STD]).toBe(sha256(shipped(STD)))
})

test("install keeps an edited file and writes the shipped version next to it", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const edited = Buffer.from("# my develop\r\nwith my rules\n")
  writeFileSync(join(env.theway, STD), edited)
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).toContain(`Kept your edited ${STD} (shipped version: ${STD_DEFAULT})\n`)
  expect(readFileSync(join(env.theway, STD)).equals(edited)).toBe(true)
  expect(readFileSync(join(env.theway, STD_DEFAULT), "utf-8")).toBe(shipped(STD))
  expect(manifest(env)[STD]).toBe(sha256(shipped(STD)))
})

test("install over a home without a manifest backs up a differing template, then follows the manifest", () => {
  const env = setup()
  const TPL_DEFAULT = "templates/tech-stack-template.default.md"
  put(join(env.theway, TPL), "# my spec template\n")
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).toContain(`Replaced ${TPL}; your previous version is in ${TPL}.bak\n`)
  expect(readFileSync(join(env.theway, TPL), "utf-8")).toBe(shipped(TPL))
  expect(readFileSync(join(env.theway, `${TPL}.bak`), "utf-8")).toBe("# my spec template\n")
  expect(manifest(env)[TPL]).toBe(sha256(shipped(TPL)))

  put(join(env.theway, TPL), "# my spec template again\n")
  const again = run(env, "install")
  expect(again.status).toBe(0)
  expect(again.stdout).not.toContain("Replaced")
  expect(again.stdout).toContain(`Kept your edited ${TPL} (shipped version: ${TPL_DEFAULT})\n`)
  expect(readFileSync(join(env.theway, TPL), "utf-8")).toBe("# my spec template again\n")
  expect(readFileSync(join(env.theway, `${TPL}.bak`), "utf-8")).toBe("# my spec template\n")
})

test("install removes the stale shipped copy once an edit is reverted to the shipped content", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  put(join(env.theway, STD), "# my develop\n")
  expect(run(env, "install").status).toBe(0)
  expect(existsSync(join(env.theway, STD_DEFAULT))).toBe(true)
  // Revert to the shipped content the manifest records, then ship a newer version.
  put(join(env.theway, STD), "# old shipped develop\n")
  put(join(env.theway, ".shipped.json"), JSON.stringify({ ...manifest(env), [STD]: sha256("# old shipped develop\n") }))
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).not.toContain("Kept your edited")
  expect(readFileSync(join(env.theway, STD), "utf-8")).toBe(shipped(STD))
  expect(existsSync(join(env.theway, STD_DEFAULT))).toBe(false)
})

test("install removes the stale shipped copy once an edit is reverted to the current shipped content", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  put(join(env.theway, STD), "# my develop\n")
  expect(run(env, "install").status).toBe(0)
  expect(existsSync(join(env.theway, STD_DEFAULT))).toBe(true)
  writeFileSync(join(env.theway, STD), readFileSync(join(env.theway, STD_DEFAULT)))
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).not.toContain("Kept your edited")
  expect(readFileSync(join(env.theway, STD), "utf-8")).toBe(shipped(STD))
  expect(existsSync(join(env.theway, STD_DEFAULT))).toBe(false)
})

test("install removes the stale shipped copy once an edited file is deleted", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  put(join(env.theway, STD), "# my develop\n")
  expect(run(env, "install").status).toBe(0)
  expect(existsSync(join(env.theway, STD_DEFAULT))).toBe(true)
  rmSync(join(env.theway, STD))
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(readFileSync(join(env.theway, STD), "utf-8")).toBe(shipped(STD))
  expect(existsSync(join(env.theway, STD_DEFAULT))).toBe(false)
})

test("install backs up a differing file the manifest has no entry for", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const rest = manifest(env)
  delete rest[TPL]
  put(join(env.theway, ".shipped.json"), JSON.stringify(rest))
  put(join(env.theway, TPL), "# my spec template\n")
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).toContain(`Replaced ${TPL}; your previous version is in ${TPL}.bak\n`)
  expect(readFileSync(join(env.theway, TPL), "utf-8")).toBe(shipped(TPL))
  expect(readFileSync(join(env.theway, `${TPL}.bak`), "utf-8")).toBe("# my spec template\n")
  expect(manifest(env)[TPL]).toBe(sha256(shipped(TPL)))
})

test("install keeps an existing differing backup and writes the next free one", () => {
  const env = setup()
  put(join(env.theway, `${TPL}.bak`), "# earlier edit\n")
  put(join(env.theway, TPL), "# my spec template\n")
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).toContain(`Replaced ${TPL}; your previous version is in ${TPL}.bak.1\n`)
  expect(readFileSync(join(env.theway, `${TPL}.bak`), "utf-8")).toBe("# earlier edit\n")
  expect(readFileSync(join(env.theway, `${TPL}.bak.1`), "utf-8")).toBe("# my spec template\n")
  expect(readFileSync(join(env.theway, TPL), "utf-8")).toBe(shipped(TPL))
})

test("install treats an invalid manifest as absent", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  put(join(env.theway, ".shipped.json"), "{not json")
  put(join(env.theway, TPL), "# my spec template\n")
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).toContain(`Replaced ${TPL}; your previous version is in ${TPL}.bak\n`)
  expect(manifest(env)[TPL]).toBe(sha256(shipped(TPL)))
})

test("install over a home without a manifest keeps a differing standard as edited", () => {
  const env = setup()
  put(join(env.theway, STD), "# my develop\n")
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).toContain(`Kept your edited ${STD} (shipped version: ${STD_DEFAULT})\n`)
  expect(res.stdout).not.toContain("Replaced")
  expect(readFileSync(join(env.theway, STD), "utf-8")).toBe("# my develop\n")
  expect(readFileSync(join(env.theway, STD_DEFAULT), "utf-8")).toBe(shipped(STD))
  expect(existsSync(join(env.theway, `${STD}.bak`))).toBe(false)
  expect(manifest(env)[STD]).toBe(sha256(shipped(STD)))
})

test("install keeps a user standard with a newly shipped name, on every install while the clash lasts", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const rest = manifest(env)
  delete rest[STD]
  put(join(env.theway, ".shipped.json"), JSON.stringify(rest))
  put(join(env.theway, STD), "# my own develop standard\n")
  const line = `Kept your ${STD}: theway now ships a file with that name (its version: ${STD_DEFAULT})\n`
  for (let i = 0; i < 2; i++) {
    const res = run(env, "install")
    expect(res.status).toBe(0)
    expect(res.stdout).toContain(line)
    expect(res.stdout).not.toContain("Replaced")
    expect(readFileSync(join(env.theway, STD), "utf-8")).toBe("# my own develop standard\n")
    expect(readFileSync(join(env.theway, STD_DEFAULT), "utf-8")).toBe(shipped(STD))
    expect(existsSync(join(env.theway, `${STD}.bak`))).toBe(false)
    expect(manifest(env)[STD]).toBeUndefined()
  }
})

test("install records a user standard identical to the newly shipped one, with no line", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const rest = manifest(env)
  delete rest[STD]
  put(join(env.theway, ".shipped.json"), JSON.stringify(rest))
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).not.toContain(STD)
  expect(existsSync(join(env.theway, STD_DEFAULT))).toBe(false)
  expect(manifest(env)[STD]).toBe(sha256(shipped(STD)))
})

test("install keeps a folder in standards/ whose name ends in .default.md", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  mkdirSync(join(env.theway, "standards", "x.default.md"))
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(statSync(join(env.theway, "standards", "x.default.md")).isDirectory()).toBe(true)
})

const OFF_LINE = (home: string) =>
  `Opt-in standards are off (core_principles, sre, web_development, quality): set standards.<key>.enabled: true in ${join(home, "config.yaml")} to enable one\n`

/** True when install wrote nothing: no data home, plugin, binary or pointer. */
function nothingWritten(env: Env, home = env.theway): void {
  expect(existsSync(home)).toBe(false)
  expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
  expect(existsSync(bin(env))).toBe(false)
  expect(existsSync(pointer(env))).toBe(false)
}

test("install --home writes the data home there and the pointer names it, with nothing in ~/.theway", () => {
  const env = setup({ defaultHome: true })
  const data = join(env.root, "data")
  const res = run(env, "install", "--home", data)
  expect(res.status).toBe(0)
  expect(existsSync(join(data, "config.yaml"))).toBe(true)
  expect(readFileSync(pointer(env), "utf-8")).toBe(`${data}\n`)
  expect(existsSync(join(env.home, ".theway"))).toBe(false)
  expect(allow(env)).toEqual(["Bash(theway:*)", `Read(${rulePath(data)}/**)`])
})

test("install --home ~/data expands under HOME", () => {
  const env = setup({ defaultHome: true })
  expect(run(env, "install", "--home", "~/data").status).toBe(0)
  const data = join(env.home, "data")
  expect(existsSync(join(data, "config.yaml"))).toBe(true)
  expect(readFileSync(pointer(env), "utf-8")).toBe(`${data}\n`)
  expect(existsSync(join(env.home, ".theway"))).toBe(false)
})

test("install --home ~/.theway/ is the default home and writes no pointer", () => {
  const env = setup({ defaultHome: true })
  expect(run(env, "install", "--home", "~/.theway/").status).toBe(0)
  expect(existsSync(join(env.home, ".theway", "config.yaml"))).toBe(true)
  expect(existsSync(pointer(env))).toBe(false)
  expect(allow(env)).toEqual(["Bash(theway:*)", "Read(~/.theway/**)"])
})

test("install --home overrides the home the pointer names", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  env.thewayHome = undefined
  const data = join(env.root, "data")
  expect(run(env, "install", "--home", data).status).toBe(0)
  expect(readFileSync(pointer(env), "utf-8")).toBe(`${data}\n`)
  expect(allow(env)).toEqual(["Bash(theway:*)", `Read(${rulePath(data)}/**)`])
})

test("install --home with a relative path exits 1 and writes nothing", () => {
  const env = setup({ defaultHome: true })
  const res = run(env, "install", "--home", "data")
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(
    "theway: invalid --home 'data': must be an absolute path or start with ~/; nothing was changed\n",
  )
  nothingWritten(env)
})

test("install --home that differs from THEWAY_HOME exits 1 and writes nothing", () => {
  const env = setup()
  const data = join(env.root, "data")
  const res = run(env, "install", "--home", data)
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(
    `theway: --home ${data} and THEWAY_HOME ${env.theway} differ; unset THEWAY_HOME or drop --home; nothing was changed\n`,
  )
  nothingWritten(env)
  expect(existsSync(data)).toBe(false)
})

test("install --home equal to THEWAY_HOME installs there", () => {
  const env = setup()
  expect(run(env, "install", "--home", env.theway).status).toBe(0)
  expect(existsSync(join(env.theway, "config.yaml"))).toBe(true)
  expect(readFileSync(pointer(env), "utf-8")).toBe(`${env.theway}\n`)
})

test("install --home set to HOME is refused with the --home message and writes nothing", () => {
  const env = setup({ defaultHome: true })
  const res = run(env, "install", "--home", env.home)
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(
    `theway: refusing data home ${env.home}: it is your home folder or one of its parents; set THEWAY_HOME or --home to a dedicated folder\n`,
  )
  nothingWritten(env)
  expect(existsSync(join(env.home, "config.yaml"))).toBe(false)
})

test("rulePath is /<abs> on POSIX and //<drive>/<rest> on Windows", () => {
  expect(rulePath("/data/tw", "linux")).toBe("//data/tw")
  expect(rulePath("/data/tw", "darwin")).toBe("//data/tw")
  expect(rulePath("C:\\Users\\a\\theway", "win32")).toBe("//c/Users/a/theway")
  expect(rulePath("D:\\tw", "win32")).toBe("//d/tw")
})

const SHIM_TEXT = '@rem theway-cli-binary:pixelfactoryio/theway\r\n@node "%~dp0theway" %*\r\n'

test.skipIf(process.platform !== "win32")(
  "install writes theway.exe and no theway.cmd, and the installed copy runs",
  () => {
    const env = setup()
    const res = run(env, "install")
    expect(res.status).toBe(0)
    expect(existsSync(shim(env))).toBe(false)
    expect(res.stdout).toContain(`, ${bin(env)} and ${env.theway}. `)
    const path = runInstalled(env, "path", "--verbose")
    expect([path.status, path.stdout, path.stderr]).toEqual([
      0,
      `${env.theway}\n`,
      `theway: home ${env.theway} (from pointer)\n`,
    ])
  },
)

test.skipIf(process.platform !== "win32")(
  "install leaves a theway.cmd it did not write and installs theway.exe",
  () => {
    const env = setup({ defaultHome: true })
    put(shim(env), "@echo another tool\r\n")
    const res = run(env, "install")
    expect(res.status).toBe(0)
    expect(readFileSync(shim(env), "utf-8")).toBe("@echo another tool\r\n")
    expect(existsSync(bin(env))).toBe(true)
  },
)

test.skipIf(process.platform !== "win32")(
  "install refuses a theway.exe in the install dir that it did not write, and changes nothing",
  () => {
    const env = setup({ defaultHome: true })
    put(bin(env), "@echo another tool\r\n")
    const res = run(env, "install")
    expect(res.status).toBe(1)
    expect(res.stderr).toBe(
      `theway: ${bin(env)} exists and is not a theway binary; nothing was changed. Remove it, or set THEWAY_INSTALL_DIR to another folder\n`,
    )
    expect(readFileSync(bin(env), "utf-8")).toBe("@echo another tool\r\n")
    expect(existsSync(shim(env))).toBe(false)
    expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
    expect(existsSync(join(env.claude, "settings.json"))).toBe(false)
    expect(existsSync(env.theway)).toBe(false)
  },
)

test.skipIf(process.platform !== "win32")(
  "uninstall removes theway.exe and keeps a theway.cmd it did not write",
  () => {
    const env = setup({ defaultHome: true })
    expect(run(env, "install").status).toBe(0)
    const res = run(env, "uninstall")
    expect(res.status).toBe(0)
    expect(res.stdout).toBe(`Removed theway from ${env.claude} and ${bin(env)}. ${env.theway} was kept.\n`)
    expect(existsSync(bin(env))).toBe(false)

    expect(run(env, "install").status).toBe(0)
    writeFileSync(shim(env), "@echo another tool\r\n")
    const again = run(env, "uninstall")
    expect(again.status).toBe(0)
    expect(again.stdout).toBe(`Removed theway from ${env.claude} and ${bin(env)}. ${env.theway} was kept.\n`)
    expect(existsSync(bin(env))).toBe(false)
    expect(readFileSync(shim(env), "utf-8")).toBe("@echo another tool\r\n")
  },
)

test.skipIf(process.platform !== "win32")(
  "install does not warn about a theway.cmd in node_modules\\.bin, and warns about one elsewhere on PATH",
  () => {
    const env = setup()
    const npm = join(env.root, "proj", "node_modules", ".bin")
    put(join(npm, "theway.cmd"), "@echo npx\r\n")
    env.path = [npm, dirname(bin(env)), BASE_PATH].join(delimiter)
    const quiet = run(env, "install")
    expect([quiet.status, quiet.stderr]).toEqual([0, ""])
    const other = join(env.root, "other", "theway.cmd")
    put(other, "@echo other\r\n")
    env.path = [npm, dirname(other), dirname(bin(env)), BASE_PATH].join(delimiter)
    const warned = run(env, "install")
    expect(warned.status).toBe(0)
    expect(warned.stderr).toContain(`theway: warning: ${other} comes before ${bin(env)} on PATH`)
  },
)

test.skipIf(process.platform !== "win32")("uninstall removes a Node-era theway and theway.cmd", () => {
  const env = setup({ defaultHome: true })
  expect(run(env, "install").status).toBe(0)
  const nodeEra = join(dirname(bin(env)), "theway")
  put(nodeEra, `#!/usr/bin/env node\n// ${MARKER}\n`)
  put(shim(env), SHIM_TEXT)
  const res = run(env, "uninstall")
  expect(res.status).toBe(0)
  expect(res.stdout).toBe(
    `Removed theway from ${env.claude} and ${bin(env)} and ${nodeEra} and ${shim(env)}. ${env.theway} was kept.\n`,
  )
})

test.skipIf(process.platform !== "win32")(
  "uninstall run from the installed theway.exe moves it aside and says so",
  () => {
    const env = setup({ defaultHome: true })
    expect(run(env, "install").status).toBe(0)
    const res = runInstalled(env, "uninstall")
    expect(res.status).toBe(0)
    expect(res.stdout).toBe(`Removed theway from ${env.claude} and ${bin(env)}. ${env.theway} was kept.\n`)
    expect(res.stderr).toMatch(
      new RegExp(
        `^theway: ${escapeRegExp(bin(env))} is still running; it was moved to ${escapeRegExp(bin(env))}\\.old-\\d+ and is deleted by the next install, or by hand once it exits\n$`,
      ),
    )
    expect(existsSync(bin(env))).toBe(false)
  },
)

/** The `theway.exe.old-<pid>` copies install or uninstall moved aside in the install dir. */
const movedAside = (env: Env) => readdirSync(dirname(bin(env))).filter((n) => /^theway\.exe\.old-\d+$/.test(n))

test.skipIf(process.platform !== "win32")(
  "install over a running theway.exe moves it aside, and the next install deletes it once it exited",
  async () => {
    const env = setup({ defaultHome: true })
    expect(run(env, "install").status).toBe(0)
    const dashboard = spawn(bin(env), ["dashboard", "--port", "0"], {
      cwd: env.root,
      env: vars(env),
      stdio: ["ignore", "pipe", "pipe"],
    })
    const exited = new Promise<void>((done) => dashboard.on("exit", () => done()))
    try {
      let stdout = ""
      await new Promise<void>((done, fail) => {
        dashboard.stdout.setEncoding("utf-8")
        dashboard.stdout.on("data", (d: string) => {
          stdout += d
          if (stdout.includes("\n")) done()
        })
        dashboard.on("exit", (code) => fail(new Error(`theway dashboard exited (${code})`)))
      })
      expect(stdout).toMatch(/^theway dashboard: http:\/\/127\.0\.0\.1:\d+\/\n$/)
      const res = run(env, "install")
      expect(res.status).toBe(0)
      expect(readFileSync(bin(env))).toEqual(readFileSync(THEWAY_BIN))
      expect(movedAside(env).length).toBe(1)
    } finally {
      dashboard.kill("SIGTERM")
      await exited
    }
    expect(run(env, "install").status).toBe(0)
    expect(movedAside(env)).toEqual([])
  },
)

test.skipIf(process.platform !== "win32")(
  "install after an uninstall run from the installed theway.exe deletes the copy it moved aside",
  () => {
    const env = setup({ defaultHome: true })
    expect(run(env, "install").status).toBe(0)
    expect(runInstalled(env, "uninstall").status).toBe(0)
    expect(movedAside(env).length).toBe(1)
    expect(run(env, "install").status).toBe(0)
    expect(movedAside(env)).toEqual([])
    expect(readFileSync(bin(env))).toEqual(readFileSync(THEWAY_BIN))
  },
)

const refusedHome = (home: string, reason: string) =>
  `theway: refusing data home ${home}: ${reason}; set THEWAY_HOME or --home to a dedicated folder\n`

test.skipIf(process.platform !== "win32")("install refuses a --home that is not on a drive letter", () => {
  const env = setup({ defaultHome: true })
  const home = "\\\\localhost\\c$\\theway-test"
  const res = run(env, "install", "--home", home)
  expect([res.status, res.stderr]).toEqual([1, refusedHome(home, "it is not on a drive letter")])
  nothingWritten(env)
})

test.skipIf(process.platform !== "win32")("install refuses a drive root as --home", () => {
  const env = setup({ defaultHome: true })
  const root = parse(tmpdir()).root
  const res = run(env, "install", "--home", root)
  expect([res.status, res.stderr]).toEqual([1, refusedHome(root, "it is your home folder or one of its parents")])
  nothingWritten(env)
})

test.skipIf(process.platform !== "win32")(
  "install refuses another case or the long-name form of the home or a parent as --home",
  () => {
    const env = setup({ defaultHome: true })
    for (const home of [env.home.toUpperCase(), realpathSync.native(env.root)]) {
      const res = run(env, "install", "--home", home)
      expect([res.status, res.stderr]).toEqual([1, refusedHome(home, "it is your home folder or one of its parents")])
      nothingWritten(env)
    }
  },
)

test.skipIf(process.platform !== "win32")("expandHome expands ~\\ under the user's home", () => {
  expect(expandHome("~\\x")).toBe(join(homedir(), "x"))
})

test("install --standards sre,quality turns on exactly those two keys and keeps config.default.yaml shipped", () => {
  const env = setup()
  const res = run(env, "install", "--standards", "sre,quality")
  expect(res.status).toBe(0)
  const shipped = readFileSync(SHIPPED_CONFIG, "utf-8").split("\n")
  const written = readFileSync(join(env.theway, "config.yaml"), "utf-8").split("\n")
  expect(written.length).toBe(shipped.length)
  const diff = written.flatMap((line, i) => (line !== shipped[i] ? [[shipped[i - 1], line]] : []))
  expect(diff).toEqual([
    ["  sre:", "    enabled: true"],
    ["  quality:", "    enabled: true"],
  ])
  expect(readFileSync(join(env.theway, "config.default.yaml"), "utf-8")).toBe(readFileSync(SHIPPED_CONFIG, "utf-8"))
  expect(res.stdout).not.toContain("Opt-in standards are off")
})

test("install --standards none writes the shipped config with no line", () => {
  const env = setup()
  const res = run(env, "install", "--standards", "none")
  expect(res.status).toBe(0)
  expect(readFileSync(join(env.theway, "config.yaml"), "utf-8")).toBe(readFileSync(SHIPPED_CONFIG, "utf-8"))
  expect(res.stdout).not.toContain("Opt-in standards are off")
})

test("install with no flag and no terminal writes the shipped config and prints the opt-in line", () => {
  const env = setup()
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(readFileSync(join(env.theway, "config.yaml"), "utf-8")).toBe(readFileSync(SHIPPED_CONFIG, "utf-8"))
  expect(res.stdout).toContain(OFF_LINE(env.theway))
})

test("install over an existing config.yaml prints no opt-in line", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).not.toContain("Opt-in standards are off")
})

test("install --standards with an unknown key exits 1 and writes nothing", () => {
  for (const [value, element] of [
    ["sre,bogus", "bogus"],
    ["sre,", ""],
    ["", ""],
  ]) {
    const env = setup()
    const res = run(env, "install", "--standards", value)
    expect(res.status).toBe(1)
    expect(res.stderr).toBe(
      `theway: unknown standard '${element}' in --standards; valid: core_principles, sre, web_development, quality, or none\n`,
    )
    nothingWritten(env)
  }
})

test("install --standards none,sre exits 1 and writes nothing", () => {
  const env = setup()
  const res = run(env, "install", "--standards", "none,sre")
  expect(res.status).toBe(1)
  expect(res.stderr).toBe("theway: --standards none cannot be combined with other standards\n")
  nothingWritten(env)
})

test("install --standards none,none exits 1 and writes nothing", () => {
  const env = setup()
  const res = run(env, "install", "--standards", "none,none")
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(
    "theway: unknown standard 'none' in --standards; valid: core_principles, sre, web_development, quality, or none\n",
  )
  nothingWritten(env)
})

test("install --standards on an existing home exits 1 and leaves config.yaml as it is", () => {
  const env = setup()
  const config = join(env.theway, "config.yaml")
  put(config, "standards:\n  sre:\n    enabled: false\n")
  const before = readFileSync(config)
  const res = run(env, "install", "--standards", "sre")
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(
    `theway: --standards applies only to a first install; ${config} exists, so set standards.<key>.enabled there instead; nothing was changed\n`,
  )
  expect(readFileSync(config)).toEqual(before)
  expect(readdirSync(env.theway)).toEqual(["config.yaml"])
  expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
  expect(existsSync(bin(env))).toBe(false)
})

test("install --standards bogus on an existing home gives the unknown-standard message", () => {
  const env = setup()
  const config = join(env.theway, "config.yaml")
  put(config, "standards: {}\n")
  const res = run(env, "install", "--standards", "bogus")
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(
    "theway: unknown standard 'bogus' in --standards; valid: core_principles, sre, web_development, quality, or none\n",
  )
  expect(readFileSync(config, "utf-8")).toBe("standards: {}\n")
  expect(readdirSync(env.theway)).toEqual(["config.yaml"])
  expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
  expect(existsSync(bin(env))).toBe(false)
})

test("the standards prompt hints are the comments above each opt-in key of the shipped config", () => {
  expect(Object.keys(OPT_IN_HINTS)).toEqual(OPT_IN_KEYS)
  const lines = readFileSync(SHIPPED_CONFIG, "utf-8").split("\n")
  for (const key of OPT_IN_KEYS) {
    const i = lines.indexOf(`  ${key}:`)
    expect(i).toBeGreaterThan(0)
    expect(lines[i - 1]).toBe(`  # ${OPT_IN_HINTS[key]}`)
    expect(lines[i + 1]).toBe("    enabled: false")
  }
})

test("dist/theway.js bundles @clack/prompts instead of importing it", () => {
  const text = readFileSync(CLI, "utf-8")
  expect(text).not.toMatch(/(\bfrom\s*|\bimport\s*\(?\s*|\brequire\s*\(\s*)["']@clack\//)
  const pkg = JSON.parse(readFileSync(join(REPO, "package.json"), "utf-8"))
  expect(pkg.dependencies).toBeUndefined()
})

// Needs a chmod-based permission error.
test.skipIf(process.platform === "win32" || process.getuid?.() === 0)(
  "install refuses a plugin folder it cannot move and changes nothing",
  () => {
    const env = setup()
    expect(run(env, "install").status).toBe(0)
    const plugin = join(env.claude, "skills", "theway")
    const defaults = join(env.theway, "config.default.yaml")
    const binTime = statSync(bin(env)).mtimeMs
    const defaultsTime = statSync(defaults).mtimeMs
    chmodSync(plugin, 0o555)
    try {
      const res = run(env, "install")
      expect(res.status).toBe(1)
      expect(res.stderr).toStartWith(`theway: cannot write ${plugin}: Permission denied`)
      expect(res.stderr).toEndWith("; nothing was changed\n")
      expect(res.stderr.split("\n").length).toBe(2)
      expect(statSync(bin(env)).mtimeMs).toBe(binTime)
      expect(statSync(defaults).mtimeMs).toBe(defaultsTime)
      expect(existsSync(plugin)).toBe(true)
      expect(
        readdirSync(env.claude).filter((n) => n.startsWith(".theway-old-") || n.startsWith(".theway-install-")),
      ).toEqual([])
    } finally {
      chmodSync(plugin, 0o755)
    }
  },
)

test("install reports what it wrote when the data home cannot be written", () => {
  const env = setup()
  // A file where a shipped folder goes: not a directory, so the checks before the writes do not look at it.
  put(join(env.theway, "prompts"), "not a folder\n")
  const res = run(env, "install")
  expect(res.status).toBe(1)
  const plugin = join(env.claude, "skills", "theway")
  const lines = res.stderr.trimEnd().split("\n")
  const last = lines[lines.length - 1]
  expect(last).toStartWith("theway: install stopped: the data home could not be written; already written: ")
  expect(last).toContain(`the plugin in ${plugin}`)
  expect(last).toContain(`the theway binary at ${bin(env)}`)
  expect(lines.length).toBe(2)
  expect(lines[0]).toStartWith("theway: ")
  expect(existsSync(join(plugin, ".claude-plugin", "plugin.json"))).toBe(true)
  expect(existsSync(bin(env))).toBe(true)
})

test("uninstall refuses invalid settings and removes nothing", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const settings = join(env.claude, "settings.json")
  writeFileSync(settings, "{")
  const res = run(env, "uninstall")
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(`theway: ${settings} is not valid settings JSON; nothing was changed\n`)
  expect(existsSync(join(env.claude, "skills", "theway"))).toBe(true)
  expect(existsSync(bin(env))).toBe(true)
  expect(existsSync(pointer(env))).toBe(true)
})

// Needs a chmod-based permission error.
test.skipIf(process.platform === "win32" || process.getuid?.() === 0)(
  "install refuses an unreadable settings file",
  () => {
    const env = setup()
    const settings = join(env.claude, "settings.json")
    put(settings, "{}\n")
    chmodSync(settings, 0o000)
    try {
      const res = run(env, "install")
      expect(res.status).toBe(1)
      expect(res.stderr).toStartWith(`theway: cannot read ${settings}: Permission denied`)
      expect(res.stderr).toEndWith("; nothing was changed\n")
      expect(res.stderr.split("\n").length).toBe(2)
      nothingWritten(env)
    } finally {
      chmodSync(settings, 0o644)
    }
  },
)

test("uninstall reports what it removed when a later step fails", () => {
  const env = setup({ defaultHome: true })
  const data = join(env.root, "data")
  expect(run(env, "install", "--home", data).status).toBe(0)
  // A folder where the pointer file is: the checks pass (its folder is writable), the delete fails.
  rmSync(pointer(env))
  mkdirSync(pointer(env))
  const plugin = join(env.claude, "skills", "theway")
  const res = run(env, "uninstall")
  expect(res.status).toBe(1)
  expect(res.stderr).toStartWith("theway: uninstall stopped: ")
  expect(res.stderr).toEndWith(`; already removed: the plugin in ${plugin}, the theway binary at ${bin(env)}\n`)
  expect(existsSync(plugin)).toBe(false)
  expect(existsSync(bin(env))).toBe(false)
})

test("install writes a custom home's pointer through a dangling link", () => {
  const env = setup({ defaultHome: true })
  const data = join(env.root, "data")
  expect(run(env, "install", "--home", data).status).toBe(0)
  const target = join(env.root, "pointer-target")
  rmSync(pointer(env))
  symlinkSync(target, pointer(env))
  const res = run(env, "install", "--home", data)
  expect(res.stderr).toBe("")
  expect(res.status).toBe(0)
  expect(readFileSync(target, "utf-8")).toBe(`${data}\n`)
})

/** The version the binary is built with: package.json's. */
const pluginVersion = (): string => JSON.parse(readFileSync(join(REPO, "package.json"), "utf-8")).version

/** Runs `binary` (THEWAY_BIN by default) with `THEWAY_CHANNEL` set to `channel` when given. */
function runAs(env: Env, channel: string | undefined, args: string[], binary = THEWAY_BIN) {
  return spawnSync(binary, args, {
    encoding: "utf-8",
    env: { ...vars(env), ...(channel !== undefined ? { THEWAY_CHANNEL: channel } : {}) },
  })
}

/** The path the package manager's sentence of the uninstall line names, physical, and the line without it. */
function managerSentence(stdout: string, manager: string): { exe: string; line: string } {
  const match = stdout.match(new RegExp(` ${manager} manages (.+?): run `))
  expect(match).not.toBeNull()
  const named = (match as RegExpMatchArray)[1]
  return { exe: realpathSync(named), line: stdout.replace(named, "<exe>") }
}

const NPM_UNINSTALL =
  "run npm uninstall -g @pixelfactoryio/theway, or npm uninstall @pixelfactoryio/theway in the project that installed it."

test("install with THEWAY_CHANNEL=npm writes no binary and leaves it out of the line; uninstall names npm", () => {
  const env = setup()
  env.installDir = join(env.root, "tools")
  const res = runAs(env, "npm", ["install"])
  expect(res.status).toBe(0)
  expect(res.stderr).toBe("")
  expect(existsSync(bin(env))).toBe(false)
  expect(existsSync(env.installDir)).toBe(false)
  expect(res.stdout).not.toContain("to your PATH")
  const plugin = join(env.claude, "skills", "theway")
  expect(res.stdout).toEndWith(
    `Installed theway ${pluginVersion()} to ${plugin} (theway@skills-dir) and ${env.theway}. Start a new Claude Code session or run /reload-plugins.\n`,
  )
  expect(existsSync(join(plugin, ".claude-plugin", "plugin.json"))).toBe(true)

  const removed = runAs(env, "npm", ["uninstall"])
  expect(removed.status).toBe(0)
  const { exe, line } = managerSentence(removed.stdout, "npm")
  expect(exe).toBe(realpathSync(THEWAY_BIN))
  expect(line).toBe(`Removed theway from ${env.claude}. ${env.theway} was kept. npm manages <exe>: ${NPM_UNINSTALL}\n`)
  expect(existsSync(plugin)).toBe(false)
  expect(existsSync(THEWAY_BIN)).toBe(true)
})

test("install with THEWAY_CHANNEL=npx copies the binary as before", () => {
  const env = setup()
  const res = runAs(env, "npx", ["install"])
  expect(res.status).toBe(0)
  expect(readFileSync(bin(env))).toEqual(readFileSync(THEWAY_BIN))
  expect(res.stdout).toContain(`(theway@skills-dir), ${bin(env)} and ${env.theway}.`)
  const removed = runAs(env, "npx", ["uninstall"])
  expect(removed.stdout).toBe(`Removed theway from ${env.claude} and ${bin(env)}. ${env.theway} was kept.\n`)
})

test("install under npm warns of a theway copy in the install dir and leaves it in place", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const before = readFileSync(bin(env))
  const res = runAs(env, "npm", ["install"])
  expect(res.status).toBe(0)
  expect(res.stderr).toBe(`theway: warning: ${bin(env)} is another copy of theway, not updated by npm; delete it\n`)
  expect(readFileSync(bin(env))).toEqual(before)
})

test("install under npm leaves a theway in the install dir that it did not write, without a message", () => {
  const env = setup()
  put(bin(env), "#!/bin/sh\necho another tool\n")
  const res = runAs(env, "npm", ["install"])
  expect(res.status).toBe(0)
  expect(res.stderr).toBe("")
  expect(readFileSync(bin(env), "utf-8")).toBe("#!/bin/sh\necho another tool\n")
})

test.skipIf(process.platform === "win32")(
  "install from a Homebrew keg writes no binary; uninstall keeps it and names brew uninstall",
  () => {
    const env = setup()
    const keg = join(env.root, "Cellar", "theway", "9.9.9")
    const brewed = join(keg, "bin", "theway")
    mkdirSync(dirname(brewed), { recursive: true })
    copyFileSync(THEWAY_BIN, brewed)
    chmodSync(brewed, 0o755)
    put(join(keg, "INSTALL_RECEIPT.json"), "{}\n")
    const res = runAs(env, undefined, ["install"], brewed)
    expect(res.status).toBe(0)
    expect(res.stderr).toBe("")
    expect(existsSync(bin(env))).toBe(false)
    expect(res.stdout).not.toContain("to your PATH")
    const plugin = join(env.claude, "skills", "theway")
    expect(res.stdout).toEndWith(
      `Installed theway ${pluginVersion()} to ${plugin} (theway@skills-dir) and ${env.theway}. Start a new Claude Code session or run /reload-plugins.\n`,
    )

    const removed = runAs(env, undefined, ["uninstall"], brewed)
    expect(removed.status).toBe(0)
    const { exe, line } = managerSentence(removed.stdout, "Homebrew")
    expect(exe).toBe(realpathSync(brewed))
    expect(line).toBe(
      `Removed theway from ${env.claude}. ${env.theway} was kept. Homebrew manages <exe>: run brew uninstall theway.\n`,
    )
    expect(existsSync(brewed)).toBe(true)

    // Without its receipt, the keg is not Homebrew's: install copies the binary.
    rmSync(join(keg, "INSTALL_RECEIPT.json"))
    expect(runAs(env, undefined, ["install"], brewed).status).toBe(0)
    expect(readFileSync(bin(env))).toEqual(readFileSync(brewed))
  },
)

test.skipIf(process.platform === "win32")(
  "uninstall from a Homebrew keg keeps brew's link to it in the install dir",
  () => {
    const env = setup()
    const keg = join(env.root, "Cellar", "theway", "9.9.9")
    const brewed = join(keg, "bin", "theway")
    mkdirSync(dirname(brewed), { recursive: true })
    copyFileSync(THEWAY_BIN, brewed)
    chmodSync(brewed, 0o755)
    put(join(keg, "INSTALL_RECEIPT.json"), "{}\n")
    // THEWAY_INSTALL_DIR is brew's bin folder, where <dir>/theway is brew's link into the keg.
    env.installDir = join(env.root, "brew-bin")
    mkdirSync(env.installDir, { recursive: true })
    symlinkSync(brewed, bin(env))
    const res = runAs(env, undefined, ["install"], bin(env))
    expect(res.status).toBe(0)
    expect(res.stderr).toBe("")
    const removed = runAs(env, undefined, ["uninstall"], bin(env))
    expect(removed.status).toBe(0)
    expect(removed.stdout).toStartWith(`Removed theway from ${env.claude}. `)
    expect(lstatSync(bin(env)).isSymbolicLink()).toBe(true)
    expect(existsSync(brewed)).toBe(true)
  },
)
