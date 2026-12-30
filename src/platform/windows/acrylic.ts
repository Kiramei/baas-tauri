export const supportsWindowAcrylic =
  typeof __WITH_TAURI__ !== "undefined" &&
  __WITH_TAURI__ &&
  !__WITH_ANDROID__ &&
  typeof navigator !== "undefined" &&
  navigator.userAgent.includes("Windows");
