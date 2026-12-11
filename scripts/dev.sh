#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

API_PORT="${WAYFORGE_PORT:-3000}"

echo "[wayforge] Building and starting Rust API server on http://127.0.0.1:${API_PORT}..."
cargo run --release -p wayforge-api -- --port "${API_PORT}" &
API_PID=$!

cleanup() {
  echo ""
  echo "[wayforge] Shutting down API server (PID ${API_PID})..."
  kill "${API_PID}" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

for _ in $(seq 1 60); do
  if curl -fsS "http://127.0.0.1:${API_PORT}/health" >/dev/null 2>&1; then
    break
  fi
  sleep 0.5
done

echo "[wayforge] Starting Vite web cockpit on http://localhost:5173..."
npm --prefix web run dev
