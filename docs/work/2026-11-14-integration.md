# Web and in-game integration candidate, 2026-11-14

Both finished redesigns are merged from the locally available Forgejo refs, with no fetch,
SSH, production access, push or deployment. `AGENTS.md` was absent in the worktree and its
ancestors; `README.md` was read before implementation.

## Merge history and sandbox Git limitation

Base: `d1a1b54c344926c300edce52c479dac1fc31cecd` (`forgejo/main`).

| Commit | Change |
| --- | --- |
| `5252120` | Merge web redesign `ba66bccf68a5a6f7dc90349d1e100228846b8ef3` |
| `1fb1b0a` | Merge in-game redesign `1604e261e2a50b4aecaacf7fc79b9bcad6a6fab5` |
| `0fff02a` | Unified listing and corrected review findings and entry policies |
| `ada8651` | Optional pinned Ambassador packaging and corrected modded documentation |

There were no textual conflicts. Git automatically combined both branches' additions to
`docs/languages-and-ui.md`. The semantic conflict was the web's speculative capability reader
versus Core's actual listing; the listing now wins throughout.

The original linked-worktree Git metadata is mounted read-only: the first merge could not
create `ORIG_HEAD.lock`. No original metadata was changed. Git metadata copied under this
worktree's ignored `.local/git` contains the completed `integration/20261114` branch and
commits. Use `GIT_DIR="$PWD/.local/git" git ...` here to inspect that history. Ordinary Git
still sees the original index/branch state. `.local/integration-20261114.bundle` carries the
integration branch, with `forgejo/main` as its prerequisite, for later import into writable
Git metadata. Every new commit ends with the requested co-author line.

## Final contract and corrections

[Entry and modded-world documentation](../entry-and-modded.md) defines the final contract.
Core's typed sanitized `listing` contains `description`, `category`, `min_version`, `loader`,
`loader_version`, `modpack {name, link}`, `requires_client_mods`, `vanilla_client`,
`direct_address`, `bedrock`, `connection_mode` (`proxy`/`direct`) and `proxy_address`.
Capability inputs use those same names; `proxy_join` remains an internal readiness assertion.
An explicit direct mode overrides a stale true `proxy_join` at Core authorization boundaries.
Listings are attached to directory, world detail, hosting detail and service-registry rows.
Rust, Java and web tests consume `tests/contracts/server-listing.json`.

* **(a)** Only backends reporting the Paper adapter ready receive directory commands;
  custom/unknown backends retain the proxy chat fallback.
* **(b)** Modded directory clicks invoke `/go <UUID>` to show instructions. Only the card's
  explicit direct-mode Connect action invokes `/connect`.
* **(c)** `/connect` explicitly rejects Bedrock before protocol checks. Neither the proxy
  nor Paper card offers Bedrock a transfer action.
* **(d)** Generated directory and Connect commands use world IDs; display text keeps names.
* **(e)** The community address is advertised only for a vanilla-compatible proxy listing.
  Modded proxy listings use their dedicated forced host. Direct listings without an address
  show unavailable connection details and no Copy action.
* **(f)** The hosting backup summary, including its link and mutation, requires `can_administer`.
* **(g)** Tab scrolling uses tab/bar bounding rectangles and current scroll position, so
  sidebar/content offsets do not cause overscroll.

Modded proxy entry selects the visible forced-host world as the initial backend, authenticates
through Core and retains route authorization. It avoids an incompatible lobby and preserves
loader kick reasons; asleep targets ask the player to reconnect. Direct mode retains the
explicit Java 1.20.5+ lobby transfer. Cards and web render different steps for these paths.
Ambassador 1.4.5 is opt-in, pinned to official-release bytes by SHA-256; artifact verification,
release packaging and the isolated rig's modern forwarding/Forge announcement settings are wired.
The docs link upstream compatibility guidance, including NeoForge 1.20.2's incompatibility with
Ambassador. World import and profile editing remain explicit unavailable API stubs.

The locale authoring gate also now recognizes declared Java-only overlay IDs and validated
category/state prefixes introduced by the in-game branch. Unknown families still fail.

## Verification

JDK 25.0.4.1+1 and Gradle 9.8.0 came from the requested sibling toolchain directory, read-only.
Gradle and Cargo used at most two workers each; browser fixtures used one worker. Writable
caches are under `.local`; Cargo uses the existing public vendor directory read-only. Final
runs redirect temporary files under `.local/tmp`. Early Rust/Python test runs used their
default temporary directory before that redirect was added; the test harnesses clean up those
files. No production data or services were accessed.

| Gate | Result |
| --- | --- |
| `npm run build --prefix web` | Passed; Vite retains its large-chunk advisory |
| `npm run test:state --prefix web` | 36 passed: 19 state, 3 API, 5 locale, 9 listing-contract tests |
| `npm run test:fixture --prefix web -- --workers=1` | All 131 passed, including the five added review regressions |
| Gradle `--offline --no-daemon --max-workers=2 -p plugins check verifyDependencyBytes` | Passed for all modules; shared messages, Paper directory/team checks and proxy join policy checks passed |
| `cargo test --workspace --lib --bins --locked --offline` | 32 passed (18 agent, 14 Core) |
| Pure test selected from the integration binary | `optional_action_context_preserves_legacy_serialized_command_identity` passed; 86 DB tests filtered out |
| `cargo test --workspace --doc --locked --offline` | Passed; no doctests |
| `cargo fmt --all --check` | Passed |
| `python3 -m unittest discover -s tests/ci -v` | All 34 passed, including optional artifact/configuration and locale-overlay regressions |
| `python3 scripts/migrate_messages.py --check` | Passed; 1,867 IDs, 116 source files |
| `node --test tests/game/scope.test.mjs` | Both passed |
| Tracked-source Gitleaks scan plus repository secret policy | 23 reviewed public dependency-checksum findings, zero unclassified findings |
| Extra `tests/guest` suite | 25 passed; one sandbox-blocked upgrade test, detailed below |
| `git diff --check` | Passed |

Logs are local ignored artifacts: `.local/web-build.log`, `web-state.log`, `web-browser.log`,
`gradle-check.log`, `cargo-test.log`, `cargo-pure-integration.log`, `cargo-doc.log`,
`python-ci.log`, `python-guest.log`, `locale-check.log` and `protocol-scope.log`.

## Not verified here

* The 86 PostgreSQL integration tests and real-Core browser journeys were not run: this task
  used only tests not needing PostgreSQL and did not initialize or reuse any database.
* Actual Paper/Velocity protocol rigs, licensed Java, Geyser/Bedrock, external DNS/SRV,
  Forge/NeoForge handshakes, modpack matching, transfer acceptance and the pinned
  Ambassador/Velocity runtime pairing were not exercised. They need isolated servers and
  real modded clients. Unit/fixture checks are not evidence of those runtime paths.
* A complete release archive was not built. Optional plugin fetch/hash/configuration behavior
  is tested, and the official release JAR was retrieved and its SHA-256 verified locally.
* `tests/guest/test_upgrade.py` cannot pass its real ancestor-ownership guard here. Its normal
  runner first fails because `Path.home()` is read-only; redirecting only the test's home into
  `.local/test-home` reaches the guard, which rejects `/` and `/home` owned by UID 65534.
  The guard was left intact. No production helper behavior was weakened to accommodate it.
* The original branch ref/index could not be updated due to the read-only metadata mount;
  the completed merge history is provided through `.local/git` and the bundle.

## PR 21 offline Velocity API alignment (2026-11-15)

PaperMC publishes `velocity-api:4.3.1`. Its downloaded JAR, the published
`4.2.1-20261018.134934-11` snapshot JAR, and the accepted CI image's cached
`4.2.1-SNAPSHOT` JAR are byte-for-byte identical: SHA-256
`c0c662e9a563a4530894a81c7c2cf0b8f149d24ad6263725bb6c92c20d8e8dd3`.
The matching hash is legitimate; the offline cache lacks the 4.3.1 coordinate.

Publisher evidence: [4.3.1 artifact metadata](https://repo.papermc.io/artifactory/api/storage/universe/com/velocitypowered/velocity-api/4.3.1/velocity-api-4.3.1.jar)
and [snapshot artifact metadata](https://repo.papermc.io/artifactory/api/storage/universe/com/velocitypowered/velocity-api/4.2.1-SNAPSHOT/velocity-api-4.2.1-20261018.134934-11.jar).
Both published JARs were downloaded through PaperMC's UI download API and hashed
locally; `cmp` confirmed equality. The accepted base image
`sha256:5d025ce695c8f2db057f30f949f24351fa0f05890eb925f59dd3e33f9e5da0c0`
contains the same snapshot hash. No proxy source needs a newer API: the API bytes
are identical, and compilation plus initial-connection, join-policy and ping
checks pass against the cached snapshot.

The build now requests `4.2.1-SNAPSHOT`, matching that cache and the production
Velocity version in `ops/component-candidates.json`. Regenerated proxy dependency
locks and JAR checksums with the accepted image, network disabled, using
`gradle --no-daemon --max-workers=2 -p plugins :proxy:dependencies
:proxy:verifyDependencyBytes :proxy:check --write-locks
-PupdateDependencyHashes=true --offline`. Snapshot dependency metadata selects
Caffeine 3.2.4, Guava 33.7.1-jre, Checker Qual 4.2.3 and SLF4J 2.0.19.
The checksum manifest pins the actual cached bytes, including the moving
snapshot. No toolchain image or production change is needed.
