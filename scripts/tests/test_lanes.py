"""Which lanes the merge queue runs for a change, and which lane runs each test: queuekeeper.json against the
tracked files and the gate's steps, read as Queuekeeper reads it.

A gate lane's `inputs` are globs of whole paths (`*` within one directory, `**` across them), and the queue
runs the lane only for a change to a path that one of them matches. A path that no lane's inputs match would
skip the gate, so the checks lane takes every path, and these tests fail for a tracked path that no lane
names: say which lanes read a new path before it lands. `testLanes.selects` says where each lane's tests are,
which chooses nothing."""
import ast
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import gate  # noqa: E402
from queuekeeper import config as queue_config, lane_coverage  # noqa: E402

ROOT = gate.ROOT
# The lane of the gate's checks, which runs for every change that is not documentation alone.
CHECKS = "gate-checks"
EVERY_PATH = "**"
# The paths that no lane builds or tests, each with the reason. A change to one runs the checks alone.
RELEASE = "a release or packaging script, which no lane runs"
MEASUREMENT = "the performance measurements, made by hand"
CHECKS_ONLY = {
    ".github/**": "the hosted workflows and the issue forms, which the script tests read",
    "CHANGELOG.md": "scripts/tests/test_release.py reads it",
    "SECURITY.md": "prose, which the documentation check reads",
    "doc/binding-parity.md": "scripts/tests/test_parity.py reads it",
    "doc/brand/**": "pictures that the documents show",
    "doc/renderings/**": "pictures that the documents show, and the report of one",
    "doc/examples/**": "the examples of the documents, which the hosted workflows build",
    "doc/user-guide.md": "scripts/tests/test_nuget_readme.py and scripts/tests/test_release.py read it",
    "scripts/attach-release-assets.sh": RELEASE,
    "scripts/build-windows.sh": RELEASE,
    "scripts/dispatch-registry-publishers.sh": RELEASE,
    "scripts/maven_bundle.py": RELEASE,
    "scripts/nuget_consumer.sh": RELEASE,
    "scripts/nuget_readme.py": RELEASE,
    "scripts/package-android.sh": RELEASE,
    "scripts/package-nuget.sh": RELEASE,
    "scripts/package-release.sh": RELEASE,
    "scripts/package-windows-sdk.sh": RELEASE,
    "scripts/release.py": RELEASE,
    "scripts/verify_nuget_package.py": RELEASE,
    "scripts/hooks/**": "the Git hooks of a clone",
    "scripts/tests/**": "the script tests, which the checks run",
    "tools/biditext/**": "the generator of a test font, run by hand",
    "tools/mathvariation/**": "the generator of a test font, run by hand",
    "tools/rust/**": "the generators of the core's tables and of its license list, which "
                     "scripts/tests/test_generated_files.py runs",
    "tools/speechreview/**": "the speech review's tools, run by hand",
    "tools/layoutperformance/*": MEASUREMENT,
    "tools/layoutperformance/androidmath/**": MEASUREMENT,
    "tools/layoutperformance/baselines/**": MEASUREMENT,
    "tools/layoutperformance/swiftmath/**": MEASUREMENT,
}
# What every lane that builds or links the core reads, beside its own scripts.
CORE = ("src/Cargo.toml", "src/Cargo.lock", "src/core/", "src/capi/", "tests/fixtures/")
# The files whose change runs every lane, whatever the inputs say: they hold the lanes' commands.
EVERY_LANE_READS = ("queuekeeper.json", "queuekeeper-workspace.json")
# How a tracked file shows that it holds tests: the files to look in, as Git patterns, and what one has.
# Queuekeeper's own check finds the Swift and Python ones, and no other kind.
MARKS = {
    "Swift": (("*.swift",), re.compile(r"^\s*@(?:Test|Suite)\b|\bXCTestCase\b", re.M)),
    "Python": ((":(glob)**/test_*.py",), re.compile("")),
    "Rust": (("*.rs",), re.compile(r"^\s*#\[test\]", re.M)),
    "Kotlin": (("*.kt", "*.java"), re.compile(r"^\s*@Test\b", re.M)),
    "C#": (("*.cs",), re.compile(r"^\s*\[Test[\](]", re.M)),
    "C++": (("*.cpp", "*.cc", "*.inc", "*.h", "*.hpp"), re.compile(r"^TEST\(", re.M)),
}
# The kinds of test that each step of the gate runs. gate.CHECKS and gate.SUITES name the steps.
STEP_RUNS = {
    "gate tests": {"Python"}, "documentation": set(), "path case": set(),
    "macOS debug": {"Swift"}, "validation tools": {"Python"}, "macOS optimized": {"Swift"},
    "Rust core tests": {"Rust"}, "iOS simulator": {"Swift", "Rust"}, "bundled corpus": set(),
}
# The same for the lanes whose commands are not the gate's.
LANE_RUNS = {
    "docs": set(), "rust": {"Rust"}, "gate-platform": {"Kotlin", "C#", "C++", "Rust"},
    "external-debug": {"Swift"}, "external-release": {"Swift"},
}
# A file that a Rust source takes in when it is compiled.
INCLUDED = re.compile(r'\binclude_(?:str|bytes)!\(\s*"([^"]+)"')
# Where the platform gate's Android tests are, of which it leaves out the classes it names.
ANDROID_TESTS = "src/bindings/android/src/androidTest/kotlin/com/vocaro/mathmotif/"
EVERY_LANE = [CHECKS, "gate-platform", "gate"]
# What lands without the gate: the Markdown documents under doc/ and these of the root, but those that
# queue.unread.exclude names.
PROSE = re.compile(r"(?:AGENTS|CONTRIBUTING)\.md|doc/.+\.md")


def tracked(*patterns):
    listing = subprocess.run(["git", "ls-files", "-z", *patterns], cwd=ROOT, capture_output=True, check=True,
                             timeout=60).stdout.decode()
    return [path for path in listing.split("\0") if path]


def under(path, keys):
    """Whether one of keys, a directory if it ends in / and otherwise a file, holds path: how Queuekeeper reads
    the paths of `testLanes` and of `queue.unread`."""
    return any(path.startswith(key) if key.endswith("/") else path == key for key in keys)


def named(config, path):
    """The gate lanes with an input that names path: one other than the glob of every path."""
    return [lane for lane, patterns in queue_config.lane_inputs(config).items()
            if any(pattern != EVERY_PATH and queue_config.matches(path, pattern) for pattern in patterns)]


def checked_only(path):
    return any(queue_config.matches(path, pattern) for pattern in CHECKS_ONLY)


def unlisted(config, paths):
    """The paths that nothing accounts for: not documentation that the queue lands without the gate, not an
    input that a lane names, and not one of CHECKS_ONLY."""
    return [path for path in paths if path not in EVERY_LANE_READS and not queue_config.unread(config, path)
            and not named(config, path) and not checked_only(path)]


def lanes_for(config, *paths):
    """The gate lanes that the queue runs for a change to the paths: none for documentation alone."""
    if all(queue_config.unread(config, path) for path in paths):
        return []
    return queue_config.affected_lanes(config, list(paths))


def units(command):
    """What of the gate a lane's command runs, as the lanes that each run one part: gate-checks for the checks
    and gate-NAME for a suite. None for a command that is not the gate's."""
    words = " ".join(command)
    if "scripts/gate.py" not in words:
        return None
    suites = re.findall(r"scripts/gate\.py --suite (\S+)", words)
    if suites:
        return [gate.lane(suite) for suite in suites]
    if "--setup" in words:
        return []
    if "--checks" in words:
        return [CHECKS]
    return [CHECKS, *(gate.lane(suite) for suite in gate.SUITES)]


def steps(unit):
    """The names of the steps that one part of the gate runs."""
    return [name for name, _ in (gate.CHECKS if unit == CHECKS else gate.SUITES[unit.removeprefix("gate-")])]


SCRIPT = re.compile(r"scripts/[\w-]+(?:\.\w+)?")


def names(script):
    """The scripts that a script's code names or imports: not what a comment or a Python docstring names."""
    text = (ROOT / script).read_text()
    if not script.endswith(".py"):
        return SCRIPT.findall("\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#")))
    nodes = list(ast.walk(ast.parse(text)))
    documented = (ast.Module, ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef)
    docstrings = {id(node.body[0].value) for node in nodes if isinstance(node, documented) and node.body
                  and isinstance(node.body[0], ast.Expr)}
    strings = [node.value for node in nodes if isinstance(node, ast.Constant) and isinstance(node.value, str)
               and id(node) not in docstrings]
    modules = [alias.name for node in nodes if isinstance(node, ast.Import) for alias in node.names] \
        + [node.module for node in nodes if isinstance(node, ast.ImportFrom) and node.module]
    return SCRIPT.findall("\n".join(strings)) + [f"scripts/{module}.py" for module in modules]


def scripts(command, files):
    """The tracked scripts that a lane's command runs, with those that they name or import in turn."""
    found, waiting = set(), SCRIPT.findall(" ".join(command))
    while waiting:
        script = waiting.pop()
        if script not in found and script in files:
            found.add(script)
            waiting += names(script)
    return sorted(found)


def outermost(paths):
    """The paths without those that another of them, a directory, holds."""
    paths = set(paths)
    return sorted(path for path in paths if not under(path, [other for other in paths if other != path]))


class LaneTests(unittest.TestCase):
    maxDiff = None

    @classmethod
    def setUpClass(cls):
        cls.config = queue_config.load(ROOT)
        cls.files = tracked()
        cls.lanes = {name: lane for name, lane in cls.config["lanes"].items() if "command" in lane}
        cls.queue = queue_config.gate_lanes(cls.config)
        cls.inputs = queue_config.lane_inputs(cls.config)
        cls.selects = cls.config["testLanes"]["selects"]
        cls.skip = cls.config["testLanes"].get("skip", {})
        cls.prose = [path for path in cls.files if queue_config.unread(cls.config, path)]
        # Each kind's test files, those that testLanes.skip keeps out among them.
        cls.tests = {kind: [path for path in tracked(*patterns)
                            if mark.search((ROOT / path).read_text(encoding="utf-8", errors="replace"))]
                     for kind, (patterns, mark) in MARKS.items()}

    def matched(self, lane, path):
        return any(queue_config.matches(path, pattern) for pattern in self.inputs.get(lane, ()))

    def runs(self, lane):
        """The kinds of test that a lane runs."""
        parts = units(self.lanes[lane]["command"])
        if parts is None:
            self.assertIn(lane, LANE_RUNS, f"say in LANE_RUNS which kinds of test the {lane} lane runs")
            return LANE_RUNS[lane]
        called = [name for unit in parts for name in steps(unit)]
        for name in called:
            self.assertIn(name, STEP_RUNS, f"say in STEP_RUNS which kinds of test the gate's step {name} runs")
        return set().union(*(STEP_RUNS[name] for name in called))

    def test_every_gate_lane_gives_inputs_and_the_checks_take_every_path(self):
        self.assertEqual(self.queue, EVERY_LANE)
        # A gate lane without inputs runs for every change, and one path that no lane's inputs match skips the
        # gate: the checks take every path, so that such a path still runs the tests of this file.
        self.assertEqual(sorted(self.inputs), sorted(self.queue))
        self.assertEqual(self.inputs[CHECKS], [EVERY_PATH])
        self.assertEqual(units(self.lanes[CHECKS]["command"]), [CHECKS])
        for lane in self.queue:
            if lane != CHECKS:
                self.assertNotIn(EVERY_PATH, self.inputs[lane], lane)
        # Queuekeeper's own reading, which `qk doctor` reports as affectedPaths: no tracked file skips the gate
        # by the inputs, and every glob matches a tracked file. A directory is not a glob: `src/core/` matches
        # nothing, and `src/core/**` every file in it.
        found = lane_coverage.affected_paths(ROOT, self.config, self.files)
        self.assertEqual((found["skipping"], found["unmatched"]), ([], []))

    def test_every_tracked_path_is_an_input_of_a_lane_that_reads_it_or_is_left_to_the_checks_with_a_reason(self):
        self.assertEqual(unlisted(self.config, self.files), [],
                         "no lane's inputs name these paths: add each to the inputs of every lane in "
                         "queuekeeper.json that builds or tests it, or to CHECKS_ONLY here with the reason "
                         "that none does")
        for pattern in CHECKS_ONLY:
            held = [path for path in self.files if queue_config.matches(path, pattern)]
            self.assertTrue(held, f"CHECKS_ONLY names {pattern}, which matches no tracked file")
            self.assertEqual({path: named(self.config, path) for path in held if named(self.config, path)}, {},
                             f"CHECKS_ONLY says that no lane reads {pattern}, and a lane's inputs name these")

    def test_a_path_that_no_lane_lists_is_found(self):
        self.assertEqual(unlisted(self.config, ["src/bindings/web/index.ts", "src/core/src/lib.rs", "web/README.md",
                                                self.prose[0], "scripts/new-tool.sh", "tools/new/tool.py",
                                                "queuekeeper.json", ".github/workflows/new.yml"]),
                         ["src/bindings/web/index.ts", "web/README.md", "scripts/new-tool.sh", "tools/new/tool.py"])

    def test_only_documentation_lands_without_the_gate(self):
        excluded = self.config["queue"]["unread"]["exclude"]
        self.assertEqual(self.prose, [path for path in self.files if PROSE.fullmatch(path) and not under(path, excluded)])
        self.assertTrue(self.prose)

    def test_the_core_and_its_scripts_are_inputs_of_every_lane_that_builds_it(self):
        core = [path for path in self.files if under(path, CORE)]
        self.assertTrue({"src/Cargo.toml", "src/Cargo.lock"} <= set(core))
        built_by = []
        for lane in self.queue:
            run = scripts(self.lanes[lane]["command"], self.files)
            self.assertTrue(run, f"{lane} runs no tracked script")
            # A lane whose scripts name the workspace runs Cargo on it.
            builds = any("src/Cargo.toml" in (ROOT / script).read_text() for script in run)
            built_by += [lane] if builds else []
            self.assertEqual([path for path in run + (core if builds else []) if not self.matched(lane, path)], [],
                             f"the {lane} lane runs these scripts or builds the core from these paths, and its "
                             "inputs in queuekeeper.json lack them")
        self.assertLessEqual({"gate", "gate-platform"}, set(built_by))

    def test_a_lane_that_runs_part_of_the_gate_selects_what_its_parts_select(self):
        for suite in gate.SUITES:
            self.assertEqual(units(self.lanes[gate.lane(suite)]["command"]), [gate.lane(suite)])
        for lane, settings in self.lanes.items():
            parts = units(settings["command"])
            with self.subTest(lane=lane):
                # Queuekeeper cannot read what a script selects, so each lane that runs tests states it.
                if parts is not None or self.runs(lane):
                    self.assertIn(lane, self.selects)
                if parts is not None:
                    self.assertEqual(sorted(self.selects[lane]),
                                     outermost(path for unit in parts for path in self.selects[unit]))
                    self.assertEqual(bool(self.selects[lane]), bool(self.runs(lane)))

    def test_what_a_lane_selects_holds_tests_that_it_runs(self):
        """`selects` names where a lane's tests are, and nothing else: a path that only affects the lane is
        one of its inputs."""
        for lane, paths in self.selects.items():
            kinds = self.runs(lane)
            for path in paths:
                held = [test for kind in kinds for test in self.tests[kind] if under(test, [path])]
                self.assertTrue(held, f"testLanes.selects gives {path} for the {lane} lane, which holds no test "
                                      f"of a kind that the lane runs ({', '.join(sorted(kinds)) or 'none'})")

    def test_every_test_has_a_lane_that_runs_its_kind(self):
        # Queuekeeper's own check, of the Swift and Python tests, with every lane's selection read or stated.
        report = lane_coverage.report(ROOT, self.config, self.files)
        self.assertEqual((report["result"], report["unreadLanes"]), ("every-test-has-a-lane", {}), report)
        # Every kind: a test that no lane of the queue runs would land unrun.
        for kind, tests in self.tests.items():
            with self.subTest(kind=kind):
                self.assertTrue(tests)
                runners = [lane for lane in self.queue if kind in self.runs(lane)]
                self.assertEqual([path for path in tests if not under(path, self.skip)
                                  and not any(under(path, self.selects[lane]) for lane in runners)], [],
                                 f"no lane of the queue that runs {kind} tests selects these: give each one in "
                                 "testLanes.selects, or name it in testLanes.skip with the reason it is run by hand")

    def test_a_test_kept_out_of_the_lanes_is_one_that_no_lane_runs(self):
        every = [path for tests in self.tests.values() for path in tests]
        for path in self.skip:
            self.assertTrue([test for test in every if under(test, [path])],
                            f"testLanes.skip names {path}, which holds no test")
        # The platform gate runs the tests of its Android folder but the classes it names.
        left_out = set(re.findall(r"com\.vocaro\.mathmotif\.([A-Z]\w+)", (ROOT / "scripts/platform_gate.py").read_text()))
        self.assertEqual({Path(path).stem for path in self.skip if path.startswith(ANDROID_TESTS)}, left_out)
        self.assertTrue(left_out)

    def test_the_rust_lanes_select_the_workspace(self):
        workspace = tomllib.loads((ROOT / "src/Cargo.toml").read_text())["workspace"]
        # `cargo test` with no package named tests the default members.
        self.assertEqual(workspace["default-members"], workspace["members"])
        members = sorted(f"src/{member}/" for member in workspace["members"])
        for lane in ("rust", "gate-rust-core"):
            self.assertEqual(sorted(self.selects[lane]), members, lane)
        # The platform gate runs them on its Android emulator, beside the tests of the bindings.
        self.assertEqual([member for member in members if not under(member, self.selects["gate-platform"])], [])
        self.assertEqual([path for path in self.tests["Rust"] if not under(path, members)], [])

    def test_a_file_that_a_rust_source_includes_is_an_input_of_every_lane_that_runs_the_rust_tests(self):
        """The compiler reads it wherever the tests are built: on this Mac for the gate lane, and for the
        Android emulator of the platform gate."""
        included = {os.path.normpath(Path(source).parent / target)
                    for source in tracked("*.rs")
                    for target in INCLUDED.findall((ROOT / source).read_text(encoding="utf-8"))}
        self.assertIn("doc/supported-attributes.md", included)
        self.assertEqual(sorted(included - set(self.files)), [])
        runners = [lane for lane in self.queue if "Rust" in self.runs(lane)]
        self.assertEqual(runners, ["gate-platform", "gate"])
        self.assertEqual({path: [lane for lane in runners if not self.matched(lane, path)] for path in included
                          if not all(self.matched(lane, path) for lane in runners)}, {},
                         "Rust sources include these files, and the inputs in queuekeeper.json of these lanes, "
                         "which build the Rust tests, lack them")

    def test_a_test_that_a_gate_lane_runs_is_an_input_of_one_that_runs_it(self):
        for kind, tests in self.tests.items():
            runners = [lane for lane in self.queue if kind in self.runs(lane)]
            for path in tests:
                running = [lane for lane in runners if under(path, self.selects[lane])]
                if running:
                    self.assertTrue([lane for lane in running if lane in named(self.config, path) or lane == CHECKS],
                                    f"{path} is a test of {' and '.join(running)}, whose inputs do not name it")

    def test_a_change_runs_the_lanes_that_read_it(self):
        both, apple, platform, checks = EVERY_LANE, [CHECKS, "gate"], [CHECKS, "gate-platform"], [CHECKS]
        for path, expected in (
                # The core, the C interface and the fixtures: every lane builds or links them.
                ("src/core/src/layout/mod.rs", both), ("src/core/tests/layout.rs", both), ("src/Cargo.lock", both),
                ("src/capi/include/math_motif.h", both), ("tests/fixtures/core/swift-speech.jsonl", both),
                ("scripts/gate.py", both), ("scripts/fetch-test-fonts.sh", both), (".gitignore", both),
                # The document that a test of the core includes: every lane that builds the Rust tests.
                ("doc/supported-attributes.md", both),
                # Every lane's own command.
                ("queuekeeper.json", both),
                # The Swift package, its tests and the validation tools: not the Android and Windows bindings.
                ("Package.swift", apple), ("src/bindings/apple/Sources/MathMotif/MathBox.swift", apple),
                ("tests/apple/MathMotifTests.swift", apple), ("tools/externalvalidation/compare.py", apple),
                ("README.md", apple),
                # The workspace's Windows crate, which the Rust tests and the Windows bindings both build.
                ("src/bindings/windows/native/src/lib.rs", both),
                # The Android and Windows bindings: not the Swift suites.
                ("src/bindings/android/src/main/kotlin/com/vocaro/mathmotif/Native.kt", platform),
                ("src/bindings/android/src/main/jni/math_motif_jni.c", platform),
                ("src/bindings/windows/dotnet/MathMotif/Native.cs", platform),
                ("src/bindings/windows/cpp/include/math_motif.hpp", platform),
                ("scripts/platform_gate.py", platform), ("scripts/build-android.sh", platform),
                ("doc/licenses/RUST-CRATES.txt", platform), ("LICENSE", platform),
                ("tools/layoutperformance/data/formulas.tsv", platform),
                # What no lane builds or tests: the checks alone, which hold the script tests.
                (".github/workflows/android.yml", checks), ("scripts/release.py", checks),
                ("scripts/tests/test_release.py", checks), ("tools/layoutperformance/benchmark.py", checks),
                ("doc/examples/Drawing.swift", checks), ("doc/user-guide.md", checks),
                ("doc/examples/native/README.md", checks), ("CHANGELOG.md", checks), ("SECURITY.md", checks)):
            with self.subTest(path=path):
                self.assertIn(path, self.files)
                self.assertEqual(lanes_for(self.config, path), expected)
        # Documentation alone runs the documentation lanes and no gate lane. One path that a lane reads brings
        # the lane to the whole change.
        self.assertEqual(lanes_for(self.config, *self.prose), [])
        self.assertEqual(lanes_for(self.config, *self.prose, "tests/apple/MathMotifTests.swift"), apple)
        self.assertEqual(lanes_for(self.config, "tests/apple/MathMotifTests.swift",
                                   "src/bindings/android/build.gradle.kts"), both)
        for path in self.files:
            lanes = lanes_for(self.config, path)
            if path.startswith("src/bindings/android/"):
                self.assertEqual(lanes, platform, path)
            if path.startswith(("src/bindings/apple/", "tests/apple/", "tools/externalvalidation/")):
                self.assertEqual(lanes, apple, path)
            if path.startswith("src/bindings/windows/"):
                self.assertEqual(lanes, both if path.startswith("src/bindings/windows/native/") else platform, path)
            if under(path, CORE):
                self.assertEqual(lanes, both, path)
            if not queue_config.unread(self.config, path):
                self.assertIn(CHECKS, lanes, path)

    def test_a_document_that_the_queue_takes_as_code_runs_the_lanes_that_read_it(self):
        """A document that `queue.unread.exclude` names would run every gate lane if no lane's inputs named
        it. The checks' inputs name every path, so each lane that reads one names it too."""
        excluded = self.config["queue"]["unread"]["exclude"]
        self.assertEqual({key: sorted({lane for path in tracked(key) for lane in lanes_for(self.config, path)})
                          for key in excluded},
                         {"README.md": sorted([CHECKS, "gate"]),
                          "CHANGELOG.md": [CHECKS],
                          "doc/supported-attributes.md": sorted(EVERY_LANE),
                          "doc/user-guide.md": [CHECKS],
                          "doc/binding-parity.md": [CHECKS],
                          "doc/examples/native/README.md": [CHECKS],
                          "doc/licenses/": sorted([CHECKS, "gate-platform"])})


if __name__ == "__main__":
    unittest.main()
