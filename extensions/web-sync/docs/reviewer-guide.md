# Patina Web Sync reviewer guide

For the 0.2.2 candidate, use [Patina 2.1.6](https://github.com/Ceceliaee/patina/releases/tag/v2.1.6). On 2026-12-13 we checked pairing, automatic updates and manual sync with Chrome for Testing 147.0.7727.15 and the Windows x64 app from that release. The test used a separate profile and a loopback relay with synthetic pages. It did not establish support for earlier desktop releases or verify other browsers.

Use the package supplied for review. This guide covers the build with an explicit **Save** button and popup-only manual sync. The [public 0.2.1 packages](store-releases/0.2.1.md) predate this flow. In 0.2.1, disable or uninstall the extension to stop requests. Record the package version, browser, desktop version and installation source so that the result can be reproduced.

## Install in a test profile

1. On Windows 10 or 11, install the free [Patina desktop app](https://github.com/Ceceliaee/patina/releases/latest). Choose x64 for Intel or AMD, or ARM64 for ARM. Confirm the desktop version specified for the submission. A development checkout alone cannot establish compatibility with a public desktop version.
2. Open Patina and enable **Web Sync** in Settings. Keep recording active. Use named recording for the browser and `example.com` so the URL export can be checked.
3. Open a fresh browser profile. In Chrome or Edge, extract the submitted Chromium zip, enable Developer mode in the browser's Extensions page and choose **Load unpacked**. Select the folder containing `manifest.json`. In Firefox 142 or later, use the package supplied by AMO. For a temporary test of the unsigned source build, select **This Firefox** → **Load Temporary Add-on** in `about:debugging` and choose the extracted `manifest.json`. Temporary installations disappear on restart.
4. Open the extension options. Select English from the language menu if needed. The initial language is Simplified Chinese.

The [extension source](../README.md) and [privacy policy](../PRIVACY.md) describe the browser companion. It requires no account, developer login, subscription or remote service. Keep credentials and private data out of screenshots and reports.

## Pair the extension

1. Copy the port and token from Patina Settings on this computer. Use them only with this local Patina instance.
2. Enter one field, pause, then enter the other. Select **Save** or press Enter. Confirm **Settings saved**, reopen options and check the port and masked token.
3. Confirm no request was sent while the options page was active in this fresh profile. Saving stores both fields together. The options page has no manual sync button and never tests the connection with a background tab or a fabricated page.

## Automatic Sync

1. In a normal browser window, open `https://example.com/?review=test#full-url`.
2. Switch to another normal tab and back, or move focus away from and back to the browser window.
3. Wait briefly for the automatic sync event. Check the local request as described under [Network Verification](#network-verification).
4. Open the extension popup.
5. Check the Patina activity view.

### What to check

- Check the popup using the [response table](#response-checks). Keep the window in front if Patina has not yet detected the active browser.
- Patina shows local website context for `example.com` when recording is active for this browser and page.
- The extension sends the complete URL `https://example.com/?review=test#full-url`, available page title and website icon information, and `incognito: false`.
- A Patina data export that includes the `url` / “URL 地址” field contains that complete URL, including its query and fragment.
- The extension does not send tab ID, window ID, capture timestamp, or event reason.

Automatic checks run on startup, active tab or page changes, window focus changes, changes to the saved pair and a scheduled 30-second refresh. With anonymous tracking enabled, the same page data reaches local Patina, but the anonymous time record omits the URL, title, icon and client identifier.

## Manual Sync

1. Keep `https://example.com/` active in a normal window.
2. Open the popup.
3. Select **Sync current page**.

Verify the request uses the same local-only payload and privacy checks. The popup uses only the active regular tab in the focused window.

In Chrome, open the popup from the extensions menu, then pin the extension and repeat from the toolbar. Both routes should show the active page and allow manual sync. Switch to a second window and confirm that the popup follows its active tab.

### Response checks

The table applies only to a regular page with a successful HTTP status and a JSON object containing `ok: true` without `enabled: false`.

| Patina response | Expected popup status |
| --- | --- |
| `changed: true` | **Synced** |
| `changed: false` with `reason: "foreground-browser-mismatch"` | **No matching foreground browser** |
| Other accepted responses, including repeated reports with no change | **Connected** |

For `changed: false`, the extension may check the active tab again once after one second. A stop notification never produces a **Synced** result.

## Network Verification

Inspect the extension background process in the browser’s developer tools. Filter its network log for `web-activity`. Keep the test page in the foreground during verification. Both page reports and stops use the following local request.

```http
POST http://127.0.0.1:<port>/web-activity
Authorization: Bearer <token generated by local Patina>
Content-Type: application/json
```

`localhost` may be used instead of `127.0.0.1`. No remote destination is permitted by the manifests or content security policy.

If your test harness simulates responses with a dummy token, include these negative checks.

- A plain `2xx` response without valid JSON must not show as synced.
- A JSON response without `ok: true` must not show as synced.
- `{ "ok": false }`, a failed HTTP status, or an unreachable port must not show as synced.

## Privacy and Failure Checks

### Private and browser-internal pages

1. Use a second fresh profile paired as above, before syncing any ordinary webpage. Allow the extension in private windows for this test if the browser requires it.
2. Open `https://example.com/` in a private window and inspect the popup. It hides the title and domain and indicates private browsing. Repeat on the browser's own extensions management page in a regular window. Manual sync is unavailable on both pages.
3. Confirm no Web Sync request occurs when there is no prior page to stop. The extension skips private pages before resolving icons or constructing page reports.
4. Sync a regular page first, then switch to a private or internal page. Also test closing the last regular tab and moving focus away from the browser.

### What a stop can do

- The only eligible Web Sync request while no regular page is active is a stop notification with `protocolVersion: 1`, `url: "about:blank"` and `incognito: false`, plus technical fields where permitted. It contains no actual page URL, title, icon or stop reason. Neither the private page nor `about:blank` creates a webpage record.
- A local pending flag lets the extension retry an undelivered stop after a background restart. An acknowledgement clears the flag. Patina checks the source separately before ending an active record. Close the second test profile and resume testing in the first profile.

### Changing or removing the saved pair

1. Change the port and token in either order. Change the UI language or wait for a status update. Verify the draft survives. Close options without saving, then reopen it. The previous pair should still be in effect.
2. Clear either field and save. Confirm **Disconnected**, reopen options and verify both fields are empty. Return to a regular tab and wait through at least one scheduled 30-second refresh. There should be no new Web Sync requests. A request already sent may still arrive.
3. Restore the original pair and repeat with the other field. Changing or removing a pair must discard pending stops from that pair. Restore both fields before the next test.

### Invalid Token

1. With Web Sync enabled in Patina, keep the correct local port. Replace the token with `invalid-review-token`, save and return to the regular test page.
2. Look for HTTP `401` in the background network log. The extension handles `403` the same way. Open options and check for **The Token is invalid. Copy it again from Patina Settings.** The error must survive entering settings, changing language and processing a stop.
3. Copy the correct token from Patina Settings, save and return to the same regular page. Verify an accepted response and check that the error clears.

### Wrong Port

Try saving port `65536`. The input error should leave the previous settings in effect. To test an unreachable port, use a confirmed unused local port and `invalid-review-token`, save and return to the test page. Expect a connection error. Restore the original settings.

### Web Sync Disabled in Patina

Disable Web Sync in Patina while the extension remains configured.

Return to a regular page. An explicit disabled response should show that Web Sync is off. If Patina has stopped listening, expect a connection error. Re-enable Web Sync to continue.

## Firefox 142+ Data Consent

Firefox requires the following built-in data categories.

- `authenticationInfo`: the local Patina bearer token.
- `browsingActivity`: the active page's complete URL.
- `searchTerms`: URL query strings can contain search terms. The extension preserves the full query for local URL export.
- `websiteContent`: the page title and website icon information.

Firefox declares `technicalAndInteraction` as optional. Test both permission states.

1. Install the extension on Firefox 142 or later and review the built-in data consent information.
2. Decline or remove optional technical and interaction data access in **Permissions and Data**.
3. Repeat Automatic Sync and the transition from a regular page to an internal page.

Core website sync remains available. Both page reports and stop notifications omit `browserClientId`, `browserKind` and `extensionVersion`. Without a matching source, a stop may leave the earlier page counting until another eligible observation, the end of the foreground session or the 45-second expiry measured from receipt of the last page report, whichever comes first.

Grant optional technical and interaction data access. Repeat both checks. The three local diagnostic fields can now appear on both kinds of requests.

The extension does not display a duplicate custom consent page.

## Browser Differences

- Chrome and Edge use the `favicon` permission to read the browser's local favicon cache. This avoids fetching a website icon from a remote server.
- Firefox does not request Chromium's `favicon` permission and uses active-tab icon metadata supplied by Firefox.
- Chrome and Edge use the same Chromium-family package.

## Language checks

Choose Simplified Chinese, English, Russian and Spanish in options. Confirm the popup and options follow this choice and retain the saved connection. The browser uses its own locale for the extension name and description from the packaged `_locales` files. Store listing translations are independent.

## Data Not Read

The extension has no content scripts and does not read page body or DOM content, form values, passwords, cookies, screenshots, clipboard contents, download history, or the browser history database.

## Finish the review

Clear either connection field and save. Verify **Disconnected**. Remove the temporary test installations, restore the original Patina recording settings and delete test data if needed. Record any mismatch with the browser and package versions, HTTP status and the public example URL. Omit authorization headers and local identifiers.
