# Runtime compatibility and integration notes

## Source package

The preservation repository contains the full legacy Flash client and assets, config/catalogue,
initial save template, static village/quest maps, and a local Python/Flask compatibility service.
The Python service is not a public server dependency: it runs locally and persists saves on disk.
The new Rust core replaces that local service's responsibilities for the Android port.

## Ruffle feasibility — release blocker

Ruffle is the preferred Flash runtime candidate because its player and core are implemented in
Rust and it has an Android application. However, Social Wars cannot currently be treated as a
known-good Ruffle title:

- Ruffle issue [#24594](https://github.com/ruffle-rs/ruffle/issues/24594), opened 3 September 2026,
  reports Social Wars 1.5.4 reaching the HUD and then stalling at "Loading empire buildings"
  before it requests building sprite SWFs. The issue was still open when reviewed on
  28 December 2026. This is a release blocker until resolved or a suitable runtime workaround is
  established.
- A separate Ruffle report, [#22710](https://github.com/ruffle-rs/ruffle/issues/22710), initially
  appeared similar because it also involved a multi-SWF application. Later discussion identifies
  its remaining failure as paused AVM2 `NetStream` metadata, and a Ruffle maintainer says its
  loaded SWFs were in fact fetched. [PR #24444](https://github.com/ruffle-rs/ruffle/pull/24444)
  targets that paused-video behaviour; it is not a verified fix for #24594. See
  `RUFFLE_BLOCKER_ANALYSIS.md` for the issue-by-issue review and the next diagnostic target.
- The upstream Android player is an early-stage SWF player. Its `PlayerActivity` opens a SWF URI;
  the native Ruffle API forwards query parameters from the root movie URL as LoaderInfo
  parameters. The Rust `LoopbackServer::bootstrap_url()` prepares a local 1.5.4 SWF URL with
  FlashVars for that path.

Do not mark the Android port playable until the loader, config request, player-info request,
all dynamic building/unit sprite requests, sound playback, and basic touch interaction work in
the same offline packaged build.

## Local HTTP compatibility boundary

The old Flash movie expects these same-origin resources:

- `GET /static/socialwars/...` for SWFs, images, sounds, fonts, and other assets.
- `GET /dynamic/menvswomen/srvsexwars/get_game_config.php` for the patched catalogue.
- `POST /dynamic/menvswomen/srvsexwars/get_player_info.php` for the local save/NPC/quest data.
- `POST /dynamic/menvswomen/srvsexwars/command.php` for game-state changes.
- Status/sync and alliance placeholder routes; these return local empty/success responses.

`offline-core` contains both an API router and an HTTP listener. The listener binds to
`127.0.0.1` on an ephemeral port, checks the peer is loopback, uses a local session key, limits
request sizes and concurrent connections, and never proxies any request. It must remain alive
for the whole Ruffle player session.

**Important:** blocking raw sockets alone does not make Ruffle fully offline. Its
`ExternalNavigatorBackend` uses HTTP(S) for URLLoader requests separately from raw sockets.
The Ruffle fetch path must be restricted to the exact origin returned by
`LoopbackServer::base_url()`. A patch sketch is included in `ruffle-offline-network.patch`.
The browser-navigation callback should also be a no-op, and Ruffle's raw socket mode should be
`Deny` for this game.

## Rust startup integration

`GamePackage::open()` reads `config/main.json`, loads patch files in `config/patch/patches.txt`
order, and verifies the required data folders. `GamePackage::create_api_for_new_profile()` or
`api_for_profile()` creates the game API with local static and quest villages registered. The
Android host then starts `LoopbackServer`, keeps it alive, and asks Ruffle to open the URL from
`bootstrap_url(profile_id)`.

The source core expects the preserved repository folder layout. For Android, extract the
read-only source data into app-private storage once or use an install-time asset pack and expose
its files to the Rust package loader. Keep player saves in a separate app-private directory.

## Offline game behavior

The Rust adapter covers core local state operations and preserves the original command shape.
Combat animation/hit resolution remains in the original Flash movie; Rust stores losses and quest
completion submitted by the client. This is not yet a native Rust combat simulator. Facebook,
remote accounts, live alliances, gifts, online auctions, and multiplayer are not reproduced.

The original Flash client can contain external links or hard-coded remote URL references. The
Ruffle network restriction is therefore mandatory; do not rely only on empty Facebook fields or
an offline API that has no outbound client.

## Validation status

The Rust source was reviewed but not compiled. No tests, CI, emulator, Gradle build, or APK
creation was performed. Actual Ruffle/Android runtime compatibility is still unverified.
