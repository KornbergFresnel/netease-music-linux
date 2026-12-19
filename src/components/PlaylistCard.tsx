import { Play } from "lucide-react";

export function PlaylistCard({
  coverUrl,
  name,
  subtitle,
  badge,
  onClick,
}: {
  coverUrl: string;
  name: string;
  subtitle?: string;
  badge?: string;
  onClick?: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={name}
      className="group flex w-full flex-col text-left focus:outline-none"
    >
      <div className="relative aspect-square w-full overflow-hidden rounded-xl bg-surface-2 shadow-sm">
        {coverUrl ? (
          <img
            src={coverUrl}
            alt={name}
            loading="lazy"
            className="size-full object-cover transition-transform duration-300 group-hover:scale-105"
          />
        ) : null}
        <div className="absolute inset-0 flex items-center justify-center bg-black/0 opacity-0 transition-all group-hover:bg-black/25 group-hover:opacity-100">
          <span className="flex size-10 items-center justify-center rounded-full bg-accent text-white shadow-md">
            <Play className="ml-0.5 size-5" fill="currentColor" />
          </span>
        </div>
        {badge ? (
          <span className="absolute top-2 left-2 rounded-md bg-black/55 px-1.5 py-0.5 text-[10px] font-medium text-white backdrop-blur-sm">
            {badge}
          </span>
        ) : null}
      </div>
      <div className="mt-2 line-clamp-2 text-sm leading-snug font-medium">{name}</div>
      {subtitle ? <div className="mt-0.5 truncate text-xs text-muted">{subtitle}</div> : null}
    </button>
  );
}
