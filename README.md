<p align="center">
  <img src="assets/imgkey.svg" width="96" alt="imgkey logo">
</p>

# imgkey

Zero-bloat, Vim-modal, multi-threaded preloading image viewer for the `-key` ecosystem (`dirkey`, `foliokey`, `notekey`, `pagekey`, `clipkey`).

## Installation (Arch / Manjaro)

```bash
./scripts/arch-install.sh
```

Or build manually with Cargo:

```bash
cargo build --release
```

## Keybindings

- **Navigation:** `l`/`j`/`Space`/`Right` (next), `h`/`k`/`Backspace`/`Left` (prev), `g`/`G` (first/last), `]`/`[` or `n`/`p` (jump 10)
- **Zoom & Pan:** `+`/`=`/`-` (zoom in/out), `0`/`f` (fit), `1`/`z` (1:1), `H`/`J`/`K`/`L` or left-drag (pan), Mouse Wheel (zoom)
- **Transform & Tools:** `r`/`R` (rotate 90° CW/CCW), `i` (EXIF HUD), `/` (fuzzy filter), `m` (mark), `d` (delete to trash with `y` confirm), `y` (yank path), `q`/`Esc` (quit)

## Set as Default Image Viewer on an Arch based distro

After installing with `./scripts/arch-install.sh` (which installs `/usr/share/applications/imgkey.desktop`), run:

```bash
xdg-mime default imgkey.desktop image/jpeg image/png image/webp image/gif image/bmp image/tiff
```

Verify with:

```bash
xdg-mime query default image/jpeg
```

## Manual

The ConTeXt source for the PDF manual is at `docs/imgkey-manual/imgkey-manual.tex`. To compile it:

```bash
cd docs/imgkey-manual && context imgkey-manual.tex
```
