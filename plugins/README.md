<div align="center">

# Patina Plugins

Extend Patina with the time management tools you need

English · [简体中文](README.zh-CN.md) · [Back to Patina](../README.md)

</div>

## Plugin Market

Patina comes with no plugins installed. You can install the ones you need.

- **No plugins installed.** Open “Plugins” and select “Browse plugin market”.
- **Plugins already installed.** Select the store icon in the upper-right corner to open “Plugin management”, then select “Browse” next to “Plugin market”.

### Official Plugins

| Plugin | Features | Price |
|---|---|---|
| Reminder | Schedule one-time or recurring reminders and get alerts when you reach a daily usage limit for an app, category, or website. | Free |
| Focus | Use Pomodoro or Free focus mode and review focus sessions and breaks by task. | Free |

You can currently use both official plugins without signing in.

Starting with Reminder 0.5.3, resuming an individual recurring reminder skips missed occurrences and keeps the original schedule. A one-time reminder keeps its scheduled time if it is still in the future. An overdue reminder goes off one minute after you resume it.

## Installation and Management

- **First install.** Open a plugin card in the market and select “Install”. Review the publisher, source, version, and full list of requested permissions, then select “Install” to confirm.
- **Update an official plugin.** In “Plugin management”, select “Update” next to the plugin. Check the current and target versions and read the release notes. A repair shows just one version number. The dialog lists only new permissions and permissions the plugin no longer needs. If permissions are unchanged, neither section appears. Select “Update now” to confirm.
- **Switch plugins.** When several plugins are enabled, use the dropdown at the top of the “Plugins” page to switch between them.
- **Enable or disable.** Use the switch in “Plugin management” to turn a plugin on or off. Disabling a plugin stops its timers and notifications but keeps its data. An active focus session pauses. Reminder schedules resume when you enable the plugin again.
- **Uninstall.** In “Plugin management”, select “More actions → Uninstall”. Uninstalling a plugin deletes its data on this device.

If a plugin is busy, wait for the focus session to end or respond to pending reminders, then try again. Updating a plugin or upgrading Patina preserves the plugin’s enabled or disabled state and its data. Removing a plugin from the market also leaves installed copies and their data intact.

### Checking for Updates

- **Automatic checks.** When you open the “Plugin market”, Patina checks for updates in the background unless the last successful check was less than five minutes ago.
- **Manual checks.** In “Plugin management”, select “Check updates” to refresh the catalog immediately. The check itself won’t download a plugin package or open the update dialog.

If the check fails, you can still browse previously loaded listings and use installed plugins. If the market is empty, select “Retry”. Both manual checks and retries work within the five-minute interval.

## Permissions and Data

- **Current permissions.** A plugin keeps its existing permissions when the update dialog shows no changes. To see the installed version’s permissions, go to “Plugin management” and select “More actions → View details”.
- **Confirmation.** Patina checks online that the version is still listed and waits for your confirmation before installing or updating. If you’re offline, the listing changes, or the confirmation expires, reconnect, select an available version, and review the new dialog before confirming.
- **Data isolation.** Each plugin manages its own tasks and records and cannot access other plugins’ task data.
- **Privacy.** You can browse the plugin market without signing in. Patina does not upload your list of installed plugins, activity records, or task details while you browse.

For details, see [Installation and authorization](../docs/architecture.md#安装与授权) (in Chinese).

## Feedback

Report problems or suggest improvements through [GitHub Issues](https://github.com/Ceceliaee/patina/issues/new/choose) or the [Patina QQ channel](../README.md#feedback).
