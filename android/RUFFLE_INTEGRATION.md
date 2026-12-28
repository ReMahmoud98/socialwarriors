# Ruffle Android integration checklist

## 0. Prepare the three source checkouts

The patches expect this sibling layout so Cargo uses the locally patched Ruffle source rather
than silently downloading an unmodified copy from GitHub:

```text
workspace/
  socialwarriors/       # this preservation repository
  ruffle/               # https://github.com/ruffle-rs/ruffle
  ruffle-android/       # https://github.com/ruffle-rs/ruffle-android
```

From `workspace/`, clone the two Ruffle repositories, then apply the source patches:

```sh
git clone https://github.com/ruffle-rs/ruffle.git ruffle
git clone https://github.com/ruffle-rs/ruffle-android.git ruffle-android
git -C ruffle checkout 7f5e5ae9a3e836332162c618a87abff5f8b6d1aa
git -C ruffle-android checkout 17284f045660b6a05470c62547534c35aeb5ae42
git -C ruffle apply ../socialwarriors/android/ruffle-loader-first-frame-timing.patch
git -C ruffle apply ../socialwarriors/android/ruffle-offline-network.patch
git -C ruffle-android apply ../socialwarriors/android/ruffle-android-socialwars.patch
# Optional diagnostic-only patch; apply after the timing and offline-network patches.
git -C ruffle apply ../socialwarriors/android/ruffle-avm2-load-trace.patch
```

The Android patch was checked against `ruffle-rs/ruffle-android` commit `17284f045660b6a05470c62547534c35aeb5ae42`; all existing-file hunk contexts matched that exact source revision. This is a static context check only, not proof that `git apply`, Cargo, or the Android app builds successfully. Pin this revision rather than following the moving default branch.

The Android patch adds a Cargo `[patch]` section for the local Ruffle checkout, plus the
`socialwarriors/android/offline-core` dependency. Keep these three directories as siblings when
building. The loader-timing patch is the candidate compatibility fix for the Social Wars startup stall.
It is a two-file port of the core changes from draft Ruffle PR #25376, adjusted to the pinned
Ruffle commit above. The offline-network patch is also mandatory: without it, the Ruffle
frontend can still fetch arbitrary HTTP(S) URLs even when raw sockets and browser navigation
are disabled.


The offline game core is independent of Android UI code. The remaining host work belongs in a
Social Wars-specific fork of `ruffle-rs/ruffle-android`.

## 1. Add the Rust game core

Add the `android/offline-core` directory as a Cargo path dependency in the Ruffle Android
workspace:

The supplied integration patch assumes both repositories are checked out as siblings:

```text
workspace/
  ruffle-android/
  socialwarriors/
```

It then adds this Cargo dependency:

```toml
social_wars_offline_core = { path = "../socialwarriors/android/offline-core" }
```

Keep all game rules and durable state changes in this crate. The Android/Kotlin side should only
provide platform services such as lifecycle, asset extraction, app-private directories, and the
player surface.

## 2. Install the original data offline

Bundle the reduced 1.5.4 data tree described in `ASSET_PLAN.md` in the app's install-time assets
(or an equivalent packaged archive). On first launch, extract it to an app-private read-only data
folder. The layout must be the preserved repository layout accepted by `GamePackage::open()`.
Keep saves in a separate writable folder under app-private storage.

The large data tree should not be fetched from GitHub or another CDN at runtime. Verify the
packaged file list and hashes during packaging, then treat the extracted data as immutable.

## 3. Start the Rust local API before creating Ruffle's player

In the Ruffle native Rust event loop:

1. Open the installed game data with `GamePackage::open(data_root)`.
2. Open `SaveStore` under the app-private save directory.
3. Load a selected local profile or create a new one using
   `create_api_for_new_profile()`.
4. Wrap `OfflineApi` in `Arc`, start `LoopbackServer`, and retain the server object for the entire
   player lifetime.
5. Pass `server.bootstrap_url(profile_id)` to `PlayerActivity` as the SWF URI.
6. Ensure `ExternalNavigatorBackend` uses that same root URL as its base URL; the included patch
   moves URI retrieval before navigator construction for this reason.

The initial UI can start with a default empire. A profile picker can be added later using
`SaveStore::list()`; it must not depend on a web login.

## 4. Enforce the offline boundary in Ruffle

Apply `ruffle-offline-network.patch` to the Ruffle source dependency and
`ruffle-android-socialwars.patch` to the Android player repository. These changes:

- Allow HTTP fetches only to `http://127.0.0.1:<active-port>` (the same port as the root movie).
- Disable automatic redirects so a loopback response cannot redirect to an internet host.
- Disable raw socket connections.
- Do not open external browser links.

`ruffle-android-socialwars.patch` wires the Android launcher to the asset installer, starts an
`OfflineSession` inside the Rust event loop, supplies its loopback root URL to Ruffle, holds the
server for the player's lifetime, and disables external browser and raw-socket navigation. The
separate `ruffle-offline-network.patch` restricts Ruffle's HTTP fetch path to that exact loopback
origin. The patches are a source integration starting point and have not been compiled or
runtime-validated.

Before building, generate `socialwars-data.zip` with `tools/package_game_data.py` and copy it to
`ruffle-android/app/src/main/assets/socialwars-data.zip`. `GameDataInstaller` extracts it into
`<app-files>/socialwars/game-data`; local saves are stored separately under
`<app-files>/socialwars/saves`. Android's `INTERNET` permission remains necessary for the local
loopback HTTP transport. The Android network-security config allows cleartext only for
`127.0.0.1`; the patched Ruffle fetcher independently rejects every non-loopback origin.

## 5. Fix the Social Wars Ruffle blocker

The known report in Ruffle issue #24594 is still a release blocker. The game reaches its HUD but
stops before requesting building sprite SWFs. The strongest current lead is incorrect first-frame
timing for AVM2 movies loaded through `Loader.load()`. The candidate patch
`ruffle-loader-first-frame-timing.patch` ports the relevant two core-file changes from draft
PR #25376: it defers the loaded movie's first frame until the next frame's construction phase,
then inserts it into the Loader. It also handles unload/reload while that first frame is pending.

The optional AVM2 trace patch has also been realigned to the deferred `run_first_frame` and `insert_into_loader` functions introduced by the timing candidate; its 15 hunks match the corresponding upstream PR source context. Apply it only after the timing patch. This is static context validation, not a successful patch-application or build result.

The three Ruffle patches (13 first-frame hunks, 3 offline-network hunks, and 15 diagnostic hunks) were also applied sequentially to an in-memory copy of the exact pinned Ruffle source; all 31 hunks matched in order. This is a static patch-context simulation only: it does not run Git's patch engine, compile Rust, launch the game, or prove the startup fix.

The timing patch's 13 hunks were statically matched in sequence against Ruffle master commit
`7f5e5ae9a3e836332162c618a87abff5f8b6d1aa`. This verifies patch context only; it does not prove
the Rust code compiles or that Social Wars passes `200-tut5`. The upstream PR is still a draft,
and its test changes are not included in this port. Do not call the blocker resolved until an
authorised runtime test confirms that sprite SWFs are requested and loaded.

## 6. Keep the listener alive

Do not construct `LoopbackServer` as a temporary local variable. Retain it in the native player
session state and drop it only when the player closes. Dropping it stops the accept loop. The
server binds to loopback only and does not act as a forward proxy.

## Validation gate

Only after an authorised test/build cycle should the integration be considered complete. Required
checks include fresh profile creation, save/reload, config loading, all sprites and sounds, map
placement, training queues, quest transitions, local opponent visits, and confirmation that an
external URL fetch is rejected. The current source package has not been compiled, tested, or built
into an APK.
