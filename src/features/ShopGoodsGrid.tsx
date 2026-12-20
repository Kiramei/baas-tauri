import { Check } from "lucide-react";
import { useAppTranslation } from "@/shared/useAppTranslation";
import type { ShopGood } from "@/shared/ShopSelection";
import "./shop-config.css";

export function useShopTitles() {
  const { t } = useAppTranslation();
  return { common: t("commonShop.title"), tactical: t("tacticalShop.title") };
}

export function useShopCurrency() {
  const { t } = useAppTranslation();
  const names: Record<string, string> = {
    creditpoints: t("property.credits"),
    pyroxene: t("property.pyroxene"),
    tactical_challenge_coin: t("property.coin.arena"),
    bounty_coin: t("property.coin.commission"),
  };
  return (currency = "tactical_challenge_coin") => names[currency] ?? currency;
}

/** Both editors show the same slot order and prices from the active server. */
export function ShopGoodsGrid({
  title,
  goods,
  selection,
  onToggle,
  numbered = false,
}: {
  title: string;
  goods: ShopGood[];
  selection: number[];
  onToggle: (index: number) => void;
  numbered?: boolean;
}) {
  const currencyName = useShopCurrency();
  const { language } = useAppTranslation();
  return (
    <div className="shop-goods-grid" role="group" aria-label={title}>
      {goods.map(([product, price, currency], index) => {
        const enabled = selection[index] === 1;
        const name = numbered ? `#${index + 1} ${product}` : product;
        return (
          <button
            type="button"
            key={index}
            className="shop-goods-item"
            aria-pressed={enabled}
            aria-label={`${name}: ${price} ${currencyName(currency)}`}
            onClick={() => onToggle(index)}
          >
            <span className="shop-goods-heading">
              <span className="shop-goods-name">{name}</span>
              <span className="shop-goods-selected" aria-hidden="true">
                {enabled && <Check size={12} strokeWidth={2.5} />}
              </span>
            </span>
            <span className="shop-goods-price">
              <span>{price.toLocaleString(language)}</span>
              <span>{currencyName(currency)}</span>
            </span>
          </button>
        );
      })}
    </div>
  );
}
