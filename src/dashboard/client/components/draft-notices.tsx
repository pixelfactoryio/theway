import { cn } from "cn"
import { Link } from "wouter"

import { ChangeDialogs } from "@/components/change-dialogs"
import { type CodeLanguage, DiffView } from "@/components/code-view"
import type { FileDraft } from "@/components/file-draft"
import { ErrorStrip } from "@/components/file-page"
import { Button, buttonVariants } from "@/components/ui/button"
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { DIALOG_TITLE } from "@/components/ui-classes"
import { useBelowSm } from "@/hooks/use-below-sm"
import type { AlertLine } from "@/lib/alert-lines"
import { StateNotice } from "@/shell/state"

/**
 * The strip shown when a save was refused because the file changed on disk since it was opened: Reload (asks first),
 * Compare (the side-by-side diff) and Keep mine (asks first, then writes the draft over the file on disk); below `sm`
 * the actions go under the title.
 */
export function ConflictNotice({
  onReload,
  onCompare,
  onKeepMine,
  canKeepMine,
}: {
  onReload: () => void
  onCompare: () => void
  onKeepMine: () => void
  canKeepMine: boolean
}) {
  return (
    <StateNotice
      tone="warning"
      title="This file changed on disk since you opened it"
      // Below `sm` the three actions go under the title, which keeps its width.
      className="max-sm:flex-wrap max-sm:*:data-[slot=notice-action]:basis-full max-sm:*:data-[slot=notice-action]:pl-7"
      action={
        <>
          <Button variant="outline" size="xs" onClick={onReload}>
            Reload
          </Button>
          <Button variant="outline" size="xs" onClick={onCompare}>
            Compare
          </Button>
          <Button variant="outline" size="xs" onClick={onKeepMine} disabled={!canKeepMine}>
            Keep mine
          </Button>
        </>
      }
    />
  )
}

/** The strip shown when the open file was deleted (or renamed) on disk: its draft stays, and Save writes it again. */
export function DeletedNotice() {
  return (
    <StateNotice tone="warning" title="This file was deleted on disk">
      Save writes it again.
    </StateNotice>
  )
}

/** The strip shown when the open change was archived or deleted: a link to its archived copy when there is one. */
export function ChangeGoneNotice({ archivedHref }: { archivedHref: string | null }) {
  return (
    <StateNotice
      tone="info"
      title="This change is no longer here"
      action={
        archivedHref !== null ? (
          // `cn` drops the base's `border-transparent`, which `buttonVariants` alone keeps over the outline's border.
          <Link href={archivedHref} className={cn(buttonVariants({ variant: "outline", size: "xs" }))}>
            Open the archived copy
          </Link>
        ) : undefined
      }
    />
  )
}

/** The strip shown when the last save failed, with the reason. */
export function SaveFailureNotice({ message }: { message: string }) {
  return (
    <StateNotice tone="error" title="The file could not be saved">
      {message}
    </StateNotice>
  )
}

/**
 * The Compare dialog: the file on disk and the draft, read-only, side by side from the `sm` breakpoint up (the disk at
 * the left) and as one unified diff below it; Cancel, Reload and Keep mine, each as the conflict strip's.
 */
export function CompareDialog({
  name,
  disk,
  draft,
  language,
  onClose,
  onReload,
  onKeepMine,
  canKeepMine,
}: {
  name: string
  /** The file's text on disk; `null` while the dialog is closed. */
  disk: string | null
  draft: string
  language: CodeLanguage
  onClose: () => void
  onReload: () => void
  onKeepMine: () => void
  canKeepMine: boolean
}) {
  const narrow = useBelowSm()
  return (
    <Dialog open={disk !== null} onOpenChange={(next) => (next ? undefined : onClose())}>
      <DialogContent className="flex h-[calc(100svh-2rem)] max-h-[48rem] flex-col gap-0 p-0 sm:max-w-5xl">
        <DialogHeader className="gap-1 border-b px-4 pt-4 pb-3">
          <DialogTitle className={DIALOG_TITLE}>Compare with the file on disk</DialogTitle>
          <p className="truncate font-mono text-xs text-muted-foreground">{name}</p>
        </DialogHeader>
        {narrow ? null : (
          <div className="grid shrink-0 grid-cols-2 border-b text-xs text-muted-foreground">
            <span className="px-4 py-2">On disk</span>
            <span className="border-l px-4 py-2">Your edits</span>
          </div>
        )}
        <div className="min-h-0 flex-1">
          {disk !== null ? (
            <DiffView
              original={disk}
              text={draft}
              layout={narrow ? "unified" : "split"}
              language={language}
              names={{ original: "On disk", text: "Your edits" }}
            />
          ) : null}
        </div>
        <DialogFooter className="m-0 rounded-b-xl">
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="outline" onClick={onReload}>
            Reload
          </Button>
          <Button onClick={onKeepMine} disabled={!canKeepMine}>
            Keep mine
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/**
 * The stack under the tabs, from the top: the conflict or the deleted file, the save failure, then the check failure or
 * the error alert. On History the error alert is hidden. Unsaved edits show in the tab row's `SaveControls` and the
 * status bar.
 */
export function DraftNotices({
  draft,
  lines,
  history,
}: {
  draft: FileDraft
  lines: readonly AlertLine[]
  history: boolean
}) {
  return (
    <>
      {draft.conflict ? (
        <ConflictNotice
          onReload={draft.reload}
          onCompare={draft.compare}
          onKeepMine={draft.keepMine}
          canKeepMine={draft.canKeepMine}
        />
      ) : null}
      {draft.deleted ? <DeletedNotice /> : null}
      {draft.saveFailure !== null ? <SaveFailureNotice message={draft.saveFailure} /> : null}
      {draft.checkFailure !== null ? (
        <StateNotice tone="error" title="The check could not run">
          {draft.checkFailure}
        </StateNotice>
      ) : history ? null : (
        <ErrorStrip lines={lines} />
      )}
    </>
  )
}

/** The page's confirmations (Discard, Save with errors, Reload, Keep mine and leaving the page) and Compare. */
export function DraftDialogs({ draft }: { draft: FileDraft }) {
  return (
    <>
      <ChangeDialogs
        confirm={draft.confirm}
        setConfirm={draft.setConfirm}
        onDiscard={draft.doDiscard}
        onReload={() => void draft.doReload()}
        onKeepMine={() => void draft.doKeepMine()}
        onLeaveSave={(proceed) => {
          draft.setConfirm(null)
          void draft.save(false).then((ok) => {
            if (ok) proceed()
          })
        }}
      />
      <CompareDialog
        name={draft.docName}
        disk={draft.compared}
        draft={draft.text ?? ""}
        language={draft.language}
        onClose={draft.closeCompare}
        onReload={() => {
          draft.closeCompare()
          draft.reload()
        }}
        onKeepMine={() => {
          draft.closeCompare()
          draft.keepMine()
        }}
        canKeepMine={draft.canKeepMine}
      />
    </>
  )
}
