import { Fragment, memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { ArrowDown, Check, Copy, Maximize2, Minimize2, ScrollText } from "lucide-react";
import { copyableStartupLog, startupOffset, type StartupLine } from "@/android/startupLog";
import { copyBrowserText } from "@/shared/BrowserClipboard";
import { useAppTranslation } from "@/shared/useAppTranslation";

function lineColor(text: string) {
  if (/^\[(ERROR|CRIT|CRITICAL|FATAL)\]|^\w*(Error|Exception):/.test(text))
    return "text-red-600 dark:text-red-400";
  if (/^\[WARN/.test(text)) return "text-amber-700 dark:text-amber-400";

  return "text-foreground/85";
}

interface Props {
  lines: StartupLine[];
  fullscreen: boolean;
  onToggle: () => void;
}

/** Use native touch scrolling and text selection, including on wrapped traceback lines. */
export default function AndroidStartupTerminal({ lines, fullscreen, onToggle }: Props) {
  const { t } = useAppTranslation();
  const scroll = useRef<HTMLDivElement>(null);
  const [follow, setFollow] = useState(true);
  const [copyResult, setCopyResult] = useState<boolean | null>(null);
  useLayoutEffect(() => {
    const host = scroll.current;
    if (host && follow) host.scrollTop = host.scrollHeight;
  }, [lines, follow, fullscreen]);
  useEffect(() => {
    if (copyResult === null) return;
    const timer = setTimeout(() => setCopyResult(null), 1600);
    return () => clearTimeout(timer);
  }, [copyResult]);

  return (
    <section className="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-2xl border border-border bg-card">
      <div className="flex min-h-12 shrink-0 items-center gap-2 border-b border-border px-3.5 text-sm">
        <ScrollText size={16} className="text-muted-foreground" />
        <h2 className="min-w-0 truncate font-medium">{t("androidSetup.logs")}</h2>
        <button
          type="button"
          disabled={!lines.length}
          onClick={async () => setCopyResult(await copyBrowserText(copyableStartupLog(lines)))}
          className="ml-auto flex min-h-11 min-w-11 shrink-0 items-center justify-center gap-1.5 px-1 text-xs font-medium whitespace-nowrap text-muted-foreground disabled:opacity-40"
        >
          {copyResult ? <Check size={15} /> : <Copy size={15} />}
          <span aria-live="polite" className={copyResult === null ? "max-[359px]:sr-only" : ""}>
            {copyResult === null
              ? t("androidSetup.copyLogs")
              : copyResult
                ? t("androidSetup.copied")
                : t("androidSetup.stateFailed")}
          </span>
        </button>
        <button
          type="button"
          className="-mr-3 grid size-11 shrink-0 place-items-center text-muted-foreground"
          aria-label={fullscreen ? t("app.restore") : t("app.maximize")}
          onClick={onToggle}
        >
          {fullscreen ? <Minimize2 size={16} /> : <Maximize2 size={16} />}
        </button>
      </div>
      <div
        data-android-startup-terminal
        ref={scroll}
        role="log"
        aria-live="off"
        onScroll={({ currentTarget: el }) =>
          setFollow(el.scrollHeight - el.clientHeight - el.scrollTop < 24)
        }
        className="min-h-0 flex-1 touch-pan-y overflow-y-auto overscroll-contain px-3 py-3 select-text"
      >
        {lines.length ? (
          <Rows lines={lines} />
        ) : (
          <p className="text-xs text-muted-foreground">{t("androidSetup.noLogs")}</p>
        )}
      </div>
      {!follow && (
        <button
          type="button"
          aria-label={t("log.scroll.detail")}
          onClick={() => setFollow(true)}
          className="absolute right-3 bottom-3 grid size-11 place-items-center rounded-full border border-border bg-background shadow-md"
        >
          <ArrowDown size={18} />
        </button>
      )}
    </section>
  );
}

const Rows = memo(function Rows({ lines }: { lines: StartupLine[] }) {
  return (
    <div className="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-2.5 gap-y-1.5 font-mono text-[11px] leading-[1.55] tabular-nums sm:text-xs">
      {lines.map(({ ms, text }, i) => (
        <Fragment key={i}>
          <span className="text-right text-muted-foreground">{startupOffset(ms)}</span>
          <span
            className={"min-w-0 whitespace-pre-wrap [overflow-wrap:anywhere] " + lineColor(text)}
          >
            {text}
          </span>
        </Fragment>
      ))}
    </div>
  );
});
