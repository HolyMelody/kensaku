import { useEffect, useId, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import { X } from "lucide-react";
import { TypeTile } from "./TypeTile";
import { displayParent } from "../lib/format";
import { isThumbImage } from "../lib/thumbnails";
import { useModalFocus } from "../lib/modalFocus";
import type { SearchResult } from "../types";

/* Quick look (Space). Shows the file's preview at a readable size: the
   first page of a PDF, a video frame, or the image itself. Plain text and
   code show their first lines. Anything else shows its type icon. Escape or
   a click outside closes it. */

const TEXT_EXTS = new Set([
  "txt", "md", "markdown", "log", "csv", "json", "toml", "yaml", "yml", "xml", "html", "css",
  "js", "jsx", "ts", "tsx", "rs", "py", "go", "sh", "sql", "conf", "ini", "env",
]);

function ext(name: string): string {
  return name.includes(".") ? (name.split(".").pop() ?? "").toLowerCase() : "";
}

export function PreviewDialog({
  result,
  onOpen,
  onClose,
}: {
  result: SearchResult;
  onOpen: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation("details");
  const dialogRef = useRef<HTMLDivElement | null>(null);
  useModalFocus(dialogRef);
  // One id per instance keeps the dialog's description stable across renders
  // without depending on the file name (which is not a valid id). React's own
  // id contains punctuation, which is legal in HTML but awkward in selectors,
  // so only the alphanumerics are kept.
  const describedBy = `preview-${useId().replace(/[^A-Za-z0-9_-]/g, "")}`;
  const [src, setSrc] = useState<string | null>(null);
  const [text, setText] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const previewable = !result.is_dir && (isThumbImage(result.filename));
  const textual = !result.is_dir && TEXT_EXTS.has(ext(result.filename));

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setSrc(null);
    setText(null);
    const work = async () => {
      if (previewable) {
        try {
          const data = await invoke<string | null>("get_thumbnail_data", { path: result.path });
          if (!cancelled) setSrc(data);
        } catch {
          /* falls back to the icon */
        }
      } else if (textual) {
        try {
          const body = await invoke<string>("read_file_content", { path: result.path });
          if (!cancelled) setText(body.split("\n").slice(0, 60).join("\n"));
        } catch {
          /* no text available */
        }
      }
      if (!cancelled) setLoading(false);
    };
    void work();
    return () => {
      cancelled = true;
    };
  }, [result.path, previewable, textual]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      /* Focus now starts inside the dialog, so Space/Enter land on its buttons
         first. Only treat them as the dialog shortcuts while focus is not on a
         control, otherwise Enter on "Close" would also open the file. */
      const onControl = Boolean(
        (e.target as HTMLElement | null)?.closest?.(
          'button, a[href], input, select, textarea, [role="button"]',
        ),
      );
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
        return;
      }
      if (e.key === " " && !onControl) {
        e.preventDefault();
        onClose();
      }
      if (e.key === "Enter" && !onControl) {
        e.preventDefault();
        onOpen();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onClose, onOpen]);

  return (
    <div
      className="fade-in fixed inset-0 z-[80] flex items-center justify-center bg-scrim p-10 backdrop-blur-[6px]"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label={t("preview.title")}
        aria-describedby={`${describedBy}-file ${describedBy}-path`}
        tabIndex={-1}
        className="elevated overlay-in flex max-h-full w-full max-w-3xl flex-col overflow-hidden rounded-sheet"
      >
        <div className="flex items-center justify-between gap-4 px-6 pb-4 pt-5">
          <div className="min-w-0">
            <p id={`${describedBy}-file`} className="t-lead truncate font-medium text-fg">{result.filename}</p>
            <p id={`${describedBy}-path`} className="truncate text-[12px] text-subtle">{displayParent(result.path)}</p>
          </div>
          <div className="flex shrink-0 items-center gap-2">
            <button type="button" onClick={onOpen} className="btn btn-primary h-8 px-4">
              {t("preview.open")}
            </button>
            <button
              type="button"
              onClick={onClose}
              aria-label={t("preview.close")}
              className="btn btn-ghost btn-icon h-8 w-8"
            >
              <X className="h-4 w-4" strokeWidth={1.75} />
            </button>
          </div>
        </div>
        <div className="mx-3 flex min-h-[340px] flex-1 items-center justify-center overflow-auto rounded-panel bg-accent-soft p-6 shadow-[inset_0_0_0_1px_var(--border)]">
          {src ? (
            <img src={src} alt="" className="fade-in max-h-[66vh] max-w-full rounded-control object-contain shadow-[var(--shadow-float)]" />
          ) : text ? (
            <pre className="w-full self-stretch overflow-auto whitespace-pre-wrap font-mono text-[12px] leading-[18px] text-fg">
              {text}
            </pre>
          ) : (
            <div className="flex flex-col items-center gap-3 text-muted">
              <span className="relative block h-40 w-52"><TypeTile filename={result.filename} isDir={result.is_dir} /></span>
              <p className="t-meta text-subtle">{loading ? t("preview.loading") : t("preview.unavailable")}</p>
            </div>
          )}
        </div>
        <div className="flex items-center gap-4 px-6 py-3.5 text-[11px] text-subtle">
          <span className="flex items-center gap-1.5"><span className="kbd">Space</span> {t("preview.close")}</span>
          <span className="flex items-center gap-1.5"><span className="kbd">↵</span> {t("preview.open")}</span>
        </div>
      </div>
    </div>
  );
}
