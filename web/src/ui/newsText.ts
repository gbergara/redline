import type { NewsEntry } from '../sim/mirror';

type T = (key: string, vars?: Record<string, string | number>) => string;

/** Resolve one news/timeline entry to localised text at render time. */
export function entryText(entry: NewsEntry, t: T): string {
  if (entry.key === 'news.rejected') {
    return t('news.rejected', { label: t(entry.labelKey ?? 'reject.unknown') });
  }
  if (entry.key.startsWith('news.crisis') || entry.key === 'news.template') {
    const country = entry.countryTag ? t(`country.${entry.countryTag}`) : t('common.none');
    return t(entry.key, { label: t(entry.labelKey ?? 'reject.unknown'), country });
  }
  if (entry.key.startsWith('news.un.')) {
    return t(entry.key, { label: t(entry.labelKey ?? 'common.none') });
  }
  if (entry.key === 'news.occupied') {
    const country = entry.countryTag ? t(`country.${entry.countryTag}`) : t('common.none');
    return t('news.occupied', { state: entry.vars?.state ?? '', country });
  }
  return t(entry.key, entry.vars);
}
