import os
from pathlib import Path
import subprocess
import tempfile
import unittest


SCRIPT = Path(__file__).resolve().parents[1] / "android-cargo.sh"


class AndroidCargoTests(unittest.TestCase):
    def profile_settings(self, **settings):
        """The profile settings that the script gives Cargo, for which `env` stands in here."""
        environment = {name: value for name, value in os.environ.items() if not name.startswith("CARGO_PROFILE_")}
        with tempfile.TemporaryDirectory() as ndk:
            (Path(ndk) / "toolchains/llvm/prebuilt/host/bin").mkdir(parents=True)
            result = subprocess.run([SCRIPT], env={**environment, "ANDROID_NDK_HOME": ndk, "CARGO": "env", **settings},
                                    capture_output=True, text=True, check=True)
        return {line for line in result.stdout.splitlines() if line.startswith("CARGO_PROFILE_")}

    def test_debug_builds_carry_line_tables_and_release_builds_are_left_alone(self):
        self.assertEqual(self.profile_settings(), {"CARGO_PROFILE_DEV_DEBUG=line-tables-only"})

    def test_a_setting_in_the_environment_wins(self):
        for value in ("full", "0"):
            with self.subTest(value=value):
                self.assertEqual(self.profile_settings(CARGO_PROFILE_DEV_DEBUG=value), {f"CARGO_PROFILE_DEV_DEBUG={value}"})


if __name__ == "__main__":
    unittest.main()
