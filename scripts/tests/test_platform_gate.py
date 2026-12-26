import contextlib
import io
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import platform_gate as gate
from queuekeeper.lane_results import counted  # noqa: E402

SERIAL = 'emulator-5580'
# What two test binaries and the documentation tests print on the device.
RUST_LOG = ('test result: ok. 470 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 9.10s\n'
            'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n'
            'test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.52s\n')


def words(command):
    """A command as a workflow writes it, from the root of the checkout."""
    return ' '.join(os.path.relpath(part, gate.ROOT) if isinstance(part, Path) else part for part in command)


class PlatformGateTests(unittest.TestCase):
    def test_queue_requires_the_platform_gate(self):
        config = json.loads((gate.ROOT / 'queuekeeper.json').read_text())
        self.assertIn('gate-platform', config['queue']['lanes'])
        self.assertTrue(config['lanes']['gate-platform']['here'])

    def test_portable_counts_must_report_success_and_nonzero_tests(self):
        self.assertEqual(gate.cpp_count('38 of 38 tests passed, 100 checks\n'), 38)
        self.assertEqual(gate.csharp_count('38 passed, 0 failed, 8 skipped (Windows only)\n'), (38, 8))
        for parse, negative in ((gate.cpp_count, ('0 of 0 tests passed, 0 checks', '2 of 3 tests passed, 10 checks', '')),
                                (gate.csharp_count, ('0 passed, 0 failed, 8 skipped (Windows only)',
                                                     '3 passed, 1 failed, 8 skipped (Windows only)', ''))):
            for text in negative:
                with self.subTest(text=text), self.assertRaises(gate.Failed):
                    parse(text)

    def test_android_must_report_tests_and_no_failures_or_skips(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with self.assertRaises(gate.Failed):
                gate.android_count(root)
            path = root / 'TEST-emulator.xml'
            for attributes in ('tests="0"', 'tests="3" failures="1"', 'tests="3" errors="1"', 'tests="3" skipped="1"'):
                path.write_text(f'<testsuite {attributes}/>')
                with self.subTest(attributes=attributes), self.assertRaises(gate.Failed):
                    gate.android_count(root)
            path.write_text('<testsuite tests="53" failures="0" errors="0" skipped="0"/>')
            self.assertEqual(gate.android_count(root), 53)

    def test_android_suites_aggregate_and_report_the_expected_device(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'TEST-emulator.xml').write_text(
                '<testsuites tests="53" failures="0" errors="0" skipped="0">'
                '<testsuite tests="53"><properties><property name="device" value="emulator-5580"/>'
                '</properties></testsuite></testsuites>')
            self.assertEqual(gate.android_count(root, 'emulator-5580'), 53)
            with self.assertRaises(gate.Failed):
                gate.android_count(root, 'emulator-5582')


class AndroidRustTests(unittest.TestCase):
    """The workspace's Rust tests on the gate's emulator, as the hosted Android workflow builds and runs them."""

    @classmethod
    def setUpClass(cls):
        cls.workflow = (gate.ROOT / '.github/workflows/android.yml').read_text()

    def test_the_gate_runs_the_hosted_commands_for_its_emulators_abi(self):
        hosted = re.findall(r'^\s*(?:run: )?(scripts/android-cargo\.sh test .+)$', self.workflow, re.M)
        self.assertEqual([line.replace('x86_64-linux-android', gate.ANDROID_TARGET) for line in hosted],
                         [words(gate.rust_test_command('--no-run')), words(gate.rust_test_command())])
        # The ABI that the gate builds the package for and requires of its emulator.
        self.assertIn(f' arm64-v8a:{gate.ANDROID_TARGET}:', (gate.ROOT / 'scripts/build-android.sh').read_text())

    def test_the_tests_take_the_pinned_rust_and_the_hosted_requirements(self):
        with mock.patch.object(gate, 'rust_tool', side_effect=lambda name: f'/toolchain/bin/{name}'):
            environment = gate.rust_test_environment(Path('/sdk/ndk'), Path('/sdk/platform-tools/adb'))
        # Another Rust may come first in PATH, and its rustdoc cannot build the documentation tests for Android.
        self.assertEqual({name: environment[name] for name in ('CARGO', 'RUSTC', 'RUSTDOC')},
                         {'CARGO': '/toolchain/bin/cargo', 'RUSTC': '/toolchain/bin/rustc',
                          'RUSTDOC': '/toolchain/bin/rustdoc'})
        self.assertEqual((environment['RUSTFLAGS'], environment['CARGO_NET_OFFLINE']), ('-D warnings', 'true'))
        self.assertIn('RUSTFLAGS: -D warnings', self.workflow)
        self.assertEqual(environment['ANDROID_NDK_HOME'], '/sdk/ndk')
        # Cargo's runner calls adb by name.
        self.assertEqual(environment['PATH'].split(':')[0], '/sdk/platform-tools')
        # No debug information: the runner copies every test binary to the emulator.
        self.assertEqual(environment['CARGO_PROFILE_DEV_DEBUG'], '0')
        # The runner passes every MATHML_ setting on to the device: those of the workflow's step, and no other.
        hosted = {name: value.strip('"') for name, value in re.findall(r'^\s+(MATHML_\w+): (.+)$', self.workflow, re.M)}
        settings = {name: value for name, value in environment.items() if name.startswith('MATHML_')}
        self.assertEqual(sorted(settings), sorted(hosted))
        self.assertEqual(settings.pop('MATHML_FONT_DIRECTORY'), str(gate.FONTS))
        del hosted['MATHML_FONT_DIRECTORY']
        self.assertEqual(settings, hosted)
        self.assertEqual(len(settings['MATHML_REQUIRE_FONTS'].split()), 6)

    def android(self, *results, fonts=None):
        """Run the Android step with gate.run giving `results` in turn, a prepared host and an emulator that
        boots; return what the step did, what ran in order, and what it printed."""
        events, pending = [], list(results)

        def run(command, *, timeout, env=None):
            events.append(([str(part) for part in command], env or {}))
            return pending.pop(0)

        @contextlib.contextmanager
        def emulator(adb, binary):
            events.append('emulator')
            yield SERIAL

        with tempfile.TemporaryDirectory() as directory:
            scratch = Path(directory)
            (scratch / 'fonts').mkdir()
            for name in gate.TEST_ENVIRONMENT['MATHML_REQUIRE_FONTS'].split() if fonts is None else fonts:
                (scratch / 'fonts' / name).write_bytes(b'')
            sdk = (scratch, scratch / 'platform-tools/adb', scratch / 'emulator/emulator', scratch / 'ndk')
            printed = io.StringIO()
            with mock.patch.object(gate, 'run', side_effect=run), \
                    mock.patch.object(gate, 'sdk_paths', return_value=sdk), \
                    mock.patch.object(gate, 'executable', side_effect=lambda name: name), \
                    mock.patch.object(gate, 'rust_tool', side_effect=lambda name: f'/toolchain/bin/{name}'), \
                    mock.patch.object(gate, 'android_emulator', emulator), \
                    mock.patch.object(gate, 'android_count', return_value=61), \
                    mock.patch.object(gate, 'FONTS', scratch / 'fonts'), \
                    mock.patch.object(gate, 'CACHE', scratch / 'cache'), \
                    mock.patch.object(gate, 'ANDROID', scratch / 'android'), \
                    contextlib.redirect_stdout(printed):
                try:
                    result = gate.android_tests()
                except (gate.Failed, gate.Unmeasured) as error:
                    result = error
        return result, events, printed.getvalue()

    def test_the_tests_build_before_the_emulator_starts_and_run_on_it(self):
        result, events, printed = self.android((0, ''), (0, ''), (0, RUST_LOG), (0, ''))
        self.assertEqual(result, '474 Rust tests and 61 Android instrumentation tests passed, none ignored or skipped')
        (package, _), (build, building), started, (tests, testing), (gradle, instrumenting) = events
        self.assertEqual(package[0], str(gate.ROOT / 'scripts/build-android.sh'))
        self.assertEqual(build, [str(part) for part in gate.rust_test_command('--no-run')])
        self.assertEqual(started, 'emulator')
        self.assertEqual(tests, [str(part) for part in gate.rust_test_command()])
        self.assertEqual(gradle[0], 'gradle')
        # adb reaches the gate's emulator alone, for Cargo's runner as for Gradle.
        self.assertNotIn('ANDROID_SERIAL', building)
        self.assertEqual(testing, {**building, 'ANDROID_SERIAL': SERIAL})
        self.assertEqual(instrumenting['ANDROID_SERIAL'], SERIAL)
        self.assertEqual((building['RUSTFLAGS'], building['RUSTDOC']), ('-D warnings', '/toolchain/bin/rustdoc'))
        # The gate's own line counts the package's tests; Queuekeeper reads the Rust tests from Cargo's lines.
        self.assertEqual(printed, 'Executed 61 tests\n')
        self.assertEqual(counted(RUST_LOG + printed), (474 + 61, 0))

    def test_tests_that_do_not_build_for_android_fail_before_an_emulator_starts(self):
        result, events, _ = self.android((0, ''), (101, 'error: function `is_of_a_name` is never used\n'))
        self.assertIsInstance(result, gate.Failed)
        self.assertEqual(str(result), 'the Rust tests did not build for Android')
        self.assertEqual(len(events), 2)
        self.assertNotIn('emulator', events)

    def test_the_tests_must_pass_and_some_must_run(self):
        ignored = RUST_LOG.replace('4 passed; 0 failed; 0 ignored', '3 passed; 0 failed; 1 ignored')
        failed = RUST_LOG.replace('ok. 470 passed; 0 failed', 'FAILED. 469 passed; 1 failed')
        none = 'test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n'
        for (status, log), message in (((101, failed), '1 of 474 tests failed'),
                                       ((101, 'error: test failed, to rerun pass `--test layout`\n'), 'exited 101'),
                                       ((0, ignored), '473 tests passed, 1 ignored (at least 1 must pass)'),
                                       ((0, none), '0 tests passed, 0 ignored (at least 1 must pass)'),
                                       ((0, ''), '0 tests passed, 0 ignored (at least 1 must pass)')):
            with self.subTest(message=message):
                result, events, printed = self.android((0, ''), (0, ''), (status, log))
                self.assertIsInstance(result, gate.Failed)
                self.assertEqual(str(result), f'Rust tests: {message}')
                # The package's tests do not run, and the gate counts none.
                self.assertEqual([event if event == 'emulator' else Path(event[0][0]).name for event in events],
                                 ['build-android.sh', 'android-cargo.sh', 'emulator', 'android-cargo.sh'])
                self.assertEqual(printed, '')

    def test_a_missing_required_font_leaves_the_step_unmeasured(self):
        required = gate.TEST_ENVIRONMENT['MATHML_REQUIRE_FONTS'].split()
        for missing in required:
            with self.subTest(missing=missing):
                result, events, _ = self.android(fonts=[name for name in required if name != missing])
                self.assertIsInstance(result, gate.Unmeasured)
                self.assertIn('scripts/fetch-test-fonts.sh src/target/test-fonts', str(result))
                self.assertEqual(events, [])
