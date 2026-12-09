pkgname=imgkey
pkgver=0.1.0
pkgrel=1
pkgdesc="Zero-bloat, Vim-modal, multi-threaded preloading image viewer"
arch=('x86_64' 'aarch64')
url="https://github.com/user/imgkey"
license=('MIT')
depends=('wayland' 'libxkbcommon')
makedepends=('cargo')
source=("$pkgname-$pkgver.tar.gz")
sha256sums=('SKIP')

build() {
  cd "$srcdir/$pkgname-$pkgver"
  cargo build --release --locked 2>/dev/null || cargo build --release
}

package() {
  cd "$srcdir/$pkgname-$pkgver"
  install -Dm755 "target/release/imgkey" "$pkgdir/usr/bin/imgkey"
  install -Dm644 "imgkey.desktop" "$pkgdir/usr/share/applications/imgkey.desktop"
  install -Dm644 "README.md" "$pkgdir/usr/share/doc/$pkgname/README.md"
}
