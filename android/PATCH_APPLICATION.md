# Applying the offline Android source package

This package adds the Rust offline core and the integration patches. It does not include the
large original Social Wars asset archive; the original preservation repository remains the
source of those assets.

## Source tree

The Rust offline core and Android integration package are already committed in this repository
under `android/`. There is no separate `social-wars-offline-android-source.patch` file in this
repository; use the checked-out source tree directly. The remaining steps below patch the two
sibling Ruffle checkouts and package the preserved game assets.

## Prepare the Ruffle checkouts

Use sibling folders:

```text
workspace/
  socialwarriors/
  ruffle/
  ruffle-android/
```

From `workspace/`:

```sh
git clone https://github.com/ruffle-rs/ruffle.git ruffle
git clone https://github.com/ruffle-rs/ruffle-android.git ruffle-android
git -C ruffle checkout 7f5e5ae9a3e836332162c618a87abff5f8b6d1aa
git -C ruffle-android checkout 17284f045660b6a05470c62547534c35aeb5ae42
git -C ruffle apply ../socialwarriors/android/ruffle-loader-first-frame-timing.patch
git -C ruffle apply ../socialwarriors/android/ruffle-offline-network.patch
git -C ruffle-android apply ../socialwarriors/android/ruffle-android-socialwars.patch
# Optional: apply after the first-frame timing patch for startup diagnostics only.
git -C ruffle apply ../socialwarriors/android/ruffle-avm2-load-trace.patch
```

The Android integration patch is pinned to `ruffle-rs/ruffle-android` commit `17284f045660b6a05470c62547534c35aeb5ae42`; its existing-file hunk contexts were statically matched against that revision. This is not a substitute for an authorised patch application/build check.

The optional AVM2 trace patch is designed for the source *after* the first-frame timing patch: its Loader-completion probes now follow the deferred `run_first_frame` and `insert_into_loader` path. Its hunks were statically matched against the corresponding upstream PR source; this is not an application or build test.

The three Ruffle patches (13 first-frame hunks, 3 offline-network hunks, and 15 diagnostic hunks) were also applied sequentially to an in-memory copy of the exact pinned Ruffle source; all 31 hunks matched in order. This is a static patch-context simulation only: it does not run Git's patch engine, compile Rust, launch the game, or prove the startup fix.

The Loader timing patch is a candidate port of the two core source changes in draft Ruffle PR
#25376. It must be applied to the pinned Ruffle commit shown above; it is not yet compile- or
runtime-validated. The Android patch points Cargo at the sibling Ruffle checkout and this
repository's `android/offline-core` crate. Do not remove or rename any of the three sibling
directories without updating the Cargo paths.

## Package the game data

From `workspace/socialwarriors/`:

```sh
python3 android/tools/package_game_data.py --source . --output ../socialwars-data.zip
mkdir -p ../ruffle-android/app/src/main/assets
cp ../socialwars-data.zip ../ruffle-android/app/src/main/assets/socialwars-data.zip
```

The generated archive contains the required 1.5.4 assets, configuration patches, village and
quest JSON files, and template images. Historical Flash client builds are excluded. The archive
is copied into the Android app and extracted once to app-private storage on first launch.

## Status and known blocker

This package has not been compiled, tested, run in an emulator, or built into an APK. The public
Ruffle issue for Social Wars 1.5.4 remains open and reports a stall at "Loading empire buildings"
before sprite SWFs are requested:

https://github.com/ruffle-rs/ruffle/issues/24594

Resolve that runtime compatibility issue before considering the game playable or publishing an
APK. The local Rust API is prepared to serve those sprite requests, but it cannot fix a Ruffle
runtime that never emits them. For the next diagnosis, optionally apply
`android/ruffle-avm2-load-trace.patch` to the Ruffle checkout. It records AVM2 Loader/URLLoader entry, converted request URLs, movie/data fetch start, and fetch completion or error (including final URL, HTTP status, redirect state, and byte count). It does not change request URLs, event order, or runtime behaviour. Collect the `ruffle` tag from Android logcat after reproducing the stall, then remove the
diagnostic patch.
