/** Millisecond launch offset. Hours keep increasing across midnight. */
export function elapsedTime(ms: number) {
  const value = Math.max(0, Math.floor(ms));
  const two = (n: number) => String(n).padStart(2, "0");
  const hours = two(Math.floor(value / 3_600_000));
  const minutes = two(Math.floor(value / 60_000) % 60);
  const seconds = two(Math.floor(value / 1000) % 60);
  return "+" + [hours, minutes, seconds].join(":") + "." + String(value % 1000).padStart(3, "0");
}
