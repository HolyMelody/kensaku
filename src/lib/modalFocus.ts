import { useEffect, type RefObject } from "react";

/* Focus containment for modal dialogs.
 *
 * A dialog that only sets `role="dialog" aria-modal="true"` tells a screen
 * reader "this is a modal", but the browser keeps the keyboard wherever it
 * was: Tab walks back into the list behind the scrim, and closing the dialog
 * leaves focus on a node that no longer exists. This hook closes that gap:
 *
 *   - on mount, move focus to the first control inside the dialog (or the
 *     dialog itself when it has none),
 *   - keep Tab / Shift+Tab cycling inside it,
 *   - pull focus back if a click or script moves it outside,
 *   - on unmount, hand focus back to whatever had it before.
 */

const FOCUSABLE = [
  "a[href]",
  "button:not([disabled])",
  "input:not([disabled])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  '[tabindex]:not([tabindex="-1"])',
].join(",");

function focusableWithin(node: HTMLElement): HTMLElement[] {
  return Array.from(node.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
    (el) => !el.hasAttribute("aria-hidden"),
  );
}

export function useModalFocus(container: RefObject<HTMLElement | null>) {
  useEffect(() => {
    const node = container.current;
    if (!node) return;
    const previous = document.activeElement as HTMLElement | null;

    const first = focusableWithin(node)[0];
    (first ?? node).focus({ preventScroll: true });

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Tab") return;
      const items = focusableWithin(node);
      if (items.length === 0) {
        event.preventDefault();
        node.focus({ preventScroll: true });
        return;
      }
      const head = items[0];
      const tail = items[items.length - 1];
      const active = document.activeElement;
      if (event.shiftKey && (active === head || active === node || active === null)) {
        event.preventDefault();
        tail.focus();
      } else if (!event.shiftKey && (active === tail || active === node)) {
        event.preventDefault();
        head.focus();
      }
    };

    const onFocusIn = (event: FocusEvent) => {
      const target = event.target as Node | null;
      if (target && !node.contains(target)) {
        (focusableWithin(node)[0] ?? node).focus({ preventScroll: true });
      }
    };

    document.addEventListener("keydown", onKeyDown);
    document.addEventListener("focusin", onFocusIn);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("focusin", onFocusIn);
      // The trigger may be gone (row unmounted, window rebuilt); focusing a
      // detached node is a no-op, so this needs no extra guard.
      previous?.focus({ preventScroll: true });
    };
  }, [container]);
}