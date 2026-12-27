import { useI18n } from '../i18n';
import type { Projection } from '../sim/types';

export function CountrySelector(props: {
  projection: Projection;
  selected: number;
  onSelect: (slot: number) => void;
}) {
  const { projection, selected, onSelect } = props;
  const { t } = useI18n();
  return (
    <div className="country-selector">
      <label className="field">
        <span>{t('country.select')}</span>
        <select
          data-testid="country-select"
          value={selected}
          onChange={(e) => onSelect(Number(e.target.value))}
        >
          {projection.countries.map((c) => (
            <option key={c.slot} value={c.slot}>
              {c.tag} — {t(`country.${c.tag}`)}
            </option>
          ))}
        </select>
      </label>
    </div>
  );
}
