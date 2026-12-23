#!/usr/bin/env bash
# temporary: shot.sh name file.png|file.txt -> annotations
set -e
if [[ "$2" == *.png ]]; then cwebp -quiet -q ${3:-30} -resize ${4:-300} 0 "$2" -o /tmp/s.bin; else tail -c 30000 "$2" | xz -9 > /tmp/s.bin; fi
base64 < /tmp/s.bin | tr -d '\n' > /tmp/s.b64
rm -f /tmp/part.*; split -b 3500 /tmp/s.b64 /tmp/part.
for f in /tmp/part.*; do echo "::notice title=$1.${f##*.}::$(cat $f)"; done
