import { useCampaign } from '../campaign/CampaignContext';
import type { CampaignProjection, CountrySystemsView } from '../campaign/systems/types';

/** Reads the simulation-owned campaign systems projection for the active country. */
export function useSystems(): { camp?: CampaignProjection; view?: CountrySystemsView; tag: string } {
  const { snap } = useCampaign();
  const proj = snap.projection;
  const tag = snap.state.activeTag;
  const camp = proj?.campaign;
  const view = camp?.loaded ? camp.countries?.[tag] : undefined;
  return { camp, view, tag };
}
