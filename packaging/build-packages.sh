#!/usr/bin/env bash
set -euo pipefail
umask 022

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="0.2.0"
BIN="$ROOT_DIR/target/release/spacefinder"
DIST_DIR="$ROOT_DIR/dist"
WORK_DIR="$(mktemp -d)"

cleanup() {
    rm -rf "$WORK_DIR"
}
trap cleanup EXIT

if [[ ! -x "$BIN" ]]; then
    echo "Building release binary..."
    (cd "$ROOT_DIR" && cargo build --offline --release -p spacefinder-ui)
fi

mkdir -p "$DIST_DIR"

echo "==> Building Debian/Ubuntu (.deb) package..."
DEB_STAGE="$WORK_DIR/deb/spacefinder_${VERSION}_amd64"
mkdir -p "$DEB_STAGE/DEBIAN" \
         "$DEB_STAGE/usr/bin" \
         "$DEB_STAGE/usr/share/applications" \
         "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps" \
         "$DEB_STAGE/usr/share/doc/spacefinder"

install -m755 "$BIN" "$DEB_STAGE/usr/bin/spacefinder"
install -m644 "$ROOT_DIR/packaging/assets/spacefinder.desktop" "$DEB_STAGE/usr/share/applications/spacefinder.desktop"
install -m644 "$ROOT_DIR/packaging/assets/spacefinder.svg" "$DEB_STAGE/usr/share/icons/hicolor/scalable/apps/spacefinder.svg"
install -m644 "$ROOT_DIR/LICENSE" "$DEB_STAGE/usr/share/doc/spacefinder/copyright"

INSTALLED_KB="$(du -sk "$DEB_STAGE/usr" | awk '{print $1}')"
sed -e "s/@VERSION@/$VERSION/g" \
    -e "s/@INSTALLED_SIZE@/$INSTALLED_KB/g" \
    "$ROOT_DIR/packaging/deb/control.in" > "$DEB_STAGE/DEBIAN/control"

chmod 0755 "$DEB_STAGE/DEBIAN"
dpkg-deb --build --root-owner-group "$DEB_STAGE" "$DIST_DIR/spacefinder_${VERSION}_amd64.deb"

echo "==> Building Arch Linux (.pkg.tar.zst) package..."
ARCH_WORK="$WORK_DIR/arch"
mkdir -p "$ARCH_WORK"
cp "$ROOT_DIR/packaging/arch/PKGBUILD" "$ARCH_WORK/PKGBUILD"
(
    cd "$ARCH_WORK"
    SPACEFINDER_ROOT="$ROOT_DIR" PKGDEST="$DIST_DIR" makepkg -f --nodeps
)

echo "==> Building Fedora (.rpm) package..."
RPM_TOP="$WORK_DIR/rpmbuild"
mkdir -p "$RPM_TOP"/{BUILD,RPMS,SOURCES,SPECS,SRPMS,TMP,rpmdb}
rpmbuild -bb \
    --define "_topdir $RPM_TOP" \
    --define "_tmppath $RPM_TOP/TMP" \
    --define "_dbpath $RPM_TOP/rpmdb" \
    --define "srcroot $ROOT_DIR" \
    --define "dist .fc41" \
    "$ROOT_DIR/packaging/rpm/spacefinder.spec"
cp "$RPM_TOP"/RPMS/x86_64/*.rpm "$DIST_DIR/"

echo "==> Building portable Linux (.tar.gz) archive..."
TAR_NAME="spacefinder-${VERSION}-linux-x86_64"
TAR_STAGE="$WORK_DIR/tar/$TAR_NAME"
mkdir -p "$TAR_STAGE"
install -m755 "$BIN" "$TAR_STAGE/spacefinder"
install -m644 "$ROOT_DIR/packaging/assets/spacefinder.desktop" "$TAR_STAGE/spacefinder.desktop"
install -m644 "$ROOT_DIR/packaging/assets/spacefinder.svg" "$TAR_STAGE/spacefinder.svg"
install -m644 "$ROOT_DIR/LICENSE" "$TAR_STAGE/LICENSE"
install -m644 "$ROOT_DIR/README.md" "$TAR_STAGE/README.md"
cat > "$TAR_STAGE/install.sh" << 'EOF'
#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
install -Dm755 "$DIR/spacefinder" "$HOME/.local/bin/spacefinder"
install -Dm644 "$DIR/spacefinder.desktop" "$HOME/.local/share/applications/spacefinder.desktop"
install -Dm644 "$DIR/spacefinder.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/spacefinder.svg"
echo "SpaceFinder installé dans ~/.local/bin/spacefinder"
EOF
chmod 0755 "$TAR_STAGE/install.sh"
tar -czf "$DIST_DIR/${TAR_NAME}.tar.gz" -C "$WORK_DIR/tar" "$TAR_NAME"

echo "==> Done! Packages generated in $DIST_DIR:"
ls -lh "$DIST_DIR"
