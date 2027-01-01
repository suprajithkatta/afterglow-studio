import "./styles/tokens.css";
import "./styles/studio.css";
import "./styles/windows.css";
import { api } from "./api";
import { runStage8Verification } from "./renderers/verify8";
import { runShaderBench } from "./shaders/bench";
import { StudioApp } from "./ui/studio";
import { CinemaWindow, FloatingWindow, OverlayWindow, SettingsWindow } from "./ui/windows";
import { privateErrorText } from "./ui/privacy";

async function boot(): Promise<void> {
  const root = document.getElementById("app");
  if (!root) {
    throw new Error("Missing #app root element");
  }

  const params = new URLSearchParams(window.location.search);
  const requestedView = params.get("view") ?? "studio";
  const view = ["studio", "overlay", "floating", "cinema", "settings", "stage8-verify", "shader-bench"].includes(requestedView)
    ? requestedView : "studio";
  // Native fullscreen diagnostics can distinguish page startup from a mounted
  // Studio without introducing a different QA-only rendering path.
  const bootState = document.documentElement.dataset;
  bootState.afterglowBoot = "starting";
  bootState.afterglowBootView = view;
  // The isolated native fullscreen test installs a document-start reporter.
  // Report mount directly from the actual app even if external eval is delayed.
  const reportBoot = (phase: string, error?: unknown): void => {
    const reporter = (globalThis as typeof globalThis & {
      __agNativeFullscreenQaTrace?: (stage: string, details: Record<string, unknown>) => void;
    }).__agNativeFullscreenQaTrace;
    if (typeof reporter !== "function") return;
    const hasCinemaRoot = !!root.querySelector(".cinema-root");
    const stage = phase === "mounted" && view === "cinema" && hasCinemaRoot
      ? "cinema-mounted"
      : `frontend-boot-${phase}`;
    try {
      reporter(stage, {
        view, phase, hasCinemaRoot,
        url: `index.html?view=${view}`,
        ...(error === undefined ? {} : { error: privateErrorText(error, 500) }),
      });
    } catch { /* QA must never block ordinary boot */ }
  };
  reportBoot("starting");
  if (view === "stage8-verify") {
    const outDir = params.get("out") ?? ".";
    await runStage8Verification(root, outDir);
    return;
  }
  if (view === "shader-bench") {
    const outDir = params.get("out") ?? ".";
    await runShaderBench(root, outDir);
    return;
  }
  if (view === "overlay" || view === "floating") {
    document.documentElement.classList.add("is-transparent");
    document.body.classList.add("is-transparent");
  } else {
    root.innerHTML = `<div style="display:grid;place-items:center;height:100%;font-size:12px;color:var(--ag-muted)">Starting Afterglow Studio…</div>`;
  }

  try {
    bootState.afterglowBoot = "requesting-bootstrap";
    reportBoot("requesting-bootstrap");
    const bootstrap = await api.getBootstrapState();
    bootState.afterglowBoot = "constructing-view";
    reportBoot("constructing-view");
    switch (view) {
      case "overlay":
        new OverlayWindow(root, bootstrap, params.get("monitor"));
        break;
      case "floating":
        new FloatingWindow(root, bootstrap);
        break;
      case "cinema":
        new CinemaWindow(root, bootstrap);
        break;
      case "settings":
        new SettingsWindow(root, bootstrap);
        break;
      default:
        new StudioApp(root, bootstrap);
        break;
    }
    bootState.afterglowBoot = "mounted";
    reportBoot("mounted");
  } catch (err) {
    bootState.afterglowBoot = "failed";
    reportBoot("failed", err);
    const notice = document.createElement("div");
    notice.style.cssText = "padding:24px;font-family:var(--ag-font-mono);font-size:12px;color:#ff8a8a;white-space:pre-wrap";
    notice.setAttribute("role", "alert");
    notice.textContent = `Failed to initialize Afterglow (${view}). Restart the app and try again.\n${privateErrorText(err)}`;
    root.replaceChildren(notice);
  }
}

void boot();
