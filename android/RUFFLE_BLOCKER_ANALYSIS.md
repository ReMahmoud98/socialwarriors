# Ruffle blocker investigation — Social Wars 1.5.4

Review date: 28 December 2026

## Confirmed report state

Ruffle issue [#24594](https://github.com/ruffle-rs/ruffle/issues/24594) is still open. Its report says
Social Wars 1.5.4 reaches the HUD and stops at `Loading empire buildings`; the client does not
request the building sprite SWFs after the `200-tut5` status. The report was created on
3 September 2026 and currently has no issue comments in the GitHub record.

The report lists these successful stages: root loader and main movie, game configuration,
player information, sounds, fonts, character movies, thumbnails, magic movies, and HUD. The
missing stage is the subsequent building/unit sprite requests. This narrows the observed failure
to the client-side transition after tutorial state `200-tut5`; it does not establish that the
local API or asset file mapping is the cause.

## Do not conflate issue #22710 with #24594

Issue [#22710](https://github.com/ruffle-rs/ruffle/issues/22710) initially looked similar because
it also described a multi-SWF application that stopped before loading its next movie. However,
its later discussion separates the symptoms:

- On 10 September 2026, a Ruffle maintainer reported that the files in that reproduction were
  loading, including `assets.swf`, `intro.swf`, and the FLV; the remaining 95% stall was not
  attributed to the `Loader.load()` child-insertion stub.
- On 28 November 2026, the issue author supplied a minimal reproduction in which `NetStream`
  metadata is not delivered while the stream is paused. That is a different failure mode from
  Social Wars' missing sprite requests.
- [PR #24444](https://github.com/ruffle-rs/ruffle/pull/24444) addresses paused AVM2 `NetStream`
  metadata/preload and seek-time behaviour. It was checked on 28 December 2026 and remains open,
  not merged. It should not be represented as a fix for Social Wars issue #24594.

Therefore, #22710 and PR #24444 are useful background for Ruffle's asynchronous loading work,
but neither currently provides a verified fix for #24594.

## Source-level observation

A static review of the current upstream AVM2 entry points narrows the meaning of the warning:

- `core/src/avm2/globals/flash/display/loader.rs::load` obtains the `URLRequest`, checks the
  networking mode, creates the target content movie, converts the request, calls
  `LoadManager::load_movie_into_clip`, and schedules the future with `navigator.spawn_future`.
  Therefore, once this method reaches the scheduling call, a request should have been handed to
  Ruffle's loader pipeline.
- `core/src/avm2/globals/flash/net/url_loader.rs::load` follows a similar path: it checks the
  networking mode and delegates to `spawn_fetch`, which converts the request, calls
  `load_data_into_url_loader`, and schedules that future.
- The `addChild at the correct time` warning is emitted later in `core/src/loader.rs`, in the
  successful movie-load completion path when Ruffle exposes the loaded content and inserts it into
  its Loader display list. It is not the code that starts the HTTP request.

This makes the warning an insufficient explanation for Social Wars' zero sprite requests. The
highest-value next trace points are the first line of both AVM2 `Loader.load` and `URLLoader.load`,
then immediately before their future-scheduling calls. If neither entry point is reached after
`200-tut5`, the failure is in the SWF's ActionScript control flow or an earlier callback/event
chain. If an entry point is reached but scheduling is not, capture the thrown AVM2 error and
request URL. If scheduling occurs, trace the fetcher and exact loopback response. No one of these
cases is yet confirmed without a runtime trace of the preserved SWF.

## Next diagnostic target (not yet executed)

A focused Ruffle diagnostic build should record, with timestamps and loader handles:

1. Every AVM2 `Loader.load()` invocation and its URL before request dispatch.
2. Every `URLLoader.load()` invocation and its URL before request dispatch.
3. Loader creation, fetch completion, parsing/preload transitions, and terminal status.
4. ActionScript frame/tick progress around the last `200-tut5` status update.
5. Whether the main SWF's expected sprite-loader code is reached after that update.

Compare those traces against the known-working Flash Player reproduction using the same preserved
SWFs and save. This will distinguish an ActionScript execution/event-order problem from a URL,
request-policy, or local-API problem. Do not change the preserved SWFs or claim playability until
the trace identifies a concrete cause and the Android build demonstrates the sprite requests.

## Release decision

Issue #24594 remains a release blocker. The Rust API and loopback asset server are prepared to
serve sprite requests, but a server cannot serve requests that the Flash runtime never emits.
No Ruffle runtime fix, Android playback validation, compilation, test run, or APK build is claimed
by this investigation.


## Diagnostic patch notes

`ruffle-avm2-load-trace.patch` now instruments three layers of the live loading path:

- AVM2 `Loader.load()` and `URLLoader.load()` entry, plus the converted request URL.
- SWF movie fetch start, resolved URL, and completion/failure.
- URLLoader data fetch start and completion/failure, including final URL, HTTP status, redirect
  state, and byte count. The diagnostic events use the `ruffle` tracing target, which passes the
Android host’s existing `warn,ruffle=info` log filter; collect them from Android logcat (tag
`ruffle`), not from the AVM trace-output file.

It does not change request URLs, networking policy, event ordering, or loader behaviour. If no
AVM2 entry log appears after `200-tut5`, the failure is upstream in ActionScript control flow or
event delivery. If an entry appears but no fetch-start log follows, inspect request conversion or
future scheduling. If fetch starts but fails, the recorded URL and error narrow the problem to
origin policy, navigator/fetcher, local server, or response handling. A successful SWF fetch with
no subsequent progress/completion points to parsing, preload, or loader lifecycle. This replaces
the earlier narrower trace, which did not record fetch outcomes.

The patch is a diagnostic aid only. It has not been applied to an upstream checkout, compiled,
or run against the SWF. The current source package still does not include the original game data
archive.

## Newly identified launch-configuration suspect — 28 December 2026

A source comparison found that both launch paths explicitly passed `forceSyncError=1`:
`templates/play.html` (the browser reproduction page) and
`offline-core/src/local_server.rs::bootstrap_url` (the Android loopback launcher).

The local API's `/null` compatibility route returns an empty HTTP 200 response, while the
original Python server's `/null` route redirects back to `/play.html` for
`sp_ref_cat=flash_sync_error`. Therefore, enabling a forced sync-error path while replacing
the original redirect with an empty response creates a concrete behavioural mismatch. This
could interrupt the Flash client's startup/recovery flow before it requests map sprites.

The normal-play launchers now pass `forceSyncError=0`. This removes an unnecessary forced
error condition and aligns the offline launcher with normal gameplay rather than the
preservation server's forced-sync diagnostic setting. It is a high-priority candidate, not
a confirmed root-cause fix: the SWF is obfuscated and no runtime reproduction has yet
confirmed whether this flag is the exact transition that stops at `200-tut5`.

If the game still stops after this configuration change, the next required evidence is a
runtime request/event trace around `200-tut5`; the existing AVM2 Loader/URLLoader trace
will determine whether the SWF reaches a loader call at all. No tests, compilation, Ruffle
run, or APK build were performed.

## Stronger Ruffle root-cause lead — 28 December 2026

The public reproduction issue (#24594) reports that the client successfully downloads its
1.6 MB game configuration, player data, sound, font, character, thumbnail, and magic assets;
the HUD renders, but no request for any `assets/sprites/*.swf` follows `200-tut5`.
The same report records Ruffle's warning:
`flash.display.Loader.load() — addChild at the correct time`.

Inspection of Ruffle's current `core/src/loader.rs::movie_loader_complete` confirms that
the AVM2 loaded movie is constructed and receives `enter_frame` and `construct_frame`
before Ruffle inserts it into the Loader display list. The source itself marks this ordering
as not fully Flash-compatible and emits the above stub warning. This is now the strongest
specific compatibility lead, although it is not yet proven to be the exact cause of the
Social Wars stall.

The previous `forceSyncError=1 -> 0` launcher change is not a confirmed fix. The upstream
preservation project's own `templates/play.html` uses `forceSyncError=1`, including in the
public reproduction. Keep the offline launcher at `0` to avoid forcing a sync-reload path,
but do not attribute the missing sprite requests to that flag.

The diagnostic patch has been expanded to report request-conversion failures, AVM2 Loader
completion, constructor failure state, child insertion, and MovieLoader errors. The Rust
loopback server also logs method, route, response status, and response byte count while
redacting query parameters so the private session key is never logged. These traces are
intended to distinguish: (1) no Loader call from ActionScript, (2) Loader call rejected or
constructor failure, (3) child inserted but its script/event flow stalls, and (4) an asset
request that reaches the local server but receives an error.

No Ruffle checkout was patched or built in this turn. No tests, runtime reproduction,
emulator, Gradle/Rust build, or APK build were run.


## Candidate first-frame timing fix ported to current Ruffle master — 28 December 2026

A matching upstream change was found in draft Ruffle PR #25376:
https://github.com/ruffle-rs/ruffle/pull/25376

The PR changes only two Ruffle runtime source files for this behavior:
- `core/src/frame_lifecycle.rs`: mark pending loaded AVM2 movies ready at the start of the next
  Enter phase, then run their first frame in Construct phase (including nested goto frames).
- `core/src/loader.rs`: track pending first frames, defer the loaded AVM2 movie's first frame,
  attach it to the Loader only after that frame is constructed, and handle unload/reload while
  the first frame is pending.

The PR is still a draft and its test suite changes are not included. The upstream branch is based
on an older Ruffle commit; current master had refactored Loader handle ownership. Rather than
cherry-pick the stale PR, the two source changes were ported into
`ruffle-loader-first-frame-timing.patch` against current master
`7f5e5ae9a3e836332162c618a87abff5f8b6d1aa`.

A static patch-context application check matched all 13 hunks sequentially against those exact
current-master source files. This is not a compile check and does not prove the game behavior is
fixed. The port still requires an authorised Ruffle build and a Social Wars runtime reproduction.
The expected success signal is that the first loaded building SWF reaches its frame constructor,
is attached to the Loader at the corrected phase, and subsequent `assets/sprites/*.swf` requests
appear in the local-server/Ruffle trace.


### Upstream PR validation limits

The upstream PR currently contains seven commits and remains open as a draft. Its author reports that the Shumway AS3 LoaderTest passes and that the `loader_events_2` and `loader-events` expectations are closer to Flash Player. The same PR explicitly records three known failures: a SWF 9 nested-goto timing case, unloading and starting a second load before the pending first frame, and unloading from the final `progress` handler. Social Wars' main client is SWF 10, so the SWF 9-specific failure is not the same version path, but the two unload edge cases still need attention if the game uses those patterns. The PR's own claims are not an independent validation of this Android port.

The port deliberately contains the two runtime source files only; it does not import the upstream test fixtures. Its 13 patch hunks were statically matched against the pinned Ruffle source, but there is still no compile or runtime result. Keep the candidate isolated until the authorised Social Wars reproduction shows whether the corrected first-frame order causes the first sprite request to appear.
