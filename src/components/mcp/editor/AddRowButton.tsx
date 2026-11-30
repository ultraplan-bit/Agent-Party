import React from "react";
import { Plus } from "lucide-react";
export function AddRowButton({
  onClick,
  children,
}: {
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="-ms-1.5 inline-flex h-7 items-center gap-1 self-start whitespace-nowrap rounded-control pe-2 ps-1.5 text-body font-medium text-fg-2 transition-colors hover:bg-subtle hover:text-fg-1"
    >
      <Plus aria-hidden="true" className="h-3.5 w-3.5" strokeWidth={2} />
      {children}
    </button>
  );
}
