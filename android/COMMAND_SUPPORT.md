# Legacy command coverage in Rust

`offline_game.rs` recognises all 63 command names present in the preserved `command.py`.
`flash_debug` is retained only as a legacy state-sync override; normal offline play does not expose it as a player action.

## Local state commands

The adapter implements the legacy state mutations for:

- Buying, moving, rotating, collecting, selling, killing, batching removals, and expanding maps.
- Moving units into and out of buildings, activating buildings, storing/restoring items, and
  building the local store inventory.
- Resources, XP, goals, tutorial completion, levels, mission selection, and quest variables.
- Research progress, training queues, unit XP, Atom Fusion queue speed-up, and resurrection.
- Daily/weekly rewards, offer-pack contents already declared in the local catalogue, collections,
  inventory items, darts state, magic counters, and premium-time counters.
- Quest and battle completion records, including removal of lost units and the legacy
  resurrectable-hero bookkeeping.

The Rust adapter processes command rows in order. Each supported row is staged against a cloned
save so that a malformed command row cannot leave half-applied resource or map changes. Unknown
or disabled commands are reported as unsupported rather than being treated as successful.

## What is intentionally not replicated

The offline build does not connect to Facebook, real players, alliances, gifts, auction/bidding
services, online multiplayer, or remote player saves. The old local server's auction-house module
is not required for the offline campaign. The Flash client still performs its own battle/quest
animations and calculations; Rust persists the result values posted by the client. This core does
not claim to be a native replacement for the original Flash combat engine.
