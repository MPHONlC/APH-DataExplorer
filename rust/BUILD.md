# Building APH Data Explorer

Linux only. The quickest build:

    cargo build --release

The result is `target/release/aph-data-explorer`. For the release files, use the script in this `rust/` folder:

    ./build.sh binary      # plain Linux executable
    ./build.sh appimage    # one file that runs on most Linux distros and the Steam Deck
    ./build.sh all         # both

Each lands in `rust/dist/`: `aph-data-explorer-linux-x64` and `APH_Data_Explorer-x86_64.AppImage`. The AppImage step uses `appimagetool` from your PATH, or downloads it into `target/` once. Set `CARGO_TARGET_DIR` to keep Cargo's build cache (over 1 GB) outside `rust/target`, and `APPIMAGETOOL` to point at a copy you already have. `build.sh` also maps the Cargo, source and build folders to `/cargo`, `/build` and `/target` inside the binary, so your local folder names never end up in it.

## Does it run on every distro?

The Rust source is distro-agnostic, but a plain binary is not, for two reasons:

1. **glibc version.** A binary links to the system C library and runs only on an equal-or-newer glibc. With [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) installed (`pip install cargo-zigbuild`), `build.sh` links against glibc 2.35, the floor of Ubuntu 22.04, so the result runs on current Debian, Ubuntu, Mint, Fedora, Arch and SteamOS. Set `GLIBC=2.31` (or another version) to change the floor. Without it, the build uses this machine's glibc and needs that version or newer to run.
2. **GUI libraries.** egui draws through OpenGL, so the machine needs `libGL`, `libxkbcommon`, and X11 or Wayland libs at runtime (`libgl1`, `libxkbcommon0`, `libwayland-client0`, `libxcb1` on Debian/Ubuntu; the equivalents elsewhere). Most desktops already have them.

No crate in the tree compiles C code. The binary links only to glibc (`libc`, `libm`, `libgcc_s`); the GUI libraries above are loaded when it starts.

## What the build never includes

EsoExtractData, its DLLs, Wine and Proton stay outside the binary and the AppImage. Users link them in Menu > Settings.
