"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import MaskEditor from "./MaskEditor";
import styles from "./PhotoRemover.module.css";

interface ApiInfo {
  mode: "demo" | "production";
  max_concurrent_jobs: number;
  max_upload_bytes: number;
  max_dimension: number;
  max_pixels: number;
}

interface PhotoRemoverProps {
  initialDemoMode: boolean;
}

type StageBackground = "checker" | "white" | "gray";
type ItemStatus = "queued" | "processing" | "done" | "error";

interface PhotoItem {
  id: string;
  file: File;
  originalUrl: string;
  resultUrl: string | null;
  status: ItemStatus;
  error: string | null;
  webpBusy: boolean;
}

const ALLOWED_TYPES = new Set(["image/png", "image/jpeg", "image/webp"]);
const DEFAULT_MAX_BYTES = 10 * 1024 * 1024;
const MAX_BATCH_FILES = 20;

function formatMegabytes(bytes: number): string {
  const mb = bytes / (1024 * 1024);
  return Number.isInteger(mb) ? `${mb} MB` : `${mb.toFixed(1)} MB`;
}

function baseFileName(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(0, dot) : name;
}

function makeId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

async function readFriendlyError(response: Response, maxBytes: number): Promise<string> {
  const retryAfter = response.headers.get("retry-after");
  let code = "";
  let message = "";

  try {
    const data = (await response.json()) as {
      error?: { code?: string; message?: string };
    };
    code = data.error?.code ?? "";
    message = data.error?.message ?? "";
  } catch {
    // Ignore non-JSON error bodies.
  }

  if (response.status === 413 || code === "PAYLOAD_TOO_LARGE") {
    return `This photo is larger than ${formatMegabytes(maxBytes)}. Please choose a smaller photo.`;
  }
  if (response.status === 415 || code === "UNSUPPORTED_MEDIA_TYPE") {
    return "Please choose a JPG, PNG, or WebP photo.";
  }
  if (code === "IMAGE_DIMENSIONS_EXCEEDED") {
    return "This photo is too large in width or height. Please choose a smaller photo.";
  }
  if (code === "DEMO_SINGLE_IMAGE_ONLY") {
    return "Demo mode allows one photo at a time.";
  }
  if (response.status === 429) {
    return "You sent several requests in a row. Please wait a few seconds and try again.";
  }
  if (response.status === 503 || code === "QUEUE_FULL" || code === "QUEUE_TIMEOUT") {
    const wait = retryAfter ? `${retryAfter} seconds` : "a few seconds";
    return `The service is busy with another photo right now. Please wait ${wait} and try again.`;
  }
  if (response.status === 502) {
    return "The photo service is not reachable right now. Please try again shortly.";
  }
  if (message) {
    return message;
  }
  return "Something went wrong while processing that photo. Please try again.";
}

export default function PhotoRemover({ initialDemoMode }: PhotoRemoverProps) {
  const [info, setInfo] = useState<ApiInfo | null>(null);
  const [items, setItems] = useState<PhotoItem[]>([]);
  const [dragActive, setDragActive] = useState(false);
  const [bannerError, setBannerError] = useState<string | null>(null);
  const [showOriginal, setShowOriginal] = useState(false);
  const [stageBg, setStageBg] = useState<StageBackground>("checker");
  const [editingId, setEditingId] = useState<string | null>(null);

  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const urlsRef = useRef<Set<string>>(new Set());
  const queueRef = useRef<Array<{ id: string; file: File }>>([]);
  const activeCountRef = useRef(0);
  const abortMapRef = useRef<Map<string, AbortController>>(new Map());
  const pumpQueueRef = useRef<() => void>(() => {});

  const isDemo = initialDemoMode || info?.mode === "demo";
  const maxBytes = info?.max_upload_bytes ?? DEFAULT_MAX_BYTES;
  const maxConcurrent = isDemo ? 1 : Math.max(1, info?.max_concurrent_jobs ?? 2);

  const trackUrl = (url: string) => {
    urlsRef.current.add(url);
    return url;
  };

  const releaseUrl = (url: string | null) => {
    if (!url) return;
    URL.revokeObjectURL(url);
    urlsRef.current.delete(url);
  };

  useEffect(() => {
    let active = true;
    fetch("/api/info", { cache: "no-store" })
      .then((res) => (res.ok ? res.json() : null))
      .then((data: ApiInfo | null) => {
        if (active && data) {
          setInfo(data);
        }
      })
      .catch(() => {
        // Keep safe defaults if /api/info is temporarily unreachable.
      });
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    const trackedUrls = urlsRef.current;
    const controllers = abortMapRef.current;
    return () => {
      for (const controller of controllers.values()) {
        controller.abort();
      }
      controllers.clear();
      for (const url of trackedUrls) {
        URL.revokeObjectURL(url);
      }
      trackedUrls.clear();
    };
  }, []);

  const pumpQueue = useCallback(() => {
    while (activeCountRef.current < maxConcurrent && queueRef.current.length > 0) {
      const next = queueRef.current.shift();
      if (!next) break;

      activeCountRef.current += 1;
      const controller = new AbortController();
      abortMapRef.current.set(next.id, controller);

      setItems((prev) =>
        prev.map((item) =>
          item.id === next.id ? { ...item, status: "processing", error: null } : item,
        ),
      );

      const form = new FormData();
      form.append("image", next.file, next.file.name);

      fetch("/api/remove-bg?format=png", {
        method: "POST",
        body: form,
        signal: controller.signal,
      })
        .then(async (res) => {
          if (!res.ok) {
            const friendly = await readFriendlyError(res, maxBytes);
            setItems((prev) =>
              prev.map((item) =>
                item.id === next.id
                  ? { ...item, status: "error", error: friendly }
                  : item,
              ),
            );
            return;
          }

          const blob = await res.blob();
          const resultUrl = trackUrl(URL.createObjectURL(blob));
          setItems((prev) =>
            prev.map((item) => {
              if (item.id !== next.id) return item;
              releaseUrl(item.resultUrl);
              return { ...item, status: "done", resultUrl, error: null };
            }),
          );
        })
        .catch((err) => {
          if (err instanceof DOMException && err.name === "AbortError") {
            return;
          }
          setItems((prev) =>
            prev.map((item) =>
              item.id === next.id
                ? {
                    ...item,
                    status: "error",
                    error: "Could not reach the photo service. Please try again.",
                  }
                : item,
            ),
          );
        })
        .finally(() => {
          abortMapRef.current.delete(next.id);
          activeCountRef.current = Math.max(0, activeCountRef.current - 1);
          pumpQueueRef.current();
        });
    }
  }, [maxBytes, maxConcurrent]);

  useEffect(() => {
    pumpQueueRef.current = pumpQueue;
  }, [pumpQueue]);

  const resetAll = useCallback(() => {
    queueRef.current = [];
    for (const controller of abortMapRef.current.values()) {
      controller.abort();
    }
    abortMapRef.current.clear();
    activeCountRef.current = 0;

    for (const url of urlsRef.current) {
      URL.revokeObjectURL(url);
    }
    urlsRef.current.clear();

    setItems([]);
    setBannerError(null);
    setShowOriginal(false);
    setStageBg("checker");
    setEditingId(null);
    if (fileInputRef.current) {
      fileInputRef.current.value = "";
    }
  }, []);

  const cancelPending = useCallback(() => {
    queueRef.current = [];
    for (const controller of abortMapRef.current.values()) {
      controller.abort();
    }
    abortMapRef.current.clear();
    activeCountRef.current = 0;

    setItems((prev) => {
      const kept = prev.filter((item) => item.status === "done");
      for (const item of prev) {
        if (item.status !== "done") {
          releaseUrl(item.originalUrl);
          releaseUrl(item.resultUrl);
        }
      }
      return kept;
    });
  }, []);

  const addFiles = useCallback(
    (incoming: FileList | File[]) => {
      const files = Array.from(incoming);
      if (files.length === 0) return;

      setBannerError(null);

      if (isDemo) {
        if (files.length > 1) {
          setBannerError(
            "Demo mode allows one photo at a time. Please choose a single photo.",
          );
          return;
        }
        const file = files[0];
        if (file.type && !ALLOWED_TYPES.has(file.type.toLowerCase())) {
          setBannerError("Please choose a JPG, PNG, or WebP photo.");
          return;
        }
        if (file.size > maxBytes) {
          setBannerError(
            `This photo is larger than ${formatMegabytes(maxBytes)}. Please choose a smaller photo.`,
          );
          return;
        }

        // Demo mode replaces any previous photo cleanly.
        queueRef.current = [];
        for (const controller of abortMapRef.current.values()) {
          controller.abort();
        }
        abortMapRef.current.clear();
        activeCountRef.current = 0;
        for (const url of urlsRef.current) {
          URL.revokeObjectURL(url);
        }
        urlsRef.current.clear();

        const id = makeId();
        const originalUrl = trackUrl(URL.createObjectURL(file));
        setShowOriginal(false);
        setItems([
          {
            id,
            file,
            originalUrl,
            resultUrl: null,
            status: "queued",
            error: null,
            webpBusy: false,
          },
        ]);
        queueRef.current.push({ id, file });
        pumpQueue();
        return;
      }

      // Production mode: allow multiple photos up to MAX_BATCH_FILES.
      const remainingSlots = MAX_BATCH_FILES - items.length;
      if (remainingSlots <= 0) {
        setBannerError(
          `You can work on up to ${MAX_BATCH_FILES} photos at once. Save these or start over first.`,
        );
        return;
      }

      const accepted = files.slice(0, remainingSlots);
      if (files.length > remainingSlots) {
        setBannerError(
          `Added the first ${remainingSlots} photos. Up to ${MAX_BATCH_FILES} photos are allowed at once.`,
        );
      }

      const newItems: PhotoItem[] = [];
      for (const file of accepted) {
        const originalUrl = trackUrl(URL.createObjectURL(file));
        const id = makeId();

        if (file.type && !ALLOWED_TYPES.has(file.type.toLowerCase())) {
          newItems.push({
            id,
            file,
            originalUrl,
            resultUrl: null,
            status: "error",
            error: "Please choose a JPG, PNG, or WebP photo.",
            webpBusy: false,
          });
          continue;
        }
        if (file.size > maxBytes) {
          newItems.push({
            id,
            file,
            originalUrl,
            resultUrl: null,
            status: "error",
            error: `Larger than ${formatMegabytes(maxBytes)}.`,
            webpBusy: false,
          });
          continue;
        }

        newItems.push({
          id,
          file,
          originalUrl,
          resultUrl: null,
          status: "queued",
          error: null,
          webpBusy: false,
        });
        queueRef.current.push({ id, file });
      }

      setItems((prev) => [...prev, ...newItems]);
      pumpQueue();
    },
    [isDemo, items.length, maxBytes, pumpQueue],
  );

  useEffect(() => {
    const onPaste = (event: ClipboardEvent) => {
      const clipboardItems = event.clipboardData?.items;
      if (!clipboardItems) return;

      const pastedFiles: File[] = [];
      for (const item of clipboardItems) {
        if (item.kind === "file" && item.type.startsWith("image/")) {
          const file = item.getAsFile();
          if (file) pastedFiles.push(file);
        }
      }
      if (pastedFiles.length > 0) {
        event.preventDefault();
        addFiles(pastedFiles);
      }
    };

    window.addEventListener("paste", onPaste);
    return () => window.removeEventListener("paste", onPaste);
  }, [addFiles]);

  const retryItem = (item: PhotoItem) => {
    setItems((prev) =>
      prev.map((entry) =>
        entry.id === item.id ? { ...entry, status: "queued", error: null } : entry,
      ),
    );
    queueRef.current.push({ id: item.id, file: item.file });
    pumpQueue();
  };

  const handleSaveWebp = async (item: PhotoItem) => {
    if (item.webpBusy) return;
    setItems((prev) =>
      prev.map((entry) => (entry.id === item.id ? { ...entry, webpBusy: true } : entry)),
    );
    setBannerError(null);

    try {
      let blob: Blob | null = null;

      if (item.resultUrl) {
        blob = await new Promise<Blob | null>((resolve) => {
          const img = new Image();
          img.onload = () => {
            const canvas = document.createElement("canvas");
            canvas.width = img.naturalWidth;
            canvas.height = img.naturalHeight;
            const ctx = canvas.getContext("2d");
            if (!ctx) {
              resolve(null);
              return;
            }
            ctx.drawImage(img, 0, 0);
            canvas.toBlob((out) => resolve(out), "image/webp", 0.92);
          };
          img.onerror = () => resolve(null);
          img.src = item.resultUrl!;
        });
      }

      if (!blob) {
        const form = new FormData();
        form.append("image", item.file, item.file.name);
        const res = await fetch("/api/remove-bg?format=webp", {
          method: "POST",
          body: form,
        });
        if (!res.ok) {
          setBannerError(await readFriendlyError(res, maxBytes));
          return;
        }
        blob = await res.blob();
      }

      const url = URL.createObjectURL(blob);
      const anchor = document.createElement("a");
      anchor.href = url;
      anchor.download = `${baseFileName(item.file.name)}-no-bg.webp`;
      document.body.appendChild(anchor);
      anchor.click();
      anchor.remove();
      URL.revokeObjectURL(url);
    } catch {
      setBannerError("Could not download the WebP file. Please try again.");
    } finally {
      setItems((prev) =>
        prev.map((entry) => (entry.id === item.id ? { ...entry, webpBusy: false } : entry)),
      );
    }
  };

  const handleSaveAll = () => {
    const readyItems = items.filter((item) => item.status === "done" && item.resultUrl);
    readyItems.forEach((item, index) => {
      if (!item.resultUrl) return;
      window.setTimeout(() => {
        if (!item.resultUrl) return;
        const anchor = document.createElement("a");
        anchor.href = item.resultUrl;
        anchor.download = `${baseFileName(item.file.name)}-no-bg.png`;
        document.body.appendChild(anchor);
        anchor.click();
        anchor.remove();
      }, index * 120);
    });
  };

  const stageClass =
    stageBg === "white"
      ? styles.stageWhite
      : stageBg === "gray"
        ? styles.stageGray
        : styles.stageChecker;

  const singleItem = items.length === 1 ? items[0] : null;
  const isMulti = items.length > 1;
  const doneCount = items.filter((item) => item.status === "done").length;
  const activeCount = items.filter(
    (item) => item.status === "queued" || item.status === "processing",
  ).length;

  const editingItem = editingId
    ? items.find((item) => item.id === editingId && item.resultUrl) ?? null
    : null;

  const handleApplyTouchUp = (itemId: string, refinedBlob: Blob) => {
    const nextUrl = trackUrl(URL.createObjectURL(refinedBlob));
    setItems((prev) =>
      prev.map((item) => {
        if (item.id !== itemId) return item;
        releaseUrl(item.resultUrl);
        return { ...item, resultUrl: nextUrl };
      }),
    );
    setEditingId(null);
  };

  if (editingItem && editingItem.resultUrl) {
    return (
      <MaskEditor
        originalUrl={editingItem.originalUrl}
        resultUrl={editingItem.resultUrl}
        onApply={(blob) => handleApplyTouchUp(editingItem.id, blob)}
        onCancel={() => setEditingId(null)}
      />
    );
  }

  return (
    <section className={styles.card} aria-label="Background remover">
      <div className={styles.topBar}>
        <h2 className={styles.heading}>Remove background from a photo</h2>
        {isDemo && <span className={styles.demoPill}>Demo mode: one photo at a time</span>}
      </div>

      <p className={styles.lead}>
        {isDemo
          ? "Pick a photo from your device to erase its background and download a clean cutout."
          : "Pick one or more photos from your device to erase their backgrounds and download clean cutouts."}
      </p>

      <input
        ref={fileInputRef}
        type="file"
        multiple={!isDemo}
        accept="image/png,image/jpeg,image/webp"
        className={styles.hiddenInput}
        aria-label={isDemo ? "Choose a photo file" : "Choose photo files"}
        onChange={(event) => {
          if (event.target.files && event.target.files.length > 0) {
            addFiles(event.target.files);
            event.target.value = "";
          }
        }}
      />

      {items.length === 0 && (
        <div
          className={`${styles.dropZone} ${dragActive ? styles.dropZoneActive : ""}`}
          onDragOver={(event) => {
            event.preventDefault();
            setDragActive(true);
          }}
          onDragLeave={() => setDragActive(false)}
          onDrop={(event) => {
            event.preventDefault();
            setDragActive(false);
            if (event.dataTransfer.files.length > 0) {
              addFiles(event.dataTransfer.files);
            }
          }}
        >
          <button
            type="button"
            className={styles.primaryButton}
            onClick={() => fileInputRef.current?.click()}
          >
            {isDemo ? "Choose a photo" : "Choose photos"}
          </button>
          <p className={styles.dropHint}>
            {isDemo
              ? "Or drag a photo here, or paste from your clipboard."
              : "Or drag photos here, or paste from your clipboard."}
          </p>
          <p className={styles.limitHint}>
            {isDemo
              ? `Works with JPG, PNG, and WebP up to ${formatMegabytes(maxBytes)}.`
              : `Works with JPG, PNG, and WebP up to ${formatMegabytes(maxBytes)} each. You can pick several photos at once.`}
          </p>
        </div>
      )}

      {singleItem && (
        <div>
          {(singleItem.status === "queued" || singleItem.status === "processing") && (
            <div>
              <div className={`${styles.stage} ${styles.stageWhite}`}>
                {/* eslint-disable-next-line @next/next/no-img-element */}
                <img
                  src={singleItem.originalUrl}
                  alt="Selected photo"
                  className={styles.previewImage}
                />
              </div>
              <div className={styles.processingBar} role="status" aria-live="polite">
                <p className={styles.statusText}>
                  Removing the background. This takes a few seconds.
                </p>
                <button
                  type="button"
                  className={styles.secondaryButton}
                  onClick={resetAll}
                >
                  Cancel
                </button>
              </div>
            </div>
          )}

          {singleItem.status === "error" && (
            <div>
              <div className={styles.errorBox} role="alert">
                <p className={styles.errorText}>{singleItem.error}</p>
              </div>
              <div className={styles.actionsRow}>
                <button
                  type="button"
                  className={styles.primaryButton}
                  onClick={() => retryItem(singleItem)}
                >
                  Try again
                </button>
                <button
                  type="button"
                  className={styles.secondaryButton}
                  onClick={resetAll}
                >
                  Choose another photo
                </button>
              </div>
            </div>
          )}

          {singleItem.status === "done" && (
            <div>
              <div className={`${styles.stage} ${stageClass}`}>
                {/* eslint-disable-next-line @next/next/no-img-element */}
                <img
                  src={showOriginal ? singleItem.originalUrl : (singleItem.resultUrl ?? singleItem.originalUrl)}
                  alt={
                    showOriginal
                      ? "Original photo"
                      : "Photo with background removed"
                  }
                  className={styles.previewImage}
                />
              </div>

              <div className={styles.controlsRow}>
                <div className={styles.bgGroup} role="group" aria-label="Preview background">
                  <span className={styles.bgLabel}>Preview on:</span>
                  <button
                    type="button"
                    className={`${styles.bgChip} ${stageBg === "checker" ? styles.bgChipActive : ""}`}
                    onClick={() => setStageBg("checker")}
                  >
                    Transparent
                  </button>
                  <button
                    type="button"
                    className={`${styles.bgChip} ${stageBg === "white" ? styles.bgChipActive : ""}`}
                    onClick={() => setStageBg("white")}
                  >
                    White
                  </button>
                  <button
                    type="button"
                    className={`${styles.bgChip} ${stageBg === "gray" ? styles.bgChipActive : ""}`}
                    onClick={() => setStageBg("gray")}
                  >
                    Gray
                  </button>
                </div>

                <button
                  type="button"
                  className={styles.secondaryButton}
                  onClick={() => setShowOriginal((prev) => !prev)}
                >
                  {showOriginal ? "Show cutout" : "Show original"}
                </button>
              </div>

              <div className={styles.actionsRow}>
                {singleItem.resultUrl && (
                  <a
                    href={singleItem.resultUrl}
                    download={`${baseFileName(singleItem.file.name)}-no-bg.png`}
                    className={styles.primaryButton}
                  >
                    Save photo
                  </a>
                )}
                {singleItem.resultUrl && (
                  <button
                    type="button"
                    className={styles.secondaryButton}
                    onClick={() => setEditingId(singleItem.id)}
                  >
                    Touch up
                  </button>
                )}
                {!isDemo && (
                  <button
                    type="button"
                    className={styles.secondaryButton}
                    onClick={() => fileInputRef.current?.click()}
                  >
                    Add more photos
                  </button>
                )}
                <button
                  type="button"
                  className={styles.secondaryButton}
                  onClick={resetAll}
                >
                  Try another photo
                </button>
                <button
                  type="button"
                  className={styles.quietButton}
                  disabled={singleItem.webpBusy}
                  onClick={() => void handleSaveWebp(singleItem)}
                >
                  {singleItem.webpBusy ? "Preparing WebP..." : "Save as WebP"}
                </button>
              </div>
            </div>
          )}
        </div>
      )}

      {isMulti && (
        <div>
          <div className={styles.batchSummary} role="status" aria-live="polite">
            <p className={styles.statusText}>
              {doneCount} of {items.length} photos ready
            </p>
            <div className={styles.batchActions}>
              {doneCount > 0 && (
                <button
                  type="button"
                  className={styles.primaryButton}
                  onClick={handleSaveAll}
                >
                  Save all photos
                </button>
              )}
              {activeCount > 0 ? (
                <button
                  type="button"
                  className={styles.secondaryButton}
                  onClick={cancelPending}
                >
                  Cancel remaining
                </button>
              ) : (
                <button
                  type="button"
                  className={styles.secondaryButton}
                  onClick={() => fileInputRef.current?.click()}
                >
                  Add more photos
                </button>
              )}
              <button
                type="button"
                className={styles.secondaryButton}
                onClick={resetAll}
              >
                Start over
              </button>
            </div>
          </div>

          <div className={styles.controlsRow}>
            <div className={styles.bgGroup} role="group" aria-label="Preview background">
              <span className={styles.bgLabel}>Preview on:</span>
              <button
                type="button"
                className={`${styles.bgChip} ${stageBg === "checker" ? styles.bgChipActive : ""}`}
                onClick={() => setStageBg("checker")}
              >
                Transparent
              </button>
              <button
                type="button"
                className={`${styles.bgChip} ${stageBg === "white" ? styles.bgChipActive : ""}`}
                onClick={() => setStageBg("white")}
              >
                White
              </button>
              <button
                type="button"
                className={`${styles.bgChip} ${stageBg === "gray" ? styles.bgChipActive : ""}`}
                onClick={() => setStageBg("gray")}
              >
                Gray
              </button>
            </div>

            <button
              type="button"
              className={styles.secondaryButton}
              onClick={() => setShowOriginal((prev) => !prev)}
            >
              {showOriginal ? "Show cutouts" : "Show originals"}
            </button>
          </div>

          <div className={styles.grid}>
            {items.map((item) => {
              const cardSrc =
                item.status === "done" && !showOriginal
                  ? (item.resultUrl ?? item.originalUrl)
                  : item.originalUrl;

              return (
                <article key={item.id} className={styles.photoCard}>
                  <div className={`${styles.cardStage} ${item.status === "done" ? stageClass : styles.stageWhite}`}>
                    {/* eslint-disable-next-line @next/next/no-img-element */}
                    <img
                      src={cardSrc}
                      alt={item.file.name}
                      className={styles.cardImage}
                    />
                  </div>
                  <div className={styles.cardBody}>
                    <p className={styles.cardName} title={item.file.name}>
                      {item.file.name}
                    </p>
                    {item.status === "queued" && (
                      <p className={styles.cardStatus}>Waiting in line...</p>
                    )}
                    {item.status === "processing" && (
                      <p className={styles.cardStatus}>Removing background...</p>
                    )}
                    {item.status === "done" && (
                      <div className={styles.cardActions}>
                        {item.resultUrl && (
                          <a
                            href={item.resultUrl}
                            download={`${baseFileName(item.file.name)}-no-bg.png`}
                            className={styles.cardPrimaryButton}
                          >
                            Save
                          </a>
                        )}
                        {item.resultUrl && (
                          <button
                            type="button"
                            className={styles.secondaryButton}
                            onClick={() => setEditingId(item.id)}
                          >
                            Touch up
                          </button>
                        )}
                        <button
                          type="button"
                          className={styles.quietButton}
                          disabled={item.webpBusy}
                          onClick={() => void handleSaveWebp(item)}
                        >
                          {item.webpBusy ? "Preparing..." : "WebP"}
                        </button>
                      </div>
                    )}
                    {item.status === "error" && (
                      <>
                        <p className={styles.cardError}>{item.error}</p>
                        <div className={styles.cardActions}>
                          <button
                            type="button"
                            className={styles.secondaryButton}
                            onClick={() => retryItem(item)}
                          >
                            Try again
                          </button>
                        </div>
                      </>
                    )}
                  </div>
                </article>
              );
            })}
          </div>
        </div>
      )}

      {bannerError && (
        <div className={styles.errorBox} role="alert">
          <p className={styles.errorText}>{bannerError}</p>
        </div>
      )}
    </section>
  );
}
