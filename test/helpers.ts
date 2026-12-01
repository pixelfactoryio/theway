/** Helpers shared by the test files. */
import { mkdirSync, writeFileSync } from "node:fs"
import { dirname, join } from "node:path"

/** Writes `text` to `path`, creating its folders. */
export function put(path: string, text: string): void {
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, text)
}

/** A string escaped for use inside a regular expression. */
export const escapeRegExp = (s: string): string => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")

/** The theway binary the suites run: `THEWAY_BIN` when set and non-empty, else the release build in `cli/target`. */
export const THEWAY_BIN =
  process.env.THEWAY_BIN !== undefined && process.env.THEWAY_BIN !== ""
    ? process.env.THEWAY_BIN
    : join(
        import.meta.dirname,
        "..",
        "cli",
        "target",
        "release",
        process.platform === "win32" ? "theway.exe" : "theway",
      )
