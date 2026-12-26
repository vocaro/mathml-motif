#!/usr/bin/env python3
"""Pre-landing checks of the Android and Windows bindings, and of the Rust tests on Android, on the maintainer Mac."""
import contextlib
import os
import fcntl
from pathlib import Path
import re
import shutil
import socket
import subprocess
import tempfile
import time
import tomllib
import xml.etree.ElementTree as ET

from gate import (BUILD, CACHE, CARGO_ENVIRONMENT, Failed, ROOT, TEST_ENVIRONMENT, Unmeasured,
                  counted_rust_tests, outcomes, report, run, status, stop, tree)

WINDOWS = ROOT / 'src/bindings/windows'
ANDROID = ROOT / 'src/bindings/android'
# The pinned Rust, from the file that names it for rustup, and the NDK. The build scripts and the hosted
# workflows name them too, and scripts/tests/test_pins.py fails when one names another.
RUST = tomllib.loads((ROOT / 'src/rust-toolchain.toml').read_text())['toolchain']['channel']
NDK = '29.0.14206865'
MSVC = 'x86_64-pc-windows-msvc'
FEATURES = {'native': 'latex,rust-graphemes,rust-bidi,native-xml,native-ink',
            'rust': 'latex,rust-graphemes,rust-bidi,rust-xml,rust-encodings'}
DEFAULTS = {f'MATH_MOTIF_{name}': 'auto' for name in ('ENCODINGS', 'GRAPHEMES', 'BIDI', 'XML', 'INK')}
DEFAULTS['MATH_MOTIF_INPUT_FORMATS'] = 'both'
# Rust's target for the ABI of the gate's emulator, and where the gate's setup puts the fonts that the tests read.
ANDROID_TARGET = 'aarch64-linux-android'
FONTS = ROOT / 'src/target/test-fonts'
# Each command's hang bound in seconds, far above what any takes (doc/developer-guide.md#time-limits).
BOUND = 1200


def executable(name):
    found = shutil.which(name)
    if not found:
        raise Unmeasured(f'install {name} on the platform gate Mac')
    return found


def rust_tool(name):
    result = subprocess.run([executable('rustup'), 'which', '--toolchain', RUST, name],
                            capture_output=True, text=True, timeout=30)
    if result.returncode:
        raise Unmeasured(f'missing Rust {RUST} {name}')
    return result.stdout.strip()


def rust_environment():
    return {**CARGO_ENVIRONMENT, 'RUSTC': rust_tool('rustc'), 'RUSTDOC': rust_tool('rustdoc')}


def rust_command(*arguments):
    return [rust_tool('cargo'), *arguments,
            '--manifest-path', ROOT / 'src/Cargo.toml', '--locked', '--package', 'math-motif-windows']


def required(command, env=None, timeout=BOUND, failure=None):
    result, output = run(command, timeout=timeout, env=env)
    if result:
        raise Failed(failure or f'{command[0]} exited {result}')
    return output


def windows_check():
    llvm = Path(os.environ.get('MATH_MOTIF_GATE_LLVM', '/opt/homebrew/opt/llvm/bin'))
    if not (llvm / 'llvm-lib').is_file() or not (llvm / 'clang').is_file():
        raise Unmeasured('install Homebrew llvm or set MATH_MOTIF_GATE_LLVM to its bin directory')
    # stacker only compiles a Windows stack query. Cargo checks the Rust units without linking;
    # these two declarations are all that its C file needs from the Windows SDK for this check.
    with tempfile.TemporaryDirectory() as scratch:
        (Path(scratch) / 'windows.h').write_text('typedef void *PVOID;\nPVOID GetCurrentFiber(void);\n')
        env = {**rust_environment(), 'PATH': f'{llvm}:{os.environ["PATH"]}',
               f'AR_{MSVC.replace("-", "_")}': str(llvm / 'llvm-lib'),
               f'CFLAGS_{MSVC.replace("-", "_")}': f'-I {scratch}'}
        for features in FEATURES.values():
            required(rust_command('check', '--tests', '--target', MSVC, '--no-default-features',
                                  '--features', features), env)
    return f'{MSVC} library and tests type-checked in both backend configurations'


def cpp_count(output):
    match = re.search(r'^(\d+) of (\d+) tests passed, \d+ checks$', output, re.M)
    if not match or int(match[1]) == 0 or match[1] != match[2]:
        raise Failed('C++ reported missing or unsuccessful test totals')
    return int(match[1])


def csharp_count(output):
    match = re.search(r'^(\d+) passed, (\d+) failed, (\d+) skipped \(Windows only\)$', output, re.M)
    if not match or int(match[1]) == 0 or int(match[2]):
        raise Failed('C# reported missing or unsuccessful test totals')
    return int(match[1]), int(match[3])


def windows_tests():
    cmake, dotnet = executable('cmake'), executable('dotnet')
    required(rust_command('build', '--release', '--features', 'rust-encodings'), rust_environment())
    library = ROOT / 'src/target/release'
    build = BUILD / 'windows-cpp'
    required([cmake, '-S', WINDOWS / 'cpp', '-B', build,
              f'-DMATH_MOTIF_LIBRARY_DIR={library}', '-DCMAKE_BUILD_TYPE=Release'])
    required([cmake, '--build', build, '--parallel', '2'])
    cpp = cpp_count(required([build / 'math_motif_tests']))
    cs, skipped = csharp_count(required([dotnet, 'run', '--project', WINDOWS / 'dotnet/MathMotif.Tests'],
                                         {'MATHML_NATIVE_LIBRARY': str(library / 'libmath_motif_windows.dylib')}))
    print(f'Executed {cpp + cs} tests; {skipped} Windows-only C# cases excluded')
    return f'{cpp} C++ and {cs} C# tests passed; {skipped} C# tests require Windows'


def sdk_paths():
    default = Path.home() / 'Library/Android/sdk'
    roots = [Path(os.environ.get('ANDROID_HOME', default)), default,
             Path('/opt/homebrew/share/android-commandlinetools')]
    sdk = next((root for root in roots if (root / 'platforms/android-36').is_dir() and
                (root / 'build-tools/36.0.0').is_dir()), None)
    emulator = next((root / 'emulator/emulator' for root in roots if
                     (root / 'emulator/emulator').is_file() and
                     (root / 'system-images/android-35/default/arm64-v8a').is_dir()), None)
    adb = next((root / 'platform-tools/adb' for root in roots if (root / 'platform-tools/adb').is_file()), None)
    ndk = next((root for root in [Path(os.environ.get('ANDROID_NDK_HOME', default / 'ndk' / NDK)),
                                 *(root / 'ndk' / NDK for root in roots)] if root.is_dir()), None)
    if not all((sdk, adb, emulator, ndk)):
        raise Unmeasured(f'Android gate needs SDK 36, build-tools 36.0.0, NDK {NDK}, adb and API 35 arm64 emulator')
    return sdk, adb, emulator, ndk


def android_count(folder, serial=None):
    passed = 0
    for path in sorted(folder.rglob('TEST-*.xml')):
        suite = ET.parse(path).getroot()
        if suite.tag not in ('testsuite', 'testsuites'):
            raise Failed(f'unexpected Android test report {path}')
        if serial is not None:
            devices = {node.get('value') for node in suite.findall('.//properties/property[@name="device"]')}
            if devices != {serial}:
                raise Failed(f'Android reported unexpected devices {devices}; expected {serial}')
        total, failures, errors, ignored = (int(suite.attrib.get(key, '0')) for key in
                                            ('tests', 'failures', 'errors', 'skipped'))
        if failures or errors or ignored:
            raise Failed(f'Android reported {failures + errors} failures and {ignored} skipped cases')
        passed += total
    if passed <= 0:
        raise Failed('Android reported no executed tests')
    return passed


def available_port():
    for port in range(5580, 5680, 2):
        with socket.socket() as console, socket.socket() as adb:
            try:
                console.bind(('127.0.0.1', port))
                adb.bind(('127.0.0.1', port + 1))
            except OSError:
                continue
            return port
    raise Unmeasured('no free Android emulator port')


def adb_text(adb, serial, *arguments):
    result = subprocess.run([adb, '-s', serial, *arguments], capture_output=True, text=True, timeout=15)
    return result.stdout.strip() if result.returncode == 0 else ''


@contextlib.contextmanager
def android_emulator(adb, emulator):
    avd = os.environ.get('MATH_MOTIF_GATE_ANDROID_AVD', 'mathml-motif')
    variants = required([emulator, '-list-avds'], timeout=30).splitlines()
    if avd not in variants:
        raise Unmeasured(f'create the API 35 arm64-v8a default AVD {avd}, or set MATH_MOTIF_GATE_ANDROID_AVD')
    required([adb, 'start-server'], timeout=60)
    port = available_port()
    serial = f'emulator-{port}'
    BUILD.mkdir(parents=True, exist_ok=True)
    with (BUILD / 'android-emulator.log').open('w') as log:
        process = subprocess.Popen([emulator, '-avd', avd, '-read-only', '-port', str(port), '-no-window',
                                    '-no-audio', '-no-snapshot', '-no-boot-anim', '-gpu', 'swiftshader_indirect'],
                                   stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
        try:
            deadline = time.monotonic() + 600
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    raise Unmeasured(f'emulator exited; see {log.name}')
                if adb_text(adb, serial, 'shell', 'getprop', 'sys.boot_completed') == '1':
                    break
                time.sleep(2)
            else:
                raise Unmeasured(f'emulator did not boot; see {log.name}')
            api = adb_text(adb, serial, 'shell', 'getprop', 'ro.build.version.sdk')
            abi = adb_text(adb, serial, 'shell', 'getprop', 'ro.product.cpu.abi')
            if (api, abi) != ('35', 'arm64-v8a'):
                raise Unmeasured(f'emulator {serial} booted API {api}, ABI {abi}; expected API 35 arm64-v8a')
            yield serial
        finally:
            stop(process)


def rust_test_command(*arguments):
    """The workspace's tests for the emulator's ABI, as the hosted Android workflow builds and runs them."""
    return [ROOT / 'scripts/android-cargo.sh', 'test', '--manifest-path', ROOT / 'src/Cargo.toml', '--locked',
            '--target', ANDROID_TARGET, *arguments]


def rust_test_environment(ndk, adb):
    """What the Rust tests build and run with: the pinned Rust by path, since another may come first in PATH and
    its rustdoc cannot build the documentation tests for Android; adb, which Cargo's runner,
    scripts/android-run.sh, calls by name; and the fonts, which the runner copies to the device, with the
    hosted workflow's requirements of them. The tests are built without debug information, which changes
    no warning and no result: with it each test binary is six times as large, and the runner copies every
    one to the emulator."""
    return {**rust_environment(), 'CARGO': rust_tool('cargo'), 'CARGO_PROFILE_DEV_DEBUG': '0',
            'ANDROID_NDK_HOME': str(ndk), 'PATH': f'{adb.parent}:{os.environ["PATH"]}',
            'MATHML_FONT_DIRECTORY': str(FONTS),
            **{name: TEST_ENVIRONMENT[name] for name in ('MATHML_REQUIRE_FONTS', 'MATHML_REQUIRE_FONT_ORACLE')}}


def android_tests():
    sdk, adb, emulator, ndk = sdk_paths()
    gradle = executable('gradle')
    if any(not (FONTS / name).is_file() for name in TEST_ENVIRONMENT['MATHML_REQUIRE_FONTS'].split()):
        raise Unmeasured('run scripts/fetch-test-fonts.sh src/target/test-fonts before the gate')
    env = {**DEFAULTS, **CARGO_ENVIRONMENT, 'ANDROID_HOME': str(sdk), 'ANDROID_SDK_ROOT': str(sdk),
           'ANDROID_NDK_HOME': str(ndk)}
    rust = rust_test_environment(ndk, adb)
    # Serialize Android gate runs on this host, independently of the provisioning lock.
    CACHE.mkdir(parents=True, exist_ok=True)
    with (CACHE / 'android-gate.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        required([ROOT / 'scripts/build-android.sh', 'arm64-v8a'], env)
        # Before the emulator starts: tests that do not build for Android need none. An item that only
        # tests left out there use is unused in this build, which is an error.
        required(rust_test_command('--no-run'), rust, failure='the Rust tests did not build for Android')
        with android_emulator(adb, emulator) as serial:
            # adb reaches this emulator alone, for Cargo's runner as for Gradle. The device has the
            # fixtures and the fonts and nothing else of the checkout, so a test that reads another file fails.
            try:
                rust_count = counted_rust_tests(*run(rust_test_command(), timeout=BOUND,
                                                     env={**rust, 'ANDROID_SERIAL': serial}))
            except Failed as error:
                raise Failed(f'Rust tests: {error}')
            result = ANDROID / 'build/outputs/androidTest-results/connected'
            shutil.rmtree(result, ignore_errors=True)
            probes = ('com.vocaro.mathmotif.RenderingProbe,com.vocaro.mathmotif.PackageProbe,'
                      'com.vocaro.mathmotif.FontComparisonProbe')
            required([gradle, '--offline', '--no-daemon', '-p', ANDROID, 'connectedDebugAndroidTest',
                      '-Pandroid.testInstrumentationRunnerArguments.requireFonts=true',
                      f'-Pandroid.testInstrumentationRunnerArguments.notClass={probes}'],
                     {**env, 'ANDROID_SERIAL': serial})
            count = android_count(result, serial)
    # Queuekeeper counts the Rust tests from the lines that each test binary printed above.
    print(f'Executed {count} tests')
    return f'{rust_count} Rust tests and {count} Android instrumentation tests passed, none ignored or skipped'


if __name__ == '__main__':
    before = tree()
    results = outcomes([('Windows MSVC check', windows_check), ('Windows portable tests', windows_tests),
                        ('Android emulator tests', android_tests)])
    if tree() != before:
        results.append(('checkout', 'failed', 'a step changed the checkout'))
    report('Platform gate', results)
    raise SystemExit(status(results))
