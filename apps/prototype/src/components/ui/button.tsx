import { cva, type VariantProps } from "class-variance-authority";
import { Slot } from "radix-ui";
import type * as React from "react";

import { cn } from "@/lib/utils";

/** `CrampetButtonStyle`: the kinds and sizes the app's buttons have. */
const buttonVariants = cva(
  "inline-flex shrink-0 items-center justify-center gap-sm whitespace-nowrap rounded-control border border-transparent font-medium transition-colors disabled:pointer-events-none disabled:opacity-40 [&_svg]:pointer-events-none [&_svg]:shrink-0",
  {
    variants: {
      kind: {
        /** The one main action of a screen: ink on light, accent-lit dark on dark. */
        primary:
          "border-primary-action-ink/30 bg-primary-action text-primary-action-ink active:bg-primary-action/85",
        secondary: "border-hairline-strong bg-surface text-ink hover:bg-raised",
        /** Toolbar and row actions, and Cancel. */
        ghost: "text-ink-muted hover:bg-raised hover:text-ink",
        destructive: "border-fail/30 bg-fail-wash text-fail active:bg-fail/20",
        /** Starts or steers an agent: the accent, as agent activity is. */
        agent: "bg-glacier text-canvas active:bg-glacier/85",
      },
      size: {
        regular: "h-7 px-md text-callout [&_svg]:size-3.5",
        small: "h-6 px-sm text-caption [&_svg]:size-3",
      },
      iconOnly: { true: "px-0" },
    },
    compoundVariants: [
      { size: "regular", iconOnly: true, class: "w-7" },
      { size: "small", iconOnly: true, class: "w-6" },
    ],
    defaultVariants: { kind: "secondary", size: "regular", iconOnly: false },
  },
);

export function Button({
  className,
  kind,
  size,
  iconOnly,
  asChild = false,
  ...props
}: React.ComponentProps<"button"> & VariantProps<typeof buttonVariants> & { asChild?: boolean }) {
  const Component = asChild ? Slot.Root : "button";
  return (
    <Component
      data-slot="button"
      className={cn(buttonVariants({ kind, size, iconOnly }), className)}
      {...props}
    />
  );
}
