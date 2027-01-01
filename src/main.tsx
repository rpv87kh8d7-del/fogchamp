import React from "react";
import ReactDOM from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { CrashPage, ErrorBoundary, describeError } from "./ErrorBoundary";
import "./fonts.css";

// The page's errors go to the app's log. Not more than this many a run: one in
// a timer would fill it.
let left = 20;
const log = (message: string) => { if (left-- > 0) invoke("log_ui_error", { message }).catch(() => {}); };
window.addEventListener("error", e => log(describeError(e.error ?? e.message)));
window.addEventListener("unhandledrejection", e => log(`unhandled: ${describeError(e.reason)}`));

const root = ReactDOM.createRoot(document.getElementById("root") as HTMLElement);

async function init() {
  const { getCurrentWebviewWindow } = await import("@tauri-apps/api/webviewWindow");
  const label = getCurrentWebviewWindow().label;

  const { default: Component } = await import("./App");

  // Force overlay detection via a global flag before rendering
  (window as any).__FOGCHAMP_OVERLAY__ = label === "overlay";
  // The overlay window is transparent; without this the app's opaque page
  // background fills all of it and hides the game around the cards.
  if (label === "overlay") document.documentElement.classList.add("is-overlay");

  root.render(
    <React.StrictMode>
      <ErrorBoundary overlay={label === "overlay"} log={log}>
        <Component />
      </ErrorBoundary>
    </React.StrictMode>,
  );
}

init().catch(e => {
  log(`could not start: ${describeError(e)}`);
  if (!document.documentElement.classList.contains("is-overlay")) root.render(<CrashPage />);
});
