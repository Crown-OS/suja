#!/bin/sh
# Installs the voice activity, speech and language models suja needs into
# ${1:-/usr/share/crownos/suja/models}. The speech recognition model is the one of crowndictator,
# which sujad finds or downloads itself.
# Pass --skip-llm to leave the 2.3 GiB language model out (for example on a CI image).
# A model that is already there is not downloaded again. Each model appears complete or not
# at all, and .complete appears when all of them are there.
set -eu

MODELS_ROOT="${1:-/usr/share/crownos/suja/models}"
SKIP_LLM="${2:-}"
# The ONNX exports of Silero VAD and Pocket TTS on the sherpa-onnx release page.
MODEL_RELEASES="https://github.com/k2-fsa/sherpa-onnx/releases/download"

install -d -m 0755 "$MODELS_ROOT/vad" "$MODELS_ROOT/tts" "$MODELS_ROOT/llm"
workdir="$(mktemp -d "$MODELS_ROOT/.download.XXXXXX")"
trap 'rm -rf "$workdir"' EXIT INT TERM

fetch() {
    url="$1"; dest="$2"
    [ -e "$dest" ] && return 0
    curl --fail --location --retry 3 --silent --show-error --output "$workdir/file" "$url"
    chmod 0644 "$workdir/file"
    mv "$workdir/file" "$dest"
}

fetch_archive() {
    path="$1"; kind="$2"
    name="$(basename "$path" .tar.bz2)"
    [ -e "$MODELS_ROOT/$kind/$name" ] && return 0
    curl --fail --location --retry 3 --silent --show-error --output "$workdir/model.tar.bz2" "$MODEL_RELEASES/$path"
    install -d -m 0755 "$workdir/$kind"
    tar --extract --bzip2 --no-same-owner --file "$workdir/model.tar.bz2" --directory "$workdir/$kind"
    rm "$workdir/model.tar.bz2"
    chmod -R a+rX "$workdir/$kind/$name"
    mv "$workdir/$kind/$name" "$MODELS_ROOT/$kind/$name"
}

fetch "$MODEL_RELEASES/asr-models/silero_vad.onnx" "$MODELS_ROOT/vad/silero_vad.onnx"
fetch_archive "tts-models/sherpa-onnx-pocket-tts-int8-2026-01-26.tar.bz2" tts

if [ "$SKIP_LLM" != "--skip-llm" ]; then
    fetch "https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/main/Qwen3-4B-Instruct-2507-Q4_K_M.gguf" \
        "$MODELS_ROOT/llm/Qwen3-4B-Instruct-2507-Q4_K_M.gguf"
    touch "$MODELS_ROOT/.complete"
fi
echo "suja models installed in $MODELS_ROOT"
