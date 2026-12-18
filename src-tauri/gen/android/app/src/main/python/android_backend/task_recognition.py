"""Compatibility for near-white and yellow UI elements on Android game displays."""

from functools import wraps


# Match only the known ranges in each profile's freshly loaded RGB table. Leave
# the selected tab, the dim background and any newer backend rules untouched.
_CN_RANGES = (
    ("event_normal", [235, 255] * 3, [222, 255, 228, 255, 235, 255]),
    ("event_hard", [230, 255] * 3, [222, 255, 228, 255, 230, 255]),
    ("explore-task-grid-mode", [235, 255] * 3, [222, 255] * 3),
    ("explore-task-simple-mode", [235, 255] * 3, [222, 255] * 3),
    ("reward_acquired", [245, 255, 235, 255, 75, 105], [230, 255, 225, 255, 75, 105]),
)


def _adjust_cn_colors(features):
    for name, old, new in _CN_RANGES:
        feature = features.get(name)
        if not feature or len(feature) != 2:
            continue
        for bounds in feature[1]:
            if bounds == old:
                bounds[:] = new


def _lesson_status(baas, lesson, read_status):
    statuses = read_status(baas)
    if baas.server not in ("CN", "JP") or len(statuses) != 9 or "unknown" not in statuses:
        return statuses

    # The popup title can appear before its tiles finish fading in. Never
    # classify a fresh frame until the same popup has been confirmed again.
    for _ in range(2):
        if not baas.flag_run or not all(status == "unknown" for status in statuses):
            break
        baas.update_screenshot_array()
        if not lesson.picture.match_img_feature(baas, "lesson_all-locations"):
            continue
        statuses = read_status(baas)
    if not baas.flag_run or "unknown" not in statuses or not lesson.picture.match_img_feature(
        baas, "lesson_all-locations"
    ):
        return statuses

    # Only recover neutral, near-white tiles. The backend still decides whether
    # the lesson has already been completed and which students to prioritize.
    frame = lesson.resize_ss_image(baas, (0, 0, 1280, 720))
    if frame.shape != (720, 1280, 3):
        return statuses
    for index, status in enumerate(statuses):
        if status != "unknown":
            continue
        row, column = divmod(index, 3)
        x, y = (289, 643, 985)[column], (238, 391, 543)[row]
        patch = frame[y - 1:y + 2, x - 1:x + 2]
        low = patch.min(axis=2)
        high = patch.max(axis=2)
        if ((low >= 232) & (high - low <= 18)).sum() >= 6:
            statuses[index] = lesson.check_region_availability(index, frame)
    return statuses


def install_task_recognition(baas_thread, lesson, main_page):
    """Called once per backend import by the embedded runtime injection."""
    # The CN mission dialog's close icon is higher than the activity dialog's.
    common = getattr(main_page, "MAIN_PAGE_IMG_REACTIONS", {})
    cn = getattr(main_page, "SERVER_MAIN_PAGE_IMG_REACTIONS", {}).get("CN")
    if cn is not None and common.get("normal_task_task-info") == (1126, 139):
        cn.setdefault("normal_task_task-info", (1128, 110))

    init_rgb = getattr(baas_thread, "init_rgb", None)
    if init_rgb is not None:
        @wraps(init_rgb)
        def load_colors(baas):
            result = init_rgb(baas)
            if baas.server == "CN" and isinstance(baas.rgb_feature, dict):
                _adjust_cn_colors(baas.rgb_feature)
            return result

        baas_thread.init_rgb = load_colors

    read_status = getattr(lesson, "get_lesson_each_region_status", None)
    if read_status is not None and hasattr(lesson, "check_region_availability"):
        @wraps(read_status)
        def read_lesson_tiles(baas):
            return _lesson_status(baas, lesson, read_status)

        lesson.get_lesson_each_region_status = read_lesson_tiles
