import React, { useContext, useMemo, useState } from "react";
import { useAppTranslation } from "@/shared/useAppTranslation";
import {
  ConfigurationGroup,
  ConfigurationInput,
  ConfigurationRow,
} from "@/components/configuration/ConfigurationControls";
import CButton from "@/components/ui/CButton";
import { Tabs, TabsList, TabsTrigger, TabsContent } from "@/components/ui/Tabs";
import { useWebSocketStore } from "@/store/WebsocketStore";
import { useConfigurationDraft } from "@/shared/useConfigurationDraft";
import {
  getShopState,
  shopKinds,
  shopSelectionPatch,
  toggleShopSlot,
  type ShopGood,
  type ShopKind,
} from "@/shared/ShopSelection";
import { ShopGoodsGrid, useShopTitles } from "./ShopGoodsGrid";
import { OpenConfigReview } from "./ConfigReview";

interface Draft {
  CommonShopList: number[];
  CommonShopCatalog: ShopGood[];
  CommonShopRefreshTime: number | string;
  TacticalChallengeShopList: number[];
  TacticalChallengeShopCatalog: ShopGood[];
  TacticalChallengeShopRefreshTime: number | string;
}
const serialize = (draft: Draft) =>
  draft.CommonShopRefreshTime === "" || draft.TacticalChallengeShopRefreshTime === ""
    ? null
    : { ...draft };

const refreshCount = (value: unknown) => Math.max(0, Math.min(3, Math.trunc(Number(value)) || 0));

const ShopConfig: React.FC<{ profileId: string; onClose: () => void }> = ({ profileId }) => {
  const { t } = useAppTranslation();
  const titles = useShopTitles();
  const openReview = useContext(OpenConfigReview);
  const staticConfig = useWebSocketStore((state) => state.staticStore);
  const settings = useWebSocketStore((state) => state.configStore[profileId]);
  const shops = useMemo(
    () => shopKinds.map((kind) => getShopState(kind, settings, staticConfig)),
    [settings, staticConfig]
  );
  const ext = useMemo<Draft>(
    () => ({
      CommonShopList: settings.CommonShopList ?? [],
      CommonShopCatalog: settings.CommonShopCatalog ?? [],
      CommonShopRefreshTime: refreshCount(settings.CommonShopRefreshTime),
      TacticalChallengeShopList: settings.TacticalChallengeShopList ?? [],
      TacticalChallengeShopCatalog: settings.TacticalChallengeShopCatalog ?? [],
      TacticalChallengeShopRefreshTime: refreshCount(settings.TacticalChallengeShopRefreshTime),
    }),
    [settings]
  );
  const [draft, setDraft] = useConfigurationDraft(profileId, "shop", ext, { serialize });
  const [tab, setTab] = useState<ShopKind>(
    () => shops.find((shop) => shop.mode !== "none")?.kind ?? "common"
  );
  return (
    <Tabs
      value={tab}
      onValueChange={(value) => setTab(value as ShopKind)}
      className="shop-config space-y-6"
    >
      <TabsList className="grid w-full grid-cols-2">
        {shops.map((shop) => (
          <TabsTrigger key={shop.kind} value={shop.kind}>
            {titles[shop.kind]}
          </TabsTrigger>
        ))}
      </TabsList>
      {shops.map((shop) => (
        <TabsContent key={shop.kind} value={shop.kind}>
          <ConfigurationGroup title={titles[shop.kind]}>
            {shop.mode !== "none" ? (
              <ConfigurationRow
                label={t("shopReview.title")}
                description={t("shopReview.paused")}
                className="configuration-row-action"
              >
                <CButton variant="secondary" onClick={() => openReview(profileId, shop.kind)}>
                  {t("shopReview.review")}
                </CButton>
              </ConfigurationRow>
            ) : (
              <>
                <ConfigurationInput
                  label={t("commonShop.refreshTimes")}
                  description={t("description.commonShop.refresh")}
                  type="number"
                  min={0}
                  max={3}
                  value={draft[shop.refreshKey]}
                  onChange={(event) => {
                    const value = event.target.value;
                    if (value === "" || Number.isFinite(Number(value)))
                      setDraft((current) => ({
                        ...current,
                        [shop.refreshKey]: value === "" ? "" : refreshCount(value),
                      }));
                  }}
                />
                <ShopGoodsGrid
                  title={titles[shop.kind]}
                  goods={shop.goods}
                  selection={draft[shop.listKey]}
                  onToggle={(index) =>
                    setDraft((current) => ({
                      ...current,
                      ...shopSelectionPatch(
                        shop,
                        toggleShopSlot(current[shop.listKey], index, shop.goods.length)
                      ),
                    }))
                  }
                />
              </>
            )}
          </ConfigurationGroup>
        </TabsContent>
      ))}
    </Tabs>
  );
};
export default ShopConfig;
