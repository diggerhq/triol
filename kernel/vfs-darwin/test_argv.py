"""Exercise the normal K05 QEMU command without starting a guest."""
import os
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check  # noqa: E402


class QemuArguments(unittest.TestCase):
    def test_temporary_name_is_not_a_device(self):
        image = "/tmp/tmppduc99pz/input.img"
        argv = check.qemu_argv("guest", image)
        self.assertEqual(argv[argv.index("-drive") + 1],
                         f"if=none,id=d0,format=raw,file={image},readonly=on")
        self.assertEqual(argv[argv.index("-nic") + 1], "none")

    def test_drive_option_separator_rejected(self):
        with self.assertRaisesRegex(SystemExit, "comma"):
            check.qemu_argv("guest", "/tmp/test,readonly=off/input.img")

    def test_forbidden_options_still_rejected(self):
        for option in ("virtio-9p-device", "fsdev", "netdev", "hostfwd"):
            with self.subTest(option=option), patch.object(check, "MACHINE", option):
                with self.assertRaisesRegex(SystemExit, "host mount or network"):
                    check.qemu_argv("guest", "/tmp/input.img")


if __name__ == "__main__":
    unittest.main()
