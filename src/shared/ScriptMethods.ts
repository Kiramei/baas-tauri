const DESKTOP_ONLY_METHODS = new Set(["nemu", "mss", "pyautogui", "android_local"]);

/** Keep an imported value visible, while preventing selection of unsupported methods. */
export function scriptMethodOptions(
  methods: unknown,
  selected: string,
  webui: boolean,
  windowsDesktop = !webui
) {
  const values = Array.isArray(methods)
    ? methods.filter((value): value is string => typeof value === "string")
    : [];
  const restrictHostMethods = webui || !windowsDesktop;
  const available = restrictHostMethods
    ? values.filter((value) => !DESKTOP_ONLY_METHODS.has(value))
    : values;
  if (selected && !available.includes(selected)) available.push(selected);
  return [...new Set(available)].map((value) => ({
    value,
    disabled: restrictHostMethods && DESKTOP_ONLY_METHODS.has(value),
  }));
}
