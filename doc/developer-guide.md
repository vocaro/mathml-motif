# Developer guide

Start with [Contributing](../CONTRIBUTING.md) for the review process and [the user guide](user-guide.md) for the behavior the bindings share. Run commands from the repository root unless a section specifies a different directory.

| Task | Sections |
| --- | --- |
| Find the code | [Repository layout](#repository-layout) · [Requirements](#requirements) |
| Build a binding | [Apple](#apple-builds) · [Android](#android-builds) · [Windows](#windows-builds) · [Parity](#binding-parity) |
| Check a change | [Running tests](#running-tests) · [Gate bounds](#gate-bounds) · [Performance](performance.md) |
| Trace the [Rust core](#rust-core) | [Parser](#parser) · [Operator dictionary](#operator-dictionary) · [Fonts](#font-layer) · [Shaping](#shaping) · [Layout](#layout) · [Display list](#display-list) · [Speech](#speech) |
| Embed the engine | [C interface](#c-interface) · [Regenerate the header](#regenerating-the-c-header) · [Native backends](#native-backends) |
| Check reference data | [Stack tests](#worker-stack-coverage) · [Direction tests](#bidirectional-text-regressions) · [External validation](#external-mathml-validation) · [Bundled corpora](#bundled-corpora) · [Speech tests](#testing-custom-vocabularies) · [Wording audit](speech-wording-audit.md) |
| Prepare a release | [README gallery](#regenerating-the-readme-gallery) · [Contact sheet](#contact-sheet) · [Releasing](#releasing) · [Notices](licenses/THIRD_PARTY_NOTICES.md) |

## Repository layout

- `src/core/` holds the portable Rust layout, parsing, and speech engine.
- `src/capi/` holds the shared C ABI. The workspace manifest and lockfile are in `src/`.
- `src/bindings/` contains one directory each for Apple, Android, and Windows, including the Windows native Rust bridge alongside the C++ and C# bindings.
- `tests/apple/` holds the Swift package tests. The shared fonts, MathML corpora, and reference data are in `tests/fixtures/`. Other platform and crate tests follow their package conventions.
- `scripts/` and `tools/` hold the build, test, and developer tools. Swift Package Manager discovers the library from the root `Package.swift`.

## Requirements

- [rustup](https://rustup.rs) with the pinned Rust 1.95 toolchain for the shared core.
- Apple builds use macOS 27, Xcode 27 and Swift 6.2.
- Android builds use Gradle, the Android SDK and NDK described in the [Android guide](#android-builds).
- Windows builds use Visual Studio's C++ toolchain, CMake and .NET 10 as described in the [Windows guide](#windows-builds).

## Apple builds

For a source checkout, build the core after cloning and after any change to the Rust core or C interface. The script writes `CMathMotif.xcframework` under `src/bindings/apple/generated/`. [Package.swift](../Package.swift) automatically uses that copy when present.

```sh
scripts/build-rust-core.sh --setup   # once per Mac: installs the pinned Rust and its Apple targets
scripts/build-rust-core.sh           # after a clone or a change to the Rust core
```

Never commit the built library, and never add it to a release by hand.

Install the Git hooks once per clone. They only warn when the built core is older than the sources:

```sh
git config core.hooksPath scripts/hooks
```

The default build targets Apple silicon Macs, the iOS simulator and iOS devices. Use `scripts/build-rust-core.sh macos` for just the Mac. The script reuses an up-to-date build. Run `scripts/build-rust-core.sh --check` to check freshness without rebuilding. The hooks do this after checkout, merge and rebase.

The wrapper is `src/bindings/apple/Sources/MathMotif/RustCore`. It copies the tree into the core, finds the fonts with CoreText, the math font's fallbacks among them, and turns the core's commands into the boxes that the package draws.

### In an app

To try changes in an app, add the checkout as a local Swift package after building the core. The local dependency takes precedence over a dependency with the same package identity from a remote URL. SwiftPM may warn about the duplicate.

In a tree that a host builds, one list of children may be under many parents. The core has every element apart, so the `MMLTree` that the wrapper hands a tree over through takes at most four times the node bound, and the wrapper refuses to lay out a tree with more.

### Consumer check

[src/bindings/apple/tests/consumer](../src/bindings/apple/tests/consumer) is an application that depends on the released package and builds for macOS 14 and iOS 17. It checks parsing, layout, the scripts of a stretched integral, drawing, speech and font selection, and exits with a nonzero status if a check fails.

```sh
src/bindings/apple/tests/consumer/run.sh macos
src/bindings/apple/tests/consumer/run.sh ios                    # builds and links for devices
src/bindings/apple/tests/consumer/run.sh ios-simulator <UDID>   # a booted simulator
```

`MATH_MOTIF_VERSION` selects a release (by default the version in `src/core/Cargo.toml`), `MATH_MOTIF_PACKAGE_PATH` uses a checkout instead, and `DEVELOPER_DIR` selects the Xcode. The script prints the compiler, the package version, the binary's minimum OS and, for a run, the OS version.

The manually dispatched [Apple consumer check](../.github/workflows/apple-consumer.yml) builds with Xcode 26.0.1 (Swift 6.2) and runs on macOS 15 and iOS 18.5, the oldest runtimes on GitHub's hosted runners. To check the minimum versions, run the script on a Mac with an iOS 17 simulator runtime, and run the `macos` binary on macOS 14: its path is in the script's output when `MATH_MOTIF_CONSUMER_BUILD` names a directory to keep.

## Running tests

### Swift tests

Run both configurations on macOS.

```sh
swift test --jobs 2
swift test --jobs 2 -c release -Xswiftc -enable-testing
```

To verify the all-Rust configuration through the Swift package, run the separate Queuekeeper lane after the default gate. The lane rebuilds the linked core with every Rust backend override and runs the macOS debug, macOS optimized, and iOS simulator suites. The Android and Windows hosted test workflows also exercise both the default and all-Rust application builds.

```sh
qk run gate-apple-rust
```

### Rust tests

Run the workspace tests from the repository root.

```sh
cargo test --manifest-path src/Cargo.toml --locked
```

Many of them use fonts and return early without them: STIX Two Math and STIX Two Text from macOS's font folder, and Noto Sans Arabic, Noto Sans Hebrew, Liberation Sans and Latin Modern Math, which macOS does not have. Fetch them, pinned and checked by hash, and name their folder (macOS has the STIX Two fonts itself, and finds the others in `src/target/test-fonts`):

```sh
scripts/fetch-test-fonts.sh /tmp/fonts
MATHML_FONT_DIRECTORY=/tmp/fonts \
MATHML_REQUIRE_FONTS="STIXTwoMath.otf STIXTwoText.ttf LiberationSans-Regular.ttf NotoSansArabic-Regular.ttf NotoSansHebrew-Regular.ttf latinmodern-math.otf" \
    cargo test --manifest-path src/Cargo.toml --locked
```

`MATHML_REQUIRE_FONTS` makes a test that is missing one of those fonts fail instead. The shaping fixtures were recorded with CoreText against the fetched Noto fonts, and Liberation Sans stands in for Arial where macOS's is absent. On Linux the core needs fontconfig's headers to build (Debian's `libfontconfig-dev`), one shaping case needs an installed Chinese font to fall back to, such as `fonts-wqy-microhei`, and one test looks up Liberation Sans by its family name, which Debian's `fonts-liberation` installs. Android's own Roboto serves that test there.

Queuekeeper users can run the workspace tests or the pinned gate lane from the checkout root.

```sh
qk run rust
qk run gate-rust-core
```

The second is the gate's lane for the same tests, and for the `math-motif` crate's own tests in the package that crates.io receives, with the one Rust version that `scripts/build-rust-core.sh` names; the gate's other lanes test the whole package on the core they build. It also tests the C interface with each input format alone. In the gate and in the hosted workflows a Rust warning is an error, and a font in the list above that is missing fails its tests. Both lanes need [rustup](https://rustup.rs).

To repeat the single-format tests, run:

```sh
scripts/build-rust-core.sh --test-mathml-only
scripts/build-rust-core.sh --test-latex-only
```

To run them on an Android device or emulator that `adb` reaches, name the NDK and build through `scripts/android-cargo.sh`. It copies each test and the files it reads to the device. A panic's backtrace there names files and lines, but the tests carry no other debug information. To step through one in a debugger, set `CARGO_PROFILE_DEV_DEBUG=full` too:

```sh
ANDROID_NDK_HOME=/path/to/ndk MATHML_FONT_DIRECTORY=/tmp/fonts \
    scripts/android-cargo.sh test --manifest-path src/Cargo.toml --locked --target aarch64-linux-android
```

The device gets `tests/fixtures` and the fonts in `MATHML_FONT_DIRECTORY`, and nothing else of the checkout. A test therefore finds a file of the repository through `common::repository()` in `src/core/tests/common/mod.rs`, never through `CARGO_MANIFEST_DIR`, which is a path on the machine that built the test. A test that reads sources, compiles C or needs anything else the device lacks has `#[cfg(not(target_os = "android"))]`, and so has every item that only such tests use: the Android build does not use it, and an unused item is a warning, which fails the build where warnings are errors. The hosted Android workflow runs the tests this way, and so does the [platform gate](#release-gate) on its own emulator before a change lands.

Where another Rust than the pinned one comes first in `PATH`, as Homebrew's, name the pinned `cargo`, `rustc` and `rustdoc` in `CARGO`, `RUSTC` and `RUSTDOC`, each as `rustup which --toolchain 1.95.0 cargo` prints it. Another `rustdoc` cannot build the documentation tests for Android, and fails with "can't find crate for `std`".

For the binding tests, see [Android builds](#android-builds) and [Windows builds](#windows-builds).

### Attribute pairs

`tests/fixtures/core/mathml3-attributes.json` lists the presentation elements and attributes of MathML 3, chapter 3, as pairs of formulas. A row's `markup` is the body of a `math` element (or a whole `math` element), with `@` where the attribute in `set` goes. It is compared with one other formula:

- `same`: markup that means the same, which must be drawn the same, to the same extents.
- `differs`: markup that must be drawn differently. Without either key, it is `markup` without `set`.

`section` and `expects` state what the specification asks. `width` breaks lines at that many points, and `defaults` checks the row again with `set` on an `mstyle` around the markup and on `math`. A missing-character box fails either comparison. A row with `gap` (`mstyleGap` or `mathGap` for a default) records a fault, named by its issue, or a difference that is `by design`: that comparison must fail, so a change that closes it must remove the key. A row that tests an attribute uses a value other than its default, on content the value visibly changes. `elements` lists what must have a row, and `omitted` what has none, with the reason.

Two tests read the table: `attribute_pairs.rs` in the core compares what is to be drawn, and `AttributePairTests.swift` compares drawn pixels. [Supported presentation elements and attributes](supported-attributes.md) is written from it; after changing the table, write the document again:

```sh
UPDATE_SUPPORTED_ATTRIBUTES=1 cargo test --manifest-path src/Cargo.toml --locked --test attribute_pairs
```

### Element boxes

`src/core/tests/elements.rs` checks `Line.elements` against what is drawn. A case marks one element with `@`. It is laid out red, so that its ink is told from the rest, and again with a yellow `mathbackground`, which paints its layout box. An element has a box in a row exactly when the row draws something red, its boxes hold that ink, they are together what is red and yellow, and each piece of background is in a box of its own. Every case is also laid out inside a sum that breaks around it, and from right to left. `ElementFrameTests.swift` compares `MathLayout.Row.elements` with the pixels a context draws.

### Ink collisions

`src/core/tests/collisions.rs` lays formulas out and fails where the ink of one part covers the ink of another. It fills the shape of each drawing command (glyph outlines, rules, strokes, filled paths and images) on 50 lines to the em and adds up what two commands share. Glyphs of one run are not compared with each other.

- **Formulas.** Seventeen schemata, such as scripts, fractions, roots, fences, enclosures and tables, are filled with 19 parts chosen for ink near their edges, in both directions, with STIX Two Math and with Latin Modern Math. Large operators are also tried inline. All pairs of parts are tried side by side in a row. A schema that sets its second part apart takes six for it (three letters, a fraction, a root and a script), and one that only sets parts side by side takes three, which keeps the test to a few seconds in debug. The formulas of `swift-layout-manifest.json`, `mathml3-attributes.json` and `input-formats.json` are scanned as well.
- **Deliberate overlaps.** Backgrounds, strikes and crossed-out digits are taken out of the markup before layout. The lines of a long division may meet at their corners.
- **Reviewed collisions.** The lists at the end of the test name each formula that may collide, with the reason or the issue. A listed formula that no longer collides fails the test: remove its entry.

### Generated files and pinned versions

`scripts/tests/test_generated_files.py` runs the `--check` of each generator in `tools/rust`, which regenerates in memory and fails when the file in the repository differs: the [operator dictionary](#operator-dictionary), the mathvariant mappings, the mirrored characters and the [crate license report](licenses/RUST-CRATES.txt). A check passes only after it compared, so it fails on a machine that lacks what its generator reads:

- The operator dictionary and the mathvariant mappings need the tables of w3c/mathml-core that [mathml-core-pins.json](../tools/rust/mathml-core-pins.json) pins by revision and SHA-256. `python3 tools/rust/mathml_core.py fetch` downloads them into the gate's cache, each checked against its pin. The gate's setup runs it, so the `provision` lane fetches them before a lane runs.
- The mirrored characters need a Python whose `unicodedata` has the Unicode version that [bidi_mirrored.py](../tools/rust/bidi_mirrored.py) names. Python 3.14 has it, and the gate's tool environment is one.
- The license report needs the pinned Rust's `cargo` and Cargo's copies of the crates in `src/Cargo.lock`, which `scripts/build-rust-core.sh --setup` fetches. The check runs Cargo offline.

`scripts/tests/test_pins.py` compares what several files state. Every build script, workflow, action and manifest that names a Rust version names the one in [rust-toolchain.toml](../src/rust-toolchain.toml), which `scripts/platform_gate.py` reads and rustup uses for a `cargo` that runs in `src/` or below. Every file that names an NDK names the one in `scripts/platform_gate.py`, and the workflows name one Gradle. Every `--features` list names features that the Cargo manifests declare, and `scripts/platform_gate.py` checks the features that `scripts/build-windows.sh` selects. To change a version, change it in each file that the failing test lists.

### Release gate

Run `qk docs check` for documentation changes. A landing of Markdown alone skips the code gate, except for the documents that `queue.unread.exclude` in [queuekeeper.json](../queuekeeper.json) names, which a test or a build reads. When you add a test that reads a document, add the document there. `scripts/tests/test_gate.py` fails for one that is missing, if the source names it in one string.

Maintainers run `qk run gate-platform` and `qk run gate` through [Queuekeeper](https://github.com/vocaro/queuekeeper). The merge queue requires both, and `gate-checks`, which runs the gate's first checks alone: the script tests, the documentation check and the path-case check. Queuekeeper supplies the Python modules for [scripts/gate.py](../scripts/gate.py) and runs the [configured lanes](../queuekeeper.json), including iOS simulator tests, external validation and documentation checks. See [Gate bounds](#gate-bounds) for the timeout measurements.

The merge queue runs each of the three lanes only for a change to a path that one of the lane's `inputs` in [queuekeeper.json](../queuekeeper.json) matches. `gate-checks` takes every path. `gate` takes what the Swift package, the Rust workspace and the validation tools build or test, and `gate-platform` takes what the Android and Windows bindings build or test and what the Rust tests read when they are built for Android, so a change to the Android binding alone does not run the Swift suites. The core, the C interface, the fixtures and [supported-attributes.md](supported-attributes.md), which a test of the core includes, are inputs of both, and so is each script that both run. A change to documentation alone runs none of the three.

An input is a glob of the whole path: `src/core/**` matches every file in the folder, and `src/core/` matches nothing. When you add a file outside the listed paths, add it to the `inputs` of every lane that builds or tests it. `scripts/tests/test_lanes.py` fails for a tracked path that no lane names, and prints the path. It has a list, with reasons, of the paths that only the checks read. It also fails for a file that a Rust source includes with `include_str!` or `include_bytes!` and that is not an input of both lanes that build the Rust tests. The same file fails for a test that no lane of the queue runs, Rust, Kotlin, C# and C++ tests included: `testLanes.selects` names the folders of each lane's tests, and `testLanes.skip` names the tests that are run by hand, with the reason.

The platform gate runs on the primary Mac, where the Android emulator and the Windows test toolchains are installed. It checks the Windows x64 MSVC target with native and Rust backend features using LLVM, runs the C++ and C# portable suites, and on an API 35 arm64 emulator runs the workspace's Rust tests and then the Android binding tests, the latter using the application defaults. The Windows C# cases that need Windows and the three Android on-demand probes are excluded. The gate checks test totals and fails if a suite reports no tests.

The Rust tests are built for Android and run on the emulator [as the hosted Android workflow does](#rust-tests): with the pinned Rust, a warning as an error, and the six fetched fonts and the font oracle required. Tests that do not build for Android fail the gate before the emulator starts, and a test that reads a file the emulator lacks fails on it. The gate builds them without debug information (`CARGO_PROFILE_DEV_DEBUG=0`), which changes no warning and no result. See [Time limits](#time-limits) for what that saves.

Prepare the platform gate Mac with Homebrew LLVM, CMake, .NET 10, Gradle 9.9.1, the Android SDK and NDK from [Android builds](#android-builds), and an API 35 `default` arm64-v8a AVD named `mathml-motif`. A different AVD name can be set in `MATH_MOTIF_GATE_ANDROID_AVD`. The SDK discovery supports the Android Studio SDK and Homebrew command-line tools. Set `ANDROID_HOME`, `ANDROID_NDK_HOME`, or `MATH_MOTIF_GATE_LLVM` (LLVM’s `bin` directory) for other locations. Install Rust’s `x86_64-pc-windows-msvc` and `aarch64-linux-android` targets for 1.95.0. Run `qk run provision` to fetch the test fonts and warm the Android Gradle dependencies by building and testing once using the commands below. The gate starts and stops its own read-only headless emulator, lets `adb` reach no other device, and runs Cargo and Gradle offline. Missing prerequisites or a failed test block landing.

## Android builds

The Android package needs the pinned Rust toolchain with the four Android targets, the NDK, Gradle 9 and the SDK packages `platforms;android-36` and `build-tools;36.0.0`. `scripts/build-android.sh` links the core and [JNI layer](../src/bindings/android/src/main/jni) into `libmath_motif.so` for each ABI under `src/target/android/jni`. Gradle packages the results.

```sh
ANDROID_NDK_HOME=/path/to/ndk scripts/build-android.sh
gradle -p src/bindings/android assembleRelease
```

The release AAR is `src/bindings/android/build/outputs/aar/math-motif-release.aar`. It works with whichever [backends](#native-backends) the native libraries were built with.

To test, on a device or emulator that `adb` reaches:

```sh
ANDROID_NDK_HOME=/path/to/ndk scripts/build-android.sh arm64-v8a
gradle -p src/bindings/android connectedDebugAndroidTest
```

The tests lay out in the fonts of the Swift package's tests and read the core's speech fixture. Those that need a MATH font take STIX Two Math from `src/target/test-fonts`, where `scripts/fetch-test-fonts.sh src/target/test-fonts` puts it, and are skipped without it. `RenderingProbe` writes PNGs of sample formulas for a person to look at; its comment says how. [Rust tests](#rust-tests) says how to run the core's own tests on the device.

### Android Maven publication

The Android Maven coordinates are `com.vocaro:math-motif:VERSION`. The `com.vocaro` namespace corresponds to the publisher's verified vocaro.com domain. The release artifact workflow stages the `release` variant in the Gradle Maven repository, checks the AAR, POM, Kotlin sources, documentation and licenses, and builds and tests the native gallery through that versioned Maven dependency. The published AAR uses the normal Android backend defaults and all four native ABIs.

To reproduce the staging build locally, run the script that the release artifact workflow runs, with the NDK named in `ANDROID_NDK_HOME`:

```sh
scripts/package-android.sh VERSION
```

Replace `VERSION` with the intended numeric release version. The script builds the four ABIs with the default backends and both parsers, generates the matching Rust dependency notices, stages and checks both Maven publications, and writes the archive that a release carries to `dist/math-motif-android.zip`. The separate STIX companion project verifies the pinned font hash and stages an asset-only AAR, including its copyright, license and changelog. Its staging repository is shared with the main publication. To build the native gallery against this local repository, give Gradle the same `-PmathMotifVersion=VERSION` and `-PmathMotifRepository` with the absolute path to `src/bindings/android/build/maven-staging`. Add `-PmathMotifStixCompanion=true` to resolve and draw with the companion.

For publication, register a [Central Portal namespace](https://central.sonatype.org/register/namespace/) for `com.vocaro`, create a [Central Portal API user token](https://central.sonatype.org/publish/publish-portal-api/), and generate a GPG signing key with its public key available as [Sonatype requires](https://central.sonatype.org/publish/requirements/gpg/). Configure the repository's `maven-central` GitHub environment for the `main` branch with these secrets:

- `MAVEN_CENTRAL_USERNAME` and `MAVEN_CENTRAL_PASSWORD` hold the generated user token credentials.
- `MAVEN_GPG_PRIVATE_KEY` holds the ASCII-armored private signing key and `MAVEN_GPG_PASSPHRASE` holds its passphrase.

After the GitHub release artifact workflow succeeds, the [registry publication workflow](../.github/workflows/publish-registries.yml) dispatches [Publish Android packages on Maven Central](../.github/workflows/maven-central.yml) with the stable release tag and the successful artifact workflow run ID. The publisher checks the release ZIP digest and verifies the staged AAR against that ZIP before signing. Central validates the signed bundle and automatically publishes it. The workflow waits for publication, compares the public Maven files with the staged files, and builds and tests the native gallery against the public Maven dependencies. If publication fails, inspect the deployment ID in the job summary and Central Portal before retrying. For a manual retry, dispatch the Maven workflow on `main` with the release tag and the successful run that produced the attached Android ZIP. Use the original run if a later build preserved existing release assets.

### Android platform services

| Work | Android |
| --- | --- |
| Finding the fonts to fall back to | `TextRunShaper`, which names the system's font for a character |
| Reading a font's bytes | `Font.getBuffer`, the mapped file, without a copy |
| Measuring glyphs that are pictures or layers of color | `Font.getGlyphBounds` |
| Markup in encodings other than Unicode's | `java.nio.charset.Charset` |
| Resolving bidirectional character levels | ICU's bidirectional paragraph analysis |
| Optional XML parsing | Android's SDK pull parser |
| Drawing | `Canvas.drawGlyphs`, `drawPath`, `drawRect` and `drawBitmap` |

Shaping and outline measurement stay in the core. The package's tests hold STIX Two Math layouts to the sizes the core gives on the other platforms.

## Windows builds

The [Windows bridge](../src/bindings/windows/native) combines the C interface and the DirectWrite and Direct2D services into `math_motif_windows.dll`. The [C++ header](../src/bindings/windows/cpp) and [.NET library](../src/bindings/windows/dotnet) both call this DLL. From a shell with the Visual Studio C++ tools, CMake, .NET 10 and the pinned Rust toolchain, run the following.

```sh
scripts/build-windows.sh
cargo test --manifest-path src/Cargo.toml --package math-motif-windows
```

The release build script selects the [application defaults](#native-backends). Direct Cargo builds default to the Rust implementations.

The library and its import library are in `src/target/release`. The C++ tests build with CMake, and the C# tests are a program of their own:

```sh
cmake -S src/bindings/windows/cpp -B src/target/windows-cpp -DMATH_MOTIF_LIBRARY_DIR="$PWD/src/target/release"
cmake --build src/target/windows-cpp --config Release
ctest --test-dir src/target/windows-cpp --build-config Release --output-on-failure
dotnet run --project src/bindings/windows/dotnet/MathMotif.Tests
```

On other systems the library is the C interface alone, and the same commands run the tests of both packages that need no font of the system's and draw nothing: parsing, layout in the test fonts, and the core's speech fixture. What DirectWrite and Direct2D do is tested on Windows alone, by GitHub's runners ([the workflow](../.github/workflows/windows.yml)).

### Windows platform services

| Work | Windows |
| --- | --- |
| Finding the math font by name | DirectWrite's font set, by PostScript name |
| Finding the fonts to fall back to | `IDWriteFontFallback::MapCharacters` |
| Reading a font's bytes | The font file's own stream, where DirectWrite has it mapped |
| Measuring glyph ink | `IDWriteFontFace::GetDesignGlyphMetrics` |
| Markup in encodings other than Unicode's | The registry's character sets and `MultiByteToWideChar` |
| XML parsing | XmlLite |
| Optional bidirectional analysis and grapheme segmentation | ICU on Windows 10 version 1903 or newer |
| Drawing | `ID2D1RenderTarget`: glyph runs, with a color font's layers, geometries and bitmaps |

Shaping and mathematics-specific metrics stay in the core. The native and Rust ink backends passed the platform's package tests and the shared geometry comparisons.

The layer is written in Rust, with Microsoft's `windows` crate for the calls, so that it builds with the core into the one library and is checked by the compiler against the same declarations wherever it is built. `src/bindings/windows/native/include/math_motif_windows.h` declares it for C.

Windows native tests run on the GitHub Actions x64 and ARM64 runners. The [Windows workflow](../.github/workflows/windows.yml) tests the SDK and the Rust encoding override, and the [encoding comparison workflow](../.github/workflows/encoding-backends.yml) measures both backends on the same runner. To qualify a topic branch from a Mac checkout, push it and dispatch the Windows workflow with `gh workflow run windows.yml --ref BRANCH`. The results are available in Actions.

## Binding parity

[Binding parity](binding-parity.md) has a row for each capability and a column for each binding: the public names that give the capability in Swift, Kotlin, C++ and C#, or that a binding has none and why. `scripts/tests/test_parity.py`, which the gate runs with the other script tests, reads the public names out of each binding's sources and fails for one that the tables do not list, and for a name in the tables that no source declares. When you add, rename or remove a public name, change the tables in the same commit, and fill in the cell of every binding. The comments in the test say what counts as public in each language, and its readers follow how these sources are written: where one cannot name a declaration, it fails with the file and the line.

## Rust core

The [Rust crate](../src/core) parses markup into a tree. Layout turns the tree into boxes and a display list. Speech walks the same tree independently, so it needs neither fonts nor a drawing context. What both need to know of the tree alone, such as the child a `maction` shows or the columns of a stack, is in [`semantics.rs`](../src/core/src/semantics.rs), which imports neither. All three platform bindings call the core through the [C interface](#c-interface).

The descriptions below assume the standalone Cargo defaults. See [native backends](#native-backends) for the services each application build delegates to the platform.

The [`swift-*` fixtures](../tests/fixtures/core) contain reference measurements and readings from the pre-1.0 Swift engine. The current Swift package uses the Rust core, so it cannot regenerate these independent references.

Module paths such as `layout/table.rs` below are relative to [`src/core/src/`](../src/core/src).

### Font layer

`font` reads the OpenType MATH table with [read-fonts](https://github.com/googlefonts/fontations), with this policy:

- Constants in ems, with Latin Modern–like fallbacks and implausible script percentages replaced.
- Italics corrections, top accent attachments, extended shapes, MathKernInfo and glyph constructions, with at most 64 variants and 32 parts.
- `VariationIndex` deltas from the GDEF 1.3 item variation store, at coordinates normalized with `fvar` and `avar` 1.0. read-fonts parses and evaluates the store; this crate adds the limits and refuses malformed stores and `avar` 2 as a whole.
- Device corrections only with a device scale (`layout::Style::device_scale`), converted back to design units at the actual size, with ppem rounded half up.
- Cambria Math's swapped minimum heights swapped back, as HarfBuzz does.

The reader treats a truncated glyph construction or italics-correction array as missing. It sums variation deltas in read-fonts' 16.16 fixed point.

#### Faces

`font::Face` loads a font from its bytes with [skrifa](https://github.com/googlefonts/fontations): character-to-glyph mapping, advances, vertical metrics, exact ink bounds from the outlines, and the MATH table at the instance's variation settings. skrifa applies the variations to outlines and metrics, `avar` 2 included; the MATH table's own coordinates still come from `fvar` and `avar` 1.0. On Apple platforms the Swift wrapper finds installed fonts with CoreText and passes their bytes; elsewhere the host passes them. skrifa reads no outlines from Apple's `hvgl` table, which has PingFang's: for such a font, and for one of pictures, the host measures the ink (`Face::with_ink`).

`src/core/tests/face.rs` checks every face against CoreText's measurements in `tests/fixtures/core/coretext-metrics.json`, for the project's test fonts and, when installed, the system's STIX Two Math. Tests take STIX Two Math and STIX Two Text from the folder that `MATHML_FONT_DIRECTORY` names when it is set, as on Linux, where `scripts/fetch-test-fonts.sh` fetches release v2.13 b171: the same files as macOS 27's, byte for byte. It also checks every MATH record of STIX Two Math against fontTools's ([external validation](#independently-decoded-font-data)). Regenerate the fixture on a Mac with `qk admit --here -- swift tests/fixtures/core/coretext_metrics.swift > tests/fixtures/core/coretext-metrics.json`.

### Shaping

`text::shape` turns a token's text into positioned glyphs. The default `unicode-bidi` backend resolves levels and visual runs. The core splits the text where the face or script changes, and [harfrust](https://github.com/harfbuzz/harfrust) shapes each piece, at 64 times the font's units per em so that variations keep fractional advances. A `font::FontStack` chooses each character's face: its own faces in order, then a `font::Fallback`. `font::SystemFonts`, behind the default `system-fonts` feature, asks the operating system through [fontique](https://github.com/linebender/parley). fontique is held at 0.13, the last release that builds with Rust 1.95; it reads fonts with its own read-fonts 0.46 and is only handed bytes. Where it knows no font for a character, as for mathematical alphanumerics, the math fonts in `font/fallback.rs` are tried by name.

At script levels 1 and 2, the shaper selects the OpenType `math` script and enables `ssty` for Latin, Greek and common text. STIX Two Math registers its script forms only under `math`. CoreText's automatic `latn` selection would leave those forms unused.

For a right-to-left override (U+202E), the shaper kerns Latin letters in visual order. CoreText uses logical pairs, which can change spacing by about a tenth of an em for “WA”.

HarfBuzz spaces text by the `trak` table of a font that has one and a `STAT`, such as PingFang, and CoreText does not. harfrust has no switch for it, so it shapes with a copy of such a font without the table.

`src/core/tests/shaping.rs` checks 22 cases against CoreText in `tests/fixtures/core/coretext-shaping.json`: glyphs, positions and clusters of the case's own font, and that characters CoreText takes from a fallback fall back here too. Regenerate the fixture on this Mac with `qk admit --here -- swift tests/fixtures/core/coretext_shaping.swift > tests/fixtures/core/coretext-shaping.json`. Without `--here`, [Queuekeeper](https://github.com/vocaro/queuekeeper) may run it on another Mac and mix that Mac's status lines into its output.

### Input formats

Both parsers are enabled by default. Set `MATH_MOTIF_INPUT_FORMATS` to `mathml`, `latex`, or `both` when running `scripts/build-rust-core.sh`, `scripts/build-android.sh`, or `scripts/build-windows.sh`. The selected configuration is part of the Apple build record and Android ABI staging. For instance:

```sh
MATH_MOTIF_INPUT_FORMATS=both scripts/build-rust-core.sh
MATH_MOTIF_INPUT_FORMATS=latex scripts/build-android.sh
MATH_MOTIF_INPUT_FORMATS=both scripts/build-windows.sh
```

For Cargo builds, select `rust-xml` or `native-xml` for MathML and `latex` for LaTeX. Use `--no-default-features` to omit MathML and its XML decoding dependencies, selecting the desired bidi, grapheme and font features explicitly. `encodings` is only needed for legacy XML encodings. For example, from `src/`:

```sh
cargo test -p math-motif-c --no-default-features --features rust-xml,rust-graphemes,rust-bidi --test formats
cargo test -p math-motif-c --test formats
cargo test -p math-motif-c --no-default-features --features latex,rust-graphemes,rust-bidi --test formats
cargo test -p math-motif --features latex --test latex
cargo test -p math-motif --no-default-features --features latex,rust-graphemes,rust-bidi --test latex
cargo tree -p math-motif-c --no-default-features --features latex,rust-graphemes,rust-bidi -e normal
```

The parser entry points select the input format explicitly: Rust `latex::parse` or `mathml::parse`, C `mml_node_parse_latex` or `mml_node_parse`, Swift `MathMLNode.parse(latex:)` or `parse(xml:)`, Kotlin `MathMLNode.parseLatex` or `parse`, C++ `Node::parse_latex` or `parse`, and C# `MathMLNode.ParseLatex` or `Parse`. C and platform bindings report an unsupported error when the requested parser is unavailable. Both parsers produce the same presentation tree for layout and speech.

LaTeX input is UTF-8 math without surrounding dollar signs or document markup. White space between tokens is ignored. Commands and environments outside the subset below are unsupported, and the error names them. Missing or unexpected delimiters and operands, duplicate scripts and malformed UTF-8 give invalid markup errors. Macro definitions and expansion, file inclusion, and document-level commands are unsupported. Parsing is bounded by 4 MiB of input, 64 levels, 20,000 work units and 20,000 output nodes. Inputs that exceed those bounds give limit exceeded errors.

- **Characters:** Unicode alphabetic identifiers, ASCII digits, the operators `+ - = ( ) [ ] , . / * < > | ! : ;`, brace groups and escaped punctuation. Digits with periods between them form one number; any other period is punctuation. `~` is a space, beside the spacing commands `\,`, `\:`, `\;`, `\!`, `\ `, `\quad` and `\qquad`.
- **Scripts:** `^`, `_` and primes (`'`), which are superscripts and join a `^` right after them. Named operators with movable limits use under/over scripts in display style and side scripts in inline style. `\limits` and `\nolimits` after a large operator or named function choose one of them.
- **Fractions and roots:** `\frac`, `\dfrac`, `\tfrac`, `\binom`, `\dbinom`, `\tbinom`, `\cfrac` (with `[l]`, `[c]` or `[r]`), `\sqrt` and `\sqrt[n]`.
- **Delimiters:** those after `\left`, `\middle` and `\right` grow with what they enclose, and `\big`, `\Big`, `\bigg` and `\Bigg` (with `l`, `r` and `m` forms) give fixed sizes. Any of them takes brackets, bars, `/`, `\backslash`, vertical arrows, or `.` for none. A delimiter without such a command keeps its size, as in LaTeX, so it gets `stretchy="false"`.
- **Styles:** `\displaystyle`, `\textstyle`, `\scriptstyle` and `\scriptscriptstyle` apply to the rest of their group, cell, delimited part or root index, and cannot be arguments.
- **Accents:** `\hat`, `\check`, `\tilde`, `\acute`, `\grave`, `\dot`, `\ddot`, `\breve`, `\bar`, `\vec` and `\mathring` keep their size over a wide argument. `\widehat`, `\widetilde`, `\overline`, `\underline`, `\overrightarrow`, `\overleftarrow` and `\overleftrightarrow` stretch with it. So do `\overbrace` and `\underbrace`, after which `^` or `_` is a label above or below in display and inline style.
- **Stacks:** `\overset`, `\stackrel` and `\underset` set their first argument over or under the second. `\xrightarrow` and `\xleftarrow` take an upper label, after an optional lower one in brackets, and are at least as long as their labels.
- **Text:** `\text`, `\mbox`, `\textrm`, `\textbf`, `\textit`, `\textsf` and `\texttt` make `mtext`. White space in the argument is kept, nested font commands combine, and `$...$` is inline math. TeX's quotation marks and dashes are converted, and escaped punctuation and spacing commands work; other commands in text are unsupported.
- **Function names:** `\sin` and its like, and `\operatorname{rank}`, make an upright `mi`. U+2061 (function application) follows it before an operand, and a thin space precedes it after a factor outside scripts, so that `2\sin x` is spaced as in LaTeX. `\operatorname*{argmax}` makes an `mo` with the spacing and movable limits of `\max`.
- **Environments:** `matrix`, `pmatrix`, `bmatrix`, `Bmatrix`, `vmatrix`, `Vmatrix`, `smallmatrix`, `cases`, `aligned`, `gathered`, `split`, `align*`, `gather*` and `array`, with `&` between cells and `\\` between rows; `\substack` stacks lines in script size. A `\\` before the end starts no row. `\\[length]` adds space in `pt`, `em`, `ex`, `pc`, `in`, `bp`, `cm` or `mm`, scaled as in a 10-point document; after a space, `[` is cell content. `aligned`, `gathered` and `array` take `[t]`, `[c]` or `[b]`. `array` takes `l`, `c` and `r` columns, with `|` and `\hline` for lines between cells or for a complete frame. Numbered environments such as `align` are unsupported.
- **Tags:** `\tag{1}` labels an equation (1), and `\tag*{1}` leaves out the parentheses. The label is text, as in `\text`. A tag applies to the whole formula, or to its line in `align*` and `gather*`, and can be anywhere in it outside other environments. It makes an `mlabeledtr` in an `mtable` of `width="100%"` and display style. With a maximum layout width, the label is at the end of the line and the equation is centered in the space beside it; without one, the label is next to the equation. A second tag for the same equation is invalid.
- **Color and enclosures:** `\color` applies to the rest of its group and `\textcolor` to its argument. Colors are the base names of the `xcolor` package with LaTeX's values, `#rgb`, `#rrggbb`, or the `HTML`, `rgb`, `RGB` and `gray` models. `\cancel`, `\bcancel`, `\xcancel`, `\boxed`, `\phantom`, `\hphantom` and `\vphantom` are supported.
- **Symbols:** those of LaTeX and `amssymb` that have a Unicode character, as listed in [the symbol table](../src/core/src/latex/symbols.rs). `\not` negates the operator after it where Unicode has the negated character. `\bmod`, `\pmod`, `\mod` and `\pod` write moduli.

A math alphabet command takes one token or brace group and sets `mathvariant` on its `mi` and `mn` elements. An inner command takes precedence over an outer one.

| LaTeX | `mathvariant` |
|---|---|
| `\mathrm` | `normal` |
| `\mathbf` | `bold` |
| `\mathit` | `italic` |
| `\boldsymbol`, `\bm` | `bold-italic`; numbers, `\nabla` and names such as `\sin` are `bold` |
| `\mathbb` | `double-struck` |
| `\mathcal`, `\mathscr` | `script` |
| `\mathfrak` | `fraktur` |
| `\mathsf` | `sans-serif` |
| `\mathtt` | `monospace` |

Inside `\mathrm`, adjacent letters without scripts form one identifier, so `\mathrm{kg}` is `<mi mathvariant="normal">kg</mi>`. The other commands keep one identifier for each letter. Speech reads the letters without naming their alphabet, and reads an integral with limits as other large operators.

The shared `tests/fixtures/core/input-formats.json` corpus records equivalent formulas and their intended display mode for parser, layout and speech regression tests.

### Parser

`mathml::parse` builds a `mathml::Node` tree using roxmltree by default. The reader is `mathml.rs`, and the tree is `mathml/tree.rs`, which is the same in a build that reads no XML.

- **Encodings:** UTF-8, UTF-16 with a byte order mark or starting with `<`, or the ASCII-compatible encoding the XML declaration names. Malformed bytes are invalid markup. The encodings other than UTF-8 and UTF-16 are encoding_rs's, behind the default `encodings` feature; the Swift package leaves them out, and Foundation decodes those.
- **Entities:** only XML's predefined and numeric references. roxmltree refuses any document type declaration, in every encoding.
- **Tree:** namespaces are dropped, and text is kept only in tokens. An attribute of another namespace than MathML's, XML's (`xml:id`) or XLink's (`xlink:href`) is ignored ([MathML 3 §2.1.6](https://www.w3.org/TR/MathML3/chapter2.html#fund.globatt)). A token's descendants add their text to it, but only its direct children are kept. An `mglyph` marks its place with U+FFFC; a typed U+FFFC is dropped.
- **Limits:** 4 MiB, 64 levels and 20,000 elements (`limits`). The tree is walked and dropped without recursion, so deep markup cannot exhaust the stack.

A `malignmark`'s `token_text_offset` counts UTF-8 bytes in Rust and UTF-16 units in Swift.

### Operator dictionary

`operator::entry(text, form)` returns spacing, properties and the line-break class. The generator writes MathML Core's entries to `src/core/src/operator/core.rs` (1,177 entries, from w3c/mathml-core's `tables/operator-dictionary.html`). `src/core/src/operator/overlay.rs` adds by hand what Core leaves out:

- line-break classes for operators whose spacing alone gives the wrong break priority
- accents
- 56 additional entries, such as `lim` and the combining accents
- inline-axis stretching for those accents

The overlay changes three entries. It spaces `:` as a relation and `\` as a set difference, and lets `|` stretch between operands. [Operator tests](../src/core/tests/operators.rs) document the expected differences from the reference table, including the thin spaces around products such as `×`.

A product is a binary operator under TeX's rule 5, so the minus in `a × −b` is a sign with no space.

For vertical bars, `pair_bars` in [`layout/row.rs`](../src/core/src/layout/row.rs) counts the bars in each bracketed group and in the surrounding row. An even count produces unspaced opening and closing pairs, as in `|x| + |y|`. An odd count keeps relation spacing on all bars, including the inner pair in `{x | |x| < 1}` when written as one row. Explicit `form`, `lspace` or `rspace` attributes take precedence.

To regenerate, from the repository root, with a checkout of [w3c/mathml-core](https://github.com/w3c/mathml-core) at the [pinned revision](../tools/rust/mathml-core-pins.json) and a Python that has the Unicode version of the mirrored characters:

```sh
python3 tools/rust/operator_dictionary.py generate PATH/TO/mathml-core
python3 tools/rust/math_variants.py PATH/TO/mathml-core
python3.14 tools/rust/bidi_mirrored.py
```

The first two refuse a table that differs from its pin. To move to another revision, run `python3 tools/rust/mathml_core.py pin PATH/TO/mathml-core` first, and name the revision in [the license notice](licenses/W3C-LICENSE.txt) and in the crate's copy of it. Regenerating can change layout: review what it changes. With `--check`, a generator writes nothing and [compares](#generated-files-and-pinned-versions).

### Layout

`layout::layout(node, fonts, style)` lays a `mathml::Node` tree out into nested boxes of glyph runs and rectangles. The layout modules handle the following elements and attributes.

- tokens (`mi`, `mn`, `mo`, `mtext`, `ms`) and `mspace`
- rows (`math`, `mrow`, `mstyle`, `mphantom`, `mfenced`, `semantics`, `maction`). `defaults::resolve_marking` gives each `mfenced` the row it abbreviates as its children, so that layout meets the formula's own nodes there and not copies
- inherited attributes: `displaystyle`, `scriptlevel`, `mathsize`, `mathcolor`, `mathvariant`, `dir`
- operator forms and spacing, TeX's rule for unary operators, and the thin space after a function name
- display-size large operators, `mathbackground`, and a result that covers its ink
- vertical stretching (`layout/stretch.rs`): fences, bars and arrows cover the rest of their row, within `minsize` and `maxsize`, by the MATH table's size variants and glyph assemblies, or drawn when the font has neither
- fractions and radicals (`layout/fraction.rs`): `mfrac` with `linethickness`, `numalign`, `denomalign` and `bevelled`, `msqrt` and `mroot`
- ink kept apart (`layout/clearance.rs`): a beveled fraction's slash from a part it would cut through, and a base from the script on its left, compared by the glyphs' outlines
- scripts (`layout/scripts.rs`): `msub`, `msup`, `msubsup` and `mmultiscripts` with the MATH table's cut-in kerns, and `munder`, `mover` and `munderover` with accents, movable limits and horizontal stretching to the widest child, again by variants, assemblies or a drawn bar, brace or arrow
- `mpadded` with relative values and pseudo-units, `menclose` and `merror` (`layout/enclose.rs`)
- tables (`layout/table.rs`, which reads the element, with the grid, the authored column widths, the wrapping of cells, the stretching of operators and the assembly of the box each in a module of `layout/table/`): `mtable`, `mtr` and `mlabeledtr` with row and column spans, `rowalign`, `columnalign`, `align`, spacing, lines, frame, labels on either side, `columnwidth`, `width`, `equalrows` and `equalcolumns`, and cells that are stretchy operators stretched to cover their row or column. A nested table is measured once in a pass, and kept by its `TableId`, which `Rows` gives only to the formula's own tables: never key what layout keeps by the address of a node that may be a copy
- alignment groups in tables (`layout/align.rs`): `maligngroup`, `malignmark` in rows and tokens, `groupalign` on the table, its rows, cells and groups and on `mstyle`, `decimalpoint` and `alignmentscope`, with groups that break across rows aligned as broken
- element boxes: `Formula.elements` and `Line.elements` say where each row draws the elements with an `id` or an `href`. `defaults::resolve_marking` numbers them in document order, each box that is built for one carries a frame (`MathBox::mark`), and the frames travel with their boxes in the display list's groups. The line breaker gives a row that it flattened a frame for each line from the places of its members (`layout/paragraph/assemble.rs`), a table gives each `mtr` its band and a stack its rows, groups and carries. A formula without a marked element builds no frames
- elementary math (`layout/stack.rs`): `mstack` with `msgroup`, `msrow`, `mscarries`, `mscarry` and `msline`, their columns, positions, carries, crossouts and rules, and `mlongdiv` in its ten `longdivstyle`s. A number takes a column for each grapheme cluster, found with [unicode-segmentation](https://github.com/unicode-rs/unicode-segmentation)

#### Line breaking in the core

`layout::lines(node, fonts, style, maximum_width, first_row_maximum_width)` breaks a formula into rows. The following rules apply in `layout/lines.rs`, which has what a laid-out row keeps for breaking, and in `layout/paragraph.rs`, which has the model of a row that may break. The modules of `layout/paragraph/` flatten a row into that model (`flatten.rs`), build the row between two breaks (`assemble.rs`), choose the breaks (`search.rs`), stack the rows (`result.rs`) and hold `layout::lines` itself (`entry.rs`).

- breaks at operators, relations sooner than sums and sums sooner than products, an outer level sooner than an inner, with no break beside a sign, a fence, a script or a function application
- `linebreak` (`newline`, `nobreak`, `goodbreak`, `badbreak`) on `mo`, `mspace` and `mstyle`, `linebreakstyle` and `infixlinebreakstyle` (`before`, `after`, `duplicate`), `linebreakmultchar` and `lineleading`
- `indentalign`, `indentshift` and their `first` and `last` forms, and `indenttarget` with `indentalign="id"`; a display formula indents rows after its first by an em
- `mtext` breaking between words, only at U+0020 spaces. The words of left-to-right text are cut from the whole of it shaped. Text with anything that runs right to left (`layout/logical.rs`) breaks in logical order, and each row is shaped from its part of the text with the levels the whole paragraph gives it, in its own visual order. Trying rows shapes text over and over, so one layout pass can exhaust `limits::TEXT_WORK`. An `mtext` of 2,000 short Hebrew words that must break is refused as `LimitExceeded`
- a row base of a script, which breaks with its scripts held to it
- a row with a background, `mpadded` and `merror` content, and the row base of an under- or overscript, each rebuilt around the part of its content on each row, a stretchy annotation stretched to that part
- a bracket pair that ends up on one row, sized to that row
- wrapping (`layout/wrap.rs`): a fraction's parts, a radicand, enclosed content and table cells too wide for the line stack into rows inside them, and a row of the other direction is broken before it becomes one unit. The formula is laid out again until what wraps leaves room for what stands beside it: narrower where a row still overflows, each part with its own width when one shared width cannot choose which should wrap, and wider again where it wrapped further than the line asked. A `fit` column fills the line, and a percentage table `width` is relative to it
- `maxwidth` on `math`, and the width of the widest unit that cannot break

#### Operator forms and images

An operator in a script position after the base takes postfix form under MathML Core. Its spacing and accent flags come from the postfix entry: `^` and `_` are infix operators but postfix accents.

For `mglyph`, the host fills `Style::images` with sizes and optional metrics keyed by `src`. The core places the image in the display list and the host draws it. If `src` is present but unresolved, layout falls back to `alt`. Only an element without `src` can use MathML 2's `fontfamily` and `index`. The core checks the font stack and `Fallback::face_named`. `SystemFonts` matches family names, while CoreText also recognizes full and PostScript names.

[Image operators](user-guide.md#image-operators) stretch or grow as a unit only when their attributes request it. The Rust implementation in [`layout/image.rs`](../src/core/src/layout/image.rs) does not kern an `alt` on a background with its neighbors.

#### Styling and regression fixtures

`Style::script_forms` enables the font's `ssty` forms at script levels by default (see [Shaping](#shaping)). The reference layout tests disable these forms to match the STIX Two Math glyphs in the fixtures.

`length` parses MathML lengths, `display::Color::parse` parses colors and `variant` applies `mathvariant`. The [variant generator](../tools/rust/math_variants.py) writes MathML Core's mappings, including the Arabic mathematical alphabet and bold digamma, to [`variant/core.rs`](../src/core/src/variant/core.rs). Where no font has the Arabic mathematical symbol a letter maps to, layout draws the letter.

[Layout tests](../src/core/tests/layout.rs) compare 656 reference formulas, including wrapped rows, alignment groups, elementary math, images and bidirectional text. They check formula and row metrics, the widest unbreakable unit and the positions of marked backgrounds and strokes within 0.01 point. Cases with different operator spacing are covered separately by the [operator tests](../src/core/tests/operators.rs).

Layout recurses once per level of markup up to `limits::DEPTH`. See [worker stack coverage](#worker-stack-coverage) for how the core handles deep formulas on small stacks.

### Speech

`speech::read(node, locale, catalog)` returns a [spoken description](user-guide.md#spoken-readings) and a single `Reading::language` tag. The host chooses a voice for that language.

- **A host's vocabulary** implements the `speech::Vocabulary` trait and goes into a `speech::Catalog` for the calls that use it, under the [extension contract](user-guide.md#custom-vocabularies). A trait object stands where Swift has a type. One difference: `primed` and `carries` have defaults, made of the vocabulary's own words, so a host need not write them. There is no counterpart of `MathRegionalVocabulary`; a vocabulary may call the built-in ones.
- **The flat form** of a vocabulary is the one that a host has when it is not written in Rust: each word by its `speech::WordId`, and one function that composes every `speech::Phrase` from its parts, a number and a flag. `Vocabulary::word`, `is_before`, `ordinals` and `compose` give any vocabulary in that form, and a `speech::FlatVocabulary` is a vocabulary that is given in it. The two tables in [`speech/flat.rs`](../src/core/src/speech/flat.rs) define both: add a word there, and a phrase there with its function in `Vocabulary`. `MMLWord` and `MMLPhrase` of the C interface have the same values at the same numbers, and the C crate does not compile, or its tests fail, until they do.
- **Locales** are BCP 47 tags, or POSIX or ICU identifiers. A three-letter language code becomes the two-letter one where Foundation's does. Grandfathered tags such as `i-klingon` are English. `en-Latn-GB` selects `en` because the catalog requires an exact match before falling back to the base language.
- **Bounds** limit traversal by node count, depth and text length. The reader omits content beyond these limits and uses the same stack management as layout.
- **Digits** in a stack are named in every script, by Unicode's Numeric_Value (`speech/numbers.rs`).
- **Large operators** are those of this crate's operator dictionary.

[Speech tests](../src/core/tests/speech.rs) compare 730 reference formulas in all six built-in vocabularies, with cases covering each word.

#### Testing custom vocabularies

`SpeechVocabularyAPITests` imports the public API without `@testable`. Its synthetic `qaa` provider independently supplies every term and required composition, including a non-space joiner, count templates, nested fraction/root/power boundaries, accents, prime sequences, carry-group composition, and stack geometry. `qaa` belongs to the [private-use language range in RFC 5646 §2.2.1](https://www.rfc-editor.org/rfc/rfc5646.html#section-2.2.1); the sentinel fixture is not a natural-language translation. A `qaa-ZZ` regional fixture changes symbols and power composition. Tests cover exact script/region matching, base and whole-English fallback, malformed/incomplete providers, first-registration precedence, per-call isolation, selected voice tags, and literal author `mtext`/`ms`/image `alt` words. Existing token normalization and mathematical-symbol naming remain.

`SpeechLocaleBoundsTests` exercises source node/depth/text budgets, stack group collection, and small thread stacks for that complete fixture, its region, `en-GB`, and English fallback. The existing five-language phrase fixtures continue to pin all unqualified default readings.

For a change to spoken wording, check the [source audit](speech-wording-audit.md) and regenerate the [native-speaker review packet](speech-wording-audit.md#review-material) on a Mac with STIX Two Math installed. The generator builds the macOS core and writes readings, images, a checklist and one standalone HTML review packet per language to `.build/speech-review/`. Each `review-<language>.zip` contains the standalone HTML, sharing instructions, and an optional structured response form.

```sh
python3 tools/speechreview/generate.py
```

For a returned structured response, compare it against the original generated JSON form with `python3 tools/speechreview/collect.py .build/speech-review/response-fr.json returned-response.json`. This checks the declared language, revision, fingerprint, case identifiers, reviewer consent and required response fields. It does not establish linguistic approval. Keep responses and attribution in accordance with the reviewer’s agreement.

### Display list

`display::DisplayList` is what a layout draws, in points with y up: glyph runs naming their face, filled rectangles, stroked or filled paths, dashed paths and image placeholders, nested in offset groups as boxes are in the engine. A group also has the frames of the marked elements that its box is for, which `display::frames` finds with their final places. `geometry` holds the points, rectangles, transforms and paths; rounded rectangles, ellipses and arcs become cubic Béziers, so any renderer can draw them.

## C interface

A static and a dynamic library, `math_motif_c`, with one header, [`include/math_motif.h`](../src/capi/include/math_motif.h), which documents every function. It is for hosts in any language that can call C. The Swift package is built on it (see [Apple builds](#apple-builds)), and so are the packages for [Android](user-guide.md#android), through a JNI layer, and for [Windows](user-guide.md#windows).

A host:

1. makes an `MMLFace` from a font file's bytes, and `MMLFonts` from its faces and a fallback: the operating system's, or the host's own functions;
2. parses markup into an `MMLNode`, builds one, or hands a tree of its own over through an `MMLTree`;
3. lays it out with an `MMLStyle`, to a width, into an `MMLLayout`;
4. draws each row's `MMLCommand`s: glyphs, rectangles, paths and images, in points with y up, with the bytes, index and variation settings of the layout's own faces;
5. finds where a row drew the elements that have an `id` or an `href` with `mml_layout_elements`, to follow a link or outline a part;
6. reads it aloud with `mml_node_read`, in a built-in vocabulary or its own.

[`examples/describe.c`](../src/capi/examples/describe.c) does all of it but the drawing.

Collect `mglyph` sources from the tree and supply each image's metrics by `src` before calling layout. The Swift wrapper does this through the app's image provider. Text offsets in the C interface count UTF-8 bytes. Swift, Kotlin and C# offsets count UTF-16 units: `mml_tree_set_token_text_offset_utf16` takes those, and `mml_node_child_token_text_offsets_utf16` returns them for all the children of a token at once.

### Handing a tree over

A host with a tree type of its own, as each binding has, hands it over through an `MMLTree` and not node by node. The tree applies the bounds on untrusted input, the `MML_LIMIT_*` numbers of the header, and the core's rules about what is neither drawn nor read: of `none`, `mprescripts` and an annotation it keeps the name alone, and of a `semantics` the children up to the one that stands for it and the annotation of Presentation MathML that may be drawn in that one's place. The rules are in [`semantics.rs`](../src/core/src/semantics.rs), and the bounds in [`limits.rs`](../src/core/src/limits.rs), where [`src/capi/src/limits.rs`](../src/capi/src/limits.rs) states them for the header and fails to compile when one differs.

The host's part is one loop, which names no element and no bound:

```c
// Opens `node`, and gives it what it has.
static bool opens(MMLTree *tree, const HostNode *node) {
    if (!mml_tree_open(tree, node->name)) return false;
    for (size_t index = 0; index < node->attribute_count; index++)
        mml_tree_set_attribute(tree, node->attributes[index].name, node->attributes[index].value);
    mml_tree_set_text(tree, node->text);
    if (node->has_offset) mml_tree_set_token_text_offset(tree, node->offset);
    return true;
}

MMLTree *tree = mml_tree_new();
if (opens(tree, root)) push(root);
while (!is_empty()) {
    Frame *top = last();
    if (top->next < top->node->child_count && mml_tree_wants_child(tree)) {
        const HostNode *child = top->node->children[top->next++];
        if (opens(tree, child)) push(child);
    } else {
        mml_tree_close(tree);
        pop();
    }
}
```

The loop keeps its own stack, because a host's tree may be deeper than the thread has stack for. Lay out `mml_tree_node` only if `mml_tree_is_whole`, and report `MML_STATUS_LIMIT_EXCEEDED` otherwise. A reading takes the tree as it is. `mml_tree_source` lists the `src` of each `mglyph` that the tree kept, for the host's images.

### Building the C library

From `src/`, on a Mac:

```sh
cargo build --release --package math-motif-c
cc -I capi/include capi/examples/describe.c target/release/libmath_motif_c.a \
    -liconv -framework Foundation -framework CoreText -framework CoreFoundation -lobjc -o describe
./describe /System/Library/Fonts/Supplemental/STIXTwoMath.otf
```

On other systems, `cargo rustc --release --package math-motif-c --lib --crate-type staticlib -- --print native-static-libs` lists what to link with the static library. The standalone core and C interface are also built in Linux, Android, Windows, and WebAssembly CI. `--no-default-features --features rust-graphemes,rust-bidi,rust-xml` leaves out the search of the system's fonts and legacy encoding tables, for a host that has its own. On Apple, Android or Windows, `--no-default-features --features native-graphemes,rust-bidi,rust-xml` uses the platform's Unicode segmentation. Android and Windows also support `native-bidi`. Apple and Windows support `native-xml`; the Android native XML option is specific to the Kotlin package, which supplies its parser. The `native-ink` feature requires an ink callback in every `MMLFontData` and is intended for hosts with an appropriate font service. See [native backends](#native-backends).

Build with `panic = "unwind"`, which the workspace's release profile states: the interface catches a panic and returns `MML_STATUS_INTERNAL`, NULL or zero, where `abort` would end the host's process.

### Adding to the C interface

Two rules keep a host's mistake, or a defect in the library, from being undefined behavior. The tests hold every function to both.

- The whole body of a function that C calls is one `guard!`, from [`common.rs`](../src/capi/src/common.rs), with what the function returns for a defect as its first argument. That value clears whatever the function hands out through its arguments. This applies to the exported functions of `src/capi` and `src/bindings/windows/native` and to the callbacks that they pass to a host.
- An enum whose value a host supplies, in an argument, in a structure that the host fills or as what its callback returns, is declared as `u32` and converted with the function that `numbered!` gives the enum. Name the enum in `[export] include` of [`cbindgen.toml`](../src/capi/cbindgen.toml) where no other declaration uses it, or the header leaves it out. An enum that only the library writes stays an enum.

Call a host's callback with no lock held, so that the callback may call the library.

### Regenerating the C header

[cbindgen](https://github.com/mozilla/cbindgen) writes the header from the sources, and a test fails when it is out of date. After changing the interface, run this from `src/`.

```sh
UPDATE_HEADER=1 cargo test --package math-motif-c --package math-motif-windows --test header
```

### Interface version and build features

`MML_ABI_VERSION`, in [`version.rs`](../src/capi/src/version.rs), numbers the interface that `math_motif.h` and `math_motif_windows.h` declare. `mml_abi_version` returns the number that the library was built with. A host compares the two before any other call, as `describe.c` does, because a structure of another version may have another layout.

Raise the number with every change of what either header declares, then regenerate the headers. A `header.abi` file beside each header's test records the number and a hash of the declarations, and the test fails, and says what to do, when the declarations change and the number does not. `UPDATE_HEADER=1` writes no record for a changed header under a number that is already recorded. Comments and spacing are not part of the hash, so a corrected comment needs no new number.

`mml_version` returns the library's version, such as `2.0.1`. `mml_features` returns what the library was built with, as a sum of the `MMLFeature` bits: the parsers it has, the legacy encodings, the search of the system's fonts, and the [backends](#native-backends) it leaves to the platform. Every language can test a bit without parsing or freeing anything.

Each binding asks the library for its interface once, before anything else crosses into it, and refuses another number with a message that names both:

| Binding | The number it needs | A library with another number |
| --- | --- | --- |
| Swift | `RustCore.interfaceVersion` | Ends the process at the first parse, layout or reading, because the library is linked into the app. |
| Kotlin | `Native.INTERFACE_VERSION` | Throws `UnsatisfiedLinkError` when the library loads, as for one that cannot be loaded. |
| C++ | `MML_ABI_VERSION` of the header it is compiled with | Throws `LayoutError` from every parse, layout, reading and vocabulary. |
| C# | `Native.InterfaceVersion` | Throws `TypeInitializationException` from every call into the library, with the message in its inner exception. |

A library without `mml_abi_version` fails as any library that lacks a function does: at the link in Swift and C++, and with the function's name in Kotlin and C#.

### C interface tests

The [Rust tests](#rust-tests) include the C interface. [`interface.rs`](../src/capi/tests/interface.rs) compares layout and speech results across the C and Rust APIs. It also exercises host-supplied vocabularies, the built-in vocabularies handed back as a host's, fallback faces, images, resource lifetimes, numbers that are no value of an enum, callbacks that lay out with their own face, and objects shared by several threads. [`program.rs`](../src/capi/tests/program.rs) compiles the header as C99, C17 and C++11 and runs the example with the system C compiler.

[`tree.rs`](../src/capi/tests/tree.rs) hands trees over through an `MMLTree` as a binding does. It compares what the tree keeps with the core's rules written out apart from it, lays out and reads what is kept beside the whole tree, and takes a tree to each bound and one past it.

[`guard.rs`](../src/capi/tests/guard.rs) reads the sources of both crates and fails for a function that C calls whose body is not one `guard!`, and reads the headers and fails for an enum that a host supplies. [`panics.rs`](../src/capi/src/panics.rs) makes each function of the header panic and checks what it returns and that the library still works. A new function needs a line there. [`structures.rs`](../src/capi/tests/structures.rs) compares the size of each structure and the place of each field with what the system C compiler makes of the header, and with the numbers that a 64-bit system has.

## Native backends

Application builds use public SDK or operating-system facilities when they provide the behavior Math Motif needs and achieve comparable performance. This reduces the code and data distributed with an app and allows the platform to make use of its font and text services. The mathematical layout engine, MathML semantics, operator dictionary, and mathematical speech remain shared.

Every proposed replacement must pass the relevant functional tests and be measured against the Rust implementation on the target platform, with the same workload, fonts, toolchain and OS. [Platform baselines](performance.md#platform-baselines) provide reference sizes and timings. In a controlled comparison, a reproducible regression of about 20 percent in representative end-to-end latency or throughput is a starting point for retaining the faster implementation; the absolute cost, size savings, memory and API availability also determine the default. Add component-specific workloads when the shared formulas do not exercise the affected work.

The application build scripts accept independent `auto`, `native`, and `rust` selections for each supported service. The application defaults are:

| Service | Apple | Android | Windows |
| --- | --- | --- | --- |
| Legacy XML encoding | Native | Native | Native |
| Grapheme segmentation | Rust | Rust | Rust |
| Bidirectional analysis | Rust | Native | Rust |
| XML parsing | Native | Rust | Native |
| Glyph ink measurement | Native | Rust | Native |

A build using the complete set of Rust alternatives can be requested with:

```sh
MATH_MOTIF_ENCODINGS=rust MATH_MOTIF_GRAPHEMES=rust MATH_MOTIF_BIDI=rust \
    MATH_MOTIF_XML=rust MATH_MOTIF_INK=rust scripts/build-rust-core.sh
```

Use the same variables with `scripts/build-android.sh` or `scripts/build-windows.sh`. Standalone Cargo builds use the Rust implementations by default, and Linux CI explicitly exercises them together. The application bindings still use the platform's font discovery and graphics APIs to draw.

The [performance report](performance.md#backend-comparisons) gives the measurements behind these choices.

### Build-time encoding selection

Application builds have a configurable legacy XML encoding decoder. Select it with the environment variable `MATH_MOTIF_ENCODINGS` when building from a checkout:

| Selection | Behavior |
| --- | --- |
| `auto` (default) | Use the platform's selected default, currently the native decoder on each platform. |
| `native` | Use Foundation, Java Charset, or Windows code pages. |
| `rust` | Use the Rust core's `encoding_rs` tables for supported legacy encodings. |

```sh
MATH_MOTIF_ENCODINGS=rust scripts/build-rust-core.sh
MATH_MOTIF_ENCODINGS=rust scripts/build-android.sh
MATH_MOTIF_ENCODINGS=rust scripts/build-windows.sh
```

On Apple, the Swift wrapper asks the linked core with [`mml_features`](#interface-version-and-build-features) whether the core decodes legacy encodings. The Kotlin package asks the loaded library the same way, so Gradle needs no setting. `scripts/build-android.sh` records its selection in the generated JNI directory, and rebuilds previously built ABIs when switching selections. Windows can also select the Cargo feature `rust-encodings` directly when building the `math-motif-windows` package. Switch back with `MATH_MOTIF_ENCODINGS=native` and repeat the build command. Published Apple archives use the native default. Standalone Rust and C builds continue to use their Cargo feature defaults.

The legacy character set names and mappings are those of the selected decoder, so they can vary between implementations and OS versions. The shared XML parser enforces the same MathML tree contract, input limits and rejection of document type declarations in both configurations.

### Build-time grapheme segmentation selection

Extended grapheme clusters are used for stack columns, fences, spoken characters and locale matching. Select their implementation with `MATH_MOTIF_GRAPHEMES=auto|native|rust` in the same build scripts as the encoding decoder. The two selections are independent. `auto` currently selects Rust on every platform. The standalone Rust and C packages enable `rust-graphemes` by default; to build without its Unicode tables, select `--no-default-features --features native-graphemes,rust-bidi,rust-xml` on a supported platform.

The native options use CoreFoundation composed-character ranges on Apple and the public ICU character break iterator on Android and Windows. Android's API is available from API 31, the package's minimum. The Windows native option requires Windows 10 version 1903 or newer, which provides the combined ICU library. The Rust option supports the package's full OS range and uses the same pinned Unicode rules across platforms. Native boundary rules can differ according to the OS Unicode version and character range API.

### Build-time bidirectional analysis selection

The core resolves embedding levels for each paragraph, resets trailing whitespace and controls on wrapped lines, and orders runs before shaping. Android and Windows provide the public ICU bidi APIs. Select the implementation with `MATH_MOTIF_BIDI=auto|native|rust`. Android defaults to native ICU, while Windows defaults to Rust to preserve support for Windows 10 releases before version 1903. Apple's SDK exposes direction through shaped CoreText runs. The public API lacks an operation for resolving the complete embedding levels independently of shaping, so Apple always uses the Rust implementation. Direct Cargo builds select `rust-bidi` or `native-bidi` in the same manner as grapheme segmentation.

### Build-time XML parser selection

The Rust parser and native streaming parsers share the same bounded byte decoding and MathML tree contract. `MATH_MOTIF_XML=auto|native|rust` selects the parser independently of the encoding and Unicode backends. The native options use Apple's libxml2 reader, Android's SDK pull parser in Kotlin, and Windows XmlLite. `auto` selects the native parser on Apple and Windows, and Rust on Android. In the Android application build the native parser is hosted by the Kotlin binding; standalone Rust and C builds use the Rust XML parser by default.

### Build-time glyph ink selection

Apple and Windows application builds can measure every glyph's ink through the same native font object used to draw it, which is the default on those platforms. Set `MATH_MOTIF_INK=auto|native|rust` independently of the other backend selections. The native option uses CoreText glyph rectangles or DirectWrite design glyph metrics. The native build omits Rust's outline reading code; the font host must supply a measurer when loading each face. The host also supplies glyph outlines through `MMLFontData.outline`, which Apple reads with `CTFontCreatePathForGlyph` and Windows with `GetGlyphRunOutline`. The core uses them to draw a radical sign and its bar as one shape and to place a root's index. Without them, the sign and bar are drawn apart and the index stays where the font's MATH constants put it. Rust remains the standalone default and continues to measure outlines, with native callbacks available for glyph types that the Rust outline reader does not support. Android retains Rust outline measurement because its SDK glyph measurements did not meet the existing layout precision tests.

### Font discovery and shaping

Native font discovery and fallback are already standard on the application platforms. Their Rust alternative requires a way to give the native renderer the exact faces selected by the Rust font resolver. The remaining font-data code reads OpenType MATH tables, character-to-glyph mappings, variation coordinates, and design metrics for those same faces. Native ink measurement removes the outline-measuring portion while retaining the other font-data services needed by layout and shaping.

The shaping engine needs per-glyph source clusters, explicit direction and script, surrounding text, and the OpenType `ssty` feature under the `math` script. Android's SDK [`PositionedGlyphs`](https://developer.android.com/reference/android/graphics/text/PositionedGlyphs) provides glyph IDs, positions and selected fonts. The source cluster array is absent. Apple's CoreText automatically determines the script, which prevents `ssty` from applying to STIX Two Math's Latin characters. DirectWrite has richer shaping interfaces, including script analysis and glyph cluster mapping. A candidate would need to preserve the math-script feature selection and the cluster semantics used for alignment and wrapping. The shared Rust shaper remains necessary for consistent output across these platforms. A compatible replacement can be measured using the same package probes and shaping fixtures.

## Worker stack coverage

Layout and speech recurse once per level of markup. When the calling thread has less than 256 KB of stack left, `limits::with_stack` can continue on a 2 MB segment. On Android and Apple platforms the core first checks the thread’s own stack. This avoids allocating a new segment for every formula on systems where `stacker` cannot find the stack bounds.

Android's runtime refuses calls into Java from a stack outside the thread's own stack. If a callback starts on a separate segment, the JNI layer makes the call on another thread.

`WorkerDepthTests` asserts these 64-level shapes on an **exactly 512 KB** worker in debug and release, against an 8 MB reference worker. Leaves are `mi` containing `x`; structural siblings are `mn` containing `1`. Fixtures use the default math font, 12-point style, default attributes, no images and unconstrained width. Geometry, drawing-item counts, ink bounds, a 128×128-pixel rendering and all five base-language readings are compared with the reference and repeated runs.

| Shape | Wrappers above the leaf |
| --- | --- |
| Single-child `mrow`, `msqrt`, `mstyle`, `mpadded`, `semantics` | 63 |
| Numerator-nested `mfrac`, base-nested `msup`, radicand-nested `mroot` | 63 |
| Single-cell `mtable` → `mtr` → `mtd` | 21 tables (63 element levels) |
| Script-nested `msub`, base-nested `munderover` | 48, plus 15 outer `mrow` |

Additional fixed 64-level tests cover the same shape matrix with inherited `dir="rtl"`, and RTL table alignment through 58 nested rows, including a wrapped neighboring-element target. Geometry, drawing-item counts, ink, pixels and all five base-language readings match the 8 MB reference on an exactly 512 KB worker, including repeated runs. Generated sign reflection keeps the font's glyph runs and introduces no extra drawing-tree depth.

The same shapes are laid out and read on exactly 128 KB and 256 KB stacks too, in debug and release, and compared with the 8 MB reference.

[LineBreakingFuzzTests](../tests/apple/LineBreakingFuzzTests.swift) flags generated layouts with more than 100,000 drawing items. That threshold is a test assertion. The [user guide](user-guide.md#bounds-and-limitations) lists the limits enforced during layout.

### Measuring worker depth

Set `MATHML_MEASURE_WORKER_DEPTH=1` to report the deepest successful pure chain in each fixture; it does not replace the assertions of the 64-level mixed-shape matrix. After integration changes, run it with each complete suite and retain the output for the actual compiler/platform. On iOS the flag must reach the test process: a plain `xcodebuild test` skips `testMeasureWorkerDepth`, so pass it with xcodebuild's `TEST_RUNNER_` prefix.

## Bidirectional text regressions

`BidiTextTests` uses the original purpose-built `MathMLBidiTest.ttf` fixture, generated by [generate_font.py](../tools/biditext/generate_font.py) with fontTools 4.66.1. Its design units are 1,000 per em, character advances 500, and space advances 250. Glyphs are rectangles with known extents; Arabic `isol`, `init`, `medi` and `fina` substitutions have distinct glyph IDs. The fixture and generator are dedicated to the public domain under CC0 1.0.

The assertions were written from the [Unicode Bidirectional Algorithm](https://www.unicode.org/reports/tr9/) rules: word ranges are selected in logical order, numbers keep their internal left-to-right order inside RTL, odd embedding levels reverse the Hebrew letter runs and word placement, brackets mirror at odd levels, and embedding/isolate context survives a soft line boundary. They explicitly list expected visual glyph sequences; they do not derive expected results by invoking the library or another CoreText line. The Arabic sequence `بت تب` has initial then final forms in each two-letter word, giving the visual glyph sequence `beh.fina`, `teh.init`, space, `teh.fina`, `beh.init`. The final word stays on the next logical line.

The fixture checksum is pinned. The core resolves direction for the full token before selecting lines. A control opened before the line can still affect its contents. Breaking at logical word boundaries preserves combining sequences and Arabic joining within a word. See [Shaping](#shaping) and [Line breaking](user-guide.md#line-breaking).

Regression coverage includes exact advances, neutral punctuation, bracket mirroring, embedded numbers, RLO/PDF, LRI/PDI, NBSP and narrow NBSP, fallback-font ink containment, formula neighbors, author paragraph-edge spaces, numeric parentheses in an inherited RTL stack, and consistency of the reported minimum wrapping width. System fallback font shapes are deliberately not used as a glyph-ID oracle.

Mixed-token cases also give inline images known widths and baseline offsets. For the RTL line `אב [13-point image] גד`, the two 20-point Hebrew words and two 5-point spaces produce a 63-point line; its image occupies x = 25 through 38, between the reversed visual words. Adjacent 11-point and 17-point images appear physically in reverse order under RTL while keeping their logical source ownership. Tests cover decorated Arabic fallbacks, explicit LTR token overrides, RLO across an image line, authored edge spaces and image offsets above and below the baseline. Separate integration tests compare repeated layouts and complete versus per-row bitmap drawing, verify wrapped token marks, and retry the reported minimum after removing a smaller authored cap.

`RTLSchemaTests` checks numeric component placements, sign contours, Arabic/Hebrew and mixed nesting, token shaping, explicit table marks, wrapping minima and ink containment with STIX and a non-MATH fallback font. `MathKernTests` independently checks physical RTL corners with synthetic font data. `WorkerDepthTests` compares the 64-level RTL schema matrix on exact 512 KB and 8 MB stacks, including geometry, drawing items, ink, pixels and all base-language readings.

### Elementary math regressions

`ElementaryMathTests` verifies the physical policy under inherited LTR and RTL contexts:

| Requirement | Coverage |
| --- | --- |
| Column coordinates and alignment | Every `stackalign` and `charalign`, signed positions and group shifts, source operator order, Arabic digits and inherited decimal separators. |
| Carries and rules | Every compass point, overridden carry locations, all crossout slopes, asymmetric overhang and ink containment. |
| Long division | Every supported frame with numeric operands; inherited Arabic/Hebrew mixed token operands and carries, explicit token overrides, frame separators and ink containment. |
| Speech | Identical logical stack coordinates in all five base languages and identical division frame coordinates under either direction. |

`DirectionalityScopeTests` checks that invalid direction attributes on table, row, cell and style contexts retain inherited RTL alignment policy, while a valid LTR override changes back to LTR column and group progression. `BidiTextTests` checks logical token wrapping with paragraph bidi context and numeric parentheses in an RTL stack. These tests verify the supported token and elementary scope; separate `RTLSchemaTests` cover structural RTL layout.

## External MathML validation

The harness checks selected standards cases, font data, and real-world inputs.

### Pinned standards subset

[`ExternalFixtures/manifest.json`](../tests/fixtures/ExternalFixtures/manifest.json) contains **81 individual numeric assertions from five WPT files**, at revision `38d608e1005d6d7f0fecefb3b7b14109ab3c3b1d`. Cases cover fraction/stack parameters, script shifts/gaps, under/over limits, and radical parameters. This is a count of assertions, not 81 distinct upstream HTML documents.

[`supplemental.json`](../tests/fixtures/ExternalFixtures/supplemental.json) adds eight checks from two more WPT files at that revision: six grouping-operator spacing cases and two table-cell `mrow` equivalences. The original Ahem font is included unchanged for operator measurements. Source markup, hashes and transformations are recorded separately from the 81-case numeric manifest. These checks run in the same `ExternalValidationTests` class; set `MATHML_EXTERNAL_SUPPLEMENT_REPORT` to export their measurements. Their expectations are upstream geometry assertions, not library baselines.

Each case carries its upstream provenance (file, revision and test identifier), and the original upstream HTML files and BSD license are included. Thirty-six purpose-built fonts are repackaged from WOFF as sfnt using fontTools, with unchanged MATH bytes and glyph metrics, and recorded with their PostScript names. No STIX font is distributed.

CSS backgrounds become MathML `mathbackground`; CSS `mspace {font-size:10px}` becomes `mathsize="10px"`. These measured rectangles have the same geometric meaning as the upstream DOM boxes. The two measured backgrounds are red and blue. For measurements the library's foreground glyphs/rules are drawn transparently in an extra pass; the ordinary opaque draw still supplies bounds checks and gallery images.

Coordinates in reports are points/CSS pixels, relative to the baseline, with **y down**. This requires negating CoreGraphics y-up top/bottom coordinates. The 1-point upstream tolerance is retained; it exceeds the 0.25-point raster quantization.

The manifest explains exclusions for CSS and DOM integration, MathKernInfo, operator spacing, delimiter sizing and stretchy-arrow labels. The numeric subset also excludes one symbolic radical-width assertion and table spans. `MathKernTests` and `TableSpanTests` cover kerning and spans independently. See [Supported markup](user-guide.md#supported-markup) for the operator and script policies.

`reviewed-outcomes.json` records known discrepancies with their classification and observed values. Set `MATHML_STRICT_EXTERNAL=1` to check the upstream expectations even for those cases.

### Batch rendering and reference gallery

Run from the repository root on supported macOS/Xcode:

```sh
swift run MathMLExternalRender \
  tests/fixtures/ExternalFixtures/manifest.json external-validation-output
```

The renderer exports PNGs and `mathmotif.json`: root width/ascent/descent, rows, unbreakable width, ink bounds by color, measured background rectangles, readings, clipping observations, registered font identity, platform, a hash of the input manifest, and the actual baseline origin in each PNG's pixel coordinates. Per-case errors, the batch raster budget and the distinct measurements are kept separate: ink bounds, advances and reference boxes are different quantities, and an oversized image is rejected by the batch raster budget rather than drawn.

The reference adapter uses pinned Playwright **1.62.1**, including its pinned browser revisions. Install Node 20+ and pnpm, then:

```sh
cd tools/externalvalidation
pnpm install --frozen-lockfile
pnpm exec playwright install chromium
cd ../..
node tools/externalvalidation/references.cjs \
  tests/fixtures/ExternalFixtures/manifest.json external-validation-output chromium
```

Use `firefox` or `webkit` as the final argument after installing those Playwright engines. The published reference results cover Chromium only. The tool loads every fixture font explicitly before measuring, parses input as XML into an isolated DOM, and reports anything the adapter cannot reproduce as a per-case reference error rather than a library failure; its allowlist admits only MathML presentation elements and attributes.

Use a Python 3.14 virtual environment for the gallery, which imports the shared toolkit.

```sh
python3.14 -m venv /tmp/mathml-validation-venv
/tmp/mathml-validation-venv/bin/pip install -r tools/externalvalidation/requirements.txt
/tmp/mathml-validation-venv/bin/python tools/externalvalidation/gallery.py \
  tests/fixtures/ExternalFixtures/manifest.json external-validation-output
```

Open `external-validation-output/index.html`. It is a standalone gallery with source markup, engine metadata, side-by-side images, baseline-aligned overlays, absolute RGB difference maps, outcome filtering, and numeric discrepancies. `comparison.json` groups results by feature and includes exclusions, errors and issue links. Clipped results and changed/newly passing known discrepancies require review; a failed reference assertion is categorized as an unsuitable reference/test. The shared report rules also cover report validation and how geometry and pixels decide outcomes.

For arbitrary inputs the renderer accepts a manifest with `cases` containing safe unique `id`, standalone `markup`, optional `fontSize` (default 20), and optional `maximumWidth`. Sizes and width constraints must be finite and positive; invalid values are reported per case. An optional `images` object gives an `mglyph`'s image by its `src`: `width` and `height` in points, and optionally a `color` (`red`, `blue`, `gray` or `transparent`) it is filled with, `stretchDirection`, `italicCorrection` and `topAccentAttachment`. Without it, every `mglyph` shows its `alt` text. An optional `fonts` array supplies local paths, PostScript names and SHA-256 hashes. Corpus cases without registered fonts use system STIX Two Math. The browser adapter reports cases with `maximumWidth` constraints as unsupported references; matching browser line breaking requires separate implementation and review.

### Comparison with a browser

`compare.py` draws the formulas of [`comparison/formulas.json`](../tools/externalvalidation/comparison/formulas.json) with Math Motif and with an installed browser, and compares where each draws their parts. They cover scripts, limits, fractions, roots, fences, tables, enclosures, elementary math and right-to-left formulas. It runs on request, on macOS with the built core, Python with Pillow, and Firefox in `/Applications`. It installs nothing.

```sh
python3 tools/externalvalidation/compare.py external-validation-output
```

Open `external-validation-output/index.html` for each formula's two drawings, an overlay and the differences with their reviews. `report.json` holds the same with every part's bounds, the renderer versions, the font's path, version and hash, and the Math Motif revision.

- **Same input.** Both sides draw the same markup at 20 points, four pixels to the point, with the system's STIX Two Math and Geeza Pro for the Arabic letters it lacks. The run stops if a plain row differs.
- **Parts.** Each element with an `id` is a part, drawn in its own `mathcolor`. The tool measures the ink of each color: a part with its marked descendants, and as `:own` what the element draws itself, such as a fraction bar or a surd. `(unmarked)` is the rest and `(all)` the whole formula. Horizontal positions are from the formula's leftmost ink and vertical ones from the baseline. Ink bounds leave out the two renderers' different conventions for element boxes.
- **Differences.** A part differs when an edge is more than 0.05 em from the reference's, when one side does not draw it, or, at the same size, when its pixels do not match, as with a mirrored glyph.
- **Reviews.** [`comparison/review.json`](../tools/externalvalidation/comparison/review.json) records each difference as `acceptable` or a `fault`, with the reason, and under `issue` a name shared by the faults of one cause. The run fails on a difference without a review, on one that no longer matches what was reviewed, and on a review without a difference. Look at the pictures before recording one. Where renderers disagree, the MathML specification decides, or TeX's rules where it is silent.
- **What a browser cannot judge.** A formula with `unjudged` is drawn but not compared: elementary math, `bevelled` and `numalign`, and the `radical` and `northeastarrow` notations. Look at its drawing when it changes. `mfenced` is compared with the `mrow` that MathML 3 defines as equivalent (`referenceMarkup`).

`--also chrome` adds Chrome's drawing and differences, which need no review; Chrome implements no `menclose`. `--renderer chrome` compares with Chrome instead, against its own section of the reviews. Each browser runs headless with a new temporary profile.

To check that a misplaced part is reported, raise one in Math Motif's drawing only; the run fails and names it:

```sh
python3 tools/externalvalidation/compare.py external-validation-output --displace frac-inline/num
```

The tests of the measurements and the review rules need no browser:

```sh
python3 tools/externalvalidation/test_compare.py
```

### Contact sheet

`contact_sheet.py` draws the formulas of [`contact_sheet_formulas.py`](../tools/externalvalidation/contact_sheet_formulas.py) with Math Motif and other renderers and puts them side by side in one picture, a row for each formula and a column for each renderer. It makes a picture for readers and judges nothing; [`compare.py`](#comparison-with-a-browser) measures differences.

```sh
scripts/build-rust-core.sh macos
python3 tools/externalvalidation/peers.py
python3 tools/externalvalidation/contact_sheet.py
```

`peers.py` fetches MathJax and KaTeX from the npm registry, checks them against the hashes in [`peer-pins.json`](../tools/externalvalidation/peer-pins.json) and keeps them in `~/Library/Caches/MathMotif/peers`. SwiftPM fetches SwiftMath at the commit pinned in [its comparison package](../tools/layoutperformance/swiftmath/macos/Package.swift). Run it once in each checkout.

This draws the formulas marked `readme`, and replaces [`contact-sheet.png`](renderings/contact-sheet.png) and [`contact-sheet.json`](renderings/contact-sheet.json), the README's picture and its record of each renderer's version, the font and the markup. Read the README's caption again after a run, since it names versions and faults.

To review the renderings by eye, draw every formula, with XeTeX as well. The README's picture stays as it is:

```sh
python3 tools/externalvalidation/contact_sheet.py --all --output .build/contact-sheet-all
```

Both write `sheet.png` (`sheet-1.png` and so on for more than 15 formulas), `report.json` and each renderer's drawings to the output directory, `.build/contact-sheet` by default. The tool needs macOS, the built core, Xcode and Python with Pillow, and it installs nothing:

| Column | Needs |
| --- | --- |
| LuaTeX, XeTeX | `lualatex` or `xelatex` with `unicode-math`, `amsmath` and `cancel`, and Poppler's `pdftoppm` |
| MathJax, KaTeX | `peers.py`, and Firefox to run them and draw what they make |
| SwiftMath | `peers.py`; the tool builds a small program that draws with it |
| Safari | nothing more; `webkit_snapshot.swift` draws with the system's WebKit |
| Firefox, Chrome | the browser in `/Applications`, run headless with a new temporary profile |

- **Missing renderers.** The tool names a renderer that it cannot run, leaves its column out, fails, and does not replace the README's picture.
- **Input.** The browsers get the MathML that Math Motif gets. TeX, KaTeX and SwiftMath get the LaTeX beside it, and so does MathJax, or the MathML where a formula has no LaTeX.
- **Font and size.** Every column is at 20 points and four pixels to the point. All have the system's STIX Two Math, with Geeza Pro for the Arabic letters it lacks, except these, which the sheet names:
  - MathJax has its own build of STIX Two, which can differ from the system's version.
  - KaTeX has its own fonts, the only ones for which its layout has measurements. The tool undoes its enlargement of 1.21, so its em is that of the other columns.
  - SwiftMath has Latin Modern Math, its default. Its converter for other fonts fails on STIX Two Math, and with XITS Math, its nearest relative, SwiftMath draws a missing-glyph box for `\overrightarrow`.
- **TeX.** It draws at its design size of 10 points, with the font's script sizes of 70% and 55%, and its pages are rasterized to match.
- **MathJax extension.** MathJax draws right-to-left and elementary math with `mml3`, an extension that its documentation calls experimental. It needs a browser with XSLT, which Firefox has and Chrome does not.
- **Pixels.** Each drawing is cropped to its ink and pasted on the row's baseline. Nothing is scaled, thresholded or retouched.
- **Unsupported formulas.** A cell says "not supported" where a browser does not implement an element or attribute, as listed in `UNSUPPORTED`, where TeX, KaTeX or SwiftMath has no LaTeX for the formula, or where a renderer says that it does not know a command. A cell with "error" makes the run fail.

The tests of the formulas and the sheet need no renderer:

```sh
python3 tools/externalvalidation/test_contact_sheet.py
python3 tools/externalvalidation/test_peers.py
```

### Comparison with TeX

`src/core/tests/tex_positions.rs` compares where Math Motif and LuaTeX draw the parts of the formulas in [`tex-formulas.json`](../tests/fixtures/core/tex-formulas.json), with STIX Two Math on both sides. They cover rows, fractions, roots, scripts, large operators, delimiters, accents and matrices. TeX's results are stored, so the test needs no TeX.

- **Parts.** An element with an `id` in a formula's `markup` is the part that `\P{id}{...}` marks in its `latex`. A part's bounds are those of the ink it draws outside the parts within it, in ems, from the formula's leftmost ink and its baseline.
- **Differences.** An edge more than 0.02 em from TeX's needs a review in [`tex-differences.json`](../tests/fixtures/core/tex-differences.json), with what was observed (Math Motif minus TeX: left, bottom, right and top, y up) and the name of a reason. The test also fails when a reviewed difference changes by more than 0.005 em or goes away.
- **Reasons.** Each has a verdict: `deliberate` for a chosen departure from TeX, `specification` where MathML or OpenType says otherwise, `acceptable` for a choice that none of them settles, and `suspected fault` for what looks wrong in Math Motif. Compare the drawings before recording one, and do not excuse a fault.
- **Settings.** Scripts have no minimum size, except in a formula with `defaultMinimumSize`. TeX's `\nulldelimiterspace` and `\arraycolsep` have Math Motif's values, which `tex-positions.json` records with the versions of TeX and its packages and the font's hash.

After changing the formulas, record the positions again. This needs LuaLaTeX with `unicode-math` and `amsmath`, as in TeX Live, and macOS's STIX Two Math (or the same file, named with `--font`):

```sh
python3 tools/externalvalidation/tex_positions.py
cargo test --manifest-path src/Cargo.toml --locked --test tex_positions
```

`--keep DIRECTORY` keeps TeX's input and output. Review the change to `tex-positions.json` when the version of TeX changes. The tests of the tool need no TeX:

```sh
python3 tools/externalvalidation/test_tex_positions.py
```

### Independently decoded font data

`stix-fonttools.json` records fontTools **4.63.0** expectations for the installed STIX Two Math: all 56 constants, coverage-keyed italic/accent values, minimum connector overlap, variants, assemblies, and glyph IDs. The Rust core's `src/core/tests/face.rs` queries every glyph, including absent coverage entries. Lengths in constants are em units; percentages remain percentages; glyph measurements remain font design units. This static-font oracle checks unadjusted metrics only. It is decoded by fontTools, not by the library, and bound to the hash of the installed font table, so a different system font skips visibly instead of being compared with another font's values. MathKernInfo and Device/VariationIndex records have independent synthetic byte and point-placement expectations in the Rust core's `src/core/tests/math_kern.rs`, `src/core/tests/math_adjustment.rs` and `src/core/tests/math_variation.rs`, including a generated variable-font fixture. The original CC0 fixture can be regenerated with fontTools 4.63.0 using `python3 tools/mathvariation/generate_font.py`; its SHA-256 is `b54cfe1902fd9cfe82d7280b0bd4bbd918326c18d07ec04567c7d23a91f1905e`. Its invariant rectangular outline and independent MATH/GDEF records establish a 4-point axis at the default and a 10-point axis at weight 650 (20-point font size), after `avar` remaps the normalized weight 0.5 to 0.75.

The MATH table hash must match the installed font; `MATHML_REQUIRE_FONT_ORACLE=1` makes a mismatch fail instead of skip. To run against an updated installed font, independently decode it into a temporary oracle (review changes before updating the pinned JSON):

```sh
/tmp/mathml-validation-venv/bin/python tools/externalvalidation/font_oracle.py \
  /System/Library/Fonts/Supplemental/STIXTwoMath.otf /tmp/stix-oracle.json
MATHML_FONT_ORACLE=/tmp/stix-oracle.json MATHML_REQUIRE_FONT_ORACLE=1 \
  cargo test --manifest-path src/Cargo.toml --test face
```

### Real-world corpus

#### Bundled corpora

`ExternalCorpusTests` runs offline in the regular suite using two checked-in datasets:

- 100 textbook equations selected from 2,100 distinct formulas in eight OpenStax Precalculus 2e modules. The pinned revision `4922e46ebc04326979e19392ccc2384cb8b9076c` specifies CC-BY-4.0 in its LICENSE, README and collection metadata. Current upstream editions use different terms. Sampling uses the existing display/complexity/rare-element strata and seed 52.
- 296 distinct MathML inputs from four SRE Mathspeak files at the project's existing pinned Apache-2.0 revision. All 293 valid formulas must render, and the three incomplete script pairs must produce their recorded `invalidMarkup("mmultiscripts")` error.

Every valid bundled input checks its hash, finite/bounded dimensions, deterministic layout and raster ink containment. A bounds rejection or raster-budget exclusion fails the bundled check. These are robustness checks. Each corpus is pinned by byte count and SHA-256 with its license recorded, and tests never download anything. The textbook sample includes 52 inline and 48 display formulas; it covers functions, complex numbers, logarithms, trigonometric identities, matrices, geometric sequences, limits and derivatives. The SRE corpus adds nested roots, embellished operators, annotations and tensors. This is broader structural coverage, not a claim of representative coverage of all mathematical documents.

They are test-target resources, bundled with their full licenses, notices, source license evidence and per-case provenance. See the [corpus files](../tests/fixtures/ExternalFixtures/Corpus) and [third-party notices](licenses/THIRD_PARTY_NOTICES.md). `MATHML_CORPUS_REPORT` exports the combined results. `MATHML_CORPUS_MANIFEST` adds a local manifest to the bundled cases, preserving the external importer/report workflow.

##### Regenerating the bundled corpora

Use Python with `lxml==6.0.2`. From the repository root:

```sh
python3 tools/externalvalidation/bundle_corpora.py --cache /tmp/mathml-corpus-sources --download --verify
```

The script downloads missing files only when `--download` is supplied, verifies every source against `tools/externalvalidation/bundled-corpus-pins.json`, and compares deterministic regeneration with the checked-in resources. Run without `--verify` to write the regenerated bundle. With the cache populated, omit `--download` for a fully offline regeneration. The textbook sampler uses seed 52 and round-robin display/complexity/rare-element strata; SRE includes every distinct input in the four pinned files, merging speech-preference duplicates. Cases are not selected based on renderer results.

Keep the pinned textbook revision when regenerating. The upstream edition has changed its license.

#### OpenStax Calculus sample

This sample contains 100 equations from six pinned OpenStax Calculus CNXML modules. All 100 pass the layout invariants and render in both Math Motif and Chromium. The visual review covers 24 pairs and leaves some differences unclassified.

The sources and derived corpus retain **CC-BY-NC-SA-4.0**, so they stay outside the repository. The offline importer checks the six exact source hashes and the license hash and uses seed 52; display mode is inferred from CNXML equation wrappers only when MathML omits it.

For research validation under the source license, acquire the pinned local inputs:

```sh
python3 - <<'PY'
import json
import urllib.request
from pathlib import Path
pins = json.loads(Path('tools/externalvalidation/openstax-pins.json').read_text())
root = Path('/tmp/mathml-openstax-input'); root.mkdir(exist_ok=True)
base = f'https://raw.githubusercontent.com/{pins["repository"]}/{pins["revision"]}/'
for source in pins['sources'] + [{'file': 'LICENSE', 'path': 'LICENSE'}]:
    raw = urllib.request.urlopen(base + source['path'], timeout=30).read()
    (root / source['file']).write_bytes(raw)
PY
/tmp/mathml-validation-venv/bin/python tools/externalvalidation/import_openstax.py \
  /tmp/mathml-openstax-input /tmp/mathml-openstax-corpus
MATHML_CORPUS_MANIFEST=/tmp/mathml-openstax-corpus/manifest.json \
  MATHML_CORPUS_REPORT=/tmp/openstax-results.json swift test --jobs 2 --filter ExternalCorpusTests
swift run MathMLExternalRender /tmp/mathml-openstax-corpus/manifest.json /tmp/openstax-gallery
node tools/externalvalidation/references.cjs \
  /tmp/mathml-openstax-corpus/manifest.json /tmp/openstax-gallery chromium
/tmp/mathml-validation-venv/bin/python tools/externalvalidation/gallery.py \
  /tmp/mathml-openstax-corpus/manifest.json /tmp/openstax-gallery
```

The gallery initially labels all corpus inputs `unreviewed`; review records its dispositions under the same shared rules. The committed results identify the 24 inspected inputs and describe the selection policy. Corpus `pass` means only a limited visual review found no obvious defect; it is not a standards claim.

#### Sampling a local HTML corpus

The command below requests 1,000 equations from a local corpus. For the [ar5iv April 2024 release](https://sigmathling.kwarc.info/resources/ar5iv-dataset-2024/), obtain access under its license agreement and supply a local subset of the `no_problem` HTML files. The importer accepts UTF-8 HTML containing presentation MathML. It does not download data or accept agreements. For another corpus, supply its own license and source metadata.

```sh
/tmp/mathml-validation-venv/bin/python tools/externalvalidation/sample_corpus.py \
  /path/to/licensed/html /tmp/mathml-corpus --count 1000 --seed 52 \
  --release ar5iv-04-2024-no_problem --license C-UDA-1.0 \
  --source-url https://sigmathling.kwarc.info/resources/ar5iv-dataset-2024/
MATHML_CORPUS_MANIFEST=/tmp/mathml-corpus/manifest.json \
  MATHML_CORPUS_REPORT=/tmp/corpus-results.json swift test --jobs 2 --filter ExternalCorpusTests
swift run MathMLExternalRender /tmp/mathml-corpus/manifest.json /tmp/corpus-gallery
```

Sampling is deterministic from a recorded seed and stratified by inline/display mode, logarithmic node count and rarest element. Each case also records its original source file, element/attribute usage and complexity. Token text/annotations are retained. Built-in HTML entities resolve to Unicode; no external entity loads. The pinned lxml bundles libxml2 2.14; with an older libxml2 (a different parser can change the text it reports), only its unknown-tag diagnostic for MathML and HTML5 elements is tolerated. Such a parser excludes a source that uses an HTML5-only reference or fills its 100-diagnostic log, rather than sampling markup that could differ. Input-limit exclusions and shortfalls below the requested sample count are explicit. Start with a bounded source subset; this importer keeps candidate markup in memory and does not stream the full 318 GB dataset.

Corpus tests verify each markup hash and check finite/bounded dimensions, determinism, and ink containment when the raster budget permits. At 2x, they allow one point (the public contract's two device pixels) for bitmap quantization/smoothing. Robustness success remains `unreviewed` for typography. Differential comparisons and manual review classify outcomes, input-limit errors included, as a pass, a bug, an intentional difference, an unsupported feature, invalid or out-of-bounds input, or an unsuitable reference or test.

### W3C MathML test suite

[W3C's MathML test suite](https://www.w3.org/Math/testsuite/) supplies formulas with sample renderings. Its [overview](https://www.w3.org/Math/testsuite/) places the tests under the [W3C Document License](https://www.w3.org/copyright/document-license-2023/), which allows unmodified copies but not adapted ones, and the harness adapts the markup before rendering it. No file of the suite is therefore in the repository. [`w3c-suite-pins.json`](../tools/externalvalidation/w3c-suite-pins.json) lists the tests and the SHA-256 of each file, and [`w3c-suite-outcomes.json`](../tests/fixtures/ExternalFixtures/w3c-suite-outcomes.json) records one outcome per test.

Fetch the files, measure every formula, and compare the measurements with the record:

```sh
python3 -I tools/externalvalidation/w3c_suite.py fetch
MATHML_REQUIRE_W3C_SUITE=1 swift test --jobs 2 --filter W3CSuiteTests
```

The files go to `~/Library/Caches/MathMotif/w3c-mathml-suite`; `--cache` and `MATHML_W3C_SUITE` name another directory. A first fetch makes one request every three seconds. w3.org refuses clients that it takes for bots: the command then stops, keeps what it has, and can be run again later.

The regular `swift test` run always checks that each pinned test has an outcome. It measures the formulas only where a fetched copy exists, so it needs no network. A test fails when a formula's width, ascent, descent or error changes by more than 0.5 points, and, on the OS version of the record, when its bitmap changes.

To compare the pictures by eye, render the cases and write a page that shows each sample rendering beside Math Motif's picture and recorded outcome:

```sh
python3 -I tools/externalvalidation/w3c_suite.py manifest w3c-cases.json
swift run -c release MathMLExternalRender w3c-cases.json w3c-output
python3 -I tools/externalvalidation/w3c_suite.py gallery w3c-output
```

| Field | Values |
| --- | --- |
| `outcome` | `correct`; `gap`, with `issue`; `out-of-scope`. `note` gives the reason for the last two. |
| `judged` | `looked`: a person or agent compared the picture with the sample rendering, or with the markup where there is none. `automatic`: the measurements were compared with those of a case judged by looking. `not judged`: never `correct`. |
| `observed` | What the formula measures. |

The samples use other fonts and renderers, so a judgment compares structure and position, not pixels. Tests whose layout depends on the page width are laid out at 860 points. To accept a change, review the pictures, record the measurements with `MATHML_W3C_SUITE_RECORD=observed.json`, and copy the changed `observed` values and the OS version into the outcomes file. `w3c_suite.py pin` rewrites the pins from the files that w3.org serves; review its difference before committing it.

### Updating fixtures and lanes

Obtain a WPT checkout at the exact manifest revision, including the selected `mathml` sources and `fonts/math` files. The importer is deliberately restricted to reviewed arithmetic expressions and rectangle assertions.

```sh
/tmp/mathml-validation-venv/bin/python tools/externalvalidation/import_wpt.py \
  /path/to/pinned/wpt tests/fixtures/ExternalFixtures
/tmp/mathml-validation-venv/bin/python tools/externalvalidation/convert_fonts.py \
  /path/to/pinned/wpt tests/fixtures/ExternalFixtures
/tmp/mathml-validation-venv/bin/python tools/externalvalidation/import_wpt_supplement.py \
  /path/to/pinned/wpt tests/fixtures/ExternalFixtures
/tmp/mathml-validation-venv/bin/python -m unittest discover \
  -s tools/externalvalidation -p 'test_*.py'
```

The importer and converter reject source/font hash mismatches using `wpt-pins.json`. Changing the WPT revision and pins is the explicit source review. Review `reviewed-outcomes.json` independently of imports; a review may change only an entry's classification, issue reference and observed value, never the expectation.

Run tooling regressions with the pinned dependencies. The optional integration tests exercise per-case renderer errors and PNG origins; without these environment variables they skip:

```sh
swift build --product MathMLExternalRender
MATHML_NATIVE_RENDERER="$(swift build --show-bin-path)/MathMLExternalRender" \
  MATHML_BROWSER_NODE="$(command -v node)" \
  /tmp/mathml-validation-venv/bin/python -m unittest discover \
  -s tools/externalvalidation -p 'test_*.py'
```

The `external-debug` and `external-release` Queuekeeper lanes run the pinned subset, the font oracle and the bundled corpora in debug and release and keep their JSON reports ([bounds](#time-limits)). The normal `swift test` suite includes them as well. These Swift checks run on the maintainer Macs. Broader corpus/browser/fuzz jobs remain on demand, with no periodic scheduler.

## Gate bounds

The lanes, their commands and timeouts are in [queuekeeper.json](../queuekeeper.json) and [scripts/gate.py](../scripts/gate.py). Maintainers run them through [Queuekeeper](https://github.com/vocaro/queuekeeper); contributors only need the commands in [Running tests](#running-tests). The times are from Apple silicon Macs running macOS 27 and Xcode 27, built from cold or warm caches, and are a guide, not a promise.

### Why every test is `@MainActor`

Every test runs on the main thread's 8 MB stack, as under XCTest. On a 512 KB cooperative thread, where Swift Testing otherwise runs it, freeing the deepest test trees can overflow the stack.

### The iOS runtime pin

The gate selects one iOS runtime deliberately (iOS 27.2, not the seeds that share its version number) so that every run uses the same simulator. The package's iOS deployment target is 17.0. The iOS lane runs the Swift suite and the Rust core's stack-limit unit tests on the same pool simulator. The latter check that a thread with enough stack stays on its own stack even on iOS, where stacker cannot find its bounds. Run `scripts/build-rust-core.sh --test-ios-limits UDID` to repeat these tests on an already booted simulator.

### Time limits

- **Per-test limit, 600 s.** Chosen, not measured. The whole gate, one lane at a time, took about 850 s from cold builds, so no single test comes near it.
- **Each lane's `timeout`.** A backstop for a hang the per-test limit cannot see, such as a build that stops answering. Each is more than twice its lane's longest passing run on the slowest machine measured. The suites took roughly 280 to 660 s for the debug lane, 60 to 390 s for the optimized lane and 280 to 700 s for the iOS lane on a quiet machine, and about twice that on a loaded one, so the whole gate and the iOS lane have 3000 s, the debug lane 2400 s and the optimized lane 2100 s. The iOS lane's limit also leaves a hung test its 600 s first.
- **The Rust core lane, 2100 s.** It runs the same tests as the optimized suite, whose longest pass beside other work took three times as long as the core's own tests.
- **The `docs` lane, 10 s.** The checker takes about half a second; the rest is room for host load.
- **The `gate-checks` lane, 60 s.** The checks took 5 to 8 s on a quiet machine. Queuekeeper's rule for a timeout is twice the slowest passing run, and at least 60 s.
- **The `gate-platform` lane, 3000 s.** This is a separate backstop for Windows cross-checking and portable tests followed by an Android native build, the build of the Rust tests for Android, an emulator boot, those tests on the emulator and the instrumentation run. The lane took about 290 s from cold builds beside other builds on the machine, and about 50 s from warm builds on a quiet one. Of that, the Rust tests took 33 to 56 s to build for Android from cold and under a second once built, and 21 to 43 s to run, in which Cargo's runner copies the fixtures, the fonts and each test binary to the emulator. The lane also waits for another checkout's Android run on the same Mac to end. Each of its commands has 1200 s, and the emulator 600 s to boot.
- **The platform gate's Rust tests without debug information.** With it their build for Android took 6.4 GB of `src/target`, each of the 55 test binaries was about 110 MB, and they took 7 s longer to build and 17 s longer to run. Without it the build takes 1.4 GB and a test binary is about 19 MB.
- **The `gate-corpus` lane, 310 s.** A cold pass over the pinned 100 OpenStax and 296 SRE cases took about 150 s on the slower machine; warm runs take a few seconds. The lane reads cached sources; downloads and first-time Chromium setup belong to `provision`.
- **The `provision` lane, 40 s.** From empty caches it measured about 15 to 20 s: it creates the virtual environments, fetches the 17 pinned corpus source files and the locked packages, and downloads Chromium. Fetching the 18 pinned MathML Core tables adds about 5 s.
- **The gate's 8-minute warning budget.** With warm build products the gate occupies the machine for 250 to 430 s in the measured runs. Eight minutes rounds above the slowest warm run. These times exclude waiting for admission, provisioning and transfer.
- **Parallelism.** The gate group runs its lanes at once, with two jobs for every build, one test process per suite, one test at a time, and no parallel testing on iOS.
- **External-validation lanes.** The `external-debug` and `external-release` filter selects six tests, and both lanes run at once.

### Remaining waits

No test holds a wall-clock limit that a busy host can break. The complexity guards compare the thread CPU time of a larger input with a smaller one's, which leaves out time spent waiting for a core. The remaining waits only bound a hang, far above what a quiet host takes: two minutes for a Chromium case that draws in a fraction of a second, for example.

## Regenerating the README gallery

The [README gallery](../README.md#rendering-examples) renders the checked-in [MathML examples](examples/mathml) and [LaTeX examples](examples/latex) with [RenderGallery.swift](examples/RenderGallery.swift). On macOS 27 with Xcode 27, run these commands from the repository root:

```sh
scripts/build-rust-core.sh macos
swift build
gallery_build="$(swift build --show-bin-path)"
swiftc -swift-version 6 -target "$(uname -m)-apple-macosx27.0" -parse-as-library \
  -I "$gallery_build" -L "$gallery_build" -lMathMotif -lmath_motif \
  -I src/bindings/apple/generated/CMathMotif.xcframework/macos-arm64/Headers/CMathMotif \
  doc/examples/RenderGallery.swift -o .build/render-gallery
.build/render-gallery
```

This writes five PNGs to `doc/renderings/`. Each uses STIX Two Math at 28 points, centered on a white canvas at 2× resolution: 320 × 120 points for the gallery and 160 × 120 points for the quick start's result. If you change a MathML or LaTeX example, update the corresponding markup in the README as well.

## Releasing

From a clean checkout of `main` on a Mac with GitHub CLI authenticated and Queuekeeper configured, run the release command with the intended version number:

```sh
scripts/release.py VERSION
```

The command advances the tracked package versions and workspace lockfile together, adds a changelog section from the commits since the last release (or preserves an existing section for that version), and builds the Apple XCFramework with `scripts/package-release.sh VERSION`. It stores the versioned archive in `src/target/release/vVERSION/`, commits the version and checksum changes on a release branch, and lands them through Queuekeeper. It checks the landed commit against the archive's build inputs and refreshes the archive if another change to those inputs landed ahead of the release. It then waits for the Android, Linux, Windows, WebAssembly and release artifact workflow runs on the landed commit, and publishes nothing unless all of them pass within an hour. A push that changes none of the artifact workflow's paths does not start it, so the command dispatches it for the version being released. After that it publishes the GitHub release for that exact commit with the checked archive and release notes, and returns the checkout to `main`. If a command fails, correct the reported problem and rerun the same version from the clean release branch or `main`. After a hosted run fails, rerun it in GitHub Actions if the failure was by chance or a later push canceled it. Otherwise land a fix and release from `main`.

The [Android and Windows release workflow](../.github/workflows/release-artifacts.yml) builds and attaches the Android AAR archive, Windows x64 and ARM64 SDK archives, and the .NET NuGet package after the release is published. A maintainer can also dispatch that workflow for a version to verify the packages as workflow artifacts before publishing a release. After a successful stable release run, the [registry publication workflow](../.github/workflows/publish-registries.yml) automatically dispatches the Maven Central, NuGet.org, and crates.io publication workflows on `main`. Push builds, manual artifact builds, and prereleases skip registry publication. Follow the release and registry workflows in GitHub Actions to see when publication and consumer checks finish.

The workflow assembles each package with a script that runs outside the workflow too and publishes nothing. `scripts/package-android.sh VERSION` writes the Android archive and stages the Maven publications. `scripts/package-windows-sdk.sh TARGET RID VERSION` writes the SDK archive of one architecture from the library that `scripts/build-windows.sh --target TARGET` built. `scripts/package-nuget.sh VERSION RUNTIMES` packs the NuGet package from the native files of both architectures. The packages go to `dist/`. For a release, `scripts/attach-release-assets.sh` attaches them, and `scripts/dispatch-registry-publishers.sh` starts the registry publishers.

When packing the .NET library, `dotnet pack` uses Python 3 to generate the NuGet README from the [Windows section](user-guide.md#windows) of the user guide. Keep the `## Windows` heading and put its subsections under `###` headings. The [generator](../scripts/nuget_readme.py) converts local links to GitHub URLs. To preview the result from the repository root, run `python3 scripts/nuget_readme.py .build/nuget/README.md`.

### Publishing the Rust core to crates.io

The `math-motif` crate in `src/core` publishes the Rust engine used by the platform bindings. Keep its version aligned with the project's public release and update the workspace lockfile. The C and Windows native implementation crates remain private to the repository.

The registry archive includes the Rust source, its [crate README](../src/core/README.md), and copies of the project and third-party licenses. After updating `LICENSE` or `doc/licenses/`, synchronize the corresponding files under `src/core/` and run the license-copy regression check.

Configure [trusted publishing](https://crates.io/docs/trusted-publishing) for the `math-motif` crate in crates.io. Register repository owner `vocaro`, repository `math-motif`, workflow file `crates-publish.yml`, and GitHub environment `crates-release`. Restrict this environment to the `main` branch. The [registry publication workflow](../.github/workflows/publish-registries.yml) dispatches [Publish Math Motif to crates.io](../.github/workflows/crates-publish.yml) using the stable release version. The publisher checks out the released tag, verifies the crate version and license copies, performs a Cargo dry run, and publishes using a short-lived credential. It then runs a fresh consumer of the exact version from crates.io. The registry archive excludes the repository's integration tests, which depend on shared source-tree fixtures. A unit test in `src/core/src` is in the archive, so it must not read a file outside `src/core/src`. Run `scripts/build-rust-core.sh --test-package` to package the crate, verify that it builds, and run its tests from the package, as the gate does. If necessary, retry the publishing workflow on `main` with the exact release version after checking whether the version is already in the registry.

### Publishing to NuGet.org

The `MathMotif` NuGet package targets `net10.0`. Its supported Windows runtimes are `win-x64` and `win-arm64`. Adding another target framework would require checking the managed binding's API usage and compatibility, maintaining additional managed builds, and testing installation and native library loading on each supported runtime. Targeting .NET Standard alone would also broaden compile-time compatibility without broadening native operating-system support.

Configure the [NuGet.org trusted publishing policy](https://learn.microsoft.com/nuget/nuget-org/trusted-publishing) for the `MathMotif` package using the intended owner's account. Create the GitHub `nuget-release` environment with the branch restricted to `main`. Set the environment secret `NUGET_USER` to the publishing user's NuGet.org profile name. In the package owner's NuGet.org trusted publishing settings, register repository owner `vocaro`, repository `math-motif`, workflow file `nuget-publish.yml`, and environment `nuget-release`. Select the intended NuGet.org owner (the individual account or its organization) and enter the exact package pattern `MathMotif`. Enable the scope for publishing new packages for the first release and the scope for publishing new versions for subsequent releases. The first upload can create the package ID through this policy. Confirm that the ID is available or already belongs to the selected owner. The exact pattern limits the policy to this package ID. NuGet.org assigns ownership when the first package upload is accepted. If the policy is temporarily active, complete the first authenticated publication within its activation window or reactivate it in the NuGet.org account.

After the release artifact workflow attaches the validated `.nupkg`, the [registry publication workflow](../.github/workflows/publish-registries.yml) dispatches [Publish MathMotif to NuGet.org](../.github/workflows/nuget-publish.yml) with the release version. It checks the release asset digest, package metadata, licenses, and both DLL architectures, and installs it in fresh Windows x64 and ARM64 console applications. It obtains a short-lived publishing credential via GitHub's identity token and pushes the verified package to NuGet.org. Separate post-publication jobs install the version from NuGet.org once the package is indexed. If indexing takes longer than the validation window, rerun only the failed consumer jobs once the version is available.

After a change to `src/Cargo.lock`, regenerate the crate license report with `python3 tools/rust/crate_licenses.py`. The script tests [fail until it matches](#generated-files-and-pinned-versions). Check the [redistribution instructions](licenses/THIRD_PARTY_NOTICES.md#redistributing-mathmotif) and the reports for each packaged target before publishing.

[Documentation index](../README.md#documentation)
