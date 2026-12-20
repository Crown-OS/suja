#!/bin/sh
# Use a private copy of the public model files. No network or microphone is needed.
set -eu
source_dir=${1:?Pass a complete Suja model directory}
installer=$(realpath "$(dirname "$0")/../fetch-models.sh")
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
root="$scratch/models"
mkdir "$root"
cp -R --reflink=auto "$source_dir/vad" "$source_dir/tts" "$source_dir/llm" "$root"
export PATH="$scratch:$PATH"
cat > "$scratch/curl" <<'FAKE'
#!/bin/sh
while [ "$1" != --output ]; do shift; done
printf 'truncated archive' > "$2"
FAKE
chmod +x "$scratch/curl"
reject() {
    if "$installer" "$root" "$@" > "$scratch/log" 2>&1; then
        echo "Accepted damaged models" >&2
        exit 1
    fi
}
"$installer" "$root"
test -f "$root/.complete"
"$installer" "$root" --verify-only
file="$root/vad/silero_vad.onnx"
printf 'X' | dd of="$file" conv=notrunc status=none
reject
test ! -e "$root/.complete"
rm "$file"
reject --verify-only
ln -s "$(realpath "$source_dir/vad/silero_vad.onnx")" "$file"
reject --verify-only
rm "$file"
cp "$source_dir/vad/silero_vad.onnx" "$file"
mv "$root/tts" "$scratch/backup"
reject --skip-llm
grep -q 'FAILED' "$scratch/log"
test -z "$(ls -A "$root/tts")"
mv "$scratch/backup/"* "$root/tts/"
truncate -s 32 "$root"/tts/*/encoder.onnx
reject --skip-llm
echo "Corruption, missing file, symbolic link, invalid archive and truncated encoder refused"
