// What is shown when a screen cannot be drawn. React then removes the whole
// page, which left an empty window until the app was restarted.
import { Component, type ReactNode } from "react";
import "./ErrorBoundary.css";

interface Props {
  children: ReactNode;
  /** The overlay shows nothing over the game, and tries again by itself. */
  overlay: boolean;
  log: (message: string) => void;
}

/** How long the overlay stays away after an error. */
const RETRY_MS = 5000;

export class ErrorBoundary extends Component<Props, { failed: boolean }> {
  state = { failed: false };
  private retry?: number;

  static getDerivedStateFromError() {
    return { failed: true };
  }

  componentDidCatch(error: unknown, info: { componentStack?: string | null }) {
    this.props.log(`could not be drawn: ${describeError(error)} in${info.componentStack ?? " an unknown place"}`);
    if (!this.props.overlay) return;
    window.clearTimeout(this.retry);
    this.retry = window.setTimeout(() => this.setState({ failed: false }), RETRY_MS);
  }

  componentWillUnmount() {
    window.clearTimeout(this.retry);
  }

  render() {
    if (!this.state.failed) return this.props.children;
    return this.props.overlay ? null : <CrashPage />;
  }
}

export function CrashPage() {
  return (
    <main className="crash" role="alert">
      <div className="crash-drag" data-tauri-drag-region />
      <h1>FogChamp ran into a problem</h1>
      <p>This screen could not be shown. Your settings, history and recordings are safe, and a game being recorded goes on.</p>
      <button onClick={() => window.location.reload()}>Reload</button>
    </main>
  );
}

export function describeError(e: unknown): string {
  return e instanceof Error ? `${e.name}: ${e.message} ${(e.stack ?? "").slice(0, 600)}` : String(e);
}
