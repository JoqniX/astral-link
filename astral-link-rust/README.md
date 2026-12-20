# JoqniX • Astral Link v0.2.0

A standalone Windows tray companion written in Rust. It reads local Artemis/Moonlight logs and sends a custom Discord Rich Presence through local asynchronous Windows named pipes. It does not modify Artemis, Apollo, Discord, or any network traffic.

**Source preview:** this project has not yet been compiled or run in Windows. The GitHub Actions workflow performs the build and Rust tests. The detection rules come from the supplied Artemis 0.6.7.0017 session log; the numeric ID 125547773 is provisionally mapped to the user's Desktop. Moonlight and other Artemis releases are best-effort until their logs are tested. 

## Quick install: GitHub Actions (no local compiler)

1. Create a new repository (private is fine), e.g. `astral-link`. Extract the source zip and upload **the contents** of the astral-link-rust folder to the repository root, including the hidden `.github/workflows/windows.yml` directory. Use Git or GitHub Desktop if the web uploader skips hidden directories.
2. Open the repository's **Actions** tab, then **Windows build**. Choose **Run workflow**, or open the run triggered by your push. Wait for the tests and build to finish.
3. In that successful run's **Artifacts** section, download `Astral-Link-Windows-x64` and extract it. The artifact contains the built executable and install files.
4. Exit any previous PowerShell RPC test with Enter or Ctrl+C. Disable the built-in Discord integration in Artemis (if enabled) and turn on Discord desktop's **Activity Privacy → Share your detected activities with others**.
5. Double-click `install.cmd`. No administrator or script execution-policy change is needed. It installs to `%LOCALAPPDATA%\AstralLink` and creates a Startup-folder shortcut. The companion now starts automatically at Windows sign-in, not at system boot.
6. On the PC running BOTH Artemis and Discord desktop, find the star icon in the system tray (possibly under the ^ overflow). Right-click it and select **Test presence (manual)**. Confirm your profile shows the art and text. Then choose **Stop manual test**. Launch Artemis, start your desktop stream, wait a few seconds, disconnect, and verify the presence clears.

The Windows build is not an officially signed binary. Only run code you have reviewed and built/trust; the installer does not disable Windows protection. GitHub Actions builds the executable, but Discord presence must run from the same Windows user session as Discord. Neither a cloud worker nor a traditional service in Session 0 replaces that local agent.

## Alternatively: local Windows build

Install Rust stable from https://rustup.rs/ (default MSVC target) and Microsoft Visual Studio Build Tools with the Desktop development with C++ workload and Windows SDK, if not already installed. Open a new terminal:

```powershell
cargo test
cargo build --release
```

Run from the project folder, or double-click `build.cmd`. Then run `install.cmd`. For portable use, double-click `target\release\astral-link.exe` without installing; it creates its config under LocalAppData.

## Tray controls

- **Pause automatic presence / Resume automatic presence**: clear automatic RPC, keep tracking session state.
- **Test presence (manual)**: force the desktop card, with a new timer, without Artemis. Stop it before testing automatic mode.
- **Edit configuration / Reload configuration**: open JSON, save edits, then reload. An invalid reload retains the last working config. Edits to the Discord app ID restart only the IPC worker.
- **Open diagnostic log**: local status and numeric app IDs, not raw Artemis logs or session secrets. The log rotates at roughly 1 MB.
- **Exit Astral Link**: attempt to explicitly clear RPC, and stop this run. It starts again at next sign-in until uninstalled.

Double-click `uninstall.cmd` after exiting the tray app to remove the executable and startup shortcut. Config/logs are retained at `%LOCALAPPDATA%\AstralLink`.

## Customization

The supplied default Discord app ID is `1584048915018158144`. The artwork keys are `astral_link` and `stream_pc`; the source zip includes both PNGs as backup (they are already configured in Discord). To change the display name, edit it in Discord Developer Portal → General Information. Image keys are configured in `config.json` and the corresponding images must be uploaded in the portal. The local artwork is only the tray icon.

| Setting | Meaning |
|---|---|
| details | Main text on the card |
| default_label | Generic text when the selected Apollo app ID isn't mapped |
| large_image, small_image | Portal asset keys |
| large_text, small_text | Artwork tooltips |
| show_elapsed | Show elapsed session time |
| poll_seconds | 1–30 seconds (default 2) |
| log_directories | Additional directories containing Artemis/Moonlight *.log files |
| process_names | Client executable names, case-insensitive |
| apps | Per-app ID overrides |
| buttons | Optional HTTPS links (0–2); omitted by default |

To add an app: start it from Artemis and look for `Streaming | app ID 12345` in the tray diagnostic log. Add its ID under `apps`:

```json
"apps": {
  "125547773": { "label": "JoqStreamPC-Desktop" },
  "12345": {
    "label": "Steam",
    "details": "Gaming through the Astral Link",
    "small_image": "steam"
  }
}
```

The numeric ID is the Apollo app ID, not a Discord app ID. The sample ID 12345 is fictional; replace it. Upload a matching `steam` image if you use that key. To exclude utilities such as Shut Down, Restart or Lock PC, map their IDs with `"publish": false` and a label; they will not publish a presence. For privacy, unknown app IDs are never automatically sent to Discord. The companion cannot tell which software you're using *inside* a generic remote Desktop session; it can distinguish only the streamed Apollo application.

## How detection works

1. Poll for the Artemis/Moonlight client process and find its latest log, created around or after that process's start time. Search TEMP plus common local app-data directories. A closed client clears session state.
2. Wait for `Launching app with ID:`, then `Starting input stream...`, then either `Setting QuickMenuManager geometry:` or `Recreating renderer for window event:`. This avoids showing RPC just because the dashboard is open. These exact markers were present in the provided log.
3. On termination/quit or stream cleanup markers, clear immediately on the next poll. If Artemis crashes, the process check clears as well.
4. Connect to Discord IPC 0–9, send handshake and SET_ACTIVITY, wait for acknowledged replies and respond to pings. Reconnect if Discord restarts and retain the session timer. No account tokens, credentials, or bot required.
5. If a stream is already active when Astral Link starts, the most recent log is replayed (up to 8 MiB); timestamp is estimated from log creation time + relative log time. If the log was truncated or markers are absent, it fails closed. The helper assumes one streaming client/session; simultaneous instances aren't supported.

Future Artemis changes only require adjustments if it changes its process name, log format or location. No Artemis rebuilds. If automatic detection fails, send the diagnostic log and sanitized launch/disconnect lines. The log can contain network addresses and credentials; do not share a full unsanitized log publicly. If it says `Client open; waiting for a current log`, locate the log via:

```powershell
Get-ChildItem $env:TEMP -File | Where-Object Name -match 'artemis|moonlight' |
  Select-Object Name,FullName,LastWriteTime
```

Then add the directory (not the file) in `log_directories`; Windows paths in JSON should use forward slashes or doubled backslashes. Reload.

## Updates and limitations

- Source only; no verified Windows executable bundled in this initial zip. Build using GitHub Actions or your PC. This is an initial implementation, not a production-tested release.
- GitHub Actions runs tests and builds on push / manual dispatch. It doesn't deploy updates to your PC; install a newly built artifact using install.cmd after exiting the tray app. Existing config is preserved. New config fields may require merging the new sample on future releases.
- If another Discord application/game overrides the activity, Discord decides what to display. The companion will not suppress other applications or use account tokens. Discord may hide your own optional buttons from your profile preview.
- If Discord is closed or activity sharing is disabled, the presence cannot appear. RPC errors are available in the tray.
- No remote transmission besides the configured presence via Discord's local IPC; no tracking, telemetry, public log uploads, background bot, or system-level service.
