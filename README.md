# Xeneon Dashboard

Windows desktop & touchscreen dashboard built with Rust + Iced (`wgpu`) for the Corsair Xeneon Edge (`2560x720`) and secondary monitors.

## Quick Setup & Build (Windows 10/11)

1. **Install MSVC C++ Build Tools** (Windows SDK + linker) if you don't already have Visual Studio C++ installed:
   ```pwsh
   winget install Microsoft.VisualStudio.2022.BuildTools --override "--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
   ```
2. **Install Rust (`1.85+`, `x86_64-pc-windows-msvc`)**:
   ```pwsh
   winget install Rustlang.Rustup
   ```
   *(Open a new terminal after installing so `cargo` is on `PATH`.)*
3. **Clone & build the `.exe`**:
   ```pwsh
   git clone https://github.com/dillontkh/dashboard-app.git
   cd dashboard-app
   cargo build --release
   ```

The built executable will be at:
```text
target\release\xeneon-dashboard.exe
```

## Useful Commands

```pwsh
cargo run     # Run debug build
cargo test    # Run unit & Win32 tests
```

- **Settings**: Double-click the system tray icon (or right-click → **Settings...**).
- **Config file**: `%APPDATA%\xeneon-dashboard\config.toml` (auto-created on first run).
