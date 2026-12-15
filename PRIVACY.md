# BAAS Tauri privacy policy

[简体中文](PRIVACY_zh.md) · Last updated December 15, 2026

This policy covers Kiramei’s BAAS Tauri, including the Windows 0.0.9 release, the other desktop and Android clients, and the WebUI. It describes how the client works with the [BAAS backend](https://github.com/pur1fying/blue_archive_auto_script). Available features depend on your platform and backend version.

**Where your data goes depends on where you run the backend.** In a local installation, the client and backend process your profiles and tasks on your machine. With a remote WebUI, the server processes and stores that data. Its operator and other people with access to that service may be able to view profiles, logs and device screens or operate the device. Use only a server you trust.

The standard client does not automatically upload your profiles, logs, screen or clipboard to the project maintainers for analytics or support. Setup and update checks can contact external services even before you run a task.

In version 0.0.9, open **Settings** wherever the steps below refer to **Preferences**.

## What the app uses and saves

- **Profiles and tasks.** The client exchanges profile names, account labels, game server, emulator paths and instance numbers, device addresses or serial numbers, schedules, task options, game progress and resource counts with the backend. The backend saves profile files under `config/` so it can resume work. Edits can save automatically. An imported profile can contain credentials and enabled notification settings.
- **Preferences and history.** The client keeps settings such as language, shortcuts, background images, installation paths and update sources in app storage or browser storage. It can cache client release notes and backend commit history to show version changes. Desktop settings include `.app_storage.json` in app data or beside the portable executable.
- **Diagnostics.** Task, setup and system logs help you trace actions and failures. They can include timestamps, profile names, paths, device details, recognized text, versions, errors and occasionally secrets. The client displays logs from the backend. Native system logs are stored in the app log directory and the backend writes its own logs under `config/logs/`.

## Keys, sessions and security

The WebUI uses a BAAS Key to authenticate to your backend. The backend stores a salted Argon2id verifier and records for remembered logins. After sign-in the browser can receive an HttpOnly `baas_remember` cookie. The standard backend’s default session lifetime is 12 hours and a remembered login can last 180 days. The operator can change the latter. **Preferences → General → Login / Key → Reset Key** invalidates existing sessions and remembered logins on supported backends while keeping profiles.

Native clients can save a generated backend credential for automatic login. Profile files, setup files, exports and backups can contain readable tokens, webhook URLs or other secrets. Restrict access to these files and use device encryption. If a credential is exposed, replace it at the service that issued it.

The WebUI uses an authenticated, encrypted WebSocket control channel. Preview encryption is a separate setting. Keep it enabled and use HTTPS for remote WebUI access to protect page delivery and cookies. Restrict network access to the backend and device connections.

## Screens, device control and clipboard

When you run automation, including scheduled or auto-started tasks, the backend captures images of the selected device, game window or desktop for recognition and sends input to it. Text recognition normally runs on the backend host. A capture can include account details, other windows or notifications. Android’s local control uses permissions you grant through Shizuku.

Remote preview streams frames through the backend to the viewing client. Controls can send taps, keystrokes and text to the device. **Set Clipboard** sends the entered text to the device. **Get Clipboard** retrieves device text and may overwrite the viewing computer’s clipboard. Copy and paste also use the system clipboard where permitted. You can save a frame as a PNG.

Use only devices you have permission to control. To stop capture, turn off the preview itself and stop automation separately. Disable scheduled starts, disconnect the device or revoke device permissions as needed. Closing the enlarged viewer alone can leave the preview running.

## Data sharing and consent

You can run standard tasks without enabling remote preview, third-party notifications or external plugins. Before sharing someone else’s data, obtain their consent. Review imported profiles before starting tasks because saved settings can take effect automatically.

- **Downloads and updates.** Setup, automatic or manual updates, source tests and history views can contact GitHub, CNB, GitCode, package registries such as PyPI, mirrors and proxies. These services receive the connecting IP address and request details such as the requested file, platform, version, channel or commit. Review automatic updates and sources in **Preferences → Updates**. If you use MirrorChyan, verification and authorized downloads send your CDK to MirrorChyan. Version 0.0.9 can store it in `setup.toml`. Newer native clients can migrate it to a local `mirrorc.key` file.
- **Optional notifications.** In **Configuration → Push**, you choose destinations and enable completion or error alerts. These triggers are off for new default profiles. The backend sends a status message or error text to each configured destination, which can include Feishu, WeCom, Telegram, ServerChan, a custom JSON webhook or, on supported versions, Gotify. Providers and any custom API server process the delivery credentials and destination identifiers they need, such as a bot token and chat ID. A configured proxy can also handle traffic. Recipients can read and retain messages. To withdraw permission for future sends, turn off both triggers and clear the destinations and credentials in each profile.
- **External plugins.** Installing a ZIP transfers it to the backend. External Python code requires trust for each profile and runs with the backend user’s permissions. It can read files, interact with devices or send data to its own services. Review the source before granting trust. Stop active jobs and disable the plugin in each profile to stop future use. Uninstalling a package affects all profiles on that backend.
- **Exports and support.** A profile ZIP can include every file in the profile directory. Logs, screenshots and exports you share go to the recipients you choose. GitHub issues are public. Remove credentials and identifying details before sharing anything.

## Retention and deletion

1. **Profiles and settings** remain until changed or removed. Stop tasks before deleting a profile. Deleting it leaves the game account intact. To remove the last profile and all backend data, stop the service and remove its dedicated data directory or Docker volume if you own it. Uninstalling the client alone can leave the backend in place.
2. **Logs and history** can remain until cleared, rotated or replaced. In 0.0.9 the native system log rotates at about 10 MiB and keeps up to five backups. Use **Preferences → Logs → System logs → Clear logs** for the available system logs. In the WebUI this clears the tab’s logs. Server logs must be cleared on the host.
3. **Local copies** can remain in app data, portable files, caches, browser site data, clipboard history, downloaded ZIPs, saved images and backups. Clear these separately. Clearing site data removes that browser’s remembered login. Reset the Key to revoke other sessions.
4. **Remote copies** follow the server operator’s, plugin’s or provider’s retention practices. Disabling delivery cannot recall messages already sent. Contact the relevant operator or recipient to request deletion of their copies.

For questions about this policy, contact Kiramei through [BAAS Tauri issues](https://github.com/Kiramei/baas-tauri/issues) without including personal data or secrets. Changes to this policy will appear here with a revised date.
