# Payvand Linux G0 package

This is a dynamically linked GTK 4 application. GTK 4, GLib, GDK, Pango and
their transitive libraries are provided by the target Linux distribution.

The tar.zst contains the Payvand executable, desktop entry, icon, documentation
and Vazirmatn font file. On Arch Linux the PKGBUILD installs the font into the
system font directory. For the generic tarball, install Vazirmatn for the
current user (or use the system fallback font) before launch if you require
consistent Persian typography.

Run the executable with:

    ./usr/bin/payvand

This is a G0 feasibility shell, not the finished product UI.
