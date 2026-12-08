import { expect, test } from "bun:test"
import { inlineCode, isLinkTarget } from "../src/dashboard/client/lib/changes"

test("inline code and link targets", () => {
  expect(inlineCode("run `a b` then `c`.")).toEqual([
    { code: false, text: "run " },
    { code: true, text: "a b" },
    { code: false, text: " then " },
    { code: true, text: "c" },
    { code: false, text: "." },
  ])
  for (const ok of ["https://x", "http://x", "mailto:a@b"]) expect(isLinkTarget(ok)).toBe(true)
  for (const bad of ["javascript:alert(1)", "./other.md", "#a", "ftp://x", undefined])
    expect(isLinkTarget(bad)).toBe(false)
})
