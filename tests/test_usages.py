import unittest

from xiaomi_vibe.bridge import VibeBridge
from xiaomi_vibe.hid_usages import PRODUCT_ID, VENDOR_ID, button_for_usage
from xiaomi_vibe.inject import KeyInjector


class FakeInjector(KeyInjector):
    def __init__(self) -> None:
        self.events: list[tuple[str, list[str]]] = []
        self._held = None

    def down(self, keys):
        self.events.append(("down", list(keys)))

    def up(self, keys=None):
        self.events.append(("up", list(keys or [])))

    def tap(self, keys):
        self.events.append(("tap", list(keys)))


class UsageTests(unittest.TestCase):
    def test_identity(self) -> None:
        self.assertEqual(VENDOR_ID, 0x2717)
        self.assertEqual(PRODUCT_ID, 0x32B8)
        self.assertEqual(button_for_usage(0x07, 0x3E), "mic")
        self.assertEqual(button_for_usage(0x07, 0x28), "ok")
        self.assertEqual(button_for_usage(0x07, 0xF1), "back")

    def test_ok_is_return(self) -> None:
        bridge = VibeBridge.from_path(FakeInjector())
        self.assertIn("return", bridge.handle("ok", True))
        self.assertIn("return", bridge.handle("ok", False))

    def test_menu_opens_composer(self) -> None:
        injector = FakeInjector()
        bridge = VibeBridge.from_path(injector)
        bridge.handle("menu", True)
        bridge.handle("menu", False)
        self.assertEqual(injector.events[-1], ("tap", ["command", "i"]))


if __name__ == "__main__":
    unittest.main()
