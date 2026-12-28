# Cuttlebar

A replacement for the taskbar, Start and Alt+Tab of Windows 11, written in Rust. It is one file of 2 MB with everything inside. It needs no administrator rights, has no account and sends no telemetry.

[Website, where you can try the looks](https://karim-khiami.github.io/cuttlebar/) · [Download cuttlebar.exe](https://github.com/Karim-Khiami/cuttlebar/releases/latest/download/cuttlebar.exe) · [All versions](https://github.com/Karim-Khiami/cuttlebar/releases)

![A desktop with Cuttlebar: a strip at the top, widgets on the right and the bar below](docs/desk.png)

Up to version 0.5.0, it was called Tidebar. The older versions are in [the old project](https://github.com/Karim-Khiami/tidebar-downloads/releases). If you have one of them, Cuttlebar takes its place, and your settings and pins come along.

This is an early version. It was built and tested on one PC with one screen.

## Try it

Open `cuttlebar.exe`, and it asks what you want. Yes installs it in the place of the Windows taskbar. No only shows it beside your normal taskbar, and nothing changes on your PC.

The file isn't signed yet, so Windows may warn you about an unknown publisher. Two virus scanners flag 0.7.0, and Windows Defender deleted some older versions. [This is what we know about it](#what-virus-scanners-say). Each release has the SHA-256 of its file.

To get the Windows taskbar back, right-click the clock on the bar and choose Quit, or open "Restore the Windows taskbar" in Start. To remove Cuttlebar, use the Windows settings, under Apps.

## Is it safe?

These are the places to look at first:

- The keyboard: [`crates/platform/src/hook.rs`](crates/platform/src/hook.rs) sees which keys are pressed, because Cuttlebar reacts to the Windows key and Alt+Tab. [`crates/core/src/keyboard.rs`](crates/core/src/keyboard.rs) decides what happens with them. It keeps no record of them, and the hook is removed while a full-screen game runs.
- The network: every request goes through [`crates/platform/src/net.rs`](crates/platform/src/net.rs). Two parts use it. One asks open-meteo.com for the weather, after you turn that on. The other one looks for updates.
- The updates: [`crates/shell/src/update.rs`](crates/shell/src/update.rs) asks this project's page for a new version once a day and after each start, and shows a notice. After a click on Update it installs the file, but only one that was signed with the project's key, and it puts the old version back if the new one doesn't start. The switch is on the page Extras of the settings.
- Administrator rights: Cuttlebar never asks for them. When you choose "Run as administrator" for an app, [`crates/platform/src/work.rs`](crates/platform/src/work.rs) passes that on to Windows, which asks you.
- The taskbar: [`crates/shell/src/guard.rs`](crates/shell/src/guard.rs) is the second process that brings the Windows taskbar back if the main one crashes or is ended.

### What virus scanners say

We built 0.5.0 and 0.7.0 from the code in these projects, and there is no malware in either of them.

Version 0.5.0 passed Microsoft's check. Microsoft's scanner had flagged it by mistake, so we sent the file in. The answer was "Not malware", and Microsoft removed the detection. [This is the answer](docs/microsoft.png), with our email address covered. On VirusTotal, [1 of 70 scanners still flags 0.5.0](https://www.virustotal.com/gui/file/a066e442fa70cc3ce33f561f15e12136e9056e40a6d8ad651ec504a505a66cae). That is Bkav Pro. Microsoft's scanner finds nothing in it now.

Version 0.7.0 is the newest one, and Microsoft is still checking it. We sent it in on 29 December 2026. On that day, [2 of 69 scanners flagged it](https://www.virustotal.com/gui/file/09f19ac8553148d08ba28b182b04e09a24e1436475594d376475f594cbcc51fb). Bkav Pro calls the file `W32.Malware.343B4CEA`, which is the word malware with a number and names no known virus. Microsoft calls it `Trojan:Win32/Wacatac.B!ml`, the same name that it first gave 0.5.0. The `!ml` usually means that a machine-learning model made a guess. We think that both are false alarms.

Until Microsoft answers, Windows Defender may delete 0.7.0. It did that on our own PC with 0.4.0 and 0.5.0, before Microsoft cleared them. The name there was `Trojan:Script/Wacatac.B!ml`. The Windows taskbar came back both times. Cuttlebar does some things that malware does too: it listens for the Windows key and Alt+Tab, starts with Windows and downloads its own updates. The file is also new and has no signature yet, so Windows can't tell who made it. We are working on signing it.

Please don't turn off your virus scanner for Cuttlebar. If you would like to wait for Microsoft's answer, take [0.5.0](https://github.com/Karim-Khiami/tidebar-downloads/releases/tag/v0.5.0) for now. It still has the old name Tidebar, and its notice about 0.7.0 can wait until then.

## Build it

You need Windows 11, Rust 1.101 and the C++ build tools of Visual Studio.

```powershell
cargo build --release
cargo test --workspace
target\release\cuttlebar.exe --try
```

The last command shows your own build beside the normal taskbar. Close it with a right click on the bar, or with `cuttlebar.exe --quit`.

| Crate | Job |
| --- | --- |
| `crates/core` | All decisions, with unit tests and without Windows calls |
| `crates/platform` | Everything that talks to Windows |
| `crates/ui` | Paints the bar and its panels |
| `crates/shell` | The program: commands, main loop and guard |

`tools/live_test.py` tests a build with real windows in `--try`. The folder `docs` is the website.

## Licence

[MIT](LICENSE). The licences of the crates inside the program are in [`crates/shell/licences.txt`](crates/shell/licences.txt).
