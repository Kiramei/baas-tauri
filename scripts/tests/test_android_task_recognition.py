import os
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

import numpy as np

PYTHON_ROOT = Path(__file__).resolve().parents[2] / "src-tauri/gen/android/app/src/main/python"


class TaskRecognitionTest(unittest.TestCase):
    def setUp(self):
        self.frame = np.zeros((720, 1280, 3), dtype=np.uint8)
        self.home = SimpleNamespace(
            MAIN_PAGE_IMG_REACTIONS={"normal_task_task-info": (1126, 139)},
            SERVER_MAIN_PAGE_IMG_REACTIONS={"CN": {}, "JP": {}},
        )
        self.lesson = SimpleNamespace(
            picture=SimpleNamespace(match_img_feature=Mock(return_value=True)),
            resize_ss_image=Mock(return_value=self.frame),
            check_region_availability=Mock(return_value="available"),
            get_lesson_each_region_status=Mock(side_effect=lambda _: ["unknown"] * 9),
        )

    def install(self, native=True):
        class Thread:
            server = "CN"
            flag_run = True
            update_screenshot_array = Mock()
            check_resolution = Mock()

            def init_rgb(self):
                self.rgb_feature = {
                    "event_normal": [[], [[35, 55, 56, 76, 77, 97], [235, 255] * 3]],
                    "event_hard": [[], [[230, 255] * 3, [188, 208, 56, 76, 55, 85]]],
                    "explore-task-grid-mode": [[], [[235, 255] * 3, [159, 179, 214, 234, 235, 255]]],
                    "explore-task-simple-mode": [[], [[186, 206, 238, 255, 168, 188], [235, 255] * 3]],
                    "reward_acquired": [[], [[245, 255, 235, 255, 75, 105], [0, 127] * 3]],
                    "other": [[], [[235, 255] * 3]],
                }
                return True

        modules = {
            "core": SimpleNamespace(main_page=self.home),
            "core.Baas_thread": SimpleNamespace(Baas_thread=Thread),
            "module": SimpleNamespace(lesson=self.lesson),
        }
        env = {"BAAS_ANDROID": "1", "BAAS_ANDROID_NATIVE_CAPTURE": str(int(native))}
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, env), \
                patch.dict(sys.modules, modules), patch.object(sys, "path", [str(PYTHON_ROOT), *sys.path]):
            from android_backend import bootstrap
            bootstrap._write_android_runtime_injection(Path(tmp))
            injection = {}
            exec((Path(tmp) / "android_runtime_injection.py").read_text(encoding="utf-8"), injection)
            injection["_patch_baas_thread"]()
            injection["_patch_baas_thread"]()
        thread = Thread()
        thread.update_screenshot_array = Mock()
        return thread

    def test_only_cn_tab_whites_and_reward_title_change(self):
        baas = self.install()
        self.assertTrue(baas.init_rgb())
        ranges = baas.rgb_feature
        for name, index, rgb in (("event_normal", 1, (232, 240, 251)),
                                 ("event_hard", 0, (226, 235, 246)),
                                 ("explore-task-grid-mode", 0, (231, 235, 232)),
                                 ("explore-task-simple-mode", 1, (231, 235, 232)),
                                 ("reward_acquired", 0, (237, 239, 86))):
            bounds = ranges[name][1][index]
            self.assertTrue(all(bounds[2*i] <= v <= bounds[2*i+1] for i, v in enumerate(rgb)))
        self.assertEqual(ranges["event_normal"][1][0], [35, 55, 56, 76, 77, 97])
        self.assertEqual(ranges["event_hard"][1][1], [188, 208, 56, 76, 55, 85])
        self.assertEqual(ranges["reward_acquired"][1][1], [0, 127] * 3)
        self.assertEqual(ranges["other"][1][0], [235, 255] * 3)
        baas.server = "JP"
        baas.init_rgb()
        self.assertEqual(baas.rgb_feature["event_normal"][1][1], [235, 255] * 3)

    def test_home_close_target_is_cn_only_and_respects_backend_overrides(self):
        self.install()
        rules = self.home.SERVER_MAIN_PAGE_IMG_REACTIONS
        self.assertEqual(rules["CN"]["normal_task_task-info"], (1128, 110))
        self.assertEqual(rules["JP"], {})
        rules["CN"]["normal_task_task-info"] = (1128, 114)
        self.install()
        self.assertEqual(rules["CN"]["normal_task_task-info"], (1128, 114))

    def test_lesson_rechecks_popup_and_preserves_backend_decisions(self):
        read = self.lesson.get_lesson_each_region_status
        read.side_effect = [["unknown"] * 9, ["lock", "done", "available"] + ["no activity"] * 6]
        baas = self.install()
        self.assertEqual(self.lesson.get_lesson_each_region_status(baas)[:3], ["lock", "done", "available"])
        baas.update_screenshot_array.assert_called_once()
        self.lesson.check_region_availability.assert_not_called()

    def test_near_white_requires_a_patch_and_checks_for_completed_lessons(self):
        baas = self.install()
        baas.server = "JP"
        self.frame[237:240, 288:291] = (248, 243, 237)
        self.frame[238, 643] = (255, 255, 255)
        self.frame[237:240, 984:987] = (255, 232, 232)
        self.lesson.check_region_availability.return_value = "done"
        self.assertEqual(self.lesson.get_lesson_each_region_status(baas), ["done"] + ["unknown"] * 8)
        self.assertEqual(baas.update_screenshot_array.call_count, 2)
        self.lesson.check_region_availability.assert_called_once_with(0, self.frame)

    def test_no_fallback_on_popup_loss_cancellation_or_other_servers(self):
        self.frame.fill(244)
        baas = self.install()
        self.lesson.picture.match_img_feature.return_value = False
        read = self.lesson.get_lesson_each_region_status
        self.assertEqual(read(baas), ["unknown"] * 9)
        self.lesson.picture.match_img_feature.return_value = True
        baas.flag_run = False
        self.assertEqual(read(baas), ["unknown"] * 9)
        baas.flag_run = True
        baas.server = "Global"
        self.assertEqual(read(baas), ["unknown"] * 9)
        self.assertEqual(baas.update_screenshot_array.call_count, 2)
        self.lesson.check_region_availability.assert_not_called()

    def test_non_native_capture_keeps_original_behavior(self):
        baas = self.install(native=False)
        baas.init_rgb()
        self.assertEqual(baas.rgb_feature["event_normal"][1][1], [235, 255] * 3)
        self.assertEqual(self.lesson.get_lesson_each_region_status(baas), ["unknown"] * 9)
        baas.update_screenshot_array.assert_not_called()
