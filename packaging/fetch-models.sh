#!/bin/sh
# Install the pinned voice and language models. Crowndictator supplies recognition.
set -eu

root=${1:-/usr/share/crownos/suja/models}
mode=${2:-}
case "$mode" in
    ""|--skip-llm|--verify-only) ;;
    *) echo "Use --skip-llm or --verify-only" >&2; exit 2 ;;
esac

manifest=$(realpath "$(dirname "$0")/pocket.sha256")
releases=https://github.com/k2-fsa/sherpa-onnx/releases/download
pocket=sherpa-onnx-pocket-tts-int8-2026-01-26
qwen=Qwen3-4B-Instruct-2507-Q4_K_M.gguf
revision=a06e946bb6b655725eafa393f4a9745d460374c9

for path in "$root" "$root/vad" "$root/tts" "$root/llm" "$root/tts/$pocket" "$root/.complete"; do
    if [ -L "$path" ]; then
        echo "Refusing a symbolic link at $path" >&2
        exit 1
    fi
done

if [ "$mode" != --verify-only ]; then
    mkdir -p "$root/vad" "$root/tts" "$root/llm"
    exec 9<"$root"
    flock -x 9
    workdir=$(mktemp -d "$root/.download.XXXXXX")
    trap 'rm -rf "$workdir"' EXIT
    trap 'exit 1' INT TERM
    rm -f "$root/.complete"
fi

verify() {
    [ -f "$1" ] && [ ! -L "$1" ] || { echo "Missing or invalid file $1" >&2; exit 1; }
    printf '%s  %s\n' "$2" "$1" | sha256sum --check --strict --quiet -
}

fetch() {
    if [ "$mode" = --verify-only ] || [ -e "$2" ] || [ -L "$2" ]; then
        verify "$2" "$3"
        return
    fi
    curl --disable --proto '=https' --proto-redir '=https' --fail --location --retry 3 \
        --silent --show-error --output "$workdir/file" "$1"
    verify "$workdir/file" "$3"
    chmod 0644 "$workdir/file"
    mv -T "$workdir/file" "$2"
}

verify_pocket() (
    cd "$1"
    [ -z "$(find . -type l -print -quit)" ] || exit 1
    sha256sum --check --strict --quiet "$manifest"
)

fetch "$releases/asr-models/silero_vad.onnx" "$root/vad/silero_vad.onnx" \
    9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6
if [ "$mode" != --skip-llm ]; then
    fetch "https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/$revision/$qwen" \
        "$root/llm/$qwen" 3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597
fi

if [ "$mode" = --verify-only ] || [ -e "$root/tts/$pocket" ]; then
    verify_pocket "$root/tts/$pocket"
else
    fetch "$releases/tts-models/$pocket.tar.bz2" "$workdir/model.tar.bz2" \
        f4da7c7bd465f7b91e89191487fe90504396a51d6f0bcf94d0787633e2657293
    tar --extract --bzip2 --no-same-owner --file "$workdir/model.tar.bz2" --directory "$workdir"
    verify_pocket "$workdir/$pocket"
    mv -T "$workdir/$pocket" "$root/tts/$pocket"
fi
if [ -z "$mode" ]; then
    touch "$workdir/complete"
    mv -T "$workdir/complete" "$root/.complete"
fi
echo "Verified Suja models in $root"
