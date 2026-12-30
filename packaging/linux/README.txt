Payvand for Linux x86_64 (generic tar.zst)
==========================================

Contents
  bin/payvand                                  GTK 4 executable (dynamically linked)
  share/applications/ir.payvand.Payvand.desktop  desktop entry
  share/icons/hicolor/scalable/apps/ir.payvand.Payvand.svg
  share/doc/payvand/                          README, LICENSE, dependency and SBOM reports

Runtime requirements
  GTK 4 (libgtk-4.so.1) and its GLib/GDK/Pango stack must be installed from
  your distribution. This archive does NOT bundle GTK. See
  share/doc/payvand/ldd.txt for the exact shared libraries this build needs.

  Build baseline: Ubuntu 24.04 (GTK 4.14). Other distributions are not
  claimed as tested unless listed in the release notes.

Install (per user, no root)
  tar --zstd -xf payvand-linux-x86_64.tar.zst
  install -Dm755 payvand-linux-x86_64/bin/payvand ~/.local/bin/payvand
  install -Dm644 payvand-linux-x86_64/share/applications/ir.payvand.Payvand.desktop \
      ~/.local/share/applications/ir.payvand.Payvand.desktop
  install -Dm644 payvand-linux-x86_64/share/icons/hicolor/scalable/apps/ir.payvand.Payvand.svg \
      ~/.local/share/icons/hicolor/scalable/apps/ir.payvand.Payvand.svg

Run
  payvand                   # library at $XDG_DATA_HOME/payvand/library.json
  payvand --db /path/x.json # use another library file

Arch Linux / Mabox users should prefer the pkg.tar.zst package, which
declares its dependencies to pacman.

Your data
  Documents, trust lists and identity metadata are stored locally. Private
  keys stay in encrypted PKCS#12 files; passwords are never stored.
