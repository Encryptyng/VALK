<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/valk-dark.svg">
    <img src="docs/readme/valk-light.svg" alt="VALK" width="275">
  </picture>
</p>

<h1 align="center">Muninn · Minecraft 1.8.9</h1>

<p align="center">
  A native Rust client and desktop launcher for Minecraft Java Edition.<br>
  43 built-in mods, a visual HUD editor and separate profiles for each way you play.
</p>

<p align="center">
  <a href="https://github.com/Encryptyng/VALK/releases/download/v0.2.14/VALK-Setup-x64.exe"><img src="docs/readme/download.svg" width="272" alt="Download VALK for Windows x64"></a><br>
  <a href="https://github.com/Encryptyng/VALK/releases/download/v0.2.14-desktop.1/VALK-Linux-x86_64.AppImage">Linux x64 · AppImage</a> &nbsp;·&nbsp;
  <a href="https://github.com/Encryptyng/VALK/releases/download/v0.2.14-desktop.1/VALK-macOS-universal.dmg">macOS · Universal DMG</a><br>
  <sub>Windows stable · Linux and macOS preview · Personal, non-commercial use</sub>
</p>

<p align="center">
  <a href="https://valkclient.com/">Website</a> &nbsp;·&nbsp;
  <a href="https://discord.gg/valkyria">Join Discord</a> &nbsp;·&nbsp;
  <a href="https://github.com/Encryptyng/VALK/releases/tag/v0.2.14">Release notes</a> &nbsp;·&nbsp;
  <a href="#build-from-source">Build from source</a>
</p>

![Muninn in the VALK launcher with the Frost cabin, the version picker and the Launch button](docs/readme/muninn.webp)

## Source available for personal use

You can inspect the code, build Muninn and change your own private copy. Keep modified builds and code private. Share the official project link with friends.

Redistributing the client or its source, releasing a rebranded version and making money from VALK require prior written permission. GitHub’s platform rights and separate third-party licenses remain in effect. See the [VALK Personal Use License](LICENSE) or [русская версия](LICENSE.ru.txt). For permissions, contact [encrypted@valkclient.com](mailto:encrypted@valkclient.com).

## Install VALK

| Platform | Installation |
| --- | --- |
| Windows x64 | Close VALK and run [VALK Setup](https://github.com/Encryptyng/VALK/releases/download/v0.2.14/VALK-Setup-x64.exe). |
| Linux x86-64 | Allow the [AppImage](https://github.com/Encryptyng/VALK/releases/download/v0.2.14-desktop.1/VALK-Linux-x86_64.AppImage) to run as a program and open it. Use a current graphics driver, ALSA and curl. |
| macOS 12+ | Open the [universal DMG](https://github.com/Encryptyng/VALK/releases/download/v0.2.14-desktop.1/VALK-macOS-universal.dmg) and drag VALK to Applications. Works with Apple Silicon and Intel. |

Linux and macOS are [preview builds](https://github.com/Encryptyng/VALK/releases/tag/v0.2.14-desktop.1). Replace the AppImage or application manually to update. The Mac app is ad-hoc signed and has no Apple notarization. Gatekeeper may block opening it. On Linux without FUSE, use `./VALK-Linux-x86_64.AppImage --appimage-extract-and-run`.

Launcher preferences live under `$XDG_DATA_HOME/valk` (defaults to `~/.local/share/valk`) on Linux and `~/Library/Application Support/VALK` on macOS. Game files use the standard Minecraft directory. Back up your worlds before trying a preview.

## First launch

1. Open VALK. Each package includes both the launcher and Muninn.
2. Select **Sign in with Microsoft** and complete sign-in in your browser. Use an account that owns Minecraft Java Edition.
3. Choose **Muninn** and click **Set up and play** or **Launch**. VALK looks for your existing 1.8.9 files and downloads missing resources from Mojang.
4. Press **Right Shift** in game to open the mod library. Choose **Edit HUD** to drag, resize or lock widgets.

The **26.4** card is a preview. This release launches **1.8.9**.

## Make it yours

| Mod library | HUD editor |
| :---: | :---: |
| [![Mod library with search, filters and favorites](docs/readme/mods.webp)](docs/readme/mods.webp) | [![HUD editor with position guides and widget controls](docs/readme/hud.webp)](docs/readme/hud.webp) |

- **Switch profiles.** Keep a compact Bed Wars layout with CPS, keystrokes and item counts, then switch to a survival HUD with coordinates and a clock.
- **Change the sky.** Open **Custom Skybox → Import** or drop a 360° panorama in your game directory’s `skyboxes` folder. Choose **Previous** or **Next** to cycle through images.
- **Control what you share.** In **Settings → Launcher settings**, enable **Discord Rich Presence** to show your activity and session time. Showing a recognized Hypixel mode is a separate choice. Both options start off.

<details>
<summary><b>Panorama formats and sizes</b></summary>

Use a 2:1 image for the best fit. VALK accepts PNG, JPG, JPEG, JFIF, WebP, BMP, GIF and TGA. Animated images use the first frame. The input limit is 8192 × 4096. Textures are scaled to fit 4096 × 2048 in GPU memory. Your original stays intact.

</details>

## Privacy controls

Read the [Terms](https://valkclient.com/terms/), [EULA](https://valkclient.com/eula/) and [Privacy Policy](https://valkclient.com/privacy/) online or under **Settings → Launcher settings → Terms & privacy**. Launch totals and the one-minute online estimate are on when there is no saved preference. Turn either switch off before playing or in **Settings → Launcher settings → Privacy**. Click **Save changes**. The online signal contains no player or session ID. Discord Rich Presence remains off by default.

## Graphics

Open **Settings → Minecraft → Graphics renderer**, choose a mode and click **Save changes**. Restart the game and press **F3** to check the active renderer and GPU.

| Mode | When to use it |
| --- | --- |
| **Vulkan Fast** | Default on Windows with a Vulkan-capable GPU. |
| **Vulkan (wgpu)** | Try the standard Vulkan path if you see rendering issues. |
| **DirectX 12 (wgpu)** | Use the Windows graphics backend if Vulkan is unavailable or unstable. |
| **Auto (wgpu)** | Let wgpu choose the graphics API. Default on Linux. |
| **Metal** | Default on macOS. |

The graphics card picker is available in explicit Vulkan modes. Your selection is saved when you switch to another renderer.

## Build from source

Use a current stable Rust toolchain with Rust 2024 support and a native linker. The Windows build uses MinGW-w64 and `windres` for executable icons.

```sh
cargo build --locked --release
```

Run `target/release/valkyria-launcher` (append `.exe` on Windows). Keep the Muninn executable in the same folder. Run the launcher with `--check-bundle` to verify that it finds and starts the matching game binary without signing in.

On Ubuntu x86-64, install `build-essential pkg-config libasound2-dev libxkbcommon-dev libwayland-dev libx11-dev libgl1-mesa-dev curl squashfs-tools`. Run `bash packaging/linux.sh` after the release build. On macOS, install the Xcode command line tools. Pass the directories containing the ARM64 and x86-64 release builds, in that order, to `bash packaging/macos.sh`. Both scripts write to `dist/`.

The [Desktop builds workflow](.github/workflows/desktop.yml) runs native builds and packages for both platforms. It can also be started manually from the Actions tab.

<details>
<summary><b>Workspace and tests</b></summary>

| Crate | Responsibility |
| --- | --- |
| [valkyria-launcher](crates/valkyria-launcher) | Desktop UI, accounts, installation and game startup |
| [valkyria-muninn](crates/valkyria-muninn) | Game sessions, controls and menus |
| [valkyria-render](crates/valkyria-render) | Vulkan and wgpu rendering |
| [valkyria-ui](crates/valkyria-ui) | Mod library, profiles and HUD |
| [valkyria-server](crates/valkyria-server) | Integrated single-player server |

```sh
cargo test --locked --profile fast --workspace --lib --bins --tests
```

Some integration tests use a locally supplied 1.8.9 client JAR named `client.zip` at the workspace root. GPU tests require compatible hardware. Keep local accounts, game archives, saves and settings out of commits.

</details>

## Feedback

[Report an issue](https://github.com/Encryptyng/VALK/issues/new) with your VALK version, renderer, GPU and steps to reproduce it. Remove account details and sign-in codes from screenshots and logs.

<sub>VALK is an independent project by <a href="https://github.com/Encryptyng">Encryptyng</a>. It is unaffiliated with Mojang or Microsoft.</sub>
