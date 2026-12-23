# Patina Web Sync reviewer guide

To reproduce the [Chrome test from 2026-12-13](store-releases/0.2.2.md#chrome-实测), use the [0.2.2 Chromium ZIP](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/patina-chromium-extension-v0.2.2.zip), Chrome for Testing 147.0.7727.15 and Patina 2.1.6 for Windows x64. We checked pairing, automatic sync and manual sync with a separate profile, a loopback relay and synthetic pages. The test did not cover Edge, Firefox, ARM64 or earlier desktop releases.

For a new submission, use the package supplied for review. For each test, record the extension version and package SHA-256, browser name and version, desktop version and architecture, and installation sources. Report results separately for each browser, even when Chrome and Edge share a ZIP.

This guide covers builds with an explicit **Save** button and popup-only manual sync. The [public 0.2.1 packages](store-releases/0.2.1.md) predate this flow. In 0.2.1, disable or uninstall the extension to stop requests.

## Install in a test profile

1. On Windows 10 or 11, install [Patina 2.1.6](https://github.com/Ceceliaee/patina/releases/tag/v2.1.6) x64 for the 0.2.2 reproduction. For a new submission, install the specified [public desktop release](https://github.com/Ceceliaee/patina/releases) and verify its version. Choose x64 for Intel or AMD, or ARM64 for ARM. A development checkout alone cannot establish compatibility with a public desktop version.
2. Open Patina, enable **Web Sync** in Settings and select **Save**. Keep recording active. Use named recording for the browser and `example.com` so the URL export can be checked.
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

If the popup cannot read the saved connection or active tab, check that it clears the previous page details and offers **Reload**. Restore access and select **Reload**. This refreshes the popup without requesting a manual sync. **Sync current page** checks the connection and active tab again before sending anything. A failed read or a switch to a private tab must prevent that manual request.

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

`localhost` may be used instead of `127.0.0.1`. The extension’s manifests and content security policy limit sync to the local app. Check the [desktop icon request](#browser-differences) separately. It will not appear in the extension’s network log.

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

Disable Web Sync in Patina and save the change while the extension remains configured.

Return to a regular page. An explicit disabled response should show that Web Sync is off. If Patina has stopped listening, expect a connection error. Re-enable Web Sync and save to continue.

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

On a regular page, use manual sync to inspect the optional `favIconUrl` field. The extension never contacts a website to fetch an icon. Missing icons do not block page sync and repeated reports can omit unchanged icon information.

- Chrome and Edge share a package. Check for an embedded image from the active tab or the browser’s local `favicon` cache, or an omitted field. These builds send no icon address for desktop retrieval.
- Firefox uses an embedded image when available. If a regular HTTPS page on port 443 supplies only an HTTP or HTTPS icon address, check for an HTTPS address on the page’s exact host. For example, `/images/site.png?v=2#logo` becomes `/images/site.png`. A different origin or an unsuitable path uses `/favicon.ico` on the original host. The hint must never point at the active page itself. Verify that the complete page `url` still includes its own query and fragment. An HTTP page or a nonstandard HTTPS port must produce no address hint.

### Check the desktop request separately

Use a compatible desktop build, a fresh test profile and a public HTTPS test host you control. Record the desktop version. The historical Chrome test above does not cover this behavior.

1. Keep a regular Firefox-based browser window in front. Use a page for which the browser reports an icon address without an embedded image. Verify the local report first. Repeat with and without optional technical data. Patina identifies the browser by its foreground executable.
2. For an accepted live, named record with no saved image for that host, inspect the desktop process separately from the browser’s own page loads. Check a direct connection only in a test environment with no system or environment proxy. A proxy set only in the browser is invisible to Patina.
3. Repeat with a controlled manual HTTP or HTTPS proxy, an explicit SOCKS5 proxy and a compatible environment proxy. Even with a proxy, Patina uses system DNS to look up the original host. Verify that all returned addresses are public, the proxy tunnel targets a checked IP on port 443, and TLS verifies the original host name. DNS servers may see the domain, the proxy may see the destination IP and domain, and the original site may see the exit IP and icon path. Patina cannot control the proxy’s internal routing.
4. Test a proxy failure and a matching proxy exclusion. Verify that Patina never retries directly. Also expect no download with ambiguous or unsupported settings, unsupported credentials, a PAC script alone, automatic detection alone, failed DNS resolution or a mix of public and nonpublic addresses. Local icons and page recording should still work.
5. On a successful request, verify that no cookies, referrer, Patina token or page report accompany it. Check that a valid small image is saved as a PNG for that exact host and reused on a later sync. On a fresh host, return a redirect or an oversized response. Patina should follow no redirects, limit the download and avoid immediate retries.
6. Use a fresh host for each negative check. Confirm that anonymous and private activity, rejected reports, viewing history, importing data and restoring backups never trigger a desktop icon request. Record only redacted results. Omit proxy details and IP addresses.

## Language checks

Choose Simplified Chinese, English, Russian and Spanish in options. Confirm the popup and options follow this choice and retain the saved connection. The browser uses its own locale for the extension name and description from the packaged `_locales` files. Store listing translations are independent.

## Data Not Read

The extension has no content scripts and does not read page body or DOM content, form values, passwords, cookies, screenshots, clipboard contents, download history, or the browser history database.

## Finish the review

Clear either connection field and save. Verify **Disconnected**. Remove the temporary test installations, restore the original Patina recording settings and delete test data if needed. Record any mismatch with the browser and package versions, HTTP status and the public example URL. Omit authorization headers and local identifiers.
