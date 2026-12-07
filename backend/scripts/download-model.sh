#!/usr/bin/env bash
set -euo pipefail

MODEL_DIR="${1:-models}"
MODEL_FILE="${MODEL_DIR}/isnet-general-use.onnx"
MODEL_URL="https://github.com/danielgatis/rembg/releases/download/v0.0.0/isnet-general-use.onnx"

mkdir -p "${MODEL_DIR}"

if [ -f "${MODEL_FILE}" ]; then
  echo "Model already exists at ${MODEL_FILE}"
  exit 0
fi

echo "Downloading IS-Net (Apache-2.0) to ${MODEL_FILE}..."
curl -fsSL --retry 3 --retry-delay 2 -o "${MODEL_FILE}.tmp" "${MODEL_URL}"
mv "${MODEL_FILE}.tmp" "${MODEL_FILE}"
echo "Done: $(ls -lh "${MODEL_FILE}")"
