# Asset packaging plan

The source repository contains 3,199 files under `assets/`, totalling 751,584,670 bytes
(approximately 716.6 MiB). This includes many historical Flash client builds that do not need to
ship with an Android version targeting the 1.5.4 client.

## Full 1.5.4 content pack

Keep the complete gameplay asset folders, but retain only these two files from `assets/flash/`:

- `flash/SWLoader.swf` — 127,786 bytes.
- `flash/Basesec_1.5.4.swf` — 4,542,821 bytes.

Keep `sprites/`, `thumbs/`, `images/`, `sounds/`, `fonts/`, `characters_2/`, `externalized/`,
`fx/`, `magic/`, and `swf/`. The preserved repository's local static village/quest JSON files and
all five configuration patches are also required, but they live outside the `assets/` directory.

Replacing the complete 256,051,703-byte `assets/flash/` directory with those two files reduces
the estimated asset payload from 751,584,670 bytes to 500,203,574 bytes (approximately 476.8
MiB). The final APK or asset pack will be larger after the Android runtime and application files
are added.

## Why the full sprite tree is retained

The patched catalogue contains hundreds of buildings and units. The asset tree has 862 sprite
SWFs and 1,314 JPEG thumbnails, and the game movie loads these dynamically at runtime. The Rust
allowlist therefore accepts any single-file sprite/thumbnail name under its packaged roots,
while still rejecting path traversal and symlink escapes. This avoids false 404s for a sprite
referenced by a campaign map or patched unit record that is not in the initial village.

## Packaging rule

Do not bundle the 1.4.x/1.5.0–1.5.3 historical clients or `Debug_1.5.4.swf` in the final Android
package unless they are explicitly needed for a compatibility fallback. Keep the asset tree
read-only at runtime. Prefer an Android install-time asset pack (or a one-time copy from the
APK's assets to app-private storage) so the game can run with no network access after install.

## Generate the app archive

From the root of a local clone of the preservation repository, run:

```sh
python3 android/tools/package_game_data.py --source . --output ../socialwars-data.zip
```

Then copy the archive to `ruffle-android/app/src/main/assets/socialwars-data.zip` in the
Ruffle Android checkout before an authorised build. The script refuses to place its output
inside the source repository so a previous archive cannot be accidentally re-packaged.
