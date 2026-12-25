import { createContext, useMemo, useState, type ReactNode } from "react";
import { useApp } from "@/context/AppContext";
import { pendingReviews, type ReviewKind } from "@/shared/ConfigReviews";
import { useWebSocketStore } from "@/store/WebsocketStore";
import { LessonReviewDialog } from "./LessonReview";
import { ShopReviewDialog } from "./ShopReview";

export const OpenConfigReview = createContext<(id: string, kind: ReviewKind) => void>(() => {});

/** Defer only this version of this profile's list, and only for this window. */
export function ConfigReviewProvider({ children }: { children: ReactNode }) {
  const { profiles } = useApp();
  const ready = useWebSocketStore((state) => state._client_data_ready);
  const configs = useWebSocketStore((state) => state.configStore);
  const resources = useWebSocketStore((state) => state.staticStore);
  const [deferred, setDeferred] = useState<Record<string, string>>({});
  const pending = useMemo(
    () => (ready ? pendingReviews(profiles, configs, resources, deferred) : []),
    [ready, profiles, configs, resources, deferred]
  );
  const review = pending[0];
  const open = (id: string, kind: ReviewKind) =>
    setDeferred((previous) => ({ ...previous, [`${id}:${kind}`]: "" }));
  const onLater = () =>
    setDeferred((previous) => ({
      ...previous,
      [`${review.id}:${review.kind}`]: review.signature,
    }));

  return (
    <OpenConfigReview.Provider value={open}>
      {children}
      {review &&
        (review.kind === "lesson" ? (
          <LessonReviewDialog
            key={review.signature}
            review={review}
            count={pending.length}
            onLater={onLater}
          />
        ) : (
          <ShopReviewDialog
            key={review.signature}
            review={review}
            count={pending.length}
            onLater={onLater}
          />
        ))}
    </OpenConfigReview.Provider>
  );
}
