import type { DynamicConfig } from "../types/dynamic";
import type { StaticConfig } from "../types/static";
import { getLessonState, type LessonState } from "./LessonRegions";
import { getShopState, shopKinds, type ShopKind, type ShopState } from "./ShopSelection";

export type ReviewKind = ShopKind | "lesson";
type Review = { kind: "lesson"; lesson: LessonState } | { kind: ShopKind; shop: ShopState };

export interface ReviewProfile {
  id: string;
  name: string;
  server: string;
}

/** One queue prevents multiple modals competing for focus after the initial Sync. */
export function pendingReviews(
  profiles: readonly { id: string; name: string }[],
  configs: Record<string, Partial<DynamicConfig>>,
  resources: Partial<StaticConfig>,
  deferred: Record<string, string>
) {
  const pending: (ReviewProfile & Review & { signature: string })[] = [];
  for (const { id, name } of profiles) {
    const config = configs[id];
    const server = config?.server;
    if (!server) continue;
    const enqueue = (review: Review) => {
      const signature = JSON.stringify([id, server, review]);
      if (deferred[`${id}:${review.kind}`] !== signature)
        pending.push({ id, name, server, ...review, signature });
    };
    for (const kind of shopKinds) {
      const shop = getShopState(kind, config, resources);
      if (shop.mode !== "none") enqueue({ kind, shop });
    }
    const lesson = getLessonState(config, resources);
    if (lesson.needsReview) enqueue({ kind: "lesson", lesson });
  }
  return pending;
}
