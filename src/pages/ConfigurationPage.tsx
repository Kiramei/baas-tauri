import { i18nKey } from "@/shared/I18nKeys";
import React, {
  Dispatch,
  SetStateAction,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useAppTranslation } from "@/shared/useAppTranslation";
import CafeConfig from "@/features/CafeConfig";
import ServerConfig from "@/features/ServerConfig";
import ScheduleConfig from "@/features/ScheduleConfig";
import ShopConfig from "@/features/ShopConfig";
import ArenaConfig from "@/features/ArenaConfig";
import DailySweep from "@/features/DailySweep";
import TacticalConfig from "@/features/TacticalConfig";
import FinalRestrictionRlsConfig from "@/features/FinalRestrictionRlsConfig";
import DrillConfig from "@/features/DrillConfig";
import EmulatorConfig from "@/features/EmulatorConfig";
import PushConfig from "@/features/PushConfig";
import WhiteListConfig from "@/features/WhiteListConfig";
import ArtifactConfig from "@/features/ArtifactConfig";
import ScriptConfig from "@/features/ScriptConfig";
import TeamConfig from "@/features/TeamConfig";
import { useApp } from "@/context/AppContext";
import { useWindowLayout } from "@/context/WindowLayoutProvider";
import type { PageKey, ProfileProps } from "@/types/app";
import FeaturePanelErrorBoundary from "@/components/FeaturePanelErrorBoundary";
import ConfigurationNavigation from "@/components/layout/ConfigurationNavigation";
import PageActivity from "@/components/PageActivity";
import { useConfigurationWorkspace } from "@/shared/useConfigurationWorkspace";
import { useConfigurationSearchHighlight } from "@/shared/useConfigurationSearchHighlight";
import { ConfigurationHistoryControls } from "@/components/configuration/ConfigurationHistoryControls";
import type { ConfigurationHistorySection } from "@/shared/ConfigurationHistory";
import { AUTO_PUSH_PLUGIN_ID } from "@/features/autoPushSettings";
import { requestPluginOpen } from "@/shared/Plugins";
import {
  filterConfigurationSections,
  getConfigurationSections,
  resolveConfigurationSection,
  type ConfigurationSection,
} from "@/shared/ConfigurationSections";
import "./configuration-page.css";

/** Shared by the original feature editors and their inline configuration surface. */
export interface FeatureComponentProps {
  onClose: () => void;
  profileId: string;
  setActivePage?: Dispatch<SetStateAction<PageKey>>;
}

const PluginsConfig = React.lazy(() => import("@/pages/PluginsPage"));

const featureComponents: Record<ConfigurationSection, React.FC<FeatureComponentProps>> = {
  cafe: CafeConfig,
  schedule: ScheduleConfig,
  shop: ShopConfig,
  artifact: ArtifactConfig,
  arena: ArenaConfig,
  dailySweep: DailySweep,
  tactical: TacticalConfig,
  finalRestrictionRls: FinalRestrictionRlsConfig,
  drill: DrillConfig,
  whitelist: WhiteListConfig,
  server: ServerConfig,
  script: ScriptConfig,
  emulator: EmulatorConfig,
  team: TeamConfig,
  push: PushConfig,
  plugins: PluginsConfig,
};
const stayOnSection = () => {};

/** Existing feature drafts remain mounted while the shared navigation changes. */
const ConfigurationPage: React.FC<ProfileProps> = ({ profileId, setActivePage }) => {
  const { t, language } = useAppTranslation();
  const { profiles, activeProfile } = useApp();
  const { expanded } = useWindowLayout();
  const platform = __WITH_ANDROID__ ? "android" : __WITH_WEBUI__ ? "webui" : "desktop";
  const pid = profileId ?? activeProfile?.id;
  const profile = useMemo(
    () => profiles.find((item) => item.id === pid) ?? activeProfile,
    [profiles, pid, activeProfile]
  );
  const { selected, query, select, search } = useConfigurationWorkspace(pid, platform);
  const openHistorySection = useCallback(
    (section: ConfigurationHistorySection) => {
      if (section === "stage") requestPluginOpen(AUTO_PUSH_PLUGIN_ID);
      else select(section);
    },
    [select]
  );
  const [visited, setVisited] = useState<ConfigurationSection[]>([]);
  const [revisions, setRevisions] = useState<Partial<Record<ConfigurationSection, number>>>({});
  const detailRef = useRef<HTMLDivElement>(null);
  const hasResults = filterConfigurationSections(query, t, platform).length > 0;
  const supportedSections = getConfigurationSections(platform);
  const panels = (visited.includes(selected.id) ? visited : [...visited, selected.id]).filter(
    (section) => supportedSections.some(({ id }) => id === section)
  );
  useEffect(() => {
    setVisited((current) => (current.includes(selected.id) ? current : [...current, selected.id]));
  }, [selected.id]);
  useLayoutEffect(() => {
    const scroller = detailRef.current?.closest<HTMLElement>(
      ".app-page-scroll, .android-page-scroll"
    );
    if (scroller) scroller.scrollTop = 0;
  }, [selected.id]);
  useConfigurationSearchHighlight(detailRef, selected.id, query, language);
  if (!pid || !profile) return null;

  return (
    <div className="configuration-page text-foreground" data-profile-id={pid}>
      <div className={`configuration-compact-navigation ${expanded ? "lg:hidden" : ""}`}>
        <ConfigurationNavigation
          selected={selected.id}
          query={query}
          onQueryChange={search}
          onSelect={select}
          platform={platform}
          compact
        />
      </div>
      <div ref={detailRef} className="configuration-detail">
        {selected.id !== "plugins" && (
          <header className="configuration-detail-heading">
            <div className="flex min-w-0 items-center justify-between gap-3">
              <div className="flex min-w-0 flex-wrap items-baseline gap-x-3 gap-y-1">
                <h2 className="text-2xl font-semibold tracking-tight">
                  {t(i18nKey(selected.title))}
                </h2>
                <span className="min-w-0 truncate text-sm text-muted-foreground">
                  {profile.name}
                </span>
              </div>
              <ConfigurationHistoryControls
                profileId={pid}
                rootRef={detailRef}
                onApplied={openHistorySection}
              />
            </div>
          </header>
        )}
        {!hasResults && query.trim() && (
          <p role="status" className="mb-5 text-sm text-muted-foreground">
            {t("configuration.noResults")}
          </p>
        )}
        {panels.map((section) => {
          const Component = featureComponents[section];
          return (
            <PageActivity
              key={`${pid}:${section}`}
              active={selected.id === section}
              suspendDelayMs={0}
            >
              <section
                className="configuration-editor"
                data-configuration-section={section}
                aria-label={t(i18nKey(resolveConfigurationSection(section, platform).title))}
              >
                <FeaturePanelErrorBoundary
                  key={`${pid}:${section}:${revisions[section] ?? 0}`}
                  closeLabel={t("contextMenu.reload")}
                  onClose={() =>
                    setRevisions((current) => ({
                      ...current,
                      [section]: (current[section] ?? 0) + 1,
                    }))
                  }
                >
                  <Component
                    profileId={pid}
                    onClose={stayOnSection}
                    setActivePage={setActivePage}
                  />
                </FeaturePanelErrorBoundary>
              </section>
            </PageActivity>
          );
        })}
      </div>
    </div>
  );
};
export default ConfigurationPage;
