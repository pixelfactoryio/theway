import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Button } from "@/components/ui/button"
import { DIALOG_TITLE } from "@/components/ui-classes"
import type { Confirm } from "@/drafts/use-drafts"
import { saveWithErrors } from "@/lib/edit"

/**
 * The page's confirmations: Discard (of edits, or of a file deleted on disk), Reload, Keep mine, Save with errors, and
 * leaving the page. Each says what it asks
 * in its title, what follows in one line under it, and names its actions; the safe one first, the one asked for last.
 * With `canSave` false (the change is no longer here), leaving offers only Discard and leave, and Stay.
 */
export function ChangeDialogs({
  confirm,
  setConfirm,
  onDiscard,
  onReload,
  onKeepMine,
  onLeaveSave,
  canSave = true,
}: {
  confirm: Confirm | null
  setConfirm: (c: Confirm | null) => void
  onDiscard: (file: string) => void
  onReload: (file: string) => void
  onKeepMine: (file: string) => void
  onLeaveSave: (proceed: () => void) => void
  canSave?: boolean
}) {
  const close = () => {
    if (confirm?.kind === "errors") confirm.answer(false)
    setConfirm(null)
  }
  return (
    <AlertDialog open={confirm !== null} onOpenChange={(next) => (next ? undefined : close())}>
      <AlertDialogContent>
        {confirm?.kind === "discard" && confirm.deleted ? (
          <>
            <AlertDialogHeader>
              <AlertDialogTitle className={DIALOG_TITLE}>Discard this file?</AlertDialogTitle>
              <AlertDialogDescription>
                <span className="font-mono text-xs text-foreground">{confirm.name}</span> was deleted on disk. Its text
                is dropped from this page.
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Keep editing</AlertDialogCancel>
              <AlertDialogAction
                onClick={() => {
                  setConfirm(null)
                  onDiscard(confirm.name)
                }}
              >
                Discard
              </AlertDialogAction>
            </AlertDialogFooter>
          </>
        ) : confirm?.kind === "discard" || confirm?.kind === "reload" ? (
          <>
            <AlertDialogHeader>
              <AlertDialogTitle className={DIALOG_TITLE}>Discard unsaved changes?</AlertDialogTitle>
              <AlertDialogDescription>
                {confirm.kind === "discard" ? (
                  <>
                    Your unsaved edits to <span className="font-mono text-xs text-foreground">{confirm.name}</span> are
                    dropped.
                  </>
                ) : (
                  <>
                    Your unsaved edits to <span className="font-mono text-xs text-foreground">{confirm.name}</span> are
                    dropped and the file is loaded as it is on disk.
                  </>
                )}
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Keep editing</AlertDialogCancel>
              <AlertDialogAction
                onClick={() => {
                  setConfirm(null)
                  if (confirm.kind === "discard") onDiscard(confirm.name)
                  else onReload(confirm.name)
                }}
              >
                {confirm.kind === "discard" ? "Discard" : "Reload"}
              </AlertDialogAction>
            </AlertDialogFooter>
          </>
        ) : confirm?.kind === "keep" ? (
          <>
            <AlertDialogHeader>
              <AlertDialogTitle className={DIALOG_TITLE}>Overwrite the file on disk?</AlertDialogTitle>
              <AlertDialogDescription>Your edits replace the changes made on disk.</AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Cancel</AlertDialogCancel>
              <AlertDialogAction
                onClick={() => {
                  setConfirm(null)
                  onKeepMine(confirm.name)
                }}
              >
                Overwrite
              </AlertDialogAction>
            </AlertDialogFooter>
          </>
        ) : confirm?.kind === "errors" ? (
          <>
            <AlertDialogHeader>
              <AlertDialogTitle className={DIALOG_TITLE}>{saveWithErrors(confirm.n)}</AlertDialogTitle>
              <AlertDialogDescription>The file is written as it is, errors included.</AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Cancel</AlertDialogCancel>
              <AlertDialogAction
                onClick={() => {
                  confirm.answer(true)
                  setConfirm(null)
                }}
              >
                Save anyway
              </AlertDialogAction>
            </AlertDialogFooter>
          </>
        ) : confirm?.kind === "leave" && !canSave ? (
          <>
            <AlertDialogHeader>
              <AlertDialogTitle className={DIALOG_TITLE}>Leave with unsaved changes?</AlertDialogTitle>
              <AlertDialogDescription>
                This change is no longer here, so your edits cannot be saved.
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Stay</AlertDialogCancel>
              <AlertDialogAction
                onClick={() => {
                  setConfirm(null)
                  confirm.proceed()
                }}
              >
                Discard and leave
              </AlertDialogAction>
            </AlertDialogFooter>
          </>
        ) : confirm?.kind === "leave" ? (
          <>
            <AlertDialogHeader>
              <AlertDialogTitle className={DIALOG_TITLE}>Leave with unsaved changes?</AlertDialogTitle>
              <AlertDialogDescription>Save them before you leave, or discard them.</AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Keep editing</AlertDialogCancel>
              <Button
                variant="outline"
                onClick={() => {
                  setConfirm(null)
                  confirm.proceed()
                }}
              >
                Discard
              </Button>
              <AlertDialogAction onClick={() => onLeaveSave(confirm.proceed)}>Save and leave</AlertDialogAction>
            </AlertDialogFooter>
          </>
        ) : null}
      </AlertDialogContent>
    </AlertDialog>
  )
}
