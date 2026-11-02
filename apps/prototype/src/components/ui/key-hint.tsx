/** `KeyHint`: a shortcut as a key cap, in the ink of what it sits in, as the app's hierarchical styles. */
export function KeyHint({ keys }: { keys: string }) {
  return (
    <kbd className="rounded-badge border border-b-2 border-current/20 bg-current/8 px-xs font-sans text-caption tabular-nums opacity-70">
      {keys}
    </kbd>
  );
}
