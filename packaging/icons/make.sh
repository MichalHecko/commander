#!/bin/sh
# Regenerates the bitmap icons from assets/app-icon.svg (needs ImageMagick 7 with an SVG delegate).
set -eu
cd "$(dirname "$0")"
for s in 32 128 256 512; do
  magick -background none -density 400 ../../assets/app-icon.svg -resize ${s}x$s "${s}x$s.png"
done
magick -background none -density 400 ../../assets/app-icon.svg -define icon:auto-resize=256,128,64,48,32,24,16 commander.ico
