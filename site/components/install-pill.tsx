'use client';
import Link from 'next/link';
import { Check, Copy } from 'lucide-react';
import { Tabs, TabsContent, TabsList, TabsTrigger } from 'fumadocs-ui/components/tabs.unstyled';
import { useCopyButton } from 'fumadocs-ui/utils/use-copy-button';

export type InstallCommand = { os: string; prompt: string; command: string };

/*
 * The install command on the panel, the dashboard's field with a hairline and 8px corners: a row with the OS switch
 * (the dashboard's Segmented switch, default size) and a link to the other methods, then the chosen OS's command with
 * its copy button. Each pill keeps its own choice, starting on the first entry.
 */
export function InstallPill({ commands, className = '' }: { commands: readonly InstallCommand[]; className?: string }) {
  return (
    <Tabs
      defaultValue={commands[0]?.os}
      className={`flex min-w-0 flex-col gap-1 rounded-lg border border-line bg-panel py-1 pl-3.5 pr-1 ${className}`}
    >
      <div className="flex min-h-8 flex-wrap items-center justify-between gap-x-3 gap-y-1 pr-2">
        <TabsList aria-label="Operating system" className="flex gap-0.5 rounded-lg bg-fd-muted p-0.5">
          {commands.map((c) => (
            <TabsTrigger
              key={c.os}
              value={c.os}
              className="h-6 whitespace-nowrap rounded-md px-2 text-code font-medium text-dim transition-colors hover:text-ink data-[state=active]:bg-panel data-[state=active]:text-ink data-[state=active]:shadow-xs data-[state=active]:ring-1 data-[state=active]:ring-inset data-[state=active]:ring-ink/10 dark:data-[state=active]:bg-ink/15"
            >
              {c.os}
            </TabsTrigger>
          ))}
        </TabsList>
        <Link
          href="/docs/installation/"
          aria-label="Other ways to install"
          className="inline-block whitespace-nowrap text-code leading-6 text-blue hover:underline"
        >
          Other ways<span className="max-sm:hidden"> to install</span>
        </Link>
      </div>
      {commands.map((c) => (
        <TabsContent key={c.os} value={c.os}>
          <CommandLine {...c} />
        </TabsContent>
      ))}
    </Tabs>
  );
}

// A long command wraps at its spaces and after each "/" of its URL, never inside a word
function breakAfterSlashes(command: string) {
  return command.split('/').flatMap((part, i, parts) => (i < parts.length - 1 ? [part, '/', <wbr key={i} />] : [part]));
}

function CommandLine({ prompt, command }: InstallCommand) {
  const [checked, onClick] = useCopyButton(() => navigator.clipboard.writeText(command));

  return (
    <div className="flex min-h-8 min-w-0 items-center gap-2.5 font-mono text-code">
      {/* The prompt runs inline with the command, so a wrapped command keeps it on its first line */}
      <span className="min-w-0">
        <span aria-hidden="true" className="select-none text-dim">
          {prompt}{' '}
        </span>
        <code>{breakAfterSlashes(command)}</code>
      </span>
      <button
        type="button"
        onClick={onClick}
        aria-label={checked ? 'Copied' : 'Copy the install command'}
        className="ml-auto flex size-8 shrink-0 items-center justify-center rounded-md text-dim transition-colors hover:bg-hover hover:text-ink"
      >
        {checked ? <Check className="size-4" /> : <Copy className="size-4" />}
      </button>
    </div>
  );
}
