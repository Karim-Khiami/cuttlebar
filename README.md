# Tidebar

A replacement for the taskbar, Start and Alt+Tab of Windows 11, written in Rust. It is one file of 2 MB with everything inside. It needs no administrator rights, has no account and sends no telemetry.

[Website, where you can try the looks](https://karim-khiami.github.io/tidebar-downloads/) · [Download tidebar.exe](https://github.com/Karim-Khiami/tidebar-downloads/releases/latest/download/tidebar.exe) · [All versions](https://github.com/Karim-Khiami/tidebar-downloads/releases)

![A desktop with Tidebar: a strip at the top, widgets on the right and the bar below](docs/desk.png)

This is an early version. It was built and tested on one PC with one screen.

## Try it

Open `tidebar.exe`, and it asks what you want. Yes installs it in the place of the Windows taskbar. No only shows it beside your normal taskbar, and nothing changes on your PC.

The file isn't signed, so Windows may warn you about an unknown publisher. Each release has the SHA-256 of its file.

To get the Windows taskbar back, right-click the clock on the bar and choose Quit, or open "Restore the Windows taskbar" in Start. To remove Tidebar, use the Windows settings, under Apps.

## Is it safe?

These are the places to look at first:

- The keyboard: [`crates/platform/src/hook.rs`](crates/platform/src/hook.rs) sees which keys are pressed, because Tidebar reacts to the Windows key and Alt+Tab. [`crates/core/src/keyboard.rs`](crates/core/src/keyboard.rs) decides what happens with them. It keeps no record of them, and the hook is removed while a full-screen game runs.
- The network: every request goes through [`crates/platform/src/net.rs`](crates/platform/src/net.rs). Two parts use it. One asks open-meteo.com for the weather, after you turn that on. The other one looks for updates.
- The updates: [`crates/shell/src/update.rs`](crates/shell/src/update.rs) asks this project's page for a new version once a day and after each start. It installs only files that were signed with the project's key, and it puts the old version back if the new one doesn't start. The switch is on the page Extras of the settings.
- The taskbar: [`crates/shell/src/guard.rs`](crates/shell/src/guard.rs) is the second process that brings the Windows taskbar back if the main one crashes or is ended.

On 28 December 2026, 2 of 70 scanners on VirusTotal flagged version 0.4.0: Microsoft as `Trojan:Win32/Wacatac.B!ml` and Bkav Pro as `W32.Malware.29BB43AC`. [This is the report](https://www.virustotal.com/gui/file/04f55c32adc5156373c1da46bef052d20d9695b43cbcbdeec0acdf6d2ff8a8e1). These look like false alarms. The file has been reported to Microsoft, which is still checking it. Until that is done, Windows may block or delete the download on some PCs. [Version 0.3.1](https://github.com/Karim-Khiami/tidebar-downloads/releases/tag/v0.3.1) had 0 of 70, but it doesn't update itself.

## Build it

You need Windows 11, Rust 1.101 and the C++ build tools of Visual Studio.

```powershell
cargo build --release
cargo test --workspace
target\release\tidebar.exe --try
```

The last command shows your own build beside the normal taskbar. Close it with a right click on the bar, or with `tidebar.exe --quit`.

| Crate | Job |
| --- | --- |
| `crates/core` | All decisions, with unit tests and without Windows calls |
| `crates/platform` | Everything that talks to Windows |
| `crates/ui` | Paints the bar and its panels |
| `crates/shell` | The program: commands, main loop and guard |

`tools/live_test.py` tests a build with real windows in `--try`. The folder `docs` is the website.

## Licence

[MIT](LICENSE). The licences of the crates inside the program are in [`crates/shell/licences.txt`](crates/shell/licences.txt).
