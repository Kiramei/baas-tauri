import { createContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import CButton from "@/components/ui/CButton";
import { Modal } from "@/components/ui/Modal";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/Tabs";
import { useApp } from "@/context/AppContext";
import { diffShopCatalog } from "@/shared/ShopCatalogDiff";
import {
  getShopState,
  shopKinds,
  shopSelectionPatch,
  toggleShopSlot,
  type ShopKind,
  type ShopState,
} from "@/shared/ShopSelection";
import { buildServerOptions } from "@/shared/serverOptions";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { useWebSocketStore } from "@/store/WebsocketStore";
import { ShopGoodsGrid, useShopTitles } from "./ShopGoodsGrid";
import { ShopChanges } from "./ShopChanges";

export const OpenShopReview = createContext<(id: string, kind: ShopKind) => void>(() => {});

interface Review {
  id: string;
  name: string;
  server: string;
  shop: ShopState;
  signature: string;
}

/** Keep deferrals in this window only. Imports, server changes and new catalogs are re-evaluated. */
export function ShopReviewProvider({ children }: { children: ReactNode }) {
  const { profiles } = useApp();
  const ready = useWebSocketStore((state) => state._client_data_ready);
  const configs = useWebSocketStore((state) => state.configStore);
  const prices = useWebSocketStore((state) => state.staticStore);
  const [deferred, setDeferred] = useState<Record<string, string>>({});
  const pending = useMemo(() => {
    const reviews: Review[] = [];
    if (!ready) return reviews;
    for (const { id, name } of profiles) {
      const config = configs[id];
      if (!config?.server) continue;
      for (const kind of shopKinds) {
        const shop = getShopState(kind, config, prices);
        if (shop.mode === "none") continue;
        const signature = JSON.stringify([
          id,
          config.server,
          kind,
          shop.snapshot,
          shop.selection,
          shop.goods,
        ]);
        if (deferred[`${id}:${kind}`] !== signature)
          reviews.push({ id, name, server: config.server, shop, signature });
      }
    }
    return reviews;
  }, [ready, profiles, configs, prices, deferred]);
  const review = pending[0];
  const open = (id: string, kind: ShopKind) =>
    setDeferred((previous) => ({ ...previous, [`${id}:${kind}`]: "" }));

  return (
    <OpenShopReview.Provider value={open}>
      {children}
      {review && (
        <ShopReviewDialog
          key={review.signature}
          review={review}
          count={pending.length}
          onLater={() =>
            setDeferred((previous) => ({
              ...previous,
              [`${review.id}:${review.shop.kind}`]: review.signature,
            }))
          }
        />
      )}
    </OpenShopReview.Provider>
  );
}

function ShopReviewDialog({
  review,
  count,
  onLater,
}: {
  review: Review;
  count: number;
  onLater: () => void;
}) {
  const { t } = useAppTranslation();
  const { id, name, server, shop } = review;
  const shopTitle = useShopTitles()[shop.kind];
  const serverTitle = buildServerOptions(t, { selected: server }).find(
    (item) => item.value === server
  )?.label;
  const diff = useMemo(
    () =>
      shop.mode === "auto-diff" ? diffShopCatalog(shop.snapshot, shop.goods, shop.selection) : null,
    [shop]
  );
  const empty = shop.goods.map(() => 0);
  const [selection, setSelection] = useState(diff?.suggested ?? empty);
  const [confirmed, setConfirmed] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);
  const cancel = useRef<(() => void) | void>(undefined);
  const oldSlots = shop.selection
    .flatMap((value, index) => (value ? [`#${index + 1}`] : []))
    .join(", ");
  const toggle = (index: number) => {
    setSelection((previous) => toggleShopSlot(previous, index, shop.goods.length));
    setConfirmed(false);
  };

  // The Sync broadcast removes this review only after the new pair is actually in the store.
  useEffect(() => {
    if (!saving) return;
    const timer = window.setTimeout(() => {
      setFailed(true);
      setSaving(false);
    }, 12000);
    return () => {
      window.clearTimeout(timer);
      cancel.current?.();
    };
  }, [saving]);

  const save = () => {
    if (saving || (diff?.requiresConfirmation && !confirmed)) return;
    setFailed(false);
    try {
      cancel.current = useWebSocketStore
        .getState()
        .modify(`${id}::config`, shopSelectionPatch(shop, selection));
      setSaving(true);
    } catch {
      setFailed(true);
    }
  };

  return (
    <Modal
      isOpen
      onClose={() => {
        if (!saving) onLater();
      }}
      title={t("shopReview.title")}
      width="min(700px, 100%)"
    >
      <div className="shop-config configuration-editor">
        <p data-autofocus tabIndex={-1} className="mb-4 break-words text-sm outline-none">
          {name} · {serverTitle ?? server} · {shopTitle}
          {count > 1 && ` · ${t("shopReview.pending", { count })}`}
        </p>
        <Tabs defaultValue={diff ? "diff" : "grid"} className="gap-4" inert={saving}>
          {diff && (
            <TabsList className="grid w-full grid-cols-2">
              <TabsTrigger value="diff">{t("shopReview.diff")}</TabsTrigger>
              <TabsTrigger value="grid">
                {t("shopReview.grid")} ({shop.goods.length})
              </TabsTrigger>
            </TabsList>
          )}
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="min-w-48 flex-1 text-[13px] text-muted-foreground">
              {diff ? (
                <>
                  {t("shopReview.summary", { count: diff.suggested.filter(Boolean).length })}
                  {diff.changes.some(({ kind }) => kind === "inserted") && (
                    <> {t("shopReview.newItems")}</>
                  )}
                </>
              ) : (
                t("shopReview.manual", { slots: oldSlots })
              )}
              {diff?.requiresConfirmation && (
                <p className="mt-1 text-foreground">{t("shopReview.check", { slots: oldSlots })}</p>
              )}
            </div>
            <div className="flex flex-wrap gap-2">
              {diff && (
                <CButton
                  variant="secondary"
                  className="px-3 py-1.5 text-xs"
                  onClick={() => {
                    setSelection(diff.suggested);
                    setConfirmed(false);
                  }}
                >
                  {t("shopReview.reset")}
                </CButton>
              )}
              <CButton
                variant="secondary"
                className="px-3 py-1.5 text-xs"
                onClick={() => {
                  setSelection(empty);
                  setConfirmed(false);
                }}
              >
                {t("shopReview.clear")}
              </CButton>
            </div>
          </div>
          {diff && (
            <TabsContent
              value="diff"
              className="max-h-[min(50dvh,500px)] overflow-y-auto overscroll-contain"
            >
              <ShopChanges
                changes={diff.changes}
                shop={shop}
                selection={selection}
                onToggle={toggle}
              />
            </TabsContent>
          )}
          <TabsContent
            value="grid"
            className="max-h-[min(50dvh,500px)] overflow-y-auto overscroll-contain"
          >
            <div className="settings-card">
              <ShopGoodsGrid
                title={shopTitle}
                goods={shop.goods}
                selection={selection}
                onToggle={toggle}
                numbered
              />
            </div>
          </TabsContent>
        </Tabs>
        {diff?.requiresConfirmation && (
          <label className="mt-4 flex items-center gap-2 text-[13px]">
            <input
              type="checkbox"
              className="size-4"
              checked={confirmed}
              disabled={saving}
              onChange={(event) => setConfirmed(event.target.checked)}
            />
            {t("shopReview.checked")}
          </label>
        )}
        {failed && (
          <p className="mt-2 text-sm text-destructive" role="alert">
            {t("configAdd.saveFailed")}
          </p>
        )}
        <div className="modal-footer">
          <div className="mr-auto text-xs text-muted-foreground">
            <span className="mr-2 text-foreground" aria-live="polite">
              {t("shopReview.selected", { count: selection.filter(Boolean).length })}
            </span>
            {t("shopReview.paused")}
          </div>
          <CButton variant="secondary" disabled={saving} onClick={onLater}>
            {t("shopReview.later")}
          </CButton>
          <CButton disabled={saving || (diff?.requiresConfirmation && !confirmed)} onClick={save}>
            {saving ? t("shopReview.saving") : t("shopReview.save")}
          </CButton>
        </div>
      </div>
    </Modal>
  );
}
