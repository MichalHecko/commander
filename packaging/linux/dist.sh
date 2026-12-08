#!/bin/sh
# Builds dist/commander-<version>-linux-<arch>.tar.gz: binary, desktop entry, icon, install.sh, licenses.
set -eu
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
name=commander-$version-linux-$(uname -m)
cargo build --release --locked
rm -rf "dist/$name" "dist/$name.tar.gz"
mkdir -p "dist/$name/licenses"
cp target/release/commander packaging/linux/commander.desktop packaging/linux/install.sh CHANGELOG.md "dist/$name/"
cp assets/app-icon.svg "dist/$name/commander.svg"
cp assets/fonts/OFL-*.txt "dist/$name/licenses/"
cp assets/icons/LICENSE "dist/$name/licenses/Lucide-ISC.txt"
tar -C dist -czf "dist/$name.tar.gz" "$name"
echo "dist/$name.tar.gz"
