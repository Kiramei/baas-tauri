## 0.0.16

> Keep background tasks running in lightweight mode and review lesson area changes before spending tickets.

- On desktop, enter lightweight mode from the tray or set a delay after hiding the window. Reopening the window reconnects to the running backend.
- Install the optional BA appearance pack from Plugins or a local ZIP. You can enable the banner, category thumbnails and resource icons separately.
- Review lesson areas after a catalog change. Matching areas keep their counts and tier preferences. New areas start at zero. Confirm the plan to resume lessons and ticket purchases.
- Total Assault now shows season status, three play modes, ticket reservations and how to handle an unfinished battle. If automatic stage takeover fails, you can start an event task manually.
- On Android, Global profiles can select the game's text language for OCR. Update the script backend to use the new settings.
- In-place updates protect local profiles and backend files. Desktop fixes also cover search highlighting, macOS Git and ADB discovery, native context menus, Unix process cleanup and Linux AppImage tray crashes.

## 0.0.15

> Review shop changes before purchases resume, and trace startup problems with a log for each launch.

- When the shop catalog changes, check your saved selections and confirm the list before automatic purchases resume. New items start unchecked.
- The client gives the backend more time to start and cleans up processes left behind by failed or cancelled launches. Desktop and Android retain logs for the last ten launches.
- Windows can stop the backend before an update even if PowerShell fails to load its modules.
- macOS restores native paste, cut and select-all shortcuts and fixes notification permissions. Linux AppImages include the missing menu libraries.
- Android fixes native screen capture initialization and task startup with older OpenCV versions. The startup screen tracks backend setup and APK checks separately. The APK now bundles the Android adapter from the script repository. Game scripts update independently.

## 0.0.14.post2

> More reliable Windows script updates and Android startup.

- Windows can now discard a stale backend PID when it can verify that the original process has exited or the PID has been reused. If ownership remains uncertain, the update stops and explains why.
- Android uses a separate local port so desktop uiautomator2 screenshots can continue on port 7912. The embedded backend picks up the new port when the Android interface restarts.
- Fixed OCR startup with newer script backends on Android. If initialization fails, the app preserves the original error.

## 0.0.14.post1

> Stage and story tasks now share one place in Plugins.

- Open **Plugins → Auto push** for normal and hard missions, stories, Event Recap and current events. Changes save automatically. Auto push loads existing profile settings on first use and keeps previously saved plugin settings.
- Find **Restore original artwork** in Plugins. The duplicate Stage and Other sections have been removed from Configuration.
- On desktop, select plugins below the profile list and use the power button beside each supported plugin to enable or disable it. Team selection, equipment requests and inventory item sizes now take up less space.
- Dragging Home sections no longer opens profile import. The Reload button now matches adjacent controls, and the Cafe advanced settings align with the other options.

## 0.0.14

> Gotify notifications, past event stories, and more reliable desktop updates.

- On desktop, WebUI and Android, open **Configuration → Push** to receive errors, completion notifications, or both via Gotify. Enter the server base URL and an application token. Update the script backend first if the fields are disabled.
- Run **Event Recap** for past events separately from the current event's story. This task requires a compatible backend.
- Crafting now accepts 1–999 attempts instead of 1–10. Available materials and slots still limit how many crafts can run.
- Switching profiles brings the latest log entries into view and follows new entries. Closing the desktop window now honors the tray preference.
- Desktop script updates verify that the managed backend has stopped before replacing files. Local Git reset failures now show the underlying error instead of switching mirrors unnecessarily.

## 0.0.13

> Desktop startup and script updates, Android landscape controls, and configuration improvements.

- Desktop setup can check for and install client updates before the backend is ready. Setup keeps the full log when it fails and allows users to proceed while optional MirrorChyan credentials are being checked.
- New desktop installations default to WebSocket. The desktop starts profiles marked for autostart after connecting to the backend.
- Desktop script update checks and installs use the same source. The selected source persists across backend restarts, and an older mirror revision triggers no update. Idle updates keep the window in the background.
- Android landscape mode adds start and stop controls for the selected profile.
- Auto push lets users choose normal or hard stages in the execution panel after updating the backend. Saved stages provide the initial values for each run.
- The interface shows Final Restriction Release season status, clarifies combat settings and scheduler names, accepts custom student names for cafe invitations, and adds a copy button to Home logs.

## 0.0.12.post1

> Android 17 background controls, installer documentation, and client release mirroring.

- Restored automated taps and fullscreen touch controls on Android 17 devices that expose `InputManagerGlobal`. Systems without the newer interface fall back to the legacy input API.
- Updated the documentation with macOS Gatekeeper screenshots, migrated guides and redirects for their old links, and revised the Final Restriction Release guide.
- The upstream mirror marks the current stable client release as Latest. Backfills leave the current Latest release in place.
- macOS packaging accepts Finder layouts that omit hidden icon positions and still verifies the background image and signed application.
- This release also includes the refreshed macOS installer layout and previously merged fixes to backend updates and source diagnostics in Docker WebUI.

## 0.0.11.post1

> Keep desktop setup available when a legacy migration directory cannot be accessed.

### Fixes

- Both desktop UIs use the platform's per-user application data directory to share migration snapshots.
- Desktop setup continues without migration when the snapshot or old installation cannot be accessed. If a migration fails after it starts, return to setup to choose another installation folder.
- The installer checks the legacy directory before starting an in-place installation and saves the new install path after the backend is ready.

## 0.0.11

> Desktop migration and interaction fixes.

### New Features

- Desktop setup can import a handoff exported by the legacy PyQt UI. It uses the existing backend directory and restores language, theme, and all profile folders before launching the backend.
- During migration, the installer uses the saved MirrorChyan credential and falls back to Git if MirrorChyan rejects it. The configuration snapshot remains available for retry if installation fails.

### Fixes

- Restored desktop context menus and text-editing clipboard actions. Android retains touch text selection.
- Fixed macOS tray interactions after using the menu and restored hidden windows from the Dock.
- Kept page overscroll contained while allowing individual panels to scroll.

### Upgrade Notes

- The in-place migration prompt requires a handoff exported by a compatible legacy PyQt build.
- Linux downloads include signed AppImages for x64 and ARM64, alongside the DEB and RPM installers.

## 0.0.10

> Android updates, stable backend defaults, local MirrorChyan credentials, and platform-specific client improvements.

### New Features

1. Added Android client update downloads with signed APK verification and handoff to the system installer.
2. Added native MirrorChyan CDK verification and device-local credential storage for desktop and Android. Stable backend packages are checked against SHA-256 before application.
3. Added a dedicated profile import pane with ZIP import and batch folder import, Android system folder selection and per-item results. Imports accept `default_config`, preserve existing profiles by allocating unique names, and assign fresh profile IDs.
4. Moved macOS application actions into the native system menu bar, with synchronized shortcuts, action availability and standard window actions.
5. Added a persistent, soft coral failure indicator beside affected profiles. A new run clears it; normal stops and historical error logs do not create a failure.
6. Added a BACursors preference above BAComet in desktop and WebUI appearance settings, enabled by default.
7. Added a Reload button in Preferences → General across desktop, Android and WebUI, with translated search entries. Reload rebuilds the interface without restarting the backend.

### Improvements

1. New backend installations default to Stable across desktop, Android, WebUI/Docker and BAASX. Existing installations keep their saved channel; Development remains selectable.
2. Moved Android backend update checking, OCR/model verification and shared-resource preparation into startup, with explicit retry or verified-local continuation before any update has begun.
3. Improved Android game package detection, virtual-display ownership and restart handling, including Global Teen and ONE store variants. Home retains the upper-right preview state while hiding the separate device-launch action.
4. Separated frontend, native backend, platform adapters, BAASX and documentation CI. README-only changes use lightweight documentation checks.
5. Prepared six-target BAASX distributions and optional platform npm runtime packages. This release used the scoped npm entry `@kiramei/baasx`. The native helper is now `baasx-runtime`, with legacy-name compatibility.
6. Gave the wide-screen plugin list and settings pane independent scrolling.
7. Grouped desktop run notifications and improved failure reporting, replacement and expiry. Android Home action messages use the selected profile's log; its compact profile strip omits add/ellipsis controls and their unused space while retaining queue inspection and native log copying.
8. Renamed global client Settings to **Preferences** across desktop, Android and WebUI, including navigation, search and menu shortcuts.
9. Added optional installer-only mirroring to the upstream repository as `tauri-<version>` prereleases, with explicit platform filenames, SHA-256 verification and resumable transfer. Windows portable files, updater archives and signatures are excluded; upstream Latest is unchanged.
10. Added client installer uploads and release-note synchronization for MirrorChyan's `baas-tauri` resource: standard Windows installers, macOS DMGs, Linux DEBs and Android ARM64 APKs.
11. Disabled app context menus across Android pages while preserving native text selection/copy and explicit action menus. Removed Inspect and Reload from app context menus on every platform; Reload is available in General preferences.

### Fixes

1. Avoided relaunching an active Android game when Home reconnects, and coordinated display cleanup before restart.
2. Kept Windows portable installations portable during client updates, with verified payloads, transactional file replacement and recovery before the updated UI acknowledges startup.
3. Isolated invalid Android profiles from shared initialization and preserved the original error, avoiding misleading OCR-failure reports.
4. Restored managed UV cache cleanup after successful dependency installation, including unchanged-requirements startup. Installed environments, custom Python installations and external/shared caches are preserved.
5. Corrected signed update feed selection for the matching OS, architecture and Linux package format.
6. Kept MirrorChyan credentials out of synchronized frontend configuration and sanitized credential-bearing download diagnostics.
7. Prevented Android log viewing from opening the keyboard; completed missing translations across all seven interface languages and added UI-literal and interpolation checks.
8. Corrected BAASX packaging, Windows archive handling, runtime compatibility and native release version alignment; moved Renovate to the repository root.
9. Fixed Android virtual-display focus recovery and temporary focus-surface cleanup, addressing stalled preview frames after interface interactions. The Home task queue can remain open while the preview advances.
10. Kept waiting, black-frame, stalled-frame and error messages in the preview's corner badge without covering the game image. The badge opens native controls; closing remains in the action menu or system Back path.
11. Prevented configuration-dropdown overflow indicators from resizing the list or snapping the focused item back during touch scrolling. Up/down indicators, keyboard selection and mouse hover scrolling remain available.

### Upgrade Notes

- Export important profiles before upgrading. Existing backend installations keep their saved channel.
- Android APK installation requires system confirmation and may require permission to install packages. Background game capture and execution still depend on device support; a live preview alone does not establish successful task execution.
- Scoped physical-device checks used Android 12 ARM64 debug candidates and covered startup, local OCR, the existing `restart` task, preview focus/frame progress and interface return/cleanup. They do not establish full daily-task completion, every gesture, other devices or long-running reliability.
- Enter a personal MirrorChyan CDK on each device. Do not include credentials in screenshots or exported configuration.
- For current npm installations, use `baasx-cli` (BAASX 0.1.8 and later).
- Linux ARM64, Intel macOS and Windows ARM64 BAASX support remote connections and demo mode. Local OCR prebuilds currently cover Linux x64, Apple Silicon macOS and Windows x64.
- Winget publication remains disabled for 0.x releases.

## 0.0.9.post1

> Stable maintenance release focused on Android first-run setup, plugin execution, and release version handling.

### Improvements

1. Added Android first-run update channel selection and more resilient backend installation, with clearer installation progress and startup logs.
2. Improved profile initialization, configuration navigation, plugin settings, and localization across the client.
3. Standardized public release versions and native package version ordering across Android, Windows, macOS, and updater feeds.

### Fixes

1. Restored Android first-run installation and native plugin execution, including backend download and Git installation recovery.
2. Improved Android backend lifecycle handling, profile templates, and startup diagnostics.
3. Added regression coverage for installation, version ordering, release workflows, and profile initialization.

### Upgrade Notes

- This is a stable post release. Back up important profiles before upgrading.
- Android retains the existing release signing identity.
- Winget publication is skipped for 0.x releases.

## v0.0.9

> Stable release with cross-platform plugins, authenticated WebUI operations, backend and client history, expanded configuration coverage, native desktop transports, and a substantially upgraded Android client.

### New Features

1. **Cross-platform plugin workspace**
   Added a shared plugin manager for desktop, Android, and WebUI with declarative interfaces, trusted external ZIP installation, per-profile enablement and settings, disposable Android worker processes, and five built-in tools: AP hoarding, automatic stage progression, equipment planning, the inventory search-board calculator, and Home editing.

2. **Authenticated WebUI operation**
   Added browser login, authenticated Key reset, hardened Docker startup, and consistent client terminology. Resetting the Key invalidates existing browser sessions while preserving profiles.

3. **Release and backend history**
   Added backend commit history across desktop, Android, and WebUI, plus client release history in Help. The bundled history is refreshed during release builds.

4. **Expanded gameplay and notification settings**
   Added Arena rank-1 stopping, simple-mode stage exploration and story episodes, Cafe interaction delay, and Feishu, WeCom, and Telegram notification options. Controls remain disabled when the connected backend does not expose the corresponding field.

5. **Native platform capabilities**
   Added Windows desktop capture and control defaults for new PC profiles, macOS shared-memory transport, Linux native window controls, and corrected Linux rendering. Existing WebSocket and named-pipe transports remain available.

6. **Android runtime and manual control**
   Added same-session native fullscreen manual control, automation-priority input, native TextureView preview with shared virtual-display capture, virtual-display lifecycle recovery, compute-plugin workers, clearer run/update controls, and mobile navigation and configuration coverage.

### Improvements

1. Refined desktop and Android configuration, scheduling, settings, profile navigation, update history, logs, and responsive layouts.
2. Improved updater safety with streamed UV output, idle backend updates, scheduler state recovery, stale-mirror rejection, CNB source support, and removal of the obsolete `baas-cdn` source.
3. Expanded bilingual user and API documentation, repaired portable search indexing, replaced showcase media with reviewed dark WebP images, and removed obsolete process reports while retaining reusable validation fixtures.
4. Added broader frontend, browser, native transport, Android worker, documentation export, and cross-platform build coverage.

### Fixes

1. Fixed Linux focus, native IPC, rendering, and window chrome behavior, and added macOS shared-memory compatibility.
2. Fixed Android startup and backend lifecycle races, virtual-display focus and orientation, short-tap input, OCR ABI selection, preview buffer accounting, system-bar layout, and upgrade-time service replacement.
3. Fixed WebUI authentication recovery, Docker runtime handling, backend Key reset, and login terminology.
4. Fixed desktop scheduler, configuration, settings, transport recovery, profile initialization, and localization regressions.
5. Removed stale CDN update paths from desktop, Android, WebUI, and Docker flows.

### Upgrade Notes

- Export important profiles before upgrading.
- Plugins and newly added script fields require a compatible backend; unavailable fields remain disabled on older backends.
- External plugin ZIPs execute code and require explicit trust for each profile.
- Android support varies by device and automation task; consult the Android guide for the current validation boundaries.
- Pull the new WebUI Docker image to update both the interface and its runtime dependencies.
- Android continues using the existing release signing identity.
- This is a stable release: updater manifests, stable Docker images, CNB release synchronization, and Winget submission are enabled after successful artifact publication.

## v0.0.8-rc

> Release candidate for changes since v0.0.7, focused on editable scheduling, configuration coverage, resilient downloads, and startup/UI stability.

### New Features

1. **Editable scheduler workflow**
   Added a graph editor alongside the existing task list, with separate prerequisite and post-task connections, cycle validation, task enable/time controls, search, zoom, minimap, automatic layout, and per-backend/account layout persistence. The graph edits existing scheduler data; it is not a separate execution engine.

2. **Minimize to tray**
   Added a persisted desktop preference and tray show/hide/toggle/exit actions. Normal window behavior remains available if tray initialization fails.

3. **Expanded gameplay configuration**
   Added unrestricted decisive battle formation settings, including copying a cleared formation and its unavailable-student/refresh limits. Friend cleanup now supports level, inactivity, and last total-assault rank filters alongside the existing whitelist.

4. **Windows shared-memory transport**
   Added a bounded, ordered shared-memory adapter for local task updates, logs, and remote display. Existing WebSocket and named-pipe modes remain available. Shared memory requires a backend that supports `--shm-name`; startup checks report an incompatible backend explicitly.

5. **Desktop navigation and appearance**
   Added a custom title bar with back/forward navigation, an expandable profile drawer, consistent menus and tooltips, a permanent About entry, and responsive task and log layouts. Original UI fonts, monospace logs, cursor shapes, and the color application logo are preserved.

### Improvements

1. **Multi-source download recovery**
   Unified source failover and persisted source selection across repository and runtime downloads, including Android updater paths, to recover from unavailable mirrors.

2. **Faster backend startup**
   Reduced WebSocket and native pipe readiness delays and improved backend connection handoff.

3. **Documentation and maintenance**
   Expanded Android guidance, release history, and migrated gameplay documentation. Consolidated GitHub workflows, updated default-branch references to main, and simplified updater orchestration and unused dependencies.

### Fixes

1. Kept loading indicators active and configuration cards visible in low-performance mode.
2. Preserved the log viewer across page switches and reduced log scrolling jitter.
3. Preserved array types and immutable snapshots when applying scheduler resource patches, without dropping unrelated task fields.
4. Extended localization and regression coverage for the new configuration and scheduler controls.
5. Displayed five bounty regions for JP profiles and three for CN/Global profiles. Existing JP counts retain their values and gain two zero-valued draft entries; saving continues to use the backend's CSV format.
6. Removed the obsolete detached Wiki window, duplicate display and installer code, and development-only frame diagnostics. Documentation links now open in the system browser.

### Release Notes

- This is a prerelease for validation, not the stable 0.0.8 release.
- Includes Windows, macOS, Linux, Android arm64 APK, and WebUI Docker builds.
- Android continues using the existing release signing identity.
- Gameplay options require a backend that implements the corresponding configuration fields.
- Existing scheduler task data remains authoritative; graph layout is UI-only.
- Stable updater manifests and Winget publication remain disabled for this RC under the existing release policy.
- The WebUI Docker workflow validates the RC build without publishing registry images.
