export type BrushMode = "keep" | "erase";

export interface StrokePoint {
  x: number;
  y: number;
}

const TWO_SIGMA_COLOR_SQ = 2 * 42 * 42;

/**
 * Samples the median/mean RGB color near the center of the stroke so Smart Edge
 * snaps to pixels matching the region the user started painting on.
 */
function sampleStrokeColor(
  origData: Uint8ClampedArray,
  width: number,
  height: number,
  points: StrokePoint[],
): [number, number, number] {
  let sumR = 0;
  let sumG = 0;
  let sumB = 0;
  let count = 0;

  for (const pt of points) {
    const cx = Math.max(0, Math.min(width - 1, Math.round(pt.x)));
    const cy = Math.max(0, Math.min(height - 1, Math.round(pt.y)));
    for (let dy = -1; dy <= 1; dy++) {
      const ny = cy + dy;
      if (ny < 0 || ny >= height) continue;
      for (let dx = -1; dx <= 1; dx++) {
        const nx = cx + dx;
        if (nx < 0 || nx >= width) continue;
        const off = (ny * width + nx) * 4;
        sumR += origData[off];
        sumG += origData[off + 1];
        sumB += origData[off + 2];
        count += 1;
      }
    }
  }

  if (count === 0) {
    return [128, 128, 128];
  }
  return [sumR / count, sumG / count, sumB / count];
}

/**
 * Applies a brush stroke across `points` to `alphaData` in-place.
 * When `smartEdge` is true, color similarity to the sampled stroke color
 * modulates the brush strength so strokes snap cleanly to object boundaries.
 */
export function applyBrushStroke(
  origData: Uint8ClampedArray,
  alphaData: Uint8ClampedArray,
  width: number,
  height: number,
  points: StrokePoint[],
  radius: number,
  mode: BrushMode,
  smartEdge: boolean,
  refColor?: [number, number, number],
): [number, number, number] {
  const sampled = refColor ?? sampleStrokeColor(origData, width, height, points);
  const [sr, sg, sb] = sampled;
  const target = mode === "keep" ? 255 : 0;
  const r = Math.max(2, radius);
  const rSq = r * r;

  for (const pt of points) {
    const minX = Math.max(0, Math.floor(pt.x - r));
    const maxX = Math.min(width - 1, Math.ceil(pt.x + r));
    const minY = Math.max(0, Math.floor(pt.y - r));
    const maxY = Math.min(height - 1, Math.ceil(pt.y + r));

    for (let y = minY; y <= maxY; y++) {
      const dy = y - pt.y;
      for (let x = minX; x <= maxX; x++) {
        const dx = x - pt.x;
        const distSq = dx * dx + dy * dy;
        if (distSq > rSq) continue;

        const distRatio = Math.sqrt(distSq) / r;
        // Soft edge falloff in the outer 35% of the brush.
        const spatial = distRatio < 0.65 ? 1 : Math.max(0, (1 - distRatio) / 0.35);

        const idx = y * width + x;
        const off = idx * 4;

        let strength = spatial;
        if (smartEdge) {
          const dr = origData[off] - sr;
          const dg = origData[off + 1] - sg;
          const db = origData[off + 2] - sb;
          const colorDistSq = dr * dr + dg * dg + db * db;
          const colorSim = Math.exp(-colorDistSq / TWO_SIGMA_COLOR_SQ);
          // Core 25% of the brush still has gentle authority, outer area snaps strongly to color.
          const coreBoost = distRatio < 0.25 ? 0.35 : 0;
          strength = spatial * Math.min(1, colorSim + coreBoost);
        }

        const current = alphaData[idx];
        const next = current + (target - current) * strength;
        alphaData[idx] = Math.max(0, Math.min(255, Math.round(next)));
      }
    }
  }

  return sampled;
}

/**
 * Renders original RGB + alphaData into `outData`.
 * When `ghostAlpha` > 0, erased pixels remain faintly visible so users can see
 * what to paint back with the Keep brush.
 */
export function composePreviewRgba(
  origData: Uint8ClampedArray,
  alphaData: Uint8ClampedArray,
  outData: Uint8ClampedArray,
  ghostAlpha: number,
): void {
  const total = alphaData.length;
  for (let i = 0; i < total; i++) {
    const off = i * 4;
    outData[off] = origData[off];
    outData[off + 1] = origData[off + 1];
    outData[off + 2] = origData[off + 2];
    const a = alphaData[i];
    outData[off + 3] = ghostAlpha > 0 && a < ghostAlpha ? ghostAlpha : a;
  }
}
