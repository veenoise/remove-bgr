"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import {
  applyBrushStroke,
  BrushMode,
  composePreviewRgba,
  StrokePoint,
} from "@/lib/smartMask";
import styles from "./MaskEditor.module.css";

interface MaskEditorProps {
  originalUrl: string;
  resultUrl: string;
  onApply: (refinedBlob: Blob) => void;
  onCancel: () => void;
}

type BrushSizeKey = "small" | "medium" | "large";
type StageBg = "checker" | "white" | "gray";

const MAX_UNDO = 20;

function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error("Failed to load image"));
    img.src = src;
  });
}

function interpolatePoints(a: StrokePoint, b: StrokePoint, step: number): StrokePoint[] {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const dist = Math.hypot(dx, dy);
  if (dist <= step) return [b];
  const count = Math.ceil(dist / step);
  const pts: StrokePoint[] = [];
  for (let i = 1; i <= count; i++) {
    const t = i / count;
    pts.push({ x: a.x + dx * t, y: a.y + dy * t });
  }
  return pts;
}

export default function MaskEditor({
  originalUrl,
  resultUrl,
  onApply,
  onCancel,
}: MaskEditorProps) {
  const [mode, setMode] = useState<BrushMode>("keep");
  const [smartEdge, setSmartEdge] = useState(true);
  const [brushSize, setBrushSize] = useState<BrushSizeKey>("medium");
  const [stageBg, setStageBg] = useState<StageBg>("checker");
  const [ready, setReady] = useState(false);
  const [undoCount, setUndoCount] = useState(0);
  const [applying, setApplying] = useState(false);
  const [cursorPos, setCursorPos] = useState<{
    x: number;
    y: number;
    diameter: number;
  } | null>(null);

  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const dimsRef = useRef<{ width: number; height: number }>({ width: 0, height: 0 });
  const origDataRef = useRef<Uint8ClampedArray | null>(null);
  const initialAlphaRef = useRef<Uint8ClampedArray | null>(null);
  const alphaRef = useRef<Uint8ClampedArray | null>(null);
  const undoStackRef = useRef<Uint8ClampedArray[]>([]);
  const drawingRef = useRef(false);
  const lastPointRef = useRef<StrokePoint | null>(null);
  const refColorRef = useRef<[number, number, number] | undefined>(undefined);

  const drawPreview = useCallback(() => {
    const canvas = canvasRef.current;
    const orig = origDataRef.current;
    const alpha = alphaRef.current;
    if (!canvas || !orig || !alpha) return;

    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const { width, height } = dimsRef.current;
    const imageData = ctx.createImageData(width, height);
    // Keep erased areas faintly visible (alpha 42) so users can see what to paint back.
    composePreviewRgba(orig, alpha, imageData.data, 42);
    ctx.putImageData(imageData, 0, 0);
  }, []);

  useEffect(() => {
    let active = true;
    Promise.all([loadImage(originalUrl), loadImage(resultUrl)])
      .then(([origImg, resImg]) => {
        if (!active) return;
        const width = resImg.naturalWidth || origImg.naturalWidth;
        const height = resImg.naturalHeight || origImg.naturalHeight;
        dimsRef.current = { width, height };

        const offOrig = document.createElement("canvas");
        offOrig.width = width;
        offOrig.height = height;
        const origCtx = offOrig.getContext("2d");
        if (!origCtx) return;
        origCtx.drawImage(origImg, 0, 0, width, height);
        const origPixels = origCtx.getImageData(0, 0, width, height).data;

        const offRes = document.createElement("canvas");
        offRes.width = width;
        offRes.height = height;
        const resCtx = offRes.getContext("2d");
        if (!resCtx) return;
        resCtx.drawImage(resImg, 0, 0, width, height);
        const resPixels = resCtx.getImageData(0, 0, width, height).data;

        const alpha = new Uint8ClampedArray(width * height);
        for (let i = 0; i < alpha.length; i++) {
          alpha[i] = resPixels[i * 4 + 3];
        }

        origDataRef.current = origPixels;
        initialAlphaRef.current = alpha.slice();
        alphaRef.current = alpha;
        undoStackRef.current = [];
        setUndoCount(0);

        const canvas = canvasRef.current;
        if (canvas) {
          canvas.width = width;
          canvas.height = height;
        }
        setReady(true);
        drawPreview();
      })
      .catch(() => {
        // Keep editor unready if image decode fails.
      });

    return () => {
      active = false;
    };
  }, [drawPreview, originalUrl, resultUrl]);

  const getBrushRadiusPx = () => {
    const { width, height } = dimsRef.current;
    const minSide = Math.max(120, Math.min(width, height));
    const scale =
      brushSize === "small" ? 0.022 : brushSize === "large" ? 0.07 : 0.042;
    return Math.max(6, Math.round(minSide * scale));
  };

  const toCanvasPoint = (clientX: number, clientY: number): StrokePoint | null => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return null;
    return {
      x: ((clientX - rect.left) / rect.width) * canvas.width,
      y: ((clientY - rect.top) / rect.height) * canvas.height,
    };
  };

  const updateCursor = (event: React.PointerEvent<HTMLCanvasElement>) => {
    if (event.pointerType === "touch") {
      setCursorPos(null);
      return;
    }
    const canvas = canvasRef.current;
    if (!canvas || canvas.width === 0) return;
    const rect = canvas.getBoundingClientRect();
    if (rect.width === 0) return;
    const scale = rect.width / canvas.width;
    const diameter = Math.max(8, getBrushRadiusPx() * 2 * scale);
    setCursorPos({
      x: event.clientX - rect.left,
      y: event.clientY - rect.top,
      diameter,
    });
  };

  const handlePointerDown = (event: React.PointerEvent<HTMLCanvasElement>) => {
    updateCursor(event);
    if (!ready || !origDataRef.current || !alphaRef.current) return;
    const pt = toCanvasPoint(event.clientX, event.clientY);
    if (!pt) return;

    event.currentTarget.setPointerCapture(event.pointerId);
    undoStackRef.current.push(alphaRef.current.slice());
    if (undoStackRef.current.length > MAX_UNDO) {
      undoStackRef.current.shift();
    }
    setUndoCount(undoStackRef.current.length);

    drawingRef.current = true;
    lastPointRef.current = pt;

    const { width, height } = dimsRef.current;
    refColorRef.current = applyBrushStroke(
      origDataRef.current,
      alphaRef.current,
      width,
      height,
      [pt],
      getBrushRadiusPx(),
      mode,
      smartEdge,
      undefined,
    );
    drawPreview();
  };

  const handlePointerMove = (event: React.PointerEvent<HTMLCanvasElement>) => {
    updateCursor(event);
    if (!drawingRef.current || !origDataRef.current || !alphaRef.current) return;
    const pt = toCanvasPoint(event.clientX, event.clientY);
    if (!pt) return;

    const radius = getBrushRadiusPx();
    const prev = lastPointRef.current ?? pt;
    const points = interpolatePoints(prev, pt, Math.max(2, radius * 0.35));
    lastPointRef.current = pt;

    const { width, height } = dimsRef.current;
    applyBrushStroke(
      origDataRef.current,
      alphaRef.current,
      width,
      height,
      points,
      radius,
      mode,
      smartEdge,
      refColorRef.current,
    );
    drawPreview();
  };

  const stopDrawing = () => {
    drawingRef.current = false;
    lastPointRef.current = null;
    refColorRef.current = undefined;
  };

  const handleUndo = () => {
    const prev = undoStackRef.current.pop();
    if (!prev) return;
    alphaRef.current = prev;
    setUndoCount(undoStackRef.current.length);
    drawPreview();
  };

  const handleReset = () => {
    if (!initialAlphaRef.current || !alphaRef.current) return;
    undoStackRef.current.push(alphaRef.current.slice());
    if (undoStackRef.current.length > MAX_UNDO) {
      undoStackRef.current.shift();
    }
    setUndoCount(undoStackRef.current.length);
    alphaRef.current = initialAlphaRef.current.slice();
    drawPreview();
  };

  const handleApply = () => {
    const orig = origDataRef.current;
    const alpha = alphaRef.current;
    if (!orig || !alpha || applying) return;
    setApplying(true);

    const { width, height } = dimsRef.current;
    const outCanvas = document.createElement("canvas");
    outCanvas.width = width;
    outCanvas.height = height;
    const ctx = outCanvas.getContext("2d");
    if (!ctx) {
      setApplying(false);
      return;
    }

    const exportData = ctx.createImageData(width, height);
    composePreviewRgba(orig, alpha, exportData.data, 0);
    ctx.putImageData(exportData, 0, 0);

    outCanvas.toBlob((blob) => {
      setApplying(false);
      if (blob) {
        onApply(blob);
      }
    }, "image/png");
  };

  const stageClass =
    stageBg === "white"
      ? styles.stageWhite
      : stageBg === "gray"
        ? styles.stageGray
        : styles.stageChecker;

  return (
    <div className={styles.editorCard}>
      <div className={styles.headerRow}>
        <h3 className={styles.heading}>Touch up cutout</h3>
      </div>
      <p className={styles.instruction}>
        Paint over parts to keep or erase. Smart edge follows object outlines.
      </p>

      <div className={styles.toolbar}>
        <div className={styles.toolGroup} role="group" aria-label="Brush tool">
          <button
            type="button"
            className={`${styles.toolButton} ${mode === "keep" ? styles.toolButtonActive : ""}`}
            onClick={() => setMode("keep")}
          >
            <span className={styles.dotKeep} aria-hidden="true" />
            Keep
          </button>
          <button
            type="button"
            className={`${styles.toolButton} ${mode === "erase" ? styles.toolButtonActive : ""}`}
            onClick={() => setMode("erase")}
          >
            <span className={styles.dotErase} aria-hidden="true" />
            Erase
          </button>
        </div>

        <div className={styles.toolGroup} role="group" aria-label="Edge mode">
          <button
            type="button"
            className={`${styles.toolButton} ${smartEdge ? styles.toolButtonActive : ""}`}
            onClick={() => setSmartEdge((prev) => !prev)}
          >
            {smartEdge ? "Smart edge: On" : "Smart edge: Off"}
          </button>
        </div>

        <div className={styles.toolGroup} role="group" aria-label="Brush size">
          <span className={styles.groupLabel}>Size:</span>
          {(["small", "medium", "large"] as const).map((sz) => (
            <button
              key={sz}
              type="button"
              className={`${styles.toolButton} ${brushSize === sz ? styles.toolButtonActive : ""}`}
              onClick={() => setBrushSize(sz)}
            >
              {sz === "small" ? "Small" : sz === "large" ? "Large" : "Medium"}
            </button>
          ))}
        </div>

        <div className={styles.toolGroup}>
          <button
            type="button"
            className={styles.toolButton}
            disabled={undoCount === 0}
            onClick={handleUndo}
          >
            Undo
          </button>
          <button type="button" className={styles.toolButton} onClick={handleReset}>
            Reset
          </button>
        </div>
      </div>

      <div className={`${styles.canvasStage} ${stageClass}`}>
        <div className={styles.canvasWrap}>
          <canvas
            ref={canvasRef}
            className={styles.canvas}
            onPointerDown={handlePointerDown}
            onPointerMove={handlePointerMove}
            onPointerUp={stopDrawing}
            onPointerCancel={stopDrawing}
            onPointerLeave={() => {
              setCursorPos(null);
              stopDrawing();
            }}
          />
          {cursorPos && (
            <span
              aria-hidden="true"
              className={`${styles.brushCursor} ${
                mode === "keep" ? styles.brushCursorKeep : styles.brushCursorErase
              }`}
              style={{
                left: cursorPos.x,
                top: cursorPos.y,
                width: cursorPos.diameter,
                height: cursorPos.diameter,
              }}
            />
          )}
        </div>
      </div>

      <div className={styles.bottomRow}>
        <div className={styles.toolGroup} role="group" aria-label="Preview background">
          <span className={styles.groupLabel}>Preview on:</span>
          <button
            type="button"
            className={`${styles.toolButton} ${stageBg === "checker" ? styles.toolButtonActive : ""}`}
            onClick={() => setStageBg("checker")}
          >
            Transparent
          </button>
          <button
            type="button"
            className={`${styles.toolButton} ${stageBg === "white" ? styles.toolButtonActive : ""}`}
            onClick={() => setStageBg("white")}
          >
            White
          </button>
          <button
            type="button"
            className={`${styles.toolButton} ${stageBg === "gray" ? styles.toolButtonActive : ""}`}
            onClick={() => setStageBg("gray")}
          >
            Gray
          </button>
        </div>

        <div className={styles.actionsRow}>
          <button
            type="button"
            className={styles.primaryButton}
            disabled={!ready || applying}
            onClick={handleApply}
          >
            {applying ? "Saving changes..." : "Apply changes"}
          </button>
          <button type="button" className={styles.secondaryButton} onClick={onCancel}>
            Cancel
          </button>
        </div>
      </div>
    </div>
  );
}
