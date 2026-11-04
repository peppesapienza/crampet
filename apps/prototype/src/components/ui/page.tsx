import type * as React from "react";

/** `Page`: a page of the content column inside the prototype's margins. */
export function Page({ children }: { children: React.ReactNode }) {
  return <div className="flex flex-col gap-lg p-xl">{children}</div>;
}

/** `PageHeader`: the title over a subtle line, its actions on the trailing edge. */
export function PageHeader({
  title,
  subtitle,
  actions,
}: {
  title: React.ReactNode;
  subtitle: React.ReactNode;
  actions?: React.ReactNode;
}) {
  return (
    <div className="flex items-start gap-lg">
      <div className="flex min-w-0 flex-col gap-xxs">
        <h2 className="text-title2 font-semibold text-ink">{title}</h2>
        <p className="text-callout text-ink-subtle">{subtitle}</p>
      </div>
      <div className="ml-auto flex shrink-0 items-center gap-sm">{actions}</div>
    </div>
  );
}

/** `Panel`: surface on canvas with a hairline in place of a shadow; titled, its rows pad themselves. */
export function Panel({
  title,
  trailing,
  children,
}: {
  title?: React.ReactNode;
  trailing?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <section className="overflow-hidden rounded-panel border border-hairline bg-surface">
      {title === undefined ? (
        <div className="p-lg">{children}</div>
      ) : (
        <>
          <header className="flex items-center gap-sm border-b border-hairline px-lg py-sm">
            <h3 className="text-callout font-semibold text-ink">{title}</h3>
            <span className="ml-auto text-callout text-ink-subtle">{trailing}</span>
          </header>
          {children}
        </>
      )}
    </section>
  );
}

/** `InspectorSection`: an uppercase caption over its rows, flat on the sidebar. */
export function InspectorSection({
  title,
  children,
}: {
  title: string;
  children: React.ReactNode;
}) {
  return (
    <section className="flex flex-col">
      <h3 className="pb-lg text-caption font-medium tracking-[0.7px] text-ink-subtle uppercase">
        {title}
      </h3>
      <dl className="flex flex-col gap-sm text-callout">{children}</dl>
    </section>
  );
}

/** An inspector row: the name subtle on the leading edge, the value on the trailing one. */
export function InspectorRow({
  label,
  children,
}: {
  label: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <div className="flex items-baseline gap-md">
      <dt className="text-ink-subtle">{label}</dt>
      <dd className="ml-auto min-w-0 truncate text-right text-ink">{children}</dd>
    </div>
  );
}
