import type { AppErrorLogInput } from "../../shared/types";
import { dialog } from "electron";
import type { LiteSnapDiagnosticOperation } from "../../shared/litesnap";
import type { LiteSnapLongCaptureSessionState } from "./long-capture-coordinator";
import { LiteSnapDiagnosticStore } from "./diagnostic-store";

export class LiteSnapCaptureDiagnosticService {
  public constructor(
    private readonly store: LiteSnapDiagnosticStore | null,
    private readonly reportError?: (input: AppErrorLogInput) => void
  ) {}

  public async record(
    operation: LiteSnapDiagnosticOperation,
    status: "success" | "cancelled" | "failed",
    startedAt: number,
    message: string,
    metrics?: Record<string, number | string | boolean>
  ): Promise<void> {
    try {
      await this.store?.record({ operation, status, startedAt, message, metrics });
    } catch (error) {
      console.warn("[litesnap] diagnostic record failed", error);
    }
  }

  public reportLongCaptureFailure(
    session: LiteSnapLongCaptureSessionState,
    reason: string
  ): void {
    if (session.failureReported) return;
    session.failureReported = true;
    this.reportError?.({
      scope: "main",
      level: "error",
      message: "LiteSnap long capture failed",
      context: "litesnap-long-capture",
      detail: `reason=${reason}; frames=${session.frames.length}; height=${session.stitchedHeight}`
    });
  }

  public async incompleteLongCapture(
    session: LiteSnapLongCaptureSessionState,
    metrics: Record<string, number | string | boolean>
  ): Promise<void> {
    const message = "滚动后的画面没有可靠接上，本次未复制或保存图片。请缩小选区到滚动内容后重试，或使用普通截图。";
    // Input has already been released. Do not hold completion waiting for the
    // user to dismiss this independent message box.
    void dialog.showMessageBox({ type: "warning", title: "长截图未完成", message }).catch(error => {
      console.warn("[litesnap] incomplete capture message failed", error);
    });
    await this.record("long-capture", "failed", session.startedAt, message, metrics);
  }
}
