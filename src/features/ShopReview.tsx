import { useMemo, useState } from "react";
import CButton from "@/components/ui/CButton";
import { Modal } from "@/components/ui/Modal";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/Tabs";
import type { ReviewProfile } from "@/shared/ConfigReviews";
import { diffShopCatalog } from "@/shared/ShopCatalogDiff";
import { shopSelectionPatch, toggleShopSlot, type ShopState } from "@/shared/ShopSelection";
import { buildServerOptions } from "@/shared/serverOptions";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { useReviewSave } from "./useReviewSave";
import { ShopGoodsGrid, useShopTitles } from "./ShopGoodsGrid";
import { ShopChanges } from "./ShopChanges";

export function ShopReviewDialog({
  review,
  count,
  onLater,
}: {
  review: ReviewProfile & { shop: ShopState };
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
  const { saving, failed, save } = useReviewSave(id, "shop");
  const oldSlots = shop.selection
    .flatMap((value, index) => (value ? [`#${index + 1}`] : []))
    .join(", ");
  const toggle = (index: number) => {
    setSelection((previous) => toggleShopSlot(previous, index, shop.goods.length));
    setConfirmed(false);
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
          <CButton
            disabled={saving || (diff?.requiresConfirmation && !confirmed)}
            onClick={() => save(shopSelectionPatch(shop, selection))}
          >
            {saving ? t("shopReview.saving") : t("shopReview.save")}
          </CButton>
        </div>
      </div>
    </Modal>
  );
}
