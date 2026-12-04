'use client';
import Link from 'next/link';
import { Check, Copy } from 'lucide-react';
import { Tabs, TabsContent, TabsList, TabsTrigger } from 'fumadocs-ui/components/tabs.unstyled';
import { useCopyButton } from 'fumadocs-ui/utils/use-copy-button';

export type InstallCommand = { os: string; prompt: string; command: string };

/*
 * The install command as a window on the panel: a header with the OS choice and the link to the other methods, then the
 * chosen OS's command, wrapping as a terminal wraps it, with its copy button.
 */
export function InstallPill({ commands, className = '' }: { commands: readonly InstallCommand[]; className?: string }) {
  return (
    <Tabs
      defaultValue={commands[0]?.os}
      className={`min-w-0 overflow-hidden rounded-xl border border-line bg-panel shadow-panel ${className}`}
    >
      <div className="flex min-h-10 flex-wrap items-center justify-between gap-x-3 border-b border-line px-2 py-[5.5px]">
        <TabsList aria-label="Operating system" className="flex gap-0.5">
          {commands.map((c) => (
            <TabsTrigger
              key={c.os}
              value={c.os}
              className="h-7 whitespace-nowrap rounded-md px-2 text-code font-medium text-dim transition-colors hover:text-ink data-[state=active]:bg-band data-[state=active]:text-ink"
            >
              {c.os}
            </TabsTrigger>
          ))}
        </TabsList>
        <Link
          href="/docs/installation/"
          aria-label="Other ways to install"
          className="inline-block whitespace-nowrap px-2 text-code leading-7 text-[color-mix(in_oklab,var(--link)_85%,var(--foreground))] hover:underline"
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

function CommandLine({ prompt, command }: InstallCommand) {
  const [checked, onClick] = useCopyButton(() => navigator.clipboard.writeText(command));

  return (
    <div className="flex min-w-0 items-start gap-3 py-4 pl-4 pr-2 font-mono text-code">
      <span className="min-w-0 flex-1 py-1.5">
        <span aria-hidden="true" className="select-none text-dim">
          {prompt}{' '}
        </span>
        <code>{breakAfterSlashes(command)}</code>
      </span>
      <button
        type="button"
        onClick={onClick}
        aria-label={checked ? 'Copied' : 'Copy the install command'}
        className="flex size-8 shrink-0 items-center justify-center rounded-md text-dim transition-colors hover:bg-hover hover:text-ink"
      >
        {checked ? <Check className="size-4" /> : <Copy className="size-4" />}
      </button>
    </div>
  );
}

// A long command wraps at its spaces and after each "/" of its URL, never inside a word
function breakAfterSlashes(command: string) {
  return command.split('/').flatMap((part, i, parts) => (i < parts.length - 1 ? [part, '/', <wbr key={i} />] : [part]));
}
