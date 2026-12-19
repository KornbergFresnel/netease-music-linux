import { AlertCircle, CheckCircle2, Info, X } from "lucide-react";
import { cn } from "../lib/format";
import { useToastStore, type ToastKind } from "../stores/toast";

const ICONS: Record<ToastKind, typeof Info> = {
  info: Info,
  success: CheckCircle2,
  error: AlertCircle,
};

const STYLES: Record<ToastKind, string> = {
  info: "text-sky-400",
  success: "text-emerald-400",
  error: "text-red-400",
};

export function Toaster() {
  const toasts = useToastStore((s) => s.toasts);
  const dismiss = useToastStore((s) => s.dismiss);
  if (toasts.length === 0) return null;
  return (
    <div className="pointer-events-none fixed right-4 bottom-24 z-50 flex w-80 max-w-[calc(100vw-2rem)] flex-col gap-2">
      {toasts.map((item) => {
        const Icon = ICONS[item.kind];
        return (
          <div
            key={item.id}
            role="status"
            className="pointer-events-auto flex items-start gap-2 rounded-xl border border-border bg-surface px-3 py-2.5 text-xs shadow-lg"
          >
            <Icon className={cn("mt-0.5 size-4 shrink-0", STYLES[item.kind])} />
            <span className="min-w-0 flex-1 leading-relaxed break-words">{item.message}</span>
            <button
              type="button"
              aria-label="关闭提示"
              onClick={() => dismiss(item.id)}
              className="rounded-full p-0.5 text-muted transition-colors hover:bg-hover hover:text-text"
            >
              <X className="size-3.5" />
            </button>
          </div>
        );
      })}
    </div>
  );
}
