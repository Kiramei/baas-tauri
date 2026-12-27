import React from "react";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { useLegacyAppearance } from "@/shared/useLegacyAppearance";
import { useWebSocketStore } from "@/store/WebsocketStore";
import { formatIsoToReadable } from "@/shared/GlobalUtilities";
import { IconTooltip } from "@/components/ui/Tooltip";

const normalizeAmount = (value: unknown): number | null => {
  if (typeof value !== "number" && (typeof value !== "string" || value.trim() === "")) {
    return null;
  }
  const numeric = Number(value);
  return Number.isFinite(numeric) && numeric >= 0 ? numeric : null;
};

// A zero timestamp is the backend's unrecorded value, not a reading from 1970.
const isRecordedTime = (timestamp: unknown): timestamp is number =>
  typeof timestamp === "number" &&
  timestamp > 0 &&
  Number.isFinite(new Date(timestamp * 1000).getTime());

/** Share one clock across all readings and suspend it with the home page. */
function useReadingAge(enabled: boolean, language: string) {
  const [now, setNow] = React.useState(Date.now);
  const formatter = React.useMemo(
    () =>
      enabled && typeof Intl.RelativeTimeFormat === "function"
        ? new Intl.RelativeTimeFormat(language, { numeric: "auto", style: "short" })
        : null,
    [enabled, language]
  );
  React.useEffect(() => {
    if (!formatter) return;
    const refresh = () => {
      if (!document.hidden) setNow(Date.now());
    };
    refresh();
    const timer = window.setInterval(refresh, 60_000);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [formatter]);
  return (timestamp: number) => {
    if (!formatter) return new Date(timestamp * 1000).toLocaleString(language);
    const minutes = Math.floor((now / 1000 - timestamp) / 60);
    if (minutes < 1) return formatter.format(0, "second");
    if (minutes < 60) return formatter.format(-minutes, "minute");
    if (minutes < 1440) return formatter.format(-Math.floor(minutes / 60), "hour");
    return formatter.format(-Math.floor(minutes / 1440), "day");
  };
}

/** A horizontally scrollable account summary. */
const AssetsDisplay: React.FC<{ profileId: string }> = ({ profileId }) => {
  const { t, language } = useAppTranslation();
  const appearance = useLegacyAppearance();
  const icons = appearance?.assetIcons;
  const relativeTime = appearance?.relativeTime;
  const config = useWebSocketStore((state) => state.configStore[profileId]);
  const scrollRef = React.useRef<HTMLDivElement>(null);
  const pointerXRef = React.useRef<number | null>(null);
  const pointerYRef = React.useRef<number | null>(null);
  const frameRef = React.useRef<number | null>(null);
  const frameTimeRef = React.useRef(0);

  const stopScroll = React.useCallback(() => {
    if (frameRef.current !== null) cancelAnimationFrame(frameRef.current);
    frameRef.current = null;
    frameTimeRef.current = 0;
  }, []);
  const stopHover = React.useCallback(() => {
    pointerXRef.current = null;
    pointerYRef.current = null;
    stopScroll();
  }, [stopScroll]);

  const edgeSpeed = React.useCallback(() => {
    const element = scrollRef.current;
    if (!element || pointerXRef.current === null || pointerYRef.current === null || document.hidden)
      return 0;
    const overflow = element.scrollWidth - element.clientWidth;
    if (overflow <= 1 || element.clientWidth === 0) return 0;
    const bounds = element.getBoundingClientRect();
    if (
      bounds.width === 0 ||
      bounds.height === 0 ||
      pointerYRef.current < bounds.top ||
      pointerYRef.current > bounds.bottom
    )
      return 0;
    // The workspace can be scaled; pointer coordinates and scrollLeft use different units then.
    const x = ((pointerXRef.current - bounds.left) * element.clientWidth) / bounds.width;
    if (x < 0 || x > element.clientWidth) return 0;
    const edge = Math.min(40, element.clientWidth / 3);
    if (x < edge && element.scrollLeft > 1) return -(80 + 240 * (1 - x / edge));
    const rightDistance = element.clientWidth - x;
    if (rightDistance < edge && element.scrollLeft < overflow - 1) {
      return 80 + 240 * (1 - rightDistance / edge);
    }
    return 0;
  }, []);

  const tick = React.useCallback(
    function advance(timestamp: number) {
      const speed = edgeSpeed();
      const element = scrollRef.current;
      if (!element || speed === 0) {
        stopScroll();
        return;
      }
      const elapsed = Math.max(0, Math.min(50, timestamp - frameTimeRef.current));
      frameTimeRef.current = timestamp;
      element.scrollLeft += (speed * elapsed) / 1000;
      frameRef.current = requestAnimationFrame(advance);
    },
    [edgeSpeed, stopScroll]
  );

  const checkScroll = React.useCallback(() => {
    if (edgeSpeed() === 0) {
      stopScroll();
    } else if (frameRef.current === null) {
      frameTimeRef.current = performance.now();
      frameRef.current = requestAnimationFrame(tick);
    }
  }, [edgeSpeed, stopScroll, tick]);

  React.useEffect(() => {
    const element = scrollRef.current;
    if (!element) return;
    const observer = new ResizeObserver(checkScroll);
    observer.observe(element);
    if (element.firstElementChild) observer.observe(element.firstElementChild);
    const onVisibility = () => {
      if (document.hidden) stopHover();
    };
    window.addEventListener("blur", stopHover);
    window.addEventListener("resize", checkScroll);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      observer.disconnect();
      window.removeEventListener("blur", stopHover);
      window.removeEventListener("resize", checkScroll);
      document.removeEventListener("visibilitychange", onVisibility);
      stopHover();
    };
  }, [checkScroll, stopHover]);

  React.useEffect(checkScroll, [config, profileId, checkScroll]);

  const onPointerMove = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.pointerType === "touch") {
      stopHover();
      return;
    }
    pointerXRef.current = event.clientX;
    pointerYRef.current = event.clientY;
    checkScroll();
  };

  const amount = (value: unknown, timestamp?: unknown) => {
    const numeric = normalizeAmount(value);
    return numeric !== null && (timestamp === undefined || isRecordedTime(timestamp))
      ? numeric.toLocaleString()
      : "—";
  };
  const fraction = (value: unknown, max: unknown, timestamp: unknown) => {
    const numeric = normalizeAmount(value);
    const numericMax = normalizeAmount(max);
    if (numeric === null || numericMax === null || !isRecordedTime(timestamp)) return "—";
    return `${numeric.toLocaleString()} / ${numericMax.toLocaleString()}`;
  };
  const holding = config?.create_item_holding_quantity as Record<string, unknown> | undefined;

  const assetItems = [
    {
      name: t("property.ap"),
      icon: "currency_icon_ap",
      value: fraction(config?.ap?.count, config?.ap?.max, config?.ap?.time),
      time: config?.ap?.time,
    },
    {
      name: t("property.credits"),
      icon: "currency_icon_gold",
      value: amount(config?.creditpoints?.count, config?.creditpoints?.time),
      time: config?.creditpoints?.time,
    },
    {
      name: t("property.pyroxene"),
      icon: "currency_icon_gem",
      value: amount(config?.pyroxene?.count, config?.pyroxene?.time),
      time: config?.pyroxene?.time,
    },
    {
      name: t("property.coin.arena"),
      icon: "item_icon_arenacoin",
      value: amount(config?.tactical_challenge_coin?.count, config?.tactical_challenge_coin?.time),
      time: config?.tactical_challenge_coin?.time,
    },
    {
      name: t("property.coin.commission"),
      icon: "item_icon_chasecoin",
      value: amount(config?.bounty_coin?.count, config?.bounty_coin?.time),
      time: config?.bounty_coin?.time,
    },
    {
      name: t("property.keystone"),
      icon: "item_icon_craftitem_1",
      value: amount(holding?.Keystone),
    },
    {
      name: t("property.keystone.piece"),
      icon: "item_icon_craftitem_0",
      value: amount(holding?.["Keystone-Piece"]),
    },
    {
      name: t("property.pass"),
      icon: "item_icon_pass",
      value: fraction(config?._pass?.level, config?._pass?.max_level, config?._pass?.time),
      time: config?._pass?.time,
    },
  ];

  const readingAge = useReadingAge(
    !!relativeTime && assetItems.some((item) => item.value !== "—" && isRecordedTime(item.time)),
    language
  );
  return (
    <div
      ref={scrollRef}
      data-assets-scroll
      onPointerEnter={onPointerMove}
      onPointerMove={onPointerMove}
      onPointerLeave={stopHover}
      onPointerCancel={stopHover}
      onBlurCapture={stopHover}
      onScroll={checkScroll}
      className="scrollbar-hide min-w-0 overflow-x-auto overscroll-x-contain"
    >
      <div
        className={
          icons
            ? "grid w-full min-w-[920px] max-w-[1080px] grid-cols-8 gap-x-4"
            : "grid w-full min-w-[800px] max-w-[960px] grid-cols-8 gap-x-4"
        }
      >
        {assetItems.map((item) => (
          <IconTooltip
            key={item.icon}
            content={
              item.value !== "—" && isRecordedTime(item.time)
                ? formatIsoToReadable(new Date(item.time * 1000).toISOString())
                : undefined
            }
          >
            <div className="min-w-0">
              <div
                className={
                  icons
                    ? "mb-1 flex items-center gap-1 text-xs leading-4 text-muted-foreground"
                    : "mb-1.5 truncate text-xs leading-4 text-muted-foreground"
                }
                title={item.name}
              >
                {icons && (
                  <img
                    alt=""
                    draggable={false}
                    className="-ml-1 h-6 w-8 shrink-0 object-contain"
                    src={appearance.assets[item.icon]}
                  />
                )}
                <span className="truncate">{item.name}</span>
              </div>
              <div
                className={`whitespace-nowrap text-[15px] font-medium leading-[22px] tabular-nums ${item.value === "—" ? "text-muted-foreground/60" : "text-foreground"}`}
              >
                {item.value}
              </div>
              {relativeTime && item.value !== "—" && isRecordedTime(item.time) && (
                <time
                  className="mt-0.5 block text-xs leading-4 text-muted-foreground"
                  dateTime={new Date(item.time * 1000).toISOString()}
                >
                  {readingAge(item.time)}
                </time>
              )}
            </div>
          </IconTooltip>
        ))}
      </div>
    </div>
  );
};

export default AssetsDisplay;
