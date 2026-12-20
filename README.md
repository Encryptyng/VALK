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
  <a href="https://github.com/Encryptyng/VALK/releases/download/v0.2.13/VALK-Setup-x64.exe"><img src="docs/readme/download.svg" width="272" alt="Download VALK for Windows x64"></a><br>
  <sub>v0.2.13 · Windows x64 · Personal, non-commercial use</sub>
</p>

<p align="center">
  <a href="https://valkclient.com/">Website</a> &nbsp;·&nbsp;
  <a href="https://discord.gg/valkyria">Join Discord</a> &nbsp;·&nbsp;
  <a href="https://github.com/Encryptyng/VALK/releases/tag/v0.2.13">Release notes</a> &nbsp;·&nbsp;
  <a href="#build-from-source">Build from source</a>
</p>

![Muninn in the VALK launcher with the Frost cabin, the version picker and the Launch button](docs/readme/muninn.webp)

## Source available for personal use

You can inspect the code, build Muninn and change your own private copy. Keep modified builds and code private. Share the official project link with friends.

Redistributing the client or its source, releasing a rebranded version and making money from VALK require prior written permission. GitHub’s platform rights and separate third-party licenses remain in effect. See the [VALK Personal Use License](LICENSE) or [русская версия](LICENSE.ru.txt). For permissions, contact [encrypted@valkclient.com](mailto:encrypted@valkclient.com).

## First launch

1. Close any running copy of VALK and run [VALK-Setup-x64.exe](https://github.com/Encryptyng/VALK/releases/download/v0.2.13/VALK-Setup-x64.exe). The installer includes both the launcher and Muninn.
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
| **Vulkan Fast** | The default path for a Vulkan-capable GPU. |
| **Vulkan (wgpu)** | Try the standard Vulkan path if you see rendering issues. |
| **DirectX 12 (wgpu)** | Use the Windows graphics backend if Vulkan is unavailable or unstable. |
| **Auto (wgpu)** | Let wgpu choose the graphics API. |

The graphics card picker applies to both Vulkan modes. Your selection is saved when you switch to another renderer.

## Build from source

Use a current stable Rust toolchain with Rust 2024 support and a native linker. The Windows build uses MinGW-w64 and `windres` for executable icons.

```sh
cargo build --locked --release
```

Run `target/release/valkyria-launcher.exe` on Windows. Keep `valkyria-muninn.exe` in the same folder. For a source snapshot, download [VALK-source-0.2.13.zip](https://github.com/Encryptyng/VALK/releases/download/v0.2.13/VALK-source-0.2.13.zip).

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
