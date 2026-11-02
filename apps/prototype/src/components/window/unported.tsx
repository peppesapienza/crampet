/** A page whose screen isn't ported from the artifact yet: what it will show, in a line. */
export function Unported({ title, summary }: { title: string; summary: string }) {
  return (
    <div className="grid h-full place-items-center p-xl text-center">
      <div className="flex max-w-[320px] flex-col items-center gap-sm">
        <h2 className="text-title2 font-semibold text-ink">{title}</h2>
        <p className="text-callout text-ink-subtle">{summary} Not ported to the prototype yet.</p>
      </div>
    </div>
  );
}
