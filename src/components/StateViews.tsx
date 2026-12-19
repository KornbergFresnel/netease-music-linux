import { AlertCircle, RefreshCw } from "lucide-react";

export function ErrorBox({
  title = "加载失败",
  message,
  onRetry,
}: {
  title?: string;
  message: string;
  onRetry?: () => void;
}) {
  return (
    <div className="flex flex-col items-center gap-2 rounded-2xl border border-dashed border-border bg-surface px-6 py-8 text-center">
      <AlertCircle className="size-5 text-accent" />
      <div className="text-sm font-medium">{title}</div>
      <div className="max-w-lg text-xs break-all text-muted">{message}</div>
      {onRetry ? (
        <button
          type="button"
          onClick={onRetry}
          className="mt-1 flex items-center gap-1.5 rounded-lg border border-border px-3 py-1.5 text-xs transition-colors hover:bg-hover"
        >
          <RefreshCw className="size-3.5" />
          重试
        </button>
      ) : null}
    </div>
  );
}

export function LoadingRows({ count = 6 }: { count?: number }) {
  return (
    <div className="flex flex-col">
      {Array.from({ length: count }, (_, row) => (
        <div key={row} className="flex items-center gap-4 border-b border-border/60 py-3 last:border-b-0">
          <span className="h-3 w-4 shrink-0 animate-pulse rounded-full bg-surface-2" />
          <span
            className="h-3 animate-pulse rounded-full bg-surface-2"
            style={{ width: `${30 + ((row * 17) % 35)}%` }}
          />
          <span className="ml-auto h-3 w-24 shrink-0 animate-pulse rounded-full bg-surface-2" />
          <span className="h-3 w-10 shrink-0 animate-pulse rounded-full bg-surface-2" />
        </div>
      ))}
    </div>
  );
}
