import { createContext, useContext, useSyncExternalStore, type ReactNode } from 'react';
import type { CampaignStore } from './store';
import type { CampaignSnapshot } from './types';

interface CampaignCtx {
  store: CampaignStore;
  snap: CampaignSnapshot;
}

const Ctx = createContext<CampaignCtx | null>(null);

export function CampaignProvider(props: { store: CampaignStore; children: ReactNode }) {
  const snap = useSyncExternalStore(props.store.subscribe, props.store.getSnapshot);
  return <Ctx.Provider value={{ store: props.store, snap }}>{props.children}</Ctx.Provider>;
}

export function useCampaign(): CampaignCtx {
  const v = useContext(Ctx);
  if (!v) throw new Error('useCampaign outside CampaignProvider');
  return v;
}
