import {
  ConfigurationGroup,
  ConfigurationRow,
  ConfigurationToggle,
} from "@/components/configuration/ConfigurationControls";
import {
  Accordion,
  AccordionContent,
  AccordionItem,
  AccordionTrigger,
} from "@/components/ui/Accordion";
import type { ShopChange, ShopChangeKind } from "@/shared/ShopCatalogDiff";
import type { ShopGood, ShopState } from "@/shared/ShopSelection";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { useShopCurrency } from "./ShopGoodsGrid";

export function ShopChanges({
  changes,
  shop,
  selection,
  onToggle,
}: {
  changes: ShopChange[];
  shop: ShopState;
  selection: number[];
  onToggle: (index: number) => void;
}) {
  const { t, language } = useAppTranslation();
  const currencyName = useShopCurrency();
  const price = ([, amount, currency]: ShopGood) =>
    `${amount.toLocaleString(language)} ${currencyName(currency)}`;
  const groups: [ShopChangeKind, string][] = [
    ["ambiguous", t("shopReview.ambiguous")],
    ["moved", t("shopReview.moved")],
    ["inserted", t("shopReview.inserted")],
    ["removed", t("shopReview.removed")],
    ["shifted", t("shopReview.shifted")],
    ["same", t("shopReview.same")],
  ];
  const secondary = (row: ShopChange) =>
    (row.kind === "shifted" || row.kind === "same") && !row.wasSelected;
  const other = changes.filter(secondary);

  function renderRow({ kind, oldIndex, newIndex, wasSelected }: ShopChange) {
    const old = oldIndex !== null ? shop.snapshot[oldIndex] : null;
    const previous = wasSelected ? ` · ${t("shopReview.wasSelected")}` : "";
    if (newIndex === null) {
      if (oldIndex === null || !old) return null;
      return (
        <ConfigurationRow
          key={`old-${oldIndex}`}
          label={old[0]}
          description={`#${oldIndex + 1} · ${price(old)}${previous}`}
          className="configuration-row-action"
        >
          {wasSelected && <span className="text-xs">{t("shopReview.drop")}</span>}
        </ConfigurationRow>
      );
    }
    const item = shop.goods[newIndex];
    const slot = `#${newIndex + 1}`;
    let description = `${slot} · ${price(item)}`;
    if (oldIndex !== null && old) {
      if (kind === "ambiguous") {
        const oldName = item[0] === old[0] ? "" : `${old[0]} · `;
        description = `#${oldIndex + 1} · ${oldName}${price(old)}${previous} → ${description}`;
      } else if (oldIndex !== newIndex) {
        description = `#${oldIndex + 1} → ${description}`;
      }
    }
    return (
      <ConfigurationToggle
        key={newIndex}
        label={item[0]}
        description={description}
        aria-label={`${slot} ${item[0]} · ${t("shopReview.buy")}`}
        checked={selection[newIndex] === 1}
        onChange={() => onToggle(newIndex)}
      />
    );
  }

  return (
    <>
      {groups.map(([kind, label]) => {
        const rows = changes.filter((row) => row.kind === kind && !secondary(row));
        return rows.length ? (
          <ConfigurationGroup key={kind} title={`${label} (${rows.length})`}>
            {rows.map(renderRow)}
          </ConfigurationGroup>
        ) : null;
      })}
      {other.length > 0 && (
        <Accordion type="single" collapsible className="mt-2">
          <AccordionItem value="other">
            <AccordionTrigger className="text-[13px] text-muted-foreground">
              {t("shopReview.other", { count: other.length })}
            </AccordionTrigger>
            <AccordionContent>
              <div className="settings-card">{other.map(renderRow)}</div>
            </AccordionContent>
          </AccordionItem>
        </Accordion>
      )}
    </>
  );
}
