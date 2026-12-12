# LarpCity VR (`larp-vr`) — Standalone PCVR Mod

A standalone PCVR (**OpenXR 1.0 + DirectX 12**) stereoscopic VR mod, rebased on **[VODKA (`skuza-oss/vodka` v0.7.0)](https://github.com/skuza-oss/vodka)** / **[LarpCity (`larp`)](https://github.com/larpcity/larp)** and inspired by **[VIVR (`thenayr/vivr`)](https://github.com/thenayr/vivr)**.

> **No original game files are included.** Supply your own game files (`Game` folder). Everything else — `larp.exe`, DirectX 12 Agility SDK, all 4 NVIDIA-signed DLSS DLLs (SR, RR, FG, DLSS 5 NR), AMD FSR 3.1.6, and replacement shaders — is bundled in the standalone release zip.

---

## Quick Start (Standalone — Only the Game Files Needed)

1. Start your PCVR runtime (**SteamVR**, **Virtual Desktop / VDXR**, **Meta/Oculus**, etc.) and connect your headset.
2. Download and extract **`larp-vr-v0.9.5-standalone-win64.zip`** from the [Releases](https://github.com/egaliTechnology/larp-vr/releases) page to any writable folder.
   - No separate LarpCity/VODKA install is required.
   - No manual DLSS DLL downloads are required — all DLSS / DLSS-FG / DLSS-RR / DLSS-NR files are pre-bundled.
3. Double-click **`Launch-VR.cmd`** (or drag and drop your `Game` folder onto it).
   - On first run, paste the path to your `Game` folder (or the game executable). It is saved automatically to `game_path.txt` and `%LOCALAPPDATA%\larp\game_path.txt` so future launches are 1-click.

*(For flat-screen play without VR, launch `larp.exe` directly without `LARP_VR=1`.)*

---

## Key Features

- **Updated to VODKA v0.7.0** — Radeon GPU support, background save handling, camera controls, sparse alias-pool & streamed texture heap compaction (huge VRAM relief for 8 GB GPUs), GPU compute BC texture detiling, FIFO async submission, aligned DLSS reflection tiles, and DX12 pipeline upgrades.
- **True Stereoscopic PCVR (OpenXR 1.0 + D3D12)** — **Synced Sequential (default)**, **Alternating Eye (AER)**, **Halo-Free Depth 3D**, and **Virtual Screen** modes with automatic live OpenXR headset IPD, cutscene letterbox removal, and a streamlined single `FOV` slider (auto 1:1 horizontal FOV).
- **Eye-Tracked Foveated Rendering**:
  - **CheekyFoveated DLSS** (including DLAA fovea + Preset M) — runs DLSS strictly on the eye-tracked foveal subrect with cached per-eye NGX features.
  - **Color-Safe Variable Rate Shading (VRS)** — skips integer Visibility Buffers and motion vectors so there are no shifting peripheral triangles.
  - **Post-Tonemap DLSS 5 Neural Rendering (DLSS-NR)** — runs on the display-referred, HUDless sRGB buffer for accurate colors, eye-tracked foveation, and sharp untouched UI.
- **Smooth VR DLSS Frame Generation & Half-Refresh Lock** — Per-eye GPU-fence-anchored pacing, normalized per-eye reprojected motion vectors in Synced Sequential Stereo, and OXFR-style **FG Half-Refresh Lock** synced to your headset's live OpenXR display period (`36→72` / `45→90` / `60→120`) for zero 3:2 pulldown judder.
- **VR Clean Ray Tracing & Anti-Ghosting** — Disables motion blur by default in VR, automatically applies a 4-frame RT reflection history length in True Stereo (preserving smooth water/glass reflections while cutting cross-eye trails and keeping GI shadows intact; tunable in `F10 → VR Adv`), adds **`VR Clean (RT GI + Refl, Raster Shadows)`** (bypassing all 35 RT shadow shaders), and uses a 0-triangle empty TLAS for clean **`RT Off`**.
- **Per-Eye DLSS-SR & Pass-1 Stereo RT Reuse** — Independent per-eye DLSS-SR temporal histories with motion-vector reprojection in Synced Sequential Stereo, plus Pass-1 RT GI/shadow/reflection reuse to stop stereo shadow jumping and boost Full RT performance.
- **OpenXR Controller Haptics & Configurable D-Pad Modifier** — Full stereo rumble forwarding to VR controllers (`F10 → VR → D-Pad Modifier` chooses between `Thumbrest`, `A + B Touch`, or `Both`).
- **HMD-Matched 1.08:1 Resolutions & Console Profile Toggle** — Dedicated 1.08:1 headset aspect-ratio ladder (default `2688×2496`), adaptive One-Euro micro-jitter smoothing, and `Xbox Series X / Series S` profile toggle.
- **VR Performance Overlay (`F9`) & Time of Day Toggle** — Translucent centered VR performance HUD (with accurate Frame Gen FPS), Morning/Afternoon/Evening/Night quick toggle, and persistent `F10 → VR` settings.

---

## Controls & Shortcuts

### Keyboard & Gamepad
| Action | Keyboard | Xbox / PlayStation (DualSense) |
|---|---|---|
| Open / Close **VR Settings Menu** | `F10` | `View + Menu` (`Create + Options`) or `LB + RB + View` |
| **Recenter** VR View | `F8` | `LB + RB + Y` (`L1 + R1 + Triangle`) |
| Toggle **First / Third Person** | `F7` | `F10 → VR → Camera Perspective` |
| Toggle **Performance Overlay** | `F9` | `F10 → VR → Performance Overlay` |

### VR Controllers (Quest/Touch, Index, WMR, Vive)
| VR Controller Input | Gamepad Mapping |
|---|---|
| **Left / Right Thumbstick** | Left Stick / Right Stick |
| **Left / Right Stick Click** | `L3` / `R3` |
| **Left / Right Trigger** | `LT` / `RT` (analog) |
| **Left / Right Grip** | `LB` / `RB` |
| **Right A / B** | `A` / `B` |
| **Left X / Y** | `X` / `Y` |
| **Left Menu Button** | `MENU` (Pause) |
| **Right Thumbrest (or capacitive A+B rest) + Left Stick** | **D-Pad** (Up / Down / Left / Right) |
| **Left Grip + Right Grip + X** | `VIEW` / **Toggle F10 VR Menu** |
| **Left Grip + Right Grip + Y** | **Recenter VR View** |

---

## Building & Packaging from Source

Requires Rust (`rust-toolchain.toml`), Visual Studio Build Tools, and Windows SDK (`dxc.exe`).

```powershell
cargo build --release -p larp
powershell -NoProfile -ExecutionPolicy Bypass -File vr-package\Build-Standalone-Zip.ps1 -Version v0.9.5
```

See [VR-README.md](VR-README.md) for full details, logs, and drop-in update scripts.

---

## Credits
- **[VODKA (`skuza-oss/vodka`)](https://github.com/skuza-oss/vodka)** & **[LarpCity (`larp`)](https://github.com/larpcity/larp)** — Xbox Series → PC compatibility layer.
- **[VIVR (`thenayr/vivr`)](https://github.com/thenayr/vivr)** — Depth-based stereo warp architecture and VR design baseline.
- **[Rivas1985 (`Rivas1985/larp-vr`)](https://github.com/Rivas1985/larp-vr)** — Tunable **RT Stereo History Fix** and **RT Reflection History** (`F10 → VR Adv`) controls and startup reflection-history inspection.
- **[kagian2 (`kagian2/larp-vr`)](https://github.com/kagian2/larp-vr)** — Halo-free epipolar disocclusion search, 2×2 nearest-depth filtering, and adaptive footprint supersampling for Depth 3D stereo warp.
