# Third-party components

Overwatt's own code is MIT licensed (see [LICENSE](LICENSE)). It builds on the
following third-party components, each under its own license.

## Bundled in releases

| Component | Author | License | Where |
|---|---|---|---|
| [PresentMon](https://github.com/GameTechDev/PresentMon) 2.6.0 (console build) | Intel Corporation | MIT | `PresentMon.exe` in the installer and the CLI zip; its license ships as `PresentMon-LICENSE.txt` next to it |
| [Microsoft Edge WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) | Microsoft | Microsoft Software License Terms | Used by the desktop app; already part of Windows 10/11, otherwise installed by the setup bootstrapper |

## Linked libraries

The Rust crates used by the agent and the desktop app (for example `tauri`,
`nvml-wrapper`, `serde`, `clap`) are listed with exact versions in
[`Cargo.lock`](Cargo.lock); each is used under its own license, mostly MIT or
Apache-2.0. The Python report generator uses only the standard library.

## Runtime dependencies

Telemetry is read through NVIDIA's NVML library, which is installed with the
NVIDIA driver and is not redistributed by Overwatt.
