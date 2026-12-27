import { useEffect, useState } from 'react';
import { useI18n } from '../i18n';

interface UnitAtlasMeta {
  cell: number;
  cols: number;
  rows: number;
  image: string;
  types: Record<string, { offset: number; dirs: number; label?: string }>;
}

/** Showcase for the pre-rendered military miniature atlas (Blender turntable renders). */
export function UnitShowcase() {
  const { t } = useI18n();
  const [meta, setMeta] = useState<UnitAtlasMeta | null>(null);
  useEffect(() => {
    let cancelled = false;
    const base = import.meta.env.BASE_URL || './';
    const url = new URL(`${base}assets/units/units.json`, document.baseURI).href;
    fetch(url)
      .then((r) => (r.ok ? (r.json() as Promise<UnitAtlasMeta>) : null))
      .then((m) => { if (!cancelled && m) setMeta(m); })
      .catch(() => undefined);
    return () => { cancelled = true; };
  }, []);
  if (!meta) return null;
  const base = import.meta.env.BASE_URL || './';
  const imageUrl = new URL(`${base}assets/units/${meta.image}`, document.baseURI).href;
  const show = 148;
  return (
    <section className="panel unit-showcase" data-testid="unit-showcase">
      <div className="panel-head">
        <h2>{t('gallery.title')}</h2>
        <span className="muted small">{t('gallery.subtitle')}</span>
      </div>
      <p className="muted small gallery-note">{t('gallery.note')}</p>
      <div className="unit-gallery">
        {Object.entries(meta.types).map(([id, def]) => {
          // Show the east-facing frame (heading 90° clockwise from north).
          const dir = Math.round(def.dirs / 4) % def.dirs;
          const idx = def.offset + dir;
          const col = idx % meta.cols;
          const row = Math.floor(idx / meta.cols);
          const style = {
            width: `${show}px`,
            height: `${show}px`,
            backgroundImage: `url("${imageUrl}")`,
            backgroundSize: `${meta.cols * show}px ${meta.rows * show}px`,
            backgroundPosition: `-${col * show}px -${row * show}px`,
          };
          return (
            <article className="unit-card" key={id} data-unit-type={id}>
              <div className="unit-sprite" style={style} role="img" aria-label={t(`gallery.unit.${id}`)} />
              <div className="unit-card-body">
                <h3>{t(`gallery.unit.${id}`)}</h3>
                <p className="muted small">{t(`gallery.unit.${id}.desc`)}</p>
                <span className="unit-dirs">{t('gallery.dirs', { count: def.dirs })}</span>
              </div>
            </article>
          );
        })}
      </div>
    </section>
  );
}
