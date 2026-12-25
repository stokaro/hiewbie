#!/bin/sh
# Build the archives with programs that share no code with ArcForge: Info-ZIP
# 3.0, 7-Zip 26.06, GNU tar 1.35 and Apple gzip 487. The members are HELLO.EXE,
# which is ../hiew_names/pe.bin, and text written here.
set -eu
umask 022
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
cd "$work"

mkdir docs docs/empty deep
cp "$here/../hiew_names/pe.bin" HELLO.EXE
printf 'A text in a folder.\n' > docs/readme.txt
printf 'A text in an archive inside an archive.\n' > deep/inner.txt
printf 'Manifest-Version: 1.0\n' > manifest
TZ=UTC touch -t 202604171220.30 HELLO.EXE docs/readme.txt docs/empty docs deep/inner.txt deep
export TZ=UTC

rm -f "$here"/*.zip "$here"/*.7z "$here"/*.gz "$here"/*.jar "$here"/*.exe
zip -qX inner.zip deep/inner.txt
touch -t 202604171220.30 inner.zip
zip -qrX "$here/tools.zip" HELLO.EXE docs inner.zip
7zz a -bso0 -mtm=on "$here/tools.7z" HELLO.EXE docs inner.zip
gtar --owner=0 --group=0 --numeric-owner -cf - HELLO.EXE docs inner.zip | gzip -9n > "$here/tools.tar.gz"
gzip -9nc docs/readme.txt > "$here/readme.txt.gz"

# The data is encrypted, the names are not.
password=$(cat "$here/password.txt")
7zz a -bso0 -tzip -mem=AES256 "-p$password" "$here/locked.zip" HELLO.EXE docs/readme.txt
# The names are encrypted too.
7zz a -bso0 -mhe=on "-p$password" "$here/sealed.7z" HELLO.EXE

# A program format on top of ZIP, and a program with an archive after it.
mkdir META-INF
mv manifest META-INF/MANIFEST.MF
touch -t 202604171220.30 META-INF/MANIFEST.MF META-INF
zip -qrX "$here/tools.jar" META-INF docs/readme.txt
cat HELLO.EXE inner.zip > "$here/setup.exe"
